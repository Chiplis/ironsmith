//! Rebuild real kernel decisions from engine objects, including their
//! observation digest. See spellbench/ENSEMBLE.md for the fixture source.
#![allow(dead_code)]
#[path = "../../ironsmith-engine/examples/ai_duel/cantrip/basilisk/encode.rs"]
mod encode;
#[path = "../../ironsmith-engine/examples/ai_duel/cantrip/menu.rs"]
mod menu;
#[path = "../../ironsmith-engine/examples/ai_duel/cantrip/basilisk/net.rs"]
mod net;

use ironsmith::{
    CardId, CardType, GameState, ObjectId, PlayerId, Subtype, Zone,
    cards::builders::CardDefinitionBuilder,
    game_state::{Phase, Step},
};
use menu::{Item, Observation, Sequence};
use net::{Input, Net};
use sha2::{Digest, Sha256};

fn opening(hidden: &str) -> (GameState, PlayerId, Vec<ObjectId>) {
    let p = PlayerId::from_index(0);
    let mut g = GameState::new(vec!["A".into(), "B".into()], 20);
    g.turn.turn_number = 1;
    g.turn.phase = Phase::FirstMain;
    g.turn.step = None;
    let names = [
        "Grab the Prize",
        "Mountain",
        "Faithless Looting",
        "Voldaren Epicure",
        "Highway Robbery",
        "Fiery Temper",
        "Mountain",
    ];
    let mut hand = vec![];
    for seat in [p, PlayerId::from_index(1)] {
        for i in (0..60).rev() {
            let name = if seat == p && i < 7 { names[i] } else { hidden };
            let mut builder = CardDefinitionBuilder::new(CardId::new(), name);
            if name == "Mountain" {
                builder = builder
                    .card_types(vec![CardType::Land])
                    .subtypes(vec![Subtype::Mountain]);
            }
            g.create_object_from_definition(&builder.build(), seat, Zone::Library);
        }
        let drawn = g.draw_cards(seat, 7);
        if seat == p {
            hand = drawn;
        }
    }
    g.record_turn_start_hand_sizes();
    (g, p, hand)
}

// Flatten in the kernel's scorer order. Each feature is a little-endian
// f32, each index a little-endian u32. No rounding of the digest columns.
fn fingerprint(x: &Input) -> String {
    let mut hash = Sha256::new();
    for &v in &x.state {
        hash.update(v.to_le_bytes());
    }
    for (n, _, _) in &x.nodes {
        for &v in n {
            hash.update(v.to_le_bytes());
        }
    }
    for group in [false, true] {
        for &(_, a, b) in &x.nodes {
            hash.update(((if group { b } else { a }) as u32).to_le_bytes());
        }
    }
    for (e, _, _) in &x.edges {
        for &v in e {
            hash.update(v.to_le_bytes());
        }
    }
    for target in [false, true] {
        for &(_, a, b) in &x.edges {
            hash.update(((if target { b } else { a }) as u32).to_le_bytes());
        }
    }
    for a in &x.actions {
        for &v in a {
            hash.update(v.to_le_bytes());
        }
    }
    for (r, _, _) in &x.refs {
        for &v in r {
            hash.update(v.to_le_bytes());
        }
    }
    for node in [false, true] {
        for &(_, a, b) in &x.refs {
            hash.update(((if node { b } else { a }) as u32).to_le_bytes());
        }
    }
    hash.finalize()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect::<String>()
}

#[test]
fn burn_opening_matches_the_kernel_before_and_after_land() {
    for hidden in ["Forest", "Island"] {
        let (mut g, p, hand) = opening(hidden);
        let menu = [Item::Land(hand[1]), Item::Land(hand[6]), Item::Pass];
        let input =
            encode::project(&g, p, None, &menu, Observation::default(), None, true).unwrap();
        assert_eq!(
            fingerprint(&input),
            "1bea953169aca150c47483c49c1daf815ea462b510c674a31f83df54d59e015d"
        );
        assert!((Net::three().score(&input).value - 0.5061651).abs() < 0.0001);
        assert!((Net::four().score(&input).value - 0.2738496).abs() < 0.0001);
        g.move_object_by_game_rule(hand[1], Zone::Battlefield)
            .unwrap();
        g.players[0].lands_played_this_turn = 1;
        let input = encode::project(&g, p, None, &[], Observation::default(), None, false).unwrap();
        assert_eq!(
            fingerprint(&input),
            "426d38f2536d97b8db547c5fa963a55a006f41b152427b6a90f4d309d8fb202e"
        );
    }
}

fn action_fingerprint(input: &Input) -> String {
    let mut hash = Sha256::new();
    for x in &input.actions {
        for &v in x {
            hash.update(v.to_le_bytes());
        }
    }
    for (r, _, _) in &input.refs {
        for &v in r {
            hash.update(v.to_le_bytes());
        }
    }
    hash.finalize()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect::<String>()
}

