// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;
#[test]
fn java_fight_targets_and_trades() {
    let spells = [
        compile(
            "Fight",
            "Mana cost: {1}\nType: Sorcery\nTarget creature you control fights target creature you don't control.",
        ),
        compile(
            "Grow",
            "Mana cost: {1}\nType: Sorcery\nPut a +1/+1 counter on target creature you control. Then that creature fights target creature you don't control.",
        ),
        compile(
            "Bite",
            "Mana cost: {1}\nType: Sorcery\nTarget creature you control deals damage equal to its power to target creature you don't control.",
        ),
    ];
    let creatures = fighters();
    let mut errors = vec![];
    let mut cases = 0;
    for line in include_str!("fight.txt").lines() {
        cases += 1;
        let f: Vec<_> = line.split_whitespace().collect();
        let mode = f[0].parse::<usize>().unwrap();
        let (mut g, p, q, _) = setup();
        g.turn.phase = Phase::NextMain;
        g.turn.turn_number = 8;
        let mut army = |who, pattern: &str| {
            pattern
                .bytes()
                .filter(|&b| b != b'-')
                .map(|ch| {
                    let card = &creatures[b"12345DITV".iter().position(|&v| v == ch).unwrap()];
                    g.create_object_from_definition(card, who, Zone::Battlefield)
                })
                .collect::<Vec<_>>()
        };
        let mine = army(p, f[1]);
        let theirs = army(q, f[2]);
        let id = g.create_object_from_definition(&spells[mode], p, Zone::Hand);
        let mut ai = ForgeController::new(f[3].parse().unwrap());
        let ctx = PriorityContext::new(&g, p, vec![cast(id), LegalAction::PassPriority]).unwrap();
        let got = if ai.decide_priority(&g, &ctx) == cast(id) {
            let program = g.object(id).unwrap().spell_effect.as_ref().unwrap();
            let requirements =
                ironsmith::game_loop::extract_target_requirements_from_program_with_modes(
                    &g,
                    program,
                    p,
                    Some(id),
                    None,
                );
            let swapped = requirements.first().is_some_and(|req| {
                theirs
                    .iter()
                    .any(|&id| req.legal_targets.contains(&Target::Object(id)))
            });
            let targets = requirements
                .into_iter()
                .map(|req| TargetRequirementContext::single("", req.legal_targets))
                .collect();
            let c = TargetsContext::new(p, id, "", targets);
            let mut result = ai.decide_targets(&g, &c);
            if swapped {
                result.reverse();
            }
            match result.as_slice() {
                [Target::Object(x), Target::Object(y)] => (
                    mine.iter().position(|v| v == x).unwrap() as i32,
                    theirs.iter().position(|v| v == y).unwrap() as i32,
                ),
                _ => (-2, -2),
            }
        } else {
            (-1, -1)
        };
        let expected = (f[4].parse::<i32>().unwrap(), f[5].parse::<i32>().unwrap());
        if got != expected {
            errors.push(format!("{line} got {got:?}"));
        }
    }
    assert_eq!(cases, 2304);
    assert!(
        errors.is_empty(),
        "{} differences {:?}",
        errors.len(),
        &errors[..errors.len().min(15)]
    );
}

pub(super) fn fighters() -> Vec<ironsmith::cards::CardDefinition> {
    let mut creatures = vec![];
    for i in 1..=5 {
        let b = creature(&format!("Unit{i}"), (i, i)).mana_cost(mana(i as _));
        creatures.push(if i == 3 { b.haste() } else { b }.build());
    }
    for (k, mv, stat) in [
        ("Deathtouch", 2, "1/1"),
        ("Indestructible", 2, "2/2"),
        ("Double strike", 2, "2/1"),
        ("Vigilance", 1, "5/1"),
    ] {
        creatures.push(compile(
            &format!("Test {k}"),
            &format!("Mana cost: {{{mv}}}\nType: Creature\nPower/Toughness: {stat}\n{k}"),
        ));
    }
    creatures
}
