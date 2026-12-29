use super::*;

// ============================================================================
// Full Turn Execution
// ============================================================================

/// Execute a complete turn using a DecisionMaker.
///
/// This is the full-featured version that properly handles all combat decisions.
pub fn execute_turn_with(
    game: &mut GameState,
    combat: &mut CombatState,
    trigger_queue: &mut TriggerQueue,
    decision_maker: &mut impl DecisionMaker,
) -> Result<ExecutionProgress<()>, GameLoopError> {
    let mut capture = DecisionCapture::new(decision_maker);
    if let Some(prompt) = capture.suspension() {
        return Ok(ExecutionProgress::Pending(prompt));
    }
    let before = (game.clone(), trigger_queue.clone(), combat.clone());
    let progress = drive_turn(game, combat, trigger_queue, &mut capture);
    if matches!(progress, Ok(ExecutionProgress::Pending(_))) {
        game.restore_execution_checkpoint(before.0, true);
        *trigger_queue = before.1;
        *combat = before.2;
    }
    progress
}

fn drive_turn(
    game: &mut GameState,
    combat: &mut CombatState,
    trigger_queue: &mut TriggerQueue,
    decision_maker: &mut DecisionCapture<'_>,
) -> Result<ExecutionProgress<()>, GameLoopError> {
    use crate::turn_runner::{TurnAction, TurnRunner};

    let mut runner = TurnRunner::new();

    loop {
        check_turn_deadline()?;
        if let Some(prompt) = decision_maker.suspension() {
            return Ok(ExecutionProgress::Pending(prompt));
        }
        match runner.advance(game, trigger_queue)? {
            TurnAction::Continue => continue,

            TurnAction::RunPriority => {
                match run_priority_loop_with(game, trigger_queue, decision_maker)? {
                    ExecutionProgress::Complete(()) => runner.priority_done(),
                    ExecutionProgress::Pending(prompt) => return Ok(ExecutionProgress::Pending(prompt)),
                    ExecutionProgress::GameOver(result) => {
                        *combat = runner.combat().clone();
                        return Ok(ExecutionProgress::GameOver(result));
                    }
                }
            }

            TurnAction::Decision(ctx) => {
                match ctx {
                    crate::decisions::context::DecisionContext::Attackers(ref actx) => {
                        let declarations: Vec<crate::decision::AttackerDeclaration> =
                            decision_maker
                                .decide_attackers(game, actx)
                                .into_iter()
                                .map(|d| crate::decision::AttackerDeclaration {
                                    creature: d.creature,
                                    target: d.target,
                                })
                                .collect();
                        runner.respond_attackers(declarations);
                    }
                    crate::decisions::context::DecisionContext::Blockers(ref bctx) => {
                        let defending_player = bctx.player;
                        let declarations: Vec<crate::decision::BlockerDeclaration> = decision_maker
                            .decide_blockers(game, bctx)
                            .into_iter()
                            .map(|d| crate::decision::BlockerDeclaration {
                                blocker: d.blocker,
                                blocking: d.blocking,
                            })
                            .collect();
                        runner.respond_blockers(declarations, defending_player);
                    }
                    crate::decisions::context::DecisionContext::SelectObjects(ref obj_ctx) => {
                        let cards = decision_maker.decide_objects(game, obj_ctx);
                        runner.respond_discard(cards);
                    }
                    crate::decisions::context::DecisionContext::Boolean(ref boolean_ctx) => {
                        runner.respond_boolean(decision_maker.decide_boolean(game, boolean_ctx));
                    }
                    crate::decisions::context::DecisionContext::SelectOptions(ref options_ctx) => {
                        runner.respond_options(decision_maker.decide_options(game, options_ctx));
                    }
                    crate::decisions::context::DecisionContext::ManaPayment(ref payment_ctx) => {
                        runner.respond_mana_payment(
                            decision_maker.decide_mana_payment(game, payment_ctx),
                        );
                    }
                    crate::decisions::context::DecisionContext::Order(ref order_ctx) => {
                        runner.respond_order(decision_maker.decide_order(game, order_ctx));
                    }
                    crate::decisions::context::DecisionContext::Distribute(ref distribute_ctx) => {
                        // CR 510.1c-d combat-damage division.
                        runner.respond_distribute(
                            decision_maker.decide_distribute(game, distribute_ctx),
                        );
                    }
                    crate::decisions::context::DecisionContext::Number(ref ctx) => {
                        runner.respond_number(decision_maker.decide_number(game, ctx));
                    }
                    crate::decisions::context::DecisionContext::TextInput(ref ctx) => {
                        runner.respond_text(decision_maker.decide_text(game, ctx));
                    }
                    crate::decisions::context::DecisionContext::Colors(ref ctx) => {
                        runner.respond_colors(decision_maker.decide_colors(game, ctx));
                    }
                    crate::decisions::context::DecisionContext::Counters(ref ctx) => {
                        runner.respond_counters(decision_maker.decide_counters(game, ctx));
                    }
                    crate::decisions::context::DecisionContext::Partition(ref ctx) => {
                        runner.respond_partition(decision_maker.decide_partition(game, ctx));
                    }
                    crate::decisions::context::DecisionContext::Proliferate(ref ctx) => {
                        runner.respond_proliferate(decision_maker.decide_proliferate(game, ctx));
                    }
                    crate::decisions::context::DecisionContext::Targets(ref ctx) => {
                        runner.respond_targets(decision_maker.decide_targets(game, ctx));
                    }
                    crate::decisions::context::DecisionContext::Priority(ref ctx) => {
                        runner.respond_priority(decision_maker.decide_priority(game, ctx));
                    }
                    _ => {
                        return Err(GameLoopError::InvalidState(
                            "unsupported runner decision".into(),
                        ));
                    }
                }
            }

            TurnAction::TurnComplete => {
                // Sync the runner's combat state back to the caller's combat ref
                *combat = runner.combat().clone();
                return Ok(ExecutionProgress::Complete(()));
            }

            TurnAction::GameOver(result) => {
                *combat = runner.combat().clone();
                return Ok(ExecutionProgress::GameOver(result));
            }
        }
    }
}

