// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;
use crate::finishers::tests::land;
use ironsmith::{game_state::StackEntry, object::CounterType as C};

const HYDRA: &str = "Mana cost: {2}{G}{G}\nType: Creature — Hydra\nPower/Toughness: 4/3\nWhen Bristling Hydra enters, you get {E}{E}{E} (three energy counters).\nPay {E}{E}{E}: Put a +1/+1 counter on Bristling Hydra. It gains hexproof until end of turn.";
const CUB: &str = "Mana cost: {1}{G}\nType: Creature — Cat\nPower/Toughness: 2/2\nWhenever Longtusk Cub deals combat damage to a player, you get {E}{E} (two energy counters).\nPay {E}{E}: Put a +1/+1 counter on Longtusk Cub.";
const VETERAN: &str = "Mana cost: {1}{W}\nType: Creature — Human Knight\nPower/Toughness: 1/2\n{W}, {T}: Put a +1/+1 counter on target creature with a +1/+1 counter on it.\n{4}{W}{W}, {T}: Put a +1/+1 counter on target creature.";
// The compiler does not read "Reveal Tetzimoc, Primal Death from your
// hand", so the reference uses the equivalent self reference.
const TETZIMOC: &str = "Mana cost: {4}{B}{B}\nType: Legendary Creature — Elder Dinosaur\nPower/Toughness: 6/6\nDeathtouch\n{B}, Reveal this card from your hand: Put a prey counter on target creature. Activate only during your turn.\nWhen this creature enters, destroy each creature your opponents control with a prey counter on it.";
const TROLL: &str = "Mana cost: {3}{G}\nType: Creature — Troll Mutant\nPower/Toughness: 0/0\nGraft 2 (This creature enters with two +1/+1 counters on it. Whenever another creature enters, you may move a +1/+1 counter from this creature onto it.)\n{1}{G}: Regenerate target creature with a +1/+1 counter on it.";
const INITIATE: &str = "Mana cost: {G}\nType: Creature — Human Mutant\nPower/Toughness: 0/0\nGraft 1 (This creature enters with a +1/+1 counter on it. Whenever another creature enters, you may move a +1/+1 counter from this creature onto it.)";

fn probe(n: i32) -> ironsmith::cards::CardDefinition {
    creature("Probe", (n, n)).mana_cost(mana(3)).build()
}

fn put(g: &mut GameState, def: &ironsmith::cards::CardDefinition, who: PlayerId) -> ObjectId {
    let id = g.create_object_from_definition(def, who, Zone::Battlefield);
    g.remove_summoning_sickness(id);
    id
}

