// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;
use ironsmith::CardDefinition;
use std::collections::HashMap;

fn cards() -> HashMap<&'static str, CardDefinition> {
    let creature = |cost: &str, kind: &str, size: &str, text: &str| {
        format!("Mana cost: {cost}\nType: {kind}\nPower/Toughness: {size}\n{text}")
    };
    [
        (
            "Hero of Bladehold",
            creature(
                "{2}{W}{W}",
                "Creature — Human Knight",
                "3/4",
                "Battle cry\nWhenever Hero of Bladehold attacks, create two 1/1 white Soldier creature tokens that are tapped and attacking.",
            ),
        ),
        (
            "Ulamog's Crusher",
            creature(
                "{8}",
                "Creature — Eldrazi",
                "8/8",
                "Annihilator 2\nUlamog's Crusher attacks each combat if able.",
            ),
        ),
        (
            "Goblin Rabblemaster",
            creature(
                "{2}{R}",
                "Creature — Goblin Warrior",
                "2/2",
                "Other Goblin creatures you control attack each combat if able.\nAt the beginning of combat on your turn, create a 1/1 red Goblin creature token with haste.\nWhenever Goblin Rabblemaster attacks, it gets +1/+0 until end of turn for each other attacking Goblin.",
            ),
        ),
        (
            "Thopter Keeper",
            creature(
                "{2}{U}",
                "Creature — Human Artificer",
                "0/3",
                "Whenever Thopter Keeper attacks, create a 1/1 colorless Thopter artifact creature token with flying.",
            ),
        ),
        (
            "Watchful Keeper",
            creature(
                "{2}{U}",
                "Creature — Human Artificer",
                "0/3",
                "Whenever Watchful Keeper attacks while you control a creature with power 2 or greater, create a 1/1 colorless Thopter artifact creature token with flying.",
            ),
        ),
        (
            "Gated Banner",
            "Mana cost: {2}{U}\nType: Enchantment\nWhenever a creature you control attacks, if you have 15 or more life, create a 1/1 colorless Thopter artifact creature token with flying.".into(),
        ),
        (
            "Scholar",
            creature(
                "{2}{U}",
                "Creature — Human Wizard",
                "1/3",
                "Whenever Scholar attacks, draw a card.",
            ),
        ),
        ("Wall", creature("{1}{W}", "Creature — Human Soldier", "0/3", "")),
        ("Bear", creature("{1}{G}", "Creature — Bear", "2/2", "")),
        ("Soldier", creature("{1}{W}", "Creature — Soldier", "2/2", "")),
        (
            "Lightmine Field",
            "Mana cost: {2}{W}{W}\nType: Enchantment\nWhenever one or more creatures attack, Lightmine Field deals damage to each of those creatures equal to the number of attacking creatures.".into(),
        ),
        (
            "Revenge of Ravens",
            "Mana cost: {3}{B}\nType: Enchantment\nWhenever a creature attacks you or a planeswalker you control, that creature's controller loses 1 life and you gain 1 life.".into(),
        ),
        (
            "Season of the Witch",
            "Mana cost: {B}{B}{B}\nType: Enchantment\nAt the beginning of your upkeep, sacrifice Season of the Witch unless you pay 2 life.\nAt the beginning of the end step, destroy all untapped creatures that didn't attack this turn, except for creatures that couldn't attack.".into(),
        ),
        (
            "Darien, King of Kjeldor",
            creature(
                "{4}{W}{W}",
                "Legendary Creature — Human Soldier",
                "3/3",
                "Whenever you're dealt damage, you may create that many 1/1 white Soldier creature tokens.",
            ),
        ),
        (
            "Rabble Rousing",
            "Mana cost: {4}{W}\nType: Enchantment\nHideaway 5\nWhenever you attack with one or more creatures, create that many 1/1 green and white Citizen creature tokens. Then if you control ten or more creatures, you may play the exiled card without paying its mana cost.".into(),
        ),
        (
            "Beastmaster Ascension",
            "Mana cost: {2}{G}\nType: Enchantment\nWhenever a creature you control attacks, you may put a quest counter on Beastmaster Ascension.\nAs long as Beastmaster Ascension has seven or more quest counters on it, creatures you control get +5/+5.".into(),
        ),
    ]
    .into_iter()
    .map(|(name, text)| (name, compile(name, &text)))
    .collect()
}

