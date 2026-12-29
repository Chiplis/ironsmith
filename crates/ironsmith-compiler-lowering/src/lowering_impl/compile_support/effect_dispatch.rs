use super::*;
use crate::cards::builders::CharacteristicActionAst;
use crate::cards::builders::ConditionalEffectAst;
use crate::cards::builders::ControlActionAst;
use crate::cards::builders::CounterActionAst;
use crate::cards::builders::DamagePreventionActionAst;
use crate::cards::builders::ForEachEffectAst;
use crate::cards::builders::GrantActionAst;
use crate::cards::builders::KeywordActionAst;
use crate::cards::builders::LibraryActionAst;
use crate::cards::builders::LifeResourceActionAst;
use crate::cards::builders::ObjectChoiceEffectAst;
use crate::cards::builders::PermissionEffectAst;
use crate::cards::builders::StatChangeActionAst;
use crate::cards::builders::TokenActionAst;
use crate::cards::builders::VoteEffectAst;

#[path = "effect_dispatch/subject_verb_early.rs"]
mod subject_verb_early;
#[path = "effect_dispatch/subject_verb_late.rs"]
mod subject_verb_late;
#[path = "effect_dispatch/subject_verb_middle.rs"]
mod subject_verb_middle;

use subject_verb_early::compile_subject_verb_early;
use subject_verb_late::compile_subject_verb_late;
use subject_verb_middle::compile_subject_verb_middle;

type EffectCompileOutcome = (Vec<Effect>, Vec<ChooseSpec>);

#[path = "effect_dispatch/next_step_duration_owners.rs"]
mod next_step_duration_owners;

fn with_target_count_preserving_value(spec: ChooseSpec, count: ChoiceCount) -> ChooseSpec {
    if let Some(value) = spec.count_value().cloned() {
        spec.with_count_value(count, value)
    } else {
        spec.with_count(count)
    }
}

#[derive(Clone, Copy)]
enum NestedResultReferenceKind {
    Outcome,
    Metric(ironsmith_core::EffectMetricSource),
    /// An `IfEffect`/reflexive-trigger result gate ("if you do", "if a
    /// creature card was discarded this way").
    ResultPredicate {
        action: Option<ironsmith_core::PriorEffectAction>,
    },
    PriorMetric {
        source: ironsmith_core::EffectMetricSource,
        action: Option<ironsmith_core::PriorEffectAction>,
    },
}

#[derive(Clone, Copy)]
struct NestedResultReference {
    id: EffectId,
    kind: NestedResultReferenceKind,
}

fn collect_nested_result_references(value: &Value, references: &mut Vec<NestedResultReference>) {
    let reference = match value {
        Value::EffectValue(id) | Value::EffectValueOffset(id, _) => Some(NestedResultReference {
            id: *id,
            kind: NestedResultReferenceKind::Outcome,
        }),
        Value::EffectMetric {
            effect_id, source, ..
        }
        | Value::EffectMetricOffset {
            effect_id, source, ..
        } => Some(NestedResultReference {
            id: *effect_id,
            kind: NestedResultReferenceKind::Metric(*source),
        }),
        Value::PriorEffectMetric { effect_id, query } => Some(NestedResultReference {
            id: *effect_id,
            kind: NestedResultReferenceKind::PriorMetric {
                source: query.source,
                action: query.action,
            },
        }),
        Value::SurfaceHinted { value, .. }
        | Value::Scaled(value, _)
        | Value::DividedRoundedDown(value, _)
        | Value::HalfRoundedDown(value) => {
            collect_nested_result_references(value, references);
            None
        }
        Value::Add(left, right) | Value::Min(left, right) => {
            collect_nested_result_references(left, references);
            collect_nested_result_references(right, references);
            None
        }
        _ => None,
    };
    if let Some(reference) = reference
        && !references
            .iter()
            .any(|existing| existing.id == reference.id)
    {
        references.push(reference);
    }
}

pub(crate) fn visit_direct_nested_effect_values(effect: &Effect, visit: &mut impl FnMut(&Value)) {
    if let Some(with_id) = effect.as_with_id() {
        visit_direct_nested_effect_values(&with_id.effect, visit);
        return;
    }
    if let Some(tagged) = effect.as_tagged() {
        visit_direct_nested_effect_values(&tagged.effect, visit);
        return;
    }

    if let Some(count_value) = effect.target_spec().and_then(|spec| spec.count_value()) {
        visit(count_value);
    }
    if let Some(modal) = effect.as_choose_mode() {
        for value in [
            &modal.min,
            &modal.max,
            &modal.choose_count,
            &modal.min_choose_count,
        ] {
            visit(value);
        }
    }

    macro_rules! value_field {
        ($type:ty, $field:ident) => {
            if let Some(value_effect) = effect.downcast_ref::<$type>() {
                visit(&value_effect.$field);
            }
        };
    }
    value_field!(crate::effects::ModifyPowerToughnessEffect, power);
    value_field!(crate::effects::ModifyPowerToughnessEffect, toughness);
    value_field!(crate::effects::DealDamageEffect, amount);
    value_field!(crate::effects::DrawCardsEffect, count);
    value_field!(crate::effects::PutCountersEffect, amount);
    value_field!(crate::effects::RemoveCountersEffect, count);
    value_field!(crate::effects::RepeatEffectsEffect, count);
    value_field!(crate::effects::CreateTokenEffect, count);
    if let Some(create) = effect.downcast_ref::<crate::effects::CreateTokenEffect>()
        && let Some((power, toughness)) = &create.dynamic_power_toughness
    {
        visit(power);
        visit(toughness);
    }
    value_field!(crate::effects::CreateTokenCopyEffect, count);
    value_field!(crate::effects::DiscardEffect, count);
    value_field!(crate::effects::MillEffect, count);
    value_field!(crate::effects::ScryEffect, count);
    value_field!(crate::effects::SurveilEffect, count);
    value_field!(crate::effects::FatesealEffect, count);
    value_field!(crate::effects::ExileTopOfLibraryEffect, count);
    value_field!(crate::effects::InvestigateEffect, count);
    value_field!(crate::effects::GainLifeEffect, amount);
    value_field!(crate::effects::LoseLifeEffect, amount);
    value_field!(crate::effects::SetLifeTotalEffect, amount);
    value_field!(crate::effects::PoisonCountersEffect, count);
    value_field!(crate::effects::AdditionalLandPlaysEffect, count);
    value_field!(crate::effects::PreventDamageEffect, amount);
    value_field!(crate::effects::AddManaOfLandProducedTypesEffect, amount);
    value_field!(crate::effects::ConniveEffect, count);
    value_field!(crate::effects::RemoveUpToCountersEffect, max_count);
    value_field!(crate::effects::mana::AddScaledManaEffect, amount);
    // "create an X/X token, where X is the number of creatures destroyed
    // this way" sets the created token's base P/T from the prior result.
    value_field!(crate::effects::SetBasePowerToughnessEffect, power);
    value_field!(crate::effects::SetBasePowerToughnessEffect, toughness);

    if let Some(continuous) = effect.downcast_ref::<crate::effects::ApplyContinuousEffect>() {
        for modification in &continuous.runtime_modifications {
            if let crate::effects::continuous::RuntimeModification::ModifyPowerToughness { power, toughness } = modification {
                visit(power);
                visit(toughness);
            }
        }
    }

    if let Some(incubate) = effect.downcast_ref::<crate::effects::IncubateEffect>() {
        visit(&incubate.amount);
        visit(&incubate.count);
    }
    if let Some(choose) = effect.downcast_ref::<crate::effects::ChooseObjectsEffect>()
        && let Some(count) = &choose.count_value
    {
        visit(count);
    }
    if let Some(search) = effect.downcast_ref::<crate::effects::SearchLibraryEffect>()
        && let Some(position) = &search.library_position_from_top
    {
        visit(position);
    }
}

fn direct_nested_effect_result_references(effect: &Effect) -> Vec<NestedResultReference> {
    let mut references = Vec::new();
    visit_direct_nested_effect_values(effect, &mut |value| {
        collect_nested_result_references(value, &mut references);
    });
    references
}

fn nested_effect_is_exile(effect: &Effect) -> bool {
    if effect
        .downcast_ref::<crate::effects::ExileEffect>()
        .is_some()
    {
        return true;
    }
    if let Some(move_to_zone) = effect.downcast_ref::<crate::effects::MoveToZoneEffect>()
        && move_to_zone.zone == Zone::Exile
    {
        return true;
    }
    if let Some(with_id) = effect.as_with_id() {
        return nested_effect_is_exile(&with_id.effect);
    }
    if let Some(tagged) = effect.as_tagged() {
        return nested_effect_is_exile(&tagged.effect);
    }
    let mut found = false;
    effect.visit_child_effects(&mut |child| {
        if !found && nested_effect_is_exile(child) {
            found = true;
        }
    });
    found
}

fn nested_effect_is_move_to_zone(effect: &Effect) -> bool {
    if effect
        .downcast_ref::<crate::effects::MoveToZoneEffect>()
        .is_some()
    {
        return true;
    }
    if let Some(with_id) = effect.as_with_id() {
        return nested_effect_is_move_to_zone(&with_id.effect);
    }
    if let Some(tagged) = effect.as_tagged() {
        return nested_effect_is_move_to_zone(&tagged.effect);
    }
    let mut found = false;
    effect.visit_child_effects(&mut |child| {
        if !found && nested_effect_is_move_to_zone(child) {
            found = true;
        }
    });
    found
}

fn nested_effect_is_discard(effect: &Effect) -> bool {
    if effect
        .downcast_ref::<crate::effects::DiscardEffect>()
        .is_some()
        || effect
            .downcast_ref::<crate::effects::DiscardHandEffect>()
            .is_some()
    {
        return true;
    }
    if let Some(with_id) = effect.as_with_id() {
        return nested_effect_is_discard(&with_id.effect);
    }
    if let Some(tagged) = effect.as_tagged() {
        return nested_effect_is_discard(&tagged.effect);
    }
    let mut found = false;
    effect.visit_child_effects(&mut |child| {
        if !found && nested_effect_is_discard(child) {
            found = true;
        }
    });
    found
}

fn nested_effect_is_sacrifice(effect: &Effect) -> bool {
    if effect
        .downcast_ref::<crate::effects::SacrificeEffect>()
        .is_some()
        || effect
            .downcast_ref::<crate::effects::SacrificePlayerEffect>()
            .is_some()
        || effect
            .downcast_ref::<crate::effects::SacrificeTargetEffect>()
            .is_some()
    {
        return true;
    }
    if let Some(with_id) = effect.as_with_id() {
        return nested_effect_is_sacrifice(&with_id.effect);
    }
    if let Some(tagged) = effect.as_tagged() {
        return nested_effect_is_sacrifice(&tagged.effect);
    }
    let mut found = false;
    effect.visit_child_effects(&mut |child| {
        if !found && nested_effect_is_sacrifice(child) {
            found = true;
        }
    });
    found
}

fn nested_effect_defines_result_id(effect: &Effect, id: EffectId) -> bool {
    if let Some(with_id) = effect.as_with_id()
        && with_id.id == id
    {
        return true;
    }
    let mut found = false;
    effect.visit_child_effects(&mut |child| {
        if !found && nested_effect_defines_result_id(child, id) {
            found = true;
        }
    });
    found
}

fn nested_effect_can_produce_reference(effect: &Effect, reference: NestedResultReference) -> bool {
    match reference.kind {
        // Move-to-zone effects report the number of objects they actually
        // moved as their scalar outcome. Search/exile procedures are commonly
        // lowered behind a sequence wrapper, so accept that transparent
        // aggregate just as we already accept nested mana producers.
        NestedResultReferenceKind::Outcome
        | NestedResultReferenceKind::Metric(ironsmith_core::EffectMetricSource::Outcome) => {
            effect.contains_mana_production()
                || nested_effect_is_move_to_zone(effect)
                || nested_effect_is_exile(effect)
                || nested_effect_is_discard(effect)
                || nested_effect_is_sacrifice(effect)
        }
        NestedResultReferenceKind::Metric(ironsmith_core::EffectMetricSource::AffectedObjects) => {
            nested_effect_is_move_to_zone(effect)
        }
        NestedResultReferenceKind::PriorMetric {
            action: Some(ironsmith_core::PriorEffectAction::Exiled),
            ..
        } => nested_effect_is_exile(effect),
        NestedResultReferenceKind::PriorMetric {
            source: ironsmith_core::EffectMetricSource::AffectedObjects,
            action: None,
        } => nested_effect_is_move_to_zone(effect) || nested_effect_is_exile(effect),
        _ => false,
    }
}

/// Reference annotation can resolve a pending result value before a typed
/// sequence is lowered recursively. The second annotation pass sees an
/// already-resolved ID and therefore does not assign that ID to the nested
/// producer again. Restore the adjacent producer wrapper for result shapes
/// whose runtime producer is unambiguous.
fn preserve_nested_result_value_links(effects: &mut [Effect], inherited: Option<EffectId>) {
    for consumer_index in 1..effects.len() {
        let references = direct_nested_effect_result_references(&effects[consumer_index]);
        let producer_index = consumer_index - 1;
        for reference in references {
            // A sequence may consume a result from an earlier sentence.
            // For example, a return followed by entry counters equal to a
            // chosen die must not assign the roll's ID to the return.
            if inherited == Some(reference.id) {
                continue;
            }
            if effects[..consumer_index]
                .iter()
                .any(|effect| nested_effect_defines_result_id(effect, reference.id))
            {
                continue;
            }
            if nested_effect_can_produce_reference(&effects[producer_index], reference) {
                effects[producer_index] =
                    Effect::with_id(reference.id.0, effects[producer_index].clone());
                break;
            }
        }
    }
}

fn nested_effect_result_references_deep(
    effect: &Effect,
    references: &mut Vec<NestedResultReference>,
) {
    for reference in direct_nested_effect_result_references(effect) {
        if !references
            .iter()
            .any(|existing| existing.id == reference.id)
        {
            references.push(reference);
        }
    }
    let predicate_reference =
        if let Some(if_effect) = effect.downcast_ref::<crate::effects::IfEffect>() {
            Some((if_effect.condition, &if_effect.predicate))
        } else {
            effect
                .downcast_ref::<crate::effects::ReflexiveTriggerEffect>()
                .map(|reflexive| (reflexive.condition, &reflexive.predicate))
        };
    if let Some((id, predicate)) = predicate_reference
        && !references.iter().any(|existing| existing.id == id)
    {
        let action = match predicate {
            ironsmith_core::EffectPredicate::PriorEffectResult(surface) => Some(surface.action),
            _ => None,
        };
        references.push(NestedResultReference {
            id,
            kind: NestedResultReferenceKind::ResultPredicate { action },
        });
    }
    effect
        .visit_child_effects(&mut |child| nested_effect_result_references_deep(child, references));
}

fn nested_effect_defined_result_ids(effect: &Effect, ids: &mut Vec<EffectId>) {
    if let Some(with_id) = effect.as_with_id()
        && !ids.contains(&with_id.id)
    {
        ids.push(with_id.id);
    }
    effect.visit_child_effects(&mut |child| nested_effect_defined_result_ids(child, ids));
}

fn reference_action(reference: NestedResultReference) -> Option<ironsmith_core::PriorEffectAction> {
    match reference.kind {
        NestedResultReferenceKind::PriorMetric { action, .. }
        | NestedResultReferenceKind::ResultPredicate { action } => action,
        _ => None,
    }
}

/// Every `EffectId` an effect subtree defines (`WithIdEffect`) and references
/// anywhere else (values, result gates, cost links). Read from the typed
/// Debug surface so a consumer field of any effect shape is seen; this is a
/// compile-time consistency scan, not a semantic read.
fn debug_scan_result_ids(effect: &Effect) -> (Vec<EffectId>, Vec<EffectId>) {
    let text = format!("{effect:?}");
    let mut defined = Vec::new();
    let mut referenced = Vec::new();
    let needle = "EffectId(";
    let mut offset = 0;
    while let Some(found) = text[offset..].find(needle) {
        let start = offset + found;
        let digits_start = start + needle.len();
        let digits: String = text[digits_start..]
            .chars()
            .take_while(|ch| ch.is_ascii_digit())
            .collect();
        offset = digits_start;
        let Ok(raw) = digits.parse::<u32>() else {
            continue;
        };
        let id = EffectId(raw);
        let is_definition = text[..start].ends_with("WithIdEffect { id: ");
        let bucket = if is_definition {
            &mut defined
        } else {
            &mut referenced
        };
        if !bucket.contains(&id) {
            bucket.push(id);
        }
    }
    (defined, referenced)
}

fn effect_unproduced_result_ids(effect: &Effect) -> Vec<EffectId> {
    let (defined, referenced) = debug_scan_result_ids(effect);
    referenced
        .into_iter()
        .filter(|id| !defined.contains(id))
        .collect()
}

/// Give every prior-result consumer of a complete ability or spell a
/// producer. A consumer ("this way", "that much", "if you do") whose
/// `EffectId` no `WithIdEffect` anywhere in the program defines would fail
/// at runtime with `EffectNotFound`; some lowering paths (sentence-level
/// sequences, coordinated clauses rebuilt after annotation, segment splits)
/// drop the wrapper the annotation intended. Its antecedent is the nearest
/// earlier instruction performing the named action, else the instruction
/// immediately before it. Only ids with no producer at all are linked, so
/// an existing producer is never shadowed.
pub(crate) fn link_unproduced_result_references_in_program(
    program: &mut crate::resolution::ResolutionProgram,
) {
    let mut defined = Vec::new();
    let mut referenced = Vec::new();
    for segment in &program.segments {
        for effect in segment.default_effects.iter().chain(
            segment
                .self_replacements
                .iter()
                .flat_map(|branch| branch.replacement_effects.iter()),
        ) {
            let (effect_defined, effect_referenced) = debug_scan_result_ids(effect);
            defined.extend(effect_defined);
            referenced.extend(effect_referenced);
        }
    }
    let mut missing: Vec<EffectId> = Vec::new();
    for id in referenced {
        if id != EffectId::ACTIVATION_COUNTER_COST && id != EffectId::ACTIVATION_RESULT_COST
            && !defined.contains(&id) && !missing.contains(&id) {
            missing.push(id);
        }
    }
    if missing.is_empty() {
        return;
    }
    // Default effects of consecutive segments resolve as one instruction
    // list; link across the segment boundary through a flattened view.
    let mut flat: Vec<Effect> = Vec::new();
    let mut lengths = Vec::new();
    for segment in &mut program.segments {
        lengths.push(segment.default_effects.len());
        flat.append(&mut segment.default_effects);
    }
    link_unproduced_result_references_in_list(&mut flat, &mut missing);
    let mut rest = flat.into_iter();
    for (segment, length) in program.segments.iter_mut().zip(lengths) {
        segment.default_effects = rest.by_ref().take(length).collect();
    }
    for segment in &mut program.segments {
        for branch in &mut segment.self_replacements {
            link_unproduced_result_references_in_list(
                &mut branch.replacement_effects,
                &mut missing,
            );
        }
    }
}

/// Link inside the instruction lists an effect owns (a sequence, a result
/// branch, a loop body), returning the rebuilt effect when anything changed.
fn link_unproduced_result_references_in_children(
    effect: &Effect,
    missing: &mut Vec<EffectId>,
) -> Option<Effect> {
    if missing.is_empty() {
        return None;
    }
    let before = missing.len();
    macro_rules! relink_lists {
        ($type:ty, $($field:ident),+) => {
            if let Some(container) = effect.downcast_ref::<$type>() {
                let mut container = container.clone();
                $(link_unproduced_result_references_in_list(&mut container.$field, missing);)+
                return (missing.len() != before).then(|| Effect::new(container));
            }
        };
    }
    if let Some(with_id) = effect.as_with_id() {
        let inner = link_unproduced_result_references_in_children(&with_id.effect, missing)?;
        return Some(Effect::with_id(with_id.id.0, inner));
    }
    if let Some(tagged) = effect.as_tagged() {
        let inner = link_unproduced_result_references_in_children(&tagged.effect, missing)?;
        let mut tagged = tagged.clone();
        tagged.effect = Box::new(inner);
        return Some(Effect::new(tagged));
    }
    relink_lists!(crate::effects::SequenceEffect, effects);
    relink_lists!(crate::effects::IfEffect, then, else_);
    relink_lists!(crate::effects::ConditionalEffect, if_true, if_false);
    relink_lists!(crate::effects::ReflexiveTriggerEffect, effects);
    relink_lists!(crate::effects::MayEffect<Effect>, effects);
    relink_lists!(crate::effects::CollectManaPaymentsEffect<Effect>, effects);
    relink_lists!(crate::effects::BindXValueEffect<Effect>, effects);
    relink_lists!(crate::effects::ForPlayersEffect<Effect>, effects);
    relink_lists!(crate::effects::ForEachObject, effects);
    None
}

