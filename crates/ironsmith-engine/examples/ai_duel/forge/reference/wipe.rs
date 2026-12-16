// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;

#[test]
fn java_zone_change_thresholds() {
    let mut spells = Vec::new();
    for what in ["creatures", "artifacts", "nonland permanents", "permanents"] {
        for line in [
            format!("Return all {what} to their owners' hands."),
            format!("Exile all {what}."),
        ] {
            spells.push(compile(
                "Wave",
                &format!("Mana cost: {{3}}\nType: Sorcery\n{line}"),
            ));
        }
    }
    let forest = crate::finishers::tests::land("Forest", ironsmith::Subtype::Forest);
    let unit = creature("Probe", (3, 3)).mana_cost(mana(3)).build();
    let artifacts =
        [1, 3, 5].map(|n| compile("Relic", &format!("Mana cost: {{{n}}}\nType: Artifact")));
    let mut count = 0;
    let mut errors = vec![];
    for line in include_str!("wipe.txt").lines() {
        let f: Vec<_> = line.split_whitespace().collect();
        let profile = match f[0] {
            "Default" => Profile::Default,
            "Cautious" => Profile::Cautious,
            "Reckless" => Profile::Reckless,
            "Experimental" => Profile::Experimental,
            _ => panic!(),
        };
        let (mut view, p, q, _) = setup();
        view.turn.turn_number = 7;
        view.turn.active_player = if f[3] == "2" { q } else { p };
        (view.turn.phase, view.turn.step) = match f[3] {
            "0" => (Phase::FirstMain, None),
            "1" => (Phase::NextMain, None),
            _ => (Phase::Ending, Some(Step::End)),
        };
        for (player, key) in [(p, f[1]), (q, f[2])] {
            for what in key.chars() {
                let card = match what {
                    '-' => continue,
                    'a' => &artifacts[0],
                    'b' => &artifacts[1],
                    'c' => &unit,
                    'd' => &artifacts[2],
                    'l' => &forest,
                    _ => panic!(),
                };
                view.create_object_from_definition(card, player, Zone::Battlefield);
            }
        }
        let mut got = String::new();
        for spell in &mut spells {
            let mut g = view.clone();
            spell.card.card_types = vec![if f[3] == "2" {
                CardType::Instant
            } else {
                CardType::Sorcery
            }];
            let id = g.create_object_from_definition(spell, p, Zone::Hand);
            let mut memory = Memory::new(7);
            memory.profile = profile;
            let score = spell::cast(
                &g,
                p,
                id,
                g.object(id).unwrap(),
                &ironsmith::CastingMethod::Normal,
                &mut memory,
            )
            .0;
            got.push(if score > 0 { '1' } else { '0' });
            count += 1;
        }
        if got != f[4] {
            errors.push((line, got));
        }
    }
    assert_eq!(count, 9408);
    assert!(
        errors.is_empty(),
        "{} differences {:?}",
        errors.len(),
        &errors[..errors.len().min(16)]
    );
}
