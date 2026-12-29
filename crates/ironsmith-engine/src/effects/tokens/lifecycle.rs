//! Shared token lifecycle helpers.

use crate::ability::Ability;
use crate::effect::{Effect, EffectOutcome};
use crate::effects::{
    EffectExecutor, EnterAttackingEffect, ScheduleDelayedTriggerEffect,
};
use crate::effects::{ExecutionContext, ExecutionError, ResolvedTarget};
#[cfg(test)]
use crate::events::EnterBattlefieldEvent;
use crate::game_state::GameState;
use crate::ids::{ObjectId, PlayerId};
use crate::static_abilities::StaticAbility;
use crate::target::{ChooseSpec, PlayerFilter};
use crate::triggers::{Trigger, TriggerEvent};
use crate::zone::Zone;

/// Token creation, entry choices and replacement payloads are one instruction.
/// Keep prompt/answer state but restore game and resolution memory on suspension.
pub(crate) fn execute_token_instruction_atomically<'a>(
    game: &mut GameState,
    ctx: &mut ExecutionContext<'a>,
    execute: impl FnOnce(
        &mut GameState,
        &mut ExecutionContext<'a>,
    ) -> Result<crate::effect::EffectOutcome, ExecutionError>,
) -> Result<crate::effect::EffectOutcome, ExecutionError> {
    execute_token_instruction_with_pending_value(
        game,
        ctx,
        || crate::effect::EffectOutcome::with_objects(Vec::new()),
        execute,
    )
}

/// One resource transaction and instruction permit serve either receipt shape.
pub(crate) fn execute_token_instruction_with_pending_value<'a, T>(
    game: &mut GameState,
    ctx: &mut ExecutionContext<'a>,
    pending_value: impl FnOnce() -> T,
    execute: impl FnOnce(&mut GameState, &mut ExecutionContext<'a>) -> Result<T, ExecutionError>,
) -> Result<T, ExecutionError> {
    execute_resource_transaction_with_pending_value(game, ctx, pending_value, |game, ctx| {
        let (_, meter) = game.begin_token_resource_scope();
        let _guard = super::resources::TokenInstructionGuard::enter(meter)?;
        execute(game, ctx)
    })
}

pub(crate) fn execute_resource_transaction_atomically<'a>(
    game: &mut GameState,
    ctx: &mut ExecutionContext<'a>,
    execute: impl FnOnce(
        &mut GameState,
        &mut ExecutionContext<'a>,
    ) -> Result<crate::effect::EffectOutcome, ExecutionError>,
) -> Result<crate::effect::EffectOutcome, ExecutionError> {
    execute_resource_transaction_with_pending_value(
        game,
        ctx,
        || crate::effect::EffectOutcome::with_objects(Vec::new()),
        execute,
    )
}

/// The resource rollback owner is independent of the completed receipt shape.
/// Callers supply their existing neutral result for a suspended operation.
pub(crate) fn execute_resource_transaction_with_pending_value<'a, T>(
    game: &mut GameState,
    ctx: &mut ExecutionContext<'a>,
    pending_value: impl FnOnce() -> T,
    execute: impl FnOnce(&mut GameState, &mut ExecutionContext<'a>) -> Result<T, ExecutionError>,
) -> Result<T, ExecutionError> {
    if ctx.decision_maker.awaiting_choice() {
        return Ok(pending_value());
    }
    game.clear_pending_decision_controllers();
    let (root, meter) = game.begin_token_resource_scope();
    let result =
        crate::effects::composition::execute_transaction(game, ctx, pending_value, |game, ctx| {
            let mut result = match game.token_resource_failure() {
                Some(error) => Err(error),
                None => execute(game, ctx),
            };
            if let Err(error) = &result {
                game.record_token_resource_failure(error);
            }
            if let Some(error) = game.token_resource_failure() {
                result = Err(error);
            }
            result
        });
    game.end_token_resource_scope(root, &meter);
    result
}

/// Retain a child receipt at its execution position relative to authored
/// entry/group events. Neither its observations nor its event identity are
/// flattened away by the token adapter.
pub(crate) fn retain_token_child(
    events: &mut Vec<TriggerEvent>,
    children: &mut Vec<crate::effects::CompletedEffectOutputs>,
    child: crate::effects::CompletedEffectOutputs,
) {
    if !events.is_empty() {
        children.push(crate::effects::CompletedEffectOutputs::aggregate_only(
            EffectOutcome::resolved().with_events(std::mem::take(events)),
        ));
    }
    children.push(child);
}

pub(crate) fn compose_token_original(
    original: EffectOutcome,
    children: Vec<crate::effects::CompletedEffectOutputs>,
) -> crate::effects::CompletedEffectOutputs {
    let primary = original.summary_projection();
    crate::effects::CompletedEffectOutputs::from_children(
        children
            .into_iter()
            .chain([crate::effects::CompletedEffectOutputs::aggregate_only(
                original,
            )]),
        |children| EffectOutcome::aggregate_with_primary_result(primary, children),
    )
}

/// Entry-processing options for newly created tokens.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct TokenEntryOptions {
    pub enters_attacking: bool,
}

impl TokenEntryOptions {
    pub fn new(enters_attacking: bool) -> Self {
        Self { enters_attacking }
    }
}

/// Actual provisional identities and fully prepared entries owned by one
/// creation proposal. No original battlefield entry has occurred yet.
#[derive(Debug, Clone)]
pub(crate) struct PreparedTokenEntry {
    pub id: ObjectId,
    pub is_creature: bool,
    prepared: Option<crate::game_state::PreparedEtbEntry>,
    entry_effects: Vec<crate::continuous::ContinuousEffectId>,
    choose_aura_attachment: bool,
}
impl PreparedTokenEntry {
    pub(crate) fn commit(self, game: &mut GameState, ctx: &mut ExecutionContext)
        -> Result<crate::game_state::EntryCommitResult, ExecutionError>
    {
        let Some(prepared) = self.prepared else {
            for id in self.entry_effects { game.effect_store.continuous_effects.remove_effect(id); }
            return Ok(crate::game_state::EntryCommitResult {
                original: crate::events::processing::EventOutcome::NotApplicable,
                programs: Vec::new(), pending: false, published_outputs: Vec::new(),
            });
        };
        let committed=game.commit_prepared_etb_with_cause_and_options_and_dm(
            self.id, prepared, None, ctx.cause.clone(), self.choose_aura_attachment, &mut ctx.decision_maker,
        )?;
        let entered=matches!(&committed.original, crate::events::processing::EventOutcome::Proceed(result)
            if game.object(result.new_id).is_some_and(|object|object.zone==Zone::Battlefield));
        if !entered {for id in self.entry_effects {game.effect_store.continuous_effects.remove_effect(id);}}
        Ok(committed)
    }
}

#[derive(Debug, Clone, Default)]
pub(crate) struct TokenEntryAttachmentPlan {
    groups: Vec<(crate::events::tokens::TokenGroupKey, Vec<Option<PreparedTokenEntry>>)>,
}
impl TokenEntryAttachmentPlan {
    pub(crate) fn take(&mut self, group: crate::events::tokens::TokenGroupKey, index: usize)
        -> Result<PreparedTokenEntry, ExecutionError>
    {
        self.groups.iter_mut().find(|(key, _)| *key == group)
            .and_then(|(_, entries)| entries.get_mut(index)).and_then(Option::take)
            .ok_or_else(|| ExecutionError::IncompleteEvidence("token original lost its exact prepared entry".into()))
    }
}

