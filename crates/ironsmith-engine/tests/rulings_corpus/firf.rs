//! Ruling probes from Filigree Racer through Fleeting Spirit.
use super::myriad::{act, fund};
use super::*;
use ironsmith::{
    AbilityKind, AttackTarget, AttackerDeclaration,
    CardType::*,
    ChooseSpec, CombatState, DecisionMaker, Effect, LegalAction, ManaCost, StackEntry, Step,
    Target, TriggerQueue,
    decision::SelectFirstDecisionMaker as First,
    decisions::context::{
        BooleanContext, SelectObjectsContext, SelectOptionsContext, TargetsContext,
    },
    game_loop::{
        build_target_assignments, drain_pending_trigger_events_with_dm,
        extract_target_requirements_from_program_with_modes as requirements,
        put_triggers_on_stack_with_dm, resolve_stack_entry_with,
    },
    object::AttachmentTarget::Object,
};
fn real(name: &str) -> CardDefinition {
    subject(&json!({"route":name.to_lowercase().replace('\'',"-").replace(',',"").replace(' ',"-"),"faces":[name]}))
        .remove(0)
}
fn piece(types: &[CardType]) -> CardDefinition {
    let b = CardDefinitionBuilder::new(CardId::new(), "Witness")
        .card_types(types.to_vec())
        .mana_cost(ManaCost::from_generic(1));
    if types.contains(&Creature) {
        b.power_toughness(PowerToughness::fixed(1, 4)).build()
    } else {
        b.build()
    }
}
fn add(g: &mut GameState, p: PlayerId, d: &CardDefinition) -> ObjectId {
    g.create_object_from_definition(d, p, Zone::Battlefield)
}
fn unit(g: &mut GameState, p: PlayerId) -> ObjectId {
    add(g, p, &piece(&[Creature]))
}
fn resolve(g: &mut GameState) {
    resolve_stack_entry_with(g, &mut First)
        .unwrap()
        .expect_complete();
    g.refresh_continuous_state().unwrap();
}
fn ability(g: &mut GameState, x: ObjectId, act: bool, index: usize, ts: Vec<Target>) {
    let (i, p) = g
        .current_abilities(x)
        .unwrap()
        .into_iter()
        .enumerate()
        .filter_map(|(i, a)| match a.kind {
            AbilityKind::Activated(t) if act => Some((i, t.effects)),
            AbilityKind::Triggered(t) if !act => Some((i, t.effects)),
            _ => None,
        })
        .nth(index)
        .unwrap();
    let mut e = StackEntry::ability(x, A, p.clone())
        .with_ability_index(i)
        .with_source_info(
            g.object(x).unwrap().stable_id,
            g.object(x).unwrap().name.to_string(),
        );
    if !ts.is_empty() {
        let req = requirements(g, &p, A, Some(x), None);
        e.target_assignments = build_target_assignments(&req, &ts, 0).unwrap();
        e.targets = ts;
    }
    g.push_to_stack(e);
}
fn place(g: &mut GameState, d: &CardDefinition, p: PlayerId, z: Zone) -> ObjectId {
    g.create_object_from_definition(d, p, z)
}
fn pending(g: &mut GameState) -> TriggerQueue {
    let mut q = TriggerQueue::new();
    // Duration-end returns need a decision maker for entry choices.
    drain_pending_trigger_events_with_dm(g, &mut q, &mut Choose(true)).unwrap();
    q
}
fn hits(q: &TriggerQueue, x: ObjectId) -> usize {
    q.entries.iter().filter(|e| e.source == x).count()
}
fn top(g: &mut GameState, p: PlayerId, d: &CardDefinition) -> ObjectId {
    place(g, d, p, Zone::Library)
}
fn stack(g: &mut GameState, mut q: TriggerQueue) {
    put_triggers_on_stack_with_dm(g, &mut q, &mut First).unwrap();
}
struct Choose(bool);
impl DecisionMaker for Choose {
    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        self.0 && c.can_accept
    }
    fn decide_objects(&mut self, _: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
        c.candidates
            .iter()
            .filter(|i| i.legal)
            .map(|i| i.id)
            .take(c.min.max(usize::from(self.0)))
            .collect()
    }
    fn decide_options(&mut self, _: &GameState, c: &SelectOptionsContext) -> Vec<usize> {
        c.options
            .iter()
            .filter(|i| i.legal)
            .map(|i| i.index)
            .take(c.min.max(usize::from(self.0)))
            .collect()
    }
}
fn choose(g: &mut GameState, yes: bool) {
    resolve_stack_entry_with(g, &mut Choose(yes))
        .unwrap()
        .expect_complete();
    g.refresh_continuous_state().unwrap();
}

fn finish(g: &mut GameState) {
    for _ in 0..10 {
        if g.stack.is_empty() {
            return;
        }
        resolve(g);
    }
    panic!("undrained stack");
}
fn cast(g: &mut GameState, d: &CardDefinition, p: PlayerId, ts: Vec<Target>) -> ObjectId {
    let id = g.create_object_from_definition(d, p, Zone::Stack);
    let mut e = StackEntry::new(id, p).with_targets(ts);
    if !e.targets.is_empty() {
        let req = requirements(g, d.spell_effect.as_ref().unwrap(), p, Some(id), None);
        e.target_assignments = build_target_assignments(&req, &e.targets, 0).unwrap();
    }
    g.push_to_stack(e);
    id
}

