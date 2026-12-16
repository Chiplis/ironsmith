// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;
#[test]
fn java_reversed_turn_order() {
    let mut cases = 0;
    for line in include_str!("turnorder.txt").lines() {
        let mut fields = line.split_whitespace().map(|x| x.parse::<usize>().unwrap());
        let [
            n,
            seat,
            life,
            monarch,
            initiative,
            combat,
            seed,
            expected,
            next,
        ] = std::array::from_fn(|_| fields.next().unwrap());
        let mut g = GameState::new((0..n).map(|i| format!("P{i}")).collect(), 20);
        g.turn_store.turn_order.reverse();
        g.players[(seat + 1) % n].life = life as i32;
        let id = |i| PlayerId::from_index(i as u8);
        g.set_monarch(Some(id(monarch))).unwrap();
        g.set_initiative(Some(id(initiative)));
        let mut m = Memory::new(seed as u64);
        let choice = multiplayer::preferred(&g, id(seat), combat == 1, &mut m);
        assert_eq!(choice, Some(id(expected)), "{line}");
        assert_eq!(m.percent_roll(), next as u64, "{line}");
        cases += 1;
    }
    assert_eq!(cases, 420);
}
