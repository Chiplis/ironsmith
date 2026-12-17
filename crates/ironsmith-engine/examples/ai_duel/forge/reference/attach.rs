// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;
use ironsmith::object::AttachmentTarget;

const AURAS: [(&str, &str); 9] = [
    (
        "Control Magic",
        "Mana cost: {2}{U}{U}\nType: Enchantment — Aura\nEnchant creature\nYou control enchanted creature.",
    ),
    (
        "Confiscate",
        "Mana cost: {4}{U}{U}\nType: Enchantment — Aura\nEnchant permanent\nYou control enchanted permanent.",
    ),
    (
        "Animate Dead",
        "Mana cost: {1}{B}\nType: Enchantment — Aura\nEnchant creature card in a graveyard\nWhen Animate Dead enters, if it's on the battlefield, it loses \"enchant creature card in a graveyard\" and gains \"enchant creature put onto the battlefield with Animate Dead.\" Return enchanted creature card to the battlefield under your control and attach Animate Dead to it. When Animate Dead leaves the battlefield, that creature's controller sacrifices it.\nEnchanted creature gets -1/-0.",
    ),
    (
        "Curiosity",
        "Mana cost: {U}\nType: Enchantment — Aura\nEnchant creature\nWhenever enchanted creature deals damage to an opponent, you may draw a card.",
    ),
    (
        "Rancor",
        "Mana cost: {G}\nType: Enchantment — Aura\nEnchant creature\nEnchanted creature gets +2/+0 and has trample.",
    ),
    (
        "Flight",
        "Mana cost: {U}\nType: Enchantment — Aura\nEnchant creature\nEnchanted creature has flying.",
    ),
    (
        "Spur",
        "Mana cost: {R}\nType: Enchantment — Aura\nEnchant creature\nEnchanted creature gets +1/+1 and has haste.",
    ),
    (
        "Claustrophobia",
        "Mana cost: {1}{U}{U}\nType: Enchantment — Aura\nEnchant creature\nWhen Claustrophobia enters, tap enchanted creature.\nEnchanted creature doesn't untap during its controller's untap step.",
    ),
    (
        "Spectral Prison",
        "Mana cost: {1}{U}\nType: Enchantment — Aura\nEnchant creature\nEnchanted creature doesn't untap during its controller's untap step.",
    ),
];

fn unit(k: char) -> ironsmith::cards::CardDefinition {
    let name = format!("Unit{k}");
    let body = |p: i32, t: i32, cost: u32| creature(&name, (p, t)).mana_cost(mana(cost));
    match k {
        'a' => body(1, 1, 1).build(),
        'b' => body(2, 2, 2).build(),
        'c' => body(4, 4, 4).build(),
        'f' => body(2, 2, 3).flying().build(),
        'r' => body(3, 3, 3).trample().build(),
        'd' => body(0, 4, 2).defender().build(),
        'v' => body(3, 3, 3).vigilance().build(),
        'z' => body(0, 3, 2).build(),
        'A' => compile(&name, "Mana cost: {3}\nType: Artifact"),
        'E' => compile(&name, "Mana cost: {5}\nType: Enchantment"),
        'W' => compile(&name, "Mana cost: {4}\nType: Planeswalker\nLoyalty: 4"),
        'L' => compile(&name, "Type: Basic Land — Forest"),
        _ => unreachable!("{k}"),
    }
}

fn lands() -> Vec<ironsmith::cards::CardDefinition> {
    ["Plains", "Island", "Swamp", "Mountain", "Forest"]
        .map(|name| compile(name, &format!("Type: Basic Land — {name}")))
        .to_vec()
}

