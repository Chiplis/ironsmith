use super::myriad::{act, fund};
use super::*;
use Target::{Object as O, Player as P};
use Zone::{Battlefield as BF, Graveyard as GY, Hand, Library, Stack};
use ironsmith::{
    AbilityKind, AttackTarget, AttackerDeclaration, CombatState, DecisionMaker, LegalAction,
    StackEntry, Step, Subtype, Target, TriggerQueue, apply_attacker_declarations,
    decision::SelectFirstDecisionMaker as First,
    decisions::context::{
        BooleanContext, NumberContext, SelectObjectsContext, SelectOptionsContext, TargetsContext,
    },
    game_loop::{
        put_triggers_on_stack_with_dm, resolve_stack_entry_with, try_drain_pending_trigger_events,
    },
};
use ironsmith::{
    CardType::*,
    ObjectKind, Until,
    continuous::{ContinuousEffect, EffectTarget, Modification},
    object::AttachmentTarget,
};
fn real(n: &str) -> CardDefinition {
    subject(&json!({"route":n.to_lowercase().replace(',',"").replace([' ','\''],"-"),"faces":[n]}))
        .remove(0)
}
fn attack(g: &mut GameState, ids: &[ObjectId]) -> TriggerQueue {
    let v = ids
        .iter()
        .map(|&x| {
            g.remove_summoning_sickness(x);
            AttackerDeclaration {
                creature: x,
                target: AttackTarget::Player(B),
            }
        })
        .collect::<Vec<_>>();
    g.turn.phase = Phase::Combat;
    g.turn.step = Some(Step::DeclareAttackers);
    let mut q = TriggerQueue::new();
    let mut state = CombatState::default();
    apply_attacker_declarations(g, &mut state, &mut q, &v).unwrap();
    g.combat = Some(state);
    q
}
fn sba(g: &mut GameState) {
    for _ in 0..6 {
        if !ironsmith::rules::state_based::apply_state_based_actions_with(g, &mut First).unwrap() {
            return;
        }
    }
    panic!("attachments not stable")
}
fn add(g: &mut GameState, d: &CardDefinition, p: PlayerId, z: Zone) -> ObjectId {
    g.create_object_from_definition(d, p, z)
}
fn permanent(g: &mut GameState, n: &str, p: PlayerId) -> ObjectId {
    add(g, &real(n), p, BF)
}
fn put(g: &mut GameState, c: &Case) -> ObjectId {
    add(g, &c.def, A, BF)
}
fn body(p: i32, t: i32) -> CardDefinition {
    CardDefinitionBuilder::new(CardId::new(), "Witness")
        .card_types(vec![Creature])
        .power_toughness(PowerToughness::fixed(p, t))
        .build()
}
fn fill(g: &mut GameState, n: usize) {
    for _ in 0..n {
        add(g, &body(2, 2), A, Library);
    }
}
fn draw_count(g: &GameState) -> usize {
    g.player(A).unwrap().hand.len()
}
fn resolve(g: &mut GameState) {
    finish(g, &mut First);
}
fn finish(g: &mut GameState, dm: &mut impl DecisionMaker) {
    resolve_stack_entry_with(g, dm).unwrap().expect_complete();
    g.refresh_continuous_state().unwrap();
}
fn stage(g: &mut GameState, d: &CardDefinition, p: PlayerId, ts: Vec<Target>) -> ObjectId {
    let s = add(g, d, p, Stack);
    g.push_to_stack(StackEntry::new(s, p).with_targets(ts));
    s
}
fn enter(g: &mut GameState, d: &CardDefinition, p: PlayerId) -> ObjectId {
    let s = stage(g, d, p, vec![]);
    let k = g.object(s).unwrap().stable_id;
    resolve(g);
    let x = g.find_object_by_stable_id(k).unwrap();
    assert!(g.battlefield.contains(&x));
    x
}
fn pend(g: &mut GameState) -> TriggerQueue {
    let mut q = TriggerQueue::new();
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    q
}
fn stack(
    g: &mut GameState,
    mut q: TriggerQueue,
    s: ObjectId,
    n: usize,
    dm: &mut impl DecisionMaker,
) {
    q.entries.retain(|e| e.source == s);
    assert_eq!(q.entries.len(), n, "matching triggers");
    put_triggers_on_stack_with_dm(g, &mut q, dm).unwrap();
}
fn trigger(g: &mut GameState, s: ObjectId, n: usize) {
    let q = pend(g);
    stack(g, q, s, n, &mut First);
}
fn program(g: &mut GameState, s: ObjectId, active: bool, n: usize, ts: Vec<Target>) {
    let (index, effects) = g
        .current_abilities(s)
        .unwrap()
        .into_iter()
        .enumerate()
        .filter_map(|(i, a)| match a.kind {
            AbilityKind::Triggered(t) if !active => Some((i, t.effects)),
            AbilityKind::Activated(t) if active => Some((i, t.effects)),
            _ => None,
        })
        .nth(n)
        .unwrap();
    let source = g.object(s).unwrap();
    g.push_to_stack(
        StackEntry::ability(s, g.current_controller(s).unwrap(), effects)
            .with_source_info(source.stable_id, source.name.to_string())
            .with_ability_index(index)
            .with_targets(ts),
    );
}
fn activate(g: &mut GameState, s: ObjectId, dm: &mut impl DecisionMaker) {
    g.turn.priority_player = Some(A);
    let a = ironsmith::compute_legal_actions(g, A)
        .unwrap()
        .into_iter()
        .find(|a| matches!(a,LegalAction::ActivateAbility{source,..}if *source==s))
        .expect("legal activation");
    act(g, A, a, dm).unwrap()
}