fn link_unproduced_result_references_in_list(
    effects: &mut Vec<Effect>,
    missing: &mut Vec<EffectId>,
) {
    if missing.is_empty() {
        return;
    }
    // Inner lists first: an antecedent inside the same body is nearer than
    // anything before that body.
    for effect in effects.iter_mut() {
        if let Some(rebuilt) = link_unproduced_result_references_in_children(effect, missing) {
            *effect = rebuilt;
        }
    }
    for consumer_index in 1..effects.len() {
        let unproduced = effect_unproduced_result_ids(&effects[consumer_index]);
        if !unproduced.iter().any(|id| missing.contains(id)) {
            continue;
        }
        let mut typed = Vec::new();
        nested_effect_result_references_deep(&effects[consumer_index], &mut typed);
        for id in unproduced {
            if !missing.contains(&id) {
                continue;
            }
            let reference = typed
                .iter()
                .copied()
                .find(|reference| reference.id == id)
                .unwrap_or(NestedResultReference {
                    id,
                    kind: NestedResultReferenceKind::ResultPredicate { action: None },
                });
            let adjacent = consumer_index - 1;
            // "Put that many counters on it and draw that many cards": the
            // second "that many" shares the first one's antecedent rather
            // than naming the result of the instruction between them.
            if matches!(reference.kind, NestedResultReferenceKind::Outcome)
                && let Some(shared) = direct_nested_effect_result_references(&effects[adjacent])
                    .into_iter()
                    .find(|prior| {
                        matches!(prior.kind, NestedResultReferenceKind::Outcome)
                            && prior.id != id
                            && !missing.contains(&prior.id)
                    })
                && let Some(rewritten) =
                    rewrite_direct_outcome_reference(&effects[consumer_index], id, shared.id)
            {
                effects[consumer_index] = rewritten;
                missing.retain(|missing_id| *missing_id != id);
                continue;
            }
            // "Destroy all creatures, then create an X/X token, where X is
            // the number of creatures destroyed this way": a result naming
            // its action belongs to the nearest earlier instruction that
            // performs that action, not to an intervening one.
            let producer_index = reference_action(reference)
                .and_then(|action| {
                    (0..consumer_index)
                        .rev()
                        .find(|&index| nested_effect_performs_action(&effects[index], action))
                })
                .unwrap_or(adjacent);
            effects[producer_index] = Effect::with_id(id.0, effects[producer_index].clone());
            missing.retain(|missing_id| *missing_id != id);
        }
    }
}

fn nested_effect_contains<T: 'static>(effect: &Effect) -> bool {
    nested_effect_satisfies(effect, &|candidate| candidate.downcast_ref::<T>().is_some())
}

fn nested_effect_satisfies(effect: &Effect, predicate: &dyn Fn(&Effect) -> bool) -> bool {
    if predicate(effect) { return true; }
    let mut found = false;
    effect.visit_child_effects(&mut |child| {
        if !found && nested_effect_satisfies(child, predicate) { found = true; }
    });
    found
}

fn nested_effect_performs_action(
    effect: &Effect,
    action: ironsmith_core::PriorEffectAction,
) -> bool {
    use ironsmith_core::PriorEffectAction as Action;
    match action {
        Action::Destroyed => {
            nested_effect_contains::<crate::effects::DestroyEffect>(effect)
                || nested_effect_contains::<crate::effects::DestroyNoRegenerationEffect>(effect)
        }
        Action::Exiled => nested_effect_is_exile(effect),
        Action::Discarded => nested_effect_is_discard(effect),
        Action::Sacrificed => nested_effect_is_sacrifice(effect),
        Action::Tapped => nested_effect_contains::<crate::effects::TapEffect>(effect),
        Action::Drawn => nested_effect_contains::<crate::effects::DrawCardsEffect>(effect),
        Action::Milled => nested_effect_contains::<crate::effects::MillEffect>(effect),
        Action::CountersPut => nested_effect_contains::<crate::effects::PutCountersEffect>(effect),
        Action::CountersMoved(kind) => nested_effect_satisfies(effect, &|candidate|
            candidate.downcast_ref::<crate::effects::MoveCountersEffect>()
                .is_some_and(|movement| movement.counter_type == kind)),
        Action::Removed => nested_effect_contains::<crate::effects::RemoveCountersEffect>(effect),
        Action::DealtDamage => nested_effect_contains::<crate::effects::DealDamageEffect>(effect),
        Action::Returned => {
            nested_effect_contains::<crate::effects::ReturnToHandEffect>(effect)
                || nested_effect_is_move_to_zone(effect)
        }
        Action::PutOntoBattlefield | Action::PutIntoGraveyard => {
            nested_effect_is_move_to_zone(effect)
        }
        _ => false,
    }
}

fn rewrite_outcome_reference_in_value(
    value: &Value,
    from: EffectId,
    to: EffectId,
) -> Option<Value> {
    Some(match value {
        Value::EffectValue(id) if *id == from => Value::EffectValue(to),
        Value::EffectValueOffset(id, offset) if *id == from => {
            Value::EffectValueOffset(to, *offset)
        }
        Value::SurfaceHinted { value, hints } => Value::SurfaceHinted {
            value: Box::new(rewrite_outcome_reference_in_value(value, from, to)?),
            hints: hints.clone(),
        },
        Value::Scaled(value, factor) => Value::Scaled(
            Box::new(rewrite_outcome_reference_in_value(value, from, to)?),
            *factor,
        ),
        Value::DividedRoundedDown(value, divisor) => Value::DividedRoundedDown(
            Box::new(rewrite_outcome_reference_in_value(value, from, to)?),
            *divisor,
        ),
        Value::HalfRoundedDown(value) => Value::HalfRoundedDown(Box::new(
            rewrite_outcome_reference_in_value(value, from, to)?,
        )),
        Value::Add(left, right) | Value::Min(left, right) => {
            let new_left = rewrite_outcome_reference_in_value(left, from, to);
            let new_right = rewrite_outcome_reference_in_value(right, from, to);
            if new_left.is_none() && new_right.is_none() {
                return None;
            }
            let left = Box::new(new_left.unwrap_or_else(|| (**left).clone()));
            let right = Box::new(new_right.unwrap_or_else(|| (**right).clone()));
            if matches!(value, Value::Add(..)) {
                Value::Add(left, right)
            } else {
                Value::Min(left, right)
            }
        }
        _ => return None,
    })
}

/// Re-point a consumer's direct "that many" amount from one prior result to
/// another. Only the common single-amount instruction shapes are rewritten;
/// anything else is left for the adjacent-producer link.
fn rewrite_direct_outcome_reference(
    effect: &Effect,
    from: EffectId,
    to: EffectId,
) -> Option<Effect> {
    if let Some(tagged) = effect.as_tagged() {
        let inner = rewrite_direct_outcome_reference(&tagged.effect, from, to)?;
        let mut tagged = tagged.clone();
        tagged.effect = Box::new(inner);
        return Some(Effect::new(tagged));
    }
    macro_rules! rewrite_field {
        ($type:ty, $field:ident) => {
            if let Some(value_effect) = effect.downcast_ref::<$type>() {
                let value = rewrite_outcome_reference_in_value(&value_effect.$field, from, to)?;
                let mut value_effect = value_effect.clone();
                value_effect.$field = value;
                return Some(Effect::new(value_effect));
            }
        };
    }
    rewrite_field!(crate::effects::DealDamageEffect, amount);
    rewrite_field!(crate::effects::DrawCardsEffect, count);
    rewrite_field!(crate::effects::PutCountersEffect, amount);
    rewrite_field!(crate::effects::CreateTokenEffect, count);
    rewrite_field!(crate::effects::DiscardEffect, count);
    rewrite_field!(crate::effects::MillEffect, count);
    rewrite_field!(crate::effects::GainLifeEffect, amount);
    rewrite_field!(crate::effects::LoseLifeEffect, amount);
    rewrite_field!(crate::effects::ScryEffect, count);
    rewrite_field!(crate::effects::SurveilEffect, count);
    None
}

fn lower_source_top_only_choice(
    spec: &ChooseSpec,
    player: PlayerAst,
    ctx: &mut EffectLoweringContext,
    tag_prefix: &str,
) -> Result<(Effect, ChooseSpec), CardTextError> {
    lower_source_edge_choice(spec, player, ctx, tag_prefix, false)
}

/// Select the top (or, with `bottom`, the bottom) matching object of an
/// ordered graveyard or library source.
fn lower_source_edge_choice(
    spec: &ChooseSpec,
    player: PlayerAst,
    ctx: &mut EffectLoweringContext,
    tag_prefix: &str,
    bottom: bool,
) -> Result<(Effect, ChooseSpec), CardTextError> {
    let ChooseSpec::Object(source_filter) = spec.base() else {
        return Err(CardTextError::ParseError(
            "top-of-zone selection requires an object filter".to_string(),
        ));
    };
    let mut filter = source_filter.clone();
    match filter.zone {
        Some(Zone::Graveyard | Zone::Library) => {}
        // This helper is reached only from an AST carrying the lexically
        // proven `source_top_only` marker. A bare "the top N cards" therefore
        // has the same ordered-library source as the explicit "of your
        // library" form; do not make that default available to ordinary
        // object choices.
        None => filter.zone = Some(Zone::Library),
        Some(_) => {
            return Err(CardTextError::ParseError(
                "top-of-zone selection requires an ordered graveyard or library source".to_string(),
            ));
        }
    }
    let chooser = match player {
        PlayerAst::Target => PlayerFilter::Target(Box::new(PlayerFilter::Any)),
        PlayerAst::TargetOpponent => PlayerFilter::Target(Box::new(PlayerFilter::Opponent)),
        player => resolve_non_target_player_filter(player, &current_reference_env(ctx))?,
    };
    // "that player exiles the top card of one of their opponents' libraries"
    // (Shared Fate): the opponents are the acting player's, not the
    // ability controller's.
    if filter.owner == Some(PlayerFilter::Opponent)
        && !matches!(chooser, PlayerFilter::You | PlayerFilter::EffectController | PlayerFilter::Target(_))
    {
        filter.owner = Some(PlayerFilter::OpponentOf(Box::new(chooser.clone())));
    }
    let tag = ctx.next_tag(tag_prefix);
    ctx.last_object_tag = Some(tag.clone());
    let choose = crate::effects::ChooseObjectsEffect::new(filter, spec.count(), chooser, tag.clone())
        .with_count_value_opt(spec.count_value().cloned());
    let choose = Effect::new(if bottom { choose.bottom_only() } else { choose.top_only() });
    Ok((choose, ChooseSpec::tagged(tag)))
}

fn coordinated_introduced_target(effect: &Effect) -> Option<(TagKey, ChooseSpec)> {
    if let Some(with_id) = effect.as_with_id() {
        return coordinated_introduced_target(&with_id.effect);
    }

    let tagged = effect.as_tagged()?;
    let spec = tagged.effect.target_spec()?;
    spec.is_target().then(|| (tagged.tag.clone(), spec.clone()))
}

fn preserve_independent_coordinated_targets(
    mut effects: Vec<Effect>,
    choices: Vec<ChooseSpec>,
) -> (Vec<Effect>, Vec<ChooseSpec>) {
    let mut introduced = Vec::<(TagKey, ChooseSpec)>::new();
    for effect in &effects {
        let Some((tag, spec)) = coordinated_introduced_target(effect) else {
            continue;
        };
        if !introduced.iter().any(|(seen, _)| seen == &tag) {
            introduced.push((tag, spec));
        }
    }

    let has_repeated_spec = introduced
        .iter()
        .enumerate()
        .any(|(idx, (_, spec))| introduced[idx + 1..].iter().any(|(_, later)| later == spec));
    if !has_repeated_spec {
        return (effects, choices);
    }

    // `compile_effects` normally collapses equal choices and compensates by
    // inserting an untagged TargetOnly prelude. In a coordinated clause, two
    // distinctly tagged effects with equal-looking specs introduce two target
    // slots instead. Keep those occurrences and discard only that synthetic
    // prelude; explicit target-only clauses are tagged by the same annotation
    // pass and therefore remain wrapped.
    effects.retain(|effect| {
        effect.as_target_only().is_none_or(|target_only| {
            introduced
                .iter()
                .filter(|(_, spec)| spec == &target_only.target)
                .count()
                < 2
        })
    });

    let mut preserved = introduced
        .iter()
        .map(|(_, spec)| spec.clone())
        .collect::<Vec<_>>();
    for choice in choices {
        if !introduced.iter().any(|(_, spec)| spec == &choice) {
            push_choice(&mut preserved, choice);
        }
    }
    (effects, preserved)
}

fn coordinated_continuous_effect(
    effect: &Effect,
) -> Option<&crate::effects::ApplyContinuousEffect> {
    if let Some(tagged) = effect.as_tagged() {
        return coordinated_continuous_effect(&tagged.effect);
    }
    if let Some(with_id) = effect.as_with_id() {
        return coordinated_continuous_effect(&with_id.effect);
    }
    effect.downcast_ref::<crate::effects::ApplyContinuousEffect>()
}

fn with_coordinated_continuous_duration(effect: &Effect, duration: &Until) -> Option<Effect> {
    if let Some(tagged) = effect.as_tagged() {
        return Some(Effect::new(tagged.with_effect(
            with_coordinated_continuous_duration(&tagged.effect, duration)?,
        )));
    }
    if let Some(with_id) = effect.as_with_id() {
        return Some(Effect::new(crate::effects::WithIdEffect::new(
            with_id.id,
            with_coordinated_continuous_duration(&with_id.effect, duration)?,
        )));
    }
    let mut continuous = effect
        .downcast_ref::<crate::effects::ApplyContinuousEffect>()?
        .clone();
    continuous.until = duration.clone();
    Some(Effect::new(continuous))
}

/// A trailing duration in one coordinated continuous clause scopes every
/// predicate in that clause. Individual grant lowering can leave an earlier
/// arm at the default `Forever` duration (for example, "gains hexproof and
/// indestructible until end of turn"). Carry the typed terminal duration back
/// only when every earlier arm is the same target and has no duration of its
/// own.
pub(super) fn preserve_shared_trailing_coordinated_duration(effects: &mut [Effect]) {
    let trailing_start = crate::slice_primitives::select_last_position(effects, |effect| {
        coordinated_continuous_effect(effect).is_none()
    })
    .map_or(0, |index| index + 1);
    let effects = &mut effects[trailing_start..];
    if effects.len() < 2 {
        return;
    }
    let Some(last_continuous) = effects.last().and_then(coordinated_continuous_effect) else {
        return;
    };
    if last_continuous.until == Until::Forever {
        return;
    }
    let shared_duration = last_continuous.until.clone();
    let shared_target = last_continuous.target.clone();
    let shared_target_spec = last_continuous.target_spec.clone();
    let first_anchor = effects.first().and_then(|effect| {
        effect
            .as_tagged()
            .map(|tagged| tagged.tag.clone())
            .or_else(|| {
                effect
                    .as_with_id()?
                    .effect
                    .as_tagged()
                    .map(|tagged| tagged.tag.clone())
            })
    });
    let earlier_len = effects.len() - 1;
    if !effects[..earlier_len]
        .iter()
        .enumerate()
        .all(|(index, effect)| {
            coordinated_continuous_effect(effect).is_some_and(|continuous| {
                continuous.until == Until::Forever
                    && ((continuous.target == shared_target
                        && continuous.target_spec == shared_target_spec)
                        || (index == 0
                            && first_anchor.as_ref().is_some_and(|anchor| {
                                matches!(
                                    shared_target_spec.as_ref().map(ChooseSpec::base),
                                    Some(ChooseSpec::Tagged(tag)) if tag == anchor
                                )
                            })))
            })
        })
    {
        return;
    }
    for effect in &mut effects[..earlier_len] {
        if let Some(retimed) = with_coordinated_continuous_duration(effect, &shared_duration) {
            *effect = retimed;
        }
    }
}

fn describe_value_for_mode(value: &Value) -> String {
    match value {
        Value::Fixed(amount) => amount.to_string(),
        Value::X => "X".to_string(),
        _ => "that many".to_string(),
    }
}

pub(super) fn bind_source_value_to_damage_source(value: &Value, source: &ChooseSpec) -> Value {
    let bind_spec = |spec: &ChooseSpec| {
        source
            .clone()
            .with_surface_hints(spec.surface_hints().iter().cloned())
    };
    match value {
        Value::SourcePower => Value::PowerOf(Box::new(source.clone())),
        Value::SourceToughness => Value::ToughnessOf(Box::new(source.clone())),
        Value::PowerOf(spec) if matches!(spec.base(), ChooseSpec::Source) => {
            Value::PowerOf(Box::new(bind_spec(spec)))
        }
        Value::ToughnessOf(spec) if matches!(spec.base(), ChooseSpec::Source) => {
            Value::ToughnessOf(Box::new(bind_spec(spec)))
        }
        Value::ManaValueOf(spec) if matches!(spec.base(), ChooseSpec::Source) => {
            Value::ManaValueOf(Box::new(bind_spec(spec)))
        }
        Value::CountersOn(spec, counter_type) if matches!(spec.base(), ChooseSpec::Source) => {
            Value::CountersOn(Box::new(bind_spec(spec)), *counter_type)
        }
        Value::ManaSymbolsInManaCostOf { spec, color }
            if matches!(spec.base(), ChooseSpec::Source) =>
        {
            Value::ManaSymbolsInManaCostOf {
                spec: Box::new(bind_spec(spec)),
                color: *color,
            }
        }
        Value::Add(left, right) => Value::Add(
            Box::new(bind_source_value_to_damage_source(left, source)),
            Box::new(bind_source_value_to_damage_source(right, source)),
        ),
        Value::Scaled(inner, multiplier) => Value::Scaled(
            Box::new(bind_source_value_to_damage_source(inner, source)),
            *multiplier,
        ),
        Value::DividedRoundedDown(inner, divisor) => Value::DividedRoundedDown(
            Box::new(bind_source_value_to_damage_source(inner, source)),
            *divisor,
        ),
        Value::HalfRoundedDown(inner) => {
            Value::HalfRoundedDown(Box::new(bind_source_value_to_damage_source(inner, source)))
        }
        Value::Min(left, right) => Value::Min(
            Box::new(bind_source_value_to_damage_source(left, source)),
            Box::new(bind_source_value_to_damage_source(right, source)),
        ),
        Value::SurfaceHinted { value, hints } => Value::SurfaceHinted {
            value: Box::new(bind_source_value_to_damage_source(value, source)),
            hints: hints.clone(),
        },
        _ => value.clone(),
    }
}

fn bind_explicit_that_card_token_stat_reference(
    value: &Value,
    ctx: &EffectLoweringContext,
) -> Value {
    let reference_tag = ctx
        .last_exiled_collection_tag
        .clone()
        .or_else(|| current_reference_env(ctx).known_last_object_tag().cloned());
    let bind_spec = |spec: &ChooseSpec| {
        if matches!(
            spec.base(),
            ChooseSpec::Tagged(tag)
                if tag.as_str()
                    == crate::tag::CompilerReferenceTag::TokenDynamicThatCard.as_str()
        ) {
            reference_tag
                .as_ref()
                .map(|tag| ChooseSpec::Tagged(tag.clone()))
                .unwrap_or_else(|| spec.clone())
        } else {
            spec.clone()
        }
    };
    match value {
        Value::PowerOf(spec) => Value::PowerOf(Box::new(bind_spec(spec))),
        Value::ToughnessOf(spec) => Value::ToughnessOf(Box::new(bind_spec(spec))),
        Value::ManaSymbolsInManaCostOf { spec, color } => Value::ManaSymbolsInManaCostOf {
            spec: Box::new(bind_spec(spec)),
            color: *color,
        },
        Value::Add(left, right) => Value::Add(
            Box::new(bind_explicit_that_card_token_stat_reference(left, ctx)),
            Box::new(bind_explicit_that_card_token_stat_reference(right, ctx)),
        ),
        Value::Scaled(inner, multiplier) => Value::Scaled(
            Box::new(bind_explicit_that_card_token_stat_reference(inner, ctx)),
            *multiplier,
        ),
        Value::SurfaceHinted { value, hints } => Value::SurfaceHinted {
            value: Box::new(bind_explicit_that_card_token_stat_reference(value, ctx)),
            hints: hints.clone(),
        },
        _ => value.clone(),
    }
}

fn bind_iterated_value_to_choose_spec(value: &Value, spec: &ChooseSpec) -> Value {
    match value {
        Value::PowerOf(inner) if matches!(inner.base(), ChooseSpec::Iterated) => {
            Value::PowerOf(Box::new(spec.clone()))
        }
        Value::ToughnessOf(inner) if matches!(inner.base(), ChooseSpec::Iterated) => {
            Value::ToughnessOf(Box::new(spec.clone()))
        }
        Value::ManaValueOf(inner) if matches!(inner.base(), ChooseSpec::Iterated) => {
            Value::ManaValueOf(Box::new(spec.clone()))
        }
        Value::ManaSymbolsInManaCostOf { spec: inner, color }
            if matches!(inner.base(), ChooseSpec::Iterated) =>
        {
            Value::ManaSymbolsInManaCostOf {
                spec: Box::new(spec.clone()),
                color: *color,
            }
        }
        Value::Add(left, right) => Value::Add(
            Box::new(bind_iterated_value_to_choose_spec(left, spec)),
            Box::new(bind_iterated_value_to_choose_spec(right, spec)),
        ),
        Value::Scaled(inner, multiplier) => Value::Scaled(
            Box::new(bind_iterated_value_to_choose_spec(inner, spec)),
            *multiplier,
        ),
        Value::DividedRoundedDown(inner, divisor) => Value::DividedRoundedDown(
            Box::new(bind_iterated_value_to_choose_spec(inner, spec)),
            *divisor,
        ),
        Value::HalfRoundedDown(inner) => {
            Value::HalfRoundedDown(Box::new(bind_iterated_value_to_choose_spec(inner, spec)))
        }
        Value::Min(left, right) => Value::Min(
            Box::new(bind_iterated_value_to_choose_spec(left, spec)),
            Box::new(bind_iterated_value_to_choose_spec(right, spec)),
        ),
        Value::SurfaceHinted { value, hints } => Value::SurfaceHinted {
            value: Box::new(bind_iterated_value_to_choose_spec(value, spec)),
            hints: hints.clone(),
        },
        _ => value.clone(),
    }
}

fn choose_spec_owned_by_iterated_player(spec: &ChooseSpec) -> bool {
    match spec {
        ChooseSpec::SurfaceHinted { spec, .. }
        | ChooseSpec::Target(spec)
        | ChooseSpec::WithCount(spec, _)
        | ChooseSpec::WithCountValue(spec, _, _) => choose_spec_owned_by_iterated_player(spec),
        ChooseSpec::Object(filter) | ChooseSpec::All(filter) => {
            matches!(filter.owner, Some(PlayerFilter::IteratedPlayer))
                || filter
                    .any_of
                    .iter()
                    .any(|filter| matches!(filter.owner, Some(PlayerFilter::IteratedPlayer)))
        }
        _ => false,
    }
}

