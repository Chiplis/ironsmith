//! Chandra, Acolyte of Flame through Chorus of the Conclave.
use super::*;
use ironsmith::{
    ChooseSpec, DecisionMaker, Effect, LegalAction, ManaCost, ManaSymbol, ObjectKind,
    PriorityLoopState, PriorityResponse, StackEntry, Step, Subtype, Target, TriggerQueue,
    decision::{GameProgress, SelectFirstDecisionMaker as First},
    decisions::context::{BooleanContext, DecisionContext, SelectOptionsContext, TargetsContext},
    game_loop::{
        CastStage, apply_decision_context_with_dm as auto,
        apply_priority_response_with_dm as answer, put_triggers_on_stack_with_dm,
        resolve_stack_entry_with, try_drain_pending_trigger_events,
    },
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
    decisions::context::{NumberContext, SelectObjectsContext, TextInputContext},
};
fn apply(g: &mut GameState, e: Effect) {
    let src = g.new_object_id();
    g.push_to_stack(StackEntry::ability(src, A, vec![e]));
    resolve(g, true);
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
    fn decide_text(&mut self, _: &GameState, _: &TextInputContext) -> String {
        "Lightning Bolt".into()
    }
    fn decide_number(&mut self, _: &GameState, c: &NumberContext) -> u32 {
        4u32.clamp(c.min, c.max)
    }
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
fn bolter() -> CardDefinition {
    named("lightning-bolt", "Lightning Bolt")
}
fn run_plan(g: &mut GameState, dm: &mut dyn DecisionMaker) {
    resolve_stack_entry_with(g, dm).unwrap().expect_complete();
}
fn loyalty(g: &mut GameState, s: ObjectId, n: usize, ts: Vec<Target>) {
    let (i, p) = g
        .current_abilities(s)
        .unwrap()
        .into_iter()
        .enumerate()
        .filter_map(|(i, a)| {
            if let AbilityKind::Activated(a) = a.kind {
                Some((i, a.effects))
            } else {
                None
            }
        })
        .nth(n)
        .unwrap();
    let req = ironsmith::game_loop::extract_target_requirements_from_program_with_modes(
        g,
        &p,
        A,
        Some(s),
        None,
    );
    for t in &ts {
        assert!(req.iter().any(|r| r.legal_targets.contains(t)));
    }
    let mut entry = StackEntry::ability(s, A, p).with_ability_index(i);
    entry.target_assignments =
        ironsmith::game_loop::build_target_assignments(&req, &ts, 0).unwrap();
    entry.targets = ts;
    g.push_to_stack(entry);
}
fn later(g: &mut GameState) {
    g.combat = None;
    ironsmith::turn::execute_cleanup_step(g);
    g.next_turn();
    g.next_turn();
    g.turn.phase = Phase::FirstMain;
    g.turn.step = None;
    g.turn.priority_player = Some(A);
}
fn chandra(c: &Case) {
    let mut g = game();
    let s = place(&mut g, &c.def);
    match c.id {
        10782 => {
            let d = CardDefinitionBuilder::new(CardId::new(), "Scaled")
                .card_types(vec![CardType::Sorcery])
                .mana_cost(ManaCost::from_symbols(vec![ManaSymbol::X, ManaSymbol::Red]))
                .with_spell_effect(vec![Effect::gain_life(1)])
                .build();
            let x = put(&mut g, &d, GY);
            mana(&mut g, "4r");
            loyalty(&mut g, s, 2, vec![O(x)]);
            run_plan(&mut g, &mut Plan::default());
            assert_eq!(g.stack[0].x_value, Some(4));
            assert_eq!(g.player(A).unwrap().mana_pool.total(), 0);
        }
        10783 | 10784 | 10826 => {
            let x = put(&mut g, &bolter(), GY);
            loyalty(&mut g, s, if c.id == 10826 { 1 } else { 2 }, vec![O(x)]);
            for yes in [false, true] {
                let mut h = g.clone();
                mana(&mut h, "r");
                resolve(&mut h, yes);
                assert_eq!(h.stack.len(), usize::from(yes));
                assert_eq!(h.player(A).unwrap().mana_pool.red, u64::from(!yes));
                if yes {
                    resolve(&mut h, true);
                    find(&h, EX, "Lightning Bolt");
                } else {
                    assert!(!can(&mut h, x, A));
                }
            }
        }
        10793 => {
            let AbilityKind::Activated(a) = &c
                .def
                .abilities
                .iter()
                .find(|a| matches!(&a.kind, AbilityKind::Activated(_)))
                .unwrap()
                .kind
            else {
                unreachable!()
            };
            let r = ironsmith::game_loop::extract_target_requirements_from_program_with_modes(
                &g,
                &a.effects,
                A,
                Some(s),
                None,
            );
            assert!(r[0].legal_targets.contains(&P(B)));
            assert!(!r[0].legal_targets.contains(&O(s)));
        }
        10796 | 10797 => {
            let defs = subject(
                &json!({"route":"rowan-scholar-of-sparks-will-scholar-of-frost","faces":["Rowan, Scholar of Sparks","Will, Scholar of Frost"]}),
            );
            for d in &defs {
                g.register_linked_face_definition(d);
            }
            draw_pile(&mut g, A, 4);
            let x = put(&mut g, &defs[0], LIB);
            let k = g.object(x).unwrap().stable_id;
            loyalty(&mut g, s, if c.id == 10796 { 2 } else { 1 }, vec![]);
            resolve(&mut g, true);
            let v = g.find_object_by_stable_id(k).unwrap();
            assert!(g.exile.contains(&v));
            mana(&mut g, "6ru");
            let acts: Vec<_> = ironsmith::compute_legal_actions(&g, A)
                .unwrap()
                .into_iter()
                .filter(|a| matches!(a,LegalAction::CastSpell{spell_id,..}if *spell_id==v))
                .collect();
            let back = |a: &LegalAction| matches!(a,LegalAction::CastSpell{casting_method,..}if matches!(casting_method.origin_method(),ironsmith::CastingMethod::SplitOtherHalf|ironsmith::CastingMethod::SplitOtherHalfPlayFrom{..}));
            assert!(acts.iter().any(|a| !back(a)));
            assert_eq!(
                acts.iter().any(back),
                c.id == 10797,
                "Will is blue when cast"
            );
        }
        10798 => {
            draw_pile(&mut g, A, 5);
            loyalty(&mut g, s, 2, vec![]);
            resolve(&mut g, true);
            for more in [false, true] {
                let mut h = g.clone();
                if more {
                    place(
                        &mut h,
                        &named("sphere-of-resistance", "Sphere of Resistance"),
                    );
                    mana(&mut h, "1");
                }
                mana(&mut h, "r");
                cast(&mut h, A, &bolter(), 0, false, &[P(B)]);
                let t = h.stack[1].targets[0];
                resolve(&mut h, true);
                let n = if more { 2 } else { 1 };
                match t {
                    P(p) => assert_eq!(h.player(p).unwrap().life, 20 - n),
                    O(v) => assert_eq!(h.damage_on(v), n as u32),
                }
            }
        }
        10820 => {
            draw_pile(&mut g, A, 5);
            put(&mut g, &named("divination", "Divination"), LIB);
            put(&mut g, &bolter(), LIB);
            loyalty(&mut g, s, 2, vec![]);
            resolve(&mut g, true);
            let a = find(&g, HAND, "Divination");
            let b = find(&g, HAND, "Lightning Bolt");
            assert!(can(&mut g, a, A));
            g.turn.phase = Phase::Combat;
            g.turn.step = Some(Step::BeginCombat);
            assert!(!can(&mut g, a, A));
            assert!(can(&mut g, b, A));
        }
        10841 => {
            assert!(g.player(A).unwrap().hand.is_empty());
            draw_pile(&mut g, A, 4);
            loyalty(&mut g, s, 0, vec![]);
            resolve(&mut g, true);
            assert_eq!(g.exile.len(), 3);
            assert_eq!(g.player(A).unwrap().library.len(), 1);
        }
        10866 => {
            loyalty(&mut g, s, 2, vec![]);
            resolve(&mut g, true);
            let v = place(&mut g, &named("kor-firewalker", "Kor Firewalker"));
            spell(&mut g, &body("Artifact"), A, vec![]);
            resolve(&mut g, true);
            let q = pending(&mut g);
            aim(&mut g, q, v);
            assert_eq!(g.stack[0].targets, [O(v)]);
            resolve(&mut g, true);
            assert_eq!(g.damage_on(v), 3);
        }
        10867 | 10873 => {
            if c.id == 10867 {
                put(&mut g, &land(), LIB);
            } else {
                put(&mut g, &bolter(), LIB);
                mana(&mut g, "r");
            }
            loyalty(&mut g, s, 0, vec![]);
            resolve(&mut g, true);
            if c.id == 10867 {
                let x = g.exile[0];
                assert!(
                    !ironsmith::compute_legal_actions(&g, A)
                        .unwrap()
                        .contains(&LegalAction::PlayLand { land_id: x })
                );
                assert_eq!(g.player(B).unwrap().life, 18);
            } else {
                assert_eq!(g.stack.len(), 1);
                assert_eq!(g.player(A).unwrap().mana_pool.total(), 0);
                assert_eq!(g.player(B).unwrap().life, 20);
            }
        }
        _ => unreachable!(),
    }
}
fn spells(c: &Case) {
    let mut g = game();
    match c.id {
        10881 => {
            draw_pile(&mut g, A, 6);
            put(&mut g, &land(), HAND);
            apply(&mut g, Effect::discard(1));
            for _ in 0..2 {
                put(&mut g, &land(), HAND);
            }
            cast_subject(&mut g, c, &[]);
            resolve(&mut g, true);
            assert_eq!(g.player(A).unwrap().hand.len(), 3);
        }
        10884 | 10887 => {
            let x = creature(&mut g, "First", 1, 1);
            let y = creature(&mut g, "Last", 1, 1);
            put(&mut g, &land(), LIB);
            put(&mut g, &bolter(), LIB);
            spell(&mut g, &c.def, A, vec![O(x), O(y)]);
            g.stack[0].x_value = Some(2);
            struct Observe {
                seen: Vec<usize>,
                last: bool,
                phases: Vec<(usize, Vec<ObjectId>)>,
            }
            impl DecisionMaker for Observe {
                fn decide_options(
                    &mut self,
                    g: &GameState,
                    c: &SelectOptionsContext,
                ) -> Vec<usize> {
                    self.seen.push(g.player(A).unwrap().graveyard.len());
                    c.options
                        .iter()
                        .filter(|v| v.legal)
                        .map(|v| v.index)
                        .take(c.min.max(1))
                        .collect()
                }
                fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
                    c.can_accept
                }
                fn decide_order(
                    &mut self,
                    _: &GameState,
                    c: &ironsmith::decisions::context::OrderContext,
                ) -> Vec<ObjectId> {
                    let mut v: Vec<_> = c.items.iter().map(|o| o.0).collect();
                    if self.last {
                        v.reverse();
                    }
                    v
                }
                fn decide_objects(
                    &mut self,
                    g: &GameState,
                    c: &SelectObjectsContext,
                ) -> Vec<ObjectId> {
                    self.seen.push(g.player(A).unwrap().graveyard.len());
                    let mut v: Vec<_> = c
                        .candidates
                        .iter()
                        .filter(|o| o.legal)
                        .map(|o| o.id)
                        .collect();
                    if self.last {
                        v.reverse();
                    }
                    v.truncate(c.max.unwrap_or(v.len()));
                    if g.player(A).unwrap().graveyard.len() == 2 {
                        self.phases.push((g.player(A).unwrap().graveyard.len(), v.clone()));
                    }
                    v
                }
            }
            let mut outcomes = vec![];
            for last in [false, true] {
                let mut h = g.clone();
                let mut dm = Observe { last, seen: vec![], phases: vec![] };
                run_plan(&mut h, &mut dm);
                assert_eq!(h.player(A).unwrap().library.len(), 0);
                assert_eq!(h.counter_count(x, PLUS) + h.counter_count(y, PLUS), 1);
                outcomes.push(h.counter_count(x, PLUS));
                if c.id == 10887 {
                    let selected = &dm.phases;
                    assert_eq!(selected.len(), 1, "expected one phase choice after both discards, saw {:?}", dm.seen);
                    assert!(selected[0].1.contains(&x) && selected[0].1.contains(&y), "offered {selected:?}");
                    assert!(h.is_phased_out(x) && h.is_phased_out(y));
                    assert_eq!(dm.seen.last(), Some(&2));
                }
            }
            if c.id == 10884 {
                assert_ne!(outcomes[0], outcomes[1]);
            }
        }
        10897 => {
            place(&mut g, &named("platinum-angel", "Platinum Angel"));
            cast_subject(&mut g, c, &[]);
            resolve(&mut g, true);
            g.write_life_total(A, 1);
            let a = ironsmith::compute_legal_actions(&g, A)
                .unwrap()
                .into_iter()
                .find(|a| matches!(a, LegalAction::ActivateManaAbility { .. }))
                .unwrap();
            perform(&mut g, a.clone(), 0, false, &[]);
            assert_eq!(g.player(A).unwrap().life, 0);
            assert_eq!(g.player(A).unwrap().mana_pool.colorless, 1);
            assert!(
                !ironsmith::compute_legal_actions(&g, A)
                    .unwrap()
                    .contains(&a)
            );
        }
        10901 => {
            let x = creature(&mut g, "A", 1, 5);
            let y = g.create_object_from_definition(&body("B"), B, BF);
            for (p, t) in [(A, y), (B, x)] {
                spell(&mut g, &c.def, p, vec![O(t)]);
                resolve(&mut g, true);
            }
            struct Stop(usize, usize);
            impl DecisionMaker for Stop {
                fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
                    self.0 += 1;
                    assert!(self.0 <= 4);
                    self.0 < self.1 && c.can_accept
                }
            }
            for n in [2, 3] {
                let mut h = g.clone();
                h.push_to_stack(StackEntry::ability(
                    x,
                    A,
                    vec![Effect::deal_damage(1, ChooseSpec::SpecificPlayer(B))],
                ));
                let mut dm = Stop(0, n);
                run_plan(&mut h, &mut dm);
                assert_eq!(dm.0, n);
                assert_eq!(h.player(B).unwrap().life, 20);
                assert_eq!((h.damage_on(x), h.damage_on(y)), (0, 0));
            }
        }
        10976 => {
            let d = CardDefinitionBuilder::new(CardId::new(), "Both")
                .card_types(vec![CardType::Artifact])
                .mana_cost(ManaCost::from_symbols(vec![
                    ManaSymbol::White,
                    ManaSymbol::Blue,
                ]))
                .build();
            g.create_object_from_definition(&d, B, BF);
            g.create_object_from_definition(&land(), B, BF);
            spell(&mut g, &c.def, A, vec![P(B)]);
            resolve(&mut g, true);
            assert_eq!(g.player(B).unwrap().life, 18);
        }
        10978 | 10979 => {
            let observe = |name: &str, ty: CardType| {
                CardDefinitionBuilder::new(CardId::new(), name)
                    .card_types(vec![ty])
                    .power_toughness(PowerToughness::fixed(2, 2))
                    .with_trigger(
                        ironsmith::triggers::Trigger::leaves_battlefield(ObjectFilter::permanent()),
                        vec![Effect::gain_life(1)],
                    )
                    .build()
            };
            let a = place(&mut g, &observe("Artifact", CardType::Artifact));
            let b = place(&mut g, &observe("Creature", CardType::Creature));
            for _ in 0..3 {
                put(&mut g, &body("Replacement"), LIB);
            }
            let src = spell(&mut g, &c.def, A, vec![O(a), O(b)]);
            let req = ironsmith::game_loop::extract_target_requirements_from_program_with_modes(
                &g,
                c.def.spell_effect.as_ref().unwrap(),
                A,
                Some(src),
                None,
            );
            g.stack[0].target_assignments =
                ironsmith::game_loop::build_target_assignments(&req, &[O(a), O(b)], 0).unwrap();
            if c.id == 10979 {
                resolve(&mut g, true);
                let q = pending(&mut g);
                assert_eq!(
                    q.entries
                        .iter()
                        .filter(|e| e.source == a || e.source == b)
                        .count(),
                    4,
                    "each departing permanent sees both exits"
                );
            } else {
                struct Reveal(Vec<usize>);
                impl DecisionMaker for Reveal {
                    fn view_cards(
                        &mut self,
                        g: &GameState,
                        _: PlayerId,
                        _: &[ObjectId],
                        c: &ironsmith::decisions::context::ViewCardsContext,
                    ) {
                        if c.public {
                            self.0.push(g.battlefield.len());
                        }
                    }
                }
                let mut dm = Reveal(vec![]);
                run_plan(&mut g, &mut dm);
                // Public views are reported separately to each player.
                dm.0.dedup();
                assert_eq!(
                    dm.0,
                    vec![0, 1],
                    "first replacement enters before second reveal"
                );
            }
            assert_eq!(g.exile.len(), 2);
            assert!(!g.battlefield.contains(&a) && !g.battlefield.contains(&b));
            assert_eq!(g.battlefield.len(), 2);
            assert_eq!(g.player(A).unwrap().library.len(), 1);
        }
        11325 | 11327 => {
            place(&mut g, &named("anointed-procession", "Anointed Procession"));
            let x = spell(&mut g, &body("Original"), A, vec![]);
            spell(&mut g, &c.def, A, vec![O(x)]);
            g.stack[1].chosen_modes = Some(vec![1]);
            resolve(&mut g, true);
            assert_eq!(g.stack.len(), 2);
            resolve(&mut g, true);
            assert_eq!(tokens(&g).len(), 1);
            let t = tokens(&g)[0];
            assert!(g.current_has_static_ability_id(t, K::Haste));
            resolve(&mut g, true);
            let q = step(&mut g, Phase::Ending, Some(Step::End));
            stack(&mut g, q);
            resolve(&mut g, true);
            assert!(!g.battlefield.contains(&t));
        }
        _ => unreachable!(),
    }
}
fn multi() -> GameState {
    let mut g = GameState::new(vec!["A".into(), "B".into(), "C".into()], 20);
    g.turn.active_player = A;
    g.turn.turn_number = 2;
    g.turn.priority_player = Some(A);
    g.turn.phase = Phase::FirstMain;
    g.turn.step = None;
    g
}
const C: PlayerId = PlayerId(2);
fn combat(c: &Case) {
    let mut g = if c.id == 11257 { multi() } else { game() };
    let s = place(&mut g, &c.def);
    match c.id {
        10925 => {
            let x = put(&mut g, &boon("Play", 0), LIB);
            let k = g.object(x).unwrap().stable_id;
            g.force_next_die_roll(3);
            let q = attack(&mut g, s, A);
            stack(&mut g, q);
            resolve(&mut g, true);
            let ex = g.find_object_by_stable_id(k).unwrap();
            assert!(g.exile.contains(&ex) && can(&mut g, ex, A));
            later(&mut g);
            assert!(g.exile.contains(&ex) && !can(&mut g, ex, A));
        }
        10945 => {
            for high in [false, true] {
                let mut h = g.clone();
                h.force_next_die_roll(if high { 20 } else { 1 });
                h.force_next_die_roll(10);
                let q = step(&mut h, Phase::Combat, Some(Step::BeginCombat));
                stack(&mut h, q);
                resolve(&mut h, true);
                h.turn.step = Some(Step::DeclareAttackers);
                let ds = [ironsmith::AttackerDeclaration {
                    creature: s,
                    target: ironsmith::AttackTarget::Player(B),
                }];
                assert_eq!(
                    ironsmith::apply_attacker_declarations(
                        &mut h,
                        &mut Default::default(),
                        &mut TriggerQueue::new(),
                        &ds
                    )
                    .is_ok(),
                    high
                );
            }
        }
        11134 => {
            let q = attack(&mut g, s, A);
            stack(&mut g, q);
            run_plan(&mut g, &mut Plan::default());
            let x = put(&mut g, &bolter(), HAND);
            assert!(!can(&mut g, x, A));
            mana(&mut g, "r");
            assert!(can(&mut g, x, A));
        }
        11183 => {
            let q = attack(&mut g, s, A);
            stack(&mut g, q);
            resolve(&mut g, true);
            assert!(g.current_has_static_ability_id(s, K::FirstStrike));
        }
        11257 => {
            let q = attack(&mut g, s, A);
            stack(&mut g, q);
            assert_eq!(g.stack.len(), 1);
            assert!(g.stack[0].is_ability);
            resolve(&mut g, true);
            assert_eq!(tokens(&g).len(), 1);
            let t = tokens(&g)[0];
            assert!(g.is_tapped(t));
            assert_eq!(
                ironsmith::combat_state::get_attack_target(g.combat.as_ref().unwrap(), t),
                Some(&ironsmith::AttackTarget::Player(C))
            );
            let q = step(&mut g, Phase::Combat, Some(Step::EndCombat));
            stack(&mut g, q);
            resolve(&mut g, true);
            assert!(!g.battlefield.contains(&t));
        }
        11301 => {
            g.move_object_by_effect(s, GY).unwrap();
            let x = g.create_object_from_definition(&body("Attacker"), B, BF);
            let y = creature(&mut g, "Blocker", 1, 3);
            g.turn.active_player = B;
            attack(&mut g, x, B);
            g.turn.step = Some(Step::DeclareBlockers);
            let mut co = g.combat.take().unwrap();
            ironsmith::combat_state::declare_blockers(&g, &mut co, vec![(y, x)]).unwrap();
            assert!(ironsmith::combat_state::is_blocked(&co, x));
            g.combat = Some(co);
            mana(&mut g, "1g");
            cast(&mut g, A, &c.def, 1, false, &[O(x)]);
            resolve(&mut g, true);
            assert_eq!(g.damage_on(x), 1);
        }
        11312 => {
            let saga = place(&mut g, &named("the-eldest-reborn", "The Eldest Reborn"));
            let x = place(&mut g, &typed(Subtype::Bard));
            let q = attack(&mut g, x, A);
            aim(&mut g, q, saga);
            let q = pass(&mut g, true);
            stack(&mut g, q);
            assert_eq!(g.counter_count(saga, CounterType::Lore), 1);
            assert_eq!(g.stack.len(), 1);
            assert_eq!(g.stack[0].object_id, saga);
        }
        _ => unreachable!(),
    }
}
fn triggers(c: &Case) {
    let mut g = game();
    match c.id {
        10934 => {
            for n in 1..=16 {
                let mut h = multi();
                h.set_random_seed(n);
                let a = h.create_object_from_definition(&body("Safe"), B, BF);
                modify(
                    &mut h,
                    a,
                    Modification::AddAbility(StaticAbility::indestructible()),
                );
                let b = h.create_object_from_definition(&body("Unsafe"), C, BF);
                enter(&mut h, &c.def);
                resolve(&mut h, true);
                assert!(h.battlefield.contains(&a));
                assert!(!h.battlefield.contains(&b));
            }
        }
        11010 => {
            g = multi();
            let s = place(&mut g, &c.def);
            g.turn.active_player = B;
            assert!(g.leave_game(B).unwrap());
            let q = step(&mut g, Phase::Ending, Some(Step::End));
            stack(&mut g, q);
            resolve(&mut g, true);
            assert_eq!(g.counter_count(s, CounterType::Named("fury".into())), 1);
            assert_eq!(g.player(C).unwrap().life, 20);
        }
        11017 => {
            place(&mut g, &c.def);
            let x = spell(&mut g, &body("Arrival"), B, vec![]);
            let k = g.object(x).unwrap().stable_id;
            resolve(&mut g, true);
            drain(&mut g);
            let v = g.find_object_by_stable_id(k).unwrap();
            for tapped in [false, true] {
                let mut h = g.clone();
                if tapped {
                    h.tap(v);
                }
                resolve(&mut h, true);
                assert!(h.is_tapped(v));
                assert_eq!(tokens(&h).len(), usize::from(tapped));
            }
        }
        11019 => {
            let s = place(&mut g, &c.def);
            let k = CounterType::Named("collection".into());
            g.add_counters(s, k.clone(), 2).unwrap();
            draw_pile(&mut g, A, 3);
            mana(&mut g, "1");
            cast(&mut g, A, &boon("Trigger", 0), 0, false, &[]);
            for other in [false, true] {
                let mut h = g.clone();
                if other {
                    h.set_current_controller(s, B).unwrap();
                }
                resolve(&mut h, true);
                assert_eq!(h.battlefield.contains(&s), other);
                assert_eq!(h.player(A).unwrap().hand.len(), usize::from(!other));
            }
        }
        11024 => {
            place(&mut g, &c.def);
            let mut public = Vec::new();
            for n in 0..3 {
                let name = format!("Return {n}");
                let id = put(&mut g, &boon(&name, n), GY);
                public.push((id, name));
            }
            let q = step(&mut g, Phase::Beginning, Some(Step::Upkeep));
            stack(&mut g, q);
            #[derive(Default)]
            struct Watch(Vec<(PlayerId, ObjectId)>);
            impl DecisionMaker for Watch {
                fn view_cards(
                    &mut self, g: &GameState, viewer: PlayerId, ids: &[ObjectId],
                    c: &ironsmith::decisions::context::ViewCardsContext,
                ) {
                    if c.public {
                        for &id in ids {
                            assert!(g.player(A).unwrap().graveyard.contains(&id));
                            self.0.push((viewer, id));
                        }
                    }
                }
            }
            let mut watch = Watch::default();
            run_plan(&mut g, &mut watch);
            let player = g.player(A).unwrap();
            assert_eq!(player.hand.len(), 1);
            assert_eq!(player.graveyard.len(), 2);
            // A public graveyard departure discloses the chosen card. It
            // does not need to produce a second reveal after entering hand.
            let missing: Vec<_> = public.iter()
                .filter(|(id, _)| !player.graveyard.contains(id))
                .collect();
            assert_eq!(missing.len(), 1);
            let (id, name) = missing[0];
            assert_eq!(g.current_name(player.hand[0]).as_ref(), Some(name));
            assert_eq!(watch.0.len(), 2);
            for viewer in [A, B] {
                assert!(watch.0.contains(&(viewer, *id)), "missing public choice for {viewer:?}");
            }
        }
        11038 => {
            let x = creature(&mut g, "Owned", 1, 1);
            g.set_current_controller(x, B).unwrap();
            spell(&mut g, &c.def, A, vec![]);
            resolve(&mut g, true);
            let mut q = pending(&mut g);
            put_triggers_on_stack_with_dm(
                &mut g,
                &mut q,
                &mut Plan {
                    id: Some(x),
                    last: true,
                    ..Default::default()
                },
            )
            .unwrap();
            assert_eq!(g.stack[0].targets, vec![O(x)]);
            resolve(&mut g, true);
            find(&g, EX, "Owned");
        }
        11066 | 11068 => {
            let s = place(&mut g, &c.def);
            let d = body("Food");
            if c.id == 11066 {
                for (route, n) in [("swamp", "Swamp"), ("forest", "Forest")] {
                    let l = place(&mut g, &named(route, n));
                    g.tap(l);
                }
                put(&mut g, &d, HAND);
                draw_pile(&mut g, A, 1);
                g.turn.phase = Phase::Beginning;
                g.turn.step = Some(Step::Untap);
                ironsmith::turn::execute_untap_step(&mut g);
                assert!(g.battlefield.iter().all(|&x| !g.is_tapped(x)));
            } else {
                put(&mut g, &d, GY);
            }
            let q = step(&mut g, Phase::Beginning, Some(Step::Upkeep));
            stack(&mut g, q);
            if c.id == 11066 {
                assert_eq!(g.player(A).unwrap().hand.len(), 1);
                activate(&mut g, s);
                resolve(&mut g, true);
                assert_eq!(g.player(A).unwrap().library.len(), 1);
            }
            resolve(&mut g, false);
            find(&g, EX, "Food");
            assert_eq!(g.counter_count(s, PLUS), if c.id == 11066 { 2 } else { 1 });
        }
        11070 => {
            for d in &c.faces {
                g.register_linked_face_definition(d);
            }
            let s = enter(&mut g, &c.faces[0]);
            // The flag tracks designations. The unlock action also grants
            // the second half's abilities via the fused characteristics.
            g.object_mut(s).unwrap().apply_fused_split_spell_overlay(&c.faces[1]);
            g.mark_room_fully_unlocked(s);
            assert_eq!(
                ironsmith::special_actions::unlocked_room_doors(&g, s).len(),
                2
            );
            g.refresh_continuous_state().unwrap();
            let d = CardDefinitionBuilder::new(CardId::new(), "Payment")
                .card_types(vec![CardType::Instant])
                .mana_cost(ManaCost::from_generic(5))
                .additional_cost(ironsmith::TotalCost::from_cost(
                    ironsmith::costs::Cost::life(2),
                ))
                .kicker(ironsmith::TotalCost::from_cost(
                    ironsmith::costs::Cost::life(1),
                ))
                .with_spell_effect(vec![Effect::gain_life(1)])
                .build();
            put(&mut g, &d, LIB);
            let q = step(&mut g, Phase::Beginning, Some(Step::Upkeep));
            stack(&mut g, q);
            resolve(&mut g, true);
            let x = find(&g, EX, "Payment");
            let a = ironsmith::compute_legal_actions(&g, A)
                .unwrap()
                .into_iter()
                .find(|a| matches!(a,LegalAction::CastSpell{spell_id,..}if *spell_id==x))
                .unwrap();
            perform(&mut g, a, 0, true, &[]);
            assert!(g.stack[0].optional_costs_paid.was_kicked());
            assert_eq!(g.player(A).unwrap().life, 17);
        }
        _ => unreachable!(),
    }
}
fn abilities(c: &Case) {
    let mut g = game();
    let s = place(&mut g, &c.def);
    match c.id {
        11015 => {
            let x = creature(&mut g, "Host", 2, 5);
            mana(&mut g, "2");
            let a = ready(&mut g, s).unwrap();
            perform(&mut g, a, 0, false, &[O(x)]);
            resolve(&mut g, true);
            assert_eq!(g.current_toughness(x), Some(1));
            assert!(g.current_has_static_ability_id(x, K::Flying));
            later(&mut g);
            assert_eq!(g.current_toughness(x), Some(5));
            assert!(!g.current_has_static_ability_id(x, K::Flying));
        }
        11036 => {
            put(&mut g, &named("kitchen-finks", "Kitchen Finks"), LIB);
            activate(&mut g, s);
            resolve(&mut g, true);
            let m = &g.player(A).unwrap().mana_pool;
            assert_eq!(m.total(), 2);
            assert_eq!(m.green + m.white, 2);
        }
        11218 => {
            let l = place(&mut g, &land());
            activate(&mut g, s);
            assert!(!g.is_tapped(l));
            resolve(&mut g, true);
            assert!(g.is_tapped(l));
            assert_eq!(g.current_power(s), Some(3));
        }
        11224 => {
            mana(&mut g, "4");
            activate(&mut g, s);
            resolve(&mut g, true);
            assert_eq!(g.current_power(s), Some(2));
            assert!(g.current_has_static_ability_id(s, K::Flying));
            action(&mut g, s, 0, false);
            resolve(&mut g, true);
            assert_eq!(g.current_power(s), Some(3));
            assert_eq!(g.current_toughness(s), Some(2));
            assert!(!g.current_has_static_ability_id(s, K::Flying));
        }
        11227 => {
            mana(&mut g, "7");
            action(&mut g, s, 3, false);
            resolve(&mut g, true);
            modify(
                &mut g,
                s,
                Modification::ModifyPowerToughness {
                    power: -1,
                    toughness: -1,
                },
            );
            assert_eq!(g.current_power(s), Some(2));
            apply(
                &mut g,
                Effect::deal_damage(1, ChooseSpec::SpecificObject(s)),
            );
            action(&mut g, s, 4, false);
            resolve(&mut g, true);
            assert_eq!(g.current_power(s), Some(3));
            assert_eq!(g.current_toughness(s), Some(3));
            assert_eq!(g.damage_on(s), 1);
        }
        _ => unreachable!(),
    }
}
fn hatchling(c: &Case) {
    let mut g = game();
    let s = place(&mut g, &c.def);
    g.turn.active_player = B;
    g.turn.phase = Phase::Combat;
    g.turn.step = Some(Step::BeginCombat);
    let d = typed(Subtype::Dinosaur);
    let x = put(&mut g, &d, HAND);
    mana(&mut g, "1");
    assert!(!can(&mut g, x, A));
    g.move_object_by_effect(s, GY).unwrap();
    drain(&mut g);
    resolve(&mut g, true);
    assert!(can(&mut g, x, A));
    let y = put(&mut g, &body("Dinosaur admirer"), HAND);
    assert!(!can(&mut g, y, A));
    let enemy = g.create_object_from_definition(&body("Enemy"), B, BF);
    let a = ironsmith::compute_legal_actions(&g, A)
        .unwrap()
        .into_iter()
        .find(|a| matches!(a,LegalAction::CastSpell{spell_id,..} if *spell_id==x))
        .unwrap();
    perform(&mut g, a, 0, false, &[]);
    assert_eq!(g.player(A).unwrap().mana_pool.total(), 0);
    while g.stack.len() > 1 {
        resolve(&mut g, true);
    }
    let q = pass(&mut g, true);
    aim(&mut g, q, enemy);
    let src = find(&g, BF, "Typed");
    assert_eq!(g.stack[0].targets, [O(enemy)]);
    if c.id == 11154 {
        for removed in [None, Some(src), Some(enemy)] {
            let mut h = g.clone();
            if let Some(v) = removed {
                h.move_object_by_effect(v, GY).unwrap();
            }
            resolve(&mut h, true);
            for v in [src, enemy] {
                if removed != Some(v) {
                    assert_eq!(h.damage_on(v), if removed.is_none() { 2 } else { 0 });
                }
            }
        }
    } else {
        resolve(&mut g, false);
        let second = put(&mut g, &d, HAND);
        assert!(!can(&mut g, second, A));
        mana(&mut g, "1");
        assert!(can(&mut g, second, A));
    }
}
fn chorus(c: &Case) {
    let mut g = game();
    if c.id == 11338 {
        fund(&mut g, A, &c.def);
        mana(&mut g, "4");
        let id = put(&mut g, &c.def, HAND);
        let a = ironsmith::compute_legal_actions(&g, A)
            .unwrap()
            .into_iter()
            .find(|a| matches!(a,LegalAction::CastSpell{spell_id,..}if *spell_id==id))
            .unwrap();
        super::myriad::act(&mut g, A, a, &mut Plan::default()).unwrap();
        resolve(&mut g, true);
        let x = find(&g, BF, &c.name);
        assert_eq!(g.counter_count(x, PLUS), 0);
        assert_eq!(g.player(A).unwrap().mana_pool.total(), 4);
        return;
    }
    place(&mut g, &c.def);
    let d = CardDefinitionBuilder::new(CardId::new(), "Convoke")
        .card_types(vec![CardType::Creature])
        .power_toughness(PowerToughness::fixed(1, 1))
        .mana_cost(ManaCost::from_generic(1))
        .convoke()
        .build();
    if c.id == 11336 {
        let id = put(&mut g, &d, GY);
        mana(&mut g, "4");
        apply(
            &mut g,
            Effect::return_from_graveyard_to_battlefield(ChooseSpec::SpecificObject(id), false),
        );
        let v = find(&g, BF, "Convoke");
        assert_eq!(g.counter_count(v, PLUS), 0);
        assert_eq!(g.player(A).unwrap().mana_pool.total(), 4);
    } else {
        for _ in 0..4 {
            creature(&mut g, "Helper", 1, 1);
        }
        let x = put(&mut g, &d, HAND);
        let a = ironsmith::compute_legal_actions(&g, A)
            .unwrap()
            .into_iter()
            .find(|a| matches!(a,LegalAction::CastSpell{spell_id,..}if *spell_id==x))
            .unwrap();
        struct Convoke;
        impl DecisionMaker for Convoke {
            fn decide_number(&mut self, _: &GameState, c: &NumberContext) -> u32 {
                2u32.clamp(c.min, c.max)
            }
            fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
                c.can_accept
            }
            fn decide_objects(&mut self, _: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
                c.candidates
                    .iter()
                    .filter(|v| v.legal)
                    .take(c.max.unwrap_or(3).min(3))
                    .map(|v| v.id)
                    .collect()
            }
            fn decide_options(&mut self, _: &GameState, c: &SelectOptionsContext) -> Vec<usize> {
                c.options
                    .iter()
                    .filter(|v| v.legal)
                    .take(c.min.max(1))
                    .map(|v| v.index)
                    .collect()
            }
        }
        super::myriad::act(&mut g, A, a, &mut Convoke).unwrap();
        let tapped = g.battlefield.iter().filter(|&&x| g.is_tapped(x)).count();
        assert!(tapped > 1);
        resolve(&mut g, true);
        let v = find(&g, BF, "Convoke");
        assert_eq!(g.counter_count(v, PLUS) as usize, tapped - 1);
    }
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "chandra" => chandra(c),
        "spell" => spells(c),
        "combat" => combat(c),
        "trigger" => triggers(c),
        "ability" => abilities(c),
        "hatchling" => hatchling(c),
        "chorus" => chorus(c),
        _ => unreachable!(),
    }
}
