// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;
use crate::finishers::tests::land;
use ironsmith::{CardDefinition, Subtype};

const OPPOSING: [(&str, &str, &str); 19] = [
    (
        "straw_golem",
        "Straw Golem",
        "Mana cost: {1}\nType: Artifact Creature — Golem\nPower/Toughness: 2/3\nWhen an opponent casts a creature spell, sacrifice Straw Golem.",
    ),
    (
        "timid_drake",
        "Timid Drake",
        "Mana cost: {2}{U}\nType: Creature — Drake\nPower/Toughness: 3/3\nFlying\nWhen another creature enters, return Timid Drake to its owner's hand.",
    ),
    (
        "mogg_squad",
        "Mogg Squad",
        "Mana cost: {1}{R}\nType: Creature — Goblin\nPower/Toughness: 3/3\nMogg Squad gets -1/-1 for each other creature on the battlefield.",
    ),
    (
        "mass_hysteria",
        "Mass Hysteria",
        "Mana cost: {R}\nType: Enchantment\nAll creatures have haste.",
    ),
    (
        "concordant_crossroads",
        "Concordant Crossroads",
        "Mana cost: {G}\nType: World Enchantment\nAll creatures have haste.",
    ),
    (
        "heart_sliver",
        "Heart Sliver",
        "Mana cost: {1}{R}\nType: Creature — Sliver\nPower/Toughness: 1/1\nAll Sliver creatures have haste.",
    ),
    (
        "reflex_sliver",
        "Reflex Sliver",
        "Mana cost: {3}{G}\nType: Creature — Sliver\nPower/Toughness: 2/2\nAll Sliver creatures have haste.",
    ),
    (
        "skittish_kavu",
        "Skittish Kavu",
        "Mana cost: {1}{R}\nType: Creature — Kavu\nPower/Toughness: 1/1\nSkittish Kavu gets +1/+1 as long as no opponent controls a white or blue creature.",
    ),
    (
        "kavu_runner",
        "Kavu Runner",
        "Mana cost: {3}{R}\nType: Creature — Kavu\nPower/Toughness: 3/3\nKavu Runner has haste as long as no opponent controls a white or blue creature.",
    ),
    (
        "adamaro_first_to_desire",
        "Adamaro, First to Desire",
        "Mana cost: {1}{R}{R}\nType: Legendary Creature — Spirit\nPower/Toughness: */*\nAdamaro, First to Desire's power and toughness are each equal to the number of cards in the hand of the opponent with the most cards in hand.",
    ),
    (
        "ogre_recluse",
        "Ogre Recluse",
        "Mana cost: {3}{R}\nType: Creature — Ogre Warrior\nPower/Toughness: 5/4\nWhenever a player casts a spell, tap Ogre Recluse.",
    ),
    (
        "drooling_ogre",
        "Drooling Ogre",
        "Mana cost: {1}{R}\nType: Creature — Ogre\nPower/Toughness: 3/3\nWhenever a player casts an artifact spell, that player gains control of Drooling Ogre. (This effect lasts indefinitely.)",
    ),
    (
        "desecration_elemental",
        "Desecration Elemental",
        "Mana cost: {3}{B}\nType: Creature — Elemental\nPower/Toughness: 8/8\nFear\nWhenever a player casts a spell, sacrifice a creature.",
    ),
    (
        "ebon_drake",
        "Ebon Drake",
        "Mana cost: {2}{B}\nType: Creature — Drake\nPower/Toughness: 3/3\nFlying\nWhenever a player casts a spell, you lose 1 life.",
    ),
    (
        "blind_creeper",
        "Blind Creeper",
        "Mana cost: {1}{B}\nType: Creature — Zombie Beast\nPower/Toughness: 3/3\nWhenever a player casts a spell, Blind Creeper gets -1/-1 until end of turn.",
    ),
    (
        "wretched_anurid",
        "Wretched Anurid",
        "Mana cost: {1}{B}\nType: Creature — Zombie Frog Beast\nPower/Toughness: 3/3\nWhenever another creature enters, you lose 1 life.",
    ),
    (
        "vanilla",
        "Vanilla",
        "Mana cost: {2}{R}\nType: Creature — Ogre\nPower/Toughness: 3/3",
    ),
    (
        "fervor",
        "Fervor",
        "Mana cost: {2}{R}\nType: Enchantment\nCreatures you control have haste.",
    ),
    (
        "angels_feather",
        "Angel's Feather",
        "Mana cost: {2}\nType: Artifact\nWhenever a player casts a white spell, you may gain 1 life.",
    ),
];