/// The result tag reference annotation reserved for this object-producing
/// effect, or a fresh one. Later references ("when that token dies") were
/// resolved against the reserved tag, so the producer must carry it too.
pub(super) fn reserved_or_fresh_result_tag(
    ctx: &mut EffectLoweringContext,
    prefix: &str,
) -> TagKey {
    ctx.take_reserved_object_result_tag(prefix)
        .unwrap_or_else(|| ctx.next_tag(prefix))
}

fn reserved_or_next_object_tag(ctx: &mut EffectLoweringContext, prefix: &str) -> TagKey {
    let prefix_with_sep = format!("{prefix}_");
    ctx.take_reserved_object_result_tag(prefix)
        .or_else(|| {
            ctx.last_object_tag
                .clone()
                .filter(|tag| tag.as_str().starts_with(&prefix_with_sep))
        })
        .unwrap_or_else(|| ctx.next_tag(prefix))
}

fn prevention_target_from_non_choice_target(
    target: &TargetAst,
    ctx: &EffectLoweringContext,
) -> Result<ironsmith_core::PreventionTarget, CardTextError> {
    match target {
        TargetAst::Player(PlayerFilter::You, _) => Ok(ironsmith_core::PreventionTarget::You),
        TargetAst::Player(PlayerFilter::Any, _) => Ok(ironsmith_core::PreventionTarget::Players),
        // "Prevent all damage that would be dealt by <source>": every
        // recipient, permanent or player, is protected.
        TargetAst::ObjectOrPlayer(filter, PlayerFilter::Any, None)
            if *filter == crate::filter::ObjectFilter::default() =>
        {
            Ok(ironsmith_core::PreventionTarget::All)
        }
        TargetAst::Object(filter, explicit_target_span, _) if explicit_target_span.is_none() => {
            Ok(ironsmith_core::PreventionTarget::PermanentsMatching(
                resolve_it_tag(filter, &current_reference_env(ctx))?,
            ))
        }
        TargetAst::ObjectOrPlayer(filter, PlayerFilter::You, explicit_target_span)
            if explicit_target_span.is_none() =>
        {
            Ok(ironsmith_core::PreventionTarget::YouAndPermanentsMatching(
                resolve_it_tag(filter, &current_reference_env(ctx))?,
            ))
        }
        _ => Err(CardTextError::ParseError(
            "unsupported prevent-all damage protected target with source filter".to_string(),
        )),
    }
}

fn resolve_tagged_top_library_condition(
    condition: &crate::ConditionExpr,
    ctx: &EffectLoweringContext,
) -> Result<crate::ConditionExpr, CardTextError> {
    match condition {
        crate::ConditionExpr::TaggedObjectIsTopOfLibrary { tag, player } => {
            let resolved_tag = if tag.as_str() == "__last_revealed__" {
                ctx.last_revealed_tag.clone().ok_or_else(|| {
                    CardTextError::ParseError(
                        "unable to resolve last revealed card without prior reveal".to_string(),
                    )
                })?
            } else if tag.as_str() == crate::tag::CompilerReferenceTag::It.as_str() {
                ctx.last_object_tag.clone().ok_or_else(|| {
                    CardTextError::ParseError(
                        "unable to resolve 'it' without prior reference".to_string(),
                    )
                })?
            } else {
                tag.clone()
            };
            Ok(crate::ConditionExpr::TaggedObjectIsTopOfLibrary {
                tag: resolved_tag,
                player: player.clone(),
            })
        }
        crate::ConditionExpr::Not(inner) => Ok(crate::ConditionExpr::Not(Box::new(
            resolve_tagged_top_library_condition(inner, ctx)?,
        ))),
        crate::ConditionExpr::And(left, right) => Ok(crate::ConditionExpr::And(
            Box::new(resolve_tagged_top_library_condition(left, ctx)?),
            Box::new(resolve_tagged_top_library_condition(right, ctx)?),
        )),
        crate::ConditionExpr::Or(left, right) => Ok(crate::ConditionExpr::Or(
            Box::new(resolve_tagged_top_library_condition(left, ctx)?),
            Box::new(resolve_tagged_top_library_condition(right, ctx)?),
        )),
        _ => Ok(condition.clone()),
    }
}

fn target_is_bare_it(target: &TargetAst) -> bool {
    match target {
        TargetAst::Tagged(tag, _) => tag.as_str() == crate::tag::CompilerReferenceTag::It.as_str(),
        TargetAst::Object(filter, _, _) => {
            let mut identity = filter.clone();
            identity.source_surface = None;
            identity == ObjectFilter::tagged(crate::tag::CompilerReferenceTag::It.key())
        }
        TargetAst::WithCount(inner, _) | TargetAst::WithCountValue(inner, _, _) => {
            target_is_bare_it(inner)
        }
        _ => false,
    }
}

fn target_is_any_damage_target(target: &TargetAst) -> bool {
    match target {
        TargetAst::AnyTarget(_)
        | TargetAst::AnyOtherTarget(_)
        | TargetAst::ObjectOrPlayer(_, _, _) => true,
        TargetAst::WithCount(inner, _) | TargetAst::WithCountValue(inner, _, _) => {
            target_is_any_damage_target(inner)
        }
        _ => false,
    }
}

pub fn compile_effect(
    effect: &EffectAst,
    ctx: &mut EffectLoweringContext,
) -> Result<(Vec<Effect>, Vec<ChooseSpec>), CardTextError> {
    compile_effect_inner(effect, ctx)
}

