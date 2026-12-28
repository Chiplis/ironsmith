//! Observe each replacement before the next state-based action check.
use super::*;
use CounterType::{MinusOneMinusOne as Minus, PlusOnePlusOne as Plus, Shield};
use ironsmith::{
    AbilityKind, AttackTarget, AttackerInfo, ChooseSpec, CombatState, Effect, EffectContext,
    EffectExecutor, StackEntry, StaticAbility, Subtype, Target, Until,
    continuous::{ContinuousEffect, EffectTarget, Modification},
    decision::SelectFirstDecisionMaker,
    effects::{DealDamageEffect, DestroyEffect},
    game_loop::{execute_combat_damage_step, resolve_stack_entry_with},
    object::AttachmentTarget,
    rules::state_based::apply_state_based_actions_with,
};
fn resolve(g: &mut GameState, e: StackEntry) {
    g.push_to_stack(e);
    resolve_stack_entry_with(g, &mut SelectFirstDecisionMaker)
        .unwrap()
        .expect_complete();
}
fn sba(g: &mut GameState) {
    apply_state_based_actions_with(g, &mut SelectFirstDecisionMaker).unwrap();
}
fn change(g: &mut GameState, id: ObjectId, m: Modification) {
    let src = g.new_object_id();
    g.effect_store.continuous_effects.add_effect(
        ContinuousEffect::new(src, A, EffectTarget::Specific(id), m).until(Until::EndOfTurn),
    );
    g.refresh_continuous_state().unwrap();
}
fn cast(c: &Case, g: &mut GameState, target: Option<ObjectId>) {
    let id = g.create_object_from_definition(&c.def, A, Zone::Stack);
    resolve(
        g,
        StackEntry::new(id, A).with_targets(target.into_iter().map(Target::Object).collect()),
    );
}
fn enter(c: &Case, g: &mut GameState) -> ObjectId {
    let old = g.battlefield.clone();
    cast(c, g, None);
    *g.battlefield
        .iter()
        .find(|id| !old.contains(id))
        .expect("permanent entered")
}
fn ability(c: &Case, src: ObjectId, triggered: bool, n: usize) -> StackEntry {
    let effects = c
        .def
        .abilities
        .iter()
        .filter_map(|a| match &a.kind {
            AbilityKind::Activated(x) if !triggered => Some(x.effects.clone()),
            AbilityKind::Triggered(x) if triggered => Some(x.effects.clone()),
            _ => None,
        })
        .nth(n)
        .expect("printed ability");
    StackEntry::ability(src, A, effects)
}
fn hit(g: &mut GameState, src: ObjectId, to: ChooseSpec, amount: i32, bypass: bool) {
    let controller = g.current_controller(src).unwrap();
    DealDamageEffect::new(amount, to)
        .with_unpreventable(bypass)
        .execute(g, &mut EffectContext::new_default(src, controller))
        .unwrap();
}
fn destroy(g: &mut GameState, id: ObjectId) {
    DestroyEffect::with_spec(ChooseSpec::SpecificObject(id))
        .execute(g, &mut EffectContext::new_default(id, A))
        .unwrap();
}
fn sacrifice(g: &mut GameState, id: ObjectId) {
    let controller = g.current_controller(id).unwrap();
    resolve(
        g,
        StackEntry::ability(id, controller, vec![Effect::sacrifice_source()]),
    );
    assert!(!g.battlefield.contains(&id));
}
fn body(g: &mut GameState, owner: PlayerId) -> ObjectId {
    let d = CardDefinitionBuilder::new(CardId::new(), "Recipient")
        .card_types(vec![CardType::Creature])
        .power_toughness(PowerToughness::fixed(2, 5))
        .haste()
        .build();
    g.create_object_from_definition(&d, owner, Zone::Battlefield)
}
fn attack(id: ObjectId) -> CombatState {
    let mut combat = CombatState::default();
    combat.attackers.push(AttackerInfo {
        creature: id,
        target: AttackTarget::Player(B),
    });
    combat
}

