//! Ruling probes from Collective Inferno through Compassionate Healer.
use super::myriad::{act, fund};
use super::*;
use ironsmith::{
    AbilityKind, AttackTarget, AttackerDeclaration,
    CardType::*,
    CombatState, DecisionMaker, LegalAction, ManaCost, StackEntry, Step, Target, TriggerQueue,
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
        if c.description == "Choose what to copy as this permanent enters" {
            let donor = c
                .options
                .iter()
                .find(|o| o.legal && o.object_id.is_some_and(|id| self.0.contains(&id)))
                .expect("requested copy donor");
            return vec![donor.index];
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
fn change(g: &mut GameState, x: ObjectId, m: Modification) {
    let id = g.new_object_id();
    g.effect_store.continuous_effects.add_effect(
        ContinuousEffect::new(id, A, EffectTarget::Specific(x), m).until(Until::Forever),
    );
    g.refresh_continuous_state().unwrap();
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
fn inferno(c: &Case) {
    let mut g = game();
    let x = add(&mut g, A, &c.def);
    g.set_chosen_creature_type(x, Subtype::Beast);
    let d = CardDefinitionBuilder::new(CardId::new(), "Stampeding witness")
        .card_types(vec![Creature])
        .subtypes(vec![Subtype::Beast])
        .power_toughness(PowerToughness::fixed(5, 5))
        .trample()
        .lifelink()
        .build();
    let y = add(&mut g, A, &d);
    let b = add(&mut g, B, &real("Grizzly Bears"));
    attack_one(&mut g, y);
    if c.id == 12287 {
        cast(&mut g, &real("Mending Hands"), B, vec![P(B)]);
        resolve(&mut g);
        let mut amounts = vec![];
        for n in [0, 1] {
            let mut h = g.clone();
            let co = h.combat.clone().unwrap();
            h.turn.step = Some(Step::CombatDamage);
            let mut dm = Pick {
                modes: vec![n],
                ..Default::default()
            };
            ironsmith::game_loop::execute_combat_damage_step_with_dm(&mut h, &co, false, &mut dm);
            amounts.push(20 - h.player(B).unwrap().life);
        }
        amounts.sort();
        assert_eq!(amounts, vec![2, 6]);
    } else {
        block_many(&mut g, y, &[b]);
        combat_damage(&mut g);
        assert_eq!(g.damage_on(b), 4);
        assert_eq!(g.player(B).unwrap().life, 14);
        assert_eq!(g.player(A).unwrap().life, 30);
    }
}
fn collective(c: &Case) {
    for alt in [false, true] {
        let mut g = game();
        match c.id {
            12299 => {
                let cmd = add(&mut g, A, &real("Isamaru, Hound of Konda"));
                g.set_as_commander(cmd, A);
                let y = unit(&mut g, A);
                attack_one(&mut g, y);
                fill(&mut g, A, 2);
                let s = place(&mut g, &c.def, A, H);
                fund(&mut g, "2wu");
                run_action(
                    &mut g,
                    s,
                    &mut Pick {
                        modes: vec![0, 1],
                        ..Default::default()
                    },
                );
                assert_eq!(g.stack[0].chosen_modes, Some(vec![0, 1]));
                die(&mut g, cmd);
                resolve(&mut g);
                assert_eq!(tokens(&g).len(), 1);
                assert_eq!(hand(&g, A), 1);
            }
            12302 => {
                // Start with a fully announced spell. Only Twincast offers the
                // new-target choice. The bare copy effect has no such clause.
                let (mode, chosen, other) = if alt {
                    (1, Enchantment, Artifact)
                } else {
                    (0, Artifact, Enchantment)
                };
                let a = add(&mut g, B, &piece(&[chosen]));
                let b = add(&mut g, B, &piece(&[chosen]));
                let z = add(&mut g, B, &piece(&[other]));
                let original = place(&mut g, &c.def, A, S);
                let mut e = StackEntry::new(original, A).with_targets(vec![O(a)]);
                e.chosen_modes = Some(vec![mode]);
                let req = requirements(
                    &g,
                    c.def.spell_effect.as_ref().unwrap(),
                    A,
                    Some(original),
                    e.chosen_modes.as_deref(),
                );
                e.target_assignments = build_target_assignments(&req, &e.targets, 0).unwrap();
                g.push_to_stack(e);
                cast(&mut g, &real("Twincast"), A, vec![O(original)]);
                decide(&mut g, &mut Aim(O(b)));
                assert_eq!(g.stack.len(), 2);
                assert_eq!(g.stack[0].targets, vec![O(a)]);
                assert_eq!(g.stack[1].chosen_modes, Some(vec![mode]));
                assert_eq!(g.stack[1].targets, vec![O(b)]);
                finish(&mut g);
                assert!(g.battlefield.contains(&z));
                assert!(!g.battlefield.contains(&a) && !g.battlefield.contains(&b));
            }
            12313 => {
                for p in [A, B] {
                    fill(&mut g, p, 4);
                }
                fund(&mut g, "2");
                cast(&mut g, &c.def, A, vec![]);
                struct Voyage(bool);
                impl DecisionMaker for Voyage {
                    fn decide_number(&mut self, _: &GameState, c: &NumberContext) -> u32 {
                        if c.player == A {
                            2u32.clamp(c.min, c.max)
                        } else {
                            c.min
                        }
                    }
                    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
                        c.can_accept
                    }
                    fn decide_objects(
                        &mut self,
                        _: &GameState,
                        c: &SelectObjectsContext,
                    ) -> Vec<ObjectId> {
                        c.candidates
                            .iter()
                            .filter(|v| v.legal)
                            .take(usize::from(self.0))
                            .map(|v| v.id)
                            .collect()
                    }
                }
                decide(&mut g, &mut Voyage(alt));
                for p in [A, B] {
                    assert!(
                        g.turn_store
                            .turn_history
                            .player_searched_library_this_turn(p)
                    );
                    assert_eq!(g.player(p).unwrap().library.len(), 4 - usize::from(alt));
                }
                assert_eq!(g.player(A).unwrap().mana_pool.total(), 0);
            }
            12355 => {
                add(&mut g, A, &real("Forest"));
                let x = add(
                    &mut g,
                    A,
                    &real(if alt {
                        "Phantom Tiger"
                    } else {
                        "Elvish Visionary"
                    }),
                );
                let s = cast(&mut g, &c.def, A, vec![]);
                let k = key(&g, s);
                decide(&mut g, &mut Select(vec![x]));
                let y = get(&g, k, F);
                assert_eq!(g.current_name(x), g.current_name(y));
                if alt {
                    assert_eq!(g.counter_count(y, Plus), 2);
                } else {
                    assert_eq!(hits(&pending(&mut g), y), 1);
                }
            }
            12385 => {
                let s = place(&mut g, &c.def, A, H);
                let l = add(&mut g, A, &real("Crystal Vein"));
                fund(&mut g, "gg");
                g.turn.phase = Phase::Combat;
                g.turn.step = Some(Step::BeginCombat);
                assert!(!legal(&g, s));
                change(&mut g, l, Modification::AddSubtypes(vec![Subtype::Desert]));
                let a = action(&g, A, s).expect("Desert allows flash");
                struct Pay(Option<ObjectId>);
                impl DecisionMaker for Pay {
                    fn decide_mana_payment(
                        &mut self,
                        g: &GameState,
                        c: &ironsmith::decisions::context::ManaPaymentContext,
                    ) -> ironsmith::mana_payment::ManaPaymentResponse {
                        if let Some(source) = self.0.take() {
                            ironsmith::mana_payment::ManaPaymentResponse::Activate {
                                source,
                                ability_index: 1,
                            }
                        } else {
                            First.decide_mana_payment(g, c)
                        }
                    }
                }
                let k = key(&g, s);
                act(&mut g, A, a, &mut Pay(Some(l))).unwrap();
                assert!(!g.battlefield.contains(&l));
                resolve(&mut g);
                get(&g, k, F);
            }
            12400 => {
                let x = add(&mut g, A, &c.def);
                g.remove_summoning_sickness(x);
                assert!(g.current_has_static_ability_id(x, K::Defender));
                fund(&mut g, "91");
                options(&mut g, x);
                resolve(&mut g);
                stat(&g, x, 20, 20);
                assert!(g.current_has_static_ability_id(x, K::Defender));
                attack_one(&mut g, x);
                assert_eq!(g.combat.as_ref().unwrap().attackers[0].creature, x);
            }
            12405 => {
                let x = add(&mut g, B, &piece(&[if alt { Artifact } else { Creature }]));
                let s = place(&mut g, &c.def, A, H);
                fund(&mut g, "4u");
                run_action(&mut g, s, &mut Aim(O(x)));
                assert!(!g.is_tapped(x));
                let k = key(&g, g.stack[0].object_id);
                resolve(&mut g);
                let z = get(&g, k, F);
                assert_eq!(g.object(z).unwrap().attached_to, Some(Object(x)));
                assert!(!g.is_tapped(x));
            }
            12408 => {
                let x = add(&mut g, A, &c.def);
                let y = add(&mut g, A, &c.def);
                let a = unit(&mut g, A);
                let b = unit(&mut g, A);
                attach(&mut g, x, a);
                attach(&mut g, y, b);
                attack_one(&mut g, a);
                assert_eq!(g.stack.len(), 1);
                resolve(&mut g);
                die(&mut g, if alt { x } else { y });
                g.refresh_continuous_state().unwrap();
                let blocker = unit(&mut g, B);
                assert!(!ironsmith::can_block(
                    g.object(a).unwrap(),
                    g.object(blocker).unwrap(),
                    &g
                ));
            }
            _ => unreachable!(),
        }
    }
}
fn comet_storm(c: &Case) {
    use ironsmith::{
        PriorityLoopState, PriorityResponse,
        decision::GameProgress,
        game_loop::{
            CastStage, apply_decision_context_with_dm as answer,
            apply_priority_response_with_dm as respond,
        },
    };
    for invalid in [false, true] {
        let mut g = game();
        let bodies = [unit(&mut g, A), unit(&mut g, B), unit(&mut g, B)];
        fund(&mut g, "6rr");
        let s = place(&mut g, &c.def, A, H);
        let i = c
            .def
            .optional_costs
            .iter()
            .position(|p| p.kind == ironsmith_core::OptionalCostKind::Multikicker)
            .unwrap();
        let a = action(&g, A, s).unwrap();
        let mut q = TriggerQueue::new();
        let mut state = PriorityLoopState::new(g.players_in_game());
        let mut progress = respond(
            &mut g,
            &mut q,
            &mut state,
            &PriorityResponse::PriorityAction(a),
            &mut First,
        )
        .unwrap();
        let mut rejected = false;
        for _ in 0..24 {
            let Some(p) = state.pending_cast.as_ref() else {
                break;
            };
            let r = match p.stage {
                CastStage::ChoosingOptionalCosts => PriorityResponse::OptionalCosts(vec![(i, 2)]),
                CastStage::ChoosingX => PriorityResponse::XValue(4),
                CastStage::ChoosingTargets => {
                    let mut ts = bodies.map(O).to_vec();
                    if invalid {
                        if c.id == 12448 {
                            ts[2] = ts[0];
                        } else {
                            ts.pop();
                        }
                        let result = respond(
                            &mut g,
                            &mut q,
                            &mut state,
                            &PriorityResponse::Targets(ts),
                            &mut First,
                        );
                        assert!(
                            result.is_err()
                                || state
                                    .pending_cast
                                    .as_ref()
                                    .is_some_and(|p| p.stage == CastStage::ChoosingTargets)
                        );
                        rejected = true;
                        break;
                    }
                    PriorityResponse::Targets(ts)
                }
                _ => {
                    let GameProgress::NeedsDecisionCtx(ctx) = progress else {
                        panic!("missing decision")
                    };
                    progress = answer(&mut g, &mut q, &mut state, &ctx, &mut First).unwrap();
                    continue;
                }
            };
            progress = respond(&mut g, &mut q, &mut state, &r, &mut First).unwrap();
        }
        if invalid {
            assert!(rejected);
        } else {
            assert!(state.pending_cast.is_none());
            assert_eq!(g.stack[0].optional_costs_paid.times_paid(i), 2);
            assert_eq!(g.stack[0].targets, bodies.map(O).to_vec());
            assert_eq!(g.player(A).unwrap().mana_pool.total(), 0);
            resolve(&mut g);
            for y in bodies {
                assert_eq!(g.damage_on(y), 4);
            }
        }
    }
}
fn celebrant(c: &Case) {
    let mut g = game();
    let x = add(&mut g, A, &c.def);
    let y = unit(&mut g, A);
    g.tap(y);
    g.remove_summoning_sickness(x);
    g.turn.phase = Phase::Combat;
    g.turn.step = Some(Step::DeclareAttackers);
    g.mark_combat_phase_started();
    let mut q = TriggerQueue::new();
    let mut co = CombatState::default();
    ironsmith::game_loop::apply_attacker_declarations_with_dm(
        &mut g,
        &mut co,
        &mut q,
        &[AttackerDeclaration {
            creature: x,
            target: AttackTarget::Player(B),
        }],
        &mut Choose(true),
    )
    .unwrap();
    g.combat = Some(co);
    stack(&mut g, q);
    resolve(&mut g);
    assert!(!g.is_tapped(y));
    assert!(g.is_tapped(x));
    assert_eq!(g.turn_store.additional_phases, vec![Phase::Combat]);
    let s = place(&mut g, &real("Ornithopter"), A, H);
    g.turn.step = Some(Step::EndCombat);
    assert!(!legal(&g, s));
    g.turn.step = Some(Step::BeginCombat);
    assert!(!legal(&g, s));
    main_phase(&mut g);
    assert!(legal(&g, s));
}
fn comet(c: &Case) {
    let mut g = game();
    let x = arrive(&mut g, A, &c.def);
    let j = add(&mut g, A, &real("Jace Beleren"));
    let ability = g
        .current_abilities(j)
        .unwrap()
        .into_iter()
        .find(|a| matches!(&a.kind,AbilityKind::Activated(t)if t.is_loyalty_ability()))
        .unwrap();
    die(&mut g, j);
    change(&mut g, x, Modification::AddAbilityGeneric(ability));
    let choices = activate(&g, x);
    assert_eq!(choices.len(), 2);
    let original = choices[0].clone();
    let mut ordinary = g.clone();
    ordinary.force_next_die_roll(2);
    act(&mut ordinary, A, original.clone(), &mut First).unwrap();
    resolve(&mut ordinary);
    ordinary.turn.priority_player = Some(A);
    assert_eq!(tokens(&ordinary).len(), 2);
    assert!(activate(&ordinary, x).is_empty());
    let before = g.counter_count(x, CounterType::Loyalty);
    g.force_next_die_roll(6);
    act(&mut g, A, original.clone(), &mut First).unwrap();
    resolve(&mut g);
    assert_eq!(g.counter_count(x, CounterType::Loyalty), before + 1);
    for _ in 0..2 {
        g.turn.priority_player = Some(A);
        assert_eq!(activate(&g, x), vec![original.clone()]);
        g.force_next_die_roll(2);
        act(&mut g, A, original.clone(), &mut First).unwrap();
        resolve(&mut g);
    }
    assert!(activate(&g, x).is_empty());
}
fn guild(c: &Case) {
    for alt in [false, true] {
        let mut g = game();
        match c.id {
            12432 => {
                let x = add(&mut g, A, &c.def);
                let d = piece(&[Creature]);
                let a = arrive(&mut g, A, &d);
                ability(&mut g, x, true, 0, vec![]);
                resolve(&mut g);
                let b = arrive(&mut g, A, &d);
                assert_eq!(g.counter_count(a, Plus), 0);
                assert_eq!(g.counter_count(b, Plus), 1);
            }
            12434 => {
                let x = add(&mut g, A, &c.def);
                let y = unit(&mut g, A);
                let z = unit(&mut g, A);
                g.add_counters(y, Plus, 1).unwrap();
                ability(&mut g, x, true, 1, vec![O(y), O(z)]);
                if alt {
                    g.remove_counters(y, Plus, 1, None, None).unwrap();
                }
                resolve(&mut g);
                assert_eq!(g.counter_count(y, Plus), 0);
                assert_eq!(g.counter_count(z, Plus), u32::from(!alt));
            }
            12444 => {
                let x = add(&mut g, A, &c.def);
                for _ in 0..3 {
                    top(&mut g, A, &real("Grizzly Bears"));
                }
                ability(&mut g, x, false, 0, vec![P(B)]);
                choose(&mut g, alt);
                assert_eq!(hand(&g, A), if alt { 3 } else { 0 });
                assert_eq!(
                    g.player(A).unwrap().graveyard.len(),
                    if alt { 0 } else { 3 }
                );
                assert_eq!(g.player(B).unwrap().life, if alt { 20 } else { 14 });
                assert!(g.stack.is_empty());
            }
            12477 => {
                let x = unit(&mut g, A);
                g.add_accessible_pt_sticker(A, 2, 5, 5);
                let s = place(&mut g, &c.def, A, S);
                g.push_to_stack(StackEntry::new(s, A).with_chosen_modes(Some(vec![2, 3])));
                decide(&mut g, &mut Select(vec![x]));
                assert_eq!(
                    g.sticker_count_on_object(
                        x,
                        ironsmith::events::KeywordActionKind::PowerToughnessSticker,
                        None
                    ),
                    1
                );
                stat(&g, x, 5, 5);
            }
            12481 => {
                g.player_mut(A).unwrap().life = 1;
                let y = place(
                    &mut g,
                    &real(if alt {
                        "Platinum Angel"
                    } else {
                        "Elvish Visionary"
                    }),
                    A,
                    G,
                );
                let k = key(&g, y);
                cast(&mut g, &c.def, A, vec![O(y)]);
                resolve(&mut g);
                assert!(g.player(A).unwrap().life <= 0);
                get(&g, k, F);
                sba(&mut g);
                assert_eq!(g.player(A).unwrap().has_lost, !alt);
                assert_eq!(hand(&g, A), 0);
            }
            _ => unreachable!(),
        }
    }
}
fn commanders(c: &Case) {
    for alt in [false, true] {
        let mut g = game();
        match c.id {
            12492 | 12493 => {
                let x = add(&mut g, A, &c.def);
                let y = unit(&mut g, A);
                let z = top(&mut g, A, &real("Grizzly Bears"));
                let k = key(&g, z);
                let other = place(&mut g, &real("Grizzly Bears"), A, X);
                use ironsmith::grant_registry::{GrantSource, PlayFromConstraints};
                g.effect_store.grant_registry.grant_play_from_to_card(
                    other,
                    X,
                    A,
                    PlayFromConstraints::default(),
                    GrantSource::Effect {
                        source_id: y,
                        expires_end_of_turn: g.turn.turn_number,
                    },
                );
                fund(&mut g, "g");
                assert!(!legal(&g, other));
                attack_one(&mut g, y);
                assert!(!g.creature_attacked_this_turn(x));
                assert_eq!(g.stack.len(), 1);
                resolve(&mut g);
                let z = get(&g, k, X);
                main_phase(&mut g);
                let selected = if c.id == 12493 { other } else { z };
                play(&mut g, selected);
                assert_eq!(g.player(A).unwrap().mana_pool.total(), 0);
                resolve(&mut g);
                assert_eq!(g.battlefield.len(), 3);
            }
            12495 => {
                let x = add(&mut g, A, &c.def);
                let n = if alt { 2 } else { 1 };
                for _ in 0..n {
                    ability(&mut g, x, true, 0, vec![]);
                    resolve(&mut g);
                }
                attack_one(&mut g, x);
                assert_eq!(g.stack.len(), n);
                finish(&mut g);
                assert_eq!(g.player(B).unwrap().life, 20 - n as i32);
            }
            12496 => {
                let y = place(&mut g, &real("Forest"), B, G);
                let x = arrive(&mut g, A, &c.def);
                let mut q = pending(&mut g);
                assert_eq!(hits(&q, x), 1);
                struct Mode(Option<ObjectId>);
                impl DecisionMaker for Mode {
                    fn decide_options(
                        &mut self,
                        _: &GameState,
                        _: &SelectOptionsContext,
                    ) -> Vec<usize> {
                        vec![0]
                    }
                    fn decide_targets(&mut self, _: &GameState, _: &TargetsContext) -> Vec<Target> {
                        self.0.map(O).into_iter().collect()
                    }
                }
                put_triggers_on_stack_with_dm(&mut g, &mut q, &mut Mode(alt.then_some(y))).unwrap();
                assert_eq!(g.stack[0].targets.len(), usize::from(alt));
                if alt {
                    g.move_object_by_effect(y, X).unwrap();
                }
                resolve(&mut g);
                assert_eq!(g.player(A).unwrap().life, if alt { 20 } else { 22 });
            }
            12541 | 12542 => {
                let x = add(&mut g, A, &c.def);
                let kind = CounterType::Named("ingredient".into());
                g.add_counters(x, kind, 1).unwrap();
                let y = place(&mut g, &real("Ornithopter"), A, H);
                let k = key(&g, y);
                play(&mut g, y);
                if g.stack.len() == 1 {
                    pending_to_stack(&mut g);
                }
                assert_eq!(g.stack.len(), 2);
                let n = if alt { 2 } else { 1 };
                g.add_counters(x, kind, n).unwrap();
                if c.id == 12541 {
                    die(&mut g, x);
                }
                resolve(&mut g);
                if c.id == 12542 {
                    g.add_counters(x, kind, 2).unwrap();
                }
                resolve(&mut g);
                let z = get(&g, k, F);
                assert_eq!(g.counter_count(z, Plus), n + 1);
            }
            12555 => {
                let x = add(&mut g, A, &c.def);
                g.remove_summoning_sickness(x);
                assert!(activate(&g, x).is_empty());
                assert!(!g.is_tapped(x));
                fill(&mut g, A, 1);
                attack_one(&mut g, x);
                assert!(g.is_tapped(x));
                if g.stack.is_empty() {
                    pending_to_stack(&mut g);
                }
                assert_eq!(g.stack.len(), 1);
                resolve(&mut g);
                assert_eq!(g.player(A).unwrap().life, 21);
            }
            _ => unreachable!(),
        }
    }
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "inferno" => inferno(c),
        "collective" => collective(c),
        "celebrant" => celebrant(c),
        "comet_storm" => comet_storm(c),
        "comet" => comet(c),
        "guild" => guild(c),
        "commanders" => commanders(c),
        _ => unreachable!(),
    }
}
