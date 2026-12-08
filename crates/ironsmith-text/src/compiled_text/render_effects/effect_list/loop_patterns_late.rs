{
        if idx + 1 < filtered.len()
            && let Some(compact) =
                describe_entered_attached_host_copy(filtered[idx], filtered[idx + 1])
        {
            parts.push(compact);
            idx += 2;
            continue;
        }
        if idx + 1 < filtered.len()
            && let Some(compact) =
                describe_consult_then_grant_to_match(filtered[idx], filtered[idx + 1])
        {
            parts.push(compact);
            idx += 2;
            continue;
        }
        if idx + 1 < filtered.len()
            && let Some(compact) = describe_control_target_then_former_opponent_draws(
                filtered[idx],
                filtered[idx + 1],
            )
        {
            parts.push(compact);
            idx += 2;
            continue;
        }
        if idx + 1 < filtered.len()
            && let Some(compact) = describe_tagged_and_related_others_shared_pump_grant(
                filtered[idx],
                filtered[idx + 1],
            )
        {
            parts.push(compact);
            idx += 2;
            continue;
        }
        if let Some((compact, consumed)) = describe_single_consult_move_shuffle(&filtered[idx..]) {
            parts.push(compact);
            idx += consumed;
            continue;
        }
        if idx + 6 < filtered.len()
            && let Some(look_at_top) =
                filtered[idx].downcast_ref::<crate::effects::LookAtTopCardsEffect>()
            && let Some(reveal_top) =
                filtered[idx + 1].downcast_ref::<crate::effects::RevealTaggedEffect>()
            && let Some(hand_choose) =
                filtered[idx + 2].downcast_ref::<crate::effects::ChooseObjectsEffect>()
            && let Some(matching_choose) =
                filtered[idx + 4].downcast_ref::<crate::effects::ChooseObjectsEffect>()
            && let Some(rest) =
                filtered[idx + 6].downcast_ref::<crate::effects::ForEachTaggedEffect>()
            && let Some(compact) =
                describe_looked_one_hand_then_matching_to_zone_rest_graveyard(
                    look_at_top,
                    Some(reveal_top),
                    hand_choose,
                    filtered[idx + 3],
                    matching_choose,
                    filtered[idx + 5],
                    rest,
                )
        {
            parts.push(compact);
            idx += 7;
            continue;
        }
        if idx + 5 < filtered.len()
            && let Some(look_at_top) =
                filtered[idx].downcast_ref::<crate::effects::LookAtTopCardsEffect>()
            && let Some(hand_choose) =
                filtered[idx + 1].downcast_ref::<crate::effects::ChooseObjectsEffect>()
            && let Some(matching_choose) =
                filtered[idx + 3].downcast_ref::<crate::effects::ChooseObjectsEffect>()
            && let Some(rest) =
                filtered[idx + 5].downcast_ref::<crate::effects::ForEachTaggedEffect>()
            && let Some(compact) =
                describe_looked_one_hand_then_matching_to_zone_rest_graveyard(
                    look_at_top,
                    None,
                    hand_choose,
                    filtered[idx + 2],
                    matching_choose,
                    filtered[idx + 4],
                    rest,
                )
        {
            parts.push(compact);
            idx += 6;
            continue;
        }
        if idx + 5 < filtered.len()
            && let Some(look_at_top) =
                filtered[idx].downcast_ref::<crate::effects::LookAtTopCardsEffect>()
            && let Some(choose) =
                filtered[idx + 1].downcast_ref::<crate::effects::ChooseObjectsEffect>()
            && let Some(exile) = unwrap_basic_tag_wrappers(filtered[idx + 2])
                .downcast_ref::<crate::effects::ExileEffect>()
            && let Some(rest) = filtered[idx + 3]
                .downcast_ref::<crate::effects::PutTaggedRemainderOnLibraryBottomEffect>(
            )
            && let Some(look_permission) =
                filtered[idx + 4].downcast_ref::<crate::effects::LookAtObjectsEffect>()
            && let Some(grant) =
                filtered[idx + 5].downcast_ref::<crate::effects::GrantPlayTaggedEffect>().filter(|permission| permission.alternative_cost.is_none())
            && let Some(compact) =
                describe_look_at_top_choose_exile_face_down_rest_bottom_then_play_while_exiled(
                    look_at_top,
                    choose,
                    exile,
                    rest,
                    Some(look_permission),
                    grant,
                )
        {
            parts.push(compact);
            idx += 6;
            continue;
        }
        if idx + 4 < filtered.len()
            && let Some(look_at_top) =
                filtered[idx].downcast_ref::<crate::effects::LookAtTopCardsEffect>()
            && let Some(choose) =
                filtered[idx + 1].downcast_ref::<crate::effects::ChooseObjectsEffect>()
            && let Some(reveal) =
                filtered[idx + 2].downcast_ref::<crate::effects::RevealTaggedEffect>()
            && let Some(remainder) = filtered[idx + 3]
                .downcast_ref::<crate::effects::PutTaggedRemainderOnLibraryBottomEffect>()
            && let Some(distribute) =
                filtered[idx + 4].downcast_ref::<crate::effects::ForEachTaggedEffect>()
            && let Some(compact) =
                describe_looked_reveal_selection_rest_bottom_land_creature_split(
                    look_at_top,
                    choose,
                    reveal,
                    remainder,
                    distribute,
                )
        {
            parts.push(compact);
            idx += 5;
            continue;
        }
        if idx + 2 < filtered.len()
            && let Some(rendered) =
                describe_damage_and_die_replacement_bundle(&filtered[idx..idx + 3])
        {
            parts.push(rendered);
            idx += 3;
            continue;
        }
        if idx + 3 < filtered.len()
            && let Some(rendered) =
                describe_reveal_hand_choose_graveyard_exile_bundle(&filtered[idx..idx + 4])
        {
            parts.push(rendered);
            idx += 4;
            continue;
        }
        if idx + 2 < filtered.len()
            && let Some(rendered) =
                describe_reveal_hand_choose_shuffle_into_library_bundle(&filtered[idx..idx + 3])
        {
            parts.push(rendered);
            idx += 3;
            continue;
        }
        if idx + 5 < filtered.len()
            && let Some(rendered) =
                describe_reveal_hand_exile_same_name_search_bundle(&filtered[idx..idx + 6])
        {
            parts.push(rendered);
            idx += 6;
            continue;
        }
        if idx + 2 < filtered.len()
            && let Some(rendered) =
                describe_tempting_offer_creature_return_bundle(&filtered[idx..idx + 3])
        {
            parts.push(rendered);
            idx += 3;
            continue;
        }
        if idx + 2 < filtered.len()
            && let Some(rendered) =
                describe_mill_return_land_else_counter_bundle(&filtered[idx..idx + 3])
        {
            parts.push(rendered);
            idx += 3;
            continue;
        }
        if idx + 3 < filtered.len()
            && let Some(rendered) =
                describe_mill_return_land_else_counter_bundle(&filtered[idx..idx + 4])
        {
            parts.push(rendered);
            idx += 4;
            continue;
        }
        if idx + 2 < filtered.len()
            && let Some(rendered) =
                describe_prior_effect_dynamic_count_token_bundle(&filtered[idx..idx + 3])
        {
            parts.push(rendered);
            idx += 3;
            continue;
        }
        if idx + 1 < filtered.len()
            && let Some(rendered) =
                describe_prior_effect_count_create_token_bundle(&filtered[idx..idx + 2])
        {
            parts.push(rendered);
            idx += 2;
            continue;
        }
        if idx + 2 < filtered.len()
            && let Some(rendered) = describe_dynamic_pt_token_bundle(&filtered[idx..idx + 3])
        {
            parts.push(rendered);
            idx += 3;
            continue;
        }
        if idx + 1 < filtered.len()
            && let Some(rendered) =
                describe_create_token_then_set_base_pt_bundle(&filtered[idx..idx + 2])
        {
            parts.push(rendered);
            idx += 2;
            continue;
        }
        if idx + 2 < filtered.len()
            && let Some(rendered) =
                describe_reveal_power_cards_for_mana_bundle(&filtered[idx..idx + 3])
        {
            parts.push(rendered);
            idx += 3;
            continue;
        }
        if idx + 2 < filtered.len()
            && let Some(rendered) =
                describe_reveal_top_hand_or_graveyard_bundle(&filtered[idx..idx + 3])
        {
            parts.push(rendered);
            idx += 3;
            continue;
        }
        if idx + 1 < filtered.len()
            && let Some(rendered) =
                describe_each_player_choose_unselected_bounce_bundle(&filtered[idx..])
        {
            parts.push(rendered);
            break;
        }
        if idx + 2 < filtered.len()
            && let Some(rendered) =
                describe_grant_keyword_and_unblockable_bundle(&filtered[idx..idx + 3])
        {
            parts.push(rendered);
            idx += 3;
            continue;
        }
        if idx + 1 < filtered.len()
            && let Some(rendered) =
                describe_return_creature_mana_value_scry_bundle(&filtered[idx..idx + 2])
        {
            parts.push(rendered);
            idx += 2;
            continue;
        }
        if idx + 5 < filtered.len()
            && let Some(rendered) = describe_exchange_control_bundle(&filtered[idx..idx + 6])
        {
            parts.push(rendered);
            idx += 6;
            continue;
        }
        if idx + 3 < filtered.len()
            && let Some(rendered) =
                describe_graveyard_mana_ladder_return_bundle(&filtered[idx..idx + 4])
        {
            parts.push(rendered);
            idx += 4;
            continue;
        }
        if idx + 2 < filtered.len()
            && let Some(rendered) =
                describe_linked_graveyard_return(&filtered[idx..idx + 3], downcast_move_to_zone)
        {
            parts.push(rendered);
            idx += 3;
            continue;
        }
        if idx + 2 < filtered.len()
            && let Some(rendered) =
                describe_random_hand_reveal_damage_bundle(&filtered[idx..idx + 3])
        {
            parts.push(rendered);
            idx += 3;
            continue;
        }
        if idx + 2 < filtered.len()
            && let Some(rendered) =
                describe_random_hand_reveal_life_loss_bundle(&filtered[idx..idx + 3])
        {
            parts.push(rendered);
            idx += 3;
            continue;
        }
        if idx + 1 < filtered.len()
            && let Some(rendered) = describe_random_hand_reveal_bundle(&filtered[idx..idx + 2])
        {
            parts.push(rendered);
            idx += 2;
            continue;
        }
        if idx + 2 < filtered.len()
            && let Some(rendered) =
                describe_choose_reveal_from_hand_then_reflexive_bundle(&filtered[idx..idx + 3])
        {
            parts.push(rendered);
            idx += 3;
            continue;
        }
        if idx + 1 < filtered.len()
            && let Some(rendered) =
                describe_choose_then_reveal_from_hand_bundle(&filtered[idx..idx + 2])
        {
            parts.push(rendered);
            idx += 2;
            continue;
        }
        if idx + 2 < filtered.len()
            && let Some(rendered) = describe_self_unblockable_bundle(&filtered[idx..idx + 3])
        {
            parts.push(rendered);
            idx += 3;
            continue;
        }
        if idx + 1 < filtered.len() {
            let create_and_grant = [(*filtered[idx]).clone(), (*filtered[idx + 1]).clone()];
            if let Some(rendered) = describe_create_token_then_grant_same_tag(&create_and_grant) {
                parts.push(rendered);
                idx += 2;
                continue;
            }
        }
        if idx + 1 < filtered.len()
            && let Some(rendered) =
                describe_target_pump_unblockable_bundle(&filtered[idx..idx + 2])
        {
            parts.push(rendered);
            idx += 2;
            continue;
        }
        if idx + 2 < filtered.len()
            && filtered[idx]
                .downcast_ref::<crate::effects::TagMatchingObjectsEffect>()
                .is_some()
            && let Some(rendered) = describe_tap_freeze_bundle(&filtered[idx..idx + 3])
        {
            parts.push(rendered);
            idx += 3;
            continue;
        }
        if idx + 1 < filtered.len()
            && let Some(rendered) = describe_tap_freeze_bundle(&filtered[idx..idx + 2])
        {
            parts.push(rendered);
            idx += 2;
            continue;
        }
        if idx + 1 < filtered.len()
            && let Some(rendered) = describe_target_freeze_bundle(&filtered[idx..idx + 2])
        {
            parts.push(rendered);
            idx += 2;
            continue;
        }
        if idx + 1 < filtered.len()
            && let Some(rendered) = describe_reveal_top_to_hand_bundle(&filtered[idx..idx + 2])
        {
            parts.push(rendered);
            idx += 2;
            continue;
        }

        if idx + 2 < filtered.len()
            && let Some(rendered) = render_random_exile_choose_copy_then_cast_copy(&[
                filtered[idx],
                filtered[idx + 1],
                filtered[idx + 2],
            ])
        {
            parts.push(rendered);
            idx += 3;
            continue;
        }

        if idx + 2 < filtered.len()
            && let Some(rendered) =
                render_shuffle_exile_top_then_cast_any_number_with_mana_value_cap(&[
                    filtered[idx],
                    filtered[idx + 1],
                    filtered[idx + 2],
                ])
        {
            parts.push(rendered);
            idx += 3;
            continue;
        }

        if idx + 2 < filtered.len()
            && let Some(rendered) = render_exile_top_then_put_from_among_onto_battlefield(&[
                filtered[idx],
                filtered[idx + 1],
                filtered[idx + 2],
            ])
        {
            parts.push(rendered);
            idx += 3;
            continue;
        }

        if idx + 1 < filtered.len()
            && let Some(rendered) = render_exile_top_then_cast_any_number_with_mana_value_cap(&[
                filtered[idx],
                filtered[idx + 1],
            ])
        {
            parts.push(rendered);
            idx += 2;
            continue;
        }

        if idx + 1 < filtered.len()
            && let Some(rendered) = render_each_player_exile_top_then_cast_any_number(&[
                filtered[idx],
                filtered[idx + 1],
            ])
        {
            parts.push(rendered);
            idx += 2;
            continue;
        }

        if idx + 1 < filtered.len()
            && let Some(rendered) = render_consult_reveal_put_all_revealed_into_hand(&[
                filtered[idx],
                filtered[idx + 1],
            ])
        {
            parts.push(rendered);
            idx += 2;
            continue;
        }

        if idx + 1 < filtered.len()
            && let Some(rendered) = render_consult_reveal_put_all_revealed_into_graveyard(&[
                filtered[idx],
                filtered[idx + 1],
            ])
        {
            parts.push(rendered);
            idx += 2;
            continue;
        }

        if idx + 2 < filtered.len()
            && let Some(rendered) = render_consult_reveal_put_battlefield_rest_graveyard(&[
                filtered[idx],
                filtered[idx + 1],
                filtered[idx + 2],
            ])
        {
            parts.push(rendered);
            idx += 3;
            continue;
        }

        if idx + 4 < filtered.len()
            && let Some(rendered) =
                render_sacrifice_then_consult_reveal_put_battlefield_rest_bottom(&[
                    filtered[idx],
                    filtered[idx + 1],
                    filtered[idx + 2],
                    filtered[idx + 3],
                    filtered[idx + 4],
                ])
        {
            parts.push(rendered);
            idx += 5;
            continue;
        }

        if idx + 3 < filtered.len()
            && let Some(rendered) =
                describe_destroy_consult_exile_collected_then_shuffle(&filtered[idx..idx + 4])
        {
            parts.push(rendered);
            idx += 4;
            continue;
        }

        if idx + 1 < filtered.len()
            && let Some(for_each) =
                filtered[idx + 1].downcast_ref::<crate::effects::ForEachTaggedEffect>()
            && let Some(rendered) = describe_destroy_for_each_destroyed_consult_exile_put_shuffle(
                filtered[idx],
                for_each,
            )
        {
            parts.push(rendered);
            idx += 2;
            continue;
        }

        if let Some((rendered, consumed)) = render_repeated_named_searches_to_hand(&filtered[idx..])
        {
            parts.push(rendered);
            idx += consumed;
            continue;
        }

        if let Some((rendered, consumed)) =
            render_single_named_search_to_hand_with_conditional_shuffle(&filtered[idx..])
        {
            parts.push(rendered);
            idx += consumed;
            continue;
        }

        // A run of independent optional single-target exiles reads as one
        // oracle sentence: "Exile up to one target artifact, up to one target
        // creature, ..., and/or up to one target land." — optionally followed
        // by a for-each-exiled reveal-until consult sentence.
        {
            fn up_to_one_target_exile_filter(effect: &Effect) -> Option<&ObjectFilter> {
                let exile =
                    unwrap_tag_wrappers(effect).downcast_ref::<crate::effects::ExileEffect>()?;
                let ChooseSpec::WithCount(inner, count) = &exile.spec else {
                    return None;
                };
                if count.min != 0 || count.max != Some(1) {
                    return None;
                }
                let ChooseSpec::Target(target_inner) = inner.as_ref() else {
                    return None;
                };
                let ChooseSpec::Object(filter) = target_inner.as_ref() else {
                    return None;
                };
                Some(filter)
            }

            fn up_to_one_aggregate_choice_filter<'a>(
                effect: &'a Effect,
                expected_tag: Option<&str>,
            ) -> Option<(&'a ObjectFilter, &'a str)> {
                let choose = effect.downcast_ref::<crate::effects::ChooseObjectsEffect>()?;
                if choose.count.min != 0
                    || choose.count.max != Some(1)
                    || choose.chooser != PlayerFilter::You
                    || choose_primary_zone(choose) != Some(Zone::Battlefield)
                    || choose.is_search
                    || !crate::cards::is_sentence_helper_tag(choose.tag.as_str(), "exiled")
                    || expected_tag.is_some_and(|tag| tag != choose.tag.as_str())
                {
                    return None;
                }
                Some((&choose.filter, choose.tag.as_str()))
            }

            let mut run_filters = Vec::new();
            let mut lookahead = idx;
            let mut aggregate_tag = None;
            while lookahead < filtered.len() {
                let Some((filter, tag)) =
                    up_to_one_aggregate_choice_filter(filtered[lookahead], aggregate_tag)
                else {
                    break;
                };
                aggregate_tag = Some(tag);
                run_filters.push(filter);
                lookahead += 1;
            }
            if run_filters.len() >= 2 {
                let Some(tag) = aggregate_tag else {
                    unreachable!("aggregate choices always establish a tag")
                };
                if lookahead < filtered.len() && is_move_to_exile_of_tag(filtered[lookahead], tag) {
                    lookahead += 1;
                } else {
                    run_filters.clear();
                    aggregate_tag = None;
                    lookahead = idx;
                }
            }
            if run_filters.is_empty() {
                while lookahead < filtered.len()
                    && let Some(filter) = up_to_one_target_exile_filter(filtered[lookahead])
                {
                    run_filters.push(filter);
                    lookahead += 1;
                }
            }
            if run_filters.len() >= 2 {
                let items = run_filters
                    .iter()
                    .map(|filter| {
                        let mut display = (*filter).clone();
                        if display.zone == Some(Zone::Battlefield) { display.zone = None; }
                        format!(
                            "up to one target {}",
                            strip_leading_article(&display.description())
                        )
                    })
                    .collect::<Vec<_>>();
                let (head_items, last_item) = items.split_at(items.len() - 1);
                let mut text = format!("Exile {}, and/or {}", head_items.join(", "), last_item[0]);
                let mut consumed = lookahead.saturating_sub(idx);
                let consult_selection = filtered.get(lookahead).and_then(|effect| {
                    if let Some(for_each) =
                        effect.downcast_ref::<crate::effects::ForEachTaggedEffect>()
                        && (for_each.tag.as_str() == crate::tag::SOURCE_EXILED_TAG
                            || aggregate_tag.is_some_and(|tag| for_each.tag.as_str() == tag))
                    {
                        return consult_reveal_put_battlefield_then_shuffle_selection(for_each);
                    }
                    let for_each = effect.downcast_ref::<crate::effects::ForEachObject>()?;
                    let iterates_aggregate =
                        filter_is_tagged_as(&for_each.filter, crate::tag::SOURCE_EXILED_TAG)
                            || aggregate_tag
                                .is_some_and(|tag| filter_is_tagged_as(&for_each.filter, tag));
                    iterates_aggregate.then(|| {
                        consult_reveal_put_battlefield_then_shuffle_effects(&for_each.effects)
                    })?
                });
                if let Some(selection) = consult_selection {
                    let permanent_types = [
                        CardType::Artifact,
                        CardType::Creature,
                        CardType::Enchantment,
                        CardType::Planeswalker,
                        CardType::Battle,
                        CardType::Land,
                    ];
                    let all_permanents = run_filters.iter().all(|filter| {
                        !filter.card_types.is_empty()
                            && filter
                                .card_types
                                .iter()
                                .all(|card_type| permanent_types.contains(card_type))
                    });
                    let distinct_types = run_filters
                        .iter()
                        .flat_map(|filter| filter.card_types.iter())
                        .collect::<std::collections::HashSet<_>>();
                    let noun = if all_permanents && distinct_types.len() > 1 {
                        "permanent".to_string()
                    } else if let [only] = distinct_types.iter().collect::<Vec<_>>()[..] {
                        only.to_string().to_ascii_lowercase()
                    } else {
                        "permanent".to_string()
                    };
                    // Inside the for-each the shared-type constraint points at
                    // the iterated object, which the oracle names "it".
                    let selection = selection.to_string();
                    text.push_str(&format!(
                        ". For each {noun} exiled this way, its controller reveals cards from the top of their library until they reveal {}, puts that card onto the battlefield, then shuffles",
                        with_indefinite_article(&selection)
                    ));
                    consumed += 1;
                }
                parts.push(text);
                idx += consumed;
                continue;
            }
        }

        if idx + 2 < filtered.len()
            && let Some(exiled_tag) =
                optional_nonland_permanent_choice(filtered[idx], Zone::Battlefield, None)
            && optional_nonland_permanent_choice(
                filtered[idx + 1],
                Zone::Graveyard,
                Some(exiled_tag),
            ) == Some(exiled_tag)
            && is_move_to_exile_of_tag(filtered[idx + 2], exiled_tag)
        {
            parts.push("Exile up to one target nonland permanent and up to one target nonland permanent card from a graveyard".to_string());
            idx += 3;
            continue;
        }

        if idx + 1 < filtered.len()
            && let Some(choose) =
                filtered[idx].downcast_ref::<crate::effects::ChooseObjectsEffect>()
            && let Some(schedule) =
                filtered[idx + 1].downcast_ref::<crate::effects::ScheduleDelayedTriggerEffect>()
        {
            let trigger_text = schedule.trigger.display().to_ascii_lowercase();
            if choose_targets_schedule_trigger(choose, schedule)
                && (trigger_text.contains("this creature attacks and isn't blocked")
                    || trigger_text.contains("this creature attacks and isnt blocked")
                    || (schedule.target_tag.as_ref().is_some_and(|tag| {
                        tag.as_str().contains("targeted")
                    }) && (trigger_text.contains("creature dies")
                        || trigger_text.contains("creature is put into a graveyard")
                        || trigger_text.contains("deals combat damage to"))))
            {
                let rendered = describe_effect(filtered[idx + 1]);
                if !rendered.is_empty() {
                    parts.push(rendered);
                }
                idx += 2;
                continue;
            }
        }

        if idx + 2 < filtered.len()
            && let Some(exiled_tag) =
                choose_exact_target_type(filtered[idx], crate::types::CardType::Creature, 2)
                    .or_else(|| {
                        tagged_exile_exact_target_type(
                            filtered[idx],
                            crate::types::CardType::Creature,
                            2,
                        )
                    })
            && is_move_to_exile_of_tag(filtered[idx + 1], exiled_tag)
            && let Some(for_each) =
                filtered[idx + 2].downcast_ref::<crate::effects::ForEachTaggedEffect>()
            && for_each.tag.as_str() == exiled_tag
            && consult_reveal_put_battlefield_then_shuffle_selection(for_each).as_deref()
                == Some("creature")
        {
            parts.push("Exile two target creatures. For each of those creatures, its controller reveals cards from the top of their library until they reveal a creature card, puts that card onto the battlefield, then shuffles the rest into their library".to_string());
            idx += 3;
            continue;
        }

        if idx + 1 < filtered.len()
            && let Some(exiled_tag) =
                tagged_exile_exact_target_type(filtered[idx], crate::types::CardType::Creature, 2)
            && let Some(for_each) =
                filtered[idx + 1].downcast_ref::<crate::effects::ForEachObject>()
            && (filter_is_tagged_as(&for_each.filter, exiled_tag)
                || filter_is_tagged_as(&for_each.filter, crate::tag::SOURCE_EXILED_TAG))
            && consult_reveal_put_battlefield_then_shuffle_effects(&for_each.effects).as_deref()
                == Some("creature")
        {
            parts.push("Exile two target creatures. For each of those creatures, its controller reveals cards from the top of their library until they reveal a creature card, puts that card onto the battlefield, then shuffles the rest into their library".to_string());
            idx += 2;
            continue;
        }
        if idx + 1 < filtered.len()
            && let Some(choose) =
                filtered[idx].downcast_ref::<crate::effects::ChooseObjectsEffect>()
            && let Some(for_each) =
                filtered[idx + 1].downcast_ref::<crate::effects::ForEachObject>()
            && let Some(compact) = describe_choose_then_for_each_object_copy(choose, for_each)
        {
            parts.push(compact);
            idx += 2;
            continue;
        }

        if idx + 1 < filtered.len()
            && let Some(exiled_tag) =
                tagged_exile_exact_target_type(filtered[idx], crate::types::CardType::Creature, 2)
            && let Some(for_each) =
                filtered[idx + 1].downcast_ref::<crate::effects::ForEachTaggedEffect>()
            && (for_each.tag.as_str() == exiled_tag
                || for_each.tag.as_str() == crate::tag::SOURCE_EXILED_TAG)
            && consult_reveal_put_battlefield_then_shuffle_selection(for_each).as_deref()
                == Some("creature")
        {
            parts.push("Exile two target creatures. For each of those creatures, its controller reveals cards from the top of their library until they reveal a creature card, puts that card onto the battlefield, then shuffles the rest into their library".to_string());
            idx += 2;
            continue;
        }

        if idx + 1 < filtered.len()
            && exile_exact_target_type(filtered[idx], crate::types::CardType::Creature, 2)
            && let Some(for_each) =
                filtered[idx + 1].downcast_ref::<crate::effects::ForEachTaggedEffect>()
            && (for_each.tag.as_str().starts_with("exiled_")
                || crate::cards::is_sentence_helper_tag(for_each.tag.as_str(), "exiled"))
            && consult_reveal_put_battlefield_then_shuffle_selection(for_each).as_deref()
                == Some("creature")
        {
            parts.push("Exile two target creatures. For each of those creatures, its controller reveals cards from the top of their library until they reveal a creature card, puts that card onto the battlefield, then shuffles the rest into their library".to_string());
            idx += 2;
            continue;
        }

        if idx + 1 < filtered.len()
            && let Some(exiled_tag) = tagged_exile_any_number_target_creatures(filtered[idx])
            && let Some(for_each) =
                filtered[idx + 1].downcast_ref::<crate::effects::ForEachTaggedEffect>()
            && for_each.tag.as_str() == exiled_tag
            && consult_reveal_put_battlefield_then_bottom_selection(for_each).is_some_and(
                |selection| {
                    matches!(
                        selection.as_str(),
                        "creature" | "creature card" | "creature card in library"
                    )
                },
            )
        {
            parts.push("Exile any number of target creatures controlled by different players. For each creature exiled this way, its controller reveals cards from the top of their library until they reveal a creature card, puts that card onto the battlefield, then puts the rest on the bottom of their library in a random order".to_string());
            idx += 2;
            continue;
        }

        if idx + 1 < filtered.len()
            && let Some(compact) =
                describe_counter_linked_grant_after_put(filtered[idx], filtered[idx + 1])
        {
            parts.push(compact);
            idx += 2;
            continue;
        }
        if idx + 1 < filtered.len()
            && let Some(compact) =
                describe_compact_tagged_apply_continuous_pair(filtered[idx], filtered[idx + 1])
        {
            parts.push(compact);
            idx += 2;
            continue;
        }
        if idx + 2 < filtered.len()
            && let Some(compact) =
                describe_destroyed_land_controller_basic_search_then_player_shuffle(
                    filtered[idx],
                    filtered[idx + 1],
                    filtered[idx + 2],
                )
        {
            parts.push(compact);
            idx += 3;
            continue;
        }
        if idx + 1 < filtered.len()
            && let Some(compact) = describe_destroyed_land_basic_search_then_player_shuffle(
                filtered[idx],
                filtered[idx + 1],
            )
        {
            parts.push(compact);
            idx += 2;
            continue;
        }
        if idx + 1 < filtered.len()
            && let Some(compact) =
                describe_destroy_then_doubled_life_loss(filtered[idx], filtered[idx + 1])
        {
            parts.push(compact);
            idx += 2;
            continue;
        }
        if idx + 1 < filtered.len()
            && let Some(first_apply) = apply_continuous_for_compaction(filtered[idx])
            && let Some(second_apply) = apply_continuous_for_compaction(filtered[idx + 1])
            && let Some(compact) = describe_compact_apply_continuous_pair(first_apply, second_apply)
        {
            parts.push(compact);
            idx += 2;
            continue;
        }
        if idx + 1 < filtered.len()
            && let Some(choose_creature_type) =
                filtered[idx].downcast_ref::<crate::effects::ChooseCreatureTypeEffect>()
            && let Some(compact) =
                describe_choose_creature_type_then_x_boost(choose_creature_type, filtered[idx + 1])
        {
            parts.push(compact);
            idx += 2;
            continue;
        }
        if idx + 1 < filtered.len()
            && let Some(choose_creature_type) =
                filtered[idx].downcast_ref::<crate::effects::ChooseCreatureTypeEffect>()
            && let Some(compact) = describe_choose_creature_type_then_must_attack(
                choose_creature_type,
                filtered[idx + 1],
            )
        {
            parts.push(compact);
            idx += 2;
            continue;
        }
        if idx + 1 < filtered.len()
            && let Some(choose) =
                filtered[idx].downcast_ref::<crate::effects::ChooseCardTypeEffect>()
            && let Some(phase_out) =
                filtered[idx + 1].downcast_ref::<crate::effects::PhaseOutEffect>()
            && let Some(compact) = describe_choose_type_then_phase_out(choose, phase_out)
        {
            parts.push(compact);
            idx += 2;
            continue;
        }
        if idx + 2 < filtered.len()
            && let Some(compact) = describe_put_onto_battlefield_attached(&filtered[idx..idx + 3])
        {
            parts.push(compact);
            idx += 3;
            continue;
        }
        if idx + 1 < filtered.len()
            && let Some(compact) = describe_put_onto_battlefield_attached(&filtered[idx..idx + 2])
        {
            parts.push(compact);
            idx += 2;
            continue;
        }
        if idx + 5 < filtered.len()
            && let Some(sacrifice_choose) =
                filtered[idx].downcast_ref::<crate::effects::ChooseObjectsEffect>()
            && let Some(sacrifice_with_id) =
                filtered[idx + 1].downcast_ref::<crate::effects::WithIdEffect>()
            && let Some(look_at_top) =
                filtered[idx + 2].downcast_ref::<crate::effects::LookAtTopCardsEffect>()
            && let Some(choose) =
                filtered[idx + 3].downcast_ref::<crate::effects::ChooseObjectsEffect>()
            && let Some(split) =
                filtered[idx + 4].downcast_ref::<crate::effects::ForEachTaggedEffect>()
            && let Some(rest) = filtered[idx + 5]
                .downcast_ref::<crate::effects::PutTaggedRemainderOnLibraryBottomEffect>(
            )
            && let Some(compact) =
                describe_sacrifice_reveal_top_choose_land_nonland_split_rest_bottom(
                    sacrifice_choose,
                    sacrifice_with_id,
                    look_at_top,
                    choose,
                    split,
                    rest,
                )
        {
            parts.push(compact);
            idx += 6;
            continue;
        }
        if idx + 1 < filtered.len()
            && let Some(choose) =
                filtered[idx].downcast_ref::<crate::effects::ChooseObjectsEffect>()
            && let Some(put_sticker) =
                filtered[idx + 1].downcast_ref::<crate::effects::PutStickerEffect>()
            && let Some(compact) = describe_choose_then_put_sticker(choose, put_sticker)
        {
            parts.push(compact);
            idx += 2;
            continue;
        }
        if idx + 1 < filtered.len()
            && let Some(tag_attached) =
                filtered[idx].downcast_ref::<crate::effects::TagAttachedToSourceEffect>()
            && let Some(compact) =
                describe_tag_attached_then_double_power(tag_attached, filtered[idx + 1])
        {
            parts.push(compact);
            idx += 2;
            continue;
        }
        if idx + 1 < filtered.len()
            && let Some(tag_attached) =
                filtered[idx].downcast_ref::<crate::effects::TagAttachedToSourceEffect>()
            && let Some(compact) =
                describe_tag_attached_then_tap_or_untap(tag_attached, filtered[idx + 1])
        {
            parts.push(compact);
            idx += 2;
            continue;
        }
        if idx + 1 < filtered.len()
            && let Some(tag_attached) =
                filtered[idx].downcast_ref::<crate::effects::TagAttachedToSourceEffect>()
            && let Some(compact) =
                describe_tag_attached_then_unattach(tag_attached, filtered[idx + 1])
        {
            parts.push(compact);
            idx += 2;
            continue;
        }
        if idx + 3 < filtered.len()
            && let Some(compact) = describe_exile_then_return_transformed_with_counter(
                filtered[idx],
                filtered[idx + 1],
                Some(filtered[idx + 2]),
                filtered[idx + 3],
            )
        {
            parts.push(compact);
            idx += 4;
            continue;
        }
        if idx + 2 < filtered.len()
            && let Some(compact) = describe_exile_then_return_transformed_with_counter(
                filtered[idx],
                filtered[idx + 1],
                None,
                filtered[idx + 2],
            )
        {
            parts.push(compact);
            idx += 3;
            continue;
        }
        if idx + 2 < filtered.len()
            && let Some(compact) = describe_exile_return_then_transform(
                filtered[idx],
                filtered[idx + 1],
                filtered[idx + 2],
            )
        {
            parts.push(compact);
            idx += 3;
            continue;
        }
        if idx + 1 < filtered.len()
            && let Some(compact) =
                describe_return_then_transform_or_convert(filtered[idx], filtered[idx + 1])
        {
            parts.push(compact);
            idx += 2;
            continue;
        }
        if idx + 1 < filtered.len()
            && let Some(tagged) = filtered[idx].downcast_ref::<crate::effects::TaggedEffect>()
            && let Some(move_back) = unwrap_basic_tag_wrappers(filtered[idx + 1])
                .downcast_ref::<crate::effects::MoveToZoneEffect>().filter(crate::effect_text_shared::is_plain_move)
            && let Some(compact) = describe_exile_then_return(tagged, move_back)
        {
            parts.push(compact);
            idx += 2;
            continue;
        }
        if idx + 1 < filtered.len()
            && let Some(compact) =
                describe_source_exile_then_return(filtered[idx], filtered[idx + 1])
        {
            parts.push(compact);
            idx += 2;
            continue;
        }
        if idx + 2 < filtered.len()
            && let Some(compact) = describe_create_attached_token_then_reflexive_fight(
                filtered[idx],
                filtered[idx + 1],
                filtered[idx + 2],
            )
        {
            parts.push(compact);
            idx += 3;
            continue;
        }
        if idx + 1 < filtered.len()
            && let Some(compact) =
                describe_create_token_attached_to_target(filtered[idx], filtered[idx + 1])
        {
            parts.push(compact);
            idx += 2;
            continue;
        }
        if let Some((compact, consumed)) =
            describe_immediate_observation_conditionals(&filtered[idx..])
        {
            parts.push(compact);
            idx += consumed;
            continue;
        }
        if idx + 1 < filtered.len()
            && let Some(reveal_top) =
                filtered[idx].downcast_ref::<crate::effects::RevealTopEffect>()
            && let Some(conditional) =
                filtered[idx + 1].downcast_ref::<crate::effects::ConditionalEffect>()
            && let Some(compact) =
                describe_reveal_top_then_if_put_into_hand(reveal_top, conditional)
        {
            parts.push(compact);
            idx += 2;
            continue;
        }
        if idx + 2 < filtered.len()
            && let Some(reveal_top) =
                filtered[idx].downcast_ref::<crate::effects::RevealTopEffect>()
            && let Some(with_id) = filtered[idx + 1].downcast_ref::<crate::effects::WithIdEffect>()
            && let Some(if_effect) = filtered[idx + 2].downcast_ref::<crate::effects::IfEffect>()
            && let Some(compact) =
                describe_reveal_top_may_put_otherwise_hand(reveal_top, with_id, if_effect)
        {
            parts.push(compact);
            idx += 3;
            continue;
        }
        if idx + 1 < filtered.len()
            && let Some(with_id) = filtered[idx].downcast_ref::<crate::effects::WithIdEffect>()
            && let Some(deal) = filtered[idx + 1].downcast_ref::<crate::effects::DealDamageEffect>()
            && let Some(compact) = describe_tap_then_damage_for_tapped_this_way(with_id, deal)
        {
            parts.push(compact);
            idx += 2;
            continue;
        }
        if idx + 1 < filtered.len()
            && let Some(with_id) = {
                let mut inner: &Effect = filtered[idx];
                while let Some(tagged) = inner.downcast_ref::<crate::effects::TaggedEffect>() {
                    inner = &tagged.effect;
                }
                inner.downcast_ref::<crate::effects::WithIdEffect>()
            }
            && let Some(choose_new) =
                filtered[idx + 1].downcast_ref::<crate::effects::ChooseNewTargetsEffect>()
            && let Some(compact) = describe_with_id_then_choose_new_targets(with_id, choose_new)
        {
            parts.push(compact);
            idx += 2;
            continue;
        }
        if idx + 1 < filtered.len()
            && let Some(with_id) = filtered[idx].downcast_ref::<crate::effects::WithIdEffect>()
            && let Some(may) = filtered[idx + 1].downcast_ref::<crate::effects::MayEffect>()
            && let Some(compact) = describe_with_id_then_may_choose_new_targets(with_id, may)
        {
            parts.push(compact);
            idx += 2;
            continue;
        }
        if idx + 1 < filtered.len()
            && let Some(with_id) = filtered[idx].downcast_ref::<crate::effects::WithIdEffect>()
            && let Some(for_players) =
                filtered[idx + 1].downcast_ref::<crate::effects::ForPlayersEffect>()
            && let Some(compact) =
                describe_with_id_then_for_players_if_happened(with_id, for_players)
        {
            parts.push(compact);
            idx += 2;
            continue;
        }
        if idx + 1 < filtered.len()
            && let Some(with_id) = filtered[idx].downcast_ref::<crate::effects::WithIdEffect>()
            && let Some(for_players) =
                filtered[idx + 1].downcast_ref::<crate::effects::ForPlayersEffect>()
            && let Some(compact) = describe_with_id_then_for_players_if_didnt(with_id, for_players)
        {
            parts.push(compact);
            idx += 2;
            continue;
        }
        if idx + 1 < filtered.len()
            && idx + 2 < filtered.len()
            && let Some(with_id) = filtered[idx].downcast_ref::<crate::effects::WithIdEffect>()
            && let Some(reflexive) =
                filtered[idx + 1].downcast_ref::<crate::effects::ReflexiveTriggerEffect>()
            && let Some(grant) =
                filtered[idx + 2].downcast_ref::<crate::effects::GrantPlayTaggedEffect>().filter(|permission| permission.alternative_cost.is_none())
            && let Some(compact) =
                describe_exile_play_then_reflexive_trigger(with_id, reflexive, grant)
        {
            parts.push(compact);
            idx += 3;
            continue;
        }
        // "Flip a coin. When you win the flip, X. When you lose the flip, Y."
        // Reflexive triggers keyed to your own coin flip name the flip result
        // instead of the generic "When you do / don't".
        if idx + 1 < filtered.len()
            && let Some(with_id) = filtered[idx].downcast_ref::<crate::effects::WithIdEffect>()
            && with_id
                .effect
                .downcast_ref::<crate::effects::FlipCoinEffect>()
                .is_some_and(|flip| flip.player == PlayerFilter::You && flip.count == 1)
        {
            let mut lookahead = idx + 1;
            let mut branch_parts = Vec::new();
            while lookahead < filtered.len() {
                let candidate = filtered[lookahead];
                let reflexive = candidate
                    .downcast_ref::<crate::effects::ReflexiveTriggerEffect>()
                    .or_else(|| {
                        candidate
                            .downcast_ref::<crate::effects::WithIdEffect>()
                            .and_then(|inner| {
                                inner
                                    .effect
                                    .downcast_ref::<crate::effects::ReflexiveTriggerEffect>()
                            })
                    });
                let Some(reflexive) = reflexive.filter(|reflexive| {
                    reflexive.condition == with_id.id
                        && matches!(
                            reflexive.predicate,
                            EffectPredicate::Happened | EffectPredicate::DidNotHappen
                        )
                }) else {
                    break;
                };
                let condition = if reflexive.predicate == EffectPredicate::Happened {
                    "When you win the flip"
                } else {
                    "When you lose the flip"
                };
                let triggered =
                    lowercase_first(&describe_result_branch_effect_list(&reflexive.effects));
                branch_parts.push(format!(
                    "{condition}, {}",
                    triggered.trim_end_matches('.')
                ));
                lookahead += 1;
            }
            if !branch_parts.is_empty() {
                let setup = capitalize_first(&describe_effect(&with_id.effect));
                parts.push(format!(
                    "{}. {}",
                    setup.trim_end_matches('.'),
                    branch_parts.join(". ")
                ));
                idx = lookahead;
                continue;
            }
        }
        if idx + 1 < filtered.len()
            && let Some(with_id) = filtered[idx].downcast_ref::<crate::effects::WithIdEffect>()
            && let Some(reflexive) =
                filtered[idx + 1].downcast_ref::<crate::effects::ReflexiveTriggerEffect>()
            && let Some(compact) = describe_with_id_then_reflexive_trigger(with_id, reflexive)
        {
            parts.push(compact);
            idx += 2;
            continue;
        }
        if idx + 1 < filtered.len()
            && let Some(with_id) = filtered[idx].downcast_ref::<crate::effects::WithIdEffect>()
            && let Some(if_effect) = filtered[idx + 1].downcast_ref::<crate::effects::IfEffect>()
            && if_effect.condition == with_id.id
            && if_effect.predicate == EffectPredicate::Happened
            && if_effect.else_.is_empty()
            && if_effect.then.len() == 2
            && let Some(rendered) = render_consult_reveal_put_battlefield_rest_graveyard(&[
                &with_id.effect,
                &if_effect.then[0],
                &if_effect.then[1],
            ])
        {
            parts.push(rendered);
            idx += 2;
            continue;
        }
        if let Some((compact, consumed)) =
            describe_wrapped_search_for_each_then_conditional_shuffle(&filtered[idx..])
        {
            parts.push(compact);
            idx += consumed;
            continue;
        }
        if idx + 1 < filtered.len()
            && let Some(with_id) = wrapped_with_id(filtered[idx])
        {
            let mut branch_parts = Vec::new();
            let mut saw_happened_branch = false;
            let mut happened_branch = None;
            let mut negated_prior_condition: Option<String> = None;
            let mut negated_prior_definite_player = false;
            let mut lookahead = idx + 1;
            // A silent tagging step between the optional setup and its result
            // gate ("you may look at the top five cards of your library. If
            // you do, ...", Call to the Kindred) renders nothing; the gate
            // still answers the setup.
            if lookahead + 1 < filtered.len()
                && filtered[lookahead]
                    .downcast_ref::<crate::effects::TagMatchingObjectsEffect>()
                    .is_some()
                && filtered[lookahead + 1]
                    .downcast_ref::<crate::effects::IfEffect>()
                    .is_some_and(|if_effect| if_effect.condition == with_id.id)
            {
                lookahead += 1;
            }
            while lookahead < filtered.len() {
                let if_effect = filtered[lookahead]
                    .downcast_ref::<crate::effects::IfEffect>()
                    .or_else(|| {
                        filtered[lookahead]
                            .downcast_ref::<crate::effects::WithIdEffect>()
                            .and_then(|nested| {
                                nested.effect.downcast_ref::<crate::effects::IfEffect>()
                            })
                    });
                let Some(if_effect) = if_effect else {
                    break;
                };
                if if_effect.condition != with_id.id {
                    break;
                }
                let Some(mut branch_text) = describe_with_id_if_clause(with_id, if_effect) else {
                    break;
                };
                if targeted_source_damage::prior_result_definite_player(if_effect)
                    && let Some((condition, followup)) = branch_text.split_once(", ")
                {
                    branch_text = format!(
                        "{condition}, {}",
                        targeted_source_damage::definite_player_pronoun_followup(followup)
                    );
                }
                let contextual_followup = happened_branch
                    .and_then(|prior| {
                        describe_player_or_planeswalker_backref_count_damage(prior, if_effect)
                    })
                    .map(|text| lowercase_first(&text));
                if saw_happened_branch
                    && if_effect.predicate == EffectPredicate::DidNotHappen
                    && if_effect.else_.is_empty()
                    && let Some(followup) = contextual_followup.as_deref().or_else(|| {
                        branch_text
                            .split_once(", ")
                            .map(|(_, followup)| followup)
                    })
                {
                    branch_text = if let Some(condition) =
                        describe_explicit_alternative_result_condition(
                            &with_id.effect,
                            &EffectPredicate::Happened,
                        )
                    {
                        format!("{condition}, {followup}")
                    } else {
                        format!("Otherwise, {followup}")
                    };
                }
                if if_effect.predicate == EffectPredicate::DidNotHappen
                    && if_effect.else_.is_empty()
                    && let Some(condition) = negated_prior_condition.as_deref()
                    && let Some((_, followup)) = branch_text.split_once(", ")
                {
                    let followup = if negated_prior_definite_player {
                        targeted_source_damage::definite_player_pronoun_followup(followup)
                    } else {
                        followup.to_string()
                    };
                    branch_text = format!("If {condition}, {followup}");
                }
                negated_prior_condition =
                    targeted_source_damage::negated_prior_result_branch_condition(if_effect);
                negated_prior_definite_player =
                    targeted_source_damage::prior_result_definite_player(if_effect);
                saw_happened_branch |= if_effect.predicate == EffectPredicate::Happened
                    && if_effect.else_.is_empty();
                if if_effect.predicate == EffectPredicate::Happened && if_effect.else_.is_empty() {
                    happened_branch = Some(if_effect);
                }
                branch_parts.push(branch_text);
                lookahead += 1;
            }
            // A bare payment offer whose only consequence is gated on its
            // payment ("Then if any player pays {2}, discard three cards.",
            // Rhystic Scrying): the branch already names the payment, so the
            // offer itself must not render as a dangling "unless" sentence.
            let setup_subsumed_by_branch = with_id
                .effect
                .downcast_ref::<crate::effects::UnlessPaysEffect>()
                .is_some_and(|unless_pays| unless_pays.effects.is_empty())
                && branch_parts.len() == 1
                && lookahead == idx + 2
                && filtered[idx + 1]
                    .downcast_ref::<crate::effects::IfEffect>()
                    .is_some_and(|if_effect| {
                        if_effect.predicate == EffectPredicate::WasDeclined
                            && if_effect.else_.is_empty()
                    })
                && branch_parts[0].starts_with("If ");
            if setup_subsumed_by_branch {
                parts.push(branch_parts.remove(0));
                idx = lookahead;
                continue;
            }
            if !branch_parts.is_empty() {
                let setup = describe_optional_setup_effect_for_if_happened(with_id)
                    .unwrap_or_else(|| describe_effect(&with_id.effect));
                parts.push(format!("{setup}. {}", branch_parts.join(". ")));
                idx = lookahead;
                continue;
            }
        }
        if idx + 1 < filtered.len()
            && let Some(tagged) = filtered[idx].downcast_ref::<crate::effects::TaggedEffect>()
            && let Some(deal) = filtered[idx + 1]
                .downcast_ref::<crate::effects::DealDamageEffect>().cloned()
                .or_else(|| describe_execute_power_damage_from_tag(filtered[idx + 1], &tagged.tag))
            && let Some(compact) = describe_tagged_target_then_power_damage(tagged, &deal)
        {
            parts.push(compact);
            idx += 2;
            continue;
        }
        if idx + 2 < filtered.len()
            && let Some(compact) = describe_target_power_damage_to_other_and_self(
                filtered[idx],
                filtered[idx + 1],
                filtered[idx + 2],
            )
        {
            parts.push(compact);
            idx += 3;
            continue;
        }
        if idx + 2 < filtered.len()
            && let Some(for_each_object) =
                filtered[idx].downcast_ref::<crate::effects::ForEachObject>()
            && let Some(shuffle) =
                filtered[idx + 2].downcast_ref::<crate::effects::ShuffleLibraryEffect>()
            && let Some(compact) = describe_for_each_same_name_search_to_battlefield(
                for_each_object,
                filtered[idx + 1],
                shuffle,
            )
        {
            parts.push(compact);
            idx += 3;
            continue;
        }
        if idx + 1 < filtered.len()
            && let Some(choose) =
                filtered[idx].downcast_ref::<crate::effects::ChooseObjectsEffect>()
            && let Some(for_each) =
                filtered[idx + 1].downcast_ref::<crate::effects::ForEachTaggedEffect>()
            && let Some(compact) = describe_choose_then_for_each_copy(choose, for_each)
        {
            parts.push(compact);
            idx += 2;
            continue;
        }
        if idx + 3 < filtered.len()
            && let Some(choose) =
                filtered[idx].downcast_ref::<crate::effects::ChooseObjectsEffect>()
            && let Some(for_each) =
                filtered[idx + 1].downcast_ref::<crate::effects::ForEachTaggedEffect>()
            && let Some(shuffle) =
                filtered[idx + 3].downcast_ref::<crate::effects::ShuffleLibraryEffect>()
            && let Some(compact) = describe_choose_then_for_each_same_name_search_to_battlefield(
                choose,
                for_each,
                filtered[idx + 2],
                shuffle,
            )
        {
            parts.push(compact);
            idx += 4;
            continue;
        }
        if idx + 2 < filtered.len()
            && let Some(choose) =
                filtered[idx].downcast_ref::<crate::effects::ChooseObjectsEffect>()
            && let Some(conditional) = structural_unwrap_render_wrappers(filtered[idx + 1])
                .downcast_ref::<crate::effects::ConditionalEffect>()
            && let Some(shuffle) = filtered[idx + 2]
                .downcast_ref::<crate::effects::ShuffleLibraryEffect>()
            && let Some(compact) =
                describe_search_conditional_may_battlefield_else_hand_then_shuffle(
                    choose,
                    conditional,
                    shuffle,
                )
        {
            parts.push(compact);
            idx += 3;
            continue;
        }
        if idx + 2 < filtered.len()
            && let Some(choose) =
                filtered[idx].downcast_ref::<crate::effects::ChooseObjectsEffect>()
            && let Some(reveal) =
                filtered[idx + 1].downcast_ref::<crate::effects::RevealTaggedEffect>()
            && reveal.tag == choose.tag
            && let Some(battlefield_conditional) =
                filtered[idx + 2].downcast_ref::<crate::effects::ConditionalEffect>()
            && let Some(hand_conditional) = filtered
                .get(idx + 3)
                .and_then(|effect| effect.downcast_ref::<crate::effects::ConditionalEffect>())
            && let Some(shuffle) = filtered
                .get(idx + 4)
                .and_then(|effect| effect.downcast_ref::<crate::effects::ShuffleLibraryEffect>())
            && let Some(compact) =
                describe_search_reveal_conditional_may_battlefield_else_hand_then_shuffle(
                    choose,
                    reveal,
                    battlefield_conditional,
                    hand_conditional,
                    shuffle,
                )
        {
            parts.push(compact);
            idx += 5;
            continue;
        }
        if idx + 2 < filtered.len()
            && let Some(choose) =
                filtered[idx].downcast_ref::<crate::effects::ChooseObjectsEffect>()
            && let Some(reveal) =
                filtered[idx + 1].downcast_ref::<crate::effects::RevealTaggedEffect>()
            && reveal.tag == choose.tag
            && let Some(conditional) =
                filtered[idx + 2].downcast_ref::<crate::effects::ConditionalEffect>()
            && let Some(shuffle) = filtered
                .get(idx + 3)
                .and_then(|effect| effect.downcast_ref::<crate::effects::ShuffleLibraryEffect>())
            && let Some(compact) = describe_search_reveal_named_conditional_move_then_shuffle(
                choose,
                reveal,
                conditional,
                shuffle,
            )
        {
            parts.push(compact);
            idx += 4;
            continue;
        }
        if idx + 2 < filtered.len()
            && let Some(choose) =
                filtered[idx].downcast_ref::<crate::effects::ChooseObjectsEffect>()
            && let Some(reveal) =
                filtered[idx + 1].downcast_ref::<crate::effects::RevealTaggedEffect>()
            && reveal.tag == choose.tag
            && let Some(conditional) =
                filtered[idx + 2].downcast_ref::<crate::effects::ConditionalEffect>()
            && let Some(shuffle) = filtered
                .get(idx + 3)
                .and_then(|effect| effect.downcast_ref::<crate::effects::ShuffleLibraryEffect>())
            && let Some(compact) = describe_search_reveal_conditional_move_then_shuffle(
                choose,
                reveal,
                conditional,
                shuffle,
            )
        {
            parts.push(compact);
            idx += 4;
            continue;
        }
        if idx + 2 < filtered.len()
            && let Some(choose) =
                filtered[idx].downcast_ref::<crate::effects::ChooseObjectsEffect>()
            && let Some(reveal) =
                filtered[idx + 1].downcast_ref::<crate::effects::RevealTaggedEffect>()
            && reveal.tag == choose.tag
            && let Some(move_to_zone) =
                filtered[idx + 2].downcast_ref::<crate::effects::MoveToZoneEffect>().filter(crate::effect_text_shared::is_plain_move)
        {
            let shuffle = filtered
                .get(idx + 3)
                .and_then(|effect| effect.downcast_ref::<crate::effects::ShuffleLibraryEffect>());
            if let Some(compact) =
                describe_search_choose_then_move(choose, Some(reveal), move_to_zone, shuffle)
            {
                parts.push(compact);
                idx += if shuffle.is_some() { 4 } else { 3 };
                continue;
            }
        }
        if idx + 2 < filtered.len()
            && let Some(choose) =
                filtered[idx].downcast_ref::<crate::effects::ChooseObjectsEffect>()
            && let Some(reveal) =
                filtered[idx + 1].downcast_ref::<crate::effects::RevealTaggedEffect>()
            && reveal.tag == choose.tag
            && let Some(for_each) =
                filtered[idx + 2].downcast_ref::<crate::effects::ForEachTaggedEffect>()
        {
            let shuffle = filtered
                .get(idx + 3)
                .and_then(|effect| effect.downcast_ref::<crate::effects::ShuffleLibraryEffect>());
            let mut revealed_choose = choose.clone();
            revealed_choose.reveal = true;
            if let Some(compact) =
                describe_search_choose_for_each(&revealed_choose, for_each, shuffle, false)
            {
                parts.push(compact);
                idx += if shuffle.is_some() { 4 } else { 3 };
                continue;
            }
            if let Some(move_to_zone) =
                filtered[idx + 2].downcast_ref::<crate::effects::MoveToZoneEffect>().filter(crate::effect_text_shared::is_plain_move)
            {
                let shuffle = filtered.get(idx + 3).and_then(|effect| {
                    effect.downcast_ref::<crate::effects::ShuffleLibraryEffect>()
                });
                if let Some(compact) =
                    describe_search_choose_then_move(choose, Some(reveal), move_to_zone, shuffle)
                {
                    parts.push(compact);
                    idx += if shuffle.is_some() { 4 } else { 3 };
                    continue;
                }
            }
            if let Some(exile) = filtered[idx + 2].downcast_ref::<crate::effects::ExileEffect>() {
                let shuffle = filtered.get(idx + 3).and_then(|effect| {
                    effect.downcast_ref::<crate::effects::ShuffleLibraryEffect>()
                });
                if let Some(compact) =
                    describe_search_choose_then_exile(choose, Some(reveal), exile, shuffle)
                {
                    parts.push(compact);
                    idx += if shuffle.is_some() { 4 } else { 3 };
                    continue;
                }
            }
            if let Some(return_to_hand) =
                filtered[idx + 2].downcast_ref::<crate::effects::ReturnToHandEffect>()
            {
                let shuffle = filtered.get(idx + 3).and_then(|effect| {
                    effect.downcast_ref::<crate::effects::ShuffleLibraryEffect>()
                });
                if let Some(compact) = describe_search_choose_then_return_to_hand(
                    choose,
                    Some(reveal),
                    return_to_hand,
                    shuffle,
                ) {
                    parts.push(compact);
                    idx += if shuffle.is_some() { 4 } else { 3 };
                    continue;
                }
            }
        }
        if idx + 3 < filtered.len()
            && let Some(choose) =
                filtered[idx].downcast_ref::<crate::effects::ChooseObjectsEffect>()
            && let Some(shuffle) =
                filtered[idx + 2].downcast_ref::<crate::effects::ShuffleLibraryEffect>()
        {
            if let Some(exile) =
                unwrap_tag_wrappers(filtered[idx + 1]).downcast_ref::<crate::effects::ExileEffect>()
                && let Some(conditional) =
                    filtered[idx + 3].downcast_ref::<crate::effects::ConditionalEffect>()
                && let Some(compact) =
                    describe_search_face_down_exile_shuffle_conditional_cast_else_hand(
                        choose,
                        exile,
                        shuffle,
                        conditional,
                    )
            {
                parts.push(compact);
                idx += 4;
                continue;
            }
            if let Some(compact) = describe_search_choose_then_exile_and_cast(
                choose,
                filtered[idx + 1],
                shuffle,
                filtered[idx + 3],
            ) {
                parts.push(compact);
                idx += 4;
                continue;
            }
        }
        if idx + 2 < filtered.len()
            && let Some(choose) =
                filtered[idx].downcast_ref::<crate::effects::ChooseObjectsEffect>()
            && let Some(shuffle) =
                filtered[idx + 2].downcast_ref::<crate::effects::ShuffleLibraryEffect>()
            && let Some(compact) = describe_search_choose_then_cast_then_shuffle(
                choose,
                filtered[idx + 1],
                shuffle,
            )
        {
            parts.push(compact);
            idx += 3;
            continue;
        }
        if idx + 1 < filtered.len()
            && let Some(choose) =
                filtered[idx].downcast_ref::<crate::effects::ChooseObjectsEffect>()
        {
            let next_effect = unwrap_tag_wrappers(filtered[idx + 1]);
            let shuffle = filtered
                .get(idx + 2)
                .and_then(|effect| effect.downcast_ref::<crate::effects::ShuffleLibraryEffect>());
            if let Some(put) = next_effect.downcast_ref::<crate::effects::PutOntoBattlefieldEffect>()
                && let Some(compact) = describe_search_choose_then_put(choose, put, shuffle)
            {
                parts.push(compact);
                idx += if shuffle.is_some() { 3 } else { 2 };
                continue;
            }
            if let Some(move_to_zone) =
                next_effect.downcast_ref::<crate::effects::MoveToZoneEffect>().filter(crate::effect_text_shared::is_plain_move)
                && let Some(compact) =
                    describe_search_choose_then_move(choose, None, move_to_zone, shuffle)
            {
                parts.push(compact);
                idx += if shuffle.is_some() { 3 } else { 2 };
                continue;
            }
            if let Some(exile) = next_effect.downcast_ref::<crate::effects::ExileEffect>()
                && let Some(compact) =
                    describe_search_choose_then_exile(choose, None, exile, shuffle)
            {
                parts.push(compact);
                idx += if shuffle.is_some() { 3 } else { 2 };
                continue;
            }
            if let Some(return_to_hand) =
                next_effect.downcast_ref::<crate::effects::ReturnToHandEffect>()
                && let Some(compact) = describe_search_choose_then_return_to_hand(
                    choose,
                    None,
                    return_to_hand,
                    shuffle,
                )
            {
                parts.push(compact);
                idx += if shuffle.is_some() { 3 } else { 2 };
                continue;
            }
        }
        if idx + 1 < filtered.len()
            && let Some(choose) =
                filtered[idx].downcast_ref::<crate::effects::ChooseObjectsEffect>()
            && let Some(for_each) =
                filtered[idx + 1].downcast_ref::<crate::effects::ForEachTaggedEffect>()
        {
            let shuffle = filtered
                .get(idx + 2)
                .and_then(|effect| effect.downcast_ref::<crate::effects::ShuffleLibraryEffect>());
            if let Some(compact) = describe_search_choose_for_each(choose, for_each, shuffle, false)
            {
                parts.push(compact);
                idx += if shuffle.is_some() { 3 } else { 2 };
                continue;
            }
            if let Some(move_to_zone) =
                filtered[idx + 1].downcast_ref::<crate::effects::MoveToZoneEffect>().filter(crate::effect_text_shared::is_plain_move)
            {
                let shuffle = filtered.get(idx + 2).and_then(|effect| {
                    effect.downcast_ref::<crate::effects::ShuffleLibraryEffect>()
                });
                if let Some(compact) =
                    describe_search_choose_then_move(choose, None, move_to_zone, shuffle)
                {
                    parts.push(compact);
                    idx += if shuffle.is_some() { 3 } else { 2 };
                    continue;
                }
            }
            if let Some(exile) = filtered[idx + 1].downcast_ref::<crate::effects::ExileEffect>() {
                let shuffle = filtered.get(idx + 2).and_then(|effect| {
                    effect.downcast_ref::<crate::effects::ShuffleLibraryEffect>()
                });
                if let Some(compact) =
                    describe_search_choose_then_exile(choose, None, exile, shuffle)
                {
                    parts.push(compact);
                    idx += if shuffle.is_some() { 3 } else { 2 };
                    continue;
                }
            }
            if let Some(return_to_hand) =
                filtered[idx + 1].downcast_ref::<crate::effects::ReturnToHandEffect>()
            {
                let shuffle = filtered.get(idx + 2).and_then(|effect| {
                    effect.downcast_ref::<crate::effects::ShuffleLibraryEffect>()
                });
                if let Some(compact) = describe_search_choose_then_return_to_hand(
                    choose,
                    None,
                    return_to_hand,
                    shuffle,
                ) {
                    parts.push(compact);
                    idx += if shuffle.is_some() { 3 } else { 2 };
                    continue;
                }
            }
        }
        if idx + 2 < filtered.len()
            && let Some(choose) =
                filtered[idx].downcast_ref::<crate::effects::ChooseObjectsEffect>()
            && let Some(shuffle) =
                filtered[idx + 1].downcast_ref::<crate::effects::ShuffleLibraryEffect>()
            && let Some(for_each) =
                filtered[idx + 2].downcast_ref::<crate::effects::ForEachTaggedEffect>()
            && let Some(compact) =
                describe_search_choose_for_each(choose, for_each, Some(shuffle), true)
        {
            parts.push(compact);
            idx += 3;
            continue;
        }
        if idx + 2 < filtered.len()
            && let Some(choose) =
                filtered[idx].downcast_ref::<crate::effects::ChooseObjectsEffect>()
            && let Some(exile) = filtered[idx + 1].downcast_ref::<crate::effects::ExileEffect>()
            && let Some(put) = filtered[idx + 2].downcast_ref::<crate::effects::PutCountersEffect>()
            && let Some(compact) = describe_choose_exile_then_put_counter(choose, exile, put)
        {
            parts.push(compact);
            idx += 3;
            continue;
        }
        if idx + 1 < filtered.len()
            && let Some(choose) =
                filtered[idx].downcast_ref::<crate::effects::ChooseObjectsEffect>()
            && let Some(exile) = filtered[idx + 1].downcast_ref::<crate::effects::ExileEffect>()
            && let Some(compact) = describe_choose_then_exile(choose, exile)
        {
            parts.push(compact);
            idx += 2;
            continue;
        }
        if idx + 4 < filtered.len()
            && let Some(compact) =
                describe_for_players_choose_move_then_characteristics(&filtered[idx..idx + 5])
        {
            parts.push(compact);
            idx += 5;
            continue;
        }
        if idx + 2 < filtered.len()
            && let Some(compact) = describe_for_players_choose_move_then_combined_characteristics(
                &filtered[idx..idx + 3],
            )
        {
            parts.push(compact);
            idx += 3;
            continue;
        }
        if idx + 1 < filtered.len()
            && let Some(with_id) = filtered[idx].downcast_ref::<crate::effects::WithIdEffect>()
            && let Some(for_players) = with_id
                .effect
                .downcast_ref::<crate::effects::ForPlayersEffect>()
            && for_players.filter == PlayerFilter::Opponent
            && let [lose_effect] = for_players.effects.as_slice()
            && let Some(lose) = lose_effect.downcast_ref::<crate::effects::LoseLifeEffect>()
            && matches!(lose.player, ChooseSpec::Player(PlayerFilter::IteratedPlayer))
            && let Some(gain) = filtered[idx + 1].downcast_ref::<crate::effects::GainLifeEffect>()
            && matches!(gain.player, ChooseSpec::Player(PlayerFilter::You))
            && matches!(
                gain.amount.unhinted(),
                Value::EffectMetric {
                    effect_id,
                    metric: crate::effect::EffectMetric::LifeLost,
                    ..
                } if *effect_id == with_id.id
            )
            && let Some(where_x) = describe_where_x_basis(&lose.amount)
        {
            parts.push(format!(
                "Each opponent loses X life, where X is {where_x}. You gain life equal to the life lost this way"
            ));
            idx += 2;
            continue;
        }
        if idx + 1 < filtered.len()
            && let Some(for_players) =
                filtered[idx].downcast_ref::<crate::effects::ForPlayersEffect>()
            && let Some(move_to_zone) = unwrap_tag_wrappers(filtered[idx + 1])
                .downcast_ref::<crate::effects::MoveToZoneEffect>().filter(crate::effect_text_shared::is_plain_move)
            && let Some(compact) =
                describe_for_players_choose_then_move_to_battlefield(for_players, move_to_zone)
        {
            parts.push(compact);
            idx += 2;
            continue;
        }
        if idx + 1 < filtered.len()
            && let Some(choose) =
                filtered[idx].downcast_ref::<crate::effects::ChooseObjectsEffect>()
            && let Some(move_to_zone) = unwrap_tag_wrappers(filtered[idx + 1])
                .downcast_ref::<crate::effects::MoveToZoneEffect>().filter(crate::effect_text_shared::is_plain_move)
            && let Some(compact) = describe_choose_then_move_to_hand(choose, move_to_zone)
        {
            parts.push(compact);
            idx += 2;
            continue;
        }
        if idx + 1 < filtered.len()
            && let Some(choose) =
                filtered[idx].downcast_ref::<crate::effects::ChooseObjectsEffect>()
            && let Some(move_to_zone) = unwrap_tag_wrappers(filtered[idx + 1])
                .downcast_ref::<crate::effects::MoveToZoneEffect>().filter(crate::effect_text_shared::is_plain_move)
            && let Some(compact) = describe_choose_then_move_to_graveyard(choose, move_to_zone)
        {
            parts.push(compact);
            idx += 2;
            continue;
        }
        if idx + 1 < filtered.len()
            && let Some(choose) =
                filtered[idx].downcast_ref::<crate::effects::ChooseObjectsEffect>()
            && let Some(move_to_zone) =
                filtered[idx + 1].downcast_ref::<crate::effects::MoveToZoneEffect>().filter(crate::effect_text_shared::is_plain_move)
            && let Some(compact) = describe_choose_then_move_to_battlefield(choose, move_to_zone)
        {
            parts.push(compact);
            idx += 2;
            continue;
        }
        if idx + 1 < filtered.len()
            && let Some(choose) =
                filtered[idx].downcast_ref::<crate::effects::ChooseObjectsEffect>()
            && let Some(move_to_zone) = unwrap_tag_wrappers(filtered[idx + 1])
                .downcast_ref::<crate::effects::MoveToZoneEffect>().filter(crate::effect_text_shared::is_plain_move)
            && let Some(compact) = describe_choose_then_move_to_battlefield(choose, move_to_zone)
        {
            parts.push(compact);
            idx += 2;
            continue;
        }
        if idx + 1 < filtered.len()
            && let Some(choose) =
                filtered[idx].downcast_ref::<crate::effects::ChooseObjectsEffect>()
            && let Some(move_to_zone) = unwrap_tag_wrappers(filtered[idx + 1])
                .downcast_ref::<crate::effects::MoveToZoneEffect>().filter(crate::effect_text_shared::is_plain_move)
            && let Some(compact) = describe_choose_then_move_to_library(choose, move_to_zone)
        {
            parts.push(compact);
            idx += 2;
            continue;
        }
        if idx + 1 < filtered.len()
            && let Some(choose) =
                filtered[idx].downcast_ref::<crate::effects::ChooseObjectsEffect>()
            && let Some(return_to_hand) =
                filtered[idx + 1].downcast_ref::<crate::effects::ReturnToHandEffect>()
            && let Some(compact) =
                describe_target_player_choose_half_then_return_to_hand(choose, return_to_hand)
        {
            parts.push(compact);
            idx += 2;
            continue;
        }
        if idx + 2 < filtered.len()
            && let Some(for_players) =
                filtered[idx].downcast_ref::<crate::effects::ForPlayersEffect>()
            && let Some(look) =
                filtered[idx + 1].downcast_ref::<crate::effects::LookAtObjectsEffect>()
            && let Some(grant) =
                filtered[idx + 2].downcast_ref::<crate::effects::GrantPlayTaggedEffect>().filter(|permission| permission.alternative_cost.is_none())
            && let Some(compact) =
                describe_for_players_bottom_library_exile_then_look_cast(for_players, look, grant)
        {
            parts.push(compact);
            idx += 3;
            continue;
        }
        if idx + 2 < filtered.len()
            && let Some(look_at_top) =
                filtered[idx].downcast_ref::<crate::effects::LookAtTopCardsEffect>()
            && let Some(conditional) =
                filtered[idx + 1].downcast_ref::<crate::effects::ConditionalEffect>()
            && let Some(bottom_conditional) =
                filtered[idx + 2].downcast_ref::<crate::effects::ConditionalEffect>()
            && let Some(compact) =
                describe_look_top_card_if_matching_may_reveal_put_hand_else_bottom(
                    look_at_top,
                    conditional,
                    bottom_conditional,
                )
        {
            parts.push(compact);
            idx += 3;
            continue;
        }
        if idx + 1 < filtered.len()
            && let Some(look_at_top) =
                filtered[idx].downcast_ref::<crate::effects::LookAtTopCardsEffect>()
            && let Some(conditional) =
                filtered[idx + 1].downcast_ref::<crate::effects::ConditionalEffect>()
            && let Some(compact) =
                describe_nested_look_top_card_matching_hand_else_bottom(look_at_top, conditional)
        {
            parts.push(compact);
            idx += 2;
            continue;
        }
        if idx + 1 < filtered.len()
            && let Some(look_at_top) =
                filtered[idx].downcast_ref::<crate::effects::LookAtTopCardsEffect>()
            && let Some(conditional) =
                filtered[idx + 1].downcast_ref::<crate::effects::ConditionalEffect>()
            && let Some(compact) =
                describe_look_top_card_if_matching_may_reveal_put_hand(look_at_top, conditional)
        {
            parts.push(compact);
            idx += 2;
            continue;
        }
        if idx + 1 < filtered.len()
            && let Some(look_at_top) =
                filtered[idx].downcast_ref::<crate::effects::LookAtTopCardsEffect>()
            && let Some(move_to_zone) =
                filtered[idx + 1].downcast_ref::<crate::effects::MoveToZoneEffect>().filter(crate::effect_text_shared::is_plain_move)
            && let Some(compact) =
                describe_look_at_top_then_move_to_exile(look_at_top, move_to_zone)
        {
            parts.push(compact);
            idx += 2;
            continue;
        }
        if idx + 2 < filtered.len()
            && let Some(exile_top) = unwrap_tag_wrappers(filtered[idx])
                .downcast_ref::<crate::effects::ExileTopOfLibraryEffect>()
            && let Some(grant_play) = unwrap_tag_wrappers(filtered[idx + 1])
                .downcast_ref::<crate::effects::GrantPlayTaggedEffect>().filter(|permission| permission.alternative_cost.is_none())
            && let Some(grant_free_cast) =
                unwrap_tag_wrappers(filtered[idx + 2])
                    .downcast_ref::<crate::effects::GrantTaggedSpellFreeCastUntilEndOfTurnEffect>()
            && let Some(compact) = describe_exile_top_then_play_without_paying_mana(
                exile_top,
                grant_play,
                grant_free_cast,
            )
        {
            parts.push(compact);
            idx += 3;
            continue;
        }
        if idx + 1 < filtered.len()
            && let Some(exile_top) = unwrap_tag_wrappers(filtered[idx])
                .downcast_ref::<crate::effects::ExileTopOfLibraryEffect>()
            && let Some(may) = unwrap_basic_tag_wrappers(filtered[idx + 1])
                .downcast_ref::<crate::effects::MayEffect>()
            && let Some(compact) = describe_exile_top_then_may_cast(exile_top, may)
        {
            parts.push(compact);
            idx += 2;
            continue;
        }
        if idx + 4 < filtered.len()
            && let Some(shuffle) =
                filtered[idx].downcast_ref::<crate::effects::ShuffleLibraryEffect>()
            && let Some(reveal_top) =
                filtered[idx + 1].downcast_ref::<crate::effects::RevealTopEffect>()
            && let Some(reveal_permission) = unwrap_tag_wrappers(filtered[idx + 2])
                .downcast_ref::<crate::effects::ApplyContinuousEffect>(
            )
            && let Some(grant_play) =
                filtered[idx + 3].downcast_ref::<crate::effects::GrantPlayTaggedEffect>().filter(|permission| permission.alternative_cost.is_none())
            && let Some(grant_free_cast) =
                filtered[idx + 4]
                    .downcast_ref::<crate::effects::GrantTaggedSpellFreeCastUntilEndOfTurnEffect>()
            && let Some(compact) =
                describe_shuffle_then_reveal_top_then_temporarily_play_revealed_top_card(
                    shuffle,
                    reveal_top,
                    reveal_permission,
                    grant_play,
                    grant_free_cast,
                )
        {
            parts.push(compact);
            idx += 5;
            continue;
        }
        if idx + 3 < filtered.len()
            && let Some(reveal_top) =
                filtered[idx].downcast_ref::<crate::effects::RevealTopEffect>()
            && let Some(reveal_permission) = unwrap_tag_wrappers(filtered[idx + 1])
                .downcast_ref::<crate::effects::ApplyContinuousEffect>(
            )
            && let Some(grant_play) =
                filtered[idx + 2].downcast_ref::<crate::effects::GrantPlayTaggedEffect>().filter(|permission| permission.alternative_cost.is_none())
            && let Some(grant_free_cast) =
                filtered[idx + 3]
                    .downcast_ref::<crate::effects::GrantTaggedSpellFreeCastUntilEndOfTurnEffect>()
            && let Some(compact) = describe_reveal_top_then_temporarily_play_revealed_top_card(
                reveal_top,
                reveal_permission,
                grant_play,
                grant_free_cast,
            )
        {
            parts.push(compact);
            idx += 4;
            continue;
        }
        if idx + 2 < filtered.len()
            && let Some(exile_top) =
                filtered[idx].downcast_ref::<crate::effects::ExileTopOfLibraryEffect>()
            && let Some(choose) =
                filtered[idx + 1].downcast_ref::<crate::effects::ChooseObjectsEffect>()
            && let Some(grant_play) =
                filtered[idx + 2].downcast_ref::<crate::effects::GrantPlayTaggedEffect>().filter(|permission| permission.alternative_cost.is_none())
            && let Some(compact) =
                describe_exile_top_choose_one_then_play(exile_top, choose, grant_play)
        {
            parts.push(compact);
            idx += 3;
            continue;
        }
        if idx + 2 < filtered.len()
            && let Some(tag_triggering) =
                filtered[idx].downcast_ref::<crate::effects::TagTriggeringObjectEffect>()
            && let Some(exile_top) =
                filtered[idx + 1].downcast_ref::<crate::effects::ExileTopOfLibraryEffect>()
            && let Some(grant_play) =
                filtered[idx + 2].downcast_ref::<crate::effects::GrantPlayTaggedEffect>().filter(|permission| permission.alternative_cost.is_none())
            && let Some(compact) = describe_triggering_counter_count_exile_top_then_play(
                tag_triggering,
                exile_top,
                grant_play,
            )
        {
            parts.push(compact);
            idx += 3;
            continue;
        }
        if idx + 1 < filtered.len()
            && let Some(exile_top) =
                filtered[idx].downcast_ref::<crate::effects::ExileTopOfLibraryEffect>()
            && let Some(grant_play) =
                filtered[idx + 1].downcast_ref::<crate::effects::GrantPlayTaggedEffect>().filter(|permission| permission.alternative_cost.is_none())
            && let Some(compact) = describe_exile_top_then_play(
                exile_top,
                grant_play,
                idx.checked_sub(1)
                    .and_then(|previous_idx| {
                        filtered[previous_idx]
                            .downcast_ref::<crate::effects::GrantNextSpellCostReductionEffect>()
                    })
                    .and_then(|reduction| reduction.generic_reduction.as_ref())
                    .is_some_and(|reduction| reduction == &exile_top.count),
            )
        {
            parts.push(compact);
            idx += 2;
            continue;
        }
        if idx + 2 < filtered.len()
            && let Some(look_at_top) =
                filtered[idx].downcast_ref::<crate::effects::LookAtTopCardsEffect>()
            && let Some(exile) = filtered[idx + 1].downcast_ref::<crate::effects::ExileEffect>()
            && let Some(grant) =
                filtered[idx + 2].downcast_ref::<crate::effects::GrantPlayTaggedEffect>().filter(|permission| permission.alternative_cost.is_none())
            && let Some(compact) = describe_look_at_top_exile_face_down_then_play_while_exiled(
                look_at_top,
                exile,
                grant,
            )
        {
            parts.push(compact);
            idx += 3;
            continue;
        }
        if idx + 5 < filtered.len()
            && let Some(look_at_top) =
                filtered[idx].downcast_ref::<crate::effects::LookAtTopCardsEffect>()
            && let Some(choose) =
                filtered[idx + 1].downcast_ref::<crate::effects::ChooseObjectsEffect>()
            && let Some(exile) = unwrap_basic_tag_wrappers(filtered[idx + 2])
                .downcast_ref::<crate::effects::ExileEffect>()
            && let Some(rest) = filtered[idx + 3]
                .downcast_ref::<crate::effects::PutTaggedRemainderOnLibraryBottomEffect>(
            )
            && let Some(play_grant) =
                filtered[idx + 4].downcast_ref::<crate::effects::GrantPlayTaggedEffect>().filter(|permission| permission.alternative_cost.is_none())
            && let Some(any_mana_grant) =
                filtered[idx + 5].downcast_ref::<crate::effects::GrantPlayTaggedEffect>().filter(|permission| permission.alternative_cost.is_none())
            && let Some(compact) =
                describe_look_at_top_choose_exile_rest_bottom_play_grants_and_any_mana_while_exiled(
                    look_at_top,
                    choose,
                    exile,
                    rest,
                    play_grant,
                    any_mana_grant,
                )
        {
            parts.push(compact);
            idx += 6;
            continue;
        }
        if idx + 4 < filtered.len()
            && let Some(look_at_top) =
                filtered[idx].downcast_ref::<crate::effects::LookAtTopCardsEffect>()
            && let Some(choose) =
                filtered[idx + 1].downcast_ref::<crate::effects::ChooseObjectsEffect>()
            && let Some(exile) = unwrap_basic_tag_wrappers(filtered[idx + 2])
                .downcast_ref::<crate::effects::ExileEffect>()
            && let Some(rest) = filtered[idx + 3]
                .downcast_ref::<crate::effects::PutTaggedRemainderOnLibraryBottomEffect>(
            )
            && let Some(grant) =
                filtered[idx + 4].downcast_ref::<crate::effects::GrantPlayTaggedEffect>().filter(|permission| permission.alternative_cost.is_none())
            && let Some(compact) =
                describe_look_at_top_choose_exile_face_down_rest_bottom_then_play_while_exiled(
                    look_at_top,
                    choose,
                    exile,
                    rest,
                    None,
                    grant,
                )
        {
            parts.push(compact);
            idx += 5;
            continue;
        }
        if idx + 5 < filtered.len()
            && let Some(look_at_top) =
                filtered[idx].downcast_ref::<crate::effects::LookAtTopCardsEffect>()
            && let Some(choose) =
                filtered[idx + 1].downcast_ref::<crate::effects::ChooseObjectsEffect>()
            && let Some(exile) = unwrap_basic_tag_wrappers(filtered[idx + 2])
                .downcast_ref::<crate::effects::ExileEffect>()
            && let Some(rest) = filtered[idx + 3]
                .downcast_ref::<crate::effects::PutTaggedRemainderOnLibraryBottomEffect>(
            )
            && let Some(may_play) = filtered[idx + 4].downcast_ref::<crate::effects::MayEffect>()
            && let Some(any_mana_grant) =
                filtered[idx + 5].downcast_ref::<crate::effects::GrantPlayTaggedEffect>().filter(|permission| permission.alternative_cost.is_none())
            && let Some(compact) =
                describe_look_at_top_choose_exile_rest_bottom_play_and_any_mana_while_exiled(
                    look_at_top,
                    choose,
                    exile,
                    rest,
                    may_play,
                    any_mana_grant,
                )
        {
            parts.push(compact);
            idx += 6;
            continue;
        }
        if idx + 7 < filtered.len()
            && let Some(look_at_top) =
                filtered[idx].downcast_ref::<crate::effects::LookAtTopCardsEffect>()
            && let Some(hand_choose) =
                filtered[idx + 1].downcast_ref::<crate::effects::ChooseObjectsEffect>()
            && let Some(bottom_choose) =
                filtered[idx + 2].downcast_ref::<crate::effects::ChooseObjectsEffect>()
            && let Some(exile_choose) =
                filtered[idx + 3].downcast_ref::<crate::effects::ChooseObjectsEffect>()
            && let Some(hand_move) = unwrap_tag_wrappers(filtered[idx + 4])
                .downcast_ref::<crate::effects::MoveToZoneEffect>().filter(crate::effect_text_shared::is_plain_move)
            && let Some(bottom_move) = unwrap_tag_wrappers(filtered[idx + 5])
                .downcast_ref::<crate::effects::MoveToZoneEffect>().filter(crate::effect_text_shared::is_plain_move)
            && let Some(exile_move) = unwrap_tag_wrappers(filtered[idx + 6])
                .downcast_ref::<crate::effects::MoveToZoneEffect>().filter(crate::effect_text_shared::is_plain_move)
            && let Some(grant) =
                filtered[idx + 7].downcast_ref::<crate::effects::GrantPlayTaggedEffect>().filter(|permission| permission.alternative_cost.is_none())
            && let Some(compact) = describe_look_at_top_split_hand_bottom_exile_then_play_exiled(
                look_at_top,
                hand_choose,
                bottom_choose,
                exile_choose,
                hand_move,
                bottom_move,
                exile_move,
                grant,
            )
        {
            parts.push(compact);
            idx += 8;
            continue;
        }
        if idx + 4 < filtered.len()
            && let Some(look_at_top) =
                filtered[idx].downcast_ref::<crate::effects::LookAtTopCardsEffect>()
            && let Some(reveal_tagged) =
                filtered[idx + 1].downcast_ref::<crate::effects::RevealTaggedEffect>()
            && let Some(tag_matching) =
                filtered[idx + 2].downcast_ref::<crate::effects::TagMatchingObjectsEffect>()
            && let Some((_, move_matching)) = for_each_tagged_for_compaction(filtered[idx + 3])
            && let Some(remainder) = filtered[idx + 4]
                .downcast_ref::<crate::effects::PutTaggedRemainderOnLibraryBottomEffect>(
            )
            && let Some(compact) =
                describe_look_at_top_then_reveal_put_matching_into_hand_rest_bottom(
                    look_at_top,
                    reveal_tagged,
                    tag_matching,
                    move_matching,
                    remainder,
                )
        {
            parts.push(compact);
            idx += 5;
            continue;
        }
        if idx + 4 < filtered.len()
            && let Some(look_at_top) =
                filtered[idx].downcast_ref::<crate::effects::LookAtTopCardsEffect>()
            && let Some(reveal_tagged) =
                filtered[idx + 1].downcast_ref::<crate::effects::RevealTaggedEffect>()
            && let Some(tag_matching) =
                filtered[idx + 2].downcast_ref::<crate::effects::TagMatchingObjectsEffect>()
            && let Some(remainder) = filtered[idx + 4]
                .downcast_ref::<crate::effects::PutTaggedRemainderOnLibraryBottomEffect>(
            )
            && let Some(compact) =
                describe_look_at_top_then_reveal_put_all_matching_onto_battlefield_rest_bottom(
                    look_at_top,
                    reveal_tagged,
                    tag_matching,
                    filtered[idx + 3],
                    remainder,
                )
        {
            parts.push(compact);
            idx += 5;
            continue;
        }
        if idx + 3 < filtered.len()
            && let Some(choose_name) =
                filtered[idx].downcast_ref::<crate::effects::ChooseCardNameEffect>()
            && let Some(look_at_top) =
                filtered[idx + 1].downcast_ref::<crate::effects::LookAtTopCardsEffect>()
            && let Some(reveal_tagged) =
                filtered[idx + 2].downcast_ref::<crate::effects::RevealTaggedEffect>()
            && let Some((_, distribute)) = for_each_tagged_for_compaction(filtered[idx + 3])
            && let Some(compact) = describe_choose_name_then_reveal_matching_hand_rest_graveyard(
                choose_name,
                look_at_top,
                reveal_tagged,
                distribute,
            )
        {
            parts.push(compact);
            idx += 4;
            continue;
        }
        if idx + 2 < filtered.len()
            && let Some(look_at_top) =
                filtered[idx].downcast_ref::<crate::effects::LookAtTopCardsEffect>()
            && let Some(reveal_tagged) =
                filtered[idx + 1].downcast_ref::<crate::effects::RevealTaggedEffect>()
            && let Some((_, distribute)) = for_each_tagged_for_compaction(filtered[idx + 2])
            && let Some(compact) =
                describe_look_at_top_then_reveal_put_matching_onto_battlefield_rest_graveyard(
                    look_at_top,
                    reveal_tagged,
                    distribute,
                )
        {
            parts.push(compact);
            idx += 3;
            continue;
        }
        if idx + 2 < filtered.len()
            && let Some(look_at_top) =
                filtered[idx].downcast_ref::<crate::effects::LookAtTopCardsEffect>()
            && let Some(reveal_tagged) =
                filtered[idx + 1].downcast_ref::<crate::effects::RevealTaggedEffect>()
            && let Some((_, distribute)) = for_each_tagged_for_compaction(filtered[idx + 2])
            && let Some(compact) =
                describe_look_at_top_then_reveal_put_matching_into_hand_rest_graveyard(
                    look_at_top,
                    reveal_tagged,
                    distribute,
                )
        {
            parts.push(compact);
            idx += 3;
            continue;
        }
        if idx + 4 < filtered.len()
            && let Some(look_at_top) =
                filtered[idx].downcast_ref::<crate::effects::LookAtTopCardsEffect>()
            && let Some(reveal_tagged) =
                filtered[idx + 1].downcast_ref::<crate::effects::RevealTaggedEffect>()
            && let Some(choose) =
                filtered[idx + 2].downcast_ref::<crate::effects::ChooseObjectsEffect>()
            && let Some(remainder) = filtered[idx + 4]
                .downcast_ref::<crate::effects::PutTaggedRemainderOnLibraryBottomEffect>(
            )
            && let Some(compact) = describe_look_at_top_choose_battlefield_rest_bottom(
                look_at_top,
                Some(reveal_tagged),
                choose,
                filtered[idx + 3],
                remainder,
            )
        {
            parts.push(compact);
            idx += 5;
            continue;
        }
        if idx + 3 < filtered.len()
            && let Some(look_at_top) =
                filtered[idx].downcast_ref::<crate::effects::LookAtTopCardsEffect>()
            && let Some(choose) =
                filtered[idx + 1].downcast_ref::<crate::effects::ChooseObjectsEffect>()
            && let Some(remainder) = filtered[idx + 3]
                .downcast_ref::<crate::effects::PutTaggedRemainderOnLibraryBottomEffect>(
            )
            && let Some(compact) = describe_look_at_top_choose_battlefield_rest_bottom(
                look_at_top,
                None,
                choose,
                filtered[idx + 2],
                remainder,
            )
        {
            parts.push(compact);
            idx += 4;
            continue;
        }
        if idx + 4 < filtered.len()
            && let Some(compact) = describe_choose_name_exile_top_consult_hand_rest_exile(&[
                filtered[idx],
                filtered[idx + 1],
                filtered[idx + 2],
                filtered[idx + 3],
                filtered[idx + 4],
            ])
        {
            parts.push(compact);
            idx += 5;
            continue;
        }
        if idx + 5 < filtered.len()
            && let Some(look_at_top) =
                filtered[idx].downcast_ref::<crate::effects::LookAtTopCardsEffect>()
            && let Some(reveal_top) =
                filtered[idx + 1].downcast_ref::<crate::effects::RevealTaggedEffect>()
            && let Some(choose) =
                filtered[idx + 2].downcast_ref::<crate::effects::ChooseObjectsEffect>()
            && let Some(reveal) =
                filtered[idx + 3].downcast_ref::<crate::effects::ForEachTaggedEffect>()
            && let Some((_, move_to_hand)) = for_each_tagged_for_compaction(filtered[idx + 4])
            && let Some(rest) =
                filtered[idx + 5].downcast_ref::<crate::effects::ForEachTaggedEffect>()
            && let Some(compact) = describe_look_at_top_then_put_into_hand_rest_graveyard(
                look_at_top,
                Some(reveal_top),
                choose,
                Some(reveal),
                move_to_hand,
                rest,
            )
        {
            parts.push(compact);
            idx += 6;
            continue;
        }
        if idx + 4 < filtered.len()
            && let Some(look_at_top) =
                filtered[idx].downcast_ref::<crate::effects::LookAtTopCardsEffect>()
            && let Some(reveal_top) =
                filtered[idx + 1].downcast_ref::<crate::effects::RevealTaggedEffect>()
            && let Some(choose) =
                filtered[idx + 2].downcast_ref::<crate::effects::ChooseObjectsEffect>()
            && let Some((_, move_to_hand)) = for_each_tagged_for_compaction(filtered[idx + 3])
            && let Some(rest) =
                filtered[idx + 4].downcast_ref::<crate::effects::ForEachTaggedEffect>()
            && let Some(compact) = describe_look_at_top_then_put_into_hand_rest_graveyard(
                look_at_top,
                Some(reveal_top),
                choose,
                None,
                move_to_hand,
                rest,
            )
        {
            parts.push(compact);
            idx += 5;
            continue;
        }
        if idx + 6 < filtered.len()
            && let Some(look_at_top) =
                filtered[idx].downcast_ref::<crate::effects::LookAtTopCardsEffect>()
            && let Some(reveal_top) =
                filtered[idx + 1].downcast_ref::<crate::effects::RevealTaggedEffect>()
            && let Some(land_choose) =
                filtered[idx + 2].downcast_ref::<crate::effects::ChooseObjectsEffect>()
            && let Some(hand_choose) =
                filtered[idx + 4].downcast_ref::<crate::effects::ChooseObjectsEffect>()
            && let Some(remainder) = filtered[idx + 6]
                .downcast_ref::<crate::effects::PutTaggedRemainderOnLibraryBottomEffect>(
            )
            && let Some(compact) =
                describe_look_at_top_then_put_onto_battlefield_and_into_hand_rest_bottom(
                    look_at_top,
                    Some(reveal_top),
                    land_choose,
                    filtered[idx + 3],
                    hand_choose,
                    filtered[idx + 5],
                    remainder,
                )
        {
            parts.push(compact);
            idx += 7;
            continue;
        }
        if idx + 5 < filtered.len()
            && let Some(look_at_top) =
                filtered[idx].downcast_ref::<crate::effects::LookAtTopCardsEffect>()
            && let Some(land_choose) =
                filtered[idx + 1].downcast_ref::<crate::effects::ChooseObjectsEffect>()
            && let Some(hand_choose) =
                filtered[idx + 3].downcast_ref::<crate::effects::ChooseObjectsEffect>()
            && let Some(remainder) = filtered[idx + 5]
                .downcast_ref::<crate::effects::PutTaggedRemainderOnLibraryBottomEffect>(
            )
            && let Some(compact) =
                describe_look_at_top_then_put_onto_battlefield_and_into_hand_rest_bottom(
                    look_at_top,
                    None,
                    land_choose,
                    filtered[idx + 2],
                    hand_choose,
                    filtered[idx + 4],
                    remainder,
                )
        {
            parts.push(compact);
            idx += 6;
            continue;
        }
        if idx + 4 < filtered.len()
            && let Some(look_at_top) =
                filtered[idx].downcast_ref::<crate::effects::LookAtTopCardsEffect>()
            && let Some(battlefield_choose) =
                filtered[idx + 1].downcast_ref::<crate::effects::ChooseObjectsEffect>()
            && let Some((battlefield_move_id, battlefield_move)) =
                for_each_tagged_for_compaction(filtered[idx + 2])
            && let Some(if_not_moved) = filtered[idx + 3].downcast_ref::<crate::effects::IfEffect>()
            && let Some(compact) =
                describe_look_at_top_then_may_put_battlefield_else_hand_rest_bottom(
                    look_at_top,
                    battlefield_choose,
                    battlefield_move_id,
                    battlefield_move,
                    if_not_moved,
                    filtered[idx + 4],
                )
        {
            parts.push(compact);
            idx += 5;
            continue;
        }
        if idx + 2 < filtered.len()
            && let Some(look_at_top) =
                filtered[idx].downcast_ref::<crate::effects::LookAtTopCardsEffect>()
            && let Some(choose) =
                filtered[idx + 1].downcast_ref::<crate::effects::ChooseObjectsEffect>()
            && let Some(move_to_zone) =
                filtered[idx + 2].downcast_ref::<crate::effects::MoveToZoneEffect>().filter(crate::effect_text_shared::is_plain_move)
            && let Some(compact) =
                describe_look_at_top_then_choose_move_to_exile(look_at_top, choose, move_to_zone)
        {
            parts.push(compact);
            idx += 3;
            continue;
        }
        if idx + 2 < filtered.len()
            && let Some(look_at_top) =
                filtered[idx].downcast_ref::<crate::effects::LookAtTopCardsEffect>()
            && let Some(choose) =
                filtered[idx + 1].downcast_ref::<crate::effects::ChooseObjectsEffect>()
            && let Some(exile) = filtered[idx + 2].downcast_ref::<crate::effects::ExileEffect>()
            && let Some(compact) =
                describe_look_at_top_then_choose_exile(look_at_top, choose, exile)
        {
            parts.push(compact);
            idx += 3;
            continue;
        }
        if idx + 3 < filtered.len()
            && let Some(look_at_top) =
                filtered[idx].downcast_ref::<crate::effects::LookAtTopCardsEffect>()
            && let Some(choose) =
                filtered[idx + 1].downcast_ref::<crate::effects::ChooseObjectsEffect>()
            && let Some(move_to_hand) = unwrap_tag_wrappers(filtered[idx + 2])
                .downcast_ref::<crate::effects::MoveToZoneEffect>().filter(crate::effect_text_shared::is_plain_move)
            && let Some(rest) = filtered[idx + 3]
                .downcast_ref::<crate::effects::PutTaggedRemainderOnLibraryBottomEffect>(
            )
            && let Some(compact) = describe_look_at_top_then_put_one_hand_other_bottom(
                look_at_top,
                choose,
                move_to_hand,
                rest,
            )
        {
            parts.push(compact);
            idx += 4;
            continue;
        }
        if idx + 3 < filtered.len()
            && let Some(look_at_top) =
                filtered[idx].downcast_ref::<crate::effects::LookAtTopCardsEffect>()
            && let Some(choose) =
                filtered[idx + 1].downcast_ref::<crate::effects::ChooseObjectsEffect>()
            && let Some((_, move_to_hand)) = for_each_tagged_for_compaction(filtered[idx + 2])
            && let Some(rest) =
                filtered[idx + 3].downcast_ref::<crate::effects::ForEachTaggedEffect>()
            && let Some(compact) =
                describe_look_at_top_then_put_chosen_hand_rest_bottom_from_for_each(
                    look_at_top,
                    choose,
                    move_to_hand,
                    rest,
                )
        {
            parts.push(compact);
            idx += 4;
            continue;
        }
        if idx + 4 < filtered.len()
            && let Some(look_at_top) =
                filtered[idx].downcast_ref::<crate::effects::LookAtTopCardsEffect>()
            && let Some(choose) =
                filtered[idx + 1].downcast_ref::<crate::effects::ChooseObjectsEffect>()
            && let Some(reveal) =
                filtered[idx + 2].downcast_ref::<crate::effects::RevealTaggedEffect>()
            && reveal.tag == choose.tag
            && let Some((_, move_to_hand)) = for_each_tagged_for_compaction(filtered[idx + 3])
            && let Some(rest) = filtered[idx + 4]
                .downcast_ref::<crate::effects::PutTaggedRemainderOnLibraryBottomEffect>(
            )
            && let Some(compact) = describe_look_at_top_then_reveal_put_into_hand_rest_bottom(
                look_at_top,
                choose,
                None,
                move_to_hand,
                rest,
            )
        {
            parts.push(compact);
            idx += 5;
            continue;
        }
        if idx + 4 < filtered.len()
            && let Some(look_at_top) =
                filtered[idx].downcast_ref::<crate::effects::LookAtTopCardsEffect>()
            && let Some(choose) =
                filtered[idx + 1].downcast_ref::<crate::effects::ChooseObjectsEffect>()
            && let Some(reveal) =
                filtered[idx + 2].downcast_ref::<crate::effects::ForEachTaggedEffect>()
            && let Some((_, move_to_hand)) = for_each_tagged_for_compaction(filtered[idx + 3])
            && let Some(rest) =
                filtered[idx + 4].downcast_ref::<crate::effects::ForEachTaggedEffect>()
            && let Some(compact) = describe_look_at_top_then_put_into_hand_rest_graveyard(
                look_at_top,
                None,
                choose,
                Some(reveal),
                move_to_hand,
                rest,
            )
        {
            parts.push(compact);
            idx += 5;
            continue;
        }
        if idx + 4 < filtered.len()
            && let Some(look_at_top) =
                filtered[idx].downcast_ref::<crate::effects::LookAtTopCardsEffect>()
            && let Some(choose) =
                filtered[idx + 1].downcast_ref::<crate::effects::ChooseObjectsEffect>()
            && let Some(reveal) =
                filtered[idx + 2].downcast_ref::<crate::effects::RevealTaggedEffect>()
            && let Some(conditional) =
                filtered[idx + 3].downcast_ref::<crate::effects::ConditionalEffect>()
            && let Some(shuffle) =
                filtered[idx + 4].downcast_ref::<crate::effects::ShuffleLibraryEffect>()
            && let Some(compact) =
                describe_look_at_top_reveal_matching_bargain_battlefield_else_hand(
                    look_at_top,
                    choose,
                    reveal,
                    conditional,
                    shuffle,
                )
        {
            parts.push(compact);
            idx += 5;
            continue;
        }
        if idx + 4 < filtered.len()
            && let Some(look_at_top) =
                filtered[idx].downcast_ref::<crate::effects::LookAtTopCardsEffect>()
            && let Some(choose) =
                filtered[idx + 1].downcast_ref::<crate::effects::ChooseObjectsEffect>()
            && let Some(reveal) =
                filtered[idx + 2].downcast_ref::<crate::effects::RevealTaggedEffect>()
            && let Some((_, move_chosen)) = for_each_tagged_for_compaction(filtered[idx + 3])
            && let Some(rest) = filtered[idx + 4]
                .downcast_ref::<crate::effects::PutTaggedRemainderOnLibraryBottomEffect>(
            )
            && let Some(compact) = describe_look_at_top_then_reveal_any_matching_to_hand_rest_bottom(
                look_at_top,
                choose,
                reveal,
                move_chosen,
                rest,
            )
        {
            parts.push(compact);
            idx += 5;
            continue;
        }
        if idx + 5 < filtered.len()
            && let Some(look_at_top) =
                filtered[idx].downcast_ref::<crate::effects::LookAtTopCardsEffect>()
            && let Some(first_choose) =
                filtered[idx + 1].downcast_ref::<crate::effects::ChooseObjectsEffect>()
            && let Some(second_choose) =
                filtered[idx + 2].downcast_ref::<crate::effects::ChooseObjectsEffect>()
            && let Some(reveal) =
                filtered[idx + 3].downcast_ref::<crate::effects::RevealTaggedEffect>()
            && let Some((_, move_chosen)) = for_each_tagged_for_compaction(filtered[idx + 4])
            && let Some(rest) = filtered[idx + 5]
                .downcast_ref::<crate::effects::PutTaggedRemainderOnLibraryBottomEffect>(
            )
            && let Some(compact) =
                describe_look_at_top_then_reveal_split_matching_to_hand_rest_bottom(
                    look_at_top,
                    &[first_choose, second_choose],
                    reveal,
                    move_chosen,
                    rest,
                )
        {
            parts.push(compact);
            idx += 6;
            continue;
        }
        if idx + 3 < filtered.len()
            && let Some(look_at_top) =
                filtered[idx].downcast_ref::<crate::effects::LookAtTopCardsEffect>()
            && let Some(choose) =
                filtered[idx + 1].downcast_ref::<crate::effects::ChooseObjectsEffect>()
            && let Some((_, move_chosen)) = for_each_tagged_for_compaction(filtered[idx + 2])
            && let Some((_, rest)) = for_each_tagged_for_compaction(filtered[idx + 3])
            && let Some(compact) = describe_look_at_top_then_put_matching_to_zone_rest_hand(
                look_at_top,
                None,
                choose,
                move_chosen,
                rest,
            )
        {
            parts.push(compact);
            idx += 4;
            continue;
        }
        if idx + 4 < filtered.len()
            && let Some(look_at_top) =
                filtered[idx].downcast_ref::<crate::effects::LookAtTopCardsEffect>()
            && let Some(reveal_tagged) =
                filtered[idx + 1].downcast_ref::<crate::effects::RevealTaggedEffect>()
            && let Some(choose) =
                filtered[idx + 2].downcast_ref::<crate::effects::ChooseObjectsEffect>()
            && let Some((_, move_chosen)) = for_each_tagged_for_compaction(filtered[idx + 3])
            && let Some((_, rest)) = for_each_tagged_for_compaction(filtered[idx + 4])
            && let Some(compact) = describe_look_at_top_then_put_matching_to_zone_rest_hand(
                look_at_top,
                Some(reveal_tagged),
                choose,
                move_chosen,
                rest,
            )
        {
            parts.push(compact);
            idx += 5;
            continue;
        }
        if idx + 3 < filtered.len()
            && let Some(look_at_top) =
                filtered[idx].downcast_ref::<crate::effects::LookAtTopCardsEffect>()
            && let Some(choose) =
                filtered[idx + 1].downcast_ref::<crate::effects::ChooseObjectsEffect>()
            && let Some((_, move_to_hand)) = for_each_tagged_for_compaction(filtered[idx + 2])
            && let Some(rest) =
                filtered[idx + 3].downcast_ref::<crate::effects::ForEachTaggedEffect>()
            && let Some(compact) = describe_look_at_top_then_put_into_hand_rest_graveyard(
                look_at_top,
                None,
                choose,
                None,
                move_to_hand,
                rest,
            )
        {
            parts.push(compact);
            idx += 4;
            continue;
        }
        if idx + 4 < filtered.len()
            && let Some(look_at_top) =
                filtered[idx].downcast_ref::<crate::effects::LookAtTopCardsEffect>()
            && let Some(reveal_top) =
                filtered[idx + 1].downcast_ref::<crate::effects::RevealTaggedEffect>()
            && let Some(choose) =
                filtered[idx + 2].downcast_ref::<crate::effects::ChooseObjectsEffect>()
            && let Some((_, move_chosen)) = for_each_tagged_for_compaction(filtered[idx + 3])
            && let Some(rest) = filtered[idx + 4]
                .downcast_ref::<crate::effects::PutTaggedRemainderOnLibraryBottomEffect>(
            )
            && let Some(compact) = describe_look_at_top_then_put_any_matching_to_zone_rest_bottom(
                look_at_top,
                Some(reveal_top),
                choose,
                move_chosen,
                rest,
            )
        {
            parts.push(compact);
            idx += 5;
            continue;
        }
        if idx + 3 < filtered.len()
            && let Some(look_at_top) =
                filtered[idx].downcast_ref::<crate::effects::LookAtTopCardsEffect>()
            && let Some(choose) =
                filtered[idx + 1].downcast_ref::<crate::effects::ChooseObjectsEffect>()
            && let Some((_, move_chosen)) = for_each_tagged_for_compaction(filtered[idx + 2])
            && let Some(rest) = filtered[idx + 3]
                .downcast_ref::<crate::effects::PutTaggedRemainderOnLibraryBottomEffect>(
            )
            && let Some(compact) = describe_look_at_top_then_put_any_matching_to_zone_rest_bottom(
                look_at_top,
                None,
                choose,
                move_chosen,
                rest,
            )
        {
            parts.push(compact);
            idx += 4;
            continue;
        }
        if idx + 3 < filtered.len()
            && let Some(look_at_top) =
                filtered[idx].downcast_ref::<crate::effects::LookAtTopCardsEffect>()
            && let Some(choose) =
                filtered[idx + 1].downcast_ref::<crate::effects::ChooseObjectsEffect>()
            && let Some(cast) = filtered[idx + 2].downcast_ref::<crate::effects::CastTaggedEffect>().filter(|permission| permission.alternative_cost.is_none())
            && let Some(rest) = filtered[idx + 3]
                .downcast_ref::<crate::effects::PutTaggedRemainderOnLibraryBottomEffect>(
            )
            && let Some(compact) =
                describe_look_at_top_then_cast_matching_rest_bottom(look_at_top, choose, cast, rest)
        {
            parts.push(compact);
            idx += 4;
            continue;
        }
        if idx + 5 < filtered.len()
            && let Some(look_at_top) =
                filtered[idx].downcast_ref::<crate::effects::LookAtTopCardsEffect>()
            && let Some(choose) =
                filtered[idx + 1].downcast_ref::<crate::effects::ChooseObjectsEffect>()
            && let Some(reveal) =
                filtered[idx + 2].downcast_ref::<crate::effects::ForEachTaggedEffect>()
            && let Some((Some(move_to_hand_with_id), move_to_hand)) =
                for_each_tagged_for_compaction(filtered[idx + 3])
            && let Some(rest) = filtered[idx + 4]
                .downcast_ref::<crate::effects::PutTaggedRemainderOnLibraryBottomEffect>(
            )
            && let Some(if_effect) = filtered[idx + 5].downcast_ref::<crate::effects::IfEffect>()
            && let Some(compact) =
                describe_look_at_top_then_reveal_put_into_hand_rest_bottom_then_if_not_into_hand(
                    look_at_top,
                    choose,
                    reveal,
                    move_to_hand_with_id,
                    move_to_hand,
                    rest,
                    if_effect,
                )
        {
            parts.push(compact);
            idx += 6;
            continue;
        }
        if idx + 4 < filtered.len()
            && let Some(look_at_top) =
                filtered[idx].downcast_ref::<crate::effects::LookAtTopCardsEffect>()
            && let Some(choose) =
                filtered[idx + 1].downcast_ref::<crate::effects::ChooseObjectsEffect>()
            && let Some(reveal) =
                filtered[idx + 2].downcast_ref::<crate::effects::ForEachTaggedEffect>()
            && let Some((_, move_to_top)) = for_each_tagged_for_compaction(filtered[idx + 3])
            && let Some(rest) = filtered[idx + 4]
                .downcast_ref::<crate::effects::PutTaggedRemainderOnLibraryBottomEffect>(
            )
            && let Some(compact) = describe_look_at_top_then_reveal_put_on_top_rest_bottom(
                look_at_top,
                choose,
                reveal,
                move_to_top,
                rest,
            )
        {
            parts.push(compact);
            idx += 5;
            continue;
        }
        if idx + 4 < filtered.len()
            && let Some(look_at_top) =
                filtered[idx].downcast_ref::<crate::effects::LookAtTopCardsEffect>()
            && let Some(choose) =
                filtered[idx + 1].downcast_ref::<crate::effects::ChooseObjectsEffect>()
            && let Some(reveal) =
                filtered[idx + 2].downcast_ref::<crate::effects::ForEachTaggedEffect>()
            && let Some((_, move_to_hand)) = for_each_tagged_for_compaction(filtered[idx + 3])
            && let Some(rest) = filtered[idx + 4]
                .downcast_ref::<crate::effects::PutTaggedRemainderOnLibraryBottomEffect>(
            )
            && let Some(compact) = describe_look_at_top_then_reveal_put_into_hand_rest_bottom(
                look_at_top,
                choose,
                Some(reveal),
                move_to_hand,
                rest,
            )
        {
            parts.push(compact);
            idx += 5;
            continue;
        }
        // "Target player reveals three cards from their hand and you choose
        // one of them. That player discards that card." — the revealer picks
        // the revealed pool, you pick from it, they discard your pick.
        if idx + 2 < filtered.len()
            && let Some(first_choose) = unwrap_basic_tag_wrappers(filtered[idx])
                .downcast_ref::<crate::effects::ChooseObjectsEffect>()
            && let Some(second_choose) = unwrap_basic_tag_wrappers(filtered[idx + 1])
                .downcast_ref::<crate::effects::ChooseObjectsEffect>()
            && let Some(discard) = unwrap_basic_tag_wrappers(filtered[idx + 2])
                .downcast_ref::<crate::effects::DiscardEffect>()
            && matches!(&first_choose.chooser, PlayerFilter::Target(_))
            && choose_primary_zone(first_choose) == Some(Zone::Hand)
            && first_choose.filter.owner.as_ref() == Some(&first_choose.chooser)
            && second_choose.chooser == PlayerFilter::You
            && choose_exact_count(second_choose) == Some(1)
            && (choose_references_tag(second_choose, &first_choose.tag)
                || (choose_primary_zone(second_choose) == Some(Zone::Hand)
                    && second_choose.filter.owner.as_ref() == Some(&first_choose.chooser)))
            && discard.player == first_choose.chooser
            && !discard.random
            && !discard.any_number
            && discard
                .card_filter
                .as_ref()
                .is_some_and(|filter| object_filter_has_tag(filter, &second_choose.tag))
        {
            let revealer = describe_player_filter(&first_choose.chooser);
            let reveal_count = choose_exact_count(first_choose)
                .map(|count| number_word(count as i32).unwrap_or_else(|| count.to_string()))
                .unwrap_or_else(|| describe_choice_count(&first_choose.count));
            parts.push(format!(
                "{} reveals {reveal_count} cards from their hand and you choose one of them. That player discards that card",
                capitalize_first(&revealer)
            ));
            idx += 3;
            continue;
        }
        // "You and that player each gain that much life" — adjacent same-
        // amount life gains for you plus a back-referenced player compact to
        // the oracle's joint-subject sentence.
        if idx + 1 < filtered.len()
            && let Some(first_gain) = unwrap_basic_tag_wrappers(filtered[idx])
                .downcast_ref::<crate::effects::GainLifeEffect>()
            && let Some(second_gain) = unwrap_basic_tag_wrappers(filtered[idx + 1])
                .downcast_ref::<crate::effects::GainLifeEffect>()
            && first_gain.amount == second_gain.amount
            && matches!(&first_gain.player, ChooseSpec::Player(PlayerFilter::You))
            && let ChooseSpec::Player(second_player) = &second_gain.player
            && *second_player != PlayerFilter::You
        {
            let other = match second_player {
                PlayerFilter::DamagedPlayer | PlayerFilter::TaggedPlayer(_) => {
                    "that player".to_string()
                }
                other => describe_player_filter(other),
            };
            parts.push(format!(
                "You and {other} each gain {}",
                describe_life_amount_phrase(&first_gain.amount)
            ));
            idx += 2;
            continue;
        }
        if idx + 3 < filtered.len()
            && let Some(compact) =
                describe_choose_sacrifice_then_return_from_graveyard(&filtered[idx..idx + 4])
        {
            parts.push(compact);
            idx += 4;
            continue;
        }
        if idx + 2 < filtered.len()
            && let Some(compact) =
                describe_choose_sacrifice_then_reflexive_trigger_refs(&filtered[idx..idx + 3])
        {
            parts.push(compact);
            idx += 3;
            continue;
        }
        // "sacrifices a creature and a planeswalker of their choice" (To the
        // Slaughter): two paired choose-then-sacrifice steps by one player are
        // read before a single pair absorbs the second choice as a follow-up.
        if idx + 3 < filtered.len()
            && let Some((compact, consumed)) =
                describe_two_choose_sacrifices_same_player(&filtered[idx..])
        {
            parts.push(compact);
            idx += consumed;
            continue;
        }
        if idx + 3 < filtered.len()
            && let Some((compact, consumed)) =
                describe_choose_sacrifice_then_same_player_actions(&filtered[idx..])
        {
            parts.push(compact);
            idx += consumed;
            continue;
        }
        if idx + 2 < filtered.len()
            && let Some(choose) =
                filtered[idx].downcast_ref::<crate::effects::ChooseObjectsEffect>()
            && let Some(with_id) = filtered[idx + 1].downcast_ref::<crate::effects::WithIdEffect>()
            && let Some(conditional) =
                filtered[idx + 2].downcast_ref::<crate::effects::IfEffect>()
            && let Some(compact) =
                describe_choose_sacrifice_result_sequence(choose, with_id, conditional)
        {
            parts.push(compact);
            idx += 3;
            continue;
        }
        if idx + 1 < filtered.len()
            && let Some(choose) =
                filtered[idx].downcast_ref::<crate::effects::ChooseObjectsEffect>()
            && let Some(with_id) = filtered[idx + 1].downcast_ref::<crate::effects::WithIdEffect>()
            && let Some(sacrifice) = sacrifice_view(&with_id.effect)
            && let Some(compact) = describe_choose_then_sacrifice(choose, sacrifice)
        {
            parts.push(compact);
            idx += 2;
            continue;
        }
        if idx + 1 < filtered.len()
            && let Some(choose) =
                filtered[idx].downcast_ref::<crate::effects::ChooseObjectsEffect>()
            && let Some(sacrifice) = sacrifice_view(filtered[idx + 1])
            && let Some(compact) = describe_choose_then_sacrifice(choose, sacrifice)
        {
            parts.push(compact);
            idx += 2;
            continue;
        }
        if idx + 1 < filtered.len()
            && let Some(choose) =
                filtered[idx].downcast_ref::<crate::effects::ChooseObjectsEffect>()
            && let Some(destroy) = destroy_effect_for_choose_compaction(filtered[idx + 1])
            && let Some(compact) = describe_choose_then_destroy(choose, destroy)
        {
            parts.push(compact);
            idx += 2;
            continue;
        }
        if idx + 1 < filtered.len()
            && let Some(compact) = describe_tap_then_put_counters_same_target(
                filtered[idx],
                filtered[idx + 1],
            )
        {
            parts.push(compact);
            idx += 2;
            continue;
        }
        if idx + 1 < filtered.len()
            && let Some(compact) =
                describe_put_counters_then_untap_them(filtered[idx], filtered[idx + 1])
        {
            parts.push(compact);
            idx += 2;
            continue;
        }
        if idx + 2 < filtered.len()
            && let Some(deal) = filtered[idx].downcast_ref::<crate::effects::DealDamageEffect>()
            && let Some(tagged) = filtered[idx + 1].downcast_ref::<crate::effects::TaggedEffect>()
            && let Some(cant) = filtered[idx + 2].downcast_ref::<crate::effects::CantEffect>()
            && let Some(compact) = describe_damage_then_self_skip_next_untap(deal, tagged, cant)
        {
            parts.push(compact);
            idx += 3;
            continue;
        }
        if idx + 1 < filtered.len()
            && let Some(deal) = filtered[idx].downcast_ref::<crate::effects::DealDamageEffect>()
            && let Some(cant) = filtered[idx + 1].downcast_ref::<crate::effects::CantEffect>()
            && let Some(compact) = describe_damage_then_source_skip_next_untap(deal, cant)
        {
            parts.push(compact);
            idx += 2;
            continue;
        }
        if idx + 1 < filtered.len()
            && let Some(tagged) = filtered[idx].downcast_ref::<crate::effects::TaggedEffect>()
            && let Some(deal) = tagged
                .effect
                .downcast_ref::<crate::effects::DealDamageEffect>()
            && let Some(cant) = filtered[idx + 1].downcast_ref::<crate::effects::CantEffect>()
            && let Some(compact) = describe_damage_then_source_skip_next_untap(deal, cant)
        {
            parts.push(compact);
            idx += 2;
            continue;
        }
        if idx + 1 < filtered.len()
            && let Some(for_each) = filtered[idx].downcast_ref::<crate::effects::ForEachObject>()
            && let Some(compact) = describe_for_each_chosen_put_counters_then_gain_keywords(
                for_each,
                filtered[idx + 1],
            )
        {
            parts.push(compact);
            idx += 2;
            continue;
        }
        if idx + 1 < filtered.len()
            && let Some(additional_phases) =
                filtered[idx].downcast_ref::<crate::effects::AdditionalPhasesEffect>()
            && let Some(cant) = filtered[idx + 1].downcast_ref::<crate::effects::CantEffect>()
            && let Some(compact) =
                describe_additional_combat_then_chosen_attack_or_block_restriction(
                    additional_phases,
                    cant,
                )
        {
            parts.push(compact);
            idx += 2;
            continue;
        }
        if idx + 1 < filtered.len()
            && let Some(compact) = describe_choose_one_per_distinct_power_then_destroy_rest(
                &filtered[idx],
                &filtered[idx + 1],
            )
        {
            parts.push(compact);
            idx += 2;
            continue;
        }
        if idx + 1 < filtered.len()
            && let Some(compact) =
                describe_choose_one_then_put_counter(&filtered[idx], &filtered[idx + 1])
        {
            parts.push(compact);
            idx += 2;
            continue;
        }
        if idx + 1 < filtered.len()
            && let Some(compact) = describe_choose_outside_game_then_put_into_hand(
                &filtered[idx],
                &filtered[idx + 1],
            )
        {
            parts.push(compact);
            idx += 2;
            continue;
        }
        if idx + 1 < filtered.len()
            && let Some(compact) =
                describe_choose_one_then_turn_face_up(&filtered[idx], &filtered[idx + 1])
        {
            parts.push(compact);
            idx += 2;
            continue;
        }
        if idx + 1 < filtered.len()
            && let Some(compact) = targeted_source_damage::describe_where_x_damage_then_gain_x_life(
                &filtered[idx],
                &filtered[idx + 1],
            )
        {
            parts.push(compact);
            idx += 2;
            continue;
        }
        if idx + 1 < filtered.len()
            && let Some(compact) =
                targeted_source_damage::describe_prior_result_branch_then_negated_branch(
                    &filtered[idx],
                    &filtered[idx + 1],
                )
        {
            parts.push(compact);
            idx += 2;
            continue;
        }
        if idx + 1 < filtered.len()
            && let Some(compact) =
                targeted_source_damage::describe_granting_source_controller_sacrifices_and_draws(
                    &filtered[idx],
                    &filtered[idx + 1],
                )
        {
            parts.push(compact);
            idx += 2;
            continue;
        }
        if idx + 1 < filtered.len()
            && let Some(compact) = targeted_source_damage::describe_choose_one_then_manifest_from_hand(
                &filtered[idx],
                &filtered[idx + 1],
            )
        {
            parts.push(compact);
            idx += 2;
            continue;
        }
        if idx + 1 < filtered.len()
            && let Some(compact) =
                describe_choose_then_distribute_counters(&filtered[idx], &filtered[idx + 1])
        {
            parts.push(compact);
            idx += 2;
            continue;
        }
        if idx + 1 < filtered.len()
            && let Some(compact) =
                describe_targeted_source_characteristic_damage(&filtered[idx], &filtered[idx + 1])
        {
            parts.push(compact);
            idx += 2;
            continue;
        }
        if idx + 1 < filtered.len()
            && let Some(tagged) = filtered[idx].downcast_ref::<crate::effects::TaggedEffect>()
            && let Some(cant) = filtered[idx + 1].downcast_ref::<crate::effects::CantEffect>()
            && let Some(compact) = describe_tagged_target_then_cant_restriction(tagged, cant)
        {
            parts.push(compact);
            idx += 2;
            continue;
        }
        if idx + 1 < filtered.len()
            && let Some(choose) =
                filtered[idx].downcast_ref::<crate::effects::ChooseObjectsEffect>()
            && let Some(cant) = filtered[idx + 1].downcast_ref::<crate::effects::CantEffect>()
            && let Some(compact) = describe_choose_then_cant_pile_restriction(choose, cant)
        {
            parts.push(compact);
            idx += 2;
            continue;
        }
        if idx + 2 < filtered.len()
            && let Some(compact) =
                describe_choose_sacrifice_then_draw_for_sacrificed(&filtered[idx..idx + 3])
        {
            parts.push(compact);
            idx += 3;
            continue;
        }
        if idx + 2 < filtered.len()
            && let Some(compact) =
                describe_discard_hand_add_mana_draw_sequence(&filtered[idx..idx + 3])
        {
            parts.push(compact);
            idx += 3;
            continue;
        }
        if idx + 1 < filtered.len()
            && let Some(compact) = describe_discard_then_exile_same_player_graveyard(
                filtered[idx],
                filtered[idx + 1],
            )
        {
            parts.push(compact);
            idx += 2;
            continue;
        }
        if idx + 1 < filtered.len()
            && let Some((compact, consumed)) =
                describe_same_referenced_player_action_sequence(&filtered[idx..])
        {
            parts.push(compact);
            idx += consumed;
            continue;
        }
        if idx + 1 < filtered.len()
            && let Some(compact) =
                describe_action_and_get_energy_pair(filtered[idx], filtered[idx + 1])
        {
            parts.push(compact);
            idx += 2;
            continue;
        }
        if idx + 1 < filtered.len()
            && let Some(compact) =
                describe_same_actor_gain_then_draw(filtered[idx], filtered[idx + 1])
        {
            parts.push(compact);
            idx += 2;
            continue;
        }
        if idx + 1 < filtered.len()
            && let Some(compact) =
                describe_same_actor_draw_then_gain(filtered[idx], filtered[idx + 1])
        {
            parts.push(compact);
            idx += 2;
            continue;
        }
        if idx + 1 < filtered.len()
            && let Some(draw) = filtered[idx].downcast_ref::<crate::effects::DrawCardsEffect>()
            && let Some(discard) = filtered[idx + 1].downcast_ref::<crate::effects::DiscardEffect>()
            && let Some(compact) = describe_draw_then_discard(draw, discard)
        {
            parts.push(compact);
            idx += 2;
            continue;
        }
        if idx + 1 < filtered.len()
            && let Some(first_draw) = draw_cards_view(filtered[idx])
            && let Some(second_draw) = draw_cards_view(filtered[idx + 1])
            && let Some(compact) =
                describe_fixed_draw_then_equal_to_draw(first_draw, second_draw)
        {
            parts.push(compact);
            idx += 2;
            continue;
        }
        if idx + 1 < filtered.len()
            && let Some(first_draw) = draw_cards_view(filtered[idx])
            && let Some(second_draw) = draw_cards_view(filtered[idx + 1])
            && let Some(compact) = describe_shared_draw(first_draw, second_draw)
        {
            parts.push(compact);
            idx += 2;
            continue;
        }
        if idx + 3 < filtered.len()
            && let Some(draw_you) = filtered[idx].downcast_ref::<crate::effects::DrawCardsEffect>()
            && let Some(draw_attacking) =
                filtered[idx + 1].downcast_ref::<crate::effects::DrawCardsEffect>()
            && let Some(lose_you) =
                filtered[idx + 2].downcast_ref::<crate::effects::LoseLifeEffect>()
            && let Some(lose_attacking) =
                filtered[idx + 3].downcast_ref::<crate::effects::LoseLifeEffect>()
            && let Some(compact) = describe_you_and_attacking_player_draw_and_lose(
                draw_you,
                draw_attacking,
                lose_you,
                lose_attacking,
            )
        {
            parts.push(compact);
            idx += 4;
            continue;
        }
        // Draw N cards, then you gain life equal to the number of [filter].
        if idx + 1 < filtered.len()
            && let Some(draw) = filtered[idx].downcast_ref::<crate::effects::DrawCardsEffect>()
            && let Some(gain) = filtered[idx + 1].downcast_ref::<crate::effects::GainLifeEffect>()
            && matches!(draw.player, PlayerFilter::You)
            && matches!(gain.player, ChooseSpec::Player(PlayerFilter::You))
            && let Some(compact) = describe_draw_then_gain_life(draw, gain)
        {
            parts.push(compact);
            idx += 2;
            continue;
        }
        if idx + 2 < filtered.len()
            && let Some(draw) = filtered[idx].downcast_ref::<crate::effects::DrawCardsEffect>()
            && let Some(lose) = filtered[idx + 1].downcast_ref::<crate::effects::LoseLifeEffect>()
            && let Some(energy) =
                filtered[idx + 2].downcast_ref::<crate::effects::EnergyCountersEffect>()
            && let Some(compact) = describe_draw_lose_life_get_energy(draw, lose, energy)
        {
            parts.push(compact);
            idx += 3;
            continue;
        }
        if idx + 2 < filtered.len()
            && let Some(draw) = filtered[idx].downcast_ref::<crate::effects::DrawCardsEffect>()
            && let Some(target_only) =
                filtered[idx + 1].downcast_ref::<crate::effects::TargetOnlyEffect>()
            && let Some(lose) = filtered[idx + 2].downcast_ref::<crate::effects::LoseLifeEffect>()
            && let Some(compact) =
                describe_target_player_draw_then_lose_life(draw, target_only, lose)
        {
            parts.push(compact);
            idx += 3;
            continue;
        }
        if idx + 2 < filtered.len()
            && let Some(target_only) =
                filtered[idx].downcast_ref::<crate::effects::TargetOnlyEffect>()
            && let Some(lose) = filtered[idx + 1].downcast_ref::<crate::effects::LoseLifeEffect>()
            && let Some(gain) = filtered[idx + 2].downcast_ref::<crate::effects::GainLifeEffect>()
            && let Some(compact) =
                describe_target_player_lose_then_you_gain_life(target_only, lose, gain)
        {
            parts.push(compact);
            idx += 3;
            continue;
        }
        if idx + 1 < filtered.len()
            && let Some(draw) = filtered[idx].downcast_ref::<crate::effects::DrawCardsEffect>()
            && let Some(lose) = filtered[idx + 1].downcast_ref::<crate::effects::LoseLifeEffect>()
            && let Some(compact) = describe_draw_then_lose_life(draw, lose)
        {
            parts.push(compact);
            idx += 2;
            continue;
        }
        if idx + 2 < filtered.len()
            && let Some(mill) = filtered[idx].downcast_ref::<crate::effects::MillEffect>()
            && let Some(target_only) =
                filtered[idx + 1].downcast_ref::<crate::effects::TargetOnlyEffect>()
            && let Some(exile) = filtered[idx + 2].downcast_ref::<crate::effects::ExileEffect>()
            && mill.player == PlayerFilter::target_player()
            && target_only.target == ChooseSpec::target_player()
            && !exile.face_down
            && let ChooseSpec::All(filter) = &exile.spec
            && filter.zone == Some(Zone::Graveyard)
            && matches!(&filter.owner, Some(PlayerFilter::Target(inner)) if **inner == PlayerFilter::Any)
            && filter.card_types.is_empty()
            && filter.subtypes.is_empty()
        {
            parts.push(format!(
                "Target player mills {}, then exiles their graveyard",
                describe_card_count(&mill.count)
            ));
            idx += 3;
            continue;
        }
        if idx + 1 < filtered.len()
            && let Some(mill) = filtered[idx].downcast_ref::<crate::effects::MillEffect>()
            && let Some(exile) = filtered[idx + 1].downcast_ref::<crate::effects::ExileEffect>()
            && mill.player == PlayerFilter::target_player()
            && !exile.face_down
            && let ChooseSpec::All(filter) = &exile.spec
            && filter.zone == Some(Zone::Graveyard)
            && matches!(&filter.owner, Some(PlayerFilter::Target(inner)) if **inner == PlayerFilter::Any)
            && filter.card_types.is_empty()
            && filter.subtypes.is_empty()
        {
            parts.push(format!(
                "Target player mills {}, then exiles their graveyard",
                describe_card_count(&mill.count)
            ));
            idx += 2;
            continue;
        }
        if idx + 1 < filtered.len()
            && let Some(mill) = filtered[idx].downcast_ref::<crate::effects::MillEffect>()
            && let Some(may) = filtered[idx + 1].downcast_ref::<crate::effects::MayEffect>()
            && let Some(compact) = describe_mill_then_may_return(mill, may)
        {
            parts.push(compact);
            idx += 2;
            continue;
        }
        if idx + 1 < filtered.len()
            && let Some(tagged_mill) = filtered[idx].downcast_ref::<crate::effects::TaggedEffect>()
            && let Some(mill) = tagged_mill
                .effect
                .downcast_ref::<crate::effects::MillEffect>()
            && let Some(may) = filtered[idx + 1].downcast_ref::<crate::effects::MayEffect>()
            && let Some(compact) =
                describe_tagged_mill_then_may_put_milled_card_into_hand(tagged_mill, mill, may)
        {
            parts.push(compact);
            idx += 2;
            continue;
        }
        if idx + 1 < filtered.len()
            && let Some(with_id) =
                filtered[idx].downcast_ref::<crate::effects::WithIdEffect>()
            && let Some(if_effect) =
                filtered[idx + 1].downcast_ref::<crate::effects::IfEffect>()
            && let Some(compact) =
                describe_may_tagged_mill_then_if_do_put_milled_cards(with_id, if_effect)
        {
            parts.push(compact);
            idx += 2;
            continue;
        }
        if idx + 2 < filtered.len()
            && let Some(tagged_mill) = filtered[idx].downcast_ref::<crate::effects::TaggedEffect>()
            && let Some(mill) = tagged_mill
                .effect
                .downcast_ref::<crate::effects::MillEffect>()
            && let Some(with_id) = filtered[idx + 1].downcast_ref::<crate::effects::WithIdEffect>()
            && let Some(if_effect) = filtered[idx + 2].downcast_ref::<crate::effects::IfEffect>()
            && let Some(compact) =
                describe_tagged_mill_then_payment_if_you_do_put_milled_card_into_hand(
                    tagged_mill,
                    mill,
                    with_id,
                    if_effect,
                )
        {
            parts.push(compact);
            idx += 3;
            continue;
        }
        if idx + 3 < filtered.len()
            && let Some(tagged_mill) = filtered[idx].downcast_ref::<crate::effects::TaggedEffect>()
            && let Some(mill) = tagged_mill
                .effect
                .downcast_ref::<crate::effects::MillEffect>()
            && let Some(choose) =
                filtered[idx + 1].downcast_ref::<crate::effects::ChooseObjectsEffect>()
            && let Some((Some(move_to_hand_with_id), move_to_hand)) =
                for_each_tagged_for_compaction(filtered[idx + 2])
            && let Some(if_effect) = filtered[idx + 3].downcast_ref::<crate::effects::IfEffect>()
            && let Some(compact) = describe_tagged_mill_then_put_milled_card_into_hand_with_fallback(
                tagged_mill,
                mill,
                choose,
                move_to_hand_with_id,
                move_to_hand,
                if_effect,
            )
        {
            parts.push(compact);
            idx += 4;
            continue;
        }
        if idx + 3 < filtered.len()
            && let Some((source_tag, mill)) = mill_with_collection_tag(filtered[idx])
            && let Some(first_choice) =
                filtered[idx + 1].downcast_ref::<crate::effects::ChooseObjectsEffect>()
            && let Some(second_choice) =
                filtered[idx + 2].downcast_ref::<crate::effects::ChooseObjectsEffect>()
            && let Some((_, move_chosen)) =
                for_each_tagged_for_compaction(filtered[idx + 3])
            && let Some(compact) = describe_mill_then_put_milled_cards(
                source_tag.as_str(),
                mill,
                &[first_choice, second_choice],
                move_chosen,
            )
        {
            parts.push(compact);
            idx += 4;
            continue;
        }
        if idx + 2 < filtered.len()
            && let Some((source_tag, mill)) = mill_with_collection_tag(filtered[idx])
            && let Some(matching) = filtered[idx + 1]
                .downcast_ref::<crate::effects::TagMatchingObjectsEffect>()
            && let Some((_, move_matching)) = for_each_tagged_for_compaction(filtered[idx + 2])
            && let Some(compact) = describe_tagged_mill_then_put_all_matching_milled_cards(
                source_tag.as_str(),
                mill,
                matching,
                move_matching,
            )
        {
            parts.push(compact);
            idx += 3;
            continue;
        }
        if idx + 2 < filtered.len()
            && let Some((source_tag, mill)) = mill_with_collection_tag(filtered[idx])
            && let Some(choose) =
                filtered[idx + 1].downcast_ref::<crate::effects::ChooseObjectsEffect>()
            && let Some((_, move_chosen)) = for_each_tagged_for_compaction(filtered[idx + 2])
            && let Some(compact) = describe_mill_then_put_milled_cards(
                source_tag.as_str(),
                mill,
                &[choose],
                move_chosen,
            )
        {
            parts.push(compact);
            idx += 3;
            continue;
        }
        if idx + 1 < filtered.len()
            && let Some(compact) = describe_each_opponent_damage_then_controller_gain_shared_x(
                filtered[idx],
                filtered[idx + 1],
            )
        {
            parts.push(compact);
            idx += 2;
            continue;
        }
        if idx + 1 < filtered.len()
            && let Some(deal) = deal_damage_effect_view(filtered[idx])
            && let Some(gain) = filtered[idx + 1].downcast_ref::<crate::effects::GainLifeEffect>()
            && let Some(compact) = describe_deal_damage_then_gain_life(deal, gain)
        {
            parts.push(compact);
            idx += 2;
            continue;
        }
        if idx + 1 < filtered.len()
            && let Some(for_players) =
                filtered[idx].downcast_ref::<crate::effects::ForPlayersEffect>()
            && let Some(gain) = filtered[idx + 1].downcast_ref::<crate::effects::GainLifeEffect>()
            && let Some(compact) = describe_for_players_lose_life_then_gain_life(for_players, gain)
        {
            parts.push(compact);
            idx += 2;
            continue;
        }
        if idx + 1 < filtered.len()
            && let Some(lose) = filtered[idx].downcast_ref::<crate::effects::LoseLifeEffect>()
            && let Some(gain) = filtered[idx + 1].downcast_ref::<crate::effects::GainLifeEffect>()
            && let Some(compact) = describe_lose_life_then_gain_life(lose, gain)
        {
            parts.push(compact);
            idx += 2;
            continue;
        }
        if idx + 1 < filtered.len()
            && let Some(gain) = filtered[idx].downcast_ref::<crate::effects::GainLifeEffect>()
            && let Some(scry) = filtered[idx + 1].downcast_ref::<crate::effects::ScryEffect>()
            && let Some(compact) = describe_gain_life_then_scry(gain, scry)
        {
            parts.push(compact);
            idx += 2;
            continue;
        }
        if idx + 1 < filtered.len()
            && let Some(scry) = filtered[idx].downcast_ref::<crate::effects::ScryEffect>()
            && let Some(draw) = filtered[idx + 1].downcast_ref::<crate::effects::DrawCardsEffect>()
            && let Some(compact) = describe_scry_then_draw(scry, draw)
        {
            parts.push(compact);
            idx += 2;
            continue;
        }
        if idx + 1 < filtered.len()
            && let Some(compact) =
                describe_may_search_basic_land_then_shuffle(filtered[idx], filtered[idx + 1])
        {
            parts.push(compact);
            idx += 2;
            continue;
        }
        if idx + 1 < filtered.len()
            && let Some(may) = filtered[idx].downcast_ref::<crate::effects::MayEffect>()
            && may.decider.is_none()
            && let Some(shuffle) =
                filtered[idx + 1].downcast_ref::<crate::effects::ShuffleLibraryEffect>()
            && let Some(compact) = describe_may_search_choose_for_each_with_shuffle(may, shuffle)
        {
            parts.push(compact);
            idx += 2;
            continue;
        }
        if idx + 2 < filtered.len()
            && let Some(may) = filtered[idx].downcast_ref::<crate::effects::MayEffect>()
            && let Some(conditional) =
                filtered[idx + 1].downcast_ref::<crate::effects::ConditionalEffect>()
            && let Some(shuffle) =
                filtered[idx + 2].downcast_ref::<crate::effects::ShuffleLibraryEffect>()
            && let Some(compact) =
                describe_may_search_reveal_conditional_move_then_shuffle(may, conditional, shuffle)
        {
            parts.push(compact);
            idx += 3;
            continue;
        }
        if idx + 1 < filtered.len()
            && let Some(may) = filtered[idx].downcast_ref::<crate::effects::MayEffect>()
            && let Some(conditional) =
                filtered[idx + 1].downcast_ref::<crate::effects::ConditionalEffect>()
            && let Some(compact) =
                describe_may_search_reveal_shuffle_then_conditional_move(may, conditional)
        {
            parts.push(compact);
            idx += 2;
            continue;
        }
        if idx + 1 < filtered.len()
            && let Some(may) = filtered[idx].downcast_ref::<crate::effects::MayEffect>()
            && let Some(if_effect) = filtered[idx + 1].downcast_ref::<crate::effects::IfEffect>()
            && if_effect.condition.0 == 0
            && matches!(if_effect.predicate, EffectPredicate::Happened)
            && if_effect.else_.is_empty()
        {
            let setup = describe_effect(filtered[idx]);
            let followup = lowercase_first(&describe_result_branch_effect_list(&if_effect.then));
            if !setup.is_empty() && !followup.is_empty() {
                let condition = describe_may_have_source_deal_damage_condition(may, if_effect)
                    .unwrap_or_else(|| match may.decider.as_ref() {
                        None | Some(PlayerFilter::You) => "If you do".to_string(),
                        Some(PlayerFilter::Target(inner))
                            if matches!(inner.as_ref(), PlayerFilter::Opponent) =>
                        {
                            "If they do".to_string()
                        }
                        Some(player) => {
                            let player_text = describe_player_filter(player);
                            format!("If {player_text} does")
                        }
                    });
                parts.push(format!("{setup}. {condition}, {followup}"));
                idx += 2;
                continue;
            }
        }
        // A dynamic draw/life-loss pair with its own `where X is` clause is
        // one authored sentence. Do not let the broad "action and draw"
        // compactor consume the draw and strand the linked life loss in a
        // second sentence.
        if idx + 2 < filtered.len()
            && unwrap_basic_tag_wrappers(filtered[idx])
                .downcast_ref::<crate::effects::DestroyEffect>()
                .is_some()
            && let Some(draw) = filtered[idx + 1]
                .downcast_ref::<crate::effects::DrawCardsEffect>()
            && draw.count.has_surface_hint(ValueSurfaceHint::WhereXIs)
            && let Some(lose) = filtered[idx + 2]
                .downcast_ref::<crate::effects::LoseLifeEffect>()
            && let Some(draw_and_lose) = describe_draw_then_lose_life(draw, lose)
        {
            let leading = describe_effect(filtered[idx]);
            parts.push(format!(
                "{}. {}",
                leading.trim().trim_end_matches('.'),
                capitalize_first(draw_and_lose.trim().trim_end_matches('.'))
            ));
            idx += 3;
            continue;
        }
        if let Some((compact, consumed)) =
            describe_longest_conjoined_counter_or_draw_sequence(&filtered[idx..])
        {
            parts.push(compact);
            idx += consumed;
            continue;
        }
        if idx + 1 < filtered.len()
            && let Some(compact) = describe_result_producer_then_for_each_tagged(
                filtered[idx],
                filtered[idx + 1],
            )
        {
            parts.push(compact);
            idx += 2;
            continue;
        }
        // "Put one of them into your hand and the other into your graveyard."
        // (Chrome Courier): an exact single pick from the looked-at cards, the
        // captured complement of that pick, then one move of each.
        if idx >= 1
            && idx + 3 < filtered.len()
            && let Some(look) = filtered[idx - 1].downcast_ref::<crate::effects::LookAtTopCardsEffect>()
            && look.player == PlayerFilter::You
            && let Some(choose) = filtered[idx].downcast_ref::<crate::effects::ChooseObjectsEffect>()
            && !choose.is_search
            && choose.chooser == PlayerFilter::You
            && choose.count.min == 1
            && choose.count.max == Some(1)
            && choose_references_tag(choose, &look.tag)
            && let Some(capture) =
                filtered[idx + 1].downcast_ref::<crate::effects::TagMatchingObjectsEffect>()
            && capture.filter.tagged_constraints.iter().any(|constraint| {
                constraint.relation == crate::filter::TaggedOpbjectRelation::IsTaggedObject
                    && constraint.tag == look.tag
            })
            && capture.filter.tagged_constraints.iter().any(|constraint| {
                constraint.relation == crate::filter::TaggedOpbjectRelation::IsNotTaggedObject
                    && constraint.tag == choose.tag
            })
            && let Some(picked_move) = unwrap_tag_wrappers(filtered[idx + 2])
                .downcast_ref::<crate::effects::MoveToZoneEffect>().filter(crate::effect_text_shared::is_plain_move)
            && let Some(rest_move) = unwrap_tag_wrappers(filtered[idx + 3])
                .downcast_ref::<crate::effects::MoveToZoneEffect>().filter(crate::effect_text_shared::is_plain_move)
            && matches!(picked_move.target.base(), ChooseSpec::Tagged(tag) if *tag == choose.tag)
            && matches!(rest_move.target.base(), ChooseSpec::Tagged(tag) if *tag == capture.tag)
            && matches!(
                (picked_move.zone, rest_move.zone),
                (Zone::Hand, Zone::Graveyard | Zone::Exile) | (Zone::Exile, Zone::Hand)
            )
        {
            let rest = if look.count.unhinted() == &Value::Fixed(2) {
                "the other"
            } else {
                "the rest"
            };
            parts.push(match (picked_move.zone, rest_move.zone) {
                (Zone::Exile, _) => format!("Exile one of them and put {rest} into your hand"),
                (_, Zone::Exile) => format!("Put one of them into your hand and exile {rest}"),
                _ => format!("Put one of them into your hand and {rest} into your graveyard"),
            });
            idx += 4;
            continue;
        }
        // "You may put an Aura or Equipment card from among them onto the
        // battlefield" (Armored Skyhunter, Gilgamesh): an optional,
        // non-search choice from the cards you looked at whose sole consumer
        // moves each chosen card onto the battlefield.
        if idx + 1 < filtered.len()
            && let Some(choose) = filtered[idx].downcast_ref::<crate::effects::ChooseObjectsEffect>()
            && !choose.is_search
            && choose.chooser == PlayerFilter::You
            && choose.count.min == 0
            && filtered[..idx]
                .iter()
                .rev()
                .find_map(|earlier| earlier.downcast_ref::<crate::effects::LookAtTopCardsEffect>())
                .is_some_and(|look| {
                    look.player == PlayerFilter::You && choose_references_tag(choose, &look.tag)
                })
            && let Some((_, for_each)) = for_each_tagged_for_compaction(filtered[idx + 1])
            && for_each.tag == choose.tag
            && let [move_effect] = for_each.effects.as_slice()
            && let Some(moved) =
                unwrap_tag_wrappers(move_effect).downcast_ref::<crate::effects::MoveToZoneEffect>().filter(crate::effect_text_shared::is_plain_move)
            && moved.zone == Zone::Battlefield
            && matches!(moved.target.base(), ChooseSpec::Iterated)
            && moved.battlefield_controller == crate::effects::BattlefieldController::Preserve
            && !moved.enters_face_down
            && let Some(selection) = describe_looked_battlefield_selection(choose)
        {
            let selection = match selection.strip_prefix("up to one ") {
                Some(rest) => with_indefinite_article(rest),
                None => selection,
            };
            let entry_state = describe_battlefield_entry_state_for_looked_move(moved);
            parts.push(format!(
                "You may put {selection} from among them onto the battlefield{entry_state}"
            ));
            idx += 2;
            continue;
        }
        // The generic look-then-reveal fold runs only after every specific
        // look+reveal program (put matching into hand, rest on bottom, ...)
        // has had its chance to claim the pair.
        if idx + 1 < filtered.len()
            && let Some(compact) =
                describe_look_then_reveal_same_tag(filtered[idx], filtered[idx + 1])
        {
            parts.push(compact);
            idx += 2;
            continue;
        }
        // "If it was a creature card, A. If it was a land card, B.
        // Otherwise, C." (Misfortune Teller): the final branch's `Otherwise`
        // also excludes the earlier sibling's condition, which lowering
        // spells out as a nested `if not <earlier condition>`. That nested
        // guard is what the authored "Otherwise" already says.
        let sibling_otherwise = filtered[idx]
            .downcast_ref::<crate::effects::ConditionalEffect>()
            .and_then(|conditional| {
                let [nested] = conditional.if_false.as_slice() else {
                    return None;
                };
                let nested = nested.downcast_ref::<crate::effects::ConditionalEffect>()?;
                let Condition::Not(excluded) = &nested.condition else {
                    return None;
                };
                if !nested.if_false.is_empty()
                    || !filtered[..idx].iter().any(|earlier| {
                        earlier
                            .downcast_ref::<crate::effects::ConditionalEffect>()
                            .is_some_and(|earlier| earlier.condition == **excluded)
                    })
                {
                    return None;
                }
                let mut flattened = conditional.clone();
                flattened.if_false = nested.if_true.clone();
                Some(Effect::new(flattened))
            });
        let current = sibling_otherwise.as_ref().unwrap_or(filtered[idx]);
        let mut rendered = describe_effect(current);
        // "Then if this creature didn't transform this way, you lose the
        // game" (Enduring Angel): an empty receipt of an earlier tagged
        // transform names that transform, not a count of objects.
        if let Some(conditional) = current.downcast_ref::<crate::effects::ConditionalEffect>()
            && conditional.if_false.is_empty()
            && !conditional.if_true.is_empty()
            && let Condition::ValueComparison {
                left,
                operator: crate::effect::ValueComparisonOperator::Equal,
                right,
            } = &conditional.condition
            && matches!(right.unhinted(), Value::Fixed(0))
            && let Value::TaggedSnapshotCount { tag, .. } = left.unhinted()
            && let Some(transformed) = filtered[..idx].iter().find_map(|earlier| {
                let tagged = earlier.downcast_ref::<crate::effects::TaggedEffect>()?;
                (tagged.tag == *tag).then_some(())?;
                tagged.effect.downcast_ref::<crate::effects::TransformEffect>()
            })
        {
            rendered = format!(
                "If {} didn't transform this way, {}",
                describe_transform_target(&transformed.target),
                lowercase_first(describe_effect_list(&conditional.if_true).trim().trim_end_matches('.'))
            );
        }

        if !rendered.is_empty() {
            let mut is_battlefield_move_result_followup = false;
            if idx > 0
                && let Some(moved_tag) = tagged_battlefield_move_result_tag(filtered[idx - 1])
                && let Some(conditional) = filtered[idx]
                    .downcast_ref::<crate::effects::ConditionalEffect>()
                && let Condition::TaggedObjectMatches(condition_tag, filter) =
                    &conditional.condition
                && *condition_tag == moved_tag
                && let Some((_, followup)) = rendered.split_once(", ")
            {
                rendered = format!(
                    "If {} is put onto the battlefield this way, {}",
                    describe_player_tagged_object_text(condition_tag, filter),
                    lowercase_first(followup)
                );
                is_battlefield_move_result_followup = true;
            }
            let is_your_turn_followup = filtered[idx]
                .downcast_ref::<crate::effects::ConditionalEffect>()
                .is_some_and(|conditional| conditional.condition == Condition::YourTurn);
            let is_prior_result_followup = filtered[idx]
                .downcast_ref::<crate::effects::IfEffect>()
                .is_some_and(|if_effect| {
                    matches!(
                        if_effect.predicate,
                        EffectPredicate::PriorEffectResult(_)
                    )
                });
            // Each "If you win N or more flips, ..." reads the same coin
            // receipt; they are parallel sentences, not a sequence.
            let is_coin_result_followup = filtered[idx]
                .downcast_ref::<crate::effects::ConditionalEffect>()
                .is_some_and(|conditional| match &conditional.condition {
                    // "Roll a six-sided die. If the result is ..." reads
                    // the roll's own outcome as well.
                    Condition::ValueComparison { left, .. } => {
                        describe_coin_result_for_each_basis(left).is_some()
                            || matches!(
                                left.unhinted(),
                                Value::PriorEffectMetric { query, .. }
                                    if query.action
                                        == Some(crate::effect::PriorEffectAction::Rolled)
                            )
                    }
                    // "Exile target card. If it was a creature card, ... If
                    // it was a land card, ..." classifies the object the
                    // preceding action just moved; it is not a later step.
                    Condition::TaggedObjectMatchedLastKnown(..) => true,
                    _ => false,
                });
            // "Reveal the top card of your library. If it's a land card,
            // ..." classifies the object the preceding clause introduced;
            // "If it's your combat phase, ..." reads the current game state.
            // Neither is a later step.
            fn classifies_tagged_object(condition: &Condition) -> bool {
                match condition {
                    // A keyword test per discarded card ("Then if it has
                    // flying, ...", Indominus Rex) stays a sequence of steps.
                    Condition::TaggedObjectMatches(_, filter) => filter.static_abilities.is_empty(),
                    Condition::FirstEndStepOfTurn
                    | Condition::SourceControllersCombatPhase => true,
                    Condition::Or(left, right) => {
                        classifies_tagged_object(left) && classifies_tagged_object(right)
                    }
                    _ => false,
                }
            }
            let is_tagged_classification_followup = filtered[idx]
                .downcast_ref::<crate::effects::ConditionalEffect>()
                .is_some_and(|conditional| classifies_tagged_object(&conditional.condition));
            // An immediate cast of each selected card and its same-set
            // replacement are parallel instructions about those spells.
            // "Then if" would imply a later conditional action instead of
            // the replacement that applies as each spell leaves the stack.
            let is_cast_collection_replacement = idx > 0
                && filtered[idx - 1]
                    .downcast_ref::<crate::effects::ForEachTaggedEffect>()
                    .is_some_and(|for_each| {
                        matches!(for_each.effects.as_slice(), [cast_effect]
                            if cast_effect.downcast_ref::<crate::effects::CastTaggedEffect>()
                                .is_some_and(|cast| cast.tag.as_str() == "__it__"))
                            && filtered[idx]
                                .downcast_ref::<crate::effects::RegisterFutureZoneReplacementEffect>()
                                .is_some_and(|replacement| {
                                    replacement.those_spells_surface
                                        && replacement.from_zone == Some(Zone::Stack)
                                        && replacement.to_zone == Some(Zone::Graveyard)
                                        && replacement.replacement_zone == Zone::Exile
                                        && replacement.mode == crate::effects::ReplacementApplyMode::UntilEndOfTurn
                                        && replacement.cause_filter.is_none()
                                        && !replacement.require_cause_source_match
                                        && !replacement.link_exiled_to_source
                                        && matches!(replacement.filter.tagged_constraints.as_slice(), [constraint]
                                            if constraint.tag == for_each.tag
                                                && constraint.relation == crate::filter::TaggedOpbjectRelation::IsTaggedObject)
                                })
                    });
            // "You may cast ... If that spell would be put into a graveyard,
            // exile it instead": the cast-result gate only binds the spell;
            // its own "If that spell would ..." is the complete condition.
            let is_cast_result_replacement = filtered[idx]
                .downcast_ref::<crate::effects::IfEffect>()
                .is_some_and(|gate| {
                    gate.else_.is_empty()
                        && matches!(gate.then.as_slice(), [only]
                            if only
                                .downcast_ref::<crate::effects::RegisterFutureZoneReplacementEffect>()
                                .is_some_and(|replacement| {
                                    replacement.from_zone == Some(Zone::Stack)
                                        && replacement.to_zone == Some(Zone::Graveyard)
                                        && replacement.replacement_zone == Zone::Exile
                                        && matches!(replacement.filter.tagged_constraints.as_slice(), [constraint]
                                            if constraint.relation == crate::filter::TaggedOpbjectRelation::IsTaggedObject)
                                }))
                });
            // "If you do, an opponent guesses ... If they guessed wrong, ...
            // If they guessed right, ..." (The Toymaker's Trap): each gate
            // reads the result of the preceding number choice or guess; they
            // are result sentences, not later steps.
            let is_number_choice_result_followup = filtered[idx]
                .downcast_ref::<crate::effects::ConditionalEffect>()
                .is_some_and(|conditional| {
                    matches!(
                        &conditional.condition,
                        Condition::ValueComparison {
                            left: Value::CountPlayers(PlayerFilter::TaggedPlayer(tag)),
                            ..
                        } if tag.as_str().starts_with("__player_number_guess__:")
                            || tag.as_str().starts_with("__player_number_choice__:")
                    )
                });
            if !parts.is_empty()
                && rendered.starts_with("If ")
                && !is_number_choice_result_followup
                && !is_coin_result_followup
                && !is_tagged_classification_followup
                && !is_your_turn_followup
                && !is_battlefield_move_result_followup
                && !is_prior_result_followup
                && !is_cast_collection_replacement
                && !is_cast_result_replacement
            {
                rendered = format!("Then {}", lowercase_first(&rendered));
                if let Some(comma_idx) = rendered.find(", ") {
                    let tail = lowercase_first(&rendered[comma_idx + 2..]);
                    rendered = format!("{}, {tail}", &rendered[..comma_idx]);
                }
            } else if !parts.is_empty()
                && is_tagged_classification_followup
                && rendered.starts_with("If ")
                && let Some(comma_idx) = rendered.find(", ")
            {
                let tail = lowercase_first(&rendered[comma_idx + 2..]);
                rendered = format!("{}, {tail}", &rendered[..comma_idx]);
            }
            parts.push(rendered);
        }
        idx += 1;
}
