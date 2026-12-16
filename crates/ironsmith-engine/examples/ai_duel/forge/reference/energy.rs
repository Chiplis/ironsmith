// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;
use ironsmith::game_state::StackEntry;

#[test]
fn java_energy_tricks_and_mandatory_attackers() {
    let units=["","Trample\n","Indestructible\n","Wither\n",""].into_iter().enumerate().map(|(i,kw)|{
        let n=if i==4{3}else{1};
        compile("Construct",&format!("Mana cost: {{3}}\nType: Artifact Creature — Construct\nPower/Toughness: {n}/{n}\n{kw}Pay {{E}}{{E}}{{E}}: Construct gets +X/+X until end of turn, where X is its power."))
    }).collect::<Vec<_>>();
    let burns = [1, 4].map(|n| {
        compile(
            "Fire",
            &format!("Mana cost: {{R}}\nType: Instant\nFire deals {n} damage to target creature."),
        )
    });
    let mut count = 0;
    let mut errors = vec![];
    for line in include_str!("energy.txt").lines() {
        count += 1;
        let f: Vec<_> = line
            .split_whitespace()
            .map(|n| n.parse::<usize>().unwrap())
            .collect();
        let (mut g, p, q, _) = setup();
        let (phase, ours, enemy) = (f[0], f[1], f[2]);
        g.players[p.index()].energy_counters = f[4] as u32;
        g.players[q.index()].life = f[3] as i32;
        g.turn.turn_number = 7;
        g.turn.active_player = if phase < 4 { p } else { q };
        let id = g.create_object_from_definition(&units[ours], p, Zone::Battlefield);
        g.remove_summoning_sickness(id);
        let foe = if enemy == 0 {
            None
        } else {
            let n = [0, 1, 2, 3, 5, 4, 4][enemy];
            let b = creature("Probe", (n, n)).mana_cost(mana(3));
            let def = match enemy {
                5 => b.first_strike(),
                6 => b.indestructible(),
                _ => b,
            }
            .build();
            let other = g.create_object_from_definition(&def, q, Zone::Battlefield);
            g.remove_summoning_sickness(other);
            Some(other)
        };
        if phase < 5 {
            g.turn.phase = Phase::Combat;
            g.turn.step = Some(match phase {
                0 => Step::BeginCombat,
                1 => Step::DeclareAttackers,
                _ => Step::DeclareBlockers,
            });
            let mut combat = ironsmith::CombatState::default();
            if phase > 0 {
                let (attacker, defender) = if phase == 4 {
                    (foe.unwrap(), p)
                } else {
                    (id, q)
                };
                combat.attackers.push(ironsmith::AttackerInfo {
                    creature: attacker,
                    target: AttackTarget::Player(defender),
                });
                if phase >= 3 {
                    combat
                        .blockers
                        .insert(attacker, vec![if phase == 4 { id } else { foe.unwrap() }]);
                    combat.blocked_attackers.insert(attacker);
                }
            }
            g.combat = Some(combat);
        } else {
            let spell = g.create_object_from_definition(&burns[phase - 5], q, Zone::Stack);
            let mut entry = StackEntry::new(spell, q);
            entry.targets.push(Target::Object(id));
            g.stack.push(entry);
        }
        let abilities = g.current_abilities(id).unwrap();
        let ability_index = abilities
            .iter()
            .position(|a| matches!(&a.kind,AbilityKind::Activated(act) if energy::matches(act)))
            .expect("compiled energy cost and source-power boost");
        let action = LegalAction::ActivateAbility {
            source: id,
            ability_index,
        };
        let c =
            PriorityContext::new(&g, p, vec![action.clone(), LegalAction::PassPriority]).unwrap();
        let mut memory = Memory::new(7);
        let choice = priority(&g, &c, || 0, &mut memory, &[]);
        let got = [
            usize::from(choice == Some(action)),
            usize::from(memory.attackers.contains(&id)),
        ];
        if got != [f[5], f[6]] {
            errors.push(format!("{line} got {got:?}"));
        }
    }
    assert_eq!(count, 2820);
    assert!(
        errors.is_empty(),
        "{} differences {:?}",
        errors.len(),
        &errors[..errors.len().min(15)]
    );
}
