use super::*;
use crate::ability::ActivatedAbilityRuntimeExt as _;
use crate::perf::PerfTimer;
use crate::filter::ObjectFilterExt as _;

fn total_cost_contains_tap(cost: &crate::cost::TotalCost) -> bool {
    match cost.kind() {
        ironsmith_core::TotalCostKind::All(costs) => {
            costs.iter().any(crate::costs::Cost::requires_tap)
        }
        ironsmith_core::TotalCostKind::OneOf(branches) => {
            branches.iter().any(total_cost_contains_tap)
        }
    }
}

pub(super) fn stage_after_activation_announcements(pending: &PendingActivation) -> ActivationStage {
    super::priority_cast::activation_stage_after_announcements(pending)
}

/// Bind a validated flat selection to stable requirement positions, including
/// empty ranges. The offset accounts for earlier choosers on this stack entry.
pub fn build_target_assignments(
    requirements: &[TargetRequirement],
    targets: &[Target],
    offset: usize,
) -> Result<Vec<crate::game_state::TargetAssignment>, GameLoopError> {
    let requirement_contexts = requirements
        .iter()
        .map(
            |requirement| crate::decisions::context::TargetRequirementContext {
                description: requirement.description.clone(),
                legal_targets: requirement.legal_targets.clone(),
                legal_target_sets: requirement.legal_target_sets.clone(),
                aggregate_constraint: requirement.aggregate_constraint.clone(),
                min_targets: requirement.min_targets,
                max_targets: requirement.max_targets,
                additional_target_budget: requirement.additional_target_budget,
                distinct_player_group: requirement.distinct_player_group,
                shared_player_group: requirement.shared_player_group.clone(),
            },
        )
        .collect::<Vec<_>>();

    let Some(ranges) = crate::targeting::assigned_target_ranges(&requirement_contexts, targets)
    else {
        return Err(GameLoopError::ActionCancelled(
            "targets do not satisfy the stored targeting requirements".to_string(),
        ));
    };

    Ok(requirements
        .iter()
        .zip(ranges)
        .map(|(requirement, range)| crate::game_state::TargetAssignment {
            spec: requirement.spec.clone(),
            range: (offset + range.start)..(offset + range.end),
        })
        .collect())
}


// Bind target-relative participants when targets are announced, before any
// payment can change those objects' controllers.
fn retain_announced_target_controllers(
    game: &GameState,
    targets: &[Target],
    assignments: &[crate::game_state::TargetAssignment],
    retained: &mut std::collections::HashMap<crate::tag::TagKey, Vec<crate::snapshot::ObjectSnapshot>>,
) {
    for assignment in assignments {
        if !matches!(assignment.spec.base(), crate::target::ChooseSpec::Object(filter)
            if filter.target_controller_fixed_on_announcement) { continue; }
        for index in assignment.range.clone() {
            if let Some(Target::Object(id)) = targets.get(index)
                && let Some(object) = game.object(*id)
                && let Some(snapshot) = crate::snapshot::ObjectSnapshot::capture_for_execution(object, game)
            {
                retained.entry(crate::tag::TagKey::from(format!("__announced_target_controller_{index}__")))
                    .or_insert_with(|| vec![snapshot]);
            }
        }
    }
}

fn retain_announced_target_tags(
    game: &GameState,
    targets: &[Target],
    requirements: &[TargetRequirement],
    assignments: &[crate::game_state::TargetAssignment],
    retained: &mut std::collections::HashMap<crate::tag::TagKey, Vec<crate::snapshot::ObjectSnapshot>>,
) {
    for (requirement, assignment) in requirements.iter().zip(assignments) {
        if requirement.announcement_tags.is_empty() { continue; }
        let snapshots = assignment.range.clone().filter_map(|index| {
            let Target::Object(id) = targets.get(index)? else { return None; };
            game.object(*id).and_then(|object|
                crate::snapshot::ObjectSnapshot::capture_for_execution(object, game))
        }).collect::<Vec<_>>();
        for tag in &requirement.announcement_tags {
            retained.insert(tag.clone(), snapshots.clone());
        }
    }
}

#[cfg(feature = "serialization")]
use serde::Serialize;
use std::cell::RefCell;

#[derive(Debug, Clone, Default)]
#[cfg_attr(feature = "serialization", derive(Serialize))]
pub struct PriorityActionPerfMetrics {
    pub action_kind: String,
    pub priority_result: String,
    pub pass_priority_ms: f64,
    pub response_apply_ms: f64,
    pub advance_priority_ms: f64,
    pub resolve_stack_entry_ms: f64,
    pub reset_priority_ms: f64,
    pub total_ms: f64,
    pub nested_priority_advance: Option<crate::game_loop::PriorityAdvancePerfMetrics>,
}

thread_local! {
    static LAST_PRIORITY_ACTION_PERF: RefCell<Option<PriorityActionPerfMetrics>> = const { RefCell::new(None) };
}

pub(super) fn store_priority_action_perf(metrics: PriorityActionPerfMetrics) {
    LAST_PRIORITY_ACTION_PERF.with(|slot| {
        *slot.borrow_mut() = Some(metrics);
    });
}

pub fn last_priority_action_perf() -> Option<PriorityActionPerfMetrics> {
    LAST_PRIORITY_ACTION_PERF.with(|slot| slot.borrow().clone())
}

pub fn apply_priority_response_with_dm(
    game: &mut GameState,
    trigger_queue: &mut TriggerQueue,
    state: &mut PriorityLoopState,
    response: &PriorityResponse,
    decision_maker: &mut impl DecisionMaker,
) -> Result<GameProgress, GameLoopError> {
    DecisionCapture::new(decision_maker).step(|decision_maker| {
        use super::loop_shortcut::{CallSpec, RecordingDm, begin, finish};
        let scope = begin(game, state.has_pending_action(), CallSpec::Response(response));
        let mut recorder = RecordingDm::new(decision_maker, &scope);
        let result = if matches!(
            response,
            PriorityResponse::PriorityAction(LegalAction::ShortcutLoop)
        ) {
            super::loop_shortcut::execute(game, trigger_queue, state, &mut recorder)
        } else {
            apply_priority_response_unrecorded(game, trigger_queue, state, response, &mut recorder)
        };
        let awaiting = recorder.awaiting_choice();
        finish(game, trigger_queue, Some(state), scope, result, awaiting)
    })
}

fn apply_priority_response_unrecorded(
    game: &mut GameState,
    trigger_queue: &mut TriggerQueue,
    state: &mut PriorityLoopState,
    response: &PriorityResponse,
    decision_maker: &mut impl DecisionMaker,
) -> Result<GameProgress, GameLoopError> {
    if !decision_maker.awaiting_choice() {
        game.clear_pending_decision_controllers();
    }
    // Entry and activation can suspend inside replacement programs. Their
    // priority actor and loop bookkeeping are part of the same operation.
    let restore_on_pending = matches!(
        response,
        PriorityResponse::PriorityAction(
            LegalAction::PassPriority
                | LegalAction::PlayLand { .. }
                | LegalAction::PlayLandBackFace { .. }
                | LegalAction::ActivateManaAbility { .. }
                | LegalAction::ActivateAbility { .. }
        ) | PriorityResponse::NextCostChoice(_)
            | PriorityResponse::SacrificeTarget(_)
            | PriorityResponse::CardCostChoice(_)
    );
    let checkpoint = (game.clone(), trigger_queue.clone(), state.clone());
    let result =
        apply_priority_response_with_dm_inner(game, trigger_queue, state, response, decision_maker);
    // A replacement-order question before the candidate exists replays the
    // original cast action. Later casting stages retain their own PendingCast.
    let restore_on_pending=restore_on_pending || (matches!(response,
        PriorityResponse::PriorityAction(LegalAction::CastSpell{..}))
        && decision_maker.awaiting_choice() && state.pending_cast.is_none() && state.pending_method_selection.is_none());
    let incomplete = matches!(&result, Err(GameLoopError::ExecutionFailed(error))
        if error.is_incomplete_execution());
    if incomplete || (restore_on_pending && (result.is_err() || decision_maker.awaiting_choice())) {
        let (game_before, queue_before, state_before) = checkpoint;
        game.restore_execution_checkpoint(
            game_before,
            result.is_ok() && decision_maker.awaiting_choice(),
        );
        *trigger_queue = queue_before;
        *state = state_before;
        if restore_on_pending && decision_maker.awaiting_choice() && !incomplete {
            return Ok(GameProgress::Continue);
        }
    }
    result
}

/// Prepare one mana activation for its actual payer. Explicit payment state
/// keeps completed child activations outside an unfinished parent's replay.
/// Native progress carries a root only after this activation and its original
/// priority continuation succeed. Pending/error rollback never acknowledges it.
pub(super) struct ManaActivationProgress {
    pub(super) progress: GameProgress,
    pub(super) outputs: Option<crate::effects::CompletedEffectOutputs>,
}

impl ManaActivationProgress {
    fn without_outputs(progress: GameProgress) -> Self {
        Self {
            progress,
            outputs: None,
        }
    }
}

pub(super) fn begin_mana_ability_activation(
    game: &mut GameState,
    trigger_queue: &mut TriggerQueue,
    state: &mut PriorityLoopState,
    source: &ObjectId,
    ability_index: &usize,
    player: PlayerId,
    decision_maker: &mut impl DecisionMaker,
) -> Result<GameProgress, GameLoopError> {
    begin_mana_ability_activation_with_outputs(
        game,
        trigger_queue,
        state,
        source,
        ability_index,
        player,
        decision_maker,
    )
    .map(|completion| completion.progress)
}

