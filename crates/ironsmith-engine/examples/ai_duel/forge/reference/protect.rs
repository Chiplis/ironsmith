// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;
use crate::forge::spell::protect;
use ironsmith::game_state::StackEntry;

fn unit(g: &mut GameState, def: &ironsmith::cards::CardDefinition, who: PlayerId) -> ObjectId {
    let id = g.create_object_from_definition(def, who, Zone::Battlefield);
    g.remove_summoning_sickness(id);
    id
}

fn foe(cost: &str, types: &str, n: u32) -> ironsmith::cards::CardDefinition {
    compile(
        "Enemy",
        &format!("Mana cost: {cost}\nType: {types}\nPower/Toughness: {n}/{n}"),
    )
}

// ProtectReference.enemies for the G, D and C sections.
fn enemies(g: &mut GameState, q: PlayerId, e: usize) -> Vec<ObjectId> {
    let defs = match e {
        1 => vec![foe("{3}{G}", "Creature — Beast", 4)],
        2 => vec![foe("{3}{B}", "Creature — Horror", 4)],
        3 => vec![foe("{4}", "Artifact Creature — Golem", 4)],
        4 => vec![foe("{G}", "Creature — Elf", 1)],
        5 => vec![
            foe("{1}{G}", "Creature — Bear", 2),
            foe("{1}{B}", "Creature — Rat", 2),
        ],
        6 => {
            let mut v = vec![foe("{1}{G}", "Creature — Bear", 2)];
            v.extend((0..3).map(|_| foe("{1}{B}", "Creature — Rat", 2)));
            v
        }
        _ => vec![],
    };
    defs.iter().map(|d| unit(g, d, q)).collect()
}

// ProtectReference window index to the turn structure.
fn window(g: &mut GameState, w: usize, p: PlayerId, q: PlayerId) -> bool {
    g.turn.turn_number = 7;
    let own = w != 0 && w != 4;
    g.turn.active_player = if own { p } else { q };
    (g.turn.phase, g.turn.step) = match w {
        0 | 1 => (Phase::FirstMain, None),
        2 => (Phase::Combat, Some(Step::DeclareAttackers)),
        3 | 4 => (Phase::Combat, Some(Step::DeclareBlockers)),
        _ => (Phase::NextMain, None),
    };
    own
}

// ProtectReference.fight.
#[allow(clippy::too_many_arguments)]
fn fight(
    g: &mut GameState,
    w: usize,
    own: bool,
    p: PlayerId,
    q: PlayerId,
    ours: ObjectId,
    theirs: &[ObjectId],
    e: usize,
) {
    if !(2..=4).contains(&w) {
        return;
    }
    let mut c = ironsmith::CombatState::default();
    if own {
        c.attackers.push(ironsmith::AttackerInfo {
            creature: ours,
            target: AttackTarget::Player(q),
        });
        if w == 3 && !theirs.is_empty() {
            let n = if e == 6 { 1 } else { theirs.len() };
            c.blockers.insert(ours, theirs[..n].to_vec());
        }
    } else if let Some(&a) = theirs.first() {
        c.attackers.push(ironsmith::AttackerInfo {
            creature: a,
            target: AttackTarget::Player(p),
        });
        c.blockers.insert(a, vec![ours]);
    }
    g.combat = Some(c);
}

fn activated(g: &GameState, id: ObjectId) -> ironsmith::ability::ActivatedAbility {
    g.object(id)
        .unwrap()
        .abilities
        .iter()
        .find_map(|a| match &a.kind {
            AbilityKind::Activated(act) if !a.is_mana_ability() => Some(act.clone()),
            _ => None,
        })
        .unwrap()
}

