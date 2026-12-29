//! Runtime orchestration for `ChooseModeEffect`.

use crate::ability::AbilityKind;
use crate::decisions::{ModesSpec, make_decision, specs::ModeOption};
use crate::effect::{EffectMode, EffectOutcome, ExecutionFact};
use crate::effects::helpers::resolve_value;
use crate::effects::{ExecutionContext, ExecutionError, rebase_target_scope};
use crate::game_state::GameState;
use crate::game_state::TargetAssignment;
use crate::ids::{ObjectId, PlayerId};
use crate::targeting::compute_legal_targets;

use super::choose_mode::ChooseModeEffect;

fn check_mode_legal(
    game: &GameState,
    mode: &EffectMode,
    controller: PlayerId,
    source: ObjectId,
) -> bool {
    for effect in &mode.effects {
        if let Some(profile) = effect.target_selection_profile() {
            if !crate::game_loop::requires_target_selection(profile.spec) {
                continue;
            }
            let legal_targets = compute_legal_targets(game, profile.spec, controller, Some(source));
            // If effect requires targets (min > 0) and none exist, mode is illegal.
            if legal_targets.len() < profile.min_targets {
                return false;
            }
        }
    }
    true
}

fn related_object_ids_for_mode(
    game: &GameState,
    mode: &EffectMode,
    ctx: &ExecutionContext,
) -> Option<Vec<ObjectId>> {
    // An option that selects one captured group must show that group, rather
    // than unioning it with the complementary cleanup performed afterward.
    // These are typed input domains; labels never determine the preview.
    if let Some(first) = mode.effects.first() {
        let mut first = first;
        while let Some(child) = first.0.transparent_child_effect() { first = child; }
        if let Some(moved) = first.downcast_ref::<crate::effects::MoveToZoneEffect>()
            && let Some((chosen, _)) = moved.tagged_destinations.first()
            && let crate::target::ChooseSpec::All(filter) = moved.target.base()
        {
            let filter = filter.clone().match_tagged(chosen.clone(), crate::target::TaggedOpbjectRelation::SameObjectId);
            return crate::effects::helpers::preview_object_ids_for_choose_spec(
                game, &crate::target::ChooseSpec::All(filter), ctx,
            );
        }
        if let Some(chosen) = first.downcast_ref::<crate::effects::ChooseObjectsEffect>()
            && !chosen.is_search
            && chosen.filter.tagged_constraints.iter().any(|constraint|
                constraint.relation == crate::target::TaggedOpbjectRelation::SameObjectId)
        {
            return crate::effects::helpers::preview_object_ids_for_choose_spec(
                game, &crate::target::ChooseSpec::All(chosen.filter.clone()), ctx,
            );
        }
    }
    let mut saw_preview = false;
    let mut ids = Vec::new();

    for effect in &mode.effects {
        let Some(mut effect_ids) = effect.0.related_object_ids_for_decision(game, ctx) else {
            continue;
        };
        saw_preview = true;
        ids.append(&mut effect_ids);
    }

    // An unresolved action preview (for example, sacrifice a land selected
    // later) is not an empty pile. Explicit captured groups return above and
    // retain Some([]), which really does mean an empty group.
    if !saw_preview || ids.is_empty() {
        return None;
    }

    ids.sort();
    ids.dedup();
    Some(ids)
}

/// The index on `source` of the activated or triggered ability that holds
/// `choose_mode`. "Choose one that hasn't been chosen [this turn]" is tracked
/// per ability of the source.
fn find_source_modal_ability_index(
    game: &GameState,
    source: ObjectId,
    choose_mode: &ChooseModeEffect,
) -> Option<usize> {
    let source_object = game.object(source)?;
    let mut exact_indices = Vec::new();
    let mut fallback_indices = Vec::new();

    for (idx, ability) in source_object.abilities.iter().enumerate() {
        let effects: Vec<&crate::effect::Effect> = match &ability.kind {
            AbilityKind::Activated(activated) => activated.effects.all_effects(),
            AbilityKind::Triggered(triggered) => triggered.effects.all_effects(),
            _ => continue,
        };

        let mut has_disallow_choose_mode = false;
        let mut has_exact_choose_mode = false;
        for effect in effects {
            if let Some(candidate) = effect.downcast_ref::<ChooseModeEffect>() {
                if candidate.disallow_previously_chosen_modes {
                    has_disallow_choose_mode = true;
                }
                if candidate == choose_mode {
                    has_exact_choose_mode = true;
                }
            }
        }

        if has_exact_choose_mode {
            exact_indices.push(idx);
        }
        if has_disallow_choose_mode {
            fallback_indices.push(idx);
        }
    }

    if exact_indices.len() == 1 {
        return exact_indices.first().copied();
    }
    if exact_indices.is_empty() && fallback_indices.len() == 1 {
        return fallback_indices.first().copied();
    }
    None
}

/// For an ability whose modes can't repeat earlier choices ("choose one that
/// hasn't been chosen [this turn]"): its index on `source` and whether the
/// restriction resets each turn.
pub(crate) fn previously_chosen_mode_restriction<'a>(
    game: &GameState,
    source: ObjectId,
    effects: impl IntoIterator<Item = &'a crate::effect::Effect>,
) -> Option<(usize, bool)> {
    let choose_mode = effects.into_iter().find_map(|effect| {
        effect
            .downcast_ref::<ChooseModeEffect>()
            .filter(|choose_mode| choose_mode.disallow_previously_chosen_modes)
    })?;
    let ability_index = find_source_modal_ability_index(game, source, choose_mode)?;
    Some((
        ability_index,
        choose_mode.disallow_previously_chosen_modes_this_turn,
    ))
}

/// Whether mode `mode_idx` was already chosen for a restricted modal ability
/// (see [`previously_chosen_mode_restriction`]), so it can't be chosen again.
pub(crate) fn restricted_mode_was_chosen(
    game: &GameState,
    source: ObjectId,
    restriction: Option<(usize, bool)>,
    mode_idx: usize,
) -> bool {
    restriction.is_some_and(|(ability_index, this_turn)| {
        game.ability_mode_was_chosen(source, ability_index, mode_idx, this_turn)
    })
}

fn mode_point_cost(effect: &ChooseModeEffect, mode_idx: usize) -> usize {
    effect
        .mode_point_costs
        .get(mode_idx)
        .copied()
        .unwrap_or(1)
        .max(1) as usize
}

fn selected_mode_point_total(effect: &ChooseModeEffect, mode_indices: &[usize]) -> usize {
    mode_indices
        .iter()
        .map(|idx| mode_point_cost(effect, *idx))
        .sum()
}

fn active_target_assignments_for_inner_effect(
    effect: &crate::effect::Effect,
    ctx: &ExecutionContext,
    consumed_modal_selection: &mut bool,
    assignments: &[TargetAssignment],
    cursor: &mut usize,
) -> Vec<TargetAssignment> {
    // CR 608.2b: an illegal target still occupies its declaration. Counting
    // candidates in the current game drops a mode's slot when the last
    // legal creature leaves, shifting every subsequent mode's assignments.
    let count = crate::game_loop::count_target_selection_slots_for_isolated_effect(
        effect,
        ctx.chosen_modes.as_deref(),
        consumed_modal_selection,
    );
    let start = *cursor;
    let end = start.saturating_add(count).min(assignments.len());
    *cursor = end;
    assignments[start..end].to_vec()
}

