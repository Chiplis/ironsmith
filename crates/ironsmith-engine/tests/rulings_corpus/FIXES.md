# Focused ruling fixes

This follow-up covers the defects called out in the [December audit](FINDINGS.md) and related failures in the same engine paths. The audit remains the baseline. Its pass rate and failure count have not been recomputed.

## Highest priority checks

| Original symptom | Shared change | Independent evidence |
| --- | --- | --- |
| Death’s Approach overflowed the stack while reading a graveyard | Resolve recipient-relative counts in the power and toughness layer after control changes. | 15883 now checks the original creature and a second creature that changes controller, reaches zero toughness and dies. |
| Splitting meld events indexed beyond the destination array | Use the actual event objects to determine trigger multiplicity and retain all physical movement receipts. Use normal defender selection for creatures entering attacking. | 3406, 3411, 28223, 42094, 42195, 42788 and 42799 cover different pairs and a Mimic Vat interaction. A separate observer checks one entry, one death and two physical arrivals. |
| Primal Surge repeated a prompt about the same card | The compiler includes the preceding producer in the repeated process. A successful optional action determines whether to continue. | 50117–50119 check triggers, choices and stopping. Additional cases cover an empty library, an instant on top, declining immediately and accepting three consecutive permanents. |

The additional cases are in [verifycritical.rs](verifycritical.rs). The pilot [Splash Portal test](../complex_rulings/blink.rs) is enabled by default. A failed return no longer publishes the old tagged input as a new battlefield object.

## Other affected interactions

- **Cast permissions and costs.** Plot and airbend fix printed X when the alternative price omits X. Granted flashback preserves the chosen price for either split half. Effect-driven casts evaluate the selected spell face, retain the originating restriction, and can offer fuse from hand. Guile offers the spell immediately without creating a later permission.
- **Selections and resolution.** Modes and targets use the same printed order. The engine keeps target slots when one target becomes illegal and shares the intended amount across coordinated damage. Divided damage, prevention and counter assignments have separate controls.
- **Linked objects.** Borrowed abilities use acquisition-specific links. An unlinked mana-value price cannot be paid. Mairsil, Izzet Chemister, Prototype Portal and Crew exercise different parts of that path.
- **Costs, triggers and history.** The predefined Powerstone token now has a single source of mana output. The compiled token factory already did. Harvest Wurm checks whether the graveyard payment is possible. Combat triggers distinguish simultaneous hits from per-creature damage and preserve past attacks after a player leaves.
- **Characteristics and events.** Tests cover Devoid outside ordinary zones, type replacement on copies, reconfigure timestamps, the timing of Fabricate, simultaneous token entries, and the difference between a card and a token in a graveyard.
- **Current state and history.** Dimir Strandcatcher (17092) counts defenders still present when its ability resolves. Galvanizing Tenor (25770) still counts past attacks against departed opponents. Case of the Gorgon's Kiss (10014) checks a card's type on arrival in the graveyard. A death check still uses the creature's battlefield type.
- **Multiplayer and alternative faces.** Predatory Advantage (49900) checks each opponent separately on a shared end step. Discover the Impossible (17310) can offer an eligible Adventure instant from face-down exile while excluding an ineligible sorcery.

## Verification

All 9,895 focused checks passed across 9,760 distinct card–ruling pairs, 3,284 cards and 54 families. All 1,169 previously failing checks passed alongside 8,723 previously passing checks and three new critical controls. The reverse-order replay passed all 1,172 former failures and new controls. Separately, all 50 blink pilot checks passed, including Splash Portal (61873).

The focused run uses the original snapshot and selected Rust fixture modules linked against the rebuilt engine. The harness records individual assertions separately from its own exit status. The second pass reverses card and scenario order and uses two workers. The original full corpus was not rerun.

The [focused plan](../../../../output/fix-final7/plan.jsonl) and [reverse-order plan](../../../../output/rulings-fixes/verification-plan.jsonl) record the exact selections. The [replay results](../../../../output/rulings-fixes/verified.jsonl) can be joined to the comparison by snapshot ID and family.

All 129 targeted engine unit tests passed on the final build, including the animated land and token controls. Other passing checks included four November rules tests, three targeting tests, four grammar tests, ten compiler runtime tests and 23 tests of the Python tooling.

The local catalog refresh covered 96 generated definitions. These files are ignored by Git. Rebuild the catalog on a clean checkout before testing compiler changes.

Use the frozen snapshot and rebuilt catalog described in the [runner notes](README.md). To run just the extra crash and repeat controls and the blink regression from the repository root, use

```sh
python3 scripts/rulings_corpus.py --family verifycritical --out output/critical-controls
cargo test -p ironsmith-engine --test complex_rulings -- --exact blink::r61873
```

[Focused results](../../../../output/rulings-fixes/focused.csv) list each snapshot ID, card, family, scenario, original outcome and new outcome. Repeated rulings are separate checks. Changes to test setup also affect the comparison. In particular, the Konda’s Banner fixture now clears the intended creature subtypes, the Effigy case dispatches actual lore events, and the Adventure test explicitly chooses between competing replacements. The focused counts cannot be extrapolated to the rest of the catalog.
