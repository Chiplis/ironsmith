//! Create emblem effect implementation.

use crate::ability::Ability;
use crate::effect::{EffectOutcome, EmblemDescription};
use crate::effects::EffectExecutor;
use crate::effects::{ExecutionContext, ExecutionError};
use crate::game_state::GameState;
use crate::object::Object;
use crate::zone::Zone;
pub type CreateEmblemEffect = ironsmith_core::CreateEmblemEffect<EmblemDescription>;

crate::effect_defaults!(CreateEmblemEffect => CreateEmblemEffect;
    TargetingCapability, CostCapability, ManaProductionCapability
);

/// Effect that creates an emblem for the controller.
///
/// Emblems are permanent game objects created by planeswalker ultimates.
/// They exist in the command zone and have abilities that function from there.
/// Emblems cannot be removed once created.
///
/// # Fields
///
/// * `emblem` - Description of the emblem to create
///
/// # Example
///
/// ```ignore
/// // Create an emblem with a static ability
/// let emblem = EmblemDescription::new("Elspeth", "Creatures you control get +2/+2")
///     .with_ability(ability);
/// let effect = CreateEmblemEffect::new(emblem);
/// ```
impl crate::effects::EffectStructure for CreateEmblemEffect {
    fn visit_child_effects(&self, visitor: &mut dyn FnMut(&crate::effect::Effect)) {
        for ability in &self.emblem.abilities {
            crate::ability::visit_owned_effects(ability, visitor);
        }
    }
}

impl crate::effects::PreparedActionCapability for CreateEmblemEffect {
    fn supports_simultaneous_player_action(&self) -> bool {
        true
    }

    fn prepare_simultaneous_player_action(
        &self,
        _game: &GameState,
        ctx: &mut ExecutionContext,
    ) -> Result<Box<dyn crate::effects::SimultaneousEffectProposal>, ExecutionError> {
        Ok(Box::new(crate::effects::DeferredPlayerActionProposal {
            effect: crate::effect::Effect::new(self.clone()),
            iterated_player: ctx.iteration.iterated_player,
        }))
    }
}

impl crate::effects::EffectForecast for CreateEmblemEffect {
    fn forecast_children(&self) -> crate::effects::ForecastChildren {
        crate::effects::ForecastChildren::Deferred
    }
}