fn compile_effect_inner(
    effect: &EffectAst,
    ctx: &mut EffectLoweringContext,
) -> Result<(Vec<Effect>, Vec<ChooseSpec>), CardTextError> {
    let inherited_result = ctx.last_effect_id;
    if let EffectAst::SubjectVerb(subject_verb) = effect {
        return compile_subject_verb_effect(subject_verb, ctx);
    }
    if let EffectAst::GreatestManaValueTieBreakExile {
        contenders_tag,
        exiled_tag,
    } = effect
    {
        // CR 608.2c: the round is repeated, by the tied players only, while
        // two or more of them share the greatest mana value.
        let contenders: crate::tag::TagKey = contenders_tag.clone().into();
        let exiled: crate::tag::TagKey = exiled_tag.clone().into();
        let card_tag = ctx.next_tag("tie_break_card");
        let round = Effect::for_players(
            crate::target::PlayerFilter::TaggedPlayer(contenders.clone()),
            vec![Effect::exile_top_of_library_player(
                Value::Fixed(1),
                crate::target::PlayerFilter::IteratedPlayer,
                card_tag,
                Some(exiled.clone()),
            )],
        );
        let narrow_id = ctx.next_effect_id();
        let narrow = Effect::with_id(
            narrow_id.0,
            Effect::new(crate::effects::KeepGreatestManaValuePlayersEffect::new(
                contenders.clone(),
                exiled,
            )),
        );
        let repeat = Effect::new(crate::effects::RepeatProcessEffect::new(
            vec![round, narrow],
            narrow_id,
            crate::effect::EffectPredicate::Value(crate::effect::Comparison::GreaterThan(1)),
        ));
        return Ok((
            vec![
                Effect::new(crate::effects::TagPlayersEffect::new(
                    crate::target::PlayerFilter::Any,
                    contenders,
                )),
                repeat,
            ],
            Vec::new(),
        ));
    }
    if let EffectAst::RollDieKeepHighestPlayers { sides, keep, tag } = effect {
        let players: crate::tag::TagKey = tag.clone().into();
        return Ok((
            vec![
                Effect::new(crate::effects::TagPlayersEffect::new(
                    crate::target::PlayerFilter::Any,
                    players.clone(),
                )),
                Effect::new(crate::effects::RollDieKeepHighestPlayersEffect::new(
                    players,
                    *sides,
                    keep.clone(),
                )),
            ],
            Vec::new(),
        ));
    }
    if let EffectAst::GrantPlayTaggedUntilPlayerNextEndStep {
        tag,
        player,
        allow_land,
        without_paying_mana_cost,
    } = effect
    {
        let player_filter =
            resolve_non_target_player_filter(*player, &current_reference_env(ctx))?;
        let resolved_tag: crate::tag::TagKey =
            if tag.as_str() == crate::tag::CompilerReferenceTag::It.as_str() {
                ctx.last_object_tag.clone().ok_or_else(|| {
                    CardTextError::ParseError(
                        "until-next-end-step permission has no card antecedent".to_string(),
                    )
                })?
            } else {
                tag.clone().into()
            };
        let duration = crate::effects::GrantPlayTaggedDuration::UntilPlayerNextEndStep;
        let mut effects = vec![Effect::new(crate::effects::GrantPlayTaggedEffect::new(
            resolved_tag.clone(),
            player_filter.clone(),
            duration,
            *allow_land,
            ironsmith_core::value_model::ManaSpendMode::Normal,
        ))];
        if *without_paying_mana_cost {
            let mut free =
                crate::effects::GrantTaggedSpellFreeCastUntilEndOfTurnEffect::new(
                    resolved_tag,
                    player_filter,
                );
            free.duration = duration;
            effects.push(Effect::new(free));
        }
        return Ok((effects, Vec::new()));
    }
    if let EffectAst::SolveCase = effect {
        return Ok((
            vec![Effect::new(crate::effects::SolveCaseEffect::new())],
            Vec::new(),
        ));
    }
    if let EffectAst::ChoosePlayerOption(choice) = effect {
        return Ok((vec![Effect::new(choice.clone())], Vec::new()));
    }
    if let EffectAst::NoteObjectNames(note)=effect{
        let mut note=note.clone();let refs=current_reference_env(ctx);
        note.object=resolve_choose_spec_it_tag(&note.object,&refs)?;
        note.for_object=resolve_choose_spec_it_tag(&note.for_object,&refs)?;
        let choices=note.object.is_target().then(||note.object.clone()).into_iter().collect();
        return Ok((vec![Effect::new(note)],choices));
    }
    if let EffectAst::TagLastDamageSource(capture) = effect {
        return Ok((vec![Effect::new(capture.clone())], Vec::new()));
    }
    if let EffectAst::CreateCards { selection,count,player,zone,library_position,operation_label,result_tag } = effect {
        use crate::model::ast::CardCreationSelectionAst as Selection;
        let graph_scope=crate::supplied_card_definitions::creation_scope();
        let admitted_names=crate::supplied_card_definitions::admitted_names();
        let definitions=if graph_scope.is_some(){Vec::new()}else{crate::supplied_card_definitions::definitions()};
        let mut names=std::collections::HashSet::new();
        if admitted_names.iter().any(|name|!names.insert(name.trim().to_lowercase())) {
            return Err(CardTextError::ParseError("supplied real-card definition names are ambiguous".into()));
        }
        let (selections,mut choices)=match selection {
            Selection::ChosenName=>{
                let tag=ctx.last_card_name_choice_tag.clone().ok_or_else(||CardTextError::ParseError("real-card creation has no concrete card-name choice producer".into()))?;
                (vec![ironsmith_core::CardCreationSelection::ChosenName{tag}],Vec::new())
            },
            Selection::Named(name)=>{
                if !admitted_names.iter().any(|candidate|candidate.trim().eq_ignore_ascii_case(name.trim())) {
                    return Err(CardTextError::ParseError(format!("no supplied real-card definition named {name}")));
                }
                (vec![ironsmith_core::CardCreationSelection::Named(name.clone())],Vec::new())
            },
            Selection::AllNamed(names)=>{
                if names.is_empty()||names.iter().any(|name|!admitted_names.iter().any(|candidate|candidate.trim().eq_ignore_ascii_case(name.trim()))){return Err(CardTextError::ParseError("real-card batch contains an unsupplied name".into()));}
                (names.iter().cloned().map(ironsmith_core::CardCreationSelection::Named).collect(),Vec::new())
            },
            Selection::RandomMatching {filter,independent}=>(vec![ironsmith_core::CardCreationSelection::RandomMatching{filter:resolve_it_tag(filter,&current_reference_env(ctx))?,independent:*independent}],Vec::new()),
            Selection::Duplicate(target)=>{let (target,choices)=resolve_target_spec_with_choices(target,&current_reference_env(ctx))?;(vec![ironsmith_core::CardCreationSelection::Duplicate(target)],choices)},
            // Conjure names a catalog card; the engine resolves it at runtime.
            Selection::Catalog(name)=>(vec![ironsmith_core::CardCreationSelection::Catalog(name.clone())],Vec::new()),
        };
        let count=resolve_value_it_tag(count,&current_reference_env(ctx))?;
        let (player,player_choices)=LoweredSubject::resolve_actor(*player,ctx,true,true,true)?.into_parts();
        choices.extend(player_choices);
        let mut creations=selections.into_iter().map(|selection|Effect::new(ironsmith_core::CreateCardsEffect {definition_scope:graph_scope.as_ref().map(|(scope,_)|*scope),definition_refs:graph_scope.as_ref().map(|(_,refs)|refs.clone()).unwrap_or_default(),definitions:definitions.clone(),selection,count:count.clone(),player:player.clone(),zone:*zone,library_position:*library_position,operation_label:operation_label.clone()})).collect::<Vec<_>>();
        let creation=if creations.len()==1{creations.remove(0)}else{Effect::new(crate::effects::SequenceEffect::coordinated(creations))};
        let tagged=Effect::new(crate::effects::TaggedEffect {tag:result_tag.key.clone(),effect:Box::new(creation),outcome_only:true,action:Some(ironsmith_core::PriorEffectAction::Affected)});
        let output=if let Some(label)=operation_label {
            Effect::new(crate::effects::NamedActionProgramEffect {label:label.clone(),player,effects:vec![tagged],completion:ironsmith_core::effect::NamedActionProgramCompletion::ProgramCompleted,objects:Some(crate::target::ChooseSpec::Tagged(result_tag.key.clone()))})
        }else{tagged};
        return Ok((vec![output],choices));
    }
    if let EffectAst::UnblockSoleBlockedAttackers(unblock) = effect {
        return Ok((vec![Effect::new(unblock.clone())], Vec::new()));
    }
    if let EffectAst::GrantPayLifeManaAbilityUntilEndOfTurn(grant) = effect {
        return Ok((vec![Effect::new(grant.clone())], Vec::new()));
    }
    if let EffectAst::RollAndStoreDieResults(roll) = effect {
        return Ok((vec![Effect::new(roll.clone())], Vec::new()));
    }
    if let EffectAst::RerollStoredDieResults(reroll) = effect {
        return Ok((vec![Effect::new(reroll.clone())], Vec::new()));
    }
    if let EffectAst::DeclareBlockersByRandomPilesThisTurn = effect {
        return Ok((
            vec![Effect::new(
                ironsmith_core::DeclareBlockersByRandomPilesThisTurnEffect::new(),
            )],
            Vec::new(),
        ));
    }
    if let EffectAst::UnblockSoleBlockedAttackersOf { blocker } = effect {
        let (blocker, _choices) =
            resolve_target_spec_with_choices(blocker, &current_reference_env(ctx))?;
        return Ok((
            vec![Effect::new(
                crate::effects::UnblockSoleBlockedAttackersEffect::new(blocker),
            )],
            Vec::new(),
        ));
    }
    if let EffectAst::BlockAttackerOfChoice {
        blocker,
        attackers,
        optional,
    } = effect
    {
        let (blocker, _choices) =
            resolve_target_spec_with_choices(blocker, &current_reference_env(ctx))?;
        return Ok((
            vec![Effect::new(crate::effects::BlockAttackerOfChoiceEffect::new(
                blocker,
                attackers.clone(),
                *optional,
            ))],
            Vec::new(),
        ));
    }
    if let EffectAst::RevealSourceInHandUntilOwnersNextTurn(reveal) = effect {
        return Ok((vec![Effect::new(reveal.clone())], Vec::new()));
    }
    if let EffectAst::PlayWithHandRevealed(reveal) = effect {
        let mut reveal = reveal.clone();
        // "that player" names the discourse player (a chosen target, or the
        // participant of an enclosing loop).
        if reveal.player == PlayerFilter::IteratedPlayer {
            reveal.player =
                resolve_non_target_player_filter(PlayerAst::That, &current_reference_env(ctx))?;
        }
        return Ok((vec![Effect::new(reveal)], Vec::new()));
    }
    if let EffectAst::CoinFlipLifeStakes { opponent, initial_stakes } = effect {
        let (opponent, choices) =
            resolve_target_spec_with_choices(opponent, &current_reference_env(ctx))?;
        return Ok((
            vec![Effect::new(crate::effects::CoinFlipLifeStakesEffect::new(
                opponent,
                *initial_stakes,
            ))],
            choices,
        ));
    }
    if let EffectAst::ExchangeBlocks { blockers, attackers } = effect {
        let (blockers, _choices) =
            resolve_target_spec_with_choices(blockers, &current_reference_env(ctx))?;
        let exchange = crate::effects::ExchangeBlocksEffect::new(blockers);
        return Ok((
            vec![Effect::new(if *attackers { exchange.between_attackers() } else { exchange })],
            Vec::new(),
        ));
    }
    if let EffectAst::TagSplicedCards { spell, tag } = effect {
        let (spell, _choices) =
            resolve_target_spec_with_choices(spell, &current_reference_env(ctx))?;
        return Ok((
            vec![Effect::new(crate::effects::TagSplicedCardsEffect::new(
                spell,
                tag.clone(),
            ))],
            Vec::new(),
        ));
    }
    if let EffectAst::RegisterDamageCounterReplacement {
        player,
        counter_type,
        object,
        expiry,
    } = effect
    {
        let (object, _choices) =
            resolve_target_spec_with_choices(object, &current_reference_env(ctx))?;
        return Ok((
            vec![Effect::new(
                crate::effects::RegisterDamageCounterReplacementEffect::new(
                    player.clone(),
                    *counter_type,
                    object,
                    *expiry,
                ),
            )],
            Vec::new(),
        ));
    }
    if let EffectAst::NoteCounters { object, tag } = effect {
        let (object, _choices) =
            resolve_target_spec_with_choices(object, &current_reference_env(ctx))?;
        return Ok((
            vec![Effect::new(crate::effects::NoteCountersEffect::new(
                object,
                tag.clone(),
            ))],
            Vec::new(),
        ));
    }
    if let EffectAst::PutTriggeringCounterKind {
        placer_from_trigger,
        target,
        one_of_each,
    } = effect
    {
        let (spec, choices) =
            resolve_target_spec_with_choices(target, &current_reference_env(ctx))?;
        // "one of each of those kinds": a fixed single counter of the
        // triggering kind rather than the triggering amount.
        let amount = if *one_of_each {
            crate::effect::Value::Fixed(1)
        } else {
            crate::effect::Value::EventValue(crate::effect::EventValueSpec::Amount)
        };
        let mut placement = crate::effects::PutCountersEffect::new(
            crate::object::CounterType::PlusOnePlusOne,
            amount,
            spec,
        )
        .with_counter_kind_from_trigger();
        placement.placer_from_trigger = *placer_from_trigger;
        return Ok((vec![Effect::new(placement)], choices));
    }
    if let EffectAst::RetainSpellChoices { target, controller_tag } = effect {
        let (spec, choices) =
            resolve_target_spec_with_choices(target, &current_reference_env(ctx))?;
        return Ok((
            vec![Effect::new(crate::effects::RetainSpellChoicesEffect::new(
                spec,
                controller_tag.clone(),
            ))],
            choices,
        ));
    }
    if let EffectAst::PutRetainedSpellCopyOntoStack { target } = effect {
        let (spec, choices) =
            resolve_target_spec_with_choices(target, &current_reference_env(ctx))?;
        return Ok((
            vec![Effect::new(
                crate::effects::PutRetainedSpellCopyOntoStackEffect::new(spec),
            )],
            choices,
        ));
    }
    if let EffectAst::ControlVotesThisTurn = effect {
        return Ok((
            vec![Effect::new(crate::effects::ControlVotesThisTurnEffect::new())],
            Vec::new(),
        ));
    }
    if let EffectAst::SetDayNight(designation) = effect {
        return Ok((
            vec![Effect::new(crate::effects::SetDayNightEffect::new(*designation))],
            Vec::new(),
        ));
    }
    if let EffectAst::LookAtTopCardsAsViewer {
        library_owner,
        viewer,
        count,
        tag,
    } = effect
    {
        let mut look = crate::effects::LookAtTopCardsEffect::new(
            library_owner.clone(),
            count.clone(),
            tag.clone(),
        );
        look.viewer = viewer.clone();
        return Ok((vec![Effect::new(look)], Vec::new()));
    }
    if let EffectAst::PlayerLooksAtTopCardsOfLibrary {
        viewer,
        library_owner,
        count,
        tag,
    } = effect
    {
        let owner = LoweredSubject::resolve_library_owner(*library_owner, ctx, true, true, false)?;
        let viewer = LoweredSubject::resolve_actor(*viewer, ctx, true, true, true)?;
        let resolved_tag = if tag.as_str() == crate::tag::CompilerReferenceTag::It.as_str() {
            ctx.next_tag("revealed")
        } else {
            tag.clone().into()
        };
        ctx.last_object_tag = Some(resolved_tag.clone());
        let mut look = crate::effects::LookAtTopCardsEffect::new(
            owner.clone_player_filter(),
            count.clone(),
            resolved_tag,
        );
        look.viewer = viewer.clone_player_filter();
        let mut choices = owner.into_choices();
        choices.extend(viewer.into_choices());
        return Ok((vec![Effect::new(look)], choices));
    }
    if let EffectAst::RevealContestWinnerMayChangeTriggeringTargets {
        doesnt_trigger_same_named_sources,
    } = effect
    {
        // Every player reveals; the contenders narrow to those whose card has
        // the greatest mana value, and only a sole winner may choose new
        // targets for the triggering spell or ability (CR 115.7d).
        let contenders = ctx.next_tag("reveal_contenders");
        let revealed = ctx.next_tag("reveal_contest_card");
        let narrow_id = ctx.next_effect_id();
        let triggering = crate::tag::CompilerReferenceTag::TriggeringSource.key();
        let mut retarget = crate::effects::RetargetStackObjectEffect::new(ChooseSpec::Tagged(
            triggering.clone(),
        ))
        .with_chooser(PlayerFilter::IteratedPlayer);
        if *doesnt_trigger_same_named_sources {
            retarget = retarget.without_triggering_same_named_sources();
        }
        return Ok((
            vec![
                Effect::new(crate::effects::TagTriggeringSourceEffect::new(triggering)),
                Effect::new(crate::effects::TagPlayersEffect::new(
                    PlayerFilter::Any,
                    contenders.clone(),
                )),
                Effect::for_players(
                    PlayerFilter::TaggedPlayer(contenders.clone()),
                    vec![Effect::reveal_top_cards(
                        PlayerFilter::IteratedPlayer,
                        Value::Fixed(1),
                        revealed.clone(),
                    )],
                ),
                Effect::with_id(
                    narrow_id.0,
                    Effect::new(crate::effects::KeepGreatestManaValuePlayersEffect::new(
                        contenders.clone(),
                        revealed,
                    )),
                ),
                Effect::if_then(
                    narrow_id,
                    crate::effect::EffectPredicate::Value(crate::effect::Comparison::Equal(1)),
                    vec![Effect::for_players(
                        PlayerFilter::TaggedPlayer(contenders),
                        vec![Effect::new(retarget)],
                    )],
                ),
            ],
            Vec::new(),
        ));
    }
    if let EffectAst::GrantTapUncontrolledLandsForMana = effect {
        return Ok((
            vec![Effect::new(
                crate::effects::GrantTapUncontrolledLandsForManaEffect::new(PlayerFilter::You),
            )],
            Vec::new(),
        ));
    }
    if let EffectAst::GrantLoyaltyActivationAllowance { target, scope, allowance } = effect {
        let (scope, choices) = if let Some(target) = target {
            let (spec, choices) = resolve_target_spec_with_choices(target, &current_reference_env(ctx))?;
            (ironsmith_core::LoyaltyActivationScope::Objects(spec), choices)
        } else { (scope.clone(), Vec::new()) };
        return Ok((
            vec![Effect::new(crate::effects::GrantLoyaltyActivationAllowanceEffect::new(scope, *allowance))],
            choices,
        ));
    }
    if let EffectAst::CastFaceDownUsingActivationMana { player, filter, turn_face_up_before_action } = effect {
        return Ok((vec![Effect::new(crate::effects::CastFaceDownUsingActivationManaEffect { player: player.clone(), filter: filter.clone(), turn_face_up_before_action: *turn_face_up_before_action })], Vec::new()));
    }
    if let EffectAst::RegisterExtraDieReplacement { player, chooser, additional } = effect {
        let (spec, choices) = resolve_target_spec_with_choices(player, &current_reference_env(ctx))?;
        return Ok((vec![Effect::new(crate::effects::RegisterExtraDieReplacementEffect {
            player: spec, chooser: chooser.clone(), additional: *additional,
        })], choices));
    }
    if let EffectAst::NoteActivationManaPayment = effect {
        return Ok((vec![Effect::new(crate::effects::NoteActivationManaPaymentEffect::default())], Vec::new()));
    }
    if let EffectAst::NoteActivationManaType = effect {
        return Ok((vec![Effect::note_activation_mana_type()], Vec::new()));
    }
    if let EffectAst::NoteTriggeringCreatureType = effect {
        return Ok((vec![Effect::note_triggering_creature_type()], Vec::new()));
    }
    if let EffectAst::ChooseFriendsOrFoes { friends, foes } = effect {
        return Ok((
            vec![Effect::new(crate::effects::ChooseFriendsOrFoesEffect::new(
                friends.key().clone(),
                foes.key().clone(),
            ))],
            Vec::new(),
        ));
    }
    if let EffectAst::PayToEndThisEffect { cost } = effect {
        return Ok((
            vec![Effect::new(
                crate::effects::GrantEndThisEffectPaymentEffect::new(
                    PlayerFilter::You,
                    cost.clone(),
                ),
            )],
            Vec::new(),
        ));
    }
    if let EffectAst::ResolvesDespiteIllegalTargets = effect {
        return Ok((
            vec![crate::effect::Effect::resolves_despite_illegal_targets()],
            Vec::new(),
        ));
    }
    if let EffectAst::RestartGame {
        cards_left_in_exile,
        source_surface,
    } = effect
    {
        let mut payload = crate::effects::RestartGameEffect::new(cards_left_in_exile.clone());
        if let Some(surface) = source_surface {
            payload = payload.with_source_surface(surface.clone());
        }
        let mut runtime_effect = Effect::new(payload);
        if ctx.auto_tag_object_targets && cards_left_in_exile.is_some() {
            let tag = ctx.next_tag("restarted");
            runtime_effect = runtime_effect.tag(tag.clone());
            ctx.last_object_tag = Some(tag);
        }
        return Ok((vec![runtime_effect], Vec::new()));
    }
    if let EffectAst::PlaySubgame { nonwinner_effects } = effect {
        let (compiled, choices) =
            compile_effects_in_iterated_player_context(nonwinner_effects, ctx, None)?;
        return Ok((
            vec![Effect::new(crate::effects::PlaySubgameEffect::new(
                compiled,
            ))],
            choices,
        ));
    }
    if let EffectAst::ControlFlow(control) = effect {
        return compile_compiler_control_flow(control, ctx);
    }
    if let EffectAst::Coordination(coordination) = effect {
        if coordination.kind == crate::model::CoordinationKindAst::Disjunction {
            let mut lowered_modes = Vec::with_capacity(coordination.members.len());
            let mut choices = Vec::new();
            for member in &coordination.members {
                let (effects, member_choices) = compile_effects(&member.effects, ctx)?;
                choices.extend(member_choices);
                lowered_modes.push(crate::effect::EffectMode {
                    source_text: String::new(),
                    effects,
                });
            }
            let choose = crate::effects::ChooseModeEffect::choose_one(lowered_modes);
            return Ok((vec![Effect::new(choose)], choices));
        }

        let flattened = coordination.effects().cloned().collect::<Vec<_>>();
        let (mut effects, choices) = compile_effects(&flattened, ctx)?;
        preserve_nested_result_value_links(&mut effects, inherited_result);
        let comma_then_boundaries = coordination
            .boundaries
            .iter()
            .filter(|boundary| {
                boundary.operator == crate::model::CoordinationOperatorAst::CommaThen
            })
            .count();
        if comma_then_boundaries > 0 {
            let sequence = if comma_then_boundaries == coordination.boundaries.len()
                && comma_then_boundaries > 1
            {
                crate::effects::SequenceEffect::repeated_comma_then(effects)
            } else {
                crate::effects::SequenceEffect::comma_then(effects)
            };
            return Ok((vec![Effect::new(sequence)], choices));
        }
        if coordination.kind == crate::model::CoordinationKindAst::Sequence {
            return Ok((effects, choices));
        }
        let (mut effects, choices) = preserve_independent_coordinated_targets(effects, choices);
        preserve_shared_trailing_coordinated_duration(&mut effects);
        return Ok((
            vec![Effect::new(crate::effects::SequenceEffect::coordinated(
                effects,
            ))],
            choices,
        ));
    }
    if let EffectAst::CollectManaPayments { effects } = effect {
        let (effects, choices) = compile_effects(effects, ctx)?;
        return Ok((vec![Effect::new(crate::effects::CollectManaPaymentsEffect::new(effects))], choices));
    }
    if let EffectAst::BindX { value, effects } = effect {
        let value = resolve_value_it_tag(value, &current_reference_env(ctx))?;
        // The body's X is this binding, not a later instruction's result.
        let saved_announced_x = ctx.has_announced_x;
        ctx.has_announced_x = true;
        let compiled = compile_effects(effects, ctx);
        ctx.has_announced_x = saved_announced_x;
        let (effects, choices) = compiled?;
        return Ok((
            vec![Effect::new(crate::effects::BindXValueEffect::new(value, effects))],
            choices,
        ));
    }
    let sequence = match effect {
        EffectAst::Sequence { effects } => Some(effects.clone()),
        EffectAst::WithExiledSpell { effects } => {
            Some(ironsmith_compiler_resolve::tag_support::bind_exiled_spell_follow_up(effects))
        }
        _ => None,
    };
    if let Some(sequence) = sequence {
        let (mut effects, choices) = super::compile_effects_owned(sequence, ctx)?;
        preserve_nested_result_value_links(&mut effects, inherited_result);
        return Ok((effects, choices));
    }
    if let EffectAst::CommaThen { effects } = effect {
        let (mut effects, choices) = compile_effects(effects, ctx)?;
        preserve_nested_result_value_links(&mut effects, inherited_result);
        return Ok((
            vec![Effect::new(crate::effects::SequenceEffect::comma_then(
                effects,
            ))],
            choices,
        ));
    }
    if let EffectAst::SourceSentence {
        effects,
        leading_then,
        starting_with_controller,
    } = effect
    {
        // SourceSentence is compiler-only provenance used to keep one Oracle
        // sentence together while references are resolved. It has no
        // separate runtime effect; lower its typed children in order.
        let (mut effects, choices) = compile_effects(effects, ctx)?;
        preserve_nested_result_value_links(&mut effects, inherited_result);
        if *starting_with_controller {
            super::prepared_effects::preserve_starting_player_order(&mut effects);
        }
        if *leading_then {
            return Ok((
                vec![Effect::new(
                    crate::effects::SequenceEffect::sentence_leading_then(effects),
                )],
                choices,
            ));
        }
        return Ok((effects, choices));
    }
    if let EffectAst::ResultBranchLabel { label, effects } = effect {
        let (mut effects, choices) = compile_effects(effects, ctx)?;
        preserve_nested_result_value_links(&mut effects, inherited_result);
        return Ok((
            vec![Effect::new(crate::effects::SequenceEffect::result_labeled(
                effects,
                label.clone(),
            ))],
            choices,
        ));
    }
    if let EffectAst::Coordinated {
        effects,
        leading_duration,
        result_conjunction,
    } = effect
    {
        // A coordinated clause establishes its own target-reference scope.
        // Always tag object targets here so a later member of the same clause
        // binds to the newly introduced target rather than an antecedent from
        // an activated cost or an earlier instruction.
        let saved_force_auto_tag_object_targets = ctx.force_auto_tag_object_targets;
        let saved_auto_tag_object_targets = ctx.auto_tag_object_targets;
        ctx.force_auto_tag_object_targets = true;
        let compiled = compile_effects(effects, ctx);
        ctx.force_auto_tag_object_targets = saved_force_auto_tag_object_targets;
        ctx.auto_tag_object_targets = saved_auto_tag_object_targets;
        let (mut effects, choices) = compiled?;
        preserve_nested_result_value_links(&mut effects, inherited_result);
        let (mut effects, choices) = preserve_independent_coordinated_targets(effects, choices);
        // A single declaration before a nested "have base P/T and gain
        // ...", followed by "and become ...", governs all three changes.
        // The nested pair already consumes the synthetic target prelude.
        // Bind the type change to its result, preserving the legal subset.
        if *leading_duration
            && let [prelude, pair, last] = effects.as_mut_slice()
            && let Some(declaration) = prelude.as_target_only()
            && let Some(pair) = pair.downcast_ref::<crate::effects::SequenceEffect>()
            && let [base, grant] = pair.effects.as_slice()
            && let Some(base) = base.as_tagged()
            && let Some(set) = coordinated_continuous_effect(&base.effect)
            && set.resolve_set_pt_values_at_resolution
            && set.target_spec.as_ref() == Some(&declaration.target)
            && let Some(grant) = coordinated_continuous_effect(grant)
            && matches!(grant.target_spec.as_ref(), Some(ChooseSpec::Tagged(tag)) if tag == &base.tag)
            && let Some(wrapper) = last.as_tagged()
            && let Some(change) = wrapper.effect.downcast_ref::<crate::effects::ApplyContinuousEffect>()
            && change.target_spec == set.target_spec
            && change.until == set.until
        {
            let mut change = change.clone();
            change.target_spec = Some(ChooseSpec::Tagged(base.tag.clone()));
            *last = Effect::new(wrapper.with_effect(Effect::new(change)));
        }
        // "Sacrifice it and create ... equal to its power" refers to the
        // antecedent permanent even if the sacrifice fails. A result clause
        // such as "if you do" still depends on the actual sacrifice.
        if !*result_conjunction
            && let [first, second] = effects.as_mut_slice()
            && let Some(tagged) = first.downcast_ref::<crate::effects::TaggedEffect>()
            && let Some(sacrifice) = tagged.effect.downcast_ref::<crate::effects::SacrificeTargetEffect>()
            && let ChooseSpec::Object(filter) = sacrifice.target.base()
            && let [reference] = filter.tagged_constraints.as_slice()
            && reference.relation == crate::filter::TaggedOpbjectRelation::SameObjectId
            && let Some(create) = second.downcast_ref::<crate::effects::CreateTokenEffect>()
            && let Value::PowerOf(spec) | Value::ToughnessOf(spec) = create.count.unhinted()
            && matches!(spec.base(), ChooseSpec::Tagged(tag) if tag == &tagged.tag)
        {
            use ironsmith_core::tag::TagKeyWalk;
            let mut create = create.clone();
            create.count.map_tag_keys(&mut |key| {
                if *key == tagged.tag {
                    *key = reference.tag.clone();
                }
            });
            *second = Effect::new(create);
        }
        if !*leading_duration {
            preserve_shared_trailing_coordinated_duration(&mut effects);
        }
        let sequence = if *result_conjunction {
            crate::effects::SequenceEffect::result_conjunction(effects, *leading_duration)
        } else if *leading_duration {
            crate::effects::SequenceEffect::coordinated_with_leading_duration(effects)
        } else {
            crate::effects::SequenceEffect::coordinated(effects)
        };
        return Ok((vec![Effect::new(sequence)], choices));
    }
    if let EffectAst::ObjectChoices(ObjectChoiceEffectAst::ChooseOneOf { chooser, modes }) = effect
    {
        use crate::effect::EffectMode;
        // "... unless that player discards two cards or sacrifices a
        // creature": when every alternative is performed by the same named
        // player, that player chooses which one to perform (CR 101.4-style
        // choice by the acting player), not the ability's controller.
        let chooser = if *chooser == PlayerFilter::You
            && let Some(actor) = common_choose_one_mode_actor(modes)
            && let Ok(filter) = resolve_non_target_player_filter(actor, &current_reference_env(ctx))
            && !matches!(filter, PlayerFilter::You)
        {
            filter
        } else {
            // An explicit modal chooser is bound before any mode changes the
            // last-object antecedent (for example, by creating an Aura).
            match resolve_choose_spec_it_tag(&ChooseSpec::Player(chooser.clone()), &current_reference_env(ctx))? {
                ChooseSpec::Player(player) => player,
                _ => return Err(CardTextError::ParseError("modal chooser did not resolve to a player".into())),
            }
        };
        let mut lowered_modes = Vec::with_capacity(modes.len());
        let mut choices = Vec::new();
        for mode in modes {
            let (mode_effects, mode_choices) = compile_effects(&mode.effects, ctx)?;
            for choice in mode_choices {
                push_choice(&mut choices, choice);
            }
            lowered_modes.push(EffectMode {
                source_text: mode.description.clone(),
                effects: mode_effects,
            });
        }
        // "Search your library for a creature card, reveal it, put it into
        // your hand or graveyard, then shuffle." (Dina's Guidance): two
        // otherwise identical searches differing only in the found card's
        // destination are one search whose destination the searcher picks
        // after revealing the card (not a mode chosen before searching).
        if let Some(effects) = merge_search_destination_alternatives(&lowered_modes) {
            return Ok((effects, choices));
        }
        // `EffectAst::ObjectChoices(ObjectChoiceEffectAst::ChooseOneOf)` represents an instruction-level choice
        // made while the effect resolves. Printed modal spell/ability blocks
        // have their own document AST and deliberately lower without a
        // chooser so their modes are announced before targets. Keeping the
        // chooser explicit here prevents inline "A or B" instructions from
        // being mistaken for casting-time modal choices.
        let mut choose =
            crate::effects::ChooseModeEffect::choose_one(lowered_modes).with_chooser(chooser);
        // These are resolution-time instruction choices, not authored modal
        // blocks. Preserve their supplied prompt labels in the typed model so
        // raw artifact and native conversion receive the same metadata.
        if modes.iter().all(|mode| !mode.description.trim().is_empty()) {
            choose.decision_labels = modes.iter().map(|mode|mode.description.clone()).collect();
        }
        return Ok((vec![Effect::new(choose)], choices));
    }
    if let EffectAst::ObjectChoices(ObjectChoiceEffectAst::ChooseOneOfAtRandom { modes }) = effect {
        use crate::effect::EffectMode;
        let mut lowered_modes = Vec::with_capacity(modes.len());
        let mut choices = Vec::new();
        for mode in modes {
            let (mode_effects, mode_choices) = compile_effects(&mode.effects, ctx)?;
            for choice in mode_choices {
                push_choice(&mut choices, choice);
            }
            lowered_modes.push(EffectMode {
                source_text: mode.description.clone(),
                effects: mode_effects,
            });
        }
        // A random resolution-time choice draws exactly one mode from the
        // game RNG. The explicit chooser keeps it a resolution-time choice
        // (a chooser-less mode choice is announced while casting, 601.2b);
        // the random flag means no player is actually prompted.
        let choose = crate::effects::ChooseModeEffect::choose_one(lowered_modes)
            .with_chooser(PlayerFilter::You)
            .with_random_mode_choice();
        return Ok((vec![Effect::new(choose)], choices));
    }
    if let EffectAst::ObjectChoices(ObjectChoiceEffectAst::VillainousChoice {
        player,
        player_surface,
        modes,
    }) = effect
    {
        use crate::effect::EffectMode;
        let mut lowered_modes = Vec::with_capacity(modes.len());
        let mut choices = Vec::new();
        for mode in modes {
            let (mode_effects, mode_choices) = compile_effects(&mode.effects, ctx)?;
            for choice in mode_choices {
                push_choice(&mut choices, choice);
            }
            lowered_modes.push(EffectMode {
                source_text: mode.description.clone(),
                effects: mode_effects,
            });
        }
        return Ok((
            vec![Effect::villainous_choice(
                player.clone(),
                player_surface.clone(),
                lowered_modes,
            )],
            choices,
        ));
    }
    if let EffectAst::Conditionals(ConditionalEffectAst::IfEffectDidNotHappen {
        effect,
        otherwise,
    }) = effect
    {
        let id = ctx.next_effect_id();
        let (mut lowered, mut choices) = compile_effect(effect, ctx)?;
        let observed_unique_clash =
            control_flow_handlers::try_assign_effect_result_id_for_unique_producer(
                &mut lowered,
                crate::model::visit::TerminalResultProducer::Clash,
                id,
            );
        let inner = lowered.pop().ok_or_else(|| {
            CardTextError::ParseError(
                "if-effect-did-not-happen requires a single nested effect".to_string(),
            )
        })?;
        if !lowered.is_empty() {
            return Err(CardTextError::ParseError(
                "if-effect-did-not-happen nested effect must lower to a single effect".to_string(),
            ));
        }
        let wrapped = if observed_unique_clash {
            inner
        } else {
            Effect::with_id(id.0, inner)
        };
        ctx.last_effect_id = Some(id);
        let (otherwise_effects, otherwise_choices) = compile_effects(otherwise, ctx)?;
        for choice in otherwise_choices {
            push_choice(&mut choices, choice);
        }
        let fallback = Effect::if_then(id, EffectPredicate::DidNotHappen, otherwise_effects);
        return Ok((vec![wrapped, fallback], choices));
    }
    if let EffectAst::Conditionals(ConditionalEffectAst::IfEffectResult {
        effect,
        predicate,
        if_true,
    }) = effect
    {
        let id = ctx.next_effect_id();
        let (mut lowered, mut choices) = compile_effect(effect, ctx)?;
        let inner = lowered.pop().ok_or_else(|| {
            CardTextError::ParseError(
                "if-effect-result requires a single nested effect".to_string(),
            )
        })?;
        if !lowered.is_empty() {
            return Err(CardTextError::ParseError(
                "if-effect-result nested effect must lower to a single effect".to_string(),
            ));
        }
        let wrapped = Effect::with_id(id.0, inner);
        ctx.last_effect_id = Some(id);
        let (if_true_effects, if_true_choices) = compile_effects(if_true, ctx)?;
        for choice in if_true_choices {
            push_choice(&mut choices, choice);
        }
        let conditional = Effect::if_then(id, predicate.clone(), if_true_effects);
        return Ok((vec![wrapped, conditional], choices));
    }
    let outcome_only = matches!(effect, EffectAst::TagAffected { .. });
    if let EffectAst::TagAffected { effect, tag } | EffectAst::TagReferenced { effect, tag } =
        effect
    {
        let wraps_plural_exile_collection = matches!(
            effect.as_ref(),
            EffectAst::SubjectVerb(SubjectVerbEffectAst {
                action: SubjectVerbActionAst::ZoneMoves(ZoneMoveActionAst::ExileAll { .. }),
                ..
            })
        );
        // This wrapper is itself the authoritative outcome tag. Letting the
        // nested action auto-tag its object result first creates two nested
        // tags, and the outer group tag can then overwrite the explicit
        // primary alias used by linked fanout filters. A coordinated
        // choose-target prelude is the deliberate exception: its shared
        // `__chosen_objects__` wrapper aggregates independently addressable
        // target slots, so each explicit TargetOnly action must keep its
        // inner `targeted_N` tag.
        let preserves_explicit_chosen_target_slot = tag.as_str()
            == crate::tag::CompilerReferenceTag::ChosenObjects.as_str()
            && matches!(
                effect.as_ref(),
                EffectAst::SubjectVerb(SubjectVerbEffectAst {
                    action: SubjectVerbActionAst::TargetOnly {
                        explicit_declaration: true,
                        ..
                    },
                    ..
                })
            );
        let saved_auto_tag_object_targets = ctx.auto_tag_object_targets;
        if !preserves_explicit_chosen_target_slot {
            ctx.auto_tag_object_targets = false;
        }
        let compiled = compile_effect(effect, ctx);
        ctx.auto_tag_object_targets = saved_auto_tag_object_targets;
        let (mut lowered, choices) = compiled?;
        let inner = lowered.pop().ok_or_else(|| {
            CardTextError::ParseError("tag-affected requires a single nested effect".to_string())
        })?;
        // A single semantic action can lower with target/capture preludes
        // before its executable effect. Keep those preludes outside the
        // wrapper and tag only the final action's actual outcome.
        fn is_target_or_capture_prelude(effect: &Effect) -> bool {
            if let Some(tagged) = effect.downcast_ref::<crate::effects::TaggedEffect>() {
                // A tagged target prelude ("destroy target artifact if ...")
                // still only announces the target.
                return is_target_or_capture_prelude(&tagged.effect);
            }
            effect
                .downcast_ref::<crate::effects::TargetOnlyEffect>()
                .is_some()
                || effect
                    .downcast_ref::<crate::effects::TagMatchingObjectsEffect>()
                    .is_some()
                // A nontargeted/random exile first selects its source card.
                // Only the following move contributes to the affected set.
                || effect.downcast_ref::<crate::effects::ChooseObjectsEffect>().is_some()
        }
        if !lowered.iter().all(is_target_or_capture_prelude) {
            return Err(CardTextError::ParseError(
                "tag-affected nested effect may only have target or capture preludes".to_string(),
            ));
        }
        ctx.last_object_tag = Some(tag.clone().into());
        if wraps_plural_exile_collection && is_sentence_helper_exiled_collection_tag(tag) {
            // The explicit outcome wrapper suppresses the nested ExileAll
            // action's automatic tag. Preserve the collection facts that the
            // automatic path would have recorded so a following plural cast
            // permission remains plural as well.
            ctx.last_exiled_collection_tag = Some(tag.clone().into());
            ctx.last_exiled_collection_is_plural = true;
        }
        lowered.push(if outcome_only {
            inner.tag_all(tag.clone())
        } else {
            inner.tag(tag.clone())
        });
        return Ok((lowered, choices));
    }
    if let EffectAst::ManaRestricted {
        effects,
        restrictions,
    } = effect
    {
        let mut compiled_effects = Vec::new();
        let mut choices = Vec::new();
        for child in effects {
            let (mut child_effects, mut child_choices) = compile_effect(child, ctx)?;
            compiled_effects.append(&mut child_effects);
            choices.append(&mut child_choices);
        }
        let restrictions = restrictions
            .iter()
            .cloned()
            .map(|restriction| {
                restriction.try_map_effects(&mut |effect| {
                    crate::lowering_support::lower_compiler_child_effect(effect)
                })
            })
            .collect::<Result<Vec<_>, _>>()?;
        return Ok((
            vec![Effect::mana_restricted(compiled_effects, restrictions)],
            choices,
        ));
    }
    if let EffectAst::ForEach(ForEachEffectAst::AnnouncedTargetSlotRange {
        target_spec, start, count, target_action, riders,
    }) = effect {
        let (target_spec, _) = resolve_target_spec_with_choices(
            target_spec, &current_reference_env(ctx),
        )?;
        let EffectAst::SubjectVerb(SubjectVerbEffectAst {
            action: SubjectVerbActionAst::ZoneMoves(ZoneMoveActionAst::Destroy {
                no_regeneration, creature_destroyed_this_way_surface, ..
            }), ..
        }) = target_action.as_ref() else {
            return Err(CardTextError::UnsupportedLine(
                "ordered target slot action is not a destroy instruction".into(),
            ));
        };
        let destroy = if *no_regeneration {
            Effect::new(crate::effects::DestroyNoRegenerationEffect::with_spec(
                ChooseSpec::Iterated,
            ).with_creature_destroyed_this_way_surface(*creature_destroyed_this_way_surface))
        } else {
            Effect::new(crate::effects::DestroyEffect::with_spec(ChooseSpec::Iterated))
        };
        // The spell's target was already validated at the start of resolution.
        // An illegal slot skips only its target-dependent action, not the
        // untargeted rider printed after it.
        let mut body = vec![Effect::conditional_only(
            ironsmith_core::Condition::TargetMatches(ObjectFilter::default()),
            vec![destroy],
        )];
        let (mut rider_effects, rider_choices) = compile_effects(riders, ctx)?;
        if !rider_choices.is_empty() {
            return Err(CardTextError::UnsupportedLine(
                "ordered target rider unexpectedly declared another target".into(),
            ));
        }
        body.append(&mut rider_effects);
        return Ok((vec![Effect::new(ironsmith_core::ForEachAnnouncedTargetSlotEffect {
            target_spec,
            start: start.clone(),
            count: count.clone(),
            effects: body,
        })], Vec::new()));
    }
    if let EffectAst::ForEach(ForEachEffectAst::RepeatEffects { count, effects }) = effect {
        // "For each counter ... exile up to one target ... until ...":
        // announce a single set, fixing the upper bound when targets are chosen.
        if matches!(count.unhinted(), Value::CountersOnSource(_))
            && let [body] = effects.as_slice()
            && let EffectAst::SubjectVerb(SubjectVerbEffectAst {
                action: SubjectVerbActionAst::ZoneMoves(ZoneMoveActionAst::ExileUntilSourceLeaves {
                    target: TargetAst::WithCount(inner, bound), ..
                }), ..
            }) = body
            && *bound == ironsmith_core::ChoiceCount::up_to(1)
            && matches!(inner.as_ref(), TargetAst::Object(_, Some(_), _))
        {
            let mut action = body.clone();
            if let EffectAst::SubjectVerb(SubjectVerbEffectAst {
                action: SubjectVerbActionAst::ZoneMoves(ZoneMoveActionAst::ExileUntilSourceLeaves { target, .. }), ..
            }) = &mut action {
                *target = TargetAst::WithCountValue(
                    inner.clone(), ironsmith_core::ChoiceCount::up_to_dynamic_x(), count.clone(),
                );
            }
            return compile_effect(&action, ctx);
        }
        let repeats_manifest_dread = matches!(
            effects.as_slice(),
            [EffectAst::SubjectVerb(SubjectVerbEffectAst {
                action: SubjectVerbActionAst::KeywordActions(KeywordActionAst::ManifestDread),
                ..
            })]
        );
        let hoisted_result_tag = (ctx.auto_tag_object_targets && repeats_manifest_dread)
            .then(|| reserved_or_next_object_tag(ctx, "manifested"));
        // "For each blue mana symbol in the mana costs of the revealed cards,
        // ...": the count reads the antecedent current before the repeated
        // body runs, not a tag the body later produces.
        let count = {
            use ironsmith_core::tag::TagKeyWalk;
            let mut names_it = false;
            let mut probe = count.clone();
            probe.map_tag_keys(&mut |tag| {
                names_it |= tag.as_str() == crate::tag::CompilerReferenceTag::It.as_str();
            });
            if names_it && ctx.last_object_tag.is_some() {
                resolve_value_it_tag(count, &current_reference_env(ctx))
                    .unwrap_or_else(|_| count.clone())
            } else {
                count.clone()
            }
        };
        let saved_auto_tag_object_targets = ctx.auto_tag_object_targets;
        if hoisted_result_tag.is_some() {
            // The repeated action's results form one provenance set for a
            // following plural reference. Tag the aggregate RepeatEffects
            // outcome, rather than overwriting the tag once per iteration.
            ctx.auto_tag_object_targets = false;
        }
        let mut compiled_effects = Vec::new();
        let mut choices = Vec::new();
        for child in effects {
            let (mut child_effects, mut child_choices) = compile_effect(child, ctx)?;
            compiled_effects.append(&mut child_effects);
            choices.append(&mut child_choices);
        }
        ctx.auto_tag_object_targets = saved_auto_tag_object_targets;
        let mut repeated = Effect::repeat_effects(count.clone(), compiled_effects);
        if let Some(tag) = hoisted_result_tag {
            repeated = repeated.tag(tag.clone());
            ctx.last_object_tag = Some(tag);
        }
        return Ok((vec![repeated], choices));
    }
    if let EffectAst::Votes(VoteEffectAst::BidLife {
        target,
        starting_bid,
        winner_effects,
        opponent,
        controller_must_win,
    }) = effect
    {
        let refs = current_reference_env(ctx);
        // "You and target spell's controller bid life": the other bidder
        // is read before the reward clauses can move the antecedent.
        let opponent = (*opponent)
            .map(|player| resolve_non_target_player_filter(player, &refs))
            .transpose()?;
        let (target_spec, mut choices) = match target {
            Some(target) => {
                let (spec, choices) = resolve_target_spec_with_choices(target, &refs)?;
                (Some(spec), choices)
            }
            None => (None, Vec::new()),
        };
        let (winner_effects, winner_choices) = compile_effects(winner_effects, ctx)?;
        for choice in winner_choices {
            push_choice(&mut choices, choice);
        }
        let starting_bid = match starting_bid {
            Some(amount) => crate::effects::LifeBidStart::Fixed(*amount),
            None => crate::effects::LifeBidStart::ControllerChooses,
        };
        let mut bid = crate::effects::BidLifeEffect::new(
            ChooseSpec::Source,
            starting_bid,
            winner_effects,
        );
        bid.target = target_spec;
        bid.opponent = opponent;
        bid.controller_must_win = *controller_must_win;
        return Ok((vec![Effect::new(bid)], choices));
    }
    if let EffectAst::Votes(VoteEffectAst::SecretChoiceStart {
        options,
        participants,
        object_choice,
    }) = effect
    {
        let secret_choice = if let Some(object_choice) = object_choice {
            crate::effects::SecretChoiceEffect::new_objects(
                participants.clone(),
                object_choice.clone(),
            )
        } else {
            crate::effects::SecretChoiceEffect::new(options.clone(), participants.clone())
        };
        return Ok((vec![Effect::new(secret_choice)], Vec::new()));
    }
    if let EffectAst::Votes(VoteEffectAst::SecretChoiceReveal) = effect {
        return Ok((Vec::new(), Vec::new()));
    }
    if let EffectAst::Permissions(
        PermissionEffectAst::MayCastMatchingSpellWithoutPayingManaCost {
            player,
            zone_owner,
            filter,
            zone,
            payment,
        },
    ) = effect
    {
        let resolved_filter = resolve_it_tag(filter, &current_reference_env(ctx))?;
        let player = resolve_non_target_player_filter(*player, &current_reference_env(ctx))?;
        let zone_owner =
            resolve_non_target_player_filter(*zone_owner, &current_reference_env(ctx))?;
        return Ok((
            vec![Effect::new({
                let mut effect =
                    crate::effects::MayCastMatchingSpellWithoutPayingManaCostEffect::new(
                        player,
                        resolved_filter,
                        *zone,
                    )
                    .with_zone_owner(zone_owner);
                effect.payment = payment.clone();
                effect
            })],
            Vec::new(),
        ));
    }
    if matches!(
        effect,
        EffectAst::ForEach(ForEachEffectAst::RepeatThisProcess)
            | EffectAst::ForEach(ForEachEffectAst::RepeatThisProcessOnce)
            | EffectAst::ForEach(ForEachEffectAst::RepeatThisProcessExcludingPriorChoices)
            | EffectAst::ForEach(ForEachEffectAst::RepeatThisProcessAdditional { .. })
    ) {
        return Err(CardTextError::ParseError(
            "unsupported repeat this process effect tail".to_string(),
        ));
    }
    if let EffectAst::SelfReplacement {
        predicate,
        if_true,
        if_false,
        attach_to_previous_ability: false,
    } = effect
    {
        // Nested inside another branch, "... instead" is an ordinary choice
        // between the replacement and the default at that point.
        let (mut effects, choices) = compile_effect(
            &EffectAst::Conditionals(ConditionalEffectAst::Conditional {
                predicate: predicate.clone(),
                if_true: if_true.clone(),
                if_false: if_false.clone(),
            }),
            ctx,
        )?;
        if let [only] = effects.as_mut_slice()
            && let Some(conditional) = only.downcast_ref::<crate::effects::ConditionalEffect>()
        {
            *only = Effect::new(
                conditional
                    .clone()
                    .with_surface(ironsmith_core::ConditionalSurface::Instead),
            );
            return Ok((effects, choices));
        }
        return Err(CardTextError::ParseError(
            "unsupported nested self-replacement effect".to_string(),
        ));
    }
    if matches!(effect, EffectAst::SelfReplacement { .. }) {
        return Err(CardTextError::ParseError(
            "unsupported nested self-replacement effect".to_string(),
        ));
    }
    if let Some(compiled) = try_compile_effect_via_handlers(effect, ctx)? {
        return Ok(compiled);
    }

    Err(CardTextError::InvariantViolation(format!(
        "missing compile-effect dispatch route for effect variant: {effect:?}"
    )))
}

