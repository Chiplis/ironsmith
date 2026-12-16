// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;
use crate::finishers::tests::land;

#[test]
fn java_gate_activation_and_search() {
    let maze = compile(
        "Crossroads",
        "Type: Land\n{T}: Add {C}.\n{3}, {T}, Return this land to its owner's hand: Search your library for a Gate card, put it onto the battlefield, then shuffle. If you control ten or more Gates with different names, you win the game.",
    );
    let gates = ["Gate0", "Gate1", "Gate2"].map(|name| land(name, ironsmith::Subtype::Gate));
    let filler = creature("Filler", (1, 1)).build();
    let mut cases = 0;
    for line in include_str!("gate.txt").lines() {
        let (state, expected) = line.rsplit_once(' ').unwrap();
        let v: Vec<usize> = state
            .split_whitespace()
            .map(|s| s.parse().unwrap())
            .collect();
        let mut g = GameState::new(
            vec!["A".into(), "B".into(), "C".into()][..v[0]].to_vec(),
            20,
        );
        let p = PlayerId::from_index(0);
        g.turn.active_player = PlayerId::from_index(v[3] as u8);
        g.turn.turn_number = 8;
        g.turn.phase = if v[4] == 0 {
            Phase::NextMain
        } else {
            Phase::Ending
        };
        g.turn.step = (v[4] == 1).then_some(Step::End);
        let source = g.create_object_from_definition(&maze, p, Zone::Battlefield);
        let mut deck = vec![maze.clone(), filler.clone()];
        let mut candidates = Vec::new();
        for (n, gate) in gates.iter().enumerate() {
            if v[2] & (1 << n) != 0 {
                g.create_object_from_definition(gate, p, Zone::Battlefield);
                deck.push(gate.clone());
            }
            if n < v[1] {
                let id = g.create_object_from_definition(gate, p, Zone::Library);
                candidates.push(SelectableObject::new(id, gate.name()));
                deck.push(gate.clone());
            }
        }
        g.create_object_from_definition(&filler, p, Zone::Library);
        let mut ai = ForgeController::new(7);
        ai.set_seat(p, Profile::Default, &deck);
        let act = LegalAction::ActivateAbility {
            source,
            ability_index: 1,
        };
        let ctx =
            PriorityContext::new(&g, p, vec![act.clone(), LegalAction::PassPriority]).unwrap();
        if ai.decide_priority(&g, &ctx) == act {
            let mut c =
                SelectObjectsContext::new(p, Some(source), "Search", candidates, 0, Some(1));
            c.private_search = true;
            let selection = ai.decide_objects(&g, &c);
            assert_eq!(selection.len(), 1, "{line}");
            assert_eq!(
                g.object(selection[0]).unwrap().name.as_str(),
                expected,
                "{line}"
            );
        } else {
            assert_eq!(expected, "pass", "{line}");
        }
        cases += 1;
    }
    assert_eq!(cases, 320);
}
