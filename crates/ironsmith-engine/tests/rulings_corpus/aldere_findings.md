# Independent review of wave 26i

- **3223, Archmage's Newt.** After a saddled Newt deals combat damage, Mind Spring cast from the graveyard with flashback {0} reaches the stack with X = 3. It should be 0. The decision maker clamps to the offered limits. The control uses the unsaddled printed cost and the same mana pool.
- **3406, 3411, Argoth.** Both tests panic during the meld scenario in events/zones/zone_change.rs:218. A result list with one element is indexed at 1. The event iteration includes extra snapshots, so equal result and object counts alone do not guarantee the index is valid. This blocks testing Titania's permanent animation and repeated counter placement. It is one engine panic, with neither downstream rule verified.
- **3420, Argothian Wurm.** All three players control lands. The all-decline case passes, but when B sacrifices, C never receives an offer. The compiled ForPlayersEffect sets stop_after_first_happened to true. Later players must still be offered the choice.
- **3734, Aryel.** Activation unavailable with an untapped Aryel free of summoning sickness, black mana, five untapped Knights and a 2-power target. This prevents reaching the resolution check. Investigate X-dependent target filtering during action generation. The fixture now explicitly refreshes the board before checking.

The original 3467 Anchor failure was a decision-maker error. A combined one-or-two-card selection defaulted to one even when the test intended two.
