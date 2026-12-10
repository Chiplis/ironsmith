#!/usr/bin/env bash
# Corpus probe: which literal string rewrites in ironsmith-text fire, on which
# cards, and on which surface (display / audit). Works in a throwaway worktree
# with the current working-tree changes applied; the main checkout and the
# status DB are never modified (the DB is only read).
#
# usage: scripts/literal_rewrite_probe/run.sh [worktree-dir] [out-dir]
set -euo pipefail

repo="$(cd "$(dirname "$0")/../.." && pwd)"
here="$repo/scripts/literal_rewrite_probe"
wt="${1:-$HOME/ironsmith-probe}"
out="${2:-$repo/reports/literal-rewrite-probe}"
mkdir -p "$out"

if [ ! -d "$wt" ]; then
  git -C "$repo" worktree add --detach "$wt" HEAD
else
  git -C "$wt" checkout --detach -f HEAD
  git -C "$wt" reset --hard "$(git -C "$repo" rev-parse HEAD)"
fi
git -C "$repo" diff HEAD -- crates Cargo.toml Cargo.lock catalog | git -C "$wt" apply

text="$wt/crates/ironsmith-text/src"
python3 "$here/instrument.py" "$text" "$out/sites.json"
# Included files are expression bodies; their parent modules carry the import.
for f in compiled_text/render_effects/effect_list/loop_patterns_early.rs \
         compiled_text/render_effects/effect_list/loop_patterns_late.rs \
         compiled_text/render_effects/effect_impl/early.rs \
         compiled_text/render_effects/effect_impl/late.rs; do
  python3 - "$text/$f" <<'EOF'
import sys
p = sys.argv[1]; s = open(p).read()
tail = "\n#[allow(unused_imports)]\nuse crate::replace_probe::ProbeReplace as _;\n"
if s.endswith(tail):
    open(p, "w").write(s[:-len(tail)] + "\n")
EOF
done
cp "$here/replace_probe.rs" "$text/replace_probe.rs"
printf '\npub mod replace_probe;\n' >> "$text/lib.rs"
python3 - "$text/compiled_text/mod.rs" <<'EOF'
import sys
p = sys.argv[1]; s = open(p).read()
for sig, kind in [("pub fn semantic_audit_lines(def: &CardDefinition) -> Vec<String> {", 2),
                  ("pub fn compiled_text_lines(def: &CardDefinition) -> Vec<String> {", 1)]:
    assert s.count(sig) == 1, sig
    s = s.replace(sig, sig + f" let _probe_surface = crate::replace_probe::enter_surface({kind});")
open(p, "w").write(s)
EOF
cp "$here/probe_literal_rewrites.rs" "$wt/crates/ironsmith-tools/src/bin/"
python3 - "$wt/crates/ironsmith-tools/Cargo.toml" <<'EOF'
import sys
p = sys.argv[1]; s = open(p).read()
dep = 'ironsmith-compiler = { path = "../ironsmith-compiler", default-features = false }\n'
s = s.replace(dep, dep + 'ironsmith-text = { path = "../ironsmith-text", default-features = false }\n', 1)
s = s.replace('[[bin]]\nname = "sync_card_status_db"',
              '[[bin]]\nname = "probe_literal_rewrites"\npath = "src/bin/probe_literal_rewrites.rs"\ntest = false\n\n[[bin]]\nname = "sync_card_status_db"', 1)
open(p, "w").write(s)
EOF

(cd "$wt" && CARGO_TARGET_DIR="$wt/target" cargo build --release -p ironsmith-tools --bin probe_literal_rewrites)
(cd "$repo" && "$wt/target/release/probe_literal_rewrites" --db-path reports/engine-status.sqlite3 --out "$out/hits.tsv")
python3 "$here/classify.py" "$out/sites.json" "$out/hits.tsv" "$out"
