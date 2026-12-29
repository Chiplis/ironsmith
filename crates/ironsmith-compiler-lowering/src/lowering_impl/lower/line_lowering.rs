//! Mechanical materialization of normalized compiler line chunks.
//!
//! Every semantic choice is complete before this module runs.  Dispatch is
//! therefore exhaustive over typed variants and never inspects source text,
//! tokens, grammar, or previously materialized runtime effects.

use crate::ability::{Ability, AbilityKind};
use crate::cards::builders::{
    CardDefinitionBuilder, CardTextError, GiftTimingAst, KeywordAction, ParseAnnotations,
    PlayerAst, PredicateAst, StaticAbilityAst, TriggerFrequencyPredicateAst, TriggerSpec,
};
use crate::model::facts::{LineInfo, LineSemanticFacts};
use crate::target::{ChooseSpec, ObjectFilter, PlayerFilter};
use crate::zone::Zone;

use super::super::effect_pipeline::{
    NormalizedLineChunk, NormalizedParsedAbility, NormalizedPreparedAbility,
    PreparedEffectsForLowering, PreparedTriggeredEffectsForLowering,
};
use super::*;

pub(super) fn apply_line_ast(
    builder: CardDefinitionBuilder,
    state: &mut RewriteLoweredCardState,
    chunk: NormalizedLineChunk,
    _info: &LineInfo,
    semantic_facts: &LineSemanticFacts,
    _allow_unsupported: bool,
    _annotations: &mut ParseAnnotations,
) -> Result<CardDefinitionBuilder, CardTextError> {
    match chunk {
        NormalizedLineChunk::Abilities(actions) => {
            if matches!(
                semantic_facts.static_ability.presentation_label.as_ref(),
                Some(crate::ability::PresentationLabel::CaseSolved)
            ) {
                materialize_static_abilities(
                    builder, state,
                    actions.into_iter().map(StaticAbilityAst::KeywordAction).collect(),
                    semantic_facts,
                )
            } else {
                materialize_keyword_actions(builder, state, actions)
            }
        }
        NormalizedLineChunk::StaticAbility(ability) => {
            materialize_static_abilities(builder, state, vec![ability], semantic_facts)
        }
        NormalizedLineChunk::StaticAbilities(abilities) => {
            materialize_static_abilities(builder, state, abilities, semantic_facts)
        }
        NormalizedLineChunk::Ability(ability) => {
            materialize_ability(builder, ability, semantic_facts)
        }
        NormalizedLineChunk::Triggered {
            trigger,
            prepared,
            max_triggers_per_turn,
        } => materialize_triggered(
            builder,
            trigger,
            prepared,
            max_triggers_per_turn,
            semantic_facts,
        ),
        NormalizedLineChunk::Statement {
            effects_ast,
            prepared,
        } => materialize_statement(
            builder,
            state,
            effects_ast,
            prepared,
            &semantic_facts.statement,
        ),
        NormalizedLineChunk::AdditionalCost {
            effects_ast,
            prepared,
        } => materialize_additional_cost(builder, state, effects_ast, prepared),
        NormalizedLineChunk::OptionalCost(cost) => materialize_optional_cost(builder, cost),
        NormalizedLineChunk::GiftKeyword {
            cost,
            prepared,
            timing,
        } => materialize_gift(builder, cost, prepared, timing),
        NormalizedLineChunk::OptionalCostWithCastTrigger { cost, prepared } => {
            materialize_optional_cost_trigger(builder, cost, prepared)
        }
        NormalizedLineChunk::AdditionalCostChoice { options } => {
            materialize_additional_cost_choice(builder, state, options)
        }
        NormalizedLineChunk::AlternativeCastingMethod(method) => {
            materialize_alternative_cast(builder, method)
        }
    }
}

fn materialize_keyword_actions(
    mut builder: CardDefinitionBuilder,
    state: &mut RewriteLoweredCardState,
    actions: Vec<KeywordAction>,
) -> Result<CardDefinitionBuilder, CardTextError> {
    // Preserve that a comma-separated keyword list was authored on one
    // source line. This marker is inert at runtime; compiled-text rendering
    // consumes it to distinguish `Flying, soulbond` from two independently
    // authored keyword lines. Only install the marker when every action adds
    // exactly one ability. Cost/permission mechanics and deferred mechanics
    // such as backup or cipher do not have that adjacency guarantee.
    if keyword_actions_materialize_one_ability_each(&builder, &actions) {
        builder = builder.with_ability(Ability::static_ability(
            crate::static_abilities::StaticAbility::source_line_keyword_group(actions.len()),
        ));
    }
    for action in actions {
        match action {
            KeywordAction::Backup(amount) => state.pending_backups.push(PendingBackup {
                ability_boundary: builder.abilities.len(),
                amount, descriptive: false,
            }),
            KeywordAction::Cipher => state.pending_cipher = true,
            KeywordAction::CumulativeUpkeep { total_cost, .. } => {
                let payment =
                    crate::lowering::cost_materialization::lower_cumulative_upkeep_payment(&total_cost)?;
                builder = builder.cumulative_upkeep_effects(payment);
            }
            action => builder = builder.apply_keyword_action(action),
        }
    }
    Ok(builder)
}

fn keyword_actions_materialize_one_ability_each(
    builder: &CardDefinitionBuilder,
    actions: &[KeywordAction],
) -> bool {
    if actions.len() < 2
        || actions
            .iter()
            .any(|action| matches!(action, KeywordAction::Backup(_) | KeywordAction::Cipher | KeywordAction::CumulativeUpkeep { .. }))
    {
        return false;
    }

    let mut probe = builder.clone();
    for action in actions {
        let abilities_before = probe.abilities.len();
        probe = probe.apply_keyword_action(action.clone());
        if probe.abilities.len() != abilities_before + 1 {
            return false;
        }
    }
    true
}

#[cfg(test)]
mod source_line_keyword_group_tests {
    use super::*;

    fn marker_payloads(builder: &CardDefinitionBuilder) -> Vec<String> {
        builder
            .abilities
            .iter()
            .filter_map(|ability| {
                let AbilityKind::Static(static_ability) = &ability.kind else {
                    return None;
                };
                let debug = format!("{static_ability:#?}");
                debug.contains("SourceLineKeywordGroup").then_some(debug)
            })
            .collect()
    }

    #[test]
    fn grouped_keyword_actions_keep_source_line_provenance() {
        let builder = CardDefinitionBuilder::new(crate::ids::CardId::new(), "Keyword probe");
        let lowered = materialize_keyword_actions(
            builder,
            &mut RewriteLoweredCardState::default(),
            vec![KeywordAction::Flying, KeywordAction::Soulbond],
        )
        .expect("intrinsic keyword list should materialize");

        let markers = marker_payloads(&lowered);
        assert_eq!(markers.len(), 1, "{markers:#?}");
        assert!(markers[0].contains("keyword_count: 2"), "{markers:#?}");
    }

    #[test]
    fn nonability_keyword_action_does_not_claim_adjacent_ability_group() {
        let builder = CardDefinitionBuilder::new(crate::ids::CardId::new(), "Keyword probe");
        let lowered = materialize_keyword_actions(
            builder,
            &mut RewriteLoweredCardState::default(),
            vec![KeywordAction::Flying, KeywordAction::Fuse],
        )
        .expect("mixed keyword list should materialize");

        assert!(marker_payloads(&lowered).is_empty());
    }
}

