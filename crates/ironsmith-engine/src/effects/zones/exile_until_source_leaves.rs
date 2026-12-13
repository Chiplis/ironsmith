//! Exile-until effect implementation.

use crate::effects::CompletedEffectOutputs;
use crate::effect::EffectOutcome;
use crate::effects::EffectExecutor;
use crate::effects::helpers::resolve_objects_for_effect;

use crate::effects::{ExecutionContext, ExecutionError};
use crate::events::processing::EventOutcome;
use crate::game_state::GameState;
use crate::ids::ObjectId;
use crate::target::ChooseSpec;
use crate::zone::Zone;

/// Duration for "exile ... until ..." effects.
pub type ExileUntilDuration = ironsmith_core::ExileUntilDuration;

/// Exile objects with an associated duration.
pub type ExileUntilEffect = ironsmith_core::ExileUntilEffect;

/// CR 610.3c / 400.7: the watched permanent has already left the battlefield
/// if its object is gone, even if the same card has since come back as a new
/// object (a Banisher Priest flickered in response to its own trigger).
fn object_not_on_battlefield(game: &GameState, object_id: ObjectId) -> bool {
    game.object(object_id)
        .is_none_or(|object| object.zone != Zone::Battlefield)
}

/// The source permanent this "until this leaves the battlefield" duration
/// watches. A zone-change trigger follows its recorded destination object;
/// any other source that is no longer the same object has already left.
pub(super) fn current_source_watcher(game: &GameState, ctx: &ExecutionContext) -> Option<ObjectId> {
    let source = if game.object(ctx.source).is_some() {
        ctx.source
    } else if ctx
        .triggering_event
        .as_ref()
        .is_some_and(|event| event.downcast::<crate::events::ZoneChangeEvent>().is_some())
    {
        crate::effects::helpers::resolve_source_object_id(game, ctx)?
    } else {
        return None;
    };
    (!object_not_on_battlefield(game, source)).then_some(source)
}

crate::effect_defaults!(ExileUntilEffect => ExileUntilEffect;
    EffectStructure, ManaProductionCapability, EffectForecast
);

impl crate::effects::TargetingCapability for ExileUntilEffect {
    fn own_preflight_object_specs(&self) -> Vec<ChooseSpec> {
        vec![self.spec.clone()]
    }

    fn get_target_spec(&self) -> Option<&ChooseSpec> {
        if self.spec.is_target() {
            Some(&self.spec)
        } else {
            None
        }
    }

    fn get_target_count(&self) -> Option<crate::effect::ChoiceCount> {
        if self.spec.is_target() {
            Some(self.spec.count())
        } else {
            None
        }
    }

    fn target_description(&self) -> &'static str {
        "target to exile"
    }
}

impl crate::effects::CostCapability for ExileUntilEffect {
    fn as_cost_executable(&self) -> Option<&dyn crate::effects::CostExecutableEffect> { Some(self) }
}

impl crate::effects::PreparedActionCapability for ExileUntilEffect {
    fn supports_simultaneous_player_action(&self) -> bool {
        if self.duration != ExileUntilDuration::SourceLeavesBattlefield || self.leave_watcher.is_some()
            || self.face_down || self.explicit_return_surface || self.return_zone != Zone::Battlefield
            || self.spec.is_target() || !self.spec.count().is_single() || self.spec.count().is_random()
            || self.spec.count_value().is_some() { return false; }
        let ChooseSpec::Object(filter) = self.spec.base() else { return false; };
        let mut plain = filter.clone();
        if plain.zone.take() != Some(Zone::Hand) || plain.owner.take() != Some(crate::target::PlayerFilter::IteratedPlayer) { return false; }
        plain == crate::target::ObjectFilter::default()
    }

