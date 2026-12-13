use crate::effect::{EffectOutcome, Restriction, Until};
use crate::effects::EffectExecutor;
use crate::effects::{ExecutionContext, ExecutionError};
use crate::game_state::GameState;
pub type RetainManaUntilEndOfTurnEffect = ironsmith_core::RetainManaUntilEndOfTurnEffect;

crate::effect_defaults!(RetainManaUntilEndOfTurnEffect => RetainManaUntilEndOfTurnEffect;
    EffectStructure, TargetingCapability, CostCapability, PreparedActionCapability, ManaProductionCapability, EffectForecast
);

impl EffectExecutor for RetainManaUntilEndOfTurnEffect {
    fn execute(
        &self,
        game: &mut GameState,
        ctx: &mut ExecutionContext,
    ) -> Result<EffectOutcome, ExecutionError> {
        let mut registration = crate::effects::restrictions::ResolvedRestrictions::new(
            vec![Restriction::lose_unspent_mana(self.player.clone(), self.color)],
            if self.until_end_of_combat {
                Until::EndOfCombat
            } else {
                Until::EndOfTurn
            },
        );
        // "that player" in a trigger (Shizuko, Caller of Autumn) binds the
        // event's player through the `__it__` tag, exactly as the mana
        // addition beside it resolves `IteratedPlayer`.
        registration.iterated_player = ctx.iteration.iterated_player.or_else(|| {
            ctx.get_tagged_players("__it__")
                .and_then(|players| players.first().copied())
        });
        // Refresh the restriction tracker now: the step's mana emptying reads
        // `retained_mana_scopes` without recomputing it (CR 500.4).
        registration.apply(game, ctx);
        Ok(EffectOutcome::resolved())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn retained_mana_keeps_its_iterated_player_after_the_binding_changes() {
        let mut game = crate::tests::test_helpers::setup_two_player_game();
        let a = crate::ids::PlayerId(0);
        let b = crate::ids::PlayerId(1);
        let source = game.new_object_id();
        let mut ctx = ExecutionContext::new_default(source, a);
        ctx.iteration.iterated_player = Some(b);
        RetainManaUntilEndOfTurnEffect::new(crate::target::PlayerFilter::IteratedPlayer)
            .execute(&mut game, &mut ctx).unwrap();
        ctx.iteration.iterated_player = Some(a);
        game.update_cant_effects();
        assert!(game.effect_store.cant_effects.retained_mana_scopes(b).unwrap().contains(&None));
        assert!(game.effect_store.cant_effects.retained_mana_scopes(a).is_none());
    }
}
