// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;
use crate::finishers::tests::land;
use ironsmith::{CardDefinition, Subtype};
use std::collections::{BTreeMap, HashMap};

fn cards() -> HashMap<&'static str, CardDefinition> {
    let creature = |cost: &str, kind: &str, size: &str, text: &str| {
        format!("Mana cost: {cost}\nType: {kind}\nPower/Toughness: {size}\n{text}")
    };
    let enrage = |name: &str| {
        format!(
            "Enrage — Whenever {name} is dealt damage, create a 1/1 colorless Thopter artifact creature token with flying."
        )
    };
    let watch = |name: &str| format!("Whenever {name} blocks, you gain 2 life.");
    let link = "Whenever enchanted creature deals damage, you gain that much life.";
    [
        ("Plain Attacker", creature("{2}{R}", "Creature — Ogre", "3/3", "")),
        (
            "Enraged Attacker",
            creature("{2}{R}", "Creature — Dinosaur", "3/3", &enrage("Enraged Attacker")),
        ),
        ("Afflicted Attacker", creature("{2}{R}", "Creature — Ogre", "3/3", "Afflict 2")),
        (
            "Blocked Attacker",
            creature(
                "{2}{R}",
                "Creature — Ogre",
                "3/3",
                "Whenever Blocked Attacker becomes blocked, it deals 1 damage to defending player.",
            ),
        ),
        (
            "Striking Attacker",
            creature(
                "{2}{R}",
                "Creature — Ogre",
                "3/3",
                "Whenever Striking Attacker deals combat damage to a creature, draw a card.",
            ),
        ),
        ("Plain Blocker", creature("{2}{W}", "Creature — Wall", "2/4", "")),
        (
            "Watchful Blocker",
            creature("{2}{W}", "Creature — Wall", "2/4", &watch("Watchful Blocker")),
        ),
        (
            "Enraged Blocker",
            creature("{2}{W}", "Creature — Wall", "2/4", &enrage("Enraged Blocker")),
        ),
        ("Lifelink Blocker", creature("{2}{W}", "Creature — Wall", "2/4", "Lifelink")),
        ("Low Plain", creature("{2}{W}", "Creature — Wall", "1/4", "")),
        (
            "Low Watchful",
            creature("{2}{W}", "Creature — Wall", "1/4", &watch("Low Watchful")),
        ),
        (
            "Low Enraged",
            creature("{2}{W}", "Creature — Wall", "1/4", &enrage("Low Enraged")),
        ),
        ("Low Lifelink", creature("{2}{W}", "Creature — Wall", "1/4", "Lifelink")),
        ("Lifelink Chump", creature("{W}", "Creature — Soldier", "1/1", "Lifelink")),
        (
            "Fireslinger",
            creature(
                "{1}{R}",
                "Creature — Human Wizard",
                "1/1",
                "{T}: Fireslinger deals 1 damage to any target and 1 damage to you.",
            ),
        ),
        ("Wolf", creature("{2}", "Creature — Wolf", "2/2", "")),
        (
            "Spirit Link",
            format!("Mana cost: {{W}}\nType: Enchantment — Aura\nEnchant creature\n{link}"),
        ),
        (
            "Armadillo Cloak",
            format!(
                "Mana cost: {{1}}{{G}}{{W}}\nType: Enchantment — Aura\nEnchant creature\nEnchanted creature gets +2/+2 and has trample.\n{link}"
            ),
        ),
        (
            "Mardu Blazebringer",
            creature(
                "{2}{R}",
                "Creature — Ogre Warrior",
                "4/4",
                "When Mardu Blazebringer attacks or blocks, sacrifice it at end of combat.",
            ),
        ),
        (
            "Runaway Carriage",
            creature(
                "{4}",
                "Artifact Creature — Construct",
                "5/6",
                "Trample\nWhenever Runaway Carriage attacks or blocks, sacrifice it at end of combat.",
            ),
        ),
        (
            "Stoic Ephemera",
            creature(
                "{2}{W}",
                "Creature — Spirit",
                "5/5",
                "Defender\nFlying\nWhen Stoic Ephemera blocks, sacrifice it at end of combat.",
            ),
        ),
        (
            "Fog Elemental",
            creature(
                "{2}{U}",
                "Creature — Elemental",
                "4/4",
                "Flying\nWhenever Fog Elemental attacks or blocks, sacrifice it at end of combat.",
            ),
        ),
        (
            "Crumbling Colossus",
            creature(
                "{5}",
                "Artifact Creature — Golem",
                "7/4",
                "Trample\nWhen Crumbling Colossus attacks, sacrifice it at end of combat.",
            ),
        ),
        (
            "Keldon Battlewagon",
            creature(
                "{5}",
                "Artifact Creature — Juggernaut",
                "0/3",
                "Trample\nKeldon Battlewagon can't block.\nWhen Keldon Battlewagon attacks, sacrifice it at end of combat.\nTap an untapped creature you control: Keldon Battlewagon gets +X/+0 until end of turn, where X is the power of the creature tapped this way.",
            ),
        ),
        ("Ogre", creature("{2}{R}", "Creature — Ogre Warrior", "4/4", "")),
        (
            "Walled Ogre",
            creature(
                "{2}{R}",
                "Creature — Ogre Warrior",
                "4/4",
                "Defender\nWhen Walled Ogre blocks, sacrifice it at end of combat.",
            ),
        ),
    ]
    .into_iter()
    .map(|(name, text)| (name, compile(name, &text)))
    .collect()
}

