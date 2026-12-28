//! Resolve the same announced targets for each subset still legal. Shroud
//! keeps the objects in play so side effects and damage can be inspected.
use super::*;
use CardType::*;
use Target::{Object as O, Player as P};
use ironsmith::{
    AbilityKind, DecisionMaker, ManaCost, StackEntry, StaticAbility, Subtype, Target, TriggerEvent,
    TriggerQueue, Until,
    continuous::{ContinuousEffect, EffectTarget, Modification},
    decision::SelectFirstDecisionMaker as First,
    decisions::context::{BooleanContext, SelectObjectsContext},
    events::SpellCastEvent,
    game_loop::{
        build_target_assignments,
        extract_target_requirements_from_program_with_modes as requirements,
        put_triggers_on_stack_with_dm, resolve_stack_entry_with,
        validate_stack_entry_targets as validate,
    },
    game_state::TargetDistribution,
    object::AttachmentTarget,
};
const BF: Zone = Zone::Battlefield;
const GY: Zone = Zone::Graveyard;
const PLUS: CounterType = CounterType::PlusOnePlusOne;
const MINUS: CounterType = CounterType::MinusOneMinusOne;
struct Yes;
impl DecisionMaker for Yes {
    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        c.can_accept
    }
    fn decide_objects(&mut self, _: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
        c.candidates
            .iter()
            .filter(|x| x.legal)
            .take(c.min.max(1))
            .map(|x| x.id)
            .collect()
    }
}
fn solve(g: &mut GameState) {
    resolve_stack_entry_with(g, &mut Yes)
        .unwrap()
        .expect_complete();
    g.refresh_continuous_state().unwrap();
    g.update_cant_effects();
}
fn real(n: &str) -> CardDefinition {
    subject(&json!({"route":n.to_lowercase().replace(',',"").replace([' ','\''],"-"),"faces":[n]}))
        .remove(0)
}
fn card(g: &mut GameState, t: CardType, p: PlayerId, z: Zone) -> ObjectId {
    let mut d = CardDefinitionBuilder::new(CardId::new(), "Witness")
        .card_types(vec![t])
        .mana_cost(ManaCost::from_generic(2));
    if t == Creature {
        d = d
            .power_toughness(PowerToughness::fixed(3, 8))
            .subtypes(vec![Subtype::Werewolf]);
    }
    g.create_object_from_definition(&d.build(), p, z)
}
fn hide(g: &mut GameState, t: Target) {
    match t {
        P(p) => {
            g.create_object_from_definition(&real("Leyline of Sanctity"), p, BF);
        }
        O(x) if g.battlefield.contains(&x) => {
            let s = g.new_object_id();
            g.effect_store.continuous_effects.add_effect(
                ContinuousEffect::new(
                    s,
                    A,
                    EffectTarget::Specific(x),
                    Modification::AddAbility(StaticAbility::shroud()),
                )
                .until(Until::EndOfTurn),
            );
        }
        O(x) => {
            g.move_object_by_effect(x, Zone::Exile).unwrap();
        }
    }
    g.refresh_continuous_state().unwrap();
}
fn stage(
    g: &mut GameState,
    d: &CardDefinition,
    t: Vec<Target>,
    idx: usize,
    modes: Option<Vec<usize>>,
    x: u32,
    divide: bool,
) -> ObjectId {
    let spell = d.spell_effect.is_some();
    let src = g.create_object_from_definition(d, A, if spell { Zone::Stack } else { BF });
    let (mut e, p) = if spell {
        (StackEntry::new(src, A), d.spell_effect.clone().unwrap())
    } else {
        let (i, p) = d
            .abilities
            .iter()
            .enumerate()
            .filter_map(|(i, a)| match &a.kind {
                AbilityKind::Triggered(a) => Some((i, a.effects.clone())),
                AbilityKind::Activated(a) => Some((i, a.effects.clone())),
                _ => None,
            })
            .nth(idx)
            .unwrap();
        (
            StackEntry::ability(src, A, p.clone()).with_ability_index(i),
            p,
        )
    };
    if d.card.subtypes.contains(&Subtype::Adventure) {
        e = e.with_casting_method(ironsmith::CastingMethod::SplitOtherHalf);
    }
    e.chosen_modes = modes;
    if x > 0 {
        g.object_mut(src).unwrap().x_value = Some(x);
        e = e.with_x(x);
    }
    let r = requirements(g, &p, A, Some(src), e.chosen_modes.as_deref());
    if d.card.name == "Curtains' Call" {
        assert!(build_target_assignments(&r, &t[..1], 0).is_err());
    }
    e.target_assignments = build_target_assignments(&r, &t, 0).expect("announced targets");
    if divide {
        e.target_distributions.push(TargetDistribution {
            spec: r[0].spec.clone(),
            range: 0..2,
            allocations: vec![(t[0], 1), (t[1], 1)],
        });
    }
    e.targets = t;
    g.push_to_stack(e);
    src
}
fn many(c: &Case, empty: bool) {
    let mut g = game();
    for d in &c.faces {
        g.register_linked_face_definition(d);
    }
    for _ in 0..3 {
        card(&mut g, Instant, A, Zone::Library);
    }
    let a = card(&mut g, Creature, A, BF);
    let b = card(&mut g, Creature, B, BF);
    let d = match c.id {
        3353 | 5937 | 9505 | 9506 | 28856 | 48574 => &c.faces[1],
        7864 | 24375 => &c.faces[0],
        _ => &c.def,
    };
    let ts = if empty {
        vec![]
    } else {
        match c.id {
            2419 | 7726 => vec![O(b), P(B)],
            7864 | 57002 => vec![
                O(card(&mut g, Land, A, BF)),
                O(card(&mut g, Land, if c.id == 57002 { A } else { B }, BF)),
            ],
            14257 => vec![
                O(card(&mut g, Artifact, B, BF)),
                O(card(&mut g, Enchantment, B, BF)),
            ],
            15377 => vec![P(B), O(a)],
            24375 => vec![O(card(&mut g, Creature, A, GY)), O(a)],
            28496 | 40726 => vec![O(a), P(B)],
            48574 | 75221 => vec![
                O(card(&mut g, Creature, A, GY)),
                O(card(&mut g, Creature, A, GY)),
            ],
            65689 => {
                let art = card(&mut g, Artifact, A, BF);
                g.tap(art);
                vec![O(art), O(b)]
            }
            69730 => vec![O(card(&mut g, Creature, B, BF)), O(b)],
            _ => vec![O(a), O(b)],
        }
    };
    if c.id == 43417 {
        card(&mut g, Artifact, A, BF);
    }
    if c.id == 28856 {
        for x in [a, b] {
            g.add_counters(x, MINUS, 1);
        }
    }
    if matches!(c.id, 5464 | 2419) {
        let walker = real(if c.id == 5464 {
            "Basri, Devoted Paladin"
        } else {
            "Angrath, Minotaur Pirate"
        });
        g.create_object_from_definition(&walker, A, Zone::Library);
    }
    let mode = match c.id {
        296 => Some(vec![2]),
        14257 | 63583 | 75544 => Some(vec![0, 1]),
        26678 | 65943 | 65944 => Some(vec![0]),
        _ => None,
    };
    let src = stage(
        &mut g,
        d,
        ts.clone(),
        0,
        mode,
        if matches!(c.id, 15377 | 41948 | 75221) {
            2
        } else {
            0
        },
        c.id == 296,
    );
    let sid = g.object(src).unwrap().stable_id;
    for mask in 0..if empty { 1 } else { 4 } {
        let mut h = g.clone();
        let ok = |i: usize| !empty && mask & (1 << i) == 0;
        for (i, &t) in ts.iter().enumerate() {
            if !ok(i) {
                if matches!(c.id, 55168 | 55170 | 55172) {
                    let O(id) = t else { unreachable!() };
                    h.move_object_by_effect(id, Zone::Exile).unwrap();
                } else if c.id == 28856 {
                    let O(id) = t else { unreachable!() };
                    h.remove_counters(id, MINUS, 1, None, None).unwrap();
                } else {
                    hide(&mut h, t);
                }
            }
        }
        let fail = mask == 3;
        assert_eq!(
            validate(&h, h.stack.last().unwrap()).unwrap().2,
            fail,
            "mask {mask}"
        );
        solve(&mut h);
        let pa = h.player(A).unwrap();
        let pb = h.player(B).unwrap();
        let id = |i: usize| match ts[i] {
            O(x) => x,
            _ => unreachable!(),
        };
        let zone = || {
            h.object(h.find_object_by_stable_id(sid).unwrap())
                .unwrap()
                .zone
        };
        match c.id {
            296 | 5464 => {
                for (i, t) in [a, b].into_iter().enumerate() {
                    assert_eq!(h.counter_count(t, PLUS), u32::from(ok(i)));
                }
                if c.id == 5464 {
                    assert_eq!(pa.hand.len(), usize::from(!fail));
                }
            }
            2419 => {
                assert_eq!(h.battlefield.contains(&b), !ok(0));
                assert_eq!(pb.life, if ok(1) { 17 } else { 20 });
                assert_eq!(pa.hand.len(), usize::from(!fail));
            }
            3353 | 5937 => {
                for (i, t) in [a, b].into_iter().enumerate() {
                    assert_eq!(
                        if c.id == 3353 {
                            h.is_tapped(t)
                        } else {
                            !h.can_block(t)
                        },
                        ok(i)
                    );
                }
                assert_eq!(zone(), if fail { GY } else { Zone::Exile });
            }
            7726 => {
                assert_eq!(h.current_controller(b), Some(if ok(0) { A } else { B }));
                assert_eq!(pb.life, if ok(1) { 18 } else { 20 });
            }
            7864 | 14257 | 14879 | 28856 | 57002 => {
                for i in 0..2 {
                    assert_eq!(
                        h.battlefield.contains(&id(i)),
                        !ok(i),
                        "mask {mask} index {i}"
                    );
                }
                if c.id == 57002 {
                    assert!(h.battlefield.contains(&src));
                    assert_eq!(pa.hand.len(), usize::from(ok(0)) + usize::from(ok(1)));
                }
            }
            9505 | 9506 => {
                assert_eq!(h.damage_on(b), if mask == 0 { 3 } else { 0 });
                assert_eq!(h.battlefield.contains(&a), !ok(0));
            }
            15377 => {
                assert_eq!(
                    h.battlefield
                        .iter()
                        .filter(|&&x| h.object(x).unwrap().kind == ironsmith::ObjectKind::Token)
                        .count(),
                    if ok(0) { 2 } else { 0 }
                );
            }
            23337 | 23338 => {
                assert_eq!(h.counter_count(a, PLUS), u32::from(ok(0)));
                assert_eq!(h.must_block_attacker(b, a), ok(1), "mask {mask}");
            }
            24375 => {
                assert_eq!(h.counter_count(a, PLUS), if mask == 0 { 3 } else { 0 });
                assert!(!pa.graveyard.contains(&id(0)));
            }
            26678 => assert_eq!(h.damage_on(b), if mask == 0 { 3 } else { 0 }),
            28496 => assert_eq!(pb.life, if mask == 0 { 17 } else { 20 }),
            40726 => {
                assert_eq!(h.counter_count(a, MINUS), u32::from(ok(0)));
                assert_eq!(pb.life, if ok(1) { 17 } else { 20 });
            }
            41948 => {
                for i in 0..2 {
                    assert_eq!(h.damage_on(id(i)), if ok(i) { 4 } else { 0 });
                }
            }
            43417 => {
                let n = h
                    .battlefield
                    .iter()
                    .filter(|&&i| {
                        h.current_controller(i) == Some(A) && h.current_has_card_type(i, Artifact)
                    })
                    .count() as i32;
                assert_eq!(h.current_power(a), Some(3 + if ok(0) { n } else { 0 }));
                assert_eq!(h.current_toughness(b), Some(8 - if ok(1) { n } else { 0 }));
            }
            48574 | 75221 => {
                assert_eq!(pa.hand.len(), usize::from(ok(0)) + usize::from(ok(1)));
                assert_eq!(zone(), if fail { GY } else { Zone::Exile });
                if c.id == 48574 {
                    assert_eq!((pa.life, pb.life), if fail { (20, 20) } else { (24, 24) });
                }
            }
            53217 => {
                assert_eq!(pa.hand.len(), usize::from(!fail));
                for i in 0..2 {
                    assert_eq!(h.is_tapped(id(i)), ok(i));
                }
            }
            54802 => {
                assert_eq!(h.current_toughness(a), Some(if ok(0) { 10 } else { 8 }));
                assert_eq!(h.current_power(b), Some(if ok(1) { 1 } else { 3 }));
            }
            55168 | 55170 | 55172 => {
                assert_eq!(pa.hand.len(), usize::from(ok(0)));
                assert_eq!(pb.hand.len(), usize::from(ok(1)));
            }
            55356 => {
                for i in 0..2 {
                    assert_eq!(h.current_power(id(i)), Some(if ok(i) { -10 } else { 3 }));
                }
            }
            57492 => {
                assert_eq!(h.damage_on(a), if ok(0) { 3 } else { 0 });
                assert_eq!(h.damage_on(b), if mask == 0 { 3 } else { 0 });
            }
            63583 => {
                assert_eq!(h.current_power(a), Some(if ok(0) { 2 } else { 3 }));
                assert_eq!(h.counter_count(b, PLUS), u32::from(ok(1)));
            }
            65689 => {
                assert_eq!(h.is_tapped(id(0)), !ok(0));
                assert_eq!(h.is_tapped(b), ok(1));
                assert_eq!(pa.life, if fail { 20 } else { 22 });
            }
            65943 | 65944 => {
                assert_eq!(h.current_power(a), Some(if ok(0) { 4 } else { 3 }));
                assert_eq!(
                    (h.damage_on(a), h.damage_on(b)),
                    if mask == 0 { (3, 4) } else { (0, 0) },
                    "mask {mask}"
                );
            }
            69730 => assert_eq!(
                h.damage_on(id(0)) + h.damage_on(b),
                if fail { 0 } else { 5 }
            ),
            75544 => {
                assert_eq!(h.is_tapped(a), ok(0));
                assert_eq!(h.damage_on(b), if ok(1) { 2 } else { 0 });
            }
            _ => unreachable!(),
        }
    }
}
fn single(c: &Case, empty: bool, last: bool) {
    let mut g = game();
    for d in &c.faces {
        g.register_linked_face_definition(d);
    }
    for p in [A, B] {
        for _ in 0..4 {
            card(&mut g, Instant, p, Zone::Library);
        }
    }
    let a = card(&mut g, Creature, A, BF);
    let b = card(&mut g, Creature, B, BF);
    let d = match c.id {
        7784 | 9853 | 32803 => &c.faces[1],
        9852 | 16571 => &c.faces[0],
        _ => &c.def,
    };
    if matches!(c.id, 9853 | 42287) {
        for _ in 0..3 {
            card(&mut g, Instant, B, Zone::Hand);
        }
    }
    if c.id == 22928 {
        for _ in 0..2 {
            card(&mut g, Instant, A, Zone::Hand);
        }
    }
    if c.id == 19457 {
        card(&mut g, Creature, A, GY);
    }
    if c.id == 10756 {
        g.create_object_from_definition(&real("Chandra, Flame's Fury"), A, Zone::Library);
    }
    if c.id == 22063 {
        g.create_object_from_definition(&real("Forest"), A, Zone::Library);
    }
    if c.id == 40654 {
        g.add_counters(a, PLUS, 1);
    }
    if c.id == 16571 {
        g.tap(b);
    }
    let target = match c.id {
        9853 | 10756 | 22063 | 22847 | 24551 | 42287 | 57267 => P(B),
        10828 if last => P(B),
        3659 | 16822 => O(card(&mut g, Artifact, B, BF)),
        19457 | 54958 | 58413 | 64696 => O(card(&mut g, Creature, A, GY)),
        40654 | 74593 => O(a),
        _ => O(b),
    };
    let idx = match c.id {
        1328 => 1,
        10828 => {
            if last {
                2
            } else {
                1
            }
        }
        _ => 0,
    };
    let src = stage(
        &mut g,
        d,
        if empty { vec![] } else { vec![target] },
        idx,
        None,
        if c.id == 16822 { 2 } else { 0 },
        false,
    );
    let sid = g.object(src).unwrap().stable_id;
    for ok in if empty { vec![true] } else { vec![false, true] } {
        let mut h = g.clone();
        if !ok {
            hide(&mut h, target);
        }
        assert_eq!(validate(&h, h.stack.last().unwrap()).unwrap().2, !ok);
        solve(&mut h);
        let pa = h.player(A).unwrap();
        let pb = h.player(B).unwrap();
        let n = usize::from(ok);
        let count = h
            .battlefield
            .iter()
            .filter(|&&x| h.object(x).unwrap().kind == ironsmith::ObjectKind::Token)
            .count();
        match c.id {
            1328 => {
                assert_eq!(pb.life, if ok { 22 } else { 20 });
                assert_eq!(h.battlefield.contains(&b), !ok);
            }
            1329 => {
                assert_eq!(pa.life, if ok { 22 } else { 20 });
                assert_eq!(h.counter_count(b, PLUS), if !empty && ok { 2 } else { 0 });
            }
            3659 => assert_eq!(count, 2 * n),
            7784 => {
                assert_eq!(h.can_prevent_damage(), !ok);
                assert_eq!(h.damage_on(b), 2 * n as u32);
            }
            9852 => {
                assert_eq!(pb.life, 20 - n as i32);
                assert_eq!(h.damage_on(b), n as u32);
            }
            9853 => {
                assert_eq!(pb.hand.len(), 3 - 2 * n);
                assert_eq!(pb.life, 20 - 3 * n as i32);
            }
            10756 => {
                assert_eq!(pb.life, 20 - 2 * n as i32);
                assert_eq!(h.damage_on(b), 2 * n as u32);
                assert_eq!(pa.hand.len(), n);
            }
            10828 => {
                assert_eq!(pb.life, 20 - if last { 10 } else { 2 } * n as i32);
                assert_eq!(h.damage_on(b), if last { 10 } else { 4 } * n as u32);
            }
            16571 | 45248 | 53216 => assert_eq!(pa.hand.len(), n),
            16822 => assert_eq!(pb.life, 20 - 2 * n as i32),
            19457 => assert_eq!(pa.hand.len(), 2 * n),
            22063 => {
                assert_eq!(pa.library.len(), 5 - n);
                assert_eq!(pb.life, 20 - n as i32);
            }
            22847 | 24551 | 57267 => {
                let k = if c.id == 57267 { 3 * n } else { n };
                assert_eq!((pa.hand.len(), pb.hand.len()), (k, k));
            }
            22928 => {
                assert_eq!(pa.library.len(), 4 - 2 * n);
                assert_eq!(pa.hand.len(), 2);
                assert_eq!(h.damage_on(b), 2 * n as u32);
            }
            32803 | 54958 => assert_eq!(count, n),
            40654 => assert_eq!(h.battlefield.contains(&b), !ok),
            42287 => assert_eq!((pa.hand.len(), pb.hand.len()), (2 * n, 3 - 2 * n)),
            58413 => {
                assert_eq!(pa.life, 20 - 2 * n as i32);
                assert_eq!(
                    h.object(h.find_object_by_stable_id(sid).unwrap())
                        .unwrap()
                        .zone,
                    if ok { Zone::Exile } else { GY }
                );
            }
            64696 => assert_eq!(pa.life, 20 + 3 * n as i32),
            74593 => assert_eq!(h.object_has_ability(a, &StaticAbility::trample()), ok),
            _ => unreachable!(),
        }
    }
}
fn captured(c: &Case) {
    let mut g = game();
    g.turn.active_player = B;
    let [x, y, z] = [0, 1, 2].map(|_| card(&mut g, Creature, B, BF));
    let mut sources = vec![];
    for x in [x, y] {
        let aura = g.create_object_from_definition(&c.def, A, BF);
        assert!(g.attach_object_to_target(aura, AttachmentTarget::Object(x)));
        sources.push(aura);
    }
    for multiple in [false, true] {
        let mut h = g.clone();
        let d = real(if multiple {
            "Seeds of Strength"
        } else {
            "Giant Growth"
        });
        let spell = h.create_object_from_definition(&d, B, Zone::Stack);
        let mut e =
            StackEntry::new(spell, B).with_targets(vec![O(z); if multiple { 3 } else { 1 }]);
        let r = requirements(&h, d.spell_effect.as_ref().unwrap(), B, Some(spell), None);
        e.target_assignments = build_target_assignments(&r, &e.targets, 0).unwrap();
        h.push_to_stack(e);
        let ev = TriggerEvent::new_with_provenance(
            SpellCastEvent::from_completed_cast(spell, B, Zone::Hand, &h),
            Default::default(),
        );
        let mut q = TriggerQueue::new();
        q.entries.extend(ironsmith::check_triggers(&h, &ev));
        assert_eq!(q.entries.len(), if multiple { 0 } else { 2 });
        put_triggers_on_stack_with_dm(&mut h, &mut q, &mut First).unwrap();
        if multiple {
            solve(&mut h);
            assert_eq!(h.current_power(z), Some(6));
            continue;
        }
        for reverse in [true, false] {
            let mut j = h.clone();
            if reverse {
                j.stack.swap(1, 2);
            }
            for _ in 0..2 {
                let id = j.stack.last().unwrap().object_id;
                let dest = [x, y][sources.iter().position(|&s| s == id).unwrap()];
                solve(&mut j);
                assert_eq!(j.stack[0].targets, vec![O(dest)]);
            }
            let O(dest) = j.stack[0].targets[0] else {
                unreachable!()
            };
            solve(&mut j);
            assert_eq!(j.current_power(dest), Some(6));
            assert_eq!(j.current_power(z), Some(3));
        }
    }
}
fn redirect(c: &Case) {
    let mut g = game();
    let receiver = card(&mut g, Creature, A, BF);
    let d = real("Warrior en-Kor");
    let victim = g.create_object_from_definition(&d, A, BF);
    for _ in 0..4 {
        card(&mut g, Instant, A, Zone::Library);
    }
    let amount = match c.id {
        45447 => 2,
        51538 => 4,
        _ => 1,
    };
    stage(
        &mut g,
        &c.def,
        vec![O(victim)],
        0,
        None,
        if c.id == 45447 { 2 } else { 0 },
        false,
    );
    for redirected in [false, true] {
        let mut h = g.clone();
        if redirected {
            let p = d
                .abilities
                .iter()
                .find_map(|a| match &a.kind {
                    AbilityKind::Activated(a) => Some(a.effects.clone()),
                    _ => None,
                })
                .unwrap();
            for _ in 0..amount {
                h.push_to_stack(
                    StackEntry::ability(victim, A, p.clone()).with_targets(vec![O(receiver)]),
                );
                solve(&mut h);
            }
        }
        // Change control after the redirection effect has been set up to
        // distinguish the original target's controller from the recipient's.
        let src = h.new_object_id();
        h.push_to_stack(StackEntry::ability(
            src,
            B,
            vec![ironsmith::Effect::gain_control_with_duration(
                ironsmith::ChooseSpec::SpecificObject(receiver),
                Until::Forever,
            )],
        ));
        solve(&mut h);
        assert_eq!(h.current_controller(receiver), Some(B));
        solve(&mut h);
        assert_eq!(h.damage_on(receiver), if redirected { amount } else { 0 });
        assert_eq!(h.damage_on(victim), if redirected { 0 } else { amount });
        match c.id {
            426 => assert!(
                h.battlefield
                    .iter()
                    .any(|&i| h.current_has_subtype(i, Subtype::Squirrel)
                        && h.current_controller(i) == Some(A)),
                "redirected {redirected}"
            ),
            45447 => assert_eq!(
                h.player(A).unwrap().hand.len(),
                2,
                "redirected {redirected}"
            ),
            51538 => assert!(
                !h.can_be_regenerated(victim) && h.can_be_regenerated(receiver),
                "redirected {redirected}"
            ),
            61204 => assert!(
                !h.can_block(victim) && h.can_block(receiver),
                "redirected {redirected}"
            ),
            _ => unreachable!(),
        }
    }
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "single" => {
            single(c, false, false);
            if c.id == 10828 {
                single(c, false, true);
            }
            if matches!(c.id, 1329 | 54958 | 64696 | 74593) {
                single(c, true, false);
            }
        }
        "dual" => {
            many(c, false);
            if c.id == 48574 {
                many(c, true);
            }
        }
        "redirect" if matches!(c.id, 9797 | 9799) => captured(c),
        "redirect" => redirect(c),
        _ => unreachable!(),
    }
}
