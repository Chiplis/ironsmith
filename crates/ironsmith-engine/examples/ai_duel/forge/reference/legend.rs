// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;
use ironsmith::{
    decisions::{DecisionSpec, specs::LegendRuleSpec},
    object::CounterType,
};

#[test]
fn java_legend_rule() {
    let mut defs = vec![compile(
        "Countdown",
        "Type: Legendary Snow Land\nThis land enters with ten ice counters on it.\n{3}: Remove an ice counter from this land.",
    )];
    for n in 1..=4 {
        defs.push(compile(
            "Probe",
            &format!("Mana cost: {{1}}\nType: Legendary Creature\nPower/Toughness: {n}/{n}"),
        ));
    }
    let mut count = 0;
    for line in include_str!("legend.txt").lines() {
        let f: Vec<_> = line.split_whitespace().collect();
        let (mut g, p, _, _) = setup();
        let mut ai = ForgeController::new(7);
        ai.set_seat(p, java_profile(f[0]), &[]);
        let mut cards = vec![];
        for (i, n) in f[1].bytes().enumerate() {
            let id =
                g.create_object_from_definition(&defs[(n - b'0') as usize], p, Zone::Battlefield);
            g.add_counters(
                id,
                if n == b'0' {
                    CounterType::Ice
                } else {
                    CounterType::Ki
                },
                f[i + 2].parse().unwrap(),
            );
            cards.push(id);
        }
        let spec = LegendRuleSpec::new(g.object(cards[0]).unwrap().name.to_string(), cards.clone());
        let DecisionContext::SelectObjects(ctx) = spec.build_context(p, None, &g) else {
            panic!()
        };
        assert_eq!(
            ai.decide_objects(&g, &ctx),
            vec![cards[f[5].parse::<usize>().unwrap()]],
            "{line}"
        );
        count += 1;
    }
    assert_eq!(count, 900);
}
