// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;
use crate::finishers::tests::land;

pub(super) fn spells() -> [ironsmith::cards::CardDefinition; 8] {
    [
        compile(
            "Test 0",
            "Mana cost: {1}\nType: Sorcery\nEach player secretly chooses a number 0 or greater, then all players reveal those numbers simultaneously and determine the highest and lowest numbers revealed this way. Test 0 deals damage equal to the highest number to each player who chose that number. Each player who didn't choose the lowest number discards their hand, then draws seven cards.",
        ),
        compile(
            "Test 1",
            "Mana cost: {1}\nType: Sorcery\nEach player hides at least one item, then all players reveal them simultaneously. Each player loses life equal to the number of items they revealed. The player who revealed the fewest items then loses half their life, rounded up. If two or more players are tied for fewest, each loses half their life, rounded up.",
        ),
        compile(
            "Test 2",
            "Mana cost: {1}\nType: Sorcery\nTarget opponent chooses a number. You may have that player lose that much life. If you don't, that player sacrifices all but that many permanents of their choice.",
        ),
        compile(
            "Test 3",
            "Mana cost: {1}\nType: Sorcery\nChoose a number between 0 and 10. Destroy all creatures with power greater than or equal to the chosen number.",
        ),
        compile(
            "Test 4",
            "Mana cost: {1}\nType: Sorcery\nChoose a number between 0 and 13. Each player sacrifices that many creatures of their choice.",
        ),
        compile(
            "Test 5",
            "Mana cost: {1}\nType: Sorcery\nStarting with you, each player may pay any amount of life. Repeat this process until no one pays life. Each player creates a 1/1 black Rat creature token for each 1 life they paid this way.",
        ),
        compile(
            "Test 6",
            "Mana cost: {1}\nType: Sorcery\nEntwine {B}.\nChoose one —\n• Sacrifice any number of creatures. You gain 3 life for each creature sacrificed this way.\n• Pay any amount of life, then look at that many cards from the top of your library. Put one of those cards into your hand and exile the rest.",
        ),
        compile(
            "Test 7",
            "Mana cost: {1}\nType: Sorcery\nTarget opponent draws two cards, then you draw up to four cards. That opponent may repeat this process as many times as they choose.",
        ),
    ]
}

#[test]
fn java_choose_number_multiplayer() {
    let spells = spells();
    let forest = land("Forest", ironsmith::Subtype::Forest);
    let bear = creature("Bear", (2, 2)).mana_cost(mana(2)).build();
    let mut failed = [0; 8];
    let mut first = [None; 8];
    let rows: Vec<[usize; 14]> = include_str!("bids.txt")
        .lines()
        .map(|line| {
            let mut it = line.split_whitespace().map(|a| a.parse().unwrap());
            std::array::from_fn(|_| it.next().unwrap())
        })
        .collect();
    assert_eq!(rows.len(), 2430);
    for batch in rows.chunks_exact(45) {
        let [seats, seat, k, ..] = batch[0];
        let mut g = GameState::new((0..seats).map(|i| format!("P{i}")).collect(), 20);
        let p = PlayerId::from_index(seat as u8);
        g.turn.active_player = p;
        g.turn.phase = Phase::NextMain;
        g.turn.turn_number = 7;
        for i in 0..seats {
            let who = PlayerId::from_index(i as u8);
            for j in 0..if i == seat { k / 2 } else { (k + 3 * i) % 16 } {
                g.create_object_from_definition(
                    if i == seat && j % 2 == 0 {
                        &forest
                    } else {
                        &bear
                    },
                    who,
                    Zone::Battlefield,
                );
            }
        }
        for _ in 0..k {
            g.create_object_from_definition(&bear, p, Zone::Hand);
        }
        for _ in 0..k % 6 {
            g.create_object_from_definition(&forest, p, Zone::Library);
        }
        let sources = spells
            .each_ref()
            .map(|s| g.create_object_from_definition(s, p, Zone::Stack));
        for row in batch {
            let [n, actor, size, life, foe, seed, ..] = *row;
            assert_eq!((seats, seat, k), (n, actor, size));
            for i in 0..seats {
                g.players[i].life = if i == seat {
                    life as i32
                } else if i == (seat + seats - 1) % seats {
                    foe as i32
                } else {
                    17
                };
            }
            for (i, &id) in sources.iter().enumerate() {
                let max = match i {
                    3 => 10,
                    4 => 13,
                    5 | 6 => life as u32,
                    7 => 4,
                    _ => 100,
                };
                let ctx = NumberContext::new(p, Some(id), u32::from(i == 1), max, "");
                let answer = number(&g, &ctx, &mut Memory::new(seed as u64));
                if answer as usize != row[6 + i] {
                    failed[i] += 1;
                    first[i].get_or_insert((*row, answer));
                }
            }
        }
    }
    assert_eq!(failed, [0; 8], "{first:?}");
}
