// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;
use crate::finishers::tests::land;

#[test]
fn java_hold_or_cast_pump() {
    let spell = compile(
        "Growth",
        "Mana cost: {G}\nType: Instant\nTarget creature gets +3/+3 until end of turn.",
    );
    compare(&spell, include_str!("trick.txt"));
}

#[test]
fn java_double_power_with_delayed_destruction() {
    let spell = compile(
        "Probe",
        "Mana cost: {G}\nType: Instant\nCast this spell only before the combat damage step.\nTarget creature gains trample and gets +X/+0 until end of turn, where X is its power. At the beginning of the next end step, destroy that creature if it attacked this turn.",
    );
    compare(&spell, include_str!("berserk.txt"));
}

fn compare(spell: &crate::CardDefinition, reference: &str) {
    let forest = land("Forest", ironsmith::Subtype::Forest);
    let mut bases = std::collections::HashMap::new();
    let mut diff = vec![];
    let mut count = [0; 5];
    let mut errors = [0; 5];
    for line in reference.lines() {
        let f: Vec<_> = line.split_whitespace().collect();
        let n = |i: usize| f[i].parse::<usize>().unwrap();
        let stage = n(4);
        let pow = n(2) as i32;
        let (mut g, p, q, id, unit, enemy) = bases
            .entry((n(3), pow))
            .or_insert_with(|| {
                let (mut g, p, q, _) = setup();
                g.turn.turn_number = 7;
                let id = g.create_object_from_definition(spell, p, Zone::Hand);
                for _ in 0..2 {
                    g.create_object_from_definition(&forest, p, Zone::Battlefield);
                }
                let b = creature("Unit", (2, 2)).mana_cost(mana(3));
                let def = match n(3) {
                    0 => b,
                    1 => b.first_strike(),
                    2 => b.deathtouch(),
                    3 => b.trample(),
                    4 => b.double_strike(),
                    _ => b.indestructible(),
                }
                .build();
                let unit = g.create_object_from_definition(&def, p, Zone::Battlefield);
                g.remove_summoning_sickness(unit);
                let enemy = (pow > 0).then(|| {
                    let def = creature("Enemy", (pow, pow)).mana_cost(mana(3)).build();
                    let e = g.create_object_from_definition(&def, q, Zone::Battlefield);
                    g.remove_summoning_sickness(e);
                    e
                });
                (g, p, q, id, unit, enemy)
            })
            .clone();
        g.players[q.index()].life = n(1) as i32;
        // Java Player.setLife calls loseLife when starting below 20.
        if n(1) < 20 {
            g.turn_store.turn_history.record_event(
                &ironsmith::triggers::TriggerEvent::new(
                    ironsmith::events::LifeLossEvent::new(q, 20 - n(1) as u32, false),
                    Default::default(),
                ),
                None,
                None,
            );
        }
        g.turn.active_player = if stage == 4 { q } else { p };
        if stage > 0 {
            g.turn.phase = Phase::Combat;
            g.turn.step = Some(if stage == 1 {
                Step::BeginCombat
            } else {
                Step::DeclareBlockers
            });
            let mut c = ironsmith::CombatState::default();
            if stage >= 2 {
                let (attacker, who, blocker) = if stage == 4 {
                    (enemy.unwrap(), p, Some(unit))
                } else {
                    (unit, q, enemy)
                };
                c.attackers.push(ironsmith::AttackerInfo {
                    creature: attacker,
                    target: AttackTarget::Player(who),
                });
                if stage >= 3 {
                    c.blockers.insert(attacker, vec![blocker.unwrap()]);
                    c.blocked_attackers.insert(attacker);
                }
            }
            g.combat = Some(c);
        }
        let mut memory = Memory::new(n(5) as u64);
        memory.profile = match f[0] {
            "Default" => Profile::Default,
            "Cautious" => Profile::Cautious,
            "Reckless" => Profile::Reckless,
            "Experimental" => Profile::Experimental,
            _ => panic!(),
        };
        let (score, plan) = spell::cast(
            &g,
            p,
            id,
            g.object(id).unwrap(),
            &ironsmith::CastingMethod::Normal,
            &mut memory,
        );
        let result = [
            !memory.trick_mana.is_empty(),
            memory.attackers.contains(&unit),
            score > 0,
        ];
        count[stage] += 1;
        if result != [n(6) == 1, n(7) == 1, n(8) == 1] {
            if errors[stage] < 6 {
                diff.push((line, result));
            }
            errors[stage] += 1;
        }
        if score > 0 {
            assert_eq!(
                plan.announcement.targets,
                Some(vec![Target::Object(unit)]),
                "{line}"
            );
        }
    }
    assert_eq!(count, [1152, 1152, 1152, 1008, 1008]);
    assert_eq!(errors, [0; 5], "{diff:?}");
}
