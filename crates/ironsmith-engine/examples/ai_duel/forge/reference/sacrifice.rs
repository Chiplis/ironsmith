// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;
use ironsmith::{
    Value,
    effect::{ChoiceAggregateConstraint, ChoiceAggregateMetric},
};

#[test]
fn java_total_power_sacrifices() {
    let beast = compile(
        "Beast",
        "Mana cost: {1}\nType: Artifact Creature — Construct\nPower/Toughness: 12/12\nTrample\nWhen Beast enters, sacrifice it unless you sacrifice any number of creatures with total power 12 or greater.",
    );
    let mut count = 0;
    for line in include_str!("sacrifice.txt").lines() {
        let (sizes, expected) = line.split_once('=').unwrap();
        let (mut g, p, _, mut ai) = setup();
        let mut ids: Vec<_> = (0..2)
            .map(|_| g.create_object_from_definition(&beast, p, Zone::Battlefield))
            .collect();
        assert_eq!(
            special::sacrifice_threshold(g.object(ids[0]).unwrap()),
            Some(12)
        );
        let sizes: Vec<i32> = sizes
            .split_whitespace()
            .map(|s| s.parse().unwrap())
            .collect();
        for pt in sizes.chunks_exact(2) {
            let unit = creature("Unit", (pt[0], pt[1])).mana_cost(mana(3)).build();
            ids.push(g.create_object_from_definition(&unit, p, Zone::Battlefield));
        }
        let candidates = ids
            .iter()
            .map(|&id| SelectableObject::new(id, g.object(id).unwrap().name.as_str()))
            .collect();
        let mut ctx =
            SelectObjectsContext::new(p, Some(ids[0]), "Choose creatures", candidates, 0, None);
        ctx.aggregate_constraint = Some(ChoiceAggregateConstraint {
            metric: ChoiceAggregateMetric::Power,
            minimum: Some(Value::Fixed(12)),
            maximum: Value::Fixed(i32::MAX),
        });
        let expected: Vec<_> = expected
            .split_whitespace()
            .map(|i| ids[i.parse::<usize>().unwrap()])
            .collect();
        assert_eq!(ai.decide_objects(&g, &ctx), expected, "{line}");
        count += 1;
    }
    assert_eq!(count, 100);
}
