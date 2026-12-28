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
    ObjectKind, StaticAbility, Until,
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
        StackEntry::ability(s, A, effects)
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
fn blocked(g: &GameState, x: ObjectId, b: ObjectId) -> bool {
    ironsmith::can_block(g.object(x).unwrap(), g.object(b).unwrap(), g)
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
fn blitz(c: &Case) {
    let g = &mut game();
    fill(g, 4);
    let h = add(g, &c.def, A, GY);
    let k = g.object(h).unwrap().stable_id;
    fund(g, "bbbb");
    g.turn.phase = Phase::Combat;
    g.turn.step = Some(Step::DeclareAttackers);
    assert!(offered(g, h).is_none());
    g.turn.phase = Phase::FirstMain;
    g.turn.step = None;
    let a = offered(g, h).expect("blitz from graveyard");
    act(g, A, a, &mut First).unwrap();
    assert_eq!(g.player(A).unwrap().life, 18);
    let x = g.find_object_by_stable_id(k).unwrap();
    assert_eq!(g.object(x).unwrap().zone, Stack);
    if c.id == 65972 {
        stage(g, &real("Counterspell"), B, vec![O(x)]);
        resolve(g);
        assert!(g.stack.is_empty());
        assert_eq!(
            g.object(g.find_object_by_stable_id(k).unwrap())
                .unwrap()
                .zone,
            GY
        );
        return;
    }
    resolve(g);
    let x = g.find_object_by_stable_id(k).unwrap();
    assert!(g.current_has_static_ability_id(x, K::Haste));
    match c.id {
        65971 => {
            let d = real("Clone");
            let z = stage(g, &d, A, vec![]);
            let key = g.object(z).unwrap().stable_id;
            finish(
                g,
                &mut Pick {
                    yes: true,
                    choice: Some(x),
                    ..Default::default()
                },
            );
            let y = g.find_object_by_stable_id(key).unwrap();
            assert_eq!(g.current_power(y), Some(3));
            assert!(!g.current_has_static_ability_id(y, K::Haste));
            let mut q = step(g, Step::End);
            assert_eq!(q.entries.len(), 1);
            put_triggers_on_stack_with_dm(g, &mut q, &mut First).unwrap();
            resolve(g);
            assert!(g.battlefield.contains(&y) && !g.battlefield.contains(&x));
            let _ = pend(g);
            g.move_object_by_effect(y, GY).unwrap();
            trigger(g, y, 0);
        }
        65973 => {
            let mut q = step(g, Step::End);
            assert_eq!(q.entries.len(), 1);
            put_triggers_on_stack_with_dm(g, &mut q, &mut First).unwrap();
            let y = g.move_object_by_effect(x, Hand).unwrap();
            resolve(g);
            assert!(g.player(A).unwrap().hand.contains(&y));
        }
        65974 => {
            stage(g, &real("Murder"), B, vec![O(x)]);
            resolve(g);
            trigger(g, x, 1);
            resolve(g);
            assert_eq!(draw_count(g), 1);
        }
        65975 => {
            g.turn.phase = Phase::Combat;
            g.turn.step = Some(Step::DeclareAttackers);
            assert!(super::myriad::attacks(g, &[(x, B)]) && super::myriad::attacks(g, &[]));
        }
        _ => unreachable!(),
    }
}
fn early(c: &Case) {
    let g = &mut game();
    let mut dm = Pick {
        yes: true,
        ..Default::default()
    };
    match c.id {
        65844 => {
            add(g, &body(2, 2), A, GY);
            let s = add(g, &c.def, A, Stack);
            let k = g.object(s).unwrap().stable_id;
            g.push_to_stack(StackEntry::new(s, A).with_chosen_modes(Some(vec![0])));
            resolve(g);
            assert_eq!(g.player(A).unwrap().library.len(), 1);
            assert_eq!(
                g.object(g.find_object_by_stable_id(k).unwrap())
                    .unwrap()
                    .zone,
                GY
            );
        }
        65846 => {
            for last in [false, true] {
                let g = &mut game();
                for _ in 0..4 {
                    add(g, &body(1, 1), B, Library);
                }
                let t = add(g, &body(2, 2), B, BF);
                let k = g.object(t).unwrap().stable_id;
                change(g, t, Modification::ChangeController(A));
                assert_eq!(g.current_controller(t), Some(A));
                stage(g, &c.def, A, vec![O(t)]);
                let mut choice = Pick {
                    last,
                    yes: !last,
                    ..Default::default()
                };
                finish(g, &mut choice);
                assert!(choice.who.contains(&B));
                let lib = &g.player(B).unwrap().library;
                assert_eq!(
                    lib[if last { 0 } else { 3 }],
                    g.find_object_by_stable_id(k).unwrap()
                );
            }
        }
        65870 | 66378 => {
            let x = if c.id == 66378 {
                put(g, c)
            } else {
                add(g, &body(2, 2), A, BF)
            };
            let b = add(g, &body(2, 2), B, BF);
            let y = permanent(g, "Soltari Priest", B);
            assert!(blocked(g, x, b) && !blocked(g, x, y));
            if c.id == 66378 {
                add(g, &body(1, 1), A, Hand);
                activate(g, x, &mut First);
                resolve(g);
            } else {
                for _ in 0..2 {
                    stage(g, &c.def, A, vec![O(x)]);
                    resolve(g);
                    assert!(!blocked(g, x, b) && blocked(g, x, y));
                }
            }
            assert!(!blocked(g, x, b) && blocked(g, x, y));
        }
        65946 => {
            let s = add(g, &c.def, A, Hand);
            let x = add(g, &body(2, 2), A, BF);
            let req = |g: &GameState| {
                ironsmith::game_loop::extract_target_requirements_from_program_with_modes(
                    g,
                    c.def.spell_effect.as_ref().unwrap(),
                    A,
                    Some(s),
                    Some(&[0]),
                )
            };
            let y = add(g, &body(2, 2), B, BF);
            let r = req(g);
            assert_eq!(r.len(), 2, "first mode must require both targets");
            assert_eq!(r[0].legal_targets, vec![O(x)]);
            assert_eq!(r[1].legal_targets, vec![O(y)]);
            assert!(r.iter().all(|a| a.min_targets == 1));
            g.move_object_by_effect(x, GY).unwrap();
            assert!(!req(g).iter().any(|a| a.legal_targets.contains(&O(x))));
            g.move_object_by_effect(y, GY).unwrap();
            assert!(req(g).iter().all(|a| a.legal_targets.is_empty()));
        }
        65984 => {
            let x = put(g, c);
            let y = permanent(g, "Runeclaw Bear", A);
            g.remove_summoning_sickness(x);
            let a = action(g, x, 1).unwrap();
            act(g, A, a, &mut First).unwrap();
            resolve(g);
            assert_eq!((g.counter_count(x, PLUS), g.counter_count(y, PLUS)), (1, 0));
        }
        66007 => {
            let x = put(g, c);
            let z = add(g, &body(1, 1), B, GY);
            dm.ts = vec![O(z)];
            combat(g, x, &mut dm);
            assert_eq!(g.stack.last().unwrap().targets, vec![O(z)]);
            fund(g, "bbb");
            finish(g, &mut dm);
            assert!(g.player(B).unwrap().graveyard.is_empty());
            assert_eq!(g.battlefield.len(), 2);
        }
        66013 => {
            let x = put(g, c);
            for i in 0..2 {
                program(g, x, true, i, vec![]);
                resolve(g);
                cleanup(g);
                assert_eq!(g.current_power(x), Some(4 + i as i32));
                assert!(g.current_has_static_ability_id(x, K::Vigilance));
            }
        }
        66023 => {
            fill(g, 3);
            let x = put(g, c);
            let y = add(g, &real("Murder"), B, Hand);
            g.turn.priority_player = Some(B);
            g.player_mut(B).unwrap().mana_pool.black = 3;
            let a = ironsmith::compute_legal_actions(g, B)
                .unwrap()
                .into_iter()
                .find(|a| matches!(a,LegalAction::CastSpell{spell_id,..}if *spell_id==y))
                .unwrap();
            dm.ts = vec![O(x)];
            act(g, B, a, &mut dm).unwrap();
            assert_eq!(g.stack.len(), 2);
            let spell = g.stack[0].object_id;
            stage(g, &real("Counterspell"), A, vec![O(spell)]);
            resolve(g);
            assert_eq!(g.stack.len(), 1);
            finish(g, &mut dm);
            assert_eq!(draw_count(g), 1);
            assert!(g.battlefield.contains(&x));
        }
        66026 => {
            let x = put(g, c);
            stage(g, &real("Shivan Meteor"), B, vec![O(x)]);
            resolve(g);
            sba(g);
            assert!(!g.battlefield.contains(&x));
            trigger(g, x, 1);
            resolve(g);
            assert_eq!(g.player(B).unwrap().life, 7);
        }
        66027 => {
            let x = permanent(g, "Forest", A);
            let y = permanent(g, "Island", B);
            let s = enter(g, &c.def, A);
            let q = pend(g);
            dm.ts = vec![O(x), O(y)];
            stack(g, q, s, 1, &mut dm);
            finish(g, &mut dm);
            assert_eq!(tokens(g).len(), 2);
            for p in [A, B] {
                assert!(
                    tokens(g)
                        .iter()
                        .any(|&id| g.current_controller(id) == Some(p))
                );
            }
        }
        66050 => {
            for full in [true, false] {
                let g = &mut game();
                let s = add(g, &c.faces[1], A, BF);
                if full {
                    add(g, &body(1, 1), B, BF);
                    add(g, &body(1, 1), B, Hand);
                }
                program(g, s, true, 0, vec![P(B)]);
                finish(g, &mut Pick::default());
                assert_eq!(g.player(B).unwrap().life, 17);
                assert_eq!(g.player(B).unwrap().hand.len(), usize::from(full));
                assert_eq!(g.battlefield.len(), 1 + usize::from(full));
            }
        }
        66079 => {
            let b = add(g, &body(5, 5), A, BF);
            let h = add(g, &real("Runeclaw Bear"), A, Hand);
            dm.choice = Some(h);
            stage(g, &c.def, A, vec![]);
            finish(g, &mut dm);
            let x = *g.battlefield.iter().find(|&&i| i != b).unwrap();
            g.move_object_by_effect(x, Exile).unwrap();
            trigger(g, x, 1);
            resolve(g);
            assert_eq!(g.damage_on(b), 2);
        }
        66080 => {
            for p in [A, B] {
                for _ in 0..3 {
                    add(g, &body(1, 1), p, BF);
                }
            }
            stage(g, &c.def, A, vec![]);
            finish(g, &mut dm);
            for p in [A, B] {
                assert!(dm.who.contains(&p));
                assert_eq!(g.player(p).unwrap().library.len(), 3);
            }
        }
        _ => unreachable!(),
    }
}
fn middle(c: &Case) {
    let g = &mut game();
    let mut dm = Pick {
        yes: true,
        num: 1,
        ..Default::default()
    };
    match c.id {
        66102..=66104 => {
            let s = add(g, &c.faces[1], A, BF);
            let d = if c.id == 66104 {
                real("Omen of the Sea")
            } else {
                real("Glorious Anthem")
            };
            let z = if c.id == 66102 {
                g.create_token_object_from_definition(&d, A, BF)
            } else {
                add(g, &d, A, BF)
            };
            let x = if c.id == 66103 {
                let id = stage(g, &real("Copy Enchantment"), A, vec![]);
                let k = g.object(id).unwrap().stable_id;
                dm.choice = Some(z);
                finish(g, &mut dm);
                let x = g.find_object_by_stable_id(k).unwrap();
                assert_eq!(g.current_name(x), g.current_name(z));
                x
            } else {
                z
            };
            change(g, x, Modification::AddCardTypes(vec![Artifact]));
            program(g, s, false, 0, vec![O(x)]);
            resolve(g);
            let t = tokens(g).into_iter().find(|&id| id != x).unwrap();
            assert_eq!(g.current_name(t), g.current_name(z));
            assert!(!g.object_has_card_type(t, Artifact));
            if c.id == 66104 {
                fill(g, 5);
                trigger(g, t, 1);
                resolve(g);
                assert_eq!(draw_count(g), 1);
            }
        }
        66150 => {
            let x = put(g, c);
            let n = g.current_power(x).unwrap();
            for (i, count) in [(1, 3), (2, 1)] {
                g.push_to_stack(StackEntry::ability(
                    x,
                    A,
                    vec![ironsmith::Effect::energy_counters(count)],
                ));
                resolve(g);
                assert_eq!(
                    g.player(A).unwrap().energy_counters,
                    if i == 1 { 3 } else { 4 }
                );
                trigger(g, x, 1);
                resolve(g);
                assert_eq!(g.current_power(x), Some(n + 2 * i));
            }
        }
        66188 | 66194 | 66196 | 66229 | 66232 => {
            let x = put(g, c);
            let test = c.id >= 66229;
            let tow = matches!(c.id, 66194 | 66196);
            let y = if tow {
                add(g, &real("Myr Retriever"), A, GY)
            } else {
                add(g, &body(2, 2), if test { A } else { B }, BF)
            };
            let k = g.object(y).unwrap().stable_id;
            let q = if test {
                g.add_counters(x, PLUS, 2).unwrap();
                fund(g, "u");
                g.turn.phase = Phase::Combat;
                g.turn.step = Some(Step::BeginCombat);
                let mut q = TriggerQueue::new();
                ironsmith::generate_and_queue_step_triggers(g, &mut q);
                q
            } else {
                if tow {
                    fund(g, "bbbb")
                } else {
                    dm.choice = Some(add(g, &body(1, 1), A, BF));
                }
                attack(g, &[x])
            };
            stack(g, q, x, 1, &mut First);
            assert!(g.stack.last().unwrap().targets.is_empty());
            finish(g, &mut dm);
            target(g, x, y);
            resolve(g);
            if tow {
                let t = g.find_object_by_stable_id(k).unwrap();
                assert!(g.battlefield.contains(&t) && g.current_has_subtype(t, Subtype::Phyrexian));
                cleanup(g);
                assert!(g.current_has_subtype(t, Subtype::Phyrexian));
                if c.id == 66194 {
                    change(g, t, Modification::RemoveCardTypes(vec![Creature]));
                    assert!(!g.current_has_subtype(t, Subtype::Phyrexian));
                    change(g, t, Modification::AddCardTypes(vec![Creature]));
                    assert!(g.current_has_subtype(t, Subtype::Phyrexian));
                }
            } else if test {
                assert_eq!((g.counter_count(x, PLUS), g.counter_count(y, PLUS)), (1, 1));
            } else {
                assert!(!g.battlefield.contains(&y));
            }
        }
        66206 => {
            for gone in [false, true] {
                let g = &mut game();
                let x = put(g, c);
                let y = add(g, &body(1, 1), A, BF);
                let q = attack(g, &[x, y]);
                stack(g, q, x, 1, &mut First);
                if gone {
                    g.move_object_by_effect(x, GY).unwrap();
                }
                resolve(g);
                assert_eq!(g.player(A).unwrap().mana_pool.red, if gone { 1 } else { 2 });
            }
        }
        66233 | 66234 => {
            let x = put(g, c);
            if c.id == 66233 {
                let mut q = TriggerQueue::new();
                for e in ironsmith::triggers::check_state_triggers(g, &[]).0 {
                    q.add(e);
                }
                stack(g, q, x, 1, &mut First);
                permanent(g, "Glorious Anthem", A);
            } else {
                let y = permanent(g, "Glorious Anthem", A);
                stage(g, &real("Flicker of Fate"), A, vec![O(y)]);
                resolve(g);
                assert_eq!(g.battlefield.len(), 2);
                trigger(g, x, 1);
            }
            resolve(g);
            assert!(!g.battlefield.contains(&x));
        }
        66239..=66241 => {
            let x = put(g, c);
            permanent(g, "Glorious Anthem", A);
            g.add_counters(x, PLUS, 4).unwrap();
            dm.num = 4;
            program(g, x, false, 0, vec![]);
            finish(g, &mut dm);
            assert_eq!(tokens(g).len(), 4);
            assert_eq!(g.counter_count(x, PLUS), 0);
            if c.id == 66240 {
                g.move_object_by_effect(x, GY).unwrap();
                sba(g);
                assert_eq!(tokens(g).len(), 4);
            } else if c.id == 66241 {
                let y = put(g, c);
                g.add_counters(y, PLUS, 3).unwrap();
                program(g, y, false, 1, vec![]);
                finish(g, &mut dm);
                assert_eq!(tokens(g).len(), 4);
                assert_eq!(g.counter_count(y, PLUS), 3);
            }
        }
        66244 | 66245 => {
            let x = put(g, c);
            let spell = add(g, &real("Holy Strength"), A, Stack);
            g.refresh_continuous_state().unwrap();
            assert!(!g.can_target_object_from_source(x, spell));
            let a = permanent(g, "Crown of Flames", A);
            assert!(g.can_target_object_from_source(x, a));
            assert!(g.attach_object_to_target(a, AttachmentTarget::Object(x)));
            sba(g);
            assert!(g.battlefield.contains(&a));
        }
        66246 => {
            for eq in [false, true] {
                let g = &mut game();
                let x = put(g, c);
                let y = permanent(g, "Bonesplitter", A);
                if eq {
                    assert!(g.attach_object_to_target(y, AttachmentTarget::Object(x)));
                }
                let q = attack(g, &[x]);
                dm.ts = vec![P(B)];
                stack(g, q, x, usize::from(eq), &mut dm);
                if eq {
                    g.move_object_by_effect(y, GY).unwrap();
                    resolve(g);
                    assert_eq!(g.player(B).unwrap().life, 20);
                }
            }
        }
        66247 => {
            let mut all = vec![];
            for (p, n) in [(A, 1), (B, 0), (B, 1), (B, 2)] {
                let t = add(g, &body(1, 1), p, BF);
                if n > 0 {
                    g.add_counters(t, CounterType::Prey, n).unwrap();
                }
                all.push((t, p == A || n == 0));
            }
            let x = enter(g, &c.def, A);
            trigger(g, x, 1);
            resolve(g);
            for (x, live) in all {
                assert_eq!(g.battlefield.contains(&x), live);
            }
        }
        66252 => {
            let defs =
                subject(&json!({"route":"treasure-map","faces":["Treasure Map","Treasure Cove"]}));
            for d in &defs {
                g.register_linked_face_definition(d);
            }
            let t = add(g, &defs[0], A, BF);
            let s = enter(g, &c.faces[1], A);
            target(g, s, t);
            resolve(g);
            assert_eq!(g.object(t).unwrap().name.to_string(), "Treasure Cove");
            assert_eq!(tokens(g).len(), 2);
        }
        _ => unreachable!(),
    }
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
fn late(c: &Case) {
    let g = &mut game();
    let mut dm = Pick {
        yes: true,
        ..Default::default()
    };
    match c.id {
        66258 | 66262 => {
            let g = &mut three();
            let x = put(g, c);
            let y = permanent(g, "Purphoros, God of the Forge", B);
            let z = add(
                g,
                &real("Isamaru, Hound of Konda"),
                PlayerId(2),
                Zone::Command,
            );
            g.set_as_commander(y, B);
            g.set_as_commander(z, PlayerId(2));
            let k = g.object(z).unwrap().stable_id;
            program(g, x, true, 2, vec![]);
            resolve(g);
            let z = g.find_object_by_stable_id(k).unwrap();
            assert!(g.battlefield.contains(&z));
            for id in [y, z] {
                assert_eq!(g.current_controller(id), Some(A));
            }
            if c.id == 66258 {
                trigger(g, y, 1);
                resolve(g);
                assert_eq!(g.player(B).unwrap().life, 18);
            } else {
                g.leave_game(A).unwrap();
                assert_eq!(g.current_controller(y), Some(B));
                let z = g.find_object_by_stable_id(k).unwrap();
                assert_eq!(g.object(z).unwrap().zone, Exile);
            }
        }
        66260 => {
            fill(g, 4);
            let x = put(g, c);
            g.add_counters(x, CounterType::Loyalty, 4).unwrap();
            let a = action(g, x, 1).unwrap();
            act(g, A, a, &mut First).unwrap();
            assert!(g.stack.last().unwrap().targets.is_empty());
            let y = add(g, &body(1, 1), A, BF);
            dm.choice = Some(y);
            finish(g, &mut dm);
            assert!(!g.battlefield.contains(&y));
            assert_eq!(draw_count(g), 2);
        }
        66274 | 66276 | 66277 => {
            let g = &mut three();
            let other = PlayerId(2);
            let x = put(g, c);
            let y = permanent(g, "Wyrm's Crossing Patrol", A);
            g.remove_summoning_sickness(y);
            program(g, x, true, 1, vec![]);
            finish(g, &mut dm);
            g.turn.phase = Phase::Combat;
            g.turn.step = Some(Step::DeclareAttackers);
            g.mark_combat_phase_started();
            g.refresh_continuous_state().unwrap();
            g.update_cant_effects();
            let legal = |g: &GameState, p| super::myriad::attacks(g, &[(y, p)]);
            assert_ne!(legal(g, B), legal(g, other));
            let (def, off) = if legal(g, B) { (B, other) } else { (other, B) };
            match c.id {
                66274 => {
                    let z = put(g, c);
                    program(g, z, true, 1, vec![]);
                    dm.last = true;
                    finish(g, &mut dm);
                    g.update_cant_effects();
                    assert!(!legal(g, B) && !legal(g, other));
                }
                66276 => {
                    stage(g, &real("Lightning Bolt"), A, vec![P(off)]);
                    resolve(g);
                    assert_eq!(g.player(off).unwrap().life, 17);
                }
                _ => {
                    let mut state = CombatState::default();
                    let mut q = TriggerQueue::new();
                    apply_attacker_declarations(
                        g,
                        &mut state,
                        &mut q,
                        &[AttackerDeclaration {
                            creature: y,
                            target: AttackTarget::Player(def),
                        }],
                    )
                    .unwrap();
                    g.combat = Some(state);
                    stack(g, q, y, 1, &mut dm);
                    finish(g, &mut dm);
                    assert!(
                        g.combat
                            .as_ref()
                            .unwrap()
                            .attackers
                            .iter()
                            .any(|a| a.target == AttackTarget::Player(off))
                    );
                }
            }
        }
        66290 | 66291 => {
            let s = add(g, &c.def, B, BF);
            let x = add(g, &body(2, 2), A, BF);
            let survive = c.id == 66291;
            change(
                g,
                x,
                Modification::AddAbility(if survive {
                    StaticAbility::indestructible()
                } else {
                    StaticAbility::hexproof()
                }),
            );
            attack(g, &[x]);
            let q = hit(g);
            stack(g, q, s, 1, &mut dm);
            assert!(g.stack.last().unwrap().targets.is_empty());
            resolve(g);
            assert_eq!(g.battlefield.contains(&x), survive);
            assert_eq!(tokens(g).len(), 1);
            assert!(g.current_has_subtype(tokens(g)[0], Subtype::Spirit));
        }
        66305 => {
            let x = put(g, c);
            let n = g.counter_count(x, CounterType::Loyalty);
            if n < 2 {
                g.add_counters(x, CounterType::Loyalty, 2).unwrap();
            }
            let n = g.counter_count(x, CounterType::Loyalty);
            let a = action(g, x, 1).unwrap();
            dm.num = 100;
            act(g, A, a, &mut dm).unwrap();
            assert_eq!(g.stack.last().unwrap().x_value, Some(n));
            assert_eq!(g.counter_count(x, CounterType::Loyalty), 0);
            let y = add(g, &real("Sol Ring"), A, Library);
            dm.choice = Some(y);
            finish(g, &mut dm);
            assert!(g.player(A).unwrap().library.is_empty());
            assert!(
                g.battlefield
                    .iter()
                    .any(|&id| g.object_has_card_type(id, Artifact))
            );
        }
        66324 => {
            let x = put(g, c);
            let y = add(g, &body(1, 1), B, BF);
            let a = add(g, &body(2, 2), A, BF);
            assert!(blocked(g, a, y));
            fund(g, "uuuuuu");
            activate(g, x, &mut First);
            resolve(g);
            let b = add(g, &body(2, 2), A, BF);
            g.refresh_continuous_state().unwrap();
            g.update_cant_effects();
            assert!(!blocked(g, a, y) && !blocked(g, b, y));
        }
        66358 => {
            let s = put(g, c);
            let y = permanent(g, "Sol Ring", B);
            let z = add(g, &body(1, 1), B, BF);
            let u = permanent(g, "Forest", B);
            program(g, s, true, 2, vec![P(B)]);
            resolve(g);
            g.move_object_by_effect(s, GY).unwrap();
            cleanup(g);
            assert_eq!(g.current_controller(y), Some(A));
            assert_eq!(g.current_controller(z), Some(A));
            assert_eq!(g.current_controller(u), Some(B));
        }
        66369 => {
            let x = put(g, c);
            for _ in 0..6 {
                add(g, &body(1, 1), B, Library);
            }
            let before = g.player(B).unwrap().library.to_vec();
            let mut after = before.clone();
            after.reverse();
            g.queue_transcript_library_shuffle_order(B, before, after.clone());
            combat(g, x, &mut dm);
            finish(g, &mut dm);
            assert_eq!(g.player(B).unwrap().library.to_vec(), after);
        }
        66374 => {
            let x = put(g, c);
            let y = add(g, &body(1, 1), B, BF);
            g.tap(y);
            dm.ts = vec![O(y)];
            combat(g, x, &mut dm);
            assert_eq!(g.stack.last().unwrap().targets, vec![O(y)]);
            resolve(g);
            g.turn.active_player = B;
            g.turn.phase = Phase::Beginning;
            g.turn.step = Some(Step::Untap);
            ironsmith::turn::execute_untap_step(g);
            assert!(g.is_tapped(y));
        }
        _ => unreachable!(),
    }
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "early" => early(c),
        "blitz" => blitz(c),
        "middle" => middle(c),
        "late" => late(c),
        _ => unreachable!(),
    }
}
