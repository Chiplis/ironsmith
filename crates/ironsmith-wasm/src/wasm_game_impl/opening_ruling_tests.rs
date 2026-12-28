//! CR 103.6. Verify offered pregame actions before and after all players keep.
use super::{
    CardDefinition, DecisionContext, LegalAction, MatchFormatInput, PregameState, WasmGame,
};
use ironsmith::{ObjectId, PlayerId, Zone};
use serde_json::{Value, json};
use std::{
    fs,
    io::{BufRead, BufReader, BufWriter, Write},
    panic::{AssertUnwindSafe, catch_unwind},
    path::Path,
};

fn load(root: &Path, route: &str) -> CardDefinition {
    assert!(
        route
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_'))
    );
    let data = fs::read(
        root.join("web/ui/public/cards")
            .join(format!("{route}.json")),
    )
    .unwrap();
    let mut obj: Value = serde_json::from_slice(&data).unwrap();
    ironsmith_runtime_catalog::artifact_materializer::materialize_definition(
        serde_json::from_value(obj["artifacts"][0]["payload"]["definition"].take()).unwrap(),
    )
    .unwrap()
}
fn menu(s: &WasmGame, p: PlayerId) -> Vec<LegalAction> {
    let Some(DecisionContext::Priority(c)) = s.build_pregame_decision().unwrap() else {
        panic!("expected a pregame priority decision for {p:?}")
    };
    assert_eq!(c.player, p);
    c.actions.iter().cloned().collect()
}
fn act(s: &mut WasmGame, p: PlayerId, action: LegalAction) {
    assert!(menu(s, p).contains(&action), "missing {action:?}");
    s.apply_pregame_priority_action(action).unwrap();
    s.normalize_pregame_state().unwrap();
}
fn available(actions: &[LegalAction]) -> Vec<ObjectId> {
    actions
        .iter()
        .filter_map(|a| {
            if let LegalAction::UsePregameAction { card_id, .. } = a {
                Some(*card_id)
            } else {
                None
            }
        })
        .collect()
}

fn begin_first_copy(
    s: &mut WasmGame,
    card: &CardDefinition,
    seat: usize,
) -> (PlayerId, ObjectId, ObjectId) {
    s.initialize_empty_match(vec!["Alice".into(), "Bob".into()], 20, 73);
    let order = s.game.turn_store.turn_order.to_vec();
    let player = order[seat];
    let first = s
        .game
        .create_object_from_definition(card, player, Zone::Hand);
    let other = s
        .game
        .create_object_from_definition(card, player, Zone::Hand);
    s.pregame = Some(PregameState::new(&order, 2, MatchFormatInput::Normal));
    for &p in &order {
        act(s, p, LegalAction::KeepOpeningHand);
    }
    for &p in &order[..seat] {
        act(s, p, LegalAction::ContinuePregame);
    }
    let action = menu(s, player)
        .into_iter()
        .find(|a| matches!(a, LegalAction::UsePregameAction { card_id, .. } if *card_id == first))
        .unwrap();
    act(s, player, action);
    s.advance_until_decision().unwrap();
    (player, first, other)
}

fn choose_elf(s: &mut WasmGame) {
    let Some(DecisionContext::SelectOptions(ctx)) = &s.pending_decision else {
        panic!("expected a creature type before the Leyline enters");
    };
    let elf = ctx
        .options
        .iter()
        .find(|o| o.description == "Elf")
        .unwrap()
        .index;
    choose_option(s, elf);
}

fn choose_option(s: &mut WasmGame, index: usize) {
    // Exercise command routing without serializing the browser snapshot on native.
    s.deferring_priority_snapshot = true;
    s.dispatch_routed_command(
        super::UiCommand::SelectOptions {
            option_indices: vec![index],
        },
        0.0,
    )
    .unwrap();
    s.deferring_priority_snapshot = false;
}