pub(super) fn includes_aura(creation: &crate::events::CreateTokensEvent) -> bool {
    use crate::types::Subtype::Aura;
    creation.token.as_ref().is_some_and(|token| token.subtypes.contains(&Aura))
        || creation.additional_copies.iter().any(|group| group.token.subtypes.contains(&Aura))
        || creation.additional_templates.iter().any(|group| group.definition.card.subtypes.contains(&Aura))
        || creation.additional_tokens.iter().any(|(kind, _)| {
            crate::events::tokens::additional_token_definition(*kind).card.subtypes.contains(&Aura)
        })
}

/// Prepare every actual original/replacement-added token before any entry.
/// This belongs to proposal preparation, including all host menus, so another
/// participant's original cannot change a pending token's offered hosts.
pub(crate) fn prepare_token_entry_attachments(
    game: &mut GameState, ctx: &mut ExecutionContext,
    creation: &crate::events::CreateTokensEvent,
    initial_counters: &[(crate::object::CounterType, u32)], enters_tapped: bool,
    operation_grants: &[super::NamedActionTokenGrant],
    entry_modifications: &[(crate::continuous::Modification, crate::effect::Until)],
    choose_aura_attachment: bool,
) -> Result<Option<TokenEntryAttachmentPlan>, ExecutionError> {
    use crate::events::tokens::TokenGroupKey;
    let spec=ctx.pending_entry_attachment.clone();

    // An illegal authored host leaves no destination (CR 608.2b): the token
    // is still created; an Equipment enters unattached and an Aura with no
    // legal object can't enter (CR 303.4i, 301.5c).
    let destinations=match &spec {
        Some(spec)=>match crate::effects::permanents::attachment_destinations(game,spec,ctx) {
            Ok(destinations)=>destinations,
            Err(ExecutionError::InvalidTarget)=>Vec::new(),
            Err(error)=>return Err(error),
        },
        None=>Vec::new(),
    };
    let mut plan = TokenEntryAttachmentPlan::default();
    // Reserve exact identities first. Provisional tokens remain outside the
    // battlefield until all replacement/as-enters proposals and menus finish.
    for key in creation.group_keys() {
        if creation.group_count(key) == 0 { plan.groups.push((key, Vec::new())); continue; }
        let preview = creation.group_object(key).ok_or_else(||
            ExecutionError::IncompleteEvidence("token creation lost a proposed group".into()))?;
        let mut entries = super::resources::buffer(creation.group_count(key) as usize)?;
        for _ in 0..creation.group_count(key) {
            let id = game.new_object_id();
            match key {
                TokenGroupKey::Named(index) => { let _ = game.object_from_token_definition(id,
                    &crate::events::tokens::additional_token_definition(creation.additional_tokens[index].0), creation.controller); }
                TokenGroupKey::Template(index) => { let _ = game.object_from_token_definition(id,
                    &creation.additional_templates[index].definition, creation.controller); }
                _ => {}
            }
            let mut token = crate::object::Object::token_copy_of(&preview, id, creation.controller);
            token.token_creation_method = preview.token_creation_method;
            token.cast_tagged_objects = preview.cast_tagged_objects.clone();
            // The original preview already owns this creation's captured
            // grants. Replacement-added groups acquire those same frozen
            // grants before as-enters/attachment previews, exactly once.
            if key != TokenGroupKey::Original {
                super::apply_named_action_grants_to_object(&mut token, operation_grants);
            }
            token.zone = Zone::Command;
            let is_creature = token.is_creature();
            game.commit_token_resource_slot()?;
            game.add_object(token);
            let entry_effects=entry_modifications.iter().map(|(modification,duration)| {
                game.effect_store.continuous_effects.add_effect(crate::continuous::ContinuousEffect::from_resolution(
                    ctx.source,ctx.controller,vec![id],modification.clone()).until(duration.clone()))
            }).collect();
            entries.push(Some(PreparedTokenEntry { id, is_creature, prepared: None, entry_effects,
                choose_aura_attachment: choose_aura_attachment && spec.is_none() }));
        }
        plan.groups.push((key, entries));
    }
    game.refresh_continuous_state().map_err(ExecutionError::ContinuousDiscovery)?;
    // Replacements and as-enters programs see no earlier original entrant.
    for (key, entries) in &mut plan.groups {
        for entry in entries.iter_mut().flatten() {
            if game.card_cannot_enter_battlefield(entry.id) { continue; }
            let counters = match key {
                TokenGroupKey::Copy(index) => creation.additional_copies[*index].initial_counters.clone(),
                _ => initial_counters.to_vec(),
            };
            let result = crate::events::processing::process_etb_with_event_and_dm_with_initial_counters_and_controller(
                game, entry.id, Zone::Command, &mut ctx.decision_maker, counters,
                None, enters_tapped, ctx.cause.clone(),
            )?;
            if ctx.decision_maker.awaiting_choice() { return Ok(None); }
            entry.prepared = game.prepare_etb_entry_with_controller_and_dm(
                entry.id, result, None, &mut ctx.decision_maker,
            )?;
            if ctx.decision_maker.awaiting_choice() { return Ok(None); }
            if let Some(prepared)=&mut entry.prepared {
                prepared.choices.as_enters_continuous_effects.extend(entry.entry_effects.iter().copied());
            }
            if entry.prepared.is_none() {
                return Err(ExecutionError::IncompleteEvidence("token entry preparation produced no verdict".into()));
            }
        }
    }
    // Use the native final prospective entrant, including copied enchant
    // restrictions and all type/ability changes. No template approximation.
    for (_, entries) in &mut plan.groups {
        for entry in entries.iter_mut().flatten() {
            let Some(prepared) = &mut entry.prepared else { continue; };
            if spec.is_none() {
                // CR 303.4f–g. Even an Aura with no authored attachment needs
                // its host chosen before any co-entering static ability applies.
                if entry.choose_aura_attachment && !prepared.result.prevented
                    && let Some(prospective) = game.prepared_entry_attachment_game_state(entry.id, prepared, None)?
                    && prospective.calculated_subtypes(entry.id).contains(&crate::types::Subtype::Aura)
                    && let Some(filter) = prospective.object(entry.id).and_then(|card| card.aura_attach_filter_owned())
                {
                    prepared.choices.prepared_attachment = Some(prospective.choose_entering_aura_host(
                        entry.id, filter, None, ctx.decision_maker,
                    ));
                    if ctx.decision_maker.awaiting_choice() { return Ok(None); }
                }
                continue;
            }
            prepared.entry_attachment_specified = true;
            prepared.entry_attachment_requires_aura = true;
            if prepared.result.prevented { continue; }
            let prospective = game.prepared_entry_attachment_game_state(entry.id, prepared, None)?
                .ok_or_else(|| ExecutionError::IncompleteEvidence("token entry lost its prospective attachment world".into()))?;
            // "Create an Equipment token ... attached to this creature": an
            // Equipment (or Fortification) token may also enter attached
            // (CR 301.5c / 301.6); its host legality is the attach owner's.
            let prospective_subtypes = prospective.calculated_subtypes(entry.id);
            let equipment_like = prospective_subtypes.contains(&crate::types::Subtype::Equipment)
                || prospective_subtypes.contains(&crate::types::Subtype::Fortification);
            if equipment_like {
                prepared.entry_attachment_requires_aura = false;
            }
            if prepared.entry_attachment_requires_aura
                && !prospective.calculated_subtypes(entry.id).contains(&crate::types::Subtype::Aura)
            { prepared.entry_attachment = None; continue; }
            prepared.entry_attachment = crate::effects::permanents::choose_attachment_destination(
                &prospective, ctx, entry.id, &destinations,
            )?;
            if ctx.decision_maker.awaiting_choice() { return Ok(None); }
            // CR 301.5c: an Equipment with no legal host still enters, just
            // unattached; only an Aura's entry depends on its object.
            if equipment_like && prepared.entry_attachment.is_none() {
                prepared.entry_attachment_specified = false;
            }
        }
    }
    Ok(Some(plan))
}

