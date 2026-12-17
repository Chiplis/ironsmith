// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;
use ironsmith::{cards::CardDefinition, game_state::StackEntry};

const SPELLS: [(&str, &str); 6] = [
    (
        "Reanimate",
        "Mana cost: {B}\nType: Sorcery\nPut target creature card from a graveyard onto the battlefield under your control. You lose life equal to its mana value.",
    ),
    (
        "Unearth",
        "Mana cost: {B}\nType: Sorcery\nReturn target creature card with mana value 3 or less from your graveyard to the battlefield.\nCycling {2}",
    ),
    (
        "Raise Dead",
        "Mana cost: {B}\nType: Sorcery\nReturn target creature card from your graveyard to your hand.",
    ),
    (
        "Unsummon",
        "Mana cost: {U}\nType: Instant\nReturn target creature to its owner's hand.",
    ),
    (
        "Demonic Tutor",
        "Mana cost: {1}{B}\nType: Sorcery\nSearch your library for a card, put that card into your hand, then shuffle.",
    ),
    (
        "Sneak Attack",
        "Mana cost: {3}{R}\nType: Enchantment\n{R}: You may put a creature card from your hand onto the battlefield. That creature gains haste. Sacrifice the creature at the beginning of the next end step.",
    ),
];

struct Cards {
    spells: Vec<CardDefinition>,
    other: std::collections::HashMap<u8, CardDefinition>,
}

impl Cards {
    fn new() -> Self {
        let mut other = std::collections::HashMap::new();
        for (k, name) in [
            (b'S', "Swamp"),
            (b'I', "Island"),
            (b'M', "Mountain"),
            (b'F', "Forest"),
        ] {
            other.insert(k, compile(name, &format!("Type: Basic Land — {name}")));
        }
        other.insert(
            b'K',
            compile(
                "Kor Skyfisher",
                "Mana cost: {1}{W}\nType: Creature — Kor Soldier\nPower/Toughness: 2/3\nFlying\nWhen this creature enters, return a permanent you control to its owner's hand.",
            ),
        );
        other.insert(
            b'C',
            compile(
                "Azorius Chancery",
                "Type: Land\nThis land enters tapped.\nWhen this land enters, return a land you control to its owner's hand.\n{T}: Add {W}{U}.",
            ),
        );
        other.insert(
            b'W',
            compile(
                "Man-o'-War",
                "Mana cost: {2}{U}\nType: Creature — Jellyfish\nPower/Toughness: 2/2\nWhen this creature enters, return target creature to its owner's hand.",
            ),
        );
        other.insert(
            b'G',
            compile(
                "Sigrid, God-Favored",
                "Mana cost: {1}{W}{W}\nType: Legendary Creature — Human Warrior\nPower/Toughness: 2/2\nFlash\nFirst strike, protection from God creatures\nWhen Sigrid enters, exile up to one target attacking or blocking creature until Sigrid leaves the battlefield.",
            ),
        );
        other.insert(b'E', compile("ProbeE", "Mana cost: {3}\nType: Enchantment"));
        other.insert(
            b'L',
            compile(
                "ProbeL",
                "Mana cost: {2}\nType: Artifact\n{T}: You may put a land card from your hand onto the battlefield.",
            ),
        );
        other.insert(
            b'P',
            compile(
                "Roaring Primadox",
                "Mana cost: {3}{G}\nType: Creature — Beast\nPower/Toughness: 4/4\nAt the beginning of your upkeep, return a creature you control to its owner's hand.",
            ),
        );
        other.insert(
            b'R',
            compile(
                "First Responder",
                "Mana cost: {3}{G}\nType: Creature — Ogre Citizen\nPower/Toughness: 3/3\nVigilance\nAt the beginning of your end step, you may return another creature you control to its owner's hand, then put a number of +1/+1 counters equal to that creature's power on this creature.",
            ),
        );
        other.insert(
            b'V',
            compile(
                "Aviary Mechanic",
                "Mana cost: {1}{W}\nType: Creature — Dwarf Artificer\nPower/Toughness: 2/2\nWhen this creature enters, you may return another permanent you control to its owner's hand.",
            ),
        );
        other.insert(
            b'X',
            compile(
                "ProbeX",
                "Mana cost: {6}\nType: Creature\nPower/Toughness: 4/4\nWhen this creature enters, you lose 4 life.",
            ),
        );
        for n in 1..=6u8 {
            other.insert(
                b'0' + n,
                creature(&format!("Probe{n}"), (n as i32, n as i32))
                    .mana_cost(mana(n as _))
                    .build(),
            );
        }
        Self {
            spells: SPELLS.iter().map(|(n, t)| compile(n, t)).collect(),
            other,
        }
    }
    fn add(&self, g: &mut GameState, owner: PlayerId, keys: &str, zone: Zone) -> Vec<ObjectId> {
        keys.bytes()
            .filter(|&k| k != b'-')
            .map(|k| g.create_object_from_definition(&self.other[&k], owner, zone))
            .collect()
    }
}

