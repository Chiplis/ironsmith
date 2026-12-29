use super::*;
use crate::compile_support::compile_condition_from_predicate_ast;
use crate::model::facts::EffectLoweringContext;

pub fn try_merge_modal_into_remove_mode(
    effects: &mut crate::resolution::ResolutionProgram,
    modal_effect: crate::effect::Effect,
    predicate: crate::effect::EffectPredicate,
    reflexive: bool,
) -> bool {
    let Some(last_effect) = effects.pop() else {
        return false;
    };

    let Some(choose_mode) = last_effect.downcast_ref::<crate::effects::ChooseModeEffect>() else {
        effects.push(last_effect);
        return false;
    };
    if choose_mode.modes.len() < 2 {
        effects.push(last_effect);
        return false;
    }

    let mut remove_mode_idx = None;
    for (index, mode) in choose_mode.modes.iter().enumerate() {
        if mode
            .effects
            .iter()
            .any(|effect| effect.as_remove_counters().is_some())
        {
            remove_mode_idx = Some(index);
            break;
        }
    }
    let Some(remove_mode_idx) = remove_mode_idx else {
        effects.push(last_effect);
        return false;
    };

    let mut modes = choose_mode.modes.clone();
    let remove_mode = &mut modes[remove_mode_idx];
    let gate_id = crate::effect::EffectId(1_000_000_000);
    if let Some(last_remove_effect) = remove_mode.effects.pop() {
        remove_mode.effects.push(crate::effect::Effect::with_id(
            gate_id.0,
            last_remove_effect,
        ));
        // "When you remove a counter this way, choose one —" (Immard, the
        // Stormcleaver) is a reflexive trigger of the removal; "If you
        // remove ..." resolves the modes inline.
        remove_mode.effects.push(if reflexive {
            crate::effect::Effect::reflexive_trigger(
                gate_id,
                predicate,
                vec![modal_effect],
                Vec::new(),
            )
        } else {
            crate::effect::Effect::if_then(gate_id, predicate, vec![modal_effect])
        });
    } else {
        remove_mode.effects.push(modal_effect);
    }

    effects.push(crate::effect::Effect::new(
        crate::effects::ChooseModeEffect {
            faces_dilemma: choose_mode.faces_dilemma,
            decision_labels: choose_mode.decision_labels.clone(),
            modes,
            common_prefix_effects: choose_mode.common_prefix_effects.clone(),
            chooser: choose_mode.chooser.clone(),
            min: choose_mode.min.clone(),
            max: choose_mode.max.clone(),
            allow_repeat: choose_mode.allow_repeat,
            random: choose_mode.random,
            choose_count: choose_mode.choose_count.clone(),
            min_choose_count: choose_mode.min_choose_count.clone(),
            allow_repeated_modes: choose_mode.allow_repeated_modes,
            mode_point_costs: choose_mode.mode_point_costs.clone(),
            spree: choose_mode.spree,
            tiered: choose_mode.tiered,
            descriptive_mode_costs: choose_mode.descriptive_mode_costs,
            mode_additional_mana_costs: choose_mode.mode_additional_mana_costs.clone(),
            common_suffix_effect_count: choose_mode.common_suffix_effect_count,
            disallow_previously_chosen_modes: choose_mode.disallow_previously_chosen_modes,
            disallow_previously_chosen_modes_this_turn: choose_mode
                .disallow_previously_chosen_modes_this_turn,
            distinct_player_targets_per_mode: choose_mode.distinct_player_targets_per_mode,
            conditional_mode_range: choose_mode.conditional_mode_range.clone(),
            presentation_label: choose_mode.presentation_label.clone(),
            endure: choose_mode.endure,
            cast_chooser: choose_mode.cast_chooser.clone(),
            optional_choice: choose_mode.optional_choice,
            cost_choice_keywords: choose_mode.cost_choice_keywords.clone(),
            announced_modes: choose_mode.announced_modes.clone(),
            allowed_mode_counts: choose_mode.allowed_mode_counts.clone(),
            mode_flavor_labels: choose_mode.mode_flavor_labels.clone(),
        },
    ));
    true
}

