// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;
use crate::finishers::tests::land;
use combat_predict::Pair;
use ironsmith::{
    cards::CardDefinition,
    object::AttachmentTarget,
    {AttackerInfo, CombatState},
};
use std::collections::HashMap;

const MANA: [(usize, usize); 5] = [(0, 0), (1, 0), (0, 1), (1, 1), (4, 1)];
const ATTACKERS: [&str; 11] = [
    "Bear",
    "Bushido Bear",
    "Flanking Bear",
    "Frost Giant",
    "Shivan Dragon",
    "River Boa",
    "Sylvan Basilisk",
    "Elven Warhounds",
    "Shielded Bear",
    "Shape Stealer",
    "Godsend Bear",
];
const BLOCKERS: [&str; 12] = [
    "Bear",
    "Ogre",
    "Bushido Bear",
    "Flanking Bear",
    "River Boa",
    "Serene Master",
    "Shielded Bear",
    "Big",
    "Shape Stealer",
    "Sylvan Basilisk",
    "Shivan Dragon",
    "Godsend Bear",
];

fn library() -> HashMap<&'static str, CardDefinition> {
    let generic = |cost: &str, pt: &str, extra: &str| {
        format!("Mana cost: {cost}\nType: Creature — Beast\nPower/Toughness: {pt}\n{extra}")
    };
    let texts: Vec<(&str, String)> = vec![
        ("Bear", generic("{1}{G}", "2/2", "")),
        ("Ogre", generic("{2}{R}", "3/3", "")),
        ("Big", generic("{4}{G}", "5/5", "")),
        ("Archer", generic("{2}{G}", "2/6", "Reach")),
        ("Bushido Bear", generic("{1}{W}", "2/2", "Bushido 1")),
        ("Flanking Bear", generic("{1}{W}", "2/2", "Flanking")),
        ("Infect", generic("{1}{B}", "1/1", "Infect")),
        ("Infect Bear", generic("{1}{B}", "2/2", "Infect")),
        ("Sprout", generic("{G}", "0/1", "")),
        ("Frost Giant", "Mana cost: {3}{R}{R}{R}\nType: Creature — Giant\nPower/Toughness: 4/4\nRampage 2".into()),
        ("Shivan Dragon", "Mana cost: {4}{R}{R}\nType: Creature — Dragon\nPower/Toughness: 5/5\nFlying\n{R}: Shivan Dragon gets +1/+0 until end of turn.".into()),
        ("River Boa", "Mana cost: {1}{G}\nType: Creature — Snake\nPower/Toughness: 2/1\nIslandwalk\n{G}: Regenerate River Boa.".into()),
        ("Sylvan Basilisk", "Mana cost: {3}{G}{G}\nType: Creature — Basilisk\nPower/Toughness: 2/4\nWhenever Sylvan Basilisk becomes blocked by a creature, destroy that creature.".into()),
        ("Elven Warhounds", "Mana cost: {3}{G}\nType: Creature — Dog\nPower/Toughness: 2/2\nWhenever Elven Warhounds becomes blocked by a creature, put that creature on top of its owner's library.".into()),
        ("Serene Master", "Mana cost: {1}{W}\nType: Creature — Human Monk\nPower/Toughness: 0/2\nWhenever Serene Master blocks, exchange its power and the power of target creature it's blocking until end of combat.".into()),
        ("Shape Stealer", "Mana cost: {U}{U}\nType: Creature — Shapeshifter Spirit\nPower/Toughness: 1/1\nWhenever Shape Stealer blocks or becomes blocked by a creature, change Shape Stealer's base power and toughness to that creature's power and toughness until end of turn.".into()),
        ("Worship", "Mana cost: {3}{W}\nType: Enchantment\nIf you control a creature, damage that would reduce your life total to less than 1 reduces it to 1 instead.".into()),
        ("Elderscale Wurm", "Mana cost: {4}{G}{G}{G}\nType: Creature — Wurm\nPower/Toughness: 7/7\nTrample\nWhen Elderscale Wurm enters, if your life total is less than 7, your life total becomes 7.\nAs long as you have 7 or more life, damage that would reduce your life total to less than 7 reduces it to 7 instead.".into()),
        ("Vorinclex", "Mana cost: {4}{G}{G}\nType: Legendary Creature — Phyrexian Praetor\nPower/Toughness: 6/6\nTrample, haste\nIf you would put one or more counters on a permanent or player, put twice that many of each of those kinds of counters on that permanent or player instead.\nIf an opponent would put one or more counters on a permanent or player, they put half that many of each of those kinds of counters on that permanent or player instead, rounded down.".into()),
        ("Godsend", "Mana cost: {1}{W}{W}\nType: Legendary Artifact — Equipment\nEquipped creature gets +3/+3.\nWhenever equipped creature blocks or becomes blocked by one or more creatures, you may exile one of those creatures.\nYour opponents can't cast spells with the same name as a card exiled with Godsend.\nEquip {3}".into()),
    ];
    let mut out: HashMap<_, _> = texts
        .into_iter()
        .map(|(name, text)| (name, compile(name, &text)))
        .collect();
    out.insert("Mountain", land("Mountain", ironsmith::Subtype::Mountain));
    out.insert("Forest", land("Forest", ironsmith::Subtype::Forest));
    out
}

