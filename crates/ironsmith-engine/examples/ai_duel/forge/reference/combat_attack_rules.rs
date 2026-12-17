// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;
use crate::finishers::tests::land;
use ironsmith::CardDefinition;
use std::collections::HashMap;

fn cards() -> HashMap<&'static str, CardDefinition> {
    let creature = |cost: &str, kind: &str, size: &str, text: &str| {
        format!("Mana cost: {cost}\nType: {kind}\nPower/Toughness: {size}\n{text}")
    };
    let tax = "Creatures can't attack you unless their controller pays {2} for each creature they control that's attacking you.";
    [
        ("Propaganda", format!("Mana cost: {{2}}{{U}}\nType: Enchantment\n{tax}")),
        ("Ghostly Prison", format!("Mana cost: {{2}}{{W}}\nType: Enchantment\n{tax}")),
        (
            "Sphere of Safety",
            "Mana cost: {4}{W}\nType: Enchantment\nCreatures can't attack you or planeswalkers you control unless their controller pays {X} for each of those creatures, where X is the number of enchantments you control.".into(),
        ),
        (
            "Silent Arbiter",
            creature(
                "{4}",
                "Artifact Creature — Construct",
                "1/5",
                "No more than one creature can attack each combat.\nNo more than one creature can block each combat.",
            ),
        ),
        (
            "Crawlspace",
            "Mana cost: {3}\nType: Artifact\nNo more than two creatures can attack you each combat.".into(),
        ),
        (
            "Noble Hierarch",
            creature("{G}", "Creature — Human Druid", "0/1", "Exalted\n{T}: Add {G}."),
        ),
        (
            "Sublime Archangel",
            creature(
                "{2}{W}{W}",
                "Creature — Angel",
                "4/3",
                "Flying\nExalted\nOther creatures you control have exalted.",
            ),
        ),
        (
            "Rafiq of the Many",
            creature(
                "{1}{G}{W}{U}",
                "Legendary Creature — Human Knight",
                "3/3",
                "Exalted\nWhenever a creature you control attacks alone, it gains double strike until end of turn.",
            ),
        ),
        ("Benalish Hero", creature("{W}", "Creature — Human Soldier", "1/1", "Banding")),
        ("Shield Bearer", creature("{1}{W}", "Creature — Human Soldier", "0/3", "Banding")),
        (
            "Vigil Hero",
            creature("{1}{W}", "Creature — Human Soldier", "1/1", "Vigilance\nBanding"),
        ),
        (
            "Herald",
            creature(
                "{1}{W}",
                "Creature — Human Soldier",
                "2/2",
                "Whenever Herald attacks, you gain 1 life.",
            ),
        ),
        ("Bear", creature("{2}{G}", "Creature — Bear", "3/3", "")),
        ("Trampler", creature("{2}{G}", "Creature — Beast", "3/3", "Trample")),
        (
            "Ghost",
            creature("{2}{U}", "Creature — Illusion", "2/2", "Ghost can't be blocked."),
        ),
        ("Bird", creature("{2}{W}", "Creature — Bird", "3/3", "Flying")),
        ("Scout", creature("{1}{G}", "Creature — Elf", "2/2", "")),
        ("Wisp", creature("{1}{W}", "Creature — Spirit", "2/2", "Flying")),
        ("Soldier", creature("{1}{W}", "Creature — Soldier", "2/2", "")),
        ("Brute", creature("{3}{G}", "Creature — Beast", "4/4", "")),
        ("Guard", creature("{1}{W}", "Creature — Soldier", "1/1", "")),
        ("Wall", creature("{2}{W}", "Creature — Soldier", "3/3", "")),
    ]
    .into_iter()
    .map(|(name, text)| (name, compile(name, &text)))
    .collect()
}

