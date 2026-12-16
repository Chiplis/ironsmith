// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;

#[test]
fn java_damage_order_and_assignment() {
    let mut cases = 0;
    let mut errors = vec![];
    for line in include_str!("strike.txt").lines() {
        let n: Vec<_> = line
            .split_whitespace()
            .map(|s| s.parse::<i32>().unwrap())
            .collect();
        let (mut g, p, q, _) = setup();
        let trample = n[0] & 1 != 0;
        let hitter = creature("Attacker", (n[1], 5)).mana_cost(mana(3));
        let hitter = if trample { hitter.trample() } else { hitter };
        let hitter = if n[0] & 2 != 0 {
            hitter.deathtouch()
        } else {
            hitter
        };
        let id = g.create_object_from_definition(&hitter.build(), p, Zone::Battlefield);
        let mut targets = vec![];
        for (power, life) in [(n[2], n[2]), (n[3], n[3]), (6 - n[4], n[4])] {
            if life > 0 {
                let def = creature("Blocker", (power, life))
                    .mana_cost(mana(3))
                    .build();
                targets.push(Target::Object(g.create_object_from_definition(
                    &def,
                    q,
                    Zone::Battlefield,
                )));
            }
        }
        if trample {
            targets.push(Target::Player(q));
        }
        let ctx = DistributeContext::new(
            p,
            Some(id),
            format!("Assign {} combat damage from Attacker", n[1]),
            n[1] as u32,
            targets
                .iter()
                .map(|&target| DistributeTarget {
                    target,
                    name: String::new(),
                })
                .collect(),
            0,
        );
        let assignments = ForgeController::new(7).decide_distribute(&g, &ctx);
        let mut amounts = vec![0; n.len() - 5];
        for (target, amount) in assignments {
            let i = if target == Target::Player(q) {
                assert!(trample);
                0
            } else {
                1 + targets.iter().position(|&t| t == target).unwrap()
            };
            amounts[i] += amount as i32;
        }
        if n[5..] != amounts {
            errors.push((line, amounts));
        }
        cases += 1;
    }
    for e in errors.iter().take(10) {
        eprintln!("strike {e:?}");
    }
    assert_eq!(cases, 5000);
    assert!(errors.is_empty(), "{} mismatches", errors.len());
}
