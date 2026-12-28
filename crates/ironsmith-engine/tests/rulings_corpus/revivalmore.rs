//! Death, sacrifice, last known characteristics and turn history.
use super::myriad::fund;
use super::*;
use CounterType::{MinusOneMinusOne as M, PlusOnePlusOne as P};
use Zone::{Battlefield as F, Exile as X, Graveyard as G, Hand as H};
use ironsmith::{
    ChooseSpec, ColorSet, Effect, EffectContext, EffectExecutor, ObjectFilter, ObjectKind,
    StackEntry, StaticAbility, Step, Subtype, Target, TriggerQueue, Until,
    continuous::{ContinuousEffect, EffectTarget, Modification},
    decision::SelectFirstDecisionMaker as First,
    effects::{DealDamageEffect, DestroyEffect},
    game_loop::{
        check_and_apply_sbas, put_triggers_on_stack_with_dm, resolve_stack_entry_with,
        try_drain_pending_trigger_events,
    },
    ids::StableId,
};
use ironsmith::{DecisionMaker, SelectObjectsContext, object::AttachmentTarget, triggers::Trigger};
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
fn change(g: &mut GameState, x: ObjectId, m: Modification) {
    let src = g.new_object_id();
    g.effect_store.continuous_effects.add_effect(
        ContinuousEffect::new(src, A, EffectTarget::Specific(x), m).until(Until::EndOfTurn),
    );
    g.refresh_continuous_state().unwrap();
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
fn execute(g: &mut GameState, p: PlayerId, e: Effect) {
    let s = g.new_object_id();
    g.push_to_stack(StackEntry::ability(s, p, vec![e]));
    pop(g);
}
fn batch(g: &mut GameState) {
    execute(g, A, Effect::destroy_all(ObjectFilter::creature()));
}
fn spell(g: &mut GameState, d: &CardDefinition, ts: Vec<Target>) -> StableId {
    let id = g.create_object_from_definition(d, A, Zone::Stack);
    let k = key(g, id);
    g.push_to_stack(StackEntry::new(id, A).with_targets(ts));
    pop(g);
    k
}
fn tokens(g: &GameState, sub: Subtype) -> usize {
    g.battlefield
        .iter()
        .filter(|&&i| {
            g.object(i).unwrap().kind == ObjectKind::Token && g.current_has_subtype(i, sub)
        })
        .count()
}
fn stocked() -> GameState {
    let mut g = game();
    let d = body().build();
    for p in [A, B] {
        for _ in 0..6 {
            g.create_object_from_definition(&d, p, Zone::Library);
        }
    }
    g
}
fn enter(g: &mut GameState, c: &Case) -> ObjectId {
    let x = g.create_object_from_definition(&c.def, A, H);
    g.move_object_by_effect(x, F).unwrap()
}
fn token(g: &mut GameState, p: PlayerId) -> ObjectId {
    g.create_token_object_from_definition(&body().build(), p, F)
}
fn hand(g: &GameState, p: PlayerId) -> usize {
    g.player(p).unwrap().hand.len()
}
fn life(g: &GameState, p: PlayerId) -> i32 {
    g.player(p).unwrap().life
}
struct Pick(bool);
impl DecisionMaker for Pick {
    fn decide_objects(&mut self, _: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
        c.candidates
            .iter()
            .filter(|x| x.legal)
            .map(|x| x.id)
            .take(if self.0 {
                c.max.unwrap_or(usize::MAX)
            } else {
                c.min
            })
            .collect()
    }
    fn decide_boolean(
        &mut self,
        _: &GameState,
        c: &ironsmith::decisions::context::BooleanContext,
    ) -> bool {
        self.0 && c.can_accept
    }
}
fn varied(g: &mut GameState, yes: bool) {
    resolve_stack_entry_with(g, &mut Pick(yes))
        .unwrap()
        .expect_complete();
}
fn artifact() -> CardDefinition {
    body().card_types(vec![CardType::Artifact]).build()
}
fn grave(g: &mut GameState, d: &CardDefinition, p: PlayerId) -> ObjectId {
    g.create_object_from_definition(d, p, G)
}
fn sac(g: &mut GameState, x: ObjectId) {
    let p = g.current_controller(x).unwrap();
    g.push_to_stack(StackEntry::ability(x, p, vec![Effect::sacrifice_source()]));
    pop(g);
    assert!(!g.battlefield.contains(&x));
}
fn seraph(c: &Case) {
    for yes in [false, true] {
        let mut g = game();
        let s = put(&mut g, &c.def, A);
        let x = if c.id == 57714 {
            let a = put(&mut g, &artifact(), B);
            change(
                &mut g,
                a,
                Modification::AddCardTypes(vec![CardType::Creature]),
            );
            a
        } else {
            put(&mut g, &body().build(), B)
        };
        let k = key(&g, x);
        hit(&mut g, s, x, 1);
        if matches!(c.id, 4652 | 57713) {
            if !yes {
                destroy(&mut g, s);
                drain(&mut g);
            }
            batch(&mut g);
            assert_eq!(drain(&mut g), yes as usize);
            finish(&mut g);
            if c.id == 4652 {
                assert_eq!(life(&g, A) + life(&g, B), 40);
            } else {
                end(&mut g);
                finish(&mut g);
                at(&g, k, if yes { F } else { G });
            }
            continue;
        }
        destroy(&mut g, x);
        assert_eq!(drain(&mut g), 1);
        finish(&mut g);
        if c.id == 57712 && yes {
            let y = at(&g, k, G);
            g.move_object_by_effect(y, X).unwrap();
        }
        if c.id == 57716 {
            if yes {
                change(&mut g, s, Modification::ChangeController(B));
            } else {
                destroy(&mut g, s);
            }
        }
        end(&mut g);
        finish(&mut g);
        if c.id == 57712 && yes {
            at(&g, k, X);
            continue;
        }
        let y = at(&g, k, F);
        assert_eq!(g.current_controller(y), Some(A));
        if c.id == 57714 {
            assert!(!g.current_is_creature(y));
            if yes {
                change(&mut g, s, Modification::ChangeController(B));
            } else {
                destroy(&mut g, s);
            }
            drain(&mut g);
            finish(&mut g);
            at(&g, k, G);
        }
        if c.id == 57716 && yes {
            change(&mut g, s, Modification::ChangeController(A));
            drain(&mut g);
            finish(&mut g);
            at(&g, k, F);
            change(&mut g, s, Modification::ChangeController(B));
            drain(&mut g);
            finish(&mut g);
            at(&g, k, G);
        }
    }
}
fn recovery(c: &Case) {
    for yes in [false, true] {
        let mut g = stocked();
        match c.id {
            26322 | 26323 | 43228 | 43576 => {
                let gerrard = matches!(c.id, 26322 | 26323);
                let d = body().power_toughness(PowerToughness::fixed(1, 2)).build();
                let mut ks = vec![];
                if gerrard {
                    let old = grave(&mut g, &d, A);
                    let old = key(&g, old);
                    for card in [&d, &artifact()] {
                        let x = put(&mut g, card, A);
                        ks.push(key(&g, x));
                        destroy(&mut g, x);
                    }
                    at(&g, old, G);
                } else {
                    for _ in 0..2 {
                        let x = grave(&mut g, &d, A);
                        ks.push(key(&g, x));
                    }
                }
                let s = put(&mut g, &c.def, A);
                let k = key(&g, s);
                destroy(&mut g, s);
                assert_eq!(drain(&mut g), 1);
                if yes {
                    let x = at(&g, k, G);
                    g.move_object_by_effect(x, if gerrard { H } else { X })
                        .unwrap();
                }
                varied(&mut g, true);
                for k in ks {
                    at(&g, k, F);
                }
                assert_eq!(g.battlefield.len(), 2);
                at(&g, k, if yes && gerrard { H } else { X });
            }
            39825 => {
                let s = put(&mut g, &c.def, A);
                let k = key(&g, s);
                let x = put(&mut g, &body().build(), B);
                destroy(&mut g, s);
                drain(&mut g);
                assert_eq!(g.stack[0].targets, vec![Target::Object(x)]);
                if yes {
                    destroy(&mut g, x);
                }
                finish(&mut g);
                at(&g, k, if yes { G } else { X });
                if !yes {
                    destroy(&mut g, x);
                    drain(&mut g);
                    finish(&mut g);
                    at(&g, k, F);
                }
            }
            39927 => {
                let s = put(&mut g, &c.def, A);
                let k = key(&g, s);
                if yes {
                    change(
                        &mut g,
                        s,
                        Modification::RemoveAbility(StaticAbility::flying()),
                    );
                }
                assert_eq!(g.object_has_ability(s, &StaticAbility::flying()), !yes);
                destroy(&mut g, s);
                assert_eq!(drain(&mut g), yes as usize);
                finish(&mut g);
                at(&g, k, if yes { F } else { G });
            }
            55148 => {
                let s = put(&mut g, &c.def, A);
                if yes {
                    destroy(&mut g, s);
                } else {
                    g.move_object_by_effect(s, X).unwrap();
                }
                drain(&mut g);
                finish(&mut g);
                end(&mut g);
                finish(&mut g);
                assert_eq!(tokens(&g, Subtype::Bird), yes as usize);
            }
            31218 => {
                let a = g.create_object_from_definition(&artifact(), A, Zone::Library);
                let k = key(&g, a);
                let s = enter(&mut g, c);
                drain(&mut g);
                if !yes {
                    pop(&mut g);
                    at(&g, k, X);
                }
                destroy(&mut g, s);
                assert_eq!(drain(&mut g), 1);
                pop(&mut g);
                if yes {
                    at(&g, k, Zone::Library);
                    pop(&mut g);
                }
                at(&g, k, if yes { X } else { H });
            }
            50833 => {
                put(&mut g, &c.def, A);
                let x = put(&mut g, &fixture("doomed-traveler", "Doomed Traveler"), A);
                let k = key(&g, x);
                destroy(&mut g, x);
                at(&g, k, G);
                assert_eq!(drain(&mut g), 2);
                if yes {
                    let y = at(&g, k, G);
                    g.move_object_by_effect(y, H).unwrap();
                }
                finish(&mut g);
                at(&g, k, if yes { H } else { X });
                assert_eq!(tokens(&g, Subtype::Spirit), 1);
            }
            20838 => {
                let s = put(&mut g, &c.def, if yes { B } else { A });
                let k = key(&g, s);
                if yes {
                    change(&mut g, s, Modification::ChangeController(A));
                }
                destroy(&mut g, s);
                assert_eq!(drain(&mut g), (!yes) as usize);
                finish(&mut g);
                at(&g, k, if yes { G } else { Zone::Library });
            }
            24712 => {
                if yes {
                    put(&mut g, &fixture("glorious-anthem", "Glorious Anthem"), A);
                }
                let x = enter(&mut g, c);
                let k = key(&g, x);
                assert_eq!(g.current_toughness(x), Some(yes as i32));
                drain(&mut g);
                at(&g, k, if yes { F } else { G });
            }
            _ => unreachable!(),
        }
    }
}
fn mass(c: &Case) {
    for yes in [false, true] {
        let mut g = stocked();
        match c.id {
            38662..=38664 => {
                let mut d = body().card_types(vec![CardType::Artifact, CardType::Creature]);
                if c.id == 38663 {
                    d = d.with_trigger(Trigger::this_dies(), vec![Effect::gain_life(1)]);
                }
                let x = put(&mut g, &d.build(), A);
                let k = key(&g, x);
                let s = g.create_object_from_definition(&c.def, A, Zone::Stack);
                g.push_to_stack(StackEntry::new(s, A));
                varied(&mut g, yes);
                let y = at(&g, k, F);
                assert_eq!(x != y, yes);
                assert_eq!(life(&g, A), 20);
                assert_eq!(drain(&mut g), usize::from(yes && c.id == 38663));
                finish(&mut g);
                assert_eq!(life(&g, A), if yes && c.id == 38663 { 21 } else { 20 });
            }
            39229 => {
                let mut ids = vec![];
                for p in [A, B] {
                    let old = grave(&mut g, &body().build(), p);
                    let new = put(&mut g, &body().build(), p);
                    ids.push((key(&g, old), key(&g, new), p));
                }
                if yes {
                    token(&mut g, A);
                }
                spell(&mut g, &c.def, vec![]);
                for (old, new, p) in ids {
                    let x = at(&g, old, F);
                    assert_eq!(g.current_controller(x), Some(p));
                    at(&g, new, G);
                }
                assert_eq!(g.battlefield.len(), 2);
            }
            51039 => {
                let d = body()
                    .power_toughness(PowerToughness::fixed(1, if yes { 1 } else { 2 }))
                    .with_trigger(
                        Trigger::this_enters_battlefield(),
                        vec![Effect::gain_life(1)],
                    )
                    .with_trigger(Trigger::this_dies(), vec![Effect::gain_life(2)])
                    .build();
                let x = grave(&mut g, &d, A);
                let k = key(&g, x);
                spell(&mut g, &c.def, vec![]);
                assert_eq!(drain(&mut g), 1 + yes as usize);
                at(&g, k, if yes { G } else { F });
                finish(&mut g);
                assert_eq!(life(&g, A), if yes { 23 } else { 21 });
            }
            54352 => {
                grave(&mut g, &c.def, A);
                if yes {
                    grave(&mut g, &artifact(), B);
                }
                execute(
                    &mut g,
                    A,
                    Effect::move_to_zone(
                        ChooseSpec::All(ObjectFilter::permanent_card().in_zone(G)),
                        F,
                        false,
                    ),
                );
                assert_eq!(drain(&mut g), 1 + yes as usize);
                finish(&mut g);
                assert_eq!(hand(&g, A), 1 + yes as usize);
            }
            72964 => {
                let x = grave(&mut g, &body().build(), A);
                let y = grave(&mut g, &body().build(), A);
                let ks = [key(&g, x), key(&g, y)];
                let z = put(&mut g, &body().build(), A);
                let k = key(&g, z);
                let s = g.create_object_from_definition(&c.def, A, Zone::Stack);
                g.push_to_stack(
                    StackEntry::new(s, A).with_targets(vec![Target::Object(x), Target::Object(y)]),
                );
                assert!(g.battlefield.contains(&z));
                if yes {
                    g.move_object_by_effect(z, H).unwrap();
                }
                pop(&mut g);
                at(&g, k, if yes { H } else { G });
                for k in ks {
                    let o = at(&g, k, if yes { G } else { F });
                    if !yes {
                        assert!(g.is_tapped(o));
                    }
                }
            }
            76925 => {
                let mut types = vec![Subtype::Zombie];
                if yes {
                    types.push(Subtype::Human);
                }
                let x = grave(
                    &mut g,
                    &body()
                        .subtypes(types)
                        .with_trigger(
                            Trigger::this_enters_battlefield(),
                            vec![Effect::gain_life(1)],
                        )
                        .build(),
                    A,
                );
                let k = key(&g, x);
                spell(&mut g, &c.def, vec![]);
                drain(&mut g);
                finish(&mut g);
                let y = at(&g, k, if yes { G } else { F });
                if !yes {
                    assert!(g.is_tapped(y));
                }
                assert_eq!(life(&g, A), 21);
            }
            _ => unreachable!(),
        }
    }
}
fn counted(c: &Case) {
    for yes in [false, true] {
        let mut g = game();
        match c.id {
            36625 => {
                for p in [A, B] {
                    let t = token(&mut g, p);
                    destroy(&mut g, t);
                    drain(&mut g);
                }
                let s = put(&mut g, &c.def, A);
                if yes {
                    let x = put(&mut g, &body().build(), B);
                    destroy(&mut g, x);
                }
                end(&mut g);
                finish(&mut g);
                assert_eq!(g.counter_count(s, P), 2 + yes as u32);
            }
            63432 => {
                let x = put(&mut g, &body().build(), A);
                if yes {
                    let t = put(&mut g, &artifact(), B);
                    sac(&mut g, t);
                }
                put(&mut g, &artifact(), A);
                spell(&mut g, &c.def, vec![]);
                assert_eq!(g.damage_on(x), 1 + yes as u32);
            }
            73955 => {
                let s = put(&mut g, &c.def, A);
                for (i, z) in [H, Zone::Library, F, Zone::Stack, X]
                    .into_iter()
                    .enumerate()
                {
                    let x = g.create_object_from_definition(
                        &body().build(),
                        if yes { B } else { A },
                        z,
                    );
                    g.move_object_by_effect(x, G).unwrap();
                    drain(&mut g);
                    finish(&mut g);
                    assert_eq!(g.counter_count(s, P), if yes { i as u32 + 1 } else { 0 });
                }
            }
            61088 => {
                if yes {
                    grave(&mut g, &c.def, B);
                }
                let k = spell(&mut g, &c.def, vec![]);
                let x = g.battlefield[0];
                assert_eq!(g.current_power(x), Some(2 + yes as i32));
                let s = at(&g, k, G);
                g.move_object_by_effect(s, X).unwrap();
                assert_eq!(g.current_power(x), Some(1 + yes as i32));
            }
            7792 => {
                if yes {
                    grave(&mut g, &body().build(), B);
                }
                let s = enter(&mut g, c);
                drain(&mut g);
                finish(&mut g);
                drain(&mut g);
                assert_eq!(g.battlefield.len(), 1 + yes as usize);
                assert_eq!(g.object(s).unwrap().attached_to.is_some(), yes);
            }
            7790 | 7791 => {
                let s = put(&mut g, &c.def, A);
                let x = put(&mut g, &body().build(), A);
                assert!(g.attach_object_to_target(s, AttachmentTarget::Object(x)));
                g.refresh_continuous_state().unwrap();
                let y = if yes || c.id == 7791 {
                    put(&mut g, &body().build(), B)
                } else {
                    token(&mut g, B)
                };
                if c.id == 7790 {
                    assert_eq!(g.object(y).unwrap().kind == ObjectKind::Token, !yes);
                    assert_eq!(g.current_power(x), Some(3));
                    destroy(&mut g, y);
                    g.refresh_continuous_state().unwrap();
                    assert_eq!(g.current_power(x), Some(3 + yes as i32));
                } else {
                    hit(&mut g, s, y, 5);
                    hit(&mut g, s, x, if yes { 5 } else { 4 });
                    drain(&mut g);
                    assert!(!g.battlefield.contains(&y));
                    assert_eq!(g.battlefield.contains(&x), !yes);
                }
            }
            _ => unreachable!(),
        }
    }
}
fn simultaneous(c: &Case) {
    for n in [1usize, 2] {
        let mut g = stocked();
        let s = put(&mut g, &c.def, A);
        match c.id {
            35803 | 14113 => {
                for _ in 0..n {
                    put(&mut g, &body().subtypes(vec![Subtype::Vampire]).build(), A);
                }
                if c.id == 35803 {
                    batch(&mut g);
                    assert_eq!(drain(&mut g), n + 1);
                } else {
                    execute(
                        &mut g,
                        A,
                        Effect::destroy_all(
                            ObjectFilter::creature().with_subtype(Subtype::Vampire),
                        ),
                    );
                    let count = n + usize::from(c.def.card.subtypes.contains(&Subtype::Vampire));
                    assert_eq!(drain(&mut g), count);
                    finish(&mut g);
                    assert_eq!(hand(&g, A), count);
                    assert_eq!(life(&g, A), 20 - count as i32 * 2);
                }
            }
            48254 => {
                for _ in 1..n {
                    put(&mut g, &c.def, A);
                }
                let y = put(&mut g, &body().build(), A);
                destroy(&mut g, y);
                assert_eq!(drain(&mut g), n);
                finish(&mut g);
                assert_eq!(tokens(&g, Subtype::Eldrazi), n);
            }
            10479 => {
                let mut powers = vec![];
                for i in 0..n {
                    let p = 4 + i as i32;
                    let y = put(
                        &mut g,
                        &body().power_toughness(PowerToughness::fixed(p, p)).build(),
                        B,
                    );
                    powers.push(p);
                    hit(&mut g, s, y, p);
                }
                fund(&mut g, "2");
                assert_eq!(drain(&mut g), n);
                while !g.stack.is_empty() {
                    pop(&mut g);
                    let p = g.current_power(s).unwrap();
                    assert!(powers.contains(&p));
                    powers.retain(|z| *z != p);
                }
                assert!(powers.is_empty());
            }
            40933 => {
                let x = g.create_token_object_from_definition(&artifact(), A, F);
                if n == 1 {
                    sac(&mut g, x);
                } else {
                    destroy(&mut g, x);
                }
                assert_eq!(drain(&mut g), 1);
                finish(&mut g);
                assert_eq!(life(&g, B), 20 - g.current_power(s).unwrap());
            }
            41391 => {
                for _ in 0..n {
                    put(&mut g, &artifact(), A);
                }
                execute(
                    &mut g,
                    A,
                    Effect::sacrifice(ObjectFilter::permanent(), n as i32 + 1),
                );
                assert!(g.battlefield.is_empty());
                assert_eq!(drain(&mut g), n);
            }
            41371 | 37446 => {
                if n == 1 {
                    sac(&mut g, s);
                } else {
                    destroy(&mut g, s);
                }
                assert_eq!(drain(&mut g), usize::from(n == 1));
                if c.id == 37446 {
                    finish(&mut g);
                    assert_eq!(hand(&g, A), usize::from(n == 1));
                }
            }
            41372 | 43692 | 37449 | 25457 => {
                let p = if n == 1 { A } else { B };
                let x = put(&mut g, &body().build(), p);
                assert_eq!(drain(&mut g), 0);
                sac(&mut g, x);
                let count = usize::from(n == 1 || matches!(c.id, 41372 | 43692));
                assert_eq!(drain(&mut g), count);
                if matches!(c.id, 37449 | 43692) {
                    finish(&mut g);
                    assert_eq!(g.counter_count(s, P), count as u32);
                }
            }
            _ => unreachable!(),
        }
    }
}
fn control(c: &Case) {
    for yes in [false, true] {
        let mut g = stocked();
        let s = put(&mut g, &c.def, A);
        let p = if c.id == 50642 { A } else { B };
        let x = put(
            &mut g,
            &body().build(),
            if yes && c.id == 66045 { A } else { B },
        );
        let k = key(&g, x);
        if matches!(c.id, 41297 | 41298) {
            let n = if c.id == 41297 && yes { 2 } else { 1 };
            for _ in 0..n {
                end(&mut g);
                assert_eq!(g.stack[0].targets, vec![Target::Object(x)]);
                finish(&mut g);
                g.turn.turn_number += 1;
            }
            if c.id == 41298 && yes {
                change(&mut g, x, Modification::ChangeController(A));
            }
            let who = if g.current_controller(x) == Some(B) {
                A
            } else {
                B
            };
            destroy(&mut g, x);
            assert_eq!(drain(&mut g), n);
            finish(&mut g);
            assert_eq!(hand(&g, who), n);
            assert_eq!(life(&g, who), 20 + 2 * n as i32);
            continue;
        }
        change(&mut g, x, Modification::ChangeController(p));
        if c.id == 50642 && !yes {
            destroy(&mut g, x);
            assert_eq!(drain(&mut g), 0);
            continue;
        }
        sac(&mut g, x);
        let y = at(&g, k, G);
        assert_eq!(drain(&mut g), 1);
        if c.id == 66046 && yes {
            let z = g.move_object_by_effect(y, X).unwrap();
            g.move_object_by_effect(z, G).unwrap();
        }
        finish(&mut g);
        if c.id == 50642 {
            at(&g, k, X);
            destroy(&mut g, s);
            drain(&mut g);
            finish(&mut g);
        }
        if c.id == 66046 && yes {
            at(&g, k, G);
        } else {
            let y = at(&g, k, F);
            assert_eq!(g.current_controller(y), Some(A));
        }
    }
}
fn aura(c: &Case) {
    for yes in [false, true] {
        let mut g = game();
        let d = body().subtypes(vec![Subtype::Elf]).build();
        let x = put(&mut g, &d, if c.id == 52924 { A } else { B });
        let s = put(&mut g, &c.def, if c.id == 44782 { B } else { A });
        if c.id == 44782 {
            change(&mut g, s, Modification::ChangeController(A));
        }
        let k = key(&g, s);
        assert!(g.attach_object_to_target(s, AttachmentTarget::Object(x)));
        g.refresh_continuous_state().unwrap();
        let y = if c.id == 56865 && !yes {
            None
        } else {
            Some(put(&mut g, &d, if c.id == 52924 { B } else { A }))
        };
        if c.id == 69590 {
            g.add_counters(s, CounterType::Plague, 2).unwrap();
        }
        if c.id == 52924 && yes {
            execute(
                &mut g,
                B,
                Effect::destroy_all(
                    ObjectFilter::permanent().controlled_by(ironsmith::PlayerFilter::Specific(A)),
                ),
            );
        } else if c.id == 69590 && yes {
            g.move_object_by_effect(x, H).unwrap();
        } else if yes && c.id != 56865 {
            sac(&mut g, x);
        } else {
            destroy(&mut g, x);
        }
        drain(&mut g);
        at(&g, k, G);
        if matches!(c.id, 44781 | 44782) {
            assert_eq!(g.stack[0].controller, A);
            assert_eq!(g.stack[0].targets, vec![Target::Object(y.unwrap())]);
        }
        // Accept the optional return and choose the sole legal attachment.
        for _ in 0..g.stack.len() {
            varied(&mut g, true);
        }
        if let Some(y) = y {
            let a = at(&g, k, F);
            assert_eq!(
                g.object(a).unwrap().attached_to,
                Some(AttachmentTarget::Object(y))
            );
            if c.id == 69590 {
                assert_eq!(g.counter_count(a, CounterType::Plague), 0);
            } else {
                assert_eq!(g.current_controller(a), Some(A));
            }
        } else {
            at(&g, k, G);
        }
    }
}
fn reflex(c: &Case) {
    for yes in [false, true] {
        let mut g = stocked();
        let s = put(&mut g, &c.def, A);
        let k = key(&g, s);
        let ct = CounterType::Named("bloodstain".into());
        g.add_counters(s, ct, if yes { 5 } else { 4 }).unwrap();
        let x = grave(&mut g, &body().build(), A);
        assert_eq!(drain(&mut g), 0);
        at(&g, k, F);
        if c.id == 7102 && yes {
            sac(&mut g, s);
            assert_eq!(drain(&mut g), 0);
            assert_eq!(hand(&g, A), 0);
            continue;
        }
        let t = token(&mut g, B);
        destroy(&mut g, t);
        assert_eq!(drain(&mut g), 1);
        assert!(g.stack[0].targets.is_empty());
        pop(&mut g);
        at(&g, k, G);
        assert_eq!(hand(&g, A), 0);
        assert_eq!(drain(&mut g), 1);
        let Target::Object(target) = g.stack[0].targets[0] else {
            panic!("expected a graveyard target")
        };
        assert!(target == x || g.player(A).unwrap().graveyard.contains(&target));
        if c.id == 7103 && yes {
            g.move_object_by_effect(target, X).unwrap();
        }
        pop(&mut g);
        assert_eq!(hand(&g, A), usize::from(!(c.id == 7103 && yes)));
    }
}
fn tiny(c: &Case) {
    for yes in [false, true] {
        let mut g = game();
        let d = body()
            .card_types(vec![CardType::Enchantment])
            .with_trigger(
                Trigger::enters_battlefield(ObjectFilter::creature(), None),
                vec![Effect::gain_life(1)],
            )
            .with_trigger(
                Trigger::dies(ObjectFilter::creature()),
                vec![Effect::gain_life(2)],
            )
            .build();
        put(&mut g, &d, A);
        if c.id == 36776 {
            if yes {
                put(&mut g, &body().build(), A);
            }
            spell(&mut g, &c.def, vec![]);
        } else {
            put(&mut g, &c.def, A);
            let t = if c.id == 32343 { 1 } else { 2 } + yes as i32;
            let d = body().power_toughness(PowerToughness::fixed(t, t)).build();
            execute(&mut g, A, Effect::create_tokens(d, 1));
        }
        drain(&mut g);
        finish(&mut g);
        assert_eq!(life(&g, A), if yes { 21 } else { 23 });
        assert_eq!(
            g.battlefield
                .iter()
                .filter(|&&x| g.object(x).unwrap().kind == ObjectKind::Token)
                .count(),
            yes as usize
        );
    }
}
fn extras(c: &Case) {
    for yes in [false, true] {
        let mut g = game();
        match c.id {
            18774 => {
                let x = put(&mut g, &c.def, B);
                let k = key(&g, x);
                g.refresh_continuous_state().unwrap();
                let d = if yes {
                    fixture("murder", "Murder")
                } else {
                    fixture("lightning-bolt", "Lightning Bolt")
                };
                let a = spell(&mut g, &d, vec![Target::Object(x)]);
                drain(&mut g);
                at(&g, k, G);
                at(&g, a, if yes { G } else { X });
            }
            47358 => {
                let x = put(&mut g, &body().build(), A);
                let s = g.create_object_from_definition(&c.def, A, Zone::Stack);
                g.push_to_stack(StackEntry::new(s, A).with_targets(vec![Target::Object(x)]));
                if yes {
                    destroy(&mut g, x);
                }
                pop(&mut g);
                if !yes {
                    destroy(&mut g, x);
                }
                drain(&mut g);
                finish(&mut g);
                assert_eq!(tokens(&g, Subtype::Horror), (!yes) as usize);
            }
            31895 => {
                let s = put(&mut g, &c.def, B);
                put(&mut g, &fixture("profane-memento", "Profane Memento"), A);
                let x = put(&mut g, &body().build(), B);
                g.refresh_continuous_state().unwrap();
                if yes {
                    batch(&mut g);
                } else {
                    destroy(&mut g, x);
                }
                assert_eq!(g.battlefield.contains(&s), !yes);
                drain(&mut g);
                finish(&mut g);
                assert_eq!(life(&g, A), if yes { 22 } else { 20 });
            }
            27770 | 58272 => {
                // Only the entering ability is on the stack after the legend rule (plus Bontu's death trigger).
                if yes {
                    put(&mut g, &c.def, A);
                }
                let x = enter(&mut g, c);
                drain(&mut g);
                assert_eq!(g.battlefield.len(), 1);
                if c.id == 27770 {
                    assert_eq!(g.player(A).unwrap().graveyard.len(), yes as usize);
                    assert!(g.stack.iter().any(|e| e.object_id == x));
                } else if yes {
                    let y = g.player(A).unwrap().graveyard[0];
                    assert_eq!(g.stack[0].targets, vec![Target::Object(y)]);
                } else {
                    assert!(g.stack.is_empty());
                }
            }
            53043 | 53045 => {
                let s = put(&mut g, &c.def, A);
                let x = put(&mut g, &body().build(), A);
                let k = key(&g, x);
                if c.id == 53043 {
                    g.add_counters(s, M, if yes { 5 } else { 1 }).unwrap();
                } else {
                    if yes {
                        put(&mut g, &fixture("doubling-season", "Doubling Season"), A);
                    }
                    g.add_counters(s, P, 2).unwrap();
                }
                destroy(&mut g, s);
                drain(&mut g);
                assert_eq!(g.stack[0].targets, vec![Target::Object(x)]);
                finish(&mut g);
                drain(&mut g);
                if c.id == 53043 {
                    at(&g, k, if yes { G } else { F });
                    if !yes {
                        assert_eq!(g.counter_count(x, M), 1);
                    }
                } else {
                    assert_eq!(g.counter_count(x, P), if yes { 4 } else { 2 });
                }
            }
            24831 => {
                let s = put(&mut g, &c.def, A);
                let x = grave(&mut g, &body().subtypes(vec![Subtype::Spirit]).build(), A);
                if yes {
                    destroy(&mut g, s);
                } else {
                    g.move_object_by_effect(s, X).unwrap();
                }
                assert_eq!(drain(&mut g), if yes { 2 } else { 0 });
                for e in &g.stack {
                    assert_eq!(e.targets, vec![Target::Object(x)]);
                }
                finish(&mut g);
                assert_eq!(hand(&g, A), yes as usize);
            }
            47044 => {
                put(&mut g, &c.def, A);
                let x = put(
                    &mut g,
                    &body()
                        .subtypes(vec![if yes { Subtype::Cleric } else { Subtype::Elf }])
                        .build(),
                    A,
                );
                let k = key(&g, x);
                batch(&mut g);
                drain(&mut g);
                finish(&mut g);
                at(&g, k, if yes { F } else { G });
            }
            _ => unreachable!(),
        }
    }
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "seraph" => seraph(c),
        "recovery" => recovery(c),
        "mass" => mass(c),
        "counted" => counted(c),
        "simultaneous" => simultaneous(c),
        "control" => control(c),
        "aura" => aura(c),
        "reflex" => reflex(c),
        "token" => tiny(c),
        "extras" => extras(c),
        _ => unreachable!(),
    }
}
