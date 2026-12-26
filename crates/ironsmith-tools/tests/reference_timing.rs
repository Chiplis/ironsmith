use ironsmith::card::{CardBuilder, PowerToughness};
use ironsmith::combat_state::{AttackTarget, AttackerInfo, CombatState};
use ironsmith::decision::SelectFirstDecisionMaker;
use ironsmith::events::combat::{AttackEventTarget, CreatureAttackedEvent};
use ironsmith::game_loop::{
    drain_pending_trigger_events, put_triggers_on_stack_with_dm, resolve_stack_entry_with,
};
use ironsmith::triggers::{TriggerEvent, TriggerQueue, check_triggers};
use ironsmith::{CardId, CardType, GameState, Phase, PlayerId, Step, Zone};

#[test]
fn hans_fights_the_creature_that_entered() {
    let def = ironsmith_tools::parse_card_definition_with_runtime_builder(
        "Hans Eriksson",
        r#"Mana cost: {2}{R}{G}
Type: Legendary Creature — Human Scout
First printed set: Commander Legends
Power/Toughness: 1/4
Whenever Hans Eriksson attacks, reveal the top card of your library. If it's a creature card, put it onto the battlefield tapped and attacking defending player or a planeswalker they control. Otherwise, put that card into your hand. When you put a creature card onto the battlefield this way, it fights Hans Eriksson."#,
        false,
    ).unwrap();
    let mut game = GameState::new(vec!["Alice".into(), "Bob".into()], 20);
    let (alice, bob) = (PlayerId(0), PlayerId(1));
    game.turn.active_player = alice;
    game.turn.phase = Phase::Combat;
    game.turn.step = Some(Step::DeclareAttackers);
    let hans = game.create_object_from_definition(&def, alice, Zone::Battlefield);
    let card = CardBuilder::new(CardId::new(), "Visitor")
        .card_types(vec![CardType::Creature])
        .power_toughness(PowerToughness::fixed(3, 5))
        .build();
    let visitor = game.create_object_from_card(&card, alice, Zone::Library);
    let stable = game.object(visitor).unwrap().stable_id;
    game.combat = Some(CombatState {
        attackers: vec![AttackerInfo {
            creature: hans,
            target: AttackTarget::Player(bob),
        }],
        ..Default::default()
    });
    let event = TriggerEvent::new(
        CreatureAttackedEvent::new(hans, AttackEventTarget::Player(bob)),
        Default::default(),
    );
    let mut queue = TriggerQueue::new();
    for entry in check_triggers(&game, &event) {
        queue.add(entry);
    }
    let mut dm = SelectFirstDecisionMaker;
    for phase in ["attack", "fight"] {
        drain_pending_trigger_events(&mut game, &mut queue);
        put_triggers_on_stack_with_dm(&mut game, &mut queue, &mut dm).unwrap();
        assert_eq!(game.stack.len(), 1, "{phase}");
        resolve_stack_entry_with(&mut game, &mut dm)
            .unwrap()
            .expect_complete();
        let entered = game.find_object_by_stable_id(stable).unwrap();
        assert_eq!(game.object(entered).unwrap().zone, Zone::Battlefield);

        if phase == "fight" {
            assert_eq!(game.damage_on(hans), 3);
            assert_eq!(game.damage_on(entered), 1);
        }
    }
}

