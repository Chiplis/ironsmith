# Amass misses the zero-power entry trigger

In wave 2, 60 ruling rows failed the same [shared amass test](amass.rs). Representative snapshot IDs are 1744 (Goblin), 3964 (Orc), 38220 (Sliver), and 2426 (Zombie). This exercises the keyword action independently of the surrounding card text.

The player starts with no Army and the opponent controls an Army. Two observers watch creature entries with power exactly zero or exactly two. Amassing two creates the correct black Army token, leaves the opponent's Army untouched, and puts two counters on the new token, which becomes 2/2. The zero-power observer should have triggered once when the token entered as a 0/0. Its actual queue count was zero. The assertion stops there, so this run does not establish which other observers fired.

[Amass execution](../../src/effects/tokens/amass.rs) creates the token before placing counters. In [zone-change trigger matching](../../src/triggers/zone_changes/zone_change_trigger.rs), inspect `uses_snapshot` and `trigger_count_with_context`. An ordinary entry from any zone can read the destination object's current power after counters have been placed. Verify the event-time characteristics at the point the queued event is matched, including when the keyword action resolves on the stack.

Reproduce with `python3 scripts/rulings_corpus.py --family amass --out output/amass-check` from the project root using the joined snapshot and built card catalog. Inspect the `entry_*` results in `observed.jsonl`.
