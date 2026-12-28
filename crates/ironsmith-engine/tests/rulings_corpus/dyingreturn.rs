//! Preserve event causes and zone-change identities when exercising replacements.
use super::*;
use CounterType::{MinusOneMinusOne as M, PlusOnePlusOne as P};
use Zone::{Battlefield as F, Exile as X, Graveyard as G, Hand as H};
use ironsmith::{
    Ability, AbilityKind, AttackTarget, AttackerDeclaration, ChooseSpec, ColorSet, CombatState,
    DecisionMaker, Effect, EffectContext, EffectExecutor, LegalAction, ObjectFilter, ObjectKind,
    StackEntry, StaticAbility, Step, Subtype, Target, TriggerQueue, Until,
    continuous::{ContinuousEffect, EffectTarget, Modification},
    decision::SelectFirstDecisionMaker as First,
    decisions::context::{
        BooleanContext, NumberContext, SelectObjectsContext, SelectOptionsContext,
    },
    effects::{DealDamageEffect, DestroyEffect},
    game_loop::{
        check_and_apply_sbas, put_triggers_on_stack_with_dm, resolve_stack_entry_with,
        try_drain_pending_trigger_events,
    },
    ids::StableId,
};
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
fn return_all(g: &mut GameState, dm: &mut impl DecisionMaker) {
    let effect = Effect::move_to_zone(
        ChooseSpec::All(ObjectFilter::permanent_card().in_zone(Zone::Graveyard)),
        Zone::Battlefield,
        false,
    );
    let src = g.new_object_id();
    g.push_to_stack(StackEntry::ability(src, A, vec![effect]));
    resolve_stack_entry_with(g, dm).unwrap().expect_complete();
}
fn declare(g: &mut GameState, ds: &[(ObjectId, AttackTarget)]) -> TriggerQueue {
    g.turn.phase = Phase::Combat;
    g.turn.step = Some(Step::DeclareAttackers);
    g.mark_combat_phase_started();
    let mut combat = CombatState::default();
    let mut q = TriggerQueue::new();
    let ds = ds
        .iter()
        .map(|(id, target)| {
            g.remove_summoning_sickness(*id);
            AttackerDeclaration {
                creature: *id,
                target: target.clone(),
            }
        })
        .collect::<Vec<_>>();
    g.refresh_continuous_state().unwrap();
    ironsmith::game_loop::apply_attacker_declarations_with_dm(
        g,
        &mut combat,
        &mut q,
        &ds,
        &mut First,
    )
    .unwrap();
    g.combat = Some(combat);
    q
}
fn three() -> GameState {
    let mut g = GameState::new(vec!["Alice".into(), "Bob".into(), "Carol".into()], 20);
    g.turn.active_player = A;
    g.turn.priority_player = Some(A);
    g.turn.turn_number = 2;
    g.turn.phase = Phase::FirstMain;
    g.turn.step = None;
    g
}
#[derive(Default)]
struct Pick {
    replace: Option<ObjectId>,
    chooser: Option<PlayerId>,
    prefer: Option<ObjectId>,
}
impl DecisionMaker for Pick {
    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        c.can_accept
    }
    fn decide_number(&mut self, _: &GameState, c: &NumberContext) -> u32 {
        1u32.clamp(c.min, c.max)
    }
    fn decide_options(&mut self, g: &GameState, c: &SelectOptionsContext) -> Vec<usize> {
        if let Some(x) = self.replace {
            if let Some(o) = c.options.iter().find(|o| o.legal && o.object_id == Some(x)) {
                self.chooser = Some(c.player);
                return vec![o.index];
            }
        }
        First.decide_options(g, c)
    }
    fn decide_objects(&mut self, g: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
        if let Some(x) = self.prefer {
            if c.candidates.iter().any(|o| o.legal && o.id == x) {
                return vec![x];
            }
        }
        First.decide_objects(g, c)
    }
}
fn execute(g: &mut GameState, p: PlayerId, e: Effect) {
    let s = g.new_object_id();
    g.push_to_stack(StackEntry::ability(s, p, vec![e]));
    pop(g);
}
fn batch(g: &mut GameState) {
    execute(g, A, Effect::destroy_all(ObjectFilter::creature()));
}
fn sac(g: &mut GameState, p: PlayerId) {
    execute(g, p, Effect::sacrifice(ObjectFilter::creature(), 1));
}
fn spell(g: &mut GameState, d: &CardDefinition, ts: Vec<Target>) -> StableId {
    let id = g.create_object_from_definition(d, A, Zone::Stack);
    let k = key(g, id);
    g.push_to_stack(StackEntry::new(id, A).with_targets(ts));
    pop(g);
    k
}
fn upkeep(g: &mut GameState) {
    g.turn.phase = Phase::Beginning;
    g.turn.step = Some(Step::Upkeep);
    let mut q = TriggerQueue::new();
    ironsmith::generate_and_queue_step_triggers(g, &mut q);
    put_triggers_on_stack_with_dm(g, &mut q, &mut First).unwrap();
}
fn program(g: &mut GameState, c: &Case, s: ObjectId, x: ObjectId) {
    let p = c
        .def
        .abilities
        .iter()
        .find_map(|a| match &a.kind {
            AbilityKind::Activated(t) => Some(t.effects.clone()),
            _ => None,
        })
        .unwrap();
    g.push_to_stack(StackEntry::ability(s, A, p).with_targets(vec![Target::Object(x)]));
    pop(g);
}
fn tokens(g: &GameState, sub: Subtype) -> usize {
    g.battlefield
        .iter()
        .filter(|&&i| {
            g.object(i).unwrap().kind == ObjectKind::Token && g.current_has_subtype(i, sub)
        })
        .count()
}
fn lifeline(c: &Case) {
    let mut g = game();
    let s = put(&mut g, &c.def, A);
    let a = put(&mut g, &body().build(), A);
    let b = put(&mut g, &body().build(), B);
    let ak = key(&g, a);
    let bk = key(&g, b);
    if c.id == 38774 {
        batch(&mut g);
        drain(&mut g);
        finish(&mut g);
        end(&mut g);
        finish(&mut g);
        at(&g, ak, G);
        at(&g, bk, G);
        return;
    }
    put(&mut g, &body().build(), A);
    destroy(&mut g, a);
    destroy(&mut g, b);
    assert_eq!(drain(&mut g), 2);
    if c.id == 38773 {
        g.move_object_by_effect(s, X).unwrap();
    }
    finish(&mut g);
    at(&g, bk, G);
    let x = at(&g, ak, G);
    if c.id == 38771 {
        let y = g.move_object_by_effect(x, X).unwrap();
        g.move_object_by_effect(y, G).unwrap();
    }
    end(&mut g);
    if c.id == 38770 {
        assert_eq!(g.stack.len(), 2);
        pop(&mut g);
        assert_eq!(g.battlefield.len(), 3);
        assert_eq!(g.stack.len(), 1);
    }
    finish(&mut g);
    let t = at(&g, bk, F);
    assert_eq!(g.current_controller(t), Some(B));
    if c.id == 38771 {
        at(&g, ak, G);
    } else {
        let y = at(&g, ak, F);
        assert_eq!(g.current_controller(y), Some(A));
    }
}
fn lich(c: &Case) {
    use CounterType::Phylactery as Ph;
    let mut g = game();
    let artifact = CardDefinitionBuilder::new(CardId::new(), "Vessel")
        .card_types(vec![CardType::Artifact])
        .with_ability(Ability::static_ability(StaticAbility::shroud()))
        .build();
    let a = (!matches!(c.id, 48843 | 48846)).then(|| put(&mut g, &artifact, A));
    let x = g.create_object_from_definition(&c.def, A, G);
    let k = key(&g, x);
    if c.id == 48842 {
        let t = g.create_object_from_definition(&artifact, A, G);
        let tk = key(&g, t);
        return_all(&mut g, &mut First);
        let y = at(&g, tk, F);
        assert_eq!(g.counter_count(y, Ph), 0);
    } else {
        return_all(&mut g, &mut First);
    }
    let z = at(&g, k, F);
    if let Some(host) = a {
        assert_eq!(g.counter_count(host, Ph), 1);
        assert_eq!(drain(&mut g), 0);
        if c.id == 48845 {
            let other = put(&mut g, &artifact, A);
            g.add_counters(other, Ph, 1).unwrap();
            g.move_object_by_effect(host, X).unwrap();
            assert_eq!(drain(&mut g), 0);
            at(&g, k, F);
            g.move_object_by_effect(other, X).unwrap();
        } else {
            g.move_object_by_effect(host, X).unwrap();
        }
    }
    assert_eq!(drain(&mut g), 1);
    assert_eq!(g.stack[0].object_id, z);
    if c.id == 48846 {
        assert_eq!(drain(&mut g), 0);
        let id = g.stack[0].target_id();
        execute(&mut g, B, Effect::counter(ChooseSpec::SpecificObject(id)));
        assert!(g.stack.is_empty());
        assert_eq!(drain(&mut g), 1);
    }
    pop(&mut g);
    at(&g, k, G);
}
fn returned(c: &Case) {
    let mut g = game();
    let s = put(&mut g, &c.def, A);
    let mut d = fixture("doomed-traveler", "Doomed Traveler");
    if c.id == 34480 {
        d = fixture("raging-goblin", "Raging Goblin");
    }
    let x = g.create_object_from_definition(&d, A, G);
    let k = key(&g, x);
    if c.id < 40000 {
        super::myriad::fund(&mut g, "1");
        let mut q = declare(&mut g, &[(s, AttackTarget::Player(B))]);
        put_triggers_on_stack_with_dm(&mut g, &mut q, &mut First).unwrap();
        assert_eq!(g.stack.len(), 1);
        assert!(g.stack[0].targets.is_empty());
        resolve_stack_entry_with(&mut g, &mut Pick::default())
            .unwrap()
            .expect_complete();
        drain(&mut g);
        assert_eq!(g.stack.len(), 1);
        assert_eq!(g.stack[0].targets, vec![Target::Object(x)]);
        at(&g, k, G);
        if c.id == 34485 {
            let mut h = g.clone();
            h.move_object_by_effect(x, X).unwrap();
            pop(&mut h);
            at(&h, k, X);
        }
        pop(&mut g);
    } else if c.id < 70000 {
        put(&mut g, &body().build(), A);
        end(&mut g);
        assert_eq!(g.stack.len(), 1);
        pop(&mut g);
    } else {
        program(&mut g, c, s, x);
    }
    let y = at(&g, k, F);
    if c.id < 40000 {
        assert_eq!(g.counter_count(y, CounterType::Corpse), 1);
    }
    if c.id == 34480 {
        assert!(g.object_has_ability(y, &StaticAbility::haste()));
        assert_eq!(g.combat.as_ref().unwrap().attackers.len(), 1);
        assert_eq!(g.combat.as_ref().unwrap().attackers[0].creature, s);
    }
    if matches!(c.id, 34482 | 61788) {
        g.move_object_by_effect(s, X).unwrap();
    }
    if c.id == 34484 {
        g.remove_counters(y, CounterType::Corpse, 1, None, None)
            .unwrap();
    }
    if c.id == 74894 {
        assert!(g.object_has_ability(y, &StaticAbility::haste()));
        change(&mut g, y, Modification::RemoveAllAbilities);
        let mut h = g.clone();
        end(&mut h);
        finish(&mut h);
        at(&h, k, X);
    }
    if c.id == 74892 {
        let mut h = g.clone();
        execute(
            &mut h,
            A,
            Effect::move_to_zone(ChooseSpec::SpecificObject(y), X, false),
        );
        let e = at(&h, k, X);
        let new = h.move_object_by_effect(e, F).unwrap();
        end(&mut h);
        finish(&mut h);
        assert_eq!(at(&h, k, F), new);
    }
    for z in [G, H] {
        let mut h = g.clone();
        execute(
            &mut h,
            B,
            Effect::move_to_zone(ChooseSpec::SpecificObject(y), z, false),
        );
        at(&h, k, X);
        assert_eq!(drain(&mut h), 0);
    }
}
fn rayami(c: &Case) {
    let mut g = game();
    let s = put(&mut g, &c.def, A);
    let d = match c.id {
        52306 => CardDefinitionBuilder::new(CardId::new(), "Vehicle")
            .card_types(vec![CardType::Artifact])
            .subtypes(vec![Subtype::Vehicle])
            .power_toughness(PowerToughness::fixed(2, 3))
            .with_ability(Ability::static_ability(StaticAbility::flying()))
            .build(),
        52307 => fixture("serra-ascendant", "Serra Ascendant"),
        52308 => fixture("white-knight", "White Knight"),
        _ => fixture("serra-angel", "Serra Angel"),
    };
    let x = put(&mut g, &d, B);
    let k = key(&g, x);
    if c.id == 52306 {
        change(
            &mut g,
            x,
            Modification::AddCardTypes(vec![CardType::Creature]),
        );
    }
    if c.id == 52307 {
        g.gain_life(B, 20);
        g.gain_life(A, 20);
        g.refresh_continuous_state().unwrap();
        assert!(g.object_has_ability(x, &StaticAbility::flying()));
    }
    destroy(&mut g, x);
    let e = at(&g, k, X);
    assert_eq!(g.counter_count(e, CounterType::Blood), 1);
    let s = if c.id == 52311 {
        g.move_object_by_effect(s, H).unwrap();
        put(&mut g, &c.def, B)
    } else {
        s
    };
    g.refresh_continuous_state().unwrap();
    assert_eq!(
        g.object_has_ability(s, &StaticAbility::flying()),
        c.id == 52311
    );
    if c.id == 52307 {
        assert!(g.object_has_ability(s, &StaticAbility::lifelink()));
    }
    if c.id == 52308 {
        use ironsmith::ability::ProtectionFrom;
        for color in [ColorSet::BLACK, ColorSet::BLUE] {
            assert_eq!(
                g.object_has_ability(s, &StaticAbility::protection(ProtectionFrom::Color(color))),
                color == ColorSet::BLACK
            );
        }
    }
}
fn competition(c: &Case) {
    for ours in [true, false] {
        let mut g = three();
        let s = put(&mut g, &c.def, A);
        let other = if c.id == 52258 {
            put(&mut g, &c.def, PlayerId(2))
        } else {
            put(&mut g, &fixture("rest-in-peace", "Rest in Peace"), A)
        };
        let x = if c.id == 15283 {
            s
        } else {
            put(&mut g, &body().build(), B)
        };
        let k = key(&g, x);
        let mut dm = Pick {
            replace: Some(if ours { s } else { other }),
            ..Default::default()
        };
        g.refresh_continuous_state().unwrap();
        g.push_to_stack(StackEntry::ability(
            other,
            A,
            vec![Effect::new(DestroyEffect::with_spec(
                ChooseSpec::SpecificObject(x),
            ))],
        ));
        resolve_stack_entry_with(&mut g, &mut dm)
            .unwrap()
            .expect_complete();
        assert_eq!(dm.chooser, Some(if c.id == 15283 { A } else { B }));
        let y = at(&g, k, X);
        match c.id {
            15283 => assert_eq!(
                g.counter_count(y, CounterType::Egg),
                if ours { 3 } else { 0 }
            ),
            26943 => {
                upkeep(&mut g);
                finish(&mut g);
                at(&g, k, if ours { F } else { X });
            }
            52258 => {
                assert_eq!(g.counter_count(s, P), if ours { 3 } else { 0 });
                assert_eq!(g.counter_count(other, P), if ours { 0 } else { 3 });
            }
            52309 => assert_eq!(g.counter_count(y, CounterType::Blood), u32::from(ours)),
            44854 | 71962 => {
                assert_eq!(drain(&mut g), usize::from(ours));
                if ours {
                    super::myriad::fund(&mut g, "2");
                    pop(&mut g);
                    assert_eq!(
                        tokens(
                            &g,
                            if c.id == 44854 {
                                Subtype::Saproling
                            } else {
                                Subtype::Pest
                            }
                        ),
                        1
                    );
                }
            }
            _ => unreachable!(),
        }
    }
}
fn replace(c: &Case) {
    let mut g = game();
    let s = put(&mut g, &c.def, A);
    let sk = key(&g, s);
    match c.id {
        2097 | 18367 => {
            let x = put(&mut g, &fixture("forest", "Forest"), B);
            let k = key(&g, x);
            change(
                &mut g,
                x,
                Modification::AddCardTypes(vec![CardType::Creature]),
            );
            destroy(&mut g, x);
            let y = at(&g, k, X);
            if c.id == 18367 {
                assert_eq!(g.counter_count(y, CounterType::Ice), 1);
                assert!(
                    !ironsmith::compute_legal_actions(&g, A)
                        .unwrap()
                        .contains(&LegalAction::PlayLand { land_id: y })
                );
            } else {
                let a = put(&mut g, &body().build(), B);
                let ak = key(&g, a);
                change(
                    &mut g,
                    a,
                    Modification::SetCardTypes(vec![CardType::Enchantment]),
                );
                destroy(&mut g, a);
                at(&g, ak, G);
            }
        }
        15282 => {
            g.move_object_by_effect(s, X).unwrap();
            upkeep(&mut g);
            assert!(g.stack.is_empty());
            at(&g, sk, X);
        }
        18365 | 18366 => {
            let x = put(&mut g, &fixture("grizzly-bears", "Grizzly Bears"), B);
            let k = key(&g, x);
            if c.id == 18366 {
                g.object_mut(x).unwrap().owner = A;
            }
            destroy(&mut g, x);
            let y = at(&g, k, X);
            assert_eq!(g.counter_count(y, CounterType::Ice), 1);
            super::myriad::fund(&mut g, "1g");
            let legal = |g: &GameState| {
                ironsmith::compute_legal_actions(g, A)
                    .unwrap()
                    .iter()
                    .any(|a| matches!(a,LegalAction::CastSpell{spell_id,..}if *spell_id==y))
            };
            assert_eq!(legal(&g), c.id == 18365);
            g.move_object_by_effect(s, H).unwrap();
            assert!(!legal(&g));
            put(&mut g, &c.def, A);
            assert_eq!(legal(&g), c.id == 18365);
        }
        49735 => {
            for mode in 0..3 {
                let mut h = g.clone();
                match mode {
                    0 => sac(&mut h, A),
                    1 => hit(&mut h, s, s, 9),
                    _ => {
                        h.add_counters(s, M, 9).unwrap();
                    }
                }
                drain(&mut h);
                at(&h, sk, X);
            }
        }
        53425 | 55902 => {
            let d = fixture("damnation", "Damnation");
            let d = if c.id == 53425 {
                CardDefinitionBuilder::new(CardId::new(), "Cleanse")
                    .card_types(vec![CardType::Sorcery])
                    .with_spell_effect(vec![Effect::destroy_all(ObjectFilter::permanent())])
                    .build()
            } else {
                d
            };
            let k = spell(&mut g, &d, vec![]);
            at(&g, sk, if c.id == 53425 { X } else { G });
            at(&g, k, G);
        }
        55900 | 55903 => {
            let x = put(&mut g, &body().build(), A);
            let k = key(&g, x);
            change(&mut g, x, Modification::SetColors(ColorSet::RED));
            if c.id == 55900 {
                batch(&mut g);
                at(&g, sk, G);
            } else {
                destroy(&mut g, x);
                let t = put(&mut g, &body().color_indicator(ColorSet::RED).build(), A);
                let tk = key(&g, t);
                change(&mut g, t, Modification::SetColors(ColorSet::WHITE));
                destroy(&mut g, t);
                at(&g, tk, G);
            }
            at(&g, k, X);
        }
        55901 => {
            let k = spell(&mut g, &fixture("infest", "Infest"), vec![]);
            at(&g, sk, F);
            at(&g, k, X);
            drain(&mut g);
            at(&g, sk, G);
        }
        73600 => {
            let x = put(&mut g, &body().build(), B);
            let k = key(&g, x);
            batch(&mut g);
            at(&g, sk, G);
            at(&g, k, X);
        }
        73926 => {
            let x = put(&mut g, &body().build(), B);
            let y = g.create_token_object_from_definition(&body().build(), B, F);
            g.move_object_by_effect(x, X).unwrap();
            g.move_object_by_effect(y, X).unwrap();
            drain(&mut g);
            end(&mut g);
            finish(&mut g);
            assert_eq!(tokens(&g, Subtype::Rat), 2);
        }
        _ => {
            let d = fixture("doomed-traveler", "Doomed Traveler");
            for token in [false, true] {
                let mut h = g.clone();
                let x = if token {
                    h.create_token_object_from_definition(&d, B, F)
                } else {
                    put(&mut h, &d, B)
                };
                let k = key(&h, x);
                let mut base = h.clone();
                base.move_object_by_effect(s, H).unwrap();
                destroy(&mut base, x);
                assert_eq!(drain(&mut base), 1);
                destroy(&mut h, x);
                let dies = token && matches!(c.id, 35828 | 35830 | 66704 | 66707);
                at(&h, k, if dies { G } else { X });
                assert_eq!(drain(&mut h), usize::from(dies));
                if c.id == 52255 {
                    assert_eq!(h.counter_count(s, P), 1);
                }
                if matches!(c.id, 35828 | 35830) {
                    assert_eq!(tokens(&h, Subtype::Zombie), usize::from(!token));
                }
            }
        }
    }
}
fn hurt(c: &Case) {
    let mut g = game();
    if matches!(c.id, 14293 | 14295 | 24328 | 40560 | 40561) {
        let x = creature(&mut g, "Small", 2, 2);
        let k = key(&g, x);
        let y = put(&mut g, &body().build(), B);
        let yk = key(&g, y);
        let z = put(&mut g, &body().build(), A);
        let zk = key(&g, z);
        spell(&mut g, &c.def, vec![]);
        at(&g, k, F);
        assert_eq!(g.current_toughness(x), Some(0));
        assert_eq!(g.current_toughness(y), Some(3));
        drain(&mut g);
        at(&g, k, if c.id >= 40560 { G } else { X });
        sac(&mut g, B);
        let sacrificed = g
            .object(g.find_object_by_stable_id(yk).unwrap())
            .unwrap()
            .zone;
        change(&mut g, z, Modification::ChangeController(B));
        assert_eq!(g.current_controller(z), Some(B));
        destroy(&mut g, z);
        let changed = g
            .object(g.find_object_by_stable_id(zk).unwrap())
            .unwrap()
            .zone;
        let t = put(&mut g, &body().build(), B);
        let tk = key(&g, t);
        assert_eq!(g.current_toughness(t), Some(5));
        destroy(&mut g, t);
        let late = g
            .object(g.find_object_by_stable_id(tk).unwrap())
            .unwrap()
            .zone;
        assert_eq!(
            [sacrificed, changed, late],
            [X; 3],
            "sacrificed, control changed, late entrant"
        );
        return;
    }
    let x = put(&mut g, &body().subtypes(vec![Subtype::Spirit]).build(), B);
    let k = key(&g, x);
    if matches!(c.id, 2534 | 49102) {
        spell(&mut g, &c.def, vec![Target::Object(x)]);
        assert!(g.damage_on(x) > 0);
        let mut h = g.clone();
        sac(&mut h, B);
        at(&h, k, X);
        g.add_counters(x, M, 6).unwrap();
        drain(&mut g);
        at(&g, k, X);
        return;
    }
    let s = put(&mut g, &c.def, A);
    if c.id == 45458 {
        program(&mut g, c, s, x);
    } else {
        hit(&mut g, s, x, 1);
    }
    assert_eq!(g.damage_on(x), 1);
    let mut h = g.clone();
    destroy(&mut h, x);
    at(&h, k, X);
    if matches!(c.id, 37715 | 37717) {
        batch(&mut g);
        at(&g, k, X);
    } else {
        g.move_object_by_effect(s, H).unwrap();
        destroy(&mut g, x);
        at(&g, k, if c.id == 45458 { X } else { G });
    }
}
fn morbid(c: &Case) {
    for n in [0, 1, 3] {
        let mut g = game();
        for _ in 0..4 {
            g.create_object_from_definition(&body().build(), A, Zone::Library);
        }
        for _ in 0..n {
            let x = if c.id == 20536 {
                g.create_token_object_from_definition(&body().build(), B, F)
            } else {
                put(&mut g, &body().build(), B)
            };
            let k = key(&g, x);
            destroy(&mut g, x);
            if c.id == 20534 {
                let y = at(&g, k, G);
                g.move_object_by_effect(y, X).unwrap();
            }
        }
        drain(&mut g);
        match c.id {
            38728 => {
                spell(&mut g, &c.def, vec![]);
                assert_eq!(g.player(A).unwrap().life, if n > 0 { 28 } else { 24 });
            }
            25436 | 25437 => {
                let x = g.create_object_from_definition(&body().build(), A, G);
                let k = key(&g, x);
                spell(&mut g, &c.def, vec![Target::Object(x)]);
                at(&g, k, H);
                assert_eq!(tokens(&g, Subtype::Saproling), if n > 0 { 2 } else { 0 });
            }
            20534..=20536 | 43658 => {
                let x = g.create_object_from_definition(&c.def, A, H);
                g.move_object_by_effect(x, F).unwrap();
                assert_eq!(drain(&mut g), usize::from(n > 0));
                finish(&mut g);
                if c.id != 43658 {
                    assert_eq!(tokens(&g, Subtype::Spirit), usize::from(n > 0));
                }
            }
            _ => {
                put(&mut g, &c.def, A);
                end(&mut g);
                assert_eq!(g.stack.len(), usize::from(n > 0));
                if n == 0 {
                    let x = put(&mut g, &body().build(), B);
                    destroy(&mut g, x);
                    assert_eq!(drain(&mut g), 0);
                }
                if matches!(c.id, 15954 | 70282) {
                    finish(&mut g);
                    assert_eq!(g.player(A).unwrap().hand.len(), usize::from(n > 0));
                }
            }
        }
    }
}
fn wheel(c: &Case) {
    let mut g = game();
    let s = put(&mut g, &c.def, A);
    assert!(g.attach_object_to_target(s, ironsmith::object::AttachmentTarget::Player(B)));
    if c.id == 74871 {
        let x = g.create_token_object_from_definition(
            &fixture("doomed-traveler", "Doomed Traveler"),
            B,
            F,
        );
        let k = key(&g, x);
        destroy(&mut g, x);
        at(&g, k, G);
        assert_eq!(drain(&mut g), 1);
        assert!(g.find_object_by_stable_id(k).is_none());
        assert!(g.player(B).unwrap().library.is_empty());
    } else {
        let mut ks = vec![];
        for _ in 0..3 {
            let x = g.create_object_from_definition(&body().build(), B, Zone::Library);
            ks.push(key(&g, x));
        }
        execute(&mut g, B, Effect::mill(2));
        assert_eq!(g.player(B).unwrap().library.len(), 3);
        for k in &ks[1..] {
            let y = at(&g, *k, Zone::Library);
            assert!(g.player(B).unwrap().library[..2].contains(&y));
        }
        if c.id == 74872 {
            let a = put(&mut g, &body().build(), B);
            let k = key(&g, a);
            destroy(&mut g, a);
            assert_eq!(g.player(B).unwrap().library[0], at(&g, k, Zone::Library));
            let y = g.create_object_from_definition(&body().build(), B, H);
            let k = key(&g, y);
            execute(&mut g, B, Effect::discard(1));
            assert_eq!(g.player(B).unwrap().library[0], at(&g, k, Zone::Library));
        }
    }
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "lifeline" => lifeline(c),
        "lich" => lich(c),
        "returned" => returned(c),
        "rayami" => rayami(c),
        "competition" => competition(c),
        "replace" => replace(c),
        "hurt" => hurt(c),
        "morbid" => morbid(c),
        "wheel" => wheel(c),
        _ => unreachable!(),
    }
}
