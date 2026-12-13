//! Skip each remaining combat phase this turn.

use crate::effect::EffectOutcome;
use crate::effects::{EffectExecutor, ExecutionContext, ExecutionError};
use crate::game_state::GameState;
#[cfg(test)]
use crate::game_state::Phase;
use crate::target::PlayerFilter;

#[derive(Debug, Clone, PartialEq)]
pub struct SkipCombatPhasesThisTurnEffect {
    pub player: PlayerFilter,
}

impl SkipCombatPhasesThisTurnEffect {
    pub fn new(player: PlayerFilter) -> Self {
        Self { player }
    }
}

crate::effect_defaults!(SkipCombatPhasesThisTurnEffect => SkipCombatPhasesThisTurnEffect;
    EffectStructure, TargetingCapability, CostCapability, PreparedActionCapability, ManaProductionCapability, EffectForecast
);

impl EffectExecutor for SkipCombatPhasesThisTurnEffect {
    fn execute(
        &self,
        game: &mut GameState,
        ctx: &mut ExecutionContext,
    ) -> Result<EffectOutcome, ExecutionError> {
        super::skip_scheduled::execute_schedule_operation(
            game,
            ctx,
            &self.player,
            "skip_combat_phases_this_turn",
            super::skip_scheduled::ScheduleOperation::CombatPhasesThisTurn,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ids::PlayerId;
    use crate::turn::advance_phase;

    #[test]
    fn skips_all_remaining_combat_phases_this_turn() {
        let mut game = crate::tests::test_helpers::setup_two_player_game();
        let alice = PlayerId::from_index(0);
        let source = game.new_object_id();
        game.turn.active_player = alice;
        game.turn.phase = Phase::FirstMain;

        let mut ctx = ExecutionContext::new_default(source, alice);
        SkipCombatPhasesThisTurnEffect::new(PlayerFilter::Specific(alice))
            .execute(&mut game, &mut ctx)
            .expect("effect resolves");

        advance_phase(&mut game).expect("normal combat should be skipped");
        assert_eq!(game.turn.phase, Phase::NextMain);

        game.turn.phase = Phase::FirstMain;
        game.turn.step = None;
        game.turn_store.additional_phases.push(Phase::Combat);
        advance_phase(&mut game).expect("additional combat should also be skipped");
        assert_eq!(game.turn.phase, Phase::NextMain);
    }
}
