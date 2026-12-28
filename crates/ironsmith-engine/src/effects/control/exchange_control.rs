//! Exchange control effect implementation.

use crate::effect::EffectOutcome;
use crate::effects::EffectExecutor;
use crate::effects::helpers::{resolve_objects_for_effect, resolve_single_object_for_effect};
use crate::effects::{ExecutionContext, ExecutionError};
use crate::game_state::GameState;
use crate::ids::ObjectId;
use crate::snapshot::ObjectSnapshot;
use crate::target::ChooseSpec;

const TEMP_IT_TAG: &str = "__it__";

pub use ironsmith_core::SharedTypeConstraint;
pub type ExchangeControlEffect = ironsmith_core::ExchangeControlEffect;

// "Shares one of those types" refers to the first target's printed list.
// An artifact land and a basic land can't be exchanged as two artifacts.
pub(crate) fn exchange_type_allowed(
    exchange: &ExchangeControlEffect,
    ty: crate::types::CardType,
) -> bool {
    if matches!(exchange.shared_type, Some(SharedTypeConstraint::PermanentType))
        && !ty.is_permanent_type()
    {
        return false;
    }
    !matches!(exchange.permanent1.base(), ChooseSpec::Object(filter)
        if !filter.card_types.is_empty() && !filter.card_types.contains(&ty))
}

pub(crate) fn exchange_types_match(
    game: &GameState,
    exchange: &ExchangeControlEffect,
    first: ObjectId,
    second: ObjectId,
) -> bool {
    if exchange.shared_type.is_none() {
        return true;
    }
    let (Some(left), Some(right)) = (
        game.current_card_types(first),
        game.current_card_types(second),
    ) else {
        return false;
    };
    left.iter().any(|ty| right.contains(ty) && exchange_type_allowed(exchange, *ty))
}

fn fallback_second_selected_target(
    game: &GameState,
    ctx: &ExecutionContext,
    first: crate::ids::ObjectId,
) -> Option<crate::ids::ObjectId> {
    ctx.targets.iter().find_map(|target| {
        let crate::effects::ResolvedTarget::Object(object_id) = target else {
            return None;
        };
        if *object_id == first {
            return None;
        }
        game.object(*object_id)
            .is_some_and(|object| object.zone == crate::zone::Zone::Battlefield)
            .then_some(*object_id)
    })
}

crate::effect_defaults!(ExchangeControlEffect => ExchangeControlEffect;
    EffectStructure, CostCapability, PreparedActionCapability, ManaProductionCapability, EffectForecast
);

impl crate::effects::TargetingCapability for ExchangeControlEffect {
    fn get_target_spec(&self) -> Option<&ChooseSpec> {
        if self.permanent1.is_target() {
            Some(&self.permanent1)
        } else if self.permanent2.is_target() {
            Some(&self.permanent2)
        } else {
            None
        }
    }

    fn get_target_count(&self) -> Option<crate::effect::ChoiceCount> {
        self.get_target_spec().map(|spec| spec.count())
    }
}

