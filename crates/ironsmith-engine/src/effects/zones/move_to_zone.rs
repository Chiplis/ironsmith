//! Move to zone effect implementation.

use crate::combat_state::AttackTarget;
#[cfg(test)]
use crate::decisions::context::OrderContext;
use crate::decisions::context::{ SelectOptionsContext, SelectableOption};
use crate::effect::EffectOutcome;
use crate::effects::helpers::resolve_player_filter;
use crate::effects::{CostExecutableEffect, CostValidationError, EffectExecutor};
use crate::effects::{ExecutionContext, ExecutionError};
use crate::events::processing::{
    EventOutcome, PreparedEventOutcome, PreparedZoneProposal, ReplacementEventContext,
    prepare_zone_change_proposal_scoped_with_draws,
};
use crate::filter::ObjectFilterExt as _;
use crate::game_state::GameState;
use crate::ids::PlayerId;
use crate::snapshot::ObjectSnapshot;
use crate::tag::SOURCE_EXILED_TAG;
use crate::target::{ChooseSpec, ObjectFilter};
use crate::types::CardType;
use crate::zone::Zone;

use super::{
    BattlefieldEntryOptions, BattlefieldEntryOutcome, maybe_prompt_for_split_result_order,
    move_to_battlefield_batch_with_companions, resolve_battlefield_entry_counters,
    take_recorded_zone_change,
};
pub use ironsmith_core::BattlefieldController;
pub type LibraryPlacementOrder = ironsmith_core::LibraryPlacementOrder;
pub type MoveToZoneAttackTargetMode = ironsmith_core::MoveToZoneAttackTargetMode;
pub type MoveToZoneEffect = ironsmith_core::MoveToZoneEffect<crate::continuous::Modification>;

fn library_visibility(
    game: &GameState,
    ctx: &ExecutionContext,
    target: &ChooseSpec,
    snapshot: &ObjectSnapshot,
) -> super::LibraryArrivalVisibility {
    let mut visibility = super::LibraryArrivalVisibility::capture(game, snapshot);
    // A searcher can identify the cards they picked without knowing their
    // library positions. Carry that private look only for the tagged set,
    // never for a blind move of cards from the top or bottom.
    if snapshot.zone == Zone::Library
        && matches!(target.base(), ChooseSpec::Tagged(_))
        && let Some(viewers) = ctx.face_down_exile_viewers_for(snapshot.object_id)
    {
        visibility.viewers.extend(viewers.iter().copied());
    }
    visibility
}

fn order_library_move_objects(
    game: &GameState,
    ctx: &mut ExecutionContext,
    object_ids: Vec<crate::ids::ObjectId>,
    order: &LibraryPlacementOrder,
    to_top: bool,
    topmost_first: bool,
    visibility: &std::collections::HashMap<crate::ids::ObjectId, &super::LibraryArrivalVisibility>,
) -> Result<Vec<crate::ids::ObjectId>, ExecutionError> {
    if object_ids.len() <= 1 {
        return Ok(object_ids);
    }

    // A retained library set is presented in the library's current order,
    // independent of the order in which a filter or tag enumerated it.
    let object_ids = if let Some(owner) = object_ids.first().and_then(|id| game.object(*id)).map(|o| o.owner)
        && object_ids.iter().all(|id| game.object(*id).is_some_and(|o| o.zone == Zone::Library && o.owner == owner)) {
        game.player(owner).unwrap().library.iter().rev().copied().filter(|id| object_ids.contains(id)).collect()
    } else { object_ids };
    match order {
        LibraryPlacementOrder::Owners => {
            let mut ordered = Vec::new();
            for owner in game.team_apnap_player_order() {
                let owned = object_ids
                    .iter()
                    .copied()
                    .filter(|id| game.object(*id).is_some_and(|object| object.owner == owner))
                    .collect();
                ordered.extend(order_library_move_objects(
                    game,
                    ctx,
                    owned,
                    &LibraryPlacementOrder::ChosenBy(crate::target::PlayerFilter::Specific(owner)),
                    to_top,
                    topmost_first,
                    visibility,
                )?);
                if ctx.decision_maker.awaiting_choice() {
                    return Ok(Vec::new());
                }
            }
            Ok(ordered)
        }
        LibraryPlacementOrder::Random => {
            let mut ordered = object_ids;
            game.shuffle_slice(&mut ordered);
            Ok(ordered)
        }
        LibraryPlacementOrder::ChosenBy(player) => {
            let chooser =
                crate::effects::helpers::resolve_player_filter_as_chooser(game, player, ctx)?;
            let position = if to_top { "top" } else { "bottom" };
            let edge = if to_top || topmost_first { "topmost" } else { "bottom-most" };
            let mut ordered = crate::effects::cards::order_library_cards_with_hidden_labels(
                game, ctx, chooser,
                &format!("Order the selected cards for the {position} of the library. The first option becomes the {edge} card."),
                &object_ids, |id| visibility.get(&id).and_then(|v| v.hidden_label_for(chooser)),
            );
            if !to_top && topmost_first {
                ordered.reverse(); // apply_library_placement_order consumes bottommost first.
            }
            Ok(ordered)
        }
    }
}

/// Rebuild each affected library after all zone-change replacements resolve.
/// `placed_ids` is in player-facing order: topmost first for top placement,
/// bottom-most first for bottom placement.
fn apply_library_placement_order(
    game: &mut GameState,
    placed_ids: &[crate::ids::ObjectId],
    to_top: bool,
) {
    let mut by_owner: Vec<(PlayerId, Vec<crate::ids::ObjectId>)> = Vec::new();
    for &object_id in placed_ids {
        let Some(object) = game.object(object_id) else {
            continue;
        };
        if object.zone != Zone::Library {
            continue;
        }
        let owner = object.owner;
        if let Some((_, ids)) = by_owner
            .iter_mut()
            .find(|(candidate, _)| *candidate == owner)
        {
            if !ids.contains(&object_id) {
                ids.push(object_id);
            }
        } else {
            by_owner.push((owner, vec![object_id]));
        }
    }

    for (owner, ordered_ids) in by_owner {
        if to_top {
            crate::effects::cards::arrange_library_cards(
                game,
                owner,
                &ordered_ids,
                &[],
                "ordered multi-card library placement",
            );
        } else {
            let top_to_bottom = ordered_ids.into_iter().rev().collect::<Vec<_>>();
            crate::effects::cards::arrange_library_cards(
                game,
                owner,
                &[],
                &top_to_bottom,
                "ordered multi-card library placement",
            );
        }
    }
}

fn attack_targets_for_player(game: &GameState, player_id: PlayerId) -> Vec<AttackTarget> {
    let mut targets = Vec::new();
    if game
        .player(player_id)
        .is_some_and(|player| player.is_in_game())
    {
        targets.push(AttackTarget::Player(player_id));
    }

    for &object_id in &game.battlefield {
        if let Some(object) = game.object(object_id) {
            if game.controller_of(object) == player_id
                && game.current_has_card_type(object_id, CardType::Planeswalker)
            {
                targets.push(AttackTarget::Planeswalker(object_id));
            } else if game.current_has_card_type(object_id, CardType::Battle)
                && game.battle_protector(object_id) == Some(player_id)
            {
                targets.push(AttackTarget::Battle(object_id));
            }
        }
    }

    targets
}

fn choose_attack_target_for_player(
    game: &GameState,
    ctx: &mut ExecutionContext,
    player_id: PlayerId,
    targets: &[AttackTarget],
) -> Option<AttackTarget> {
    if targets.len() == 1 {
        return Some(targets[0].clone());
    }

    let player_name = game
        .player(player_id)
        .map(|player| player.name.to_string())
        .unwrap_or_else(|| "that player".to_string());
    let options: Vec<SelectableOption> = targets
        .iter()
        .enumerate()
        .map(|(index, target)| {
            let description = match target {
                AttackTarget::Player(_) => format!("Attack {player_name}"),
                AttackTarget::Planeswalker(planeswalker_id) => {
                    let walker_name = game
                        .object(*planeswalker_id)
                        .map(|object| object.name.to_string())
                        .unwrap_or_else(|| "a planeswalker".to_string());
                    format!("Attack {walker_name} controlled by {player_name}")
                }
                AttackTarget::Battle(battle_id) => {
                    let battle_name = game
                        .object(*battle_id)
                        .map(|object| object.name.to_string())
                        .unwrap_or_else(|| "a battle".to_string());
                    format!("Attack {battle_name} protected by {player_name}")
                }
                AttackTarget::Nothing { .. } => "Attack nothing".to_string(),
            };
            SelectableOption::new(index, description)
        })
        .collect();
    let choice_ctx = SelectOptionsContext::new(
        ctx.controller,
        Some(ctx.source),
        format!("Choose attack target for creature entering attacking {player_name}"),
        options,
        1,
        1,
    );
    let chosen = ctx.decision_maker.decide_options(game, &choice_ctx);
    if ctx.decision_maker.awaiting_choice() {
        return None;
    }
    chosen
        .first()
        .copied()
        .filter(|selected| *selected < targets.len())
        .and_then(|index| targets.get(index))
        .cloned()
}

fn fixed_cost_filter(effect: &MoveToZoneEffect) -> Option<(&ObjectFilter, usize)> {
    let ChooseSpec::Object(filter) = effect.target.base() else {
        return None;
    };
    let count = effect.target.count();
    if count.min == 0 || count.max != Some(count.min) {
        return None;
    }
    Some((filter, count.min))
}

fn matching_cost_candidate_count(
    game: &GameState,
    filter: &ObjectFilter,
    source: crate::ids::ObjectId,
    controller: crate::ids::PlayerId,
    destination: Zone,
) -> usize {
    let filter_ctx = game.filter_context_for(controller, Some(source));
    let Some(zone) = filter.zone else {
        return 0;
    };

    // Peers cannot evaluate hidden hand cards; count their placeholders as
    // payable (see `game_state::hidden_hand_choices`).
    let placeholders = if zone == crate::zone::Zone::Hand {
        game.hidden_hand_payable_placeholders(filter, &filter_ctx, game.zone_ids(zone))
    } else {
        Vec::new()
    };
    game.zone_ids(zone)
        .filter(|id| !game.zone_move_is_prohibited(*id, destination))
        .filter(|id| {
            (placeholders.contains(id) && *id != source)
                || game
                    .object(*id)
                    .is_some_and(|obj| filter.matches(obj, &filter_ctx, game))
        })
        .count()
}

#[derive(Debug, Default)]
struct PreparedMoveSelection {
    objects: Vec<crate::ids::ObjectId>,
    destinations: std::collections::HashMap<crate::ids::ObjectId, Zone>,
    snapshots: std::collections::HashMap<crate::ids::ObjectId, ObjectSnapshot>,
    lookback: Vec<ObjectSnapshot>,
    counters:
        std::collections::HashMap<crate::ids::ObjectId, Vec<(crate::object::CounterType, u32)>>,
    attachment_destinations: Option<Vec<crate::object::AttachmentTarget>>,
    attack_player: Option<PlayerId>,
    /// CR 506.3c / 508.4a: the specified defending player is gone.
    attack_player_unavailable: bool,
    zones:
        std::collections::HashMap<crate::ids::ObjectId, PreparedEventOutcome<PreparedZoneProposal>>,
    draws: super::ZoneInstructionDraws,
    selected: bool,
    entry_ids: Vec<crate::ids::ObjectId>,
    entry_batch: Option<super::PreparedBattlefieldEntryBatch>,
    graveyard_entry: super::graveyard_return::GraveyardEntry,
}

#[derive(Debug)]
struct MoveZoneProposal {
    effect: MoveToZoneEffect,
    runtime: crate::effect::Effect,
    prepared: Option<PreparedMoveSelection>,
    skipped: Option<EffectOutcome>,
    player: Option<PlayerId>,
}
impl crate::effects::SimultaneousEffectProposal for MoveZoneProposal {
    fn prepare_selection(
        &mut self,
        game: &mut GameState,
        ctx: &mut ExecutionContext,
    ) -> Result<(), ExecutionError> {
        let runtime = self.runtime.clone();
        let progress = ctx.with_temp_iterated_player(self.player, |ctx| {
            crate::effects::runtime::prepare_effect_original_with(
                game,
                &runtime,
                ctx,
                |_, game, ctx| {
                    let mut prepared = PreparedMoveSelection::default();
                    let outcome = self.effect.execute_with_shared_lookback(
                        game,
                        ctx,
                        &mut super::ZoneInstructionDraws::default(),
                        &mut Vec::new(),
                        &mut None,
                        None,
                        Some(&mut prepared),
                    )?;
                    if prepared.selected {
                        self.prepared = Some(prepared);
                    }
                    Ok(crate::effects::SimultaneousEffectCommit::finished(outcome))
                },
            )
        })?;
        if self.prepared.is_none() {
            self.skipped = Some(progress.outcome);
        }
        Ok(())
    }
    fn prepare_original(
        &mut self,
        game: &mut GameState,
        ctx: &mut ExecutionContext,
    ) -> Result<(), ExecutionError> {
        if self.skipped.is_some() {
            return Ok(());
        }
        let runtime = self.runtime.clone();
        ctx.with_temp_iterated_player(self.player, |ctx| {
            crate::effects::runtime::prepare_effect_original_with(
                game,
                &runtime,
                ctx,
                |_, game, ctx| {
                    let prepared = self.prepared.as_mut().ok_or_else(|| {
                        ExecutionError::InternalError("movement selection was not prepared".into())
                    })?;
                    prepare_move_zone_proposals(&self.effect, game, ctx, prepared)?;
                    Ok(crate::effects::SimultaneousEffectCommit::finished(
                        EffectOutcome::resolved(),
                    ))
                },
            )
        })?;
        Ok(())
    }
    fn commit_original(
        self: Box<Self>,
        game: &mut GameState,
        ctx: &mut ExecutionContext,
    ) -> Result<crate::effects::SimultaneousEffectCommit, ExecutionError> {
        self.commit_original_with_outputs(game, ctx)
            .map(crate::effects::SimultaneousEffectCommit::into_aggregate)
    }
    fn commit_original_with_outputs(
        mut self: Box<Self>,
        game: &mut GameState,
        ctx: &mut ExecutionContext,
    ) -> Result<
        crate::effects::SimultaneousEffectCommit<crate::effects::CompletedEffectOutputs>,
        ExecutionError,
    > {
        if let Some(skipped) = self.skipped {
            return Ok(crate::effects::SimultaneousEffectCommit::finished(
                crate::effects::CompletedEffectOutputs::aggregate_only(skipped),
            ));
        }
        let runtime = self.runtime.clone();
        ctx.with_temp_iterated_player(self.player, |ctx| {
            crate::effects::runtime::prepare_effect_original_with_outputs(
                game,
                &runtime,
                ctx,
                |_, game, ctx| {
                    self.effect.prepare_move_instruction_with_outputs(
                        game,
                        ctx,
                        false,
                        self.prepared.take(),
                    )
                },
            )
        })
    }
    fn commit(
        self: Box<Self>,
        game: &mut GameState,
        ctx: &mut ExecutionContext,
    ) -> Result<EffectOutcome, ExecutionError> {
        crate::effects::composition::complete_prepared_original_with_outputs(self, game, ctx, true)
            .map(crate::effects::CompletedEffectOutputs::into_outcome)
    }
}

