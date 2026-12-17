// SPDX-License-Identifier: GPL-3.0-or-later
// SimCacheReference: the effect cache of SimulationController and complete
// stack resolution of GameSimulator, compared through the spell picker.
use super::*;
use crate::finishers::tests::land;

fn sorcery(name: &str, text: &str) -> ironsmith::cards::CardDefinition {
    compile(
        name,
        &format!("Mana cost: {{1}}\nType: Sorcery\n{name} {text}"),
    )
}

fn hand_card(name: &str) -> ironsmith::cards::CardDefinition {
    match name {
        "Ping" => sorcery(name, "deals 1 damage to any target."),
        "Flame" => sorcery(name, "deals 2 damage to any target."),
        "Bolt" => sorcery(name, "deals 3 damage to any target."),
        "Growth" => compile(
            name,
            "Mana cost: {1}\nType: Sorcery\nTarget creature gets +2/+2 until end of turn.",
        ),
        "Edict" => compile(
            name,
            "Mana cost: {1}\nType: Sorcery\nTarget player sacrifices a creature.",
        ),
        "Bear" => creature("Bear", (2, 2)).mana_cost(mana(1)).build(),
        _ => panic!("unknown card {name}"),
    }
}

fn size(text: &str) -> (i32, i32) {
    let (p, t) = text.split_once('/').unwrap();
    (p.parse().unwrap(), t.parse().unwrap())
}

#[test]
fn java_simulation_cache_and_stack() {
    let forest = land("Forest", ironsmith::Subtype::Forest);
    let mut errors = vec![];
    let mut cases = 0;
    // Java's seed only reaches the random number generator, and none of
    // these boards consults it. Each profile and board is searched once.
    let mut seen = std::collections::HashMap::new();
    for line in include_str!("simulation_fidelity.txt").lines() {
        let f: Vec<_> = line.split_whitespace().collect();
        let (expected, board) = f[2..].split_last().unwrap();
        let key = format!("{} {}", f[0], board.join(" "));
        if let Some(answer) = seen.get(&key) {
            if answer != expected {
                errors.push(format!("{line} => {answer}"));
            }
            cases += 1;
            continue;
        }
        let (mut g, p, q, mut agent) = setup_profile(java_profile(f[0]));
        g.turn.phase = Phase::NextMain;
        g.turn.turn_number = 5;
        g.turn.priority_player = Some(p);
        let mut enemies = vec![];
        let put = |g: &mut GameState, def: &ironsmith::cards::CardDefinition, owner| {
            let id = g.create_object_from_definition(def, owner, Zone::Battlefield);
            g.remove_summoning_sickness(id);
            id
        };
        let lands = match f[2] {
            "B" => f[3].parse().unwrap(),
            _ => 3,
        };
        for _ in 0..lands {
            put(&mut g, &forest, p);
        }
        let mut hand = vec![];
        match f[2] {
            "B" => {
                for n in [f[5], f[6]] {
                    let n = n.parse().unwrap();
                    if n > 0 {
                        let def = creature("Enemy", (n, n)).mana_cost(mana(1)).build();
                        enemies.push(put(&mut g, &def, q));
                    }
                }
                hand.extend(f[4].split(',').map(hand_card));
            }
            "P" => {
                if f[3] == "true" {
                    put(
                        &mut g,
                        &compile(
                            "Panharmonicon",
                            "Mana cost: {4}\nType: Artifact\nIf an artifact or creature entering causes a triggered ability of a permanent you control to trigger, that ability triggers an additional time.",
                        ),
                        p,
                    );
                }
                let warden = compile(
                    "Warden",
                    "Mana cost: {1}\nType: Creature\nPower/Toughness: 1/1\nWhenever another creature enters, you gain 1 life.",
                );
                for _ in 0..f[4].parse().unwrap() {
                    put(&mut g, &warden, p);
                }
                hand.push(compile(
                    "Herald",
                    &format!(
                        "Mana cost: {{3}}\nType: Creature\nPower/Toughness: 1/1\nWhen Herald enters, you gain {} life.",
                        f[5]
                    ),
                ));
                hand.push(creature("Brute", size(f[6])).mana_cost(mana(3)).build());
            }
            "C" => {
                let enemy = creature("Enemy", (3, 3)).mana_cost(mana(1)).build();
                enemies.push(put(&mut g, &enemy, q));
                // Forge reads the real library. The port only simulates
                // remembered cards, so the fixture's library is known.
                let mut library = vec![];
                for name in f[3].split(',').rev() {
                    let def = match name {
                        "Cub" => creature("Cub", (3, 3)).mana_cost(mana(2)).build(),
                        "Giant" => creature("Giant", (6, 6)).mana_cost(mana(4)).build(),
                        "Forest" => forest.clone(),
                        other => hand_card(other),
                    };
                    library.push(g.create_object_from_definition(&def, p, Zone::Library));
                }
                library.reverse();
                g.remember_library_group(p, p, &library, false);
                hand.push(compile(
                    "Cascader",
                    "Mana cost: {3}\nType: Creature\nPower/Toughness: 2/2\nCascade",
                ));
                hand.push(creature("Brute", size(f[4])).mana_cost(mana(3)).build());
            }
            other => panic!("unknown section {other}"),
        }
        let mut actions: Vec<_> = hand
            .iter()
            .map(|def| cast(g.create_object_from_definition(def, p, Zone::Hand)))
            .collect();
        actions.push(LegalAction::PassPriority);
        let ctx = PriorityContext::new(&g, p, actions).unwrap();
        let mut counts = [0; 3];
        let play = pick(
            &g,
            &crate::TriggerQueue::new(),
            &ironsmith::PriorityLoopState::new(2),
            &ctx,
            &mut agent.forge[p.index()],
            DeckStats::default(),
            &mut counts,
        );
        let answer = match play {
            None => "none".to_string(),
            Some(play) => match play.action {
                LegalAction::CastSpell { spell_id, .. } => {
                    let target = match play.choices.targets.as_deref() {
                        Some([Target::Player(id), ..]) if *id == q => "opponent".to_string(),
                        Some([Target::Player(_), ..]) => "self".to_string(),
                        Some([Target::Object(id), ..]) => enemies
                            .iter()
                            .position(|e| e == id)
                            .map(|i| format!("e{i}"))
                            .unwrap_or_else(|| g.object(*id).unwrap().name.to_string()),
                        _ => "-".to_string(),
                    };
                    format!("{}:{target}", g.object(spell_id).unwrap().name)
                }
                LegalAction::PassPriority => "pass".to_string(),
                other => format!("{other:?}"),
            },
        };
        if answer != *expected {
            errors.push(format!("{line} => {answer}"));
        }
        seen.insert(key, answer);
        cases += 1;
    }
    assert_eq!(cases, 656);
    assert!(
        errors.is_empty(),
        "{} differences:\n{}",
        errors.len(),
        errors.join("\n")
    );
}
