// SPDX-License-Identifier: GPL-3.0-or-later
//! SpecialCardAi.GideonBlackblade and FogAi's SeriousDamage logic (Spike
//! Weaver) through the priority path, against GideonWeaverReference.
use super::*;
use crate::finishers::tests::land;

fn activated(g: &GameState, id: ObjectId) -> Vec<usize> {
    g.object(id)
        .unwrap()
        .abilities
        .iter()
        .enumerate()
        .filter(|(_, a)| matches!(a.kind, AbilityKind::Activated(_)))
        .map(|(i, _)| i)
        .collect()
}

#[test]
fn java_gideon_blackblade_and_spike_weaver() {
    let blade = compile(
        "Blade",
        "Mana cost: {1}{W}{W}\nType: Legendary Planeswalker — Gideon\nLoyalty: 4\nDuring your turn, Blade is a 4/4 Human Soldier creature with indestructible that's still a planeswalker.\nPrevent all damage that would be dealt to Blade during your turn.\n+1: Up to one other target creature you control gains your choice of vigilance, lifelink, or indestructible until end of turn.\n−6: Exile target nonland permanent.",
    );
    let weaver = compile(
        "Weaver",
        "Mana cost: {2}{G}{G}\nType: Creature — Spike\nPower/Toughness: 0/0\nWeaver enters with three +1/+1 counters on it.\n{2}, Remove a +1/+1 counter from Weaver: Put a +1/+1 counter on target creature.\n{1}, Remove a +1/+1 counter from Weaver: Prevent all combat damage that would be dealt this turn.",
    );
    let forest = land("Forest", ironsmith::Subtype::Forest);
    let bear = creature("Probe", (2, 2)).mana_cost(mana(3)).build();
    let flier = creature("Probe", (5, 5))
        .mana_cost(mana(3))
        .flying()
        .build();
    let enemy = creature("Probe", (3, 3)).mana_cost(mana(3)).build();
    let mut count = 0;
    let mut errors = vec![];
    for line in include_str!("gideon_weaver.txt").lines() {
        let f: Vec<_> = line.split_whitespace().collect();
        let (mut g, p, q, _) = setup();
        let mut ai = ForgeController::new(7);
        ai.set_seat(p, java_profile(f[1]), &[]);
        g.turn.turn_number = 5;
        let got = if f[0] == "G" {
            g.turn.active_player = p;
            let id = g.create_object_from_definition(&blade, p, Zone::Battlefield);
            set_loyalty(&mut g, id, 4);
            let mut mine = vec![];
            for c in f[2].chars() {
                let def = match c {
                    '2' => &bear,
                    '5' => &flier,
                    _ => continue,
                };
                let unit = g.create_object_from_definition(def, p, Zone::Battlefield);
                g.remove_summoning_sickness(unit);
                mine.push(unit);
            }
            if f[3] == "3" {
                let unit = g.create_object_from_definition(&enemy, q, Zone::Battlefield);
                g.remove_summoning_sickness(unit);
            }
            let actions = ironsmith::decision::compute_legal_actions(&g, p).unwrap();
            let ctx = PriorityContext::new(&g, p, actions).unwrap();
            match ai.decide_priority(&g, &ctx) {
                LegalAction::PassPriority => "pass -1".to_string(),
                LegalAction::ActivateAbility {
                    source,
                    ability_index,
                } if source == id => {
                    let index = activated(&g, id)
                        .iter()
                        .position(|&i| i == ability_index)
                        .unwrap();
                    let legal = mine.iter().copied().map(Target::Object).collect();
                    let mut req = TargetRequirementContext::single("", legal);
                    req.min_targets = 0;
                    let prompt = TargetsContext::new(p, id, "", vec![req]);
                    let target = match ai.decide_targets(&g, &prompt).as_slice() {
                        [Target::Object(t)] => mine.iter().position(|v| v == t).unwrap() as i32,
                        [] => -1,
                        _ => -2,
                    };
                    format!("{index} {target}")
                }
                other => format!("{other:?}"),
            }
        } else {
            g.turn.active_player = q;
            g.players[p.index()].life = f[2].parse().unwrap();
            let id = g.create_object_from_definition(&weaver, p, Zone::Battlefield);
            g.remove_summoning_sickness(id);
            let current = g.counter_count(id, ironsmith::object::CounterType::PlusOnePlusOne);
            g.add_counters(
                id,
                ironsmith::object::CounterType::PlusOnePlusOne,
                3 - current,
            );
            for _ in 0..2 {
                g.create_object_from_definition(&forest, p, Zone::Battlefield);
            }
            let power = f[3].parse::<i32>().unwrap();
            let unit = creature("Probe", (power, power)).mana_cost(mana(3)).build();
            let attacker = g.create_object_from_definition(&unit, q, Zone::Battlefield);
            g.remove_summoning_sickness(attacker);
            g.turn.phase = Phase::Combat;
            g.turn.step = Some(if f[4] == "A" {
                Step::DeclareAttackers
            } else {
                Step::DeclareBlockers
            });
            let mut c = ironsmith::CombatState::default();
            c.attackers.push(ironsmith::AttackerInfo {
                creature: attacker,
                target: AttackTarget::Player(p),
            });
            g.combat = Some(c);
            let action = LegalAction::ActivateAbility {
                source: id,
                ability_index: activated(&g, id)[1],
            };
            let ctx = PriorityContext::new(&g, p, vec![action.clone(), LegalAction::PassPriority])
                .unwrap();
            u8::from(ai.decide_priority(&g, &ctx) == action).to_string()
        };
        let want = f[if f[0] == "G" { 4 } else { 5 }..].join(" ");
        if got != want {
            errors.push(format!("{line} -> {got}"));
        }
        count += 1;
    }
    assert_eq!(count, 120);
    assert!(
        errors.is_empty(),
        "{} differences {:?}",
        errors.len(),
        &errors[..errors.len().min(16)]
    );
}

#[test]
fn serious_damage_recognizer() {
    let weaver = compile(
        "Weaver",
        "Mana cost: {2}{G}{G}\nType: Creature — Spike\nPower/Toughness: 0/0\nWeaver enters with three +1/+1 counters on it.\n{1}, Remove a +1/+1 counter from Weaver: Prevent all combat damage that would be dealt this turn.",
    );
    let plain = compile(
        "Shrine",
        "Mana cost: {2}\nType: Artifact\n{1}, {T}: Prevent all combat damage that would be dealt this turn.",
    );
    let (mut g, p, _, _) = setup();
    let a = g.create_object_from_definition(&weaver, p, Zone::Battlefield);
    let b = g.create_object_from_definition(&plain, p, Zone::Battlefield);
    assert!(fog::serious_damage(g.object(a).unwrap()));
    assert!(!fog::serious_damage(g.object(b).unwrap()));
}
