//! Shuffle library effect implementation.

use crate::effect::EffectOutcome;
use crate::effects::EffectExecutor;
use crate::effects::helpers::resolve_player_filter;
use crate::effects::{ExecutionContext, ExecutionError};
use crate::events::ShuffleLibraryEvent;
use crate::game_state::GameState;
use crate::target::ChooseSpec;
use crate::triggers::TriggerEvent;
pub use ironsmith_core::ShuffleLibraryEffect;

#[derive(Debug, Clone)]
struct ShuffleLibraryAction {
    player: crate::ids::PlayerId,
    // Internal insertion order, bottom-to-top. These cards are excluded from
    // randomization and restored at the original instruction's boundary.
    retained: Vec<crate::ids::ObjectId>,
    position_from_top: usize,
    reason: String,
}

crate::effect_defaults!(ShuffleLibraryAction => ShuffleLibraryAction;
    EffectStructure, TargetingCapability, CostCapability, PreparedActionCapability, ManaProductionCapability, EffectForecast
);

impl EffectExecutor for ShuffleLibraryAction {
    #[crate::effects::project_effect_outcome]
    fn execute_with_outputs(
        &self,
        game: &mut GameState,
        ctx: &mut ExecutionContext,
    ) -> Result<crate::effects::CompletedEffectOutputs, ExecutionError> {
        if ctx.decision_maker.awaiting_choice() {
            return Ok(crate::effects::CompletedEffectOutputs::aggregate_only(
                EffectOutcome::resolved(),
            ));
        }
        if game.player(self.player).is_none() {
            return Err(ExecutionError::PlayerNotFound(self.player));
        }
        ctx.library_search_groups.shuffled(self.player);
        let outputs = commit_library_shuffle_with_outputs(
            game,
            self.player,
            self.player,
            &self.retained,
            self.position_from_top,
            &self.reason,
            ctx.cause.clone(),
            |_| ctx.provenance,
        );
        // CR 701.20d: revealed cards that are reordered stop being revealed
        // and become new objects.
        let revealed: Vec<crate::ids::ObjectId> = ctx
            .get_tagged_all(crate::effects::PUBLIC_REVEALED_TAG)
            .map(|snapshots| {
                snapshots
                    .iter()
                    .map(|snapshot| snapshot.object_id)
                    .filter(|id| !self.retained.contains(id))
                    .collect()
            })
            .unwrap_or_default();
        for id in revealed {
            let in_library = game
                .player(self.player)
                .is_some_and(|player| player.library.contains(&id));
            if in_library {
                game.reidentify_reordered_library_card(id);
            }
        }
        Ok(outputs)
    }
}

/// Commit one shuffle original and its observation. The enclosing instruction
/// owns player validation and batching; provenance is supplied after the RNG
/// operation so native compound callers retain their existing event ordering.
#[allow(clippy::too_many_arguments)]
pub(crate) fn commit_library_shuffle(
    game: &mut GameState,
    player: crate::ids::PlayerId,
    retained: &[crate::ids::ObjectId],
    position_from_top: usize,
    reason: &str,
    cause: crate::events::cause::EventCause,
    provenance: impl FnOnce(&mut GameState) -> crate::provenance::ProvNodeId,
) -> EffectOutcome {
    commit_library_shuffle_with_outputs(
        game,
        player,
        player,
        retained,
        position_from_top,
        reason,
        cause,
        provenance,
    )
    .into_outcome()
}

/// The native randomization owner returns its actual original completion.
/// Scalar and recorded callers project this packet without replaying RNG.
#[allow(clippy::too_many_arguments)]
pub(crate) fn commit_library_shuffle_with_outputs(
    game: &mut GameState,
    player: crate::ids::PlayerId,
    shuffler: crate::ids::PlayerId,
    retained: &[crate::ids::ObjectId],
    position_from_top: usize,
    reason: &str,
    cause: crate::events::cause::EventCause,
    provenance: impl FnOnce(&mut GameState) -> crate::provenance::ProvNodeId,
) -> crate::effects::CompletedEffectOutputs {
    if retained.is_empty() {
        game.shuffle_player_library(player);
    } else {
        game.shuffle_library_except_then_insert_from_top(
            player,
            retained,
            position_from_top,
            reason,
        );
    }
    let provenance = provenance(game);
    crate::effects::CompletedEffectOutputs::aggregate_only(EffectOutcome::resolved().with_event(
        TriggerEvent::new_with_provenance(ShuffleLibraryEvent::by(shuffler, player, cause), provenance),
    ))
}

