// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;
use crate::finishers::tests::land;
use ironsmith::events::EventCause;

#[test]
fn java_search_sequences() {
    check(include_str!("plan.txt"), 3, 32);
}

pub(super) fn check(rows: &str, card_count: usize, total: usize) {
    let forest = land("Forest", ironsmith::Subtype::Forest);
    let mut cases = 0;
    let mut errors = vec![];
    for line in rows.lines() {
        let f: Vec<_> = line.split_whitespace().collect();
        let (mut g, p, _, _) = setup();
        let mut memory = Memory::new(7);
        let queue = crate::TriggerQueue::new();
        g.turn.turn_number = 5;
        g.turn.phase = if f[0] == "1" {
            Phase::FirstMain
        } else {
            Phase::NextMain
        };
        let sources: Vec<_> = (0..f[1].parse().unwrap())
            .map(|_| g.create_object_from_definition(&forest, p, Zone::Battlefield))
            .collect();
        let mut pattern = vec![("Alpha", f[2]), ("Beta", f[3]), ("Gamma", "3")];
        let duplicate = card_count == 5 && f.len() == 7;
        if card_count == 4 {
            pattern.push(("Delta", "8"));
        } else if card_count == 5 && !duplicate {
            pattern.push(("Delta", "8"));
            pattern.push(("Epsilon", "7"));
        } else if card_count == 5 {
            pattern.insert(1, ("Alpha", f[2]));
            pattern.push(("Beta", f[3]));
        }
        for (name, n) in pattern {
            let n = n.parse().unwrap();
            let builder = creature(name, (n, n)).mana_cost(mana(1));
            let card = if name == "Alpha" && f[4] == "true" {
                builder.haste()
            } else {
                builder
            }
            .build();
            g.create_object_from_definition(&card, p, Zone::Hand);
        }
        let mut result = String::new();
        let mut sizes = String::new();
        let mut counts = [0; 3];
        for source in sources {
            let mut actions = g.players[p.index()]
                .hand
                .iter()
                .copied()
                .map(cast)
                .collect::<Vec<_>>();
            actions.push(LegalAction::PassPriority);
            let ctx = PriorityContext::new(&g, p, actions).unwrap();
            if duplicate {
                sizes.push_str(&simulation::candidates(&g, &ctx).len().to_string());
            }
            let action = pick(
                &g,
                &queue,
                &ironsmith::PriorityLoopState::new(2),
                &ctx,
                &mut memory,
                DeckStats::default(),
                &mut counts,
            )
            .unwrap();
            let LegalAction::CastSpell { spell_id, .. } = action.action else {
                break;
            };
            result.push(g.object(spell_id).unwrap().name.chars().next().unwrap());
            if !memory.planned.is_empty() {
                result.push('+');
            }
            g.tap(source);
            let id = g
                .move_object(spell_id, Zone::Battlefield, EventCause::effect())
                .unwrap();
            g.set_summoning_sick(id);
        }
        if result.is_empty() {
            result.push('-');
        }
        if result != f[5] || (duplicate && sizes != f[6]) {
            errors.push((line, format!("{result} {sizes}")));
        }
        cases += 1;
    }
    assert_eq!(cases, total);
    assert!(
        errors.is_empty(),
        "{} differences: {:?}",
        errors.len(),
        errors
    );
}
