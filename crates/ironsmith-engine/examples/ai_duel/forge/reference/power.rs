// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;
#[test]
fn java_power_sweeper_and_target() {
    let threshold = compile(
        "Threshold",
        "Mana cost: {4}{W}\nType: Sorcery\nDestroy all creatures with power greater than target creature's power.",
    );
    let mut cases = 0;
    for line in include_str!("power.txt").lines() {
        let (state, expected) = line.rsplit_once(' ').unwrap();
        let (p, q, r) = (
            PlayerId::from_index(0),
            PlayerId::from_index(1),
            PlayerId::from_index(2),
        );
        let mut g = GameState::new(vec!["A".into(), "B".into(), "C".into()], 20);
        g.turn.active_player = p;
        g.turn.phase = Phase::NextMain;
        g.turn.step = None;
        g.turn.turn_number = 5;
        let mut ai = ForgeController::new(7);
        let mut menu = Vec::new();
        for (size, (who, name)) in
            state
                .split_whitespace()
                .zip([(p, "First"), (p, "Second"), (q, "Other"), (r, "Last")])
        {
            let size = size.parse::<i32>().unwrap();
            if size > 0 {
                let def = creature(name, (size, size)).mana_cost(mana(1)).build();
                menu.push(Target::Object(g.create_object_from_definition(
                    &def,
                    who,
                    Zone::Battlefield,
                )));
            }
        }
        let id = g.create_object_from_definition(&threshold, p, Zone::Hand);
        let ctx = PriorityContext::new(&g, p, vec![cast(id), LegalAction::PassPriority]).unwrap();
        if ai.decide_priority(&g, &ctx) == cast(id) {
            let c =
                TargetsContext::new(p, id, "", vec![TargetRequirementContext::single("", menu)]);
            let result = ai.decide_targets(&g, &c);
            let [Target::Object(choice)] = result.as_slice() else {
                panic!("bad target at {line}")
            };
            assert_eq!(g.object(*choice).unwrap().name.as_str(), expected, "{line}");
        } else {
            assert_eq!(expected, "pass", "{line}");
        }
        cases += 1;
    }
    assert_eq!(cases, 560);
}