    fn prepare_simultaneous_player_action(&self, _game: &GameState, ctx: &mut ExecutionContext)
        -> Result<Box<dyn crate::effects::SimultaneousEffectProposal>, ExecutionError> {
        if !self.supports_simultaneous_player_action() {
            return Err(ExecutionError::IncompleteEvidence("unproved simultaneous exile-until scope".into()));
        }
        Ok(super::movement_instruction::prepare_movement_instruction(self.clone(), ctx))
    }
}

impl EffectExecutor for ExileUntilEffect {
    #[crate::effects::project_effect_outcome]
    fn execute_with_outputs(&self, game: &mut GameState, ctx: &mut ExecutionContext)
        -> Result<CompletedEffectOutputs, ExecutionError> {
        super::movement_instruction::execute_movement_instruction(self.clone(), game, ctx)
    }
}

impl crate::effects::CostExecutableEffect for ExileUntilEffect {
    fn can_execute_as_cost(&self, game: &GameState, source: ObjectId, controller: crate::ids::PlayerId)
        -> Result<(), crate::effects::CostValidationError> {
        if self.duration != ExileUntilDuration::SourceLeavesStackOrBattlefield
            || self.leave_watcher.is_some() || self.spec.is_target()
            || game.object(source).is_none() {
            return Err(crate::effects::CostValidationError::Other("unsupported exile-until payment scope".into()));
        }
        crate::effects::CostExecutableEffect::can_execute_as_cost(
            &crate::effects::ExileEffect::with_spec(self.spec.clone()), game, source, controller,
        )
    }
}