fn set_counters(g: &mut GameState, id: ObjectId, k: C, n: u32) {
    let current = g.counter_count(id, k);
    if current > n {
        g.remove_counters(id, k, current - n, None, None);
    } else if n > current {
        g.add_counters(id, k, n - current);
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
    all: &[ObjectId],
) -> i32 {
    let ctx = PriorityContext::new(g, p, vec![action.clone(), LegalAction::PassPriority]).unwrap();
    if ai.decide_priority(g, &ctx) != action {
        return -1;
    }
    let req = TargetRequirementContext::single("", legal);
    let prompt = TargetsContext::new(p, source, "", vec![req]);
    let answer = ai.decide_targets(g, &prompt);
    all.iter()
        .position(|&t| answer.as_slice() == [Target::Object(t)])
        .map_or(-2, |i| i as i32)
}

fn creatures(g: &GameState, test: impl Fn(ObjectId) -> bool) -> Vec<Target> {
    g.battlefield
        .iter()
        .copied()
        .filter(|&id| g.calculated_card_types(id).contains(&CardType::Creature) && test(id))
        .map(Target::Object)
        .collect()
}

#[test]
fn java_counters_put_logics() {
    let units = [
        compile("Bristling Hydra", HYDRA),
        compile("Longtusk Cub", CUB),
    ];
    let veteran = compile("Tempered Veteran", VETERAN);
    let tetzimoc = compile("Tetzimoc, Primal Death", TETZIMOC);
    let grafts = [
        compile("Sporeback Troll", TROLL),
        compile("Simic Initiate", INITIATE),
    ];
    let plains = land("Plains", ironsmith::Subtype::Plains);
    let swamp = land("Swamp", ironsmith::Subtype::Swamp);
    let mut errors: std::collections::BTreeMap<&str, Vec<String>> = Default::default();
    let mut counts: std::collections::BTreeMap<&str, usize> = Default::default();
    for line in include_str!("counters_put.txt").lines() {
        let f: Vec<_> = line.split_whitespace().collect();
        let profile = java_profile(f[1]);
        let num = |i: usize| f[i].parse::<i32>().unwrap();
        let (mut g, p, q, _) = setup();
        g.turn.turn_number = 7;
        *counts.entry(f[0]).or_default() += 1;
        let (got, want) = match f[0] {
            "E" => {
                let (which, window, size, energy) = (num(2), num(3), num(4), num(5));
                let unit = put(&mut g, &units[which as usize], p);
                let other = put(&mut g, &probe(size), q);
                let own = window < 3 || window == 4;
                g.turn.active_player = if own { p } else { q };
                (g.turn.phase, g.turn.step) = match window {
                    0 | 6 | 7 => (Phase::FirstMain, None),
                    1..=3 => (Phase::Combat, Some(Step::DeclareBlockers)),
                    4 => (Phase::NextMain, None),
                    _ => (Phase::Ending, Some(Step::End)),
                };
                if (1..=3).contains(&window) {
                    let (attacker, defender) = if own { (unit, q) } else { (other, p) };
                    let mut combat = ironsmith::CombatState::default();
                    combat.attackers.push(ironsmith::AttackerInfo {
                        creature: attacker,
                        target: AttackTarget::Player(defender),
                    });
                    if window >= 2 {
                        combat
                            .blockers
                            .insert(attacker, vec![if own { other } else { unit }]);
                        combat.blocked_attackers.insert(attacker);
                    }
                    g.combat = Some(combat);
                }
                if window >= 6 {
                    burn(&mut g, q, unit, window as u32 - 3);
                }
                g.players[p.index()].energy_counters = energy as u32;
                let action = LegalAction::ActivateAbility {
                    source: unit,
                    ability_index: activated(&g, unit, 0),
                };
                let ctx =
                    PriorityContext::new(&g, p, vec![action.clone(), LegalAction::PassPriority])
                        .unwrap();
                let mut memory = Memory::new(f[6].parse().unwrap());
                memory.profile = profile;
                let choice = priority(&g, &ctx, || 0, &mut memory, &[]);
                (i32::from(choice == Some(action)), num(7))
            }
            "M" => {
                let (window, board) = (num(2), f[3]);
                let id = g.create_object_from_definition(&tetzimoc, p, Zone::Hand);
                put(&mut g, &swamp, p);
                let mut theirs = vec![];
                for k in board.bytes().filter(|&k| k != b'-') {
                    if k == b'p' {
                        let last = *theirs.last().unwrap();
                        set_counters(&mut g, last, C::Prey, 1);
                    } else {
                        theirs.push(put(&mut g, &probe((k - b'0') as i32), q));
                    }
                }
                g.turn.active_player = if window == 3 { q } else { p };
                (g.turn.phase, g.turn.step) = match window {
                    0 => (Phase::FirstMain, None),
                    1 => (Phase::NextMain, None),
                    _ => (Phase::Ending, Some(Step::End)),
                };
                let action = LegalAction::ActivateAbility {
                    source: id,
                    ability_index: activated(&g, id, 0),
                };
                // "Activate only during your turn" is an engine restriction.
                let offered = ironsmith::decision::compute_legal_actions(&g, p)
                    .is_ok_and(|actions| actions.contains(&action));
                let mut ai = controller(f[4], profile, p);
                let legal = creatures(&g, |_| true);
                let got = if offered {
                    decide(&mut ai, &g, p, action, id, legal, &theirs)
                } else {
                    -1
                };
                (got, num(5))
            }
            "V" => {
                let (ability, window, counters) = (num(2), num(3), num(4));
                let vet = put(&mut g, &veteran, p);
                let mine = [vet, put(&mut g, &probe(2), p), put(&mut g, &probe(4), p)];
                for (i, &id) in mine.iter().enumerate() {
                    if counters >> i & 1 != 0 {
                        set_counters(&mut g, id, C::PlusOnePlusOne, 1);
                    }
                }
                put(&mut g, &probe(3), q);
                for _ in 0..6 {
                    put(&mut g, &plains, p);
                }
                g.turn.active_player = if window >= 2 { q } else { p };
                (g.turn.phase, g.turn.step) = match window {
                    0 | 3 => (Phase::FirstMain, None),
                    1 => (Phase::NextMain, None),
                    _ => (Phase::Ending, Some(Step::End)),
                };
                if window == 3 {
                    burn(&mut g, q, mine[1], 2);
                }
                let action = LegalAction::ActivateAbility {
                    source: vet,
                    ability_index: activated(&g, vet, ability as usize),
                };
                let mut ai = controller(f[5], profile, p);
                let legal = creatures(&g, |id| {
                    ability == 1 || g.counter_count(id, C::PlusOnePlusOne) > 0
                });
                let got = decide(&mut ai, &g, p, action, vet, legal, &mine);
                (got, if num(6) == 1 { num(7) } else { -1 })
            }
            "G" => {
                let (which, counters, entering) = (num(2), num(3), num(4));
                g.turn.active_player = p;
                let host = put(&mut g, &grafts[which as usize], p);
                set_counters(&mut g, host, C::PlusOnePlusOne, counters as u32);
                let size = [1, 3, 2][entering as usize];
                put(&mut g, &probe(size), if entering == 2 { q } else { p });
                let mut memory = Memory::new(f[5].parse().unwrap());
                memory.profile = profile;
                let answer = boolean(&g, &BooleanContext::new(p, Some(host), ""), &mut memory);
                (i32::from(answer), num(6))
            }
            other => panic!("unknown section {other}"),
        };
        if got != want {
            errors
                .entry(f[0])
                .or_default()
                .push(format!("{line} got {got}"));
        }
    }
    assert_eq!(
        counts.into_iter().collect::<Vec<_>>(),
        [("E", 2816), ("G", 288), ("M", 448), ("V", 1024)]
    );
    let summary: Vec<_> = errors
        .iter()
        .map(|(k, v)| format!("{k}: {} {:?}", v.len(), &v[..v.len().min(12)]))
        .collect();
    assert!(errors.is_empty(), "{summary:#?}");
}