pub(super) fn begin_mana_ability_activation_with_outputs(
    game: &mut GameState,
    trigger_queue: &mut TriggerQueue,
    state: &mut PriorityLoopState,
    source: &ObjectId,
    ability_index: &usize,
    player: PlayerId,
    decision_maker: &mut impl DecisionMaker,
) -> Result<ManaActivationProgress, GameLoopError> {
    let checkpoint = (game.clone(), trigger_queue.clone(), state.clone());
    let mut saved_root_checkpoint = false;
    let mut active_guard = None;
    let mut result = (|| -> Result<ManaActivationProgress, GameLoopError> {
        if game.object(*source).is_some()
            && let Some(ability) = game.current_ability(*source, *ability_index)
            && let AbilityKind::Activated(mana_ability) = &ability.kind
            && mana_ability.is_runtime_mana_ability(game, *source, player)
        {
            // A root mana announcement can be canceled before paying. Its
            // checkpoint must precede exhaust and visibility registration alike.
            if state.checkpoint.is_none() {
                state.save_checkpoint(game);
                saved_root_checkpoint = true;
            }
            let payment_reason = mana_ability.payment_reason(game, *source, player);
            let mana_to_add = mana_ability.mana_output.clone().unwrap_or_default();
            let effects_to_run = mana_ability.effects.clone();
            let mana_usage_restrictions = mana_ability.mana_usage_restrictions.clone();
            let mana_source_chosen_creature_type = game.chosen_creature_type(*source);
            let Some((cost, announced_x)) = crate::special_actions::prepare_mana_activation_cost(
                game,
                player,
                *source,
                *ability_index,
                mana_ability,
                decision_maker,
            )
            .map_err(|error| match error {
                crate::special_actions::ActionError::ExecutionFailure { error, .. } => {
                    GameLoopError::ExecutionFailed(error)
                }
                error => GameLoopError::InvalidState(format!("mana activation cost: {error}")),
            })?
            else {
                return Ok(ManaActivationProgress::without_outputs(
                    GameProgress::Continue,
                ));
            };
            let activation_cost_has_tap = cost.costs().iter().any(|cost| cost.requires_tap());
            let mana_production_provenance =
                crate::special_actions::mana_production_provenance_for_activation_cost(&cost);

            // Separate mana costs from other costs
            let mut mana_cost: Option<crate::mana::ManaCost> = None;
            let mut other_costs: Vec<crate::costs::Cost> = Vec::new();

            for c in cost.costs() {
                if let Some(mc) = c.processing_mode().mana_cost() {
                    mana_cost = Some(mc.clone());
                } else {
                    other_costs.push(c.clone());
                }
            }

            let mana_ability_provenance =
                game.provenance_graph_mut()
                    .alloc_root(ProvenanceNodeKind::EffectExecution {
                        source: *source,
                        controller: player,
                    });
            game.begin_library_top_announcement(
                crate::game_state::LibraryTopAnnouncement::Activation(mana_ability_provenance),
            );
            // Continuous effects have to be part of the snapshot: an
            // animated land (earthbend, Awaken, ...) is a creature only in
            // its calculated characteristics, and "whenever you tap a
            // creature for mana" matches against this snapshot.
            let source_snapshot = game
                .object(*source)
                .map(|obj| ObjectSnapshot::from_object_with_calculated_characteristics(obj, game));

            let announced_origin = source_snapshot.as_ref().and_then(|snapshot| snapshot.ability_origins.as_ref())
                .and_then(|origins| origins.get(*ability_index).cloned())
                .ok_or_else(|| GameLoopError::ExecutionFailed(crate::effects::ExecutionError::IncompleteEvidence(
                    "mana announcement has no acquired ability identity".into())))?;
            if !game.begin_mana_activation_guard(mana_ability_provenance, *source, announced_origin) {
                return Err(GameLoopError::InvalidState("This mana ability has not finished resolving".into()));
            }
            active_guard = Some(mana_ability_provenance);

            let linked_exile_owner = crate::linked_exile::LinkedExileOwner::capture_activation(
                *source,
                effects_to_run.linked_exile_pair,
                source_snapshot
                    .as_ref()
                    .and_then(|snapshot| snapshot.ability_origins.as_ref())
                    .and_then(|origins| origins.get(*ability_index)),
            );

            let source_number_owner = crate::linked_exile::LinkedExileOwner::capture(
                *source,
                effects_to_run.source_number_pair,
                source_snapshot
                    .as_ref()
                    .and_then(|snapshot| snapshot.ability_origins.as_ref())
                    .and_then(|origins| origins.get(*ability_index)),
            );
            crate::linked_exile::validate_program_owner(
                effects_to_run.linked_exile_pair,
                linked_exile_owner.as_ref(),
            )
            .map_err(GameLoopError::ExecutionFailed)?;

            let view = crate::derived_view::DerivedGameView::new(game);
            if !crate::decision::exhaust_activation_allows(
                game,
                player,
                *source,
                *ability_index,
                mana_ability,
                &view,
            ) {
                return Err(GameLoopError::InvalidState(
                    "Exhaust ability was already activated".into(),
                ));
            }
            let exhaust_announcement = if mana_ability.is_exhaust_ability() || matches!(mana_ability.keyword, Some(ironsmith_core::ActivatedAbilityKeyword::Grouped { .. })) {
                if state.checkpoint.is_none() {
                    state.save_checkpoint(game);
                }
                game.announce_exhaust_activation(*source, *ability_index)
            } else {
                None
            };

            if mana_cost.is_none() {
                // Pay all costs immediately
                let mut cost_ctx = CostContext::new(*source, player, &mut *decision_maker)
                    .with_reason(payment_reason)
                    .with_provenance(mana_ability_provenance);
                cost_ctx.x_value = announced_x;
                let paid_cost =
                    crate::special_actions::pay_total_cost_without_preflight_with_outputs(
                        game,
                        &cost,
                        &mut cost_ctx,
                    )
                    .map_err(super::priority_mana::activation_cost_error)?;
                let x_value_from_costs = paid_cost.summary.x_value;
                // The effects may refer to objects the costs chose
                // ("the exiled creature's mana value", Food Chain).
                let cost_tagged_objects = cost_ctx.tagged_objects.clone();
                let cost_effect_outcomes = cost_ctx.effect_outcomes.clone();
                drop(cost_ctx);

                if decision_maker.awaiting_choice() {
                    return Ok(ManaActivationProgress::without_outputs(
                        GameProgress::Continue,
                    ));
                }
                let prepared_notification =
                    crate::events::AbilityActivatedEvent::from_completed_payment(
                        *source,
                        player,
                        true,
                        Some(ability.clone()),
                        source_snapshot.clone(),
                        announced_x,
                        x_value_from_costs,
                        mana_ability_provenance,
                        payment_reason,
                        &paid_cost.outputs,
                    )
                    .map_err(GameLoopError::ExecutionFailed)?
                    .with_activation_cost_has_tap(activation_cost_has_tap);
                let mut root_outputs = crate::effects::CompletedEffectOutputs::aggregate_only(
                    crate::effect::EffectOutcome::resolved(),
                );
                root_outputs.retain_published_children(paid_cost.outputs);
                game.finish_library_top_announcement(
                    crate::game_state::LibraryTopAnnouncement::Activation(mana_ability_provenance),
                );
                try_drain_pending_trigger_events(game, trigger_queue)?;

                let activation_origin = source_snapshot
                    .as_ref()
                    .and_then(|snapshot| snapshot.ability_origins.as_ref())
                    .and_then(|origins| origins.get(*ability_index).cloned());
                game.record_ability_activation_with_payment(
                    *source,
                    *ability_index,
                    player,
                    activation_origin.clone(),
                    effects_to_run.activation_definition,
                    prepared_notification.mana_spend_evidence.as_ref(),
                );
                let mut mana_ctx = ExecutionContext::new(*source, player, &mut *decision_maker)
                    .with_activation_origin(activation_origin.clone())
                    .with_activation_definition(effects_to_run.activation_definition)
                    .with_ability_index(*ability_index)
                    .with_linked_exile_owner(linked_exile_owner.clone())
                    .with_source_number_owner(source_number_owner.clone())
                    .with_provenance(mana_ability_provenance)
                    .with_mana_usage_restrictions(mana_usage_restrictions.clone())
                    .with_mana_source_chosen_creature_type(mana_source_chosen_creature_type)
                    .with_mana_production_provenance(mana_production_provenance)
                    .with_tagged_objects(cost_tagged_objects.clone())
                    .with_effect_outcomes(cost_effect_outcomes.clone());
                if let Some(snapshot) = source_snapshot.clone() {
                    mana_ctx = mana_ctx.with_source_snapshot(snapshot);
                }
                if let Some(x) = x_value_from_costs {
                    mana_ctx = mana_ctx.with_x(x);
                }
                let outcome = crate::effects::EffectExecutor::execute_with_outputs(
                    &crate::effects::AddManaEffect::new(
                        mana_to_add.clone(),
                        crate::target::PlayerFilter::Specific(player),
                    ),
                    game,
                    &mut mana_ctx,
                )?;
                if mana_ctx.decision_maker.awaiting_choice() {
                    return Ok(ManaActivationProgress::without_outputs(
                        GameProgress::Continue,
                    ));
                }
                drop(mana_ctx);
                queue_triggers_for_events_including_delayed(
                    game, trigger_queue, outcome.outcome.events.clone(),
                )?;
                root_outputs.retain_published_children([outcome]);

                // Execute additional effects (for complex mana abilities)
                if !effects_to_run.is_empty() {
                    let mut ctx = ExecutionContext::new(*source, player, &mut *decision_maker)
                        .with_activation_origin(activation_origin.clone())
                        .with_activation_definition(effects_to_run.activation_definition)
                        .with_ability_index(*ability_index)
                        .with_linked_exile_owner(linked_exile_owner.clone())
                        .with_source_number_owner(source_number_owner.clone())
                        .with_provenance(mana_ability_provenance)
                        .with_mana_usage_restrictions(mana_usage_restrictions.clone())
                        .with_mana_source_chosen_creature_type(mana_source_chosen_creature_type)
                        .with_mana_production_provenance(mana_production_provenance);
                    if let Some(snapshot) = source_snapshot.clone() {
                        ctx = ctx.with_source_snapshot(snapshot);
                    }
                    if let Some(x) = x_value_from_costs {
                        ctx = ctx.with_x(x);
                    }
                    ctx = ctx
                        .with_tagged_objects(cost_tagged_objects)
                        .with_effect_outcomes(cost_effect_outcomes);
                    // Run the program, not its flattened defaults, so
                    // "instead" self-replacements (Gemstone Caverns) apply
                    // exactly as on the pending-payment path (CR 614.1a).
                    let execution =
                        crate::game_loop::execute_resolution_program_with_outputs_typed(
                            game,
                            &mut ctx,
                            player,
                            *source,
                            &effects_to_run,
                            None,
                            &[],
                        )?;
                    if ctx.decision_maker.awaiting_choice() {
                        return Ok(ManaActivationProgress::without_outputs(
                            GameProgress::Continue,
                        ));
                    }
                    root_outputs.retain_published_children(execution.outputs);
                    queue_triggers_for_events_including_delayed(game, trigger_queue, execution.events)?;
                    try_drain_pending_trigger_events(game, trigger_queue)?;
                }

                game.end_mana_activation_guard(mana_ability_provenance);
                active_guard = None;
                let notification = queue_prepared_activation_notification_with_outputs(
                    game,
                    trigger_queue,
                    &mut *decision_maker,
                    prepared_notification,
                )?;

                root_outputs.retain_published_children(notification);

                // A mana activation during payment returns to that announcement.
                // Priority (and queued triggers/SBAs) waits until it completes.
                let progress = if state.has_pending_action() {
                    Ok(GameProgress::Continue)
                } else {
                    advance_priority_with_dm(game, trigger_queue, decision_maker)
                };
                return progress.map(
                    |progress| ManaActivationProgress {
                        progress,
                        outputs: Some(root_outputs),
                    },
                );
            } else {
                // Need to tap lands / activate mana abilities to pay the mana cost
                // Create a pending mana ability and show PayMana decision
                let source_name = game
                    .object(*source)
                    .map(|o| o.name.to_string())
                    .unwrap_or_else(|| "Unknown".to_string());
                let context = format!("{}'s ability", source_name);

                let pending = PendingManaAbility {
                    activation_origin: source_snapshot
                        .as_ref()
                        .and_then(|snapshot| snapshot.ability_origins.as_ref())
                        .and_then(|origins| origins.get(*ability_index).cloned()),
                    linked_exile_owner,
                    source_number_owner,
                    payment_reason,
                    source: *source,
                    ability_index: *ability_index,
                    activator: player,
                    provenance: mana_ability_provenance,
                    mana_cost: mana_cost.unwrap_or_default(),
                    other_costs,
                    mana_to_add,
                    effects: effects_to_run,
                    mana_usage_restrictions,
                    mana_source_chosen_creature_type,
                    mana_production_provenance,
                    undo_locked_by_mana: !mana_ability_is_undo_safe(game, *source, *ability_index),
                    pending_mana_payment: None,
                    x_value: announced_x,
                    exhaust_announcement,
                };
                let declaration = crate::events::spells::ActivationDeclaration::new(
                    mana_ability_provenance,
                    crate::events::AbilityActivatedEvent::from_effective_ability(
                        *source,
                        player,
                        true,
                        Some(ability.clone()),
                        source_snapshot.clone(),
                    )
                    .with_activation_cost_has_x(announced_x.is_some())
                    .with_activation_cost_has_tap(activation_cost_has_tap),
                );
                let progress = prompt_pending_mana_ability_payment(game, state, pending, context)?;
                let payment = state
                    .pending_mana_ability
                    .as_mut()
                    .and_then(|pending| pending.pending_mana_payment.as_mut())
                    .ok_or_else(|| {
                        GameLoopError::ExecutionFailed(
                            crate::effects::ExecutionError::IncompleteEvidence(
                                "mana declaration lost its native payment frame".into(),
                            ),
                        )
                    })?;
                payment.activation_declaration = Some(declaration);
                return Ok(ManaActivationProgress::without_outputs(progress));
            }
        }

        let progress = if state.has_pending_action() {
            Ok(GameProgress::Continue)
        } else {
            advance_priority_with_dm(game, trigger_queue, decision_maker)
        };
        progress.map(ManaActivationProgress::without_outputs)
    })();
    if result.is_err() || decision_maker.awaiting_choice() {
        *game = checkpoint.0;
        *trigger_queue = checkpoint.1;
        *state = checkpoint.2;
        if let Ok(completion) = &mut result {
            completion.outputs = None;
        }
    } else if saved_root_checkpoint && !state.has_pending_action() {
        state.clear_checkpoint();
    }
    if let Some(announcement) = active_guard {
        let retained = state.pending_mana_ability.as_ref().is_some_and(|pending| pending.provenance == announcement)
            || state.pending_mana_parents.iter().any(|pending| pending.provenance == announcement);
        if !retained { game.end_mana_activation_guard(announcement); }
    }
    result
}

