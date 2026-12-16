// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;
use ironsmith::{
    ManaCost,
    costs::PaymentReason,
    mana_payment::{ManaPaymentRequest, ManaPaymentSourceKind},
};

#[test]
fn java_convoke_likely_blockers() {
    let mut missed = std::collections::BTreeMap::new();
    for line in include_str!("defend.txt").lines() {
        let f: Vec<_> = line.split_whitespace().collect();
        let [phase, n, power, size, kind, life] =
            std::array::from_fn(|i| f[i].parse::<i32>().unwrap());
        let (mut g, p, q, _) = setup();
        g.turn.active_player = if phase == 0 { p } else { q };
        g.turn.turn_number = 5;
        g.turn.phase = match phase {
            0 => Phase::NextMain,
            1 => Phase::FirstMain,
            _ => Phase::Combat,
        };
        g.players[p.index()].life = life;
        let mut army = Vec::new();
        for i in 0..n {
            let b = creature("Blocker", (size + i, size + i)).mana_cost(mana(3));
            let card = match kind {
                2 => b.deathtouch(),
                3 => b.first_strike(),
                _ => b,
            }
            .build();
            let id = g.create_object_from_definition(&card, p, Zone::Battlefield);
            g.remove_summoning_sickness(id);
            army.push(id);
        }
        let unit = creature("Attacker", (power, power)).mana_cost(mana(3));
        let unit = if kind == 1 { unit.flying() } else { unit }.build();
        let enemy = g.create_object_from_definition(&unit, q, Zone::Battlefield);
        g.remove_summoning_sickness(enemy);
        if phase >= 2 {
            g.turn.step = Some(if phase == 2 {
                Step::DeclareAttackers
            } else {
                Step::DeclareBlockers
            });
            let mut c = ironsmith::CombatState::default();
            c.attackers.push(ironsmith::AttackerInfo {
                creature: enemy,
                target: AttackTarget::Player(p),
            });
            g.combat = Some(c);
        }
        let id = g.create_object_from_definition(&unit, p, Zone::Hand);
        let req =
            ManaPaymentRequest::new(p, id, PaymentReason::CastSpell, ManaCost::from_generic(9));
        let helpers = payment::select(
            &g,
            &req,
            ManaPaymentSourceKind::Convoke,
            &mut Memory::new(7),
        );
        let actual = army
            .iter()
            .enumerate()
            .filter(|(_, id)| helpers.contains(id))
            .map(|(i, _)| i.to_string())
            .collect::<String>();
        if actual != f[6].trim_matches('-') {
            let count = missed.entry((phase, kind)).or_insert(0);
            *count += 1;
            if *count <= 2 {
                eprintln!("{line} got {actual}");
            }
        }
    }
    assert!(missed.is_empty(), "{missed:?}");
}
