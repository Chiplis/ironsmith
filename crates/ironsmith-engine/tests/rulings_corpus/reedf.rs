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
fn mana(g: &mut GameState, x: ObjectId, i: usize) {
    ironsmith::special_actions::perform_activate_mana_ability(g, A, x, i, &mut First).unwrap();
}
use ironsmith::{
    StaticAbility, decision::BlockerDeclaration, decisions::context::DistributeContext,
    game_loop::apply_multiplayer_blocker_declarations,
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
fn decks(g: &mut GameState, p: PlayerId, z: Zone, n: usize) {
    for _ in 0..n {
        add(g, &body(1, 1), p, z);
    }
}
fn prize(c: &Case) {
    for mode in 0..3 {
        let g = &mut game();
        let x = put(g, c);
        let (name, text) = if mode == 0 {
            (
                "Roller Coaster",
                "Visit — Creatures you control get +2/+0 until end of turn.",
            )
        } else {
            (
                "Pick-a-Beeble",
                "Visit — Roll a six-sided die. Put a number of luck counters on Pick-a-Beeble equal to the result and create a Treasure token. Then if there are six or more luck counters on Pick-a-Beeble, claim the prize!\nPrize — Create two Treasure tokens, then sacrifice Pick-a-Beeble and open an Attraction.",
            )
        };
        let mut d = ironsmith_compiler_runtime::compile_to_runtime_definition(
            name,
            &format!("Type: Artifact — Attraction\n{text}"),
            false,
        )
        .unwrap();
        d.card.attraction_lights = vec![2, 4, 6];
        g.enable_attractions(vec![(
            A,
            ironsmith::game_state::AttractionDeckFormat::Limited,
            vec![d; 3],
        )])
        .unwrap();
        next(g, x, 0, vec![]);
        trigger(g, x, 1);
        resolve(g);
        assert_eq!(g.counter_count(x, PLUS), 1);
        let t = bodyp(g, B);
        g.force_next_die_roll(6);
        let mut q = TriggerQueue::new();
        assert_eq!(
            ironsmith::game_loop::roll_to_visit_attractions(g, &mut q).unwrap(),
            Some(6)
        );
        all(g, q);
        g.force_next_die_roll(if mode == 2 { 6 } else { 1 });
        resolve(g);
        let mut q = pend(g);
        q.entries.retain(|e| e.source == x);
        assert_eq!(q.entries.len(), if mode == 2 { 2 } else { 0 });
        if mode == 2 {
            let mut dm = Pick {
                ts: vec![O(t)],
                ..yes()
            };
            put_triggers_on_stack_with_dm(g, &mut q, &mut dm).unwrap();
            resolve(g);
            resolve(g);
            assert!(!g.battlefield.contains(&t));
            assert_eq!(
                tokens(g)
                    .iter()
                    .filter(|&&id| g.current_has_subtype(id, Subtype::Treasure))
                    .count(),
                3
            );
        } else {
            assert!(g.battlefield.contains(&t));
        }
    }
}
fn type_body(g: &mut GameState, p: PlayerId, ty: Subtype) -> ObjectId {
    let mut d = body(2, 2);
    d.card.subtypes = vec![ty];
    add(g, &d, p, BF)
}
fn casts(g: &mut GameState, n: &str, cost: &str, dm: &mut impl DecisionMaker) {
    fund(g, cost);
    let h = add(g, &real(n), A, Hand);
    cast(g, h, dm)
}
fn opts(g: &mut GameState, x: ObjectId, n: usize, t: Target) {
    let a = action(g, x, n).unwrap();
    act(
        g,
        A,
        a,
        &mut Pick {
            ts: vec![t],
            ..yes()
        },
    )
    .unwrap();
}
fn first(c: &Case) {
    let g = &mut game();
    let mut dm = yes();
    match c.id {
        67865 => {
            let x = put(g, c);
            let y = type_body(g, A, Subtype::Dwarf);
            attack(g, &[x, y]);
            let q = hit(g);
            stack(g, q, x, 2, &mut dm);
            resolve(g);
            resolve(g);
            assert_eq!(tokens(g).len(), 4);
        }
        67892 => {
            for n in [1, 2] {
                let g = &mut game();
                for _ in 0..n {
                    put(g, c);
                }
                let x = type_body(g, A, Subtype::Sliver);
                let q = attack(g, &[x]);
                dm.ts = vec![P(B)];
                stack(g, q, x, n, &mut dm);
                for _ in 0..n {
                    resolve(g);
                }
                assert_eq!(g.player(B).unwrap().life, 20 - n as i32);
            }
        }
        67894 | 67895 => {
            let d = CardDefinitionBuilder::new(CardId::new(), "Walker")
                .card_types(vec![Planeswalker])
                .loyalty(3)
                .build();
            let y = add(g, &d, B, BF);
            let n = g.counter_count(y, CounterType::Loyalty);
            if n < 3 {
                g.add_counters(y, CounterType::Loyalty, 3 - n).unwrap();
            }
            let x = enter(g, &c.def, A);
            target(g, x, y);
            for _ in 0..2 {
                type_body(g, A, Subtype::Elf);
            }
            resolve(g);
            assert_eq!(g.counter_count(y, CounterType::Loyalty), 0);
            sba(g);
            assert!(!g.battlefield.contains(&y));
        }
        67907 => {
            let h = add(g, &c.def, A, Hand);
            let k = g.object(h).unwrap().stable_id;
            stage(g, &real("Show and Tell"), A, vec![]);
            dm.choice = Some(h);
            finish(g, &mut dm);
            let t = g.find_object_by_stable_id(k).unwrap();
            assert!(g.battlefield.contains(&t));
            trigger(g, t, 0);
        }
        67910 => {
            for pay in [false, true] {
                let g = &mut game();
                let z = permanent(g, "Sol Ring", B);
                let h = add(g, &c.def, A, Hand);
                let k = g.object(h).unwrap().stable_id;
                fund(g, "2grw");
                struct Kick(bool);
                impl DecisionMaker for Kick {
                    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
                        self.0 && c.can_accept
                    }
                    fn decide_options(
                        &mut self,
                        g: &GameState,
                        c: &SelectOptionsContext,
                    ) -> Vec<usize> {
                        if c.min == 0
                            && c.options
                                .iter()
                                .any(|o| o.description.to_lowercase().contains("kick"))
                        {
                            return c
                                .options
                                .iter()
                                .filter(|v| self.0 && v.legal)
                                .take(c.max)
                                .map(|v| v.index)
                                .collect();
                        }
                        First.decide_options(g, c)
                    }
                }
                cast(g, h, &mut Kick(pay));
                assert_eq!(
                    g.player(A).unwrap().mana_pool.total(),
                    if pay { 0 } else { 2 }
                );
                resolve(g);
                let t = g.find_object_by_stable_id(k).unwrap();
                trigger(g, t, if pay { 2 } else { 0 });
                assert!(g.battlefield.contains(&z));
            }
        }
        67925 => {
            let x = put(g, c);
            g.remove_summoning_sickness(x);
            decks(g, A, GY, 3);
            mana(g, x, 1);
            assert!(g.is_tapped(x));
            assert_eq!(g.exile.len(), 3);
            assert!(g.stack.is_empty());
            assert_eq!(g.player(A).unwrap().mana_pool.total(), 2);
        }
        67942 => {
            let s = put(g, c);
            let y = add(g, &real("Sol Ring"), B, Library);
            let k = g.object(y).unwrap().stable_id;
            fund(g, "1");
            dm.num = 1;
            dm.ts = vec![P(B)];
            activate(g, s, &mut dm);
            g.move_object_by_effect(s, GY).unwrap();
            resolve(g);
            let z = g.find_object_by_stable_id(k).unwrap();
            assert!(g.battlefield.contains(&z));
            assert_eq!(g.current_controller(z), Some(A));
        }
        67951 => {
            let x = put(g, c);
            fill(g, 8);
            g.add_counters(x, PLUS, 5).unwrap();
            g.move_object_by_effect(x, Exile).unwrap();
            trigger(g, x, 1);
            resolve(g);
            assert_eq!(draw_count(g), 5);
        }
        67952 | 67953 => {
            let x = put(g, c);
            let h = add(g, &body(1, 1), B, Library);
            let k = g.object(h).unwrap().stable_id;
            dm.ts = vec![P(B)];
            if c.id == 67952 {
                casts(g, "Ruin Processor", "7", &mut dm);
                assert_eq!(g.stack.len(), 3);
                if g.stack.last().unwrap().object_id != x {
                    g.stack.swap(1, 2);
                }
            } else {
                casts(g, "Ornithopter", "", &mut dm);
            }
            assert_eq!(g.stack.last().unwrap().object_id, x);
            resolve(g);
            let t = g.find_object_by_stable_id(k).unwrap();
            assert!(g.exile.contains(&t) && !g.is_face_down(t));
            if c.id == 67952 {
                dm.choice = Some(t);
                finish(g, &mut dm);
                assert_eq!(g.player(B).unwrap().graveyard.len(), 1);
                assert_eq!(g.player(A).unwrap().life, 25);
            }
        }
        67963 => {
            let y = add(g, &real("Shock"), B, Hand);
            let x = enter(g, &c.def, A);
            let q = pend(g);
            dm.ts = vec![P(B)];
            stack(g, q, x, 1, &mut dm);
            dm.choice = Some(y);
            finish(g, &mut dm);
            assert_eq!(g.exile.len(), 1);
            dm.choice = None;
            casts(g, "Lightning Bolt", "r", &mut dm);
            assert_eq!(g.stack.len(), 2);
            assert_eq!(g.stack[1].object_id, x);
            resolve(g);
            assert_eq!(g.player(A).unwrap().life, 18);
        }
        67970 | 67971 => {
            decks(g, B, Library, 6);
            for _ in 0..2 {
                stage(g, &real("Divination"), B, vec![]);
                resolve(g);
            }
            let x = enter(g, &c.def, A);
            assert_eq!(g.counter_count(x, PLUS), 4);
            trigger(g, x, 0);
        }
        67988 => {
            let x = add(g, &c.faces[1], A, BF);
            mana(g, x, 0);
            let h = add(g, &real("Isamaru, Hound of Konda"), A, Hand);
            cast(g, h, &mut First);
            assert_eq!(g.stack.len(), 2);
            assert_eq!(g.stack[1].object_id, x);
            finish(g, &mut dm);
            assert_eq!(tokens(g).len(), 1);
            assert_eq!(g.stack.len(), 1);
        }
        67996 => {
            for mode in 0..3 {
                let g = &mut game();
                let s = put(g, c);
                let x = bodyp(g, B);
                let z = bodyp(g, B);
                g.tap(x);
                program(g, s, false, 0, vec![]);
                if mode == 1 {
                    g.tap(s);
                }
                if mode == 2 {
                    g.move_object_by_effect(s, Exile).unwrap();
                }
                resolve(g);
                assert!(g.battlefield.contains(&z) && !g.battlefield.contains(&x));
                assert_eq!(g.battlefield.contains(&s), mode != 2);
                assert_eq!(g.player(B).unwrap().hand.len(), 1);
            }
        }
        _ => unreachable!(),
    }
}
fn shadow(c: &Case) {
    let g = &mut three();
    let x = permanent(g, "Goblin Guide", A);
    let y = if c.id == 68008 {
        let h = stage(g, &real("Clone"), A, vec![]);
        let k = g.object(h).unwrap().stable_id;
        finish(
            g,
            &mut Pick {
                choice: Some(x),
                ..yes()
            },
        );
        g.find_object_by_stable_id(k).unwrap()
    } else {
        x
    };
    let b = bodyp(g, A);
    g.add_counters(y, PLUS, 3).unwrap();
    let q = attack(g, &[y, b]);
    assert!(q.entries.iter().any(|e| e.source == y));
    block(g, &[]).unwrap();
    let z = add(g, &c.def, A, Hand);
    let key = g.object(z).unwrap().stable_id;
    fund(g, "2uu");
    activate(
        g,
        z,
        &mut Pick {
            choice: Some(b),
            ..yes()
        },
    );
    resolve(g);
    let ninja = g.find_object_by_stable_id(key).unwrap();
    assert!(g.battlefield.contains(&ninja));
    let co = g.combat.as_ref().unwrap();
    assert!(
        ironsmith::combat_state::is_attacking(co, ninja),
        "ninjutsu did not enter attacking"
    );
    assert!(
        ironsmith::combat_state::is_attacking(co, y),
        "other attacker missing"
    );
    let mut q = pend(g);
    assert_eq!(
        q.entries.iter().filter(|e| e.source == ninja).count(),
        1,
        "ninjutsu ETB trigger"
    );
    let mut dm = Pick {
        ts: vec![O(y)],
        last: true,
        ..yes()
    };
    put_triggers_on_stack_with_dm(g, &mut q, &mut dm).unwrap();
    assert_eq!(g.stack.len(), 1);
    finish(g, &mut dm);
    let t = tokens(g)[0];
    assert_eq!(g.current_power(t), Some(2));
    assert_eq!(g.current_name(t), g.current_name(x));
    let atk = &g.combat.as_ref().unwrap().attackers;
    let info = atk.iter().find(|a| a.creature == t).unwrap();
    if c.id == 68014 {
        assert_eq!(info.target, AttackTarget::Player(PlayerId(2)));
    }
    trigger(g, t, 0);
}
fn thrasta(c: &Case) {
    let g = &mut game();
    let x = put(g, c);
    let loyalty = if c.id == 68105 { 7 } else { 3 };
    let mut d = CardDefinitionBuilder::new(CardId::new(), "Defender")
        .card_types(vec![Planeswalker, Creature])
        .loyalty(loyalty)
        .power_toughness(PowerToughness::fixed(1, 5))
        .build();
    if c.id == 68105 {
        d.card.card_types = vec![Planeswalker];
    }
    let w = add(g, &d, B, BF);
    let n = g.counter_count(w, CounterType::Loyalty);
    if n == 0 {
        g.add_counters(w, CounterType::Loyalty, loyalty).unwrap();
    }
    g.turn.phase = Phase::Combat;
    g.turn.step = Some(Step::DeclareAttackers);
    let mut co = CombatState::default();
    let mut q = TriggerQueue::new();
    let mut ids = vec![];
    if c.id == 68105 {
        ids.push(bodyp(g, A));
    }
    ids.push(x);
    let v = ids
        .into_iter()
        .map(|i| {
            g.remove_summoning_sickness(i);
            AttackerDeclaration {
                creature: i,
                target: AttackTarget::Planeswalker(w),
            }
        })
        .collect::<Vec<_>>();
    apply_attacker_declarations(g, &mut co, &mut q, &v).unwrap();
    g.combat = Some(co);
    let b = if c.id == 68102 { vec![(w, x)] } else { vec![] };
    block(g, &b).unwrap();
    if c.id == 68102 {
        // The attacker is allowed to assign all damage to the blocker. Explicitly choose five and two.
        g.turn.step = Some(Step::CombatDamage);
        let co = g.combat.clone().unwrap();
        let p = ironsmith::game_loop::next_combat_damage_assignment_prompt(g, &co, false, None)
            .expect("trample division");
        assert_eq!(p.source, x);
        p.record(g, &[(O(w), 5), (P(B), 2)]);
    }
    hit(g);
    assert_eq!(
        g.player(B).unwrap().life,
        if c.id == 68101 { 16 } else { 18 }
    );
    assert_eq!(g.counter_count(w, CounterType::Loyalty), 0);
}
fn second(c: &Case) {
    let g = &mut game();
    let mut dm = yes();
    match c.id {
        68017 => {
            let x = put(g, c);
            fill(g, 16);
            for n in 0..3 {
                casts(g, "Divination", "2u", &mut dm);
                assert_eq!(g.stack.last().unwrap().object_id, x);
                resolve(g);
                assert_eq!(g.stack.len(), n + 1);
                for _ in 0..=n {
                    resolve(g);
                }
            }
        }
        68028 => {
            let mut defs = subject(
                &json!({"route":"chaplain-of-alms","faces":["Chaplain of Alms","Chapel Shieldgeist"]}),
            );
            let a = add(g, &defs[0], A, BF);
            defs[1].card.subtypes.clear();
            let b = add(g, &defs[1], B, BF);
            let s = add(g, &c.def, A, Hand);
            let r = ironsmith::game_loop::extract_target_requirements_from_program_with_modes(
                g,
                c.def.spell_effect.as_ref().unwrap(),
                A,
                Some(s),
                None,
            );
            assert!(r[0].legal_targets.contains(&O(a)));
            assert!(!r[0].legal_targets.contains(&O(b)));
        }
        68035 => {
            for z in [GY, Hand, Library, Exile] {
                let g = &mut game();
                let x = put(g, c);
                g.move_object_by_effect(x, z).unwrap();
                trigger(g, x, 1);
                resolve(g);
                assert_eq!(tokens(g).len(), 1);
                assert_eq!(g.current_power(tokens(g)[0]), Some(3));
            }
        }
        68037 => {
            let x = put(g, c);
            let y = bodyp(g, B);
            program(g, x, true, 0, vec![O(y)]);
            resolve(g);
            assert!(g.current_is_creature(y) && g.object_has_card_type(y, Artifact));
            assert_eq!(g.current_power(y), Some(3));
            cleanup(g);
            assert!(!g.object_has_card_type(y, Artifact));
        }
        68047 => {
            for p in [A, B] {
                let g = &mut game();
                let x = put(g, c);
                g.turn.active_player = p;
                let q = step(g, Step::End);
                stack(g, q, x, 1, &mut dm);
                resolve(g);
                assert!(!g.battlefield.contains(&x));
            }
        }
        68064 => {
            let x = stage(g, &real("Hill Giant"), B, vec![]);
            let k = g.object(x).unwrap().stable_id;
            stage(g, &c.def, A, vec![O(x)]);
            resolve(g);
            let h = g.find_object_by_stable_id(k).unwrap();
            assert!(g.exile.contains(&h));
            g.turn.phase = Phase::Combat;
            g.turn.step = Some(Step::DeclareAttackers);
            assert!(offered(g, h).is_none());
            g.turn.phase = Phase::NextMain;
            g.turn.step = None;
            assert!(offered(g, h).is_some());
        }
        68081 => {
            for interrupt in [false, true] {
                let g = &mut game();
                let s = put(g, c);
                let mut d = real("Sisters of Stone Death");
                d.card.subtypes.push(Subtype::Elf);
                let z = add(g, &d, A, GY);
                let y = bodyp(g, B);
                attack(g, &[s]);
                block(g, &[(y, s)]).unwrap();
                fund(g, "bg2b");
                g.turn.priority_player = Some(A);
                opts(g, s, 1, O(y));
                resolve(g);
                assert_eq!(g.exile.len(), 1);
                if interrupt {
                    g.move_object_by_effect(z, Exile).unwrap();
                    g.refresh_continuous_state().unwrap();
                    assert!(
                        !g.current_abilities(s)
                            .unwrap()
                            .iter()
                            .any(|a| matches!(a.kind, AbilityKind::Activated(_)))
                    );
                    add(g, &d, A, GY);
                }
                g.turn.priority_player = Some(A);
                let a = action(g, s, 2).expect("return ability still available");
                act(g, A, a, &mut First).unwrap();
                resolve(g);
                assert_eq!(g.battlefield.len(), if interrupt { 1 } else { 2 });
            }
        }
        68092 => {
            let x = put(g, c);
            fill(g, 3);
            fund(g, "4");
            activate(g, x, &mut dm);
            struct Check;
            impl DecisionMaker for Check {
                fn decide_objects(
                    &mut self,
                    g: &GameState,
                    c: &SelectObjectsContext,
                ) -> Vec<ObjectId> {
                    assert!(g.turn.priority_player.is_none());
                    First.decide_objects(g, c)
                }
            }
            finish(g, &mut Check);
            assert_eq!(draw_count(g), 1);
        }
        68106 => {
            for p in [A, B] {
                let g = &mut game();
                let x = put(g, c);
                let z = bodyp(g, p);
                stage(g, &real("Diabolic Edict"), A, vec![P(p)]);
                dm.choice = Some(z);
                finish(g, &mut dm);
                trigger(g, x, 1);
                finish(g, &mut dm);
                assert_eq!(g.counter_count(x, PLUS), 1);
            }
        }
        68121 => {
            let y = permanent(g, "Hill Giant", B);
            let h = add(g, &c.def, A, Hand);
            fund(g, "1uu");
            assert!(offered(g, h).is_none());
            bodyp(g, B);
            assert!(offered(g, h).is_some());
            let x = put(g, c);
            attach(g, x, y);
            sba(g);
            assert!(!g.battlefield.contains(&x));
        }
        68139 => {
            for n in [1, 2, 3, 4] {
                add(g, &body(n, 1), A, Library);
            }
            struct Seek;
            impl DecisionMaker for Seek {
                fn decide_objects(
                    &mut self,
                    _: &GameState,
                    c: &SelectObjectsContext,
                ) -> Vec<ObjectId> {
                    c.candidates
                        .iter()
                        .filter(|o| o.legal)
                        .map(|v| v.id)
                        .take(c.max.unwrap_or(4))
                        .collect()
                }
            }
            stage(g, &c.def, A, vec![]);
            finish(g, &mut Seek);
            assert_eq!(draw_count(g), 2);
            assert_eq!(g.player(A).unwrap().library.len(), 2);
        }
        68142 => {
            let s = put(g, c);
            next(g, s, 0, vec![]);
            let y = tokens(g)[0];
            g.add_counters(y, PLUS, 3).unwrap();
            next(g, s, 1, vec![O(y)]);
            let t = tokens(g)[1];
            assert_eq!(g.current_name(t), g.current_name(y));
            assert_eq!(g.current_power(t), Some(1));
            assert_eq!(g.current_power(y), Some(4));
        }
        68143 | 68146 => {
            let x = put(g, c);
            fill(g, 5);
            let y = bodyp(g, A);
            let z = permanent(g, "Frog Tongue", A);
            attach(g, z, x);
            let t = if c.id == 68146 {
                let h = stage(g, &real("Copy Enchantment"), A, vec![]);
                let k = g.object(h).unwrap().stable_id;
                struct CopyAura(ObjectId, ObjectId);
                impl DecisionMaker for CopyAura {
                    fn decide_options(
                        &mut self,
                        game: &GameState,
                        c: &SelectOptionsContext,
                    ) -> Vec<usize> {
                        let copy = format!("Enter as a copy of {}", game.current_name(self.0).unwrap());
                        if let Some(option) = c.options.iter().find(|o| o.legal && o.description == copy) {
                            return vec![option.index];
                        }
                        First.decide_options(game, c)
                    }
                    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
                        c.can_accept
                    }
                    fn decide_objects(
                        &mut self,
                        _: &GameState,
                        c: &SelectObjectsContext,
                    ) -> Vec<ObjectId> {
                        // One choice selects the Aura to copy. A separate choice attaches it to Three Dog.
                        let target = if c.candidates.iter().any(|v| v.id == self.0 && v.legal) {
                            self.0
                        } else {
                            self.1
                        };
                        assert!(c.candidates.iter().any(|v| v.id == target && v.legal));
                        vec![target]
                    }
                }
                finish(g, &mut CopyAura(z, x));
                let t = g.find_object_by_stable_id(k).unwrap();
                assert_eq!(g.current_name(t), g.current_name(z));
                assert_eq!(
                    g.object(t).unwrap().attached_to,
                    Some(AttachmentTarget::Object(x))
                );
                t
            } else {
                z
            };
            let _ = pend(g);
            fund(g, "2");
            let q = attack(g, &[x, y]);
            stack(g, q, x, 1, &mut dm);
            dm.choice = Some(t);
            finish(g, &mut dm);
            trigger(g, x, 1);
            resolve(g);
            let cp = tokens(g)[0];
            assert_eq!(g.current_name(cp).as_deref(), Some("Frog Tongue"));
            assert_eq!(
                g.object(cp).unwrap().attached_to,
                Some(AttachmentTarget::Object(y))
            );
            trigger(g, cp, 1);
            resolve(g);
            assert_eq!(draw_count(g), 1);
        }
        68158 => {
            let x = bodyp(g, A);
            fill(g, 4);
            let h = add(g, &c.def, A, Stack);
            g.push_to_stack(
                StackEntry::new(h, A)
                    .with_chosen_modes(Some(vec![1, 2]))
                    .with_targets(vec![O(x)]),
            );
            g.move_object_by_effect(x, Exile).unwrap();
            resolve(g);
            assert_eq!(draw_count(g), 0);
            assert!(tokens(g).is_empty());
        }
        68172 | 68173 => {
            if c.id == 68172 {
                let s = put(g, c);
                bodyp(g, A);
                bodyp(g, A);
                stage(g, &real("Evacuation"), A, vec![]);
                resolve(g);
                let q = pend(g);
                assert_eq!(q.entries.iter().filter(|e| e.source == s).count(), 3);
            } else {
                for z in [GY, Hand, Exile, Library] {
                    let g = &mut game();
                    let s = put(g, c);
                    let y = bodyp(g, A);
                    g.move_object_by_effect(y, z).unwrap();
                    trigger(g, s, usize::from(z != GY));
                }
            }
        }
        _ => unreachable!(),
    }
}
fn throne(c: &Case) {
    let g = &mut three();
    for d in &c.faces {
        g.register_linked_face_definition(d);
    }
    let x = put(g, c);
    let k = g.object(x).unwrap().stable_id;
    for ty in [
        Subtype::Dinosaur,
        Subtype::Merfolk,
        Subtype::Pirate,
        Subtype::Vampire,
    ] {
        let mut d = real("Goblin Guide");
        d.card.subtypes = vec![ty];
        add(g, &d, A, GY);
    }
    fund(g, "4");
    let a = action(g, x, 1).unwrap();
    act(g, A, a, &mut First).unwrap();
    resolve(g);
    let t = g.find_object_by_stable_id(k).unwrap();
    assert!(g.current_is_creature(t));
    let q = attack(g, &[t]);
    let mut dm = Pick {
        last: true,
        ..yes()
    };
    stack(g, q, t, 1, &mut dm);
    assert_eq!(g.exile.len(), 4);
    dm.choice = Some(g.exile[0]);
    finish(g, &mut dm);
    let atk = &g.combat.as_ref().unwrap().attackers;
    assert_eq!(atk.len(), 2);
    let y = atk.iter().find(|e| e.creature != t).unwrap();
    if c.id == 68292 {
        assert_eq!(y.target, AttackTarget::Player(PlayerId(2)));
    }
    let id = y.creature;
    assert!(g.is_tapped(id));
    trigger(g, id, 0);
}
fn third(c: &Case) {
    let g = &mut game();
    let mut dm = yes();
    match c.id {
        68179 => {
            use ironsmith::ManaSymbol::*;
            let s = put(g, c);
            let mut d = real("Gigadrowse");
            d.card.mana_cost = Some(ironsmith::ManaCost::from_symbols(vec![Blue, Black, Red]));
            let h = add(g, &d, A, Hand);
            fund(g, "ubru3");
            use ironsmith::{
                PriorityLoopState, PriorityResponse,
                decision::GameProgress,
                game_loop::{
                    CastStage, apply_decision_context_with_dm, apply_priority_response_with_dm,
                },
            };
            let a = offered(g, h).unwrap();
            let mut state = PriorityLoopState::new(g.players_in_game());
            let mut q = TriggerQueue::new();
            let mut picker = Pick {
                ts: vec![O(s)],
                ..yes()
            };
            let mut progress = apply_priority_response_with_dm(
                g,
                &mut q,
                &mut state,
                &PriorityResponse::PriorityAction(a),
                &mut picker,
            )
            .unwrap();
            let mut paid = false;
            for _ in 0..24 {
                if state.pending_cast.is_none() && state.pending_method_selection.is_none() {
                    break;
                }
                let GameProgress::NeedsDecisionCtx(ctx) = progress else {
                    panic!("cast interrupted")
                };
                progress = if let Some(p) = state
                    .pending_cast
                    .as_ref()
                    .filter(|p| p.stage == CastStage::ChoosingOptionalCosts)
                {
                    let obj = g.object(p.spell_id).unwrap();
                    assert_eq!(
                        g.current_colors(p.spell_id),
                        Some(
                            ironsmith::ColorSet::BLUE
                                .union(ironsmith::ColorSet::BLACK)
                                .union(ironsmith::ColorSet::RED)
                        )
                    );
                    let costs = obj
                        .optional_costs
                        .iter()
                        .enumerate()
                        .filter(|(_, v)| v.kind == ironsmith_core::OptionalCostKind::Replicate)
                        .map(|(i, _)| (i, 1))
                        .collect::<Vec<_>>();
                    assert_eq!(costs.len(), 2, "one replicate price per ability");
                    paid = true;
                    apply_priority_response_with_dm(
                        g,
                        &mut q,
                        &mut state,
                        &PriorityResponse::OptionalCosts(costs),
                        &mut picker,
                    )
                } else {
                    apply_decision_context_with_dm(g, &mut q, &mut state, &ctx, &mut picker)
                }
                .unwrap();
            }
            assert!(paid && state.pending_cast.is_none());
            put_triggers_on_stack_with_dm(g, &mut q, &mut picker).unwrap();
            for _ in 0..2 {
                if g.stack.last().is_some_and(|e| e.is_ability) {
                    resolve(g);
                }
            }
            assert_eq!(g.player(A).unwrap().mana_pool.total(), 0);
            assert_eq!(g.stack.len(), 3);
        }
        68207 | 68208 => {
            let live = bodyp(g, B);
            let k = g.object(live).unwrap().stable_id;
            g.move_object_by_effect(live, GY).unwrap();
            if c.id == 68207 {
                let land = permanent(g, "Forest", A);
                change(g, land, Modification::AddCardTypes(vec![Creature]));
                g.move_object_by_effect(land, GY).unwrap();
            } else {
                let t = stage(g, &body(3, 3), A, vec![]);
                stage(g, &real("Counterspell"), B, vec![O(t)]);
                resolve(g);
            }
            stage(g, &c.def, A, vec![]);
            resolve(g);
            assert_eq!(g.battlefield.len(), 1);
            let y = g.find_object_by_stable_id(k).unwrap();
            assert!(g.battlefield.contains(&y));
            assert_eq!(g.current_controller(y), Some(A));
            assert_eq!(g.player(A).unwrap().graveyard.len(), 2);
        }
        68210 => {
            let a = bodyp(g, A);
            let b = bodyp(g, B);
            let h = add(g, &c.def, A, Hand);
            fund(g, "2g");
            dm.num = 2;
            dm.ts = vec![O(a), O(b)];
            cast(g, h, &mut dm);
            assert_eq!(g.stack[0].targets.len(), 2);
            resolve(g);
            assert_eq!((g.counter_count(a, PLUS), g.counter_count(b, PLUS)), (1, 1));
        }
        68258 => {
            add(g, &real("Sol Ring"), A, Library);
            let h = add(g, &c.def, A, Hand);
            fund(g, "3r");
            cast(g, h, &mut dm);
            assert_eq!(g.stack.len(), 2);
            finish(g, &mut dm);
            assert_eq!(g.stack.len(), 2);
            resolve(g);
            assert_eq!(g.battlefield.len(), 1);
            resolve(g);
            assert!(g.stack.is_empty());
            assert_eq!(g.battlefield.len(), 1);
            assert_eq!(g.player(A).unwrap().graveyard.len(), 1);
        }
        68269 => {
            for n in 1..=3 {
                let g = &mut game();
                for _ in 0..n {
                    bodyp(g, A);
                }
                struct Eat;
                impl DecisionMaker for Eat {
                    fn decide_objects(
                        &mut self,
                        _: &GameState,
                        c: &SelectObjectsContext,
                    ) -> Vec<ObjectId> {
                        c.candidates
                            .iter()
                            .filter(|o| o.legal)
                            .map(|o| o.id)
                            .collect()
                    }
                    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
                        c.can_accept
                    }
                    fn decide_number(&mut self, _: &GameState, c: &NumberContext) -> u32 {
                        c.max
                    }
                }
                stage(g, &c.def, A, vec![]);
                finish(g, &mut Eat);
                assert_eq!(g.battlefield.len(), 1);
                assert_eq!(g.counter_count(g.battlefield[0], PLUS), n * n);
            }
        }
        68275 | 68276 => {
            for lose in [true, false] {
                let g = &mut game();
                let s = put(g, c);
                let z = permanent(g, "Crown of Empires", A);
                fund(g, "1");
                activate(g, s, &mut dm);
                permanent(g, "Scepter of Empires", A);
                if lose {
                    change(g, z, Modification::RemoveCardTypes(vec![Artifact]));
                }
                resolve(g);
                assert_eq!(tokens(g).len(), if lose { 1 } else { 5 });
            }
        }
        68305 => {
            let s = put(g, c);
            let x = bodyp(g, A);
            let y = bodyp(g, B);
            attach(g, s, x);
            let q = attack(g, &[x]);
            dm.ts = vec![O(y)];
            stack(g, q, s, 1, &mut dm);
            finish(g, &mut dm);
            sba(g);
            assert!(!g.battlefield.contains(&y) && !g.battlefield.contains(&s));
            assert!(block(g, &[(y, x)]).is_err());
        }
        68306 | 68307 => {
            let s = put(g, c);
            assert_eq!(g.current_power(s), Some(3));
            let y = add(g, &c.def, B, BF);
            g.remove_summoning_sickness(s);
            opts(g, s, 0, O(y));
            resolve(g);
            assert_eq!(g.current_controller(y), Some(A));
            assert_eq!(g.current_power(y), Some(4));
        }
        68315 => {
            let y = bodyp(g, A);
            let s = put(g, c);
            attach(g, s, y);
            assert_eq!(g.current_toughness(y), Some(3));
            g.mark_damage(y, 2);
            activate(g, s, &mut dm);
            assert!(!g.battlefield.contains(&s));
            sba(g);
            assert!(!g.battlefield.contains(&y));
            resolve(g);
            assert_eq!(g.player(A).unwrap().graveyard.len(), 2);
        }
        68318 => {
            let s = put(g, c);
            dm.ts = vec![P(B)];
            casts(g, "Surging Flame", "1r", &mut dm);
            assert!(g.battlefield.contains(&s));
            assert_eq!(g.stack.iter().filter(|e| e.is_ability).count(), 2);
        }
        68319 => {
            let defs = subject(&json!({"route":"hit-run","faces":["Hit","Run"]}));
            for d in &defs {
                g.register_linked_face_definition(d);
            }
            let s = put(g, c);
            let z = add(g, &defs[0], A, Library);
            let k = g.object(z).unwrap().stable_id;
            let h = add(g, &defs[0], A, Hand);
            fund(g, "1br");
            dm.ts = vec![P(B)];
            cast(g, h, &mut dm);
            assert_eq!(g.stack.len(), 2);
            dm.ts.clear();
            dm.last = true;
            finish(g, &mut dm);
            assert!(g.battlefield.contains(&s));
            assert!(g.stack.iter().any(|e|!e.is_ability&&e.object_id==g.find_object_by_stable_id(k).unwrap()));
            assert_eq!(
                g.current_name(g.stack.last().unwrap().object_id).unwrap(),
                "Run"
            );
        }
        68330 => {
            let h = add(g, &c.def, A, Hand);
            fund(g, "2uu");
            assert!(offered(g, h).is_none());
            fund(g, "1");
            cast(g, h, &mut dm);
            let s = g.stack[0].object_id;
            stage(g, &real("Counterspell"), B, vec![O(s)]);
            resolve(g);
            assert!(g.stack.is_empty());
            assert_eq!(g.player(A).unwrap().graveyard.len(), 1);
        }
        68351 => {
            let x = add(g, &body(1, 10), B, BF);
            let h = add(g, &c.def, A, Hand);
            fund(g, "1r");
            dm.ts = vec![O(x)];
            cast(g, h, &mut dm);
            casts(g, "Giant Growth", "g", &mut dm);
            resolve(g);
            resolve(g);
            assert_eq!(g.damage_on(x), 3);
            casts(g, "Giant Growth", "g", &mut dm);
            resolve(g);
            assert_eq!(g.damage_on(x), 3);
        }
        68360 | 68361 => {
            let s = add(g, &c.def, A, GY);
            let x = bodyp(g, A);
            let y = bodyp(g, A);
            attack(g, &[x, y]);
            let q = hit(g);
            stack(g, q, s, 1, &mut dm);
            assert_eq!(g.stack.len(), 1);
            fund(g, "2rrr");
            struct Pay(bool);
            impl DecisionMaker for Pay {
                fn decide_boolean(&mut self, g: &GameState, c: &BooleanContext) -> bool {
                    if g.player(A).unwrap().mana_pool.total() == 0 {
                        self.0 = true;
                        false
                    } else {
                        c.can_accept
                    }
                }
            }
            let mut p = Pay(false);
            finish(g, &mut p);
            assert_eq!(g.player(A).unwrap().mana_pool.total(), 0);
            assert!(p.0 && g.stack.is_empty());
        }
        68379 => {
            let y = add(g, &body(2, 6), B, BF);
            let s = enter(g, &c.def, A);
            trigger(g, s, 1);
            let z = type_body(g, A, Subtype::Giant);
            resolve(g);
            assert_eq!(g.damage_on(y), 2);
            assert_eq!(g.damage_on(z), 0);
        }
        68381 => {
            let s = put(g, c);
            let x = permanent(g, "Demon of Wailing Agonies", A);
            let cmd = permanent(g, "Isamaru, Hound of Konda", A);
            g.set_as_commander(cmd, A);
            let t = bodyp(g, B);
            assert!(g.current_has_static_ability_id(x, K::Trample));
            combat(g, x, &mut dm);
            g.move_object_by_effect(cmd, GY).unwrap();
            g.refresh_continuous_state().unwrap();
            assert!(!g.current_has_static_ability_id(x, K::Trample) && g.battlefield.contains(&s));
            resolve(g);
            assert!(!g.battlefield.contains(&t));
        }
        68394 => {
            let x = put(g, c);
            for _ in 0..4 {
                add(g, &real("Forest"), A, Library);
            }
            stage(g, &real("Divination"), A, vec![]);
            resolve(g);
            stage(g, &real("Lay of the Land"), A, vec![]);
            finish(g, &mut dm);
            assert_eq!(draw_count(g), 3);
            let q = attack(g, &[x]);
            dm.ts = vec![P(B)];
            stack(g, q, x, 1, &mut dm);
            resolve(g);
            assert_eq!(g.player(B).unwrap().life, 18);
        }
        68416 => {
            let a = bodyp(g, B);
            let b = bodyp(g, B);
            let z = bodyp(g, B);
            for t in [a, b] {
                grant(g, t, StaticAbility::flying());
            }
            g.tap(a);
            let x = enter(g, &c.def, A);
            trigger(g, x, 1);
            resolve(g);
            assert_eq!((g.damage_on(a), g.damage_on(b), g.damage_on(z)), (1, 1, 0));
            assert!(g.is_tapped(a) && g.is_tapped(b) && !g.is_tapped(z));
        }
        _ => unreachable!(),
    }
}
fn drake(c: &Case) {
    let g = &mut game();
    let s = put(g, c);
    let z = permanent(g, "Isamaru, Hound of Konda", A);
    g.set_as_commander(z, A);
    g.record_commander_cast_from_command_zone(z);
    let y = bodyp(g, B);
    let b = bodyp(g, B);
    let a = bodyp(g, B);
    fund(g, "2u");
    activate(g, s, &mut First);
    resolve(g);
    assert!(!g.battlefield.contains(&s));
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
    casts(g, "Arc Lightning", "2r", &mut Parts(a, b));
    assert_eq!(g.stack.len(), 2);
    let mut dm = Pick {
        ts: vec![O(y), O(b)],
        yes: c.id == 68375,
        ..Default::default()
    };
    finish(g, &mut dm);
    assert_eq!(g.stack.len(), 2);
    let e = &g.stack[1];
    assert!(!e.is_ability);
    assert_eq!(g.object(e.object_id).unwrap().kind, ObjectKind::SpellCopy);
    let parts = &e.target_distributions[0].allocations;
    assert_eq!(parts.iter().map(|p| p.1).collect::<Vec<_>>(), vec![1, 2]);
    if c.id == 68375 {
        assert!(e.targets.contains(&O(y)));
    }
    assert_eq!(g.stack[0].targets, vec![O(a), O(b)]);
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "prize" => prize(c),
        "first" => first(c),
        "shadow" => shadow(c),
        "second" => second(c),
        "thrasta" => thrasta(c),
        "throne" => throne(c),
        "drake" => drake(c),
        "third" | "shared:lieutenant" => third(c),
        _ => unreachable!(),
    }
}
