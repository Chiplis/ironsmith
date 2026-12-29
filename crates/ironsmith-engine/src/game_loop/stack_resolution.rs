use crate::effects::PreparedActionCapability as _;
use super::*;
use crate::effects::rebase_target_scope;
use crate::game_loop::targeting::DeclaredTarget;
use crate::triggers::Trigger;

// The compiler lowers a mixed "for each target" to parallel views
// of the same declaration. They form one ordered instruction. Let the
// controller pick the next recipient after each complete iteration.
fn mixed_target_iterations(
    game: &mut GameState,
    ctx: &mut crate::effects::ExecutionContext,
    effects: &[Effect],
) -> Result<Option<Vec<crate::effects::CompletedEffectOutputs>>, crate::effects::ExecutionError> {
    use crate::effects::{ForEachTaggedEffect, ForPlayersEffect, TaggedEffect, TargetOnlyEffect};
    use crate::effects::composition::scoped_choice::{SingleChoicePolicy, select_typed_option};
    let [declaration, players, objects] = effects else { return Ok(None) };
    let Some(declaration) = declaration.downcast_ref::<TaggedEffect>() else { return Ok(None) };
    let Some(players) = players.downcast_ref::<ForPlayersEffect>() else { return Ok(None) };
    let Some(group) = objects.downcast_ref::<ForEachTaggedEffect>() else { return Ok(None) };
    if group.tag != declaration.tag || !players.sequential
        || !matches!(players.filter, crate::target::PlayerFilter::AliasedTarget(_))
        || !declaration.effect.downcast_ref::<TargetOnlyEffect>().is_some_and(|target|
            target.explicit_declaration && matches!(target.target.base(), crate::target::ChooseSpec::ObjectOrPlayer(..)))
    {
        return Ok(None);
    }
    let mut remaining = Vec::new();
    for id in players.selected_players(game, ctx)? {
        if let Some(player) = game.player(id) {
            remaining.push((player.name.clone(), Some(id), None));
        }
    }
    for card in ctx.get_tagged_all(&group.tag).into_iter().flatten() {
        remaining.push((card.name.to_string(), None, Some(card.clone())));
    }
    let mut outputs = Vec::new();
    while !remaining.is_empty() {
        let index = if remaining.len() == 1 {
            0
        } else {
            let options = remaining.iter().enumerate()
                .map(|(index, (name, _, _))| (index, name.clone())).collect::<Vec<_>>();
            let controller = ctx.controller;
            let Some(index) = select_typed_option(game, ctx, controller,
                "Choose the next target", &options, SingleChoicePolicy::Strict)? else { break };
            index
        };
        let (_, player, object) = remaining.remove(index);
        let result = if let Some(player) = player {
            let mut one = players.clone();
            one.filter = crate::target::PlayerFilter::Specific(player);
            crate::effects::execute_effect_with_outputs(game, &Effect::new(one), ctx)?
        } else {
            ctx.with_object_tag(group.tag.clone(), object.into_iter().collect(), |ctx|
                crate::effects::execute_effect_with_outputs(game, objects, ctx))?
        };
        outputs.push(result);
        if ctx.decision_maker.awaiting_choice() || ctx.resolution_stopped() { break; }
    }
    Ok(Some(outputs))
}

pub(crate) fn active_target_assignments_for_effect(
    effect: &Effect,
    chosen_modes: Option<&[usize]>,
    consumed_modal_selection: &mut bool,
    declared_targets: &mut Vec<DeclaredTarget>,
    assignments: &[crate::game_state::TargetAssignment],
    cursor: &mut usize,
) -> Vec<crate::game_state::TargetAssignment> {
    let counter_roles = targeting::counter_transfer_target_bindings(effect, declared_targets);
    let target_profile = effect.target_selection_profile();
    let count = count_target_selection_slots_for_effect(
        effect,
        chosen_modes,
        consumed_modal_selection,
        declared_targets,
    );
    if let Some(roles) = counter_roles {
        let start = *cursor;
        let mut next = start;
        let mut selected = Vec::new();
        for (_spec, previous) in roles {
            let index = previous.unwrap_or_else(|| {
                let index = next;
                next += 1;
                index
            });
            if let Some(assignment) = assignments.get(index) {
                selected.push(assignment.clone());
            }
        }
        *cursor = start.saturating_add(count).min(assignments.len());
        return selected;
    }
    if count == 1
        && let Some(profile) = effect.target_selection_profile()
    {
        if let Some(next) = assignments.get(*cursor)
            && (next.spec == *profile.spec
                || next.spec.base() == profile.spec.base()
                || (profile.chooser.is_some()
                    && crate::targeting::target_spec_matches_chooser_assignment(
                        profile.spec,
                        &next.spec,
                    )))
        {
            *cursor += 1;
            return vec![next.clone()];
        }
        return Vec::new();
    }
    if count == 0
        && let Some(profile) = target_profile
        && targeting::requires_target_selection(profile.spec)
        && let Some(reused) =
            assignments[..(*cursor).min(assignments.len())]
                .iter()
                .find(|assignment| {
                    targeting::target_spec_reuses_declared_target(profile.spec, &assignment.spec)
                })
    {
        // Target planning deliberately omitted this effect's duplicate
        // requirement. Rebind execution to the same earlier assignment even
        // when an intervening effect declared a different target.
        return vec![reused.clone()];
    }
    if count == 0 && target_profile.is_none() {
        // Composite programs can reuse several declarations (for example,
        // separate win/loss targets in a repeated coin-flip process). They
        // have no single profile and must not inherit only the last target.
        fn mark_reused(
            effect: &Effect,
            prior: &[crate::game_state::TargetAssignment],
            selected: &mut [bool],
        ) {
            if let Some(profile) = effect.target_selection_profile() {
                if targeting::requires_target_selection(profile.spec)
                    && let Some(index) = prior.iter().position(|assignment| {
                        targeting::target_spec_reuses_declared_target(profile.spec, &assignment.spec)
                    })
                {
                    selected[index] = true;
                }
            } else {
                effect.visit_child_effects(&mut |child| mark_reused(child, prior, selected));
            }
        }
        let prior = &assignments[..(*cursor).min(assignments.len())];
        let mut reused = vec![false; prior.len()];
        mark_reused(effect, prior, &mut reused);
        let selected = prior.iter().zip(reused).filter_map(|(assignment, reused)| {
            reused.then(|| assignment.clone())
        }).collect::<Vec<_>>();
        if !selected.is_empty() {
            return selected;
        }
    }
    let start = *cursor;
    let end = start.saturating_add(count).min(assignments.len());
    *cursor = end;
    let selected = assignments[start..end].to_vec();
    if !selected.is_empty() {
        return selected;
    }

    if let Some(profile) = effect.target_selection_profile()
        && let Some(next) = assignments.get(*cursor)
        && (next.spec == *profile.spec
            || next.spec.base() == profile.spec.base()
            || (profile.chooser.is_some()
                && crate::targeting::target_spec_matches_chooser_assignment(
                    profile.spec,
                    &next.spec,
                )))
    {
        *cursor += 1;
        return vec![next.clone()];
    }

    selected
}

fn player_filter_references_target_player(filter: &crate::target::PlayerFilter) -> bool {
    use crate::target::PlayerFilter;

    match filter {
        PlayerFilter::Target(_)
        | PlayerFilter::TargetPlayerOrControllerOfTarget
        | PlayerFilter::TargetPlayerOrRelatedPlayerOfTarget(_) => true,
        PlayerFilter::Excluding { base, excluded } => {
            player_filter_references_target_player(base)
                || player_filter_references_target_player(excluded)
        }
        PlayerFilter::QuantityGreaterThanPlayer { base, other, .. } => {
            player_filter_references_target_player(base)
                || player_filter_references_target_player(other)
        }
        PlayerFilter::CardsInHandAtLeastMoreThanYou { base, .. }
        | PlayerFilter::HasMoreLifeThanYou { base }
        | PlayerFilter::MostLifeTiedAmong { base }
        | PlayerFilter::LostLifeThisTurn { base }
        | PlayerFilter::OpponentOf(base)
        | PlayerFilter::PlayerToLeftOf(base)
        | PlayerFilter::MaxSpeed { base, .. } => player_filter_references_target_player(base),
        _ => false,
    }
}

fn object_filter_references_target_player(filter: &crate::target::ObjectFilter) -> bool {
    [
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
    ]
    .into_iter()
    .flatten()
    .any(player_filter_references_target_player)
        || filter
            .targets_object
            .as_deref()
            .is_some_and(object_filter_references_target_player)
        || filter
            .targets_only_object
            .as_deref()
            .is_some_and(object_filter_references_target_player)
        || filter
            .attached_to_object
            .as_deref()
            .is_some_and(object_filter_references_target_player)
        || filter
            .any_of
            .iter()
            .any(object_filter_references_target_player)
}

fn pop_sneak_attack_target(game: &mut GameState, source: ObjectId) -> Option<AttackTarget> {
    game.pop_sneak_attack_target(source)
}

fn stack_entry_cast_alternative_matches(
    game: &GameState,
    entry: &StackEntry,
    obj: &crate::object::Object,
    predicate: impl Fn(&crate::alternative_cast::AlternativeCastingMethod) -> bool,
) -> bool {
    // The cast proposal froze the selected price independently of its origin
    // wrapper. Reuse that receipt after ExactPermission/AlternativePrice casts.
    if let Some(method)=obj.cast_alternative_method_owned(){return predicate(&method)}
    match &entry.casting_method {
        CastingMethod::Alternative(idx) => obj
            .alternative_casts
            .get(*idx)
            .is_some_and(|method| predicate(method)),
        CastingMethod::PlayFrom {
            use_alternative: Some(idx),
            zone,
            ..
        }
        | CastingMethod::SplitOtherHalfPlayFrom {
            use_alternative: Some(idx),
            zone,
            ..
        } => crate::decision::resolve_play_from_alternative_method(
            game,
            entry.controller,
            obj,
            *zone,
            *idx,
        )
        .or_else(|| obj.cast_alternative_method_owned())
        .is_some_and(|method| predicate(&method)),
        _ => false,
    }
}

fn stack_entry_cast_with_named_alternative(game: &GameState, entry: &StackEntry, obj: &crate::object::Object, name: &str) -> bool {
    stack_entry_cast_alternative_matches(game, entry, obj, |method| method.name().eq_ignore_ascii_case(name))
}

fn choose_spec_references_target_player(spec: &crate::target::ChooseSpec) -> bool {
    use crate::target::ChooseSpec;

    match spec {
        ChooseSpec::SurfaceHinted { spec, .. }
        | ChooseSpec::Target(spec)
        | ChooseSpec::WithCount(spec, _)
        | ChooseSpec::WithCountValue(spec, _, _) => choose_spec_references_target_player(spec),
        ChooseSpec::Player(filter)
        | ChooseSpec::EachPlayer(filter)
        | ChooseSpec::PlayerOrPlaneswalker(filter) => {
            player_filter_references_target_player(filter)
        }
        ChooseSpec::ObjectOrPlayer(object_filter, player_filter) => {
            object_filter_references_target_player(object_filter)
                || player_filter_references_target_player(player_filter)
        }
        ChooseSpec::Object(filter) | ChooseSpec::All(filter) => {
            object_filter_references_target_player(filter)
        }
        ChooseSpec::SpecificObject(_)
        | ChooseSpec::SpecificPlayer(_)
        | ChooseSpec::AnyTarget
        | ChooseSpec::AnyOtherTarget
        | ChooseSpec::AttackedPlayerOrPlaneswalker
        | ChooseSpec::Source
        | ChooseSpec::SourceController
        | ChooseSpec::SourceOwner
        | ChooseSpec::Tagged(_)
        | ChooseSpec::Iterated => false,
    }
}

fn runtime_modification_references_target_player(
    modification: &crate::effects::continuous::RuntimeModification,
) -> bool {
    matches!(
        modification,
        crate::effects::continuous::RuntimeModification::ChangeControllerToPlayer(player)
            if player_filter_references_target_player(player)
    )
}

fn effect_references_prior_target_player(effect: &Effect) -> bool {
    if let Some(apply) = effect.downcast_ref::<crate::effects::ApplyContinuousEffect>()
        && (apply
            .runtime_modifications
            .iter()
            .any(runtime_modification_references_target_player)
            || apply
                .target_spec
                .as_ref()
                .is_some_and(choose_spec_references_target_player))
    {
        return true;
    }

    let mut found = false;
    effect.visit_child_effects(&mut |child| {
        if !found && effect_references_prior_target_player(child) {
            found = true;
        }
    });
    found
}

fn previous_player_target_assignments(
    targets: &[crate::effects::ResolvedTarget],
    assignments: &[crate::game_state::TargetAssignment],
    before: usize,
) -> Vec<crate::game_state::TargetAssignment> {
    assignments
        .iter()
        .take(before)
        .filter(|assignment| {
            targets[assignment.range.clone()]
                .iter()
                .any(|target| matches!(target, crate::effects::ResolvedTarget::Player(_)))
        })
        .cloned()
        .collect()
}

pub(crate) fn previous_object_target_assignments(
    targets: &[crate::effects::ResolvedTarget],
    assignments: &[crate::game_state::TargetAssignment],
    before: usize,
) -> Vec<crate::game_state::TargetAssignment> {
    assignments
        .iter()
        .take(before)
        .filter(|assignment| {
            // CR 608.2b: an emptied assignment is an announced target that
            // became illegal. Keep it in scope so a reference to it ("target
            // creature ... deals damage") resolves to nothing instead of
            // borrowing another surviving target that also fits its filter.
            assignment.range.is_empty()
                || targets[assignment.range.clone()]
                    .iter()
                    .any(|target| matches!(target, crate::effects::ResolvedTarget::Object(_)))
        })
        .cloned()
        .collect()
}

/// "The next N damage that would be dealt to target A ... is dealt to another
/// target B instead": A was declared by the preceding target declaration and
/// may be an object or a player.
fn effect_references_prior_declared_targets(effect: &Effect) -> bool {
    effect
        .downcast_ref::<crate::effects::RedirectNextDamageToTargetEffect>()
        .is_some_and(|redirect| {
            redirect.protected_target.is_some()
                && redirect.destination
                    == crate::effects::RedirectNextDamageDestination::TargetObject
                && redirect
                    .destination_target
                    .as_ref()
                    .is_some_and(|destination| destination.is_target())
        })
}

pub(crate) fn effect_references_prior_object_targets(effect: &Effect) -> bool {
    // "Target creature you control deals damage ... to target creature you
    // don't control" (Ram Through): the acting source keeps its announced
    // target contract, so the source's earlier declaration stays in scope.
    // Result-recording and tagging wrappers are transparent here: "...
    // Create a token for each excess damage dealt this way" (Windswift
    // Slice) records the damage under an effect id around the tagged action.
    let mut unwrapped = effect;
    loop {
        if let Some(tagged) = unwrapped.downcast_ref::<crate::effects::TaggedEffect>() {
            unwrapped = tagged.effect.as_ref();
        } else if let Some(with_id) = unwrapped.downcast_ref::<crate::effects::WithIdEffect>() {
            unwrapped = with_id.effect.as_ref();
        } else {
            break;
        }
    }
    if unwrapped
        .downcast_ref::<crate::effects::ExecuteWithSourceEffect>()
        .is_some_and(|with_source| with_source.source.is_target())
    {
        return true;
    }
    effect
        .downcast_ref::<crate::effects::FightEffect>()
        .is_some()
        // Keep the earlier Equipment or Aura targets even when the host is
        // tagged and a reflexive trigger needs the attachment's result.
        || unwrapped
            .downcast_ref::<crate::effects::AttachObjectsEffect>()
            .is_some_and(|attach| attach.objects.is_target())
        || effect
            .downcast_ref::<crate::effects::ScheduleDelayedTriggerEffect>()
            .is_some_and(|schedule| schedule.target_tag.is_some())
}

fn representative_segment_targets(
    game: &GameState,
    ctx: &mut ExecutionContext,
    effect: &Effect,
    effect_target_assignments: Vec<crate::game_state::TargetAssignment>,
) -> Result<Option<Vec<crate::effects::ResolvedTarget>>, crate::effects::ExecutionError> {
    ctx.with_temp_target_assignments(effect_target_assignments, |ctx| {
        let Some(profile) = effect.target_selection_profile() else {
            return Ok(None);
        };
        // Applicability reads captured target declarations and explicit
        // references. A non-targeted object choice belongs to the selected
        // instruction, so candidate evaluation cannot acquire it or consume
        // randomness from a counted choice.
        let spec = if profile.spec.is_target() {
            profile.spec
        } else {
            if profile.spec.count().is_random() {
                return Ok(None);
            }
            match profile.spec.base() {
                crate::target::ChooseSpec::Object(_)
                | crate::target::ChooseSpec::All(_)
                | crate::target::ChooseSpec::EachPlayer(_) => return Ok(None),
                _ => profile.spec,
            }
        };
        let object_id =
            match crate::effects::helpers::resolve_single_object_from_spec(game, spec, ctx) {
                Ok(id) => id,
                Err(crate::effects::ExecutionError::InvalidTarget) => return Ok(None),
                Err(err) => return Err(err),
            };
        Ok(Some(vec![crate::effects::ResolvedTarget::Object(
            object_id,
        )]))
    })
}

fn apply_self_replacement_tag_prelude(
    game: &GameState,
    ctx: &mut ExecutionContext,
    effects: &[Effect],
) -> Result<(), crate::effects::ExecutionError> {
    for effect in effects {
        if ctx.decision_maker.awaiting_choice() || ctx.resolution_stopped() {
            break;
        }
        let Some(binding) = effect.0.as_resolution_prelude() else {
            break;
        };
        binding.bind_resolution_prelude(game, ctx)?;
    }
    Ok(())
}

fn apply_self_replacement_tag_prelude_with_outputs(
    game: &mut GameState,
    ctx: &mut ExecutionContext,
    effects: &[Effect],
) -> Result<Vec<crate::effects::CompletedEffectOutputs>, crate::effects::ExecutionError> {
    let mut outputs = Vec::new();
    for effect in effects {
        if ctx.decision_maker.awaiting_choice()
            || ctx.resolution_stopped()
            || !effect.is_resolution_prelude()
        {
            break;
        }
        outputs.push(crate::effects::execute_effect_with_outputs(
            game, effect, ctx,
        )?);
    }
    Ok(outputs)
}

fn apply_self_replacement_declared_target_tags(
    game: &GameState,
    ctx: &mut ExecutionContext,
    effects: &[Effect],
    chosen_modes: Option<&[usize]>,
    valid_target_assignments: &[crate::game_state::TargetAssignment],
    assignment_cursor: usize,
) {
    let mut temp_cursor = assignment_cursor;
    let mut temp_consumed_modal_selection = false;
    let mut temp_declared_targets = Vec::new();

    for effect in effects {
        let Some(tagged) = effect.downcast_ref::<crate::effects::TaggedEffect>() else {
            let _ = active_target_assignments_for_effect(
                effect,
                chosen_modes,
                &mut temp_consumed_modal_selection,
                &mut temp_declared_targets,
                valid_target_assignments,
                &mut temp_cursor,
            );
            continue;
        };

        let assignments = active_target_assignments_for_effect(
            effect,
            chosen_modes,
            &mut temp_consumed_modal_selection,
            &mut temp_declared_targets,
            valid_target_assignments,
            &mut temp_cursor,
        );
        let mut snapshots = assignments
            .iter()
            .flat_map(|assignment| ctx.targets[assignment.range.clone()].iter())
            .filter_map(|target| match target {
                crate::effects::ResolvedTarget::Object(id) => game.object(*id).and_then(|object| {
                    crate::snapshot::ObjectSnapshot::capture_for_execution(object, game)
                }),
                crate::effects::ResolvedTarget::Player(_) => None,
            })
            .collect::<Vec<_>>();
        // A replacement of "put a counter on that creature" inherits
        // the original, nontargeted recipient. The default instruction
        // doesn't execute, so its output tag has no receipt of its own.
        if snapshots.is_empty()
            && let Some(counters) = tagged.effect.downcast_ref::<crate::effects::PutCountersEffect>()
            && let crate::target::ChooseSpec::Tagged(tag) = counters.target.base()
            && let Some(bound) = ctx.get_tagged_all(tag)
        {
            snapshots.extend(bound.iter().cloned());
        }
        if snapshots.is_empty()
            && effect.target_selection_profile().is_some()
            && let Some(snapshot) = ctx.targets.iter().find_map(|target| match target {
                crate::effects::ResolvedTarget::Object(id) => game.object(*id).and_then(|object| {
                    crate::snapshot::ObjectSnapshot::capture_for_execution(object, game)
                }),
                crate::effects::ResolvedTarget::Player(_) => None,
            })
        {
            snapshots.push(snapshot);
        }
        if snapshots.is_empty() {
            continue;
        }
        ctx.tag_objects(tagged.tag.clone(), snapshots.clone());
        if tagged.tag.as_str() != "__it__" && tagged.tag.as_str() != "__copied_stack_object__" {
            ctx.tag_objects(crate::tag::TagKey::from("__it__"), snapshots);
        }
    }
}

fn collect_tagged_constraints_from_spec(
    spec: &crate::target::ChooseSpec,
    out: &mut Vec<crate::tag::TagKey>,
) {
    match spec {
        crate::target::ChooseSpec::SurfaceHinted { spec, .. }
        | crate::target::ChooseSpec::Target(spec)
        | crate::target::ChooseSpec::WithCount(spec, _)
        | crate::target::ChooseSpec::WithCountValue(spec, _, _) => {
            collect_tagged_constraints_from_spec(spec, out);
        }
        _ => {
            let filter = match spec.base() {
                crate::target::ChooseSpec::Object(filter)
                | crate::target::ChooseSpec::ObjectOrPlayer(filter, _) => Some(filter),
                _ => None,
            };
            if let Some(filter) = filter {
                for constraint in &filter.tagged_constraints {
                    if !out.contains(&constraint.tag) {
                        out.push(constraint.tag.clone());
                    }
                }
            }
        }
    }
}

fn apply_self_replacement_referenced_target_tags(
    game: &GameState,
    ctx: &mut ExecutionContext,
    effects: &[Effect],
) {
    let Some(snapshot) = ctx.targets.iter().find_map(|target| match target {
        crate::effects::ResolvedTarget::Object(id) => game.object(*id).and_then(|object| {
            crate::snapshot::ObjectSnapshot::capture_for_execution(object, game)
        }),
        crate::effects::ResolvedTarget::Player(_) => None,
    }) else {
        return;
    };

    let mut tags = Vec::new();
    for effect in effects {
        if let Some(profile) = effect.target_selection_profile() {
            collect_tagged_constraints_from_spec(profile.spec, &mut tags);
        }
    }

    for tag in tags {
        if !ctx.tagged_objects.contains_key(&tag) {
            ctx.tag_object(tag, snapshot.clone());
        }
    }
}

/// A "may put [one of] those cards ... instead" branch replaces only
/// moves actually chosen. The original return instruction still applies to
/// the other legal targets (all of them when the player declines).
fn optional_return_remainder<'a>(
    defaults: &'a [Effect],
    replacement: &[Effect],
) -> Option<(&'a Effect, bool)> {
    use crate::effects::{MayEffect, MoveToZoneEffect, ReturnFromGraveyardToHandEffect, ReturnToHandEffect, TaggedEffect};
    use crate::target::ChooseSpec;
    let [choice] = replacement else { return None };
    let may = choice.downcast_ref::<MayEffect>()?;
    let [alternative] = may.effects.as_slice() else { return None };
    let movement = alternative.downcast_ref::<TaggedEffect>()?.effect.downcast_ref::<MoveToZoneEffect>()?;
    let (original, prelude) = defaults.split_last()?;
    if !prelude.iter().all(|e| e.is_resolution_prelude() || e.downcast_ref::<crate::effects::TargetOnlyEffect>().is_some()) {
        return None;
    }
    let tagged = original.downcast_ref::<TaggedEffect>()?;
    let linked = match movement.target.base() {
        ChooseSpec::Tagged(tag) => tag == &tagged.tag,
        ChooseSpec::Object(f) => f.tagged_constraints.iter().any(|c| {
            c.tag == tagged.tag && c.relation == crate::filter::TaggedOpbjectRelation::IsTaggedObject
        }),
        _ => false,
    };
    let target = if let Some(e) = tagged.effect.downcast_ref::<ReturnToHandEffect>() {
        &e.spec
    } else if let Some(e) = tagged.effect.downcast_ref::<ReturnFromGraveyardToHandEffect>() {
        &e.target
    } else {
        &tagged.effect.downcast_ref::<MoveToZoneEffect>()?.target
    };
    if !target.is_target() || !(linked || *target == movement.target) {
        return None;
    }
    let partial = linked && target.count().max.is_some_and(|max| max > 1);
    Some((original, partial))
}

