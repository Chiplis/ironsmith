// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;

#[test]
fn java_attack_with_trample() {
    let mut misses = std::collections::BTreeMap::new();
    for line in include_str!("trample.txt").lines() {
        let f: Vec<_> = line.split_whitespace().collect();
        let [seed, power, toughness, guard, defense] =
            std::array::from_fn(|i| f[1 + i].parse::<i32>().unwrap());
        let (mut g, p, q, _) = setup();
        let mut ai = Agent::new([Seat::Forge(java_profile(f[0])); 2], seed as u64, false);
        g.turn.phase = Phase::Combat;
        g.turn.step = Some(Step::DeclareAttackers);
        g.turn.turn_number = 5;
        let unit = creature("Probe", (power, toughness)).mana_cost(mana(3));
        let attacker = unit.trample().build();
        let blocker = creature("Probe", (guard, defense))
            .mana_cost(mana(3))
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
        if !ai.decide_attackers(&g, &ctx).is_empty() != (f[6] == "1") {
            let n = misses.entry((f[0], seed)).or_insert(0);
            *n += 1;
            if *n < 3 {
                eprintln!("{line}");
            }
        }
    }
    assert!(misses.is_empty(), "{misses:?}");
}
