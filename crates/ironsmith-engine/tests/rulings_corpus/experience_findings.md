# Player counters

**Mutated Cultist, ruling 44055.** In wave 10c, resolving its cast trigger against B failed with `pending effect metric was not bound to a prior effect`. Both players started with two each of energy, experience, poison, rad and ticket counters. The trigger should remove B's counters, leave A's intact and use the number removed to determine the next spell's discount. The comparable player-counter checks in the other two wipe cases passed.

The catalog entry `web/ui/public/cards/mutated-cultist.json` supplies a counter-removal instruction with an ID, followed by a cost reduction whose generic amount contains `PendingPriorEffectMetric`. The runtime rejects this in `effects/helpers/value_eval.rs`. Check the compiler's binding of “for each counter removed this way” to that prior instruction.

Daxos's fixtures now drain the original enchantment's pending event before adding the constellation observer. Melira's fixture now refreshes the directly placed permanent's static restrictions before attempting to give its controller more poison. These results need rerunning.
