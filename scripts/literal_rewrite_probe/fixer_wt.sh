#!/usr/bin/env bash
# Per-fixer worktrees: each fixer edits and builds in its own checkout with its
# own target directory, so verify runs never wait on a shared cargo lock. The
# main checkout stays the integration point: the lead lands each fixer's delta
# as a patch.
#
#   fixer_wt.sh create <name>        new worktree ~/ironsmith-fix/<name>, synced
#                                    from the main checkout's working tree
#   fixer_wt.sh sync <name>          refresh it from main (refuses while the
#                                    fixer has an unlanded delta; --force drops it)
#   fixer_wt.sh verify <name> <cards.txt> <out-prefix>
#                                    incremental release build in the worktree,
#                                    dump the listed cards, compare with $BASE
#   fixer_wt.sh diff <name>          the fixer's delta as a unified patch
#   fixer_wt.sh land <name>          apply that delta to the main checkout
#                                    (dry run first), then reset its baseline
#   fixer_wt.sh remove <name>        drop the worktree, its baseline and target
#
# Builds take one of $SLOTS (default 2) global build slots so at most that many
# release builds run at once (24 GB machine). $BASE defaults to
# $EXP/current.jsonl, the lead's latest accepted full dump.
set -euo pipefail
MAIN="$(cd "$(dirname "$0")/../.." && pwd)"
ROOT="${FIX_ROOT:-$HOME/ironsmith-fix}"
EXP="${EXP:-/Users/chiplis/ironsmith-fix/exp}"
SLOTS="${SLOTS:-2}"
DB="$MAIN/reports/engine-status.sqlite3"
here="$MAIN/scripts/literal_rewrite_probe"

cmd="${1:-}"; name="${2:-}"
[ -n "$cmd" ] && [ -n "$name" ] || { sed -n '2,22p' "$0"; exit 2; }
WT="$ROOT/$name"
BASEDIR="$ROOT/$name.base"

sync_tree() { # <dest>: mirror main's working-tree sources (tracked + untracked)
  local dest="$1"
  mkdir -p "$dest/crates"
  rsync -a --delete --exclude target/ --exclude .git "$MAIN/crates/" "$dest/crates/"
  cp "$MAIN/Cargo.toml" "$MAIN/Cargo.lock" "$dest/"
}

delta() {
  (cd "$ROOT" && diff -ruN -x target "$name.base/crates" "$name/crates") || true
}

case "$cmd" in
  create)
    [ -e "$WT" ] && { echo "$WT exists" >&2; exit 1; }
    mkdir -p "$ROOT"
    git -C "$MAIN" worktree add -q --detach "$WT" HEAD 2>/dev/null
    sync_tree "$WT"
    sync_tree "$BASEDIR"
    # Seed the target dir with a copy-on-write clone of a built sibling's: the
    # synced sources keep main's mtimes, so cargo only rebuilds what differs
    # (a cold release build is ~1 h; a clone is seconds and no extra disk).
    for other in "$ROOT"/*/target; do
      [ -d "$other/release" ] || continue
      cp -cR "$other" "$WT/target" && echo "seeded target from $other"; break
    done
    # No built sibling: clone the main checkout's release dir (copy-on-write).
    if [ ! -d "$WT/target/release" ] && [ -d "$MAIN/target/release" ]; then
      mkdir -p "$WT/target"
      cp -cR "$MAIN/target/release" "$WT/target/release" && echo "seeded target from $MAIN/target/release"
    fi
    echo "created $WT (baseline $BASEDIR)"
    ;;
  sync)
    if [ -n "$(delta)" ] && [ "${3:-}" != "--force" ]; then
      echo "$name has an unlanded delta; land it first or pass --force" >&2; exit 1
    fi
    sync_tree "$WT"
    sync_tree "$BASEDIR"
    echo "synced $WT from $MAIN"
    ;;
  verify)
    cards="${3:?cards.txt}"; out="${4:?out-prefix}"
    BASE="${BASE:-$EXP/current.jsonl}"
    slot=""
    while [ -z "$slot" ]; do
      for i in $(seq 1 "$SLOTS"); do
        if mkdir "$EXP/build.slot.$i" 2>/dev/null; then slot="$EXP/build.slot.$i"; break; fi
      done
      [ -z "$slot" ] && sleep 10
    done
    trap 'rmdir "$slot" 2>/dev/null || true' EXIT
    (cd "$WT" && CARGO_INCREMENTAL=1 cargo build --release -p ironsmith-tools \
        --example dump_text_surfaces 2>&1 | grep -E "^(error|warning: unused)|Finished" -A6)
    bin="$(mktemp -d)/dump_text_surfaces"
    cp "$WT/target/release/examples/dump_text_surfaces" "$bin"
    rmdir "$slot"; trap - EXIT
    "$bin" --db-path "$DB" --cards "$cards" --out "$out.jsonl"
    python3 "$here/compare_dumps.py" --subset "$BASE" "$out.jsonl" "$out.diff.txt" "$out.diff.json"
    ;;
  diff)
    delta
    ;;
  land)
    patch_file="$(mktemp)"
    delta > "$patch_file"
    if [ ! -s "$patch_file" ]; then echo "$name: nothing to land"; exit 0; fi
    (cd "$MAIN" && patch -p1 --dry-run --forward < "$patch_file" >/dev/null) || {
      echo "$name: patch does not apply cleanly to $MAIN; see $patch_file" >&2; exit 1; }
    (cd "$MAIN" && patch -p1 --forward --no-backup-if-mismatch < "$patch_file")
    rsync -a --delete --exclude target/ "$WT/crates/" "$BASEDIR/crates/"
    echo "landed $name ($(grep -c '^+++ ' "$patch_file") files); patch kept at $patch_file"
    ;;
  remove)
    git -C "$MAIN" worktree remove --force "$WT"
    rm -rf "$BASEDIR"
    echo "removed $WT"
    ;;
  *) sed -n '2,22p' "$0"; exit 2 ;;
esac
