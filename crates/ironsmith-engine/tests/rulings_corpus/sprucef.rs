//! Urborg, Urgent Necropsy and the V cards through Viridian Corrupter.
use super::*;
use ironsmith::{
    AbilityKind, AttackTarget as At, AttackerDeclaration, CombatState, DecisionMaker, StackEntry,
    StaticAbility as S, Step, Target, TriggerQueue, Until,
    combat_state::declare_blockers,
    continuous::{ContinuousEffect, EffectTarget, Modification},
    decision::{BlockerDeclaration, SelectFirstDecisionMaker as First},
    decisions::context::{BooleanContext, TargetsContext},
    game_loop::{
        apply_attacker_declarations_with_dm, apply_multiplayer_blocker_declarations,
        put_triggers_on_stack_with_dm, resolve_stack_entry_with,
    },
    object::AttachmentTarget,
};
fn named(name: &str) -> CardDefinition {
    super::subject(&json!({"route":name.to_lowercase().split(|c:char|!c.is_ascii_alphanumeric()).filter(|x|!x.is_empty()).collect::<Vec<_>>().join("-"),"faces":[name]})).remove(0)
}
fn place(g: &mut GameState, p: PlayerId, d: &CardDefinition) -> ObjectId {
    let x = g.create_object_from_definition(d, p, Zone::Battlefield);
    g.remove_summoning_sickness(x);
    x
}
fn unit() -> CardDefinition {
    CardDefinitionBuilder::new(CardId::new(), "Witness")
        .card_types(vec![CardType::Creature])
        .power_toughness(PowerToughness::fixed(3, 4))
        .build()
}
fn body(g: &mut GameState, p: PlayerId) -> ObjectId {
    place(g, p, &unit())
}
fn grant(g: &mut GameState, x: ObjectId, s: S) {
    let src = g.new_object_id();
    g.effect_store.continuous_effects.add_effect(
        ContinuousEffect::new(
            src,
            A,
            EffectTarget::Specific(x),
            Modification::AddAbility(s),
        )
        .until(Until::EndOfTurn),
    );
    g.refresh_continuous_state().unwrap();
}
struct Choose(bool, Option<ObjectId>);
impl DecisionMaker for Choose {
    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        self.0 && c.can_accept
    }
    fn decide_targets(&mut self, g: &GameState, c: &TargetsContext) -> Vec<Target> {
        if let Some(t) = self.1 {
            assert!(c.requirements[0].legal_targets.contains(&Target::Object(t)));
            vec![Target::Object(t)]
        } else {
            First.decide_targets(g, c)
        }
    }
}
// Choose a legal card even for a "may" search. The default picks the minimum (often zero).
fn resolve(g: &mut GameState, yes: bool) {
    resolve_stack_entry_with(g, &mut Choose(yes, None))
        .unwrap()
        .expect_complete();
    g.refresh_continuous_state().unwrap();
}
fn entry(g: &GameState, s: ObjectId, activated: bool, n: usize, ts: Vec<Target>) -> StackEntry {
    let (i, es) = g
        .current_abilities(s)
        .unwrap()
        .into_iter()
        .enumerate()
        .filter_map(|(i, a)| match a.kind {
            AbilityKind::Activated(a) if activated => Some((i, a.effects)),
            AbilityKind::Triggered(a) if !activated => Some((i, a.effects)),
            _ => None,
        })
        .nth(n)
        .expect("printed ability");
    let obj = g.object(s).unwrap();
    StackEntry::ability(s, g.current_controller(s).unwrap(), es)
        .with_ability_index(i)
        .with_source_info(obj.stable_id, obj.name.to_string())
        .with_targets(ts)
}
fn stage(g: &mut GameState, s: ObjectId, act: bool, n: usize, ts: Vec<Target>) {
    let e = entry(g, s, act, n, ts);
    g.push_to_stack(e);
    resolve(g, true);
}
fn spell(g: &mut GameState, d: &CardDefinition, p: PlayerId, ts: Vec<Target>) {
    let s = g.create_object_from_definition(d, p, Zone::Stack);
    g.push_to_stack(StackEntry::new(s, p).with_targets(ts));
    resolve(g, true)
}
fn attack(g: &mut GameState, pairs: &[(ObjectId, At)]) -> Result<TriggerQueue, String> {
    g.turn.phase = Phase::Combat;
    g.turn.step = Some(Step::DeclareAttackers);
    g.mark_combat_phase_started();
    g.refresh_continuous_state().unwrap();
    let mut co = CombatState::default();
    let mut q = TriggerQueue::new();
    let ds = pairs
        .iter()
        .map(|(x, t)| AttackerDeclaration {
            creature: *x,
            target: t.clone(),
        })
        .collect::<Vec<_>>();
    apply_attacker_declarations_with_dm(g, &mut co, &mut q, &ds, &mut Choose(true, None))
        .map_err(|e| format!("{e:?}"))?;
    g.combat = Some(co);
    g.refresh_continuous_state().unwrap();
    Ok(q)
}
fn start(g: &mut GameState, xs: &[ObjectId]) -> TriggerQueue {
    attack(
        g,
        &xs.iter().map(|&x| (x, At::Player(B))).collect::<Vec<_>>(),
    )
    .unwrap()
}
fn trig(g: &mut GameState, mut q: TriggerQueue, s: ObjectId, t: Option<ObjectId>, n: usize) {
    q.entries.retain(|e| e.source == s);
    assert_eq!(q.entries.len(), n);
    put_triggers_on_stack_with_dm(g, &mut q, &mut Choose(true, t)).unwrap();
    assert_eq!(g.stack.len(), n);
}
fn legal(g: &GameState, ds: &[(ObjectId, ObjectId)]) -> bool {
    let mut h = g.clone();
    h.turn.step = Some(Step::DeclareBlockers);
    let mut co = h.combat.take().unwrap();
    h.combat = Some(co.clone());
    declare_blockers(&h, &mut co, ds.to_vec()).is_ok()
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
    assert!(combat.block_declaration_complete);
    g.combat = Some(combat);
    q
}
use ironsmith::{CardType as T, Subtype};
fn attach(g: &mut GameState, s: ObjectId, x: ObjectId) {
    assert!(g.attach_object_to_target(s, AttachmentTarget::Object(x)));
    g.refresh_continuous_state().unwrap();
}
fn change(g: &mut GameState, x: ObjectId, m: Modification) {
    let src = g.new_object_id();
    g.effect_store.continuous_effects.add_effect(
        ContinuousEffect::new(src, A, EffectTarget::Specific(x), m).until(Until::EndOfTurn),
    );
    g.refresh_continuous_state().unwrap();
}
fn power(g: &GameState, x: ObjectId) -> i32 {
    g.current_power(x).unwrap()
}
fn drain(g: &mut GameState) -> TriggerQueue {
    let mut q = TriggerQueue::new();
    ironsmith::game_loop::try_drain_pending_trigger_events(g, &mut q).unwrap();
    q
}
fn last(g: &mut GameState, s: ObjectId, ts: Vec<Target>) {
    let n = g
        .current_abilities(s)
        .unwrap()
        .into_iter()
        .filter(|a| matches!(a.kind, AbilityKind::Activated(_)))
        .count();
    stage(g, s, true, n - 1, ts);
}
fn damage(g: &mut GameState) -> TriggerQueue {
    g.turn.step = Some(Step::CombatDamage);
    let co = g.combat.clone().unwrap();
    let ev = ironsmith::execute_combat_damage_step(g, &co, false);
    let mut q = TriggerQueue::new();
    ironsmith::queue_combat_damage_triggers(g, &ev, &mut q);
    q
}
use super::myriad::{act, fund};
use Zone::{Battlefield as F, Exile as X, Graveyard as G, Hand as H, Library as L};
use ironsmith::{ChooseSpec, Effect, LegalAction};
const PLUS: CounterType = CounterType::PlusOnePlusOne;
fn offer(g: &GameState, x: ObjectId) -> Option<LegalAction> {
    ironsmith::compute_legal_actions(g, A)
        .unwrap()
        .into_iter()
        .find(|a| matches!(a,LegalAction::CastSpell{spell_id,..} if *spell_id==x))
}
fn options(g: &GameState, x: ObjectId) -> Vec<LegalAction> {
    ironsmith::compute_legal_actions(g, A)
        .unwrap()
        .into_iter()
        .filter(|a| matches!(a,LegalAction::ActivateAbility{source,..}if *source==x))
        .collect()
}
fn enter(g: &mut GameState, c: &Case, p: PlayerId) -> ObjectId {
    let x = g.create_object_from_definition(&c.def, p, H);
    g.move_object_by_effect(x, F).unwrap()
}
fn step(g: &mut GameState, up: bool) -> TriggerQueue {
    g.turn.phase = if up { Phase::Beginning } else { Phase::Ending };
    g.turn.step = Some(if up { Step::Upkeep } else { Step::End });
    let mut q = TriggerQueue::new();
    ironsmith::generate_and_queue_step_triggers(g, &mut q);
    q
}
fn resolve_event(g: &mut GameState, s: ObjectId) {
    let q = drain(g);
    trig(g, q, s, None, 1);
    resolve(g, true);
}
use ironsmith::{
    EffectContext, EffectExecutor,
    decisions::context::{OrderContext, SelectObjectsContext, SelectOptionsContext},
    effects::{DealDamageEffect, DestroyEffect},
};
fn kill(g: &mut GameState, x: ObjectId) {
    DestroyEffect::with_spec(ChooseSpec::SpecificObject(x))
        .execute(g, &mut EffectContext::new_default(x, A))
        .unwrap();
}
fn hit(g: &mut GameState, s: ObjectId, x: ObjectId, n: i32) {
    DealDamageEffect::new(n, ChooseSpec::SpecificObject(x))
        .execute(g, &mut EffectContext::new_default(s, A))
        .unwrap();
}
fn card(g: &mut GameState, name: &str, p: PlayerId, z: Zone) -> ObjectId {
    g.create_object_from_definition(&named(name), p, z)
}
fn hand(g: &GameState) -> usize {
    g.player(A).unwrap().hand.len()
}
fn front(g: &mut GameState, c: &Case) -> ObjectId {
    place(g, A, &c.def)
}
fn push(g: &mut GameState, d: &CardDefinition, ts: Vec<Target>) -> ObjectId {
    let x = g.create_object_from_definition(d, A, Zone::Stack);
    g.push_to_stack(StackEntry::new(x, A).with_targets(ts));
    x
}
fn activate(g: &mut GameState, x: ObjectId) {
    let a = options(g, x)
        .into_iter()
        .next()
        .expect("payable activation");
    act(g, A, a, &mut First).unwrap();
}
#[derive(Default)]
struct Select {
    target: Option<ObjectId>,
    chooser: Option<PlayerId>,
    reverse: bool,
    orders: usize,
}
impl DecisionMaker for Select {
    fn decide_proliferate(
        &mut self,
        _: &GameState,
        c: &ironsmith::decisions::context::ProliferateContext,
    ) -> ironsmith::decisions::specs::ProliferateResponse {
        ironsmith::decisions::specs::ProliferateResponse {
            permanents: c.eligible_permanents.iter().map(|e| e.0).collect(),
            players: vec![],
        }
    }
    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        c.can_accept && !self.reverse
    }
    fn decide_options(&mut self, g: &GameState, c: &SelectOptionsContext) -> Vec<usize> {
        if let Some(t) = self.target
            && c.options.iter().any(|o| o.description == "Don't copy")
            && let Some(o) = c.options.iter().find(|o| o.legal && o.object_id == Some(t))
        {
            return vec![o.index];
        }
        if self.reverse && c.min == 1 {
            if let Some(x) = c.options.iter().rev().find(|o| o.legal) {
                return vec![x.index];
            }
        }
        First.decide_options(g, c)
    }
    fn decide_objects(&mut self, g: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
        self.chooser = Some(c.player);
        if let Some(x) = self.target {
            if c.candidates.iter().any(|t| t.id == x && t.legal) {
                return vec![x];
            }
        }
        First.decide_objects(g, c)
    }
    fn decide_targets(&mut self, g: &GameState, c: &TargetsContext) -> Vec<Target> {
        if let Some(x) = self.target {
            if c.requirements
                .iter()
                .any(|r| r.legal_targets.contains(&Target::Object(x)))
            {
                return vec![Target::Object(x)];
            }
        }
        First.decide_targets(g, c)
    }
    fn decide_order(&mut self, g: &GameState, c: &OrderContext) -> Vec<ObjectId> {
        self.orders += 1;
        self.chooser = Some(c.player);
        let mut ids = First.decide_order(g, c);
        if self.reverse {
            ids.reverse();
        }
        ids
    }
}
fn pick(g: &mut GameState, dm: &mut Select) {
    resolve_stack_entry_with(g, dm).unwrap().expect_complete();
}
fn tokens(g: &GameState, t: Subtype) -> usize {
    g.battlefield
        .iter()
        .filter(|&&x| {
            g.current_has_subtype(x, t) && g.object(x).unwrap().kind == ironsmith::ObjectKind::Token
        })
        .count()
}
const C: PlayerId = PlayerId(2);
fn three() -> GameState {
    let mut g = GameState::new(vec!["A".into(), "B".into(), "C".into()], 20);
    g.turn.active_player = A;
    g.turn.priority_player = Some(A);
    g.turn.turn_number = 2;
    g.turn.phase = Phase::FirstMain;
    g.turn.step = None;
    g
}
fn stock(g: &mut GameState, p: PlayerId, n: usize) {
    for _ in 0..n {
        g.create_object_from_definition(&unit(), p, L);
    }
}
fn gather(g: &mut GameState) -> TriggerQueue {
    let mut q = TriggerQueue::new();
    ironsmith::game_loop::check_and_apply_sbas(g, &mut q).unwrap();
    ironsmith::game_loop::try_drain_pending_trigger_events(g, &mut q).unwrap();
    q
}
fn stack(g: &mut GameState, mut q: TriggerQueue) {
    put_triggers_on_stack_with_dm(g, &mut q, &mut First).unwrap();
}
fn run_effect(g: &mut GameState, s: ObjectId, p: PlayerId, e: Effect) {
    g.push_to_stack(StackEntry::ability(s, p, vec![e]));
    resolve(g, true);
}
fn mana(g: &mut GameState, d: &CardDefinition) {
    for p in d.card.mana_cost.as_ref().unwrap().pips() {
        let pool = &mut g.player_mut(A).unwrap().mana_pool;
        match p[0] {
            ironsmith::ManaSymbol::Generic(n) => {
                pool.add(ironsmith::ManaSymbol::Colorless, n as u32)
            }
            ironsmith::ManaSymbol::X => {}
            s => pool.add(s, 1),
        }
    }
}
fn cast(g: &mut GameState, d: &CardDefinition) {
    let id = g.create_object_from_definition(d, A, H);
    mana(g, d);
    let a = offer(g, id).unwrap();
    act(g, A, a, &mut First).unwrap();
}
fn cast_event(g: &mut GameState, id: ObjectId) {
    let event = ironsmith::TriggerEvent::new(
        ironsmith::events::SpellCastEvent::from_completed_cast(id, A, H, g),
        Default::default(),
    );
    g.queue_trigger_event(event.provenance(), event);
    let q = drain(g);
    stack(g, q);
}
use Target::{Object as O, Player as P};
use ironsmith::effects::{ApplyContinuousEffect, RuntimeModification};
fn copy_as(g: &mut GameState, id: ObjectId, other: ObjectId) {
    let e = Effect::new(ApplyContinuousEffect::new_runtime(
        EffectTarget::Specific(id),
        RuntimeModification::CopyOf {
            source: ChooseSpec::SpecificObject(other),
            preserve_source_abilities: true,
            name_override: None,
            name_override_surface: None,
            add_supertypes: vec![],
            copy_exception_surface: None,
        },
        Until::EndOfTurn,
    ));
    g.push_to_stack(StackEntry::ability(id, A, vec![e]));
    resolve(g, true);
    assert_eq!(g.current_name(id), g.current_name(other));
}