/// One owner for randomization and its completion observation, including
/// search instructions that retain selected cards outside the shuffled set.
pub(crate) fn shuffle_library(
    game: &mut GameState,
    ctx: &mut ExecutionContext,
    player: crate::ids::PlayerId,
    retained: &[crate::ids::ObjectId],
    position_from_top: usize,
    reason: &str,
) -> Result<EffectOutcome, ExecutionError> {
    shuffle_library_with_outputs(game, ctx, player, retained, position_from_top, reason)
        .map(crate::effects::CompletedEffectOutputs::into_outcome)
}

/// Preserve the actual shuffle packet through the same semantic owner.
pub(crate) fn shuffle_library_with_outputs(
    game: &mut GameState,
    ctx: &mut ExecutionContext,
    player: crate::ids::PlayerId,
    retained: &[crate::ids::ObjectId],
    position_from_top: usize,
    reason: &str,
) -> Result<crate::effects::CompletedEffectOutputs, ExecutionError> {
    let action = crate::effect::Effect::new(ShuffleLibraryAction {
        player,
        retained: retained.to_vec(),
        position_from_top,
        reason: reason.into(),
    });
    crate::effects::execute_effect_with_outputs(game, &action, ctx)
}

crate::effect_defaults!(ShuffleLibraryEffect => ShuffleLibraryEffect;
    EffectStructure, CostCapability, ManaProductionCapability, EffectForecast
);

/// Effect that shuffles a player's library.
///
/// # Fields
///
/// * `player` - Which player's library to shuffle
///
/// # Example
///
/// ```ignore
/// // Shuffle your library
/// let effect = ShuffleLibraryEffect::you();
/// ```
impl crate::effects::TargetingCapability for ShuffleLibraryEffect {
    fn get_target_spec(&self) -> Option<&ChooseSpec> {
        self.target_spec.as_ref()
    }

    fn target_description(&self) -> &'static str {
        "player to shuffle"
    }
}

impl crate::effects::PreparedActionCapability for ShuffleLibraryEffect {
    fn supports_simultaneous_player_action(&self) -> bool {
        true
    }

    fn prepare_simultaneous_player_action(
        &self,
        game: &GameState,
        ctx: &mut ExecutionContext,
    ) -> Result<Box<dyn crate::effects::SimultaneousEffectProposal>, ExecutionError> {
        Ok(Box::new(ShuffleProposal {
            players: shuffle_players(self, game, ctx)?,
        }))
    }
}

impl EffectExecutor for ShuffleLibraryEffect {
    #[crate::effects::project_effect_outcome]
    fn execute_with_outputs(
        &self,
        game: &mut GameState,
        ctx: &mut ExecutionContext,
    ) -> Result<crate::effects::CompletedEffectOutputs, ExecutionError> {
        shuffle_players_with_outputs(game, ctx, shuffle_players(self, game, ctx)?)
    }
}

fn shuffle_players_with_outputs(
    game: &mut GameState,
    ctx: &mut ExecutionContext,
    players: Vec<crate::ids::PlayerId>,
) -> Result<crate::effects::CompletedEffectOutputs, ExecutionError> {
    if let [player] = players.as_slice() {
        return shuffle_library_with_outputs(game, ctx, *player, &[], 1, "library shuffled");
    }
    let mut children = Vec::with_capacity(players.len());
    for player in players {
        children.push(shuffle_library_with_outputs(
            game,
            ctx,
            player,
            &[],
            1,
            "library shuffled",
        )?);
    }
    Ok(crate::effects::CompletedEffectOutputs::from_children(
        children,
        EffectOutcome::aggregate,
    ))
}

