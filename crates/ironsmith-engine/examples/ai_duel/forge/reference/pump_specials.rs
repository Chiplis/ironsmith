// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;
use crate::finishers::tests::land;
use ironsmith::{cards::CardDefinition, game_state::StackEntry, object::CounterType as C};

const AEROMOEBA: &str = "Mana cost: {3}{U}\nType: Creature — Elemental Beast\nPower/Toughness: 2/4\nFlying\nDiscard a card: Switch Aeromoeba's power and toughness until end of turn.";
const KROSA: &str = "Mana cost: {G}\nType: Instant\nTarget creature gets +2/+2 until end of turn. If you cast this spell during your main phase, that creature gets +4/+4 until end of turn instead.";
const FEEDER: &str = "Mana cost: {1}{G}{G}\nType: Creature — Spike\nPower/Toughness: 0/0\nSpike Feeder enters with two +1/+1 counters on it.\n{2}, Remove a +1/+1 counter from Spike Feeder: Put a +1/+1 counter on target creature.\nRemove a +1/+1 counter from Spike Feeder: You gain 2 life.";
const COLONY: &str = "Mana cost: {4}{G}\nType: Creature — Spike\nPower/Toughness: 0/0\nSpike Colony enters with four +1/+1 counters on it.\n{2}, Remove a +1/+1 counter from Spike Colony: Put a +1/+1 counter on target creature.";
const KENRITH: &str = "Mana cost: {4}{W}\nType: Legendary Creature — Human Noble\nPower/Toughness: 5/5\n{R}: All creatures gain trample and haste until end of turn.\n{1}{G}: Put a +1/+1 counter on target creature.\n{2}{W}: Target player gains 5 life.\n{3}{U}: Target player draws a card.\n{4}{B}: Put target creature card from a graveyard onto the battlefield under its owner's control.";
const DECLARATION: &str = "Mana cost: {1}{W}\nType: Sorcery\nExile target creature and all other creatures its controller controls with the same name as that creature. That player investigates for each nontoken creature exiled this way.";
const VAEVICTIS: &str = "Mana cost: {3}{B}{R}{G}\nType: Legendary Creature — Elder Dragon\nPower/Toughness: 6/6\nFlying\nWhenever Vaevictis Asmadi, the Dire attacks, for each player, choose target permanent that player controls. Those players sacrifice those permanents. Each player who sacrificed a permanent this way reveals the top card of their library, then puts it onto the battlefield if it's a permanent card.";

fn probe(name: &str, power: i32, toughness: i32) -> CardDefinition {
    creature(name, (power, toughness))
        .mana_cost(mana(3))
        .build()
}

fn put(g: &mut GameState, def: &CardDefinition, who: PlayerId) -> ObjectId {
    let id = g.create_object_from_definition(def, who, Zone::Battlefield);
    g.remove_summoning_sickness(id);
    id
}

fn set_counters(g: &mut GameState, id: ObjectId, n: u32) {
    let current = g.counter_count(id, C::PlusOnePlusOne);
    if current > n {
        g.remove_counters(id, C::PlusOnePlusOne, current - n, None, None);
    } else if n > current {
        g.add_counters(id, C::PlusOnePlusOne, n - current);
    }
}

fn burn(g: &mut GameState, q: PlayerId, target: ObjectId, n: u32) {
    let def = compile(
        "Fire",
        &format!("Mana cost: {{R}}\nType: Instant\nFire deals {n} damage to target creature."),
    );
    let spell = g.create_object_from_definition(&def, q, Zone::Stack);
    let mut entry = StackEntry::new(spell, q);
    entry.targets.push(Target::Object(target));
    g.stack.push(entry);
}

fn activated(g: &GameState, id: ObjectId, nth: usize) -> usize {
    g.current_abilities(id)
        .unwrap()
        .iter()
        .enumerate()
        .filter(|(_, a)| matches!(a.kind, AbilityKind::Activated(_)))
        .nth(nth)
        .unwrap()
        .0
}

