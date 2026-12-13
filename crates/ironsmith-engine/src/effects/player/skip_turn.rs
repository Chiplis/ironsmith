//! Skip turn effect implementation.

use crate::effect::EffectOutcome;
use crate::effects::EffectExecutor;
use crate::effects::{ExecutionContext, ExecutionError};
use crate::game_state::GameState;
use crate::target::PlayerFilter;

/// Effect that causes a player to skip their next turn.
///
/// Marks the player to skip their next turn.
///
/// # Fields
///
/// * `player` - The player who skips their turn
///
/// # Example
///
/// ```ignore
/// // Target player skips their next turn
/// let effect = SkipTurnEffect::new(PlayerFilter::Opponent);
///
/// // Skip your next turn (cost of a powerful effect)
/// let effect = SkipTurnEffect::you();
/// ```
#[derive(Debug, Clone, PartialEq)]
pub struct SkipTurnEffect {
    /// The player who skips their turn.
    pub player: PlayerFilter,
}

impl SkipTurnEffect {
    /// Create a new skip turn effect.
    pub fn new(player: PlayerFilter) -> Self {
        Self { player }
    }

    /// The controller skips their next turn.
    pub fn you() -> Self {
        Self::new(PlayerFilter::You)
    }

    /// Target opponent skips their next turn.
    pub fn opponent() -> Self {
        Self::new(PlayerFilter::Opponent)
    }
}

crate::effect_defaults!(SkipTurnEffect => SkipTurnEffect;
    EffectStructure, TargetingCapability, CostCapability, PreparedActionCapability, ManaProductionCapability, EffectForecast
);

impl EffectExecutor for SkipTurnEffect {
    fn execute(
        &self,
        game: &mut GameState,
        ctx: &mut ExecutionContext,
    ) -> Result<EffectOutcome, ExecutionError> {
        super::skip_scheduled::execute_schedule_operation(
            game,
            ctx,
            &self.player,
            "skip_turn",
            super::skip_scheduled::ScheduleOperation::Skip {
                kind: ironsmith_core::ScheduledSkipKind::Turn,
                count: 1,
            },
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ids::PlayerId;

    fn setup_game() -> GameState {
        crate::tests::test_helpers::setup_two_player_game()
    }

    #[test]
    fn test_skip_turn() {
        let mut game = setup_game();
        let alice = PlayerId::from_index(0);
        let source = game.new_object_id();

        assert!(!game.turn_store.skip_next_turn.contains(&alice));

        let mut ctx = ExecutionContext::new_default(source, alice);
        let effect = SkipTurnEffect::you();
        let result = effect.execute(&mut game, &mut ctx).unwrap();

        assert_eq!(result.status, crate::effect::OutcomeStatus::Succeeded);
        assert!(game.turn_store.skip_next_turn.contains(&alice));
    }

    #[test]
    fn test_skip_turn_opponent() {
        let mut game = setup_game();
        let alice = PlayerId::from_index(0);
        let bob = PlayerId::from_index(1);
        let source = game.new_object_id();

        let mut ctx = ExecutionContext::new_default(source, alice);
        let effect = SkipTurnEffect::new(PlayerFilter::Specific(bob));
        let result = effect.execute(&mut game, &mut ctx).unwrap();

        assert_eq!(result.status, crate::effect::OutcomeStatus::Succeeded);
        assert!(!game.turn_store.skip_next_turn.contains(&alice));
        assert!(game.turn_store.skip_next_turn.contains(&bob));
    }

    #[test]
    fn test_skip_turn_accumulates_pending_skips() {
        let mut game = setup_game();
        let alice = PlayerId::from_index(0);
        let source = game.new_object_id();

        let mut ctx = ExecutionContext::new_default(source, alice);
        let effect = SkipTurnEffect::you();

        // Each resolved skip instruction replaces a separate future turn.
        effect.execute(&mut game, &mut ctx).unwrap();
        effect.execute(&mut game, &mut ctx).unwrap();

        assert!(game.turn_store.skip_next_turn.contains(&alice));
        assert_eq!(game.turn_store.skip_next_turn.pending(alice), 2);
        assert!(game.turn_store.skip_next_turn.remove(&alice));
        assert_eq!(game.turn_store.skip_next_turn.pending(alice), 1);
    }

    #[test]
    fn test_skip_turn_clone_box() {
        let effect = SkipTurnEffect::you();
        let cloned = effect.clone_box();
        assert!(format!("{:?}", cloned).contains("SkipTurnEffect"));
    }
}
