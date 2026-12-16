// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;
use ironsmith::object::ObjectKind;
#[test]
fn java_blocks_to_save_planeswalkers() {
    let walker = compile("Guide", "Mana cost: {3}\nType: Planeswalker\nLoyalty: 3");
    let trample = compile(
        "Overrun",
        "Mana cost: {3}\nType: Creature\nPower/Toughness: 4/4\nTrample",
    );
    let mut errors = Vec::new();
    let mut cases = 0;
    for line in include_str!("walker.txt").lines() {
        cases += 1;
        let f: Vec<_> = line.split_whitespace().collect();
        let mut memory = Memory::new(f[5].parse().unwrap());
        memory.profile = PROFILES
            .iter()
            .find(|(p, _)| format!("{p:?}") == f[0])
            .unwrap()
            .0;
        let (mut g, p, q, _) = setup();
        g.turn.phase = Phase::Combat;
        g.turn.step = Some(Step::DeclareBlockers);
        g.turn.turn_number = 5;
        let mut combat = ironsmith::CombatState::default();
        let pt = |i: usize| i32::from(f[2].as_bytes()[i] - b'0');
        let guard = creature("Guard", (pt(0), pt(1))).build();
        let guard = g.create_object_from_definition(&guard, q, Zone::Battlefield);
        if f[3] == "1" {
            g.object_mut(guard).unwrap().kind = ObjectKind::Token;
        }
        let id = g.create_object_from_definition(&walker, q, Zone::Battlefield);
        set_loyalty(&mut g, id, f[4].parse().unwrap());
        let mut attackers = vec![];
        for ch in f[1].bytes() {
            let n = i32::from(ch - b'0');
            let unit = if ch == b'T' {
                trample.clone()
            } else {
                creature("Attacker", (n, n)).mana_cost(mana(3)).build()
            };
            let attacker = g.create_object_from_definition(&unit, p, Zone::Battlefield);
            g.remove_summoning_sickness(attacker);
            attackers.push(attacker);
            combat.attackers.push(ironsmith::AttackerInfo {
                creature: attacker,
                target: AttackTarget::Planeswalker(id),
            });
        }
        g.combat = Some(combat);
        let ctx = BlockersContext::new(
            q,
            attackers
                .iter()
                .map(|&attacker| BlockerOptionContext {
                    attacker,
                    attacker_name: String::new(),
                    valid_blockers: vec![(guard, String::new())],
                    min_blockers: 1,
                })
                .collect(),
        );
        let result = blockers(&g, &ctx, &mut memory);
        let got = match result.as_slice() {
            [] => -1,
            [one] => attackers.iter().position(|&a| a == one.blocking).unwrap() as i32,
            _ => panic!("duplicate blocks {line}"),
        };
        if got != f[6].parse::<i32>().unwrap() {
            errors.push(format!("{line} got {got}"));
        }
    }
    assert_eq!(cases, 2688);
    assert!(
        errors.is_empty(),
        "{} differences {:?}",
        errors.len(),
        &errors[..errors.len().min(16)]
    );
}
