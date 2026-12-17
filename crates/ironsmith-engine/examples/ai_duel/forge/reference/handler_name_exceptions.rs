// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;
use crate::finishers::tests::land;
use ironsmith::{
    CardDefinition, Subtype,
    decisions::context::{SelectOptionsContext, SelectableOption},
};

const SAVAGE_PUNCH: &str = "Mana cost: {1}{G}\nType: Sorcery\nTarget creature you control fights target creature you don't control.\nFerocious — The creature you control gets +2/+2 until end of turn before it fights if you control a creature with power 4 or greater.";
const RINGS: [(&str, &str); 2] = [
    (
        "Detention Sphere",
        "Mana cost: {1}{W}{U}\nType: Enchantment\nWhen Detention Sphere enters, you may exile target nonland permanent not named Detention Sphere and all other permanents with the same name as that permanent.\nWhen Detention Sphere leaves the battlefield, return the exiled cards to the battlefield under their owner's control.",
    ),
    (
        "Suspension Field",
        "Mana cost: {1}{W}\nType: Enchantment\nWhen Suspension Field enters, you may exile target creature with toughness 3 or greater until Suspension Field leaves the battlefield. (That creature returns under its owner's control.)",
    ),
];
const FABRICATORS: [(&str, &str); 2] = [
    (
        "Marionette Master",
        "Mana cost: {4}{B}{B}\nType: Creature — Human Artificer\nPower/Toughness: 1/3\nFabricate 3\nWhenever an artifact you control is put into a graveyard from the battlefield, target opponent loses life equal to Marionette Master's power.",
    ),
    (
        "Cultivator of Blades",
        "Mana cost: {3}{G}{G}\nType: Creature — Elf Artificer\nPower/Toughness: 1/1\nFabricate 2\nWhenever Cultivator of Blades attacks, you may have other attacking creatures get +X/+X until end of turn, where X is Cultivator of Blades's power.",
    ),
];
const FELIDAR: &str = "Mana cost: {3}{W}\nType: Creature — Cat Beast\nPower/Toughness: 1/4\nWhen Felidar Guardian enters, you may exile another target permanent you control, then return that card to the battlefield under its owner's control.";
const SAHEELI: &str = "Mana cost: {1}{U}{R}\nType: Legendary Planeswalker — Saheeli\nLoyalty: 3\n+1: Scry 1. Saheeli Rai deals 1 damage to each opponent.\n−2: Create a token that's a copy of target artifact or creature you control, except it's an artifact in addition to its other types. That token gains haste. Exile it at the beginning of the next end step.\n−7: Search your library for up to three artifact cards with different names, put them onto the battlefield, then shuffle.";

fn threat(n: i32) -> CardDefinition {
    let b = creature(&format!("Threat{n}"), (n, n)).mana_cost(mana(n as _));
    if n == 3 { b.haste() } else { b }.build()
}

fn seat(mode: &str, seed: &str) -> (ForgeController, Profile) {
    let profile = java_profile(mode);
    let mut ai = ForgeController::new(seed.parse().unwrap());
    let p = PlayerId::from_index(0);
    ai.set_seat(p, profile, &[]);
    (ai, profile)
}