fn die(g: &mut GameState, x: ObjectId) -> ObjectId {
    g.move_object_by_effect(x, Zone::Graveyard).unwrap()
}
fn sba(g: &mut GameState) {
    for _ in 0..6 {
        if !ironsmith::apply_state_based_actions(g).unwrap() {
            return;
        }
    }
    panic!("state-based actions failed to settle")
}
fn attach(g: &mut GameState, id: ObjectId, x: ObjectId) {
    assert!(g.attach_object_to_target(id, Object(x)));
    g.refresh_continuous_state().unwrap();
}
fn arrive(g: &mut GameState, p: PlayerId, d: &CardDefinition) -> ObjectId {
    let x = place(g, d, p, Zone::Hand);
    let k = g.object(x).unwrap().stable_id;
    let e = g
        .move_object_with_etb_processing(x, Zone::Battlefield)
        .unwrap();
    assert!(!e.pending && e.programs.is_empty());
    g.refresh_continuous_state().unwrap();
    let y = g.find_object_by_stable_id(k).unwrap();
    assert!(g.battlefield.contains(&y));
    y
}
fn action(g: &GameState, p: PlayerId, id: ObjectId) -> Option<LegalAction> {
    ironsmith::compute_legal_actions(g, p)
        .unwrap()
        .into_iter()
        .find(|a| {
            matches!(a,LegalAction::CastSpell{spell_id,..} if *spell_id==id)
                || matches!(a,LegalAction::PlayLand{land_id} if *land_id==id)
        })
}
fn legal(g: &GameState, id: ObjectId) -> bool {
    action(g, A, id).is_some()
}
struct Aim(Target);
impl DecisionMaker for Aim {
    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        c.can_accept
    }
    fn decide_targets(&mut self, _: &GameState, c: &TargetsContext) -> Vec<Target> {
        assert!(
            c.requirements
                .iter()
                .any(|r| r.legal_targets.contains(&self.0)),
            "target not offered"
        );
        vec![self.0]
    }
}
fn target(g: &mut GameState, t: Target) {
    let mut q = pending(g);
    put_triggers_on_stack_with_dm(g, &mut q, &mut Aim(t)).unwrap();
    assert_eq!(g.stack.last().unwrap().targets, vec![t]);
}
fn key(g: &GameState, id: ObjectId) -> ironsmith::ids::StableId {
    g.object(id).unwrap().stable_id
}
fn get(g: &GameState, k: ironsmith::ids::StableId, z: Zone) -> ObjectId {
    let x = g.find_object_by_stable_id(k).unwrap();
    assert_eq!(g.object(x).unwrap().zone, z);
    x
}
fn play(g: &mut GameState, x: ObjectId) {
    let a = action(g, A, x).expect("expected permission to play");
    act(g, A, a, &mut First).unwrap();
}
use CounterType::PlusOnePlusOne as Plus;
use Zone::{Battlefield as F, Exile as X, Graveyard as G, Hand as H, Stack as S};
fn stat(g: &GameState, x: ObjectId, p: i32, t: i32) {
    assert_eq!(
        (g.current_power(x), g.current_toughness(x)),
        (Some(p), Some(t))
    );
}
fn step(g: &mut GameState, end: bool) {
    g.turn.phase = if end { Phase::Ending } else { Phase::Beginning };
    g.turn.step = Some(if end { Step::End } else { Step::Upkeep });
    let ev = ironsmith::generate_step_trigger_events(g).unwrap();
    let mut q = TriggerQueue::new();
    q.entries.extend(ironsmith::check_triggers(g, &ev));
    q.entries
        .extend(ironsmith::triggers::check_delayed_triggers(g, &ev));
    stack(g, q);
}
fn declare(g: &mut GameState, ids: &[ObjectId], target: AttackTarget) {
    g.turn.phase = Phase::Combat;
    g.turn.step = Some(Step::DeclareAttackers);
    g.mark_combat_phase_started();
    let mut q = TriggerQueue::new();
    let mut combat = CombatState::default();
    let ds = ids
        .iter()
        .map(|&creature| {
            g.remove_summoning_sickness(creature);
            AttackerDeclaration {
                creature,
                target: target.clone(),
            }
        })
        .collect::<Vec<_>>();
    g.refresh_continuous_state().unwrap();
    ironsmith::apply_attacker_declarations(g, &mut combat, &mut q, &ds).unwrap();
    g.combat = Some(combat);
    ironsmith::put_triggers_on_stack(g, &mut q).unwrap();
}
fn tokens(g: &GameState) -> Vec<ObjectId> {
    g.battlefield
        .iter()
        .copied()
        .filter(|&x| g.object(x).unwrap().kind == ironsmith::ObjectKind::Token)
        .collect()
}
struct Select(Vec<ObjectId>);
impl DecisionMaker for Select {
    fn decide_options(&mut self, g: &GameState, c: &SelectOptionsContext) -> Vec<usize> {
        if c.description == "Choose zones to search" {
            return c
                .options
                .iter()
                .filter(|o| o.legal)
                .map(|o| o.index)
                .collect();
        }
        First.decide_options(g, c)
    }
    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        c.can_accept
    }
    fn decide_objects(&mut self, g: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
        let ids = self
            .0
            .iter()
            .copied()
            .filter(|&x| c.candidates.iter().any(|d| d.legal && d.id == x))
            .take(c.max.unwrap_or(3))
            .collect::<Vec<_>>();
        if ids.is_empty() {
            First.decide_objects(g, c)
        } else {
            ids
        }
    }
    fn decide_targets(&mut self, _: &GameState, c: &TargetsContext) -> Vec<Target> {
        self.0
            .iter()
            .copied()
            .map(Target::Object)
            .filter(|t| c.requirements.iter().any(|r| r.legal_targets.contains(t)))
            .collect()
    }
}
fn decide(g: &mut GameState, dm: &mut impl DecisionMaker) {
    resolve_stack_entry_with(g, dm).unwrap().expect_complete();
    g.refresh_continuous_state().unwrap();
}
fn attack_one(g: &mut GameState, x: ObjectId) {
    declare(g, &[x], AttackTarget::Player(B));
}
fn effect(g: &mut GameState, x: ObjectId, e: Effect) {
    g.push_to_stack(StackEntry::ability(x, A, vec![e]));
    resolve(g);
}
const C: PlayerId = PlayerId(2);
fn three() -> GameState {
    let mut g = GameState::new(vec!["Alice".into(), "Bob".into(), "Carol".into()], 20);
    g.turn.active_player = A;
    g.turn.priority_player = Some(A);
    g.turn.turn_number = 2;
    g.turn.phase = Phase::FirstMain;
    g.turn.step = None;
    g
}
fn deal(g: &mut GameState, t: &CombatState) {
    g.turn.phase = Phase::Combat;
    g.turn.step = Some(Step::CombatDamage);
    g.combat = Some(t.clone());
    let events = ironsmith::execute_combat_damage_step(g, t, false);
    let mut q = TriggerQueue::new();
    ironsmith::game_loop::queue_combat_damage_triggers(g, &events, &mut q);
    ironsmith::game_loop::try_drain_pending_trigger_events(g, &mut q).unwrap();
    stack(g, q);
}
fn block_many(g: &mut GameState, x: ObjectId, ids: &[ObjectId]) -> TriggerQueue {
    g.turn.step = Some(Step::DeclareBlockers);
    let mut co = g.combat.take().unwrap();
    let mut q = TriggerQueue::new();
    let ds = ids
        .iter()
        .map(|&blocker| ironsmith::decision::BlockerDeclaration {
            blocker,
            blocking: x,
        })
        .collect::<Vec<_>>();
    ironsmith::game_loop::apply_blocker_declarations(g, &mut co, &mut q, &ds, B).unwrap();
    g.combat = Some(co);
    q
}
fn pending_to_stack(g: &mut GameState) {
    let q = pending(g);
    stack(g, q);
}
fn activate(g: &GameState, x: ObjectId) -> Vec<LegalAction> {
    ironsmith::compute_legal_actions(g, A)
        .unwrap()
        .into_iter()
        .filter(|a| matches!(a,LegalAction::ActivateAbility{source,..}if *source==x))
        .collect()
}
fn options(g: &mut GameState, x: ObjectId) {
    let a = activate(g, x).remove(0);
    act(g, A, a, &mut First).unwrap();
}
fn fire_step(g: &mut GameState, phase: Phase, step: Step) -> TriggerQueue {
    g.turn.phase = phase;
    g.turn.step = Some(step);
    let mut q = TriggerQueue::new();
    ironsmith::game_loop::generate_and_queue_step_triggers(g, &mut q);
    q
}
fn change(g: &mut GameState, x: ObjectId, m: Modification) {
    let id = g.new_object_id();
    g.effect_store.continuous_effects.add_effect(
        ContinuousEffect::new(id, A, EffectTarget::Specific(x), m).until(Until::Forever),
    );
    g.refresh_continuous_state().unwrap();
}
fn mutate(g: &mut GameState, y: ObjectId, n: i32) {
    change(
        g,
        y,
        Modification::ModifyPowerToughness {
            power: n,
            toughness: n,
        },
    );
}
use Target::{Object as O, Player as P};
use ironsmith::{
    Subtype, Until,
    continuous::{ContinuousEffect, EffectTarget, Modification},
};
use ironsmith::{
    decisions::context::{DistributeContext, NumberContext},
    static_abilities::StaticAbilityId as K,
};
#[derive(Default)]
struct Pick {
    targets: Vec<Target>,
    objects: Vec<ObjectId>,
    modes: Vec<usize>,
    n: u32,
    parts: Vec<(Target, u32)>,
    no: bool,
}
impl DecisionMaker for Pick {
    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        !self.no && c.can_accept
    }
    fn decide_number(&mut self, _: &GameState, c: &NumberContext) -> u32 {
        self.n.clamp(c.min, c.max)
    }
    fn decide_options(&mut self, g: &GameState, c: &SelectOptionsContext) -> Vec<usize> {
        if !self.modes.is_empty()
            && self
                .modes
                .iter()
                .all(|i| c.options.iter().any(|o| o.legal && o.index == *i))
            && self.modes.len() <= c.max
        {
            return self.modes.clone();
        }
        Choose(!self.no).decide_options(g, c)
    }
    fn decide_targets(&mut self, g: &GameState, c: &TargetsContext) -> Vec<Target> {
        if self.targets.is_empty() {
            return First.decide_targets(g, c);
        }
        let v: Vec<_> = self
            .targets
            .iter()
            .copied()
            .filter(|t| c.requirements.iter().any(|r| r.legal_targets.contains(t)))
            .collect();
        assert!(!v.is_empty());
        v
    }
    fn decide_objects(&mut self, g: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
        let v: Vec<_> = self
            .objects
            .iter()
            .copied()
            .filter(|id| c.candidates.iter().any(|o| o.legal && o.id == *id))
            .take(c.max.unwrap_or(20))
            .collect();
        if v.is_empty() {
            Choose(!self.no).decide_objects(g, c)
        } else {
            v
        }
    }
    fn decide_distribute(&mut self, _: &GameState, c: &DistributeContext) -> Vec<(Target, u32)> {
        assert_eq!(self.parts.iter().map(|x| x.1).sum::<u32>(), c.total);
        self.parts.clone()
    }
}
fn aim(ts: Vec<Target>) -> Pick {
    Pick {
        targets: ts,
        ..Default::default()
    }
}
fn run_action(g: &mut GameState, x: ObjectId, dm: &mut impl DecisionMaker) {
    let a = action(g, A, x).unwrap();
    act(g, A, a, dm).unwrap();
}
fn fill(g: &mut GameState, p: PlayerId, n: usize) {
    for _ in 0..n {
        top(g, p, &real("Forest"));
    }
}
fn hand(g: &GameState, p: PlayerId) -> usize {
    g.player(p).unwrap().hand.len()
}
fn combat_damage(g: &mut GameState) {
    let co = g.combat.clone().unwrap();
    deal(g, &co);
}
fn main_phase(g: &mut GameState) {
    g.turn.phase = Phase::NextMain;
    g.turn.step = None;
    g.turn.priority_player = Some(A);
}
fn xcast(g: &mut GameState, d: &CardDefinition, n: u32, ts: Vec<Target>) {
    let s = place(g, d, A, S);
    g.object_mut(s).unwrap().x_value = Some(n);
    let mut e = StackEntry::new(s, A).with_targets(ts).with_x(n);
    if !e.targets.is_empty() {
        let r = requirements(g, d.spell_effect.as_ref().unwrap(), A, Some(s), None);
        e.target_assignments = build_target_assignments(&r, &e.targets, 0).unwrap();
    }
    g.push_to_stack(e);
}
fn finale(c: &Case) {
    for alt in [false, true] {
        let mut g = game();
        match c.id {
            23665 => {
                let x = add(&mut g, A, &c.def);
                g.add_player_counters_with_source(A, CounterType::Energy, 2, Some(x), Some(A))
                    .unwrap();
                let s = place(&mut g, &real("Fireblast"), A, G);
                for _ in 0..2 {
                    add(&mut g, A, &real("Mountain"));
                }
                ability(&mut g, x, false, 1, vec![]);
                choose(&mut g, true);
                target(&mut g, O(s));
                resolve(&mut g);
                assert!(!legal(&g, s));
                place(&mut g, &real("Forest"), A, H);
                let mut normal = g.clone();
                fund(&mut normal, "4rr");
                assert!(
                    legal(&normal, s),
                    "jump-start not offered even at printed cost"
                );
                let a = action(&g, A, s)
                    .expect("jump-start not offered for Fireblast's alternate cost and a discard");
                act(&mut g, A, a, &mut aim(vec![P(B)])).unwrap();
                assert_eq!(hand(&g, A), 0);
                assert_eq!(g.battlefield.len(), 1);
                resolve(&mut g);
                assert_eq!(g.player(B).unwrap().life, 16);
            }
            23668 => {
                let y = add(&mut g, A, &piece(&[Artifact, Creature]));
                let x = arrive(&mut g, A, &c.def);
                let mut q = pending(&mut g);
                assert_eq!(hits(&q, x), 1);
                put_triggers_on_stack_with_dm(&mut g, &mut q, &mut aim(vec![O(y), O(y)])).unwrap();
                resolve(&mut g);
                assert_eq!(g.counter_count(y, Plus), 1);
                assert_eq!(g.counter_count(y, CounterType::Charge), 1);
            }
            23706 => {
                let s = place(&mut g, &c.def, A, H);
                fund(&mut g, "1w");
                run_action(
                    &mut g,
                    s,
                    &mut Pick {
                        modes: vec![1],
                        ..Default::default()
                    },
                );
                assert!(g.stack[0].targets.is_empty());
                let y = unit(&mut g, A);
                decide(&mut g, &mut Select(vec![y]));
                assert!(g.current_has_static_ability_id(y, K::Indestructible));
            }
            23715 | 23718 => {
                let y = place(
                    &mut g,
                    &real("Elvish Visionary"),
                    A,
                    if alt { G } else { Zone::Library },
                );
                let k = key(&g, y);
                xcast(&mut g, &c.def, 10, vec![]);
                decide(&mut g, &mut Select(vec![y]));
                let z = get(&g, k, F);
                stat(&g, z, 11, 11);
                assert!(g.current_has_static_ability_id(z, K::Haste));
                assert!(g.stack.is_empty());
                pending_to_stack(&mut g);
                assert_eq!(g.stack[0].object_id, z);
                stat(&g, z, 11, 11);
            }
            23719 => {
                let y = add(&mut g, B, &real("Doomed Traveler"));
                place(&mut g, &real("Elvish Visionary"), A, G);
                xcast(&mut g, &c.def, 10, vec![O(y)]);
                resolve(&mut g);
                assert!(g.stack.is_empty());
                pending_to_stack(&mut g);
                assert_eq!(
                    g.stack.iter().map(|v| v.controller).collect::<Vec<_>>(),
                    vec![A, B]
                );
            }
            23720 => {
                let ids = [unit(&mut g, A), unit(&mut g, B), unit(&mut g, B)];
                xcast(&mut g, &c.def, 4, ids.map(O).to_vec());
                resolve(&mut g);
                assert!(g.battlefield.is_empty());
            }
            23722 | 23723 => {
                let y = if c.id == 23722 {
                    add(&mut g, B, &real("Darksteel Myr"))
                } else {
                    unit(&mut g, A)
                };
                let k = key(&g, y);
                let v = place(&mut g, &piece(&[Creature]), A, G);
                let l = key(&g, v);
                xcast(&mut g, &c.def, 10, vec![O(y)]);
                resolve(&mut g);
                assert_eq!(get(&g, k, F) == y, c.id == 23722);
                get(&g, l, F);
            }
            23728 => {
                let y = unit(&mut g, B);
                let z = unit(&mut g, B);
                let s = place(&mut g, &real("Arc Lightning"), A, G);
                xcast(&mut g, &c.def, if alt { 10 } else { 9 }, vec![O(s)]);
                let mut dm = Pick {
                    targets: vec![O(y), O(z)],
                    parts: vec![(O(y), 1), (O(z), 2)],
                    ..Default::default()
                };
                decide(&mut g, &mut dm);
                assert_eq!(
                    g.stack.len(),
                    if alt { 3 } else { 1 },
                    "Arc Lightning and both copies at X=10"
                );
                for e in g.stack.iter() {
                    assert_eq!(
                        e.target_distributions[0]
                            .allocations
                            .iter()
                            .map(|v| v.1)
                            .collect::<Vec<_>>(),
                        vec![1, 2]
                    );
                }
            }
            23743 => {
                for f in &c.faces {
                    g.register_linked_face_definition(f);
                }
                let s = place(&mut g, &c.def, A, H);
                fund(&mut g, "4bg");
                let a=ironsmith::compute_legal_actions(&g,A).unwrap().into_iter().find(|a|matches!(a,LegalAction::CastSpell{spell_id,casting_method,..}if *spell_id==s&&matches!(casting_method.origin_method(),ironsmith::CastingMethod::SplitOtherHalf))).unwrap();
                act(&mut g, A, a, &mut First).unwrap();
                assert!(g.stack[0].targets.is_empty());
                let y = unit(&mut g, A);
                choose(&mut g, true);
                assert_eq!(g.counter_count(y, Plus), 2);
            }
            _ => unreachable!(),
        }
    }
}
fn attacks(c: &Case) {
    for alt in [false, true] {
        let mut g = game();
        match c.id {
            23761 => {
                add(&mut g, A, &c.def);
                let y = unit(&mut g, A);
                if alt {
                    g.mark_combat_phase_started();
                }
                attack_one(&mut g, y);
                assert_eq!(g.stack.len(), if alt { 1 } else { 2 });
                finish(&mut g);
                assert_eq!(g.is_tapped(y), alt);
            }
            23763 | 23764 => {
                let s = place(&mut g, &c.def, A, H);
                fund(&mut g, "2g");
                let y = unit(&mut g, A);
                assert!(!legal(&g, s));
                let z = unit(&mut g, B);
                let a = add(&mut g, A, &piece(&[Artifact]));
                g.add_accessible_art_sticker(A);
                let mut dm = aim(vec![O(y), O(z)]);
                run_action(&mut g, s, &mut dm);
                assert_eq!(g.stack[0].targets, vec![O(y), O(z)]);
                let t = if alt { a } else { y };
                dm.objects = vec![t];
                decide(&mut g, &mut dm);
                assert_eq!(g.damage_on(z), 1);
                if c.id == 23763 {
                    assert_eq!(
                        g.sticker_count_on_object(
                            t,
                            ironsmith::events::KeywordActionKind::ArtSticker,
                            None
                        ),
                        1
                    );
                }
            }
            23765 => {
                let x = add(&mut g, A, &c.def);
                let y = g.create_token_object_from_definition(&piece(&[Creature]), A, F);
                mutate(&mut g, y, if alt { 6 } else { 5 });
                fill(&mut g, A, 1);
                attack_one(&mut g, x);
                resolve(&mut g);
                assert_eq!(g.counter_count(y, Plus), 1);
                assert_eq!(hand(&g, A), usize::from(alt));
            }
            23774 => {
                let mut g =
                    GameState::new(vec!["A".into(), "B".into(), "C".into(), "D".into()], 20);
                g.turn.active_player = A;
                g.turn.priority_player = Some(A);
                let x = add(&mut g, A, &c.def);
                let y = add(&mut g, B, &real("Soul Warden"));
                ability(&mut g, x, false, 0, vec![O(y)]);
                resolve(&mut g);
                assert_eq!(g.current_controller(y), Some(A));
                attack_one(&mut g, y);
                choose(&mut g, true);
                let ts = tokens(&g);
                assert_eq!(ts.len(), 2);
                let q = pending(&mut g);
                for t in ts {
                    assert_eq!(hits(&q, t), 1);
                }
            }
            23796 => {
                add(&mut g, A, &real("Mountain"));
                let x = arrive(&mut g, A, &c.def);
                pending_to_stack(&mut g);
                assert_eq!(g.stack[0].targets, vec![O(x)]);
                resolve(&mut g);
                assert_eq!(g.damage_on(x), 1);
            }
            23799 | 23801 => {
                let x = add(&mut g, A, &real("Hill Giant"));
                fill(&mut g, A, 6);
                cast(&mut g, &c.def, A, vec![O(x)]);
                resolve(&mut g);
                attack_one(&mut g, x);
                combat_damage(&mut g);
                finish(&mut g);
                assert_eq!(g.exile.len(), 5);
                let ids = g.objects_in_zone(X);
                if alt {
                    change(&mut g, x, Modification::ChangeController(B));
                } else {
                    die(&mut g, x);
                }
                main_phase(&mut g);
                for &y in &ids {
                    assert!(!g.is_face_down(y));
                    assert!(legal(&g, y));
                }
                play(&mut g, ids[0]);
            }
            23814 => {
                let x = add(&mut g, A, &c.def);
                let y = top(
                    &mut g,
                    B,
                    &real(if alt { "Ambush Viper" } else { "Grizzly Bears" }),
                );
                let k = key(&g, y);
                ability(&mut g, x, true, 0, vec![]);
                resolve(&mut g);
                let z = get(&g, k, X);
                assert!(legal(&g, z));
                g.turn.phase = Phase::Combat;
                g.turn.step = Some(Step::BeginCombat);
                assert_eq!(legal(&g, z), alt);
                main_phase(&mut g);
                cast(&mut g, &real("Opt"), A, vec![]);
                assert_eq!(legal(&g, z), alt);
            }
            23842 => {
                let x = add(&mut g, A, &c.def);
                let d = real("Environmental Sciences");
                if alt {
                    place(&mut g, &d, A, G);
                }
                attack_one(&mut g, x);
                if !alt {
                    place(&mut g, &d, A, G);
                }
                finish(&mut g);
                assert_eq!(
                    g.player(A).unwrap().mana_pool.total(),
                    if alt { 2 } else { 0 }
                );
            }
            23868 => {
                let mut g = three();
                add(&mut g, A, &c.def);
                let y = unit(&mut g, A);
                attack_one(&mut g, y);
                struct Other;
                impl DecisionMaker for Other {
                    fn decide_options(
                        &mut self,
                        _: &GameState,
                        c: &SelectOptionsContext,
                    ) -> Vec<usize> {
                        vec![c.options.iter().rfind(|o| o.legal).unwrap().index]
                    }
                }
                decide(&mut g, &mut Other);
                let z = tokens(&g)[0];
                assert_eq!(
                    ironsmith::combat_state::get_attack_target(g.combat.as_ref().unwrap(), z),
                    Some(&AttackTarget::Player(C))
                );
            }
            23883 => {
                let x = add(&mut g, A, &c.def);
                let y = unit(&mut g, A);
                attach(&mut g, x, y);
                let k = key(&g, x);
                if alt {
                    change(&mut g, y, Modification::ChangeController(B));
                }
                sba(&mut g);
                get(&g, k, if alt { G } else { F });
            }
            23886 | 23995 => {
                if c.id == 23995 {
                    add(&mut g, A, &c.def);
                }
                let x = unit(&mut g, A);
                let b = unit(&mut g, B);
                attack_one(&mut g, x);
                block_many(&mut g, x, &[b]);
                let d = if c.id == 23886 {
                    c.def.clone()
                } else {
                    real("Fire at Will")
                };
                let s = place(&mut g, &d, A, H);
                fund(&mut g, "rrr");
                let mut dm = aim(vec![O(x), O(b)]);
                dm.parts = vec![(O(x), 1), (O(b), 2)];
                run_action(&mut g, s, &mut dm);
                assert_eq!(g.stack[0].targets, dm.targets);
                resolve(&mut g);
                assert_eq!(g.damage_on(x), 1);
                assert_eq!(g.damage_on(b), 2);
                if c.id == 23995 {
                    assert_eq!(g.player(A).unwrap().life, 23);
                    assert_eq!(pending(&mut g).entries.len(), 1);
                }
            }
            _ => unreachable!(),
        }
    }
}
fn fires(c: &Case) {
    for alt in [false, true] {
        let mut g = game();
        match c.id {
            23876 => {
                add(&mut g, A, &c.def);
                let y = unit(&mut g, B);
                let pw = add(&mut g, B, &real("Jace Beleren"));
                g.add_counters(pw, CounterType::Loyalty, 6).unwrap();
                let loyalty = g.counter_count(pw, CounterType::Loyalty);
                for t in [P(B), O(y), O(pw)] {
                    cast(&mut g, &real("Shock"), A, vec![t]);
                    resolve(&mut g);
                }
                assert_eq!(g.player(B).unwrap().life, 16);
                assert_eq!(g.damage_on(y), 4);
                assert_eq!(g.counter_count(pw, CounterType::Loyalty), loyalty - 4);
            }
            23879 => {
                add(&mut g, A, &c.def);
                cast(&mut g, &real("Mending Hands"), B, vec![P(B)]);
                resolve(&mut g);
                cast(&mut g, &real("Lava Axe"), A, vec![P(B)]);
                let mut amounts = vec![];
                for i in 0..2 {
                    let mut h = g.clone();
                    decide(
                        &mut h,
                        &mut Pick {
                            modes: vec![i],
                            ..Default::default()
                        },
                    );
                    amounts.push(20 - h.player(B).unwrap().life);
                }
                amounts.sort();
                assert_eq!(amounts, vec![2, 6]);
            }
            23976 => {
                let y = unit(&mut g, B);
                let z = add(&mut g, B, &real("Bonesplitter"));
                attach(&mut g, z, y);
                let x = arrive(&mut g, A, &c.def);
                target(&mut g, O(y));
                assert_eq!(g.stack[0].object_id, x);
                if alt {
                    change(&mut g, y, Modification::ChangeController(A));
                }
                resolve(&mut g);
                assert_eq!(g.battlefield.contains(&z), alt);
            }
            23977 => {
                let x = add(&mut g, A, &c.def);
                let y = top(&mut g, A, &real("Forest"));
                let k = key(&g, y);
                ability(&mut g, x, true, 0, vec![]);
                resolve(&mut g);
                let z = get(&g, k, X);
                if alt {
                    play(&mut g, z);
                }
                pending_to_stack(&mut g);
                finish(&mut g);
                step(&mut g, true);
                finish(&mut g);
                for p in [A, B] {
                    if alt {
                        assert!(g.player(p).unwrap().life < 20);
                    } else {
                        assert_eq!(g.player(p).unwrap().life, 20);
                    }
                }
            }
            23992 => {
                let x = add(&mut g, A, &c.def);
                if alt {
                    let y = add(&mut g, A, &real("Vampire Nighthawk"));
                    cast(&mut g, &real("Justice Strike"), A, vec![O(y)]);
                } else {
                    fill(&mut g, A, 1);
                    cast(&mut g, &real("Revitalize"), A, vec![]);
                }
                resolve(&mut g);
                assert_eq!(g.player(A).unwrap().life, if alt { 22 } else { 23 });
                assert_eq!(hits(&pending(&mut g), x), 1);
            }
            24004 | 24006 => {
                let s = place(&mut g, &c.def, A, H);
                let y = unit(&mut g, A);
                let z = unit(&mut g, B);
                let n = if c.id == 24006 && !alt { 0 } else { 4 };
                let mut dm = Pick {
                    n,
                    ..Default::default()
                };
                for _ in 0..n {
                    dm.objects.push(place(&mut g, &real("Forest"), A, H));
                }
                if n > 0 {
                    dm.targets = vec![O(y), O(z), P(A), P(B)];
                }
                fund(&mut g, "r");
                run_action(&mut g, s, &mut dm);
                assert_eq!(g.stack[0].targets.len(), n as usize);
                assert_eq!(hand(&g, A), 0);
                resolve(&mut g);
                for id in [y, z] {
                    assert_eq!(g.damage_on(id), n);
                }
                for p in [A, B] {
                    assert_eq!(g.player(p).unwrap().life, 20 - n as i32);
                }
            }
            24009 => {
                let x = add(&mut g, A, &c.def);
                let k = key(&g, x);
                let y = add(&mut g, A, &real("Fecundity"));
                cast(&mut g, &real("Wrath of God"), A, vec![]);
                resolve(&mut g);
                get(&g, k, H);
                assert_eq!(hits(&pending(&mut g), y), 0);
            }
            24018 | 24020 => {
                let x = add(&mut g, A, &c.def);
                let y = arrive(
                    &mut g,
                    A,
                    &real(if c.id == 24018 {
                        "Ancestral Blade"
                    } else {
                        "Bonesplitter"
                    }),
                );
                let mut q = pending(&mut g);
                q.entries.retain(|t| t.source == x);
                stack(&mut g, q);
                if c.id == 24020 {
                    let z = add(&mut g, B, &real("Ancestral Blade"));
                    copy_as(&mut g, y, z);
                }
                resolve(&mut g);
                let t = tokens(&g)[0];
                assert_eq!(g.current_name(t).as_deref(), Some("Ancestral Blade"));
                assert_eq!(hits(&pending(&mut g), t), 1);
            }
            24028 | 24030 => {
                let x = add(&mut g, A, &c.def);
                let d = real("Serra Angel");
                let y = add(&mut g, A, &d);
                ability(&mut g, x, false, 1, vec![]);
                resolve(&mut g);
                g.remove_summoning_sickness(y);
                if c.id == 24028 {
                    ability(&mut g, x, false, 2, vec![]);
                    resolve(&mut g);
                    let z = arrive(&mut g, A, &d);
                    g.remove_summoning_sickness(z);
                    assert!(g.current_has_static_ability_id(y, K::DoubleStrike));
                    assert!(!g.current_has_static_ability_id(z, K::DoubleStrike));
                    // Both test Angels are 4/4. Supply a smaller creature so a legal target exists.
                    unit(&mut g, B);
                    assert!(!activate(&g, y).is_empty());
                    assert!(activate(&g, z).is_empty());
                } else {
                    let z = unit(&mut g, B);
                    let a = activate(&g, y).remove(0);
                    act(&mut g, A, a, &mut Aim(O(z))).unwrap();
                    if alt {
                        mutate(&mut g, z, 3);
                    }
                    die(&mut g, y);
                    resolve(&mut g);
                    assert_eq!(g.battlefield.contains(&z), alt);
                }
            }
            24056 | 24057 => {
                let x = add(&mut g, A, &c.def);
                g.set_class_level(x, if alt { 3 } else { 2 });
                let d = CardDefinitionBuilder::new(CardId::new(), "Test Fish")
                    .card_types(vec![Creature])
                    .subtypes(vec![Subtype::Fish])
                    .power_toughness(PowerToughness::fixed(1, 2))
                    .flying()
                    .build();
                effect(&mut g, x, Effect::create_tokens(d, 1));
                let t = tokens(&g)[0];
                let n = if alt { 8 } else { 3 };
                stat(&g, t, n, n);
                assert!(!g.current_has_static_ability_id(t, K::Flying));
                assert!(g.current_subtypes(t).unwrap().contains(&if alt {
                    Subtype::Octopus
                } else {
                    Subtype::Shark
                }));
            }
            24061 | 24062 => {
                let x = add(&mut g, A, &c.def);
                let y = unit(&mut g, A);
                attach(&mut g, x, y);
                let z = add(&mut g, B, &real("Slippery Bogle"));
                let a = top(&mut g, B, &real("Rancor"));
                let k = key(&g, a);
                attack_one(&mut g, y);
                combat_damage(&mut g);
                if c.id == 24061 {
                    decide(&mut g, &mut Select(vec![z]));
                    let t = get(&g, k, F);
                    assert_eq!(g.object(t).unwrap().attached_to, Some(Object(z)));
                } else {
                    choose(&mut g, false);
                    get(&g, k, X);
                    stat(&g, tokens(&g)[0], 1, 1);
                }
            }
            24063 => {
                let x = add(&mut g, A, &c.def);
                let z = add(&mut g, A, &c.def);
                let y = unit(&mut g, A);
                g.remove_summoning_sickness(y);
                attach(&mut g, x, y);
                fund(&mut g, "1");
                options(&mut g, y);
                resolve(&mut g);
                let bait = CounterType::Named("bait".into());
                assert!(g.is_tapped(x) && !g.is_tapped(z));
                assert_eq!(g.counter_count(x, bait), 1);
                assert_eq!(g.counter_count(z, bait), 0);
            }
            24074 | 24075 => {
                let s = place(&mut g, &c.def, A, H);
                fund(&mut g, "1g");
                assert!(!legal(&g, s));
                let y = unit(&mut g, B);
                run_action(&mut g, s, &mut Aim(O(y)));
                resolve(&mut g);
                assert!(tokens(&g).is_empty());
                pending_to_stack(&mut g);
                resolve(&mut g);
                let ts = tokens(&g);
                assert_eq!(ts.len(), 2);
                for t in ts {
                    assert_eq!(g.current_controller(t), Some(A));
                }
            }
            24077 => {
                let y = unit(&mut g, A);
                cast(&mut g, &c.def, A, vec![O(y)]);
                resolve(&mut g);
                stat(&g, y, 4, 7);
                assert!(g.current_has_static_ability_id(y, K::FirstStrike));
                ironsmith::turn::execute_cleanup_step(&mut g);
                stat(&g, y, 1, 4);
                assert!(!g.current_has_static_ability_id(y, K::FirstStrike));
            }
            24078 => {
                let x = add(&mut g, A, &c.def);
                if alt {
                    add(
                        &mut g,
                        A,
                        &CardDefinitionBuilder::new(CardId::new(), "Clue")
                            .card_types(vec![Artifact])
                            .subtypes(vec![Subtype::Clue])
                            .build(),
                    );
                }
                let a = ironsmith::compute_legal_actions(&g, A)
                    .unwrap()
                    .into_iter()
                    .find(|a| matches!(a,LegalAction::ActivateManaAbility{source,..}if *source==x))
                    .unwrap();
                act(&mut g, A, a, &mut First).unwrap();
                assert_eq!(g.player(A).unwrap().mana_pool.total(), 1 + u32::from(alt));
            }
            _ => unreachable!(),
        }
    }
}
fn flames(c: &Case) {
    for alt in [false, true] {
        let mut g = game();
        match c.id {
            24081 | 24082 => {
                for f in &c.faces {
                    g.register_linked_face_definition(f);
                }
                let x = add(&mut g, A, &c.def);
                if c.id == 24082 {
                    let y = arrive(&mut g, A, &real("Viashino Pyromancer"));
                    target(&mut g, P(B));
                    assert_eq!(g.stack[0].object_id, y);
                    resolve(&mut g);
                } else {
                    cast(&mut g, &real("Shock"), A, vec![P(B)]);
                    resolve(&mut g);
                }
                assert_eq!(g.player(B).unwrap().life, 18);
                assert_eq!(hits(&pending(&mut g), x), usize::from(c.id == 24081));
            }
            24087 | 24088 => {
                let x = arrive(&mut g, A, &piece(&[Creature]));
                assert!(g.is_summoning_sick(x));
                let y = add(&mut g, A, &real("Bonesplitter"));
                attach(&mut g, y, x);
                cast(&mut g, &c.def, A, vec![]);
                resolve(&mut g);
                assert!(activate(&g, x).is_empty());
                if alt {
                    g.remove_summoning_sickness(x);
                    assert!(!activate(&g, x).is_empty());
                }
                let a = activate(&g, y).pop().unwrap();
                act(&mut g, A, a, &mut Aim(P(B))).unwrap();
                resolve(&mut g);
                assert_eq!(g.player(B).unwrap().life, 19);
                assert!(g.is_tapped(y) && !g.is_tapped(x));
                stat(&g, x, 3, 4);
            }
            24100 => {
                if alt {
                    add(&mut g, A, &real("Fire Servant"));
                }
                let x = add(&mut g, B, &real("Grizzly Bears"));
                cast(&mut g, &c.def, A, vec![O(x)]);
                resolve(&mut g);
                let n = if alt { 4 } else { 2 };
                assert_eq!(g.damage_on(x), n);
                assert_eq!(g.player(B).unwrap().life, 20 - n as i32);
            }
            24102 => {
                let y = add(&mut g, A, &real("Prodigal Sorcerer"));
                let z = add(&mut g, B, &piece(&[Artifact]));
                let s = place(&mut g, &c.def, A, H);
                fill(&mut g, A, 2);
                fund(&mut g, "1ur");
                run_action(
                    &mut g,
                    s,
                    &mut Pick {
                        targets: vec![P(A), O(z)],
                        modes: vec![0, 1],
                        ..Default::default()
                    },
                );
                assert_eq!(g.stack[0].chosen_modes, Some(vec![0, 1]));
                die(&mut g, y);
                resolve(&mut g);
                assert!(!g.battlefield.contains(&z));
                assert_eq!(hand(&g, A), 2);
            }
            24118 => {
                let x = add(&mut g, A, &c.def);
                let y = unit(&mut g, B);
                g.remove_summoning_sickness(x);
                g.turn.phase = Phase::Combat;
                g.turn.step = Some(Step::DeclareAttackers);
                let mut co = CombatState::default();
                let mut q = TriggerQueue::new();
                ironsmith::apply_attacker_declarations(
                    &mut g,
                    &mut co,
                    &mut q,
                    &[AttackerDeclaration {
                        creature: x,
                        target: AttackTarget::Player(B),
                    }],
                )
                .unwrap();
                g.combat = Some(co);
                put_triggers_on_stack_with_dm(&mut g, &mut q, &mut Aim(O(y))).unwrap();
                assert_eq!(g.stack[0].targets, vec![O(y)]);
                fund(&mut g, "3r");
                let n = if alt { 3 } else { 1 };
                decide(
                    &mut g,
                    &mut Pick {
                        n,
                        ..Default::default()
                    },
                );
                assert_eq!(g.damage_on(y), n);
                assert_eq!(g.player(A).unwrap().mana_pool.total(), 3 - n);
            }
            24156 => {
                let mut g = three();
                let redirect = if alt {
                    let t = unit(&mut g, B);
                    let p = add(&mut g, B, &real("Pariah"));
                    attach(&mut g, p, t);
                    Some(t)
                } else {
                    None
                };
                let s = cast(&mut g, &c.def, A, vec![P(B)]);
                resolve(&mut g);
                if let Some(t) = redirect {
                    assert_eq!(g.damage_on(t), 4);
                }
                let life = g.player(B).unwrap().life;
                effect(
                    &mut g,
                    s,
                    Effect::gain_life_player(3, ChooseSpec::SpecificPlayer(B)),
                );
                effect(
                    &mut g,
                    s,
                    Effect::gain_life_player(3, ChooseSpec::SpecificPlayer(C)),
                );
                assert_eq!(g.player(B).unwrap().life, life);
                assert_eq!(g.player(C).unwrap().life, 23);
            }
            24159 => {
                add(&mut g, A, &real("Craw Wurm"));
                let y = add(&mut g, B, &real("Glorious Anthem"));
                let _ = y;
                let x = add(&mut g, B, &real("Benalish Marshal"));
                let z = add(&mut g, B, &real("Grizzly Bears"));
                cast(&mut g, &c.def, A, vec![O(x)]);
                resolve(&mut g);
                assert!(g.battlefield.contains(&x));
                assert_eq!(g.damage_on(x), 4);
                assert_eq!(g.damage_on(z), 2);
                stat(&g, z, 4, 4);
                sba(&mut g);
                assert!(!g.battlefield.contains(&x));
                stat(&g, z, 3, 3);
            }
            24180 => {
                let x = add(&mut g, A, &c.def);
                let y = unit(&mut g, A);
                attach(&mut g, x, y);
                let z = add(&mut g, B, &piece(&[Artifact]));
                ability(&mut g, x, false, 0, vec![O(z)]);
                if alt {
                    die(&mut g, x);
                }
                choose(&mut g, true);
                assert_eq!(g.battlefield.contains(&z), alt);
            }
            24190 => {
                let x = place(&mut g, &c.def, A, G);
                let k = key(&g, x);
                let q = fire_step(&mut g, Phase::Combat, Step::BeginCombat);
                assert_eq!(hits(&q, x), 0);
                let y = add(&mut g, A, &real("Craw Wurm"));
                let q = fire_step(&mut g, Phase::Combat, Step::BeginCombat);
                assert_eq!(hits(&q, x), 1);
                stack(&mut g, q);
                if alt {
                    die(&mut g, y);
                }
                fund(&mut g, "r");
                choose(&mut g, true);
                get(&g, k, if alt { G } else { F });
                assert_eq!(g.player(A).unwrap().mana_pool.total(), u32::from(alt));
            }
            24206 => {
                for f in &c.faces {
                    g.register_linked_face_definition(f);
                }
                let x = add(&mut g, A, &c.faces[1]);
                fill(&mut g, A, 8);
                attack_one(&mut g, x);
                combat_damage(&mut g);
                resolve(&mut g);
                assert!(!g.exile.is_empty());
                for y in g.objects_in_zone(X) {
                    assert!(g.is_face_down(y));
                    assert!(!g.can_player_look_at_face_down_exiled_card(y, A));
                }
            }
            24243 => {
                let x = add(&mut g, B, &real("Grizzly Bears"));
                let y = add(&mut g, B, &real("Grizzly Bears"));
                let z = unit(&mut g, B);
                cast(&mut g, &c.def, A, vec![]);
                decide(&mut g, &mut Select(vec![if alt { x } else { y }]));
                assert_eq!(g.battlefield.contains(&x), !alt);
                assert_eq!(g.battlefield.contains(&y), alt);
                assert!(g.battlefield.contains(&z));
            }
            _ => unreachable!(),
        }
    }
}
fn last(c: &Case) {
    for alt in [false, true] {
        let mut g = game();
        match c.id {
            24255..=24257 => {
                let d = real(if c.id == 24256 {
                    "Goblin Piker"
                } else {
                    "Solemn Simulacrum"
                });
                let y = place(&mut g, &d, A, H);
                let k = key(&g, y);
                if c.id == 24256 {
                    fund(&mut g, if alt { "r" } else { "1" });
                }
                cast(&mut g, &c.def, A, vec![]);
                decide(&mut g, &mut Select(vec![y]));
                assert!(g.stack.is_empty());
                if c.id == 24256 {
                    get(&g, k, if alt { F } else { G });
                    assert_eq!(g.player(A).unwrap().mana_pool.total(), u32::from(!alt));
                } else {
                    get(&g, k, G);
                    let q = pending(&mut g);
                    assert_eq!(q.entries.len(), 2);
                    stack(&mut g, q);
                    assert_eq!(g.stack.len(), 2);
                }
            }
            24258 => {
                let y = unit(&mut g, B);
                let s = place(&mut g, &c.def, A, H);
                fund(&mut g, "4wr");
                run_action(&mut g, s, &mut Aim(O(y)));
                resolve(&mut g);
                assert_eq!(g.current_controller(y), Some(A));
                if alt {
                    change(&mut g, y, Modification::ChangeController(B));
                    g.turn.active_player = B;
                    g.turn.priority_player = Some(B);
                }
                declare(&mut g, &[y], AttackTarget::Player(if alt { A } else { B }));
                combat_damage(&mut g);
                finish(&mut g);
                assert_eq!(g.player(if alt { B } else { A }).unwrap().life, 21);
            }
            24269 => {
                let y = add(&mut g, B, &real("Elvish Visionary"));
                cast(&mut g, &c.def, A, vec![O(y)]);
                resolve(&mut g);
                let z = tokens(&g)[0];
                assert_eq!(hits(&pending(&mut g), z), 1);
            }
            24271 => {
                let y = unit(&mut g, A);
                if alt {
                    g.tap(y);
                }
                let x = arrive(&mut g, A, &c.def);
                let mut q = pending(&mut g);
                assert_eq!(hits(&q, x), 1);
                put_triggers_on_stack_with_dm(
                    &mut g,
                    &mut q,
                    &mut Pick {
                        modes: vec![0, 1],
                        targets: vec![O(y), O(y)],
                        ..Default::default()
                    },
                )
                .unwrap();
                assert_eq!(g.stack[0].targets, vec![O(y), O(y)]);
                resolve(&mut g);
                assert!(!g.is_tapped(y));
            }
            24296 => {
                let y = place(&mut g, &real("Divination"), B, G);
                let k = key(&g, y);
                fill(&mut g, A, 3);
                cast(&mut g, &c.def, A, vec![O(y)]);
                choose(&mut g, alt);
                get(&g, k, X);
                finish(&mut g);
                get(&g, k, X);
                assert_eq!(hand(&g, A), if alt { 2 } else { 0 });
            }
            24314 => {
                for _ in 0..2 {
                    place(&mut g, &real("Forest"), B, H);
                }
                cast(&mut g, &c.def, A, vec![P(B)]);
                g.player_mut(B)
                    .unwrap()
                    .mana_pool
                    .add(ironsmith::ManaSymbol::Colorless, 1);
                choose(&mut g, alt);
                assert_eq!(hand(&g, B), usize::from(alt));
                assert_eq!(g.player(B).unwrap().mana_pool.total(), u32::from(!alt));
            }
            24315 => {
                let y = unit(&mut g, B);
                let k = key(&g, y);
                if alt {
                    g.add_counters(y, Plus, 2).unwrap();
                    g.add_counters(y, CounterType::Charge, 3).unwrap();
                    g.add_counters(y, CounterType::Flying, 1).unwrap();
                }
                cast(&mut g, &c.def, A, vec![O(y)]);
                resolve(&mut g);
                get(&g, k, X);
                assert_eq!(g.player(A).unwrap().life, if alt { 26 } else { 20 });
            }
            24323 | 24325 => {
                let x = add(&mut g, A, &c.def);
                let y = place(&mut g, &real("Vampire Nighthawk"), A, G);
                let k = key(&g, y);
                let p = if c.id == 24323 { B } else { A };
                cast(&mut g, &real("Reanimate"), p, vec![O(y)]);
                resolve(&mut g);
                let z = get(&g, k, F);
                assert_eq!(g.current_controller(z), Some(p));
                let t = unit(&mut g, if p == B { A } else { B });
                target(&mut g, O(t));
                assert_eq!(g.stack[0].object_id, x);
                if alt {
                    die(&mut g, z);
                }
                let n = g.player(p).unwrap().life;
                resolve(&mut g);
                assert_eq!(g.player(p).unwrap().life, n + 2);
                assert_eq!(g.damage_on(t), 2);
                sba(&mut g);
                assert!(!g.battlefield.contains(&t));
            }
            24335 => {
                let x = add(&mut g, A, &c.def);
                g.remove_summoning_sickness(x);
                let y = unit(&mut g, A);
                fund(&mut g, "2");
                assert!(activate(&g, x).is_empty());
                let z = unit(&mut g, B);
                g.tap(z);
                let a = activate(&g, x).remove(usize::from(alt));
                act(&mut g, A, a, &mut aim(vec![O(y), O(z)])).unwrap();
                resolve(&mut g);
                assert_eq!(g.is_tapped(y), alt);
                assert_eq!(g.is_tapped(z), alt);
            }
            24355 => {
                let x = add(&mut g, A, &c.def);
                let k = key(&g, x);
                let y = add(&mut g, B, &real("Craw Wurm"));
                for _ in 0..3 {
                    place(&mut g, &real("Forest"), A, G);
                }
                fund(&mut g, "w");
                options(&mut g, x);
                resolve(&mut g);
                assert!(g.current_has_static_ability_id(x, K::FirstStrike));
                attack_one(&mut g, x);
                block_many(&mut g, x, &[y]);
                g.turn.step = Some(Step::CombatDamage);
                let co = g.combat.clone().unwrap();
                ironsmith::execute_combat_damage_step(&mut g, &co, true);
                assert_eq!(g.damage_on(y), 3);
                place(&mut g, &real("Forest"), A, H);
                options(&mut g, x);
                resolve(&mut g);
                get(&g, k, X);
                combat_damage(&mut g);
                step(&mut g, true);
                finish(&mut g);
                get(&g, k, F);
            }
            _ => unreachable!(),
        }
    }
}

use ironsmith::effects::{ApplyContinuousEffect, RuntimeModification};
fn copy_as(g: &mut GameState, id: ObjectId, other: ObjectId) {
    let e = Effect::new(ApplyContinuousEffect::new_runtime(
        EffectTarget::Specific(id),
        RuntimeModification::CopyOf {
            source: ChooseSpec::SpecificObject(other),
            preserve_source_abilities: false,
            name_override: None,
            name_override_surface: None,
            add_supertypes: vec![],
            copy_exception_surface: None,
        },
        Until::EndOfTurn,
    ));
    g.push_to_stack(StackEntry::ability(id, A, vec![e]));
    resolve(g);
    assert_eq!(g.current_name(id), g.current_name(other));
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "finale" => finale(c),
        "attacks" => attacks(c),
        "fires" => fires(c),
        "flames" => flames(c),
        "last" => last(c),
        _ => unreachable!(),
    }
}
