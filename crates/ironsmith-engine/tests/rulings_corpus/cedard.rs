//! Caves of Chaos Adventurer through Chandra’s Triumph.
use super::*;
use ironsmith::{
    ChooseSpec, DecisionMaker, Effect, LegalAction, ManaCost, ManaSymbol, ObjectKind,
    PriorityLoopState, PriorityResponse, StackEntry, Step, Subtype, Target, TriggerEvent,
    TriggerQueue, check_triggers,
    decision::{GameProgress, SelectFirstDecisionMaker as First},
    decisions::context::{BooleanContext, DecisionContext, SelectOptionsContext, TargetsContext},
    events::{DamageEvent, DamageTarget, EventCause},
    game_loop::{
        CastStage, apply_decision_context_with_dm as auto,
        apply_priority_response_with_dm as answer, put_triggers_on_stack_with_dm,
        resolve_stack_entry_with, try_drain_pending_trigger_events,
    },
    object::AttachmentTarget,
    static_abilities::StaticAbilityId as K,
};
struct Decide(bool);
impl DecisionMaker for Decide {
    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        self.0 && c.can_accept
    }
    fn decide_options(&mut self, _: &GameState, c: &SelectOptionsContext) -> Vec<usize> {
        if self.0
            && c.options.iter().any(|o| o.description == "Don't copy")
            && let Some(o) = c.options.iter().find(|o| o.legal && o.object_id.is_some())
        {
            return vec![o.index];
        }
        c.options
            .iter()
            .filter(|o| o.legal)
            .take(c.min.max(1))
            .map(|o| o.index)
            .collect()
    }
    fn decide_objects(
        &mut self,
        _: &GameState,
        c: &ironsmith::decisions::context::SelectObjectsContext,
    ) -> Vec<ObjectId> {
        c.candidates
            .iter()
            .filter(|i| i.legal)
            .take(if self.0 {
                c.max.unwrap_or(c.candidates.len())
            } else {
                c.min
            })
            .map(|i| i.id)
            .collect()
    }
    fn decide_targets(&mut self, g: &GameState, c: &TargetsContext) -> Vec<Target> {
        First.decide_targets(g, c)
    }
}
fn resolve(g: &mut GameState, yes: bool) {
    resolve_stack_entry_with(g, &mut Decide(yes))
        .unwrap()
        .expect_complete();
}
fn drain(g: &mut GameState) {
    let mut q = TriggerQueue::new();
    ironsmith::game_loop::drain_pending_trigger_events_with_dm(g, &mut q, &mut Decide(true))
        .unwrap();
    put_triggers_on_stack_with_dm(g, &mut q, &mut First).unwrap();
}
fn fund(g: &mut GameState, p: PlayerId, d: &CardDefinition) {
    for pip in d.card.mana_cost.as_ref().unwrap().pips() {
        let (mana, n) = match pip[0] {
            ManaSymbol::Generic(x) => (ManaSymbol::Colorless, u32::from(x)),
            other => (other, 1),
        };
        g.player_mut(p).unwrap().mana_pool.add(mana, n);
    }
}
fn perform(g: &mut GameState, a: LegalAction, x: u32, kick: bool, targets: &[Target]) {
    let mut q = TriggerQueue::new();
    let mut s = PriorityLoopState::new(g.players_in_game());
    let mut out = answer(
        g,
        &mut q,
        &mut s,
        &PriorityResponse::PriorityAction(a),
        &mut First,
    )
    .unwrap();
    for _ in 0..30 {
        if s.pending_activation.is_none()
            && s.pending_cast.is_none()
            && s.pending_method_selection.is_none()
        {
            break;
        }
        let GameProgress::NeedsDecisionCtx(ctx) = out else {
            panic!("payment interrupted")
        };
        let response = if matches!(&ctx, DecisionContext::Targets(r) if !targets.is_empty() || r.requirements.iter().all(|t|t.min_targets==0))
        {
            Some(PriorityResponse::Targets(targets.to_vec()))
        } else if matches!(&ctx,DecisionContext::Number(n) if n.is_x_value) {
            Some(PriorityResponse::XValue(x))
        } else if s
            .pending_cast
            .as_ref()
            .is_some_and(|p| p.stage == CastStage::ChoosingOptionalCosts)
        {
            Some(PriorityResponse::OptionalCosts(if kick {
                vec![(0, 1)]
            } else {
                vec![]
            }))
        } else {
            None
        };
        out = if let Some(r) = response {
            answer(g, &mut q, &mut s, &r, &mut First)
        } else {
            auto(g, &mut q, &mut s, &ctx, &mut First)
        }
        .unwrap();
    }
    assert!(
        s.pending_activation.is_none()
            && s.pending_cast.is_none()
            && s.pending_method_selection.is_none()
    );
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    put_triggers_on_stack_with_dm(g, &mut q, &mut First).unwrap();
}
fn cast(
    g: &mut GameState,
    p: PlayerId,
    d: &CardDefinition,
    x: u32,
    kick: bool,
    targets: &[Target],
) -> ObjectId {
    let id = g.create_object_from_definition(d, p, Zone::Hand);
    let stable = g.object(id).unwrap().stable_id;
    g.turn.priority_player = Some(p);
    let action = ironsmith::compute_legal_actions(g, p)
        .unwrap()
        .into_iter()
        .find(|a| matches!(a,LegalAction::CastSpell{spell_id,..} if *spell_id==id))
        .expect("payable spell");
    perform(g, action, x, kick, targets);
    let id = g.find_object_by_stable_id(stable).unwrap();
    assert_eq!(g.object(id).unwrap().zone, Zone::Stack);
    id
}
fn boon(name: &str, n: u32) -> CardDefinition {
    CardDefinitionBuilder::new(CardId::new(), name)
        .card_types(vec![CardType::Instant])
        .mana_cost(ManaCost::from_generic(n))
        .with_spell_effect(vec![Effect::gain_life(1)])
        .build()
}
fn body(name: &str) -> CardDefinition {
    CardDefinitionBuilder::new(CardId::new(), name)
        .card_types(vec![CardType::Artifact, CardType::Creature])
        .power_toughness(PowerToughness::fixed(2, 3))
        .mana_cost(ManaCost::from_generic(1))
        .build()
}
use super::myriad::fund as mana;
const BF: Zone = Zone::Battlefield;