impl EffectExecutor for CreateEmblemEffect {
    fn execute(
        &self,
        game: &mut GameState,
        ctx: &mut ExecutionContext,
    ) -> Result<EffectOutcome, ExecutionError> {
        let id = game.new_object_id();

        // Convert emblem abilities to have Command zone as their functional zone
        let abilities: Vec<Ability> = self
            .emblem
            .abilities
            .iter()
            .map(|ab|ctx.bind_definition_scope_ability(ab.clone().in_zones(vec![Zone::Command])))
            .collect::<Result<_,_>>()?;

        // Create emblem using the proper constructor
        let owner = ctx.iteration.iterated_player.unwrap_or(ctx.controller);
        let emblem_obj = Object::new_emblem(id, owner, self.emblem.name.to_string(), abilities);

        // "You may play cards exiled with Tibalt, Cosmic Impostor" on an
        // emblem Tibalt created: the emblem's linked pool is its creator's
        // cards exiled with it, including ones exiled later and after the
        // creator leaves the battlefield (CR 607.2a, 406.6).
        let reads_creator_exile_pool = self.emblem.abilities.iter().any(|ability| {
            let crate::ability::AbilityKind::Static(static_ability) = &ability.kind else {
                return false;
            };
            static_ability.grant_spec().is_some_and(|spec| {
                spec.filter.tagged_constraints.iter().any(|constraint| {
                    constraint.tag.as_str() == crate::tag::SOURCE_EXILED_TAG
                })
            })
        });

        // add_object handles adding to command_zone for Zone::Command
        game.add_object(emblem_obj);
        // The static effects of the new emblem use its timestamp on entry
        // to the command zone, including against existing PT setters.
        game.effect_store.continuous_effects.record_entry(id);
        if let Some(creator) = ctx.linked_exile_owner.clone() {
            game.bind_created_emblem_linked_pair(id, creator);
        }
        if reads_creator_exile_pool {
            game.alias_exiled_with_source_links(id, ctx.source);
        }

        let stable_ids = game
            .object(id)
            .map(|obj| vec![obj.stable_id])
            .unwrap_or_default();
        game.record_ui_effect_event(
            "emblem",
            Some(owner),
            None,
            stable_ids,
            None,
            Some(self.emblem.name.to_string()),
        );

        Ok(EffectOutcome::with_objects(vec![id]))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ability::AbilityKind;
    use crate::ids::PlayerId;
    use crate::static_abilities::StaticAbility;

    fn setup_game() -> GameState {
        crate::tests::test_helpers::setup_two_player_game()
    }

    #[test]
    fn test_create_emblem_basic() {
        let mut game = setup_game();
        let alice = PlayerId::from_index(0);
        let source = game.new_object_id();
        let mut ctx = ExecutionContext::new_default(source, alice);

        let emblem = EmblemDescription::new("Test Emblem", "You have hexproof.");
        let effect = CreateEmblemEffect::new(emblem);
        let result = effect.execute(&mut game, &mut ctx).unwrap();

        // Should return Objects with the emblem ID
        if let crate::effect::OutcomeValue::Objects(ids) = result.value {
            assert_eq!(ids.len(), 1);
            let emblem_id = ids[0];

            // Emblem should be in command zone
            assert!(game.command_zone.contains(&emblem_id));

            // Check emblem properties
            let obj = game.object(emblem_id).unwrap();
            assert_eq!(obj.name, "Test Emblem");
            assert_eq!(obj.zone, Zone::Command);
            assert_eq!(game.controller_of(obj), alice);
        } else {
            panic!("Expected Objects result");
        }
    }

    #[test]
    fn test_create_emblem_with_ability() {
        let mut game = setup_game();
        let alice = PlayerId::from_index(0);
        let source = game.new_object_id();
        let mut ctx = ExecutionContext::new_default(source, alice);

        // Create an emblem with a static ability
        let ability = Ability {
            kind: AbilityKind::Static(StaticAbility::hexproof()),
            designations: Default::default(),
            functional_zones: vec![Zone::Battlefield], // Will be converted to Command
        };
        let emblem =
            EmblemDescription::new("Teferi Emblem", "You have hexproof.").with_ability(ability);

        let effect = CreateEmblemEffect::new(emblem);
        let result = effect.execute(&mut game, &mut ctx).unwrap();

        if let crate::effect::OutcomeValue::Objects(ids) = result.value {
            let emblem_id = ids[0];
            let obj = game.object(emblem_id).unwrap();

            // Ability should be present with Command zone functional
            assert_eq!(obj.abilities.len(), 1);
            assert!(obj.abilities[0].functional_zones.contains(&Zone::Command));
        } else {
            panic!("Expected Objects result");
        }
    }

    #[test]
    fn test_create_emblem_controller() {
        let mut game = setup_game();
        let alice = PlayerId::from_index(0);
        let bob = PlayerId::from_index(1);
        let source = game.new_object_id();

        // Bob creates the emblem (as controller)
        let mut ctx = ExecutionContext::new_default(source, bob);

        let emblem = EmblemDescription::new("Bob's Emblem", "Test");
        let effect = CreateEmblemEffect::new(emblem);
        let result = effect.execute(&mut game, &mut ctx).unwrap();

        if let crate::effect::OutcomeValue::Objects(ids) = result.value {
            let emblem_id = ids[0];
            let obj = game.object(emblem_id).unwrap();
            // Controller should be Bob
            assert_eq!(game.controller_of(obj), bob);
            // Alice doesn't control it
            assert_ne!(game.controller_of(obj), alice);
        } else {
            panic!("Expected Objects result");
        }
    }

    #[test]
    fn test_create_emblem_clone_box() {
        let emblem = EmblemDescription::new("Test", "Text");
        let effect = CreateEmblemEffect::new(emblem);
        let cloned = effect.clone_box();
        assert!(format!("{:?}", cloned).contains("CreateEmblemEffect"));
    }
}

#[cfg(test)]
mod linked_pair_tests;
