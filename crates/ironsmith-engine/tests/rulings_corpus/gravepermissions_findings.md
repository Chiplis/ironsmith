## Graveyard casting

**Skaab Ruinator, 59521 and 59522.** Wave 18a still lists a graveyard cast via PlayFrom with mana for the printed cost and only two other creature cards in the graveyard. The spell moves to the stack before costs are paid, so it cannot be the third card. Both tests first capture this incorrect offer, add a third creature, and verify that casting puts the spell on the stack and exiles three cards. The second test also verifies payment from hand. These controls passed. The defect concerns the offered action. The tests do not establish whether illegal payment can complete.

Check the additional-cost precheck for the compiled exile effect in `decision/mana.rs`. The separate alternative-cost check excludes the spell, but this card has a printed additional cost and a graveyard permission.

Wave 18a passed the remaining 71 cases, including the earlier Silas Renn, Flayer, life-gain permission and graveyard replacement failures.
