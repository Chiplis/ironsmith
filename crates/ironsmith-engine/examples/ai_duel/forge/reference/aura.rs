// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;
use ironsmith::game_state::StackEntry;

#[test]
fn java_flash_aura_timing() {
    let aura = compile(
        "Gift",
        "Mana cost: {1}{G}\nType: Enchantment — Aura\nFlash\nEnchant creature\nEnchanted creature gets +2/+2.",
    );
    let unit = creature("Unit", (2, 2)).mana_cost(mana(2)).build();
    let burns = [2, 4].map(|amount| {
        compile(
            "Threat",
            &format!(
                "Mana cost: {{R}}\nType: Instant\nThreat deals {amount} damage to target creature."
            ),
        )
    });
    let rows = include_str!("aura.txt").lines().collect::<Vec<_>>();
    assert_eq!(rows.len(), 560);
    let mut errors = vec![];
    for cases in rows.chunks_exact(10) {
        let key: Vec<_> = cases[0].split_whitespace().collect();
        let profile = match key[0] {
            "Default" => Profile::Default,
            "Cautious" => Profile::Cautious,
            "Reckless" => Profile::Reckless,
            "Experimental" => Profile::Experimental,
            _ => unreachable!(),
        };
        let (mut g, p, q, _) = setup();
        let phase = key[1].parse::<usize>().unwrap();
        let own = phase < 2 || (4..10).contains(&phase);
        g.turn.active_player = if own { p } else { q };
        g.turn.turn_number = 7;
        (g.turn.phase, g.turn.step) = match phase {
            1 => (Phase::NextMain, None),
            3 => (Phase::Ending, Some(Step::End)),
            4 => (Phase::Combat, Some(Step::DeclareAttackers)),
            5..=10 => (Phase::Combat, Some(Step::DeclareBlockers)),
            _ => (Phase::FirstMain, None),
        };
        let source = g.create_object_from_definition(&aura, p, Zone::Hand);
        let us = g.create_object_from_definition(&unit, p, Zone::Battlefield);
        let n = match phase {
            7 => 4,
            8 => 5,
            _ => 1,
        };
        let foe = creature("Foe", (n, n)).mana_cost(mana(n as _));
        let foe = if phase == 9 { foe.deathtouch() } else { foe }.build();
        let them = g.create_object_from_definition(&foe, q, Zone::Battlefield);
        if (4..=10).contains(&phase) {
            let mut combat = ironsmith::CombatState::default();
            let (attacker, blocker, target) = if own { (us, them, q) } else { (them, us, p) };
            combat.attackers.push(ironsmith::AttackerInfo {
                creature: attacker,
                target: AttackTarget::Player(target),
            });
            if phase >= 6 {
                combat.blockers.insert(attacker, vec![blocker]);
                combat.blocked_attackers.insert(attacker);
            }
            g.combat = Some(combat);
        }
        if phase >= 11 {
            let id =
                g.create_object_from_definition(&burns[usize::from(phase == 12)], q, Zone::Stack);
            let mut entry = StackEntry::new(id, q);
            entry
                .targets
                .push(Target::Object(if phase == 13 { them } else { us }));
            g.stack.push(entry);
        }
        for &line in cases {
            let f: Vec<_> = line.split_whitespace().collect();
            assert_eq!(&f[..2], &key[..2]);
            let mut ai = ForgeController::new(f[2].parse().unwrap());
            ai.set_seat(p, profile, &[]);
            let ctx =
                PriorityContext::new(&g, p, vec![cast(source), LegalAction::PassPriority]).unwrap();
            let cast_now = ai.decide_priority(&g, &ctx) == cast(source);
            if cast_now != (f[3] == "cast") {
                errors.push(line);
            }
            if cast_now {
                let prompt = TargetsContext::new(
                    p,
                    source,
                    "",
                    vec![TargetRequirementContext::single(
                        "",
                        vec![Target::Object(them), Target::Object(us)],
                    )],
                );
                assert_eq!(
                    ai.decide_targets(&g, &prompt),
                    vec![Target::Object(us)],
                    "{line}"
                );
            }
        }
    }
    assert!(
        errors.is_empty(),
        "{} differences, first {:?}",
        errors.len(),
        &errors[..errors.len().min(13)]
    );
}
