// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;
use crate::finishers::tests::land;
use ironsmith::{CardDefinition, object::CounterType};
use std::collections::BTreeMap;

const OURS: [&str; 4] = ["-", "1", "12", "123"];
const THEIRS: [&str; 4] = ["-", "1", "12", "123"];

const GAVONY: &str =
    "Type: Land\n{T}: Add {C}.\n{2}{G}{W}, {T}: Put a +1/+1 counter on each creature you control.";
const ZENITH: &str = "Mana cost: {X}{B}{B}\nType: Sorcery\nPut X -1/-1 counters on each creature. Shuffle Black Sun's Zenith into its owner's library.";
const GOLDMANE: &str = "Mana cost: {2}{W}{W}\nType: Legendary Planeswalker — Ajani\nLoyalty: 4\n+1: You gain 2 life.\n−1: Put a +1/+1 counter on each creature you control. Those creatures gain vigilance until end of turn.\n−6: Create a white Avatar creature token. It has \"This creature's power and toughness are each equal to your life total.\"";
const STEADFAST: &str = "Mana cost: {3}{W}\nType: Legendary Planeswalker — Ajani\nLoyalty: 4\n+1: Until end of turn, up to one target creature gets +1/+1 and gains first strike, vigilance, and lifelink.\n−2: Put a +1/+1 counter on each creature you control and a loyalty counter on each other planeswalker you control.\n−7: You get an emblem with \"If a source would deal damage to you or a planeswalker you control, prevent all but 1 of that damage.\"";
const LEYLINE: &str = "Mana cost: {2}{G}{G}\nType: Enchantment\nIf Leyline of Abundance is in your opening hand, you may begin the game with it on the battlefield.\nWhenever you tap a creature for mana, add an additional {G}.\n{6}{G}{G}: Put a +1/+1 counter on each creature you control.";
const TRIGGER: &str = "Mana cost: {2}\nType: Enchantment\nAt the beginning of your upkeep, you may put a +1/+1 counter on each creature you control.";
const VIAL: &str = "Mana cost: {1}\nType: Artifact\nAt the beginning of your upkeep, you may put a charge counter on Aether Vial.\n{T}: You may put a creature card with mana value equal to the number of charge counters on Aether Vial from your hand onto the battlefield.";
const BOMB: &str = "Mana cost: {2}\nType: Artifact\n{T}: Put a charge counter on Ratchet Bomb.\n{T}, Sacrifice Ratchet Bomb: Destroy each nonland permanent with mana value equal to the number of charge counters on Ratchet Bomb.";
const KRUMAR: &str = "Mana cost: {1}{B}\nType: Creature — Human Cleric\nPower/Toughness: 2/2\n{X}{B}, {T}, Pay X life: This creature endures X. Activate only as a sorcery.";
const HOSTS: [(&str, &str); 4] = [
    (
        "Fortress Kin-Guard",
        "Mana cost: {1}{W}\nType: Creature — Dog Soldier\nPower/Toughness: 1/2\nWhen this creature enters, it endures 1.",
    ),
    (
        "Probe Wall",
        "Mana cost: {1}\nType: Creature — Wall\nPower/Toughness: 0/1\nDefender\nWhen this creature enters, it endures 3.",
    ),
    (
        "Probe Raider",
        "Mana cost: {2}\nType: Creature\nPower/Toughness: 2/2\nHaste\nWhen this creature enters, it endures 2.",
    ),
    (
        "Probe Striker",
        "Mana cost: {2}\nType: Creature\nPower/Toughness: 2/2\nWhenever this creature attacks, it endures 2.",
    ),
];

// The position of the nth activated ability that is not a mana ability.
fn activated(def: &CardDefinition, n: usize) -> usize {
    def.abilities
        .iter()
        .enumerate()
        .filter(|(_, a)| matches!(&a.kind, AbilityKind::Activated(act) if !act.is_mana_ability()))
        .nth(n)
        .map(|(i, _)| i)
        .unwrap()
}

fn army(g: &mut GameState, who: PlayerId, board: &str) -> Vec<ObjectId> {
    board
        .bytes()
        .filter(|&k| k != b'-')
        .map(|k| {
            let size = (k - b'0') as i32;
            let def = creature("Probe", (size, size)).mana_cost(mana(3)).build();
            let id = g.create_object_from_definition(&def, who, Zone::Battlefield);
            g.remove_summoning_sickness(id);
            id
        })
        .collect()
}

fn window(g: &mut GameState, p: PlayerId, q: PlayerId, w: usize) {
    g.turn.turn_number = 7;
    g.turn.active_player = if matches!(w, 1 | 4) { q } else { p };
    (g.turn.phase, g.turn.step) = match w {
        0 => (Phase::FirstMain, None),
        1 => (Phase::Combat, Some(Step::DeclareBlockers)),
        2 => (Phase::NextMain, None),
        _ => (Phase::Ending, Some(Step::End)),
    };
}