fn materialize_static_abilities(
    mut builder: CardDefinitionBuilder,
    state: &mut RewriteLoweredCardState,
    abilities: Vec<StaticAbilityAst>,
    semantic_facts: &LineSemanticFacts,
) -> Result<CardDefinitionBuilder, CardTextError> {
    let case_solved = matches!(
        semantic_facts.static_ability.presentation_label.as_ref(),
        Some(crate::ability::PresentationLabel::CaseSolved)
    );
    let member_count = abilities
        .iter()
        .filter(|ability| {
            !matches!(
                ability,
                | StaticAbilityAst::AttachmentRestriction { .. }
                    | StaticAbilityAst::KeywordAction(KeywordAction::Fuse)
            )
        })
        .count();
    if member_count >= 2 {
        let mut marker =
            crate::static_abilities::StaticAbility::source_line_static_group(member_count);
        if let Some(label) = semantic_facts
            .static_ability
            .presentation_label
            .as_ref()
            .filter(|_| !case_solved)
            .and_then(crate::ability::PresentationLabel::display_prefix)
        {
            marker.label = format!(
                "{}{}",
                ironsmith_core::static_ability_model::EXPLICIT_STATIC_PRESENTATION_LABEL_PREFIX,
                label
            );
        }
        builder = builder.with_ability(Ability::static_ability(marker));
    }

    // "If X is 5 or more, this spell can't be countered and the damage can't
    // be prevented" (Banefire) is one spell-protection group that works
    // while the spell is on the stack; none of its members becomes a
    // resolution effect.
    let line_protects_this_spell = abilities.iter().any(|ability| {
        let inner = match ability {
            StaticAbilityAst::ConditionalStaticAbility { ability, .. }
            | StaticAbilityAst::LabeledConditionalStaticAbility { ability, .. } => ability.as_ref(),
            ability => ability,
        };
        matches!(
            inner,
            StaticAbilityAst::Static(model)
                if model.id == Some(ironsmith_core::StaticAbilityId::CantBeCountered)
        ) || matches!(
            inner,
            StaticAbilityAst::Static(model) if matches!(
                &model.payload,
                ironsmith_core::StaticAbilityPayload::RuleRestriction { restriction, additional_restrictions, .. }
                    if std::iter::once(restriction).chain(additional_restrictions)
                        .any(|restriction| matches!(restriction, crate::effect::Restriction::BeCountered(_)))
            )
        )
    });
    let mut lowered_abilities = Vec::with_capacity(member_count);
    let mut turn_surface_recorded = false;
    for ability in abilities {
        match ability {
            StaticAbilityAst::Static(ability)
                if matches!(ability.payload, ironsmith_core::StaticAbilityPayload::KeywordMarkerMechanic { mechanic: ironsmith_core::KeywordMarkerMechanic::RevealSharedTypesForEntryCounters { .. } }) => {
                let ironsmith_core::StaticAbilityPayload::KeywordMarkerMechanic { mechanic: ironsmith_core::KeywordMarkerMechanic::RevealSharedTypesForEntryCounters { amount } } = ability.payload else { unreachable!() };
                builder = builder.with_ability(crate::ability::Ability::static_ability(
                    crate::static_abilities::StaticAbility::as_enters_effect_program(
                        vec![crate::effect::Effect::new(crate::effects::AmplifyEffect { amount, descriptive: true })].into(),
                        "this creature", false, false, None,
                    ),
                ));
            }
            StaticAbilityAst::Static(ref ability)
                if matches!(ability.payload, ironsmith_core::StaticAbilityPayload::KeywordMarkerMechanic { mechanic: ironsmith_core::KeywordMarkerMechanic::LinkOnGraveyardArrival }) => {
                builder = builder.graveyard_arrival_link(true);
            }
            StaticAbilityAst::Static(ref ability)
                if matches!(ability.payload, ironsmith_core::StaticAbilityPayload::KeywordMarkerMechanic { mechanic: ironsmith_core::KeywordMarkerMechanic::EntryCountersAndFollowingAbilities { .. } }) => {
                let ironsmith_core::StaticAbilityPayload::KeywordMarkerMechanic { mechanic: ironsmith_core::KeywordMarkerMechanic::EntryCountersAndFollowingAbilities { amount } } = ability.payload else { unreachable!() };
                state.pending_backups.push(PendingBackup { ability_boundary: builder.abilities.len() + lowered_abilities.len(), amount, descriptive: true });
            }
                | StaticAbilityAst::AttachmentRestriction { .. }
            | StaticAbilityAst::KeywordAction(KeywordAction::Fuse) if case_solved => {
                return Err(CardTextError::ParseError(
                    "Solved static attachment/Fuse rule has no conditional owner".into(),
                ));
            }
            StaticAbilityAst::AttachmentRestriction { filter, display } => {
                builder = if display
                    .trim_start()
                    .to_ascii_lowercase()
                    .starts_with("enchant")
                {
                    builder.enchants(filter)
                } else {
                    builder.attachment_restriction(filter)
                };
            }
            StaticAbilityAst::KeywordAction(KeywordAction::Fuse) => {
                builder = builder.has_fuse();
            }
            // CR 702.49d: commander ninjutsu is an activated ability that
            // functions from the hand and the command zone, not a static
            // grant that only functions on the battlefield.
            StaticAbilityAst::KeywordAction(KeywordAction::CommanderNinjutsu(cost))
                if !case_solved =>
            {
                builder = builder.commander_ninjutsu(cost);
            }
            StaticAbilityAst::Static(ref ability)
                if builder.card_builder.card_types_ref().iter().any(|t| matches!(t, crate::types::CardType::Instant | crate::types::CardType::Sorcery))
                    && matches!(ability.payload, ironsmith_core::StaticAbilityPayload::KeywordMarkerMechanic { mechanic: ironsmith_core::KeywordMarkerMechanic::PermanentCountGrantsDesignation { .. } }) => {
                let ironsmith_core::StaticAbilityPayload::KeywordMarkerMechanic { mechanic: ironsmith_core::KeywordMarkerMechanic::PermanentCountGrantsDesignation { minimum, historic_only, enduring_story, tapped_only, ref named_designation, ref history_requirements } } = ability.payload else { unreachable!() };
                let mut effects = builder.spell_effect.take().unwrap_or_default();
                let mut designation = ironsmith_core::AscendEffect::designation_if_permanent_count(minimum, historic_only, enduring_story);
                designation.tapped_only = tapped_only;
                designation.named_designation = named_designation.clone();
                designation.history_requirements = history_requirements.clone();
                effects.push(crate::effect::Effect::new(designation));
                builder.spell_effect = Some(effects);
            }
            // "Creatures without flying can't block this turn" (Falter,
            // Festival, Shadow of Doubt): an instant or sorcery has no
            // battlefield life, so its rule restriction is a resolution effect
            // lasting for the turn (CR 611.2a), not a static ability. A
            // leading condition ("Ferocious — If you control a creature with
            // power 4 or greater, damage can't be prevented this turn") is
            // checked as the spell resolves. "This spell can't be countered"
            // stays a static that functions on the stack.
            ref ability
                if builder.card_builder.card_types_ref().iter().any(|t| matches!(t, crate::types::CardType::Instant | crate::types::CardType::Sorcery))
                    && !case_solved
                    && !line_protects_this_spell
                    && is_spell_rule_restriction_ast(ability) => {
                let lowered = lower_static_ability_ast(ability.clone())?;
                let Some((condition, restrictions)) = spell_rule_restriction_parts(&lowered.payload) else {
                    // An unexpected lowered shape keeps the static reading.
                    lowered_abilities.push(lowered);
                    continue;
                };
                let cants = restrictions
                    .into_iter()
                    .map(|restriction| {
                        crate::effect::Effect::new(crate::effects::CantEffect::new(
                            restriction,
                            crate::effect::Until::EndOfTurn,
                        ))
                    })
                    .collect::<Vec<_>>();
                let mut effects = builder.spell_effect.take().unwrap_or_default();
                match condition {
                    Some(condition) => effects.push(crate::effect::Effect::new(
                        crate::effects::ConditionalEffect::if_only(condition, cants),
                    )),
                    None => {
                        for cant in cants {
                            effects.push(cant);
                        }
                    }
                }
                builder.spell_effect = Some(effects);
            }
            ability => {
                let ability = lower_static_ability_ast(ability)?;
                let mut ability =
                    materialize_self_spell_cost_facts(ability, &semantic_facts.static_ability);
                if semantic_facts.static_ability.leading_as_long_as_your_turn
                    && !turn_surface_recorded
                {
                    ability.label = format!(
                        "{}{}",
                        ironsmith_core::static_ability_model::AS_LONG_AS_ITS_YOUR_TURN_STATIC_LABEL_PREFIX,
                        ability.label,
                    );
                    turn_surface_recorded = true;
                }
                // A lone static under an authored flavor/ability word ("Would
                // You Like A...? — Once each turn, you may play ...") keeps
                // the word as its presentation label; grouped members carry
                // it on the group marker instead.
                if member_count == 1
                    && !case_solved
                    && !turn_surface_recorded
                    && let Some(crate::ability::PresentationLabel::AbilityWord(word)) =
                        semantic_facts.static_ability.presentation_label.as_ref()
                    && !word.trim().is_empty()
                    && !ability.label.starts_with(
                        ironsmith_core::static_ability_model::EXPLICIT_STATIC_PRESENTATION_LABEL_PREFIX,
                    )
                    && matches!(
                        ability.payload,
                        ironsmith_core::StaticAbilityPayload::Grants(_)
                            // A rule restriction carries its own display in
                            // the payload ("Meet in Reverse — You draw cards
                            // from the bottom of your library", River Song).
                            | ironsmith_core::StaticAbilityPayload::RuleRestriction { .. }
                            // "Rulebreaker — A deck with this commander ..."
                            | ironsmith_core::StaticAbilityPayload::CommanderDeckAllowance { .. }
                    )
                {
                    ability.label = format!(
                        "{}{}",
                        ironsmith_core::static_ability_model::EXPLICIT_STATIC_PRESENTATION_LABEL_PREFIX,
                        word.trim()
                    );
                }
                if case_solved {
                    // Solved is executable designation scope, not a named
                    // choice and not a level-counter threshold. Preserve an
                    // existing inner condition rather than replacing it.
                    ability = ability.with_labeled_condition(
                        crate::ConditionExpr::SourceCaseSolved,
                        "Solved",
                    );
                }
                lowered_abilities.push(ability);
            }
        }
    }
    let shared_spell_protection =
        is_conditional_spell_counter_and_damage_prevention_group(&lowered_abilities);
    for ability in lowered_abilities {
        let mut materialized = materialize_static_zones(ability, &semantic_facts.static_ability);
        if shared_spell_protection {
            materialized = materialized.in_zones(spell_only_functional_zones());
        }
        builder = builder.with_ability(materialized);
    }
    Ok(builder)
}

/// A rule-restriction static, bare or under one leading condition.
fn is_spell_rule_restriction_ast(ability: &StaticAbilityAst) -> bool {
    match ability {
        StaticAbilityAst::Static(ability) => spell_rule_restriction_parts(&ability.payload)
            .is_some_and(|(condition, _)| condition.is_none()),
        StaticAbilityAst::ConditionalStaticAbility { ability, .. }
        | StaticAbilityAst::LabeledConditionalStaticAbility { ability, .. } => matches!(
            ability.as_ref(),
            StaticAbilityAst::Static(inner)
                if spell_rule_restriction_parts(&inner.payload)
                    .is_some_and(|(condition, _)| condition.is_none())
        ),
        _ => false,
    }
}

