### Casting restrictions and land entry

* Sanctum Prelate (55932) allowed a four-mana noncreature spell with a one-mana alternative cost while four was chosen. The baked restriction uses SourceChosenNumber, which reads the named number. The fixture now verifies that the stored choice reads back as four. Compare the three-mana spell with an extra one-mana payment. Only the former should be banned.
* Worms of the Earth (76008, 76009) returned true where false was expected on the land play and entry path. The original diagnostic omitted which assertion failed. Added separate labels for the artifact land, regular land, and effect attempting to put a land onto the battlefield. Both a land play and a direct put should be stopped, while unrelated parts of the resolving effect continue. Confirm exact path on rerun.

Other initial failures need the corrected controls before attribution. The fixture now funds the unrelated green spell, selects a payable Moonhold hybrid pip, tests cards individually on top via Future Sight, stages combat damage for Hope of Ghirapur and distinguishes current Revel in Silence (loyalty only) from the older rulings about ordinary activated abilities.