const ATTACKERS: [&str; 5] = [
    "Plain Attacker",
    "Enraged Attacker",
    "Afflicted Attacker",
    "Blocked Attacker",
    "Striking Attacker",
];

const BLOCKERS: [&[&str]; 11] = [
    &["Plain Blocker"],
    &["Watchful Blocker"],
    &["Enraged Blocker"],
    &["Lifelink Blocker"],
    &["Lifelink Chump", "Watchful Blocker"],
    &["Lifelink Chump", "Plain Blocker"],
    &["Lifelink Chump", "Enraged Blocker"],
    &["Lifelink Chump", "Low Plain"],
    &["Lifelink Chump", "Low Watchful"],
    &["Lifelink Chump", "Low Enraged"],
    &["Lifelink Chump", "Low Lifelink"],
];

const EVALUATED: [&str; 8] = [
    "Mardu Blazebringer",
    "Runaway Carriage",
    "Stoic Ephemera",
    "Fog Elemental",
    "Crumbling Colossus",
    "Keldon Battlewagon",
    "Ogre",
    "Walled Ogre",
];

fn add(g: &mut GameState, def: &CardDefinition, owner: PlayerId) -> ObjectId {
    let id = g.create_object_from_definition(def, owner, Zone::Battlefield);
    g.remove_summoning_sickness(id);
    id
}

// A rows: whether the attacker attacks.
fn attack(defs: &HashMap<&str, CardDefinition>, f: &[&str]) -> String {
    let n = |i: usize| f[i].parse::<usize>().unwrap();
    let profile = java_profile(f[0]);
    let (mut g, p, q, _) = setup_profile(profile);
    g.turn.turn_number = 5;
    g.turn.phase = Phase::Combat;
    g.turn.step = Some(Step::DeclareAttackers);
    g.players[q.index()].life = n(4) as i32;
    let mine = add(&mut g, &defs[ATTACKERS[n(2)]], p);
    for name in BLOCKERS[n(3)] {
        add(&mut g, &defs[name], q);
    }
    let options = vec![AttackerOptionContext {
        creature: mine,
        creature_name: String::new(),
        valid_targets: vec![AttackTarget::Player(q)],
        must_attack: false,
    }];
    let ctx = AttackersContext::new(p, options);
    let mut m = Memory::new(0);
    m.profile = profile;
    m.seat_profiles = [profile; 2].into();
    let attacks = combat::attackers(&g, &ctx, &mut m)
        .iter()
        .any(|a| a.creature == mine);
    usize::from(attacks).to_string()
}

// L rows: Fireslinger's decision and targets, then the next roll, as
// DamageLogicReference.decide prints them.
fn ping(defs: &HashMap<&str, CardDefinition>, f: &[&str]) -> String {
    let n = |i: usize| f[i].parse::<usize>().unwrap();
    let profile = java_profile(f[0]);
    let (aura, mine, life, window) = (n(2), n(3) as i32, n(4) as i32, n(5));
    let (mut g, p, q, _) = setup_profile(profile);
    g.turn.turn_number = 7;
    g.turn.active_player = if window < 3 { p } else { q };
    (g.turn.phase, g.turn.step) = match window {
        0 => (Phase::FirstMain, None),
        1 => (Phase::Combat, Some(Step::DeclareAttackers)),
        2 => (Phase::NextMain, None),
        _ => (Phase::Ending, Some(Step::End)),
    };
    if window == 1 {
        g.turn_store.combat_phases_started_this_turn = 1;
    }
    let lands = |g: &mut GameState, zone: Zone, colors: &str| {
        for k in colors.chars() {
            let (name, sub) = match k {
                'W' => ("Plains", Subtype::Plains),
                _ => ("Mountain", Subtype::Mountain),
            };
            g.create_object_from_definition(&land(name, sub), p, zone);
        }
    };
    lands(&mut g, Zone::Battlefield, "WWRRR");
    let host = add(&mut g, &defs["Fireslinger"], p);
    let wolf = add(&mut g, &defs["Wolf"], p);
    lands(&mut g, Zone::Hand, "RRR");
    if aura > 0 {
        let owner = if aura == 4 { q } else { p };
        let name = if aura == 3 {
            "Armadillo Cloak"
        } else {
            "Spirit Link"
        };
        let id = g.create_object_from_definition(&defs[name], owner, Zone::Battlefield);
        let carrier = if aura == 2 { wolf } else { host };
        assert!(
            g.attach_object_to_target(id, ironsmith::object::AttachmentTarget::Object(carrier))
        );
    }
    g.players[p.index()].life = mine;
    g.players[q.index()].life = life;
    let mut memory = Memory::new(0);
    memory.profile = profile;
    let act = g
        .object(host)
        .unwrap()
        .abilities
        .iter()
        .find_map(|a| match &a.kind {
            AbilityKind::Activated(act) if !a.is_mana_ability() => Some(act.clone()),
            _ => None,
        })
        .unwrap();
    let (score, plan) =
        spell::program_score(&g, p, host, &act.effects, false, Some(&act), &mut memory);
    let decision = if score <= 0 {
        "0 0 -".to_string()
    } else {
        let mut tokens: Vec<_> = plan
            .announcement
            .targets
            .clone()
            .unwrap_or_default()
            .into_iter()
            .map(|t| match t {
                Target::Player(who) if who == p => "Y",
                Target::Player(_) => "P",
                Target::Object(id) if g.object(id).is_some_and(|o| g.controller_of(o) == p) => "m",
                Target::Object(_) => "x",
            })
            .collect();
        tokens.sort();
        let tokens = if tokens.is_empty() {
            "-".into()
        } else {
            tokens.join(",")
        };
        format!("1 {} {tokens}", plan.pay_x.unwrap_or(0))
    };
    format!("{decision} {}", memory.percent_roll())
}

