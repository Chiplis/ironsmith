use ironsmith::card::PowerToughness;
use ironsmith::cards::builders::CardDefinitionBuilder;
use ironsmith::decision::SelectFirstDecisionMaker;
use ironsmith::game_loop::{
    drain_pending_trigger_events, put_triggers_on_stack_with_dm, resolve_stack_entry_with,
};
use ironsmith::static_abilities::StaticAbilityId;
use ironsmith::triggers::TriggerQueue;
use ironsmith::turn_runner::{TurnAction, TurnRunner, TurnState};
use ironsmith::{CardId, CardType, GameState, PlayerId, Zone};

#[test]
fn chapter_one_delays_control_untap_and_haste_until_combat() {
    let saga = ironsmith_registry::compile_builder_to_runtime_definition(
        ironsmith_compiler::CardDefinitionBuilder::new(CardId::new(), "The Wrath of Khan"),
        "Mana cost: {2}{R}
Type: Enchantment — Saga
I — This Saga deals 4 damage to target creature an opponent controls. At the beginning of the next combat this turn, gain control of that creature until end of turn. Untap it. It gains haste until end of turn.
II — You may exile a card from your hand. If you do, draw a card.
III — Each opponent sacrifices a nontoken permanent of their choice.".to_owned(),
        false,
    ).unwrap();
    let creature = CardDefinitionBuilder::new(CardId::new(), "Survivor")
        .card_types(vec![CardType::Creature])
        .power_toughness(PowerToughness::fixed(5, 5))
        .build();
    let (alice, bob) = (PlayerId(0), PlayerId(1));
    let mut game = GameState::new(vec!["Alice".into(), "Bob".into()], 20);
    game.turn.active_player = alice;
    let target = game.create_object_from_definition(&creature, bob, Zone::Battlefield);
    game.tap(target);
    // Start with a Saga at zero lore. The first main phase triggers chapter I.
    game.create_object_from_definition(&saga, alice, Zone::Battlefield);
    let mut queue = TriggerQueue::new();
    let mut dm = SelectFirstDecisionMaker;
    for state in [TurnState::FirstMain, TurnState::BeginCombat] {
        let mut runner = TurnRunner::from_state_for_sync(state);
        assert!(matches!(
            runner.advance(&mut game, &mut queue).unwrap(),
            TurnAction::RunPriority
        ));
        drain_pending_trigger_events(&mut game, &mut queue);
        put_triggers_on_stack_with_dm(&mut game, &mut queue, &mut dm).unwrap();
        assert_eq!(game.stack.len(), 1);
        assert_eq!(game.controller_of_id(target), Some(bob));
        assert!(game.is_tapped(target));
        assert!(!game.object_has_static_ability_id(target, StaticAbilityId::Haste));
        resolve_stack_entry_with(&mut game, &mut dm)
            .unwrap()
            .expect_complete();
        assert_eq!(game.damage_on(target), 4);
    }
    assert_eq!(game.controller_of_id(target), Some(alice));
    assert!(!game.is_tapped(target));
    assert!(game.object_has_static_ability_id(target, StaticAbilityId::Haste));
}