/// Generate step trigger events and add them to the queue.
pub fn generate_and_queue_step_triggers(game: &mut GameState, trigger_queue: &mut TriggerQueue) {
    // Phase/step changes can invalidate conditions on triggered abilities.
    if let Err(error) = game.refresh_continuous_state() {
        game.record_token_resource_failure(&crate::effects::ExecutionError::ContinuousDiscovery(error));
        return;
    }
    let events = crate::triggers::check::generate_step_trigger_events_for_active_players(game);
    // CR 805.4d: with shared team turns each active player gets a step event,
    // but only abilities that refer back to "that player" trigger once per
    // event; every other ability triggers once (from the first event).
    let dedupe = game.shared_team_turns_enabled() && events.len() > 1;
    let mut seen_in_prior_events = std::collections::HashSet::new();
    for event in events {
        let event = game.ensure_trigger_event_provenance(event);
        if !dedupe {
            queue_triggers_from_event(game, trigger_queue, event.clone(), true);
            queue_inherent_radiation_trigger(game, trigger_queue, &event);
            continue;
        }
        let mut scratch = TriggerQueue::new();
        queue_triggers_from_event(game, &mut scratch, event.clone(), true);
        queue_inherent_radiation_trigger(game, &mut scratch, &event);
        let mut present_in_this_event = std::collections::HashSet::new();
        trigger_queue.class_event_choices.append(&mut scratch.class_event_choices);
        for entry in scratch.take_all() {
            if !crate::triggers::check::triggered_ability_refers_to_trigger_player(&entry.ability)
            {
                let key = (entry.source_stable_id, entry.trigger_identity, entry.controller);
                present_in_this_event.insert(key);
                if seen_in_prior_events.contains(&key) {
                    continue;
                }
            }
            trigger_queue.add(entry);
        }
        seen_in_prior_events.extend(present_in_this_event);
    }
}

/// CR 728.1 gives rad counters an inherent, sourceless intervening-if trigger.
fn queue_inherent_radiation_trigger(
    game: &GameState,
    trigger_queue: &mut TriggerQueue,
    event: &TriggerEvent,
) {
    let Some(precombat_main) =
        event.downcast::<crate::events::phase::BeginningOfPrecombatMainPhaseEvent>()
    else {
        return;
    };
    let controller = precombat_main.player;
    if game
        .player(controller)
        .map_or(0, |player| player.counter_count(CounterType::Rad))
        == 0
    {
        return;
    }

    let ability = crate::ability::TriggeredAbility {
        trigger: crate::triggers::Trigger::beginning_of_precombat_main_phase(
            crate::target::PlayerFilter::Any,
        ),
        effects: crate::resolution::ResolutionProgram::from_effects(vec![Effect::new(
            crate::effects::RadiationEffect::new(),
        )]),
        choices: Vec::new(),
        intervening_if: Some(crate::ConditionExpr::PlayerHasCountersOrMore {
            player: crate::target::PlayerFilter::You,
            counter_type: CounterType::Rad,
            count: 1,
        }),
        presentation_label: None,
    };
    let trigger_identity = crate::triggers::compute_trigger_identity(&ability);
    let source = ObjectId::from_raw(u64::MAX - 2);
    trigger_queue.add(TriggeredAbilityEntry {
        linked_exile_owner: None,
        source_number_owner: None,
        source,
        controller,
        x_value: None,
        event_value_amount: None,
        ability,
        triggering_event: event.clone(),
        source_stable_id: StableId::from(source),
        source_name: "Rad counters".to_string(),
        source_snapshot: None,
        tagged_objects: std::collections::HashMap::new(),
        source_kind: crate::triggers::TriggeredAbilitySourceKind::GameRule,
        trigger_identity,
    });
}