fn compile_compiler_control_flow(
    control: &crate::model::CompilerControlFlowAst,
    ctx: &mut EffectLoweringContext,
) -> Result<(Vec<Effect>, Vec<ChooseSpec>), CardTextError> {
    use crate::model::{CompilerDurationAst, ControlFlowNodeAst, ControlPredicateAst};

    fn apply_duration_scope(effects: &mut [EffectAst], duration: &CompilerDurationAst) -> usize {
        let (until, restriction_surface) = match duration {
            CompilerDurationAst::ThisTurn | CompilerDurationAst::UntilEndOfTurn => (
                Until::EndOfTurn,
                crate::effect::RestrictionDurationSurface::LeadingUntilEndOfTurn,
            ),
            CompilerDurationAst::UntilEndOfCombat => (
                Until::EndOfCombat,
                crate::effect::RestrictionDurationSurface::Default,
            ),
            CompilerDurationAst::UntilNextTurn => (
                Until::YourNextTurn,
                crate::effect::RestrictionDurationSurface::LeadingUntilYourNextTurn,
            ),
            _ => return 0,
        };

        fn apply(
            effects: &mut [EffectAst],
            until: &Until,
            restriction_surface: crate::effect::RestrictionDurationSurface,
        ) -> usize {
            let mut changed = 0;
            for effect in effects {
                if let EffectAst::SubjectVerb(subject_verb) = effect {
                    match &mut subject_verb.action {
                        SubjectVerbActionAst::StatChanges(StatChangeActionAst::Pump {
                            duration,
                            ..
                        })
                        | SubjectVerbActionAst::StatChanges(StatChangeActionAst::PumpForEach {
                            duration,
                            ..
                        })
                        | SubjectVerbActionAst::StatChanges(StatChangeActionAst::PumpAll {
                            duration,
                            ..
                        })
                        | SubjectVerbActionAst::StatChanges(
                            StatChangeActionAst::PumpByLastEffect { duration, .. },
                        )
                        | SubjectVerbActionAst::Characteristics(
                            CharacteristicActionAst::SetBasePowerToughness { duration, .. },
                        )
                        | SubjectVerbActionAst::Characteristics(
                            CharacteristicActionAst::BecomeBasePtCreature { duration, .. },
                        )
                        | SubjectVerbActionAst::Characteristics(
                            CharacteristicActionAst::SetBasePower { duration, .. },
                        )
                        | SubjectVerbActionAst::Characteristics(
                            CharacteristicActionAst::SetBaseToughness { duration, .. },
                        )
                        | SubjectVerbActionAst::Characteristics(
                            CharacteristicActionAst::BecomeBasicLandType { duration, .. },
                        )
                        | SubjectVerbActionAst::Characteristics(
                            CharacteristicActionAst::BecomeBasicLandTypeChoice { duration, .. },
                        )
                        | SubjectVerbActionAst::Characteristics(
                            CharacteristicActionAst::BecomeCreatureTypeChoice { duration, .. },
                        )
                        | SubjectVerbActionAst::Characteristics(
                            CharacteristicActionAst::ChangeText { duration, .. },
                        ) | SubjectVerbActionAst::Characteristics(
                            CharacteristicActionAst::BecomeColorChoice { duration, .. },
                        )
                        | SubjectVerbActionAst::Characteristics(
                            CharacteristicActionAst::BecomeCopy { duration, .. },
                        )
                        | SubjectVerbActionAst::Characteristics(
                            CharacteristicActionAst::BecomeAuraEnchantment { duration, .. },
                        )
                        | SubjectVerbActionAst::StatChanges(StatChangeActionAst::MakeColorless {
                            duration,
                            ..
                        })
                        | SubjectVerbActionAst::Characteristics(
                            CharacteristicActionAst::AddColors { duration, .. },
                        )
                        | SubjectVerbActionAst::Characteristics(
                            CharacteristicActionAst::AddCardTypes { duration, .. },
                        )
                        | SubjectVerbActionAst::Characteristics(
                            CharacteristicActionAst::SetCardTypes { duration, .. },
                        )
                        | SubjectVerbActionAst::StatChanges(
                            StatChangeActionAst::RemoveCardTypes { duration, .. },
                        )
                        | SubjectVerbActionAst::StatChanges(
                            StatChangeActionAst::RemoveSupertypes { duration, .. },
                        )
                        | SubjectVerbActionAst::Characteristics(
                            CharacteristicActionAst::AddSubtypes { duration, .. },
                        )
                        | SubjectVerbActionAst::StatChanges(
                            StatChangeActionAst::RemoveSubtypes { duration, .. },
                        )
                        | SubjectVerbActionAst::Characteristics(
                            CharacteristicActionAst::SetCreatureSubtypes { duration, .. },
                        )
                        | SubjectVerbActionAst::Characteristics(
                            CharacteristicActionAst::AddAllSubtypesOfFamily { duration, .. },
                        )
                        | SubjectVerbActionAst::StatChanges(
                            StatChangeActionAst::RemoveAllSubtypesOfFamily { duration, .. },
                        )
                        | SubjectVerbActionAst::Characteristics(
                            CharacteristicActionAst::SetColors { duration, .. },
                        )
                        | SubjectVerbActionAst::Grants(GrantActionAst::GrantAbilitiesToTarget {
                            duration,
                            ..
                        })
                        | SubjectVerbActionAst::Grants(GrantActionAst::GrantAbilitiesAll {
                            duration,
                            ..
                        })
                        | SubjectVerbActionAst::StatChanges(
                            StatChangeActionAst::RemoveAbilitiesAll { duration, .. },
                        )
                        | SubjectVerbActionAst::Grants(GrantActionAst::GrantAbilitiesChoiceAll {
                            duration,
                            ..
                        })
                        | SubjectVerbActionAst::Grants(
                            GrantActionAst::GrantAbilitiesChoiceToTarget { duration, .. },
                        )
                        | SubjectVerbActionAst::StatChanges(
                            StatChangeActionAst::RemoveAbilitiesFromTarget { duration, .. },
                        )
                        | SubjectVerbActionAst::DamagePrevention(
                            DamagePreventionActionAst::PreventAllDamageToTarget {
                                duration, ..
                            },
                        )
                        | SubjectVerbActionAst::DamagePrevention(
                            DamagePreventionActionAst::PreventAllDamageToTargetFromSourceFilter {
                                duration,
                                ..
                            },
                        )
                        | SubjectVerbActionAst::DamagePrevention(
                            DamagePreventionActionAst::PreventAllDamageFromSourceFilter {
                                duration,
                                ..
                            },
                        )
                        | SubjectVerbActionAst::DamagePrevention(
                            DamagePreventionActionAst::PreventAllCombatDamage { duration },
                        )
                        | SubjectVerbActionAst::DamagePrevention(
                            DamagePreventionActionAst::PreventAllCombatDamageToYou {
                                duration, ..
                            },
                        ) => {
                            *duration = until.clone();
                            changed += 1;
                        }
                        SubjectVerbActionAst::Grants(GrantActionAst::GrantToTarget {
                            duration,
                            ..
                        })
                        | SubjectVerbActionAst::Grants(GrantActionAst::GrantBySpec {
                            duration,
                            ..
                        }) => {
                            *duration = match until {
                                Until::EndOfTurn => crate::grant::GrantDuration::UntilEndOfTurn,
                                Until::YourNextTurn => {
                                    crate::grant::GrantDuration::UntilYourNextTurn
                                }
                                Until::YourNextTurnEnd => {
                                    crate::grant::GrantDuration::UntilYourNextTurnEnd
                                }
                                _ => crate::grant::GrantDuration::Forever,
                            };
                            changed += 1;
                        }
                        SubjectVerbActionAst::Cant {
                            duration,
                            duration_surface,
                            ..
                        } => {
                            *duration = until.clone();
                            *duration_surface = restriction_surface;
                            changed += 1;
                        }
                        _ => {}
                    }
                }
                crate::model::visit::for_each_nested_effects_mut(effect, true, |nested| {
                    changed += apply(nested, until, restriction_surface);
                });
            }
            changed
        }

        apply(effects, &until, restriction_surface)
    }

    let program_effects = |index: usize| -> Result<&[EffectAst], CardTextError> {
        control
            .program(index)
            .map(|program| program.effects.as_slice())
            .ok_or_else(|| {
                CardTextError::InvariantViolation(format!(
                    "control-flow program {index} is out of range"
                ))
            })
    };
    match &control.node {
        ControlFlowNodeAst::Condition {
            condition,
            consequence_program,
            alternative_program,
            reflexive,
        } => {
            let consequence = program_effects(*consequence_program)?.to_vec();
            let alternative = alternative_program
                .map(|index| program_effects(index).map(<[EffectAst]>::to_vec))
                .transpose()?
                .unwrap_or_default();
            let legacy = match &condition.predicate {
                ControlPredicateAst::State(predicate) => {
                    if alternative.is_empty()
                        && condition.position
                            == crate::model::control_flow::ConditionPositionAst::Postcondition
                    {
                        if condition.negated_surface {
                            EffectAst::Conditionals(ConditionalEffectAst::TrailingUnless {
                                predicate: predicate.clone(),
                                effects: consequence,
                            })
                        } else {
                            EffectAst::Conditionals(ConditionalEffectAst::TrailingIf {
                                predicate: predicate.clone(),
                                effects: consequence,
                            })
                        }
                    } else {
                        let predicate = if condition.negated_surface {
                            PredicateAst::Not(Box::new(predicate.clone()))
                        } else {
                            predicate.clone()
                        };
                        EffectAst::Conditionals(ConditionalEffectAst::Conditional {
                            predicate,
                            if_true: consequence,
                            if_false: alternative,
                        })
                    }
                }
                ControlPredicateAst::Result(predicate) if *reflexive => {
                    EffectAst::Conditionals(ConditionalEffectAst::WhenResult {
                        predicate: predicate.clone(),
                        effects: consequence,
                    })
                }
                ControlPredicateAst::Result(predicate) => {
                    EffectAst::Conditionals(ConditionalEffectAst::IfResult {
                        predicate: predicate.clone(),
                        effects: consequence,
                    })
                }
                ControlPredicateAst::Constant(true) => {
                    return compile_effects(&consequence, ctx);
                }
                ControlPredicateAst::Constant(false) => {
                    return compile_effects(&alternative, ctx);
                }
            };
            let (mut effects, choices) = compile_effect(&legacy, ctx)?;
            if alternative_program.is_some()
                && condition.position
                    == crate::model::control_flow::ConditionPositionAst::Postcondition
                && !condition.negated_surface
                && let Some(last) = effects.last_mut()
                && let Some(conditional) = last.downcast_ref::<crate::effects::ConditionalEffect>()
            {
                *last = Effect::new(
                    conditional
                        .clone()
                        .with_surface(ironsmith_core::ConditionalSurface::TrailingIf),
                );
            }
            Ok((effects, choices))
        }
        ControlFlowNodeAst::Replacement(replacement) => {
            let replacement_effects = program_effects(replacement.replacement_program)?.to_vec();
            if let Some(registration)=&replacement.registration {
                let target=registration.target.as_ref().map(|target|resolve_target_spec_with_choices(target,&current_reference_env(ctx))).transpose()?;
                if target.as_ref().is_some_and(|(_,choices)|!choices.is_empty()){return Err(CardTextError::InvariantViolation("replacement registration cannot announce a new target".into()));}
                let target=target.map(|(target,_)|target);
                // Future event pronouns are event-local, never the unrelated
                // last object from the registering spell's earlier instruction.
                let mut event_ctx=crate::model::facts::EffectLoweringContext::new();
                event_ctx.last_object_tag=Some(crate::tag::CompilerReferenceTag::It.key());
                event_ctx.iterated_player=true;
                event_ctx.last_player_filter=Some(PlayerFilter::IteratedPlayer);
                event_ctx.allow_life_event_value=true;
                let (effects,choices)=compile_effects(&replacement_effects,&mut event_ctx)?;
                if !choices.is_empty(){return Err(CardTextError::InvariantViolation("event replacement cannot announce targets".into()));}
                return Ok((vec![Effect::new(crate::effects::RegisterEventReplacementEffect {
                    event:registration.event.clone(),replacement_effects:effects,mode:registration.mode,display:registration.display.clone(),
                    target,resolving_object_only:registration.resolving_object_only,
                })],Vec::new()));
            }
            if let (Some(condition), Some(original_program)) =
                (&replacement.condition, replacement.original_program)
                && let ControlPredicateAst::State(predicate) = &condition.predicate
            {
                let predicate = if condition.negated_surface {
                    PredicateAst::Not(Box::new(predicate.clone()))
                } else {
                    predicate.clone()
                };
                let legacy = EffectAst::SelfReplacement {
                    predicate,
                    if_true: replacement_effects,
                    if_false: program_effects(original_program)?.to_vec(),
                    attach_to_previous_ability: false,
                };
                return compile_effect(&legacy, ctx);
            }
            compile_effects(&replacement_effects, ctx)
        }
        ControlFlowNodeAst::Prevention(prevention) => {
            compile_effects(program_effects(prevention.prevention_program)?, ctx)
        }
        ControlFlowNodeAst::Permission(permission) => {
            compile_effects(program_effects(permission.program)?, ctx)
        }
        ControlFlowNodeAst::Duration { duration, program } => {
            let mut effects = program_effects(*program)?.to_vec();
            let applied_duration = apply_duration_scope(&mut effects, duration);
            let has_runtime_sequence_surface = matches!(
                duration,
                CompilerDurationAst::ThisTurn
                    | CompilerDurationAst::UntilEndOfTurn
                    | CompilerDurationAst::UntilEndOfCombat
                    | CompilerDurationAst::UntilNextTurn
            );
            if applied_duration == 0 && !has_runtime_sequence_surface {
                return compile_effects(&effects, ctx);
            }
            if let [existing @ EffectAst::Coordinated { .. }] = effects.as_mut_slice() {
                let EffectAst::Coordinated {
                    leading_duration, ..
                } = existing
                else {
                    unreachable!("matched coordinated duration body")
                };
                *leading_duration = true;
                return compile_effect(existing, ctx);
            }
            compile_effect(
                &EffectAst::Coordinated {
                    effects,
                    leading_duration: true,
                    result_conjunction: false,
                },
                ctx,
            )
        }
        ControlFlowNodeAst::Delayed { program, .. }
        | ControlFlowNodeAst::NestedAbility { program } => {
            compile_effects(program_effects(*program)?, ctx)
        }
    }
}

