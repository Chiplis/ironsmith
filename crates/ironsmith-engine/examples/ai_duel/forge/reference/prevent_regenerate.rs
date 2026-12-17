// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;
use crate::forge::spell::prevent;
use ironsmith::game_state::StackEntry;

fn unit(g: &mut GameState, def: &ironsmith::cards::CardDefinition, who: PlayerId) -> ObjectId {
    let id = g.create_object_from_definition(def, who, Zone::Battlefield);
    g.remove_summoning_sickness(id);
    id
}

fn soldier(name: &str, n: u32) -> ironsmith::cards::CardDefinition {
    compile(
        name,
        &format!("Mana cost: {{{n}}}\nType: Creature — Soldier\nPower/Toughness: {n}/{n}"),
    )
}

fn enemies(e: usize) -> Vec<u32> {
    match e {
        1 | 2 => vec![4],
        3 => vec![1],
        4 => vec![4, 4],
        _ => vec![],
    }
}

fn window(g: &mut GameState, w: usize, p: PlayerId, q: PlayerId) {
    g.turn.turn_number = 7;
    g.turn.active_player = if w >= 2 { p } else { q };
    (g.turn.phase, g.turn.step) = match w {
        0 => (Phase::FirstMain, None),
        1 | 2 => (Phase::Combat, Some(Step::DeclareBlockers)),
        _ => (Phase::NextMain, None),
    };
}

// PreventReference.fight.
#[allow(clippy::too_many_arguments)]
fn fight(
    g: &mut GameState,
    own: bool,
    e: usize,
    victim: ObjectId,
    pal: ObjectId,
    foes: &[ObjectId],
    p: PlayerId,
    q: PlayerId,
) {
    let mut c = ironsmith::CombatState::default();
    if e > 0 {
        let attack = |c: &mut ironsmith::CombatState, a: ObjectId, who: PlayerId| {
            c.attackers.push(ironsmith::AttackerInfo {
                creature: a,
                target: AttackTarget::Player(who),
            })
        };
        if own {
            attack(&mut c, victim, q);
            if e == 4 {
                attack(&mut c, pal, q);
            }
            if e != 2 {
                c.blockers.insert(victim, vec![foes[0]]);
            }
            if e == 4 {
                c.blockers.insert(pal, vec![foes[1]]);
            }
        } else {
            for &f in foes {
                attack(&mut c, f, p);
            }
            if e != 2 {
                c.blockers.insert(foes[0], vec![victim]);
            }
            if e == 4 {
                c.blockers.insert(foes[1], vec![pal]);
            }
        }
    }
    g.combat = Some(c);
}

fn encode(t: Option<&Target>, all: &[ObjectId], p: PlayerId, q: PlayerId) -> i32 {
    match t {
        None => -1,
        Some(Target::Player(x)) if *x == p => 100,
        Some(Target::Player(x)) if *x == q => 101,
        Some(Target::Player(_)) => -4,
        Some(Target::Object(x)) => all.iter().position(|v| v == x).map_or(-3, |i| i as i32),
    }
}

fn cards() -> Vec<ironsmith::cards::CardDefinition> {
    [
        (
            "Healing Salve",
            "Mana cost: {W}\nType: Instant\nPrevent the next 3 damage that would be dealt to any target this turn.",
        ),
        (
            "Samite Healer",
            "Mana cost: {1}{W}\nType: Creature — Human Cleric\nPower/Toughness: 1/1\n{T}: Prevent the next 1 damage that would be dealt to any target this turn.",
        ),
        (
            "River Boa",
            "Mana cost: {1}{G}\nType: Creature — Snake\nPower/Toughness: 2/1\nIslandwalk\n{G}: Regenerate River Boa.",
        ),
        (
            "Drudge Skeletons",
            "Mana cost: {1}{B}\nType: Creature — Skeleton\nPower/Toughness: 1/1\n{B}: Regenerate Drudge Skeletons.",
        ),
        (
            "Wrap in Vigor",
            "Mana cost: {1}{G}\nType: Instant\nRegenerate each creature you control.",
        ),
        (
            "Teferi's Protection",
            "Mana cost: {2}{W}\nType: Instant\nUntil your next turn, your life total can't change and you gain protection from everything. All permanents you control phase out. (While they're phased out, they're treated as though they don't exist. They phase in before you untap during your untap step.)\nExile Teferi's Protection.",
        ),
        (
            "Death Ward",
            "Mana cost: {W}\nType: Instant\nRegenerate target creature.",
        ),
        (
            "Shield of the Ages",
            "Mana cost: {2}\nType: Artifact\n{2}: Prevent the next 1 damage that would be dealt to you this turn.",
        ),
        (
            "Rainbow Efreet",
            "Mana cost: {3}{U}\nType: Creature — Efreet\nPower/Toughness: 3/1\nFlying\n{U}{U}: Rainbow Efreet phases out.",
        ),
        (
            "Reality Ripple",
            "Mana cost: {1}{U}\nType: Instant\nTarget artifact, creature, or land phases out.",
        ),
    ]
    .map(|(name, text)| compile(name, text))
    .to_vec()
}

