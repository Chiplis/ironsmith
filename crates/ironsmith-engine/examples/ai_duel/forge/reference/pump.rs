// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;
use crate::finishers::tests::land;

const SPELLS: [&str; 10] = [
    "Mana cost: {G}\nType: Instant\nTarget creature gets +3/+3 until end of turn.",
    "Mana cost: {G}\nType: Instant\nTarget creature gains flying until end of turn.",
    "Mana cost: {G}\nType: Instant\nTarget creature you control gets +1/+1 and gains hexproof until end of turn.",
    "Mana cost: {G}\nType: Instant\nTarget creature can't attack or block this turn.",
    "Mana cost: {G}\nType: Instant\nTarget creature can't block this turn.",
    "Mana cost: {G}\nType: Instant\nTarget creature gets -2/-2 until end of turn.",
    "Mana cost: {X}{G}\nType: Instant\nTarget creature gets +X/+X until end of turn.",
    "Mana cost: {3}\nType: Artifact\n{3}, {T}: Target creature gets +2/+0 for as long as Sword remains tapped.",
    "Mana cost: {G}\nType: Instant\nDetain target creature an opponent controls.",
    "Mana cost: {G}\nType: Instant\nYou gain life equal to the power of target creature.",
];

#[test]
fn java_targeted_pumps_and_curses() {
    let spells = SPELLS.map(|text| {
        compile(
            if text.contains("Artifact") {
                "Sword"
            } else {
                "Probe Spell"
            },
            text,
        )
    });
    let forest = land("Forest", ironsmith::Subtype::Forest);
    let boards: [&[(i32, u8)]; 5] = [&[], &[(2, 0)], &[(2, 1)], &[(2, 2)], &[(3, 0), (1, 1)]];
    let mut errors = [0; 10];
    let mut diff = vec![];
    let mut count = 0;
    for line in include_str!("pump.txt").lines() {
        let f: Vec<_> = line.split_whitespace().collect();
        let n = |i: usize| f[i].parse::<i64>().unwrap();
        let (spell, board, window, seed) = (n(1) as usize, n(2) as usize, n(3), n(4) as u64);
        let (mut g, p, q, _) = setup();
        g.turn.turn_number = 7;
        let own = window < 3 || window == 5;
        g.turn.active_player = if own { p } else { q };
        (g.turn.phase, g.turn.step) = match window {
            0 => (Phase::FirstMain, None),
            1 | 3 => (Phase::Combat, Some(Step::DeclareAttackers)),
            2 | 4 => (Phase::Combat, Some(Step::DeclareBlockers)),
            5 => (Phase::NextMain, None),
            _ => (Phase::Ending, Some(Step::End)),
        };
        for _ in 0..4 {
            g.create_object_from_definition(&forest, p, Zone::Battlefield);
        }
        let probe = creature("Probe", (2, 2)).mana_cost(mana(3)).build();
        let unit = g.create_object_from_definition(&probe, p, Zone::Battlefield);
        g.remove_summoning_sickness(unit);
        let mut all = vec![unit];
        for &(power, key) in boards[board] {
            let b = creature("Probe", (power, power)).mana_cost(mana(3));
            let def = match key {
                1 => b.flying(),
                2 => b.reach(),
                _ => b,
            }
            .build();
            let id = g.create_object_from_definition(&def, q, Zone::Battlefield);
            g.remove_summoning_sickness(id);
            all.push(id);
        }
        let theirs = all.get(1).copied();
        if (1..=4).contains(&window) {
            let mut c = ironsmith::CombatState::default();
            let attack = if own {
                Some((unit, q, theirs))
            } else {
                theirs.map(|t| (t, p, Some(unit)))
            };
            if let Some((attacker, defender, blocker)) = attack {
                c.attackers.push(ironsmith::AttackerInfo {
                    creature: attacker,
                    target: AttackTarget::Player(defender),
                });
                if matches!(window, 2 | 4)
                    && let Some(b) = blocker
                {
                    c.blockers.insert(attacker, vec![b]);
                    c.blocked_attackers.insert(attacker);
                }
            }
            g.combat = Some(c);
        }
        let sword = spell == 7;
        let id = g.create_object_from_definition(
            &spells[spell],
            p,
            if sword { Zone::Battlefield } else { Zone::Hand },
        );
        if sword {
            all.push(id);
        }
        let action = if sword {
            let abilities = g.current_abilities(id).unwrap();
            let ability_index = abilities
                .iter()
                .position(|a| matches!(a.kind, AbilityKind::Activated(_)))
                .expect("compiled pump ability");
            LegalAction::ActivateAbility {
                source: id,
                ability_index,
            }
        } else {
            cast(id)
        };
        let mut ai = ForgeController::new(seed);
        ai.set_seat(p, java_profile(f[0]), &[]);
        let ctx =
            PriorityContext::new(&g, p, vec![action.clone(), LegalAction::PassPriority]).unwrap();
        let mut got = (0, -1);
        if ai.decide_priority(&g, &ctx) == action {
            let legal: Vec<_> = all
                .iter()
                .filter(|&&t| {
                    g.object(t).is_some_and(|o| o.is_creature())
                        && match spell {
                            2 => g.controller_of(g.object(t).unwrap()) == p,
                            8 => g.controller_of(g.object(t).unwrap()) == q,
                            _ => true,
                        }
                })
                .rev()
                .map(|&t| Target::Object(t))
                .collect();
            let req = TargetRequirementContext::single("", legal);
            let c = TargetsContext::new(p, id, "", vec![req]);
            let answer = ai.decide_targets(&g, &c);
            got = (
                1,
                all.iter()
                    .position(|&t| answer.as_slice() == [Target::Object(t)])
                    .map_or(-2, |i| i as i64),
            );
        }
        if got != (n(5), n(6)) {
            if errors[spell] < 6 {
                diff.push(format!("{line} got {got:?}"));
            }
            errors[spell] += 1;
        }
        count += 1;
    }
    assert_eq!(count, 5600);
    assert_eq!(errors, [0; 10], "{diff:#?}");
}
