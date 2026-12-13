//! Add mana of any color effect implementation.

use crate::effects::ManaProductionCapability as _;
use crate::color::Color;
use crate::effects::EffectExecutor;
use crate::effects::{ExecutionContext, ExecutionError};
use crate::game_state::GameState;
use crate::mana::ManaSymbol;
pub use ironsmith_core::AddManaOfAnyColorEffect;

crate::effect_defaults!(AddManaOfAnyColorEffect => AddManaOfAnyColorEffect;
    EffectStructure, TargetingCapability, CostCapability, PreparedActionCapability, EffectForecast
);

/// Effect that adds mana of any color(s) to a player's mana pool.
///
/// The player chooses the color of each mana independently (e.g., for "add two
/// mana of any color", the player could choose one red and one blue).
///
/// # Fields
///
/// * `amount` - Number of mana to add
/// * `player` - Which player receives the mana
///
/// # Example
///
/// ```ignore
/// // Add 2 mana of any color (can be different colors)
/// let effect = AddManaOfAnyColorEffect::you(2);
///
/// // Add X mana of any color
/// let effect = AddManaOfAnyColorEffect::you(Value::X);
/// ```
impl crate::effects::ManaProductionCapability for AddManaOfAnyColorEffect {
    fn mana_production(&self) -> Option<crate::mana_payment::program::ManaProduction<'_>> {
        use crate::mana_payment::program::ManaProduction;
        if self.available_colors_chosen_at_deck_construction {
            return Some(ManaProduction::DeckChosenColors {
                amount: &self.amount,
                player: &self.player,
            });
        }
        if let Some(card_name) = &self.available_colors_chosen_while_drafting_named {
            return Some(ManaProduction::DraftChosenColors {
                amount: &self.amount,
                card_name,
                player: &self.player,
            });
        }
        Some(ManaProduction::ChooseColors {
            amount: &self.amount,
            available: self
                .available_colors
                .as_deref()
                .unwrap_or(&crate::color::Color::ALL),
            same_color: false,
            distinct: self.distinct_colors,
            player: &self.player,
        })
    }

    fn directly_produces_mana(&self) -> bool {
        self.available_colors
            .as_ref()
            .is_none_or(|colors| !colors.is_empty())
    }

    fn producible_mana_symbols(
        &self,
        game: &GameState,
        source: crate::ids::ObjectId,
        controller: crate::ids::PlayerId,
    ) -> Option<Vec<ManaSymbol>> {
        if self.available_colors_chosen_at_deck_construction {
            let circled = game.deck_construction_chosen_colors(source);
            return Some(
                Color::ALL
                    .into_iter()
                    .filter(|color| circled.contains(*color))
                    .map(ManaSymbol::from_color)
                    .collect(),
            );
        }
        if let Some(card_name) = &self.available_colors_chosen_while_drafting_named {
            let drafted = game.draft_chosen_colors(controller, card_name);
            return Some(
                Color::ALL
                    .into_iter()
                    .filter(|color| drafted.contains(*color))
                    .map(ManaSymbol::from_color)
                    .collect(),
            );
        }
        let symbols = if let Some(colors) = &self.available_colors {
            colors
                .iter()
                .copied()
                .map(ManaSymbol::from_color)
                .collect::<Vec<_>>()
        } else {
            vec![
                ManaSymbol::White,
                ManaSymbol::Blue,
                ManaSymbol::Black,
                ManaSymbol::Red,
                ManaSymbol::Green,
            ]
        };
        Some(symbols)
    }
}

