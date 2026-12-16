// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;
use ironsmith::{game_state::StackEntry, snapshot::ObjectSnapshot, tag::GRANTING_SOURCE_TAG};

#[test]
fn java_granted_fights_after_priority() {
    let grant = compile(
        "Wurm",
        "Mana cost: {3}\nType: Creature — Wurm\nPower/Toughness: 10/8\nOther creatures have \"Whenever this creature attacks, you may have it fight Wurm.\"",
    );
    let units = [
        (1, 1),
        (3, 3),
        (5, 5),
        (4, 2),
        (1, 7),
        (5, 3),
        (6, 6),
        (10, 8),
    ]
    .into_iter()
    .enumerate()
    .map(|(i, size)| {
        let b = creature("Unit", size).mana_cost(mana(3));
        match i {
            5 => b.indestructible(),
            6 => b.flying(),
            _ => b,
        }
        .build()
    })
    .collect::<Vec<_>>();
    let mut cases = 0;
    let mut errors = vec![];
    for line in include_str!("granted.txt").lines() {
        cases += 1;
        let f: Vec<_> = line
            .split_whitespace()
            .map(|n| n.parse::<usize>().unwrap())
            .collect();
        let mut g = GameState::new(["A", "B", "C", "D"].map(String::from).to_vec(), 20);
        let seats = [0, 1, 2, 3].map(PlayerId::from_index);
        if f[0] == 1 {
            g.enable_team_vs_team(vec![seats[..2].to_vec(), seats[2..].to_vec()])
                .unwrap();
        }
        let (p, q) = (seats[f[1]], seats[f[2]]);
        g.turn.turn_number = 7;
        g.turn.active_player = p;
        g.turn.phase = Phase::Combat;
        g.turn.step = Some(Step::DeclareAttackers);
        let id = g.create_object_from_definition(&units[f[3]], p, Zone::Battlefield);
        let mut host = units[f[4]].clone();
        host.abilities.extend(grant.abilities.clone());
        let grantor = g.create_object_from_definition(&host, q, Zone::Battlefield);
        let mut entry = StackEntry::new(id, p);
        entry.is_ability = true;
        entry.ability_effects = Some(
            g.current_abilities(id)
                .unwrap()
                .into_iter()
                .find_map(|a| match a.kind {
                    AbilityKind::Triggered(t) => Some(t.effects),
                    _ => None,
                })
                .expect("compiled granted attack trigger"),
        );
        entry.tagged_objects.insert(
            GRANTING_SOURCE_TAG.into(),
            vec![ObjectSnapshot::from_object_id(&g, grantor).unwrap()],
        );
        g.stack.push(entry);
        if cases == 1 {
            let mut seen = Memory::new(7);
            seen.observe_stack(&g, p);
            assert!(
                seen.pending.is_some(),
                "grant not recognized {:?}",
                g.stack.last().unwrap().ability_effects
            );
        }
        let mut ai = ForgeController::new(7);
        if f[3] % 2 == 0 {
            ai.on_auto_pass(&g, p);
        } else {
            let c = PriorityContext::new(&g, p, vec![LegalAction::PassPriority]).unwrap();
            assert_eq!(ai.decide_priority(&g, &c), LegalAction::PassPriority);
        }
        g.pop_from_stack();
        let got = ai.decide_boolean(&g, &BooleanContext::new(p, Some(id), ""));
        if usize::from(got) != f[5] {
            errors.push(format!("{line} got {got}"));
        }
    }
    assert_eq!(cases, 2048);
    assert!(
        errors.is_empty(),
        "{} differences {:?}",
        errors.len(),
        &errors[..errors.len().min(12)]
    );
}
