// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;
use crate::finishers::tests::land;
use ironsmith::{Subtype, object::CounterType};

const RITUALS: [(&str, &str); 4] = [
    (
        "Dark Ritual",
        "Mana cost: {B}\nType: Instant\nAdd {B}{B}{B}.",
    ),
    (
        "Seething Song",
        "Mana cost: {2}{R}\nType: Instant\nAdd {R}{R}{R}{R}{R}.",
    ),
    (
        "Black Mana Battery",
        "Mana cost: {4}\nType: Artifact\n{2}, {T}: Put a charge counter on Black Mana Battery.\n{T}, Remove any number of charge counters from Black Mana Battery: Add {B}, then add an additional {B} for each charge counter removed this way.",
    ),
    (
        "Rousing Refrain",
        "Mana cost: {3}{R}{R}\nType: Sorcery\nAdd {R} for each card in target opponent's hand. Until end of turn, you don't lose this mana as steps and phases end. Exile Rousing Refrain with three time counters on it.\nSuspend 3—{1}{R}",
    ),
];

// RitualReference.MORE: rituals with amounts that depend on the game and
// Mana spells without AILogic.
const MORE: [(&str, &str); 6] = [
    (
        "Songs of the Damned",
        "Mana cost: {B}\nType: Instant\nAdd {B} for each creature card in your graveyard.",
    ),
    (
        "Cabal Ritual",
        "Mana cost: {1}{B}\nType: Instant\nAdd {B}{B}{B}.\nThreshold — Add {B}{B}{B}{B}{B} instead if there are seven or more cards in your graveyard.",
    ),
    (
        "Rite of Flame",
        "Mana cost: {R}\nType: Sorcery\nAdd {R}{R}, then add {R} for each card named Rite of Flame in each graveyard.",
    ),
    (
        "Channel the Suns",
        "Mana cost: {3}{G}\nType: Sorcery\nAdd {W}{U}{B}{R}{G}.",
    ),
    (
        "Manamorphose",
        "Mana cost: {1}{R/G}\nType: Instant\nAdd two mana in any combination of colors.\nDraw a card.",
    ),
    (
        "Irencrag Feat",
        "Mana cost: {1}{R}{R}{R}\nType: Sorcery\nAdd seven {R}. You can cast only one more spell this turn.",
    ),
];

// The candidates of RitualReference.CANDIDATES in order.
const CANDIDATES: [(&str, &str); 10] = [
    (
        "Ogre3",
        "{2}{B}\nType: Creature — Ogre\nPower/Toughness: 3/3",
    ),
    (
        "Raider3",
        "{2}{B}\nType: Creature — Ogre\nPower/Toughness: 3/3\nHaste",
    ),
    (
        "Raider4",
        "{3}{B}\nType: Creature — Ogre\nPower/Toughness: 4/4\nHaste",
    ),
    (
        "Ogre5",
        "{4}{B}\nType: Creature — Ogre\nPower/Toughness: 5/5",
    ),
    (
        "Raider5",
        "{4}{B}\nType: Creature — Ogre\nPower/Toughness: 5/5\nHaste",
    ),
    (
        "Goblin4",
        "{3}{R}\nType: Creature — Goblin\nPower/Toughness: 4/4\nHaste",
    ),
    (
        "Goblin5",
        "{4}{R}\nType: Creature — Goblin\nPower/Toughness: 5/5",
    ),
    ("Insight", "{2}{B}\nType: Instant\nDraw two cards."),
    (
        "Bear4",
        "{3}{G}\nType: Creature — Bear\nPower/Toughness: 4/4\nHaste",
    ),
    (
        "Golem4",
        "{4}\nType: Artifact Creature — Golem\nPower/Toughness: 4/4\nHaste",
    ),
];
const HANDS: [&[usize]; 12] = [
    &[0],
    &[1],
    &[2],
    &[3],
    &[4],
    &[5],
    &[6],
    &[7],
    &[8],
    &[9],
    &[2, 5],
    &[],
];
// true for Swamp, false for Mountain.
const LANDS: [&[bool]; 9] = [
    &[true],
    &[true, true],
    &[true, true, true],
    &[false],
    &[false, false],
    &[false, false, false],
    &[true, false],
    &[false, true, false],
    &[true, false, true],
];