use ironsmith::{
    PriorityLoopState, PriorityResponse, TurnRunner, TurnRunnerState as R,
    decision::GameProgress,
    decisions::context::DecisionContext,
    game_loop::{
        CastStage, apply_decision_context_with_dm as auto,
        apply_priority_response_with_dm as answer,
    },
};
fn state(c: &Case) {
    for yes in [false, true] {
        let mut g = game();
        match c.id {
            71712 => {
                let s = front(&mut g, c);
                let x = body(&mut g, A);
                grant(&mut g, x, S::first_strike());
                start(&mut g, &[x]);
                block(&mut g, &[]);
                let mut r = TurnRunner::from_state_for_sync(R::DeclareBlockersPriority);
                let mut q = TriggerQueue::new();
                for st in [
                    R::CombatDamageFirstStrikePriority,
                    R::CombatDamageRegularPriority,
                ] {
                    for _ in 0..15 {
                        if r.state().sync_name() == st.sync_name() {
                            break;
                        }
                        r.advance(&mut g, &mut q).unwrap();
                    }
                    assert_eq!(r.state().sync_name(), st.sync_name());
                    assert_eq!(g.player(B).unwrap().life, 17);
                    if matches!(st, R::CombatDamageFirstStrikePriority) && yes {
                        last(&mut g, s, vec![O(x)]);
                        assert!(!g.object_has_ability(x, &S::first_strike()));
                    }
                }
            }
            71764 => {
                let t = card(&mut g, "Grizzly Bears", B, F);
                let replacement = card(&mut g, "Hill Giant", B, H);
                let evidence = card(&mut g, "Grizzly Bears", A, G);
                card(&mut g, "Forest", A, G);
                let id = g.create_object_from_definition(&c.def, A, H);
                mana(&mut g, &c.def);
                let a = offer(&g, id).unwrap();
                let mut q = TriggerQueue::new();
                let mut state = PriorityLoopState::new(g.players_in_game());
                let mut out = answer(
                    &mut g,
                    &mut q,
                    &mut state,
                    &PriorityResponse::PriorityAction(a),
                    &mut First,
                )
                .unwrap();
                let mut locked = false;
                for _ in 0..32 {
                    let Some(p) = state.pending_cast.as_ref() else {
                        break;
                    };
                    if !locked
                        && matches!(
                            p.stage,
                            CastStage::ChoosingNextCost
                                | CastStage::ProcessingCosts
                                | CastStage::ChoosingCardCost
                                | CastStage::PayingMana
                        )
                    {
                        locked = true;
                        if yes {
                            let mv = g.object(replacement).unwrap().mana_cost.clone();
                            g.object_mut(t).unwrap().mana_cost = mv;
                            g.refresh_continuous_state().unwrap();
                        }
                    }
                    let GameProgress::NeedsDecisionCtx(ctx) = out else {
                        panic!("no cost decision")
                    };
                    out = if matches!(&ctx, DecisionContext::Targets(_)) {
                        answer(
                            &mut g,
                            &mut q,
                            &mut state,
                            &PriorityResponse::Targets(vec![O(t)]),
                            &mut First,
                        )
                    } else {
                        auto(
                            &mut g,
                            &mut q,
                            &mut state,
                            &ctx,
                            &mut Select {
                                target: Some(evidence),
                                ..Default::default()
                            },
                        )
                    }
                    .unwrap();
                }
                assert!(locked && state.pending_cast.is_none());
                assert_eq!(g.exile.len(), 1);
                assert_eq!(g.stack[0].targets, vec![O(t)]);
                resolve(&mut g, true);
                assert!(!g.battlefield.contains(&t));
            }
            72350 => {
                let s = front(&mut g, c);
                let x = body(&mut g, A);
                if yes {
                    copy_as(&mut g, s, x);
                }
                kill(&mut g, s);
                resolve_event(&mut g, s);
                let t = token(&g);
                assert!(g.current_has_card_type(t, T::Artifact));
                assert_eq!(
                    g.current_name(t).unwrap(),
                    if yes { "Witness" } else { "Vaultborn Tyrant" }
                );
            }
            72367 => {
                let s = front(&mut g, c);
                let y = body(&mut g, B);
                for _ in 0..1 + yes as usize {
                    last(&mut g, s, vec![]);
                }
                start(&mut g, &[s]);
                block(&mut g, &[(y, s)]);
                damage(&mut g);
                gather(&mut g);
                assert!(!g.battlefield.contains(&y));
            }
            72380 => {
                if yes {
                    body(&mut g, A);
                }
                let s = enter(&mut g, c, A);
                let q = drain(&mut g);
                trig(&mut g, q, s, Some(s), 1);
                resolve(&mut g, true);
                assert_eq!(g.player(A).unwrap().library.len(), 1);
                assert_eq!(g.battlefield.len(), yes as usize);
            }
            72387 => {
                let s = front(&mut g, c);
                let x = card(&mut g, "Sol Ring", B, F);
                let q = step(&mut g, true);
                trig(&mut g, q, s, Some(x), 1);
                resolve(&mut g, yes);
                assert_eq!(g.counter_count(x, CounterType::Charge), yes as u32);
            }
            _ => unreachable!(),
        }
    }
}
fn token(g: &GameState) -> ObjectId {
    *g.battlefield
        .iter()
        .find(|&&x| g.object(x).unwrap().kind == ironsmith::ObjectKind::Token)
        .unwrap()
}
fn setbase(g: &mut GameState, x: ObjectId, p: i32, t: i32) {
    change(
        g,
        x,
        Modification::SetPowerToughness {
            power: p.into(),
            toughness: t.into(),
            sublayer: ironsmith::continuous::PtSublayer::Setting,
        },
    );
}
fn dice(c: &Case) {
    use ironsmith::{PlanarCardKind, PlayerFilter, events::other::DieRolledEvent};
    for yes in [false, true] {
        let mut g = game();
        match c.id {
            72394 | 72396 | 72402 | 72403 => {
                if c.id == 72402 {
                    // Two separate roll instructions each get an extra die and ignore their own lowest.
                    card(&mut g, "Pixie Guide", A, F);
                    for n in [1, 2, 4, 5] {
                        g.force_next_die_roll(n);
                    }
                } else {
                    g.force_next_die_roll(2);
                    g.force_next_die_roll(5);
                }
                let h = push(&mut g, &c.def, vec![]);
                let k = g.object(h).unwrap().stable_id;
                resolve(&mut g, false);
                let s = g.find_object_by_stable_id(k).unwrap();
                assert_eq!((power(&g, s), g.current_toughness(s)), (2, Some(5)));
                assert_eq!(g.turn_store.turn_history.completed_die_roll_count(A), 2);
                let n = if c.id == 72396 {
                    setbase(&mut g, s, 9, 10);
                    9
                } else {
                    2
                };
                if c.id == 72402 {
                    g.force_next_die_roll(1);
                }
                g.force_next_die_roll(3);
                let out = ironsmith::effects::execute_effect(
                    &mut g,
                    &Effect::roll_die(6, PlayerFilter::You),
                    &mut EffectContext::new(s, A, &mut Choose(yes, None)),
                )
                .unwrap();
                let d = out
                    .events
                    .iter()
                    .find_map(|e| e.downcast::<DieRolledEvent>())
                    .unwrap();
                if yes {
                    assert_eq!(d.result, n as u32);
                    assert_eq!(power(&g, s), 3);
                } else {
                    assert_eq!(d.result, 3);
                    assert_eq!(power(&g, s), n);
                }
            }
            72848 | 72849 | 72850 => {
                let s = front(&mut g, c);
                if c.id == 72850 && yes {
                    let deck = |p: &str| {
                        (0..10)
                            .map(|i| {
                                (
                                    CardDefinitionBuilder::new(
                                        CardId::new(),
                                        format!("{p} Plane {i}"),
                                    )
                                    .card_types(vec![CardType::Sorcery])
                                    .build(),
                                    PlanarCardKind::Plane,
                                )
                            })
                            .collect::<Vec<_>>()
                    };
                    g.enable_planechase(vec![(A, deck("A")), (B, deck("B"))])
                        .unwrap();
                    g.reveal_starting_plane().unwrap();
                    g.force_next_die_roll(3);
                    g.roll_planar_die(A, false).unwrap();
                } else {
                    if c.id == 72848 && yes {
                        card(&mut g, "Pixie Guide", A, F);
                    }
                    if c.id == 72849 && yes {
                        grant(
                            &mut g,
                            s,
                            S::die_roll_result_adjustment(PlayerFilter::You, 1, 1, true, "Adjust"),
                        );
                    }
                    g.force_next_die_roll(2);
                    g.force_next_die_roll(5);
                    struct Raise;
                    impl DecisionMaker for Raise {
                        fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
                            c.can_accept
                        }
                        fn decide_options(
                            &mut self,
                            _: &GameState,
                            c: &SelectOptionsContext,
                        ) -> Vec<usize> {
                            vec![
                                c.options
                                    .iter()
                                    .find(|o| {
                                        o.legal
                                            && matches!(
                                                o.description.as_str(),
                                                "Increase" | "Confirm payment"
                                            )
                                    })
                                    .or_else(|| c.options.iter().find(|o| o.legal))
                                    .unwrap()
                                    .index,
                            ]
                        }
                    }
                    g.push_to_stack(StackEntry::ability(
                        s,
                        A,
                        vec![Effect::roll_die(6, PlayerFilter::You)],
                    ));
                    resolve_stack_entry_with(&mut g, &mut Raise)
                        .unwrap()
                        .expect_complete();
                }
                let q = drain(&mut g);
                stack(&mut g, q);
                while !g.stack.is_empty() {
                    resolve(&mut g, true);
                }
                assert_eq!(
                    g.counter_count(s, CounterType::Charge),
                    if !yes {
                        2
                    } else if c.id == 72848 {
                        5
                    } else if c.id == 72849 {
                        3
                    } else {
                        0
                    }
                );
            }
            _ => unreachable!(),
        }
    }
}
fn part(g: &mut GameState, st: Step) -> TriggerQueue {
    g.turn.phase = Phase::Combat;
    g.turn.step = Some(st);
    let mut q = TriggerQueue::new();
    ironsmith::generate_and_queue_step_triggers(g, &mut q);
    q
}
fn veiled(c: &Case) {
    for yes in [false, true] {
        let mut g = game();
        match c.id {
            72420 | 72426 => {
                let s = (c.id == 72426).then(|| front(&mut g, c));
                stock(&mut g, A, 3);
                for _ in 0..if c.id == 72420 { 2 } else { 1 } {
                    let t = card(
                        &mut g,
                        if c.id == 72426 || yes {
                            "Dark Ritual"
                        } else {
                            "Giant Growth"
                        },
                        B,
                        H,
                    );
                    if c.id == 72420 && !yes {
                        body(&mut g, B);
                    }
                    g.turn.priority_player = Some(B);
                    g.player_mut(B).unwrap().mana_pool.add(
                        if c.id == 72426 || yes {
                            ironsmith::ManaSymbol::Black
                        } else {
                            ironsmith::ManaSymbol::Green
                        },
                        1,
                    );
                    let a = ironsmith::compute_legal_actions(&g, B)
                        .unwrap()
                        .into_iter()
                        .find(|a| matches!(a,LegalAction::CastSpell{spell_id,..}if *spell_id==t))
                        .unwrap();
                    act(&mut g, B, a, &mut First).unwrap();
                    let q = drain(&mut g);
                    stack(&mut g, q);
                    while !g.stack.is_empty() {
                        resolve(&mut g, true);
                    }
                }
                if let Some(s) = s {
                    assert_eq!(power(&g, s), 3);
                    let q = step(&mut g, true);
                    trig(&mut g, q, s, None, 1);
                    fund(&mut g, "1u");
                    resolve(&mut g, yes);
                    assert_eq!(g.battlefield.contains(&s), yes);
                } else {
                    spell(&mut g, &c.def, A, vec![]);
                    assert_eq!(hand(&g), yes as usize);
                }
            }
            72442 => {
                for p in [A, B] {
                    card(&mut g, "Forest", p, H);
                    stock(&mut g, p, 3);
                }
                if !yes {
                    card(&mut g, "Forest", A, H);
                }
                let s = front(&mut g, c);
                let mut es = vec![Effect::discard(1), Effect::draw(1)];
                g.push_to_stack(StackEntry::ability(s, A, std::mem::take(&mut es)));
                resolve(&mut g, true);
                assert!(hand(&g) > 0);
                let q = gather(&mut g);
                trig(&mut g, q, s, None, yes as usize);
                if yes {
                    resolve(&mut g, true);
                }
                assert_eq!(g.current_has_card_type(s, T::Creature), yes);
            }
            72453 => {
                let s = g.create_object_from_definition(&c.def, A, X);
                g.add_counters(s, CounterType::Time, 1).unwrap();
                if yes {
                    let (_, event) = g
                        .remove_counters(s, CounterType::Time, 1, None, None)
                        .unwrap();
                    let mut q = TriggerQueue::new();
                    q.entries.extend(ironsmith::check_triggers(&g, &event));
                    assert_eq!(q.entries.len(), 2);
                    stack(&mut g, q);
                    while !g.stack.is_empty() {
                        resolve(&mut g, false);
                    }
                }
                let x = body(&mut g, A);
                let y = body(&mut g, B);
                start(&mut g, &[x]);
                assert_eq!(legal(&g, &[(y, x)]), !yes);
            }
            72481 => {
                let s = front(&mut g, c);
                for _ in 0..2 {
                    card(&mut g, "Grizzly Bears", A, G);
                }
                fund(&mut g, "bbb");
                run_effect(&mut g, s, A, Effect::gain_life(5));
                let q = drain(&mut g);
                trig(&mut g, q, s, None, 1);
                resolve(&mut g, yes);
                assert_eq!(hand(&g), yes as usize);
            }
            72482 => {
                let s = front(&mut g, c);
                body(&mut g, A);
                if yes {
                    body(&mut g, A);
                }
                body(&mut g, B);
                spell(&mut g, &named("Wrath of God"), A, vec![]);
                let q = drain(&mut g);
                trig(&mut g, q, s, None, 2 + yes as usize);
                while !g.stack.is_empty() {
                    resolve(&mut g, true);
                }
                assert_eq!(g.player(B).unwrap().life, 18 - yes as i32);
            }
            72485 => {
                let s = front(&mut g, c);
                let x = card(&mut g, "Divination", A, L);
                let q = start(&mut g, &[s]);
                trig(&mut g, q, s, None, 1);
                if yes {
                    pick(
                        &mut g,
                        &mut Select {
                            target: Some(x),
                            ..Default::default()
                        },
                    );
                } else {
                    resolve(&mut g, false);
                }
                assert_eq!(g.stack.len(), yes as usize);
                if !yes {
                    g.turn.phase = Phase::NextMain;
                    g.turn.step = None;
                    fund(&mut g, "2u");
                    assert!(offer(&g, x).is_none());
                }
            }
            72499 => {
                let x = body(&mut g, A);
                let y = body(&mut g, A);
                let s = g.create_object_from_definition(&c.def, A, Zone::Stack);
                let k = g.object(s).unwrap().stable_id;
                g.object_mut(s).unwrap().x_value = Some(3);
                g.push_to_stack(StackEntry::new(s, A).with_x(3).with_targets(vec![O(x)]));
                resolve(&mut g, true);
                let s = g.find_object_by_stable_id(k).unwrap();
                resolve_event(&mut g, s);
                if yes {
                    g.detach_object_from_current_target(s);
                    attach(&mut g, s, y);
                }
                assert_eq!(g.counter_count(x, CounterType::Sleep), 3);
                assert_eq!(g.counter_count(y, CounterType::Sleep), 0);
            }
            72504 => {
                let s = place(&mut g, A, &c.faces[1]);
                let x = card(&mut g, "Isamaru, Hound of Konda", A, F);
                stock(&mut g, A, 2);
                let q = part(&mut g, Step::BeginCombat);
                trig(&mut g, q, s, Some(x), 1);
                if yes {
                    kill(&mut g, x);
                }
                resolve(&mut g, true);
                assert_eq!(hand(&g), (!yes) as usize);
            }
            72510 => {
                let x = body(&mut g, B);
                if yes {
                    let a = card(&mut g, "Hyena Umbra", B, F);
                    attach(&mut g, a, x);
                    assert_eq!(g.current_toughness(x), Some(5));
                }
                spell(&mut g, &c.def, A, vec![O(x)]);
                assert_eq!(g.battlefield.contains(&x), yes);
                assert_eq!(g.player(A).unwrap().life, 16);
            }
            72534 => {
                let s = front(&mut g, c);
                g.add_counters(s, CounterType::Quest, if yes { 7 } else { 6 })
                    .unwrap();
                let x = body(&mut g, A);
                kill(&mut g, x);
                let q = drain(&mut g);
                trig(&mut g, q, s, None, 1);
                kill(&mut g, s);
                resolve(&mut g, true);
                assert_eq!(g.player(B).unwrap().life, if yes { 18 } else { 19 });
            }
            _ => unreachable!(),
        }
    }
}
fn venom(c: &Case) {
    for yes in [false, true] {
        let mut g = game();
        match c.id {
            72541 | 72544 => {
                g = three();
                let s = front(&mut g, c);
                let shots = if c.id == 72544 {
                    vec![(3, C)]
                } else if yes {
                    vec![(1, B), (3, C)]
                } else {
                    vec![(3, C), (1, B)]
                };
                for (n, p) in shots {
                    let e = entry(&g, s, true, 0, vec![P(p)]).with_x(n);
                    g.push_to_stack(e);
                    resolve(&mut g, true);
                }
                if c.id == 72541 {
                    let x = body(&mut g, B);
                    run_effect(
                        &mut g,
                        x,
                        B,
                        Effect::deal_damage(
                            2,
                            ChooseSpec::Player(ironsmith::PlayerFilter::Specific(A)),
                        ),
                    );
                    assert_eq!(g.player(A).unwrap().life, 20);
                    assert_eq!(g.player(B).unwrap().life, 20 - yes as i32);
                    assert_eq!(g.player(C).unwrap().life, 18 + yes as i32);
                } else {
                    let x = place(&mut g, B, &named("Scroll Thief"));
                    let y = place(&mut g, B, &named("Siege Mastodon"));
                    g.turn.active_player = B;
                    let xs = if yes { [x, y] } else { [y, x] };
                    attack(&mut g, &[(xs[0], At::Player(A)), (xs[1], At::Player(A))]).unwrap();
                    damage(&mut g);
                    assert_eq!(g.player(A).unwrap().life, 19);
                    assert_eq!(g.player(C).unwrap().life, 17);
                }
            }
            72567 => {
                use ironsmith::events::{DamageEvent, DamageTarget, EventCause};
                let s = g.create_object_from_definition(&c.def, A, G);
                let x = body(&mut g, A);
                start(&mut g, &[x]);
                let e = ironsmith::TriggerEvent::new_with_provenance(
                    DamageEvent::with_cause(
                        x,
                        DamageTarget::Player(if yes { A } else { B }),
                        3,
                        true,
                        EventCause::combat_damage(x),
                    ),
                    Default::default(),
                );
                let mut q = TriggerQueue::new();
                q.entries.extend(ironsmith::check_triggers(&g, &e));
                trig(&mut g, q, s, Some(x), yes as usize);
                if yes {
                    resolve(&mut g, true);
                    assert!(!g.battlefield.contains(&x));
                    assert_eq!(g.player(A).unwrap().library.len(), 1);
                }
            }
            72583 => {
                let x = card(&mut g, if yes { "Forest" } else { "Divination" }, A, G);
                spell(&mut g, &c.def, A, vec![O(x), P(B)]);
                assert_eq!(hand(&g), 1);
                assert_eq!(g.player(B).unwrap().life, if yes { 20 } else { 17 });
            }
            72594 | 72598 | 72612 => {
                let x = body(&mut g, A);
                let y = body(&mut g, B);
                let z = body(&mut g, A);
                if c.id == 72612 {
                    let s = front(&mut g, c);
                    attach(&mut g, s, x);
                    for _ in 0..=usize::from(yes) {
                        run_effect(
                            &mut g,
                            y,
                            B,
                            Effect::regenerate(ChooseSpec::SpecificObject(y), Until::EndOfTurn),
                        );
                    }
                    hit(&mut g, x, y, 4);
                    let q = gather(&mut g);
                    trig(&mut g, q, s, None, 1);
                    assert!(g.battlefield.contains(&y));
                    resolve(&mut g, true);
                    assert_eq!(g.battlefield.contains(&y), yes);
                } else {
                    let a = if c.id == 72594 {
                        let s = front(&mut g, c);
                        attach(&mut g, s, if yes { z } else { x });
                        Some(s)
                    } else {
                        None
                    };
                    start(&mut g, &[x]);
                    let q = block(&mut g, &[(y, x)]);
                    if let Some(s) = a {
                        if yes {
                            g.detach_object_from_current_target(s);
                            attach(&mut g, s, x);
                        }
                        trig(&mut g, q, s, None, (!yes) as usize);
                        if !yes {
                            resolve(&mut g, true);
                        }
                    } else {
                        if yes {
                            run_effect(
                                &mut g,
                                y,
                                B,
                                Effect::regenerate(ChooseSpec::SpecificObject(y), Until::EndOfTurn),
                            );
                            kill(&mut g, y);
                            assert!(g.battlefield.contains(&y));
                            assert!(!ironsmith::combat_state::is_blocking(
                                g.combat.as_ref().unwrap(),
                                y
                            ));
                        }
                        spell(&mut g, &c.def, A, vec![O(x)]);
                    }
                    let q = part(&mut g, Step::EndCombat);
                    stack(&mut g, q);
                    while !g.stack.is_empty() {
                        resolve(&mut g, true);
                    }
                    assert_eq!(g.battlefield.contains(&y), yes && c.id == 72594);
                }
            }
            _ => unreachable!(),
        }
    }
}
fn venser(c: &Case) {
    for yes in [false, true] {
        let mut g = game();
        let s = front(&mut g, c);
        match c.id {
            72655 | 72657 | 72659 => {
                let n = if yes && c.id == 72655 { 2 } else { 1 };
                for _ in 0..n {
                    stage(&mut g, s, true, 2, vec![]);
                }
                let t = card(&mut g, if yes { "Black Knight" } else { "Scragnoth" }, A, F);
                let id = push(&mut g, &named("Opt"), vec![]);
                let event = ironsmith::TriggerEvent::new(
                    ironsmith::events::SpellCastEvent::from_completed_cast(id, A, H, &g),
                    Default::default(),
                );
                g.queue_trigger_event(event.provenance(), event);
                let mut q = drain(&mut g);
                assert_eq!(q.entries.len(), n);
                put_triggers_on_stack_with_dm(&mut g, &mut q, &mut Choose(true, Some(t))).unwrap();
                assert_eq!(g.stack.len(), n + 1);
                assert_ne!(g.stack.last().unwrap().object_id, s);
                resolve(&mut g, true);
                assert!(!g.battlefield.contains(&t));
                assert_eq!(g.stack[0].object_id, id);
            }
            72658 => {
                if yes {
                    stage(&mut g, s, true, 1, vec![]);
                }
                let x = body(&mut g, A);
                let y = body(&mut g, B);
                start(&mut g, &[x]);
                assert_eq!(legal(&g, &[(y, x)]), !yes);
            }
            72706 | 72707 => {
                let name = if c.id == 72707 {
                    "Still Life"
                } else {
                    "Grizzly Bears"
                };
                let x = card(&mut g, name, A, F);
                let y = card(&mut g, name, A, L);
                if c.id == 72707 {
                    change(&mut g, x, Modification::AddCardTypes(vec![T::Creature]));
                    setbase(&mut g, x, 4, 3);
                }
                kill(&mut g, x);
                let q = drain(&mut g);
                trig(&mut g, q, s, None, 1);
                if yes {
                    pick(
                        &mut g,
                        &mut Select {
                            target: Some(y),
                            ..Default::default()
                        },
                    );
                } else {
                    resolve(&mut g, false);
                }
                assert_eq!(g.battlefield.len(), 1 + yes as usize);
            }
            72711 => {
                let p = power(&g, s);
                assert_eq!(p, 4);
                if yes {
                    change(
                        &mut g,
                        s,
                        Modification::AddSubtypes(vec![Subtype::Saproling]),
                    );
                }
                assert_eq!(power(&g, s), p + yes as i32);
            }
            72731 => {
                let x = card(&mut g, "Diregraf Ghoul", B, Zone::Stack);
                let k = g.object(x).unwrap().stable_id;
                g.push_to_stack(StackEntry::new(x, B));
                resolve(&mut g, true);
                let y = g.find_object_by_stable_id(k).unwrap();
                assert!(g.is_tapped(y));
                let q = drain(&mut g);
                trig(&mut g, q, s, None, 0);
                if yes {
                    let t = body(&mut g, B);
                    g.push_to_stack(StackEntry::ability(
                        s, A, vec![Effect::tap(ChooseSpec::SpecificObject(t))],
                    ));
                    resolve(&mut g, true);
                    assert!(g.is_tapped(t));
                    let q = drain(&mut g);
                    trig(&mut g, q, s, None, 1);
                }
            }
            72733 => {
                g.move_object_by_effect(s, X).unwrap();
                let h = push(&mut g, &c.def, vec![]);
                if yes {
                    let mut paid = ironsmith::OptionalCostsPaid::from_costs(&c.def.optional_costs);
                    paid.pay_times(0, 1);
                    g.object_mut(h).unwrap().optional_costs_paid = paid.clone();
                    g.stack[0].optional_costs_paid = paid;
                }
                resolve(&mut g, true);
                let q = drain(&mut g);
                stack(&mut g, q);
                assert_eq!(g.stack.len(), yes as usize);
                if yes {
                    resolve(&mut g, true);
                    let t = token(&g);
                    assert_eq!(g.current_name(t).as_deref(), Some("Karox Bladewing"));
                    assert_eq!(power(&g, t), 4);
                    assert_eq!(g.current_toughness(t), Some(4));
                    assert!(g.object_has_ability(t, &S::flying()));
                    assert!(g.current_has_subtype(t, Subtype::Dragon));
                    assert!(
                        g.object(t)
                            .unwrap()
                            .supertypes
                            .contains(&ironsmith::Supertype::Legendary)
                    );
                }
            }
            _ => unreachable!(),
        }
    }
}
struct Words<'a> {
    from: &'a str,
    to: &'a str,
    land: bool,
    step: usize,
}
impl DecisionMaker for Words<'_> {
    fn decide_options(&mut self, _: &GameState, c: &SelectOptionsContext) -> Vec<usize> {
        let has = |word: &str| {
            c.options
                .iter()
                .find(|o| o.legal && o.description.eq_ignore_ascii_case(word))
                .map(|o| o.index)
        };
        if has("Color word").is_some() {
            return vec![
                has(if self.land {
                    "Basic land type"
                } else {
                    "Color word"
                })
                .unwrap(),
            ];
        }
        let chosen = match self.step {
            0 => has(self.from).expect("source word missing"),
            1 => {
                assert!(has(self.from).is_none(), "can't choose same word");
                has(self.to).unwrap()
            }
            _ => return vec![c.options.iter().find(|o| o.legal).unwrap().index],
        };
        self.step += 1;
        vec![chosen]
    }
}
fn verrak(g: &mut GameState, v: ObjectId, e: StackEntry, yes: bool) {
    let s = e.object_id;
    g.push_to_stack(e);
    let ev = ironsmith::events::AbilityActivatedEvent::new(s, A, false)
        .with_targets(g.stack[0].targets.clone())
        .with_life_paid_to_activate(1)
        .with_stack_entry_provenance(Some(g.stack[0].provenance));
    g.player_mut(A).unwrap().life -= 1;
    let mut q = TriggerQueue::new();
    q.entries.extend(ironsmith::check_triggers(
        g,
        &ironsmith::TriggerEvent::new(ev, Default::default()),
    ));
    assert_eq!(q.entries.iter().filter(|e| e.source == v).count(), 1);
    stack(g, q);
    resolve(g, yes);
    assert_eq!(g.stack.len(), 1 + yes as usize);
    assert_eq!(g.player(A).unwrap().life, 19 - yes as i32);
}
fn copies(c: &Case) {
    for yes in [false, true] {
        let mut g = game();
        match c.id {
            72747 => {
                let v = front(&mut g, c);
                let s = card(&mut g, "Helvault", A, F);
                let x = body(&mut g, A);
                let y = body(&mut g, A);
                let e = entry(&g, s, true, 0, vec![O(x)]);
                verrak(&mut g, v, e, yes);
                if yes {
                    g.stack[1].targets = vec![O(y)];
                    resolve(&mut g, true);
                }
                resolve(&mut g, true);
                assert_eq!(g.exile.len(), 1 + yes as usize);
                kill(&mut g, s);
                resolve_event(&mut g, s);
                assert!(g.exile.is_empty());
                assert_eq!(g.battlefield.len(), 3);
            }
            72748 => {
                use ironsmith::{
                    effect::ChoiceCount,
                    effects::DealDistributedDamageEffect,
                    game_state::{TargetAssignment, TargetDistribution},
                };
                let v = front(&mut g, c);
                let s = body(&mut g, A);
                let spec =
                    ChooseSpec::WithCount(Box::new(ChooseSpec::AnyTarget), ChoiceCount::exactly(2));
                let mut e = StackEntry::ability(
                    s,
                    A,
                    vec![Effect::new(DealDistributedDamageEffect::new(
                        3,
                        spec.clone(),
                    ))],
                )
                .with_targets(vec![P(A), P(B)]);
                e.target_assignments = vec![TargetAssignment {
                    spec: spec.clone(),
                    range: 0..2,
                }];
                e.target_distributions = vec![TargetDistribution {
                    spec,
                    range: 0..2,
                    allocations: vec![(P(A), 1), (P(B), 2)],
                }];
                verrak(&mut g, v, e, yes);
                assert_eq!(
                    g.stack.last().unwrap().target_distributions[0].allocations,
                    vec![(P(A), 1), (P(B), 2)]
                );
                while !g.stack.is_empty() {
                    resolve(&mut g, true);
                }
                assert_eq!(g.player(B).unwrap().life, if yes { 16 } else { 18 });
            }
            72751 => {
                // A duplicate imprint supplies the two linked cards. Copy the activated ability through Verrak.
                let v = front(&mut g, c);
                let s = card(&mut g, "Prototype Portal", A, F);
                for name in ["Sol Ring", "Bonesplitter"] {
                    let x = card(&mut g, name, A, H);
                    let e = entry(&g, s, false, 0, vec![]);
                    g.push_to_stack(e);
                    pick(
                        &mut g,
                        &mut Select {
                            target: Some(x),
                            ..Default::default()
                        },
                    );
                }
                assert_eq!(g.exile.len(), 2);
                let e = entry(&g, s, true, 0, vec![]).with_x(2);
                verrak(&mut g, v, e, yes);
                while !g.stack.is_empty() {
                    resolve(&mut g, true);
                }
                for n in ["Sol Ring", "Bonesplitter"] {
                    assert_eq!(
                        g.battlefield
                            .iter()
                            .filter(|&&x| g.current_name(x).as_deref() == Some(n))
                            .count(),
                        1 + yes as usize
                    );
                }
            }
            72770 | 72773 => {
                let donor = card(&mut g, "Black Knight", A, F);
                let h = push(&mut g, &c.def, vec![]);
                let k = g.object(h).unwrap().stable_id;
                pick(
                    &mut g,
                    &mut Select {
                        target: Some(donor),
                        ..Default::default()
                    },
                );
                let s = g.find_object_by_stable_id(k).unwrap();
                assert_eq!(g.current_name(s).as_deref(), Some("Black Knight"));
                let t = if c.id == 72770 {
                    if yes {
                        push(&mut g, &named("Sleight of Mind"), vec![O(s)]);
                        let mut dm = Words {
                            from: "White",
                            to: "Green",
                            land: false,
                            step: 0,
                        };
                        resolve_stack_entry_with(&mut g, &mut dm)
                            .unwrap()
                            .expect_complete();
                        assert_eq!(dm.step, 2);
                    }
                    card(&mut g, "Blood Knight", B, F)
                } else {
                    let ds = subject(
                        &json!({"route":"bushi-tenderfoot","faces":["Bushi Tenderfoot","Kenzo the Hardhearted"]}),
                    );
                    for d in &ds {
                        g.register_linked_face_definition(d);
                    }
                    let t = place(&mut g, B, &ds[0]);
                    if yes {
                        g.flip(s);
                    } else {
                        // The raw status setter skips installing the reverse
                        // face. A real flipped donor has both pieces of state.
                        assert!(g.flip_permanent(t));
                        assert_eq!(g.current_name(t).as_deref(), Some("Kenzo the Hardhearted"));
                    }
                    t
                };
                let q = step(&mut g, true);
                trig(&mut g, q, s, Some(t), 1);
                resolve(&mut g, true);
                if c.id == 72770 {
                    assert_eq!(g.current_name(s).as_deref(), Some("Blood Knight"));
                    let a = push(&mut g, &named("Giant Growth"), vec![]);
                    let req =
                        ironsmith::game_loop::extract_target_requirements_from_program_with_modes(
                            &g,
                            named("Giant Growth").spell_effect.as_ref().unwrap(),
                            A,
                            Some(a),
                            None,
                        );
                    assert_eq!(req[0].legal_targets.contains(&O(s)), !yes);
                } else {
                    assert_eq!(
                        g.current_name(s).as_deref(),
                        Some(if yes {
                            "Kenzo the Hardhearted"
                        } else {
                            "Bushi Tenderfoot"
                        })
                    );
                }
            }
            72789 => {
                front(&mut g, c);
                let x = body(&mut g, A);
                let other = card(&mut g, "Isamaru, Hound of Konda", A, F);
                if yes {
                    copy_as(&mut g, x, other);
                }
                let id = push(&mut g, &named("Giant Growth"), vec![O(x)]);
                cast_event(&mut g, id);
                assert_eq!(g.stack.len(), 2);
                resolve(&mut g, true);
                let t = token(&g);
                assert_eq!(g.current_name(t), g.current_name(x));
                assert!(!g.current_has_supertype(t, ironsmith::Supertype::Legendary));
            }
            _ => unreachable!(),
        }
    }
}
#[derive(Default)]
struct Pick {
    who: Vec<PlayerId>,
    n: usize,
    mode: bool,
}
impl DecisionMaker for Pick {
    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        c.can_accept
    }
    fn decide_number(
        &mut self,
        _: &GameState,
        c: &ironsmith::decisions::context::NumberContext,
    ) -> u32 {
        (self.n as u32).clamp(c.min, c.max)
    }
    fn decide_objects(&mut self, _: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
        self.who.push(c.player);
        c.candidates
            .iter()
            .filter(|o| o.legal)
            .take(c.max.unwrap_or(1))
            .map(|o| o.id)
            .collect()
    }
    fn decide_options(&mut self, g: &GameState, c: &SelectOptionsContext) -> Vec<usize> {
        if self.mode {
            assert!(c.min >= 1);
            if self.n > 0 {
                assert!(c.max <= self.n);
            }
            return vec![2];
        }
        if let Some(o) = c.options.get(self.n).filter(|o| o.legal) {
            return vec![o.index];
        }
        First.decide_options(g, c)
    }
    fn decide_text(
        &mut self,
        _: &GameState,
        c: &ironsmith::decisions::context::TextInputContext,
    ) -> String {
        self.who.push(c.player);
        "Opt".into()
    }
}
fn pop(g: &mut GameState, n: usize) -> Pick {
    let mut dm = Pick {
        n,
        ..Default::default()
    };
    resolve_stack_entry_with(g, &mut dm)
        .unwrap()
        .expect_complete();
    dm
}
fn veteran(c: &Case) {
    for yes in [false, true] {
        let mut g = three();
        match c.id {
            72810 => {
                let s = front(&mut g, c);
                g.turn.active_player = if yes { B } else { A };
                for p in [A, B, C] {
                    for _ in 0..2 {
                        card(&mut g, "Forest", p, L);
                    }
                }
                kill(&mut g, s);
                let q = drain(&mut g);
                trig(&mut g, q, s, None, 1);
                let mut dm = pop(&mut g, 0);
                dm.who.dedup();
                assert_eq!(dm.who, if yes { vec![B, C, A] } else { vec![A, B, C] });
                assert_eq!(g.battlefield.len(), 6);
            }
            72824 => {
                front(&mut g, c);
                let x = place(&mut g, A, &named("Isamaru, Hound of Konda"));
                g.set_as_commander(x, A);
                if !yes {
                    g.player_mut(C).unwrap().life += 1;
                }
                let q = start(&mut g, &[x]);
                stack(&mut g, q);
                assert_eq!(g.stack.len(), yes as usize);
                if yes {
                    resolve(&mut g, true);
                    for p in [B, C] {
                        assert!(g.battlefield.iter().any(|&t| {
                            g.current_has_subtype(t, Subtype::Soldier)
                                && g.is_tapped(t)
                                && ironsmith::combat_state::get_attack_target(
                                    g.combat.as_ref().unwrap(),
                                    t,
                                ) == Some(&At::Player(p))
                        }));
                    }
                }
                assert_eq!(tokens(&g, Subtype::Soldier), if yes { 2 } else { 0 });
            }
            72828 | 72829 => {
                let s = front(&mut g, c);
                let x = body(&mut g, A);
                change(&mut g, x, Modification::AddSubtypes(vec![Subtype::Ally]));
                if c.id == 72828 && yes {
                    start(&mut g, &[s]);
                }
                activate(&mut g, s);
                assert!(g.is_tapped(x));
                assert!(!g.object_has_ability(s, &S::vigilance()));
                let n = if c.id == 72828 {
                    1
                } else if yes {
                    2
                } else {
                    0
                };
                pop(&mut g, n);
                if c.id == 72828 {
                    if !yes {
                        start(&mut g, &[s]);
                    }
                    assert_eq!(g.is_tapped(s), yes);
                    assert!(g.object_has_ability(s, &S::vigilance()));
                } else {
                    assert_eq!(g.object_has_ability(s, &S::trample()), yes);
                    assert_eq!(g.object_has_ability(s, &S::first_strike()), !yes);
                }
            }
            72841 => {
                let s = front(&mut g, c);
                let e = entry(&g, s, true, 0, vec![P(B)]);
                g.push_to_stack(e);
                card(&mut g, if yes { "Opt" } else { "Forest" }, B, L);
                let dm = pop(&mut g, 0);
                assert_eq!(dm.who, vec![B]);
                assert_eq!(g.player(B).unwrap().hand.len(), yes as usize);
                assert_eq!(g.player(B).unwrap().life, if yes { 20 } else { 18 });
            }
            72896 => {
                let s = front(&mut g, c);
                let x = body(&mut g, B);
                let e = entry(&g, s, true, 0, vec![O(x)]);
                g.push_to_stack(e);
                assert_eq!(power(&g, x), 3);
                assert_eq!(g.current_toughness(x), Some(4));
                pop(&mut g, yes as usize);
                assert_eq!(
                    (power(&g, x), g.current_toughness(x)),
                    if yes { (3, Some(1)) } else { (1, Some(4)) }
                );
            }
            72903 => {
                front(&mut g, c);
                let mut ws = vec![];
                if yes {
                    for p in [B, C] {
                        let w = card(&mut g, "Jace Beleren", p, F);
                        g.add_counters(w, CounterType::Loyalty, 4).unwrap();
                        ws.push(w);
                    }
                }
                let total = |g: &GameState| {
                    g.player(B).unwrap().life
                        + g.player(C).unwrap().life
                        + ws.iter()
                            .map(|&w| g.counter_count(w, CounterType::Loyalty) as i32)
                            .sum::<i32>()
                };
                let before = total(&g);
                cast(&mut g, &named("Divination"));
                assert_eq!(g.stack.len(), 2);
                assert!(g.stack[1].targets.is_empty());
                assert_eq!(total(&g), before);
                resolve(&mut g, true);
                assert_eq!(total(&g), before - 3);
            }
            72905 => {
                if yes {
                    let s = front(&mut g, c);
                    cast(&mut g, &named("Village Rites"));
                    assert!(!g.battlefield.contains(&s));
                } else {
                    cast(&mut g, &c.def);
                }
                assert_eq!(g.stack.len(), 1);
                assert!(drain(&mut g).entries.is_empty());
            }
            _ => unreachable!(),
        }
    }
}
fn victory(c: &Case) {
    for yes in [false, true] {
        let mut g = game();
        match c.id {
            72919 | 72920 | 72921 => {
                let s = front(&mut g, c);
                if yes {
                    g.move_object_by_effect(s, G).unwrap();
                }
                let q = step(&mut g, false);
                trig(&mut g, q, s, None, (!yes) as usize);
                if !yes {
                    resolve(&mut g, true);
                }
                assert_eq!(hand(&g), (!yes) as usize);
                assert_eq!(g.player(A).unwrap().graveyard.len(), yes as usize);
            }
            72951 => {
                let s = front(&mut g, c);
                let x = body(&mut g, A);
                card(&mut g, "Forest", B, H);
                kill(&mut g, x);
                let mut q = drain(&mut g);
                struct Opp;
                impl DecisionMaker for Opp {
                    fn decide_targets(&mut self, _: &GameState, c: &TargetsContext) -> Vec<Target> {
                        assert!(c.requirements[0].legal_targets.contains(&P(B)));
                        vec![P(B)]
                    }
                }
                put_triggers_on_stack_with_dm(&mut g, &mut q, &mut Opp).unwrap();
                assert_eq!(g.stack[0].object_id, s);
                if yes {
                    card(&mut g, "Forest", B, H);
                }
                resolve(&mut g, true);
                assert_eq!(g.player(B).unwrap().life, 19 - yes as i32);
            }
            72968 => {
                let s = front(&mut g, c);
                stock(&mut g, A, 7);
                card(&mut g, "Opt", B, H);
                card(&mut g, "Grizzly Bears", B, G);
                for i in 1..=if yes { 5 } else { 4 } {
                    let x = card(&mut g, "Glorious Anthem", A, H);
                    g.move_object_by_effect(x, F).unwrap();
                    resolve_event(&mut g, s);
                    if i == 2 {
                        assert!(g.player(B).unwrap().hand.is_empty());
                    }
                    if i >= 3 {
                        assert_eq!(g.battlefield.len(), i + 2);
                        if i == 3 {
                            card(&mut g, "Opt", B, H);
                        } else {
                            assert_eq!(g.player(B).unwrap().hand.len(), 1);
                        }
                    }
                }
            }
            72969 => {
                let s = front(&mut g, c);
                let a = ironsmith::compute_legal_actions(&g, A)
                    .unwrap()
                    .into_iter()
                    .find(|a| matches!(a,LegalAction::ActivateManaAbility{source,..}if *source==s))
                    .unwrap();
                act(
                    &mut g,
                    A,
                    a,
                    &mut Pick {
                        n: yes as usize,
                        ..Default::default()
                    },
                )
                .unwrap();
                assert!(g.stack.is_empty());
                assert_eq!(
                    g.player(if yes { B } else { A }).unwrap().mana_pool.total(),
                    1
                );
                assert!(g.is_tapped(s));
            }
            72976 => {
                let t = if yes {
                    card(&mut g, "Elite Vanguard", A, F)
                } else {
                    body(&mut g, A)
                };
                spell(&mut g, &c.def, A, vec![O(t)]);
                assert!(g.object_has_ability(t, &S::flying()));
                assert_eq!(hand(&g), yes as usize);
                assert_eq!(g.player(A).unwrap().graveyard.len(), (!yes) as usize);
            }
            72981 => {
                let s = front(&mut g, c);
                let x = body(&mut g, A);
                kill(&mut g, x);
                let q = drain(&mut g);
                trig(&mut g, q, s, None, 1);
                let n = if yes { 3 } else { 1 };
                fund(&mut g, "3");
                struct PayX(u32);
                impl DecisionMaker for PayX {
                    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
                        c.can_accept
                    }
                    fn decide_number(
                        &mut self,
                        _: &GameState,
                        c: &ironsmith::decisions::context::NumberContext,
                    ) -> u32 {
                        self.0.clamp(c.min, c.max)
                    }
                    fn decide_options(
                        &mut self,
                        g: &GameState,
                        c: &SelectOptionsContext,
                    ) -> Vec<usize> {
                        First.decide_options(g, c)
                    }
                }
                resolve_stack_entry_with(&mut g, &mut PayX(n))
                    .unwrap()
                    .expect_complete();
                assert_eq!(g.player(A).unwrap().life, 20 + n as i32);
                assert!(g.stack.is_empty());
            }
            72988 => {
                let x = card(&mut g, "Triskelion", A, G);
                let id = g.create_object_from_definition(&c.def, A, H);
                fund(&mut g, if yes { "1gbb" } else { "2bb" });
                let a = offer(&g, id).unwrap();
                act(&mut g, A, a, &mut Choose(true, Some(x))).unwrap();
                resolve(&mut g, true);
                assert_eq!(g.counter_count(g.battlefield[0], PLUS), 3 + yes as u32);
            }
            73014 => {
                let x = body(&mut g, A);
                if yes {
                    card(&mut g, "Grizzly Bears", A, G);
                }
                let s = enter(&mut g, c, A);
                let q = drain(&mut g);
                trig(&mut g, q, s, Some(x), 1);
                resolve(&mut g, true);
                assert!(g.object_has_ability(x, &S::vigilance()));
                assert_eq!(power(&g, x), 3 + yes as i32);
            }
            _ => unreachable!(),
        }
    }
}
fn vile(c: &Case) {
    for yes in [false, true] {
        let mut g = game();
        match c.id {
            73033 => {
                g = three();
                for p in [B, C] {
                    for _ in 0..2 {
                        body(&mut g, p);
                        card(&mut g, "Glorious Anthem", p, F);
                    }
                }
                let s = enter(&mut g, c, A);
                let q = drain(&mut g);
                trig(&mut g, q, s, None, 1);
                struct Sac(Vec<PlayerId>, bool);
                impl DecisionMaker for Sac {
                    fn decide_objects(
                        &mut self,
                        g: &GameState,
                        c: &SelectObjectsContext,
                    ) -> Vec<ObjectId> {
                        let n = self.0.len();
                        assert_eq!(g.battlefield.len(), if n < 2 { 9 } else { 7 });
                        self.0.push(c.player);
                        let v: Vec<_> = c.candidates.iter().filter(|x| x.legal).collect();
                        vec![v[self.1 as usize].id]
                    }
                }
                let mut dm = Sac(vec![], yes);
                resolve_stack_entry_with(&mut g, &mut dm)
                    .unwrap()
                    .expect_complete();
                assert_eq!(dm.0, vec![B, C, B, C]);
                assert_eq!(g.battlefield.len(), 5);
            }
            73035 | 73036 => {
                let x = body(&mut g, B);
                change(&mut g, x, Modification::ChangeController(A));
                if yes && c.id == 73036 {
                    card(&mut g, "Rest in Peace", B, F);
                }
                let k = g.object(x).unwrap().stable_id;
                kill(&mut g, x);
                let t = g.find_object_by_stable_id(k).unwrap();
                assert_eq!(g.exile.contains(&t), yes && c.id == 73036);
                if yes && c.id == 73035 {
                    g.move_object_by_effect(t, X).unwrap();
                }
                fund(&mut g, "1");
                cast(&mut g, &c.def);
                assert_eq!(g.stack.len(), 2);
                resolve(&mut g, true);
                assert_eq!(
                    tokens(&g, Subtype::Scion),
                    (!(yes && c.id == 73036)) as usize
                );
            }
            73046 => {
                front(&mut g, c);
                let x = body(&mut g, A);
                g.player_mut(A).unwrap().life = if yes { 7 } else { 5 };
                card(&mut g, "Norn's Annex", B, F);
                start(&mut g, &[x]);
                assert_eq!(g.player(A).unwrap().life, if yes { 5 } else { 3 });
                assert!(g.object_has_ability(x, &S::vigilance()));
                assert_eq!(g.is_tapped(x), yes);
            }
            73076 => {
                let x = body(&mut g, A);
                setbase(&mut g, x, 9, 9);
                g.add_counters(x, PLUS, 2).unwrap();
                let id = push(&mut g, &c.def, vec![O(x)]);
                let m = [yes as usize];
                let req = ironsmith::game_loop::extract_target_requirements_from_program_with_modes(
                    &g,
                    c.def.spell_effect.as_ref().unwrap(),
                    A,
                    Some(id),
                    Some(&m),
                );
                g.stack[0].chosen_modes = Some(m.to_vec());
                g.stack[0].target_assignments =
                    ironsmith::game_loop::build_target_assignments(&req, &[O(x)], 0).unwrap();
                resolve(&mut g, true);
                assert_eq!(power(&g, x), if yes { 7 } else { 5 });
                assert_eq!(g.current_toughness(x), Some(4));
            }
            73079 => {
                g = three();
                let s = front(&mut g, c);
                let n = if yes { 7 } else { 6 };
                setbase(&mut g, s, n, 4);
                start(&mut g, &[s]);
                block(&mut g, &[]);
                let q = damage(&mut g);
                trig(&mut g, q, s, None, 2);
                kill(&mut g, s);
                while !g.stack.is_empty() {
                    resolve(&mut g, true);
                }
                assert_eq!(g.player(C).unwrap().life, if yes { 13 } else { 20 });
            }
            73082 | 73083 => {
                if yes || c.id == 73083 {
                    g = three();
                }
                let s = front(&mut g, c);
                kill(&mut g, s);
                let mut q = drain(&mut g);
                let mut dm = Pick {
                    n: if c.id == 73083 {
                        0
                    } else if yes {
                        2
                    } else {
                        1
                    },
                    mode: true,
                    ..Default::default()
                };
                put_triggers_on_stack_with_dm(&mut g, &mut q, &mut dm).unwrap();
                assert_eq!(g.stack[0].chosen_modes, Some(vec![2]));
                assert_eq!(g.stack[0].targets, vec![P(B)]);
                resolve(&mut g, true);
                assert_eq!(g.player(B).unwrap().life, 15);
                if let Some(p) = g.player(C) {
                    assert_eq!(p.life, 20);
                }
            }
            73146 => {
                let x = body(&mut g, if yes { B } else { A });
                spell(&mut g, &c.def, A, vec![O(x)]);
                assert!(!g.battlefield.contains(&x));
                assert_eq!(g.current_controller(token(&g)), Some(A));
                assert_eq!(tokens(&g, Subtype::Faerie), 1);
            }
            73159 => {
                let x = g.create_object_from_definition(&c.def, A, if yes { G } else { H });
                g.player_mut(B).unwrap().add_poison(3);
                card(&mut g, "Sphere of Resistance", B, F);
                card(&mut g, "Goblin Electromancer", A, F);
                fund(&mut g, "1g");
                assert!(offer(&g, x).is_none());
                fund(&mut g, "1");
                let a = offer(&g, x).unwrap();
                act(&mut g, A, a, &mut First).unwrap();
                resolve(&mut g, true);
                assert_eq!(tokens(&g, Subtype::Beast), 1);
                assert_eq!(g.exile.len(), yes as usize);
            }
            73166 => {
                let s = front(&mut g, c);
                let x = body(&mut g, A);
                grant(&mut g, x, S::infect());
                if yes {
                    g.player_mut(B).unwrap().add_poison(1);
                }
                let p = power(&g, s);
                start(&mut g, &[x, s]);
                block(&mut g, &[]);
                damage(&mut g);
                assert_eq!(g.player(B).unwrap().life, if yes { 20 } else { 20 - p });
                assert_eq!(
                    g.player(B).unwrap().poison_counters,
                    if yes { 4 + p as u32 } else { 3 }
                );
            }
            73167 | 73168 => {
                let a = yes.then(|| card(&mut g, "Sol Ring", A, F));
                let s = enter(&mut g, c, A);
                let q = drain(&mut g);
                stack(&mut g, q);
                assert_eq!(g.stack.len(), yes as usize);
                if let Some(t) = a {
                    assert_eq!(g.stack[0].targets, vec![O(t)]);
                    resolve(&mut g, true);
                    assert!(!g.battlefield.contains(&t));
                }
                assert!(g.battlefield.contains(&s));
            }
            _ => unreachable!(),
        }
    }
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "state" => state(c),
        "dice" => dice(c),
        "veiled" => veiled(c),
        "venom" => venom(c),
        "venser" => venser(c),
        "copies" => copies(c),
        "veteran" => veteran(c),
        "victory" => victory(c),
        "vile" => vile(c),
        _ => unreachable!(),
    }
}