/// The restrictions of an instant's or sorcery's rule-restriction line, with
/// its optional leading condition. `None` for anything else, including
/// "this spell can't be countered" (a static on the stack).
fn spell_rule_restriction_parts<T, E, C, Cond, ICond: Clone>(
    payload: &ironsmith_core::StaticAbilityPayload<T, E, C, Cond, ICond>,
) -> Option<(Option<ICond>, Vec<crate::effect::Restriction>)> {
    let (condition, payload) = match payload {
        ironsmith_core::StaticAbilityPayload::Conditional { ability, condition, .. } => {
            (Some(condition.clone()), &ability.payload)
        }
        payload => (None, payload),
    };
    let ironsmith_core::StaticAbilityPayload::RuleRestriction {
        restriction,
        additional_restrictions,
        ..
    } = payload
    else {
        return None;
    };
    let restrictions = std::iter::once(restriction)
        .chain(additional_restrictions)
        .cloned()
        .collect::<Vec<_>>();
    restrictions
        .iter()
        .all(|restriction| !matches!(restriction,
            crate::effect::Restriction::BeCountered(_)
                // A source-filtered damage rule is an authored continuous
                // property (including text-addition lineage), not an implied
                // one-turn instruction merely because its card is a spell.
                // Explicitly temporary prohibitions already lower from their
                // own effect sentence with their authored duration.
                | crate::effect::Restriction::PreventDamageFrom { .. }
        ))
        .then_some((condition, restrictions))
}

fn spell_only_functional_zones() -> Vec<Zone> {
    vec![
        Zone::Hand,
        Zone::Stack,
        Zone::Graveyard,
        Zone::Exile,
        Zone::Library,
        Zone::Command,
    ]
}

/// Both halves of "this spell can't be countered and the damage can't be
/// prevented" are properties of the spell on the stack. The generic
/// uncounterable leaf already carries spell-only zones, while the generic
/// rule-restriction leaf defaults to the battlefield. Source-line provenance,
/// an identical typed condition, and the exact complementary payloads prove
/// when the restriction belongs to the same spell-protection clause.
fn is_conditional_spell_counter_and_damage_prevention_group(
    abilities: &[crate::static_abilities::StaticAbility],
) -> bool {
    let [first, second] = abilities else {
        return false;
    };
    fn unwrap_conditional(
        ability: &crate::static_abilities::StaticAbility,
    ) -> Option<(
        &crate::static_abilities::StaticAbility,
        &crate::ConditionExpr,
    )> {
        let ironsmith_core::StaticAbilityPayload::Conditional { ability, condition, .. } =
            &ability.payload
        else {
            return None;
        };
        Some((ability.as_ref(), condition))
    }
    let Some((first, first_condition)) = unwrap_conditional(first) else {
        return false;
    };
    let Some((second, second_condition)) = unwrap_conditional(second) else {
        return false;
    };
    if first_condition != second_condition {
        return false;
    }
    let is_uncounterable = |ability: &crate::static_abilities::StaticAbility| {
        ability.id == Some(crate::static_abilities::StaticAbilityId::CantBeCountered)
    };
    let is_unpreventable = |ability: &crate::static_abilities::StaticAbility| {
        matches!(
            &ability.payload,
            ironsmith_core::StaticAbilityPayload::RuleRestriction {
                restriction: crate::effect::Restriction::PreventDamage,
                additional_restrictions,
                ..
            } if additional_restrictions.is_empty()
        )
    };
    (is_uncounterable(first) && is_unpreventable(second))
        || (is_uncounterable(second) && is_unpreventable(first))
}

fn materialize_self_spell_cost_facts(
    ability: crate::static_abilities::StaticAbility,
    facts: &crate::model::facts::StaticLineSemanticFacts,
) -> crate::static_abilities::StaticAbility {
    let Some(parsed_surface) = facts.this_spell_cost else {
        return ability;
    };

    match &ability.payload {
        ironsmith_core::StaticAbilityPayload::CostReduction(reduction) => {
            let mut amount = reduction.amount.clone();
            if let Some(cap) = parsed_surface.reduction_cap {
                amount = crate::effect::Value::Min(
                    Box::new(amount),
                    Box::new(crate::effect::Value::Fixed(cap)),
                );
            }
            crate::static_abilities::StaticAbility::new(
                crate::static_abilities::ThisSpellCostReduction::new(
                    amount,
                    crate::static_abilities::ThisSpellCostCondition::Always,
                ),
            )
        }
        ironsmith_core::StaticAbilityPayload::CostReductionManaCost(reduction) => {
            crate::static_abilities::StaticAbility::new(
                crate::static_abilities::ThisSpellCostReductionManaCost::new(
                    reduction.cost.clone(),
                    crate::static_abilities::ThisSpellCostCondition::Always,
                )
                .with_colored_only(reduction.colored_only),
            )
        }
        _ => ability,
    }
}

fn materialize_static_zones(
    ability: crate::static_abilities::StaticAbility,
    facts: &crate::model::facts::StaticLineSemanticFacts,
) -> Ability {
    let mut materialized = Ability::static_ability(ability.clone());
    // The typed outer action owns its availability zone. Nested instructions
    // may grant casting from another zone without relocating this action.
    if let ironsmith_core::StaticAbilityPayload::IntrinsicImmediateAction { source_zone, .. } =
        &ability.payload
    {
        return materialized.in_zones(vec![*source_zone]);
    }
    if uses_spell_only_functional_zones(&ability) {
        materialized = materialized.in_zones(spell_only_functional_zones());
    }
    if uses_referenced_ability_functional_zones(&ability, facts.references_this_ability_cost) {
        materialized = materialized.in_zones(vec![
            Zone::Battlefield,
            Zone::Hand,
            Zone::Stack,
            Zone::Graveyard,
            Zone::Exile,
            Zone::Library,
            Zone::Command,
        ]);
    }
    if let Some(zones) = &facts.explicit_functional_zones {
        materialized = materialized.in_zones(zones.clone());
    }
    materialized
}

fn materialize_ability(
    builder: CardDefinitionBuilder,
    ability: NormalizedParsedAbility,
    semantic_facts: &LineSemanticFacts,
) -> Result<CardDefinitionBuilder, CardTextError> {
    let mut ability = lower_prepared_ability(ability)?;
    super::finalization_support::preserve_triggered_source_zone_alternatives(&mut ability);
    super::finalization_support::mark_trigger_only_intervening_if(
        &mut ability,
        semantic_facts
            .triggered_ability
            .intervening_if_checked_only_on_trigger,
    );
    preserve_ability_self_replacement_surface(&mut ability, &semantic_facts.statement);
    preserve_triggered_leading_unless_surface(
        &mut ability,
        semantic_facts.triggered_ability.leading_unless_surface,
    );
    apply_ability_stack_rules(&mut ability, semantic_facts);
    attach_materialized_ability(builder, ability)
}

fn materialize_triggered(
    builder: CardDefinitionBuilder,
    trigger: TriggerSpec,
    prepared: PreparedTriggeredEffectsForLowering,
    max_triggers_per_turn: Option<u32>,
    semantic_facts: &LineSemanticFacts,
) -> Result<CardDefinitionBuilder, CardTextError> {
    let ability = materialize_triggered_ability(trigger, prepared, max_triggers_per_turn, semantic_facts)?;
    attach_materialized_ability(builder, ability)
}

fn attach_materialized_ability(
    builder: CardDefinitionBuilder,
    ability: Ability,
) -> Result<CardDefinitionBuilder, CardTextError> {
    // On an instant or sorcery this combat trigger is created by spell
    // resolution and can fire once per unblocked attacker in this combat.
    if builder.card_builder.card_types_ref().iter().any(|kind|
        matches!(kind, crate::types::CardType::Instant | crate::types::CardType::Sorcery))
        && let AbilityKind::Triggered(triggered) = &ability.kind
        && let ironsmith_core::TriggerKind::AttacksAndIsntBlocked { filter } = &triggered.trigger.kind
        && triggered.intervening_if.is_none()
    {
        let mut builder = builder;
        let delayed = crate::effects::ScheduleDelayedTriggerEffect::new(
            ironsmith_core::DelayedTriggerSpec::AttacksAndIsntBlocked(filter.clone()),
            triggered.effects.all_effects_owned(), false, triggered.choices.clone(), PlayerFilter::You,
        ).until_end_of_combat();
        builder.spell_effect.get_or_insert_with(Default::default)
            .push(crate::effect::Effect::new(delayed));
        return Ok(builder);
    }
    Ok(builder.with_ability(ability))
}

/// Lower one complete triggered occurrence independently of where it is held.
/// Level ranges store this occurrence in their existing source-filtered carrier.
pub(super) fn materialize_triggered_ability(
    trigger: TriggerSpec,
    prepared: PreparedTriggeredEffectsForLowering,
    max_triggers_per_turn: Option<u32>,
    semantic_facts: &LineSemanticFacts,
) -> Result<Ability, CardTextError> {
    let functional_zones = derive_triggered_ability_functional_zones_from_facts(
        &trigger,
        &semantic_facts.triggered_ability.functional_zones,
    );
    let intervening_if = trigger_frequency_condition(
        max_triggers_per_turn,
        &semantic_facts.triggered_ability.frequency,
    );
    let parsed = assemble_parsed_triggered_ability(
        trigger.clone(),
        Vec::new(),
        functional_zones,
        intervening_if,
        semantic_facts.triggered_ability.presentation_label.as_ref(),
        prepared.prepared.imports.clone(),
    );
    let mut parsed = lower_prepared_ability(NormalizedParsedAbility {
        parsed,
        prepared: Some(NormalizedPreparedAbility::Triggered { trigger, prepared }),
    })?;
    super::finalization_support::preserve_triggered_source_zone_alternatives(&mut parsed);
    super::finalization_support::mark_trigger_only_intervening_if(
        &mut parsed,
        semantic_facts
            .triggered_ability
            .intervening_if_checked_only_on_trigger,
    );
    preserve_ability_self_replacement_surface(&mut parsed, &semantic_facts.statement);
    preserve_triggered_leading_unless_surface(
        &mut parsed,
        semantic_facts.triggered_ability.leading_unless_surface,
    );
    apply_ability_stack_rules(&mut parsed, semantic_facts);
    Ok(parsed)
}

