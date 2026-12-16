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

fn choice(hidden: &str, version: Option<&str>) -> (String, [u32; 3]) {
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
    let mut ai = match version {
        Some(level) => Opponent::with_difficulty(lists, level),
        None => Opponent::new(lists),
    }
    .unwrap();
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
    let deferred = version.is_none();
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
fn guide_changes_a_cast_and_ignores_the_actual_hidden_hand() {
    let direct = choice(THEIRS[0], Some("v115"));
    assert_eq!(direct, ("Duel 4 4/4".to_string(), [0, 0, 0]));
    let guided = choice(THEIRS[0], None);
    assert_eq!(guided.0, "Duel 2 3/1");
    assert!(guided.1[1] >= 4);
    assert_eq!(guided.1[2], 1);
    assert_eq!(choice(THEIRS[1], Some("guide-long")), guided);
    assert_eq!(choice(THEIRS[1], Some("v115")), direct);
}