// The resolution-time color menu, answered through protect::option.
fn menu_choice(g: &GameState, p: PlayerId, source: ObjectId, m: &Memory) -> &'static str {
    let gains = protect::read(&activated_or_trigger(g, source))
        .unwrap()
        .gains;
    let menu = SelectOptionsContext::new(
        p,
        Some(source),
        "",
        gains
            .iter()
            .enumerate()
            .map(|(i, x)| SelectableOption::new(i, x.label()))
            .collect(),
        1,
        1,
    );
    protect::option(g, &menu, m).map_or("?", |i| gains[i].label())
}

fn activated_or_trigger(g: &GameState, id: ObjectId) -> ironsmith::ResolutionProgram {
    g.object(id)
        .unwrap()
        .abilities
        .iter()
        .find_map(|a| match &a.kind {
            AbilityKind::Activated(act) if !a.is_mana_ability() => Some(act.effects.clone()),
            AbilityKind::Triggered(t) => Some(t.effects.clone()),
            _ => None,
        })
        .unwrap()
}

fn check(errors: Vec<String>, cases: usize, expected: usize) {
    assert_eq!(cases, expected);
    assert!(
        errors.is_empty(),
        "{} differences {:?}",
        errors.len(),
        &errors[..errors.len().min(24)]
    );
}

// getProtectCreatures rolls for Giver of Runes before ValidTgts drops it.
#[test]
fn java_giver_rolls_before_valid_targets() {
    let giver = compile(
        "Giver of Runes",
        "Mana cost: {W}\nType: Creature — Kor Cleric\nPower/Toughness: 1/2\n{T}: Another target creature you control gains protection from colorless or from the color of your choice until end of turn.",
    );
    let soldier = creature("Unit", (3, 3)).mana_cost(mana(3)).build();
    let (mut errors, mut cases) = (vec![], 0);
    for line in include_str!("protect.txt").lines() {
        let Some(rest) = line.strip_prefix("G ") else {
            continue;
        };
        let f: Vec<_> = rest.split_whitespace().collect();
        let n: Vec<i32> = f[..4].iter().map(|x| x.parse().unwrap()).collect();
        let [o, e, life, seed] = n[..] else {
            unreachable!()
        };
        let (mut g, p, q, _) = setup();
        window(&mut g, 1, p, q);
        g.players[q.index()].life = life;
        let mine = if o == 0 {
            let a = unit(&mut g, &giver, p);
            [a, unit(&mut g, &soldier, p)]
        } else {
            let a = unit(&mut g, &soldier, p);
            [a, unit(&mut g, &giver, p)]
        };
        let id = mine[o as usize];
        enemies(&mut g, q, e as usize);
        let act = activated(&g, id);
        let mut m = Memory::new(seed as u64);
        m.profile = java_profile("Default");
        let (score, plan) =
            spell::program_score(&g, p, id, &act.effects, false, Some(&act), &mut m);
        let willing = i32::from(score > 0);
        let target = match plan.announcement.targets.as_deref() {
            Some([Target::Object(x)]) if willing == 1 => {
                mine.iter().position(|v| v == x).map_or(-3, |i| i as i32)
            }
            Some(_) if willing == 1 => -2,
            _ => -1,
        };
        let next = m.roll(100) as i32;
        let choice = if willing == 1 {
            let shape = protect::read(&act.effects).unwrap();
            let saved = mine.get(target.max(0) as usize).copied();
            protect::choose(&g, p, id, saved, &shape.gains).label()
        } else {
            "-"
        };
        let got = format!("{willing} {target} {next} {choice}");
        if got != f[4..].join(" ") {
            errors.push(format!("{line} | got {got}"));
        }
        cases += 1;
    }
    check(errors, cases, 112);
}