// Collect simultaneous replacement decisions in APNAP order (CR 101.4).
// Commander redirection belongs to the owner even under a control change.
// The eventual moves must still respect the chosen library order.
fn proposal_indices(game: &GameState, objects: &[crate::ids::ObjectId], zone: Zone) -> Vec<usize> {
    let mut indices: Vec<_> = (0..objects.len()).collect();
    // Battlefield batches already order their decisions by the incoming
    // controller and need their original request indices through commit.
    if objects.len() > 1 && zone != Zone::Battlefield {
        let order = game.team_apnap_player_order();
        indices.sort_by_cached_key(|&index| {
            let id = objects[index];
            let chooser = if game.is_commander(id) {
                game.object(id).map(|obj| obj.owner)
            } else {
                game.controller_of_id(id)
            };
            order.iter().position(|&p| Some(p) == chooser).unwrap_or(usize::MAX)
        });
    }
    indices
}

fn prepare_move_zone_proposals(
    effect: &MoveToZoneEffect,
    game: &mut GameState,
    ctx: &mut ExecutionContext,
    prepared: &mut PreparedMoveSelection,
) -> Result<(), ExecutionError> {
    if ctx.restarted_game && effect.zone == Zone::Battlefield {
        return Ok(());
    }
    let additional = ctx.additional_replacement_effects_snapshot();
    let mut entry_proposals = std::collections::HashMap::new();
    let mut entry_requests = Vec::new();
    for index in proposal_indices(game, &prepared.objects, effect.zone) {
        let object = prepared.objects[index];
        let Some(snapshot) = prepared.snapshots.get(&object) else {
            continue;
        };
        let to = ctx
            .simultaneous_zone_destination(object)
            .unwrap_or_else(|| {
                prepared
                    .destinations
                    .get(&object)
                    .copied()
                    .unwrap_or(effect.zone)
            });
        let scope = ReplacementEventContext::with_scope(
            game,
            crate::events::Event::zone_change(
                object,
                snapshot.zone,
                to,
                ctx.cause.clone(),
                Some(snapshot.clone()),
            )
            .with_provenance(ctx.provenance),
            &ctx.replacement,
        );
        let start = prepared.draws.draws.0.len();
        let proposal = prepare_zone_change_proposal_scoped_with_draws(
            game,
            object,
            snapshot.zone,
            to,
            ctx.cause.clone(),
            &mut *ctx.decision_maker,
            &additional,
            Some(snapshot.clone()),
            Some(&scope),
            Some(&prepared.lookback),
            Some(&mut prepared.draws.draws),
        )?;
        prepared.draws.record(object, start);
        let PreparedEventOutcome { original, programs } = proposal;
        if let EventOutcome::Proceed(PreparedZoneProposal::Battlefield(mut entry)) = original {
            entry.prepend_programs(programs);
            let options = move_entry_options(
                effect,
                game, ctx, object,
                prepared.counters.get(&object).cloned().unwrap_or_default(),
                prepared.attachment_destinations.clone(),
                &prepared.graveyard_entry,
            );
            prepared.entry_ids.push(object);
            entry_requests.push((object, options));
            entry_proposals.insert(object, entry);
        } else {
            prepared
                .zones
                .insert(object, PreparedEventOutcome { original, programs });
        }
        if ctx.decision_maker.awaiting_choice() {
            return Ok(());
        }
    }
    prepared.entry_batch = super::prepare_battlefield_entry_batch(
        game,
        ctx,
        entry_requests,
        entry_proposals,
        Some(&mut prepared.draws),
    )?;
    Ok(())
}

fn move_entry_options(
    effect: &MoveToZoneEffect,
    game: &GameState,
    ctx: &ExecutionContext,
    object: crate::ids::ObjectId,
    counters: Vec<(crate::object::CounterType, u32)>,
    attachment_destinations: Option<Vec<crate::object::AttachmentTarget>>,
    graveyard_entry: &super::graveyard_return::GraveyardEntry,
) -> BattlefieldEntryOptions {
    // "If a land enters this way, it enters tapped": a per-object entry
    // status inside the one simultaneous move.
    // When "that player instead puts that land ... then ..." resumes
    // the same entry, the actor does not overwrite an explicit recipient
    // or the tapped status of the original instruction.
    let resumed_entry = ctx.triggering_event.as_ref()
        .and_then(|event| event.downcast::<crate::events::EnterBattlefieldEvent>())
        .filter(|entry| entry.object == object
            && ctx.replacement.original_zone_event.is_some()
            && matches!(effect.actor_surface, Some(crate::target::PlayerFilter::IteratedPlayer))
            && matches!(effect.battlefield_controller, BattlefieldController::Preserve));
    let enters_tapped = effect.enters_tapped
        || resumed_entry.is_some_and(|entry| entry.enters_tapped)
        || effect.enters_tapped_if.as_ref().is_some_and(|filter| {
            // The filter describes the entering object ("a land enters"); it
            // is checked before the move, so its battlefield zone is not
            // part of the test.
            let mut filter = filter.clone();
            filter.zone = None;
            game.object(object).is_some_and(|candidate| {
                filter.matches(candidate, &ctx.filter_context(game), game)
            })
        });
    // CR 110.2a: an effect instructing a player to put an object onto the
    // battlefield puts it under that player's control unless it says
    // otherwise. A "put" from another zone without an explicit controller or
    // per-player iteration is performed by the effect's controller.
    // The same default applies to "return it". The controller of the
    // resolving ability can differ from the owner of the exiled card.
    let instructs_entry = effect.verb_surface == ironsmith_core::MoveToZoneVerbSurface::Put
        || (effect.verb_surface == ironsmith_core::MoveToZoneVerbSurface::Return
            && (effect.as_aura.is_some() || matches!(effect.target.base(),
                ChooseSpec::Tagged(_) | ChooseSpec::Source)
                || matches!(effect.target.base(), ChooseSpec::Object(filter)
                    if filter.source && filter.zone == Some(Zone::Graveyard)
                        && !filter.has_enters_under_controller_surface())));
    let instructed_put = matches!(effect.battlefield_controller, BattlefieldController::Preserve)
        && instructs_entry
        && effect.actor_surface.is_none()
        // A trigger binding by itself is not a player instruction. Within
        // "each player puts", even the event's player acts for themselves.
        && !ctx.iteration.in_player_iteration
        && (ctx.iteration.iterated_player.is_none()
            || ctx.iteration.iterated_player == ctx.iteration.trigger_bound_player)
        && game
            .object(object)
            .is_some_and(|candidate| candidate.zone != Zone::Battlefield);
    // "That player puts that card onto the battlefield": the named actor is
    // the player instructed to put it there (CR 110.2a).
    let instructed_actor = (matches!(effect.battlefield_controller, BattlefieldController::Preserve)
        && instructs_entry
        && game
            .object(object)
            .is_some_and(|candidate| candidate.zone != Zone::Battlefield))
        .then(|| effect.actor_surface.as_ref())
        .flatten()
        .and_then(|actor| {
            resolve_player_filter(game, actor, ctx)
                .ok()
                .or_else(|| crate::effects::helpers::resolve_player_filter_as_chooser(game, actor, ctx).ok())
                // An actor named through a departed object ("that
                // creature's controller") still names a player; the card
                // it puts was in that player's own zone.
                .or_else(|| game.object(object).map(|candidate| candidate.owner))
        });
    // "that creature's controller returns this Aura ... to the battlefield"
    // (Traveling Plague): the returning player puts it onto the battlefield
    // and controls it (CR 110.2a).
    let options = if let Some(player) = resumed_entry.and_then(|entry| entry.controller_override) {
        BattlefieldEntryOptions::specific(player, enters_tapped)
    } else if let Some(player) = graveyard_entry.returning_player {
        BattlefieldEntryOptions::specific(player, enters_tapped)
    } else { match effect.battlefield_controller {
        BattlefieldController::Preserve if instructed_put => {
            BattlefieldEntryOptions::specific(ctx.controller, enters_tapped)
        }
        BattlefieldController::Preserve if instructed_actor.is_some() => {
            BattlefieldEntryOptions::specific(instructed_actor.unwrap_or(ctx.controller), enters_tapped)
        }
        BattlefieldController::Preserve => BattlefieldEntryOptions::preserve(enters_tapped),
        BattlefieldController::Owner => BattlefieldEntryOptions::owner(enters_tapped),
        BattlefieldController::You => {
            BattlefieldEntryOptions::specific(ctx.controller, enters_tapped)
        }
    } };
    let mut options = options
        .with_initial_counters(counters)
        .with_entry_attachment(None)
        .transformed(effect.enters_transformed)
        .face_down(effect.enters_face_down);
    options.putting_player = instructed_actor
        .or_else(|| effect.actor_surface.as_ref()
            .and_then(|actor| resolve_player_filter(game, actor, ctx).ok()))
        .or_else(|| ctx.iteration.in_player_iteration.then_some(ctx.iteration.iterated_player).flatten());
    options.face_down_form = effect.face_down_form.clone();
    for grant in &effect.face_down_ability_grants {
        let mut ability = match grant {
            crate::continuous::Modification::AddAbility(ability) => crate::ability::Ability::static_ability(ability.clone()),
            crate::continuous::Modification::AddAbilityGeneric(ability) => ability.clone(),
            _ => continue,
        };
        crate::effects::continuous::capture_ability_object_references(&mut ability, ctx);
        options.face_down_abilities.push(ability);
    }
    options.entry_attachment_candidates = attachment_destinations;
    options.entry_attachment_specified |= ctx.pending_entry_attachment.is_some();
    if let Some(host) = graveyard_entry.aura_host {
        options = options.with_entry_attachment(Some(crate::object::AttachmentTarget::Object(host)));
    }
    let mut modifications = effect.entry_modifications.clone();
    if let Some(as_aura) = &effect.as_aura {
        modifications.extend(super::graveyard_return::returned_aura_modifications(as_aura));
    }
    if let Some(changes) = &effect.entry_type_changes
        && changes.minimum_x.is_none_or(|minimum| ctx.x_value.unwrap_or(0) >= minimum)
    {
        if let Some((power, toughness)) = changes.base_power_toughness {
            modifications.push(crate::continuous::Modification::SetPowerToughness {
                power: crate::effect::Value::Fixed(power), toughness: crate::effect::Value::Fixed(toughness),
                sublayer: crate::continuous::PtSublayer::Setting,
            });
        }
        if let Some(types) = &changes.set_card_types {
            modifications.push(crate::continuous::Modification::SetCardTypes(types.clone()));
        }
        modifications.extend(changes.color_changes.iter().map(|change| match change {
            ironsmith_core::effect::BattlefieldEntryColorChange::Add(colors) => crate::continuous::Modification::AddColors(*colors),
            ironsmith_core::effect::BattlefieldEntryColorChange::Set(colors) => crate::continuous::Modification::SetColors(*colors),
        }));
        modifications.extend(changes.removed_subtype_families.iter().copied()
            .map(crate::continuous::Modification::RemoveAllSubtypesOfFamily));
        if !changes.added_card_types.is_empty() {
            modifications.push(crate::continuous::Modification::AddCardTypes(changes.added_card_types.clone()));
        }
        if !changes.added_subtypes.is_empty() {
            modifications.push(crate::continuous::Modification::AddSubtypes(changes.added_subtypes.clone()));
        }
    }
    if effect.enters_as_non_aura {
        modifications.push(crate::continuous::Modification::RemoveSubtypes(vec![crate::types::Subtype::Aura]));
    }
    options = options.with_entry_modifications(modifications);
    if effect.transfer_exiled_with_source_links {
        let captured = ctx.get_tagged_all(crate::tag::SOURCE_EXILED_THIS_RESOLUTION_TAG);
        let candidates = captured.cloned().unwrap_or_else(|| {
            game.get_exiled_with_source_links(ctx.source).iter().filter_map(|id| {
                game.object(*id).map(|object| ObjectSnapshot::from_object(object, game))
            }).collect()
        });
        let mut seen = std::collections::HashSet::new();
        let materials = candidates.into_iter().filter(|snapshot| {
            snapshot.object_id != object
                && game.object(snapshot.object_id).is_some_and(|object| object.zone == Zone::Exile)
                && seen.insert(snapshot.object_id)
        }).collect();
        // The cost/resolution collection wins over old source links. A known
        // empty set remains empty, including when craft material tokens ceased.
        options.entry_tagged_objects.insert(crate::tag::SOURCE_EXILED_TAG.into(), materials);
    }
    options
}

crate::effect_defaults!(MoveToZoneEffect => MoveToZoneEffect;
    ManaProductionCapability, EffectForecast
);

impl crate::effects::EffectStructure for MoveToZoneEffect {
    fn visit_resolution_child_effects(&self, _visitor: &mut dyn FnMut(&crate::effect::Effect)) {}

    fn visit_child_effects(&self, visitor: &mut dyn FnMut(&crate::effect::Effect)) {
        for modification in &self.entry_modifications { modification.visit_owned_effects(visitor); }
    }
}

impl crate::effects::TargetingCapability for MoveToZoneEffect {
    fn supports_additional_target_role(&self,spec:&ChooseSpec)->bool {self.target==*spec}
    fn own_preflight_object_specs(&self) -> Vec<ChooseSpec> {
        vec![self.target.clone()]
    }

    fn get_target_spec(&self) -> Option<&ChooseSpec> {
        if self.target.is_target() {
            Some(&self.target)
        } else {
            None
        }
    }

    fn decision_related_object_specs(&self) -> Vec<ChooseSpec> {
        vec![self.target.clone()]
    }

    fn get_target_count(&self) -> Option<crate::effect::ChoiceCount> {
        if self.target.is_target() {
            Some(self.target.count())
        } else {
            None
        }
    }

    fn target_description(&self) -> &'static str {
        "target to move"
    }
}

impl crate::effects::CostCapability for MoveToZoneEffect {
    fn cost_choice_bindings(&self) -> crate::effects::CostChoiceBindings {
        crate::effects::CostChoiceBindings::from_spec(&self.target)
    }

    fn as_cost_executable(&self) -> Option<&dyn CostExecutableEffect> {
        Some(self)
    }
}

