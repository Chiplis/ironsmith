// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;
use crate::finishers::tests::land;
use ironsmith::decisions::context::{
    SelectObjectsContext, SelectOptionsContext, SelectableObject, SelectableOption,
};

fn window(g: &mut GameState, w: &str, p: PlayerId, q: PlayerId) {
    g.turn.turn_number = 7;
    g.turn.active_player = if w == "3" { q } else { p };
    (g.turn.phase, g.turn.step) = match w {
        "0" => (Phase::FirstMain, None),
        "1" => (Phase::Combat, Some(Step::DeclareAttackers)),
        "2" => (Phase::NextMain, None),
        _ => (Phase::Ending, Some(Step::End)),
    };
}

fn group(
    g: &mut GameState,
    types: &[ironsmith::cards::CardDefinition],
    instant: &ironsmith::cards::CardDefinition,
    keys: &str,
    owner: PlayerId,
    zone: Zone,
) -> Vec<ObjectId> {
    keys.bytes()
        .filter(|&k| k != b'-')
        .map(|k| {
            let def = if k == b'I' {
                instant
            } else {
                &types[super::control_tests::card_index(k)]
            };
            let id = g.create_object_from_definition(def, owner, zone);
            if zone == Zone::Battlefield {
                g.remove_summoning_sickness(id);
            }
            id
        })
        .collect()
}