fn apply_priority_response_with_dm_inner(
    game: &mut GameState,
    trigger_queue: &mut TriggerQueue,
    state: &mut PriorityLoopState,
    response: &PriorityResponse,
    decision_maker: &mut impl DecisionMaker,
) -> Result<GameProgress, GameLoopError> {
    if !matches!(
        response,
        PriorityResponse::PriorityAction(LegalAction::PassPriority)
    ) {
        state.mandatory_loop.observe_player_action();
    }

    if let PriorityResponse::Attackers(declarations) = response {
        if game.turn.step != Some(Step::DeclareAttackers) {
            return Err(GameLoopError::InvalidState(
                "Attackers response outside Declare Attackers step".to_string(),
            ));
        }
        let mut combat = game.combat.take().unwrap_or_default();
        let result = apply_attacker_declarations_with_dm(
            game,
            &mut combat,
            trigger_queue,
            declarations,
            decision_maker,
        );
        game.combat = Some(combat);
        result?;
        reset_priority(game, &mut state.tracker);
        return advance_priority_with_dm(game, trigger_queue, decision_maker);
    }

    if let PriorityResponse::Blockers {
        defending_player,
        declarations,
    } = response
    {
        if game.turn.step != Some(Step::DeclareBlockers) {
            return Err(GameLoopError::InvalidState(
                "Blockers response outside Declare Blockers step".to_string(),
            ));
        }
        let mut combat = game.combat.take().ok_or_else(|| {
            GameLoopError::InvalidState("Combat state missing at declare blockers".to_string())
        })?;
        let result = apply_blocker_declarations(
            game,
            &mut combat,
            trigger_queue,
            declarations,
            *defending_player,
        );
        game.combat = Some(combat);
        result?;
        reset_priority(game, &mut state.tracker);
        return advance_priority_with_dm(game, trigger_queue, decision_maker);
    }

    // Handle replacement effect choice
    if let PriorityResponse::ReplacementChoice(index) = response {
        return apply_replacement_choice_response(game, trigger_queue, *index, decision_maker);
    }

    // Handle target selection for a pending cast
    if let PriorityResponse::Targets(targets) = response {
        return apply_targets_response(game, trigger_queue, state, targets, &mut *decision_maker);
    }

    if let PriorityResponse::Distribution(distribution) = response {
        return apply_target_distribution_response(
            game,
            trigger_queue,
            state,
            distribution,
            &mut *decision_maker,
        );
    }

    // The stage owner decides whether a number is a target count or X.
    if let PriorityResponse::XValue(value) | PriorityResponse::NumberChoice(value) = response {
        return apply_cast_number_response(game, trigger_queue, state, *value, decision_maker);
    }

    // Handle mode selection for a pending cast or activated ability.
    if let PriorityResponse::Modes(modes) = response
        && (state.pending_cast.is_some() || state.pending_activation.is_some())
    {
        return apply_modes_response(game, trigger_queue, state, modes, &mut *decision_maker);
    }

    if let PriorityResponse::SpliceCards(cards) = response {
        return apply_splice_response(game, trigger_queue, state, cards, &mut *decision_maker);
    }

    // Handle optional costs selection for a pending cast
    if let PriorityResponse::OptionalCosts(choices) = response {
        return apply_optional_costs_response(
            game,
            trigger_queue,
            state,
            choices,
            &mut *decision_maker,
        );
    }

    if let PriorityResponse::ManaPaymentPlan(payment_response) = response {
        return apply_mana_payment_plan_response(
            game,
            trigger_queue,
            state,
            payment_response,
            decision_maker,
        );
    }

    if let PriorityResponse::AssistChoice(choice) = response {
        return apply_assist_choice_response(game, trigger_queue, state, *choice, decision_maker);
    }

    if let PriorityResponse::NextCostChoice(choice) = response {
        return apply_next_cost_choice_response(
            game,
            trigger_queue,
            state,
            *choice,
            &mut *decision_maker,
        );
    }

    // Handle sacrifice target selection for a pending activation
    if let PriorityResponse::SacrificeTarget(target_id) = response {
        return apply_sacrifice_target_response(
            game,
            trigger_queue,
            state,
            *target_id,
            &mut *decision_maker,
        );
    }

    // Handle card/object selection for a pending cast card-cost choice.
    if let PriorityResponse::CardCostChoice(card_id) = response {
        if state.pending_cast.is_some() {
            return apply_card_cost_choice_response(
                game,
                trigger_queue,
                state,
                *card_id,
                &mut *decision_maker,
            );
        }
        if state.pending_activation.is_some() {
            return apply_sacrifice_target_response(
                game,
                trigger_queue,
                state,
                *card_id,
                &mut *decision_maker,
            );
        }
        return Err(GameLoopError::InvalidState(
            "CardCostChoice response but no pending cast or activation".to_string(),
        ));
    }

    // Handle hybrid/Phyrexian mana choice for a pending cast (per MTG rule 601.2b)
    if let PriorityResponse::HybridChoice(choice) = response {
        return apply_hybrid_choice_response(
            game,
            trigger_queue,
            state,
            *choice,
            &mut *decision_maker,
        );
    }

    // Handle casting method selection for a pending spell with multiple methods
    if let PriorityResponse::ExileFaceDownChoice(choice) = response {
        return super::exile_face_down::apply_choice(
            game,
            trigger_queue,
            state,
            *choice,
            decision_maker,
        );
    }
    if let Some(pending) = &state.pending_exile_face_down
        && let PriorityResponse::PriorityAction(action) = response
    {
        if matches!(action, LegalAction::CastExiledCardFaceDown { card_id, incarnation, permission }
            if *card_id == pending.card_id && *incarnation == pending.incarnation && permission == &pending.permission)
        {
            return super::exile_face_down::resume(game, state);
        }
        return Err(GameLoopError::InvalidState(
            "Finish the face-down declaration before taking another action".into(),
        ));
    }
    if let PriorityResponse::ExilePlayChoice(choice) = response {
        return super::exile_play::apply_exile_play_choice(
            game,
            trigger_queue,
            state,
            *choice,
            decision_maker,
        );
    }
    if let Some(pending) = &state.pending_exile_play
        && let PriorityResponse::PriorityAction(action) = response
    {
        if matches!(action, LegalAction::OpenExiledCardForPlay { card_id, incarnation, permission }
            if *card_id == pending.card_id && *incarnation == pending.incarnation && permission == &pending.permission)
        {
            return super::exile_play::resume_open_exile_play(
                game,
                trigger_queue,
                state,
                decision_maker,
            );
        }
        return Err(GameLoopError::InvalidState(
            "Finish the opened exile play before taking another action".into(),
        ));
    }
    if let PriorityResponse::CastingMethodChoice(choice_idx) = response {
        return apply_casting_method_choice_response(
            game,
            trigger_queue,
            state,
            *choice_idx,
            &mut *decision_maker,
        );
    }

    let PriorityResponse::PriorityAction(action) = response else {
        return Err(ResponseError::WrongResponseType.into());
    };

    if !matches!(action, LegalAction::PassPriority) {
        let actor =
            super::priority_core::priority_actor_for_action(game, action)?.ok_or_else(|| {
                GameLoopError::InvalidState(
                    "selected action is not legal for any member of the priority team".to_string(),
                )
            })?;
        game.turn.priority_player = Some(actor);
    }

    apply_admitted_priority_action(game, trigger_queue, state, action, decision_maker)
}

