// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;
use crate::finishers::tests::land;
use ironsmith::{CardDefinition, Subtype};

const SPELLS: [(&str, &str); 10] = [
    (
        "Diabolic Edict",
        "Mana cost: {1}{B}\nType: Instant\nTarget player sacrifices a creature.",
    ),
    (
        "Innocent Blood",
        "Mana cost: {B}\nType: Sorcery\nEach player sacrifices a creature.",
    ),
    (
        "Liliana's Triumph",
        "Mana cost: {1}{B}\nType: Instant\nEach opponent sacrifices a creature. If you control a Liliana planeswalker, each opponent also discards a card.",
    ),
    (
        "Barter in Blood",
        "Mana cost: {2}{B}{B}\nType: Sorcery\nEach player sacrifices two creatures.",
    ),
    (
        "Hellion Eruption",
        "Mana cost: {5}{R}\nType: Sorcery\nSacrifice all creatures you control, then create that many 4/4 red Hellion creature tokens.",
    ),
    (
        "Wrath of God",
        "Mana cost: {2}{W}{W}\nType: Sorcery\nDestroy all creatures. They can't be regenerated.",
    ),
    (
        "Purge",
        "Mana cost: {2}{B}\nType: Sorcery\nTarget player sacrifices three creatures.",
    ),
    (
        "Tithe",
        "Mana cost: {X}\nType: Sorcery\nTarget player sacrifices X creatures.",
    ),
    (
        "Offering",
        "Mana cost: {B}\nType: Sorcery\nSacrifice a creature.",
    ),
    (
        "Imperial Edict",
        "Mana cost: {1}{B}\nType: Sorcery\nTarget opponent chooses a creature they control. Destroy that creature.",
    ),
];

fn place(g: &mut GameState, cards: &[CardDefinition], who: PlayerId, group: &str) -> Vec<ObjectId> {
    group
        .bytes()
        .filter(|&ch| ch != b'-')
        .map(|ch| {
            let id = g.create_object_from_definition(
                &cards[super::control_tests::card_index(ch)],
                who,
                Zone::Battlefield,
            );
            g.remove_summoning_sickness(id);
            id
        })
        .collect()
}

fn window(g: &mut GameState, p: PlayerId, q: PlayerId, w: &str) {
    g.turn.turn_number = 7;
    g.turn.active_player = if w == "1" { q } else { p };
    (g.turn.phase, g.turn.step) = match w {
        "0" => (Phase::FirstMain, None),
        "1" => (Phase::Ending, Some(Step::End)),
        _ => (Phase::NextMain, None),
    };
}

fn ability<'a>(o: &'a Object, kind: K) -> &'a ironsmith::ability::ActivatedAbility {
    o.abilities
        .iter()
        .find_map(|a| match &a.kind {
            AbilityKind::Activated(act)
                if act.effects.flattened_default_effects().iter().any(|e| {
                    let mut found = false;
                    fn walk(e: &ironsmith::Effect, k: K, found: &mut bool) {
                        *found |= cards::instruction(e).0.effect_kind() == k;
                        cards::instruction(e).visit_child_effects(&mut |c| walk(c, k, found));
                    }
                    walk(e, kind, &mut found);
                    found
                }) =>
            {
                Some(act)
            }
            _ => None,
        })
        .expect("activated ability")
}

use ironsmith_core::effect_capabilities::EffectKind as K;