#[test]
fn java_token_ai_gaps_and_manifest_from_hand() {
    let types = super::control_tests::cards();
    let forest = land("Forest", ironsmith::Subtype::Forest);
    let instant = compile("ProbeI", "Mana cost: {2}\nType: Instant\nDraw a card.");
    let secure = compile(
        "Secure",
        "Mana cost: {X}{G}\nType: Instant\nCreate X 1/1 white Warrior creature tokens.",
    );
    let roles = [("monster", "Monster"), ("cursed", "Cursed")].map(|(key, name)| {
        (
            key,
            compile(
                &format!("Role {key}"),
                &format!(
                    "Mana cost: {{1}}\nType: Sorcery\nCreate a {name} Role token attached to target creature."
                ),
            ),
        )
    });
    let geist = compile(
        "Geist",
        "Mana cost: {1}{W}{U}\nType: Creature — Spirit\nPower/Toughness: 2/2\nWhenever Geist attacks, create a 4/4 white Angel creature token with flying that's tapped and attacking. Exile that token at end of combat.",
    );
    let angel = creature("Angel", (4, 4)).flying().build();
    let najeela = compile(
        "Najeela",
        "Mana cost: {2}{R}\nType: Legendary Creature — Human Warrior\nPower/Toughness: 3/2\nWhenever a Warrior attacks, you may have its controller create a 1/1 white Warrior creature token that's tapped and attacking.",
    );
    let warrior = compile(
        "Warrior",
        "Mana cost: {1}\nType: Creature — Warrior\nPower/Toughness: 1/1",
    );
    let scroll = compile(
        "Scroll",
        "Mana cost: {3}\nType: Artifact\n{T}: Manifest a card from your hand.",
    );
    let targeted = [("player", "Target player"), ("opponent", "Target opponent")].map(
        |(key, who)| {
            (
                key,
                compile(
                    &format!("Target {key}"),
                    &format!(
                        "Mana cost: {{1}}\nType: Sorcery\n{who} creates a 1/1 white Soldier creature token."
                    ),
                ),
            )
        },
    );
    let foliage = compile(
        "Foliage",
        "Mana cost: {1}\nType: Instant\nCreate a 1/1 green Saproling creature token that's blocking target creature attacking you.",
    );
    let mut cases = 0;
    let mut errors = vec![];
    for line in include_str!("tokens.txt").lines() {
        let f: Vec<_> = line.split_whitespace().collect();
        let profile = java_profile(f[1]);
        let (mut g, p, q, _) = setup_profile(profile);
        cases += 1;
        let got = match f[0] {
            "X" => {
                let mut ai = Agent::new([Seat::Forge(profile); 2], f[4].parse().unwrap(), false);
                window(&mut g, f[3], p, q);
                for _ in 0..f[2].parse::<usize>().unwrap() {
                    g.create_object_from_definition(&forest, p, Zone::Battlefield);
                }
                let id = g.create_object_from_definition(&secure, p, Zone::Hand);
                let menu =
                    PriorityContext::new(&g, p, vec![cast(id), LegalAction::PassPriority]).unwrap();
                if ai.decide_priority(&g, &menu) == cast(id) {
                    let mut prompt = NumberContext::new(p, Some(id), 0, 100, "");
                    prompt.is_x_value = true;
                    format!("play {}", ai.decide_number(&g, &prompt))
                } else {
                    "pass -1".into()
                }
            }
            "R" => {
                let mut ai = Agent::new([Seat::Forge(profile); 2], f[6].parse().unwrap(), false);
                window(&mut g, f[5], p, q);
                let mut all = group(&mut g, &types, &instant, f[3], p, Zone::Battlefield);
                all.extend(group(&mut g, &types, &instant, f[4], q, Zone::Battlefield));
                let def = &roles.iter().find(|r| r.0 == f[2]).unwrap().1;
                let id = g.create_object_from_definition(def, p, Zone::Hand);
                let menu =
                    PriorityContext::new(&g, p, vec![cast(id), LegalAction::PassPriority]).unwrap();
                if ai.decide_priority(&g, &menu) == cast(id) {
                    let legal = all.iter().rev().map(|&o| Target::Object(o)).collect();
                    let c = TargetsContext::new(
                        p,
                        id,
                        "",
                        vec![TargetRequirementContext::single("", legal)],
                    );
                    let answer = ai.decide_targets(&g, &c);
                    let index = all
                        .iter()
                        .position(|&o| answer.as_slice() == [Target::Object(o)])
                        .map_or(-2, |i| i as i32);
                    format!("play {index}")
                } else {
                    "pass -1".into()
                }
            }
            "T" if f[2] != "foliage" => {
                let mut ai = Agent::new([Seat::Forge(profile); 2], f[4].parse().unwrap(), false);
                window(&mut g, f[3], p, q);
                let def = &targeted.iter().find(|r| r.0 == f[2]).unwrap().1;
                let id = g.create_object_from_definition(def, p, Zone::Hand);
                let menu =
                    PriorityContext::new(&g, p, vec![cast(id), LegalAction::PassPriority]).unwrap();
                if ai.decide_priority(&g, &menu) == cast(id) {
                    let legal = if f[2] == "player" {
                        vec![Target::Player(p), Target::Player(q)]
                    } else {
                        vec![Target::Player(q)]
                    };
                    let c = TargetsContext::new(
                        p,
                        id,
                        "",
                        vec![TargetRequirementContext::single("", legal)],
                    );
                    let answer = ai.decide_targets(&g, &c);
                    let index = [p, q]
                        .iter()
                        .position(|&o| answer.as_slice() == [Target::Player(o)])
                        .map_or(-2, |i| i as i32);
                    format!("play {index}")
                } else {
                    "pass -1".into()
                }
            }
            "T" => {
                let mut ai = Agent::new([Seat::Forge(profile); 2], f[4].parse().unwrap(), false);
                let all = group(&mut g, &types, &instant, f[3], q, Zone::Battlefield);
                g.turn.turn_number = 7;
                g.turn.active_player = q;
                (g.turn.phase, g.turn.step) = (Phase::Combat, Some(Step::DeclareBlockers));
                let mut combat = ironsmith::CombatState::default();
                for &a in &all {
                    combat.attackers.push(ironsmith::AttackerInfo {
                        creature: a,
                        target: AttackTarget::Player(p),
                    });
                }
                g.combat = Some(combat);
                let id = g.create_object_from_definition(&foliage, p, Zone::Hand);
                let menu =
                    PriorityContext::new(&g, p, vec![cast(id), LegalAction::PassPriority]).unwrap();
                if ai.decide_priority(&g, &menu) == cast(id) {
                    let legal = all.iter().rev().map(|&o| Target::Object(o)).collect();
                    let c = TargetsContext::new(
                        p,
                        id,
                        "",
                        vec![TargetRequirementContext::single("", legal)],
                    );
                    let answer = ai.decide_targets(&g, &c);
                    let index = all
                        .iter()
                        .position(|&o| answer.as_slice() == [Target::Object(o)])
                        .map_or(-2, |i| i as i32);
                    format!("play {index}")
                } else {
                    "pass -1".into()
                }
            }
            "O" => {
                let mut ai = Agent::new([Seat::Forge(profile); 2], 0, false);
                window(&mut g, "2", p, q);
                let hand = group(&mut g, &types, &instant, f[2], p, Zone::Hand);
                let id = g.create_object_from_definition(&scroll, p, Zone::Battlefield);
                let candidates = hand
                    .iter()
                    .map(|&o| SelectableObject::new(o, g.object(o).unwrap().name.to_string()))
                    .collect();
                let c = SelectObjectsContext::new(
                    p,
                    Some(id),
                    "Choose a card from your hand to manifest",
                    candidates,
                    0,
                    Some(1),
                );
                let answer = ai.decide_objects(&g, &c);
                let index = if answer.is_empty() {
                    -1
                } else {
                    hand.iter()
                        .position(|&o| answer.as_slice() == [o])
                        .map_or(-2, |i| i as i32)
                };
                format!("{index}")
            }
            "A" => {
                let mut ai = Agent::new([Seat::Forge(profile); 2], 7, false);
                let walkers = group(&mut g, &types, &instant, f[2], q, Zone::Battlefield)
                    .into_iter()
                    .filter(|&id| {
                        g.object(id)
                            .is_some_and(|o| o.card_types.contains(&CardType::Planeswalker))
                    })
                    .collect::<Vec<_>>();
                g.turn.turn_number = 7;
                (g.turn.phase, g.turn.step) = (Phase::Combat, Some(Step::DeclareAttackers));
                let host = g.create_object_from_definition(&geist, p, Zone::Battlefield);
                let token = g.create_object_from_definition(&angel, p, Zone::Battlefield);
                g.remove_summoning_sickness(host);
                let host_target = match f[3].parse::<usize>().unwrap() {
                    0 => AttackTarget::Player(q),
                    n => AttackTarget::Planeswalker(walkers[n - 1]),
                };
                let mut combat = ironsmith::CombatState::default();
                combat.attackers.push(ironsmith::AttackerInfo {
                    creature: host,
                    target: host_target,
                });
                g.combat = Some(combat);
                let _ = token;
                let mut names = vec![g.players[q.index()].name.to_string()];
                names.extend(
                    walkers
                        .iter()
                        .map(|&w| g.object(w).unwrap().name.to_string()),
                );
                let options = names
                    .into_iter()
                    .enumerate()
                    .map(|(i, name)| SelectableOption::new(i, name))
                    .collect();
                let c = SelectOptionsContext::new(p, Some(host), "", options, 1, 1);
                let answer = ai.decide_options(&g, &c);
                format!("{}", answer.first().map_or(-1, |&i| i as i32))
            }
            "N" => {
                let mut ai = Agent::new([Seat::Forge(profile); 2], f[3].parse().unwrap(), false);
                let attacker = f[2].parse::<usize>().unwrap();
                let source = g.create_object_from_definition(&najeela, p, Zone::Battlefield);
                let owner = if attacker == 2 { q } else { p };
                let unit = g.create_object_from_definition(&warrior, owner, Zone::Battlefield);
                g.turn.turn_number = 7;
                g.turn.active_player = owner;
                (g.turn.phase, g.turn.step) = (Phase::Combat, Some(Step::DeclareAttackers));
                if attacker > 0 {
                    let mut combat = ironsmith::CombatState::default();
                    combat.attackers.push(ironsmith::AttackerInfo {
                        creature: unit,
                        target: AttackTarget::Player(if owner == p { q } else { p }),
                    });
                    g.combat = Some(combat);
                }
                let c = BooleanContext::new(p, Some(source), "");
                format!("{}", u8::from(ai.decide_boolean(&g, &c)))
            }
            "M" => {
                let mut ai = Agent::new([Seat::Forge(profile); 2], f[4].parse().unwrap(), false);
                window(&mut g, f[3], p, q);
                let hand = group(&mut g, &types, &instant, f[2], p, Zone::Hand);
                let id = g.create_object_from_definition(&scroll, p, Zone::Battlefield);
                g.remove_summoning_sickness(id);
                let act = LegalAction::ActivateAbility {
                    source: id,
                    ability_index: 0,
                };
                let menu =
                    PriorityContext::new(&g, p, vec![act.clone(), LegalAction::PassPriority])
                        .unwrap();
                if ai.decide_priority(&g, &menu) == act {
                    let candidates = hand
                        .iter()
                        .map(|&o| SelectableObject::new(o, g.object(o).unwrap().name.to_string()))
                        .collect();
                    let c = SelectObjectsContext::new(
                        p,
                        Some(id),
                        "Choose a card from your hand to manifest",
                        candidates,
                        1,
                        Some(1),
                    );
                    let answer = ai.decide_objects(&g, &c);
                    let index = hand
                        .iter()
                        .position(|&o| answer.as_slice() == [o])
                        .map_or(-2, |i| i as i32);
                    format!("play {index}")
                } else {
                    "pass -1".into()
                }
            }
            _ => panic!("{line}"),
        };
        let expected = match f[0] {
            "X" | "M" => normalize(f[5], f[6]),
            "R" => normalize(f[7], f[8]),
            "T" => normalize(f[5], f[6]),
            "O" => f[3].to_string(),
            "A" => f[4].to_string(),
            _ => f[4].to_string(),
        };
        if got != expected {
            errors.push(format!("{line} got {got}"));
        }
    }
    assert_eq!(cases, 2240);
    let sample: Vec<_> = ["X", "R", "T", "A", "N", "M", "O"]
        .iter()
        .flat_map(|k| errors.iter().filter(move |e| e.starts_with(k)).take(6))
        .collect();
    assert!(
        errors.is_empty(),
        "{} differences, sample {sample:#?}",
        errors.len()
    );
}

fn normalize(decision: &str, value: &str) -> String {
    if decision == "play" {
        format!("play {value}")
    } else {
        "pass -1".into()
    }
}
