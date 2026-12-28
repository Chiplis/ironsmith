## Wave 19d variable mana costs

Five of 38 probes failed before review.

- 39875 Lullmage's Domination was unavailable with a mana-value-two opposing creature on the battlefield. The two branches use seven graveyard cards and {2}{U}{U}{U}, or eight and {U}{U}{U}. The initial failure did not identify which branch. Added mana value, graveyard and offered-price diagnostics.
- 61314 Spell Blast was unavailable against a spell with {X}{R}{R}, X=1 and {3}{U} available. Both stack entry and object held the chosen X. Added a snapshot check for mana value three. Mental Misstep 41647 passed its mana-value checks.
- 52899 Reidane and 61268 Spectacle Mage left two and four mana in the pool, respectively. The original helper used a synthetic sorcery without an effect. Recheck with Increasing Confusion, a real {X}{U} sorcery, and inspect the X recorded on the stack. Herald of Kozilek 30629 passed the independent creature cost control.
- 12787 Conflagrate passed at X=0, then the positive control at X=1 lacked an explicit damage division. Exclude from engine counts pending the corrected single-target allocation.
