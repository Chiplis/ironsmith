// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;
use ironsmith::{game_loop::resolve_stack_entry_with, game_state::StackEntry};

#[test]
fn java_repeated_payments() {
    let spell = super::demand_tests::spell();
    let cards = super::control_tests::cards();
    let mut count = 0;
    let mut errors = [0; 4];
    for line in include_str!("levy.txt").lines() {
        let f: Vec<_> = line.split_whitespace().collect();
        let n = |i: usize| f[i].parse::<i32>().unwrap();
        count += 1;
        let (mut g, p, q, _) = setup();
        g.turn.turn_number = 6;
        g.players[q.index()].life = n(3);
        let mut place = |group: &str, zone: Zone| {
            group
                .bytes()
                .filter(|&key| key != b'-')
                .map(|key| {
                    let card = &cards[super::control_tests::card_index(key)];
                    g.create_object_from_definition(card, q, zone)
                })
                .collect::<Vec<_>>()
        };
        let board = place(f[1], Zone::Battlefield);
        let hand = place(f[2], Zone::Hand);
        let source = g.create_object_from_definition(&spell, p, Zone::Stack);
        g.stack.push(StackEntry::new(source, p).with_x(n(4) as _));
        let mut ai = ForgeController::new(7);
        ai.set_seat(q, java_profile(f[0]), &[]);
        resolve_stack_entry_with(&mut g, &mut ai)
            .unwrap()
            .expect_complete();
        let mask = |ids: &[ObjectId], kept: &[ObjectId]| {
            ids.iter()
                .enumerate()
                .filter(|(_, id)| kept.contains(id))
                .map(|(i, _)| 1i32 << i)
                .sum::<i32>()
        };
        let who = &g.players[q.index()];
        let got = [
            mask(&board, &g.battlefield),
            mask(&hand, &who.hand),
            who.life,
            ai.next_random(100) as i32,
        ];
        for (i, actual) in got.iter().enumerate() {
            if *actual != n(i + 5) {
                if errors[i] < 8 {
                    eprintln!("{line} got {got:?}");
                }
                errors[i] += 1;
            }
        }
    }
    assert_eq!(count, 1680);
    assert_eq!(errors, [0; 4]);
}
