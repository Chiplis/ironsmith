//! Drudge Spell through Echo Chamber, with a Drop Tower duration control.
use super::myriad::{act, fund};
use super::*;
use Target::{Object as O, Player as P};
use Zone::{Battlefield as BF, Exile, Graveyard as GY, Hand, Library, Stack};
use ironsmith::{
    AbilityKind, AttackTarget, AttackerDeclaration, ChooseSpec, CombatState, DecisionMaker, Effect,
    LegalAction, ObjectKind, StackEntry, StaticAbility, Step, Subtype, Target, TriggerQueue, Until,
    apply_attacker_declarations,
    continuous::{ContinuousEffect, EffectTarget, Modification},
    decision::SelectFirstDecisionMaker as First,
    decisions::context::{
        BooleanContext, NumberContext, OrderContext, PartitionContext, SelectObjectsContext,
        TargetsContext,
    },
    game_loop::{
        put_triggers_on_stack_with_dm, resolve_stack_entry_with, try_drain_pending_trigger_events,
    },
};
const PLUS: CounterType = CounterType::PlusOnePlusOne;
#[derive(Default)]
struct Plan {
    targets: Vec<Target>,
    ids: Vec<ObjectId>,
    no: bool,
    observe: bool,
    observed: bool,
    last: bool,
    empty: bool,

    order: Vec<PlayerId>,
    booleans: Vec<PlayerId>,
    legal: Vec<Target>,

