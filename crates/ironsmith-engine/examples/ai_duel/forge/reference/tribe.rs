// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;
use ironsmith::Subtype;

#[test]
fn java_creature_types() {
    let choices = [
        compile(
            "Count",
            "Mana cost: {1}\nType: Sorcery\nChoose a creature type. Draw a card for each permanent you control of the chosen type.",
        ),
        compile(
            "Banner",
            "Mana cost: {5}\nType: Artifact\nAs this artifact enters, choose a creature type.\nCreatures you control of the chosen type get +1/+1.\nWhenever you cast a creature spell of the chosen type, draw a card.",
        ),
        compile(
            "Remove",
            "Mana cost: {1}\nType: Sorcery\nChoose a creature type. Destroy all creatures of the chosen type.",
        ),
        compile(
            "Leader",
            "Mana cost: {3}\nType: Artifact Creature — Construct\nPower/Toughness: 2/2\nAs this creature enters, choose a creature type.\nThis creature is the chosen type in addition to its other types.\nOther creatures you control of the chosen type get +1/+1.",
        ),
        compile(
            "Town",
            "Type: Land\nAs this land enters, choose a creature type.\n{T}: Add {C}.\n{T}: Add one mana of any color. Spend this mana only to cast a creature spell of the chosen type, and that spell can't be countered.",
        ),
        compile(
            "Revive",
            "Mana cost: {1}\nType: Sorcery\nChoose a creature type. Return up to two creature cards of the chosen type from your graveyard to the battlefield.",
        ),
    ];
    let types = [
        Subtype::Elf,
        Subtype::Human,
        Subtype::Wizard,
        Subtype::Goblin,
        Subtype::Soldier,
        Subtype::Dragon,
    ];
    let bodies = types.map(|t| creature(&t.to_string(), (2, 2)).subtypes(vec![t]).build());
    let mut errors = vec![];
    let mut cases = 0;
    for group in include_str!("tribe.txt")
        .lines()
        .collect::<Vec<_>>()
        .chunks_exact(3)
    {
        let mut g = GameState::new(vec!["A".into(), "B".into(), "C".into()], 20);
        let p = PlayerId::from_index(0);
        let mut deck = vec![];
        let fields: Vec<_> = group[0].split_whitespace().collect();
        for (i, zone) in [
            Zone::Battlefield,
            Zone::Hand,
            Zone::Graveyard,
            Zone::Library,
            Zone::Battlefield,
            Zone::Battlefield,
        ]
        .into_iter()
        .enumerate()
        {
            let owner = PlayerId::from_index(i.saturating_sub(3) as u8);
            for (j, k) in fields[1 + i].bytes().skip(1).enumerate() {
                let card = &bodies[(k - b'0') as usize];
                if fields[0] == "1" && zone == Zone::Battlefield && j % 2 == 1 {
                    g.create_token_object_from_definition(card, owner, zone);
                } else {
                    let id = g.create_object_from_definition(card, owner, zone);
                    if owner == p {
                        deck.push(card.clone());
                    }
                    if fields[0] == "1" && zone == Zone::Battlefield && j == 0 {
                        g.players[owner.index()].add_commander(id);
                    }
                }
            }
        }
        let mut m = Memory::new(7);
        m.register_deck(&deck);
        let sources = choices
            .each_ref()
            .map(|def| g.create_object_from_definition(def, p, Zone::Stack));
        for &line in group {
            let f: Vec<_> = line.split_whitespace().collect();
            let skip = f[7].parse::<usize>().unwrap();
            let mut result = String::new();
            let mut willing = 0;
            for (i, &source) in sources.iter().enumerate() {
                let o = g.object(source).unwrap();
                let plan = Plan::current(&g, source, &m);
                let kind = plan
                    .tribe
                    .or_else(|| tribe::Group::enters(o))
                    .unwrap_or_else(|| panic!("choice {i}"));
                if kind.willing(&g, p, &m) {
                    willing |= 1 << i;
                }
                let names = types
                    .iter()
                    .enumerate()
                    .skip(skip)
                    .map(|(i, t)| SelectableOption::new(i, t.to_string()))
                    .collect();
                let c = SelectOptionsContext::new(p, Some(source), "", names, 1, 1);
                let selected = options(&g, &c, &mut m)
                    .or_else(|| fallback::options(&c))
                    .unwrap();
                result.push_str(&selected[0].to_string());
            }
            if result != f[8] || willing.to_string() != f[9] {
                errors.push((line, result, willing));
            }
            cases += 1;
        }
    }
    assert_eq!(cases, 2304);
    assert!(
        errors.is_empty(),
        "{} differences, first {:?}",
        errors.len(),
        errors.iter().take(12).collect::<Vec<_>>()
    );
}