fn named(route: &str, name: &str) -> CardDefinition {
    thread_local! {static CACHE:std::cell::RefCell<std::collections::HashMap<String,CardDefinition>>=Default::default();}
    CACHE.with(|v| {
        v.borrow_mut()
            .entry(route.to_owned())
            .or_insert_with(|| subject(&json!({"route":route,"faces":[name]})).remove(0))
            .clone()
    })
}
fn place(g: &mut GameState, d: &CardDefinition) -> ObjectId {
    g.create_object_from_definition(d, A, BF)
}
fn spell(g: &mut GameState, d: &CardDefinition, p: PlayerId, ts: Vec<Target>) -> ObjectId {
    let id = g.create_object_from_definition(d, p, Zone::Stack);
    g.push_to_stack(StackEntry::new(id, p).with_targets(ts));
    id
}
fn enter(g: &mut GameState, d: &CardDefinition) -> ObjectId {
    let id = spell(g, d, A, vec![]);
    let k = g.object(id).unwrap().stable_id;
    resolve(g, true);
    drain(g);
    g.find_object_by_stable_id(k).unwrap()
}
fn ready(g: &mut GameState, x: ObjectId) -> Option<LegalAction> {
    g.turn.priority_player = Some(A);
    ironsmith::compute_legal_actions(g, A)
        .unwrap()
        .into_iter()
        .find(|a| matches!(a,LegalAction::ActivateAbility{source,..}if *source==x))
}
fn activate(g: &mut GameState, x: ObjectId) {
    let a = ready(g, x).expect("legal activation");
    perform(g, a, 0, false, &[]);
}
fn can(g: &mut GameState, id: ObjectId, p: PlayerId) -> bool {
    g.turn.priority_player = Some(p);
    ironsmith::compute_legal_actions(g, p)
        .unwrap()
        .iter()
        .any(|a| matches!(a,LegalAction::CastSpell{spell_id,..}if *spell_id==id))
}
const GY: Zone = Zone::Graveyard;
const EX: Zone = Zone::Exile;
fn put(g: &mut GameState, d: &CardDefinition, z: Zone) -> ObjectId {
    g.create_object_from_definition(d, A, z)
}
fn event(g: &mut GameState, src: ObjectId, event: TriggerEvent) {
    let mut q = TriggerQueue::new();
    for t in check_triggers(g, &event) {
        if t.source == src {
            q.add(t);
        }
    }
    assert_eq!(q.entries.len(), 1);
    put_triggers_on_stack_with_dm(g, &mut q, &mut Decide(true)).unwrap();
}
use Target::{Object as O, Player as P};
const LIB: Zone = Zone::Library;
fn land() -> CardDefinition {
    CardDefinitionBuilder::new(CardId::new(), "Island probe")
        .card_types(vec![CardType::Land])
        .build()
}
fn find(g: &GameState, z: Zone, n: &str) -> ObjectId {
    g.objects_in_zone(z)
        .into_iter()
        .find(|id| g.current_name(*id).as_deref() == Some(n))
        .unwrap_or_else(|| panic!("{n} missing in {z:?}"))
}
fn action(g: &mut GameState, id: ObjectId, x: u32, mana: bool) {
    g.turn.priority_player = Some(A);
    let a = ironsmith::compute_legal_actions(g, A)
        .unwrap()
        .into_iter()
        .filter(|a| match a {
            LegalAction::ActivateManaAbility { source, .. } => mana && *source == id,
            LegalAction::ActivateAbility { source, .. } => !mana && *source == id,
            _ => false,
        })
        .last()
        .expect("activation available");
    perform(g, a, x, false, &[]);
}
fn pass(g: &mut GameState, yes: bool) -> TriggerQueue {
    let mut s = PriorityLoopState::new(g.players_in_game());
    let mut q = TriggerQueue::new();
    for _ in 0..2 {
        answer(
            g,
            &mut q,
            &mut s,
            &PriorityResponse::PriorityAction(LegalAction::PassPriority),
            &mut Decide(yes),
        )
        .unwrap();
    }
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    q
}
fn tokens(g: &GameState) -> Vec<ObjectId> {
    g.battlefield
        .iter()
        .copied()
        .filter(|&id| g.object(id).unwrap().kind == ObjectKind::Token)
        .collect()
}
const HAND: Zone = Zone::Hand;
fn hit(g: &mut GameState, src: ObjectId, by: ObjectId, t: DamageTarget) {
    g.turn.phase = Phase::Combat;
    g.turn.step = Some(Step::CombatDamage);
    event(
        g,
        src,
        TriggerEvent::new_with_provenance(
            DamageEvent::with_cause(by, t, 2, true, EventCause::combat_damage(by)),
            Default::default(),
        ),
    );
}
fn attack(g: &mut GameState, x: ObjectId, p: PlayerId) -> TriggerQueue {
    g.turn.phase = Phase::Combat;
    g.turn.step = Some(Step::DeclareAttackers);
    g.turn.priority_player = Some(p);
    g.mark_combat_phase_started();
    g.remove_summoning_sickness(x);
    g.refresh_continuous_state().unwrap();
    let mut q = TriggerQueue::new();
    let mut combat = ironsmith::CombatState::default();
    let targets = [ironsmith::AttackerDeclaration {
        creature: x,
        target: ironsmith::AttackTarget::Player(if p == B { A } else { B }),
    }];
    ironsmith::game_loop::apply_attacker_declarations_with_dm(
        g,
        &mut combat,
        &mut q,
        &targets,
        &mut Decide(true),
    )
    .unwrap();
    g.combat = Some(combat);
    q
}
const PLUS: CounterType = CounterType::PlusOnePlusOne;
fn typed(st: Subtype) -> CardDefinition {
    CardDefinitionBuilder::new(CardId::new(), "Typed")
        .card_types(vec![CardType::Creature])
        .subtypes(vec![st])
        .power_toughness(PowerToughness::fixed(2, 3))
        .mana_cost(ManaCost::from_generic(1))
        .build()
}
fn stack(g: &mut GameState, mut q: TriggerQueue) {
    put_triggers_on_stack_with_dm(g, &mut q, &mut Decide(true)).unwrap();
}
fn cast_subject(g: &mut GameState, c: &Case, targets: &[Target]) -> ObjectId {
    fund(g, A, &c.def);
    cast(g, A, &c.def, 0, false, targets)
}
use ironsmith::{
    AbilityKind, ObjectFilter, StaticAbility,
    decisions::context::{PartitionContext, SelectObjectsContext},
};
fn apply(g: &mut GameState, e: Effect) {
    let src = g.new_object_id();
    g.push_to_stack(StackEntry::ability(src, A, vec![e]));
    resolve(g, true);
}
fn attach(g: &mut GameState, a: ObjectId, v: ObjectId) {
    assert!(g.attach_object_to_target(a, AttachmentTarget::Object(v)));
    g.refresh_continuous_state().unwrap();
}
use ironsmith::{
    Until,
    continuous::{ContinuousEffect, EffectTarget, Modification},
};
fn modify(g: &mut GameState, x: ObjectId, m: Modification) {
    let s = g.new_object_id();
    g.effect_store.continuous_effects.add_effect(
        ContinuousEffect::new(s, A, EffectTarget::Specific(x), m).until(Until::EndOfTurn),
    );
    g.refresh_continuous_state().unwrap();
}
fn step(g: &mut GameState, p: Phase, t: Option<Step>) -> TriggerQueue {
    g.turn.phase = p;
    g.turn.step = t;
    let mut q = TriggerQueue::new();
    ironsmith::generate_and_queue_step_triggers(g, &mut q);
    q
}
#[derive(Default)]
struct Plan {
    player: Option<PlayerId>,
    id: Option<ObjectId>,
    last: bool,
    order: Vec<PlayerId>,
}
impl DecisionMaker for Plan {
    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        c.can_accept
    }
    fn decide_objects(&mut self, g: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
        self.order.push(c.player);
        if let Some(x) = self.id
            && c.candidates.iter().any(|o| o.legal && o.id == x)
        {
            return vec![x];
        }
        if self.last
            && let Some(x) = c.candidates.iter().rfind(|o| o.legal)
        {
            return vec![x.id];
        }
        First.decide_objects(g, c)
    }
    fn decide_options(&mut self, g: &GameState, c: &SelectOptionsContext) -> Vec<usize> {
        self.order.push(c.player);
        if self.id.is_some() && c.description.to_lowercase().contains("choose a mode") {
            return vec![c.options.iter().find(|o| o.legal).expect("legal mode").index];
        }
        if self.last {
            return vec![c.options.iter().rfind(|o| o.legal).unwrap().index];
        }
        First.decide_options(g, c)
    }
    fn decide_targets(&mut self, g: &GameState, c: &TargetsContext) -> Vec<Target> {
        let t = self.id.map(O).or_else(|| self.player.map(P));
        if let Some(t) = t {
            assert!(c.requirements[0].legal_targets.contains(&t));
            return vec![t];
        }
        First.decide_targets(g, c)
    }
}
fn draw_pile(g: &mut GameState, p: PlayerId, n: usize) {
    for _ in 0..n {
        g.create_object_from_definition(&land(), p, LIB);
    }
}
fn aim(g: &mut GameState, mut q: TriggerQueue, x: ObjectId) {
    put_triggers_on_stack_with_dm(
        g,
        &mut q,
        &mut Plan {
            id: Some(x),
            ..Default::default()
        },
    )
    .unwrap();
}
fn pending(g: &mut GameState) -> TriggerQueue {
    let mut q = TriggerQueue::new();
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    q
}
fn attacks(c: &Case) {
    let mut g = game();
    let s = place(&mut g, &c.def);
    match c.id {
        10334 | 10337 => {
            put(&mut g, &boon("Found", 4), LIB);
            let q = attack(&mut g, s, A);
            stack(&mut g, q);
            for early in [false, true] {
                let mut h = g.clone();
                if early {
                    h.record_completed_dungeon(A, "Lost Mine of Phandelver");
                }
                resolve(&mut h, true);
                let id = find(&h, EX, "Found");
                if !early {
                    h.record_completed_dungeon(A, "Lost Mine of Phandelver");
                }
                assert_eq!(can(&mut h, id, A), early);
                mana(&mut h, "4");
                let a = ironsmith::compute_legal_actions(&h, A)
                    .unwrap()
                    .into_iter()
                    .filter(|a| matches!(a,LegalAction::CastSpell{spell_id,..}if *spell_id==id))
                    .collect::<Vec<_>>();
                assert!(!a.is_empty());
                for route in a {
                    let mut t = h.clone();
                    perform(&mut t, route, 0, false, &[]);
                    assert_eq!(
                        t.player(A).unwrap().mana_pool.total(),
                        if early { 4 } else { 0 },
                        "dungeon completed before exile={early}"
                    );
                }
            }
        }
        10611 => {
            let x = creature(&mut g, "Host", 2, 2);
            attach(&mut g, s, x);
            let q = attack(&mut g, x, A);
            stack(&mut g, q);
            resolve(&mut g, true);
            assert_eq!(g.current_power(x), Some(4));
        }
        10673 => {
            let d = CardDefinitionBuilder::new(CardId::new(), "Witness")
                .card_types(vec![CardType::Creature])
                .power_toughness(PowerToughness::fixed(1, 1))
                .with_trigger(
                    ironsmith::triggers::Trigger::attacks(ObjectFilter::creature()),
                    vec![Effect::gain_life(1)],
                )
                .build();
            put(&mut g, &d, HAND);
            let q = attack(&mut g, s, A);
            stack(&mut g, q);
            assert!(g.object_exerted_this_turn(s));
            let q = pass(&mut g, true);
            let v = find(&g, BF, "Witness");
            assert!(!q.entries.iter().any(|e| e.source == v));
            assert!(!g.creature_attacked_this_turn(v));
        }
        10707 | 10708 => {
            draw_pile(&mut g, A, 3);
            g.turn.phase = Phase::Combat;
            g.turn.step = Some(Step::DeclareAttackers);
            let mut q = TriggerQueue::new();
            let mut cs = ironsmith::CombatState::default();
            let ds: Vec<_> = (0..8)
                .map(|_| {
                    let x = creature(&mut g, "Vanilla", 1, 1);
                    g.remove_summoning_sickness(x);
                    ironsmith::AttackerDeclaration {
                        creature: x,
                        target: ironsmith::AttackTarget::Player(B),
                    }
                })
                .collect();
            ironsmith::apply_attacker_declarations(&mut g, &mut cs, &mut q, &ds).unwrap();
            g.combat = Some(cs);
            stack(&mut g, q);
            assert_eq!(g.stack.len(), 2);
            g.move_object_by_effect(ds[0].creature, GY).unwrap();
            for _ in 0..2 {
                resolve(&mut g, true);
            }
            assert_eq!(g.player(A).unwrap().hand.len(), 1);
            assert_eq!(g.current_power(ds[1].creature), Some(5));
        }
        10709 => {
            g.set_monarch(Some(A)).unwrap();
            g.turn.active_player = B;
            g.turn.priority_player = Some(B);
            let w = place(
                &mut g,
                &CardDefinitionBuilder::new(CardId::new(), "Walker")
                    .card_types(vec![CardType::Planeswalker])
                    .loyalty(4)
                    .build(),
            );
            g.create_object_from_definition(&land(), B, HAND);
            let x = g.create_object_from_definition(&body("Attacker"), B, BF);
            g.remove_summoning_sickness(x);
            let q = step(&mut g, Phase::Combat, Some(Step::BeginCombat));
            stack(&mut g, q);
            resolve(&mut g, false);
            g.turn.step = Some(Step::DeclareAttackers);
            for (target, ok) in [
                (ironsmith::AttackTarget::Player(A), false),
                (ironsmith::AttackTarget::Planeswalker(w), true),
            ] {
                let mut h = g.clone();
                assert_eq!(
                    ironsmith::apply_attacker_declarations(
                        &mut h,
                        &mut Default::default(),
                        &mut TriggerQueue::new(),
                        &[ironsmith::AttackerDeclaration {
                            creature: x,
                            target
                        }]
                    )
                    .is_ok(),
                    ok
                );
            }
        }
        _ => unreachable!(),
    }
}
fn entry(c: &Case) {
    let mut g = game();
    match c.id {
        10347 => {
            let s = place(&mut g, &c.def);
            g.remove_summoning_sickness(s);
            apply(
                &mut g,
                Effect::create_tokens(named("phantom-tiger", "Phantom Tiger"), 1),
            );
            let t = tokens(&g)[0];
            assert_eq!(g.counter_count(t, PLUS), 2);
            g.add_counters(t, PLUS, 1).unwrap();
            mana(&mut g, "2");
            activate(&mut g, s);
            resolve(&mut g, true);
            let y = tokens(&g).into_iter().find(|&id| id != t).unwrap();
            assert_eq!(g.counter_count(y, PLUS), 2);
        }
        10356 => {
            let s = enter(&mut g, &c.def);
            assert_eq!(g.stack.len(), 1);
            assert_eq!(g.counter_count(s, PLUS), 0);
            assert!(tokens(&g).is_empty());
            assert!(
                g.stack[0].chosen_modes.as_ref().is_none_or(Vec::is_empty),
                "fabricate choice made before resolution"
            );
            let mut outcomes = vec![];
            for last in [false, true] {
                let mut h = g.clone();
                resolve_stack_entry_with(
                    &mut h,
                    &mut Plan {
                        last,
                        ..Default::default()
                    },
                )
                .unwrap()
                .expect_complete();
                outcomes.push((h.counter_count(s, PLUS), tokens(&h).len()));
            }
            outcomes.sort();
            assert_eq!(outcomes, vec![(0, 1), (1, 0)]);
        }
        10393 | 10394 => {
            let v = g.create_object_from_definition(&body("Victim"), B, BF);
            let a = place(&mut g, &named("holy-strength", "Holy Strength"));
            attach(&mut g, a, v);
            draw_pile(&mut g, A, 2);
            let id = spell(&mut g, &c.def, A, vec![]);
            let key = g.object(id).unwrap().stable_id;
            resolve(&mut g, true);
            let s = g.find_object_by_stable_id(key).unwrap();
            let q = pending(&mut g);
            aim(&mut g, q, v);
            assert_eq!(g.stack.len(), 2);
            if c.id == 10394 {
                g.move_object_by_effect(s, GY).unwrap();
            }
            while !g.stack.is_empty() {
                resolve(&mut g, true);
            }
            assert_eq!(g.battlefield.contains(&v), c.id == 10394);
            if c.id == 10393 {
                ironsmith::game_loop::check_and_apply_sbas(&mut g, &mut TriggerQueue::new())
                    .unwrap();
                find(&g, GY, "Holy Strength");
                g.move_object_by_effect(s, GY).unwrap();
                drain(&mut g);
                find(&g, BF, "Victim");
                find(&g, GY, "Holy Strength");
            }
        }
        10437 => {
            let x = place(&mut g, &c.def);
            let dead = g.move_object_by_effect(x, GY).unwrap();
            let q = pending(&mut g);
            aim(&mut g, q, dead);
            assert_eq!(g.stack[0].targets, vec![O(dead)]);
            resolve(&mut g, true);
            find(&g, EX, &c.name);
            assert!(g.battlefield.is_empty());
        }
        10468 | 10469 => {
            let x = creature(&mut g, "Marked", 1, 1);
            g.add_counters(x, PLUS, 1).unwrap();
            g.add_counters(x, CounterType::Charge, 1).unwrap();
            put(&mut g, &boon("Three", 3), GY);
            let s = enter(&mut g, &c.def);
            assert!(g.stack[0].targets.is_empty());
            resolve(&mut g, true);
            let q = pending(&mut g);
            find(&g, EX, "Three");
            aim(&mut g, q, x);
            assert_eq!(g.stack.len(), 1);
            assert_eq!(g.stack[0].object_id, s);
            assert_eq!(g.stack[0].chosen_modes, Some(vec![0]), "remove counters mode");
            assert_eq!(g.stack[0].targets, vec![O(x)]);
            resolve(&mut g, true);
            assert_eq!(
                g.counter_count(x, PLUS) + g.counter_count(x, CounterType::Charge),
                0
            );
        }
        10503 => {
            for _ in 0..7 {
                put(&mut g, &land(), GY);
            }
            let s = enter(&mut g, &c.def);
            let p = g.current_power(s).unwrap();
            let x = creature(&mut g, "Before", 2, 2);
            resolve(&mut g, true);
            let y = creature(&mut g, "After", 2, 2);
            assert_eq!(g.current_power(s), Some(p + 1));
            assert_eq!(g.current_power(x), Some(3));
            assert_eq!(g.current_power(y), Some(2));
            for v in [x, s] {
                assert!(g.current_has_static_ability_id(v, K::Trample));
            }
        }
        10738 => {
            let s = enter(&mut g, &c.def);
            creature(&mut g, "Late", 1, 1);
            for leave in [false, true] {
                let mut h = g.clone();
                if leave {
                    h.move_object_by_effect(s, GY).unwrap();
                }
                resolve(&mut h, true);
                assert_eq!(tokens(&h).len(), if leave { 1 } else { 2 });
            }
        }
        10743 => {
            for restricted in [false, true] {
                let mut h = g.clone();
                let d = if restricted {
                    named("savage-beating", "Savage Beating")
                } else {
                    named("divination", "Divination")
                };
                let t = h.create_object_from_definition(&d, B, GY);
                draw_pile(&mut h, A, 3);
                h.turn.phase = Phase::Ending;
                h.turn.step = Some(Step::End);
                enter(&mut h, &c.def);
                assert_eq!(h.stack[0].targets, vec![O(t)]);
                resolve(&mut h, true);
                assert_eq!(h.stack.len(), usize::from(!restricted));
            }
        }
        _ => unreachable!(),
    }
}
fn dice(c: &Case) {
    let mut g = game();
    if c.id == 10388 {
        let s = place(&mut g, &c.def);
        // A single Night Shift is limited to one modification per turn.
        let modifier = place(&mut g, &named("xenosquirrels", "Xenosquirrels"));
        g.add_counters(modifier, PLUS, 2).unwrap();
        for _ in 0..2 {
            g.force_next_die_roll(6);
        }
        let q = step(&mut g, Phase::Combat, Some(Step::BeginCombat));
        stack(&mut g, q);
        resolve(&mut g, true);
        assert_eq!(g.counter_count(modifier, PLUS), 0);
        assert!(g.current_has_static_ability_id(s, K::DoubleStrike));
        for k in [
            K::Indestructible,
            K::Flying,
            K::Lifelink,
            K::Vigilance,
            K::Menace,
        ] {
            assert!(!g.current_has_static_ability_id(s, k));
        }
        return;
    }
    if c.id == 10508 {
        place(&mut g, &named("panharmonicon", "Panharmonicon"));
    }
    let rolls = [1, 1, 3, 3, 4, 1, 1, 1, 6, 5];
    for v in rolls.into_iter().take(if c.id == 10508 { 10 } else { 5 }) {
        g.force_next_die_roll(v);
    }
    let s = enter(&mut g, &c.def);
    let base = g.current_power(s).unwrap();
    resolve(&mut g, true);
    assert_eq!(g.current_power(s), Some(base + 2));
    let stored = |g: &GameState| {
        g.all_stored_die_results(s)
            .flat_map(|(sides, vals)| {
                assert_eq!(sides, 6);
                vals.iter().copied()
            })
            .collect::<Vec<_>>()
    };
    assert_eq!(stored(&g), rolls[..5]);
    match c.id {
        10508 => {
            resolve(&mut g, true);
            assert_eq!(stored(&g), rolls);
            assert_eq!(g.current_power(s), Some(base + 5));
        }
        10514 => {
            for n in [1, 6] {
                let mut h = g.clone();
                h.set_stored_die_results(s, 6, vec![n; 5]);
                h.refresh_continuous_state().unwrap();
                assert_eq!(h.current_power(s), Some(base + 5));
            }
        }
        10515 | 10516 => {
            for i in 0..2 {
                let q = step(&mut g, Phase::Combat, Some(Step::BeginCombat));
                stack(&mut g, q);
                if i == 0 {
                    struct Decline;
                    impl DecisionMaker for Decline {
                        fn decide_boolean(&mut self, _: &GameState, _: &BooleanContext) -> bool {
                            false
                        }
                        fn decide_options(
                            &mut self,
                            _: &GameState,
                            _: &SelectOptionsContext,
                        ) -> Vec<usize> {
                            vec![]
                        }
                    }
                    resolve_stack_entry_with(&mut g, &mut Decline)
                        .unwrap()
                        .expect_complete();
                    assert_eq!(stored(&g), rolls[..5]);
                    g.next_turn();
                    g.next_turn();
                } else {
                    g.force_next_die_roll(6);
                    resolve(&mut g, true);
                    assert_eq!(stored(&g), vec![6, 1, 3, 3, 4]);
                }
            }
        }
        _ => unreachable!(),
    }
}
fn rooms(c: &Case) {
    let mut g = game();
    for d in &c.faces {
        g.register_linked_face_definition(d);
    }
    let other = subject(
        &json!({"route":"bottomless-pool-locker-room","faces":["Bottomless Pool","Locker Room"]}),
    );
    for d in &other {
        g.register_linked_face_definition(d);
    }
    if c.id == 10528 {
        for locked in [true, false] {
            let mut h = g.clone();
            let v = if locked {
                let v = place(&mut h, &other[0]);
                h.mark_room_entered_with_no_unlocked_door(v);
                v
            } else {
                let v = enter(&mut h, &other[0]);
                while !h.stack.is_empty() {
                    resolve(&mut h, true);
                }
                v
            };
            assert_eq!(
                ironsmith::special_actions::unlocked_room_doors(&h, v).len(),
                usize::from(!locked)
            );
            put(&mut h, &other[0], LIB);
            enter(&mut h, &c.faces[0]);
            resolve(&mut h, true);
            assert_eq!(h.player(A).unwrap().hand.len(), usize::from(locked));
        }
    } else {
        use ironsmith::special_actions::{RoomDoor, SpecialAction, perform, unlocked_room_doors};

        fn unlock(g: &mut GameState, room_id: ObjectId, linked: &CardDefinition) {
            fund(g, A, linked);
            g.turn.priority_player = Some(A);
            perform(
                SpecialAction::UnlockRoomDoor { room_id, door: RoomDoor::Linked },
                g, A, &mut First,
            ).unwrap();
            drain(g);
            while !g.stack.is_empty() {
                resolve(g, true);
            }
            assert_eq!(unlocked_room_doors(g, room_id).len(), 2);
        }

        let s = enter(&mut g, &c.faces[0]);
        while !g.stack.is_empty() {
            resolve(&mut g, true);
        }
        unlock(&mut g, s, &c.faces[1]);
        let rooms = [
            other,
            subject(&json!({"route":"charred-foyer-warped-space","faces":["Charred Foyer","Warped Space"]})),
            subject(&json!({"route":"cramped-vents-access-maze","faces":["Cramped Vents","Access Maze"]})),
        ];
        for (idx, defs) in rooms.iter().enumerate() {
            for d in defs {
                g.register_linked_face_definition(d);
            }
            let x = enter(&mut g, &defs[0]);
            while !g.stack.is_empty() {
                resolve(&mut g, true);
            }
            if idx != rooms.len() - 1 {
                unlock(&mut g, x, &defs[1]);
                continue;
            }
            for full in [false, true] {
                let mut h = g.clone();
                if full {
                    unlock(&mut h, x, &defs[1]);
                }
                assert_eq!(unlocked_room_doors(&h, x).len(), 1 + usize::from(full));
                h.refresh_continuous_state().unwrap();
                let mut q = step(&mut h, Phase::Beginning, Some(Step::Upkeep));
                q.entries.retain(|e| e.source == s);
                stack(&mut h, q);
                resolve(&mut h, true);
                // WinTheGameEffect records opponents' losses. The winner
                // remains in the game in the two-player resolution fixture.
                assert!(h.player(A).unwrap().is_in_game());
                assert_eq!(h.player(B).unwrap().has_lost, full);
            }
        }
    }
}
fn abilities(c: &Case) {
    let mut g = game();
    let s = place(&mut g, &c.def);
    match c.id {
        10373 => {
            let p = g.current_power(s);
            let y = put(
                &mut g,
                &named("hellspark-elemental", "Hellspark Elemental"),
                GY,
            );
            mana(&mut g, "1rr");
            activate(&mut g, y);
            assert_eq!(g.stack.len(), 1);
            resolve(&mut g, true);
            assert_eq!(g.current_power(s), p);
            let z = place(&mut g, &named("flamekin-brawler", "Flamekin Brawler"));
            activate(&mut g, z);
            assert_eq!(g.stack.len(), 2);
            resolve(&mut g, true);
            assert_eq!(g.current_power(s), p.map(|v| v + 1));
        }
        10422 => {
            let x = place(&mut g, &named("fire-drake", "Fire Drake"));
            mana(&mut g, "ww");
            activate(&mut g, x);
            resolve(&mut g, true);
            assert_eq!(g.player(A).unwrap().mana_pool.white, 1);
            assert!(ready(&mut g, x).is_none());
        }
        10425 => {
            let d = named("firespout", "Firespout");
            let x = creature(&mut g, "Ground", 2, 5);
            mana(&mut g, "www");
            cast(&mut g, A, &d, 0, false, &[]);
            resolve(&mut g, true);
            assert_eq!(g.damage_on(x), 0);
        }
        10428 => {
            let x = place(&mut g, &named("forest", "Forest"));
            assert!(g.current_has_subtype(x, Subtype::Plains));
            modify(
                &mut g,
                s,
                Modification::RewriteText(
                    ironsmith_core::TextChange::basic_land_type(Subtype::Plains, Subtype::Mountain)
                        .unwrap(),
                ),
            );
            assert!(g.current_has_subtype(x, Subtype::Mountain));
            action(&mut g, x, 0, true);
            assert_eq!(g.player(A).unwrap().mana_pool.red, 1);
        }
        10442 => {
            let v = creature(&mut g, "Hit", 2, 2);
            attach(&mut g, s, v);
            hit(&mut g, s, v, DamageTarget::Player(B));
            g.set_current_controller(v, B).unwrap();
            for leave in [false, true] {
                let mut h = g.clone();
                if leave {
                    h.move_object_by_effect(v, GY).unwrap();
                }
                resolve(&mut h, true);
                assert_eq!(h.player(B).unwrap().life, 40);
                assert_eq!(h.player(A).unwrap().life, 20);
            }
        }
        10481 | 10482 => {
            let other = place(&mut g, &typed(Subtype::Zombie));
            let v = put(&mut g, &body("Artifact creature"), GY);
            g.remove_summoning_sickness(s);
            mana(&mut g, "2b");
            let a = ready(&mut g, s).unwrap();
            perform(&mut g, a, 0, false, &[O(v)]);
            resolve(&mut g, true);
            find(&g, EX, "Artifact creature");
            assert_eq!(g.current_power(other), Some(3));
            assert_eq!(g.current_power(tokens(&g)[0]), Some(3));
            assert_eq!(g.current_power(s), Some(2));
        }
        10550 => {
            draw_pile(&mut g, A, 4);
            place(&mut g, &named("raging-goblin", "Raging Goblin"));
            for both in [false, true] {
                let mut h = g.clone();
                if both {
                    place(&mut h, &named("grizzly-bears", "Grizzly Bears"));
                }
                let q = step(&mut h, Phase::Beginning, Some(Step::Upkeep));
                stack(&mut h, q);
                resolve(&mut h, true);
                assert_eq!(h.player(A).unwrap().hand.len(), usize::from(both));
                assert_eq!(h.player(A).unwrap().graveyard.len(), 1);
            }
        }
        10660 => {
            g.move_object_by_effect(s, EX).unwrap();
            mana(&mut g, "wug");
            cast(&mut g, A, &c.def, 3, false, &[]);
            resolve(&mut g, true);
            let x = find(&g, BF, &c.name);
            assert_eq!(g.counter_count(x, PLUS), 3);
            g.remove_summoning_sickness(x);
            mana(&mut g, "1");
            let a = ready(&mut g, x).unwrap();
            perform(&mut g, a, 1, false, &[P(B)]);
            resolve(&mut g, true);
            assert_eq!(g.player(B).unwrap().life, 19);
            assert_eq!(g.counter_count(x, PLUS), 2);
        }
        10663 => {
            let l = place(&mut g, &land());
            attach(&mut g, s, l);
            let x = g.create_object_from_definition(&body("Taken"), B, BF);
            g.tap(x);
            put(&mut g, &land(), HAND);
            let a = ready(&mut g, l).unwrap();
            perform(&mut g, a, 0, false, &[O(x)]);
            resolve(&mut g, true);
            assert_eq!(g.current_controller(x), Some(A));
            assert!(g.is_tapped(x));
        }
        _ => unreachable!(),
    }
}
fn spells(c: &Case) {
    let mut g = game();
    match c.id {
        10438 => {
            let d = CardDefinitionBuilder::new(CardId::new(), "Witness")
                .card_types(vec![CardType::Creature])
                .power_toughness(PowerToughness::fixed(1, 1))
                .with_trigger(
                    ironsmith::triggers::Trigger::dies(ObjectFilter::creature()),
                    vec![Effect::gain_life(1)],
                )
                .build();
            for _ in 0..3 {
                place(&mut g, &d);
            }
            cast_subject(&mut g, c, &[]);
            let q = pass(&mut g, true);
            stack(&mut g, q);
            assert_eq!(g.battlefield.len(), 1);
            assert_eq!(g.stack.len(), 6);
        }
        10534 => {
            struct Scry(usize);
            impl DecisionMaker for Scry {
                fn decide_partition(
                    &mut self,
                    _: &GameState,
                    c: &PartitionContext,
                ) -> Vec<ObjectId> {
                    self.0 += 1;
                    assert_eq!(c.cards.len(), 2);
                    vec![]
                }
            }
            draw_pile(&mut g, A, 7);
            place(&mut g, &body("Old"));
            cast_subject(&mut g, c, &[]);
            place(&mut g, &body("New"));
            let mut dm = Scry(0);
            resolve_stack_entry_with(&mut g, &mut dm)
                .unwrap()
                .expect_complete();
            assert_eq!(dm.0, 1);
            assert_eq!(g.player(A).unwrap().hand.len(), 3);
        }
        10545 => {
            let v = g.create_object_from_definition(
                &named("platinum-emperion", "Platinum Emperion"),
                B,
                BF,
            );
            cast_subject(&mut g, c, &[O(v)]);
            resolve(&mut g, true);
            assert_eq!(g.player(B).unwrap().life, 18);
            assert_eq!(g.player(A).unwrap().life, 22);
            find(&g, GY, "Platinum Emperion");
        }
        10558 => {
            let x = creature(&mut g, "Target", 1, 1);
            modify(
                &mut g,
                x,
                Modification::AddAbility(StaticAbility::indestructible()),
            );
            draw_pile(&mut g, A, 1);
            for died in [false, true] {
                let mut h = g.clone();
                if died {
                    let v = creature(&mut h, "Victim", 1, 1);
                    h.move_object_by_effect(v, GY).unwrap();
                }
                cast_subject(&mut h, c, &[O(x)]);
                resolve(&mut h, true);
                assert!(h.battlefield.contains(&x));
                assert_eq!(h.player(A).unwrap().hand.len(), usize::from(died));
            }
        }
        10578 => {
            let m = place(&mut g, &named("mountain", "Mountain"));
            let v = g.create_object_from_definition(&body("Captive"), B, BF);
            cast_subject(&mut g, c, &[O(m)]);
            let q = pass(&mut g, true);
            aim(&mut g, q, v);
            resolve(&mut g, true);
            find(&g, EX, "Captive");
            g.set_current_controller(m, B).unwrap();
            ironsmith::game_loop::check_and_apply_sbas(&mut g, &mut TriggerQueue::new()).unwrap();
            drain(&mut g);
            find(&g, GY, &c.name);
            find(&g, BF, "Captive");
        }
        10590 | 10591 => {
            if c.id == 10590 {
                place(&mut g, &named("anointed-procession", "Anointed Procession"));
            } else {
                place(&mut g, &named("glorious-anthem", "Glorious Anthem"));
            }
            let s = place(&mut g, &c.def);
            let e = g
                .current_abilities(s)
                .unwrap()
                .into_iter()
                .find_map(|a| match a.kind {
                    AbilityKind::Triggered(t)
                        if t.trigger.saga_chapters().is_some_and(|ns| ns.contains(&3)) =>
                    {
                        Some(t.effects)
                    }
                    _ => None,
                })
                .unwrap();
            g.push_to_stack(StackEntry::ability(s, A, e));
            resolve(&mut g, true);
            let n = if c.id == 10590 { 2 } else { 1 };
            assert_eq!(tokens(&g).len(), n);
            assert_eq!(g.player(A).unwrap().life, 20 - 10 * n as i32);
            if n == 1 {
                assert_eq!(g.current_power(tokens(&g)[0]), Some(11));
            }
        }
        10632 => {
            let s = place(&mut g, &c.def);
            let d = CardDefinitionBuilder::new(CardId::new(), "Study")
                .card_types(vec![CardType::Sorcery])
                .subtypes(vec![Subtype::Lesson])
                .mana_cost(ManaCost::from_generic(0))
                .with_spell_effect(vec![Effect::gain_life(1)])
                .build();
            for _ in 0..2 {
                put(&mut g, &d, GY);
            }
            draw_pile(&mut g, A, 2);
            let spell = cast(&mut g, A, &d, 0, false, &[]);
            assert_eq!(g.stack[1].object_id, s);
            resolve(&mut g, true);
            assert_eq!(g.stack[0].object_id, spell);
            assert!(g.player(A).unwrap().hand.is_empty());
            assert_eq!(g.player(A).unwrap().graveyard.len(), 3);
        }
        _ => unreachable!(),
    }
}
fn opening(c: &Case) {
    let mut g = GameState::new(vec!["A".into(), "B".into(), "C".into()], 20);
    let third = PlayerId(2);
    g.turn.turn_number = 1;
    g.turn.active_player = A;
    g.turn.priority_player = Some(A);
    g.turn.phase = Phase::FirstMain;
    g.turn.step = None;
    let n = if c.id == 10735 { 1 } else { 2 };
    for _ in 0..n {
        let x = put(&mut g, &c.def, HAND);
        let e = c
            .def
            .abilities
            .iter()
            .find_map(|a| match &a.kind {
                AbilityKind::Static(s) => s.pregame_action_effects(),
                _ => None,
            })
            .unwrap()
            .to_vec();
        g.reveal_opening_hand_card(x);
        g.push_to_stack(StackEntry::ability(x, A, e));
        resolve(&mut g, true);
    }
    if c.id == 10742 {
        for p in [B, third] {
            draw_pile(&mut g, p, 15);
        }
        let q = step(&mut g, Phase::Beginning, Some(Step::Upkeep));
        stack(&mut g, q);
        assert_eq!(g.stack.len(), 2);
        for _ in 0..2 {
            resolve(&mut g, true);
        }
        for p in [B, third] {
            assert_eq!(g.player(p).unwrap().graveyard.len(), 14);
        }
    } else {
        for p in [B, third] {
            let x = cast(&mut g, p, &boon("First", 0), 0, false, &[]);
            assert_eq!(g.stack.len(), 1 + n);
            for _ in 0..n {
                resolve(&mut g, false);
            }
            assert!(!g.stack.iter().any(|e| e.object_id == x));
            cast(&mut g, p, &boon("Next", 0), 0, false, &[]);
            assert_eq!(g.stack.len(), 1);
            resolve(&mut g, true);
        }
    }
}
fn chandra(c: &Case) {
    let mut g = game();
    let walker = named("chandra-acolyte-of-flame", "Chandra, Acolyte of Flame");
    match c.id {
        10754 => {
            let s = place(&mut g, &c.def);
            g.remove_summoning_sickness(s);
            action(&mut g, s, 0, true);
            mana(&mut g, "1r");
            let x = put(&mut g, &walker, HAND);
            assert!(can(&mut g, x, A));
            let mut other = walker.clone();
            other.card.subtypes.clear();
            let v = put(&mut g, &other, HAND);
            assert!(!can(&mut g, v, A));
        }
        10763 => {
            g = GameState::new(vec!["A".into(), "B".into(), "C".into()], 20);
            g.turn.active_player = A;
            g.turn.priority_player = Some(A);
            g.turn.phase = Phase::FirstMain;
            g.turn.step = None;
            let third = PlayerId(2);
            apply(
                &mut g,
                Effect::deal_damage(3, ChooseSpec::SpecificPlayer(third)),
            );
            assert_eq!(
                g.turn_store
                    .turn_history
                    .total_noncombat_damage_to_players(&[third]),
                3
            );
            let x = put(&mut g, &c.def, HAND);
            let mut before = g.clone();
            mana(&mut before, "2r");
            assert!(can(&mut before, x, A), "opponent still present");
            assert!(g.leave_game(third).unwrap());
            mana(&mut g, "1r");
            assert!(!can(&mut g, x, A));
            mana(&mut g, "1");
            assert!(can(&mut g, x, A));
        }
        10774 => {
            let s = place(&mut g, &c.def);
            let x = place(&mut g, &walker);
            mana(&mut g, "3");
            activate(&mut g, x);
            assert_eq!(g.stack[1].object_id, s);
            resolve(&mut g, true);
            assert_eq!(g.stack.len(), 2);
            assert_eq!(g.player(A).unwrap().mana_pool.total(), 2);
        }
        10779 | 10780 => {
            let y = g.create_object_from_definition(&body("Opponent"), B, BF);
            let before = place(&mut g, &walker);
            cast_subject(&mut g, c, &[O(y)]);
            g.move_object_by_effect(before, GY).unwrap();
            for n in 0..=2 {
                let mut h = g.clone();
                if n > 0 {
                    place(&mut h, &walker);
                }
                if n > 1 {
                    place(
                        &mut h,
                        &named("chandra-torch-of-defiance", "Chandra, Torch of Defiance"),
                    );
                }
                resolve(&mut h, true);
                assert_eq!(h.damage_on(y), if n == 0 { 3 } else { 5 });
            }
        }
        _ => unreachable!(),
    }
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "attack" => attacks(c),
        "entry" => entry(c),
        "dice" => dice(c),
        "rooms" => rooms(c),
        "ability" => abilities(c),
        "spell" => spells(c),
        "opening" => opening(c),
        "chandra" => chandra(c),
        _ => unreachable!(),
    }
}