fn evaluate_self_replacement_branch(
    game: &GameState,
    ctx: &mut ExecutionContext,
    branch: &crate::resolution::SelfReplacementBranch,
    segment_effects: &[Effect],
    representative_effect: Option<&Effect>,
    representative_assignments: Vec<crate::game_state::TargetAssignment>,
    chosen_modes: Option<&[usize]>,
    valid_target_assignments: &[crate::game_state::TargetAssignment],
    assignment_cursor: usize,
) -> Result<bool, crate::effects::ExecutionError> {
    ctx.with_query_scope(|ctx| {
        apply_self_replacement_tag_prelude(game, ctx, segment_effects)?;
        // The replacement gate may refer to the original announced target
        // ("its controller") before the default instruction runs. Bind only
        // those declarations inside this temporary query scope.
        apply_self_replacement_declared_target_tags(
            game, ctx, segment_effects, chosen_modes,
            valid_target_assignments, assignment_cursor,
        );
        let Some(effect) = representative_effect else {
            let result =
                crate::condition_eval::evaluate_condition_resolution(game, &branch.condition, ctx);
            return result;
        };

        let representative_targets =
            representative_segment_targets(game, ctx, effect, representative_assignments.clone())?;
        let result = ctx.with_temp_target_assignments(representative_assignments, |ctx| {
            if let Some(targets) = representative_targets {
                ctx.with_temp_targets(targets, |ctx| {
                    crate::condition_eval::evaluate_condition_resolution(
                        game,
                        &branch.condition,
                        ctx,
                    )
                })
            } else {
                crate::condition_eval::evaluate_condition_resolution(game, &branch.condition, ctx)
            }
        });
        result
    })
}

fn bind_singular_active_player_choice(
    game: &GameState,
    ctx: &mut ExecutionContext,
    references_active_player: bool,
) -> bool {
    if !references_active_player
        || !game.shared_team_turns_enabled()
        || game.active_players().len() <= 1
        || game
            .singular_active_player(ctx.combat.chosen_player)
            .is_some_and(|player| ctx.combat.chosen_player == Some(player))
    {
        return true;
    }

    let options = game
        .active_players()
        .into_iter()
        .filter_map(|player| {
            game.player(player)
                .map(|candidate| (candidate.name.to_string(), player))
        })
        .collect::<Vec<_>>();
    let Some(chosen) = crate::decisions::ask_choose_one(
        game,
        &mut ctx.decision_maker,
        ctx.controller,
        ctx.source,
        &options,
    ) else {
        return false;
    };
    if ctx.decision_maker.awaiting_choice() {
        return false;
    }
    ctx.combat.chosen_player = Some(chosen);
    true
}

fn bind_singular_combat_player_choice(
    game: &GameState,
    ctx: &mut ExecutionContext,
    references_player: bool,
    anchor: Option<PlayerId>,
    attacking: bool,
) -> bool {
    if !references_player || !game.shared_team_turns_enabled() {
        return true;
    }
    if attacking
        && ctx.triggering_event.as_ref().is_some_and(|event| {
            event
                .downcast::<crate::events::PlayerAttackDeclarationEvent>()
                .is_some()
        })
    {
        return true;
    }
    let Some(anchor) = anchor else {
        return true;
    };
    let options = game
        .team_players_for(anchor)
        .into_iter()
        .filter_map(|player| {
            game.player(player)
                .map(|candidate| (candidate.name.to_string(), player))
        })
        .collect::<Vec<_>>();
    let chosen = match options.as_slice() {
        [] => return true,
        [(_, player)] => *player,
        _ => {
            let Some(chosen) = crate::decisions::ask_choose_one(
                game,
                &mut ctx.decision_maker,
                ctx.controller,
                ctx.source,
                &options,
            ) else {
                return false;
            };
            if ctx.decision_maker.awaiting_choice() {
                return false;
            }
            chosen
        }
    };
    if attacking {
        ctx.combat.attacking_player = Some(chosen);
    } else {
        ctx.combat.defending_player = Some(chosen);
    }
    true
}

pub(crate) fn execute_resolution_program(
    game: &mut GameState,
    ctx: &mut ExecutionContext,
    controller: PlayerId,
    source_id: ObjectId,
    program: &crate::resolution::ResolutionProgram,
    chosen_modes: Option<&[usize]>,
    valid_target_assignments: &[crate::game_state::TargetAssignment],
) -> Result<Vec<crate::triggers::TriggerEvent>, GameLoopError> {
    execute_resolution_program_typed(
        game,
        ctx,
        controller,
        source_id,
        program,
        chosen_modes,
        valid_target_assignments,
    )
    .map_err(GameLoopError::ExecutionFailed)
}

/// Execute a resolution program. With `match_triggers_per_instruction`, the
/// events each instruction produces are matched against triggered abilities
/// as soon as that instruction finishes (CR 603.2, 603.6a): trigger
/// conditions and "enters" filters see the game as it was right after the
/// event, a permanent put onto the battlefield by a later instruction doesn't
/// trigger on an earlier one's event, and a watcher that leaves later in the
/// resolution still sees it. The matched abilities wait, as always, to be put
/// on the stack the next time a player would receive priority (CR 603.3).
#[allow(clippy::too_many_arguments)]
pub(crate) fn execute_resolution_program_with_trigger_matching(
    game: &mut GameState,
    ctx: &mut ExecutionContext,
    _controller: PlayerId,
    _source_id: ObjectId,
    program: &crate::resolution::ResolutionProgram,
    chosen_modes: Option<&[usize]>,
    valid_target_assignments: &[crate::game_state::TargetAssignment],
    match_triggers_per_instruction: bool,
) -> Result<Vec<crate::triggers::TriggerEvent>, GameLoopError> {
    execute_resolution_program_with_trigger_matching_typed(
        game,
        ctx,
        _controller,
        _source_id,
        program,
        chosen_modes,
        valid_target_assignments,
        match_triggers_per_instruction,
    )
    .map_err(GameLoopError::ExecutionFailed)
}
/// Execute a whole effect program while retaining typed errors and restoring
/// game and owned context on failure or an unanswered choice.
pub(crate) fn execute_resolution_program_typed(
    game: &mut GameState,
    ctx: &mut ExecutionContext,
    controller: PlayerId,
    source_id: ObjectId,
    program: &crate::resolution::ResolutionProgram,
    chosen_modes: Option<&[usize]>,
    valid_target_assignments: &[crate::game_state::TargetAssignment],
) -> Result<Vec<crate::triggers::TriggerEvent>, crate::effects::ExecutionError> {
    execute_resolution_program_with_trigger_matching_typed(
        game,
        ctx,
        controller,
        source_id,
        program,
        chosen_modes,
        valid_target_assignments,
        false,
    )
}

/// Actual completed child packets alongside the existing event projection.
/// Consumers retain children as published views, never another event history.
#[derive(Default)]
pub(crate) struct ResolutionProgramOutputs {
    pub(crate) events: Vec<crate::triggers::TriggerEvent>,
    pub(crate) outputs: Vec<crate::effects::CompletedEffectOutputs>,
}

pub(crate) fn execute_resolution_program_with_outputs_typed(
    game: &mut GameState,
    ctx: &mut ExecutionContext,
    controller: PlayerId,
    source_id: ObjectId,
    program: &crate::resolution::ResolutionProgram,
    chosen_modes: Option<&[usize]>,
    valid_target_assignments: &[crate::game_state::TargetAssignment],
) -> Result<ResolutionProgramOutputs, crate::effects::ExecutionError> {
    execute_resolution_program_with_trigger_matching_outputs_typed(
        game,
        ctx,
        controller,
        source_id,
        program,
        chosen_modes,
        valid_target_assignments,
        false,
    )
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn execute_resolution_program_with_trigger_matching_typed(
    game: &mut GameState,
    ctx: &mut ExecutionContext,
    controller: PlayerId,
    source_id: ObjectId,
    program: &crate::resolution::ResolutionProgram,
    chosen_modes: Option<&[usize]>,
    valid_target_assignments: &[crate::game_state::TargetAssignment],
    match_triggers_per_instruction: bool,
) -> Result<Vec<crate::triggers::TriggerEvent>, crate::effects::ExecutionError> {
    execute_resolution_program_with_trigger_matching_outputs_typed(
        game,
        ctx,
        controller,
        source_id,
        program,
        chosen_modes,
        valid_target_assignments,
        match_triggers_per_instruction,
    )
    .map(|execution| execution.events)
}

#[allow(clippy::too_many_arguments)]
fn execute_resolution_program_with_trigger_matching_outputs_typed(
    game: &mut GameState,
    ctx: &mut ExecutionContext,
    _controller: PlayerId,
    _source_id: ObjectId,
    program: &crate::resolution::ResolutionProgram,
    chosen_modes: Option<&[usize]>,
    valid_target_assignments: &[crate::game_state::TargetAssignment],
    match_triggers_per_instruction: bool,
) -> Result<ResolutionProgramOutputs, crate::effects::ExecutionError> {
    crate::effects::tokens::execute_resource_transaction_with_pending_value(
        game,
        ctx,
        ResolutionProgramOutputs::default,
        |game, ctx| {
            crate::effects::with_per_event_trigger_matching(
                game,
                match_triggers_per_instruction,
                |game| {
                    let previous_designations = std::mem::take(&mut ctx.cause.resolving_ability_designations);
                    let outer_searches = std::mem::replace(
                        &mut ctx.library_search_groups,
                        crate::effects::cards::search_group::LibrarySearchGroups::for_program(program),
                    );
                    let result = execute_resolution_program_inner(
                        game, ctx, program, chosen_modes, valid_target_assignments,
                        match_triggers_per_instruction,
                    );
                    ctx.library_search_groups = outer_searches;
                    ctx.cause.resolving_ability_designations = previous_designations;
                    let mut execution = result?;
                    // Reported events a boundary already matched are not matched
                    // again by whoever consumes this resolution's events.
                    crate::effects::retain_unmatched_outcome_events(game, &mut execution.events);
                    Ok(execution)
                },
            )
        },
    )
}

fn execute_resolution_program_inner(
    game: &mut GameState,
    ctx: &mut ExecutionContext,
    program: &crate::resolution::ResolutionProgram,
    chosen_modes: Option<&[usize]>,
    valid_target_assignments: &[crate::game_state::TargetAssignment],
    match_triggers_per_instruction: bool,
) -> Result<ResolutionProgramOutputs, crate::effects::ExecutionError> {
    if !program.has_complete_definition() {
        return Err(crate::effects::ExecutionError::ContinuousDiscovery(
            crate::static_ability_processor::StaticEffectDiscoveryError::TextChangeDomain(
                crate::continuous::text_changes::TextChangeDomainError::SpellProgram,
            ),
        ));
    }
    crate::linked_exile::validate_program_owner(
        program.linked_exile_pair,
        ctx.linked_exile_owner.as_ref(),
    )?;
    if let Some(pair) = program.source_number_pair {
        if !ctx
            .source_number_owner
            .as_ref()
            .is_some_and(|owner| owner.host == ctx.source && owner.pair == pair)
        {
            return Err(crate::effects::ExecutionError::IncompleteEvidence(
                "numeric program admission omitted its exact source acquisition".into(),
            ));
        }
    }
    // CR 805.9: a singular "active player" in an ability is selected by that
    // ability's controller when its effect is applied. Bind the selection once
    // for this resolution so player filters, object filters, values, and nested
    // effects all observe the same active teammate.
    let shared_turn = game.shared_team_turns_enabled();
    let references = |player| shared_turn && program.all_effects().iter().any(|effect| effect.references_player(&player));
    let attacking_anchor = ctx.combat.attacking_player;
    if !bind_singular_active_player_choice(game, ctx, references(crate::PlayerFilter::Active))
        || !bind_singular_combat_player_choice(
            game,
            ctx,
            references(crate::PlayerFilter::Attacking),
            attacking_anchor,
            true,
        )
    {
        return Ok(ResolutionProgramOutputs::default());
    }

    let target_plan = super::target_plan::for_effects(program.flattened_default_effects());
    let initial_subgame_depth = game.subgame_depth();
    let mut all_events = Vec::new();
    let mut outputs: Vec<crate::effects::CompletedEffectOutputs> = Vec::new();
    let mut unmatched_outcome_events = Vec::new();
    let mut consumed_modal_selection = false;
    let mut assignment_cursor = 0usize;
    let mut declared_targets = Vec::new();
    // In a straight-line program a new printed line need not start a new
    // sequence of choices. A replacement instead owns its selected branch.
    let linear = program.segments.len() > 1
        && program.segments.iter().all(|segment| segment.self_replacements.is_empty());
    let mut segment_offset = 0;
    for segment in &program.segments {
        ctx.cause.resolving_ability_designations = segment.ability_designations.clone();
        let (mut selected_effects, selected_self_replacement) = if segment.self_replacements.is_empty()
        {
            (segment.default_effects.clone(), false)
        } else {
            let representative_effect = segment
                .default_effects
                .iter()
                .find(|effect| effect.target_selection_profile().is_some())
                .or_else(|| {
                    segment
                        .self_replacements
                        .iter()
                        .flat_map(|branch| branch.replacement_effects.iter())
                        .find(|effect| effect.target_selection_profile().is_some())
                });
            let representative_assignments = representative_effect
                .map(|effect| {
                    let mut temp_cursor = assignment_cursor;
                    let mut temp_consumed_modal_selection = consumed_modal_selection;
                    let mut temp_declared_targets = declared_targets.clone();
                    active_target_assignments_for_effect(
                        effect,
                        chosen_modes,
                        &mut temp_consumed_modal_selection,
                        &mut temp_declared_targets,
                        valid_target_assignments,
                        &mut temp_cursor,
                    )
                })
                .unwrap_or_default();
            let mut applicable = Vec::new();
            for branch in &segment.self_replacements {
                if evaluate_self_replacement_branch(
                    game,
                    ctx,
                    branch,
                    &segment.default_effects,
                    representative_effect,
                    representative_assignments.clone(),
                    chosen_modes,
                    valid_target_assignments,
                    assignment_cursor,
                )? {
                    applicable.push(branch);
                }
            }

            match applicable.len() {
                0 => (segment.default_effects.clone(), false),
                1 => (applicable[0].replacement_effects.clone(), true),
                _ => {
                    return Err(crate::effects::ExecutionError::InternalError(
                        "multiple self-replacement branches applied during resolution".to_string(),
                    ));
                }
            }
        };

        if selected_self_replacement {
            apply_self_replacement_declared_target_tags(
                game,
                ctx,
                &segment.default_effects,
                chosen_modes,
                valid_target_assignments,
                assignment_cursor,
            );
            apply_self_replacement_referenced_target_tags(game, ctx, &selected_effects);
            outputs.extend(apply_self_replacement_tag_prelude_with_outputs(
                game,
                ctx,
                &segment.default_effects,
            )?);
        }

        let mut on_decline_only = false;
        if selected_self_replacement
            && let Some((remainder, partial)) = optional_return_remainder(&segment.default_effects, &selected_effects)
        {
            // Return effects consume only original IDs still in the starting
            // zone. A chosen card has already become a new object (CR 400.7).
            on_decline_only = !partial;
            selected_effects.push(remainder.clone());
        }

        let selected_effects = if program.segments.len() == 1 {
            crate::effects::composition::owner_library_moves::group_source_and_target_shuffles(
                &selected_effects, game, ctx,
            ).unwrap_or(selected_effects)
        } else {
            selected_effects
        };
        let mut active_scope: Option<(
            Vec<crate::effects::ResolvedTarget>,
            Vec<crate::game_state::TargetAssignment>,
        )> = None;
        let (instructions, offset) = if linear {
            (program.flattened_default_effects(), segment_offset)
        } else {
            (selected_effects.as_slice(), 0)
        };
        segment_offset += selected_effects.len();
        let mut previous_entry_outcome: Option<crate::effect::EffectOutcome> = None;
        let mut skip_object_iteration = false;
        for (effect_index, effect) in selected_effects.iter().enumerate() {
            if std::mem::take(&mut skip_object_iteration) { continue; }
            if effect_index > 0 && effect_index + 1 < selected_effects.len()
                && let Some(iterations) = mixed_target_iterations(
                    game, ctx, &selected_effects[effect_index - 1..=effect_index + 1],
                )?
            {
                for iteration in iterations {
                    if match_triggers_per_instruction {
                        unmatched_outcome_events.extend(iteration.outcome.events.iter().cloned());
                    } else {
                        all_events.extend(iteration.outcome.events.iter().cloned());
                    }
                    outputs.push(iteration);
                }
                if ctx.decision_maker.awaiting_choice() || ctx.resolution_stopped() {
                    all_events.append(&mut unmatched_outcome_events);
                    return Ok(ResolutionProgramOutputs { events: all_events, outputs });
                }
                skip_object_iteration = true;
                continue;
            }
            if on_decline_only && effect_index == 1
                && !previous_entry_outcome.as_ref().is_some_and(|outcome| {
                    outcome.status == crate::effect::OutcomeStatus::Declined
                })
            {
                continue;
            }
            let is_modal_effect = effect.modal_effect_spec().is_some();
            if let Some(bound) = target_plan.and_then(|plan| plan.scope(effect, valid_target_assignments)) {
                if !bound.is_empty() {
                    active_scope = Some(rebase_target_scope(&ctx.targets, &bound));
                }
            } else {
                let assignment_start = assignment_cursor;
                let effect_target_assignments = active_target_assignments_for_effect(
                    effect,
                    chosen_modes,
                    &mut consumed_modal_selection,
                    &mut declared_targets,
                    valid_target_assignments,
                    &mut assignment_cursor,
                );
                if is_modal_effect {
                    active_scope = None;
                } else if !effect_target_assignments.is_empty()
                    || effect_references_prior_target_player(effect)
                    || effect_references_prior_object_targets(effect)
                    || effect_references_prior_declared_targets(effect)
                {
                    let scope_assignments = if effect_references_prior_declared_targets(effect) {
                        let mut assignments = valid_target_assignments
                            [..assignment_start.min(valid_target_assignments.len())]
                            .to_vec();
                        assignments.extend(effect_target_assignments.clone());
                        assignments
                    } else if effect_references_prior_target_player(effect) {
                        let previous_assignment_end =
                            if assignment_start == 0 && effect_target_assignments.is_empty() {
                                valid_target_assignments.len()
                            } else {
                                assignment_start
                            };
                        let mut assignments = previous_player_target_assignments(
                            &ctx.targets,
                            valid_target_assignments,
                            previous_assignment_end,
                        );
                        assignments.extend(effect_target_assignments.clone());
                        assignments
                    } else if effect_references_prior_object_targets(effect) {
                        let mut assignments = previous_object_target_assignments(
                            &ctx.targets,
                            valid_target_assignments,
                            assignment_start,
                        );
                        assignments.extend(effect_target_assignments.clone());
                        assignments
                    } else {
                        effect_target_assignments.clone()
                    };
                    let (effect_targets, effect_target_assignments) =
                        rebase_target_scope(&ctx.targets, &scope_assignments);
                    active_scope = Some((effect_targets, effect_target_assignments));
                }
            }
            let previous_search_reveal = std::mem::replace(
                &mut ctx.public_search_reveal_tag,
                crate::effects::composition::choose_objects_runtime::revealed_search_tag(
                    effect,
                    selected_effects.get(effect_index + 1),
                ),
            );
            let entry_receipts = if effect_index > 0
                && crate::effects::permanents::entry_attachment_for_move(
                    &selected_effects[effect_index - 1], Some(effect),
                ).is_some()
            {
                Some(previous_entry_outcome.as_ref().map(|outcome| outcome.entry_attachments())
                    .unwrap_or_else(|| Some(Vec::new()))
                    .ok_or_else(|| crate::effects::ExecutionError::InternalError(
                        "entry instruction lost its attachment receipt".into(),
                    ))?)
            } else { None };
            let previous_entry_receipts = std::mem::replace(
                &mut ctx.entry_attachment_receipts, entry_receipts,
            );
            let previous_entry_attachment = std::mem::replace(
                &mut ctx.pending_entry_attachment,
                crate::effects::permanents::entry_attachment_for_move(
                    effect,
                    selected_effects.get(effect_index + 1),
                ),
            );
            let choice = crate::runtime_display::effect_sentences::choices::active_choice(
                game, ctx, instructions, offset + effect_index, None,
            );
            let outcome = game.with_resolving_choice(choice, |game| {
                // CR 118.12: "exile N cards from your graveyard. If you
                // can't, ..." is an atomic resolution cost. An ordinary
                // exile instruction without the dependent branch can still
                // move as many cards as possible.
                if let Some(tracked) = effect.downcast_ref::<crate::effects::WithIdEffect>()
                    && let Some(gate) = instructions.get(offset + effect_index + 1)
                        .and_then(|next| next.downcast_ref::<crate::effects::IfEffect>())
                    && gate.condition == tracked.id
                    && matches!(gate.predicate, ironsmith_core::EffectPredicate::DidNotHappen)
                    && let Some(exile) = tracked.effect.downcast_ref::<crate::effects::ExileEffect>()
                    && let crate::target::ChooseSpec::Object(filter) = exile.spec.base()
                    && filter.zone == Some(crate::zone::Zone::Graveyard)
                    && filter.owner == Some(crate::target::PlayerFilter::You)
                    && !exile.spec.is_target()
                    && exile.spec.count().min > 1
                    && exile.spec.count().max == Some(exile.spec.count().min)
                    && crate::effects::CostExecutableEffect::can_execute_as_cost(
                        exile, game, ctx.source, ctx.controller,
                    ).is_err()
                {
                    let failed = crate::effect::EffectOutcome::impossible();
                    ctx.store_outcome(tracked.id, failed.clone());
                    return Ok(crate::effects::CompletedEffectOutputs::aggregate_only(failed));
                }
                if !is_modal_effect
                    && let Some((effect_targets, effect_target_assignments)) = &active_scope
                {
                    ctx.with_temp_targets(effect_targets.clone(), |ctx| {
                        ctx.with_temp_target_assignments(effect_target_assignments.clone(), |ctx| {
                            crate::effects::execute_effect_with_outputs(game, effect, ctx)
                        })
                    })
                } else {
                    crate::effects::execute_effect_with_outputs(game, effect, ctx)
                }
            });
            ctx.public_search_reveal_tag = previous_search_reveal;
            ctx.pending_entry_attachment = previous_entry_attachment;
            ctx.entry_attachment_receipts = previous_entry_receipts;
            previous_entry_outcome = outcome.as_ref().ok().map(|completed| completed.outcome.clone());
            match outcome {
                // Per-event matching: the events an instruction reports are
                // matched with the ones it queued, at its end (CR 603.2);
                // the ones its nested steps reported were matched already.
                Ok(outcome) if match_triggers_per_instruction => {
                    unmatched_outcome_events.extend(outcome.outcome.events.iter().cloned());
                    outputs.push(outcome);
                }
                Ok(outcome) => {
                    all_events.extend(outcome.outcome.events.iter().cloned());
                    outputs.push(outcome);
                }
                Err(crate::effects::ExecutionError::InvalidTarget) => {}
                Err(err) => return Err(err),
            }
            // CR 724.1b/724.2b exile the resolving object. No later
            // instructions in its resolution program are performed.
            if game.turn_store.end_turn_procedure_pending
                || game.turn_store.end_combat_phase_procedure_pending
            {
                return Ok(ResolutionProgramOutputs {
                    events: Vec::new(),
                    outputs,
                });
            }
            if game.subgame_depth() > initial_subgame_depth {
                all_events.append(&mut unmatched_outcome_events);
                return Ok(ResolutionProgramOutputs {
                    events: all_events,
                    outputs,
                });
            }
            if ctx.resolution_stopped() || ctx.decision_maker.awaiting_choice() {
                all_events.append(&mut unmatched_outcome_events);
                return Ok(ResolutionProgramOutputs {
                    events: all_events,
                    outputs,
                });
            }
            if selected_effects.get(effect_index + 1).is_some() {
                crate::triggers::check::defer_state_triggers_at_instruction_boundary(game);
            }
            let next = selected_effects.get(effect_index + 1);
            if match_triggers_per_instruction
                && crate::effects::match_triggers_at_instruction_boundary(
                    game,
                    ctx,
                    next,
                    unmatched_outcome_events.iter(),
                )?
            {
                unmatched_outcome_events.clear();
            }
        }
    }
    all_events.append(&mut unmatched_outcome_events);
    Ok(ResolutionProgramOutputs {
        events: all_events,
        outputs,
    })
}

#[cfg(test)]
#[path = "resolution_program_failure_tests.rs"]
mod resolution_program_failure_tests;

// ============================================================================
// Stack Resolution
// ============================================================================

/// Resolve the top entry on the stack.
///
/// This function:
/// 1. Pops the top entry from the stack
/// 2. Validates targets
/// 3. Executes effects
/// 4. Moves spell to graveyard (if spell, not ability)
///
/// Note: May effects will be auto-declined. Use `resolve_stack_entry_with` to
/// provide a decision maker for interactive May choices.
/// CR 608.3: a resolving permanent spell becomes a permanent. Delayed
/// triggers its own resolution scheduled ("the controller of the permanent it
/// becomes sacrifices it at the beginning of the next cleanup step") refer to
/// that permanent, not to the stack object that no longer exists.
/// The objects a stack entry targets, in announcement order, deduplicated.
fn stack_entry_targeted_objects(entry: &crate::game_state::StackEntry) -> Vec<crate::ids::ObjectId> {
    let mut objects = Vec::new();
    for target in &entry.targets {
        if let crate::game_state::Target::Object(object) = target
            && !objects.contains(object)
        {
            objects.push(*object);
        }
    }
    objects
}

/// The kind of ability a stack entry represents, for the events its
/// resolution causes. The modular keyword's trigger (CR 702.43a) is the one
/// whose program opens by tagging its dying object under the modular tag.
pub(crate) fn stack_entry_ability_kind(
    entry: &crate::game_state::StackEntry,
) -> Option<crate::events::cause::CauseAbilityKind> {
    use crate::events::cause::CauseAbilityKind;
    if !entry.is_ability {
        return None;
    }
    if entry.trigger_identity.is_some() || entry.triggering_event.is_some() {
        if entry.ability_effects.as_ref().is_some_and(|program| matches!(program.champion, Some(ironsmith_core::resolution_model::ChampionRole::Exile(_)))) {
            return Some(CauseAbilityKind::ChampionTrigger);
        }
        let modular = entry.ability_effects.as_ref().is_some_and(|program| {
            program.segments.first().is_some_and(|segment| {
                segment.default_effects.first().is_some_and(|effect| {
                    effect
                        .downcast_ref::<crate::effects::TagTriggeringObjectEffect>()
                        .is_some_and(|tag| tag.tag.as_str() == MODULAR_TRIGGERING_OBJECT_TAG)
                })
            })
        });
        return Some(if modular {
            CauseAbilityKind::ModularTrigger
        } else {
            CauseAbilityKind::Triggered
        });
    }
    entry.ability_index.map(|_| CauseAbilityKind::Activated)
}

/// The tag the modular keyword's trigger binds its dying object under.
pub(crate) const MODULAR_TRIGGERING_OBJECT_TAG: &str = "modular_triggering_object";

fn inherit_resolving_spell_delayed_triggers(
    game: &mut GameState,
    spell: crate::ids::ObjectId,
    permanent: crate::ids::ObjectId,
) {
    let permanent_snapshot = game
        .object(permanent)
        .map(|object| crate::snapshot::ObjectSnapshot::from_object(object, game));
    for delayed in &mut game.effect_store.delayed_triggers {
        if delayed.ability_source == Some(spell) {
            delayed.ability_source = Some(permanent);
            if delayed
                .ability_source_snapshot
                .as_ref()
                .is_some_and(|snapshot| snapshot.object_id == spell)
            {
                delayed.ability_source_snapshot = permanent_snapshot.clone();
            }
        }
        for target in &mut delayed.target_objects {
            if *target == spell {
                *target = permanent;
            }
        }
    }
}

pub fn resolve_stack_entry(game: &mut GameState) -> Result<(), GameLoopError> {
    let mut auto_dm = crate::decision::AutoPassDecisionMaker;
    resolve_stack_entry_full(game, &mut auto_dm, None).map(ExecutionProgress::expect_complete)
}

/// Resolve the top entry on the stack with both a decision maker and trigger queue.
///
/// Use this for ETB replacement effects that need player decisions (like Mox Diamond).
pub(super) fn resolve_stack_entry_with_dm_and_triggers(
    game: &mut GameState,
    decision_maker: &mut impl DecisionMaker,
    trigger_queue: &mut TriggerQueue,
) -> Result<ExecutionProgress<()>, GameLoopError> {
    resolve_stack_entry_full(game, decision_maker, Some(trigger_queue))
}

/// Resolve one stack entry. Pending leaves the original entry on the stack
/// and restores the game, including earlier instructions in that entry.
pub fn resolve_stack_entry_with(
    game: &mut GameState,
    decision_maker: &mut dyn DecisionMaker,
) -> Result<ExecutionProgress<()>, GameLoopError> {
    resolve_stack_entry_full(game, decision_maker, None)
}

/// One retained StackEntry binding view for ordinary and immediate resolution.
/// The caller owns target legality, intervening-if timing, lifecycle mutations
/// and publication. Binding discovery reads the original resolution world.
pub(crate) fn stack_entry_execution_context<'a>(
    game: &GameState,
    entry: &StackEntry,
    decision_maker: &'a mut dyn DecisionMaker,
) -> Result<ExecutionContext<'a>, GameLoopError> {
    // Create execution context
    // Resolution effects use EventCause::from_effect to distinguish from cost effects
    let execution_source = if entry.is_ability {
        entry
            .source_snapshot
            .as_ref()
            .map(|snapshot| snapshot.object_id)
            .unwrap_or(entry.object_id)
    } else {
        entry.object_id
    };
    let mut ctx = ExecutionContext::new(execution_source, entry.controller, decision_maker)
        .with_optional_costs_paid(entry.optional_costs_paid.clone())
        .with_casting_method(entry.casting_method.clone())
        .with_mana_usage_restrictions(entry.mana_usage_restrictions.clone())
        .with_mana_source_chosen_creature_type(entry.mana_source_chosen_creature_type)
        .with_activation_mana_payment(entry.mana_spent_on_activation.clone())
        // An ability's effects come from its source, including a copied
        // ability, whose stack object is only a stand-in for the copy.
        .with_cause(EventCause::from_effect(execution_source, entry.controller))
        .with_provenance(entry.provenance);
    ctx.duration_window_start = game.duration_window_for_stack_entry(entry);
    ctx.resolution_window_start = Some(game.duration_window_now());
    ctx.mana.activation_mana_budget = entry.activation_mana_budget.clone();
    // CR 115.1: events this resolution causes remember what it targets
    // ("a spell or ability that targets that creature would cause ...").
    ctx.cause.targeted_objects = stack_entry_targeted_objects(entry);
    // CR 113.3b-c: events this resolution causes remember whether a triggered
    // or activated ability caused them ("triggered abilities you control
    // can't cause ...", "if a modular triggered ability would put ...").
    ctx.cause.resolving_ability = stack_entry_ability_kind(entry);
    ctx.linked_exile_owner = entry.linked_exile_owner.clone();
    ctx.source_number_owner = entry.source_number_owner.clone();
    ctx.iteration = entry.iteration;
    ctx.tagged_players = entry.tagged_players.clone();
    // CR 400.7j: only objects this resolution moves are new objects its
    // instructions may still find.
    ctx.resolution_object_id_floor = Some(crate::ids::ObjectId::from_raw(
        game.next_object_id_counter(),
    ));
    // Read the linked spell's current X while it remains on the
    // stack. When it has left, the trigger retains the last known X.
    let live_cast_x = entry.triggering_event.as_ref()
        .filter(|event| event.uses_cast_spell_x)
        .and_then(|event| event.downcast::<crate::events::SpellCastEvent>())
        .and_then(|cast| game.stack.iter()
            .find(|spell| !spell.is_ability && spell.object_id == cast.spell))
        .and_then(|spell| spell.x_value);
    if let Some(x) = live_cast_x.or(entry.x_value) {
        ctx = ctx.with_x(x);
    }
    ctx.effect_outcomes = entry.effect_outcomes.clone();
    ctx.activation_values = entry.ability_effects.as_ref().map(|program| program.activation_values.clone()).unwrap_or_default();
    ctx.ninjutsu_attack_target = entry.ninjutsu_attack_target.clone();
    ctx.combat.defending_player = entry.defending_player;
    ctx.combat.defending_player_reference = entry.defending_player_reference;
    if let Some(triggering_event) = entry.triggering_event.clone() {
        if let Some(attacked) =
            triggering_event.downcast::<crate::events::combat::CreatureAttackedEvent>()
        {
            if let Some(attacker) = game.object(attacked.attacker) {
                ctx = ctx.with_attacking_player(game.controller_of(attacker));
            }
        } else if let Some(attacked) =
            triggering_event.downcast::<crate::events::combat::CreatureAttackedAndUnblockedEvent>()
            && let Some(attacker) = game.object(attacked.attacker)
        {
            ctx = ctx.with_attacking_player(game.controller_of(attacker));
        } else if triggering_event.downcast::<crate::events::DamageEvent>()
            .is_some_and(|damage| damage.is_combat)
        {
            // A blocker may be the damaging source. The active team is
            // attacking in either case, including after the attacker dies.
            ctx = ctx.with_attacking_player(game.turn.active_player);
        }
    }
    if entry.chosen_player.is_some() {
        ctx = ctx.with_chosen_player(entry.chosen_player);
    }
    if let Some(triggering_event) = entry.triggering_event.clone() {
        ctx = ctx.with_triggering_event(triggering_event);
    }
    if let Some(event_value_amount) = entry.event_value_amount {
        ctx = ctx.with_event_value_amount(event_value_amount);
    }
    if let Some(trigger_identity) = entry.trigger_identity {
        ctx = ctx.with_trigger_identity(trigger_identity);
        ctx.do_this_limit = entry.intervening_if.as_ref().and_then(|condition| {
            crate::effects::DoThisLimit::from_condition(
                condition,
                execution_source,
                trigger_identity,
            )
        });
    }
    if let Some(ability_index) = entry.ability_index {
        ctx = ctx.with_ability_index(ability_index);
    }
    ctx.activation_origin = entry.activation_origin.clone();
    ctx.activation_definition = entry.activation_definition;
    ctx.cause.activation_definition = entry.activation_definition;
    ctx.cause.activation_label = entry.ability_effects.as_ref().and_then(|program|program.activation_label.clone());
    if let Some(source_snapshot) = entry.source_snapshot.clone() {
        ctx = ctx.with_source_snapshot(source_snapshot);
    }
    let mut tagged_objects = entry.tagged_objects.clone();
    // Linked choices belong to the original source, including its last known
    // state after a leaves-the-battlefield trigger has been put on the stack.
    let linked_choice = entry
        .source_snapshot
        .as_ref()
        .and_then(|snapshot| snapshot.chosen_object.as_deref())
        .or_else(|| game.chosen_object(execution_source));
    let choice_tag = crate::tag::TagKey::from(crate::tag::CHOSEN_OBJECTS_TAG);
    let mut seeded_linked_choice = false;
    if let Some(chosen) = linked_choice
        && let std::collections::hash_map::Entry::Vacant(entry) = tagged_objects.entry(choice_tag.clone())
    {
        entry.insert(vec![chosen.clone()]);
        seeded_linked_choice = true;
    }
    let linked = match &entry.linked_exile_owner {
        Some(owner) => game
            .linked_exile_pair_members(owner)
            .map_err(GameLoopError::ExecutionFailed)?,
        None => game.get_exiled_with_source_links(execution_source),
    };
    let source_exiled = linked
        .iter()
        .filter_map(|id| game.object(*id))
        .map(|object| ObjectSnapshot::try_from_object_with_calculated_characteristics(object, game))
        .collect::<Result<Vec<_>, _>>()
        .map_err(GameLoopError::ExecutionFailed)?;
    // A delayed trigger that captured "that card" when it was scheduled
    // (Portcullis: "Return that card ... when this artifact leaves the
    // battlefield") keeps its own exiled card, as long as that card is still
    // linked to the source, instead of widening to every linked card.
    let source_exiled_tag = crate::tag::TagKey::from(crate::tag::SOURCE_EXILED_TAG);
    let keeps_captured_subset =
        entry
            .tagged_objects
            .get(&source_exiled_tag)
            .is_some_and(|captured| {
                !captured.is_empty()
                    && captured.len() < source_exiled.len()
                    && captured.iter().all(|snapshot| {
                        source_exiled
                            .iter()
                            .any(|linked| linked.object_id == snapshot.object_id)
                    })
            });
    if (entry.linked_exile_owner.is_some() || !source_exiled.is_empty()) && !keeps_captured_subset {
        tagged_objects.insert(source_exiled_tag, source_exiled);
    }
    if !tagged_objects.is_empty() {
        ctx = ctx.with_tagged_objects(tagged_objects);
    }
    if seeded_linked_choice {
        ctx.exact_object_reference_tags.insert(choice_tag);
    }
    // Captures are owned by this exact granted ability, independently of
    // any other grant on the same permanent. Refresh only the sampled IDs;
    // absence/new incarnation never widens into source-wide linked cards.
    if let Some(program) = &entry.ability_effects
        && !program.captured_object_references.is_empty()
    {
        let named_copy_tags = crate::resolution::named_copy_cast_tags(program);
        let attachment_hosts = crate::effects::helpers::attachment_host_reference_tags(program);
        for (tag, ids) in &program.captured_object_references {
            let mut snapshots = ids.iter().filter_map(|id|game.object(*id).filter(|object|game.find_object_by_stable_id(object.stable_id)==Some(*id)))
                .map(|object| ObjectSnapshot::try_from_object_with_calculated_characteristics(object, game))
                .collect::<Result<Vec<_>, _>>().map_err(GameLoopError::ExecutionFailed)?;
            // CR 607.2 / 608.2h: "a copy of the card with the noted name"
            // reads only the name the granting ability noted. A noted card
            // that has since changed zones is identified by its last known
            // information; the copy is made from its printed definition.
            if snapshots.is_empty() && named_copy_tags.contains(tag) {
                snapshots = ids.iter().filter_map(|id| game.source_last_known_snapshot(*id).cloned()).collect();
            }
            if attachment_hosts.contains(tag) {
                snapshots.extend(ids.iter().filter_map(|id| {
                    game.source_departure_snapshot(*id)
                        .filter(|snapshot| snapshot.zone == crate::zone::Zone::Battlefield)
                        .cloned()
                }));
            }
            ctx.set_tagged_objects(tag.clone(), snapshots);
            ctx.exact_object_reference_tags.insert(tag.clone());
        }
    }
    // Pass pre-chosen modes from casting (per MTG rule 601.2b)
    if let Some(ref modes) = entry.chosen_modes {
        ctx = ctx.with_chosen_modes(Some(modes.clone()));
    }
    apply_keyword_payment_tags_for_resolution(game, entry, &mut ctx);

    Ok(ctx)
}

