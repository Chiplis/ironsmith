use ironsmith::{
    CardId, CardType, GameProgress, GameState, PlayerId, PowerToughness, PriorityLoopState,
    Subtype, TriggerQueue, TurnAction, TurnRunner, Zone,
    cards::{CardDefinition, builders::CardDefinitionBuilder},
    decision::{DecisionMaker, LegalAction},
    decisions::context::DecisionContext,
    mana::{ManaCost, ManaSymbol},
};
use ironsmith_duel_ai::Opponent;

// Vanilla fixture from deal 24. F and P are basics. a through f index
// the six creatures in the seat's curve. The top of each library is last.
const OURS: &str = "abPFcPPdbFdPPedFfeFcbaePdFePbfFcFaaPfPFc";
const THEIRS: [&str; 2] = [
    "FafFebFFdebFbfcFFFeFaFFdFaFFdeccFadcFfbF",
    "FcFFFdaFfFdadFeFbFFFcFbFFcFafFeebcfeaFdb",
];

fn deck(order: &str, fast: bool) -> Vec<CardDefinition> {
    let curve = if fast {
        [
            (1, 2, 1),
            (2, 2, 2),
            (2, 3, 1),
            (3, 3, 3),
            (3, 4, 2),
            (4, 4, 4),
        ]
    } else {
        [
            (1, 1, 2),
            (2, 2, 2),
            (3, 2, 4),
            (3, 3, 3),
            (4, 4, 4),
            (5, 6, 5),
        ]
    };
    order
        .bytes()
        .map(|code| {
            if matches!(code, b'F' | b'P') {
                let (name, subtype) = if code == b'F' {
                    ("Forest", Subtype::Forest)
                } else {
                    ("Plains", Subtype::Plains)
                };
                CardDefinitionBuilder::new(CardId::new(), name)
                    .card_types(vec![CardType::Land])
                    .subtypes(vec![subtype])
                    .build()
            } else {
                let (cost, p, t) = curve[(code - b'a') as usize];
                CardDefinitionBuilder::new(CardId::new(), &format!("Duel {cost} {p}/{t}"))
                    .card_types(vec![CardType::Creature])
                    .power_toughness(PowerToughness::fixed(p, t))
                    .mana_cost(
                        ManaCost::from_symbols(vec![ManaSymbol::Green]).add_generic(cost - 1),
                    )
                    .build()
            }
        })
        .collect()
}

fn choice(hidden: &str, deferred: bool) -> (String, [u32; 3]) {
    let mut game = GameState::new(vec!["A".into(), "B".into()], 20);
    let mut decks = [deck(OURS, true), deck(hidden, false)];
    for (i, cards) in decks.iter().enumerate() {
        let seat = PlayerId::from_index(i as u8);
        for card in cards {
            game.create_object_from_definition(card, seat, Zone::Library);
        }
        game.draw_cards(seat, 7);
    }
    let lands = deck("FFFF", true);
    for land in &lands {
        game.create_object_from_definition(land, PlayerId::from_index(0), Zone::Battlefield);
    }
    decks[0].extend(lands);
    let lists = [&decks[0][..], &decks[1][..]];
    let mut ai = Opponent::new(lists).unwrap();
    let mut runner = TurnRunner::new();
    let mut queue = TriggerQueue::new();
    loop {
        match runner.advance(&mut game, &mut queue).unwrap() {
            TurnAction::Continue => {}
            TurnAction::RunPriority if game.turn.step.is_none() => break,
            TurnAction::RunPriority => runner.priority_done(),
            x => panic!("unexpected opening step {x:?}"),
        }
    }
    game.players[0].lands_played_this_turn = 1;
    let GameProgress::NeedsDecisionCtx(ctx) =
        ironsmith::game_loop::advance_priority(&mut game, &mut queue).unwrap()
    else {
        panic!("missing main phase decision")
    };
    ai.prepare_search(
        &game,
        Some(&runner),
        &queue,
        &PriorityLoopState::new(2),
        &ctx,
    )
    .unwrap();
    let DecisionContext::Priority(menu) = &ctx else {
        panic!("expected priority")
    };
    // The browser passes a proven menu, but still has deferred presentation
    // enabled on this thread. A simulation must restore that setting.
    ironsmith::game_loop::set_priority_analysis_deferred(deferred);
    let action = ai.begin(&game).unwrap().decide_priority(&game, menu);
    assert_eq!(ironsmith::game_loop::priority_analysis_deferred(), deferred);
    ironsmith::game_loop::set_priority_analysis_deferred(false);
    ai.ready().unwrap();
    assert!(menu.actions.contains(&action));
    let LegalAction::CastSpell { spell_id, .. } = action else {
        panic!("expected a spell")
    };
    (
        game.object(spell_id).unwrap().name.to_string(),
        ai.search_counts(),
    )
}

#[test]
fn ironsmith_searches_out_of_catalog_spells_without_peeking() {
    let baseline = choice(THEIRS[0], true);
    // The six-format evaluator keeps the pilot’s four-mana creature.
    assert_eq!(baseline.0, "Duel 4 4/4");
    assert!(baseline.1[0] > 0 && baseline.1[1] >= 2);
    assert_eq!(baseline.1[2], 0);
    assert_eq!(baseline, choice(THEIRS[1], false));
    assert_eq!(baseline, choice(THEIRS[0], true));
}

