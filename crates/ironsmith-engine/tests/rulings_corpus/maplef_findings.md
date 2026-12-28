# Maple F independent verification

Wave 27e reported 17 failures in 67 scenarios. These are observations from the first run. The revised tests have not been rerun locally.

## Likely gameplay failures

- **48958 Phyrexian Splicer.** Both creatures were targeted while the first had flying. Removing that ability before resolution left the second creature without flying. The legal second target should still receive it.
- **48959 Phyrexian Totem, 49403 Plasma Caster and 49510 Polis Crusher.** A creature Totem was dealt three damage and was exiled before resolution. Its controller did not sacrifice the required three permanents. The Caster left after targeting the blocker and neither damage nor exile occurred. The monstrous Crusher left after its combat damage trigger had been stacked and the enchantment survived. Check last known characteristics and attachment context. The nonmonstrous Crusher control, the removed-blocker case 49404 and Negator 48934 were consistent with the rulings.
- **49289 Plague Reaver.** After the delayed upkeep trigger resolved, the Reaver reported its owner A as controller instead of B. The rerun checks the zone first to distinguish a failure to return from a controller error. The early departure case 49290 passed.
- **49580, 49581, 49584, 49585 Polukranos.** X was three, the source gained three counters, and one and two damage were assigned to two opposing 2/6 creatures. The second creature took four, even when the first left. With infect the targets did receive one and two −1/−1 counters, yet Polukranos received zero damage instead of one. Check the recipient of the return damage. A new assertion checks the stored allocations before resolution.
- **49694 Port Razer.** After damaging B and resolving its untap trigger, the untapped attacker was rejected when declaring a second attack against B’s planeswalker. In rules/combat.rs, can_attack_target_with_view passes only the battle distinction to can_attack_defender_kind_with_view, which applies the defending-player check to planeswalkers too.

## Pending controls

- **49208** avoided a duplicate mana trigger but produced a total of one mana instead of three. Retest with the direct mana activation and verify Loot actually tapped.
- **49212** exiled one card. The decision maker now explicitly chooses zero targets. The original boolean decline did not determine optional targets.
- **49458** returned both lands to the correct player but left Forest on top in both orders. Retest by reversing the engine’s actual ordering context rather than submitting old object IDs.
- **49459 and 49460** cancelled on object selection before magecraft could be assessed. Select a count of two as well as identifying both sacrifice candidates.
- **49478 and 49479** cancelled on a joint mode and payment proposal despite sufficient mana. The fixture now explicitly selects entwine if offered. If cancellation precedes that prompt, inspect game_loop/priority_cast.rs and conditional_mode_range_for_pending. The resolution expectations are untested.
