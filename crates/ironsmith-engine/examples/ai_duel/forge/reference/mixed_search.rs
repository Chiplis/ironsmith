// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;
use crate::finishers::tests::land;

#[test]
fn java_creature_and_burn_plans() {
    let forest = land("Forest", ironsmith::Subtype::Forest);
    let burn = compile(
        "Flame",
        "Mana cost: {1}\nType: Sorcery\nFlame deals 3 damage to any target.",
    );
    let mut misses = vec![];
    for row in include_str!("mixed_search.txt").lines() {
        let fields: Vec<_> = row.split_whitespace().collect();
        let (mut g, p, q, _) = setup();
        g.turn.turn_number = 5;
        if fields[0] == "2" {
            g.turn.phase = Phase::NextMain;
        }
        g.players[q.index()].life = fields[1].parse().unwrap();
        let n = fields[2].parse().unwrap();
        if n > 0 {
            let id = g.create_object_from_definition(
                &creature("Enemy", (n, n)).mana_cost(mana(1)).build(),
                q,
                Zone::Battlefield,
            );
            g.remove_summoning_sickness(id);
        }
        for _ in 0..fields[4].parse::<usize>().unwrap() {
            g.create_object_from_definition(&forest, p, Zone::Battlefield);
        }
        let a = creature("Alpha", (2, 2)).mana_cost(mana(1));
        let a = if fields[3] == "true" { a.haste() } else { a }.build();
        let b = creature("Beta", (4, 4)).mana_cost(mana(1)).build();
        let mut hand = vec![&a, &b];
        hand.insert(fields[5].parse().unwrap(), &burn);
        let mut actions: Vec<_> = hand
            .into_iter()
            .map(|def| cast(g.create_object_from_definition(def, p, Zone::Hand)))
            .collect();
        actions.push(LegalAction::PassPriority);
        let c = PriorityContext::new(&g, p, actions).unwrap();
        let mut memory = Memory::new(7);
        let play = pick(
            &g,
            &crate::TriggerQueue::new(),
            &ironsmith::PriorityLoopState::new(2),
            &c,
            &mut memory,
            DeckStats::default(),
            &mut [0; 3],
        )
        .unwrap();
        let name = match play.action {
            LegalAction::CastSpell { spell_id, .. } => g.object(spell_id).unwrap().name.as_str(),
            LegalAction::PassPriority => "pass",
            other => panic!("{other:?}"),
        };
        let target = match play
            .choices
            .targets
            .as_deref()
            .and_then(|targets| targets.first())
        {
            Some(Target::Player(player)) if *player == q => "opponent",
            Some(Target::Player(_)) => "self",
            Some(Target::Object(id)) => g.object(*id).unwrap().name.as_str(),
            None => "-",
        };
        let length = memory.planned.len() + usize::from(name != "pass");
        if fields[6] != name || fields[7] != target || fields[8] != length.to_string() {
            misses.push(format!("{row} got {name} {target} {length}"));
        }
    }
    assert!(misses.is_empty(), "{}", misses.join("\n"));
}
