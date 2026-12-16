// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;

#[test]
fn java_token_timing_and_probability() {
    let mut definitions = std::collections::HashMap::new();
    let mut cases = 0;
    let mut errors = Vec::new();
    for line in include_str!("token.txt").lines() {
        let fields: Vec<_> = line.split_whitespace().collect();
        let profile = match fields[0] {
            "Default" => Profile::Default,
            "Cautious" => Profile::Cautious,
            "Reckless" => Profile::Reckless,
            "Experimental" => Profile::Experimental,
            _ => panic!("{line}"),
        };
        let (mut g, p, q, _) = setup();
        let mut ai = Agent::new([Seat::Forge(profile); 2], fields[4].parse().unwrap(), false);
        let kind = fields[1].parse::<usize>().unwrap();
        let haste = fields[2] == "1";
        let phase = fields[3].parse::<usize>().unwrap();
        g.turn.active_player = if phase < 2 { p } else { q };
        g.turn.turn_number = 7;
        (g.turn.phase, g.turn.step) = match phase {
            0 | 2 => (Phase::FirstMain, None),
            1 | 4 => (Phase::NextMain, None),
            3 => (Phase::Combat, Some(Step::BeginCombat)),
            5 => (Phase::Ending, Some(Step::End)),
            _ => unreachable!(),
        };
        let source = definitions.entry((kind, haste)).or_insert_with(|| {
            let label = ["Sorcery", "Instant", "Artifact"][kind];
            let ability = if kind == 2 { "{2}: " } else { "" };
            let creature = if haste {
                "Elemental creature token with haste"
            } else {
                "Goblin creature token"
            };
            compile(
                "Generator",
                &format!("Mana cost: {{2}}\nType: {label}\n{ability}Create a 1/1 red {creature}."),
            )
        });
        let action = if kind == 2 {
            LegalAction::ActivateAbility {
                source: g.create_object_from_definition(source, p, Zone::Battlefield),
                ability_index: 0,
            }
        } else {
            cast(g.create_object_from_definition(source, p, Zone::Hand))
        };
        let ctx =
            PriorityContext::new(&g, p, vec![action.clone(), LegalAction::PassPriority]).unwrap();
        if (ai.decide_priority(&g, &ctx) == action) != (fields[5] == "cast") {
            errors.push(line);
        }
        cases += 1;
    }
    assert_eq!(cases, 784);
    assert!(
        errors.is_empty(),
        "{} mismatches starting with {:?}",
        errors.len(),
        errors.iter().take(12).collect::<Vec<_>>()
    );
}
