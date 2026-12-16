// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;
use crate::finishers::tests::land;
use ironsmith::ManaCost;

#[test]
fn java_library_choices() {
    let forest = land("Forest", ironsmith::Subtype::Forest);
    let mut probe = creature("Probe", (2, 2)).mana_cost(mana(3)).build();
    let spell = compile(
        "Survey",
        "Mana cost: {2}\nType: Sorcery\nTarget creature you control explores.",
    );
    let mut cases = 0;
    let mut errors = vec![];
    let mut boards = std::collections::HashMap::new();
    for line in include_str!("library.txt").lines() {
        let f: Vec<_> = line.split_whitespace().collect();
        let n = |i: usize| f[i].parse::<usize>().unwrap();
        let profile = match f[1] {
            "Default" => Profile::Default,
            "Reckless" => Profile::Reckless,
            "Cautious" => Profile::Cautious,
            "Experimental" => Profile::Experimental,
            _ => panic!("{line}"),
        };
        let (lands, held, cost) = (n(2), n(3), n(4));
        let length = if f[0] == "explore" { 1 } else { n(5) };
        let (mut g, p, source) = boards
            .entry((lands, held, length))
            .or_insert_with(|| {
                let (mut g, p, _, _) = setup();
                let source = g.create_object_from_definition(&spell, p, Zone::Stack);
                for _ in 0..lands {
                    g.create_object_from_definition(&forest, p, Zone::Battlefield);
                }
                for _ in 0..held {
                    g.create_object_from_definition(&forest, p, Zone::Hand);
                }
                for _ in 1..length {
                    g.create_object_from_definition(&forest, p, Zone::Library);
                }
                (g, p, source)
            })
            .clone();
        let mut ai = ForgeController::new(7);
        ai.set_seat(p, profile, &[]);
        probe.card.mana_cost = Some(ManaCost::from_generic(cost as _));
        let id = g.create_object_from_definition(&probe, p, Zone::Library);
        let actual = if f[0] == "explore" {
            let c = BooleanContext::new(
                p,
                Some(source),
                "Put the revealed card into your graveyard?",
            );
            assert!(
                !ai.decide_boolean(&g, &c),
                "inspected an unrevealed top card"
            );
            let view = ViewCardsContext::new(p, p, Some(source), Zone::Library, "Reveal")
                .with_public(true);
            ai.view_cards(&g, p, &[id], &view);
            ai.decide_boolean(&g, &c)
        } else {
            let c = PartitionContext::surveil(p, Some(source), vec![(id, "Probe".into())]);
            ai.decide_partition(&g, &c) == [id]
        };
        if actual != (*f.last().unwrap() == "true") {
            errors.push(line)
        }
        cases += 1;
    }
    assert_eq!(cases, 3888);
    assert!(
        errors.is_empty(),
        "{} differences, first {:?}",
        errors.len(),
        &errors[..errors.len().min(8)]
    );
}
