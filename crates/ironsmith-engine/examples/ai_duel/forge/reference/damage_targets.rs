// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;
use crate::finishers::tests::land;
use ironsmith::game_loop::extract_target_requirements_from_program_with_modes;

const SPELLS: [(&str, &str); 6] = [
    (
        "Lightning Bolt",
        "Mana cost: {R}\nType: Instant\nLightning Bolt deals 3 damage to any target.",
    ),
    (
        "Forked Bolt",
        "Mana cost: {R}\nType: Sorcery\nForked Bolt deals 2 damage divided as you choose among one or two targets.",
    ),
    (
        "Fireball",
        "Mana cost: {X}{R}\nType: Sorcery\nThis spell costs {1} more to cast for each target beyond the first.\nFireball deals X damage divided evenly, rounded down, among any number of targets.",
    ),
    (
        "Jeskai Charm",
        "Mana cost: {U}{R}{W}\nType: Instant\nChoose one —\n• Put target creature on top of its owner's library.\n• Jeskai Charm deals 4 damage to target opponent or planeswalker.\n• Creatures you control get +1/+1 and gain lifelink until end of turn.",
    ),
    (
        "Pestilence",
        "Mana cost: {2}{B}{B}\nType: Enchantment\nAt the beginning of the end step, if no creatures are on the battlefield, sacrifice Pestilence.\n{B}: Pestilence deals 1 damage to each creature and each player.",
    ),
    (
        "Stuffy Doll",
        "Mana cost: {5}\nType: Artifact Creature — Construct\nPower/Toughness: 0/1\nIndestructible\nAs Stuffy Doll enters, choose a player.\nWhenever Stuffy Doll is dealt damage, it deals that much damage to the chosen player.\n{T}: Stuffy Doll deals 1 damage to itself.",
    ),
];

fn label(g: &GameState, p: PlayerId, t: Target) -> String {
    match t {
        Target::Player(who) if who == p => "Y".into(),
        Target::Player(_) => "P".into(),
        Target::Object(id) => {
            if g.calculated_card_types(id)
                .contains(&CardType::Planeswalker)
            {
                "W".into()
            } else if g.object(id).is_some_and(|o| o.name.starts_with("Threat")) {
                format!("c{}", body(g, id).life)
            } else if g.controller_of(g.object(id).unwrap()) == p {
                "m".into()
            } else {
                "x".into()
            }
        }
    }
}

