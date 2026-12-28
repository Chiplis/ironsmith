# Remaining December ruling failures

The [original audit](FINDINGS.md) had 3,111 failed checks. The [first repair pass](FIXES.md) verified 1,169 native recoveries and Splash Portal in the blink pilot. This follow-up selected the other 1,941 failures, representing 1,925 card–ruling pairs across 369 test families. It did not rerun the full corpus.

## Evidence

- [Per-check comparison](../../../../output/remaining/triage.csv) contains the exact ruling, original assertion, initial diagnosis, second review, baseline outcome, test-only comparison, updated outcome and reverse-order replay.
- [Outstanding checks](../../../../output/remaining/outstanding.csv) keeps unresolved assertions, unavailable actions and inconsistent outcomes separate from passes.
- [Control checks](../../../../output/remaining/regressions.csv) cover initially passing scenarios and previously verified fixes. A failure here needs separate follow-up even if the original failing case passes.

The reviewers used the failure's first observable cause for classification. An engine label includes parsing, lowering and execution. A fixture label means the setup, decision maker or assertion needed correction. Mixed cases exposed problems in both. Obsolete indicates a conflict with newer rules or Oracle text. The original ruling remains in the table. The review column records a second reader's opinion at review time, before later changes. A disagreement or an uncertain review warrants reading both notes. Neither is a separate gameplay result.

The comparison distinguishes checks already passing on the baseline build, checks where changing the fixture alone was sufficient, and checks that needed an updated engine or card definition to pass. The last category may also involve a test correction. The runner matches snapshot row, family and scenario before comparing statuses. It never treats a successful process exit as proof that individual assertions passed. Repeated checks can exercise the same engine defect.

## Recreate the selection

Use the frozen December snapshot and its original plan. The verified pilot record identifies the independently rerun `blink::r61873` case. From the repository root, select a fresh output directory.

```sh
python3 scripts/rulings_followup.py \
  --ledger output/rulings-report/ledger.jsonl \
  --verified output/rulings-fixes/results.jsonl \
  --verified output/remaining/verified-pilot.jsonl \
  --plan output/corpus-base28/plan.jsonl \
  --out output/remaining-recheck
```

After building the local card catalog, use the selected plan with the [native runner](README.md). Capture the individual results.

```sh
PYTHONPATH=scripts python3 - <<'PY'
from pathlib import Path
from rulings_corpus import run
from rulings_replay import select_failures
folder = Path("output/remaining-recheck")
if run(folder / "plan.jsonl", folder / "observed.jsonl"):
    raise SystemExit("Runner did not complete")
failed, _ = select_failures(folder)
print(f"{len(failed)} failed assertions")
PY
```

The generated reports and refreshed local card definitions are workspace files. The original ledger remains unchanged.
