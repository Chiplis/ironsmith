// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;
#[test]
fn java_scarab_god_graveyard_targets() {
    let source = compile(
        "Revenant",
        "Type: Creature\nPower/Toughness: 5/5\n{2}{U}{B}: Exile target creature card from a graveyard. Create a token that's a copy of it, except it's a 4/4 black Zombie.",
    );
    let mut cards = vec![];
    for n in 1..=5 {
        let b = creature(&format!("Threat{n}"), (n, n)).mana_cost(mana(n as _));
        cards.push(if n == 3 { b.haste() } else { b }.build());
    }
    for i in 6..=7 {
        cards.push(compile(&format!("Relic{i}"), "Type: Artifact"));
    }
    let mut cases = 0;
    let mut errors = vec![];
    for line in include_str!("scarab.txt").lines() {
        cases += 1;
        let f: Vec<_> = line.split_whitespace().collect();
        let mut g = GameState::new(["A", "B", "C", "D"].map(String::from).to_vec(), 20);
        let seats = [0, 1, 2, 3].map(PlayerId::from_index);
        let p = seats[f[1].parse::<usize>().unwrap()];
        if f[0] == "1" {
            g.enable_team_vs_team(vec![seats[..2].to_vec(), seats[2..].to_vec()])
                .unwrap();
        }
        g.turn.turn_number = 8;
        g.turn.active_player = seats[(p.index() + 3) % 4];
        g.turn.phase = Phase::Ending;
        g.turn.step = Some(Step::End);
        let id = g.create_object_from_definition(&source, p, Zone::Battlefield);
        let mut all = Vec::new();
        for (i, pattern) in [f[2], f[3], f[4], "6"].iter().enumerate() {
            for ch in pattern.bytes().filter(|&b| b != b'-') {
                let owner = seats[(p.index() + i) % 4];
                let grave = g.create_object_from_definition(
                    &cards[(ch - b'1') as usize],
                    owner,
                    Zone::Graveyard,
                );
                all.push(grave);
            }
        }
        let mut ai = ForgeController::new(7);
        let act = LegalAction::ActivateAbility {
            source: id,
            ability_index: 0,
        };
        let ctx =
            PriorityContext::new(&g, p, vec![act.clone(), LegalAction::PassPriority]).unwrap();
        let got = if ai.decide_priority(&g, &ctx) == act {
            let valid = all
                .iter()
                .rev()
                .copied()
                .filter(|&obj| g.object(obj).unwrap().is_creature())
                .map(Target::Object)
                .collect();
            let prompt =
                TargetsContext::new(p, id, "", vec![TargetRequirementContext::single("", valid)]);
            match ai.decide_targets(&g, &prompt).as_slice() {
                [Target::Object(obj)] => all.iter().position(|v| v == obj).unwrap() as i32,
                other => panic!("{line} {other:?}"),
            }
        } else {
            -1
        };
        if got != f[5].parse::<i32>().unwrap() {
            errors.push(format!("{line} got {got}"));
        }
    }
    assert_eq!(cases, 3200);
    assert!(
        errors.is_empty(),
        "{} mismatches {:?}",
        errors.len(),
        &errors[..errors.len().min(10)]
    );
}
