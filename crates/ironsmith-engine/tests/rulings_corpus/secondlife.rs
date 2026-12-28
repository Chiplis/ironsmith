//! Verify the identity and controller of the returned card, including further deaths.
use super::*;
use CounterType::{Charge, MinusOneMinusOne as M, PlusOnePlusOne as P};
use Zone::{Battlefield as F, Exile as X, Graveyard as G, Hand as H};
use ironsmith::{
    Ability, AbilityKind, ChooseSpec, ColorSet, DecisionMaker, Effect, EffectContext,
    EffectExecutor, ObjectFilter, ObjectKind, StackEntry, StaticAbility, Step, Subtype, Target,
    TriggerQueue, Until,
    continuous::{ContinuousEffect, EffectTarget, Modification},
    decision::SelectFirstDecisionMaker as First,
    decisions::context::BooleanContext,
    effects::{ApplyContinuousEffect, DealDamageEffect, DestroyEffect, RuntimeModification},
    game_loop::{
        check_and_apply_sbas, put_triggers_on_stack_with_dm, resolve_stack_entry_with,
        try_drain_pending_trigger_events,
    },
    ids::StableId,
    object::AttachmentTarget::Object,
};
struct Pick(bool);
impl DecisionMaker for Pick {
    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        self.0 && c.can_accept
    }
}
fn pop(g: &mut GameState) {
    resolve_stack_entry_with(g, &mut First)
        .unwrap()
        .expect_complete();
}
fn finish(g: &mut GameState) {
    for _ in 0..g.stack.len() {
        pop(g)
    }
}
fn drain(g: &mut GameState) -> usize {
    let mut q = TriggerQueue::new();
    check_and_apply_sbas(g, &mut q).unwrap();
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    let n = q.entries.len();
    put_triggers_on_stack_with_dm(g, &mut q, &mut First).unwrap();
    n
}
fn end(g: &mut GameState) {
    g.turn.phase = Phase::Ending;
    g.turn.step = Some(Step::End);
    let mut q = TriggerQueue::new();
    ironsmith::generate_and_queue_step_triggers(g, &mut q);
    put_triggers_on_stack_with_dm(g, &mut q, &mut First).unwrap();
}
fn fixture(route: &str, name: &str) -> CardDefinition {
    subject(&serde_json::json!({"route":route,"faces":[name]})).remove(0)
}
fn body() -> CardDefinitionBuilder {
    CardDefinitionBuilder::new(CardId::new(), "Witness")
        .card_types(vec![CardType::Creature])
        .color_indicator(ColorSet::WHITE)
        .power_toughness(PowerToughness::fixed(3, 5))
}
fn put(g: &mut GameState, d: &CardDefinition, p: PlayerId) -> ObjectId {
    g.create_object_from_definition(d, p, F)
}
fn key(g: &GameState, x: ObjectId) -> StableId {
    g.object(x).unwrap().stable_id
}
fn at(g: &GameState, k: StableId, z: Zone) -> ObjectId {
    let id = g.find_object_by_stable_id(k).unwrap();
    assert_eq!(g.object(id).unwrap().zone, z);
    id
}
fn all(g: &mut GameState) {
    let src = g.new_object_id();
    g.push_to_stack(StackEntry::ability(
        src,
        A,
        vec![Effect::destroy_all(ObjectFilter::permanent())],
    ));
    pop(g);
}
fn register(g: &mut GameState, c: &Case) {
    for d in &c.faces {
        g.register_linked_face_definition(d)
    }
}
fn change(g: &mut GameState, x: ObjectId, m: Modification) {
    let src = g.new_object_id();
    g.effect_store.continuous_effects.add_effect(
        ContinuousEffect::new(src, A, EffectTarget::Specific(x), m).until(Until::EndOfTurn),
    );
    g.refresh_continuous_state().unwrap();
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
fn destroy(g: &mut GameState, x: ObjectId) {
    DestroyEffect::with_spec(ChooseSpec::SpecificObject(x))
        .execute(g, &mut EffectContext::new_default(x, A))
        .unwrap();
}
fn hit(g: &mut GameState, s: ObjectId, x: ObjectId, n: i32) {
    let p = g.current_controller(s).unwrap();
    DealDamageEffect::new(n, ChooseSpec::SpecificObject(x))
        .execute(g, &mut EffectContext::new_default(s, p))
        .unwrap();
}
fn program(g: &mut GameState, c: &Case, targets: &[ObjectId]) {
    let mut e = if matches!(c.id, 2614 | 10260 | 53843 | 55528 | 68882 | 27906) {
        let s = put(g, &c.def, A);
        let p = c
            .def
            .abilities
            .iter()
            .find_map(|a| match &a.kind {
                AbilityKind::Triggered(t) if c.id == 53843 => Some(t.effects.clone()),
                AbilityKind::Activated(t) if c.id != 53843 => Some(t.effects.clone()),
                _ => None,
            })
            .unwrap();
        if c.id == 55528 {
            g.move_object_by_effect(s, G).unwrap();
        }
        StackEntry::ability(s, A, p)
    } else {
        let s = g.create_object_from_definition(&c.def, A, Zone::Stack);
        StackEntry::new(s, A)
    };
    if c.id == 73074 {
        e.chosen_modes = Some(vec![0]);
    }
    g.push_to_stack(e.with_targets(targets.iter().copied().map(Target::Object).collect()));
}
fn once(c: &Case) {
    let mut g = game();
    register(&mut g, c);
    let x = put(&mut g, &body().build(), A);
    let k = key(&g, x);
    let token = matches!(c.id, 28216 | 47723 | 73074);
    if token {
        g.object_mut(x).unwrap().kind = ObjectKind::Token;
    }
    if c.id == 68882 {
        g.add_counters(x, Charge, 1).unwrap();
    }
    program(&mut g, c, &[x]);
    if c.id == 40505 {
        let mut h = g.clone();
        h.move_object_by_effect(x, X).unwrap();
        pop(&mut h);
        assert_eq!(h.player(A).unwrap().life, 20);
    }
    if c.id == 68882 {
        let mut h = g.clone();
        h.remove_counters(x, Charge, 1, None, None).unwrap();
        pop(&mut h);
        destroy(&mut h, x);
        assert_eq!(drain(&mut h), 0);
        at(&h, k, G);
    }
    pop(&mut g);
    if matches!(c.id, 40505 | 40507) {
        assert_eq!(g.player(A).unwrap().life, 18);
    }
    if c.id == 68882 {
        g.remove_counters(x, Charge, 1, None, None).unwrap();
    }
    destroy(&mut g, x);
    assert_eq!(drain(&mut g), 1);
    if c.id == 53843 {
        let mut h = g.clone();
        let y = at(&h, k, G);
        h.move_object_by_effect(y, X).unwrap();
        pop(&mut h);
        at(&h, k, X);
    }
    pop(&mut g);
    if token {
        assert!(g.find_object_by_stable_id(k).is_none());
        return;
    }
    if c.id == 68882 {
        at(&g, k, H);
        return;
    }
    let y = at(&g, k, F);
    assert_ne!(x, y);
    assert_eq!(g.is_tapped(y), matches!(c.id, 160 | 40505 | 40507 | 64207));
    if matches!(c.id, 2614 | 10250 | 10260 | 53843) {
        assert_eq!(g.counter_count(y, M), 1);
        g.remove_counters(y, M, 1, None, None).unwrap();
    }
    assert_eq!(g.current_power(y), Some(3));
    destroy(&mut g, y);
    assert_eq!(drain(&mut g), 0);
    at(&g, k, G);
}
fn aura(c: &Case) {
    let lion = c.id < 10000;
    for legal in [true, false] {
        let mut g = game();
        let d = if lion {
            body().build()
        } else {
            fixture("forest", "Forest")
        };
        let host = put(&mut g, &d, if legal { A } else { B });
        let token = matches!(c.id, 8753 | 29961 | 46633);
        let copied = matches!(c.id, 8752 | 29963 | 46632);
        let x = if copied {
            let donor = put(&mut g, &c.def, B);
            let x = put(&mut g, &body().build(), A);
            copy_as(&mut g, x, donor);
            x
        } else if matches!(c.id, 8754 | 29966 | 46635) {
            let x = put(&mut g, &c.def, B);
            change(&mut g, x, Modification::ChangeController(A));
            assert_eq!(g.current_controller(x), Some(A));
            x
        } else {
            put(&mut g, &c.def, A)
        };
        if token {
            g.object_mut(x).unwrap().kind = ObjectKind::Token;
        }
        let k = key(&g, x);
        destroy(&mut g, x);
        assert_eq!(drain(&mut g), 1);
        assert_eq!(g.stack.last().unwrap().controller, A, "death trigger uses last controller");
        pop(&mut g);
        if token {
            assert!(g.find_object_by_stable_id(k).is_none());
            continue;
        }
        if !legal {
            at(&g, k, G);
            continue;
        }
        let y = at(&g, k, F);
        assert_eq!(g.current_controller(y), Some(A));
        assert_eq!(g.object(y).unwrap().attached_to, Some(Object(host)));
        assert!(g.current_has_subtype(y, Subtype::Aura));
        assert_eq!(
            g.current_card_types(y).unwrap(),
            vec![CardType::Enchantment]
        );
        if copied {
            assert_eq!(g.current_name(y).unwrap(), "Witness");
            assert_eq!(g.current_colors(y), Some(ColorSet::WHITE));
            assert!(g.current_abilities(y).unwrap().len() >= 2);
        }
    }
}
fn attached(c: &Case) {
    let mut g = game();
    register(&mut g, c);
    let d = if c.id == 71403 {
        body()
            .with_ability(Ability::static_ability(
                StaticAbility::enters_with_counters(P, 2),
            ))
            .build()
    } else {
        body().build()
    };
    let x = put(&mut g, &d, if c.id == 71406 { B } else { A });
    let k = key(&g, x);
    if c.id == 2395 {
        program(&mut g, c, &[x]);
        destroy(&mut g, x);
        pop(&mut g);
        assert_eq!(drain(&mut g), 0);
        assert_eq!(g.player(A).unwrap().graveyard.len(), 2);
        assert!(g.player(A).unwrap().hand.is_empty());
        return;
    }
    if c.id == 35498 {
        g.object_mut(x).unwrap().owner = B;
    }
    let token = matches!(c.id, 42411 | 71401);
    if token {
        g.object_mut(x).unwrap().kind = ObjectKind::Token;
    }
    let s = put(&mut g, &c.def, A);
    let sk = key(&g, s);
    assert!(g.attach_object_to_target(s, Object(x)));
    if c.id == 35499 {
        change(&mut g, x, Modification::ChangeController(B));
        assert_eq!(drain(&mut g), 0);
        at(&g, sk, G);
        at(&g, k, F);
        return;
    }
    if c.id == 71402 {
        let t = put(&mut g, &c.def, B);
        assert!(g.attach_object_to_target(t, Object(x)));
    }
    let mut gear = None;
    if c.id == 71405 {
        g.add_counters(x, Charge, 3).unwrap();
        let t = put(&mut g, &fixture("bonesplitter", "Bonesplitter"), A);
        assert!(g.attach_object_to_target(t, Object(x)));
        gear = Some(t);
    }
    if c.id == 35497 {
        all(&mut g);
    } else {
        destroy(&mut g, x);
    }
    assert_eq!(drain(&mut g), if c.id == 71402 { 2 } else { 1 });
    at(&g, sk, G);
    finish(&mut g);
    if token {
        assert!(g.find_object_by_stable_id(k).is_none());
        return;
    }
    let y = at(&g, k, F);
    assert_eq!(
        g.current_controller(y),
        Some(if c.id == 71402 { B } else { A })
    );
    if matches!(c.id, 35497 | 35498) {
        let a = at(&g, sk, F);
        assert_eq!(g.current_name(a).unwrap(), "Atzal, Cave of Eternity");
    } else {
        at(&g, sk, G);
        assert_eq!(g.counter_count(y, P), if c.id == 71403 { 3 } else { 1 });
    }
    if let Some(t) = gear {
        assert_eq!(g.counter_count(y, Charge), 0);
        assert!(g.object(t).unwrap().attached_to.is_none());
    }
}
fn delayed(c: &Case) {
    for gone in [false, true] {
        let mut g = game();
        register(&mut g, c);
        let copy = matches!(c.id, 19501 | 39781);
        let x = if copy {
            let d = put(&mut g, &c.def, B);
            let x = put(&mut g, &body().build(), A);
            copy_as(&mut g, x, d);
            x
        } else {
            put(&mut g, &c.def, A)
        };
        if matches!(c.id, 34604 | 43269 | 39779 | 65961) {
            g.object_mut(x).unwrap().owner = B;
        }
        if matches!(c.id, 40891 | 40893) {
            g.add_counters(x, P, 1).unwrap();
        }
        let k = key(&g, x);
        destroy(&mut g, x);
        assert_eq!(drain(&mut g), 1);
        let y = at(&g, k, G);
        if matches!(c.id, 65961 | 65962) {
            assert_eq!(g.stack[0].controller, A);
            super::myriad::fund(&mut g, "1b");
            resolve_stack_entry_with(&mut g, &mut Pick(!gone))
                .unwrap()
                .expect_complete();
            if gone {
                at(&g, k, G);
                assert_eq!(drain(&mut g), 0);
            } else {
                let z = at(&g, k, F);
                assert!(g.is_tapped(z));
                assert_eq!(
                    g.current_controller(z),
                    Some(if c.id == 65961 { B } else { A })
                );
            }
            continue;
        }
        let now = matches!(c.id, 3796 | 19501);
        if !now {
            pop(&mut g);
            at(&g, k, G);
            end(&mut g);
            assert_eq!(g.stack.len(), 1);
        }
        if gone {
            let ex = g.move_object_by_effect(y, X).unwrap();
            g.move_object_by_effect(ex, G).unwrap();
        }
        pop(&mut g);
        if matches!(c.id, 34604 | 43269) {
            assert_eq!(g.pending_step_skips(A, Step::Draw), 1);
            assert_eq!(g.pending_step_skips(B, Step::Draw), 0);
        }
        if gone || copy {
            at(&g, k, G);
        } else {
            let z = at(&g, k, F);
            assert_eq!(
                g.current_controller(z),
                Some(if matches!(c.id, 34604 | 43269) { B } else { A })
            );
            if c.id == 39779 {
                assert_eq!(g.current_name(z).unwrap(), "Unhallowed Cathar");
            }
        }
    }
}
fn damage(c: &Case) {
    let mut g = game();
    register(&mut g, c);
    if c.id == 27906 {
        let t = creature(&mut g, "Fighter", 1, 8);
        let x = put(&mut g, &c.def, A);
        super::myriad::fund(&mut g, "2");
        let action = ironsmith::compute_legal_actions(&g, A).unwrap().into_iter()
            .find(|a| matches!(a, ironsmith::LegalAction::ActivateAbility { source, .. } if *source == x))
            .expect("fight activation available");
        super::myriad::act(&mut g, A, action, &mut First).unwrap();
        assert_eq!(g.stack.last().unwrap().targets, vec![Target::Object(t)]);
        let k = key(&g, x);
        pop(&mut g);
        assert_eq!(g.damage_on(x), 1);
        destroy(&mut g, x);
        assert_eq!(drain(&mut g), 1);
        pop(&mut g);
        let y = at(&g, k, F);
        assert_eq!(g.current_name(y).unwrap(), "Gold-Forge Garrison");
        return;
    }
    if c.id == 16926 {
        let x = creature(&mut g, "Fighter", 1, 3);
        let t = put(&mut g, &body().build(), B);
        let s = g.create_object_from_definition(&c.def, A, H);
        super::myriad::fund(&mut g, "1g");
        let action = ironsmith::compute_legal_actions(&g, A).unwrap().into_iter()
            .find(|a| matches!(a, ironsmith::LegalAction::CastSpell { spell_id, .. } if *spell_id == s))
            .expect("cast with one friendly and one opposing target");
        super::myriad::act(&mut g, A, action, &mut First).unwrap();
        let targets = &g.stack.last().unwrap().targets;
        assert_eq!(targets.len(), 2);
        assert!(targets.contains(&Target::Object(x)) && targets.contains(&Target::Object(t)));
        pop(&mut g);
        assert_eq!(g.damage_on(t), 1);
        assert_eq!(g.player(A).unwrap().life, 20);
        destroy(&mut g, t);
        assert_eq!(drain(&mut g), 1);
        pop(&mut g);
        assert_eq!(g.player(A).unwrap().life, 22);
        return;
    }
    for p in [A, B] {
        let mut g = game();
        let s = put(&mut g, &c.def, A);
        let x = if c.id == 18414 {
            s
        } else {
            put(&mut g, &body().build(), p)
        };
        let t = put(&mut g, &body().build(), B);
        let k = key(&g, x);
        let tk = key(&g, t);
        hit(&mut g, s, x, 1);
        assert_eq!(g.damage_on(x), 1);
        if c.id == 37641 {
            hit(&mut g, s, t, 1);
        }
        destroy(&mut g, x);
        let n = drain(&mut g);
        let y = at(&g, k, G);
        if c.id >= 37637 {
            assert_eq!(n, 0);
            if c.id == 37639 {
                g.move_object_by_effect(s, X).unwrap();
            }
            if c.id == 37640 {
                change(&mut g, s, Modification::ChangeController(B));
            }
            if c.id == 37638 {
                let ex = g.move_object_by_effect(y, X).unwrap();
                g.move_object_by_effect(ex, G).unwrap();
            }
            end(&mut g);
            if c.id == 37639 {
                assert!(g.stack.is_empty());
                at(&g, k, G);
                continue;
            }
            if c.id != 37638 {
                assert_eq!(g.stack.len(), 1);
            }
            if c.id == 37641 {
                destroy(&mut g, t);
            }
        } else {
            assert_eq!(n, 1);
            if c.id == 18417 {
                g.move_object_by_effect(y, X).unwrap();
            }
        }
        finish(&mut g);
        if c.id == 18417 {
            at(&g, k, X);
        } else if c.id == 37638 {
            at(&g, k, G);
        } else {
            let y = at(&g, k, F);
            assert_eq!(
                g.current_controller(y),
                Some(if c.id == 37640 { B } else { A })
            );
            if c.id < 37637 {
                assert!(g.current_has_subtype(y, Subtype::Zombie));
            }
            if c.id == 37641 {
                let z = at(&g, tk, F);
                assert_eq!(g.current_controller(z), Some(A));
            }
        }
    }
}
fn count(c: &Case) {
    let mut g = game();
    if c.id == 67437 {
        put(&mut g, &c.def, A);
        let x = creature(&mut g, "Marked", 4, 6);
        g.add_counters(x, M, 3).unwrap();
        for _ in 0..3 {
            g.create_object_from_definition(&body().build(), A, Zone::Library);
        }
        destroy(&mut g, x);
        assert_eq!(drain(&mut g), 1);
        pop(&mut g);
        assert_eq!(g.player(A).unwrap().hand.len(), 1);
        return;
    }
    let x = put(&mut g, &c.def, A);
    let t = creature(&mut g, "Recipient", 1, 1);
    let neg = matches!(c.id, 20768 | 61847);
    let oz = matches!(c.id, 20769 | 61848)
        .then(|| put(&mut g, &fixture("the-ozolith", "The Ozolith"), A));
    if neg {
        g.add_counters(x, M, 3).unwrap();
    } else {
        g.add_counters(x, P, 2).unwrap();
        g.add_counters(x, Charge, 3).unwrap();
        destroy(&mut g, x);
    }
    assert_eq!(drain(&mut g), if oz.is_some() { 2 } else { 1 });
    finish(&mut g);
    if neg {
        assert_eq!(g.counter_count(t, M), 3);
        drain(&mut g);
        assert!(!g.battlefield.contains(&t));
    } else {
        for y in [Some(t), oz].into_iter().flatten() {
            assert_eq!(g.counter_count(y, P), 2);
            assert_eq!(g.counter_count(y, Charge), 3);
        }
    }
}
fn links(c: &Case) {
    let mut g = game();
    match c.id {
        13477 | 13478 => {
            program(&mut g, c, &[]);
            pop(&mut g);
            let a = creature(&mut g, "First", 2, 2);
            let b = creature(&mut g, "Second", 3, 3);
            let ak = key(&g, a);
            let bk = key(&g, b);
            if c.id == 13478 {
                g.object_mut(b).unwrap().kind = ObjectKind::Token;
            }
            all(&mut g);
            at(&g, ak, X);
            at(&g, bk, X);
            drain(&mut g);
            end(&mut g);
            if c.id == 13477 {
                assert_eq!(g.stack.len(), 2);
                pop(&mut g);
                assert_eq!(g.battlefield.len(), 1);
                assert_eq!(g.exile.len(), 1);
            }
            finish(&mut g);
            at(&g, ak, F);
            if c.id == 13478 {
                assert!(g.find_object_by_stable_id(bk).is_none());
            } else {
                at(&g, bk, F);
            }
        }
        41435 | 41437 => {
            for p in [A, B] {
                for yes in [false, true] {
                    let mut h = game();
                    put(&mut h, &c.def, A);
                    let x = put(&mut h, &body().build(), p);
                    let k = key(&h, x);
                    if c.id == 41437 {
                        h.object_mut(x).unwrap().kind = ObjectKind::Token;
                    }
                    destroy(&mut h, x);
                    assert_eq!(drain(&mut h), 1);
                    if c.id == 41435 {
                        let y = at(&h, k, G);
                        h.move_object_by_effect(y, X).unwrap();
                    }
                    resolve_stack_entry_with(&mut h, &mut Pick(yes))
                        .unwrap()
                        .expect_complete();
                    assert_eq!(h.player(p).unwrap().life, if yes { 17 } else { 20 });
                    assert_eq!(h.battlefield.len(), 1);
                    if c.id == 41435 {
                        at(&h, k, X);
                    } else {
                        assert!(h.find_object_by_stable_id(k).is_none());
                    }
                }
            }
        }
        44954 => {
            let s = g.create_object_from_definition(&c.def, A, G);
            let k = key(&g, s);
            creature(&mut g, "First", 2, 3);
            creature(&mut g, "Second", 2, 3);
            all(&mut g);
            assert_eq!(drain(&mut g), 2);
            super::myriad::fund(&mut g, "bb");
            pop(&mut g);
            let z = at(&g, k, F);
            let mut h = g.clone();
            pop(&mut h);
            assert_eq!(at(&h, k, F), z);
            destroy(&mut g, z);
            pop(&mut g);
            at(&g, k, G);
        }
        50429..=50432 => {
            let two = matches!(c.id, 50430 | 50432);
            let s = put(&mut g, &c.def, A);
            if two {
                put(&mut g, &c.def, A);
            }
            let d = if c.id == 50429 {
                CardDefinitionBuilder::new(CardId::new(), "Animated")
                    .card_types(vec![CardType::Artifact])
                    .build()
            } else {
                body().build()
            };
            let x = put(&mut g, &d, A);
            let k = key(&g, x);
            if c.id == 50429 {
                change(
                    &mut g,
                    x,
                    Modification::AddCardTypes(vec![CardType::Creature]),
                );
                assert!(
                    g.current_card_types(x)
                        .unwrap()
                        .contains(&CardType::Creature)
                );
            }
            destroy(&mut g, x);
            assert_eq!(drain(&mut g), if two { 2 } else { 1 });
            if c.id == 50431 {
                let y = at(&g, k, G);
                g.move_object_by_effect(y, X).unwrap();
            }
            let winner = g.stack.last().unwrap().object_id;
            finish(&mut g);
            at(&g, k, X);
            if two {
                let mut h = g.clone();
                h.move_object_by_effect(winner, G).unwrap();
                end(&mut h);
                finish(&mut h);
                at(&h, k, X);
            }
            end(&mut g);
            assert_eq!(g.stack.len(), if two { 2 } else { 1 });
            if two && g.stack.last().unwrap().object_id != winner {
                g.stack.reverse();
            }
            finish(&mut g);
            if c.id == 50431 {
                at(&g, k, X);
            } else {
                at(&g, k, F);
            }
            if two {
                assert!(!g.battlefield.contains(&winner));
                assert_eq!(g.battlefield.len(), 2);
            } else {
                assert!(!g.battlefield.contains(&s));
            }
        }
        53924 | 53927 => {
            put(&mut g, &c.def, A);
            let mut ks = vec![];
            for _ in 0..2 {
                let x = put(&mut g, &body().build(), A);
                ks.push(key(&g, x));
                change(
                    &mut g,
                    x,
                    Modification::SetColors(ColorSet::WHITE.union(ColorSet::BLUE)),
                );
            }
            let x = creature(&mut g, "Colorless", 2, 2);
            let k = key(&g, x);
            all(&mut g);
            assert_eq!(drain(&mut g), 2);
            finish(&mut g);
            end(&mut g);
            assert_eq!(g.stack.len(), 2);
            finish(&mut g);
            for k in ks {
                let y = at(&g, k, H);
                assert_eq!(g.current_colors(y), Some(ColorSet::WHITE));
            }
            at(&g, k, G);
        }
        _ => unreachable!(),
    }
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "once" => once(c),
        "aura" => aura(c),
        "attached" => attached(c),
        "delayed" => delayed(c),
        "damage" => damage(c),
        "count" => count(c),
        "links" => links(c),
        _ => unreachable!(),
    }
}