impl crate::effects::PreparedActionCapability for MoveToZoneEffect {
    fn supports_simultaneous_player_action(&self) -> bool {
        // Moving the source itself ("exile ~") involves no player choices;
        // tagged objects selected by a preceding read-only choice are also
        // fully determined before the simultaneous commit. An all-matching
        // filter also chooses no targets and uses the shared batch commit.
        // Targeted and counted specs can prompt and remain outside this path.
        matches!(
            self.target.base(),
            ChooseSpec::Source | ChooseSpec::Tagged(_) | ChooseSpec::All(_)
        )
    }

    fn prepare_simultaneous_player_action(
        &self,
        _game: &GameState,
        ctx: &mut ExecutionContext,
    ) -> Result<Box<dyn crate::effects::SimultaneousEffectProposal>, ExecutionError> {
        Ok(Box::new(MoveZoneProposal {
            effect: self.clone(),
            runtime: crate::effect::Effect::new(self.clone()),
            prepared: None,
            skipped: None,
            player: ctx.iteration.iterated_player,
        }))
    }
}

impl EffectExecutor for MoveToZoneEffect {
    fn supports_replacement_draw_continuation(&self) -> bool {
        true
    }

    fn prepare_replacement_draw_continuation(
        &self,
        game: &mut GameState,
        ctx: &mut ExecutionContext,
    ) -> Result<crate::effects::SimultaneousEffectCommit, ExecutionError> {
        self.prepare_replacement_draw_continuation_with_outputs(game, ctx)
            .map(crate::effects::SimultaneousEffectCommit::into_aggregate)
    }
    fn prepare_replacement_draw_continuation_with_outputs(
        &self,
        game: &mut GameState,
        ctx: &mut ExecutionContext,
    ) -> Result<
        crate::effects::SimultaneousEffectCommit<crate::effects::CompletedEffectOutputs>,
        ExecutionError,
    > {
        self.prepare_move_instruction_with_outputs(game, ctx, true, None)
    }
    #[crate::effects::project_effect_outcome]
    fn execute_with_outputs(
        &self,
        game: &mut GameState,
        ctx: &mut ExecutionContext,
    ) -> Result<crate::effects::CompletedEffectOutputs, ExecutionError> {
        crate::effects::tokens::execute_resource_transaction_with_pending_value(
            game,
            ctx,
            || crate::effects::CompletedEffectOutputs::aggregate_only(EffectOutcome::count(0)),
            |game, ctx| {
                let committed =
                    self.prepare_move_instruction_with_outputs(game, ctx, false, None)?;
                crate::effects::composition::complete_standalone_original_with_outputs(
                    game, ctx, committed,
                )
            },
        )
    }
}

trait SharedLookbackExecute {
    fn prepare_move_instruction_with_outputs(
        &self,
        game: &mut GameState,
        ctx: &mut ExecutionContext,
        replacement_boundary: bool,
        prepared: Option<PreparedMoveSelection>,
    ) -> Result<
        crate::effects::SimultaneousEffectCommit<crate::effects::CompletedEffectOutputs>,
        ExecutionError,
    >;
    fn execute_with_shared_lookback(
        &self,
        game: &mut GameState,
        ctx: &mut ExecutionContext,
        draws: &mut super::ZoneInstructionDraws,
        completed_receipts: &mut Vec<(
            crate::ids::ObjectId,
            PreparedEventOutcome<super::AppliedZoneChange>,
        )>,
        counter_completion: &mut Option<
            crate::effects::SimultaneousEffectCommit<crate::effects::CompletedEffectOutputs>,
        >,
        prepared: Option<PreparedMoveSelection>,
        selection: Option<&mut PreparedMoveSelection>,
    ) -> Result<EffectOutcome, ExecutionError>;
}

impl SharedLookbackExecute for MoveToZoneEffect {
    fn prepare_move_instruction_with_outputs(
        &self,
        game: &mut GameState,
        ctx: &mut ExecutionContext,
        replacement_boundary: bool,
        mut prepared: Option<PreparedMoveSelection>,
    ) -> Result<
        crate::effects::SimultaneousEffectCommit<crate::effects::CompletedEffectOutputs>,
        ExecutionError,
    > {
        if ctx.decision_maker.awaiting_choice() {
            return Ok(crate::effects::SimultaneousEffectCommit::finished(
                crate::effects::CompletedEffectOutputs::aggregate_only(EffectOutcome::count(0)),
            ));
        }
        let mut requires_cost_arrival = false;
        ironsmith_core::tag::TagKeyWalk::for_each_tag_key(&self.target, &mut |tag| {
            requires_cost_arrival |= tag.as_str() == crate::tag::SOURCE_COST_PUBLIC_ARRIVAL_TAG;
        });
        if requires_cost_arrival
            && ctx
                .get_tagged_all(crate::tag::SOURCE_COST_PUBLIC_ARRIVAL_TAG)
                .is_none()
        {
            return Err(ExecutionError::IncompleteEvidence(
                "self-exile cost has no completed public-successor receipt".into(),
            ));
        }
        crate::effects::composition::execute_result_transaction(game, ctx, |game, ctx| {
            if prepared.is_none() {
                let mut proposal = MoveZoneProposal {
                    effect: self.clone(),
                    runtime: crate::effect::Effect::new(self.clone()),
                    prepared: None,
                    skipped: None,
                    player: ctx.iteration.iterated_player,
                };
                crate::effects::SimultaneousEffectProposal::prepare_selection(
                    &mut proposal,
                    game,
                    ctx,
                )?;
                if ctx.decision_maker.awaiting_choice() {
                    return Ok(crate::effects::SimultaneousEffectCommit::finished(
                        crate::effects::CompletedEffectOutputs::aggregate_only(
                            EffectOutcome::count(0),
                        ),
                    ));
                }
                if let Some(skipped) = proposal.skipped.take() {
                    return Ok(crate::effects::SimultaneousEffectCommit::finished(
                        crate::effects::CompletedEffectOutputs::aggregate_only(skipped),
                    ));
                }
                crate::effects::SimultaneousEffectProposal::prepare_original(
                    &mut proposal,
                    game,
                    ctx,
                )?;
                if ctx.decision_maker.awaiting_choice() {
                    return Ok(crate::effects::SimultaneousEffectCommit::finished(
                        crate::effects::CompletedEffectOutputs::aggregate_only(
                            EffectOutcome::count(0),
                        ),
                    ));
                }
                prepared = proposal.prepared;
            }
            // CR 603.10a: objects this instruction moves together share one
            // pre-event look-back, so a leaves-the-battlefield observer moved in
            // the same event sees every other object leave.
            let pinned_lookback = (self.zone != Zone::Battlefield
                && (!self.target.is_single()
                    || crate::effects::target_packets::multiple(ctx,&self.target)
                    || matches!(self.target.base(), ChooseSpec::Tagged(_))))
                && crate::effects::helpers::begin_simultaneous_zone_change_lookback(game);
            let mut draws = prepared
                .as_mut()
                .map(|prepared| std::mem::take(&mut prepared.draws))
                .unwrap_or_default();
            let mut receipts = Vec::new();
            let mut counter_completion = None;
            let multiple = prepared.as_ref().map_or_else(
                || !self.target.is_single() || matches!(self.target.base(), ChooseSpec::Tagged(_))
                    || crate::effects::target_packets::multiple(ctx, &self.target),
                |selection| selection.objects.len() > 1,
            );
            let order = super::GraveyardOrderBatch::begin(game, multiple);
            let outcome = self.execute_with_shared_lookback(
                game,
                ctx,
                &mut draws,
                &mut receipts,
                &mut counter_completion,
                prepared,
                None,
            );
            order.finish(game, ctx.decision_maker, Some(ctx.source), outcome.is_ok());
            crate::effects::helpers::end_simultaneous_zone_change_lookback(game, pinned_lookback);
            let pending = ctx.decision_maker.awaiting_choice();
            // A captured decision cannot turn a genuine typed failure into success.
            let original = outcome?;
            if pending {
                return Ok(crate::effects::SimultaneousEffectCommit::finished(
                    crate::effects::CompletedEffectOutputs::aggregate_only(EffectOutcome::count(0)),
                ));
            }
            let movement = draws.finish(original, receipts, ctx).into_retained();
            let mut committed = if let Some(counters) = counter_completion {
                crate::effects::composition::compose_original_commits_with_fallible_projection_outputs(
                vec![counters, movement],
                Box::new(|mut outcomes| {
                    let original = outcomes.pop().ok_or_else(|| {
                        ExecutionError::InternalError("movement original is missing".into())
                    })?;
                    Ok(EffectOutcome::aggregate_replacement_outcomes(
                        original, outcomes,
                    ))
                }),
            )?
            } else {
                movement
            };
            if replacement_boundary {
                if let Some(mut completion) = committed.completion.take() {
                    completion.freeze(game)?;
                    completion.observe_original(game, ctx, &mut committed.outcome.outcome)?;
                    committed.outcome.synchronize_observations();
                    let mut prepared = completion.prepare_draw_boundary_with_outputs(
                        game,
                        ctx,
                        committed.outcome.outcome.clone(),
                    )?;
                    prepared.outcome.retain_owned_child(committed.outcome);
                    return Ok(prepared);
                }
            }
            Ok(committed)
        })
    }