#[test]
fn java_attack_taxes_limits_exalted_and_banding() {
    let defs = cards();
    let forest = land("Forest", ironsmith::Subtype::Forest);
    let mut errors = vec![];
    let mut cases = 0;
    for line in include_str!("combat_attack_rules.txt").lines() {
        let f: Vec<_> = line.split_whitespace().collect();
        let at = f
            .iter()
            .position(|x| matches!(*x, "Default" | "Cautious" | "Reckless" | "Experimental"))
            .unwrap();
        let n = |i: usize| f[i].parse::<usize>().unwrap();
        let profile = java_profile(f[at]);
        let seed = n(at + 1) as u64;
        let expected = [n(at + 2), n(at + 3), n(at + 4)];
        // (our permanents as (name, ready), theirs, our life, their life, lands)
        let mut mine: Vec<(&str, bool)> = vec![];
        let mut theirs: Vec<&str> = vec![];
        let (mut ours, mut life, mut lands) = (20, 20, 0);
        match f[0] {
            "tax" => {
                let units = ["Bear", "Trampler", "Ghost"];
                for (i, unit) in units.iter().enumerate() {
                    if n(3) & 1 << i != 0 {
                        mine.push((unit, true));
                    }
                }
                theirs.push(["Propaganda", "Ghostly Prison", "Sphere of Safety"][n(1)]);
                match n(4) {
                    1 => theirs.push("Soldier"),
                    2 => theirs.push("Wall"),
                    _ => (),
                }
                lands = n(2);
                life = n(5);
            }
            "limit" => {
                let units = ["Scout", "Bear", "Brute"];
                for (i, unit) in units.iter().enumerate() {
                    if n(2) & 1 << i != 0 {
                        mine.push((unit, true));
                    }
                }
                match n(1) {
                    0 => theirs.push("Silent Arbiter"),
                    1 => theirs.push("Crawlspace"),
                    _ => mine.push(("Silent Arbiter", false)),
                }
                if n(3) == 1 {
                    theirs.push("Soldier");
                }
                life = n(4);
            }
            "exalted" => {
                let ready = n(2) == 1;
                for _ in 0..n(3) {
                    mine.push(("Scout", true));
                }
                if n(1) & 1 != 0 {
                    mine.push(("Noble Hierarch", ready));
                }
                if n(1) & 2 != 0 {
                    mine.push(("Sublime Archangel", ready));
                }
                match n(4) {
                    1 => theirs.push("Guard"),
                    2 => theirs.push("Wall"),
                    _ => (),
                }
                life = n(5);
            }
            "crack" => {
                for _ in 0..n(3) {
                    mine.push(("Wisp", true));
                }
                if n(1) != 2 {
                    theirs.push("Rafiq of the Many");
                }
                if n(1) != 0 {
                    theirs.push("Noble Hierarch");
                }
                ours = n(2) as i32;
            }
            "band" => {
                match n(2) {
                    1 => mine.push(("Bear", true)),
                    2 => mine.push(("Bird", true)),
                    _ => (),
                }
                if n(1) != 2 {
                    mine.push(("Benalish Hero", true));
                }
                if n(1) == 1 {
                    mine.push(("Benalish Hero", true));
                }
                if n(1) >= 2 {
                    mine.push(("Shield Bearer", true));
                }
                match n(3) {
                    1 => theirs.push("Soldier"),
                    2 => theirs.push("Wall"),
                    _ => (),
                }
                if n(4) == 1 {
                    theirs.push("Crawlspace");
                }
            }
            "bandx" => {
                mine.push((["", "Bear", "Bird"][n(2)], true));
                if n(1) != 2 {
                    mine.push(("Benalish Hero", true));
                }
                if n(1) == 1 {
                    mine.push(("Benalish Hero", true));
                }
                if n(1) >= 2 {
                    mine.push(("Vigil Hero", true));
                }
                theirs.push("Rafiq of the Many");
                if n(3) == 1 {
                    theirs.push("Noble Hierarch");
                }
                theirs.push("Crawlspace");
                ours = n(4) as i32;
            }
            "order" => {
                for (i, unit) in ["Brute", "Herald", "Scout"].iter().enumerate() {
                    if n(1) & 1 << i != 0 {
                        mine.push((unit, true));
                    }
                }
                theirs.push("Propaganda");
                if n(3) == 1 {
                    theirs.push("Guard");
                }
                lands = n(2);
            }
            _ => panic!("{line}"),
        }
        let (mut g, p, q, _) = setup_profile(profile);
        g.turn.turn_number = 5;
        g.turn.phase = Phase::Combat;
        g.turn.step = Some(Step::DeclareAttackers);
        g.players[p.index()].life = ours;
        g.players[q.index()].life = life as i32;
        let ids: Vec<_> = mine
            .iter()
            .map(|&(name, ready)| {
                let id = g.create_object_from_definition(&defs[name], p, Zone::Battlefield);
                if ready {
                    g.remove_summoning_sickness(id);
                } else {
                    g.set_summoning_sick(id);
                }
                id
            })
            .collect();
        for _ in 0..lands {
            g.create_object_from_definition(&forest, p, Zone::Battlefield);
        }
        for name in &theirs {
            let id = g.create_object_from_definition(&defs[name], q, Zone::Battlefield);
            g.remove_summoning_sickness(id);
        }
        let options = ids
            .iter()
            .zip(&mine)
            .filter(|(_, (_, ready))| *ready)
            .map(|(&creature, _)| AttackerOptionContext {
                creature,
                creature_name: String::new(),
                valid_targets: vec![AttackTarget::Player(q)],
                must_attack: false,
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
        let bit = |set: &[ObjectId]| {
            ids.iter()
                .enumerate()
                .filter(|(_, id)| set.contains(id))
                .map(|(i, _)| 1 << i)
                .sum::<usize>()
        };
        let paid = declared
            .iter()
            .map(|&a| super::attack_rules::tax(&g, a, q) as usize)
            .sum::<usize>();
        let banded: Vec<_> = m
            .bands
            .iter()
            .cloned()
            .filter(|band| band.len() > 1)
            .flatten()
            .collect();
        let got = [bit(&declared), paid, bit(&banded)];
        if got != expected {
            errors.push((line, got));
        }
        cases += 1;
    }
    for (line, got) in &errors {
        eprintln!("attack_rules {line} => {got:?}");
    }
    assert_eq!(cases, 18688);
    assert!(errors.is_empty(), "{} differences", errors.len());
}