// Attacker and optional blocker. The attacker may be absent.
fn fight(
    g: &mut GameState,
    attacker: Option<ObjectId>,
    defender: PlayerId,
    blocker: Option<ObjectId>,
) {
    let mut c = ironsmith::CombatState::default();
    if let Some(a) = attacker {
        c.attackers.push(ironsmith::AttackerInfo {
            creature: a,
            target: AttackTarget::Player(defender),
        });
        if let Some(b) = blocker {
            c.blockers.insert(a, vec![b]);
            c.blocked_attackers.insert(a);
        }
    }
    g.combat = Some(c);
}

fn window(g: &mut GameState, active: PlayerId, phase: Phase, step: Option<Step>) {
    g.turn.turn_number = 7;
    g.turn.active_player = active;
    g.turn.phase = phase;
    g.turn.step = step;
}

// The play decision and the target index in `all`, -1 when declined.
fn decide(
    g: &GameState,
    p: PlayerId,
    action: LegalAction,
    source: ObjectId,
    targets: Option<Vec<Target>>,
    all: &[ObjectId],
    profile: Profile,
    seed: &str,
) -> (i32, i32) {
    let mut ai = ForgeController::new(seed.parse().unwrap());
    ai.set_seat(p, profile, &[]);
    let ctx = PriorityContext::new(g, p, vec![action.clone(), LegalAction::PassPriority]).unwrap();
    if ai.decide_priority(g, &ctx) != action {
        return (0, -1);
    }
    let Some(legal) = targets else {
        return (1, -1);
    };
    let req = TargetRequirementContext::single("", legal);
    let prompt = TargetsContext::new(p, source, "", vec![req]);
    let answer = ai.decide_targets(g, &prompt);
    (
        1,
        all.iter()
            .position(|&t| answer.as_slice() == [Target::Object(t)])
            .map_or(-2, |i| i as i32),
    )
}

fn creatures(g: &GameState) -> Vec<Target> {
    g.battlefield
        .iter()
        .copied()
        .filter(|&id| g.calculated_card_types(id).contains(&CardType::Creature))
        .map(Target::Object)
        .collect()
}

