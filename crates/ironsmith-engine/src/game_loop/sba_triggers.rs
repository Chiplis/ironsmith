use super::*;
use crate::PlayerFilter;
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};

const JS_SAFE_INTEGER_MAX: u64 = 9_007_199_254_740_991;

// ============================================================================
// State-Based Actions Integration
// ============================================================================

/// Check and apply all state-based actions, generating trigger events.
///
/// This runs repeatedly until no more SBAs need to be applied.
/// Note: This version auto-keeps the first legend for legend rule violations.
/// Use `check_and_apply_sbas_with` to handle legend rule interactively.
pub fn check_and_apply_sbas(
    game: &mut GameState,
    trigger_queue: &mut TriggerQueue,
) -> Result<(), GameLoopError> {
    let mut dm = crate::decision::AutoPassDecisionMaker;
    check_and_apply_sbas_with(game, trigger_queue, &mut dm)
}

thread_local! {
    static SETTLING: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
}

/// Marks state-based actions and trigger placement for as long as it lives.
struct Settling;

impl Settling {
    fn begin() -> Self {
        SETTLING.with(|depth| depth.set(depth.get() + 1));
        Self
    }
}

impl Drop for Settling {
    fn drop(&mut self) {
        SETTLING.with(|depth| depth.set(depth.get() - 1));
    }
}

/// Whether the game is performing state-based actions or putting triggers on
/// the stack (CR 117.5). Neither happens while a spell, ability or special
/// action is being announced and paid for, so a decision maker that is asked
/// something now knows the last action is complete.
pub fn settling_between_actions() -> bool {
    SETTLING.with(|depth| depth.get() > 0)
}

/// Check and apply all state-based actions, generating trigger events.
///
/// This runs repeatedly until no more SBAs need to be applied.
/// Legend rule violations will prompt the decision maker for which legend to keep.
pub fn check_and_apply_sbas_with(
    game: &mut GameState,
    trigger_queue: &mut TriggerQueue,
    decision_maker: &mut dyn DecisionMaker,
) -> Result<(), GameLoopError> {
    check_and_apply_sbas_with_backup(game, trigger_queue, decision_maker, None)
}

/// A pass that has changed only the priority player can use the SBA
/// transaction's first-write checkpoint for the rest of the advance.
/// The pre-pass priority and zone cursor are restored by the pass owner.
pub(super) fn check_and_apply_sbas_with_backup(
    game: &mut GameState,
    trigger_queue: &mut TriggerQueue,
    decision_maker: &mut dyn DecisionMaker,
    pass_backup: Option<&mut Option<(GameState, TriggerQueue)>>,
) -> Result<(), GameLoopError> {
    if decision_maker.awaiting_choice() {
        return Ok(());
    }
    let _settling = Settling::begin();
    let (resource_root, resource_meter) = game.begin_token_resource_scope();
    let mut checkpoint = None;
    let mut result =
        check_and_apply_sbas_with_inner(game, trigger_queue, decision_maker, &mut checkpoint);
    if let Some(error) = game.token_resource_failure() {
        result = Err(GameLoopError::ExecutionFailed(error));
    }
    let pending = decision_maker.awaiting_choice();
    if let Some(backup) = pass_backup {
        // Only a failed or suspended operation needs both owners to
        // restore. The common empty pass leaves both checkpoints absent.
        *backup = if pending || result.is_err() {
            checkpoint.clone()
        } else {
            checkpoint.take()
        };
    }
    if (result.is_err() || pending)
        && let Some((before, queue)) = checkpoint
    {
        // Sector answers are an uncommitted choice continuation, not sector state.
        let pending_sectors = (pending && result.is_ok())
            .then(|| game.take_pending_sector_designations())
            .flatten();
        *game = before;
        *trigger_queue = queue;
        if let Some(choices) = pending_sectors {
            game.set_pending_sector_designations(choices);
        }
    }
    game.end_token_resource_scope(resource_root, &resource_meter);
    result
}

/// At a completed boundary the first trigger and SBA scans can run
/// before taking the rollback copy. Exclude all work that could move
/// an object, change an overlay, ask a question or enqueue an event
/// before those scans. A fixed point alone does not prove this.
fn sba_scans_are_first(game: &GameState, queue: &TriggerQueue) -> bool {
    queue.is_fully_empty()
        && game.trigger_stack_pass_is_empty()
        && game.effect_store.continuous_effects.effects().is_empty()
        && game.turn_store.pending_day_night_as_transforms.is_empty()
        && game
            .players
            .iter()
            .all(|p| game.active_dungeon(p.id).is_none())
        && game.battlefield.iter().all(|&id| {
            game.object(id)
                .is_none_or(|object| !object.is_bestow_overlay_active())
        })
}

fn check_and_apply_sbas_with_inner(
    game: &mut GameState,
    trigger_queue: &mut TriggerQueue,
    decision_maker: &mut dyn DecisionMaker,
    checkpoint: &mut Option<(GameState, TriggerQueue)>,
) -> Result<(), GameLoopError> {
    use crate::decisions::make_decision;
    use crate::rules::state_based::{
        StateBasedAction, StateBasedActionContext, apply_sector_designation_choices_from_group,
        apply_state_based_actions_with_legend_choices, check_state_based_actions_with_context,
        legend_rule_specs_from_actions,
    };

    let mut first_scan = sba_scans_are_first(game, trigger_queue);
    if first_scan {
        if let Some(error) = game.token_resource_failure() {
            return Err(GameLoopError::ExecutionFailed(error));
        }
        // Preserve range checks and the fixed-point validation oracle.
        game.refresh_continuous_state()
            .map_err(crate::effects::ExecutionError::ContinuousDiscovery)?;
    } else {
        *checkpoint = Some((game.clone(), trigger_queue.clone()));
        // CR 603.2, 603.10: events that already happened trigger against the game
        // as it was when they happened. Match them before any state-based action
        // (or the rule-driven changes below) changes it: a permanent that is about
        // to be put into a graveyard still sees them (Chandra, Fire Artisan dealt
        // lethal combat damage still triggers on her removed loyalty counters).
        try_drain_pending_trigger_events(game, trigger_queue)?;
        if !complete_trigger_class_choices_before_continuation(game, trigger_queue, decision_maker)?
        {
            return Ok(());
        }
        // Between actions every zone move has redirected the effects that follow
        // an object, so effects locked only to departed objects can go.
        game.remove_effects_with_retired_locked_targets();
        // Refresh continuous state (static ability effects and "can't" effect tracking)
        // before checking SBAs. This ensures the layer system is up to date.
        game.refresh_in_transaction()
            .map_err(crate::effects::ExecutionError::ContinuousDiscovery)?;
        // Day/night transformations happen outside any resolution; finish their
        // "As this transforms" choices before anyone receives priority.
        let awaiting_before = decision_maker.awaiting_choice();
        game.apply_pending_day_night_as_transforms(decision_maker)?;
        // Stop only for a choice those transforms just asked for.
        if !awaiting_before && decision_maker.awaiting_choice() {
            return Ok(());
        }
    }
    // CR 603.8: a state trigger triggers as soon as the game state matches
    // its condition, so it sees that state before state-based actions
    // (performed afterward) can change it.
    let (state_triggers, _) = crate::triggers::check_state_triggers(game, &trigger_queue.entries);
    if !state_triggers.is_empty() {
        first_scan = false;
        checkpoint.get_or_insert_with(|| (game.clone(), trigger_queue.clone()));
    }
    for trigger in state_triggers {
        trigger_queue.add(trigger);
    }
    let mut seen_mandatory_states = std::collections::HashSet::new();
    // A repeated state can only be detected from the second round on; the
    // first round's fingerprint is taken only then, from a copy of its state.
    let mut first_round: Option<(GameState, String)> = None;

    loop {
        if !std::mem::take(&mut first_scan) {
            if restore_unattached_bestow_creatures(game) {
                game.refresh_in_transaction()
                    .map_err(crate::effects::ExecutionError::ContinuousDiscovery)?;
            }
            // CR 704.5t: remove dungeons whose last room ability has left the stack.
            crate::effects::player::complete_finished_dungeons(game, trigger_queue)?;
            // Events since the previous check (the transforms above, sector
            // choices, dungeon completion) are matched before this check's
            // actions are performed (CR 603.2).
            try_drain_pending_trigger_events(game, trigger_queue)?;
            if !complete_trigger_class_choices_before_continuation(
                game,
                trigger_queue,
                decision_maker,
            )? {
                return Ok(());
            }
            game.refresh_in_transaction()
                .map_err(crate::effects::ExecutionError::ContinuousDiscovery)?;
        }
        let view = crate::derived_view::DerivedGameView::from_refreshed_state(game);
        let context = StateBasedActionContext::from_trigger_queue(trigger_queue);
        let actions = check_state_based_actions_with_context(game, &view, &context);
        let all_effects = view.effects_arc();
        drop(view);
        if actions.is_empty() {
            // These infallible clears commit the empty pass. No callback
            // can suspend after them, so the common case needs no copy.
            if let Some(error) = game.token_resource_failure() {
                return Err(GameLoopError::ExecutionFailed(error));
            }
            game.clear_pending_sector_designations();
            game.clear_empty_library_draw_attempts_since_sba();
            game.clear_deathtouch_damage_since_sba();
            break;
        }

        checkpoint.get_or_insert_with(|| (game.clone(), trigger_queue.clone()));
        // CR 704.5u requires every sector choice to be made against the same
        // pre-commit game state. Keep partial asynchronous answers in GameState
        // so the native priority loop and external/WASM driver resume the same
        // immutable proposal instead of replaying or partially committing it.
        let sector_action = actions.iter().find_map(|action| match action {
            StateBasedAction::SectorDesignationChoices { source, creatures } => {
                Some((*source, creatures.clone()))
            }
            _ => None,
        });
        if let Some((source, creatures)) = sector_action {
            seen_mandatory_states.clear();
            first_round = None;
            let mut pending = match game.take_pending_sector_designations() {
                Some(pending) if pending.source == source && pending.creatures == creatures => {
                    pending
                }
                _ => crate::game_state::PendingSectorDesignationState {
                    source,
                    creatures,
                    choices: Vec::new(),
                },
            };
            let options = crate::marker::SectorDesignation::ALL
                .into_iter()
                .enumerate()
                .map(|(index, sector)| {
                    crate::decisions::context::SelectableOption::new(index, sector.description())
                })
                .collect::<Vec<_>>();
            while pending.choices.len() < pending.creatures.len() {
                let (player, creature) = pending.creatures[pending.choices.len()];
                let name = game
                    .object(creature)
                    .map(|object| object.name.to_string())
                    .unwrap_or_else(|| "this creature".to_string());
                let context = crate::decisions::context::SelectOptionsContext::new(
                    player,
                    Some(pending.source),
                    format!("Choose a sector for {name}"),
                    options.clone(),
                    1,
                    1,
                );
                let index = decision_maker
                    .decide_options(game, &context)
                    .first()
                    .copied()
                    .unwrap_or(0);
                if decision_maker.awaiting_choice() {
                    game.set_pending_sector_designations(pending);
                    return Ok(());
                }
                pending.choices.push(
                    crate::marker::SectorDesignation::from_option_index(index)
                        .unwrap_or(crate::marker::SectorDesignation::Alpha),
                );
            }
            apply_sector_designation_choices_from_group(
                game,
                pending.source,
                &pending.creatures,
                &pending.choices,
            );
            continue;
        }
        game.clear_pending_sector_designations();

        // Handle legend rule decisions first
        let legend_specs = legend_rule_specs_from_actions(&actions);
        let had_legend_decisions = !legend_specs.is_empty();
        if had_legend_decisions {
            // A player choice participates in this procedure, so it cannot prove
            // a mandatory-action draw. Start a fresh candidate after the choice.
            seen_mandatory_states.clear();
            first_round = None;
        } else if seen_mandatory_states.is_empty() && first_round.is_none() {
            first_round = Some((game.clone(), format!("{actions:?}")));
        } else {
            if let Some((first_game, first_actions)) = first_round.take() {
                seen_mandatory_states
                    .insert(sba_control_fingerprint_with(&first_game, &first_actions));
            }
            let fingerprint = sba_control_fingerprint(game, &actions);
            if !seen_mandatory_states.insert(fingerprint) {
                return Err(GameLoopError::MandatoryLoopDraw);
            }
        }
        // CR 704.3: collect every legend-rule choice first, then perform the
        // chosen removals together with the rest of this check's actions.
        let mut legend_keeps = Vec::new();
        for (player, spec) in legend_specs {
            let legend_group = spec.legends.clone();
            let keep_id: ObjectId = make_decision(game, decision_maker, player, None, spec);
            if decision_maker.awaiting_choice() {
                // The prompt was only surfaced; committing the fallback here would
                // advance local state past a choice the replay log doesn't contain yet.
                return Ok(());
            }
            legend_keeps.push((keep_id, legend_group));
        }

        // Use the decision maker version to allow interactive replacement effect choices
        let applied = apply_state_based_actions_with_legend_choices(
            game,
            actions,
            &legend_keeps,
            all_effects.as_slice(),
            decision_maker,
        )
        .map_err(GameLoopError::ExecutionFailed)?;
        if decision_maker.awaiting_choice() {
            return Ok(());
        }
        game.clear_deathtouch_damage_since_sba();
        // SBA moves queue primitive ZoneChangeEvent via move_object; consume them now.
        drain_pending_trigger_events_with_dm(game, trigger_queue, decision_maker)?;
        if decision_maker.awaiting_choice() {
            return Ok(());
        }
        if !applied && !had_legend_decisions {
            break;
        }
    }

    let (state_triggers, active_state_triggers) =
        crate::triggers::check_state_triggers(game, &trigger_queue.entries);
    game.effect_store.active_state_trigger_conditions = active_state_triggers;
    for trigger in state_triggers {
        trigger_queue.add(trigger);
    }

    Ok(())
}

fn sba_control_fingerprint(
    game: &GameState,
    actions: &[crate::rules::state_based::StateBasedAction],
) -> u64 {
    sba_control_fingerprint_with(game, &format!("{actions:?}"))
}

fn sba_control_fingerprint_with(game: &GameState, actions_debug: &str) -> u64 {
    let mut hasher = DefaultHasher::new();
    actions_debug.to_string().hash(&mut hasher);
    format!("{:?}", game.players).hash(&mut hasher);
    format!("{:?}", game.turn).hash(&mut hasher);
    for object_id in game.object_ids_in_deterministic_order() {
        if let Some(object) = game.object(object_id) {
            format!("{object:?}").hash(&mut hasher);
        }
    }
    hasher.finish()
}

fn restore_unattached_bestow_creatures(game: &mut GameState) -> bool {
    let candidates = game
        .battlefield
        .iter()
        .copied()
        .filter(|&object_id| {
            let Some(object) = game.object(object_id) else {
                return false;
            };
            if !object.is_bestow_overlay_active() {
                return false;
            }
            match object.attached_to {
                None => true,
                Some(target) => {
                    !crate::effects::permanents::attachment_can_attach_to_target(
                        game, object_id, target,
                    ) || matches!(
                        target,
                        crate::object::AttachmentTarget::Object(attached_id)
                            if crate::targeting::has_protection_from_source(
                                game,
                                attached_id,
                                object_id,
                            )
                    )
                }
            }
        })
        .collect::<Vec<_>>();

    for object_id in &candidates {
        game.detach_object_from_current_target(*object_id);
        if let Some(object) = game.object_mut(*object_id) {
            object.end_bestow_cast_overlay();
        }
    }

    !candidates.is_empty()
}

/// Put triggered abilities from the queue onto the stack.
pub fn put_triggers_on_stack(
    game: &mut GameState,
    trigger_queue: &mut TriggerQueue,
) -> Result<(), GameLoopError> {
    let mut dm = crate::decision::AutoPassDecisionMaker;
    put_triggers_on_stack_with_dm(game, trigger_queue, &mut dm)
}

