// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;
use ironsmith::{game_loop::resolve_stack_entry_with, game_state::StackEntry};
#[test]
fn java_forage() {
    let spell = compile("Probe", "Mana cost: {1}\nType: Sorcery\nForage.");
    let mut missed = vec![];
    for line in include_str!("forage.txt").lines() {
        let f: Vec<_> = line.split_whitespace().collect();
        let n = f[0].parse::<usize>().unwrap();
        let (mut g, p, _, mut ai) = setup();
        let mut ids = vec![];
        for (i, c) in f[1]
            .trim_matches('-')
            .as_bytes()
            .chunks_exact(3)
            .enumerate()
        {
            let mut b = creature(
                &format!("Unit{i}"),
                (i32::from(c[0] - b'0'), i32::from(c[1] - b'0')),
            )
            .mana_cost(mana(3));
            if c[2] == b'1' {
                b = b.flying()
            }
            if i >= n {
                b = b.subtypes(vec![ironsmith::Subtype::Food]);
            }
            let mut card = b.build();
            if c[2] == b'2' {
                card.card.card_types = vec![if i < n {
                    CardType::Sorcery
                } else {
                    CardType::Artifact
                }];
            } else if i >= n {
                card.card.card_types.push(CardType::Artifact);
            }
            ids.push(g.create_object_from_definition(
                &card,
                p,
                if i < n {
                    Zone::Graveyard
                } else {
                    Zone::Battlefield
                },
            ));
        }
        let id = g.create_object_from_definition(&spell, p, Zone::Stack);
        g.stack.push(StackEntry::new(id, p));
        resolve_stack_entry_with(&mut g, &mut ai)
            .unwrap()
            .expect_complete();
        let actual = ids
            .iter()
            .enumerate()
            .filter(|(i, id)| {
                if *i < n {
                    !g.players[p.index()].graveyard.contains(id)
                } else {
                    !g.battlefield.contains(id)
                }
            })
            .map(|(i, _)| i.to_string())
            .collect::<String>();
        let mut expected = f[2].trim_matches('-').as_bytes().to_vec();
        if n == ids.len() {
            expected.sort_unstable();
        }
        if actual.as_bytes() != expected {
            missed.push(format!("{line} got {actual}"))
        }
    }
    assert!(
        missed.is_empty(),
        "{} differences {:?}",
        missed.len(),
        &missed[..missed.len().min(9)]
    );
}