// A Defined$ Self grant has no target card for chooseProtectionType.
#[test]
fn java_self_protection() {
    let knight = compile(
        "Knight of Dawn",
        "Mana cost: {1}{W}{W}\nType: Creature — Human Knight\nPower/Toughness: 2/2\nFirst strike\n{W}{W}: Knight of Dawn gains protection from the color of your choice until end of turn.",
    );
    let threats = [
        ("R", "Threat deals 3 damage to target creature."),
        ("B", "Destroy target creature."),
        ("R", "Threat deals 1 damage to target creature."),
        ("W", "Exile target creature."),
    ]
    .map(|(c, text)| {
        compile(
            "Threat",
            &format!("Mana cost: {{{c}}}\nType: Instant\n{text}"),
        )
    });
    let (mut errors, mut cases) = (vec![], 0);
    for line in include_str!("protect.txt").lines() {
        let Some(rest) = line.strip_prefix("D ") else {
            continue;
        };
        let f: Vec<_> = rest.split_whitespace().collect();
        let n: Vec<usize> = f[..4].iter().map(|x| x.parse().unwrap()).collect();
        let [w, t, e, seed] = n[..] else {
            unreachable!()
        };
        let (mut g, p, q, _) = setup();
        let own = window(&mut g, w, p, q);
        let id = unit(&mut g, &knight, p);
        let theirs = enemies(&mut g, q, e);
        fight(&mut g, w, own, p, q, id, &theirs, e);
        if t > 0 {
            let top = g.create_object_from_definition(&threats[t - 1], q, Zone::Stack);
            let mut entry = StackEntry::new(top, q);
            entry.targets.push(Target::Object(id));
            g.stack.push(entry);
        }
        let act = activated(&g, id);
        let mut m = Memory::new(seed as u64);
        m.profile = java_profile("Default");
        let (score, _) = spell::program_score(&g, p, id, &act.effects, false, Some(&act), &mut m);
        let next = m.roll(100);
        let got = format!(
            "{} {next} {}",
            i32::from(score > 0),
            menu_choice(&g, p, id, &m)
        );
        if got != f[4..].join(" ") {
            errors.push(format!("{line} | got {got}"));
        }
        cases += 1;
    }
    check(errors, cases, 840);
}

// A mandatory trigger's chosen target decides the color in combat.
#[test]
fn java_trigger_protection_choice() {
    let host = compile(
        "Host",
        "Mana cost: {2}\nType: Artifact\nWhen this artifact enters, target creature gains protection from the color of your choice until end of turn.",
    );
    let soldier = creature("Unit", (3, 3)).mana_cost(mana(3)).build();
    let (mut errors, mut cases) = (vec![], 0);
    for line in include_str!("protect.txt").lines() {
        let Some(rest) = line.strip_prefix("C ") else {
            continue;
        };
        let f: Vec<_> = rest.split_whitespace().collect();
        let (w, e): (usize, usize) = (f[0].parse().unwrap(), f[1].parse().unwrap());
        let (mut g, p, q, _) = setup();
        let own = window(&mut g, w, p, q);
        let ours = unit(&mut g, &soldier, p);
        let source = g.create_object_from_definition(&host, p, Zone::Battlefield);
        let theirs = enemies(&mut g, q, e);
        fight(&mut g, w, own, p, q, ours, &theirs, e);
        let mut all = vec![ours];
        all.extend(&theirs);
        let prompt = TargetsContext::new(
            p,
            source,
            "",
            vec![TargetRequirementContext::single(
                "",
                all.iter().copied().map(Target::Object).collect(),
            )],
        );
        let mut m = Memory::new(7);
        let got = match protect::trigger(&g, &prompt, &mut m) {
            Some(answer) => {
                crate::forge::mana_order::note_targets(&mut m, &prompt, &answer);
                let target = match answer.as_slice() {
                    [Target::Object(x)] => all.iter().position(|v| v == x).unwrap() as i32,
                    _ => -3,
                };
                format!("1 {target} {}", menu_choice(&g, p, source, &m))
            }
            None => "0 -2 -".into(),
        };
        if got != f[2..].join(" ") {
            errors.push(format!("{line} | got {got}"));
        }
        cases += 1;
    }
    check(errors, cases, 42);
}