fn key(g: &GameState, id: ObjectId) -> String {
    let name = g.object(id).map(|o| o.name.to_string()).unwrap_or_default();
    match name.as_str() {
        "Swamp" => "S".into(),
        "Island" => "I".into(),
        "Mountain" => "M".into(),
        "Forest" => "F".into(),
        "Kor Skyfisher" => "K".into(),
        "Azorius Chancery" => "C".into(),
        "Man-o'-War" => "W".into(),
        "Sigrid, God-Favored" => "G".into(),
        "Roaring Primadox" => "P".into(),
        "First Responder" => "R".into(),
        "Aviary Mechanic" => "V".into(),
        other => other.trim_start_matches("Probe").into(),
    }
}

fn window(g: &mut GameState, p: PlayerId, q: PlayerId, w: usize) {
    g.turn.turn_number = 7;
    g.turn.active_player = if w % 2 == 0 { p } else { q };
    (g.turn.phase, g.turn.step) = match w {
        0 => (Phase::FirstMain, None),
        1 => (Phase::Combat, Some(Step::DeclareAttackers)),
        2 => (Phase::NextMain, None),
        _ => (Phase::Ending, Some(Step::End)),
    };
}

#[test]
fn java_change_zone_casting_and_targets() {
    let cards = Cards::new();
    let mut diff = vec![];
    let mut count = 0;
    for line in include_str!("change_zone.txt").lines() {
        let f: Vec<_> = line.split_whitespace().collect();
        if f[0] != "C" {
            continue;
        }
        count += 1;
        let profile = java_profile(f[1]);
        let spell: usize = f[2].parse().unwrap();
        let (grave, lands, mine) = (f[3], f[4].parse::<usize>().unwrap(), f[5]);
        let w: usize = f[6].parse().unwrap();
        let seed: u64 = f[7].parse().unwrap();
        let (mut g, p, q, _) = setup();
        window(&mut g, p, q, w);
        for id in cards.add(&mut g, p, &format!("SIM{mine}"), Zone::Battlefield) {
            g.remove_summoning_sickness(id);
        }
        cards.add(&mut g, p, &"S".repeat(lands), Zone::Hand);
        let host = if spell == 5 {
            cards.add(&mut g, p, grave, Zone::Hand);
            let id = g.create_object_from_definition(&cards.spells[5], p, Zone::Battlefield);
            g.remove_summoning_sickness(id);
            id
        } else {
            cards.add(&mut g, p, grave, Zone::Graveyard);
            g.create_object_from_definition(&cards.spells[spell], p, Zone::Hand)
        };
        cards.add(&mut g, p, "F2S5", Zone::Library);
        cards.add(&mut g, q, "3", Zone::Graveyard);
        cards.add(&mut g, q, "SSSS", Zone::Library);
        let threat = cards.add(&mut g, q, "4", Zone::Battlefield)[0];
        g.remove_summoning_sickness(threat);
        if w == 1 {
            let mut c = ironsmith::CombatState::default();
            c.attackers.push(ironsmith::AttackerInfo {
                creature: threat,
                target: AttackTarget::Player(p),
            });
            g.combat = Some(c);
        }
        let action = if spell == 5 {
            LegalAction::ActivateAbility {
                source: host,
                ability_index: 0,
            }
        } else {
            cast(host)
        };
        let mut ai = ForgeController::new(seed);
        ai.set_seat(p, profile, &[]);
        let legal = f[9] != "CantPlaySa";
        let mut got = (0, "-".to_string());
        if legal {
            let ctx = PriorityContext::new(&g, p, vec![action.clone(), LegalAction::PassPriority])
                .unwrap();
            if ai.decide_priority(&g, &ctx) == action {
                got.0 = 1;
                if spell < 4 {
                    let program = g.object(host).unwrap().spell_effect.clone().unwrap();
                    let reqs =
                        ironsmith::game_loop::extract_target_requirements_from_program_with_modes(
                            &g,
                            &program,
                            p,
                            Some(host),
                            None,
                        );
                    let reqs = reqs
                        .into_iter()
                        .map(|r| TargetRequirementContext::single("", r.legal_targets))
                        .collect();
                    let c = TargetsContext::new(p, host, "", reqs);
                    let answer = ai.decide_targets(&g, &c);
                    got.1 = match answer.as_slice() {
                        [Target::Object(id)] => format!(
                            "{}{}",
                            if g.object(*id).unwrap().owner == p {
                                0
                            } else {
                                1
                            },
                            key(&g, *id)
                        ),
                        other => format!("{other:?}"),
                    };
                }
            }
        }
        if (got.0, got.1.as_str()) != (f[8].parse().unwrap(), f[10]) {
            diff.push(format!("{line} got {got:?}"));
        }
    }
    assert_eq!(count, 4 * 6 * 4 * 4 * 2 * 4 * 4);
    if let Ok(path) = std::env::var("ZONE_DUMP") {
        std::fs::write(format!("{path}.{count}"), diff.join("\n")).unwrap();
    }
    assert!(
        diff.is_empty(),
        "{} differences {:#?}",
        diff.len(),
        &diff[..diff.len().min(40)]
    );
}