impl super::movement_instruction::ZoneMovementInstruction for ExileUntilEffect {
    fn select(&self, game: &mut GameState, ctx: &mut ExecutionContext)
        -> Result<super::movement_instruction::SelectedZoneMovement, ExecutionError> {
                if self.duration == ExileUntilDuration::OpponentBecomesMonarch
                    && game.duration_event_occurred(ctx.duration_window_start, |event| {
                        event.downcast::<crate::events::MonarchChangedEvent>().is_some_and(|event| game.are_opponents(ctx.controller, event.monarch))
                    })?
                {
                    return Ok(super::movement_instruction::SelectedZoneMovement::Finished(EffectOutcome::count(0).with_execution_fact(crate::effect::ExecutionFact::OriginalZoneMoveObjects(Vec::new()))));
                }
                let source_duration = matches!(self.duration, ExileUntilDuration::SourceLeavesBattlefield | ExileUntilDuration::SourceLeavesStackOrBattlefield);
                let leave_watcher = if source_duration
                {
                    if let Some(watcher_spec) = &self.leave_watcher {
                        let watchers = match resolve_objects_for_effect(game, ctx, watcher_spec) {
                            Ok(watchers) => watchers,
                            Err(ExecutionError::InvalidTarget) => {
                                return Ok(super::movement_instruction::SelectedZoneMovement::Finished(
                                    EffectOutcome::count(0).with_execution_fact(crate::effect::ExecutionFact::OriginalZoneMoveObjects(Vec::new())),
                                ));
                            }
                            Err(error) => return Err(error),
                        };
                        if ctx.decision_maker.awaiting_choice() {
                            return Ok(super::movement_instruction::SelectedZoneMovement::Finished(
                                EffectOutcome::count(0).with_execution_fact(crate::effect::ExecutionFact::OriginalZoneMoveObjects(Vec::new())),
                            ));
                        }
                        let Some(&watcher) = watchers.first() else {
                            return Ok(super::movement_instruction::SelectedZoneMovement::Finished(
                                EffectOutcome::count(0).with_execution_fact(crate::effect::ExecutionFact::OriginalZoneMoveObjects(Vec::new())),
                            ));
                        };
                        let valid = game.object(watcher).is_some_and(|object| object.zone == Zone::Battlefield
                            || (self.duration == ExileUntilDuration::SourceLeavesStackOrBattlefield && object.zone == Zone::Stack));
                        if !valid {
                            return Ok(super::movement_instruction::SelectedZoneMovement::Finished(
                                EffectOutcome::count(0).with_execution_fact(crate::effect::ExecutionFact::OriginalZoneMoveObjects(Vec::new())),
                            ));
                        }
                        watcher
                    } else {
                        let watcher = if self.duration == ExileUntilDuration::SourceLeavesStackOrBattlefield {
                            game.object(ctx.source).filter(|object| matches!(object.zone, Zone::Stack | Zone::Battlefield)).map(|object| object.id)
                        } else { current_source_watcher(game, ctx) };
                        let Some(watcher) = watcher else {
                            return Ok(super::movement_instruction::SelectedZoneMovement::Finished(
                                EffectOutcome::count(0).with_execution_fact(crate::effect::ExecutionFact::OriginalZoneMoveObjects(Vec::new())),
                            ));
                        };
                        watcher
                    }
                } else {
                    ctx.source
                };

                let objects = match super::resolve_zone_move_objects(game, ctx, &self.spec) {
                    Ok(objects) => objects,
                    // "Up to N target": an empty announced slot exiles
                    // nothing (CR 601.2c), as ExileEffect does.
                    Err(ExecutionError::InvalidTarget)
                        if !self.spec.is_target() || self.spec.count().min == 0 => Vec::new(),
                    Err(error) => return Err(error),
                };
                if ctx.decision_maker.awaiting_choice() {
                    return Ok(super::movement_instruction::SelectedZoneMovement::Finished(
                        EffectOutcome::count(0).with_execution_fact(crate::effect::ExecutionFact::OriginalZoneMoveObjects(Vec::new())),
                    ));
                }
                let original_sources=objects.iter().filter_map(|id|
                    crate::snapshot::ObjectSnapshot::from_object_id(game,*id).map(|snapshot|(*id,snapshot)))
                    .collect::<std::collections::HashMap<_,_>>();
                let source_zones = objects
                    .iter()
                    .filter_map(|id| game.object(*id).map(|object| (*id, object.zone)))
                    .collect::<std::collections::HashMap<_, _>>();
                let moves = objects
                    .into_iter()
                    .filter_map(|id| {
                        source_zones.get(&id).map(|from| {
                            super::PreparedZoneMove::capture(
                                game,
                                id,
                                *from,
                                Zone::Exile,
                                ctx.cause.clone(),
                                None,
                            )
                        })
                    })
                    .collect();
        let effect = self.clone();
        Ok(super::movement_instruction::SelectedZoneMovement::moves(moves, move |game, ctx, receipts, _| {
                    let mut original_moves=Vec::new();
                    for (id,receipt) in receipts {
                        let EventOutcome::Proceed(change)=&receipt.original else{continue};
                        let Some(origin)=original_sources.get(id) else{continue};
                        for new_id in &change.new_object_ids {
                            if let Some(object)=game.object(*new_id) {
                                let arrival=crate::snapshot::ObjectSnapshot::try_from_object_with_calculated_characteristics(object,game)?;
                                original_moves.push((origin.clone(),Zone::Exile,arrival));
                            }
                        }
                    }
                    let mut exiled_count = 0_i32;
                    let mut monarch_duration_stable_ids = Vec::new();
                    for (object_id, receipt) in receipts {
                        let from_zone = source_zones[object_id];
                        if let EventOutcome::Proceed(result) = &receipt.original
                            && result.final_zone == Zone::Exile
                        {
                            for &new_id in &result.new_object_ids {
                                let owner = ctx.linked_exile_owner.clone().or_else(|| {
                                    (ctx.cause.cause_type == crate::events::cause::CauseType::Cost)
                                        .then_some(effect.cost_linked_exile_pair).flatten()
                                        .map(|pair| crate::linked_exile::LinkedExileOwner {
                                            host: ctx.source,
                                            pair,
                                            acquisition: crate::linked_exile::LinkedExileAcquisition::Printed,
                                        })
                                });
                                if let Some(owner) = owner {
                                    game.add_linked_exile_pair_member(owner, new_id);
                                }
                                if effect.face_down {
                                    game.set_face_down(new_id);
                                }
                                if matches!(effect.duration, ExileUntilDuration::SourceLeavesBattlefield | ExileUntilDuration::SourceLeavesStackOrBattlefield) {
                                    game.add_exiled_with_source_link_returning_to(
                                        leave_watcher,
                                        new_id,
                                        from_zone,
                                    );
                                } else {
                                    game.add_exiled_with_source_link(ctx.source, new_id);
                                }
                                if (!matches!(effect.duration, ExileUntilDuration::SourceLeavesBattlefield | ExileUntilDuration::SourceLeavesStackOrBattlefield)
                                    || leave_watcher == ctx.source)
                                    && let Some(object) = game.object(new_id)
                                {
                                    // "Other cards exiled with ~" excludes what this
                                    // resolution exiled with the source.
                                    let snapshot =
                                        crate::snapshot::ObjectSnapshot::from_object(object, game);
                                    ctx.tag_object(
                                        ironsmith_core::SOURCE_EXILED_THIS_RESOLUTION_TAG,
                                        snapshot,
                                    );
                                }
                                if effect.duration == ExileUntilDuration::OpponentBecomesMonarch
                                    && game.object(new_id).is_some()
                                {
                                    monarch_duration_stable_ids.push(new_id);
                                }
                                exiled_count += 1;
                            }
                        }
                    }

                    if exiled_count > 0
                        && matches!(effect.duration, ExileUntilDuration::SourceLeavesBattlefield | ExileUntilDuration::SourceLeavesStackOrBattlefield)
                    {
                        game.mark_return_exiled_when_source_leaves(leave_watcher);
                    }
                    if !monarch_duration_stable_ids.is_empty()
                        && effect.duration == ExileUntilDuration::OpponentBecomesMonarch
                    {
                        game.track_exiled_incarnations_until_opponent_becomes_monarch(
                            ctx.controller,
                            monarch_duration_stable_ids,
                            effect.return_zone,
                        );
                    }
                    Ok(EffectOutcome::count(exiled_count).with_execution_fact(crate::effect::ExecutionFact::OriginalZoneMoveObjects(original_moves)))
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::snapshot::ObjectSnapshot;
    use crate::card::{CardBuilder, PowerToughness};
    use crate::events::zones::matchers::WouldBeExiledMatcher;
    use crate::ids::{CardId, ObjectId, PlayerId};
    use crate::mana::{ManaCost, ManaSymbol};
    use crate::object::Object;
    use crate::replacement::{ReplacementAction, ReplacementEffect};
    use crate::target::ObjectFilter;
    use crate::types::CardType;

    fn setup_game() -> GameState {
        crate::tests::test_helpers::setup_two_player_game()
    }

    fn make_creature_card(card_id: u32, name: &str) -> crate::card::Card {
        CardBuilder::new(CardId::from_raw(card_id), name)
            .mana_cost(ManaCost::from_pips(vec![
                vec![ManaSymbol::Generic(1)],
                vec![ManaSymbol::Green],
            ]))
            .card_types(vec![CardType::Creature])
            .power_toughness(PowerToughness::fixed(2, 2))
            .build()
    }

    fn create_creature_on_battlefield(
        game: &mut GameState,
        name: &str,
        owner: PlayerId,
    ) -> ObjectId {
        let id = game.new_object_id();
        let card = make_creature_card(id.0 as u32, name);
        let obj = Object::from_card(id, &card, owner, Zone::Battlefield);
        game.add_object(obj);
        id
    }

    fn create_enchantment_on_battlefield(
        game: &mut GameState,
        name: &str,
        owner: PlayerId,
    ) -> ObjectId {
        let id = game.new_object_id();
        let card = CardBuilder::new(CardId::from_raw(id.0 as u32), name)
            .mana_cost(ManaCost::from_pips(vec![vec![ManaSymbol::White]]))
            .card_types(vec![CardType::Enchantment])
            .build();
        let obj = Object::from_card(id, &card, owner, Zone::Battlefield);
        game.add_object(obj);
        id
    }

    #[test]
    fn test_exile_until_respects_destination_replacement() {
        let mut game = setup_game();
        let alice = PlayerId::from_index(0);
        let source = create_enchantment_on_battlefield(&mut game, "Exiling source", alice);
        let creature_id = create_creature_on_battlefield(&mut game, "Elite Vanguard", alice);

        game.effect_store.replacement_effects.add_resolution_effect(
            ReplacementEffect::with_matcher(
                source,
                alice,
                WouldBeExiledMatcher::new(ObjectFilter::permanent()),
                ReplacementAction::ChangeDestination(Zone::Hand),
            ),
        );

        let mut ctx = ExecutionContext::new_default(source, alice);
        let effect = ExileUntilEffect::source_leaves(ChooseSpec::SpecificObject(creature_id));
        let result = effect.execute(&mut game, &mut ctx).unwrap();

        assert_eq!(result.value, crate::effect::OutcomeValue::Count(0));
        assert!(game.exile.is_empty());
        assert_eq!(game.get_exiled_with_source_links(source).len(), 0);
        assert_eq!(game.players[0].hand.len(), 1);
        assert_eq!(game.battlefield, vec![source]);
    }

    #[test]
    fn source_leaves_duration_noops_if_source_already_left_battlefield() {
        let mut game = setup_game();
        let alice = PlayerId::from_index(0);
        let source = create_creature_on_battlefield(&mut game, "Banisher Priest", alice);
        let creature_id = create_creature_on_battlefield(&mut game, "Elite Vanguard", alice);
        let source_snapshot = ObjectSnapshot::from_object(
            game.object(source)
                .expect("source should exist before it leaves"),
            &game,
        );
        game.move_object_by_effect(source, Zone::Graveyard);

        let mut ctx =
            ExecutionContext::new_default(source, alice).with_source_snapshot(source_snapshot);
        let effect = ExileUntilEffect::source_leaves(ChooseSpec::SpecificObject(creature_id));
        let result = effect.execute(&mut game, &mut ctx).unwrap();

        assert_eq!(result.value, crate::effect::OutcomeValue::Count(0));
        assert!(game.exile.is_empty());
        assert!(game.battlefield.contains(&creature_id));
    }

    #[test]
    fn source_leaves_duration_returns_exiled_card_without_stack_trigger() {
        let mut game = setup_game();
        let mut trigger_queue = crate::triggers::TriggerQueue::new();
        let alice = PlayerId::from_index(0);
        let source = create_creature_on_battlefield(&mut game, "Banisher Priest", alice);
        let creature_id = create_creature_on_battlefield(&mut game, "Elite Vanguard", alice);

        let mut ctx = ExecutionContext::new_default(source, alice);
        let effect = ExileUntilEffect::source_leaves(ChooseSpec::SpecificObject(creature_id));
        let result = effect.execute(&mut game, &mut ctx).unwrap();

        assert_eq!(result.value, crate::effect::OutcomeValue::Count(1));
        assert_eq!(game.get_exiled_with_source_links(source).len(), 1);
        assert!(game.exile.iter().any(|id| {
            game.object(*id)
                .is_some_and(|object| object.name == "Elite Vanguard")
        }));

        game.move_object_by_effect(source, Zone::Graveyard);
        crate::game_loop::drain_pending_trigger_events(&mut game, &mut trigger_queue);
        game.process_pending_duration_end_returns(&mut crate::decision::SelectFirstDecisionMaker).expect("replacement operation must execute successfully in this scenario");

        assert!(trigger_queue.entries.is_empty());
        assert!(game.exile.is_empty());
        assert!(game.battlefield.iter().any(|id| {
            game.object(*id)
                .is_some_and(|object| object.name == "Elite Vanguard")
        }));
    }

    #[test]
    fn delayed_return_bonus_survives_source_loss_and_only_marks_your_returned_card() {
        use crate::game_loop::{put_triggers_on_stack, resolve_stack_entry};
        use crate::object::CounterType;
        use crate::target::PlayerFilter;
        use crate::triggers::{Trigger, ZoneChangeTrigger};

        let mut game = setup_game();
        let alice = PlayerId::from_index(0);
        let bob = PlayerId::from_index(1);
        let source = create_creature_on_battlefield(&mut game, "Exile source", alice);
        let your_creature = create_creature_on_battlefield(&mut game, "Your return", alice);
        let opposing_creature = create_creature_on_battlefield(&mut game, "Opposing return", bob);
        game.object_mut(source).unwrap().abilities_mut().push(
            crate::ability::Ability::triggered(
                Trigger::beginning_of_upkeep(PlayerFilter::You),
                vec![crate::effect::Effect::gain_life(1)],
            ),
        );

        let mut ctx = ExecutionContext::new_default(source, alice);
        for creature in [your_creature, opposing_creature] {
            ExileUntilEffect::source_leaves(ChooseSpec::SpecificObject(creature))
                .execute(&mut game, &mut ctx)
                .expect("both chosen creatures must be exiled");
        }
        let tag = crate::tag::TagKey::from(ironsmith_core::SOURCE_EXILED_THIS_RESOLUTION_TAG);
        assert_eq!(ctx.get_tagged_all(&tag).map(Vec::len), Some(2));
        let trigger = Trigger::new(
            ZoneChangeTrigger::new()
                .from(Zone::Exile)
                .to(Zone::Battlefield)
                .filter(ObjectFilter::tagged(tag.clone()).controlled_by(PlayerFilter::You))
                .duration_return_from_source(),
        );
        crate::effects::ScheduleDelayedTriggerEffect::from_tag(
            trigger,
            vec![crate::effect::Effect::put_counters(
                CounterType::PlusOnePlusOne,
                2,
                ChooseSpec::Tagged(crate::tag::TagKey::from("triggering")),
            )],
            true,
            tag,
            PlayerFilter::You,
        )
        .watch_ability_source()
        .execute(&mut game, &mut ctx)
        .expect("each exiled card needs its own delayed registration");
        assert_eq!(game.effect_store.delayed_triggers.len(), 2);
        drop(ctx);

        // The registrations are independent of abilities the source currently has.
        game.object_mut(source).unwrap().abilities_mut().clear();
        game.move_object_by_effect(source, Zone::Graveyard)
            .expect("source must leave the battlefield");
        let mut queue = crate::triggers::TriggerQueue::new();
        crate::game_loop::drain_pending_trigger_events(&mut game, &mut queue);
        game.process_pending_duration_end_returns(&mut crate::decision::SelectFirstDecisionMaker)
            .expect("linked exile duration must return both cards");
        crate::game_loop::drain_pending_trigger_events(&mut game, &mut queue);
        assert_eq!(queue.entries.len(), 1,
            "only the card returned under the delayed controller may trigger");

        put_triggers_on_stack(&mut game, &mut queue)
            .expect("delayed counter trigger should go on the stack");
        resolve_stack_entry(&mut game)
            .expect("delayed counter trigger should resolve");
        let your_return = game.battlefield.iter().copied().find(|id| {
            game.object(*id).is_some_and(|object| object.name == "Your return")
        }).expect("your creature returned");
        let opposing_return = game.battlefield.iter().copied().find(|id| {
            game.object(*id).is_some_and(|object| object.name == "Opposing return")
        }).expect("opponent's creature returned");
        assert_eq!(game.object(your_return).unwrap().counters.get(&CounterType::PlusOnePlusOne), Some(&2));
        assert_eq!(game.object(opposing_return).unwrap().counters.get(&CounterType::PlusOnePlusOne), None);
        assert_eq!(game.controller_of_id(your_return), Some(alice));
        assert_eq!(game.controller_of_id(opposing_return), Some(bob));
    }

    #[test]
    fn distinct_leave_watcher_owns_the_return_link() {
        let mut game = setup_game();
        let alice = PlayerId::from_index(0);
        let source = create_creature_on_battlefield(&mut game, "Ability Source", alice);
        let watcher = create_enchantment_on_battlefield(&mut game, "Watched Enchantment", alice);
        let unrelated = create_creature_on_battlefield(&mut game, "Unrelated Permanent", alice);
        let creature_id = create_creature_on_battlefield(&mut game, "Exiled Creature", alice);

        let mut ctx = ExecutionContext::new_default(source, alice);
        let effect = ExileUntilEffect::source_leaves(ChooseSpec::SpecificObject(creature_id))
            .with_leave_watcher(ChooseSpec::SpecificObject(watcher));
        let result = effect.execute(&mut game, &mut ctx).unwrap();

        assert_eq!(result.value, crate::effect::OutcomeValue::Count(1));
        assert_eq!(game.get_exiled_with_source_links(source).len(), 0);
        assert_eq!(game.get_exiled_with_source_links(watcher).len(), 1);

        let mut trigger_queue = crate::triggers::TriggerQueue::new();
        game.move_object_by_effect(source, Zone::Graveyard);
        game.move_object_by_effect(unrelated, Zone::Graveyard);
        crate::game_loop::drain_pending_trigger_events(&mut game, &mut trigger_queue);
        game.process_pending_duration_end_returns(&mut crate::decision::SelectFirstDecisionMaker).expect("replacement operation must execute successfully in this scenario");
        assert!(game.exile.iter().any(|id| {
            game.object(*id)
                .is_some_and(|object| object.name == "Exiled Creature")
        }));

        game.move_object_by_effect(watcher, Zone::Graveyard);
        crate::game_loop::drain_pending_trigger_events(&mut game, &mut trigger_queue);
        game.process_pending_duration_end_returns(&mut crate::decision::SelectFirstDecisionMaker).expect("replacement operation must execute successfully in this scenario");
        assert!(game.exile.is_empty());
        assert!(game.battlefield.iter().any(|id| {
            game.object(*id)
                .is_some_and(|object| object.name == "Exiled Creature")
        }));
    }

    #[test]
    fn distinct_leave_watcher_lki_noops_after_watcher_already_left() {
        let mut game = setup_game();
        let alice = PlayerId::from_index(0);
        let source = create_creature_on_battlefield(&mut game, "Ability Source", alice);
        let watcher = create_enchantment_on_battlefield(&mut game, "Watched Enchantment", alice);
        let creature_id = create_creature_on_battlefield(&mut game, "Exiled Creature", alice);
        let watcher_snapshot =
            ObjectSnapshot::from_object(game.object(watcher).expect("watcher should exist"), &game);
        game.move_object_by_effect(watcher, Zone::Graveyard);

        let watcher_spec = ChooseSpec::target(ChooseSpec::Object(ObjectFilter::enchantment()));
        let mut ctx = ExecutionContext::new_default(source, alice)
            .with_targets(vec![crate::effects::ResolvedTarget::Object(watcher)]);
        ctx.target_snapshots.insert(watcher, watcher_snapshot);
        let effect = ExileUntilEffect::source_leaves(ChooseSpec::SpecificObject(creature_id))
            .with_leave_watcher(watcher_spec);
        let result = effect.execute(&mut game, &mut ctx).unwrap();

        assert_eq!(result.value, crate::effect::OutcomeValue::Count(0));
        assert!(game.exile.is_empty());
        assert!(game.battlefield.contains(&creature_id));
    }

    #[test]
    fn source_leaves_duration_can_exile_card_from_hand() {
        let mut game = setup_game();
        let alice = PlayerId::from_index(0);
        let bob = PlayerId::from_index(1);
        let source = create_creature_on_battlefield(&mut game, "Brain Maggot", alice);
        let card = make_creature_card(9911, "Bloodflow Connoisseur");
        let hand_card = game.create_object_from_card(&card, bob, Zone::Hand);

        let mut ctx = ExecutionContext::new_default(source, alice);
        let effect = ExileUntilEffect::source_leaves(ChooseSpec::SpecificObject(hand_card));
        let result = effect.execute(&mut game, &mut ctx).unwrap();

        assert_eq!(result.value, crate::effect::OutcomeValue::Count(1));
        assert!(game.exile.iter().any(|id| {
            game.object(*id)
                .is_some_and(|object| object.name == "Bloodflow Connoisseur")
        }));
        assert_eq!(game.get_exiled_with_source_links(source).len(), 1);

        game.move_object_by_effect(source, Zone::Graveyard);
        crate::game_loop::drain_pending_trigger_events(
            &mut game,
            &mut crate::triggers::TriggerQueue::new(),
        );
        game.process_pending_duration_end_returns(&mut crate::decision::SelectFirstDecisionMaker).expect("replacement operation must execute successfully in this scenario");

        assert!(game.exile.is_empty());
        assert!(game.player(bob).expect("bob exists").hand.iter().any(|id| {
            game.object(*id)
                .is_some_and(|object| object.name == "Bloodflow Connoisseur")
        }));
    }

    #[test]
    fn opponent_becomes_monarch_duration_survives_source_leaving_and_returns_for_opponent() {
        let mut game = setup_game();
        let alice = PlayerId::from_index(0);
        let bob = PlayerId::from_index(1);
        let source = create_creature_on_battlefield(&mut game, "Palace Jailer", alice);
        let creature_id = create_creature_on_battlefield(&mut game, "Exiled Creature", bob);

        let mut ctx = ExecutionContext::new_default(source, alice);
        let effect = ExileUntilEffect::new(
            ChooseSpec::SpecificObject(creature_id),
            ExileUntilDuration::OpponentBecomesMonarch,
        );
        let result = effect.execute(&mut game, &mut ctx).unwrap();

        assert_eq!(result.value, crate::effect::OutcomeValue::Count(1));
        assert!(game.exile.iter().any(|id| {
            game.object(*id)
                .is_some_and(|object| object.name == "Exiled Creature")
        }));

        game.move_object_by_effect(source, Zone::Graveyard);
        crate::game_loop::drain_pending_trigger_events(
            &mut game,
            &mut crate::triggers::TriggerQueue::new(),
        );
        game.process_pending_duration_end_returns(&mut crate::decision::SelectFirstDecisionMaker).expect("replacement operation must execute successfully in this scenario");
        assert!(
            game.exile.iter().any(|id| game
                .object(*id)
                .is_some_and(|object| object.name == "Exiled Creature")),
            "leaving Palace Jailer must not end its monarch-event duration"
        );

        game.set_monarch(Some(alice)).expect("checked designation/departure fixture");
        assert!(
            game.exile.iter().any(|id| game
                .object(*id)
                .is_some_and(|object| object.name == "Exiled Creature")),
            "the effect controller becoming monarch is not the duration event"
        );

        game.set_monarch(Some(bob)).expect("checked designation/departure fixture");
        game.process_pending_duration_end_returns(&mut crate::decision::SelectFirstDecisionMaker).expect("replacement operation must execute successfully in this scenario");
        assert!(game.exile.is_empty());
        let returned = game
            .battlefield
            .iter()
            .copied()
            .find(|id| {
                game.object(*id)
                    .is_some_and(|object| object.name == "Exiled Creature")
            })
            .expect("the exiled creature should return under its owner's control");
        assert_eq!(game.controller_of_id(returned), Some(bob));
    }
}