const HAND: [(char, &str, &str); 4] = [
    (
        'B',
        "Bear",
        "Mana cost: {1}{G}\nType: Creature — Bear\nPower/Toughness: 2/2",
    ),
    (
        'W',
        "Knight",
        "Mana cost: {1}{W}\nType: Creature — Knight\nPower/Toughness: 2/2",
    ),
    (
        'S',
        "Sliver",
        "Mana cost: {1}{G}\nType: Creature — Sliver\nPower/Toughness: 2/2",
    ),
    (
        'A',
        "Trinket",
        "Mana cost: {2}\nType: Artifact\n{1}, {T}: You gain 1 life.",
    ),
];

// One row per profile, seat, opposing card and hand card. Seat 0 is a
// duel; in seats 1 and 2 the weakest opponent has 10 life and holds the
// opposing card in seat 1, the other opponent in seat 2.
#[test]
fn java_anti_buffed_main1() {
    let opposing: Vec<_> = OPPOSING
        .iter()
        .map(|&(key, name, text)| (key, compile(name, text)))
        .collect();
    let hand: Vec<_> = HAND
        .iter()
        .map(|&(key, name, text)| (key, compile(name, text)))
        .collect();
    let plains = land("Plains", Subtype::Plains);
    let forest = land("Forest", Subtype::Forest);
    let rows = include_str!("anti_buffed.txt").lines().collect::<Vec<_>>();
    assert_eq!(rows.len(), 960);
    let mut errors = vec![];
    for line in rows {
        let f: Vec<_> = line.split_whitespace().collect();
        let profile = java_profile(f[0]);
        let seat: usize = f[1].parse().unwrap();
        let names: Vec<String> = if seat == 0 {
            vec!["A".into(), "B".into()]
        } else {
            vec!["A".into(), "B".into(), "C".into()]
        };
        let mut g = GameState::new(names, 20);
        let p = PlayerId::from_index(0);
        let q = PlayerId::from_index(1);
        if seat > 0 {
            g.players[1].life = 10;
        }
        let holder = if seat == 2 {
            PlayerId::from_index(2)
        } else {
            q
        };
        let put = |g: &mut GameState, def: &CardDefinition, who: PlayerId| {
            let id = g.create_object_from_definition(def, who, Zone::Battlefield);
            g.remove_summoning_sickness(id);
        };
        for def in [&plains, &plains, &forest, &forest] {
            put(&mut g, def, p);
        }
        if f[2] != "-" {
            let (_, def) = opposing.iter().find(|(k, _)| *k == f[2]).unwrap();
            put(&mut g, def, holder);
        }
        let key = f[3].chars().next().unwrap();
        let (_, def) = hand.iter().find(|(k, _)| *k == key).unwrap();
        let source = g.create_object_from_definition(def, p, Zone::Hand);
        g.turn.turn_number = 7;
        g.turn.active_player = p;
        g.turn.phase = Phase::FirstMain;
        g.turn.step = None;
        let action = cast(source);
        let mut ai = ForgeController::new(0);
        ai.set_seat(p, profile, &[]);
        let ctx =
            PriorityContext::new(&g, p, vec![action.clone(), LegalAction::PassPriority]).unwrap();
        let got = ai.decide_priority(&g, &ctx) == action;
        if got != (f[4] == "cast") {
            errors.push(format!("{line} got {got}"));
        }
    }
    assert!(
        errors.is_empty(),
        "{} differences {:#?}",
        errors.len(),
        &errors[..errors.len().min(40)]
    );
}

#[test]
fn recognizes_anti_buffed_shapes() {
    let (mut g, p, _, _) = setup();
    for (key, name, text) in OPPOSING {
        let id = g.create_object_from_definition(&compile(name, text), p, Zone::Battlefield);
        let hints = anti_buffed::hints(g.object(id).unwrap());
        let unhinted = matches!(key, "vanilla" | "fervor" | "angels_feather");
        assert_eq!(hints.is_empty(), unhinted, "{name}");
    }
}
