//! Boros through Breeches.
use super::myriad::{act, fund};
use super::*;
use ironsmith::{
    AbilityKind, AttackTarget, AttackerDeclaration,
    CardType::*,
    CombatState, DecisionMaker, LegalAction, ObjectKind, StackEntry, StaticAbility, Step, Subtype,
    Target, TriggerQueue, Until,
    continuous::{ContinuousEffect, EffectTarget, Modification},
    decision::SelectFirstDecisionMaker as First,
    decisions::context::TargetsContext,
    decisions::context::{BooleanContext, SelectObjectsContext, SelectOptionsContext},
    game_loop::{
        put_triggers_on_stack_with_dm, resolve_stack_entry_with, try_drain_pending_trigger_events,
    },
    object::AttachmentTarget,
};
use ironsmith::{ChooseSpec, Effect, decisions::context::NumberContext};
const BF: Zone = Zone::Battlefield;
fn named(n: &str) -> CardDefinition {
    super::subject(&json!({"route":n.to_lowercase().replace(',',"").replace([' ',char::from(39)],"-"),"faces":[n]})).remove(0)
}
fn solve(g: &mut GameState) {
    resolve_stack_entry_with(g, &mut First)
        .unwrap()
        .expect_complete();
    g.refresh_continuous_state().unwrap();
}
fn spell(g: &mut GameState, c: &Case, targets: Vec<Target>) {
    let id = g.create_object_from_definition(&c.def, A, Zone::Stack);
    g.push_to_stack(StackEntry::new(id, A).with_targets(targets));
}
fn stage(g: &mut GameState, id: ObjectId, trigger: bool, n: usize, targets: Vec<Target>) {
    let (i, p) = g
        .object(id)
        .unwrap()
        .abilities
        .iter()
        .enumerate()
        .filter_map(|(i, a)| match &a.kind {
            AbilityKind::Activated(t) if !trigger => Some((i, t.effects.clone())),
            AbilityKind::Triggered(t) if trigger => Some((i, t.effects.clone())),
            _ => None,
        })
        .nth(n)
        .expect("printed ability");
    g.push_to_stack(
        StackEntry::ability(id, A, p)
            .with_ability_index(i)
            .with_targets(targets),
    );
}
fn place(g: &mut GameState, d: &CardDefinition, p: PlayerId, z: Zone) -> ObjectId {
    g.create_object_from_definition(d, p, z)
}
fn test(g: &mut GameState, p: PlayerId, t: CardType) -> ObjectId {
    let d = CardDefinitionBuilder::new(CardId::new(), "Control")
        .card_types(vec![t])
        .power_toughness(PowerToughness::fixed(3, 6))
        .build();
    place(g, &d, p, BF)
}
fn attach(g: &mut GameState, x: ObjectId, y: ObjectId) {
    assert!(g.attach_object_to_target(x, AttachmentTarget::Object(y)));
    g.refresh_continuous_state().unwrap();
}
fn pend(g: &mut GameState) -> TriggerQueue {
    let mut q = TriggerQueue::new();
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    q
}
fn stack(g: &mut GameState, mut q: TriggerQueue) {
    put_triggers_on_stack_with_dm(g, &mut q, &mut First).unwrap();
}
fn at(g: &mut GameState, s: Step) {
    g.turn.phase = match s {
        Step::End => Phase::Ending,
        Step::Upkeep => Phase::Beginning,
        _ => Phase::Combat,
    };
    g.turn.step = Some(s);
    let mut q = TriggerQueue::new();
    ironsmith::generate_and_queue_step_triggers(g, &mut q);
    stack(g, q);
}
fn enter(g: &mut GameState, d: &CardDefinition, p: PlayerId) -> ObjectId {
    let id = place(g, d, p, Zone::Hand);
    let k = g.object(id).unwrap().stable_id;
    let moved = g
        .move_object_with_etb_processing_with_dm(id, BF, &mut First)
        .unwrap();
    assert!(!moved.pending);
    let x = g.find_object_by_stable_id(k).unwrap();
    assert!(g.battlefield.contains(&x));
    x
}
fn triggers(g: &mut GameState, id: ObjectId, n: usize) {
    let mut q = pend(g);
    q.entries.retain(|t| t.source == id);
    assert_eq!(q.entries.len(), n, "triggers");
    stack(g, q);
}
fn stats(g: &GameState, x: ObjectId, p: i32, t: i32) {
    assert!(g.current_is_creature(x));
    assert_eq!(
        (g.current_power(x), g.current_toughness(x)),
        (Some(p), Some(t))
    );
}
fn put(g: &mut GameState, n: &str) -> ObjectId {
    place(g, &named(n), A, BF)
}
fn activate(g: &mut GameState, src: ObjectId, i: usize, x: Option<ObjectId>) {
    stage(
        g,
        src,
        false,
        i,
        x.into_iter().map(Target::Object).collect(),
    );
    solve(g);
}
fn activate_action(g: &GameState, id: ObjectId) -> Option<LegalAction> {
    ironsmith::compute_legal_actions(g, A)
        .unwrap()
        .into_iter()
        .find(|a| matches!(a,LegalAction::ActivateAbility{source,..}if *source==id))
}
#[derive(Default)]
struct Pick {
    number: u32,
    last: bool,
    limit: Option<usize>,
}
impl DecisionMaker for Pick {
    fn decide_number(&mut self, _: &GameState, c: &NumberContext) -> u32 {
        self.number.clamp(c.min, c.max)
    }
    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        self.limit != Some(0) && c.can_accept
    }
    fn decide_options(&mut self, g: &GameState, c: &SelectOptionsContext) -> Vec<usize> {
        if self.last && c.max == 1 && c.options.len() > 1 {
            return vec![c.options.iter().rev().find(|o| o.legal).unwrap().index];
        }
        First.decide_options(g, c)
    }
    fn decide_objects(&mut self, _: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
        let mut ids: Vec<_> = c
            .candidates
            .iter()
            .filter(|o| o.legal)
            .map(|o| o.id)
            .collect();
        if self.last {
            ids.reverse();
        }
        ids.truncate(
            self.limit
                .unwrap_or(ids.len())
                .max(c.min)
                .min(c.max.unwrap_or(ids.len())),
        );
        ids
    }
}
fn choose(g: &mut GameState, dm: &mut Pick) {
    resolve_stack_entry_with(g, dm).unwrap().expect_complete();
    g.refresh_continuous_state().unwrap();
}
fn tokens(g: &GameState) -> Vec<ObjectId> {
    g.battlefield
        .iter()
        .copied()
        .filter(|&x| g.object(x).unwrap().kind == ObjectKind::Token)
        .collect()
}
fn remove(g: &mut GameState, x: ObjectId) {
    g.move_object_by_effect(x, Zone::Exile).unwrap();
    g.refresh_continuous_state().unwrap();
}
fn sba(g: &mut GameState) {
    for _ in 0..6 {
        if !ironsmith::rules::state_based::apply_state_based_actions_with(g, &mut First).unwrap() {
            return;
        }
    }
    panic!("attachments not stable")
}
fn three() -> GameState {
    let mut g = GameState::new(vec!["A".into(), "B".into(), "C".into()], 20);
    g.turn.active_player = A;
    g.turn.priority_player = Some(A);
    g.turn.phase = Phase::FirstMain;
    g.turn.step = None;
    g.turn.turn_number = 2;
    g
}
struct Aim(ObjectId);
impl DecisionMaker for Aim {
    fn decide_targets(&mut self, _: &GameState, c: &TargetsContext) -> Vec<Target> {
        let t = Target::Object(self.0);
        assert!(c.requirements.iter().any(|r| r.legal_targets.contains(&t)));
        vec![t]
    }
    fn decide_objects(&mut self, g: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
        if c.candidates.iter().any(|o| o.id == self.0 && o.legal) {
            vec![self.0]
        } else {
            First.decide_objects(g, c)
        }
    }
    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        c.can_accept
    }
}
fn spell_named(g: &mut GameState, n: &str, t: Vec<Target>) {
    let s = place(g, &named(n), A, Zone::Stack);
    g.push_to_stack(StackEntry::new(s, A).with_targets(t));
    solve(g);
}
fn offered(g: &GameState, x: ObjectId) -> Option<LegalAction> {
    ironsmith::compute_legal_actions(g, A)
        .unwrap()
        .into_iter()
        .find(|a| matches!(a,LegalAction::CastSpell{spell_id,..}if *spell_id==x))
}
fn fill(g: &mut GameState, p: PlayerId, z: Zone, n: usize) {
    for _ in 0..n {
        place(g, &named("Forest"), p, z);
    }
}
fn direct(g: &mut GameState, s: ObjectId, e: Effect) {
    g.push_to_stack(StackEntry::ability(s, A, vec![e]));
    solve(g);
}
fn declare(g: &mut GameState, a: ObjectId) -> (CombatState, TriggerQueue) {
    g.remove_summoning_sickness(a);
    g.mark_combat_phase_started();
    g.turn.phase = Phase::Combat;
    g.turn.step = Some(Step::DeclareAttackers);
    let mut combat = CombatState::default();
    let mut q = TriggerQueue::new();
    ironsmith::apply_attacker_declarations(
        g,
        &mut combat,
        &mut q,
        &[AttackerDeclaration {
            creature: a,
            target: AttackTarget::Player(B),
        }],
    )
    .unwrap();
    (combat, q)
}
fn change(g: &mut GameState, id: ObjectId, m: Modification) {
    let src = g.new_object_id();
    g.effect_store.continuous_effects.add_effect(
        ContinuousEffect::new(src, A, EffectTarget::Specific(id), m).until(Until::EndOfTurn),
    );
    g.refresh_continuous_state().unwrap();
}
const GY: Zone = Zone::Graveyard;
const H: Zone = Zone::Hand;
const L: Zone = Zone::Library;
const PLUS: CounterType = CounterType::PlusOnePlusOne;
fn filtered(g: &mut GameState, mut q: TriggerQueue, s: ObjectId, n: usize) {
    q.entries.retain(|t| t.source == s);
    assert_eq!(q.entries.len(), n);
    stack(g, q);
}
fn sub(g: &mut GameState, t: Subtype) -> ObjectId {
    let d = CardDefinitionBuilder::new(CardId::new(), "Witness")
        .card_types(vec![Creature])
        .subtypes(vec![t])
        .power_toughness(PowerToughness::fixed(2, 2))
        .build();
    place(g, &d, A, BF)
}
use Target::{Object as O, Player as P};
use ironsmith::game_loop::{execute_combat_damage_step, queue_combat_damage_triggers};
fn setup(c: &Case) -> GameState {
    let mut g = game();
    for f in &c.faces {
        g.register_linked_face_definition(f);
    }
    g
}
fn combat(g: &mut GameState, x: ObjectId, p: PlayerId) -> TriggerQueue {
    let mut co = CombatState::default();
    co.attackers.push(ironsmith::AttackerInfo {
        creature: x,
        target: AttackTarget::Player(p),
    });
    g.turn.phase = Phase::Combat;
    g.turn.step = Some(Step::CombatDamage);
    g.combat = Some(co.clone());
    let ev = execute_combat_damage_step(g, &co, false);
    let mut q = TriggerQueue::new();
    queue_combat_damage_triggers(g, &ev, &mut q);
    q
}
const C: PlayerId = PlayerId(2);
fn modal(g: &mut GameState, d: &CardDefinition, m: &[usize], t: Vec<Target>) {
    let id = place(g, d, A, Zone::Stack);
    let mut e = StackEntry::new(id, A).with_chosen_modes(Some(m.to_vec()));
    let r = ironsmith::game_loop::extract_target_requirements_from_program_with_modes(
        g,
        d.spell_effect.as_ref().unwrap(),
        A,
        Some(id),
        Some(m),
    );
    e.target_assignments = ironsmith::game_loop::build_target_assignments(&r, &t, 0).unwrap();
    e.targets = t;
    g.push_to_stack(e);
}
fn multiple(g: &mut GameState, ids: &[ObjectId]) -> TriggerQueue {
    g.turn.phase = Phase::Combat;
    g.turn.step = Some(Step::DeclareAttackers);
    g.mark_combat_phase_started();
    let mut q = TriggerQueue::new();
    let mut co = CombatState::default();
    let mut ds = vec![];
    for &x in ids {
        g.remove_summoning_sickness(x);
        ds.push(AttackerDeclaration {
            creature: x,
            target: AttackTarget::Player(B),
        });
    }
    ironsmith::apply_attacker_declarations(g, &mut co, &mut q, &ds).unwrap();
    g.combat = Some(co);
    q
}
fn simultaneous(g: &mut GameState, x: ObjectId, y: ObjectId, other: bool) -> TriggerQueue {
    let mut co = CombatState::default();
    for (id, p) in [(x, B), (y, if other { C } else { B })] {
        co.attackers.push(ironsmith::AttackerInfo {
            creature: id,
            target: AttackTarget::Player(p),
        });
    }
    g.turn.phase = Phase::Combat;
    g.turn.step = Some(Step::CombatDamage);
    g.combat = Some(co.clone());
    let e = execute_combat_damage_step(g, &co, false);
    let mut q = TriggerQueue::new();
    queue_combat_damage_triggers(g, &e, &mut q);
    q
}
fn boros(c: &Case) {
    for alt in [false, true] {
        let mut g = if c.id == 7978 { three() } else { game() };
        match c.id {
            7977 | 7978 => {
                let s = place(&mut g, &c.def, A, BF);
                let x = test(&mut g, A, Creature);
                let y = test(&mut g, A, Creature);
                for i in [x, y, s] {
                    g.remove_summoning_sickness(i);
                }
                g.turn.phase = Phase::Combat;
                g.turn.step = Some(Step::BeginCombat);
                g.mark_combat_phase_started();
                struct Both(ObjectId, ObjectId);
                impl DecisionMaker for Both {
                    fn decide_targets(&mut self, _: &GameState, _: &TargetsContext) -> Vec<Target> {
                        vec![O(self.0), O(self.1)]
                    }
                }
                let mut q = TriggerQueue::new();
                ironsmith::generate_and_queue_step_triggers(&mut g, &mut q);
                put_triggers_on_stack_with_dm(&mut g, &mut q, &mut Both(x, y)).unwrap();
                assert_eq!(g.stack[0].targets, vec![O(x), O(y)]);
                if c.id == 7977 {
                    remove(&mut g, if alt { x } else { y });
                }
                solve(&mut g);
                g.turn.step = Some(Step::DeclareAttackers);
                if c.id == 7977 && alt {
                    assert!(!super::myriad::attacks(&g, &[(y, B)]));
                    assert!(super::myriad::attacks(&g, &[]));
                } else {
                    assert!(!super::myriad::attacks(&g, &[]));
                    let p = if alt { C } else { B };
                    assert!(super::myriad::attacks(&g, &[(x, p)]));
                    if c.id == 7978 {
                        assert!(!super::myriad::attacks(&g, &[(x, p), (y, B)]));
                    }
                }
            }
            7983 => {
                let x = test(&mut g, A, Artifact);
                let y = test(&mut g, B, Creature);
                modal(&mut g, &c.def, &[1], vec![]);
                if alt {
                    g.set_current_controller(y, A).unwrap();
                }
                solve(&mut g);
                if !alt {
                    g.set_current_controller(y, A).unwrap();
                }
                assert!(g.object_has_ability(x, &StaticAbility::indestructible()));
                assert_eq!(
                    g.object_has_ability(y, &StaticAbility::indestructible()),
                    alt
                );
            }
            7988 => {
                let x = place(&mut g, &named("Vampire Nighthawk"), B, BF);
                g.turn.active_player = B;
                g.turn.phase = Phase::Combat;
                g.turn.step = Some(Step::DeclareAttackers);
                let mut co = CombatState::default();
                co.attackers.push(ironsmith::AttackerInfo {
                    creature: x,
                    target: AttackTarget::Player(A),
                });
                g.combat = Some(co.clone());
                spell(&mut g, c, vec![O(x)]);
                let id = g.stack[0].object_id;
                let mana = &mut g.object_mut(id).unwrap().mana_spent_to_cast;
                mana.add(ironsmith::ManaSymbol::White, 1);
                mana.add(
                    if alt {
                        ironsmith::ManaSymbol::Red
                    } else {
                        ironsmith::ManaSymbol::Colorless
                    },
                    2,
                );
                solve(&mut g);
                assert_eq!(g.player(B).unwrap().life, if alt { 18 } else { 20 });
                execute_combat_damage_step(&mut g, &co, false);
                assert_eq!(g.player(A).unwrap().life, 20);
            }
            7997 => {
                let s = place(&mut g, &c.def, A, BF);
                let x = test(&mut g, B, Creature);
                let y = test(&mut g, B, Creature);
                let n = if alt { 7 } else { 2 };
                direct(
                    &mut g,
                    x,
                    Effect::deal_damage(n, ChooseSpec::SpecificObject(s)),
                );
                sba(&mut g);
                assert_eq!(g.battlefield.contains(&s), !alt);
                let mut q = pend(&mut g);
                put_triggers_on_stack_with_dm(&mut g, &mut q, &mut Aim(y)).unwrap();
                solve(&mut g);
                assert_eq!(g.damage_on(y), n as u32);
            }
            8000 | 8002 => {
                let s = place(&mut g, &c.def, A, BF);
                let x = test(&mut g, A, Creature);
                let y = test(&mut g, A, Creature);
                let z = place(&mut g, &named("Ornithopter"), A, L);
                let k = g.object(z).unwrap().stable_id;
                let q = multiple(&mut g, &[s, x, y]);
                filtered(&mut g, q, s, 1);
                solve(&mut g);
                let v = g.find_object_by_stable_id(k).unwrap();
                assert!(g.exile.contains(&v));
                for t in [s, x, y] {
                    remove(&mut g, t);
                }
                g.combat = None;
                g.turn.phase = Phase::NextMain;
                g.turn.step = None;
                g.turn.priority_player = Some(A);
                assert!(offered(&g, v).is_some());
                if c.id == 8000 {
                    g.next_turn();
                    g.next_turn();
                    let ids: Vec<_> = (0..if alt { 3 } else { 2 })
                        .map(|_| test(&mut g, A, Creature))
                        .collect();
                    multiple(&mut g, &ids);
                    g.combat = None;
                    g.turn.phase = Phase::NextMain;
                    g.turn.step = None;
                    g.turn.priority_player = Some(A);
                    assert_eq!(offered(&g, v).is_some(), alt);
                }
            }
            8008 => {
                // Borrowed Grace itself has no targets. Use a targeted escalate spell for the fizzle branch.
                let x = test(&mut g, A, Creature);
                modal(&mut g, &c.def, &[0, 1], vec![]);
                solve(&mut g);
                stats(&g, x, 5, 8);
                let y = test(&mut g, A, Creature);
                let z = test(&mut g, B, Creature);
                g.tap(y);
                g.tap(z);
                modal(&mut g, &named("Blessed Alliance"), &[1], vec![O(y), O(z)]);
                remove(&mut g, z);
                if alt {
                    remove(&mut g, y);
                }
                let invalid =
                    ironsmith::game_loop::validate_stack_entry_targets(&g, g.stack.last().unwrap())
                        .unwrap()
                        .2;
                assert_eq!(invalid, alt);
                solve(&mut g);
                if !alt {
                    assert!(!g.is_tapped(y));
                }
            }
            _ => unreachable!(),
        }
    }
}
fn bottle(c: &Case) {
    for alt in [false, true] {
        let mut g = if c.id == 8072 { three() } else { setup(c) };
        let mut dm = Pick::default();
        match c.id {
            8066 => {
                let s = place(&mut g, &c.def, A, BF);
                fund(&mut g, "1");
                let a = activate_action(&g, s).unwrap();
                act(&mut g, A, a, &mut First).unwrap();
                assert!(tokens(&g).is_empty());
                assert!(!g.battlefield.contains(&s));
                assert_eq!(g.player(A).unwrap().life, 20);
                g.force_next_coin_flip(if alt {
                    ironsmith_core::CoinFace::Heads
                } else {
                    ironsmith_core::CoinFace::Tails
                });
                solve(&mut g);
                assert_eq!(tokens(&g).len(), usize::from(alt));
                assert_eq!(g.player(A).unwrap().life, if alt { 20 } else { 15 });
            }
            8071 => {
                let s = place(&mut g, &c.def, if alt { A } else { B }, BF);
                let x = place(&mut g, &named("Loxodon Smiter"), B, H);
                let k = g.object(x).unwrap().stable_id;
                g.turn.active_player = B;
                at(&mut g, Step::Upkeep);
                assert_eq!(g.stack[0].object_id, s);
                assert_eq!(g.stack[0].controller, if alt { A } else { B });
                solve(&mut g);
                let y = g.find_object_by_stable_id(k).unwrap();
                assert_eq!(g.object(y).unwrap().zone, if alt { BF } else { GY });
            }
            8072 => {
                for d in &c.faces {
                    g.register_linked_face_definition(d);
                }
                let s = enter(&mut g, &c.faces[0], A);
                use ironsmith::special_actions::{RoomDoor, SpecialAction, perform};
                fund(&mut g, "9uuu");
                perform(
                    SpecialAction::UnlockRoomDoor {
                        room_id: s,
                        door: RoomDoor::Linked,
                    },
                    &mut g,
                    A,
                    &mut First,
                )
                .unwrap();
                assert_eq!(g.current_name(s).as_deref(), Some("Locker Room"));
                let x = test(&mut g, A, Creature);
                let y = test(&mut g, A, Creature);
                fill(&mut g, A, L, 3);
                let q = simultaneous(&mut g, x, y, alt);
                let n = 1 + usize::from(alt);
                filtered(&mut g, q, s, n);
                while !g.stack.is_empty() {
                    solve(&mut g);
                }
                assert_eq!(g.player(A).unwrap().hand.len(), n);
            }
            8095 => {
                let s = place(&mut g, &c.def, A, BF);
                let x = test(&mut g, B, Creature);
                let y = test(&mut g, B, Creature);
                g.add_counters(y, PLUS, 1).unwrap();
                stage(&mut g, s, true, 0, vec![]);
                assert!(g.stack[0].targets.is_empty());
                if alt {
                    g.add_counters(x, PLUS, 2).unwrap();
                }
                solve(&mut g);
                assert_eq!(g.battlefield.contains(&x), alt);
                assert_eq!(g.battlefield.contains(&y), !alt);
                assert_eq!(g.player(B).unwrap().hand.len(), 1);
            }
            8099 => {
                let x = if alt {
                    put(&mut g, "Grizzly Bears")
                } else {
                    test(&mut g, A, Creature)
                };
                fill(&mut g, A, GY, 2);
                let d = c
                    .faces
                    .iter()
                    .find(|d| d.card.name == "Bound")
                    .unwrap_or(&c.def);
                let id = place(&mut g, d, A, Zone::Stack);
                let key = g.object(id).unwrap().stable_id;
                g.push_to_stack(StackEntry::new(id, A));
                assert!(g.battlefield.contains(&x));
                choose(&mut g, &mut dm);
                assert!(!g.battlefield.contains(&x));
                assert_eq!(g.player(A).unwrap().hand.len(), usize::from(alt));
                assert!(g.exile.contains(&g.find_object_by_stable_id(key).unwrap()));
            }
            8121 => {
                let s = place(&mut g, &c.def, A, BF);
                let x = test(&mut g, A, Creature);
                let y = test(&mut g, A, Creature);
                if alt {
                    let a = place(&mut g, &named("Blossombind"), B, BF);
                    attach(&mut g, a, x);
                }
                g.set_saddled_until_end_of_turn(s);
                let (co, q) = declare(&mut g, s);
                g.combat = Some(co);
                filtered(&mut g, q, s, 1);
                solve(&mut g);
                assert_eq!(g.counter_count(x, PLUS), u32::from(!alt));
                assert_eq!(g.counter_count(y, PLUS), 1);
                // Current Oracle refers to "each other creature", excluding the Mount.
                assert_eq!(g.counter_count(s, PLUS), 0);
                assert_eq!(g.player(A).unwrap().life, 22);
            }
            8133 => {
                let s = place(&mut g, &c.def, A, BF);
                let x = test(&mut g, A, Creature);
                fund(&mut g, "1g");
                let a = activate_action(&g, s).unwrap();
                act(&mut g, A, a, &mut Aim(x)).unwrap();
                assert_eq!(g.stack[0].chosen_modes, Some(vec![0]));
                if alt {
                    remove(&mut g, x);
                }
                solve(&mut g);
                assert_eq!(g.player(A).unwrap().life, 20);
                if !alt {
                    assert_eq!(g.counter_count(x, PLUS), 1);
                }
            }
            8147 => {
                let s = place(&mut g, &c.def, A, BF);
                put(&mut g, "Doubling Season");
                let x = test(&mut g, A, Creature);
                direct(&mut g, s, Effect::tap(ChooseSpec::SpecificObject(s)));
                triggers(&mut g, s, 1);
                solve(&mut g);
                let y = test(&mut g, A, Creature);
                for (i, z) in [x, y].into_iter().enumerate() {
                    dm.last = (i == 0) == alt;
                    g.push_to_stack(StackEntry::ability(
                        s,
                        A,
                        vec![Effect::put_counters(PLUS, 1, ChooseSpec::SpecificObject(z))],
                    ));
                    choose(&mut g, &mut dm);
                }
                let mut totals = [g.counter_count(x, PLUS), g.counter_count(y, PLUS)];
                totals.sort();
                assert_eq!(totals, [3, 4]);
            }
            _ => unreachable!(),
        }
    }
}
struct Brago(Vec<ObjectId>, Option<ObjectId>);
impl DecisionMaker for Brago {
    fn decide_targets(&mut self, _: &GameState, c: &TargetsContext) -> Vec<Target> {
        let legal = &c.requirements[0].legal_targets;
        if let Some(d) = self.1 {
            assert!(!legal.contains(&O(d)));
        }
        assert!(self.0.iter().all(|&o| legal.contains(&O(o))));
        self.0.iter().copied().map(O).collect()
    }
}
fn brago(c: &Case) {
    for alt in [false, true] {
        let mut g = if matches!(c.id, 8165 | 8208 | 8209) {
            three()
        } else {
            setup(c)
        };
        let mut dm = Pick::default();
        match c.id {
            8151 => {
                let s = place(&mut g, &c.def, A, BF);
                let y = creature(&mut g, "Attacker", 1, if alt { 4 } else { 2 });
                let b = test(&mut g, B, Creature);
                let z = test(&mut g, A, Artifact);
                let k = g.object(z).unwrap().stable_id;
                let mut co = CombatState::default();
                for x in [s, y] {
                    co.attackers.push(ironsmith::AttackerInfo {
                        creature: x,
                        target: AttackTarget::Player(B),
                    });
                }
                co.blockers.insert(y, vec![b]);
                co.blocked_attackers.insert(y);
                co.block_declaration_complete = true;
                g.turn.phase = Phase::Combat;
                g.turn.step = Some(Step::CombatDamage);
                g.combat = Some(co.clone());
                let e = execute_combat_damage_step(&mut g, &co, false);
                let mut q = TriggerQueue::new();
                queue_combat_damage_triggers(&mut g, &e, &mut q);
                sba(&mut g);
                assert_eq!(g.battlefield.contains(&y), alt);
                let mut choose = if alt {
                    Brago(vec![z, y], None)
                } else {
                    Brago(vec![z], Some(y))
                };
                put_triggers_on_stack_with_dm(&mut g, &mut q, &mut choose).unwrap();
                solve(&mut g);
                let returned = g.find_object_by_stable_id(k).unwrap();
                assert_ne!(returned, z);
                assert!(g.battlefield.contains(&returned));
                assert_eq!(g.turn.step, Some(Step::CombatDamage));
            }
            8152 => {
                let s = place(&mut g, &c.def, A, BF);
                let x = test(&mut g, A, Creature);
                let a = put(&mut g, "Pacifism");
                attach(&mut g, a, x);
                let k = g.object(a).unwrap().stable_id;
                let y = if alt {
                    let y = test(&mut g, B, Creature);
                    change(
                        &mut g,
                        y,
                        Modification::AddAbility(StaticAbility::hexproof()),
                    );
                    Some(y)
                } else {
                    None
                };
                let mut q = combat(&mut g, s, B);
                put_triggers_on_stack_with_dm(&mut g, &mut q, &mut Brago(vec![a, x, s], None))
                    .unwrap();
                if let Some(v) = y {
                    resolve_stack_entry_with(&mut g, &mut Aim(v))
                        .unwrap()
                        .expect_complete();
                } else {
                    solve(&mut g);
                }
                let z = g.find_object_by_stable_id(k).unwrap();
                if let Some(v) = y {
                    assert_eq!(
                        g.object(z).unwrap().attached_to,
                        Some(AttachmentTarget::Object(v))
                    );
                } else {
                    assert!(g.exile.contains(&z));
                }
            }
            8160 => {
                let s = enter(&mut g, &c.def, A);
                let x = put(
                    &mut g,
                    if alt {
                        "Silkbind Faerie"
                    } else {
                        "Shivan Dragon"
                    },
                );
                g.remove_summoning_sickness(x);
                fund(&mut g, "3uwr");
                if alt {
                    g.tap(x);
                }
                assert!(activate_action(&g, x).is_some());
                g.untap(x);
                activate(&mut g, s, 0, Some(x));
                assert!(g.is_tapped(x));
                assert!(activate_action(&g, x).is_none());
                direct(&mut g, s, Effect::untap(ChooseSpec::SpecificObject(x)));
                if alt {
                    g.tap(x);
                }
                assert!(activate_action(&g, x).is_some());
            }
            8161 => {
                let s = place(&mut g, &c.faces[1], A, BF);
                let k = g.object(s).unwrap().stable_id;
                fill(&mut g, A, L, 6);
                if alt {
                    test(&mut g, A, Artifact);
                }
                activate(&mut g, s, 0, None);
                let y = g.find_object_by_stable_id(k).unwrap();
                assert_eq!(g.player(A).unwrap().library.iter().rev().nth(2), Some(&y));
                assert_eq!(g.current_name(y).as_deref(), Some("Braided Net"));
                assert_eq!(g.player(A).unwrap().hand.len(), 1 + usize::from(alt));
            }
            8165 => {
                let dual = put(&mut g, "Ornithopter");
                let s = place(&mut g, &c.def, A, BF);
                let x = test(&mut g, B, Creature);
                let y = test(&mut g, C, if alt { Enchantment } else { Artifact });
                fill(&mut g, A, L, 3);
                at(&mut g, Step::End);
                assert_eq!(g.stack[0].object_id, s);
                struct Sacrifice(ObjectId);
                impl DecisionMaker for Sacrifice {
                    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
                        c.can_accept
                    }
                    fn decide_objects(
                        &mut self,
                        _: &GameState,
                        c: &SelectObjectsContext,
                    ) -> Vec<ObjectId> {
                        if c.player == A {
                            assert!(c.candidates.iter().any(|o| o.id == self.0 && o.legal));
                            return vec![self.0];
                        }
                        c.candidates
                            .iter()
                            .filter(|o| o.legal)
                            .take(1)
                            .map(|o| o.id)
                            .collect()
                    }
                }
                resolve_stack_entry_with(&mut g, &mut Sacrifice(dual))
                    .unwrap()
                    .expect_complete();
                assert!(
                    !g.battlefield.contains(&dual),
                    "A sacrifices the artifact creature"
                );
                assert!(
                    !g.battlefield.contains(&x),
                    "B must be offered a creature sacrifice"
                );
                assert_eq!(g.battlefield.contains(&y), alt);
                assert_eq!(g.player(C).unwrap().life, if alt { 18 } else { 20 });
                assert_eq!(g.player(A).unwrap().hand.len(), usize::from(alt));
            }
            8194 | 8197 => {
                let s = place(&mut g, &c.def, A, BF);
                g.add_counters(s, CounterType::Charge, 1).unwrap();
                let removed = c.id == 8194;
                let (one, two) = if alt {
                    ("Opt", "Think Twice")
                } else {
                    ("Think Twice", "Opt")
                };
                place(&mut g, &named(one), A, H);
                place(&mut g, &named(two), A, H);
                let alt = removed;
                fund(&mut g, "1");
                let a = activate_action(&g, s).unwrap();
                act(&mut g, A, a, &mut First).unwrap();
                if alt {
                    remove(&mut g, s);
                }
                choose(&mut g, &mut dm);
                if !alt {
                    assert_eq!(g.counter_count(s, CounterType::Charge), 2);
                }
                assert_eq!(
                    g.stack.len(),
                    1,
                    "must offer the eligible spell, source removed={alt}"
                );
                assert_eq!(
                    g.current_name(g.stack[0].object_id).as_deref(),
                    Some(if alt { "Opt" } else { "Think Twice" })
                );
            }
            8199 => {
                fill(&mut g, A, L, 3);
                if alt {
                    fill(&mut g, B, H, 1);
                }
                spell(&mut g, c, vec![P(B)]);
                let invalid =
                    ironsmith::game_loop::validate_stack_entry_targets(&g, g.stack.last().unwrap())
                        .unwrap()
                        .2;
                assert!(!invalid);
                solve(&mut g);
                assert!(g.player(B).unwrap().hand.is_empty());
                assert_eq!(g.player(A).unwrap().hand.len(), 1);
            }
            8208 | 8209 => {
                let s = place(&mut g, &c.def, A, BF);
                if alt {
                    place(&mut g, &named("Blightbeetle"), B, BF);
                }
                fill(&mut g, A, H, 2);
                direct(&mut g, s, Effect::discard(1));
                triggers(&mut g, s, 1);
                solve(&mut g);
                assert_eq!(g.counter_count(s, PLUS), u32::from(!alt));
                for p in [B, C] {
                    assert_eq!(g.player(p).unwrap().life, 19);
                }
            }
            _ => unreachable!(),
        }
    }
}
fn brass(c: &Case) {
    for alt in [false, true] {
        let mut g = setup(c);
        let mut dm = Pick::default();
        match c.id {
            8248 => {
                place(&mut g, &c.def, A, BF);
                let x = place(
                    &mut g,
                    &named("Mist-Cloaked Herald"),
                    if alt { B } else { A },
                    GY,
                );
                let k = g.object(x).unwrap().stable_id;
                spell_named(&mut g, "Reanimate", vec![O(x)]);
                let y = g.find_object_by_stable_id(k).unwrap();
                assert_eq!(g.current_controller(y), Some(A));
                assert_eq!(g.counter_count(y, PLUS), 1);
                assert!(g.object_has_ability(y, &StaticAbility::trample()));
            }
            8289 => {
                let s = place(&mut g, &c.def, A, BF);
                let x = test(&mut g, B, Creature);
                let n = if alt { 3 } else { 6 };
                direct(
                    &mut g,
                    x,
                    Effect::deal_damage(n, ChooseSpec::SpecificObject(s)),
                );
                sba(&mut g);
                assert!(g.battlefield.contains(&s));
                triggers(&mut g, s, 1);
                solve(&mut g);
                assert_eq!(g.player(B).unwrap().life, 20 - n);
            }
            8304 | 8306 | 8316 => {
                let s = place(&mut g, &c.faces[1], A, BF);
                let n = if alt { 3 } else { 2 };
                if c.id == 8304 {
                    put(&mut g, "Sphere of Resistance");
                }
                let low = place(
                    &mut g,
                    &named(if alt {
                        "Centaur Courser"
                    } else {
                        "Grizzly Bears"
                    }),
                    A,
                    L,
                );
                let k = g.object(low).unwrap().stable_id;
                let high = place(
                    &mut g,
                    &named(if alt { "Hill Giant" } else { "Centaur Courser" }),
                    A,
                    L,
                );
                let kh = g.object(high).unwrap().stable_id;
                let id = place(&mut g, &named("Stonecoil Serpent"), A, H);
                let key = g.object(id).unwrap().stable_id;
                ironsmith::special_actions::perform_activate_mana_ability(
                    &mut g, A, s, 0, &mut First,
                )
                .unwrap();
                fund(
                    &mut g,
                    if c.id == 8304 {
                        if alt { "3" } else { "2" }
                    } else if alt {
                        "2"
                    } else {
                        "1"
                    },
                );
                dm.number = n;
                let a = offered(&g, id).unwrap();
                act(&mut g, A, a, &mut dm).unwrap();
                let spell = g.find_object_by_stable_id(key).unwrap();
                assert_eq!(g.stack[0].object_id, spell);
                assert_eq!(g.stack[0].x_value, Some(n));
                assert_eq!(g.stack.len(), 2);
                assert_eq!(g.stack[1].object_id, s);
                choose(&mut g, &mut dm);
                let chosen = g.find_object_by_stable_id(k).unwrap();
                assert!(
                    g.player(A).unwrap().hand.contains(&chosen)
                        || g.stack.iter().any(|e| e.object_id == chosen)
                );
                assert!(
                    g.player(A)
                        .unwrap()
                        .library
                        .contains(&g.find_object_by_stable_id(kh).unwrap())
                );
                assert_eq!(g.stack[0].object_id, spell);
            }
            8334 => {
                let s = place(&mut g, &c.def, A, BF);
                let p = g.current_power(s).unwrap();
                let t = g.current_toughness(s).unwrap();
                test(&mut g, A, Artifact);
                let y = test(&mut g, A, Artifact);
                if !alt {
                    remove(&mut g, y);
                }
                let (co, q) = declare(&mut g, s);
                g.combat = Some(co);
                filtered(&mut g, q, s, usize::from(alt));
                if alt {
                    remove(&mut g, y);
                    solve(&mut g);
                }
                stats(&g, s, p + 2 * i32::from(alt), t + i32::from(alt));
            }
            _ => unreachable!(),
        }
    }
}
fn breaks(c: &Case) {
    for alt in [false, true] {
        let mut g = if matches!(c.id, 8446 | 8447) {
            three()
        } else {
            game()
        };
        let mut dm = Pick::default();
        match c.id {
            8371 => {
                let x = test(&mut g, B, Creature);
                let y = test(&mut g, A, Creature);
                let blue = put(&mut g, "Merfolk of the Pearl Trident");
                let z = place(&mut g, &c.def, A, H);
                let k = g.object(z).unwrap().stable_id;
                if alt {
                    fund(&mut g, "9uuu");
                    let a = offered(&g, z).unwrap();
                    act(&mut g, A, a, &mut First).unwrap();
                    solve(&mut g);
                } else {
                    g.move_object_by_effect(z, BF).unwrap();
                }
                let s = g.find_object_by_stable_id(k).unwrap();
                triggers(&mut g, s, usize::from(alt));
                if alt {
                    solve(&mut g);
                }
                assert!(!g.is_tapped(blue));
                for t in [x, y] {
                    assert_eq!(g.is_tapped(t), alt);
                }
            }
            8395 | 8396 => {
                let x = place(&mut g, &named("Jace Beleren"), B, BF);
                let y = place(&mut g, &named("Serra Angel"), B, BF);
                spell(&mut g, c, vec![P(B)]);
                if alt {
                    remove(&mut g, y);
                }
                solve(&mut g);
                assert_eq!(g.battlefield.contains(&x), !alt);
                assert!(!g.battlefield.contains(&y));
                assert_eq!(g.player(B).unwrap().graveyard.len(), 1);
                assert_eq!(g.player(A).unwrap().life, 22);
            }
            8398 => {
                let x = test(&mut g, A, Creature);
                g.player_mut(A).unwrap().life = if alt { 10 } else { 4 };
                spell(&mut g, c, vec![]);
                g.player_mut(A).unwrap().life = if alt { 5 } else { 6 };
                solve(&mut g);
                g.player_mut(A).unwrap().life = if alt { 10 } else { 4 };
                assert_eq!(
                    g.object_has_ability(x, &StaticAbility::indestructible()),
                    alt
                );
                stats(&g, x, 4, 7);
            }
            8405 | 8406 => {
                put(&mut g, "Rest in Peace");
                fill(&mut g, A, L, 3);
                let mut d = named("Glorious Anthem");
                d.card.is_token = c.id == 8405;
                let x = place(&mut g, &d, if c.id == 8405 { B } else { A }, BF);
                if alt {
                    change(
                        &mut g,
                        x,
                        Modification::AddAbility(StaticAbility::indestructible()),
                    );
                }
                spell(&mut g, c, vec![O(x)]);
                solve(&mut g);
                assert_eq!(g.battlefield.contains(&x), alt);
                assert_eq!(g.player(A).unwrap().hand.len(), usize::from(!alt));
                assert!(g.player(B).unwrap().graveyard.is_empty());
            }
            8446 | 8447 => {
                let s = place(&mut g, &c.def, A, BF);
                let y = sub(&mut g, Subtype::Pirate);
                let z = place(&mut g, &named("Bone Splinters"), B, L);
                let k = g.object(z).unwrap().stable_id;
                fill(&mut g, C, L, 1);
                let q = simultaneous(&mut g, s, y, alt);
                stack(&mut g, q);
                while !g.stack.is_empty() {
                    choose(&mut g, &mut dm);
                }
                assert_eq!(g.exile.len(), 1 + usize::from(alt));
                assert_eq!(g.player(C).unwrap().library.len(), usize::from(!alt));
                let card = g.find_object_by_stable_id(k).unwrap();
                assert!(g.exile.contains(&card));
                if c.id == 8446 {
                    continue;
                }
                g.turn.phase = Phase::NextMain;
                g.turn.step = None;
                g.combat = None;
                g.turn.priority_player = Some(A);
                assert!(offered(&g, card).is_none());
                fund(&mut g, "b");
                let victim = test(&mut g, B, Creature);
                let a = offered(&g, card).expect("must be castable for black and a sacrifice");
                act(&mut g, A, a, &mut Aim(victim)).unwrap();
                assert_eq!(
                    g.battlefield.iter().filter(|&&v| v == s || v == y).count(),
                    1
                );
                assert_eq!(g.player(A).unwrap().mana_pool.total(), 0);
                solve(&mut g);
                assert!(!g.battlefield.contains(&victim));
            }
            _ => unreachable!(),
        }
    }
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "boros" => boros(c),
        "bottle" => bottle(c),
        "brago" => brago(c),
        "brass" => brass(c),
        "breaks" => breaks(c),
        _ => unreachable!(),
    }
}