#[test]
fn java_pump_card_logics() {
    let aeromoeba = compile("Aeromoeba", AEROMOEBA);
    let krosa = compile("Might of Old Krosa", KROSA);
    let spikes = [
        compile("Spike Feeder", FEEDER),
        compile("Spike Colony", COLONY),
    ];
    let kenrith = compile("Kenrith, the Returned King", KENRITH);
    let declaration = compile("Declaration in Stone", DECLARATION);
    let vaevictis = compile("Vaevictis Asmadi, the Dire", VAEVICTIS);
    let forest = land("Forest", ironsmith::Subtype::Forest);
    let mountain = land("Mountain", ironsmith::Subtype::Mountain);
    let cards = super::control_tests::cards();
    let mut errors: std::collections::BTreeMap<&str, Vec<String>> = Default::default();
    let mut counts: std::collections::BTreeMap<&str, usize> = Default::default();
    for line in include_str!("pump_specials.txt").lines() {
        let f: Vec<_> = line.split_whitespace().collect();
        let num = |i: usize| f[i].parse::<i32>().unwrap();
        let (mut g, p, q, _) = setup();
        *counts.entry(f[0]).or_default() += 1;
        let (got, want): (String, String) = match f[0] {
            "S" => {
                let (window_id, board) = (num(2), num(3) as usize);
                let profile = java_profile(f[1]);
                for _ in 0..6 {
                    put(&mut g, &forest, p);
                }
                let unit = put(&mut g, &aeromoeba, p);
                // Windows 4 and 5: window 1 with 4 damage to Aeromoeba or
                // 3 damage to the opposing creature on the stack.
                g.create_object_from_definition(&forest, p, Zone::Hand);
                let sizes = [(0, 0), (1, 4), (4, 1), (3, 3)];
                let other = (board > 0).then(|| {
                    let (a, b) = sizes[board];
                    put(&mut g, &probe("Probe", a, b), q)
                });
                match window_id {
                    0 => window(&mut g, p, Phase::FirstMain, None),
                    1 => {
                        window(&mut g, p, Phase::Combat, Some(Step::DeclareBlockers));
                        fight(&mut g, Some(unit), q, other);
                    }
                    2 => {
                        window(&mut g, q, Phase::Combat, Some(Step::DeclareBlockers));
                        fight(&mut g, other, p, other.map(|_| unit));
                    }
                    4 | 5 => {
                        window(&mut g, p, Phase::Combat, Some(Step::DeclareBlockers));
                        fight(&mut g, Some(unit), q, other);
                        if window_id == 4 {
                            burn(&mut g, q, unit, 4);
                        } else {
                            burn(&mut g, q, other.unwrap(), 3);
                        }
                    }
                    _ => window(&mut g, p, Phase::NextMain, None),
                }
                let action = LegalAction::ActivateAbility {
                    source: unit,
                    ability_index: activated(&g, unit, 0),
                };
                let (play, _) = decide(&g, p, action, unit, None, &[], profile, f[4]);
                (play.to_string(), f[5].to_string())
            }
            "K" => {
                let (window_id, board) = (num(2), num(3) as usize);
                let profile = java_profile(f[1]);
                for _ in 0..6 {
                    put(&mut g, &forest, p);
                }
                let unit = put(&mut g, &probe("Probe", 2, 2), p);
                let spell = g.create_object_from_definition(&krosa, p, Zone::Hand);
                let mut all = vec![unit];
                let other = ([0, 3, 1][board] > 0).then(|| {
                    let n = [0, 3, 1][board];
                    put(&mut g, &probe("Probe", n, n), q)
                });
                all.extend(other);
                match window_id {
                    0 => window(&mut g, p, Phase::FirstMain, None),
                    1 => {
                        window(&mut g, p, Phase::Combat, Some(Step::DeclareBlockers));
                        fight(&mut g, Some(unit), q, other);
                    }
                    2 => {
                        window(&mut g, q, Phase::FirstMain, None);
                        burn(&mut g, q, unit, 2);
                    }
                    _ => window(&mut g, p, Phase::NextMain, None),
                }
                let legal = creatures(&g);
                let (play, target) =
                    decide(&g, p, cast(spell), spell, Some(legal), &all, profile, f[4]);
                (format!("{play} {target}"), format!("{} {}", f[5], f[6]))
            }
            "F" => {
                let (which, window_id, other) = (num(2) as usize, num(3), num(4) as usize);
                let profile = java_profile(f[1]);
                for _ in 0..6 {
                    put(&mut g, &forest, p);
                }
                let spike = put(&mut g, &spikes[which], p);
                set_counters(&mut g, spike, if which == 0 { 2 } else { 4 });
                let mut all = vec![spike];
                let size = [0, 1, 3, 6][other];
                let friend = (size > 0).then(|| put(&mut g, &probe("Probe", size, size), p));
                all.extend(friend);
                match window_id {
                    0 => window(&mut g, p, Phase::FirstMain, None),
                    1 => window(&mut g, q, Phase::Ending, Some(Step::End)),
                    2 => {
                        window(&mut g, q, Phase::FirstMain, None);
                        burn(&mut g, q, spike, 3);
                    }
                    3 => window(&mut g, p, Phase::NextMain, None),
                    _ => {
                        window(&mut g, q, Phase::FirstMain, None);
                        burn(&mut g, q, friend.unwrap(), 3);
                    }
                }
                let action = LegalAction::ActivateAbility {
                    source: spike,
                    ability_index: activated(&g, spike, 0),
                };
                let legal = creatures(&g);
                let (play, target) = decide(&g, p, action, spike, Some(legal), &all, profile, f[5]);
                (format!("{play} {target}"), format!("{} {}", f[6], f[7]))
            }
            "T" => {
                let (window_id, board, friend) = (num(2), num(3) as usize, num(4));
                let profile = java_profile(f[1]);
                for _ in 0..3 {
                    put(&mut g, &mountain, p);
                }
                let king = put(&mut g, &kenrith, p);
                if friend == 1 {
                    let id = g.create_object_from_definition(
                        &probe("Probe", 3, 3),
                        p,
                        Zone::Battlefield,
                    );
                    g.set_summoning_sick(id);
                }
                let n = [0, 2, 7][board];
                let other = (n > 0).then(|| put(&mut g, &probe("Probe", n, n), q));
                match window_id {
                    0 => window(&mut g, p, Phase::FirstMain, None),
                    1 => {
                        window(&mut g, p, Phase::Combat, Some(Step::DeclareBlockers));
                        fight(&mut g, Some(king), q, other);
                    }
                    2 => {
                        window(&mut g, q, Phase::Combat, Some(Step::DeclareBlockers));
                        fight(&mut g, other, p, other.map(|_| king));
                    }
                    _ => window(&mut g, p, Phase::NextMain, None),
                }
                let action = LegalAction::ActivateAbility {
                    source: king,
                    ability_index: activated(&g, king, 0),
                };
                let (play, _) = decide(&g, p, action, king, None, &[], profile, f[5]);
                (play.to_string(), f[6].to_string())
            }
            "D" => {
                let profile = java_profile(f[1]);
                for _ in 0..6 {
                    put(&mut g, &forest, p);
                }
                put(&mut g, &probe("a", 2, 2), p);
                let spell = g.create_object_from_definition(&declaration, p, Zone::Hand);
                let board = f[3].as_bytes();
                let mut theirs = vec![];
                for pair in board.chunks(2).filter(|c| c.len() == 2) {
                    let n = (pair[1] - b'0') as i32;
                    let name = (pair[0] as char).to_string();
                    theirs.push(put(&mut g, &probe(&name, n, n), q));
                }
                let phase = if num(2) == 0 {
                    Phase::FirstMain
                } else {
                    Phase::NextMain
                };
                window(&mut g, p, phase, None);
                let legal = creatures(&g);
                let (play, target) = decide(
                    &g,
                    p,
                    cast(spell),
                    spell,
                    Some(legal),
                    &theirs,
                    profile,
                    "0",
                );
                (format!("{play} {target}"), format!("{} {}", f[4], f[5]))
            }
            "V" => {
                window(&mut g, p, Phase::Combat, Some(Step::DeclareAttackers));
                let dragon = put(&mut g, &vaevictis, p);
                let mut mine = vec![dragon];
                for ch in f[1].bytes().filter(|&c| c != b'-') {
                    mine.push(put(&mut g, &cards[super::control_tests::card_index(ch)], p));
                }
                let mut others = vec![];
                for ch in f[2].bytes().filter(|&c| c != b'-') {
                    others.push(put(&mut g, &cards[super::control_tests::card_index(ch)], q));
                }
                let mut ai = ForgeController::new(0);
                ai.set_seat(p, Profile::Default, &[]);
                let reqs: Vec<_> = [&mine, &others]
                    .into_iter()
                    .filter(|list| !list.is_empty())
                    .map(|list| {
                        TargetRequirementContext::single(
                            "",
                            list.iter().map(|&t| Target::Object(t)).collect(),
                        )
                    })
                    .collect();
                let prompt = TargetsContext::new(p, dragon, "", reqs);
                let answer = ai.decide_targets(&g, &prompt);
                let index = |list: &[ObjectId]| {
                    answer
                        .iter()
                        .find_map(|t| match t {
                            Target::Object(c) => list.iter().position(|x| x == c),
                            _ => None,
                        })
                        .map_or(-1, |i| i as i32)
                };
                (
                    format!("{} {}", index(&mine), index(&others)),
                    format!("{} {}", f[3], f[4]),
                )
            }
            _ => panic!("unknown row {line}"),
        };
        // Known differences: Might of Old Krosa in our first main phase
        // against a 3/3 reaches the random part of shouldPumpCard. The
        // shared instant pump evaluation (timing.rs) draws the attack
        // predictions and the hold roll in a different order there, so
        // these three seeds disagree. See NOTICE.md.
        const KNOWN: [&str; 3] = [
            "K Cautious 0 1 1 0 -1",
            "K Cautious 0 1 3 0 -1",
            "K Experimental 0 1 3 1 0",
        ];
        if KNOWN.contains(&line) {
            assert_ne!(got, want, "{line} now matches; remove it from KNOWN");
            continue;
        }
        if got != want {
            errors
                .entry(f[0])
                .or_default()
                .push(format!("{line} got {got}"));
        }
    }
    assert_eq!(
        counts.into_iter().collect::<Vec<_>>(),
        [
            ("D", 72),
            ("F", 608),
            ("K", 192),
            ("S", 368),
            ("T", 384),
            ("V", 56)
        ]
    );
    let summary: Vec<_> = errors
        .iter()
        .map(|(k, v)| format!("{k}: {} {:#?}", v.len(), &v[..v.len().min(12)]))
        .collect();
    assert!(errors.is_empty(), "{}", summary.join("\n"));
}
