// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;
use crate::finishers::tests::land;
#[test]
fn java_announce_mana_x() {
    let forest = land("Forest", ironsmith::Subtype::Forest);
    let mut spells = std::collections::HashMap::new();
    let mut count = 0;
    for line in include_str!("maximum.txt").lines() {
        let f: Vec<_> = line.split_whitespace().collect();
        let (mut g, p, _, _) = setup();
        for _ in 0..f[0].parse::<usize>().unwrap() {
            g.create_object_from_definition(&forest, p, Zone::Battlefield);
        }
        let spell = spells.entry(f[1]).or_insert_with(|| {
            let mana = f[1].chars().map(|c| format!("{{{c}}}")).collect::<String>();
            compile(
                "Thought",
                &format!("Mana cost: {mana}\nType: Sorcery\nDraw X cards."),
            )
        });
        let id = g.create_object_from_definition(spell, p, Zone::Hand);
        let mut menu = NumberContext::new(p, Some(id), 0, 100, "");
        menu.is_x_value = true;
        let mut trial = simulation::Trial {
            actor: p,
            card_index: 0,
            path: Default::default(),
            continuation: None,
            failed: false,
            record: Some((id, Default::default())),
            alternatives: vec![],
            target_groups: None,
        };
        let answer = trial.announce_x(&g, &menu);
        assert_eq!(answer, Some(f[2].parse().unwrap()), "{line}");
        assert_eq!(trial.record.unwrap().1.x, answer);
        assert!(trial.alternatives.is_empty());
        count += 1;
    }
    assert_eq!(count, 48);
}