/// Shared transaction owner after priority admission or an exact opened-card
/// choice has established the actor, card and permission.
pub(super) fn apply_admitted_priority_action(
    game: &mut GameState,
    trigger_queue: &mut TriggerQueue,
    state: &mut PriorityLoopState,
    action: &LegalAction,
    decision_maker: &mut impl DecisionMaker,
) -> Result<GameProgress, GameLoopError> {
    match action {
        LegalAction::CastExiledCardFaceDown {
            card_id,
            incarnation,
            permission,
        } => super::exile_face_down::begin(
            game,
            trigger_queue,
            state,
            *card_id,
            *incarnation,
            permission,
        ),
        LegalAction::OpenExiledCardForPlay {
            card_id,
            incarnation,
            permission,
        } => super::exile_play::begin_open_exile_play(
            game,
            trigger_queue,
            state,
            *card_id,
            *incarnation,
            permission,
            decision_maker,
        ),
        LegalAction::ShortcutLoop => {
            super::loop_shortcut::execute(game, trigger_queue, state, decision_maker)
        }
        LegalAction::PassPriority => super::priority_mana::apply_priority_action_with_dm(
            game,
            trigger_queue,
            state,
            action,
            decision_maker,
        ),
        LegalAction::KeepOpeningHand
        | LegalAction::TakeMulligan
        | LegalAction::ChoosePregameTeammate { .. }
        | LegalAction::ContinuePregame
        | LegalAction::BeginGame
        | LegalAction::UsePregameAction { .. } => Err(GameLoopError::InvalidState(
            "Pregame actions can't be used during the normal priority loop".to_string(),
        )),
        LegalAction::PlayLand { land_id } | LegalAction::PlayLandBackFace { land_id } => {
            let mut checkpoint = game.clone();
            let trigger_checkpoint = trigger_queue.clone();
            let instruction = (|| -> Result<(), GameLoopError> {
                // Play the land with ETB replacement handling
                let player = game
                    .turn
                    .priority_player
                    .ok_or_else(|| GameLoopError::InvalidState("No priority player".to_string()))?;

                // CR 712.12: the land face chosen for a modal DFC.
                let back_face = matches!(action, LegalAction::PlayLandBackFace { .. });
                let action = if back_face {
                    crate::special_actions::SpecialAction::PlayLandBackFace { card_id: *land_id }
                } else {
                    crate::special_actions::SpecialAction::PlayLand { card_id: *land_id }
                };

                // Validate that the player can play the land
                crate::special_actions::can_perform(&action, game, player, &mut *decision_maker)
                    .map_err(|e| GameLoopError::InvalidState(format!("Cannot play land: {e}")))?;

                let opened_permission = state
                    .opened_exile_play
                    .as_ref()
                    .map(|opened| {
                        if opened.card_id != *land_id || opened.player != player {
                            return Err(crate::effects::ExecutionError::IncompleteEvidence(
                                "opened land permission and announcement disagree".into(),
                            ));
                        }
                        Ok(&opened.permission)
                    })
                    .transpose()?;
                crate::special_actions::execute_land_play_with_observer(
                    game,
                    player,
                    *land_id,
                    back_face,
                    opened_permission,
                    crate::special_actions::LandPlayObservationTiming::BeforeHistory,
                    decision_maker,
                    |game, decision_maker, new_id, kind, event| {
                        if matches!(kind, crate::special_actions::LandPlayObservationKind::Entry) {
                            try_drain_pending_trigger_events(game, trigger_queue)?;
                        }
                        // Publish the completed occurrence through the same owner as
                        // queued events, retaining history and capture receipts.
                        queue_triggers_from_event(game, trigger_queue, event, true);
                        if matches!(
                            kind,
                            crate::special_actions::LandPlayObservationKind::Played
                        ) {
                            handle_saga_enters_battlefield(
                                game,
                                new_id,
                                trigger_queue,
                                decision_maker,
                            )?;
                        }
                        Ok(())
                    },
                )
                .map_err(GameLoopError::ExecutionFailed)?;
                if decision_maker.awaiting_choice() {
                    return Ok(());
                }
                try_drain_pending_trigger_events(game, trigger_queue)?;
                Ok(())
            })();
            if instruction.is_err() || decision_maker.awaiting_choice() {
                checkpoint.retain_pending_decision_controllers_from(game);
                *game = checkpoint;
                *trigger_queue = trigger_checkpoint;
            }
            instruction?;
            if decision_maker.awaiting_choice() {
                return Ok(GameProgress::Continue);
            }
            // CR 116.3 / 117.4: playing a land is an action that breaks any
            // run of passes; the player retains priority.
            if let Some(player) = game.turn.priority_player {
                priority_after_player_action(game, &mut state.tracker, player);
            }
            advance_priority_with_dm(game, trigger_queue, decision_maker)
        }
        LegalAction::CastSpell {
            spell_id,
            from_zone,
            casting_method,
        } => {
            // Save checkpoint before starting the action chain
            // This allows rollback if the player makes an invalid choice
            state.save_checkpoint(game);

            let player = game
                .turn
                .priority_player
                .ok_or_else(|| GameLoopError::InvalidState("No priority player".to_string()))?;

            // Check if there are multiple available casting methods for this spell
            // and prompt for selection if the action uses the Normal method (i.e., user selected the spell generally)
            if matches!(casting_method, CastingMethod::Normal)
                && may_have_multiple_casting_methods(game, player, *spell_id, *from_zone)
            {
                let available_methods =
                    collect_available_casting_methods(game, player, *spell_id, *from_zone)?;
                if available_methods.len() > 1 {
                    // Store the pending selection and prompt user
                    state.pending_method_selection = Some(PendingMethodSelection {
                        spell_id: *spell_id,
                        from_zone: *from_zone,
                        caster: player,
                        available_methods: available_methods.clone(),
                    });

                    // Convert to SelectOptionsContext for casting method choice
                    let selectable_options: Vec<crate::decisions::context::SelectableOption> =
                        available_methods
                            .iter()
                            .enumerate()
                            .map(|(i, opt)| {
                                crate::decisions::context::SelectableOption::new(
                                    i,
                                    format!("{}: {}", opt.name, opt.cost_description),
                                )
                            })
                            .collect();
                    let spell_name = game
                        .object(*spell_id)
                        .map(|o| o.name.to_string())
                        .unwrap_or_else(|| "spell".to_string());
                    let ctx = crate::decisions::context::SelectOptionsContext::new(
                        player,
                        Some(*spell_id),
                        format!("Choose casting method for {}", spell_name),
                        selectable_options,
                        1,
                        1,
                    );
                    return Ok(GameProgress::NeedsDecisionCtx(
                        crate::decisions::context::DecisionContext::SelectOptions(ctx),
                    ));
                }
            }

            // Move spell to stack immediately per MTG rule 601.2a
            // This happens at the start of proposal, before any choices are made
            let Some(stack_id) = super::priority_mana::propose_spell_cast_with_dm(game, *spell_id, *from_zone, player, casting_method,decision_maker)? else {
                return Ok(GameProgress::Continue);
            };
            let cast_provenance =
                game.provenance_graph_mut()
                    .alloc_root(ProvenanceNodeKind::EffectExecution {
                        source: stack_id,
                        controller: player,
                    });

            let effects = game
                .object(stack_id)
                .map(|obj| obj.spell_effect_owned().unwrap_or_default())
                .unwrap_or_default();

            let optional_costs_paid = game
                .object(stack_id)
                .map(|obj| obj.optional_costs_paid.clone())
                .unwrap_or_default();

            let requirements = extract_target_requirements_from_program_with_modes(
                game,
                &effects,
                player,
                Some(stack_id),
                None,
            );
            let pending = PendingCast::new(
                stack_id,
                *from_zone,
                player,
                cast_provenance,
                CastStage::ChoosingModes,
                None,
                requirements,
                casting_method.clone(),
                optional_costs_paid,
                None,
                stack_id,
            );

            check_modes_or_continue(game, trigger_queue, state, pending, &mut *decision_maker)
        }
        LegalAction::ActivateAbility {
            source,
            ability_index,
        } => {
            if let Some(activator) = game.turn.priority_player {
                game.record_activation_for_fragmented_loop(activator, *source, *ability_index);
            }
            // Discovery used a refreshed view. Recheck the same granted
            // abilities, payment permissions and target restrictions.
            game.refresh_continuous_state()
                .map_err(crate::effects::ExecutionError::ContinuousDiscovery)?;
            // Re-check activation legality at execution time so stale actions can’t
            // bypass constraints discovered after action discovery.
            if game.object(*source).is_some() {
                if let Some(ability) = game.current_ability(*source, *ability_index) {
                    if let AbilityKind::Activated(activated) = &ability.kind {
                        // A deferred menu offers abilities on a payment bound,
                        // so re-check on the same bound; the payment itself is
                        // settled in the prompt that follows.
                        if !crate::decision::with_bounded_payment_recheck(
                            super::priority_analysis_deferred()
                                || super::priority_analysis_bounded(),
                            || can_activate_ability_with_restrictions(
                                game,
                                *source,
                                *ability_index,
                                activated,
                            ),
                        ) {
                            return Err(GameLoopError::ActionCancelled(
                                "Ability activation restrictions are no longer satisfied"
                                    .to_string(),
                            ));
                        }
                    } else {
                        return Err(GameLoopError::InvalidState(
                            "Selected action is not an activated ability".to_string(),
                        ));
                    }
                } else {
                    return Err(GameLoopError::InvalidState(
                        "Ability index no longer valid".to_string(),
                    ));
                }
            } else {
                return Err(GameLoopError::InvalidState(
                    "Ability source no longer exists".to_string(),
                ));
            }

            // Save checkpoint before starting the action chain
            // This allows rollback if the player makes an invalid choice
            state.save_checkpoint(game);
            game.begin_exhaust_activation(*source, *ability_index);

            // Get the ability cost, effects, tracking info, and source info for the stack entry
            let (
                base_cost,
                effects,
                is_turn_capped,
                is_loyalty_ability,
                source_stable_id,
                source_name,
                source_snapshot,
                mana_usage_restrictions,
                mana_source_chosen_creature_type,
            ) = if let Some(obj) = game.object(*source) {
                let stable_id = obj.stable_id;
                let name = obj.name.to_string();
                let snapshot =
                    ObjectSnapshot::from_object_with_calculated_characteristics(obj, game);
                let chosen_creature_type = game.chosen_creature_type(*source);
                if let Some(ability) = game.current_ability(*source, *ability_index) {
                    if let AbilityKind::Activated(activated) = &ability.kind {
                        let prepared = crate::activation_zone_permissions::prepare(game, *source, *ability_index, activated);
                        let activated = prepared.as_ref().unwrap_or(activated);
                        let is_turn_capped = activated.max_activations_per_turn().is_some();
                        let is_loyalty_ability = activated.is_loyalty_ability();
                        // Fixed-output definitions can become nonmana abilities
                        // under CR 605.1a (for example, a mill activation cost).
                        // Preserve their mana production when using the stack.
                        let mut effects = activated.effects.clone();
                        if effects.all_effects().is_empty() && !activated.mana_symbols().is_empty() {
                            effects.push_segment(crate::resolution::ResolutionSegment::from_effects(
                                vec![crate::effect::Effect::add_mana(activated.mana_symbols().to_vec())],
                            ));
                        }
                        (
                            activated.mana_cost.clone(),
                            effects,
                            is_turn_capped,
                            is_loyalty_ability,
                            stable_id,
                            name,
                            snapshot,
                            activated.mana_usage_restrictions.clone(),
                            chosen_creature_type,
                        )
                    } else {
                        (
                            crate::cost::TotalCost::free(),
                            crate::resolution::ResolutionProgram::default(),
                            false,
                            false,
                            stable_id,
                            name,
                            snapshot,
                            Vec::new(),
                            chosen_creature_type,
                        )
                    }
                } else {
                    (
                        crate::cost::TotalCost::free(),
                        crate::resolution::ResolutionProgram::default(),
                        false,
                        false,
                        stable_id,
                        name,
                        snapshot,
                        Vec::new(),
                        chosen_creature_type,
                    )
                }
            } else {
                // Source doesn't exist - return error or use defaults
                return Err(GameLoopError::InvalidState(
                    "Ability source no longer exists".to_string(),
                ));
            };

            let player = game
                .turn
                .priority_player
                .ok_or_else(|| GameLoopError::InvalidState("No priority player".to_string()))?;
            let mut announced_ability = game
                .current_ability(*source, *ability_index)
                .and_then(|ability| match &ability.kind {
                    AbilityKind::Activated(activated) => Some(crate::activation_zone_permissions::prepare(game, *source, *ability_index, activated).unwrap_or_else(||activated.clone())),
                    _ => None,
                })
                .ok_or_else(|| {
                    GameLoopError::ExecutionFailed(
                        crate::effects::ExecutionError::IncompleteEvidence(
                            "announced activation has no original ability".into(),
                        ),
                    )
                })?;
            let mut announced_facts = crate::decision::ActivationCostAbility::of(
                game,
                player,
                *source,
                &announced_ability,
            );
            announced_facts.ability_index = Some(*ability_index);
            // An activation borrowing its source's mana cost (e.g. granted
            // encore) borrows its X symbols too. Announce them as part of
            // the activation before pricing, independently of the card's
            // own X value outside the stack (CR 107.3, 602.2b).
            let base_cost = if let Some(mana) = source_snapshot.mana_cost.as_ref().filter(|m| m.has_x())
                && let Some(parts) = base_cost.as_all()
                && parts.iter().any(|part| part.dynamic_mana_cost_ref().is_some())
            {
                let borrowed = ironsmith_core::DynamicManaCost::from_source_mana_cost();
                crate::cost::TotalCost::from_costs(parts.iter().map(|part| {
                    if part.dynamic_mana_cost_ref() == Some(&borrowed) {
                        crate::costs::Cost::mana(mana.clone())
                    } else {
                        part.clone()
                    }
                }).collect())
            } else {
                base_cost
            };
            let base_cost = crate::activation_cost_alternatives::unpriced_cost(game, *source, &announced_facts, &base_cost, &crate::derived_view::DerivedGameView::new(game));
            announced_ability.mana_cost = base_cost.clone();
            let needs_cost_references =
                crate::cost::prospective_references::needs_activation_reference_context(
                    &base_cost,
                    effects.flattened_default_effects(),
                );
            let cost = crate::decision::calculate_effective_activation_total_cost_for_ability(
                game,
                player,
                *source,
                &base_cost,
                &[],
                Some(&announced_facts),
            );
            let activation_cost_has_tap = total_cost_contains_tap(&cost);
            let alternative_cost_branches = cost
                .as_one_of()
                .map(|branches| branches.to_vec())
                .unwrap_or_default();
            let payment_reason = game
                .current_ability(*source, *ability_index)
                .and_then(|ability| match &ability.kind {
                    AbilityKind::Activated(activated) => {
                        Some(activated.payment_reason(game, *source, player))
                    }
                    _ => None,
                })
                .ok_or_else(|| {
                    GameLoopError::InvalidState("announced activated ability is unavailable".into())
                })?;
            let activation_provenance =
                game.provenance_graph_mut()
                    .alloc_root(ProvenanceNodeKind::EffectExecution {
                        source: *source,
                        controller: player,
                    });

            game.begin_library_top_announcement(
                crate::game_state::LibraryTopAnnouncement::Activation(activation_provenance),
            );
            // Defer non-mana activation costs until after target selection.
            let mut mana_cost_to_pay: Option<crate::mana::ManaCost> = None;
            let mut remaining_cost_steps = Vec::new();
            let payment_trace: Vec<CostStep> = Vec::new();

            let flat_components = cost.as_all().unwrap_or(&[]);
            append_activation_cost_steps_from_components(
                flat_components,
                &mut remaining_cost_steps,
            );
            // "Activated abilities cost an additional \"Sacrifice a Swamp\"
            // to activate for each black mana symbol in their activation
            // costs." (Drought)
            for cost_component in flat_components {
                let sacrifices = crate::decision::battlefield_sacrifice_surcharges_for_mana_cost(
                    game,
                    true,
                    cost_component.mana_cost_ref(),
                );
                if !sacrifices.is_empty() {
                    append_activation_cost_steps_from_components(
                        &sacrifices,
                        &mut remaining_cost_steps,
                    );
                }
            }
            for cost_component in flat_components {
                if let Some(dynamic_mana) = cost_component.dynamic_mana_cost_ref() {
                    // Power-up keeps a conditional source-mana subtraction in
                    // its dynamic component. Announce X before resolving it.
                    if dynamic_mana.base.has_x() && dynamic_mana.x_value.is_none() {
                        mana_cost_to_pay = Some(dynamic_mana.base.clone());
                        continue;
                    }
                    // The target response reprices the original ability with the
                    // chosen object, before committing any payment.
                    if crate::decision::activation_price_needs_target(dynamic_mana)
                        || (needs_cost_references && dynamic_mana.mana_cost_of.is_some())
                    {
                        continue;
                    }
                    let mut execution_ctx =
                        ExecutionContext::new(*source, player, &mut *decision_maker)
                            .with_provenance(activation_provenance);
                    let resolved = crate::special_actions::resolve_dynamic_mana_cost(
                        game,
                        dynamic_mana,
                        &mut execution_ctx,
                    )
                    .map_err(|err| {
                        GameLoopError::InvalidState(format!(
                            "failed to resolve dynamic activation mana cost: {err:?}"
                        ))
                    })?;
                    mana_cost_to_pay = Some(game.adjust_mana_cost_for_payment_reason(
                        player,
                        Some(*source),
                        &resolved,
                        payment_reason,
                    ));
                    continue;
                }
                if let crate::costs::CostProcessingMode::ManaPayment { cost } =
                    cost_component.processing_mode()
                {
                    mana_cost_to_pay = Some(cost);
                }
            }

            // Extract target requirements from the ability effects
            let target_requirements =
                extract_target_requirements(game, &effects, player, Some(*source));

            // Check if the activation has a modal effect or any cost references X.
            let has_modal =
                extract_modal_spec_from_program(game, &effects, player, *source).is_some();
            let activation_cost_has_x = mana_cost_to_pay
                .as_ref()
                .map(|c| c.has_x())
                .unwrap_or(false)
                || activation_cost_steps_reference_x(&remaining_cost_steps);
            let has_x = activation_cost_has_x;

            // Check for hybrid/Phyrexian pips requiring announcement (per MTG rule 601.2b via 602.2b)
            let pips_to_announce = mana_cost_to_pay
                .as_ref()
                .map(get_pips_requiring_announcement)
                .unwrap_or_default();
            let has_hybrid_pips = !pips_to_announce.is_empty();

            // Create pending activation if there are choices to make
            if needs_cost_references
                || has_x
                || has_modal
                || !alternative_cost_branches.is_empty()
                || !remaining_cost_steps.is_empty()
                || has_hybrid_pips
                || !target_requirements.is_empty()
                || mana_cost_to_pay.is_some()
            {
                // Determine starting stage (per MTG rule 602.2b, follows 601.2b-h order)
                // Order: modes → X value → Hybrid/Phyrexian announcement → Targets
                // → non-mana costs → Mana payment.
                let stage = if has_modal {
                    ActivationStage::ChoosingModes
                } else if !alternative_cost_branches.is_empty() {
                    ActivationStage::ChoosingAlternativeCost
                } else if has_x {
                    ActivationStage::ChoosingX
                } else if needs_cost_references {
                    ActivationStage::ChoosingCostReferences
                } else if has_hybrid_pips {
                    ActivationStage::AnnouncingCost
                } else if !target_requirements.is_empty() {
                    ActivationStage::ChoosingTargets
                } else if !remaining_cost_steps.is_empty() || mana_cost_to_pay.is_some() {
                    ActivationStage::ChoosingNextCost
                } else {
                    ActivationStage::ReadyToFinalize
                };

                let mut granting_source_tags = std::collections::HashMap::new();
                game.insert_granting_source_tag(*source, *ability_index, &mut granting_source_tags);
                let mut pending = PendingActivation::new(
                    *source,
                    *ability_index,
                    source_snapshot
                        .ability_origins
                        .as_ref()
                        .and_then(|origins| origins.get(*ability_index).cloned()),
                    player,
                    activation_provenance,
                    stage,
                    effects,
                    target_requirements,
                    mana_cost_to_pay,
                    alternative_cost_branches,
                    payment_reason,
                    payment_trace,
                    remaining_cost_steps,
                    granting_source_tags,
                    0,
                    is_turn_capped,
                    is_loyalty_ability,
                    source_stable_id,
                    source_snapshot,
                    source_name,
                    None,
                    activation_cost_has_x,
                    activation_cost_has_tap,
                    mana_usage_restrictions,
                    mana_source_chosen_creature_type,
                    pips_to_announce,
                );

                // A fixed replacement price can remove a cycling cost's X
                // without removing the discard or the cycle keyword event.
                // The event and all its triggers see zero (CR 107.3).
                if !activation_cost_has_x && pending.alternative_cost_branches.is_empty()
                    && base_cost.mana_cost().is_some_and(|mana| mana.has_x())
                {
                    pending.x_value = Some(0);
                }
                pending.announced_cost = Some(super::priority_state::AnnouncedActivationCost {
                    ability: announced_ability,
                    facts: announced_facts,
                });
                if needs_cost_references {
                    pending.cost_reference_base = Some(base_cost.clone());
                    pending.cost_references_ready = false;
                    pending.tagged_objects =
                        crate::cost::prospective_references::activation_reference_context(
                            game,
                            *source,
                            *ability_index,
                        );
                    pending.cost_reference_choices =
                        crate::cost::prospective_references::activation_reference_choices(
                            &base_cost,
                            pending.effects.flattened_default_effects(),
                        )
                        .map_err(|error| {
                            GameLoopError::InvalidState(format!(
                                "cost reference announcement: {error:?}"
                            ))
                        })?;
                }
                continue_activation(game, trigger_queue, state, pending, &mut *decision_maker)
            } else {
                // No choices needed - put ability on stack directly
                let prepared_notification =
                    match crate::events::AbilityActivatedEvent::from_completed_payment(
                        *source,
                        player,
                        false,
                        source_snapshot.abilities.get(*ability_index).cloned(),
                        Some(source_snapshot.clone()),
                        None,
                        None,
                        activation_provenance,
                        payment_reason,
                        &[],
                    ) {
                        Ok(notification) => notification
                            .with_loyalty_ability(is_loyalty_ability)
                            .with_activation_cost_has_x(activation_cost_has_x)
                            .with_activation_cost_has_tap(activation_cost_has_tap)
                            .with_stack_entry_provenance(Some(activation_provenance)),
                        Err(error) => {
                            state.rollback_action(game);
                            return Err(GameLoopError::ExecutionFailed(error));
                        }
                    };
                let mut granting_source_tags = std::collections::HashMap::new();
                game.insert_granting_source_tag(*source, *ability_index, &mut granting_source_tags);
                game.record_ability_activation_with_payment(
                    *source,
                    *ability_index,
                    player,
                    source_snapshot
                        .ability_origins
                        .as_ref()
                        .and_then(|origins| origins.get(*ability_index).cloned()),
                    effects.activation_definition,
                    prepared_notification.mana_spend_evidence.as_ref(),
                );
                if is_loyalty_ability {
                    game.record_loyalty_ability_activation(*source);
                }

                let linked_exile_owner = crate::linked_exile::LinkedExileOwner::capture_activation(
                    *source,
                    effects.linked_exile_pair,
                    source_snapshot
                        .ability_origins
                        .as_ref()
                        .and_then(|origins| origins.get(*ability_index)),
                );

                let source_number_owner = crate::linked_exile::LinkedExileOwner::capture(
                    *source,
                    effects.source_number_pair,
                    source_snapshot
                        .ability_origins
                        .as_ref()
                        .and_then(|origins| origins.get(*ability_index)),
                );
                let mut entry = StackEntry::ability(*source, player, effects.clone())
                    .with_provenance(activation_provenance)
                    .with_ability_index(*ability_index)
                    .with_activation_origin(
                        source_snapshot
                            .ability_origins
                            .as_ref()
                            .and_then(|origins| origins.get(*ability_index).cloned()),
                    )
                    .with_activation_definition(effects.activation_definition)
                    .with_activation_cost_has_x(activation_cost_has_x)
                    .with_activation_cost_has_tap(activation_cost_has_tap)
                    .with_source_info(source_stable_id, source_name)
                    .with_source_snapshot(source_snapshot)
                    .with_mana_usage_restrictions(
                        mana_usage_restrictions,
                        mana_source_chosen_creature_type,
                    )
                    .with_tagged_objects(granting_source_tags);
                entry.linked_exile_owner = linked_exile_owner;
                entry.source_number_owner = source_number_owner;
                game.try_push_to_stack(entry).map_err(crate::effects::ExecutionError::ContinuousDiscovery)?;
                game.finish_library_top_announcement(
                    crate::game_state::LibraryTopAnnouncement::Activation(activation_provenance),
                );
                let source_observation = activation_source_observation(
                    game,
                    *source,
                    prepared_notification.snapshot.as_ref(),
                );
                queue_prepared_activation_notification_with_outputs(
                    game,
                    trigger_queue,
                    &mut *decision_maker,
                    prepared_notification.with_snapshot(source_observation),
                )?;

                priority_after_player_action(game, &mut state.tracker, player);
                advance_priority_with_dm(game, trigger_queue, decision_maker)
            }
        }
        LegalAction::ActivateManaAbility {
            source,
            ability_index,
        } => {
            let player = game
                .turn
                .priority_player
                .ok_or_else(|| GameLoopError::InvalidState("No priority player".to_string()))?;
            let progress = begin_mana_ability_activation(
                game,
                trigger_queue,
                state,
                source,
                ability_index,
                player,
                decision_maker,
            )?;
            // CR 117.4: a completed mana ability activation is an action, so
            // passes before it don't combine with passes after it.
            if state.pending_mana_ability.is_none() && !decision_maker.awaiting_choice() {
                state.tracker.reset();
            }
            Ok(progress)
        }
        LegalAction::TurnFaceUp {
            creature_id,
            method,
        } => {
            let player = game
                .turn
                .priority_player
                .ok_or_else(|| GameLoopError::InvalidState("No priority player".to_string()))?;

            let action = crate::special_actions::SpecialAction::TurnFaceUp {
                permanent_id: *creature_id,
                method: *method,
            };
            crate::special_actions::can_announce(&action, game, player)
                .map_err(|e| GameLoopError::InvalidState(format!("Cannot turn face up: {e}")))?;
            let performed = finish_special_action_response(
                crate::special_actions::perform(action, game, player, &mut *decision_maker),
                game,
                decision_maker,
            )?;
            try_drain_pending_trigger_events(game, trigger_queue)?;

            // CR 116.3 / 117.3c / 117.4: the player retains priority, and the
            // action breaks any run of passes in succession.
            if performed {
                priority_after_player_action(game, &mut state.tracker, player);
            }
            advance_priority_with_dm(game, trigger_queue, decision_maker)
        }
        LegalAction::SpecialAction(special) => {
            let player = game
                .turn
                .priority_player
                .ok_or_else(|| GameLoopError::InvalidState("No priority player".to_string()))?;

            if crate::special_actions::can_begin(special, game, player, &mut *decision_maker)
                .is_ok()
            {
                let (result, mana_completion) = if matches!(
                    special,
                    crate::special_actions::SpecialAction::ActivateManaAbility { .. }
                ) {
                    match crate::special_actions::perform_with_mana_activation_outputs(
                        special.clone(),
                        game,
                        player,
                        &mut *decision_maker,
                    ) {
                        Ok(completed) => (Ok(()), completed),
                        Err(error) => (Err(error), None),
                    }
                } else {
                    (
                        crate::special_actions::perform(
                            special.clone(),
                            game,
                            player,
                            &mut *decision_maker,
                        ),
                        None,
                    )
                };
                let performed = finish_special_action_response(result, game, decision_maker)?;
                // CR 116.3 / 117.3c / 117.4: a special action or mana ability
                // breaks any run of passes in succession; the player keeps
                // priority.
                if performed {
                    priority_after_player_action(game, &mut state.tracker, player);
                }
                if performed
                    && matches!(
                        special,
                        crate::special_actions::SpecialAction::ActivateManaAbility { .. }
                    )
                {
                    queue_special_action_mana_completion_with_outputs(
                        game,
                        trigger_queue,
                        &mut *decision_maker,
                        mana_completion,
                    )?;
                }
            }

            // Player retains priority after special actions
            advance_priority_with_dm(game, trigger_queue, decision_maker)
        }
    }
}