fn try_compile_effect_via_handlers(
    effect: &EffectAst,
    ctx: &mut EffectLoweringContext,
) -> Result<Option<EffectCompileOutcome>, CardTextError> {
    if let Some(compiled) = effect_handlers::try_compile_timing_and_control_effect(effect, ctx)? {
        return Ok(Some(compiled));
    }
    if let Some(compiled) =
        effect_flow_search_handlers::try_compile_flow_and_iteration_effect(effect, ctx)?
    {
        return Ok(Some(compiled));
    }
    if let Some(compiled) = effect_handlers::try_compile_stack_and_condition_effect(effect, ctx)? {
        return Ok(Some(compiled));
    }
    if let Some(compiled) =
        effect_flow_search_handlers::try_compile_search_and_reorder_effect(effect, ctx)?
    {
        return Ok(Some(compiled));
    }
    effect_visibility_object_handlers::try_compile_object_zone_and_exchange_effect(effect, ctx)
}

fn compile_subject_verb_effect(
    subject_verb: &SubjectVerbEffectAst,
    ctx: &mut EffectLoweringContext,
) -> Result<EffectCompileOutcome, CardTextError> {
    // An explicitly targeted grammatical subject owns the local possessive
    // references in its instruction: "Target player untaps lands they
    // control" and "Target opponent puts their hand ...". Establish that
    // declaration before the action reads its filters, rather than waiting
    // for the next sentence's reference frame. This is a lexical scope, not
    // a fallback for unrelated unbound player references.
    if matches!(
        subject_verb.subject.player,
        PlayerAst::Target | PlayerAst::TargetOpponent
    ) {
        let subject = resolve_subject_verb_subject(
            subject_verb_role(subject_verb.subject.role),
            subject_verb.subject.player,
            ctx,
            true,
            true,
            true,
        )?;
        let outer_iteration = ctx.iterated_player;
        ctx.iterated_player = false;
        let result = compile_subject_verb_action(subject_verb, ctx);
        ctx.iterated_player = outer_iteration;
        let (effects, mut choices) = result?;
        for choice in subject.into_choices() {
            // The action can declare the grammatical subject as part of a
            // quantified target group. The lexical reference is already
            // bound by that declaration.
            if !choices.iter().any(|declared| {
                matches!(declared, ChooseSpec::WithCount(spec, _) if spec.as_ref() == &choice)
            }) {
                push_choice(&mut choices, choice);
            }
        }
        return Ok((effects, choices));
    }
    compile_subject_verb_action(subject_verb, ctx)
}

fn compile_subject_verb_action(
    subject_verb: &SubjectVerbEffectAst,
    ctx: &mut EffectLoweringContext,
) -> Result<EffectCompileOutcome, CardTextError> {
    next_step_duration_owners::validate(&subject_verb.action)?;
    if matches!(
        subject_verb.action,
        SubjectVerbActionAst::Library(LibraryActionAst::ExileTopOfLibrary { .. })
    ) {
        return subject_verb_early::compile_exile_top_of_library(subject_verb, ctx);
    }
    if matches!(
        subject_verb.action,
        SubjectVerbActionAst::ZoneMoves(ZoneMoveActionAst::ReturnToHand { .. })
    ) {
        return subject_verb_late::compile_return_to_hand(subject_verb, ctx);
    }
    if matches!(
        subject_verb.action,
        SubjectVerbActionAst::KeywordActions(KeywordActionAst::Clash { .. })
    ) {
        return subject_verb_early::compile_clash(subject_verb, ctx);
    }
    if matches!(
        subject_verb.action,
        SubjectVerbActionAst::LifeResources(LifeResourceActionAst::Draw { .. })
    ) {
        return subject_verb_early::compile_draw_action(subject_verb, ctx);
    }
    if matches!(
        subject_verb.action,
        SubjectVerbActionAst::Control(ControlActionAst::GainControl { .. })
    ) {
        return subject_verb_early::compile_gain_control_action(subject_verb, ctx);
    }
    if let Some(outcome) = try_compile_simple_source_sacrifice(subject_verb, ctx)? {
        return Ok(outcome);
    }
    if let Some(outcome) = try_compile_plain_all_move_to_nonbattlefield_zone(subject_verb, ctx)? {
        return Ok(outcome);
    }
    if matches!(
        subject_verb.action,
        SubjectVerbActionAst::Characteristics(CharacteristicActionAst::BecomeCopy { .. })
    ) {
        return compile_become_copy(subject_verb, ctx);
    }
    if is_plain_fixed_token_creation(subject_verb) {
        return compile_plain_fixed_token_creation(subject_verb, ctx);
    }
    if matches!(
        subject_verb.action,
        SubjectVerbActionAst::Tokens(TokenActionAst::CreateTokenWithMods { .. })
    ) {
        return subject_verb_middle::compile_create_token_with_mods_action(subject_verb, ctx);
    }
    if matches!(
        subject_verb.action,
        SubjectVerbActionAst::Counters(CounterActionAst::PutCounters { .. })
    ) {
        return subject_verb_late::compile_put_counters_action(subject_verb, ctx);
    }
    if matches!(subject_verb.action, SubjectVerbActionAst::TargetOnly { .. }) {
        return subject_verb_middle::compile_target_only_action(subject_verb, ctx);
    }
    if matches!(
        subject_verb.action,
        SubjectVerbActionAst::StatChanges(StatChangeActionAst::Pump { .. })
    ) {
        return subject_verb_middle::compile_pump_action(subject_verb, ctx);
    }
    if matches!(
        subject_verb.action,
        SubjectVerbActionAst::StatChanges(StatChangeActionAst::PumpAll { .. })
    ) {
        return subject_verb_middle::compile_pump_all_action(subject_verb, ctx);
    }
    if matches!(
        subject_verb.action,
        SubjectVerbActionAst::Characteristics(CharacteristicActionAst::BecomeBasePtCreature { .. })
    ) {
        return subject_verb_middle::compile_become_base_pt_creature_action(subject_verb, ctx);
    }
    if matches!(subject_verb.action, SubjectVerbActionAst::Cant { .. }) {
        return subject_verb_middle::compile_cant_action(subject_verb, ctx);
    }
    if matches!(
        subject_verb.action,
        SubjectVerbActionAst::Grants(GrantActionAst::GrantAbilitiesToTarget { .. })
    ) {
        return subject_verb_middle::compile_grant_abilities_to_target_action(subject_verb, ctx);
    }
    if matches!(
        subject_verb.action,
        SubjectVerbActionAst::Grants(GrantActionAst::GrantAbilitiesAll { .. })
    ) {
        return subject_verb_middle::compile_grant_abilities_all_action(subject_verb, ctx);
    }
    if is_iterated_pronoun_move_to_zone(subject_verb, ctx) {
        return compile_iterated_pronoun_move_to_zone(subject_verb, ctx);
    }
    let outcome = if subject_verb_early::handles_action(&subject_verb.action) {
        compile_subject_verb_early(subject_verb, ctx)?
    } else if subject_verb_middle::handles_action(&subject_verb.action) {
        compile_subject_verb_middle(subject_verb, ctx)?
    } else if subject_verb_late::handles_action(&subject_verb.action) {
        compile_subject_verb_late(subject_verb, ctx)?
    } else {
        unreachable!(
            "subject-verb action has no lowering shard: {:?}",
            subject_verb.action
        )
    };
    Ok(outcome.unwrap_or_else(|| {
        unreachable!(
            "subject-verb lowering shard rejected its routed action: {:?}",
            subject_verb.action
        )
    }))
}

fn try_compile_simple_source_sacrifice(
    subject_verb: &SubjectVerbEffectAst,
    ctx: &mut EffectLoweringContext,
) -> Result<Option<EffectCompileOutcome>, CardTextError> {
    let SubjectVerbActionAst::ZoneMoves(ZoneMoveActionAst::Sacrifice {
        filter,
        count: 1,
        target: None,
        one_of_referenced_set: false,
    }) = &subject_verb.action
    else {
        return Ok(None);
    };
    if !filter.source {
        return Ok(None);
    }
    // "{7}: Hold for Ransom's controller sacrifices it and draws a card." in
    // a quoted ability Hold for Ransom grants: the named object's controller
    // sacrifices that named object. With no explicit player the sacrifice is
    // performed by the object's controller (CR 701.21a), which is exactly the
    // authored chooser, and the granted-ability lowering rebinds the named
    // source to the granting Aura.
    if subject_verb.subject.player == PlayerAst::ItsController
        && matches!(
            filter.source_surface,
            Some(
                crate::target::SourceReferenceSurface::FullName(_)
                    | crate::target::SourceReferenceSurface::ShortName(_)
            )
        )
    {
        let surface = filter.source_surface.clone().expect("checked named surface");
        let source = ChooseSpec::Source.with_surface_hint(
            crate::target::ChooseSpecSurfaceHint::SourceReference(surface),
        );
        return Ok(Some((
            vec![Effect::new(crate::effects::SacrificeTargetEffect::new(source))],
            Vec::new(),
        )));
    }

    let subject = resolve_subject_verb_subject(
        subject_verb_role(subject_verb.subject.role),
        subject_verb.subject.player,
        ctx,
        true,
        true,
        true,
    )?;
    if !matches!(subject.clone_player_filter(), PlayerFilter::You) {
        return Err(CardTextError::ParseError(
            "source sacrifice requires source controller chooser".to_string(),
        ));
    }
    let mut effects = subject.target_prelude();
    let source = filter
        .source_surface
        .clone()
        .map(|surface| {
            ChooseSpec::Source.with_surface_hint(
                crate::target::ChooseSpecSurfaceHint::SourceReference(surface),
            )
        })
        .unwrap_or(ChooseSpec::Source);
    effects.push(Effect::new(crate::effects::SacrificeTargetEffect::new(
        source,
    ).with_player(PlayerFilter::You)));
    Ok(Some((effects, subject.into_choices())))
}

fn try_compile_plain_all_move_to_nonbattlefield_zone(
    subject_verb: &SubjectVerbEffectAst,
    ctx: &mut EffectLoweringContext,
) -> Result<Option<EffectCompileOutcome>, CardTextError> {
    let SubjectVerbActionAst::ZoneMoves(ZoneMoveActionAst::MoveToZone {
        retained_reference_tags,
        target,
        source_top_only: false,
        zone,
        tagged_destinations,
        to_top,
        library_order: None,
        library_order_chooser: PlayerAst::Implicit,
        verb_surface,
        target_plural_surface,
        target_reference_surface: None,
        destination_player_surface: None,
        destination_player_reference_surface: None,
        exiled_with_source_surface: None,
        battlefield_controller: ReturnControllerAst::Preserve,
        battlefield_tapped: false,
        battlefield_attacking: false,
        battlefield_attack_target_player_or_planeswalker_controlled_by: None,
        battlefield_attack_player_only: false,
        battlefield_blocking: None,
        battlefield_face_down: false,
        battlefield_transformed: false,
        attached_to: None,
        entry_grants,
        entry_type_changes: None,
        entry_counters,
        all,
        actor_carried,
    }) = &subject_verb.action
    else {
        return Ok(None);
    };
    if *zone == Zone::Battlefield || !entry_grants.is_empty() || !entry_counters.is_empty() || !tagged_destinations.is_empty()
        || !retained_reference_tags.is_empty()
    {
        return Ok(None);
    }

    let (spec, choices) = if *all && let TargetAst::Object(filter, _, _) = target {
        (
            ChooseSpec::All(resolve_it_tag(filter, &current_reference_env(ctx))?),
            Vec::new(),
        )
    } else {
        resolve_target_spec_with_choices(target, &current_reference_env(ctx))?
    };
    let spec = if *all {
        match spec {
            ChooseSpec::Object(filter) => ChooseSpec::All(filter),
            other => other,
        }
    } else {
        spec
    };
    let mut move_effect = crate::effects::MoveToZoneEffect::new(spec.clone(), *zone, *to_top)
        .with_verb_surface(*verb_surface);
    if !*actor_carried && !matches!(subject_verb.subject.player, PlayerAst::Implicit) {
        move_effect = move_effect.with_actor_surface(resolve_non_target_player_filter(
            subject_verb.subject.player,
            &current_reference_env(ctx),
        )?);
    }
    if *target_plural_surface {
        move_effect = move_effect.with_target_plural_surface();
    }
    let mut effect = Effect::new(move_effect);
    if ctx.auto_tag_object_targets {
        let tag = reserved_or_next_object_tag(ctx, "moved");
        ctx.last_object_tag = Some(tag.clone());
        if *zone == Zone::Exile {
            ctx.last_exiled_collection_tag = Some(tag.clone());
            ctx.last_exiled_collection_is_plural = true;
        }
        effect = effect.tag_all(tag);
    }
    Ok(Some((vec![effect], choices)))
}

fn compile_become_copy(
    subject_verb: &SubjectVerbEffectAst,
    ctx: &mut EffectLoweringContext,
) -> Result<EffectCompileOutcome, CardTextError> {
    let SubjectVerbActionAst::Characteristics(CharacteristicActionAst::BecomeCopy {
        target,
        source,
        duration,
        preserve_source_abilities,
        name_override,
        name_override_surface,
        add_supertypes,
        remove_supertypes,
        add_colors,
        add_card_types,
        set_card_types,
        add_subtypes,
        set_subtypes,
        granted_abilities,
        set_base_power_toughness,
        copy_exception_surface,
        retain_source_colors,
        copy_ability_absent_marker,
    }) = &subject_verb.action
    else {
        unreachable!("typed copy route requires a BecomeCopy action")
    };

    let refs = current_reference_env(ctx);
    let (target_spec, mut choices) = resolve_target_spec_with_choices(target, &refs)?;
    // A bare, non-targeted copy subject describes the affected set. It is
    // not a selection from the spell's separately announced targets.
    let target_spec = match target_spec {
        ChooseSpec::Object(filter) if !filter.source && filter.tagged_constraints.is_empty() => {
            ChooseSpec::All(filter)
        }
        spec => spec,
    };
    let (source_spec, source_choices) = resolve_target_spec_with_choices(source, &refs)?;
    let source_spec = with_target_reference_surface_hint(source_spec, source);
    for choice in source_choices {
        push_choice(&mut choices, choice);
    }
    // When later effects refer back to it, an explicitly targeted copy source
    // is declared once and tagged, so the copy and those references ("that
    // creature", Gogo) share one object. Annotation reserves this tag.
    let mut prelude = Vec::new();
    // "Target artifact or creature becomes a copy of another target artifact
    // or creature" (True Polymorph): both are announced targets, in printed
    // order. Declare the object that becomes the copy first so the first
    // chosen target is the one that changes, then the copy source.
    // Dual targets need distinct bindings even in an activated ability
    // without later pronouns. Otherwise a recipient that is also a legal
    // donor can be resolved as both operands of the copy instruction.
    let declared_copy_target = if source_spec.is_target()
        && choose_spec_targets_object(&source_spec)
        && target_spec.is_target()
        && choose_spec_targets_object(&target_spec)
    {
        let tag = reserved_or_next_object_tag(ctx, "copied");
        prelude.push(
            Effect::new(crate::effects::TargetOnlyEffect::new(target_spec.clone()))
                .tag(tag.clone()),
        );
        Some(tag)
    } else {
        None
    };
    let source_spec = if (ctx.auto_tag_object_targets || declared_copy_target.is_some())
        && source_spec.is_target()
        && choose_spec_targets_object(&source_spec)
    {
        let tag = reserved_or_next_object_tag(ctx, "copy_source");
        prelude.push(
            Effect::new(crate::effects::TargetOnlyEffect::new(source_spec.clone()))
                .tag(tag.clone()),
        );
        ctx.last_object_tag = Some(tag.clone());
        ChooseSpec::Tagged(tag.as_str().into())
    } else {
        source_spec
    };

    // "Put a +1/+1 counter on target creature. Each other creature you
    // control becomes a copy of that creature": "other" is measured against
    // the copied creature named in the same sentence, so the copy source is
    // never part of the affected set.
    let target_spec = match (target_spec, source_spec.base()) {
        (ChooseSpec::All(mut filter), ChooseSpec::Tagged(source_tag)) if filter.other => {
            let excludes_source = filter.tagged_constraints.iter().any(|constraint| {
                constraint.relation == crate::filter::TaggedOpbjectRelation::IsNotTaggedObject
                    && constraint.tag == *source_tag
            });
            if !excludes_source {
                filter = filter.not_tagged(source_tag.clone());
            }
            ChooseSpec::All(filter)
        }
        (spec, _) => spec,
    };
    let copiable_abilities = lower_granted_abilities_ast_to_object_abilities(granted_abilities)?;
    // Keep the donor's actual binding for "as long as that [object]
    // remains tapped", including when a later action published another tag.
    let mut copy_duration = duration.clone();
    if let crate::effect::Until::ForAsLongAs(
        ironsmith_core::ContinuousDurationPredicate::ObjectTapped(
            ironsmith_core::ContinuousDurationObject::Tagged(reference),
        ),
    ) = &mut copy_duration
        && let ChooseSpec::Tagged(donor) = source_spec.base()
    {
        *reference = donor.clone();
    }
    let apply_target_spec = declared_copy_target
        .as_ref()
        .map(|tag| ChooseSpec::Tagged(tag.as_str().into()))
        .unwrap_or_else(|| target_spec.clone());
    let runtime_copy = if copiable_abilities.is_empty() {
        crate::effects::continuous::RuntimeModification::CopyOf {
            source: source_spec,
            preserve_source_abilities: *preserve_source_abilities,
            name_override: name_override.clone(),
            name_override_surface: name_override_surface.clone(),
            add_supertypes: add_supertypes.clone(),
            copy_exception_surface: copy_exception_surface.clone(),
        }
    } else {
        crate::effects::continuous::RuntimeModification::CopyOfWithAbilities {
            source: source_spec,
            preserve_source_abilities: *preserve_source_abilities,
            name_override: name_override.clone(),
            name_override_surface: name_override_surface.clone(),
            add_supertypes: add_supertypes.clone(),
            copy_exception_surface: copy_exception_surface.clone(),
            abilities: copiable_abilities,
        }
    };
    let mut apply = crate::effects::ApplyContinuousEffect::with_spec_runtime(
        apply_target_spec,
        runtime_copy,
        copy_duration,
    )
    .lock_filter_at_resolution();
    if !remove_supertypes.is_empty() {
        apply = apply.with_additional_modification(
            crate::continuous::Modification::RemoveSupertypes(remove_supertypes.clone()),
        );
    }
    if let Some(marker) = copy_ability_absent_marker {
        apply = apply.with_additional_runtime_modification(crate::effects::continuous::RuntimeModification::CopyAbilityAbsent(marker.clone()));
    }
    if *retain_source_colors {
        // CR 707.9b: the copy keeps the colors the source has now.
        apply = apply.with_additional_runtime_modification(
            crate::effects::continuous::RuntimeModification::RetainSourceColors,
        );
    }
    if !add_colors.is_empty() {
        apply = apply
            .with_additional_modification(crate::continuous::Modification::AddColors(*add_colors));
    }
    if !add_card_types.is_empty() {
        apply = apply.with_additional_modification(crate::continuous::Modification::AddCardTypes(
            add_card_types.clone(),
        ));
    }
    if !set_card_types.is_empty() {
        apply = apply.with_additional_modification(crate::continuous::Modification::SetCardTypes(
            set_card_types.clone(),
        ));
    }
    if !add_subtypes.is_empty() {
        apply = apply.with_additional_modification(crate::continuous::Modification::AddSubtypes(
            add_subtypes.clone(),
        ));
    }
    if !set_subtypes.is_empty() {
        apply = apply.with_additional_modification(
            crate::continuous::Modification::RemoveAllSubtypesOfFamily(
                crate::types::SubtypeFamily::Creature,
            ),
        );
        apply = apply.with_additional_modification(crate::continuous::Modification::AddSubtypes(
            set_subtypes.clone(),
        ));
    }
    if let Some((power, toughness)) = set_base_power_toughness {
        apply = apply
            .with_additional_modification(crate::continuous::Modification::SetPowerToughness {
                power: bind_iterated_value_to_choose_spec(power, &target_spec),
                toughness: bind_iterated_value_to_choose_spec(toughness, &target_spec),
                sublayer: crate::continuous::PtSublayer::Setting,
            })
            .resolve_set_pt_values_at_resolution();
    }
    let effect = Effect::new(apply);
    let effect = if let Some(tag) = declared_copy_target {
        ctx.last_object_tag = Some(tag);
        effect
    } else {
        tag_object_target_effect(effect, &target_spec, ctx, "copied")
    };
    prelude.push(effect);
    Ok((prelude, choices))
}