#[test]
fn java_protection_grants() {
    let cards = [
        compile(
            "Gods Willing",
            "Mana cost: {W}\nType: Instant\nTarget creature you control gains protection from the color of your choice until end of turn.\nScry 1.",
        ),
        compile(
            "Apostle's Blessing",
            "Mana cost: {1}{W/P}\nType: Instant\nTarget artifact or creature you control gains protection from artifacts or from the color of your choice until end of turn.",
        ),
        compile(
            "Mother of Runes",
            "Mana cost: {W}\nType: Creature — Human Cleric\nPower/Toughness: 1/1\n{T}: Target creature you control gains protection from the color of your choice until end of turn.",
        ),
        compile(
            "Akroma's Blessing",
            "Mana cost: {2}{W}\nType: Instant\nChoose a color. Creatures you control gain protection from the chosen color until end of turn.\nCycling {W}",
        ),
        compile(
            "Shelter All",
            "Mana cost: {2}{W}\nType: Instant\nCreatures you control gain protection from the color of your choice until end of turn.",
        ),
    ];
    let threats = [
        ("R", "Threat deals 3 damage to target creature."),
        ("B", "Destroy target creature."),
        ("R", "Threat deals 1 damage to target creature."),
        ("W", "Exile target creature."),
    ]
    .map(|(c, text)| {
        compile(
            "Threat",
            &format!("Mana cost: {{{c}}}\nType: Instant\n{text}"),
        )
    });
    let soldier = creature("Unit", (3, 3)).mana_cost(mana(3)).build();
    let enemy = |cost: &str, types: &str, n: u32| {
        compile(
            "Enemy",
            &format!("Mana cost: {cost}\nType: {types}\nPower/Toughness: {n}/{n}"),
        )
    };
    let foes = [
        vec![],
        vec![enemy("{3}{G}", "Creature — Beast", 4)],
        vec![enemy("{3}{B}", "Creature — Horror", 4)],
        vec![enemy("{4}", "Artifact Creature — Golem", 4)],
        vec![enemy("{G}", "Creature — Elf", 1)],
        vec![
            enemy("{1}{G}", "Creature — Bear", 2),
            enemy("{1}{B}", "Creature — Rat", 2),
        ],
    ];
    let mut errors = vec![];
    let mut cases = 0;
    for line in include_str!("protect.txt").lines() {
        if ["T ", "G ", "D ", "C "].iter().any(|x| line.starts_with(x)) {
            continue;
        }
        let f: Vec<_> = line.split_whitespace().collect();
        let n: Vec<i32> = f[1..10].iter().map(|x| x.parse().unwrap()).collect();
        let [k, w, t, e, life, seed, _, _, _] = n[..] else {
            unreachable!()
        };
        let (k, w, t, e) = (k as usize, w as usize, t as usize, e as usize);
        let (mut g, p, q, _) = setup();
        g.turn.turn_number = 7;
        let own = w != 0 && w != 4;
        g.turn.active_player = if own { p } else { q };
        (g.turn.phase, g.turn.step) = match w {
            0 | 1 => (Phase::FirstMain, None),
            2 => (Phase::Combat, Some(Step::DeclareAttackers)),
            3 | 4 => (Phase::Combat, Some(Step::DeclareBlockers)),
            _ => (Phase::NextMain, None),
        };
        g.players[q.index()].life = life;
        let ours = unit(&mut g, &soldier, p);
        let mut mine = vec![ours];
        let id = if k == 2 {
            let mother = unit(&mut g, &cards[2], p);
            mine.push(mother);
            mother
        } else {
            g.create_object_from_definition(&cards[k], p, Zone::Hand)
        };
        let theirs: Vec<_> = foes[e].iter().map(|d| unit(&mut g, d, q)).collect();
        if (2..=4).contains(&w) {
            let mut c = ironsmith::CombatState::default();
            if own {
                c.attackers.push(ironsmith::AttackerInfo {
                    creature: ours,
                    target: AttackTarget::Player(q),
                });
                if w == 3 && !theirs.is_empty() {
                    c.blockers.insert(ours, theirs.clone());
                }
            } else if let Some(&a) = theirs.first() {
                c.attackers.push(ironsmith::AttackerInfo {
                    creature: a,
                    target: AttackTarget::Player(p),
                });
                c.blockers.insert(a, vec![ours]);
            }
            g.combat = Some(c);
        }
        if t > 0 {
            let top = g.create_object_from_definition(&threats[t - 1], q, Zone::Stack);
            let mut entry = StackEntry::new(top, q);
            entry.targets.push(Target::Object(ours));
            g.stack.push(entry);
        }
        let mut m = Memory::new(seed as u64);
        m.profile = java_profile(f[0]);
        let (score, plan) = if k == 2 {
            let act = g
                .object(id)
                .unwrap()
                .abilities
                .iter()
                .find_map(|a| match &a.kind {
                    AbilityKind::Activated(act) if !a.is_mana_ability() => Some(act.clone()),
                    _ => None,
                })
                .unwrap();
            spell::program_score(&g, p, id, &act.effects, false, Some(&act), &mut m)
        } else {
            spell::cast(
                &g,
                p,
                id,
                g.object(id).unwrap(),
                &ironsmith::CastingMethod::Normal,
                &mut m,
            )
        };
        let willing = i32::from(score > 0);
        let target = match plan.announcement.targets.as_deref() {
            Some([Target::Object(x)]) if willing == 1 => {
                mine.iter().position(|v| v == x).map_or(-3, |i| i as i32)
            }
            Some(_) if willing == 1 => -2,
            _ => -1,
        };
        let next = m.roll(100) as i32;
        let choice = if willing == 1 && k <= 2 {
            let program = match k {
                2 => cards[2]
                    .abilities
                    .iter()
                    .find_map(|a| match &a.kind {
                        AbilityKind::Activated(act) => Some(act.effects.clone()),
                        _ => None,
                    })
                    .unwrap(),
                _ => cards[k].spell_effect.clone().unwrap(),
            };
            let shape = protect::read(&program).unwrap();
            let saved = mine.get(target.max(0) as usize).copied();
            protect::choose(&g, p, id, saved, &shape.gains).label()
        } else {
            "-"
        };
        let got = format!("{willing} {target} {next} {choice}");
        if got != f[7..].join(" ") {
            errors.push(format!("{line} | got {got}"));
        }
        cases += 1;
    }
    assert_eq!(cases, 28800);
    assert!(
        errors.is_empty(),
        "{} differences {:?}",
        errors.len(),
        &errors[..errors.len().min(24)]
    );
}