#[derive(Default)]
struct Pick {
    ts: Vec<Target>,
    yes: bool,
    choice: Option<ObjectId>,
    who: Vec<PlayerId>,
    num: u32,
    last: bool,
}
impl DecisionMaker for Pick {
    fn decide_order(&mut self, _: &GameState, c: &OrderContext) -> Vec<ObjectId> {
        self.who.push(c.player);
        c.items.iter().map(|v| v.0).collect()
    }
    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        self.who.push(c.player);
        self.yes && c.can_accept
    }
    fn decide_number(&mut self, _: &GameState, c: &NumberContext) -> u32 {
        self.num.clamp(c.min, c.max)
    }
    fn decide_targets(&mut self, g: &GameState, c: &TargetsContext) -> Vec<Target> {
        if self.ts.is_empty() {
            First.decide_targets(g, c)
        } else {
            for t in &self.ts {
                assert!(c.requirements.iter().any(|r| r.legal_targets.contains(t)));
            }
            self.ts.clone()
        }
    }
    fn decide_objects(&mut self, g: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
        self.who.push(c.player);
        if let Some(x) = self.choice {
            assert!(c.candidates.iter().any(|i| i.id == x && i.legal));
            vec![x]
        } else if self.yes {
            First.decide_objects(g, c)
        } else {
            c.candidates
                .iter()
                .filter(|i| i.legal)
                .take(c.min)
                .map(|i| i.id)
                .collect()
        }
    }
    fn decide_options(&mut self, g: &GameState, c: &SelectOptionsContext) -> Vec<usize> {
        if self.choice.is_some()
            && let Some(o) = c
                .options
                .iter()
                .find(|o| o.legal && o.object_id == self.choice)
        {
            return vec![o.index];
        }
        if !self.yes && c.min == 0 {
            return vec![];
        }
        self.who.push(c.player);
        if self.last {
            vec![c.options.iter().rev().find(|o| o.legal).unwrap().index]
        } else {
            First.decide_options(g, c)
        }
    }
}
fn change(g: &mut GameState, x: ObjectId, m: Modification) {
    let src = g.new_object_id();
    g.effect_store.continuous_effects.add_effect(
        ContinuousEffect::new(src, A, EffectTarget::Specific(x), m).until(Until::Forever),
    );
    g.refresh_continuous_state().unwrap();
}
use CounterType::PlusOnePlusOne as PLUS;
fn offered(g: &GameState, id: ObjectId) -> Option<LegalAction> {
    ironsmith::compute_legal_actions(g, A)
        .unwrap()
        .into_iter()
        .find(|a| matches!(a,LegalAction::CastSpell{spell_id,..} if *spell_id==id))
}
fn step(g: &mut GameState, step: Step) -> TriggerQueue {
    g.turn.phase = match step {
        Step::EndCombat => Phase::Combat,
        Step::End => Phase::Ending,
        _ => Phase::Beginning,
    };
    g.turn.step = Some(step);
    let mut q = TriggerQueue::new();
    ironsmith::generate_and_queue_step_triggers(g, &mut q);
    q
}
fn tokens(g: &GameState) -> Vec<ObjectId> {
    g.battlefield
        .iter()
        .copied()
        .filter(|&x| g.object(x).unwrap().kind == ObjectKind::Token)
        .collect()
}

