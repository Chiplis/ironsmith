//! Return from graveyard to hand effect implementation.

use super::movement_instruction::{SelectedZoneMovement, ZoneMovementInstruction};
use crate::effect::EffectOutcome;
use crate::effects::CompletedEffectOutputs;
use crate::effects::helpers::resolve_objects_for_effect;
use crate::effects::{CostExecutableEffect, CostValidationError, EffectExecutor};
use crate::effects::{ExecutionContext, ExecutionError};
use crate::events::processing::EventOutcome;
use crate::filter::ObjectFilterExt as _;
use crate::game_state::GameState;
use crate::target::ChooseSpec;
use crate::zone::Zone;
pub use ironsmith_core::ReturnFromGraveyardToHandEffect;

crate::effect_defaults!(ReturnFromGraveyardToHandEffect => ReturnFromGraveyardToHandEffect;
    EffectStructure, ManaProductionCapability
);

impl crate::effects::CostCapability for ReturnFromGraveyardToHandEffect {
    fn cost_choice_bindings(&self) -> crate::effects::CostChoiceBindings {
        crate::effects::CostChoiceBindings::from_spec(&self.target)
    }

    fn as_cost_executable(&self) -> Option<&dyn CostExecutableEffect> {
        Some(self)
    }
}

impl CostExecutableEffect for ReturnFromGraveyardToHandEffect {
    fn can_execute_as_cost(
        &self,
        game: &GameState,
        source: crate::ids::ObjectId,
        controller: crate::ids::PlayerId,
    ) -> Result<(), CostValidationError> {
        let mut dm = crate::decision::SelectFirstDecisionMaker;
        let mut ctx = ExecutionContext::new(source, controller, &mut dm);
        self.can_execute_as_cost_with_context(game, &mut ctx, crate::costs::PaymentReason::Effect)
    }

    fn can_execute_as_cost_with_context(
        &self,
        game: &GameState,
        ctx: &mut ExecutionContext,
        _reason: crate::costs::PaymentReason,
    ) -> Result<(), CostValidationError> {
        use crate::effects::helpers::{
            candidate_object_ids_for_filter, resolve_objects_from_spec, resolve_value,
        };

        // A resolving effect may do as much as possible, but an optional
        // payment must be possible in full before the player can accept it.
        let count = self.target.count();
        let required = if count.is_dynamic_x() && !count.is_up_to_dynamic_x() {
            if let Some(value) = self.target.count_value() {
                resolve_value(game, value, ctx)
                    .map_err(|err| CostValidationError::Other(format!("{err:?}")))?
                    .max(0) as usize
            } else {
                ctx.x_value.unwrap_or(0) as usize
            }
        } else {
            count.min
        };
        if required == 0 {
            return Ok(());
        }
        let candidates = match self.target.base() {
            ChooseSpec::Object(filter) if !self.target.is_target() && !filter.source => {
                candidate_object_ids_for_filter(game, filter, ctx)
            }
            _ => resolve_objects_from_spec(game, &self.target, ctx).map_err(|err| match err {
                ExecutionError::InvalidTarget => CostValidationError::NotEnoughObjects,
                _ => CostValidationError::Other(format!("{err:?}")),
            })?,
        };
        let available = candidates
            .into_iter()
            .filter(|&id| {
                game.object(id)
                    .is_some_and(|object| object.zone == Zone::Graveyard)
                    && !game.zone_move_is_prohibited(id, Zone::Hand)
            })
            .take(required)
            .count();
        if available < required {
            return Err(CostValidationError::NotEnoughObjects);
        }
        Ok(())
    }
}

impl crate::effects::TargetingCapability for ReturnFromGraveyardToHandEffect {
    fn get_target_spec(&self) -> Option<&ChooseSpec> {
        if self.random {
            None
        } else if self.target.is_target() {
            Some(&self.target)
        } else {
            None
        }
    }

    fn get_target_count(&self) -> Option<crate::effect::ChoiceCount> {
        if self.random {
            None
        } else if self.target.is_target() {
            Some(self.target.count())
        } else {
            None
        }
    }

    fn target_description(&self) -> &'static str {
        "card in graveyard to return"
    }
}

impl crate::effects::PreparedActionCapability for ReturnFromGraveyardToHandEffect {
    fn supports_simultaneous_player_action(&self) -> bool {
        true
    }

    fn prepare_simultaneous_player_action(
        &self,
        _game: &GameState,
        ctx: &mut ExecutionContext,
    ) -> Result<Box<dyn crate::effects::SimultaneousEffectProposal>, ExecutionError> {
        Ok(super::movement_instruction::prepare_movement_instruction(
            self.clone(),
            ctx,
        ))
    }
}

