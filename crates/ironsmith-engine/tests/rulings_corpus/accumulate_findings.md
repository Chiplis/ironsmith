# Upkeep triage, wave 11c

* **Akuta (1469)** never triggered in the graveyard despite a Swamp and a hand advantage. The generated upkeep ability lists only the battlefield as a functional zone. The probe now expects the Swamp to be replaced by Akuta after payment.
* **Artificer's Hex (3679–80)** correctly waits for its controller's upkeep and for Equipment to be attached. The creature survives resolution even in the attached branch. The generated destroy filter looks for an object with the source attached. The source is the Aura, one attachment farther away than the Equipment.
* **Archfiend of the Dross (3165)** failed to lose the game after removal in response with no oil. The compiled condition is a source match for no oil counters. It should evaluate the departed permanent's last state. The one-oil control should survive when the source is absent.
* **Herald of Leshrac (30634–36)** remains in play with two age payments due but only one opposing land. The effect cannot acquire the same land twice. The failure occurs before the two-land control.
* **Sheltering Ancient (58390–91)** got zero rather than one at the initial upkeep stack check. No opposing creatures exist at this point. The trigger still needs to resolve to enforce sacrifice. The control introduces an opposing creature with shroud only after stacking.
* **Forgotten Creation (24805)** reported two cards instead of one. Further isolation is needed to identify the failing hand or graveyard count. The probe checks the hand both before and after the draw step.

Leech Bonder now uses the actual two-target activation. Black Carriage and Marjhan now choose other creatures to sacrifice. Marjhan and Island Fish Jasconius have an Island to suppress the unrelated state trigger. These fixture changes require reruns.