fn apply_ability_stack_rules(ability: &mut Ability, facts: &LineSemanticFacts) {
    if let AbilityKind::Triggered(triggered) = &mut ability.kind { triggered.effects.champion = facts.triggered_ability.champion; }
    if !facts.ability_cant_be_countered { return; }
    match &mut ability.kind {
        AbilityKind::Triggered(triggered) => triggered.effects.ability_cant_be_countered = true,
        AbilityKind::Activated(activated) => activated.effects.ability_cant_be_countered = true,
        AbilityKind::Static(_) => {},
    }
}

/// The leading/trailing `unless` distinction is line-level punctuation
/// provenance collected before the trigger header is removed. Apply it only
/// when lowering produced exactly one direct payment wrapper in the trigger
/// body; an ambiguous or nested program retains its ordinary typed surface.
fn preserve_triggered_leading_unless_surface(ability: &mut Ability, leading_surface: bool) {
    if !leading_surface {
        return;
    }
    let AbilityKind::Triggered(triggered) = &mut ability.kind else {
        return;
    };
    let matches =
        triggered
            .effects
            .segments
            .iter()
            .enumerate()
            .flat_map(|(segment_index, segment)| {
                segment.default_effects.iter().enumerate().filter_map(
                    move |(effect_index, effect)| {
                        effect
                        .downcast_ref::<crate::effects::UnlessPaysEffect<crate::effect::Effect>>()
                        .map(|_| (segment_index, effect_index))
                    },
                )
            })
            .collect::<Vec<_>>();
    let [(segment_index, effect_index)] = matches.as_slice() else {
        return;
    };
    let effect = &triggered.effects.segments[*segment_index].default_effects[*effect_index];
    let mut unless = effect
        .downcast_ref::<crate::effects::UnlessPaysEffect<crate::effect::Effect>>()
        .expect("the unique payment wrapper was just identified")
        .clone();
    unless.leading_surface = true;
    triggered.effects.segments[*segment_index].default_effects[*effect_index] =
        crate::effect::Effect::new(unless);
}

/// The frequency limit the line stated, as a predicate.
///
/// The limit is a fact the front end read off the text, so it travels as a
/// predicate and is bound to a condition by the resolver like any other.
fn trigger_frequency_condition(
    maximum: Option<u32>,
    facts: &crate::model::facts::TriggerFrequencyFacts,
) -> Option<PredicateAst> {
    if let Some(limit) = facts.max_triggers_per_object {
        return Some(PredicateAst::TriggerFrequency(TriggerFrequencyPredicateAst::MaxTriggersPerObject(limit)));
    }
    maximum.map(|limit| {
        PredicateAst::TriggerFrequency(
            if limit == 1 && facts.first_time_each_or_this_turn && facts.becomes_crewed {
                TriggerFrequencyPredicateAst::SourceFirstCrewedThisTurn
            } else if limit == 1 && facts.first_time_each_or_this_turn {
                TriggerFrequencyPredicateAst::FirstTimeThisTurn
            } else if facts.do_this_limit_each_turn.is_some() {
                TriggerFrequencyPredicateAst::DoThisMaxTimesEachTurn(limit)
            } else {
                TriggerFrequencyPredicateAst::MaxTimesEachTurn(limit)
            },
        )
    })
}

fn is_nested_anaphoric_target_condition(effect: &crate::cards::builders::EffectAst) -> bool {
    let crate::cards::builders::EffectAst::ControlFlow(control) = effect else {
        return false;
    };
    let crate::model::control_flow::ControlFlowNodeAst::Condition {
        condition,
        consequence_program,
        alternative_program: None,
        reflexive: false,
    } = &control.node
    else {
        return false;
    };
    if condition.position != crate::model::control_flow::ConditionPositionAst::Postcondition
        || !matches!(
            &condition.predicate,
            crate::model::control_flow::ControlPredicateAst::State(
                crate::cards::builders::PredicateAst::ItMatches(_)
            )
        )
    {
        return false;
    }
    let Some(program) = control.program(*consequence_program) else {
        return false;
    };
    effects_reference_tag_in_object_position(
        &program.effects,
        crate::tag::CompilerReferenceTag::It.as_str(),
    )
}

fn count_nested_anaphoric_target_conditions(
    effects: &[crate::cards::builders::EffectAst],
) -> usize {
    effects
        .iter()
        .map(|effect| {
            let mut count = usize::from(is_nested_anaphoric_target_condition(effect));
            crate::model::visit::for_each_nested_effects(effect, true, |nested| {
                count += count_nested_anaphoric_target_conditions(nested);
            });
            count
        })
        .sum()
}

/// A separately authored self-replacement line can contain two postconditions:
/// the final `instead if` gate and an earlier `if it ...` qualification on the
/// replacement action. Reference preparation must bind that earlier pronoun
/// to the action's authored `that ...` target, not to the spell source. Only a
/// unique nested `ItMatches` whose own consequence consumes the `__it__` tag
/// in target position satisfies this typed relationship.
fn has_unique_cross_line_self_replacement_target_condition(
    prepared: &PreparedEffectsForLowering,
    facts: &crate::model::facts::StatementLineSemanticFacts,
) -> bool {
    if facts.instead_followup.semantics != crate::cards::builders::InsteadSemantics::SelfReplacement
        || facts.trailing_instead_if_predicate.is_none()
    {
        return false;
    }
    prepared
        .annotated
        .effects
        .iter()
        .map(|annotated| {
            count_nested_anaphoric_target_conditions(std::slice::from_ref(&annotated.effect))
        })
        .sum::<usize>()
        == 1
}

fn materialize_statement(
    mut builder: CardDefinitionBuilder,
    state: &mut RewriteLoweredCardState,
    effects_ast: Vec<crate::cards::builders::EffectAst>,
    prepared: PreparedEffectsForLowering,
    statement_facts: &crate::model::facts::StatementLineSemanticFacts,
) -> Result<CardDefinitionBuilder, CardTextError> {
    if effects_ast.is_empty() {
        return Err(CardTextError::InvariantViolation(
            "normalized statement contains no effects".to_string(),
        ));
    }
    let link_cross_line_target_condition =
        has_unique_cross_line_self_replacement_target_condition(&prepared, statement_facts);
    let mut lowered = lower_prepared_statement_effects(&prepared)?;
    preserve_single_statement_self_replacement_surface(&mut lowered.effects, statement_facts);
    attach_statement_conditional_presentation_label(&mut lowered.effects, statement_facts);
    fuse_repeatable_mana_payment_prevention_until_end_of_turn(
        &mut lowered.effects,
        has_leading_duration_instant_speed_payment_window(&effects_ast, false),
    );
    validate_iterated_player_bindings_in_lowered_effects(&lowered, false, "spell text effects")?;
    state.latest_spell_exports = lowered.exports;
    if let Some(as_enters) = &statement_facts.as_enters_effect_program {
        let static_ability = if as_enters.turns_face_up_only {
            crate::static_abilities::StaticAbility::as_turns_face_up_effect_program(
                lowered.effects,
                as_enters.subject.clone(),
                statement_facts.presentation_label.clone(),
            )
        } else {
            let ability = crate::static_abilities::StaticAbility::as_enters_effect_program(
                lowered.effects,
                as_enters.subject.clone(),
                as_enters.also_turns_face_up,
                as_enters.uses_enters_with_counter_surface,
                statement_facts.presentation_label.clone(),
            );
            if as_enters.entry_instead_surface {
                ability.with_entry_instead_surface()
            } else {
                ability
            }
        };
        return Ok(builder.with_ability(Ability::static_ability(static_ability)));
    }
    if let Some(as_transforms) = &statement_facts.as_transforms_effect_program {
        let static_ability = crate::static_abilities::StaticAbility::as_transforms_effect_program(
            lowered.effects,
            as_transforms.subject.clone(),
            as_transforms.destination.clone(),
            statement_facts.presentation_label.clone(),
        );
        return Ok(builder.with_ability(Ability::static_ability(static_ability)));
    }
    if attach_cross_line_self_replacement(
        builder.spell_effect.as_mut(),
        &lowered.effects,
        statement_facts,
        link_cross_line_target_condition,
    ) {
        return Ok(builder);
    }
    if let Some(existing) = builder.spell_effect.as_mut() {
        if let Some(first_segment) = lowered.effects.segments.first_mut() {
            first_segment.starts_new_source_line = true;
        }
        existing.extend(lowered.effects);
        // "Return target creature card ... to the battlefield. If {G} was
        // spent to cast this spell, that creature enters with an additional
        // +1/+1 counter on it." (Vigor Mortis): an authored entry-time
        // counter statement fuses into the previous statement's move. Only
        // counters typed as entry-time cross the boundary.
        let mut fused = crate::resolution::ResolutionProgram::new(existing.segments.clone());
        crate::battlefield_entry_counter_fusion::fuse_program(&mut fused);
        let effect_count = |program: &crate::resolution::ResolutionProgram| {
            program
                .segments
                .iter()
                .map(|segment| segment.default_effects.len())
                .sum::<usize>()
        };
        if effect_count(&fused) < effect_count(&*existing) {
            existing.replace_segments(fused.segments);
        }
    } else {
        builder.spell_effect = Some(lowered.effects);
    }
    Ok(builder)
}

