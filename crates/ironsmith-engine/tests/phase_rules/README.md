# Phase rules regressions

The December 2026 comparison with [Phase](https://github.com/phase-rs/phase/issues) identified 201 shared reports and 35 different IronSmith failures. This index groups them by the cause in IronSmith. A single scenario can cover several reports. Some tests also exercise a working control or a boundary condition.

Run the engine, session and shortcut regressions from the workspace root. Run the entire integration target because some test names omit the unit-test prefix.

```sh
cargo test -p ironsmith-engine --test phase_rules
cargo test -p ironsmith-engine --lib phase_rules_
cargo test -p ironsmith-web-session --no-default-features --lib phase_rules_
cargo test -p ironsmith-tools --test suite_03 loop_shortcut_corpus
```

The compiler tests use source text. Rebuild any precompiled definitions before expecting compiler changes to appear in a catalog. A compiler safeguard rejects text that would otherwise produce an incorrect rules program. It does not add the missing mechanic.

## Casting, legal actions and permissions

| IronSmith cause | Phase reports | Test filters |
|---|---|---|
| Bottom-only selection enumerated the full library | [#8104](https://github.com/phase-rs/phase/issues/8104) | `phase_rules_bottom_is_not_a_choice` |
| Cast receipt ignored owner of hand | [#11728](https://github.com/phase-rs/phase/issues/11728) | `phase_rules_your_hand_includes_ownership` |
| Conditional mode count from optional cost | [#9113](https://github.com/phase-rs/phase/issues/9113) | `teamwork_can_be_announced_for_both_modes` |
| Delve and mandatory graveyard exile competing for cards | [#11787](https://github.com/phase-rs/phase/issues/11787) | `delve_cannot_reuse_mandatory_graveyard_payment` |
| Exile land action enumerated twice | [#8991](https://github.com/phase-rs/phase/issues/8991) | `granted_exile_land_play_appears_once` |
| Forced zero X during target preview | [#10911](https://github.com/phase-rs/phase/issues/10911) | `without_paying_mana_cost_targets_zero_mana_value` |
| Generic reduction applied before hybrid cost announcement | [#7181](https://github.com/phase-rs/phase/issues/7181) | `phase_rules_affinity_prices_generic_hybrid_branches` |
| Printed alternative costs with graveyard permissions | [#12662](https://github.com/phase-rs/phase/issues/12662) | `graveyard_permission_keeps_sacrifice_with_printed_alternative` |
| Silent fallback from one-shot cost effect to static modifier | [#10964](https://github.com/phase-rs/phase/issues/10964) | `phase_rules_no_static_discount_from_undated_next_spell` |
| Sorcery-only timing during resolution | [#12856](https://github.com/phase-rs/phase/issues/12856) | `sorcery_timing_prohibition_removes_mid_resolution_cast_offer` |
| Spell tax counted objects of an unbound controller | [#13025](https://github.com/phase-rs/phase/issues/13025) | `phase_rules_artifact_tax_uses_caster` |
| Tagged cast grant checked the characteristicless exile object | [#9213](https://github.com/phase-rs/phase/issues/9213) | `phase_rules_face_down_permanent_cast_permission` |
| Silent fallback from first-keyword activation alternative to optional payment (compiler safeguard) | [#11068](https://github.com/phase-rs/phase/issues/11068) | `phase_rules_no_optional_payment_from_unknown_activation_alternative` |
| Silent fallback from unsupported spell class to unrestricted grant (compiler safeguard) | [#10846](https://github.com/phase-rs/phase/issues/10846) | `phase_rules_no_unqualified_flash_from_unrecognized_class` |

## Mana, cost order and payment receipts

| IronSmith cause | Phase reports | Test filters |
|---|---|---|
| Automatic mana source ordering | [#9924](https://github.com/phase-rs/phase/issues/9924) | `phase_rules_payment_avoids_lethal_life_cost`, `phase_rules_ranked_payment_does_not_trade_last_life_to_save_sources` |
| Cost information lost at resolution | [#7457](https://github.com/phase-rs/phase/issues/7457), [#10001](https://github.com/phase-rs/phase/issues/10001) | `phase_rules_cost_metric_survives_spell_effect`, `phase_rules_random_discard_cost_read_on_entry` |
| Mana ability hybrid announcement | [#11939](https://github.com/phase-rs/phase/issues/11939) | `phase_rules_mana_ability_announces_hybrid_before_payment`, `phase_rules_pinned_mana_honors_spend_as_though_and_reserves_colorless` |
| Mana activations enable subsequent costs | [#10490](https://github.com/phase-rs/phase/issues/10490), [#11640](https://github.com/phase-rs/phase/issues/11640) | `phase_rules_mana_activation_adds_required_counter`, `phase_rules_mana_activation_removes_sacrifice_restriction` |
| Mana allocation for conditional self-replacements | [#11045](https://github.com/phase-rs/phase/issues/11045) | `phase_rules_adamant_payment_prefers_matching_mana` |
| Sacrifice cost and target share X | [#5957](https://github.com/phase-rs/phase/issues/5957) | `phase_rules_sacrifice_x_matches_target` |
| Sacrifice payment prompt | [#7742](https://github.com/phase-rs/phase/issues/7742) | `phase_rules_sacrifice_prompt_land` |
| Spell payment order | [#10514](https://github.com/phase-rs/phase/issues/10514), [#12872](https://github.com/phase-rs/phase/issues/12872) | `phase_rules_casualty_can_precede_return`, `phase_rules_order_sacrifice_and_discard` |
| Voluntary X payment bounds | [#10702](https://github.com/phase-rs/phase/issues/10702), [#10732](https://github.com/phase-rs/phase/issues/10732) | `phase_rules_payment_includes_triggered_mana`, `phase_rules_restricted_x_ignores_large_wrong_color_pool` |

## Targets, linked objects and prior choices

| IronSmith cause | Phase reports | Test filters |
|---|---|---|
| Conditional branch target slot reuse | [#10486](https://github.com/phase-rs/phase/issues/10486) | `phase_rules_conditional_target_after_division` |
| Conjure operand treated as a literal card name | [#10739](https://github.com/phase-rs/phase/issues/10739) | `phase_rules_conjure_duplicate_of_triggering_card` |
| Counter counts using the wrong object | [#9531](https://github.com/phase-rs/phase/issues/9531) | `phase_rules_counter_on_it_counts_the_previous_target` |
| Delayed actions confused host target and grantor | [#9666](https://github.com/phase-rs/phase/issues/9666), [#10244](https://github.com/phase-rs/phase/issues/10244) | `phase_rules_aura_and_attacker_return_together`, `phase_rules_granted_delayed_tap_keeps_creature_target` |
| Failed dig selections omitted from library remainder | [#12045](https://github.com/phase-rs/phase/issues/12045) | `phase_rules_cage_bottoms_all_six_collected_company_cards`, `phase_rules_failed_entry_goes_with_the_rest` |
| Fight death replacement targeting the source | [#10744](https://github.com/phase-rs/phase/issues/10744) | `phase_rules_opposing_fighter_is_exiled` |
| Non-target resolution choices announced at cast time | [#11384](https://github.com/phase-rs/phase/issues/11384) | `phase_rules_sunder_can_make_its_own_incubator` |
| Perpetual grant lost its exiled recipient | [#8590](https://github.com/phase-rs/phase/issues/8590) | `phase_rules_perpetual_grant_never_silently_loses_return` |
| Private look reveals eligibility through skipped prompt | [#11720](https://github.com/phase-rs/phase/issues/11720) | `phase_rules_birthing_ritual_private_look_always_prompts` |
| Unrestricted damage to a previously selected set | [#7458](https://github.com/phase-rs/phase/issues/7458) | `phase_rules_damage_to_those_creatures_uses_blocked_set` |
| Damage recipient restriction silently dropped (compiler safeguard) | [#11965](https://github.com/phase-rs/phase/issues/11965) | `phase_rules_reject_unhandled_relative_target` |
| Missing draft result caused source exile (compiler safeguard) | [#10721](https://github.com/phase-rs/phase/issues/10721) | `phase_rules_spellbook_draft_never_silently_exiles_source` |

## Optional actions and multiplayer choices

| IronSmith cause | Phase reports | Test filters |
|---|---|---|
| Aggregate outcome used for an individual opponent | [#9752](https://github.com/phase-rs/phase/issues/9752) | `phase_rules_opponent_who_declined`, `phase_rules_opponent_who_lost_life` |
| Deferred selection of object payment inputs | [#11077](https://github.com/phase-rs/phase/issues/11077) | `phase_rules_discard_poll_keeps_private_choices_hidden`, `phase_rules_opponent_poll_before_payment` |
| Delegated choice loses the searched pool and player | [#7460](https://github.com/phase-rs/phase/issues/7460) | `phase_rules_searched_opponent_chooses_revealed_subset` |
| Discard event required for reflexive triggers | [#12176](https://github.com/phase-rs/phase/issues/12176) | `phase_rules_optional_hidden_discard_no_nonland_reflexive`, `phase_rules_optional_hidden_land_cannot_pay_filtered_discard`, `phase_rules_optional_zero_discards_no_reflexive` |
| Library access and conditional shuffling | [#11022](https://github.com/phase-rs/phase/issues/11022), [#11547](https://github.com/phase-rs/phase/issues/11547) | `phase_rules_optional_kicked_search_shuffles_only_if_library_searched`, `phase_rules_optional_prohibited_search_cannot_shuffle` |
| Partial optional payments | [#8356](https://github.com/phase-rs/phase/issues/8356), [#10189](https://github.com/phase-rs/phase/issues/10189), [#12548](https://github.com/phase-rs/phase/issues/12548) | `phase_rules_optional_exile_checks_the_entire_group`, `phase_rules_optional_mana_and_life_are_one_payment`, `phase_rules_optional_sacrifice_before_mana_requires_funding` |
| Quantified player subject mistaken for an object loop | [#9570](https://github.com/phase-rs/phase/issues/9570), [#9737](https://github.com/phase-rs/phase/issues/9737) | `phase_rules_other_opponents_exclude_target`, `phase_rules_other_player_search_once` |
| Search self-replacement swallowed preceding instructions | [#6911](https://github.com/phase-rs/phase/issues/6911) | `phase_rules_optional_replacing_search_preserves_prior_sacrifice` |
| Simultaneous instruction compiled as two separate actions | [#9863](https://github.com/phase-rs/phase/issues/9863) | `phase_rules_joint_attack_choice` |
| Trigger event participant replaced ability controller | [#6866](https://github.com/phase-rs/phase/issues/6866) | `phase_rules_repeat_trigger_controller` |
| Visibility of earlier simultaneous decisions | [#11147](https://github.com/phase-rs/phase/issues/11147) | `phase_rules_discard_poll_keeps_private_choices_hidden`, `phase_rules_opponent_poll_before_payment` |

## Entry, trigger timing and counters

| IronSmith cause | Phase reports | Test filters |
|---|---|---|
| Continuous base power and toughness applied after entry | [#10909](https://github.com/phase-rs/phase/issues/10909) | `phase_rules_base_power_on_return` |
| Delayed cast trigger used the outer attacking object's controller | [#7753](https://github.com/phase-rs/phase/issues/7753) | `phase_rules_delayed_cast_player` |
| Delegated target choice | [#10894](https://github.com/phase-rs/phase/issues/10894) | `phase_rules_upkeep_target_of_their_choice` |
| Filter candidates across multiple zones | [#10815](https://github.com/phase-rs/phase/issues/10815) | `phase_rules_suspended_cards_in_each_mode` |
| First combat damage tracked per source instead of per damaged player | [#7173](https://github.com/phase-rs/phase/issues/7173) | `phase_rules_first_combat_damage_per_player` |
| Granted trigger zones and perpetual duration | [#11969](https://github.com/phase-rs/phase/issues/11969) | `phase_rules_perpetual_return_from_graveyard` |
| Graveyard departure trigger zone | [#9729](https://github.com/phase-rs/phase/issues/9729) | `phase_rules_granted_departure_trigger_uses_graveyard_owner`, `phase_rules_self_leaves_graveyard` |
| One counter-placement instruction split into per-recipient actions | [#8120](https://github.com/phase-rs/phase/issues/8120), [#8165](https://github.com/phase-rs/phase/issues/8165) | `phase_rules_joint_counter_placement` |
| Placement actor identity | [#8589](https://github.com/phase-rs/phase/issues/8589), [#8607](https://github.com/phase-rs/phase/issues/8607) | `put_land_replacement_binds_actor_before_control_change`, `tribute_counters_are_placed_by_the_payer` |
| Planar controller for voting instructions | [#11085](https://github.com/phase-rs/phase/issues/11085) | `phase_rules_planeswalk_vote_uses_planar_controller` |
| Prospective Aura characteristics | [#11806](https://github.com/phase-rs/phase/issues/11806) | `aura_token_uses_pre_entry_colors_for_attachment` |
| Removal of counters held by players | [#10816](https://github.com/phase-rs/phase/issues/10816) | `phase_rules_remove_all_named_player_counters` |
| Resolution-time player binding in attack restrictions | [#10497](https://github.com/phase-rs/phase/issues/10497) | `phase_rules_attack_ban_binds_attacker_controller` |
| Sequential sacrifice choices were merged as a single action | [#11393](https://github.com/phase-rs/phase/issues/11393) | `phase_rules_sequential_sacrifices` |
| Simultaneous replacement choice order | [#10759](https://github.com/phase-rs/phase/issues/10759), [#11380](https://github.com/phase-rs/phase/issues/11380) | `library_replacement_choices_follow_apnap`, `simultaneous_aura_host_choices_follow_apnap` |
| Upkeep trigger player binding | [#10870](https://github.com/phase-rs/phase/issues/10870), [#10905](https://github.com/phase-rs/phase/issues/10905) | `phase_rules_each_other_players_first_upkeep`, `phase_rules_exiled_cards_owner_upkeep` |

## Damage, prevention and replacement conditions

| IronSmith cause | Phase reports | Test filters |
|---|---|---|
| Counter destination replacement under a payment condition | [#12861](https://github.com/phase-rs/phase/issues/12861) | `phase_rules_kheru_exiles_and_grants_cast_permission`, `phase_rules_syncopate_exiles_only_on_unpaid_counter` |
| Damage amounts wrapped in signed comparisons | [#11442](https://github.com/phase-rs/phase/issues/11442) | `phase_rules_large_damage_thresholds` |
| Incomplete damage source enumeration | [#10295](https://github.com/phase-rs/phase/issues/10295), [#10366](https://github.com/phase-rs/phase/issues/10366) | `phase_rules_linked_exile_damage_source`, `phase_rules_pending_redirect_damage_source` |
| Life amounts narrowed before resolution | [#11443](https://github.com/phase-rs/phase/issues/11443) | `phase_rules_large_life_trigger` |
| Missing source counted as a successful shuffle cost | [#9612](https://github.com/phase-rs/phase/issues/9612) | `phase_rules_mirror_mad_requires_source_to_shuffle` |
| Simultaneous replacements split by source | [#11173](https://github.com/phase-rs/phase/issues/11173) | `phase_rules_simultaneous_damage_replacement` |

## Copies and object identity

| IronSmith cause | Phase reports | Test filters |
|---|---|---|
| Merged permanent identity when copying after exile | [#11210](https://github.com/phase-rs/phase/issues/11210) | `phase_rules_copy_a_merged_permanent_once` |
| Object choices leaking between repeated modes | [#7750](https://github.com/phase-rs/phase/issues/7750) | `phase_rules_repeated_modes_have_distinct_object_choices` |
| Optional replacements with no legal copy source | [#11498](https://github.com/phase-rs/phase/issues/11498) | `phase_rules_optional_copy_requires_a_legal_choice` |
| Phased recipients locked on resolution | [#13000](https://github.com/phase-rs/phase/issues/13000) | `phase_rules_phased_out_source_cannot_gain_characteristics` |
| Player choices from independently acquired abilities | [#11083](https://github.com/phase-rs/phase/issues/11083) | `phase_rules_copied_player_choice_expires_with_its_abilities` |
| Self-replacement scope and named card copy sources | [#10227](https://github.com/phase-rs/phase/issues/10227) | `phase_rules_kicked_named_copy_keeps_unconditional_exile` |

## Player departures, authority and hidden information

| IronSmith cause | Phase reports | Test filters |
|---|---|---|
| Combat choice authority in session decisions | [#8398](https://github.com/phase-rs/phase/issues/8398) | `phase_rules_combat_chooser_receives_defenders_prompt` |
| Commander pregame color choice and persistence | [#5819](https://github.com/phase-rs/phase/issues/5819) | `phase_rules_commander_color_before_draw_follows_card` |
| Concessions during suspended resolution | [#9303](https://github.com/phase-rs/phase/issues/9303), [#9306](https://github.com/phase-rs/phase/issues/9306), [#11097](https://github.com/phase-rs/phase/issues/11097), [#12523](https://github.com/phase-rs/phase/issues/12523), [#12654](https://github.com/phase-rs/phase/issues/12654) | `phase_rules_departed_copier_cannot_create_a_stack_object`, `phase_rules_departure_abandoned_resolution_returns_priority_to_active_player`, `phase_rules_departure_preserves_unless_payment_poll`, `phase_rules_departure_preserves_zone_choice_but_drops_departed_yes`, `phase_rules_departure_resumes_opponent_poll`, `phase_rules_departure_while_retargeting_completes_copy_trigger` |
| Delegated targeting during announcement | [#9688](https://github.com/phase-rs/phase/issues/9688) | `phase_rules_departure_reassigns_delegated_target` |
| Priority availability ignores mana persistence | [#10777](https://github.com/phase-rs/phase/issues/10777) | `phase_rules_retained_and_converted_mana_hold_priority` |
| Private card identity in public snapshots | [#9798](https://github.com/phase-rs/phase/issues/9798), [#11851](https://github.com/phase-rs/phase/issues/11851) | `phase_rules_casting_method_observers_see_no_identity_or_costs`, `phase_rules_face_down_journal_is_anonymous` |
| Shared-turn control lifetime | [#10764](https://github.com/phase-rs/phase/issues/10764) | `phase_rules_shared_turn_control_survives_controlled_teammate_departure` |

## Forced loops and optional shortcuts

| IronSmith cause | Phase reports | Test filters |
|---|---|---|
| Forced zone-change cycles lost their identities and conditional proof | [#10172](https://github.com/phase-rs/phase/issues/10172), [#10907](https://github.com/phase-rs/phase/issues/10907), [#11341](https://github.com/phase-rs/phase/issues/11341), [#12019](https://github.com/phase-rs/phase/issues/12019), [#12089](https://github.com/phase-rs/phase/issues/12089), [#12881](https://github.com/phase-rs/phase/issues/12881) | `phase_rules_another_graveyard_creature_can_break_the_loop`, `phase_rules_forced_aura_return_draws`, `phase_rules_life_threshold_prevents_early_draw`, `phase_rules_unseen_die_face_can_change_the_token` |
| Shortcut count-dependent cast legality | [#11041](https://github.com/phase-rs/phase/issues/11041) | `phase_rules_cast_loop_stops_at_permanent_count_restriction` |
| Shortcut productivity | [#11574](https://github.com/phase-rs/phase/issues/11574) | `phase_rules_equipping_same_host_does_not_offer_to_waste_mana` |
| Shortcut validity after player departure | [#12292](https://github.com/phase-rs/phase/issues/12292) | `phase_rules_departure_invalidates_loop_and_allows_fresh_proof` |

## Card grammar and unsupported instructions

| IronSmith cause | Phase reports | Test filters |
|---|---|---|
| Lost producer in an action chain | [#11361](https://github.com/phase-rs/phase/issues/11361) | `phase_rules_seek_cannot_disappear_before_a_move` |
| Grammar absorbs an earlier instruction into a subject (compiler safeguard) | [#9535](https://github.com/phase-rs/phase/issues/9535), [#12541](https://github.com/phase-rs/phase/issues/12541) | `phase_rules_named_conjure_cannot_be_absorbed_into_trigger`, `phase_rules_supertype_assertion_cannot_swallow_prior_grant` |
| Lost producer in an action chain (compiler safeguard) | [#9004](https://github.com/phase-rs/phase/issues/9004) | `phase_rules_booster_opening_cannot_be_skipped` |
| Unrepresentable fractional values (compiler safeguard) | [#11111](https://github.com/phase-rs/phase/issues/11111), [#11814](https://github.com/phase-rs/phase/issues/11814) | `phase_rules_fractional_mana_cannot_round_down`, `phase_rules_fractional_stats_cannot_disappear` |

## Trigger and continuous effect performance

| IronSmith cause | Phase reports | Test filters |
|---|---|---|
| Board-wide P/T validation repeated for every counter recipient | [#12159](https://github.com/phase-rs/phase/issues/12159) | `phase_rules_checked_snapshots_prove_ordinary_counters_and_recheck_overflow` |
| Token additions force layer scans and nonmatching trigger snapshots | [#9127](https://github.com/phase-rs/phase/issues/9127) | `phase_rules_entry_type_filter_requires_complete_unambiguous_evidence`, `phase_rules_landfall_token_copies_preserve_each_listener`, `phase_rules_token_additions_do_not_force_layer_and_restriction_scans` |
| Trigger collection scans unrelated zones | [#9819](https://github.com/phase-rs/phase/issues/9819) | `phase_rules_graveyard_listener_does_not_force_library_scans` |

## Reports without an engine change

This review excludes AI decisions and presentation. It also separates unsupported variants, existing explicit compiler errors, and optional shortcuts that decline to automate an unproven loop from incorrect game outcomes.

| Disposition | Reason | Phase issue numbers |
|---|---|---|
| AI excluded | AI policy and AI mode support | 7165, 8052, 9223, 9673, 9675, 9677, 9678, 9714, 9715, 9717, 9718, 9882, 9883, 9893, 9894, 9898, 9911, 9913, 10320, 10507, 10845, 10855, 10856, 10862, 10885, 11225, 11595, 11650, 11856, 12087, 12095, 12103, 12211, 12217, 12218, 12255, 12326, 12423, 12458, 12463, 12465, 12535, 12901, 12968, 12970, 13060 |
| Correct behavior | Adventure linkage omitted in audit harness | 7997 |
| Correct behavior | Announcement versus affordability | 1235 |
| Correct behavior | Entry rider interpretation | 10882 |
| Correct behavior | Expected rules or shared turn behavior | 8055, 9530, 11619, 12410, 12433 |
| Correct behavior | Probe selected creature targets for both Bolts | 7823 |
| Outside engine scope | Card display and layout | 8446, 10144, 12119, 12437, 12448, 12464 |
| Outside engine scope | Catalog coverage and artwork | 12444 |
| Outside engine scope | Community deck validation | 8596 |
| Outside engine scope | Decision text and presentation | 7666, 7859, 9960, 12120, 12421, 12678 |
| Outside engine scope | Desktop payment allocation controls | 11862 |
| Outside engine scope | Documentation maintenance | 8709 |
| Outside engine scope | Event log presentation | 9679, 11502, 11559, 11857, 12010, 12517 |
| Outside engine scope | Linked target display only | 9917 |
| Outside engine scope | Prospective Aura characteristics | 11813 |
| Outside engine scope | Remembered hidden information display | 8134 |
| Outside engine scope | Requested feature or variant | 5056, 6701, 9493, 10750, 11758, 11874, 12004, 12701, 13030 |
| Outside engine scope | Shortcut action recording | 13014 |
| Outside engine scope | Shortcut determinism | 8050, 12143, 13027 |
| Outside engine scope | Shortcut library safety | 10541, 10542, 11578 |
| Outside engine scope | Shortcut replay cost | 12242 |
| Outside engine scope | Shortcut turn and step boundaries | 9926, 9928, 12017, 12037, 12149 |
| Outside engine scope | Undo granularity in client controls | 6475 |
| Outside engine scope | Unimplemented conditional mechanics | 11044, 11364, 12736 |
| Outside engine scope | Unimplemented digital card production | 7437, 9871 |
| Outside engine scope | Unimplemented supplemental card text | 9885, 9889 |
| Outside engine scope | Unimplemented variant choice | 7424, 7426, 7436, 8374 |
| Outside engine scope | Unimplemented variant replacement | 10186 |
| Outside engine scope | Unimplemented variant restrictions | 9855 |
| Outside engine scope | Unsupported phase and timing wording | 11213 |
| Outside engine scope | Unsupported playtest mechanics | 9699 |
