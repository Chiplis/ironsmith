# Rulings conformance pilot

Each Rust test probes a specific claim from one Wizards ruling. The fixture
in [pilot.jsonl](pilot.jsonl) was selected from the [Scryfall rulings dump](https://data.scryfall.io/rulings/rulings-20261227100033.jsonl.gz)
and the local December 27, 2026 card catalog. It includes the original
comment, date, Oracle ID and compiler input. IDs such as `r26420` are
permanent local keys assigned from the first snapshot. Never renumber them
when the feed changes. Compare the Oracle ID, publication date and exact
comment to identify a ruling across snapshots.

## Running from the repository root

```sh
# Offline Rust suite or one focused regression
cargo test -p ironsmith-engine --test rulings
cargo test -p ironsmith-engine --test rulings casting::r9725 -- --exact

# Offline run with manifest checks and machine-readable output
python3 scripts/rulings_pilot.py

# Refresh the index and check whether the pinned scenarios need review
python3 scripts/sync_rulings.py --changes output/rulings-changes.jsonl
python3 scripts/rulings_pilot.py --check-against output/wotc-rulings.jsonl

# Tooling tests
python3 -m unittest discover -s scripts -p 'test_*rulings*.py'
```

The sync step expects a local cards.json and accepts `--input FILE` for
a saved Scryfall bulk download. It filters to `source == "wotc"`, collapses
exact duplicates and preserves unmatched Oracle IDs. On first sync every
entry counts as added. A changed comment appears as a removal and an addition.

The runner writes **output/rulings-pilot.jsonl** with a test name, status and
fixture per row. A failing, missing, repeated or unexpected test fails the run.
The optional source check stops before Cargo on missing rulings, renamed
cards or changes to the pinned compiler input. Secondary face costs and
types in mana.rs are hand-authored and require separate review on updates.

## What the pilot measures

Ten authors selected 50 distinct texts per group that could be exercised
with reusable setups. Separate reviewers checked the selected claims and
controls. The 500 texts remain distinct after removing punctuation,
whitespace and case differences. They cover 493 Oracle IDs. Similar rules
can have different wording or name different cards. The selection favors
repeatable mechanics and cannot estimate the defect rate across all cards.

| Group | Observable checked |
| --- | --- |
| blocking | Required attacks, taxes, menace, cumulative blocks and protection from blockers |
| casting | Trigger ordering and outcomes before resolution and after countering the spell |
| cost | Cost quotes with reductions, activation restrictions and colored components |
| death | Trigger counts for simultaneous lethal damage, with different controllers and tokens |
| land | Play limits, timing, alternate zones, land types and tapped entry |
| life | Life changes, event counts, replacement effects and trigger discovery |
| mana | Mana value after payment, across zones, linked faces and snapshots |
| stats | Calculated power and toughness before and after changing the game state |
| target | Legal target sets and selected resolution consequences |
| timing | Activation availability with tap or untap symbols and fresh creatures paying costs |

The compiler builds the subject from the frozen card block. Supporting
objects can be synthetic. A pass only covers the exercised clause. For
example, life tests supply life-change effects directly, death tests stop
at the trigger queue, timing checks action availability, and mana tests
supply payment state. These do not certify all gameplay paths for a card.

To investigate a failure, compare the printed comment with the exact test,
validate controls and preconditions, then isolate compilation, runtime or
fixture behavior. Preserve the original expectation when fixing a confirmed
engine issue. New rulings need authored scenarios and independent review.
Sync never updates expectations automatically.

## December 27, 2026 baseline

All 500 cases passed the reviewed pilot in 96.15 seconds of debug test time,
with zero skipped or missing results. No engine defect was reproduced.
Examples include [the cast trigger surviving a counterspell](casting.rs#L237),
[Zirda preserving a red requirement](cost.rs#L439), and
[Ghirapur Orrery respecting land timing](land.rs#L74).