/// Keep the complete entry receipt while exposing only its original arrival
/// for the owner's authored token links, combat setup and cleanup registration.
/// The owner must finish these receipts after every original token is complete.
pub(crate) fn retain_token_entry_receipt(
    game: &mut GameState,
    provisional: ObjectId,
    provenance: crate::provenance::ProvNodeId,
    attachment_receipts: &mut Vec<crate::effect::EntryAttachmentReceipt>,
    entry: crate::game_state::EntryCommitResult,
    published: &mut Vec<crate::effects::PublishedEffectOutputs>,
    receipts: &mut Vec<(
        ObjectId,
        crate::events::processing::PreparedEventOutcome<crate::effects::zones::AppliedZoneChange>,
    )>,
) -> Result<Option<crate::game_state::EntersResult>, ExecutionError> {
    use crate::events::processing::{EventOutcome, PreparedEventOutcome};
    if entry.pending {
        return Err(ExecutionError::InternalError(
            "pending token entry reached original commit owner".into(),
        ));
    }
    crate::effects::PublishedEffectOutputs::append_distinct(published, entry.published_outputs);
    let (original, arrival) = match entry.original {
        EventOutcome::Proceed(result) => {
            if let Some(choice) = result.entry_attachment {
                attachment_receipts.push(crate::effect::EntryAttachmentReceipt {
                    original_object: provisional, entered_object: result.new_id, choice, provenance,
                });
            }
            let final_zone = game
                .object(result.new_id)
                .map(|object| object.zone)
                .ok_or_else(|| {
                    ExecutionError::InternalError(
                        "token entry arrival missing before authored work".into(),
                    )
                })?;
            let mut ids = game.take_zone_change_results(provisional);
            if ids.is_empty() {
                ids.push(result.new_id);
            }
            game.record_zone_change_results(provisional, ids.clone());
            (
                EventOutcome::Proceed(crate::effects::zones::AppliedZoneChange {
                    final_zone,
                    new_object_id: Some(result.new_id),
                    new_object_ids: ids,
                }),
                Some(result),
            )
        }
        EventOutcome::Prevented => (EventOutcome::Prevented, None),
        EventOutcome::Replaced => (EventOutcome::Replaced, None),
        EventOutcome::NotApplicable => (EventOutcome::NotApplicable, None),
    };
    receipts.push((
        provisional,
        PreparedEventOutcome {
            original,
            programs: entry.programs,
        },
    ));
    Ok(arrival)
}

#[derive(Debug, Clone, Default)]
pub(crate) struct AdditionalTokenInstructions {
    pub enters_tapped: bool,
    pub entry_attachment_plan: Option<TokenEntryAttachmentPlan>,
    pub suppress_aura_attachment_choice: bool,
    pub entry: TokenEntryOptions,
    pub attack_player: Option<PlayerId>,
    pub attack_player_only: bool,
    /// One preselected destination per attempted added token, in group order.
    /// `Some` disables all destination prompts during original commitment.
    pub prepared_attack_targets: Option<Vec<Option<crate::combat_state::AttackTarget>>>,
    pub blocking_attacker: Option<ObjectId>,
    pub initial_counters: Vec<(crate::object::CounterType, u32)>,
    pub cleanup: Option<TokenCleanupOptions>,
    pub linked_exiles: Vec<ObjectId>,
    pub operation_grants: Vec<super::NamedActionTokenGrant>,
}

/// Commit every added/substituted group as part of its original creation.
/// Update the same event with actual counts; the owner publishes it once.
pub(crate) fn create_replacement_additional_tokens(
    game: &mut GameState,
    ctx: &mut ExecutionContext,
    controller_id: PlayerId,
    creation: &mut crate::events::CreateTokensEvent,
    instructions: &AdditionalTokenInstructions,
    events: &mut Vec<TriggerEvent>,
    receipts: &mut Vec<(
        ObjectId,
        crate::events::processing::PreparedEventOutcome<crate::effects::zones::AppliedZoneChange>,
    )>,
    attachment_receipts: &mut Vec<crate::effect::EntryAttachmentReceipt>,
    children: &mut Vec<crate::effects::CompletedEffectOutputs>,
    published: &mut Vec<crate::effects::PublishedEffectOutputs>,
) -> Result<Vec<ObjectId>, ExecutionError> {
    use super::create_token_copy::{attack_targets_for_player, choose_attack_target};
    use crate::events::tokens::TokenGroupKey;
    let mut created_ids = Vec::new();
    let mut attack_index = 0usize;
    let mut entry_plan = instructions.entry_attachment_plan.clone();
    for key in creation.group_keys() {
        let definition = match key {
            TokenGroupKey::Original => continue,
            TokenGroupKey::Copy(_) => None,
            TokenGroupKey::Named(index) => Some(crate::events::tokens::additional_token_definition(
                creation.additional_tokens[index].0,
            )),
            TokenGroupKey::Template(index) => {
                Some(creation.additional_templates[index].definition.clone())
            }
        };
        let count = creation.group_count(key) as usize;
        let mut actual = 0u32;
        for group_index in 0..count {
            let prepared_attack = instructions
                .prepared_attack_targets
                .as_ref()
                .map(|targets| {
                    targets.get(attack_index).cloned().ok_or_else(|| {
                        ExecutionError::InternalError(
                            "added token lost its prepared attack destination".into(),
                        )
                    })
                })
                .transpose()?;
            attack_index += 1;
            let (id, is_creature, entry) = if let Some(plan) = &mut entry_plan {
                let prepared = plan.take(key, group_index)?;
                let id = prepared.id; let is_creature = prepared.is_creature;
                let entry = prepared.commit(game, ctx)?;
                (id, is_creature, entry)
            } else {
                let id = game.new_object_id();
                let mut token = if let TokenGroupKey::Copy(index) = key {
                    let source = &creation.additional_copies[index].token;
                    let mut token = crate::object::Object::token_copy_of(source, id, controller_id);
                    token.token_creation_method = source.token_creation_method;
                    token
                } else {
                    game.object_from_token_definition(id, definition.as_ref().expect("defined token group"), controller_id)
                };
                super::apply_named_action_grants_to_object(&mut token, &instructions.operation_grants);
                token.zone = Zone::Command;
                let is_creature = token.is_creature();
                // Other allocations used the live-object budget: stop here.
                game.commit_token_resource_slot()?;
                game.add_object(token);
                let attachment = None;
                let entry = game.move_created_token_with_entry_instructions(
                    id,
                    ctx.cause.clone(),
                    &mut ctx.decision_maker,
                    instructions.enters_tapped,
                    !instructions.suppress_aura_attachment_choice,
                    if let TokenGroupKey::Copy(index) = key {
                        creation.additional_copies[index].initial_counters.clone()
                    } else { instructions.initial_counters.clone() },
                    attachment,
                    ctx.pending_entry_attachment.is_some(),
                )?;
                (id, is_creature, entry)
            };
            if ctx.decision_maker.awaiting_choice() {
                return Ok(Vec::new());
            }
            let Some(entry) = retain_token_entry_receipt(game, id, ctx.provenance, attachment_receipts, entry, published, receipts)?
            else {
                game.remove_object(id);
                continue;
            };
            let entered = entry.new_id;
            actual += 1;
            created_ids.push(entered);
            for &exiled in &instructions.linked_exiles {
                game.add_created_token_exile_link(entered, exiled);
            }
            if game
                .object(entered)
                .is_some_and(|object| object.zone == Zone::Battlefield)
            {
                let entry_observation = apply_token_battlefield_entry_with_outputs(
                    game,
                    ctx,
                    entered,
                    controller_id,
                    is_creature,
                    if instructions.prepared_attack_targets.is_some() {
                        TokenEntryOptions::default()
                    } else {
                        instructions.entry
                    },
                    Zone::Command,
                    entry.enters_tapped,
                    events,
                )?;
                retain_token_child(events, children, entry_observation);
                if ctx.decision_maker.awaiting_choice() {
                    return Ok(Vec::new());
                }
                if let Some(target) = prepared_attack {
                    if let Some(target) = target
                        && crate::effects::combat::can_enter_attacking(game, entered)
                    {
                        game.add_entering_attacker(entered, target);
                    }
                } else if let Some(player) = instructions.attack_player
                    && crate::effects::combat::can_enter_attacking(game, entered)
                {
                    let target = if instructions.attack_player_only {
                        game.player(player)
                            .is_some_and(|player| player.is_in_game())
                            .then_some(crate::combat_state::AttackTarget::Player(player))
                    } else {
                        let targets = attack_targets_for_player(game, player);
                        (!targets.is_empty())
                            .then(|| choose_attack_target(game, ctx, player, &targets))
                            .flatten()
                    };
                    if ctx.decision_maker.awaiting_choice() {
                        return Ok(Vec::new());
                    }
                    if let Some(target) = target {
                        game.add_entering_attacker(entered, target);
                    }
                }
                if let Some(attacker) = instructions.blocking_attacker {
                    crate::effects::combat::add_blocker_after_declaration(game, entered, attacker, true);
                }
                if let Some(cleanup) = &instructions.cleanup {
                    let cleanup = schedule_token_cleanup_with_outputs(
                        game,
                        ctx,
                        entered,
                        controller_id,
                        cleanup.clone(),
                    )?;
                    retain_token_child(events, children, cleanup);
                }
                if ctx.decision_maker.awaiting_choice() {
                    return Ok(Vec::new());
                }
            }
        }
        *creation.group_count_mut(key) = actual;
    }
    Ok(created_ids)
}