    offered: Vec<ObjectId>,
}
impl DecisionMaker for Plan {
    fn decide_options(
        &mut self,
        g: &GameState,
        c: &ironsmith::decisions::context::SelectOptionsContext,
    ) -> Vec<usize> {
        self.order.push(c.player);
        if let Some(o) = c
            .options
            .iter()
            .find(|o| o.legal && o.object_id.is_some_and(|x| self.ids.contains(&x)))
        {
            return vec![o.index];
        }
        if c.options.iter().any(|o| o.description == "Don't copy")
            && let Some(o) = c.options.iter().find(|o| o.legal && o.object_id.is_some())
        {
            return vec![o.index];
        }
        if let Some(i) = c
            .soulbond_partners
            .iter()
            .position(|x| self.ids.contains(x))
        {
            return vec![i];
        }
        if self.last
            && let Some(o) = c.options.iter().rev().find(|o| o.legal)
        {
            return vec![o.index];
        }
        First.decide_options(g, c)
    }
    fn decide_order(&mut self, _: &GameState, c: &OrderContext) -> Vec<ObjectId> {
        let mut xs = c.items.iter().map(|o| o.0).collect::<Vec<_>>();
        if self.last {
            xs.reverse();
        }
        xs
    }
    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        {
            self.booleans.push(c.player);
            !self.no && c.can_accept
        }
    }
    fn decide_targets(&mut self, g: &GameState, c: &TargetsContext) -> Vec<Target> {
        self.legal.extend(
            c.requirements
                .iter()
                .flat_map(|r| r.legal_targets.iter().cloned()),
        );
        if self.empty {
            return vec![];
        }
        if self.targets.is_empty() {
            return First.decide_targets(g, c);
        }
        for t in &self.targets {
            assert!(
                c.requirements.iter().any(|r| r.legal_targets.contains(t)),
                "missing {t:?} in {:?}",
                c.requirements
            );
        }
        self.targets.clone()
    }
    fn decide_objects(&mut self, g: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
        self.order.push(c.player);
        if self.observe && c.player == B {
            assert!(
                c.candidates
                    .iter()
                    .filter(|x| x.legal)
                    .all(|x| g.exile.contains(&x.id) && !g.is_face_down(x.id))
            );
            self.observed = true;
        }
        let legal: Vec<_> = c
            .candidates
            .iter()
            .filter(|o| o.legal)
            .map(|o| o.id)
            .collect();
        self.offered.extend(legal.iter().copied());
        let wanted: Vec<_> = self
            .ids
            .iter()
            .copied()
            .filter(|x| legal.contains(x))
            .collect();
        if !wanted.is_empty() {
            return wanted;
        }
        legal
            .into_iter()
            .take(if self.no { c.min } else { c.min.max(1) })
            .collect()
    }
    fn decide_text(
        &mut self,
        _: &GameState,
        _: &ironsmith::decisions::context::TextInputContext,
    ) -> String {
        "Bear".into()
    }
    fn decide_number(&mut self, _: &GameState, c: &NumberContext) -> u32 {
        2u32.clamp(c.min, c.max)
    }
    fn decide_partition(&mut self, _: &GameState, _: &PartitionContext) -> Vec<ObjectId> {
        vec![]
    }
}
fn resolve(g: &mut GameState, dm: &mut Plan) {
    resolve_stack_entry_with(g, dm).unwrap().expect_complete();
}
fn put(g: &mut GameState, dm: &mut Plan, mut q: TriggerQueue, n: usize) {
    let before = g.stack.len();
    put_triggers_on_stack_with_dm(g, &mut q, dm).unwrap();
    assert_eq!(g.stack.len(), before + n);
}
fn gather(g: &mut GameState, dm: &mut Plan, n: usize) {
    let q = pending(g);
    put(g, dm, q, n);
}
fn add(g: &mut GameState, name: &str, p: PlayerId, z: Zone) -> ObjectId {
    g.create_object_from_definition(&named(name), p, z)
}
fn play(g: &mut GameState, e: Effect) {
    let y = g.new_object_id();
    g.push_to_stack(StackEntry::ability(y, A, vec![e]));
    resolve(g, &mut Plan::default());
}
fn enter(g: &mut GameState, d: &CardDefinition, p: PlayerId) -> ObjectId {
    let x = g.create_object_from_definition(d, p, Hand);
    let k = g.object(x).unwrap().stable_id;
    play(
        g,
        Effect::move_to_zone(ChooseSpec::SpecificObject(x), BF, false),
    );
    g.find_object_by_stable_id(k).unwrap()
}
fn hand(g: &GameState, p: PlayerId) -> usize {
    g.player(p).unwrap().hand.len()
}
fn tokens(g: &GameState) -> usize {
    g.battlefield
        .iter()
        .filter(|&&x| g.object(x).unwrap().kind == ObjectKind::Token)
        .count()
}
fn named(name: &str) -> CardDefinition {
    super::subject(&json!({"route":name.to_lowercase().split(|c:char|!c.is_ascii_alphanumeric()).filter(|x|!x.is_empty()).collect::<Vec<_>>().join("-"),"faces":[name]})).remove(0)
}
fn pending(g: &mut GameState) -> TriggerQueue {
    let mut q = TriggerQueue::new();
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    q
}
fn attack(g: &mut GameState, ids: &[ObjectId]) -> TriggerQueue {
    declare(g, ids, AttackTarget::Player(B))
}
fn declare(g: &mut GameState, ids: &[ObjectId], target: AttackTarget) -> TriggerQueue {
    let v = ids
        .iter()
        .map(|&x| {
            g.remove_summoning_sickness(x);
            AttackerDeclaration {
                creature: x,
                target: target.clone(),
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
fn part(g: &mut GameState, p: PlayerId, step: Step) -> TriggerQueue {
    g.turn.active_player = p;
    g.turn.priority_player = Some(p);
    g.turn.phase = if step == Step::End {
        Phase::Ending
    } else {
        Phase::Beginning
    };
    g.turn.step = Some(step);
    if step == Step::BeginCombat || step == Step::EndCombat {
        g.turn.phase = Phase::Combat;
    }
    if step == Step::Upkeep {
        g.mark_upkeep_began(p);
    }
    let mut q = TriggerQueue::new();
    ironsmith::generate_and_queue_step_triggers(g, &mut q);
    q
}
fn setup(c: &Case) -> (GameState, Plan) {
    let mut g = game();
    for f in &c.faces {
        g.register_linked_face_definition(f);
    }
    (g, Plan::default())
}
fn spell(g: &mut GameState, d: &CardDefinition, p: PlayerId, ts: Vec<Target>) -> ObjectId {
    let x = g.create_object_from_definition(d, p, Stack);
    g.push_to_stack(StackEntry::new(x, p).with_targets(ts));
    x
}
fn change(g: &mut GameState, x: ObjectId, m: Modification) {
    let a = g.new_object_id();
    g.effect_store.continuous_effects.add_effect(
        ContinuousEffect::new(a, A, EffectTarget::Specific(x), m).until(Until::EndOfTurn),
    );
    g.refresh_continuous_state().unwrap();
}
fn library(g: &mut GameState, p: PlayerId, n: usize) {
    for _ in 0..n {
        add(g, "Forest", p, Library);
    }
}
fn kill(g: &mut GameState, x: ObjectId) {
    g.move_object_by_effect(x, GY).unwrap();
}
fn ability(g: &mut GameState, x: ObjectId, n: usize, ts: Vec<Target>) {
    let (i, p) = g
        .current_abilities(x)
        .unwrap()
        .into_iter()
        .enumerate()
        .filter_map(|(i, a)| match a.kind {
            AbilityKind::Activated(t) => Some((i, t.effects)),
            _ => None,
        })
        .nth(n)
        .unwrap();
    g.push_to_stack(
        StackEntry::ability(x, A, p)
            .with_ability_index(i)
            .with_targets(ts),
    );
}
fn dmg(g: &mut GameState, x: ObjectId, p: PlayerId, t: ChooseSpec, n: i32) {
    g.push_to_stack(StackEntry::ability(x, p, vec![Effect::deal_damage(n, t)]));
    resolve(g, &mut Plan::default());
}
fn three() -> GameState {
    let mut g = GameState::new(vec!["A".into(), "B".into(), "C".into()], 20);
    g.turn.active_player = A;
    g.turn.priority_player = Some(A);
    g.turn.turn_number = 2;
    g.turn.phase = Phase::FirstMain;
    g
}
const C: PlayerId = PlayerId(2);
fn cast(g: &GameState, x: ObjectId) -> Option<LegalAction> {
    ironsmith::compute_legal_actions(g, A)
        .unwrap()
        .into_iter()
        .find(|a| matches!(a,LegalAction::CastSpell{spell_id,..}if *spell_id==x))
}
fn blockers(g: &mut GameState, v: &[(ObjectId, ObjectId)]) -> TriggerQueue {
    g.turn.step = Some(Step::DeclareBlockers);
    let mut state = g.combat.take().unwrap();
    let ds = v
        .iter()
        .map(|&(blocker, blocking)| ironsmith::decision::BlockerDeclaration { blocker, blocking })
        .collect::<Vec<_>>();
    let mut q = TriggerQueue::new();
    ironsmith::game_loop::apply_blocker_declarations(g, &mut state, &mut q, &ds, B).unwrap();
    g.combat = Some(state);
    q
}
fn permanent(g: &mut GameState, c: &Case) -> ObjectId {
    g.create_object_from_definition(&c.def, A, BF)
}
fn cast_now(g: &mut GameState, x: ObjectId, dm: &mut Plan) {
    let a = cast(g, x).expect("cast available");
    act(g, A, a, dm).unwrap();
}
fn put_down(g: &mut GameState, d: &CardDefinition) -> ObjectId {
    for pip in d.card.mana_cost.as_ref().unwrap().pips() {
        let (symbol, n) = match pip[0] {
            ironsmith::ManaSymbol::Generic(n) => (ironsmith::ManaSymbol::Colorless, n as u32),
            s => (s, 1),
        };
        g.player_mut(A).unwrap().mana_pool.add(symbol, n);
    }
    g.create_object_from_definition(d, A, Hand)
}
use ironsmith::{
    PriorityLoopState, PriorityResponse,
    decision::GameProgress,
    decisions::context::DecisionContext,
    game_loop::{
        CastStage, apply_decision_context_with_dm as auto,
        apply_priority_response_with_dm as answer,
    },
};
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
        let response = if matches!(&ctx, DecisionContext::Modes(_)) {
            Some(PriorityResponse::Modes(vec![1]))
        } else if matches!(&ctx, DecisionContext::Targets(r) if !targets.is_empty() || r.requirements.iter().all(|t|t.min_targets==0))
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
fn available(g: &GameState, x: ObjectId) -> Option<LegalAction> {
    ironsmith::compute_legal_actions(g, A)
        .unwrap()
        .into_iter()
        .find(|a| matches!(a,LegalAction::ActivateAbility{source,..}if *source==x))
}
fn activate(g: &mut GameState, x: ObjectId, dm: &mut Plan) {
    let a = available(g, x).unwrap();
    act(g, A, a, dm).unwrap();
}
fn token(g: &GameState) -> ObjectId {
    *g.battlefield
        .iter()
        .find(|&&x| g.object(x).unwrap().kind == ObjectKind::Token)
        .unwrap()
}
fn attach(g: &mut GameState, a: ObjectId, h: ObjectId) {
    assert!(g.attach_object_to_target(a, ironsmith::object::AttachmentTarget::Object(h)));
    g.refresh_continuous_state().unwrap();
}
fn early(c: &Case) {
    for alt in [false, true] {
        let (mut g, mut dm) = setup(c);
        match c.id {
            18646 => {
                // Macie isn't in this catalog. Use a tapped stand-in to exercise the duration
                // after the selected visit effect is extended. No test of Macie's activation.
                let x = permanent(&mut g, c);
                let y = creature(&mut g, "Passenger", 1, 1);
                let z = creature(&mut g, "Duration source", 2, 2);
                g.tap(z);
                g.push_to_stack(
                    StackEntry::ability(x, A, c.def.spell_effect.clone().unwrap())
                        .with_targets(vec![O(y)]),
                );
                resolve(&mut g, &mut dm);
                assert!(g.object_has_ability(y, &StaticAbility::flying()));
                if alt {
                    let mut e = g
                        .effect_store
                        .continuous_effects
                        .effects()
                        .iter()
                        .find(|e| {
                            e.source == x
                                && matches!(
                                    e.duration,
                                    Until::EndOfTurnOrAnyPlayerRolls { result: 1, .. }
                                )
                        })
                        .unwrap()
                        .clone();
                    g.effect_store.continuous_effects.remove_effect(e.id);
                    e.source = z;
                    e.duration = Until::SourceUntaps;
                    g.effect_store.continuous_effects.add_effect(e);
                }
                g.force_next_die_roll(1);
                play(
                    &mut g,
                    Effect::roll_die(6, ironsmith::PlayerFilter::Specific(B)),
                );
                assert_eq!(g.object_has_ability(y, &StaticAbility::flying()), alt);
                play(&mut g, Effect::untap(ChooseSpec::SpecificObject(z)));
                assert!(!g.object_has_ability(y, &StaticAbility::flying()));
            }
            18730 | 18731 => {
                let x = permanent(&mut g, c);
                play(
                    &mut g,
                    Effect::create_tokens_player(
                        named("Drudge Skeletons"),
                        1,
                        ironsmith::PlayerFilter::Specific(B),
                    ),
                );
                let t = token(&g);
                let other = add(&mut g, "Drudge Skeletons", A, BF);
                ability(&mut g, x, 0, vec![]);
                if c.id == 18731 {
                    resolve(&mut g, &mut dm);
                }
                kill(&mut g, x);
                gather(&mut g, &mut dm, 1);
                resolve(&mut g, &mut dm);
                assert!(g.battlefield.contains(&other) && !g.battlefield.contains(&t));
                assert_eq!(tokens(&g), 0);
                if c.id == 18730 {
                    resolve(&mut g, &mut dm);
                    assert_eq!(tokens(&g), 1);
                }
            }
            18734 => {
                let x = permanent(&mut g, c);
                let y = add(&mut g, "Forest", A, BF);
                for n in 2..=3 {
                    let (i, e) = g
                        .current_abilities(x)
                        .unwrap()
                        .into_iter()
                        .enumerate()
                        .find_map(|(i, a)| match a.kind {
                            AbilityKind::Activated(k)
                                if k.keyword
                                    == Some(
                                        ironsmith_core::ActivatedAbilityKeyword::ClassLevel(n),
                                    ) =>
                            {
                                Some((i, k.effects))
                            }
                            _ => None,
                        })
                        .unwrap();
                    g.push_to_stack(StackEntry::ability(x, A, e).with_ability_index(i));
                    resolve(&mut g, &mut dm);
                    assert_eq!(g.class_level(x), n);
                }
                dm.targets = vec![O(y)];
                gather(&mut g, &mut dm, 1);
                resolve(&mut g, &mut dm);
                assert_eq!(g.calculated_power(y), Some(1));
                let z = add(&mut g, "Island", A, BF);
                assert_eq!(g.calculated_power(y), Some(2));
                kill(&mut g, z);
                assert_eq!(g.calculated_toughness(y), Some(1));
            }
            18748 => {
                let x = put_down(&mut g, &c.def);
                assert_eq!(tokens(&g), 0);
                cast_now(&mut g, x, &mut dm);
                resolve(&mut g, &mut dm);
                assert_eq!(tokens(&g), 0);
                assert_eq!(g.player(A).unwrap().graveyard.len(), 1);
            }
            18755 => {
                let y = creature(&mut g, "Partner", 2, 3);
                dm.ids = vec![y];
                let x = enter(&mut g, &c.def, A);
                gather(&mut g, &mut dm, 1);
                resolve(&mut g, &mut dm);
                assert_eq!(g.soulbond_partner(x), Some(y));
                assert_eq!(g.calculated_toughness(x), Some(4));
                dmg(
                    &mut g,
                    y,
                    A,
                    ChooseSpec::SpecificObject(x),
                    if alt { 2 } else { 1 },
                );
                kill(&mut g, y);
                ironsmith::apply_state_based_actions(&mut g).unwrap();
                assert_eq!(g.battlefield.contains(&x), !alt);
            }
            18759 => {
                let x = permanent(&mut g, c);
                let y = add(&mut g, "Dryad Arbor", A, Library);
                let k = g.object(y).unwrap().stable_id;
                ability(&mut g, x, 0, vec![]);
                resolve(&mut g, &mut dm);
                assert!(
                    g.battlefield
                        .contains(&g.find_object_by_stable_id(k).unwrap())
                );
                assert_eq!(tokens(&g), 1);
                assert!(g.current_has_subtype(token(&g), Subtype::Saproling));
            }
            18796 => {
                permanent(&mut g, c);
                let d = named("Kavu Titan");
                let x = g.create_object_from_definition(&d, A, Hand);
                fund(&mut g, "3gg");
                let a = cast(&g, x).unwrap();
                perform(&mut g, a, 0, alt, &[]);
                resolve(&mut g, &mut dm);
                gather(&mut g, &mut dm, 1);
                resolve(&mut g, &mut dm);
                let t = token(&g);
                let y = *g
                    .battlefield
                    .iter()
                    .find(|&&id| id != t && g.current_name(id).as_deref() == Some("Kavu Titan"))
                    .unwrap();
                assert_eq!(g.calculated_power(y), Some(if alt { 5 } else { 2 }));
                assert_eq!(g.calculated_power(t), Some(2));
                assert!(!g.object(t).unwrap().optional_costs_paid.was_kicked());
            }
            18820 => {
                library(&mut g, A, 8);
                let a = add(&mut g, "Grizzly Bears", A, Library);
                let b = add(&mut g, "Hill Giant", A, Library);
                dm.ids = vec![a, b];
                dm.observe = true;
                spell(&mut g, &c.def, A, vec![P(B)]);
                resolve(&mut g, &mut dm);
                assert!(dm.observed);
                assert_eq!(g.battlefield.len(), 2);
                assert_eq!(
                    g.battlefield
                        .iter()
                        .filter(|&&t| g.current_controller(t) == Some(B))
                        .count(),
                    1
                );
            }
            18828 => {
                let x = creature(&mut g, "Original", 1, 1);
                let y = creature(&mut g, "Target", 2, 2);
                let a = spell(&mut g, &c.def, A, vec![O(x)]);
                let k = g.object(a).unwrap().stable_id;
                resolve(&mut g, &mut dm);
                let s = g.find_object_by_stable_id(k).unwrap();
                dm.targets = vec![O(y)];
                gather(&mut g, &mut dm, 1);
                if alt {
                    attach(&mut g, s, y);
                }
                resolve(&mut g, &mut dm);
                assert_eq!(g.calculated_power(y), Some(4));
                assert_eq!(g.calculated_power(x), Some(if alt { 1 } else { 3 }));
            }
            18829 => {
                let x = creature(&mut g, "Earlier", 2, 2);
                library(&mut g, A, 2);
                spell(&mut g, &c.def, A, vec![]);
                resolve(&mut g, &mut dm);
                let y = enter(&mut g, &named("Grizzly Bears"), B);
                assert!(!g.is_tapped(x) && g.is_tapped(y));
            }
            18838 => {
                permanent(&mut g, c);
                let y = creature(&mut g, "Small", 1, 2);
                let q = part(&mut g, A, Step::BeginCombat);
                put(&mut g, &mut dm, q, 0);
                let z = creature(&mut g, "Middle", 2, 2);
                let q = part(&mut g, A, Step::BeginCombat);
                dm.targets = vec![O(y)];
                put(&mut g, &mut dm, q, 1);
                if alt {
                    kill(&mut g, z);
                }
                resolve(&mut g, &mut dm);
                assert_eq!(
                    g.object_has_ability(y, &StaticAbility::double_strike()),
                    !alt
                );
            }
            18842 => {
                add(&mut g, "Sphere of Resistance", B, BF);
                let x = g.create_object_from_definition(&c.def, A, Hand);
                fund(&mut g, "3w");
                assert!(cast(&g, x).is_none());
                add(&mut g, "Oketra's Monument", A, BF);
                cast_now(&mut g, x, &mut dm);
                assert_eq!(g.player(A).unwrap().mana_pool.total(), 0);
                assert_eq!(
                    ironsmith::UnifiedObjectSnapshot::from_object_id(&g, g.stack[0].object_id)
                        .unwrap()
                        .mana_value(),
                    4
                );
            }
            18845 => {
                permanent(&mut g, c);
                let (p, other) = if alt { (B, A) } else { (A, B) };
                g.turn.active_player = p;
                g.turn.priority_player = Some(p);
                g.turn.phase = Phase::Combat;
                g.turn.step = Some(Step::DeclareAttackers);
                let ds = [0, 1].map(|_| {
                    let x = add(&mut g, "Grizzly Bears", p, BF);
                    g.remove_summoning_sickness(x);
                    AttackerDeclaration {
                        creature: x,
                        target: AttackTarget::Player(other),
                    }
                });
                let mut h = g.clone();
                let mut state = CombatState::default();
                let mut q = TriggerQueue::new();
                assert!(apply_attacker_declarations(&mut h, &mut state, &mut q, &ds).is_err());
                apply_attacker_declarations(&mut g, &mut CombatState::default(), &mut q, &ds[..1])
                    .unwrap();
            }
            18869 => {
                let s = permanent(&mut g, c);
                let x = creature(&mut g, "Attacker", 2, 2);
                if alt {
                    attack(&mut g, &[x]);
                }
                ability(&mut g, s, 0, vec![]);
                resolve(&mut g, &mut dm);
                if !alt {
                    attack(&mut g, &[x]);
                }
                assert_eq!(g.calculated_power(x), Some(if alt { 3 } else { 2 }));
            }
            18871 => {
                let x = permanent(&mut g, c);
                let k = g.object(x).unwrap().stable_id;
                add(&mut g, "Forest", A, Hand);
                let y = creature(&mut g, "Target", 2, 10);
                g.remove_summoning_sickness(x);
                fund(&mut g, "2gg");
                dm.targets = vec![O(y)];
                activate(&mut g, x, &mut dm);
                resolve(&mut g, &mut dm);
                g.untap(x);
                assert!(available(&g, x).is_none());
                spell(&mut g, &named("Momentary Blink"), A, vec![O(x)]);
                resolve(&mut g, &mut dm);
                let z = g.find_object_by_stable_id(k).unwrap();
                g.remove_summoning_sickness(z);
                assert!(available(&g, z).is_some());
            }
            18878 => {
                let mut g =
                    GameState::new(vec!["A".into(), "B".into(), "C".into(), "D".into()], 20);
                g.turn.active_player = A;
                g.turn.priority_player = Some(A);
                g.turn.turn_number = 2;
                permanent(&mut g, c);
                let y = add(&mut g, "Soul Warden", A, BF);
                let q = part(&mut g, A, Step::BeginCombat);
                dm.targets = vec![O(y)];
                put(&mut g, &mut dm, q, 1);
                resolve(&mut g, &mut dm);
                dm.targets.clear();
                let q = attack(&mut g, &[y]);
                put(&mut g, &mut dm, q, 1);
                resolve(&mut g, &mut dm);
                assert_eq!(tokens(&g), 2);
                gather(&mut g, &mut dm, 4);
            }
            18887 => {
                let x = permanent(&mut g, c);
                let desert = add(&mut g, "Desert", A, BF);
                if let Some(a) = available(&g, x) {
                    let mut h = g.clone();
                    assert!(
                        act(&mut h, A, a, &mut Plan::default()).is_err() || h.stack.is_empty(),
                        "used one Desert for both costs"
                    );
                }
                fund(&mut g, "1");
                activate(&mut g, x, &mut dm);
                assert!(g.is_tapped(desert));
                resolve(&mut g, &mut dm);
                assert_eq!(g.player(A).unwrap().life, 21);
            }
            18901 | 18902 => {
                let x = permanent(&mut g, c);
                assert!(available(&g, x).is_none());
                let y = add(&mut g, "Zuran Orb", A, BF);
                dm.ids = vec![x];
                activate(&mut g, y, &mut dm);
                if g.stack.len() == 1 {
                    gather(&mut g, &mut dm, 1);
                }
                resolve(&mut g, &mut dm);
                assert_eq!(tokens(&g), 1);
                assert_eq!(g.player(A).unwrap().life, 20);
                resolve(&mut g, &mut dm);
                assert_eq!(g.player(A).unwrap().life, 22);
            }
            _ => unreachable!(),
        }
    }
}
fn middle(c: &Case) {
    for alt in [false, true] {
        let (mut g, mut dm) = setup(c);
        match c.id {
            18972 => {
                let y = add(&mut g, "Grizzly Bears", A, BF);
                let z = add(&mut g, "Majestic Auricorn", A, Stack);
                g.merge_mutating_creature_spell(z, y, true).unwrap();
                let x = enter(&mut g, &c.def, A);
                dm.targets = vec![O(y)];
                gather(&mut g, &mut dm, 1);
                dm.last = alt;
                resolve(&mut g, &mut dm);
                assert_eq!(g.exile.len(), 2);
                let t = *g
                    .exile
                    .iter()
                    .max_by_key(|&&id| {
                        g.effect_store
                            .continuous_effects
                            .get_entry_timestamp(id)
                            .unwrap()
                    })
                    .unwrap();
                assert_eq!(g.current_power(x), g.current_power(t));
                assert_eq!(g.current_toughness(x), g.current_toughness(t));
                assert!(g.current_has_subtype(
                    x,
                    if g.current_name(t).as_deref() == Some("Grizzly Bears") {
                        Subtype::Bear
                    } else {
                        Subtype::Unicorn
                    }
                ));
            }
            18977 => {
                permanent(&mut g, c);
                let y = enter(&mut g, &named("Grizzly Bears"), A);
                gather(&mut g, &mut dm, 1);
                fund(&mut g, "1");
                dm.no = alt;
                resolve(&mut g, &mut dm);
                assert_eq!(g.counter_count(y, PLUS), u32::from(!alt));
                assert_eq!(g.player(A).unwrap().mana_pool.total(), u32::from(alt));
            }
            19051 => {
                let mut g = three();
                let x = permanent(&mut g, c);
                ability(&mut g, x, 0, vec![]);
                assert!(g.stack[0].targets.is_empty());
                resolve(&mut g, &mut dm);
                for p in [B, C, A] {
                    let y = add(&mut g, "Grizzly Bears", p, BF);
                    kill(&mut g, y);
                    gather(&mut g, &mut dm, usize::from(p != A));
                    if p != A {
                        resolve(&mut g, &mut dm);
                    }
                    assert_eq!(g.player(p).unwrap().life, if p == A { 20 } else { 19 });
                }
            }
            19080 => {
                let x = permanent(&mut g, c);
                library(&mut g, A, 2);
                let t = add(&mut g, "Grizzly Bears", A, Library);
                fund(&mut g, "2g");
                let q = part(&mut g, A, Step::Upkeep);
                put(&mut g, &mut dm, q, 1);
                dm.ids = vec![t];
                activate(&mut g, x, &mut dm);
                assert_eq!(g.stack.len(), 2);
                resolve(&mut g, &mut dm);
                assert_eq!(hand(&g, A), 1);
                assert_eq!(g.current_name(x).unwrap(), c.faces[0].card.name);
                resolve(&mut g, &mut dm);
                assert_eq!(g.current_name(x).unwrap(), c.faces[1].card.name);
            }
            19085 => {
                let x = permanent(&mut g, c);
                let y = add(&mut g, "Grizzly Bears", B, BF);
                attack(&mut g, &[x]);
                let q = blockers(&mut g, &[(y, x)]);
                put(&mut g, &mut dm, q, 1);
                resolve(&mut g, &mut dm);
                assert!(ironsmith::combat_state::is_attacking(
                    g.combat.as_ref().unwrap(),
                    x
                ));
                assert_eq!(g.effect_store.replacement_effects.effects().iter()
                    .filter(|effect| effect.source == x
                        && effect.matcher.as_ref().is_some_and(|matcher| matcher.is_regeneration_shield()))
                    .count(), 1);
                play(&mut g, Effect::destroy(ChooseSpec::SpecificObject(x)));
                assert!(g.battlefield.contains(&x));
                assert!(!ironsmith::combat_state::is_attacking(
                    g.combat.as_ref().unwrap(),
                    x
                ));
            }
            19100 => {
                let x = g.create_object_from_definition(&c.def, A, if alt { GY } else { BF });
                let q = part(&mut g, A, Step::End);
                put(&mut g, &mut dm, q, usize::from(!alt));
                if !alt {
                    resolve(&mut g, &mut dm);
                }
                assert_eq!(hand(&g, A), usize::from(!alt));
                if alt {
                    assert!(g.player(A).unwrap().graveyard.contains(&x));
                }
            }
            19102 => {
                let x = add(&mut g, "Sol Ring", B, BF);
                let y = add(&mut g, "Bonesplitter", A, BF);
                spell(&mut g, &c.def, A, vec![O(x), O(y)]);
                let (left, right) = if alt { (x, y) } else { (y, x) };
                let k = g.object(right).unwrap().stable_id;
                kill(&mut g, left);
                resolve(&mut g, &mut dm);
                assert!(g.exile.contains(&g.find_object_by_stable_id(k).unwrap()));
            }
            19110 | 19111 => {
                let y = creature(&mut g, "Beneficiary", 2, 2);
                let x = enter(&mut g, &c.def, A);
                dm.ids = vec![x];
                dm.targets = vec![O(y)];
                activate(&mut g, x, &mut dm);
                assert!(g.is_tapped(x));
                resolve(&mut g, &mut dm);
                assert_eq!(g.calculated_power(y), Some(4));
            }
            19113 | 19114 => {
                let v = [0, 1, 2].map(|_| add(&mut g, "Hill Giant", B, BF));
                let x = g.create_object_from_definition(&c.def, A, Stack);
                let n = if c.id == 19113 { 5 } else { 2 };
                g.object_mut(x).unwrap().x_value = Some(n);
                g.push_to_stack(StackEntry::new(x, A).with_x(n).with_targets(vec![P(B)]));
                resolve(&mut g, &mut dm);
                for y in v {
                    assert_eq!(g.damage_on(y), n / 3);
                }
            }
            19118 => {
                let y = add(&mut g, "Mentor of the Meek", A, BF);
                fund(&mut g, "2");
                enter(&mut g, &c.def, A);
                gather(&mut g, &mut dm, 1);
                resolve(&mut g, &mut dm);
                assert_eq!(g.current_power(token(&g)), Some(5));
                assert!(pending(&mut g).entries.iter().any(|e| e.source == y));
            }
            19142 => {
                let x = permanent(&mut g, c);
                let y = creature(&mut g, "Attacker", 2, 4);
                let land = add(&mut g, "Island", A, BF);
                if alt {
                    add(&mut g, "Island", B, BF);
                }
                attack(&mut g, &[y]);
                ability(&mut g, x, 0, vec![O(y)]);
                // Compare rechecking an Island with and without a controller change.
                let mut h = g.clone();
                if !alt {
                    kill(&mut h, land);
                }
                resolve(&mut h, &mut dm);
                let q = part(&mut h, A, Step::EndCombat);
                put(&mut h, &mut dm, q, usize::from(alt));
                change(&mut g, y, Modification::ChangeController(B));
                assert_eq!(g.current_controller(y), Some(B));
                let still_attacking =
                    ironsmith::combat_state::is_attacking(g.combat.as_ref().unwrap(), y);
                resolve(&mut g, &mut dm);
                let q = part(&mut g, A, Step::EndCombat);
                put(&mut g, &mut dm, q, usize::from(alt && still_attacking));
            }
            19157 => {
                let x = g.create_object_from_definition(&c.def, A, Hand);
                fund(&mut g, "4gw");
                let a = cast(&g, x).unwrap();
                perform(&mut g, a, 2, false, &[]);
                let k = g.object(g.stack[0].object_id).unwrap().stable_id;
                if alt {
                    let t = g.stack[0].object_id;
                    spell(&mut g, &named("Divert Disaster"), B, vec![O(t)]);
                    resolve(&mut g, &mut dm);
                    assert_eq!(g.player(A).unwrap().mana_pool.total(), 0);
                }
                resolve(&mut g, &mut dm);
                let y = g.find_object_by_stable_id(k).unwrap();
                assert!(g.battlefield.contains(&y));
                assert_eq!(g.counter_count(y, PLUS), 4);
            }
            19158 | 19159 => {
                let x = permanent(&mut g, c);
                let y = creature(&mut g, "Enchanted", 2, 2);
                attach(&mut g, x, y);
                add(&mut g, "Forest", B, Hand);
                let dies = c.id == 19158 || alt;
                if dies {
                    kill(&mut g, y);
                } else {
                    g.move_object_by_effect(y, Exile).unwrap();
                }
                dm.targets = vec![P(B)];
                gather(&mut g, &mut dm, usize::from(dies));
                if dies {
                    resolve(&mut g, &mut dm);
                }
                assert_eq!(hand(&g, B), usize::from(!dies));
            }
            19167 => {
                let x = permanent(&mut g, c);
                let y = add(&mut g, "Codie, Vociferous Codex", A, BF);
                g.remove_summoning_sickness(y);
                let z = add(&mut g, "Jayemdae Tome", A, BF);
                library(&mut g, A, 3);
                ability(&mut g, x, 0, vec![]);
                resolve(&mut g, &mut dm);
                fund(&mut g, "4");
                let a = ironsmith::compute_legal_actions(&g, A)
                    .unwrap()
                    .into_iter()
                    .find(|a| matches!(a,LegalAction::ActivateManaAbility{source,..}if *source==y))
                    .unwrap();
                act(&mut g, A, a, &mut dm).unwrap();
                assert!(g.is_tapped(y));
                assert!(g.player(A).unwrap().mana_pool.total() >= 4);
                assert!(g.stack.is_empty());
                gather(&mut g, &mut dm, 0);
                activate(&mut g, z, &mut dm);
                if g.stack.len() == 1 {
                    gather(&mut g, &mut dm, 1);
                }
                assert_eq!(g.stack.len(), 2);
                resolve(&mut g, &mut dm);
                resolve(&mut g, &mut dm);
                resolve(&mut g, &mut dm);
                assert_eq!(hand(&g, A), 2);
            }
            19180 => {
                permanent(&mut g, c);
                let x = add(&mut g, "Grizzly Bears", B, BF);
                let q = part(&mut g, B, Step::Upkeep);
                put(&mut g, &mut dm, q, 1);
                assert!(g.stack[0].targets.is_empty());
                let y = add(&mut g, "Elite Vanguard", B, BF);
                dm.ids = vec![y];
                resolve(&mut g, &mut dm);
                assert!(g.battlefield.contains(&x) && !g.battlefield.contains(&y));
                assert!(dm.order.contains(&B));
            }
            19181 => {
                let x = permanent(&mut g, c);
                let y = add(&mut g, "Dwarven Miner", A, BF);
                let q = attack(&mut g, &[x]);
                put(&mut g, &mut dm, q, 1);
                if alt {
                    kill(&mut g, y);
                } else {
                    add(&mut g, "Dwarven Miner", A, BF);
                }
                resolve(&mut g, &mut dm);
                assert_eq!(g.player(B).unwrap().life, if alt { 19 } else { 17 });
            }
            19199 => {
                let x = permanent(&mut g, c);
                let t = creature(&mut g, "Attacker", 3, 3);
                let y = creature(&mut g, "Other", 2, 2);
                g.add_counters(x, CounterType::Quest, 1).unwrap();
                let q = attack(&mut g, &[t]);
                put(&mut g, &mut dm, q, 0);
                g.untap(t);
                g.combat = None;
                let q = attack(&mut g, &[t, y]);
                put(&mut g, &mut dm, q, 1);
                if alt {
                    kill(&mut g, y);
                }
                resolve(&mut g, &mut dm);
                assert_eq!(
                    g.counter_count(x, CounterType::Quest),
                    if alt { 1 } else { 2 }
                );
            }
            _ => unreachable!(),
        }
    }
}
fn late(c: &Case) {
    for alt in [false, true] {
        let (mut g, mut dm) = setup(c);
        match c.id {
            19218 => {
                let x = permanent(&mut g, c);
                let t = creature(&mut g, "Receiver", 1, 1);
                for i in 0..2 {
                    play(
                        &mut g,
                        Effect::plus_one_counters(2, ChooseSpec::SpecificObject(t)),
                    );
                    let mut q = pending(&mut g);
                    q.entries.retain(|e| e.source == x);
                    put(&mut g, &mut dm, q, usize::from(i == 0 || alt));
                    if i == 0 || alt {
                        dm.no = i == 0 && alt;
                        resolve(&mut g, &mut dm);
                    }
                }
                assert_eq!(g.player(A).unwrap().life, 22);
            }
            19250 => {
                let mut g = three();
                let mut ids = vec![];
                for p in [A, B, C] {
                    for _ in 0..2 {
                        ids.push(add(&mut g, "Forest", p, BF));
                    }
                }
                g.force_next_die_roll(if alt { 10 } else { 1 });
                enter(&mut g, &c.def, A);
                gather(&mut g, &mut dm, 1);
                dm.ids = vec![ids[0], ids[2], ids[4]];
                dm.order.clear();
                resolve(&mut g, &mut dm);
                assert_eq!(dm.order, if alt { vec![B, C] } else { vec![A, B, C] });
                for (i, id) in ids.iter().enumerate() {
                    assert_eq!(g.battlefield.contains(id), i % 2 == 1 || (i == 0 && alt));
                }
            }
            19261 => {
                let t = add(&mut g, "Forest", A, BF);
                let y = add(&mut g, "Island", A, Library);
                let k = g.object(y).unwrap().stable_id;
                enter(&mut g, &c.def, A);
                dm.targets = vec![O(t)];
                gather(&mut g, &mut dm, 1);
                assert_eq!(g.stack[0].targets, vec![O(t)]);
                assert!(!dm.legal.contains(&O(y)));
                dm.ids = vec![y];
                resolve(&mut g, &mut dm);
                let z = g.find_object_by_stable_id(k).unwrap();
                assert!(g.battlefield.contains(&z) && g.is_tapped(z) && !g.current_is_creature(z));
                assert_eq!(g.counter_count(t, PLUS), 2);
            }
            19303 => {
                if alt {
                    add(&mut g, "Glorious Anthem", A, BF);
                }
                let t = add(&mut g, "Hill Giant", B, BF);
                let y = add(&mut g, "Grizzly Bears", B, BF);
                let x = enter(&mut g, &c.def, A);
                dm.targets = vec![O(if alt { t } else { y })];
                gather(&mut g, &mut dm, 1);
                assert_eq!(dm.legal.contains(&O(t)), alt);
                g.add_counters(x, PLUS, 2).unwrap();
                assert_eq!(g.stack[0].targets, dm.targets);
            }
            19334 => {
                let x = permanent(&mut g, c);
                let t = add(&mut g, "Grizzly Bears", B, GY);
                dm.targets = vec![O(t)];
                if !alt {
                    g.tap(x);
                }
                activate(&mut g, x, &mut dm);
                if alt {
                    g.tap(x);
                } else {
                    g.untap(x);
                }
                resolve(&mut g, &mut dm);
                assert_eq!(g.exile.len(), usize::from(alt));
                assert!(!g.is_tapped(x));
            }
            19335 => {
                permanent(&mut g, c);
                let p = if alt { A } else { B };
                let t = add(&mut g, "Lightning Bolt", p, Hand);
                g.player_mut(p)
                    .unwrap()
                    .mana_pool
                    .add(ironsmith::ManaSymbol::Red, 1);
                g.turn.priority_player = Some(p);
                dm.targets = vec![P(B)];
                let a = ironsmith::compute_legal_actions(&g, p)
                    .unwrap()
                    .into_iter()
                    .find(|a| matches!(a,LegalAction::CastSpell{spell_id,..}if *spell_id==t))
                    .unwrap();
                act(&mut g, p, a, &mut dm).unwrap();
                assert_eq!(g.stack.len(), 2);
                resolve(&mut g, &mut dm);
                assert_eq!(g.player(A).unwrap().life, 19);
            }
            19340 => {
                let s = put_down(&mut g, &c.def);
                let y = add(&mut g, "Grizzly Bears", B, GY);
                let z = add(&mut g, "Hill Giant", B, GY);
                let a = cast(&g, s).unwrap();
                perform(&mut g, a, 0, false, &[O(y), O(z)]);
                assert_eq!(g.stack[0].targets, vec![O(y), O(z)]);
                if alt {
                    g.move_object_by_effect(z, Hand).unwrap();
                }
                resolve(&mut g, &mut dm);
                assert_eq!(g.exile.len(), if alt { 1 } else { 2 });
            }
            19351 => {
                let x = permanent(&mut g, c);
                g.force_next_die_roll(4);
                ability(&mut g, x, 1, vec![]);
                dm.no = alt;
                resolve(&mut g, &mut dm);
                assert_eq!(g.current_is_creature(x), !alt);
                if alt {
                    assert!(g.stack.is_empty());
                    g.force_next_die_roll(2);
                    ability(&mut g, x, 1, vec![]);
                    dm.no = false;
                    resolve(&mut g, &mut dm);
                }
                assert_eq!(g.calculated_power(x), Some(if alt { 2 } else { 4 }));
            }
            19357 | 19361 => {
                g.record_completed_dungeon(A, "Lost Mine of Phandelver");
                g.next_turn();
                g.next_turn();
                permanent(&mut g, c);
                let t = creature(&mut g, "Subject", 2, 2);
                change(
                    &mut g,
                    t,
                    Modification::SetPowerToughness {
                        power: 5.into(),
                        toughness: 5.into(),
                        sublayer: ironsmith::continuous::PtSublayer::Setting,
                    },
                );
                if alt {
                    g.add_counters(t, PLUS, 1).unwrap();
                    change(
                        &mut g,
                        t,
                        Modification::ModifyPowerToughness {
                            power: 2,
                            toughness: 2,
                        },
                    );
                }
                let q = part(&mut g, A, Step::BeginCombat);
                dm.targets = vec![O(t)];
                put(&mut g, &mut dm, q, 1);
                resolve(&mut g, &mut dm);
                assert!(g.current_has_subtype(t, Subtype::Bird));
                assert!(g.object_has_ability(t, &StaticAbility::flying()));
                assert_eq!(g.calculated_power(t), Some(if alt { 4 } else { 1 }));
            }
            19382 | 19383 => {
                let x = permanent(&mut g, c);
                let y = add(&mut g, "Elvish Visionary", B, BF);
                add(&mut g, "Soul Warden", A, BF);
                library(&mut g, A, 2);
                fund(&mut g, "4");
                dm.targets = vec![O(y)];
                dm.ids = vec![y];
                activate(&mut g, x, &mut dm);
                dm.targets.clear();
                dm.ids.clear();
                resolve(&mut g, &mut dm);
                let z = token(&g);
                assert!(g.object_has_ability(z, &StaticAbility::haste()));
                gather(&mut g, &mut dm, 2);
                resolve(&mut g, &mut dm);
                resolve(&mut g, &mut dm);
                assert_eq!(hand(&g, A), 1);
                assert_eq!(g.player(A).unwrap().life, 21);
                if c.id == 19383 {
                    let q = part(&mut g, A, Step::End);
                    put(&mut g, &mut dm, q, 1);
                    let t = put_down(&mut g, &named("Stifle"));
                    cast_now(&mut g, t, &mut dm);
                    resolve(&mut g, &mut dm);
                    assert!(g.stack.is_empty());
                    ironsmith::turn::execute_cleanup_step(&mut g);
                    assert!(g.battlefield.contains(&z));
                    assert!(!g.object_has_ability(z, &StaticAbility::haste()));
                }
            }
            _ => unreachable!(),
        }
    }
}
pub(super) fn run(c: &Case) {
    match c.id {
        ..=18902 => early(c),
        18972..=19199 => middle(c),
        _ => late(c),
    }
}