/// "Fateful hour — If you have 5 or less life, you can't lose life this turn,
/// ..." (Courageous Resolve): a statement that is exactly one leading-if
/// conditional instruction keeps its authored ability word on that
/// instruction. Presentation only; the conditional's semantics are unchanged.
fn attach_statement_conditional_presentation_label(
    program: &mut crate::resolution::ResolutionProgram,
    facts: &crate::model::facts::StatementLineSemanticFacts,
) {
    let Some(label @ crate::ability::PresentationLabel::AbilityWord(_)) =
        facts.presentation_label.clone()
    else {
        return;
    };
    let [segment] = program.segments.as_mut_slice() else {
        return;
    };
    if !segment.self_replacements.is_empty() {
        return;
    }
    let [effect] = segment.default_effects.as_mut_slice() else {
        return;
    };
    let Some(conditional) = effect.downcast_ref::<crate::effects::ConditionalEffect>() else {
        return;
    };
    if conditional.surface != ironsmith_core::ConditionalSurface::LeadingIf
        || conditional.presentation_label.is_some()
    {
        return;
    }
    let labeled = conditional.clone().with_presentation_label(Some(label));
    *effect = crate::effect::Effect::new(labeled);
}

/// A self replacement parsed inside one statement is materialized before the
/// line-level presentation facts are applied. Reattach an authored leading
/// `instead` only when the statement produced exactly one replacement branch;
/// with multiple branches the single line-level bit cannot identify an owner.
fn preserve_single_statement_self_replacement_surface(
    program: &mut crate::resolution::ResolutionProgram,
    facts: &crate::model::facts::StatementLineSemanticFacts,
) {
    if !facts.instead_followup.leading_instead_surface
        && facts.presentation_label.is_none()
        && facts.trailing_instead_if_predicate.is_none()
        && !facts.replacement_starts_new_source_line
    {
        return;
    }
    let branch_count = program
        .segments
        .iter()
        .map(|segment| segment.self_replacements.len())
        .sum::<usize>();
    if branch_count != 1 {
        return;
    }
    let branch = program
        .segments
        .iter_mut()
        .find_map(|segment| segment.self_replacements.first_mut())
        .expect("one replacement branch was counted");
    branch.starts_new_source_line |= facts.replacement_starts_new_source_line;
    branch.leading_instead_surface |= facts.instead_followup.leading_instead_surface;
    branch.repeated_duration_surface |= facts.instead_followup.repeated_duration_surface;
    branch.condition_after_replacement |= facts.trailing_instead_if_predicate.is_some();
    if branch.presentation_label.is_none() {
        branch.presentation_label = facts.presentation_label.clone();
    }
}

fn preserve_ability_self_replacement_surface(
    ability: &mut Ability,
    facts: &crate::model::facts::StatementLineSemanticFacts,
) {
    match &mut ability.kind {
        AbilityKind::Activated(activated) => {
            preserve_single_statement_self_replacement_surface(&mut activated.effects, facts);
        }
        AbilityKind::Triggered(triggered) => {
            preserve_single_statement_self_replacement_surface(&mut triggered.effects, facts);
        }
        _ => {}
    }
}

fn is_exact_permanent_or_player_object_filter(filter: &ObjectFilter) -> bool {
    if filter == &ObjectFilter::permanent() {
        return true;
    }
    if filter.zone != Some(Zone::Battlefield)
        || filter.card_types != ObjectFilter::permanent_card().card_types
    {
        return false;
    }
    let mut remainder = filter.clone();
    remainder.zone = None;
    remainder.card_types.clear();
    remainder == ObjectFilter::default()
}

/// Whether the statement's AST offers a payment as an instant-speed window
/// ("you may pay {1} any time you could cast an instant", read by the
/// payment grammar) under an authored leading duration ("Until end of
/// turn, ..."): the typed grammar fact that the repeatable special action
/// below materializes.
fn has_leading_duration_instant_speed_payment_window(
    effects: &[crate::cards::builders::EffectAst],
    under_leading_duration: bool,
) -> bool {
    use crate::cards::builders::{EffectAst, ManaActionAst, SubjectVerbActionAst};
    effects.iter().any(|effect| {
        if under_leading_duration
            && let EffectAst::SubjectVerb(subject_verb) = effect
            && matches!(
                subject_verb.action,
                SubjectVerbActionAst::Mana(ManaActionAst::PayMana {
                    instant_speed_window: true,
                    ..
                })
            )
        {
            return true;
        }
        // "Until end of turn, ...": a leading end-of-turn control-flow scope
        // (or the coordinated leading-duration wrapper) over the payment.
        let under = under_leading_duration
            || matches!(effect, EffectAst::Coordinated { leading_duration: true, .. })
            || matches!(effect, EffectAst::ControlFlow(control) if matches!(
                control.node,
                crate::model::control_flow::ControlFlowNodeAst::Duration {
                    duration: crate::model::control_flow::CompilerDurationAst::UntilEndOfTurn,
                    ..
                }
            ));
        let mut found = false;
        crate::model::visit::for_each_nested_effects(effect, true, |nested| {
            found |= has_leading_duration_instant_speed_payment_window(nested, under);
        });
        found
    })
}

/// Materialize the grammar-proven duration/timing surface as a persistent
/// repeatable special action. Every executable detail remains constrained by
/// the typed resolution program.
fn fuse_repeatable_mana_payment_prevention_until_end_of_turn(
    program: &mut crate::resolution::ResolutionProgram,
    grammar_proven_surface: bool,
) -> bool {
    if !grammar_proven_surface {
        return false;
    }
    let [initial_segment, payment_segment, followup_segment] = program.segments.as_slice() else {
        return false;
    };
    if [initial_segment, payment_segment, followup_segment]
        .iter()
        .any(|segment| !segment.self_replacements.is_empty())
    {
        return false;
    }
    let initial_effect = match initial_segment.default_effects.as_slice() {
        [initial_effect] => initial_effect,
        [target_only, initial_effect] => {
            let Some(target_only) = target_only.downcast_ref::<crate::effects::TargetOnlyEffect>()
            else {
                return false;
            };
            if !matches!(target_only.target.unhinted(), ChooseSpec::AnyTarget)
                || target_only.chooser.is_some()
                || target_only.explicit_declaration
            {
                return false;
            }
            initial_effect
        }
        _ => return false,
    };
    let initial_tagged = initial_effect.downcast_ref::<crate::effects::TaggedEffect>();
    let initial_body = initial_tagged.map_or(initial_effect, |tagged| tagged.effect.as_ref());
    let Some(initial_prevention) =
        initial_body.downcast_ref::<crate::effects::PreventDamageEffect>()
    else {
        return false;
    };
    if !matches!(initial_prevention.target.unhinted(), ChooseSpec::AnyTarget)
        || initial_prevention.until != crate::effect::Until::EndOfTurn
        || initial_prevention.damage_filter != ironsmith_core::DamageFilter::all()
        || !initial_prevention.follow_up_effects.is_empty()
        || initial_prevention.source_of_your_choice
        || initial_prevention.protect_you_and_permanents_you_control
        || initial_prevention.protect_all
    {
        return false;
    }

    let [payment_effect] = payment_segment.default_effects.as_slice() else {
        return false;
    };
    let Some(with_id) = payment_effect.downcast_ref::<crate::effects::WithIdEffect>() else {
        return false;
    };
    // The authored leading duration is presentation provenance, not an
    // executable loop.  The generic sequence lowering retains it around the
    // one optional payment, so unwrap that exact one-child shell before
    // recognizing the repeatable special action.
    let payment_body = with_id
        .effect
        .downcast_ref::<crate::effects::SequenceEffect>()
        .filter(|sequence| {
            sequence.surface == ironsmith_core::SequenceSurface::CoordinatedLeadingDuration
                && sequence.result_label.is_none()
                && sequence.effects.len() == 1
        })
        .map_or(with_id.effect.as_ref(), |sequence| &sequence.effects[0]);
    let Some(may) = payment_body.downcast_ref::<crate::effects::MayEffect<crate::effect::Effect>>()
    else {
        return false;
    };
    let [payment] = may.effects.as_slice() else {
        return false;
    };
    let Some(pay_mana) = payment.downcast_ref::<crate::effects::PayManaEffect>() else {
        return false;
    };
    if may.decider != Some(PlayerFilter::You)
        || !matches!(
            pay_mana.player.unhinted(),
            ChooseSpec::Player(PlayerFilter::You)
        )
        || pay_mana.x_value.is_some()
        || pay_mana.x_maximum.is_some()
    {
        return false;
    }

    let [followup_effect] = followup_segment.default_effects.as_slice() else {
        return false;
    };
    let Some(if_effect) = followup_effect.downcast_ref::<crate::effects::IfEffect>() else {
        return false;
    };
    if if_effect.condition != with_id.id
        || if_effect.predicate != crate::effect::EffectPredicate::Happened
        || !if_effect.else_.is_empty()
    {
        return false;
    }
    let [prevention_effect] = if_effect.then.as_slice() else {
        return false;
    };
    let prevention_effect = prevention_effect
        .downcast_ref::<crate::effects::TaggedEffect>()
        .map_or(prevention_effect, |tagged| tagged.effect.as_ref());
    let Some(prevention) = prevention_effect.downcast_ref::<crate::effects::PreventDamageEffect>()
    else {
        return false;
    };
    if prevention.amount.unhinted() != &crate::effect::Value::Fixed(1)
        || prevention.until != crate::effect::Until::EndOfTurn
        || !(matches!(
            prevention.target.unhinted(),
            ChooseSpec::ObjectOrPlayer(object, PlayerFilter::Any)
                if is_exact_permanent_or_player_object_filter(object)
        ) || initial_tagged.is_some_and(|initial| {
            matches!(prevention.target.base(), ChooseSpec::Tagged(tag) if tag == &initial.tag)
        }))
        || !prevention.follow_up_effects.is_empty()
        || prevention.damage_filter != ironsmith_core::DamageFilter::all()
        || prevention.source_of_your_choice
        || prevention.protect_you_and_permanents_you_control
        || prevention.protect_all
    {
        return false;
    }

    let mut same_target_prevention = prevention.clone();
    same_target_prevention.target = ChooseSpec::AnyTarget;
    let grant = crate::effect::Effect::new(
        crate::effects::GrantRepeatableManaPaymentActionUntilEndOfTurnEffect::new(
            PlayerFilter::You,
            pay_mana.cost.clone(),
            vec![crate::effect::Effect::new(same_target_prevention)],
        ),
    );
    let starts_new_source_line = payment_segment.starts_new_source_line;
    program.segments[1] = crate::resolution::ResolutionSegment {
        ability_designations: Default::default(),
        default_effects: vec![grant],
        self_replacements: Vec::new(),
        starts_new_source_line,
    };
    program.segments.truncate(2);
    *program = crate::resolution::ResolutionProgram::new(program.segments.clone());
    true
}