fn make(
    g: &mut GameState,
    cards: &HashMap<&str, CardDefinition>,
    who: PlayerId,
    name: &str,
) -> ObjectId {
    let base = match name {
        "Shielded Bear" | "Godsend Bear" => "Bear",
        other => other,
    };
    let id = g.create_object_from_definition(&cards[base], who, Zone::Battlefield);
    g.remove_summoning_sickness(id);
    match name {
        "Shielded Bear" => g.add_regeneration_shield(id, 1),
        "Godsend Bear" => {
            let eq = g.create_object_from_definition(&cards["Godsend"], who, Zone::Battlefield);
            assert!(g.attach_object_to_target(eq, AttachmentTarget::Object(id)));
        }
        _ => {}
    }
    id
}

fn lands(g: &mut GameState, cards: &HashMap<&str, CardDefinition>, who: PlayerId, k: usize) {
    let (mountains, forests) = MANA[k];
    for _ in 0..mountains {
        g.create_object_from_definition(&cards["Mountain"], who, Zone::Battlefield);
    }
    for _ in 0..forests {
        g.create_object_from_definition(&cards["Forest"], who, Zone::Battlefield);
    }
}

fn combat(g: &mut GameState, attacker: ObjectId, defender: PlayerId, blockers: &[ObjectId]) {
    let mut c = CombatState::default();
    c.attackers.push(AttackerInfo {
        creature: attacker,
        target: AttackTarget::Player(defender),
    });
    if !blockers.is_empty() {
        c.blockers.insert(attacker, blockers.to_vec());
        c.blocked_attackers.insert(attacker);
    }
    g.combat = Some(c);
}

fn board(profile: Profile) -> (GameState, PlayerId, PlayerId, Agent<'static>) {
    let (mut g, p, q, ai) = setup_profile(profile);
    g.turn.turn_number = 7;
    g.turn.active_player = p;
    g.turn.phase = Phase::Combat;
    g.turn.step = Some(Step::DeclareBlockers);
    (g, p, q, ai)
}

fn numbers(line: &str, skip: usize) -> Vec<i32> {
    line.split_whitespace()
        .skip(skip)
        .map(|x| x.parse().unwrap())
        .collect()
}

#[test]
fn java_single_block_predictions() {
    let cards = library();
    let mut errors = vec![];
    let mut cases = 0;
    for line in include_str!("combat_prediction.txt")
        .lines()
        .filter(|l| l.starts_with("pair "))
    {
        let f = numbers(line, 1);
        let [k, a, b] = [f[0], f[1], f[2]].map(|x| x as usize);
        let (mut g, p, q, _) = board(Profile::Default);
        let atk = make(&mut g, &cards, p, ATTACKERS[a]);
        lands(&mut g, &cards, p, k);
        let blk = make(&mut g, &cards, q, BLOCKERS[b]);
        lands(&mut g, &cards, q, k);
        combat(&mut g, atk, q, &[blk]);
        let pair = Pair::new(&g, atk, Some(blk));
        let got = vec![
            pair.attacker_power_bonus(false),
            pair.attacker_toughness_bonus(false),
            pair.blocker_power_bonus(false),
            pair.blocker_toughness_bonus(false),
            i32::from(pair.can_destroy_attacker(false)),
            i32::from(pair.can_destroy_blocker(false)),
            i32::from(combat_predict::attacker_would_be_destroyed(&g, atk)),
            i32::from(combat_predict::blocker_would_be_destroyed(&g, blk)),
            pair.deals_damage_as_blocker(),
            pair.shield_damage(),
        ];
        if f[3..] != got[..] {
            errors.push(format!(
                "{} vs {} mana {k}: java {:?} rust {:?}",
                ATTACKERS[a],
                BLOCKERS[b],
                &f[3..],
                got
            ));
        }
        cases += 1;
    }
    assert_eq!(cases, 5 * ATTACKERS.len() * BLOCKERS.len());
    assert!(
        errors.is_empty(),
        "{} differences\n{}",
        errors.len(),
        errors[..errors.len().min(40)].join("\n")
    );
}