#[test]
fn ironsmith_finds_lethal_against_three_blockers() {
    // Each ordinary blocker stops one of the three largest attackers.
    // Sending every creature still deals exactly the opponent's life.
    for (ours, theirs, life) in [
        ("aaccda", "ddd", 6),
        ("aabcff", "ddd", 6),
        ("dcfbbaaa", "bbb", 10),
        ("aaacccccc", "ddd", 15),
    ] {
        assert_eq!(attackers(ours, theirs, life), ours.len(), "{ours}");
    }
}

fn attackers(ours: &str, theirs: &str, life: i32) -> usize {
    let mut game = GameState::new(vec!["A".into(), "B".into()], 20);
    let mut decks = [deck(OURS, true), deck(THEIRS[0], false)];
    for (i, cards) in decks.iter_mut().enumerate() {
        let seat = PlayerId::from_index(i as u8);
        for card in &*cards {
            game.create_object_from_definition(card, seat, Zone::Library);
        }
        game.draw_cards(seat, 7);
        let field = if i == 0 {
            deck(ours, true)
        } else {
            deck(theirs, false)
        };
        for card in &field {
            game.create_object_from_definition(card, seat, Zone::Battlefield);
        }
        cards.extend(field);
    }
    game.players[1].life = life;
    let mut runner = TurnRunner::new();
    let mut queue = TriggerQueue::new();
    let ctx = loop {
        match runner.advance(&mut game, &mut queue).unwrap() {
            TurnAction::Continue => {}
            TurnAction::RunPriority => runner.priority_done(),
            TurnAction::Decision(c @ DecisionContext::Attackers(_)) => break c,
            x => panic!("expected combat, got {x:?}"),
        }
    };
    let mut ai = Opponent::new([&decks[0], &decks[1]]).unwrap();
    ai.begin(&game).unwrap();
    ai.prepare_search(
        &game,
        Some(&runner),
        &queue,
        &PriorityLoopState::new(2),
        &ctx,
    )
    .unwrap();
    let DecisionContext::Attackers(menu) = &ctx else {
        unreachable!()
    };
    let plan = ai.attackers(&game, &runner, menu).unwrap();
    ai.ready().unwrap();
    plan.len()
}

// Fixed hands and six vanilla creatures per side, including the original
// benchmark positions and the independent second seed.
#[test]
#[ignore = "192 combat decisions, run in an optimized build"]
fn paired_combat_sweep() {
    for seed in [0xf658_4a97_30c1_ef12, 0x3642_a6c4_184d_4b84] {
        combat_sweep(seed);
    }
}

fn combat_sweep(mut seed: u64) {
    println!("Combat sweep {seed:#x}");
    let mut generate = |n: usize| -> String {
        (0..n)
            .map(|_| {
                seed ^= seed << 13;
                seed ^= seed >> 7;
                seed ^= seed << 17;
                char::from(b'a' + (seed % 6) as u8)
            })
            .collect()
    };
    for blockers in 1..=4 {
        for extra in 2..=5 {
            for _ in 0..6 {
                let ours = generate(blockers + extra);
                let theirs = generate(blockers);
                let mut power: Vec<i32> = ours
                    .bytes()
                    .map(|c| [2, 2, 3, 3, 4, 4][(c - b'a') as usize])
                    .collect();
                power.sort_unstable();
                let life = power[..extra].iter().sum();
                assert_eq!(
                    attackers(&ours, &theirs, life),
                    ours.len(),
                    "{ours} vs {theirs} at {life}"
                );
            }
        }
    }
}

#[test]
fn ironsmith_searches_an_opening_menu_without_reading_the_other_hand() {
    let opening = |hidden: &str| {
        let mut game = GameState::new(vec!["A".into(), "B".into()], 20);
        let decks = [deck(&"F".repeat(40), true), deck(hidden, false)];
        for (i, cards) in decks.iter().enumerate() {
            let p = PlayerId::from_index(i as u8);
            for card in cards {
                game.create_object_from_definition(card, p, Zone::Library);
            }
            game.draw_cards(p, 7);
        }
        let mut ai = Opponent::new([&decks[0], &decks[1]]).unwrap();
        let mut runner = TurnRunner::new();
        let mut queue = TriggerQueue::new();
        loop {
            match runner.advance(&mut game, &mut queue).unwrap() {
                TurnAction::Continue => {}
                TurnAction::RunPriority if game.turn.step.is_none() => break,
                TurnAction::RunPriority => runner.priority_done(),
                x => panic!("unexpected opening {x:?}"),
            }
        }
        let GameProgress::NeedsDecisionCtx(ctx) =
            ironsmith::game_loop::advance_priority(&mut game, &mut queue).unwrap()
        else {
            panic!("missing priority")
        };
        ai.prepare_search(
            &game,
            Some(&runner),
            &queue,
            &PriorityLoopState::new(2),
            &ctx,
        )
        .unwrap();
        let DecisionContext::Priority(menu) = &ctx else {
            panic!("not priority")
        };
        let action = ai.begin(&game).unwrap().decide_priority(&game, menu);
        assert!(menu.actions.contains(&action));
        let LegalAction::PlayLand { land_id } = action else {
            panic!("missed first land")
        };
        let index = game.players[0]
            .hand
            .iter()
            .position(|&id| id == land_id)
            .unwrap();
        let counters = ai.search_counts();
        assert_eq!(counters[0], 1);
        assert!(counters[1] >= 2);
        (index, counters)
    };
    assert_eq!(opening(THEIRS[0]), opening(THEIRS[1]));
}