// E rows: CreatureEvaluator.evaluateCreature. Keldon Battlewagon's "can't
// block" is a static ability in its script (S:Mode$ CantBlock), which the
// keyword test of CreatureEvaluator ("CARDNAME can't block.") doesn't see,
// while evaluate.rs subtracts 10 for it. That row compares the value
// without the cant-block term.
fn value(defs: &HashMap<&str, CardDefinition>, f: &[&str]) -> String {
    let (mut g, p, _, _) = setup();
    let card = EVALUATED[f[2].parse::<usize>().unwrap()];
    let id = add(&mut g, &defs[card], p);
    let cant_block = if card == "Keldon Battlewagon" { 10 } else { 0 };
    (evaluate::body(&g, id).value + cant_block).to_string()
}

#[test]
fn java_combat_effect_hints() {
    let defs = cards();
    let mut errors = vec![];
    let mut count = BTreeMap::<&str, usize>::new();
    for line in include_str!("combat_hints.txt").lines() {
        let f: Vec<_> = line.split_whitespace().collect();
        let (got, want) = match f[1] {
            "A" => (attack(&defs, &f), f[5..].join(" ")),
            "L" => (ping(&defs, &f), f[6..].join(" ")),
            "E" => (value(&defs, &f), f[3..].join(" ")),
            _ => panic!("{line}"),
        };
        *count.entry(f[1]).or_default() += 1;
        if got != want {
            errors.push(format!("{line} => {got}"));
        }
    }
    for e in &errors {
        eprintln!("combat_hints {e}");
    }
    assert_eq!(count, BTreeMap::from([("A", 440), ("E", 8), ("L", 720)]));
    assert!(errors.is_empty(), "{} differences", errors.len());
}

// The recognizers read compiled triggers, never names.
#[test]
fn combat_hint_recognizers() {
    let defs = cards();
    let (mut g, p, q, _) = setup();
    let id = |g: &mut GameState, name: &str| add(g, &defs[name], p);
    for (name, combat, block, sac) in [
        ("Plain Attacker", false, false, false),
        ("Enraged Attacker", true, true, false),
        ("Afflicted Attacker", true, false, false),
        ("Blocked Attacker", true, false, false),
        ("Striking Attacker", true, true, false),
        ("Watchful Blocker", false, true, false),
        ("Lifelink Blocker", false, false, false),
        ("Mardu Blazebringer", false, false, true),
        ("Stoic Ephemera", false, false, true),
        ("Crumbling Colossus", false, false, true),
        ("Keldon Battlewagon", false, false, true),
        ("Ogre", false, false, false),
    ] {
        let x = id(&mut g, name);
        assert_eq!(combat_hints::combat_effect(&g, x), combat, "{name} combat");
        assert_eq!(combat_hints::block_effect(&g, x), block, "{name} block");
        let abilities = g.current_abilities(x).unwrap();
        assert_eq!(
            combat_hints::sac_end_combat(&abilities),
            sac,
            "{name} sacrifice"
        );
    }
    let bare = id(&mut g, "Wolf");
    assert!(!combat_hints::like_lifelink(&g, bare));
    for name in ["Spirit Link", "Armadillo Cloak"] {
        let carrier = id(&mut g, "Wolf");
        let aura = g.create_object_from_definition(&defs[name], q, Zone::Battlefield);
        assert!(
            g.attach_object_to_target(aura, ironsmith::object::AttachmentTarget::Object(carrier))
        );
        assert!(combat_hints::like_lifelink(&g, carrier), "{name}");
    }
}