const CONFIGS: [&[&str]; 6] = [
    &[],
    &["Worship", "Bear"],
    &["Worship"],
    &["Elderscale Wurm"],
    &["Vorinclex"],
    &["Bear"],
];
const THREATS: [&str; 5] = ["Bear", "Big", "Frost Giant", "Infect", "Infect Bear"];

#[test]
fn java_life_in_danger_with_floors_and_halved_poison() {
    let cards = library();
    let mut errors = vec![];
    let mut cases = 0;
    for line in include_str!("combat_prediction.txt")
        .lines()
        .filter(|l| l.starts_with("danger "))
    {
        let profile = java_profile(line.split_whitespace().nth(1).unwrap());
        let f = numbers(line, 2);
        let [cfg, life, t, poison] = [f[0], f[1], f[2], f[3]];
        let (mut g, p, q, _) = board(profile);
        g.players[q.index()].life = life;
        g.players[q.index()].poison_counters = poison as u32;
        let atk = make(&mut g, &cards, p, THREATS[t as usize]);
        for name in CONFIGS[cfg as usize] {
            make(&mut g, &cards, q, name);
        }
        combat(&mut g, atk, q, &[]);
        g.update_cant_effects();
        let mut m = Memory::new(7);
        m.profile = profile;
        let got = vec![
            i32::from(combat_predict::life_in_danger(&g, q, &mut m)),
            i32::from(combat_predict::life_in_serious_danger(&g, q)),
            combat_predict::life_that_would_remain(&g, q),
            combat_predict::resulting_poison(&g, q),
        ];
        if f[4..] != got[..] {
            errors.push(format!("{line}: rust {got:?}"));
        }
        cases += 1;
    }
    assert_eq!(cases, 4 * 6 * 6 * 5 * 2);
    assert!(
        errors.is_empty(),
        "{} differences\n{}",
        errors.len(),
        errors[..errors.len().min(40)].join("\n")
    );
}

// attacker, blockers, mana configuration, defending life, Worship
const SCENARIOS: [(&str, &[&str], usize, i32, bool); 20] = [
    ("Bushido Bear", &["Bear"], 0, 20, false),
    ("Bushido Bear", &["Ogre"], 0, 20, false),
    ("Flanking Bear", &["Bear"], 0, 20, false),
    ("Flanking Bear", &["Ogre"], 0, 20, false),
    ("Frost Giant", &["Ogre", "Ogre"], 0, 20, false),
    ("Frost Giant", &["Big"], 0, 20, false),
    ("Shivan Dragon", &["Archer"], 0, 20, false),
    ("Shivan Dragon", &["Archer"], 1, 20, false),
    ("River Boa", &["Ogre"], 0, 20, false),
    ("River Boa", &["Ogre"], 2, 20, false),
    ("Sylvan Basilisk", &["Ogre"], 0, 20, false),
    ("Sylvan Basilisk", &["Big"], 0, 20, false),
    ("Elven Warhounds", &["Bear"], 0, 20, false),
    ("Bear", &["Serene Master"], 0, 20, false),
    ("Big", &["Serene Master"], 0, 20, false),
    ("Bear", &["Shielded Bear"], 0, 20, false),
    ("Ogre", &["Bushido Bear"], 0, 20, false),
    ("Ogre", &["River Boa"], 2, 20, false),
    ("Big", &["Bear"], 0, 3, true),
    ("Big", &["Bear"], 0, 3, false),
];