impl crate::effects::EffectForecast for ReturnFromGraveyardToHandEffect {
    fn result_action(&self) -> Option<crate::effect::PriorEffectAction> {
        Some(crate::effect::PriorEffectAction::Returned)
    }
}

impl EffectExecutor for ReturnFromGraveyardToHandEffect {
    #[crate::effects::project_effect_outcome]
    fn execute_with_outputs(
        &self,
        game: &mut GameState,
        ctx: &mut ExecutionContext,
    ) -> Result<CompletedEffectOutputs, ExecutionError> {
        super::movement_instruction::execute_movement_instruction(self.clone(), game, ctx)
    }
}

impl ZoneMovementInstruction for ReturnFromGraveyardToHandEffect {
    fn select(
        &self,
        game: &mut GameState,
        ctx: &mut ExecutionContext,
    ) -> Result<SelectedZoneMovement, ExecutionError> {
        let targets = if self.random {
            let ChooseSpec::Object(filter) = self.target.base() else {
                return Ok(SelectedZoneMovement::Finished(EffectOutcome::impossible()));
            };
            if filter.zone != Some(Zone::Graveyard) {
                return Ok(SelectedZoneMovement::Finished(EffectOutcome::impossible()));
            }
            let count = self.target.count();
            let requested = if count.is_dynamic_x() {
                if let Some(value) = self.target.count_value() {
                    crate::effects::helpers::resolve_value(game, value, ctx)?.max(0) as usize
                } else {
                    ctx.x_value.unwrap_or(0) as usize
                }
            } else {
                count.max.unwrap_or(count.min)
            };
            if requested == 0 {
                return Ok(SelectedZoneMovement::Finished(EffectOutcome::with_objects(
                    Vec::new(),
                )));
            }
            let filter_ctx = ctx.filter_context(game);
            let mut candidates = game
                .players
                .iter()
                .flat_map(|player| player.graveyard.iter().copied())
                .filter(|id| {
                    game.object(*id)
                        .is_some_and(|object| filter.matches(object, &filter_ctx, game))
                })
                .collect::<Vec<_>>();
            game.shuffle_slice(&mut candidates);
            candidates.truncate(requested);
            // The random result is public before the selected card moves
            // from a public graveyard to a hidden hand. Present the choice
            // without creating a separate card-revealed rules event.
            for &id in &candidates {
                if let Some(card) = game.object(id) {
                    for viewer in game.players.iter().filter(|p| p.is_in_game()) {
                        crate::effects::cards::public_reveal_view(
                            game, ctx.decision_maker, viewer.id, card.owner, ctx.source,
                            Zone::Graveyard, &[id], "Card chosen at random from the graveyard",
                        );
                    }
                }
            }
            candidates
        } else {
            match resolve_objects_for_effect(game, ctx, &self.target) {
                Ok(objects) => objects,
                Err(ExecutionError::InvalidTarget) => {
                    return Ok(SelectedZoneMovement::Finished(
                        EffectOutcome::target_invalid(),
                    ));
                }
                Err(error) => return Err(error),
            }
        };
        if ctx.decision_maker.awaiting_choice() {
            return Ok(SelectedZoneMovement::Finished(EffectOutcome::count(0)));
        }
        let requests = targets
            .into_iter()
            .filter(|id| {
                game.object(*id)
                    .is_some_and(|object| object.zone == Zone::Graveyard)
            })
            .map(|id| {
                super::PreparedZoneMove::capture(
                    game,
                    id,
                    Zone::Graveyard,
                    Zone::Hand,
                    ctx.cause.clone(),
                    None,
                )
            })
            .collect();

        let effect = self.clone();
        Ok(SelectedZoneMovement::moves(
            requests,
            move |game, _ctx, receipts, _pending_start| {
                let returned = receipts
                    .iter()
                    .filter_map(|(_, receipt)| match &receipt.original {
                        EventOutcome::Proceed(change) => change.new_object_id,
                        _ => None,
                    })
                    .collect::<Vec<_>>();
                if returned.is_empty() && !effect.random {
                    return Ok(EffectOutcome::target_invalid());
                }
                Ok(EffectOutcome::with_objects(returned.clone())
                    .with_affected_objects_from_game(game, returned))
            },
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::card::{CardBuilder, PowerToughness};
    use crate::events::zones::matchers::WouldGoToHandMatcher;
    use crate::ids::{CardId, ObjectId, PlayerId};
    use crate::mana::{ManaCost, ManaSymbol};
    use crate::object::Object;
    use crate::replacement::{ReplacementAction, ReplacementEffect};
    use crate::snapshot::ObjectSnapshot;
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

    fn create_creature_in_graveyard(game: &mut GameState, name: &str, owner: PlayerId) -> ObjectId {
        let id = game.new_object_id();
        let card = make_creature_card(id.0 as u32, name);
        let obj = Object::from_card(id, &card, owner, Zone::Graveyard);
        game.add_object(obj);
        id
    }

    #[test]
    fn graveyard_return_cost_requires_all_matching_movable_cards() {
        use crate::effect::{ChoiceCount, Restriction, Until};
        use crate::effects::CantEffect;
        use crate::filter::ObjectFilter;
        use crate::target::PlayerFilter;

        let mut game = setup_game();
        let alice = PlayerId(0);
        let source = game.new_object_id();
        let filter = ObjectFilter::creature()
            .in_zone(Zone::Graveyard)
            .owned_by(PlayerFilter::You);
        let cost = ReturnFromGraveyardToHandEffect::new(
            ChooseSpec::Object(filter).with_count(ChoiceCount::exactly(2)),
            false,
        );
        let payable = |game: &GameState| {
            crate::effects::CostCapability::can_execute_as_cost(&cost, game, source, alice)
        };
        create_creature_in_graveyard(&mut game, "Opponent's card", PlayerId(1));
        create_creature_in_graveyard(&mut game, "First", alice);
        assert!(matches!(
            payable(&game),
            Err(CostValidationError::NotEnoughObjects)
        ));
        create_creature_in_graveyard(&mut game, "Second", alice);
        assert!(payable(&game).is_ok());
        assert_eq!(game.players[0].graveyard.len(), 2);
        CantEffect::new(
            Restriction::MoveBetweenZones {
                from: Zone::Graveyard,
                to: Some(Zone::Hand),
                initial_state: None,
                cards_only: true,
            },
            Until::EndOfTurn,
        )
        .execute(&mut game, &mut ExecutionContext::new_default(source, alice))
        .unwrap();
        assert!(matches!(
            payable(&game),
            Err(CostValidationError::NotEnoughObjects)
        ));
    }

    #[test]
    fn test_return_tagged_target_without_ctx_targets() {
        let mut game = setup_game();
        let alice = PlayerId::from_index(0);
        let source = game.new_object_id();
        let creature_id = create_creature_in_graveyard(&mut game, "Eternal Witness", alice);
        let snapshot = ObjectSnapshot::from_object(game.object(creature_id).unwrap(), &game);

        let mut ctx = ExecutionContext::new_default(source, alice);
        ctx.tag_object("return_target", snapshot);

        let effect =
            ReturnFromGraveyardToHandEffect::new(ChooseSpec::Tagged("return_target".into()), false);
        let result = effect.execute(&mut game, &mut ctx).unwrap();

        let crate::effect::OutcomeValue::Objects(ids) = result.value else {
            panic!("Expected Objects result");
        };
        assert_eq!(ids.len(), 1);
        assert!(game.players[0].hand.contains(&ids[0]));
        assert!(game.players[0].graveyard.is_empty());
    }

    #[test]
    fn test_return_from_graveyard_to_hand_respects_replacement_effects() {
        let mut game = setup_game();
        let alice = PlayerId::from_index(0);
        let source = game.new_object_id();
        let creature_id = create_creature_in_graveyard(&mut game, "Reassembling Skeleton", alice);

        game.effect_store.replacement_effects.add_resolution_effect(
            ReplacementEffect::with_matcher(
                source,
                alice,
                WouldGoToHandMatcher::you(),
                ReplacementAction::ChangeDestination(Zone::Exile),
            ),
        );

        let mut ctx = ExecutionContext::new_default(source, alice);
        let effect =
            ReturnFromGraveyardToHandEffect::new(ChooseSpec::SpecificObject(creature_id), false);
        assert!(CostExecutableEffect::can_execute_as_cost(&effect, &game, source, alice).is_ok());
        let result = effect.execute(&mut game, &mut ctx).unwrap();

        let crate::effect::OutcomeValue::Objects(ids) = result.value else {
            panic!("Expected Objects result");
        };
        assert_eq!(ids.len(), 1);
        assert!(game.players[0].hand.is_empty());
        assert!(game.players[0].graveyard.is_empty());
        assert!(game.exile.contains(&ids[0]));
    }
}
