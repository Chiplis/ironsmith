## Adventure spell filtering

Wave 5a recorded 86 failures across 81 named Adventure cards and five shared examples. For ruling 2074 (An Unexpected Party // At the Door), the compiled trigger “Whenever you cast a spell that has an Adventure, you gain 1 life” ignored a plain sorcery and triggered once for An Unexpected Party. It also triggered once for At the Door, where the ruling requires zero. The test synthesizes a completed cast event with the same linked face overlay and casting method as the engine's alternate-face cast. This isolates trigger matching from payment and target selection.

In `src/filter.rs`, `snapshot_matches_subtype` and `object_matches_subtype` accept either a direct Adventure subtype or a linked Adventure. The observed behavior suggests the compiler and runtime need to distinguish “has an Adventure” from “is an Adventure spell.”

## Free fused casts from hand

All 16 fuse cases cast a spell for zero mana but failed to cast both halves. Ruling 1625 (Alive // Well) is the simplest reproduction because neither half requires a target. The test starts with no mana, verifies the ordinary front cast is unavailable and uses an effect allowing a nonland spell from hand without paying its mana cost. The chooser prefers a fused option. The resulting stack entry retains the physical card identity and reports zero mana spent, but its casting method is not Fuse.

In `src/effects/player/runtime_helpers.rs`, `effect_driven_cast_options_inner` offers the front and other half individually. It lacks the fused option present in `src/decision/legal_actions.rs`. The updated test records the offered labels, checks the regular paid option for Alive // Well and supplies an enchantment for Wear // Tear. Those additions await rerun.