/// Capture active and announced target views at the caller's post-legality
/// boundary, before any resolving instruction can move a chosen object.
pub(super) fn bind_stack_entry_resolution_targets<'a>(
    game: &GameState,
    entry: &StackEntry,
    mut ctx: ExecutionContext<'a>,
    valid_targets: Vec<ResolvedTarget>,
    valid_target_assignments: &[crate::game_state::TargetAssignment],
    slot_legality: &[bool],
) -> Result<ExecutionContext<'a>, GameLoopError> {
    ctx.all_targets_legal = valid_targets.len() == entry.targets.len();
    if slot_legality.len() != entry.targets.len() {
        return Err(GameLoopError::ExecutionFailed(
            crate::effects::ExecutionError::IncompleteEvidence(
                "target validation lost announced slot boundaries".into(),
            ),
        ));
    }
    let announced_target_slots = entry.targets.iter().zip(slot_legality).map(|(target, legal)| {
        let target = match target {
            crate::game_state::Target::Object(id) => ResolvedTarget::Object(*id),
            crate::game_state::Target::Player(id) => ResolvedTarget::Player(*id),
        };
        (target, *legal)
    }).collect();
    ctx = ctx
        .with_targets(valid_targets)
        .with_target_assignments(valid_target_assignments.to_vec())
        .with_announced_target_slots(announced_target_slots)
        .with_announced_target_assignments(
            super::targeting::current_stack_entry_target_assignments(game, entry)?,
        )
        .with_target_distributions(entry.target_distributions.clone());

    // Snapshot target objects for "last known information" before effects execute
    // This allows effects to access power/controller of targets even after they're exiled
    ctx.try_snapshot_targets(game)
        .map_err(GameLoopError::ExecutionFailed)?;

    Ok(ctx)
}

/// Resolve the top entry on the stack with optional decision maker and trigger queue.
///
/// If a trigger_queue is provided, saga lore counters are processed immediately.
/// Otherwise, saga processing must be handled by the caller.
pub(super) fn resolve_stack_entry_full(
    game: &mut GameState,
    decision_maker: &mut dyn DecisionMaker,
    trigger_queue: Option<&mut TriggerQueue>,
) -> Result<ExecutionProgress<()>, GameLoopError> {
    let mut capture = DecisionCapture::new(decision_maker);
    if let Some(prompt) = capture.suspension() {
        return Ok(ExecutionProgress::Pending(prompt));
    }
    resolve_stack_entry_full_with_outputs(game, &mut capture, trigger_queue)?;
    Ok(match capture.suspension() {
        Some(prompt) => ExecutionProgress::Pending(prompt),
        None => ExecutionProgress::Complete(()),
    })
}

/// Retain actual instruction, entry and annotation packets through the native
/// root transaction. Unit callers project only after completion and queueing.
pub(super) fn resolve_stack_entry_full_with_outputs(
    game: &mut GameState,
    decision_maker: &mut dyn DecisionMaker,
    mut trigger_queue: Option<&mut TriggerQueue>,
) -> Result<crate::effects::CompletedEffectOutputs, GameLoopError> {
    if !decision_maker.awaiting_choice() {
        game.clear_pending_decision_controllers();
    }
    let (resource_root, resource_meter) = game.begin_token_resource_scope();
    let queue_checkpoint = trigger_queue.as_deref().cloned();
    let result = crate::effects::composition::execute_result_decision_transaction(
        game,
        decision_maker,
        |game, decision_maker| {
            // CR 722: control records bounded by this entry's resolution
            // ("while that spell is resolving", "until this finishes
            // resolving") start and end around it.
            let resolving_source = game
                .stack
                .last()
                .and_then(|entry| game.object(entry.object_id))
                .map(|object| object.stable_id);
            if let Some(source) = resolving_source {
                game.begin_resolution_player_control(source);
            }
            let mut result =
                resolve_stack_entry_full_inner(game, decision_maker, trigger_queue.as_deref_mut());
            if let Some(error) = game.token_resource_failure() {
                result = Err(GameLoopError::ExecutionFailed(error));
            }
            if result.is_ok() {
                if decision_maker.awaiting_choice() {
                    // The suspended prompt keeps this routing after the
                    // resolution's provisional state rolls back.
                    if game.has_active_resolution_player_control() {
                        game.capture_pending_decision_controllers();
                    }
                } else {
                    game.finish_resolution_player_control(resolving_source);
                    // CR 614.1 "the next time one or more ... enter": every
                    // batch-scoped one-shot an entry event applied during
                    // this resolution is spent once it finishes. Token
                    // creation enters its batch one token at a time and
                    // never reaches the battlefield-batch commit consume.
                    game.effect_store
                        .replacement_effects
                        .consume_pending_batch_one_shot_effects();
                    // CR 603.8: a state trigger made true by the entry's last
                    // instruction triggers now, not only at the next
                    // state-based-action check.
                    crate::triggers::check::defer_state_triggers_at_instruction_boundary(game);
                }
            }
            result
        },
    );
    if result.is_err() || decision_maker.awaiting_choice() {
        if let (Some(queue), Some(checkpoint)) = (trigger_queue, queue_checkpoint) {
            *queue = checkpoint;
        }
    }
    game.end_token_resource_scope(resource_root, &resource_meter);
    result
}

