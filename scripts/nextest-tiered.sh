#!/usr/bin/env bash
# Tiered workspace test run.
#
#   1. Run the whole suite with the cheap `test-fast` profile (opt-level 0/1;
#      debug assertions and overflow checks off, like release).
#   2. Re-run only the tests that failed there, built with `--release`, and
#      build only the test binaries that contain them.
#
# A test counts as failing only if it also fails under --release, so failures
# caused by slower unoptimized code (timing budgets) drop out. Tests that pass
# under test-fast are not re-run under --release.
#
# Usage: scripts/nextest-tiered.sh [extra nextest args for the test-fast run]
# Logs:  target/nextest-tiered/{fast,release}.log, failing lists alongside.
set -uo pipefail
cd "$(git rev-parse --show-toplevel)"

log_dir=${NEXTEST_TIERED_LOG_DIR:-target/nextest-tiered}
mkdir -p "$log_dir"
fast_log=$log_dir/fast.log
release_log=$log_dir/release.log

echo "==> [1/2] cargo nextest run --cargo-profile test-fast --workspace --all-targets --no-fail-fast $*" >&2
cargo nextest run --cargo-profile test-fast --workspace --all-targets --no-fail-fast "$@" 2>&1 | tee "$fast_log"
fast_status=${PIPESTATUS[0]}

# Parse nextest's per-test result lines:
#   "  FAIL [ 0.016s] ( 68/24991) <binary-id> <test name>"
# and turn them into release target flags plus an exact filterset.
plan=$(python3 - "$fast_log" "$log_dir/fast-failures.txt" <<'PY'
import re, shlex, sys
log, out = sys.argv[1], sys.argv[2]
ansi = re.compile(r"\x1b\[[0-9;]*m")
line_re = re.compile(r"^\s+([A-Z][A-Z-]*)\s+\[\s*[\d.]+s\]\s+(?:\(\s*\d+/\s*\d+\)\s+)?(\S+)\s+(\S.*?)\s*$")
ok = {"PASS", "SKIP", "SLOW", "START", "RETRY", "TRY", "LEAK", "CANCEL", "SETUP"}
fails = []
for raw in open(log, encoding="utf-8", errors="replace"):
    m = line_re.match(ansi.sub("", raw))
    if not m or m.group(1) in ok:
        continue
    key = (m.group(2), m.group(3))
    if key not in fails:
        fails.append(key)
with open(out, "w") as f:
    f.writelines(f"{b} {t}\n" for b, t in fails)
if not fails:
    sys.exit(0)
flags, kinds = [], {"bin": "--bin", "example": "--example", "bench": "--bench"}
for binary, _ in fails:
    if "::" not in binary:
        flag = ["--lib"]
    else:
        rest = binary.split("::", 1)[1]
        kind, _, name = rest.partition("/")
        flag = [kinds[kind], name] if name and kind in kinds else ["--test", rest]
    if flag not in flags:
        flags.append(flag)
expr = " | ".join(f"(binary_id(={b}) & test(={t}))" for b, t in fails)
print(" ".join(shlex.quote(a) for f in flags for a in f), "-E", shlex.quote(expr))
PY
)

fail_count=$(wc -l < "$log_dir/fast-failures.txt" | tr -d ' ')
if [ "$fail_count" = 0 ]; then
    if [ "$fast_status" != 0 ]; then
        echo "==> test-fast run failed before reporting test results (build error?); see $fast_log" >&2
        exit "$fast_status"
    fi
    echo "==> all tests passed under test-fast; nothing to confirm under --release" >&2
    exit 0
fi

echo "==> [2/2] re-running $fail_count failing test(s) under --release" >&2
eval "set -- $plan"
cargo nextest run --release --workspace --no-fail-fast "$@" 2>&1 | tee "$release_log"
release_status=${PIPESTATUS[0]}

python3 - "$log_dir/fast-failures.txt" "$release_log" "$log_dir/release-failures.txt" <<'PY'
import re, sys
fast = [l.rstrip("\n") for l in open(sys.argv[1]) if l.strip()]
ansi = re.compile(r"\x1b\[[0-9;]*m")
line_re = re.compile(r"^\s+([A-Z][A-Z-]*)\s+\[\s*[\d.]+s\]\s+(?:\(\s*\d+/\s*\d+\)\s+)?(\S+)\s+(\S.*?)\s*$")
ok = {"PASS", "SKIP", "SLOW", "START", "RETRY", "TRY", "LEAK", "CANCEL", "SETUP"}
rel = []
for raw in open(sys.argv[2], encoding="utf-8", errors="replace"):
    m = line_re.match(ansi.sub("", raw))
    if m and m.group(1) not in ok:
        k = f"{m.group(2)} {m.group(3)}"
        if k not in rel:
            rel.append(k)
open(sys.argv[3], "w").writelines(f"{k}\n" for k in rel)
only_fast = [k for k in fast if k not in rel]
print(f"==> {len(fast)} failed under test-fast; {len(rel)} also fail under --release; "
      f"{len(only_fast)} pass under --release (test-fast only)", file=sys.stderr)
for k in rel:
    print(f"    FAIL {k}", file=sys.stderr)
PY
exit "$release_status"