#[test]
fn java_handler_name_exceptions() {
    let punch = compile("Savage Punch", SAVAGE_PUNCH);
    let fighters = super::fight_tests::fighters();
    let rings = RINGS.map(|(n, t)| compile(n, t));
    let fabricators = FABRICATORS.map(|(n, t)| compile(n, t));
    let felidar = compile("Felidar Guardian", FELIDAR);
    let saheeli = compile("Saheeli Rai", SAHEELI);
    let walker = compile("ProbeW", "Mana cost: {3}\nType: Planeswalker\nLoyalty: 5");
    let artifact = compile("ProbeA", "Mana cost: {7}\nType: Artifact");
    let trinket = compile("Trinket", "Mana cost: {1}\nType: Artifact");
    let probe_b = compile("ProbeB", "Mana cost: {1}\nType: Artifact");
    let plains = land("Plains", Subtype::Plains);
    let island = land("Island", Subtype::Island);
    let mut errors = vec![];
    let mut counts = [0; 4];
    for line in include_str!("handler_name_exceptions.txt").lines() {
        let f: Vec<_> = line.split_whitespace().collect();
        let (mut ai, _) = seat(f[1], f[2]);
        let (mut g, p, q, _) = setup();
        let put = |g: &mut GameState, def: &CardDefinition, who: PlayerId| {
            g.create_object_from_definition(def, who, Zone::Battlefield)
        };
        let got: String = match f[0] {
            "F" => {
                counts[0] += 1;
                g.turn.phase = Phase::NextMain;
                g.turn.turn_number = 8;
                let mut army = |who, pattern: &str| {
                    pattern
                        .bytes()
                        .filter(|&b| b != b'-')
                        .map(|ch| {
                            let card =
                                &fighters[b"12345DITV".iter().position(|&v| v == ch).unwrap()];
                            g.create_object_from_definition(card, who, Zone::Battlefield)
                        })
                        .collect::<Vec<_>>()
                };
                let mine = army(p, f[3]);
                let theirs = army(q, f[4]);
                let id = g.create_object_from_definition(&punch, p, Zone::Hand);
                let ctx =
                    PriorityContext::new(&g, p, vec![cast(id), LegalAction::PassPriority]).unwrap();
                let (x, y) = if ai.decide_priority(&g, &ctx) == cast(id) {
                    let program = g.object(id).unwrap().spell_effect.as_ref().unwrap();
                    let requirements =
                        ironsmith::game_loop::extract_target_requirements_from_program_with_modes(
                            &g,
                            program,
                            p,
                            Some(id),
                            None,
                        );
                    let swapped = requirements.first().is_some_and(|req| {
                        theirs
                            .iter()
                            .any(|&id| req.legal_targets.contains(&Target::Object(id)))
                    });
                    let targets = requirements
                        .into_iter()
                        .map(|req| TargetRequirementContext::single("", req.legal_targets))
                        .collect();
                    let c = TargetsContext::new(p, id, "", targets);
                    let mut result = ai.decide_targets(&g, &c);
                    if swapped {
                        result.reverse();
                    }
                    match result.as_slice() {
                        [Target::Object(x), Target::Object(y)] => (
                            mine.iter().position(|v| v == x).map_or(-3, |i| i as i32),
                            theirs.iter().position(|v| v == y).map_or(-3, |i| i as i32),
                        ),
                        _ => (-2, -2),
                    }
                } else {
                    (-1, -1)
                };
                format!("{x} {y}")
            }
            "D" => {
                counts[1] += 1;
                let c = f[3].parse::<usize>().unwrap();
                for i in 0..4 {
                    let id = put(&mut g, if i < 2 { &plains } else { &island }, p);
                    g.remove_summoning_sickness(id);
                }
                for (who, group) in [(p, f[4]), (q, f[5])] {
                    for ch in group.bytes().filter(|&b| b != b'-') {
                        let def = match ch {
                            b'A' => artifact.clone(),
                            n => threat(i32::from(n - b'0')),
                        };
                        let id = put(&mut g, &def, who);
                        g.remove_summoning_sickness(id);
                    }
                }
                g.turn.turn_number = 7;
                g.turn.phase = Phase::NextMain;
                let id = g.create_object_from_definition(&rings[c], p, Zone::Hand);
                let ctx =
                    PriorityContext::new(&g, p, vec![cast(id), LegalAction::PassPriority]).unwrap();
                let yes = ai.decide_priority(&g, &ctx) == cast(id);
                // Forge's refusals all mean the spell is not cast.
                if yes { "cast" } else { "no" }.into()
            }
            "M" => {
                counts[2] += 1;
                let [c, arts, units] = [3, 4, 5].map(|i| f[i].parse::<usize>().unwrap());
                g.turn.turn_number = 7;
                g.turn.phase = Phase::FirstMain;
                let host = put(&mut g, &fabricators[c], p);
                g.set_summoning_sick(host);
                for _ in 0..arts {
                    put(&mut g, &trinket, p);
                }
                for _ in 0..units {
                    put(&mut g, &threat(1), p);
                }
                let menu = SelectOptionsContext::new(
                    p,
                    Some(host),
                    "Fabricate",
                    vec![
                        SelectableOption::with_legality(0, "Put +1/+1 counters", true),
                        SelectableOption::with_legality(1, "Create Servo tokens", true),
                    ],
                    1,
                    1,
                );
                match ai.decide_options(&g, &menu).as_slice() {
                    [0] => "1".into(),
                    [1] => "0".into(),
                    other => format!("{other:?}"),
                }
            }
            "B" => {
                counts[3] += 1;
                g.turn.turn_number = 7;
                g.turn.phase = Phase::FirstMain;
                let host = put(&mut g, &felidar, p);
                let mut mine = vec![];
                for ch in f[3].bytes().filter(|&b| b != b'-') {
                    let id = match ch {
                        b'S' => {
                            let id = put(&mut g, &saheeli, p);
                            set_loyalty(&mut g, id, 3);
                            id
                        }
                        b'W' => {
                            let id = put(&mut g, &walker, p);
                            set_loyalty(&mut g, id, 5);
                            id
                        }
                        b'B' => put(&mut g, &probe_b, p),
                        n => put(&mut g, &threat(i32::from(n - b'0')), p),
                    };
                    mine.push(id);
                }
                put(&mut g, &threat(2), q);
                let legal = mine.iter().copied().map(Target::Object).collect();
                let prompt = TargetsContext::new(
                    p,
                    host,
                    "",
                    vec![TargetRequirementContext::single("", legal)],
                );
                // The target is chosen as the trigger goes on the stack and
                // the optional exile is confirmed at resolution; Forge
                // declines both at once.
                let target = ai.decide_targets(&g, &prompt);
                let yes = ai.decide_boolean(&g, &BooleanContext::new(p, Some(host), ""));
                match target.as_slice() {
                    [Target::Object(id)] if yes => {
                        mine.iter().position(|v| v == id).unwrap().to_string()
                    }
                    _ => "-1".into(),
                }
            }
            other => panic!("unknown row kind {other}"),
        };
        let expected = match f[0] {
            "F" => f[5..7].join(" "),
            "D" if f[6] != "cast" => "no".into(),
            "D" => "cast".into(),
            "M" => f[6].into(),
            _ => f[4].into(),
        };
        if got != expected {
            errors.push(format!("{line} got {got}"));
        }
    }
    assert_eq!(counts, [1872, 480, 768, 128]);
    assert!(
        errors.is_empty(),
        "{} differences {:?}",
        errors.len(),
        &errors[..errors.len().min(20)]
    );
}