/// Generate damage trigger events from combat damage.
pub(super) fn generate_damage_triggers(
    game: &mut GameState,
    events: &[CombatDamageEvent],
    trigger_queue: &mut TriggerQueue,
) {
    // Checked combat execution can already capture subscribers while the
    // simultaneous observer frame still exists. Transfer those exact entries
    // to the caller's queue; captured receipts must not be matched again.
    let receipts = events
        .iter()
        .flat_map(|event| {
            event.damage_receipt.iter().chain(
                event
                    .consequence_outcome
                    .iter()
                    .flat_map(|outcome| outcome.events.iter()),
            )
        })
        .map(|event| event.occurrence_key())
        .collect::<std::collections::HashSet<_>>();
    let mut unrelated = Vec::new();
    // CR 726.2: "one or more creatures a player controls" deal combat damage
    // to the initiative holder triggers once per controller per damage batch.
    let initiative_source = ObjectId::from_raw(u64::MAX - 1);
    let mut initiative_transfers = std::collections::HashSet::new();
    let mut captured_damage_groups: std::collections::HashMap<DamageBatchTriggerKey, Vec<usize>> = Default::default();
    let mut captured_life_loss_groups: std::collections::HashSet<DamageBatchTriggerKey> =
        std::collections::HashSet::new();
    for entry in std::mem::take(&mut game.effect_store.pending_trigger_entries) {
        if receipts.contains(&entry.triggering_event.occurrence_key()) {
            if entry.source == initiative_source
                && !initiative_transfers.insert(entry.trigger_identity)
            {
                continue;
            }
            // Preserve repeated trigger instances from the same occurrence,
            // but merge another assignment of the same simultaneous source.
            if let Some(group @ crate::triggers::matcher_trait::SimultaneousTriggerKey::DamageSource(_)) =
                entry.ability.trigger.simultaneous_trigger_key(&entry.triggering_event)
            {
                let indices = captured_damage_groups
                    .entry((entry.source_stable_id, entry.trigger_identity, group)).or_default();
                if let Some(&first) = indices.first()
                    && trigger_queue.entries[first].triggering_event.occurrence_key()
                        != entry.triggering_event.occurrence_key()
                {
                    for &index in indices.iter() {
                        let existing = &mut trigger_queue.entries[index];
                        if let Some(amount) = entry.event_value_amount {
                            existing.event_value_amount = Some(existing.event_value_amount
                                .unwrap_or(0).saturating_add(amount));
                        }
                        crate::triggers::merge_trigger_group_tags(
                            &mut existing.tagged_objects, &entry.tagged_objects,
                        );
                    }
                    continue;
                }
                indices.push(trigger_queue.entries.len());
            }
            // The captured route needs the same life-loss grouping as the
            // ordered route below: one combat damage step's life loss is one
            // event for "one or more" and "for the first time each turn"
            // triggers (Gonti's Machinations; CR 603.2c, 510.2).
            if let Some(group) = captured_life_loss_group(&entry)
                && !captured_life_loss_groups.insert((
                    entry.source_stable_id,
                    entry.trigger_identity,
                    group,
                ))
            {
                continue;
            }
            trigger_queue.add(entry);
        } else {
            unrelated.push(entry);
        }
    }
    game.effect_store.pending_trigger_entries = unrelated;
    game.clear_combat_damage_player_batch_hits();
    game.clear_combat_damage_object_batch_hits();
    if events.is_empty() {
        return;
    }

    // Even the incremental matcher must see the complete damage occurrence
    // before testing an amount threshold on its first assignment.
    let mut completed = events.to_vec();
    prepare_combat_damage_receipts(game, &mut completed);
    let events = completed.as_slice();

    // The common large-board case has no damage/life-loss subscribers or
    // designation state whose matching depends on earlier events in this
    // batch. Build and check all of its events against one stable derived view
    // and trigger registry. Keep the ordered path below for mechanics whose
    // existing semantics intentionally update transient state between hits.
    if can_batch_combat_damage_trigger_events(game) {
        let mut trigger_events = Vec::with_capacity(events.len().saturating_mul(2));
        for event in events {
            let (damage_event, life_loss_event) = combat_damage_trigger_events(game, event);
            trigger_events.extend(damage_event);
            trigger_events.extend(life_loss_event);
            trigger_events.extend(combat_lifelink_trigger_events(event));
        }
        crate::events::damage::bind_received_damage_amounts(&mut trigger_events);
        // Delayed triggers ("whenever that creature deals combat damage to a
        // player this turn") watch these events too; the simultaneous path
        // only consults abilities on objects.
        queue_delayed_triggers_for_simultaneous_events(game, trigger_queue, &trigger_events);
        queue_triggers_for_simultaneous_events(game, trigger_queue, trigger_events);
        game.clear_combat_damage_player_batch_hits();
        game.clear_combat_damage_object_batch_hits();
        return;
    }

    // CR 510.2: every assignment below is one simultaneous damage event.
    let previous_batch_start = game.history_for_publication().begin_simultaneous_batch();
    let mut damage_batch_groups = std::collections::HashMap::new();
    // "Whenever one or more opponents lose life": every player's combat
    // life loss is part of the same event (CR 510.2), so it triggers once.
    let mut life_loss_groups_seen: std::collections::HashSet<DamageBatchTriggerKey> =
        std::collections::HashSet::new();
    for event in events {
        let (damage_event, life_loss_event) = combat_damage_trigger_events(game, event);
        if let Some(damage_event) = damage_event {
            queue_incremental_combat_damage_event(
                game,
                trigger_queue,
                damage_event,
                &mut damage_batch_groups,
            );
        }
        for life_event in life_loss_event {
            let mut candidates = TriggerQueue::new();
            queue_triggers_from_event(game, &mut candidates, life_event, true);
            for candidate in candidates.entries {
                // "Whenever you lose life for the first time each turn"
                // (Gonti's Machinations): the life lost to one combat damage
                // step's simultaneous assignments is one first-time event, so
                // the ability triggers once (CR 603.2c, 510.2).
                let first_time_group = candidate
                    .ability
                    .intervening_if
                    .as_ref()
                    .is_some_and(condition_requires_first_time_this_turn)
                    .then_some(crate::triggers::matcher_trait::SimultaneousTriggerKey::LifeLossBatch);
                if let Some(
                    group @ crate::triggers::matcher_trait::SimultaneousTriggerKey::LifeLossBatch,
                ) = candidate
                    .ability
                    .trigger
                    .simultaneous_trigger_key(&candidate.triggering_event)
                    .or(first_time_group)
                    && !life_loss_groups_seen.insert((
                        candidate.source_stable_id,
                        candidate.trigger_identity,
                        group,
                    ))
                {
                    continue;
                }
                trigger_queue.add(candidate);
            }
        }
        for life_gain_event in combat_lifelink_trigger_events(event) {
            queue_triggers_from_event(game, trigger_queue, life_gain_event, true);
        }

        if let DamageEventTarget::Player(player_id) = event.target
            && event.amount > 0
        {
            game.record_combat_damage_player_batch_hit(event.source, player_id);
        }
        if let DamageEventTarget::Object(object_id) = event.target
            && event.amount > 0
        {
            game.record_combat_damage_object_batch_hit(event.source, object_id);
        }
    }
    game.history_for_publication().end_simultaneous_batch(previous_batch_start);
    game.clear_combat_damage_player_batch_hits();
    game.clear_combat_damage_object_batch_hits();
}

