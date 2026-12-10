#!/usr/bin/env bash
# Instrument the main checkout's current ironsmith-text source in the probe
# worktree for ablate_sites (the worktree must already carry the tools
# Cargo.toml entries for ablate_sites and dump_text_surfaces).
#
# usage: scripts/literal_rewrite_probe/ablate_setup.sh [worktree-dir] [sites.json]
set -euo pipefail
repo="$(cd "$(dirname "$0")/../.." && pwd)"
here="$repo/scripts/literal_rewrite_probe"
wt="${1:-$HOME/ironsmith-probe}"
sites="${2:-/dev/null}"
text="$wt/crates/ironsmith-text/src"
rm -rf "$text"
cp -R "$repo/crates/ironsmith-text/src" "$text"
python3 "$here/instrument.py" "$text" "$sites"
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
cp "$here/ablate_sites.rs" "$here/dump_text_surfaces.rs" "$wt/crates/ironsmith-tools/src/bin/"