    fn execute_with_shared_lookback(
        &self,
        game: &mut GameState,
        ctx: &mut ExecutionContext,
        draws: &mut super::ZoneInstructionDraws,
        completed_receipts: &mut Vec<(
            crate::ids::ObjectId,
            PreparedEventOutcome<super::AppliedZoneChange>,
        )>,
        counter_completion: &mut Option<
            crate::effects::SimultaneousEffectCommit<crate::effects::CompletedEffectOutputs>,
        >,
        mut prepared: Option<PreparedMoveSelection>,
        selection: Option<&mut PreparedMoveSelection>,
    ) -> Result<EffectOutcome, ExecutionError> {
        if prepared.is_none() {
            for (tag, _) in &self.tagged_destinations {
                if ctx.get_tagged_all(tag).is_none() {
                    return Err(ExecutionError::IncompleteEvidence(format!(
                        "a grouped movement has no completed capture for {tag}"
                    )));
                }
            }
        }
        let moves_source = matches!(self.target.base(), ChooseSpec::Source);
        if prepared.is_none()
            && moves_source
            && crate::effects::helpers::resolve_source_object_id(game, ctx).is_none()
        {
            return Ok(EffectOutcome::target_invalid());
        }
        // "That player puts one of them back on top of their library": a
        // counted pick out of an earlier collection is made by the player
        // performing the instruction, not by the ability's controller.
        let actor_pick = !self.target.is_target()
            && matches!(
                self.target,
                ChooseSpec::WithCount(..) | ChooseSpec::WithCountValue(..)
            );
        let actor = match (&self.actor_surface, actor_pick) {
            (Some(actor), true) => Some(crate::effects::helpers::resolve_player_filter_as_chooser(
                game, actor, ctx,
            )?),
            _ => None,
        };
        let saved_iterated_player = ctx.iteration.iterated_player;
        if let Some(actor) = actor {
            ctx.iteration.iterated_player = Some(actor);
        }
        let resolved = if let Some(prepared) = &prepared {
            Ok(prepared.objects.clone())
        } else if let (Some(zone), ChooseSpec::Tagged(_)) =
            (self.required_from_zones.first(), self.target.base())
        {
            // A tagged card follows its object into the zone a return names
            // (CR 400.7, 603.6c); a stale incarnation is invalid.
            super::graveyard_return::resolve_graveyard_return_targets(game, ctx, &self.target, *zone)
        } else {
            super::resolve_zone_move_objects(game, ctx, &self.target)
        };
        ctx.iteration.iterated_player = saved_iterated_player;
        let mut object_ids = match resolved {
            Err(ExecutionError::InvalidTarget)
                if !self.required_from_zones.is_empty()
                    && !self.target.is_target()
                    && matches!(self.target.base(), ChooseSpec::Object(_))
                    && ctx.targets.iter().any(|target| {
                        matches!(target, crate::effects::ResolvedTarget::Object(_))
                    }) =>
            {
                return Ok(EffectOutcome::target_invalid());
            }
            Err(ExecutionError::InvalidTarget) if self.target.count().min == 0 => Vec::new(),
            other => other?,
        };
        if ctx.decision_maker.awaiting_choice() {
            return Ok(EffectOutcome::count(0));
        }
        // "Return ... from your graveyard": only objects still in a required
        // zone move (CR 400.7, 608.2b). The returned Aura's host and the
        // returning player are fixed once, before anything moves.
        let mut graveyard_entry = prepared
            .as_ref()
            .map(|prepared| prepared.graveyard_entry.clone())
            .unwrap_or_default();
        let mut graveyard_chosen_memory = Vec::new();
        if !self.required_from_zones.is_empty() {
            if prepared.is_none() {
                object_ids.retain(|id| {
                    game.object(*id)
                        .is_some_and(|object| self.required_from_zones.contains(&object.zone))
                });
                if object_ids.is_empty() {
                    return Ok(EffectOutcome::target_invalid());
                }
            }
            graveyard_chosen_memory = object_ids
                .iter()
                .filter_map(|id| game.object(*id).map(|object| ObjectSnapshot::from_object(object, game)))
                .collect::<Vec<_>>();
            if prepared.is_none() {
                if let Some(as_aura) = &self.as_aura {
                    match super::graveyard_return::choose_aura_attachment_target(game, ctx, as_aura)? {
                        Some(host) => graveyard_entry.aura_host = Some(host),
                        None => return Ok(EffectOutcome::target_invalid()),
                    }
                }
                if let Some(player) = &self.returning_player {
                    graveyard_entry.returning_player = Some(resolve_player_filter(game, player, ctx)?);
                }
            }
        }
        // CR 726.4: after a restart, "then put those cards onto the
        // battlefield" happens once the new game's starting procedure is done.
        if selection.is_none() && ctx.restarted_game && self.zone == Zone::Battlefield {
            let controller = match self.battlefield_controller {
                BattlefieldController::You => Some(ctx.controller),
                BattlefieldController::Owner | BattlefieldController::Preserve => None,
            };
            game.defer_restart_battlefield_entry(
                crate::game_state::PendingRestartBattlefieldEntry {
                    cards: object_ids,
                    controller,
                    enters_tapped: self.enters_tapped,
                },
            );
            return Ok(EffectOutcome::resolved());
        }
        if prepared.is_none()
            && let ChooseSpec::Tagged(tag) = self.target.base()
            && self.target.surface_hints().iter().any(|hint| matches!(hint,
                crate::target::ChooseSpecSurfaceHint::SourceReference(
                    crate::target::SourceReferenceSurface::ThisPermanentType(noun)
                ) if noun.eq_ignore_ascii_case("those cards")))
            && let Some(first) = ctx.get_tagged_all(format!("__joint_choices__{}", tag.as_str()))
        {
            for card in first {
                if game.object(card.object_id).is_some_and(|obj| obj.zone == card.zone)
                    && !object_ids.contains(&card.object_id)
                {
                    object_ids.push(card.object_id);
                }
            }
        }
        // CR 400.7: an object that has left the zone its trigger recorded is
        // a new object. A tagged reference to the triggering object follows
        // the physical card by stable identity, so it must stop at the zone
        // the trigger named — "When this creature dies, put it on the bottom
        // of its owner's library" does nothing once it has left the graveyard.
        if let ChooseSpec::Tagged(tag) = self.target.base()
            && prepared.is_none()
            && ctx.replacement.original_zone_event.is_none()
            && let Some(event) = ctx
                .triggering_event
                .as_ref()
                .and_then(|event| event.downcast::<crate::events::ZoneChangeEvent>())
            && let Some(tagged) = ctx.get_tagged_all(tag).cloned()
        {
            // An object this same resolution exiled is still findable by the
            // rest of the effect (CR 400.7 exception): "exile it and ... . If
            // you do, ... put it back on top of your library."
            let exiled_this_resolution = ctx
                .get_tagged_all(SOURCE_EXILED_TAG)
                .map(|snapshots| {
                    snapshots
                        .iter()
                        .map(|snapshot| snapshot.object_id)
                        .collect::<Vec<_>>()
                })
                .unwrap_or_default();
            object_ids.retain(|id| {
                let Some(object) = game.object(*id) else {
                    return true;
                };
                if exiled_this_resolution.contains(id) {
                    return true;
                }
                let names_triggering_object = tagged
                    .iter()
                    .any(|snapshot| snapshot.stable_id == object.stable_id)
                    && event
                        .snapshots
                        .iter()
                        .any(|snapshot| snapshot.stable_id == object.stable_id);
                if !names_triggering_object {
                    return true;
                }
                // The object the event recorded, still where it recorded it.
                // A card that left and returned is a new object again, even
                // though it is back in the same zone.
                let recorded = if event.result_objects.is_empty() {
                    event.objects.contains(id)
                } else {
                    event.result_objects.contains(id)
                };
                let tagged_arrival = tagged
                    .iter()
                    .any(|snapshot| snapshot.object_id == *id && snapshot.zone == event.to);
                (recorded || tagged_arrival) && object.zone == event.to
            });
        }

        if object_ids.is_empty() {
            // Tagged references are internal results of earlier instructions,
            // not declared targets. If an earlier search/reveal found no
            // object, moving "that card" simply does nothing and later
            // instructions in the same sequence still resolve.
            return if matches!(self.target.base(), ChooseSpec::Tagged(_)) {
                Ok(EffectOutcome::count(0).with_execution_fact(
                    crate::effect::ExecutionFact::OriginalZoneMoveCards(Vec::new()),
                ).with_execution_fact(crate::effect::ExecutionFact::OriginalZoneMoveObjects(Vec::new())))
            } else {
                Ok(EffectOutcome::target_invalid().with_execution_fact(
                    crate::effect::ExecutionFact::OriginalZoneMoveCards(Vec::new()),
                ).with_execution_fact(crate::effect::ExecutionFact::OriginalZoneMoveObjects(Vec::new())))
            };
        }
        // CR 401.4 supplies the owner choice even when the printed instruction
        // does not mention ordering. Only cards that actually arrive participate.
        let owner_orders = matches!(self.library_order, None | Some(LibraryPlacementOrder::Owners));
        let orders_library = self.zone == Zone::Library;
        if let Some(order) = self.library_order.as_ref()
            && !owner_orders
            && prepared.is_none()
            && self.zone == Zone::Library
        {
            let before: std::collections::HashMap<_, _> = object_ids.iter().filter_map(|&id| {
                let snapshot = ObjectSnapshot::from_object_id(game, id)?;
                Some((id, library_visibility(game, ctx, &self.target, &snapshot)))
            }).collect();
            let visibility = before.iter().map(|(&id, entry)| (id, entry)).collect();
            object_ids = order_library_move_objects(game, ctx, object_ids, order, self.to_top, false, &visibility)?;
            if ctx.decision_maker.awaiting_choice() {
                return Ok(EffectOutcome::count(0));
            }
        }
        // CR 509.4: "blocking that creature" names the attacker once for
        // every creature this instruction puts onto the battlefield.
        let blocking_attacker = match &self.enters_blocking {
            Some(spec) if self.zone == Zone::Battlefield => {
                crate::effects::helpers::resolve_objects_for_effect(game, ctx, spec)
                    .ok()
                    .and_then(|ids| ids.first().copied())
            }
            _ => None,
        };
        let attack_player_only = matches!(
            self.attack_target_mode,
            Some(MoveToZoneAttackTargetMode::Player(_))
        );
        // CR 506.3c / 508.4a: a specified defending player who can't be
        // found (e.g. left the game) doesn't cancel the move; the creature
        // just enters without attacking, rather than choosing a new defender.
        let mut attack_player_unavailable = false;
        let configured_attack_player = if let Some(prepared) = &prepared {
            attack_player_unavailable = prepared.attack_player_unavailable;
            prepared.attack_player
        } else if matches!(&self.attack_target_mode,
            Some(MoveToZoneAttackTargetMode::Player(crate::target::PlayerFilter::Defending)))
            && let Some(attack) = ctx.triggering_event.as_ref()
                .and_then(|event| event.downcast::<crate::events::combat::CreatureAttackedEvent>())
            && let crate::triggers::AttackEventTarget::Player(defender) = attack.target
        {
            // "Attacking that opponent" names the player from the
            // declaration even if the original attacker was redirected.
            attack_player_unavailable = !game.player(defender).is_some_and(|p| p.is_in_game());
            (!attack_player_unavailable).then_some(defender)
        } else {
            match &self.attack_target_mode {
                Some(
                    MoveToZoneAttackTargetMode::PlayerOrPlaneswalkerControlledBy(player_filter)
                    | MoveToZoneAttackTargetMode::Player(player_filter),
                ) => match resolve_player_filter(game, player_filter, ctx) {
                    Ok(player)
                        if game.player(player).is_some_and(|player| player.is_in_game()) =>
                    {
                        Some(player)
                    }
                    Ok(_) => {
                        attack_player_unavailable = true;
                        None
                    }
                    Err(_)
                        if crate::effects::combat::specified_attack_player_departed(
                            game,
                            player_filter,
                            ctx,
                        ) =>
                    {
                        attack_player_unavailable = true;
                        None
                    }
                    Err(error) => return Err(error),
                },
                None => None,
            }
        };

        let mut moved_ids = Vec::new();
        let mut affected_ids = Vec::new();
        let mut affected_memory = Vec::new();
        let mut any_prevented = false;
        let mut any_replaced = false;
        let mut any_unchanged = false;
        let mut moved_source_lki = None;
        let mut ordered_library_results = Vec::new();
        let mut battlefield_entries = Vec::new();
        // "... onto the battlefield attached to X" (the attach instruction
        // that follows this move names X).
        let entry_attachment_destinations = if let Some(prepared) = &prepared {
            prepared.attachment_destinations.clone()
        } else if self.zone == Zone::Battlefield {
            ctx.pending_entry_attachment.as_ref().map(|spec|
                crate::effects::permanents::attachment_destinations(game, spec, ctx)
            ).transpose()?
        } else { None };
        // CR 303.4h: a permanent entering as a non-Aura or face down is
        // neither Aura, Equipment nor Fortification, so it enters unattached
        // whatever its card was in the old zone.
        let enters_without_attachment_role = self.enters_as_non_aura || self.enters_face_down;

        if ctx.decision_maker.awaiting_choice() {
            return Ok(EffectOutcome::count(0));
        }
        let pre_event_lookback = match &prepared {
            Some(prepared) => prepared.lookback.clone(),
            None => game.try_trigger_source_lookback_snapshots()?,
        };
        let original_snapshots = match &prepared {
            Some(prepared) => prepared.snapshots.clone(),
            None => object_ids
                .iter()
                .filter_map(|id| {
                    game.object(*id).map(|object| {
                        ObjectSnapshot::try_from_object_with_calculated_characteristics(
                            object, game,
                        )
                        .map(|snapshot| (*id, snapshot))
                    })
                })
                .collect::<Result<std::collections::HashMap<_, _>, ExecutionError>>()?,
        };
        let original_visibility: std::collections::HashMap<_, _> = if orders_library {
            original_snapshots.iter().map(|(&id, snapshot)| {
                (id, library_visibility(game, ctx, &self.target, snapshot))
            }).collect()
        } else { Default::default() };
        let destinations = if let Some(prepared) = &prepared {
            prepared.destinations.clone()
        } else {
            let mut destinations = std::collections::HashMap::new();
            if !self.tagged_destinations.is_empty() {
                for id in &object_ids {
                    let mut matching = self.tagged_destinations.iter().filter(|(tag, _)| {
                        ctx.get_tagged_all(tag)
                            .into_iter()
                            .flatten()
                            .any(|snapshot| snapshot.object_id == *id)
                    });
                    let (_, destination) = matching.next().ok_or_else(|| {
                        ExecutionError::IncompleteEvidence(
                            "a grouped movement object has no captured destination".into(),
                        )
                    })?;
                    if matching.next().is_some() {
                        return Err(ExecutionError::IncompleteEvidence(
                            "a grouped movement object belongs to overlapping destination groups"
                                .into(),
                        ));
                    }
                    destinations.insert(*id, *destination);
                }
            }
            destinations
        };
        // Resolve authored counters while every selected object still exists.
        let mut authored_counters = prepared
            .as_ref()
            .map(|prepared| prepared.counters.clone())
            .unwrap_or_default();
        for id in &object_ids {
            if prepared.is_some() {
                break;
            }
            let Some(stable_id) = game.object(*id).map(|object| object.stable_id) else {
                continue;
            };
            let mut counters =
                resolve_battlefield_entry_counters(game, ctx, *id, &self.enters_with_counters)?;
            // "with the noted number and kind of counters on it": the entry
            // event carries the counters a prior note recorded (CR 614.1c).
            if self.zone == Zone::Battlefield
                && let Some(tag) = &self.enters_with_noted_counters
            {
                counters.extend(crate::effects::counters::noted_entry_counters(
                    ctx, tag, *id, stable_id,
                ));
            }
            authored_counters.insert(*id, counters);
        }
        if let Some(selection) = selection {
            selection.objects = object_ids;
            selection.destinations = destinations;
            selection.snapshots = original_snapshots;
            selection.lookback = pre_event_lookback;
            selection.counters = authored_counters;
            selection.attachment_destinations = entry_attachment_destinations;
            selection.graveyard_entry = graveyard_entry.clone();
            selection.attack_player = configured_attack_player;
            selection.attack_player_unavailable = attack_player_unavailable;
            selection.selected = true;
            return Ok(EffectOutcome::resolved());
        }
        let mut zone_entry_proposals = std::collections::HashMap::new();
        let original_order = object_ids.clone();
        let mut zone_receipts = Vec::new();
        let mut authored_facts = Vec::new();
        let mut attachment_receipts = Vec::new();
        let mut arrival_counter_programs = Vec::new();
        let mut original_arrivals = Vec::new();
        let mut original_object_moves = Vec::new();
        let opened_batch = game.open_simultaneous_action();
        let pinned_lookback = self.zone != Zone::Battlefield
            && crate::effects::helpers::begin_simultaneous_zone_change_lookback(game);
        let mut prepared_moves = Vec::new();
        for index in proposal_indices(game, &object_ids, self.zone) {
            let object_id = object_ids[index];
            let Some(target_lki_before_move) = original_snapshots.get(&object_id).cloned() else {
                continue;
            };
            let from_zone = target_lki_before_move.zone;
            let requested_zone = ctx
                .simultaneous_zone_destination(object_id)
                .unwrap_or_else(|| destinations.get(&object_id).copied().unwrap_or(self.zone));
            // Attachment legality belongs to the prepared entrant: copy,
            // face-down and authored type changes can remove its Aura status.
            let target_lki_before_move =
                original_snapshots.get(&object_id).cloned().ok_or_else(|| {
                    ExecutionError::InternalError(
                        "move proposal has no frozen original snapshot".into(),
                    )
                })?;
            let source_lki_before_move =
                (moves_source && object_id == ctx.source).then(|| target_lki_before_move.clone());
            let additional_effects = ctx.additional_replacement_effects_snapshot();

            if prepared
                .as_ref()
                .is_some_and(|prepared| prepared.entry_ids.contains(&object_id))
            {
                let options = move_entry_options(
                    self,
                    game, ctx, object_id,
                    authored_counters.remove(&object_id).unwrap_or_default(),
                    (!enters_without_attachment_role).then(|| entry_attachment_destinations.clone()).flatten(),
                    &graveyard_entry,
                );
                battlefield_entries.push((
                    object_id,
                    options,
                    target_lki_before_move,
                    source_lki_before_move,
                ));
                continue;
            }

            let mut result = if let Some(prepared) = &mut prepared {
                let Some(proposal) = prepared.zones.remove(&object_id) else {
                    continue;
                };
                proposal
            } else {
                let scope = ReplacementEventContext::with_scope(
                    &game,
                    crate::events::Event::zone_change(
                        object_id,
                        from_zone,
                        requested_zone,
                        ctx.cause.clone(),
                        original_snapshots.get(&object_id).cloned(),
                    )
                    .with_provenance(ctx.provenance),
                    &ctx.replacement,
                );
                let draw_start = draws.draws.0.len();
                let result = prepare_zone_change_proposal_scoped_with_draws(
                    game,
                    object_id,
                    from_zone,
                    requested_zone,
                    ctx.cause.clone(),
                    &mut *ctx.decision_maker,
                    &additional_effects,
                    original_snapshots.get(&object_id).cloned(),
                    Some(&scope),
                    Some(&pre_event_lookback),
                    Some(&mut draws.draws),
                )?;
                draws.record(object_id, draw_start);
                result
            };
            if matches!(&result.original, EventOutcome::Proceed(_))
                && !game
                    .object(object_id)
                    .is_some_and(|object| object.zone == from_zone)
            {
                result.original = EventOutcome::NotApplicable;
            }
            if ctx.decision_maker.awaiting_choice() {
                return Ok(EffectOutcome::count(0));
            }

            prepared_moves.push((
                index,
                object_id,
                from_zone,
                requested_zone,
                target_lki_before_move,
                source_lki_before_move,
                additional_effects,
                result,
            ));
        }
        prepared_moves.sort_unstable_by_key(|item| item.0);
        let mut companion_moves = Vec::new();
        for (
            _,
            object_id,
            from_zone,
            requested_zone,
            target_lki_before_move,
            source_lki_before_move,
            additional_effects,
            result,
        ) in prepared_moves
        {
            let PreparedEventOutcome { original, programs } = result;
            match original {
                EventOutcome::Proceed(PreparedZoneProposal::Battlefield(mut proposal)) => {
                    proposal.prepend_programs(programs);
                    let options = move_entry_options(
                        self,
                        game, ctx, object_id,
                        authored_counters.remove(&object_id).unwrap_or_default(),
                        (!enters_without_attachment_role).then(|| entry_attachment_destinations.clone()).flatten(),
                        &graveyard_entry,
                    );
                    zone_entry_proposals.insert(object_id, proposal);
                    battlefield_entries.push((
                        object_id,
                        options,
                        target_lki_before_move,
                        source_lki_before_move,
                    ));
                }
                original => companion_moves.push((
                    object_id,
                    from_zone,
                    requested_zone,
                    target_lki_before_move,
                    source_lki_before_move,
                    additional_effects,
                    PreparedEventOutcome { original, programs },
                )),
            }
        }
        let entry_requests = battlefield_entries
            .iter()
            .map(|(object, options, _, _)| (*object, options.clone()))
            .collect();
        let companions = |game: &mut GameState, ctx: &mut ExecutionContext| {
            for (
                object_id,
                from_zone,
                requested_zone,
                target_lki_before_move,
                source_lki_before_move,
                additional_effects,
                result,
            ) in companion_moves
            {
                let PreparedEventOutcome {
                    original: result,
                    mut programs,
                } = result;
                draws.commit_pending_replacement(game, object_id, &mut *ctx.decision_maker)?;
                if ctx.decision_maker.awaiting_choice() {
                    return Ok(());
                }
                match result {
                    EventOutcome::Prevented => {
                        any_prevented = true;
                        zone_receipts.push((
                            object_id,
                            PreparedEventOutcome {
                                original: EventOutcome::Prevented,
                                programs,
                            },
                        ));
                        continue;
                    }
                    EventOutcome::Proceed(PreparedZoneProposal::Battlefield(_)) => {
                        return Err(ExecutionError::InternalError(
                            "entry proposal escaped its movement owner".into(),
                        ));
                    }
                    EventOutcome::Proceed(PreparedZoneProposal::Ready(prepared)) => {
                        let replacement_context = prepared.context.clone();
                        let committed = super::commit_zone_change_proposal_with_outputs(
                            game,
                            object_id,
                            PreparedEventOutcome {
                                original: EventOutcome::Proceed(prepared),
                                programs,
                            },
                            &mut *ctx.decision_maker,
                        )?;
                        if ctx.decision_maker.awaiting_choice() {
                            return Ok(());
                        }
                        let committed = draws.retain_committed_zone_receipt(committed);
                        programs = committed.programs;
                        let mut result = match committed.original {
                            EventOutcome::Proceed(change) => change,
                            EventOutcome::Prevented => {
                                any_prevented = true;
                                zone_receipts.push((
                                    object_id,
                                    PreparedEventOutcome {
                                        original: EventOutcome::Prevented,
                                        programs,
                                    },
                                ));
                                continue;
                            }
                            EventOutcome::NotApplicable => {
                                any_unchanged = true;
                                affected_ids.push(object_id);
                                affected_memory.push(Clone::clone(&target_lki_before_move));
                                zone_receipts.push((
                                    object_id,
                                    PreparedEventOutcome {
                                        original: EventOutcome::NotApplicable,
                                        programs,
                                    },
                                ));
                                continue;
                            }
                            EventOutcome::Replaced => {
                                any_replaced = true;
                                if let Some(change) = take_recorded_zone_change(game, object_id) {
                                    game.record_zone_change_results(
                                        object_id,
                                        change.new_object_ids.clone(),
                                    );
                                    if orders_library && !owner_orders && change.final_zone == Zone::Library {
                                        ordered_library_results
                                            .extend(change.new_object_ids.iter().copied());
                                    }
                                    affected_ids.extend(change.new_object_ids);
                                }
                                affected_memory.push(Clone::clone(&target_lki_before_move));
                                zone_receipts.push((
                                    object_id,
                                    PreparedEventOutcome {
                                        original: EventOutcome::Replaced,
                                        programs,
                                    },
                                ));
                                continue;
                            }
                        };
                        let final_zone = result.final_zone;
                        for &id in &result.new_object_ids {
                            if let Some(arriving) = game.object(id) {
                                let arrival = ObjectSnapshot::try_from_object_with_calculated_characteristics(arriving, game)?;
                                original_object_moves.push((target_lki_before_move.clone(), requested_zone, arrival.clone()));
                                if arriving.kind == crate::object::ObjectKind::Card { original_arrivals.push(arrival); }
                            }
                        }
                        {
                            for &id in &result.new_object_ids {
                                let arriving = game.object(id).ok_or_else(|| {
                                    ExecutionError::InternalError(
                                        "hand arrival disappeared before result capture".into(),
                                    )
                                })?;
                                let snapshot = ObjectSnapshot::from_object(arriving, game);
                                // A composite can split across destinations; its summary
                                // final_zone does not describe every physical component.
                                if arriving.zone == Zone::Hand
                                    && arriving.kind == crate::object::ObjectKind::Card
                                {
                                    let memory = Clone::clone(&snapshot);
                                    authored_facts.push(
                                        crate::effect::ExecutionFact::CardsPutIntoHand {
                                            player: arriving.owner,
                                            cards: vec![memory],
                                        },
                                    );
                                }
                            }
                        }
                        // Retain the exact arrival identities for enclosing replacement owners.
                        game.record_zone_change_results(object_id, result.new_object_ids.clone());
                        if !result.new_object_ids.is_empty() {
                            ctx.refresh_target_snapshot(target_lki_before_move.clone());
                            affected_memory.push(Clone::clone(&target_lki_before_move));
                            if let Some(snapshot) = source_lki_before_move.clone() {
                                moved_source_lki = Some(snapshot);
                            }
                        }
                        if !result.new_object_ids.is_empty() {
                            // Counters authored as part of the move ("Exile this
                            // with three time counters on it") belong to the object
                            // that arrives, not the one that left.
                            let arriving_counters =
                                authored_counters.remove(&object_id).unwrap_or_default();
                            for &new_id in &result.new_object_ids {
                                if !arriving_counters.is_empty() {
                                    let parent =
                                        crate::effects::ExecutionContextCheckpoint::capture(ctx);
                                    ctx.source_snapshot = source_lki_before_move
                                        .clone()
                                        .or_else(|| ctx.source_snapshot.clone());
                                    replacement_context.apply_to(ctx);
                                    ctx.replacement.additional_replacement_effects =
                                        additional_effects.clone();
                                    for &(counter_type, amount) in &arriving_counters {
                                        let event = crate::events::Event::put_counters(
                                            new_id,
                                            counter_type,
                                            amount,
                                            ctx.cause.clone(),
                                        )
                                        .with_provenance(ctx.provenance);
                                        arrival_counter_programs.push((
                                            crate::effects::ExecutionContextCheckpoint::capture(
                                                ctx,
                                            ),
                                            event,
                                        ));
                                    }
                                    parent.restore(ctx);
                                }
                                if requested_zone == Zone::Exile && final_zone == Zone::Exile {
                                    if let Some(owner) = &ctx.linked_exile_owner {
                                        game.add_linked_exile_pair_member(owner.clone(), new_id);
                                    }
                                    game.add_exiled_with_source_link(ctx.source, new_id);
                                    if let Some(object) = game.object(new_id) {
                                        ctx.tag_source_exiled_result(ObjectSnapshot::from_object(
                                            object, game,
                                        ));
                                    }
                                }
                                // Each resulting card's own zone decides (a meld
                                // commander component may go to the command zone
                                // while its partner goes to the library).
                                if self.zone == Zone::Library && final_zone == Zone::Library {
                                    game.record_simultaneous_library_placement(new_id, if self.to_top { crate::effects::cards::LibraryCardPosition::Top } else { crate::effects::cards::LibraryCardPosition::Bottom });
                                }
                                if !self.to_top
                                    && let Some(owner) = game
                                        .object(new_id)
                                        .filter(|obj| obj.zone == Zone::Library)
                                        .map(|obj| obj.owner)
                                {
                                    crate::effects::cards::position_library_card(
                                        game,
                                        owner,
                                        new_id,
                                        crate::effects::cards::LibraryCardPosition::Bottom,
                                        "card put on bottom of library",
                                    );
                                }
                            }
                            if final_zone == Zone::Library && from_zone == Zone::Battlefield {
                                if !orders_library || !owner_orders {
                                    maybe_prompt_for_split_result_order(
                                        game,
                                        &mut ctx.decision_maker,
                                        final_zone,
                                        &ctx.cause,
                                        &mut result,
                                    );
                                }
                                if ctx.decision_maker.awaiting_choice() {
                                    return Ok(());
                                }
                                game.record_zone_change_results(
                                    object_id,
                                    result.new_object_ids.clone(),
                                );
                            }
                            affected_ids.extend(result.new_object_ids.iter().copied());
                            if orders_library && final_zone == Zone::Library {
                                ordered_library_results
                                    .extend(result.new_object_ids.iter().copied());
                            }
                            moved_ids.extend(result.new_object_ids.iter().copied());
                            zone_receipts.push((
                                object_id,
                                PreparedEventOutcome {
                                    original: EventOutcome::Proceed(result),
                                    programs,
                                },
                            ));
                            continue;
                        }
                        zone_receipts.push((
                            object_id,
                            PreparedEventOutcome {
                                original: EventOutcome::NotApplicable,
                                programs,
                            },
                        ));
                        continue;
                    }
                    EventOutcome::Replaced => {
                        any_replaced = true;
                        if let Some(result) = take_recorded_zone_change(game, object_id) {
                            game.record_zone_change_results(
                                object_id,
                                result.new_object_ids.clone(),
                            );
                            if orders_library && !owner_orders && result.final_zone == Zone::Library {
                                ordered_library_results
                                    .extend(result.new_object_ids.iter().copied());
                            }
                            affected_ids.extend(result.new_object_ids);
                        }
                        affected_memory.push(Clone::clone(&target_lki_before_move));
                        zone_receipts.push((
                            object_id,
                            PreparedEventOutcome {
                                original: EventOutcome::Replaced,
                                programs,
                            },
                        ));
                    }
                    EventOutcome::NotApplicable => {
                        if game
                            .object(object_id)
                            .is_some_and(|object| object.zone == from_zone)
                        {
                            any_unchanged = true;
                            affected_ids.push(object_id);
                            affected_memory.push(Clone::clone(&target_lki_before_move));
                        }
                        // Positioning a card within its current library preserves
                        // object identity and does not count as a zone movement.
                        if self.zone == Zone::Library
                            && from_zone == Zone::Library
                            && game
                                .object(object_id)
                                .is_some_and(|object| object.zone == Zone::Library)
                        {
                            ordered_library_results.push(object_id);
                        }
                        zone_receipts.push((
                            object_id,
                            PreparedEventOutcome {
                                original: EventOutcome::NotApplicable,
                                programs,
                            },
                        ));
                        continue;
                    }
                }
            }

            Ok(())
        };
        let completed = if let Some(prepared) = &mut prepared {
            if let Some(batch) = prepared.entry_batch.take() {
                batch.commit_with_companions(game, ctx, companions)?
            } else {
                companions(game, ctx)?;
                Some((Vec::new(), ()))
            }
        } else {
            move_to_battlefield_batch_with_companions(
                game,
                ctx,
                entry_requests,
                zone_entry_proposals,
                companions,
            )?
        };
        let Some((entry_outcomes, ())) = completed else {
            return if ctx.decision_maker.awaiting_choice() {
                Ok(EffectOutcome::count(0))
            } else {
                Err(ExecutionError::InternalError(
                    "movement entry batch did not complete or suspend".into(),
                ))
            };
        };
        if !battlefield_entries.is_empty() {
            if entry_outcomes.len() != battlefield_entries.len() {
                return Err(ExecutionError::InternalError(
                    "move entry batch lost an original receipt".into(),
                ));
            }
            for ((object_id, _, target_lki_before_move, source_lki_before_move), receipt) in
                battlefield_entries.into_iter().zip(entry_outcomes)
            {
                let entry_outcome = receipt.outcome.clone();
                if let (Some(choice), BattlefieldEntryOutcome::Moved(entered_object)) =
                    (receipt.entry_attachment, &entry_outcome)
                {
                    attachment_receipts.push(crate::effect::EntryAttachmentReceipt {
                        original_object: object_id, entered_object: *entered_object,
                        choice, provenance: ctx.provenance,
                    });
                }
                let (receipt_object, zone_receipt) = draws.retain_entry_receipt(receipt);
                if receipt_object != object_id {
                    return Err(ExecutionError::InternalError(
                        "move entry receipt changed original identity".into(),
                    ));
                }
                if matches!(&zone_receipt.original, EventOutcome::Replaced) {
                    any_replaced = true;
                }
                if let EventOutcome::Proceed(change) = &zone_receipt.original {
                    for &id in &change.new_object_ids {
                        if let Some(arriving) = game.object(id)
                            && arriving.zone == change.final_zone
                        {
                            let arrival = ObjectSnapshot::from_object(arriving, game);
                            original_object_moves.push((target_lki_before_move.clone(), Zone::Battlefield, arrival.clone()));
                            if arriving.kind == crate::object::ObjectKind::Card { original_arrivals.push(arrival); }
                        }
                    }
                }
                match entry_outcome {
                    BattlefieldEntryOutcome::Moved(new_id) => {
                        // References captured before this move belong to the
                        // resulting permanent, not the ability's old source.
                        let retained = self.retained_reference_tags.iter().filter_map(|tag|
                            ctx.get_tagged_all(tag).cloned().map(|snapshots| (tag.clone(), snapshots))
                        ).collect::<Vec<_>>();
                        if let Some(object) = game.object_mut(new_id) {
                            for (tag, snapshots) in retained { object.cast_tagged_objects.insert(tag, snapshots); }
                        }
                        // CR 506.3a/b/f, 508.4: only a creature controlled by
                        // an attacking player, during combat, becomes attacking.
                        if self.enters_attacking
                            && !attack_player_unavailable
                            && crate::effects::combat::can_enter_attacking(game, new_id)
                        {
                            let target = if let Some(attack_player) = configured_attack_player {
                                // CR 508.4: "attacking that opponent" names the
                                // player, never their planeswalkers or battles.
                                let targets = if attack_player_only {
                                    attack_targets_for_player(game, attack_player)
                                        .into_iter()
                                        .filter(|target| matches!(target, AttackTarget::Player(_)))
                                        .collect::<Vec<_>>()
                                } else {
                                    attack_targets_for_player(game, attack_player)
                                };
                                if targets.is_empty() {
                                    None
                                } else {
                                    choose_attack_target_for_player(
                                        game,
                                        ctx,
                                        attack_player,
                                        &targets,
                                    )
                                }
                            } else {
                                crate::effects::combat::choose_enters_attacking_target(
                                    game, ctx, new_id,
                                )
                            };
                            if ctx.decision_maker.awaiting_choice() {
                                return Ok(EffectOutcome::count(0));
                            }
                            if let Some(target) = target {
                                game.add_entering_attacker(new_id, target);
                            }
                        }
                        if let Some(attacker) = blocking_attacker
                            && game.current_is_creature(new_id)
                        {
                            crate::effects::combat::add_blocker_after_declaration(
                                game, new_id, attacker, true,
                            );
                        }
                        ctx.refresh_target_snapshot(target_lki_before_move.clone());
                        affected_memory.push(Clone::clone(&target_lki_before_move));
                        if let Some(snapshot) = source_lki_before_move {
                            moved_source_lki = Some(snapshot);
                        }
                        affected_ids.push(new_id);
                        moved_ids.push(new_id);
                    }
                    BattlefieldEntryOutcome::Redirected(receipt) => {
                        ctx.refresh_target_snapshot(target_lki_before_move.clone());
                        affected_memory.push(Clone::clone(&target_lki_before_move));
                        if let Some(snapshot) = source_lki_before_move {
                            moved_source_lki = Some(snapshot);
                        }
                        affected_ids.extend(receipt.new_object_ids.iter().copied());
                        moved_ids.extend(receipt.new_object_ids);
                    }
                    BattlefieldEntryOutcome::Prevented => {
                        if self.enters_face_down
                            && let Some(card) = game.object_mut(object_id)
                        {
                            card.end_face_down_cast_overlay();
                        }
                        if !matches!(&zone_receipt.original, EventOutcome::Replaced) {
                            any_prevented = true;
                        }
                    }
                }
                zone_receipts.push((object_id, zone_receipt));
            }
        }

        let mut arrival_visibility = std::collections::HashMap::new();
        for (id, receipt) in &zone_receipts {
            if let Some(visibility) = original_visibility.get(id) {
                arrival_visibility.insert(*id, visibility);
                if let EventOutcome::Proceed(result) = &receipt.original {
                    for new_id in &result.new_object_ids {
                        arrival_visibility.insert(*new_id, visibility);
                    }
                }
            }
        }
        if owner_orders && orders_library {
            ordered_library_results.retain(|id| game.object(*id).is_some_and(|o| {
                o.zone == Zone::Library && o.kind == crate::object::ObjectKind::Card
            }));
            ordered_library_results = order_library_move_objects(
                game, ctx, ordered_library_results, &LibraryPlacementOrder::Owners, self.to_top,
                self.library_order.is_none(), &arrival_visibility,
            )?;
            if ctx.decision_maker.awaiting_choice() {
                crate::effects::helpers::end_simultaneous_zone_change_lookback(game, pinned_lookback);
                game.close_simultaneous_action(opened_batch);
                return Ok(EffectOutcome::count(0));
            }
        }
        if !ordered_library_results.is_empty() {
            apply_library_placement_order(game, &ordered_library_results, self.to_top);
        }

        if owner_orders && orders_library {
            for (id, receipt) in &mut zone_receipts {
                if let EventOutcome::Proceed(result) = &mut receipt.original {
                    super::record_library_component_order(game, *id, result, &mut moved_ids);
                }
            }
        }

        if (moves_source || self.transfer_exiled_with_source_links)
            && let Some(new_source_id) = moved_ids.first().copied()
        {
            let old_source_id = ctx.source;
            if self.transfer_exiled_with_source_links {
                if let Some(captured) = ctx.get_tagged_all(crate::tag::SOURCE_EXILED_THIS_RESOLUTION_TAG) {
                    let objects = captured.iter().filter_map(|snapshot| {
                        game.object(snapshot.object_id).filter(|object| object.zone == Zone::Exile)
                            .map(|object| object.id)
                    }).collect::<Vec<_>>();
                    game.transfer_captured_exiled_with_source_links(old_source_id, new_source_id, &objects);
                } else {
                    game.transfer_exiled_with_source_links(old_source_id, new_source_id);
                }
            }
            ctx.source = new_source_id;
        }
        if let Some(snapshot) = moved_source_lki {
            ctx.refresh_source_snapshot(snapshot);
        }
        if self.zone == Zone::Library {
            let chooser = match &self.library_order {
                Some(LibraryPlacementOrder::ChosenBy(filter)) =>
                    Some(crate::effects::helpers::resolve_player_filter_as_chooser(game, filter, ctx)?),
                _ => None,
            };
            let mut arrivals = std::collections::BTreeMap::<PlayerId, Vec<_>>::new();
            for id in moved_ids.iter().chain(&ordered_library_results) {
                if let Some(object) = game.object(*id).filter(|o| {
                    o.zone == Zone::Library && o.kind == crate::object::ObjectKind::Card
                }) {
                    let group = arrivals.entry(object.owner).or_default();
                    if !group.contains(id) { group.push(*id); }
                }
            }
            for (owner, ids) in arrivals {
                let orderer = chooser.or((owner_orders && ids.len() > 1).then_some(owner));
                for viewer in game.players.iter().map(|p| p.id).collect::<Vec<_>>() {
                    let unordered = matches!(self.library_order, Some(LibraryPlacementOrder::Random))
                        || orderer.is_some_and(|player| player != viewer);
                    let known = ids.iter().copied().filter(|id|
                        arrival_visibility.get(id).is_some_and(|v| v.viewers.contains(&viewer))).collect::<Vec<_>>();
                    game.remember_known_library_group(viewer, owner, &ids, &known, unordered);
                }
            }
        }

        if self.remember_as_chosen_object && let [chosen] = moved_ids.as_slice()
            && let Some(object) = game.object(*chosen) && object.zone == self.zone
        {
            let snapshot = crate::snapshot::ObjectSnapshot::try_from_object_with_calculated_characteristics(object, game)?;
            game.set_chosen_object(ctx.source, snapshot);
        }
        let mut original = (|| -> EffectOutcome {
            if !moved_ids.is_empty() {
                let mut outcome =
                    EffectOutcome::with_objects(moved_ids).with_affected_objects(affected_ids);
                if !affected_memory.is_empty() {
                    outcome = outcome.with_affected_object_memory(affected_memory);
                }
                if !graveyard_chosen_memory.is_empty() {
                    outcome = outcome.with_chosen_object_memory(graveyard_chosen_memory.clone());
                }
                return outcome;
            }
            if any_prevented {
                return EffectOutcome::prevented();
            }
            if any_replaced {
                let mut outcome = EffectOutcome::replaced().with_affected_objects(affected_ids);
                if !affected_memory.is_empty() {
                    outcome = outcome.with_affected_object_memory(affected_memory);
                }
                return outcome;
            }
            if any_unchanged {
                return EffectOutcome::count(0)
                    .with_affected_objects(affected_ids)
                    .with_affected_object_memory(affected_memory);
            }
            EffectOutcome::target_invalid()
        })();
        if ctx.pending_entry_attachment.is_some() {
            original.execution_facts.push(crate::effect::ExecutionFact::EntryAttachments(attachment_receipts));
        }
        original.execution_facts.append(&mut authored_facts);
        original.execution_facts.push(crate::effect::ExecutionFact::OriginalZoneMoveObjects(original_object_moves));
        original
            .execution_facts
            .push(crate::effect::ExecutionFact::OriginalZoneMoveCards(
                original_arrivals,
            ));
        // All original moves and authored work are complete. Keep replacement
        // programs in the original object order across ordinary and entry paths.
        zone_receipts.sort_by_key(|(object, _)| {
            original_order
                .iter()
                .position(|id| id == object)
                .unwrap_or(usize::MAX)
        });
        // These counter requests are part of the same original instruction.
        // Keep the movement group closed to observation until every counter
        // original has committed, including any non-draw Instead prefixes.
        let counters =
            crate::effects::counters::commit_scoped_counter_placement_originals_with_outputs(
                game,
                ctx,
                arrival_counter_programs,
            );
        crate::effects::helpers::end_simultaneous_zone_change_lookback(game, pinned_lookback);
        game.close_simultaneous_action(opened_batch);
        let counters = counters?;
        if ctx.decision_maker.awaiting_choice() {
            return Ok(EffectOutcome::count(0));
        }
        *counter_completion = Some(counters);
        *completed_receipts = zone_receipts;
        Ok(original)
    }
}