#[test]
fn java_mandatory_protection_triggers() {
    let host = compile(
        "Host",
        "Mana cost: {2}\nType: Artifact\nWhen this artifact enters, target creature gains protection from the color of your choice until end of turn.",
    );
    let soldier = creature("Unit", (3, 3)).mana_cost(mana(3)).build();
    let small = compile(
        "Small",
        "Mana cost: {1}\nType: Creature — Soldier\nPower/Toughness: 1/1\nProtection from white\nProtection from blue\nProtection from black\nProtection from red\nProtection from green",
    );
    let enemy = |cost: &str, types: &str, n: u32| {
        compile(
            "Enemy",
            &format!("Mana cost: {cost}\nType: {types}\nPower/Toughness: {n}/{n}"),
        )
    };
    let foes = [
        vec![],
        vec![enemy("{3}{G}", "Creature — Beast", 4)],
        vec![enemy("{3}{B}", "Creature — Horror", 4)],
        vec![enemy("{4}", "Artifact Creature — Golem", 4)],
        vec![enemy("{G}", "Creature — Elf", 1)],
        vec![
            enemy("{1}{G}", "Creature — Bear", 2),
            enemy("{1}{B}", "Creature — Rat", 2),
        ],
    ];
    let mut errors = vec![];
    let mut cases = 0;
    for line in include_str!("protect.txt").lines() {
        let Some(rest) = line.strip_prefix("T ") else {
            continue;
        };
        let f: Vec<i32> = rest
            .split_whitespace()
            .map(|x| x.parse().unwrap())
            .collect();
        let (w, e, ours) = (f[0] as usize, f[1] as usize, f[2]);
        let (mut g, p, q, _) = setup();
        g.turn.turn_number = 7;
        let own = w != 0 && w != 4;
        g.turn.active_player = if own { p } else { q };
        (g.turn.phase, g.turn.step) = match w {
            0 | 1 => (Phase::FirstMain, None),
            2 => (Phase::Combat, Some(Step::DeclareAttackers)),
            3 | 4 => (Phase::Combat, Some(Step::DeclareBlockers)),
            _ => (Phase::NextMain, None),
        };
        let mut all = vec![];
        if ours == 1 || ours == 2 {
            all.push(unit(&mut g, &soldier, p));
        }
        if ours >= 2 {
            all.push(unit(&mut g, &small, p));
        }
        let source = g.create_object_from_definition(&host, p, Zone::Battlefield);
        all.extend(foes[e].iter().map(|d| unit(&mut g, d, q)));
        let legal = all.iter().copied().map(Target::Object).collect();
        let prompt = TargetsContext::new(
            p,
            source,
            "",
            vec![TargetRequirementContext::single("", legal)],
        );
        let mut m = Memory::new(7);
        let got = match protect::trigger(&g, &prompt, &mut m).as_deref() {
            Some([Target::Object(x)]) => [1, all.iter().position(|v| v == x).unwrap() as i32],
            Some(_) => [1, -3],
            None => [0, -2],
        };
        if got[..] != f[3..] {
            errors.push(format!("{line} | got {got:?}"));
        }
        cases += 1;
    }
    assert_eq!(cases, 144);
    assert!(
        errors.is_empty(),
        "{} differences {:?}",
        errors.len(),
        &errors[..errors.len().min(24)]
    );
}

