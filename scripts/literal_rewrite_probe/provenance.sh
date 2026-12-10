#!/usr/bin/env bash
# Which code produced a phrase in a card's rendered text?
#
#   scripts/literal_rewrite_probe/provenance.sh "<card name>" "<phrase>" [--ci] [--all]
#   scripts/literal_rewrite_probe/provenance.sh "<card name>"     (text + audit only)
#
# Runs the probe build from probe_setup.sh (it reflects the main checkout as of
# the last setup; rerun probe_setup.sh after producer changes you need traced).
# Output rows, innermost producer first:
#   f file:line   a format! that produced text containing the phrase
#   l file:line   a string literal
#   r file:line   a literal rewrite whose result contains it (needle -> replacement)
set -euo pipefail
repo="$(cd "$(dirname "$0")/../.." && pwd)"
wt="${PROBE_WT:-$HOME/ironsmith-probe}"
card="${1:?card name}"; shift
args=(--db-path "$repo/reports/engine-status.sqlite3" --card "$card")
if [ $# -gt 0 ] && [[ "$1" != --* ]]; then args+=(--phrase "$1"); shift; fi
exec "$wt/target/release/provenance" "${args[@]}" "$@"