impl CostExecutableEffect for MoveToZoneEffect {
    fn validate_payment_outcome(&self, outcome: &EffectOutcome) -> Result<(), CostValidationError> {
        let moved = outcome
            .affected_objects()
            .map_or(0, |affected| affected.len());
        // A tagged collection or "all" set is moved whole; an empty set (an
        // empty pile, CR 700.3d) is a legal zero-object move.
        if matches!(self.target.base(), ChooseSpec::Tagged(_) | ChooseSpec::All(_)) {
            return Ok(());
        }
        let count = self.target.count();
        let fixed_required = count.max.filter(|max| *max == count.min).map(|_| count.min);
        if let Some(required) = fixed_required
            && moved < required
        {
            return Err(CostValidationError::Other(format!(
                "move-to-zone cost moved {moved} objects, required {required}"
            )));
        }
        Ok(())
    }

    fn can_execute_as_cost(
        &self,
        game: &GameState,
        source: crate::ids::ObjectId,
        controller: crate::ids::PlayerId,
    ) -> Result<(), CostValidationError> {
        if matches!(self.target.base(), ChooseSpec::Source) {
            if game.object(source).is_none()
                || game.is_phased_out(source)
                || game.zone_move_is_prohibited(source, self.zone)
            {
                return Err(CostValidationError::NotEnoughObjects);
            }
            return Ok(());
        }

        if let Some((filter, count)) = fixed_cost_filter(self) {
            let matching = matching_cost_candidate_count(game, filter, source, controller, self.zone);
            if matching >= count {
                return Ok(());
            }
            return Err(CostValidationError::NotEnoughCards);
        }

        Err(CostValidationError::Other(
            "unsupported move-to-zone cost".to_string(),
        ))
    }
}
#[cfg(test)]
mod tests {
    use crate::effects::TargetingCapability as _;
    use super::*;
    use crate::card::CardBuilder;
    use crate::combat_state::{AttackTarget, AttackerInfo, CombatState};
    use crate::effect::Effect;
    use crate::effects::ExecutionContext;
    use crate::events::zones::matchers::WouldGoToGraveyardMatcher;
    use crate::ids::{CardId, PlayerId};
    use crate::mana::{ManaCost, ManaSymbol};
    use crate::object::{CounterType, Object};
    use crate::replacement::{ReplacementAction, ReplacementEffect};
    use crate::types::CardType;

