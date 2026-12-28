## Zevlor copies with an illegal recipient

Wave 13b, ruling 76754. In a three-player game Alice casts Giant Growth on Bob’s creature while Carol has no permanents. No possible recipient for Carol is legal. The delayed trigger left two spells on the stack instead of just the original. Creating a copy still targeting Bob’s creature would double the effect incorrectly.

Related observations in 76755 and 76758 showed a copy targeting Bob’s creature (object 2) instead of Carol’s (object 3). The fixture now requests Carol’s creature explicitly whenever prompted. Player-only Lava Spike copies and exclusion of spells with multiple targets passed in 76760 and 76762. The countered-original case 76759 previously bypassed completed-cast bookkeeping and now goes through a real cast. Recheck these cases after rebuilding.

The compiled Zevlor program chooses a recipient, creates a copy, then attempts a fixed retarget. Inspect the handling of ObjectOrPlayer in effects/helpers.rs and the OneToFixed branch in effects/stack/retarget_stack_object.rs. The latter skips an illegal assignment while leaving the already-created copy on the stack.
