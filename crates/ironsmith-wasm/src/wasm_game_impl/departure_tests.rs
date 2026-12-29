fn departure_session(seats: u8) -> WasmGame {
    let mut wasm = WasmGame::new_with_registry(CardRegistry::new());
    wasm.initialize_empty_match((0..seats).map(|seat| format!("P{seat}")).collect(), 20, 1);
    wasm.game.turn.active_player = PlayerId::from_index(0);
    wasm.game.turn.turn_number = 1;
    wasm.game.turn.phase = Phase::FirstMain;
    wasm.game.turn.step = None;
    wasm.runner = Some(ironsmith::turn_runner::TurnRunner::from_state_for_sync(
        ironsmith::turn_runner::TurnState::FirstMainPriority,
    ));
    wasm.runner_awaiting_priority = true;
    wasm.deferring_priority_snapshot = true;
    wasm
}

fn departure_priority(wasm: &mut WasmGame, passes: usize) {
    let seat = PlayerId::from_index(passes as u8);
    wasm.game.turn.priority_player = Some(seat);
    wasm.priority_state
        .seed_priority_tracker_for_test(passes, wasm.game.players.len());
    wasm.pending_decision = Some(DecisionContext::Priority(
        PriorityContext::new(
            &wasm.game,
            seat,
            compute_legal_actions(&wasm.game, seat).unwrap(),
        )
        .unwrap(),
    ));
}

fn departure_spell(wasm: &mut WasmGame, controller: PlayerId, name: &str, text: &str) {
    let spell = ironsmith_registry_test::compile_to_runtime_definition(name, text, false).unwrap();
    let id = wasm
        .game
        .create_object_from_definition(&spell, controller, Zone::Stack);
    wasm.game
        .push_to_stack(ironsmith::game_state::StackEntry::new(id, controller));
    let passes = wasm.game.players.len() - 1;
    departure_priority(wasm, passes);
    dispatch_pass_priority(wasm);
}

const SPOTLIGHT: &str = "Type: Sorcery\nEach opponent chooses fame or fortune. For each player who chose fame, gain control of a creature that player controls until end of turn. Untap those creatures and they gain haste until end of turn. For each player who chose fortune, you draw a card and create a Treasure token.";

#[test]
fn phase_rules_departure_resumes_opponent_poll() {
    let _guard = crate::test_id_counter_guard();
    let [a, b, c, d] = [0, 1, 2, 3].map(PlayerId::from_index);
    let mut wasm = departure_session(4);
    departure_spell(&mut wasm, a, "Seize the Spotlight", SPOTLIGHT);
    assert_eq!(wasm.pending_decision.as_ref().unwrap().player(), b);
    dispatch_decision_select_option(&mut wasm, 0);
    assert_eq!(wasm.pending_decision.as_ref().unwrap().player(), c);
    wasm.forfeit_player(2).unwrap();
    assert!(
        matches!(&wasm.pending_decision, Some(DecisionContext::SelectOptions(ctx)) if ctx.player == d),
        "{:?}",
        wasm.pending_decision
    );
    assert_eq!(
        wasm.pending_live_continuation
            .as_ref()
            .unwrap()
            .answers
            .len(),
        1
    );
    dispatch_decision_select_option(&mut wasm, 0);
    assert!(wasm.game.stack.is_empty());
    assert!(!wasm.game.player(c).unwrap().is_in_game());
}

#[test]
fn phase_rules_departure_abandoned_resolution_returns_priority_to_active_player() {
    let _guard = crate::test_id_counter_guard();
    let mut wasm = departure_session(4);
    let a = PlayerId::from_index(0);
    let c = PlayerId::from_index(2);
    departure_spell(&mut wasm, c, "Seize the Spotlight", SPOTLIGHT);
    assert!(matches!(
        &wasm.pending_decision,
        Some(DecisionContext::SelectOptions(_))
    ));
    wasm.forfeit_player(2).unwrap();
    assert!(wasm.game.stack.is_empty());
    assert!(
        matches!(&wasm.pending_decision, Some(DecisionContext::Priority(ctx)) if ctx.player == a),
        "{:?}",
        wasm.pending_decision
    );
}

