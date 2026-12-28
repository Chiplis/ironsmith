### Wave13b graveyard casting triage

Ash Zealot 3774 hit a fixture assumption that the newly cast spell would be on top. Object 2 was the Zealot source above the spell, object 5. The fixture now checks the trigger and its damage. Goblin Dark-Dwellers 27610 used the opponent's graveyard despite requiring the caster's. The fixture now uses the caster's graveyard.

Diluvian Primordial 17043, 17044, 17045 and 17048 left the stack empty on the valid sorcery branch. The original tests stacked a program with a flat list of targets. The catalog uses a per-opponent target inside a player loop. The revised tests enter the creature and use normal trigger announcement, explicitly choosing the opponent's card and verifying its presence on the stack entry. A repeat failure with the correct target would implicate the per-opponent cast path. The counter, bounce and timing assertions cannot establish independent defects if the cast fails first.