/// For the counters-else-token keyword actions (`ChooseModeEffect::endure`:
/// endure CR 701.63a, fabricate CR 702.123a): mode 0 puts +1/+1 counters on
/// the permanent and mode 1 creates the token(s). Returns the token mode when
/// that permanent is no longer on the battlefield or can't have counters put
/// on it, so the counters can't be put on it.
fn endure_token_mode_when_permanent_is_gone(
    effect: &ChooseModeEffect,
    game: &GameState,
    ctx: &ExecutionContext,
) -> Option<usize> {
    if !effect.endure || effect.modes.len() != 2 {
        return None;
    }
    let put = effect.modes[0]
        .effects
        .iter()
        .find_map(|effect| effect.downcast_ref::<crate::effects::PutCountersEffect>())?;
    let on_battlefield = |id: crate::ids::ObjectId| {
        game.object(id)
            .is_some_and(|object| object.zone == crate::zone::Zone::Battlefield)
            && game.can_have_counter_type_placed(id, put.counter_type)
    };
    let gone = if matches!(put.target.base(), crate::target::ChooseSpec::Source) {
        !on_battlefield(ctx.source)
    } else {
        match crate::effects::helpers::resolve_objects_from_spec(game, &put.target, ctx) {
            Ok(objects) => !objects.into_iter().any(on_battlefield),
            Err(ExecutionError::InvalidTarget | ExecutionError::TagNotFound(_)) => true,
            Err(_) => false,
        }
    };
    gone.then_some(1)
}

pub(crate) fn run_choose_mode(
    effect: &ChooseModeEffect,
    game: &mut GameState,
    ctx: &mut ExecutionContext,
) -> Result<EffectOutcome, ExecutionError> {
    run_choose_mode_with_outputs(
        effect,
        game,
        ctx,
        crate::effects::EffectExecutionPurpose::Action,
    )
    .map(crate::effects::CompletedEffectOutputs::into_outcome)
}

pub(crate) fn run_choose_mode_with_outputs(
    effect: &ChooseModeEffect,
    game: &mut GameState,
    ctx: &mut ExecutionContext,
    purpose: crate::effects::EffectExecutionPurpose,
) -> Result<crate::effects::CompletedEffectOutputs, ExecutionError> {
    if effect.has_resolution_mana_costs() {
        return super::execute_optional_transaction(game, ctx, |game, ctx| {
            let Some(program) = select_mode_program(effect, game, ctx, purpose)? else { return Ok(None); };
            let indices = match &program {
                SelectedModeProgram::NoAction => &[][..],
                SelectedModeProgram::Actions { chosen_indices, .. } => chosen_indices.as_slice(),
            };
            let mut cost = crate::mana::ManaCost::new();
            for &index in indices {
                let mode_cost = effect.mode_additional_mana_costs.get(index).ok_or_else(||
                    ExecutionError::IncompleteEvidence("selected mode lacks its required mana cost".into()))?;
                cost = crate::decision::add_mana_cost(&cost, mode_cost);
            }
            let mut children = Vec::new();
            if !indices.is_empty() {
                let prior_reason = ctx.mana.payment_reason.replace(crate::costs::PaymentReason::Effect);
                let payment = crate::effects::EffectExecutor::execute_with_outputs(
                    &crate::effects::PayManaEffect::new(cost, crate::target::ChooseSpec::Player(crate::target::PlayerFilter::You)), game, ctx);
                ctx.mana.payment_reason = prior_reason;
                let payment = payment?;
                if ctx.decision_maker.awaiting_choice() || !payment.outcome.status.is_success() {
                    return Ok(None);
                }
                children.push(payment);
            }
            let actions = execute_selected_mode_program_with_outputs(effect, program, game, ctx, purpose)?;
            children.push(actions);
            Ok(Some(crate::effects::CompletedEffectOutputs::from_children(children, EffectOutcome::aggregate)))
        }).map(|outputs| outputs.unwrap_or_else(||
            crate::effects::CompletedEffectOutputs::aggregate_only(EffectOutcome::impossible())));
    }
    super::execute_transaction(
        game,
        ctx,
        || crate::effects::CompletedEffectOutputs::aggregate_only(EffectOutcome::count(0)),
        |game, ctx| execute_chosen_modes_with_outputs(effect, game, ctx, purpose),
    )
}

fn completed_modal_outputs(
    children: Vec<crate::effects::CompletedEffectOutputs>,
    chosen_indices: Vec<usize>,
) -> crate::effects::CompletedEffectOutputs {
    let outputs =
        crate::effects::CompletedEffectOutputs::from_children(children, EffectOutcome::aggregate);
    let outcome = outputs
        .outcome
        .clone()
        .with_execution_fact(ExecutionFact::ChosenOptions(chosen_indices));
    outputs.project_aggregate(outcome)
}

/// Captured modal decisions, before any selected child action executes.
/// A pending decision has no plan. NoAction is a completed empty recipient
/// instruction; Actions retains authored order and the existing target policy.
#[derive(Debug)]
pub(super) enum SelectedModeProgram {
    NoAction,
    Actions {
        dilemma_player: Option<PlayerId>,
        /// The player whose modes the game chose at random (CR 700.2), for
        /// "whenever you choose one or more modes at random".
        random_mode_player: Option<PlayerId>,
        chosen_indices: Vec<usize>,
        include_common_prefix: bool,
        use_target_scopes: bool,
    },
}