    fn setup_game() -> GameState {
        crate::tests::test_helpers::setup_two_player_game()
    }

    #[test]
    fn grouped_moves_distinguish_missing_captures_from_completed_empty_piles() {
        for empty in [false, true] {
            for present in 0..4 {
                let mut game = setup_game();
                let alice = PlayerId::from_index(0);
                let source = create_creature(&mut game, alice);
                let card = (!empty).then(|| create_named_creature_in_zone(&mut game, alice, "Captured", Zone::Library));
                let mut union = ObjectFilter::default().in_zone(Zone::Library);
                union.any_of = vec![ObjectFilter::exact_tagged("hand_pile"), ObjectFilter::exact_tagged("grave_pile")];
                let mut moved = MoveToZoneEffect::new(ChooseSpec::All(union), Zone::Graveyard, false);
                moved.tagged_destinations = vec![("hand_pile".into(), Zone::Hand), ("grave_pile".into(), Zone::Graveyard)];
                let id = crate::effect::EffectId(703);
                let program = Effect::new(crate::effects::SequenceEffect::new(vec![
                    Effect::gain_life(4),
                    Effect::with_id(id.0, Effect::new(moved)),
                    Effect::put_counters(CounterType::PlusOnePlusOne, 1, ChooseSpec::Source),
                    Effect::if_then(id, crate::effect::EffectPredicate::DidNotHappen, vec![Effect::gain_life(10)]),
                ]));
                let mut ctx = ExecutionContext::new_default(source, alice);
                if present & 1 != 0 {
                    let memories = card.into_iter().map(|card| ObjectSnapshot::from_object(game.object(card).unwrap(), &game)).collect();
                    ctx.set_tagged_objects("hand_pile", memories);
                }
                if present & 2 != 0 { ctx.set_tagged_objects("grave_pile", Vec::new()); }
                let result = crate::effects::execute_effect(&mut game, &program, &mut ctx);
                if present != 3 {
                    assert!(matches!(result, Err(ExecutionError::IncompleteEvidence(_))));
                    assert_eq!(game.player(alice).unwrap().life, 20, "the successful prefix rolls back");
                    assert_eq!(game.counter_count(source, CounterType::PlusOnePlusOne), 0);
                    assert!(ctx.get_outcome(id).is_none());
                    if let Some(card) = card { assert_eq!(game.object(card).unwrap().zone, Zone::Library); }
                } else {
                    result.unwrap();
                    assert_eq!(game.counter_count(source, CounterType::PlusOnePlusOne), 1);
                    assert_eq!(game.player(alice).unwrap().life, if empty { 34 } else { 24 });
                    let outcome = ctx.get_outcome(id).unwrap().instruction_result();
                    assert!(outcome.execution_facts.iter().any(|fact| matches!(fact,
                        crate::effect::ExecutionFact::OriginalZoneMoveCards(cards) if cards.len() == usize::from(!empty))));
                }
            }
        }
    }

    fn create_creature(game: &mut GameState, owner: PlayerId) -> crate::ids::ObjectId {
        let id = game.new_object_id();
        let card = CardBuilder::new(CardId::from_raw(id.0 as u32), "Move Probe")
            .mana_cost(ManaCost::from_pips(vec![
                vec![ManaSymbol::Generic(1)],
                vec![ManaSymbol::Green],
            ]))
            .card_types(vec![CardType::Creature])
            .build();
        game.add_object(Object::from_card(id, &card, owner, Zone::Battlefield));
        id
    }

    fn create_named_creature_in_zone(
        game: &mut GameState,
        owner: PlayerId,
        name: &str,
        zone: Zone,
    ) -> crate::ids::ObjectId {
        let id = game.new_object_id();
        let card = CardBuilder::new(CardId::from_raw(id.0 as u32), name)
            .mana_cost(ManaCost::from_pips(vec![
                vec![ManaSymbol::Generic(1)],
                vec![ManaSymbol::White],
            ]))
            .card_types(vec![CardType::Creature])
            .build();
        game.add_object(Object::from_card(id, &card, owner, zone));
        id
    }

    struct ChooseLastOptionDecisionMaker;