#[test]
fn combat_exposes_prior_current_and_remaining_choices_to_search() {
    use ironsmith::combat_state::{AttackTarget, AttackerInfo, new_combat};
    let (mut g, p, _) = opening("Forest");
    let other = PlayerId::from_index(1);
    let creature = |name: &str| {
        CardDefinitionBuilder::new(CardId::new(), name)
            .card_types(vec![CardType::Creature])
            .build()
    };
    let ids = ["Elvish Mystic", "Voldaren Epicure", "Elvish Mystic"]
        .map(|name| g.create_object_from_definition(&creature(name), p, Zone::Battlefield));
    let blocker =
        g.create_object_from_definition(&creature("Faerie Miscreant"), other, Zone::Battlefield);
    g.turn.step = Some(Step::DeclareAttackers);
    let offered = ids.map(|id| Item::Attack(id, true));
    let seq = Some(Sequence {
        offered: &offered,
        prior: &offered[..1],
        min: 0,
        max: 3,
    });
    let items = [Item::Attack(ids[1], false), offered[1]];
    let attack = encode::project(&g, p, None, &items, Observation::default(), seq, true).unwrap();
    let leaf = encode::project(&g, p, None, &items, Observation::default(), seq, false).unwrap();
    assert_eq!(leaf.state, attack.state);
    assert_eq!(leaf.edges, attack.edges);
    assert_eq!(
        &attack.state[118..123],
        &[1., 1. / 32., 3. / 32., 1. / 32., 1. / 32.]
    );
    let roles = |x: &Input| {
        x.edges
            .iter()
            .filter(|(e, _, _)| e[8] != 0.)
            .map(|(e, a, b)| {
                assert_eq!(a, b);
                ((e[15] * 64.) as u32, x.nodes[*a].1)
            })
            .collect::<Vec<_>>()
    };
    assert_eq!(roles(&attack), [(29, 27), (30, 128), (31, 27)]);
    assert_eq!(
        action_fingerprint(&attack),
        "a507c6d949e39f1c82c6df15dde3c6b800c9409f9cde45dd9cc30f6201472f29"
    );
    g.turn.step = Some(Step::DeclareBlockers);
    let mut combat = new_combat();
    combat.attackers.push(AttackerInfo {
        creature: ids[1],
        target: AttackTarget::Player(other),
    });
    g.combat = Some(combat);
    let items = [
        Item::Block(blocker, None),
        Item::Block(blocker, Some(ids[1])),
    ];
    let seq = Some(Sequence {
        offered: &items[1..],
        prior: &[],
        min: 0,
        max: 1,
    });
    let block =
        encode::project(&g, other, None, &items, Observation::default(), seq, true).unwrap();
    assert_eq!(roles(&block), [(21, 128), (28, 128), (30, 33)]);
    assert_eq!(block.state[16], 1.);
    assert_eq!(
        action_fingerprint(&block),
        "edcd54384f2a37d893f79ee350e812fbee81f10a3ca3edb5b99a36805e305cf3"
    );
}

#[test]
fn known_cards_are_actor_relative_and_never_order_an_unordered_group() {
    let (mut g, p, _) = opening("Island");
    let opp = PlayerId::from_index(1);
    let view = |g: &GameState| {
        encode::project(g, p, None, &[], Observation::default(), None, false).unwrap()
    };
    let top: Vec<_> = g.players[1].library.iter().rev().take(2).copied().collect();
    let before = view(&g);
    g.remember_library_group(p, opp, &top, true);
    assert_eq!(fingerprint(&view(&g)), fingerprint(&before));
    g.remember_library_group(p, opp, &top, false);
    let hand = g.players[1].hand[0];
    assert!(g.reveal_hand_card_until_owners_next_turn(hand, opp, false));
    let input = view(&g);
    assert_eq!(&input.state[68..72], &[0., 2. / 16., 0., 1. / 16.]);
    assert_eq!(input.edges.len(), 3);
    for (i, (e, a, b)) in input.edges.iter().enumerate() {
        assert_eq!(a, b);
        assert_eq!(input.nodes[*a].2, if i < 2 { 16 } else { 18 });
        assert_eq!(e[if i < 2 { 9 } else { 10 }], 1.);
        assert_eq!(e[18], 1.);
        assert_eq!(e[15], if i == 1 { 1. / 64. } else { 0. });
    }
    assert_ne!(input.state[123..], before.state[123..]);
}
#[test]
fn cast_and_activation_are_distinct_and_share_the_pending_source_edge() {
    use ironsmith::game_state::Target;
    let (mut g, p, hand) = opening("Forest");
    let caster = g.move_object_by_game_rule(hand[5], Zone::Stack).unwrap();
    let elf = CardDefinitionBuilder::new(CardId::new(), "Timberwatch Elf")
        .card_types(vec![CardType::Creature])
        .subtypes(vec![Subtype::Elf])
        .build();
    let ability = g.create_object_from_definition(&elf, p, Zone::Battlefield);
    let items = [
        Item::Target(Target::Player(p)),
        Item::Target(Target::Player(PlayerId::from_index(1))),
    ];
    for (obs, source, index, role) in [
        (
            Observation {
                cast: Some(caster),
                origin: Some(Zone::Hand),
                ..Default::default()
            },
            caster,
            81,
            0,
        ),
        (
            Observation {
                activation: Some(ability),
                ..Default::default()
            },
            ability,
            82,
            4,
        ),
    ] {
        let input = encode::project(&g, p, Some(source), &items, obs, None, true).unwrap();
        assert_eq!(input.state[index], 1.);
        assert_eq!(input.state[index + 9], 1.);
        let (e, a, b) = input.edges.iter().find(|(e, _, _)| e[7] != 0.).unwrap();
        assert_eq!(a, b);
        assert_eq!(e[15] * 64., role as f32);
        assert_eq!(input.refs[0].2, *a);
        assert_eq!(input.actions[0][6], 1.);
        assert!(input.state[123..].iter().any(|&v| v != 0.));
    }
}
