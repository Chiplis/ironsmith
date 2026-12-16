// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;
use crate::finishers::tests::land;

#[test]
fn java_choose_number_triggers() {
    let cards = [
        compile(
            "Probe 0",
            "Mana cost: {1}\nType: Creature — Ogre\nPower/Toughness: 2/2\nTrample, haste\nWhen this creature enters, each player secretly chooses a number. Then those numbers are revealed. Each player with the highest number loses that much life. If you are one of those players, put two +1/+1 counters on this creature.",
        ),
        compile(
            "Probe 1",
            "Mana cost: {1}\nType: Creature — Ogre\nPower/Toughness: 2/2\nFlying\nWhenever this creature attacks, choose a number between 1 and 5. Flip that many coins. For each flip you win, draw a card. For each flip you lose, this creature deals 2 damage to you. If you won five flips this way, you may cast spells from your hand this turn without paying their mana costs.",
        ),
        compile(
            "Probe 2",
            "Mana cost: {1}\nType: Artifact\nWhen this artifact enters, exile the top two cards of your library face down.\n{1}, {T}: You and target opponent each secretly choose 1, 2, or 3. Then those choices are revealed. If they match, sacrifice this artifact and put all cards exiled with it into their owners' hands. Otherwise, exile the top card of your library face down.",
        ),
        compile(
            "Probe 3",
            "Mana cost: {1}\nType: Sorcery\nEach player may discard up to three cards. Probe 3 deals damage to each player equal to 3 minus the number of cards they discarded this way.",
        ),
        compile(
            "Probe 5",
            "Mana cost: {1}\nType: Artifact\nWhenever you gain life, you may pay {X}, where X is less than or equal to the amount of life you gained. If you do, draw X cards.",
        ),
        compile(
            "Probe 6",
            "Mana cost: {1}\nType: Creature — Ogre\nPower/Toughness: 2/2\nThis creature has echo {X}, where X is your life total.\nWhen this creature enters, it deals an amount of damage of your choice to you and target creature. The damage can't be prevented.",
        ),
        compile(
            "Probe 7",
            "Mana cost: {1}\nType: Sorcery\nTarget opponent draws two cards, then you draw up to four cards. That opponent may repeat this process as many times as they choose.",
        ),
    ];
    let forest = land("Forest", ironsmith::Subtype::Forest);
    let rows: Vec<[usize; 13]> = include_str!("trigger_number.txt")
        .lines()
        .map(|line| {
            let mut it = line.split_whitespace().map(|s| s.parse().unwrap());
            std::array::from_fn(|_| it.next().unwrap())
        })
        .collect();
    assert_eq!(rows.len(), 945);
    let mut failed = [0; 7];
    let mut first = [None; 7];
    for batch in rows.chunks_exact(15) {
        let [n, seat, k, ..] = batch[0];
        let mut g = GameState::new((0..n).map(|i| format!("P{i}")).collect(), 20);
        let p = PlayerId::from_index(seat as u8);
        let mut hand = vec![];
        for _ in 0..k {
            let id = g.create_object_from_definition(&forest, p, Zone::Hand);
            hand.push(SelectableObject::new(id, "Forest"));
        }
        for _ in 0..k % 6 {
            g.create_object_from_definition(&forest, p, Zone::Library);
        }
        let ids: Vec<_> = cards
            .iter()
            .enumerate()
            .map(|(i, d)| {
                g.create_object_from_definition(
                    d,
                    p,
                    if matches!(i, 3 | 6) {
                        Zone::Stack
                    } else {
                        Zone::Battlefield
                    },
                )
            })
            .collect();
        for row in batch {
            let [count, actor, size, life, _, seed, ..] = *row;
            assert_eq!((n, seat, k), (count, actor, size));
            g.players[seat].life = life as i32;
            for (i, &id) in ids.iter().enumerate() {
                let mut m = Memory::new(seed as u64);
                let confirm = BooleanContext::new(p, Some(id), "");
                let mut expected = row[i + 6];
                let answer = match i {
                    2 => {
                        let menu = SelectOptionsContext::new(
                            p,
                            Some(id),
                            "",
                            (0..3)
                                .map(|x| SelectableOption::new(x, (x + 1).to_string()))
                                .collect(),
                            1,
                            1,
                        );
                        options(&g, &menu, &mut m)
                            .unwrap_or_default()
                            .first()
                            .map_or(0, |x| x + 1)
                    }
                    3 => {
                        expected = expected.min(k);
                        let menu = SelectObjectsContext::new(
                            p,
                            Some(id),
                            "",
                            hand.clone(),
                            0,
                            Some(k.min(3)),
                        );
                        if boolean(&g, &confirm, &mut m) {
                            objects(&g, &menu, &mut m).unwrap_or_default().len()
                        } else {
                            0
                        }
                    }
                    6 => {
                        let mut repeats = 0;
                        while repeats < 10 && boolean(&g, &confirm, &mut m) {
                            repeats += 1;
                        }
                        repeats
                    }
                    _ => {
                        let max = match i {
                            1 => 5,
                            4 => life as u32,
                            _ => 100,
                        };
                        let mut menu = NumberContext::new(p, Some(id), u32::from(i == 1), max, "");
                        menu.is_x_value = i == 4;
                        if i == 4 && !boolean(&g, &confirm, &mut m) {
                            0
                        } else {
                            number(&g, &menu, &mut m) as usize
                        }
                    }
                };
                if answer != expected {
                    failed[i] += 1;
                    first[i].get_or_insert((*row, answer));
                }
            }
        }
    }
    assert_eq!(failed, [0; 7], "{first:?}");
}
