# Remaining December ruling failures

The [original audit](FINDINGS.md) had 3,111 failed checks. The [first repair pass](FIXES.md) verified 1,169 native recoveries and Splash Portal in the blink pilot. This follow-up selected the other 1,941 failures, representing 1,925 card–ruling pairs across 369 test families. It did not rerun the full corpus.

## Verified results

Both replay orders passed all 1,941 checks across 1,364 cards. Every check accessed its subject card. All 2,399 disjoint controls passed, including 99 shared-mechanic checks that do not load the individual subject. A separate [independent replay](../../../../output/remaining/independent13.jsonl) covered all 64 distinct failures from the previous two builds and two controls. All 66 passed.

| Reviewed cause | Checks |
| --- | ---: |
| Engine or compiler | 1,603 |
| Fixture | 188 |
| Engine and fixture | 53 |
| Historical discrepancy resolved under current rules or Oracle text | 94 |
| Disputed pending clarification from r/AskAJudge | 3 |

These are classifications of checks. Several checks can exercise the same underlying bug, and the review notes include intermediate hypotheses. Of the 97 historical discrepancies, 94 are resolved under current rules or Oracle text. These cover 72 modal double-faced cards, 10 enchantments with special casting timing, five Odyssey Eggs and seven individual cards. The [focused replay](../../../../output/remaining/updated87results.jsonl) covered the first 87, including the strengthened Egg timing checks.

## Disputed rulings

The following three cases remain open pending clarification from r/AskAJudge. The tests pass under the engine's current interpretation. The [dispute list](../../../../output/remaining/disputed.csv) preserves each original ruling and the reasoning behind the current expectation.

| Ruling | Question | Current test expectation |
| --- | --- | --- |
| 30177 · Headliner Scarlett | Can the player still look at the face-down card after the turn ends? | Looking remains allowed under CR 406.3. Playing it no longer is. |
| 32231 · Idol of False Gods | Does gaining the eighth counter after losing abilities restore annihilator 2? | No. The test uses the original static ability timestamp under CR 613.7a. |
| 67613 · The War Doctor | Does the ability trigger when the Doctor phases out with another permanent? | Yes under CR 603.10b. The phased-out Doctor receives no time counter. |

## Examples of fixes

Examples include keeping the acting player distinct from a trigger's player during permanent returns, charging the correct price for airbent cards, collecting simultaneous sacrifice choices before moving permanents, and crediting copied counters to the player instructed to put them. The Reap fixture now chooses targets by role. The revised test passed on two earlier versions of the engine. The Narci fixture now resolves the sacrifice trigger and the chapter trigger separately.

## Evidence

- [Per-check comparison](../../../../output/remaining/triage.csv) contains the exact ruling, original assertion, initial diagnosis, second review, baseline outcome, intermediate fixture probes, updated outcome and reverse-order replay.
- [Outstanding checks](../../../../output/remaining/outstanding.csv) keeps unresolved assertions, unavailable actions and inconsistent outcomes separate from passes.
- [Historical conflicts](../../../../output/remaining/conflicts.csv) separates current behavior from the older ruling. A pass there applies to the current test. For example, the [Hobbit rules update](https://magic.wizards.com/en/news/announcements/the-hobbit-update-bulletin) changed which mana-producing abilities can be activated while casting. For Idol of False Gods the comparison follows rules 613.6 and 613.7a of the [November rules](https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt) and retains the conflicting [release note](https://magic.wizards.com/en/news/feature/modern-horizons-3-release-notes).
- [Control checks](../../../../output/remaining/regressions.csv) cover initially passing scenarios and previously verified fixes. A failure here needs separate follow-up even if the original failing case passes.

The reviewers used the failure's first observable cause for classification. An engine label includes parsing, lowering and execution. A fixture label means the setup, decision maker or assertion needed correction. Mixed cases exposed problems in both. Obsolete marks a historical ruling resolved under current rules or Oracle text. Disputed marks an interpretation still awaiting clarification. The original ruling remains in the table. The review column records a second reader's opinion at review time, before later changes. A disagreement or an uncertain review warrants reading both notes. Neither is a separate gameplay result.

The initial replay records what already passed on the baseline build. The historical fixture probe ran an earlier version of the revised tests against the original engine and card definitions. It helps separate test corrections from engine fixes at that point. The intermediate fixture probe ran revised tests for the 388 failures still present at resumption against the resumed engine. Blank cells indicate checks outside that probe. Later changes to tests, code and definitions mean these comparisons cannot establish causality for the final build.

The comparison checks the snapshot row, family and scenario for each result. Seven draft checks retained their original row and ruling but gained executable scenarios for Cogwork Spy, Lore Seeker and Spire Phantasm. A missing result or a disagreement between replay orders cannot count as a pass. Several checks can exercise the same engine defect.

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