#[test]
fn java_hidden_origin_choices() {
    let cards = Cards::new();
    let mut diff = vec![];
    let mut count = 0;
    for line in include_str!("change_zone.txt").lines() {
        let f: Vec<_> = line.split_whitespace().collect();
        if f[0] != "H" {
            continue;
        }
        count += 1;
        let profile = java_profile(f[1]);
        let kind: usize = f[2].parse().unwrap();
        let (config, held) = (f[3], f[4]);
        let (mut g, p, _, _) = setup();
        window(&mut g, p, PlayerId::from_index(1), 0);
        cards.add(&mut g, p, held, Zone::Hand);
        let mut field = cards.add(
            &mut g,
            p,
            if kind == 2 { "" } else { "SIM" },
            Zone::Battlefield,
        );
        let (source, candidates) = match kind {
            0 => {
                let id = g.create_object_from_definition(&cards.spells[4], p, Zone::Stack);
                g.stack.push(StackEntry::new(id, p));
                (id, cards.add(&mut g, p, config, Zone::Library))
            }
            1 => {
                let id = g.create_object_from_definition(&cards.spells[5], p, Zone::Battlefield);
                field.push(id);
                (id, cards.add(&mut g, p, config, Zone::Hand))
            }
            _ => {
                let id = cards.add(
                    &mut g,
                    p,
                    if kind == 2 { "K" } else { "C" },
                    Zone::Battlefield,
                )[0];
                field.push(id);
                field.extend(cards.add(&mut g, p, config, Zone::Battlefield));
                let fetch = field
                    .iter()
                    .copied()
                    .filter(|&x| kind == 2 || g.object(x).unwrap().is_land())
                    .collect();
                (id, fetch)
            }
        };
        if kind == 3 {
            g.tap(source);
        }
        for &id in &field {
            g.remove_summoning_sickness(id);
        }
        let menu = candidates
            .iter()
            .map(|&id| SelectableObject::new(id, g.object(id).unwrap().name.as_str()))
            .collect();
        let mut c = SelectObjectsContext::new(p, Some(source), "Choose", menu, 1, Some(1));
        c.private_search = kind == 0;
        if kind == 1 {
            c.min = 0;
        }
        let mut got = String::new();
        for seed in 0..4 {
            let mut ai = ForgeController::new(seed);
            ai.set_seat(p, profile, &[]);
            let answer = ai.decide_objects(&g, &c);
            got += &match answer.as_slice() {
                [id] => key(&g, *id),
                _ => "-".into(),
            };
        }
        if got != f[5] {
            diff.push(format!("{line} got {got}"));
        }
    }
    assert_eq!(count, 4 * (7 * 5 + 5 + 7 + 5));
    if let Ok(path) = std::env::var("ZONE_DUMP") {
        std::fs::write(format!("{path}.{count}"), diff.join("\n")).unwrap();
    }
    assert!(
        diff.is_empty(),
        "{} differences {:#?}",
        diff.len(),
        &diff[..diff.len().min(40)]
    );
}

