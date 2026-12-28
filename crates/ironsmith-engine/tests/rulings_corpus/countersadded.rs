//! Distinguish one trigger per counter, per recipient, or per placement.
//! Put counters through the actual event pipeline, including during entry.
use super::*;
use CounterType::{Charge, MinusOneMinusOne as M, Oil, PlusOnePlusOne as P};
use Zone::Battlefield as BF;
use ironsmith::{
    Ability, AbilityKind, ChooseSpec, DecisionMaker, Effect, ObjectFilter, StackEntry,
    StaticAbility, Supertype, Target, TriggerQueue, Until,
    continuous::{ContinuousEffect, EffectTarget, Modification},
    decision::SelectFirstDecisionMaker as First,
    decisions::context::{NumberContext, SelectOptionsContext},
    game_loop::{
        put_triggers_on_stack_with_dm, resolve_stack_entry_with, try_drain_pending_trigger_events,
    },
};

fn unit(p: i32, t: i32, n: u32, k: CounterType) -> CardDefinition {
    let mut b = CardDefinitionBuilder::new(CardId::new(), "Recipient")
        .card_types(vec![CardType::Creature])
        .power_toughness(PowerToughness::fixed(p, t));
    if n > 0 {
        b = b.with_ability(Ability::static_ability(
            StaticAbility::enters_with_counters(k, n),
        ));
    }
    b.build()
}
fn named(name: &str) -> CardDefinition {
    subject(&json!({"route":name.to_lowercase().replace(' ',"-"),"faces":[name]})).remove(0)
}
fn enter(g: &mut GameState, d: &CardDefinition) -> ObjectId {
    let x = g.create_object_from_definition(d, A, Zone::Hand);
    let sid = g.object(x).unwrap().stable_id;
    let step = g
        .move_object_with_etb_processing_with_dm(x, BF, &mut First)
        .unwrap();
    assert!(!step.pending && step.programs.is_empty());
    let id = g.find_object_by_stable_id(sid).unwrap();
    assert!(g.battlefield.contains(&id));
    id
}
// Resolve permanent spells normally so the engine has a completed entry
// snapshot to evaluate as it checks the trigger and its intervening condition.
fn resolve_creature(g: &mut GameState, d: &CardDefinition) -> ObjectId {
    let s = g.create_object_from_definition(d, A, Zone::Stack);
    let key = g.object(s).unwrap().stable_id;
    g.push_to_stack(StackEntry::new(s, A));
    done(g);
    let x = g.find_object_by_stable_id(key).unwrap();
    assert!(g.battlefield.contains(&x));
    x
}
fn queue(g: &mut GameState) -> TriggerQueue {
    let mut q = TriggerQueue::new();
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    q
}
fn count(g: &mut GameState, s: ObjectId, n: usize) {
    let q = queue(g);
    assert_eq!(
        q.entries.iter().filter(|e| e.source == s).count(),
        n,
        "counter trigger count"
    );
}
fn stack(g: &mut GameState, s: ObjectId, n: usize) {
    let mut q = queue(g);
    q.entries.retain(|e| e.source == s);
    assert_eq!(q.entries.len(), n);
    put_triggers_on_stack_with_dm(g, &mut q, &mut First).unwrap();
    assert_eq!(g.stack.len(), n);
}
fn done(g: &mut GameState) {
    resolve_stack_entry_with(g, &mut First)
        .unwrap()
        .expect_complete();
}
fn act(g: &mut GameState, x: ObjectId, trigger: bool, ids: &[ObjectId]) {
    let (i, eff) = g
        .current_abilities(x)
        .unwrap()
        .into_iter()
        .enumerate()
        .find_map(|(i, a)| match a.kind {
            AbilityKind::Triggered(a) if trigger => Some((i, a.effects)),
            AbilityKind::Activated(a) if !trigger => Some((i, a.effects)),
            _ => None,
        })
        .unwrap();
    let e = StackEntry::ability(x, A, eff)
        .with_ability_index(i)
        .with_targets(ids.iter().copied().map(Target::Object).collect());
    g.push_to_stack(e);
}
fn place(g: &mut GameState, t: ChooseSpec, k: CounterType, n: i32) {
    let s = g.new_object_id();
    g.push_to_stack(StackEntry::ability(
        s,
        A,
        vec![Effect::put_counters(k, n, t)],
    ));
}
fn add(g: &mut GameState, x: ObjectId, k: CounterType, n: i32) {
    place(g, ChooseSpec::SpecificObject(x), k, n);
    done(g);
}
fn pump(g: &mut GameState, x: ObjectId, power: i32, toughness: i32) {
    let s = g.new_object_id();
    g.effect_store.continuous_effects.add_effect(
        ContinuousEffect::new(
            s,
            A,
            EffectTarget::Specific(x),
            Modification::ModifyPowerToughness { power, toughness },
        )
        .until(Until::EndOfTurn),
    );
    g.refresh_continuous_state().unwrap();
}
fn entrance(c: &Case) {
    for etb in [false, true] {
        let mut g = game();
        g.create_object_from_definition(&unit(2, 2, 0, P), B, BF);
        if etb {
            g.create_object_from_definition(&named("Master Biomancer"), A, BF);
        }
        let s = enter(&mut g, &c.def);
        assert_eq!(
            g.counter_count(s, P),
            if etb {
                if c.id == 43786 { 3 } else { 2 }
            } else {
                0
            }
        );
        if !etb {
            count(&mut g, s, 0);
            add(&mut g, s, P, 2);
        }
        let n = match c.id {
            7219 | 7220 | 22994 | 22995 => 2,
            43786 => 0,
            24994 if !etb => 0,
            _ => 1,
        };
        count(&mut g, s, n);
        if c.id == 43786 {
            assert_eq!(g.counter_count(s, P), 3);
        }
    }
}
fn watch(c: &Case) {
    for etb in [true, false] {
        let mut g = game();
        let s = if c.id == 31307 {
            enter(&mut g, &c.def)
        } else {
            g.create_object_from_definition(
                &c.def,
                A,
                if c.id == 43699 { Zone::Graveyard } else { BF },
            )
        };
        queue(&mut g);
        if c.id == 6361 {
            let id = enter(&mut g, &named("Jace Beleren"));
            assert_eq!(g.counter_count(id, CounterType::Loyalty), 3);
            stack(&mut g, s, 1);
            done(&mut g);
            assert_eq!(g.counter_count(s, P), 3);
            add(&mut g, id, CounterType::Loyalty, 2);
            stack(&mut g, s, 1);
            done(&mut g);
            assert_eq!(g.counter_count(s, P), 5);
            continue;
        }
        let k = if matches!(c.id, 24512 | 24513) { M } else { P };
        let d = unit(4, 5, if etb { 2 } else { 0 }, k);
        let x = if c.id == 31307 {
            resolve_creature(&mut g, &d)
        } else {
            enter(&mut g, &d)
        };
        if !etb {
            count(&mut g, s, 0);
            add(&mut g, x, k, 2);
        }
        assert_eq!(g.counter_count(x, k), 2);
        let source = if c.id == 14870 { x } else { s };
        let n = if k == M { 2 } else { 1 };
        if c.id == 31307 {
            let mut q = queue(&mut g);
            q.entries.retain(|e| e.source == s);
            put_triggers_on_stack_with_dm(&mut g, &mut q, &mut First).unwrap();
            assert_eq!(
                g.stack.len(),
                1,
                "Hollowmurk Siege has a once-per-turn limit"
            );
        } else {
            count(&mut g, source, n);
        }
        if c.id == 8054 {
            // A later copy must consult the turn, not its own lifetime.
            let second = g.create_object_from_definition(&c.def, A, BF);
            add(&mut g, x, P, 1);
            count(&mut g, second, 0);
            let y = creature(&mut g, "New", 1, 1);
            add(&mut g, y, P, 1);
            count(&mut g, second, 1);
        }
    }
}
fn multiple(c: &Case) {
    let mut g = game();
    let s = g.create_object_from_definition(&c.def, A, BF);
    let xs = [0, 1, 2].map(|_| creature(&mut g, "Team", 4, 6));
    let k = if matches!(c.id, 29826 | 46188) { M } else { P };
    place(
        &mut g,
        ChooseSpec::All(ObjectFilter::creature().in_zone(BF)),
        k,
        2,
    );
    done(&mut g);
    for x in xs {
        assert_eq!(g.counter_count(x, k), 2);
    }
    // Hapatra and Obelisk Spider see themselves. Scalelord excludes itself.
    count(&mut g, s, if k == M { 4 } else { 3 });
}
fn stacking(c: &Case) {
    for n in [1, 2, 3] {
        let mut g = game();
        let s = g.create_object_from_definition(&c.def, A, BF);
        let mut expected = n;
        match c.id {
            3733 | 41187 => {
                pump(&mut g, s, n as i32, n as i32);
                expected = if c.id == 3733 {
                    g.current_toughness(s)
                } else {
                    g.current_power(s)
                }
                .unwrap() as u32;
            }
            5233 | 6051 => {
                for _ in 1..n {
                    g.create_object_from_definition(&c.def, A, BF);
                }
            }
            _ => {
                for _ in 0..n {
                    act(&mut g, s, matches!(c.id, 8145 | 8146), &[]);
                    done(&mut g);
                }
            }
        }
        let mut d = unit(2, 5, 2, P);
        d.card.supertypes = vec![Supertype::Legendary].into();
        let x = enter(&mut g, &d);
        assert_eq!(g.counter_count(x, P), 2 + expected, "entry, n={n}");
        if matches!(c.id, 6051 | 8145 | 8146 | 49833 | 49835) {
            add(&mut g, x, P, 2);
            assert_eq!(g.counter_count(x, P), 4 + 2 * expected);
            add(&mut g, x, Charge, 2);
            assert_eq!(
                g.counter_count(x, Charge),
                if matches!(c.id, 8145 | 8146) {
                    2 + n
                } else {
                    2
                }
            );
        }
    }
}
struct Take {
    zero: bool,
    asked: usize,
}
impl DecisionMaker for Take {
    fn decide_number(&mut self, _: &GameState, c: &NumberContext) -> u32 {
        assert_eq!(c.min, 0);
        self.asked += 1;
        if self.zero { 0 } else { c.max }
    }
    fn decide_options(&mut self, g: &GameState, c: &SelectOptionsContext) -> Vec<usize> {
        First.decide_options(g, c)
    }
}
fn moves(c: &Case) {
    for zero in [true, false] {
        let mut g = game();
        let x = creature(&mut g, "First", 2, 2);
        let y = if c.id <= 900 {
            g.create_object_from_definition(&named("Sol Ring"), A, BF)
        } else {
            creature(&mut g, "Second", 2, 2)
        };
        let other = g.create_object_from_definition(&unit(2, 3, 0, P), B, BF);
        for id in [x, other] {
            g.add_counters(id, P, 3).unwrap();
        }
        let s = g.create_object_from_definition(&c.def, A, BF);
        let target = match c.id {
            60118 => other,
            898..=900 => s,
            _ => creature(&mut g, "Target", 2, 2),
        };
        let ts = if s == target { vec![] } else { vec![target] };
        act(&mut g, s, true, &ts);
        // A second donor acquires counters after announcement.
        g.add_counters(y, P, 2).unwrap();
        let mut dm = Take { zero, asked: 0 };
        resolve_stack_entry_with(&mut g, &mut dm)
            .unwrap()
            .expect_complete();
        assert_eq!(
            dm.asked, 2,
            "choose amounts per donor, never from target itself"
        );
        assert_eq!(g.counter_count(x, P), if zero { 3 } else { 0 });
        assert_eq!(g.counter_count(y, P), if zero { 2 } else { 0 });
        assert_eq!(
            g.counter_count(target, P),
            if zero { 0 } else { 5 } + if target == other { 3 } else { 0 }
        );
        if target != s {
            assert_eq!(g.counter_count(target, CounterType::Hexproof), 1);
        }
    }
}
fn twice(c: &Case) {
    let mut g = game();
    let s = g.create_object_from_definition(&c.def, A, BF);
    let xs = match c.id {
        60585 => vec![s],
        16157 => vec![
            creature(&mut g, "First", 1, 1),
            creature(&mut g, "Second", 1, 1),
        ],
        _ => vec![creature(&mut g, "First", 1, 1)],
    };
    for &x in &xs {
        g.add_counters(x, P, 3).unwrap();
        g.add_counters(x, Charge, 1).unwrap();
    }
    act(
        &mut g,
        s,
        c.id == 16157,
        if c.id == 60585 { &[] } else { &xs },
    );
    done(&mut g);
    for x in xs {
        assert_eq!(g.counter_count(x, P), 6);
        assert_eq!(
            g.counter_count(x, Charge),
            if c.id == 60585 { 1 } else { 2 }
        );
    }
}
fn threshold(c: &Case) {
    for yes in [true, false] {
        for anthem in [true, false] {
            let mut g = game();
            let s = g.create_object_from_definition(&c.def, A, BF);
            let (p, t, k) = match c.id {
                23172 | 64826 => {
                    if anthem {
                        g.create_object_from_definition(&named("Spidersilk Armor"), A, BF);
                    }
                    let diff = i32::from(yes) - i32::from(anthem);
                    (
                        2,
                        if c.id == 23172 {
                            2 + diff
                        } else {
                            2 + diff - 1
                        },
                        1,
                    )
                }
                58263 => (1, 1, if yes { 2 } else { 1 }),
                58269 => {
                    if yes {
                        (1, 3, 0)
                    } else {
                        (2, 2, 0)
                    }
                }
                48375 | 48378 => (1, 1, u32::from(yes)),
                _ => {
                    let threshold = match c.id {
                        25962 | 37598 | 47405 => 4,
                        74877 => 5,
                        _ => 2,
                    };
                    let final_power = match threshold {
                        2 => {
                            if yes {
                                2
                            } else {
                                3
                            }
                        }
                        _ => {
                            if yes {
                                threshold
                            } else {
                                threshold - 1
                            }
                        }
                    };
                    if anthem {
                        g.create_object_from_definition(&named("Glorious Anthem"), A, BF);
                    }
                    (final_power - 1 - i32::from(anthem), 3, 1)
                }
            };
            let d = unit(p, t, k, P);
            let x = if matches!(c.id, 48375 | 48378 | 58263 | 58269 | 64826) {
                resolve_creature(&mut g, &d)
            } else {
                enter(&mut g, &d)
            };
            assert_eq!(g.counter_count(x, P), k);
            if c.id == 64826 {
                assert_eq!(g.current_power(x) == g.current_toughness(x), yes);
            }
            stack(&mut g, s, usize::from(yes));
            let (dp, dt) = match c.id {
                58269 => (2, -2),
                23172 => (2, 0),
                64826 => (1, 0),
                25962 | 37598 | 47405 | 74877 | 48375 | 48378 | 58263 => {
                    (if yes { -1 } else { 1 }, 0)
                }
                _ => (if yes { 1 } else { -1 }, 0),
            };
            pump(&mut g, x, dp, dt);
            count(&mut g, s, 0);
            if yes {
                assert_eq!(g.stack.len(), 1);
                if matches!(
                    c.id,
                    37598 | 48375 | 48378 | 58269 | 57795 | 75596 | 47405 | 25962 | 20778
                ) {
                    g.create_object_from_definition(&unit(1, 1, 0, P), A, Zone::Library);
                    done(&mut g);
                    match c.id {
                        37598 | 58269 => assert_eq!(g.counter_count(s, P), 1),
                        48375 | 48378 => assert_eq!(g.counter_count(s, P), 0),
                        57795 => assert_eq!(g.counter_count(x, P), k + 2),
                        75596 => assert_eq!(g.player(B).unwrap().life, 19),
                        _ => assert_eq!(g.player(A).unwrap().hand.len(), 1),
                    }
                }
            }
        }
    }
}
fn intervening(c: &Case) {
    for branch in 0..3 {
        let mut g = game();
        let opp = g.create_object_from_definition(&unit(3, 4, 0, P), B, BF);
        if c.id == 24995 {
            let x = creature(&mut g, "Support", 2, 2);
            if branch != 0 {
                g.add_counters(x, P, 1).unwrap();
            }
            let s = enter(&mut g, &c.def);
            stack(&mut g, s, usize::from(branch != 0));
            if branch == 0 {
                add(&mut g, x, P, 1);
                count(&mut g, s, 0);
            } else {
                if branch == 1 {
                    g.remove_counters(x, P, 1, None, None).unwrap();
                }
                done(&mut g);
                assert_eq!(g.current_power(opp), Some(if branch == 2 { 2 } else { 3 }));
            }
            continue;
        }
        let s = g.create_object_from_definition(&c.def, A, BF);
        if c.id == 59058 {
            let b = g.create_object_from_definition(&c.def, A, BF);
            let x = resolve_creature(&mut g, &unit(1, 1, 0, P));
            let mut q = queue(&mut g);
            for y in [s, b] {
                assert_eq!(q.entries.iter().filter(|t| t.source == y).count(), 1);
            }
            put_triggers_on_stack_with_dm(&mut g, &mut q, &mut First).unwrap();
            for _ in 0..2 {
                done(&mut g);
                assert_eq!(g.counter_count(x, P), 2);
            }
            continue;
        }
        let x = enter(
            &mut g,
            &unit(2, 2, u32::from(c.id == 32190 && branch != 0), Oil),
        );
        if c.id == 32190 {
            stack(&mut g, s, usize::from(branch != 0));
            if branch == 0 {
                add(&mut g, x, Oil, 1);
                count(&mut g, s, 0);
            } else {
                if branch == 1 {
                    g.remove_counters(x, Oil, 1, None, None).unwrap();
                }
                done(&mut g);
                assert_eq!(g.counter_count(x, Oil), if branch == 1 { 0 } else { 2 });
            }
            continue;
        }
        assert_eq!(g.counter_count(x, P), 0);
        stack(&mut g, s, 1);
        if branch == 1 {
            g.move_object_by_effect(x, Zone::Exile).unwrap();
        }
        if branch == 2 {
            g.move_object_by_effect(s, Zone::Exile).unwrap();
        }
        done(&mut g);
        if branch != 1 {
            assert_eq!(g.counter_count(x, P), 1);
        }
        if c.id == 35591 && branch != 2 {
            assert_eq!(g.counter_count(s, P), 1);
        }
    }
}
fn boundary(c: &Case) {
    let mut g = game();
    let s = g.create_object_from_definition(&c.def, A, BF);
    if c.id == 42053 {
        for (n, expected) in [(10, 0), (4, 1), (1, 0)] {
            add(&mut g, s, CounterType::Hour, n);
            count(&mut g, s, expected);
        }
    } else {
        let k = CounterType::Dream;
        let n = g.counter_count(s, k);
        if n > 0 {
            g.remove_counters(s, k, n, None, None).unwrap();
        }
        for (n, total) in [(5, 5), (4, 7), (1, 7)] {
            add(&mut g, s, k, n);
            // CR 704.5r checks the cap as a state-based action. The
            // low-level stack resolver does not advance to this checkpoint.
            let excess = g.counter_count(s, k) > total;
            assert_eq!(ironsmith::apply_state_based_actions(&mut g).unwrap(), excess);
            assert_eq!(g.counter_count(s, k), total);
        }
    }
}
fn wombat(c: &Case) {
    let mut g = game();
    let s = g.create_object_from_definition(&c.def, A, BF);
    let x = creature(&mut g, "Receiver", 2, 2);
    place(&mut g, ChooseSpec::SpecificObject(x), P, 2);
    if c.id == 14867 {
        g.move_object_by_effect(s, Zone::Exile).unwrap();
    }
    done(&mut g);
    let n = usize::from(c.id != 14867);
    stack(&mut g, x, n);
    if n == 1 {
        g.move_object_by_effect(s, Zone::Exile).unwrap();
        done(&mut g);
    }
    assert_eq!(g.counter_count(x, P), 2 + n as u32);
    if c.id == 14866 {
        g.create_object_from_definition(&c.def, A, BF);
        add(&mut g, x, P, 2);
        stack(&mut g, x, 1);
        done(&mut g);
        assert_eq!(g.counter_count(x, P), 6);
    }
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "entrance" => entrance(c),
        "watch" => watch(c),
        "multiple" => multiple(c),
        "stacking" => stacking(c),
        "move" => moves(c),
        "twice" => twice(c),
        "threshold" => threshold(c),
        "intervening" => intervening(c),
        "boundary" => boundary(c),
        "wombat" => wombat(c),
        _ => panic!("unknown scenario"),
    }
}
