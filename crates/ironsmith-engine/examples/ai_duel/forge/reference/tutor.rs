// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;
use crate::finishers::tests::land;
#[test]
fn java_intuition_cast_and_drawback() {
    let divvy = compile(
        "Divide",
        "Mana cost: {2}{U}\nType: Instant\nSearch your library for three cards and reveal them. Target opponent chooses one. Put that card into your hand and the rest into your graveyard. Then shuffle.",
    );
    let island = land("Island", ironsmith::Subtype::Island);
    let cards = (1..=6)
        .map(|i| {
            creature(&format!("Unit{i}"), (i, i))
                .mana_cost(mana(i as _))
                .build()
        })
        .collect::<Vec<_>>();
    let mut cases = 0;
    for line in include_str!("tutor.txt").lines() {
        cases += 1;
        let f: Vec<_> = line.split_whitespace().collect();
        let (mut g, p, q, mut agent) = setup();
        g.turn.active_player = if f[2] == "0" { p } else { q };
        g.turn.turn_number = 8;
        (g.turn.phase, g.turn.step) = match f[3] {
            "UPKEEP" => (Phase::Beginning, Some(Step::Upkeep)),
            "MAIN1" => (Phase::FirstMain, None),
            "COMBAT_BEGIN" => (Phase::Combat, Some(Step::BeginCombat)),
            "MAIN2" => (Phase::NextMain, None),
            "END_OF_TURN" => (Phase::Ending, Some(Step::End)),
            _ => panic!("{line}"),
        };
        for _ in 0..4 {
            g.create_object_from_definition(&island, p, Zone::Battlefield);
        }
        for (zone, pattern) in [(Zone::Hand, f[1]), (Zone::Library, f[0])] {
            for b in pattern.bytes().filter(|&b| b != b'-') {
                g.create_object_from_definition(&cards[(b - b'1') as usize], p, zone);
            }
        }
        let id = g.create_object_from_definition(&divvy, p, Zone::Hand);
        let ctx = PriorityContext::new(&g, p, vec![cast(id), LegalAction::PassPriority]).unwrap();
        assert_eq!(
            agent.decide_priority(&g, &ctx) == cast(id),
            f[4] == "1",
            "{line}"
        );
    }
    assert_eq!(cases, 100);
}
