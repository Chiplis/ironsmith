//! Shuffle hand and graveyard into library effect implementation.

use crate::effects::{CompletedEffectOutputs, EffectExecutor, ShuffleObjectsIntoLibraryEffect, SimultaneousEffectProposal};
use crate::effects::helpers::resolve_player_filter;
use crate::effects::{ExecutionContext, ExecutionError};
#[cfg(test)]
use crate::events::ShuffleLibraryEvent;
use crate::game_state::GameState;
use crate::snapshot::ObjectSnapshot;
use crate::target::{ChooseSpec, PlayerFilter};

const MOVING: &str = "__shuffle_union";

#[cfg(test)]
use crate::zone::Zone;

/// Effect that moves all cards from a player's hand and graveyard to their library, then shuffles.
#[derive(Debug, Clone, PartialEq, Hash)]
pub struct ShuffleHandAndGraveyardIntoLibraryEffect {
    /// Which player's hand, graveyard, and library to use.
    pub player: PlayerFilter,
    /// Also move permanents owned by that player from the battlefield.
    pub include_owned_permanents: bool,
}

impl ShuffleHandAndGraveyardIntoLibraryEffect {
    /// Create a new effect for the provided player filter.
    pub fn new(player: PlayerFilter) -> Self {
        Self {
            player,
            include_owned_permanents: false,
        }
    }

    /// Include permanents the player owns as well as their hand and graveyard.
    pub fn including_owned_permanents(player: PlayerFilter) -> Self {
        Self {
            player,
            include_owned_permanents: true,
        }
    }

    fn instruction(
        &self,
        game: &GameState,
        ctx: &ExecutionContext,
    ) -> Result<(ShuffleObjectsIntoLibraryEffect, Vec<ObjectSnapshot>), ExecutionError> {
        let player_id = resolve_player_filter(game, &self.player, ctx)?;

        let (hand_cards, graveyard_cards) = game
            .player(player_id)
            .map(|player| (player.hand.clone(), player.graveyard.clone()))
            .unwrap_or_default();
        let owned_permanents = if self.include_owned_permanents {
            game.battlefield
                .iter()
                .copied()
                .filter(|object_id| {
                    game.object(*object_id)
                        .is_some_and(|object| object.owner == player_id)
                        && ctx.simultaneous_zone_destination(*object_id)
                            .is_none_or(|zone| zone == crate::zone::Zone::Library)
                })
                .collect::<Vec<_>>()
        } else {
            Vec::new()
        };

        let objects = hand_cards
            .into_iter()
            .chain(graveyard_cards)
            .chain(owned_permanents)
            .filter_map(|id| crate::snapshot::ObjectSnapshot::from_object_id(game, id))
            .collect();
        let mut instruction = ShuffleObjectsIntoLibraryEffect::new(
            ChooseSpec::Tagged(MOVING.into()),
            PlayerFilter::Specific(player_id),
        );
        instruction.shuffle_subject_library = true;
        Ok((instruction, objects))
    }
}

crate::effect_defaults!(ShuffleHandAndGraveyardIntoLibraryEffect => ShuffleHandAndGraveyardIntoLibraryEffect;
    EffectStructure, TargetingCapability, CostCapability, ManaProductionCapability, EffectForecast
);

impl crate::effects::PreparedActionCapability for ShuffleHandAndGraveyardIntoLibraryEffect {
    fn supports_simultaneous_player_action(&self) -> bool {
        true
    }

    fn prepare_simultaneous_player_action(
        &self,
        game: &GameState,
        ctx: &mut ExecutionContext,
    ) -> Result<Box<dyn SimultaneousEffectProposal>, ExecutionError> {
        let (instruction, objects) = self.instruction(game, ctx)?;
        ctx.with_object_tag(MOVING, objects, |ctx| {
            instruction.prepare_simultaneous_player_action(game, ctx)
        })
    }
}