/// Put triggered abilities from the queue onto the stack with target selection.
///
/// This handles the full CR 603.3b flow, including the separate APNAP pass for
/// abilities whose trigger condition is another ability triggering.
pub fn put_triggers_on_stack_with_dm(
    game: &mut GameState,
    trigger_queue: &mut TriggerQueue,
    decision_maker: &mut dyn DecisionMaker,
) -> Result<(), GameLoopError> {
    if trigger_queue.is_fully_empty()
        && !decision_maker.awaiting_choice()
        && game.token_resource_failure().is_none()
        && game.trigger_stack_pass_is_empty()
    {
        // Keep scalar-domain validation and the CR 603.7b cleanup even
        // when there is nothing to stack. No fallible work follows cleanup.
        game.refresh_continuous_state()
            .map_err(crate::effects::ExecutionError::ContinuousDiscovery)?;
        game.clear_delayed_trigger_alternatives(None);
        return Ok(());
    }
    let _settling = Settling::begin();
    let (root, meter) = game.begin_token_resource_scope();
    let checkpoint = game.clone();
    let queue_checkpoint = trigger_queue.clone();
    let mut result = put_triggers_on_stack_with_dm_inner(game, trigger_queue, decision_maker);
    if let Some(error) = game.token_resource_failure() {
        result = Err(GameLoopError::ExecutionFailed(error));
    }
    if result.is_err() {
        game.restore_execution_checkpoint(checkpoint, false);
        *trigger_queue = queue_checkpoint;
    }
    game.end_token_resource_scope(root, &meter);
    result
}
fn put_triggers_on_stack_with_dm_inner(
    game: &mut GameState,
    trigger_queue: &mut TriggerQueue,
    decision_maker: &mut dyn DecisionMaker,
) -> Result<(), GameLoopError> {
    game.refresh_in_transaction().map_err(crate::effects::ExecutionError::ContinuousDiscovery)?;
    let mut announced_counts = std::collections::HashMap::<
        (crate::ids::ObjectId, crate::triggers::TriggerIdentity),
        u32,
    >::new();

    let mut forced_chain = Vec::new();
    loop {
        drain_pending_trigger_events_with_dm(game, trigger_queue, decision_maker)?;
        if decision_maker.awaiting_choice() {
            return Ok(());
        }
        // Hidden-information matches: the owner of a hidden card just drawn
        // answers its draw reveal window before triggers are put on the stack
        // (CR 702.94a: a miracle card triggers only if revealed as drawn).
        if resolve_pending_hidden_draw_reveals(game, trigger_queue, decision_maker)? {
            return Ok(());
        }
        if resolve_class_event_choices(game, trigger_queue, decision_maker)? { return Ok(()); }
        drain_ability_triggered_events(game, trigger_queue, &mut announced_counts)?;

        // Triggered mana abilities resolve immediately and never use the stack.
        resolve_triggered_mana_abilities_with_dm(game, trigger_queue, decision_maker)?;
        announced_counts.retain(|(source, trigger_identity), _| {
            trigger_queue
                .entries
                .iter()
                .any(|entry| entry.source == *source && entry.trigger_identity == *trigger_identity)
        });
        if decision_maker.awaiting_choice() {
            return Ok(());
        }

        // Immediate mana-trigger resolution can itself create events/triggers.
        if !game.effect_store.pending_trigger_events.is_empty()
            || trigger_queue.has_ability_triggered_events()
        {
            continue;
        }

        let mut ordinary = Vec::new();
        let mut triggered_by_ability = Vec::new();
        for trigger in trigger_queue.take_all() {
            if trigger.triggering_event.kind() == crate::events::EventKind::AbilityTriggered
                && !trigger.triggering_event.is_direct_trigger_invocation() {
                triggered_by_ability.push(trigger);
            } else {
                ordinary.push(trigger);
            }
        }

        if ordinary.is_empty() && triggered_by_ability.is_empty() {
            // Nothing is waiting to be stacked: no CR 603.7b choice is open.
            game.clear_delayed_trigger_alternatives(None);
            return Ok(());
        }

        // A compulsory target announcement can itself cause another
        // announcement before priority. The stack grows without resolving,
        // so checking only repeated resolutions misses this cycle.
        let forced = ordinary.first().and_then(|trigger| {
            if ordinary.len() != 1 || !triggered_by_ability.is_empty()
                || trigger.ability.intervening_if.is_some()
                || trigger.ability.choices.len() != 1
                || !matches!(trigger.ability.trigger.compiled_model().map(|model| &model.kind),
                    Some(ironsmith_core::trigger_model::TriggerKind::BecomesTargetedBySourceController { .. }))
            {
                return None;
            }
            let event = trigger.triggering_event.downcast::<crate::events::BecomesTargetedEvent>()?;
            if !event.by_ability { return None; }
            let effects = game.cached_continuous_effects_snapshot();
            let entry = triggered_to_stack_entry_with_effects(game, trigger, &effects);
            let mut requirements = target_requirements_from_explicit_choices(game, trigger, &entry);
            refresh_trigger_program_target_requirements(game, trigger, &entry, &mut requirements);
            let [requirement] = requirements.as_slice() else { return None; };
            let [Target::Object(target)] = requirement.legal_targets.as_slice() else { return None; };
            if requirement.min_targets != 1 || requirement.max_targets != Some(1)
                || !game.battlefield.contains(target)
                || !matches!(trigger.ability.effects.flattened_default_effects(), [effect]
                    if effect.target_selection_profile().is_some_and(|profile|
                        profile.spec == &trigger.ability.choices[0]))
            {
                return None;
            }
            Some((trigger.controller, trigger.source, trigger.trigger_identity,
                event.source, event.target.clone(), *target, sba_control_fingerprint_with(game, "")))
        });
        if let Some(link) = forced {
            if let Some(start) = forced_chain.iter().position(|previous| previous == &link) {
                forced_chain.push(link);
                game.mark_mandatory_loop_draw_for(forced_chain[start..].iter().map(|step| step.0));
                return Ok(());
            }
            forced_chain.push(link);
        } else {
            forced_chain.clear();
        }

        // First complete APNAP pass: trigger conditions other than another
        // ability triggering.
        if stack_trigger_pass(game, trigger_queue, decision_maker, ordinary)? {
            for trigger in triggered_by_ability {
                trigger_queue.requeue(trigger);
            }
            return Ok(());
        }

        // Second complete APNAP pass: all remaining trigger-on-trigger entries.
        if stack_trigger_pass(game, trigger_queue, decision_maker, triggered_by_ability)? {
            return Ok(());
        }
        announced_counts.clear();

        // Putting abilities on the stack (including target selection) can cause
        // new triggers. CR 603.3b requires another SBA/stacking cycle before
        // priority is granted.
        check_and_apply_sbas_with(game, trigger_queue, decision_maker)?;
        if decision_maker.awaiting_choice() {
            return Ok(());
        }
    }
}

/// Answer the pending draw reveal windows of hidden-information matches.
///
/// Every peer opens the same window for a hidden card drawn by an eligible
/// player (`GameState::note_hidden_draw_for_reveal_window`) and asks its owner
/// whether to reveal it. The owner's answer names the card with a public
/// selection reveal policy, so the peer front end opens its identity on every
/// peer before replaying the answer; then every engine re-checks the draw for
/// that card's own hand-functioning triggers (Miracle) identically. Declining
/// keeps the card private and triggers nothing, as a declined miracle reveal.
///
/// Returns true when the window is awaiting the owner's answer.
fn resolve_pending_hidden_draw_reveals(
    game: &mut GameState,
    trigger_queue: &mut TriggerQueue,
    decision_maker: &mut dyn DecisionMaker,
) -> Result<bool, GameLoopError> {
    // Enclosing setup must neither consume existing trigger offers nor finish
    // deferred disclosures under a different observation policy.
    if game.action_observations_suppressed() {
        return Ok(false);
    }
    // "Reveal the first card you draw each turn" reveals deferred from a
    // draw step come first: a card they open publicly no longer needs its own
    // Miracle question below.
    while let Some(deferred) = game.next_pending_hidden_automatic_draw_reveal() {
        let pending = deferred.reveal;
        let revealed = if game.hidden_identity_is_private(pending.card) {
            let Some(revealed) = game.reveal_private_hidden_cards_publicly(
                decision_maker,
                pending.player,
                pending.source,
                &[pending.card],
                crate::effects::cards::hidden_automatic_draw_reveal_description(pending.optional),
                pending.optional,
            ) else {
                return Ok(true);
            };
            revealed.contains(&pending.card)
        } else if pending.optional {
            let candidate =
                crate::effects::cards::automatic_draw_reveal_candidate_for_pending(game, &pending);
            let accepted = decision_maker.decide_boolean(
                game,
                &crate::effects::cards::automatic_draw_reveal_boolean_context(&candidate),
            );
            if decision_maker.awaiting_choice() {
                return Ok(true);
            }
            accepted
        } else {
            true
        };
        game.finish_pending_hidden_automatic_draw_reveal(&pending);
        if !revealed {
            continue;
        }
        game.refresh_continuous_state().map_err(crate::effects::ExecutionError::ContinuousDiscovery)?;
        let candidate =
            crate::effects::cards::automatic_draw_reveal_candidate_for_pending(game, &pending);
        let event = crate::effects::cards::emit_automatic_draw_reveal_event(
            game,
            decision_maker,
            &candidate,
            deferred.parent_provenance,
        )?;
        if !deferred.observations_suppressed {
            queue_triggers_from_event(game, trigger_queue, event, true);
        }
    }

    while let Some(pending) = game.next_pending_hidden_draw_reveal() {
        let (player, card) = (pending.player, pending.card);
        if pending.announcement_deferred {
            let mut drawn = pending.event.downcast::<crate::events::CardsDrawnEvent>()
                .expect("pending draw reveal retains its draw event").clone();
            let captured = match &drawn.miracle {
                Some(crate::events::other::MiracleDrawDecision::Deferred(captured)) => captured.as_deref(),
                _ => None,
            };
            let Some(decision) = crate::effects::cards::choose_deferred_miracle_as_drawn(game, card, player, captured, decision_maker)? else {
                return Ok(true);
            };
            drawn.miracle = Some(decision);
            game.finish_pending_hidden_draw_reveal(card);
            for reveal in crate::effects::cards::miracle_reveal_event(game, &drawn, pending.event.provenance(), decision_maker)? {
                queue_triggers_from_event(game, trigger_queue, reveal, true);
            }
            let event = TriggerEvent::new_with_provenance(drawn, pending.event.provenance());
            for trigger in crate::triggers::check_triggers(game, &event) {
                if trigger.source == card { trigger_queue.add(trigger); }
            }
            continue;
        }
        // Already opened publicly by another owner-answered reveal of this
        // draw: re-check its draw triggers without asking again.
        let revealed = if game.hidden_identity_is_private(card) {
            let Some(revealed) = game.reveal_private_hidden_cards_publicly(
                decision_maker,
                player,
                card,
                &[card],
                "You may reveal the first card you drew this turn as you draw it (Miracle)",
                true,
            ) else {
                return Ok(true);
            };
            revealed.contains(&card)
        } else {
            game.is_publicly_revealed_hidden_card(card)
        };
        game.finish_pending_hidden_draw_reveal(card);
        if !revealed {
            continue;
        }
        game.refresh_continuous_state().map_err(crate::effects::ExecutionError::ContinuousDiscovery)?;
        for trigger in crate::triggers::check_triggers(game, &pending.event) {
            // Every other source already saw the original draw event.
            if trigger.source == card {
                trigger_queue.add(trigger);
            }
        }
    }
    Ok(false)
}

fn drain_ability_triggered_events(
    game: &mut GameState,
    trigger_queue: &mut TriggerQueue,
    announced_counts: &mut std::collections::HashMap<
        (crate::ids::ObjectId, crate::triggers::TriggerIdentity),
        u32,
    >,
) -> Result<(), GameLoopError> {
    let mut seen_generations = std::collections::HashSet::new();
    loop {
        let pending = trigger_queue.take_ability_triggered_events();
        if pending.is_empty() {
            for entry in &mut trigger_queue.entries {entry.triggering_event.mark_trigger_entry_announced();}
            return Ok(());
        }

        let pending = pending
            .into_iter()
            .filter_map(|(event, trigger_limit)| {
                let ability_event = event.downcast::<crate::events::AbilityTriggeredEvent>()?;
                if !trigger_limit.is_empty() {
                    let key = (ability_event.source, ability_event.trigger_identity);
                    let announced = announced_counts.get(&key).copied().unwrap_or(0);
                    for limit in trigger_limit {
                        let (already_fired, maximum) = match limit {
                            crate::ConditionExpr::MaxTimesEachTurn(maximum) => (game.trigger_fire_count_this_turn(key.0, key.1), maximum),
                            crate::ConditionExpr::MaxTriggersPerObject(maximum) => (game.trigger_fire_count_per_object(key.0, key.1), maximum),
                            _ => unreachable!("queue retains only typed trigger limits"),
                        };
                        if already_fired.saturating_add(announced) >= maximum { return None; }
                    }
                    let tally = announced_counts.entry(key).or_default();
                    *tally = tally.saturating_add(1);
                }
                Some(event)
            })
            .collect::<Vec<_>>();

        let generation = pending
            .iter()
            .filter_map(|event| event.downcast::<crate::events::AbilityTriggeredEvent>())
            .map(|event| (event.source_stable_id, event.trigger_identity))
            .collect::<std::collections::HashSet<_>>();
        if generation
            .iter()
            .any(|identity| seen_generations.contains(identity))
        {
            return Err(GameLoopError::MandatoryLoopDraw);
        }
        seen_generations.extend(generation);

        for event in pending {
            let parent = game.ensure_trigger_event_provenance(event);
            let provenance = game.alloc_child_event_provenance(
                parent.provenance(),
                crate::events::EventKind::AbilityTriggered,
            );
            queue_triggers_from_event(
                game,
                trigger_queue,
                parent.with_provenance(provenance),
                true,
            );
        }
    }
}

