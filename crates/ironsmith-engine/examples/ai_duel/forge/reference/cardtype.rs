// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;
use ironsmith::Subtype;

#[test]
fn java_card_and_land_types() {
    let src = [
        compile(
            "Matrix",
            "Mana cost: {3}\nType: Artifact\nAs long as this artifact is untapped, each player chooses artifact, creature, or land during their untap step. That player can untap only permanents of the chosen type this step.",
        ),
        compile(
            "Reducer",
            "Mana cost: {3}\nType: Artifact\nAs this artifact enters, choose artifact, creature, enchantment, instant, or sorcery.\nSpells you cast of the chosen type cost {1} less to cast.",
        ),
        compile(
            "Angel",
            "Mana cost: {3}\nType: Creature — Angel\nPower/Toughness: 7/7\nFlying\nAs this creature enters, choose a card type.\nYou and creatures you control have protection from the chosen card type.",
        ),
        compile(
            "Query",
            "Mana cost: {3}\nType: Sorcery\nChoose a card type.",
        ),
        compile(
            "Wizard",
            "Mana cost: {3}\nType: Creature — Wizard\nPower/Toughness: 1/1\nAs this creature enters, choose a basic land type.\nLands you control are the chosen type in addition to their other types.",
        ),
        compile(
            "Cloak",
            "Mana cost: {3}\nType: Enchantment — Aura\nEnchant creature\nAs this Aura enters, choose a land type.\nWhen this Aura enters, draw a card.\nEnchanted creature has landwalk of the chosen type.",
        ),
        compile(
            "Portal",
            "Type: Land\nThis land enters tapped unless you control two or fewer other lands.\nAs this land enters, choose a basic land type.\nThis land is the chosen type in addition to its other types.\nMana abilities of this land cost an additional 1 life to activate.",
        ),
    ];
    let all = [
        "Artifact",
        "Creature",
        "Enchantment",
        "Instant",
        "Sorcery",
        "Planeswalker",
        "Land",
    ];
    let basics = [
        Subtype::Plains,
        Subtype::Island,
        Subtype::Swamp,
        Subtype::Mountain,
        Subtype::Forest,
    ];
    let labels = basics.map(|t| t.to_string());
    let labels = labels.each_ref().map(String::as_str);
    let defs: Vec<_> = (0..12)
        .map(|k| {
            let mut card = creature(&format!("Card{k}"), (2, 2)).build();
            card.card.card_types = match k {
                0..=5 => vec![
                    [
                        CardType::Artifact,
                        CardType::Creature,
                        CardType::Enchantment,
                        CardType::Instant,
                        CardType::Sorcery,
                        CardType::Planeswalker,
                    ][k],
                ],
                6..=10 => {
                    card.card.subtypes = vec![basics[k - 6]];
                    vec![CardType::Land]
                }
                _ => vec![CardType::Artifact, CardType::Creature],
            };
            card
        })
        .collect();
    let mut cases = 0;
    let mut errors = [0; 7];
    for line in include_str!("cardtype.txt").lines() {
        let f: Vec<_> = line.split_whitespace().collect();
        let seed = f[0].parse().unwrap();
        let (mut g, p, q, _) = setup();
        let mut deck = vec![];
        for (group, zone) in [
            Zone::Battlefield,
            Zone::Hand,
            Zone::Graveyard,
            Zone::Library,
            Zone::Battlefield,
        ]
        .into_iter()
        .enumerate()
        {
            for ch in f[group + 1].chars().skip(1) {
                let def = &defs[ch.to_digit(16).unwrap() as usize];
                let id = g.create_object_from_definition(def, if group == 4 { q } else { p }, zone);
                if group == 0 {
                    g.tap(id);
                }
                if group != 4 {
                    deck.push(def.clone());
                }
            }
        }
        let mut base = Memory::new(seed);
        base.registered_deck = Some(deck.into());
        for i in 0..7 {
            g.turn.phase = if i == 0 {
                Phase::Beginning
            } else {
                Phase::FirstMain
            };
            g.turn.step = (i == 0).then_some(Step::Untap);
            let id = g.create_object_from_definition(&src[i], p, Zone::Library);
            let names: &[&str] = match i {
                0 => &["Artifact", "Creature", "Land"],
                1 => &all[..5],
                2 | 3 => &all,
                _ => &labels,
            };
            let desc = if i == 0 {
                "Choose the card type of permanents you untap this step"
            } else if i == 2 || i == 3 {
                "Choose a card type"
            } else {
                ""
            };
            let menu = SelectOptionsContext::new(
                p,
                Some(id),
                desc,
                names
                    .iter()
                    .enumerate()
                    .map(|(n, name)| SelectableOption::new(n, *name))
                    .collect(),
                1,
                1,
            );
            let answer = options(&g, &menu, &mut base.clone()).and_then(|v| v.first().copied());
            if answer != Some(f[6 + i].parse().unwrap()) {
                if errors[i] < 3 {
                    eprintln!("type {i} {line} got {answer:?}");
                }
                errors[i] += 1;
            }
        }
        cases += 1;
    }
    assert_eq!(cases, 1024);
    assert_eq!(errors, [0; 7]);
}