#[test]
fn java_damage_targets() {
    let spells = SPELLS.map(|(name, text)| compile(name, text));
    let walker = compile(
        "Probe Walker",
        "Mana cost: {4}\nType: Planeswalker\nLoyalty: 3\n+1: You gain 1 life.\n−5: Draw three cards.",
    );
    let mountain = land("Mountain", ironsmith::Subtype::Mountain);
    let swamp = land("Swamp", ironsmith::Subtype::Swamp);
    let mut errors = vec![];
    let mut cases = 0;
    for line in include_str!("damage_targets.txt").lines() {
        let f: Vec<_> = line.split_whitespace().collect();
        let n = |i: usize| f[i].parse::<usize>().unwrap();
        let (spell, board, pw, life, window, seed) = (n(1), f[2], n(3), n(4), n(5), n(6));
        let (mut g, p, q, _) = setup();
        g.turn.turn_number = 7;
        g.turn.active_player = if window % 2 == 0 { p } else { q };
        (g.turn.phase, g.turn.step) = match window {
            0 => (Phase::FirstMain, None),
            1 => (Phase::Combat, Some(Step::DeclareAttackers)),
            2 => (Phase::NextMain, None),
            _ => (Phase::Ending, Some(Step::End)),
        };
        g.players[q.index()].life = life as i32;
        for _ in 0..4 {
            g.create_object_from_definition(&mountain, p, Zone::Battlefield);
        }
        g.create_object_from_definition(&swamp, p, Zone::Battlefield);
        let host = if spell >= 4 {
            let id = g.create_object_from_definition(&spells[spell], p, Zone::Battlefield);
            g.remove_summoning_sickness(id);
            if spell == 5 {
                g.set_chosen_player(id, q);
            }
            id
        } else {
            g.create_object_from_definition(&spells[spell], p, Zone::Hand)
        };
        for _ in 0..3 {
            g.create_object_from_definition(&mountain, p, Zone::Hand);
        }
        let mut attackers = vec![];
        for k in board.bytes().filter(|&k| k != b'-') {
            let k = (k - b'0') as i32;
            let def = creature(&format!("Threat{k}"), (k, k))
                .mana_cost(mana(k as u32))
                .build();
            let id = g.create_object_from_definition(&def, q, Zone::Battlefield);
            g.remove_summoning_sickness(id);
            attackers.push(id);
        }
        if pw > 0 {
            let id = g.create_object_from_definition(&walker, q, Zone::Battlefield);
            set_loyalty(&mut g, id, pw as u32);
        }
        if window == 1 {
            let mut c = ironsmith::CombatState::default();
            for &a in &attackers {
                c.attackers.push(ironsmith::AttackerInfo {
                    creature: a,
                    target: AttackTarget::Player(p),
                });
            }
            g.combat = Some(c);
            g.turn_store.combat_phases_started_this_turn = 1;
        }
        let mut memory = Memory::new(seed as u64);
        memory.profile = java_profile(f[0]);
        let (score, plan) = if spell >= 4 {
            let ability = g
                .object(host)
                .unwrap()
                .abilities
                .iter()
                .find(|a| matches!(a.kind, AbilityKind::Activated(_)) && !a.is_mana_ability())
                .cloned()
                .unwrap();
            let AbilityKind::Activated(act) = &ability.kind else {
                unreachable!()
            };
            spell::program_score(&g, p, host, &act.effects, false, Some(act), &mut memory)
        } else {
            let o = g.object(host).unwrap().clone();
            spell::cast(
                &g,
                p,
                host,
                &o,
                &ironsmith::CastingMethod::Normal,
                &mut memory,
            )
        };
        let play = score > 0;
        let next = memory.clone().percent_roll() as usize;
        let mut x = 0;
        let mut tokens = vec![];
        if play && spell < 4 {
            let stable = g.object(host).unwrap().stable_id.object_id();
            memory.intent = Some((stable, plan));
            let stack = g.move_object_by_game_rule(host, Zone::Stack).unwrap();
            let mut modes = None;
            if spell == 3 {
                let prompt = SelectOptionsContext::new(
                    p,
                    Some(stack),
                    "",
                    (0..3).map(|i| SelectableOption::new(i, "")).collect(),
                    1,
                    1,
                );
                let chosen = options(&g, &prompt, &mut memory).unwrap_or_default();
                tokens.push(format!(
                    "mode{}",
                    chosen
                        .iter()
                        .map(|i| i.to_string())
                        .collect::<Vec<_>>()
                        .join("+")
                ));
                modes = Some(chosen);
            }
            if spell == 2 {
                let mut prompt = NumberContext::new(p, Some(stack), 0, 100, "");
                prompt.is_x_value = true;
                x = number(&g, &prompt, &mut memory);
            }
            let program = g.object(stack).unwrap().spell_effect.clone().unwrap();
            let reqs = extract_target_requirements_from_program_with_modes(
                &g,
                &program,
                p,
                Some(stack),
                modes.as_deref(),
            );
            let c = TargetsContext::new(
                p,
                stack,
                "",
                reqs.iter()
                    .map(|r| {
                        let mut t = TargetRequirementContext::single("", r.legal_targets.clone());
                        t.min_targets = r.min_targets;
                        t.max_targets = r.max_targets;
                        t
                    })
                    .collect(),
            );
            let chosen = targets(&g, &c, &mut memory).unwrap_or_default();
            if spell == 1 && !chosen.is_empty() {
                let menu = chosen
                    .iter()
                    .map(|&target| DistributeTarget {
                        target,
                        name: String::new(),
                    })
                    .collect();
                let d = DistributeContext::new(p, Some(stack), "", 2, menu, 1);
                for (t, amount) in distribute(&g, &d, &memory).unwrap_or_default() {
                    tokens.push(format!("{}:{amount}", label(&g, p, t)));
                }
            } else {
                tokens.extend(chosen.into_iter().map(|t| label(&g, p, t)));
            }
        }
        let mut want: Vec<_> = if f[9] == "-" {
            vec![]
        } else {
            f[9].split(',').map(str::to_owned).collect()
        };
        let mode = (spell == 3 && !want.is_empty()).then(|| want.remove(0));
        want.sort();
        let got_mode = (spell == 3 && !tokens.is_empty()).then(|| tokens.remove(0));
        tokens.sort();
        let got = (usize::from(play), x as usize, got_mode, tokens, next);
        let expected = (n(7), n(8), mode, want, n(10));
        if got != expected {
            errors.push((line, got));
        }
        cases += 1;
    }
    assert_eq!(cases, 8832);
    assert!(
        errors.is_empty(),
        "{} differences {:#?}",
        errors.len(),
        &errors[..errors.len().min(30)]
    );
}