/// Apply a replacement effect choice response.
///
/// When multiple replacement effects could apply to the same event,
/// the affected player must choose which one to apply first.
/// Reject a legacy choice that has no continuation for its originating
/// operation. Live replacement choices are replayed by their operation owner;
/// an event alone cannot authorize a damage/zone/draw commit or its additions.
pub(super) fn apply_replacement_choice_response(
    game: &mut GameState,
    _trigger_queue: &mut TriggerQueue,
    chosen_index: usize,
    _decision_maker: &mut impl DecisionMaker,
) -> Result<GameProgress, GameLoopError> {
    let pending = game
        .effect_store
        .pending_replacement_choice
        .as_ref()
        .ok_or_else(|| GameLoopError::InvalidState("No pending replacement choice".into()))?;
    if pending.applicable_effects.get(chosen_index).is_none() {
        return Err(GameLoopError::InvalidState(format!(
            "replacement effect choice index {chosen_index} is invalid",
        )));
    }
    Err(GameLoopError::InvalidState(
        "legacy replacement choice has no originating operation continuation; resume replacement choices through their operation owner".into(),
    ))
}

/// Apply a Targets response for a pending spell cast.
pub(super) fn apply_targets_response(
    game: &mut GameState,
    trigger_queue: &mut TriggerQueue,
    state: &mut PriorityLoopState,
    targets: &[Target],
    decision_maker: &mut impl DecisionMaker,
) -> Result<GameProgress, GameLoopError> {
    // Check for pending activation first
    if let Some(mut pending) = state.pending_activation.take() {
        let declaration = pending.counter_removal_declaration;
        if declaration.is_some() && decision_maker.awaiting_choice() {
            state.pending_activation = Some(pending);
            return Ok(GameProgress::Continue);
        }
        let result = (|| {
            if declaration.is_some() {
                if pending.stage != ActivationStage::ChoosingTargets {
                    return Err(GameLoopError::InvalidState(
                        "counter-bound targets arrived outside target announcement".into(),
                    ));
                }
                let current =
                    super::targeting::extract_target_requirements_with_modes_and_announcements(
                        game,
                        pending.effects.flattened_default_effects(),
                        pending.activator,
                        Some(pending.source),
                        pending.chosen_modes.as_deref(),
                        Some(&pending.tagged_objects),
                        declaration,
                    );
                if current.len() != 1
                    || targets.len() != 1
                    || !current[0].legal_targets.contains(&targets[0])
                {
                    return Err(GameLoopError::InvalidState(
                        "declared quantity no longer admits this target".into(),
                    ));
                }
            }
            let prompt_count = pending.active_target_requirement_count.max(1);
            let requirements = pending
                .remaining_requirements
                .iter()
                .take(prompt_count)
                .cloned()
                .collect::<Vec<_>>();
            let assignments =
                build_target_assignments(&requirements, targets, pending.chosen_targets.len())?;
            // Combine previously chosen targets with new ones
            pending.chosen_targets.extend(targets.iter().cloned());
            retain_announced_target_tags(game, &pending.chosen_targets, &requirements, &assignments, &mut pending.tagged_objects);
            retain_announced_target_controllers(game, &pending.chosen_targets, &assignments, &mut pending.tagged_objects);
            pending
                .chosen_target_assignments
                .extend(assignments.iter().cloned());
            if let Err(error) = append_target_distribution_requirements(
                game,
                pending.source,
                pending.activator,
                pending.x_value.and_then(|x| u32::try_from(x).ok()),
                None,
                &pending.tagged_objects,
                &pending.chosen_targets,
                &pending.chosen_target_assignments,
                &requirements,
                &assignments,
                &mut pending.pending_target_distributions,
            ) {
                state.rollback_action(game);
                return Err(error);
            }
            pending.remaining_requirements.drain(..requirements.len());
            pending.active_target_requirement_count = 0;

            if !pending.effect_driven {
                let announced = super::priority_cast::announced_activation_cost(&pending)?;
                let activated = &announced.ability;
                let facts = announced.facts.clone();
                // X was announced before targets (CR 602.2b, 601.2b); price the
                // cost with it locked so reductions apply to the X part too.
                let base_cost = if let Some(captured) =
                    super::priority_cast::pending_counter_declaration_cost(&pending)?
                {
                    captured
                } else {
                    match pending.x_value.and_then(|x| u32::try_from(x).ok()) {
                        Some(x) => super::priority_cast::activation_cost_with_locked_x(
                            &activated.mana_cost,
                            x,
                        ),
                        None => activated.mana_cost.clone(),
                    }
                };
                let base_cost = if pending.cost_reference_base.is_some() {
                    match base_cost.as_one_of() {
                        Some(branches) => branches
                            .get(pending.selected_alternative_cost.ok_or_else(|| {
                                GameLoopError::InvalidState(
                                    "reference price has no announced branch".into(),
                                )
                            })?)
                            .cloned()
                            .ok_or_else(|| {
                                GameLoopError::InvalidState(
                                    "announced reference branch is absent".into(),
                                )
                            })?,
                        None => base_cost,
                    }
                } else {
                    base_cost
                };
                let base_cost =
                    crate::cost::prospective_references::lock_activation_reference_cost(
                        game,
                        pending.source,
                        pending.activator,
                        &base_cost,
                        &pending.tagged_objects,
                        &pending.announced_cost_objects,
                        pending.x_value.map(|x| x as u32),
                    )
                    .map_err(|error| {
                        GameLoopError::InvalidState(format!(
                            "activation reference pricing: {error:?}"
                        ))
                    })?;
                let base_cost = if let Some(declaration) = declaration {
                    crate::cost::counter_declaration::lock(
                        game,
                        pending.source,
                        &base_cost,
                        declaration,
                    )
                    .map_err(|error| {
                        GameLoopError::InvalidState(format!(
                            "declared counter repricing: {error:?}"
                        ))
                    })?
                } else {
                    base_cost
                };
                let price = if pending.cost_reference_base.is_some() {
                    crate::decision::calculate_effective_activation_selected_branch_cost
                } else { crate::decision::calculate_effective_activation_total_cost_for_ability };
                let repriced = price(
                        game,
                        pending.activator,
                        pending.source,
                        &base_cost,
                        &pending.chosen_targets,
                        Some(&facts),
                    );
                let locked_cost = match repriced.kind() {
                    ironsmith_core::TotalCostKind::All(_) => repriced.clone(),
                    ironsmith_core::TotalCostKind::OneOf(branches) => {
                        pending.alternative_cost_branches = branches.clone();
                        let selected = pending.selected_alternative_cost.ok_or_else(|| {
                            GameLoopError::InvalidState(
                                "targets were chosen before an alternative activation cost"
                                    .to_string(),
                            )
                        })?;
                        branches.get(selected).cloned().ok_or_else(|| {
                            GameLoopError::InvalidState(format!(
                                "selected activation cost branch {selected} no longer exists"
                            ))
                        })?
                    }
                };
                assign_pending_activation_cost(game, &mut pending, &locked_cost, decision_maker)?;
            }

            pending.stage = if pending.remaining_requirements.is_empty() {
                stage_after_activation_announcements(&pending)
            } else {
                ActivationStage::ChoosingTargets
            };

            continue_activation(game, trigger_queue, state, pending, decision_maker)
        })();
        if result.is_err()
            && (declaration.is_some()
                || matches!(
                    &result,
                    Err(GameLoopError::ExecutionFailed(
                        crate::effects::ExecutionError::IncompleteEvidence(_)
                    ))
                ))
        {
            state.rollback_action(game);
        }
        return result;
    }

    let pending = state.pending_cast.take().ok_or_else(|| {
        GameLoopError::InvalidState("No pending cast for targets response".to_string())
    })?;

    let prompt_count = pending.active_target_requirement_count.max(1);
    let mut requirements = pending
        .remaining_requirements
        .iter()
        .take(prompt_count)
        .cloned()
        .collect::<Vec<_>>();
    if let Some(&Target::Player(player)) = targets.iter().find(|target| matches!(target, Target::Player(_)))
        && targets.iter().filter(|target| matches!(target, Target::Player(_))).count() == 1
    {
        for requirement in &mut requirements {
            if let Some(bound) = super::targeting::player_dependent_target_maximum(
                game, pending.spell_id, pending.caster, &requirement.spec, Some(player),
            ) {
                let cap = bound.saturating_add(requirement.additional_target_budget);
                requirement.max_targets = Some(requirement.max_targets.unwrap_or(cap).min(cap));
            }
        }
    }
    let assignments =
        match build_target_assignments(&requirements, targets, pending.chosen_targets.len()) {
            Ok(assignments) => assignments,
            Err(error) => {
                state.rollback_action(game);
                return Err(error);
            }
        };

    // Combine previously chosen targets with new ones
    let mut pending = pending;
    let extra_used:usize=requirements.iter().zip(&assignments).map(|(requirement,assignment)| {
        requirement.max_targets.map_or(0,|max|assignment.range.len().saturating_sub(max.saturating_sub(requirement.additional_target_budget)))
    }).sum();
    if let Some(chooser)=pending.active_target_chooser.take() {
        if let Some(remaining)=pending.additional_target_budgets.get_mut(&chooser) {
            *remaining=remaining.saturating_sub(extra_used);
        }
    }
    let mut all_targets = pending.chosen_targets.clone();
    all_targets.extend(targets.iter().cloned());
    pending
        .chosen_target_assignments
        .extend(assignments.iter().cloned());
    pending.chosen_targets = all_targets.clone();
    retain_announced_target_tags(game, &pending.chosen_targets, &requirements, &assignments, &mut pending.tagged_objects);
    retain_announced_target_controllers(game, &pending.chosen_targets, &assignments, &mut pending.tagged_objects);
    if let Err(error) = append_target_distribution_requirements(
        game,
        pending.spell_id,
        pending.caster,
        pending.x_value,
        Some(&pending.optional_costs_paid),
        &pending.tagged_objects,
        &pending.chosen_targets,
        &pending.chosen_target_assignments,
        &requirements,
        &assignments,
        &mut pending.pending_target_distributions,
    ) {
        state.rollback_action(game);
        return Err(error);
    }
    pending.remaining_requirements.drain(..requirements.len());
    pending.active_target_requirement_count = 0;

    if !pending.remaining_requirements.is_empty() {
        return continue_to_targets_or_mana_payment(
            game,
            trigger_queue,
            state,
            pending,
            decision_maker,
        );
    }

    // CR 601.2d announces divisions after targets and before total-cost locking.
    continue_cast_target_distributions_or_mana_payment(
        game,
        trigger_queue,
        state,
        pending,
        decision_maker,
    )
}

