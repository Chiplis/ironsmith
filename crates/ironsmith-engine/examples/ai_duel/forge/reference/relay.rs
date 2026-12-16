// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;
use crate::finishers::tests::land;

#[test]
fn java_trigger_search() {
    let forest = land("Forest", ironsmith::Subtype::Forest);
    let relay = compile(
        "Relay",
        "Mana cost: {1}\nType: Enchantment\nWhenever a creature you control enters, each opponent loses 1 life.",
    );
    let artifact = compile("Relic", "Mana cost: {1}\nType: Artifact");
    let a = creature("Alpha", (1, 1)).mana_cost(mana(1)).build();
    let b = creature("Beta", (2, 2)).mana_cost(mana(1)).build();
    let mut errors = 0;
    let mut count = 0;
    for line in include_str!("relay.txt").lines() {
        let f: Vec<_> = line.split_whitespace().collect();
        let n = |i: usize| f[i].parse::<usize>().unwrap();
        let (mut g, p, q, _) = setup();
        g.turn.turn_number = 5;
        g.turn.phase = Phase::NextMain;
        g.players[q.index()].life = n(1) as i32;
        for _ in 0..n(2) {
            g.create_object_from_definition(&forest, p, Zone::Battlefield);
        }
        for _ in 0..n(0) {
            g.create_object_from_definition(&relay, p, Zone::Battlefield);
        }
        let mut hand = vec![&a, &artifact];
        hand.insert(n(3), &b);
        let mut actions = hand
            .into_iter()
            .map(|d| cast(g.create_object_from_definition(d, p, Zone::Hand)))
            .collect::<Vec<_>>();
        actions.push(LegalAction::PassPriority);
        let c = PriorityContext::new(&g, p, actions).unwrap();
        let mut m = Memory::new(7);
        let mut counts = [0; 3];
        let play = pick(
            &g,
            &crate::TriggerQueue::new(),
            &ironsmith::PriorityLoopState::new(2),
            &c,
            &mut m,
            DeckStats::default(),
            &mut counts,
        )
        .unwrap();
        let name = match play.action {
            LegalAction::CastSpell { spell_id, .. } => g.object(spell_id).unwrap().name.as_str(),
            LegalAction::PassPriority => "pass",
            other => panic!("{other:?}"),
        };
        let length = m.planned.len() + usize::from(name != "pass");
        if name != f[4] || length != n(5) {
            if errors < 6 {
                eprintln!("{line} {name} {length} {counts:?}");
            }
            errors += 1;
        }
        assert_eq!(g.players[q.index()].life, n(1) as i32);
        assert!(g.stack.is_empty());
        count += 1;
    }
    assert_eq!(count, 128);
    assert_eq!(errors, 0);
}