#[test]
fn opening_entry_waits_for_the_chosen_type_then_resumes_the_same_player() {
    let _guard = crate::test_id_counter_guard();
    let mut s = WasmGame::new();
    let leyline = ironsmith_registry_test::compile_to_runtime_definition(
        "Leyline of Transformation",
        "Type: Enchantment\n\
         If this card is in your opening hand, you may begin the game with it on the battlefield.\n\
         As this enchantment enters, choose a creature type.",
        false,
    )
    .unwrap();
    let (player, first, second) = begin_first_copy(&mut s, &leyline, 0);
    let Some(DecisionContext::SelectOptions(ctx)) = &s.pending_decision else {
        panic!("expected a creature type before the Leyline enters");
    };
    assert_eq!(ctx.player, player);
    assert!(s.game.battlefield.is_empty());
    assert_eq!(s.game.object(first).unwrap().zone, Zone::Hand);
    let invalid = super::UiCommand::SelectOptions {
        option_indices: vec![ctx.options.len()],
    };
    assert!(s.dispatch_routed_command(invalid, 0.0).is_err());
    assert!(s.game.battlefield.is_empty());

    choose_elf(&mut s);
    assert_eq!(s.game.battlefield.len(), 1);
    assert_eq!(
        s.game.chosen_creature_type(s.game.battlefield[0]),
        Some(ironsmith::types::Subtype::Elf)
    );
    assert_eq!(available(&menu(&s, player)), vec![second]);
}

#[test]
fn opening_entry_applies_luck_once_before_the_exile_choice() {
    let _guard = crate::test_id_counter_guard();
    let mut s = WasmGame::new();
    let caverns = ironsmith_registry_test::cards::definitions::gemstone_caverns();
    let (player, _, other) = begin_first_copy(&mut s, &caverns, 1);
    assert_eq!(s.game.battlefield.len(), 1);
    let land = s.game.object(s.game.battlefield[0]).unwrap();
    assert_eq!(
        land.counters.get(&ironsmith::object::CounterType::Luck),
        Some(&1)
    );
    let Some(DecisionContext::SelectObjects(ctx)) = &s.pending_decision else {
        panic!("expected the post-entry exile choice");
    };
    assert_eq!(ctx.player, player);
    assert_eq!((ctx.min, ctx.max), (1, Some(1)));
    assert_eq!(ctx.candidates.len(), 1);
    assert_eq!(ctx.candidates[0].id, other);
}

#[test]
fn opening_entry_replays_multiple_choices_before_exiling() {
    use ironsmith::ability::Ability;
    use ironsmith::static_abilities::StaticAbility;

    let _guard = crate::test_id_counter_guard();
    let mut s = WasmGame::new();
    // A synthetic combination exercises two pauses and the post-entry cost.
    let mut card = ironsmith_registry_test::cards::definitions::gemstone_caverns();
    card.abilities.push(Ability::static_ability(
        StaticAbility::choose_creature_type_as_enters(
            "As this land enters, choose a creature type.".into(),
        ),
    ));
    card.abilities.push(Ability::static_ability(
        StaticAbility::choose_color_as_enters(None, "As this land enters, choose a color.".into()),
    ));
    let (_, first, other) = begin_first_copy(&mut s, &card, 1);
    choose_elf(&mut s);
    assert!(matches!(
        s.pending_decision,
        Some(DecisionContext::Colors(_))
    ));
    assert_eq!(s.game.object(first).unwrap().zone, Zone::Hand);
    assert!(s.game.battlefield.is_empty());
    choose_option(&mut s, 0);
    let land = s.game.battlefield[0];
    assert_eq!(
        s.game.chosen_creature_type(land),
        Some(ironsmith::types::Subtype::Elf)
    );
    assert!(s.game.chosen_color(land).is_some());
    let Some(DecisionContext::SelectObjects(ctx)) = &s.pending_decision else {
        panic!("expected the post-entry exile choice");
    };
    assert_eq!(ctx.candidates[0].id, other);
}

