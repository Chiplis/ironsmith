// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;

#[test]
fn java_attack_into_a_defensive_line() {
    let mut errors = [0; 6];
    let mut count = 0;
    for line in include_str!("bulwark.txt").lines() {
        let f: Vec<_> = line.split_whitespace().collect();
        let n = |i: usize| f[i].parse::<i32>().unwrap();
        let profile = java_profile(f[0]);
        let (mut g, p, q, _) = setup_profile(profile);
        g.turn.turn_number = 5;
        g.turn.phase = Phase::Combat;
        g.turn.step = Some(Step::DeclareAttackers);
        g.players[q.index()].life = n(1);
        let mode = n(5) as usize;
        let unit = |power, toughness| creature("Probe", (power, toughness)).mana_cost(mana(3));
        let mut add = |builder: crate::CardDefinitionBuilder, owner| {
            let id = g.create_object_from_definition(&builder.build(), owner, Zone::Battlefield);
            g.remove_summoning_sickness(id);
            id
        };
        let lead = add(unit(n(2), n(3)), p);
        let mut team = vec![lead];
        if mode >= 4 {
            team.push(add(unit(2, 2).flying(), p));
        }
        add(unit(n(4), 5), q);
        if mode != 0 {
            let helper = unit(1, 1);
            add(
                match mode {
                    2 | 4 => helper.lifelink(),
                    3 | 5 => helper.wither(),
                    _ => helper,
                },
                q,
            );
        }
        let ctx = AttackersContext::new(
            p,
            team.into_iter()
                .map(|creature| AttackerOptionContext {
                    creature,
                    creature_name: String::new(),
                    valid_targets: vec![AttackTarget::Player(q)],
                    must_attack: false,
                })
                .collect(),
        );
        let mut m = Memory::new(n(6) as u64);
        m.profile = profile;
        let result = combat::attackers(&g, &ctx, &mut m);
        let mask = result
            .iter()
            .map(|r| if r.creature == lead { 1 } else { 2 })
            .sum::<i32>();
        let draw = m.roll(100) as i32;
        if [mask, draw] != [n(7), n(8)] {
            if errors[mode] < 5 {
                eprintln!("{line} got {mask} {draw}");
            }
            errors[mode] += 1;
        }
        count += 1;
    }
    assert_eq!(count, 2880);
    assert_eq!(errors, [0; 6]);
}