/// Stack one CR 603.3b APNAP pass. Returns true when an interactive decision
/// paused the pass and all unstacked entries were restored without re-emitting
/// their AbilityTriggered events.
fn stack_trigger_pass(
    game: &mut GameState,
    trigger_queue: &mut TriggerQueue,
    decision_maker: &mut dyn DecisionMaker,
    triggers: Vec<TriggeredAbilityEntry>,
) -> Result<bool, GameLoopError> {
    if triggers.is_empty() {
        return Ok(false);
    }

    let Some(triggers) =
        choose_delayed_trigger_events(game, decision_maker, triggers, trigger_queue)
    else {
        return Ok(true);
    };

    // Group triggers by controller, then let each controller order their own
    // simultaneous triggers before applying APNAP stack placement.
    let mut grouped: std::collections::HashMap<PlayerId, Vec<TriggeredAbilityEntry>> =
        std::collections::HashMap::new();

    for trigger in triggers {
        // CR 800.4d: triggered abilities controlled by a player who left the
        // game are never put onto the stack.
        if game
            .player(trigger.controller)
            .is_some_and(|player| player.is_in_game())
        {
            let decision_player = game
                .primary_player_for(trigger.controller)
                .unwrap_or(trigger.controller);
            grouped.entry(decision_player).or_default().push(trigger);
        }
    }

    let controller_order = players_in_apnap_order(game);

    for (controller_index, controller) in controller_order.iter().copied().enumerate() {
        let Some(triggers) = grouped.remove(&controller) else {
            continue;
        };
        let ordered = order_triggers_for_controller(game, decision_maker, controller, triggers);
        if decision_maker.awaiting_choice() {
            for trigger in ordered {
                trigger_queue.requeue(trigger);
            }
            for remaining_controller in controller_order.iter().copied().skip(controller_index + 1)
            {
                if let Some(remaining_triggers) = grouped.remove(&remaining_controller) {
                    for trigger in remaining_triggers {
                        trigger_queue.requeue(trigger);
                    }
                }
            }
            return Ok(true);
        }
        let ordered_for_stacking: Vec<_> = ordered.into_iter().rev().collect();
        for (index, trigger) in ordered_for_stacking.iter().enumerate() {
            if !can_stack_trigger_this_turn(game, trigger) {
                continue;
            }

            let origin_marker = game.grand_melee().map(|state| state.focused_marker());
            let destination_marker =
                match grand_melee_trigger_stack_destination(game, decision_maker, trigger) {
                    TriggerStackDestination::Selected(marker) => marker,
                    TriggerStackDestination::AwaitingChoice => {
                        for deferred in ordered_for_stacking.iter().skip(index).rev() {
                            trigger_queue.requeue(deferred.clone());
                        }
                        for remaining_controller in
                            controller_order.iter().copied().skip(controller_index + 1)
                        {
                            if let Some(remaining_triggers) = grouped.remove(&remaining_controller)
                            {
                                for trigger in remaining_triggers {
                                    trigger_queue.requeue(trigger);
                                }
                            }
                        }
                        return Ok(true);
                    }
                };
            if destination_marker != origin_marker {
                game.select_grand_melee_turn_marker(
                    destination_marker.expect("Grand Melee destination marker"),
                )
                .expect("eligible Grand Melee trigger destination remains active");
            }
            if let Some(entry) = create_triggered_stack_entry_with_targets(
                game,
                trigger,
                decision_maker,
                trigger_queue,
            ) {
                if decision_maker.awaiting_choice() {
                    if destination_marker != origin_marker
                        && let Some(origin_marker) = origin_marker
                    {
                        game.select_grand_melee_turn_marker(origin_marker)
                            .expect("original Grand Melee trigger lane remains active");
                    }
                    for deferred in ordered_for_stacking.iter().skip(index).rev() {
                        trigger_queue.requeue(deferred.clone());
                    }
                    for remaining_controller in
                        controller_order.iter().copied().skip(controller_index + 1)
                    {
                        if let Some(remaining_triggers) = grouped.remove(&remaining_controller) {
                            for trigger in remaining_triggers {
                                trigger_queue.requeue(trigger);
                            }
                        }
                    }
                    return Ok(true);
                }
                game.record_trigger_fired(trigger.source, trigger.trigger_identity);
                let targets = entry.targets.clone();
                let object_id = entry.object_id;
                let controller = entry.controller;
                let provenance = entry.provenance;
                let random_target_entry = entry.target_assignments.iter()
                    .any(|assignment| crate::targeting::spec_selects_targets_at_random(&assignment.spec))
                    .then(|| entry.clone());
                game.try_push_to_stack(entry).map_err(crate::effects::ExecutionError::ContinuousDiscovery)?;
                queue_becomes_targeted_events(
                    game,
                    trigger_queue,
                    &targets,
                    object_id,
                    controller,
                    true,
                    provenance,
                );
                if let Some(entry) = random_target_entry {
                    super::targeting::queue_random_target_selection_event(game, trigger_queue, &entry);
                }
                if destination_marker != origin_marker
                    && let Some(origin_marker) = origin_marker
                {
                    game.select_grand_melee_turn_marker(origin_marker)
                        .expect("original Grand Melee trigger lane remains active");
                }
            } else if decision_maker.awaiting_choice() {
                if destination_marker != origin_marker
                    && let Some(origin_marker) = origin_marker
                {
                    game.select_grand_melee_turn_marker(origin_marker)
                        .expect("original Grand Melee trigger lane remains active");
                }
                for deferred in ordered_for_stacking.iter().skip(index).rev() {
                    trigger_queue.requeue(deferred.clone());
                }
                for remaining_controller in
                    controller_order.iter().copied().skip(controller_index + 1)
                {
                    if let Some(remaining_triggers) = grouped.remove(&remaining_controller) {
                        for trigger in remaining_triggers {
                            trigger_queue.requeue(trigger);
                        }
                    }
                }
                return Ok(true);
            } else if destination_marker != origin_marker
                && let Some(origin_marker) = origin_marker
            {
                game.select_grand_melee_turn_marker(origin_marker)
                    .expect("original Grand Melee trigger lane remains active");
            }
        }
    }

    Ok(false)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum TriggerStackDestination {
    Selected(Option<u32>),
    AwaitingChoice,
}

/// Apply CR 807.5b before targets are chosen so the selected marker's range
/// and stack objects define the legal target set. A causal stack object always
/// binds the trigger to its own lane; otherwise a controller with priority for
/// multiple marker stacks explicitly chooses one.
fn grand_melee_trigger_stack_destination(
    game: &GameState,
    decision_maker: &mut dyn DecisionMaker,
    trigger: &TriggeredAbilityEntry,
) -> TriggerStackDestination {
    let Some(state) = game.grand_melee() else {
        return TriggerStackDestination::Selected(None);
    };

    if let Some(marker) = game.grand_melee_stack_marker_for_cause(
        trigger.triggering_event.source_object(),
        trigger.triggering_event.provenance(),
    ) {
        return TriggerStackDestination::Selected(Some(marker));
    }

    let markers = game.grand_melee_priority_markers_for(trigger.controller);
    match markers.as_slice() {
        [] => TriggerStackDestination::Selected(Some(state.focused_marker())),
        [marker] => TriggerStackDestination::Selected(Some(*marker)),
        _ => {
            let options = markers
                .iter()
                .enumerate()
                .map(|(index, marker)| {
                    crate::decisions::context::SelectableOption::new(
                        index,
                        format!("Turn marker {marker} stack"),
                    )
                })
                .collect();
            let context = crate::decisions::context::SelectOptionsContext::new(
                trigger.controller,
                Some(trigger.source),
                format!(
                    "Choose the Grand Melee stack for {}'s triggered ability",
                    trigger.source_name
                ),
                options,
                1,
                1,
            );
            let selected = decision_maker
                .decide_options(game, &context)
                .first()
                .copied()
                .unwrap_or(0);
            if decision_maker.awaiting_choice() {
                TriggerStackDestination::AwaitingChoice
            } else {
                TriggerStackDestination::Selected(Some(
                    markers.get(selected).copied().unwrap_or(markers[0]),
                ))
            }
        }
    }
}

/// This is an instruction continuation boundary, not a priority grant. Freeze
/// choices at event capture, ask the real player now, then capture notifications
/// for only the selected programs before the next instruction can change them.
pub(crate) fn complete_trigger_class_choices_before_continuation(
 game:&mut GameState,queue:&mut TriggerQueue,dm:&mut dyn DecisionMaker,
)->Result<bool,crate::effects::ExecutionError> {
 if !game.effect_store.pending_trigger_class_choices.is_empty() {
  let mut older=std::mem::take(&mut game.effect_store.pending_trigger_class_choices);
  older.append(&mut queue.class_event_choices);queue.class_event_choices=older;
 }
 if queue.class_event_choices.is_empty(){return Ok(true);}
 let convert=|error|match error {GameLoopError::ExecutionFailed(error)=>error,
  error=>crate::effects::ExecutionError::Impossible(error.to_string())};
 let mut announced=std::collections::HashMap::new();let mut steps=0u32;
 loop {
  if resolve_class_event_choices(game,queue,dm).map_err(convert)? {return Ok(false);}
  // Notifications use their ordinary capture owner, retaining observer LKI;
  // the selected programs themselves still wait for normal stack placement.
  drain_ability_triggered_events(game,queue,&mut announced).map_err(convert)?;
  if queue.class_event_choices.is_empty(){return Ok(true);}
  steps+=1;if steps>10000 {return Err(crate::effects::ExecutionError::ResourceLimitExceeded {
   resource:"trigger-program event continuations",requested:u128::from(steps),maximum:10000});}
 }
}

/// Complete the source-authored choice before publishing any ability-trigger
/// notification. A suspended answer leaves every immutable candidate in place.
fn resolve_class_event_choices(game:&mut GameState,queue:&mut TriggerQueue,dm:&mut dyn DecisionMaker)
 ->Result<bool,GameLoopError> {
 while !queue.class_event_choices.is_empty() {
  let order=players_in_apnap_order(game);
  let first=&queue.class_event_choices[0].event;
  let batch=first.simultaneous_batch();let occurrence=first.occurrence_key();
  let index=queue.class_event_choices.iter().enumerate()
   .filter(|(_,choice)|if let Some(batch)=batch {choice.event.simultaneous_batch()==Some(batch)} else {choice.event.occurrence_key()==occurrence})
   .min_by_key(|(index,choice)|(order.iter().position(|player|*player==choice.controller).unwrap_or(usize::MAX),*index))
   .map(|(index,_)|index).unwrap();
  let choice=&queue.class_event_choices[index];
  if !game.player(choice.controller).is_some_and(|player|player.is_in_game()) {queue.class_event_choices.remove(index);continue;}
  if !choice.automatic&&!dm.answers_player_choices() {
   return Err(GameLoopError::ExecutionFailed(crate::effects::ExecutionError::IncompleteEvidence(
    "source-authored trigger selection requires a player decision channel".into())));
  }
  let maximum=(choice.maximum as usize).min(choice.candidates.len());
  let options=choice.candidates.iter().enumerate().map(|(index,copies)| {
   let entry=&copies[0];
   crate::decisions::context::SelectableOption::new(index,describe_trigger_for_ordering(game,entry))
    .with_object(entry.source)
  }).collect();
  let context=crate::decisions::context::SelectOptionsContext::new(choice.controller,choice.event.object_id(),
   format!("Choose {} {} triggered program{}",if choice.optional {format!("up to {maximum}")} else {maximum.to_string()},choice.class,
    if maximum==1 {""} else {"s"}),options,if choice.optional {0} else {maximum},maximum);
  let selected=if choice.automatic {(0..maximum).collect()} else {dm.decide_options(game,&context)};
  if dm.awaiting_choice() {return Ok(true);}
  if selected.len()>maximum || (!choice.optional&&selected.len()<maximum) {
   return Err(GameLoopError::ExecutionFailed(crate::effects::ExecutionError::InvalidTarget));
  }
  let mut seen=std::collections::HashSet::new();let mut entries=Vec::new();
  for index in selected {
   if !seen.insert(index) {return Err(GameLoopError::ExecutionFailed(crate::effects::ExecutionError::InvalidTarget));}
   let copies=choice.candidates.get(index).ok_or(crate::effects::ExecutionError::InvalidTarget)?;
   entries.extend(copies.iter().cloned());
  }
  queue.class_event_choices.remove(index);
  for entry in entries {queue.add(entry);}
 }
 Ok(false)
}

fn players_in_apnap_order(game: &GameState) -> Vec<PlayerId> {
    if game.shared_team_turns_enabled() {
        return game
            .team_apnap_player_order()
            .into_iter()
            .filter_map(|player| {
                let team = game.team_index_for(player)?;
                game.primary_player_for_team(team)
            })
            .fold(Vec::new(), |mut players, player| {
                if !players.contains(&player) {
                    players.push(player);
                }
                players
            });
    }
    if game.turn_store.turn_order.is_empty() {
        return Vec::new();
    }

    let start = game
        .turn_store
        .turn_order
        .iter()
        .position(|&player_id| player_id == game.turn.active_player)
        .unwrap_or(0);

    (0..game.turn_store.turn_order.len())
        .filter_map(|offset| {
            let player_id =
                game.turn_store.turn_order[(start + offset) % game.turn_store.turn_order.len()];
            game.player(player_id)
                .filter(|player| player.is_in_game())
                .map(|_| player_id)
        })
        .collect()
}

fn describe_trigger_for_ordering(game: &GameState, trigger: &TriggeredAbilityEntry) -> String {
    // A trigger's own `display()` still falls back to a structural rendering for
    // some condition-qualified triggers. Drop that line rather than let it cost
    // the whole label at the display boundary.
    let trigger_text = trigger.ability.trigger.display();
    let trigger_text =
        if crate::runtime_display::effect_sentences::looks_like_compiled_structure(&trigger_text) {
            String::new()
        } else {
            trigger_text
        };
    // The ability's own printed sentences, never the compiled structure: these
    // labels are what a player picks a trigger order from.
    // An engine-created trigger (warp, dash) carries its own rules text, which
    // already names its timing; it stands alone.
    if let Some(text) = trigger.ability.effects.display_text.as_deref() {
        return format!("{}\n{}", trigger.source_name, text);
    }
    let effect_text = crate::runtime_display::effect_sentences::effect_summary_text(
        game,
        trigger.source,
        trigger.source_snapshot.as_ref(),
        None,
        &trigger.ability.effects,
    )
    .unwrap_or_default();
    let detail = if !trigger_text.trim().is_empty() && !effect_text.trim().is_empty() {
        format!("{trigger_text}\n{effect_text}")
    } else if !effect_text.trim().is_empty() {
        effect_text
    } else if !trigger_text.trim().is_empty() {
        trigger_text
    } else {
        "Triggered ability".to_string()
    };

    format!("{}\n{}", trigger.source_name, detail)
}

fn uniquify_trigger_labels(labels: &mut [String]) {
    let mut totals = std::collections::HashMap::<String, usize>::new();
    for label in labels.iter() {
        let tally = totals.entry(label.clone()).or_insert(0);
        *tally = tally.saturating_add(1);
    }

    let mut seen = std::collections::HashMap::<String, usize>::new();
    for label in labels.iter_mut() {
        let total = totals.get(label).copied().unwrap_or(0);
        if total <= 1 {
            continue;
        }
        let ordinal = seen.entry(label.clone()).or_insert(0);
        *ordinal += 1;
        label.push_str(&format!("\nTrigger {}", *ordinal));
    }
}

/// CR 603.7b: a one-shot delayed triggered ability whose trigger event
/// occurred more than once simultaneously triggers once; its controller
/// chooses which event caused it. Returns `None` (with every trigger
/// requeued) while that choice is still unanswered.
fn choose_delayed_trigger_events(
    game: &mut GameState,
    decision_maker: &mut dyn DecisionMaker,
    triggers: Vec<TriggeredAbilityEntry>,
    trigger_queue: &mut TriggerQueue,
) -> Option<Vec<TriggeredAbilityEntry>> {
    let mut chosen = Vec::with_capacity(triggers.len());
    let mut remaining = triggers.into_iter();
    while let Some(trigger) = remaining.next() {
        let Some(alternatives) = game
            .delayed_trigger_alternatives(&trigger)
            .filter(|alternatives| alternatives.len() > 1)
            .map(<[TriggeredAbilityEntry]>::to_vec)
        else {
            chosen.push(trigger);
            continue;
        };
        let options = alternatives
            .iter()
            .enumerate()
            .map(|(index, alternative)| {
                let event = &alternative.triggering_event;
                let label = event
                    .snapshot()
                    .map(|snapshot| format!("{}: {}", snapshot.name, event.display()))
                    .unwrap_or_else(|| event.display());
                crate::decisions::DisplayOption::new(index, label)
            })
            .collect::<Vec<_>>();
        let source = game
            .object(trigger.source)
            .map(|_| trigger.source)
            .or_else(|| game.find_object_by_stable_id(trigger.source_stable_id))
            .unwrap_or(trigger.source);
        let spec = crate::decisions::ChoiceSpec::new(source, options, 1, 1);
        let response: Vec<usize> = crate::decisions::make_decision(
            game,
            decision_maker,
            trigger.controller,
            Some(source),
            spec,
        );
        if decision_maker.awaiting_choice() {
            for trigger in chosen
                .into_iter()
                .chain(std::iter::once(trigger))
                .chain(remaining)
            {
                trigger_queue.requeue(trigger);
            }
            return None;
        }
        game.clear_delayed_trigger_alternatives(Some(&trigger));
        let index = response
            .first()
            .copied()
            .filter(|index| *index < alternatives.len())
            .unwrap_or(0);
        chosen.push(alternatives[index].clone());
    }
    Some(chosen)
}

fn order_triggers_for_controller(
    game: &GameState,
    decision_maker: &mut dyn DecisionMaker,
    decision_player: PlayerId,
    triggers: Vec<TriggeredAbilityEntry>,
) -> Vec<TriggeredAbilityEntry> {
    if triggers.len() <= 1 {
        return triggers;
    }

    let description = "Order triggered abilities. The leftmost item becomes the top of your stack.";
    let mut labels: Vec<String> = triggers
        .iter()
        .map(|trigger| describe_trigger_for_ordering(game, trigger))
        .collect();
    uniquify_trigger_labels(&mut labels);

    let items: Vec<(ObjectId, String)> = labels
        .into_iter()
        .enumerate()
        .map(|(index, label)| {
            (
                ObjectId::from_raw(JS_SAFE_INTEGER_MAX.saturating_sub(index as u64)),
                label,
            )
        })
        .collect();
    // The item ids are placeholders; the source is what a player wants to see
    // when they point at a pending trigger. A dies trigger's source has
    // already moved to the graveyard under a new object id, so the stable id
    // is what finds it again there.
    let item_sources: Vec<Option<ObjectId>> = triggers
        .iter()
        .map(|trigger| {
            game.object(trigger.source)
                .map(|_| trigger.source)
                .or_else(|| game.find_object_by_stable_id(trigger.source_stable_id))
        })
        .collect();
    let automation_identities = triggers
        .iter()
        .map(|trigger| {
            (!trigger.ability.choices.iter().any(ChooseSpec::is_target)).then(|| {
                let identity = crate::triggers::compute_trigger_matching_identity(&trigger.ability);
                format!("trigger:{}", identity.0)
            })
        })
        .collect();
    let ctx = crate::decisions::context::enrich_display_hints(
        game,
        crate::decisions::context::DecisionContext::Order(
            crate::decisions::context::OrderContext::new(decision_player, None, description, items)
                .with_item_sources(item_sources)
                .with_automation_identities(automation_identities),
        ),
    )
    .into_order();
    let response = decision_maker.decide_order(game, &ctx);
    if decision_maker.awaiting_choice() {
        return triggers;
    }

    let mut remaining: Vec<(ObjectId, TriggeredAbilityEntry)> =
        ctx.items.iter().map(|(id, _)| *id).zip(triggers).collect();
    let mut ordered = Vec::with_capacity(remaining.len());

    for id in response {
        if let Some(position) = remaining.iter().position(|(item_id, _)| *item_id == id) {
            ordered.push(remaining.remove(position).1);
        }
    }

    ordered.extend(remaining.into_iter().map(|(_, trigger)| trigger));
    ordered
}

pub(crate) fn is_triggered_mana_ability(game: &GameState, trigger: &TriggeredAbilityEntry) -> bool {
    if trigger.ability.choices.iter().any(ChooseSpec::is_target) {
        return false;
    }

    if !triggered_by_mana_event(trigger) {
        return false;
    }

    crate::ability::effects_could_add_mana(
        game,
        trigger.source,
        trigger.controller,
        &trigger.ability.effects,
    )
}

fn triggered_by_mana_event(trigger: &TriggeredAbilityEntry) -> bool {
    if let Some(activated_event) = trigger
        .triggering_event
        .downcast::<crate::events::spells::AbilityActivatedEvent>()
    {
        return activated_event.is_mana_ability;
    }

    trigger
        .triggering_event
        .downcast::<crate::events::ManaAddedEvent>()
        .is_some_and(|event| !event.mana.is_empty())
}

pub(super) fn resolve_triggered_stack_entry_immediately(
    game: &mut GameState,
    trigger_queue: &mut TriggerQueue,
    decision_maker: &mut dyn DecisionMaker,
    entry: StackEntry,
) -> Result<(), GameLoopError> {
    resolve_triggered_stack_entry_immediately_with_outputs(
        game,
        trigger_queue,
        decision_maker,
        entry,
    )
    .map(|_| ())
}

fn resolve_triggered_stack_entry_immediately_with_outputs(
    game: &mut GameState,
    trigger_queue: &mut TriggerQueue,
    decision_maker: &mut dyn DecisionMaker,
    entry: StackEntry,
) -> Result<Vec<crate::effects::CompletedEffectOutputs>, GameLoopError> {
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

    let mut ctx =
        super::stack_resolution::stack_entry_execution_context(game, &entry, decision_maker)?;

    let (valid_targets, valid_target_assignments, all_targets_invalid, slot_legality) =
        super::targeting::validate_stack_entry_targets_with_slot_legality_with_context(game, &entry, Some(&ctx))?;
    if !entry.targets.is_empty() && all_targets_invalid {
        return Ok(Vec::new());
    }

    if let Some(trigger_identity) = entry.trigger_identity {
        game.record_triggered_ability_resolved(ctx.source, trigger_identity);
    }

    if let Some(ref condition) = entry.intervening_if
        && let Some(ref triggering_event) = entry.triggering_event
        && !crate::triggers::check::verify_intervening_if_at_resolution_with_context_checked(
            game,
            condition,
            entry.controller,
            triggering_event,
            ctx.source,
            None,
            Some(&entry.optional_costs_paid),
            &ctx,
        )
        .map_err(GameLoopError::ExecutionFailed)?
    {
        return Ok(Vec::new());
    }

    ctx = super::stack_resolution::bind_stack_entry_resolution_targets(
        game,
        &entry,
        ctx,
        valid_targets,
        &valid_target_assignments,
        &slot_legality,
    )?;

    let effects = if let Some(ref ability_effects) = entry.ability_effects {
        ability_effects.clone()
    } else if let Some(obj) = game.object(entry.object_id) {
        get_effects_for_stack_entry(game, &entry, obj)?
    } else {
        crate::resolution::ResolutionProgram::default()
    };

    let completed = super::stack_resolution::execute_resolution_program_with_outputs_typed(
        game,
        &mut ctx,
        entry.controller,
        entry.object_id,
        &effects,
        entry.chosen_modes.as_deref(),
        &valid_target_assignments,
    )
    .map_err(GameLoopError::ExecutionFailed)?;

    queue_triggers_for_events(game, trigger_queue, completed.events)?;
    try_drain_pending_trigger_events(game, trigger_queue)?;
    Ok(completed.outputs)
}

/// Resolve immediate mana triggers for callers that keep their pending triggers
/// in GameState rather than an external priority queue. Ordinary triggers remain
/// pending and are transferred to the enclosing queue at its next drain.
pub(crate) fn resolve_pending_mana_triggers(
    game: &mut GameState,
    decision_maker: &mut dyn DecisionMaker,
) -> Result<(), GameLoopError> {
    resolve_pending_mana_triggers_with_outputs(game, decision_maker).map(|_| ())
}

pub(super) fn resolve_triggered_mana_abilities_with_dm(
    game: &mut GameState,
    trigger_queue: &mut TriggerQueue,
    decision_maker: &mut dyn DecisionMaker,
) -> Result<(), GameLoopError> {
    resolve_triggered_mana_abilities_with_outputs(game, trigger_queue, decision_maker).map(|_| ())
}

pub(crate) fn resolve_pending_mana_triggers_with_outputs(
    game: &mut GameState,
    decision_maker: &mut dyn DecisionMaker,
) -> Result<Vec<crate::effects::CompletedEffectOutputs>, GameLoopError> {
    let mut queue = TriggerQueue::default();
    try_drain_pending_trigger_events(game, &mut queue)?;
    let result = resolve_triggered_mana_abilities_with_outputs(game, &mut queue, decision_maker);
    queue.defer_into_game(game);
    result
}

pub(super) fn resolve_triggered_mana_abilities_with_outputs(
    game: &mut GameState,
    trigger_queue: &mut TriggerQueue,
    decision_maker: &mut dyn DecisionMaker,
) -> Result<Vec<crate::effects::CompletedEffectOutputs>, GameLoopError> {
    let mut outputs = Vec::new();
    let mut mandatory_loop = super::mandatory_loop::MandatoryLoopTracker::default();
    loop {
        let mut pending = trigger_queue.take_all();
        if pending.is_empty() {
            break;
        }

        let mut active_mana_triggers = Vec::new();
        let mut other_mana_triggers = Vec::new();
        let mut remaining_triggers = Vec::new();

        for trigger in pending.drain(..) {
            if is_triggered_mana_ability(game, &trigger) {
                if game.is_active_player(trigger.controller) {
                    active_mana_triggers.push(trigger);
                } else {
                    other_mana_triggers.push(trigger);
                }
            } else {
                remaining_triggers.push(trigger);
            }
        }

        if active_mana_triggers.is_empty() && other_mana_triggers.is_empty() {
            trigger_queue.entries.extend(remaining_triggers);
            break;
        }

        for trigger in active_mana_triggers
            .into_iter()
            .chain(other_mana_triggers.into_iter())
        {
            if !can_stack_trigger_this_turn(game, &trigger) {
                continue;
            }

            if let Some(entry) = create_triggered_stack_entry_with_targets(
                game,
                &trigger,
                decision_maker,
                trigger_queue,
            ) {
                let resolved =
                    super::mandatory_loop::MandatoryProcedureObservation::from_stack_entry(
                        game, &entry,
                    );
                let queued_before_resolution = trigger_queue.entries.len();
                game.record_trigger_fired(trigger.source, trigger.trigger_identity);
                outputs.extend(resolve_triggered_stack_entry_immediately_with_outputs(
                    game,
                    trigger_queue,
                    decision_maker,
                    entry,
                )?);
                let queued = trigger_queue
                    .entries
                    .iter()
                    .skip(queued_before_resolution)
                    .map(|entry| {
                        super::mandatory_loop::MandatoryProcedureObservation::from_trigger_entry(
                            game, entry,
                        )
                    })
                    .collect::<Vec<_>>();
                if let Some(controllers) = mandatory_loop.observe_resolution(resolved, queued)? {
                    game.mark_mandatory_loop_draw_for(controllers);
                    return Err(GameLoopError::MandatoryLoopDraw);
                }
            }
        }

        // Preserve non-mana triggers while appending any triggers emitted during
        // immediate mana-trigger resolution.
        remaining_triggers.extend(trigger_queue.take_all());
        trigger_queue.entries.extend(remaining_triggers);
    }

    Ok(outputs)
}

pub(super) fn can_stack_trigger_this_turn(
    game: &GameState,
    trigger: &TriggeredAbilityEntry,
) -> bool {
    let Some(ref condition) = trigger.ability.intervening_if else {
        return true;
    };

    // CR 603.4: an intervening-if condition is checked when the event occurs
    // and again on resolution, not when the ability is put on the stack. Only
    // the once-per-turn trigger limits are enforced here, since several
    // triggers of the same ability can wait in the queue together.
    fn once_per_turn_limits(condition: &crate::ConditionExpr, out: &mut Vec<crate::ConditionExpr>) {
        match condition {
            // "For the first time each turn" is an event-history gate decided
            // at match time; every instance from that first event may be
            // stacked (CR 603.2d).
            crate::ConditionExpr::MaxTimesEachTurn(_) | crate::ConditionExpr::MaxTriggersPerObject(_) => out.push(condition.clone()),
            crate::ConditionExpr::And(first, second) => {
                once_per_turn_limits(first, out);
                once_per_turn_limits(second, out);
            }
            _ => {}
        }
    }
    let mut limits = Vec::new();
    once_per_turn_limits(condition, &mut limits);

    // CR 603.2h ("Do this only once each turn") is decided when the event
    // happens (condition_eval, at match time); a trigger that was already
    // waiting when the action was taken still goes on the stack, and the
    // resolution gate stops the action.

    limits.iter().all(|limit| {
        verify_intervening_if(
            game,
            limit,
            trigger.controller,
            &trigger.triggering_event,
            trigger.source,
            Some(trigger.trigger_identity),
            None,
        )
    })
}

fn resolve_trigger_modal_count(
    game: &GameState,
    trigger: &TriggeredAbilityEntry,
    value: &crate::effect::Value,
    fallback: usize,
) -> usize {
    let x_value = trigger.x_value;
    match value.unhinted() {
        crate::effect::Value::ModeSelectionsOf(spec)
            if matches!(spec.base(), crate::target::ChooseSpec::Tagged(tag) if tag.as_str() == "triggering") =>
        {
            // Repeated selections count independently (CR 700.2d).
            trigger.triggering_event.downcast::<crate::events::SpellCastEvent>()
                .and_then(|cast| game.stack.iter().find(|entry| entry.object_id == cast.spell))
                .and_then(|entry| entry.chosen_modes.as_ref())
                .map_or(0, Vec::len)
        }
        crate::effect::Value::Fixed(n) => (*n).max(0) as usize,
        crate::effect::Value::X => x_value.map(|x| usize::try_from(x).unwrap_or(usize::MAX)).unwrap_or(fallback),
        crate::effect::Value::XTimes(multiplier) => x_value
            .map(|x| ironsmith_core::quantity::clamp_usize(i64::from(x).saturating_mul(i64::from(*multiplier))))
            .unwrap_or(fallback),
        _ => fallback,
    }
}

fn triggered_modal_spec(
    game: &GameState,
    trigger: &TriggeredAbilityEntry,
) -> Option<crate::effects::ModalSpec> {
    for effect in trigger.ability.effects.all_effects() {
        if let Some(spec) =
            effect
                .0
                .get_modal_spec_with_context(game, trigger.controller, trigger.source)
        {
            return Some(spec);
        }
    }

    None
}

fn selected_trigger_effects(trigger: &TriggeredAbilityEntry) -> Vec<Effect> {
    trigger.ability.effects.all_effects_owned()
}

fn mode_is_legal_for_trigger(
    game: &GameState,
    trigger: &TriggeredAbilityEntry,
    entry: &StackEntry,
    effects: &[Effect],
    mode_idx: usize,
) -> bool {
    if spell_has_legal_targets_with_mode_preview(
        game,
        effects,
        trigger.controller,
        Some(trigger.source),
        &[mode_idx],
    ) {
        return true;
    }
    // CR 603.3c, 700.2a: a mode is chosen as the trigger is put on the stack,
    // with the targets it would then announce. Those targets may name the
    // trigger's own context ("Destroy target artifact that opponent
    // controls", Parapet Thrasher): judge them as the announcement does, with
    // the stack entry's bound player and triggering event.
    modes_have_legal_trigger_targets(game, trigger, entry, std::slice::from_ref(&mode_idx))
}

/// The chosen modes' targets, judged with the trigger's own context (the
/// triggering event's player, the damaged player) as they are announced.
fn modes_have_legal_trigger_targets(
    game: &GameState,
    trigger: &TriggeredAbilityEntry,
    entry: &StackEntry,
    modes: &[usize],
) -> bool {
    let mut requirements = super::targeting::with_trigger_context_target_requirements(
        entry.triggering_event.as_ref(),
        || {
        extract_target_requirements_from_program_with_modes(
            game,
            &trigger.ability.effects,
            trigger.controller,
            Some(trigger.source),
            Some(modes),
        )
    });
    if requirements.is_empty() {
        return false;
    }
    refresh_trigger_program_target_requirements(game, trigger, entry, &mut requirements);
    requirements
        .iter()
        .all(|requirement| requirement.legal_targets.len() >= requirement.min_targets)
}

fn trigger_chooses_random_modes(trigger: &TriggeredAbilityEntry) -> bool {
    trigger.ability.effects.all_effects().into_iter().any(|effect| {
        effect.downcast_ref::<crate::effects::ChooseModeEffect>().is_some_and(|choice| choice.random)
    })
}

fn choose_trigger_modes(
    game: &GameState,
    trigger: &TriggeredAbilityEntry,
    entry: &StackEntry,
    decision_maker: &mut dyn DecisionMaker,
) -> Option<Option<Vec<usize>>> {
    let Some(modal_spec) = triggered_modal_spec(game, trigger) else {
        return Some(None);
    };

    let effects = selected_trigger_effects(trigger);
    // A spell's cast trigger can inherit a different modal range from
    // the optional cost already paid for that spell (CR 603.3c).
    let (minimum, maximum) = modal_spec.conditional_mode_range.as_ref()
        .filter(|range| game.object(trigger.source).is_some_and(|source|
            source.optional_costs_paid.was_paid_label(range.required_optional_cost.clone()))
            || entry.optional_costs_paid.was_paid_label(range.required_optional_cost.clone()))
        .map_or((&modal_spec.min_modes, &modal_spec.max_modes), |range|
            (&range.min_modes, &range.max_modes));
    let max_modes = resolve_trigger_modal_count(
        game,
        trigger,
        maximum,
        modal_spec.mode_descriptions.len().max(1),
    );
    let min_modes = resolve_trigger_modal_count(game, trigger, minimum, max_modes);

    if max_modes == 0 || modal_spec.mode_descriptions.is_empty() {
        // CR 603.3c / 700.2b removes a modal trigger with no chosen modes,
        // including when a dynamic mode budget is zero before prompting.
        return None;
    }

    // "Choose one that hasn't been chosen [this turn]" (CR 603.3c: the
    // modes are chosen now, so earlier choices are unavailable now).
    let restriction = crate::effects::composition::previously_chosen_mode_restriction(
        game,
        trigger.source,
        effects.iter(),
    );
    let mode_available = |i: usize| {
        !crate::effects::composition::restricted_mode_was_chosen(
            game,
            trigger.source,
            restriction,
            i,
        ) && mode_is_legal_for_trigger(game, trigger, entry, &effects, i)
    };

    let mode_options: Vec<crate::decisions::specs::ModeOption> = modal_spec
        .mode_descriptions
        .iter()
        .enumerate()
        .map(|(i, desc)| {
            crate::decisions::specs::ModeOption::with_legality(i, desc.clone(), mode_available(i))
        })
        .collect();

    // CR 700.2d: when a mode may be chosen more than once, any legal mode can
    // fill every choice.
    let legal_mode_count = mode_options.iter().filter(|mode| mode.legal).count();
    if legal_mode_count < min_modes && !(modal_spec.allow_repeated_modes && legal_mode_count > 0) {
        return None;
    }

    // A different player must be available for each selected mode.
    // Reuse the targeting planner's assignment search so the prompt never
    // offers more points than the legal player sets can jointly support.
    let max_modes = if modal_spec.distinct_player_targets_per_mode {
        let mut candidates = Vec::new();
        for (i, _) in mode_options.iter().enumerate().filter(|(_, mode)| mode.legal) {
            let mut requirements = super::targeting::with_trigger_context_target_requirements(
                entry.triggering_event.as_ref(),
                || extract_target_requirements_from_program_with_modes(
                    game, &trigger.ability.effects, trigger.controller, Some(trigger.source), Some(&[i]),
                ),
            );
            refresh_trigger_program_target_requirements(game, trigger, entry, &mut requirements);
            let players = requirements.iter().flat_map(|requirement| &requirement.legal_targets)
                .filter_map(|target| match target {
                    crate::game_state::Target::Player(player) => Some(*player),
                    _ => None,
                }).collect();
            let cost = modal_spec.mode_point_costs.get(i).copied().unwrap_or(1).max(1) as usize;
            candidates.push((cost, players));
        }
        (min_modes..=max_modes).rev().find(|&points| {
            super::targeting::distinct_player_modal_selection_exists(
                &candidates, points, points, modal_spec.allow_repeated_modes,
            )
        })?
    } else {
        max_modes
    };

    // "You may choose two" (CR 700.2): declining chooses no modes, which
    // removes the ability (CR 603.3c); accepting chooses within the range.
    if modal_spec.optional_choice {
        let accept: bool = crate::decisions::make_decision(
            game,
            decision_maker,
            trigger.controller,
            Some(trigger.source),
            crate::decisions::MaySpec::new(trigger.source, "choose modes"),
        );
        if decision_maker.awaiting_choice() || !accept {
            return None;
        }
    }

    // Random modes are announced before targets, using the same legal
    // options and point budget as a player's choice (CR 603.3c, 700.2).
    let chosen: Vec<usize> = if trigger_chooses_random_modes(trigger) {
        let mut legal: Vec<_> = mode_options.iter().enumerate()
            .filter_map(|(index, mode)| mode.legal.then_some(index))
            .collect();
        game.shuffle_slice(&mut legal);
        legal
    } else {
        let spec = crate::decisions::ModesSpec::new(
            trigger.source,
            mode_options,
            min_modes,
            max_modes,
            modal_spec.allow_repeated_modes,
            modal_spec.mode_point_costs.clone(),
        );
        crate::decisions::make_decision(
            game,
            decision_maker,
            trigger.controller,
            Some(trigger.source),
            spec,
        )
    };
    if decision_maker.awaiting_choice() {
        return None;
    }

    let mut valid = Vec::new();
    let mut selected_point_total = 0usize;
    for idx in chosen {
        if !mode_available(idx) {
            continue;
        }
        if !modal_spec.allow_repeated_modes && valid.contains(&idx) {
            continue;
        }
        let point_cost = modal_spec
            .mode_point_costs
            .get(idx)
            .copied()
            .unwrap_or(1)
            .max(1) as usize;
        if selected_point_total.saturating_add(point_cost) > max_modes {
            continue;
        }
        valid.push(idx);
        selected_point_total += point_cost;
        if selected_point_total >= max_modes {
            break;
        }
    }

    if selected_point_total < min_modes {
        return None;
    }
    // CR 700.2b / 603.3c: if no mode is chosen ("choose up to one" with
    // nothing picked), the ability is removed from the stack instead.
    if valid.is_empty() {
        return None;
    }
    if !spell_has_legal_targets_with_modes(
        game,
        &effects,
        trigger.controller,
        Some(trigger.source),
        Some(&valid),
    ) && !modes_have_legal_trigger_targets(game, trigger, entry, &valid)
    {
        return None;
    }

    Some(Some(valid))
}

fn trigger_target_requirement_contexts(
    requirements: &[TargetRequirement],
) -> Vec<crate::decisions::context::TargetRequirementContext> {
    requirements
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
        .collect()
}

fn target_requirements_from_explicit_choices(
    game: &GameState,
    trigger: &TriggeredAbilityEntry,
    entry: &StackEntry,
) -> Vec<TargetRequirement> {
    let target_choices = trigger
        .ability
        .choices
        .iter()
        .filter(|choice| choice.is_target())
        .collect::<Vec<_>>();
    if target_choices.is_empty() {
        return Vec::new();
    }

    let mut tagged_objects: std::collections::HashMap<
        crate::tag::TagKey,
        Vec<crate::snapshot::ObjectSnapshot>,
    > = std::collections::HashMap::new();
    tagged_objects.extend(trigger.tagged_objects.clone());
    add_triggering_object_tag(game, &trigger.triggering_event, &mut tagged_objects);
    if !entry.crew_contributors.is_empty() {
        let snapshots = entry
            .crew_contributors
            .iter()
            .filter_map(|id| {
                game.object(*id)
                    .map(|obj| ObjectSnapshot::from_object(obj, game))
            })
            .collect::<Vec<_>>();
        if !snapshots.is_empty() {
            tagged_objects.insert(crate::tag::TagKey::from("crewed_it_this_turn"), snapshots);
        }
    }
    if !entry.saddle_contributors.is_empty() {
        let snapshots = entry
            .saddle_contributors
            .iter()
            .filter_map(|id| {
                game.object(*id)
                    .map(|obj| ObjectSnapshot::from_object(obj, game))
            })
            .collect::<Vec<_>>();
        if !snapshots.is_empty() {
            tagged_objects.insert(crate::tag::TagKey::from("saddled_it_this_turn"), snapshots);
        }
    }
    let tagged_objects_ref = if tagged_objects.is_empty() {
        None
    } else {
        Some(&tagged_objects)
    };
    let view = crate::derived_view::DerivedGameView::from_refreshed_state(game);
    let attacking_player = entry
        .triggering_event
        .as_ref()
        .and_then(|event| event.object_id())
        .and_then(|attacker| game.object(attacker))
        .map(|attacker| game.controller_of(attacker));

    target_choices
        .into_iter()
        .map(|target_spec| {
            let count = target_spec.count();
            let resolved_target_spec =
                super::targeting::choose_spec_with_recorded_players_from_event(
                    target_spec,
                    entry.triggering_event.as_ref(),
                );
            let mut legal_targets = compute_legal_targets_with_tagged_objects_combat_context_and_view(
                game,
                &resolved_target_spec,
                trigger.controller,
                Some(trigger.source),
                entry.source_snapshot.as_ref(),
                tagged_objects_ref,
                entry.defending_player,
                entry.defending_player_reference,
                attacking_player,
                &view,
            );

            let legal_target_sets = crate::targeting::legal_target_sets_for_spec(
                game,
                &resolved_target_spec,
                &legal_targets,
            );
            let aggregate_constraint = crate::targeting::resolved_target_aggregate_constraint(
                game,
                &resolved_target_spec,
                trigger.controller,
                Some(trigger.source),
                &legal_targets,
            );
            crate::targeting::retain_targets_admissible_under_aggregate(
                &mut legal_targets,
                aggregate_constraint.as_ref(),
            );

            TargetRequirement {
                spec: resolved_target_spec,
                source_attachment: false,
                announcement_tags: Vec::new(),
                chooser: None,
                legal_targets,
                legal_target_sets,
                aggregate_constraint,
                description: format!("target for {}", trigger.source_name),
                min_targets: count.min,
                max_targets: count.max,
                additional_target_budget: 0,
                supports_additional_targets: false,
                distinct_player_group: None,
                shared_player_group: None,
                distribution_value: None,
                distribution_min_per_target: 1,
            }
        })
        .collect()
}

fn target_requirements_overlap(left: &TargetRequirement, right: &TargetRequirement) -> bool {
    target_requirement_reuses_existing(left, std::slice::from_ref(right))
        || target_requirement_reuses_existing(right, std::slice::from_ref(left))
}

fn target_requirements_cover_existing(
    candidates: &[TargetRequirement],
    required: &[TargetRequirement],
) -> bool {
    let mut used = vec![false; candidates.len()];
    for requirement in required {
        let Some(index) = candidates
            .iter()
            .enumerate()
            .find_map(|(index, candidate)| {
                (!used[index] && target_requirements_overlap(candidate, requirement))
                    .then_some(index)
            })
        else {
            return false;
        };
        used[index] = true;
    }
    true
}

fn trigger_target_count_value(
    effect: &crate::effect::Effect,
    spec: &crate::target::ChooseSpec,
) -> Option<crate::effect::Value> {
    if let Some(profile) = super::targeting::extract_target_spec(effect)
        && profile.spec == spec
        && let Some(value) = profile.count_value
    {
        return Some(value.clone());
    }
    let mut found = None;
    effect.visit_child_effects(&mut |child| {
        if found.is_none() {
            found = trigger_target_count_value(child, spec);
        }
    });
    found
}

// "You may pay {X}. If you do, return target ... with mana value X":
// the single target fixes the only possible payment. Allow every matching
// mana value during announcement and lock it before resolution.
fn target_sets_optional_payment_x(trigger: &TriggeredAbilityEntry, spec: &ChooseSpec) -> bool {
    let ChooseSpec::Object(filter) = spec.base() else { return false };
    matches!(&filter.mana_value, Some(crate::filter::Comparison::EqualExpr(value))
        if matches!(value.as_ref(), crate::effect::Value::X))
        && trigger.ability.effects.flattened_default_effects().iter().any(|effect| {
            let inner = effect.downcast_ref::<crate::effects::WithIdEffect>()
                .map_or(effect, |wrapper| wrapper.effect.as_ref());
            inner.downcast_ref::<crate::effects::MayEffect>().is_some_and(|may| {
                may.effects.iter().any(|cost| cost.downcast_ref::<crate::effects::PayManaEffect>()
                    .is_some_and(|pay| pay.cost.has_x() && pay.x_value.is_none()
                        && !pay.independent_x_choice))
            })
        })
}

fn refresh_trigger_program_target_requirements(
    game: &GameState,
    trigger: &TriggeredAbilityEntry,
    entry: &StackEntry,
    requirements: &mut [TargetRequirement],
) {
    if requirements.is_empty() {
        return;
    }

    let view = crate::derived_view::DerivedGameView::from_refreshed_state(game);
    let _tagged_objects = (!entry.tagged_objects.is_empty()).then_some(&entry.tagged_objects);
    let attacking_player = entry
        .triggering_event
        .as_ref()
        .and_then(|event| event.object_id())
        .and_then(|attacker| game.object(attacker))
        .map(|attacker| game.controller_of(attacker));

    let single_target = requirements.len() == 1;
    for requirement in requirements.iter_mut() {
        if requirement.spec.count().is_dynamic_x()
            && let Some(value) = trigger
                .ability
                .effects
                .flattened_default_effects()
                .iter()
                .find_map(|effect| trigger_target_count_value(effect, &requirement.spec))
                // "Up to X targets" has no separate count expression.
                // Keep a chosen zero, including X paid for cycling.
                .or_else(|| entry.x_value.map(|_| crate::effect::Value::X))
        {
            let mut dm = crate::decision::SelectFirstDecisionMaker;
            let mut ctx =
                crate::effects::ExecutionContext::new(trigger.source, trigger.controller, &mut dm)
                    .with_triggering_event(trigger.triggering_event.clone());
            ctx.event_value_amount = trigger.event_value_amount;
            ctx.tagged_objects = entry.tagged_objects.clone();
            ctx.x_value = entry.x_value;
            ctx.combat.defending_player = entry.defending_player;
            ctx.combat.defending_player_reference = entry.defending_player_reference;
            if let Ok(count) = crate::effects::helpers::resolve_value(game, &value, &ctx) {
                let count = count.max(0) as usize;
                requirement.min_targets = if requirement.spec.count().is_up_to_dynamic_x() {
                    0
                } else {
                    count
                };
                requirement.max_targets = Some(count);
            }
        }
        let spec = super::targeting::choose_spec_with_recorded_players_from_event(
            &requirement.spec,
            entry.triggering_event.as_ref(),
        );
        let mut decision_maker = crate::decision::SelectFirstDecisionMaker;
        let mut ctx = crate::effects::ExecutionContext::new(
            trigger.source,
            trigger.controller,
            &mut decision_maker,
        )
        .with_triggering_event(trigger.triggering_event.clone());
        ctx.source_snapshot = entry.source_snapshot.clone();
        ctx.tagged_objects = entry.tagged_objects.clone();
        ctx.x_value = entry.x_value;
        ctx.effect_outcomes = entry.effect_outcomes.clone();
        ctx.event_value_amount = entry.event_value_amount;
        ctx.iteration = entry.iteration;
        ctx.combat.defending_player = entry.defending_player;
        ctx.combat.defending_player_reference = entry.defending_player_reference;
        ctx.combat.attacking_player = attacking_player;
        let mut candidates = spec.clone();
        if single_target && entry.x_value.is_none()
            && requirement.max_targets == Some(1)
            && target_sets_optional_payment_x(trigger, &spec)
            && let ChooseSpec::Object(filter) = spec.base()
        {
            let mut filter = filter.clone();
            filter.mana_value = None;
            candidates = ChooseSpec::target(ChooseSpec::Object(filter));
        }
        // The prior player has not been selected yet. The precomputed
        // pair relation already tests both endpoints, whereas an empty
        // execution context cannot resolve "their opponents".
        if let Some(pair) = requirement.shared_player_group.as_ref()
            .and_then(|group| group.pair_constraint.as_ref())
            .filter(|_| trigger_target_depends_on_selected_player(&spec))
        {
            requirement.legal_targets.retain(|candidate| {
                pair.allowed_pairs.iter().any(|(_, right)| right == candidate)
            });
        } else {
            requirement.legal_targets =
                crate::targeting::compute_legal_targets_with_execution_context_and_view(
                    game, &candidates, &ctx, &view,
                );
        }
        requirement.legal_target_sets =
            crate::targeting::legal_target_sets_for_spec(game, &spec, &requirement.legal_targets);
        // Use the same X as this trigger's stack entry. The permanent
        // itself can lack a value entirely when it entered without a cast.
        requirement.aggregate_constraint =
            crate::targeting::resolved_target_aggregate_constraint_with_context(
                game, &spec, &ctx, &requirement.legal_targets,
            ).ok().flatten();
        crate::targeting::retain_targets_admissible_under_aggregate(
            &mut requirement.legal_targets,
            requirement.aggregate_constraint.as_ref(),
        );
        requirement.spec = spec;
    }
    if let Some(exchange) = super::target_plan::for_effects(trigger.ability.effects.flattened_default_effects())
        .and_then(|plan| plan.exchange())
    {
        super::target_plan::apply_exchange(game, entry, exchange, requirements, &view);
    }
}

fn add_triggering_object_tag(
    game: &GameState,
    triggering_event: &TriggerEvent,
    tagged_objects: &mut std::collections::HashMap<
        crate::tag::TagKey,
        Vec<crate::snapshot::ObjectSnapshot>,
    >,
) {
    if let Some(object_id) = triggering_event.object_id()
        && let Some(snapshot) = triggering_event
            .snapshot()
            .cloned()
            .or_else(|| {
                game.object(object_id)
                    .map(|obj| ObjectSnapshot::from_object(obj, game))
            })
            .or_else(|| {
                // State-based actions can remove a declared attacker before its
                // trigger is stacked. The event still names that exact incarnation.
                triggering_event
                    .downcast::<crate::events::CreatureAttackedEvent>()
                    .and_then(|_| game.source_departure_snapshot(object_id).cloned())
            })
    {
        // Event matching may already have captured this participant. A
        // reference to the triggering object must include it only once.
        for tag in ["__it__", "triggering"] {
            let participants = tagged_objects.entry(crate::tag::TagKey::from(tag)).or_default();
            if !participants.iter().any(|participant| participant.object_id == snapshot.object_id) {
                participants.push(snapshot.clone());
            }
        }
    }
}

fn resolve_trigger_target_chooser(
    game: &GameState,
    trigger: &TriggeredAbilityEntry,
    entry: &StackEntry,
    chooser: Option<&crate::target::PlayerFilter>,
) -> Option<PlayerId> {
    let Some(chooser) = chooser else {
        return Some(trigger.controller);
    };
    if matches!(chooser, crate::target::PlayerFilter::Attacking)
        && let Some(declaration) = entry.triggering_event.as_ref()
            .and_then(|event| event.downcast::<crate::events::PlayerAttackDeclarationEvent>())
    {
        return Some(declaration.attacker);
    }

    let mut filter_ctx = game
        .filter_context_for(trigger.controller, Some(trigger.source))
        .with_active_player(game.turn.active_player)
        .with_tagged_objects(&entry.tagged_objects);
    filter_ctx.defending_player = entry.defending_player;
    filter_ctx.defending_player_reference = entry.defending_player_reference;
    filter_ctx.chosen_player = entry.chosen_player;
    // "that player chooses target ..." inside "each player's upkeep": the
    // delegated chooser is the triggering event's player.
    if filter_ctx.iterated_player.is_none() {
        filter_ctx.iterated_player = entry
            .triggering_event
            .as_ref()
            .and_then(|event| event.trigger_player());
    }
    filter_ctx.attacking_player = entry
        .triggering_event
        .as_ref()
        .and_then(|event| event.object_id())
        .and_then(|object_id| game.object(object_id))
        .map(|object| game.controller_of(object));
    // "target ... of that player's choice" after "deals combat damage to a
    // player" (Bladegriff Prototype): the damaged player announces it.
    if let Some(damaged) =
        super::targeting::damaged_player_from_event(entry.triggering_event.as_ref())
    {
        filter_ctx
            .tagged_players
            .entry("damaged_player".into())
            .or_insert_with(|| vec![damaged]);
    }

    let matches = game
        .players
        .iter()
        .filter(|player| player.is_in_game())
        .filter_map(|player| {
            crate::filter::player_filter_matches_game(chooser, player.id, game, &filter_ctx)
                .then_some(player.id)
        })
        .collect::<Vec<_>>();
    if let [resolved] = matches.as_slice() {
        return Some(*resolved);
    }
    if matches.is_empty() && game.limited_range_of_influence().is_some() {
        filter_ctx.players_in_range = None;
        return game.closest_in_game_player_to_left_matching(trigger.controller, |candidate| {
            crate::filter::player_filter_matches_game(chooser, candidate, game, &filter_ctx)
        });
    }
    None
}

fn choose_trigger_targets_with_one_chooser(
    game: &GameState,
    trigger: &TriggeredAbilityEntry,
    chooser: PlayerId,
    requirements: &[TargetRequirement],
    decision_maker: &mut dyn DecisionMaker,
) -> Option<(Vec<Target>, Vec<crate::game_state::TargetAssignment>)> {
    let mut requirement_contexts = trigger_target_requirement_contexts(requirements);
    if !game.source_snapshot_is_exempt_from_range(
        Some(trigger.source),
        trigger.source_snapshot.as_ref(),
    ) {
        for requirement in &mut requirement_contexts {
            requirement.legal_targets.retain(|target| match target {
                Target::Player(player) => game.player_is_within_range(chooser, *player),
                Target::Object(object) => {
                    game.object_is_within_range(chooser, *object, Some(trigger.source))
                }
            });
            requirement.legal_target_sets.retain(|set| {
                set.iter()
                    .all(|target| requirement.legal_targets.contains(target))
            });
        }
    }
    if requirement_contexts
        .iter()
        .any(|requirement| requirement.legal_targets.len() < requirement.min_targets)
    {
        return None;
    }
    // "target opponent chosen at random" (Witch Hunt): the game picks among
    // the in-range legal targets before the announcement is recorded.
    for (requirement, context) in requirements.iter().zip(requirement_contexts.iter_mut()) {
        crate::targeting::narrow_context_to_random_targets(game, &requirement.spec, context);
    }
    let ctx = crate::decisions::context::TargetsContext::new(
        chooser,
        trigger.source,
        format!("{}'s triggered ability", trigger.source_name),
        requirement_contexts.clone(),
    );

    let proposed_targets = decision_maker.decide_targets(game, &ctx);
    if decision_maker.awaiting_choice() {
        return None;
    }

    let selected_targets = crate::targeting::normalize_targets_for_requirements(
        &requirement_contexts,
        proposed_targets,
    )?;
    let ranges =
        crate::targeting::assigned_target_ranges(&requirement_contexts, &selected_targets)?;
    let assignments = requirements
        .iter()
        .zip(ranges)
        .map(|(requirement, range)| crate::game_state::TargetAssignment {
            spec: requirement.spec.clone(),
            range,
        })
        .collect();

    Some((selected_targets, assignments))
}

pub(super) fn trigger_target_depends_on_selected_player(spec: &ChooseSpec) -> bool {
    fn player(filter: &PlayerFilter) -> bool {
        match filter {
            PlayerFilter::Target(_)
            | PlayerFilter::AliasedTarget(_)
            | PlayerFilter::TaggedPlayer(_) => true,
            PlayerFilter::OpponentOf(base) => player(base),
            PlayerFilter::Excluding { base, excluded } => player(base) || player(excluded),
            _ => false,
        }
    }
    fn object(filter: &crate::filter::ObjectFilter) -> bool {
        filter.controller.as_ref().is_some_and(player)
            || filter.owner.as_ref().is_some_and(player)
            || filter.any_of.iter().any(object)
    }
    match spec.base() {
        ChooseSpec::Object(filter) | ChooseSpec::ObjectOrPlayer(filter, _) => object(filter),
        _ => false,
    }
}

fn choose_trigger_targets(
    game: &GameState,
    trigger: &TriggeredAbilityEntry,
    entry: &StackEntry,
    requirements: &[TargetRequirement],
    decision_maker: &mut dyn DecisionMaker,
) -> Option<(Vec<Target>, Vec<crate::game_state::TargetAssignment>)> {
    if requirements.is_empty() {
        return Some((Vec::new(), Vec::new()));
    }

    let sequential_pair = requirements.iter().any(|r| r.shared_player_group.as_ref()
        .is_some_and(|group| group.pair_constraint.is_some()));
    if requirements.iter().any(|requirement| {
        !trigger_target_depends_on_selected_player(&requirement.spec)
            && requirement.legal_targets.len() < requirement.min_targets
    }) {
        return None;
    }

    let mut choosers = Vec::with_capacity(requirements.len());
    for requirement in requirements {
        use crate::target::PlayerFilter;
        let mut chooser = requirement.chooser.as_ref();
        // "The attacking player may ... target ..." delegates this
        // announcement, without transferring control of the trigger.
        if chooser.is_none() && trigger.ability.effects.all_effects().iter().any(|effect| {
            effect.downcast_ref::<crate::effects::MayEffect>().is_some_and(|may| {
                may.decider == Some(PlayerFilter::Attacking)
                    && may.effects.iter().any(|child| child.downcast_ref::<crate::effects::TargetOnlyEffect>()
                        .is_some_and(|target| target.target == requirement.spec))
            })
        }) {
            chooser = Some(&PlayerFilter::Attacking);
        }
        if let Some(player) = resolve_trigger_target_chooser(game, trigger, entry, chooser) {
            choosers.push(player);
        } else if matches!(chooser, Some(PlayerFilter::DamagedPlayer))
            && let Some(damaged) = super::targeting::damaged_player_from_event(entry.triggering_event.as_ref())
            && game.player(damaged).is_some_and(|player| !player.is_in_game())
        {
            // CR 800.4: when a departed opponent must choose, the
            // controller selects another opponent to make the choice.
            let filter = game.filter_context_for(trigger.controller, Some(trigger.source));
            let candidates = game.players.iter().filter(|player| player.is_in_game()
                && crate::filter::player_filter_matches_game(&PlayerFilter::Opponent, player.id, game, &filter))
                .map(|player| player.id).collect::<Vec<_>>();
            let replacement = match candidates.as_slice() {
                [] => return None,
                [only] => *only,
                _ => {
                    let options = super::priority_cast::target_chooser_context(
                        game, trigger.controller, trigger.source, trigger.source_name.to_string(), &candidates,
                    );
                    let response = decision_maker.decide_options(game, &options);
                    *candidates.get(*response.first()?)?
                }
            };
            choosers.push(replacement);
        } else {
            return None;
        }
    }
    let first_chooser = *choosers.first()?;
    if !sequential_pair
        && choosers.iter().all(|chooser| *chooser == first_chooser)
        && !requirements
            .iter()
            .any(|r| trigger_target_depends_on_selected_player(&r.spec))
    {
        return choose_trigger_targets_with_one_chooser(
            game,
            trigger,
            first_chooser,
            requirements,
            decision_maker,
        );
    }

    // Multiple players can be assigned distinct target decisions within one
    // trigger. Prompt each requirement's chooser in authored order, retaining
    // the distinct-target constraint across those prompts.
    let mut selected_targets = Vec::new();
    let mut assignments = Vec::with_capacity(requirements.len());
    let mut selected_distinct_targets = std::collections::HashMap::<usize, Vec<Target>>::new();
    for (requirement, chooser) in requirements.iter().zip(choosers) {
        let mut requirement_ctx =
            trigger_target_requirement_contexts(std::slice::from_ref(requirement));
        let context = requirement_ctx.first_mut()?;
        if let Some(pair) = context.shared_player_group.as_ref().and_then(|g| g.pair_constraint.as_ref()) {
            let previous: &crate::game_state::TargetAssignment = assignments.get(pair.prior_requirement)?;
            let left = selected_targets.get(previous.range.clone())?.first()?;
            context.legal_targets.retain(|right| pair.allowed_pairs.contains(&(*left, *right)));
            // The anchor belongs to the preceding prompt.
            context.shared_player_group = None;
        } else if trigger_target_depends_on_selected_player(&requirement.spec) {
            let mut fallback = crate::decision::SelectFirstDecisionMaker;
            let mut execution = crate::effects::ExecutionContext::new(
                trigger.source,
                trigger.controller,
                &mut fallback,
            )
            .with_triggering_event(trigger.triggering_event.clone());
            execution.source_snapshot = entry.source_snapshot.clone();
            execution.tagged_objects = entry.tagged_objects.clone();
            execution.targets = selected_targets
                .iter()
                .map(|target| match target {
                    Target::Object(id) => crate::ResolvedTarget::Object(*id),
                    Target::Player(id) => crate::ResolvedTarget::Player(*id),
                })
                .collect();
            context.legal_targets = crate::targeting::compute_legal_targets_with_execution_context(
                game,
                &requirement.spec,
                &execution,
            );
            context.legal_target_sets = crate::targeting::legal_target_sets_for_spec(
                game,
                &requirement.spec,
                &context.legal_targets,
            );
        }
        if !game.source_snapshot_is_exempt_from_range(
            Some(trigger.source),
            trigger.source_snapshot.as_ref(),
        ) {
            context.legal_targets.retain(|target| match target {
                Target::Player(player) => game.player_is_within_range(chooser, *player),
                Target::Object(object) => {
                    game.object_is_within_range(chooser, *object, Some(trigger.source))
                }
            });
            context.legal_target_sets.retain(|set| {
                set.iter()
                    .all(|target| context.legal_targets.contains(target))
            });
        }
        if context.legal_targets.len() < context.min_targets {
            return None;
        }
        if let Some(group) = requirement.distinct_player_group
            && let Some(already_selected) = selected_distinct_targets.get(&group)
        {
            context
                .legal_targets
                .retain(|target| !already_selected.contains(target));
            context
                .legal_target_sets
                .retain(|set| set.iter().all(|target| !already_selected.contains(target)));
        }

        if let Some(context) = requirement_ctx.first_mut() {
            crate::targeting::narrow_context_to_random_targets(game, &requirement.spec, context);
        }
        let ctx = crate::decisions::context::TargetsContext::new(
            chooser,
            trigger.source,
            format!("{}'s triggered ability", trigger.source_name),
            requirement_ctx.clone(),
        );
        let proposed = decision_maker.decide_targets(game, &ctx);
        if decision_maker.awaiting_choice() {
            return None;
        }
        let chosen =
            crate::targeting::normalize_targets_for_requirements(&requirement_ctx, proposed)?;
        let start = selected_targets.len();
        if let Some(group) = requirement.distinct_player_group {
            selected_distinct_targets
                .entry(group)
                .or_default()
                .extend(chosen.iter().copied());
        }
        selected_targets.extend(chosen);
        assignments.push(crate::game_state::TargetAssignment {
            spec: requirement.spec.clone(),
            range: start..selected_targets.len(),
        });
    }

    Some((selected_targets, assignments))
}

/// Create a stack entry for a triggered ability, handling target selection.
///
/// Returns None if the trigger has mandatory targets but no legal targets exist.
pub(super) fn create_triggered_stack_entry_with_targets(
    game: &mut GameState,
    trigger: &TriggeredAbilityEntry,
    decision_maker: &mut dyn DecisionMaker,
    trigger_queue: &mut TriggerQueue,
) -> Option<StackEntry> {
    // A reflexive triggered ability chooses its targets as it is put on the
    // stack, against the context of the resolution that triggered it.
    if let Some(entry) =
        crate::effects::composition::reflexive_trigger_stack_entry(game, trigger, decision_maker)
    {
        return entry;
    }
    let effects = game.cached_continuous_effects_snapshot();
    let mut entry = triggered_to_stack_entry_with_effects(game, trigger, &effects);
    if let Some(triggering_event) = entry.triggering_event.take() {
        let matched_node = game.provenance_graph_mut().alloc_child(
            triggering_event.provenance(),
            crate::provenance::ProvenanceNodeKind::TriggerMatched {
                source: trigger.source,
                controller: trigger.controller,
            },
        );
        entry.triggering_event = Some(triggering_event.with_provenance(matched_node));
    }

    if let Some(mut chosen_modes) = choose_trigger_modes(game, trigger, &entry, decision_maker)? {
        // CR 608.2c: chosen modes are followed in their printed order.
        chosen_modes.sort_unstable();
        entry = entry.with_chosen_modes(Some(chosen_modes));
    }
    if decision_maker.awaiting_choice() {
        return None;
    }

    let mut explicit_requirements =
        target_requirements_from_explicit_choices(game, trigger, &entry);
    let mut program_requirements = super::targeting::with_trigger_context_target_requirements(
        entry.triggering_event.as_ref(),
        || {
        extract_target_requirements_from_program_with_modes(
            game,
            &trigger.ability.effects,
            trigger.controller,
            Some(trigger.source),
            entry.chosen_modes.as_deref(),
        )
    });
    let needs_defender = explicit_requirements
        .iter()
        .chain(&program_requirements)
        .any(|requirement| {
            requirement
                .spec
                .mentions_player_filter(&PlayerFilter::Defending)
        });
    if needs_defender
        && matches!(
            entry.defending_player_reference,
            Some(crate::combat_state::DefendingPlayerReference::CombatOpponents { .. })
        )
    {
        let reference = entry.defending_player_reference;
        let mut ctx = ExecutionContext::new(entry.object_id, entry.controller, decision_maker);
        ctx.combat.defending_player_reference = reference;
        match ctx.bind_defending_player(game) {
            Ok(true) => {
                entry.defending_player = ctx.combat.defending_player;
                entry.defending_player_reference = ctx.combat.defending_player_reference;
            }
            Ok(false) => return None,
            Err(error) => {
                game.record_token_resource_failure(&error);
                return None;
            }
        }
    }
    refresh_trigger_program_target_requirements(game, trigger, &entry, &mut explicit_requirements);
    refresh_trigger_program_target_requirements(game, trigger, &entry, &mut program_requirements);

    // An announced division (damage or counters, CR 601.2d) belongs to the
    // effect, so an explicit trigger choice that stands for a program target
    // carries that target's division too.
    let program_distributions = program_requirements
        .iter()
        .filter(|requirement| requirement.distribution_value.is_some())
        .cloned()
        .collect::<Vec<_>>();
    let mut explicit_requirements = explicit_requirements;
    for requirement in explicit_requirements
        .iter_mut()
        .filter(|requirement| requirement.distribution_value.is_none())
    {
        if let Some(program) = program_distributions
            .iter()
            .find(|program| target_requirements_overlap(program, requirement))
        {
            requirement.distribution_value = program.distribution_value.clone();
            requirement.distribution_min_per_target = program.distribution_min_per_target;
        }
    }
    let mut requirements = if !program_requirements.is_empty()
        && target_requirements_cover_existing(&program_requirements, &explicit_requirements)
    {
        program_requirements
    } else {
        let explicit_requirement_count = explicit_requirements.len();
        let mut requirements = explicit_requirements;
        for requirement in program_requirements {
            if !target_requirement_reuses_existing(
                &requirement,
                &requirements[..explicit_requirement_count],
            ) {
                requirements.push(requirement);
            }
        }
        requirements
    };

    for requirement in &mut requirements {
        super::targeting::cap_announced_division(
            game, trigger.source, trigger.controller, trigger.x_value, requirement,
        );
    }
    let (chosen_targets, target_assignments) =
        choose_trigger_targets(game, trigger, &entry, &requirements, decision_maker)?;
    if decision_maker.awaiting_choice() {
        return None;
    }
    if entry.x_value.is_none()
        && let [Target::Object(id)] = chosen_targets.as_slice()
        && let [requirement] = requirements.as_slice()
        && target_sets_optional_payment_x(trigger, &requirement.spec)
    {
        entry.x_value = Some(crate::filter::object_current_mana_value(game, *id));
    }
    entry.targets = chosen_targets;
    entry.target_assignments = target_assignments;

    // Putting a triggered ability on the stack follows CR 601.2c-d (CR
    // 603.3d): a division of damage or counters ("divided as you choose",
    // "distribute N counters among") is announced along with the targets and
    // stored in `target_distributions`, as for spells and activations, so it
    // is locked in before anyone can respond and a share assigned to a target
    // that becomes illegal isn't reassigned (CR 608.2b).
    if !announce_trigger_target_distributions(
        game,
        trigger.source,
        trigger.controller,
        trigger.x_value,
        &mut entry,
        &requirements,
        decision_maker,
    ) {
        return None;
    }

    if let Some(modes) = entry.chosen_modes.as_ref().filter(|modes| !modes.is_empty())
        && trigger_chooses_random_modes(trigger)
        && let Err(error) = super::priority_mana::record_modal_action(
            game, trigger_queue, trigger.source, trigger.controller,
            crate::events::KeywordActionKind::ChooseModesAtRandom, modes.len() as u32,
        )
    {
        if let GameLoopError::ExecutionFailed(error) = &error {
            game.record_token_resource_failure(error);
        }
        return None;
    }
    if entry.chosen_modes.as_ref().is_some_and(|modes| !modes.is_empty())
        && triggered_modal_spec(game, trigger).is_some_and(|spec| spec.faces_dilemma)
    {
        if let Err(error) = super::priority_mana::record_dilemma(
            game, trigger_queue, trigger.source, trigger.controller,
        ) {
            if let GameLoopError::ExecutionFailed(error) = &error {
                game.record_token_resource_failure(error);
            }
            return None;
        }
    }
    Some(entry)
}

/// Announce the divisions of a triggered ability's targeted amounts (damage
/// or counters) as it is put on the stack (CR 603.3d, 601.2d), storing them in
/// `entry.target_distributions` like a spell's or activation's. The effects
/// consume them at resolution and don't redivide among the targets still
/// legal (CR 608.2b). `requirements` are parallel to
/// `entry.target_assignments`. Returns false while awaiting a decision.
pub(crate) fn announce_trigger_target_distributions(
    game: &GameState,
    source: ObjectId,
    controller: PlayerId,
    x_value: Option<u32>,
    entry: &mut StackEntry,
    requirements: &[TargetRequirement],
    decision_maker: &mut dyn DecisionMaker,
) -> bool {
    if !requirements
        .iter()
        .any(|requirement| requirement.distribution_value.is_some())
    {
        return true;
    }
    // An entry event can carry a pre-move snapshot. The amount to
    // divide is determined now, after continuous stat modifiers apply.
    // Only refresh the entrant for this announcement, keeping the event
    // memory intact for effects which refer to the original zone.
    let mut tags = entry.tagged_objects.clone();
    if let Some(change) = entry.triggering_event.as_ref()
        .and_then(|e| e.downcast::<crate::events::ZoneChangeEvent>())
        && change.to == crate::zone::Zone::Battlefield
        && change.result_objects.as_slice() == [source]
        && let Some(entrant) = game.object(source)
        && entrant.zone == crate::zone::Zone::Battlefield
    {
        let current = ObjectSnapshot::from_object_with_calculated_characteristics(entrant, game);
        tags.insert(crate::tag::TagKey::from("triggering"), vec![current]);
    }
    let mut pending = std::collections::VecDeque::new();
    if super::priority_cast::append_target_distribution_requirements(
        game,
        source,
        controller,
        x_value,
        None,
        &tags,
        &entry.targets,
        &entry.target_assignments,
        requirements,
        &entry.target_assignments,
        &mut pending,
    )
    .is_err()
    {
        return true;
    }
    let mut distributions = Vec::with_capacity(pending.len());
    for requirement in pending {
        let ctx = super::priority_cast::target_distribution_context(
            game,
            controller,
            source,
            &requirement,
        );
        let response = decision_maker.decide_distribute(game, &ctx);
        if decision_maker.awaiting_choice() {
            return false;
        }
        let allocations =
            super::priority_cast::normalized_target_distribution(&requirement, &response)
                .unwrap_or_else(|_| default_target_distribution(&requirement));
        distributions.push(crate::game_state::TargetDistribution {
            spec: requirement.spec,
            range: requirement.range,
            allocations,
        });
    }
    entry.target_distributions = distributions;
    true
}

/// The division used when a decision maker gives no valid one: the minimum
/// to each target in chosen order, and the rest to the first target.
fn default_target_distribution(requirement: &PendingTargetDistribution) -> Vec<(Target, u32)> {
    let minimum_total = requirement
        .min_per_target
        .saturating_mul(requirement.targets.len() as u32);
    let remainder = requirement.total.saturating_sub(minimum_total);
    requirement
        .targets
        .iter()
        .enumerate()
        .map(|(index, target)| {
            let extra = if index == 0 { remainder } else { 0 };
            (*target, requirement.min_per_target.saturating_add(extra))
        })
        .collect()
}

/// Convert a triggered ability entry to a stack entry.
pub(super) fn triggered_to_stack_entry_with_effects(
    game: &GameState,
    trigger: &TriggeredAbilityEntry,
    effects: &[crate::continuous::ContinuousEffect],
) -> StackEntry {
    use crate::events::EventKind;
    use crate::events::combat::{CreatureAttackedEvent, CreatureBecameBlockedEvent};
    use crate::events::zones::ZoneChangeEvent;
    use crate::triggers::AttackEventTarget;

    // Capture source LKI at trigger-to-stack time. If the source no longer exists,
    // fall back to snapshot data from the triggering event (e.g. dies triggers).
    let source_snapshot = trigger
        .source_snapshot
        .clone()
        .or_else(|| {
            game.object(trigger.source).and_then(|obj| {
                ObjectSnapshot::try_from_object_with_calculated_characteristics_and_effects(
                    obj, game, effects,
                )
                .inspect_err(|error| game.record_token_resource_failure(error))
                .ok()
            })
        })
        .or_else(|| {
            trigger
                .triggering_event
                .downcast::<ZoneChangeEvent>()
                .and_then(|zc| zc.snapshot.clone())
                .filter(|snapshot| snapshot.object_id == trigger.source)
        })
        .or_else(|| {
            // The ability triggered while its source was still there (CR
            // 603.2) and the source left before the ability was put on the
            // stack (a planeswalker that loses its last loyalty counters to
            // damage, a watcher a later instruction destroyed): use its last
            // known information from the zone change that moved it.
            game.source_last_known_snapshot(trigger.source).cloned()
        });

    // Create an ability stack entry with the effects from the triggered ability
    let mut entry = StackEntry::ability(
        trigger.source,
        trigger.controller,
        trigger.ability.effects.clone(),
    )
    .with_provenance(trigger.triggering_event.provenance())
    .with_source_info(trigger.source_stable_id, trigger.source_name.clone())
    .with_triggering_event(trigger.triggering_event.clone())
    .with_trigger_identity(trigger.trigger_identity);
    entry.linked_exile_owner = trigger.linked_exile_owner.clone();
    entry.source_number_owner = trigger.source_number_owner.clone();
    if let Some(event_value_amount) = trigger.event_value_amount {
        entry = entry.with_event_value_amount(event_value_amount);
    }
    if let Some(source_obj) = game.object(trigger.source) {
        entry = entry.with_optional_costs_paid(source_obj.optional_costs_paid.clone());
    } else if let Some(snapshot) = source_snapshot
        .as_ref()
        .filter(|snapshot| snapshot.object_id == trigger.source)
    {
        // Retain the exact departed source's choices, never a later incarnation.
        entry = entry.with_optional_costs_paid(snapshot.optional_costs_paid.clone());
    }
    entry = entry.with_chosen_player(game.chosen_player(trigger.source));
    if !trigger.tagged_objects.is_empty() {
        entry = entry.with_tagged_objects(trigger.tagged_objects.clone());
    }
    // When an attachment's host identifies whose end step triggers the
    // ability, "that creature" refers to this exact host, even if the
    // attachment is moved in response. Do not rebind ordinary attachment
    // effects that have no such event participant.
    let step_player = trigger.ability.trigger.compiled_model().and_then(|model| {
        match &model.kind {
            ironsmith_core::trigger_model::TriggerKind::BeginningOfEndStep { player, .. } => Some(player),
            _ => None,
        }
    }).or_else(|| trigger.ability.trigger
        .downcast_ref::<crate::triggers::BeginningOfEndStepTrigger>()
        .map(|step| &step.player));
    if let Some(crate::target::PlayerFilter::ControllerOf(crate::target::ObjectRef::Tagged(tag))) = step_player
        && matches!(tag.as_str(), "enchanted" | "equipped")
        && let Some(crate::object::AttachmentTarget::Object(host)) =
            source_snapshot.as_ref().and_then(|source| source.attached_to)
        && let Some(snapshot) = ObjectSnapshot::from_object_id(game, host)
    {
        entry.tagged_objects.insert(
            crate::tag::TagKey::from(format!("__step_host__{}", tag.as_str())), vec![snapshot],
        );
    }
    // When the host itself is the event participant, retain it for
    // references to that participant even if the attachment moves.
    fn participant_filter(kind: &ironsmith_core::trigger_model::TriggerKind)
        -> Option<&crate::target::ObjectFilter>
    {
        use ironsmith_core::trigger_model::TriggerKind;
        match kind {
            TriggerKind::BlocksOrBecomesBlockedByObject { subject, .. } => Some(subject),
            TriggerKind::PermanentBecomesTapped { filter, .. } => Some(filter),
            TriggerKind::Either { left, right } => participant_filter(&left.kind)
                .or_else(|| participant_filter(&right.kind)),
            _ => None,
        }
    }
    if let Some(filter) = trigger.ability.trigger.compiled_model()
        .and_then(|model| participant_filter(&model.kind))
        && let Some(crate::object::AttachmentTarget::Object(host)) =
            source_snapshot.as_ref().and_then(|source| source.attached_to)
        && let Some(snapshot) = ObjectSnapshot::from_object_id(game, host)
    {
        for constraint in &filter.tagged_constraints {
            if matches!(constraint.tag.as_str(), "enchanted" | "equipped") {
                entry.tagged_objects.insert(constraint.tag.clone(), vec![snapshot.clone()]);
                entry.tagged_objects.insert(
                    crate::tag::TagKey::from(format!("__step_host__{}", constraint.tag.as_str())),
                    vec![snapshot.clone()],
                );
            }
        }
    }
    add_triggering_object_tag(game, &trigger.triggering_event, &mut entry.tagged_objects);
    if let Some(snapshot) = source_snapshot {
        entry = entry.with_source_snapshot(snapshot);
    }
    // A spell-cast trigger's X is the triggering spell's announced X
    // ("whenever you cast a spell with {X} in its mana cost, ... X ...").
    let triggering_spell_x = trigger
        .triggering_event
        .downcast::<crate::events::spells::SpellCastEvent>()
        .and_then(|cast| {
            game.object(cast.spell)
                .and_then(|spell| spell.x_value)
                .or_else(|| {
                    game.stack
                        .iter()
                        .find(|stack_entry| stack_entry.object_id == cast.spell)
                        .and_then(|stack_entry| stack_entry.x_value)
                })
                .or_else(|| cast.snapshot.as_ref().and_then(|snapshot| snapshot.x_value))
        });
    // A delayed trigger may have captured an unrelated X when it was
    // created. A trigger explicitly watching spells with X uses the cast
    // spell's value, as does a spell's own cast trigger.
    let uses_spell_x = trigger.x_value.is_none()
        || trigger.triggering_event.downcast::<crate::events::SpellCastEvent>()
            .is_some_and(|cast| cast.spell == trigger.source)
        || trigger.ability.trigger.downcast_ref::<crate::triggers::SpellCastTrigger>()
            .and_then(|watch| watch.filter.as_ref()).is_some_and(|filter| filter.has_x_in_cost);
    if let Some(x) = triggering_spell_x.filter(|_| uses_spell_x) {
        entry = entry.with_x(x);
        if let Some(event) = entry.triggering_event.as_mut() {
            event.uses_cast_spell_x = true;
        }
    } else if let Some(x) = trigger.x_value {
        entry = entry.with_x(x);
    } else if let Some(obj) = game.object(trigger.source)
        && let Some(x) = crate::triggers::check::source_entry_x(
            &trigger.triggering_event,
            obj.id,
            obj.zone,
            obj.x_value,
        )
    {
        entry = entry.with_x(x);
    } else if let Some(ref snapshot) = entry.source_snapshot
        && let Some(x) = crate::triggers::check::source_entry_x(
            &trigger.triggering_event,
            snapshot.object_id,
            snapshot.zone,
            snapshot.x_value,
        )
    {
        entry = entry.with_x(x);
    } else if game
        .object(trigger.source)
        .and_then(|obj| obj.mana_cost.as_ref().map(|cost| cost.has_x()))
        .or_else(|| {
            entry
                .source_snapshot
                .as_ref()
                .and_then(|snapshot| snapshot.mana_cost.as_ref().map(|cost| cost.has_x()))
        })
        .unwrap_or(false)
    {
        // CR 107.3m: an object that has X in its mana cost but entered
        // without being cast had no value chosen for X, so its abilities
        // that refer to that X use 0.
        entry = entry.with_x(0);
    }
    // Propagate keyword payment contributions from the source permanent's cast,
    // so triggered abilities can reference "each creature that convoked it", etc.
    if let Some(obj) = game.object(trigger.source)
        && !obj.keyword_payment_contributions_to_cast.is_empty()
    {
        entry.keyword_payment_contributions = obj.keyword_payment_contributions_to_cast.clone();
    }

    if let Some(crewers) = game
        .turn_store
        .turn_history
        .crewed_this_turn
        .get(&trigger.source)
        && !crewers.is_empty()
    {
        entry.crew_contributors = crewers.clone();
    }

    if let Some(saddlers) = game
        .turn_store
        .turn_history
        .saddled_this_turn
        .get(&trigger.source)
        && !saddlers.is_empty()
    {
        entry.saddle_contributors = saddlers.clone();
    }

    // Copy intervening-if condition if present (must be rechecked at resolution time).
    // CR 603.8: a state trigger's condition is its trigger event, not an
    // intervening "if" clause, so it isn't rechecked on resolution.
    if let Some(ref condition) = trigger.ability.intervening_if
        && trigger
            .ability
            .trigger
            .downcast_ref::<crate::triggers::StateTrigger>()
            .is_none()
    {
        entry = entry.with_intervening_if(condition.clone());
    }

    // Extract defending player from combat triggers
    entry.defending_player_reference =
        game.defending_reference_for_event(&trigger.triggering_event);

    if trigger.ability.trigger.saga_chapters().is_some() {
        entry = entry.with_chapter_ability_source(trigger.source);
    }
    if crate::triggers::check::is_intrinsic_siege_defeat_trigger(trigger) {
        entry = entry.with_battle_defeat_source(trigger.source);
    }

    entry
}

#[cfg(test)]
mod tests {
    use super::*;

    struct ChooseExileModeTarget {
        target: ObjectId,
        mode_prompts: usize,
        target_prompts: usize,
    }

    impl DecisionMaker for ChooseExileModeTarget {
        fn decide_options(
            &mut self,
            _game: &GameState,
            _ctx: &crate::decisions::context::SelectOptionsContext,
        ) -> Vec<usize> {
            self.mode_prompts += 1;
            vec![1]
        }

        fn decide_targets(
            &mut self,
            _game: &GameState,
            ctx: &crate::decisions::context::TargetsContext,
        ) -> Vec<Target> {
            self.target_prompts += 1;
            assert!(
                ctx.requirements.iter().any(|requirement| requirement
                    .legal_targets
                    .contains(&Target::Object(self.target))),
                "graveyard card should be a legal modal trigger target"
            );
            vec![Target::Object(self.target)]
        }
    }

    struct ChooseRequiredObjectTarget {
        target: ObjectId,
        target_prompts: usize,
    }

    impl DecisionMaker for ChooseRequiredObjectTarget {
        fn decide_targets(
            &mut self,
            _game: &GameState,
            ctx: &crate::decisions::context::TargetsContext,
        ) -> Vec<Target> {
            self.target_prompts += 1;
            assert!(
                ctx.requirements.iter().any(|requirement| requirement
                    .legal_targets
                    .contains(&Target::Object(self.target))),
                "triggering-object-tagged target should be legal; got {:?}",
                ctx.requirements
            );
            vec![Target::Object(self.target)]
        }
    }

    #[derive(Default)]
    struct PausingSectorDecisionMaker {
        response: Option<usize>,
        awaiting: bool,
        prompted_player: Option<PlayerId>,
    }

    impl PausingSectorDecisionMaker {
        fn respond(&mut self, option: usize) {
            self.response = Some(option);
            self.awaiting = false;
        }
    }

    impl DecisionMaker for PausingSectorDecisionMaker {
        fn decide_options(
            &mut self,
            _game: &GameState,
            ctx: &crate::decisions::context::SelectOptionsContext,
        ) -> Vec<usize> {
            if let Some(response) = self.response.take() {
                return vec![response];
            }
            self.prompted_player = Some(ctx.player);
            self.awaiting = true;
            Vec::new()
        }

        fn awaiting_choice(&self) -> bool {
            self.awaiting
        }
    }

    #[test]
    fn u036_priority_driver_resumes_sector_batch_without_partial_commit() {
        use crate::ability::Ability;
        use crate::card::{CardBuilder, PowerToughness};
        use crate::cards::CardDefinitionBuilder;
        use crate::ids::CardId;
        use crate::marker::SectorDesignation::{Beta, Gamma};
        use crate::static_abilities::StaticAbility;
        use crate::types::CardType;
        use crate::zone::Zone;

        let mut game = GameState::new(vec!["Alice".into(), "Bob".into()], 20);
        let alice = PlayerId::from_index(0);
        let bob = PlayerId::from_index(1);
        let sculptor = CardDefinitionBuilder::new(CardId::new(), "Space Sculptor")
            .card_types(vec![CardType::Artifact])
            .with_ability(Ability::static_ability(StaticAbility::space_sculptor()))
            .build();
        game.create_object_from_definition(&sculptor, alice, Zone::Battlefield);
        let creature = |name: &str| {
            CardBuilder::new(CardId::new(), name)
                .card_types(vec![CardType::Creature])
                .power_toughness(PowerToughness::fixed(2, 2))
                .build()
        };
        let alice_creature =
            game.create_object_from_card(&creature("Alice Creature"), alice, Zone::Battlefield);
        let bob_creature =
            game.create_object_from_card(&creature("Bob Creature"), bob, Zone::Battlefield);
        let mut queue = TriggerQueue::new();
        let mut dm = PausingSectorDecisionMaker::default();

        check_and_apply_sbas_with(&mut game, &mut queue, &mut dm).expect("first prompt");
        assert_eq!(dm.prompted_player, Some(bob));
        assert_eq!(game.sector_designation(alice_creature), None);
        assert_eq!(game.sector_designation(bob_creature), None);

        dm.respond(1);
        check_and_apply_sbas_with(&mut game, &mut queue, &mut dm).expect("second prompt");
        assert_eq!(dm.prompted_player, Some(alice));
        assert_eq!(game.sector_designation(alice_creature), None);
        assert_eq!(game.sector_designation(bob_creature), None);

        dm.respond(2);
        check_and_apply_sbas_with(&mut game, &mut queue, &mut dm).expect("atomic commit");
        assert_eq!(game.sector_designation(bob_creature), Some(Beta));
        assert_eq!(game.sector_designation(alice_creature), Some(Gamma));
    }

    struct PendingLegendChoiceDm {
        object_prompts: usize,
    }

    impl DecisionMaker for PendingLegendChoiceDm {
        fn awaiting_choice(&self) -> bool {
            self.object_prompts > 0
        }

        fn decide_objects(
            &mut self,
            _game: &GameState,
            _ctx: &crate::decisions::context::SelectObjectsContext,
        ) -> Vec<ObjectId> {
            self.object_prompts += 1;
            Vec::new()
        }
    }

    #[test]
    fn settled_sba_defers_checkpoint_until_an_action_or_trigger() {
        let mut game = crate::tests::test_helpers::setup_two_player_game();
        let player = PlayerId::from_index(0);
        let mut queue = TriggerQueue::new();
        let mut dm = crate::decision::AutoPassDecisionMaker;
        game.refresh_continuous_state().unwrap();
        let mut checkpoint = None;
        assert!(sba_scans_are_first(&game, &queue));
        check_and_apply_sbas_with_inner(&mut game, &mut queue, &mut dm, &mut checkpoint).unwrap();
        assert!(checkpoint.is_none());
        let victim = crate::cards::CardDefinitionBuilder::new(crate::ids::CardId::new(), "Frail")
            .card_types(vec![CardType::Creature])
            .power_toughness(crate::card::PowerToughness::fixed(1, 0))
            .build();
        let id = game.create_object_from_definition(&victim, player, Zone::Battlefield);
        game.refresh_continuous_state().unwrap();
        assert!(sba_scans_are_first(&game, &queue));
        check_and_apply_sbas_with_inner(&mut game, &mut queue, &mut dm, &mut checkpoint).unwrap();
        let (before, original_queue) = checkpoint.expect("first action must save its inputs");
        assert!(before.battlefield.contains(&id));
        assert!(original_queue.is_fully_empty());
        assert!(!game.battlefield.contains(&id));
    }

    #[test]
    fn legend_rule_choice_is_not_committed_while_awaiting_decision() {
        let mut game = crate::tests::test_helpers::setup_two_player_game();
        let alice = PlayerId::from_index(0);

        let legend = crate::cards::CardDefinitionBuilder::new(
            crate::ids::CardId::from_raw(91_200),
            "Pending Legend",
        )
        .supertypes(vec![crate::types::Supertype::Legendary])
        .card_types(vec![CardType::Creature])
        .power_toughness(crate::card::PowerToughness::fixed(2, 2))
        .build();
        let first = game.create_object_from_definition(&legend, alice, Zone::Battlefield);
        let second = game.create_object_from_definition(&legend, alice, Zone::Battlefield);

        let mut trigger_queue = TriggerQueue::new();
        let mut dm = PendingLegendChoiceDm { object_prompts: 0 };
        check_and_apply_sbas_with(&mut game, &mut trigger_queue, &mut dm)
            .expect("SBA check should surface the legend prompt without failing");

        assert_eq!(dm.object_prompts, 1);
        for id in [first, second] {
            assert_eq!(
                game.object(id).map(|object| object.zone),
                Some(Zone::Battlefield),
                "no legend may be killed by the fallback while the choice is pending"
            );
        }
    }

    #[test]
    fn trigger_program_targets_keep_triggering_object_tag_context() {
        let mut game = crate::tests::test_helpers::setup_two_player_game();
        let alice = PlayerId::from_index(0);

        let lesser_creature = crate::cards::CardDefinitionBuilder::new(
            crate::ids::CardId::from_raw(91_102),
            "Lesser Creature",
        )
        .mana_cost(crate::mana::ManaCost::from_pips(vec![vec![
            crate::mana::ManaSymbol::Green,
        ]]))
        .card_types(vec![CardType::Creature])
        .build();
        let lesser_id =
            game.create_object_from_definition(&lesser_creature, alice, Zone::Battlefield);

        let target_filter = crate::target::ObjectFilter::creature()
            .controlled_by(crate::target::PlayerFilter::You)
            .match_tagged(
                crate::tag::TagKey::from("triggering"),
                crate::target::TaggedOpbjectRelation::ManaValueLtTagged,
            );
        let target_spec = ChooseSpec::target(ChooseSpec::Object(target_filter))
            .with_count(crate::effect::ChoiceCount::up_to(1));
        let mut ability = crate::ability::Ability::triggered(
            crate::triggers::Trigger::enters_battlefield(
                crate::target::ObjectFilter::creature()
                    .controlled_by(crate::target::PlayerFilter::You),
                None,
            ),
            vec![
                Effect::tag_triggering_object("triggering"),
                Effect::new(crate::effects::ReturnToHandEffect::with_spec(
                    target_spec.clone(),
                )),
            ],
        );
        if let crate::ability::AbilityKind::Triggered(triggered) = &mut ability.kind {
            triggered.choices = vec![target_spec];
        }

        let source = crate::cards::CardDefinitionBuilder::new(
            crate::ids::CardId::from_raw(91_103),
            "Contextual Trigger Source",
        )
        .mana_cost(crate::mana::ManaCost::from_pips(vec![
            vec![crate::mana::ManaSymbol::Green],
            vec![crate::mana::ManaSymbol::Green],
            vec![crate::mana::ManaSymbol::Green],
        ]))
        .card_types(vec![CardType::Creature])
        .with_ability(ability)
        .build();
        let source_id = game.create_object_from_definition(&source, alice, Zone::Battlefield);
        let source_snapshot = crate::snapshot::ObjectSnapshot::from_object(
            game.object(source_id)
                .expect("trigger source should exist on battlefield"),
            &game,
        );
        let event = TriggerEvent::new_with_provenance(
            crate::events::zones::ZoneChangeEvent::with_cause(
                source_id,
                Zone::Hand,
                Zone::Battlefield,
                crate::events::cause::EventCause::effect(),
                Some(source_snapshot),
            ),
            crate::provenance::ProvNodeId::default(),
        );

        let mut trigger_queue = TriggerQueue::new();
        for trigger in crate::triggers::check_triggers(&game, &event) {
            trigger_queue.add(trigger);
        }
        assert_eq!(trigger_queue.entries.len(), 1);

        let mut dm = ChooseRequiredObjectTarget {
            target: lesser_id,
            target_prompts: 0,
        };
        put_triggers_on_stack_with_dm(&mut game, &mut trigger_queue, &mut dm)
            .expect("trigger with contextual target should stack");

        assert_eq!(dm.target_prompts, 1);
        assert_eq!(game.stack.len(), 1);
        assert_eq!(game.stack[0].targets, vec![Target::Object(lesser_id)]);
    }

    #[test]
    fn modal_trigger_chooses_mode_then_targets_before_stacking() {
        let mut game = crate::tests::test_helpers::setup_two_player_game();
        let alice = PlayerId::from_index(0);
        let bob = PlayerId::from_index(1);

        let graveyard_target = crate::cards::CardDefinitionBuilder::new(
            crate::ids::CardId::from_raw(91_100),
            "Graveyard Target",
        )
        .card_types(vec![CardType::Instant])
        .build();
        let graveyard_target_id =
            game.create_object_from_definition(&graveyard_target, bob, Zone::Graveyard);
        let graveyard_target_stable_id = game
            .object(graveyard_target_id)
            .expect("graveyard target should exist")
            .stable_id;

        let modal_effect = Effect::choose_one(vec![
            crate::effect::EffectMode::new(
                "Discard a card. If you do, draw a card.",
                vec![Effect::discard(1), Effect::draw(1)],
            ),
            crate::effect::EffectMode::new(
                "Exile up to one target card from a graveyard.",
                vec![Effect::exile(
                    ChooseSpec::target(ChooseSpec::card_in_zone(Zone::Graveyard))
                        .with_count(crate::effect::ChoiceCount::up_to(1)),
                )],
            ),
        ]);
        let kavu = crate::cards::CardDefinitionBuilder::new(
            crate::ids::CardId::from_raw(91_101),
            "Territorial Kavu",
        )
        .card_types(vec![CardType::Creature])
        .with_ability(crate::ability::Ability::triggered(
            crate::triggers::Trigger::this_attacks(),
            vec![modal_effect],
        ))
        .build();
        let kavu_id = game.create_object_from_definition(&kavu, alice, Zone::Battlefield);

        let attack_event = TriggerEvent::new_with_provenance(
            crate::events::combat::CreatureAttackedEvent::new(
                kavu_id,
                crate::triggers::AttackEventTarget::Player(bob),
            ),
            crate::provenance::ProvNodeId::default(),
        );
        let mut trigger_queue = TriggerQueue::new();
        for trigger in crate::triggers::check_triggers(&game, &attack_event) {
            trigger_queue.add(trigger);
        }
        assert_eq!(trigger_queue.entries.len(), 1);

        let mut dm = ChooseExileModeTarget {
            target: graveyard_target_id,
            mode_prompts: 0,
            target_prompts: 0,
        };
        put_triggers_on_stack_with_dm(&mut game, &mut trigger_queue, &mut dm)
            .expect("Kavu trigger should be put on the stack");

        assert_eq!(dm.mode_prompts, 1);
        assert_eq!(dm.target_prompts, 1);
        assert!(trigger_queue.is_empty());
        assert_eq!(game.stack.len(), 1);
        assert_eq!(game.stack[0].chosen_modes.as_deref(), Some(&[1][..]));
        assert_eq!(
            game.stack[0].targets,
            vec![Target::Object(graveyard_target_id)]
        );
        assert_eq!(game.stack[0].target_assignments.len(), 1);

        resolve_stack_entry_with_dm_and_triggers(&mut game, &mut dm, &mut trigger_queue)
            .expect("Kavu trigger should resolve").expect_complete();
        let exiled_id = game
            .find_object_by_stable_id(graveyard_target_stable_id)
            .expect("target should still exist after moving zones");
        assert_eq!(
            game.object(exiled_id).map(|object| object.zone),
            Some(Zone::Exile)
        );
    }

    #[test]
    fn multiplayer_800_4d_discards_queued_trigger_controlled_by_player_who_left() {
        let mut game = GameState::new(vec!["Alice".into(), "Bob".into(), "Charlie".into()], 20);
        let alice = PlayerId::from_index(0);
        let bob = PlayerId::from_index(1);
        let watcher = crate::cards::CardDefinitionBuilder::new(
            crate::ids::CardId::from_raw(91_104),
            "Departed Trigger Controller",
        )
        .card_types(vec![CardType::Artifact])
        .with_ability(crate::ability::Ability::triggered(
            crate::triggers::Trigger::player_loses_game(crate::target::PlayerFilter::Opponent),
            vec![Effect::gain_life(1)],
        ))
        .build();
        game.create_object_from_definition(&watcher, alice, Zone::Battlefield);
        assert!(
            game.mark_player_lost(bob)
                .expect("checked designation/departure fixture")
        );
        let event = game
            .take_pending_trigger_events()
            .into_iter()
            .find(|event| event.kind() == crate::events::EventKind::PlayerLosesGame)
            .expect("Bob's loss should produce an event");
        let mut trigger_queue = TriggerQueue::new();
        for trigger in crate::triggers::check_triggers(&game, &event) {
            trigger_queue.add(trigger);
        }
        assert_eq!(trigger_queue.entries.len(), 1);
        assert!(
            game.leave_game(alice)
                .expect("checked designation/departure fixture")
        );
        let mut dm = crate::decision::AutoPassDecisionMaker;

        put_triggers_on_stack_with_dm(&mut game, &mut trigger_queue, &mut dm)
            .expect("discarding an ineligible trigger should succeed");

        assert!(trigger_queue.is_empty());
        assert!(game.stack.is_empty());
    }

    #[test]
    fn ability_triggered_event_uses_second_stacking_pass_without_self_recursion() {
        let mut game = crate::tests::test_helpers::setup_two_player_game();
        let alice = PlayerId::from_index(0);

        let ordinary = crate::cards::CardDefinitionBuilder::new(
            crate::ids::CardId::from_raw(91_113),
            "Ordinary Upkeep Trigger",
        )
        .card_types(vec![CardType::Enchantment])
        .with_ability(crate::ability::Ability::triggered(
            crate::triggers::Trigger::beginning_of_upkeep(crate::target::PlayerFilter::You),
            vec![Effect::gain_life(1)],
        ))
        .build();
        game.create_object_from_definition(&ordinary, alice, Zone::Battlefield);

        let watcher = crate::cards::CardDefinitionBuilder::new(
            crate::ids::CardId::from_raw(91_114),
            "Ability Trigger Watcher",
        )
        .card_types(vec![CardType::Enchantment])
        .with_ability(crate::ability::Ability::triggered(
            crate::triggers::Trigger::another_ability_triggers(),
            vec![Effect::gain_life(2)],
        ))
        .build();
        game.create_object_from_definition(&watcher, alice, Zone::Battlefield);

        let event = TriggerEvent::new_with_provenance(
            crate::events::phase::BeginningOfUpkeepEvent::new(alice),
            crate::provenance::ProvNodeId::default(),
        );
        let mut trigger_queue = TriggerQueue::new();
        for trigger in crate::triggers::check_triggers(&game, &event) {
            trigger_queue.add(trigger);
        }
        assert_eq!(trigger_queue.entries.len(), 1);

        put_triggers_on_stack(&mut game, &mut trigger_queue)
            .expect("both stacking passes should complete");

        let names = game
            .stack
            .iter()
            .map(|entry| entry.source_name.as_deref().unwrap_or("?"))
            .collect::<Vec<_>>();
        assert_eq!(
            names,
            vec!["Ordinary Upkeep Trigger", "Ability Trigger Watcher"],
            "ordinary triggers stack in the first pass and trigger-on-trigger abilities in the second"
        );
        assert!(trigger_queue.is_empty());
        assert!(
            !trigger_queue.has_ability_triggered_events(),
            "the watcher's own trigger must not recursively trigger itself"
        );
    }

    #[test]
    fn ability_triggered_second_pass_follows_complete_first_pass_apnap_order() {
        let mut game = crate::tests::test_helpers::setup_two_player_game();
        let alice = PlayerId::from_index(0);
        let bob = PlayerId::from_index(1);
        game.turn.active_player = alice;

        for (card_id, name, controller) in [
            (91_115, "Alice Ordinary", alice),
            (91_116, "Bob Ordinary", bob),
        ] {
            let ordinary = crate::cards::CardDefinitionBuilder::new(
                crate::ids::CardId::from_raw(card_id),
                name,
            )
            .card_types(vec![CardType::Enchantment])
            .with_ability(crate::ability::Ability::triggered(
                crate::triggers::Trigger::beginning_of_upkeep(crate::target::PlayerFilter::Any),
                vec![Effect::gain_life(1)],
            ))
            .build();
            game.create_object_from_definition(&ordinary, controller, Zone::Battlefield);
        }

        let watcher = crate::cards::CardDefinitionBuilder::new(
            crate::ids::CardId::from_raw(91_117),
            "Alice Ability Watcher",
        )
        .card_types(vec![CardType::Enchantment])
        .with_ability(crate::ability::Ability::triggered(
            crate::triggers::Trigger::another_ability_triggers(),
            vec![Effect::gain_life(2)],
        ))
        .build();
        game.create_object_from_definition(&watcher, alice, Zone::Battlefield);

        let event = TriggerEvent::new_with_provenance(
            crate::events::phase::BeginningOfUpkeepEvent::new(alice),
            crate::provenance::ProvNodeId::default(),
        );
        let mut trigger_queue = TriggerQueue::new();
        for trigger in crate::triggers::check_triggers(&game, &event) {
            trigger_queue.add(trigger);
        }

        put_triggers_on_stack(&mut game, &mut trigger_queue)
            .expect("two-pass APNAP stacking should complete");

        let names = game
            .stack
            .iter()
            .map(|entry| entry.source_name.as_deref().unwrap_or("?"))
            .collect::<Vec<_>>();
        assert_eq!(
            names,
            vec![
                "Alice Ordinary",
                "Bob Ordinary",
                "Alice Ability Watcher",
                "Alice Ability Watcher",
            ],
            "both controllers' ordinary triggers must stack before the active player's trigger-on-trigger entries"
        );
    }

    #[test]
    fn do_this_only_once_each_turn_counts_performed_choices_not_triggers() {
        use std::collections::VecDeque;

        /// Answers "may" prompts from a script and counts how many it saw.
        struct ScriptedMay {
            answers: VecDeque<bool>,
            prompts: usize,
        }
        impl crate::decision::DecisionMaker for ScriptedMay {
            fn decide_boolean(
                &mut self,
                _game: &GameState,
                _ctx: &crate::decisions::context::BooleanContext,
            ) -> bool {
                self.prompts += 1;
                self.answers.pop_front().unwrap_or(false)
            }
        }

        let mut game = crate::tests::test_helpers::setup_two_player_game();
        let alice = PlayerId::from_index(0);
        let mut limited = crate::ability::Ability::triggered(
            crate::triggers::Trigger::beginning_of_upkeep(crate::target::PlayerFilter::You),
            vec![Effect::may(vec![Effect::gain_life(1)])],
        );
        let crate::ability::AbilityKind::Triggered(triggered) = &mut limited.kind else {
            unreachable!();
        };
        triggered.intervening_if = Some(crate::ConditionExpr::DoThisMaxTimesEachTurn(1));
        let card = crate::cards::CardDefinitionBuilder::new(
            crate::ids::CardId::from_raw(91_120),
            "Once Each Turn Watcher",
        )
        .card_types(vec![CardType::Enchantment])
        .with_ability(limited)
        .build();
        game.create_object_from_definition(&card, alice, Zone::Battlefield);
        let event = TriggerEvent::new_with_provenance(
            crate::events::phase::BeginningOfUpkeepEvent::new(alice),
            crate::provenance::ProvNodeId::default(),
        );

        let mut dm = ScriptedMay {
            answers: VecDeque::from([false, true, true]),
            prompts: 0,
        };
        let life = |game: &GameState| game.player(alice).expect("alice").life;
        let mut expected = Vec::new();
        for round in 0..3 {
            let mut trigger_queue = TriggerQueue::new();
            for trigger in crate::triggers::check_triggers(&game, &event) {
                trigger_queue.add(trigger);
            }
            put_triggers_on_stack(&mut game, &mut trigger_queue)
                .expect("the limited ability still triggers");
            // CR 603.2h: once the action was taken this turn, the ability
            // no longer triggers.
            if round < 2 {
                assert_eq!(game.stack.len(), 1, "triggers until the action is taken");
                crate::game_loop::resolve_stack_entry_with(&mut game, &mut dm)
                    .expect("the limited ability resolves").expect_complete();
            } else {
                assert!(
                    game.stack.is_empty(),
                    "no trigger after the action was taken"
                );
            }
            expected.push((dm.prompts, life(&game)));
        }
        assert_eq!(
            expected,
            vec![(1, 20), (2, 21), (2, 21)],
            "declining leaves the choice available; once performed it is no longer offered"
        );

        game.turn_store.turn_history.clear_for_new_turn();
        dm.answers = VecDeque::from([true]);
        let mut trigger_queue = TriggerQueue::new();
        for trigger in crate::triggers::check_triggers(&game, &event) {
            trigger_queue.add(trigger);
        }
        put_triggers_on_stack(&mut game, &mut trigger_queue).expect("next turn trigger");
        crate::game_loop::resolve_stack_entry_with(&mut game, &mut dm).expect("resolves").expect_complete();
        assert_eq!(
            (dm.prompts, life(&game)),
            (3, 22),
            "the limit resets each turn"
        );
    }

    #[test]
    fn ability_triggered_events_respect_trigger_frequency_before_second_pass() {
        let mut game = crate::tests::test_helpers::setup_two_player_game();
        let alice = PlayerId::from_index(0);

        let mut limited_ability = crate::ability::Ability::triggered(
            crate::triggers::Trigger::beginning_of_upkeep(crate::target::PlayerFilter::You),
            vec![Effect::gain_life(1)],
        );
        let crate::ability::AbilityKind::Triggered(triggered) = &mut limited_ability.kind else {
            unreachable!();
        };
        triggered.intervening_if = Some(crate::ConditionExpr::MaxTimesEachTurn(1));

        let ordinary = crate::cards::CardDefinitionBuilder::new(
            crate::ids::CardId::from_raw(91_118),
            "Limited Ordinary Trigger",
        )
        .card_types(vec![CardType::Enchantment])
        .with_ability(limited_ability)
        .build();
        game.create_object_from_definition(&ordinary, alice, Zone::Battlefield);

        let watcher = crate::cards::CardDefinitionBuilder::new(
            crate::ids::CardId::from_raw(91_119),
            "Limited Ability Watcher",
        )
        .card_types(vec![CardType::Enchantment])
        .with_ability(crate::ability::Ability::triggered(
            crate::triggers::Trigger::another_ability_triggers(),
            vec![Effect::gain_life(2)],
        ))
        .build();
        game.create_object_from_definition(&watcher, alice, Zone::Battlefield);

        let event = TriggerEvent::new_with_provenance(
            crate::events::phase::BeginningOfUpkeepEvent::new(alice),
            crate::provenance::ProvNodeId::default(),
        );
        let mut trigger_queue = TriggerQueue::new();
        for _ in 0..2 {
            for trigger in crate::triggers::check_triggers(&game, &event) {
                trigger_queue.add(trigger);
            }
        }

        put_triggers_on_stack(&mut game, &mut trigger_queue)
            .expect("frequency-limited two-pass stacking should complete");
        let names = game
            .stack
            .iter()
            .map(|entry| entry.source_name.as_deref().unwrap_or("?"))
            .collect::<Vec<_>>();
        assert_eq!(
            names,
            vec!["Limited Ordinary Trigger", "Limited Ability Watcher"],
            "a suppressed extra occurrence must not emit a spurious AbilityTriggered event"
        );
    }
}
