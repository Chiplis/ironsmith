#!/usr/bin/env bash
# Recompile a list of registry cards from the main checkout's current source
# and compare them with the baseline dump. Builds are serialized with a lock
# so several fixers can share the release target.
#
# usage: scripts/literal_rewrite_probe/verify_cards.sh <cards.txt> <out-prefix>
#   cards.txt: one registry card name per line
#   writes <out-prefix>.jsonl and <out-prefix>.diff.txt, prints the summary
# env: BASE (baseline jsonl), LOCK (lock dir)
set -euo pipefail
repo="$(cd "$(dirname "$0")/../.." && pwd)"
here="$repo/scripts/literal_rewrite_probe"
cards="$1"; out="$2"
base="${BASE:?BASE must name the baseline jsonl}"
lock="${LOCK:-$(dirname "$base")/verify.lock}"
until mkdir "$lock" 2>/dev/null; do sleep 5; done
trap 'rmdir "$lock" 2>/dev/null || true' EXIT
bin="$(mktemp -d)/dump_text_surfaces"
(cd "$repo" && cargo build --release -p ironsmith-tools --example dump_text_surfaces 2>&1 \
  | grep -E "^(error|warning)" -A12 | head -80) || true
cp "$repo/target/release/examples/dump_text_surfaces" "$bin"
rmdir "$lock"; trap - EXIT
(cd "$repo" && "$bin" --db-path reports/engine-status.sqlite3 --out "$out.jsonl" --cards "$cards" 2>&1 | tail -1)
python3 "$here/compare_dumps.py" --subset "$base" "$out.jsonl" "$out.diff.txt"