pub(crate) fn publish_created_token_groups(
    game: &mut GameState,
    ctx: &ExecutionContext,
    creation: crate::events::CreateTokensEvent,
    reported: &mut Vec<TriggerEvent>,
    pending_start: usize,
    created_ids: &[ObjectId],
) {
    if creation.total_count() > 0 {
        let event = TriggerEvent::new_with_provenance(creation, ctx.provenance);
        reported.push(event);
    }

    // Both ordinary tokens and token copies from one creation instruction
    // enter simultaneously. Only combine the actual battlefield entries,
    // leaving redirected moves and unrelated events alone.
    if created_ids.len() < 2 {
        return;
    }
    use crate::events::zones::ZoneChangeEvent;
    let batch: std::collections::HashSet<_> = created_ids.iter().copied().collect();
    let removed = game.remove_pending_trigger_events_matching_from(pending_start, |event| {
        event.downcast::<ZoneChangeEvent>().is_some_and(|change| {
            change.from == Zone::Command
                && change.to == Zone::Battlefield
                && change.objects.iter().all(|id| batch.contains(id))
        })
    });
    let mut entries = removed.iter().filter_map(|event| event.downcast::<ZoneChangeEvent>());
    let Some(first) = entries.next() else {
        return;
    };
    // Retain destination identities separately from origin snapshots so
    // per-object triggers can still identify copies after they leave.
    let mut event = first.clone();
    event.snapshots = first.snapshots().to_vec();
    for entry in entries {
        event.objects.extend_from_slice(&entry.objects);
        event.result_objects.extend_from_slice(&entry.result_objects);
        event.snapshots.extend_from_slice(entry.snapshots());
        event.destination_snapshots.extend_from_slice(&entry.destination_snapshots);
        for (tag, objects) in &entry.object_tags {
            event.object_tags.entry(tag.clone()).or_default().extend_from_slice(objects);
        }
        event.destination_emerge_sacrifices.extend(entry.destination_emerge_sacrifices.clone());
    }
    game.queue_trigger_event(
        ctx.provenance,
        TriggerEvent::new_with_provenance(event, ctx.provenance),
    );
}

/// Apply common post-create entry processing for a token that entered the battlefield.
pub(crate) fn apply_token_battlefield_entry(
    game: &mut GameState,
    ctx: &mut ExecutionContext,
    token_id: ObjectId,
    _controller_id: PlayerId,
    _token_is_creature: bool,
    options: TokenEntryOptions,
    from_zone: Zone,
    enters_tapped: bool,
    events: &mut Vec<TriggerEvent>,
) -> Result<EffectOutcome, ExecutionError> {
    apply_token_battlefield_entry_with_outputs(
        game,
        ctx,
        token_id,
        _controller_id,
        _token_is_creature,
        options,
        from_zone,
        enters_tapped,
        events,
    )
    .map(crate::effects::CompletedEffectOutputs::into_outcome)
}

pub(crate) fn apply_token_battlefield_entry_with_outputs(
    game: &mut GameState,
    ctx: &mut ExecutionContext,
    token_id: ObjectId,
    _controller_id: PlayerId,
    _token_is_creature: bool,
    options: TokenEntryOptions,
    from_zone: Zone,
    enters_tapped: bool,
    events: &mut Vec<TriggerEvent>,
) -> Result<crate::effects::CompletedEffectOutputs, ExecutionError> {
    let source_stable_id = game
        .object(ctx.source)
        .map(|source| source.stable_id)
        .or_else(|| ctx.source_snapshot.as_ref().map(|source| source.stable_id))
        .or_else(|| game.source_last_known_snapshot(ctx.source).map(|source| source.stable_id));
    let token_stable_id = game.object(token_id).map(|token| token.stable_id);
    if let (Some(source_stable_id), Some(token_stable_id)) = (source_stable_id, token_stable_id) {
        game.add_token_created_with_source_link(source_stable_id, token_stable_id);
        game.add_token_created_with_source_incarnation(ctx.source, token_stable_id);
    }

    // Tapped state was committed from the resolved entry event.
    // Tokens always have summoning sickness.
    game.set_summoning_sick(token_id);

    // Zone-change events are queued by `move_object_with_etb_processing_with_dm`.
    // Emit the explicit ETB event here so enters-tapped/untapped triggers can match.
    events.push(crate::effects::zones::battlefield_entry_observation(
        game,
        token_id,
        from_zone,
        enters_tapped,
        ctx.provenance,
        Vec::new(),
    )?);

    if options.enters_attacking {
        return ctx.with_temp_targets(vec![ResolvedTarget::Object(token_id)], |ctx| {
            let enter_attacking = EnterAttackingEffect::new(ChooseSpec::AnyTarget);
            enter_attacking.execute_child_with_outputs(game, ctx)
        });
    }

    Ok(crate::effects::CompletedEffectOutputs::aggregate_only(
        EffectOutcome::resolved(),
    ))
}