fn group(g: &mut GameState, owner: PlayerId, spec: &str, zone: Zone) -> Vec<ObjectId> {
    let (mut sick, mut tapped) = (false, false);
    let mut ids = vec![];
    for k in spec.chars() {
        match k {
            '-' => continue,
            '+' => sick = true,
            '~' => tapped = true,
            _ => {
                let id = g.create_object_from_definition(&unit(k), owner, zone);
                if zone == Zone::Battlefield {
                    if sick {
                        g.set_summoning_sick(id);
                    } else {
                        g.remove_summoning_sickness(id);
                    }
                    if tapped {
                        g.tap(id);
                    }
                }
                (sick, tapped) = (false, false);
                ids.push(id);
            }
        }
    }
    ids
}

fn controller(seed: &str, profile: Profile, p: PlayerId) -> ForgeController {
    let mut ai = ForgeController::new(seed.parse().unwrap());
    ai.set_seat(p, profile, &[]);
    ai
}

// The objects map to the Java list positions, and a refusal is -1.
fn decide(
    ai: &mut ForgeController,
    g: &GameState,
    p: PlayerId,
    action: LegalAction,
    source: ObjectId,
    legal: Vec<Target>,
    all: &[Target],
) -> i32 {
    let ctx = PriorityContext::new(g, p, vec![action.clone(), LegalAction::PassPriority]).unwrap();
    if ai.decide_priority(g, &ctx) != action {
        return -1;
    }
    let req = TargetRequirementContext::single("", legal);
    let prompt = TargetsContext::new(p, source, "", vec![req]);
    let answer = ai.decide_targets(g, &prompt);
    all.iter()
        .position(|t| answer.as_slice() == [*t])
        .map_or(-2, |i| i as i32)
}

