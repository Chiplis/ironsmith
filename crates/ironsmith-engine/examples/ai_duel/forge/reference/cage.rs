// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;
use ironsmith::object::CounterType;
#[test]
fn java_mairsil_exile_and_duplicates() {
    let source = compile(
        "Collector",
        "Type: Creature\nPower/Toughness: 4/4\nWhen this creature enters, you may exile an artifact or creature card from your hand or graveyard and put a cage counter on it.",
    );
    let cards = [
        creature("Choice0", (2, 2)).build(),
        compile("Choice1", "Type: Artifact"),
        compile("Choice2", "Type: Enchantment\n{1}: Draw a card."),
        compile("Choice3", "Type: Enchantment"),
        compile(
            "Choice4",
            "Type: Creature\nPower/Toughness: 2/2\n{1}: Draw a card.",
        ),
        compile("Choice5", "Type: Artifact\n{T}: Add {G}."),
    ];
    let mut count = 0;
    for line in include_str!("cage.txt").lines() {
        count += 1;
        let f: Vec<_> = line.split_whitespace().collect();
        let (mut g, p, q, mut ai) = setup();
        let id = g.create_object_from_definition(&source, p, Zone::Battlefield);
        for (i, mode) in f[1..3].iter().enumerate() {
            let mode = mode.parse::<usize>().unwrap();
            if mode == 0 {
                continue;
            }
            let other = g.create_object_from_definition(
                &cards[4 + i],
                if mode <= 2 { p } else { q },
                Zone::Exile,
            );
            if mode % 2 == 0 {
                g.add_counters(other, CounterType::Named("cage".into()), 1);
            }
        }
        let offered = f[0]
            .bytes()
            .enumerate()
            .map(|(i, n)| {
                let def = &cards[(n - b'0') as usize];
                let card = g.create_object_from_definition(
                    def,
                    p,
                    if i % 2 == 0 {
                        Zone::Hand
                    } else {
                        Zone::Graveyard
                    },
                );
                SelectableObject::new(card, def.name())
            })
            .collect::<Vec<_>>();
        let expected = f[3].parse::<isize>().unwrap();
        assert_eq!(
            Plan::current(&g, id, &Memory::new(7)).strategy,
            special::Sequence::Cage
        );
        assert_eq!(
            ai.decide_boolean(&g, &BooleanContext::new(p, Some(id), "Exile?")),
            expected >= 0,
            "{line}"
        );
        let prompt = SelectObjectsContext::new(p, Some(id), "Choose", offered, 0, Some(1));
        let choice = ai.decide_objects(&g, &prompt);
        if expected < 0 {
            assert!(choice.is_empty(), "{line}");
        } else {
            assert_eq!(
                choice,
                vec![prompt.candidates[expected as usize].id],
                "{line}"
            );
        }
    }
    assert_eq!(count, 300);
}