fn is_plain_fixed_token_creation(subject_verb: &SubjectVerbEffectAst) -> bool {
    subject_verb.subject.role == SubjectVerbRoleAst::Actor
        && subject_verb.subject.player == PlayerAst::Implicit
        && matches!(
            &subject_verb.action,
            SubjectVerbActionAst::Tokens(TokenActionAst::CreateTokenWithMods {
                count: Value::Fixed(_),
                dynamic_power_toughness: None,
                player: PlayerAst::Implicit,
                actor_surface_explicit: false,
                tapped: false,
                attacking: false,
                attack_target_player: None,
                combat_entry,
                exile_at_end_of_combat: false,
                sacrifice_at_end_of_combat: false,
                sacrifice_at_next_end_step: false,
                exile_at_next_end_step: false,
                granted_abilities,
                ability_presentation: None,
                ..
            }) if granted_abilities.is_empty() && *combat_entry == Default::default()
        )
}

fn compile_plain_fixed_token_creation(
    subject_verb: &SubjectVerbEffectAst,
    ctx: &mut EffectLoweringContext,
) -> Result<EffectCompileOutcome, CardTextError> {
    let SubjectVerbActionAst::Tokens(TokenActionAst::CreateTokenWithMods {
        name,
        definition,
        count,
        attached_to,
        next_end_step_player,
        ..
    }) = &subject_verb.action
    else {
        unreachable!("typed plain-token route requires a create-token action")
    };
    let (use_source_chosen_color, use_source_chosen_creature_type) = match definition {
        crate::model::token_definition::TokenDefinitionSpec::Creature(shape) => (
            shape.use_source_chosen_color,
            shape.use_source_chosen_creature_type,
        ),
        _ => (false, false),
    };
    let mut token = lower_token_definition_shape(definition.clone())
        .ok_or_else(|| CardTextError::ParseError(format!("unsupported token '{name}'")))?;
    let shape_ability_count = token.abilities.len();
    let text_roles = subject_verb_middle::retain_token_description_roles(definition, &mut token, shape_ability_count)?;
    let mut create = crate::effects::CreateTokenEffect::you(token, count.clone());
    create.text_roles = text_roles;
    if use_source_chosen_color {
        create = create.with_source_chosen_color();
    }
    if use_source_chosen_creature_type {
        create = create.with_source_chosen_creature_type();
    }
    if attached_to.is_some() {
        create = create.suppress_aura_attachment_choice();
    }
    create = create.next_end_step_player(next_end_step_player.clone());
    let mut effect = Effect::new(create);
    let mut choices = Vec::new();
    let resolved_attached_to = attached_to
        .as_ref()
        .map(|target| resolve_target_spec_with_choices(target, &current_reference_env(ctx)))
        .transpose()?;
    let mut created_tag = None;
    if ctx.auto_tag_object_targets || attached_to.is_some() {
        let tag = reserved_or_fresh_result_tag(ctx, "created");
        effect = effect.tag(tag.clone());
        ctx.last_object_tag = Some(tag);
        created_tag = ctx.last_object_tag.clone();
    }
    let mut compiled = vec![effect];
    if let Some((target_spec, target_choices)) = resolved_attached_to {
        for choice in target_choices {
            push_choice(&mut choices, choice);
        }
        let created_tag = created_tag.ok_or_else(|| {
            CardTextError::InvariantViolation(
                "attached token creation requires a created-object tag".to_string(),
            )
        })?;
        let objects = ChooseSpec::All(ObjectFilter::tagged(created_tag));
        let mut attach = Effect::attach_objects(objects, target_spec);
        if ctx.auto_tag_object_targets {
            let tag = ctx.next_tag("attachment_target");
            attach = attach.tag(tag.clone());
            ctx.last_object_tag = Some(tag);
        }
        compiled.push(attach);
    }
    Ok((compiled, choices))
}

fn is_iterated_pronoun_move_to_zone(
    subject_verb: &SubjectVerbEffectAst,
    ctx: &EffectLoweringContext,
) -> bool {
    ctx.iterated_object
        && subject_verb.subject.role == SubjectVerbRoleAst::Actor
        && subject_verb.subject.player == PlayerAst::Implicit
        && matches!(
            &subject_verb.action,
            SubjectVerbActionAst::ZoneMoves(ZoneMoveActionAst::MoveToZone {
                target: TargetAst::Tagged(tag, _),
                source_top_only: false,
                library_order: None,
                target_plural_surface: false,
                target_reference_surface: None,
                destination_player_surface: None,
                destination_player_reference_surface: None,
                exiled_with_source_surface: None,
                battlefield_tapped: false,
                battlefield_attacking: false,
                battlefield_attack_target_player_or_planeswalker_controlled_by: None,
                battlefield_face_down: false,
                battlefield_transformed: false,
                attached_to: None,
                all: false,
                ..
            }) if tag.as_str() == crate::tag::CompilerReferenceTag::It.as_str()
        )
}

fn choose_spec_may_hold_multiple_objects(spec: &ChooseSpec) -> bool {
    match spec.unhinted() {
        ChooseSpec::WithCount(_, count) | ChooseSpec::WithCountValue(_, count, _) => {
            count.max != Some(1)
        }
        ChooseSpec::All(_) | ChooseSpec::EachPlayer(_) => true,
        _ => false,
    }
}

fn compile_iterated_pronoun_move_to_zone(
    subject_verb: &SubjectVerbEffectAst,
    ctx: &mut EffectLoweringContext,
) -> Result<EffectCompileOutcome, CardTextError> {
    let SubjectVerbActionAst::ZoneMoves(ZoneMoveActionAst::MoveToZone {
        target,
        zone,
        to_top,
        verb_surface,
        battlefield_controller,
        ..
    }) = &subject_verb.action
    else {
        unreachable!("typed iterated-pronoun move route requires a move-to-zone action")
    };
    let (spec, choices) = resolve_target_spec_with_choices(target, &current_reference_env(ctx))?;
    let move_effect = crate::effects::MoveToZoneEffect::new(spec.clone(), *zone, *to_top)
        .with_verb_surface(*verb_surface);
    let move_effect = match battlefield_controller {
        ReturnControllerAst::Preserve => move_effect,
        ReturnControllerAst::Owner => move_effect.under_owner_control(),
        ReturnControllerAst::You => move_effect.under_you_control(),
    };
    let mut effect = Effect::new(move_effect);
    if choose_spec_targets_object(&spec) && ctx.auto_tag_object_targets {
        let tag = reserved_or_next_object_tag(ctx, "moved");
        ctx.last_object_tag = Some(tag.clone());
        if *zone == Zone::Exile {
            ctx.last_exiled_collection_tag = Some(tag.clone());
            ctx.last_exiled_collection_is_plural = choose_spec_may_hold_multiple_objects(&spec);
        }
        effect = if choose_spec_may_hold_multiple_objects(&spec) {
            effect.tag_all(tag)
        } else {
            effect.tag(tag)
        };
    }
    Ok((vec![effect], choices))
}

fn subject_verb_role(role: SubjectVerbRoleAst) -> SubjectRole {
    match role {
        SubjectVerbRoleAst::Actor => SubjectRole::Actor,
        SubjectVerbRoleAst::AffectedPlayer => SubjectRole::AffectedPlayer,
        SubjectVerbRoleAst::Chooser => SubjectRole::Chooser,
        SubjectVerbRoleAst::LibraryOwner => SubjectRole::LibraryOwner,
    }
}

fn resolve_subject_verb_subject(
    role: SubjectRole,
    player: PlayerAst,
    ctx: &mut EffectLoweringContext,
    allow_target: bool,
    allow_target_opponent: bool,
    track_last_player_filter: bool,
) -> Result<LoweredSubject, CardTextError> {
    match role {
        SubjectRole::Actor => LoweredSubject::resolve_actor(
            player,
            ctx,
            allow_target,
            allow_target_opponent,
            track_last_player_filter,
        ),
        SubjectRole::AffectedPlayer => LoweredSubject::resolve_affected_player(
            player,
            ctx,
            allow_target,
            allow_target_opponent,
            track_last_player_filter,
        ),
        SubjectRole::Chooser => LoweredSubject::resolve_chooser(
            player,
            ctx,
            allow_target,
            allow_target_opponent,
            track_last_player_filter,
        ),
        SubjectRole::LibraryOwner => LoweredSubject::resolve_library_owner(
            player,
            ctx,
            allow_target,
            allow_target_opponent,
            track_last_player_filter,
        ),
        SubjectRole::ZoneOwner => LoweredSubject::resolve_zone_owner(
            player,
            ctx,
            allow_target,
            allow_target_opponent,
            track_last_player_filter,
        ),
    }
}

fn compile_subject_verb_player_value_effect<YouBuilder, OtherBuilder>(
    role: SubjectRole,
    player: PlayerAst,
    value: &Value,
    ctx: &mut EffectLoweringContext,
    allow_target: bool,
    allow_target_opponent: bool,
    track_last_player_filter: bool,
    resolve_it_tags: bool,
    build_you: YouBuilder,
    build_other: OtherBuilder,
) -> Result<(Vec<Effect>, Vec<ChooseSpec>), CardTextError>
where
    YouBuilder: FnOnce(Value) -> Effect,
    OtherBuilder: FnOnce(Value, PlayerFilter) -> Effect,
{
    if value.has_surface_hint(ironsmith_core::ValueSurfaceHint::ThatPlayerPossessive)
        && ctx.last_player_filter.is_none()
        && ctx.last_object_tag.is_none()
        && !ctx.iterated_player
        && !ctx.iterated_object
    {
        return Err(CardTextError::ParseError(
            "that player requires a preceding player or object antecedent".into(),
        ));
    }
    let subject = resolve_subject_verb_subject(
        role,
        player,
        ctx,
        allow_target,
        allow_target_opponent,
        track_last_player_filter,
    )?;
    let mut value = value.clone();
    if !ctx.iterated_player {
        let binding_player = ctx
            .last_player_filter
            .as_ref()
            .unwrap_or_else(|| subject.player_filter());
        bind_relative_iterated_player_in_value_to_player_filter(&mut value, binding_player);
    }
    let value = if resolve_it_tags {
        resolve_value_it_tag(&value, &current_reference_env(ctx))?
    } else {
        value
    };
    let you_value = value.clone();
    let (player_filter, choices) = subject.into_parts();
    let value = per_player_partition_value_for_filter(value, &player_filter);
    let you_value = per_player_partition_value_for_filter(you_value, &PlayerFilter::You);
    let mut prelude_effects = Vec::new();
    let mut merged_choices = choices.clone();
    let mut value_player_target_choices = Vec::new();
    collect_value_player_target_choices(&value, &mut value_player_target_choices);
    for choice in value_player_target_choices {
        let reuses_prior_player_target = ctx
            .last_player_filter
            .as_ref()
            .is_some_and(|player| player_target_choice_matches_filter(&choice, player));
        if !choices.iter().any(|existing| existing == &choice) && !reuses_prior_player_target {
            prelude_effects.push(Effect::new(crate::effects::TargetOnlyEffect::new(
                choice.clone(),
            )));
        }
        push_choice(&mut merged_choices, choice);
    }
    if let Some(spec) = value_object_target_spec(&value) {
        // The target is announced whether or not a later sentence refers back
        // to it ("{2}, {T}: Draw a card for each creature type noted for
        // target permanent you control named Volo's Journal" has no follow-up
        // reference, and without the declaration the value has no target).
        let target_only = Effect::new(crate::effects::TargetOnlyEffect::new(spec.clone()));
        let effect = if ctx.auto_tag_object_targets {
            tag_object_target_effect(target_only, &spec, ctx, "targeted")
        } else {
            target_only
        };
        prelude_effects.push(effect);
        push_choice(&mut merged_choices, spec);
    }
    let (mut effects, choices) = compile_player_effect_from_resolved_filter(
        player_filter,
        choices,
        || build_you(you_value),
        |filter| build_other(value, filter),
    )?;
    prelude_effects.append(&mut effects);
    for choice in choices {
        push_choice(&mut merged_choices, choice);
    }
    Ok((prelude_effects, merged_choices))
}

pub(super) fn player_target_choice_matches_filter(
    choice: &ChooseSpec,
    player: &PlayerFilter,
) -> bool {
    let ChooseSpec::Player(choice_filter) = choice.base() else {
        return false;
    };
    matches!(
        player,
        PlayerFilter::Target(inner) | PlayerFilter::AliasedTarget(inner)
            if inner.as_ref() == choice_filter
    )
}

pub(super) fn collect_value_player_target_choices(value: &Value, choices: &mut Vec<ChooseSpec>) {
    match value {
        Value::DamageHistory(query) => {
            for spec in query.reference_specs() {
                collect_choose_spec_player_target_choices(spec, choices);
            }
            for filter in query.object_filters() {
                collect_object_filter_player_target_choices(filter, choices);
            }
            if let Some(player) = query.player_filter() {
                collect_player_filter_target_choice(player, choices);
            }
        }

        Value::SurfaceHinted { value, .. } => collect_value_player_target_choices(value, choices),
        Value::Add(left, right) | Value::Min(left, right) => {
            collect_value_player_target_choices(left, choices);
            collect_value_player_target_choices(right, choices);
        }
        Value::Scaled(inner, _)
        | Value::DividedRoundedDown(inner, _)
        | Value::HalfRoundedDown(inner) => collect_value_player_target_choices(inner, choices),
        Value::Count(filter)
        | Value::CountScaled(filter, _)
        | Value::GreatestCount(filter)
        | Value::LeastCount(filter)
        | Value::GreatestSharedCreatureTypeCount(filter)
        | Value::GreatestSharedNameCount(filter)
        | Value::CardTypesSharedByAll(filter)
        | Value::TotalPower(filter)
        | Value::TotalToughness(filter)
        | Value::TotalManaValue(filter)
        | Value::GreatestPower(filter)
        | Value::GreatestToughness(filter)
        | Value::GreatestManaValue(filter)
        | Value::LeastPower(filter)
        | Value::LeastToughness(filter)
        | Value::LeastManaValue(filter)
        | Value::BasicLandTypesAmong(filter)
        | Value::CreatureTypesAmong(filter)
        | Value::PermanentTypesAmong(filter)
        | Value::CardTypesAmong(filter)
        | Value::ColorsAmong(filter)
        | Value::ColorPairsAmong(filter)
        | Value::DistinctCounterTypesAmong(filter)
        | Value::DistinctNames(filter)
        | Value::DistinctManaValues(filter)
        | Value::DistinctManaCosts(filter)
        | Value::UnlockedDoorsAmong(filter)
        | Value::DistinctPowers(filter) => {
            collect_object_filter_player_target_choices(filter, choices);
        }
        Value::PlayersWhoControl { players, filter }
        | Value::PlayersWhoControlMoreThanYou { players, filter }
        | Value::PlayersWhoControlAtLeastMoreThanYou {
            players, filter, ..
        } => {
            collect_player_filter_target_choice(players, choices);
            collect_object_filter_player_target_choices(filter, choices);
        }
        Value::StaticAbilitiesAmong { filter, .. } => {
            collect_object_filter_player_target_choices(filter, choices);
        }
        Value::SpellsCastThisTurnMatching { player, filter, .. }
        | Value::TotalManaValueOfSpellsCastThisTurnMatching { player, filter, .. } => {
            collect_player_filter_target_choice(player, choices);
            collect_object_filter_player_target_choices(filter, choices);
        }
        Value::Devotion { player, .. }
        | Value::DevotionToColors { player, .. }
        | Value::CountPlayers(player)
        | Value::CountPlayersWithCardsInHandAtLeast(player, _)
        | Value::CountPlayersWithCardsInLibraryAtMost(player, _)
        | Value::CountPlayersWithCardsInGraveyardAtLeast(player, _)
        | Value::CountPlayersWithPoisonCountersAtLeast(player, _)
        | Value::PartySize(player)
        | Value::LifeTotal(player)
        | Value::MaximumLifeTotal(player) | Value::MinimumLifeTotal(player)
        | Value::CountPlayersBelowHalfStartingLifeTotal(player)
        | Value::LifeTotalAsTurnBegan(player)
        | Value::LifeTotalDifference(player)
        | Value::Speed(player)
        | Value::StartingLifeTotal(player)
        | Value::StartingDeckSize(player)
        | Value::DevotionToChosenColor(player)
        | Value::LifeGainedThisTurn(player)
        | Value::LifeLostThisTurn(player)
        | Value::CardsDiscardedThisTurn(player)
        | Value::AttractionsVisitedThisTurn(player)
        | Value::DamageDealtToPlayersThisTurn(player)
        | Value::NoncombatDamageDealtToPlayersThisTurn(player)
        | Value::MaxCardsDrawnThisTurn(player)
        | Value::LandsEnteredBattlefieldThisTurn(player)
        | Value::MaxCardsInHand(player)
        | Value::MaxSpeed(player)
        | Value::CardsInHand(player)
        | Value::CardsInLibrary(player)
        | Value::CardsInGraveyard(player)
        | Value::SpellsCastThisTurn(player)
        | Value::SpellsCastBeforeThisTurn(player)
        | Value::CommanderCastCount(player)
        | Value::CommandersCastFromCommandZoneBy(player)
        | Value::CardTypesInGraveyard(player)
        | Value::HalfLifeTotalRoundedUp(player)
        | Value::HalfLifeTotalRoundedDown(player)
        | Value::HalfStartingLifeTotalRoundedUp(player)
        | Value::HalfStartingLifeTotalRoundedDown(player)
        | Value::CreaturesDiedThisTurnControlledBy(player)
        | Value::PlayerCounters(player, _)
        | Value::PlayerVoteCount(player) => {
            collect_player_filter_target_choice(player, choices);
        }
        Value::NoncombatDamageDealtBySourcesControlledThisTurn { player, .. } => {
            collect_player_filter_target_choice(player, choices);
        }
        // "cards that were put into target player's graveyard from their
        // library this turn" (Cruel Calculations).
        Value::TurnHistoryCount(ironsmith_core::TurnHistoryCount::PutIntoGraveyard {
            owner,
            ..
        }) => {
            collect_player_filter_target_choice(owner, choices);
        }
        Value::PowerOf(spec)
        | Value::BasePowerOf(spec)
        | Value::StationContributionOf(spec)
        | Value::ToughnessOf(spec)
        | Value::ManaValueOf(spec)
        | Value::CommanderCastCountOf(spec)
        | Value::ColorsOf(spec)
        | Value::ChosenColorsOf(spec)
        | Value::NotedCreatureTypeCount(spec)
        | Value::TypeCountOf(spec)
        | Value::GenericManaInManaCostOf(spec)
        | Value::TotalToxicValueOf(spec)
        | Value::ManaSymbolsInManaCostOf { spec, .. }
        | Value::CountersOn(spec, _) => collect_choose_spec_player_target_choices(spec, choices),
        _ => {}
    }
}