pub(super) fn apply_target_chooser_response(
    game: &mut GameState,
    trigger_queue: &mut TriggerQueue,
    state: &mut PriorityLoopState,
    choice: usize,
    decision_maker: &mut impl DecisionMaker,
) -> Result<GameProgress, GameLoopError> {
    if state
        .pending_activation
        .as_ref()
        .is_some_and(|pending| pending.stage == ActivationStage::ChoosingTargetChooser)
    {
        let mut pending = state
            .pending_activation
            .take()
            .expect("pending activation checked above");
        let chooser = pending
            .pending_target_chooser_candidates
            .get(choice)
            .copied()
            .ok_or_else(|| GameLoopError::InvalidState("Invalid target chooser".to_string()))?;
        pending.pending_target_chooser_candidates.clear();
        let requirement = pending.remaining_requirements.first_mut().ok_or_else(|| {
            GameLoopError::InvalidState("Missing delegated target requirement".to_string())
        })?;
        requirement.chooser = Some(crate::target::PlayerFilter::Specific(chooser));
        pending.stage = ActivationStage::ChoosingTargets;
        return continue_activation(game, trigger_queue, state, pending, decision_maker);
    }

    if state
        .pending_cast
        .as_ref()
        .is_some_and(|pending| pending.stage == CastStage::ChoosingTargetChooser)
    {
        let mut pending = state
            .pending_cast
            .take()
            .expect("pending cast checked above");
        let chooser = pending
            .pending_target_chooser_candidates
            .get(choice)
            .copied()
            .ok_or_else(|| GameLoopError::InvalidState("Invalid target chooser".to_string()))?;
        pending.pending_target_chooser_candidates.clear();
        let requirement = pending.remaining_requirements.first_mut().ok_or_else(|| {
            GameLoopError::InvalidState("Missing delegated target requirement".to_string())
        })?;
        requirement.chooser = Some(crate::target::PlayerFilter::Specific(chooser));
        pending.stage = CastStage::ChoosingTargets;
        return continue_to_targets_or_mana_payment(
            game,
            trigger_queue,
            state,
            pending,
            decision_maker,
        );
    }

    Err(GameLoopError::InvalidState(
        "No pending delegated target choice".to_string(),
    ))
}

