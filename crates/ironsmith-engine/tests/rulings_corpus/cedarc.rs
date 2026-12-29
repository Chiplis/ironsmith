//! Captain Rex Nebula through Cavern-Hoard Dragon.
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
    try_drain_pending_trigger_events(g, &mut q).unwrap();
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
        &mut First,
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
    game_loop::extract_target_requirements_from_program_with_modes as req,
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
fn direct(g: &mut GameState, id: ObjectId, target: Target) {
    let a = ready(g, id).unwrap();
    perform(g, a, 0, false, &[target]);
}
fn casting(c: &Case) {
    let mut g = game();
    match c.id {
        9757 => {
            for _ in 0..2 {
                cast(&mut g, A, &boon("Earlier", 0), 0, false, &[]);
                resolve(&mut g, true);
            }
            let s = place(&mut g, &c.def);
            cast(&mut g, A, &boon("Third", 0), 0, false, &[]);
            assert_eq!(g.stack.len(), 2);
            resolve(&mut g, true);
            assert_eq!(g.counter_count(s, PLUS), 1);
        }
        9798 | 9800 | 9801 => {
            let own = creature(&mut g, "First", 3, 3);
            let other = g.create_object_from_definition(&body("Borrower"), B, BF);
            let s = place(&mut g, &c.def);
            attach(&mut g, s, other);
            assert_eq!(g.current_controller(s), Some(A));
            let (d, t) = match c.id {
                9798 => (named("disenchant", "Disenchant"), O(s)),
                9800 => (named("holy-strength", "Holy Strength"), O(own)),
                _ => (named("lightning-bolt", "Lightning Bolt"), O(own)),
            };
            if c.id == 9798 {
                modify(
                    &mut g,
                    other,
                    Modification::SetCardTypes(vec![CardType::Creature]),
                );
            }
            if c.id == 9801 {
                let mut h = g.clone();
                fund(&mut h, A, &d);
                cast(&mut h, A, &d, 0, false, &[t]);
                assert_eq!(h.stack.len(), 1);
            }
            g.turn.active_player = B;
            fund(&mut g, B, &d);
            cast(&mut g, B, &d, 0, false, &[t]);
            assert_eq!(g.stack.len(), 2);
            assert_eq!(g.stack[1].controller, A);
            resolve(&mut g, true);
            assert_eq!(
                g.stack[0].targets,
                vec![if c.id == 9798 { t } else { O(other) }]
            );
        }
        9847 => {
            let s = place(&mut g, &c.def);
            action(&mut g, s, 0, true);
            // A Dragon-producing sorcery, with the Orb paying the red pip.
            let mut token = body("Dragon");
            token.card.subtypes.push(Subtype::Dragon);
            let probe = CardDefinitionBuilder::new(CardId::new(), "Summon Dragon")
                .card_types(vec![CardType::Sorcery])
                .mana_cost(ManaCost::from_symbols(vec![ManaSymbol::Red]))
                .with_spell_effect(vec![Effect::create_tokens(token, 1)])
                .build();
            cast(&mut g, A, &probe, 0, false, &[]);
            resolve(&mut g, true);
            let t = tokens(&g)[0];
            assert!(g.current_has_subtype(t, Subtype::Dragon));
            assert!(!g.current_has_static_ability_id(t, K::Haste));
        }
        10133 => {
            place(&mut g, &c.def);
            let x = cast(&mut g, B, &boon("Taken", 0), 0, false, &[]);
            let d = named("commandeer", "Commandeer");
            fund(&mut g, A, &d);
            cast(&mut g, A, &d, 0, false, &[O(x)]);
            resolve(&mut g, true);
            assert_eq!(g.stack[0].controller, A);
            resolve(&mut g, true);
            assert_eq!(g.player(A).unwrap().life, 21);
            find(&g, GY, "Taken");
            // Commandeer itself was cast by A from hand, so it does rebound.
            assert!(
                g.objects_in_zone(EX)
                    .iter()
                    .all(|&id| g.current_name(id).as_deref() == Some("Commandeer"))
            );
        }
        10209 => {
            let s = place(&mut g, &c.def);
            let v = creature(&mut g, "Countered", 2, 2);
            let d = named("lightning-bolt", "Lightning Bolt");
            for k in [None, Some(PLUS), Some(CounterType::Charge)] {
                let mut h = g.clone();
                if let Some(t) = k {
                    h.add_counters(v, t, 1).unwrap();
                }
                fund(&mut h, B, &d);
                cast(&mut h, B, &d, 0, false, &[O(v)]);
                assert_eq!(h.stack.len(), 1 + usize::from(k.is_some()));
                assert!(h.battlefield.contains(&s));
            }
        }
        10245 => {
            g.turn.phase = Phase::Combat;
            g.turn.step = Some(Step::BeginCombat);
            fund(&mut g, A, &c.def);
            let s = put(&mut g, &c.def, HAND);
            assert!(!can(&mut g, s, A));
            put(&mut g, &body("Dead"), GY);
            assert!(can(&mut g, s, A));
        }
        10271 => {
            put(&mut g, &body("Dead"), GY);
            cast_subject(&mut g, c, &[]);
            resolve(&mut g, true);
            let v = find(&g, BF, "Dead");
            assert_eq!(g.counter_count(v, PLUS), 1);
        }
        10288 => {
            let d = place(&mut g, &typed(Subtype::Dragon));
            let t = creature(&mut g, "Target", 5, 5);
            cast_subject(&mut g, c, &[O(t)]);
            g.move_object_by_effect(d, GY).unwrap();
            assert!(
                g.stack[0]
                    .tagged_objects
                    .values()
                    .flatten()
                    .any(|o| o.object_id == d)
            );
            resolve(&mut g, true);
            assert_eq!(g.current_power(t), Some(2));
        }
        _ => unreachable!(),
    }
}
fn abilities(c: &Case) {
    let mut g = game();
    let s = place(&mut g, &c.def);
    match c.id {
        9806 => {
            let x = creature(&mut g, "Host", 1, 1);
            attach(&mut g, s, x);
            assert_eq!(g.current_toughness(x), Some(3));
            activate(&mut g, s);
            assert!(!g.battlefield.contains(&s));
            assert_eq!(g.current_toughness(x), Some(1));
            // The spell creates a one-shot replacement. Test its behavior
            // on either side of resolution, including consumption.
            let mut before = g.clone();
            apply(&mut before, Effect::destroy(ChooseSpec::SpecificObject(x)));
            assert!(!before.battlefield.contains(&x));
            resolve(&mut g, true);
            apply(&mut g, Effect::destroy(ChooseSpec::SpecificObject(x)));
            assert!(g.battlefield.contains(&x) && g.is_tapped(x));
            apply(&mut g, Effect::destroy(ChooseSpec::SpecificObject(x)));
            assert!(!g.battlefield.contains(&x));
        }
        9821 | 9826 => {
            let d = named("phantom-tiger", "Phantom Tiger");
            apply(&mut g, Effect::create_tokens(d, 1));
            let x = tokens(&g)[0];
            assert_eq!(g.counter_count(x, PLUS), 2);
            g.add_counters(x, PLUS, 3).unwrap();
            put(&mut g, &land(), LIB);
            drain(&mut g);
            while !g.stack.is_empty() {
                resolve(&mut g, true);
            }
            mana(&mut g, "w");
            activate(&mut g, s);
            let q = pass(&mut g, true);
            stack(&mut g, q);
            assert_eq!(g.class_level(s), 2);
            resolve(&mut g, true);
            let y = tokens(&g).into_iter().find(|&id| id != x).unwrap();
            assert_eq!(g.current_name(y), g.current_name(x));
            assert_eq!(g.counter_count(y, PLUS), 2);
            assert_eq!(g.counter_count(x, PLUS), 5);
        }
        9831 => {
            let l = place(&mut g, &land());
            attach(&mut g, s, l);
            let x = place(&mut g, &typed(Subtype::Caribou));
            assert!(ready(&mut g, s).is_none());
            mana(&mut g, "ww");
            activate(&mut g, l);
            resolve(&mut g, true);
            assert_eq!(tokens(&g).len(), 1);
            activate(&mut g, s);
            assert!(tokens(&g).is_empty());
            assert!(g.battlefield.contains(&x));
        }
        9851 => {
            let m = CounterType::MinusOneMinusOne;
            g.add_counters(s, m, 2).unwrap();
            let x = creature(&mut g, "Own", 2, 2);
            let y = g.create_object_from_definition(&body("Enemy"), B, BF);
            mana(&mut g, "b");
            activate(&mut g, s);
            assert_eq!(g.counter_count(s, m), 1);
            resolve(&mut g, true);
            for v in [s, x, y] {
                assert_eq!(g.counter_count(v, m), 1);
            }
        }
        9897 | 9898 => {
            let ids: Vec<_> = (0..3).map(|_| put(&mut g, &land(), GY)).collect();
            g.remove_summoning_sickness(s);
            mana(&mut g, "2b");
            for n in 0..=3 {
                let mut h = g.clone();
                let a = ready(&mut h, s).unwrap();
                let picks: Vec<_> = ids[..n].iter().map(|&x| O(x)).collect();
                perform(&mut h, a, 0, false, &picks);
                assert_eq!(h.stack[0].targets, picks);
                if c.id == 9897 && n == 3 {
                    h.move_object_by_effect(ids[0], HAND).unwrap();
                }
                resolve(&mut h, true);
                assert_eq!(
                    h.objects_in_zone(EX).len(),
                    n - usize::from(c.id == 9897 && n == 3)
                );
            }
        }
        10292 => {
            let x = creature(&mut g, "Other", 2, 2);
            let v = place(&mut g, &typed(Subtype::Sliver));
            g.refresh_continuous_state().unwrap();
            let acts: Vec<_> = g
                .current_abilities(s)
                .unwrap()
                .into_iter()
                .filter_map(|a| {
                    if let AbilityKind::Activated(a) = a.kind {
                        Some(a.effects)
                    } else {
                        None
                    }
                })
                .collect();
            assert_eq!(acts.len(), 2);
            for (i, e) in acts.iter().enumerate() {
                let r = req(&g, e, A, Some(s), None);
                for t in [P(A), P(B), O(v)] {
                    assert!(r[0].legal_targets.contains(&t));
                }
                assert_eq!(r[0].legal_targets.contains(&O(x)), i == 0);
            }
        }
        _ => unreachable!(),
    }
}
fn triggers(c: &Case) {
    let mut g = game();
    match c.id {
        9834 => {
            let s = place(&mut g, &c.def);
            g.push_to_stack(StackEntry::ability(s, A, vec![Effect::sacrifice_source()]));
            let q = pass(&mut g, true);
            stack(&mut g, q);
            assert!(!g.battlefield.contains(&s));
            assert_eq!(g.stack.len(), 1);
            resolve(&mut g, true);
            assert_eq!(g.player(A).unwrap().life, 21);
        }
        9844 => {
            put(&mut g, &body("Returned"), GY);
            enter(&mut g, &c.def);
            resolve(&mut g, true);
            let t = find(&g, BF, "Returned");
            assert!(!ironsmith::can_attack(g.object(t).unwrap(), &g));
            g.remove_summoning_sickness(t);
            assert!(ironsmith::can_attack(g.object(t).unwrap(), &g));
            g.tap(t);
            assert!(!ironsmith::can_attack(g.object(t).unwrap(), &g));
        }
        9865 => {
            let s = place(&mut g, &c.def);
            enter(&mut g, &body("Arrival"));
            assert_eq!(g.stack[0].object_id, s);
            resolve(&mut g, false);
            assert_eq!(g.player(A).unwrap().life, 19);
            assert_eq!(g.player(A).unwrap().mana_pool.total(), 1);
        }
        9905 => {
            let s = place(&mut g, &c.def);
            let x = creature(&mut g, "Buffed", 3, 3);
            g.add_counters(x, PLUS, 5).unwrap();
            assert_eq!(g.current_power(x), Some(8));
            g.move_object_by_effect(x, GY).unwrap();
            assert_eq!(g.current_power(s), Some(3));
        }
        9908 => {
            let s = place(&mut g, &c.def);
            let v = put(&mut g, &body("Dead"), GY);
            g.move_object_by_effect(s, GY).unwrap();
            drain(&mut g);
            assert_eq!(g.stack[0].targets, vec![O(v)]);
            mana(&mut g, "2");
            for yes in [false, true] {
                let mut h = g.clone();
                resolve(&mut h, yes);
                assert_eq!(h.player(A).unwrap().hand.len(), usize::from(yes));
            }
        }
        9928 => {
            let s = place(&mut g, &c.def);
            g.create_object_from_definition(&land(), B, BF);
            put(&mut g, &named("plains", "Plains"), LIB);
            attack(&mut g, s, A);
            block(&mut g, &[]);
            let co = g.combat.clone().unwrap();
            g.turn.step = Some(Step::CombatDamage);
            let ev = ironsmith::execute_combat_damage_step(&mut g, &co, false);
            let mut q = TriggerQueue::new();
            ironsmith::game_loop::queue_combat_damage_triggers(&mut g, &ev, &mut q);
            stack(&mut g, q);
            assert_eq!(g.stack.len(), 1);
            let mut h = g.clone();
            h.move_object_by_effect(s, GY).unwrap();
            resolve(&mut h, true);
            find(&h, GY, &c.name);
            assert!(h.player(A).unwrap().hand.is_empty());
            assert_eq!(h.player(A).unwrap().library.len(), 1);
            resolve(&mut g, true);
            find(&g, HAND, &c.name);
            find(&g, BF, "Plains");
        }
        9950 => {
            struct Scry(usize);
            impl DecisionMaker for Scry {
                fn decide_partition(
                    &mut self,
                    _: &GameState,
                    c: &PartitionContext,
                ) -> Vec<ObjectId> {
                    self.0 = c.cards.len();
                    vec![]
                }
            }
            for _ in 0..4 {
                put(&mut g, &land(), LIB);
            }
            let s = enter(&mut g, &c.def);
            place(&mut g, &typed(Subtype::Warrior));
            for remove in [false, true] {
                let mut h = g.clone();
                if remove {
                    h.move_object_by_effect(s, GY).unwrap();
                }
                let mut dm = Scry(0);
                resolve_stack_entry_with(&mut h, &mut dm)
                    .unwrap()
                    .expect_complete();
                assert_eq!(dm.0, if remove { 1 } else { 2 });
            }
        }
        10307 => {
            let s = place(&mut g, &c.def);
            let t = enter(&mut g, &named("phantasmal-image", "Phantasmal Image"));
            assert_eq!(g.current_name(t), g.current_name(s));
            while !g.stack.is_empty() {
                resolve(&mut g, false);
            }
            let x = g.move_object_by_effect(t, GY).unwrap();
            drain(&mut g);
            assert_eq!(g.stack[0].targets, vec![O(x)]);
            resolve(&mut g, true);
            assert!(!g.player(A).unwrap().graveyard.contains(&x));
        }
        10329 => {
            let s = place(&mut g, &c.def);
            g.create_object_from_definition(&body("Earlier"), B, BF);
            hit(&mut g, s, s, DamageTarget::Player(B));
            g.create_object_from_definition(&body("Later"), B, BF);
            resolve(&mut g, true);
            assert_eq!(tokens(&g).len(), 2);
        }
        _ => unreachable!(),
    }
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
fn turns(c: &Case) {
    let mut g = game();
    match c.id {
        9745 | 9752 => {
            let src = place(&mut g, &c.def);
            let v = place(&mut g, &named("sol-ring", "Sol Ring"));
            let mut q = step(&mut g, Phase::Combat, Some(Step::BeginCombat));
            assert_eq!(q.entries[0].source, src);
            put_triggers_on_stack_with_dm(
                &mut g,
                &mut q,
                &mut Plan {
                    id: Some(v),
                    ..Default::default()
                },
            )
            .unwrap();
            resolve(&mut g, true);
            assert!(g.current_has_subtype(v, Subtype::Vehicle));
            if c.id == 9745 {
                ironsmith::turn::execute_cleanup_step(&mut g);
                assert!(!g.current_has_subtype(v, Subtype::Vehicle));
                assert!(
                    !g.current_abilities(v)
                        .unwrap()
                        .iter()
                        .any(|a| matches!(&a.kind, AbilityKind::Triggered(_)))
                );
            } else {
                let a = creature(&mut g, "First", 2, 5);
                let b = creature(&mut g, "Second", 2, 5);
                g.push_to_stack(StackEntry::ability(
                    v,
                    A,
                    vec![Effect::deal_damage(
                        1,
                        ChooseSpec::All(ObjectFilter::creature()),
                    )],
                ));
                let q = pass(&mut g, true);
                stack(&mut g, q);
                for id in [a, b] {
                    assert_eq!(g.damage_on(id), 1);
                }
                assert_eq!(g.stack.iter().filter(|e| e.object_id == v).count(), 1);
            }
        }
        9778 | 9782 => {
            let s = enter(&mut g, &c.def);
            assert_eq!(g.current_controller(s), Some(B));
            let q = step(&mut g, Phase::Beginning, Some(Step::Upkeep));
            assert!(q.entries.is_empty());
            g.turn.active_player = B;
            g.turn.priority_player = Some(B);
            for life in [1, 20] {
                let mut h = g.clone();
                h.write_life_total(B, life);
                let mut q = step(&mut h, Phase::Beginning, Some(Step::Upkeep));
                let mut dm = Plan::default();
                put_triggers_on_stack_with_dm(&mut h, &mut q, &mut dm).unwrap();
                assert_eq!(h.stack[0].controller, B);
                assert!(dm.order.contains(&B));
                resolve(&mut h, true);
                assert_eq!(h.player(B).unwrap().life, 4);
                assert_eq!(h.player(A).unwrap().life, 20);
            }
        }
        9890 => {
            g = GameState::new(vec!["A".into(), "B".into(), "C".into()], 20);
            g.turn.active_player = A;
            let third = PlayerId(2);
            place(&mut g, &c.def);
            for p in [B, third, third] {
                g.create_object_from_definition(&named("island", "Island"), p, BF);
            }
            for (p, n) in [(B, 1), (third, 2)] {
                g.turn.active_player = A;
                g.turn.priority_player = Some(A);
                g.mark_main_phase_started();
                let mut q = step(&mut g, Phase::FirstMain, None);
                put_triggers_on_stack_with_dm(
                    &mut g,
                    &mut q,
                    &mut Plan {
                        player: Some(p),
                        ..Default::default()
                    },
                )
                .unwrap();
                assert_eq!(g.stack[0].targets, vec![P(p)]);
                resolve(&mut g, true);
                assert_eq!(g.player(A).unwrap().mana_pool.total(), n);
                // This fixture advances turns directly, bypassing the
                // turn runner's phase-end mana cleanup.
                g.empty_mana_pools().unwrap();
                assert_eq!(g.player(A).unwrap().mana_pool.total(), 0);
                ironsmith::turn::execute_cleanup_step(&mut g);
                for _ in 0..3 {
                    g.next_turn();
                }
            }
        }
        10172 => {
            for d in &c.faces {
                g.register_linked_face_definition(d);
            }
            let s = place(&mut g, &c.def);
            assert!(g.current_toughness(s) > g.current_power(s));
            creature(&mut g, "Wall", 1, 8);
            for test in [false, true] {
                let mut h = g.clone();
                creature(&mut h, "Other", 2, if test { 3 } else { 2 });
                let q = step(&mut h, Phase::Combat, Some(Step::BeginCombat));
                assert_eq!(q.entries.len(), usize::from(test));
            }
        }
        _ => unreachable!(),
    }
}
fn cases(c: &Case) {
    let mut g = game();
    let s = place(&mut g, &c.def);
    let case = if c.id == 9953 {
        place(
            &mut g,
            &named("case-of-the-gorgon-s-kiss", "Case of the Gorgon's Kiss"),
        )
    } else {
        s
    };
    for full in [false, true] {
        let mut h = g.clone();
        if c.id == 9965 {
            let mut x = place(&mut h, &body("Blink"));
            for i in 0..3 {
                if i > 0 && (i == 1 || full) {
                    let y = h.move_object_by_effect(x, EX).unwrap();
                    x = h.move_object_by_effect(y, BF).unwrap();
                }
                h.push_to_stack(StackEntry::ability(
                    x,
                    A,
                    vec![Effect::deal_damage(1, ChooseSpec::SpecificPlayer(B))],
                ));
                resolve(&mut h, true);
            }
        } else {
            for _ in 0..2 {
                let x = creature(&mut h, "Dead", 1, 1);
                h.move_object_by_effect(x, GY).unwrap();
            }
            let x = if full {
                creature(&mut h, "Third", 1, 1)
            } else {
                place(&mut h, &land())
            };
            if c.id != 9953 {
                modify(
                    &mut h,
                    x,
                    Modification::SetCardTypes(vec![if full {
                        CardType::Artifact
                    } else {
                        CardType::Creature
                    }]),
                );
                assert_eq!(h.current_is_creature(x), !full);
            }
            h.move_object_by_effect(x, GY).unwrap();
        }
        let mut q = step(&mut h, Phase::Ending, Some(Step::End));
        q.entries.retain(|t| t.source == case);
        assert_eq!(q.entries.len(), usize::from(full));
        if full {
            stack(&mut h, q);
            let mut q = pass(&mut h, true);
            stack(&mut h, std::mem::take(&mut q));
            assert!(h.is_case_solved(case));
            if c.id == 9953 {
                assert_eq!(h.stack.len(), 1);
                assert_eq!(h.stack[0].object_id, s);
            }
        }
    }
}
fn choices(c: &Case) {
    let mut g = game();
    match c.id {
        10153 | 10154 | 10156 | 10158 | 10161 | 10162 => {
            let gear = c.id >= 10158;
            let both = if gear {
                enter(&mut g, &c.def)
            } else {
                let v = place(&mut g, &body("Both"));
                cast_subject(&mut g, c, &[]);
                v
            };
            let late = creature(&mut g, "Late", 1, 1);
            let junk = creature(&mut g, "Unchosen", 1, 1);
            let mut d = land();
            if gear {
                d.card.card_types.push(CardType::Artifact);
            }
            let l = place(&mut g, &d);
            assert!(g.stack[0].targets.is_empty());
            for same in [true, false] {
                let mut h = g.clone();
                let mut dm = Plan {
                    id: Some(if same { both } else { late }),
                    ..Default::default()
                };
                resolve_stack_entry_with(&mut h, &mut dm)
                    .unwrap()
                    .expect_complete();
                assert!(h.battlefield.contains(&both));
                assert!(h.battlefield.contains(&l));
                assert_eq!(h.battlefield.contains(&late), !same);
                assert!(!h.battlefield.contains(&junk));
            }
        }
        10175 => {
            let l = place(&mut g, &land());
            let x = creature(&mut g, "Victim", 2, 2);
            cast_subject(&mut g, c, &[]);
            assert!(g.stack[0].chosen_modes.is_none());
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
                assert_eq!(h.battlefield.contains(&l), last);
                assert_eq!(h.battlefield.contains(&x), !last);
            }
        }
        10176 => {
            let l = place(&mut g, &land());
            let d = &c.faces[0];
            let x = put(&mut g, d, HAND);
            let r = req(&g, d.spell_effect.as_ref().unwrap(), A, Some(x), None);
            assert!(r[0].legal_targets.contains(&O(l)));
            spell(&mut g, d, A, vec![O(l)]);
            resolve(&mut g, true);
            assert!(g.current_has_static_ability_id(l, K::Haste));
        }
        10180 | 10186 => {
            let d = CardDefinitionBuilder::new(CardId::new(), "Observer")
                .card_types(vec![CardType::Creature])
                .power_toughness(PowerToughness::fixed(1, 1))
                .with_trigger(
                    ironsmith::triggers::Trigger::dies(ObjectFilter::creature()),
                    vec![Effect::gain_life(1)],
                )
                .build();
            for p in [A, B] {
                g.create_object_from_definition(&body("Both"), p, BF);
                g.create_object_from_definition(&d, p, BF);
            }
            for f in &c.faces {
                g.register_linked_face_definition(f);
            }
            let x = g.create_object_from_definition(&c.def, A, Zone::Stack);
            g.object_mut(x).unwrap().apply_definition_face(&c.faces[1]);
            g.push_to_stack(
                StackEntry::new(x, A).with_casting_method(ironsmith::CastingMethod::SplitOtherHalf),
            );
            let mut dm = Plan::default();
            resolve_stack_entry_with(&mut g, &mut dm)
                .unwrap()
                .expect_complete();
            assert!(g.battlefield.is_empty());
            if c.id == 10186 {
                dm.order.dedup();
                assert_eq!(dm.order, vec![A, B]);
                drain(&mut g);
                assert_eq!(g.stack.len(), 8, "both observers see all four deaths");
            }
        }
        _ => unreachable!(),
    }
}
use ironsmith::{decision::BlockerDeclaration, game_loop::apply_multiplayer_blocker_declarations};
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
    assert!(combat.block_declaration_complete);
    g.combat = Some(combat);
    q
}
fn battles(c: &Case) {
    let mut g = game();
    let s = place(&mut g, &c.def);
    let y = g.create_object_from_definition(&body("Blocker"), B, BF);
    match c.id {
        10197 => {
            let mut d = typed(Subtype::Goblin);
            d.card.subtypes.push(Subtype::Elemental);
            let x = place(&mut g, &d);
            let z = g.create_object_from_definition(&body("Second"), B, BF);
            attack(&mut g, x, A);
            g.turn.step = Some(Step::DeclareBlockers);
            let mut co = g.combat.clone().unwrap();
            assert!(ironsmith::combat_state::declare_blockers(&g, &mut co, vec![(y, x)]).is_err());
            block(&mut g, &[(y, x), (z, x)]);
        }
        10219 | 10220 => {
            let x = creature(&mut g, "Attacker", 2, 2);
            let n = if c.id == 10219 { 0 } else { 3 };
            if n > 0 {
                g.add_counters(s, PLUS, n).unwrap();
            }
            attack(&mut g, x, A);
            block(&mut g, &[(y, x)]);
            mana(&mut g, "1");
            direct(&mut g, s, O(y));
            assert_eq!(g.counter_count(s, PLUS), 0);
            resolve(&mut g, true);
            assert_eq!(g.damage_on(y), n);
            if n > 0 {
                ironsmith::game_loop::check_and_apply_sbas(&mut g, &mut TriggerQueue::new())
                    .unwrap();
                assert!(!g.battlefield.contains(&y));
                let cs = g.combat.clone().unwrap();
                assert!(ironsmith::combat_state::is_blocked(&cs, x));
                g.turn.step = Some(Step::CombatDamage);
                ironsmith::game_loop::execute_combat_damage_step(&mut g, &cs, false);
                assert_eq!(g.player(B).unwrap().life, 20);
            }
        }
        10309 | 10310 => {
            let x = creature(&mut g, "Flanker", 2, 2);
            let count = if c.id == 10309 { 2 } else { 1 };
            for _ in 0..count {
                modify(
                    &mut g,
                    x,
                    Modification::AddAbility(StaticAbility::flanking()),
                );
            }
            attack(&mut g, x, A);
            let q = block(&mut g, &[(y, x)]);
            assert_eq!(
                q.entries.iter().filter(|e| e.source == x).count(),
                count + 1
            );
        }
        _ => unreachable!(),
    }
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "cast" => casting(c),
        "ability" => abilities(c),
        "trigger" => triggers(c),
        "turn" => turns(c),
        "case" => cases(c),
        "choice" => choices(c),
        "combat" => battles(c),
        _ => unreachable!(),
    }
}
