## Block and attack restrictions in wave21e

- 895 and 902. Both Aether Web and Aetherflame Wall correctly let the blocker block either attacker before it gains shadow. With shadow it should block neither, but the check fails. The shadow test in rules/combat.rs allows a matching shadow attacker through the shadow restriction even when the blocker treats attackers as lacking shadow.
- 18643. After Droning Bureaucrats resolves for X=0, at least one zero-mana-value creature can attack. Split existing and later entry assertions for retest. Check zero-value filters and duration.
- 33452. Intimidation Bolt prevents the surviving 3/4 it damaged from attacking as well as the other creature. Its target should be exempt.
- 73991. Wakestone Gargoyle's ability does not permit declaring the original and later defender together after summoning sickness was cleared. Split those checks and used a printed late defender to isolate the issue.
- 74186. With a must-attack creature, no attackers correctly fails before activating War Tax. It still fails after X=0, even though payment is optional. Check mandatory attacker validation when a zero cost is present.

42523 was an unhandled fixture branch, now implemented with player, planeswalker and battle controls.
