# Targeting plans

A program with fixed target declarations is linked when the compiler or the
catalog materializer finishes building its executable instructions. Both paths
call `targeting::plan::compile` after redundant target preludes are removed.
The plan lives with the immutable instructions. No saved card format change is
needed.

## Adding a target

Describe each occurrence with its typed selection profile, including the
chooser, minimum, maximum, and whether it introduces a new declaration.
Two declarations with identical filters can still name different objects, or
legally name the same one. Introduce a distinctness constraint only when the
rules require it. A reference to a prior declaration uses that slot. A tag
produced by a resolving action can identify a slot at link time without
publishing the action's result during announcement.

A slot indexes the program's requirements and stack assignments. It never
indexes the flat list of selected objects. An omitted optional slot between two
required slots has an empty range. Keep that position when filtering illegal
targets. A reflexive trigger owns a separate program and chooses its targets
when the trigger goes on the stack.

## Evaluating a plan

1. Evaluate each eligibility filter against the current game. Compute linked
   choices together. For example, binding the first exchange candidate lets the
   second filter compare its power or mana value with that candidate.
2. Use those requirements for castability and prompts. WASM sends groups and
   allowed pairs as indices into the displayed candidate lists. The UI uses
   those indices to check partial picks in either order.
3. Validate the submitted selection with `build_target_assignments`. Retain
   each range and its filter on the stack.
4. Recheck legality using current characteristics. Resolve each instruction
   with its linked assignments, retaining legal targets in their original roles.

## Coverage and fallback

The linker declines an entire program when it cannot describe its choices.
Examples include selected modes, self-replacement branches, dynamic counts,
announced divisions, and targets declared separately for each player. Those
programs still use the dynamic targeting path. Splicing or replacing an
instruction also invalidates the old plan. When extending support, add a test
that asserts the compiled slots as well as a gameplay test. A passing gameplay
test by itself can exercise the fallback.

Run the fast plan regressions with

```sh
cargo test -p ironsmith-engine --test november_2026_rules target_plan
```

Run the full catalog consistency check with

```sh
cargo test -p ironsmith-engine --test november_2026_rules catalog_target_consistency -- --ignored --nocapture
```

The scan reads local definitions for spells, activated abilities and triggers.
For each linked program it compares castability, selections generated from the
displayed constraints, accepted assignments, and revalidated ranges on an
unchanged board. It samples minimum-size choices and single optional picks on a
two-player board with X set to three. It checks resolution legality without
executing the effects. The gameplay cases in
`web/ui/tests/target-resolution.wasm.test.mjs` verify the actual outcomes.