fn tagged_damage_target(
    effect: &crate::effect::Effect,
) -> Option<(&crate::TagKey, &crate::effects::DealDamageEffect)> {
    let effect = effect
        .downcast_ref::<crate::effects::WithIdEffect>()
        .map_or(effect, |with_id| with_id.effect.as_ref());
    let tagged = effect.downcast_ref::<crate::effects::TaggedEffect>()?;
    let damage = tagged
        .effect
        .downcast_ref::<crate::effects::DealDamageEffect>()?;
    Some((&tagged.tag, damage))
}

fn damage_target(effect: &crate::effect::Effect) -> Option<&ChooseSpec> {
    let effect = effect
        .downcast_ref::<crate::effects::WithIdEffect>()
        .map_or(effect, |with_id| with_id.effect.as_ref());
    let effect = effect
        .downcast_ref::<crate::effects::TaggedEffect>()
        .map_or(effect, |tagged| tagged.effect.as_ref());
    effect
        .downcast_ref::<crate::effects::DealDamageEffect>()
        .map(|damage| &damage.target)
}

fn redirect_damage_effect(
    effect: &crate::effect::Effect,
    target: ChooseSpec,
) -> Option<crate::effect::Effect> {
    if let Some(with_id) = effect.downcast_ref::<crate::effects::WithIdEffect>() {
        let mut with_id = with_id.clone();
        with_id.effect = Box::new(redirect_damage_effect(with_id.effect.as_ref(), target)?);
        return Some(crate::effect::Effect::new(with_id));
    }
    if let Some(tagged) = effect.downcast_ref::<crate::effects::TaggedEffect>() {
        let mut tagged = tagged.clone();
        tagged.effect = Box::new(redirect_damage_effect(tagged.effect.as_ref(), target)?);
        return Some(crate::effect::Effect::new(tagged));
    }
    let mut damage = effect
        .downcast_ref::<crate::effects::DealDamageEffect>()?
        .clone();
    damage.target = target;
    Some(crate::effect::Effect::new(damage))
}

fn redirect_coordinated_damage_replacement(
    default_effect: &crate::effect::Effect,
    replacement_effects: &[crate::effect::Effect],
) -> Option<Vec<crate::effect::Effect>> {
    let default_root = default_effect
        .downcast_ref::<crate::effects::WithIdEffect>()
        .map_or(default_effect, |with_id| with_id.effect.as_ref());
    let default_sequence = default_root.downcast_ref::<crate::effects::SequenceEffect>()?;
    let [replacement_root] = replacement_effects else {
        return None;
    };
    let replacement_inner = replacement_root
        .downcast_ref::<crate::effects::WithIdEffect>()
        .map_or(replacement_root, |with_id| with_id.effect.as_ref());
    let replacement_sequence =
        replacement_inner.downcast_ref::<crate::effects::SequenceEffect>()?;
    if default_sequence.effects.len() != replacement_sequence.effects.len()
        || default_sequence.effects.len() < 2
    {
        return None;
    }

    let effects = default_sequence
        .effects
        .iter()
        .zip(&replacement_sequence.effects)
        .map(|(default, replacement)| {
            redirect_damage_effect(replacement, damage_target(default)?.clone())
        })
        .collect::<Option<Vec<_>>>()?;
    let mut sequence = replacement_sequence.clone();
    sequence.effects = effects;
    let sequence = crate::effect::Effect::new(sequence);
    if let Some(with_id) = replacement_root.downcast_ref::<crate::effects::WithIdEffect>() {
        let mut with_id = with_id.clone();
        with_id.effect = Box::new(sequence);
        Some(vec![crate::effect::Effect::new(with_id)])
    } else {
        Some(vec![sequence])
    }
}

fn redirect_amount_replacement(
    default_effect: &crate::effect::Effect,
    replacement_effects: &[crate::effect::Effect],
    previous_mixed_damage_recipients: bool,
) -> Option<Vec<crate::effect::Effect>> {
    if let Some(replacement) =
        redirect_coordinated_damage_replacement(default_effect, replacement_effects)
    {
        return Some(replacement);
    }
    let (default_tag, default_damage) = tagged_damage_target(default_effect)?;
    if previous_mixed_damage_recipients
        && let [replacement] = replacement_effects
        && let Some(each) = replacement.downcast_ref::<crate::effects::ForEachObject>()
        && each.filter
            == ObjectFilter::permanent_card()
                .in_zone(Zone::Battlefield)
                .match_tagged(
                    default_tag.clone(),
                    crate::target::TaggedOpbjectRelation::IsTaggedObject,
                )
        && let [damage] = each.effects.as_slice()
        && damage_target(damage).is_some_and(|target| matches!(target.base(), ChooseSpec::Iterated))
    {
        // This typed mixed reference denotes the original target declaration,
        // including player targets. The replaced damage does not run first to
        // produce an object-only result set for a later iteration.
        return Some(vec![redirect_damage_effect(
            damage,
            default_damage.target.clone(),
        )?]);
    }
    let (declared_target, replacement) = match replacement_effects {
        [target_only, replacement] => (
            Some(
                &target_only
                    .downcast_ref::<crate::effects::TargetOnlyEffect>()?
                    .target,
            ),
            replacement,
        ),
        [replacement] => (None, replacement),
        _ => return None,
    };

    if declared_target.is_none()
        && let Some(replacement) =
            redirect_damage_effect(replacement, default_damage.target.clone())
    {
        return Some(vec![replacement]);
    }

    if let Some(with_source) = replacement.downcast_ref::<crate::effects::ExecuteWithSourceEffect>()
        && matches!(with_source.source.base(), ChooseSpec::Tagged(tag) if tag == default_tag)
        && let Some(replacement_damage) = with_source
            .effect
            .downcast_ref::<crate::effects::DealDamageEffect>()
        && declared_target.is_none_or(|target| target == &replacement_damage.target)
    {
        let mut replacement_damage = replacement_damage.clone();
        replacement_damage.target = default_damage.target.clone();
        return Some(vec![crate::effect::Effect::new(replacement_damage)]);
    }

    let replacement_damage = replacement.downcast_ref::<crate::effects::DealDamageEffect>()?;
    if declared_target.is_some_and(|target| target != &replacement_damage.target) {
        return None;
    }
    let mut replacement_damage = replacement_damage.clone();
    replacement_damage.target = default_damage.target.clone();
    Some(vec![crate::effect::Effect::new(replacement_damage)])
}

fn search_limit_shape(
    effect: &crate::effect::Effect,
) -> Option<(ObjectFilter, Vec<Zone>, crate::effect::ChoiceCount)> {
    let effect = effect
        .downcast_ref::<crate::effects::WithIdEffect>()
        .map_or(effect, |with_id| with_id.effect.as_ref());
    if let Some(search) = effect.downcast_ref::<crate::effects::ChooseObjectsEffect>()
        && search.is_search
        && search.count_value.is_none()
    {
        let mut zones = search.zone.into_iter().collect::<Vec<_>>();
        zones.extend(search.additional_zones.iter().copied());
        if zones.is_empty()
            && let Some(zone) = search.filter.zone
        {
            zones.push(zone);
        }
        return Some((search.filter.clone(), zones, search.count));
    }
    let sequence = effect.downcast_ref::<crate::effects::SequenceEffect>()?;
    let mut found = None;
    for child in &sequence.effects {
        if let Some(shape) = search_limit_shape(child) {
            if found.is_some() {
                return None;
            }
            found = Some(shape);
        }
    }
    found
}

fn sole_search_limit_shape(
    effects: &[crate::effect::Effect],
) -> Option<(ObjectFilter, Vec<Zone>, crate::effect::ChoiceCount)> {
    let mut found = None;
    for effect in effects {
        if let Some(shape) = search_limit_shape(effect) {
            if found.is_some() {
                return None;
            }
            found = Some(shape);
        }
    }
    found
}

fn same_library_search_filter(left: &ObjectFilter, right: &ObjectFilter) -> bool {
    if left == right {
        return true;
    }
    let mut left = left.clone();
    let mut right = right.clone();
    if (left.owner.as_ref() == Some(&PlayerFilter::You) && right.owner.is_none())
        || (left.owner.is_none() && right.owner.as_ref() == Some(&PlayerFilter::You))
    {
        left.owner = None;
        right.owner = None;
    }
    left == right
}

