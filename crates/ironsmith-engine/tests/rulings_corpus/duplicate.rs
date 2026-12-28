//! Compare current characteristics at each rules checkpoint.
use super::*;
use ironsmith::{
    Ability, AbilityKind, AttackTarget, AttackerDeclaration, CombatState, DecisionMaker,
    LegalAction, ManaSymbol, StackEntry, StaticAbility, Step, Subtype, Target, TriggerQueue, Until,
    apply_attacker_declarations,
    continuous::{ContinuousEffect, EffectTarget, Modification, PtSublayer},
    decision::SelectFirstDecisionMaker,
    decisions::context::{BooleanContext, SelectOptionsContext, TargetsContext},
    game_loop::{
        build_target_assignments, extract_target_requirements_from_program_with_modes as reqs,
        put_triggers_on_stack_with_dm, resolve_stack_entry_with, try_drain_pending_trigger_events,
    },
    object::AttachmentTarget,
};
const PLUS: CounterType = CounterType::PlusOnePlusOne;
fn change(g: &mut GameState, id: ObjectId, m: Modification) {
    let s = g.new_object_id();
    g.effect_store.continuous_effects.add_effect(
        ContinuousEffect::new(s, A, EffectTarget::Specific(id), m).until(Until::EndOfTurn),
    );
    g.refresh_continuous_state().unwrap();
}
fn set(g: &mut GameState, id: ObjectId, p: i32, t: i32) {
    change(
        g,
        id,
        Modification::SetPowerToughness {
            power: p.into(),
            toughness: t.into(),
            sublayer: PtSublayer::Setting,
        },
    );
}
fn pump(g: &mut GameState, id: ObjectId, power: i32, toughness: i32) {
    change(
        g,
        id,
        Modification::ModifyPowerToughness { power, toughness },
    );
}
fn pt(g: &GameState, id: ObjectId) -> (i32, i32) {
    (
        g.calculated_power(id).unwrap(),
        g.calculated_toughness(id).unwrap(),
    )
}
struct Yes;
impl DecisionMaker for Yes {
    fn decide_boolean(&mut self, _: &GameState, _: &BooleanContext) -> bool {
        true
    }
}
fn resolve(g: &mut GameState) {
    resolve_stack_entry_with(g, &mut Yes)
        .unwrap()
        .expect_complete();
    g.turn.priority_player = Some(A);
    g.refresh_continuous_state().unwrap();
}
fn attack(g: &mut GameState, ids: &[ObjectId]) -> TriggerQueue {
    g.turn.phase = Phase::Combat;
    g.turn.step = Some(Step::DeclareAttackers);
    let mut combat = CombatState::default();
    let mut q = TriggerQueue::new();
    let list: Vec<_> = ids
        .iter()
        .map(|&creature| {
            g.remove_summoning_sickness(creature);
            AttackerDeclaration {
                creature,
                target: AttackTarget::Player(B),
            }
        })
        .collect();
    apply_attacker_declarations(g, &mut combat, &mut q, &list).unwrap();
    g.combat = Some(combat);
    q
}
fn step(g: &mut GameState, end: bool) -> TriggerQueue {
    g.turn.phase = if end { Phase::Ending } else { Phase::Combat };
    g.turn.step = Some(if end { Step::End } else { Step::BeginCombat });
    let mut q = TriggerQueue::new();
    ironsmith::generate_and_queue_step_triggers(g, &mut q);
    q
}
fn stack(g: &mut GameState, mut q: TriggerQueue, id: ObjectId, want: bool) {
    q.entries.retain(|e| e.source == id);
    assert_eq!(q.entries.len(), usize::from(want));
    let n = g.stack.len();
    put_triggers_on_stack_with_dm(g, &mut q, &mut SelectFirstDecisionMaker).unwrap();
    assert_eq!(g.stack.len(), n + usize::from(want));
}
fn real(g: &mut GameState, n: &str, p: PlayerId, z: Zone) -> ObjectId {
    let d = subject(&json!({"route":n.to_lowercase().replace(' ',"-"),"faces":[n]})).remove(0);
    g.create_object_from_definition(&d, p, z)
}
fn ability(g: &GameState, s: ObjectId, trig: bool, index: usize) -> StackEntry {
    let (i, p) = g
        .current_abilities(s)
        .unwrap()
        .into_iter()
        .enumerate()
        .filter_map(|(i, a)| match a.kind {
            AbilityKind::Triggered(t) if trig => Some((i, t.effects)),
            AbilityKind::Activated(a) if !trig => Some((i, a.effects)),
            _ => None,
        })
        .nth(index)
        .unwrap();
    let o = g.object(s).unwrap();
    StackEntry::ability(s, A, p)
        .with_ability_index(i)
        .with_source_info(o.stable_id, o.name.to_string())
}
fn use_it(g: &mut GameState, s: ObjectId, trig: bool, i: usize, t: Vec<Target>) {
    let e = ability(g, s, trig, i).with_targets(t);
    g.push_to_stack(e);
    resolve(g)
}
fn attach(g: &mut GameState, s: ObjectId, x: ObjectId) {
    assert!(g.attach_object_to_target(s, AttachmentTarget::Object(x)));
    g.refresh_continuous_state().unwrap();
}
fn clear(g: &mut GameState) {
    g.effect_store.continuous_effects.cleanup_end_of_turn();
    g.refresh_continuous_state().unwrap()
}
use Target::{Object as O, Player as P};
use Zone::Battlefield as BF;
fn put(g: &mut GameState, c: &Case) -> ObjectId {
    g.create_object_from_definition(&c.def, A, BF)
}
fn last_trigger(g: &GameState, s: ObjectId) -> StackEntry {
    let n = g
        .current_abilities(s)
        .unwrap()
        .iter()
        .filter(|a| matches!(&a.kind, AbilityKind::Triggered(_)))
        .count();
    ability(g, s, true, n - 1)
}
struct Pick(Vec<Target>);
impl DecisionMaker for Pick {
    fn decide_targets(&mut self, _: &GameState, c: &TargetsContext) -> Vec<Target> {
        for t in &self.0 {
            assert!(c.requirements.iter().any(|r| r.legal_targets.contains(t)));
        }
        self.0.clone()
    }
}
fn ordered(g: &mut GameState, mut q: TriggerQueue, s: ObjectId, ts: Vec<Target>, want: bool) {
    q.entries.retain(|e| e.source == s);
    assert_eq!(q.entries.len(), usize::from(want));
    put_triggers_on_stack_with_dm(g, &mut q, &mut Pick(ts)).unwrap();
    assert_eq!(g.stack.len(), usize::from(want));
}
fn twice(c: &Case) {
    let k = c.id;
    for power in [-2, 3] {
        for factor in if k == 68585 {
            vec![2, 3]
        } else if (22116..=22118).contains(&k) {
            vec![1, 2, 8]
        } else {
            vec![2]
        } {
            let mut g = if k == 15857 {
                GameState::new(vec!["A".into(), "B".into(), "C".into()], 20)
            } else {
                game()
            };
            let spell = matches!(
                k,
                8958 | 11313 | 11314 | 17979 | 18204 | 22116..=22118 | 38354 | 68585
            );
            let s =
                g.create_object_from_definition(&c.def, A, if spell { Zone::Stack } else { BF });
            let x = match k {
                10110 | 16869 | 29091 | 29092 | 46525 | 46527 | 47514 | 52584 | 52585 | 65375
                | 65376 | 68577 => s,
                15857 => real(&mut g, "Grizzly Bears", B, BF),
                _ => creature(&mut g, "Witness", 2, 4),
            };
            if k == 68036 {
                change(&mut g, x, Modification::AddSubtypes(vec![Subtype::Dragon]));
            }
            if k == 52075 {
                g.set_initiative(Some(A));
            }
            let base = pt(&g, x);
            set(&mut g, x, 2, 4);
            if matches!(k, 35598..=35600 | 70456) {
                attach(&mut g, s, x);
            }
            let y = creature(&mut g, "Control", 1, 3);
            let mut ts = vec![];
            if matches!(
                k,
                8958 | 11313 | 11314 | 18204 | 22116
                    ..=22118
                        | 38354
                        | 42128
                        | 42129
                        | 43810
                        | 45109
                        | 45114
                        | 45956
                        | 45957
                        | 67462
                        | 68585
            ) {
                ts.push(O(x));
            }
            if k == 15857 {
                g.turn.active_player = B;
                g.turn.priority_player = Some(B);
                g.turn.phase = Phase::Combat;
                g.turn.step = Some(Step::DeclareAttackers);
                g.remove_summoning_sickness(x);
                let mut combat = CombatState::default();
                let mut q = TriggerQueue::new();
                apply_attacker_declarations(
                    &mut g,
                    &mut combat,
                    &mut q,
                    &[AttackerDeclaration {
                        creature: x,
                        target: AttackTarget::Player(PlayerId::from_index(2)),
                    }],
                )
                .unwrap();
                g.combat = Some(combat);
                stack(&mut g, q, s, true);
            } else if matches!(k, 29091 | 29092 | 43810 | 47514 | 52075 | 68036 | 70456) {
                let q = attack(&mut g, &[if k == 70456 { x } else { s }]);
                ordered(&mut g, q, s, ts, true);
            } else {
                let mut e = if spell {
                    StackEntry::new(s, A)
                } else if matches!(
                    k,
                    10110 | 35598..=35600 | 52584 | 52585 | 65375 | 65376 | 67462
                ) {
                    ability(&g, s, false, 0)
                } else if k == 16869 || k == 27799 || k == 27805 {
                    ability(&g, s, true, 0)
                } else {
                    last_trigger(&g, s)
                };
                if matches!(k, 11313 | 11314 | 68585) {
                    e = e.with_chosen_modes(Some(vec![if k == 68585 {
                        factor as usize - 1
                    } else {
                        0
                    }]));
                }
                if matches!(k, 22116..=22118) {
                    e = e.with_x(match factor {
                        1 => 0,
                        2 => 1,
                        _ => 3,
                    });
                }
                g.push_to_stack(e.with_targets(ts));
            }
            if matches!(k, 45109 | 45114) {
                g.player_mut(A).unwrap().mana_pool.add(ManaSymbol::Green, 6);
            }
            pump(&mut g, x, power - 3, 1);
            g.add_counters(x, PLUS, 1).unwrap();
            assert_eq!(pt(&g, x), (power, 6));
            resolve(&mut g);
            let p = if k == 52075 { power } else { power * factor };
            let t = if c.scenario == "power" { 6 } else { 6 * factor };
            assert_eq!(pt(&g, x), (p, t));
            if matches!(k, 45109 | 45114) {
                assert_eq!(g.player(A).unwrap().mana_pool.total(), 3);
            }
            if matches!(k, 27799 | 27805) {
                assert!(g.object_has_ability(x, &StaticAbility::vigilance()));
            }
            if matches!(k, 17979 | 27799 | 27805 | 52075 | 54462 | 76946 | 76947) {
                let z = creature(&mut g, "Late", 1, 3);
                assert_eq!(pt(&g, z), (1, 3));
                assert!(!g.object_has_ability(z, &StaticAbility::vigilance()));
                assert_eq!(
                    pt(&g, y),
                    match c.scenario.as_str() {
                        "power" => (2, 3),
                        "both" => (2, 6),
                        _ => (1, 6),
                    }
                );
            } else {
                assert_eq!(pt(&g, y), (1, 3));
            }
            pump(&mut g, x, 1, 2);
            assert_eq!(pt(&g, x), (p + 1, t + 2));
            if k == 35600 {
                use_it(&mut g, s, false, 0, vec![]);
                assert_eq!(pt(&g, x), (2 * (p + 1), t + 2));
            }
            clear(&mut g);

            assert_eq!(pt(&g, x), (base.0 + 1, base.1 + 1));
        }
    }
}
fn check(c: &Case) {
    for late in [false, true] {
        let mut g = game();
        let s = put(&mut g, c);
        let x = creature(&mut g, "Target", 4, 4);
        let mut e = ability(&g, s, false, 0).with_targets(vec![O(x)]);
        let test = |g: &GameState| reqs(g, e.ability_effects.as_ref().unwrap(), A, Some(s), None);
        assert!(!test(&g)[0].legal_targets.contains(&O(x)));
        pump(&mut g, x, 1, 0);
        let r = test(&g);
        assert!(r[0].legal_targets.contains(&O(x)));
        e.target_assignments = build_target_assignments(&r, &e.targets, 0).unwrap();
        g.push_to_stack(e);
        if !late {
            pump(&mut g, x, -1, 0);
        }
        resolve(&mut g);
        if late {
            pump(&mut g, x, -1, 0);
        }
        let a = match c.id {
            7352 => StaticAbility::haste(),
            51729 => StaticAbility::first_strike(),
            _ => StaticAbility::indestructible(),
        };
        assert_eq!(pt(&g, x), (4, 4));
        assert_eq!(g.object_has_ability(x, &a), late);
    }
}
fn counters(c: &Case) {
    for bonus in [false, true] {
        let mut g = game();
        let s = put(&mut g, c);
        let x = if matches!(c.id, 39034 | 43710) {
            s
        } else {
            creature(&mut g, "Marked", 2, 6)
        };
        g.add_counters(x, PLUS, 3).unwrap();
        g.add_counters(x, CounterType::Charge, 2).unwrap();
        if bonus {
            real(&mut g, "Branching Evolution", A, BF);
        }
        if c.id == 16159 {
            let mut e = ability(&g, s, true, 0);
            let r = reqs(&g, e.ability_effects.as_ref().unwrap(), A, Some(s), None);
            assert_eq!(r[0].min_targets, 0);
            assert!(r[0].legal_targets.contains(&O(x)));
            e.target_assignments = build_target_assignments(&r, &[], 0).unwrap();
            let mut tr = g.clone();
            tr.push_to_stack(e);
            resolve(&mut tr);
            assert_eq!(tr.counter_count(x, PLUS), 3);
            assert_eq!(tr.counter_count(x, CounterType::Charge), 2);
        }
        match c.id {
            925 => {
                let e = ability(&g, s, false, 1)
                    .with_chosen_modes(Some(vec![0]))
                    .with_targets(vec![O(x)]);
                g.push_to_stack(e);
                resolve(&mut g);
                g.player_mut(A).unwrap().poison_counters = 2;
                g.player_mut(A).unwrap().energy_counters = 3;
                let e = ability(&g, s, false, 1).with_chosen_modes(Some(vec![1]));
                g.push_to_stack(e);
                resolve(&mut g);
                assert_eq!(
                    (
                        g.player(A).unwrap().poison_counters,
                        g.player(A).unwrap().energy_counters
                    ),
                    (4, 6)
                );
            }
            2911 => use_it(&mut g, s, false, 0, vec![O(x)]),
            16159 => use_it(&mut g, s, true, 0, vec![O(x)]),
            _ => {
                let e = last_trigger(&g, s);
                g.push_to_stack(e);
                resolve(&mut g);
            }
        }
        assert_eq!(g.counter_count(x, PLUS), if bonus { 9 } else { 6 });
        assert_eq!(
            g.counter_count(x, CounterType::Charge),
            if s == x { 2 } else { 4 }
        );
    }
}
fn arrival(c: &Case) {
    for kind in 0..3 {
        let mut g = game();
        let s = put(&mut g, c);
        let mut d = CardDefinitionBuilder::new(CardId::new(), "New")
            .card_types(vec![CardType::Creature])
            .power_toughness(PowerToughness::fixed(4, 4));
        if kind == 1 {
            d = d.with_ability(Ability::static_ability(
                StaticAbility::enters_with_counters(PLUS, 1),
            ));
        }
        if kind == 2 {
            real(&mut g, "Glorious Anthem", A, BF);
        }
        let h = g.create_object_from_definition(&d.build(), A, Zone::Hand);
        let st = g.object(h).unwrap().stable_id;
        let m = g
            .move_object_with_etb_processing_with_dm(h, BF, &mut Yes)
            .unwrap();
        assert!(!m.pending);
        let x = g.find_object_by_stable_id(st).unwrap();
        let mut q = TriggerQueue::new();
        try_drain_pending_trigger_events(&mut g, &mut q).unwrap();
        stack(&mut g, q, s, kind != 0);
        if kind == 0 {
            pump(&mut g, x, 3, 3);
            let mut q = TriggerQueue::new();
            try_drain_pending_trigger_events(&mut g, &mut q).unwrap();
            assert!(!q.entries.iter().any(|e| e.source == s));
            assert_eq!(g.counter_count(x, PLUS), 0);
        } else {
            pump(&mut g, x, -2, 0);
            assert_eq!(pt(&g, x).0, 3);
            resolve(&mut g);
            assert_eq!(g.counter_count(x, PLUS), 2 + u32::from(kind == 1));
        }
    }
}
fn damage(c: &Case) {
    let k = c.id;
    for n in [-4, -1, 3] {
        let mut g = game();
        let s = if matches!(k, 12877 | 32965 | 48827) {
            g.create_object_from_definition(
                if k == 12877 {
                    c.faces.last().unwrap()
                } else {
                    &c.def
                },
                A,
                Zone::Stack,
            )
        } else {
            put(&mut g, c)
        };
        let x = match k {
            30784 | 40936 => s,
            12877 => real(&mut g, "Grizzly Bears", B, BF),
            _ => creature(&mut g, "Changed", 2, 3),
        };
        let y = creature(&mut g, "Ally", 2, 6);
        set(&mut g, x, 2, 3);
        match k {
            12877 => g.push_to_stack(StackEntry::new(s, A).with_targets(vec![P(B)])),
            32965 | 48827 => g.push_to_stack(StackEntry::new(s, A).with_targets(vec![O(x)])),
            30784 => {
                let e = ability(&g, s, false, 0);
                g.push_to_stack(e);
            }
            40936 => {
                let e = last_trigger(&g, s).with_targets(vec![P(B)]);
                g.push_to_stack(e);
            }
            18156 => {
                attach(&mut g, s, x);
                let e = ability(&g, x, false, 0);
                g.push_to_stack(e);
            }
            2820 => {
                change(&mut g, x, Modification::AddSubtypes(vec![Subtype::Cat]));
                let q = attack(&mut g, &[x]);
                stack(&mut g, q, s, true);
                for m in [ManaSymbol::White, ManaSymbol::Green, ManaSymbol::Colorless] {
                    g.player_mut(A).unwrap().mana_pool.add(m, 1);
                }
            }
            _ => unreachable!(),
        }
        pump(&mut g, x, n - 2, 0);
        assert_eq!(pt(&g, x), (n, 3));
        resolve(&mut g);
        let b = n.max(0);
        match k {
            12877 | 32965 => {
                assert!(!g.battlefield.contains(&x));
                assert_eq!(g.player(A).unwrap().life, 20 + b);
            }
            48827 => {
                assert!(!g.battlefield.contains(&x));
                assert_eq!(g.player(A).unwrap().life, 20 - (n + 3).max(0));
            }
            40936 => assert_eq!(g.player(B).unwrap().life, 20 - b),
            30784 => assert_eq!(g.counter_count(x, PLUS), b as u32),
            _ => {
                let (id, stats) = if k == 2820 {
                    (x, (n + b, 3 + b))
                } else {
                    (y, (2 + b, 6 + b))
                };
                assert!(g.object_has_ability(id, &StaticAbility::trample()));
                assert_eq!(pt(&g, id), stats);
            }
        }
    }
}
// Rulings attached to activated formidable cards describe the triggered
// counterpart and vice versa. Both cards participate in the threshold.
fn trigger(c: &Case) {
    for meets in [false, true] {
        let k = c.id;
        let mut g = game();
        let s = put(&mut g, c);
        let other = real(&mut g, "Grizzly Bears", B, BF);
        let (watch, x) = match k {
            26882 => (s, creature(&mut g, "Fighter", 3, 5)),
            47640 => {
                real(&mut g, "Forest", A, Zone::Library);
                (s, s)
            }
            _ => {
                let t = real(&mut g, "Sabertooth Outrider", A, BF);
                (t, t)
            }
        };
        let p = pt(&g, x).0;
        let adjust = if k == 26882 {
            creature(&mut g, "Other", 1, 3)
        } else if k == 47640 {
            creature(&mut g, "Other", 2, 3)
        } else {
            s
        };
        set(&mut g, adjust, if meets { 8 - p } else { 7 - p }, 6);
        let q = if k == 47640 {
            step(&mut g, true)
        } else {
            attack(&mut g, &[x])
        };
        ordered(
            &mut g,
            q,
            watch,
            if k == 26882 {
                vec![O(x), O(other)]
            } else {
                vec![]
            },
            meets,
        );
        if meets {
            for reduce in [true, false] {
                let mut t = g.clone();
                if reduce {
                    pump(&mut t, adjust, -1, 0);
                }
                resolve(&mut t);
                match k {
                    26882 => {
                        assert_eq!(t.damage_on(x), if reduce { 0 } else { 2 });
                        assert_eq!(t.damage_on(other), if reduce { 0 } else { 3 });
                    }
                    47640 => assert_eq!(t.player(A).unwrap().hand.len(), usize::from(!reduce)),
                    _ => assert_eq!(
                        t.object_has_ability(x, &StaticAbility::first_strike()),
                        !reduce
                    ),
                }
            }
        }
    }
}
fn activate(c: &Case) {
    for meets in [false, true] {
        let k = c.id;
        let mut g = game();
        let s = put(&mut g, c);
        let foe = real(&mut g, "Grizzly Bears", B, BF);
        let (source, other) = if matches!(k, 39980 | 11466) {
            (s, creature(&mut g, "Support", 3, 3))
        } else {
            (real(&mut g, "Atarka Beastbreaker", A, BF), s)
        };
        let p = pt(&g, source).0;
        set(&mut g, other, if meets { 8 - p } else { 7 - p }, 5);
        g.remove_summoning_sickness(source);
        g.player_mut(A).unwrap().mana_pool.add(
            ManaSymbol::Green,
            match k {
                11466 => 0,
                39980 => 3,
                _ => 5,
            },
        );
        let action=ironsmith::compute_legal_actions(&g,A).unwrap().into_iter().find(|a|matches!(a,
 LegalAction::ActivateAbility{source:x,..}|LegalAction::ActivateManaAbility{source:x,..} if *x==source));
        assert_eq!(action.is_some(), meets);
        if let Some(a) = action {
            if k == 11466 {
                let LegalAction::ActivateManaAbility { ability_index, .. } = a else {
                    panic!("expected mana ability")
                };
                ironsmith::special_actions::perform_activate_mana_ability(
                    &mut g,
                    A,
                    source,
                    ability_index,
                    &mut SelectFirstDecisionMaker,
                )
                .unwrap();
                pump(&mut g, other, -1, 0);
                assert_eq!(g.player(A).unwrap().mana_pool.total(), 3);
                assert!(g.stack.is_empty());
            } else {
                if k == 39980 {
                    super::myriad::act(&mut g, A, a, &mut Pick(vec![O(foe)])).unwrap();
                } else {
                    super::myriad::act(&mut g, A, a, &mut SelectFirstDecisionMaker).unwrap();
                }
                pump(&mut g, other, -1, 0);
                resolve(&mut g);
                if k == 39980 {
                    assert!(g.must_block_attacker(foe, source));
                } else {
                    assert_eq!(pt(&g, source), (6, 6));
                }
            }
        }
    }
}
fn threshold(c: &Case) {
    for meets in [true, false] {
        let k = c.id;
        let mut g = game();
        let s = put(&mut g, c);
        let y = real(&mut g, "Grizzly Bears", B, BF);
        let land = real(&mut g, "Forest", A, Zone::Library);
        let key = g.object(land).unwrap().stable_id;
        let p = pt(&g, s).0;
        let req = if k == 49036 { 4 } else { 8 - p };
        let support = creature(&mut g, "Support", req - i32::from(!meets), 6);
        let q = attack(&mut g, &[s]);
        let ts = match k {
            31312 | 71011 => vec![O(s)],
            37811 => vec![O(y)],
            _ => vec![],
        };
        ordered(&mut g, q, s, ts, meets);
        if meets {
            pump(&mut g, support, -1, 0);
            resolve(&mut g);
            match k {
                31312 | 65004 => {
                    assert_eq!(g.counter_count(s, PLUS), 1);
                    if k == 65004 {
                        assert!(!g.is_tapped(s));
                    }
                }
                36964 | 36966 => {
                    let ex = g.find_object_by_stable_id(key).unwrap();
                    assert!(g.exile.contains(&ex));
                    g.turn.phase = Phase::NextMain;
                    g.turn.step = None;
                    g.combat = None;
                    assert!(
                        ironsmith::compute_legal_actions(&g, A)
                            .unwrap()
                            .contains(&LegalAction::PlayLand { land_id: ex })
                    );
                }
                37811 => assert!(!ironsmith::can_block(
                    g.object(s).unwrap(),
                    g.object(y).unwrap(),
                    &g
                )),
                49036 => assert!(g.object_has_ability(s, &StaticAbility::double_strike())),
                71011 => {
                    assert_eq!(pt(&g, s).0, p + 2);
                    assert!(g.object_has_ability(s, &StaticAbility::first_strike()));
                }
                75938 => assert_eq!(pt(&g, s).0, 2 * p),
                _ => unreachable!(),
            }
        }
    }
}
struct Mode(usize);
impl DecisionMaker for Mode {
    fn decide_options(&mut self, _: &GameState, c: &SelectOptionsContext) -> Vec<usize> {
        assert!(c.options[self.0].legal);
        vec![self.0]
    }
}
fn misc(c: &Case) {
    let mut g = game();
    if c.id == 39204 {
        for (n, modify, after) in [(-3, false, -6), (6, false, 12), (6, true, 18)] {
            let mut t = game();
            t.player_mut(A).unwrap().life = n;
            if modify {
                real(&mut t, "Boon Reflection", A, BF);
            }
            let s = t.create_object_from_definition(&c.def, A, Zone::Stack);
            t.push_to_stack(StackEntry::new(s, A));
            resolve(&mut t);
            assert_eq!(t.player(A).unwrap().life, after);
        }
    } else {
        let s = put(&mut g, c);
        match c.id {
            1815 => {
                let before = pt(&g, s).0;
                for count in 1..=2 {
                    let x = real(&mut g, "Grizzly Bears", B, BF);
                    g.push_to_stack(StackEntry::ability(
                        s,
                        A,
                        vec![ironsmith::Effect::destroy(
                            ironsmith::ChooseSpec::SpecificObject(x),
                        )],
                    ));
                    resolve(&mut g);
                    let mut q = TriggerQueue::new();
                    try_drain_pending_trigger_events(&mut g, &mut q).unwrap();
                    stack(&mut g, q, s, true);
                    resolve(&mut g);
                    assert_eq!(pt(&g, s).0, before + count * 2);
                    assert!(g.object_has_ability(s, &StaticAbility::first_strike()));
                    assert!(g.object_has_ability(s, &StaticAbility::haste()));
                }
                clear(&mut g);
                assert_eq!(pt(&g, s).0, before);
                assert!(!g.object_has_ability(s, &StaticAbility::first_strike()));
            }
            20731 => {
                for (i, n, want) in [(1, 5, (-2, 8)), (0, 2, (0, 6))] {
                    for _ in 0..n {
                        let e = ability(&g, s, false, 3);
                        g.push_to_stack(e);
                        resolve_stack_entry_with(&mut g, &mut Mode(i))
                            .unwrap()
                            .expect_complete();
                    }
                    assert_eq!(pt(&g, s), want);
                }
            }
            32972 => {
                let x = creature(&mut g, "Attacker", 3, 3);
                let y = real(&mut g, "Grizzly Bears", B, BF);
                attach(&mut g, s, x);
                assert_eq!(pt(&g, x).0, 5);
                let _ = attack(&mut g, &[x]);
                g.player_mut(A).unwrap().mana_pool.add(ManaSymbol::Red, 1);
                let a = ironsmith::compute_legal_actions(&g, A)
                    .unwrap()
                    .into_iter()
                    .find(|a| matches!(a,LegalAction::ActivateAbility{source,..}if *source==s))
                    .unwrap();
                super::myriad::act(&mut g, A, a, &mut Pick(vec![O(y)])).unwrap();
                assert!(!g.battlefield.contains(&s));
                assert_eq!(pt(&g, x).0, 3);
                resolve(&mut g);
                assert_eq!(g.damage_on(y), 2);
                assert_eq!(pt(&g, x).0, 3);
            }
            _ => unreachable!(),
        }
    }
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "power" | "both" | "toughness" => twice(c),
        "counters" => counters(c),
        "check" => check(c),
        "arrival" => arrival(c),
        "trigger" | "shared:trigger" => trigger(c),
        "activate" | "shared:activate" => activate(c),
        "attack" => threshold(c),
        "negative" => damage(c),
        "misc" => misc(c),
        _ => unreachable!(),
    }
}
