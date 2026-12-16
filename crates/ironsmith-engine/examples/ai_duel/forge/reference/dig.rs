// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;

#[test]
fn java_private_dig_timing_and_selection() {
    let cards = [
        "Look at the top two cards of your library. Put one of them into your hand and the other on the bottom of your library.",
        "Look at the top three cards of your library. Put one of them into your hand and the rest on the bottom of your library in any order.",
        "Look at the top four cards of your library. Put one of them into your hand and the rest into your graveyard.",
    ];
    let spells = (0..4)
        .map(|i| {
            let kind = if i % 2 == 0 { "Sorcery" } else { "Instant" };
            compile(
                "Probe",
                &format!("Mana cost: {{1}}\nType: {kind}\n{}", cards[i.min(2)]),
            )
        })
        .collect::<Vec<_>>();
    let types = super::control_tests::cards();
    let mut cases = 0;
    let mut missed = [0; 8];
    let mut examples = vec![];
    for row in include_str!("dig.txt").lines() {
        cases += 1;
        let f = row.split_whitespace().collect::<Vec<_>>();
        let number = |i: usize| f[i].parse::<usize>().unwrap();
        let k = number(0);
        let (mut g, p, q, _) = setup();
        let mut ai = ForgeController::new(7);
        g.turn.turn_number = 7;
        let mut slot = k;
        let got = if f.len() == 3 {
            slot += 4;
            let id = g.create_object_from_definition(&spells[k], p, Zone::Stack);
            let options: Vec<_> = f[1]
                .bytes()
                .map(|key| {
                    let def = &types[super::control_tests::card_index(key)];
                    let obj = g.create_object_from_definition(def, p, Zone::Library);
                    SelectableObject::new(obj, def.name())
                })
                .collect();
            let c = SelectObjectsContext::new(p, Some(id), "Choose a card", options, 1, Some(1));
            let choice = ai.decide_objects(&g, &c);
            c.candidates
                .iter()
                .position(|o| choice.as_slice() == [o.id])
                .unwrap()
        } else {
            for _ in 0..number(1) {
                g.create_object_from_definition(&types[1], p, Zone::Library);
            }
            for _ in 1..number(2) {
                g.create_object_from_definition(&types[1], p, Zone::Hand);
            }
            let id = g.create_object_from_definition(&spells[k], p, Zone::Hand);
            g.turn.active_player = if number(4) == 0 { p } else { q };
            (g.turn.phase, g.turn.step) = match number(3) {
                0 => (Phase::Beginning, Some(Step::Upkeep)),
                1 => (Phase::Beginning, Some(Step::Draw)),
                2 => (Phase::FirstMain, None),
                3 => (Phase::Combat, Some(Step::BeginCombat)),
                4 => (Phase::Combat, Some(Step::DeclareBlockers)),
                5 => (Phase::NextMain, None),
                _ => (Phase::Ending, Some(Step::End)),
            };
            let c = PriorityContext::new(&g, p, vec![cast(id), LegalAction::PassPriority]).unwrap();
            (ai.decide_priority(&g, &c) == cast(id)) as usize
        };
        if got != number(f.len() - 1) {
            if missed[slot] < 4 {
                examples.push(format!("{row} got {got}"));
            }
            missed[slot] += 1;
        }
    }
    assert_eq!(cases, 1057);
    assert_eq!(missed, [0; 8], "{examples:?}");
}
