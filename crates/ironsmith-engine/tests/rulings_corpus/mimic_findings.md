# Copying permanents

## Saheeli and Shapesharer

In the wave 10a catalog, 55677 left Ornithopter unchanged and 58202 left Shapesharer unchanged. Both should have become the printed Runeclaw Bear, without its counters or temporary bonus. The same symptom occurred with a Clone donor (55673, 58200). Shapesharer’s self-copy and illegal-donor controls passed, although either can pass when the ability does nothing.

The catalog’s activated programs in `web/ui/public/cards/{saheeli-sublime-artificer,shapesharer}.json` both announce the broad donor with `TargetOnlyEffect` first. Then `ApplyContinuousEffect` announces an artifact or Shapeshifter recipient, with a second reference to the donor in `CopyOf.source`. The Bear cannot satisfy the recipient filter. The original tests validated assignments in this catalog order. The revised fixtures also go through legal priority actions and check payment, both retained targets, and both assignments. Verify the revised results before counting failures.

The likely failure is loss of the donor during resolution. In `game_loop/stack_resolution.rs`, `effect_references_prior_object_targets` omits continuous copy effects. Per-instruction scope can therefore contain only the recipient. In `effects/continuous/apply_continuous.rs`, runtime copying looks up the donor using that scope. Both recipients satisfy the broad donor filter. With no donor assignment in scope, `matching_object_targets_for_spec` in `effects/helpers.rs` can fall back to the recipient, effectively copying itself. The newer compiler’s tagged two-target path for True Polymorph differs from these stored programs.

## Infinite Reflection

33032 used a real Aura resolution and its queued enters trigger. After reattachment, an existing nontoken creature became Serra Angel (new host) instead of Runeclaw Bear (host on entry). The unchanged-host control passed. The catalog's trigger uses `TagAttachedToSourceEffect` with `entered_attached_host_surface`. Its implementation in `effects/composition/tag_attached_to_source.rs` explicitly replaces the earlier binding with the current host. The triggered copy should retain the original host even though subsequent creatures entering should copy the new host.
