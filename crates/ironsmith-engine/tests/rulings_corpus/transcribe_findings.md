### Casting copies of cards

Wave 16a observations requiring follow-up, grouped by interaction.

* Elite Arcanist 19948 and Panoptic Mirror 47893 accept the combined imprint price for Fire // Ice but fail to put the requested half on the stack. Check split-face choices for copies in exile.
* Strionic Resonator 63366 correctly prices both imprinted cards but yields one spell instead of two. Eye of the Storm 22264 also yields only one when a prior opponent-owned card is in exile. Verify enumeration and independent cast offers.
* Spellweaver Volute 61457 still casts when its enchanted card left first. The 61456 control should use last known information when the Aura leaves first. That test now checks copied identity, without imposing a cast origin.
* Scholar of the Lost Trove 56614 fails to return a countered artifact creature spell to the graveyard. Inspect whether the exile replacement is scoped to instant and sorcery spells.
* Wizard's Spellbook 75727 fails to offer the one-mana cast with additional costs at a middle roll. Soundwave 61097 fails to leave the original card in exile. Mizzix's Mastery 43006 casts in the same order despite reversing the decision.
* Rerun the optional-copy cases after decision changes and Surge to Victory after adding delayed trigger checks. Initial results in these groups are insufficient to classify.
