// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;

#[test]
fn java_mixed_spell_order() {
    let (mut g, p, _, mut agent) = setup();
    let mut actions = vec![];
    let mut cases = 0;
    for (i, cost) in [0, 1, 2, 3, 4, 5, 6, 0, 2, 4, 5, 1].into_iter().enumerate() {
        let name = format!("Choice{i}");
        let card = if let Some(&size) = [1, 4, 2, 5, 1, 2, 6].get(i) {
            let builder =
                creature(&name, (size, size)).mana_cost(ironsmith::ManaCost::from_generic(cost));
            match i {
                2 => builder.flying(),
                5 => builder.haste(),
                _ => builder,
            }
            .build()
        } else {
            let text = if i == 11 {
                "Destroy all creatures."
            } else {
                "Draw two cards."
            };
            compile(
                &name,
                &format!("Mana cost: {{{cost}}}\nType: Sorcery\n{text}"),
            )
        };
        actions.push(cast(g.create_object_from_definition(&card, p, Zone::Hand)));
    }
    for line in include_str!("order.txt").lines() {
        if let Some(fields) = line.strip_prefix("main ") {
            let (id, expected) = fields.split_once(' ').unwrap();
            let a = actions[id.parse::<usize>().unwrap()].clone();
            let c =
                PriorityContext::new(&g, p, vec![a.clone(), LegalAction::PassPriority]).unwrap();
            assert_eq!(
                agent.decide_priority(&g, &c) == a,
                expected == "true",
                "{line}"
            );
        } else {
            let (input, expected) = line
                .strip_prefix("sort ")
                .unwrap()
                .split_once(" = ")
                .unwrap();
            let parse = |s: &str| {
                s.split_whitespace()
                    .map(|i| &actions[i.parse::<usize>().unwrap()])
                    .collect::<Vec<_>>()
            };
            let mut offered = parse(input);
            ordering::sort(&g, p, &mut offered, Profile::Default);
            assert_eq!(offered, parse(expected), "{line}");
        }
        cases += 1;
    }
    assert_eq!(cases, 199);
}
