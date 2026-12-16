// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;
use ironsmith::{ManaCost, game_state::StackEntry};

#[test]
fn java_copy_response_and_target() {
    let mut spells = [
        "Draw two cards.",
        "You gain 2 life.",
        "Imitation deals 2 damage to any target.",
        "Destroy target creature.",
        "Destroy all creatures.",
        "Copy target instant or sorcery spell. You may choose new targets for the copy.",
        "Return target creature to its owner's hand.",
    ]
    .map(|text| {
        compile(
            "Imitation",
            &format!("Mana cost: {{2}}\nType: Instant\n{text}"),
        )
    });
    let answer = spells[5].clone();
    let unit = creature("Foe", (3, 3)).mana_cost(mana(1)).build();
    let mut failures = Vec::new();
    let mut cases = 0;
    for line in include_str!("copy.txt").lines() {
        let f: Vec<_> = line.split_whitespace().collect();
        let profile = match f[0] {
            "Default" => Profile::Default,
            "Cautious" => Profile::Cautious,
            "Reckless" => Profile::Reckless,
            "Experimental" => Profile::Experimental,
            _ => panic!("{line}"),
        };
        let kind = f[2].parse::<usize>().unwrap();
        let (mut g, p, q, _) = setup();
        let controller = if f[1] == "0" { p } else { q };
        g.turn.phase = Phase::NextMain;
        g.turn.turn_number = 8;
        g.turn.active_player = controller;
        let mut ai = Agent::new([Seat::Forge(profile); 2], f[4].parse().unwrap(), false);
        let id = g.create_object_from_definition(&answer, p, Zone::Hand);
        let creature = g.create_object_from_definition(&unit, q, Zone::Battlefield);
        for _ in 0..20 {
            g.create_object_from_definition(&unit, p, Zone::Library);
        }
        spells[kind].card.mana_cost = Some(ManaCost::from_generic(f[3].parse().unwrap()));
        let spell = g.create_object_from_definition(&spells[kind], controller, Zone::Stack);
        let mut entry = StackEntry::new(spell, controller);
        match kind {
            2 => entry.targets.push(Target::Player(q)),
            3 | 6 => entry.targets.push(Target::Object(creature)),
            5 => {
                let draw = g.create_object_from_definition(&spells[0], p, Zone::Stack);
                g.stack.push(StackEntry::new(draw, p));
                entry.targets.push(Target::Object(draw));
            }
            _ => {}
        }
        g.stack.push(entry);
        let ctx = PriorityContext::new(&g, p, vec![cast(id), LegalAction::PassPriority]).unwrap();
        let play = ai.decide_priority(&g, &ctx) == cast(id);
        if play != (f[5] == "cast") {
            failures.push(line)
        }
        if play {
            let targets = TargetsContext::new(
                p,
                id,
                "",
                vec![TargetRequirementContext::single(
                    "",
                    vec![Target::Object(spell)],
                )],
            );
            assert_eq!(
                ai.decide_targets(&g, &targets),
                [Target::Object(spell)],
                "{line}"
            );
        }
        cases += 1;
    }
    assert_eq!(cases, 1680);
    assert!(
        failures.is_empty(),
        "{} mismatches starting with {:?}",
        failures.len(),
        failures.iter().take(8).collect::<Vec<_>>()
    );
}