use ironsmith::{decisions::context::OrderContext, static_abilities::StaticAbilityId as K};
fn hit(g: &mut GameState) -> TriggerQueue {
    g.turn.step = Some(Step::CombatDamage);
    let co = g.combat.clone().unwrap();
    let ev = ironsmith::game_loop::execute_combat_damage_step(g, &co, false);
    let mut q = TriggerQueue::new();
    ironsmith::game_loop::queue_combat_damage_triggers(g, &ev, &mut q);
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    q
}
fn combat(g: &mut GameState, s: ObjectId, dm: &mut impl DecisionMaker) {
    attack(g, &[s]);
    let q = hit(g);
    stack(g, q, s, 1, dm)
}
fn target(g: &mut GameState, s: ObjectId, t: ObjectId) {
    let q = pend(g);
    stack(
        g,
        q,
        s,
        1,
        &mut Pick {
            ts: vec![O(t)],
            yes: true,
            ..Default::default()
        },
    );
    assert_eq!(g.stack.last().unwrap().targets, vec![O(t)]);
}
fn cleanup(g: &mut GameState) {
    ironsmith::turn::execute_cleanup_step(g);
    g.refresh_continuous_state().unwrap();
}
fn action(g: &GameState, x: ObjectId, n: usize) -> Option<LegalAction> {
    let i = g
        .current_abilities(x)?
        .iter()
        .enumerate()
        .filter(|(_, a)| matches!(&a.kind, AbilityKind::Activated(_)))
        .nth(n)?
        .0;
    ironsmith::compute_legal_actions(g,A).unwrap().into_iter().find(|a|matches!(a,LegalAction::ActivateAbility{source,ability_index,..}if *source==x&&*ability_index==i))
}
fn three() -> GameState {
    let mut g = GameState::new(vec!["A".into(), "B".into(), "C".into()], 20);
    g.turn.active_player = A;
    g.turn.priority_player = Some(A);
    g.turn.phase = Phase::FirstMain;
    g.turn.turn_number = 2;
    g
}
fn all(g: &mut GameState, mut q: TriggerQueue) {
    assert!(!q.entries.is_empty());
    put_triggers_on_stack_with_dm(g, &mut q, &mut First).unwrap();
}
fn yes() -> Pick {
    Pick {
        yes: true,
        ..Default::default()
    }
}
fn next(g: &mut GameState, x: ObjectId, i: usize, t: Vec<Target>) {
    program(g, x, false, i, t);
    resolve(g)
}
fn mana(g: &mut GameState, x: ObjectId, i: usize) {
    ironsmith::special_actions::perform_activate_mana_ability(g, A, x, i, &mut First).unwrap();
}
use ironsmith::{
    OptionalCostsPaid, StaticAbility, decision::BlockerDeclaration,
    decisions::context::DistributeContext, game_loop::apply_multiplayer_blocker_declarations,
};
fn block(g: &mut GameState, pairs: &[(ObjectId, ObjectId)]) -> Result<TriggerQueue, String> {
    let mut q = TriggerQueue::new();
    let mut co = g.combat.take().unwrap();
    g.turn.step = Some(Step::DeclareBlockers);
    let ds = pairs
        .iter()
        .map(|&(b, x)| BlockerDeclaration {
            blocker: b,
            blocking: x,
        })
        .collect::<Vec<_>>();
    apply_multiplayer_blocker_declarations(g, &mut co, &mut q, &ds)
        .map_err(|e| format!("{e:?}"))?;
    g.combat = Some(co);
    Ok(q)
}
fn kicked(g: &mut GameState, d: &CardDefinition) -> ObjectId {
    let mut paid = OptionalCostsPaid::from_costs(&d.optional_costs);
    paid.pay_times(0, 1);
    let x = add(g, d, A, Stack);
    let k = g.object(x).unwrap().stable_id;
    g.object_mut(x).unwrap().optional_costs_paid = paid.clone();
    g.push_to_stack(StackEntry::new(x, A).with_optional_costs_paid(paid));
    resolve(g);
    g.find_object_by_stable_id(k).unwrap()
}
fn attach(g: &mut GameState, x: ObjectId, y: ObjectId) {
    assert!(g.attach_object_to_target(x, AttachmentTarget::Object(y)));
    g.refresh_continuous_state().unwrap();
}
fn cast(g: &mut GameState, h: ObjectId, dm: &mut impl DecisionMaker) {
    let a = offered(g, h).unwrap();
    act(g, A, a, dm).unwrap();
}
fn bodyp(g: &mut GameState, p: PlayerId) -> ObjectId {
    add(g, &body(2, 2), p, BF)
}
fn grant(g: &mut GameState, s: ObjectId, a: StaticAbility) {
    change(g, s, Modification::AddAbility(a));
}
fn previous(c: &Case) {
    let g = &mut game();
    let mut dm = yes();
    match c.id {
        64975 => {
            let s = put(g, c);
            let x = bodyp(g, A);
            attach(g, s, x);
            for kind in [
                CounterType::Menace,
                CounterType::Trample,
                CounterType::Lifelink,
            ] {
                g.add_counters(x, kind, 2).unwrap();
            }
            let y = add(g, &body(1, 1), B, BF);
            let z = add(g, &body(1, 1), B, BF);
            attack(g, &[x]);
            assert!(block(&mut g.clone(), &[(y, x)]).is_err());
            block(g, &[(y, x), (z, x)]).unwrap();
            hit(g);
            assert_eq!(g.player(A).unwrap().life, 25);
            assert_eq!(g.player(B).unwrap().life, 17);
        }
        65016 => {
            let x = add(g, &body(4, 4), A, BF);
            let s = put(g, c);
            attach(g, s, x);
            let stamp = |g: &GameState| {
                ironsmith::static_ability_processor::get_all_continuous_effects(g)
                    .into_iter()
                    .find(|e| e.source == s)
                    .unwrap()
                    .timestamp
            };
            let t = stamp(g);
            assert_eq!(g.current_power(x), Some(2));
            permanent(g, "Glorious Anthem", A);
            attack(g, &[x]);
            assert_eq!(g.current_power(x), Some(8));
            assert_eq!(stamp(g), t);
            g.combat = None;
            g.turn.phase = Phase::NextMain;
            g.turn.step = None;
            g.refresh_continuous_state().unwrap();
            assert_eq!(g.current_power(x), Some(3));
            assert_eq!(stamp(g), t);
        }
        65047 | 66846 => {
            let x = if c.id == 65047 {
                put(g, c)
            } else {
                add(g, &c.faces[1], A, BF)
            };
            let a = bodyp(g, B);
            let b = bodyp(g, B);
            struct Parts(ObjectId, ObjectId);
            impl DecisionMaker for Parts {
                fn decide_targets(&mut self, _: &GameState, _: &TargetsContext) -> Vec<Target> {
                    vec![O(self.0), O(self.1)]
                }
                fn decide_distribute(
                    &mut self,
                    _: &GameState,
                    _: &DistributeContext,
                ) -> Vec<(Target, u32)> {
                    vec![(O(self.0), 1), (O(self.1), 2)]
                }
            }
            if c.id == 65047 {
                let h = add(g, &real("Ornithopter"), A, Hand);
                cast(g, h, &mut First);
                resolve(g);
                let h = add(g, &real("Arc Lightning"), A, Hand);
                fund(g, "2r");
                cast(g, h, &mut Parts(a, b));
            } else {
                let t = permanent(g, "Mogg Mob", A);
                activate(g, t, &mut Parts(a, b));
            }
            assert_eq!(g.stack.last().unwrap().object_id, x);
            let orig = g.stack[0].target_distributions[0].allocations.clone();
            assert_eq!(orig, vec![(O(a), 1), (O(b), 2)]);
            resolve(g);
            let cp = g.stack.last().unwrap();
            assert_eq!(cp.targets, vec![O(a), O(b)]);
            assert_eq!(cp.target_distributions[0].allocations, orig);
            if c.id == 65047 {
                let g = &mut game();
                let s = put(g, c);
                let y = bodyp(g, B);
                let h = add(g, &real("Ornithopter"), A, Hand);
                cast(g, h, &mut First);
                resolve(g);
                let h = add(g, &real("Abrade"), A, Hand);
                fund(g, "1r");
                dm.ts = vec![O(y)];
                cast(g, h, &mut dm);
                let modes = g.stack[0].chosen_modes.clone().unwrap();
                assert_eq!(g.stack.last().unwrap().object_id, s);
                resolve(g);
                let cp = g.stack.last().unwrap();
                assert_eq!(cp.targets, vec![O(y)]);
                assert_eq!(cp.chosen_modes.as_ref(), Some(&modes));
            }
        }
        65458 => {
            let x = bodyp(g, A);
            let y = bodyp(g, B);
            let t = bodyp(g, B);
            g.tap(t);
            let s = kicked(g, &c.def);
            target(g, s, x);
            resolve(g);
            attack(g, &[x]);
            assert!(block(&mut g.clone(), &[]).is_err());
            assert!(block(&mut g.clone(), &[(y, x)]).is_ok());
            let mut tax = g.clone();
            let w = permanent(&mut tax, "War Cadence", A);
            program(&mut tax, w, true, 0, vec![]);
            tax.stack.last_mut().unwrap().x_value = Some(1);
            resolve(&mut tax);
            assert!(block(&mut tax, &[]).is_ok());
            g.tap(y);
            assert!(block(g, &[]).is_ok());
        }
        66975 => {
            let defs = subject(&json!({"route":"fire-ice","faces":["Fire","Ice"]}));
            for d in &defs {
                g.register_linked_face_definition(d);
            }
            let s = enter(g, &c.def, A);
            trigger(g, s, 1);
            resolve(g);
            let z = add(g, &defs[0], A, GY);
            let q = attack(g, &[s]);
            stack(g, q, s, 1, &mut dm);
            finish(g, &mut dm);
            target(g, s, z);
            resolve(g);
            g.combat = None;
            g.turn.phase = Phase::NextMain;
            g.turn.step = None;
            fund(g, "ur");
            assert!(
                offered(g, z).is_none(),
                "current granted price is 2RG for either half"
            );
            fund(g, "1g");
            let methods = ironsmith::compute_legal_actions(g, A)
                .unwrap()
                .into_iter()
                .filter(|a| matches!(a,LegalAction::CastSpell{spell_id,..}if *spell_id==z))
                .collect::<Vec<_>>();
            assert_eq!(methods.len(), 2, "one flashback route per half");
            let mut receipts = Vec::new();
            for a in methods {
                let mut h = g.clone();
                struct Half;
                impl DecisionMaker for Half {
                    fn decide_targets(&mut self, _: &GameState, c: &TargetsContext) -> Vec<Target> {
                        vec![c.requirements[0].legal_targets[0].clone()]
                    }
                    fn decide_distribute(
                        &mut self,
                        _: &GameState,
                        c: &ironsmith::decisions::context::DistributeContext,
                    ) -> Vec<(Target, u32)> {
                        vec![(c.targets[0].target.clone(), c.total)]
                    }
                }
                act(&mut h, A, a, &mut Half).unwrap();
                let spell = h.object(h.stack[0].object_id).unwrap();
                receipts.push((
                    spell.name.to_string(),
                    h.player(A).unwrap().mana_pool.total(),
                    ironsmith::UnifiedObjectSnapshot::from_object(spell, &h).mana_value(),
                ));
            }
            assert!(
                receipts.iter().all(|(_, pool, mv)| *pool == 0 && *mv == 2),
                "Expected 0 floating mana and MV 2 per half, got {receipts:?}"
            );
        }
        _ => unreachable!(),
    }
}
fn decks(g: &mut GameState, p: PlayerId, z: Zone, n: usize) {
    for _ in 0..n {
        add(g, &body(1, 1), p, z);
    }
}
fn early(c: &Case) {
    let g = &mut game();
    let mut dm = yes();
    match c.id {
        67050 => {
            for d in &c.faces {
                g.register_linked_face_definition(d);
            }
            let x = put(g, c);
            assert_eq!(g.current_colors(x).unwrap().count(), 5);
            assert!(g.transform_permanent(x).unwrap());
            assert!(g.current_is_creature(x));
            assert_eq!(g.current_colors(x).unwrap().count(), 5);
        }
        67059 => {
            let x = put(g, c);
            fill(g, 4);
            program(g, x, false, 1, vec![]);
            assert!(g.stack.last().unwrap().targets.is_empty());
            resolve(g);
            let y = g.player(A).unwrap().graveyard[0];
            target(g, x, y);
            resolve(g);
            assert_eq!(draw_count(g), 1);
        }
        67064 => {
            let g = &mut three();
            let y = bodyp(g, A);
            let h = add(g, &c.def, A, Hand);
            attack(g, &[y]);
            block(g, &[]).unwrap();
            fund(g, "1w");
            cast(g, h, &mut First);
            struct Alternate(bool);
            impl DecisionMaker for Alternate {
                fn decide_options(
                    &mut self,
                    g: &GameState,
                    c: &SelectOptionsContext,
                ) -> Vec<usize> {
                    if c.options.len() >= 2 {
                        self.0 = !self.0;
                        vec![c.options[usize::from(self.0)].index]
                    } else {
                        First.decide_options(g, c)
                    }
                }
            }
            finish(g, &mut Alternate(false));
            let atk = &g.combat.as_ref().unwrap().attackers;
            assert_eq!(atk.len(), 3);
            assert!(atk.iter().all(|a| g.is_tapped(a.creature)));
            assert!(atk.iter().any(|a| a.target != atk[0].target));
        }
        67079 => {
            let s = put(g, c);
            let y = permanent(g, "Forest", A);
            decks(g, A, Hand, 2);
            next(g, s, 1, vec![O(y)]);
            cleanup(g);
            assert!(
                g.current_has_subtype(y, Subtype::Forest)
                    && g.current_has_subtype(y, Subtype::Island)
            );
            assert!(
                g.current_abilities(y)
                    .unwrap()
                    .iter()
                    .filter(|a| matches!(a.kind, AbilityKind::Activated(_)))
                    .count()
                    >= 2
            );
        }
        67080 => {
            for p in [0, 4] {
                let g = &mut game();
                let s = put(g, c);
                fill(g, 6);
                let y = bodyp(g, A);
                program(g, s, false, 0, vec![]);
                g.move_object_by_effect(y, GY).unwrap();
                add(g, &body(p, 4), A, BF);
                resolve(g);
                assert_eq!(draw_count(g), p as usize);
            }
        }
        67094 => {
            let s = put(g, c);
            let x = permanent(g, "Hill Giant", B);
            let y = permanent(g, "Serra Angel", B);
            struct PickBoth(ObjectId, ObjectId, usize);
            impl DecisionMaker for PickBoth {
                fn decide_objects(
                    &mut self,
                    g: &GameState,
                    _: &SelectObjectsContext,
                ) -> Vec<ObjectId> {
                    assert!(g.battlefield.contains(&self.0) && g.battlefield.contains(&self.1));
                    self.2 += 1;
                    vec![if self.2 == 1 { self.0 } else { self.1 }]
                }
            }
            let mut d = PickBoth(x, y, 0);
            program(g, s, false, 0, vec![]);
            finish(g, &mut d);
            assert_eq!((d.2, g.exile.len()), (2, 2));
        }
        67096 => {
            for choose in [false, true] {
                let g = &mut game();
                let s = put(g, c);
                decks(g, B, Library, 4);
                let mut q = TriggerQueue::new();
                ironsmith::game_loop::add_lore_counters_and_check_chapters(g, s, 2, &mut q)
                    .unwrap();
                q.entries.retain(|e| {
                    e.source == s
                        && e.ability
                            .trigger
                            .saga_chapters()
                            .is_some_and(|ns| ns.contains(&2))
                });
                assert!(!q.entries.is_empty());
                put_triggers_on_stack_with_dm(g, &mut q, &mut First).unwrap();
                assert_eq!(g.stack.last().unwrap().targets, vec![P(B)]);
                dm.yes = choose;
                finish(g, &mut dm);
                assert_eq!(g.player(B).unwrap().hand.len(), if choose { 3 } else { 0 });
            }
        }
        67117 => {
            let x = put(g, c);
            change(g, x, Modification::AddCardTypes(vec![Creature]));
            let h = add(g, &real("Divination"), A, Library);
            fund(g, "2u");
            assert!(offered(g, h).is_none());
            attack(g, &[x]);
            assert!(offered(g, h).is_none());
            g.turn.phase = Phase::NextMain;
            g.turn.step = None;
            g.combat = None;
            assert!(offered(g, h).is_some());
            g.player_mut(A).unwrap().mana_pool.blue = 0;
            assert!(offered(g, h).is_none());
        }
        67128 | 67130 => {
            let y = permanent(
                g,
                if c.id == 67128 {
                    "Mayhem Devil"
                } else {
                    "Blood Artist"
                },
                A,
            );
            let x = put(g, c);
            attach(g, x, y);
            if c.id == 67130 {
                permanent(g, "Mirror Box", A);
                let x = put(g, c);
                attach(g, x, y);
            }
            let z = bodyp(g, A);
            if c.id == 67128 {
                let s = permanent(g, "Viscera Seer", A);
                dm.choice = Some(z);
                activate(g, s, &mut dm);
                assert!(!g.battlefield.contains(&z));
                assert_eq!(g.stack.iter().filter(|e| e.object_id == y).count(), 1);
            } else {
                g.move_object_by_effect(z, GY).unwrap();
                trigger(g, y, 3);
            }
        }
        67143 => {
            let defs = subject(
                &json!({"route":"glassworks-shattered-yard","faces":["Glassworks","Shattered Yard"]}),
            );
            for d in &defs {
                g.register_linked_face_definition(d);
            }
            let x = put(g, c);
            let z = add(g, &defs[0], A, GY);
            decks(g, A, GY, 3);
            fund(g, "2r");
            assert!(g.battlefield.contains(&x));
            cast(g, z, &mut First);
            assert_eq!(g.exile.len(), 3);
            assert_eq!(g.player(A).unwrap().mana_pool.total(), 0);
            assert_eq!(
                ironsmith::UnifiedObjectSnapshot::from_object(
                    g.object(g.stack[0].object_id).unwrap(),
                    g
                )
                .mana_value(),
                3
            );
        }
        67146 | 67147 => {
            decks(g, A, GY, 6);
            decks(g, B, GY, 5);
            decks(g, B, Library, 5);
            fill(g, 4);
            let x = put(g, c);
            if c.id == 67147 {
                g.move_object_by_effect(x, GY).unwrap();
                trigger(g, x, 1);
                resolve(g);
                assert_eq!(draw_count(g), 1);
            } else {
                let y = bodyp(g, A);
                let b = add(g, &body(12, 12), B, BF);
                grant(g, b, StaticAbility::indestructible());
                attack(g, &[x, y]);
                block(g, &[(b, x)]).unwrap();
                let mut q = hit(g);
                ironsmith::game_loop::check_and_apply_sbas(g, &mut q).unwrap();
                stack(g, q, x, 2, &mut dm);
                assert_eq!(g.player(B).unwrap().life, 18);
                let mut seen = vec![];
                for swap in [true, false] {
                    let mut h = g.clone();
                    if swap {
                        h.stack.swap(0, 1);
                    }
                    resolve(&mut h);
                    resolve(&mut h);
                    seen.push(draw_count(&h));
                }
                seen.sort();
                assert_eq!(seen, vec![1, 2]);
            }
        }
        67167 => {
            let g = &mut three();
            let x = put(g, c);
            let q = attack(g, &[x]);
            stack(g, q, x, 1, &mut dm);
            finish(g, &mut dm);
            assert_eq!(tokens(g).len(), 1);
            let mut q = step(g, Step::EndCombat);
            put_triggers_on_stack_with_dm(g, &mut q, &mut First).unwrap();
            while !g.stack.is_empty() {
                resolve(g);
            }
            assert_eq!(tokens(g).len(), 1);
        }
        67172 => {
            let x = put(g, c);
            let d = real("Isamaru, Hound of Konda");
            let y = add(g, &d, A, BF);
            let z = g.create_token_object_from_definition(&d, A, BF);
            let mut q = TriggerQueue::new();
            ironsmith::game_loop::check_and_apply_sbas(g, &mut q).unwrap();
            assert!(g.battlefield.contains(&y) && g.battlefield.contains(&z));
            g.move_object_by_effect(x, GY).unwrap();
            ironsmith::game_loop::check_and_apply_sbas(g, &mut q).unwrap();
            assert_eq!(g.battlefield.len(), 1);
        }
        67174 | 67181 => {
            let x = put(g, c);
            fill(g, 3);
            let h = add(
                g,
                &real(if c.id == 67181 {
                    "Mortivore"
                } else {
                    "Runeclaw Bear"
                }),
                A,
                Library,
            );
            let k = g.object(h).unwrap().stable_id;
            stage(g, &real("Thought Scour"), A, vec![P(A)]);
            resolve(g);
            let z = g.find_object_by_stable_id(k).unwrap();
            dm.ts = vec![O(z)];
            g.remove_summoning_sickness(x);
            activate(g, x, &mut dm);
            resolve(g);
            let t = g.find_object_by_stable_id(k).unwrap();
            assert_eq!(g.current_power(t), Some(3));
            g.add_counters(t, PLUS, 1).unwrap();
            stage(g, &real("Giant Growth"), A, vec![O(t)]);
            resolve(g);
            assert_eq!(g.current_power(t), Some(7));
        }
        67184 | 67185 | 67366 => {
            let s = put(g, c);
            let mut keys = vec![];
            if c.id != 67185 {
                for p in [A, B] {
                    let x = bodyp(g, p);
                    keys.push((g.object(x).unwrap().stable_id, p));
                    next(g, s, 0, vec![O(x)]);
                }
                assert_eq!(g.exile.len(), 2);
            }
            next(g, s, 2, vec![]);
            for (k, p) in keys {
                let y = g.find_object_by_stable_id(k).unwrap();
                assert!(g.battlefield.contains(&y));
                assert_eq!(g.current_controller(y), Some(p));
            }
            if c.id != 67366 {
                assert_eq!(g.player(A).unwrap().life, 22);
            }
        }
        _ => unreachable!(),
    }
}
fn middle(c: &Case) {
    let g = &mut game();
    let mut dm = yes();
    match c.id {
        67211 => {
            let s = put(g, c);
            g.add_counters(s, CounterType::Time, 1000).unwrap();
            let mut q = TriggerQueue::new();
            for e in ironsmith::triggers::check_state_triggers(g, &[]).0 {
                q.add(e);
            }
            stack(g, q, s, 1, &mut dm);
            assert!(
                ironsmith::triggers::check_state_triggers(g, &[])
                    .0
                    .is_empty()
            );
            g.pop_from_stack().unwrap();
            assert_eq!(ironsmith::triggers::check_state_triggers(g, &[]).0.len(), 1);
        }
        67218 => {
            for n in 1..=2 {
                let g = &mut game();
                permanent(g, "Mirror Box", A);
                for _ in 0..n {
                    put(g, c);
                }
                decks(g, B, Library, 8);
                stage(g, &real("Lightning Bolt"), A, vec![P(B)]);
                resolve(g);
                assert_eq!(g.player(B).unwrap().life, 20);
                assert_eq!(g.player(B).unwrap().graveyard.len(), 3);
            }
        }
        67248 => {
            for n in [1, 2] {
                let g = &mut game();
                let y = permanent(g, "Mayhem Devil", A);
                let x = put(g, c);
                g.add_counters(x, CounterType::Time, n).unwrap();
                program(g, x, true, 1, vec![]);
                resolve(g);
                assert!(!g.battlefield.contains(&x));
                trigger(g, y, usize::from(n == 1));
            }
        }
        67256 | 67261 => {
            use ironsmith::{EffectContext, EffectExecutor, effects::EnergyCountersEffect};
            let x = put(g, c);
            let z = permanent(g, "Command Tower", B);
            let b = bodyp(g, B);
            let f = permanent(g, "Flying Men", B);
            EnergyCountersEffect::you(4)
                .execute(g, &mut EffectContext::new_default(x, A))
                .unwrap();
            let q = attack(g, &[x]);
            stack(g, q, x, 1, &mut dm);
            finish(g, &mut dm);
            target(g, x, z);
            if c.id == 67256 {
                g.move_object_by_effect(z, GY).unwrap();
            }
            resolve(g);
            let later = bodyp(g, B);
            g.update_cant_effects();
            for blocker in [b, later] {
                assert_eq!(
                    block(&mut g.clone(), &[(blocker, x)]).is_ok(),
                    c.id == 67256
                );
            }
            assert!(block(&mut g.clone(), &[(f, x)]).is_ok());
            change(g, f, Modification::RemoveAllAbilities);
            g.update_cant_effects();
            assert_eq!(block(g, &[(f, x)]).is_ok(), c.id == 67256);
        }
        67278 => {
            let x = put(g, c);
            let n = g.current_power(x).unwrap();
            let y = bodyp(g, A);
            change(
                g,
                y,
                Modification::AddSubtypes(vec![Subtype::Fungus, Subtype::Saproling]),
            );
            assert_eq!(g.current_power(x), Some(n + 1));
            assert_eq!(g.current_toughness(x), Some(n + 1));
        }
        67317 => {
            let s = put(g, c);
            let x = permanent(g, "Stonybrook Schoolmaster", A);
            g.tap(x);
            g.add_counters(x, CounterType::Stun, 1).unwrap();
            let _ = pend(g);
            fund(g, "1w");
            dm.ts = vec![O(x)];
            activate(g, s, &mut dm);
            resolve(g);
            assert!(g.is_phased_out(x));
            g.move_object_by_effect(s, GY).unwrap();
            let mut q = pend(g);
            put_triggers_on_stack_with_dm(g, &mut q, &mut dm).unwrap();
            while !g.stack.is_empty() {
                resolve(g);
            }
            assert!(!g.is_phased_out(x) && g.is_tapped(x));
            trigger(g, x, 0);
        }
        67336 => {
            let s = put(g, c);
            add(g, &real("Sol Ring"), A, Library);
            for _ in 0..4 {
                add(g, &real("Forest"), A, Library);
            }
            next(g, s, 0, vec![]);
            let z = *g
                .exile
                .iter()
                .find(|&&i| g.counter_count(i, CounterType::Time) == 1)
                .unwrap();
            g.turn.turn_number += 2;
            let q = step(g, Step::Upkeep);
            all(g, q);
            resolve(g);
            if g.stack.is_empty() {
                let q = pend(g);
                all(g, q);
            }
            resolve(g);
            assert_eq!(g.stack.len(), 1);
            assert_eq!(
                ironsmith::UnifiedObjectSnapshot::from_object(
                    g.object(g.stack[0].object_id).unwrap(),
                    g
                )
                .mana_value(),
                1
            );
            assert!(!g.exile.contains(&z));
            assert_eq!(g.player(A).unwrap().mana_pool.total(), 0);
        }
        67339 => {
            for legend in [true, false] {
                let g = &mut game();
                let s = put(g, c);
                let mut d = real("Street Wraith");
                if legend {
                    d.card.supertypes = vec![ironsmith::Supertype::Legendary];
                }
                let x = add(g, &d, A, Hand);
                activate(g, x, &mut First);
                assert_eq!(g.stack.len(), 1);
                fund(g, "1");
                assert_eq!(action(g, s, 0).is_some(), legend);
                if legend {
                    activate(g, s, &mut First);
                    resolve(g);
                    assert_eq!(g.stack.len(), 2);
                }
            }
        }
        67359 => {
            fill(g, 8);
            let x = put(g, c);
            let y = add(g, &body(1, 5), A, BF);
            program(g, x, true, 0, vec![O(y)]);
            resolve(g);
            combat(g, y, &mut dm);
            g.move_object_by_effect(y, GY).unwrap();
            resolve(g);
            assert_eq!(draw_count(g), 5);
        }
        67374 => {
            let s = put(g, c);
            let x = enter(g, &real("Sol Ring"), A);
            trigger(g, s, 1);
            resolve(g);
            let y = tokens(g)[0];
            assert_eq!(g.current_power(y), Some(4));
            g.move_object_by_effect(x, GY).unwrap();
            assert_eq!(g.current_power(y), Some(4));
        }
        67408 => {
            let s = put(g, c);
            let x = add(g, &real("Forest"), A, Hand);
            let k = g.object(x).unwrap().stable_id;
            program(g, s, false, 1, vec![]);
            dm.choice = Some(x);
            finish(g, &mut dm);
            let y = g.find_object_by_stable_id(k).unwrap();
            assert_eq!(g.object(y).unwrap().zone, GY);
            target(g, s, y);
            resolve(g);
            let t = g.find_object_by_stable_id(k).unwrap();
            assert!(g.battlefield.contains(&t) && g.is_tapped(t));
        }
        67419 => {
            let s = add(g, &c.faces[1], A, BF);
            let y = add(g, &real("Runeclaw Bear"), B, GY);
            let z = add(g, &real("Ornithopter"), B, GY);
            let t = add(g, &real("Memnite"), B, GY);
            attack(g, &[s]);
            let q = hit(g);
            stack(g, q, s, 1, &mut dm);
            fund(g, "2");
            dm.num = 2;
            finish(g, &mut dm);
            let q = pend(g);
            dm.ts = vec![O(y), O(z), O(t)];
            stack(g, q, s, 1, &mut dm);
            resolve(g);
            assert!(g.player(B).unwrap().graveyard.is_empty());
            assert_eq!(g.battlefield.len(), 4);
        }
        67426 | 67427 => {
            let s = put(g, c);
            if c.id == 67426 {
                permanent(g, "Thought Reflection", A);
                fill(g, 10);
            } else {
                fill(g, 3);
            }
            program(g, s, true, 2, vec![]);
            resolve(g);
            assert_eq!(draw_count(g), if c.id == 67426 { 8 } else { 3 });
            trigger(g, s, usize::from(c.id == 67426));
        }
        67430 => {
            let s = put(g, c);
            add(g, &real("Earthquake"), B, Library);
            let q = step(g, Step::Upkeep);
            stack(g, q, s, 1, &mut dm);
            resolve(g);
            g.turn.phase = Phase::FirstMain;
            g.turn.step = None;
            let z = g.exile[0];
            fund(g, "3r");
            dm.num = 3;
            cast(g, z, &mut dm);
            assert_eq!(g.stack[0].x_value, Some(3));
            assert_eq!(g.stack.len(), 2);
            let spell = g.stack[0].object_id;
            stage(g, &real("Counterspell"), B, vec![O(spell)]);
            resolve(g);
            resolve(g);
            assert_eq!(g.player(B).unwrap().life, 16);
        }
        67435 => {
            let s = put(g, c);
            let y = permanent(g, "Walking Corpse", A);
            fill(g, 4);
            let q = step(g, Step::Upkeep);
            stack(g, q, s, 1, &mut dm);
            g.move_object_by_effect(y, GY).unwrap();
            for _ in 0..2 {
                permanent(g, "Walking Corpse", A);
            }
            resolve(g);
            assert_eq!(g.player(B).unwrap().life, 18);
        }
        67459 => {
            let s = put(g, c);
            let y = bodyp(g, B);
            let z = bodyp(g, B);
            let h = add(g, &real("Karn's Temporal Sundering"), A, Hand);
            fund(g, "4uu");
            dm.ts = vec![P(A), O(y)];
            cast(g, h, &mut dm);
            assert_eq!(g.stack.last().unwrap().object_id, s);
            dm.ts = vec![P(B), O(z)];
            finish(g, &mut dm);
            assert_eq!(g.stack[1].targets, vec![P(A), O(y)]);
        }
        67464..=67466 => {
            let x = put(g, c);
            let z = bodyp(g, A);
            assert!(!g.is_harnessed(x));
            let q = step(g, Step::Upkeep);
            assert!(!q.entries.iter().any(|e| e.source == x));
            g.turn.phase = Phase::FirstMain;
            g.turn.step = None;
            fund(g, "6b");
            dm.choice = Some(z);
            activate(g, x, &mut dm);
            resolve(g);
            assert!(g.is_harnessed(x));
            if c.id == 67465 {
                let s = stage(g, &real("Sculpting Steel"), A, vec![]);
                let k = g.object(s).unwrap().stable_id;
                dm.choice = Some(x);
                finish(g, &mut dm);
                let y = g.find_object_by_stable_id(k).unwrap();
                assert_eq!(g.current_name(y), g.current_name(x));
                assert!(!g.is_harnessed(y));
            }
            let t = add(g, &body(2, 2), A, GY);
            let target_key = g.object(t).unwrap().stable_id;
            let q = step(g, Step::Upkeep);
            dm.ts = vec![O(t)];
            stack(g, q, x, 1, &mut dm);
            resolve(g);
            assert!(
                g.battlefield
                    .contains(&g.find_object_by_stable_id(target_key).unwrap())
            );
        }
        67467 => {
            let x = put(g, c);
            let y = permanent(g, "Celebr-8000", A);
            next(g, y, 0, vec![]);
            trigger(g, x, 2);
            resolve(g);
            resolve(g);
            assert_eq!(g.counter_count(x, PLUS), 2);
        }
        67468 => {
            let x = put(g, c);
            permanent(g, "Barbarian Class", A);
            fill(g, 5);
            stage(g, &real("Contact Other Plane"), A, vec![]);
            resolve(g);
            trigger(g, x, 1);
            resolve(g);
            assert_eq!(g.counter_count(x, PLUS), 1);
        }
        67469 => {
            for n in [0, 1] {
                let g = &mut game();
                let s = put(g, c);
                let y = bodyp(g, A);
                attach(g, s, y);
                fill(g, 4);
                decks(g, A, Hand, n);
                let q = attack(g, &[y]);
                dm.last = true;
                stack(g, q, s, 1, &mut dm);
                assert_eq!(g.stack[0].chosen_modes, Some(vec![2]));
                resolve(g);
                assert_eq!(draw_count(g), 2);
                assert_eq!(g.player(A).unwrap().graveyard.len(), n);
            }
        }
        _ => unreachable!(),
    }
}
fn late(c: &Case) {
    let g = &mut game();
    let mut dm = yes();
    match c.id {
        67476 => {
            let y = bodyp(g, B);
            let x = g.create_token_object_from_definition(&c.def, A, BF);
            next(g, x, 0, vec![O(y)]);
            assert_eq!(g.exile.len(), 1);
            g.move_object_by_effect(x, GY).unwrap();
            let mut q = pend(g);
            ironsmith::game_loop::check_and_apply_sbas(g, &mut q).unwrap();
            stack(g, q, x, 1, &mut dm);
            resolve(g);
            assert_eq!(g.exile.len(), 1);
            assert!(g.player(B).unwrap().hand.is_empty());
        }
        67493 => {
            let x = add(g, &c.def, A, Zone::Command);
            let k = g.object(x).unwrap().stable_id;
            g.set_as_commander(x, A);
            fund(g, "9ggg");
            let cast = ironsmith::decision::compute_commander_actions(g, A)
                .unwrap().into_iter()
                .find(|a| matches!(a, LegalAction::CastSpell { spell_id, .. } if *spell_id == x))
                .expect("commander available from the command zone");
            act(g, A, cast, &mut First).unwrap();
            resolve(g);
            let t = g.find_object_by_stable_id(k).unwrap();
            assert!(g.current_has_static_ability_id(t, K::Haste));
            assert!(g.object_has_ability(
                t,
                &StaticAbility::ward(ironsmith::cost::TotalCost::mana(
                    ironsmith::ManaCost::from_generic(10)
                ))
            ));
        }
        67496 => {
            let x = put(g, c);
            let h = add(g, &real("Sol Ring"), A, Library);
            let k = g.object(h).unwrap().stable_id;
            for _ in 0..2 {
                add(g, &real("Forest"), A, Library);
            }
            let q = attack(g, &[x]);
            stack(g, q, x, 1, &mut dm);
            resolve(g);
            assert_eq!(g.exile.len(), 3);
            assert_eq!(
                g.counter_count(g.find_object_by_stable_id(k).unwrap(), CounterType::Time),
                3
            );
            assert_eq!(
                g.exile
                    .iter()
                    .filter(|&&i| g.object_has_card_type(i, Land)
                        && g.counter_count(i, CounterType::Time) == 0)
                    .count(),
                2
            );
        }
        67574 => {
            let x = put(g, c);
            let h = add(g, &real("Dawn Charm"), A, GY);
            let y = permanent(g, "Snapcaster Mage", A);
            next(g, y, 0, vec![O(h)]);
            fund(g, "1w");
            cast(g, h, &mut dm);
            let m = g.stack[0].chosen_modes.clone().unwrap();
            assert_eq!(g.stack.len(), 2);
            assert!(g.battlefield.contains(&x));
            finish(g, &mut dm);
            assert_eq!(g.stack.len(), 3);
            assert!(g.stack.iter().all(|e| e.chosen_modes.as_ref() == Some(&m)));
        }
        67589 => {
            let x = put(g, c);
            let y = permanent(g, "Granite Gargoyle", A);
            g.mark_damage(y, 5);
            sba(g);
            let z = g.player(A).unwrap().graveyard[0];
            fund(g, "4");
            let a = action(g, x, 1).unwrap();
            dm.ts = vec![O(z)];
            act(g, A, a, &mut dm).unwrap();
            resolve(g);
            assert_eq!(draw_count(g), 1);
            assert_eq!(
                g.current_name(g.player(A).unwrap().hand[0]).unwrap(),
                "Granite Gargoyle"
            );
        }
        67598 => {
            let s = put(g, c);
            let x = permanent(g, "Ilharg, the Raze-Boar", A);
            let h = add(g, &real("Serra Sphinx"), A, Hand);
            let q = attack(g, &[x]);
            stack(g, q, x, 1, &mut dm);
            dm.choice = Some(h);
            finish(g, &mut dm);
            assert_eq!(g.combat.as_ref().unwrap().attackers.len(), 2);
            trigger(g, s, 0);
        }
        67603 => {
            let s = put(g, c);
            let defs = subject(
                &json!({"route":"invasion-of-zendikar","faces":["Invasion of Zendikar","Awakened Skyclave"]}),
            );
            for d in &defs {
                g.register_linked_face_definition(d);
            }
            let x = add(g, &defs[0], A, BF);
            g.set_battle_protector(x, B);
            let n = g.counter_count(x, CounterType::Defense);
            if n == 0 {
                g.add_counters(x, CounterType::Defense, 3).unwrap();
            }
            assert!(
                g.battlefield.contains(&s) && g.current_has_static_ability_id(x, K::Indestructible)
            );
            stage(g, &real("Lightning Bolt"), B, vec![O(x)]);
            resolve(g);
            assert_eq!(g.counter_count(x, CounterType::Defense), 0);
            trigger(g, x, 1);
            finish(g, &mut dm);
            assert!(!g.battlefield.contains(&x));
            assert_eq!(g.stack.len(), 1);
        }
        67610 => {
            for n in [4, 5, 6] {
                let g = &mut game();
                let x = put(g, c);
                let mut d = real("Forest");
                d.card.subtypes.push(Subtype::Town);
                let ids = (0..n).map(|_| add(g, &d, A, BF)).collect::<Vec<_>>();
                g.turn.phase = Phase::Combat;
                g.turn.step = Some(Step::BeginCombat);
                let mut q = TriggerQueue::new();
                ironsmith::generate_and_queue_step_triggers(g, &mut q);
                stack(g, q, x, usize::from(n >= 5), &mut dm);
                if n >= 5 {
                    g.move_object_by_effect(ids[0], GY).unwrap();
                    resolve(g);
                    assert_eq!(tokens(g).len(), usize::from(n > 5));
                }
            }
        }
        67617 => {
            for gone in [false, true] {
                let g = &mut game();
                let x = put(g, c);
                g.add_counters(x, CounterType::Time, 1).unwrap();
                let q = attack(g, &[x]);
                dm.ts = vec![P(B)];
                stack(g, q, x, 1, &mut dm);
                assert_eq!(g.stack[0].targets, vec![P(B)]);
                g.add_counters(x, CounterType::Time, 3).unwrap();
                if gone {
                    g.move_object_by_effect(x, GY).unwrap();
                }
                resolve(g);
                assert_eq!(g.player(B).unwrap().life, 16);
            }
        }
        67628 => {
            let x = put(g, c);
            g.tap(x);
            g.add_counters(x, CounterType::Stun, 2).unwrap();
            let n = g.counter_count(x, CounterType::Stun);
            let mut d = body(1, 1);
            d.card.subtypes.push(Subtype::Tentacle);
            let y = add(g, &d, A, BF);
            g.move_object_by_effect(y, GY).unwrap();
            target(g, x, x);
            resolve(g);
            assert!(g.is_tapped(x));
            assert_eq!(g.counter_count(x, CounterType::Stun), n - 1);
        }
        67693 => {
            let x = put(g, c);
            let h = add(g, &real("Swamp"), B, Hand);
            let y = g.move_object_by_effect(h, BF).unwrap();
            trigger(g, x, 1);
            change(g, y, Modification::ChangeController(A));
            resolve(g);
            assert_eq!(g.player(B).unwrap().life, 17);
            assert_eq!(g.player(A).unwrap().life, 20);
        }
        67695 => {
            let x = put(g, c);
            let y = permanent(g, "Forest", A);
            program(g, x, true, 0, vec![]);
            let z = permanent(g, "Forest", A);
            resolve(g);
            let after = permanent(g, "Forest", A);
            assert!(
                g.current_is_creature(y)
                    && g.current_is_creature(z)
                    && !g.current_is_creature(after)
            );
        }
        67767 => {
            for pay in [false, true] {
                let g = &mut game();
                let _x = put(g, c);
                g.mark_upkeep_began(A);
                g.finish_upkeep_duration_tracking();
                let x = enter(g, &real("Mogg War Marshal"), A);
                let _ = pend(g);
                g.turn.turn_number += 2;
                // The fixture bypasses turn advancement. Seed the new upkeep's
                // eligibility from control changes since the previous one.
                g.mark_upkeep_began(A);
                let q = step(g, Step::Upkeep);
                stack(g, q, x, 1, &mut dm);
                dm.yes = pay;
                finish(g, &mut dm);
                assert_eq!(g.battlefield.contains(&x), pay);
            }
        }
        67770 => {
            let x = put(g, c);
            let y = permanent(g, "Mirran Crusader", B);
            attack(g, &[x]);
            let q = block(g, &[(y, x)]).unwrap();
            stack(g, q, x, 1, &mut dm);
            assert!(g.stack[0].targets.is_empty());
            resolve(g);
            let q = step(g, Step::EndCombat);
            all(g, q);
            resolve(g);
            assert!(!g.battlefield.contains(&y));
        }
        67772 => {
            let x = kicked(g, &c.def);
            for _ in 0..6 {
                add(g, &real("Forest"), A, Library);
            }
            let before = g.player(A).unwrap().library.to_vec();
            let mut after = before.clone();
            after.reverse();
            g.queue_transcript_library_shuffle_order(A, before, after.clone());
            trigger(g, x, 1);
            finish(g, &mut dm);
            assert_eq!(g.player(A).unwrap().library.to_vec(), after);
        }
        67780 => {
            let y = bodyp(g, A);
            g.add_counters(y, PLUS, 5).unwrap();
            for p in [A, B] {
                add(g, &c.def, p, GY);
            }
            stage(g, &real("Exhume"), A, vec![]);
            finish(g, &mut dm);
            let mut ns = g
                .battlefield
                .iter()
                .filter(|&&i| i != y)
                .map(|&i| g.counter_count(i, PLUS))
                .collect::<Vec<_>>();
            ns.sort();
            assert_eq!(ns, vec![0, 5]);
            assert_eq!(g.counter_count(y, PLUS), 0);
        }
        67785 => {
            let x = add(g, &c.def, A, Hand);
            let z = permanent(g, "Sol Ring", B);
            fund(g, "2g");
            dm.ts = vec![O(z)];
            cast(g, x, &mut dm);
            assert_eq!(g.stack.len(), 2);
            g.move_object_by_effect(z, GY).unwrap();
            resolve(g);
            let y = g.stack[0].object_id;
            let k = g.object(y).unwrap().stable_id;
            resolve(g);
            let t = g.find_object_by_stable_id(k).unwrap();
            g.move_object_by_effect(t, GY).unwrap();
            trigger(g, t, 0);
        }
        67808 | 67809 => {
            let g = &mut three();
            let s = put(g, c);
            let x = bodyp(g, B);
            change(g, x, Modification::ChangeController(A));
            g.mark_damage(x, 3);
            let lost = if c.id == 67809 { A } else { B };
            g.player_mut(lost).unwrap().life = 0;
            let mut q = TriggerQueue::new();
            ironsmith::game_loop::check_and_apply_sbas(g, &mut q).unwrap();
            assert!(!g.player(lost).unwrap().is_in_game());
            if lost == A {
                assert!(g.player(A).unwrap().life <= 0);
            } else {
                stack(g, q, s, 1, &mut dm);
                resolve(g);
                assert_eq!(g.player(A).unwrap().life, 22);
            }
        }
        67811 => {
            use ironsmith::special_actions::{SpecialAction, TurnFaceUpMethod, can_perform};
            let x = put(g, c);
            let y = permanent(g, "Isamaru, Hound of Konda", A);
            g.set_as_commander(y, A);
            let h = add(g, &real("Goblin Guide"), B, Library);
            let k = g.object(h).unwrap().stable_id;
            g.turn.active_player = B;
            let q = step(g, Step::Upkeep);
            stack(g, q, x, 1, &mut dm);
            resolve(g);
            let t = g.find_object_by_stable_id(k).unwrap();
            assert!(g.is_face_down(t));
            let a = SpecialAction::TurnFaceUp {
                permanent_id: t,
                method: TurnFaceUpMethod::PrintedManaCost,
            };
            assert!(can_perform(&a, g, A, &mut First).is_err());
            let r = permanent(g, "Mountain", A);
            mana(g, r, 0);
            assert!(can_perform(&a, g, A, &mut First).is_ok());
        }
        67822 => {
            let x = enter(g, &c.def, A);
            decks(g, B, Hand, 5);
            let q = pend(g);
            dm.ts = vec![P(B)];
            stack(g, q, x, 1, &mut dm);
            permanent(g, "Cloud of Faeries", A);
            struct Reveal(usize);
            impl DecisionMaker for Reveal {
                fn view_cards(
                    &mut self,
                    _: &GameState,
                    _: PlayerId,
                    ids: &[ObjectId],
                    c: &ironsmith::decisions::context::ViewCardsContext,
                ) {
                    if c.public {
                        self.0 = self.0.max(ids.len());
                    }
                }
            }
            let mut d = Reveal(0);
            finish(g, &mut d);
            assert_eq!(d.0, 2);
        }
        67833..=67835 => {
            for one in [false, true] {
                let g = &mut game();
                for _ in 0..3 {
                    add(
                        g,
                        &real(if c.id == 67835 {
                            "Glorious Anthem"
                        } else {
                            "Sol Ring"
                        }),
                        A,
                        Library,
                    );
                }
                stage(g, &c.def, A, vec![]);
                struct Discard(usize);
                impl DecisionMaker for Discard {
                    fn decide_objects(
                        &mut self,
                        _: &GameState,
                        c: &SelectObjectsContext,
                    ) -> Vec<ObjectId> {
                        c.candidates
                            .iter()
                            .filter(|a| a.legal)
                            .map(|a| a.id)
                            .take(self.0)
                            .collect()
                    }
                }
                finish(g, &mut Discard(if one { 1 } else { 2 }));
                assert_eq!(draw_count(g), if one { 2 } else { 1 });
            }
        }
        _ => unreachable!(),
    }
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "earlier" | "historical" => previous(c),
        "early" => early(c),
        "middle" => middle(c),
        "late" => late(c),
        _ => unreachable!(),
    }
}
