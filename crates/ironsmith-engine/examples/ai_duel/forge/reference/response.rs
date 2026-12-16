// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;

#[test]
fn java_combat_responses() {
    let spells = [
        "Return target creature to its owner's hand.",
        "Exile target creature.",
        "You gain 4 life.",
    ]
    .map(|oracle| {
        compile(
            "Response",
            &format!("Mana cost: {{2}}\nType: Instant\n{oracle}"),
        )
    });
    let mut errors = [[0; 5]; 3];
    let mut count = 0;
    for line in include_str!("response.txt").lines() {
        let f: Vec<_> = line.split_whitespace().collect();
        let n = |i: usize| f[i].parse::<usize>().unwrap();
        let (stage, own, size, action) = (n(1), n(2) == 1, n(4) as i32, n(6));
        let mut memory = Memory::new(n(5) as u64);
        memory.profile = java_profile(f[0]);
        let (mut g, p, q, _) = setup();
        g.turn.turn_number = 7;
        g.turn.active_player = if own { p } else { q };
        g.turn.phase = if stage == 4 {
            Phase::Ending
        } else {
            Phase::Combat
        };
        g.turn.step = Some(
            [
                Step::BeginCombat,
                Step::DeclareAttackers,
                Step::DeclareBlockers,
                Step::EndCombat,
                Step::End,
            ][stage],
        );
        g.players[p.index()].life = n(3) as i32;
        let unit = |power| creature("Probe", (power, power)).mana_cost(mana(3)).build();
        let a = g.create_object_from_definition(&unit(3), p, Zone::Battlefield);
        let b = g.create_object_from_definition(&unit(size), q, Zone::Battlefield);
        g.remove_summoning_sickness(a);
        g.remove_summoning_sickness(b);
        if stage < 4 {
            let mut combat = ironsmith::CombatState::default();
            if stage > 0 {
                let (attacker, blocker, defender) = if own { (a, b, q) } else { (b, a, p) };
                combat.attackers.push(ironsmith::AttackerInfo {
                    creature: attacker,
                    target: AttackTarget::Player(defender),
                });
                if stage == 2 {
                    combat.blockers.insert(attacker, vec![blocker]);
                    combat.blocked_attackers.insert(attacker);
                }
                combat.block_declaration_complete = stage >= 2;
            }
            g.combat = Some(combat);
        }
        let id = g.create_object_from_definition(&spells[action], p, Zone::Hand);
        let (score, plan) = spell::cast(
            &g,
            p,
            id,
            g.object(id).unwrap(),
            &ironsmith::CastingMethod::Normal,
            &mut memory,
        );
        let result = if score == 0 {
            "-"
        } else {
            match plan.announcement.targets.as_deref() {
                Some([Target::Object(unit)]) if *unit == a => "ally",
                Some([Target::Object(unit)]) if *unit == b => "foe",
                _ => "cast",
            }
        };
        let roll = memory.percent_roll() as usize;
        if result != f[7] || roll != n(8) {
            if errors[action][stage] < 3 {
                eprintln!("{line} got {result} {roll}");
            }
            errors[action][stage] += 1;
        }
        count += 1;
    }
    assert_eq!(count, 3600);
    assert_eq!(errors, [[0; 5]; 3]);
}