fn captured_life_loss_group(
    entry: &crate::triggers::TriggeredAbilityEntry,
) -> Option<crate::triggers::matcher_trait::SimultaneousTriggerKey> {
    use crate::triggers::matcher_trait::SimultaneousTriggerKey;
    if entry.triggering_event.kind() != crate::events::EventKind::LifeLoss {
        return None;
    }
    let first_time_group = entry
        .ability
        .intervening_if
        .as_ref()
        .is_some_and(condition_requires_first_time_this_turn)
        .then_some(SimultaneousTriggerKey::LifeLossBatch);
    match entry
        .ability
        .trigger
        .simultaneous_trigger_key(&entry.triggering_event)
        .or(first_time_group)
    {
        Some(group @ SimultaneousTriggerKey::LifeLossBatch) => Some(group),
        _ => None,
    }
}

fn condition_requires_first_time_this_turn(condition: &crate::ConditionExpr) -> bool {
    match condition {
        crate::ConditionExpr::FirstTimeThisTurn => true,
        crate::ConditionExpr::And(left, right) => {
            condition_requires_first_time_this_turn(left)
                || condition_requires_first_time_this_turn(right)
        }
        _ => false,
    }
}

type DamageBatchTriggerKey = (
    StableId,
    crate::triggers::TriggerIdentity,
    crate::triggers::matcher_trait::SimultaneousTriggerKey,
);

