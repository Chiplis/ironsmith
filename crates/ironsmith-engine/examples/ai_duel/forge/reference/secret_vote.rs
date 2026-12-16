// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;

#[test]
fn java_secret_player_vote() {
    let cards = [
        compile(
            "Governor",
            "Mana cost: {3}\nType: Creature — Soldier\nPower/Toughness: 2/2\nVigilance\nSecret council — Whenever this creature enters or attacks, each player secretly votes for a player, then those votes are revealed. Each player draws a card for each vote they received. Each player who received no votes may put a permanent card from their hand onto the battlefield.",
        ),
        compile(
            "Verdict",
            "Mana cost: {3}\nType: Sorcery\nSecret council — Each player secretly votes for another player, then those votes are revealed. For each vote an opponent received, Verdict deals 2 damage to that player and each creature that player controls. For each vote you received, draw a card.",
        ),
    ];
    let mut cases = 0;
    for line in include_str!("secret_vote.txt").lines() {
        let mut it = line.split_whitespace().map(|x| x.parse::<usize>().unwrap());
        let [n, seat, other, seed, expected] = std::array::from_fn(|_| it.next().unwrap());
        let mut g = GameState::new((0..n).map(|i| format!("P{i}")).collect(), 20);
        let id = g.create_object_from_definition(
            &cards[other],
            PlayerId::from_index(0),
            if other == 0 {
                Zone::Battlefield
            } else {
                Zone::Stack
            },
        );
        let menu = (0..n)
            .filter(|&i| other == 0 || i != seat)
            .enumerate()
            .map(|(index, i)| SelectableOption::new(index, format!("P{i}")))
            .collect();
        let ctx =
            SelectOptionsContext::new(PlayerId::from_index(seat as u8), Some(id), "", menu, 1, 1);
        assert_eq!(
            options(&g, &ctx, &mut Memory::new(seed as u64)),
            Some(vec![expected]),
            "{line}"
        );
        cases += 1;
    }
    assert_eq!(cases, 280);
}
