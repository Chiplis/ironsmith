// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;
use crate::finishers::tests::land;

#[test]
fn java_choice_x_and_target_player() {
    let mana_source = land("Island", ironsmith::Subtype::Island);
    let choice = compile(
        "Options",
        "Mana cost: {X}{U}\nType: Sorcery\nIf X is 1, scry 1, then draw a card.\nIf X is 2, you may choose a player. They return a creature they control to its owner's hand.\nIf X is 3, create a 4/4 blue and red Elemental creature token.\nIf X is 4 or more, do all of the above.",
    );
    let mut cases = 0;
    let mut errors = vec![];
    for line in include_str!("choice.txt").lines() {
        let f: Vec<usize> = line
            .split_whitespace()
            .map(|s| s.parse().unwrap())
            .collect();
        let (mut g, p, q, mut ai) = setup();
        g.turn.phase = Phase::NextMain;
        g.turn.turn_number = 8;
        for _ in 0..f[0] {
            g.create_object_from_definition(&mana_source, p, Zone::Battlefield);
        }
        for _ in 0..f[1] {
            g.create_object_from_definition(&mana_source, p, Zone::Library);
        }
        for &size in &f[2..4] {
            if size > 0 {
                let enemy = creature("Enemy", (size as i32, size as i32))
                    .mana_cost(mana(3))
                    .build();
                g.create_object_from_definition(&enemy, q, Zone::Battlefield);
            }
        }
        let id = g.create_object_from_definition(&choice, p, Zone::Hand);
        let ctx = PriorityContext::new(&g, p, vec![cast(id), LegalAction::PassPriority]).unwrap();
        let x = if ai.decide_priority(&g, &ctx) == cast(id) {
            let mut c = NumberContext::new(p, Some(id), 0, 100, "");
            c.is_x_value = true;
            let x = ai.decide_number(&g, &c);
            assert_ne!(x, 0, "{line}");
            if matches!(x, 2 | 4) {
                let menu = SelectOptionsContext::new(
                    p,
                    Some(id),
                    "",
                    vec![SelectableOption::new(0, "A"), SelectableOption::new(1, "B")],
                    1,
                    1,
                );
                assert_eq!(ai.decide_options(&g, &menu), vec![1], "{line}");
            }
            x as usize
        } else {
            0
        };
        if x != f[4] {
            errors.push((line, x));
        }
        cases += 1;
    }
    assert_eq!(cases, 504);
    assert!(
        errors.is_empty(),
        "{} differences, first {:?}",
        errors.len(),
        &errors[..errors.len().min(12)]
    );
}