#[test]
fn java_prevention_regeneration_and_phasing() {
    let cards = cards();
    let threats = [
        ("R", "Threat deals 3 damage to target creature."),
        ("B", "Destroy target creature."),
        ("R", "Threat deals 3 damage to target player."),
        ("R", "Threat deals 1 damage to target creature."),
        ("W", "Exile target creature."),
    ]
    .map(|(c, text)| {
        compile(
            "Threat",
            &format!("Mana cost: {{{c}}}\nType: Instant\n{text}"),
        )
    });
    let (unit_def, pal_def) = (soldier("Unit", 3), soldier("Pal", 1));
    let (big, small) = (soldier("Enemy", 4), soldier("Enemy", 1));
    let mut errors = vec![];
    let mut cases = 0;
    for line in include_str!("prevent_regenerate.txt").lines() {
        if line.starts_with("T ") || line.starts_with("C ") {
            continue;
        }
        let f: Vec<_> = line.split_whitespace().collect();
        let n: Vec<i32> = f[1..].iter().map(|x| x.parse().unwrap()).collect();
        let [k, w, t, e, life, shield, seed] = std::array::from_fn(|i| n[i]);
        let (k, w, t, e) = (k as usize, w as usize, t as usize, e as usize);
        let (mut g, p, q, _) = setup();
        window(&mut g, w, p, q);
        g.players[p.index()].life = life;
        let ours = unit(&mut g, &unit_def, p);
        let pal = unit(&mut g, &pal_def, p);
        let mut all = vec![ours, pal];
        let permanent = [1, 2, 3, 7, 8].contains(&k);
        let id = if permanent {
            let x = unit(&mut g, &cards[k], p);
            all.push(x);
            x
        } else {
            g.create_object_from_definition(&cards[k], p, Zone::Hand)
        };
        let victim = if [1, 2, 3, 8].contains(&k) { id } else { ours };
        let foes: Vec<_> = enemies(e)
            .into_iter()
            .map(|n| unit(&mut g, if n == 4 { &big } else { &small }, q))
            .collect();
        all.extend(&foes);
        if shield == 1 {
            g.add_regeneration_shield(victim, 1);
        }
        if w == 1 || w == 2 {
            fight(&mut g, w == 2, e, victim, pal, &foes, p, q);
        }
        if t > 0 {
            let top = g.create_object_from_definition(&threats[t - 1], q, Zone::Stack);
            let mut entry = StackEntry::new(top, q);
            entry.targets.push(if t == 3 {
                Target::Player(p)
            } else {
                Target::Object(victim)
            });
            g.stack.push(entry);
        }
        let mut m = Memory::new(seed as u64);
        m.profile = java_profile(f[0]);
        let (score, plan) = if permanent {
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
        let target = if willing == 1 {
            encode(
                plan.announcement.targets.as_deref().and_then(|t| t.first()),
                &all,
                p,
                q,
            )
        } else {
            -1
        };
        let next = m.roll(100) as i32;
        let got = format!("{willing} {target} {next}");
        if got != f[8..].join(" ") {
            errors.push(format!("{line} | got {got}"));
        }
        cases += 1;
    }
    assert_eq!(cases, 76800);
    assert!(
        errors.is_empty(),
        "{} differences {:?}",
        errors.len(),
        &errors[..errors.len().min(40)]
    );
}

#[test]
fn java_mandatory_prevention_regeneration_and_phasing_triggers() {
    let hosts = [
        compile(
            "Shimmering Efreet",
            "Mana cost: {2}{U}\nType: Creature — Efreet\nPower/Toughness: 2/2\nFlying\nWhenever this creature phases in, target creature phases out.",
        ),
        compile(
            "Host",
            "Mana cost: {2}\nType: Artifact\nWhen this artifact enters, regenerate target creature.",
        ),
        compile(
            "Host",
            "Mana cost: {2}\nType: Artifact\nWhen this artifact enters, prevent the next 3 damage that would be dealt to any target this turn.",
        ),
    ];
    let (unit_def, pal_def) = (soldier("Unit", 3), soldier("Pal", 1));
    let (big, small) = (soldier("Enemy", 4), soldier("Enemy", 1));
    let mut errors = vec![];
    let mut cases = 0;
    for line in include_str!("prevent_regenerate.txt").lines() {
        let Some(rest) = line.strip_prefix("T ") else {
            continue;
        };
        let f: Vec<i32> = rest
            .split_whitespace()
            .map(|x| x.parse().unwrap())
            .collect();
        let [kind, w, ours, e, shield] = std::array::from_fn(|i| f[i] as usize);
        let (mut g, p, q, _) = setup();
        window(&mut g, w, p, q);
        let mut all = vec![];
        let first = (ours >= 1).then(|| unit(&mut g, &unit_def, p));
        let pal = (ours >= 2).then(|| unit(&mut g, &pal_def, p));
        all.extend(first);
        all.extend(pal);
        let host = unit(&mut g, &hosts[kind], p);
        let foes: Vec<_> = enemies(e)
            .into_iter()
            .map(|n| unit(&mut g, if n == 4 { &big } else { &small }, q))
            .collect();
        all.extend(&foes);
        all.push(host);
        if shield == 1
            && let Some(x) = first
        {
            g.add_regeneration_shield(x, 1);
        }
        if w == 1 || w == 2 {
            match first {
                Some(x) if e != 4 || pal.is_some() => {
                    fight(&mut g, w == 2, e, x, pal.unwrap_or(x), &foes, p, q)
                }
                _ => g.combat = Some(ironsmith::CombatState::default()),
            }
        }
        let creatures = all
            .iter()
            .copied()
            .filter(|&x| g.calculated_card_types(x).contains(&CardType::Creature));
        let mut legal: Vec<_> = creatures.map(Target::Object).collect();
        if kind == 2 {
            legal.extend([Target::Player(p), Target::Player(q)]);
        }
        let prompt = TargetsContext::new(
            p,
            host,
            "",
            vec![TargetRequirementContext::single("", legal)],
        );
        let mut m = Memory::new(7);
        let got = match prevent::trigger(&g, &prompt, &mut m).as_deref() {
            Some([t]) => [1, encode(Some(t), &all, p, q)],
            Some(_) => [1, -3],
            None => [0, -2],
        };
        if got[..] != f[5..] {
            errors.push(format!("{line} | got {got:?}"));
        }
        cases += 1;
    }
    assert_eq!(cases, 360);
    assert!(
        errors.is_empty(),
        "{} differences {:?}",
        errors.len(),
        &errors[..errors.len().min(24)]
    );
}

#[test]
fn java_dont_phase_out_choice() {
    let plans = compile(
        "Change of Plans",
        "Mana cost: {X}{1}{U}\nType: Instant\nEach of X target creatures you control connive. You may have any number of them phase out.",
    );
    let ripples = compile(
        "Ripples of Potential",
        "Mana cost: {1}{U}\nType: Instant\nProliferate, then choose any number of permanents you control that had a counter put on them this way. Those permanents phase out.",
    );
    let mut errors = vec![];
    let mut cases = 0;
    for line in include_str!("prevent_regenerate.txt").lines() {
        let Some(rest) = line.strip_prefix("C ") else {
            continue;
        };
        let f: Vec<usize> = rest
            .split_whitespace()
            .map(|x| x.parse().unwrap())
            .collect();
        let [logic, n, expected] = [f[0], f[1], f[2]];
        let (mut g, p, _, _) = setup();
        g.turn.turn_number = 7;
        let pool: Vec<_> = (1..=n as u32)
            .map(|i| unit(&mut g, &soldier("Unit", i), p))
            .collect();
        let card = if logic == 0 { &plans } else { &ripples };
        let id = g.create_object_from_definition(card, p, Zone::Stack);
        let mut entry = StackEntry::new(id, p);
        if logic == 0 {
            entry.targets = pool.iter().copied().map(Target::Object).collect();
            entry.x_value = Some(n as u32);
        }
        g.stack.push(entry);
        let mut m = Memory::new(7);
        let candidates: Vec<_> = pool
            .iter()
            .map(|&x| ironsmith::decisions::context::SelectableObject::new(x, "Unit"))
            .collect();
        let select = SelectObjectsContext::new(p, Some(id), "Choose", candidates, 0, Some(n));
        let got = if logic == 0 && !boolean(&g, &BooleanContext::new(p, Some(id), ""), &mut m) {
            0
        } else {
            objects(&g, &select, &mut m).map_or(usize::MAX, |v| v.len())
        };
        if got != expected {
            errors.push(format!("{line} | got {got}"));
        }
        cases += 1;
    }
    assert_eq!(cases, 6);
    assert!(errors.is_empty(), "{errors:?}");
}
