// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;
use crate::finishers::tests::land;
use ironsmith::Color;

#[test]
fn java_devotion_and_color() {
    let source = compile(
        "Shrine",
        "Type: Legendary Land\n{T}: Add {C}.\n{2}, {T}: Choose a color. Add an amount of mana of that color equal to your devotion to that color. (Your devotion to a color is the number of mana symbols of that color in the mana costs of permanents you control.)",
    );
    let mut cards = std::collections::HashMap::new();
    let mut templates = std::collections::HashMap::new();
    let mut scout = |cost: &str| {
        cards
            .entry(cost.to_owned())
            .or_insert_with(|| {
                let printed = cost.chars().map(|c| format!("{{{c}}}")).collect::<String>();
                compile(
                    "Scout",
                    &format!("Mana cost: {printed}\nType: Creature\nPower/Toughness: 2/2"),
                )
            })
            .clone()
    };
    let forest = land("Forest", ironsmith::Subtype::Forest);
    let mut errors = vec![];
    let mut cases = 0;
    for board in include_str!("nyx.txt")
        .lines()
        .collect::<Vec<_>>()
        .chunks_exact(4)
    {
        let f: Vec<_> = board[0].split_whitespace().collect();
        let (mut start, p, q, id) = templates
            .entry((f[0], f[1]))
            .or_insert_with(|| {
                let (mut g, p, q, _) = setup();
                g.turn.turn_number = 7;
                let id = g.create_object_from_definition(&source, p, Zone::Battlefield);
                for _ in 0..f[1].parse::<usize>().unwrap() {
                    g.create_object_from_definition(&forest, p, Zone::Battlefield);
                }
                if f[0] != "-" {
                    for c in f[0].chars() {
                        g.create_object_from_definition(
                            &scout(&c.to_string()),
                            p,
                            Zone::Battlefield,
                        );
                    }
                }
                (g, p, q, id)
            })
            .clone();
        if f[2] != "-" {
            start.create_object_from_definition(&scout(f[2]), p, Zone::Hand);
        }
        for &line in board {
            let row: Vec<_> = line.split_whitespace().collect();
            let mut g = start.clone();
            g.turn.active_player = if row[3] == "3" { q } else { p };
            (g.turn.phase, g.turn.step) = match row[3] {
                "0" => (Phase::FirstMain, None),
                "1" => (Phase::NextMain, None),
                _ => (Phase::Ending, Some(Step::End)),
            };
            let mut ai = ForgeController::new(7);
            let act = LegalAction::ActivateManaAbility {
                source: id,
                ability_index: 1,
            };
            let ctx =
                PriorityContext::new(&g, p, vec![act.clone(), LegalAction::PassPriority]).unwrap();
            let played = ai.decide_priority(&g, &ctx) == act;
            let menu = ColorsContext::any_color(p, Some(id), 1, false, false);
            let selected = ai.decide_colors(&g, &menu);
            let color = Color::ALL[row[5].parse::<u8>().unwrap().trailing_zeros() as usize];
            if (row[4] == "1") != played || selected != vec![color] {
                errors.push((line, played, selected));
            }
            cases += 1;
        }
    }
    assert_eq!(cases, 2280);
    assert!(
        errors.is_empty(),
        "{} differences {:?}",
        errors.len(),
        &errors[..errors.len().min(12)]
    );
}
