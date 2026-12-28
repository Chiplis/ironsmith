# Cascade and discover allow an over-limit Adventure

Wave 2 failed 29 cascade and 17 discover cases in `faces`. These exercise the same interaction. The test resolves the named card's cascade trigger (r2538, Annoyed Altisaur) or runs the corresponding discover instruction (r15296, Daring Discovery).

Both paths skip a land and an over-limit sorcery and stop at a synthetic adventurer with mana value 1. The creature First is legal. Its Adventure Second costs one more than the maximum allowed. For discover 4 that means 5, and for cascade it equals the source's mana value. The engine offered both choices as legal and put Second on the stack when selected. Only First should have been available. The sentinel below the adventurer remained on top of the library. Split-card controls passed. The over-limit assertion failed before the within-limit Adventure control could run.

`effects/player/library_cast_program.rs` supplies the proper strict or inclusive comparison. Inspect the selected face in `effect_driven_cast_options_inner` in `effects/player/runtime_helpers.rs`. Its projected Adventure shares an object ID with the creature in exile. A lookup of current characteristics by ID during filtering could retrieve the creature's mana cost.
