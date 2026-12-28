//! Death, sacrifice, last known characteristics and turn history.
use super::myriad::fund;
use super::*;
use CounterType::{MinusOneMinusOne as M, PlusOnePlusOne as P};
use Zone::{Battlefield as F, Exile as X, Graveyard as G, Hand as H};
use ironsmith::{
    ChooseSpec, ColorSet, Effect, EffectContext, EffectExecutor, LegalAction, ObjectFilter,
    ObjectKind, StackEntry, StaticAbility, Step, Subtype, Target, TriggerQueue, Until,
    continuous::{ContinuousEffect, EffectTarget, Modification},
    decision::SelectFirstDecisionMaker as First,
    effects::{DealDamageEffect, DestroyEffect},
    game_loop::{
        check_and_apply_sbas, put_triggers_on_stack_with_dm, resolve_stack_entry_with,
        try_drain_pending_trigger_events,
    },
    ids::StableId,
};
use ironsmith::{Supertype, object::AttachmentTarget};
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
fn owner(c: &Case) {
    for own in [false, true] {
        let mut g = stocked();
        let s = put(&mut g, &c.def, A);
        let (p, q) = if own { (A, B) } else { (B, A) };
        let x = put(&mut g, &body().build(), p);
        let k = key(&g, x);
        change(&mut g, x, Modification::ChangeController(q));
        assert_eq!(g.current_controller(x), Some(q));
        destroy(&mut g, x);
        at(&g, k, G);
        let yes = if c.id == 50313 { !own } else { own };
        if c.id == 59075 {
            fund(&mut g, "1w");
        }
        assert_eq!(drain(&mut g), usize::from(yes || c.id == 40373));
        finish(&mut g);
        match c.id {
            2407 => {
                at(&g, k, if own { F } else { G });
                assert_eq!(g.battlefield.contains(&s), !own);
            }
            23503 => assert_eq!(tokens(&g, Subtype::Spirit), own as usize),
            40373 => {
                assert_eq!(tokens(&g, Subtype::Zombie), own as usize);
                assert_eq!(g.battlefield.contains(&s), own);
            }
            50313 => assert_eq!(life(&g, A), 20 + yes as i32),
            _ => {
                at(&g, k, if own { H } else { G });
            }
        }
    }
}
fn damage(c: &Case) {
    for p in [A, B] {
        let mut g = game();
        let s = put(&mut g, &c.def, A);
        let source = if c.id == 72109 {
            put(&mut g, &body().subtypes(vec![Subtype::Sliver]).build(), A)
        } else {
            s
        };
        let d = body().build();
        let x = put(&mut g, &d, p);
        let y = put(&mut g, &d, p);
        let z = put(&mut g, &d, p);
        hit(&mut g, source, x, 1);
        hit(&mut g, source, x, 1);
        hit(&mut g, source, y, 1);
        assert_eq!(g.damage_on(x), 2);
        destroy(&mut g, z);
        assert_eq!(drain(&mut g), 0);
        destroy(&mut g, y);
        assert_eq!(drain(&mut g), 1);
        finish(&mut g);
        assert_eq!(g.counter_count(source, P), 1);
        if c.id == 72109 {
            change(
                &mut g,
                source,
                Modification::AddCardTypes(vec![CardType::Artifact]),
            );
            execute(
                &mut g,
                A,
                Effect::destroy_all(ObjectFilter::creature().without_type(CardType::Artifact)),
            );
            assert!(!g.battlefield.contains(&s));
        } else {
            destroy(&mut g, x);
        }
        assert_eq!(drain(&mut g), 1);
        finish(&mut g);
        assert_eq!(g.counter_count(source, P), 2);
    }
}
fn history(c: &Case) {
    for n in 0..=2 {
        let mut g = game();
        let other = if c.id == 28836 { B } else { A };
        for _ in 0..n {
            let x = if matches!(c.id, 7830 | 14496) {
                token(&mut g, other)
            } else {
                put(&mut g, &body().build(), other)
            };
            let k = key(&g, x);
            destroy(&mut g, x);
            drain(&mut g);
            if !matches!(c.id, 7830 | 14496) {
                let y = at(&g, k, G);
                g.move_object_by_effect(y, X).unwrap();
            }
        }
        match c.id {
            7830 | 7832 => {
                let s = put(&mut g, &c.def, A);
                g.remove_summoning_sickness(s);
                g.refresh_continuous_state().unwrap();
                assert_eq!(ironsmith::can_attack(g.object(s).unwrap(), &g), n > 0);
            }
            26884 => {
                let s = put(&mut g, &c.def, A);
                g.refresh_continuous_state().unwrap();
                assert_eq!(
                    g.object_has_ability(s, &StaticAbility::indestructible()),
                    n == 2
                );
            }
            28836 => {
                let x = g.create_object_from_definition(&c.def, A, H);
                fund(&mut g, "1b");
                assert_eq!(
                    ironsmith::compute_legal_actions(&g, A)
                        .unwrap()
                        .iter()
                        .any(|a| matches!(a,LegalAction::CastSpell{spell_id,..}if *spell_id==x)),
                    n > 0
                );
            }
            _ => {
                let x = g.create_object_from_definition(&c.def, A, G);
                fund(&mut g, "1b");
                assert_eq!(
                    ironsmith::compute_legal_actions(&g, A)
                        .unwrap()
                        .iter()
                        .any(|a| matches!(a,LegalAction::ActivateAbility{source,..}if *source==x)),
                    n > 0
                );
            }
        }
    }
}
fn counted(c: &Case) {
    for yes in [false, true] {
        let mut g = stocked();
        let rise = matches!(c.id, 54193 | 54194);
        if rise {
            let x = g.create_object_from_definition(&c.def, A, Zone::Stack);
            g.push_to_stack(StackEntry::new(x, A));
        }
        if yes {
            let d = if matches!(c.id, 32164 | 7221) {
                body().card_types(vec![CardType::Artifact]).build()
            } else {
                body().build()
            };
            let x = put(&mut g, &d, B);
            if c.id == 7221 {
                change(
                    &mut g,
                    x,
                    Modification::AddCardTypes(vec![CardType::Creature]),
                );
                assert!(g.current_is_creature(x));
            }
            let k = key(&g, x);
            destroy(&mut g, x);
            let y = at(&g, k, G);
            g.move_object_by_effect(y, X).unwrap();
            if c.id != 32164 {
                let t = token(&mut g, B);
                destroy(&mut g, t);
            }
            drain(&mut g);
        }
        if rise {
            pop(&mut g);
            assert_eq!(tokens(&g, Subtype::Zombie), yes as usize);
            continue;
        }
        if c.id == 7221 {
            let k = spell(&mut g, &c.def, vec![]);
            let x = at(&g, k, F);
            assert_eq!(g.counter_count(x, P), if yes { 2 } else { 0 });
            continue;
        }
        let s = put(&mut g, &c.def, A);
        if c.id == 33063 {
            destroy(&mut g, s);
            drain(&mut g);
            finish(&mut g);
            assert_eq!(hand(&g, A), if yes { 3 } else { 0 });
            continue;
        }
        let target = if c.id == 23124 {
            Some(put(&mut g, &body().build(), A))
        } else {
            None
        };
        if c.id == 68757 {
            g.turn.active_player = B;
        }
        end(&mut g);
        if matches!(c.id, 32164 | 23124 | 76937) {
            assert_eq!(g.stack.len(), yes as usize);
        }
        if matches!(c.id, 68756 | 68757) {
            assert_eq!(g.stack.len(), (!yes) as usize);
        }
        if c.id == 68756 && !yes {
            let x = token(&mut g, B);
            destroy(&mut g, x);
        }
        finish(&mut g);
        match c.id {
            32164 => assert_eq!(g.counter_count(s, P), yes as u32),
            23124 => {
                assert_eq!(life(&g, A), 20 + 2 * yes as i32);
                assert_eq!(g.counter_count(target.unwrap(), P), 2 * yes as u32);
            }
            25558 => assert_eq!(tokens(&g, Subtype::Treasure), yes as usize),
            56575 => assert_eq!(g.counter_count(s, CounterType::Corpse), 2 * yes as u32),
            68756 => assert_eq!(life(&g, A), 20),
            68757 => assert_eq!(life(&g, B), if yes { 20 } else { 16 }),
            76937 => {}
            _ => unreachable!(),
        }
    }
}
fn marked(c: &Case) {
    for n in [0u32, 1, 3] {
        let mut g = stocked();
        let s = put(&mut g, &c.def, A);
        let mut d = body();
        let t = match c.id {
            37906 => Subtype::Human,
            32230 => Subtype::Eldrazi,
            51880 => Subtype::Angel,
            _ => Subtype::Elf,
        };
        if c.id == 11746 {
            d = d.supertypes(vec![Supertype::Legendary]);
        }
        if c.id == 32230 {
            d = d.card_types(vec![CardType::Kindred, CardType::Enchantment]);
        }
        if n > 0 || c.id == 37906 {
            d = d.subtypes(vec![t]);
        }
        let p = if matches!(c.id, 37906 | 32230 | 51880) || c.id == 48232 && n == 0 {
            A
        } else {
            B
        };
        let x = if c.id == 48232 {
            token(&mut g, p)
        } else {
            put(&mut g, &d.build(), p)
        };
        let k = key(&g, x);
        let y = put(
            &mut g,
            &body().subtypes(vec![Subtype::Vampire]).build(),
            if c.id == 51880 { B } else { A },
        );
        if n > 0 && !matches!(c.id, 32230 | 51880 | 48232) {
            let ct = match c.id {
                69332 => CounterType::Slime,
                44768 => M,
                37906 => P,
                _ => CounterType::Bounty,
            };
            g.add_counters(x, ct, n).unwrap();
        }
        if c.id == 11158 {
            g.turn.phase = Phase::Beginning;
            g.turn.step = Some(Step::Upkeep);
            let mut q = TriggerQueue::new();
            ironsmith::generate_and_queue_step_triggers(&mut g, &mut q);
            assert_eq!(q.entries.len(), usize::from(n == 0));
        }
        destroy(&mut g, x);
        drain(&mut g);
        finish(&mut g);
        let ok = (n > 0) as i32;
        match c.id {
            8128 | 11158 => {
                assert_eq!(hand(&g, A), ok as usize);
                assert_eq!(life(&g, A), 20 + ok * if c.id == 8128 { 2 } else { 3 });
            }
            58339 => assert_eq!(g.counter_count(s, P), 2 * ok as u32),
            69332 => assert_eq!(tokens(&g, Subtype::Slug), ok as usize),
            44768 => {
                let z = at(&g, k, if n > 0 { F } else { G });
                if n > 0 {
                    assert_eq!(g.current_controller(z), Some(A));
                }
            }
            37906 => {
                assert_eq!(hand(&g, A), 1);
                assert_eq!(life(&g, A), 20 + 2 * ok);
            }
            11746 => {
                assert_eq!(hand(&g, A), n as usize);
                assert_eq!(life(&g, A), 20 - 2 * ok);
            }
            48232 => {
                assert_eq!(g.counter_count(s, P), ok as u32);
                assert_eq!(g.counter_count(y, P), ok as u32);
            }
            32230 => assert_eq!(g.counter_count(s, P), ok as u32),
            51880 => assert_eq!(g.battlefield.contains(&y), n == 0),
            _ => unreachable!(),
        }
    }
}
fn self_dies(c: &Case) {
    for yes in [false, true] {
        let mut g = stocked();
        let s = put(&mut g, &c.def, A);
        let x = if c.id == 1589 {
            put(&mut g, &body().build(), A)
        } else {
            s
        };
        match c.id {
            1582 | 1589 | 59816 if yes => {
                g.add_counters(x, P, 3).unwrap();
            }
            22764 if yes => change(
                &mut g,
                s,
                Modification::AddCardTypes(vec![CardType::Artifact]),
            ),
            36652 | 63694 | 70948 | 44097 => {
                let t = g.current_toughness(s).unwrap();
                let goal = if yes && c.id != 44097 { 4 } else { 2 };
                if t != goal {
                    g.add_counters(s, if t > goal { M } else { P }, (t - goal).unsigned_abs())
                        .unwrap();
                }
                assert_eq!(g.current_toughness(s), Some(goal));
                if c.id == 44097 {
                    assert!(g.current_power(s).unwrap() < 5);
                }
            }
            61264 => g.set_chosen_creature_type(s, if yes { Subtype::Human } else { Subtype::Elf }),
            43568 if yes => {
                put(&mut g, &body().build(), A);
            }
            _ => {}
        }
        destroy(&mut g, x);
        let n = if c.id == 44097 || c.id == 43568 || yes {
            1
        } else {
            0
        };
        assert_eq!(drain(&mut g), n);
        if c.id == 43568 {
            assert_eq!(g.stack.len(), 1);
            g.stack[0].targets = vec![Target::Player(B)];
        }
        finish(&mut g);
        match c.id {
            1582 | 1589 => assert_eq!(tokens(&g, Subtype::Spirit), n),
            22764 | 44097 => assert_eq!(life(&g, A), 20 + 5 * n as i32),
            36652 => {
                assert_eq!(life(&g, A), 20 + 2 * n as i32);
                assert_eq!(life(&g, B), 20 - 2 * n as i32);
            }
            63694 => assert_eq!(life(&g, A), 20 + 4 * n as i32),
            43568 => assert_eq!(life(&g, B), 20 - yes as i32),
            _ => assert_eq!(hand(&g, A), n),
        }
    }
}
fn simultaneous(c: &Case) {
    for n in [1usize, 2] {
        let mut g = stocked();
        if matches!(c.id, 41175 | 41177 | 41185) {
            for _ in 0..n {
                put(
                    &mut g,
                    &body().power_toughness(PowerToughness::fixed(1, 1)).build(),
                    B,
                );
            }
            let y = put(&mut g, &body().build(), B);
            enter(&mut g, c);
            drain(&mut g);
            pop(&mut g);
            drain(&mut g);
            assert_eq!(g.stack.len(), n);
            finish(&mut g);
            if c.id == 41185 {
                assert_eq!(life(&g, B), 20 - 2 * n as i32);
                destroy(&mut g, y);
                drain(&mut g);
                finish(&mut g);
                assert_eq!(life(&g, B), 18 - 2 * n as i32);
            } else {
                assert_eq!(g.current_toughness(y), Some(4 - n as i32));
            }
            continue;
        }
        let s = put(&mut g, &c.def, A);
        if matches!(c.id, 5043 | 64948) {
            for _ in 0..n {
                put(&mut g, &body().card_types(vec![CardType::Land]).build(), A);
            }
            let y = put(&mut g, &body().build(), B);
            let power = g.current_power(s).unwrap();
            execute(
                &mut g,
                A,
                Effect::sacrifice(ObjectFilter::permanent(), (n + 1) as i32),
            );
            assert!(!g.battlefield.contains(&s));
            assert_eq!(drain(&mut g), n);
            finish(&mut g);
            if c.id == 5043 {
                assert_eq!(tokens(&g, Subtype::Beast), n);
            } else {
                assert_eq!(g.counter_count(y, P), power as u32 * n as u32);
            }
            continue;
        }
        if c.id == 41085 {
            let d = body()
                .card_types(vec![CardType::Creature, CardType::Artifact])
                .build();
            for _ in 0..3 {
                put(&mut g, &d, B);
            }
            for _ in 0..n {
                put(&mut g, &d, A);
            }
            execute(
                &mut g,
                A,
                Effect::sacrifice(ObjectFilter::creature(), n as i32),
            );
            assert_eq!(drain(&mut g), n);
            finish(&mut g);
            assert_eq!(g.battlefield.len(), 4 - n);
            continue;
        }
        if c.id == 61265 {
            g.set_chosen_creature_type(s, Subtype::Elf);
        }
        for _ in 0..n {
            put(&mut g, &body().subtypes(vec![Subtype::Elf]).build(), A);
        }
        if c.id == 9907 {
            fund(&mut g, "2");
        }
        if c.id == 59074 {
            fund(&mut g, "1w");
        }
        if matches!(c.id, 59074 | 70943) {
            execute(&mut g, A, Effect::destroy_all(ObjectFilter::permanent()));
        } else {
            batch(&mut g);
        }
        assert!(!g.battlefield.contains(&s));
        assert_eq!(drain(&mut g), if c.id == 9907 { 1 } else { n });
        finish(&mut g);
        match c.id {
            61265 => assert_eq!(hand(&g, A), n),
            59074 | 9907 => {
                assert_eq!(hand(&g, A), 1);
                assert!(g.current_has_subtype(g.player(A).unwrap().hand[0], Subtype::Elf));
            }
            70943 => assert_eq!(tokens(&g, Subtype::Clue), n),
            16437 => assert_eq!(
                g.player(A).unwrap().counter_count(CounterType::Energy),
                n as u32
            ),
            _ => unreachable!(),
        }
    }
}
fn aura(c: &Case) {
    for p in [A, B] {
        let mut g = stocked();
        let x = put(&mut g, &body().build(), p);
        let s = put(&mut g, &c.def, A);
        if c.id == 30033 {
            let d = fixture("holy-strength", "Holy Strength");
            for target in [s, x] {
                let a = put(&mut g, &d, A);
                assert!(g.attach_object_to_target(a, AttachmentTarget::Object(target)));
            }
            g.refresh_continuous_state().unwrap();
            batch(&mut g);
            assert_eq!(drain(&mut g), 2, "simultaneous enchanted deaths");
            finish(&mut g);
            assert_eq!(hand(&g, A), 2);
        } else {
            assert!(g.attach_object_to_target(s, AttachmentTarget::Object(x)));
            g.refresh_continuous_state().unwrap();
            destroy(&mut g, x);
            drain(&mut g);
            finish(&mut g);
            if c.id == 32968 {
                assert_eq!(hand(&g, p), 1);
                assert_eq!(hand(&g, if p == A { B } else { A }), 0);
            } else {
                assert_eq!(tokens(&g, Subtype::Elephant), 1);
                assert_eq!(g.current_controller(g.battlefield[0]), Some(A));
            }
        }
    }
}
fn replacement(c: &Case) {
    let mut g = game();
    let d = fixture("doomed-traveler", "Doomed Traveler");
    let p = if c.id == 62905 { B } else { A };
    if p == B {
        put(&mut g, &c.def, A);
    } else {
        spell(&mut g, &c.def, vec![]);
    }
    let x = put(&mut g, &d, p);
    let y = put(&mut g, &d, if p == A { B } else { A });
    let (kx, ky) = (key(&g, x), key(&g, y));
    g.refresh_continuous_state().unwrap();
    batch(&mut g);
    at(&g, kx, X);
    at(&g, ky, G);
    assert_eq!(drain(&mut g), 1);
    finish(&mut g);
    assert_eq!(tokens(&g, Subtype::Spirit), 1);
    assert!(
        g.battlefield
            .iter()
            .any(|&i| g.current_has_subtype(i, Subtype::Spirit)
                && g.current_controller(i) != Some(p))
    );
}
fn counters(c: &Case) {
    let mut g = game();
    let s = put(&mut g, &c.def, A);
    g.add_counters(s, P, 5).unwrap();
    if c.id == 46350 {
        destroy(&mut g, s);
        drain(&mut g);
        finish(&mut g);
        end(&mut g);
        finish(&mut g);
        assert_eq!(g.battlefield.len(), 1);
        let y = g.battlefield[0];
        assert_eq!(g.counter_count(y, P), 2);
        g.next_turn();
        g.turn.phase = Phase::FirstMain;
        g.turn.step = None;
        destroy(&mut g, y);
        assert_eq!(drain(&mut g), 1, "copied death trigger");
        finish(&mut g);
        end(&mut g);
        finish(&mut g);
        assert_eq!(g.battlefield.len(), 1);
        assert_eq!(g.counter_count(g.battlefield[0], P), 1);
        return;
    }
    if c.id == 28259 {
        let y = put(&mut g, &body().build(), A);
        g.add_counters(y, P, 2).unwrap();
        g.add_counters(y, M, 8).unwrap();
        drain(&mut g);
        finish(&mut g);
        assert_eq!(g.counter_count(s, P), 6);
    }
    g.add_counters(s, M, 12).unwrap();
    drain(&mut g);
    finish(&mut g);
    assert_eq!(g.battlefield.len(), 1);
    let t = g.battlefield[0];
    assert_eq!(g.object(t).unwrap().kind, ObjectKind::Token);
    assert_eq!(g.current_power(t), Some(if c.id == 28259 { 6 } else { 17 }));
}
fn misc(c: &Case) {
    for yes in [false, true] {
        let mut g = stocked();
        match c.id {
            5753 => {
                let s = put(&mut g, &c.def, A);
                let x = put(&mut g, &body().build(), B);
                destroy(&mut g, s);
                drain(&mut g);
                finish(&mut g);
                if !yes {
                    put(&mut g, &body().build(), A);
                }
                end(&mut g);
                if yes {
                    put(&mut g, &body().build(), A);
                }
                assert!(g.battlefield.contains(&x));
                finish(&mut g);
                assert!(g.battlefield.is_empty());
            }
            6733 => {
                let s = put(&mut g, &c.def, A);
                let y = yes.then(|| put(&mut g, &body().build(), B));
                destroy(&mut g, s);
                drain(&mut g);
                assert_eq!(g.stack.len(), yes as usize);
                finish(&mut g);
                if let Some(y) = y {
                    assert_eq!(g.damage_on(y), 3);
                }
            }
            14121 | 31844 => {
                let y = put(&mut g, &body().build(), A);
                let s = enter(&mut g, c);
                assert_eq!(drain(&mut g), 1);
                if c.id == 31844 {
                    g.stack[0].targets = vec![Target::Object(y)];
                }
                finish(&mut g);
                if c.id == 14121 {
                    assert_eq!(g.player(A).unwrap().library.len(), 4);
                } else {
                    assert_eq!(g.counter_count(y, P), 1);
                }
                if yes {
                    destroy(&mut g, s);
                } else {
                    g.move_object_by_effect(s, H).unwrap();
                }
                assert_eq!(drain(&mut g), yes as usize);
                finish(&mut g);
                if c.id == 14121 {
                    assert_eq!(g.player(A).unwrap().library.len(), 4 - 2 * yes as usize);
                } else {
                    assert_eq!(g.counter_count(y, P), 1 + yes as u32);
                }
            }
            18007 => {
                put(&mut g, &c.def, A);
                for (n, z) in [G, H, X, Zone::Library].into_iter().enumerate() {
                    let x = put(&mut g, &body().build(), if yes { A } else { B });
                    g.move_object_by_effect(x, z).unwrap();
                    drain(&mut g);
                    finish(&mut g);
                    assert_eq!(hand(&g, A), if yes { n + usize::from(n > 0) } else { 0 });
                }
            }
            44951 => {
                let s = g.create_object_from_definition(&c.def, A, G);
                let k = key(&g, s);
                fund(&mut g, "b");
                let t = token(&mut g, if yes { A } else { B });
                destroy(&mut g, t);
                assert_eq!(drain(&mut g), yes as usize);
                finish(&mut g);
                at(&g, k, if yes { F } else { G });
            }
            57132 | 58756 | 68660 => {
                let p = if c.id == 58756 { A } else { B };
                let q = if p == A { B } else { A };
                let x = put(&mut g, &body().build(), p);
                let y = put(&mut g, &body().build(), A);
                let z = put(&mut g, &body().build(), B);
                let targets = match c.id {
                    58756 => vec![],
                    57132 => vec![Target::Object(x)],
                    _ => vec![Target::Object(x), Target::Object(y)],
                };
                spell(&mut g, &c.def, targets);
                if yes {
                    change(&mut g, x, Modification::ChangeController(q));
                }
                let controller = g.current_controller(x).unwrap();
                destroy(&mut g, x);
                drain(&mut g);
                assert_eq!(g.stack.len(), 1);
                if c.id == 58756 {
                    assert_eq!(g.stack[0].controller, controller);
                    assert_eq!(
                        g.stack[0].targets,
                        vec![Target::Object(if yes { y } else { z })]
                    );
                }
                finish(&mut g);
                match c.id {
                    57132 => assert_eq!(life(&g, controller), 17),
                    68660 => assert_eq!(life(&g, A), 23),
                    _ => assert_eq!(g.damage_on(if yes { y } else { z }), 2),
                }
            }
            66119 | 66121 | 75720 => {
                let x = put(&mut g, &c.def, A);
                if yes {
                    destroy(&mut g, x);
                } else {
                    execute(&mut g, A, Effect::sacrifice(ObjectFilter::permanent(), 1));
                }
                assert_eq!(drain(&mut g), 1);
                finish(&mut g);
                assert_eq!(hand(&g, A), 1);
            }
            28454 => {
                let mut g = game();
                if yes {
                    let t = token(&mut g, A);
                    destroy(&mut g, t);
                    drain(&mut g);
                }
                let x = put(&mut g, &body().build(), B);
                let s = enter(&mut g, c);
                drain(&mut g);
                finish(&mut g);
                assert_eq!(hand(&g, A), 0);
                assert_eq!(g.battlefield.contains(&s), yes);
                assert_eq!(g.battlefield.contains(&x), yes);
            }
            24389 => {
                if yes {
                    let t = token(&mut g, B);
                    destroy(&mut g, t);
                    drain(&mut g);
                }
                let x = put(&mut g, &body().build(), B);
                let y = put(&mut g, &body().build(), A);
                let spell = g.create_object_from_definition(&c.def, A, H);
                fund(&mut g, "2bb");
                let action = ironsmith::compute_legal_actions(&g, A)
                    .unwrap()
                    .into_iter()
                    .find(|a| matches!(a,LegalAction::CastSpell{spell_id,..}if *spell_id==spell))
                    .unwrap();
                super::myriad::act(&mut g, A, action, &mut First).unwrap();
                assert!(!g.battlefield.contains(&y));
                assert_eq!(g.stack[0].targets, vec![Target::Object(x)]);
                pop(&mut g);
                assert_eq!(life(&g, B), 18 - yes as i32);
            }
            _ => unreachable!(),
        }
    }
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "owner" => owner(c),
        "damage" => damage(c),
        "history" => history(c),
        "counted" => counted(c),
        "marked" => marked(c),
        "self_dies" => self_dies(c),
        "batch" => simultaneous(c),
        "aura" => aura(c),
        "replacement" => replacement(c),
        "counters" => counters(c),
        "misc" => misc(c),
        _ => unreachable!(),
    }
}
