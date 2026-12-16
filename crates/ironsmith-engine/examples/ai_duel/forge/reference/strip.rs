// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;

#[test]
fn java_land_exchange_timing_and_targets() {
    let basics = ["Plains", "Island", "Swamp", "Mountain", "Forest"]
        .map(|name| compile(name, &format!("Type: Basic Land — {name}")));
    let nonbasic = compile("Special", "Type: Land\n{T}: Add {C}.");
    let mine = compile(
        "Exchange",
        "Type: Land\n{T}: Add {C}.\n{T}, Sacrifice this land: Destroy target land.",
    );
    let replace = compile(
        "Refund",
        "Type: Land\n{T}: Add {C}.\n{T}, Sacrifice this land: Destroy target land. Its controller may search their library for a basic land card, put it onto the battlefield. Then that player shuffles.",
    );
    let mut cases = 0;
    let mut errors = vec![];
    for line in include_str!("strip.txt").lines() {
        let f: Vec<_> = line.split_whitespace().collect();
        let profile = match f[0] {
            "Default" => Profile::Default,
            "Cautious" => Profile::Cautious,
            "Reckless" => Profile::Reckless,
            "Experimental" => Profile::Experimental,
            _ => panic!("{line}"),
        };
        let (mut g, p, q, mut ai) = setup_profile(profile);
        let phase = f[5].parse::<usize>().unwrap();
        g.turn.turn_number = 8;
        g.turn.phase = if phase >= 2 {
            Phase::Ending
        } else {
            Phase::NextMain
        };
        g.turn.step = (phase >= 2).then_some(Step::End);
        g.turn.active_player = if phase == 0 { p } else { q };
        g.players[q.index()].lands_played_this_turn = u32::from(phase == 3);
        let source = g.create_object_from_definition(
            if f[1] == "GhostQuarter" {
                &replace
            } else {
                &mine
            },
            p,
            Zone::Battlefield,
        );
        for _ in 1..f[2].parse().unwrap() {
            g.create_object_from_definition(&basics[4], p, Zone::Battlefield);
        }
        if f[3] == "1" {
            g.create_object_from_definition(&basics[4], p, Zone::Hand);
        }
        let mut legal = vec![];
        for x in f[4].bytes() {
            let card = if x == b'x' {
                &nonbasic
            } else {
                &basics[usize::from(x - b'0')]
            };
            legal.push(Target::Object(g.create_object_from_definition(
                card,
                q,
                Zone::Battlefield,
            )));
        }
        let ability = LegalAction::ActivateAbility {
            source,
            ability_index: 1,
        };
        let ctx =
            PriorityContext::new(&g, p, vec![ability.clone(), LegalAction::PassPriority]).unwrap();
        let actual = if ai.decide_priority(&g, &ctx) == ability {
            let req = TargetRequirementContext::single("", legal);
            let target = ai.decide_targets(&g, &TargetsContext::new(p, source, "", vec![req]));
            match target.as_slice() {
                [Target::Object(id)] => g.object(*id).unwrap().name.as_str(),
                _ => panic!("{line}"),
            }
        } else {
            "CantPlayAi"
        };
        if actual != f[6] {
            errors.push((line, actual.to_owned()));
        }
        cases += 1;
    }
    assert_eq!(cases, 3200);
    assert!(
        errors.is_empty(),
        "{} mismatches starting with {:?}",
        errors.len(),
        errors.iter().take(10).collect::<Vec<_>>()
    );
}
