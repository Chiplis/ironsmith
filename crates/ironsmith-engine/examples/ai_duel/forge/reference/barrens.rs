// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;
use crate::finishers::tests::land;

#[test]
fn java_counter_and_animation_reservations() {
    let source = compile(
        "Wastes",
        "Type: Land\n{T}: Add {C}.\n{4}: Put two +1/+1 counters on Wastes. Then you may have it become a 0/0 Elemental creature until end of turn. It's still a land.",
    );
    let forest = land("Forest", ironsmith::Subtype::Forest);
    let mut errors = vec![];
    let mut cases = 0;
    for line in include_str!("barrens.txt").lines() {
        let f: Vec<_> = line
            .split_whitespace()
            .map(|x| x.parse::<usize>().unwrap())
            .collect();
        let [phase, state, other, counters, life] = std::array::from_fn(|i| f[i]);
        let (mut g, p, q, _) = setup();
        g.turn.turn_number = 7;
        g.turn.active_player = if phase < 4 { p } else { q };
        (g.turn.phase, g.turn.step) = match phase {
            0 => (Phase::FirstMain, None),
            1 | 4 => (Phase::Combat, Some(Step::BeginCombat)),
            2 => (Phase::NextMain, None),
            5 => (Phase::Combat, Some(Step::DeclareAttackers)),
            6 => (Phase::Combat, Some(Step::DeclareBlockers)),
            _ => (Phase::Ending, Some(Step::End)),
        };
        for who in [p, q] {
            g.players[who.index()].life = life as i32;
        }
        let id = g.create_object_from_definition(&source, p, Zone::Battlefield);
        if state == 1 {
            g.set_summoning_sick(id);
        } else {
            g.remove_summoning_sickness(id);
        }
        if state == 2 {
            g.tap(id);
        }
        if counters > 0 {
            g.add_counters(
                id,
                ironsmith::object::CounterType::PlusOnePlusOne,
                counters as _,
            );
        }
        for _ in 0..4 {
            g.create_object_from_definition(&forest, p, Zone::Battlefield);
        }
        if other > 0 {
            let n = [0, 1, 2, 3, 5, 4, 4][other];
            let b = creature("Threat", (n, n)).mana_cost(mana(3));
            let unit = match other {
                5 => b.flying(),
                6 => b.deathtouch(),
                _ => b,
            }
            .build();
            let enemy = g.create_object_from_definition(&unit, q, Zone::Battlefield);
            g.remove_summoning_sickness(enemy);
            if matches!(phase, 5 | 6) {
                let mut c = ironsmith::CombatState::default();
                c.attackers.push(ironsmith::AttackerInfo {
                    creature: enemy,
                    target: AttackTarget::Player(p),
                });
                g.combat = Some(c);
            }
        }
        let act = LegalAction::ActivateAbility {
            source: id,
            ability_index: 1,
        };
        let ctx =
            PriorityContext::new(&g, p, vec![act.clone(), LegalAction::PassPriority]).unwrap();
        let mut m = Memory::new(7);
        let decision = priority(&g, &ctx, || 18, &mut m, &[]);
        let animate = boolean(&g, &BooleanContext::new(p, Some(id), ""), &mut m);
        let got = [
            usize::from(decision == Some(act)),
            usize::from(m.held.contains(&id)),
            usize::from(animate),
        ];
        if f[5..] != got {
            errors.push((line, got));
        }
        cases += 1;
    }
    assert_eq!(cases, 1008);
    assert!(
        errors.is_empty(),
        "{} differences {:?}",
        errors.len(),
        &errors[..errors.len().min(20)]
    );
}