/// Own modal range/legality/random choice and genuine mode-history recording.
/// Preparation adapters can retain this plan without replaying those decisions
/// or executing common prefixes, selected actions, or replacement additions.
pub(super) fn select_mode_program(
    effect: &ChooseModeEffect,
    game: &mut GameState,
    ctx: &mut ExecutionContext,
    purpose: crate::effects::EffectExecutionPurpose,
) -> Result<Option<SelectedModeProgram>, ExecutionError> {
    // A resolving counter-kind choice has no decision to make when its shared
    // recipient was omitted. Casting-time modes still follow the normal path.
    if effect.chooser.is_some() && effect.common_prefix_effects.is_empty() {
        let placements = effect
            .modes
            .iter()
            .map(|mode| {
                let [placement] = mode.effects.as_slice() else {
                    return None;
                };
                placement.downcast_ref::<crate::effects::PutCountersEffect>()
            })
            .collect::<Option<Vec<_>>>();
        if let Some(placements) = placements
            && let Some(first) = placements.first()
            && (first.target.is_target()
                || matches!(first.target.base(), crate::target::ChooseSpec::Tagged(_)))
            && placements
                .iter()
                .all(|placement| placement.target == first.target)
            && match crate::effects::helpers::resolve_objects_from_spec(game, &first.target, ctx) {
                Ok(objects) => objects.is_empty(),
                Err(ExecutionError::InvalidTarget | ExecutionError::TagNotFound(_)) => true,
                Err(_) => false,
            }
        {
            return Ok(Some(SelectedModeProgram::NoAction));
        }
    }
    // CR 701.63a endure: "create an N/N Spirit token unless they put N +1/+1
    // counters on that permanent." Once the permanent has left the battlefield
    // the counters can't be put on it, so the token is created regardless of
    // the choice.
    if let Some(token_mode) = endure_token_mode_when_permanent_is_gone(effect, game, ctx) {
        return Ok(Some(SelectedModeProgram::Actions {
            dilemma_player: None,
            random_mode_player: None,
            chosen_indices: vec![token_mode],
            include_common_prefix: false,
            use_target_scopes: false,
        }));
    }
    let chooser = effect
        .chooser
        .as_ref()
        .map(|filter| crate::effects::helpers::resolve_player_filter_as_chooser(game, filter, ctx))
        .transpose()?
        .unwrap_or(ctx.controller);
    let mut max_modes = resolve_value(game, &effect.choose_count, ctx)?.max(0) as usize;
    let mut min_modes = resolve_value(game, &effect.min_choose_count, ctx)?.max(0) as usize;
    if !effect.endure && ctx.optional_costs_paid.paid_to_choose_all_modes() {
        max_modes = effect.modes.len();
        min_modes = effect.modes.len();
    } else if let Some(range) = effect.conditional_mode_range.as_ref()
        && ctx
            .optional_costs_paid
            .was_paid_label(range.required_optional_cost.clone())
    {
        max_modes = resolve_value(game, &range.max_modes, ctx)?.max(0) as usize;
        min_modes = resolve_value(game, &range.min_modes, ctx)?.max(0) as usize;
    }

    if effect.modes.is_empty() || max_modes == 0 {
        return Ok(Some(SelectedModeProgram::Actions {
            dilemma_player: None,
            random_mode_player: None,
            chosen_indices: Vec::new(),
            include_common_prefix: true,
            use_target_scopes: false,
        }));
    }

    let source_ability_index = if effect.disallow_previously_chosen_modes {
        find_source_modal_ability_index(game, ctx.source, effect)
    } else {
        None
    };
    // Modes announced as the ability was activated or put on the stack
    // (CR 602.2b, 603.3c) were checked and recorded then; they stay chosen
    // even though that choice now counts as "previously chosen".
    // A surrounding modal spell's choice does not select the branch
    // of an embedded endure instruction.
    let announced = if effect.endure || effect.chooser.is_some() || super::choose_mode::resolving_alternative(effect) {
        None
    } else {
        effect.announced_modes.as_ref().or(ctx.chosen_modes.as_ref()).cloned()
    };
    let modes_were_announced = announced.is_some();
    let mut payable_modes = vec![true; effect.modes.len()];
    // Entry choices are made before the permanent exists on the battlefield.
    // CR 608.2d and 614.12: a prohibited counter placement isn't a possible
    // alternative (e.g. riot). Check the prospective permanent, including its
    // own static abilities, rather than the spell that is still on the stack.
    if ctx.replacement.entry_counter_source == Some(ctx.source)
        && !modes_were_announced
        && min_modes == 1 && max_modes == 1
        && effect.common_prefix_effects.is_empty()
    {
        let mut preview = None;
        for (index, mode) in effect.modes.iter().enumerate() {
            let [action] = mode.effects.as_slice() else { continue };
            let Some(put) = action.downcast_ref::<crate::effects::PutCountersEffect>() else { continue };
            if !matches!(put.target, crate::target::ChooseSpec::Source)
                || !matches!(put.amount, crate::effect::Value::Fixed(n) if n > 0)
            {
                continue;
            }
            if preview.is_none() {
                let from = game.object(ctx.source)
                    .ok_or(ExecutionError::ObjectNotFound(ctx.source))?.zone;
                let event = crate::events::EnterBattlefieldEvent::new(ctx.source, from);
                preview = ctx.replacement.entry_event.as_deref().unwrap_or(&event)
                    .try_prospective_game_state(game)
                    .map_err(ExecutionError::ContinuousDiscovery)?;
            }
            if let Some(prospective) = &preview {
                payable_modes[index] = prospective.can_have_counter_type_placed(ctx.source, put.counter_type);
            }
        }
        if !payable_modes.iter().any(|legal| *legal) {
            return Ok(Some(SelectedModeProgram::NoAction));
        }
    }
    if matches!(purpose, crate::effects::EffectExecutionPurpose::Payment) {
        let reason = ctx.mana.payment_reason.unwrap_or(crate::costs::PaymentReason::Effect);
        for (index, mode) in effect.modes.iter().enumerate() {
            let program = effect.common_prefix_effects.iter().chain(&mode.effects)
                .cloned().collect::<Vec<_>>();
            // A mode the cost model cannot represent ("Create a Treasure
            // token") has no feasibility answer, which is not a proven failure:
            // the payment runs transactionally and an actual failure rolls back.
            // A representable cost that the check rejects stays unselectable.
            let unrepresentable = program
                .iter()
                .cloned()
                .any(|effect| crate::costs::Cost::try_effect(effect).is_err());
            payable_modes[index] = match crate::costs::check_effect_cost_program(&program, game, ctx, reason) {
                Ok(()) => true,
                Err(crate::effects::CostValidationError::ExecutionFailed(error)) => return Err(error),
                Err(crate::effects::CostValidationError::Other(_)) if unrepresentable => true,
                Err(_) => false,
            };
        }
    }
    if effect.has_resolution_mana_costs() && !modes_were_announced {
        for index in 0..effect.modes.len() {
            let Some(cost) = effect.mode_additional_mana_costs.get(index) else { payable_modes[index] = false; continue; };
            let payment = crate::effect::Effect::new(crate::effects::PayManaEffect::new(
                cost.clone(), crate::target::ChooseSpec::Player(crate::target::PlayerFilter::You)));
            payable_modes[index] &= match crate::costs::check_effect_cost_program(
                &[payment], game, ctx, crate::costs::PaymentReason::Effect) {
                Ok(()) => true,
                Err(crate::effects::CostValidationError::ExecutionFailed(error)) => return Err(error),
                Err(_) => false,
            };
        }
    }
    // CR 608.2d: an impossible counter removal is not an option
    // when the alternatives are chosen as the instruction resolves.
    if super::choose_mode::resolving_alternative(effect) {
        for (index, mode) in effect.modes.iter().enumerate() {
            if let [child] = mode.effects.as_slice()
                && let Some(remove) = super::choose_mode::alternative_action(child).downcast_ref::<crate::effects::RemoveCountersEffect>()
            {
                let count = resolve_value(game, &remove.count, ctx)?.max(0) as u32;
                payable_modes[index] &= game.counter_count(ctx.source, remove.counter_type) >= count;
            }
        }
    }
    let is_mode_available = |mode_idx: usize| {
        mode_idx < effect.modes.len()
            && payable_modes[mode_idx]
            && !source_ability_index.is_some_and(|ability_index| {
                game.ability_mode_was_chosen(
                    ctx.source,
                    ability_index,
                    mode_idx,
                    effect.disallow_previously_chosen_modes_this_turn,
                )
            })
    };
    let is_mode_legal = |mode_idx: usize| {
        is_mode_available(mode_idx)
            && effect
                .modes
                .get(mode_idx)
                .is_some_and(|mode| check_mode_legal(game, mode, ctx.controller, ctx.source))
    };

    // Per MTG rule 601.2b, modes are chosen during casting (before targets).
    // Check if modes were pre-chosen during the casting process.
    let mut chose_at_random = false;
    let chosen_indices: Vec<usize> = if let Some(pre_chosen) = announced {
        pre_chosen
    } else if effect.random {
        chose_at_random = true;
        let mut randomized_modes: Vec<usize> = (0..effect.modes.len())
            .filter(|idx| is_mode_legal(*idx))
            .collect();
        let legal_mode_count = randomized_modes.len();
        // CR 700.2d: a repeatable mode can fill every choice.
        if legal_mode_count < min_modes && !(effect.allow_repeated_modes && legal_mode_count > 0) {
            return Err(ExecutionError::Impossible(
                "Not enough legal modes available".to_string(),
            ));
        }
        game.shuffle_slice(&mut randomized_modes);
        let mut selected = Vec::new();
        let mut point_total = 0usize;
        for idx in randomized_modes {
            let point_cost = mode_point_cost(effect, idx);
            if point_total.saturating_add(point_cost) > max_modes {
                continue;
            }
            selected.push(idx);
            point_total += point_cost;
            if point_total >= min_modes {
                break;
            }
        }
        selected
    } else {
        let mode_options: Vec<ModeOption> = effect
            .modes
            .iter()
            .enumerate()
            .map(|(i, mode)| {
                let option =
                    ModeOption::with_legality(i, effect.decision_label(i), is_mode_legal(i));
                if let Some(object_ids) = related_object_ids_for_mode(game, mode, ctx) {
                    option.with_related_objects(object_ids)
                } else {
                    option
                }
            })
            .collect();

        let legal_mode_count = mode_options.iter().filter(|m| m.legal).count();
        // CR 700.2d: a repeatable mode can fill every choice.
        if legal_mode_count < min_modes && !(effect.allow_repeated_modes && legal_mode_count > 0) {
            return Err(ExecutionError::Impossible(
                "Not enough legal modes available".to_string(),
            ));
        }

        let spec = ModesSpec::new(
            ctx.source,
            mode_options,
            min_modes,
            max_modes,
            effect.allow_repeated_modes,
            effect.mode_point_costs.clone(),
        );
        make_decision(
            game,
            &mut ctx.decision_maker,
            chooser,
            Some(ctx.source),
            spec,
        )
    };
    if ctx.decision_maker.awaiting_choice() {
        return Ok(None);
    }

    // Validate selected mode indices while preserving selection order.
    // Modes chosen while casting or putting the ability on the stack were
    // locked in then (CR 601.2b, 700.2); their target legality was checked at
    // announcement. At resolution a mode whose targets have all become
    // illegal still "resolves" and simply does nothing for those parts
    // (CR 608.2b), so only availability, repetition and point limits are
    // re-checked for pre-chosen modes.
    let mut valid_chosen_indices: Vec<usize> = Vec::new();
    let mut chosen_point_total = 0usize;
    for idx in chosen_indices {
        // Announced modes were checked when announced; a mode whose targets
        // are gone just does nothing (CR 608.2b), so only the index matters.
        let legal = if modes_were_announced {
            idx < effect.modes.len()
        } else {
            is_mode_legal(idx)
        };
        if !legal {
            return Err(ExecutionError::Impossible(
                "Selected mode is not legal".to_string(),
            ));
        }
        if !effect.allow_repeated_modes && valid_chosen_indices.contains(&idx) {
            return Err(ExecutionError::Impossible(
                "Selected mode cannot be repeated".to_string(),
            ));
        }
        let point_cost = mode_point_cost(effect, idx);
        if chosen_point_total.saturating_add(point_cost) > max_modes {
            return Err(ExecutionError::Impossible(
                "Selected modes exceed the modal point limit".to_string(),
            ));
        }
        valid_chosen_indices.push(idx);
        chosen_point_total = chosen_point_total.saturating_add(point_cost);
    }

    // CR 608.2c: chosen modes are followed in their printed order.
    valid_chosen_indices.sort_unstable();

    if selected_mode_point_total(effect, &valid_chosen_indices) < min_modes {
        return Err(ExecutionError::Impossible(
            "Not enough legal modes available".to_string(),
        ));
    }

    if let Some(ability_index) = source_ability_index.filter(|_| !modes_were_announced) {
        for &mode_idx in &valid_chosen_indices {
            game.record_ability_mode_choice(
                ctx.source,
                ability_index,
                mode_idx,
                effect.disallow_previously_chosen_modes_this_turn,
            );
        }
    }

    Ok(Some(SelectedModeProgram::Actions {
        dilemma_player: (effect.faces_dilemma && !modes_were_announced
            && !valid_chosen_indices.is_empty()).then_some(chooser),
        random_mode_player: (chose_at_random && !valid_chosen_indices.is_empty())
            .then_some(chooser),
        chosen_indices: valid_chosen_indices,
        include_common_prefix: true,
        use_target_scopes: true,
    }))
}