impl EffectExecutor for AddManaOfAnyColorEffect {
    #[crate::effects::project_effect_outcome]
    fn execute_with_outputs(
        &self,
        game: &mut GameState,
        ctx: &mut ExecutionContext,
    ) -> Result<crate::effects::CompletedEffectOutputs, ExecutionError> {
        use super::production_resolution::{execute_production, ManaOutputProjection, ManaChoiceMenu};
        if self.available_colors_chosen_while_drafting_named.is_some()
            || self.available_colors_chosen_at_deck_construction
        {
            return execute_production(
                self.mana_production().expect("mana production descriptor"),
                game,
                ctx,
                ManaOutputProjection::AuthoredCount,
                ManaChoiceMenu::AvailableColors,
            );
        }
        if let Some(filter) = &self.available_colors_among {
            // The colors are read as the effect resolves; the restricted
            // production then runs with exactly those colors.
            let objects = crate::effects::helpers::resolve_objects_from_spec(
                game,
                &crate::target::ChooseSpec::All(filter.clone()),
                ctx,
            )?;
            let mut colors = Vec::new();
            for id in objects {
                let Some(characteristics) = game
                    .try_current_characteristics(id)
                    .map_err(ExecutionError::ContinuousDiscovery)?
                else {
                    continue;
                };
                for color in Color::ALL {
                    if characteristics.colors.contains(color) && !colors.contains(&color) {
                        colors.push(color);
                    }
                }
            }
            let mut resolved = self.clone();
            resolved.available_colors_among = None;
            if colors.is_empty() {
                resolved.amount = crate::effect::Value::Fixed(0);
            }
            resolved.available_colors = Some(colors);
            return resolved.execute_with_outputs(game, ctx);
        }
        execute_production(self.mana_production().expect("mana production descriptor"),
            game, ctx, ManaOutputProjection::AuthoredCount, if self.available_colors.is_none() { ManaChoiceMenu::AnyColor } else { ManaChoiceMenu::AvailableColors })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ids::PlayerId;
    use crate::target::PlayerFilter;
    use crate::test_prelude::*;

    fn setup_game() -> GameState {
        crate::tests::test_helpers::setup_two_player_game()
    }

    #[test]
    fn test_add_mana_of_any_color_default() {
        let mut game = setup_game();
        let alice = PlayerId::from_index(0);
        let source = game.new_object_id();
        let mut ctx = ExecutionContext::new_default(source, alice);

        // new_default uses SelectFirstDecisionMaker, so unrestricted color
        // choices take the first color in WUBRG order.
        let effect = AddManaOfAnyColorEffect::you(2);
        let result = effect.execute(&mut game, &mut ctx).unwrap();

        assert_eq!(result.value, crate::effect::OutcomeValue::Count(2));
        assert_eq!(game.player(alice).unwrap().mana_pool.white, 2);
    }

    #[test]
    fn test_add_mana_of_any_color_zero() {
        let mut game = setup_game();
        let alice = PlayerId::from_index(0);
        let source = game.new_object_id();
        let mut ctx = ExecutionContext::new_default(source, alice);

        let effect = AddManaOfAnyColorEffect::you(0);
        let result = effect.execute(&mut game, &mut ctx).unwrap();

        assert_eq!(result.value, crate::effect::OutcomeValue::Count(0));
        assert_eq!(game.player(alice).unwrap().mana_pool.green, 0);
    }

    #[test]
    fn test_add_mana_of_any_color_variable() {
        let mut game = setup_game();
        let alice = PlayerId::from_index(0);
        let source = game.new_object_id();
        let mut ctx = ExecutionContext::new_default(source, alice).with_x(3);

        let effect = AddManaOfAnyColorEffect::you(Value::X);
        let result = effect.execute(&mut game, &mut ctx).unwrap();

        assert_eq!(result.value, crate::effect::OutcomeValue::Count(3));
        assert_eq!(game.player(alice).unwrap().mana_pool.white, 3);
    }

    #[test]
    fn test_add_mana_of_any_color_to_opponent() {
        let mut game = setup_game();
        let alice = PlayerId::from_index(0);
        let bob = PlayerId::from_index(1);
        let source = game.new_object_id();
        let mut ctx = ExecutionContext::new_default(source, alice);

        let effect = AddManaOfAnyColorEffect::new(2, PlayerFilter::Specific(bob));
        let result = effect.execute(&mut game, &mut ctx).unwrap();

        assert_eq!(result.value, crate::effect::OutcomeValue::Count(2));
        assert_eq!(game.player(alice).unwrap().mana_pool.green, 0);
        assert_eq!(game.player(bob).unwrap().mana_pool.white, 2);
    }

    #[test]
    fn test_add_mana_of_any_color_clone_box() {
        let effect = AddManaOfAnyColorEffect::you(1);
        let cloned = effect.clone_box();
        assert!(format!("{:?}", cloned).contains("AddManaOfAnyColorEffect"));
    }

    #[test]
    fn test_add_mana_of_any_color_restricted_defaults_to_allowed_color() {
        let mut game = setup_game();
        let alice = PlayerId::from_index(0);
        let source = game.new_object_id();
        let mut ctx = ExecutionContext::new_default(source, alice);

        let effect = AddManaOfAnyColorEffect::you_restricted(2, vec![Color::Red, Color::Green]);
        let result = effect.execute(&mut game, &mut ctx).unwrap();

        assert_eq!(result.value, crate::effect::OutcomeValue::Count(2));
        assert_eq!(game.player(alice).unwrap().mana_pool.red, 2);
        assert_eq!(game.player(alice).unwrap().mana_pool.green, 0);
    }

    #[test]
    fn test_add_mana_of_any_color_distinct_defaults_to_different_choices() {
        let mut game = setup_game();
        let alice = PlayerId::from_index(0);
        let source = game.new_object_id();
        let mut ctx = ExecutionContext::new_default(source, alice);

        let effect = AddManaOfAnyColorEffect::you_distinct(2);
        let result = effect.execute(&mut game, &mut ctx).unwrap();

        assert_eq!(result.value, crate::effect::OutcomeValue::Count(2));
        assert_eq!(game.player(alice).unwrap().mana_pool.white, 1);
        assert_eq!(game.player(alice).unwrap().mana_pool.blue, 1);
    }
}