/// Apply an X value response for a pending spell cast.
pub(super) fn apply_x_value_response(
    game: &mut GameState,
    trigger_queue: &mut TriggerQueue,
    state: &mut PriorityLoopState,
    x_value: u32,
    decision_maker: &mut impl DecisionMaker,
) -> Result<GameProgress, GameLoopError> {
    // Check for pending activation first
    if let Some(mut pending) = state.pending_activation.take() {
        if pending.stage == ActivationStage::ChoosingCostReduction {
            if let Err(error) = super::priority_cast::select_activation_cost_reduction(game, &mut pending, x_value, decision_maker) {
                state.pending_activation = Some(pending);
                return Err(error);
            }
            let result = continue_activation(game, trigger_queue, state, pending, decision_maker);
            if result.is_err() { state.rollback_action(game); }
            return result;
        }

        if pending.counter_removal_declaration.is_some()
            && pending.stage != ActivationStage::ChoosingCostReferences
        {
            state.pending_activation = Some(pending);
            return Err(GameLoopError::InvalidState(
                "counter declaration is locked; no numeric choice is pending".into(),
            ));
        }
        if pending.stage == ActivationStage::ChoosingCostReferences {
            if decision_maker.awaiting_choice() {
                state.pending_activation = Some(pending);
                return Ok(GameProgress::Continue);
            }
            let base = match super::priority_cast::pending_counter_declaration_cost(&pending) {
                Ok(Some(base)) => base,
                Ok(None) => {
                    state.pending_activation = Some(pending);
                    return Err(GameLoopError::InvalidState(
                        "number response has no counter declaration".into(),
                    ));
                }
                Err(error) => {
                    state.rollback_action(game);
                    return Err(error);
                }
            };
            if pending.counter_removal_declaration.is_some() {
                state.pending_activation = Some(pending);
                return Err(GameLoopError::InvalidState(
                    "counter amount was already declared".into(),
                ));
            }
            let declaration = match crate::cost::counter_declaration::declare(
                game,
                pending.source,
                &base,
                x_value,
            ) {
                Ok(declaration) => declaration,
                Err(error) => {
                    state.pending_activation = Some(pending);
                    return Err(GameLoopError::InvalidState(format!(
                        "counter declaration: {error:?}"
                    )));
                }
            };
            pending.counter_removal_declaration = Some(declaration);
            let result = continue_activation(game, trigger_queue, state, pending, decision_maker);
            if result.is_err() {
                state.rollback_action(game);
            }
            return result;
        }
        let announced = match super::priority_cast::announced_activation_cost(&pending) {
            Ok(announced) => announced,
            Err(error) => {
                state.rollback_action(game);
                return Err(error);
            }
        };
        let min_x = announced.ability.activation_x_minimum();
        let original = announced.ability.clone();
        let facts = announced.facts.clone();
        if x_value < min_x {
            state.pending_activation = Some(pending);
            return Err(GameLoopError::InvalidState(format!(
                "X must be at least {min_x} for this activation"
            )));
        }
        // Store the X value
        pending.x_value = Some(x_value as usize);
        if let Some(obj) = game.object_mut(pending.source) {
            obj.x_value = Some(x_value);
        }

        // CR 602.2b / 601.2f: with X announced, the total cost is determined
        // with X as generic mana, so generic reductions (Training Grounds,
        // Heartstone) and the one-mana floor apply to it.
        let activated = &original;
        if activated.mana_cost.as_all().is_none_or(|components| {
            components.iter().any(|component| {
                component.mana_cost_ref().is_some_and(|mana| mana.has_x())
                    || component
                        .dynamic_mana_cost_ref()
                        .is_some_and(|dynamic| dynamic.base.has_x())
            })
        }) {
            let locked =
                super::priority_cast::activation_cost_with_locked_x(&activated.mana_cost, x_value);
            let repriced = crate::decision::calculate_effective_activation_total_cost_for_ability(
                game,
                pending.activator,
                pending.source,
                &locked,
                &pending.chosen_targets,
                Some(&facts),
            );
            let locked_cost = match repriced.kind() {
                ironsmith_core::TotalCostKind::All(_) => Some(repriced.clone()),
                ironsmith_core::TotalCostKind::OneOf(branches) => pending
                    .selected_alternative_cost
                    .and_then(|selected| branches.get(selected).cloned()),
            };
            if let Some(locked_cost) = locked_cost {
                assign_pending_activation_cost(game, &mut pending, &locked_cost, decision_maker)?;
            }
        }

        // The initial target domains were captured before X was known.
        // Recompute the complete declarations now, so both the prompt and
        // its stored validation see the announced X (including nonmana X).
        pending.remaining_requirements =
            super::targeting::extract_target_requirements_with_modes_and_announcements(
                game,
                pending.effects.flattened_default_effects(),
                pending.activator,
                Some(pending.source),
                pending.chosen_modes.as_deref(),
                Some(&pending.tagged_objects),
                pending.counter_removal_declaration,
            );

        // Modes have already been announced. Continue with payment-symbol
        // announcements, targets, and the locked payment transaction.
        if !pending.pending_hybrid_pips.is_empty() {
            // Hybrid pips were populated at activation start
            pending.stage = ActivationStage::AnnouncingCost;
        } else if pending.hybrid_choices.is_empty() {
            // Check for hybrid pips now (in case X value changed the cost calculation)
            if let Some(ref mana_cost) = pending.mana_cost_to_pay {
                let pips_to_announce = get_pips_requiring_announcement(mana_cost);
                if !pips_to_announce.is_empty() {
                    pending.pending_hybrid_pips = pips_to_announce;
                    pending.stage = ActivationStage::AnnouncingCost;
                    return continue_activation(
                        game,
                        trigger_queue,
                        state,
                        pending,
                        decision_maker,
                    );
                }
            }
            pending.stage = stage_after_activation_announcements(&pending);
        } else {
            pending.stage = stage_after_activation_announcements(&pending);
        }

        return continue_activation(game, trigger_queue, state, pending, decision_maker);
    }

    // Otherwise handle pending cast
    let mut pending = state.pending_cast.take().ok_or_else(|| {
        GameLoopError::InvalidState(
            "No pending cast or activation for X value response".to_string(),
        )
    })?;

    if let Some(spell) = game.object(pending.spell_id)
        && let Some(values) = crate::decision::spell_defined_x_values(game, pending.caster, spell)
            .map_err(GameLoopError::ExecutionFailed)?
        && !values.contains(&x_value)
    {
        state.pending_cast = Some(pending);
        return Err(ResponseError::IllegalChoice("X must satisfy this spell's definition".into()).into());
    }
    if let Some((requirement, context)) = &pending.effect_spell_requirement
        && let Some(spell) = game.object(pending.spell_id)
    {
        let mut snapshot = crate::snapshot::ObjectSnapshot::from_object_with_calculated_characteristics(spell, game);
        snapshot.x_value = Some(x_value);
        if !requirement.matches_snapshot(&snapshot, context, game) {
            state.pending_cast = Some(pending);
            return Err(ResponseError::IllegalChoice("The resulting spell does not satisfy its cast permission".into()).into());
        }
    }
    // Store the X value
    pending.x_value = Some(x_value);
    if let Some(obj) = game.object_mut(pending.spell_id) {
        obj.x_value = Some(x_value);
    }

    // X can change a target's filter as well as a self-replacement's target
    // requirements. Re-read the complete program after announcing X and before
    // announcing targets (CR 601.2b-d).
    if let Some(requirements) = game
        .object(pending.spell_id)
        .and_then(|spell| spell.spell_effect.as_ref())
        .map(|program| {
            extract_target_requirements_from_program_with_modes(
                game,
                program,
                pending.caster,
                Some(pending.spell_id),
                pending.chosen_modes.as_deref(),
            )
        })
    {
        pending.remaining_requirements = requirements;
    }

    // Alternative/additional costs were announced before X; modes were too,
    // unless X was announced ahead of them.
    super::priority_cast::continue_after_x_announcement(
        game,
        trigger_queue,
        state,
        pending,
        decision_maker,
    )
}