impl EffectExecutor for ExchangeControlEffect {
    fn execute(
        &self,
        game: &mut GameState,
        ctx: &mut ExecutionContext,
    ) -> Result<EffectOutcome, ExecutionError> {
        let (perm1_id, perm2_id) = if self.permanent1 == self.permanent2 {
            let resolved = match resolve_objects_for_effect(game, ctx, &self.permanent1) {
                Ok(resolved) => resolved,
                Err(ExecutionError::InvalidTarget) => return Ok(EffectOutcome::target_invalid()),
                Err(err) => return Err(err),
            };
            let Some(first) = resolved.first().copied() else {
                return Ok(EffectOutcome::target_invalid());
            };
            let Some(second) = resolved.get(1).copied() else {
                return Ok(EffectOutcome::target_invalid());
            };
            (first, second)
        } else {
            let perm1_id = match resolve_single_object_for_effect(game, ctx, &self.permanent1) {
                Ok(object_id) => object_id,
                Err(ExecutionError::InvalidTarget) => return Ok(EffectOutcome::target_invalid()),
                Err(err) => return Err(err),
            };

            let perm2_result = if let Some(obj) = game.object(perm1_id) {
                let snapshot = ObjectSnapshot::from_object(obj, game);
                let mut tags = vec![crate::tag::TagKey::from(TEMP_IT_TAG)];
                if let Some(tag) = &self.permanent1_reference_tag {
                    if !tags.contains(tag) {
                        tags.push(tag.clone());
                    }
                }
                ctx.with_object_tags(tags.clone(), |ctx| {
                    for tag in tags {
                        ctx.set_tagged_objects(tag, vec![snapshot.clone()]);
                    }
                    resolve_single_object_for_effect(game, ctx, &self.permanent2)
                })
            } else {
                resolve_single_object_for_effect(game, ctx, &self.permanent2)
            };

            let perm2_id = match perm2_result {
                Ok(object_id) if object_id != perm1_id => object_id,
                Ok(_) => match fallback_second_selected_target(game, ctx, perm1_id) {
                    Some(object_id) => object_id,
                    None => return Ok(EffectOutcome::target_invalid()),
                },
                Err(ExecutionError::InvalidTarget) => {
                    match fallback_second_selected_target(game, ctx, perm1_id) {
                        Some(object_id) => object_id,
                        None => return Ok(EffectOutcome::target_invalid()),
                    }
                }
                Err(err) => return Err(err),
            };
            (perm1_id, perm2_id)
        };

        // CR 701.12a/b: both permanents must still be on the battlefield (and
        // phased in, CR 702.26b) or no part of the exchange happens. An
        // exchange with a spell ("exchange control of this creature and that
        // spell", Perplexing Chimera) needs that spell still on the stack;
        // stack objects with an object are spells (abilities have none).
        let present = |id: crate::ids::ObjectId| {
            game.object(id).is_some_and(|object| {
                (object.zone == crate::zone::Zone::Battlefield && !game.is_phased_out(id))
                    || object.zone == crate::zone::Zone::Stack
            })
        };
        if !present(perm1_id) || !present(perm2_id) {
            return Ok(EffectOutcome::target_invalid());
        }

        if !exchange_types_match(game, self, perm1_id, perm2_id) {
            return Ok(EffectOutcome::target_invalid());
        }

        // Get current controllers
        let controller1 = game.object(perm1_id).map(|o| game.controller_of(o));
        let controller2 = game.object(perm2_id).map(|o| game.controller_of(o));

        if let (Some(c1), Some(c2)) = (controller1, controller2) {
            if c1 == c2 {
                return Ok(EffectOutcome::resolved());
            }

            let mut outcomes = crate::effects::continuous::commit_control_assignments(
                game,
                ctx,
                &[(perm1_id, c2), (perm2_id, c1)],
                crate::effects::continuous::ControlAssignmentPolicy::AllOrNothing,
            )?;

            // "That creature" reads the first affected object. Put the other
            // permanent first in the result without reordering control effects.
            if matches!(self.permanent1.base(), ChooseSpec::Source) {
                outcomes.reverse();
            }
            Ok(EffectOutcome::aggregate(outcomes))
        } else {
            Ok(EffectOutcome::target_invalid())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::card::{CardBuilder, PowerToughness};
    use crate::effect::Effect;
    use crate::effects::ResolvedTarget;
    use crate::effects::execute_effect;
    use crate::ids::{CardId, ObjectId, PlayerId};
    use crate::mana::{ManaCost, ManaSymbol};
    use crate::object::Object;
    use crate::tag::TagKey;
    use crate::target::{ObjectFilter, TaggedOpbjectRelation};
    use crate::types::CardType;
    use crate::zone::Zone;

    fn setup_game() -> GameState {
        crate::tests::test_helpers::setup_two_player_game()
    }

    fn make_creature_card(card_id: u32, name: &str) -> crate::card::Card {
        CardBuilder::new(CardId::from_raw(card_id), name)
            .mana_cost(ManaCost::from_pips(vec![vec![ManaSymbol::Generic(2)]]))
            .card_types(vec![CardType::Creature])
            .power_toughness(PowerToughness::fixed(2, 2))
            .build()
    }

    fn create_creature(game: &mut GameState, name: &str, controller: PlayerId) -> ObjectId {
        let id = game.new_object_id();
        let card = make_creature_card(id.0 as u32, name);
        let obj = Object::from_card(id, &card, controller, Zone::Battlefield);
        game.add_object(obj);
        id
    }

    fn create_artifact(game: &mut GameState, name: &str, controller: PlayerId) -> ObjectId {
        let id = game.new_object_id();
        let card = CardBuilder::new(CardId::from_raw(id.0 as u32), name)
            .mana_cost(ManaCost::from_pips(vec![vec![ManaSymbol::Generic(2)]]))
            .card_types(vec![CardType::Artifact])
            .build();
        let obj = Object::from_card(id, &card, controller, Zone::Battlefield);
        game.add_object(obj);
        id
    }

    #[test]
    fn test_exchange_control() {
        let mut game = setup_game();
        let alice = PlayerId::from_index(0);
        let bob = PlayerId::from_index(1);

        let creature1 = create_creature(&mut game, "Alice's Creature", alice);
        let creature2 = create_creature(&mut game, "Bob's Creature", bob);
        let source = game.new_object_id();

        let mut ctx = ExecutionContext::new_default(source, alice).with_targets(vec![
            ResolvedTarget::Object(creature1),
            ResolvedTarget::Object(creature2),
        ]);

        let effect = ExchangeControlEffect::creatures();
        let result = effect.execute(&mut game, &mut ctx).unwrap();

        assert_eq!(result.status, crate::effect::OutcomeStatus::Succeeded);
        // Two continuous effects should be created
        assert_eq!(
            game.effect_store.continuous_effects.effects_sorted().len(),
            2
        );
    }

    #[test]
    fn test_exchange_control_insufficient_targets() {
        let mut game = setup_game();
        let alice = PlayerId::from_index(0);

        let creature1 = create_creature(&mut game, "Creature", alice);
        let source = game.new_object_id();

        // Only one target
        let mut ctx = ExecutionContext::new_default(source, alice)
            .with_targets(vec![ResolvedTarget::Object(creature1)]);

        let effect = ExchangeControlEffect::creatures();
        let result = effect.execute(&mut game, &mut ctx).unwrap();

        assert_eq!(result.status, crate::effect::OutcomeStatus::TargetInvalid);
    }

    #[test]
    fn test_exchange_control_invalid_first_target() {
        let mut game = setup_game();
        let alice = PlayerId::from_index(0);
        let bob = PlayerId::from_index(1);

        let creature2 = create_creature(&mut game, "Creature", bob);
        let source = game.new_object_id();

        let mut ctx = ExecutionContext::new_default(source, alice).with_targets(vec![
            ResolvedTarget::Player(alice), // Invalid - should be object
            ResolvedTarget::Object(creature2),
        ]);

        let effect = ExchangeControlEffect::creatures();
        let result = effect.execute(&mut game, &mut ctx).unwrap();

        assert_eq!(result.status, crate::effect::OutcomeStatus::TargetInvalid);
    }

    #[test]
    fn test_exchange_control_invalid_second_target() {
        let mut game = setup_game();
        let alice = PlayerId::from_index(0);
        let bob = PlayerId::from_index(1);

        let creature1 = create_creature(&mut game, "Creature", alice);
        let source = game.new_object_id();

        let mut ctx = ExecutionContext::new_default(source, alice).with_targets(vec![
            ResolvedTarget::Object(creature1),
            ResolvedTarget::Player(bob), // Invalid - should be object
        ]);

        let effect = ExchangeControlEffect::creatures();
        let result = effect.execute(&mut game, &mut ctx).unwrap();

        assert_eq!(result.status, crate::effect::OutcomeStatus::TargetInvalid);
    }

    #[test]
    fn test_exchange_control_permanents() {
        let mut game = setup_game();
        let alice = PlayerId::from_index(0);
        let bob = PlayerId::from_index(1);

        let creature1 = create_creature(&mut game, "Permanent 1", alice);
        let creature2 = create_creature(&mut game, "Permanent 2", bob);
        let source = game.new_object_id();

        let mut ctx = ExecutionContext::new_default(source, alice).with_targets(vec![
            ResolvedTarget::Object(creature1),
            ResolvedTarget::Object(creature2),
        ]);

        let effect = ExchangeControlEffect::permanents();
        let result = effect.execute(&mut game, &mut ctx).unwrap();

        assert_eq!(result.status, crate::effect::OutcomeStatus::Succeeded);
    }

    #[test]
    fn test_exchange_control_clone_box() {
        let effect = ExchangeControlEffect::creatures();
        let cloned = effect.clone_box();
        assert!(format!("{:?}", cloned).contains("ExchangeControlEffect"));
    }

    #[test]
    fn test_exchange_control_same_controller_is_no_op() {
        let mut game = setup_game();
        let alice = PlayerId::from_index(0);

        let creature1 = create_creature(&mut game, "Creature A", alice);
        let creature2 = create_creature(&mut game, "Creature B", alice);
        let source = game.new_object_id();

        let mut ctx = ExecutionContext::new_default(source, alice).with_targets(vec![
            ResolvedTarget::Object(creature1),
            ResolvedTarget::Object(creature2),
        ]);

        let effect = ExchangeControlEffect::creatures();
        let result = effect.execute(&mut game, &mut ctx).unwrap();

        assert_eq!(result.status, crate::effect::OutcomeStatus::Succeeded);
        assert!(
            game.effect_store
                .continuous_effects
                .effects_sorted()
                .is_empty(),
            "same-controller exchange should create no controller-changing effects"
        );
    }

    #[test]
    fn test_exchange_control_source_and_target() {
        let mut game = setup_game();
        let alice = PlayerId::from_index(0);
        let bob = PlayerId::from_index(1);

        let source = create_creature(&mut game, "Source Permanent", alice);
        let target = create_creature(&mut game, "Target Permanent", bob);

        let mut ctx = ExecutionContext::new_default(source, alice)
            .with_targets(vec![ResolvedTarget::Object(target)]);

        let effect = ExchangeControlEffect::new(
            ChooseSpec::Source,
            ChooseSpec::target(ChooseSpec::creature()),
        );
        let result = effect.execute(&mut game, &mut ctx).unwrap();

        assert_eq!(result.status, crate::effect::OutcomeStatus::Succeeded);
        let effects = game.effect_store.continuous_effects.effects_sorted();
        assert_eq!(effects.len(), 2);
        assert_eq!(effects[0].applies_to, crate::continuous::EffectTarget::Specific(source));
        assert_eq!(effects[1].applies_to, crate::continuous::EffectTarget::Specific(target));
        assert_eq!(result.affected_objects(), Some([target, source].as_slice()));
    }

    #[test]
    fn source_exchange_keeps_joint_negative_target_filter() {
        let target_filter = crate::target::ObjectFilter::permanent()
            .owned_by(crate::target::PlayerFilter::NotYou)
            .controlled_by(crate::target::PlayerFilter::NotYou);
        let exchange = ExchangeControlEffect::new(
            ChooseSpec::Source,
            ChooseSpec::target(ChooseSpec::Object(target_filter.clone())),
        );

        assert_eq!(exchange.permanent1, ChooseSpec::Source);
        assert_eq!(
            exchange.permanent2,
            ChooseSpec::target(ChooseSpec::Object(target_filter.clone()))
        );
        assert_eq!(
            target_filter.owner,
            Some(crate::target::PlayerFilter::NotYou)
        );
        assert_eq!(
            target_filter.controller,
            Some(crate::target::PlayerFilter::NotYou)
        );
    }

    #[test]
    fn test_exchange_control_relative_shared_type_uses_first_target_context() {
        let mut game = setup_game();
        let alice = PlayerId::from_index(0);
        let bob = PlayerId::from_index(1);

        let your_artifact = create_artifact(&mut game, "Your Artifact", alice);
        let opponents_artifact = create_artifact(&mut game, "Opponent Artifact", bob);
        create_creature(&mut game, "Unrelated Creature", bob);

        let source = game.new_object_id();
        let mut ctx = ExecutionContext::new_default(source, alice).with_targets(vec![
            ResolvedTarget::Object(your_artifact),
            ResolvedTarget::Object(opponents_artifact),
        ]);

        let reference_tag = TagKey::from("exchange_first");
        let first = ChooseSpec::target(ChooseSpec::Object(ObjectFilter::nonland().you_control()));
        let second = ChooseSpec::target(ChooseSpec::Object(
            ObjectFilter::permanent()
                .opponent_controls()
                .match_tagged(reference_tag.clone(), TaggedOpbjectRelation::SharesCardType),
        ));
        let effect = ExchangeControlEffect::new(first, second)
            .with_permanent1_reference_tag(reference_tag)
            .with_shared_type(SharedTypeConstraint::CardType);

        let result = effect.execute(&mut game, &mut ctx).unwrap();

        assert_eq!(result.status, crate::effect::OutcomeStatus::Succeeded);
        assert_eq!(
            game.effect_store.continuous_effects.effects_sorted().len(),
            2
        );
    }

    #[test]
    fn test_tagged_exchange_control_uses_scoped_target_assignments() {
        let mut game = setup_game();
        let alice = PlayerId::from_index(0);
        let bob = PlayerId::from_index(1);

        let your_artifact = create_artifact(&mut game, "Your Artifact", alice);
        let opponents_artifact = create_artifact(&mut game, "Opponent Artifact", bob);

        let source = game.new_object_id();
        let first = ChooseSpec::target(ChooseSpec::Object(ObjectFilter::artifact()));
        let second = ChooseSpec::target(ChooseSpec::Object(ObjectFilter::permanent().other()));
        let exchange = ExchangeControlEffect::new(first.clone(), second.clone())
            .with_permanent1_reference_tag(TagKey::from("exchange_first"))
            .with_shared_type(SharedTypeConstraint::CardType);
        let effect = Effect::new(crate::effects::TaggedEffect::new(
            "exchanged",
            Effect::new(exchange),
        ));

        let mut ctx = ExecutionContext::new_default(source, alice)
            .with_targets(vec![
                ResolvedTarget::Object(your_artifact),
                ResolvedTarget::Object(opponents_artifact),
            ])
            .with_target_assignments(vec![
                crate::game_state::TargetAssignment {
                    spec: first,
                    range: 0..1,
                },
                crate::game_state::TargetAssignment {
                    spec: second,
                    range: 1..2,
                },
            ]);

        let result = execute_effect(&mut game, &effect, &mut ctx).unwrap();

        assert_eq!(result.status, crate::effect::OutcomeStatus::Succeeded);
        assert_eq!(game.controller_of_id(your_artifact), Some(bob));
        assert_eq!(game.controller_of_id(opponents_artifact), Some(alice));
    }

    #[test]
    fn test_exchange_control_relative_shared_type_rejects_mismatched_second_target() {
        let mut game = setup_game();
        let alice = PlayerId::from_index(0);
        let bob = PlayerId::from_index(1);

        let your_artifact = create_artifact(&mut game, "Your Artifact", alice);
        let opponents_creature = create_creature(&mut game, "Opponent Creature", bob);

        let source = game.new_object_id();
        let mut ctx = ExecutionContext::new_default(source, alice).with_targets(vec![
            ResolvedTarget::Object(your_artifact),
            ResolvedTarget::Object(opponents_creature),
        ]);

        let reference_tag = TagKey::from("exchange_first");
        let first = ChooseSpec::target(ChooseSpec::Object(ObjectFilter::nonland().you_control()));
        let second = ChooseSpec::target(ChooseSpec::Object(
            ObjectFilter::permanent()
                .opponent_controls()
                .match_tagged(reference_tag.clone(), TaggedOpbjectRelation::SharesCardType),
        ));
        let effect = ExchangeControlEffect::new(first, second)
            .with_permanent1_reference_tag(reference_tag)
            .with_shared_type(SharedTypeConstraint::CardType);

        let result = effect.execute(&mut game, &mut ctx).unwrap();

        assert_eq!(result.status, crate::effect::OutcomeStatus::TargetInvalid);
        assert!(
            game.effect_store
                .continuous_effects
                .effects_sorted()
                .is_empty(),
            "invalid relative exchange should not create controller-changing effects"
        );
    }
}
