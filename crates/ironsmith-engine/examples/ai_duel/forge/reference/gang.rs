// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;

#[test]
fn java_gang_block_prediction_and_attack() {
    let mut errors = vec![];
    let mut cases = 0;
    for line in include_str!("gang.txt").lines() {
        let f: Vec<_> = line.split_whitespace().collect();
        let n = |i: usize| f[i].parse::<i32>().unwrap();
        let profile = match f[0] {
            "Default" => Profile::Default,
            "Cautious" => Profile::Cautious,
            "Reckless" => Profile::Reckless,
            "Experimental" => Profile::Experimental,
            _ => panic!("{line}"),
        };
        let (mut g, p, q, mut ai) = setup_profile(profile);
        g.turn.turn_number = 8;
        g.turn.phase = Phase::Combat;
        g.turn.step = Some(Step::DeclareAttackers);
        g.players[q.index()].life = n(1);
        let mut unit = |p, size| {
            let def = creature("Unit", (size, size))
                .mana_cost(mana(size as _))
                .build();
            let id = g.create_object_from_definition(&def, p, Zone::Battlefield);
            g.remove_summoning_sickness(id);
            id
        };
        let id = unit(p, n(2));
        let guards: Vec<_> = (3..6)
            .filter(|&i| n(i) > 0)
            .map(|i| unit(q, n(i)))
            .collect();
        let guards: Vec<_> = guards.iter().map(|&id| (id, body(&g, id))).collect();
        let killed = combat::profitable_group(
            &g,
            q,
            id,
            &body(&g, id),
            guards.iter().map(|(id, b)| (*id, b)).collect(),
            true,
            &mut ai.forge[0].clone(),
        );
        let ctx = AttackersContext::new(
            p,
            vec![AttackerOptionContext {
                creature: id,
                creature_name: String::new(),
                valid_targets: vec![AttackTarget::Player(q)],
                must_attack: false,
            }],
        );
        let attacks = !ai.decide_attackers(&g, &ctx).is_empty();
        g.turn.step = Some(Step::DeclareBlockers);
        let c = BlockersContext::new(
            q,
            vec![BlockerOptionContext {
                attacker: id,
                attacker_name: String::new(),
                valid_blockers: guards.iter().map(|&(id, _)| (id, String::new())).collect(),
                min_blockers: 1,
            }],
        );
        let mut ai = Agent::new([Seat::Forge(profile); 2], 7, false);
        let mask = ai
            .decide_blockers(&g, &c)
            .iter()
            .map(|b| 1 << guards.iter().position(|&(id, _)| b.blocker == id).unwrap())
            .sum::<i32>();
        if i32::from(killed) != n(6) || i32::from(attacks) != n(7) || mask != n(8) {
            errors.push((line, killed, attacks, mask));
        }
        cases += 1;
    }
    for e in errors.iter().take(50) {
        eprintln!("gang {e:?}");
    }
    assert_eq!(cases, 840);
    assert!(errors.is_empty(), "{} mismatches", errors.len());
}
