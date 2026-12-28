use super::myriad::{act, fund};
use super::*;
use Target::{Object as O, Player as P};
use Zone::{Battlefield as BF, Exile, Graveyard as GY, Hand, Library, Stack};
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
fn ntrig(g: &GameState, x: ObjectId) -> usize {
    g.current_abilities(x)
        .unwrap()
        .iter()
        .filter(|a| matches!(a.kind, AbilityKind::Triggered(_)))
        .count()
}
fn walker(g: &mut GameState) -> ObjectId {
    add(
        g,
        &CardDefinitionBuilder::new(CardId::new(), "Walker")
            .card_types(vec![Planeswalker])
            .loyalty(5)
            .build(),
        B,
        BF,
    )
}
fn walk(g: &mut GameState, x: ObjectId, y: ObjectId) -> TriggerQueue {
    g.remove_summoning_sickness(x);
    g.turn.phase = Phase::Combat;
    g.turn.step = Some(Step::DeclareAttackers);
    let mut co = CombatState::default();
    let mut q = TriggerQueue::new();
    apply_attacker_declarations(
        g,
        &mut co,
        &mut q,
        &[AttackerDeclaration {
            creature: x,
            target: AttackTarget::Planeswalker(y),
        }],
    )
    .unwrap();
    g.combat = Some(co);
    q
}
fn turn(g: &mut GameState) {
    g.turn.active_player = A;
    g.turn.phase = Phase::Beginning;
    g.turn.step = Some(Step::Untap);
    ironsmith::turn::execute_untap_step(g);
    g.refresh_continuous_state().unwrap();
}
fn legal(g: &GameState, x: ObjectId, p: PlayerId) -> Option<LegalAction> {
    ironsmith::compute_legal_actions(g, p)
        .unwrap()
        .into_iter()
        .find(|a| matches!(a,LegalAction::CastSpell{spell_id,..}if *spell_id==x))
}
fn mana(g: &mut GameState, x: ObjectId, i: usize) {
    ironsmith::special_actions::perform_activate_mana_ability(g, A, x, i, &mut First).unwrap();
}
fn early(c: &Case) {
    let g = &mut game();
    let mut dm = yes();
    match c.id {
        66396 | 66398 => {
            for p in [A, B] {
                let g = &mut game();
                put(g, c);
                g.turn.active_player = p;
                g.turn.priority_player = Some(p);
                let s = add(g, &real("Sol Ring"), p, Hand);
                let t = add(g, &real("Signal Pest"), p, Hand);
                g.player_mut(p).unwrap().mana_pool.colorless = 1;
                assert!(legal(g, s, p).is_none() && legal(g, t, p).is_some());
                g.player_mut(p).unwrap().mana_pool.colorless = 2;
                assert!(legal(g, s, p).is_some());
            }
        }
        66404 => {
            let x = put(g, c);
            for d in ["Raise the Alarm", "Strike It Rich"] {
                stage(g, &real(d), A, vec![]);
                resolve(g);
            }
            let t = tokens(g);
            assert_eq!(t.len(), 3);
            g.move_object_by_effect(t[0], GY).unwrap();
            change(g, t[1], Modification::ChangeController(B));
            let q = step(g, Step::End);
            stack(g, q, x, 1, &mut dm);
            resolve(g);
            assert_eq!(
                tokens(g)
                    .iter()
                    .filter(|&&z| g.current_has_subtype(z, Subtype::Spirit))
                    .count(),
                3
            );
        }
        66406 => {
            for mode in 0..3 {
                let g = &mut game();
                let t = permanent(g, "Isamaru, Hound of Konda", A);
                let x = enter(g, &c.def, A);
                target(g, x, t);
                if mode == 1 {
                    change(g, x, Modification::ChangeController(B));
                }
                if mode == 2 {
                    g.move_object_by_effect(x, Exile).unwrap();
                }
                resolve(g);
                assert_eq!(
                    g.current_has_static_ability_id(t, K::Indestructible),
                    mode == 0
                );
            }
        }
        66475 => {
            let y = add(g, &c.def, B, BF);
            g.add_counters(y, CounterType::Loyalty, 6).unwrap();
            let z = add(g, &body(1, 1), B, BF);
            let x = add(g, &body(2, 2), A, BF);
            walk(g, x, y);
            assert!(g.attach_object_to_target(y, AttachmentTarget::Object(z)));
            let n = g.counter_count(y, CounterType::Loyalty);
            hit(g);
            assert_eq!(g.counter_count(y, CounterType::Loyalty), n - 2);
        }
        66478 | 66483 => {
            let y = permanent(g, "Mayhem Devil", B);
            let x = put(g, c);
            next(g, x, 0, vec![O(y)]);
            assert_eq!(g.current_controller(y), Some(A));
            program(g, x, false, 2, vec![]);
            g.stack.last_mut().unwrap().chapter_ability_source = Some(x);
            g.add_counters(x, CounterType::Lore, 3).unwrap();
            sba(g);
            assert_eq!(g.current_controller(y), Some(A));
            resolve(g);
            sba(g);
            assert!(!g.battlefield.contains(&x));
            assert_eq!(g.current_controller(y), Some(B));
            if c.id == 66483 {
                let q = pend(g);
                let e = q.entries.iter().find(|e| e.source == y).unwrap();
                assert_eq!(e.controller, A);
            }
        }
        66491 | 66492 => {
            for mode in 0..=if c.id == 66491 { 2 } else { 0 } {
                let g = &mut game();
                let x = put(g, c);
                let y = permanent(g, "Isamaru, Hound of Konda", A);
                let z = permanent(g, "Hill Giant", B);
                g.add_counters(z, PLUS, 3).unwrap();
                let z = g.move_object_by_effect(z, Exile).unwrap();
                g.add_counters(z, CounterType::Named("memory".into()), 1)
                    .unwrap();
                let a = action(g, x, 0).unwrap();
                struct Ordered(ObjectId, ObjectId);
                impl DecisionMaker for Ordered {
                    fn decide_targets(&mut self, _: &GameState, c: &TargetsContext) -> Vec<Target> {
                        c.requirements
                            .iter()
                            .map(|r| {
                                [O(self.0), O(self.1)]
                                    .into_iter()
                                    .find(|t| r.legal_targets.contains(t))
                                    .unwrap()
                            })
                            .collect()
                    }
                }
                act(g, A, a, &mut Ordered(y, z)).unwrap();
                let mut live = y;
                if mode == 1 {
                    g.move_object_by_effect(z, GY).unwrap();
                }
                if mode == 2 {
                    let t = g.move_object_by_effect(y, Exile).unwrap();
                    live = g.move_object_by_effect(t, BF).unwrap();
                }
                resolve(g);
                assert_eq!(g.current_power(live), Some(if mode == 0 { 3 } else { 2 }));
            }
        }
        66532 => {
            for blink in [true, false] {
                let g = &mut game();
                let x = put(g, c);
                let y = permanent(g, "Isamaru, Hound of Konda", B);
                g.move_object_by_effect(y, GY).unwrap();
                trigger(g, x, 1);
                if blink {
                    let z = g.move_object_by_effect(x, Exile).unwrap();
                    g.move_object_by_effect(z, BF).unwrap();
                }
                resolve(g);
                assert_eq!(g.player(A).unwrap().library.len(), usize::from(!blink));
                assert_eq!(g.battlefield.len(), usize::from(blink));
            }
        }
        66538 | 66539 => {
            let g = &mut three();
            let x = put(g, c);
            let y = add(g, &body(2, 2), A, BF);
            if c.id == 66538 {
                let w = walker(g);
                walk(g, y, w);
            } else {
                attack(g, &[y]);
                g.leave_game(B).unwrap();
            }
            mana(g, x, 1);
            assert_eq!(
                g.player(A).unwrap().mana_pool.total(),
                u32::from(c.id == 66539)
            );
        }
        66541 | 66552 => {
            let x = put(g, c);
            next(g, x, 0, vec![]);
            let y = tokens(g)[0];
            g.add_counters(y, PLUS, 2).unwrap();
            stage(g, &real("Giant Growth"), A, vec![O(y)]);
            resolve(g);
            next(g, x, 1, vec![O(y)]);
            assert_eq!(g.current_power(y), Some(9));
            g.move_object_by_effect(x, GY).unwrap();
            cleanup(g);
            assert_eq!(g.current_power(y), Some(6));
        }
        66554 | 66556 => {
            let x = put(g, c);
            change(g, x, Modification::AddCardTypes(vec![Creature]));
            fill(g, 2);
            let z = add(g, &real("Lightning Bolt"), A, Library);
            let view = |g: &GameState| {
                g.effect_store
                    .grant_registry
                    .grants_private_library_top_view_of(g, A, A)
            };
            assert!(!view(g));
            let q = attack(g, &[x]);
            stack(g, q, x, 1, &mut dm);
            resolve(g);
            g.turn.priority_player = Some(B);
            assert!(view(g) && g.stack.is_empty());
            if c.id == 66554 {
                struct Window(bool);
                impl DecisionMaker for Window {
                    fn decide_targets(&mut self, g: &GameState, _: &TargetsContext) -> Vec<Target> {
                        assert!(
                            g.has_library_top_announcement()
                                && !g.static_library_top_visible_during_announcements(A)
                        );
                        self.0 = true;
                        vec![P(B)]
                    }
                }
                let mut w = Window(false);
                fund(g, "r");
                g.turn.priority_player = Some(A);
                let a = offered(g, z).unwrap();
                act(g, A, a, &mut w).unwrap();
                assert!(w.0 && g.static_library_top_visible_during_announcements(A));
            } else {
                cleanup(g);
                assert!(!view(g));
            }
        }
        66562 => {
            let x = put(g, c);
            fund(g, "2");
            let y = add(g, &body(1, 1), A, Hand);
            assert!(action(g, x, 1).is_none());
            g.move_object_by_effect(y, GY).unwrap();
            add(g, &real("Lightning Bolt"), A, Library);
            let a = action(g, x, 1).unwrap();
            act(g, A, a, &mut First).unwrap();
            add(g, &body(1, 1), A, Hand);
            finish(g, &mut dm);
            assert_eq!(draw_count(g), 2);
        }
        66595 | 66596 => {
            let x = put(g, c);
            let y = permanent(g, "Serra Angel", A);
            let z = add(g, &body(1, 1), B, BF);
            fund(g, "www");
            dm.ts = vec![O(y)];
            activate(g, x, &mut dm);
            resolve(g);
            assert_eq!(g.counter_count(y, CounterType::Enlightened), 1);
            if c.id == 66595 {
                change(g, y, Modification::RemoveSubtypes(vec![Subtype::Angel]));
                assert!(!g.current_has_subtype(y, Subtype::Angel));
            } else {
                g.remove_counters(y, CounterType::Enlightened, 1, None, None)
                    .unwrap();
                g.add_counters(z, CounterType::Enlightened, 1).unwrap();
            }
            g.update_cant_effects();
            assert!(!g.can_lose_game(A) && g.can_lose_game(B));
            g.move_object_by_effect(y, GY).unwrap();
            g.update_cant_effects();
            assert!(g.can_lose_game(A));
        }
        66597..=66599 => {
            let x = put(g, c);
            let eye = permanent(g, "Eye of Vecna", A);
            permanent(g, "Hand of Vecna", A);
            if c.id == 66597 {
                let t = stage(g, &real("Sculpting Steel"), A, vec![]);
                let k = g.object(t).unwrap().stable_id;
                dm.choice = Some(eye);
                finish(g, &mut dm);
                assert_eq!(
                    g.object(g.find_object_by_stable_id(k).unwrap())
                        .unwrap()
                        .name
                        .to_string(),
                    "Eye of Vecna"
                );
                g.move_object_by_effect(eye, GY).unwrap();
                let _ = pend(g);
                dm.choice = None;
            }
            fill(g, 3);
            activate(g, x, &mut dm);
            resolve(g);
            let z = tokens(g)[0];
            assert_eq!(ntrig(g, z), if c.id == 66597 { 2 } else { 4 });
            if c.id == 66599 {
                trigger(g, z, 1);
                resolve(g);
                assert_eq!(draw_count(g), 1);
                assert_eq!(g.player(A).unwrap().life, 18);
            }
        }
        _ => unreachable!(),
    }
}
fn middle(c: &Case) {
    let g = &mut game();
    let mut dm = yes();
    match c.id {
        66611 => {
            let s = add(g, &c.def, B, BF);
            let before = g.player(B).unwrap().life;
            program(g, s, false, 0, vec![]);

            resolve(g);
            let food = tokens(g)[0];
            assert_eq!(g.current_controller(food), Some(B));
            let x = add(g, &body(1, 1), A, BF);
            attack(g, &[x]);
            let q = hit(g);
            stack(g, q, s, 1, &mut dm);
            resolve(g);
            assert!(!g.battlefield.contains(&food));
            assert_eq!(g.player(B).unwrap().life, before - 1);
        }
        66634 => {
            let x = put(g, c);
            let q = step(g, Step::End);
            assert!(!q.entries.iter().any(|e| e.source == x));
            let s = add(g, &real("Dawn Charm"), A, Hand);
            fund(g, "ww");
            let a = offered(g, s).unwrap();
            act(g, A, a, &mut dm).unwrap();
            assert!(g.stack.last().unwrap().chosen_modes.is_some());
            resolve(g);
            trigger(g, x, 0);
            g.turn.active_player = B;
            let q = step(g, Step::End);
            assert!(q.entries.iter().any(|e| e.source == x));
        }
        66653 => {
            let s = put(g, c);
            fund(g, "4");
            activate(g, s, &mut dm);
            resolve(g);
            let x = permanent(g, "Jace Beleren", A);
            g.add_counters(x, CounterType::Loyalty, 3).unwrap();
            for p in [A, B] {
                for _ in 0..4 {
                    add(g, &body(1, 1), p, Library);
                }
            }
            for i in 0..2 {
                g.turn.priority_player = Some(A);
                assert!(g.stack.is_empty());
                let a = action(g, x, 0).unwrap_or_else(|| panic!("loyalty activation {}", i + 1));
                act(g, A, a, &mut dm).unwrap();
                resolve(g);
            }
            assert!(action(g, x, 0).is_none());
            assert_eq!(draw_count(g), 2);
        }
        66668 | 66669 | 66675 => {
            let x = put(g, c);
            let z = add(g, &body(1, 1), A, BF);
            if c.id == 66669 {
                let y = permanent(g, "Sower of Temptation", A);
                let b = add(g, &body(1, 1), B, BF);
                next(g, y, 0, vec![O(b)]);
                assert_eq!(g.current_controller(b), Some(A));
                next(g, x, 0, vec![]);
                assert!(g.is_phased_out(y) && g.is_phased_out(b));
                let t = tokens(g)[0];
                g.move_object_by_effect(t, GY).unwrap();
                turn(g);
                assert!(!g.is_phased_out(y));
                assert_eq!(g.current_controller(b), Some(B));
            } else {
                next(g, x, 0, vec![]);
                assert!(g.is_phased_out(z));
                let t = tokens(g)[0];
                if c.id == 66668 {
                    turn(g);
                    assert!(g.is_phased_out(z));
                    g.move_object_by_effect(t, GY).unwrap();
                    turn(g);
                    assert!(!g.is_phased_out(z));
                } else {
                    let y = g.create_token_object_from_definition(&body(2, 2), A, BF);
                    program(g, x, false, 2, vec![]);
                    finish(
                        g,
                        &mut Pick {
                            choice: Some(y),
                            ..Default::default()
                        },
                    );
                    assert!(!g.battlefield.contains(&y) && g.battlefield.contains(&t));
                    assert_eq!(g.player(A).unwrap().life, 25);
                }
            }
        }
        66711 => {
            let x = put(g, c);
            for p in [A, B] {
                add(g, &body(1, 1), p, BF);
            }
            program(g, x, false, 1, vec![]);
            finish(g, &mut dm);
            assert_eq!(g.exile.len(), 2);
            assert_eq!(g.player(A).unwrap().life, 7);
        }
        66716 => {
            for num in [0, 1] {
                let g = &mut game();
                let x = put(g, c);
                fill(g, 4);
                let y = add(g, &body(1, 1), A, GY);
                dm.choice = Some(y);
                if num == 1 {
                    add(g, &body(1, 1), A, Hand);
                }
                g.force_next_die_roll(20);
                program(g, x, true, 0, vec![]);
                finish(g, &mut dm);
                assert_eq!(draw_count(g), 3 * num);
                assert_eq!(g.battlefield.len(), 2 - num);
            }
        }
        66748 => {
            for gone in [true, false] {
                let g = &mut game();
                let z = add(g, &body(1, 1), A, BF);
                g.add_counters(z, PLUS, 1).unwrap();
                let y = add(g, &body(1, 1), B, BF);
                let x = enter(g, &c.def, A);
                target(g, x, y);
                if gone {
                    g.move_object_by_effect(y, GY).unwrap();
                }
                resolve(g);
                assert_eq!(g.counter_count(z, PLUS), if gone { 1 } else { 2 });
            }
        }
        66751 => {
            let x = put(g, c);
            let y = add(g, &body(2, 2), A, BF);
            assert!(g.attach_object_to_target(x, AttachmentTarget::Object(y)));
            g.refresh_continuous_state().unwrap();
            assert_eq!(g.current_power(y), Some(3));
            // Separate a missing granted ability or illegal nonmana cost
            // from an incorrect power discount.
            let mut full = g.clone();
            full.player_mut(A).unwrap().mana_pool.colorless = 15;
            assert!(action(&full, y, 0).is_some(), "unavailable even for the printed cost");
            g.player_mut(A).unwrap().mana_pool.colorless = 11;
            assert!(action(g, y, 0).is_none());
            fund(g, "1");
            assert_eq!(g.player(A).unwrap().mana_pool.total(), 12);
            assert!(action(g, y, 0).is_some(), "missing three-mana power discount");
            dm.ts = vec![P(B)];
            activate(g, y, &mut dm);
            assert_eq!(g.player(A).unwrap().mana_pool.total(), 0);
            assert_eq!(g.current_power(y), Some(2));
            assert_eq!(g.exile.len(), 1);
        }
        66763 => {
            let x = add(g, &c.faces[1], A, BF);
            for _ in 0..2 {
                permanent(g, "Shivan Dragon", A);
            }
            permanent(g, "Shivan Dragon", B);
            stage(g, &real("Planar Cleansing"), A, vec![]);
            resolve(g);
            trigger(g, x, 3);
            assert!(g.battlefield.is_empty());
        }
        66767 => {
            let x = put(g, c);
            fill(g, 5);
            next(g, x, 0, vec![]);
            let t = g.exile[0];
            assert!(g.is_face_down(t));
            g.move_object_by_effect(x, GY).unwrap();
            assert!(g.physical_card_viewable_by(t, A) && !g.physical_card_viewable_by(t, B));
        }
        66768 => {
            let x = g.create_token_object_from_definition(&body(1, 1), A, BF);
            stage(g, &c.def, A, vec![O(x)]);
            resolve(g);
            sba(g);
            assert!(g.battlefield.is_empty());
            ironsmith::turn::execute_cleanup_step(g);
            g.next_turn();
            g.mark_upkeep_began(B);
            let q = step(g, Step::Upkeep);
            all(g, q);
            resolve(g);
            let t = tokens(g);
            assert_eq!(t.len(), 1);
            assert!(g.current_has_subtype(t[0], Subtype::Bird) && g.current_power(t[0]) == Some(4));
        }
        66780 => {
            let s = put(g, c);
            let x = add(g, &body(4, 4), A, BF);
            let y = add(g, &body(4, 4), A, BF);
            let z = add(g, &body(3, 3), A, BF);
            for _ in 0..3 {
                add(g, &real("Forest"), A, Library);
            }
            let q = attack(g, &[x, y, z]);
            stack(g, q, s, 1, &mut dm);
            g.move_object_by_effect(x, GY).unwrap();
            g.move_object_by_effect(y, GY).unwrap();
            struct Max;
            impl DecisionMaker for Max {
                fn decide_objects(
                    &mut self,
                    _: &GameState,
                    c: &SelectObjectsContext,
                ) -> Vec<ObjectId> {
                    c.candidates
                        .iter()
                        .filter(|v| v.legal)
                        .map(|v| v.id)
                        .take(c.max.unwrap_or(3))
                        .collect()
                }
            }
            finish(g, &mut Max);
            assert_eq!(
                g.battlefield
                    .iter()
                    .filter(|&&i| g.object_has_card_type(i, Land) && g.is_tapped(i))
                    .count(),
                2
            );
        }
        66821 => {
            let s = put(g, c);
            let h = add(g, &real("The First Doctor"), A, Hand);
            fund(g, "wu");
            assert!(offered(g, h).is_none());
            next(g, s, 1, vec![]);
            assert!(offered(g, h).is_some());
            let y = tokens(g)
                .into_iter()
                .find(|&t| g.current_is_creature(t))
                .unwrap();
            g.move_object_by_effect(y, GY).unwrap();
            assert!(offered(g, h).is_none());
        }
        66822 => {
            let x = put(g, c);
            let y = permanent(g, "Solemn Simulacrum", A);
            next(g, x, 2, vec![O(y)]);
            let t = tokens(g)[0];
            assert!(g.current_is_creature(t) && g.object_has_card_type(t, Artifact));
            assert!(
                g.current_has_subtype(t, Subtype::Alien)
                    && !g.current_has_subtype(t, Subtype::Golem)
            );
        }
        66835 => {
            let g = &mut three();
            let x = add(g, &c.faces[1], A, BF);
            add(g, &real("Sol Ring"), A, GY);
            let q = attack(g, &[x]);
            stack(g, q, x, 1, &mut dm);
            add(g, &real("Lightning Bolt"), A, GY);
            add(g, &real("Forest"), A, GY);
            add(g, &body(1, 1), A, GY);
            resolve(g);
            for p in [B, PlayerId(2)] {
                assert_eq!(g.player(p).unwrap().life, 18);
            }
        }
        66836 => {
            let defs = subject(
                &json!({"route":"delver-of-secrets","faces":["Delver of Secrets","Insectile Aberration"]}),
            );
            for z in [Hand, Library, GY] {
                add(g, &defs[0], B, z);
            }
            for d in &defs {
                g.register_linked_face_definition(d);
            }
            let y = add(g, &defs[0], B, BF);
            assert!(g.transform_permanent(y).unwrap());
            stage(g, &c.def, A, vec![O(y)]);
            finish(g, &mut dm);
            assert_eq!(g.exile.len(), 1);
            assert_eq!(g.player(B).unwrap().hand.len(), 1);
            assert_eq!(g.player(B).unwrap().graveyard.len(), 1);
            assert_eq!(g.player(B).unwrap().library.len(), 1);
        }
        66838 => {
            for life in [17, 5] {
                let g = &mut game();
                g.player_mut(A).unwrap().life = life;
                let x = put(g, c);
                let z = permanent(g, "Ajani's Pridemate", A);
                let q = step(g, Step::End);
                stack(g, q, x, 1, &mut dm);
                resolve(g);
                assert_eq!(g.player(A).unwrap().life, 10);
                if life == 17 {
                    assert_eq!(
                        g.turn_store.turn_history.total_life_lost_for_players(&[A]),
                        7
                    );
                } else {
                    trigger(g, z, 1);
                    resolve(g);
                    assert_eq!(g.counter_count(z, PLUS), 1);
                }
            }
        }
        66862 => {
            let x = put(g, c);
            assert!(g.object_has_card_type(x, Planeswalker));
            assert!(g.current_subtypes(x).unwrap().is_empty());
            let y = permanent(g, "Jace Beleren", A);
            assert!(!g.current_subtypes(y).unwrap().is_empty());
        }
        66863 => {
            let x = put(g, c);
            let y = g.create_token_object_from_definition(&body(3, 4), A, BF);
            g.add_counters(y, PLUS, 3).unwrap();
            fund(g, "1");
            dm.choice = Some(y);
            activate(g, x, &mut dm);
            resolve(g);
            assert!(!g.battlefield.contains(&y));
            assert_eq!(
                (g.current_power(x), g.current_toughness(x)),
                (Some(3), Some(4))
            );
        }
        _ => unreachable!(),
    }
}
fn pools(c: &Case) {
    let g = &mut game();
    let s = add(g, &c.faces[1], A, BF);
    let y = add(g, &body(1, 1), A, BF);
    g.add_counters(y, PLUS, 2).unwrap();
    fill(g, 5);
    let d = real("Wall of Omens");
    let h = add(g, &d, A, Hand);
    mana(g, s, 0);
    fund(g, "w");
    let a = offered(g, h).unwrap();
    let mut dm = Pick {
        ts: vec![O(y)],
        yes: true,
        ..Default::default()
    };
    act(g, A, a, &mut dm).unwrap();
    assert_eq!(g.stack.len(), 2);
    assert_eq!(g.stack.last().unwrap().object_id, s);
    resolve(g);
    assert_eq!(g.stack.len(), 1);
    assert_eq!(g.current_name(y).unwrap().to_string(), "Wall of Omens");
    assert_eq!(
        (g.current_power(y), g.current_toughness(y)),
        (Some(2), Some(6))
    );
    trigger(g, y, 0);
    resolve(g);
    let q = pend(g);
    assert_eq!(q.entries.len(), 1);
    all(g, q);
    resolve(g);
    assert_eq!(draw_count(g), 1);
    cleanup(g);
    assert_eq!(g.current_power(y), Some(3));
}
fn late(c: &Case) {
    let g = &mut game();
    let mut dm = yes();
    match c.id {
        66875 => {
            let x = put(g, c);
            let y = add(g, &real("Ancestral Vision"), A, Hand);
            g.remove_summoning_sickness(x);
            fund(g, "u");
            dm.choice = Some(y);
            dm.ts = vec![P(A)];
            activate(g, x, &mut dm);
            assert_eq!(draw_count(g), 1);
            finish(g, &mut dm);
            assert_eq!(draw_count(g), 0);
            assert_eq!(g.stack.len(), 1);
            assert!(!g.stack[0].is_ability);
            assert!(g.exile.is_empty());
        }
        66894 => {
            let h = add(g, &c.def, A, GY);
            let y = add(g, &body(1, 1), A, GY);
            fund(g, "4bb");
            let a = offered(g, h).unwrap();
            act(g, A, a, &mut dm).unwrap();
            add(g, &body(1, 1), A, GY);
            add(g, &body(1, 1), A, GY);
            resolve(g);
            g.move_object_by_effect(y, Exile).unwrap();
            assert_eq!(tokens(g).len(), 3);
            assert!(tokens(g).iter().all(|&id| g.is_tapped(id)));
        }
        66901 => {
            for counter in [false, true] {
                let g = &mut game();
                let x = put(g, c);
                fill(g, 5);
                let y = permanent(
                    g,
                    if counter {
                        "Arcbound Worker"
                    } else {
                        "Wall of Omens"
                    },
                    A,
                );
                program(g, x, true, 0, vec![O(y)]);
                resolve(g);
                let t = tokens(g)[0];
                if counter {
                    assert_eq!(g.counter_count(t, PLUS), 1);
                } else {
                    trigger(g, t, 1);
                    resolve(g);
                    assert_eq!(draw_count(g), 1);
                }
            }
        }
        66910 => {
            let x = put(g, c);
            let y = add(g, &body(2, 2), A, BF);
            let h = add(g, &real("Bloodbraid Elf"), A, Hand);
            let z = add(g, &real("Sol Ring"), A, Library);
            fund(g, "2rg");
            let a = offered(g, h).unwrap();
            dm.ts = vec![O(y)];
            act(g, A, a, &mut dm).unwrap();
            let t = g
                .stack
                .iter()
                .find(|e| e.is_ability && e.object_id == x)
                .unwrap();
            assert_eq!(t.targets, vec![O(y)]);
            assert_eq!(g.stack.len(), 3);
            assert_eq!(g.player(A).unwrap().library.last().copied(), Some(z));
            assert!(g.exile.is_empty());
        }
        66938 => {
            for yes_x in [false, true] {
                let g = &mut game();
                let x = put(g, c);
                let y = permanent(
                    g,
                    if yes_x {
                        "Walking Ballista"
                    } else {
                        "Hill Giant"
                    },
                    A,
                );
                g.add_counters(y, PLUS, 1).unwrap();
                for _ in 0..3 {
                    permanent(g, "Forest", A);
                }
                let h = add(g, &real("Clone"), A, Hand);
                let k = g.object(h).unwrap().stable_id;
                struct Choose(ObjectId, ObjectId);
                impl DecisionMaker for Choose {
                    fn decide_options(
                        &mut self,
                        g: &GameState,
                        c: &SelectOptionsContext,
                    ) -> Vec<usize> {
                        if let Some(o) = c
                            .options
                            .iter()
                            .find(|o| o.legal && o.object_id == Some(self.1))
                        {
                            vec![o.index]
                        } else {
                            First.decide_options(g, c)
                        }
                    }
                    fn decide_objects(
                        &mut self,
                        g: &GameState,
                        c: &SelectObjectsContext,
                    ) -> Vec<ObjectId> {
                        for id in [self.0, self.1] {
                            if c.candidates.iter().any(|x| x.legal && x.id == id) {
                                return vec![id];
                            }
                        }
                        First.decide_objects(g, c)
                    }
                    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
                        c.can_accept
                    }
                }
                program(g, x, false, 0, vec![]);
                finish(g, &mut Choose(h, y));
                let t = g.find_object_by_stable_id(k).unwrap();
                assert!(g.battlefield.contains(&t));
                assert_eq!(g.current_name(t), g.current_name(y));
                assert_eq!(g.counter_count(t, PLUS), if yes_x { 3 } else { 0 });
            }
        }
        66952 => {
            let mut result = vec![];
            for last in [false, true] {
                let g = &mut game();
                let x = put(g, c);
                permanent(g, "Furnace of Rath", A);
                next(g, x, 2, vec![]);
                stage(g, &real("Lightning Bolt"), A, vec![P(B)]);
                dm.last = last;
                finish(g, &mut dm);
                assert!(dm.who.contains(&B));
                result.push(g.player(B).unwrap().life);
            }
            result.sort();
            assert_eq!(result, vec![10, 12]);
        }
        66957 => {
            let x = put(g, c);
            let y = permanent(g, "Dryad Arbor", B);
            assert!(g.object_has_card_type(y, Land));
            let q = attack(g, &[x]);
            dm.ts = vec![O(y)];
            stack(g, q, x, 1, &mut dm);
            resolve(g);
            assert_eq!(g.current_name(y), g.current_name(x));
            assert!(!g.current_has_subtype(y, Subtype::Island));
        }
        66961 | 66962 => {
            let x = if c.id == 66961 {
                let z = add(g, &c.def, B, BF);
                let h = stage(g, &real("Clone"), A, vec![]);
                let k = g.object(h).unwrap().stable_id;
                dm.choice = Some(z);
                finish(g, &mut dm);
                let x = g.find_object_by_stable_id(k).unwrap();
                assert_eq!(g.current_name(x), g.current_name(z));
                x
            } else {
                let x = add(g, &c.def, B, BF);
                change(g, x, Modification::ChangeController(A));
                x
            };
            let k = g.object(x).unwrap().stable_id;
            combat(g, x, &mut First);
            resolve(g);
            let z = g.find_object_by_stable_id(k).unwrap();
            assert!(g.exile.contains(&z) && g.is_foretold(z));
            ironsmith::turn::execute_cleanup_step(g);
            g.next_turn();
            g.combat = None;
            g.turn.phase = Phase::FirstMain;
            g.turn.step = None;
            for p in [A, B] {
                g.turn.active_player = p;
                g.turn.priority_player = Some(p);
                g.player_mut(p).unwrap().mana_pool.green = 6;
                assert_eq!(legal(g, z, p).is_some(), c.id == 66962 && p == B);
            }
        }
        66977 | 66979 => {
            let s = enter(g, &c.def, A);
            trigger(g, s, 1);
            resolve(g);
            let d = real(if c.id == 66977 {
                "Earthquake"
            } else {
                "Divination"
            });
            let z = add(g, &d, A, GY);
            let q = attack(g, &[s]);
            stack(g, q, s, 1, &mut dm);
            finish(g, &mut dm);
            target(g, s, z);
            resolve(g);
            g.combat = None;
            g.turn.phase = Phase::NextMain;
            g.turn.step = None;
            for p in [A, B] {
                g.player_mut(p).unwrap().mana_pool = Default::default();
            }
            fund(g, "2rg");
            if c.id == 66979 {
                permanent(g, "Thalia, Guardian of Thraben", A);
                assert!(offered(g, z).is_none());
                fund(g, "1");
            }
            let a = offered(g, z).unwrap();
            act(g, A, a, &mut dm).unwrap();
            assert_eq!(g.player(A).unwrap().mana_pool.total(), 0);
            assert_eq!(g.stack[0].x_value.unwrap_or(0), 0);
            let id = g.stack[0].object_id;
            assert_eq!(
                ironsmith::UnifiedObjectSnapshot::from_object(g.object(id).unwrap(), g)
                    .mana_value(),
                d.card.mana_value()
            );
        }
        67008 | 67010 | 67011 => {
            for p in [A, B] {
                if c.id != 67010 {
                    for _ in 0..5 {
                        add(g, &body(1, 1), p, Library);
                    }
                }
                add(g, &body(1, 1), p, Hand);
                add(g, &body(1, 1), p, BF);
            }
            let t = g.create_token_object_from_definition(&body(2, 2), A, BF);
            change(g, t, Modification::ChangeController(B));
            stage(g, &c.def, A, vec![]);
            resolve(g);
            sba(g);
            if c.id == 67010 {
                assert!(g.player(A).unwrap().has_lost);
                assert!(!g.player(B).unwrap().has_lost);
            } else {
                assert_eq!(draw_count(g), 3);
                assert_eq!(g.player(B).unwrap().hand.len(), 2);
                assert_eq!(g.player(A).unwrap().library.len(), 4);
                assert!(
                    g.player(A)
                        .unwrap()
                        .hand
                        .iter()
                        .all(|&id| g.object(id).unwrap().kind != ObjectKind::Token)
                );
            }
        }
        67009 => {
            for p in [A, B] {
                add(g, &real("Forest"), p, Hand);
            }
            struct Lands(Vec<PlayerId>);
            impl DecisionMaker for Lands {
                fn decide_objects(
                    &mut self,
                    g: &GameState,
                    c: &SelectObjectsContext,
                ) -> Vec<ObjectId> {
                    assert!(g.battlefield.is_empty());
                    self.0.push(c.player);
                    c.candidates
                        .iter()
                        .filter(|v| v.legal)
                        .map(|v| v.id)
                        .collect()
                }
                fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
                    c.can_accept
                }
            }
            let mut d = Lands(vec![]);
            stage(g, &c.def, A, vec![]);
            finish(g, &mut d);
            assert_eq!(d.0, vec![A, B]);
            assert_eq!(g.battlefield.len(), 2);
        }
        67024 => {
            let x = put(g, c);
            let y = walker(g);
            for p in [A, B] {
                add(g, &body(1, 1), p, Hand);
            }
            let q = walk(g, x, y);
            stack(g, q, x, 1, &mut dm);
            resolve(g);
            assert_eq!(draw_count(g), 1);
            assert_eq!(g.player(B).unwrap().hand.len(), 0);
        }
        67036..=67038 => {
            let x = put(g, c);
            let d = real(match c.id {
                67036 => "Earthquake",
                67037 => "Sol Ring",
                _ => "Goblin Grenade",
            });
            let z = add(g, &d, A, Library);
            let k = g.object(z).unwrap().stable_id;
            let y = add(g, &body(1, 1), A, Hand);
            combat(g, x, &mut dm);
            dm.yes = c.id != 67037;
            dm.choice = dm.yes.then_some(y);
            finish(g, &mut dm);
            let t = g.find_object_by_stable_id(k).unwrap();
            if c.id == 67036 {
                assert_eq!(g.object(t).unwrap().zone, Stack);
                assert_eq!(g.stack.last().unwrap().x_value.unwrap_or(0), 0);
                assert_eq!(draw_count(g), 0);
            } else {
                assert_eq!(g.object(t).unwrap().zone, Exile);
                assert_eq!(draw_count(g), 1);
            }
        }
        67040 => {
            let x = put(g, c);
            let y = enter(g, &real("Isamaru, Hound of Konda"), A);
            trigger(g, x, 1);
            finish(g, &mut dm);
            cleanup(g);
            assert!(g.current_has_subtype(x, Subtype::Equipment));
            fund(g, "3");
            dm.ts = vec![O(y)];
            activate(g, x, &mut dm);
            resolve(g);
            assert_eq!(g.current_power(y), Some(5));
        }
        _ => unreachable!(),
    }
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "early" => early(c),
        "middle" => middle(c),
        "pools" => pools(c),
        "late" => late(c),
        _ => unreachable!(),
    }
}
