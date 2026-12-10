#!/usr/bin/env bash
# Build the instrumented probe in its worktree from the main checkout's current
# working tree (every crate, uncommitted edits included). One build serves:
#   ablate_sites   per-rewrite ablation (which literal rewrites still matter)
#   provenance     which source line produced a phrase in a card's text
#   dump_text_surfaces
#
# Instrumentation (probe worktree only, never the main checkout):
#   ironsmith-text: every literal .replace/.replacen/.replace_lit becomes a
#     switchable probe_replace that also reports its result;
#   ironsmith-core, ironsmith-engine, ironsmith-text, ironsmith-grammar-common:
#     format!(...) and "lit".to_string() report the text they produce.
#
# usage: scripts/literal_rewrite_probe/probe_setup.sh [worktree] [--no-build]
set -euo pipefail
repo="$(cd "$(dirname "$0")/../.." && pwd)"
here="$repo/scripts/literal_rewrite_probe"
wt="${1:-$HOME/ironsmith-probe}"
[ -d "$wt/.git" ] || [ -f "$wt/.git" ] || git -C "$repo" worktree add --detach "$wt" HEAD

rsync -a --delete --exclude target/ --exclude .git "$repo/crates/" "$wt/crates/"
cp "$repo/Cargo.toml" "$repo/Cargo.lock" "$wt/"

python3 - "$wt/crates/ironsmith-tools/Cargo.toml" <<'PY'
import sys
p = sys.argv[1]; s = open(p).read()
dep = 'ironsmith-text = { path = "../ironsmith-text", default-features = false }\n'
if dep not in s:
    s = s.replace("rayon = ", dep + "rayon = ", 1)
for name in ["ablate_sites", "dump_text_surfaces", "provenance"]:
    entry = f'[[bin]]\nname = "{name}"\npath = "src/bin/{name}.rs"\ntest = false\n'
    if f'name = "{name}"' not in s:
        s = s.replace("[[bin]]", entry + "\n[[bin]]", 1)
open(p, "w").write(s)
PY

text="$wt/crates/ironsmith-text/src"
python3 "$here/instrument.py" "$text" "$wt/sites.json"
for f in compiled_text/render_effects/effect_list/loop_patterns_early.rs \
         compiled_text/render_effects/effect_list/loop_patterns_late.rs \
         compiled_text/render_effects/effect_impl/early.rs \
         compiled_text/render_effects/effect_impl/late.rs; do
  python3 - "$text/$f" <<'PY'
import sys
p = sys.argv[1]; s = open(p).read()
tail = "\n#[allow(unused_imports)]\nuse crate::replace_probe::ProbeReplace as _;\n"
if s.endswith(tail):
    open(p, "w").write(s[:-len(tail)] + "\n")
PY
done
cp "$here/ablate_probe.rs" "$text/replace_probe.rs"
printf '\npub mod replace_probe;\n' >> "$text/lib.rs"

core="$wt/crates/ironsmith-core/src"
cp "$here/provenance/provenance_core.rs" "$core/provenance.rs"
printf '\npub mod provenance;\n' >> "$core/lib.rs"
python3 "$here/provenance/instrument_provenance.py" "$core" core
# Engine files other crates pull in with #[path] (runtime-catalog, registry)
# would expand pfmt! where it isn't defined: skip them.
skips=()
while IFS= read -r inc; do
  dir="$(dirname "${inc%%:*}")"; rel="$(sed -E 's/.*#\[path *= *"([^"]*)".*/\1/' <<<"${inc#*:}")"
  target="$dir/$rel"
  case "$(basename "$target")" in mod.rs) target="$(dirname "$target")" ;; esac
  skips+=("$target")
done < <(grep -rn '#\[path *= *"[^"]*ironsmith-engine' "$wt"/crates/*/src | sed -E 's/^([^:]*):[0-9]+:/\1:/' | awk -F: '$1 !~ /\/ironsmith-engine\//')
for crate in ironsmith-engine ironsmith-text ironsmith-grammar-common; do
  python3 "$here/provenance/instrument_provenance.py" "$wt/crates/$crate/src" external ${skips[@]+"${skips[@]}"}
done

cp "$here/ablate_sites.rs" "$here/dump_text_surfaces.rs" "$here/provenance/provenance.rs" \
   "$wt/crates/ironsmith-tools/src/bin/"

if [ "${2:-}" != "--no-build" ]; then
  (cd "$wt" && CARGO_INCREMENTAL=1 cargo build --release -p ironsmith-tools \
     --bin ablate_sites --bin provenance --bin dump_text_surfaces 2>&1 \
     | grep -E "^error|Finished" -A8)
fi
echo "probe ready in $wt (sites: $wt/sites.json)"
