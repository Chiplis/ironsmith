//! TargetOnly effect implementation.
//!
//! This effect resolves a target and does nothing else. It exists for cards
//! whose rules text only establishes a target (e.g., "Target permanent.").

use crate::effect::EffectOutcome;
use crate::effects::helpers::{resolve_objects_for_effect, resolve_players_from_spec};
use crate::effects::{EffectExecutor, TargetReusePolicy};
use crate::effects::{ExecutionContext, ExecutionError};
use crate::game_state::GameState;
use crate::target::ChooseSpec;
pub use ironsmith_core::TargetOnlyEffect;

crate::effect_defaults!(TargetOnlyEffect => TargetOnlyEffect;
    EffectStructure, CostCapability, PreparedActionCapability, ManaProductionCapability, EffectForecast
);

impl crate::effects::TargetingCapability for TargetOnlyEffect {
    fn get_target_spec(&self) -> Option<&ChooseSpec> {
        // A synthetic binding can name the host of an attachment chosen
        // during resolution. A count on a bare object filter isn't a target.
        if !self.explicit_declaration
            && matches!(self.target.base(), ChooseSpec::Object(_))
            && crate::effects::composition::bounded_choice_pool(&self.target).is_some()
        {
            return None;
        }
        Some(&self.target)
    }

    fn target_chooser(&self) -> Option<&crate::target::PlayerFilter> {
        self.chooser.as_ref()
    }

    fn get_target_count(&self) -> Option<crate::effect::ChoiceCount> {
        Some(self.target.count())
    }

    fn target_reuse_policy(&self) -> TargetReusePolicy {
        if self.explicit_declaration {
            TargetReusePolicy::AlwaysDeclareNew
        } else {
            TargetReusePolicy::SyntheticPrelude
        }
    }

    fn target_description(&self) -> &'static str {
        "target"
    }
}