#[test]
fn phase_rules_departure_preserves_zone_choice_but_drops_departed_yes() {
    let _guard = crate::test_id_counter_guard();
    let mut wasm = departure_session(3);
    let [a, b, c] = [0, 1, 2].map(PlayerId::from_index);
    let bears = ironsmith_registry_test::compile_to_runtime_definition(
        "Grizzly Bears",
        "Type: Creature — Bear\nPower/Toughness: 2/2",
        false,
    )
    .unwrap();
    let mut hand = Vec::new();
    for player in [a, b, c] {
        for _ in 0..2 {
            hand.push(
                wasm.game
                    .create_object_from_definition(&bears, player, Zone::Hand),
            );
        }
    }
    let chosen = wasm.game.object(hand[0]).unwrap().stable_id;
    departure_spell(
        &mut wasm,
        a,
        "Show and Tell",
        "Mana cost: {2}{U}\nType: Sorcery\nEach player may put an artifact, creature, enchantment, or land card from their hand onto the battlefield.",
    );
    dispatch_decision_select_option(&mut wasm, 1);
    dispatch_manual_payment_command(
        &mut wasm,
        UiCommand::SelectObjects {
            object_ids: vec![hand[0].0],
            object_stable_ids: Vec::new(),
            object_hidden_refs: Vec::new(),
        },
    );
    dispatch_decision_select_option(&mut wasm, 1);
    assert!(
        matches!(&wasm.pending_decision, Some(DecisionContext::SelectObjects(ctx)) if ctx.player == b)
    );
    wasm.forfeit_player(1).unwrap();
    assert!(
        matches!(&wasm.pending_decision, Some(DecisionContext::Boolean(ctx)) if ctx.player == c),
        "{:?}",
        wasm.pending_decision
    );
    dispatch_decision_select_option(&mut wasm, 0);
    assert!(wasm.game.stack.is_empty());
    let id = wasm.game.find_object_by_stable_id(chosen).unwrap();
    assert_eq!(wasm.game.object(id).unwrap().zone, Zone::Battlefield);
}

#[test]
fn phase_rules_departure_reassigns_delegated_target() {
    let _guard = crate::test_id_counter_guard();
    let mut wasm = departure_session(3);
    let [a, b, c] = [0, 1, 2].map(PlayerId::from_index);
    let offering = ironsmith_registry_test::compile_to_runtime_definition(
        "Volcanic Offering",
        concat!(
            "Mana cost: {0}\nType: Instant\n",
            "Destroy target nonbasic land you don't control and target nonbasic land ",
            "of an opponent's choice you don't control.\n",
            "This spell deals 7 damage to target creature you don't control and ",
            "7 damage to target creature of an opponent's choice you don't control."
        ),
        false,
    )
    .unwrap();
    let spell = wasm
        .game
        .create_object_from_definition(&offering, a, Zone::Hand);
    let land = CardDefinitionBuilder::new(CardId::new(), "Tower")
        .card_types(vec![CardType::Land])
        .build();
    let bears = ironsmith_registry_test::compile_to_runtime_definition(
        "Grizzly Bears",
        "Type: Creature — Bear\nPower/Toughness: 2/2",
        false,
    )
    .unwrap();
    for player in [b, c] {
        wasm.game
            .create_object_from_definition(&land, player, Zone::Battlefield);
        wasm.game
            .create_object_from_definition(&bears, player, Zone::Battlefield);
    }
    let tower = wasm
        .game
        .create_object_from_definition(&land, c, Zone::Battlefield);
    departure_priority(&mut wasm, 0);
    dispatch_priority_action_matching(
        &mut wasm,
        |action| matches!(action, LegalAction::CastSpell { spell_id, .. } if *spell_id == spell),
    );
    dispatch_manual_payment_command(
        &mut wasm,
        UiCommand::SelectTargets {
            targets: vec![TargetInput::Object { object: tower.0 }],
        },
    );
    dispatch_decision_select_option(&mut wasm, 0);
    assert!(
        matches!(&wasm.pending_decision, Some(DecisionContext::Targets(ctx)) if ctx.player == b)
    );
    wasm.forfeit_player(1).unwrap();
    assert!(
        matches!(&wasm.pending_decision, Some(DecisionContext::Targets(ctx)) if ctx.player == c),
        "{:?}",
        wasm.pending_decision
    );
    let cast = wasm.priority_state.pending_cast.as_ref().unwrap();
    assert_eq!(
        cast.chosen_targets,
        vec![ironsmith::game_state::Target::Object(tower)]
    );
    wasm.cancel_decision().unwrap();
    assert!(!wasm.game.player(b).unwrap().is_in_game());
}

