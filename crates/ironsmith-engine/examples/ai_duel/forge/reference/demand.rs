// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;
use ironsmith::{game_loop::resolve_stack_entry_with, game_state::StackEntry};

pub(super) fn spell() -> ironsmith::cards::CardDefinition {
    compile(
        "Demand",
        "Mana cost: {X}{G}{G}\nType: Sorcery\nRepeat the following process X times. Each opponent loses 3 life unless that player sacrifices a nonland permanent or discards a card.",
    )
}

#[test]
fn java_repeat_payments() {
    let spell = spell();
    let cards = super::control_tests::cards();
    let big = creature("Big", (6, 6)).mana_cost(mana(6)).build();
    let forest = crate::finishers::tests::land("Forest", ironsmith::Subtype::Forest);
    let mut count = [0; 2];
    let mut errors = [0; 2];
    for line in include_str!("demand.txt").lines() {
        let f: Vec<_> = line.split_whitespace().collect();
        let n = |i: usize| f[i].parse::<i32>().unwrap();
        if f[0] == "X" {
            count[0] += 1;
            let mut g = GameState::new(vec!["Seat".into(); n(1) as usize], 20);
            let p = PlayerId::from_index(0);
            g.turn.active_player = p;
            g.turn.phase = Phase::FirstMain;
            g.turn.turn_number = 6;
            g.turn.step = None;
            for _ in 0..n(2) {
                g.create_object_from_definition(&forest, p, Zone::Battlefield);
            }
            let id = g.create_object_from_definition(&spell, p, Zone::Hand);
            let program = g.object(id).unwrap().spell_effect.as_deref().unwrap();
            let mut m = Memory::new(n(3) as u64);
            let (score, plan) = spell::program_score(&g, p, id, program, false, None, &mut m);
            let got = [
                plan.pay_x.filter(|_| score > 0).map_or(-1, |x| x as i32),
                m.roll(100) as i32,
            ];
            if got != [n(4), n(5)] {
                if errors[0] < 4 {
                    eprintln!("{line} {got:?}");
                }
                errors[0] += 1;
            }
            continue;
        }
        count[1] += 1;
        let (mut g, p, q, _) = setup();
        g.turn.turn_number = 6;
        g.players[q.index()].life = n(3);
        for (group, zone) in [(f[1], Zone::Battlefield), (f[2], Zone::Hand)] {
            for key in group.bytes().filter(|&key| key != b'-') {
                let def = if key == b'6' {
                    &big
                } else {
                    &cards[super::control_tests::card_index(key)]
                };
                g.create_object_from_definition(def, q, zone);
            }
        }
        let old = (g.battlefield.len(), g.players[q.index()].hand.len(), n(3));
        let source = g.create_object_from_definition(&spell, p, Zone::Stack);
        g.stack.push(StackEntry::new(source, p).with_x(1));
        let mut ai = ForgeController::new(7);
        resolve_stack_entry_with(&mut g, &mut ai)
            .unwrap()
            .expect_complete();
        let who = &g.players[q.index()];
        let change = (
            old.0 - g.battlefield.len(),
            old.1 - who.hand.len(),
            old.2 - who.life,
        );
        let got = match change {
            (1, 0, 0) => 0,
            (0, 1, 0) => 1,
            (0, 0, 3) => -1,
            _ => -2,
        };
        if got != n(4) {
            if errors[1] < 8 {
                eprintln!("{line} got {got} {change:?}");
            }
            errors[1] += 1;
        }
    }
    assert_eq!(count, [42, 462]);
    assert_eq!(errors, [0; 2]);
}
