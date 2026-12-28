//! Birgi through Blizzard Specter.
use super::myriad::{act, fund};
use super::*;
use ironsmith::{
    AbilityKind, AttackTarget, AttackerDeclaration,
    CardType::*,
    CombatState, DecisionMaker, LegalAction, ObjectKind, StackEntry, StaticAbility, Step, Subtype,
    Target, TriggerEvent, TriggerQueue, Until,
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
fn die(g: &mut GameState, x: ObjectId) {
    g.move_object_by_effect(x, GY).unwrap();
}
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
fn birth(c: &Case) {
    for alt in [false, true] {
        let mut g = setup(c);
        let mut dm = Pick::default();
        match c.id {
            6415 => {
                let s = place(&mut g, &c.faces[1], A, BF);
                let x = place(&mut g, &named("Ornithopter"), A, H);
                let k = g.object(x).unwrap().stable_id;
                for _ in 0..2 {
                    place(&mut g, &named("Ornithopter"), A, L);
                }
                if alt {
                    put(&mut g, "Rest in Peace");
                }
                let a = activate_action(&g, s).unwrap();
                act(&mut g, A, a, &mut First).unwrap();
                solve(&mut g);
                g.turn.priority_player = Some(A);
                let y = g.find_object_by_stable_id(k).unwrap();
                assert_eq!(
                    g.object(y).unwrap().zone,
                    if alt { Zone::Exile } else { GY }
                );
                assert!(offered(&g, y).is_none());
                assert_eq!(
                    g.exile
                        .iter()
                        .filter(|&&v| offered(&g, v).is_some())
                        .count(),
                    2
                );
            }
            6432 | 6434 => {
                let s = place(&mut g, &c.def, A, BF);
                let d = if alt {
                    named("Grizzly Bears")
                } else {
                    CardDefinitionBuilder::new(CardId::new(), "Scout")
                        .card_types(vec![Creature])
                        .power_toughness(PowerToughness::fixed(1, 1))
                        .build()
                };
                if alt {
                    let original = place(&mut g, &d, B, BF);
                    direct(
                        &mut g,
                        s,
                        Effect::create_token_copy(ChooseSpec::SpecificObject(original)),
                    );
                } else {
                    direct(&mut g, s, Effect::create_tokens(d, 1));
                }
                let t = tokens(&g)[0];
                let right = if alt {
                    "Centaur Courser"
                } else {
                    "Llanowar Elves"
                };
                place(&mut g, &named("Grizzly Bears"), A, L);
                place(&mut g, &named(right), A, L);
                fund(&mut g, "1g");
                let a = activate_action(&g, s).unwrap();
                act(&mut g, A, a, &mut Aim(t)).unwrap();
                assert!(!g.battlefield.contains(&t));
                choose(&mut g, &mut dm);
                assert!(
                    g.battlefield
                        .iter()
                        .any(|&x| g.object(x).unwrap().name == right)
                );
            }
            6439 | 6441 => {
                place(&mut g, &c.def, A, BF);
                let x = put(&mut g, "Grizzly Bears");
                let z = place(&mut g, &named("Centaur Courser"), A, L);
                let k = g.object(z).unwrap().stable_id;
                fill(&mut g, A, L, 6);
                let orig = g.player(A).unwrap().library.clone();
                at(&mut g, Step::End);
                assert_eq!(g.stack.len(), 1);
                if alt {
                    remove(&mut g, x);
                }
                choose(&mut g, &mut dm);
                if alt {
                    assert_eq!(g.player(A).unwrap().library, orig);
                } else {
                    assert!(!g.battlefield.contains(&x));
                    assert!(
                        g.battlefield
                            .contains(&g.find_object_by_stable_id(k).unwrap())
                    );
                }
            }
            6449 => {
                let s = place(&mut g, &c.def, A, BF);
                let x = place(&mut g, &named("Adeline, Resplendent Cathar"), A, GY);
                let (co, q) = declare(&mut g, s);
                g.combat = Some(co);
                filtered(&mut g, q, s, 1);
                if alt {
                    dm.limit = Some(0);
                }
                choose(&mut g, &mut dm);
                assert_eq!(g.player(A).unwrap().graveyard.contains(&x), alt);
                assert!(pend(&mut g).entries.is_empty());
                assert_eq!(g.combat.as_ref().unwrap().attackers.len(), 1);
            }
            6452 => {
                if alt {
                    let a = put(&mut g, "Arcane Adaptation");
                    g.set_chosen_subtype(a, Subtype::Angel);
                }
                let s = enter(&mut g, &c.def, A);
                triggers(&mut g, s, usize::from(alt));
                if alt {
                    solve(&mut g);
                }
                assert_eq!(g.player(A).unwrap().life, if alt { 24 } else { 20 });
                die(&mut g, s);
                triggers(&mut g, s, usize::from(alt));
                if alt {
                    solve(&mut g);
                    assert_eq!(tokens(&g).len(), 1);
                }
            }
            6459 => {
                let s = place(&mut g, &c.def, A, BF);
                test(&mut g, B, Creature);
                place(&mut g, &named("Bone Splinters"), B, L);
                let q = combat(&mut g, s, B);
                filtered(&mut g, q, s, 1);
                if alt {
                    remove(&mut g, s);
                }
                choose(&mut g, &mut dm);
                assert_eq!(g.stack.len(), usize::from(!alt));
                assert_eq!(g.player(A).unwrap().life, if alt { 20 } else { 19 });
                assert!(!g.battlefield.contains(&s));
            }
            _ => unreachable!(),
        }
    }
}
fn bitter(c: &Case) {
    for alt in [false, true] {
        let mut g = setup(c);
        let mut dm = Pick::default();
        match c.id {
            6492..=6495 => {
                let n = if c.id == 6494 {
                    if alt { 3 } else { 2 }
                } else {
                    1
                };
                for _ in 0..n {
                    let s = place(&mut g, &c.def, A, BF);
                    g.set_chosen_players(s, vec![A, B]);
                }
                if c.id == 6493 {
                    let x = test(&mut g, A, Creature);
                    let y = place(&mut g, &named("Decorated Griffin"), B, BF);
                    let e = g
                        .object(y)
                        .unwrap()
                        .abilities
                        .iter()
                        .find_map(|a| {
                            if let AbilityKind::Activated(v) = &a.kind {
                                Some(v.effects.clone())
                            } else {
                                None
                            }
                        })
                        .unwrap();
                    g.push_to_stack(StackEntry::ability(y, B, e));
                    solve(&mut g);
                    let mut co = CombatState::default();
                    co.attackers.push(ironsmith::AttackerInfo {
                        creature: x,
                        target: AttackTarget::Player(B),
                    });
                    g.turn.phase = Phase::Combat;
                    g.turn.step = Some(Step::CombatDamage);
                    g.combat = Some(co.clone());
                    let mut life = [false, true].map(|last| {
                        let mut game = g.clone();
                        let mut pick = Pick {
                            last,
                            ..Default::default()
                        };
                        ironsmith::execute_combat_damage_step_with_dm(
                            &mut game, &co, false, &mut pick,
                        );
                        game.player(B).unwrap().life
                    });
                    life.sort();
                    assert_eq!(life, [15, 16]);
                } else {
                    let x = put(&mut g, "Vampire Nighthawk");
                    let t = test(&mut g, B, Creature);
                    direct(
                        &mut g,
                        x,
                        Effect::deal_damage(
                            2,
                            if alt {
                                ChooseSpec::SpecificPlayer(B)
                            } else {
                                ChooseSpec::SpecificObject(t)
                            },
                        ),
                    );
                    let amount = 2 << n;
                    assert_eq!(g.player(A).unwrap().life, 20 + amount);
                    if alt {
                        assert_eq!(g.player(B).unwrap().life, 20 - amount);
                    } else {
                        assert_eq!(g.damage_on(t), amount as u32);
                    }
                }
            }
            6515 => {
                let s = place(&mut g, &c.def, A, BF);
                let curse = place(&mut g, &named("Curse of the Pierced Heart"), A, L);
                let k = g.object(curse).unwrap().stable_id;
                if alt {
                    let h = put(&mut g, "Runed Halo");
                    g.set_chosen_named_option(h, "Curse of the Pierced Heart".into());
                }
                die(&mut g, s);
                triggers(&mut g, s, 1);
                assert_eq!(g.stack[0].targets, vec![P(A)]);
                choose(&mut g, &mut dm);
                let y = g.find_object_by_stable_id(k).unwrap();
                assert_eq!(g.object(y).unwrap().zone, if alt { L } else { BF });
            }
            6528 => {
                use ironsmith::events::{KeywordActionEvent, KeywordActionKind};
                let x = test(&mut g, B, Creature);
                let y = test(&mut g, B, Creature);
                let a = test(&mut g, A, Artifact);
                if alt {
                    let e = TriggerEvent::new_with_provenance(
                        KeywordActionEvent::new(KeywordActionKind::VisitAttraction, A, a, 1),
                        Default::default(),
                    );
                    g.turn_store.turn_history.record_event(&e, None, None);
                }
                let id = place(&mut g, &c.def, A, H);
                fund(&mut g, "3b");
                let z = offered(&g, id).unwrap();
                struct PickTwo(ObjectId, ObjectId, bool);
                impl DecisionMaker for PickTwo {
                    fn decide_targets(
                        &mut self,
                        _: &GameState,
                        ctx: &TargetsContext,
                    ) -> Vec<Target> {
                        assert_eq!(
                            ctx.requirements
                                .iter()
                                .map(|r| r.max_targets.unwrap_or(10))
                                .sum::<usize>(),
                            if self.2 { 2 } else { 1 }
                        );
                        if self.2 {
                            vec![O(self.0), O(self.1)]
                        } else {
                            vec![O(self.0)]
                        }
                    }
                }
                act(&mut g, A, z, &mut PickTwo(x, y, alt)).unwrap();
                remove(&mut g, a);
                solve(&mut g);
                assert!(!g.battlefield.contains(&x));
                assert_eq!(g.battlefield.contains(&y), !alt);
            }
            6538 => {
                let x = test(&mut g, B, Creature);
                let id = place(&mut g, &c.def, A, Zone::Stack);
                let n = if alt { 5 } else { 4 };
                g.object_mut(id).unwrap().x_value = Some(n);
                g.push_to_stack(StackEntry::new(id, A).with_x(n).with_targets(vec![O(x)]));
                let y = place(&mut g, &named("Grizzly Bears"), A, GY);
                let k = g.object(y).unwrap().stable_id;
                choose(&mut g, &mut dm);
                let z = g.find_object_by_stable_id(k).unwrap();
                assert_eq!(g.battlefield.contains(&z), alt);
                if alt {
                    assert!(g.is_tapped(z));
                }
            }
            6567 => {
                let x = test(&mut g, A, Creature);
                spell(&mut g, c, vec![O(x)]);
                if alt {
                    change(&mut g, x, Modification::AddCardTypes(vec![Artifact]));
                }
                solve(&mut g);
                if !alt {
                    change(&mut g, x, Modification::AddCardTypes(vec![Artifact]));
                }
                let n = if alt { 2 } else { 0 };
                stats(&g, x, 3 + n, 6 + n);
                assert!(g.object_has_ability(x, &StaticAbility::indestructible()));
            }
            6568 | 6573 => {
                let s = place(&mut g, &c.def, A, BF);
                let x = test(&mut g, A, Creature);
                let a = place(
                    &mut g,
                    &named("Bonesplitter"),
                    if c.id == 6568 && alt { B } else { A },
                    BF,
                );
                if c.id == 6568 {
                    assert!(g.set_class_level(s, 3));
                    attach(&mut g, a, x);
                    assert!(g.object_has_ability(x, &StaticAbility::double_strike()));
                    assert!(g.object_has_ability(x, &StaticAbility::haste()));
                } else {
                    assert!(g.set_class_level(s, 2));
                    g.refresh_continuous_state().unwrap();
                    struct Equip(ObjectId, ObjectId);
                    impl DecisionMaker for Equip {
                        fn decide_targets(
                            &mut self,
                            _: &GameState,
                            c: &TargetsContext,
                        ) -> Vec<Target> {
                            assert_eq!(c.requirements.len(), 2);
                            assert!(c.requirements[0].legal_targets.contains(&O(self.0)));
                            assert!(c.requirements[1].legal_targets.contains(&O(self.1)));
                            vec![O(self.0), O(self.1)]
                        }
                    }
                    g.turn.phase = Phase::Combat;
                    g.turn.step = Some(Step::BeginCombat);
                    let mut q = TriggerQueue::new();
                    ironsmith::generate_and_queue_step_triggers(&mut g, &mut q);
                    put_triggers_on_stack_with_dm(&mut g, &mut q, &mut Equip(a, x)).unwrap();
                    assert_eq!(g.stack.len(), 1);
                    if alt {
                        remove(&mut g, x);
                    }
                    choose(&mut g, &mut dm);
                    assert_eq!(
                        g.object(a).unwrap().attached_to,
                        (!alt).then_some(AttachmentTarget::Object(x))
                    );
                }
            }
            _ => unreachable!(),
        }
    }
}
fn blade(c: &Case) {
    for alt in [false, true] {
        let mut g = if c.id <= 6600 { three() } else { setup(c) };
        let mut dm = Pick::default();
        match c.id {
            6596 | 6599 | 6600 => {
                let x = put(
                    &mut g,
                    match c.id {
                        6599 => "Isamaru, Hound of Konda",
                        6600 => "Forest",
                        _ => "Grizzly Bears",
                    },
                );
                if c.id == 6600 {
                    change(&mut g, x, Modification::AddCardTypes(vec![Creature]));
                    g.add_counters(x, PLUS, 2).unwrap();
                }
                let n = if alt && c.id != 6599 { 2 } else { 1 };
                for _ in 0..n {
                    let s = place(&mut g, &c.def, A, BF);
                    attach(&mut g, s, x);
                }
                let (co, q) = declare(&mut g, x);
                g.combat = Some(co);
                assert_eq!(q.entries.len(), n);
                stack(&mut g, q);
                for _ in 0..n {
                    choose(&mut g, &mut dm);
                }
                let copies = tokens(&g);
                assert_eq!(copies.len(), n);
                if c.id == 6599 {
                    let keep = if alt { copies[0] } else { x };
                    assert_eq!(
                        ironsmith::rules::state_based::get_legend_rule_specs(&g).len(),
                        1
                    );
                    ironsmith::rules::state_based::apply_legend_rule_choice(&mut g, keep).unwrap();
                    assert!(g.battlefield.contains(&keep));
                    sba(&mut g);
                    assert_eq!(
                        g.battlefield
                            .iter()
                            .filter(|&&v| g.object(v).unwrap().name == "Isamaru, Hound of Konda")
                            .count(),
                        1
                    );
                } else {
                    assert_eq!(
                        g.combat.as_ref().unwrap().attackers.len(),
                        if c.id == 6600 { 1 } else { 1 + n }
                    );
                    at(&mut g, Step::EndCombat);
                    while !g.stack.is_empty() {
                        solve(&mut g);
                    }
                    assert!(tokens(&g).is_empty());
                }
            }
            6606 => {
                let faces = super::subject(
                    &json!({"route":"delver-of-secrets-insectile-aberration","faces":["Delver of Secrets","Insectile Aberration"]}),
                );
                for d in &faces {
                    g.register_linked_face_definition(d);
                }
                let y = place(&mut g, &faces[0], A, BF);
                if alt {
                    assert!(g.transform_permanent(y).unwrap());
                }
                let x = test(&mut g, A, Creature);
                let s = place(&mut g, &c.def, A, BF);
                attach(&mut g, s, x);
                let mut q = pend(&mut g);
                put_triggers_on_stack_with_dm(&mut g, &mut q, &mut Aim(y)).unwrap();
                choose(&mut g, &mut dm);
                assert_eq!(g.current_name(x), g.current_name(y));
                // A zero-counter Engineered Explosives checks the copiable mana value, unlike the raw object's printed mana cost.
                let bomb = put(&mut g, "Engineered Explosives");
                fund(&mut g, "2");
                let a = activate_action(&g, bomb).unwrap();
                act(&mut g, A, a, &mut dm).unwrap();
                solve(&mut g);
                assert_eq!(g.battlefield.contains(&x), !alt);
                assert!(g.battlefield.contains(&y));
            }
            6631 => {
                let p = if alt { B } else { A };
                let x = place(&mut g, &named("Bygone Colossus"), p, H);
                let y = g.move_object_by_effect(x, Zone::Exile).unwrap();
                let k = g.object(y).unwrap().stable_id;
                let s = enter(&mut g, &c.def, A);
                let mut q = pend(&mut g);
                q.entries.retain(|t| t.source == s);
                dm.last = true;
                put_triggers_on_stack_with_dm(&mut g, &mut q, &mut dm).unwrap();
                assert_eq!(g.stack[0].targets, vec![O(y)]);
                solve(&mut g);
                assert_eq!(
                    g.player(p).unwrap().library.first(),
                    g.find_object_by_stable_id(k).as_ref()
                );
            }
            6655 => {
                let s = place(&mut g, &c.def, A, GY);
                let k = g.object(s).unwrap().stable_id;
                enter(&mut g, &named("Shivan Dragon"), if alt { B } else { A });
                triggers(&mut g, s, 1);
                choose(&mut g, &mut dm);
                let y = g.find_object_by_stable_id(k).unwrap();
                assert!(g.battlefield.contains(&y));
                assert_eq!(g.current_controller(y), Some(A));
            }
            6656 => {
                let s = place(&mut g, &c.def, A, BF);
                let x = place(&mut g, &named("Grizzly Bears"), A, GY);
                let q = combat(&mut g, s, B);
                filtered(&mut g, q, s, 1);
                if alt {
                    remove(&mut g, x);
                } else {
                    place(&mut g, &named("Grizzly Bears"), A, GY);
                }
                solve(&mut g);
                assert_eq!(tokens(&g).len(), if alt { 0 } else { 2 });
            }
            6683 => {
                let d = CardDefinitionBuilder::new(CardId::new(), "Offering")
                    .card_types(vec![Artifact])
                    .mana_cost(ironsmith::ManaCost::from_generic(8))
                    .build();
                place(&mut g, &d, A, BF);
                let x = place(&mut g, &c.def, A, H);
                fund(&mut g, if alt { "rr" } else { "1r" });
                assert_eq!(offered(&g, x).is_some(), alt);
            }
            _ => unreachable!(),
        }
    }
}
struct Split(ObjectId, ObjectId, u32);
impl DecisionMaker for Split {
    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        c.can_accept
    }
    fn decide_targets(&mut self, _: &GameState, c: &TargetsContext) -> Vec<Target> {
        assert!(
            c.requirements
                .iter()
                .any(|r| r.legal_targets.contains(&O(self.0)))
        );
        vec![O(self.0), O(self.1)]
    }
    fn decide_distribute(
        &mut self,
        _: &GameState,
        _: &ironsmith::decisions::context::DistributeContext,
    ) -> Vec<(Target, u32)> {
        vec![(O(self.0), 1), (O(self.1), self.2 - 1)]
    }
}
fn blast(c: &Case) {
    for alt in [false, true] {
        let mut g = setup(c);
        let mut dm = Pick::default();
        match c.id {
            6685 => {
                let s = place(&mut g, &c.def, A, H);
                g.add_player_counters_with_source(A, CounterType::Energy, 6, None, None)
                    .unwrap();
                if alt {
                    let (_, event) = g
                        .remove_player_counters_with_source(A, CounterType::Energy, 2, None, None)
                        .unwrap();
                    g.turn_store.turn_history.record_event(&event, None, None);
                }
                fund(&mut g, "4rr");
                assert_eq!(offered(&g, s).is_some(), alt);
                assert_eq!(
                    g.player(A).unwrap().counter_count(CounterType::Energy),
                    if alt { 4 } else { 6 }
                );
            }
            6690 | 6695 | 6696 => {
                let s = place(&mut g, &c.def, A, BF);
                let x = test(&mut g, B, Creature);
                let y = test(&mut g, B, Creature);
                g.add_player_counters_with_source(A, CounterType::Energy, 6, None, None)
                    .unwrap();
                let (co, q) = declare(&mut g, s);
                g.combat = Some(co);
                filtered(&mut g, q, s, 1);
                assert!(g.stack[0].targets.is_empty());
                choose(&mut g, &mut dm);
                let mut q = pend(&mut g);
                put_triggers_on_stack_with_dm(&mut g, &mut q, &mut Split(x, y, 8)).unwrap();
                assert_eq!(g.stack[0].targets, vec![O(x), O(y)]);
                if matches!(c.id, 6690 | 6695 | 6696) {
                    assert_eq!(
                        g.stack[0].target_distributions.len(),
                        1,
                        "reflexive damage trigger missing division"
                    );
                    assert_eq!(
                        g.stack[0].target_distributions[0].allocations,
                        vec![(O(x), 1), (O(y), 7)]
                    );
                }
                if alt {
                    remove(&mut g, x);
                }
                solve(&mut g);
                assert_eq!(g.damage_on(y), 7);
                if !alt {
                    assert_eq!(g.damage_on(x), 1);
                }
            }
            6703 | 6706 => {
                let s = place(&mut g, &c.def, A, BF);
                let x = enter(&mut g, &named("Ornithopter"), A);
                let y = enter(&mut g, &named("Darksteel Myr"), A);
                assert_eq!(g.counter_count(x, PLUS), 1);
                if alt {
                    g.add_counters(x, PLUS, 2).unwrap();
                }
                let n = g.counter_count(x, PLUS);
                if c.id == 6703 {
                    spell_named(&mut g, "Wrath of God", vec![]);
                    assert!(!g.battlefield.contains(&s));
                } else {
                    g.add_counters(x, CounterType::MinusOneMinusOne, 6).unwrap();
                    sba(&mut g);
                }
                assert!(!g.battlefield.contains(&x));
                let mut q = pend(&mut g);
                q.entries.retain(|t| t.source == x);
                assert_eq!(q.entries.len(), 1);
                put_triggers_on_stack_with_dm(&mut g, &mut q, &mut Aim(y)).unwrap();
                choose(&mut g, &mut dm);
                assert_eq!(g.counter_count(y, PLUS), 1 + n);
            }
            6705 => {
                let s = place(&mut g, &c.faces[1], A, BF);
                let x = test(&mut g, A, Artifact);
                let n = if alt { 1 } else { 3 };
                g.add_counters(s, PLUS, 3).unwrap();
                stage(&mut g, s, false, 0, vec![O(x)]);
                g.stack.last_mut().unwrap().x_value = Some(3);
                if alt {
                    g.remove_counters(s, PLUS, 2, None, None).unwrap();
                }
                solve(&mut g);
                assert_eq!(g.counter_count(x, PLUS), n);
                assert_eq!(g.counter_count(s, PLUS), 0);
            }
            6718 | 6719 => {
                let x = put(&mut g, "Elvish Visionary");
                if alt {
                    g.tap(x);
                    g.add_counters(x, PLUS, 3).unwrap();
                }
                die(&mut g, x);
                fill(&mut g, A, L, 4);
                let s = enter(&mut g, &c.def, A);
                triggers(&mut g, s, 1);
                solve(&mut g);
                let y = tokens(&g)[0];
                stats(&g, y, 1, 1);
                assert!(!g.is_tapped(y));
                assert!(g.object_has_ability(y, &StaticAbility::haste()));
                triggers(&mut g, y, 1);
                solve(&mut g);
                assert_eq!(g.player(A).unwrap().hand.len(), 1);
            }
            6723 => {
                let s = place(&mut g, &c.def, A, BF);
                let x = test(&mut g, A, Creature);
                let y = test(&mut g, B, Creature);
                if alt {
                    spell_named(&mut g, "Lightning Bolt", vec![O(y)]);
                } else {
                    let id = place(&mut g, &named("Prey Upon"), A, Zone::Stack);
                    let req =
                        ironsmith::game_loop::extract_target_requirements_from_program_with_modes(
                            &g,
                            named("Prey Upon").spell_effect.as_ref().unwrap(),
                            A,
                            Some(id),
                            None,
                        );
                    let mut e = StackEntry::new(id, A).with_targets(vec![O(x), O(y)]);
                    e.target_assignments =
                        ironsmith::game_loop::build_target_assignments(&req, &e.targets, 0)
                            .unwrap();
                    g.push_to_stack(e);
                    solve(&mut g);
                }
                assert_eq!(g.damage_on(y), 3);
                triggers(&mut g, s, usize::from(alt));
                if alt {
                    solve(&mut g);
                    assert_eq!(tokens(&g).len(), 2);
                }
            }
            _ => unreachable!(),
        }
    }
}
fn bless(c: &Case) {
    for alt in [false, true] {
        let mut g = setup(c);
        let mut dm = Pick::default();
        match c.id {
            6764 => {
                let s = place(&mut g, &c.def, A, BF);
                let x = sub(&mut g, Subtype::Pest);
                if alt {
                    change(
                        &mut g,
                        x,
                        Modification::SetSubtypes(vec![
                            Subtype::Pest,
                            Subtype::Insect,
                            Subtype::Snake,
                        ]),
                    );
                }
                let y = test(&mut g, A, Creature);
                direct(&mut g, s, Effect::gain_life(5));
                triggers(&mut g, s, 1);
                solve(&mut g);
                assert_eq!(g.counter_count(x, PLUS), 1);
                assert_eq!(g.counter_count(y, PLUS), 0);
            }
            6773 => {
                place(&mut g, &c.def, A, BF);
                let x = test(&mut g, A, Creature);
                let variant = StaticAbility::hexproof_from(
                    ironsmith::ObjectFilter::default().with_colors(if alt {
                        ironsmith::ColorSet::WHITE
                    } else {
                        ironsmith::ColorSet::BLUE
                    }),
                );
                let d = CardDefinitionBuilder::new(CardId::new(), "Witness")
                    .card_types(vec![Creature])
                    .power_toughness(PowerToughness::fixed(1, 1))
                    .with_ability(ironsmith::Ability::static_ability(variant.clone()))
                    .build();
                place(&mut g, &d, A, GY);
                at(&mut g, Step::BeginCombat);
                solve(&mut g);
                assert!(g.object_has_ability(x, &variant));
                assert!(!g.object_has_ability(x, &StaticAbility::hexproof()));
            }
            6811 => {
                let a = test(&mut g, B, Creature);
                let b = test(&mut g, B, Creature);
                g.turn.active_player = B;
                let mut co = CombatState::default();
                for x in [a, b] {
                    co.attackers.push(ironsmith::AttackerInfo {
                        creature: x,
                        target: AttackTarget::Player(A),
                    });
                }
                g.turn.phase = Phase::Combat;
                g.turn.step = Some(Step::DeclareAttackers);
                g.combat = Some(co);
                spell(&mut g, c, vec![]);
                if alt {
                    remove(&mut g, b);
                }
                solve(&mut g);
                assert_eq!(g.player(A).unwrap().life, if alt { 23 } else { 26 });
            }
            6815 => {
                g.player_mut(B).unwrap().life = if alt { 13 } else { 27 };
                spell(&mut g, c, vec![P(B)]);
                solve(&mut g);
                assert_eq!(g.player(B).unwrap().life, 20);
                let t = &g.turn_store.turn_history;
                assert_eq!(
                    (
                        t.total_life_gained_for_players(&[B]),
                        t.total_life_lost_for_players(&[B])
                    ),
                    if alt { (7, 0) } else { (0, 7) }
                );
            }
            6825 => {
                let x = test(&mut g, A, Creature);
                fill(&mut g, A, L, 4);
                spell(&mut g, c, vec![]);
                if alt {
                    let id = g.stack[0].object_id;
                    g.object_mut(id)
                        .unwrap()
                        .snow_mana_spent_to_cast
                        .add(ironsmith::ManaSymbol::Green, 1);
                    dm.number = 1;
                }
                choose(&mut g, &mut dm);
                assert_eq!(g.counter_count(x, PLUS), u32::from(alt));
                assert_eq!(g.player(A).unwrap().hand.len(), usize::from(alt));
            }
            6826 => {
                let x = test(&mut g, A, Creature);
                let y = test(&mut g, A, Creature);
                let s = place(&mut g, &c.def, A, H);
                fund(&mut g, "4g");
                let a = offered(&g, s).unwrap();
                act(&mut g, A, a, &mut Split(x, y, 4)).unwrap();
                assert_eq!(
                    g.stack[0].target_distributions[0].allocations,
                    vec![(O(x), 1), (O(y), 3)]
                );
                if alt {
                    remove(&mut g, x);
                }
                solve(&mut g);
                assert_eq!(g.counter_count(y, PLUS), 3);
            }
            6828 => {
                g.player_mut(A).unwrap().life = 4;
                fill(&mut g, A, L, 5);
                let id = place(&mut g, &c.faces[1], A, Zone::Stack);
                g.push_to_stack(StackEntry::new(id, A));
                let n = if alt { 5 } else { 2 };
                dm.limit = Some(n);
                choose(&mut g, &mut dm);
                assert_eq!(g.player(A).unwrap().hand.len(), n);
                assert_eq!(g.player(A).unwrap().life, 4 - 3 * n as i32);
            }
            6851..=6854 => {
                let y = test(&mut g, B, Creature);
                g.add_counters(y, PLUS, 1).unwrap();
                if alt {
                    place(&mut g, &c.def, A, BF);
                }
                assert_eq!(g.counter_count(y, PLUS), 1);
                match c.id {
                    6851 => {
                        direct(
                            &mut g,
                            y,
                            Effect::put_counters(PLUS, 2, ChooseSpec::SpecificObject(y)),
                        );
                        assert_eq!(g.counter_count(y, PLUS), if alt { 1 } else { 3 });
                    }
                    6852 => {
                        let x = enter(&mut g, &named("Arcbound Worker"), B);
                        assert_eq!(g.counter_count(x, PLUS), u32::from(!alt));
                    }
                    6853 => {
                        place(&mut g, &named("Vigor"), B, BF);
                        spell_named(&mut g, "Lightning Bolt", vec![O(y)]);
                        assert_eq!(g.damage_on(y), 0);
                        assert_eq!(g.counter_count(y, PLUS), if alt { 1 } else { 4 });
                    }
                    _ => {
                        let x = put(&mut g, "Sheltering Ancient");
                        at(&mut g, Step::Upkeep);
                        choose(&mut g, &mut dm);
                        assert_eq!(g.battlefield.contains(&x), !alt);
                        assert_eq!(g.counter_count(y, PLUS), if alt { 1 } else { 2 });
                    }
                }
            }
            _ => unreachable!(),
        }
    }
}
fn blind(c: &Case) {
    for alt in [false, true] {
        let mut g = if c.id == 6979 { three() } else { setup(c) };
        let mut dm = Pick::default();
        match c.id {
            6896 | 6898 => {
                let s = place(&mut g, &c.def, A, BF);
                g.turn.active_player = B;
                let id = place(
                    &mut g,
                    &named(if c.id == 6896 {
                        "Icehide Golem"
                    } else {
                        "Grizzly Bears"
                    }),
                    B,
                    L,
                );
                let k = g.object(id).unwrap().stable_id;
                let x = place(&mut g, &named("Giant Growth"), A, H);
                fund(&mut g, "g");
                let a = offered(&g, x).unwrap();
                act(&mut g, A, a, &mut Aim(s)).unwrap();
                assert_eq!(g.stack.len(), 2);
                solve(&mut g);
                solve(&mut g);
                let ex = g.find_object_by_stable_id(k).unwrap();
                assert!(g.exile.contains(&ex));
                g.turn.active_player = A;
                g.turn.turn_number += 1;
                g.turn.priority_player = Some(A);
                assert!(offered(&g, ex).is_none());
                if c.id == 6896 {
                    put(&mut g, if alt { "Snow-Covered Island" } else { "Island" });
                } else {
                    fund(&mut g, if alt { "rr" } else { "r" });
                }
                assert_eq!(offered(&g, ex).is_some(), alt);
            }
            6904 => {
                let s = place(&mut g, &c.def, A, BF);
                let p = if alt { A } else { B };
                let x = place(&mut g, &named("Giant Growth"), p, H);
                let n = g.current_power(s).unwrap();
                g.turn.priority_player = Some(p);
                g.player_mut(p)
                    .unwrap()
                    .mana_pool
                    .add(ironsmith::ManaSymbol::Green, 1);
                let a = ironsmith::compute_legal_actions(&g, p)
                    .unwrap()
                    .into_iter()
                    .find(|a| matches!(a,LegalAction::CastSpell{spell_id,..} if *spell_id==x))
                    .unwrap();
                act(&mut g, p, a, &mut Aim(s)).unwrap();
                assert_eq!(g.stack.len(), 2);
                solve(&mut g);
                assert_eq!(g.current_power(s), Some(n - 1));
            }
            6910 => {
                let s = place(&mut g, &c.def, A, BF);
                let x = test(&mut g, B, Creature);
                let q = combat(&mut g, s, B);
                filtered(&mut g, q, s, 1);
                assert_eq!(g.stack[0].targets, vec![O(x)]);
                assert!(g.battlefield.contains(&s));
                if !alt {
                    dm.limit = Some(0);
                }
                choose(&mut g, &mut dm);
                for z in [s, x] {
                    assert_eq!(g.battlefield.contains(&z), !alt);
                }
            }
            6914 => {
                let n = if alt { 3 } else { 2 };
                let mut co = CombatState::default();
                for _ in 0..n {
                    let s = place(&mut g, &c.def, A, BF);
                    co.attackers.push(ironsmith::AttackerInfo {
                        creature: s,
                        target: AttackTarget::Player(B),
                    });
                }
                g.turn.phase = Phase::Combat;
                g.turn.step = Some(Step::CombatDamage);
                g.combat = Some(co.clone());
                let e = execute_combat_damage_step(&mut g, &co, false);
                let mut q = TriggerQueue::new();
                queue_combat_damage_triggers(&mut g, &e, &mut q);
                stack(&mut g, q);
                assert_eq!(g.stack.len(), n);
                while !g.stack.is_empty() {
                    solve(&mut g);
                }
                assert_eq!(g.turn_store.pending_combat_phase_skips.pending(B), n as u32);
            }
            6929 => {
                let s = place(&mut g, &c.def, A, BF);
                for i in 1..=4 {
                    let x = if i % 2 == 1 {
                        Some(test(&mut g, if alt { A } else { B }, Creature))
                    } else {
                        None
                    };
                    let mut q = TriggerQueue::new();
                    ironsmith::game_loop::add_lore_counters_and_check_chapters(
                        &mut g, s, 1, &mut q,
                    )
                    .unwrap();
                    try_drain_pending_trigger_events(&mut g, &mut q).unwrap();
                    q.entries.retain(|t| t.source == s);
                    assert_eq!(q.entries.len(), 1);
                    if let Some(x) = x {
                        put_triggers_on_stack_with_dm(&mut g, &mut q, &mut Aim(x)).unwrap();
                    } else {
                        stack(&mut g, q);
                    }
                    solve(&mut g);
                    if let Some(x) = x {
                        assert!(!g.battlefield.contains(&x));
                    }
                    let t = tokens(&g);
                    assert_eq!(
                        t.iter()
                            .filter(|&&v| g.current_has_subtype(v, Subtype::Angel))
                            .count(),
                        i / 2
                    );
                    assert_eq!(
                        t.iter()
                            .filter(|&&v| g.current_has_subtype(v, Subtype::Clue))
                            .count(),
                        (i + 1) / 2
                    );
                }
            }
            6948 => {
                let s = place(&mut g, &c.def, A, BF);
                g.remove_summoning_sickness(s);
                fund(&mut g, "1");
                let a = activate_action(&g, s).unwrap();
                act(&mut g, A, a, &mut dm).unwrap();
                solve(&mut g);
                stats(&g, s, 1, 1);
                let x = test(&mut g, B, Creature);
                g.turn.active_player = B;
                g.turn.phase = Phase::Combat;
                g.turn.step = Some(Step::DeclareBlockers);
                let mut co = CombatState::default();
                co.attackers.push(ironsmith::AttackerInfo {
                    creature: x,
                    target: AttackTarget::Player(A),
                });
                co.blockers.insert(x, vec![s]);
                co.blocked_attackers.insert(x);
                g.combat = Some(co.clone());
                if alt {
                    fund(&mut g, "1");
                    let a = ironsmith::compute_legal_actions(&g, A)
                        .unwrap()
                        .into_iter()
                        .filter(
                            |a| matches!(a,LegalAction::ActivateAbility{source,..} if *source==s),
                        )
                        .last()
                        .unwrap();
                    act(&mut g, A, a, &mut Aim(s)).unwrap();
                    assert!(g.is_tapped(s));
                    solve(&mut g);
                }
                execute_combat_damage_step(&mut g, &co, false);
                assert_eq!(g.damage_on(x), if alt { 2 } else { 1 });
                assert_eq!(g.damage_on(s), 3);
            }
            6951 => {
                let s = enter(&mut g, &c.def, A);
                triggers(&mut g, s, 1);
                assert_eq!(g.stack[0].targets, vec![O(s)]);
                if alt {
                    g.add_counters(s, PLUS, 1).unwrap();
                }
                solve(&mut g);
                sba(&mut g);
                assert_eq!(g.battlefield.contains(&s), alt);
            }
            6975 => {
                let s = place(&mut g, &c.def, A, BF);
                let k = g.object(s).unwrap().stable_id;
                g.turn.active_player = B;
                at(&mut g, Step::End);
                assert_eq!(g.stack.len(), 1);
                if alt {
                    die(&mut g, s);
                }
                solve(&mut g);
                assert_eq!(
                    g.object(g.find_object_by_stable_id(k).unwrap())
                        .unwrap()
                        .zone,
                    if alt { GY } else { L }
                );
            }
            6977 => {
                let x = test(&mut g, B, Creature);
                let n = if alt { 3 } else { 1 };
                for _ in 0..n {
                    place(&mut g, &named("Lightning Bolt"), A, GY);
                }
                spell(&mut g, c, vec![O(x)]);
                solve(&mut g);
                assert_eq!(g.damage_on(x), n);
            }
            6979 => {
                let s = place(&mut g, &c.def, A, BF);
                let x = place(
                    &mut g,
                    &named("Isamaru, Hound of Konda"),
                    if alt { PlayerId(2) } else { A },
                    BF,
                );
                fill(&mut g, A, L, 4);
                assert!(activate_action(&g, s).is_none());
                if alt {
                    g.turn.active_player = PlayerId(2);
                }
                combat(&mut g, x, B);
                g.turn.priority_player = Some(A);
                let a = activate_action(&g, s).unwrap();
                act(&mut g, A, a, &mut First).unwrap();
                solve(&mut g);
                assert_eq!(g.player(A).unwrap().hand.len(), 2);
            }
            6983 => {
                let s = place(&mut g, &c.faces[1], A, BF);
                at(&mut g, Step::BeginCombat);
                solve(&mut g);
                let kw = if g.object_has_ability(s, &StaticAbility::flying()) {
                    StaticAbility::flying()
                } else {
                    StaticAbility::indestructible()
                };
                assert!(g.object_has_ability(s, &kw));
                if alt {
                    change(
                        &mut g,
                        s,
                        Modification::AddAbility(StaticAbility::double_strike()),
                    );
                }
                let (co, _) = declare(&mut g, s);
                g.combat = Some(co.clone());
                let e = execute_combat_damage_step(&mut g, &co, alt);
                let mut q = TriggerQueue::new();
                queue_combat_damage_triggers(&mut g, &e, &mut q);
                filtered(&mut g, q, s, 1);
                solve(&mut g);
                assert_eq!(g.object(s).unwrap().name, "Blitzwing, Cruel Tormentor");
                assert!(g.object_has_ability(s, &kw));
                assert!(
                    g.combat
                        .as_ref()
                        .unwrap()
                        .attackers
                        .iter()
                        .any(|a| a.creature == s)
                );
            }
            7004 | 7005 => {
                let s = place(&mut g, &c.def, A, BF);
                let x = test(&mut g, B, Creature);
                change(
                    &mut g,
                    x,
                    Modification::AddAbility(StaticAbility::hexproof()),
                );
                let mut q = combat(&mut g, s, B);
                dm.last = c.id == 7005;
                put_triggers_on_stack_with_dm(&mut g, &mut q, &mut dm).unwrap();
                assert_eq!(g.stack.len(), 1);
                assert!(g.stack[0].targets.is_empty());
                if alt {
                    fill(&mut g, B, H, 1);
                }
                choose(&mut g, &mut dm);
                assert_eq!(g.battlefield.contains(&x), c.id == 7005);
                assert_eq!(
                    g.player(B).unwrap().hand.len(),
                    if c.id == 7005 {
                        0
                    } else {
                        1 + usize::from(alt)
                    }
                );
            }
            _ => unreachable!(),
        }
    }
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "birth" => birth(c),
        "bitter" => bitter(c),
        "blade" => blade(c),
        "blast" => blast(c),
        "bless" => bless(c),
        "blind" => blind(c),
        _ => unreachable!(),
    }
}
