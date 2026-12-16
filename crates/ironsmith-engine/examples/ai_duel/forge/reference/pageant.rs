// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;

#[test]
fn java_mass_animation_and_tapping() {
    let spells=[
        "Until end of turn, all lands you control become 3/3 creatures. They're still lands.",
        "Creatures you control have base power and toughness 3/3 until end of turn.",
        "Creatures your opponents control have base power and toughness 0/1 until end of turn.",
        "All creatures lose flying until end of turn.",
        "Creatures your opponents control lose indestructible until end of turn.",
        "Tap or untap all creatures.",
        "Until end of turn, each planeswalker you control becomes a 4/4 red Dragon creature and gains flying.",
        "Creatures you control have base power and toughness 10/10 and gain trample until end of turn."
    ].map(|s|compile("Pageant",&format!("Mana cost: {{3}}\nType: Sorcery\n{s}")));
    let forest = compile("Forest", "Type: Basic Land — Forest");
    let units = [2, 3, 4].map(|n| creature("Probe", (n, n)).mana_cost(mana(3)).build());
    let wing = creature("Probe", (2, 2))
        .mana_cost(mana(3))
        .flying()
        .build();
    let mut errors = [0; 8];
    let mut count = 0;
    for line in include_str!("pageant.txt").lines() {
        let f: Vec<_> = line.split_whitespace().collect();
        let n = |i: usize| f[i].parse::<usize>().unwrap();
        let profile = java_profile(f[0]);
        let (mut g, p, q, _) = setup_profile(profile);
        g.turn.turn_number = 6;
        if n(3) != 0 {
            g.turn.phase = Phase::NextMain;
        }
        g.create_object_from_definition(&forest, p, Zone::Battlefield);
        if n(1) > 0 {
            let id = g.create_object_from_definition(&units[1], p, Zone::Battlefield);
            if n(1) == 2 {
                g.tap(id);
            }
            if n(1) == 3 {
                g.set_summoning_sick(id);
            } else {
                g.remove_summoning_sickness(id);
            }
        }
        if n(1) >= 4 {
            let id = g.create_object_from_definition(
                if n(1) == 5 { &wing } else { &units[0] },
                p,
                Zone::Battlefield,
            );
            g.remove_summoning_sickness(id);
        }
        if n(2) > 0 {
            let id = g.create_object_from_definition(&units[n(2) - 1], q, Zone::Battlefield);
            g.remove_summoning_sickness(id);
        }
        let k = n(5);
        let id = g.create_object_from_definition(&spells[k], p, Zone::Hand);
        let program = g.object(id).unwrap().spell_effect.as_deref().unwrap();
        let mut m = Memory::new(n(4) as u64);
        m.profile = profile;
        let (score, plan) = spell::program_score(&g, p, id, program, false, None, &mut m);
        let got = [usize::from(score > 0), m.roll(100) as usize];
        if got != [n(6), n(7)] {
            if errors[k] < 4 {
                eprintln!("{line} {got:?} {score} {:?}", plan.kind);
            }
            errors[k] += 1;
        }
        count += 1;
    }
    assert_eq!(count, 4608);
    assert_eq!(errors, [0; 8]);
}
