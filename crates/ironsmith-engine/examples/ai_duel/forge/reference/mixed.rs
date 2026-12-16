// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;
use crate::finishers::tests::land;

#[test]
fn java_mixed_lands() {
    let mut sites = vec![
        land("Forest", ironsmith::Subtype::Forest),
        land("Island", ironsmith::Subtype::Island),
    ];
    for (i, instructions) in [
        "{T}: Add {G} or {U}.",
        "{T}: Add {C}{C}.",
        "{T}: Add {G}{U}.",
        "This land enters tapped.\n{T}: Add {G} or {U}.",
        "{T}: Add {G}.\n{2}, {T}: Draw a card.",
        "{T}: Add {G}.",
        "{T}: Add {C}{C}.",
        "Whenever a creature you control enters, you gain 1 life.",
        "Whenever a land you control enters, you gain 1 life.",
    ]
    .iter()
    .enumerate()
    {
        let kind = if i < 5 {
            "Type: Land"
        } else {
            "Mana cost: {1}\nType: Artifact"
        };
        sites.push(compile(
            &format!("Site{}", i + 2),
            &format!("{kind}\n{instructions}"),
        ));
    }
    let spells: Vec<_> = (0..=6)
        .map(|i| {
            if i == 0 {
                creature("Probe", (1, 1)).build()
            } else if i == 1 {
                compile(
                    "Scout",
                    "Mana cost: {G}\nType: Creature — Scout\nPower/Toughness: 1/1",
                )
            } else {
                creature("Probe", (1, 1)).mana_cost(mana(i)).build()
            }
        })
        .collect();
    let mut errors = vec![];
    let mut cases = 0;
    for line in include_str!("mixed.txt").lines() {
        let mut it = line.split_whitespace().map(|x| x.parse::<i32>().unwrap());
        let [board, a, b, cost, expected, hold, estimate] =
            std::array::from_fn(|_| it.next().unwrap());
        let (mut g, p, _, _) = setup();
        g.turn.turn_number = 7;
        let mut add = |i: usize| {
            g.create_object_from_definition(&sites[i], p, Zone::Battlefield);
        };
        if board > 0 {
            add([0, 0, 4, 3, 1, 7, 8, 9, 10][board as usize]);
        }
        if board >= 4 {
            add(2);
        }
        if board == 8 {
            for _ in 0..6 {
                add(0);
            }
        }
        let [x, y] =
            [a, b].map(|i| g.create_object_from_definition(&sites[i as usize], p, Zone::Hand));
        if cost >= 0 {
            g.create_object_from_definition(&spells[cost as usize], p, Zone::Hand);
        }
        let choices = Lands::new(&g, p);
        let answer =
            i32::from(choices.rank(g.object(y).unwrap()) > choices.rank(g.object(x).unwrap()));
        let delay = i32::from(choices.hold(g.object(if answer == 1 { y } else { x }).unwrap()));
        if [answer, delay, choices.available] != [expected, hold, estimate] {
            errors.push((
                line,
                [answer, delay, choices.available],
                [x, y].map(|id| choices.rank(g.object(id).unwrap())),
            ));
        }
        cases += 1;
    }
    assert_eq!(cases, 3024);
    assert!(
        errors.is_empty(),
        "{} mismatches, first {:?}, last {:?}",
        errors.len(),
        errors.iter().take(8).collect::<Vec<_>>(),
        errors.last()
    );
}
