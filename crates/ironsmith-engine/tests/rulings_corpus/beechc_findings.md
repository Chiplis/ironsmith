# Wave 24e independent review

* **5709 Beamsplitter Mage.** The blue-modified Lightning Bolt legitimately targeted a Silver Knight, but copying it left two stack entries, the same as the Grizzly Bears control. The unmodified red copy should never have been created against protection from red. Rerun explicitly checks the modified original can target the Knight.
* **6046–48 Benefactor's Draught.** No delayed draws appeared after the opponent declared a blocker, even with two copies resolved before blockers. Expect one trigger per copy, in addition to the immediate draw. Rerun supplies live combat state before the spells resolve and drains pending events.
* **6251/6257 Bigger on the Inside.** The granted activation produced two mana. Casting Serra Angel then left only the spell on the stack, missing cascade. This prevents assessing the choice of face for the revealed Curious Pair.
* **6309 Bilbo.** The resolved Adventure went to exile but its creature face was unavailable in the subsequent main phase despite sufficient mana. Check whether the replacement that exiles Bilbo's spell overrides the Adventure permission. The countered-spell control is later in the same test.

Other failures require rerun. Changes include checking Biovisionary via opponent loss, counting Benefaction itself in the graveyard, using the mana ability path for Benthic Explorers, explicitly choosing a Clone copy, granting haste after a control change for Become the Pilot, and recording actual entry and exile events for Bell Borca.
