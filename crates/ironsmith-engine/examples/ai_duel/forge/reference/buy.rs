// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;
use crate::finishers::tests::land;

#[test]
fn java_buyback_and_kicker() {
    let mut definitions = std::collections::HashMap::new();
    let forest = land("Forest", ironsmith::Subtype::Forest);
    let mut cases = 0;
    let mut errors = Vec::new();
    for line in include_str!("buy.txt").lines() {
        let fields: Vec<_> = line.split_whitespace().collect();
        let profile = match fields[0] {
            "Default" => Profile::Default,
            "Reckless" => Profile::Reckless,
            "Cautious" => Profile::Cautious,
            "Experimental" => Profile::Experimental,
            _ => panic!("{line}"),
        };
        let (mut g, p, _, mut ai) = setup_profile(profile);
        g.turn.turn_number = 8;
        g.turn.phase = Phase::NextMain;
        let [tapped, mana, base, extra, copies] =
            [2, 3, 4, 5, 6].map(|i| fields[i].parse::<usize>().unwrap());
        let keyword = fields[1];
        let card = definitions
            .entry((keyword, base, extra))
            .or_insert_with(|| {
                compile(
                    "Recurrence",
                    &format!(
                        "Mana cost: {{{base}}}\nType: Sorcery\n{keyword} {{{extra}}}\nDraw a card."
                    ),
                )
            });
        for n in 0..tapped + mana {
            let land = g.create_object_from_definition(&forest, p, Zone::Battlefield);
            if n < tapped {
                g.tap(land)
            }
        }
        for _ in 0..15 {
            g.create_object_from_definition(&forest, p, Zone::Library);
        }
        for _ in 1..copies {
            g.create_object_from_definition(card, p, Zone::Hand);
        }
        let id = g.create_object_from_definition(card, p, Zone::Hand);
        let ctx = PriorityContext::new(&g, p, vec![cast(id), LegalAction::PassPriority]).unwrap();
        let action = if ai.decide_priority(&g, &ctx) != cast(id) {
            "pass"
        } else {
            let mut opt = SelectableOption::new(0, keyword);
            opt.legal = mana >= base + extra;
            let menu = SelectOptionsContext::new(
                p,
                Some(id),
                "Choose optional costs for Recurrence",
                vec![opt],
                0,
                1,
            );
            if ai.decide_options(&g, &menu) == vec![0] {
                "pay"
            } else {
                "cast"
            }
        };
        if action != fields[7] {
            errors.push((line, action))
        }
        cases += 1;
    }
    assert_eq!(cases, 1600);
    assert!(
        errors.is_empty(),
        "{} mismatches starting with {:?}",
        errors.len(),
        errors.iter().take(8).collect::<Vec<_>>()
    );
}