#[test]
fn recognizers_ignore_plain_shapes() {
    // Oblivion Ring's mandatory exile and a plain fabricate creature are
    // not the optional ring and the power median of the Java branches.
    let ring = compile(
        "Oblivion Ring",
        "Mana cost: {2}{W}\nType: Enchantment\nWhen Oblivion Ring enters, exile another target nonland permanent.\nWhen Oblivion Ring leaves the battlefield, return the exiled card to the battlefield under its owner's control.",
    );
    let plain = compile(
        "Weaponcraft Enthusiast",
        "Mana cost: {2}{B}\nType: Creature — Aetherborn Artificer\nPower/Toughness: 0/1\nFabricate 2",
    );
    let (mut g, p, _, _) = setup();
    let id = g.create_object_from_definition(&ring, p, Zone::Hand);
    let o = g.object(id).unwrap().clone();
    for a in o.abilities.iter() {
        if let AbilityKind::Triggered(t) = &a.kind {
            assert!(!name_exceptions::ring_lacks_opponent(&g, p, id, &o, t));
        }
    }
    let host = g.create_object_from_definition(&plain, p, Zone::Battlefield);
    let menu = SelectOptionsContext::new(
        p,
        Some(host),
        "Fabricate",
        vec![
            SelectableOption::with_legality(0, "Counters", true),
            SelectableOption::with_legality(1, "Servos", true),
        ],
        1,
        1,
    );
    let mut m = Memory::new(7);
    assert_eq!(name_exceptions::fabricate_option(&g, &menu, &mut m), None);
}
