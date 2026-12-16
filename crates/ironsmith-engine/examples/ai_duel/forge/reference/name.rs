// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;
#[test]
fn java_name_activated_threats() {
    let lock = compile(
        "Restriction",
        "Mana cost: {1}\nType: Artifact\nAs this artifact enters, choose a card name.\nActivated abilities of sources with the chosen name can't be activated unless they're mana abilities.",
    );
    let cards: Vec<_> = (1..=7)
        .map(|i| {
            let types = if i == 5 {
                "Artifact".to_owned()
            } else if i >= 6 {
                "Planeswalker\nLoyalty: 4".to_owned()
            } else {
                format!("Creature\nPower/Toughness: {i}/{i}")
            };
            let effect = if i == 1 {
                "{T}: Add {G}."
            } else {
                "{2}: Draw a card."
            };
            let cost = match i {
                6 => 3,
                7 => 6,
                _ => 2,
            };
            compile(
                "Candidate",
                &format!("Mana cost: {{{cost}}}\nType: {types}\n{effect}"),
            )
        })
        .collect();
    let mut cases = 0;
    for line in include_str!("name.txt").lines() {
        let mut fields = line.splitn(4, ' ');
        let (p, q, r) = (
            PlayerId::from_index(0),
            PlayerId::from_index(1),
            PlayerId::from_index(2),
        );
        let mut g = GameState::new(vec!["A".into(), "B".into(), "C".into()], 20);
        let source = g.create_object_from_definition(&lock, p, Zone::Battlefield);
        assert!(special::limits_named_abilities(g.object(source).unwrap()));
        g.create_object_from_definition(&cards[6], p, Zone::Battlefield);
        for (who, name) in [(q, "First"), (q, "Second"), (r, "Third")] {
            let index = fields.next().unwrap().parse::<usize>().unwrap();
            if index == 0 {
                continue;
            }
            let mut card = cards[index - 1].clone();
            card.card.name = name.into();
            g.create_object_from_definition(&card, who, Zone::Battlefield);
        }
        let mut c = TextInputContext::new(p, Some(source), "");
        c.require_known_value = true;
        assert_eq!(
            ForgeController::new(7).decide_text(&g, &c),
            fields.next().unwrap(),
            "{line}"
        );
        cases += 1;
    }
    assert_eq!(cases, 382);
}
