// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;

#[test]
fn java_creature_scores_using_toughness() {
    let shield = compile(
        "Shield",
        "Mana cost: {3}\nType: Enchantment\nEach creature you control assigns combat damage equal to its toughness rather than its power.",
    );
    for line in include_str!("toughness.txt").lines() {
        let [power, t, k, ours, theirs] = std::array::from_fn({
            let mut values = line.split_whitespace();
            move |_| values.next().unwrap().parse::<i32>().unwrap()
        });
        let (mut g, p, q, _) = setup();
        g.create_object_from_definition(&shield, p, Zone::Battlefield);
        let unit = creature("Probe", (power, t)).mana_cost(mana(3));
        let unit = match k {
            0 => unit,
            1 => unit.trample(),
            2 => unit.double_strike(),
            3 => unit.flying(),
            4 => unit.defender(),
            5 => unit.vigilance(),
            6 => unit.first_strike(),
            7 => unit.lifelink(),
            _ => unreachable!(),
        }
        .build();
        for (player, damage, score) in [(p, t, ours), (q, power, theirs)] {
            let id = g.create_object_from_definition(&unit, player, Zone::Battlefield);
            let actual = body(&g, id);
            assert_eq!((actual.power, actual.value), (damage, score), "{line}");
            let after = evaluate::projected_body(&g, id, 1, 3, None);
            assert_eq!(after.power, damage + if player == p { 3 } else { 1 });
        }
    }
}
