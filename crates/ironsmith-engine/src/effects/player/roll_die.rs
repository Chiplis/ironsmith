use crate::effect::{EffectOutcome, ExecutionFact};
use crate::effects::{EffectExecutor, helpers::resolve_player_filter};
use crate::effects::{ExecutionContext, ExecutionError};
#[cfg(test)]
use crate::events::other::DieRolledEvent;
use crate::game_state::GameState;
use crate::target::PlayerFilter;

use super::die_roll_transaction::roll_dice_with_authored_modifier;

/// Roll a die for a player using the game's deterministic RNG.
#[derive(Debug, Clone, PartialEq)]
pub struct RollDieEffect {
    pub player: PlayerFilter,
    pub sides: u32,
    pub die_text: Option<String>,
    pub result_modifier: Option<ironsmith_core::effect::DieResultModifier>,
}

impl RollDieEffect {
    pub fn new(player: PlayerFilter, sides: u32) -> Self {
        Self {
            player,
            sides,
            die_text: None,
            result_modifier: None,
        }
    }

    pub fn new_with_die_text(player: PlayerFilter, sides: u32, die_text: Option<String>) -> Self {
        Self {
            player,
            sides,
            die_text,
            result_modifier: None,
        }
    }
}

crate::effect_defaults!(RollDieEffect => RollDieEffect;
    EffectStructure, TargetingCapability, PreparedActionCapability, ManaProductionCapability, EffectForecast
);

impl crate::effects::CostCapability for RollDieEffect {
    /// "{6}, Roll a d8: ..." (Clay Golem): rolling is a payable cost whose
    /// completed result the activation retains.
    fn as_cost_executable(&self) -> Option<&dyn crate::effects::CostExecutableEffect> {
        Some(self)
    }

    fn cost_description(&self) -> Option<String> {
        Some(format!("Roll a d{}", self.sides))
    }
}

impl EffectExecutor for RollDieEffect {
    #[crate::effects::project_effect_outcome]
    fn execute_with_outputs(
        &self,
        game: &mut GameState,
        ctx: &mut ExecutionContext,
    ) -> Result<crate::effects::CompletedEffectOutputs, ExecutionError> {
        crate::effects::composition::execute_transaction_from_body(
            game,
            ctx,
            || crate::effects::CompletedEffectOutputs::aggregate_only(EffectOutcome::count(0)),
            |game, ctx| {
                let player = resolve_player_filter(game, &self.player, ctx)?;
                if self.sides == 0 {
                    return Ok(crate::effects::CompletedEffectOutputs::aggregate_only(
                        EffectOutcome::count(0),
                    ));
                }
                let Some(transaction) = roll_dice_with_authored_modifier(
                    game,
                    ctx,
                    player,
                    1,
                    self.sides,
                    self.result_modifier.as_ref(),
                    false,
                )?
                else {
                    return Ok(crate::effects::CompletedEffectOutputs::aggregate_only(
                        EffectOutcome::count(0),
                    ));
                };
                let roll = transaction.rolls[0];
                transaction.complete_with_outputs(
                    game,
                    ctx,
                    player,
                    self.sides,
                    roll.result,
                    super::die_roll_transaction::DieRollCompletion::Single,
                    EffectOutcome::count(i64::from(roll.result))
                        .with_execution_fact(ExecutionFact::ChosenNumber(roll.result)),
                )
            },
        )
    }
}