const SETS: [&[&str]; 12] = [
    &["Hero of Bladehold"],
    &["Ulamog's Crusher"],
    &["Goblin Rabblemaster", "Bear"],
    &["Thopter Keeper"],
    &["Thopter Keeper", "Bear"],
    &["Wall", "Bear"],
    &["Hero of Bladehold", "Bear", "Bear"],
    &["Hero of Bladehold", "Wall"],
    &["Watchful Keeper"],
    &["Watchful Keeper", "Bear"],
    &["Wall", "+Gated Banner"],
    &["Scholar"],
];

#[test]
fn java_attack_triggers_and_hazards() {
    let defs = cards();
    let mut errors = vec![];
    let mut cases = 0;
    for line in include_str!("combat_attack_triggers.txt").lines() {
        let f: Vec<_> = line.split_whitespace().collect();
        let n = |i: usize| f[i].parse::<usize>().unwrap();
        let profile = java_profile(f[0]);
        let seed = n(1) as u64;
        let (set, hazard, guards, life, expected) = (n(2), n(3), n(4), n(5) as i32, n(6));
        let (mut g, p, q, _) = setup_profile(profile);
        g.turn.turn_number = 5;
        g.turn.phase = Phase::Combat;
        g.turn.step = Some(Step::DeclareAttackers);
        g.players[p.index()].life = life;
        g.players[q.index()].life = life;
        let ids: Vec<_> = SETS[set]
            .iter()
            .filter(|n| !n.starts_with('+'))
            .map(|name| {
                let id = g.create_object_from_definition(&defs[name], p, Zone::Battlefield);
                g.remove_summoning_sickness(id);
                id
            })
            .collect();
        // A name with a leading + is a permanent of ours that isn't a
        // candidate.
        for name in SETS[set].iter().filter_map(|n| n.strip_prefix('+')) {
            g.create_object_from_definition(&defs[name], p, Zone::Battlefield);
        }
        let add = |g: &mut GameState, name: &str, owner: PlayerId| {
            let id = g.create_object_from_definition(&defs[name], owner, Zone::Battlefield);
            g.remove_summoning_sickness(id);
            id
        };
        match hazard {
            1 => drop(add(&mut g, "Lightmine Field", q)),
            2 => drop(add(&mut g, "Revenge of Ravens", q)),
            3 => drop(add(&mut g, "Season of the Witch", q)),
            4 => drop(add(&mut g, "Darien, King of Kjeldor", q)),
            5 => {
                add(&mut g, "Darien, King of Kjeldor", q);
                add(&mut g, "Rabble Rousing", p);
            }
            6 => {
                let id = add(&mut g, "Beastmaster Ascension", p);
                g.add_counters(id, ironsmith::object::CounterType::Quest, 5);
            }
            _ => (),
        }
        for _ in 0..guards {
            add(&mut g, "Soldier", q);
        }
        let options = ids
            .iter()
            .map(|&creature| AttackerOptionContext {
                creature,
                creature_name: String::new(),
                valid_targets: vec![AttackTarget::Player(q)],
                must_attack: ironsmith::rules::combat::must_attack_with_game(
                    g.object(creature).unwrap(),
                    &g,
                ),
            })
            .collect();
        let ctx = AttackersContext::new(p, options);
        let mut m = Memory::new(seed);
        m.profile = profile;
        m.seat_profiles = [profile; 2].into();
        let declared: Vec<_> = combat::attackers(&g, &ctx, &mut m)
            .into_iter()
            .map(|a| a.creature)
            .collect();
        let got = ids
            .iter()
            .enumerate()
            .filter(|(_, id)| declared.contains(id))
            .map(|(i, _)| 1 << i)
            .sum::<usize>();
        if got != expected {
            errors.push((line, got));
        }
        cases += 1;
    }
    for (line, got) in &errors {
        eprintln!("attack_triggers {line} => {got}");
    }
    assert_eq!(cases, 16128);
    assert!(errors.is_empty(), "{} differences", errors.len());
}
