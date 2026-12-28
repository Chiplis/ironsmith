# Wizards ruling corpus

Read the [prioritized findings](FINDINGS.md) and the
[searchable diagnostics](../../../../output/rulings-report/checks.html).
The generated files live under output and can be recreated locally.

Each joined snapshot row identifies one Oracle ID, publication date and exact
comment. Identical comments on different cards remain separate. The numeric
row ID is local to the snapshot. Do not compare IDs between snapshots.
The fixture index in scripts/ruling_fixtures_20261227.txt contains one
96-bit content fingerprint per original row, in order. Selectors and Rust
fixtures use the original ordinal, or zero for new or revised rulings.
Reports and --id always use the supplied snapshot's current row number.
Keep the index fixed across imports. To add cases for new data, match the
card and ruling text in a selector.

## Run from the repository root

Use a matching cards.json and the compiled catalog under web/ui/public/cards.
For the December 27 run, the offline bulk input was the Wizards subset of
Scryfall's rulings export, filtered by scripts/sync_rulings.py. Keep the
original snapshot to reproduce row numbers. Omitting --input fetches the
current export and can change row numbers. The joined snapshot for this run
has SHA-256 `d7db44695cea0f1b0f449f380b978c6eff7080e98f2c1bbe902778a0f7153dce`.
The deck validation suite also requires Node to run the lobby validator.

```sh
snapshot=output/wotc-rulings-20261227.jsonl
python3 scripts/sync_rulings.py --input /tmp/ironsmith-rulings-20261227100033.jsonl.gz --out "$snapshot"
python3 scripts/rulings_pilot.py --check-against "$snapshot"
python3 scripts/rulings_pilot.py --complex --check-against "$snapshot"
python3 scripts/ruling_families/partners.py "$snapshot"
cargo test -p ironsmith-web-session --lib partners_deck_corpus -- --ignored --nocapture
python3 scripts/rulings_opening.py "$snapshot"
cargo test -p ironsmith-web-session --lib opening_ruling_corpus -- --ignored --nocapture
python3 scripts/rulings_corpus.py --snapshot "$snapshot" --out output/corpus-full
python3 scripts/rulings_report.py --snapshot "$snapshot" output/corpus-full output/rulings-partners-deck output/rulings-opening
```

Continue to the report after assertion failures. Check for a completed run
before relying on any output directory. The pilot commands write their own
results to output. Both planners reuse completed pilot observations keyed by
the exact triple. Rerun pilots after engine changes. The regular Rust test
target catches individual panics to continue processing. Its exit status
alone cannot establish a pass. The Python runner checks each response
against the plan and exits nonzero for failures or incomplete observations.

## Replay failed native checks

```sh
python3 scripts/rulings_replay.py output/corpus-full --out output/rulings-replay
```

This reads the saved plan and observations, requires a matching response
for every planned case, reverses both card and case order, and uses two
workers by default. Inspect replay.jsonl for both diagnostic strings and
the repeated status. Keep the same engine build, catalog and fixtures for
this comparison. The command checks for repeatability. A consistently
wrong fixture can also fail twice. Rerun pilots and web tests separately.

## Work on a subset

```sh
python3 scripts/rulings_corpus.py --family adventure --out output/adventure
python3 scripts/rulings_corpus.py --family adventure --retry output/adventure/ledger.jsonl --out output/retry
python3 scripts/rulings_report.py output/adventure output/retry
```

Use --id repeatedly for individual snapshot rows or --plan-only to inspect
the selected scenarios. A watchdog stops the test process after a job exceeds
RULINGS_TIMEOUT_SECONDS (default 60). Unreturned results remain missing.
Use RULINGS_WORKERS to limit concurrency (default 6, capped at available
parallelism). The Python runner defaults RUST_MIN_STACK to 256 MiB for
the test build's nested resolution programs. Set RULINGS_WORKERS=1 to
reproduce a case serially.
The report merges runs oldest first, replacing results for the same family
and row. A removed selector leaves an old observation in an incremental
report. Always use a clean full run for definitive counts.

## Interpret the results

* Inspect output/rulings-report/ledger.jsonl for per-row checks and diagnostics.
  failures.jsonl contains assertions to investigate. failure_groups.jsonl
  groups them by family, scenario prefix and first diagnostic line, with a
  representative ID and all associated snapshot rows. Reproduce with controls,
  inspect the fixture and reconcile conflicting or superseded rulings before
  attributing a defect. Many rows may expose one bug.
* shared_only.jsonl lists checks that exercise a common mechanic through a
  representative interaction. A subject_read label only confirms that the
  scenario accessed the compiled definition. Read the scenario to determine
  which clauses it exercises. Older checks without instrumentation remain
  unclassified. No passing assertion establishes complete card correctness.
* The physicalcard family tests stable identity and, where applicable,
  face changes on notes or empty text. Those controls never make printing
  trivia a passing gameplay result. Inspect non_gameplay.jsonl and
  source_issues.jsonl for reasons. Unsupported actions may run up to the
  missing decision, or use a finite control for an unbounded instruction.
* remaining.tsv includes unassigned, missing and fixture-error rows. The ledger
  separately identifies paper-only notes, unusable source text and Oracle IDs
  missing from the local catalog. None counts as a passing test.
* Add a Python selector in scripts/ruling_families and a same-named Rust module
  here. Register it in main.rs. Supply independent expected outcomes, controls,
  and actual game-state assertions. Prefix representative cases with shared:.
  Avoid unbounded numeric choices in a decision maker. Use explicit X values.