impl EffectExecutor for ShuffleHandAndGraveyardIntoLibraryEffect {
    #[crate::effects::project_effect_outcome]
    fn execute_with_outputs(
        &self,
        game: &mut GameState,
        ctx: &mut ExecutionContext,
    ) -> Result<CompletedEffectOutputs, ExecutionError> {
        let (instruction, objects) = self.instruction(game, ctx)?;
        ctx.with_object_tag(MOVING, objects, |ctx| {
            instruction.execute_child_with_outputs(game, ctx)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::card::CardBuilder;
    use crate::effects::ExecutionContext;
    use crate::ids::{CardId, PlayerId};

    fn setup_game() -> GameState {
        crate::tests::test_helpers::setup_two_player_game()
    }

    fn create_card_in_zone(
        game: &mut GameState,
        owner: PlayerId,
        zone: Zone,
        name: &str,
    ) -> crate::ids::ObjectId {
        let card = CardBuilder::new(CardId::from_raw(game.new_object_id().0 as u32), name)
            .card_types(vec![crate::types::CardType::Creature])
            .build();
        game.create_object_from_card(&card, owner, zone)
    }

    #[test]
    fn shuffle_hand_and_graveyard_into_library_moves_all_cards() {
        let mut game = setup_game();
        let alice = PlayerId::from_index(0);
        create_card_in_zone(&mut game, alice, Zone::Hand, "Hand Card");
        create_card_in_zone(&mut game, alice, Zone::Graveyard, "Grave Card");
        create_card_in_zone(&mut game, alice, Zone::Library, "Library Card");

        let source = game.new_object_id();
        let mut ctx = ExecutionContext::new_default(source, alice);
        let effect = ShuffleHandAndGraveyardIntoLibraryEffect::new(PlayerFilter::You);
        effect
            .execute(&mut game, &mut ctx)
            .expect("shuffle-hand-and-graveyard effect should resolve");

        let player = game.player(alice).expect("player should exist");
        assert!(player.hand.is_empty());
        assert!(player.graveyard.is_empty());
        assert_eq!(player.library.len(), 3);
    }

    #[test]
    fn shuffle_hand_and_graveyard_into_library_emits_shuffle_event() {
        let mut game = setup_game();
        let alice = PlayerId::from_index(0);
        create_card_in_zone(&mut game, alice, Zone::Hand, "Hand Card");
        create_card_in_zone(&mut game, alice, Zone::Library, "Library A");
        create_card_in_zone(&mut game, alice, Zone::Library, "Library B");

        let source = game.new_object_id();
        let mut ctx = ExecutionContext::new_default(source, alice);
        let before = game.irreversible_random_count();
        let effect = ShuffleHandAndGraveyardIntoLibraryEffect::new(PlayerFilter::You);
        let outcome = effect
            .execute(&mut game, &mut ctx)
            .expect("shuffle-hand-and-graveyard effect should resolve");

        assert_eq!(game.irreversible_random_count(), before + 1);
        assert!(
            outcome
                .events
                .iter()
                .any(|event| event.downcast::<ShuffleLibraryEvent>().is_some())
        );
    }

    #[test]
    fn including_owned_permanents_moves_owned_but_not_controlled_permanents() {
        let mut game = setup_game();
        let alice = PlayerId::from_index(0);
        let bob = PlayerId::from_index(1);
        let alice_permanent = create_card_in_zone(&mut game, alice, Zone::Battlefield, "Alice's");
        let bob_permanent = create_card_in_zone(&mut game, bob, Zone::Battlefield, "Bob's");
        game.set_current_controller(alice_permanent, bob).expect("finite controller fixture must refresh successfully");
        game.set_current_controller(bob_permanent, alice).expect("finite controller fixture must refresh successfully");

        let source = game.new_object_id();
        let mut ctx = ExecutionContext::new_default(source, alice);
        ShuffleHandAndGraveyardIntoLibraryEffect::including_owned_permanents(PlayerFilter::You)
            .execute(&mut game, &mut ctx)
            .expect("combined shuffle should resolve");

        assert!(game.object(alice_permanent).is_none());
        assert!(
            game.object(bob_permanent)
                .is_some_and(|object| object.zone == Zone::Battlefield)
        );
        assert_eq!(game.player(alice).expect("alice").library.len(), 1);
    }
}
