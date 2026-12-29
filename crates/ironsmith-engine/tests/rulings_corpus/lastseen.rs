//! Contrast characteristics in play, in the graveyard and on resolution.
//! Printed programs isolate resolution. Death and entry cases use actual
//! changes of zone to establish the triggering object and its snapshots.
use super::*;
use ironsmith::{
    AbilityKind, AttackTarget, AttackerInfo, ChooseSpec, ColorSet, CombatState, DecisionMaker,
    Effect, ManaCost, ObjectKind, StackEntry, Subtype, Supertype, Target, TriggerQueue,
    UnifiedObjectSnapshot, Until,
    continuous::{ContinuousEffect, EffectTarget, Modification, PtSublayer},
    decisions::context::{BooleanContext, SelectObjectsContext, TargetsContext},
    effects::{ApplyContinuousEffect, RuntimeModification},
    game_loop::{
        check_and_apply_sbas, put_triggers_on_stack_with_dm, resolve_stack_entry_with,
        try_drain_pending_trigger_events,
    },
    object::AttachmentTarget,
};
const BF: Zone = Zone::Battlefield;
const GY: Zone = Zone::Graveyard;
const PLUS: CounterType = CounterType::PlusOnePlusOne;
#[derive(Default)]
struct Pick {
    preferred: Option<ObjectId>,
    target: Option<Target>,
    candidates: Vec<Target>,
    objects: Vec<ObjectId>,
}
impl DecisionMaker for Pick {
    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        c.can_accept
    }
    fn decide_targets(&mut self, _: &GameState, c: &TargetsContext) -> Vec<Target> {
        let r = &c.requirements[0];
        self.candidates = r.legal_targets.clone();
        if let Some(t) = self.target {
            assert!(
                r.legal_targets.contains(&t),
                "expected legal {t:?} among {:?}",
                r.legal_targets
            );
            vec![t]
        } else {
            r.legal_targets
                .iter()
                .copied()
                .take(r.min_targets)
                .collect()
        }
    }
    fn decide_objects(&mut self, _: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
        self.objects = c
            .candidates
            .iter()
            .filter(|x| x.legal)
            .map(|x| x.id)
            .collect();
        if let Some(choice) = self.preferred {
            assert!(self.objects.contains(&choice));
            return vec![choice];
        }
        self.objects
            .iter()
            .copied()
            .take(c.max.unwrap_or(usize::MAX))
            .collect()
    }
}
fn real(r: &str, n: &str) -> CardDefinition {
    super::subject(&json!({"route":r,"faces":[n]})).remove(0)
}
fn body(m: u32, p: i32, t: i32) -> CardDefinitionBuilder {
    CardDefinitionBuilder::new(CardId::new(), format!("Witness {m}"))
        .card_types(vec![CardType::Creature])
        .subtypes(vec![Subtype::Human])
        .power_toughness(PowerToughness::fixed(p, t))
        .mana_cost(ManaCost::from_generic(m))
}
fn add(g: &mut GameState, d: &CardDefinition, p: PlayerId, z: Zone) -> ObjectId {
    g.create_object_from_definition(d, p, z)
}
fn deck(g: &mut GameState, p: PlayerId) {
    let d = real("forest", "Forest");
    for _ in 0..14 {
        add(g, &d, p, Zone::Library);
    }
}
fn resolve(g: &mut GameState, dm: &mut Pick) {
    resolve_stack_entry_with(g, dm).unwrap().expect_complete();
    g.refresh_continuous_state().unwrap();
}
fn pop(g: &mut GameState) {
    resolve(g, &mut Pick::default());
}
fn queue(g: &mut GameState, src: ObjectId, t: Option<Target>) -> Pick {
    let mut q = TriggerQueue::new();
    check_and_apply_sbas(g, &mut q).unwrap();
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    q.entries.retain(|e| e.source == src);
    assert_eq!(q.entries.len(), 1);
    let mut dm = Pick {
        target: t,
        ..Default::default()
    };
    put_triggers_on_stack_with_dm(g, &mut q, &mut dm).unwrap();
    dm
}
fn tokens(g: &GameState) -> Vec<ObjectId> {
    g.battlefield
        .iter()
        .copied()
        .filter(|x| g.object(*x).unwrap().kind == ObjectKind::Token)
        .collect()
}
fn spell(g: &mut GameState, c: &Case, ts: Vec<Target>) {
    let id = add(g, &c.def, A, Zone::Stack);
    g.push_to_stack(StackEntry::new(id, A).with_targets(ts));
    pop(g);
}
fn printed(g: &mut GameState, x: ObjectId, activated: bool, last: bool, to: Option<Target>) {
    let o = g.object(x).unwrap();
    let mut list = o
        .abilities
        .iter()
        .enumerate()
        .filter_map(|(i, a)| match &a.kind {
            AbilityKind::Triggered(t) if !activated => Some((i, t.effects.clone())),
            AbilityKind::Activated(t) if activated => Some((i, t.effects.clone())),
            _ => None,
        });
    let (i, p) = if last { list.next_back() } else { list.next() }.unwrap();
    let e = StackEntry::ability(x, A, p)
        .with_ability_index(i)
        .with_source_info(o.stable_id, o.name.to_string())
        .with_source_snapshot(
            UnifiedObjectSnapshot::from_object_with_calculated_characteristics(o, g),
        )
        .with_targets(to.into_iter().collect());
    g.push_to_stack(e);
}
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
fn copy_as(g: &mut GameState, id: ObjectId, other: ObjectId) {
    let e = Effect::new(ApplyContinuousEffect::new_runtime(
        EffectTarget::Specific(id),
        RuntimeModification::CopyOf {
            source: ChooseSpec::SpecificObject(other),
            preserve_source_abilities: false,
            name_override: None,
            name_override_surface: None,
            add_supertypes: vec![],
            copy_exception_surface: None,
        },
        Until::EndOfTurn,
    ));
    g.push_to_stack(StackEntry::ability(id, A, vec![e]));
    pop(g);
    assert_eq!(g.current_name(id), g.current_name(other));
}
fn remember(c: &Case) {
    use CounterType::*;
    for n in [2, 5] {
        let mut g = game();
        let d = if c.id == 30685 { &c.faces[1] } else { &c.def };
        let entered = matches!(c.id, 10684 | 32850 | 50133);
        let x = if entered {
            let old = add(&mut g, d, A, Zone::Stack);
            let stable = g.object(old).unwrap().stable_id;
            g.push_to_stack(StackEntry::new(old, A));
            pop(&mut g);
            g.find_object_by_stable_id(stable).unwrap()
        } else {
            add(&mut g, d, A, BF)
        };
        let mut to = None;
        let mut witness = None;
        let mut expected = n;
        match c.id {
            893 | 33284 => {
                g.add_counters(x, Charge, n);
            }
            2451 | 27707 => {
                g.add_counters(x, PLUS, n);
            }
            3980 => {
                g.add_counters(x, Muster, n);
            }
            32850 => {
                g.add_counters(x, Flying, 1);
                g.add_counters(x, Trample, n - 1);
            }
            36564 => {
                g.add_counters(x, Time, n);
            }
            45539 | 45553 => {
                g.add_counters(x, Loyalty, n);
                expected = g.counter_count(x, Loyalty);
            }
            50780 => {
                g.add_counters(x, Fuse, n);
            }
            54960 => {
                g.add_counters(x, Named("blight".into()), n);
            }
            _ => {
                set(&mut g, x, n as i32, 7);
            }
        }
        if matches!(c.id, 14632 | 32041) {
            g.add_counters(x, PLUS, 1);
            if c.id == 32041 {
                expected += 1;
            }
        }
        if matches!(c.id, 22228 | 30685 | 35129 | 40210 | 47374 | 64949) {
            let y = add(
                &mut g,
                &body(3, 1, 10).build(),
                if c.id == 30685 { B } else { A },
                BF,
            );
            witness = Some(y);
            if c.id != 47374 {
                to = Some(Target::Object(y));
            }
        }
        if matches!(c.id, 27707 | 32041 | 44818 | 50780 | 55318) {
            to = Some(Target::Player(B));
        }
        if c.id == 893 {
            let y = add(&mut g, &body(n, 2, 2).build(), A, Zone::Hand);
            witness = Some(y);
            add(&mut g, &body(n + 1, 2, 2).build(), A, Zone::Hand);
        }
        if matches!(c.id, 28735 | 45553) {
            witness = Some(add(&mut g, &body(3, 3, 3).build(), A, Zone::Library));
        }
        if matches!(
            c.id,
            10684 | 14632 | 32850 | 33284 | 35253 | 36564 | 44818 | 50133 | 50780
        ) {
            deck(&mut g, if c.id == 44818 { B } else { A });
        }
        let act = matches!(c.id, 893 | 28735 | 33284 | 45539 | 45553 | 50780 | 55318);
        let last = matches!(c.id, 32850 | 34851 | 64949 | 50133 | 44155);
        if c.id == 45553 {
            let o = g.object(x).unwrap();
            let p = o
                .abilities
                .iter()
                .filter_map(|a| match &a.kind {
                    AbilityKind::Activated(t) => Some(t.effects.clone()),
                    _ => None,
                })
                .nth(1)
                .unwrap();
            let snap = UnifiedObjectSnapshot::from_object_with_calculated_characteristics(o, &g);
            g.push_to_stack(
                StackEntry::ability(x, A, p)
                    .with_source_info(o.stable_id, o.name.to_string())
                    .with_source_snapshot(snap),
            );
            if n == 5 {
                let mut zero = g.clone();
                let all = zero.counter_count(x, Loyalty);
                zero.remove_counters(x, Loyalty, all, None, None).unwrap();
                let mut q = TriggerQueue::new();
                check_and_apply_sbas(&mut zero, &mut q).unwrap();
                assert!(!zero.battlefield.contains(&x));
                pop(&mut zero);
                assert!(zero.player(A).unwrap().library.contains(&witness.unwrap()));
            }
        } else if entered
            || matches!(
                c.id,
                14632 | 26825 | 32041 | 35253 | 37591 | 44155 | 44818 | 54960
            )
        {
            use ironsmith::{
                events::{
                    BecomesTargetedEvent, DamageEvent, DamageTarget, EventCause,
                    combat::CreatureAttackedEvent,
                },
                triggers::{AttackEventTarget, TriggerEvent},
            };
            if matches!(c.id, 35253 | 44818) {
                // Resolve a real tap so the event carries its completed state
                // transition and trigger group, then remove the tapped source.
                g.push_to_stack(StackEntry::ability(
                    x, A, vec![Effect::tap(ChooseSpec::SpecificObject(x))],
                ));
                pop(&mut g);
                assert!(g.is_tapped(x));
            } else if !entered {
                let ev = match c.id {
                    14632 => TriggerEvent::new_with_provenance(
                        DamageEvent::with_cause(
                            x,
                            DamageTarget::Player(B),
                            n + 1,
                            true,
                            EventCause::combat_damage(x),
                        ),
                        Default::default(),
                    ),
                    44155 => {
                        let spell = add(
                            &mut g,
                            &real("giant-growth", "Giant Growth"),
                            B,
                            Zone::Stack,
                        );
                        g.push_to_stack(
                            StackEntry::new(spell, B).with_targets(vec![Target::Object(x)]),
                        );
                        TriggerEvent::new_with_provenance(
                            BecomesTargetedEvent::from_stack_entry(Target::Object(x), &g.stack[0]),
                            Default::default(),
                        )
                    }
                    _ => TriggerEvent::new_with_provenance(
                        CreatureAttackedEvent::new(x, AttackEventTarget::Player(B)),
                        Default::default(),
                    ),
                };
                g.queue_trigger_event(ev.provenance(), ev);
            }
            queue(&mut g, x, to);
        } else {
            printed(&mut g, x, act, last, to);
        }
        if matches!(c.id, 35253 | 44818 | 44155) {
            assert_eq!(g.stack.last().unwrap().object_id, x);
            assert_eq!(g.calculated_power(x), Some(n as i32));
            if c.id == 44818 {
                assert_eq!(g.stack.last().unwrap().targets, vec![Target::Player(B)]);
            }
        }
        let stable = witness.and_then(|i| g.object(i).map(|o| o.stable_id));
        g.move_object_by_effect(x, Zone::Exile).unwrap();
        pop(&mut g);
        let a = g.player(A).unwrap();
        let b = g.player(B).unwrap();
        let ts = tokens(&g);
        match c.id {
            893 => assert!(
                g.battlefield
                    .contains(&g.find_object_by_stable_id(stable.unwrap()).unwrap())
            ),
            2451 | 3980 | 34851 | 37591 | 44155 => assert_eq!(ts.len(), n as usize),
            10684 => assert_eq!((a.hand.len(), a.graveyard.len()), (n as usize - 2, 2)),
            14632 | 32850 | 33284 | 36564 | 50133 => assert_eq!(a.hand.len(), n as usize),
            22228 => {
                let y = witness.unwrap();
                assert_eq!(g.calculated_power(y), Some(n as i32));
                assert_eq!(g.calculated_toughness(y), Some(7));
            }
            26825 | 27707 | 32041 | 50780 | 55318 => {
                assert_eq!(b.life, 20 - expected as i32);
                if c.id == 32041 {
                    assert_eq!(a.life, b.life);
                }
                if c.id == 50780 {
                    assert_eq!(a.hand.len(), 3);
                }
            }
            28735 | 45553 => {
                let in_play = g
                    .battlefield
                    .iter()
                    .any(|id| g.current_has_subtype(*id, Subtype::Human));
                assert_eq!(in_play, expected >= 3);
            }
            30685 => assert_eq!(
                g.calculated_toughness(witness.unwrap()),
                Some(10 - n as i32)
            ),
            35129 | 40210 | 47374 | 64949 => assert_eq!(g.counter_count(witness.unwrap(), PLUS), n),
            35253 => assert_eq!(a.hand.len(), usize::from(n >= 4)),
            44818 => assert_eq!(b.graveyard.len(), n as usize),
            45539 => {
                assert_eq!(ts.len(), 1);
                assert_eq!(g.calculated_power(ts[0]), Some(expected as i32));
                assert_eq!(g.calculated_toughness(ts[0]), Some(expected as i32));
            }
            54960 => assert_eq!(b.life, 20 - 4 * n as i32),
            _ => unreachable!(),
        }
    }
}
fn kill(c: &Case) {
    for boost in [0, 3] {
        let mut g = game();
        let x = add(&mut g, &body(1, 2, 4).build(), B, BF);
        let mv = if boost == 0 { 1 } else { 3 };
        if matches!(c.id, 21982 | 23197 | 55128) && boost > 0 {
            let donor = add(&mut g, &body(mv, 2, 4).build(), B, BF);
            copy_as(&mut g, x, donor);
            g.move_object_by_effect(donor, Zone::Exile).unwrap();
        }
        if c.id == 55128 {
            change(
                &mut g,
                x,
                Modification::AddCardTypes(vec![CardType::Artifact]),
            );
        }
        if boost > 0 {
            g.add_counters(x, PLUS, boost);
        }
        let p = 2 + boost as i32;
        let t = p + 2;
        assert_eq!(g.calculated_power(x), Some(p));
        let target = Target::Object(x);
        match c.id {
            1300 => {
                let src = add(&mut g, &c.def, A, BF);
                let prog = c
                    .def
                    .abilities
                    .iter()
                    .filter_map(|a| match &a.kind {
                        AbilityKind::Activated(t) => Some(t.effects.clone()),
                        _ => None,
                    })
                    .nth(1)
                    .unwrap();
                g.push_to_stack(StackEntry::ability(src, A, prog).with_targets(vec![target]));
                pop(&mut g);
                assert_eq!(g.player(B).unwrap().life, 20 + p);
            }
            4707 | 18577 | 45855 => {
                let src = add(&mut g, &c.def, A, BF);
                printed(&mut g, src, false, false, Some(target));
                pop(&mut g);
                match c.id {
                    4707 => {
                        let ts = tokens(&g);
                        assert_eq!(ts.len(), 1);
                        assert_eq!(g.current_controller(ts[0]), Some(B));
                        assert_eq!(g.counter_count(ts[0], PLUS), p as u32);
                    }
                    18577 => assert_eq!(g.counter_count(src, PLUS), u32::from(p <= 2)),
                    _ => assert_eq!(g.player(A).unwrap().life, 20 + t),
                }
            }
            52260 => {
                let src = add(&mut g, &c.def, A, BF);
                g.mark_damage(x, 99);
                let mut q = TriggerQueue::new();
                check_and_apply_sbas(&mut g, &mut q).unwrap();
                assert_eq!(g.exile.len(), 1);
                assert_eq!(g.counter_count(src, PLUS), p as u32);
            }
            55128 => {
                let y = creature(&mut g, "Recipient", 1, 2);
                spell(&mut g, c, vec![target, Target::Object(y)]);
                assert_eq!(g.counter_count(y, PLUS), mv);
            }
            21982 | 23197 => {
                spell(&mut g, c, vec![target]);
                if c.id == 21982 {
                    assert_eq!(g.player(B).unwrap().life, 20 + mv as i32);
                } else {
                    assert_eq!(g.player(A).unwrap().life, 20 - mv as i32);
                }
            }
            _ => {
                if c.id == 8726 {
                    let mut combat = CombatState::default();
                    combat.attackers.push(AttackerInfo {
                        creature: x,
                        target: AttackTarget::Player(A),
                    });
                    g.combat = Some(combat);
                    g.turn.active_player = B;
                }
                if c.id == 52911 {
                    creature(&mut g, "Own sacrifice", 3, 4);
                }
                if c.id == 47581 {
                    add(&mut g, &body(2, 3, 3).build(), B, BF);
                }
                let ts = if matches!(c.id, 8726 | 56429) {
                    vec![target]
                } else {
                    vec![]
                };
                spell(&mut g, c, ts);
                let ts = tokens(&g);
                assert_eq!(ts.len(), if matches!(c.id, 56429 | 47581) { 2 } else { 1 });
                for id in ts {
                    if c.id == 47581 && g.current_controller(id) == Some(A) {
                        assert_eq!(g.calculated_power(id), Some(0));
                        continue;
                    }
                    let expected = match c.id {
                        8726 => (p, t),
                        56429 => ((p + 1) / 2, (t + 1) / 2),
                        _ => (p + 3, p + 3),
                    };
                    assert_eq!(
                        (g.calculated_power(id), g.calculated_toughness(id)),
                        (Some(expected.0), Some(expected.1))
                    );
                }
            }
        }
        assert!(!g.battlefield.contains(&x));
    }
}
fn corpse(c: &Case) {
    for n in [2, 4] {
        let mut g = game();
        for _ in 1..n {
            add(&mut g, &body(1, 1, 1).build(), B, GY);
        }
        let d = if c.id == 59472 {
            body(n, 1, 1).build()
        } else {
            real("mortivore", "Mortivore")
        };
        let x = add(&mut g, &d, A, GY);
        let key = g.object(x).unwrap().stable_id;
        let t = Target::Object(x);
        if c.id != 59472 {
            assert_eq!(
                g.calculated_power(x),
                Some(n as i32),
                "Mortivore in the graveyard before resolution"
            );
        }
        match c.id {
            59472 => {
                let src = add(&mut g, &c.def, A, BF);
                printed(&mut g, src, false, false, Some(t));
                pop(&mut g);
                assert_eq!(g.player(A).unwrap().life, 20 + n as i32);
                assert!(
                    g.battlefield
                        .contains(&g.find_object_by_stable_id(key).unwrap())
                );
            }
            43622 => {
                spell(&mut g, c, vec![t, Target::Player(B)]);
                assert_eq!(g.player(B).unwrap().life, 20 - n as i32);
                assert_eq!(g.player(A).unwrap().hand.len(), 1);
            }
            _ => {
                spell(&mut g, c, vec![t]);
                assert!(g.exile.contains(&g.find_object_by_stable_id(key).unwrap()));
                let ts = tokens(&g);
                if c.id == 43585 {
                    assert_eq!(ts.len(), n as usize);
                } else {
                    assert_eq!(ts.len(), 1);
                    assert_eq!(
                        (g.calculated_power(ts[0]), g.calculated_toughness(ts[0])),
                        (Some(n as i32), Some(n as i32))
                    );
                }
            }
        }
    }
}
fn enters(c: &Case) {
    for reduce in [false, true] {
        let mut g = game();
        let src = add(&mut g, &c.def, A, BF);
        let ty = if c.id == 21802 {
            CounterType::Oil
        } else {
            PLUS
        };
        let n = if c.id == 76471 { 4 } else { 1 };
        g.add_counters(src, ty, n);
        let d = body(3, 8, 8)
            .color_indicator(ColorSet::GREEN)
            .subtypes(vec![Subtype::Lhurgoyf])
            .build();
        let old = add(&mut g, &d, A, Zone::Stack);
        let stable = g.object(old).unwrap().stable_id;
        g.push_to_stack(StackEntry::new(old, A));
        pop(&mut g);
        let x = g.find_object_by_stable_id(stable).unwrap();
        let before = g.counter_count(src, ty);
        queue(&mut g, src, (c.id == 50979).then_some(Target::Player(B)));
        assert_eq!(g.stack.len(), 1);
        set(&mut g, x, if reduce { 1 } else { 7 }, 1);
        g.move_object_by_effect(x, Zone::Exile).unwrap();
        pop(&mut g);
        let p = if reduce { 1 } else { 7 };
        match c.id {
            50979 => assert_eq!(g.player(B).unwrap().life, 20 - p),
            29746 => assert_eq!(g.counter_count(src, ty), before + p as u32),
            76471 => assert_eq!(
                g.counter_count(src, ty),
                before + if reduce { 1 } else { 2 }
            ),
            _ => {
                assert_eq!(g.counter_count(src, ty), before + u32::from(!reduce));
                if c.id == 58262 {
                    assert_eq!(tokens(&g).len(), usize::from(!reduce));
                }
            }
        }
    }
}
fn copy(c: &Case) {
    let mut g = game();
    let src = add(&mut g, &c.def, A, BF);
    let x = add(&mut g, &body(1, 1, 2).build(), A, BF);
    let d = body(6, 5, 6)
        .supertypes(vec![Supertype::Legendary])
        .subtypes(vec![Subtype::Elf])
        .build();
    let donor = add(&mut g, &d, B, BF);
    copy_as(&mut g, x, donor);
    g.add_counters(x, PLUS, 2);
    assert_eq!(g.calculated_power(x), Some(7));
    g.mark_damage(x, 99);
    queue(&mut g, src, None);
    pop(&mut g);
    let ts = tokens(&g);
    assert_eq!(ts.len(), 1);
    let t = ts[0];
    assert_eq!(g.counter_count(t, PLUS), 0);
    if c.id == 44164 {
        assert_eq!(g.current_name(t).unwrap(), "Witness 1");
        assert_eq!(
            g.current_card_types(t).unwrap(),
            vec![CardType::Enchantment]
        );
    } else {
        assert_eq!(g.current_name(t), g.current_name(donor));
        assert!(g.current_has_subtype(t, Subtype::Elf));
        assert_eq!(
            g.calculated_power(t),
            Some(match c.id {
                31247 => 6,
                52111 => 2,
                _ => 1,
            })
        );
    }
}
fn mana(c: &Case) {
    let mut g = game();
    let src = add(&mut g, &c.def, A, BF);
    let make = |m: u32| {
        body(m, 1, m as i32)
            .card_types(vec![CardType::Artifact, CardType::Creature])
            .supertypes(vec![Supertype::Legendary])
            .flying()
            .build()
    };
    let x = add(&mut g, &make(1), A, BF);
    let donor = add(&mut g, &make(5), B, BF);
    copy_as(&mut g, x, donor);
    let small = add(&mut g, &make(4), A, GY);
    let key = g.object(small).unwrap().stable_id;
    let equal = add(&mut g, &make(5), A, GY);
    if c.id == 15890 {
        deck(&mut g, A);
    }
    g.mark_damage(x, 99);
    let dm = queue(
        &mut g,
        src,
        (c.id != 15890).then_some(Target::Object(small)),
    );
    if c.id != 15890 {
        assert!(!dm.candidates.contains(&Target::Object(equal)));
        assert_eq!(g.stack[0].targets, vec![Target::Object(small)]);
    }
    let mut dm = Pick {
        preferred: (c.id == 15890).then_some(small),
        ..Default::default()
    };
    resolve(&mut g, &mut dm);
    if c.id == 15890 {
        assert!(!dm.objects.contains(&equal));
    }
    let id = g.find_object_by_stable_id(key).unwrap();
    assert_eq!(
        g.object(id).unwrap().zone,
        if matches!(c.id, 12249 | 15890 | 56809) {
            Zone::Hand
        } else {
            BF
        }
    );
    assert!(g.player(A).unwrap().graveyard.contains(&equal));
}
fn dying(c: &Case) {
    for n in [2, 5] {
        let mut g = game();
        let src = add(&mut g, &c.def, A, BF);
        let x = if matches!(c.id, 4434 | 15717 | 30403 | 41109 | 45362 | 67463) {
            add(
                &mut g,
                &body(1, 1, 2).build(),
                if c.id == 15717 { B } else { A },
                BF,
            )
        } else {
            src
        };
        if matches!(c.id, 4434 | 15717 | 30403 | 41109) {
            assert!(g.attach_object_to_target(src, AttachmentTarget::Object(x)));
        }
        set(&mut g, x, n, 4);
        if matches!(c.id, 4434 | 30403) {
            change(&mut g, x, Modification::SetSubtypes(vec![Subtype::Elf]));
        }
        if c.id == 4434 && n == 5 {
            change(&mut g, x, Modification::SetSubtypes(vec![Subtype::Human]));
        }
        if c.id == 4205 {
            let walker = CardDefinitionBuilder::new(CardId::new(), "Observer")
                .card_types(vec![CardType::Planeswalker])
                .subtypes(vec![Subtype::Vraska])
                .loyalty(4)
                .build();
            add(&mut g, &walker, A, BF);
        }
        if c.id == 15013 {
            g.player_mut(A).unwrap().energy_counters = 3;
        }
        if matches!(c.id, 15717 | 41109 | 45362 | 51913) {
            deck(&mut g, if c.id == 15717 { B } else { A });
        }
        if c.id == 30403 {
            add(
                &mut g,
                &body(3, 2, 2).subtypes(vec![Subtype::Elf]).build(),
                A,
                Zone::Library,
            );
            add(&mut g, &body(2, 2, 2).build(), A, Zone::Library);
        }
        let mut can = None;
        let mut too_high = None;
        if matches!(c.id, 7514 | 23533 | 43577 | 55965) {
            let small = add(&mut g, &body(n as u32, n, 3).build(), A, GY);
            can = Some((small, g.object(small).unwrap().stable_id));
            too_high = Some(add(&mut g, &body(n as u32 + 1, n + 1, 3).build(), A, GY));
        }
        if c.id == 45362 {
            g.add_counters(x, PLUS, n as u32);
            g.mark_damage(x, 4);
            g.add_counters(x, CounterType::MinusOneMinusOne, n as u32);
        } else if c.id == 32860 {
            let helper = g.new_object_id();
            g.push_to_stack(StackEntry::ability(
                helper,
                B,
                vec![Effect::deal_damage(10, ChooseSpec::SpecificObject(x))],
            ));
            pop(&mut g);
        } else {
            g.mark_damage(x, 99);
        }
        if c.id == 67463 {
            let other = creature(&mut g, "Second", 3, 3);
            g.mark_damage(other, 99);
        }
        if c.id == 4434 && n == 2 {
            let mut q = TriggerQueue::new();
            check_and_apply_sbas(&mut g, &mut q).unwrap();
            try_drain_pending_trigger_events(&mut g, &mut q).unwrap();
            assert!(!g.battlefield.contains(&x));
            assert!(q.entries.is_empty());
            continue;
        }
        let t = can.map(|(id, _)| Target::Object(id));
        let mut dm = queue(
            &mut g,
            src,
            if matches!(c.id, 7514 | 23533) {
                t
            } else {
                None
            },
        );
        assert!(!g.battlefield.contains(&x));
        if c.id == 55965 {
            assert_eq!(g.stack.len(), 1, "initial death trigger");
            pop(&mut g);
            let mut q = TriggerQueue::new();
            try_drain_pending_trigger_events(&mut g, &mut q).unwrap();
            assert_eq!(
                q.entries.len(),
                1,
                "one reflexive trigger after exiling Scavengers"
            );
            dm.target = t;
            put_triggers_on_stack_with_dm(&mut g, &mut q, &mut dm).unwrap();
            assert_eq!(
                g.stack.len(),
                1,
                "reflexive trigger must target creature of mana value {n}"
            );
            let entry = &g.stack[0];
            assert_eq!(entry.targets, vec![t.unwrap()]);
            let (valid, _, fizzles) =
                ironsmith::game_loop::validate_stack_entry_targets(&g, entry).unwrap();
            assert!(!fizzles && valid.len() == 1, "lost legal target at power {n}");
        } else if c.id == 15013 {
            pop(&mut g);
            dm = queue(
                &mut g,
                src,
                if c.id == 15013 {
                    Some(Target::Player(B))
                } else {
                    t
                },
            );
        }
        if let Some(id) = too_high {
            assert!(!dm.candidates.contains(&Target::Object(id)));
        }
        pop(&mut g);
        let a = g.player(A).unwrap();
        let ts = tokens(&g);
        match c.id {
            4205 => assert_eq!(a.life, 20 + n),
            4434 => {
                assert_eq!(ts.len(), 1);
                assert!(g.current_has_subtype(ts[0], Subtype::Spirit));
            }
            7514 | 23533 | 43577 | 55965 => {
                let next = g.find_object_by_stable_id(can.unwrap().1).unwrap();
                assert!(g.battlefield.contains(&next));
                assert!(a.graveyard.contains(&too_high.unwrap()));
            }
            15013 | 32860 => assert_eq!(g.player(B).unwrap().life, 20 - n),
            15717 => assert_eq!(g.exile.len(), n as usize),
            25461 => {
                assert_eq!(ts.len(), 1);
                assert_eq!(g.counter_count(ts[0], PLUS), n as u32);
            }
            30403 => {
                assert_eq!(a.hand.len(), 1);
                assert!(g.current_has_subtype(a.hand[0], Subtype::Elf));
            }
            41109 => assert_eq!((a.life, a.hand.len()), (20 - n, n as usize)),
            45362 => assert_eq!((a.life, a.hand.len()), (19, 1)),
            51913 => assert_eq!(g.battlefield.len(), n as usize),
            67463 => {
                assert_eq!(ts.len(), 1);
                assert_eq!(
                    (g.calculated_power(ts[0]), g.calculated_toughness(ts[0])),
                    (Some(n + 3), Some(n + 3))
                );
            }
            _ => unreachable!(),
        }
    }
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "remember" => remember(c),
        "kill" => kill(c),
        "dying" => dying(c),
        "enter" => enters(c),
        "corpse" => corpse(c),
        "copy" => copy(c),
        "mana" => mana(c),
        _ => unreachable!(),
    }
}