#[test]
fn earthbend_uses_dead_creatures_power() {
    use ironsmith::object::CounterType;
    let def = ironsmith_tools::parse_card_definition_with_runtime_builder(
        "Beifong's Bounty Hunters",
        r#"Mana cost: {2}{B}{G}
Type: Creature — Human Mercenary
First printed set: Avatar: The Last Airbender Promos
Power/Toughness: 4/4
Whenever a nonland creature you control dies, earthbend X, where X is that creature's power. (Target land you control becomes a 0/0 creature with haste that's still a land. Put X +1/+1 counters on it. When it dies or is exiled, return it to the battlefield tapped.)"#,
        false,
    ).unwrap();
    let alice = PlayerId(0);
    let mut dm = SelectFirstDecisionMaker;
    for power in [2, 7] {
        let mut game = GameState::new(vec!["Alice".into(), "Bob".into()], 20);
        game.turn.active_player = alice;
        game.turn.phase = Phase::FirstMain;
        let attacker = CardBuilder::new(CardId::new(), "Ally")
            .card_types(vec![CardType::Creature])
            .power_toughness(PowerToughness::fixed(power, 8))
            .build();
        let ally = game.create_object_from_card(&attacker, alice, Zone::Battlefield);
        let hunters = game.create_object_from_definition(&def, alice, Zone::Battlefield);
        let card = CardBuilder::new(CardId::new(), "Land")
            .card_types(vec![CardType::Land])
            .build();
        let land = game.create_object_from_card(&card, alice, Zone::Battlefield);
        let mut queue = TriggerQueue::new();
        game.move_object_by_effect(ally, Zone::Graveyard).unwrap();
        drain_pending_trigger_events(&mut game, &mut queue);
        put_triggers_on_stack_with_dm(&mut game, &mut queue, &mut dm).unwrap();
        assert_eq!(game.stack.len(), 1);
        resolve_stack_entry_with(&mut game, &mut dm)
            .unwrap()
            .expect_complete();

        assert_eq!(game.calculated_power(hunters), Some(4));
        assert_eq!(
            game.counter_count(land, CounterType::PlusOnePlusOne),
            power as u32
        );
    }
}

#[test]
fn barrage_damage_is_independent_of_the_conditional_bonus() {
    use ironsmith::decision::{DecisionMaker, GameProgress, LegalAction, compute_legal_actions};
    use ironsmith::game_loop::{
        PriorityLoopState, PriorityResponse, apply_decision_context_with_dm,
        apply_priority_response_with_dm,
    };
    use ironsmith::game_state::Target;
    struct Both(Vec<Target>);
    impl DecisionMaker for Both {
        fn answers_player_choices(&self) -> bool {
            false
        }
        fn decide_targets(
            &mut self,
            _: &GameState,
            ctx: &ironsmith::decisions::context::TargetsContext,
        ) -> Vec<Target> {
            assert_eq!(ctx.requirements.len(), 2);
            for (req, target) in ctx.requirements.iter().zip(&self.0) {
                assert!(req.legal_targets.contains(target));
            }
            self.0.clone()
        }
    }
    let def = ironsmith_tools::parse_card_definition_with_runtime_builder(
        "Burrog Barrage",
        r#"Mana cost: {1}{G}
Type: Instant
First printed set: Secrets of Strixhaven
Target creature you control gets +1/+0 until end of turn if you've cast another instant or sorcery spell this turn. Then it deals damage equal to its power to up to one target creature an opponent controls."#,
        false,
    ).unwrap();
    let (alice, bob) = (PlayerId(0), PlayerId(1));

    for power in [2, 7] {
        let mut game = GameState::new(vec!["Alice".into(), "Bob".into()], 20);
        game.turn.active_player = alice;
        game.turn.phase = Phase::FirstMain;
        let attacker = CardBuilder::new(CardId::new(), "Ally")
            .card_types(vec![CardType::Creature])
            .power_toughness(PowerToughness::fixed(power, 8))
            .build();
        let ally = game.create_object_from_card(&attacker, alice, Zone::Battlefield);
        let enemy = game.create_object_from_card(&attacker, bob, Zone::Battlefield);
        let mut dm = Both(vec![Target::Object(ally), Target::Object(enemy)]);
        game.turn.priority_player = Some(alice);
        game.turn.turn_number = 3;
        game.player_mut(alice)
            .unwrap()
            .mana_pool
            .add(ironsmith::mana::ManaSymbol::Green, 10);
        for cast in 1..=2 {
            let spell = game.create_object_from_definition(&def, alice, Zone::Hand);
            let action = compute_legal_actions(&game, alice)
                .unwrap()
                .into_iter()
                .find(|a| matches!(a,LegalAction::CastSpell{spell_id,..} if *spell_id==spell))
                .unwrap();
            let mut queue = TriggerQueue::new();
            let mut state = PriorityLoopState::new(game.players_in_game());
            let mut result = apply_priority_response_with_dm(
                &mut game,
                &mut queue,
                &mut state,
                &PriorityResponse::PriorityAction(action),
                &mut dm,
            )
            .unwrap();
            for _ in 0..32 {
                if state.pending_cast.is_none() && !game.stack.is_empty() {
                    break;
                }
                let GameProgress::NeedsDecisionCtx(ctx) = result else {
                    panic!("{result:?}")
                };
                result = apply_decision_context_with_dm(
                    &mut game, &mut queue, &mut state, &ctx, &mut dm,
                )
                .unwrap();
            }
            assert_eq!(game.stack[0].targets, dm.0);
            let before = game.damage_on(enemy);
            resolve_stack_entry_with(&mut game, &mut dm)
                .unwrap()
                .expect_complete();
            assert_eq!(game.damage_on(enemy) - before, power as u32 + cast - 1);
        }
    }
}