fn window(g: &mut GameState, p: PlayerId, q: PlayerId, w: usize) {
    g.turn.turn_number = 5;
    g.turn.active_player = if w == 2 { q } else { p };
    (g.turn.phase, g.turn.step) = match w {
        0 => (Phase::FirstMain, None),
        1 => (Phase::NextMain, None),
        _ => (Phase::Ending, Some(Step::End)),
    };
}

fn mana_ability(g: &GameState, id: ObjectId) -> usize {
    g.current_abilities(id)
        .unwrap()
        .iter()
        .position(|a| a.is_mana_ability())
        .unwrap_or_else(|| panic!("{:?}", g.object(id).map(|o| &o.name)))
}

#[test]
fn java_mana_rituals() {
    let rituals = RITUALS.map(|(name, text)| compile(name, text));
    let more = MORE.map(|(name, text)| compile(name, text));
    let candidates = CANDIDATES.map(|(name, text)| compile(name, &format!("Mana cost: {text}")));
    let swamp = land("Swamp", Subtype::Swamp);
    let mountain = land("Mountain", Subtype::Mountain);
    let forest = land("Forest", Subtype::Forest);
    let elves = compile(
        "Llanowar Elves",
        "Mana cost: {G}\nType: Creature — Elf Druid\nPower/Toughness: 1/1\n{T}: Add {G}.",
    );
    let tyvar = compile(
        "Tyvar the Bellicose",
        "Mana cost: {2}{B}{G}\nType: Legendary Creature — Elf Warrior\nPower/Toughness: 5/4\nWhenever one or more Elves you control attack, they gain deathtouch until end of turn.\nEach creature you control has \"Whenever a mana ability of this creature resolves, put a number of +1/+1 counters on it equal to the amount of mana this creature produced. This ability triggers only once each turn.\"",
    );
    let filler = creature("Probe", (2, 2)).mana_cost(mana(3)).build();
    let mut counts = std::collections::BTreeMap::<&str, usize>::new();
    let mut errors = vec![];
    let mut checked = 0;
    for line in include_str!("mana_ritual.txt").lines() {
        let f: Vec<_> = line.split_whitespace().collect();
        let n = |i: usize| f[i].parse::<usize>().unwrap();
        *counts.entry(f[0]).or_default() += 1;
        let (mut g, p, q, _) = setup();
        let mut m = Memory::new(n(2) as u64);
        m.profile = java_profile(f[1]);
        let got = match f[0] {
            "R" => {
                let (ritual, extra, hand, lands, w) = (n(3), n(4), n(5), n(6), n(7));
                window(&mut g, p, q, w);
                for &is_swamp in LANDS[lands] {
                    let def = if is_swamp { &swamp } else { &mountain };
                    g.create_object_from_definition(def, p, Zone::Battlefield);
                }
                for &i in HANDS[hand] {
                    g.create_object_from_definition(&candidates[i], p, Zone::Hand);
                }
                let theirs = if ritual == 3 { extra } else { 3 };
                for _ in 0..theirs {
                    g.create_object_from_definition(&filler, q, Zone::Hand);
                }
                if ritual == 2 {
                    let id = g.create_object_from_definition(&rituals[2], p, Zone::Battlefield);
                    if extra > 0 {
                        g.add_counters(id, CounterType::Charge, extra as u32);
                    }
                    let index = mana_ability(&g, id);
                    let Some(ability) = g.current_ability(id, index) else {
                        panic!("{line}")
                    };
                    let AbilityKind::Activated(act) = &ability.kind else {
                        panic!("{line}")
                    };
                    let (score, plan) =
                        spell::program_score(&g, p, id, &act.effects, false, Some(act), &mut m);
                    let x = plan.pay_x.map_or("-".to_string(), |x| x.to_string());
                    let play = score > 0;
                    // The priority menu offers the mana ability and the
                    // counter prompt reads the planned amount.
                    if play || w == 1 {
                        let action = LegalAction::ActivateManaAbility {
                            source: id,
                            ability_index: index,
                        };
                        let menu = PriorityContext::new(
                            &g,
                            p,
                            vec![action.clone(), LegalAction::PassPriority],
                        )
                        .unwrap();
                        let mut fresh = Memory::new(n(2) as u64);
                        fresh.profile = m.profile;
                        let chosen = priority(&g, &menu, || 18, &mut fresh, &[]);
                        assert_eq!(chosen == Some(action), play, "{line}");
                        if play {
                            let c = NumberContext::new(p, Some(id), 0, extra as u32, "");
                            assert_eq!(
                                choices::number(&g, &c, &mut fresh).to_string(),
                                x,
                                "{line}"
                            );
                            checked += 1;
                        }
                    }
                    format!(
                        "{} {} -",
                        if play { "play" } else { "pass" },
                        if play { x } else { "-".into() }
                    )
                } else {
                    let id = g.create_object_from_definition(&rituals[ritual], p, Zone::Hand);
                    let o = g.object(id).unwrap();
                    let (score, plan) =
                        spell::cast(&g, p, id, o, &ironsmith::CastingMethod::Normal, &mut m);
                    let play = score > 0;
                    let target = match plan.announcement.targets.as_deref() {
                        _ if !play || ritual != 3 => "-",
                        Some([Target::Player(x)]) if *x == q => "foe",
                        Some([Target::Player(x)]) if *x == p => "self",
                        _ => "?",
                    };
                    format!("{} - {target}", if play { "play" } else { "pass" })
                }
            }
            "N" => {
                let (ritual, extra, hand, lands, w) = (n(3), n(4), n(5), n(6), n(7));
                window(&mut g, p, q, w);
                for &is_swamp in LANDS[lands] {
                    let def = if is_swamp { &swamp } else { &mountain };
                    g.create_object_from_definition(def, p, Zone::Battlefield);
                }
                for &i in HANDS[hand] {
                    g.create_object_from_definition(&candidates[i], p, Zone::Hand);
                }
                for _ in 0..3 {
                    g.create_object_from_definition(&filler, q, Zone::Hand);
                }
                // Creature cards, or Rite of Flame copies for Rite of Flame.
                let dead = if ritual == 2 {
                    &more[2]
                } else {
                    &candidates[0]
                };
                for _ in 0..extra {
                    g.create_object_from_definition(dead, p, Zone::Graveyard);
                }
                let id = g.create_object_from_definition(&more[ritual], p, Zone::Hand);
                let o = g.object(id).unwrap();
                let (score, _) =
                    spell::cast(&g, p, id, o, &ironsmith::CastingMethod::Normal, &mut m);
                (if score > 0 { "play" } else { "pass" }).to_string()
            }
            "O" => {
                let (has_tyvar, source, sick, w) = (n(3), n(4), n(5), n(6));
                window(&mut g, p, q, w);
                if w == 3 {
                    g.turn.active_player = p;
                }
                let def = if source == 0 { &elves } else { &forest };
                let id = g.create_object_from_definition(def, p, Zone::Battlefield);
                if sick == 1 {
                    g.set_summoning_sick(id);
                } else {
                    g.remove_summoning_sickness(id);
                }
                if has_tyvar == 1 {
                    let t = g.create_object_from_definition(&tyvar, p, Zone::Battlefield);
                    g.remove_summoning_sickness(t);
                }
                let index = mana_ability(&g, id);
                let Some(ability) = g.current_ability(id, index) else {
                    panic!("{line}")
                };
                let AbilityKind::Activated(act) = &ability.kind else {
                    panic!("{line}")
                };
                // Forge does not check summoning sickness here. The engine
                // offers the activation only for a creature that can tap.
                let (score, _) =
                    spell::program_score(&g, p, id, &act.effects, false, Some(act), &mut m);
                let play = ritual::considered(&g, id, act) && score > 0;
                if sick == 0 {
                    let action = LegalAction::ActivateManaAbility {
                        source: id,
                        ability_index: index,
                    };
                    let menu = PriorityContext::new(
                        &g,
                        p,
                        vec![action.clone(), LegalAction::PassPriority],
                    )
                    .unwrap();
                    let mut fresh = Memory::new(n(2) as u64);
                    fresh.profile = m.profile;
                    let chosen = priority(&g, &menu, || 18, &mut fresh, &[]);
                    assert_eq!(chosen == Some(action), play, "{line}");
                }
                (if play { "play" } else { "pass" }).to_string()
            }
            _ => panic!("{line}"),
        };
        let expected = if f[0] == "R" {
            f[8..].join(" ")
        } else if f[0] == "N" {
            f[8].to_string()
        } else {
            f[7].to_string()
        };
        if got != expected {
            errors.push(format!("{line} got {got}"));
        }
    }
    assert_eq!(counts.get("R"), Some(&51840));
    assert_eq!(counts.get("O"), Some(&512));
    assert_eq!(counts.get("N"), Some(&2916));
    assert!(checked > 0);
    assert!(
        errors.is_empty(),
        "{} differences {:?}",
        errors.len(),
        &errors[..errors.len().min(20)]
    );
}
