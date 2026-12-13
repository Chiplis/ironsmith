//! Exile-instead-of-graveyard replacement effect implementation.

use crate::effect::EffectOutcome;
use crate::effects::helpers::resolve_player_filter;
use crate::effects::{ApplyReplacementEffect, EffectExecutor};
use crate::effects::{ExecutionContext, ExecutionError};
use crate::events::zones::matchers::WouldGoToGraveyardMatcher;
use crate::game_state::GameState;
use crate::replacement::{ReplacementAction, ReplacementEffect};
use crate::target::{ObjectFilter, PlayerFilter};
use crate::zone::Zone;
pub use ironsmith_core::ExileInsteadOfGraveyardEffect;

crate::effect_defaults!(ExileInsteadOfGraveyardEffect => ExileInsteadOfGraveyardEffect;
    EffectStructure, TargetingCapability, CostCapability, PreparedActionCapability, ManaProductionCapability, EffectForecast
);

/// Effect that exiles cards that would go to a player's graveyard this turn.
impl EffectExecutor for ExileInsteadOfGraveyardEffect {
    fn execute(
        &self,
        game: &mut GameState,
        ctx: &mut ExecutionContext,
    ) -> Result<EffectOutcome, ExecutionError> {
        let player_id = resolve_player_filter(game, &self.player, ctx)?;

        // "If a card would be put into your graveyard": a token isn't a card
        // (CR 108.2, 111.1), so dying tokens still reach the graveyard.
        let replacement = ReplacementEffect::with_matcher(
            ctx.source,
            ctx.controller,
            WouldGoToGraveyardMatcher::new(
                ObjectFilter::default()
                    .owned_by(PlayerFilter::Specific(player_id))
                    .nontoken(),
            ),
            ReplacementAction::ChangeDestination(Zone::Exile),
        );

        let apply = ApplyReplacementEffect::until_end_of_turn(replacement);
        let registration = apply.execute_child(game, ctx)?;
        Ok(EffectOutcome::aggregate_with_primary_result(
            EffectOutcome::resolved(),
            [registration],
        ))
    }
}
