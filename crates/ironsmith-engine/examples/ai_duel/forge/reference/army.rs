// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;

#[test]
fn java_attacking_pairs_and_single_defender() {
    let mut errors = vec![];
    let mut cases = 0;
    for line in include_str!("army.txt").lines() {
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

        g.turn.turn_number = 5;
        g.turn.phase = Phase::Combat;
        g.turn.step = Some(Step::DeclareAttackers);
        g.players[q.index()].life = n(1);
        let [a, b, guard] =
            [(p, "First", 2), (p, "Second", 3), (q, "Guard", 4)].map(|(who, name, i)| {
                let unit = creature(name, (n(i), n(i))).mana_cost(mana(3));
                let unit = if i == 3 && n(5) == 1 {
                    unit.flying()
                } else {
                    unit
                }
                .build();
                let id = g.create_object_from_definition(&unit, who, Zone::Battlefield);
                g.remove_summoning_sickness(id);
                id
            });
        let ctx = AttackersContext::new(
            p,
            [a, b]
                .map(|creature| AttackerOptionContext {
                    creature,
                    creature_name: String::new(),
                    valid_targets: vec![AttackTarget::Player(q)],
                    must_attack: false,
                })
                .to_vec(),
        );
        let attack = ai
            .decide_attackers(&g, &ctx)
            .iter()
            .map(|r| if r.creature == a { 1 } else { 2 })
            .sum::<i32>();
        // ArmyReference reseeds MyRandom between the two decisions.
        let mut ai = Agent::new([Seat::Forge(profile); 2], 7, false);
        g.turn.step = Some(Step::DeclareBlockers);
        let ctx = BlockersContext::new(
            q,
            [a, b]
                .map(|attacker| BlockerOptionContext {
                    attacker,
                    attacker_name: String::new(),
                    valid_blockers: if attacker == b && n(5) == 1 {
                        vec![]
                    } else {
                        vec![(guard, String::new())]
                    },
                    min_blockers: 1,
                })
                .to_vec(),
        );
        let block = ai
            .decide_blockers(&g, &ctx)
            .iter()
            .map(|r| if r.blocking == a { 1 } else { 2 })
            .sum::<i32>();
        if attack != n(6) || block != n(7) {
            errors.push((line, attack, block));
        }
        cases += 1;
    }
    for (line, a, b) in &errors {
        eprintln!("army {line} {a} {b}");
    }
    assert_eq!(cases, 720);
    assert!(errors.is_empty(), "{} mismatches", errors.len());
}