#[test]
fn damage_recognizers() {
    let (mut g, p, _, _) = setup();
    let mut object = |name: &str, text: &str| {
        let id = g.create_object_from_definition(&compile(name, text), p, Zone::Battlefield);
        g.object(id).unwrap().clone()
    };
    let creature = "Type: Creature — Beast\nPower/Toughness: 2/2\n";
    let reflects = [
        ("Stuffy Doll", SPELLS[5].1, true),
        (
            "Boros Reckoner",
            "Mana cost: {R/W}{R/W}{R/W}\nType: Creature — Minotaur Wizard\nPower/Toughness: 3/3\nWhenever Boros Reckoner is dealt damage, it deals that much damage to any target.\n{R/W}: Boros Reckoner gains first strike until end of turn.",
            true,
        ),
        (
            "Jackal Pup",
            "Mana cost: {R}\nType: Creature — Jackal\nPower/Toughness: 2/1\nWhenever Jackal Pup is dealt damage, it deals that much damage to you.",
            false,
        ),
    ];
    for (name, text, want) in reflects {
        assert_eq!(spell::reflects(&object(name, text)), want, "{name}");
    }
    let sac = "At the beginning of the end step, if no creatures are on the battlefield, sacrifice {N}.\n";
    let waits = [
        (
            "Pestilence",
            format!(
                "Mana cost: {{2}}{{B}}{{B}}\nType: Enchantment\n{}{{B}}: Pestilence deals 1 damage to each creature and each player.",
                sac.replace("{N}", "Pestilence")
            ),
            true,
        ),
        (
            "Pyrohemia",
            format!(
                "Mana cost: {{2}}{{R}}{{R}}\nType: Enchantment\n{}{{R}}: Pyrohemia deals 1 damage to each creature and each player.",
                sac.replace("{N}", "Pyrohemia")
            ),
            true,
        ),
        (
            "Thrashing Wumpus",
            format!(
                "Mana cost: {{3}}{{B}}{{B}}\n{creature}{{B}}: Thrashing Wumpus deals 1 damage to each creature and each player."
            ),
            false,
        ),
        (
            "Pestilence Demon",
            format!(
                "Mana cost: {{5}}{{B}}{{B}}{{B}}\n{creature}Flying\n{{B}}: Pestilence Demon deals 1 damage to each creature and each player."
            ),
            false,
        ),
    ];
    for (name, text, want) in waits {
        assert_eq!(
            spell::waits_for_end_step(&object(name, &text)),
            want,
            "{name}"
        );
    }
}