fn replace_search_limit(
    effect: &crate::effect::Effect,
    filter: &ObjectFilter,
    zones: &[Zone],
    count: crate::effect::ChoiceCount,
) -> Option<crate::effect::Effect> {
    if let Some(with_id) = effect.downcast_ref::<crate::effects::WithIdEffect>() {
        let mut with_id = with_id.clone();
        with_id.effect = Box::new(replace_search_limit(
            with_id.effect.as_ref(),
            filter,
            zones,
            count,
        )?);
        return Some(crate::effect::Effect::new(with_id));
    }
    if let Some(search) = effect.downcast_ref::<crate::effects::ChooseObjectsEffect>() {
        let (search_filter, search_zones, _) = search_limit_shape(effect)?;
        if !same_library_search_filter(&search_filter, filter) || search_zones != zones {
            return None;
        }
        let mut search = search.clone();
        search.count = count;
        return Some(crate::effect::Effect::new(search));
    }
    let sequence = effect.downcast_ref::<crate::effects::SequenceEffect>()?;
    let mut sequence = sequence.clone();
    let mut replacement = None;
    for (index, child) in sequence.effects.iter().enumerate() {
        if let Some(replaced) = replace_search_limit(child, filter, zones, count) {
            if replacement.is_some() {
                return None;
            }
            replacement = Some((index, replaced));
        }
    }
    let (index, replaced) = replacement?;
    sequence.effects[index] = replaced;
    Some(crate::effect::Effect::new(sequence))
}

fn attach_cross_line_search_limit_replacement(
    existing: &mut crate::resolution::ResolutionProgram,
    conditional: &crate::effects::ConditionalEffect,
    facts: &crate::model::facts::StatementLineSemanticFacts,
) -> bool {
    let Some((filter, zones, replacement_count)) = sole_search_limit_shape(&conditional.if_true)
    else {
        return false;
    };
    for segment in existing.segments.iter_mut().rev() {
        let mut matched = None;
        for (index, default) in segment.default_effects.iter().enumerate() {
            let Some((default_filter, default_zones, default_count)) = search_limit_shape(default)
            else {
                continue;
            };
            if !same_library_search_filter(&default_filter, &filter)
                || default_zones != zones
                || default_count == replacement_count
            {
                continue;
            }
            let Some(replacement) =
                replace_search_limit(default, &filter, &zones, replacement_count)
            else {
                continue;
            };
            if matched.is_some() {
                return false;
            }
            matched = Some((index, replacement));
        }
        let Some((index, replacement)) = matched else {
            continue;
        };
        let mut branch = crate::resolution::SelfReplacementBranch::new(
            conditional.condition.clone(),
            vec![replacement],
        )
        .with_presentation_label(facts.presentation_label.clone())
        .with_leading_instead_surface(facts.instead_followup.leading_instead_surface)
        .with_repeated_duration_surface(facts.instead_followup.repeated_duration_surface)
        .with_starts_new_source_line(true);
        branch.condition_after_replacement = facts.trailing_instead_if_predicate.is_some();
        segment.self_replacements.push(branch);
        debug_assert!(index < segment.default_effects.len());
        return true;
    }
    false
}

fn exact_single_replacement_action_target(effect: &crate::effect::Effect) -> Option<ChooseSpec> {
    if let Some(with_id) = effect.downcast_ref::<crate::effects::WithIdEffect>() {
        return exact_single_replacement_action_target(with_id.effect.as_ref());
    }
    if let Some(tagged) = effect.downcast_ref::<crate::effects::TaggedEffect>() {
        return exact_single_replacement_action_target(tagged.effect.as_ref());
    }
    if let Some(conditional) = effect.downcast_ref::<crate::effects::ConditionalEffect>() {
        let [effect] = conditional.if_true.as_slice() else {
            return None;
        };
        if !conditional.if_false.is_empty() {
            return None;
        }
        return exact_single_replacement_action_target(effect);
    }
    extract_previous_replacement_target(effect)
}

fn link_runtime_cross_line_target_condition(
    default_effect: &crate::effect::Effect,
    replacement_effects: &[crate::effect::Effect],
) -> Option<Vec<crate::effect::Effect>> {
    let default_target = exact_single_replacement_action_target(default_effect)?;
    let [replacement] = replacement_effects else {
        return None;
    };
    let conditional = replacement.downcast_ref::<crate::effects::ConditionalEffect>()?;
    let crate::ConditionExpr::SourceMatches(filter) = &conditional.condition else {
        return None;
    };
    if conditional.surface != ironsmith_core::ConditionalSurface::TrailingIf
        || !conditional.if_false.is_empty()
    {
        return None;
    }
    let replacement_target = exact_single_replacement_action_target(replacement)?;
    let same_target_domain = match (default_target.base(), replacement_target.base()) {
        (ChooseSpec::Object(default), ChooseSpec::Object(replacement)) => {
            let mut default = default.clone();
            let mut replacement = replacement.clone();
            default.source_surface = None;
            replacement.source_surface = None;
            default == replacement
        }
        (default, replacement) => default == replacement,
    };
    if !same_target_domain {
        return None;
    }

    let mut conditional = conditional.clone();
    conditional.condition = crate::ConditionExpr::TargetMatches(filter.clone());
    Some(vec![crate::effect::Effect::new(conditional)])
}

/// A separately authored `... instead` line is already classified by the
/// front end as a spell self-replacement. Materialization only has to attach
/// its typed conditional branch to the preceding resolution segment. For an
/// amount-only damage replacement, reuse the original source and target rather
/// than executing the parser's temporary pronoun source wrapper.
fn attach_cross_line_self_replacement(
    existing: Option<&mut crate::resolution::ResolutionProgram>,
    followup: &crate::resolution::ResolutionProgram,
    facts: &crate::model::facts::StatementLineSemanticFacts,
    link_local_target_condition: bool,
) -> bool {
    if facts.instead_followup.semantics != crate::cards::builders::InsteadSemantics::SelfReplacement
    {
        return false;
    }
    let Some(existing) = existing else {
        return false;
    };
    let [followup_segment] = followup.segments.as_slice() else {
        return false;
    };
    if !followup_segment.self_replacements.is_empty() {
        return false;
    }
    fn unwrap_conditional(effect: &crate::effect::Effect) -> Option<&crate::effects::ConditionalEffect> {
        let effect = effect.downcast_ref::<crate::effects::WithIdEffect>()
            .map_or(effect, |with_id| with_id.effect.as_ref());
        effect.downcast_ref::<crate::effects::ConditionalEffect>()
    }
    let conditional = match followup_segment.default_effects.as_slice() {
        [conditional] => unwrap_conditional(conditional),
        [target_only, conditional]
            if target_only
                .downcast_ref::<crate::effects::TargetOnlyEffect>()
                .is_some() =>
        {
            unwrap_conditional(conditional)
        }
        _ => None,
    };
    let Some(conditional) = conditional else {
        return false;
    };
    if !conditional.if_false.is_empty() {
        return false;
    }
    if attach_cross_line_search_limit_replacement(existing, conditional, facts) {
        return true;
    }
    let Some(existing_segment) = existing.last_segment_mut() else {
        return false;
    };
    let Some(default_effect) = existing_segment.default_effects.last() else {
        return false;
    };
    let replacement_effects = redirect_amount_replacement(
        default_effect,
        &conditional.if_true,
        facts.instead_followup.previous_mixed_damage_recipients,
    )
    .unwrap_or_else(|| conditional.if_true.clone());
    let replacement_effects = if link_local_target_condition {
        link_runtime_cross_line_target_condition(default_effect, &replacement_effects)
            .unwrap_or(replacement_effects)
    } else {
        replacement_effects
    };
    let mut branch = crate::resolution::SelfReplacementBranch::new(
        conditional.condition.clone(),
        replacement_effects,
    )
    .with_presentation_label(facts.presentation_label.clone())
    .with_leading_instead_surface(facts.instead_followup.leading_instead_surface)
    .with_repeated_duration_surface(facts.instead_followup.repeated_duration_surface)
    .with_starts_new_source_line(true);
    branch.condition_after_replacement = facts.trailing_instead_if_predicate.is_some();
    existing_segment.self_replacements.push(branch);
    true
}

fn materialize_additional_cost(
    mut builder: CardDefinitionBuilder,
    state: &mut RewriteLoweredCardState,
    effects_ast: Vec<crate::cards::builders::EffectAst>,
    prepared: PreparedEffectsForLowering,
) -> Result<CardDefinitionBuilder, CardTextError> {
    if effects_ast.is_empty() {
        return Err(CardTextError::InvariantViolation(
            "normalized additional cost contains no effects".to_string(),
        ));
    }
    let lowered = lower_prepared_statement_effects(&prepared)?;
    let mut costs = builder.additional_cost.costs().to_vec();
    costs.extend(runtime_effects_to_costs(lowered.effects.to_vec())?);
    builder.additional_cost = crate::cost::TotalCost::from_costs(costs);
    state.latest_additional_cost_exports = lowered.exports;
    Ok(builder)
}