#[test]
fn protection_choice_follows_the_threat_below() {
    let (mut g, p, q, mut ai) = setup();
    g.turn.active_player = q;
    let willing = compile(
        "Gods Willing",
        "Mana cost: {W}\nType: Instant\nTarget creature you control gains protection from the color of your choice until end of turn.\nScry 1.",
    );
    let bolt = compile(
        "Threat",
        "Mana cost: {R}\nType: Instant\nThreat deals 3 damage to target creature.",
    );
    let soldier = creature("Unit", (3, 3)).mana_cost(mana(3)).build();
    let ours = unit(&mut g, &soldier, p);
    let top = g.create_object_from_definition(&bolt, q, Zone::Stack);
    let mut entry = StackEntry::new(top, q);
    entry.targets.push(Target::Object(ours));
    g.stack.push(entry);
    let id = g.create_object_from_definition(&willing, p, Zone::Hand);
    let ctx = PriorityContext::new(&g, p, vec![cast(id), LegalAction::PassPriority]).unwrap();
    assert_eq!(ai.decide_priority(&g, &ctx), cast(id));
    let stack_id = g.move_object_by_game_rule(id, Zone::Stack).unwrap();
    let prompt = TargetsContext::new(
        p,
        stack_id,
        "",
        vec![TargetRequirementContext::single(
            "",
            vec![Target::Object(ours)],
        )],
    );
    assert_eq!(ai.decide_targets(&g, &prompt), [Target::Object(ours)]);
    let menu = SelectOptionsContext::new(
        p,
        Some(stack_id),
        "",
        ["White", "Blue", "Black", "Red", "Green"]
            .iter()
            .enumerate()
            .map(|(i, label)| SelectableOption::new(i, *label))
            .collect(),
        1,
        1,
    );
    assert_eq!(ai.decide_options(&g, &menu), [3]);
}
