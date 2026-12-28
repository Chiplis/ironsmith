### Target assignment, wave 12b

The probes use the shipped definitions and the engine's target requirement extraction and assignment routines. These are announcement-layer findings. They do not establish which illegal selections the UI exposes.

* **12752 Cone of Flame and 18304 Drakuseth** accept the first recipient again as the second of three targets. Three distinct recipients are accepted first as a control. Both programs use `AnyOtherTarget`. In `targeting/computation.rs`, `compute_any_other_targets_with_view` excludes the source, without access to recipients selected for earlier requirements. `build_target_assignments` accepts these cross-requirement duplicates.
* **10953 Chaos Mutation** accepts two creatures with the same controller after a legal pair controlled by different players. The artifact has `target_set_different_controllers`. In `legal_target_sets_for_spec`, the different-controller branch returns no sets for an unbounded count because `target_count_for_spec` requires a definite count. This leaves the announcement unconstrained.
* **1062 and 1063 Agadeem's Awakening** both originally stopped at X = 0. A zero and a one were rejected together, but two different cards of mana value zero were accepted. The artifact records `distinct_mana_values`, which has no corresponding branch in `legal_target_sets_for_spec`. The probes now test X = 3 and X = 0 separately and check the legal return first. The original run did not reach X = 3.

Two other observations need reruns. Drown in Dreams tracked a stale object ID after drawing. All Suns' Dawn stopped on a same-object negative control before reaching the actual ruling about two separate multicolored cards. Neither is counted here as an engine mismatch.