fn resolve_stack_entry_full_inner(
    game: &mut GameState,
    decision_maker: &mut dyn DecisionMaker,
    mut trigger_queue: Option<&mut TriggerQueue>,
) -> Result<crate::effects::CompletedEffectOutputs, GameLoopError> {
    game.refresh_continuous_state().map_err(|error| {
        GameLoopError::ExecutionFailed(crate::effects::ExecutionError::ContinuousDiscovery(error))
    })?;
    let mut entry = game
        .pop_from_stack()
        .ok_or_else(|| GameLoopError::InvalidState("Stack is empty".to_string()))?;
    game.record_resolving_spell_lki(&entry);
    // A historically paired producer with missing acquisition evidence must
    // fail before exiling anything. Otherwise a later complete reader would
    // mistake that lost producer record for a known empty pair.
    crate::linked_exile::validate_program_owner(
        entry
            .ability_effects
            .as_ref()
            .and_then(|program| program.linked_exile_pair),
        entry.linked_exile_owner.as_ref(),
    )
    .map_err(GameLoopError::ExecutionFailed)?;
    // Spells use their current controller (CR 109.5, 112.2); abilities keep
    // the controller captured when they were put on the stack (CR 113.8).
    if !entry.is_ability {
        entry.controller = game.current_controller(entry.object_id).ok_or_else(|| {
            GameLoopError::InvalidState("Resolving spell has no object controller".to_string())
        })?;
    }

    // Get the object for this stack entry
    let mut obj = game.object(entry.object_id).cloned();

    let mut ctx = stack_entry_execution_context(game, &entry, decision_maker)?;
    let execution_source = ctx.source;

    // Convert targets and validate them
    // Per MTG Rule 608.2b, if ALL targets are now illegal, the spell/ability fizzles
    let target_validation_view = crate::derived_view::DerivedGameView::from_refreshed_state(game);
    let (valid_targets, valid_target_assignments, all_targets_invalid, slot_legality) =
        targeting::validate_stack_entry_targets_with_slot_legality_with_view(
            game, &entry, &target_validation_view, Some(&ctx),
        )?;

    let mutating_creature_spell = !entry.is_ability
        && obj.as_ref().is_some_and(|obj| {
            obj.zone == Zone::Stack
                && stack_entry_cast_alternative_matches(game, &entry, obj, |method| method.is_mutate())
        });
    let mutate_target = mutating_creature_spell.then(|| {
        valid_targets.iter().find_map(|target| match target {
            crate::effects::ResolvedTarget::Object(id) => Some(*id),
            crate::effects::ResolvedTarget::Player(_) => None,
        })
    });

    let bestow_resolves_as_creature_after_illegal_target = !entry.is_ability
        && all_targets_invalid
        && obj
            .as_ref()
            .is_some_and(|obj| obj.zone == Zone::Stack && obj.is_bestow_overlay_active());
    if bestow_resolves_as_creature_after_illegal_target
        && let Some(stack_obj) = game.object_mut(entry.object_id)
    {
        stack_obj.end_bestow_cast_overlay();
        obj = Some(stack_obj.clone());
    }

    // CR 702.140b: an illegally targeted mutating creature spell does not
    // fizzle. It stops being a mutating creature spell and continues resolving
    // as an ordinary creature spell.
    let mutate_resolves_as_creature_after_illegal_target =
        mutating_creature_spell && all_targets_invalid;

    let mut root_outputs = crate::effects::CompletedEffectOutputs::aggregate_only(
        crate::effect::EffectOutcome::resolved(),
    );
    let mut completion_receipts = Vec::new();

    // If the spell/ability had targets and ALL are now invalid, it fizzles.
    // Bestow and Mutate are keyword-specific exceptions: each stops using its
    // alternative permanent behavior and continues resolving as a creature.
    // "This ability still resolves if its target becomes illegal." (Gilded
    // Drake) suspends CR 608.2b for that ability.
    let resolves_despite_illegal_targets = entry.ability_effects.as_ref().is_some_and(|program| {
        program.segments.iter().any(|segment| {
            segment.default_effects.iter().any(|effect| {
                effect
                    .downcast_ref::<crate::effects::composition::ResolvesDespiteIllegalTargetsEffect>()
                    .is_some()
            })
        })
    });
    if !entry.targets.is_empty()
        && all_targets_invalid
        && !bestow_resolves_as_creature_after_illegal_target
        && !mutate_resolves_as_creature_after_illegal_target
        && !resolves_despite_illegal_targets
    {
        // Spell fizzles - move to graveyard without executing effects
        if let Some(obj) = &obj
            && obj.zone == Zone::Stack
            && !entry.is_ability
        {
            // Move spell to owner's graveyard (via replacement effects)
            let receipt = apply_resolving_spell_zone_change(
                game,
                entry.object_id,
                Zone::Stack,
                Zone::Graveyard,
                crate::events::cause::EventCause::from_game_rule(),
                &mut ctx,
            )?;
            if ctx.decision_maker.awaiting_choice() {
                return Ok(root_outputs);
            }
            completion_receipts.push((entry.object_id, receipt));
        }
        crate::effects::stack::discard_departed_ability_copy_object(game, &entry);
        return finish_resolving_spell_receipts(
            game,
            &mut ctx,
            trigger_queue.as_deref_mut(),
            completion_receipts,
            root_outputs,
            None,
        );
    }

    // Preserve the actual resolving incarnation before its instructions can
    // move or change it. Countered/fizzled spells and resolving abilities do
    // not publish this successful-completion fact.
    let spell_resolution_event = if !entry.is_ability {
        obj.as_ref().map(|object| {
            ObjectSnapshot::try_from_object_with_calculated_characteristics(object, game)
                .map(|snapshot| crate::events::spells::SpellResolvedEvent::new(
                    entry.object_id, entry.controller, snapshot))
        }).transpose()?
    } else { None };

    // Mark provenance only after the illegal-target exit above. Abilities
    // and countering effects must not look like the affected spell resolving.
    if !entry.is_ability {
        ctx.cause = EventCause::from_spell_resolution(entry.object_id, entry.controller);
        ctx.cause.targeted_objects = stack_entry_targeted_objects(&entry);
    }

    if let Some(trigger_identity) = entry.trigger_identity {
        game.record_triggered_ability_resolved(execution_source, trigger_identity);
    }
    if let Some(ability_index) = entry.ability_index {
        game.record_activated_ability_resolved(execution_source, ability_index);
    }

    if !bind_singular_active_player_choice(
        game,
        &mut ctx,
        entry
            .intervening_if
            .as_ref()
            .is_some_and(|condition| ironsmith_core::tag::TagKeyWalk::contains_player_reference(condition, &crate::PlayerFilter::Active)),
    ) {
        crate::effects::stack::discard_departed_ability_copy_object(game, &entry);
        return Ok(root_outputs);
    }

    // Check intervening-if condition at resolution time
    // If the condition is false, the ability does nothing (but doesn't fizzle)
    if entry.triggering_event.is_none()
        && entry
            .intervening_if
            .as_ref()
            .is_some_and(crate::condition_eval::condition_requires_retained_attack_event)
    {
        return Err(GameLoopError::ExecutionFailed(
            crate::effects::ExecutionError::IncompleteEvidence(
                "combat intervening-if has no retained triggering attack event".into(),
            ),
        ));
    }
    if let Some(ref condition) = entry.intervening_if
        && let Some(ref triggering_event) = entry.triggering_event
        && !crate::triggers::check::verify_intervening_if_at_resolution_with_context_checked(
            game,
            condition,
            entry.controller,
            triggering_event,
            execution_source,
            entry.trigger_identity,
            Some(&entry.optional_costs_paid),
            &ctx,
        )
        .map_err(GameLoopError::ExecutionFailed)?
    {
        // Condition no longer true - ability resolves but does nothing
        crate::effects::stack::discard_departed_ability_copy_object(game, &entry);
        return Ok(root_outputs);
    }
    // Legacy event-independent conditions retain their existing no-event path.
    // Required combat evidence is checked above, before any body can execute.

    ctx = bind_stack_entry_resolution_targets(
        game,
        &entry,
        ctx,
        valid_targets,
        &valid_target_assignments,
        &slot_legality,
    )?;

    // Get effects to execute
    // For abilities with stored effects (like triggered abilities), use those directly
    // even if the source object no longer exists (e.g., undying triggers from dead creatures)
    let program = if let Some(ref ability_effects) = entry.ability_effects {
        ability_effects.clone()
    } else if let Some(obj) = &obj {
        get_effects_for_stack_entry(game, &entry, obj)?
    } else {
        crate::resolution::ResolutionProgram::default()
    };
    link_enter_and_leave_trigger_players(game, &entry, execution_source, &mut ctx);
    let chapter_resolution = entry
        .is_ability
        .then(|| resolved_chapter_ability_event(game, &entry))
        .flatten();

    let initial_subgame_depth = game.subgame_depth();
    // Physical child completions can already be published by their native
    // owner rather than repeated in the program's aggregate event vector.
    // Observe only this resolution's exact completed receipts; never recover
    // a changed target by looking up a later incarnation through its stable ID.
    let (completed_program, resolution_observations) = crate::effects::with_action_observations(game, |game| {
        execute_resolution_program_with_trigger_matching_outputs_typed(
            game,
            &mut ctx,
            entry.controller,
            entry.object_id,
            &program,
            entry.chosen_modes.as_deref(),
            &valid_target_assignments,
            true,
        )
    }).map_err(GameLoopError::ExecutionFailed)?;
    let all_events = completed_program.events;
    let resolution_target_movements = resolution_observations.iter().chain(all_events.iter()).filter_map(|event|
        event.downcast::<crate::events::zones::ZoneChangeEvent>().cloned()
    ).collect::<Vec<_>>();
    root_outputs.retain_published_children(completed_program.outputs);
    if game.subgame_depth() > initial_subgame_depth {
        return Ok(root_outputs);
    }
    if game.turn_store.end_turn_procedure_pending
        || game.turn_store.end_combat_phase_procedure_pending
    {
        // The ending procedure already handled the resolving stack object.
        // Preserve its newly emitted events for the procedure's deferred
        // trigger check and suppress ordinary post-resolution processing.
        game.turn.priority_player = None;
        return Ok(root_outputs);
    }
    if ctx.decision_maker.awaiting_choice() {
        return Ok(root_outputs);
    }
    // Process events from effect outcomes for triggers
    if let Some(ref mut tq) = trigger_queue {
        crate::game_loop::try_queue_triggers_from_reported_events(game, tq, all_events, false)?;
    }

    // Process pending primitive trigger events emitted by effects and zone changes.
    if let Some(ref mut tq) = trigger_queue {
        drain_pending_trigger_events_with_dm(game, tq, &mut *ctx.decision_maker)?;
    }

    // CR 702.122d: "whenever this Vehicle becomes crewed" triggers when a crew
    // ability of it resolves, not when its crew cost is paid.
    if let Some(ref mut tq) = trigger_queue {
        let completion = crate::effects::permanents::complete_crew_ability_resolution_with_outputs(
            game, &mut ctx, &entry,
        )?;
        crate::game_loop::try_queue_triggers_from_reported_events(
            game,
            tq,
            completion.outcome.events.clone(),
            false,
        )?;
        root_outputs.retain_published_children([completion]);
    }

    if let Some(chapter_resolution) = chapter_resolution {
        // Resolution instructions are read from the Saga's current static
        // abilities. Removing the static ability after a chapter was stacked
        // removes this operation; the chapter's captured effect program does
        // not acquire a permanent unconditional counter-removal instruction.
        let counter_names: Vec<String> = game.current_abilities(chapter_resolution.saga_id)
            .unwrap_or_default().iter().filter_map(|ability| {
                let AbilityKind::Static(ability) = &ability.kind else { return None; };
                if !ability.is_active(game, chapter_resolution.saga_id) { return None; }
                match ability.keyword_marker_mechanic() {
                    Some(ironsmith_core::KeywordMarkerMechanic::FinalChapterResolutionRemovesCounters { counter_name }) => Some(counter_name),
                    _ => None,
                }
            }).collect();
        let counters: Vec<_> = game.object(chapter_resolution.saga_id).into_iter()
            .flat_map(|object| object.counters.iter())
            .filter(|(kind, _)| counter_names.iter().any(|name| kind.description().eq_ignore_ascii_case(name)))
            .map(|(kind, amount)| (*kind, *amount)).collect();
        for (kind, amount) in counters {
            let effect = Effect::new(crate::effects::RemoveCountersEffect::new(kind, amount,
                crate::target::ChooseSpec::SpecificObject(chapter_resolution.saga_id)));
            let completion = crate::effects::execute_effect_with_outputs(game, &effect, &mut ctx)
                .map_err(GameLoopError::ExecutionFailed)?;
            if let Some(ref mut tq) = trigger_queue {
                crate::game_loop::try_queue_triggers_from_reported_events(game, tq, completion.outcome.events.clone(), false)?;
            }
            root_outputs.retain_published_children([completion]);
        }
        let event_provenance = game
            .provenance_graph_mut()
            .alloc_root_event(crate::events::EventKind::ChapterAbilityResolved);
        let event = TriggerEvent::new_with_provenance(
            crate::events::other::ChapterAbilityResolvedEvent::new(
                chapter_resolution.saga_id,
                chapter_resolution.controller,
                true,
            ),
            event_provenance,
        )
        .with_source_snapshot(chapter_resolution.source_snapshot);
        if let Some(ref mut tq) = trigger_queue {
            if let Some(receipt) =
                crate::game_loop::queue_triggers_from_event_with_outputs(game, tq, event, false)
            {
                root_outputs.retain_published_children([receipt]);
            }
        } else {
            // Standalone resolution drains pending triggers after completion.
            game.queue_trigger_event(event_provenance, event);
        }
    }

    if !entry.is_ability
        && let Some(obj) = &obj
    {
        install_epic_resolution_effects(game, &entry, obj)?;
        let first_with_name = game
            .turn_store
            .resolved_spell_names
            .insert((entry.controller, obj.name.to_string()))
            .is_none();
        if spell_has_keyword_marker(obj, ironsmith_core::KeywordMarkerMechanic::Paradigm)
            || spell_has_keyword_marker(obj, ironsmith_core::KeywordMarkerMechanic::RecurringCopyOnFirstNameResolution) {
            if first_with_name {
                let delayed = crate::effects::delayed::DelayedTriggerConfig::new(
                    Trigger::beginning_of_precombat_main_phase(
                        crate::target::PlayerFilter::Specific(entry.controller),
                    ),
                    crate::resolution::ResolutionProgram::from_effects(vec![Effect::new(
                        crate::effects::CastStoredCardCopyEffect::new(obj),
                    )]),
                    false,
                    Vec::new(),
                    entry.controller,
                )
                .with_ability_source(Some(entry.object_id));
                crate::effects::delayed::queue_delayed_trigger(game, delayed);
            }
            // Paradigm exiles every resolving spell, even when its name has
            // already resolved and therefore creates no new delayed trigger.
            let receipt = apply_resolving_spell_zone_change(
                game,
                entry.object_id,
                Zone::Stack,
                Zone::Exile,
                EventCause::from_effect(entry.object_id, entry.controller),
                &mut ctx,
            )?;
            if ctx.decision_maker.awaiting_choice() {
                return Ok(root_outputs);
            }
            completion_receipts.push((entry.object_id, receipt));
            return finish_resolving_spell_receipts(
                game,
                &mut ctx,
                trigger_queue.as_deref_mut(),
                completion_receipts,
                root_outputs,
                spell_resolution_event,
            );
        }
    }

    // Resolving an ability removes only that stack entry. The source object can
    // itself be a spell on the stack, such as Lightning Storm, and must remain
    // there until the spell entry resolves.
    if entry.is_ability {
        preserve_resolved_spell_ability_tags(game, execution_source, &ctx);
        crate::effects::stack::discard_departed_ability_copy_object(game, &entry);
        return Ok(root_outputs);
    }

    // A selected permission may turn the completed nonpermanent spell into
    // a creature only after its ordinary resolution instructions have run.
    // Reuse the entry-characteristic restoration owner for later zone exits.
    let resolved_creature = game.object(entry.object_id).filter(|object| object.zone == Zone::Stack)
        .and_then(|object| object.cast_alternative_method_owned().or_else(|| {
            if let CastingMethod::Alternative(index) = entry.casting_method {
                object.alternative_casts.get(index).cloned()
            } else { None }
        })).and_then(|method| method.battlefield_instructions().resolves_as_creature);
    if let Some(subtypes) = resolved_creature
        && let Some(object) = game.object_mut(entry.object_id) {
        object.capture_enters_as_copy_restore_state();
        object.card_types = vec![crate::types::CardType::Creature].into();
        object.subtypes = subtypes.into();
    }

    // Effects can already have moved the resolving spell (for example cipher).
    let completion_object = game.object(entry.object_id).cloned();
    if let Some(obj) = &completion_object {
        // A selected method may resolve the front-face nonpermanent program
        // before entering its linked back face. Casting still used the front.
        let selected_transformed_entry = stack_entry_cast_alternative_matches(
            game, &entry, obj, |method| method.battlefield_instructions().enters_transformed,
        );
        let selected_target_attachment = stack_entry_cast_alternative_matches(
            game, &entry, obj, |method| method.battlefield_instructions().attach_to_resolving_spell_target,
        );
        let attachment_candidates = if selected_target_attachment {
            // Only this resolution's completed movement receipts can advance
            // a target to its returned incarnation; never rediscover by name.
            let targets=entry.targets.iter().zip(&slot_legality).filter(|(_,legal)|**legal).map(|(target,_)|match target {
                Target::Object(id)=>{
                    let mut current=*id;
                    for movement in &resolution_target_movements {
                        let prior=movement.snapshots().iter().find(|snapshot|
                            snapshot.object_id==current && snapshot.zone==movement.from);
                        if let Some(prior)=prior
                        {
                            let arrival=movement.destination_snapshots.iter().find(|snapshot|snapshot.stable_id==prior.stable_id)
                                .map(|snapshot|snapshot.object_id)
                                .or_else(||movement.result_objects.iter().copied().find(|id|
                                    game.object(*id).is_some_and(|object|object.stable_id==prior.stable_id)));
                            if let Some(arrival)=arrival{current=arrival;}
                        }
                    }
                    crate::object::AttachmentTarget::Object(current)
                },
                Target::Player(id)=>crate::object::AttachmentTarget::Player(*id),
            }).collect::<Vec<_>>();
            crate::effects::zones::transformed_aura_entry_targets(game,entry.object_id,entry.controller,&targets)
        } else {Vec::new()};
        let selected_creature_entry = stack_entry_cast_alternative_matches(
            game, &entry, obj, |method| method.battlefield_instructions().resolution_entry_creature_subtypes.is_some(),
        );
        let copy_entry_forbidden = obj.spell_copy_entry_forbidden || (obj.kind == crate::object::ObjectKind::SpellCopy && stack_entry_cast_alternative_matches(
            game, &entry, obj, |method| method.battlefield_instructions().spell_copies_cannot_enter,
        ));
        if obj.zone == Zone::Stack
            && !copy_entry_forbidden
            && (!selected_target_attachment || !attachment_candidates.is_empty())
            && (obj.is_permanent() || selected_transformed_entry || selected_creature_entry)
            && !game.resolving_daybound_spell_cannot_enter(entry.object_id)
        {
            if let Some(target_id) = mutate_target.flatten() {
                let options = vec![
                    crate::decisions::SelectableOption::new(0, "Put the mutating spell on top")
                        .with_object(entry.object_id),
                    crate::decisions::SelectableOption::new(1, "Put the mutating spell on bottom")
                        .with_object(target_id),
                ];
                let choice_context = crate::decisions::SelectOptionsContext::new(
                    entry.controller,
                    Some(entry.object_id),
                    "Choose the order of the merged permanent",
                    options,
                    1,
                    1,
                );
                let spell_on_top = ctx
                    .decision_maker
                    .decide_options(game, &choice_context)
                    .into_iter()
                    .next()
                    .unwrap_or(0)
                    == 0;
                if ctx.decision_maker.awaiting_choice() {
                    return Ok(root_outputs);
                }

                if game
                    .merge_mutating_creature_spell(entry.object_id, target_id, spell_on_top)
                    .is_some()
                {
                    let event_provenance = game
                        .provenance_graph_mut()
                        .alloc_root_event(crate::events::EventKind::Mutated);
                    let completed = crate::effects::observe_lifecycle_completions_with_outputs(
                        game,
                        vec![TriggerEvent::new_with_provenance(
                            crate::events::other::MutatedEvent::new(target_id, entry.controller),
                            event_provenance,
                        )],
                    )?;
                    let event = completed.outcome.events[0].clone();
                    if let Some(ref mut tq) = trigger_queue {
                        queue_triggers_from_event(game, tq, event, false);
                    } else {
                        // Public resolution without an external queue must
                        // preserve the same mutation notification for the
                        // ordinary pending-trigger owner.
                        game.queue_trigger_event(event_provenance, event);
                    }
                    root_outputs.retain_published_children([completed]);
                    return finish_resolving_spell_receipts(game,&mut ctx,
                        trigger_queue.as_deref_mut(),completion_receipts,root_outputs,spell_resolution_event);
                }
            }

            let chosen_player = entry
                .chosen_player
                .or_else(|| game.chosen_player(entry.object_id));
            let cast_with_sneak =
                stack_entry_cast_alternative_matches(game, &entry, obj, |method| method.returns_attacker_enters_attacking());
            let mut sneak_attack_target = if cast_with_sneak {
                pop_sneak_attack_target(game, entry.object_id)
            } else {
                None
            };
            // Copy optional_costs_paid to the permanent before moving to battlefield
            // (so ETB triggers can access kick count, etc.)
            if let Some(perm) = game.object_mut(entry.object_id) {
                perm.optional_costs_paid = entry.optional_costs_paid.clone();
                perm.cast_tagged_objects = entry.tagged_objects.clone();
                // Preserve Convoke/Improvise contributors for later triggered ability resolution.
                for contribution in &entry.keyword_payment_contributions {
                    if !perm.keyword_payment_contributions_to_cast.contains(contribution) {
                        perm.keyword_payment_contributions_to_cast.push(*contribution);
                    }
                }
            }

            // Imported spell objects and effect-granted casting methods also
            // need the keyword's conditional battlefield abilities.
            let battlefield_method = obj.cast_alternative_method_owned().or_else(|| {
                if let CastingMethod::Alternative(index) = entry.casting_method {
                    obj.alternative_casts.get(index).cloned()
                } else {
                    None
                }
            });
            let enters_attacking = battlefield_method.as_ref().is_some_and(|method|
                method.battlefield_instructions().enters_attacking);
            let current_turn = game.turn.turn_number;
            if let Some(method) = battlefield_method.as_ref()
                && let Some(spell) = game.object_mut(entry.object_id)
            {
                crate::alternative_cast::ensure_alternative_battlefield_abilities(
                    spell,
                    method,
                    current_turn,
                );
            }

            // It's a permanent spell, move to battlefield with ETB processing
            // This handles replacement effects like "enters tapped" or "enters with counters"
            let selected_aura_target = if selected_target_attachment {
                let index=if attachment_candidates.len()>1 {
                    let options=attachment_candidates.iter().enumerate().map(|(index,target)|{
                        let label=match target {
                            crate::object::AttachmentTarget::Object(id)=>game.object(*id).map(|object|object.name.to_string()).unwrap_or_else(||"Permanent".into()),
                            crate::object::AttachmentTarget::Player(id)=>game.player(*id).map(|player|player.name.clone()).unwrap_or_else(||"Player".into()),
                        };
                        crate::decisions::SelectableOption::new(index,label)
                    }).collect();
                    let choice=crate::decisions::SelectOptionsContext::new(entry.controller,Some(entry.object_id),"Choose a target for the entering Aura",options,1,1);
                    let selected=ctx.decision_maker.decide_options(game,&choice).into_iter().next().unwrap_or(0);
                    if ctx.decision_maker.awaiting_choice(){return Ok(root_outputs)}
                    if selected>=attachment_candidates.len(){return Err(GameLoopError::ResolutionFailed("Invalid Aura attachment selection".into()))}
                    selected
                }else{0};
                Some(attachment_candidates[index])
            }else{None};
            let aura_target = selected_aura_target.or_else(||obj
                .subtypes
                .contains(&Subtype::Aura)
                .then(|| {
                    entry.targets.first().map(|target| match target {
                        Target::Object(id) => crate::object::AttachmentTarget::Object(*id),
                        Target::Player(id) => crate::object::AttachmentTarget::Player(*id),
                    })
                })
                .flatten());
            if let Some(player) = chosen_player {
                game.set_chosen_player(entry.object_id, player);
            }
            let mut options = crate::effects::zones::BattlefieldEntryOptions::resolving_spell(
                cast_with_sneak || battlefield_method.as_ref().is_some_and(|method| method.battlefield_instructions().enters_tapped),
            );
            options = options.transformed(selected_transformed_entry);
            if let Some(method) = &battlefield_method {
                let instructions = method.battlefield_instructions();
                if let Some(subtypes) = &instructions.resolution_entry_creature_subtypes {
                    let mut definition = obj.to_card_definition();
                    let retain_creature_types = instructions.keep_kindred_creature_types_on_entry && obj.card_types.contains(&CardType::Kindred);
                    definition.card.card_types = vec![CardType::Creature];
                    definition.card.subtypes.retain(|subtype| retain_creature_types && subtype.is_creature_type());
                    for subtype in subtypes {
                        if !definition.card.subtypes.contains(subtype) { definition.card.subtypes.push(*subtype); }
                    }
                    definition.card.custom_subtypes = definition.card.subtypes.iter().copied().filter(|subtype| subtype.is_custom_vocabulary()).collect();
                    // Preserve this physical card's original characteristics
                    // using the existing zone-lifetime presentation overlay.
                    if let Some(spell) = game.object_mut(entry.object_id) { spell.capture_enters_as_copy_restore_state(); }
                    options.entry_definition = Some(definition);
                }
            }

            if let Some(method) = &battlefield_method {
                options = options.with_initial_counters(method.entry_counters().to_vec());
            }
            if selected_target_attachment || obj.subtypes.contains(&Subtype::Aura) {
                options = options.with_aura_entry_attachment(aura_target);
            }
            let receipt = crate::effects::zones::move_to_battlefield_with_options(
                game,
                &mut ctx,
                entry.object_id,
                options,
            )?;
            if ctx.decision_maker.awaiting_choice() {
                return Ok(root_outputs);
            }
            let receipt = receipt.ok_or_else(|| {
                GameLoopError::ResolutionFailed("spell entry returned no terminal receipt".into())
            })?;
            let new_id = match &receipt.outcome {
                crate::effects::zones::BattlefieldEntryOutcome::Moved(id) => Some(*id),
                crate::effects::zones::BattlefieldEntryOutcome::Redirected(_)
                | crate::effects::zones::BattlefieldEntryOutcome::Prevented => None,
            };
            let prevented = matches!(
                receipt.outcome,
                crate::effects::zones::BattlefieldEntryOutcome::Prevented
            );
            let (movement, published) = receipt.into_zone_receipt_with_outputs();
            root_outputs.retain_published_references(published);
            completion_receipts.push(movement);
            // CR 608.3e: a permanent spell that can't enter the battlefield is
            // put into its owner's graveyard instead of lingering on the stack.
            if prevented
                && game
                    .object(entry.object_id)
                    .is_some_and(|object| object.zone == Zone::Stack)
            {
                let receipt = apply_resolving_spell_zone_change(
                    game,
                    entry.object_id,
                    Zone::Stack,
                    Zone::Graveyard,
                    crate::events::cause::EventCause::from_game_rule(),
                    &mut ctx,
                )?;
                if ctx.decision_maker.awaiting_choice() {
                    return Ok(root_outputs);
                }
                completion_receipts.pop();
                completion_receipts.push((entry.object_id, receipt));
            }
            if let Some(new_id) = new_id {
                if enters_attacking {
                    let target = crate::effects::combat::choose_enters_attacking_target(game, &mut ctx, new_id);
                    if ctx.decision_maker.awaiting_choice() { return Ok(root_outputs); }
                    if let Some(target) = target { game.add_entering_attacker(new_id, target); }
                }
                inherit_resolving_spell_delayed_triggers(game, entry.object_id, new_id);
                // Cards the spell exiled while it was cast (an escape or other
                // exile cost) stay "exiled with" the permanent it becomes
                // (Skyway Robber: "cards exiled with this creature").
                game.transfer_exiled_with_source_links(entry.object_id, new_id);
                // CR 607.2q: the cost-linked pair ("exiled with it" readers of
                // Redemptor Dreadnought) follows the spell to the permanent;
                // a no-op when the entry move already transferred it.
                game.transfer_cast_linked_exile_pairs(entry.object_id, new_id);
                if let Some(target) = sneak_attack_target.take() {
                    crate::effects::combat::enter_attacking_recorded_target(game, new_id, target);
                }

                let cast_with_dash = match &entry.casting_method {
                    CastingMethod::Alternative(idx) => matches!(
                        obj.alternative_casts.get(*idx),
                        Some(crate::alternative_cast::AlternativeCastingMethod::Dash { .. })
                    ),
                    CastingMethod::PlayFrom {
                        use_alternative: Some(idx),
                        zone,
                        ..
                    }
                    | CastingMethod::SplitOtherHalfPlayFrom {
                        use_alternative: Some(idx),
                        zone,
                        ..
                    } => matches!(
                        crate::decision::resolve_play_from_alternative_method(
                            game,
                            entry.controller,
                            obj,
                            *zone,
                            *idx,
                        ),
                        Some(crate::alternative_cast::AlternativeCastingMethod::Dash { .. })
                    ),
                    _ => false,
                };
                let cast_with_blitz = match &entry.casting_method {
                    CastingMethod::Alternative(idx) => matches!(
                        obj.alternative_casts.get(*idx),
                        Some(crate::alternative_cast::AlternativeCastingMethod::Blitz { .. })
                    ),
                    CastingMethod::PlayFrom {
                        use_alternative: Some(idx),
                        zone,
                        ..
                    }
                    | CastingMethod::SplitOtherHalfPlayFrom {
                        use_alternative: Some(idx),
                        zone,
                        ..
                    } => matches!(
                        crate::decision::resolve_play_from_alternative_method(
                            game,
                            entry.controller,
                            obj,
                            *zone,
                            *idx,
                        ),
                        Some(crate::alternative_cast::AlternativeCastingMethod::Blitz { .. })
                    ),
                    _ => false,
                } || entry.optional_costs_paid.was_paid_label("Blitz")
                    || obj.optional_costs_paid.was_paid_label("Blitz");
                let warp_method = match &entry.casting_method {
                    CastingMethod::Alternative(idx) => obj.alternative_casts.get(*idx).cloned(),
                    CastingMethod::PlayFrom { use_alternative: Some(idx), zone, .. }
                    | CastingMethod::SplitOtherHalfPlayFrom { use_alternative: Some(idx), zone, .. } =>
                        crate::decision::resolve_play_from_alternative_method(game, entry.controller, obj, *zone, *idx),
                    _ => None,
                }.filter(|method| matches!(method, crate::alternative_cast::AlternativeCastingMethod::Warp { .. }));
                let cast_with_warp = warp_method.is_some();
                let marks_warped = warp_method.as_ref().is_some_and(|method|
                    matches!(method, crate::alternative_cast::AlternativeCastingMethod::Warp { descriptive: false, .. }));
                let cast_with_suspend = match &entry.casting_method {
                    CastingMethod::PlayFrom {
                        use_alternative: Some(idx),
                        zone,
                        ..
                    }
                    | CastingMethod::SplitOtherHalfPlayFrom {
                        use_alternative: Some(idx),
                        zone,
                        ..
                    } if *zone == Zone::Exile => crate::decision::resolve_play_from_alternative_method(
                            game,
                            entry.controller,
                            obj,
                            *zone,
                            *idx,
                        ).is_some_and(|method| method.suspend_spec().is_some() && method.timed_exile_grants_haste()),
                    _ => false,
                };
                let instructions = battlefield_method.as_ref().map(|method| method.battlefield_instructions()).unwrap_or_default();
                for redirect in &instructions.departure_replacements {
                    if redirect.from_zone != Zone::Battlefield { continue; }
                    let replacement = crate::replacement::ZoneReplacementSpec::from_redirect(
                        crate::target::ObjectFilter::specific(new_id), redirect,
                    ).build(new_id, entry.controller);
                    let effect = Effect::new(crate::effects::ApplyReplacementEffect::resolution(replacement));
                    let annotation = execute_resolved_permanent_annotation(game, &mut ctx, new_id, entry.controller, &effect)?;
                    root_outputs.retain_published_children([annotation]);
                }
                if cast_with_dash || instructions.return_at_next_end_step {
                    let return_to_hand = crate::effects::ScheduleDelayedTriggerEffect::new(
                        Trigger::beginning_of_end_step(crate::target::PlayerFilter::Any),
                        vec![crate::effect::Effect::new(
                            crate::effects::ReturnToHandEffect::with_spec(
                                crate::target::ChooseSpec::SpecificObject(new_id),
                            ),
                        )],
                        true,
                        vec![new_id],
                        crate::target::PlayerFilter::Specific(entry.controller),
                    )
                    .with_display_text("At the beginning of the next end step, return this permanent to its owner's hand.");
                    let annotation = execute_resolved_permanent_annotation(
                        game,
                        &mut ctx,
                        new_id,
                        entry.controller,
                        &crate::effect::Effect::new(return_to_hand),
                    )?;
                    root_outputs.retain_published_children([annotation]);
                    if ctx.decision_maker.awaiting_choice() {
                        return Ok(root_outputs);
                    }
                }
                if cast_with_blitz || instructions.sacrifice_at_next_end_step {
                    let sacrifice_at_end_step = crate::effects::ScheduleDelayedTriggerEffect::new(
                        Trigger::beginning_of_end_step(crate::target::PlayerFilter::Any),
                        vec![crate::effect::Effect::new(
                            crate::effects::SacrificeTargetEffect::new(
                                crate::target::ChooseSpec::SpecificObject(new_id),
                            ),
                        )],
                        true,
                        vec![new_id],
                        crate::target::PlayerFilter::Specific(entry.controller),
                    )
                    .with_display_text("At the beginning of the next end step, sacrifice this permanent.");
                    let annotation = execute_resolved_permanent_annotation(
                        game,
                        &mut ctx,
                        new_id,
                        entry.controller,
                        &crate::effect::Effect::new(sacrifice_at_end_step),
                    )?;
                    root_outputs.retain_published_children([annotation]);
                    if ctx.decision_maker.awaiting_choice() {
                        return Ok(root_outputs);
                    }
                }
                if instructions.sacrifice_at_next_cleanup_step {
                    let sacrifice_at_cleanup = crate::effects::ScheduleDelayedTriggerEffect::new(
                        Trigger::beginning_of_cleanup_step(crate::target::PlayerFilter::Any),
                        vec![crate::effect::Effect::new(
                            crate::effects::SacrificeTargetEffect::new(
                                crate::target::ChooseSpec::SpecificObject(new_id),
                            ),
                        )],
                        true,
                        vec![new_id],
                        crate::target::PlayerFilter::Specific(entry.controller),
                    )
                    .with_display_text("At the beginning of the next cleanup step, sacrifice this permanent.");
                    let annotation = execute_resolved_permanent_annotation(
                        game,
                        &mut ctx,
                        new_id,
                        entry.controller,
                        &crate::effect::Effect::new(sacrifice_at_cleanup),
                    )?;
                    root_outputs.retain_published_children([annotation]);
                    if ctx.decision_maker.awaiting_choice() {
                        return Ok(root_outputs);
                    }
                }
                if cast_with_suspend && obj.has_card_type(crate::types::CardType::Creature) {
                    let suspend_haste = crate::effects::ApplyContinuousEffect::new(
                        crate::continuous::EffectTarget::Specific(new_id),
                        crate::continuous::Modification::AddAbility(
                            crate::static_abilities::StaticAbility::haste(),
                        ),
                        crate::effect::Until::YouStopControllingThis,
                    );
                    let annotation = execute_resolved_permanent_annotation(
                        game,
                        &mut ctx,
                        new_id,
                        entry.controller,
                        &crate::effect::Effect::new(suspend_haste),
                    )?;
                    root_outputs.retain_published_children([annotation]);
                    if ctx.decision_maker.awaiting_choice() {
                        return Ok(root_outputs);
                    }
                }
                if cast_with_warp {
                    let exile_then_grant = crate::effects::ScheduleDelayedTriggerEffect::new(
                        Trigger::beginning_of_end_step(crate::target::PlayerFilter::Any),
                        vec![crate::effect::Effect::new(
                            {
                                let mut effect = crate::effects::ExileThenGrantPlayEffect::new(
                                    crate::target::ChooseSpec::SpecificObject(new_id),
                                    crate::target::PlayerFilter::Specific(obj.owner),
                                    crate::grant::GrantDuration::Forever,
                                ).starting_next_turn();
                                effect.marks_warped = marks_warped;
                                effect
                            },
                        )],
                        true,
                        vec![new_id],
                        crate::target::PlayerFilter::Specific(entry.controller),
                    )
                    .with_display_text("At the beginning of the next end step, exile this permanent. You may cast it from exile on a later turn.");
                    let annotation = execute_resolved_permanent_annotation(
                        game,
                        &mut ctx,
                        new_id,
                        entry.controller,
                        &crate::effect::Effect::new(exile_then_grant),
                    )?;
                    root_outputs.retain_published_children([annotation]);
                    if ctx.decision_maker.awaiting_choice() {
                        return Ok(root_outputs);
                    }
                }

                if let Some(ref mut tq) = trigger_queue {
                    handle_saga_enters_battlefield(game, new_id, tq, &mut *ctx.decision_maker)
                        .map_err(|error| GameLoopError::ResolutionFailed(error.to_string()))?;
                } else {
                    let mut temp_queue = TriggerQueue::new();
                    handle_saga_enters_battlefield(
                        game,
                        new_id,
                        &mut temp_queue,
                        &mut *ctx.decision_maker,
                    )
                    .map_err(|error| GameLoopError::ResolutionFailed(error.to_string()))?;
                }

                if ctx.decision_maker.awaiting_choice() {
                    return Ok(root_outputs);
                }
            }
        } else if obj.zone == Zone::Stack {
            // CR 608.2n/704.5e: a resolved instant or sorcery copy is put
            // where the spell would go (usually its owner's graveyard) and
            // ceases to exist the next time state-based actions are checked.
            let is_spell_copy = obj.kind == crate::object::ObjectKind::SpellCopy;

            // It's an instant/sorcery
            // CR 702.88a with CR 613 layer 6: rebound granted by a static
            // ability (Cast Through Time) counts as much as printed rebound.
            // "Your hand" is relative to this spell's current controller.
            // A spell copy can rebound if it was itself cast (CR 707.12).
            let cast_from_hand = if let Some(origin) = obj.optional_costs_paid.cast_origin {
                origin.zone == Zone::Hand && origin.zone_owner == entry.controller
            } else {
                let recorded = game.stack_cast(&obj)
                    .map(|(_, zone)| zone)
                    .or_else(|| game.turn_store.turn_history.latest_cast_zone(obj.stable_id));
                let origin_owner = game.cast_origin_snapshot(obj.id).map_or(obj.owner, |origin| origin.owner);
                origin_owner == entry.controller && recorded.map_or_else(
                    || !is_spell_copy && matches!(entry.casting_method.origin_method(),
                        CastingMethod::Normal | CastingMethod::PlayFrom { zone: Zone::Hand, .. }),
                    |zone| zone == Zone::Hand,
                )
            };
            // The replacement applies at completion, after this spell's
            // effects may have added or removed an ability source. Restore
            // the resolving entry for the read so stack filters can see it.
            let resolving_spell_has_granted_rebound = if cast_from_hand {
                game.stack.push(entry.clone());
                let granted = game.current_has_static_ability_id(
                    entry.object_id,
                    crate::static_abilities::StaticAbilityId::Rebound,
                );
                game.stack.pop();
                granted
            } else {
                false
            };
            let has_rebound = obj.owner == entry.controller && cast_from_hand
                && (obj.abilities.iter().any(|ability| {
                    ability.functions_in(&Zone::Stack)
                        && matches!(
                            &ability.kind,
                            AbilityKind::Static(static_ability)
                                if static_ability.id()
                                    == crate::static_abilities::StaticAbilityId::Rebound
                        )
                }) || resolving_spell_has_granted_rebound);

            // Only methods which explicitly replace leaving the stack exile the spell.
            // CR 715.3c/d: a copy of an Adventure spell is exiled as it resolves.
            let copied_adventure = obj.kind == crate::object::ObjectKind::SpellCopy
                && obj.subtypes.contains(&crate::types::Subtype::Adventure);
            let should_exile = copied_adventure
                || obj.cast_play_permission.as_ref().is_some_and(|receipt| receipt.exile_after_resolution)
                || match entry.casting_method.origin_method() {
                CastingMethod::AlternativePrice { .. } | CastingMethod::ExactPermission { .. } => {
                    false
                }
                CastingMethod::Normal => false,
                CastingMethod::FaceDown | CastingMethod::FaceDownPlayFrom { .. } => false,
                CastingMethod::SplitOtherHalf
                | CastingMethod::SplitOtherHalfPlayFrom {
                    use_alternative: None,
                    ..
                } => obj.subtypes.contains(&crate::types::Subtype::Adventure),
                CastingMethod::SplitOtherHalfPlayFrom {
                    use_alternative: Some(index),
                    zone,
                    ..
                } => {
                    crate::decision::resolve_play_from_alternative_method(
                        game,
                        entry.controller,
                        obj,
                        *zone,
                        *index,
                    )
                    .or_else(|| obj.cast_alternative_method_owned())
                    .is_some_and(|method| method.exiles_after_resolution())
                        || obj.subtypes.contains(&crate::types::Subtype::Adventure)
                }
                CastingMethod::Fuse => false,
                CastingMethod::Alternative(idx) => obj
                    .alternative_casts
                    .get(*idx)
                    .map(|m| m.exiles_after_resolution())
                    .unwrap_or(false),
                CastingMethod::GrantedEscape { .. } => false,
                CastingMethod::GrantedFlashback => true, // Granted flashback always exiles
                CastingMethod::PlayFrom {
                    use_alternative: Some(idx),
                    zone,
                    ..
                } => {
                    // Check if the alternative cost used exiles after resolution
                    crate::decision::resolve_play_from_alternative_method(
                        game,
                        entry.controller,
                        obj,
                        *zone,
                        *idx,
                    )
                    .or_else(|| obj.cast_alternative_method_owned())
                    .map(|m| m.exiles_after_resolution())
                    .unwrap_or(false)
                }
                CastingMethod::PlayFrom {
                    use_alternative: None,
                    ..
                } => {
                    // Normal cost via Yawgmoth's Will - replacement effect handles exile
                    false
                }
            };

            // CR 720.3d: the Omen shuffle competes with other terminal
            // replacements. Stack-exit exile riders can replace the resulting
            // library move, but do not suppress the Omen's shuffle instruction.
            let resolving_as_omen = (matches!(
                entry.casting_method.origin_method(),
                CastingMethod::SplitOtherHalf | CastingMethod::SplitOtherHalfPlayFrom { .. }
            ) || obj.kind == crate::object::ObjectKind::SpellCopy)
                && obj.subtypes.contains(&crate::types::Subtype::Omen);

            // Terminal disposition effects are ordinary competing replacements
            // of the same graveyard proposal. The affected player chooses their
            // order; choosing one can make another cease to apply.
            let mut terminal_rules = Vec::new();
            if resolving_as_omen {
                terminal_rules.push(terminal_destination_replacement(
                    entry.object_id, entry.controller, Zone::Library,
                    Vec::new(),
                    vec![Effect::new(crate::effects::ShuffleLibraryEffect::new(
                        crate::target::PlayerFilter::Specific(obj.owner),
                    ))],
                    None, "Shuffle this spell into its owner's library",
                ));
            }
            if has_rebound {
                let delayed = crate::effects::ScheduleDelayedTriggerEffect::from_tag(
                    crate::triggers::Trigger::beginning_of_upkeep(
                        crate::target::PlayerFilter::Specific(entry.controller),
                    ),
                    crate::resolution::ResolutionProgram::from_effects(vec![
                        Effect::may_single(Effect::new(
                            crate::effects::CastSourceEffect::new()
                                .without_paying_mana_cost().require_exile(),
                        )),
                    ]),
                    true,
                    crate::tag::SOURCE_EXILED_THIS_RESOLUTION_TAG,
                    crate::target::PlayerFilter::Specific(entry.controller),
                );
                let mut rebound = terminal_destination_replacement(
                    entry.object_id, entry.controller, Zone::Exile,
                    vec![crate::resolution::ResolutionProgram::from_effects(vec![Effect::new(delayed)])],
                    Vec::new(), None, "Exile this spell and allow casting it at your next upkeep",
                );
                if let crate::replacement::ReplacementAction::Instead(effects) = &mut rebound.replacement
                    && let [effect] = effects.as_mut_slice()
                    && let Some(program) = effect.downcast_ref::<ResolvingDestinationProgram>()
                {
                    let mut program = program.clone();
                    program.continuation_source_is_arrival = true;
                    *effect = Effect::new(program);
                }
                terminal_rules.push(rebound);
            }
            if should_exile {
                if obj.subtypes.contains(&crate::types::Subtype::Adventure) {
                    terminal_rules.push(terminal_destination_replacement(
                        entry.object_id, entry.controller, Zone::Exile,
                        Vec::new(), Vec::new(), Some(entry.controller), "Exile this Adventure and allow casting its permanent spell",
                    ));
                } else if obj.cast_alternative_method.as_deref()
                    .and_then(crate::replacement_ability_processor::selected_stack_exile_scope).is_none()
                {
                    // The native method's persistent rider is already registered
                    // for every appropriate departure. Only an entry-local
                    // method without that owner needs this fallback.
                    // Stack-exit price riders apply to any non-exile destination,
                    // including a hand/library destination selected first.
                    let matcher = crate::events::zones::matchers::WouldChangeZoneMatcher::new(
                        crate::target::ObjectFilter::specific(entry.object_id),
                        Some(Zone::Stack), None,
                    ).excluding_destinations(vec![Zone::Exile]);
                    terminal_rules.push(crate::replacement::ReplacementEffect::with_matcher(
                        entry.object_id, entry.controller, matcher,
                        crate::replacement::ReplacementAction::ChangeDestination(Zone::Exile),
                    ));
                }
            }
            if entry.optional_costs_paid.was_bought_back() || obj.optional_costs_paid.was_bought_back() {
                terminal_rules.push(terminal_destination_replacement(
                    entry.object_id, entry.controller, Zone::Hand,
                    Vec::new(), Vec::new(), None, "Return this spell to its owner's hand",
                ));
            }
            let completion = apply_completed_spell_zone_change(
                game, entry.object_id, Zone::Stack, Zone::Graveyard,
                crate::events::cause::EventCause::from_spell_resolution(entry.object_id, entry.controller),
                terminal_rules, &mut ctx,
            )?;
            root_outputs.retain_published_children([completion]);
            if ctx.decision_maker.awaiting_choice() { return Ok(root_outputs); }

        }
        // Abilities just disappear from the stack
    }

    finish_resolving_spell_receipts(
        game,
        &mut ctx,
        trigger_queue.as_deref_mut(),
        completion_receipts,
        root_outputs,
        spell_resolution_event,
    )
}

