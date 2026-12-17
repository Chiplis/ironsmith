// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;
use ironsmith::object::CounterType;

fn source_cards() -> Vec<(&'static str, ironsmith::cards::CardDefinition)> {
    [
        ("Murder", "Mana cost: {1}{B}{B}\nType: Instant\nDestroy target creature."),
        ("Vindicate", "Mana cost: {1}{W}{B}\nType: Sorcery\nDestroy target permanent."),
        (
            "Sapper",
            "Mana cost: {2}\nType: Creature — Goblin\nPower/Toughness: 1/1\n{1}, Sacrifice Sapper: Destroy target creature.",
        ),
        (
            "Vraska, Relic Seeker",
            "Mana cost: {4}{B}{G}\nType: Legendary Planeswalker — Vraska\nLoyalty: 6\n+2: Create a 2/2 black Pirate creature token with menace.\n−3: Destroy target artifact, creature, or enchantment. Create a Treasure token.\n−10: Target player's life total becomes 1.",
        ),
        (
            "Spirit Mirror",
            "Mana cost: {2}{W}{W}\nType: Enchantment\nAt the beginning of your upkeep, if there are no Reflection tokens on the battlefield, create a 2/2 white Reflection creature token.\n{0}: Destroy target Reflection.",
        ),
        (
            "Grave Pact",
            "Mana cost: {1}{B}{B}{B}\nType: Enchantment\nWhenever a creature you control dies, each other player sacrifices a creature.",
        ),
        (
            "Reflection",
            "Type: Creature — Reflection\nPower/Toughness: 2/2",
        ),
        (
            "Diaochan, Artful Beauty",
            "Mana cost: {3}{R}\nType: Legendary Creature — Human Advisor\nPower/Toughness: 1/1\n{T}: Destroy target creature of your choice, then destroy target creature of an opponent's choice. Activate only during your turn, before attackers are declared.",
        ),
        (
            "Lethal Vapors",
            "Mana cost: {2}{B}{B}\nType: Enchantment\nWhenever a creature enters, destroy it.\n{0}: Destroy Lethal Vapors. You skip your next turn. Any player may activate this ability.",
        ),
        (
            "River Boa",
            "Mana cost: {1}{G}\nType: Creature — Snake\nPower/Toughness: 2/1\nIslandwalk\n{G}: Regenerate River Boa.",
        ),
    ]
    .into_iter()
    .map(|(name, text)| (name, compile(name, text)))
    .collect()
}

fn destroy_ability(g: &GameState, id: ObjectId) -> usize {
    g.object(id)
        .unwrap()
        .abilities
        .iter()
        .position(|a| {
            matches!(&a.kind, AbilityKind::Activated(act)
                if !a.is_mana_ability() && Plan::from_program(&act.effects).primary == Role::Destroy)
        })
        .unwrap()
}

fn board(
    g: &mut GameState,
    who: PlayerId,
    group: &str,
    types: &[ironsmith::cards::CardDefinition],
    boa: &ironsmith::cards::CardDefinition,
) -> Vec<ObjectId> {
    let mut out = vec![];
    for ch in group.bytes().filter(|&b| b != b'-') {
        let extra;
        let def = match ch {
            b'R' => boa,
            b'p' => {
                extra = compile(
                    "Lotus Petal",
                    "Mana cost: {0}\nType: Artifact\n{T}, Sacrifice Lotus Petal: Add one mana of any color.",
                );
                &extra
            }
            b'g' => {
                extra = compile(
                    "Moss Idol",
                    "Mana cost: {2}\nType: Artifact\n{1}: Regenerate target white creature.",
                );
                &extra
            }
            b'r' => {
                extra = compile(
                    "Mending Druid",
                    "Mana cost: {2}\nType: Creature — Human\nPower/Toughness: 1/1\n{1}: Regenerate target creature.",
                );
                &extra
            }
            b'C' => &types[super::control_tests::card_index(b'3')],
            b'l' => &types[super::control_tests::card_index(b'L')],
            _ => &types[super::control_tests::card_index(ch)],
        };
        let id = g.create_object_from_definition(def, who, Zone::Battlefield);
        match ch {
            b'C' => {
                g.add_counters(id, CounterType::Shield, 1);
            }
            b'l' => g.tap(id),
            _ => (),
        }
        g.remove_summoning_sickness(id);
        out.push(id);
    }
    out
}

// DestroyAi.doTriggerNoCost for a mandatory entry trigger.
fn trigger(
    f: &[&str],
    types: &[ironsmith::cards::CardDefinition],
    boa: &ironsmith::cards::CardDefinition,
) -> i32 {
    let source = compile(
        "Probe Trigger",
        "Mana cost: {3}\nType: Creature\nPower/Toughness: 2/2\nWhen this creature enters, destroy target creature.",
    );
    let (mut g, p, q, _) = setup();
    g.turn.turn_number = 7;
    let mut all = board(&mut g, q, f[2], types, boa);
    let host = g.create_object_from_definition(&source, p, Zone::Battlefield);
    all.push(host);
    all.extend(board(&mut g, p, f[3], types, boa));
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
    let [req] = reqs.as_slice() else {
        panic!("one requirement")
    };
    let mut ai = ForgeController::new(f[4].parse().unwrap());
    ai.set_seat(p, java_profile(f[1]), &[]);
    let mut requirement = TargetRequirementContext::single("", req.legal_targets.clone());
    requirement.min_targets = req.min_targets;
    let prompt = TargetsContext::new(p, host, "", vec![requirement]);
    match ai.decide_targets(&g, &prompt).as_slice() {
        [Target::Object(id)] => all.iter().position(|v| v == id).map_or(-3, |i| i as i32),
        [] => -1,
        _ => -4,
    }
}