#[test]
fn java_block_declarations_with_predictions() {
    let cards = library();
    let mut errors = vec![];
    let mut cases = 0;
    for line in include_str!("combat_prediction.txt")
        .lines()
        .filter(|l| l.starts_with("block "))
    {
        let words: Vec<_> = line.split_whitespace().collect();
        let profile = java_profile(words[1]);
        let (attacker, guards, k, life, worship) = SCENARIOS[words[2].parse::<usize>().unwrap()];
        let (mut g, p, q, mut ai) = board(profile);
        g.players[q.index()].life = life;
        let atk = make(&mut g, &cards, p, attacker);
        lands(&mut g, &cards, p, k);
        let ids: Vec<_> = guards.iter().map(|n| make(&mut g, &cards, q, n)).collect();
        if worship {
            make(&mut g, &cards, q, "Worship");
        }
        lands(&mut g, &cards, q, k);
        combat(&mut g, atk, q, &[]);
        g.update_cant_effects();
        let c = BlockersContext::new(
            q,
            vec![BlockerOptionContext {
                attacker: atk,
                attacker_name: String::new(),
                valid_blockers: ids.iter().map(|&id| (id, String::new())).collect(),
                min_blockers: 1,
            }],
        );
        let chosen: Vec<_> = ai
            .decide_blockers(&g, &c)
            .into_iter()
            .map(|d| d.blocker)
            .collect();
        let mask: String = ids
            .iter()
            .map(|id| if chosen.contains(id) { '1' } else { '0' })
            .collect();
        if mask != words[3] {
            errors.push(format!("{line}: rust {mask}"));
        }
        cases += 1;
    }
    assert_eq!(cases, 80);
    assert!(
        errors.is_empty(),
        "{} differences\n{}",
        errors.len(),
        errors.join("\n")
    );
}

// attackers, guards, tapped defending permanents, defending life, poison
type Tally = (
    &'static [&'static str],
    &'static [&'static str],
    &'static [&'static str],
    i32,
    u32,
);
const TALLIES: [Tally; 8] = [
    (&["Infect"], &["Sprout"], &["Vorinclex"], 20, 9),
    (&["Infect"], &["Sprout"], &[], 20, 9),
    (&["Infect Bear"], &["Sprout"], &["Vorinclex"], 20, 8),
    (
        &["Infect", "Infect"],
        &["Sprout", "Sprout"],
        &["Vorinclex"],
        20,
        8,
    ),
    (&["Infect", "Infect"], &["Sprout", "Sprout"], &[], 20, 8),
    (&["Big", "Big"], &["Sprout"], &["Elderscale Wurm"], 8, 0),
    (&["Big", "Big"], &["Sprout"], &["Elderscale Wurm"], 10, 0),
    (&["Big", "Big"], &["Sprout"], &[], 8, 0),
];

#[test]
fn java_block_declarations_with_unblocked_tally_rules() {
    let cards = library();
    let mut errors = vec![];
    let mut cases = 0;
    for line in include_str!("combat_prediction.txt")
        .lines()
        .filter(|l| l.starts_with("tally "))
    {
        let words: Vec<_> = line.split_whitespace().collect();
        let profile = java_profile(words[1]);
        let (attackers, guards, tapped, life, poison) = TALLIES[words[2].parse::<usize>().unwrap()];
        let (mut g, p, q, mut ai) = board(profile);
        g.players[q.index()].life = life;
        g.players[q.index()].poison_counters = poison;
        let atks: Vec<_> = attackers
            .iter()
            .map(|n| make(&mut g, &cards, p, n))
            .collect();
        let ids: Vec<_> = guards.iter().map(|n| make(&mut g, &cards, q, n)).collect();
        for name in tapped {
            let id = make(&mut g, &cards, q, name);
            g.tap(id);
        }
        let mut c = CombatState::default();
        for &a in &atks {
            c.attackers.push(AttackerInfo {
                creature: a,
                target: AttackTarget::Player(q),
            });
        }
        g.combat = Some(c);
        g.update_cant_effects();
        let options = atks
            .iter()
            .map(|&a| BlockerOptionContext {
                attacker: a,
                attacker_name: String::new(),
                valid_blockers: ids.iter().map(|&id| (id, String::new())).collect(),
                min_blockers: 1,
            })
            .collect();
        let c = BlockersContext::new(q, options);
        let chosen = ai.decide_blockers(&g, &c);
        let mask: String = ids
            .iter()
            .map(|id| {
                chosen
                    .iter()
                    .find(|d| d.blocker == *id)
                    .and_then(|d| atks.iter().position(|&a| a == d.blocking))
                    .map_or('0', |i| char::from(b'1' + i as u8))
            })
            .collect();
        if mask != words[3] {
            errors.push(format!("{line}: rust {mask}"));
        }
        cases += 1;
    }
    assert_eq!(cases, 4 * TALLIES.len());
    assert!(
        errors.is_empty(),
        "{} differences\n{}",
        errors.len(),
        errors.join("\n")
    );
}
