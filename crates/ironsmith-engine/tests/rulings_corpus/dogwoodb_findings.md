# Wave 23d independent review

* **13350 Corpse Explosion.** With only Tarmogoyf, a land and an artifact in graveyards, exiling the creature to pay the additional cost caused two damage, not the three power it had immediately before exile. Check how additional-cost snapshots evaluate characteristic-defining abilities.
* **13428 Corruption of Towashi.** Observed two triggers where one was expected. An incubator entering front face should not trigger the ability, and transforming it should trigger it once until a draw is accepted. Rerun separates creation and transformation to identify which event fires extra.
* **13482 Cosmic Rebirth.** The return-to-hand branch left the targeted permanent card in the graveyard. Added separate diagnostic for declining a mana value three permanent versus the mana value four case.
* **13837 Crafty Cutpurse.** A stolen Jace Illusion remained on the battlefield after its controller cast Giant Growth targeting it and resolved the top entry. Check the token's sacrifice instruction. Added a source identity assertion.
* **13870 Craig Boone.** Doubling Season produced four quest counters, verified before checking the stack. Only one reflexive trigger was put on the stack instead of two. The three-total control (one old plus two new) correctly generated one trigger.

Excluded from these observations are 13835 (misnamed Kiki-Jiki helper exiles at end of combat), 13986 (missing linked face), and 13992 (case-sensitive choice). All three fixtures were changed for rerun.
