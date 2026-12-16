// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;

#[test]
fn java_enlist_in_declaration_order() {
    let template = compile(
        "Probe",
        "Mana cost: {3}\nType: Creature\nPower/Toughness: 2/2\nEnlist",
    );
    for line in include_str!("enlist.txt").lines() {
        let f: Vec<_> = line.split_whitespace().collect();
        let n = f[0].parse::<usize>().unwrap();
        let (mut g, p, _, mut ai) = setup();
        let ids: Vec<_> = f[1]
            .as_bytes()
            .chunks_exact(3)
            .enumerate()
            .map(|(i, c)| {
                let b = creature("Unit", (i32::from(c[0] - b'0'), i32::from(c[1] - b'0')))
                    .mana_cost(mana(3));
                let mut unit = match c[2] {
                    b'1' => b.flying(),
                    b'2' => b.trample(),
                    b'3' => b.first_strike(),
                    _ => b,
                }
                .build();
                if i < n {
                    unit.abilities.extend(template.abilities.clone());
                }
                let id = g.create_object_from_definition(&unit, p, Zone::Battlefield);
                g.remove_summoning_sickness(id);
                id
            })
            .collect();
        let (army, helpers) = ids.split_at(n);
        enlist::prepare(&g, army.iter().copied(), &mut ai.forge[p.index()]);
        assert_eq!(ai.forge[p.index()].enlisting.len(), n);
        let mut actual = String::new();
        for (i, &source) in army.iter().enumerate() {
            let options = helpers
                .iter()
                .filter(|&&id| !g.is_tapped(id))
                .map(|&id| SelectableObject::new(id, "Unit"))
                .collect();
            let c = SelectObjectsContext::new(
                p,
                Some(source),
                "Choose up to one creature to tap for enlist",
                options,
                0,
                Some(1),
            );
            let choice = ai.decide_objects(&g, &c);
            if let [helper] = choice.as_slice() {
                let slot = helpers.iter().position(|id| id == helper).unwrap();
                actual.push_str(&format!("{i}{slot}"));
                g.tap(*helper);
            } else {
                assert!(choice.is_empty());
            }
        }
        assert_eq!(actual, f[2].trim_matches('-'), "{line}");
    }
}
