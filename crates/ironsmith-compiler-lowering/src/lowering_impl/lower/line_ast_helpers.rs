use super::*;
use crate::cards::builders::SourcePredicateAst;

#[derive(Debug, Clone, Default)]
pub struct RewriteLoweredCardState {
    pub haunt_linkage: Option<(Vec<crate::effect::Effect>, Vec<ChooseSpec>)>,
    pub latest_spell_exports: ReferenceExports,
    pub latest_additional_cost_exports: ReferenceExports,
    pub latest_created_token: Option<(
        String,
        crate::model::token_definition::TokenDefinitionSpec,
        PlayerAst,
    )>,
    pub pending_backups: Vec<PendingBackup>,
    pub pending_cipher: bool,
    /// Last source line that contributed a top-level statement program.
    /// Used only to retain authored line boundaries when adjacent spell
    /// instructions are appended to one resolution program.
    pub latest_statement_line_index: Option<usize>,
    /// Display line of the last sticker-sheet row wrapped into an ability
    /// sticker; a row split into several parse lines stays one sticker.
    pub latest_sticker_row_line_index: Option<usize>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PendingBackup {
    /// Number of already-lowered actual abilities at the source position where
    /// the keyword appeared. Migration-only keyword actions are not abilities.
    pub ability_boundary: usize,
    pub amount: u32,
    pub descriptive: bool,
}

/// "This ability costs {N} less to activate" follows the activated ability
/// it modifies on the same printed line (CR 602.2b). Bind each new unbound
/// this-ability reduction to that preceding activated ability's index.
fn bind_this_ability_cost_reductions(
    builder: &mut CardDefinitionBuilder,
    abilities_before: usize,
    last_restrictable_ability: Option<usize>,
) {
    let Some(activated_index) = last_restrictable_ability.filter(|index| {
        builder.abilities.get(*index).is_some_and(|ability| {
            matches!(ability.kind, crate::ability::AbilityKind::Activated(_))
        })
    }) else {
        return;
    };
    fn bind_condition(condition: &mut ironsmith_core::ActivatedAbilityCostCondition, index: usize) -> bool {
        use ironsmith_core::ActivatedAbilityCostCondition;
        match condition {
            ActivatedAbilityCostCondition::ThisAbility { ability_index: slot @ None } => { *slot = Some(index); true }
            ActivatedAbilityCostCondition::All(conditions) => {
                // Visit every child, not a short-circuiting iterator.
                conditions.iter_mut().fold(false, |bound, condition| bind_condition(condition, index) | bound)
            }
            _ => false,
        }
    }
    fn bind(
        ability: &mut crate::static_abilities::StaticAbility,
        index: usize,
        printed_mana: Option<&crate::mana::ManaCost>,
    ) -> bool {
        match &mut ability.payload {
            ironsmith_core::StaticAbilityPayload::ActivatedAbilityCostReduction {
                condition: Some(condition),
                replacement_mana_cost,
                reduction_mana,
                ..
            } => {
                let bound = bind_condition(condition, index);
                // "This ability costs {1}{U} less": remove those exact symbols
                // from this ability's printed mana cost (CR 118.7) when the
                // result is unique (no hybrid or X choice remains).
                if bound
                    && replacement_mana_cost.is_none()
                    && let Some(reduction) = reduction_mana.as_ref()
                    && let Some(printed) = printed_mana.filter(|printed| !printed.has_x())
                    && let [reduced] = printed.reduced_by_mana_cost_options(reduction).as_slice()
                {
                    *replacement_mana_cost = Some(reduced.clone());
                    *reduction_mana = None;
                }
                bound
            }
            ironsmith_core::StaticAbilityPayload::ActivatedAbilityCostIncrease { ability_condition: Some(condition), .. } => bind_condition(condition, index),
            ironsmith_core::StaticAbilityPayload::Conditional { ability, .. } => bind(ability, index, printed_mana),
            _ => false,
        }
    }
    let zones = builder.abilities[activated_index].functional_zones.clone();
    let printed_mana = match &builder.abilities[activated_index].kind {
        crate::ability::AbilityKind::Activated(activated) => activated.mana_cost.mana_cost().cloned(),
        _ => None,
    };
    for ability in builder.abilities.iter_mut().skip(abilities_before) {
        let crate::ability::AbilityKind::Static(static_ability) = &mut ability.kind else {
            continue;
        };
        if bind(static_ability, activated_index, printed_mana.as_ref()) {
            // A reduction printed with a graveyard activation functions there
            // as part of determining that ability's cost, not only in play.
            ability.functional_zones = zones.clone();
        }
    }
}

pub fn update_last_restrictable_ability(
    builder: &CardDefinitionBuilder,
    abilities_before: usize,
    last_restrictable_ability: &mut Option<usize>,
) {
    let abilities_after = builder.abilities.len();
    if abilities_after <= abilities_before {
        return;
    }

    for ability_idx in (abilities_before..abilities_after).rev() {
        if is_restrictable_ability(&builder.abilities[ability_idx]) {
            *last_restrictable_ability = Some(ability_idx);
            return;
        }
    }
}

pub fn lower_level_ability_ast(
    level: ParsedLevelAbilityAst,
) -> Result<RewriteLoweredLevelAbilityAst, CardTextError> {
    let mut lowered = crate::ability::LevelAbility::new(level.min_level, level.max_level);
    if let Some((power, toughness)) = level.pt {
        lowered = lowered.with_pt(power, toughness);
    }

    let mut activated_lines = Vec::new();
    for item in level.items {
        match item {
            ParsedLevelAbilityItemAst::StaticAbilities(abilities) => {
                lowered
                    .abilities
                    .extend(lower_static_abilities_ast(abilities)?);
            }
            ParsedLevelAbilityItemAst::KeywordActions(actions) => {
                for action in actions {
                    if let Some(ability) = runtime_static_ability_for_keyword_action(action.clone())
                    {
                        lowered.abilities.push(ability);
                    } else {
                        let display = action.display_text();
                        let object_abilities = lower_keyword_action_to_object_abilities(action)?;
                        lowered.abilities.extend(
                            crate::runtime_static_ability_helpers::object_abilities_to_static_carriers(
                                object_abilities,
                                display,
                            )?,
                        );
                    }
                }
            }
            ParsedLevelAbilityItemAst::TriggeredAbility(triggered) => {
                let info = triggered.info.clone();
                let line = normalize_line_ast_standalone(
                    info,
                    vec![triggered.chunk],
                    triggered.restrictions,
                    triggered.semantic_facts,
                )?;
                let mut restrictions = line.restrictions;
                for chunk in line.chunks {
                    let NormalizedLineChunk::Triggered { trigger, prepared, max_triggers_per_turn } = chunk else {
                        return Err(CardTextError::InvariantViolation("level triggered item did not retain its complete triggered occurrence".into()));
                    };
                    let mut ability = super::line_lowering::materialize_triggered_ability(
                        trigger, prepared, max_triggers_per_turn, &line.semantic_facts,
                    )?;
                    apply_pending_restrictions_to_ability(&mut ability, &mut restrictions)?;
                    for designation in &line.semantic_facts.ability_designations {
                        if !ability.designations.contains(designation) { ability.designations.push(designation.clone()); }
                    }
                    if let Some(keyword) = line.semantic_facts.keyword_identity.clone() {
                        crate::keyword_actions::stamp_keyword_identity(&mut ability, keyword);
                    }
                    lowered.abilities.extend(crate::runtime_static_ability_helpers::object_abilities_to_static_carriers(
                        vec![ability], String::new(),
                    )?);
                }
            }
            ParsedLevelAbilityItemAst::ActivatedAbility(activated) => {
                let info = activated.info.clone();
                let mut chunk = activated.chunk;
                apply_level_range_activation_condition(
                    &mut chunk,
                    level.min_level,
                    level.max_level,
                );
                activated_lines.push(normalize_line_ast_standalone(
                    info,
                    vec![chunk],
                    activated.restrictions,
                    activated.semantic_facts,
                )?);
            }
        }
    }

    Ok(RewriteLoweredLevelAbilityAst {
        level_ability: lowered,
        activated_lines,
    })
}

pub struct RewriteLoweredLevelAbilityAst {
    pub level_ability: crate::ability::LevelAbility,
    pub activated_lines: Vec<NormalizedLineAst>,
}

fn level_range_predicate(min_level: u32, max_level: Option<u32>) -> PredicateAst {
    let min_condition = PredicateAst::Source(SourcePredicateAst::SourceHasCounterAtLeast {
        counter_type: crate::CounterType::Level,
        count: min_level,
        surface: crate::SourceCounterThresholdSurface::SourceHas,
    });
    if let Some(max_level) = max_level {
        PredicateAst::And(
            Box::new(min_condition),
            Box::new(PredicateAst::ValueComparison {
                left: crate::Value::CountersOnSource(crate::CounterType::Level),
                operator: crate::effect::ValueComparisonOperator::LessThanOrEqual,
                right: crate::Value::Fixed(max_level as i32),
            }),
        )
    } else {
        min_condition
    }
}

fn apply_level_range_activation_condition(
    chunk: &mut LineAst,
    min_level: u32,
    max_level: Option<u32>,
) {
    let LineAst::Ability(parsed) = chunk else {
        return;
    };
    let crate::model::CompilerAbilityKindCore::Activated(activated) = parsed.kind_mut() else {
        return;
    };

    let min_condition = PredicateAst::Source(SourcePredicateAst::SourceHasCounterAtLeast {
        counter_type: crate::CounterType::Level,
        count: min_level,
        surface: crate::SourceCounterThresholdSurface::SourceHas,
    });
    let level_condition = if let Some(max_level) = max_level {
        PredicateAst::And(
            Box::new(min_condition),
            Box::new(PredicateAst::ValueComparison {
                left: crate::Value::CountersOnSource(crate::CounterType::Level),
                operator: crate::effect::ValueComparisonOperator::LessThanOrEqual,
                right: crate::Value::Fixed(max_level as i32),
            }),
        )
    } else {
        min_condition
    };

    activated.activation_condition = Some(match activated.activation_condition.take() {
        Some(existing) => PredicateAst::And(Box::new(existing), Box::new(level_condition)),
        None => level_condition,
    });
    let max_label = max_level
        .map(|level| level.to_string())
        .unwrap_or_else(|| "+".to_string());
    activated
        .additional_restrictions
        .push(format!("__ironsmith_level_range:{min_level}:{max_label}"));
}

pub fn uses_spell_only_functional_zones(static_ability: &StaticAbility) -> bool {
    matches!(
        static_ability.id(),
        crate::static_abilities::StaticAbilityId::ConditionalSpellKeyword
            | crate::static_abilities::StaticAbilityId::CantBeCopied
            | crate::static_abilities::StaticAbilityId::CantBeCountered
            | crate::static_abilities::StaticAbilityId::ThisSpellCastRestriction
            | crate::static_abilities::StaticAbilityId::ThisSpellXMaximum
            | crate::static_abilities::StaticAbilityId::ThisSpellXMinimum
            | crate::static_abilities::StaticAbilityId::ThisSpellCostReduction
            | crate::static_abilities::StaticAbilityId::ThisSpellCostReductionManaCost
            | crate::static_abilities::StaticAbilityId::CostIncreasePerAdditionalTarget
            | crate::static_abilities::StaticAbilityId::CostIncreaseManaCostPerAdditionalTarget
    ) || matches!(
        &static_ability.payload,
        ironsmith_core::StaticAbilityPayload::CostIncrease(increase) if increase.filter.source
    ) || matches!(
        &static_ability.payload,
        ironsmith_core::StaticAbilityPayload::CostIncreaseManaCost(increase)
            if increase.filter.source
    ) || match &static_ability.payload {
        ironsmith_core::StaticAbilityPayload::GrantOptionalSpellCost { filter, .. } if filter.source => true,
        // "As long as this spell was kicked, this spell has split second"
        // (Molten Disaster): a self-grant of a stack-only ability is a rule
        // of the spell, so it must function while the card is a spell
        // (CR 113.6, 702.61a), not only on the battlefield.
        ironsmith_core::StaticAbilityPayload::GrantObjectAbilityForFilter(grant)
            if grant.filter.source
                && grant.ability.functional_zones.as_slice() == [crate::zone::Zone::Stack] =>
        {
            true
        }
        ironsmith_core::StaticAbilityPayload::FlashIfTargetsMatching(_)
        | ironsmith_core::StaticAbilityPayload::FlashIfCastChoice(_)
        | ironsmith_core::StaticAbilityPayload::CastTargetRestriction { .. } => true,
        ironsmith_core::StaticAbilityPayload::Conditional { ability, .. } => {
            ability.id == Some(crate::static_abilities::StaticAbilityId::Flash)
                || uses_spell_only_functional_zones(ability)
        }
        _ => false,
    }
}

pub fn uses_referenced_ability_functional_zones(
    static_ability: &StaticAbility,
    references_this_ability_cost: bool,
) -> bool {
    static_ability.id() == crate::static_abilities::StaticAbilityId::ActivatedAbilityCostReduction
        && references_this_ability_cost
}

pub fn effect_target_uses_it_reference(spec: &ChooseSpec) -> bool {
    match spec {
        ChooseSpec::Tagged(_) => true,
        ChooseSpec::Target(inner) | ChooseSpec::WithCount(inner, _) => {
            effect_target_uses_it_reference(inner)
        }
        ChooseSpec::SurfaceHinted { spec, .. } | ChooseSpec::WithCountValue(spec, _, _) => {
            effect_target_uses_it_reference(spec)
        }
        ChooseSpec::Object(filter) | ChooseSpec::All(filter) => {
            filter.tagged_constraints.iter().any(|constraint| {
                matches!(
                    constraint.relation,
                    crate::target::TaggedOpbjectRelation::IsTaggedObject
                )
            })
        }
        _ => false,
    }
}

fn replacement_choose_spec_object_filter(spec: &ChooseSpec) -> Option<&ObjectFilter> {
    match spec {
        ChooseSpec::SurfaceHinted { spec, .. }
        | ChooseSpec::Target(spec)
        | ChooseSpec::WithCount(spec, _)
        | ChooseSpec::WithCountValue(spec, _, _) => replacement_choose_spec_object_filter(spec),
        ChooseSpec::Object(filter) | ChooseSpec::All(filter) => Some(filter),
        _ => None,
    }
}

pub fn extract_previous_replacement_target(effect: &crate::effect::Effect) -> Option<ChooseSpec> {
    if let Some(tagged) = effect.downcast_ref::<crate::effects::TaggedEffect>() {
        return extract_previous_replacement_target(&tagged.effect);
    }
    if let Some(unless_pays) =
        effect.downcast_ref::<crate::effects::UnlessPaysEffect<crate::effect::Effect>>()
        && let [inner] = unless_pays.effects.as_slice()
    {
        return extract_previous_replacement_target(inner);
    }
    if let Some(counter) = effect.downcast_ref::<crate::effects::CounterEffect>() {
        return Some(counter.target.clone());
    }
    if let Some(damage) = effect.downcast_ref::<crate::effects::DealDamageEffect>() {
        return Some(damage.target.clone());
    }
    if let Some(damage) = effect.downcast_ref::<crate::effects::DealDistributedDamageEffect>() {
        return Some(damage.target.clone());
    }
    if let Some(destroy) = effect.downcast_ref::<crate::effects::DestroyEffect>() {
        return Some(destroy.spec.clone());
    }
    if let Some(return_to_hand) = effect.downcast_ref::<crate::effects::ReturnToHandEffect>() {
        return Some(return_to_hand.spec.clone());
    }
    if let Some(exile) = effect.downcast_ref::<crate::effects::ExileEffect>() {
        return Some(exile.spec.clone());
    }
    if let Some(move_to_zone) = effect.downcast_ref::<crate::effects::MoveToZoneEffect>() {
        return Some(move_to_zone.target.clone());
    }
    if let Some(return_to_hand) =
        effect.downcast_ref::<crate::effects::ReturnFromGraveyardToHandEffect>()
    {
        return Some(return_to_hand.target.clone());
    }
    if let Some(destroy) = effect.downcast_ref::<crate::effects::DestroyNoRegenerationEffect>() {
        return destroy.target.clone();
    }
    if let Some(modify) = effect.downcast_ref::<crate::effects::ModifyPowerToughnessEffect>() {
        return Some(modify.target.clone());
    }
    if let Some(continuous) = effect.downcast_ref::<crate::effects::ApplyContinuousEffect>() {
        if let Some(target_spec) = &continuous.target_spec {
            return Some(target_spec.clone());
        }
        if let crate::continuous::EffectTarget::Filter(filter) = &continuous.target {
            return Some(ChooseSpec::Object(filter.clone()));
        }
    }
    None
}

pub fn replacement_effect_with_target(
    effect: &crate::effect::Effect,
    previous_target: &ChooseSpec,
) -> Option<crate::effect::Effect> {
    if let Some(tagged) = effect.downcast_ref::<crate::effects::TaggedEffect>()
        && let Some(rewritten_inner) =
            replacement_effect_with_target(&tagged.effect, previous_target)
    {
        return Some(crate::effect::Effect::new(
            tagged.with_effect(rewritten_inner),
        ));
    }
    if let Some(destroy) = effect.downcast_ref::<crate::effects::DestroyEffect>()
        && effect_target_uses_it_reference(&destroy.spec)
    {
        return Some(crate::effect::Effect::new(
            crate::effects::DestroyEffect::with_spec(previous_target.clone()),
        ));
    }
    if let Some(damage) = effect.downcast_ref::<crate::effects::DealDamageEffect>()
        && effect_target_uses_it_reference(&damage.target)
    {
        let mut damage = damage.clone();
        damage.target = previous_target.clone();
        return Some(crate::effect::Effect::new(damage));
    }
    if let Some(counter) = effect.downcast_ref::<crate::effects::CounterEffect>()
        && effect_target_uses_it_reference(&counter.target)
    {
        return Some(crate::effect::Effect::new(
            crate::effects::CounterEffect::new(previous_target.clone()),
        ));
    }
    if let Some(destroy) = effect.downcast_ref::<crate::effects::DestroyNoRegenerationEffect>()
        && destroy
            .target
            .as_ref()
            .is_some_and(effect_target_uses_it_reference)
    {
        return Some(crate::effect::Effect::new(
            crate::effects::DestroyNoRegenerationEffect::with_spec(previous_target.clone()),
        ));
    }
    if let Some(continuous) = effect.downcast_ref::<crate::effects::ApplyContinuousEffect>()
        && let crate::continuous::EffectTarget::Filter(replacement_filter) = &continuous.target
        && let Some(previous_filter) = replacement_choose_spec_object_filter(previous_target)
    {
        // "Those ..." is an explicit reference to the entire set affected by
        // the default branch. The noun parsed in the replacement clause only
        // describes that antecedent; it must not become a fresh, broader
        // runtime filter.
        if continuous.set_quantifier_surface == Some(ironsmith_core::SetQuantifierSurface::Those) {
            let mut rewritten = continuous.clone();
            rewritten.target = crate::continuous::EffectTarget::Filter(previous_filter.clone());
            return Some(crate::effect::Effect::new(rewritten));
        }
        // A separately lowered "those creatures get ... instead" branch can
        // lose the antecedent's controller while keeping the same typed set.
        // Restore only that exact provenance loss; an explicitly different
        // replacement filter remains untouched.
        let mut previous_without_controller = previous_filter.clone();
        previous_without_controller.controller = None;
        if &previous_without_controller == replacement_filter
            && previous_filter.controller.is_some()
            && replacement_filter.controller.is_none()
        {
            let mut rewritten = continuous.clone();
            rewritten.target = crate::continuous::EffectTarget::Filter(previous_filter.clone());
            return Some(crate::effect::Effect::new(rewritten));
        }
    }
    None
}

pub fn push_unsupported_marker(
    builder: CardDefinitionBuilder,
    source_display: &str,
    reason: String,
) -> CardDefinitionBuilder {
    crate::parse_loss::record(
        "allow_unsupported_line",
        format!("{} ({reason})", source_display.trim()),
    );
    builder.with_ability(Ability::static_ability(
        StaticAbility::unsupported_parser_line(source_display.trim(), reason),
    ))
}

pub fn apply_line_ast(
    builder: CardDefinitionBuilder,
    state: &mut RewriteLoweredCardState,
    parsed: NormalizedLineChunk,
    info: &crate::model::facts::LineInfo,
    semantic_facts: &crate::model::facts::LineSemanticFacts,
    allow_unsupported: bool,
    annotations: &mut ParseAnnotations,
) -> Result<CardDefinitionBuilder, CardTextError> {
    line_lowering::apply_line_ast(
        builder,
        state,
        parsed,
        info,
        semantic_facts,
        allow_unsupported,
        annotations,
    )
}

pub fn lower_line_ast(
    builder: &mut CardDefinitionBuilder,
    state: &mut RewriteLoweredCardState,
    annotations: &mut ParseAnnotations,
    line: NormalizedLineAst,
    allow_unsupported: bool,
    last_restrictable_ability: &mut Option<usize>,
) -> Result<(), CardTextError> {
    let NormalizedLineAst {
        info,
        chunks,
        mut restrictions,
        semantic_facts,
    } = line;
    let mut handled_restrictions_for_new_ability = false;
    let line_abilities_start = builder.abilities.len();
    let line_spell_segments_start = builder.spell_effect.as_ref().map_or(0, |program| program.segments.len());

    for parsed in chunks {
        if let NormalizedLineChunk::Statement { effects_ast, .. } = &parsed
            && apply_instead_followup_statement_to_last_ability(
                builder,
                *last_restrictable_ability,
                effects_ast,
            )?
        {
            handled_restrictions_for_new_ability = true;
            continue;
        }
        if let NormalizedLineChunk::Statement { effects_ast, .. } = &parsed
            && apply_delayed_trigger_followup_statement_to_last_ability(
                builder,
                *last_restrictable_ability,
                effects_ast,
            )?
        {
            handled_restrictions_for_new_ability = true;
            continue;
        }

        let abilities_before = builder.abilities.len();
        *builder = apply_line_ast(
            builder.clone(),
            state,
            parsed,
            &info,
            &semantic_facts,
            allow_unsupported,
            annotations,
        )?;
        let abilities_after = builder.abilities.len();
        bind_this_ability_cost_reductions(builder, abilities_before, *last_restrictable_ability);

        for ability_idx in abilities_before..abilities_after {
            if is_restrictable_ability(&builder.abilities[ability_idx]) {
                apply_pending_restrictions_to_ability(
                    &mut builder.abilities[ability_idx],
                    &mut restrictions,
                )?;
                handled_restrictions_for_new_ability = true;
            }
        }

        update_last_restrictable_ability(builder, abilities_before, last_restrictable_ability);
    }

    if !handled_restrictions_for_new_ability
        && let Some(index) = *last_restrictable_ability
        && index < builder.abilities.len()
    {
        apply_pending_restrictions_to_ability(&mut builder.abilities[index], &mut restrictions)?;
    }

    for ability in &mut builder.abilities[line_abilities_start..] {
        for designation in &semantic_facts.ability_designations {
            if !ability.designations.contains(designation) {
                ability.designations.push(designation.clone());
            }
            let program = match &mut ability.kind {
                ironsmith_core::AbilityKind::Triggered(triggered) => Some(&mut triggered.effects),
                ironsmith_core::AbilityKind::Activated(activated) => Some(&mut activated.effects),
                ironsmith_core::AbilityKind::Static(ability) => match &mut ability.payload {
                    ironsmith_core::StaticAbilityPayload::AsEntersEffectProgram {program,..} => Some(program),
                    _ => None,
                },
            };
            if let Some(program) = program {
                for segment in &mut program.segments {
                    if !segment.ability_designations.contains(designation) {
                        segment.ability_designations.push(designation.clone());
                    }
                }
            }
        }
    }
    if let Some(program) = &mut builder.spell_effect {
        for segment in program.segments.iter_mut().skip(line_spell_segments_start) {
            for designation in &semantic_facts.ability_designations {
                if !segment.ability_designations.contains(designation) {
                    segment.ability_designations.push(designation.clone());
                }
            }
        }
    }
    // CR 111.4: a named token defined only by the reminder after its creating
    // instruction has rules-implied characteristics, like a predefined token.
    if semantic_facts.named_token_definition_reminder {
        let mark = |effects: &mut Vec<crate::effect::Effect>| {
            for effect in effects.iter_mut() {
                let Some(create) = effect.as_create_token() else {
                    continue;
                };
                if create.text_roles.as_ref().is_none_or(|roles| {
                    roles.name != ironsmith_core::TokenNameTextRole::Explicit
                }) {
                    continue;
                }
                let mut create = create.clone();
                create.text_roles = Some(ironsmith_core::TokenTextRoles::rules_implied(
                    ironsmith_core::TokenNameTextRole::Explicit,
                    create.token.abilities.len(),
                ));
                *effect = crate::effect::Effect::new(create);
            }
        };
        for ability in &mut builder.abilities[line_abilities_start..] {
            match &mut ability.kind {
                ironsmith_core::AbilityKind::Triggered(triggered) => {
                    for segment in &mut triggered.effects.segments {
                        mark(&mut segment.default_effects);
                    }
                }
                ironsmith_core::AbilityKind::Activated(activated) => {
                    for segment in &mut activated.effects.segments {
                        mark(&mut segment.default_effects);
                    }
                }
                ironsmith_core::AbilityKind::Static(_) => {}
            }
        }
        if let Some(program) = &mut builder.spell_effect {
            for segment in program.segments.iter_mut().skip(line_spell_segments_start) {
                mark(&mut segment.default_effects);
            }
        }
    }
    // "When this Aura enters attached to a creature, ... that creature"
    // (Infinite Reflection): the host anaphor lowered to the attachment
    // capture; keep the authored host noun on that capture.
    if let Some(host) = semantic_facts.enters_attached_host_trigger {
        for ability in &mut builder.abilities[line_abilities_start..] {
            let ironsmith_core::AbilityKind::Triggered(triggered) = &mut ability.kind else {
                continue;
            };
            for segment in &mut triggered.effects.segments {
                for effect in segment.default_effects.iter_mut() {
                    let Some(attached) =
                        effect.downcast_ref::<crate::effects::TagAttachedToSourceEffect>()
                    else {
                        continue;
                    };
                    let mut attached = attached.clone();
                    attached.entered_attached_host_surface = Some(host);
                    *effect = crate::effect::Effect::new(attached);
                }
            }
        }
    }
    // "It gains this card's other abilities." (Symbiote Spider-Man): the grant
    // carries the quoted copies of those abilities; keep the authored
    // by-reference wording as the grant's clause surface.
    if semantic_facts.source_card_other_abilities_grant {
        let mark = |effects: &mut Vec<crate::effect::Effect>| {
            for effect in effects.iter_mut() {
                let Some(apply) = effect.downcast_ref::<crate::effects::ApplyContinuousEffect>()
                else {
                    continue;
                };
                let grants_ability = apply
                    .modification
                    .iter()
                    .chain(apply.additional_modifications.iter())
                    .any(|modification| {
                        matches!(
                            modification,
                            crate::continuous::Modification::AddAbilityGeneric(_)
                        )
                    });
                if !grants_ability {
                    continue;
                }
                let mut apply = apply.clone();
                apply.clause_surface =
                    Some(ironsmith_core::ContinuousClauseSurface::SourceCardOtherAbilities);
                *effect = crate::effect::Effect::new(apply);
            }
        };
        for ability in &mut builder.abilities[line_abilities_start..] {
            match &mut ability.kind {
                ironsmith_core::AbilityKind::Triggered(triggered) => {
                    for segment in &mut triggered.effects.segments {
                        mark(&mut segment.default_effects);
                    }
                }
                ironsmith_core::AbilityKind::Activated(activated) => {
                    for segment in &mut activated.effects.segments {
                        mark(&mut segment.default_effects);
                    }
                }
                ironsmith_core::AbilityKind::Static(_) => {}
            }
        }
    }
    if let Some(keyword) = semantic_facts.keyword_identity {
        for ability in &mut builder.abilities[line_abilities_start..] {
            crate::keyword_actions::stamp_keyword_identity(ability, keyword);
        }
    }

    if let Some(tickets) = semantic_facts.sticker_ticket_cost {
        wrap_sticker_row_abilities(
            builder,
            state,
            line_abilities_start,
            tickets,
            semantic_facts.sticker_self_noun.clone(),
            info.display_line_index,
            last_restrictable_ability,
        );
    }

    Ok(())
}

/// A sticker-sheet row's abilities belong to the ability sticker the row
/// offers (CR 123.7), not to the sheet (CR 123.2): replace what this line
/// lowered with one ticket-cost sticker holding it. A power/toughness row
/// is already typed, and an unsupported body stays visible as itself.
fn wrap_sticker_row_abilities(
    builder: &mut CardDefinitionBuilder,
    state: &mut RewriteLoweredCardState,
    start: usize,
    tickets: u32,
    self_noun: Option<String>,
    display_line_index: usize,
    last_restrictable_ability: &mut Option<usize>,
) {
    use ironsmith_core::StaticAbilityPayload as P;
    let row = &builder.abilities[start..];
    let is_typed_or_unsupported = |ability: &Ability| {
        matches!(
            &ability.kind,
            AbilityKind::Static(static_ability)
                if matches!(static_ability.payload, P::TicketPowerToughnessSticker { .. })
                    || static_ability.id()
                        == crate::static_abilities::StaticAbilityId::UnsupportedParserLine
        )
    };
    if row.is_empty() || row.iter().any(is_typed_or_unsupported) {
        return;
    }
    let abilities = builder.abilities.split_off(start);
    // A row split into several parse lines continues the same sticker.
    if state.latest_sticker_row_line_index == Some(display_line_index)
        && let Some(AbilityKind::Static(previous)) =
            builder.abilities.last_mut().map(|ability| &mut ability.kind)
        && let P::TicketAbilitySticker {
            tickets: previous_tickets,
            abilities: previous_abilities,
            self_noun: previous_self_noun,
        } = &mut previous.payload
        && *previous_tickets == tickets
    {
        previous_abilities.extend(abilities);
        if previous_self_noun.is_none() {
            *previous_self_noun = self_noun;
        }
    } else {
        let mut sticker = StaticAbility::ticket_ability_sticker(tickets, abilities);
        if let P::TicketAbilitySticker { self_noun: row_self_noun, .. } = &mut sticker.payload {
            *row_self_noun = self_noun;
        }
        builder.abilities.push(Ability::static_ability(sticker));
    }
    state.latest_sticker_row_line_index = Some(display_line_index);
    // The row's abilities are no longer the sheet's own to restrict.
    if last_restrictable_ability.is_some_and(|index| index >= builder.abilities.len() - 1) {
        *last_restrictable_ability = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spell_only_functional_zones_include_target_based_cost_increases() {
        let generic = StaticAbility::cost_increase_per_target_beyond_first(1);
        let colored = StaticAbility::cost_increase_mana_cost_per_target_beyond_first(
            crate::mana::ManaCost::from_symbols(vec![crate::mana::ManaSymbol::White]),
        );

        assert!(uses_spell_only_functional_zones(&generic));
        assert!(uses_spell_only_functional_zones(&colored));
    }

    #[test]
    fn spell_only_functional_zones_recurse_through_conditionals() {
        let conditional = StaticAbility::new(crate::static_abilities::CostIncreaseManaCost::<
            crate::ConditionExpr,
        >::new(
            ObjectFilter::source(),
            crate::mana::ManaCost::from_symbols(vec![crate::mana::ManaSymbol::White]),
        ))
        .with_condition(ironsmith_core::Condition::YourTurn);

        assert!(matches!(
            &conditional.payload,
            ironsmith_core::StaticAbilityPayload::Conditional { .. }
        ));

        assert!(uses_spell_only_functional_zones(&conditional));
    }

    #[test]
    fn demonstrative_replacement_reuses_the_entire_previous_set() {
        let previous_filter = ObjectFilter::creature().you_control().other();
        let previous_target = ChooseSpec::Object(previous_filter.clone());
        let replacement_filter = ObjectFilter::creature().match_tagged(
            ironsmith_compiler_semantic::tag::declared_key("triggering"),
            crate::target::TaggedOpbjectRelation::IsTaggedObject,
        );
        let replacement = crate::effect::Effect::new(
            crate::effects::ApplyContinuousEffect::new_runtime(
                crate::continuous::EffectTarget::Filter(replacement_filter),
                crate::effects::continuous::RuntimeModification::ModifyPowerToughness {
                    power: crate::effect::Value::Fixed(2),
                    toughness: crate::effect::Value::Fixed(0),
                },
                crate::effect::Until::EndOfTurn,
            )
            .with_set_quantifier_surface(Some(ironsmith_core::SetQuantifierSurface::Those)),
        );

        let rewritten = replacement_effect_with_target(&replacement, &previous_target)
            .expect("explicit those-set should reuse its antecedent");
        let continuous = rewritten
            .downcast_ref::<crate::effects::ApplyContinuousEffect>()
            .expect("continuous replacement");
        assert_eq!(
            continuous.target,
            crate::continuous::EffectTarget::Filter(previous_filter)
        );
        assert_eq!(
            continuous.set_quantifier_surface,
            Some(ironsmith_core::SetQuantifierSurface::Those)
        );
    }
}
