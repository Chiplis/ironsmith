# Loyalty ruling review

## Chandra, Fire Artisan (10804)

In wave 12a, two simultaneous one-damage attackers produced two triggers. The ruling calls for one trigger for the two counters removed together. The single-source damage checks (10801, 10803) passed. The likely cause is in `src/rules/damage_assignment.rs`. Each damage assignment prepares a separate loyalty removal event for the same planeswalker. The fixture now also checks the resulting loyalty and the source of every trigger.

## Ajani, Nacatl Avenger (1338)

The no-red and single-Cat controls passed. With Raging Goblin and Doubling Season, the queue contained one trigger instead of two. The compiled program tests whether token creation happened. `src/effects/composition/reflexive_trigger.rs` registers one trigger per successful instruction. The revised fixture checks the number of Cats before counting triggers to distinguish an error in token creation from one in trigger multiplicity. The original run stopped before the Divine Visitation check. Ruling 1346 now exercises targeting and the response window independently of the replacement cases.

## Corrections awaiting rerun

Jace's pile choice used a boolean prompt and the multi-card cast choice was limited to one card by the test. Nicol Bolas's opponents had only one legal choice each, so the test never observed a decision. Rowan's first emblem copied the setup activation for the second emblem, and Stifle targeted the permanent instead of the activated ability on the stack. These initial results do not establish additional engine defects.