// Cancel is an ordinary completed interaction after the special-action
// transaction restores its checkpoint, not a failed replay command.
fn finish_special_action_response(
    result: Result<(), crate::special_actions::ActionError>,
    game: &GameState,
    decision_maker: &mut impl DecisionMaker,
) -> Result<bool, GameLoopError> {
    match result {
        Ok(()) => Ok(true),
        Err(crate::special_actions::ActionError::Cancelled) => {
            decision_maker.on_action_cancelled(game, "Special action cancelled");
            Ok(false)
        }
        Err(crate::special_actions::ActionError::ExecutionFailure { error, .. }) => {
            Err(GameLoopError::ExecutionFailed(error))
        }
        Err(error) => Err(GameLoopError::InvalidState(format!(
            "Failed special action: {error}"
        ))),
    }
}

/// Record a target-dependent type choice before constructing the target menu.
pub(super) fn apply_creature_type_announcement_response(
    game: &mut GameState,
    trigger_queue: &mut TriggerQueue,
    state: &mut PriorityLoopState,
    choice: usize,
    decision_maker: &mut impl DecisionMaker,
) -> Result<GameProgress, GameLoopError> {
    let pending = state
        .pending_cast
        .as_ref()
        .filter(|pending| pending.stage == CastStage::ChoosingCreatureType)
        .ok_or_else(|| {
            GameLoopError::InvalidState("No pending creature-type announcement".into())
        })?;
    let subtype = game.subtypes_in_family(crate::types::SubtypeFamily::Creature)
        .get(choice)
        .copied()
        .filter(|subtype| {
            pending_spell_creature_type_options(game, pending)
                .is_some_and(|options| options.contains(subtype))
        })
        .ok_or_else(|| GameLoopError::InvalidState("Invalid creature-type announcement".into()))?;
    let mut pending = state.pending_cast.take().expect("validated pending cast");
    game.set_chosen_subtype(pending.spell_id, subtype);
    pending.remaining_requirements = game
        .object(pending.spell_id)
        .and_then(|spell| spell.spell_effect.as_ref())
        .map(|program| {
            extract_target_requirements_from_program_with_modes(
                game,
                program,
                pending.caster,
                Some(pending.spell_id),
                pending.chosen_modes.as_deref(),
            )
        })
        .unwrap_or_default();
    pending.stage = CastStage::ChoosingTargets;
    continue_to_targets_or_mana_payment(game, trigger_queue, state, pending, decision_maker)
}

#[cfg(test)]
mod replacement_ownerless_choice_contract_tests {
    use super::*;
    fn fixture(
        payload: bool,
    ) -> (
        GameState,
        TriggerQueue,
        PlayerId,
        crate::replacement::ReplacementEffectId,
    ) {
        let mut game = GameState::new(vec!["Alice".into(), "Bob".into()], 20);
        let alice = PlayerId::from_index(0);
        let source = game.create_object_from_card(
            &crate::card::CardBuilder::new(
                crate::ids::CardId::new(),
                "Legacy choice diagnostic source",
            )
            .card_types(vec![crate::types::CardType::Enchantment])
            .build(),
            alice,
            crate::zone::Zone::Battlefield,
        );
        let action = if payload {
            crate::replacement::ReplacementAction::Instead(vec![
                crate::effect::Effect::gain_life(2),
                crate::effect::Effect::lose_life(crate::effect::Value::X),
            ])
        } else {
            crate::replacement::ReplacementAction::Double
        };
        let shield = game.effect_store.replacement_effects.add_one_shot_effect(
            crate::replacement::ReplacementEffect::with_matcher(
                source,
                alice,
                crate::events::cards::matchers::WouldDrawCardMatcher::you(),
                action,
            ),
        );
        game.effect_store.pending_replacement_choice =
            Some(crate::game_state::PendingReplacementChoice {
                event: crate::events::Event::draw(alice, 1, true),
                applicable_effects: vec![shield],
                applied_effects: Default::default(),
                applied_effect_keys: Default::default(),
                player: alice,
            });
        game.take_pending_trigger_events();
        (game, TriggerQueue::new(), alice, shield)
    }
    fn check_response(index: usize, payload: bool) {
        let (mut game, mut queue, alice, shield) = fixture(payload);
        let ids = game.next_object_id_counter();
        let result = apply_replacement_choice_response(
            &mut game,
            &mut queue,
            index,
            &mut crate::decision::SelectFirstDecisionMaker,
        );
        assert!(
            matches!(result, Err(GameLoopError::InvalidState(_))),
            "an ownerless choice must not report successful event application"
        );
        assert!(
            game.effect_store.pending_replacement_choice.is_some(),
            "preserve invalid continuation for diagnosis and recovery"
        );
        assert!(
            game.effect_store
                .replacement_effects
                .get_effect(shield)
                .is_some()
        );
        assert_eq!(game.player(alice).unwrap().life, 20);
        assert_eq!(game.next_object_id_counter(), ids);
        assert!(game.take_pending_trigger_events().is_empty());
        assert!(queue.entries.is_empty());
    }
    #[test]
    fn resolved_ownerless_event_is_rejected_without_consumption() {
        check_response(0, false);
    }
    #[test]
    fn ownerless_payload_cannot_execute_or_swallow_errors() {
        check_response(0, true);
    }
    #[test]
    fn invalid_option_retains_pending_event() {
        check_response(1, false);
    }
    #[test]
    fn priority_cannot_offer_an_unresumable_choice() {
        let (mut game, mut queue, alice, shield) = fixture(false);
        let result = advance_priority_with_dm(
            &mut game,
            &mut queue,
            &mut crate::decision::SelectFirstDecisionMaker,
        );
        assert!(
            matches!(result, Err(GameLoopError::InvalidState(_))),
            "a pending event without an operation owner must fail before offering a choice"
        );
        assert!(game.effect_store.pending_replacement_choice.is_some());
        assert!(
            game.effect_store
                .replacement_effects
                .get_effect(shield)
                .is_some()
        );
        assert_eq!(game.player(alice).unwrap().life, 20);
        assert!(game.take_pending_trigger_events().is_empty());
        assert!(queue.entries.is_empty());
    }
}

#[cfg(test)]
mod sol_78_announced_participants {
    use super::*;
    #[test]
    fn participant_snapshot_precedes_cost_time_controller_changes() {
        let alice = PlayerId::from_index(0);
        let bob = PlayerId::from_index(1);
        let mut game = GameState::new(vec!["Alice".into(), "Bob".into()], 20);
        let card = crate::card::CardBuilder::new(crate::ids::CardId::new(), "Announcement witness")
            .card_types(vec![crate::types::CardType::Artifact]).build();
        let object = game.create_object_from_card(&card, alice, Zone::Battlefield);
        let mut filter = crate::filter::ObjectFilter::default();
        filter.target_controller_fixed_on_announcement = true;
        let spec = crate::target::ChooseSpec::Object(filter);
        let assignments = vec![crate::game_state::TargetAssignment { spec, range: 0..1 }];
        let targets = vec![Target::Object(object)];
        let mut retained = std::collections::HashMap::new();
        retain_announced_target_controllers(&game, &targets, &assignments, &mut retained);
        game.object_mut(object).unwrap().initial_controller = bob;
        let entry = StackEntry::new(object, alice).with_targets(targets)
            .with_target_assignments(assignments).with_tagged_objects(retained);
        game.push_to_stack(entry);
        let key = crate::tag::TagKey::from("__announced_target_controller_0__");
        assert_eq!(game.stack.last().unwrap().tagged_objects[&key][0].controller, alice);
    }
}

/// Shared numeric cast response for explicit commands and DecisionContext replay.
/// A target-count announcement must not be routed back into X selection.
pub(super) fn apply_cast_number_response(
    game: &mut GameState,
    trigger_queue: &mut TriggerQueue,
    state: &mut PriorityLoopState,
    value: u32,
    decision_maker: &mut impl DecisionMaker,
) -> Result<GameProgress, GameLoopError> {
        if state.pending_cast.as_ref().is_some_and(|pending|pending.pending_target_count.is_some()) {
            let mut pending=state.pending_cast.take().unwrap();
            let (index,original_max,maximum)=pending.pending_target_count.take().unwrap();
            let count=value as usize;
            if count<pending.remaining_requirements[index].min_targets || count>maximum {
                pending.pending_target_count=Some((index,original_max,maximum));
                state.pending_cast=Some(pending);
                return Err(GameLoopError::InvalidState("target count outside the offered range".into()));
            }
            let key=pending.chosen_target_assignments.len()+index;
            pending.announced_target_counts.insert(key,count);
            if let Some(chooser)=pending.active_target_chooser {
                let extra=original_max.map_or(0,|max|count.saturating_sub(max));
                if let Some(remaining)=pending.additional_target_budgets.get_mut(&chooser) {*remaining=remaining.saturating_sub(extra);}
            }
            let requirement=&mut pending.remaining_requirements[index];
            requirement.min_targets=count;requirement.max_targets=Some(count);requirement.additional_target_budget=0;
            return continue_to_targets_or_mana_payment(game,trigger_queue,state,pending,&mut *decision_maker);
        }
        return apply_x_value_response(game, trigger_queue, state, value, decision_maker);
}

