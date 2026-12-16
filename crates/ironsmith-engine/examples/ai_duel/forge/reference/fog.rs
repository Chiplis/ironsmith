// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;
use crate::finishers::tests::land;

#[test]
fn java_only_one_source() {
    check(include_str!("fog.txt"), 1);
}

pub(super) fn check(rows: &str, lands: usize) {
    let spell = compile(
        "Cloud",
        "Mana cost: {G}\nType: Instant\nPrevent all combat damage that would be dealt this turn.",
    );
    let forest = land("Forest", ironsmith::Subtype::Forest);
    let guard = creature("Guard", (2, 2)).mana_cost(mana(3)).build();
    let mut bases = std::collections::HashMap::new();
    let mut diff = vec![];
    let mut count = 0;
    for pair in rows.lines().collect::<Vec<_>>().chunks_exact(2) {
        let f: Vec<_> = pair[0].split_whitespace().collect();
        let profile = match f[0] {
            "Default" => Profile::Default,
            "Cautious" => Profile::Cautious,
            "Reckless" => Profile::Reckless,
            "Experimental" => Profile::Experimental,
            _ => panic!(),
        };
        let copies = f[1].parse::<usize>().unwrap();
        let side = f[4].parse::<usize>().unwrap();
        let power = f[3].parse::<i32>().unwrap();
        let (mut g, p, q, id, attacker, blocker) = bases
            .entry((copies, power, side))
            .or_insert_with(|| {
                let (mut g, p, q, _) = setup();
                g.turn.turn_number = 7;
                g.turn.active_player = if side == 3 { p } else { q };
                let id = g.create_object_from_definition(&spell, p, Zone::Hand);
                for _ in 1..copies {
                    g.create_object_from_definition(&spell, p, Zone::Hand);
                }
                for _ in 0..lands {
                    g.create_object_from_definition(&forest, p, Zone::Battlefield);
                }
                let b = creature("Attacker", (power, power)).mana_cost(mana(3));
                let unit = if side == 2 { b.trample() } else { b }.build();
                let attacker =
                    g.create_object_from_definition(&unit, g.turn.active_player, Zone::Battlefield);
                g.remove_summoning_sickness(attacker);
                let blocker = matches!(side, 1 | 2)
                    .then(|| g.create_object_from_definition(&guard, p, Zone::Battlefield));
                (g, p, q, id, attacker, blocker)
            })
            .clone();
        g.players[p.index()].life = f[2].parse().unwrap();
        let mut memory = Memory::new(7);
        memory.profile = profile;
        let cast = |g: &GameState, m: &mut Memory| {
            spell::cast(
                g,
                p,
                id,
                g.object(id).unwrap(),
                &ironsmith::CastingMethod::Normal,
                m,
            )
            .0 > 0
        };
        assert!(!cast(&g, &mut memory));
        let held = g
            .battlefield
            .iter()
            .copied()
            .any(|s| fog::reserved(&g, &memory, s));
        let saved = memory.fog.as_ref().is_some_and(|r| r.card == id);
        g.turn.phase = Phase::Combat;
        g.turn.step = Some(Step::DeclareBlockers);
        let mut c = ironsmith::CombatState::default();
        c.attackers.push(ironsmith::AttackerInfo {
            creature: attacker,
            target: AttackTarget::Player(if side == 3 { q } else { p }),
        });
        if let Some(b) = blocker {
            c.blockers.insert(attacker, vec![b]);
            c.blocked_attackers.insert(attacker);
        }
        g.combat = Some(c);
        for &line in pair {
            let row: Vec<_> = line.split_whitespace().collect();
            memory.sequence = Memory::new(row[5].parse().unwrap()).sequence;
            let result = [held, saved, cast(&g, &mut memory)];
            if result != [row[6] == "1", row[7] == "1", row[8] == "1"] {
                diff.push((line, result));
            }
            count += 1;
        }
    }
    assert_eq!(count, 3456);
    assert!(
        diff.is_empty(),
        "{} differences {:?}",
        diff.len(),
        &diff[..diff.len().min(15)]
    );
}
