// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;
use crate::finishers::tests::land;
#[test]
fn java_scry_and_surveil_arrangements() {
    let forest = land("Forest", ironsmith::Subtype::Forest);
    let rock = compile("Stone", "Mana cost: {3}\nType: Artifact\n{T}: Add {C}{C}.");
    let choices = [
        forest.clone(),
        compile("Maze", "Type: Land"),
        compile("Well", "Type: Land\n{T}: Add {G}."),
        compile(
            "Mox Emerald",
            "Mana cost: {0}\nType: Artifact\n{T}: Add {G}.",
        ),
        creature("One", (1, 1)).mana_cost(mana(1)).build(),
        creature("Two", (1, 1)).mana_cost(mana(2)).build(),
        creature("Three", (2, 2)).mana_cost(mana(3)).build(),
        compile(
            "Four",
            "Mana cost: {2}\nType: Creature — Bird\nPower/Toughness: 2/2\nFlying",
        ),
        creature("Five", (2, 2)).mana_cost(mana(5)).build(),
        compile("Spell", "Mana cost: {8}\nType: Sorcery\nDraw a card."),
    ];
    let rows: Vec<_> = include_str!("arrange.txt").lines().collect();
    assert_eq!(rows.len(), 5184);
    let mut errors = vec![];
    for i in (0..1296).step_by(2) {
        let fields: Vec<_> = rows[i].split_whitespace().collect();
        let n = |i: usize| fields[i].parse::<usize>().unwrap();
        let (mut g, p, _, _) = setup();
        let mut deck = choices.to_vec();
        let ids: Vec<_> = choices
            .iter()
            .map(|card| g.create_object_from_definition(card, p, Zone::Library))
            .collect();
        let mut add = |o: &ironsmith::cards::CardDefinition, zone, tapped| {
            deck.push(o.clone());
            let id = g.create_object_from_definition(o, p, zone);
            if tapped {
                g.tap(id);
            }
        };
        for j in 0..n(1) {
            add(&forest, Zone::Battlefield, j % 2 == 0);
        }
        if n(2) > 0 {
            add(&rock, Zone::Battlefield, false);
        }
        for j in 0..n(3) {
            let unit = if j == 0 {
                creature("Lead", (2, 2)).mana_cost(mana(4))
            } else {
                creature("Second", (2, 2)).mana_cost(mana(2))
            };
            add(&unit.build(), Zone::Battlefield, false);
        }
        for _ in 0..n(4) {
            add(&forest, Zone::Hand, false);
        }
        if fields[5] != "0" {
            let spare = creature("Rest", if fields[5] == "1" { (6, 6) } else { (0, 1) })
                .mana_cost(mana(3))
                .build();
            for _ in 0..12 {
                add(&spare, Zone::Library, false);
            }
        }
        let mut original = Memory::new((n(1) + n(3) + n(4)) as u64);
        original.register_deck(&deck);
        let items = |list: &[ObjectId]| {
            list.iter()
                .map(|&id| (id, g.object(id).unwrap().name.to_string()))
                .collect()
        };
        let labels = |list: &[ObjectId]| {
            list.iter().fold(String::from("-"), |s, id| {
                s + &ids.iter().position(|i| i == id).unwrap().to_string()
            })
        };
        for j in 0..4 {
            for k in 0..2 {
                let line = rows[i + 1296 * j + k];
                let f: Vec<_> = line.split_whitespace().collect();
                assert_eq!(&f[1..6], &fields[1..6]);
                let mut m = original.clone();
                m.profile = match f[0] {
                    "Default" => Profile::Default,
                    "Reckless" => Profile::Reckless,
                    "Cautious" => Profile::Cautious,
                    "Experimental" => Profile::Experimental,
                    _ => unreachable!(),
                };
                let c = if k == 0 {
                    PartitionContext::scry(p, None, items(&ids))
                } else {
                    PartitionContext::surveil(p, None, items(&ids))
                };
                let away = partition(&g, &c, &mut m);
                let top = ids
                    .iter()
                    .copied()
                    .filter(|id| !away.contains(id))
                    .collect::<Vec<_>>();
                let reorder = |list: &[ObjectId]| {
                    order(
                        &g,
                        &OrderContext::new(p, None, "", items(list)).with_private_options(true),
                        &m,
                    )
                };
                let pair = (labels(&reorder(&top)), labels(&reorder(&away)));
                if pair.0 != f[7] || pair.1 != f[8] {
                    errors.push((line, pair));
                }
            }
        }
    }
    assert!(
        errors.is_empty(),
        "{} differences, first {:?}",
        errors.len(),
        errors.iter().take(10).collect::<Vec<_>>()
    );
}
