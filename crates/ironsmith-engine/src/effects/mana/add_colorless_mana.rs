//! Add colorless mana effect implementation.

use crate::effects::ManaProductionCapability as _;
use crate::effect::Value;
use crate::effects::EffectExecutor;
use crate::effects::{ExecutionContext, ExecutionError};
use crate::game_state::GameState;
use crate::mana::ManaSymbol;
use crate::target::PlayerFilter;

/// Effect that adds colorless mana to a player's mana pool.
///
/// # Fields
///
/// * `amount` - The amount of colorless mana to add (can be fixed or variable)
/// * `player` - Which player receives the mana
///
/// # Example
///
/// ```ignore
/// // Add 3 colorless mana
/// let effect = AddColorlessManaEffect::new(3, PlayerFilter::You);
/// ```
#[derive(Debug, Clone, PartialEq)]
pub struct AddColorlessManaEffect {
    /// The amount of colorless mana to add.
    pub amount: Value,
    /// Which player receives the mana.
    pub player: PlayerFilter,
}

impl AddColorlessManaEffect {
    /// Create a new add colorless mana effect.
    pub fn new(amount: impl Into<Value>, player: PlayerFilter) -> Self {
        Self {
            amount: amount.into(),
            player,
        }
    }

    /// Create an effect where you add colorless mana.
    pub fn you(amount: impl Into<Value>) -> Self {
        Self::new(amount, PlayerFilter::You)
    }
}

crate::effect_defaults!(AddColorlessManaEffect => AddColorlessManaEffect;
    EffectStructure, TargetingCapability, CostCapability, PreparedActionCapability, EffectForecast
);

impl crate::effects::ManaProductionCapability for AddColorlessManaEffect {
    fn mana_production(&self) -> Option<crate::mana_payment::program::ManaProduction<'_>> {
        use crate::mana_payment::program::ManaProduction;
        Some(ManaProduction::Repeated {
            symbols: &[ManaSymbol::Colorless],
            amount: &self.amount,
            player: &self.player,
        })
    }

    fn directly_produces_mana(&self) -> bool {
        true
    }

    fn producible_mana_symbols(
        &self,
        _game: &GameState,
        _source: crate::ids::ObjectId,
        _controller: crate::ids::PlayerId,
    ) -> Option<Vec<ManaSymbol>> {
        Some(vec![ManaSymbol::Colorless])
    }
}

impl EffectExecutor for AddColorlessManaEffect {
    #[crate::effects::project_effect_outcome]
    fn execute_with_outputs(
        &self,
        game: &mut GameState,
        ctx: &mut ExecutionContext,
    ) -> Result<crate::effects::CompletedEffectOutputs, ExecutionError> {
        use super::production_resolution::{execute_production, ManaOutputProjection, ManaChoiceMenu};
        execute_production(self.mana_production().expect("mana production descriptor"),
            game, ctx, ManaOutputProjection::Symbols, ManaChoiceMenu::AvailableColors)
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
    fn test_add_colorless_mana_fixed() {
        let mut game = setup_game();
        let alice = PlayerId::from_index(0);
        let source = game.new_object_id();
        let mut ctx = ExecutionContext::new_default(source, alice);

        let effect = AddColorlessManaEffect::you(3);
        let result = effect.execute(&mut game, &mut ctx).unwrap();

        assert_eq!(
            result.value,
            crate::effect::OutcomeValue::ManaAdded(vec![
                ManaSymbol::Colorless,
                ManaSymbol::Colorless,
                ManaSymbol::Colorless
            ])
        );
        assert_eq!(game.player(alice).unwrap().mana_pool.colorless, 3);
    }

    #[test]
    fn test_add_colorless_mana_zero() {
        let mut game = setup_game();
        let alice = PlayerId::from_index(0);
        let source = game.new_object_id();
        let mut ctx = ExecutionContext::new_default(source, alice);

        let effect = AddColorlessManaEffect::you(0);
        let result = effect.execute(&mut game, &mut ctx).unwrap();

        assert_eq!(result.value, crate::effect::OutcomeValue::ManaAdded(vec![]));
        assert_eq!(game.player(alice).unwrap().mana_pool.colorless, 0);
    }

    #[test]
    fn test_add_colorless_mana_negative_becomes_zero() {
        let mut game = setup_game();
        let alice = PlayerId::from_index(0);
        let source = game.new_object_id();
        let mut ctx = ExecutionContext::new_default(source, alice);

        let effect = AddColorlessManaEffect::new(Value::Fixed(-5), PlayerFilter::You);
        let result = effect.execute(&mut game, &mut ctx).unwrap();

        // Negative amounts are clamped to 0
        assert_eq!(result.value, crate::effect::OutcomeValue::ManaAdded(vec![]));
        assert_eq!(game.player(alice).unwrap().mana_pool.colorless, 0);
    }

    #[test]
    fn test_add_colorless_mana_x_value() {
        let mut game = setup_game();
        let alice = PlayerId::from_index(0);
        let source = game.new_object_id();
        let mut ctx = ExecutionContext::new_default(source, alice).with_x(4);

        let effect = AddColorlessManaEffect::new(Value::X, PlayerFilter::You);
        let result = effect.execute(&mut game, &mut ctx).unwrap();

        assert_eq!(
            result.value,
            crate::effect::OutcomeValue::ManaAdded(vec![
                ManaSymbol::Colorless,
                ManaSymbol::Colorless,
                ManaSymbol::Colorless,
                ManaSymbol::Colorless
            ])
        );
        assert_eq!(game.player(alice).unwrap().mana_pool.colorless, 4);
    }

    #[test]
    fn test_add_colorless_mana_to_opponent() {
        let mut game = setup_game();
        let alice = PlayerId::from_index(0);
        let bob = PlayerId::from_index(1);
        let source = game.new_object_id();
        let mut ctx = ExecutionContext::new_default(source, alice);

        let effect = AddColorlessManaEffect::new(2, PlayerFilter::Specific(bob));
        let result = effect.execute(&mut game, &mut ctx).unwrap();

        assert_eq!(
            result.value,
            crate::effect::OutcomeValue::ManaAdded(vec![
                ManaSymbol::Colorless,
                ManaSymbol::Colorless
            ])
        );
        assert_eq!(game.player(alice).unwrap().mana_pool.colorless, 0);
        assert_eq!(game.player(bob).unwrap().mana_pool.colorless, 2);
    }

    #[test]
    fn test_add_colorless_mana_clone_box() {
        let effect = AddColorlessManaEffect::you(2);
        let cloned = effect.clone_box();
        assert!(format!("{:?}", cloned).contains("AddColorlessManaEffect"));
    }
}
