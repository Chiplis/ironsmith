# Rebound at spell completion

**10118, Cast Through Time.** In wave10d an instant cast from hand that removed Cast Through Time as part of resolving ended in exile. The ruling expects it in the graveyard with no delayed rebound trigger. The converse case puts Cast Through Time onto the battlefield during resolution and should grant rebound. The fixture now also checks the enchantment's location at completion.

In `src/game_loop/stack_resolution.rs`, `resolve_stack_entry_full_inner` reads `resolving_spell_has_granted_rebound` before popping the stack entry, then uses that saved value to choose the terminal destination after running the effects. This explains the observed stale permission.

The separate Spellweaver Helix failures need verification with the actual two-card imprint trigger. The earlier fixture populated exile links directly, then observed no cast trigger. Other reruns should use the corrected cast helper, which accounts for triggers already placed above an announced spell, and legal main-phase windows for sorcery halves with aftermath.