#[test]
fn java_mandatory_entry_triggers() {
    let cards = Cards::new();
    let mut diff = vec![];
    let mut count = 0;
    for line in include_str!("change_zone.txt").lines() {
        let f: Vec<_> = line.split_whitespace().collect();
        if f[0] != "T" {
            continue;
        }
        count += 1;
        let profile = java_profile(f[1]);
        let (trigger, mine, theirs) = (f[2], f[3], f[4]);
        let w: usize = f[5].parse().unwrap();
        let (mut g, p, q, _) = setup();
        window(&mut g, p, q, w);
        let host = cards.add(&mut g, p, &format!("SIM{trigger}"), Zone::Battlefield)[3];
        cards.add(&mut g, p, mine, Zone::Battlefield);
        let enemies = cards.add(&mut g, q, theirs, Zone::Battlefield);
        for id in g.battlefield.clone() {
            g.remove_summoning_sickness(id);
        }
        if w == 1 {
            let mut c = ironsmith::CombatState::default();
            for &creature in &enemies {
                c.attackers.push(ironsmith::AttackerInfo {
                    creature,
                    target: AttackTarget::Player(p),
                });
            }
            g.combat = Some(c);
        }
        let program = g
            .object(host)
            .unwrap()
            .abilities
            .iter()
            .find_map(|a| match &a.kind {
                AbilityKind::Triggered(t) => Some(t.effects.clone()),
                _ => None,
            })
            .unwrap();
        let reqs = ironsmith::game_loop::extract_target_requirements_from_program_with_modes(
            &g,
            &program,
            p,
            Some(host),
            None,
        );
        let reqs = reqs
            .into_iter()
            .map(|r| {
                let mut c = TargetRequirementContext::single("", r.legal_targets);
                c.min_targets = r.min_targets;
                c.max_targets = r.max_targets;
                c
            })
            .collect::<Vec<_>>();
        let mut got = String::new();
        for seed in 0..4 {
            let mut ai = ForgeController::new(seed);
            ai.set_seat(p, profile, &[]);
            let answer = if reqs.iter().all(|r| r.legal_targets.is_empty()) {
                vec![]
            } else {
                ai.decide_targets(&g, &TargetsContext::new(p, host, "", reqs.clone()))
            };
            got += &match answer.as_slice() {
                [Target::Object(id)] => format!(
                    " 1{}{}",
                    if g.object(*id).unwrap().owner == p {
                        0
                    } else {
                        1
                    },
                    key(&g, *id)
                ),
                [] => " 1-".into(),
                other => format!(" {other:?}"),
            };
        }
        if got.split_whitespace().ne(f[6..].iter().copied()) {
            diff.push(format!("{line} got{got}"));
        }
    }
    assert_eq!(count, 4 * 2 * 3 * 4 * 4);
    if let Ok(path) = std::env::var("ZONE_DUMP") {
        std::fs::write(format!("{path}.{count}"), diff.join("\n")).unwrap();
    }
    assert!(
        diff.is_empty(),
        "{} differences {:#?}",
        diff.len(),
        &diff[..diff.len().min(40)]
    );
}