    impl crate::decision::DecisionMaker for ChooseLastOptionDecisionMaker {
        fn decide_options(
            &mut self,
            _game: &GameState,
            ctx: &crate::decisions::context::SelectOptionsContext,
        ) -> Vec<usize> {
            ctx.options
                .iter()
                .filter(|option| option.legal)
                .next_back()
                .map(|option| vec![option.index])
                .unwrap_or_default()
        }
    }

    #[test]
    fn paladin_elizabeth_taggerdy_move_enters_tapped_and_attacking_chosen_defender() {
        let mut game = GameState::new(
            vec!["Alice".to_string(), "Bob".to_string(), "Cara".to_string()],
            20,
        );
        let alice = PlayerId::from_index(0);
        let bob = PlayerId::from_index(1);
        let cara = PlayerId::from_index(2);
        let paladin = create_named_creature_in_zone(
            &mut game,
            alice,
            "Paladin Elizabeth Taggerdy",
            Zone::Battlefield,
        );
        let other_attacker =
            create_named_creature_in_zone(&mut game, alice, "Wasteland Raider", Zone::Battlefield);
        let vault_dweller =
            create_named_creature_in_zone(&mut game, alice, "Vault Dweller", Zone::Hand);
        game.combat = Some(CombatState {
            attackers: vec![
                AttackerInfo {
                    creature: paladin,
                    target: AttackTarget::Player(bob),
                },
                AttackerInfo {
                    creature: other_attacker,
                    target: AttackTarget::Player(cara),
                },
            ],
            ..CombatState::default()
        });
        game.turn.phase = crate::game_state::Phase::Combat;

        let mut decision_maker = ChooseLastOptionDecisionMaker;
        let mut ctx = ExecutionContext::new(paladin, alice, &mut decision_maker);
        let outcome = MoveToZoneEffect::new(
            ChooseSpec::SpecificObject(vault_dweller),
            Zone::Battlefield,
            false,
        )
        .tapped()
        .attacking()
        .execute(&mut game, &mut ctx)
        .expect("Paladin Elizabeth Taggerdy move should resolve");

        let moved = outcome
            .affected_objects()
            .and_then(|ids| ids.first().copied())
            .or_else(|| match outcome.value {
                crate::effect::OutcomeValue::Objects(ref ids) => ids.first().copied(),
                _ => None,
            })
            .expect("moved creature id should be reported");
        assert!(game.battlefield.contains(&moved));
        assert!(game.is_tapped(moved), "moved creature should enter tapped");
        let combat = game.combat.as_ref().expect("combat should remain active");
        let moved_attacker = combat
            .attackers
            .iter()
            .find(|info| info.creature == moved)
            .expect("moved creature should enter attacking");
        assert_eq!(moved_attacker.target, AttackTarget::Player(cara));
    }

    #[test]
    fn paladin_elizabeth_taggerdy_move_without_active_combat_does_not_attack() {
        let mut game = setup_game();
        let alice = PlayerId::from_index(0);
        let paladin = create_named_creature_in_zone(
            &mut game,
            alice,
            "Paladin Elizabeth Taggerdy",
            Zone::Battlefield,
        );
        let vault_dweller =
            create_named_creature_in_zone(&mut game, alice, "Vault Dweller", Zone::Hand);

        let mut ctx = ExecutionContext::new_default(paladin, alice);
        let outcome = MoveToZoneEffect::new(
            ChooseSpec::SpecificObject(vault_dweller),
            Zone::Battlefield,
            false,
        )
        .tapped()
        .attacking()
        .execute(&mut game, &mut ctx)
        .expect("Paladin Elizabeth Taggerdy move should resolve outside combat");

        let moved = match outcome.value {
            crate::effect::OutcomeValue::Objects(ids) => ids[0],
            _ => panic!("expected moved object id"),
        };
        assert!(game.battlefield.contains(&moved));
        assert!(
            game.is_tapped(moved),
            "moved creature should still enter tapped"
        );
        assert!(
            game.combat.is_none(),
            "no attacker should be added without combat"
        );
    }

    #[test]
    fn battlefield_move_records_exact_source_relative_object_identity() {
        let mut game = setup_game();
        let alice = PlayerId::from_index(0);
        let source =
            create_named_creature_in_zone(&mut game, alice, "Linked Source", Zone::Battlefield);
        let other_source =
            create_named_creature_in_zone(&mut game, alice, "Other Source", Zone::Battlefield);
        let card = create_named_creature_in_zone(&mut game, alice, "Linked Card", Zone::Hand);

        let mut source_ctx = ExecutionContext::new_default(source, alice);
        let moved =
            MoveToZoneEffect::new(ChooseSpec::SpecificObject(card), Zone::Battlefield, false)
                .execute(&mut game, &mut source_ctx)
                .expect("source move should resolve")
                .affected_objects()
                .and_then(|objects| objects.first().copied())
                .expect("battlefield move should report the new identity");

        let mut linked_filter = ObjectFilter::creature().in_zone(Zone::Battlefield);
        linked_filter.put_onto_battlefield_with_source = true;
        let filter_ctx = source_ctx.filter_context(&game);
        assert!(linked_filter.matches(
            game.object(moved).expect("moved card should exist"),
            &filter_ctx,
            &game,
        ));
        assert!(
            !linked_filter.matches(
                game.object(other_source)
                    .expect("other source should exist"),
                &filter_ctx,
                &game,
            )
        );

        // A later zone change produces a new identity. If another source puts
        // that card back, it must not satisfy the original source's link.
        let mut other_ctx = ExecutionContext::new_default(other_source, alice);
        let in_hand = MoveToZoneEffect::new(ChooseSpec::SpecificObject(moved), Zone::Hand, false)
            .execute(&mut game, &mut other_ctx)
            .expect("move out should resolve")
            .affected_objects()
            .and_then(|objects| objects.first().copied())
            .expect("move out should report the new identity");
        let returned = MoveToZoneEffect::new(
            ChooseSpec::SpecificObject(in_hand),
            Zone::Battlefield,
            false,
        )
        .execute(&mut game, &mut other_ctx)
        .expect("other source move should resolve")
        .affected_objects()
        .and_then(|objects| objects.first().copied())
        .expect("return should report the new identity");

        let filter_ctx = source_ctx.filter_context(&game);
        assert!(!linked_filter.matches(
            game.object(returned).expect("returned card should exist"),
            &filter_ctx,
            &game,
        ));
    }

    #[test]
    fn counted_source_linked_move_chooses_only_one_matching_exiled_card() {
        let mut game = setup_game();
        let alice = PlayerId::from_index(0);
        let source =
            create_named_creature_in_zone(&mut game, alice, "Linked Source", Zone::Battlefield);
        let first = create_named_creature_in_zone(&mut game, alice, "First Linked", Zone::Exile);
        let second = create_named_creature_in_zone(&mut game, alice, "Second Linked", Zone::Exile);
        game.add_exiled_with_source_link(source, first);
        game.add_exiled_with_source_link(source, second);

        let target =
            ChooseSpec::Object(ObjectFilter::tagged(SOURCE_EXILED_TAG).in_zone(Zone::Exile))
                .with_count(crate::effect::ChoiceCount::exactly(1));
        let mut decision_maker = ChooseLastOptionDecisionMaker;
        let mut ctx = ExecutionContext::new(source, alice, &mut decision_maker);
        MoveToZoneEffect::new(target, Zone::Hand, false)
            .execute(&mut game, &mut ctx)
            .expect("one linked exiled card should move");

        let exiled_names = game
            .zone_ids(Zone::Exile)
            .filter_map(|id| game.object(id).map(|object| object.name.to_string()))
            .collect::<Vec<_>>();
        let hand_names = game
            .zone_ids(Zone::Hand)
            .filter_map(|id| game.object(id).map(|object| object.name.to_string()))
            .collect::<Vec<_>>();
        assert_eq!(exiled_names.len(), 1);
        assert_eq!(hand_names.len(), 1);
        let remaining_and_moved = exiled_names
            .iter()
            .chain(hand_names.iter())
            .cloned()
            .collect::<std::collections::HashSet<_>>();
        assert_eq!(
            remaining_and_moved,
            std::collections::HashSet::from([
                "First Linked".to_string(),
                "Second Linked".to_string(),
            ])
        );
    }

    #[test]
    fn batch_move_applies_each_conditional_entry_counter_to_matching_objects() {
        let mut game = setup_game();
        let alice = PlayerId::from_index(0);
        let source =
            create_named_creature_in_zone(&mut game, alice, "Semester Source", Zone::Battlefield);
        let _creature =
            create_named_creature_in_zone(&mut game, alice, "Returning Creature", Zone::Exile);

        let planeswalker = game.new_object_id();
        let planeswalker_card = CardBuilder::new(
            CardId::from_raw(planeswalker.0 as u32),
            "Returning Planeswalker",
        )
        .card_types(vec![CardType::Planeswalker])
        .build();
        game.add_object(Object::from_card(
            planeswalker,
            &planeswalker_card,
            alice,
            Zone::Exile,
        ));

        let creature_counter = ironsmith_core::BattlefieldEntryCounterSpec::new(
            CounterType::PlusOnePlusOne,
            crate::effect::Value::Fixed(1),
            ironsmith_core::BattlefieldEntryCounterSurface::EachOfThemEnters,
        )
        .for_matching_object(ObjectFilter::default().with_type(CardType::Creature));
        let loyalty_counter = ironsmith_core::BattlefieldEntryCounterSpec::new(
            CounterType::Loyalty,
            crate::effect::Value::Fixed(1),
            ironsmith_core::BattlefieldEntryCounterSurface::EachOfThemEnters,
        )
        .for_matching_object(ObjectFilter::default().with_type(CardType::Planeswalker));

        let mut ctx = ExecutionContext::new_default(source, alice);
        MoveToZoneEffect::new(
            ChooseSpec::All(ObjectFilter::default().in_zone(Zone::Exile)),
            Zone::Battlefield,
            false,
        )
        .under_owner_control()
        .with_entry_counter(creature_counter)
        .with_entry_counter(loyalty_counter)
        .execute(&mut game, &mut ctx)
        .expect("aggregate return should resolve");

        let returned_creature = game
            .battlefield
            .iter()
            .copied()
            .find(|id| {
                game.object(*id)
                    .is_some_and(|object| object.name == "Returning Creature")
            })
            .expect("creature should return");
        let returned_planeswalker = game
            .battlefield
            .iter()
            .copied()
            .find(|id| {
                game.object(*id)
                    .is_some_and(|object| object.name == "Returning Planeswalker")
            })
            .expect("planeswalker should return");

        assert_eq!(
            game.counter_count(returned_creature, CounterType::PlusOnePlusOne),
            1
        );
        assert_eq!(
            game.counter_count(returned_creature, CounterType::Loyalty),
            0
        );
        assert_eq!(
            game.counter_count(returned_planeswalker, CounterType::PlusOnePlusOne),
            0
        );
        assert_eq!(
            game.counter_count(returned_planeswalker, CounterType::Loyalty),
            1
        );
    }

    #[test]
    fn non_target_move_to_zone_does_not_request_cast_time_targets() {
        let move_choice = MoveToZoneEffect::new(
            ChooseSpec::WithCount(
                Box::new(ChooseSpec::Object(crate::filter::ObjectFilter::from(ironsmith_core::filter_model::ObjectFilterFields {
                    zone: Some(Zone::Exile),
                    ..ironsmith_core::filter_model::ObjectFilterFields::from(crate::filter::ObjectFilter::default())
                }))),
                crate::effect::ChoiceCount::exactly(1),
            ),
            Zone::Graveyard,
            false,
        );
        assert!(move_choice.target_selection_profile().is_none());

        let move_target = MoveToZoneEffect::new(
            ChooseSpec::target(ChooseSpec::Object(crate::filter::ObjectFilter::from(ironsmith_core::filter_model::ObjectFilterFields {
                zone: Some(Zone::Battlefield),
                ..ironsmith_core::filter_model::ObjectFilterFields::from(crate::filter::ObjectFilter::default())
            }))),
            Zone::Graveyard,
            false,
        );
        assert!(move_target.target_selection_profile().is_some());
    }

