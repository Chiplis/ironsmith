use ironsmith::Effect;
use ironsmith::decision::AutoPassDecisionMaker;
use ironsmith::engine::prelude::*;

#[test]
fn terminal_turn_stops_before_cleanup() {
    let mut game = GameState::new(vec!["a".into(), "b".into()], 20);
    game.players[1].life = 0;
    let mut q = TriggerQueue::new();
    let mut dm = AutoPassDecisionMaker;
    let res = execute_turn_with(
        &mut game,
        &mut ironsmith::combat_state::new_combat(),
        &mut q,
        &mut dm,
    )
    .unwrap();
    assert!(
        matches!(res, ExecutionProgress::GameOver(ironsmith::GameResult::Winner(p)) if p == PlayerId::from_index(0))
    );
    assert_ne!(game.turn.step, Some(ironsmith::game_state::Step::Cleanup));
}

#[test]
fn changing_initiative_invalidates_conditional_anthem() {
    use ironsmith::cards::builders::CardDefinitionBuilder;
    use ironsmith::ids::CardId;
    use ironsmith::static_abilities::{Anthem, StaticAbility};
    use ironsmith::types::CardType;
    use ironsmith::{Ability, ConditionExpr, PlayerFilter, PowerToughness};
    let mut game = GameState::new(vec!["Alice".into(), "Bob".into()], 20);
    let player = PlayerId::from_index(0);
    let card = CardDefinitionBuilder::new(CardId::new(), "Probe")
        .card_types(vec![CardType::Creature])
        .power_toughness(PowerToughness::fixed(2, 2))
        .build();
    let id = game.create_object_from_definition(&card, player, Zone::Battlefield);
    let anthem = Anthem::for_source(3, 3).with_condition(ConditionExpr::PlayerHasInitiative {
        player: PlayerFilter::You,
    });
    game.object_mut(id)
        .unwrap()
        .abilities_mut()
        .push(Ability::static_ability(StaticAbility::new(anthem)));
    game.refresh_continuous_state().unwrap();
    assert_eq!(game.current_power(id), Some(2));
    {
        use ironsmith::effects::{
            EffectContext as ExecutionContext, EffectExecutor, TakeInitiativeEffect,
        };
        let mut actual = game.clone();
        let mut dm = AutoPassDecisionMaker;
        let mut ctx = ExecutionContext::new(id, player, &mut dm);
        TakeInitiativeEffect::you()
            .execute(&mut actual, &mut ctx)
            .unwrap();
        actual.refresh_continuous_state().unwrap();
        assert_eq!(actual.current_power(id), Some(5));
    }
    game.set_initiative(Some(player));

    assert!(!game.continuous_state_is_clean_public());
    game.refresh_continuous_state().unwrap();
    assert_eq!(game.current_power(id), Some(5));
    game.set_initiative(Some(player));
    assert!(game.continuous_state_is_clean_public());
    let mut copy = game.clone();
    copy.set_initiative(None);
    copy.refresh_continuous_state().unwrap();
    assert_eq!(copy.current_power(id), Some(2));
    assert_eq!(game.current_power(id), Some(5));
    game.invalidate_continuous_state_public();
    game.refresh_continuous_state().unwrap();
    assert_eq!(game.current_power(id), Some(5));
}

#[test]
fn tag_spelling_cannot_erase_costs() {
    use ironsmith::{
        ChooseSpec, Modification, Until,
        costs::Cost,
        effects::{ApplyContinuousEffect, SequenceEffect},
        types::CardType,
    };
    for tag in ["typed_probe", "normal"] {
        let marker = Effect::new(ApplyContinuousEffect::with_spec(
            ChooseSpec::Source,
            Modification::AddCardTypes(vec![CardType::Artifact]),
            Until::EndOfTurn,
        ))
        .tag(tag);
        let seq = Effect::new(SequenceEffect::new(vec![Effect::pay_life(3), marker]));
        let direct = Cost::try_from_runtime_effect(seq.clone()).unwrap();
        let model = Cost::from_model(ironsmith_core::Cost::Effect(seq)).unwrap();

        assert!(direct.effect_ref().is_some());
        assert!(model.effect_ref().is_some());
        assert_eq!(direct, model);
    }
}