pub fn lower_parsed_modal(
    mut builder: CardDefinitionBuilder,
    pending_modal: NormalizedModalAst,
    allow_unsupported: bool,
    provenance: crate::model::provenance::ProvenanceView<'_>,
) -> Result<CardDefinitionBuilder, CardTextError> {
    let NormalizedModalAst {
        header,
        prepared_prefix,
        prepared_common_prefix,
        modes,
    } = pending_modal;
    let crate::cards::builders::ParsedModalHeader {
        info,
        min: header_min,
        max: header_max,
        spree,
        tiered,
        descriptive_mode_costs,
        weighted_mode_points,
        random: random_mode_choice,
        same_mode_more_than_once,
        mode_must_be_unchosen,
        mode_must_be_unchosen_this_turn,
        distinct_player_targets_per_mode,
        if_kicked_choose_any_number,
        conditional_mode_change,
        presentation_label,
        commander_allows_both,
        choose_both_control_card_types,
        choose_both_exact_life_total,
        trigger,
        intervening_if,
        activated,
        x_replacement,
        prefix_effects_ast: _,
        common_prefix_effects_ast: _,
        common_suffix_effects_ast,
        modal_gate,
        cast_chooser,
        optional_choice,
        cost_choice_keywords,
        allowed_mode_counts,
    } = header;
    let header_source = info
        .provenance
        .and_then(|id| provenance.slice(id))
        .unwrap_or("modal ability");
    // Only a spell's modes are chosen while it is cast by another player;
    // an ability's modes are chosen as it is put on the stack.
    if cast_chooser.is_some() && (trigger.is_some() || activated.is_some()) {
        return Err(CardTextError::ParseError(format!(
            "another player choosing an ability's modes is not supported: '{header_source}'"
        )));
    }
    // Only a triggered ability's mode choice offers the "choose none" answer
    // (the trigger-stacking mode prompt); spells and activations choose
    // their modes through the casting/activation transaction.
    if optional_choice && trigger.is_none() {
        return Err(CardTextError::ParseError(format!(
            "optional mode choice outside a triggered ability is not supported: '{header_source}'"
        )));
    }
    let common_suffix_effect_count = common_suffix_effects_ast.len();
    let modal_spell_presentation = trigger
        .is_none()
        .then(|| presentation_label.clone())
        .flatten();

    let (prefix_effects, mut prefix_choices) = if let Some(prepared_prefix) =
        prepared_prefix.as_ref()
    {
        if trigger.is_some() || activated.is_some() {
            match materialize_prepared_effects_with_trigger_context(prepared_prefix) {
                Ok(lowered) => (lowered.effects, lowered.choices),
                Err(err) if allow_unsupported => {
                    builder = push_unsupported_marker(builder, header_source, format!("{err:?}"));
                    return Ok(builder);
                }
                Err(err) => return Err(err),
            }
        } else {
            match lower_prepared_statement_effects(prepared_prefix) {
                Ok(lowered) => (lowered.effects, lowered.choices),
                Err(err) if allow_unsupported => {
                    builder = push_unsupported_marker(builder, header_source, format!("{err:?}"));
                    return Ok(builder);
                }
                Err(err) => return Err(err),
            }
        }
    } else {
        (crate::resolution::ResolutionProgram::default(), Vec::new())
    };

    let (common_prefix_effects, common_prefix_choices) = if let Some(prepared_common_prefix) =
        prepared_common_prefix.as_ref()
    {
        if trigger.is_some() || activated.is_some() {
            match materialize_prepared_effects_with_trigger_context(prepared_common_prefix) {
                Ok(lowered) => (lowered.effects, lowered.choices),
                Err(err) if allow_unsupported => {
                    builder = push_unsupported_marker(builder, header_source, format!("{err:?}"));
                    return Ok(builder);
                }
                Err(err) => return Err(err),
            }
        } else {
            match lower_prepared_statement_effects(prepared_common_prefix) {
                Ok(lowered) => (lowered.effects, lowered.choices),
                Err(err) if allow_unsupported => {
                    builder = push_unsupported_marker(builder, header_source, format!("{err:?}"));
                    return Ok(builder);
                }
                Err(err) => return Err(err),
            }
        }
    } else {
        (crate::resolution::ResolutionProgram::default(), Vec::new())
    };
    prefix_choices.extend(common_prefix_choices);

    let mut compiled_modes = Vec::new();
    let mut mode_point_costs = Vec::new();
    let mut mode_additional_mana_costs = Vec::new();
    let mut mode_flavor_labels: Vec<String> = Vec::new();
    for mode in modes {
        let point_cost = mode.point_cost.unwrap_or(1);
        let additional_mana_cost = mode.additional_mana_cost;
        let mode_description = mode.description;
        let mode_flavor_label = mode.flavor_label.unwrap_or_default();
        let effects = match lower_prepared_statement_effects(&mode.prepared) {
            Ok(lowered) => lowered.effects,
            Err(err) if allow_unsupported => {
                builder =
                    push_unsupported_marker(builder, mode_description.as_str(), format!("{err:?}"));
                continue;
            }
            Err(err) => return Err(err),
        };
        compiled_modes.push(crate::effect::EffectMode {
            source_text: mode_description.clone(),
            effects: effects.to_vec(),
        });
        mode_flavor_labels.push(mode_flavor_label);
        mode_point_costs.push(point_cost);
        if spree || tiered || descriptive_mode_costs {
            mode_additional_mana_costs.push(additional_mana_cost.ok_or_else(|| {
                CardTextError::ParseError(format!(
                    "Costed modal mode '{}' is missing its typed additional mana cost",
                    mode_description
                ))
            })?);
        }
    }
    let weighted_mode_points =
        weighted_mode_points || mode_point_costs.iter().any(|point_cost| *point_cost != 1);

    if compiled_modes.is_empty() {
        return Ok(builder);
    }

    let mode_count = compiled_modes.len() as i32;
    let default_max = crate::effect::Value::Fixed(mode_count);
    let max = header_max
        .map(|max| {
            if matches!(max, crate::effect::Value::X) {
                x_replacement.clone().unwrap_or(max)
            } else if modal_gate.as_ref().is_some_and(|gate| gate.reflexive)
                && matches!(
                    max.unhinted(),
                    crate::effect::Value::EventValue(crate::effect::EventValueSpec::Amount)
                )
            {
                // "When you pay this cost one or more times, choose up to
                // that many" (Tranquil Frillback): "that many" is the gating
                // instruction's result, bound below as the reflexive gate.
                crate::effect::Value::EffectValue(crate::effect::EffectId(1_000_000_000))
            } else {
                max
            }
        })
        .unwrap_or_else(|| default_max.clone());
    let min = if matches!(header_min, crate::effect::Value::X) {
        x_replacement.unwrap_or(header_min)
    } else {
        header_min
    };
    // Modal counts are evaluated in the same trigger reference context as
    // their bodies (for example, the number of modes of "that spell").
    let mut count_context = EffectLoweringContext::new();
    if let Some(trigger) = trigger.as_ref() {
        count_context.last_object_tag = crate::lowering_support::default_trigger_last_object_tag(trigger);
    }
    let refs = count_context.reference_env();
    let max = ironsmith_compiler_resolve::reference_helpers::resolve_value_it_tag(&max, &refs)?;
    let min = ironsmith_compiler_resolve::reference_helpers::resolve_value_it_tag(&min, &refs)?;
    let is_fixed_one =
        |value: &crate::effect::Value| matches!(value, crate::effect::Value::Fixed(1));
    let compiled_conditional_mode_change = conditional_mode_change
        .as_ref()
        .map(|change| {
            let mut ctx = EffectLoweringContext::new();
            compile_condition_from_predicate_ast(&change.condition, &mut ctx, &None)
                .map(|condition| (condition, change.selection, change.optional))
        })
        .transpose()?;
    let conditional_optional_range =
        compiled_conditional_mode_change
            .as_ref()
            .and_then(|(condition, selection, optional)| {
                let required_cost = match condition {
                    crate::effect::Condition::ThisSpellWasKicked => {
                        crate::cost::OptionalCostRef::from("Kicker")
                    }
                    crate::effect::Condition::ThisSpellPaidLabel(label)
                        if label.kind == crate::cost::OptionalCostKind::Additional =>
                    {
                        crate::cost::OptionalCostRef::new(crate::cost::OptionalCostKind::Additional)
                    }
                    crate::effect::Condition::ThisSpellPaidLabel(label)
                        if label.kind == crate::cost::OptionalCostKind::Teamwork =>
                    {
                        label.clone()
                    }
                    _ => return None,
                };
                let (min_modes, max_modes) = match selection {
                    // "If this spell's additional cost was paid, choose both
                    // instead" (Pyrrhic Strike) requires both modes; only
                    // "you may choose both" keeps the one-mode floor.
                    crate::cards::builders::ConditionalModeSelection::BothOrTwo => {
                        (if *optional { 1 } else { 2.min(mode_count).max(1) }, 2)
                    }
                    crate::cards::builders::ConditionalModeSelection::UpTo(maximum) => (0, (*maximum).min(i32::MAX as u32) as i32),
                    crate::cards::builders::ConditionalModeSelection::AnyNumber => (0, mode_count),
                    crate::cards::builders::ConditionalModeSelection::OneOrMore => (1, mode_count),
                    crate::cards::builders::ConditionalModeSelection::One => (1, 1),
                };
                Some(crate::effect::ConditionalModeRange::new(
                    required_cost,
                    crate::effect::Value::Fixed(min_modes),
                    crate::effect::Value::Fixed(max_modes.min(mode_count).max(min_modes)),
                ))
            });
    let apply_modal_metadata = |effect: crate::effect::Effect| {
        let Some(choose_mode) = effect.downcast_ref::<crate::effects::ChooseModeEffect>() else {
            return effect;
        };
        let mut choose_mode = choose_mode.clone();
        choose_mode.faces_dilemma = cost_choice_keywords.is_empty();
        choose_mode.descriptive_mode_costs = descriptive_mode_costs;
        if mode_flavor_labels.len() == choose_mode.modes.len()
            && mode_flavor_labels.iter().any(|label| !label.is_empty())
        {
            choose_mode.mode_flavor_labels = mode_flavor_labels.clone();
        }
        if same_mode_more_than_once {
            choose_mode = choose_mode.with_repeated_modes();
        }
        if random_mode_choice {
            choose_mode = choose_mode.with_random_mode_choice();
        }
        if weighted_mode_points {
            choose_mode = choose_mode.with_mode_point_costs(mode_point_costs.clone());
        }
        if spree {
            choose_mode = choose_mode.with_spree_mana_costs(mode_additional_mana_costs.clone());
        } else if tiered {
            choose_mode = choose_mode.with_tiered_mana_costs(mode_additional_mana_costs.clone());
        } else if descriptive_mode_costs {
            choose_mode = choose_mode.with_resolution_mana_costs(mode_additional_mana_costs.clone());
        }
        if mode_must_be_unchosen {
            choose_mode = if mode_must_be_unchosen_this_turn {
                choose_mode.with_previously_unchosen_modes_only_this_turn()
            } else {
                choose_mode.with_previously_unchosen_modes_only()
            };
        }
        if distinct_player_targets_per_mode {
            choose_mode = choose_mode.with_distinct_player_targets_per_mode();
        }
        if !common_prefix_effects.is_empty() {
            choose_mode = choose_mode.with_common_prefix_effects(common_prefix_effects.to_vec());
        }
        if common_suffix_effect_count > 0 {
            choose_mode = choose_mode.with_common_suffix_effect_count(common_suffix_effect_count);
        }
        if if_kicked_choose_any_number {
            choose_mode =
                choose_mode.with_conditional_mode_range(crate::effect::ConditionalModeRange::new(
                    crate::cost::OptionalCostRef::from("Kicker"),
                    crate::effect::Value::Fixed(0),
                    crate::effect::Value::Fixed(mode_count),
                ));
        } else if let Some(range) = conditional_optional_range.clone() {
            choose_mode = choose_mode.with_conditional_mode_range(range);
        }
        if let Some(label) = modal_spell_presentation.clone() {
            choose_mode = choose_mode.with_presentation_label(label);
        }
        if let Some(chooser) = cast_chooser.clone() {
            choose_mode = choose_mode.with_cast_chooser(chooser);
        }
        if optional_choice {
            choose_mode = choose_mode.with_optional_choice();
        }
        if !cost_choice_keywords.is_empty() {
            choose_mode = choose_mode.with_cost_choice_keywords(cost_choice_keywords.clone());
        }
        choose_mode.allowed_mode_counts = allowed_mode_counts.clone();
        crate::effect::Effect::new(choose_mode)
    };

    let choose_both_condition =
        if if_kicked_choose_any_number || conditional_optional_range.is_some() {
            None
        } else if let Some((condition, _, _)) = &compiled_conditional_mode_change {
            Some(condition.clone())
        } else if commander_allows_both {
            Some(crate::effect::Condition::YouControlCommander)
        } else if let Some(life_total) = choose_both_exact_life_total {
            Some(crate::effect::Condition::ValueComparison {
                left: crate::effect::Value::LifeTotal(crate::target::PlayerFilter::You),
                operator: crate::effect::ValueComparisonOperator::Equal,
                right: crate::effect::Value::Fixed(life_total),
            })
        } else if choose_both_control_card_types.is_empty() {
            None
        } else {
            let mut conditions = choose_both_control_card_types.iter().map(|card_type| {
                crate::effect::Condition::PlayerControls {
                    player: crate::target::PlayerFilter::You,
                    filter: crate::filter::ObjectFilter::from(ironsmith_core::filter_model::ObjectFilterFields {
                        card_types: vec![*card_type],
                        ..Default::default()
                    }),
                }
            });
            let first = conditions
                .next()
                .expect("non-empty card-type choose-both list");
            Some(conditions.fold(first, |left, right| {
                crate::effect::Condition::And(Box::new(left), Box::new(right))
            }))
        };

    let modal_effect = if let Some(choose_both_condition) = choose_both_condition {
        let (min_both, max_both) = compiled_conditional_mode_change
            .as_ref()
            .map(|(_, selection, optional)| match selection {
                // CR 700.2: "you may choose both instead" widens the range
                // to one-or-two; a bare "choose both instead" requires both.
                crate::cards::builders::ConditionalModeSelection::BothOrTwo => {
                    let max = mode_count.clamp(1, 2);
                    (if *optional { 1 } else { max }, max)
                }
                crate::cards::builders::ConditionalModeSelection::UpTo(maximum) => {
                    (0, ((*maximum).min(i32::MAX as u32) as i32).min(mode_count))
                }
                crate::cards::builders::ConditionalModeSelection::AnyNumber => {
                    (0, mode_count.max(1))
                }
                crate::cards::builders::ConditionalModeSelection::OneOrMore => {
                    (1, mode_count.max(1))
                }
                crate::cards::builders::ConditionalModeSelection::One => (1, 1),
            })
            .unwrap_or((1, mode_count.clamp(1, 2)));
        let choose_both = if max_both == 1 && min_both == 1 {
            let mut effect =
                apply_modal_metadata(crate::effect::Effect::choose_one(compiled_modes.clone()));
            if compiled_conditional_mode_change.is_some()
                && random_mode_choice
                && let Some(choice) = effect.downcast_ref::<crate::effects::ChooseModeEffect>()
            {
                let mut choice = choice.clone();
                choice.random = false;
                effect = crate::effect::Effect::new(choice);
            }
            effect
        } else {
            let choose_up_to = crate::effect::Effect::choose_up_to_with_min(
                crate::effect::Value::Fixed(max_both),
                crate::effect::Value::Fixed(min_both),
                compiled_modes.clone(),
            );
            let mut effect = apply_modal_metadata(choose_up_to);
            if compiled_conditional_mode_change.is_some()
                && random_mode_choice
                && let Some(choice) = effect.downcast_ref::<crate::effects::ChooseModeEffect>()
            {
                let mut choice = choice.clone();
                choice.random = false;
                effect = crate::effect::Effect::new(choice);
            }
            effect
        };
        let choose_one =
            apply_modal_metadata(crate::effect::Effect::choose_one(compiled_modes.clone()));
        crate::effect::Effect::conditional(
            choose_both_condition,
            vec![choose_both],
            vec![choose_one],
        )
    } else if same_mode_more_than_once && min == max {
        apply_modal_metadata(crate::effect::Effect::choose_exactly_allow_repeated_modes(
            max.clone(),
            compiled_modes,
        ))
    } else if is_fixed_one(&min) && is_fixed_one(&max) {
        apply_modal_metadata(crate::effect::Effect::choose_one(compiled_modes))
    } else if min == max {
        apply_modal_metadata(crate::effect::Effect::choose_exactly(
            max.clone(),
            compiled_modes,
        ))
    } else {
        let choose_up_to =
            crate::effect::Effect::choose_up_to_with_min(max.clone(), min.clone(), compiled_modes);
        apply_modal_metadata(choose_up_to)
    };

    let mut combined_effects = prefix_effects;
    if let Some(modal_gate) = modal_gate {
        if modal_gate.reflexive
            && modal_gate.remove_mode_only
            && try_merge_modal_into_remove_mode(
                &mut combined_effects,
                modal_effect.clone(),
                modal_gate.predicate.clone(),
                true,
            )
        {
        } else if modal_gate.reflexive {
            if let Some(last_effect) = combined_effects.pop() {
                let gate_id = crate::effect::EffectId(1_000_000_000);
                combined_effects.push(crate::effect::Effect::with_id(gate_id.0, last_effect));
                combined_effects.push(crate::effect::Effect::reflexive_trigger(
                    gate_id,
                    modal_gate.predicate,
                    vec![modal_effect],
                    Vec::new(),
                ));
            } else {
                combined_effects.push(modal_effect);
            }
        } else if modal_gate.remove_mode_only
            && try_merge_modal_into_remove_mode(
                &mut combined_effects,
                modal_effect.clone(),
                modal_gate.predicate.clone(),
                false,
            )
        {
        } else if let Some(last_effect) = combined_effects.pop() {
            let gate_id = crate::effect::EffectId(1_000_000_000);
            combined_effects.push(crate::effect::Effect::with_id(gate_id.0, last_effect));
            combined_effects.push(crate::effect::Effect::if_then(
                gate_id,
                modal_gate.predicate,
                vec![modal_effect],
            ));
        } else {
            combined_effects.push(modal_effect);
        }
    } else {
        combined_effects.push(modal_effect);
    }

    let modal_lowered = LoweredEffects {
        effects: combined_effects.clone(),
        choices: prefix_choices.clone(),
        exports: ReferenceExports::default(),
    };
    validate_iterated_player_bindings_in_lowered_effects(
        &modal_lowered,
        trigger
            .as_ref()
            .is_some_and(trigger_binds_player_reference_context),
        if trigger.is_some() {
            "triggered modal ability effects"
        } else if activated.is_some() {
            "activated modal ability effects"
        } else {
            "modal spell effects"
        },
    )?;

    if let Some(trigger) = trigger {
        let zones = crate::lower::base_trigger_functional_zones(&trigger);
        let mut ability = lower_parsed_ability(assemble_parsed_triggered_ability(
            trigger,
            Vec::new(),
            zones,
            intervening_if,
            None,
            ReferenceImports::default(),
        ))?;
        if let AbilityKind::Triggered(triggered) = &mut ability.kind {
            triggered.effects = combined_effects.clone();
            triggered.choices = prefix_choices;
            triggered.presentation_label = presentation_label;
        }
        builder = builder.with_ability(ability);
    } else if let Some(activated) = activated {
        let mana_cost =
            crate::lowering::cost_materialization::materialize_compiler_core_total_cost(
                &activated.mana_cost,
            )?;
        builder = builder.with_ability(Ability {
            kind: AbilityKind::Activated(crate::ability::ActivatedAbility {
                keyword: activated.keyword,
                mana_cost,
                effects: combined_effects.clone(),
                choices: prefix_choices,
                timing: activated.timing,
                is_loyalty_ability: activated.is_loyalty_ability,
                additional_restrictions: activated
                    .once_per_turn
                    .then(|| "Activate only once each turn.".to_string())
                    .into_iter()
                    .chain(activated.x_cant_be_zero.then(|| "X can't be 0.".to_string()))
                    .collect(),
                // The header recorded what the text restricted; binding it
                // happens here, where the runtime ability is built.
                activation_restrictions: activated
                    .activation_restrictions
                    .iter()
                    .map(crate::lowering_support::resolve_intervening_if_without_trigger)
                    .collect::<Result<Vec<_>, _>>()?,
                mana_output: None,
                activation_condition: None,
                mana_usage_restrictions: vec![],
            }),
            designations: Default::default(),
            functional_zones: activated.functional_zones,
        });
    } else if let Some(ref mut existing) = builder.spell_effect {
        existing.extend(combined_effects);
    } else {
        builder.spell_effect = Some(combined_effects);
    }

    Ok(builder)
}