#[test]
fn java_destroy_targets_and_logics() {
    let named = source_cards();
    let card = |name: &str| &named.iter().find(|(n, _)| *n == name).unwrap().1;
    let types = super::control_tests::cards();
    let mut errors = vec![];
    let mut cases = 0;
    for line in include_str!("destroy.txt").lines() {
        cases += 1;
        let f: Vec<_> = line.split_whitespace().collect();
        if f[0] == "Trigger" {
            let got = trigger(&f, &types, card("River Boa"));
            if got != f[5].parse::<i32>().unwrap() {
                eprintln!("DIFF {line} got {got}");
                errors.push(format!("{line} got {got}"));
            }
            continue;
        }
        let (source, theirs, window) = (f[1], f[2], f[3].parse::<u8>().unwrap());
        let (mut g, p, q, _) = setup();
        g.turn.turn_number = 7;
        let mut foes = board(&mut g, q, theirs, &types, card("River Boa"));
        let mut mine = vec![];
        let put = |g: &mut GameState, name: &str, who: PlayerId, list: &mut Vec<ObjectId>| {
            let id = g.create_object_from_definition(card(name), who, Zone::Battlefield);
            list.push(id);
            id
        };
        let (host, activated) = match source {
            "M" => (
                g.create_object_from_definition(card("Murder"), p, Zone::Hand),
                false,
            ),
            "V" => (
                g.create_object_from_definition(card("Vindicate"), p, Zone::Hand),
                false,
            ),
            "S" => (put(&mut g, "Sapper", p, &mut mine), true),
            "K3" | "K4" | "K6" => {
                let id = put(&mut g, "Vraska, Relic Seeker", p, &mut mine);
                set_loyalty(&mut g, id, u32::from(source.as_bytes()[1] - b'0'));
                (id, true)
            }
            "P" | "N" => {
                let id = put(&mut g, "Spirit Mirror", p, &mut mine);
                if source == "P" {
                    put(&mut g, "Grave Pact", p, &mut mine);
                }
                put(&mut g, "Reflection", p, &mut mine);
                (id, true)
            }
            "D" => (put(&mut g, "Diaochan, Artful Beauty", p, &mut mine), true),
            _ => (put(&mut g, "Lethal Vapors", q, &mut foes), true),
        };
        for &id in foes.iter().chain(&mine) {
            g.remove_summoning_sickness(id);
        }
        let all: Vec<_> = foes.iter().chain(&mine).copied().collect();
        g.turn.active_player = if window == 0 { p } else { q };
        (g.turn.phase, g.turn.step) = match window {
            0 => (Phase::FirstMain, None),
            1 => (Phase::Combat, Some(Step::DeclareAttackers)),
            2 => (Phase::Combat, Some(Step::DeclareBlockers)),
            _ => (Phase::Ending, Some(Step::End)),
        };
        if matches!(window, 1 | 2) {
            let mut c = ironsmith::CombatState::default();
            if let Some(&attacker) = foes
                .iter()
                .find(|&&id| g.calculated_card_types(id).contains(&CardType::Creature))
            {
                c.attackers.push(ironsmith::AttackerInfo {
                    creature: attacker,
                    target: AttackTarget::Player(p),
                });
            }
            g.combat = Some(c);
        }
        // The timing permissions of each source. Mana is not modeled.
        let legal = match source {
            "V" | "K3" | "K4" | "K6" | "D" => window == 0,
            _ => true,
        };
        let action = if activated {
            LegalAction::ActivateAbility {
                source: host,
                ability_index: destroy_ability(&g, host),
            }
        } else {
            cast(host)
        };
        let mut ai = ForgeController::new(f[4].parse().unwrap());
        ai.set_seat(p, java_profile(f[0]), &[]);
        let mut got = -1;
        if legal {
            let ctx = PriorityContext::new(&g, p, vec![action.clone(), LegalAction::PassPriority])
                .unwrap();
            if ai.decide_priority(&g, &ctx) == action {
                let effects = match &action {
                    LegalAction::ActivateAbility { ability_index, .. } => {
                        match &g.object(host).unwrap().abilities[*ability_index].kind {
                            AbilityKind::Activated(act) => act.effects.clone(),
                            _ => unreachable!(),
                        }
                    }
                    _ => g
                        .object(host)
                        .unwrap()
                        .spell_effect
                        .as_deref()
                        .unwrap()
                        .clone(),
                };
                let reqs =
                    ironsmith::game_loop::extract_target_requirements_from_program_with_modes(
                        &g,
                        &effects,
                        p,
                        Some(host),
                        None,
                    );
                got = match reqs.first() {
                    None => -2,
                    Some(req) => {
                        let prompt = TargetsContext::new(
                            p,
                            host,
                            "",
                            vec![TargetRequirementContext::single(
                                "",
                                req.legal_targets.clone(),
                            )],
                        );
                        match ai.decide_targets(&g, &prompt).as_slice() {
                            [Target::Object(id)] => {
                                all.iter().position(|v| v == id).map_or(-3, |i| i as i32)
                            }
                            _ => -4,
                        }
                    }
                };
            }
        }
        if got != f[5].parse::<i32>().unwrap() {
            eprintln!("DIFF {line} got {got}");
            errors.push(format!("{line} got {got}"));
        }
    }
    assert_eq!(cases, 8736);
    assert!(
        errors.is_empty(),
        "{} differences {:?}",
        errors.len(),
        &errors[..errors.len().min(40)]
    );
}
