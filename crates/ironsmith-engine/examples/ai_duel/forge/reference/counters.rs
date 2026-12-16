// SPDX-License-Identifier: GPL-3.0-or-later
//! CounterAi on a stack of real spells. The text is compiled once per
//! effect and the generic cost is varied independently in both engines.
use super::*;
use ironsmith::{ManaCost, game_state::StackEntry};

#[test]
fn java_counter_decisions() {
    let mut spells = [
        "Draw two cards.",
        "Spell deals 2 damage to any target.",
        "Destroy target creature.",
        "Target creature gets +2/+2 until end of turn.",
        "Counter target spell.",
        "You gain 2 life.",
        "Return target creature to its owner's hand.",
    ]
    .map(|text| compile("Spell", &format!("Mana cost: {{2}}\nType: Instant\n{text}")));
    let answer = compile(
        "Response",
        "Mana cost: {2}\nType: Instant\nCounter target spell.",
    );
    let mut cases = 0;
    let mut failures = vec![];
    for line in include_str!("counters.txt").lines() {
        let fields: Vec<_> = line.split_whitespace().collect();
        let profile = match fields[0] {
            "Default" => Profile::Default,
            "Reckless" => Profile::Reckless,
            "Cautious" => Profile::Cautious,
            "Experimental" => Profile::Experimental,
            _ => panic!("{line}"),
        };
        let kind = fields[1].parse::<usize>().unwrap();
        let cost = fields[2].parse().unwrap();
        let seed = fields[3].parse().unwrap();
        let (mut g, p, q, _) = setup();
        g.turn.phase = Phase::NextMain;
        g.turn.active_player = q;
        g.turn.turn_number = 6;
        let mut ai = Agent::new([Seat::Forge(profile); 2], seed, false);
        let id = g.create_object_from_definition(&answer, p, Zone::Hand);
        if kind == 4 {
            let first = g.create_object_from_definition(&spells[0], p, Zone::Stack);
            g.stack.push(StackEntry::new(first, p));
        }
        spells[kind].card.mana_cost = Some(ManaCost::from_generic(cost));
        let spell = g.create_object_from_definition(&spells[kind], q, Zone::Stack);
        let mut entry = StackEntry::new(spell, q);
        match kind {
            1 => entry.targets.push(Target::Player(p)),
            2 | 3 | 6 => {
                let creature = creature("Probe", (2, 2)).mana_cost(mana(3)).build();
                let ally = g.create_object_from_definition(&creature, p, Zone::Battlefield);
                entry.targets.push(Target::Object(ally));
            }
            4 => entry
                .targets
                .push(Target::Object(g.stack.last().unwrap().object_id)),
            _ => {}
        }
        g.stack.push(entry);
        let ctx = PriorityContext::new(&g, p, vec![cast(id), LegalAction::PassPriority]).unwrap();
        let actual = ai.decide_priority(&g, &ctx) == cast(id);
        if actual != (fields[4] == "cast") {
            failures.push(line);
        }
        if actual {
            let legal = g
                .stack
                .iter()
                .map(|s| Target::Object(s.object_id))
                .collect();
            let targets =
                TargetsContext::new(p, id, "", vec![TargetRequirementContext::single("", legal)]);
            assert_eq!(
                ai.decide_targets(&g, &targets),
                [Target::Object(spell)],
                "{line}"
            );
        }
        cases += 1;
    }
    assert_eq!(cases, 560);
    assert!(
        failures.is_empty(),
        "{} differences, first {:?}",
        failures.len(),
        &failures[..failures.len().min(8)]
    );
}