#[test]
fn suspension_returns_the_prompt_and_rolls_back_the_operation() {
    use ironsmith::{
        decision::DecisionMaker, decisions::context::BooleanContext, game_state::StackEntry,
    };
    struct Ask(bool);
    impl DecisionMaker for Ask {
        fn decide_boolean(&mut self, _: &GameState, _: &BooleanContext) -> bool {
            self.0 = true;
            false
        }
        fn awaiting_choice(&self) -> bool {
            self.0
        }
    }
    let mut game = GameState::new(vec!["Alice".into(), "Bob".into()], 20);
    let player = PlayerId::from_index(0);
    let source = game.new_object_id();
    game.push_to_stack(StackEntry::ability(
        source,
        player,
        vec![
            Effect::gain_life(1),
            Effect::may(vec![Effect::gain_life(2)]),
        ],
    ));
    let mut dm = Ask(false);
    let result = ironsmith::game_loop::resolve_stack_entry_with(&mut game, &mut dm);

    assert!(
        matches!(result.unwrap(), ExecutionProgress::Pending(PendingDecision::Choice(ctx)) if matches!(*ctx, ironsmith::decisions::context::DecisionContext::Boolean(_)))
    );
    assert_eq!(game.stack.len(), 1);
    assert_eq!(game.players[0].life, 20);
    let mut q = TriggerQueue::new();
    game.turn.priority_player = Some(player);
    let progress =
        ironsmith::game_loop::run_priority_loop_with(&mut game, &mut q, &mut Ask(false)).unwrap();
    assert!(matches!(
        progress,
        ExecutionProgress::Pending(PendingDecision::Choice(_))
    ));
    assert_eq!(game.stack.len(), 1);
    assert_eq!(game.players[0].life, 20);
    assert_eq!(game.turn.priority_player, Some(player));
    ironsmith::game_loop::resolve_stack_entry_with(&mut game, &mut AutoPassDecisionMaker)
        .unwrap()
        .expect_complete();
    assert!(game.stack.is_empty());
    assert_eq!(game.players[0].life, 21);
}

#[test]
fn trigger_identity_follows_typed_inputs_and_ignores_display_labels() {
    use ironsmith::triggers::{Trigger, compute_trigger_identity};
    let ability = |key, label: &str, amount: i32| ironsmith::TriggeredAbility {
        trigger: Trigger::custom(key, label.into()),
        effects: ironsmith::ResolutionProgram::from_effects(vec![Effect::gain_life(amount)]),
        choices: vec![],
        intervening_if: None,
        presentation_label: None,
    };
    let original = ability("first", "same", 2);
    let renamed = ability("first", "changed", 2);
    let different = ability("second", "same", 2);
    assert_eq!(original.trigger, renamed.trigger);
    assert_ne!(original.trigger, different.trigger);
    let key = compute_trigger_identity(&original);
    assert_eq!(key, compute_trigger_identity(&renamed));
    assert_ne!(key, compute_trigger_identity(&different));
    assert_ne!(key, compute_trigger_identity(&ability("first", "same", 3)));
}