fn materialize_optional_cost(
    mut builder: CardDefinitionBuilder,
    mut cost: crate::cost::OptionalCost,
) -> Result<CardDefinitionBuilder, CardTextError> {
    let kind = cost.kind.clone();
    // CR 702.175b: each offspring instance is paid and triggers separately,
    // so a printed instance links only to its own payment (a granted
    // offspring instance carries its own grant discriminator).
    if kind == crate::cost::OptionalCostKind::Offspring {
        cost.reference = crate::cost::OptionalCostRef::with_discriminator(
            crate::cost::OptionalCostKind::Offspring,
            format!("printed-{}", builder.optional_costs.len()),
        );
    }
    let reference = cost.cost_ref();
    builder = builder.optional_cost(cost);
    match kind {
        crate::cost::OptionalCostKind::Squad => {
            // CR 702.157a: "When this creature enters, if its squad cost was
            // paid, create a token that's a copy of it for each time its squad
            // cost was paid."
            builder = builder.with_ability(Ability {
                kind: AbilityKind::Triggered(crate::ability::TriggeredAbility {
                    trigger: crate::triggers::Trigger::this_enters_battlefield(),
                    effects: crate::resolution::ResolutionProgram::from_effects(vec![
                        crate::effect::Effect::new(crate::effects::CreateTokenCopyEffect::new(
                            ChooseSpec::Source,
                            crate::effect::Value::TimesPaidLabel(reference.clone()),
                            PlayerFilter::You,
                        )),
                    ]),
                    choices: Vec::new(),
                    intervening_if: Some(crate::effect::Condition::ThisSpellPaidLabel(reference)),
                    presentation_label: None,
                }),
                designations: Default::default(),
                functional_zones: vec![Zone::Battlefield],
            });
        }
        crate::cost::OptionalCostKind::Offspring => {
            builder = builder.with_ability(Ability {
                kind: AbilityKind::Triggered(crate::ability::TriggeredAbility {
                    trigger: crate::triggers::Trigger::this_enters_battlefield(),
                    effects: crate::resolution::ResolutionProgram::from_effects(vec![
                        crate::effect::Effect::new(
                            crate::effects::CreateTokenCopyEffect::new(
                                ChooseSpec::Source,
                                crate::effect::Value::WasPaidLabel(reference.clone()),
                                PlayerFilter::You,
                            )
                            .set_base_power_toughness(1, 1),
                        ),
                    ]),
                    choices: Vec::new(),
                    intervening_if: Some(crate::effect::Condition::ThisSpellPaidLabel(reference)),
                    presentation_label: None,
                }),
                designations: Default::default(),
                functional_zones: vec![Zone::Battlefield],
            });
        }
        _ => {}
    }
    Ok(builder)
}

fn materialize_gift(
    mut builder: CardDefinitionBuilder,
    cost: crate::cost::OptionalCost,
    prepared: PreparedEffectsForLowering,
    timing: GiftTimingAst,
) -> Result<CardDefinitionBuilder, CardTextError> {
    let native = cost.cost_ref().kind == ironsmith_core::OptionalCostKind::Gift;
    let reference = cost.cost_ref();
    let timing = if matches!(timing, GiftTimingAst::SourceCardType) {
        if builder.card_builder.card_types_ref().iter().any(|kind| matches!(kind, crate::types::CardType::Instant | crate::types::CardType::Sorcery)) {
            GiftTimingAst::SpellResolution
        } else { GiftTimingAst::PermanentEtb }
    } else { timing };
    builder = builder.optional_cost(cost);
    match timing {
        GiftTimingAst::SourceCardType => unreachable!("source timing resolved above"),
        GiftTimingAst::SpellResolution => {
            let lowered = lower_prepared_statement_effects(&prepared)?;
            let mut effects = lowered.effects.to_vec();
            if native { effects.push(crate::Effect::emit_gift_given(PlayerFilter::ChosenPlayer)); }
            let gift = crate::effect::Effect::conditional(
                crate::ConditionExpr::ThisSpellPaidLabel(reference.clone()),
                effects,
                Vec::new(),
            );
            if let Some(existing) = builder.spell_effect.as_mut() {
                let mut effects = vec![gift];
                effects.extend(existing.all_effects_owned());
                *existing = crate::resolution::ResolutionProgram::from_effects(effects);
            } else {
                builder.spell_effect =
                    Some(crate::resolution::ResolutionProgram::from_effects(vec![
                        gift,
                    ]));
            }
        }
        GiftTimingAst::PermanentEtb => {
            let trigger = TriggerSpec::ThisEntersBattlefield {
                origin_condition: None,
            };
            let parsed = assemble_parsed_triggered_ability(
                trigger.clone(),
                Vec::new(),
                vec![Zone::Battlefield],
                Some(PredicateAst::ThisSpellPaidLabel(reference.clone())),
                None,
                prepared.imports.clone(),
            );
            let prepared = PreparedTriggeredEffectsForLowering {
                prepared,
                intervening_if: None,
            };
            let mut parsed = lower_prepared_ability(NormalizedParsedAbility {
                parsed,
                prepared: Some(NormalizedPreparedAbility::Triggered { trigger, prepared }),
            })?;
            if native && let AbilityKind::Triggered(triggered) = &mut parsed.kind {
                triggered
                    .effects
                    .push(crate::Effect::emit_gift_given(PlayerFilter::ChosenPlayer));
            }
            builder = builder.with_ability(parsed);
        }
    }
    Ok(builder)
}

fn materialize_optional_cost_trigger(
    mut builder: CardDefinitionBuilder,
    mut cost: crate::cost::OptionalCost,
    prepared: PreparedEffectsForLowering,
) -> Result<CardDefinitionBuilder, CardTextError> {
    // Identical authored prices can be separate optional payments. Bind each
    // instance before constructing its trigger, without parsing its label or
    // changing its independent custom-keyword attribution metadata.
    if cost.reference.custom_keyword_attributable {
        cost.reference.discriminator = Some(format!("optional-payment-{}", builder.optional_costs.len()));
    }
    let reference = cost.cost_ref();
    builder = builder.optional_cost(cost);
    let trigger = TriggerSpec::YouCastThisSpell;
    let parsed = assemble_parsed_triggered_ability(
        trigger.clone(),
        Vec::new(),
        vec![Zone::Stack],
        Some(PredicateAst::ThisSpellPaidLabel(reference)),
        None,
        prepared.imports.clone(),
    );
    let parsed = lower_prepared_ability(NormalizedParsedAbility {
        parsed,
        prepared: Some(NormalizedPreparedAbility::Triggered {
            trigger,
            prepared: PreparedTriggeredEffectsForLowering {
                prepared,
                intervening_if: None,
            },
        }),
    })?;
    Ok(builder.with_ability(parsed))
}

fn materialize_additional_cost_choice(
    mut builder: CardDefinitionBuilder,
    state: &mut RewriteLoweredCardState,
    options: Vec<NormalizedAdditionalCostChoiceOptionAst>,
) -> Result<CardDefinitionBuilder, CardTextError> {
    if options.len() < 2 || options.iter().any(|option| option.effects_ast.is_empty()) {
        return Err(CardTextError::InvariantViolation(
            "normalized additional-cost choice requires two nonempty modes".to_string(),
        ));
    }
    let (modes, exports) = lower_prepared_additional_cost_choice_modes_with_exports(&options)?;
    let mut costs = builder.additional_cost.costs().to_vec();
    costs.push(
        crate::costs::payment_effect_to_cost(crate::effect::Effect::choose_one(modes))
            .map_err(CardTextError::InvariantViolation)?,
    );
    builder.additional_cost = crate::cost::TotalCost::from_costs(costs);
    state.latest_additional_cost_exports = exports;
    Ok(builder)
}

fn materialize_alternative_cast(
    builder: CardDefinitionBuilder,
    mut method: crate::alternative_cast::AlternativeCastingMethod,
) -> Result<CardDefinitionBuilder, CardTextError> {
    if let crate::alternative_cast::AlternativeCastingMethod::FromZone { instructions, .. } = &method
        && let Some((time, price)) = &instructions.timed_exile {
        // Share the two exile triggers, but replace the native permission
        // with the descriptive one so named Suspend queries stay distinct.
        let mut builder = builder.suspend_with_time(*time, price.clone());
        builder.alternative_casts.pop();
        return Ok(builder.alternative_cast(method));
    }
    // "You may cast this spell as though it had flash if you pay {N} more":
    // the {N} is an optional additional cost that grants flash timing, not
    // an alternative cost (CR 118.8, 601.2f), so it combines with free casts
    // and other alternative costs.
    if let crate::alternative_cast::AlternativeCastingMethod::FlashWithAdditionalCost {
        additional_cost,
        ..
    } = &method
    {
        return Ok(builder.optional_cost(crate::cost::OptionalCost::flash_timing(
            crate::cost::TotalCost::mana(additional_cost.clone()),
        )));
    }
    if let crate::alternative_cast::AlternativeCastingMethod::Retrace { total_cost } = &method {
        let printed = builder
            .card_builder
            .mana_cost_ref()
            .cloned()
            .unwrap_or_default();
        let mut costs = vec![crate::costs::Cost::mana(printed)];
        costs.extend(total_cost.costs().iter().cloned());
        method = crate::alternative_cast::AlternativeCastingMethod::Retrace {
            total_cost: crate::cost::TotalCost::from_costs(costs),
        };
    }
    if let crate::alternative_cast::AlternativeCastingMethod::FromZone { total_cost, instructions, .. } = &mut method
        && instructions.add_printed_mana_cost
    {
        let printed = builder.card_builder.mana_cost_ref().cloned().ok_or_else(||
            CardTextError::ParseError("this casting permission requires the source's printed mana cost".into()))?;
        fn add_mana(cost: &crate::cost::TotalCost, mana: &crate::mana::ManaCost) -> crate::cost::TotalCost {
            match cost.kind() {
                ironsmith_core::TotalCostKind::All(parts) => {
                    let mut parts = parts.clone();
                    parts.insert(0, crate::costs::Cost::mana(mana.clone()));
                    crate::cost::TotalCost::from_costs(parts)
                }
                ironsmith_core::TotalCostKind::OneOf(branches) => crate::cost::TotalCost::one_of(branches.iter().map(|branch| add_mana(branch, mana)).collect()),
            }
        }
        *total_cost = add_mana(total_cost, &printed);
        instructions.add_printed_mana_cost = false;
    }
    Ok(builder.alternative_cast(method))
}
