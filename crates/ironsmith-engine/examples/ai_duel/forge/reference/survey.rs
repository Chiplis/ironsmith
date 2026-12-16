// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;

#[test]
fn java_dig_multiple() {
    let cards = [
        "Reveal the top five cards of your library. You may put a creature card and/or an enchantment card from among them into your hand. Put the rest into your graveyard.",
        "Reveal the top four cards of your library. You may put a creature card and/or a land card from among them into your hand. Put the rest into your graveyard.",
        "Look at the top four cards of your library. You may reveal a creature card and/or a land card from among them and put the revealed cards into your hand. Put the rest on the bottom of your library in any order.",
    ];
    let spells = (0..6)
        .map(|i| {
            let kind = if i % 2 == 0 { "Sorcery" } else { "Instant" };
            compile(
                "Probe",
                &format!("Mana cost: {{1}}\nType: {kind}\n{}", cards[i / 2]),
            )
        })
        .collect::<Vec<_>>();
    let types = super::control_tests::cards();
    let mut cases = 0;
    let mut missed = [0; 12];
    let mut examples = vec![];
    for row in include_str!("survey.txt").lines() {
        cases += 1;
        let f = row.split_whitespace().collect::<Vec<_>>();
        let number = |i: usize| f[i].parse::<usize>().unwrap();
        let k = number(0);
        let (mut g, p, q, _) = setup();
        let mut ai = ForgeController::new(7);
        g.turn.turn_number = 7;
        let slot = k + if f.len() == 4 { 6 } else { 0 };
        let matched = if f.len() == 4 {
            let id = g.create_object_from_definition(&spells[k], p, Zone::Stack);
            let ids = f[1]
                .bytes()
                .map(|key| {
                    let def = &types[super::control_tests::card_index(key)];
                    g.create_object_from_definition(def, p, Zone::Library)
                })
                .collect::<Vec<_>>();
            let mut got = Vec::new();
            for kind in [
                CardType::Creature,
                if k < 2 {
                    CardType::Enchantment
                } else {
                    CardType::Land
                },
            ] {
                let options: Vec<_> = ids
                    .iter()
                    .copied()
                    .filter(|oid| !got.contains(oid))
                    .filter_map(|oid| {
                        let o = g.object(oid)?;
                        o.card_types
                            .contains(&kind)
                            .then(|| SelectableObject::new(oid, o.name.to_string()))
                    })
                    .collect();
                if options.is_empty() {
                    continue;
                }
                let c =
                    SelectObjectsContext::new(p, Some(id), "Choose a card", options, 0, Some(1));
                got.extend(ai.decide_objects(&g, &c));
            }
            let mut actual = got
                .iter()
                .map(|id| ids.iter().position(|x| x == id).unwrap())
                .collect::<Vec<_>>();
            let mut expected = f[2..]
                .iter()
                .filter_map(|v| v.parse::<usize>().ok())
                .collect::<Vec<_>>();
            actual.sort_unstable();
            expected.sort_unstable();
            actual == expected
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
            (ai.decide_priority(&g, &c) == cast(id)) as usize == number(5)
        };
        if !matched {
            if missed[slot] < 3 {
                examples.push(row.to_owned());
            }
            missed[slot] += 1;
        }
    }
    assert_eq!(cases, 1608);
    assert_eq!(missed, [0; 12], "{examples:?}");
}
