// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;
use ironsmith::{Color, game_state::StackEntry};

#[test]
fn java_controller_color_prompt() {
    let cards = (0u8..32)
        .map(|mask| {
            let mut cost = String::new();
            for (i, symbol) in "WUBRG".chars().enumerate() {
                if mask & (1 << i) != 0 {
                    cost.push_str(&format!("{{{symbol}}}"));
                }
            }
            if cost.is_empty() {
                cost.push_str("{1}");
            }
            compile(
                &format!("Card{mask}"),
                &format!("Mana cost: {cost}\nType: Creature\nPower/Toughness: 1/1"),
            )
        })
        .collect::<Vec<_>>();
    let mana = compile("Prism", "Type: Artifact\n{T}: Add one mana of any color.");
    let rows = include_str!("color.txt").lines().collect::<Vec<_>>();
    assert_eq!(rows.len(), 3472);
    for board in rows.chunks_exact(31) {
        let key: Vec<_> = board[0].split_whitespace().collect();
        let (mut g, p, q, mut agent) = setup();
        let source = g.create_object_from_definition(
            if key[0] == "1" { &mana } else { &cards[0] },
            p,
            Zone::Battlefield,
        );
        if key[1] != "-" {
            for n in key[1].split(',') {
                g.create_object_from_definition(&cards[n.parse::<usize>().unwrap()], p, Zone::Hand);
            }
        }
        let stack = key[2].parse::<usize>().unwrap();
        for (player, i) in [(p, stack), (q, 8)] {
            if i > 0 {
                let id = g.create_object_from_definition(&cards[i], player, Zone::Stack);
                g.stack.push(StackEntry::new(id, player));
            }
        }
        for &line in board {
            let f: Vec<_> = line.split_whitespace().collect();
            assert_eq!(&f[..3], &key[..3]);
            let mask = f[3].parse::<u8>().unwrap();
            let expected = f[4].parse::<u8>().unwrap().trailing_zeros() as usize;
            let mut ctx = ColorsContext::any_color(p, Some(source), 1, false, false);
            ctx.available_colors = Some(
                (0..5)
                    .rev()
                    .filter(|i| mask & (1 << i) != 0)
                    .map(|i| Color::ALL[i])
                    .collect(),
            );
            assert_eq!(
                agent.decide_colors(&g, &ctx),
                vec![Color::ALL[expected]],
                "{line}"
            );
        }
    }
}
