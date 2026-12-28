# A God counts its own mana symbols too early

Wave 2 found 19 failures in [the God replacement scenario](domain.rs). The observer makes entering creatures enter tapped and separately triggers on creature entry. The observer has no mana cost and contributes no devotion.

| Snapshot example | Devotion before entry | Threshold | Expected entry | Actual |
|---|---:|---:|---|---|
| Athreos, God of Passage (4108) | 5 | 7 | Untapped | Tapped |
| Erebos, Bleak-Hearted (21155) | 4 | 5 | Untapped | Tapped |

The lower devotion control passed. Each God correctly becomes a creature once on the battlefield, and the corresponding creature-entry trigger scenarios passed. The error occurs when the God would reach the threshold only by counting its own mana symbols. The replacement must use the pre-entry devotion. The failing assertion precedes the final higher-devotion control.

The likely cause is the distinction between projecting a permanent's characteristics and counting permanents already in play. The [replacement matcher](../../src/events/zones/matchers.rs) uses a prospective game. [Entry projection](../../src/events/zones/enter_battlefield.rs) calls `project_battlefield_entry`, which adds the incoming object to that game's battlefield. [Devotion counting](../../src/game_state/mana_and_permissions.rs) sums symbols on permanents controlled in that game. Check whether the projected entrant should be excluded from this count while evaluating replacement filters.

Reproduce with `python3 scripts/rulings_corpus.py --family domain --out output/domain-check` from the project root using the joined snapshot and built catalog. Compare `replacement:*` with `trigger:*` results in `observed.jsonl`.

The separate Solid Ground failures (60614 and 60620) were fixture errors. Its replacement ability adds an extra counter to the shared earthbend-2 setup. The fixture now expects three counters while retaining the color and land type checks.
