# Adventure and Omen casting permissions

These are observations from the first linked-face run against the 2026-12-27 snapshot. The IDs below are row numbers in that frozen joined snapshot. They are not Scryfall card IDs. Each pair uses the same printed card and a different permission. Multiple failing rows may represent one engine defect.

## Reproduce

From the repository root, with the joined snapshot and built card catalog available, run

```sh
python3 scripts/rulings_corpus.py --family adventure --out output/adventure-check
python3 - <<'PY'
import json
ids = {1820, 1826, 7392, 7399, 34507, 35287, 39052, 42039, 76633}
for row in map(json.loads, open("output/adventure-check/observed.jsonl")):
    if row["id"] in ids:
        print(row)
PY
```

The runner returns a failing status when any selected assertion fails. Inspect the result rows even when the process exits nonzero.

## Instant or sorcery permission misses the chosen spell

The fixture starts with the linked card in hand, no mana and a decision maker that accepts the free cast and chooses the inset by name. It invokes the engine's one-shot free-cast effect. Both spells below can be cast without any targets. In particular, Claim Territory allows a search for zero cards.

| Physical card and chosen spell | Nonland filter | Instant or sorcery filter |
| --- | --- | --- |
| Altar of Bhaal → Bone Offering | 1820 passed | 1826 failed |
| Bloomvine Regent → Claim Territory | 7392 passed | 7399 failed |

The expected result in both columns is one stack entry with the chosen spell's name, the physical card's stable ID, the linked-half casting method and zero mana spent. The right column left the stack empty. The revised fixture also checks that a regular spell of the same type is accepted. That extra control was added after these initial observations.

**Root cause hypothesis.** In `src/effects/player/runtime_helpers.rs`, `effect_driven_cast_options_inner` passes a projected second face to `matches_filter`. In `src/filter/subject.rs`, `calculated_chars` can read the live hand object's current characteristics by ID. The projected spell and the physical front share that ID, so this lookup may replace the projected spell types with those of the front. Confirm by tracing the types at the filter boundary. This scenario exercises the effect-driven cast path only.

## Land front prevents a nonland Adventure cast

The same nonland free-cast fixture produced zero stack entries for each of these cards. The expected result is the Adventure on the stack, with no land play consumed.

| Ruling | Land | Chosen Adventure |
| --- | --- | --- |
| 34507 | Ishgard, the Holy See | Faith & Grief |
| 35287 | Jidoor, Aristocratic Capital | Overture |
| 39052 | Lindblum, Industrial Regency | Mage Siege |
| 42039 | Midgar, City of Mako | Reactor Raid |
| 76633 | Zanarkand, Ancient Metropolis | Lasting Fayth |

**Likely cause.** The early `object.is_land()` guard in `effect_driven_cast_options_inner` returns an empty list before considering the linked face. The guard is visible in the source, but a fix has not been tested. A regression check should keep ordinary lands ineligible while allowing their castable nonland halves. The tests check stack contents, not the land-play counter.

The copy scenarios now put an already announced spell directly on the stack to isolate copy resolution. A failed cast during setup cannot independently establish a copy-resolution bug.
