// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;
#[test]
fn java_attack_planeswalkers() {
    let walkers = [
        compile("First", "Mana cost: {3}\nType: Planeswalker\nLoyalty: 3"),
        compile(
            "First",
            "Mana cost: {3}\nType: Planeswalker\nLoyalty: 3\n-6: Draw five cards.",
        ),
        compile("Second", "Mana cost: {5}\nType: Planeswalker\nLoyalty: 3"),
    ];
    let mut errors = Vec::new();
    for row in include_str!("siege.txt").lines() {
        let f: Vec<_> = row.split_whitespace().collect();
        let (mut g, p, q, mut ai) = setup_profile(java_profile(f[0]));
        g.turn.turn_number = 5;
        g.turn.phase = Phase::Combat;
        g.turn.step = Some(Step::DeclareAttackers);
        g.players[q.index()].life = f[6].parse().unwrap();
        let first = g.create_object_from_definition(
            &walkers[f[4].parse::<usize>().unwrap()],
            q,
            Zone::Battlefield,
        );
        set_loyalty(&mut g, first, f[2].parse().unwrap());
        let mut targets = vec![AttackTarget::Player(q), AttackTarget::Planeswalker(first)];
        if f[3] != "0" {
            let second = g.create_object_from_definition(&walkers[2], q, Zone::Battlefield);
            set_loyalty(&mut g, second, f[3].parse().unwrap());
            targets.push(AttackTarget::Planeswalker(second));
        }
        if f[5] == "1" {
            g.create_object_from_definition(
                &creature("Guard", (0, 1)).mana_cost(mana(3)).build(),
                q,
                Zone::Battlefield,
            );
        }
        let mut army = vec![];
        for symbol in f[1].bytes() {
            let n = if symbol == b'F' {
                2
            } else {
                i32::from(symbol - b'0')
            };
            let a = creature("Probe", (n, n)).mana_cost(mana(3));
            let a = if symbol == b'F' { a.flying() } else { a }.build();
            let id = g.create_object_from_definition(&a, p, Zone::Battlefield);
            g.remove_summoning_sickness(id);
            army.push(id);
        }
        let ctx = AttackersContext::new(
            p,
            army.iter()
                .map(|&creature| AttackerOptionContext {
                    creature,
                    creature_name: String::new(),
                    valid_targets: targets.clone(),
                    must_attack: false,
                })
                .collect(),
        );
        let attack = ai.decide_attackers(&g, &ctx);
        let result = army
            .iter()
            .map(
                |&id| match attack.iter().find(|a| a.creature == id).map(|a| &a.target) {
                    Some(AttackTarget::Player(_)) => 'p',
                    Some(AttackTarget::Planeswalker(id)) if *id == first => 'a',
                    Some(AttackTarget::Planeswalker(_)) => 'b',
                    _ => '-',
                },
            )
            .collect::<String>();
        if result != f[7] {
            errors.push((row, result));
        }
    }
    assert!(
        errors.is_empty(),
        "{} misses {:?}",
        errors.len(),
        &errors[..errors.len().min(8)]
    );
}