#[test]
fn zone_order_and_turn_history_writes_invalidate_only_the_edited_branch() {
    use ironsmith::cards::builders::CardDefinitionBuilder;
    use ironsmith::ids::CardId;
    let mut game = GameState::new(vec!["Alice".into(), "Bob".into()], 20);
    let player = PlayerId::from_index(0);
    let card = CardDefinitionBuilder::new(CardId::new(), "Fixture")
        .card_types(vec![ironsmith::types::CardType::Artifact])
        .build();
    let a = game.create_object_from_definition(&card, player, Zone::Battlefield);
    let b = game.create_object_from_definition(&card, player, Zone::Battlefield);
    game.refresh_continuous_state().unwrap();
    let before = game.clone();
    let revision = game.zone_revisions().battlefield;
    assert!(game.reorder_battlefield(&[a, a]).is_err());
    assert_eq!(game.zone_revisions().battlefield, revision);
    game.reorder_battlefield(&[b, a]).unwrap();
    assert!(game.zone_revisions().battlefield > revision);
    assert!(!game.continuous_state_is_clean_public());
    game.refresh_continuous_state().unwrap();
    game.turn_store.current_turn_is_extra = true;
    assert!(!game.continuous_state_is_clean_public());
    assert!(before.continuous_state_is_clean_public());
    assert_eq!(before.battlefield.as_slice(), &[a, b]);
    game.validate_zone_consistency().unwrap();
}

#[test]
fn a_routed_choice_suspends_the_turn_before_committing_its_prefix() {
    use ironsmith::decision::{DecisionMaker, DecisionRouter};
    use ironsmith::decisions::context::BooleanContext;
    struct Wait(bool);
    impl DecisionMaker for Wait {
        fn decide_boolean(&mut self, _: &GameState, _: &BooleanContext) -> bool {
            self.0 = true;
            false
        }
        fn awaiting_choice(&self) -> bool {
            self.0
        }
    }
    let mut game = GameState::new(vec!["Alice".into(), "Bob".into()], 20);
    let player = PlayerId::from_index(0);
    let source = game.new_object_id();
    game.push_to_stack(ironsmith::game_state::StackEntry::ability(
        source,
        player,
        vec![
            Effect::gain_life(1),
            Effect::may(vec![Effect::gain_life(3)]),
        ],
    ));
    let before = game.turn.clone();
    let mut router = DecisionRouter::new(Box::new(AutoPassDecisionMaker))
        .with_player(player, Box::new(Wait(false)));
    let mut q = TriggerQueue::new();
    let mut combat = ironsmith::combat_state::new_combat();
    let progress = execute_turn_with(&mut game, &mut combat, &mut q, &mut router).unwrap();
    assert!(matches!(
        progress.expect_pending(),
        PendingDecision::Choice(_)
    ));
    assert_eq!(game.turn, before);
    assert_eq!(game.players[0].life, 20);
    assert_eq!(game.stack.len(), 1);
    assert!(q.entries.is_empty());
}

#[test]
fn names_cannot_grant_builtin_effect_capabilities() {
    use ironsmith::effects::{EffectContext, EffectExecutor, EffectKind, ExecutionError};
    use ironsmith_core::effect_capabilities::LibraryMovementPolicy;

    // Deliberately use a built-in name for an unrelated callback.
    #[derive(Debug, Clone)]
    struct GainLifeEffect;

    ironsmith::effect_defaults!(GainLifeEffect => Native;
        EffectStructure, TargetingCapability, CostCapability, PreparedActionCapability,
        ManaProductionCapability, EffectForecast
    );
    impl EffectExecutor for GainLifeEffect {
        fn execute(
            &self,
            _: &mut GameState,
            _: &mut EffectContext,
        ) -> Result<ironsmith::effect::EffectOutcome, ExecutionError> {
            Ok(ironsmith::effect::EffectOutcome::resolved())
        }
    }
    let opaque = Effect::new(GainLifeEffect);
    assert_eq!(opaque.0.effect_kind(), EffectKind::Native);
    assert_eq!(
        opaque.0.library_movement_policy(),
        LibraryMovementPolicy::Unknown
    );
    assert!(ironsmith::costs::Cost::try_from_runtime_effect(opaque).is_err());
    let builtin = Effect::gain_life(1);
    assert_eq!(builtin.0.effect_kind(), EffectKind::GainLifeEffect);
    assert_eq!(
        builtin.0.library_movement_policy(),
        LibraryMovementPolicy::Leaf
    );
}