/// Install one terminal replacement per destination, retaining every ability
/// instance's continuation. This is called only after successful spell effects;
/// countered spells and spells with no remaining legal target never reach it.
fn apply_completed_spell_zone_change(
    game: &mut GameState,
    object: ObjectId,
    from: Zone,
    to: Zone,
    cause: EventCause,
    mut terminal_rules: Vec<crate::replacement::ReplacementEffect>,
    ctx: &mut ExecutionContext,
) -> Result<crate::effects::CompletedEffectOutputs, crate::effects::ExecutionError> {
    let Some(spell) = game.object(object) else {
        return Ok(crate::effects::CompletedEffectOutputs::aggregate_only(crate::effect::EffectOutcome::count(0)));
    };
    let mut groups: Vec<(Zone, Vec<crate::resolution::ResolutionProgram>)> = Vec::new();
    let mut completed_recipe_keys=std::collections::HashSet::new();
    if from == Zone::Stack && to == Zone::Graveyard {
        // Authored spell dispositions use the same personal cast zone as rebound.
        let origin = spell.optional_costs_paid.cast_origin;
        let cast_origin = origin.map(|cast| cast.zone)
            .or_else(|| game.turn_store.turn_history.latest_cast_zone(spell.stable_id));
        let zone_owner = origin.map(|cast| cast.zone_owner).unwrap_or(spell.owner);
        for ability in game.current_abilities(object).unwrap_or_default() {
            if !ability.functions_in(&Zone::Stack) { continue; }
            let AbilityKind::Static(owner) = &ability.kind else { continue; };
            let Some(model) = owner.compiled_model() else { continue; };
            let ironsmith_core::StaticAbilityPayload::SpellResolutionDestinationProgram {
                origin_zone, destination, follow_up, multiplicity,
            } = &model.payload else { continue; };
            // Even an unrestricted declaration requires an actual cast receipt.
            if cast_origin.is_none() || origin_zone.is_some_and(|zone| Some(zone) != cast_origin || zone_owner != ctx.controller || spell.owner != ctx.controller) {
                continue;
            }
            if let ironsmith_core::static_ability_model::SpellResolutionProgramMultiplicity::OncePerDeclaredKey { key } = multiplicity {
                // Idempotence belongs to this disposition and selected destination,
                // never to another spell, provider, controller or later turn.
                if !completed_recipe_keys.insert((*destination,key.clone())) { continue; }
            }
            if let Some((_, programs)) = groups.iter_mut().find(|(zone, _)| zone == destination) {
                programs.push(follow_up.clone());
            } else {
                groups.push((*destination, vec![follow_up.clone()]));
            }
        }
    }
    terminal_rules.extend(groups.into_iter().map(|(destination, programs)| {
        terminal_destination_replacement(object, ctx.controller, destination, programs, Vec::new(), None,
            format!("Put this spell into {} and perform its resolution continuations", destination.name()))
    }));
    // Keep all competing terminal rules in scope until their original move
    // and continuations finish, including a nested replacement destination.
    ctx.with_temp_additional_replacement_effects(terminal_rules, |ctx| {
        let receipt = apply_resolving_spell_zone_change(game, object, from, to, cause, ctx)?;
        crate::effects::zones::finish_zone_change_receipts_with_outputs(
            game, ctx, crate::effect::EffectOutcome::count(0), vec![(object, receipt)],
        )
    })
}

fn terminal_destination_replacement(
    object: ObjectId,
    controller: PlayerId,
    destination: Zone,
    programs: Vec<crate::resolution::ResolutionProgram>,
    after_attempt: Vec<Effect>,
    adventure_player: Option<PlayerId>,
    choice_description: impl Into<String>,
) -> crate::replacement::ReplacementEffect {
    let matcher = crate::events::zones::matchers::WouldChangeZoneMatcher::new(
        crate::target::ObjectFilter::specific(object), Some(Zone::Stack), Some(Zone::Graveyard),
    );
    crate::replacement::ReplacementEffect::with_matcher(
        object, controller, matcher,
        crate::replacement::ReplacementAction::Instead(vec![Effect::new(
            ResolvingDestinationProgram { object, destination, programs, after_attempt, adventure_player, choice_description: choice_description.into(), continuation_source_is_arrival: false },
        )]),
    )

}

/// The event-local payload uses the existing movement executor and exact
/// original movement receipt; independent replacement additions cannot create
/// another continuation or supply a different card as its reference.
#[derive(Clone, Debug)]
struct ResolvingDestinationProgram {
    object: ObjectId,
    destination: Zone,
    programs: Vec<crate::resolution::ResolutionProgram>,
    after_attempt: Vec<Effect>,
    adventure_player: Option<PlayerId>,
    choice_description: String,
    /// Rebound's continuation ("cast it from exile") refers to the card in
    /// its new zone (CR 400.7); other dispositions keep the resolving source.
    continuation_source_is_arrival: bool,
}
crate::effect_defaults!(ResolvingDestinationProgram => Native;
    TargetingCapability, CostCapability, PreparedActionCapability, ManaProductionCapability
);

impl crate::effects::EffectStructure for ResolvingDestinationProgram {
    fn visit_child_effects(&self, visit: &mut dyn FnMut(&Effect)) {
        for program in &self.programs { for effect in program.all_effects() { visit(effect); } }
        for effect in &self.after_attempt { visit(effect); }
    }
}

impl crate::effects::EffectForecast for ResolvingDestinationProgram {
    fn replacement_choice_description(&self) -> Option<String> { Some(self.choice_description.clone()) }
}