#[test]
fn delayed_return_grants_haste_to_new_object() {
    use ironsmith::events::{BeginningOfEndStepEvent, BeginningOfUpkeepEvent};
    use ironsmith::static_abilities::StaticAbilityId;
    use ironsmith::triggers::check_delayed_triggers;
    let def = ironsmith_tools::parse_card_definition_with_runtime_builder(
        "Obzedat, Ghost Council",
        r#"Mana cost: {1}{W}{W}{B}{B}
Type: Legendary Creature — Spirit Advisor
First printed set: Gatecrash
Power/Toughness: 5/5
When Obzedat enters, target opponent loses 2 life and you gain 2 life.
At the beginning of your end step, you may exile Obzedat. If you do, return it to the battlefield under its owner's control at the beginning of your next upkeep. It gains haste."#,
        false,
    ).unwrap();
    let mut game = GameState::new(vec!["Alice".into(), "Bob".into()], 20);
    let alice = PlayerId(0);
    game.turn.active_player = alice;
    game.turn.phase = Phase::Ending;
    game.turn.step = Some(Step::End);
    let original = game.create_object_from_definition(&def, alice, Zone::Battlefield);
    let stable = game.object(original).unwrap().stable_id;
    let mut dm = SelectFirstDecisionMaker;
    let mut queue = TriggerQueue::new();
    let end = TriggerEvent::new(BeginningOfEndStepEvent::new(alice), Default::default());
    for entry in check_triggers(&game, &end) {
        queue.add(entry);
    }
    put_triggers_on_stack_with_dm(&mut game, &mut queue, &mut dm).unwrap();
    assert_eq!(game.stack.len(), 1);
    resolve_stack_entry_with(&mut game, &mut dm)
        .unwrap()
        .expect_complete();
    let exiled = game.find_object_by_stable_id(stable).unwrap();
    assert_eq!(game.object(exiled).unwrap().zone, Zone::Exile);
    game.next_turn();
    game.next_turn();
    assert_eq!(game.turn.active_player, alice);
    game.turn.phase = Phase::Beginning;
    game.turn.step = Some(Step::Upkeep);
    let upkeep = TriggerEvent::new(BeginningOfUpkeepEvent::new(alice), Default::default());
    for entry in check_delayed_triggers(&mut game, &upkeep) {
        queue.add(entry);
    }
    put_triggers_on_stack_with_dm(&mut game, &mut queue, &mut dm).unwrap();
    assert_eq!(game.stack.len(), 1);
    resolve_stack_entry_with(&mut game, &mut dm)
        .unwrap()
        .expect_complete();
    game.refresh_continuous_state().unwrap();
    let returned = game.find_object_by_stable_id(stable).unwrap();
    assert_eq!(game.object(returned).unwrap().zone, Zone::Battlefield);

    assert!(game.object_has_static_ability_id(returned, StaticAbilityId::Haste));
}