/// Grant a sequence of static abilities to a created token.
pub(crate) fn grant_token_static_abilities(
    game: &mut GameState,
    ctx: &mut ExecutionContext,
    token_id: ObjectId,
    static_abilities: &[StaticAbility],
) -> Result<EffectOutcome, ExecutionError> {
    grant_token_static_abilities_with_outputs(game, ctx, token_id, static_abilities)
        .map(crate::effects::CompletedEffectOutputs::into_outcome)
}

pub(crate) fn grant_token_static_abilities_with_outputs(
    game: &mut GameState,
    ctx: &mut ExecutionContext,
    token_id: ObjectId,
    static_abilities: &[StaticAbility],
) -> Result<crate::effects::CompletedEffectOutputs, ExecutionError> {
    let mut children = Vec::new();
    for static_ability in static_abilities {
        let outcome = ctx.with_temp_targets(vec![ResolvedTarget::Object(token_id)], |ctx| {
            let grant_effect = crate::effects::GrantObjectAbilityEffect::new(
                Ability::static_ability(static_ability.clone()),
                ChooseSpec::AnyTarget,
            );
            grant_effect.execute_child_with_outputs(game, ctx)
        })?;
        children.push(outcome);
        if ctx.decision_maker.awaiting_choice() {
            return Ok(crate::effects::CompletedEffectOutputs::aggregate_only(
                EffectOutcome::count(0),
            ));
        }
    }

    Ok(crate::effects::CompletedEffectOutputs::from_children(
        children,
        |children| {
            EffectOutcome::aggregate_with_primary_result(EffectOutcome::resolved(), children)
        },
    ))
}

/// Delayed-cleanup scheduling options for newly created tokens.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct TokenCleanupOptions {
    pub exile_at_end_of_combat: bool,
    pub sacrifice_at_end_of_combat: bool,
    pub sacrifice_at_next_end_step: bool,
    pub exile_at_next_end_step: bool,
    pub next_end_step_player: PlayerFilter,
}

impl TokenCleanupOptions {
    pub fn new(
        exile_at_end_of_combat: bool,
        sacrifice_at_end_of_combat: bool,
        sacrifice_at_next_end_step: bool,
        exile_at_next_end_step: bool,
        next_end_step_player: PlayerFilter,
    ) -> Self {
        Self {
            exile_at_end_of_combat,
            sacrifice_at_end_of_combat,
            sacrifice_at_next_end_step,
            exile_at_next_end_step,
            next_end_step_player,
        }
    }
}

/// Schedule configured delayed cleanup for a token.
pub(crate) fn schedule_token_cleanup(
    game: &mut GameState,
    ctx: &mut ExecutionContext,
    token_id: ObjectId,
    controller_id: PlayerId,
    options: TokenCleanupOptions,
) -> Result<EffectOutcome, ExecutionError> {
    schedule_token_cleanup_with_outputs(game, ctx, token_id, controller_id, options)
        .map(crate::effects::CompletedEffectOutputs::into_outcome)
}

pub(crate) fn schedule_token_cleanup_with_outputs(
    game: &mut GameState,
    ctx: &mut ExecutionContext,
    token_id: ObjectId,
    controller_id: PlayerId,
    options: TokenCleanupOptions,
) -> Result<crate::effects::CompletedEffectOutputs, ExecutionError> {
    schedule_token_batch_cleanup_with_outputs(game, ctx, &[token_id], controller_id, options)
}

/// One authored cleanup instruction creates one delayed trigger for the whole
/// token batch, including tokens added by replacement effects.
pub(crate) fn schedule_token_batch_cleanup_with_outputs(
    game: &mut GameState,
    ctx: &mut ExecutionContext,
    token_ids: &[ObjectId],
    controller_id: PlayerId,
    options: TokenCleanupOptions,
) -> Result<crate::effects::CompletedEffectOutputs, ExecutionError> {
    if token_ids.is_empty() {
        return Ok(crate::effects::CompletedEffectOutputs::aggregate_only(EffectOutcome::count(0)));
    }
    let filter = crate::target::ObjectFilter::from(ironsmith_core::filter_model::ObjectFilterFields {
        any_of: token_ids.iter().copied().map(crate::target::ObjectFilter::specific).collect(),
        ..Default::default()
    });
    // Engine-made cleanup triggers have no printed line; spell them out.
    let tokens = if token_ids.len() == 1 { "that token" } else { "those tokens" };
    let end_step = match options.next_end_step_player {
        PlayerFilter::You => "your next end step",
        _ => "the next end step",
    };
    let mut children = Vec::new();
    if options.exile_at_end_of_combat {
        children.push(schedule_token_batch_delayed_effect_with_outputs(
            game,
            ctx,
            token_ids,
            controller_id,
            Trigger::end_of_combat(),
            vec![Effect::new(crate::effects::ExileEffect::with_spec(ChooseSpec::All(filter.clone())))],
            format!("At end of combat, exile {tokens}."),
        )?);
        if ctx.decision_maker.awaiting_choice() {
            return Ok(crate::effects::CompletedEffectOutputs::aggregate_only(
                EffectOutcome::count(0),
            ));
        }
    }

    if options.sacrifice_at_end_of_combat {
        children.push(schedule_token_batch_delayed_effect_with_outputs(
            game,
            ctx,
            token_ids,
            controller_id,
            Trigger::end_of_combat(),
            vec![Effect::new(crate::effects::SacrificeEffect::you(
                filter.clone().you_control(),
                crate::effect::Value::Count(filter.clone().you_control()),
            ))],
            format!("At end of combat, sacrifice {tokens}."),
        )?);
        if ctx.decision_maker.awaiting_choice() {
            return Ok(crate::effects::CompletedEffectOutputs::aggregate_only(
                EffectOutcome::count(0),
            ));
        }
    }

    if options.sacrifice_at_next_end_step {
        children.push(schedule_token_batch_delayed_effect_with_outputs(
            game,
            ctx,
            token_ids,
            controller_id,
            Trigger::beginning_of_end_step(options.next_end_step_player.clone()),
            vec![Effect::new(crate::effects::SacrificeEffect::you(
                filter.clone().you_control(),
                crate::effect::Value::Count(filter.clone().you_control()),
            ))],
            format!("At the beginning of {end_step}, sacrifice {tokens}."),
        )?);
        if ctx.decision_maker.awaiting_choice() {
            return Ok(crate::effects::CompletedEffectOutputs::aggregate_only(
                EffectOutcome::count(0),
            ));
        }
    }

    if options.exile_at_next_end_step {
        children.push(schedule_token_batch_delayed_effect_with_outputs(
            game,
            ctx,
            token_ids,
            controller_id,
            Trigger::beginning_of_end_step(options.next_end_step_player.clone()),
            vec![Effect::new(crate::effects::ExileEffect::with_spec(ChooseSpec::All(filter.clone())))],
            format!("At the beginning of {end_step}, exile {tokens}."),
        )?);
        if ctx.decision_maker.awaiting_choice() {
            return Ok(crate::effects::CompletedEffectOutputs::aggregate_only(
                EffectOutcome::count(0),
            ));
        }
    }

    Ok(crate::effects::CompletedEffectOutputs::from_children(
        children,
        |children| {
            EffectOutcome::aggregate_with_primary_result(EffectOutcome::resolved(), children)
        },
    ))
}

