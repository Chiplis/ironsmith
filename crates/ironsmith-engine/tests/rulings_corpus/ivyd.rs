//! Innocent Traveler through Invasion of Kylem.
use super::myriad::{act, fund};
use super::*;
use ironsmith::ability::ActivatedAbilityRuntimeExt;
use ironsmith::{
    AbilityKind, AttackTarget, AttackerDeclaration, ChooseSpec, CombatState, DecisionMaker, Effect,
    LegalAction, StackEntry, StaticAbility, Step, Subtype, Target, TriggerQueue, Until,
    continuous::{ContinuousEffect, EffectTarget, Modification},
    decision::{BlockerDeclaration, SelectFirstDecisionMaker as First},
    decisions::context::{
        BooleanContext, NumberContext, SelectObjectsContext, SelectOptionsContext, TargetsContext,
    },
    game_loop::{
        apply_multiplayer_blocker_declarations, execute_combat_damage_step,
        generate_and_queue_step_triggers, put_triggers_on_stack_with_dm,
        queue_combat_damage_triggers, resolve_stack_entry_with, try_drain_pending_trigger_events,
    },
    rules::state_based::apply_state_based_actions_with,
};
const BF: Zone = Zone::Battlefield;
const P: CounterType = CounterType::PlusOnePlusOne;
#[derive(Default)]
struct Pick {
    choice: Option<ObjectId>,
    target: Option<Target>,
    decline: bool,
    number: Option<u32>,
}
impl DecisionMaker for Pick {
    fn decide_number(&mut self, g: &GameState, c: &NumberContext) -> u32 {
        self.number
            .map_or_else(|| First.decide_number(g, c), |n| n.clamp(c.min, c.max))
    }
    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        !self.decline && c.can_accept
    }
    fn decide_objects(&mut self, g: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
        if let Some(id) = self.choice
            && c.candidates.iter().any(|v| v.legal && v.id == id)
        {
            return vec![id];
        }
        First.decide_objects(g, c)
    }
    fn decide_targets(&mut self, g: &GameState, c: &TargetsContext) -> Vec<Target> {
        if let Some(t) = self.target.clone() {
            assert!(c.requirements[0].legal_targets.contains(&t));
            vec![t]
        } else {
            First.decide_targets(g, c)
        }
    }
    fn decide_options(&mut self, g: &GameState, c: &SelectOptionsContext) -> Vec<usize> {
        if let Some(v) = c.options.iter().find(|v| {
            v.legal
                && if self.decline {
                    v.description.contains("return")
                } else {
                    self.choice.is_some() && v.object_id == self.choice
                }
        }) {
            return vec![v.index];
        }
        First.decide_options(g, c)
    }
}
fn d(n: &str) -> CardDefinition {
    subject(&json!({"route":n.to_lowercase().split(|c:char|!c.is_ascii_alphanumeric()).filter(|s|!s.is_empty()).collect::<Vec<_>>().join("-"),"faces":[n]})).remove(0)
}
fn add(g: &mut GameState, n: &str, p: PlayerId) -> ObjectId {
    g.create_object_from_definition(&d(n), p, BF)
}
fn resolve(g: &mut GameState, mut dm: Pick) {
    resolve_stack_entry_with(g, &mut dm)
        .unwrap()
        .expect_complete();
    g.refresh_continuous_state().unwrap();
}
fn pop(g: &mut GameState) {
    resolve(g, Pick::default())
}
fn play(g: &mut GameState, def: &CardDefinition, ts: &[ObjectId], dm: Pick) -> ObjectId {
    let x = g.create_object_from_definition(def, A, Zone::Stack);
    let key = g.object(x).unwrap().stable_id;
    let mut e = StackEntry::new(x, A);
    e.targets = ts.iter().copied().map(Target::Object).collect();
    if ts.len() > 1 {
        let req = ironsmith::game_loop::extract_target_requirements_from_program_with_modes(
            g,
            def.spell_effect.as_ref().unwrap(),
            A,
            Some(x),
            None,
        );
        e.target_assignments =
            ironsmith::game_loop::build_target_assignments(&req, &e.targets, 0).unwrap();
    }
    g.push_to_stack(e);
    resolve(g, dm);
    g.find_object_by_stable_id(key).unwrap()
}
fn pending(g: &mut GameState) -> TriggerQueue {
    let mut q = TriggerQueue::new();
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    q
}
fn stack(g: &mut GameState, mut q: TriggerQueue, x: ObjectId, n: usize, t: Option<Target>) {
    q.entries.retain(|v| v.source == x);
    assert_eq!(q.entries.len(), n);
    put_triggers_on_stack_with_dm(
        g,
        &mut q,
        &mut Pick {
            target: t,
            ..Default::default()
        },
    )
    .unwrap();
}
const BEAR: &str = "Runeclaw Bear";
fn change(g: &mut GameState, x: ObjectId, m: Modification) {
    let id = g.new_object_id();
    g.effect_store.continuous_effects.add_effect(
        ContinuousEffect::new(id, A, EffectTarget::Specific(x), m).until(Until::Forever),
    );
    g.refresh_continuous_state().unwrap();
}
fn permanent(g: &mut GameState, c: &Case) -> ObjectId {
    g.create_object_from_definition(&c.def, A, BF)
}
fn sba(g: &mut GameState) {
    apply_state_based_actions_with(g, &mut First).unwrap();
    g.refresh_continuous_state().unwrap();
}
fn step(g: &mut GameState, x: ObjectId, s: Step, t: Option<ObjectId>) {
    g.turn.phase = if s == Step::End {
        Phase::Ending
    } else if s == Step::Upkeep {
        Phase::Beginning
    } else {
        Phase::Combat
    };
    g.turn.step = Some(s);
    let mut q = TriggerQueue::new();
    generate_and_queue_step_triggers(g, &mut q);
    stack(g, q, x, 1, t.map(Target::Object));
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
fn activate(g: &mut GameState, x: ObjectId, n: usize, cost: &str, t: Option<ObjectId>) {
    fund(g, cost);
    g.turn.priority_player = Some(A);
    g.refresh_continuous_state().unwrap();
    let a = action(g, x, n).expect("expected activation");
    let mut dm = Pick {
        target: t.map(Target::Object),
        ..Default::default()
    };
    act(g, A, a, &mut dm).unwrap();
}
fn attack(g: &mut GameState, ids: &[ObjectId]) -> TriggerQueue {
    g.turn.phase = Phase::Combat;
    g.turn.step = Some(Step::DeclareAttackers);
    g.mark_combat_phase_started();
    g.refresh_continuous_state().unwrap();
    let mut q = TriggerQueue::new();
    let mut combat = CombatState::default();
    let attacks: Vec<_> = ids
        .iter()
        .map(|&x| AttackerDeclaration {
            creature: x,
            target: AttackTarget::Player(B),
        })
        .collect();
    ironsmith::apply_attacker_declarations(g, &mut combat, &mut q, &attacks).unwrap();
    g.combat = Some(combat);
    q
}
fn pt(g: &mut GameState, x: ObjectId, a: i32, b: i32) {
    g.refresh_continuous_state().unwrap();
    assert_eq!(
        (g.current_power(x), g.current_toughness(x)),
        (Some(a), Some(b))
    );
}
fn out(g: &mut GameState, x: ObjectId) {
    g.move_object_by_effect(x, Zone::Exile).unwrap();
    g.refresh_continuous_state().unwrap();
}
fn bear(g: &mut GameState) -> ObjectId {
    add(g, BEAR, A)
}
fn give(g: &mut GameState, n: &str, z: Zone) -> ObjectId {
    g.create_object_from_definition(&d(n), A, z)
}
fn begin(g: &mut GameState, x: ObjectId) {
    g.remove_summoning_sickness(x);
    attack(g, &[x]);
}
fn hit(g: &mut GameState, first: bool) -> TriggerQueue {
    g.turn.step = Some(Step::CombatDamage);
    let co = g.combat.clone().unwrap();
    let ev = execute_combat_damage_step(g, &co, first);
    let mut q = TriggerQueue::new();
    queue_combat_damage_triggers(g, &ev, &mut q);
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    q
}
fn library(g: &mut GameState) {
    for _ in 0..6 {
        give(g, BEAR, Zone::Library);
    }
}
fn hand(g: &GameState) -> usize {
    g.player(A).unwrap().hand.len()
}
fn block(g: &mut GameState, ds: &[(ObjectId, ObjectId)]) -> TriggerQueue {
    g.turn.step = Some(Step::DeclareBlockers);
    let mut combat = g.combat.take().unwrap();
    let ds = ds
        .iter()
        .map(|&(b, x)| BlockerDeclaration {
            blocker: b,
            blocking: x,
        })
        .collect::<Vec<_>>();
    let mut q = TriggerQueue::new();
    apply_multiplayer_blocker_declarations(g, &mut combat, &mut q, &ds).unwrap();
    g.combat = Some(combat);
    q
}
fn actions(g: &GameState, id: ObjectId) -> Vec<LegalAction> {
    ironsmith::compute_legal_actions(g, A)
        .unwrap()
        .into_iter()
        .filter(|a| matches!(a,LegalAction::CastSpell{spell_id,..} if *spell_id==id))
        .collect()
}
fn fresh(g: &mut GameState, s: ObjectId, t: Option<Target>) {
    let q = pending(g);
    stack(g, q, s, 1, t);
}
fn kind(g: &GameState, s: Subtype) -> Vec<ObjectId> {
    g.objects_in_zone(BF)
        .into_iter()
        .filter(|&x| g.current_has_subtype(x, s))
        .collect()
}
fn actual(g: &mut GameState, z: ObjectId, dm: &mut Pick) {
    let a = actions(g, z).into_iter().next().expect("cast available");
    act(g, A, a, dm).unwrap();
}
const GY: Zone = Zone::Graveyard;
fn hit_object(g: &mut GameState, x: ObjectId, y: ObjectId, n: i32) {
    g.push_to_stack(StackEntry::ability(
        x,
        A,
        vec![Effect::deal_damage(n, ChooseSpec::SpecificObject(y))],
    ));
    pop(g);
}
fn all(g: &mut GameState, mut q: TriggerQueue) {
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    put_triggers_on_stack_with_dm(g, &mut q, &mut First).unwrap();
}
fn drain(g: &mut GameState) {
    for _ in 0..12 {
        if g.stack.is_empty() {
            break;
        }
        pop(g);
    }
    assert!(g.stack.is_empty());
}
fn phase(g: &mut GameState, s: Step) {
    g.turn.phase = if s == Step::End {
        Phase::Ending
    } else {
        Phase::Combat
    };
    g.turn.step = Some(s);
    let mut q = TriggerQueue::new();
    generate_and_queue_step_triggers(g, &mut q);
    all(g, q);
}
fn choose(y: ObjectId) -> Pick {
    Pick {
        target: Some(Target::Object(y)),
        choice: Some(y),
        ..Default::default()
    }
}
fn decline() -> Pick {
    Pick {
        decline: true,
        ..Default::default()
    }
}
fn discard(g: &mut GameState, x: ObjectId) -> ObjectId {
    g.move_object_by_effect(x, GY).unwrap()
}
fn spell(g: &mut GameState, c: &Case) -> ObjectId {
    g.create_object_from_definition(&c.def, A, Zone::Hand)
}
use Target::{Object as O, Player as Pl};
use ironsmith::{
    PriorityLoopState, PriorityResponse,
    decision::GameProgress,
    decisions::context::DecisionContext,
    game_loop::{CastStage, apply_decision_context_with_dm, apply_priority_response_with_dm},
};
fn modal(g: &mut GameState, id: ObjectId, modes: &[usize], targets: &[Target]) -> TriggerQueue {
    let action = ironsmith::compute_legal_actions(g, A)
        .unwrap()
        .into_iter()
        .find(|a| {
            matches!(a,
        LegalAction::CastSpell{spell_id,..} if *spell_id==id)
        })
        .expect("cast offered");
    let mut state = PriorityLoopState::new(g.players_in_game());
    let mut q = TriggerQueue::new();
    let mut progress = apply_priority_response_with_dm(
        g,
        &mut q,
        &mut state,
        &PriorityResponse::PriorityAction(action),
        &mut First,
    )
    .unwrap();
    let mut prompted = false;
    for _ in 0..26 {
        if state.pending_cast.is_none() && state.pending_method_selection.is_none() {
            break;
        }
        let GameProgress::NeedsDecisionCtx(ctx) = progress else {
            panic!("announcement paused")
        };
        let answer = match &ctx {
            _ if state
                .pending_cast
                .as_ref()
                .is_some_and(|p| p.stage == CastStage::ChoosingOptionalCosts) =>
            {
                Some(PriorityResponse::OptionalCosts(vec![(0, 1)]))
            }
            DecisionContext::Modes(m) => {
                assert!(!m.spec.allow_repeated_modes);
                assert!(!prompted);
                prompted = true;
                for &i in modes {
                    assert!(m.spec.modes[i].legal, "mode {i} unavailable");
                }
                if modes.is_empty() {
                    assert_eq!(m.spec.min_modes, 0);
                }
                Some(PriorityResponse::Modes(modes.to_vec()))
            }
            DecisionContext::Targets(t) if !targets.is_empty() => {
                if modes == [1, 2] {
                    assert!(
                        !t.requirements
                            .last()
                            .unwrap()
                            .legal_targets
                            .contains(&targets[0])
                    );
                }
                Some(PriorityResponse::Targets(targets.to_vec()))
            }
            _ => None,
        };
        progress = if let Some(r) = answer {
            apply_priority_response_with_dm(g, &mut q, &mut state, &r, &mut First)
        } else {
            apply_decision_context_with_dm(g, &mut q, &mut state, &ctx, &mut First)
        }
        .unwrap();
    }
    assert!(prompted && state.pending_cast.is_none());
    // The final priority response can already have stacked the triggers
    // caused by the announcement. The single spell must be below them.
    assert_eq!(g.stack.iter().filter(|entry| !entry.is_ability).count(), 1);
    assert!(!g.stack[0].is_ability);
    assert_eq!(
        g.stack[0].chosen_modes.as_deref().unwrap_or_default(),
        modes
    );
    if !targets.is_empty() {
        assert_eq!(g.stack[0].targets, targets);
    }
    q
}
fn enter(g: &mut GameState, c: &Case, t: Option<Target>) -> ObjectId {
    let s = play(g, &c.def, &[], Pick::default());
    fresh(g, s, t);
    s
}
fn mana(g: &mut GameState, id: ObjectId) {
    let i = g
        .current_abilities(id)
        .unwrap()
        .iter()
        .position(
            |a| matches!(&a.kind,AbilityKind::Activated(v) if v.is_runtime_mana_ability(g,id,A)),
        )
        .unwrap();
    ironsmith::special_actions::perform_activate_mana_ability(g, A, id, i, &mut First).unwrap();
}
fn lose(g: &mut GameState, s: ObjectId, n: i32) {
    g.push_to_stack(StackEntry::ability(
        s,
        A,
        vec![Effect::deal_damage(n, ChooseSpec::SpecificPlayer(A))],
    ));
    pop(g);
}
fn link(g: &mut GameState, c: &Case) {
    for f in &c.faces {
        g.register_linked_face_definition(f);
    }
}
fn start(c: &Case) {
    let mut g = game();
    match c.id {
        33151 => {
            let other = PlayerId(2);
            for take in [true, false] {
                let mut h = GameState::new(vec!["A".into(), "B".into(), "C".into()], 20);
                h.turn.active_player = A;
                link(&mut h, c);
                let x = permanent(&mut h, c);
                let b = add(&mut h, BEAR, B);
                let w = add(&mut h, BEAR, other);
                step(&mut h, x, Step::Upkeep, None);
                struct Sac(bool, Vec<PlayerId>, ObjectId, ObjectId);
                impl DecisionMaker for Sac {
                    fn decide_boolean(&mut self, g: &GameState, c: &BooleanContext) -> bool {
                        assert!(g.battlefield.contains(&self.2) && g.battlefield.contains(&self.3));
                        if self.1.last() != Some(&c.player) {
                            self.1.push(c.player);
                        }
                        self.0 && c.can_accept
                    }
                    fn decide_objects(
                        &mut self,
                        g: &GameState,
                        c: &SelectObjectsContext,
                    ) -> Vec<ObjectId> {
                        assert!(g.battlefield.contains(&self.2) && g.battlefield.contains(&self.3));
                        if self.1.last() != Some(&c.player) {
                            self.1.push(c.player);
                        }
                        if self.0 {
                            vec![if c.player == B { self.2 } else { self.3 }]
                        } else {
                            vec![]
                        }
                    }
                }
                let mut dm = Sac(take, vec![], b, w);
                resolve_stack_entry_with(&mut h, &mut dm)
                    .unwrap()
                    .expect_complete();
                if take {
                    assert_eq!(dm.1, vec![B, other]);
                }
                for y in [b, w] {
                    assert_eq!(h.battlefield.contains(&y), !take);
                }
                assert_eq!(h.is_transformed_permanent(x), !take);
            }
        }
        33173 => {
            let x = permanent(&mut g, c);
            let y = add(&mut g, "Forest", A);
            g.tap(y);
            let z = give(&mut g, "Shock", Zone::Hand);
            fund(&mut g, "r");
            step(&mut g, x, Step::End, None);
            assert!(!actions(&g, z).is_empty());
            pop(&mut g);
            assert!(!g.is_tapped(y));
            assert!(actions(&g, z).is_empty());
        }
        33195 => {
            let x = add(&mut g, "Goblin Arsonist", A);
            begin(&mut g, x);
            play(&mut g, &c.def, &[x], Pick::default());
            assert!(!g.battlefield.contains(&x));
            fresh(&mut g, x, Some(Pl(B)));
            pop(&mut g);
            assert_eq!(g.player(B).unwrap().life, 20);
        }
        33213 | 33214 | 33216 => {
            let w = add(&mut g, "Reckless Fireweaver", A);
            for _ in 0..9 {
                give(&mut g, BEAR, GY);
            }
            enter(&mut g, c, None);
            struct Twice(usize);
            impl DecisionMaker for Twice {
                fn decide_boolean(&mut self, g: &GameState, c: &BooleanContext) -> bool {
                    assert_eq!(g.player(B).unwrap().life, 20);
                    self.0 += 1;
                    assert!(self.0 <= 3);
                    c.can_accept && self.0 <= 2
                }
                fn decide_objects(
                    &mut self,
                    g: &GameState,
                    c: &SelectObjectsContext,
                ) -> Vec<ObjectId> {
                    assert_eq!(g.player(B).unwrap().life, 20);
                    assert!(g.stack.is_empty());
                    c.candidates
                        .iter()
                        .filter(|v| v.legal)
                        .take(if g.exile.len() < 6 { 3 } else { 0 })
                        .map(|v| v.id)
                        .collect()
                }
            }
            resolve_stack_entry_with(&mut g, &mut Twice(0))
                .unwrap()
                .expect_complete();
            assert_eq!(g.exile.len(), 6);
            assert_eq!(kind(&g, Subtype::Food).len(), 3);
            assert_eq!(g.player(B).unwrap().life, 20);
            let q = pending(&mut g);
            stack(&mut g, q, w, 3, None);
            drain(&mut g);
            assert_eq!(g.player(B).unwrap().life, 17);
        }
        33237 | 33246 | 33254 | 33257 | 33258 => {
            let x = add(&mut g, BEAR, B);
            let y = give(&mut g, "Blood Artist", GY);
            let k = g.object(y).unwrap().stable_id;
            let z = spell(&mut g, c);
            fund(
                &mut g,
                match c.id {
                    33237 => "3gg",
                    33246 => "5uuu",
                    _ => "4bbb",
                },
            );
            let (modes, targets) = match c.id {
                33237 => (vec![0], vec![O(x)]),
                33246 => (vec![1], vec![]),
                _ => (vec![1, 2], vec![O(y), O(x)]),
            };
            library(&mut g);
            modal(&mut g, z, &modes, &targets);
            assert!(g.stack[0].optional_costs_paid.was_kicked());
            if c.id >= 33254 {
                assert!(!g.battlefield.contains(&y));
                pop(&mut g);
                assert!(!g.battlefield.contains(&x));
                let a = g.find_object_by_stable_id(k).unwrap();
                assert!(g.battlefield.contains(&a));
                let q = pending(&mut g);
                assert_eq!(q.entries.iter().filter(|v| v.source == a).count(), 1);
            } else {
                pop(&mut g);
                if c.id == 33237 {
                    assert_eq!(g.counter_count(x, P), 2);
                } else {
                    assert_eq!(hand(&g), 2);
                }
            }
        }
        33267 => {
            for n in ["Bone Splinters", "Force of Will"] {
                let mut h = game();
                let victim = add(&mut h, BEAR, B);
                give(&mut h, "Flying Men", Zone::Hand);
                let y = h.create_object_from_definition(&d(n), B, Zone::Library);
                let k = h.object(y).unwrap().stable_id;
                let z = h.create_object_from_definition(&c.def, A, Zone::Stack);
                h.object_mut(z).unwrap().x_value = Some(1);
                let mut e = StackEntry::new(z, A).with_targets(vec![Pl(B)]);
                e.x_value = Some(1);
                h.push_to_stack(e);
                pop(&mut h);
                let t = h.find_object_by_stable_id(k).unwrap();
                assert_eq!(h.object(t).unwrap().zone, Zone::Exile);
                if n == "Bone Splinters" {
                    assert!(actions(&h, t).is_empty());
                    let a = bear(&mut h);
                    actual(
                        &mut h,
                        t,
                        &mut Pick {
                            choice: Some(a),
                            target: Some(O(victim)),
                            ..Default::default()
                        },
                    );
                    assert!(!h.battlefield.contains(&a));
                    assert_eq!(h.player(A).unwrap().life, 19);
                } else {
                    let v = h.create_object_from_definition(&d(BEAR), B, Zone::Stack);
                    h.push_to_stack(StackEntry::new(v, B));
                    let a = actions(&h, t);
                    assert_eq!(a.len(), 1);
                    actual(&mut h, t, &mut choose(v));
                    assert_eq!(h.player(A).unwrap().life, 15);
                    assert_eq!(hand(&h), 1);
                }
            }
        }
        33274 => {
            let x = permanent(&mut g, c);
            let e = StackEntry::ability(
                x,
                A,
                vec![Effect::create_token_copy(ChooseSpec::SpecificObject(x))],
            );
            g.push_to_stack(e);
            pop(&mut g);
            let t = g.battlefield.iter().copied().find(|&v| v != x).unwrap();
            out(&mut g, x);
            change(
                &mut g,
                t,
                Modification::AddCardTypes(vec![CardType::Creature]),
            );
            g.remove_summoning_sickness(t);
            mana(&mut g, t);
            assert!(g.is_tapped(t));
            assert_eq!(g.player(A).unwrap().mana_pool.total(), 1);
        }
        33364 => {
            let x = permanent(&mut g, c);
            let z = give(&mut g, "Shrapnel Blast", Zone::Hand);
            fund(&mut g, "r");
            actual(
                &mut g,
                z,
                &mut Pick {
                    choice: Some(x),
                    target: Some(Pl(B)),
                    ..Default::default()
                },
            );
            assert!(!g.battlefield.contains(&x));
            pop(&mut g);
            assert_eq!(g.player(B).unwrap().life, 15);
        }
        _ => unreachable!(),
    }
}
fn main_phase(g: &mut GameState, p: PlayerId) {
    g.turn.active_player = p;
    g.turn.priority_player = Some(p);
    g.turn.phase = Phase::NextMain;
    g.turn.step = None;
    g.combat = None;
    g.refresh_continuous_state().unwrap();
}
fn middle(c: &Case) {
    let mut g = game();
    match c.id {
        33377 => {
            let x = permanent(&mut g, c);
            let y = bear(&mut g);
            give(&mut g, BEAR, Zone::Hand);
            g.remove_summoning_sickness(x);
            g.remove_summoning_sickness(y);
            fund(&mut g, "1bb");
            let a = action(&g, x, 0).unwrap();
            act(
                &mut g,
                A,
                a,
                &mut Pick {
                    target: Some(Pl(A)),
                    ..Default::default()
                },
            )
            .unwrap();
            pop(&mut g);
            g.turn.phase = Phase::Combat;
            g.turn.step = Some(Step::DeclareAttackers);
            assert!(!super::myriad::attacks(&g, &[]));
            g.tap(y);
            attack(&mut g, &[]);
            phase(&mut g, Step::End);
            drain(&mut g);
            assert_eq!(g.player(A).unwrap().life, 20);
            assert!(g.battlefield.contains(&y));
        }
        33379..=33381 => {
            let y = add(&mut g, BEAR, B);
            if c.id == 33381 {
                play(&mut g, &d("Ice Over"), &[y], Pick::default());
            }
            let x = play(&mut g, &c.def, &[y], Pick::default());
            g.tap(y);
            activate(&mut g, x, 0, "", None);
            assert!(g.is_tapped(y));
            if c.id == 33380 {
                play(&mut g, &d("Giant Growth"), &[y], Pick::default());
                pt(&mut g, y, 5, 5);
                assert!(g.is_tapped(y));
            }
            pop(&mut g);
            assert!(!g.is_tapped(y));
            assert!(action(&g, x, 0).is_none());
        }
        33382 | 33383 => {
            let y = add(&mut g, BEAR, B);
            let x = play(&mut g, &c.def, &[y], Pick::default());
            phase(&mut g, Step::End);
            assert!(g.stack.is_empty());
            g.next_turn();
            g.turn.active_player = B;
            step(&mut g, y, Step::End, None);
            if c.id == 33383 {
                out(&mut g, x);
            }
            pop(&mut g);
            assert!(!g.battlefield.contains(&y));
            assert_eq!(g.player(B).unwrap().graveyard.len(), 1);
        }
        33395 => {
            let t = creature(&mut g, "Witness", 1, 30);
            link(&mut g, c);
            for _ in 0..2 {
                play(&mut g, &c.faces[0], &[], Pick::default());
            }
            let s = bear(&mut g);
            hit_object(&mut g, s, t, 1);
            assert_eq!(g.damage_on(t), 4);
            play(&mut g, &c.faces[0], &[], Pick::default());
            hit_object(&mut g, s, t, 1);
            assert_eq!(g.damage_on(t), 12);
        }
        33409 | 33410 => {
            let y = g.create_object_from_definition(&d(BEAR), B, Zone::Hand);
            let x = enter(&mut g, c, None);
            if c.id == 33409 {
                out(&mut g, x);
                pop(&mut g);
                assert!(g.player(B).unwrap().hand.contains(&y));
            } else {
                pop(&mut g);
                assert_eq!(g.exile.len(), 1);
                let z = g.exile[0];
                let t = discard(&mut g, z);
                out(&mut g, x);
                assert!(g.player(B).unwrap().hand.is_empty());
                assert!(g.player(B).unwrap().graveyard.contains(&t));
            }
        }
        33420 => {
            library(&mut g);
            let y = add(&mut g, "Shivan Dragon", A);
            change(&mut g, y, Modification::AddAbility(StaticAbility::shroud()));
            activate(&mut g, y, 0, "r", None);
            let s = spell(&mut g, c);
            fund(&mut g, "1u");
            actual(&mut g, s, &mut Pick::default());
            assert_eq!(g.stack.len(), 2);
            pop(&mut g);
            assert!(g.stack.is_empty());
            assert_eq!(hand(&g), 1);
            pt(&mut g, y, 5, 5);
        }
        33422 => {
            let x = permanent(&mut g, c);
            let y = give(&mut g, "Mind Stone", Zone::Library);
            let key = g.object(y).unwrap().stable_id;
            play(&mut g, &d("Light Up the Stage"), &[], Pick::default());
            let z = g.find_object_by_stable_id(key).unwrap();
            assert_eq!(g.object(z).unwrap().zone, Zone::Exile);
            mana(&mut g, x);
            let t = give(&mut g, "Mind Stone", Zone::Hand);
            assert!(actions(&g, t).is_empty());
            actual(&mut g, z, &mut Pick::default());
            pop(&mut g);
            assert!(
                g.battlefield
                    .contains(&g.find_object_by_stable_id(key).unwrap())
            );
        }
        33433 | 33434 => {
            let x = permanent(&mut g, c);
            let y = bear(&mut g);
            if c.id == 33433 {
                lose(&mut g, x, 1);
                assert!(pending(&mut g).entries.is_empty());
            }
            assert!(g.set_class_level(x, 2));
            g.refresh_continuous_state().unwrap();
            lose(&mut g, x, 3);
            let q = pending(&mut g);
            stack(&mut g, q, x, usize::from(c.id == 33434), Some(O(y)));
            drain(&mut g);
            lose(&mut g, x, 2);
            assert!(pending(&mut g).entries.is_empty());
            assert_eq!(g.counter_count(y, P), u32::from(c.id == 33434));
        }
        33435 => {
            let x = permanent(&mut g, c);
            assert!(g.set_class_level(x, 3));
            let y = bear(&mut g);
            g.add_counters(y, P, 1).unwrap();
            let mut h = g.clone();
            phase(&mut h, Step::End);
            discard(&mut h, y);
            all(&mut h, TriggerQueue::new());
            assert!(h.stack.is_empty());
            discard(&mut g, y);
            step(&mut g, x, Step::End, None);
            pop(&mut g);
            assert_eq!(kind(&g, Subtype::Inkling).len(), 1);
        }
        33440 => {
            for i in 0..2 {
                let mut h = game();
                let y = if i == 0 {
                    bear(&mut h)
                } else {
                    add(&mut h, "Sol Ring", A)
                };
                let s = spell(&mut h, c);
                fund(&mut h, "u");
                let z = h.create_object_from_definition(&d("Abrade"), B, Zone::Stack);
                let mut e = StackEntry::new(z, B).with_targets(vec![O(y)]);
                e.chosen_modes = Some(vec![i]);
                h.push_to_stack(e);
                assert_eq!(!actions(&h, s).is_empty(), i == 0);
                if i == 0 {
                    actual(&mut h, s, &mut choose(z));
                    pop(&mut h);
                    assert!(h.stack.is_empty());
                }
            }
        }
        33444 => {
            let y = add(&mut g, BEAR, B);
            play(&mut g, &c.def, &[], choose(y));
            g.next_turn();
            g.next_turn();
            g.turn.active_player = A;
            g.turn.phase = Phase::Beginning;
            g.turn.step = Some(Step::Upkeep);
            let mut q = TriggerQueue::new();
            generate_and_queue_step_triggers(&mut g, &mut q);
            all(&mut g, q);
            assert_eq!(g.stack.len(), 1);
            resolve(&mut g, decline());
            assert!(!g.player(A).unwrap().is_in_game());
        }
        33446 | 33447 => {
            let x = permanent(&mut g, c);
            give(&mut g, BEAR, Zone::Library);
            begin(&mut g, x);
            let q = hit(&mut g, false);
            stack(&mut g, q, x, 1, None);
            fund(&mut g, "2u");
            pop(&mut g);
            let y = g.exile[0];
            assert!(g.is_face_down(y));
            main_phase(&mut g, A);
            assert!(!actions(&g, y).is_empty());
            if c.id == 33446 {
                out(&mut g, x);
                assert!(g.physical_card_viewable_by(y, A));
                assert!(!g.physical_card_viewable_by(y, B));
                assert!(actions(&g, y).is_empty());
            } else {
                actual(&mut g, y, &mut Pick::default());
                assert!(g.exile.is_empty());
                assert_eq!(g.stack.len(), 1);
                pop(&mut g);
                assert!(actions(&g, y).is_empty());
                assert_eq!(g.battlefield.len(), 2);
            }
        }
        33450 => {
            let x = bear(&mut g);
            let y = add(&mut g, "Hill Giant", B);
            g.remove_summoning_sickness(x);
            let mut h = g.clone();
            play(&mut h, &c.def, &[y], Pick::default());
            h.turn.phase = Phase::Combat;
            h.turn.step = Some(Step::DeclareAttackers);
            assert!(!super::myriad::attacks(&h, &[(x, B)]));
            begin(&mut g, x);
            play(&mut g, &c.def, &[y], Pick::default());
            hit(&mut g, false);
            assert_eq!(g.player(B).unwrap().life, 18);
        }
        33500 => {
            let x = enter(&mut g, c, None);
            fund(&mut g, "1w");
            resolve(
                &mut g,
                Pick {
                    number: Some(1),
                    ..Default::default()
                },
            );
            fresh(&mut g, x, None);
            assert_eq!(g.counter_count(x, CounterType::Named("valor".into())), 0);
            let t = bear(&mut g);
            pt(&mut g, t, 2, 2);
            pop(&mut g);
            assert_eq!(g.counter_count(x, CounterType::Named("valor".into())), 1);
            pt(&mut g, t, 3, 3);
        }
        33515 | 33517 => {
            let x = permanent(&mut g, c);
            let t = give(&mut g, "Colossal Dreadmaw", GY);
            let k = g.object(t).unwrap().stable_id;
            activate(&mut g, x, 1, "2", Some(t));
            pop(&mut g);
            let y = g.find_object_by_stable_id(k).unwrap();
            assert_eq!(g.object(y).unwrap().zone, Zone::Exile);
            assert!(actions(&g, y).is_empty());
            fund(&mut g, "4gg");
            g.turn.phase = Phase::Combat;
            g.turn.step = Some(Step::BeginCombat);
            assert!(actions(&g, y).is_empty());
            main_phase(&mut g, A);
            let mut h = g.clone();
            out(&mut h, x);
            assert!(actions(&h, y).is_empty());
            actual(&mut g, y, &mut Pick::default());
            if c.id == 33515 {
                out(&mut g, x);
            }
            pop(&mut g);
            let t = g.find_object_by_stable_id(k).unwrap();
            assert!(g.battlefield.contains(&t));
            assert_eq!(g.counter_count(t, CounterType::Finality), 1);
        }
        33550 => {
            let x = permanent(&mut g, c);
            let y = bear(&mut g);
            g.tap(y);
            play(&mut g, &d("Raise the Alarm"), &[], Pick::default());
            let q = pending(&mut g);
            stack(&mut g, q, x, 2, None);
            pop(&mut g);
            assert!(!g.is_tapped(y));
            g.tap(y);
            pop(&mut g);
            assert!(!g.is_tapped(y));
        }
        33554..=33556 => {
            let z = g.create_object_from_definition(&c.def, A, Zone::Stack);
            g.push_to_stack(StackEntry::new(z, A));
            let n = match c.id {
                33554 => 0,
                33555 => 1,
                _ => 2,
            };
            for _ in 0..n {
                give(&mut g, "Shock", GY);
            }
            pop(&mut g);
            let a = kind(&g, Subtype::Army)[0];
            assert_eq!(g.counter_count(a, P), n);
            if n == 0 {
                sba(&mut g);
                assert!(!g.battlefield.contains(&a));
            }
        }
        _ => unreachable!(),
    }
}
fn back(g: &mut GameState, c: &Case) -> ObjectId {
    g.create_object_from_definition(&c.faces[1], A, BF)
}
fn invasions(c: &Case) {
    let mut g = game();
    link(&mut g, c);
    match c.id {
        33583 => {
            give(&mut g, "Island", Zone::Library);
            give(&mut g, "Ornithopter", Zone::Library);
            let b = add(&mut g, BEAR, B);
            let def = &c.faces[1];
            let z = g.create_object_from_definition(def, A, Zone::Stack);
            let req = ironsmith::game_loop::extract_target_requirements_from_program_with_modes(
                &g,
                def.spell_effect.as_ref().unwrap(),
                A,
                Some(z),
                None,
            );
            assert_eq!(req.len(), 2);
            let mut e = StackEntry::new(z, A).with_targets(vec![Pl(A), O(b)]);
            e.target_assignments =
                ironsmith::game_loop::build_target_assignments(&req, &e.targets, 0).unwrap();
            assert!(ironsmith::game_loop::build_target_assignments(&req, &[Pl(A)], 0).is_err());
            g.push_to_stack(e);
            struct Put;
            impl DecisionMaker for Put {
                fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
                    c.can_accept
                }
                fn decide_objects(
                    &mut self,
                    g: &GameState,
                    c: &SelectObjectsContext,
                ) -> Vec<ObjectId> {
                    if let Some(v) = c.candidates.iter().find(|v| {
                        v.legal && g.object(v.id).unwrap().kind == ironsmith::ObjectKind::Token
                    }) {
                        vec![v.id]
                    } else {
                        First.decide_objects(g, c)
                    }
                }
                fn decide_distribute(
                    &mut self,
                    g: &GameState,
                    c: &ironsmith::decisions::context::DistributeContext,
                ) -> Vec<(Target, u32)> {
                    let id = g
                        .battlefield
                        .iter()
                        .copied()
                        .find(|&v| g.object(v).unwrap().kind == ironsmith::ObjectKind::Token)
                        .unwrap();
                    vec![(O(id), c.total)]
                }
            }
            resolve_stack_entry_with(&mut g, &mut Put)
                .unwrap()
                .expect_complete();
            assert!(!g.battlefield.contains(&b));
            assert_eq!(g.battlefield.len(), 2);
            let t = g
                .battlefield
                .iter()
                .copied()
                .find(|&v| g.object(v).unwrap().kind == ironsmith::ObjectKind::Token)
                .unwrap();
            assert_eq!(g.counter_count(t, P), 3);
            pt(&mut g, t, 3, 5);
        }
        33586 | 33598 => {
            give(&mut g, BEAR, Zone::Library);
            if c.id == 33586 {
                give(&mut g, "Hill Giant", Zone::Library);
            }
            enter(&mut g, c, None);
            struct SkipCast;
            impl DecisionMaker for SkipCast {
                fn decide_boolean(&mut self, _: &GameState, _: &BooleanContext) -> bool {
                    false
                }
                fn decide_objects(
                    &mut self,
                    g: &GameState,
                    c: &SelectObjectsContext,
                ) -> Vec<ObjectId> {
                    if c.min == 0 {
                        vec![]
                    } else {
                        First.decide_objects(g, c)
                    }
                }
                fn decide_options(
                    &mut self,
                    g: &GameState,
                    c: &SelectOptionsContext,
                ) -> Vec<usize> {
                    if c.min == 0 {
                        return vec![];
                    }
                    if let Some(o) = c.options.iter().find(|o| {
                        o.legal
                            && ["don't cast", "decline", "skip"]
                                .iter()
                                .any(|s| o.description.to_lowercase().contains(s))
                    }) {
                        return vec![o.index];
                    }
                    First.decide_options(g, c)
                }
            }
            resolve_stack_entry_with(&mut g, &mut SkipCast)
                .unwrap()
                .expect_complete();
            assert!(g.stack.is_empty());
            assert_eq!(hand(&g), 1);
            assert!(g.player(A).unwrap().library.is_empty());
            assert_eq!(g.exile.len(), usize::from(c.id == 33586));
        }
        33607 | 33618 | 33619 => {
            library(&mut g);
            let x = give(&mut g, "Elvish Visionary", GY);
            let t = play(&mut g, &c.faces[1], &[], choose(x));
            assert!(
                g.current_has_subtype(t, Subtype::Elf) && g.current_has_subtype(t, Subtype::Zombie)
            );
            assert_eq!(
                g.current_colors(t),
                Some(ironsmith::ColorSet::BLACK.union(ironsmith::ColorSet::GREEN))
            );
            pt(&mut g, t, 4, 4);
            fresh(&mut g, t, None);
            pop(&mut g);
            assert_eq!(hand(&g), 1);
        }
        33637 => {
            let x = back(&mut g, c);
            let y = give(&mut g, "Arc Lightning", Zone::Hand);
            let a = bear(&mut g);
            let b = bear(&mut g);
            fund(&mut g, "2r");
            struct Split(ObjectId, ObjectId);
            impl DecisionMaker for Split {
                fn decide_targets(&mut self, _: &GameState, _: &TargetsContext) -> Vec<Target> {
                    vec![O(self.0), O(self.1)]
                }
                fn decide_distribute(
                    &mut self,
                    _: &GameState,
                    _: &ironsmith::decisions::context::DistributeContext,
                ) -> Vec<(Target, u32)> {
                    vec![(O(self.0), 1), (O(self.1), 2)]
                }
            }
            let action = actions(&g, y).remove(0);
            act(&mut g, A, action, &mut Split(a, b)).unwrap();
            if g.stack.len() == 1 {
                fresh(&mut g, x, None);
            }
            assert_eq!(
                g.stack[0].target_distributions[0].allocations,
                vec![(O(a), 1), (O(b), 2)]
            );
            pop(&mut g);
            assert_eq!(g.stack.len(), 2);
            assert_eq!(
                g.stack[1].target_distributions[0]
                    .allocations
                    .iter()
                    .map(|v| v.1)
                    .collect::<Vec<_>>(),
                vec![1, 2]
            );
        }
        33660 | 33666 => {
            let x = back(&mut g, c);
            if c.id == 33660 {
                let y = bear(&mut g);
                let z = discard(&mut g, y);
                out(&mut g, z);
            } else {
                play(&mut g, &d("Raise the Alarm"), &[], Pick::default());
                let y = kind(&g, Subtype::Soldier)[0];
                discard(&mut g, y);
                sba(&mut g);
            }
            step(&mut g, x, Step::End, None);
            pop(&mut g);
            assert_eq!(g.counter_count(x, P), 1);
        }
        33729 => {
            let l = add(&mut g, "Teysa Karlov", A);
            let b = add(&mut g, "Blood Artist", A);
            let s = play(&mut g, &c.def, &[], Pick::default());
            let mut q = pending(&mut g);
            q.entries.retain(|e| e.source == s);
            assert_eq!(q.entries.len(), 1);
            struct Both;
            impl DecisionMaker for Both {
                fn decide_options(
                    &mut self,
                    g: &GameState,
                    c: &SelectOptionsContext,
                ) -> Vec<usize> {
                    if c.options.len() == 2 && c.max == 2 {
                        vec![0, 1]
                    } else {
                        First.decide_options(g, c)
                    }
                }
            }
            put_triggers_on_stack_with_dm(&mut g, &mut q, &mut Both).unwrap();
            assert_eq!(g.stack[0].chosen_modes.as_deref(), Some(&[0usize, 1][..]));
            pop(&mut g);
            assert!(!g.battlefield.contains(&l) && !g.battlefield.contains(&b));
            let q = pending(&mut g);
            assert_eq!(q.entries.iter().filter(|e| e.source == b).count(), 3);
        }
        33746 => {
            let faces = subject(
                &json!({"route":"bala-ged-recovery-bala-ged-sanctuary","faces":["Bala Ged Recovery","Bala Ged Sanctuary"]}),
            );
            for f in &faces {
                g.register_linked_face_definition(f);
            }
            let y = g.create_object_from_definition(&faces[0], B, Zone::Hand);
            let key = g.object(y).unwrap().stable_id;
            enter(&mut g, c, Some(Pl(B)));
            resolve(&mut g, choose(y));
            let z = g.find_object_by_stable_id(key).unwrap();
            assert_eq!(g.object(z).unwrap().zone, Zone::Exile);
            g.next_turn();
            main_phase(&mut g, B);
            let mut control = g.clone();
            let w = control.create_object_from_definition(&faces[0], B, Zone::Hand);
            // A spell/land MDFC has just one land action. The dedicated
            // back-face action disambiguates land/land MDFCs only.
            let hand_key = control.object(w).unwrap().stable_id;
            let action = ironsmith::compute_legal_actions(&control, B)
                .unwrap()
                .into_iter()
                .find(|v| matches!(v,LegalAction::PlayLandBackFace{land_id}|LegalAction::PlayLand{land_id} if *land_id==w))
                .expect("hand control has a legal land action");
            act(&mut control, B, action, &mut Pick::default()).unwrap();
            let played = control.find_object_by_stable_id(hand_key).unwrap();
            assert!(control.battlefield.contains(&played));
            assert_eq!(control.current_name(played).unwrap(), "Bala Ged Sanctuary");
            let a = ironsmith::compute_legal_actions(&g, B)
                .unwrap()
                .into_iter()
                .find(|v| matches!(v,LegalAction::PlayLandBackFace{land_id}|LegalAction::PlayLand{land_id} if *land_id==z))
                .expect("owner can play the exiled card as Bala Ged Sanctuary");
            act(&mut g, B, a, &mut Pick::default()).unwrap();
            let t = g.find_object_by_stable_id(key).unwrap();
            assert!(g.object_has_card_type(t, CardType::Land) && g.battlefield.contains(&t));
            assert_eq!(g.current_name(t).unwrap(), "Bala Ged Sanctuary");
        }
        33757 | 33760 | 33770 => {
            back(&mut g, c);
            let x = add(&mut g, "Hill Giant", A);
            let y = add(&mut g, "Hill Giant", A);
            let a = add(&mut g, BEAR, B);
            let b = add(&mut g, BEAR, B);
            for t in [x, y] {
                g.remove_summoning_sickness(t);
            }
            attack(&mut g, &[x, y]);
            block(&mut g, &[(a, x), (b, y)]);
            g.turn.step = Some(Step::CombatDamage);
            let co = g.combat.clone().unwrap();
            for _ in 0..2 {
                let p = ironsmith::game_loop::next_combat_damage_assignment_prompt(
                    &g, &co, false, None,
                )
                .unwrap();
                if p.source == x {
                    if c.id == 33757 {
                        let mut h = g.clone();
                        p.record(&mut h, &[(O(a), 2), (Pl(B), 1)]);
                        hit(&mut h, false);
                        assert_ne!(h.damage_on(a), 2);
                    }
                    p.record(&mut g, &[(Pl(B), 3)]);
                } else {
                    assert_eq!(p.source, y);
                    p.record(&mut g, &[(O(b), 3)]);
                }
            }
            hit(&mut g, false);
            assert_eq!(g.player(B).unwrap().life, 17);
            assert_eq!(g.damage_on(a), 0);
            assert_eq!(g.damage_on(b), 3);
            assert_eq!(g.damage_on(x), 2);
        }
        33808 => {
            let t = back(&mut g, c);
            assert!(g.object_has_card_type(t, CardType::Artifact));
            change(
                &mut g,
                t,
                Modification::AddCardTypes(vec![CardType::Creature]),
            );
            assert_eq!(g.current_power(t), Some(1));
            add(&mut g, "Sol Ring", A);
            g.refresh_continuous_state().unwrap();
            assert_eq!(g.current_power(t), Some(2));
        }
        33824 | 33827 => {
            let z = give(&mut g, BEAR, Zone::Hand);
            let k = g.object(z).unwrap().stable_id;
            library(&mut g);
            let x = enter(&mut g, c, None);
            pop(&mut g);
            let t = g.find_object_by_stable_id(k).unwrap();
            assert_eq!(g.object(t).unwrap().zone, Zone::Exile);
            out(&mut g, x);
            fund(&mut g, "1g");
            assert!(!actions(&g, t).is_empty());
            if c.id == 33824 {
                for _ in 0..4 {
                    ironsmith::turn::execute_cleanup_step(&mut g);
                    g.next_turn();
                }
                main_phase(&mut g, A);
                fund(&mut g, "1g");
                assert!(actions(&g, t).is_empty());
                assert_eq!(g.object(t).unwrap().zone, Zone::Exile);
            }
        }
        33840 => {
            let x = back(&mut g, c);
            give(&mut g, "Island", Zone::Hand);
            give(&mut g, BEAR, Zone::Library);
            let z = g.create_object_from_definition(&d("Mind Rot"), B, Zone::Stack);
            g.push_to_stack(StackEntry::new(z, B).with_targets(vec![Pl(A)]));
            pop(&mut g);
            fresh(&mut g, x, None);
            pop(&mut g);
            let t = g.exile[0];
            out(&mut g, x);
            fund(&mut g, "1g");
            assert!(!actions(&g, t).is_empty());
        }
        33891 | 33892 => {
            let w = add(&mut g, "Jace Beleren", B);
            g.add_counters(w, CounterType::Loyalty, 3).unwrap();
            play(&mut g, &c.faces[1], &[], Pick::default());
            let ts = kind(&g, Subtype::Warrior);
            assert_eq!(ts.len(), 2);
            let x = if c.id == 33892 {
                let y = bear(&mut g);
                super::prepare::copy_as(&mut g, y, ts[0]);
                y
            } else {
                ts[0]
            };
            let t = ts[1];
            for id in [x, t] {
                g.remove_summoning_sickness(id);
            }
            g.turn.phase = Phase::Combat;
            g.turn.step = Some(Step::DeclareAttackers);
            let mut co = CombatState::default();
            let mut q = TriggerQueue::new();
            ironsmith::apply_attacker_declarations(
                &mut g,
                &mut co,
                &mut q,
                &[
                    AttackerDeclaration {
                        creature: x,
                        target: AttackTarget::Player(B),
                    },
                    AttackerDeclaration {
                        creature: t,
                        target: AttackTarget::Planeswalker(w),
                    },
                ],
            )
            .unwrap();
            g.combat = Some(co);
            all(&mut g, q);
            drain(&mut g);
            assert_eq!(g.counter_count(x, P), 1);
            assert_eq!(g.counter_count(t, P), u32::from(c.id == 33891));
        }
        _ => unreachable!(),
    }
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "start" => start(c),
        "middle" => middle(c),
        "invasions" => invasions(c),
        _ => unreachable!(),
    }
}
