// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;
use crate::finishers::tests::land;

const SOURCES: [&str; 8] = [
    "Mana cost: {4}\nType: Artifact\n{1}, {T}: Tap target artifact, creature, or land.",
    "Mana cost: {2}{U}\nType: Instant\nTap up to two target creatures.",
    "Mana cost: {1}{W}\nType: Instant\nTap target creature.",
    "Mana cost: {2}{U}{U}\nType: Sorcery\nTap all creatures target player controls.",
    "Type: Land\n{1}, {T}: Tap target creature.",
    "Type: Land\n{1}, {T}: Tap target creature.",
    "Mana cost: {2}\nType: Artifact\n{1}: Tap this artifact.",
    "Mana cost: {X}{1}\nType: Instant\nTap X target creatures.",
];

fn piece(key: u8) -> ironsmith::cards::CardDefinition {
    match key {
        b'1' | b'2' | b'4' | b'T' | b'S' => {
            let n = match key {
                b'T' => 2,
                b'S' => 4,
                k => (k - b'0') as i32,
            };
            creature(&format!("Threat{n}"), (n, n))
                .mana_cost(mana(n as _))
                .build()
        }
        b'R' => compile("Rock", "Mana cost: {2}\nType: Artifact\n{T}: Add {C}."),
        b'U' => compile("Utility", "Type: Land\n{T}: Add {C}."),
        b'B' => compile("Bauble", "Mana cost: {1}\nType: Artifact"),
        b'K' => compile(
            "Phantom",
            "Mana cost: {3}\nType: Creature\nPower/Toughness: 3/3\nWhen this creature becomes the target of a spell or ability, sacrifice it.",
        ),
        _ => panic!("unknown piece {key}"),
    }
}

#[test]
fn java_tap_targets_and_windows() {
    let sources: Vec<_> = SOURCES
        .iter()
        .enumerate()
        .map(|(k, text)| compile(&format!("Source{k}"), text))
        .collect();
    let citadel = compile(
        "Citadel",
        "Mana cost: {2}{R}\nType: Enchantment\nAt the beginning of each player's end step, Citadel deals X damage to that player, where X is the number of untapped lands they control.",
    );
    let forest = land("Forest", ironsmith::Subtype::Forest);
    let pieces: std::collections::HashMap<u8, _> =
        b"124TSRUBK".iter().map(|&b| (b, piece(b))).collect();
    let rows: Vec<_> = include_str!("tap.txt").lines().collect();
    let mut diff = vec![];
    let mut count = 0;
    for group in rows.chunks_exact(4) {
        let f: Vec<_> = group[0].split_whitespace().collect();
        let k: usize = f[0].parse().unwrap();
        let w: usize = f[3].parse().unwrap();
        let (mut g, p, q, _) = setup();
        g.turn.turn_number = 7;
        g.turn.active_player = if (3..=5).contains(&w) { p } else { q };
        (g.turn.phase, g.turn.step) = match w {
            0 => (Phase::Beginning, Some(Step::Upkeep)),
            1 | 4 => (Phase::Combat, Some(Step::BeginCombat)),
            2 => (Phase::Combat, Some(Step::DeclareAttackers)),
            3 => (Phase::FirstMain, None),
            5 => (Phase::NextMain, None),
            _ => (Phase::Ending, Some(Step::End)),
        };
        let mut all = vec![];
        for (who, group) in [(q, f[1]), (p, f[2])] {
            for key in group.bytes().filter(|&b| b != b'-') {
                let id = g.create_object_from_definition(&pieces[&key], who, Zone::Battlefield);
                if key == b'S' {
                    g.set_summoning_sick(id);
                } else {
                    g.remove_summoning_sickness(id);
                }
                if key == b'T' {
                    g.tap(id);
                }
                all.push(id);
            }
        }
        for _ in 0..3 {
            all.push(g.create_object_from_definition(&forest, p, Zone::Battlefield));
        }
        let field = k == 0 || (4..=6).contains(&k);
        let id = g.create_object_from_definition(
            &sources[k],
            p,
            if field { Zone::Battlefield } else { Zone::Hand },
        );
        if field {
            g.remove_summoning_sickness(id);
            all.push(id);
        }
        if k == 4 {
            all.push(g.create_object_from_definition(&citadel, p, Zone::Battlefield));
        }
        let profile = java_profile(f[4]);
        for &line in group {
            let row: Vec<_> = line.split_whitespace().collect();
            let mut memory = Memory::new(row[5].parse().unwrap());
            memory.profile = profile;
            // SpellAbilityRestriction.canPlay: the engine offers a sorcery
            // only in a main phase of its controller's turn.
            let (score, plan) = if k == 3 && !matches!(w, 3 | 5) {
                (0, Plan::default())
            } else if field {
                let act = g
                    .current_abilities(id)
                    .unwrap()
                    .into_iter()
                    .find_map(|a| match a.kind {
                        AbilityKind::Activated(act) if act.mana_output.is_none() => Some(act),
                        _ => None,
                    })
                    .unwrap();
                spell::program_score(&g, p, id, &act.effects, false, Some(&act), &mut memory)
            } else {
                spell::cast(
                    &g,
                    p,
                    id,
                    g.object(id).unwrap(),
                    &ironsmith::CastingMethod::Normal,
                    &mut memory,
                )
            };
            let targets = match plan.announcement.targets.as_deref() {
                Some(list) if score > 0 && !list.is_empty() => list
                    .iter()
                    .map(|t| match *t {
                        Target::Player(who) if who == p => "P".to_string(),
                        Target::Player(_) => "Q".to_string(),
                        Target::Object(x) => all
                            .iter()
                            .position(|&a| a == x)
                            .map_or("?".into(), |i| i.to_string()),
                    })
                    .collect::<Vec<_>>()
                    .join(","),
                _ => "-".into(),
            };
            let got = format!("{} {}", u8::from(score > 0), targets);
            if got != format!("{} {}", row[6], row[7]) {
                diff.push(format!("{line} got {got}"));
            }
            count += 1;
        }
    }
    assert_eq!(count, 51072);
    assert!(
        diff.is_empty(),
        "{} differences {:?}",
        diff.len(),
        &diff[..diff.len().min(400)]
    );
}
