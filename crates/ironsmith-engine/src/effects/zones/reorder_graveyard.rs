//! Reorder graveyard effect implementation.

use crate::effect::EffectOutcome;
use crate::effects::EffectExecutor;
use crate::effects::helpers::resolve_player_filter;
use crate::effects::{ExecutionContext, ExecutionError};
use crate::game_state::GameState;
use crate::target::PlayerFilter;

/// Effect that lets a player reorder a player's graveyard.
///
/// Some older cards care about graveyard order and instruct a player to
/// "reorder your graveyard as you choose."
#[derive(Debug, Clone, PartialEq)]
pub struct ReorderGraveyardEffect {
    pub player: PlayerFilter,
    /// "Reorder your graveyard at random": a random permutation.
    pub at_random: bool,
}

impl ReorderGraveyardEffect {
    pub fn new(player: PlayerFilter) -> Self {
        Self {
            player,
            at_random: false,
        }
    }

    pub fn at_random(player: PlayerFilter) -> Self {
        Self {
            player,
            at_random: true,
        }
    }

    pub fn you() -> Self {
        Self::new(PlayerFilter::You)
    }
}

use crate::effects::cards::normalize_order_response;

crate::effect_defaults!(ReorderGraveyardEffect => ReorderGraveyardEffect;
    EffectStructure, TargetingCapability, CostCapability, PreparedActionCapability, ManaProductionCapability, EffectForecast
);

impl EffectExecutor for ReorderGraveyardEffect {
    fn execute(
        &self,
        game: &mut GameState,
        ctx: &mut ExecutionContext,
    ) -> Result<EffectOutcome, ExecutionError> {
        use crate::decisions::make_decision;
        use crate::decisions::specs::OrderGraveyardSpec;

        let player_id = resolve_player_filter(game, &self.player, ctx)?;
        let graveyard = game
            .player(player_id)
            .map(|p| p.graveyard.to_vec())
            .unwrap_or_default();

        if graveyard.len() <= 1 {
            return Ok(EffectOutcome::resolved());
        }
        if self.at_random {
            let mut shuffled = graveyard;
            game.shuffle_slice(&mut shuffled);
            if let Some(player) = game.player_mut(player_id) {
                player.graveyard = shuffled.into();
            }
            return Ok(EffectOutcome::resolved());
        }

        let spec = OrderGraveyardSpec::new(ctx.source, graveyard.clone());
        let ordered = make_decision(game, ctx.decision_maker, player_id, Some(ctx.source), spec);
        if ctx.decision_maker.awaiting_choice() {
            return Ok(EffectOutcome::count(0));
        }
        let ordered = normalize_order_response(ordered, &graveyard);

        if let Some(player) = game.player_mut(player_id) {
            player.graveyard = ordered.into();
        }

        Ok(EffectOutcome::resolved())
    }
}