#[test]
fn java_sacrifice_and_sweepers() {
    let cards = super::control_tests::cards();
    let spells: Vec<_> = SPELLS.iter().map(|(n, t)| compile(n, t)).collect();
    let triggers = [
        compile(
            "Fleshbag Marauder",
            "Mana cost: {2}{B}\nType: Creature — Zombie Warrior\nPower/Toughness: 3/1\nWhen Fleshbag Marauder enters, each player sacrifices a creature.",
        ),
        compile(
            "Purifier",
            "Mana cost: {4}{W}\nType: Creature — Angel\nPower/Toughness: 4/4\nWhen this creature enters, destroy all creatures.",
        ),
        compile(
            "Wei Assassins",
            "Mana cost: {3}{B}{B}\nType: Creature — Human Soldier Assassin\nPower/Toughness: 3/2\nWhen Wei Assassins enters, target opponent chooses a creature they control. Destroy that creature.",
        ),
    ];
    let party = compile(
        "Raiding Party",
        "Mana cost: {2}{R}\nType: Enchantment\nRaiding Party can't be the target of white spells or abilities from white sources.\nSacrifice an Orc: Each player may tap any number of untapped white creatures they control. For each creature tapped this way, that player chooses up to two Plains. Then destroy all Plains that weren't chosen this way by any player.",
    );
    let plains = land("Plains", Subtype::Plains);
    let knight = compile(
        "Knight",
        "Mana cost: {1}{W}\nType: Creature — Knight\nPower/Toughness: 2/2",
    );
    let minsc = compile(
        "Minsc & Boo, Timeless Heroes",
        "Mana cost: {2}{R}{G}\nType: Legendary Planeswalker — Minsc\nLoyalty: 3\nWhen Minsc & Boo, Timeless Heroes enters and at the beginning of your upkeep, you may create Boo, a legendary 1/1 red Hamster creature token with trample and haste.\n+1: Put three +1/+1 counters on up to one target creature with trample or haste.\n−2: Sacrifice a creature. When you do, Minsc & Boo, Timeless Heroes deals X damage to any target, where X is that creature's power. If the sacrificed creature was a Hamster, draw X cards.",
    );
    let dragon = compile(
        "Vaevictis Asmadi, the Dire",
        "Mana cost: {3}{B}{R}{G}\nType: Legendary Creature — Elder Dragon\nPower/Toughness: 6/6\nFlying",
    );
    let prison = compile(
        "Icy Prison",
        "Mana cost: {U}{U}\nType: Enchantment\nAt the beginning of your upkeep, sacrifice Icy Prison unless any player pays {3}.",
    );
    let mut counts = std::collections::BTreeMap::<&str, usize>::new();
    let mut errors = std::collections::BTreeMap::<String, Vec<String>>::new();
    for line in include_str!("sacrifice_ai.txt").lines() {
        let f: Vec<_> = line.split_whitespace().collect();
        let n = |i: usize| f[i].parse::<i32>().unwrap();
        let (mut g, p, q, _) = setup();
        *counts.entry(f[0]).or_default() += 1;
        let (key, got, expected) = match f[0] {
            "C" => {
                // C profile spell theirs ours window seed willing target x
                let k = n(2) as usize;
                place(&mut g, &cards, q, f[3]);
                place(&mut g, &cards, p, &format!("{}LLL", f[4]));
                window(&mut g, p, q, f[5]);
                let mut spell = spells[k].clone();
                if f[5] == "1" && spell.card.card_types.contains(&CardType::Sorcery) {
                    spell.card.card_types = vec![CardType::Instant];
                }
                let id = g.create_object_from_definition(&spell, p, Zone::Hand);
                let mut memory = Memory::new(n(6) as u64);
                memory.profile = java_profile(f[1]);
                let (score, plan) = spell::cast(
                    &g,
                    p,
                    id,
                    g.object(id).unwrap(),
                    &ironsmith::CastingMethod::Normal,
                    &mut memory,
                );
                let target = match plan.announcement.targets.as_deref() {
                    Some([Target::Player(x), ..]) if score > 0 => {
                        if *x == p {
                            1
                        } else {
                            2
                        }
                    }
                    _ => 0,
                };
                if score > 0 && k == 7 {
                    // Forge records X = 0 (see NOTICE.md); the port pays
                    // the maximum affordable X with three lands.
                    assert_eq!(plan.pay_x, Some(3), "{line}");
                }
                (
                    format!("C {}", SPELLS[k].0),
                    format!("{} {}", i32::from(score > 0), target),
                    format!("{} {}", f[7], f[8]),
                )
            }
            "T" => {
                // T profile card theirs ours window mandatory willing
                let k = n(2) as usize;
                place(&mut g, &cards, q, f[3]);
                place(&mut g, &cards, p, &format!("{}LLL", f[4]));
                window(&mut g, p, q, f[5]);
                let id = g.create_object_from_definition(&triggers[k], p, Zone::Hand);
                let program = g
                    .object(id)
                    .unwrap()
                    .abilities
                    .iter()
                    .find_map(|a| match &a.kind {
                        AbilityKind::Triggered(t) => Some(t.effects.clone()),
                        _ => None,
                    })
                    .unwrap();
                let mut memory = Memory::new(0);
                memory.profile = java_profile(f[1]);
                let yes = spell::sacrifice::trigger(&g, p, id, &program, f[6] == "1", &mut memory)
                    .expect("recognized trigger");
                (
                    format!("T {k} {}", f[6]),
                    i32::from(yes).to_string(),
                    f[7].to_string(),
                )
            }
            "R" => {
                // R ourPlains ourWhite ourTapped theirPlains theirWhite theirOther
                let id = g.create_object_from_definition(&party, p, Zone::Battlefield);
                for _ in 0..[0, 1, 3][n(1) as usize] {
                    g.create_object_from_definition(&plains, p, Zone::Battlefield);
                }
                for i in 0..n(2) + n(3) {
                    let k = g.create_object_from_definition(&knight, p, Zone::Battlefield);
                    if i >= n(2) {
                        g.tap(k);
                    }
                }
                for _ in 0..n(4) * 2 {
                    g.create_object_from_definition(&plains, q, Zone::Battlefield);
                }
                for _ in 0..n(5) {
                    g.create_object_from_definition(&knight, q, Zone::Battlefield);
                }
                if n(6) == 1 {
                    place(&mut g, &cards, q, "4");
                }
                window(&mut g, p, q, "0");
                let o = g.object(id).unwrap().clone();
                let act = ability(&o, K::DestroyEffect);
                let mut memory = Memory::new(0);
                let score =
                    spell::program_score(&g, p, id, &act.effects, false, Some(act), &mut memory).0;
                (
                    "R".to_string(),
                    i32::from(score > 0).to_string(),
                    f[7].to_string(),
                )
            }
            "L" => {
                // L ours theirs life willing
                place(&mut g, &cards, p, f[1]);
                let id = g.create_object_from_definition(&minsc, p, Zone::Battlefield);
                place(&mut g, &cards, q, f[2]);
                g.players[q.index()].life = n(3);
                window(&mut g, p, q, "0");
                let o = g.object(id).unwrap().clone();
                let act = ability(&o, K::SacrificePlayerEffect);
                let mut memory = Memory::new(0);
                let score =
                    spell::program_score(&g, p, id, &act.effects, false, Some(act), &mut memory).0;
                (
                    "L".to_string(),
                    i32::from(score > 0).to_string(),
                    f[4].to_string(),
                )
            }
            "E" => {
                // E ours theirs own opp
                let host = g.create_object_from_definition(&dragon, p, Zone::Battlefield);
                let mut mine = vec![host];
                mine.extend(place(&mut g, &cards, p, f[1]));
                let others = place(&mut g, &cards, q, f[2]);
                let all: Vec<_> = mine.iter().chain(&others).copied().collect();
                let mut memory = Memory::new(0);
                let chosen = spell::sacrifice::sac_one_each(&g, p, host, &all, &mut memory);
                let index = |list: &[ObjectId]| {
                    chosen
                        .iter()
                        .find_map(|c| list.iter().position(|x| x == c))
                        .map_or(-1, |i| i as i32)
                };
                (
                    "E".to_string(),
                    format!("{} {}", index(&mine), index(&others)),
                    format!("{} {}", f[3], f[4]),
                )
            }
            "U" => {
                // U controller payers willing
                let controller = if f[1] == "0" { p } else { q };
                let id = g.create_object_from_definition(&prison, controller, Zone::Battlefield);
                for _ in 0..3 {
                    place(&mut g, &cards, p, "L");
                }
                let memory = Memory::new(0);
                let o = g.object(id).unwrap();
                let offer = costs::offers(o)[0];
                let yes = if f[2] == "2" {
                    let c = BooleanContext::new(
                        p,
                        Some(id),
                        format!("{} to prevent effect?", offer.cost.display()),
                    );
                    costs::unless(&g, &c, &memory).expect("sacrifice unless offer")
                } else {
                    // A single payer: the default willPayUnlessCost.
                    !spell::sacrifice::refuses_unless(&g, p, controller, false, &offer.effects)
                        && costs::will_pay_unless(&g, p, id, controller == p, false, &[], &memory)
                };
                (
                    "U".to_string(),
                    i32::from(yes).to_string(),
                    f[3].to_string(),
                )
            }
            _ => panic!("{line}"),
        };
        if got != expected {
            errors
                .entry(key)
                .or_default()
                .push(format!("{line} => {got}"));
        }
    }
    let summary: Vec<_> = errors
        .iter()
        .map(|(k, v)| format!("{k}: {} e.g. {:?}", v.len(), &v[..v.len().min(6)]))
        .collect();
    assert!(errors.is_empty(), "{summary:#?}");
    assert_eq!(
        counts.into_iter().collect::<Vec<_>>(),
        [
            ("C", 23040),
            ("E", 56),
            ("L", 72),
            ("R", 324),
            ("T", 3456),
            ("U", 4)
        ]
    );
}
