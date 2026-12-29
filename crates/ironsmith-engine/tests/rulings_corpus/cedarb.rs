//! By Invitation Only through Captain Lannery Storm.
use super::*;
use ironsmith::{
    ChooseSpec, DecisionMaker, Effect, LegalAction, ManaCost, ManaSymbol, ObjectKind,
    PriorityLoopState, PriorityResponse, StackEntry, Step, Subtype, Target, TriggerEvent,
    TriggerQueue, check_triggers,
    decision::{GameProgress, SelectFirstDecisionMaker as First},
    decisions::context::{BooleanContext, DecisionContext, SelectOptionsContext, TargetsContext},
    events::{BeginningOfUpkeepEvent, DamageEvent, DamageTarget, EventCause},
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
        let response = if !targets.is_empty() && matches!(&ctx, DecisionContext::Targets(_)) {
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
fn upkeep(g: &mut GameState, src: ObjectId) {
    g.turn.phase = Phase::Beginning;
    g.turn.step = Some(Step::Upkeep);
    event(
        g,
        src,
        TriggerEvent::new_with_provenance(BeginningOfUpkeepEvent::new(A), Default::default()),
    );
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
fn cancel(g: &mut GameState, id: ObjectId) {
    let src = g.new_object_id();
    g.push_to_stack(StackEntry::ability(
        src,
        B,
        vec![Effect::counter(ChooseSpec::SpecificObject(id))],
    ));
    resolve(g, false);
    assert!(!g.stack.iter().any(|e| e.object_id == id && !e.is_ability));
}
use ironsmith::{
    AbilityKind, Color, ColorSet, ObjectFilter, StaticAbility,
    decisions::context::{NumberContext, SelectObjectsContext},
};
#[derive(Default)]
struct Pick {
    choices: Vec<ObjectId>,
    walker: bool,
    n: u32,
    selections: usize,
}
impl DecisionMaker for Pick {
    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        c.can_accept
    }
    fn decide_number(&mut self, _: &GameState, c: &NumberContext) -> u32 {
        assert!(self.n >= c.min && self.n <= c.max);
        self.n
    }
    fn decide_options(&mut self, g: &GameState, c: &SelectOptionsContext) -> Vec<usize> {
        if self.walker
            && let Some(o) = c
                .options
                .iter()
                .find(|o| o.legal && o.description.contains("Witness"))
        {
            self.walker = false;
            return vec![o.index];
        }
        First.decide_options(g, c)
    }
    fn decide_objects(&mut self, g: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
        if let Some(&id) = self.choices.first()
            && c.candidates.iter().any(|o| o.legal && o.id == id)
        {
            self.choices.remove(0);
            return vec![id];
        }
        Decide(true).decide_objects(g, c)
    }
    fn decide_targets(&mut self, g: &GameState, c: &TargetsContext) -> Vec<Target> {
        if self.selections > 0 {
            let ts: Vec<_> = self.choices.iter().map(|id| O(*id)).collect();
            for t in &ts {
                assert!(c.requirements.iter().any(|r| r.legal_targets.contains(t)));
            }
            return ts;
        }
        First.decide_targets(g, c)
    }
}
fn custom(g: &mut GameState, d: &mut Pick) {
    resolve_stack_entry_with(g, d).unwrap().expect_complete();
}
fn apply(g: &mut GameState, e: Effect) {
    let src = g.new_object_id();
    g.push_to_stack(StackEntry::ability(src, A, vec![e]));
    resolve(g, true);
}
fn named_land(n: &str) -> CardDefinition {
    CardDefinitionBuilder::new(CardId::new(), n)
        .card_types(vec![CardType::Land])
        .supertypes(vec![ironsmith::Supertype::Basic])
        .build()
}
fn spells(c: &Case) {
    let mut g = game();
    match c.id {
        9178 => {
            for _ in 0..14 {
                creature(&mut g, "Member", 1, 1);
            }
            spell(&mut g, &c.def, A, vec![]);
            for n in [0, 13] {
                let mut h = g.clone();
                custom(
                    &mut h,
                    &mut Pick {
                        n,
                        ..Default::default()
                    },
                );
                assert_eq!(h.battlefield.len(), 14 - n as usize);
            }
        }
        9185 => {
            for _ in 0..7 {
                put(&mut g, &land(), GY);
            }
            let t = put(&mut g, &body("Target"), GY);
            let x = cast_subject(&mut g, c, &[O(t)]);
            assert_eq!(g.stack.len(), 2);
            assert!(g.stack[1].is_ability);
            for counter in [false, true] {
                let mut h = g.clone();
                if counter {
                    cancel(&mut h, x);
                }
                resolve(&mut h, false);
                assert_eq!(h.stack.len(), if counter { 2 } else { 3 });
                assert_eq!(
                    h.stack
                        .iter()
                        .filter(|e| h.object(e.object_id).unwrap().kind == ObjectKind::SpellCopy)
                        .count(),
                    2
                );
            }
        }
        9213 => {
            let v = creature(&mut g, "Original", 2, 2);
            let a = place(&mut g, &body("Exile"));
            let id = spell(&mut g, &c.def, A, vec![O(v), O(a), P(A)]);
            let modes = [0, 1, 2];
            let req = ironsmith::game_loop::extract_target_requirements_from_program_with_modes(
                &g,
                c.def.spell_effect.as_ref().unwrap(),
                A,
                Some(id),
                Some(&modes),
            );
            g.stack[0].target_assignments =
                ironsmith::game_loop::build_target_assignments(&req, &g.stack[0].targets, 0)
                    .unwrap();
            g.stack[0].chosen_modes = Some(modes.to_vec());
            resolve(&mut g, true);
            let t = tokens(&g);
            assert_eq!(t.len(), 1);
            for x in [v, t[0]] {
                assert_eq!(g.current_power(x), Some(3));
                assert!(g.current_has_static_ability_id(x, K::FirstStrike));
            }
        }
        9356 => {
            let victim = g.create_object_from_definition(&body("Victim"), B, BF);
            let d = boon("Earlier", 3);
            mana(&mut g, "3");
            let x = cast(&mut g, A, &d, 0, false, &[]);
            apply(&mut g, Effect::copy_spell(ChooseSpec::SpecificObject(x)));
            assert_eq!(g.stack.len(), 2);
            resolve(&mut g, false);
            cancel(&mut g, x);
            for n in [1, 2] {
                put(&mut g, &boon("Cascade", n), LIB);
            }
            cast_subject(&mut g, c, &[]);
            assert_eq!(g.stack.len(), 3);
            for _ in 0..2 {
                resolve(&mut g, true);
                assert!(!g.stack.last().unwrap().is_ability);
                resolve(&mut g, true);
            }
            resolve(&mut g, true);
            assert_eq!(g.damage_on(victim), 6);
        }
        9366 | 9367 => {
            let x = g.create_object_from_definition(&body("Borrowed"), B, BF);
            let own = (c.id == 9366).then(|| creature(&mut g, "Own", 2, 2));
            cast_subject(&mut g, c, &[P(B)]);
            resolve(&mut g, true);
            assert_eq!(g.current_controller(x), Some(A));
            apply(&mut g, Effect::sacrifice(ObjectFilter::creature(), 1));
            assert!(g.battlefield.contains(&x));
            if let Some(v) = own {
                assert!(!g.battlefield.contains(&v));
            }
        }
        9378..=9380 => {
            let outsider = creature(&mut g, "Outsider", 2, 2);
            let count = match c.id {
                9378 => 0,
                9379 => 2,
                _ => 1,
            };
            let ts = ["One", "Two"]
                .iter()
                .take(count)
                .map(|n| O(put(&mut g, &body(n), GY)))
                .collect();
            spell(&mut g, &c.def, A, ts);
            resolve(&mut g, true);
            assert_eq!(g.battlefield.len(), count + 1);
            for k in [CounterType::Deathtouch, CounterType::Menace] {
                assert_eq!(g.counter_count(outsider, k), 0);
                assert_eq!(
                    g.battlefield
                        .iter()
                        .map(|&x| g.counter_count(x, k))
                        .sum::<u32>(),
                    u32::from(count > 0)
                );
            }
        }
        9389 => {
            cast_subject(&mut g, c, &[]);
            resolve(&mut g, true);
            find(&g, EX, &c.name);
            let t = tokens(&g)[0];
            assert!(g.current_has_subtype(t, Subtype::Horror));
            hit(&mut g, t, t, DamageTarget::Player(B));
            assert_eq!(g.stack.len(), 1);
        }
        9444 => {
            let x = creature(&mut g, "Returned", 1, 1);
            g.create_object_from_definition(&land(), B, LIB);
            cast_subject(&mut g, c, &[O(x)]);
            g.set_current_controller(x, B).unwrap();
            resolve(&mut g, true);
            assert_eq!(g.player(A).unwrap().hand.len(), 1);
            assert_eq!(g.player(B).unwrap().hand.len(), 1);
            find(&g, HAND, "Returned");
        }
        9607 => {
            let x = creature(&mut g, "Small", 1, 1);
            let y = creature(&mut g, "Large", 3, 3);
            mana(&mut g, "2bg");
            let id = put(&mut g, &c.def, HAND);
            let a = ironsmith::compute_legal_actions(&g, A)
                .unwrap()
                .into_iter()
                .find(|a| matches!(a,LegalAction::CastSpell{spell_id,..}if *spell_id==id))
                .unwrap();
            let mut q = TriggerQueue::new();
            let mut s = PriorityLoopState::new(g.players_in_game());
            let out = answer(
                &mut g,
                &mut q,
                &mut s,
                &PriorityResponse::PriorityAction(a),
                &mut First,
            )
            .unwrap();
            let mut out = out;
            for _ in 0..8 {
                if matches!(
                    out,
                    GameProgress::NeedsDecisionCtx(DecisionContext::Targets(_))
                ) {
                    break;
                }
                let GameProgress::NeedsDecisionCtx(ctx) = out else {
                    panic!("no target selection before casting completed")
                };
                assert_eq!(g.player(A).unwrap().mana_pool.total(), 4);
                out = auto(&mut g, &mut q, &mut s, &ctx, &mut First).unwrap();
            }
            let GameProgress::NeedsDecisionCtx(DecisionContext::Targets(tc)) = out else {
                panic!("targets before payment")
            };
            assert_eq!(tc.requirements.len(), 2);
            for t in [O(x), O(y)] {
                assert!(tc.requirements[0].legal_targets.contains(&t));
            }
            assert_eq!(g.player(A).unwrap().mana_pool.total(), 4);
        }
        9608 => {
            let x = creature(&mut g, "First", 1, 1);
            let y = creature(&mut g, "Second", 1, 1);
            cast_subject(&mut g, c, &[O(x), O(y)]);
            assert_eq!(g.stack[0].targets, vec![O(x), O(y)]);
            for (exile, keep) in [(x, y), (y, x)] {
                let mut h = g.clone();
                custom(
                    &mut h,
                    &mut Pick {
                        choices: vec![exile],
                        ..Default::default()
                    },
                );
                assert_eq!(h.counter_count(keep, PLUS), 2);
                assert!(!h.battlefield.contains(&exile));
                assert_eq!(h.objects_in_zone(EX).len(), 1);
            }
        }
        _ => unreachable!(),
    }
}
fn attach(g: &mut GameState, a: ObjectId, v: ObjectId) {
    assert!(g.attach_object_to_target(a, AttachmentTarget::Object(v)));
    g.refresh_continuous_state().unwrap();
}
fn colored(name: &str, colors: Vec<ManaSymbol>) -> CardDefinition {
    CardDefinitionBuilder::new(CardId::new(), name)
        .card_types(vec![CardType::Creature])
        .power_toughness(PowerToughness::fixed(2, 2))
        .mana_cost(ManaCost::from_symbols(colors))
        .build()
}
fn continuous(c: &Case) {
    let mut g = game();
    let s = place(&mut g, &c.def);
    match c.id {
        9195 => {
            for yes in [false, true] {
                let mut h = g.clone();
                let v = place(
                    &mut h,
                    &colored(
                        "Colored",
                        vec![if yes {
                            ManaSymbol::Green
                        } else {
                            ManaSymbol::Red
                        }],
                    ),
                );
                let l = place(
                    &mut h,
                    &named("simic-growth-chamber", "Simic Growth Chamber"),
                );
                attach(&mut h, s, l);
                action(&mut h, l, 0, true);
                assert_eq!(h.player(A).unwrap().mana_pool.total(), 2);
                resolve(&mut h, true);
                assert_eq!(h.counter_count(v, PLUS), 1);
                assert_eq!(tokens(&h).len(), usize::from(yes));
            }
        }
        9243 => {
            let d = named("holy-strength", "Holy Strength");
            let aura = put(&mut g, &d, HAND);
            fund(&mut g, A, &d);
            assert!(!can(&mut g, aura, A));
            enter(&mut g, &named("glorious-anthem", "Glorious Anthem"));
            resolve(&mut g, true);
            assert!(g.current_is_creature(s));
            assert!(can(&mut g, aura, A));
        }
        9263 | 9514 => {
            for test in [false, true] {
                let mut h = g.clone();
                let x = if c.id == 9263 {
                    h.write_life_total(A, if test { 30 } else { 28 });
                    let v = creature(&mut h, "Equipped", 2, 2);
                    attach(&mut h, s, v);
                    v
                } else {
                    s
                };
                let mut d = body("Blocker");
                if c.id == 9514 && test {
                    d.card.card_types.push(CardType::Land);
                    d.card.subtypes.push(Subtype::Desert);
                }
                let y = h.create_object_from_definition(&d, B, BF);
                attack(&mut h, x, A);
                let mut cs = h.combat.clone().unwrap();
                cs.blockers.insert(x, vec![y]);
                h.combat = Some(cs.clone());
                h.turn.step = Some(Step::CombatDamage);
                ironsmith::game_loop::execute_combat_damage_step(&mut h, &cs, false);
                assert_eq!(h.damage_on(x), if test { 0 } else { 2 });
                if c.id == 9263 {
                    assert!(h.player(A).unwrap().life >= 30);
                    assert!(h.current_has_static_ability_id(x, K::Indestructible));
                    ironsmith::game_loop::check_and_apply_sbas(&mut h, &mut TriggerQueue::new())
                        .unwrap();
                    assert!(h.battlefield.contains(&x));
                }
            }
        }
        9269 => {
            let walk = StaticAbility::landwalk(Subtype::Island);
            let protection =
                StaticAbility::protection(ironsmith::ability::ProtectionFrom::Color(ColorSet::RED));
            assert!(!g.object_has_ability(s, &walk));
            put(&mut g, &named("river-boa", "River Boa"), GY);
            g.create_object_from_definition(&named("kor-firewalker", "Kor Firewalker"), B, GY);
            g.refresh_continuous_state().unwrap();
            assert!(g.object_has_ability(s, &walk));
            assert!(g.object_has_ability(s, &protection));
        }
        9439..=9442 => {
            use ManaSymbol::*;
            let d = colored("White", vec![White]);
            let a = place(&mut g, &d);
            let b = g.create_object_from_definition(&d, B, BF);
            g.set_chosen_color(s, Color::White);
            g.set_chosen_player(s, B);
            g.refresh_continuous_state().unwrap();
            for x in [a, b] {
                assert_eq!(g.current_power(x), Some(3));
            }
            if c.id == 9441 {
                g.set_current_controller(s, B).unwrap();
                assert_eq!(g.current_power(a), Some(3));
            }
            let multi = g.create_object_from_definition(&colored("Both", vec![White, Blue]), B, BF);
            g.refresh_continuous_state().unwrap();
            assert_eq!(g.current_power(a), Some(3));
            g.create_object_from_definition(&colored("Blue", vec![Blue]), B, BF);
            // After control changes the white enchantment itself contributes to B's tally.
            if c.id == 9441 && g.current_colors(s) == Some(ColorSet::WHITE) {
                g.create_object_from_definition(&colored("Second Blue", vec![Blue]), B, BF);
            }
            g.refresh_continuous_state().unwrap();
            assert_eq!(g.current_power(a), Some(2));
            if c.id == 9440 {
                let (entries, active) = ironsmith::triggers::check_state_triggers(&g, &[]);
                assert_eq!(entries.len(), 1);
                *g.effect_store.active_state_trigger_conditions = active;
                let mut q = TriggerQueue::new();
                for e in entries {
                    q.add(e);
                }
                stack(&mut g, q);
                assert!(
                    ironsmith::triggers::check_state_triggers(&g, &[])
                        .0
                        .is_empty()
                );
                g.stack.pop();
                assert_eq!(
                    ironsmith::triggers::check_state_triggers(&g, &[]).0.len(),
                    1
                );
            } else {
                g.move_object_by_effect(multi, GY).unwrap();
                assert_eq!(g.current_power(a), Some(2));
            }
        }
        9462 | 9463 => {
            let other = creature(&mut g, "Plain", 1, 1);
            let mut d = body("Both");
            d.card.card_types.push(CardType::Enchantment);
            let both = place(&mut g, &d);
            let spell = g.create_object_from_definition(&boon("Test", 2), B, HAND);
            g.refresh_continuous_state().unwrap();
            for x in [s, other, both] {
                let o = g.object(spell).unwrap();
                let cost = ironsmith::decision::calculate_effective_mana_cost_with_chosen_targets(
                    &g,
                    B,
                    o,
                    &o.mana_cost_owned().unwrap(),
                    &[O(x)],
                );
                assert_eq!(cost.generic_mana_total(), 3);
            }
        }
        _ => unreachable!(),
    }
}
fn combat(c: &Case) {
    let mut g = game();
    let s = place(&mut g, &c.def);
    match c.id {
        9264 | 9265 => {
            creature(&mut g, "Fuel", 1, 1);
            put(&mut g, &land(), LIB);
            let q = attack(&mut g, s, A);
            stack(&mut g, q);
            assert!(g.stack[0].targets.is_empty() && g.stack[0].chosen_modes.is_none());
            let q = pass(&mut g, true);
            stack(&mut g, q);
            assert_eq!(g.stack.len(), 1);
            assert_eq!(g.stack[0].chosen_modes.as_deref(), Some(&[0, 1][..]));
            resolve(&mut g, true);
            assert_eq!(tokens(&g).len(), 2);
            for t in tokens(&g) {
                assert!(g.is_tapped(t));
                assert!(ironsmith::combat_state::is_attacking(
                    g.combat.as_ref().unwrap(),
                    t
                ));
                assert!(!g.creature_attacked_this_turn(t));
            }
        }
        9271 => {
            let p = g.current_power(s).unwrap();
            for _ in 0..2 {
                put(&mut g, &boon("Revealed", 3), LIB);
            }
            g.turn.phase = Phase::Combat;
            g.turn.step = Some(Step::BeginCombat);
            let mut q = TriggerQueue::new();
            ironsmith::generate_and_queue_step_triggers(&mut g, &mut q);
            stack(&mut g, q);
            let q = pass(&mut g, true);
            stack(&mut g, q);
            resolve(&mut g, true);
            assert_eq!(g.current_power(s), Some(p + 3));
            let x = find(&g, EX, "Revealed");
            g.move_object_by_effect(x, HAND).unwrap();
            assert_eq!(g.current_power(s), Some(p + 3));
        }
        9275 => {
            g.create_object_from_definition(
                &named("narset-parter-of-veils", "Narset, Parter of Veils"),
                B,
                BF,
            );
            put(&mut g, &land(), LIB);
            put(&mut g, &boon("High", 7), LIB);
            apply(&mut g, Effect::draw(1));
            let x = g.player(A).unwrap().hand[0];
            g.move_object_by_effect(x, GY).unwrap();
            g.create_object_from_definition(&land(), B, LIB);
            let q = attack(&mut g, s, A);
            stack(&mut g, q);
            resolve(&mut g, true);
            assert_eq!(g.player(A).unwrap().library.len(), 1);
            assert_eq!(g.counter_count(s, PLUS), 0);
        }
        9290 | 9299 | 9300 => {
            let a = creature(&mut g, "Rider One", 1, 1);
            let b = creature(&mut g, "Rider Two", 1, 1);
            let walker = CardDefinitionBuilder::new(CardId::new(), "Witness")
                .card_types(vec![CardType::Planeswalker])
                .loyalty(10)
                .build();
            g.create_object_from_definition(&walker, B, BF);
            let act = ready(&mut g, s).unwrap();
            super::myriad::act(&mut g, A, act, &mut Decide(true)).unwrap();
            resolve(&mut g, true);
            assert!(g.is_tapped(a) && g.is_tapped(b));
            let q = attack(&mut g, s, A);
            stack(&mut g, q);
            custom(
                &mut g,
                &mut Pick {
                    choices: vec![a, b],
                    walker: true,
                    ..Default::default()
                },
            );
            let ts = tokens(&g);
            assert_eq!(ts.len(), 2);
            let cs = g.combat.as_ref().unwrap();
            for &t in &ts {
                assert!(g.is_tapped(t));
                assert!(ironsmith::combat_state::is_attacking(cs, t));
                assert!(!g.creature_attacked_this_turn(t));
            }
            if c.id == 9299 {
                assert_ne!(
                    ironsmith::combat_state::get_attack_target(cs, ts[0]),
                    ironsmith::combat_state::get_attack_target(cs, ts[1])
                );
            }
            if c.id == 9300 {
                assert_ne!(g.current_name(ts[0]), g.current_name(ts[1]));
            }
        }
        9327 => {
            let p = g.current_power(s).unwrap();
            g.add_counters(s, PLUS, 2).unwrap();
            cast(&mut g, A, &boon("Cause", 0), 0, false, &[]);
            assert_eq!(g.stack.len(), 2);
            g.move_object_by_effect(s, GY).unwrap();
            resolve(&mut g, true);
            assert_eq!(g.player(B).unwrap().life, 18 - p);
        }
        9348 | 9352 => {
            hit(&mut g, s, s, DamageTarget::Player(B));
            assert!(g.stack[0].targets.is_empty());
            if c.id == 9352 {
                hit(&mut g, s, s, DamageTarget::Player(B));
            }
            let anthem = place(&mut g, &named("glorious-anthem", "Glorious Anthem"));
            g.refresh_continuous_state().unwrap();
            custom(
                &mut g,
                &mut Pick {
                    choices: vec![anthem],
                    ..Default::default()
                },
            );
            assert_eq!(tokens(&g).len(), 1);
            if c.id == 9352 {
                resolve(&mut g, true);
                assert_eq!(tokens(&g).len(), 1);
                let e = TriggerEvent::new_with_provenance(
                    DamageEvent::with_cause(
                        s,
                        DamageTarget::Player(B),
                        2,
                        true,
                        EventCause::combat_damage(s),
                    ),
                    Default::default(),
                );
                assert!(!check_triggers(&g, &e).iter().any(|t| t.source == s));
            }
        }
        9621 => {
            mana(&mut g, "3");
            place(&mut g, &named_land("Alpha"));
            for n in ["Alpha", "Beta", "Alpha"] {
                put(&mut g, &named_land(n), LIB);
            }
            hit(&mut g, s, s, DamageTarget::Player(B));
            resolve(&mut g, true);
            assert!(!g.battlefield.contains(&s));
            assert_eq!(g.battlefield.len(), 3);
            for &x in &g.battlefield {
                assert_eq!(g.current_name(x).as_deref(), Some("Alpha"));
            }
        }
        9672 | 9680 => {
            let a = place(&mut g, &body("First"));
            let q = attack(&mut g, s, A);
            stack(&mut g, q);
            let b = if c.id == 9672 {
                g.untap(s);
                s
            } else {
                creature(&mut g, "Late", 1, 1)
            };
            put(&mut g, &boon("Discover", 2), LIB);
            resolve(&mut g, true);
            assert!(g.is_tapped(a) && g.is_tapped(b));
            assert!(g.player(A).unwrap().library.is_empty());
        }
        _ => unreachable!(),
    }
}
fn arrival(c: &Case) {
    let mut g = game();
    match c.id {
        9343 => {
            let x = place(&mut g, &c.def);
            let mut d = body("Returned");
            d.card.card_types.push(CardType::Enchantment);
            put(&mut g, &d, GY);
            put(&mut g, &named("holy-strength", "Holy Strength"), GY);
            let effects = g
                .current_abilities(x)
                .unwrap()
                .into_iter()
                .filter_map(|a| {
                    if let AbilityKind::Activated(a) = a.kind {
                        Some(a.effects)
                    } else {
                        None
                    }
                })
                .last()
                .unwrap();
            g.push_to_stack(StackEntry::ability(x, A, effects));
            resolve(&mut g, true);
            find(&g, BF, "Returned");
            find(&g, GY, "Holy Strength");
        }
        9482 => {
            put(&mut g, &body("Other"), GY);
            put(&mut g, &c.def, GY);
            spell(&mut g, &named("living-death", "Living Death"), A, vec![]);
            resolve(&mut g, true);
            find(&g, BF, "Other");
            find(&g, BF, &c.name);
        }
        9615 => {
            let mut d = land();
            d.card.card_types.push(CardType::Artifact);
            for p in [A, B] {
                g.create_object_from_definition(&d, p, GY);
            }
            enter(&mut g, &c.def);
            resolve(&mut g, true);
            assert_eq!(tokens(&g).len(), 1);
            assert_eq!(g.objects_in_zone(EX).len(), 1);
        }
        9634 => {
            let s = place(&mut g, &c.def);
            let other = creature(&mut g, "Another", 1, 1);
            g.move_object_by_effect(s, GY).unwrap();
            drain(&mut g);
            assert_eq!(g.stack.len(), 1);
            g.move_object_by_effect(other, GY).unwrap();
            resolve(&mut g, true);
            assert_eq!(g.player(A).unwrap().life, 22);
        }
        9692 => {
            let d = CardDefinitionBuilder::new(CardId::new(), "Witness")
                .card_types(vec![CardType::Artifact, CardType::Creature])
                .power_toughness(PowerToughness::fixed(1, 1))
                .with_trigger(
                    ironsmith::triggers::Trigger::dies(ObjectFilter::artifact()),
                    vec![Effect::gain_life(1)],
                )
                .build();
            for _ in 0..2 {
                place(&mut g, &d);
            }
            let x = enter(&mut g, &c.def);
            assert_eq!(g.counter_count(x, PLUS), 2);
            assert_eq!(g.stack.len(), 4, "each departing artifact sees both deaths");
        }
        9722 => {
            put(&mut g, &land(), LIB);
            spell(&mut g, &c.def, A, vec![]);
            resolve(&mut g, true);
            let mut q = TriggerQueue::new();
            try_drain_pending_trigger_events(&mut g, &mut q).unwrap();
            // With an empty hand Kirk can choose one or more modes. Explicitly choose one.
            stack(&mut g, q);
            assert_eq!(g.stack[0].chosen_modes.as_deref(), Some(&[0][..]));
            resolve(&mut g, true);
            assert_eq!(g.player(A).unwrap().hand.len(), 1);
        }
        _ => unreachable!(),
    }
}
fn maintenance(c: &Case) {
    let mut g = game();
    let s = place(&mut g, &c.def);
    match c.id {
        9437 => {
            use ManaSymbol::*;
            let all = vec![White, Blue, Black, Red, Green];
            for distinct in [false, true] {
                let mut h = g.clone();
                for sym in all.clone() {
                    let mut d = colored("Dragon", if distinct { vec![sym] } else { all.clone() });
                    d.card.subtypes.push(Subtype::Dragon);
                    place(&mut h, &d);
                    if !distinct {
                        break;
                    }
                }
                upkeep(&mut h, s);
                resolve(&mut h, true);
                assert_eq!(
                    h.battlefield
                        .iter()
                        .map(|&x| h.counter_count(x, PLUS))
                        .sum::<u32>(),
                    5
                );
                // The win instruction removes opponents. Priority advancement
                // records the last remaining player as winner.
                ironsmith::game_loop::advance_priority(&mut h, &mut TriggerQueue::new()).unwrap();
                assert_eq!(h.player(A).unwrap().has_won, distinct);
            }
        }
        9446 => {
            for n in 0..3 {
                let mut h = g.clone();
                if n > 0 {
                    place(&mut h, &typed(Subtype::Zombie));
                }
                if n == 2 {
                    creature(&mut h, "Live", 1, 1);
                }
                upkeep(&mut h, s);
                resolve(&mut h, true);
                assert_eq!(h.battlefield.len(), if n == 0 { 1 } else { 2 });
                assert_eq!(h.player(A).unwrap().graveyard.len(), usize::from(n == 2));
            }
        }
        9698 | 9699 => {
            let a = g.create_object_from_definition(&body("A"), B, BF);
            let b = g.create_object_from_definition(&body("B"), B, BF);
            for n in 0..=2 {
                let mut h = g.clone();
                h.turn.phase = Phase::Beginning;
                h.turn.step = Some(Step::Upkeep);
                let mut q = TriggerQueue::new();
                ironsmith::generate_and_queue_step_triggers(&mut h, &mut q);
                let mut d = Pick {
                    choices: vec![s, a, b][..=n].to_vec(),
                    selections: 1,
                    ..Default::default()
                };
                put_triggers_on_stack_with_dm(&mut h, &mut q, &mut d).unwrap();
                assert_eq!(h.stack[0].targets, vec![O(s), O(a), O(b)][..=n]);
                resolve(&mut h, true);
                assert_eq!(h.battlefield.len(), 2);
                if n == 0 {
                    assert!(!h.battlefield.contains(&s));
                }
            }
        }
        _ => unreachable!(),
    }
}
fn payment(c: &Case) {
    let mut g = game();
    match c.id {
        9724 | 9726 => {
            let s = place(&mut g, &c.def);
            let mut paid = vec![s];
            if c.id == 9724 {
                mana(&mut g, "2");
            } else {
                for _ in 0..6 {
                    paid.push(place(&mut g, &typed(Subtype::Officer)));
                }
            }
            activate(&mut g, s);
            assert!(paid.iter().all(|&x| g.is_tapped(x)));
            assert_eq!(g.stack.len(), 1);
        }
        9735 => {
            spell(
                &mut g,
                &named("strike-it-rich", "Strike It Rich"),
                A,
                vec![],
            );
            resolve(&mut g, true);
            let t = tokens(&g)[0];
            mana(&mut g, "1r");
            cast(&mut g, A, &c.def, 0, false, &[]);
            assert!(!g.battlefield.contains(&t));
            assert_eq!(g.stack.len(), 1);
            resolve(&mut g, true);
            let x = find(&g, BF, &c.name);
            assert_eq!(g.current_power(x), Some(2));
        }
        _ => unreachable!(),
    }
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "spell" => spells(c),
        "static" => continuous(c),
        "combat" => combat(c),
        "enter" => arrival(c),
        "upkeep" => maintenance(c),
        "payment" => payment(c),
        _ => unreachable!(),
    }
}