#[test]
fn phase_rules_departure_preserves_unless_payment_poll() {
    let _guard = crate::test_id_counter_guard();
    let mut wasm = departure_session(3);
    let [a, b, c] = [0, 1, 2].map(PlayerId::from_index);
    for seat in [a, b, c] {
        for _ in 0..2 {
            wasm.game.create_object_from_definition(
                &ironsmith_registry_test::cards::definitions::basic_mountain(),
                seat,
                Zone::Battlefield,
            );
        }
    }
    let bears = ironsmith_registry_test::compile_to_runtime_definition(
        "Grizzly Bears",
        "Type: Creature — Bear\nPower/Toughness: 2/2",
        false,
    )
    .unwrap();
    let bear = wasm
        .game
        .create_object_from_definition(&bears, a, Zone::Battlefield);
    departure_spell(
        &mut wasm,
        a,
        "Rhystic Shield",
        "Mana cost: {1}{W}\nType: Instant\nCreatures you control get +0/+1 until end of turn. They get an additional +0/+2 until end of turn unless any player pays {2}.",
    );
    assert_eq!(wasm.pending_decision.as_ref().unwrap().player(), a);
    dispatch_decision_select_option(&mut wasm, 0);
    assert_eq!(wasm.pending_decision.as_ref().unwrap().player(), b);
    wasm.forfeit_player(1).unwrap();
    assert_eq!(wasm.pending_decision.as_ref().unwrap().player(), c);
    dispatch_decision_select_option(&mut wasm, 0);
    assert!(wasm.game.stack.is_empty());
    assert_eq!(wasm.game.calculated_toughness(bear), Some(5));
}

#[test]
fn phase_rules_departure_while_retargeting_completes_copy_trigger() {
    use ironsmith::{
        Effect, StackEntry, Target,
        effect::EffectId,
        effects::stack::{ChooseNewTargetsEffect, CopySpellEffect},
        game_loop::{
            build_target_assignments, extract_target_requirements_from_program_with_modes,
        },
        target::{ChooseSpec, PlayerFilter},
    };
    let _guard = crate::test_id_counter_guard();
    let mut wasm = departure_session(3);
    let [a, b] = [0, 1].map(PlayerId::from_index);
    let helix = ironsmith_registry_test::compile_to_runtime_definition(
        "Lightning Helix",
        "Type: Instant\nLightning Helix deals 3 damage to any target and you gain 3 life.",
        false,
    )
    .unwrap();
    let id = wasm
        .game
        .create_object_from_definition(&helix, b, Zone::Stack);
    let mut entry = StackEntry::new(id, b);
    entry.targets = vec![Target::Player(a)];
    let requirements = extract_target_requirements_from_program_with_modes(
        &wasm.game,
        helix.spell_effect.as_ref().unwrap(),
        b,
        Some(id),
        None,
    );
    entry.target_assignments = build_target_assignments(&requirements, &entry.targets, 0).unwrap();
    wasm.game.push_to_stack(entry);
    // The delayed trigger and the copying player have different controllers.
    let source = wasm
        .game
        .create_object_from_definition(&helix, a, Zone::Graveyard);
    let copy = CopySpellEffect::new_for_player(
        ChooseSpec::SpecificObject(id),
        2,
        PlayerFilter::Specific(b),
    );
    wasm.game.push_to_stack(StackEntry::ability(
        source,
        a,
        vec![
            Effect::with_id(0, Effect::new(copy)),
            Effect::new(ChooseNewTargetsEffect::new(EffectId(0), true)),
        ],
    ));
    departure_priority(&mut wasm, 2);
    dispatch_pass_priority(&mut wasm);
    assert!(
        matches!(&wasm.pending_decision, Some(DecisionContext::Boolean(ctx)) if ctx.player == b),
        "{:?}",
        wasm.pending_decision
    );
    wasm.forfeit_player(1).unwrap();
    assert!(wasm.game.stack.is_empty());
    assert!(
        matches!(&wasm.pending_decision, Some(DecisionContext::Priority(ctx)) if ctx.player == a)
    );
}