#[test]
fn java_put_from_hand_filter() {
    let cards = Cards::new();
    let mut diff = vec![];
    let mut count = 0;
    for line in include_str!("change_zone.txt").lines() {
        let f: Vec<_> = line.split_whitespace().collect();
        if f[0] != "A" {
            continue;
        }
        count += 1;
        let profile = java_profile(f[1]);
        let which: usize = f[2].parse().unwrap();
        let (held, extra) = (f[3], f[4]);
        let w: usize = f[5].parse().unwrap();
        let (mut g, p, q, _) = setup();
        window(&mut g, p, q, w);
        let mut field = cards.add(&mut g, p, &format!("SIM{extra}"), Zone::Battlefield);
        let host = if which == 0 {
            g.create_object_from_definition(&cards.spells[5], p, Zone::Battlefield)
        } else {
            cards.add(&mut g, p, "L", Zone::Battlefield)[0]
        };
        field.push(host);
        for id in field {
            g.remove_summoning_sickness(id);
        }
        cards.add(&mut g, p, held, Zone::Hand);
        cards.add(&mut g, p, "F2S5", Zone::Library);
        cards.add(&mut g, q, "SSSS", Zone::Library);
        let action = LegalAction::ActivateAbility {
            source: host,
            ability_index: 0,
        };
        let mut got = String::new();
        for seed in 0..4 {
            let mut ai = ForgeController::new(seed);
            ai.set_seat(p, profile, &[]);
            let ctx = PriorityContext::new(&g, p, vec![action.clone(), LegalAction::PassPriority])
                .unwrap();
            got += if ai.decide_priority(&g, &ctx) == action {
                "1"
            } else {
                "0"
            };
        }
        if got != f[6] {
            diff.push(format!("{line} got {got}"));
        }
    }
    assert_eq!(count, 4 * 2 * 6 * 2 * 2);
    assert!(
        diff.is_empty(),
        "{} differences {:#?}",
        diff.len(),
        &diff[..diff.len().min(40)]
    );
}

#[test]
fn java_bounce_own_choices() {
    let cards = Cards::new();
    let mut diff = vec![];
    let mut count = 0;
    for line in include_str!("change_zone.txt").lines() {
        let f: Vec<_> = line.split_whitespace().collect();
        if f[0] != "B" {
            continue;
        }
        count += 1;
        let profile = java_profile(f[1]);
        let (bouncer, config) = (f[2], f[3]);
        let (mut g, p, _, _) = setup();
        window(&mut g, p, PlayerId::from_index(1), 0);
        let mut field = cards.add(&mut g, p, &format!("SIM{bouncer}"), Zone::Battlefield);
        let source = field[3];
        field.extend(cards.add(&mut g, p, config, Zone::Battlefield));
        for &id in &field {
            g.remove_summoning_sickness(id);
        }
        // ChangeType: Creature.YouCtrl, Creature.StrictlyOther+YouCtrl and
        // Permanent.Other+YouCtrl.
        let candidates: Vec<_> = field
            .iter()
            .copied()
            .filter(|&x| match bouncer {
                "P" => g.object(x).unwrap().is_creature(),
                "R" => x != source && g.object(x).unwrap().is_creature(),
                _ => x != source,
            })
            .collect();
        let menu = candidates
            .iter()
            .map(|&id| SelectableObject::new(id, g.object(id).unwrap().name.as_str()))
            .collect();
        let mut c = SelectObjectsContext::new(p, Some(source), "Choose", menu, 1, Some(1));
        if bouncer != "P" {
            c.min = 0;
        }
        let mut got = String::new();
        for seed in 0..4 {
            let mut ai = ForgeController::new(seed);
            ai.set_seat(p, profile, &[]);
            let answer = ai.decide_objects(&g, &c);
            got += &match answer.as_slice() {
                [id] => key(&g, *id),
                _ => "-".into(),
            };
        }
        if got != f[4] {
            diff.push(format!("{line} got {got}"));
        }
    }
    assert_eq!(count, 4 * 3 * 7);
    assert!(
        diff.is_empty(),
        "{} differences {:#?}",
        diff.len(),
        &diff[..diff.len().min(40)]
    );
}