impl crate::effects::EffectExecutor for ResolvingDestinationProgram {
    #[crate::effects::project_effect_outcome]
    fn execute_with_outputs(&self, game: &mut GameState, ctx: &mut ExecutionContext)
        -> Result<crate::effects::CompletedEffectOutputs, crate::effects::ExecutionError>
    {
        crate::effects::tokens::execute_resource_transaction_with_pending_value(
            game, ctx,
            || crate::effects::CompletedEffectOutputs::aggregate_only(crate::effect::EffectOutcome::count(0)),
            |game, ctx| {
        use crate::effects::EffectExecutor as _;
        if !game.object(self.object).is_some_and(|object| object.zone == Zone::Stack) {
            return Ok(crate::effects::CompletedEffectOutputs::aggregate_only(crate::effect::EffectOutcome::count(0)));
        }
        let origin = ObjectSnapshot::try_from_object_id(game, self.object)?;
        // This exact source is still on the stack. Start a new native movement
        // receipt scope so a previous instruction cannot supply an arrival.
        game.take_zone_change_results(self.object);
        // Resolution already owns this exact incarnation, whose StackEntry
        // was popped before the body ran. A fresh Object-filter selection would
        // incorrectly look among spell targets instead of this resolving card.
        let movement = crate::effects::MoveToZoneEffect::new(
            crate::target::ChooseSpec::SpecificObject(self.object), self.destination, false,
        );
        let mut proposal = movement.prepare_simultaneous_player_action(game, ctx)?;
        proposal.prepare_selection(game, ctx)?;
        if ctx.decision_maker.awaiting_choice() { return Ok(crate::effects::CompletedEffectOutputs::aggregate_only(crate::effect::EffectOutcome::count(0))); }
        proposal.prepare_original(game, ctx)?;
        if ctx.decision_maker.awaiting_choice() { return Ok(crate::effects::CompletedEffectOutputs::aggregate_only(crate::effect::EffectOutcome::count(0))); }
        proposal.seal_original(game, ctx)?;
        let committed = proposal.commit_original_with_outputs(game, ctx)?;
        if committed.completion.as_ref().is_some_and(|completion|
            completion.original_phase_status() == crate::effects::OriginalPhaseStatus::Combined)
        {
            return Err(crate::effects::ExecutionError::InternalError(
                "terminal exact-object movement retained an uncommitted replacement original".into(),
            ));
        }
        // Freeze and observe the exact original first; the zone completion
        // binds its replacement additions only from frozen receipts. They run
        // in the final completion below, after this disposition's own
        // continuations.
        let Some(committed) = crate::effects::composition::prepare_standalone_completion_with_outputs(game, ctx, committed)? else {
            return Ok(crate::effects::CompletedEffectOutputs::aggregate_only(crate::effect::EffectOutcome::count(0)));
        };
        // Then finish the original phase (an Instead prefix's retained tail
        // can complete the authored move) before reading its arrival; the
        // frozen additions stay retained for the final completion.
        let mut committed = crate::effects::composition::complete_retained_original_phase_with_outputs(game, ctx, committed)?;
        if ctx.decision_maker.awaiting_choice() {
            return Ok(crate::effects::CompletedEffectOutputs::aggregate_only(crate::effect::EffectOutcome::count(0)));
        }
        let completed = &mut committed.outcome;
        let mut arrivals = Vec::new();
        for fact in &completed.outcome.instruction_result().execution_facts {
            if let crate::effect::ExecutionFact::OriginalZoneMoveObjects(moves) = fact {
                for (origin, destination, arrival) in moves {
                    if origin.object_id == self.object && *destination == self.destination
                        && arrival.zone == self.destination
                        && !arrivals.iter().any(|old: &ObjectSnapshot| old.object_id == arrival.object_id)
                    { arrivals.push(arrival.clone()); }
                }
            }
        }
        // Instead prefixes can finish the same authored move in a retained
        // original tail. The zone owner records those exact successor IDs under
        // the old ObjectId (the same receipt consumed by freeze_zone_change_receipts).
        // Read before additions, never chase stable IDs or later incarnations.
        let ids = game.take_zone_change_results(self.object);
        if !ids.is_empty() { game.record_zone_change_results(self.object, ids.clone()); }
        if let Some(origin) = &origin {
            for id in ids {
                if let Some(object) = game.object(id)
                    && object.zone == self.destination && object.stable_id == origin.stable_id
                    && !arrivals.iter().any(|arrival| arrival.object_id == id)
                {
                    arrivals.push(ObjectSnapshot::try_from_object_with_calculated_characteristics(object, game)?);
                }
            }
        }
        if let Some(player) = self.adventure_player {
            for arrival in &arrivals { game.set_adventure_exiled_for(arrival.object_id, player); }
        }
        if !arrivals.is_empty() {
        for program in &self.programs {
            let children = ctx.with_object_tag(
                crate::tag::SOURCE_EXILED_THIS_RESOLUTION_TAG,
                arrivals.clone(),
                |ctx| {
                    ctx.exact_object_reference_tags.insert(crate::tag::SOURCE_EXILED_THIS_RESOLUTION_TAG.into());
                    let controller = ctx.controller;
                    // CR 400.7: the continuation of this disposition refers to
                    // the card in its new zone (rebound's "cast it from
                    // exile"), never to the departed stack object.
                    let source = match arrivals.as_slice() {
                        [arrival] if self.continuation_source_is_arrival => arrival.object_id,
                        _ => ctx.source,
                    };
                    let previous_source = std::mem::replace(&mut ctx.source, source);
                    let result = execute_resolution_program_with_trigger_matching_outputs_typed(
                        game, ctx, controller, source, program, None, &[], true,
                    );
                    ctx.source = previous_source;
                    result
                },
            )?;
            for event in children.events { game.queue_trigger_event(event.provenance(), event); }
            completed.retain_published_children(children.outputs);
            if ctx.decision_maker.awaiting_choice() { break; }
        }
        }
        for effect in &self.after_attempt {
            if ctx.decision_maker.awaiting_choice() { break; }
            let mut child = crate::effects::execute_effect_with_outputs(game, effect, ctx)?;
            crate::effects::capture_triggers_before_added_program(
                game, ctx, None, child.outcome.events.iter_mut(),
            )?;
            crate::effects::retain_unmatched_outcome_events(game, &mut child.outcome.events);
            child.synchronize_observations();
            for event in child.outcome.events.iter().cloned() { game.queue_trigger_event(event.provenance(), event); }
            completed.retain_published_children([child]);
        }
        crate::effects::composition::complete_committed_original_with_outputs(game, ctx, committed)
            },
        )
    }
}

fn apply_resolving_spell_zone_change(
    game: &mut GameState,
    object: ObjectId,
    from: Zone,
    to: Zone,
    cause: EventCause,
    ctx: &mut ExecutionContext,
) -> Result<
    crate::events::processing::PreparedEventOutcome<crate::effects::zones::AppliedZoneChange>,
    crate::effects::ExecutionError,
> {
    let additional = ctx.additional_replacement_effects_snapshot();
    crate::effects::zones::apply_zone_change_with_context_and_additional_effects(
        game,
        object,
        from,
        to,
        cause,
        ctx,
        &additional,
    )
}

fn finish_resolving_spell_receipts(
    game: &mut GameState,
    ctx: &mut ExecutionContext,
    queue: Option<&mut TriggerQueue>,
    receipts: Vec<(
        ObjectId,
        crate::events::processing::PreparedEventOutcome<crate::effects::zones::AppliedZoneChange>,
    )>,
    original: crate::effects::CompletedEffectOutputs,
    resolution_event: Option<crate::events::spells::SpellResolvedEvent>,
) -> Result<crate::effects::CompletedEffectOutputs, GameLoopError> {
    if ctx.decision_maker.awaiting_choice() {
        return Ok(original);
    }
    let mut outputs = crate::effects::zones::finish_zone_change_receipts_with_outputs(
        game, ctx, original, receipts,
    )?;
    if ctx.decision_maker.awaiting_choice() {
        return Ok(outputs);
    }
    if let Some(event)=resolution_event {
        let provenance=game.provenance_graph_mut().alloc_child_event(ctx.provenance,crate::events::EventKind::SpellResolved);
        outputs.outcome.events.push(TriggerEvent::new_with_provenance(event,provenance));
    }
    crate::effects::retain_unmatched_outcome_events(game, &mut outputs.outcome.events);
    outputs.synchronize_observations();
    for event in outputs.outcome.events.iter().cloned() {
        game.queue_trigger_event(event.provenance(), event);
    }
    if let Some(queue) = queue {
        drain_pending_trigger_events_with_dm(game, queue, &mut *ctx.decision_maker)?;
    }
    Ok(outputs)
}

fn execute_resolved_permanent_annotation(
    game: &mut GameState,
    parent: &mut ExecutionContext,
    source: ObjectId,
    controller: PlayerId,
    effect: &Effect,
) -> Result<crate::effects::CompletedEffectOutputs, GameLoopError> {
    let checkpoint = crate::effects::ExecutionContextCheckpoint::capture(parent);
    let snapshot = ObjectSnapshot::try_from_object_id(game, source)?;
    let mut ctx = checkpoint.into_context(&mut *parent.decision_maker);
    ctx.source = source;
    ctx.controller = controller;
    ctx.source_snapshot = snapshot;
    let mut outputs = crate::effects::execute_effect_with_outputs(game, effect, &mut ctx)?;
    if ctx.decision_maker.awaiting_choice() {
        return Ok(outputs);
    }
    crate::effects::retain_unmatched_outcome_events(game, &mut outputs.outcome.events);
    outputs.synchronize_observations();
    for event in outputs.outcome.events.iter().cloned() {
        game.queue_trigger_event(event.provenance(), event);
    }
    Ok(outputs)
}

struct ChapterAbilityResolutionInfo {
    saga_id: ObjectId,
    controller: PlayerId,
    source_snapshot: crate::snapshot::ObjectSnapshot,
}

fn resolved_chapter_ability_event(
    game: &GameState,
    entry: &StackEntry,
) -> Option<ChapterAbilityResolutionInfo> {
    let saga_id = entry.chapter_ability_source?;
    let trigger_identity = entry.trigger_identity?;
    let source_snapshot = game
        .object(saga_id)
        .and_then(|obj| crate::snapshot::ObjectSnapshot::capture_for_execution(obj, game))
        .or_else(|| entry.source_snapshot.clone())?;
    let final_chapter = crate::game_loop::final_chapter_number_from_abilities(
        source_snapshot.abilities.as_slice(),
    )?;
    let resolved_final_chapter = source_snapshot.abilities.iter().any(|ability| {
        let AbilityKind::Triggered(triggered) = &ability.kind else {
            return false;
        };
        crate::triggers::compute_trigger_identity(triggered) == trigger_identity
            && triggered
                .trigger
                .saga_chapters()
                .is_some_and(|chapters| chapters.contains(&final_chapter))
    });
    if !resolved_final_chapter {
        return None;
    }
    Some(ChapterAbilityResolutionInfo {
        saga_id,
        controller: source_snapshot.controller,
        source_snapshot,
    })
}

/// Get effects for a stack entry.
pub(super) fn get_effects_for_stack_entry(
    game: &GameState,
    entry: &StackEntry,
    _obj: &crate::object::Object,
) -> Result<crate::resolution::ResolutionProgram, crate::effects::ExecutionError> {
    if entry.is_ability {
        return Ok(entry.ability_effects.clone().unwrap_or_default());
    }
    game.current_spell_program(entry.object_id)
        .map_err(crate::effects::ExecutionError::ContinuousDiscovery)
}

fn preserve_resolved_spell_ability_tags(
    game: &mut GameState,
    source: ObjectId,
    ctx: &ExecutionContext,
) {
    if ctx.tagged_objects.is_empty() {
        return;
    }
    let source_is_pending_spell = game
        .object(source)
        .is_some_and(|object| object.zone == Zone::Stack);
    if !source_is_pending_spell {
        return;
    }

    if let Some(object) = game.object_mut(source) {
        merge_tagged_objects(&mut object.cast_tagged_objects, &ctx.tagged_objects);
    }
    if let Some(entry) = game
        .stack
        .iter_mut()
        .find(|entry| entry.object_id == source)
    {
        merge_tagged_objects(&mut entry.tagged_objects, &ctx.tagged_objects);
    }
}

fn merge_tagged_objects(
    target: &mut std::collections::HashMap<
        crate::tag::TagKey,
        Vec<crate::snapshot::ObjectSnapshot>,
    >,
    source: &std::collections::HashMap<crate::tag::TagKey, Vec<crate::snapshot::ObjectSnapshot>>,
) {
    for (tag, snapshots) in source {
        let entry = target.entry(tag.clone()).or_default();
        for snapshot in snapshots {
            if !entry.iter().any(|existing| {
                existing.object_id == snapshot.object_id && existing.stable_id == snapshot.stable_id
            }) {
                entry.push(snapshot.clone());
            }
        }
    }
}

fn install_epic_resolution_effects(
    game: &mut GameState,
    entry: &StackEntry,
    obj: &crate::object::Object,
) -> Result<(), GameLoopError> {
    if obj.zone != Zone::Stack || !spell_has_epic_ability(obj) {
        return Ok(());
    }

    let cant_cast = Effect::cant_until(
        crate::effect::Restriction::cast_spells(crate::target::PlayerFilter::You),
        crate::effect::Until::Forever,
    );
    let mut ctx = ExecutionContext::new_default(entry.object_id, entry.controller)
        .with_provenance(entry.provenance);
    crate::effects::execute_effect(game, &cant_cast, &mut ctx)
        .map_err(|err| GameLoopError::ResolutionFailed(err.to_string()))?;

    let copy_effect_id = crate::effect::EffectId(0);
    let copy_effect = Effect::with_id(
        copy_effect_id.0,
        Effect::new(crate::effects::EpicSpellCopyEffect::new(obj, entry)),
    );
    let choose_new_targets = Effect::may_choose_new_targets(copy_effect_id);
    let delayed_program =
        crate::resolution::ResolutionProgram::from_effects(vec![copy_effect, choose_new_targets]);

    let delayed = crate::effects::delayed::DelayedTriggerConfig::new(
        Trigger::beginning_of_upkeep(crate::target::PlayerFilter::Specific(entry.controller)),
        delayed_program,
        false,
        Vec::new(),
        entry.controller,
    )
    .with_ability_source(Some(entry.object_id))
    .with_x_value(entry.x_value)
    .with_tagged_objects(entry.tagged_objects.clone());
    crate::effects::delayed::queue_delayed_trigger(game, delayed);

    Ok(())
}

fn spell_has_epic_ability(obj: &crate::object::Object) -> bool {
    spell_has_keyword_marker(obj, ironsmith_core::KeywordMarkerMechanic::Epic)
}