fn collect_choose_spec_player_target_choices(spec: &ChooseSpec, choices: &mut Vec<ChooseSpec>) {
    match spec {
        ChooseSpec::SurfaceHinted { spec, .. }
        | ChooseSpec::Target(spec)
        | ChooseSpec::WithCount(spec, _) => {
            collect_choose_spec_player_target_choices(spec, choices)
        }
        ChooseSpec::Player(player)
        | ChooseSpec::PlayerOrPlaneswalker(player)
        | ChooseSpec::EachPlayer(player) => collect_player_filter_target_choice(player, choices),
        ChooseSpec::Object(filter) | ChooseSpec::All(filter) => {
            collect_object_filter_player_target_choices(filter, choices)
        }
        _ => {}
    }
}

pub(super) fn collect_object_filter_player_target_choices(
    filter: &ObjectFilter,
    choices: &mut Vec<ChooseSpec>,
) {
    for player in [
        filter.controller.as_ref(),
        filter.cast_by.as_ref(),
        filter.owner.as_ref(),
        filter.targets_player.as_ref(),
        filter.targets_only_player.as_ref(),
        filter
            .attacking_player_or_planeswalker_controlled_by
            .as_ref(),
        filter.protected_by.as_ref(),
        filter.attached_to_player.as_ref(),
        filter.entered_battlefield_controller.as_ref(),
        filter
            .counters_put_on_this_turn
            .as_ref()
            .map(|constraint| &constraint.source_controller),
        filter.dealt_damage_to_player_this_turn.as_ref(),
        filter.last_drawn_this_turn.as_ref(),
    ]
    .into_iter()
    .flatten()
    {
        collect_player_filter_target_choice(player, choices);
    }
    if let Some(targets) = filter.targets_object.as_deref() {
        collect_object_filter_player_target_choices(targets, choices);
    }
    if let Some(targets) = filter.targets_only_object.as_deref() {
        collect_object_filter_player_target_choices(targets, choices);
    }
    if let Some(attached_to) = filter.attached_to_object.as_deref() {
        collect_object_filter_player_target_choices(attached_to, choices);
    }
    if let Some(combat_partner) = filter.blocked_or_was_blocked_by_this_turn.as_deref() {
        collect_object_filter_player_target_choices(combat_partner, choices);
    }
    for option in &filter.any_of {
        collect_object_filter_player_target_choices(option, choices);
    }
}

fn collect_player_filter_target_choice(player: &PlayerFilter, choices: &mut Vec<ChooseSpec>) {
    if let PlayerFilter::Target(inner) = player {
        push_choice(
            choices,
            ChooseSpec::target(ChooseSpec::Player((**inner).clone())),
        );
    }
}

fn value_object_target_spec(value: &Value) -> Option<ChooseSpec> {
    match value {
        Value::SurfaceHinted { value, .. } => value_object_target_spec(value),
        Value::Add(left, right) => {
            value_object_target_spec(left).or_else(|| value_object_target_spec(right))
        }
        Value::PowerOf(spec)
        | Value::BasePowerOf(spec)
        | Value::StationContributionOf(spec)
        | Value::ToughnessOf(spec)
        | Value::ManaValueOf(spec)
        | Value::CommanderCastCountOf(spec)
        | Value::ColorsOf(spec)
        | Value::ChosenColorsOf(spec)
        | Value::NotedCreatureTypeCount(spec)
        | Value::TypeCountOf(spec)
        | Value::GenericManaInManaCostOf(spec)
        | Value::TotalToxicValueOf(spec)
        | Value::ManaSymbolsInManaCostOf { spec, .. }
        | Value::CountersOn(spec, _) => {
            (spec.is_target() && choose_spec_targets_object(spec)).then(|| (**spec).clone())
        }
        _ => None,
    }
}

fn per_player_partition_value_for_filter(value: Value, player_filter: &PlayerFilter) -> Value {
    if !matches!(player_filter, PlayerFilter::IteratedPlayer) {
        return value;
    }
    match value {
        Value::EffectValue(effect_id) => Value::EffectMetric {
            effect_id,
            source: ironsmith_core::EffectMetricSource::Outcome,
            metric: ironsmith_core::EffectMetric::IteratedPlayerCount,
        },
        Value::EffectValueOffset(effect_id, offset) => Value::EffectMetricOffset {
            effect_id,
            source: ironsmith_core::EffectMetricSource::Outcome,
            metric: ironsmith_core::EffectMetric::IteratedPlayerCount,
            offset,
        },
        Value::EffectMetric {
            effect_id,
            source: ironsmith_core::EffectMetricSource::Outcome,
            metric: ironsmith_core::EffectMetric::Count,
        } => Value::EffectMetric {
            effect_id,
            source: ironsmith_core::EffectMetricSource::Outcome,
            metric: ironsmith_core::EffectMetric::IteratedPlayerCount,
        },
        Value::EffectMetricOffset {
            effect_id,
            source: ironsmith_core::EffectMetricSource::Outcome,
            metric: ironsmith_core::EffectMetric::Count,
            offset,
        } => Value::EffectMetricOffset {
            effect_id,
            source: ironsmith_core::EffectMetricSource::Outcome,
            metric: ironsmith_core::EffectMetric::IteratedPlayerCount,
            offset,
        },
        other => other,
    }
}

fn replace_iterated_player_with_target_player_in_choose_spec(spec: &mut ChooseSpec) {
    match spec {
        ChooseSpec::SurfaceHinted { spec, .. }
        | ChooseSpec::Target(spec)
        | ChooseSpec::WithCount(spec, _)
        | ChooseSpec::WithCountValue(spec, _, _) => {
            replace_iterated_player_with_target_player_in_choose_spec(spec);
        }
        ChooseSpec::Object(filter) | ChooseSpec::All(filter) => {
            replace_iterated_player_with_target_player_in_object_filter(filter);
        }
        ChooseSpec::Player(filter)
        | ChooseSpec::EachPlayer(filter)
        | ChooseSpec::PlayerOrPlaneswalker(filter) => {
            replace_iterated_player_with_target_player(filter);
        }
        _ => {}
    }
}

fn replace_iterated_player_with_target_player_in_object_filter(filter: &mut ObjectFilter) {
    if let Some(owner) = &mut filter.owner {
        replace_iterated_player_with_target_player(owner);
    }
    if let Some(controller) = &mut filter.controller {
        replace_iterated_player_with_target_player(controller);
    }
    if let Some(attached_to_player) = &mut filter.attached_to_player {
        replace_iterated_player_with_target_player(attached_to_player);
    }
    if let Some(attached_to) = filter.attached_to_object.as_deref_mut() {
        replace_iterated_player_with_target_player_in_object_filter(attached_to);
    }
    if let Some(combat_partner) = filter.blocked_or_was_blocked_by_this_turn.as_deref_mut() {
        replace_iterated_player_with_target_player_in_object_filter(combat_partner);
    }
    for nested in &mut filter.any_of {
        replace_iterated_player_with_target_player_in_object_filter(nested);
    }
}

fn replace_iterated_player_with_target_player(filter: &mut PlayerFilter) {
    match filter {
        PlayerFilter::IteratedPlayer => {
            *filter = PlayerFilter::target_player();
        }
        PlayerFilter::Target(inner) | PlayerFilter::AliasedTarget(inner) => {
            replace_iterated_player_with_target_player(inner)
        }
        _ => {}
    }
}

#[cfg(test)]
mod nested_result_value_link_tests {
    use super::*;

    #[test]
    fn scaled_mana_keeps_the_result_id_used_by_following_draw() {
        let result_id = EffectId(7);
        let mut effects = vec![
            Effect::new(crate::effects::mana::AddScaledManaEffect::new(
                vec![ManaSymbol::Red],
                Value::Fixed(2),
                PlayerFilter::You,
            )),
            Effect::new(crate::effects::DrawCardsEffect::you(
                Value::EffectValueOffset(result_id, 1),
            )),
        ];

        // The same sequence can instead draw based on an earlier result.
        // In that context the mana instruction must leave the ID alone.
        preserve_nested_result_value_links(&mut effects, Some(result_id));
        assert!(effects[0].as_with_id().is_none());

        preserve_nested_result_value_links(&mut effects, None);
        let with_id = effects[0]
            .as_with_id()
            .expect("the scaled-mana producer should retain its result ID");
        assert_eq!(with_id.id, result_id);
        assert!(
            with_id
                .effect
                .downcast_ref::<crate::effects::mana::AddScaledManaEffect>()
                .is_some()
        );
    }

    #[test]
    fn sacrifice_keeps_the_result_id_used_by_following_scaled_mana() {
        let result_id = EffectId(9);
        let tag = ironsmith_compiler_semantic::tag::declared_key("chosen_lands");
        let chosen = ObjectFilter::tagged(tag);
        let mut effects = vec![
            Effect::new(crate::effects::SacrificePlayerEffect::new(
                chosen.clone(),
                Value::Count(chosen),
                PlayerFilter::You,
            )),
            Effect::new(crate::effects::mana::AddScaledManaEffect::new(
                vec![ManaSymbol::Colorless],
                Value::EffectValue(result_id),
                PlayerFilter::You,
            )),
        ];

        preserve_nested_result_value_links(&mut effects, None);

        let with_id = effects[0]
            .as_with_id()
            .expect("the sacrifice producer should retain its result ID");
        assert_eq!(with_id.id, result_id);
        assert!(
            with_id
                .effect
                .downcast_ref::<crate::effects::SacrificePlayerEffect>()
                .is_some()
        );
    }

    #[test]
    fn exile_keeps_the_result_id_used_by_following_token_count() {
        let result_id = EffectId(11);
        let token = CardDefinitionBuilder::new(CardId::new(), "Zombie")
            .token()
            .card_types(vec![CardType::Creature])
            .build();
        let query = ironsmith_core::PriorEffectMetricQuery::new(
            ironsmith_core::EffectMetricSource::AffectedObjects,
            ironsmith_core::EffectMetric::Count,
        )
        .with_action(ironsmith_core::PriorEffectAction::Exiled);
        let mut effects = vec![
            Effect::new(crate::effects::ExileEffect::all(ObjectFilter::creature())),
            Effect::new(crate::effects::CreateTokenEffect::you(
                token,
                Value::PriorEffectMetric {
                    effect_id: result_id,
                    query,
                },
            )),
        ];

        preserve_nested_result_value_links(&mut effects, None);

        let with_id = effects[0]
            .as_with_id()
            .expect("the exile producer should retain its result ID");
        assert_eq!(with_id.id, result_id);
        assert!(
            with_id
                .effect
                .downcast_ref::<crate::effects::ExileEffect>()
                .is_some()
        );
    }

    #[test]
    fn explicit_tag_affected_suppresses_nested_automatic_result_tag() {
        let target = TargetAst::Object(
            ObjectFilter::creature(),
            Some(crate::cards::builders::TextSpan::synthetic()),
            None,
        );
        let ast = EffectAst::TagAffected {
            effect: Box::new(EffectAst::subject_verb_destroy(target)),
            tag: ironsmith_compiler_semantic::tag::declared_key("linked_primary"),
        };
        let mut ctx = EffectLoweringContext::new();
        ctx.auto_tag_object_targets = true;

        let (effects, _) = compile_effect(&ast, &mut ctx).expect("explicit tagged destroy");
        let debug = format!("{effects:#?}");

        assert!(debug.contains("linked_primary"), "{debug}");
        assert!(!debug.contains("destroyed_"), "{debug}");
        assert_eq!(
            ctx.last_object_tag.as_ref().map(|tag| tag.as_str()),
            Some("linked_primary")
        );
    }

    #[test]
    fn source_reference_capture_retains_an_executable_tagged_effect() {
        let ast = EffectAst::TagAffected {
            effect: Box::new(EffectAst::subject_verb_explicit_target_only(
                TargetAst::Object(ObjectFilter::source(), None, None),
            )),
            tag: ironsmith_compiler_semantic::tag::declared_key("source_antecedent"),
        };
        let mut ctx = EffectLoweringContext::new();
        let (effects, choices) = compile_effect(&ast, &mut ctx).expect("source capture");
        assert!(choices.is_empty(), "source capture must not announce a target");
        let [effect] = effects.as_slice() else {
            panic!("expected a source capture: {effects:#?}");
        };
        let tagged = effect.as_tagged().expect("source reference tag");
        let capture = tagged.effect.downcast_ref::<crate::effects::TargetOnlyEffect>()
            .expect("source capture action");
        assert!(matches!(capture.target.base(), ChooseSpec::Source));
    }

    #[test]
    fn chosen_collection_wrapper_keeps_an_explicit_target_slot_tag() {
        let target = TargetAst::Object(
            ObjectFilter::creature(),
            Some(crate::cards::builders::TextSpan::synthetic()),
            None,
        );
        let ast = EffectAst::TagAffected {
            effect: Box::new(EffectAst::subject_verb_explicit_target_only(target)),
            tag: crate::tag::CompilerReferenceTag::ChosenObjects.bind(),
        };
        let mut ctx = EffectLoweringContext::new();
        ctx.auto_tag_object_targets = true;

        let (effects, _) = compile_effect(&ast, &mut ctx).expect("chosen target slot");
        let [outer] = effects.as_slice() else {
            panic!("expected one doubly tagged target slot: {effects:#?}");
        };
        let outer = outer
            .as_tagged()
            .expect("chosen collection should remain the outer tag");
        assert_eq!(
            outer.tag.as_str(),
            crate::tag::CompilerReferenceTag::ChosenObjects.as_str()
        );
        let inner = outer
            .effect
            .as_tagged()
            .expect("explicit target slot should retain its automatic tag");
        assert_eq!(inner.tag.as_str(), "targeted_0");
        assert!(
            inner
                .effect
                .downcast_ref::<crate::effects::TargetOnlyEffect>()
                .is_some()
        );
        assert_eq!(
            ctx.last_object_tag.as_ref().map(|tag| tag.as_str()),
            Some(crate::tag::CompilerReferenceTag::ChosenObjects.as_str())
        );
    }
}

/// The one player every alternative of an inline "A or B" choice names as
/// its performer, if all alternatives lead with the same explicit player.
fn common_choose_one_mode_actor(
    modes: &[crate::cards::builders::ChooseOneModeAst],
) -> Option<PlayerAst> {
    let mut actor = None;
    for mode in modes {
        let Some(EffectAst::SubjectVerb(subject_verb)) = mode.effects.first() else {
            return None;
        };
        let player = subject_verb.subject.player;
        if matches!(
            player,
            PlayerAst::You | PlayerAst::Implicit | PlayerAst::Any | PlayerAst::Opponent
        ) {
            return None;
        }
        match actor {
            None => actor = Some(player),
            Some(existing) if existing == player => {}
            Some(_) => return None,
        }
    }
    actor
}

#[cfg(test)]
mod counter_movement_antecedent_tests {
    use super::*;
    #[test]
    fn nested_movement_antecedents_do_not_borrow_another_counter_kinds_receipt() {
        use ironsmith_core::{CounterType, PriorEffectAction};
        let charge = Effect::new(crate::effects::SequenceEffect::new(vec![
            Effect::new(crate::effects::MoveCountersEffect::new(
                CounterType::Charge, 1, crate::target::ChooseSpec::Source,
                crate::target::ChooseSpec::creature())),
        ]));
        let plus_one = Effect::new(crate::effects::SequenceEffect::new(vec![
            Effect::new(crate::effects::MoveCountersEffect::plus_one_counters(1)),
        ]));
        assert!(nested_effect_performs_action(&charge, PriorEffectAction::CountersMoved(CounterType::Charge)));
        assert!(!nested_effect_performs_action(&charge, PriorEffectAction::CountersMoved(CounterType::PlusOnePlusOne)));
        assert!(nested_effect_performs_action(&plus_one, PriorEffectAction::CountersMoved(CounterType::PlusOnePlusOne)));
        assert!(!nested_effect_performs_action(&plus_one, PriorEffectAction::CountersMoved(CounterType::Charge)));
    }
}

fn merge_search_destination_alternatives(
    modes: &[crate::effect::EffectMode],
) -> Option<Vec<Effect>> {
    let [first, second] = modes else {
        return None;
    };
    fn search_index(effects: &[Effect]) -> Option<(usize, String, crate::zone::Zone)> {
        effects.iter().enumerate().find_map(|(index, effect)| {
            let tagged = effect.downcast_ref::<crate::effects::TaggedEffect>()?;
            let search = tagged
                .effect
                .downcast_ref::<crate::effects::SearchLibraryEffect>()?;
            Some((index, tagged.tag.as_str().to_string(), search.destination))
        })
    }
    let (first_index, first_tag, first_destination) = search_index(&first.effects)?;
    let (second_index, second_tag, second_destination) = search_index(&second.effects)?;
    if first_index != second_index
        || first.effects.len() != second.effects.len()
        || first_destination == second_destination
        || !matches!(
            (first_destination, second_destination),
            (crate::zone::Zone::Hand, crate::zone::Zone::Graveyard)
                | (crate::zone::Zone::Graveyard, crate::zone::Zone::Hand)
        )
    {
        return None;
    }
    let normalize = |effects: &[Effect], tag: &str, destination: crate::zone::Zone| {
        format!("{effects:?}")
            .replace(tag, "__found__")
            .replace(&format!("destination: {destination:?}"), "destination: __zone__")
    };
    if normalize(&first.effects, &first_tag, first_destination)
        != normalize(&second.effects, &second_tag, second_destination)
    {
        return None;
    }
    let mut merged = first.effects.clone();
    let tagged = merged[first_index].downcast_ref::<crate::effects::TaggedEffect>()?;
    let search = tagged
        .effect
        .downcast_ref::<crate::effects::SearchLibraryEffect>()?
        .clone()
        .with_alternative_destination(second_destination);
    merged[first_index] = Effect::new(search).tag(tagged.tag.clone());
    Some(merged)
}

/// Bind object target atoms occurring inside numeric values to ordinary
/// target declarations and stable result tags. A presentation-only `target`
/// marker must never widen a value's filter to every matching object.
pub(super) fn bind_value_object_targets(
    value: &mut Value,
    ctx: &mut EffectLoweringContext,
    prelude: &mut Vec<Effect>,
    choices: &mut Vec<ChooseSpec>,
) {
    fn bind_filter(filter: &mut ObjectFilter, ctx: &mut EffectLoweringContext,
        prelude: &mut Vec<Effect>, choices: &mut Vec<ChooseSpec>) {
        if filter.is_target_object {
            let mut selected = filter.clone();
            selected.is_target_object = false;
            let choice = ChooseSpec::target(ChooseSpec::Object(selected));
            let tag = ctx.next_tag("targeted_value");
            prelude.push(Effect::new(crate::effects::TargetOnlyEffect::new(choice.clone())).tag(tag.clone()));
            choices.push(choice);
            filter.is_target_object = false;
            filter.tagged_constraints.push(TaggedObjectConstraint { tag,
                relation: TaggedOpbjectRelation::IsTaggedObject });
            return;
        }
        for nested in &mut filter.any_of { bind_filter(nested, ctx, prelude, choices); }
        for field in { let fields__ = &mut **filter; [&mut fields__.mana_from_source_spent_to_cast, &mut fields__.targets_object,
            &mut fields__.targets_only_object, &mut fields__.not_targeted_by_ability_from,
            &mut fields__.attached_to_object,
            &mut fields__.with_attached_object, &mut fields__.without_attached_object,
            &mut fields__.could_enchant_object, &mut fields__.controller_controls,
            &mut fields__.blocked_or_was_blocked_by_this_turn] } {
            if let Some(nested) = field.as_mut() { bind_filter(nested, ctx, prelude, choices); }
        }
        if let Some(would) = filter.would_act_on.as_mut() {
            bind_filter(&mut would.object, ctx, prelude, choices);
        }
    }
    match value {
        Value::SurfaceHinted { value, .. } | Value::Scaled(value, _)
        | Value::DividedRoundedDown(value, _) | Value::HalfRoundedDown(value) =>
            bind_value_object_targets(value, ctx, prelude, choices),
        Value::Add(left, right) | Value::Min(left, right) => {
            bind_value_object_targets(left, ctx, prelude, choices);
            bind_value_object_targets(right, ctx, prelude, choices);
        }
        Value::Count(filter) | Value::CountScaled(filter, _) | Value::GreatestCount(filter)
        | Value::LeastCount(filter) | Value::GreatestSharedCreatureTypeCount(filter)
        | Value::GreatestSharedNameCount(filter) | Value::CardTypesSharedByAll(filter)
        | Value::TotalPower(filter)
        | Value::TotalToughness(filter) | Value::TotalManaValue(filter)
        | Value::GreatestPower(filter) | Value::GreatestToughness(filter)
        | Value::GreatestManaValue(filter) | Value::LeastPower(filter)
        | Value::LeastToughness(filter) | Value::LeastManaValue(filter)
        | Value::BasicLandTypesAmong(filter) | Value::CreatureTypesAmong(filter)
        | Value::PermanentTypesAmong(filter) | Value::CardTypesAmong(filter)
        | Value::ColorsAmong(filter) | Value::ColorPairsAmong(filter)
        | Value::DistinctCounterTypesAmong(filter) | Value::DistinctNames(filter)
        | Value::DistinctManaValues(filter) | Value::DistinctManaCosts(filter)
        | Value::UnlockedDoorsAmong(filter) | Value::DistinctPowers(filter) => bind_filter(filter, ctx, prelude, choices),
        _ => {}
    }
}
