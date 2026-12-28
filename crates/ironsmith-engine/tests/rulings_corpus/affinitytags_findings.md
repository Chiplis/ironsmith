### Grave Sifter, r28428

In wave 18a both players received their creature type prompts in order. Each graveyard held an Elf and a Goblin. A chose Elf and B chose Goblin. At least one matching card remained in the graveyard when it should have returned to its owner's hand. Haunting Voyage (r30062) passed its normal and foretold creature type checks.

The compiled Grave Sifter program chooses a type for the iterated player, then filters by chosen type and iterated owner. The player context used when matching those cards needs investigation. The revised assertion reports the player, subtype and both hand sizes.

### Mobilized District, r43082

The previous three-legend control also included a nonlegendary planeswalker. The compiled reduction accepts any planeswalker. To isolate the ruling, the revised test uses exactly three legendary permanents, including one dual-type permanent, and adds a fourth legend only in the free activation branch. Awaiting rerun.
