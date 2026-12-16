// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;

#[test]
fn java_sweep_and_multiplayer_pressure() {
    let cards = bids_tests::spells();
    let rows: Vec<[i32; 11]> = include_str!("sweep_number.txt")
        .lines()
        .map(|line| {
            let mut it = line.split_whitespace().map(|s| s.parse().unwrap());
            std::array::from_fn(|_| it.next().unwrap())
        })
        .collect();
    assert_eq!(rows.len(), 1944);
    let mut errors = [0; 5];
    let mut first = [None; 5];
    for group in rows.chunks_exact(6) {
        let [n, seat, own, count, ..] = group[0];
        let mut g = GameState::new((0..n).map(|i| format!("P{i}")).collect(), 20);
        let p = PlayerId::from_index(seat as u8);
        g.turn.active_player = p;
        g.turn.turn_number = 7;
        for i in 0..n {
            let size = if i == seat {
                own
            } else if i == (seat + 1) % n {
                count
            } else {
                (count + 3 * i) % 12
            };
            let power = if i == seat { 4 } else { i + 1 };
            let unit = creature("Probe", (power, power)).mana_cost(mana(3)).build();
            for _ in 0..size {
                g.create_object_from_definition(
                    &unit,
                    PlayerId::from_index(i as u8),
                    Zone::Battlefield,
                );
            }
        }
        let sources =
            [3, 4, 2, 0, 1].map(|i| g.create_object_from_definition(&cards[i], p, Zone::Hand));
        for row in group {
            let [_, _, _, _, phase, pressure, ..] = *row;
            g.turn.phase = if phase == 0 {
                Phase::FirstMain
            } else {
                Phase::NextMain
            };
            g.turn_store.turn_history = Default::default();
            g.turn_store.previous_turn_history = Default::default();
            if pressure > 0 {
                let history = if pressure == 1 {
                    &mut g.turn_store.turn_history
                } else {
                    &mut g.turn_store.previous_turn_history
                };
                history.record_event(
                    &ironsmith::triggers::TriggerEvent::new(
                        ironsmith::events::LifeLossEvent::new(p, 1, false),
                        Default::default(),
                    ),
                    None,
                    None,
                );
            }
            for (i, &id) in sources.iter().enumerate() {
                let mut m = Memory::new(if pressure == 0 { 4096 } else { 7 });
                let (value, plan) = spell::program_score(
                    &g,
                    p,
                    id,
                    g.object(id).unwrap().spell_effect.as_deref().unwrap(),
                    false,
                    None,
                    &mut m,
                );
                let answer = if value <= 0 {
                    -1
                } else if i == 2 {
                    match plan.announcement.targets.as_deref() {
                        Some([Target::Player(q)]) => q.index() as i32,
                        _ => -2,
                    }
                } else {
                    1
                };
                if answer != row[i + 6] {
                    errors[i] += 1;
                    first[i].get_or_insert((*row, answer));
                }
            }
        }
    }
    assert_eq!(errors, [0; 5], "{first:?}");
}
