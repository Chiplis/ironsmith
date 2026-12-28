### Vehicle and artifact animation

Two discrepancies from wave 10d have supporting evidence in the compiled card definitions.

- March of the Machines (40858) made a legendary artifact enchantment into an artifact creature but lost its enchantment type. The starting card has both types. Its supertype and Treasure subtype survived. The catalog uses `SetCardTypes` with just Artifact and Creature even though artifact creature animation should retain the other types.
- Veteran Motorist (72812, 72813) triggered above Renegade Freighter's crew ability. The Vehicle remained a noncreature while the bonus resolved, then became 4/3 instead of 5/4. The result was the same when Motorist left before its trigger resolved. Its catalog applies the bonus with `require_creature_target`, a potential problem while the Vehicle is still uncrewed. The revised test uses full crew resolution for confirmation.

Three fixture errors affected the initial counts. Direct battlefield initialization lacks a summoning-sickness marker. Station abilities can remain in the ability list below their threshold, so the test now compares legal activations. Finally, direct stack resolution without a trigger queue bypasses crew completion in `game_loop/stack_resolution.rs`. Crew tests now pass priority with a queue so that the engine records resolution and emits Vehicle triggers.