    #[test]
    fn replaced_move_preserves_redirected_object_ids_in_outcome() {
        let mut game = setup_game();
        let alice = PlayerId::from_index(0);
        let source = game.new_object_id();
        let creature = create_creature(&mut game, alice);

        game.effect_store.replacement_effects.add_resolution_effect(
            ReplacementEffect::with_matcher(
                source,
                alice,
                WouldGoToGraveyardMatcher::new(crate::target::ObjectFilter::specific(creature)),
                ReplacementAction::Instead(vec![Effect::new(MoveToZoneEffect::to_exile(
                    ChooseSpec::SpecificObject(creature),
                ))]),
            ),
        );

        let mut ctx = ExecutionContext::new_default(source, alice);
        let effect = MoveToZoneEffect::to_graveyard(ChooseSpec::SpecificObject(creature));
        let outcome = effect.execute(&mut game, &mut ctx).unwrap();

        assert_eq!(outcome.status, crate::effect::OutcomeStatus::Replaced);
        let affected = outcome
            .affected_objects()
            .expect("redirected object ids should be preserved");
        assert_eq!(affected.len(), 1);
        assert!(
            game.object(affected[0])
                .is_some_and(|obj| obj.zone == Zone::Exile && obj.name == "Move Probe")
        );
        assert!(game.players[0].graveyard.is_empty());
    }
    #[test]
    fn later_pending_destination_restores_all_moves_and_context_memory() {
        struct Answers {
            calls: usize,
            pause: bool,
            pending: bool,
        }
        impl crate::decision::DecisionMaker for Answers {
            fn decide_options(
                &mut self,
                _: &GameState,
                _: &crate::decisions::context::SelectOptionsContext,
            ) -> Vec<usize> {
                self.calls += 1;
                self.pending = self.pause && self.calls == 2;
                if self.pending { Vec::new() } else { vec![0] }
            }
            fn awaiting_choice(&self) -> bool {
                self.pending
            }
        }
        let mut game = setup_game();
        let alice = PlayerId::from_index(0);
        let cards = (0..3)
            .map(|_| create_named_creature_in_zone(&mut game, alice, "Pending move", Zone::Hand))
            .collect::<Vec<_>>();
        let mut shields = Vec::new();
        for card in &cards {
            shields.push(game.effect_store.replacement_effects.add_one_shot_effect(
                ReplacementEffect::with_matcher(
                    *card,
                    alice,
                    crate::events::zones::matchers::WouldChangeZoneMatcher::new(
                        ObjectFilter::specific(*card),
                        Some(Zone::Hand),
                        Some(Zone::Graveyard),
                    ),
                    ReplacementAction::InteractiveChooseDestination {
                        destinations: vec![Zone::Exile, Zone::Graveyard],
                        description: "Choose destination".into(),
                    },
                ),
            ));
        }
        let snapshots = cards
            .iter()
            .map(|card| ObjectSnapshot::from_object(game.object(*card).unwrap(), &game))
            .collect::<Vec<_>>();
        let mut dm = Answers {
            calls: 0,
            pause: true,
            pending: false,
        };
        let mut ctx = ExecutionContext::new(cards[0], alice, &mut dm);
        ctx.target_snapshots.insert(cards[0], snapshots[0].clone());
        ctx.tag_objects("batch", snapshots);
        // Earlier LKI must also be restored when a provisional move refreshes
        // it from the object's more recent characteristics.
        game.object_mut(cards[0])
            .unwrap()
            .add_counters(CounterType::Charge, 3);
        let effect = MoveToZoneEffect::to_graveyard(ChooseSpec::Tagged("batch".into()));
        let outcome = effect.execute(&mut game, &mut ctx).unwrap();
        assert!(ctx.decision_maker.awaiting_choice());
        for card in &cards {
            assert_eq!(
                game.object(*card).map(|object| object.zone),
                Some(Zone::Hand)
            );
        }
        for shield in &shields {
            assert!(
                game.effect_store
                    .replacement_effects
                    .get_effect(*shield)
                    .is_some()
            );
        }
        assert!(ctx.get_tagged_all(SOURCE_EXILED_TAG).is_none());
        assert_eq!(
            ctx.target_snapshots[&cards[0]]
                .counters
                .get(&CounterType::Charge),
            None
        );
        assert_eq!(ctx.get_tagged_all("batch").unwrap().len(), 3);
        assert!(
            ctx.get_tagged_all("__source_exiled_this_resolution__")
                .is_none()
        );
        assert_eq!(outcome.count_or_zero(), 0);
        assert!(game.take_pending_trigger_events().is_empty());
        drop(ctx);
        assert_eq!(dm.calls, 2);
        dm.calls = 0;
        dm.pause = false;
        dm.pending = false;
        let mut ctx = ExecutionContext::new(cards[0], alice, &mut dm);
        let snapshots = cards
            .iter()
            .map(|card| ObjectSnapshot::from_object(game.object(*card).unwrap(), &game))
            .collect();
        ctx.tag_objects("batch", snapshots);
        let outcome = effect.execute(&mut game, &mut ctx).unwrap();
        assert_eq!(outcome.affected_objects().unwrap().len(), 3);
        // The instruction asked for the graveyard. Cards that a replacement
        // exiles instead are not "exiled with" this source (Shelob ruling).
        assert!(ctx.get_tagged_all(SOURCE_EXILED_TAG).is_none());
        for before in ctx.get_tagged_all("batch").unwrap() {
            assert!(outcome.affected_objects().unwrap().iter().any(|moved| {
                game.object(*moved).is_some_and(|object| {
                    object.stable_id == before.stable_id && object.zone == Zone::Exile
                })
            }));
        }
        for shield in &shields {
            assert!(
                game.effect_store
                    .replacement_effects
                    .get_effect(*shield)
                    .is_none()
            );
        }
        drop(ctx);
        assert_eq!(dm.calls, 3);
    }

    #[test]
    fn arriving_counter_error_restores_move_and_refreshed_context_snapshot() {
        let mut game = setup_game();
        let alice = PlayerId::from_index(0);
        let card = create_named_creature_in_zone(&mut game, alice, "Counter error", Zone::Hand);
        let snapshot = ObjectSnapshot::from_object(game.object(card).unwrap(), &game);
        let mut ctx = ExecutionContext::new_default(card, alice);
        ctx.target_snapshots.insert(card, snapshot);
        game.object_mut(card)
            .unwrap()
            .add_counters(CounterType::Charge, 3);
        let effect = MoveToZoneEffect::to_exile(ChooseSpec::SpecificObject(card))
            .with_entry_counter(ironsmith_core::BattlefieldEntryCounterSpec::new(
                CounterType::Charge,
                crate::effect::Value::X,
                ironsmith_core::BattlefieldEntryCounterSurface::Inline,
            ));
        let error = effect.execute(&mut game, &mut ctx).unwrap_err();
        assert!(matches!(error, ExecutionError::UnresolvableValue(_)));
        assert_eq!(game.object(card).unwrap().zone, Zone::Hand);
        assert!(game.exile.is_empty());
        assert_eq!(
            ctx.target_snapshots[&card]
                .counters
                .get(&CounterType::Charge),
            None
        );
        assert!(ctx.get_tagged_all(SOURCE_EXILED_TAG).is_none());
        assert!(game.take_pending_trigger_events().is_empty());
    }

    #[test]
    fn pending_library_order_stops_before_destination_replacement_prompt() {
        struct PendingOrder {
            pending: bool,
        }
        impl crate::decision::DecisionMaker for PendingOrder {
            fn decide_order(
                &mut self,
                _: &GameState,
                _: &OrderContext,
            ) -> Vec<crate::ids::ObjectId> {
                self.pending = true;
                Vec::new()
            }
            fn decide_options(
                &mut self,
                _: &GameState,
                _: &crate::decisions::context::SelectOptionsContext,
            ) -> Vec<usize> {
                panic!("no replacement prompt may follow an unanswered ordering prompt");
            }
            fn awaiting_choice(&self) -> bool {
                self.pending
            }
        }
        let mut game = setup_game();
        let alice = PlayerId::from_index(0);
        let cards = (0..2)
            .map(|_| create_named_creature_in_zone(&mut game, alice, "Order pending", Zone::Hand))
            .collect::<Vec<_>>();
        let snapshots = cards
            .iter()
            .map(|card| ObjectSnapshot::from_object(game.object(*card).unwrap(), &game))
            .collect();
        for card in &cards {
            game.effect_store
                .replacement_effects
                .add_effect(ReplacementEffect::with_matcher(
                    *card,
                    alice,
                    crate::events::zones::matchers::WouldChangeZoneMatcher::new(
                        ObjectFilter::specific(*card),
                        Some(Zone::Hand),
                        Some(Zone::Library),
                    ),
                    ReplacementAction::InteractiveChooseDestination {
                        destinations: vec![Zone::Exile, Zone::Library],
                        description: "Choose destination".into(),
                    },
                ));
        }
        let mut dm = PendingOrder { pending: false };
        let mut ctx = ExecutionContext::new(cards[0], alice, &mut dm);
        ctx.tag_objects("batch", snapshots);
        let mut effect =
            MoveToZoneEffect::new(ChooseSpec::Tagged("batch".into()), Zone::Library, true);
        effect.library_order = Some(LibraryPlacementOrder::ChosenBy(
            crate::target::PlayerFilter::You,
        ));
        let outcome = effect.execute(&mut game, &mut ctx).unwrap();
        assert!(ctx.decision_maker.awaiting_choice());
        assert_eq!(outcome.count_or_zero(), 0);
        for card in cards {
            assert_eq!(game.object(card).unwrap().zone, Zone::Hand);
        }
        assert!(game.take_pending_trigger_events().is_empty());
    }
}

#[cfg(test)]
mod replacement_move_owner_contract_tests {
    use super::*;
    use crate::effect::{Effect, Value};
    use crate::ids::{CardId, ObjectId, StableId};
    use crate::replacement::{ReplacementAction, ReplacementEffect};
    struct Answers {
        originals: Vec<StableId>,
        destination: Zone,
        pause: bool,
        pending: bool,
        calls: usize,
    }
    impl crate::decision::DecisionMaker for Answers {
        fn decide_boolean(
            &mut self,
            game: &GameState,
            _: &crate::decisions::context::BooleanContext,
        ) -> bool {
            self.calls += 1;
            assert!(
                self.originals.iter().all(|stable| game
                    .find_object_by_stable_id(*stable)
                    .is_some_and(|id| game.object(id).unwrap().zone == self.destination)),
                "replacement additions must see the entire original move batch committed"
            );
            self.pending = self.pause;
            !self.pending
        }
        fn awaiting_choice(&self) -> bool {
            self.pending
        }
    }
    fn card(game: &mut GameState, name: &str, owner: crate::ids::PlayerId, zone: Zone) -> ObjectId {
        let card = crate::card::CardBuilder::new(CardId::new(), name)
            .card_types(vec![CardType::Creature])
            .power_toughness(crate::card::PowerToughness::fixed(2, 2))
            .build();
        game.create_object_from_card(&card, owner, zone)
    }
    fn check(battlefield: bool, mode: u8) {
        let mut game = crate::tests::test_helpers::setup_two_player_game();
        let alice = PlayerId::from_index(0);
        let bob = PlayerId::from_index(1);
        let parent = card(&mut game, "Move parent", alice, Zone::Battlefield);
        let replacement_source = card(&mut game, "Move replacement", bob, Zone::Battlefield);
        let first = card(&mut game, "Move first", alice, Zone::Hand);
        let second = card(&mut game, "Move second", alice, Zone::Hand);
        let originals = vec![first, second];
        let stable = originals
            .iter()
            .map(|id| game.object(*id).unwrap().stable_id)
            .collect::<Vec<_>>();
        let destination = if battlefield {
            Zone::Battlefield
        } else {
            Zone::Graveyard
        };
        let effects = match mode {
            1 => vec![Effect::gain_life(3), Effect::lose_life(Value::X)],
            3 => vec![Effect::new(crate::effects::PutCountersEffect::new(
                crate::object::CounterType::PlusOnePlusOne,
                1,
                ChooseSpec::tagged("it"),
            ))],
            _ => vec![Effect::may(vec![Effect::gain_life(7)])],
        };
        let action = if mode == 4 {
            ReplacementAction::Prevent
        } else {
            ReplacementAction::Additionally(effects)
        };
        let shield = game.effect_store.replacement_effects.add_one_shot_effect(
            ReplacementEffect::with_matcher(
                replacement_source,
                bob,
                crate::events::zones::matchers::WouldChangeZoneMatcher::new(
                    ObjectFilter::specific(first),
                    Some(Zone::Hand),
                    Some(destination),
                ),
                action,
            ),
        );
        let snapshots = originals
            .iter()
            .map(|id| ObjectSnapshot::from_object(game.object(*id).unwrap(), &game))
            .collect::<Vec<_>>();
        let sentinel = ObjectSnapshot::from_object(game.object(parent).unwrap(), &game);
        let before_ids = game.next_object_id_counter();
        game.take_pending_trigger_events();
        let mut dm = Answers {
            originals: stable.clone(),
            destination,
            pause: mode == 2,
            pending: false,
            calls: 0,
        };
        let mut ctx = ExecutionContext::new(parent, alice, &mut dm);
        ctx.set_tagged_objects("selected", snapshots);
        ctx.set_tagged_objects("it", vec![sentinel.clone()]);
        let effect =
            MoveToZoneEffect::new(ChooseSpec::tagged("selected"), destination, battlefield);
        let result = effect.execute(&mut game, &mut ctx);
        if mode == 1 {
            assert!(matches!(result, Err(ExecutionError::UnresolvableValue(_))));
        } else if mode == 2 {
            assert!(ctx.decision_maker.awaiting_choice());
        } else {
            let outcome = result.unwrap();
            assert_eq!(
                outcome.output_objects().len(),
                if mode == 4 { 1 } else { 2 }
            );
            assert_eq!(game.player(alice).unwrap().life, 20);
            assert_eq!(
                game.player(bob).unwrap().life,
                if mode == 0 { 27 } else { 20 }
            );
            let arrived = game.find_object_by_stable_id(stable[0]).unwrap();
            if mode == 3 {
                assert_eq!(
                    game.counter_count(arrived, crate::object::CounterType::PlusOnePlusOne),
                    1
                );
                assert_eq!(
                    game.counter_count(parent, crate::object::CounterType::PlusOnePlusOne),
                    0
                );
            }
            if mode == 4 {
                assert_eq!(game.object(first).unwrap().zone, Zone::Hand);
            }
            let second_arrived = game.find_object_by_stable_id(stable[1]).unwrap();
            assert_eq!(game.object(second_arrived).unwrap().zone, destination);
            assert!(
                game.effect_store
                    .replacement_effects
                    .get_effect(shield)
                    .is_none()
            );
        }
        assert_eq!(
            ctx.get_tagged_all("it").unwrap()[0].object_id,
            sentinel.object_id
        );
        if mode == 1 || mode == 2 {
            assert_eq!(game.next_object_id_counter(), before_ids);
            assert_eq!(game.player(alice).unwrap().life, 20);
            assert_eq!(game.player(bob).unwrap().life, 20);
            for id in &originals {
                assert_eq!(game.object(*id).unwrap().zone, Zone::Hand);
            }
            assert!(
                game.effect_store
                    .replacement_effects
                    .get_effect(shield)
                    .is_some()
            );
            assert!(game.take_pending_trigger_events().is_empty());
        }
        if mode == 2 {
            drop(ctx);
            assert_eq!(dm.calls, 1);
            dm.pause = false;
            dm.pending = false;
            let snapshots = originals
                .iter()
                .map(|id| ObjectSnapshot::from_object(game.object(*id).unwrap(), &game))
                .collect::<Vec<_>>();
            let mut ctx = ExecutionContext::new(parent, alice, &mut dm);
            ctx.set_tagged_objects("selected", snapshots);
            let outcome = effect.execute(&mut game, &mut ctx).unwrap();
            assert_eq!(outcome.output_objects().len(), 2);
            assert_eq!(game.player(bob).unwrap().life, 27);
            assert!(!ctx.decision_maker.awaiting_choice());
            drop(ctx);
            assert_eq!(dm.calls, 2);
        }
    }
    #[test]
    fn graveyard_addition_sees_whole_batch() {
        check(false, 0);
    }
    #[test]
    fn graveyard_addition_error_restores_owner() {
        check(false, 1);
    }
    #[test]
    fn graveyard_addition_pending_replays_owner() {
        check(false, 2);
    }
    #[test]
    fn graveyard_addition_binds_arrival() {
        check(false, 3);
    }
    #[test]
    fn graveyard_prevention_does_not_abort_batch() {
        check(false, 4);
    }
    #[test]
    fn battlefield_addition_sees_whole_batch() {
        check(true, 0);
    }
    #[test]
    fn battlefield_addition_error_restores_owner() {
        check(true, 1);
    }
    #[test]
    fn battlefield_addition_pending_replays_owner() {
        check(true, 2);
    }
    #[test]
    fn battlefield_addition_binds_arrival() {
        check(true, 3);
    }
    #[test]
    fn battlefield_prevention_does_not_abort_batch() {
        check(true, 4);
    }
}

#[cfg(test)]
#[path = "movement_prepared_boundary_tests.rs"]
mod prepared_boundary_tests;

#[cfg(test)]
#[path = "entry_color_tests.rs"]
mod entry_color_tests;