#[test]
fn opening_entry_only_triggers_a_leyline_already_on_the_battlefield() {
    use ironsmith_registry_test::compile_to_runtime_definition;

    let _guard = crate::test_id_counter_guard();
    let leyline = compile_to_runtime_definition(
        "Leyline of Vitality",
        "Type: Enchantment\n\
         If this card is in your opening hand, you may begin the game with it on the battlefield.\n\
         Whenever a creature you control enters, you may gain 1 life.",
        false,
    )
    .unwrap();
    let creature = compile_to_runtime_definition(
        "Quicksilver, Brash Blur",
        "Type: Legendary Creature — Mutant Hero\nPower/Toughness: 1/1\n\
         If this card is in your opening hand, you may begin the game with it on the battlefield.",
        false,
    )
    .unwrap();
    for leyline_first in [true, false] {
        let mut s = WasmGame::new();
        s.initialize_empty_match(vec!["Alice".into(), "Bob".into()], 20, 73);
        let order = s.game.turn_store.turn_order.to_vec();
        let player = order[0];
        let enchantment = s
            .game
            .create_object_from_definition(&leyline, player, Zone::Hand);
        let mutant = s
            .game
            .create_object_from_definition(&creature, player, Zone::Hand);
        s.pregame = Some(PregameState::new(&order, 2, MatchFormatInput::Normal));
        for p in order {
            act(&mut s, p, LegalAction::KeepOpeningHand);
        }
        let mut ids = [enchantment, mutant];
        if !leyline_first {
            ids.reverse();
        }
        for id in ids {
            let action = menu(&s, player).into_iter()
                .find(|a| matches!(a, LegalAction::UsePregameAction { card_id, .. } if *card_id == id))
                .unwrap();
            act(&mut s, player, action);
        }
        assert_eq!(s.trigger_queue.entries.len(), usize::from(leyline_first));
    }
}

fn run(s: &mut WasmGame, d: &CardDefinition, witness: &CardDefinition, reverse: bool) {
    s.initialize_empty_match(vec!["Alice".into(), "Bob".into(), "Carol".into()], 20, 73);
    let order = s.game.turn_store.turn_order.to_vec();
    let caverns = d.card.name == "Gemstone Caverns";
    // For Caverns, use a one-card hand so there is no secondary exile choice.
    let mut hands = vec![];
    for (i, &p) in order.iter().enumerate() {
        let first = s.game.create_object_from_definition(d, p, Zone::Hand);
        let mut choices = vec![];
        if !caverns || i > 0 {
            choices.push(first);
        }
        if !caverns || i == 0 {
            choices.push(s.game.create_object_from_definition(witness, p, Zone::Hand));
        }
        if reverse {
            choices.reverse();
        }
        hands.push(choices);
    }
    s.pregame = Some(PregameState::new(&order, 2, MatchFormatInput::Normal));
    for &p in &order {
        assert!(
            available(&menu(s, p)).is_empty(),
            "opening actions offered while decisions to mulligan remain"
        );
        act(s, p, LegalAction::KeepOpeningHand);
    }
    for (i, &p) in order.iter().enumerate() {
        let mut pending = hands[i].clone();
        while !pending.is_empty() {
            let actions = menu(s, p);
            let ids = available(&actions);
            assert_eq!(
                ids.len(),
                pending.len(),
                "wrong number of options for {p:?}"
            );
            assert!(
                pending.iter().all(|id| ids.contains(id)),
                "other players' or already-used cards offered"
            );
            let id = pending.remove(0);
            let action = actions
                .into_iter()
                .find(|a| matches!(a,LegalAction::UsePregameAction{card_id,..} if *card_id==id))
                .unwrap();
            act(s, p, action);
            if matches!(
                s.build_pregame_decision().unwrap(),
                Some(DecisionContext::SelectOptions(_))
            ) {
                s.advance_until_decision().unwrap();
                choose_elf(s);
            }
        }
        assert!(available(&menu(s, p)).is_empty());
        act(
            s,
            p,
            if i + 1 == order.len() {
                LegalAction::BeginGame
            } else {
                LegalAction::ContinuePregame
            },
        );
    }
    assert!(s.pregame.is_none());
    assert!(s.build_pregame_decision().unwrap().is_none());
}

