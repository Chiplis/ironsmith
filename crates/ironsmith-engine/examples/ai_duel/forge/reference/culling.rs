// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;

#[test]
fn java_discard_order() {
    let cards = super::control_tests::cards();
    let mut count = 0;
    let mut errors = 0;
    for line in include_str!("culling.txt").lines() {
        let fields: Vec<_> = line.split_whitespace().collect();
        let [profile, pattern, n, lands, desired, rand] = fields[..] else {
            panic!("{line}")
        };
        count += 1;
        let n = n.parse().unwrap();
        let mut memory = Memory::new(7);
        memory.profile = java_profile(profile);
        let (mut g, p, _, _) = setup();
        let card = |key| &cards[super::control_tests::card_index(key)];
        for _ in 0..lands.parse().unwrap() {
            g.create_object_from_definition(card(b'L'), p, Zone::Battlefield);
        }
        let hand: Vec<_> = pattern
            .bytes()
            .map(|ch| g.create_object_from_definition(card(ch), p, Zone::Hand))
            .collect();
        let menu = SelectObjectsContext::new(
            p,
            None,
            "Choose cards to discard",
            hand.iter()
                .map(|&id| SelectableObject::new(id, g.object(id).unwrap().name.as_str()))
                .collect(),
            n,
            Some(n),
        );
        let got = objects(&g, &menu, &mut memory)
            .unwrap()
            .iter()
            .map(|id| char::from(b'0' + hand.iter().position(|h| h == id).unwrap() as u8))
            .collect::<String>();
        if got != desired || memory.roll(100).to_string() != rand {
            if errors < 10 {
                eprintln!("{line} got {got}");
            }
            errors += 1;
        }
    }
    assert_eq!(count, 1260);
    assert_eq!(errors, 0);
}
