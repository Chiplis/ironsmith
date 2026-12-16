// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;

#[test]
fn java_turn_faces() {
    let mut count = 0;
    let mut errors = [0; 3];
    let mut prior = None;
    let (mut base, p, q, _) = setup_profile(Profile::Default);
    let mut unit = ObjectId::new();
    for line in include_str!("face.txt").lines() {
        let f: Vec<_> = line
            .split_whitespace()
            .map(|s| s.parse::<i32>().unwrap())
            .collect();
        let n = f[2];
        let key = (f[0], f[1], n, f[3]);
        if prior != Some(key) {
            prior = Some(key);
            base = setup_profile(Profile::Default).0;
            let c = creature("Unit", (n, n)).mana_cost(mana(3));
            let def = match f[1] {
                1 => c.flying(),
                2 => c.first_strike(),
                3 => c.deathtouch(),
                4 => c.double_strike(),
                5 => c.vigilance(),
                6 => c.defender(),
                7 => c.indestructible(),
                _ => c,
            }
            .build();
            unit = base.create_object_from_definition(&def, p, Zone::Battlefield);
            if f[3] > 0 {
                let blocker = creature("Other", (f[3], f[3])).mana_cost(mana(3)).build();
                let other = base.create_object_from_definition(&blocker, q, Zone::Battlefield);
                base.remove_summoning_sickness(other);
            }
            base.remove_summoning_sickness(unit);
            if f[0] == 1 {
                assert!(base.set_face_down(unit));
            }
        }
        let mut g = base.clone();
        match f[4] {
            0 => {}
            1 => {
                g.turn.phase = Phase::Combat;
                g.turn.step = Some(Step::DeclareBlockers);
                let mut combat = ironsmith::CombatState::default();
                combat.attackers.push(ironsmith::AttackerInfo {
                    creature: unit,
                    target: AttackTarget::Player(q),
                });
                combat.block_declaration_complete = true;
                g.combat = Some(combat);
            }
            _ => {
                g.turn.phase = Phase::NextMain;
                if f[4] == 3 {
                    g.turn.active_player = q;
                }
            }
        }
        let change = if f[0] == 1 {
            state::Change::Up
        } else {
            state::Change::Down
        };
        let mut memory = Memory::new(7);
        let willing = state::willing(&g, p, unit, change, &mut memory);
        assert_eq!(g.is_face_down(unit), f[0] == 1);
        let got = [
            i32::from(willing),
            body(&g, unit).value,
            memory.roll(100) as i32,
        ];
        for i in 0..3 {
            if got[i] != f[5 + i] {
                if errors[i] < 6 {
                    eprintln!("{line} {got:?}");
                }
                errors[i] += 1;
            }
        }
        count += 1;
    }
    assert_eq!(count, 1600);
    assert_eq!(errors, [0; 3]);
}