fn shuffle_players(
    effect: &ShuffleLibraryEffect,
    game: &GameState,
    ctx: &ExecutionContext,
) -> Result<Vec<crate::ids::PlayerId>, ExecutionError> {
    let crate::target::PlayerFilter::OwnerOf(crate::target::ObjectRef::Tagged(tag)) =
        &effect.player
    else {
        return Ok(vec![resolve_player_filter(game, &effect.player, ctx)?]);
    };
    let Some(snapshots) = ctx.get_tagged_all(tag).filter(|cards| {
        !cards.is_empty()
            || crate::cards::is_sentence_helper_tag(tag.as_str(), "moved_to_owners_libraries")
    }) else {
        return Ok(vec![resolve_player_filter(game, &effect.player, ctx)?]);
    };
    let mut owners = Vec::new();
    for player in game.team_apnap_player_order() {
        if snapshots.iter().any(|snapshot| snapshot.owner == player) && !owners.contains(&player) {
            owners.push(player);
        }
    }
    for snapshot in snapshots {
        if !owners.contains(&snapshot.owner) {
            owners.push(snapshot.owner);
        }
    }
    Ok(owners)
}

/// Shuffling asks no choices and runs no replacement-added programs. Resolve
/// the player before any member of a simultaneous batch changes the world.
#[derive(Debug)]
struct ShuffleProposal {
    players: Vec<crate::ids::PlayerId>,
}
impl crate::effects::SimultaneousEffectProposal for ShuffleProposal {
    fn commit(
        self: Box<Self>,
        game: &mut GameState,
        ctx: &mut ExecutionContext,
    ) -> Result<EffectOutcome, ExecutionError> {
        self.commit_original_with_outputs(game, ctx)
            .map(|receipt| receipt.outcome.into_outcome())
    }

    fn commit_original_with_outputs(
        self: Box<Self>,
        game: &mut GameState,
        ctx: &mut ExecutionContext,
    ) -> Result<
        crate::effects::SimultaneousEffectCommit<crate::effects::CompletedEffectOutputs>,
        ExecutionError,
    > {
        shuffle_players_with_outputs(game, ctx, self.players)
            .map(crate::effects::SimultaneousEffectCommit::finished)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::card::CardBuilder;
    use crate::effects::ExecutionContext;
    use crate::ids::{CardId, PlayerId};
    use crate::zone::Zone;

    fn setup_game() -> GameState {
        crate::tests::test_helpers::setup_two_player_game()
    }

    fn create_library_card(game: &mut GameState, owner: PlayerId, name: &str) {
        let card = CardBuilder::new(CardId::new(), name).build();
        game.create_object_from_card(&card, owner, Zone::Library);
    }

    #[test]
    fn shuffle_library_emits_shuffle_event_for_singleton_library() {
        let mut game = setup_game();
        let alice = PlayerId::from_index(0);
        create_library_card(&mut game, alice, "Only Card");
        let source = game.new_object_id();
        let mut ctx = ExecutionContext::new_default(source, alice);

        let outcome = ShuffleLibraryEffect::you()
            .execute(&mut game, &mut ctx)
            .expect("shuffle should resolve");

        assert!(
            outcome.events.iter().any(|event| event
                .downcast::<ShuffleLibraryEvent>()
                .is_some_and(|shuffle| { shuffle.player == alice })),
            "single-card library shuffles should still emit a shuffle event"
        );
    }

    #[test]
    fn shuffle_library_emits_shuffle_event_for_empty_library() {
        let mut game = setup_game();
        let alice = PlayerId::from_index(0);
        let source = game.new_object_id();
        let mut ctx = ExecutionContext::new_default(source, alice);

        let outcome = ShuffleLibraryEffect::you()
            .execute(&mut game, &mut ctx)
            .expect("shuffle should resolve");

        assert!(
            outcome
                .events
                .iter()
                .any(|event| event.downcast::<ShuffleLibraryEvent>().is_some()),
            "empty-library shuffles should still emit a shuffle event"
        );
    }
}