#[derive(Default)]
struct Payment {
    accept: bool,
    calls: usize,
}
impl ironsmith::decision::DecisionMaker for Payment {
    fn decide_number(
        &mut self,
        _: &GameState,
        ctx: &ironsmith::decisions::context::NumberContext,
    ) -> u32 {
        2u32.clamp(ctx.min, ctx.max)
    }
    fn decide_boolean(
        &mut self,
        _: &GameState,
        _: &ironsmith::decisions::context::BooleanContext,
    ) -> bool {
        self.calls += 1;
        self.accept
    }
}
fn check_optional_delay(def: ironsmith::CardDefinition, attack: bool) {
    use ironsmith::mana::ManaSymbol;
    for accept in [false, true] {
        let mut game = GameState::new(vec!["Alice".into(), "Bob".into()], 20);
        let (alice, bob) = (PlayerId(0), PlayerId(1));
        game.turn.active_player = alice;
        let source = game.create_object_from_definition(&def, alice, Zone::Battlefield);
        game.player_mut(alice).unwrap().mana_pool.add(
            if attack {
                ManaSymbol::Red
            } else {
                ManaSymbol::Black
            },
            3,
        );
        let card = CardBuilder::new(CardId::new(), "Graveyard creature")
            .card_types(vec![CardType::Creature])
            .power_toughness(PowerToughness::fixed(3, 5))
            .build();
        game.create_object_from_card(&card, alice, Zone::Graveyard);
        let event = if attack {
            game.turn.phase = Phase::Combat;
            game.turn.step = Some(Step::DeclareAttackers);
            game.combat = Some(CombatState {
                attackers: vec![AttackerInfo {
                    creature: source,
                    target: AttackTarget::Player(bob),
                }],
                ..Default::default()
            });
            TriggerEvent::new(
                CreatureAttackedEvent::new(source, AttackEventTarget::Player(bob)),
                Default::default(),
            )
        } else {
            game.turn.phase = Phase::Beginning;
            game.turn.step = Some(Step::Upkeep);
            TriggerEvent::new(
                ironsmith::events::BeginningOfUpkeepEvent::new(alice),
                Default::default(),
            )
        };
        let mut dm = Payment { accept, calls: 0 };
        let mut queue = TriggerQueue::new();
        for entry in check_triggers(&game, &event) {
            queue.add(entry);
        }
        put_triggers_on_stack_with_dm(&mut game, &mut queue, &mut dm).unwrap();
        assert_eq!(game.stack.len(), 1);
        resolve_stack_entry_with(&mut game, &mut dm)
            .unwrap()
            .expect_complete();
        assert!(dm.calls > 0);
        let expected = if !accept {
            0
        } else if attack {
            2
        } else {
            1
        };
        assert_eq!(
            game.battlefield.len(),
            1 + expected,
            "objects after payment"
        );
        for &id in game.battlefield.iter().filter(|&&id| id != source) {
            if attack {
                assert!(game.is_tapped(id));
            } else {
                assert!(game.object_has_static_ability_id(
                    id,
                    ironsmith::static_abilities::StaticAbilityId::Haste
                ));
            }
        }
        assert_eq!(
            game.effect_store.delayed_triggers.len(),
            usize::from(accept),
            "payment {accept}"
        );
        let event = TriggerEvent::new(
            ironsmith::events::BeginningOfEndStepEvent::new(alice),
            Default::default(),
        );
        for entry in ironsmith::triggers::check_delayed_triggers(&mut game, &event) {
            queue.add(entry);
        }
        put_triggers_on_stack_with_dm(&mut game, &mut queue, &mut dm).unwrap();
        assert_eq!(game.stack.len(), usize::from(accept));
        if accept {
            resolve_stack_entry_with(&mut game, &mut dm)
                .unwrap()
                .expect_complete();
            assert_eq!(game.battlefield.len(), 1);
        }
    }
}

#[test]
fn kheru_lich_lord_only_schedules_exile_after_payment() {
    let def = ironsmith_tools::parse_card_definition_with_runtime_builder(
        "Kheru Lich Lord",
        r#"Mana cost: {3}{B}{G}{U}
Type: Creature — Zombie Wizard
First printed set: Khans of Tarkir
Power/Toughness: 4/4
At the beginning of your upkeep, you may pay {2}{B}. If you do, return a creature card at random from your graveyard to the battlefield. It gains flying, trample, and haste. Exile that card at the beginning of your next end step. If it would leave the battlefield, exile it instead of putting it anywhere else."#,
        false,
    ).unwrap();
    check_optional_delay(def, false);
}