impl crate::effects::CostExecutableEffect for RollDieEffect {
    fn can_execute_as_cost(
        &self,
        game: &GameState,
        _source: crate::ids::ObjectId,
        controller: crate::ids::PlayerId,
    ) -> Result<(), crate::effects::CostValidationError> {
        let player = match self.player {
            PlayerFilter::You => controller,
            PlayerFilter::Specific(player) => player,
            _ => {
                return Err(crate::effects::CostValidationError::Other(
                    "die-roll cost requires a known roller".into(),
                ));
            }
        };
        if self.sides > 0 && game.player(player).is_some() {
            Ok(())
        } else {
            Err(crate::effects::CostValidationError::Other(
                "die-roll cost cannot be paid".into(),
            ))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ability::Ability;
    use crate::decision::DecisionMaker;
    use crate::decisions::context::{BooleanContext, SelectOptionsContext};
    use crate::effect::{Comparison, Effect, EffectId, EffectPredicate};
    use crate::effects::{ExecutionContext, execute_effect};
    use crate::ids::{CardId, ObjectId, PlayerId};
    use crate::static_abilities::StaticAbility;
    use crate::types::CardType;
    use crate::zone::Zone;

    struct DieAdjustmentDecisionMaker {
        accept: bool,
        option: usize,
    }

    impl DecisionMaker for DieAdjustmentDecisionMaker {
        fn decide_boolean(&mut self, _game: &GameState, _ctx: &BooleanContext) -> bool {
            self.accept
        }

        fn decide_options(&mut self, _game: &GameState, _ctx: &SelectOptionsContext) -> Vec<usize> {
            vec![self.option]
        }
    }

    fn add_die_adjustment_source(game: &mut GameState, controller: PlayerId) -> ObjectId {
        let card =
            crate::CardDefinitionBuilder::new(CardId::from_raw(91_001), "Die Adjustment Source")
                .card_types(vec![CardType::Creature])
                .with_ability(Ability::static_ability(
                    StaticAbility::die_roll_result_adjustment(
                        PlayerFilter::You,
                        1,
                        1,
                        true,
                        "After you roll a die, you may pay 1 life. If you do, increase or decrease the result by 1. Do this only once each turn.",
                    ),
                ))
                .build();
        game.create_object_from_definition(&card, controller, Zone::Battlefield)
    }

    #[cfg(ironsmith_runtime_parser_tests)]
    fn add_compiled_night_shift_source(game: &mut GameState, controller: PlayerId) -> ObjectId {
        let text = "After you roll a die, you may pay 1 life. If you do, increase or decrease the result by 1. Do this only once each turn.\nWhenever you roll a 6, create a 2/2 black Zombie Employee creature token.";
        let card = crate::CardDefinitionBuilder::new(
            CardId::from_raw(91_002),
            "Night Shift of the Living Dead",
        )
        .card_types(vec![CardType::Enchantment])
        .parse_text(text)
        .expect("Night Shift should compile");
        game.create_object_from_definition(&card, controller, Zone::Battlefield)
    }

    #[test]
    fn roll_die_is_deterministic_for_a_seed_and_consumes_randomness() {
        let mut game = crate::tests::test_helpers::setup_two_player_game();
        let alice = PlayerId::from_index(0);
        let source = game.new_object_id();
        game.set_random_seed(7);

        let before = game.irreversible_random_count();
        let mut ctx = ExecutionContext::new_default(source, alice);
        let outcome = execute_effect(
            &mut game,
            &Effect::roll_die(20, PlayerFilter::You),
            &mut ctx,
        )
        .expect("die roll should resolve");
        let rolled = outcome.as_count().expect("die roll should produce a count");

        assert_eq!(
            game.irreversible_random_count(),
            before + 1,
            "die rolls should consume irreversible randomness"
        );
        assert!(
            (1..=20).contains(&rolled),
            "expected a valid d20 result, got {rolled}"
        );
    }

    #[test]
    fn roll_die_uses_queued_forced_result_before_rng() {
        let mut game = crate::tests::test_helpers::setup_two_player_game();
        let alice = PlayerId::from_index(0);
        let source = game.new_object_id();
        game.set_random_seed(7);
        game.force_next_die_roll(6);

        let before = game.irreversible_random_count();
        let mut ctx = ExecutionContext::new_default(source, alice);
        let outcome = execute_effect(
            &mut game,
            &Effect::roll_die(20, PlayerFilter::You),
            &mut ctx,
        )
        .expect("die roll should resolve");

        assert_eq!(outcome.as_count(), Some(6));
        assert!(
            game.turn_store
                .turn_history
                .player_rolled_result_this_turn(alice, 6),
            "die rolls should be available to this-turn roll conditions"
        );
        assert_eq!(
            game.irreversible_random_count(),
            before,
            "forced die rolls should not consume RNG state"
        );
    }

    #[test]
    fn roll_die_adjustment_declined_leaves_result_and_life_unchanged() {
        let mut game = crate::tests::test_helpers::setup_two_player_game();
        let alice = PlayerId::from_index(0);
        let source = add_die_adjustment_source(&mut game, alice);
        game.force_next_die_roll(5);

        let mut dm = DieAdjustmentDecisionMaker {
            accept: false,
            option: 0,
        };
        let mut ctx = ExecutionContext::new_default(source, alice).with_decision_maker(&mut dm);
        let outcome = execute_effect(&mut game, &Effect::roll_die(6, PlayerFilter::You), &mut ctx)
            .expect("die roll should resolve");

        assert_eq!(outcome.as_count(), Some(5));
        assert_eq!(game.player(alice).unwrap().life, 20);
        assert!(
            game.turn_store
                .turn_history
                .player_rolled_result_this_turn(alice, 5)
        );
        assert!(
            !game
                .turn_store
                .turn_history
                .die_roll_result_adjusted_this_turn(source)
        );
    }

    #[test]
    fn roll_die_adjustment_can_increase_or_decrease_recorded_result() {
        let mut game = crate::tests::test_helpers::setup_two_player_game();
        let alice = PlayerId::from_index(0);
        let source = add_die_adjustment_source(&mut game, alice);
        game.force_next_die_roll(5);

        let mut increase_dm = DieAdjustmentDecisionMaker {
            accept: true,
            option: 0,
        };
        let mut ctx =
            ExecutionContext::new_default(source, alice).with_decision_maker(&mut increase_dm);
        let outcome = execute_effect(&mut game, &Effect::roll_die(6, PlayerFilter::You), &mut ctx)
            .expect("die roll should resolve");

        assert_eq!(outcome.as_count(), Some(6));
        assert_eq!(game.player(alice).unwrap().life, 19);
        assert!(
            game.turn_store
                .turn_history
                .player_rolled_result_this_turn(alice, 6)
        );

        game.turn_store.turn_history.clear_for_new_turn();
        game.force_next_die_roll(6);
        let mut decrease_dm = DieAdjustmentDecisionMaker {
            accept: true,
            option: 1,
        };
        let mut ctx =
            ExecutionContext::new_default(source, alice).with_decision_maker(&mut decrease_dm);
        let outcome = execute_effect(&mut game, &Effect::roll_die(6, PlayerFilter::You), &mut ctx)
            .expect("die roll should resolve");

        assert_eq!(outcome.as_count(), Some(5));
        assert_eq!(game.player(alice).unwrap().life, 18);
        assert!(
            game.turn_store
                .turn_history
                .player_rolled_result_this_turn(alice, 5)
        );
    }

    #[test]
    fn roll_die_adjustment_can_increase_above_the_die_face_count() {
        let mut game = crate::tests::test_helpers::setup_two_player_game();
        let alice = PlayerId::from_index(0);
        let source = add_die_adjustment_source(&mut game, alice);
        game.force_next_die_roll(6);

        let mut dm = DieAdjustmentDecisionMaker {
            accept: true,
            option: 0,
        };
        let mut ctx = ExecutionContext::new_default(source, alice).with_decision_maker(&mut dm);
        let outcome = execute_effect(&mut game, &Effect::roll_die(6, PlayerFilter::You), &mut ctx)
            .expect("die roll should resolve");

        let die_event = outcome
            .events
            .iter()
            .find_map(|event| event.downcast::<DieRolledEvent>())
            .expect("roll should emit a die-rolled event");
        assert_eq!(outcome.as_count(), Some(7));
        assert_eq!(die_event.natural_result, 6);
        assert_eq!(die_event.result, 7);
        assert!(
            game.turn_store
                .turn_history
                .player_rolled_result_this_turn(alice, 7)
        );
    }

    #[cfg(ironsmith_runtime_parser_tests)]
    #[test]
    fn night_shift_adjusted_roll_emits_six_for_result_based_triggers() {
        let mut game = crate::tests::test_helpers::setup_two_player_game();
        let alice = PlayerId::from_index(0);
        let source = add_compiled_night_shift_source(&mut game, alice);
        game.force_next_die_roll(5);

        let mut dm = DieAdjustmentDecisionMaker {
            accept: true,
            option: 0,
        };
        let mut ctx = ExecutionContext::new_default(source, alice).with_decision_maker(&mut dm);
        let outcome = execute_effect(&mut game, &Effect::roll_die(6, PlayerFilter::You), &mut ctx)
            .expect("die roll should resolve");

        let die_event = outcome
            .events
            .iter()
            .find_map(|event| event.downcast::<DieRolledEvent>())
            .expect("roll should emit a die-rolled event");
        assert_eq!(outcome.as_count(), Some(6));
        assert_eq!(die_event.result, 6);
        assert!(
            game.turn_store
                .turn_history
                .player_rolled_result_this_turn(alice, 6),
            "adjusted result should be recorded for result-based die-roll triggers"
        );
    }

    #[test]
    fn roll_die_adjustment_applies_only_once_each_turn() {
        let mut game = crate::tests::test_helpers::setup_two_player_game();
        let alice = PlayerId::from_index(0);
        let source = add_die_adjustment_source(&mut game, alice);

        let mut dm = DieAdjustmentDecisionMaker {
            accept: true,
            option: 0,
        };
        let mut ctx = ExecutionContext::new_default(source, alice).with_decision_maker(&mut dm);

        game.force_next_die_roll(4);
        let first = execute_effect(&mut game, &Effect::roll_die(6, PlayerFilter::You), &mut ctx)
            .expect("first die roll should resolve");
        game.force_next_die_roll(4);
        let second = execute_effect(&mut game, &Effect::roll_die(6, PlayerFilter::You), &mut ctx)
            .expect("second die roll should resolve");

        assert_eq!(first.as_count(), Some(5));
        assert_eq!(second.as_count(), Some(4));
        assert_eq!(game.player(alice).unwrap().life, 19);

        game.turn_store.turn_history.clear_for_new_turn();
        game.force_next_die_roll(4);
        let third = execute_effect(&mut game, &Effect::roll_die(6, PlayerFilter::You), &mut ctx)
            .expect("next-turn die roll should resolve");

        assert_eq!(third.as_count(), Some(5));
        assert_eq!(game.player(alice).unwrap().life, 18);
    }

    #[test]
    fn roll_die_outcome_drives_value_based_if_result_branches() {
        let mut game = crate::tests::test_helpers::setup_two_player_game();
        let alice = PlayerId::from_index(0);
        let source = game.new_object_id();
        game.set_random_seed(2);

        let mut ctx = ExecutionContext::new_default(source, alice);
        let outcome = execute_effect(
            &mut game,
            &Effect::with_id(0, Effect::roll_die(20, PlayerFilter::You)),
            &mut ctx,
        )
        .expect("die roll should resolve");
        let rolled = i32::try_from(outcome.as_count().expect("die roll should produce a count")).expect("a d20 result fits the printed comparison-bound type");

        execute_effect(
            &mut game,
            &Effect::if_then(
                EffectId(0),
                EffectPredicate::Value(Comparison::BetweenInclusive(
                    rolled.saturating_sub(1).max(1),
                    rolled,
                )),
                vec![Effect::gain_life(3)],
            ),
            &mut ctx,
        )
        .expect("if-result branch should resolve");

        execute_effect(
            &mut game,
            &Effect::if_then(
                EffectId(0),
                EffectPredicate::Value(Comparison::BetweenInclusive(
                    rolled.saturating_add(1),
                    rolled.saturating_add(2),
                )),
                vec![Effect::gain_life(5)],
            ),
            &mut ctx,
        )
        .expect("non-matching if-result branch should resolve");

        assert_eq!(game.player(alice).unwrap().life, 23);
    }
}

#[cfg(test)]
mod wide_die_result_receipt_tests {
    use super::*;
    use crate::effects::{execute_effect, PutCountersEffect};
    use crate::effect::{Effect, EffectId, ExecutionFact, Value};
    use crate::decision::DecisionMaker;
    use crate::decisions::context::{BooleanContext, SelectOptionsContext};
    use crate::ids::{CardId, PlayerId};
    use crate::static_abilities::StaticAbility;
    use crate::target::ChooseSpec;
    use crate::object::CounterType;
    use crate::zone::Zone;
    struct ChooseDirection(usize);
    impl DecisionMaker for ChooseDirection {
        fn decide_boolean(&mut self, _: &GameState, _: &BooleanContext) -> bool { true }
        fn decide_options(&mut self, _: &GameState, _: &SelectOptionsContext) -> Vec<usize> { vec![self.0] }
    }
    fn check(amount:u32, direction:usize, expected:u32, chosen_die:bool) {
        let mut game=crate::tests::test_helpers::setup_two_player_game();
        let alice=PlayerId::from_index(0);
        let definition=crate::CardDefinitionBuilder::new(CardId::from_raw(991701),"Numeric die modifier")
            .with_ability(crate::ability::Ability::static_ability(StaticAbility::die_roll_result_adjustment(
                PlayerFilter::You,1,amount,true,"Increase or decrease this result"))).build();
        let source=game.create_object_from_definition(&definition,alice,Zone::Battlefield);
        game.force_next_die_roll(5);
        let mut dm=ChooseDirection(direction);
        let mut ctx=ExecutionContext::new_default(source,alice).with_decision_maker(&mut dm);
        let roll=if chosen_die { Effect::roll_dice_choose_result_with_die_text(1,6,PlayerFilter::You,None) }
            else { Effect::roll_die(6,PlayerFilter::You) };
        let outcome=execute_effect(&mut game,&Effect::with_id(17,roll),&mut ctx).unwrap();
        assert_eq!(game.player(alice).unwrap().life,19,"accepted modifier pays once");
        assert!(game.turn_store.turn_history.die_roll_result_adjusted_this_turn(source),"one-shot turn use retained");
        assert!(game.turn_store.turn_history.player_rolled_result_this_turn(alice,expected),"history must preserve selected direction and unsigned result");
        assert!(outcome.execution_facts.iter().any(|fact|matches!(fact,ExecutionFact::ChosenNumber(n) if *n==expected)),"chosen-number fact must agree with modified result");
        assert_eq!(outcome.as_count(),Some(i64::from(expected)),"instruction receipt must agree with modified result");
        let following=execute_effect(&mut game,&Effect::new(PutCountersEffect::new(CounterType::Charge,
            Value::EffectValue(EffectId(17)),ChooseSpec::SpecificObject(source))),&mut ctx).unwrap();
        assert_eq!(game.counter_count(source,CounterType::Charge),expected,"following effect reads the full unsigned receipt");
        assert_eq!(following.as_count(),Some(i64::from(expected)));
    }
    #[test] fn modified_die_receipt_and_following_effect_keep_unsigned_quantity() { check(i32::MAX as u32,0,i32::MAX as u32+5,false); }
    #[test] fn chosen_die_receipt_and_following_effect_keep_unsigned_quantity() { check(i32::MAX as u32,0,i32::MAX as u32+5,true); }
    #[test] fn increasing_by_unsigned_amount_preserves_selected_direction() { check(i32::MAX as u32+1,0,i32::MAX as u32+6,false); }
    #[test] fn decreasing_by_unsigned_amount_preserves_selected_direction() { check(i32::MAX as u32+1,1,0,false); }
}

#[cfg(test)]
mod prepared_roll_receipt_tests {
    use super::*;
    use crate::effect::Value;
    use crate::ids::PlayerId;

    #[test]
    fn authored_arithmetic_keeps_natural_results_and_distinct_completed_identities() {
        let mut game = crate::tests::test_helpers::setup_two_player_game();
        let alice = PlayerId::from_index(0);
        let source = game.new_object_id();
        let mut effect = RollDieEffect::new(PlayerFilter::You, 6);
        effect.result_modifier = Some(ironsmith_core::effect::DieResultModifier::Add(Value::Fixed(2)));
        let mut ctx = ExecutionContext::new_default(source, alice);
        game.force_next_die_roll(3);
        let first = effect.execute(&mut game, &mut ctx).unwrap();
        game.force_next_die_roll(4);
        let second = effect.execute(&mut game, &mut ctx).unwrap();
        assert_eq!(first.count_or_zero(), 5);
        assert_eq!(second.count_or_zero(), 6);
        assert_eq!(game.turn_store.turn_history.completed_die_roll_count(alice), 2);
        let first_event = first.events.iter().find(|event| event.downcast::<DieRolledEvent>().is_some()).unwrap();
        let second_event = second.events.iter().find(|event| event.downcast::<DieRolledEvent>().is_some()).unwrap();
        assert_ne!(first_event.provenance(), second_event.provenance());
        assert_eq!(first_event.downcast::<DieRolledEvent>().unwrap().natural_result, 3);
        assert_eq!(second_event.downcast::<DieRolledEvent>().unwrap().natural_result, 4);
    }
}