fn execute_chosen_modes_with_outputs(
    effect: &ChooseModeEffect,
    game: &mut GameState,
    ctx: &mut ExecutionContext,
    purpose: crate::effects::EffectExecutionPurpose,
) -> Result<crate::effects::CompletedEffectOutputs, ExecutionError> {
    let Some(program) = select_mode_program(effect, game, ctx, purpose)? else {
        return Ok(crate::effects::CompletedEffectOutputs::aggregate_only(
            EffectOutcome::count(0),
        ));
    };
    execute_selected_mode_program_with_outputs(effect, program, game, ctx, purpose)
}

/// Consume a selected program without replaying its decisions or history.
/// Target assignment cursors remain in execution, so a preceding child can
/// establish the bindings that the next child needs before its scope is read.
pub(super) fn execute_selected_mode_program_with_outputs(
    effect: &ChooseModeEffect,
    program: SelectedModeProgram,
    game: &mut GameState,
    ctx: &mut ExecutionContext,
    purpose: crate::effects::EffectExecutionPurpose,
) -> Result<crate::effects::CompletedEffectOutputs, ExecutionError> {
    super::action_program::execute_action_program_with_outputs(
        selected_mode_cursor(effect, program, ctx),
        game,
        ctx,
        purpose,
    )
}

struct ModalProgramChild {
    mode_range: Option<std::ops::Range<usize>>,
    group: usize,
    effect: crate::effect::Effect,
    label: Option<String>,
    identity: Vec<usize>,
}

struct SelectedModalCursor {
    children: Vec<ModalProgramChild>,
    effects: Vec<crate::effect::Effect>,
    next: usize,
    chosen_indices: Vec<usize>,
    no_action: bool,
    use_target_scopes: bool,
    available_assignments: Vec<TargetAssignment>,
    assignment_cursor: usize,
    consumed_modal_selection: bool,
    active_group: Option<usize>,
    active_scope: Option<(Vec<crate::effects::ResolvedTarget>, Vec<TargetAssignment>)>,
    mode_source: Option<ObjectId>,
    outputs: Vec<crate::effects::CompletedEffectOutputs>,
    unit_ends: Vec<usize>,
}
impl std::fmt::Debug for SelectedModalCursor {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SelectedModalCursor")
            .field("next", &self.next)
            .finish_non_exhaustive()
    }
}

pub(super) fn selected_mode_cursor(
    effect: &ChooseModeEffect,
    program: SelectedModeProgram,
    ctx: &ExecutionContext,
) -> Box<dyn crate::effects::ActionProgramCursor> {
    let mut children = Vec::new();
    let (chosen_indices, no_action, use_target_scopes) = match program {
        SelectedModeProgram::NoAction => (Vec::new(), true, false),
        SelectedModeProgram::Actions {
            dilemma_player,
            random_mode_player,
            chosen_indices,
            include_common_prefix,
            use_target_scopes,
        } => {
            if let Some(player) = random_mode_player {
                children.push(ModalProgramChild {
                    mode_range: None,
                    group: 0,
                    effect: crate::effect::Effect::new(
                        super::emit_keyword_action::PublishKeywordActionCompletion(
                            crate::triggers::TriggerEvent::new_with_provenance(
                                crate::events::KeywordActionEvent::new(
                                    crate::events::KeywordActionKind::ChooseModesAtRandom,
                                    player, ctx.source, chosen_indices.len() as u32,
                                ), ctx.provenance,
                            ),
                        ),
                    ),
                    label: None,
                    identity: vec![3],
                });
            }
            if let Some(player) = dilemma_player {
                children.push(ModalProgramChild {
                    mode_range: None,
                    group: 0,
                    effect: crate::effect::Effect::new(
                        super::emit_keyword_action::PublishKeywordActionCompletion(
                            crate::triggers::TriggerEvent::new_with_provenance(
                                crate::events::KeywordActionEvent::new(
                                    crate::events::KeywordActionKind::FaceDilemma,
                                    player, ctx.source, 1,
                                ), ctx.provenance,
                            ),
                        ),
                    ),
                    label: None,
                    identity: vec![2],
                });
            }
            if include_common_prefix {
                for (index, child) in effect.common_prefix_effects.iter().enumerate() {
                    children.push(ModalProgramChild {
                        mode_range: None,
                        group: 0,
                        effect: child.clone(),
                        label: None,
                        identity: vec![0, index],
                    });
                }
            }
            for (occurrence, &mode_index) in chosen_indices.iter().enumerate() {
                if let Some(mode) = effect.modes.get(mode_index) {
                    let range = children.len()..children.len() + mode.effects.len();
                    for (index, child) in mode.effects.iter().enumerate() {
                        children.push(ModalProgramChild {
                            mode_range: Some(range.clone()),
                            group: occurrence + 1,
                            effect: child.clone(),
                            label: Some(mode.source_text.clone()),
                            identity: vec![1, occurrence, mode_index, index],
                        });
                    }
                }
            }
            (chosen_indices, false, use_target_scopes)
        }
    };
    let effects = children
        .iter()
        .map(|child| child.effect.clone())
        .collect::<Vec<_>>();
    let unit_ends = super::action_units::partition_action_units(
        &effects,
        |_| None,
        |left, right| children[left].group == children[right].group,
    )
    .into_iter()
    .filter_map(|unit| unit.last().copied())
    .collect();
    Box::new(SelectedModalCursor {
        children,
        effects,
        next: 0,
        chosen_indices,
        no_action,
        use_target_scopes,
        available_assignments: ctx.target_assignments.clone(),
        assignment_cursor: 0,
        consumed_modal_selection: false,
        active_group: None,
        active_scope: None,
        mode_source: None,
        outputs: Vec::new(),
        unit_ends,
    })
}

