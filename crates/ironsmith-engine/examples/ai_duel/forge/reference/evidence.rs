// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;
use ironsmith::effect::ChoiceAggregateConstraint;

#[test]
fn java_collect_evidence() {
    let cards: Vec<_> = (0..8)
        .map(|n| {
            creature("Unit", (2, 2))
                .mana_cost(ironsmith::ManaCost::from_generic(n))
                .build()
        })
        .collect();
    for row in include_str!("evidence.txt").lines() {
        let f: Vec<_> = row.split_whitespace().collect();
        let (mut g, p, _, mut ai) = setup();
        let ids: Vec<_> = f[1]
            .bytes()
            .map(|v| {
                g.create_object_from_definition(&cards[(v - b'0') as usize], p, Zone::Graveyard)
            })
            .collect();
        let required = f[0].parse::<i32>().unwrap();
        for reverse in [false, true] {
            let mut menu: Vec<_> = ids
                .iter()
                .map(|&id| SelectableObject::new(id, "Unit"))
                .collect();
            if reverse {
                menu.reverse();
            }
            let c = SelectObjectsContext::new(p, None, "", menu, 0, Some(ids.len()))
                .with_aggregate_constraint(ChoiceAggregateConstraint::total_mana_value_at_least(
                    required,
                ));
            if f[2] == "-" {
                assert!(payment::evidence(&g, &c).is_none(), "{row}");
            } else {
                let expected: Vec<_> = f[2].bytes().map(|v| ids[(v - b'0') as usize]).collect();
                assert_eq!(ai.decide_objects(&g, &c), expected, "{row}");
            }
        }
    }
}
