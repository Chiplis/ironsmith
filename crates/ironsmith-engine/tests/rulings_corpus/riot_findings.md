### Riot when counters are prohibited

Wave 6 recorded 14 failures, including Arcbound Slasher (3038) and Burning-Tree Vandal (9110). In the presence of an ability forbidding counters, the entry test observed zero counters as expected but also no haste. The decision maker requests the counter mode only if the engine offers it as legal. Ordinary entry allows the choice and the lasting-haste tests passed. When counters cannot be placed, haste must apply automatically. The printed and granted keyword paths should both handle this. Compare the two modes in `src/cards/builders.rs` with the feasibility test for endure in `src/effects/composition/choose_mode_runtime.rs`.

### Cursed Wombat (14871)

Two copies grant two distinct once-per-turn triggers to the adapting permanent. Adapt placed two counters and two trigger entries were queued, but the engine ran out of stack entries before both counters were added. Expect four total counters and no further triggers. An added assertion checks for two entries immediately after stacking. Inspect whether both grants share a trigger identity when applying the once-per-turn limit in `src/game_loop/sba_triggers.rs`.

The separate graveyard batch and Fathom Mage failures had fixture problems. The revised tests use untargeted batch moves, stack resolution for counter placements, and the two explicit evolve examples. They require a rerun.