impl crate::effects::ActionProgramCursor for SelectedModalCursor {
    fn finish_stopped(self: Box<Self>, _game: &mut GameState, _ctx: &mut ExecutionContext)
        -> Result<crate::effects::ProgramCompletion, ExecutionError> {
        self.finish()
    }
    fn next_action(
        &mut self,
        game: &mut GameState,
        ctx: &mut ExecutionContext,
    ) -> Result<Option<crate::effects::ProgramAction>, ExecutionError> {
        let Some(child) = self.children.get(self.next) else {
            return Ok(None);
        };
        // CR 608.2c, 603.6a: complete observation of the preceding
        // mode before a later mode can add or remove trigger sources.
        if self.active_group.is_some_and(|group| group != child.group) {
            crate::effects::match_triggers_at_instruction_boundary(
                game,
                ctx,
                Some(&child.effect),
                self.outputs.iter().flat_map(|output| output.outcome.events.iter()),
            )?;
            if ctx.decision_maker.awaiting_choice() {
                return Ok(None);
            }
        }
        if self.active_group != Some(child.group) {
            // CR 700.2d. Each occurrence makes its own choices. Discard
            // only the tags this mode will bind again, retaining choices
            // from a shared prefix or a different mode.
            if let Some(occurrence) = child.group.checked_sub(1)
                && let Some(mode) = self.chosen_indices.get(occurrence)
                && self.chosen_indices[..occurrence].contains(mode)
                && let Some(range) = &child.mode_range
            {
                for mut action in &self.effects[range.clone()] {
                    while let Some(inner) = action.0.transparent_child_effect() {
                        action = inner;
                    }
                    if let Some(choice) = action.downcast_ref::<crate::effects::ChooseObjectsEffect>() {
                        ctx.clear_object_tag(choice.tag.as_str());
                    }
                }
            }
            self.active_group = Some(child.group);
            self.active_scope = None;
            self.mode_source = self.use_target_scopes.then_some(ctx.source);
        }
        if self.use_target_scopes {
            let assignment_start = self.assignment_cursor;
            let mut assignments = active_target_assignments_for_inner_effect(
                &child.effect,
                ctx,
                &mut self.consumed_modal_selection,
                &self.available_assignments,
                &mut self.assignment_cursor,
            );
            // "Target creature you control deals damage ... to target
            // creature" as a mode (Compel Brutality): the acting source keeps
            // its announced target contract, so the mode's earlier source
            // declaration stays in scope, exactly as for a nonmodal
            // instruction at stack resolution (CR 115.1, 608.2b).
            if crate::game_loop::effect_references_prior_object_targets(&child.effect) {
                let mut scoped = crate::game_loop::previous_object_target_assignments(
                    &ctx.targets,
                    &self.available_assignments,
                    assignment_start,
                );
                scoped.extend(assignments);
                assignments = scoped;
            }
            if !assignments.is_empty() {
                self.active_scope = Some(rebase_target_scope(&ctx.targets, &assignments));
            }
        }
        // A preceding look or pick can establish the pool for this mode.
        let active_choice = child.mode_range.as_ref().and_then(|range| {
            crate::runtime_display::effect_sentences::choices::active_choice(
                game, ctx, &self.effects[range.clone()], self.next - range.start, child.label.as_deref(),
            )
        });
        self.next += 1;
        Ok(Some(crate::effects::ProgramAction {
            native: None,
            effect: child.effect.clone(),
            scope: crate::effects::ProgramActionScope {
                targets: self.active_scope.clone(),
                active_choice,
                mode_label: self.mode_source.zip(child.label.clone()),
                ..Default::default()
            },
            identity: child.identity.clone(),
        }))
    }
    fn accept_action(
        &mut self,
        outputs: crate::effects::CompletedEffectOutputs,
    ) -> Result<(), ExecutionError> {
        self.outputs.push(outputs);
        Ok(())
    }
    fn ends_action_unit(&self) -> bool {
        self.next
            .checked_sub(1)
            .is_some_and(|index| self.unit_ends.contains(&index))
    }
    fn continues_past_illegal_targets(&self) -> bool {
        true
    }
    fn finish(self: Box<Self>) -> Result<crate::effects::ProgramCompletion, ExecutionError> {
        if self.no_action {
            return Ok(crate::effects::ProgramCompletion {
                outputs: crate::effects::CompletedEffectOutputs::aggregate_only(
                    EffectOutcome::resolved(),
                ),
                facts: Vec::new(),
            });
        }
        let facts = vec![ExecutionFact::ChosenOptions(self.chosen_indices.clone())];
        Ok(crate::effects::ProgramCompletion {
            outputs: completed_modal_outputs(self.outputs, self.chosen_indices),
            facts,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::decision::DecisionMaker;
    use crate::decisions::SelectOptionsContext;
    use crate::effect::{Effect, EffectMode, Value};
    use crate::effects::ChooseModeEffect;

    use crate::game_state::TargetAssignment;
    use crate::ids::CardId;
    use crate::target::{ChooseSpec, PlayerFilter};
    use crate::types::{CardType, Subtype};
    use crate::zone::Zone;

    fn setup_game() -> GameState {
        crate::tests::test_helpers::setup_two_player_game()
    }

    fn squirrel_token() -> crate::cards::CardDefinition {
        crate::cards::CardDefinitionBuilder::new(CardId::from_raw(6_100), "Squirrel")
            .token()
            .card_types(vec![CardType::Creature])
            .subtypes(vec![Subtype::Squirrel])
            .power_toughness(crate::card::PowerToughness::fixed(1, 1))
            .build()
    }

    #[derive(Default)]
    struct CapturingOptionsDecisionMaker {
        captured: Option<SelectOptionsContext>,
    }

    impl DecisionMaker for CapturingOptionsDecisionMaker {
        fn awaiting_choice(&self) -> bool {
            self.captured.is_some()
        }

        fn decide_options(&mut self, _game: &GameState, ctx: &SelectOptionsContext) -> Vec<usize> {
            self.captured = Some(ctx.clone());
            Vec::new()
        }
    }

    #[test]
    fn empty_action_previews_are_distinct_from_captured_empty_groups() {
        let mut game = setup_game();
        let alice = PlayerId::from_index(0);
        let source = game.new_object_id();
        let mut dm = CapturingOptionsDecisionMaker::default();
        let ctx = ExecutionContext::new(source, alice, &mut dm);
        let selection = |filter| Effect::new(crate::effects::ChooseObjectsEffect::new(
            filter, 1, PlayerFilter::You, "selected"));
        let action = EffectMode::new("Sacrifice a land", vec![selection(crate::filter::ObjectFilter::land())]);
        assert_eq!(related_object_ids_for_mode(&game, &action, &ctx), None);
        let captured = EffectMode::new("Choose pile", vec![selection(
            crate::filter::ObjectFilter::land().match_tagged("captured_pile",
                crate::target::TaggedOpbjectRelation::SameObjectId))]);
        assert_eq!(related_object_ids_for_mode(&game, &captured, &ctx), Some(Vec::new()));
    }

    #[test]
    fn modal_choices_quote_each_mode_and_restore_outer_context() {
        #[derive(Default)]
        struct Capture(Vec<String>);
        impl DecisionMaker for Capture {
            fn decide_boolean(&mut self, _game: &GameState, ctx: &crate::decisions::BooleanContext) -> bool {
                self.0.push(ctx.ui_hints.context_text.clone().expect("mode context"));
                false
            }
        }
        let mut game = setup_game();
        let alice = PlayerId::from_index(0);
        let source = game.new_object_id();
        game.replace_resolving_mode_context(Some((source, "Outer mode".into())));
        let mut dm = Capture::default();
        let mut ctx = ExecutionContext::new_default(source, alice)
            .with_chosen_modes(Some(vec![0, 1]))
            .with_decision_maker(&mut dm);
        let effect = ChooseModeEffect::new(vec![
            EffectMode::new("You may gain 1 life.", vec![Effect::may(vec![Effect::gain_life(1)])]),
            EffectMode::new("You may gain 2 life.", vec![Effect::may(vec![Effect::gain_life(2)])]),
        ], Value::Fixed(2), Value::Fixed(2), false);
        run_choose_mode(&effect, &mut game, &mut ctx).unwrap();
        assert_eq!(dm.0, vec!["You may gain 1 life.", "You may gain 2 life."]);
        assert_eq!(game.resolving_mode_context(source), Some("Outer mode"));
        let other_source = game.new_object_id();
        assert_eq!(game.resolving_mode_context(other_source), None);
    }

    #[test]
    fn choose_mode_records_selected_modes_in_execution_facts() {
        let mut game = setup_game();
        let alice = PlayerId::from_index(0);
        let source = game.new_object_id();
        let mut ctx = ExecutionContext::new_default(source, alice).with_chosen_modes(Some(vec![1]));

        let effect = ChooseModeEffect::choose_one(vec![
            EffectMode::new("Gain 1 life", vec![Effect::gain_life(1)]),
            EffectMode::new("Gain 2 life", vec![Effect::gain_life(2)]),
        ]);

        let result = run_choose_mode(&effect, &mut game, &mut ctx).expect("choose mode resolves");

        assert_eq!(result.value, crate::effect::OutcomeValue::Count(2));
        assert!(
            result
                .execution_facts()
                .contains(&ExecutionFact::ChosenOptions(vec![1]))
        );
        assert_eq!(game.player(alice).expect("alice").life, 22);
    }

    #[test]
    fn modal_common_prefix_executes_once_for_zero_one_or_multiple_selected_modes() {
        for chosen in [vec![], vec![0], vec![0, 1]] {
            let mut game = setup_game();
            let alice = PlayerId::from_index(0);
            let source = game.new_object_id();
            let mut ctx =
                ExecutionContext::new_default(source, alice).with_chosen_modes(Some(chosen));
            let effect = ChooseModeEffect::new(
                vec![
                    EffectMode::new("Gain 1 life", vec![Effect::gain_life(1)]),
                    EffectMode::new("Gain 2 life", vec![Effect::gain_life(2)]),
                ],
                Value::Fixed(0),
                Value::Fixed(2),
                false,
            )
            .with_common_prefix_effects(vec![Effect::gain_life(3)]);

            run_choose_mode(&effect, &mut game, &mut ctx).expect("modal choice resolves");
            let selected_life = match ctx.chosen_modes.as_deref().unwrap_or_default() {
                [] => 0,
                [0] => 1,
                [0, 1] => 3,
                other => panic!("unexpected fixture selection: {other:?}"),
            };
            assert_eq!(
                game.player(alice).expect("alice").life,
                23 + selected_life,
                "the shared action must resolve once for selection {:?}",
                ctx.chosen_modes
            );
        }
    }

    #[test]
    fn random_choose_mode_selects_legal_mode_without_prompting() {
        let mut game = setup_game();
        let alice = PlayerId::from_index(0);
        let source = game.new_object_id();
        let random_count_before = game.irreversible_random_count();
        let mut decisions = CapturingOptionsDecisionMaker::default();
        let mut ctx = ExecutionContext::new(source, alice, &mut decisions);

        let effect = ChooseModeEffect::choose_one(vec![
            EffectMode::new("Gain 1 life", vec![Effect::gain_life(1)]),
            EffectMode::new("Gain 2 life", vec![Effect::gain_life(2)]),
        ])
        .with_random_mode_choice();

        let result = run_choose_mode(&effect, &mut game, &mut ctx).expect("choose mode resolves");
        let chosen = result
            .execution_facts()
            .iter()
            .find_map(|fact| match fact {
                ExecutionFact::ChosenOptions(indices) => Some(indices.as_slice()),
                _ => None,
            })
            .expect("random modal choice should record the selected mode");

        assert_eq!(
            chosen.len(),
            1,
            "random choose-one should select exactly one mode"
        );
        assert!(
            !ctx.decision_maker.awaiting_choice(),
            "random modal choice should not prompt"
        );
        assert_eq!(
            game.irreversible_random_count(),
            random_count_before + 1,
            "random modal choice should consume deterministic game RNG"
        );
        assert!(
            matches!(game.player(alice).expect("alice").life, 21 | 22),
            "one of the random gain-life modes should resolve"
        );
    }

    #[test]
    fn choose_mode_scopes_targets_per_selected_mode() {
        let mut game = setup_game();
        let alice = PlayerId::from_index(0);
        let bob = PlayerId::from_index(1);
        let source = game.new_object_id();

        let creature_card =
            crate::card::CardBuilder::new(CardId::from_raw(6_000), "Marked Creature")
                .card_types(vec![CardType::Creature])
                .power_toughness(crate::card::PowerToughness::fixed(2, 2))
                .build();
        let creature = game.create_object_from_card(&creature_card, bob, Zone::Battlefield);
        let land_card = crate::card::CardBuilder::new(CardId::from_raw(6_001), "Marked Land")
            .card_types(vec![CardType::Land])
            .build();
        let land = game.create_object_from_card(&land_card, bob, Zone::Battlefield);

        let mut ctx = ExecutionContext::new_default(source, alice)
            .with_chosen_modes(Some(vec![0, 1]))
            .with_targets(vec![
                crate::effects::ResolvedTarget::Object(creature),
                crate::effects::ResolvedTarget::Object(land),
            ])
            .with_target_assignments(vec![
                TargetAssignment {
                    spec: ChooseSpec::target(ChooseSpec::creature()),
                    range: 0..1,
                },
                TargetAssignment {
                    spec: ChooseSpec::target(ChooseSpec::Object(
                        crate::filter::ObjectFilter::land(),
                    )),
                    range: 1..2,
                },
            ]);

        let effect = ChooseModeEffect::choose_exactly(
            2,
            vec![
                EffectMode::new(
                    "Destroy target creature",
                    vec![Effect::new(crate::effects::DestroyEffect::target(
                        ChooseSpec::creature(),
                    ))],
                ),
                EffectMode::new(
                    "Destroy target land",
                    vec![Effect::new(crate::effects::DestroyEffect::target(
                        ChooseSpec::Object(crate::filter::ObjectFilter::land()),
                    ))],
                ),
            ],
        );

        run_choose_mode(&effect, &mut game, &mut ctx).expect("choose mode resolves");

        assert!(!game.battlefield.contains(&creature));
        assert!(!game.battlefield.contains(&land));
    }

    #[test]
    fn common_suffix_return_modes_execute_against_their_own_targets() {
        let mut game = setup_game();
        let alice = PlayerId::from_index(0);
        let source = game.new_object_id();

        let artifact_card =
            crate::card::CardBuilder::new(CardId::from_raw(6_010), "Recovered Artifact")
                .card_types(vec![CardType::Artifact])
                .build();
        let artifact = game.create_object_from_card(&artifact_card, alice, Zone::Graveyard);
        let creature_card =
            crate::card::CardBuilder::new(CardId::from_raw(6_011), "Recovered Creature")
                .card_types(vec![CardType::Creature])
                .power_toughness(crate::card::PowerToughness::fixed(2, 2))
                .build();
        let creature = game.create_object_from_card(&creature_card, alice, Zone::Graveyard);

        let graveyard_target = |card_type| {
            ChooseSpec::target(ChooseSpec::Object(
                crate::filter::ObjectFilter::default()
                    .in_zone(Zone::Graveyard)
                    .owned_by(PlayerFilter::You)
                    .with_type(card_type),
            ))
        };
        let artifact_target = graveyard_target(CardType::Artifact);
        let creature_target = graveyard_target(CardType::Creature);
        let return_effect = |target| {
            Effect::new(
                crate::effects::ReturnFromGraveyardToHandEffect::new(target, false)
                    .with_graveyard_player_surface(PlayerFilter::You)
                    .with_destination_player_surface(PlayerFilter::You),
            )
        };

        let effect = ChooseModeEffect::choose_exactly(
            2,
            vec![
                EffectMode::new(
                    "Target artifact card.",
                    vec![return_effect(artifact_target.clone())],
                ),
                EffectMode::new(
                    "Target creature card.",
                    vec![return_effect(creature_target.clone())],
                ),
            ],
        )
        .with_common_suffix_effect_count(1);
        let mut ctx = ExecutionContext::new_default(source, alice)
            .with_chosen_modes(Some(vec![0, 1]))
            .with_targets(vec![
                crate::effects::ResolvedTarget::Object(artifact),
                crate::effects::ResolvedTarget::Object(creature),
            ])
            .with_target_assignments(vec![
                TargetAssignment {
                    spec: artifact_target,
                    range: 0..1,
                },
                TargetAssignment {
                    spec: creature_target,
                    range: 1..2,
                },
            ]);

        run_choose_mode(&effect, &mut game, &mut ctx).expect("common suffix modes resolve");

        assert!(game.player(alice).expect("alice").graveyard.is_empty());
        assert_eq!(game.player(alice).expect("alice").hand.len(), 2);
    }

    #[test]
    fn choose_mode_scopes_tagged_damage_target_after_bounce_mode() {
        let mut game = setup_game();
        let alice = PlayerId::from_index(0);
        let bob = PlayerId::from_index(1);
        let source = game.new_object_id();

        let bounce_card =
            crate::card::CardBuilder::new(CardId::from_raw(6_002), "Bounced Creature")
                .card_types(vec![CardType::Creature])
                .power_toughness(crate::card::PowerToughness::fixed(2, 4))
                .build();
        let bounced = game.create_object_from_card(&bounce_card, bob, Zone::Battlefield);
        let creature_card =
            crate::card::CardBuilder::new(CardId::from_raw(6_003), "Damaged Creature")
                .card_types(vec![CardType::Creature])
                .power_toughness(crate::card::PowerToughness::fixed(2, 2))
                .build();
        let creature = game.create_object_from_card(&creature_card, bob, Zone::Battlefield);

        let mut ctx = ExecutionContext::new_default(source, alice)
            .with_chosen_modes(Some(vec![0, 1]))
            .with_targets(vec![
                crate::effects::ResolvedTarget::Object(bounced),
                crate::effects::ResolvedTarget::Object(creature),
            ])
            .with_target_assignments(vec![
                TargetAssignment {
                    spec: ChooseSpec::target(ChooseSpec::creature()),
                    range: 0..1,
                },
                TargetAssignment {
                    spec: ChooseSpec::target(ChooseSpec::creature()),
                    range: 1..2,
                },
            ]);

        let effect = ChooseModeEffect::choose_exactly(
            2,
            vec![
                EffectMode::new(
                    "Return target creature",
                    vec![Effect::return_to_hand(
                        crate::filter::ObjectFilter::creature(),
                    )],
                ),
                EffectMode::new(
                    "Deal damage to target creature",
                    vec![Effect::deal_damage(2, ChooseSpec::creature()).tag("damaged_0")],
                ),
            ],
        );

        run_choose_mode(&effect, &mut game, &mut ctx).expect("choose mode resolves");

        assert!(!game.battlefield.contains(&bounced));
        assert_eq!(game.damage_on(creature), 2);
    }

    #[test]
    fn choose_mode_scopes_player_targets_for_filter_based_inner_effects() {
        let mut game = setup_game();
        let alice = PlayerId::from_index(0);
        let bob = PlayerId::from_index(1);
        let source = game.new_object_id();

        let token_count_before = game
            .battlefield
            .iter()
            .filter(|&&id| {
                game.object(id)
                    .is_some_and(|obj| game.controller_of(obj) == alice)
            })
            .count();

        let mut ctx = ExecutionContext::new_default(source, alice)
            .with_chosen_modes(Some(vec![0, 1]))
            .with_targets(vec![
                crate::effects::ResolvedTarget::Player(alice),
                crate::effects::ResolvedTarget::Player(bob),
            ])
            .with_target_assignments(vec![
                TargetAssignment {
                    spec: ChooseSpec::target_player(),
                    range: 0..1,
                },
                TargetAssignment {
                    spec: ChooseSpec::target_player(),
                    range: 1..2,
                },
            ]);

        let effect = ChooseModeEffect::choose_exactly(
            2,
            vec![
                EffectMode::new(
                    "Target player creates a Squirrel",
                    vec![Effect::create_tokens_player(
                        squirrel_token(),
                        1,
                        PlayerFilter::target_player(),
                    )],
                ),
                EffectMode::new(
                    "Target player gains 3 life",
                    vec![Effect::new(crate::effects::GainLifeEffect::target_player(
                        3,
                    ))],
                ),
            ],
        );

        run_choose_mode(&effect, &mut game, &mut ctx).expect("choose mode resolves");

        let token_count_after = game
            .battlefield
            .iter()
            .filter(|&&id| {
                game.object(id)
                    .is_some_and(|obj| game.controller_of(obj) == alice)
            })
            .count();

        assert_eq!(token_count_after, token_count_before + 1);
        assert_eq!(game.player(alice).expect("alice").life, 20);
        assert_eq!(game.player(bob).expect("bob").life, 23);
    }

    #[test]
    fn choose_mode_previews_related_objects_from_effect_target_spec() {
        let mut game = setup_game();
        let alice = PlayerId::from_index(0);
        let bob = PlayerId::from_index(1);
        let source = game.new_object_id();

        let creature_card =
            crate::card::CardBuilder::new(CardId::from_raw(6_002), "Mode Preview Creature")
                .card_types(vec![CardType::Creature])
                .power_toughness(crate::card::PowerToughness::fixed(2, 2))
                .build();
        let creature = game.create_object_from_card(&creature_card, bob, Zone::Battlefield);

        let effect = ChooseModeEffect::choose_one(vec![
            EffectMode::new(
                "Destroy target creature an opponent controls",
                vec![Effect::new(crate::effects::DestroyEffect::target(
                    ChooseSpec::Object(
                        crate::filter::ObjectFilter::creature()
                            .controlled_by(PlayerFilter::Opponent),
                    ),
                ))],
            ),
            EffectMode::new("Gain 3 life", vec![Effect::gain_life(3)]),
        ]);

        let mut decision_maker = CapturingOptionsDecisionMaker::default();
        {
            let mut ctx = ExecutionContext::new(source, alice, &mut decision_maker);
            let result =
                run_choose_mode(&effect, &mut game, &mut ctx).expect("choose mode prompts");
            assert_eq!(result.count_or_zero(), 0);
            assert!(ctx.decision_maker.awaiting_choice());
        }

        let captured = decision_maker.captured.expect("mode prompt captured");
        assert_eq!(
            captured.options[0].related_object_ids.as_deref(),
            Some([creature].as_slice())
        );
        assert_eq!(captured.options[1].related_object_ids, None);
    }
}

#[cfg(test)]
mod resolution_mode_payment_tests {
    use super::*;
    use crate::effect::{Effect, EffectMode, Value};
    use crate::mana::{ManaCost, ManaSymbol};
    fn effect() -> ChooseModeEffect {
        ChooseModeEffect::new(vec![
            EffectMode::new("Gain three", vec![Effect::gain_life(3)]),
            EffectMode::new("Gain seven", vec![Effect::gain_life(7)]),
        ], Value::Fixed(0), Value::Fixed(2), false).with_resolution_mana_costs(vec![
            ManaCost::from_symbols(vec![ManaSymbol::White]), ManaCost::from_symbols(vec![ManaSymbol::Blue]),
        ])
    }
    #[test]
    fn resolving_modes_pay_exact_combined_cost_before_any_selected_body() {
        for (selected, blue, life, remaining) in [
            (vec![], false, 20, 1), (vec![0], false, 23, 0),
            (vec![0,1], true, 30, 0), (vec![0,1], false, 20, 1),
        ] {
            let a=PlayerId(0); let mut game=GameState::new(vec!["A".into(),"B".into()],20);
            let source=game.new_object_id();
            game.player_mut(a).unwrap().mana_pool.add(ManaSymbol::White,1);
            if blue {game.player_mut(a).unwrap().mana_pool.add(ManaSymbol::Blue,1);}
            let mut ctx=ExecutionContext::new_default(source,a).with_chosen_modes(Some(selected));
            run_choose_mode(&effect(),&mut game,&mut ctx).unwrap();
            assert_eq!(game.player(a).unwrap().life,life);
            assert_eq!(game.player(a).unwrap().mana_pool.total(),remaining);
        }
    }
    #[test]
    fn prepaid_spree_modes_are_not_charged_again_during_resolution() {
        let a=PlayerId(0); let mut game=GameState::new(vec!["A".into(),"B".into()],20);
        let source=game.new_object_id();let mut ctx=ExecutionContext::new_default(source,a).with_chosen_modes(Some(vec![0]));
        let mut prepaid=effect();prepaid.spree=true;
        run_choose_mode(&prepaid,&mut game,&mut ctx).unwrap();
        assert_eq!(game.player(a).unwrap().life,23);
    }
    struct Cancel;
    impl crate::decision::DecisionMaker for Cancel {
        fn decide_mana_payment(&mut self,_:&GameState,_:&crate::decisions::context::ManaPaymentContext)->crate::mana_payment::ManaPaymentResponse {
            crate::mana_payment::ManaPaymentResponse::Cancel
        }
    }
    #[test]
    fn canceling_payment_keeps_mana_and_executes_no_mode_body() {
        let a=PlayerId(0);let mut game=GameState::new(vec!["A".into(),"B".into()],20);let source=game.new_object_id();
        game.player_mut(a).unwrap().mana_pool.add(ManaSymbol::White,1);
        let mut dm=Cancel;let mut ctx=ExecutionContext::new(source,a,&mut dm).with_chosen_modes(Some(vec![0]));
        let result=run_choose_mode(&effect(),&mut game,&mut ctx).unwrap();
        assert!(!result.status.is_success());assert_eq!(game.player(a).unwrap().life,20);assert_eq!(game.player(a).unwrap().mana_pool.total(),1);
    }
}

#[cfg(test)]
mod paid_modal_pending_payment_tests {
    use super::*;
    use crate::effect::{Effect,EffectMode,Value};
    use crate::mana::{ManaCost,ManaSymbol};
    struct ManualPayment {land:ObjectId,prompts:usize,suspend:bool,pending:bool}
    impl crate::decision::DecisionMaker for ManualPayment {
        fn awaiting_choice(&self)->bool{self.pending}
        fn decide_mana_payment(&mut self,game:&GameState,ctx:&crate::decisions::context::ManaPaymentContext)->crate::mana_payment::ManaPaymentResponse{
            self.prompts+=1;
            if self.prompts==1 {
                crate::mana_payment::ManaPaymentResponse::Activate{source:self.land,ability_index:0}
            } else {
                assert!(game.is_tapped(self.land),"suspend only after the manual mana activation completed");
                assert_eq!(game.player(PlayerId(0)).unwrap().mana_pool.white,1);
                if self.suspend {self.pending=true;crate::mana_payment::ManaPaymentResponse::Cancel}
                else {crate::mana_payment::ManaPaymentResponse::Confirm{plan_id:ctx.plan.id,request_hash:ctx.plan.request_hash}}
            }
        }
    }
    #[test]
    fn suspended_paid_modal_rolls_back_manual_mana_activation_then_replays_once() {
        let a=PlayerId(0);let mut game=GameState::new(vec!["A".into(),"B".into()],20);
        let card=crate::card::CardBuilder::new(crate::ids::CardId::new(),"Independent mana source")
            .card_types(vec![crate::CardType::Land]).build();
        let land=game.create_object_from_card(&card,a,crate::Zone::Battlefield);
        game.object_mut(land).unwrap().abilities_mut().push(crate::ability::Ability::mana(
            crate::cost::TotalCost::from_cost(crate::costs::Cost::tap()),vec![ManaSymbol::White]));
        game.take_pending_trigger_events();
        let effect=ChooseModeEffect::new(vec![EffectMode::new("Gain three",vec![Effect::gain_life(3)])],
            Value::Fixed(0),Value::Fixed(1),false).with_resolution_mana_costs(vec![ManaCost::from_symbols(vec![ManaSymbol::White])]);
        let mut suspended=ManualPayment{land,prompts:0,suspend:true,pending:false};
        {
            let mut ctx=ExecutionContext::new(land,a,&mut suspended).with_chosen_modes(Some(vec![0]));
            run_choose_mode(&effect,&mut game,&mut ctx).unwrap();
            assert_eq!(ctx.chosen_modes,Some(vec![0]));
        }
        assert_eq!(suspended.prompts,2);assert!(suspended.pending);
        assert!(!game.is_tapped(land));assert_eq!(game.player(a).unwrap().mana_pool.total(),0);
        assert_eq!(game.player(a).unwrap().life,20);assert!(game.take_pending_trigger_events().is_empty());
        let mut completed=ManualPayment{land,prompts:0,suspend:false,pending:false};
        let mut ctx=ExecutionContext::new(land,a,&mut completed).with_chosen_modes(Some(vec![0]));
        let result=run_choose_mode(&effect,&mut game,&mut ctx).unwrap();
        assert!(result.status.is_success());assert!(game.is_tapped(land));
        assert_eq!(game.player(a).unwrap().mana_pool.total(),0);assert_eq!(game.player(a).unwrap().life,23);
    }
}