// CR 103.5b. The first multiplayer mulligan is free. Exercise both orders
// without a bottom-card prompt, and avoid making assertions about the shuffle.
fn powder(s: &mut WasmGame, d: &CardDefinition, land: &CardDefinition, mulligan_first: bool) {
    s.initialize_empty_match(vec!["Alice".into(), "Bob".into(), "Carol".into()], 20, 73);
    let order = s.game.turn_store.turn_order.to_vec();
    let p = order[0];
    for &other in &order[1..] {
        for _ in 0..7 {
            s.game
                .create_object_from_definition(land, other, Zone::Hand);
        }
    }
    let original = s.game.create_object_from_definition(d, p, Zone::Hand);
    for _ in 0..6 {
        s.game.create_object_from_definition(land, p, Zone::Hand);
    }
    // In the mulligan-first trial there are only six non-Powder cards in
    // the pool, so every random seven must again contain Serum Powder.
    for _ in 0..7 {
        s.game.create_object_from_definition(
            if mulligan_first { d } else { land },
            p,
            Zone::Library,
        );
    }
    s.pregame = Some(PregameState::new(&order, 7, MatchFormatInput::Normal));
    assert_eq!(available(&menu(s, p)), vec![original]);
    let mulligan = |s: &mut WasmGame| {
        act(s, p, LegalAction::TakeMulligan);
        for &other in &order[1..] {
            act(s, other, LegalAction::KeepOpeningHand);
        }
        assert_eq!(
            s.pregame.as_ref().unwrap().mulligans_taken.get(&p),
            Some(&1)
        );
        assert_eq!(s.player_hand_ids(p).len(), 7);
    };
    if mulligan_first {
        mulligan(s);
    }
    let old = s
        .player_hand_ids(p)
        .iter()
        .map(|&i| s.game.object(i).unwrap().stable_id)
        .collect::<Vec<_>>();
    let options = menu(s, p);
    assert!(options.contains(&LegalAction::TakeMulligan));
    assert!(options.contains(&LegalAction::KeepOpeningHand));
    let use_powder=options.into_iter().find(|a|matches!(a,LegalAction::UsePregameAction{card_id,..} if s.player_hand_ids(p).contains(card_id))).unwrap();
    act(s, p, use_powder);
    let check = |s: &WasmGame| {
        assert_eq!(s.player_hand_ids(p).len(), 7);
        assert_eq!(s.game.exile.len(), 7);
        for &key in &old {
            let id = s.game.find_object_by_stable_id(key).unwrap();
            assert!(s.game.exile.contains(&id) && !s.game.is_face_down(id));
            assert!(!available(&menu(s, p)).contains(&id));
        }
    };
    check(s);
    assert_eq!(
        s.pregame
            .as_ref()
            .unwrap()
            .mulligans_taken
            .get(&p)
            .copied()
            .unwrap_or(0),
        u32::from(mulligan_first)
    );
    assert!(menu(s, p).contains(&LegalAction::TakeMulligan));
    if !mulligan_first {
        assert!(available(&menu(s, p)).is_empty());
        mulligan(s);
        check(s);
    }
}

#[test]
#[ignore = "Generate output/rulings-opening/plan.jsonl with scripts/rulings_opening.py"]
fn opening_ruling_corpus() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let dir = root.join("output/rulings-opening");
    let witness = load(&root, "leyline-of-anticipation");
    let mut out = BufWriter::new(fs::File::create(dir.join("ledger.tmp")).unwrap());
    let mut s = WasmGame::new();
    let mut failures = 0;
    let mut n = 0;
    for line in BufReader::new(fs::File::open(dir.join("plan.jsonl")).unwrap()).lines() {
        let mut row: Value = serde_json::from_str(&line.unwrap()).unwrap();
        let d = load(&root, row["route"].as_str().unwrap());
        assert_eq!(d.card.name.as_str(), row["card"].as_str().unwrap());
        let scenario = row["scenario"].as_str().expect("opening scenario").to_owned();
        let result = catch_unwind(AssertUnwindSafe(|| {
            for rev in [false, true] {
                if scenario == "order" {
                    run(&mut s, &d, &witness, rev);
                } else {
                    assert_eq!(d.card.name, "Serum Powder");
                    powder(&mut s, &d, &load(&root, "plains"), rev);
                }
            }
        }));
        let (status, diagnostic) = match result {
            Ok(()) => ("passed", String::new()),
            Err(e) => {
                failures += 1;
                (
                    "failed",
                    e.downcast_ref::<String>()
                        .cloned()
                        .or_else(|| e.downcast_ref::<&str>().map(|x| x.to_string()))
                        .unwrap_or_else(|| "pregame panic".into()),
                )
            }
        };
        row["checks"] = json!([{"family":"opening","scenario":scenario,"subject_accessed":true,"status":status,"diagnostic":diagnostic}]);
        row["status"] = json!(status);
        writeln!(out, "{row}").unwrap();
        n += 1;
    }
    out.flush().unwrap();
    fs::rename(dir.join("ledger.tmp"), dir.join("ledger.jsonl")).unwrap();
    assert!(n > 0);
    assert_eq!(failures, 0, "see output/rulings-opening/ledger.jsonl");
}