fn schedule_token_batch_delayed_effect_with_outputs(
    game: &mut GameState,
    ctx: &mut ExecutionContext,
    token_ids: &[ObjectId],
    controller_id: PlayerId,
    trigger: Trigger,
    effects: Vec<Effect>,
    display_text: String,
) -> Result<crate::effects::CompletedEffectOutputs, ExecutionError> {
    let schedule = ScheduleDelayedTriggerEffect::new(
        trigger,
        effects,
        true,
        token_ids.to_vec(),
        PlayerFilter::Specific(controller_id),
    )
    .with_display_text(display_text);
    schedule.execute_child_with_outputs(game, ctx)
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::ability::AbilityKind;
    use crate::color::ColorSet;
    use crate::combat_state::{AttackTarget, AttackerInfo, CombatState};
    use crate::effects::ExecutionContext;
    use crate::events::EventKind;
    use crate::ids::PlayerId;
    use crate::object::Object;
    use crate::types::CardType;

    fn setup_game() -> GameState {
        crate::tests::test_helpers::setup_two_player_game()
    }

    #[test]
    fn token_batch_cleanup_registers_one_trigger_with_every_token() {
        let mut game = setup_game();
        let alice = PlayerId::from_index(0);
        let source = game.new_object_id();
        let tokens = vec![game.new_object_id(), game.new_object_id()];
        let mut ctx = ExecutionContext::new_default(source, alice);
        schedule_token_batch_cleanup_with_outputs(
            &mut game, &mut ctx, &tokens, alice,
            TokenCleanupOptions::new(false, false, true, false, PlayerFilter::Any),
        ).unwrap();
        assert_eq!(game.effect_store.delayed_triggers.len(), 1);
        assert_eq!(game.effect_store.delayed_triggers[0].target_objects, tokens);
    }

    #[test]
    fn test_schedule_token_cleanup_no_flags_is_noop() {
        let mut game = setup_game();
        let alice = PlayerId::from_index(0);
        let source = game.new_object_id();
        let token_id = game.new_object_id();
        let mut ctx = ExecutionContext::new_default(source, alice);

        schedule_token_cleanup(
            &mut game,
            &mut ctx,
            token_id,
            alice,
            TokenCleanupOptions::default(),
        )
        .unwrap();

        assert_eq!(game.effect_store.delayed_triggers.len(), 0);
    }

    #[test]
    fn test_schedule_token_cleanup_exile_at_end_of_combat() {
        let mut game = setup_game();
        let alice = PlayerId::from_index(0);
        let bob = PlayerId::from_index(1);
        let source = game.new_object_id();
        let token_id = game.new_object_id();
        let mut ctx = ExecutionContext::new_default(source, alice);

        schedule_token_cleanup(
            &mut game,
            &mut ctx,
            token_id,
            bob,
            TokenCleanupOptions::new(true, false, false, false, PlayerFilter::Any),
        )
        .unwrap();

        assert_eq!(game.effect_store.delayed_triggers.len(), 1);
        let delayed = &game.effect_store.delayed_triggers[0];
        assert_eq!(
            delayed.trigger.display(),
            Trigger::end_of_combat().display()
        );
        assert!(delayed.one_shot);
        assert_eq!(delayed.target_objects, vec![token_id]);
        assert_eq!(delayed.controller, bob);
        let exile = delayed.effects.segments[0].default_effects[0]
            .downcast_ref::<crate::effects::ExileEffect>().unwrap();
        assert!(!exile.spec.is_target(), "token cleanup does not target");
    }

    #[test]
    fn test_schedule_token_cleanup_all_flags() {
        let mut game = setup_game();
        let alice = PlayerId::from_index(0);
        let source = game.new_object_id();
        let token_id = game.new_object_id();
        let mut ctx = ExecutionContext::new_default(source, alice);

        schedule_token_cleanup(
            &mut game,
            &mut ctx,
            token_id,
            alice,
            TokenCleanupOptions::new(true, true, true, true, PlayerFilter::Any),
        )
        .unwrap();

        assert_eq!(game.effect_store.delayed_triggers.len(), 4);
        let end_of_combat_display = Trigger::end_of_combat().display();
        let end_step_display = Trigger::beginning_of_end_step(PlayerFilter::Any).display();
        let end_of_combat_count = game
            .effect_store
            .delayed_triggers
            .iter()
            .filter(|delayed| delayed.trigger.display() == end_of_combat_display)
            .count();
        let end_step_count = game
            .effect_store
            .delayed_triggers
            .iter()
            .filter(|delayed| delayed.trigger.display() == end_step_display)
            .count();
        assert_eq!(end_of_combat_count, 2);
        assert_eq!(end_step_count, 2);
        for delayed in &game.effect_store.delayed_triggers {
            assert!(delayed.one_shot);
            assert_eq!(delayed.target_objects, vec![token_id]);
            assert_eq!(delayed.controller, alice);
        }
    }

    #[test]
    fn test_schedule_token_cleanup_uses_your_next_end_step_filter() {
        let mut game = setup_game();
        let alice = PlayerId::from_index(0);
        let source = game.new_object_id();
        let token_id = game.new_object_id();
        let mut ctx = ExecutionContext::new_default(source, alice);

        schedule_token_cleanup(
            &mut game,
            &mut ctx,
            token_id,
            alice,
            TokenCleanupOptions::new(false, false, true, false, PlayerFilter::You),
        )
        .unwrap();

        assert_eq!(game.effect_store.delayed_triggers.len(), 1);
        let delayed = &game.effect_store.delayed_triggers[0];
        assert_eq!(
            delayed.trigger,
            Trigger::beginning_of_end_step(PlayerFilter::You)
        );
    }

    #[test]
    fn test_apply_token_battlefield_entry_preserves_committed_state_and_events() {
        let mut game = setup_game();
        let alice = PlayerId::from_index(0);
        let source = game.new_object_id();
        let token_id = game.new_object_id();
        let mut ctx = ExecutionContext::new_default(source, alice);
        let mut events = Vec::new();

        game.add_object(Object::new_token(
            token_id, alice, "Token".to_string(), vec![CardType::Creature],
            Vec::new(), Some(1), Some(1), ColorSet::default(),
        ));
        game.tap(token_id); // The entry commit has already applied the final state.

        apply_token_battlefield_entry(
            &mut game,
            &mut ctx,
            token_id,
            alice,
            true,
            TokenEntryOptions::new(false),
            Zone::Command,
            true,
            &mut events,
        )
        .unwrap();

        assert!(game.is_tapped(token_id));
        assert!(game.is_summoning_sick(token_id));
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].kind(), EventKind::EnterBattlefield);
        let etb = events[0]
            .downcast::<EnterBattlefieldEvent>()
            .expect("expected EnterBattlefieldEvent");
        assert!(etb.enters_tapped);
    }

    #[test]
    fn test_apply_token_battlefield_entry_enters_attacking() {
        let mut game = setup_game();
        let alice = PlayerId::from_index(0);
        let bob = PlayerId::from_index(1);
        let source = game.new_object_id();
        let token_id = game.new_object_id();
        let mut ctx = ExecutionContext::new_default(source, alice);
        let mut events = Vec::new();
        game.add_object(Object::new_token(
            token_id,
            alice,
            "Token".to_string(),
            vec![CardType::Creature],
            Vec::new(),
            Some(1),
            Some(1),
            ColorSet::default(),
        ));

        game.combat = Some(CombatState {
            attackers: vec![AttackerInfo {
                creature: source,
                target: AttackTarget::Player(bob),
            }],
            ..CombatState::default()
        });
        game.turn.phase = crate::game_state::Phase::Combat;

        apply_token_battlefield_entry(
            &mut game,
            &mut ctx,
            token_id,
            alice,
            true,
            TokenEntryOptions::new(true),
            Zone::Command,
            false,
            &mut events,
        )
        .unwrap();

        let combat = game.combat.as_ref().expect("combat should exist");
        assert!(
            combat.attackers.iter().any(|attacker| {
                attacker.creature == token_id && attacker.target == AttackTarget::Player(bob)
            }),
            "token should enter attacking same target as source"
        );
    }

    #[test]
    fn test_grant_token_static_abilities() {
        let mut game = setup_game();
        let alice = PlayerId::from_index(0);
        let source = game.new_object_id();
        let token_id = game.new_object_id();
        let mut ctx = ExecutionContext::new_default(source, alice);
        let token = Object::new_token(
            token_id,
            alice,
            "Token".to_string(),
            vec![CardType::Creature],
            Vec::new(),
            Some(1),
            Some(1),
            ColorSet::default(),
        );
        game.add_object(token);

        grant_token_static_abilities(
            &mut game,
            &mut ctx,
            token_id,
            &[StaticAbility::haste(), StaticAbility::flying()],
        )
        .unwrap();

        let token = game.object(token_id).expect("token should exist");
        let has_haste = token.abilities.iter().any(|ability| {
            if let AbilityKind::Static(static_ability) = &ability.kind {
                static_ability.has_haste()
            } else {
                false
            }
        });
        let has_flying = token.abilities.iter().any(|ability| {
            if let AbilityKind::Static(static_ability) = &ability.kind {
                static_ability.has_flying()
            } else {
                false
            }
        });
        assert!(has_haste, "token should gain haste");
        assert!(has_flying, "token should gain flying");
    }
}

