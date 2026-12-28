# Explosive Derailment loses its second legal target

Wave 4 reports one observed behavior across 21 rows. Ruling 22094 uses the named card. The other 20 cases, including 10232 and 15195, exercise the same interaction with Explosive Derailment as their representative spell.

The fixture casts both modes on a 3/8 creature and a separate artifact. With no interference the creature takes four damage and the artifact is destroyed. When only the creature gains shroud in response, the engine correctly permits the spell to resolve and deals zero damage. The artifact nevertheless survives. The second mode should still destroy it.

The failing assertion is the artifact's presence at modes.rs line 142. The unprotected case already passed in the same loop. A single-mode control with shroud correctly fails target validation. The failure therefore occurs after the check for all targets becoming illegal. Inspect how the surviving target is assigned to the second mode in effects/composition/choose_mode_runtime.rs, especially the assignment cursor and rebasing of target indexes. The precise cause is unconfirmed.

## Wave 10b independent check

Collective Resistance (12304) reproduces the same loss of a legal target with a second named spell. Its first mode targets Bonesplitter and its second targets Glorious Anthem. With both targets present, both are destroyed. When only Bonesplitter is exiled before resolution, target validation still allows resolution. The opponent's graveyard then contains zero cards instead of the expected one. Glorious Anthem should have been destroyed. This test uses assigned targets on the stack, whereas Explosive Derailment (22094) goes through the casting loop and uses shroud to invalidate the first target. These two named probes and 20 representative rows account for 22 failures.

Three other failed rows had setup errors. Borrowed Grace (8007) needs one white and one generic mana to escalate. The fixture supplied two colorless. Kaya's Guile (36236 and 36238) chooses two modes normally and four when entwined. The two-mode control had marked entwine paid. Both setups were corrected for the next run.