fn queue_incremental_combat_damage_event(
    game: &mut GameState,
    trigger_queue: &mut TriggerQueue,
    event: TriggerEvent,
    damage_batch_groups: &mut std::collections::HashMap<DamageBatchTriggerKey, Vec<usize>>,
) {
    let mut candidates = TriggerQueue::new();
    // Include delayed triggers: a scheduled "deals combat damage" watcher fires
    // from this event like any ability on an object.
    queue_triggers_from_event(game, &mut candidates, event, true);

    // A single event may legitimately match multiple identical ability
    // instances on the same object. Delay publishing their group indices until
    // the whole event has been handled, matching the simultaneous-event path.
    let mut groups_from_this_event: std::collections::HashMap<DamageBatchTriggerKey, Vec<usize>> =
        std::collections::HashMap::new();
    for candidate in candidates.entries {
        use crate::triggers::matcher_trait::SimultaneousTriggerKey;
        // All combat damage is one simultaneous event (CR 510.2): merge the
        // per-assignment matches of "one or more" (DamageBatch) and
        // per-source / per-recipient (DamageSource / DamageTarget) triggers.
        let Some(
            group @ (SimultaneousTriggerKey::DamageBatch
            | SimultaneousTriggerKey::DamageSource(_)
            | SimultaneousTriggerKey::DamageTarget(_)
            | SimultaneousTriggerKey::DamageSourceTarget(_, _)),
        ) = candidate
            .ability
            .trigger
            .simultaneous_trigger_key(&candidate.triggering_event)
        else {
            trigger_queue.add(candidate);
            continue;
        };
        let key = (
            candidate.source_stable_id,
            candidate.trigger_identity,
            group,
        );

        if let Some(existing_indices) = damage_batch_groups.get(&key) {
            for index in existing_indices {
                let Some(existing) = trigger_queue.entries.get_mut(*index) else {
                    continue;
                };
                if let Some(amount) = candidate.event_value_amount {
                    existing.event_value_amount = Some(match group {
                        SimultaneousTriggerKey::DamageBatch => existing
                            .event_value_amount
                            .map_or(amount, |prior| prior.max(amount)),
                        // "that much damage" is the total dealt to (or by)
                        // this object in the event.
                        _ => existing.event_value_amount.unwrap_or(0).saturating_add(amount),
                    });
                }
                // The grouped instance refers to every source of its event
                // ("those creatures").
                crate::triggers::merge_trigger_group_tags(
                    &mut existing.tagged_objects,
                    &candidate.tagged_objects,
                );
                if group == SimultaneousTriggerKey::DamageBatch {
                    crate::triggers::record_damage_batch_player(
                        existing,
                        &candidate.triggering_event,
                    );
                }
            }
            continue;
        }

        let index = trigger_queue.entries.len();
        let mut candidate = candidate;
        if group == SimultaneousTriggerKey::DamageBatch {
            let event = candidate.triggering_event.clone();
            crate::triggers::record_damage_batch_player(&mut candidate, &event);
        }
        trigger_queue.add(candidate);
        groups_from_this_event.entry(key).or_default().push(index);
    }

    for (key, indices) in groups_from_this_event {
        damage_batch_groups.entry(key).or_default().extend(indices);
    }
}

fn can_batch_combat_damage_trigger_events(game: &GameState) -> bool {
    !game.may_have_triggered_abilities_for_event_kind(crate::events::EventKind::Damage)
        && !game.may_have_triggered_abilities_for_event_kind(crate::events::EventKind::LifeLoss)
        && game.initiative().is_none()
        && !matches!(game.player_speed(game.turn.active_player), Some(1..=3))
}