fn spell_has_keyword_marker(
    obj: &crate::object::Object,
    mechanic: ironsmith_core::KeywordMarkerMechanic,
) -> bool {
    obj.abilities.iter().any(|ability| {
        let AbilityKind::Static(static_ability) = &ability.kind else {
            return false;
        };
        static_ability.keyword_marker_mechanic().as_ref() == Some(&mechanic)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ability::Ability;
    use crate::card::{CardBuilder, PowerToughness};
    use crate::cards::builders::CardDefinitionBuilder;
    use crate::events::phase::BeginningOfUpkeepEvent;
    use crate::ids::CardId;
    use crate::object::CounterType;
    use crate::static_abilities::StaticAbility;
    use crate::types::CardType;

    #[test]
    fn sneak_tapped_instruction_respects_untapped_entry_and_trigger_state() {
        for untap in [false, true] {
            let mut game = crate::tests::test_helpers::setup_two_player_game();
            let alice = PlayerId::from_index(0);
            let bob = PlayerId::from_index(1);
            let filter = crate::target::ObjectFilter::creature().you_control();
            let mut observer = CardDefinitionBuilder::new(CardId::new(), "Entry Observer")
                .card_types(vec![CardType::Enchantment])
                .with_ability(Ability::triggered(
                    crate::triggers::Trigger::enters_battlefield_untapped(filter.clone(), None),
                    vec![crate::effect::Effect::gain_life(1)],
                ));
            if untap {
                observer = observer.with_ability(Ability::static_ability(
                    StaticAbility::enters_untapped_for_filter(filter),
                ));
            }
            game.create_object_from_definition(&observer.build(), alice, Zone::Battlefield);
            let definition = CardDefinitionBuilder::new(CardId::new(), "Sneak Creature")
                .card_types(vec![CardType::Creature])
                .power_toughness(PowerToughness::fixed(2, 2))
                .alternative_cast(
                    crate::alternative_cast::AlternativeCastingMethod::alternative_cost(
                        "Sneak",
                        None,
                        Vec::new(),
                    ),
                )
                .build();
            let id = game.create_object_from_definition(&definition, alice, Zone::Stack);
            game.combat = Some(Default::default());
            game.turn.phase = crate::game_state::Phase::Combat;
            game.record_sneak_attack_target(id, AttackTarget::Player(bob));
            let mut entry = StackEntry::new(id, alice);
            entry.casting_method = CastingMethod::Alternative(0);
            game.push_to_stack(entry);
            let mut queue = TriggerQueue::new();
            let mut dm = crate::decision::SelectFirstDecisionMaker;
            resolve_stack_entry_with_dm_and_triggers(&mut game, &mut dm, &mut queue).unwrap().expect_complete();
            let entered = game
                .battlefield
                .iter()
                .copied()
                .find(|id| {
                    game.object(*id)
                        .is_some_and(|object| object.name == "Sneak Creature")
                })
                .expect("the spell should enter");
            assert_eq!(game.is_tapped(entered), !untap);
            assert_eq!(
                queue.entries.len(),
                usize::from(untap),
                "only the untapped event triggers"
            );
            assert!(
                game.combat
                    .as_ref()
                    .unwrap()
                    .attackers
                    .iter()
                    .any(|attacker| {
                        attacker.creature == entered && attacker.target == AttackTarget::Player(bob)
                    })
            );
        }
    }

    #[derive(Default)]
    struct MatchingOptionDecisionMaker {
        needle: Option<String>,
    }

    impl MatchingOptionDecisionMaker {
        fn new(needle: &str) -> Self {
            Self {
                needle: Some(needle.to_ascii_lowercase()),
            }
        }
    }

    impl crate::decision::DecisionMaker for MatchingOptionDecisionMaker {
        fn decide_options(
            &mut self,
            _game: &GameState,
            ctx: &crate::decisions::context::SelectOptionsContext,
        ) -> Vec<usize> {
            if let Some(needle) = self.needle.take()
                && let Some(option) = ctx.options.iter().find(|option| {
                    option.legal && option.description.to_ascii_lowercase().contains(&needle)
                })
            {
                return vec![option.index];
            }

            ctx.options
                .iter()
                .filter(|option| option.legal)
                .map(|option| option.index)
                .take(ctx.min)
                .collect()
        }
    }

    #[derive(Default)]
    struct AnswerThenCaptureDecisionMaker {
        answers_remaining: usize,
        captured: Option<Vec<String>>,
    }

    impl AnswerThenCaptureDecisionMaker {
        fn new(answers_remaining: usize) -> Self {
            Self {
                answers_remaining,
                captured: None,
            }
        }
    }

    impl crate::decision::DecisionMaker for AnswerThenCaptureDecisionMaker {
        fn awaiting_choice(&self) -> bool {
            self.captured.is_some()
        }

        fn decide_options(
            &mut self,
            _game: &GameState,
            ctx: &crate::decisions::context::SelectOptionsContext,
        ) -> Vec<usize> {
            if self.answers_remaining > 0 {
                self.answers_remaining -= 1;
                return ctx
                    .options
                    .iter()
                    .filter(|option| option.legal)
                    .map(|option| option.index)
                    .take(ctx.min)
                    .collect();
            }

            if self.captured.is_none() {
                self.captured = Some(
                    ctx.options
                        .iter()
                        .filter(|option| option.legal)
                        .map(|option| option.description.clone())
                        .collect(),
                );
            }

            ctx.options
                .iter()
                .filter(|option| option.legal)
                .map(|option| option.index)
                .take(ctx.min)
                .collect()
        }
    }

    fn parse_spell_definition(
        name: &str,
        card_types: Vec<CardType>,
        oracle_text: &str,
    ) -> crate::cards::CardDefinition {
        CardDefinitionBuilder::new(CardId::new(), name)
            .card_types(card_types)
            .parse_text(oracle_text)
            .unwrap_or_else(|err| panic!("{name} should parse: {err:?}"))
    }

    fn parse_sorcery_definition(name: &str, oracle_text: &str) -> crate::cards::CardDefinition {
        parse_spell_definition(name, vec![CardType::Sorcery], oracle_text)
    }

    fn parse_instant_definition(name: &str, oracle_text: &str) -> crate::cards::CardDefinition {
        parse_spell_definition(name, vec![CardType::Instant], oracle_text)
    }

    fn tangle_wire_definition() -> crate::cards::CardDefinition {
        const TANGLE_WIRE_SELECTION: &str = "tangle_wire_selection";
        let permanents = ObjectFilter::default()
            .in_zone(Zone::Battlefield)
            .with_type(CardType::Artifact)
            .with_type(CardType::Creature)
            .with_type(CardType::Land)
            .controlled_by(crate::target::PlayerFilter::Active)
            .untapped();
        let choose_for_fade_counters = Effect::new(
            crate::effects::ChooseObjectsEffect::new(
                permanents,
                crate::effect::ChoiceCount::exactly(0),
                crate::target::PlayerFilter::Active,
                TANGLE_WIRE_SELECTION,
            )
            .with_count_value(crate::effect::Value::CountersOnSource(CounterType::Fade)),
        );
        let tap_selection = Effect::tap(ChooseSpec::tagged(TANGLE_WIRE_SELECTION));
        CardDefinitionBuilder::new(CardId::from_raw(3_694), "Tangle Wire")
            .mana_cost(crate::mana::ManaCost::from_pips(vec![vec![
                crate::mana::ManaSymbol::Generic(3),
            ]]))
            .card_types(vec![CardType::Artifact])
            .with_ability(Ability::triggered(
                Trigger::beginning_of_upkeep(crate::target::PlayerFilter::Any),
                vec![choose_for_fade_counters, tap_selection],
            ))
            .build()
    }

    fn create_creature(
        game: &mut GameState,
        name: &str,
        controller: PlayerId,
        power: i32,
        toughness: i32,
    ) -> ObjectId {
        let card = CardBuilder::new(CardId::new(), name)
            .card_types(vec![CardType::Creature])
            .power_toughness(PowerToughness::fixed(power, toughness))
            .build();
        game.create_object_from_card(&card, controller, Zone::Battlefield)
    }

    fn create_artifact(game: &mut GameState, name: &str, controller: PlayerId) -> ObjectId {
        let card = CardBuilder::new(CardId::new(), name)
            .card_types(vec![CardType::Artifact])
            .build();
        game.create_object_from_card(&card, controller, Zone::Battlefield)
    }

    fn register_spell_cast_this_turn_for_test(
        game: &mut GameState,
        spell_id: ObjectId,
        caster: PlayerId,
    ) {
        let event = TriggerEvent::new_with_provenance(
            crate::events::spells::SpellCastEvent::new(spell_id, caster, Zone::Hand),
            crate::provenance::ProvNodeId::default(),
        );
        game.stage_turn_history_event(&event);
    }

    #[test]
    fn epic_resolution_schedules_repeating_upkeep_copy_without_epic() {
        let mut game = crate::tests::test_helpers::setup_two_player_game();
        let alice = PlayerId::from_index(0);

        let card = CardBuilder::new(CardId::from_raw(91_101), "Epic Life")
            .card_types(vec![CardType::Sorcery])
            .build();
        let spell_id = game.create_object_from_card(&card, alice, Zone::Stack);
        {
            let spell = game.object_mut(spell_id).expect("spell exists");
            spell.abilities_mut().push(
                Ability::static_ability(StaticAbility::keyword_marker("Epic"))
                    .in_zones(vec![Zone::Stack]),
            );
            spell.spell_effect = Some(
                crate::resolution::ResolutionProgram::from_effects(vec![Effect::gain_life(1)])
                    .into(),
            );
        }
        game.push_to_stack(StackEntry::new(spell_id, alice));

        let mut trigger_queue = TriggerQueue::new();
        let mut dm = crate::decision::SelectFirstDecisionMaker;
        resolve_stack_entry_with_dm_and_triggers(&mut game, &mut dm, &mut trigger_queue)
            .expect("Epic spell should resolve").expect_complete();

        assert_eq!(game.player(alice).expect("alice exists").life, 21);
        assert!(!game.can_cast_spells(alice));
        assert_eq!(game.effect_store.delayed_triggers.len(), 1);

        let upkeep_event = TriggerEvent::new_with_provenance(
            BeginningOfUpkeepEvent::new(alice),
            crate::provenance::ProvNodeId::default(),
        );
        for trigger in crate::triggers::check_delayed_triggers(&mut game, &upkeep_event) {
            trigger_queue.add(trigger);
        }
        super::super::sba_triggers::put_triggers_on_stack(&mut game, &mut trigger_queue)
            .expect("Epic delayed trigger should go on the stack");
        resolve_stack_entry_with_dm_and_triggers(&mut game, &mut dm, &mut trigger_queue)
            .expect("Epic delayed trigger should resolve").expect_complete();

        let copy_id = game
            .stack
            .last()
            .expect("copy should be on stack")
            .object_id;
        let copy = game.object(copy_id).expect("copy object");
        assert!(
            !spell_has_epic_ability(copy),
            "Epic upkeep copy must not copy Epic"
        );

        resolve_stack_entry_with_dm_and_triggers(&mut game, &mut dm, &mut trigger_queue)
            .expect("Epic copy should resolve").expect_complete();

        assert_eq!(game.player(alice).expect("alice exists").life, 22);
        assert_eq!(
            game.effect_store.delayed_triggers.len(),
            1,
            "upkeep copy should not install another Epic delayed trigger"
        );
    }

    #[test]
    fn tangle_wire_upkeep_trigger_has_active_player_choose_their_permanent() {
        struct TangleWireDecisionMaker {
            expected_player: PlayerId,
            selected: ObjectId,
            saw_object_choice: bool,
        }

        impl crate::decision::DecisionMaker for TangleWireDecisionMaker {
            fn decide_objects(
                &mut self,
                _game: &GameState,
                ctx: &crate::decisions::context::SelectObjectsContext,
            ) -> Vec<ObjectId> {
                assert_eq!(
                    ctx.player, self.expected_player,
                    "Tangle Wire's active upkeep player should choose what they tap"
                );
                assert!(
                    ctx.candidates
                        .iter()
                        .any(|candidate| candidate.id == self.selected),
                    "expected selected permanent to be eligible: {:?}",
                    ctx.candidates
                );
                self.saw_object_choice = true;
                vec![self.selected]
            }
        }

        let mut game = crate::tests::test_helpers::setup_two_player_game();
        let alice = PlayerId::from_index(0);
        let bob = PlayerId::from_index(1);
        game.turn.active_player = bob;
        game.turn.phase = crate::game_state::Phase::Beginning;
        game.turn.step = Some(crate::game_state::Step::Upkeep);

        let tangle_wire =
            game.create_object_from_definition(&tangle_wire_definition(), alice, Zone::Battlefield);
        game.add_counters(tangle_wire, CounterType::Fade, 1)
            .expect("Tangle Wire should accept fade counters");
        let alice_artifact = create_artifact(&mut game, "Alice Relic", alice);
        let bob_default_artifact = create_artifact(&mut game, "Bob Relic", bob);
        let bob_selected_artifact = create_artifact(&mut game, "Bob Choice", bob);

        let upkeep_event = crate::triggers::generate_step_trigger_events(&game)
            .expect("Bob's upkeep should generate a trigger event");
        let mut trigger_queue = TriggerQueue::new();
        for trigger in crate::triggers::check_triggers(&game, &upkeep_event) {
            trigger_queue.add(trigger);
        }
        put_triggers_on_stack(&mut game, &mut trigger_queue)
            .expect("Tangle Wire trigger should go on the stack");

        let mut dm = TangleWireDecisionMaker {
            expected_player: bob,
            selected: bob_selected_artifact,
            saw_object_choice: false,
        };
        resolve_stack_entry_with(&mut game, &mut dm).expect("Tangle Wire trigger should resolve").expect_complete();

        assert!(
            dm.saw_object_choice,
            "Tangle Wire should ask the active player to choose a permanent"
        );
        assert!(game.is_tapped(bob_selected_artifact));
        assert!(
            !game.is_tapped(bob_default_artifact),
            "the test chooses a non-default eligible permanent"
        );
        assert!(
            !game.is_tapped(alice_artifact),
            "Tangle Wire should not tap the controller's permanent during Bob's upkeep"
        );
    }

    #[test]
    #[cfg(ironsmith_runtime_parser_tests)]
    fn stack_resolution_tracks_creature_damage_for_backdraft_history() {
        let mut game = GameState::new(vec!["Alice".to_string(), "Bob".to_string()], 20);
        let alice = PlayerId::from_index(0);
        let bob = PlayerId::from_index(1);

        create_creature(&mut game, "Goblin 1", bob, 2, 2);
        create_creature(&mut game, "Goblin 2", bob, 2, 2);

        let blasphemous_act = parse_sorcery_definition(
            "Blasphemous Act",
            "This spell deals 13 damage to each creature.",
        );
        let backdraft = parse_sorcery_definition(
            "Backdraft",
            "Choose a player who cast one or more sorcery spells this turn. Backdraft deals damage to that player equal to half the damage dealt by one of those sorcery spells this turn, rounded down.",
        );

        let blasphemous_act_id =
            game.create_object_from_definition(&blasphemous_act, bob, Zone::Stack);
        register_spell_cast_this_turn_for_test(&mut game, blasphemous_act_id, bob);
        game.push_to_stack(StackEntry::new(blasphemous_act_id, bob));

        let mut trigger_queue = TriggerQueue::new();
        let mut auto_dm = crate::decision::SelectFirstDecisionMaker;
        resolve_stack_entry_with_dm_and_triggers(&mut game, &mut auto_dm, &mut trigger_queue)
            .expect("Blasphemous Act should resolve").expect_complete();

        assert_eq!(
            game.turn_store
                .turn_history
                .damage_dealt_by_spell_this_turn(game.provenance_graph(), blasphemous_act_id),
            26,
            "stack-resolved creature damage should be queryable from turn history"
        );

        let bob_life_before = game.player(bob).expect("bob exists").life;
        let backdraft_id = game.create_object_from_definition(&backdraft, alice, Zone::Stack);
        register_spell_cast_this_turn_for_test(&mut game, backdraft_id, alice);
        game.push_to_stack(StackEntry::new(backdraft_id, alice));

        let mut dm = MatchingOptionDecisionMaker::new("Bob");
        resolve_stack_entry_with_dm_and_triggers(&mut game, &mut dm, &mut trigger_queue)
            .expect("Backdraft should resolve").expect_complete();

        assert_eq!(
            game.player(bob).expect("bob exists").life,
            bob_life_before - 13,
            "Backdraft should use the creature damage dealt by Blasphemous Act"
        );
    }

    #[test]
    #[cfg(ironsmith_runtime_parser_tests)]
    fn backdraft_prompts_for_spell_history_when_the_same_player_cast_both_spells() {
        let mut game = GameState::new(vec!["Alice".to_string(), "Bob".to_string()], 20);
        let alice = PlayerId::from_index(0);

        create_creature(&mut game, "Ornithopter 1", alice, 0, 2);
        create_creature(&mut game, "Ornithopter 2", alice, 0, 2);
        create_creature(&mut game, "Ornithopter 3", alice, 0, 2);

        let blasphemous_act = parse_sorcery_definition(
            "Blasphemous Act",
            "This spell deals 13 damage to each creature.",
        );
        let backdraft = parse_sorcery_definition(
            "Backdraft",
            "Choose a player who cast one or more sorcery spells this turn. Backdraft deals damage to that player equal to half the damage dealt by one of those sorcery spells this turn, rounded down.",
        );

        let blasphemous_act_id =
            game.create_object_from_definition(&blasphemous_act, alice, Zone::Stack);
        register_spell_cast_this_turn_for_test(&mut game, blasphemous_act_id, alice);
        game.push_to_stack(StackEntry::new(blasphemous_act_id, alice));

        let mut trigger_queue = TriggerQueue::new();
        let mut auto_dm = crate::decision::SelectFirstDecisionMaker;
        resolve_stack_entry_with_dm_and_triggers(&mut game, &mut auto_dm, &mut trigger_queue)
            .expect("Blasphemous Act should resolve").expect_complete();

        assert_eq!(
            game.turn_store
                .turn_history
                .damage_dealt_by_spell_this_turn(game.provenance_graph(), blasphemous_act_id),
            39,
            "Blasphemous Act should record the 39 damage dealt to the three Ornithopters"
        );

        let history_names = game
            .turn_store
            .turn_history
            .spell_cast_snapshot_history()
            .into_iter()
            .map(|snapshot| snapshot.name)
            .collect::<Vec<_>>();
        assert!(
            history_names.iter().any(|name| name == "Blasphemous Act"),
            "resolved Blasphemous Act should remain in spell-cast history, got {history_names:?}"
        );

        let backdraft_id = game.create_object_from_definition(&backdraft, alice, Zone::Stack);
        register_spell_cast_this_turn_for_test(&mut game, backdraft_id, alice);
        game.push_to_stack(StackEntry::new(backdraft_id, alice));

        let mut dm = AnswerThenCaptureDecisionMaker::new(1);
        resolve_stack_entry_with_dm_and_triggers(&mut game, &mut dm, &mut trigger_queue)
            .expect("Backdraft should resolve far enough to ask for a spell-history choice").expect_complete();

        let captured = dm.captured.expect(
            "Backdraft should prompt for one of Alice's sorcery spells after choosing Alice",
        );
        assert!(
            captured
                .iter()
                .any(|option| option.contains("Blasphemous Act")),
            "expected Blasphemous Act to be a legal Backdraft history option, got {captured:?}"
        );
        assert!(
            captured.iter().any(|option| option.contains("Backdraft")),
            "expected Backdraft to also remain a legal history option, got {captured:?}"
        );
    }

    #[test]
    #[cfg(ironsmith_runtime_parser_tests)]
    fn run_priority_loop_finishes_backdraft_after_the_single_player_prompt() {
        let mut game = GameState::new(vec!["Alice".to_string(), "Bob".to_string()], 20);
        let alice = PlayerId::from_index(0);

        game.turn.active_player = alice;
        game.turn.priority_player = Some(alice);
        game.turn.phase = crate::game_state::Phase::FirstMain;
        game.turn.step = None;

        create_creature(&mut game, "Ornithopter 1", alice, 0, 2);
        create_creature(&mut game, "Ornithopter 2", alice, 0, 2);
        create_creature(&mut game, "Ornithopter 3", alice, 0, 2);

        let blasphemous_act = parse_sorcery_definition(
            "Blasphemous Act",
            "This spell deals 13 damage to each creature.",
        );
        let backdraft = parse_instant_definition(
            "Backdraft",
            "Choose a player who cast one or more sorcery spells this turn. Backdraft deals damage to that player equal to half the damage dealt by one of those sorcery spells this turn, rounded down.",
        );

        let blasphemous_act_id =
            game.create_object_from_definition(&blasphemous_act, alice, Zone::Stack);
        register_spell_cast_this_turn_for_test(&mut game, blasphemous_act_id, alice);
        game.push_to_stack(StackEntry::new(blasphemous_act_id, alice));

        let mut trigger_queue = TriggerQueue::new();
        let mut auto_dm = crate::decision::SelectFirstDecisionMaker;
        resolve_stack_entry_with_dm_and_triggers(&mut game, &mut auto_dm, &mut trigger_queue)
            .expect("Blasphemous Act should resolve").expect_complete();

        assert_eq!(
            game.turn_store
                .turn_history
                .damage_dealt_by_spell_this_turn(game.provenance_graph(), blasphemous_act_id),
            39,
            "Blasphemous Act should record the 39 damage dealt to the three Ornithopters"
        );

        let alice_life_before = game.player(alice).expect("alice exists").life;
        let backdraft_id = game.create_object_from_definition(&backdraft, alice, Zone::Stack);
        register_spell_cast_this_turn_for_test(&mut game, backdraft_id, alice);
        game.push_to_stack(StackEntry::new(backdraft_id, alice));

        let mut dm = MatchingOptionDecisionMaker::new("Alice");
        let result =
            crate::game_loop::run_priority_loop_with(&mut game, &mut trigger_queue, &mut dm)
                .expect("priority loop should resolve Backdraft after choosing Alice");

        assert!(
            matches!(result, crate::decision::GameProgress::Continue),
            "priority loop should finish cleanly after resolving Backdraft, got {result:?}"
        );
        assert_eq!(
            game.player(alice).expect("alice exists").life,
            alice_life_before - 19,
            "Backdraft should still deal half of Blasphemous Act's 39 damage after the player choice"
        );
    }

    #[test]
    fn shared_turn_resolution_asks_the_ability_controller_for_singular_active_player() {
        let mut game = GameState::new(
            vec![
                "Alice".into(),
                "Bob".into(),
                "Charlie".into(),
                "Diana".into(),
            ],
            20,
        );
        let [alice, bob, charlie, diana] = [
            PlayerId::from_index(0),
            PlayerId::from_index(1),
            PlayerId::from_index(2),
            PlayerId::from_index(3),
        ];
        game.set_teams(vec![vec![alice, bob], vec![charlie, diana]])
            .expect("teams");
        game.enable_shared_team_turns().expect("shared turns");
        let source = game.new_object_id();
        let program =
            crate::resolution::ResolutionProgram::from_effects(vec![Effect::gain_life_player(
                1,
                crate::target::ChooseSpec::Player(crate::target::PlayerFilter::Active),
            )]);
        let mut dm = MatchingOptionDecisionMaker::new("Alice");
        let mut ctx = ExecutionContext::new(source, charlie, &mut dm);

        execute_resolution_program(&mut game, &mut ctx, charlie, source, &program, None, &[])
            .expect("resolution");

        assert_eq!(game.player(alice).expect("Alice").life, 21);
        assert_eq!(game.player(bob).expect("Bob").life, 20);
    }

    #[test]
    fn shared_combat_resolution_selects_attacker_but_preserves_the_exact_defender() {
        let mut game = GameState::new(
            vec![
                "Alice".into(),
                "Bob".into(),
                "Charlie".into(),
                "Diana".into(),
            ],
            20,
        );
        let [alice, bob, charlie, diana] = [
            PlayerId::from_index(0),
            PlayerId::from_index(1),
            PlayerId::from_index(2),
            PlayerId::from_index(3),
        ];
        game.set_teams(vec![vec![alice, bob], vec![charlie, diana]])
            .expect("teams");
        game.enable_shared_team_turns().expect("shared turns");
        let source = game.new_object_id();

        let creature_card = CardBuilder::new(CardId::from_raw(805_010), "Team Creature")
            .card_types(vec![CardType::Creature])
            .build();
        let charlie_creature =
            game.create_object_from_card(&creature_card, charlie, Zone::Battlefield);
        let diana_creature = game.create_object_from_card(&creature_card, diana, Zone::Battlefield);
        let target_spec = crate::target::ChooseSpec::Object(
            crate::target::ObjectFilter::creature()
                .controlled_by(crate::target::PlayerFilter::Defending),
        );
        let view = crate::derived_view::DerivedGameView::new(&game);
        let legal_targets =
            crate::targeting::compute_legal_targets_with_tagged_objects_combat_context_with_view(
                &game,
                &target_spec,
                alice,
                Some(source),
                None,
                None,
                Some((charlie, alice)),
                &view,
            );
        assert!(legal_targets.contains(&crate::game_state::Target::Object(charlie_creature)));
        assert!(!legal_targets.contains(&crate::game_state::Target::Object(diana_creature)));

        let attacking_program =
            crate::resolution::ResolutionProgram::from_effects(vec![Effect::gain_life_player(
                1,
                crate::target::ChooseSpec::Player(crate::target::PlayerFilter::Attacking),
            )]);
        let mut attacking_dm = MatchingOptionDecisionMaker::new("Bob");
        let mut attacking_ctx =
            ExecutionContext::new(source, charlie, &mut attacking_dm).with_attacking_player(alice);
        execute_resolution_program(
            &mut game,
            &mut attacking_ctx,
            charlie,
            source,
            &attacking_program,
            None,
            &[],
        )
        .expect("attacking-player resolution");

        let defending_program =
            crate::resolution::ResolutionProgram::from_effects(vec![Effect::gain_life_player(
                1,
                crate::target::ChooseSpec::Player(crate::target::PlayerFilter::Defending),
            )]);
        let mut defending_dm = MatchingOptionDecisionMaker::new("Diana");
        let mut defending_ctx =
            ExecutionContext::new(source, alice, &mut defending_dm).with_defending_player(charlie);
        execute_resolution_program(
            &mut game,
            &mut defending_ctx,
            alice,
            source,
            &defending_program,
            None,
            &[],
        )
        .expect("defending-player resolution");

        assert_eq!(game.player(alice).expect("Alice").life, 20);
        assert_eq!(game.player(bob).expect("Bob").life, 21);
        assert_eq!(game.player(charlie).expect("Charlie").life, 21);
        assert_eq!(game.player(diana).expect("Diana").life, 20);
    }

    #[test]
    fn stack_resolution_passes_full_target_scope_to_modal_effects() {
        let mut game = crate::tests::test_helpers::setup_two_player_game();
        let alice = PlayerId::from_index(0);
        let bob = PlayerId::from_index(1);

        let source_card = CardBuilder::new(CardId::from_raw(91_000), "Modal Test")
            .card_types(vec![CardType::Instant])
            .build();
        let source = game.create_object_from_card(&source_card, alice, Zone::Stack);
        let bounced_card = CardBuilder::new(CardId::from_raw(91_001), "Bounced")
            .card_types(vec![CardType::Creature])
            .power_toughness(PowerToughness::fixed(2, 4))
            .build();
        let bounced = game.create_object_from_card(&bounced_card, bob, Zone::Stack);
        let damaged_card = CardBuilder::new(CardId::from_raw(91_002), "Damaged")
            .card_types(vec![CardType::Creature])
            .power_toughness(PowerToughness::fixed(2, 2))
            .build();
        let damaged = game.create_object_from_card(&damaged_card, bob, Zone::Battlefield);

        let return_spec = crate::target::ChooseSpec::target(crate::target::ChooseSpec::Object({
            let mut filter = crate::filter::ObjectFilter::default();
            filter.any_of = vec![
                crate::filter::ObjectFilter::from(ironsmith_core::filter_model::ObjectFilterFields {
                    zone: Some(Zone::Stack),
                    ..Default::default()
                }),
                crate::filter::ObjectFilter::creature(),
            ];
            filter
        }));
        let damage_spec = crate::target::ChooseSpec::target(crate::target::ChooseSpec::Object({
            let mut filter = crate::filter::ObjectFilter::default();
            filter.zone = Some(Zone::Battlefield);
            filter.card_types = vec![CardType::Creature, CardType::Planeswalker];
            filter
        }));
        let program = crate::resolution::ResolutionProgram::from_effects(vec![Effect::new(
            crate::effects::ChooseModeEffect::choose_exactly(
                2,
                vec![
                    crate::effect::EffectMode::new(
                        "Return target spell or creature",
                        vec![Effect::new(crate::effects::ReturnToHandEffect::with_spec(
                            return_spec.clone(),
                        ))],
                    ),
                    crate::effect::EffectMode::new(
                        "Deal damage to target creature or planeswalker",
                        vec![Effect::deal_damage(2, damage_spec.clone()).tag("damaged_0")],
                    ),
                ],
            ),
        )]);
        let mut dm = crate::decision::SelectFirstDecisionMaker;
        let mut ctx = ExecutionContext::new(source, alice, &mut dm)
            .with_chosen_modes(Some(vec![0, 1]))
            .with_targets(vec![
                crate::effects::ResolvedTarget::Object(bounced),
                crate::effects::ResolvedTarget::Object(damaged),
            ])
            .with_target_assignments(vec![
                crate::game_state::TargetAssignment {
                    spec: return_spec,
                    range: 0..1,
                },
                crate::game_state::TargetAssignment {
                    spec: damage_spec,
                    range: 1..2,
                },
            ]);
        let assignments = ctx.target_assignments.clone();

        execute_resolution_program(
            &mut game,
            &mut ctx,
            alice,
            source,
            &program,
            Some(&[0, 1]),
            &assignments,
        )
        .expect("modal program should resolve");

        assert_eq!(game.damage_on(damaged), 2);
    }

    #[test]
    fn stack_resolution_preserves_explicit_player_target_for_filtered_continuous_effect() {
        let mut game = GameState::new(
            vec![
                "Alice".to_string(),
                "Bob".to_string(),
                "Charlie".to_string(),
            ],
            20,
        );
        let alice = PlayerId::from_index(0);
        let bob = PlayerId::from_index(1);
        let charlie = PlayerId::from_index(2);

        let source_card = CardBuilder::new(CardId::from_raw(91_005), "Control Test")
            .card_types(vec![CardType::Creature])
            .power_toughness(PowerToughness::fixed(1, 1))
            .build();
        let source = game.create_object_from_card(&source_card, alice, Zone::Battlefield);
        let bob_creature = create_creature(&mut game, "Bob Creature", bob, 2, 2);
        let bob_second_creature = create_creature(&mut game, "Bob Creature Two", bob, 2, 2);
        let charlie_creature = create_creature(&mut game, "Charlie Creature", charlie, 2, 2);

        let mut filter = crate::filter::ObjectFilter::creature();
        filter.controller = Some(crate::target::PlayerFilter::target_player());
        let spec = crate::target::ChooseSpec::Object(filter);
        let program = crate::resolution::ResolutionProgram::from_effects(vec![
            Effect::new(crate::effects::TargetOnlyEffect::new(
                crate::target::ChooseSpec::target_player(),
            )),
            Effect::new(crate::effects::ApplyContinuousEffect::with_spec_runtime(
                spec,
                crate::effects::continuous::RuntimeModification::ChangeControllerToEffectController,
                crate::effect::Until::Forever,
            )),
        ]);
        let target_spec = crate::target::ChooseSpec::target_player();
        let mut dm = crate::decision::SelectFirstDecisionMaker;
        let mut ctx = ExecutionContext::new(source, alice, &mut dm)
            .with_targets(vec![crate::effects::ResolvedTarget::Player(bob)])
            .with_target_assignments(vec![crate::game_state::TargetAssignment {
                spec: target_spec,
                range: 0..1,
            }]);
        let assignments = ctx.target_assignments.clone();

        execute_resolution_program(
            &mut game,
            &mut ctx,
            alice,
            source,
            &program,
            None,
            &assignments,
        )
        .expect("continuous effect should resolve");

        assert_eq!(game.current_controller(bob_creature), Some(alice));
        assert_eq!(game.current_controller(bob_second_creature), Some(alice));
        assert_eq!(game.current_controller(charlie_creature), Some(charlie));
    }

    #[test]
    fn stack_entry_validation_preserves_modal_target_assignments() {
        let mut game = crate::tests::test_helpers::setup_two_player_game();
        let alice = PlayerId::from_index(0);
        let bob = PlayerId::from_index(1);

        let source_card = CardBuilder::new(CardId::from_raw(91_010), "Modal Test")
            .card_types(vec![CardType::Instant])
            .build();
        let source = game.create_object_from_card(&source_card, alice, Zone::Stack);
        let bounced_card = CardBuilder::new(CardId::from_raw(91_011), "Bounced")
            .card_types(vec![CardType::Creature])
            .power_toughness(PowerToughness::fixed(2, 4))
            .build();
        let bounced = game.create_object_from_card(&bounced_card, bob, Zone::Stack);
        let damaged_card = CardBuilder::new(CardId::from_raw(91_012), "Damaged")
            .card_types(vec![CardType::Creature])
            .power_toughness(PowerToughness::fixed(2, 2))
            .build();
        let damaged = game.create_object_from_card(&damaged_card, bob, Zone::Battlefield);

        let return_spec = crate::target::ChooseSpec::target(crate::target::ChooseSpec::Object({
            let mut filter = crate::filter::ObjectFilter::default();
            filter.any_of = vec![
                crate::filter::ObjectFilter::from(ironsmith_core::filter_model::ObjectFilterFields {
                    zone: Some(Zone::Stack),
                    ..Default::default()
                }),
                crate::filter::ObjectFilter::creature(),
            ];
            filter
        }));
        let damage_spec = crate::target::ChooseSpec::target(crate::target::ChooseSpec::Object({
            let mut filter = crate::filter::ObjectFilter::default();
            filter.zone = Some(Zone::Battlefield);
            filter.card_types = vec![CardType::Creature, CardType::Planeswalker];
            filter
        }));
        let program = crate::resolution::ResolutionProgram::from_effects(vec![Effect::new(
            crate::effects::ChooseModeEffect::choose_exactly(
                2,
                vec![
                    crate::effect::EffectMode::new(
                        "Return target spell or creature",
                        vec![Effect::new(crate::effects::ReturnToHandEffect::with_spec(
                            return_spec.clone(),
                        ))],
                    ),
                    crate::effect::EffectMode::new(
                        "Deal damage to target creature or planeswalker",
                        vec![Effect::deal_damage(2, damage_spec.clone()).tag("damaged_0")],
                    ),
                ],
            ),
        )]);
        game.object_mut(source).expect("source").spell_effect = Some(program.into());

        let mut entry = StackEntry::new(source, alice)
            .with_chosen_modes(Some(vec![0, 1]))
            .with_targets(vec![
                crate::game_state::Target::Object(bounced),
                crate::game_state::Target::Object(damaged),
            ])
            .with_target_assignments(vec![
                crate::game_state::TargetAssignment {
                    spec: return_spec,
                    range: 0..1,
                },
                crate::game_state::TargetAssignment {
                    spec: damage_spec,
                    range: 1..2,
                },
            ]);
        entry.provenance = game.provenance_graph_mut().alloc_root(
            crate::provenance::ProvenanceNodeKind::EffectExecution {
                source,
                controller: alice,
            },
        );
        game.push_to_stack(entry);

        let mut dm = crate::decision::SelectFirstDecisionMaker;
        resolve_stack_entry_with(&mut game, &mut dm).expect("stack entry should resolve").expect_complete();

        assert_eq!(game.damage_on(damaged), 2);
    }

    #[test]
    fn modal_tagged_damage_then_replacement_exiles_dying_second_target() {
        let mut game = crate::tests::test_helpers::setup_two_player_game();
        let alice = PlayerId::from_index(0);
        let bob = PlayerId::from_index(1);

        let source_card = CardBuilder::new(CardId::from_raw(91_020), "Brutal Probe")
            .card_types(vec![CardType::Instant])
            .build();
        let source = game.create_object_from_card(&source_card, alice, Zone::Stack);
        let bounced_card = CardBuilder::new(CardId::from_raw(91_021), "Bounced")
            .card_types(vec![CardType::Creature])
            .power_toughness(PowerToughness::fixed(2, 4))
            .build();
        let bounced = game.create_object_from_card(&bounced_card, bob, Zone::Stack);
        let damaged_card = CardBuilder::new(CardId::from_raw(91_022), "Damaged")
            .card_types(vec![CardType::Creature])
            .power_toughness(PowerToughness::fixed(2, 2))
            .build();
        let damaged = game.create_object_from_card(&damaged_card, bob, Zone::Battlefield);

        let return_spec = crate::target::ChooseSpec::target(crate::target::ChooseSpec::Object({
            let mut filter = crate::filter::ObjectFilter::default();
            filter.any_of = vec![
                crate::filter::ObjectFilter::from(ironsmith_core::filter_model::ObjectFilterFields {
                    zone: Some(Zone::Stack),
                    ..Default::default()
                }),
                crate::filter::ObjectFilter::creature(),
            ];
            filter
        }));
        let damage_spec = crate::target::ChooseSpec::target(crate::target::ChooseSpec::Object({
            let mut filter = crate::filter::ObjectFilter::default();
            filter.zone = Some(Zone::Battlefield);
            filter.card_types = vec![CardType::Creature, CardType::Planeswalker];
            filter
        }));
        let program = crate::resolution::ResolutionProgram::from_effects(vec![Effect::new(
            crate::effects::ChooseModeEffect::choose_exactly(
                2,
                vec![
                    crate::effect::EffectMode::new(
                        "Return target spell or creature",
                        vec![
                            Effect::new(crate::effects::ReturnToHandEffect::with_spec(
                                return_spec.clone(),
                            ))
                            .tag("returned_0"),
                        ],
                    ),
                    crate::effect::EffectMode::new(
                        "Deal damage and exile if it would die",
                        vec![
                            Effect::deal_damage(2, damage_spec.clone()).tag("damaged_0"),
                            Effect::new(crate::effects::RegisterZoneReplacementEffect::new(
                                crate::target::ChooseSpec::Tagged(crate::tag::TagKey::from(
                                    "damaged_0",
                                )),
                                Some(Zone::Battlefield),
                                Some(Zone::Graveyard),
                                Zone::Exile,
                                crate::effects::ReplacementApplyMode::OneShot,
                            )),
                        ],
                    ),
                ],
            ),
        )]);
        game.object_mut(source).expect("source").spell_effect = Some(program.into());

        let mut entry = StackEntry::new(source, alice)
            .with_chosen_modes(Some(vec![0, 1]))
            .with_targets(vec![
                crate::game_state::Target::Object(bounced),
                crate::game_state::Target::Object(damaged),
            ])
            .with_target_assignments(vec![
                crate::game_state::TargetAssignment {
                    spec: return_spec,
                    range: 0..1,
                },
                crate::game_state::TargetAssignment {
                    spec: damage_spec,
                    range: 1..2,
                },
            ]);
        entry.provenance = game.provenance_graph_mut().alloc_root(
            crate::provenance::ProvenanceNodeKind::EffectExecution {
                source,
                controller: alice,
            },
        );
        game.push_to_stack(entry);

        let mut dm = crate::decision::SelectFirstDecisionMaker;
        resolve_stack_entry_with(&mut game, &mut dm).expect("stack entry should resolve").expect_complete();

        assert_eq!(game.damage_on(damaged), 2);
        crate::rules::state_based::apply_state_based_actions(&mut game)
            .expect("replacement operation must finish without execution error");
        assert!(
            game.exile
                .iter()
                .filter_map(|id| game.object(*id))
                .any(|object| object.name == "Damaged")
        );
    }
}

/// CR 607.2a: "When this creature enters, target player loses 6 life. When
/// this creature leaves the battlefield, that player gains 6 life." The
/// entering trigger's single player target is remembered for the permanent,
/// and the linked leaving trigger reads it through the typed
/// `LINKED_TRIGGER_PLAYER_TAG` its compiled "that player" refers to.
fn link_enter_and_leave_trigger_players(
    game: &mut GameState,
    entry: &crate::game_state::StackEntry,
    execution_source: crate::ids::ObjectId,
    ctx: &mut ExecutionContext,
) {
    if !entry.is_ability || entry.trigger_identity.is_none() {
        return;
    }
    let (Some(stable_id), Some(event)) = (entry.source_stable_id, entry.triggering_event.as_ref())
    else {
        return;
    };
    let Some(zone_change) = event.downcast::<crate::events::zones::ZoneChangeEvent>() else {
        return;
    };
    let involves_source = zone_change.objects.contains(&execution_source)
        || zone_change.result_objects.contains(&execution_source)
        || zone_change
            .snapshot
            .as_ref()
            .is_some_and(|snapshot| snapshot.stable_id == stable_id);
    if !involves_source {
        return;
    }
    if zone_change.to == Zone::Battlefield {
        let players = ctx
            .targets
            .iter()
            .filter_map(|target| match target {
                ResolvedTarget::Player(player) => Some(*player),
                ResolvedTarget::Object(_) => None,
            })
            .collect::<Vec<_>>();
        if let [player] = players.as_slice() {
            game.set_linked_trigger_player(stable_id, *player);
        }
    } else if zone_change.from == Zone::Battlefield
        && let Some(player) = game.linked_trigger_player(stable_id).or_else(|| {
            // The permanent left while its entering trigger is still on the
            // stack: "that player" is the player that trigger targeted when
            // it was put on the stack (CR 603.3d), so the leaving trigger
            // still reads it (Laquatus's Champion rulings).
            game.stack.iter().rev().find_map(|pending| {
                if !pending.is_ability || pending.source_stable_id != Some(stable_id) {
                    return None;
                }
                let entered = pending
                    .triggering_event
                    .as_ref()
                    .and_then(|event| event.downcast::<crate::events::zones::ZoneChangeEvent>())
                    .is_some_and(|change| change.to == Zone::Battlefield);
                if !entered {
                    return None;
                }
                let players = pending
                    .targets
                    .iter()
                    .filter_map(|target| match target {
                        crate::game_state::Target::Player(player) => Some(*player),
                        _ => None,
                    })
                    .collect::<Vec<_>>();
                match players.as_slice() {
                    [player] => Some(*player),
                    _ => None,
                }
            })
        })
    {
        // The compiler binds the leaving trigger's "that player" to this
        // typed linked-player tag.
        ctx.set_tagged_players(
            crate::tag::TagKey::from(ironsmith_core::LINKED_TRIGGER_PLAYER_TAG),
            vec![player],
        );
    }
}

#[cfg(test)]
mod replacement_spell_completion_owner_contract_tests {
    use super::*;
    use crate::effect::Value;
    use crate::ids::{CardId, StableId};
    use crate::object::CounterType;
    use crate::replacement::{ReplacementAction, ReplacementEffect};
    use crate::target::{ChooseSpec, ObjectFilter};
    use crate::types::{CardType, Subtype};
    struct Answers {
        original: ObjectId,
        stable: StableId,
        path: u8,
        destination: Zone,
        alice: PlayerId,
        pause: bool,
        pending: bool,
        calls: usize,
        binding: bool,
    }
    impl DecisionMaker for Answers {
        fn decide_boolean(
            &mut self,
            game: &GameState,
            _: &crate::decisions::context::BooleanContext,
        ) -> bool {
            self.calls += 1;
            assert!(game.object(self.original).is_none());
            assert!(game.stack.is_empty());
            let arrival = game
                .objects_in_deterministic_order()
                .into_iter()
                .find(|object| object.stable_id == self.stable)
                .unwrap();
            assert_eq!(arrival.zone, self.destination);
            if self.path == 2 {
                assert!(
                    game.effect_store
                        .delayed_triggers
                        .iter()
                        .any(|trigger| trigger.target_objects.contains(&arrival.id)),
                    "rebound registration precedes additions"
                );
            }
            if self.path == 4 {
                assert_eq!(
                    game.adventure_exiled_player(arrival.id),
                    Some(self.alice),
                    "adventure permission precedes additions"
                );
            }
            if self.binding {
                assert_eq!(
                    game.counter_count(arrival.id, CounterType::PlusOnePlusOne),
                    1
                );
            }
            self.pending = self.pause;
            !self.pending
        }
        fn awaiting_choice(&self) -> bool {
            self.pending
        }
    }
    fn check(path: u8, mode: u8) {
        let mut game = crate::tests::test_helpers::setup_two_player_game();
        let alice = PlayerId::from_index(0);
        let bob = PlayerId::from_index(1);
        let replacement =
            crate::CardDefinitionBuilder::new(CardId::new(), "Completion replacement")
                .card_types(vec![CardType::Artifact])
                .build();
        let replacement_source =
            game.create_object_from_definition(&replacement, bob, Zone::Battlefield);
        let mut builder = crate::CardDefinitionBuilder::new(CardId::new(), "Completion spell")
            .card_types(vec![if path == 0 {
                CardType::Creature
            } else {
                CardType::Sorcery
            }]);
        if path == 0 {
            builder = builder.power_toughness(crate::card::PowerToughness::fixed(2, 2));
        }
        if path == 2 {
            builder = builder.rebound();
        }
        if path == 3 {
            builder = builder.subtypes(vec![Subtype::Omen]);
        }
        if path == 4 {
            builder = builder.subtypes(vec![Subtype::Adventure]);
        }
        let source = game.create_object_from_definition(&builder.build(), alice, Zone::Stack);
        let stable = game.object(source).unwrap().stable_id;
        let mut entry = StackEntry::new(source, alice);
        if path == 3 || path == 4 {
            entry.casting_method = CastingMethod::SplitOtherHalf;
        }
        game.stack.push(entry);
        let destination = match path {
            0 => Zone::Battlefield,
            2 | 4 => Zone::Exile,
            3 => Zone::Library,
            _ => Zone::Graveyard,
        };
        let actions = match mode {
            1 => vec![Effect::gain_life(3), Effect::lose_life(Value::X)],
            3 => vec![
                Effect::new(crate::effects::PutCountersEffect::new(
                    CounterType::PlusOnePlusOne,
                    1,
                    ChooseSpec::tagged("it"),
                )),
                Effect::may(vec![Effect::gain_life(0)]),
            ],
            _ => vec![
                Effect::gain_life(3),
                Effect::may(vec![Effect::gain_life(4)]),
            ],
        };
        let shield = game.effect_store.replacement_effects.add_one_shot_effect(
            ReplacementEffect::with_matcher(
                replacement_source,
                bob,
                crate::events::zones::matchers::WouldChangeZoneMatcher::new(
                    ObjectFilter::specific(source),
                    Some(Zone::Stack),
                    Some(destination),
                ),
                ReplacementAction::Additionally(actions),
            ),
        );
        game.take_pending_trigger_events();
        let ids = game.next_object_id_counter();
        let objects = game.objects_in_deterministic_order().len();
        let delayed = game.effect_store.delayed_triggers.len();
        let mut queue = TriggerQueue::new();
        let mut dm = Answers {
            original: source,
            stable,
            path,
            destination,
            alice,
            pause: mode == 2,
            pending: false,
            calls: 0,
            binding: mode == 3,
        };
        let result = if path == 1 {
            resolve_stack_entry_with(&mut game, &mut dm)
        } else {
            resolve_stack_entry_full(&mut game, &mut dm, Some(&mut queue))
        };
        if mode == 1 {
            assert!(
                matches!(result, Err(GameLoopError::ExecutionFailed(crate::effects::ExecutionError::UnresolvableValue(message))) if message == "X value not set"),
                "surface typed unresolved-X replacement error"
            );
        } else if mode == 2 {
            assert!(dm.awaiting_choice());
            assert!(matches!(result, Ok(ExecutionProgress::Pending(_))));
        } else {
            assert!(matches!(result, Ok(ExecutionProgress::Complete(()))));
            assert!(game.object(source).is_none());
            assert!(game.stack.is_empty());
            let arrival = game
                .objects_in_deterministic_order()
                .into_iter()
                .find(|object| object.stable_id == stable)
                .unwrap();
            assert_eq!(arrival.zone, destination);
            if path == 2 {
                assert!(
                    game.effect_store
                        .delayed_triggers
                        .iter()
                        .any(|trigger| trigger.target_objects.contains(&arrival.id))
                );
            }
            if path == 4 {
                assert_eq!(game.adventure_exiled_player(arrival.id), Some(alice));
            }
            assert_eq!(game.player(alice).unwrap().life, 20);
            assert_eq!(
                game.player(bob).unwrap().life,
                if mode == 3 { 20 } else { 27 }
            );
            if mode == 3 {
                assert_eq!(
                    game.counter_count(arrival.id, CounterType::PlusOnePlusOne),
                    1
                );
            }
            assert!(
                game.effect_store
                    .replacement_effects
                    .get_effect(shield)
                    .is_none()
            );
            assert_eq!(dm.calls, 1);
        }
        if mode == 1 || mode == 2 {
            assert_eq!(game.object(source).unwrap().zone, Zone::Stack);
            assert_eq!(game.stack.len(), 1);
            assert_eq!(game.stack[0].object_id, source);
            assert_eq!(game.player(bob).unwrap().life, 20);
            assert_eq!(game.next_object_id_counter(), ids);
            assert_eq!(game.objects_in_deterministic_order().len(), objects);
            assert_eq!(game.effect_store.delayed_triggers.len(), delayed);
            assert!(
                game.effect_store
                    .replacement_effects
                    .get_effect(shield)
                    .is_some()
            );
            assert!(game.take_pending_trigger_events().is_empty());
            assert!(queue.entries.is_empty());
        }
        if mode == 2 {
            assert_eq!(dm.calls, 1);
            dm.pause = false;
            dm.pending = false;
            let result = if path == 1 {
                resolve_stack_entry_with(&mut game, &mut dm)
            } else {
                resolve_stack_entry_full(&mut game, &mut dm, Some(&mut queue))
            };
            assert!(matches!(result, Ok(ExecutionProgress::Complete(()))));
            assert!(game.object(source).is_none());
            assert!(game.stack.is_empty());
            assert_eq!(game.player(bob).unwrap().life, 27);
            assert!(!dm.awaiting_choice());
            assert_eq!(dm.calls, 2);
        }
    }
    #[test]
    fn permanent_additions_follow_completion() {
        check(0, 0);
    }
    #[test]
    fn permanent_error_restores_stack_and_registrations() {
        check(0, 1);
    }
    #[test]
    fn permanent_pending_replays_once() {
        check(0, 2);
    }
    #[test]
    fn permanent_addition_binds_actual_arrival() {
        check(0, 3);
    }
    #[test]
    fn ordinary_cleanup_additions_follow_completion() {
        check(1, 0);
    }
    #[test]
    fn ordinary_cleanup_error_restores_stack_and_registrations() {
        check(1, 1);
    }
    #[test]
    fn ordinary_cleanup_pending_replays_once() {
        check(1, 2);
    }
    #[test]
    fn ordinary_cleanup_addition_binds_actual_arrival() {
        check(1, 3);
    }
    #[test]
    fn rebound_additions_follow_completion() {
        check(2, 0);
    }
    #[test]
    fn rebound_error_restores_stack_and_registrations() {
        check(2, 1);
    }
    #[test]
    fn rebound_pending_replays_once() {
        check(2, 2);
    }
    #[test]
    fn rebound_addition_binds_actual_arrival() {
        check(2, 3);
    }
    #[test]
    fn omen_additions_follow_completion() {
        check(3, 0);
    }
    #[test]
    fn omen_error_restores_stack_and_registrations() {
        check(3, 1);
    }
    #[test]
    fn omen_pending_replays_once() {
        check(3, 2);
    }
    #[test]
    fn omen_addition_binds_actual_arrival() {
        check(3, 3);
    }
    #[test]
    fn adventure_additions_follow_completion() {
        check(4, 0);
    }
    #[test]
    fn adventure_error_restores_stack_and_registrations() {
        check(4, 1);
    }
    #[test]
    fn adventure_pending_replays_once() {
        check(4, 2);
    }
    #[test]
    fn adventure_addition_binds_actual_arrival() {
        check(4, 3);
    }
}

#[cfg(test)]
mod counter_transfer_role_assignment_tests {
    use super::*;
    use crate::effects::{
        MayEffect, MoveAllCountersEffect, MoveCountersEffect, MoveOneCounterEffect,
        TargetOnlyEffect, WithIdEffect,
    };
    use crate::game_state::TargetAssignment;
    use crate::target::{ChooseSpec, PlayerFilter};
    fn owners() -> Vec<Effect> {
        let endpoint = ChooseSpec::Target(Box::new(ChooseSpec::creature()));
        vec![
            Effect::new(MoveAllCountersEffect::new(
                endpoint.clone(),
                endpoint.clone(),
            )),
            Effect::new(MoveCountersEffect::new(
                crate::object::CounterType::Charge,
                1,
                endpoint.clone(),
                endpoint.clone(),
            )),
            Effect::new(MoveOneCounterEffect::new(endpoint.clone(), endpoint)),
        ]
    }
    fn variants(effect: Effect) -> Vec<Effect> {
        vec![
            effect.clone(),
            effect.clone().tag("role"),
            Effect::new(WithIdEffect::new(
                crate::effect::EffectId(0),
                effect.clone(),
            )),
            Effect::new(MayEffect::new(vec![effect])),
        ]
    }
    fn bind(
        effect: &Effect,
        declared: &mut Vec<DeclaredTarget>,
        assignments: &[TargetAssignment],
        cursor: &mut usize,
    ) -> Vec<TargetAssignment> {
        active_target_assignments_for_effect(
            effect,
            None,
            &mut false,
            declared,
            assignments,
            cursor,
        )
    }
    #[test]
    fn repeated_program_reuses_both_prior_target_declarations() {
        let enemy = ChooseSpec::target(ChooseSpec::Object(ObjectFilter::creature().opponent_controls()));
        let own = ChooseSpec::target(ChooseSpec::Object(ObjectFilter::creature().you_control()));
        let assignments = vec![
            TargetAssignment { spec: enemy.clone(), range: 0..1 },
            TargetAssignment { spec: own.clone(), range: 1..2 },
        ];
        let mut declared = Vec::new();
        let mut cursor = 0;
        for spec in [&enemy, &own] {
            bind(&Effect::new(TargetOnlyEffect::new(spec.clone())), &mut declared, &assignments, &mut cursor);
        }
        let repeated = Effect::new(crate::effects::RepeatProcessEffect::new(
            vec![Effect::destroy(enemy), Effect::destroy(own)],
            crate::effect::EffectId(0),
            crate::effect::EffectPredicate::Happened,
        ));
        let selected = bind(&repeated, &mut declared, &assignments, &mut cursor);
        assert_eq!(selected, assignments);
        assert_eq!(cursor, 2, "reused targets must not consume new assignments");
    }
    #[test]
    fn independent_equal_filters_keep_two_roles_through_wrappers() {
        for owner in owners() {
            for effect in variants(owner) {
                let spec = ChooseSpec::Target(Box::new(ChooseSpec::creature()));
                let assignments = vec![
                    TargetAssignment {
                        spec: spec.clone(),
                        range: 0..1,
                    },
                    TargetAssignment { spec, range: 1..2 },
                ];
                let mut cursor = 0;
                let selected = bind(&effect, &mut Vec::new(), &assignments, &mut cursor);
                assert_eq!(cursor, 2);
                assert_eq!(selected.len(), 2);
                assert_eq!(selected[0].range, 0..1);
                assert_eq!(selected[1].range, 1..2);
            }
        }
    }
    #[test]
    fn illegal_endpoint_empty_ranges_do_not_shift_the_other_role() {
        for owner in owners() {
            for effect in variants(owner) {
                for first_illegal in [true, false] {
                    let spec = ChooseSpec::Target(Box::new(ChooseSpec::creature()));
                    let ranges = if first_illegal {
                        [0..0, 0..1]
                    } else {
                        [0..1, 1..1]
                    };
                    let assignments = vec![
                        TargetAssignment {
                            spec: spec.clone(),
                            range: ranges[0].clone(),
                        },
                        TargetAssignment {
                            spec,
                            range: ranges[1].clone(),
                        },
                    ];
                    let mut cursor = 0;
                    let selected = bind(&effect, &mut Vec::new(), &assignments, &mut cursor);
                    assert_eq!(cursor, 2);
                    assert_eq!(selected.len(), 2);
                    assert_eq!(selected[0].range, ranges[0]);
                    assert_eq!(selected[1].range, ranges[1]);
                }
            }
        }
    }
    #[test]
    fn synthetic_endpoint_is_borrowed_once_after_unrelated_declaration() {
        for owner in owners() {
            for effect in variants(owner) {
                let endpoint = ChooseSpec::Target(Box::new(ChooseSpec::creature()));
                let unrelated = ChooseSpec::Player(PlayerFilter::Any);
                let assignments = vec![
                    TargetAssignment {
                        spec: unrelated.clone(),
                        range: 0..1,
                    },
                    TargetAssignment {
                        spec: endpoint.clone(),
                        range: 1..2,
                    },
                    TargetAssignment {
                        spec: endpoint.clone(),
                        range: 2..3,
                    },
                    TargetAssignment {
                        spec: endpoint.clone(),
                        range: 3..4,
                    },
                    TargetAssignment {
                        spec: endpoint.clone(),
                        range: 4..5,
                    },
                ];
                let mut declared = Vec::new();
                let mut cursor = 0;
                assert_eq!(
                    bind(
                        &Effect::new(TargetOnlyEffect::new(unrelated)),
                        &mut declared,
                        &assignments,
                        &mut cursor
                    )
                    .len(),
                    1
                );
                assert_eq!(
                    bind(
                        &Effect::new(TargetOnlyEffect::new(endpoint)),
                        &mut declared,
                        &assignments,
                        &mut cursor
                    )
                    .len(),
                    1
                );
                let selected = bind(&effect, &mut declared, &assignments, &mut cursor);
                assert_eq!(cursor, 3);
                assert_eq!(selected.len(), 2);
                assert_eq!(selected[0].range, 1..2);
                assert_eq!(selected[1].range, 2..3);
                let next = bind(&effect, &mut declared, &assignments, &mut cursor);
                assert_eq!(cursor, 5);
                assert_eq!(next.len(), 2);
                assert_eq!(next[0].range, 3..4);
                assert_eq!(next[1].range, 4..5);
            }
        }
    }
}

#[cfg(test)]
mod incomplete_capture_terminal_root_tests {
    use super::*;

    fn missing_capture(game: &GameState, source: ObjectId) -> crate::effects::ExecutionError {
        ObjectSnapshot::try_from_object_with_known_characteristics(
            game.object(source).unwrap(), game, None,
        ).unwrap_err()
    }

    // Authored only: an empty program cannot turn a failed legacy capture into success.
    #[test]
    fn empty_program_root_propagates_preceding_capture_failure() {
        let mut game = crate::tests::test_helpers::setup_two_player_game();
        let player = PlayerId::from_index(0);
        let card = crate::card::CardBuilder::new(crate::ids::CardId::new(), "Capture source")
            .card_types(vec![crate::types::CardType::Artifact]).build();
        let source = game.create_object_from_card(&card, player, Zone::Battlefield);
        let (outer, meter) = game.begin_token_resource_scope();
        game.record_token_resource_failure(&missing_capture(&game, source));
        let mut dm = crate::decision::SelectFirstDecisionMaker;
        let mut ctx = ExecutionContext::new(source, player, &mut dm);
        ctx.x_value = Some(17);
        let before = game.player(player).unwrap().life;
        let result = execute_resolution_program_with_trigger_matching_typed(
            &mut game, &mut ctx, player, source,
            &crate::resolution::ResolutionProgram::default(), None, &[], false,
        );
        assert!(matches!(result, Err(crate::effects::ExecutionError::ContinuousDiscovery(
            crate::static_ability_processor::StaticEffectDiscoveryError::UnavailableCharacteristics { object }
        )) if object == source));
        assert_eq!(ctx.x_value, Some(17));
        assert_eq!(game.player(player).unwrap().life, before);
        game.end_token_resource_scope(outer, &meter);
    }

    #[test]
    fn empty_ability_resolution_restores_stack_on_capture_failure() {
        let mut game = crate::tests::test_helpers::setup_two_player_game();
        let player = PlayerId::from_index(0);
        let card = crate::card::CardBuilder::new(crate::ids::CardId::new(), "Empty ability source")
            .card_types(vec![crate::types::CardType::Artifact]).build();
        let source = game.create_object_from_card(&card, player, Zone::Battlefield);
        game.push_to_stack(StackEntry::ability(source, player, crate::resolution::ResolutionProgram::default()));
        let target_id = game.stack.last().unwrap().target_id();
        let (outer, meter) = game.begin_token_resource_scope();
        game.record_token_resource_failure(&missing_capture(&game, source));
        let mut dm = crate::decision::SelectFirstDecisionMaker;
        let result = resolve_stack_entry_with(&mut game, &mut dm);
        assert!(matches!(result, Err(GameLoopError::ExecutionFailed(
            crate::effects::ExecutionError::ContinuousDiscovery(
                crate::static_ability_processor::StaticEffectDiscoveryError::UnavailableCharacteristics { object }
            )
        )) if object == source));
        assert_eq!(game.stack.len(), 1);
        assert_eq!(game.stack.last().unwrap().target_id(), target_id);
        assert_eq!(game.object(source).unwrap().zone, Zone::Battlefield);
        game.end_token_resource_scope(outer, &meter);
    }
}

#[cfg(test)]
mod announced_target_slot_fizzle_tests {
    use super::*;

    #[test]
    fn all_illegal_targets_fizzle_before_any_untargeted_slot_rider() {
        let mut game = GameState::new(vec!["Alice".into(), "Bob".into()], 20);
        let alice = game.players[0].id;
        let card = crate::card::CardBuilder::new(crate::ids::CardId::new(), "Artifact")
            .card_types(vec![crate::types::CardType::Artifact]).build();
        let source = game.create_object_from_card(&card, alice, Zone::Battlefield);
        let doomed = game.create_object_from_card(&card, alice, Zone::Battlefield);
        let spec = crate::target::ChooseSpec::target(crate::target::ChooseSpec::Object(
            crate::target::ObjectFilter::artifact(),
        ));
        let group = crate::effects::ForEachAnnouncedTargetSlotEffect {
            target_spec: spec.clone(),
            start: crate::effect::Value::Fixed(0),
            count: crate::effect::Value::Fixed(1),
            effects: vec![crate::effect::Effect::gain_life(1)],
        };
        game.push_to_stack(StackEntry::ability(source, alice, vec![
            crate::effect::Effect::new(crate::effects::TargetOnlyEffect::new(spec.clone())),
            crate::effect::Effect::new(group),
        ]).with_targets(vec![crate::game_state::Target::Object(doomed)])
          .with_target_assignments(vec![crate::game_state::TargetAssignment {
              spec, range: 0..1,
          }]));
        game.move_object(doomed, Zone::Graveyard, crate::events::cause::EventCause::effect())
            .expect("target leaves battlefield");
        let mut decisions = crate::decision::SelectFirstDecisionMaker;
        resolve_stack_entry_with(&mut game, &mut decisions).expect("fizzled ability resolves cleanly").expect_complete();
        assert_eq!(game.player(alice).unwrap().life, 20);
        assert!(game.stack.is_empty());
    }
}
