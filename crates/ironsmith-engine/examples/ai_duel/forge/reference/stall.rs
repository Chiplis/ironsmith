// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;

#[test]
fn java_attack_stalemates() {
    let mut misses = std::collections::BTreeMap::new();
    for line in include_str!("stall.txt").lines() {
        let f: Vec<_> = line.split_whitespace().collect();
        let [k, power, toughness, guard] =
            std::array::from_fn(|i| f[1 + i].parse::<i32>().unwrap());
        let (mut g, p, q, mut ai) = setup_profile(java_profile(f[0]));
        g.turn.phase = Phase::Combat;
        g.turn.step = Some(Step::DeclareAttackers);
        g.turn.turn_number = 5;
        let unit = creature("Probe", (power, toughness)).mana_cost(mana(3));
        let attacker = match k {
            1 => unit.vigilance(),
            2 => unit.lifelink(),
            3 => unit.flying(),
            4 => unit.trample(),
            5 => unit.deathtouch(),
            6 | 9 => unit.first_strike(),
            7 => unit.double_strike(),
            8 => unit.indestructible(),
            _ => unit,
        }
        .build();
        let unit = creature("Probe", (guard, power + 1)).mana_cost(mana(3));
        let blocker = match k {
            3 => unit.reach(),
            9 => unit.first_strike(),
            10 => unit.defender(),
            11 => unit.deathtouch(),
            _ => unit,
        }
        .build();
        let id = g.create_object_from_definition(&attacker, p, Zone::Battlefield);
        let b = g.create_object_from_definition(&blocker, q, Zone::Battlefield);
        for x in [id, b] {
            g.remove_summoning_sickness(x);
        }
        let ctx = AttackersContext::new(
            p,
            vec![AttackerOptionContext {
                creature: id,
                creature_name: String::new(),
                valid_targets: vec![AttackTarget::Player(q)],
                must_attack: false,
            }],
        );
        if !ai.decide_attackers(&g, &ctx).is_empty() != (f[5] == "1") {
            let n = misses.entry((f[0], k)).or_insert(0);
            *n += 1;
            if *n < 3 {
                eprintln!("{line}");
            }
        }
    }
    assert!(misses.is_empty(), "{misses:?}");
}
