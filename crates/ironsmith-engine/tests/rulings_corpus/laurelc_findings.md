### Mutated Cultist 44062
The cast trigger fails during resolution with an unbound prior-effect metric, before the follow-up spell can be priced. The catalog's GrantNextSpellCostReductionEffect still holds PendingPriorEffectMetric for counters removed. Expect a generic discount of two after removing two counters.

### Mudslide 43859
Both creatures untapped with only three mana available. The cost for both is four. The revised fixture explicitly selects both and checks the choice was offered, followed by the tapped state and mana balance. Confirm on rerun.

### Muldrotha 43883
After casting Llanowar Elves from the graveyard, the first offered route for Hopeful Eidolon produced a spell with no target. The test now checks every offered route to distinguish a missing bestow permission from picking the wrong route.
