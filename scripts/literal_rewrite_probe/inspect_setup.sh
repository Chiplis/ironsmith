#!/usr/bin/env bash
# Build the string-inspection probe in the probe worktree from the main
# checkout's current working tree: every literal-needle .contains/.starts_with/
# .strip_prefix/... in ironsmith-text becomes a counted, switchable probe call.
# Never touches the main checkout's sources.
#
# usage: scripts/literal_rewrite_probe/inspect_setup.sh [worktree] [--check|--no-build]
set -euo pipefail
repo="$(cd "$(dirname "$0")/../.." && pwd)"
# SRC: tree whose crates/ are instrumented (default: the main checkout).
src="${SRC:-$repo}"
here="$repo/scripts/literal_rewrite_probe"
wt="${1:-$HOME/ironsmith-probe}"
[ -d "$wt/.git" ] || [ -f "$wt/.git" ] || git -C "$repo" worktree add --detach "$wt" HEAD

rsync -a --delete --exclude target/ --exclude .git "$src/crates/" "$wt/crates/"
cp "$src/Cargo.toml" "$src/Cargo.lock" "$wt/"

python3 - "$wt/crates/ironsmith-tools/Cargo.toml" <<'PY'
import sys
p = sys.argv[1]; s = open(p).read()
dep = 'ironsmith-text = { path = "../ironsmith-text", default-features = false }\n'
if dep not in s:
    s = s.replace("rayon = ", dep + "rayon = ", 1)
for name in ["ablate_inspect", "dump_text_surfaces"]:
    entry = f'[[bin]]\nname = "{name}"\npath = "src/bin/{name}.rs"\ntest = false\n'
    if f'name = "{name}"' not in s:
        s = s.replace("[[bin]]", entry + "\n[[bin]]", 1)
open(p, "w").write(s)
PY

text="$wt/crates/ironsmith-text/src"
skipfile="$here/inspect_skip.txt"
python3 "$here/instrument_inspect.py" "$text" "$wt/inspect_sites.json" --skip $(cat "$skipfile" 2>/dev/null)
cp "$here/inspect_probe.rs" "$text/inspect_probe.rs"
printf '\npub mod inspect_probe;\n' >> "$text/lib.rs"
cp "$here/ablate_inspect.rs" "$here/dump_text_surfaces.rs" "$wt/crates/ironsmith-tools/src/bin/"

case "${2:-}" in
  --no-build) ;;
  --check) (cd "$wt" && cargo check --release -p ironsmith-text 2>&1 | grep -E "^error" -A12 | head -200) ;;
  *) (cd "$wt" && CARGO_INCREMENTAL=1 cargo build --release -p ironsmith-tools \
        --bin ablate_inspect --bin dump_text_surfaces 2>&1 | grep -E "^error|Finished" -A8) ;;
esac
if [ -z "${2:-}" ] && [ ! "$wt/target/release/ablate_inspect" -nt "$wt/inspect_sites.json" ]; then
  echo "probe build FAILED: ablate_inspect is older than the instrumented tree" >&2; exit 1
fi
echo "inspect probe ready in $wt (sites: $wt/inspect_sites.json)"
