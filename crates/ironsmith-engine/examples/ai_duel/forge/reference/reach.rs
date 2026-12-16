// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;

#[test]
fn java_noncombat_forecast() {
    let sources = [
        "{T}: This creature deals 1 damage to any target.",
        "{2}, {T}: This creature deals 3 damage to target player.",
        "{T}: This creature deals 4 damage to target creature.",
        "{1}: This creature deals 2 damage to target opponent.",
        "Whenever this creature attacks, each opponent loses 2 life.",
    ]
    .map(|text| {
        compile(
            "Source",
            &format!("Mana cost: {{2}}\nType: Creature\nPower/Toughness: 2/2\n{text}"),
        )
    });
    let burn = compile(
        "Fire",
        "Mana cost: {1}\nType: Sorcery\nFire deals 2 damage to any target.",
    );
    let forest = crate::finishers::tests::land("Forest", ironsmith::Subtype::Forest);
    let mut errors = [[0; 2]; 5];
    let mut count = 0;
    for line in include_str!("reach.txt").lines() {
        let f: Vec<i32> = line
            .split_whitespace()
            .map(|s| s.parse().unwrap())
            .collect();
        let (mut g, p, q, _) = setup();
        g.turn.turn_number = 5;
        for _ in 0..f[3] {
            g.create_object_from_definition(&forest, p, Zone::Battlefield);
        }
        for i in 0..2 {
            if f[i] < 0 {
                continue;
            }
            let x = g.create_object_from_definition(&sources[f[i] as usize], p, Zone::Battlefield);
            if i == 0 && f[2] == 1 {
                g.set_summoning_sick(x);
            } else {
                g.remove_summoning_sickness(x);
            }
            if i == 0 && f[2] == 2 {
                g.tap(x);
            }
        }
        if f[4] > 0 {
            g.create_object_from_definition(&burn, p, Zone::Hand);
        }
        let mut m = Memory::new(7);
        let hit = combat::possible_noncombat_damage(&g, p, q, &mut m);
        let got = [hit, m.roll(100) as i32];
        for i in 0..2 {
            if got[i] != f[i + 5] {
                let err = &mut errors[f[0] as usize][i];
                if *err < 3 {
                    eprintln!("{line} {got:?}");
                }
                *err += 1;
            }
        }
        count += 1;
    }
    assert_eq!(count, 720);
    assert_eq!(errors, [[0, 0]; 5]);
}