struct TokenInstructionCompletion {
    instruction: Option<super::resources::TokenInstructionPermit>,
    entries: Option<
        Vec<(
            ObjectId,
            crate::events::processing::PreparedEventOutcome<
                crate::effects::zones::AppliedZoneChange,
            >,
        )>,
    >,
    frozen: Option<crate::effects::zones::FrozenZoneChangeReceipts>,
    programs: Vec<crate::events::processing::PreparedReplacementProgram>,
    haste_recipients: Vec<ObjectId>,
}
impl crate::effects::SimultaneousEffectCompletion for TokenInstructionCompletion {
    fn original_phase_status(&self) -> crate::effects::OriginalPhaseStatus {
        // Every producer commits entries, initial grants and cleanup before
        // constructing this owner. Frozen entry programs and creation programs
        // are additions; no physical token original is retained here.
        crate::effects::OriginalPhaseStatus::Complete
    }

    fn freeze(&mut self, game: &mut GameState) -> Result<(), ExecutionError> {
        let entries = self
            .entries
            .take()
            .ok_or_else(|| ExecutionError::InternalError("token entries already frozen".into()))?;
        self.frozen = Some(crate::effects::zones::freeze_zone_change_receipts(
            game, entries,
        ));
        Ok(())
    }
    fn complete(
        self: Box<Self>,
        game: &mut GameState,
        ctx: &mut ExecutionContext,
        original: EffectOutcome,
    ) -> Result<EffectOutcome, ExecutionError> {
        self.complete_with_outputs(game, ctx, original)
            .map(crate::effects::CompletedEffectOutputs::into_outcome)
    }
    fn complete_with_outputs(
        self: Box<Self>,
        game: &mut GameState,
        ctx: &mut ExecutionContext,
        original: EffectOutcome,
    ) -> Result<crate::effects::CompletedEffectOutputs, ExecutionError> {
        // The original token packet is complete. Entry/replacement additions
        // are independently authored programs, outside the operation's grant.
        let token_scope = ctx.named_action_token_scope.take();
        let result = (|| {
        let _phase = self
            .instruction
            .as_ref()
            .map(|permit| permit.enter_phase())
            .transpose()?;
        let frozen = self.frozen.ok_or_else(|| {
            ExecutionError::InternalError("token completion requires the original batch".into())
        })?;
        let outputs = crate::effects::zones::finish_zone_change_receipts_frozen_with_outputs(
            game, ctx, original, frozen,
        )?;
        if ctx.decision_maker.awaiting_choice() {
            return Ok(crate::effects::CompletedEffectOutputs::aggregate_only(
                EffectOutcome::count(0),
            ));
        }
        let programs = self.programs;
        let mut outputs =
            crate::effects::replacement::complete_replacement_programs_with_original_outputs(
                game,
                ctx,
                outputs,
                |game, ctx, original| {
                    crate::effects::replacement::complete_deferred_replacement_programs(
                        game, ctx, original, programs,
                    )
                },
            )?;
        if ctx.decision_maker.awaiting_choice() {
            return Ok(crate::effects::CompletedEffectOutputs::aggregate_only(
                EffectOutcome::count(0),
            ));
        }

        let haste_recipients: Vec<_> = self.haste_recipients.into_iter().filter(|id|
            game.object(*id).is_some_and(|object| object.zone == Zone::Battlefield)
                && !game.is_phased_out(*id)).collect();
        if !haste_recipients.is_empty() {
            // "Those tokens gain haste" is one instruction over a locked set.
            // Publish it once rather than rebuilding the entire world per token.
            let child = crate::effects::ApplyContinuousEffect::new(
                crate::continuous::EffectTarget::AllPermanents,
                crate::continuous::Modification::AddAbility(StaticAbility::haste()),
                crate::effect::Until::Forever,
            ).with_source_type(crate::continuous::EffectSourceType::Resolution {
                locked_targets: haste_recipients,
            }).execute_child_with_outputs(game, ctx)?;
            if ctx.decision_maker.awaiting_choice() {
                return Ok(crate::effects::CompletedEffectOutputs::aggregate_only(EffectOutcome::count(0)));
            }
            let aggregate = EffectOutcome::aggregate_with_primary_result(
                outputs.outcome.clone(), [child.outcome.clone()]);
            outputs.retain_owned_child(child);
            outputs = outputs.project_aggregate(aggregate);
        }
        Ok(outputs)
        })();
        ctx.named_action_token_scope = token_scope;
        result
    }
}

/// Creation and copy-template adapters share original-entry freezing,
/// resource permits, and deferred creation-program completion.
pub(crate) fn token_instruction_completion(
    instruction: Option<super::resources::TokenInstructionPermit>,
    entries: Vec<(
        ObjectId,
        crate::events::processing::PreparedEventOutcome<crate::effects::zones::AppliedZoneChange>,
    )>,
    programs: Vec<crate::events::processing::PreparedReplacementProgram>,
) -> Box<dyn crate::effects::SimultaneousEffectCompletion> {
    token_instruction_completion_with_haste(instruction, entries, programs, Vec::new())
}

pub(crate) fn token_instruction_completion_with_haste(
    instruction: Option<super::resources::TokenInstructionPermit>,
    entries: Vec<(
        ObjectId,
        crate::events::processing::PreparedEventOutcome<crate::effects::zones::AppliedZoneChange>,
    )>,
    programs: Vec<crate::events::processing::PreparedReplacementProgram>,
    haste_recipients: Vec<ObjectId>,
) -> Box<dyn crate::effects::SimultaneousEffectCompletion> {
    Box::new(TokenInstructionCompletion {
        instruction,
        entries: Some(entries),
        frozen: None,
        programs,
        haste_recipients,
    })
}