/// CR 510.2: match exact losses against the whole simultaneous result
/// for each player, preserving the individual source receipts for history.
pub(super) fn bind_combat_life_loss_totals<'a>(
    events: impl Iterator<Item = &'a mut TriggerEvent>,
) {
    let mut totals = std::collections::HashMap::new();
    let mut losses = Vec::new();
    for event in events {
        if let Some(loss) = event.downcast::<LifeLossEvent>().filter(|loss| loss.from_damage) {
            *totals.entry(loss.player).or_insert(0u64) += u64::from(loss.amount);
            losses.push(event);
        }
    }
    for event in losses {
        let mut loss = event.downcast::<LifeLossEvent>().expect("collected life loss").clone();
        loss.combat_total = totals.get(&loss.player).copied();
        *event = event.with_inner_event(loss);
    }
}

/// Freeze the whole completed combat occurrence. Shared by publication and
/// the before-additions capture owner, so thresholds and object identities
/// remain identical through either route.
pub(super) fn prepare_combat_damage_receipts(
    game: &mut GameState,
    events: &mut [CombatDamageEvent],
) {
    bind_combat_life_loss_totals(events.iter_mut()
        .filter_map(|event| event.consequence_outcome.as_mut())
        .flat_map(|outcome| outcome.events.iter_mut()));
    if events
        .iter()
        .all(|event| event.amount == 0 || event.damage_receipt.is_some())
    {
        return;
    }
    let batch = game
        .provenance_graph_mut()
        .alloc_root_event(crate::events::EventKind::Damage);
    let mut receipts = events
        .iter()
        .map(|event| combat_damage_trigger_events(game, event).0)
        .collect::<Vec<_>>();
    let mut positive = receipts.iter().flatten().cloned().collect::<Vec<_>>();
    crate::events::damage::bind_received_damage_amounts(&mut positive);
    let mut positive = positive.into_iter();
    for (event, receipt) in events.iter_mut().zip(receipts.iter_mut()) {
        if receipt.is_some() {
            event.damage_receipt = positive
                .next()
                .map(|receipt| receipt.with_simultaneous_batch(batch));
        }
    }
}

/// Build the Damage (and LifeLoss) trigger events for one combat damage event.
///
/// CR 615.1 / 603.2: damage that was entirely prevented (or otherwise not
/// dealt) is never dealt, so a zero-amount combat damage event produces no
/// Damage trigger event ("deals combat damage to a player" can't trigger).
fn combat_damage_trigger_events(
    game: &mut GameState,
    event: &CombatDamageEvent,
) -> (Option<TriggerEvent>, Vec<TriggerEvent>) {
    if let Some(receipt) = &event.damage_receipt {
        return (
            Some(receipt.clone()),
            event
                .consequence_outcome
                .as_ref()
                .map(|outcome| outcome.events.clone())
                .unwrap_or_default(),
        );
    }
    if event.amount == 0 {
        return (
            None,
            event
                .consequence_outcome
                .as_ref()
                .map(|outcome| outcome.events.clone())
                .unwrap_or_default(),
        );
    }
    let damage_target = match event.target {
        DamageEventTarget::Player(p) => EventDamageTarget::Player(p),
        DamageEventTarget::Object(o) => EventDamageTarget::Object(o),
    };
    let damage_event_provenance = game
        .provenance_graph_mut()
        .alloc_root_event(crate::events::EventKind::Damage);
    let source_controller = event
        .source_snapshot
        .as_ref()
        .map(|snapshot| snapshot.controller)
        .or_else(|| game.object(event.source).map(|obj| game.controller_of(obj)));
    let cause = source_controller
        .map(|controller| {
            crate::events::cause::EventCause::from_combat_damage(event.source, controller)
        })
        .unwrap_or_else(crate::events::cause::EventCause::effect);
    let mut damage_event = DamageEvent::with_cause(
        event.source,
        damage_target,
        event.amount,
        true, // is_combat
        cause,
    )
    .with_excess_damage(event.result.excess_damage);
    if let Some(snapshot) = &event.target_snapshot {
        damage_event = damage_event.with_target_snapshot(snapshot.clone());
    } else if let DamageEventTarget::Object(object_id) = event.target
        && let Some(obj) = game.object(object_id)
    {
        damage_event = damage_event.with_target_snapshot(
            crate::snapshot::ObjectSnapshot::from_object_with_calculated_characteristics(obj, game),
        );
    }
    let mut damage_event = TriggerEvent::new_with_provenance(damage_event, damage_event_provenance);
    if let Some(reference) = event.defending_player_reference {
        damage_event = damage_event.with_defending_player_reference(reference);
    }
    if let Some(snapshot) = &event.source_snapshot {
        damage_event = damage_event.with_source_snapshot(snapshot.clone());
    }

    let life_events = event
        .consequence_outcome
        .as_ref()
        .map(|outcome| outcome.events.clone())
        .unwrap_or_default();
    (Some(damage_event), life_events)
}