impl EffectExecutor for TargetOnlyEffect {
    fn execute(
        &self,
        game: &mut GameState,
        ctx: &mut ExecutionContext,
    ) -> Result<EffectOutcome, ExecutionError> {
        // Count bounds constrain announcement (CR 601.2c), not how many of
        // those targets must survive resolution (CR 608.2b). Both explicit
        // and synthetic declarations retain every surviving member for later
        // instructions; explicit wording does not repeat announcement here.
        let member_spec = if self.target.is_target() {
            ChooseSpec::target(self.target.base().clone())
        } else {
            self.target.clone()
        };
        let player_only = matches!(member_spec.base(),
            ChooseSpec::Player(_) | ChooseSpec::SpecificPlayer(_)
                | ChooseSpec::SourceController | ChooseSpec::SourceOwner | ChooseSpec::EachPlayer(_))
            || (matches!(member_spec.base(), ChooseSpec::Iterated)
                && ctx.iteration.iterated_object.is_none() && ctx.iteration.iterated_player.is_some());
        let object_only = matches!(member_spec.base(),
            ChooseSpec::Object(_) | ChooseSpec::SpecificObject(_) | ChooseSpec::Source
                | ChooseSpec::Tagged(_) | ChooseSpec::All(_));
        if !player_only {
            match resolve_objects_for_effect(game, ctx, &member_spec) {
                Ok(objects) if !objects.is_empty() => return Ok(EffectOutcome::count(objects.len() as i32)
                    .with_chosen_objects_from_game(game, objects)),
                Ok(_) | Err(ExecutionError::InvalidTarget) => {}
                Err(error) => return Err(error),
            }
        }
        if !object_only {
            match resolve_players_from_spec(game, &self.target, ctx) {
                Ok(players) if !players.is_empty() => return Ok(EffectOutcome::count(players.len() as i32)),
                Ok(_) | Err(ExecutionError::InvalidTarget) => {}
                Err(error) => return Err(error),
            }
        }

        if self.target.count().min == 0 {
            return Ok(EffectOutcome::count(0));
        }
        if self.explicit_declaration && ctx.target_assignments.iter().any(|assignment|
            assignment.spec.base() == self.target.base()) {
            // CR 608.2b: another target may still be legal. This declaration
            // has no surviving member, so skip it without aborting siblings.
            Ok(EffectOutcome::target_invalid())
        } else if self.explicit_declaration {
            Err(ExecutionError::InvalidTarget)
        } else {
            Ok(EffectOutcome::target_invalid())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn optional_target_declaration_allows_no_target_but_required_does_not() {
        let mut game = GameState::new(vec!["Alice".into(), "Bob".into()], 20);
        let alice = game.players[0].id;
        let source = game.new_object_id();
        let mut ctx = ExecutionContext::new_default(source, alice);
        let target = ChooseSpec::target(ChooseSpec::creature());
        let required = TargetOnlyEffect::explicit(target.clone());
        assert!(matches!(
            required.execute(&mut game, &mut ctx),
            Err(ExecutionError::InvalidTarget)
        ));
        let optional =
            TargetOnlyEffect::new(target.with_count(crate::effect::ChoiceCount::up_to(1)));
        assert_eq!(
            optional.execute(&mut game, &mut ctx).unwrap().as_count(),
            Some(0)
        );
    }
}

#[cfg(test)]
mod partial_target_declaration_tests {
    use crate::effects::TargetingCapability as _;
    use super::*;
    #[test]
    fn synthetic_count_bounds_do_not_erase_a_surviving_announced_target() {
        let mut game = GameState::new(vec!["Alice".into(), "Bob".into()], 20);
        let alice = game.players[0].id;
        let definition =
            crate::cards::CardDefinitionBuilder::new(crate::ids::CardId::new(), "Survivor")
                .card_types(vec![crate::types::CardType::Creature])
                .power_toughness(crate::card::PowerToughness::fixed(2, 4))
                .build();
        let survivor =
            game.create_object_from_definition(&definition, alice, crate::zone::Zone::Battlefield);
        let mut ctx = ExecutionContext::new_default(game.new_object_id(), alice);
        ctx.targets = vec![crate::effects::ResolvedTarget::Object(survivor)];
        let target = ChooseSpec::target(ChooseSpec::creature())
            .with_count(crate::effect::ChoiceCount::exactly(2));
        let declaration = TargetOnlyEffect::new(target);
        assert_eq!(declaration.get_target_count().unwrap().min, 2);
        let outcome = declaration.execute(&mut game, &mut ctx).unwrap();
        assert_eq!(outcome.as_count(), Some(1));
        assert_eq!(outcome.chosen_objects().unwrap()[0], survivor);
        ctx.targets.clear();
        assert!(declaration.execute(&mut game, &mut ctx).is_ok());
    }

    #[test]
    fn explicit_counted_declaration_keeps_partial_survivors_without_rechoosing() {
        let mut game = GameState::new(vec!["Alice".into(), "Bob".into()], 20);
        let alice = game.players[0].id;
        let definition = crate::cards::CardDefinitionBuilder::new(crate::ids::CardId::new(), "Survivor")
            .card_types(vec![crate::types::CardType::Creature])
            .power_toughness(crate::card::PowerToughness::fixed(2, 2)).build();
        let surviving = game.create_object_from_definition(&definition, alice, crate::zone::Zone::Graveyard);
        let other = game.create_object_from_definition(&definition, alice, crate::zone::Zone::Graveyard);
        let filter = crate::target::ObjectFilter::creature()
            .in_zone(crate::zone::Zone::Graveyard).owned_by(crate::target::PlayerFilter::You);
        let target = ChooseSpec::target(ChooseSpec::Object(filter))
            .with_count(crate::effect::ChoiceCount::exactly(3));
        let declaration = TargetOnlyEffect::explicit(target);
        let mut ctx = ExecutionContext::new_default(game.new_object_id(), alice)
            .with_targets(vec![crate::effects::ResolvedTarget::Object(surviving)]);
        let outcome = declaration.execute(&mut game, &mut ctx).unwrap();
        assert_eq!(outcome.chosen_objects(), Some(&[surviving][..]));
        assert!(!outcome.chosen_objects().unwrap().contains(&other));
        assert_eq!(declaration.get_target_count().unwrap().min, 3);
        ctx.targets.clear();
        assert!(matches!(declaration.execute(&mut game, &mut ctx), Err(ExecutionError::InvalidTarget)));
    }

    #[test]
    fn unresolved_selection_value_is_not_swallowed_by_the_player_fallback() {
        let mut game = GameState::new(vec!["Alice".into(), "Bob".into()], 20);
        let mut ctx = ExecutionContext::new_default(game.new_object_id(), crate::PlayerId(0));
        let spec = ChooseSpec::Object(crate::target::ObjectFilter::creature())
            .with_count_value(crate::effect::ChoiceCount::dynamic_x(), crate::effect::Value::X);
        let result = TargetOnlyEffect::new(spec).execute(&mut game, &mut ctx);
        assert!(matches!(result, Err(ExecutionError::UnresolvableValue(_))), "{result:?}");
        let player = TargetOnlyEffect::explicit(ChooseSpec::target_player());
        ctx.targets = vec![crate::effects::ResolvedTarget::Player(crate::PlayerId(1))];
        assert_eq!(player.execute(&mut game, &mut ctx).unwrap().as_count(), Some(1));
    }
}