// For trigger instructions we begin at resolution with a legal chosen target.
struct ChooseSource(ObjectId);
impl ironsmith::DecisionMaker for ChooseSource {
    fn decide_objects(
        &mut self,
        _: &GameState,
        _: &ironsmith::decisions::context::SelectObjectsContext,
    ) -> Vec<ObjectId> {
        vec![self.0]
    }
}
use ironsmith::{
    CardType::*,
    ChooseSpec::{SpecificObject as Obj, SpecificPlayer as Pl},
    ColorSet as Cs,
    Target::{Object as O, Player as P},
    TriggerQueue,
    ability::ProtectionFrom,
    game_loop::{
        compute_legal_targets, extract_target_requirements_from_program_with_modes as reqs,
        put_triggers_on_stack_with_dm, try_drain_pending_trigger_events,
    },
};
const BF: Zone = Zone::Battlefield;
const ST: Zone = Zone::Stack;
const GY: Zone = Zone::Graveyard;
fn put(c: &Case, g: &mut GameState) -> ObjectId {
    let s = g.create_object_from_definition(&c.def, A, BF);
    refresh(g);
    s
}
fn refresh(g: &mut GameState) {
    g.refresh_continuous_state().unwrap();
    g.update_cant_effects();
}
fn spell(g: &mut GameState, d: &CardDefinition, targets: Vec<Target>, x: u32) {
    let s = g.create_object_from_definition(d, A, ST);
    g.object_mut(s).unwrap().x_value = Some(x);
    resolve(g, StackEntry::new(s, A).with_targets(targets).with_x(x));
    refresh(g);
}
fn prevent(g: &mut GameState, t: ChooseSpec) {
    let s = g.new_object_id();
    resolve(
        g,
        StackEntry::ability(
            s,
            A,
            vec![Effect::prevent_all_damage_to_target(t, Until::EndOfTurn)],
        ),
    );
}
fn protect_color(g: &mut GameState, x: ObjectId) {
    change(
        g,
        x,
        Modification::AddAbility(StaticAbility::protection(ProtectionFrom::Color(Cs::RED))),
    );
}
fn legal(g: &GameState, s: ObjectId, p: PlayerId, x: ObjectId) -> bool {
    compute_legal_targets(g, &ChooseSpec::target_permanent(), p, Some(s)).contains(&O(x))
}
fn life(g: &GameState, p: PlayerId) -> i32 {
    g.player(p).unwrap().life
}
fn stock(g: &mut GameState, p: PlayerId, z: Zone, n: usize) {
    for i in 0..n {
        let d = CardDefinitionBuilder::new(CardId::new(), format!("Reserve {i}"))
            .card_types(vec![Land])
            .build();
        g.create_object_from_definition(&d, p, z);
    }
}
fn pending(g: &mut GameState, s: ObjectId) -> TriggerQueue {
    let mut q = TriggerQueue::new();
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    q.entries.retain(|e| e.source == s);
    q
}
fn clash(g: &mut GameState, a: ObjectId, b: ObjectId, first: bool) {
    let mut t = attack(a);
    t.blocked_attackers.insert(a);
    t.blockers.insert(a, vec![b]);
    t.block_declaration_complete = true;
    refresh(g);
    if first {
        execute_combat_damage_step(g, &t, true);
        refresh(g);
    }
    execute_combat_damage_step(g, &t, false);
    refresh(g);
}
fn resolve_entry(c: &Case, g: &mut GameState, t: Option<ObjectId>) {
    struct Etb(Option<ObjectId>);
    impl ironsmith::DecisionMaker for Etb {
        fn decide_targets(
            &mut self,
            _: &GameState,
            ctx: &ironsmith::decisions::context::TargetsContext,
        ) -> Vec<Target> {
            let target = O(self.0.expect("expected no target"));
            assert!(ctx.requirements[0].legal_targets.contains(&target));
            vec![target]
        }
    }
    let x = enter(c, g);
    let mut q = pending(g, x);
    assert_eq!(q.entries.len(), 1);
    put_triggers_on_stack_with_dm(g, &mut q, &mut Etb(t)).unwrap();
    resolve_stack_entry_with(g, &mut SelectFirstDecisionMaker)
        .unwrap()
        .expect_complete();
    refresh(g);
}
fn after(c: &Case) {
    for stop in [false, true] {
        let g = &mut game();
        let y = body(g, B);
        let a = body(g, A);
        if stop {
            prevent(g, Pl(B));
            if matches!(c.id, 54041 | 68415 | 15383) {
                prevent(g, Obj(if c.id == 54041 { a } else { y }));
            }
        }
        match c.id {
            6879 | 51716 | 59699 => {
                stock(g, B, Zone::Hand, 3);
                spell(
                    g,
                    &c.def,
                    if c.id == 59699 { vec![] } else { vec![P(B)] },
                    2,
                );
                assert_eq!(g.player(B).unwrap().hand.len(), 1);
                assert_eq!(g.player(B).unwrap().graveyard.len(), 2);
                assert_eq!(
                    life(g, B),
                    if stop {
                        20
                    } else if c.id == 6879 {
                        17
                    } else {
                        18
                    }
                );
            }
            7826 | 27597 => {
                let n = if c.id == 7826 {
                    spell(g, &c.def, vec![P(B)], 3);
                    3
                } else {
                    let s = put(c, g);
                    resolve(g, ability(c, s, true, 0));
                    1
                };
                assert_eq!(g.damage_on(y), n);
                assert_eq!(life(g, B), if stop { 20 } else { 20 - n as i32 });
            }
            13809 => {
                spell(g, &c.def, vec![], 0);
                assert!(!g.battlefield.contains(&y));
                assert_eq!(life(g, B), if stop { 20 } else { 18 });
            }
            15383 => {
                change(g, a, Modification::SetColors(Cs::BLACK));
                spell(g, &c.def, vec![O(y)], 0);
                assert!(!g.battlefield.contains(&y));
            }
            23695 => {
                hit(g, a, Pl(B), 3, false);
                spell(g, &c.def, vec![P(B)], 0);
                assert_eq!(life(g, B), if stop { 20 } else { 14 });
            }
            24155 => {
                spell(g, &c.def, vec![P(B)], 0);
                assert_eq!(life(g, B), 16);
                resolve(g, StackEntry::ability(y, B, vec![Effect::gain_life(3)]));
                assert_eq!(life(g, B), 16);
            }
            45171 => {
                stock(g, B, Zone::Hand, 7);
                let s = put(c, g);
                resolve(g, ability(c, s, false, 2).with_targets(vec![P(B)]));
                assert!(!g.battlefield.contains(&y));
                assert!(g.player(B).unwrap().hand.is_empty());
                assert_eq!(life(g, B), if stop { 20 } else { 13 });
            }
            54041 => {
                stock(g, A, Zone::Library, 1);
                spell(g, &c.def, vec![O(a)], 0);
                assert_eq!(g.damage_on(a), u32::from(!stop));
                assert!(g.object_has_ability(a, &StaticAbility::trample()));
                assert_eq!(g.player(A).unwrap().hand.len(), 1);
            }
            68415 => {
                change(g, y, Modification::AddAbility(StaticAbility::flying()));
                resolve_entry(c, g, None);
                assert_eq!(g.damage_on(y), u32::from(!stop));
                assert!(g.is_tapped(y), "Hellkite, damage prevented = {stop}");
                assert!(!g.is_tapped(a));
            }
            72844 => {
                let s = put(c, g);
                g.push_to_stack(ability(c, s, true, 0));
                resolve_stack_entry_with(g, &mut Accept)
                    .unwrap()
                    .expect_complete();
                assert!(!g.battlefield.contains(&s));
                assert_eq!(life(g, B), if stop { 20 } else { 16 });
            }
            _ => unreachable!(),
        }
    }
}
struct Accept;
impl ironsmith::DecisionMaker for Accept {
    fn decide_boolean(
        &mut self,
        _: &GameState,
        c: &ironsmith::decisions::context::BooleanContext,
    ) -> bool {
        c.can_accept
    }
}
fn prohibit(c: &Case) {
    let g = &mut game();
    let t = body(g, A);
    let y = body(g, B);
    change(g, y, Modification::SetColors(Cs::RED));
    protect_color(g, t);
    assert!(!legal(g, y, B, t));
    hit(g, y, Obj(t), 2, false);
    assert_eq!(g.damage_on(t), 0);
    match c.id {
        7786 | 7787 => spell(g, &c.faces[1], vec![P(B)], 0),
        32605 | 32606 | 34492 | 34493 => spell(g, &c.def, vec![], 0),
        40567 => {
            let x = put(c, g);
            let z = body(g, B);
            protect_color(g, z);
            let power = g.calculated_power(x).unwrap();
            clash(g, x, z, false);
            assert_eq!(g.damage_on(z), power as u32);
            return;
        }
        _ => {
            put(c, g);
        }
    }
    assert!(!legal(g, y, B, t));
    let combat = matches!(c.id, 25096 | 25097);
    assert!(!g.can_prevent_damage_of_kind(true));
    if combat {
        let x = body(g, A);
        let z = body(g, B);
        change(g, x, Modification::SetColors(Cs::RED));
        protect_color(g, z);
        hit(g, x, Obj(z), 2, false);
        assert_eq!(g.damage_on(z), 0);
        clash(g, x, z, false);
        assert_eq!(g.damage_on(z), 2);
        return;
    }
    prevent(g, Obj(t));
    hit(g, y, Obj(t), 2, false);
    if c.id == 21710 {
        assert_eq!(g.counter_count(t, Minus), 2);
    } else {
        assert_eq!(g.damage_on(t), 2);
    }
    if matches!(c.id, 7787 | 32605 | 34492) {
        let hydra = subject(&json!({"route":"phytohydra","faces":["Phytohydra"]})).remove(0);
        let h = g.create_object_from_definition(&hydra, A, BF);
        refresh(g);
        hit(g, y, Obj(h), 2, false);
        assert_eq!(g.damage_on(h), 0);
        assert_eq!(g.counter_count(h, Plus), 2);
    }
    if matches!(c.id, 38567 | 38575) {
        let hydra =
            subject(&json!({"route":"ironscale-hydra","faces":["Ironscale Hydra"]})).remove(0);
        let h = g.create_object_from_definition(&hydra, B, BF);
        let x = body(g, A);
        clash(g, x, h, false);
        assert_eq!(g.counter_count(h, Plus), 1);
        assert_eq!(g.damage_on(h), 2);
    }
}
fn observe(c: &Case) {
    for stop in [false, true] {
        let g = &mut game();
        let x = body(g, B);
        let y = body(g, A);
        let s = if c.id == 4583 {
            g.create_object_from_definition(&c.def, A, ST)
        } else {
            put(c, g)
        };
        if stop && c.id != 74898 {
            for to in [Pl(A), Pl(B), Obj(x), Obj(y)] {
                prevent(g, to);
            }
        }
        match c.id {
            4586 | 21017 => {
                stock(g, B, Zone::Hand, 3);
                if c.id == 21017 {
                    g.set_chosen_player(s, B);
                }
                hit(g, s, Pl(B), 1, false);
                let mut q = pending(g, s);
                assert_eq!(q.entries.len(), usize::from(!stop));
                if c.id == 21017 && !stop {
                    put_triggers_on_stack_with_dm(g, &mut q, &mut SelectFirstDecisionMaker)
                        .unwrap();
                    resolve_stack_entry_with(g, &mut SelectFirstDecisionMaker)
                        .unwrap()
                        .expect_complete();
                }
                assert_eq!(
                    g.player(B).unwrap().hand.len(),
                    if c.id == 21017 && !stop { 2 } else { 3 }
                );
            }
            4583 | 75637 => {
                if c.id == 4583 {
                    hit(g, x, Pl(A), 2, false);
                } else {
                    hit(g, y, Obj(x), 2, false);
                }
                let p = if c.id == 4583 {
                    c.def.spell_effect.as_ref().unwrap().clone()
                } else {
                    c.def
                        .abilities
                        .iter()
                        .find_map(|a| {
                            if let AbilityKind::Activated(t) = &a.kind {
                                Some(t.effects.clone())
                            } else {
                                None
                            }
                        })
                        .unwrap()
                };
                let r = reqs(g, &p, A, Some(s), None);
                assert_eq!(r.iter().any(|q| q.legal_targets.contains(&O(x))), !stop);
                if !stop {
                    let e = if c.id == 4583 {
                        StackEntry::new(s, A)
                    } else {
                        ability(c, s, false, 0)
                    };
                    resolve(g, e.with_targets(vec![O(x)]));
                    assert!(!g.battlefield.contains(&x));
                    assert_eq!(life(g, A), if c.id == 4583 { 18 } else { 20 });
                }
            }
            17308 => {
                g.turn.active_player = B;
                hit(g, x, Pl(A), 3, false);
                resolve(g, ability(c, s, true, 0));
                assert_eq!(g.counter_count(s, Plus), if stop { 0 } else { 3 });
            }
            54274 => {
                hit(g, x, Obj(y), 2, false);
                let q = pending(g, s);
                assert_eq!(q.entries.len(), usize::from(!stop));
            }
            74898 => {
                if stop {
                    g.add_counters(x, Shield, 1).unwrap();
                }
                hit(g, y, Obj(x), 2, false);
                if stop {
                    assert_eq!(g.counter_count(x, Shield), 0);
                    hit(g, y, Obj(x), 1, false);
                }
                resolve(g, ability(c, s, false, 0).with_targets(vec![O(x)]));
                assert_eq!(g.damage_on(x), if stop { 2 } else { 4 });
            }
            _ => unreachable!(),
        }
    }
}
fn shield(c: &Case) {
    let g = &mut game();
    match c.id {
        1153 => {
            let a = enter(c, g);
            assert_eq!(g.counter_count(a, Shield), 1);
            sacrifice(g, a);
            assert_eq!(g.player(A).unwrap().graveyard.len(), 1);
        }
        27364 | 34452 | 34453 => {
            let x = put(c, g);
            let blocker = g.create_object_from_definition(
                &CardDefinitionBuilder::new(CardId::new(), "Blocker")
                    .card_types(vec![Creature])
                    .power_toughness(PowerToughness::fixed(4, 9))
                    .build(),
                B,
                BF,
            );
            if c.id != 34453 {
                let d = subject(
                    &json!({"route":"leyline-of-punishment","faces":["Leyline of Punishment"]}),
                )
                .remove(0);
                g.create_object_from_definition(&d, B, BF);
            }
            stock(g, A, Zone::Library, 6);
            clash(g, x, blocker, false);
            assert_eq!(g.damage_on(x), if c.id == 34453 { 0 } else { 4 });
            if c.id == 27364 {
                assert_eq!(g.exile.len(), 4);
            } else {
                assert_eq!(g.counter_count(x, Plus), 1);
            }
        }
        40293 => {
            let x = put(c, g);
            g.add_counters(x, Plus, 2).unwrap();
            let y = body(g, B);
            resolve(
                g,
                StackEntry::ability(y, B, vec![Effect::deal_damage(5, Obj(x))]),
            );
            assert_eq!(g.damage_on(x), 0);
            assert_eq!(g.counter_count(x, Plus), 0);
            let mut q = TriggerQueue::new();
            ironsmith::game_loop::check_and_apply_sbas(g, &mut q).unwrap();
            try_drain_pending_trigger_events(g, &mut q).unwrap();
            assert!(!g.battlefield.contains(&x));
            assert_eq!(
                q.entries.len(),
                1,
                "Magma Pummeler reflexive trigger after lethal damage"
            );
            put_triggers_on_stack_with_dm(g, &mut q, &mut SelectFirstDecisionMaker).unwrap();
            let target = g.stack[0].targets[0];
            resolve_stack_entry_with(g, &mut SelectFirstDecisionMaker)
                .unwrap()
                .expect_complete();
            match target {
                P(p) => assert_eq!(life(g, p), 18),
                O(z) => assert_eq!(g.damage_on(z), 2),
            }
        }
        53833 | 53836 => {
            let x = enter(c, g);
            let b = body(g, B);
            let first = c.id == 53836;
            if first {
                change(
                    g,
                    b,
                    Modification::AddAbility(StaticAbility::first_strike()),
                );
            }
            assert_eq!(g.counter_count(x, Shield), 1);
            let power = g.calculated_power(x).unwrap();
            clash(g, x, b, first);
            assert_eq!(g.counter_count(x, Shield), 0);
            assert_eq!(life(g, B), if first { 20 } else { 20 - (power - 5).max(0) });
            assert_eq!(g.damage_on(b), if first { power as u32 } else { 5 });
        }
        65743 | 65744 => {
            let x = body(g, A);
            let y = body(g, B);
            let amount = if c.id == 65743 { 7 } else { 2 };
            let limit = if c.id == 65743 { 3 } else { 5 };
            spell(g, &c.def, vec![O(x)], limit);
            hit(g, y, Obj(x), amount, false);
            assert_eq!(g.counter_count(x, Plus), limit.min(amount as u32));
            assert_eq!(g.damage_on(x), (amount as u32).saturating_sub(limit));
            sba(g);
            assert!(g.battlefield.contains(&x));
        }
        _ => unreachable!(),
    }
}
fn repeat(c: &Case) {
    let g = &mut game();
    let a = body(g, B);
    let b = body(g, B);
    match c.id {
        10913 => {
            spell(g, &c.def, vec![], 0);
            for x in [a, b] {
                let n = life(g, A);
                hit(g, x, Pl(A), 2, false);
                assert_eq!(life(g, A), n + 2);
            }
        }
        17650 => {
            put(c, g);
            let pw = CardDefinitionBuilder::new(CardId::new(), "PW")
                .card_types(vec![Planeswalker])
                .loyalty(10)
                .build();
            let x = g.create_object_from_definition(&pw, A, BF);
            g.add_counters(x, CounterType::Loyalty, 8).unwrap();
            let n = g.counter_count(x, CounterType::Loyalty);
            for y in [a, b] {
                hit(g, y, Obj(x), 3, false);
            }
            assert_eq!(g.counter_count(x, CounterType::Loyalty), n - 4);
        }
        29194 | 29196 => {
            put(c, g);
            let own = body(g, A);
            hit(g, own, Pl(A), 2, false);
            assert_eq!(life(g, A), 18);
            for y in [a, b, a] {
                let before = life(g, A);
                hit(g, y, Pl(A), 3, false);
                assert_eq!(life(g, A), before - 2);
            }
            if c.id == 29194 {
                let z = g.move_object_by_effect(a, GY).unwrap();
                DealDamageEffect::new(3, Pl(A))
                    .execute(g, &mut EffectContext::new_default(z, B))
                    .unwrap();
                assert_eq!(life(g, A), 10);
            }
        }
        32839 | 74820 => {
            let d = CardDefinitionBuilder::new(CardId::new(), "Witness")
                .card_types(vec![Creature])
                .subtypes(vec![Subtype::Merfolk])
                .power_toughness(PowerToughness::fixed(2, 5))
                .build();
            let x = g.create_object_from_definition(&d, A, BF);
            if c.id == 74820 {
                let s = put(c, g);
                g.tap(x);
                resolve(g, ability(c, s, false, 0).with_targets(vec![O(x)]));
                g.untap(x);
            } else {
                spell(g, &c.def, vec![O(x)], 0);
            }
            for y in [a, b] {
                hit(g, y, Obj(x), 3, false);
                assert_eq!(g.damage_on(x), 0);
            }
            destroy(g, x);
            assert!(!g.battlefield.contains(&x));
        }
        40071 => {
            let x = put(c, g);
            for y in [a, b] {
                hit(g, y, Obj(x), 2, false);
            }
            assert_eq!(g.damage_on(x), 2);
        }
        49417 => {
            let s = put(c, g);
            let d = subject(&json!({"route":"pyroclasm","faces":["Pyroclasm"]})).remove(0);
            spell(g, &d, vec![], 0);
            for x in [a, b, s] {
                assert_eq!(g.damage_on(x), 1);
            }
            hit(g, a, Obj(b), 2, false);
            assert_eq!(g.damage_on(b), 3);
        }
        56499 => {
            let s = put(c, g);
            change(g, a, Modification::AddAbility(StaticAbility::flying()));
            resolve(g, ability(c, s, false, 0));
            hit(g, a, Pl(A), 3, false);
            assert_eq!(life(g, A), 20);
            hit(g, b, Pl(A), 3, false);
            assert_eq!(life(g, A), 17);
        }
        _ => unreachable!(),
    }
}
fn protect(c: &Case) {
    let g = &mut game();
    let x = if c.id == 60593 { put(c, g) } else { body(g, A) };
    match c.id {
        14302 => spell(g, &c.def, vec![O(x)], 0),
        16873 => {
            let s = put(c, g);
            resolve(g, ability(c, s, false, 0).with_targets(vec![O(x)]));
        }
        29314 => {
            let s = put(c, g);
            assert!(g.attach_object_to_target(s, AttachmentTarget::Object(x)));
        }
        _ => {}
    }
    for (z, t, multi) in [
        (BF, Creature, false),
        (BF, Creature, true),
        (ST, Instant, false),
        (ST, Sorcery, true),
        (GY, Creature, false),
    ] {
        let cs = if multi {
            Cs::RED.union(Cs::GREEN)
        } else {
            Cs::RED
        };
        let d = CardDefinitionBuilder::new(CardId::new(), "Source")
            .card_types(vec![t])
            .color_indicator(cs)
            .power_toughness(PowerToughness::fixed(2, 2))
            .build();
        let y = g.create_object_from_definition(&d, B, z);
        refresh(g);
        let protected = match c.id {
            14302 => t == Creature,
            16873 => z == ST,
            _ => multi,
        };
        assert_eq!(legal(g, y, B, x), !protected, "targeting from {z:?}, {t:?}");
        if z == BF {
            assert_eq!(
                ironsmith::can_block(g.object(x).unwrap(), g.object(y).unwrap(), g),
                !protected,
                "blocking from {z:?}, {t:?}"
            );
        }
        let prev = g.damage_on(x);
        DealDamageEffect::new(1, Obj(x))
            .execute(g, &mut EffectContext::new_default(y, B))
            .unwrap();
        assert_eq!(
            g.damage_on(x) - prev,
            u32::from(!protected),
            "damage from {z:?}, {t:?}"
        );
    }
}
fn source(c: &Case) {
    let g = &mut game();
    let x = body(g, A);
    let y = body(g, B);
    let src = if c.id == 48269 {
        let d = CardDefinitionBuilder::new(CardId::new(), "Future dealer")
            .card_types(vec![Creature])
            .power_toughness(PowerToughness::fixed(2, 5))
            .build();
        let s = g.create_object_from_definition(&d, B, ST);
        g.push_to_stack(StackEntry::new(s, B));
        s
    } else {
        body(g, B)
    };
    let key = g.object(src).unwrap().stable_id;
    if c.id == 4321 {
        change(
            g,
            src,
            Modification::AddAbility(StaticAbility::protection(ProtectionFrom::CardType(
                Artifact,
            ))),
        );
    }
    if matches!(c.id, 48270 | 30185) {
        change(g, src, Modification::AddAbility(StaticAbility::hexproof()));
    }
    let e = if matches!(c.id, 4320 | 4321 | 12995) {
        let s = put(c, g);
        let e = ability(c, s, false, 0);
        if c.id != 12995 {
            g.move_object_by_effect(s, GY).unwrap();
        }
        e
    } else {
        let s = g.create_object_from_definition(&c.def, A, ST);
        StackEntry::new(s, A).with_targets(if c.id == 30185 { vec![P(A)] } else { vec![] })
    };
    assert!(!e.targets.contains(&O(src)));
    g.push_to_stack(e);
    resolve_stack_entry_with(g, &mut ChooseSource(src))
        .unwrap()
        .expect_complete();
    if c.id == 48269 {
        resolve_stack_entry_with(g, &mut SelectFirstDecisionMaker)
            .unwrap()
            .expect_complete();
    }
    let src = g.find_object_by_stable_id(key).unwrap();
    assert!(g.battlefield.contains(&src));
    let start = life(g, A);
    hit(g, src, Pl(A), 3, false);
    assert_eq!(life(g, A), start);
    hit(g, y, Pl(A), 2, false);
    assert_eq!(life(g, A), start - 2);
    hit(g, src, Obj(x), 2, false);
    assert_eq!(
        g.damage_on(x),
        if matches!(c.id, 48269 | 48270) { 0 } else { 2 }
    );
}
fn more(c: &Case) {
    let g = &mut game();
    let y = body(g, B);
    let x = body(g, A);
    match c.id {
        17340 => {
            prevent(g, Obj(y));
            g.add_regeneration_shield(y, 1);
            spell(g, &c.def, vec![O(y)], 3);
            assert_eq!(g.damage_on(y), 0);
            destroy(g, y);
            assert!(!g.battlefield.contains(&y));
        }
        26063 => {
            resolve_entry(c, g, Some(x));
            let mut h = g.clone();
            hit(&mut h, y, Obj(x), 2, false);
            assert_eq!(h.damage_on(x), 0, "preventable damage");
            assert_eq!(h.counter_count(x, Plus), 2, "preventable counters");
            hit(g, y, Obj(x), 2, true);
            assert_eq!(g.damage_on(x), 2, "unpreventable damage");
            assert_eq!(g.counter_count(x, Plus), 2, "unpreventable counters");
        }
        55918 => {
            let s = put(c, g);
            g.add_counters(x, Plus, 1).unwrap();
            stock(g, A, Zone::Library, 1);
            g.push_to_stack(ability(c, s, true, 0));
            resolve_stack_entry_with(g, &mut Accept)
                .unwrap()
                .expect_complete();
            assert_eq!(g.counter_count(x, Plus), 0);
            assert_eq!(g.player(A).unwrap().hand.len(), 1);
            assert_eq!(g.battlefield.len(), 4);
        }
        50189 => {
            let s = put(c, g);
            prevent(g, Pl(A));
            resolve(g, ability(c, s, true, 0));
            assert!(g.is_tapped(s));
            assert_eq!(life(g, A), 20);
        }
        73846 => {
            let s = put(c, g);
            g.add_counters(s, CounterType::Pin, 3).unwrap();
            prevent(g, Pl(A));
            g.turn.phase = Phase::Ending;
            g.turn.step = Some(ironsmith::Step::End);
            resolve(g, ability(c, s, true, 1));
            assert!(!g.battlefield.contains(&s));
            assert_eq!(life(g, A), 20);
        }
        _ => unreachable!(),
    }
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "after" => after(c),
        "prohibit" => prohibit(c),
        "observe" => observe(c),
        "shield" => shield(c),
        "repeat" => repeat(c),
        "protect" => protect(c),
        "source" => source(c),
        "more" => more(c),
        _ => unreachable!(),
    }
}