fn x_value(ai: &mut ForgeController, g: &GameState, p: PlayerId, id: ObjectId) -> i64 {
    let mut c = NumberContext::new(p, Some(id), 0, 99, "");
    c.is_x_value = true;
    ai.decide_number(g, &c) as i64
}

fn options(p: PlayerId, source: ObjectId) -> SelectOptionsContext {
    SelectOptionsContext::new(
        p,
        Some(source),
        "",
        (0..2).map(|i| SelectableOption::new(i, "")).collect(),
        1,
        1,
    )
}

#[test]
fn java_mass_counters_charge_and_endure() {
    // The printed rules refer to the source by name, including in the
    // shuffle instruction and opening-hand replacement.
    let cards = [
        ("Gavony Township", GAVONY),
        ("Black Sun's Zenith", ZENITH),
        ("Ajani Goldmane", GOLDMANE),
        ("Ajani Steadfast", STEADFAST),
        ("Leyline of Abundance", LEYLINE),
    ].map(|(name, text)| compile(name, text));
    let other = compile("ProbeW", "Mana cost: {3}\nType: Planeswalker\nLoyalty: 5");
    let trigger = compile("Probe Trigger", TRIGGER);
    let vial = compile("Aether Vial", VIAL);
    let bomb = compile("Ratchet Bomb", BOMB);
    let krumar = compile("Krumar Initiate", KRUMAR);
    let hosts = HOSTS.map(|(name, text)| compile(name, text));
    let relic = compile("Relic", "Mana cost: {6}\nType: Artifact");
    let lands = [
        land("Plains", ironsmith::Subtype::Plains),
        land("Swamp", ironsmith::Subtype::Swamp),
        land("Forest", ironsmith::Subtype::Forest),
    ];
    let mut errors: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut counts: BTreeMap<String, usize> = BTreeMap::new();
    for line in include_str!("counters_all.txt").lines() {
        let f: Vec<_> = line.split_whitespace().collect();
        let n = |i: usize| f[i].parse::<i64>().unwrap();
        let mut g = GameState::new(vec!["A".into(), "B".into()], 20);
        let [p, q] = [0, 1].map(PlayerId::from_index);
        let profile = java_profile(f[1]);
        let (key, got, want) = match f[0] {
            "A" => {
                let (card, extra, ours, theirs, w, seed) = (
                    n(2) as usize,
                    n(3),
                    n(4) as usize,
                    n(5) as usize,
                    n(6) as usize,
                    n(7) as u64,
                );
                window(&mut g, p, q, w);
                army(&mut g, p, OURS[ours]);
                army(&mut g, q, THEIRS[theirs]);
                let def = &cards[card];
                let zone = if card == 1 {
                    Zone::Hand
                } else {
                    Zone::Battlefield
                };
                let id = g.create_object_from_definition(def, p, zone);
                let mut add = |land: &CardDefinition, count: i64| {
                    for _ in 0..count {
                        g.create_object_from_definition(land, p, Zone::Battlefield);
                    }
                };
                match card {
                    0 => {
                        add(&lands[0], 2);
                        add(&lands[2], 2);
                    }
                    1 => add(&lands[1], extra),
                    4 => add(&lands[2], 8),
                    _ => (),
                }
                if matches!(card, 2 | 3) {
                    set_loyalty(&mut g, id, 4);
                    if extra == 1 {
                        let w = g.create_object_from_definition(&other, p, Zone::Battlefield);
                        set_loyalty(&mut g, w, 5);
                    }
                }
                let action = if card == 1 {
                    cast(id)
                } else {
                    LegalAction::ActivateAbility {
                        source: id,
                        ability_index: activated(def, if matches!(card, 2 | 3) { 1 } else { 0 }),
                    }
                };
                let mut ai = ForgeController::new(seed);
                ai.set_seat(p, profile, &[]);
                let ctx =
                    PriorityContext::new(&g, p, vec![action.clone(), LegalAction::PassPriority])
                        .unwrap();
                let play = ai.decide_priority(&g, &ctx) == action;
                let x = if play && card == 1 {
                    x_value(&mut ai, &g, p, id)
                } else {
                    n(9)
                };
                (
                    format!("A{card}"),
                    (i64::from(play), if play { x } else { 0 }),
                    (n(8), if n(8) == 1 { n(9) } else { 0 }),
                )
            }
            "T" => {
                let (ours, theirs, w) = (n(2) as usize, n(3) as usize, n(4) as usize);
                window(&mut g, p, q, w);
                army(&mut g, p, OURS[ours]);
                army(&mut g, q, THEIRS[theirs]);
                let id = g.create_object_from_definition(&trigger, p, Zone::Battlefield);
                let mut ai = ForgeController::new(7);
                ai.set_seat(p, profile, &[]);
                let yes = ai.decide_boolean(&g, &BooleanContext::new(p, Some(id), ""));
                ("T".into(), (i64::from(yes), 0), (n(5), 0))
            }
            "V" => {
                let counters = n(3) as u32;
                window(&mut g, p, q, 0);
                let id = g.create_object_from_definition(&vial, p, Zone::Battlefield);
                if counters > 0 {
                    g.add_counters(id, CounterType::Charge, counters);
                }
                let mut deck = vec![vial.clone(), relic.clone()];
                for k in f[2].bytes().filter(|&k| k != b'-') {
                    let size = (k - b'0') as i32;
                    deck.push(
                        creature(&format!("Probe{}", k as char), (size, size))
                            .mana_cost(mana(size as u32))
                            .build(),
                    );
                }
                for def in &deck[1..] {
                    g.create_object_from_definition(def, p, Zone::Library);
                }
                let mut ai = ForgeController::new(7);
                ai.set_seat(p, profile, &deck);
                let yes = ai.decide_boolean(&g, &BooleanContext::new(p, Some(id), ""));
                ("V".into(), (i64::from(yes), 0), (n(4), 0))
            }
            "R" => {
                let counters = n(3) as u32;
                window(&mut g, p, q, 2);
                let id = g.create_object_from_definition(&bomb, p, Zone::Battlefield);
                if counters > 0 {
                    g.add_counters(id, CounterType::Charge, counters);
                }
                for k in f[2].bytes().filter(|&k| k != b'-') {
                    if k == b'L' {
                        g.create_object_from_definition(&lands[2], q, Zone::Battlefield);
                    } else {
                        let mv = k - b'0';
                        let text = if mv == 0 {
                            "Type: Artifact".to_string()
                        } else {
                            format!("Mana cost: {{{mv}}}\nType: Artifact")
                        };
                        let def = compile(&format!("Relic{mv}"), &text);
                        g.create_object_from_definition(&def, q, Zone::Battlefield);
                    }
                }
                let action = LegalAction::ActivateAbility {
                    source: id,
                    ability_index: activated(&bomb, 0),
                };
                let mut ai = ForgeController::new(7);
                ai.set_seat(p, profile, &[]);
                let ctx =
                    PriorityContext::new(&g, p, vec![action.clone(), LegalAction::PassPriority])
                        .unwrap();
                let play = ai.decide_priority(&g, &ctx) == action;
                ("R".into(), (i64::from(play), 0), (n(4), 0))
            }
            "E" => {
                let (h, s) = (n(2) as usize, n(3) as usize);
                g.turn.turn_number = 7;
                g.turn.active_player = if s == 4 { q } else { p };
                (g.turn.phase, g.turn.step) = match s {
                    2 => (Phase::NextMain, None),
                    3 => (Phase::Combat, Some(Step::DeclareAttackers)),
                    _ => (Phase::FirstMain, None),
                };
                let id = g.create_object_from_definition(&hosts[h], p, Zone::Battlefield);
                if s == 0 {
                    g.set_summoning_sick(id);
                } else {
                    g.remove_summoning_sickness(id);
                }
                army(&mut g, q, f[4]);
                if s == 3 {
                    let mut c = ironsmith::CombatState::default();
                    c.attackers.push(ironsmith::AttackerInfo {
                        creature: id,
                        target: AttackTarget::Player(q),
                    });
                    g.combat = Some(c);
                    g.tap(id);
                }
                let mut ai = ForgeController::new(7);
                ai.set_seat(p, profile, &[]);
                let chosen = ai.decide_options(&g, &options(p, id));
                let counters = i64::from(chosen.as_slice() == [0]);
                (format!("E{h}"), (counters, 0), (n(5), 0))
            }
            "K" => {
                let (w, swamps, life) = (n(2) as usize, n(3), n(4) as i32);
                window(&mut g, p, q, w);
                g.players[p.index()].life = life;
                let id = g.create_object_from_definition(&krumar, p, Zone::Battlefield);
                g.remove_summoning_sickness(id);
                for _ in 0..swamps {
                    g.create_object_from_definition(&lands[1], p, Zone::Battlefield);
                }
                let action = LegalAction::ActivateAbility {
                    source: id,
                    ability_index: activated(&krumar, 0),
                };
                let mut ai = ForgeController::new(7);
                ai.set_seat(p, profile, &[]);
                let ctx =
                    PriorityContext::new(&g, p, vec![action.clone(), LegalAction::PassPriority])
                        .unwrap();
                let play = ai.decide_priority(&g, &ctx) == action;
                let x = if play {
                    x_value(&mut ai, &g, p, id)
                } else {
                    -1
                };
                ("K".into(), (i64::from(play), x), (n(5), n(6)))
            }
            other => panic!("unknown row {other}"),
        };
        *counts.entry(key.clone()).or_default() += 1;
        if got != want {
            errors
                .entry(key)
                .or_default()
                .push(format!("{line} got {got:?}"));
        }
    }
    let total: usize = counts.values().sum();
    assert_eq!(total, 6240, "{counts:?}");
    let summary: Vec<_> = errors
        .iter()
        .map(|(k, v)| {
            format!(
                "{k}: {} of {} {:#?}",
                v.len(),
                counts[k],
                &v[..v.len().min(6)]
            )
        })
        .collect();
    assert!(errors.is_empty(), "{}", summary.join("\n"));
}
