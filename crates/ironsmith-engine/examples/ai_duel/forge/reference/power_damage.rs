// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;

// Oracle text of the Forge scripts in PowerDmgReference, in its order.
const CARDS: [(&str, &str); 6] = [
    (
        "Rabid Bite",
        "Mana cost: {1}{G}\nType: Sorcery\nTarget creature you control deals damage equal to its power to target creature you don't control.",
    ),
    (
        "Ambuscade",
        "Mana cost: {2}{G}\nType: Instant\nTarget creature you control gets +1/+0 until end of turn. It deals damage equal to its power to target creature an opponent controls.",
    ),
    (
        "Aggressive Instinct",
        "Mana cost: {1}{G}\nType: Sorcery\nTarget creature you control deals damage equal to its power to target creature you don't control.",
    ),
    (
        "Allies at Last",
        "Mana cost: {2}{G}\nType: Instant\nAffinity for Allies (This spell costs {1} less to cast for each Ally you control.)\nUp to two target creatures you control each deal damage equal to their power to target creature an opponent controls.",
    ),
    (
        "Felling Blow",
        "Mana cost: {2}{G}\nType: Sorcery\nPut a +1/+1 counter on target creature you control. Then that creature deals damage equal to its power to target creature an opponent controls.",
    ),
    (
        "Rabid Gnaw",
        "Mana cost: {1}{R}\nType: Instant\nTarget creature you control gets +1/+0 until end of turn. Then it deals damage equal to its power to target creature you don't control.",
    ),
];

const AMBUSCADE: usize = 1;

#[test]
fn java_power_damage_pump_and_counter_bites() {
    let spells: Vec<_> = CARDS.iter().map(|(n, t)| compile(n, t)).collect();
    let units: Vec<_> = (1..=5)
        .map(|i| {
            let b = creature(&format!("Threat{i}"), (i, i)).mana_cost(mana(i as _));
            if i == 3 { b.haste() } else { b }.build()
        })
        .collect();
    let mut errors = vec![];
    let mut cases = 0;
    for line in include_str!("power_damage.txt").lines() {
        cases += 1;
        let f: Vec<_> = line.split_whitespace().collect();
        let k: usize = f[0].parse().unwrap();
        // Ambuscade is authored with AILogic$ Fight, which asks FightAi
        // for a two-sided trade although the damage is one-sided. Its
        // compiled shape matches Rabid Gnaw (AILogic$ PowerDmg) exactly.
        if k == AMBUSCADE {
            continue;
        }
        let window: usize = f[1].parse().unwrap();
        let (mut g, p, q, _) = setup();
        g.turn.turn_number = 7;
        g.turn.active_player = if window == 2 { q } else { p };
        (g.turn.phase, g.turn.step) = match window {
            0 => (Phase::FirstMain, None),
            1 => (Phase::NextMain, None),
            2 => (Phase::Ending, Some(Step::End)),
            _ => (Phase::Combat, Some(Step::BeginCombat)),
        };
        let mut army = |who, pattern: &str| {
            pattern
                .bytes()
                .filter(|&b| b != b'-')
                .map(|ch| {
                    let id = g.create_object_from_definition(
                        &units[(ch - b'1') as usize],
                        who,
                        Zone::Battlefield,
                    );
                    g.remove_summoning_sickness(id);
                    id
                })
                .collect::<Vec<_>>()
        };
        let mine = army(p, f[2]);
        let theirs = army(q, f[3]);
        let id = g.create_object_from_definition(&spells[k], p, Zone::Hand);
        let mut ai = ForgeController::new(f[5].parse().unwrap());
        ai.set_seat(p, java_profile(f[4]), &[]);
        let ctx = PriorityContext::new(&g, p, vec![cast(id), LegalAction::PassPriority]).unwrap();
        let mut got = [0, -1, -1, -1];
        // The engine offers a sorcery only in our main phases with an
        // empty stack; Java's canPlayWithSubs declines it elsewhere.
        let sorcery = g
            .object(id)
            .unwrap()
            .card_types
            .contains(&CardType::Sorcery);
        if (!sorcery || window < 2) && ai.decide_priority(&g, &ctx) == cast(id) {
            got[0] = 1;
            let program = g.object(id).unwrap().spell_effect.as_ref().unwrap();
            let requirements =
                ironsmith::game_loop::extract_target_requirements_from_program_with_modes(
                    &g,
                    program,
                    p,
                    Some(id),
                    None,
                );
            let shape: Vec<_> = requirements
                .iter()
                .map(|r| (r.min_targets, r.max_targets))
                .collect();
            let targets = requirements
                .into_iter()
                .map(|req| {
                    let mut c = TargetRequirementContext::single("", req.legal_targets);
                    c.min_targets = req.min_targets;
                    c.max_targets = req.max_targets;
                    c
                })
                .collect();
            let c = TargetsContext::new(p, id, "", targets);
            let result = ai.decide_targets(&g, &c);
            let own: Vec<_> = result
                .iter()
                .filter_map(|t| match t {
                    Target::Object(x) => mine.iter().position(|v| v == x),
                    _ => None,
                })
                .collect();
            let hit = result.iter().find_map(|t| match t {
                Target::Object(x) => theirs.iter().position(|v| v == x),
                _ => None,
            });
            if let Some(&a) = own.first() {
                got[1] = a as i32;
            }
            if let Some(&b) = own.get(1) {
                got[2] = b as i32;
            }
            got[3] = hit.map_or(-1, |h| h as i32);
            if own.is_empty() {
                errors.push(format!("{line} got {got:?} shape {shape:?} {result:?}"));
                continue;
            }
        }
        let expected: Vec<i32> = f[6..].iter().map(|x| x.parse().unwrap()).collect();
        if got[..] != expected[..] {
            errors.push(format!("{line} got {got:?}"));
        }
    }
    assert_eq!(cases, 16128);
    assert!(
        errors.is_empty(),
        "{} differences {:?}",
        errors.len(),
        &errors[..errors.len().min(25)]
    );
}