#[cfg(test)]
pub(crate) mod retained_token_entry_attachment_tests {
    use super::*;
    use crate::{Ability, CardDefinitionBuilder, CardId};
    use crate::object::{AttachmentTarget, AuraAttachmentFilter};
    use crate::static_abilities::{StaticAbility, EnterAsCopyAsEntersSpec};
    use crate::target::{ObjectFilter, PlayerFilter};
    use crate::types::{CardType, Subtype};
    use crate::events::tokens::{TemplateTokenGroup, TokenGroupKey};

    fn aura(name: &str, filter: AuraAttachmentFilter) -> crate::cards::CardDefinition {
        CardDefinitionBuilder::new(CardId::new(), name)
            .card_types(vec![CardType::Enchantment]).subtypes(vec![Subtype::Aura])
            .enchants(filter.clone()).with_ability(Ability::static_ability(StaticAbility::enchant(filter))).build()
    }
    pub(crate) fn source_and_creation(game: &mut GameState, alice: PlayerId) -> (ObjectId, crate::events::CreateTokensEvent) {
        let mut blueprint = aura("resolved player Aura", AuraAttachmentFilter::Player(PlayerFilter::Any));
        blueprint.abilities.push(Ability::static_ability(StaticAbility::with_enter_as_copy_as_enters(
            EnterAsCopyAsEntersSpec {
                filter: ObjectFilter::source(), affected_filter: Some(ObjectFilter::default().with_subtype(Subtype::Aura)),
                may: false, enters_tapped_if_chosen: false, copy_duration: None, linked_exile_pair: None,
                copy_source_self: true, copy_source_enchanted: false, name_override: None,
                added_colors: crate::color::ColorSet::new(), added_card_types: Vec::new(), removes_other_card_types: false,
                added_supertypes: Vec::new(), removed_supertypes: Vec::new(), added_subtypes: Vec::new(),
                added_abilities: Vec::new(), set_base_power_toughness: None, additional_counters: Vec::new(),
                additional_x_counters: Vec::new(), keep_other_source_abilities: false, additional_counters_source_filter: None,
                added_abilities_source_filter: None, set_base_power_toughness_from_self: false,
                copy_followups: Vec::new(), conditional_additional_counters: Vec::new(),
            }, "Auras enter as copies of this permanent.".into(),
        )));
        blueprint.ability_labels.push("Auras enter as copies of this permanent.".into());
        let source = game.create_object_from_definition(&blueprint, alice, Zone::Battlefield);
        assert!(game.attach_object_to_target(source, AttachmentTarget::Player(alice)));
        // The old template can enchant no player. Only the resolved ETB copy
        // may offer the authored player packet, proving no template shortcut.
        let template = aura("old creature Aura", AuraAttachmentFilter::Object(ObjectFilter::creature()));
        let prototype = crate::object::Object::from_token_definition(ObjectId::from_raw(0), &template, alice);
        let mut creation = crate::events::CreateTokensEvent::with_token_cause(alice, 1, prototype, crate::events::cause::EventCause::effect());
        creation.additional_templates.push(TemplateTokenGroup { definition: template, count: 2 });
        (source, creation)
    }
    pub(crate) fn bind_hosts(ctx: &mut ExecutionContext, alice: PlayerId, bob: PlayerId) {
        let spec = ChooseSpec::Player(PlayerFilter::Any);
        ctx.pending_entry_attachment = Some(spec.clone());
        ctx.targets = vec![ResolvedTarget::Player(alice), ResolvedTarget::Player(bob)];
        ctx.target_assignments = vec![crate::game_state::TargetAssignment { spec, range: 0..2 }];
    }
    pub(crate) struct HostChoices { pub calls: usize, pub pending: bool, pub suspend: bool }
    impl crate::decision::DecisionMaker for HostChoices {
        fn decide_options(&mut self, game: &GameState, _: &crate::decisions::context::SelectOptionsContext) -> Vec<usize> {
            assert_eq!(game.battlefield.len(), 2, "only the source and this prospective entrant may exist at every menu");
            self.calls += 1;
            self.pending = self.suspend;
            if self.pending { Vec::new() } else { vec![1] }
        }
        fn awaiting_choice(&self) -> bool { self.pending }
    }
    #[test]
    fn original_and_replacement_added_tokens_prepare_exact_ids_and_all_hosts_before_entry() {
        let mut game = crate::tests::test_helpers::setup_two_player_game();
        let alice = PlayerId::from_index(0); let bob = PlayerId::from_index(1);
        let (source, creation) = source_and_creation(&mut game, alice);
        let (root, meter) = game.begin_token_resource_scope();
        let guard = super::super::resources::TokenInstructionGuard::enter(meter.clone()).unwrap();
        game.reserve_token_creation(creation.total_count()).unwrap();
        let mut choices = HostChoices { calls: 0, pending: false, suspend: false };
        let mut ctx = ExecutionContext::new(source, alice, &mut choices); bind_hosts(&mut ctx, alice, bob);
        let mut plan = prepare_token_entry_attachments(&mut game, &mut ctx, &creation, &[], false, &[], &[], true).unwrap().unwrap();
        assert_eq!(game.battlefield, vec![source], "all host choices precede every real token entry");
        let mut actual = Vec::new(); let mut outputs = Vec::new(); let mut zones = Vec::new();
        for (group, count) in [(TokenGroupKey::Original, 1), (TokenGroupKey::Template(0), 2)] {
            for index in 0..count {
                let prepared = plan.take(group, index).unwrap();
                let provisional = prepared.id;
                assert_eq!(game.object(provisional).unwrap().zone, Zone::Command);
                let result = prepared.commit(&mut game, &mut ctx).unwrap();
                let entered = retain_token_entry_receipt(&mut game, provisional, ctx.provenance, &mut actual, result, &mut outputs, &mut zones).unwrap().unwrap();
                assert_ne!(entered.new_id, provisional);
                assert_eq!(game.object(entered.new_id).unwrap().attached_to, Some(AttachmentTarget::Player(bob)));
                assert_eq!(game.object(entered.new_id).unwrap().name.to_string(), "resolved player Aura");
            }
        }
        assert_eq!(actual.len(), 3);
        assert!(actual.iter().all(|receipt| receipt.choice.performed && receipt.choice.target == Some(AttachmentTarget::Player(bob))));
        assert!(plan.take(TokenGroupKey::Original, 0).is_err(), "one exact prepared token may be committed only once");
        drop(ctx); assert_eq!(choices.calls, 3, "commit never reopens a host menu");
        drop(guard); game.end_token_resource_scope(root, &meter);
    }
    #[test]
    fn pending_host_choice_rolls_back_every_provisional_token_and_entry_program() {
        let mut game = crate::tests::test_helpers::setup_two_player_game();
        let alice = PlayerId::from_index(0); let bob = PlayerId::from_index(1);
        let (source, creation) = source_and_creation(&mut game, alice);
        let mut choices = HostChoices { calls: 0, pending: false, suspend: true };
        let mut ctx = ExecutionContext::new(source, alice, &mut choices); bind_hosts(&mut ctx, alice, bob);
        execute_token_instruction_atomically(&mut game, &mut ctx, |game, ctx| {
            game.reserve_token_creation(creation.total_count())?;
            let _ = prepare_token_entry_attachments(game, ctx, &creation, &[], false, &[], &[], true)?;
            Ok(EffectOutcome::count(0))
        }).unwrap();
        assert_eq!(game.battlefield, vec![source]);
        assert_eq!(game.objects_map().values().filter(|object| object.kind == crate::object::ObjectKind::Token).count(), 0);
        assert!(ctx.decision_maker.awaiting_choice());
        drop(ctx); assert_eq!(choices.calls, 1);
    }
}
