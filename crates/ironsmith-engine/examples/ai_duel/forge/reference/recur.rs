// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;

#[test]
fn java_trades_against_recurring_attackers() {
    let definitions = ["", "\nEmbalm {3}{W}", "\nEternalize {4}{W}{W}"].map(|extra| {
        compile(
            "Probe",
            &format!("Mana cost: {{2}}{{W}}\nType: Creature\nPower/Toughness: 2/2{extra}"),
        )
    });
    let mut errors = 0;
    for line in include_str!("recur.txt").lines() {
        let f: Vec<_> = line.split_whitespace().collect();
        let profile = java_profile(f[0]);
        let (mut g, p, q, _) = setup();
        g.turn.phase = Phase::Combat;
        g.turn.step = Some(Step::DeclareBlockers);
        g.players[q.index()].life = f[3].parse().unwrap();
        let mut add = |i: usize, owner| {
            let index = f[i].parse::<usize>().unwrap();
            let id = g.create_object_from_definition(&definitions[index], owner, Zone::Battlefield);
            let b = body(&g, id);
            assert_eq!(b.value, f[3 + i].parse::<i32>().unwrap(), "{line}");
            assert_eq!(b.can_embalm, index != 0);
            id
        };
        let attacker = add(1, p);
        let blocker = add(2, q);
        g.remove_summoning_sickness(attacker);
        let prompt = BlockersContext::new(
            q,
            vec![BlockerOptionContext {
                attacker,
                attacker_name: String::new(),
                valid_blockers: vec![(blocker, String::new())],
                min_blockers: 1,
            }],
        );
        let mut bits = String::new();
        for seed in 0..80 {
            let mut memory = Memory::new(seed);
            memory.profile = profile;
            bits.push(if blockers(&g, &prompt, &mut memory).is_empty() {
                '0'
            } else {
                '1'
            });
        }
        if bits != f[6] {
            errors += 1;
            if errors <= 8 {
                eprintln!("{line} got {bits}")
            }
        }
    }
    assert_eq!(errors, 0);
}
