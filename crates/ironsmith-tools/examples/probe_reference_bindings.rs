//! Exercise fight, earthbend and conditional damage references from audit_card_references.py.
use ironsmith::card::{CardBuilder, PowerToughness};
use ironsmith::combat_state::{AttackTarget, AttackerInfo, CombatState};
use ironsmith::decision::SelectFirstDecisionMaker;
use ironsmith::events::combat::{AttackEventTarget, CreatureAttackedEvent};
use ironsmith::game_loop::{
    drain_pending_trigger_events, put_triggers_on_stack_with_dm, resolve_stack_entry_with,
};
use ironsmith::triggers::{TriggerEvent, TriggerQueue, check_triggers};
use ironsmith::{CardId, CardType, GameState, Phase, PlayerId, Step, Zone};

fn main() {
    std::thread::Builder::new()
        .stack_size(64 * 1024 * 1024)
        .spawn(run)
        .unwrap()
        .join()
        .unwrap();
}

fn run() {
    check_returned_haste();
    check_earthbend_and_damage();
    let payload = ironsmith_tools::load_card_by_name("cards.json", "Hans Eriksson")
        .unwrap()
        .unwrap();
    let def = ironsmith_tools::compile_runtime_definition_from_payload(&payload).unwrap();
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
        println!(
            "{phase} damage: Hans {}, Visitor {}",
            game.damage_on(hans),
            game.damage_on(entered)
        );
    }
    println!("Expected fight damage: Hans 3, Visitor 1");
}
fn check_earthbend_and_damage() {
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
    use ironsmith::object::CounterType;
    let names = vec![
        "Beifong's Bounty Hunters".to_owned(),
        "Burrog Barrage".to_owned(),
    ];
    let cards = ironsmith_tools::load_card_payloads_by_names("cards.json", &names).unwrap();
    for payload in cards.values().flatten() {
        let def = ironsmith_tools::compile_runtime_definition_from_payload(payload).unwrap();
        let (alice, bob) = (PlayerId(0), PlayerId(1));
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
            if payload.name.starts_with("Beifong") {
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
                println!(
                    "Hunters power {:?}, dead creature {power}, earthbend counters {}",
                    game.calculated_power(hunters),
                    game.counter_count(land, CounterType::PlusOnePlusOne)
                );
            } else {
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
                        .find(
                            |a| matches!(a,LegalAction::CastSpell{spell_id,..} if *spell_id==spell),
                        )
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
                    let resolution = resolve_stack_entry_with(&mut game, &mut dm);
                    println!(
                        "Barrage cast {cast} with initial power {power}: {resolution:?}, current power {:?}, damage {}",
                        game.calculated_power(ally),
                        game.damage_on(enemy) - before
                    );
                }
            }
        }
    }
}

fn check_returned_haste() {
    use ironsmith::events::{BeginningOfEndStepEvent, BeginningOfUpkeepEvent};
    use ironsmith::static_abilities::StaticAbilityId;
    use ironsmith::triggers::check_delayed_triggers;
    let payload = ironsmith_tools::load_card_by_name("cards.json", "Obzedat, Ghost Council")
        .unwrap()
        .unwrap();
    let def = ironsmith_tools::compile_runtime_definition_from_payload(&payload).unwrap();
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
    println!(
        "Obzedat returned with haste: {}",
        game.object_has_static_ability_id(returned, StaticAbilityId::Haste)
    );
}