/// Forward the actual lifelink event or its replacement payload notifications.
fn combat_lifelink_trigger_events(event: &CombatDamageEvent) -> Vec<TriggerEvent> {
    event
        .lifelink_outcome
        .as_ref()
        .map(|outcome| outcome.events.clone())
        .unwrap_or_default()
}

/// Queue combat-damage and life-loss triggers for a batch of combat damage events.
///
/// This is shared by different runtime frontends (CLI/WASM) so they can execute
/// combat damage in step actions while keeping trigger emission consistent.
pub fn queue_combat_damage_triggers(
    game: &mut GameState,
    events: &[CombatDamageEvent],
    trigger_queue: &mut TriggerQueue,
) {
    generate_damage_triggers(game, events, trigger_queue);
}

/// Preserve typed failures from grouped counter receipts in combat's damage
/// consequences and lifelink replacements before publishing the queue.
pub fn try_queue_combat_damage_triggers(
    game: &mut GameState,
    events: &[CombatDamageEvent],
    trigger_queue: &mut TriggerQueue,
) -> Result<(), crate::effects::ExecutionError> {
    let (root, meter) = game.begin_token_resource_scope();
    let checkpoint = game.clone();
    let queue_checkpoint = trigger_queue.clone();
    generate_damage_triggers(game, events, trigger_queue);
    let result = game.token_resource_failure().map_or(Ok(()), Err);
    if result.is_err() {
        game.restore_execution_checkpoint(checkpoint, false);
        *trigger_queue = queue_checkpoint;
    }
    game.end_token_resource_scope(root, &meter);
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ability::Ability;
    use crate::card::{CardBuilder, PowerToughness};
    use crate::effect::{EventValueSpec, Value};
    use crate::ids::CardId;
    use crate::target::PlayerFilter;
    use crate::triggers::Trigger;

    fn create_zombie(game: &mut GameState, name: &str, controller: PlayerId) -> ObjectId {
        let card = CardBuilder::new(CardId::from_raw(game.new_object_id().0 as u32), name)
            .card_types(vec![CardType::Creature])
            .subtypes(vec![Subtype::Zombie])
            .power_toughness(PowerToughness::fixed(2, 2))
            .build();
        game.create_object_from_card(&card, controller, Zone::Battlefield)
    }

    #[test]
    fn subscriber_free_combat_damage_batch_reuses_one_trigger_view() {
        let mut game = crate::tests::test_helpers::setup_two_player_game();
        let bob = PlayerId::from_index(1);
        let mut trigger_queue = TriggerQueue::new();
        game.refresh_continuous_state().expect("test continuous state refresh succeeds");
        assert!(can_batch_combat_damage_trigger_events(&game));
        let events = vec![
            CombatDamageEvent {
                defending_player_reference: None,
                damage_receipt: None,
                source_snapshot: None,
                target_snapshot: None,
                source: ObjectId::from_raw(101),
                target: DamageEventTarget::Player(bob),
                amount: 3,
                life_lost: 3,
                consequence_outcome: Some(
                    crate::effect::EffectOutcome::count(3).with_event(
                        crate::triggers::TriggerEvent::new_with_provenance(
                            crate::events::LifeLossEvent::new(bob, 3, true),
                            game.provenance_graph_mut()
                                .alloc_root_event(crate::events::EventKind::LifeLoss),
                        ),
                    ),
                ),
                result: DamageResult::default(),
                lifelink_outcome: None,
            },
            CombatDamageEvent {
                defending_player_reference: None,
                damage_receipt: None,
                source_snapshot: None,
                target_snapshot: None,
                source: ObjectId::from_raw(102),
                target: DamageEventTarget::Player(bob),
                amount: 4,
                life_lost: 4,
                consequence_outcome: Some(
                    crate::effect::EffectOutcome::count(4).with_event(
                        crate::triggers::TriggerEvent::new_with_provenance(
                            crate::events::LifeLossEvent::new(bob, 4, true),
                            game.provenance_graph_mut()
                                .alloc_root_event(crate::events::EventKind::LifeLoss),
                        ),
                    ),
                ),
                result: DamageResult::default(),
                lifelink_outcome: None,
            },
        ];
        let before = game.work_counters();

        generate_damage_triggers(&mut game, &events, &mut trigger_queue);

        let after = game.work_counters();
        assert_eq!(
            after.derived_view_rebuilds - before.derived_view_rebuilds,
            1
        );
        assert_eq!(
            game.trigger_event_kind_count_this_turn(crate::events::EventKind::Damage),
            2
        );
        assert_eq!(
            game.trigger_event_kind_count_this_turn(crate::events::EventKind::LifeLoss),
            2
        );
        assert_eq!(game.turn_store.turn_history.total_damage_to_player(bob), 7);
        assert!(trigger_queue.entries.is_empty());
    }

    #[test]
    fn initiative_keeps_incremental_combat_damage_trigger_path() {
        let mut game = crate::tests::test_helpers::setup_two_player_game();
        game.set_initiative(Some(PlayerId::from_index(1)));

        assert!(!can_batch_combat_damage_trigger_events(&game));
    }

    #[test]
    fn incremental_combat_coalesces_damage_batch_and_keeps_ordinary_triggers() {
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
        let trigger_source = create_zombie(&mut game, "Hordewing", alice);
        let attacker_one = create_zombie(&mut game, "Attacker One", alice);
        let attacker_two = create_zombie(&mut game, "Attacker Two", alice);
        let zombie_you_control = ObjectFilter::creature()
            .with_subtype(Subtype::Zombie)
            .controlled_by(PlayerFilter::You);

        let source = game
            .object_mut(trigger_source)
            .expect("trigger source should exist");
        source.abilities_mut().push(Ability::triggered(
            Trigger::deals_combat_damage_to_player_one_or_more(
                zombie_you_control.clone(),
                PlayerFilter::Opponent,
            ),
            vec![Effect::draw(Value::EventValue(EventValueSpec::Amount))],
        ));
        source.abilities_mut().push(Ability::triggered(
            Trigger::deals_combat_damage_to_player(zombie_you_control, PlayerFilter::Opponent),
            vec![Effect::draw(1)],
        ));
        game.refresh_continuous_state().expect("test continuous state refresh succeeds");

        let events = vec![
            CombatDamageEvent {
                defending_player_reference: None,
                damage_receipt: None,
                source_snapshot: None,
                target_snapshot: None,
                source: attacker_one,
                target: DamageEventTarget::Player(bob),
                amount: 2,
                life_lost: 2,
                consequence_outcome: Some(
                    crate::effect::EffectOutcome::count(2).with_event(
                        crate::triggers::TriggerEvent::new_with_provenance(
                            crate::events::LifeLossEvent::new(bob, 2, true),
                            game.provenance_graph_mut()
                                .alloc_root_event(crate::events::EventKind::LifeLoss),
                        ),
                    ),
                ),
                result: DamageResult::default(),
                lifelink_outcome: None,
            },
            CombatDamageEvent {
                defending_player_reference: None,
                damage_receipt: None,
                source_snapshot: None,
                target_snapshot: None,
                source: attacker_two,
                target: DamageEventTarget::Player(charlie),
                amount: 2,
                life_lost: 2,
                consequence_outcome: Some(
                    crate::effect::EffectOutcome::count(2).with_event(
                        crate::triggers::TriggerEvent::new_with_provenance(
                            crate::events::LifeLossEvent::new(charlie, 2, true),
                            game.provenance_graph_mut()
                                .alloc_root_event(crate::events::EventKind::LifeLoss),
                        ),
                    ),
                ),
                result: DamageResult::default(),
                lifelink_outcome: None,
            },
        ];
        let mut trigger_queue = TriggerQueue::new();

        generate_damage_triggers(&mut game, &events, &mut trigger_queue);

        let grouped = trigger_queue
            .entries
            .iter()
            .filter(|entry| {
                entry
                    .ability
                    .trigger
                    .simultaneous_trigger_key(&entry.triggering_event)
                    == Some(crate::triggers::matcher_trait::SimultaneousTriggerKey::DamageBatch)
            })
            .collect::<Vec<_>>();
        assert_eq!(grouped.len(), 1);
        assert_eq!(grouped[0].event_value_amount, Some(2));
        assert_eq!(
            trigger_queue.entries.len() - grouped.len(),
            2,
            "ordinary per-event combat-damage triggers should not be coalesced"
        );
    }
}