#[test]
fn tilonallis_summoner_only_schedules_exile_after_payment() {
    let def = ironsmith_tools::parse_card_definition_with_runtime_builder(
        "Tilonalli's Summoner",
        r#"Mana cost: {1}{R}
Type: Creature — Human Shaman
First printed set: Rivals of Ixalan Promos
Power/Toughness: 1/1
Ascend (If you control ten or more permanents, you get the city's blessing for the rest of the game.)
Whenever this creature attacks, you may pay {X}{R}. If you do, create X 1/1 red Elemental creature tokens that are tapped and attacking. At the beginning of the next end step, exile those tokens unless you have the city's blessing."#,
        false,
    ).unwrap();
    check_optional_delay(def, true);
}

#[test]
fn killer_instinct_only_grants_haste_and_schedules_sacrifice_for_a_creature() {
    use ironsmith::events::{BeginningOfEndStepEvent, BeginningOfUpkeepEvent};
    use ironsmith::static_abilities::StaticAbilityId;
    use ironsmith::triggers::check_delayed_triggers;
    let def = ironsmith_tools::parse_card_definition_with_runtime_builder(
        "Killer Instinct",
        r#"Mana cost: {4}{R}{G}
Type: Enchantment
First printed set: Guildpact
At the beginning of your upkeep, reveal the top card of your library. If it's a creature card, put it onto the battlefield. That creature gains haste until end of turn. Sacrifice it at the beginning of the next end step."#,
        false,
    ).unwrap();
    for creature in [false, true] {
        let alice = PlayerId(0);
        let mut game = GameState::new(vec!["Alice".into(), "Bob".into()], 20);
        game.turn.active_player = alice;
        game.turn.phase = Phase::Beginning;
        game.turn.step = Some(Step::Upkeep);
        let source = game.create_object_from_definition(&def, alice, Zone::Battlefield);
        let card = CardBuilder::new(CardId::new(), "Revealed")
            .card_types(vec![if creature {
                CardType::Creature
            } else {
                CardType::Land
            }])
            .power_toughness(PowerToughness::fixed(2, 3))
            .build();
        let top = game.create_object_from_card(&card, alice, Zone::Library);
        let stable = game.object(top).unwrap().stable_id;
        let mut queue = TriggerQueue::new();
        let upkeep = TriggerEvent::new(BeginningOfUpkeepEvent::new(alice), Default::default());
        for entry in check_triggers(&game, &upkeep) {
            queue.add(entry);
        }
        let mut dm = SelectFirstDecisionMaker;
        put_triggers_on_stack_with_dm(&mut game, &mut queue, &mut dm).unwrap();
        assert_eq!(game.stack.len(), 1);
        resolve_stack_entry_with(&mut game, &mut dm)
            .unwrap()
            .expect_complete();
        game.refresh_continuous_state().unwrap();
        let current = game.find_object_by_stable_id(stable).unwrap();
        assert_eq!(
            game.object(current).unwrap().zone,
            if creature {
                Zone::Battlefield
            } else {
                Zone::Library
            }
        );
        assert_eq!(
            game.object_has_static_ability_id(current, StaticAbilityId::Haste),
            creature
        );
        assert!(!game.object_has_static_ability_id(source, StaticAbilityId::Haste));
        game.turn.phase = Phase::Ending;
        game.turn.step = Some(Step::End);
        let end = TriggerEvent::new(BeginningOfEndStepEvent::new(alice), Default::default());
        for entry in check_delayed_triggers(&mut game, &end) {
            queue.add(entry);
        }
        put_triggers_on_stack_with_dm(&mut game, &mut queue, &mut dm).unwrap();
        assert_eq!(game.stack.len(), usize::from(creature));
        if creature {
            resolve_stack_entry_with(&mut game, &mut dm)
                .unwrap()
                .expect_complete();
            let departed = game.find_object_by_stable_id(stable).unwrap();
            assert_eq!(game.object(departed).unwrap().zone, Zone::Graveyard);
        }
    }
}

#[path = "reference_timing/catalog.rs"]
mod catalog;
