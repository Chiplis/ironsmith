# Life lost before an opponent leaves

In a three-player fixture B lost three life, then left while C remained. Neheb, the Eternal (r44836) triggered in the postcombat main phase but added zero red mana instead of three. Gutterbones (r29410) could be activated before B left and disappeared from legal actions upon departure. The initial history check counted B's loss correctly. The revised fixture also checks history after B leaves.

Neheb's compiled amount is `LifeLostThisTurn(Opponent)`. The evaluator in `src/effects/helpers/value_eval.rs` selects player IDs before summing their history. Gutterbones uses `OpponentLostLifeThisTurn`, which checks the current opponent list in `src/condition_eval.rs`. Both risk excluding departed opponents even when the history itself remains intact.