#[test]
fn java_attach_preferences() {
    let auras = AURAS.map(|(name, text)| (name, compile(name, text)));
    let lands = lands();
    let hold = compile(
        "Hold",
        "Mana cost: {3}{B}{B}\nType: Enchantment — Aura Curse\nEnchant player\nCreatures enchanted player controls get -1/-1.",
    );
    let plating = compile(
        "Plating",
        "Mana cost: {2}\nType: Artifact — Equipment\nEquipped creature gets +1/+0 for each artifact you control.\n{B}{B}: Attach Plating to target creature you control.\nEquip {1}",
    );
    let rows = include_str!("attach.txt").lines().collect::<Vec<_>>();
    assert_eq!(rows.len(), 7344);
    let mut errors = vec![];
    let mut count = std::collections::BTreeMap::<&str, usize>::new();
    for line in rows {
        let f: Vec<_> = line.split_whitespace().collect();
        let profile = java_profile(f[1]);
        let expected = f[f.len() - 1].parse::<i32>().unwrap();
        let got = match f[0] {
            "A" => {
                let (mut g, p, q, _) = setup();
                let (_, def) = auras
                    .iter()
                    .find(|(name, _)| name.split(' ').any(|word| word == f[2]))
                    .unwrap();
                let parts: Vec<_> = f[3].split('/').collect();
                g.turn.turn_number = 7;
                g.turn.phase = if f[4] == "0" {
                    Phase::FirstMain
                } else {
                    Phase::NextMain
                };
                let mut all = group(&mut g, p, parts[0], Zone::Battlefield);
                for land in &lands {
                    all.push(g.create_object_from_definition(land, p, Zone::Battlefield));
                }
                all.extend(group(&mut g, q, parts[1], Zone::Battlefield));
                all.extend(group(&mut g, p, parts[2], Zone::Graveyard));
                all.extend(group(&mut g, q, parts[3], Zone::Graveyard));
                let source = g.create_object_from_definition(def, p, Zone::Hand);
                let filter = g
                    .object(source)
                    .unwrap()
                    .aura_attach_filter
                    .clone()
                    .unwrap();
                let legal = ironsmith::game_loop::compute_legal_targets(
                    &g,
                    &filter.target_spec(),
                    p,
                    Some(source),
                );
                let all = all.into_iter().map(Target::Object).collect::<Vec<_>>();
                let mut ai = controller(f[5], profile, p);
                decide(&mut ai, &g, p, cast(source), source, legal, &all)
            }
            "P" => {
                let mut g = GameState::new(["A", "B", "C"].map(String::from).to_vec(), 20);
                let players = [0, 1, 2].map(PlayerId::from_index);
                let p = players[0];
                for (who, life) in players.iter().zip(&f[2..5]) {
                    g.players[who.index()].life = life.parse().unwrap();
                }
                g.turn.active_player = p;
                g.turn.phase = Phase::FirstMain;
                g.turn.turn_number = 7;
                let source = g.create_object_from_definition(&hold, p, Zone::Hand);
                let all = players.map(Target::Player);
                let mut ai = controller(f[5], profile, p);
                decide(&mut ai, &g, p, cast(source), source, all.to_vec(), &all)
            }
            "E" => {
                let (mut g, p, q, _) = setup();
                let n = |i: usize| f[i].parse::<usize>().unwrap();
                let (phase, blocked, artifacts, life, other) = (n(2), n(3), n(4), n(5), n(6));
                g.players[q.index()].life = life as i32;
                g.turn.turn_number = 7;
                (g.turn.phase, g.turn.step) = match phase {
                    0 => (Phase::FirstMain, None),
                    1 => (Phase::Combat, Some(Step::DeclareBlockers)),
                    _ => (Phase::NextMain, None),
                };
                let source = g.create_object_from_definition(&plating, p, Zone::Battlefield);
                let carrier = g.create_object_from_definition(&unit('b'), p, Zone::Battlefield);
                let mut mine = vec![source, carrier];
                let runner = (other > 0).then(|| {
                    let id = g.create_object_from_definition(
                        &unit(if other == 1 { 'a' } else { 'r' }),
                        p,
                        Zone::Battlefield,
                    );
                    mine.push(id);
                    id
                });
                for _ in 0..artifacts {
                    mine.push(g.create_object_from_definition(&unit('A'), p, Zone::Battlefield));
                }
                for _ in 0..2 {
                    mine.push(g.create_object_from_definition(&lands[2], p, Zone::Battlefield));
                }
                for &id in &mine {
                    g.remove_summoning_sickness(id);
                }
                let wall = g.create_object_from_definition(&unit('d'), q, Zone::Battlefield);
                g.remove_summoning_sickness(wall);
                assert!(g.attach_object_to_target(source, AttachmentTarget::Object(carrier)));
                if phase == 1 {
                    let mut combat = ironsmith::CombatState::default();
                    for id in std::iter::once(carrier).chain(runner) {
                        combat.attackers.push(ironsmith::AttackerInfo {
                            creature: id,
                            target: AttackTarget::Player(q),
                        });
                    }
                    if blocked == 1 {
                        combat.blockers.insert(carrier, vec![wall]);
                        combat.blocked_attackers.insert(carrier);
                    }
                    g.combat = Some(combat);
                }
                let index = g
                    .object(source)
                    .unwrap()
                    .abilities
                    .iter()
                    .position(|a| match &a.kind {
                        AbilityKind::Activated(act) => act.keyword.is_none(),
                        _ => false,
                    })
                    .unwrap();
                let action = LegalAction::ActivateAbility {
                    source,
                    ability_index: index,
                };
                let legal = std::iter::once(carrier)
                    .chain(runner)
                    .map(Target::Object)
                    .collect();
                let all = mine.into_iter().map(Target::Object).collect::<Vec<_>>();
                let mut ai = controller(f[7], profile, p);
                decide(&mut ai, &g, p, action, source, legal, &all)
            }
            _ => unreachable!(),
        };
        if got != expected {
            let key = match f[0] {
                "A" => f[2],
                other => other,
            };
            *count.entry(key).or_default() += 1;
            if errors.len() < 40 {
                errors.push(format!("{line} got {got}"));
            }
        }
    }
    assert!(count.is_empty(), "{count:?} {errors:#?}");
}
