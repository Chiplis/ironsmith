// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;
use ironsmith::object::AttachmentTarget;

const CURSES: [(&str, &str); 5] = [
    (
        "Shackles",
        "Mana cost: {W}\nType: Enchantment — Aura\nEnchant creature\nEnchanted creature can't block, and its activated abilities can't be activated.",
    ),
    (
        "Manacles",
        "Mana cost: {1}{W}\nType: Enchantment — Aura\nEnchant creature\nEnchanted creature can't attack.",
    ),
    (
        "Apathy",
        "Mana cost: {2}{W}\nType: Enchantment — Aura\nEnchant creature\nEnchanted creature can't attack or block.",
    ),
    (
        "Pacifism",
        "Mana cost: {1}{W}\nType: Enchantment — Aura\nEnchant creature\nEnchanted creature can't attack or block.",
    ),
    (
        "Weaken",
        "Mana cost: {1}{B}\nType: Enchantment — Aura\nEnchant creature\nEnchanted creature gets -2/-0 and can't block.",
    ),
];

const GEAR: [(&str, &str); 3] = [
    (
        "Spurs",
        "Mana cost: {1}\nType: Artifact — Equipment\nEquipped creature has first strike.\nEquip {1}",
    ),
    (
        "Mold",
        "Mana cost: {1}\nType: Artifact — Equipment\nEquipped creature has base power and toughness 5/5.\nEquip {1}",
    ),
    (
        "Blade",
        "Mana cost: {1}\nType: Artifact — Equipment\nEquipped creature gets +2/+2.\nEquip {1}",
    ),
];

fn unit(k: char) -> ironsmith::cards::CardDefinition {
    let name = format!("Unit{k}");
    let body = |p: i32, t: i32, cost: u32| creature(&name, (p, t)).mana_cost(mana(cost));
    match k {
        'a' => body(1, 1, 1).build(),
        'b' => body(2, 2, 2).build(),
        'c' => body(4, 4, 4).build(),
        'r' => body(3, 3, 3).trample().build(),
        'd' => body(0, 4, 2).defender().build(),
        _ => unreachable!("{k}"),
    }
}

fn lands() -> Vec<ironsmith::cards::CardDefinition> {
    ["Plains", "Island", "Swamp", "Mountain", "Forest"]
        .map(|name| compile(name, &format!("Type: Basic Land — {name}")))
        .to_vec()
}

fn ready(g: &mut GameState, def: &ironsmith::cards::CardDefinition, owner: PlayerId) -> ObjectId {
    let id = g.create_object_from_definition(def, owner, Zone::Battlefield);
    g.remove_summoning_sickness(id);
    id
}

// The candidates map to the Java positions, and a refusal is -1.
fn decide(
    g: &GameState,
    p: PlayerId,
    profile: Profile,
    action: LegalAction,
    source: ObjectId,
    candidates: &[ObjectId],
) -> i32 {
    let mut ai = ForgeController::new(0);
    ai.set_seat(p, profile, &[]);
    let ctx = PriorityContext::new(g, p, vec![action.clone(), LegalAction::PassPriority]).unwrap();
    if ai.decide_priority(g, &ctx) != action {
        return -1;
    }
    let legal = candidates.iter().copied().map(Target::Object).collect();
    let req = TargetRequirementContext::single("", legal);
    let prompt = TargetsContext::new(p, source, "", vec![req]);
    let answer = ai.decide_targets(g, &prompt);
    candidates
        .iter()
        .position(|&c| answer.as_slice() == [Target::Object(c)])
        .map_or(-2, |i| i as i32)
}

#[test]
fn java_non_stacking_attach_effect() {
    let curses = CURSES.map(|(name, text)| (name, compile(name, text)));
    let gear = GEAR.map(|(name, text)| (name, compile(name, text)));
    let lands = lands();
    let rows = include_str!("non_stacking.txt").lines().collect::<Vec<_>>();
    assert_eq!(rows.len(), 392);
    let mut errors = vec![];
    for line in rows {
        let f: Vec<_> = line.split_whitespace().collect();
        let profile = java_profile(f[1]);
        let expected = f[f.len() - 1].parse::<i32>().unwrap();
        let unit_of = |i: usize| unit(f[i].chars().next().unwrap());
        let (mut g, p, q, _) = setup();
        g.turn.turn_number = 7;
        g.turn.phase = Phase::FirstMain;
        let got = match f[0] {
            "A" => {
                let (_, def) = curses.iter().find(|(name, _)| *name == f[2]).unwrap();
                for land in &lands {
                    g.create_object_from_definition(land, p, Zone::Battlefield);
                }
                let x = ready(&mut g, &unit('c'), q);
                let y = ready(&mut g, &unit_of(3), q);
                if f[4] == "1" {
                    let copy = g.create_object_from_definition(def, p, Zone::Battlefield);
                    assert!(g.attach_object_to_target(copy, AttachmentTarget::Object(x)));
                }
                let source = g.create_object_from_definition(def, p, Zone::Hand);
                decide(&g, p, profile, cast(source), source, &[x, y])
            }
            "E" => {
                let (_, def) = gear.iter().find(|(name, _)| *name == f[2]).unwrap();
                let source = ready(&mut g, def, p);
                let x = ready(&mut g, &unit_of(3), p);
                let y = ready(&mut g, &unit('b'), p);
                let z = ready(&mut g, &unit_of(4), p);
                if f[5] == "1" {
                    let copy = ready(&mut g, def, p);
                    assert!(g.attach_object_to_target(copy, AttachmentTarget::Object(x)));
                }
                for _ in 0..2 {
                    ready(&mut g, &lands[2], p);
                }
                if f[6] == "1" {
                    assert!(g.attach_object_to_target(source, AttachmentTarget::Object(y)));
                }
                let index = g
                    .object(source)
                    .unwrap()
                    .abilities
                    .iter()
                    .position(
                        |a| matches!(&a.kind, AbilityKind::Activated(act) if act.keyword.is_some()),
                    )
                    .unwrap();
                let action = LegalAction::ActivateAbility {
                    source,
                    ability_index: index,
                };
                decide(&g, p, profile, action, source, &[x, y, z])
            }
            _ => unreachable!(),
        };
        if got != expected {
            errors.push(format!("{line} got {got}"));
        }
    }
    assert!(errors.is_empty(), "{} mismatches {errors:#?}", errors.len());
}

#[test]
fn recognizes_non_stacking_shapes() {
    let (mut g, p, _, _) = setup();
    for (name, text, expected) in CURSES
        .iter()
        .map(|&(n, t)| (n, t, n != "Weaken"))
        .chain(GEAR.iter().map(|&(n, t)| (n, t, n != "Blade")))
    {
        let id = g.create_object_from_definition(&compile(name, text), p, Zone::Battlefield);
        assert_eq!(
            spell::attach::non_stacking(g.object(id).unwrap()),
            expected,
            "{name}"
        );
    }
}
