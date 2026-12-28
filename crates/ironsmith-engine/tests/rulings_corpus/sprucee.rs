//! Urabrask through Vault of the Archangel.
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
            assert!(
                c.requirements
                    .iter()
                    .any(|r| r.legal_targets.contains(&Target::Object(t)))
            );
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
use ironsmith::Subtype;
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
use ironsmith::{ChooseSpec, LegalAction};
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
    effects::DestroyEffect,
};
fn kill(g: &mut GameState, x: ObjectId) {
    DestroyEffect::with_spec(ChooseSpec::SpecificObject(x))
        .execute(g, &mut EffectContext::new_default(x, A))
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
fn chapter(g: &mut GameState, s: ObjectId, x: Option<ObjectId>) {
    let mut q = TriggerQueue::new();
    ironsmith::game_loop::add_lore_counters_and_check_chapters(g, s, 1, &mut q).unwrap();
    ironsmith::game_loop::try_drain_pending_trigger_events(g, &mut q).unwrap();
    trig(g, q, s, x, 1);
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
use ironsmith::{
    PriorityLoopState, PriorityResponse,
    decision::GameProgress,
    decisions::context::DecisionContext,
    game_loop::{
        CastStage, apply_decision_context_with_dm as auto,
        apply_priority_response_with_dm as answer,
    },
};
fn perform(
    g: &mut GameState,
    a: LegalAction,
    extra: Vec<(usize, u32)>,
    targets: &[Target],
) -> bool {
    let x = 0;
    let mut q = TriggerQueue::new();
    let mut s = PriorityLoopState::new(g.players_in_game());
    let Ok(mut out) = answer(
        g,
        &mut q,
        &mut s,
        &PriorityResponse::PriorityAction(a),
        &mut First,
    ) else {
        return false;
    };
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
            Some(PriorityResponse::OptionalCosts(extra.clone()))
        } else {
            None
        };
        let result = if let Some(r) = response {
            answer(g, &mut q, &mut s, &r, &mut First)
        } else {
            auto(g, &mut q, &mut s, &ctx, &mut First)
        };
        let Ok(next) = result else {
            return false;
        };
        out = next;
    }
    assert!(
        s.pending_activation.is_none()
            && s.pending_cast.is_none()
            && s.pending_method_selection.is_none()
    );
    !g.stack.is_empty()
}
use Target::{Object as O, Player as P};
fn urborg(c: &Case) {
    for yes in [false, true] {
        let mut g = game();
        match c.id {
            71711..=71715 => {
                let s = front(&mut g, c);
                let x = if matches!(c.id, 71713 | 71715) {
                    place(&mut g, A, &named("Bog Wraith"))
                } else {
                    body(&mut g, A)
                };
                let y = body(&mut g, B);
                card(&mut g, "Swamp", B, F);
                if c.id == 71715 {
                    grant(&mut g, x, S::first_strike());
                }
                if c.id == 71714 {
                    grant(&mut g, x, S::double_strike());
                }
                start(&mut g, &[x]);
                if c.id == 71713 {
                    assert!(!legal(&g, &[(y, x)]));
                    if yes {
                        block(&mut g, &[]);
                    }
                }
                let e = entry(&g, s, true, 1, vec![O(x)]);
                g.push_to_stack(e);
                pick(
                    &mut g,
                    &mut Select {
                        reverse: if c.id == 71713 {
                            true
                        } else if c.id == 71714 {
                            false
                        } else {
                            yes
                        },
                        ..Default::default()
                    },
                );
                match c.id {
                    71711 => {
                        assert_eq!(power(&g, x), 3);
                        assert!(legal(&g, &[(y, x)]));
                    }
                    71713 => {
                        if yes {
                            damage(&mut g);
                            assert_eq!(g.player(B).unwrap().life, 17);
                        } else {
                            assert!(legal(&g, &[(y, x)]));
                        }
                    }
                    71714 => {
                        block(&mut g, &[]);
                        let co = g.combat.clone().unwrap();
                        g.turn.step = Some(Step::CombatDamage);
                        ironsmith::execute_combat_damage_step(&mut g, &co, true);
                        assert_eq!(g.player(B).unwrap().life, 17);
                        damage(&mut g);
                        assert_eq!(g.player(B).unwrap().life, 14);
                    }
                    71715 => {
                        assert_eq!(g.object_has_ability(x, &S::first_strike()), yes);
                        assert_eq!(legal(&g, &[(y, x)]), yes);
                    }
                    _ => unreachable!(),
                }
            }
            71722 | 71723 => {
                let x = body(&mut g, A);
                kill(&mut g, x);
                gather(&mut g);
                let y = body(&mut g, B);
                grant(&mut g, y, S::shroud());
                let id = g.create_object_from_definition(&c.def, A, H);
                fund(&mut g, "bb");
                let a = offer(&g, id).unwrap();
                act(&mut g, A, a, &mut First).unwrap();
                assert_eq!(g.stack[0].targets, vec![P(B)]);
                let t = if yes {
                    g.move_object_by_effect(y, X).unwrap();
                    body(&mut g, B)
                } else {
                    y
                };
                resolve(&mut g, true);
                assert!(!g.battlefield.contains(&t));
                assert_eq!(g.player(B).unwrap().graveyard.len(), 1);
            }
            71750 => {
                let s = front(&mut g, c);
                let q = step(&mut g, true);
                trig(&mut g, q, s, None, 0);
                let x = body(&mut g, A);
                let q = step(&mut g, true);
                trig(&mut g, q, s, None, 1);
                if yes {
                    kill(&mut g, x);
                }
                resolve(&mut g, true);
                assert_eq!(g.player(A).unwrap().life, if yes { 20 } else { 19 });
            }
            71760 | 71761 => {
                let x = creature(&mut g, "Subject", 3, 3);
                if c.id == 71760 {
                    change(&mut g, x, Modification::AddSubtypes(vec![Subtype::Vampire]));
                }
                push(&mut g, &c.def, vec![O(x)]);
                let t = if c.id == 71761 {
                    let y = body(&mut g, A);
                    change(&mut g, y, Modification::AddSubtypes(vec![Subtype::Vampire]));
                    y
                } else {
                    x
                };
                if !yes {
                    g.tap(t);
                }
                pick(
                    &mut g,
                    &mut Select {
                        target: Some(t),
                        ..Default::default()
                    },
                );
                gather(&mut g);
                assert_eq!(g.battlefield.contains(&x), yes && c.id == 71760);
                if yes {
                    assert_eq!(g.counter_count(t, PLUS), 1);
                    assert!(g.is_tapped(t));
                }
            }
            _ => unreachable!(),
        }
    }
}
fn costs(c: &Case) {
    for yes in [false, true] {
        let mut g = game();
        let id = g.create_object_from_definition(&c.def, A, H);
        match c.id {
            71726 | 71727 => {
                stock(&mut g, A, 10);
                fund(&mut g, "1gub");
                let a = offer(&g, id).unwrap();
                if c.id == 71727 {
                    for i in [0, 1] {
                        let mut h = g.clone();
                        fund(&mut h, "ub");
                        assert!(!perform(&mut h, a.clone(), vec![(i, 2)], &[]));
                    }
                }
                let times = 1 + yes as usize;
                assert!(perform(
                    &mut g,
                    a,
                    (0..times).map(|i| (i, 1)).collect(),
                    &[]
                ));
                resolve(&mut g, true);
                assert_eq!(g.player(A).unwrap().graveyard.len(), 3 * times);
                assert!(drain(&mut g).entries.is_empty());
            }
            71736 => {
                let t = card(&mut g, "Grizzly Bears", A, G);
                let u = card(&mut g, if yes { "Forest" } else { "Opt" }, A, G);
                fund(&mut g, "1bg");
                let a = offer(&g, id).unwrap();
                assert_eq!(perform(&mut g, a, vec![(0, 1)], &[O(t), O(u)]), yes);
                if yes {
                    resolve(&mut g, true);
                    assert_eq!(hand(&g), 2);
                }
            }
            71762 => {
                let t = card(&mut g, "Grizzly Bears", B, F);
                card(&mut g, if yes { "Divination" } else { "Opt" }, A, G);
                mana(&mut g, &c.def);
                let a = offer(&g, id).unwrap();
                assert_eq!(perform(&mut g, a, vec![], &[O(t)]), yes);
                if yes {
                    assert_eq!(g.exile.len(), 1);
                    resolve(&mut g, true);
                    assert!(!g.battlefield.contains(&t));
                }
            }
            71810 => {
                let mut giant = named("Hill Giant");
                giant.card.subtypes = vec![Subtype::Goblin];
                let x = g.create_object_from_definition(&giant, A, H);
                for _ in 0..if yes { 2 } else { 1 } {
                    let h = front(&mut g, c);
                    g.set_chosen_creature_type(h, Subtype::Goblin);
                }
                fund(&mut g, "r");
                assert_eq!(offer(&g, x).is_some(), yes);
            }
            71879 => {
                front(&mut g, c);
                card(&mut g, "Sphere of Resistance", B, F);
                let x = card(&mut g, "Divination", A, H);
                if yes {
                    fund(&mut g, "1");
                    cast(&mut g, &named("Ornithopter"));
                    resolve(&mut g, true);
                }
                fund(&mut g, "u");
                assert!(offer(&g, x).is_none());
                fund(&mut g, "1");
                assert_eq!(offer(&g, x).is_some(), yes);
            }
            72049 => {
                let x = body(&mut g, A);
                let y = body(&mut g, A);
                mana(&mut g, &c.def);
                let a = offer(&g, id).unwrap();
                assert!(perform(&mut g, a, vec![(0, 1)], &[O(x)]));
                if yes {
                    kill(&mut g, x);
                }
                resolve(&mut g, true);
                assert_eq!(power(&g, y), if yes { 3 } else { 5 });
                assert_eq!(tokens(&g, Subtype::Food), (!yes) as usize);
            }
            72285 => {
                let x = card(&mut g, "Scute Swarm", A, F);
                let land = card(&mut g, "Forest", A, L);
                let id = push(&mut g, &c.def, vec![]);
                if yes {
                    let mut paid = ironsmith::OptionalCostsPaid::from_costs(&c.def.optional_costs);
                    paid.pay_times(0, 1);
                    g.object_mut(id).unwrap().optional_costs_paid = paid.clone();
                    g.stack[0].optional_costs_paid = paid;
                }
                pick(
                    &mut g,
                    &mut Select {
                        target: Some(land),
                        ..Default::default()
                    },
                );
                let q = drain(&mut g);
                trig(&mut g, q, x, None, 1);
                assert_eq!(g.counter_count(x, PLUS), if yes { 2 } else { 0 });
                assert_eq!(tokens(&g, Subtype::Insect), 0);
                resolve(&mut g, true);
                assert_eq!(tokens(&g, Subtype::Insect), 1);
            }
            _ => unreachable!(),
        }
    }
}
fn ch(g: &mut GameState, s: ObjectId, n: u32) {
    if n > 1 {
        g.add_counters(s, CounterType::Lore, n - 1).unwrap();
        g.take_pending_trigger_events();
    }
    chapter(g, s, None);
}
fn mainphase(g: &mut GameState) {
    g.turn.phase = Phase::FirstMain;
    g.turn.priority_player = Some(A);
    g.turn.step = None;
}
fn permit(c: &Case) {
    for yes in [false, true] {
        let mut g = game();
        for d in &c.faces {
            g.register_linked_face_definition(d);
        }
        match c.id {
            71693 | 71694 => {
                let s = place(&mut g, A, &c.faces[1]);
                let t = card(
                    &mut g,
                    if c.id == 71693 { "Divination" } else { "Opt" },
                    B,
                    G,
                );
                ch(&mut g, s, 3);
                resolve(&mut g, true);
                assert_eq!(g.turn.active_player, A);
                assert!(offer(&g, t).is_none());
                fund(&mut g, "2u");
                assert!(offer(&g, t).is_some());
                if c.id == 71693 {
                    if yes {
                        g.turn.phase = Phase::Combat;
                        g.turn.step = Some(Step::BeginCombat);
                    }
                    assert_eq!(offer(&g, t).is_some(), !yes);
                } else {
                    if yes {
                        let a = offer(&g, t).unwrap();
                        act(&mut g, A, a, &mut First).unwrap();
                    }
                    assert_eq!(g.player(B).unwrap().graveyard.contains(&t), !yes);
                }
            }
            71766..=71768 => {
                let s = front(&mut g, c);
                let x = card(
                    &mut g,
                    match c.id {
                        71766 => "Forest",
                        71767 => "Opt",
                        _ => "Divination",
                    },
                    A,
                    L,
                );
                let k = g.object(x).unwrap().stable_id;
                let e = entry(&g, s, true, 0, vec![]);
                g.push_to_stack(e);
                pick(
                    &mut g,
                    &mut Select {
                        target: Some(x),
                        ..Default::default()
                    },
                );
                let t = g.find_object_by_stable_id(k).unwrap();
                assert!(g.exile.contains(&t));
                stage(&mut g, s, true, 1, vec![]);
                if c.id == 71766 {
                    g.player_mut(A).unwrap().lands_played_this_turn = yes as u32;
                    assert_eq!(
                        ironsmith::compute_legal_actions(&g, A)
                            .unwrap()
                            .contains(&LegalAction::PlayLand { land_id: t }),
                        !yes
                    );
                } else {
                    if c.id == 71768 {
                        card(&mut g, "Sphere of Resistance", B, F);
                        fund(&mut g, if yes { "1u" } else { "u" });
                    } else {
                        fund(&mut g, if yes { "u" } else { "2" });
                    }
                    assert_eq!(offer(&g, t).is_some(), yes);
                }
            }
            71891 | 71894 | 71895 => {
                let s = front(&mut g, c);
                let x = card(
                    &mut g,
                    if c.id == 71895 {
                        "Opportunity"
                    } else {
                        "Divination"
                    },
                    A,
                    H,
                );
                let k = g.object(x).unwrap().stable_id;
                activate(&mut g, s);
                pick(
                    &mut g,
                    &mut Select {
                        target: Some(x),
                        ..Default::default()
                    },
                );
                let t = g.find_object_by_stable_id(k).unwrap();
                assert!(g.exile.contains(&t));
                for _ in 0..3 {
                    g.next_turn();
                    g.next_turn();
                    g.mark_upkeep_began(A);
                    let q = step(&mut g, true);
                    stack(&mut g, q);
                    assert_eq!(g.stack.len(), 1, "missing refine upkeep");
                    resolve(&mut g, true);
                }
                if c.id == 71895 {
                    card(&mut g, "Sphere of Resistance", B, F);
                    fund(&mut g, if yes { "1uu" } else { "uu" });
                } else {
                    fund(&mut g, if yes || c.id == 71891 { "u" } else { "3" });
                }
                let q = drain(&mut g);
                stack(&mut g, q);
                assert_eq!(g.stack.len(), 1, "missing final-counter cast trigger");
                resolve(&mut g, c.id != 71891 || yes);
                assert_eq!(g.stack.len(), yes as usize);
                if !yes {
                    mainphase(&mut g);
                    fund(&mut g, "5uu");
                    assert!(g.exile.contains(&t) && offer(&g, t).is_none());
                }
            }
            71892 | 71893 => {
                let s = place(&mut g, A, &c.faces[1]);
                if c.id == 71892 {
                    let x = card(&mut g, "Opt", B, L);
                    let k = g.object(x).unwrap().stable_id;
                    let q = step(&mut g, true);
                    trig(&mut g, q, s, None, 1);
                    resolve(&mut g, true);
                    let t = g.find_object_by_stable_id(k).unwrap();
                    mainphase(&mut g);
                    fund(&mut g, "u");
                    assert!(offer(&g, t).is_some());
                    if yes {
                        g.turn.turn_number += 2;
                        card(&mut g, "Opt", B, L);
                        let q = step(&mut g, true);
                        trig(&mut g, q, s, None, 1);
                        resolve(&mut g, true);
                        mainphase(&mut g);
                    }
                    assert!(g.exile.contains(&t));
                    assert_eq!(offer(&g, t).is_some(), !yes);
                } else {
                    let x = push(&mut g, &named("Opt"), vec![]);
                    let e = ironsmith::TriggerEvent::new(
                        ironsmith::events::SpellCastEvent::from_completed_cast(
                            x,
                            A,
                            if yes { X } else { H },
                            &g,
                        ),
                        Default::default(),
                    );
                    g.queue_trigger_event(e.provenance(), e);
                    let q = drain(&mut g);
                    stack(&mut g, q);
                    assert_eq!(g.stack.len(), 1 + yes as usize);
                    if yes {
                        resolve(&mut g, true);
                    }
                    assert_eq!(g.counter_count(s, PLUS), yes as u32);
                }
            }
            71907 => {
                let s = front(&mut g, c);
                card(&mut g, "Grizzly Bears", B, L);
                fund(&mut g, "1g");
                start(&mut g, &[s]);
                block(&mut g, &[]);
                let q = damage(&mut g);
                trig(&mut g, q, s, None, 1);
                resolve(&mut g, yes);
                assert_eq!(g.stack.len(), yes as usize);
                if !yes {
                    assert_eq!(tokens(&g, Subtype::Treasure), 1);
                    mainphase(&mut g);
                    assert!(offer(&g, *g.exile.iter().next().unwrap()).is_none());
                }
            }
            71989 => {
                let s = front(&mut g, c);
                let t = card(&mut g, "Divination", B, L);
                let k = g.object(t).unwrap().stable_id;
                g.push_to_stack(StackEntry::ability(
                    s,
                    A,
                    vec![ironsmith::Effect::mill_player(
                        1,
                        ironsmith::PlayerFilter::Specific(B),
                    )],
                ));
                resolve(&mut g, true);
                let x = g.find_object_by_stable_id(k).unwrap();
                assert!(g.exile.contains(&x));
                if yes {
                    fund(&mut g, "2u");
                }
                let a = offer(&g, x).unwrap();
                act(&mut g, A, a, &mut First).unwrap();
                assert_eq!(g.player(A).unwrap().life, 17);
            }
            72020 => {
                let h = g.create_object_from_definition(&c.faces[1], A, H);
                let key = g.object(h).unwrap().stable_id;
                let receipt = g.move_object_with_etb_processing(h, F).unwrap();
                assert!(!receipt.pending && receipt.programs.is_empty());
                receipt.original.into_result().unwrap();
                let s = g.find_object_by_stable_id(key).unwrap();
                assert_eq!(
                    g.current_name(s).as_deref(),
                    Some("Tibalt, Cosmic Impostor")
                );
                let t = card(&mut g, "Opt", B, L);
                let k = g.object(t).unwrap().stable_id;
                stock(&mut g, A, 1);
                stage(&mut g, s, true, 0, vec![]);
                let x = g.find_object_by_stable_id(k).unwrap();
                assert!(g.exile.contains(&x));
                kill(&mut g, s);
                if yes {
                    let h = g.create_object_from_definition(&c.faces[1], A, H);
                    g.move_object_by_effect(h, F).unwrap();
                }
                let other = card(&mut g, "Opt", B, X);
                fund(&mut g, "u");
                assert!(offer(&g, x).is_some());
                assert!(offer(&g, other).is_none());
            }
            _ => unreachable!(),
        }
    }
}
fn urza(c: &Case) {
    for yes in [false, true] {
        let mut g = game();
        match c.id {
            71794 | 71844 => {
                let w = if c.id == 71794 {
                    let s = front(&mut g, c);
                    let w = card(&mut g, "Elspeth, Knight-Errant", A, F);
                    ch(&mut g, s, 3);
                    resolve(&mut g, true);
                    w
                } else {
                    let s = front(&mut g, c);
                    let m = named("The Mightstone and Weakstone");
                    g.register_linked_face_definition(&c.def);
                    g.register_linked_face_definition(&m);
                    let a = place(&mut g, A, &m);
                    let d = named("Urza, Planeswalker");
                    g.register_linked_face_definition(&d);
                    stage(&mut g, s, true, 0, vec![]);
                    assert!(!g.battlefield.contains(&a));
                    *g.battlefield
                        .iter()
                        .find(|&&x| g.current_name(x).as_deref() == Some("Urza, Planeswalker"))
                        .unwrap()
                };
                stock(&mut g, A, 5);
                for n in [0, yes as usize] {
                    let a = options(&g, w)[n].clone();
                    act(&mut g, A, a, &mut First).unwrap();
                    resolve(&mut g, true);
                }
                assert!(options(&g, w).is_empty());
            }
            71800 => {
                cast(&mut g, &c.def);
                assert_eq!(g.stack.len(), 1);
                resolve(&mut g, true);
                let s = g.battlefield[0];
                let d = named(if yes { "Ornithopter" } else { "Opt" });
                cast(&mut g, &d);
                let q = drain(&mut g);
                stack(&mut g, q);
                assert_eq!(g.stack.len(), 1 + yes as usize);
                if yes {
                    assert_eq!(g.stack.last().unwrap().object_id, s);
                }
            }
            71827 | 71828 => {
                let s = front(&mut g, c);
                let k = g.object(s).unwrap().stable_id;
                fund(&mut g, "2");
                for n in 1..=3 {
                    chapter(&mut g, s, None);
                    assert!(g.battlefield.contains(&s));
                    if n == 3 && c.id == 71828 {
                        let acts = ironsmith::compute_legal_actions(&g, A).unwrap();
                        assert!(acts.iter().any(
                            |a| matches!(a,LegalAction::ActivateManaAbility{source,..}if *source==s)
                        ));
                        assert!(!options(&g, s).is_empty());
                    }
                    resolve(&mut g, yes);
                    gather(&mut g);
                    assert_eq!(g.battlefield.contains(&s), n != 3);
                }
                assert!(
                    g.player(A)
                        .unwrap()
                        .graveyard
                        .contains(&g.find_object_by_stable_id(k).unwrap())
                );
            }
            71831 => {
                let x = body(&mut g, B);
                let s = front(&mut g, c);
                let p = card(&mut g, "Jace Beleren", A, L);
                fund(&mut g, "4ww");
                activate(&mut g, s);
                let q = drain(&mut g);
                stack(&mut g, q);
                assert_eq!(g.stack.len(), 2);
                pick(
                    &mut g,
                    &mut Select {
                        target: Some(p),
                        reverse: !yes,
                        ..Default::default()
                    },
                );
                assert_eq!(hand(&g), yes as usize);
                assert!(g.battlefield.contains(&x));
                resolve(&mut g, true);
                assert!(!g.battlefield.contains(&x));
            }
            71833 | 71834 => {
                let s = front(&mut g, c);
                let t = card(&mut g, "Sol Ring", A, G);
                card(&mut g, "Forest", A, L);
                let e = entry(&g, s, true, 0, vec![]);
                g.push_to_stack(e);
                struct Tome(bool);
                impl DecisionMaker for Tome {
                    fn decide_boolean(&mut self, g: &GameState, c: &BooleanContext) -> bool {
                        assert_eq!(hand(g), 1);
                        self.0 && c.can_accept
                    }
                    fn decide_objects(
                        &mut self,
                        g: &GameState,
                        c: &SelectObjectsContext,
                    ) -> Vec<ObjectId> {
                        assert_eq!(hand(g), 1);
                        if c.min == 0 && !self.0 {
                            return vec![];
                        }
                        c.candidates
                            .iter()
                            .filter(|x| x.legal)
                            .take(1)
                            .map(|x| x.id)
                            .collect()
                    }
                }
                resolve_stack_entry_with(&mut g, &mut Tome(yes))
                    .unwrap()
                    .expect_complete();
                assert_eq!(hand(&g), yes as usize);
                assert_eq!(g.player(A).unwrap().graveyard.contains(&t), !yes);
            }
            _ => unreachable!(),
        }
    }
}
struct Split(bool);
impl DecisionMaker for Split {
    fn decide_number(
        &mut self,
        _: &GameState,
        c: &ironsmith::decisions::context::NumberContext,
    ) -> u32 {
        (1 + self.0 as u32).clamp(c.min, c.max)
    }
    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        c.can_accept
    }
    fn decide_options(&mut self, g: &GameState, c: &SelectOptionsContext) -> Vec<usize> {
        if c.options.len() == 2 && c.min == 1 {
            self.0 = !self.0;
            vec![c.options[self.0 as usize].index]
        } else {
            First.decide_options(g, c)
        }
    }
}
fn combat(c: &Case) {
    for yes in [false, true] {
        let mut g = if c.id == 72210 { three() } else { game() };
        match c.id {
            71923..=71925 => {
                let s = front(&mut g, c);
                let x = card(&mut g, "Forest", A, F);
                let y = if !yes && c.id == 71923 {
                    None
                } else {
                    Some(card(&mut g, "Forest", B, F))
                };
                stock(&mut g, A, 1);
                stock(&mut g, B, 1);
                let mut q = start(&mut g, &[s]);
                struct Both(ObjectId, ObjectId);
                impl DecisionMaker for Both {
                    fn decide_targets(&mut self, _: &GameState, c: &TargetsContext) -> Vec<Target> {
                        assert_eq!(c.requirements.len(), 2);
                        vec![O(self.0), O(self.1)]
                    }
                }
                if let Some(t) = y {
                    let chosen = if yes { x } else { s };
                    put_triggers_on_stack_with_dm(&mut g, &mut q, &mut Both(chosen, t)).unwrap();
                    assert_eq!(g.stack[0].targets, vec![O(chosen), O(t)]);
                    resolve(&mut g, true);
                    assert!(!g.battlefield.contains(&chosen) && !g.battlefield.contains(&t));
                    assert_eq!(g.turn.step, Some(Step::DeclareAttackers));
                    if yes {
                        let z = *g
                            .battlefield
                            .iter()
                            .find(|&&x| g.current_controller(x) == Some(B))
                            .unwrap();
                        assert!(legal(&g, &[(z, s)]) == false);
                        grant(&mut g, z, S::flying());
                        assert!(legal(&g, &[(z, s)]));
                    }
                } else {
                    stack(&mut g, q);
                    assert!(g.stack.is_empty());
                }
            }
            71964 | 71965 => {
                let s = place(&mut g, A, &c.faces[1]);
                let x = body(&mut g, A);
                let y = body(&mut g, B);
                grant(&mut g, y, S::lifelink());
                grant(&mut g, x, S::lifelink());
                if yes {
                    g.add_counters(y, PLUS, 1).unwrap();
                }
                start(&mut g, &[x]);
                block(&mut g, &[(y, x)]);
                let mut q = damage(&mut g);
                q.entries.extend(gather(&mut g).entries);
                assert_eq!(g.battlefield.contains(&x), !yes);
                fund(&mut g, "3");
                trig(&mut g, q, s, None, 1);
                resolve(&mut g, true);
                assert_eq!(g.counter_count(s, PLUS), 1);
                assert_eq!(g.battlefield.contains(&x), !yes);
                if !yes {
                    assert_eq!(g.counter_count(x, PLUS), 1);
                }
            }
            72039 => {
                front(&mut g, c);
                let x = body(&mut g, A);
                change(&mut g, x, Modification::AddSubtypes(vec![Subtype::Lizard]));
                let a = body(&mut g, B);
                let b = body(&mut g, B);
                start(&mut g, &[x]);
                block(&mut g, &[(a, x), (b, x)]);
                g.turn.step = Some(Step::CombatDamage);
                let co = g.combat.clone().unwrap();
                let prompt = ironsmith::game_loop::next_combat_damage_assignment_prompt(
                    &g, &co, false, None,
                )
                .unwrap();
                let (one, two) = if yes { (a, b) } else { (b, a) };
                prompt.record(&mut g, &[(O(one), 1), (O(two), 2)]);
                ironsmith::game_loop::execute_combat_damage_step_with_dm(
                    &mut g,
                    &co,
                    false,
                    &mut Split(yes),
                );
                let mut ds = [g.damage_on(a), g.damage_on(b)];
                ds.sort();
                assert_eq!(ds, [2, 3]);
            }
            72210 => {
                let s = front(&mut g, c);
                g.add_counters(s, CounterType::Age, 1).unwrap();
                let q = step(&mut g, true);
                trig(&mut g, q, s, None, 1);
                resolve_stack_entry_with(&mut g, &mut Split(yes))
                    .unwrap()
                    .expect_complete();
                assert_eq!(tokens(&g, Subtype::Survivor), 2);
                for p in [B, C] {
                    assert!(
                        g.battlefield
                            .iter()
                            .any(|&t| g.current_controller(t) == Some(p)
                                && g.current_has_subtype(t, Subtype::Survivor))
                    );
                }
            }
            72214 | 72215 => {
                let s = front(&mut g, c);
                start(&mut g, &[s]);
                block(&mut g, &[]);
                let q = damage(&mut g);
                trig(&mut g, q, s, None, 1);
                resolve(&mut g, true);
                let t = *g
                    .battlefield
                    .iter()
                    .find(|&&t| g.current_has_subtype(t, Subtype::Survivor))
                    .unwrap();
                assert_eq!(g.object(t).unwrap().owner, B);
                if c.id == 72214 {
                    kill(&mut g, s);
                    resolve_event(&mut g, s);
                    assert_eq!(g.current_controller(t), Some(A));
                    assert_eq!(g.object(t).unwrap().owner, B);
                } else {
                    if yes {
                        change(&mut g, s, Modification::ChangeController(B));
                    }
                    g.turn.active_player = B;
                    g.turn.turn_number += 1;
                    g.combat = None;
                    g.remove_summoning_sickness(t);
                    assert_eq!(attack(&mut g, &[(t, At::Player(A))]).is_ok(), yes);
                }
            }
            72231 => {
                let s = front(&mut g, c);
                let x = body(&mut g, A);
                change(&mut g, x, Modification::AddSubtypes(vec![Subtype::Zombie]));
                for _ in 0..2 {
                    card(&mut g, "Forest", A, H);
                }
                stock(&mut g, A, 4);
                if yes {
                    card(&mut g, "Uba Mask", B, F);
                }
                let q = start(&mut g, &[s, x]);
                trig(&mut g, q, s, None, 1);
                resolve(&mut g, true);
                assert_eq!(g.player(A).unwrap().life, 22);
                assert_eq!(g.player(A).unwrap().graveyard.len(), 2);
                assert_eq!(hand(&g), if yes { 0 } else { 2 });
            }
            _ => unreachable!(),
        }
    }
}
fn valley(c: &Case) {
    for yes in [false, true] {
        let mut g = game();
        let s = front(&mut g, c);
        match c.id {
            71956 => {
                for _ in 0..5 {
                    card(&mut g, "Mountain", A, F);
                }
                let x = body(&mut g, B);
                let t = card(&mut g, "Mountain", A, H);
                g.move_object_by_effect(t, F).unwrap();
                let q = drain(&mut g);
                trig(&mut g, q, s, Some(x), 1);
                assert_eq!(g.stack[0].targets, vec![O(x)]);
                resolve(&mut g, yes);
                assert_eq!(g.damage_on(x), if yes { 3 } else { 0 });
            }
            72033 => {
                let d = card(&mut g, "Mighty Emergence", A, F);
                let z = card(&mut g, "Garruk's Packleader", A, F);
                fund(&mut g, "4w");
                let e = entry(&g, s, false, 0, vec![]);
                g.push_to_stack(e);
                resolve(&mut g, yes);
                let q = drain(&mut g);
                assert_eq!(tokens(&g, Subtype::Angel), yes as usize);
                assert!(!q.entries.iter().any(|e| e.source == d));
                assert_eq!(q.entries.iter().any(|e| e.source == z), yes);
                if yes {
                    let t = *g
                        .battlefield
                        .iter()
                        .find(|&&x| g.current_has_subtype(x, Subtype::Angel))
                        .unwrap();
                    assert_eq!(power(&g, t), 6);
                }
            }
            72042 => {
                let x = card(&mut g, "Bonesplitter", A, F);
                let t = card(&mut g, "Divination", A, H);
                fund(&mut g, "2u");
                if yes {
                    g.turn.phase = Phase::Combat;
                    g.turn.step = Some(Step::BeginCombat);
                }
                assert!(offer(&g, t).is_some());
                assert_eq!(!options(&g, x).is_empty(), !yes);
            }
            72072 => {
                let x = card(&mut g, "Forest", B, F);
                if yes {
                    g.add_counters(x, PLUS, 2).unwrap();
                }
                let a = options(&g, s)[0].clone();
                act(&mut g, A, a, &mut Choose(true, Some(x))).unwrap();
                assert_eq!(g.stack[0].targets, vec![O(x)]);
                resolve(&mut g, true);
                assert_eq!(g.counter_count(x, PLUS), 0);
            }
            72080 => {
                change(&mut g, s, Modification::SetSubtypes(vec![Subtype::Bear]));
                card(&mut g, if yes { "Dark Ritual" } else { "Forest" }, A, L);
                g.refresh_continuous_state().unwrap();
                assert_eq!(power(&g, s), if yes { 5 } else { 3 });
                assert_eq!(g.object_has_ability(s, &S::flying()), yes);
            }
            _ => unreachable!(),
        }
    }
}
fn vault(c: &Case) {
    for yes in [false, true] {
        let mut g = game();
        let s = front(&mut g, c);
        match c.id {
            72304 => {
                let t = if yes {
                    let x = body(&mut g, B);
                    grant(&mut g, x, S::shroud());
                    Some(x)
                } else {
                    None
                };
                let x = card(&mut g, "Pacifism", A, H);
                let k = g.object(x).unwrap().stable_id;
                ch(&mut g, s, 2);
                assert!(g.stack[0].targets.is_empty());
                pick(
                    &mut g,
                    &mut Select {
                        target: Some(x),
                        ..Default::default()
                    },
                );
                let a = g.find_object_by_stable_id(k).unwrap();
                assert_eq!(g.battlefield.contains(&a), yes);
                if let Some(t) = t {
                    assert_eq!(
                        g.object(a).unwrap().attached_to,
                        Some(AttachmentTarget::Object(t))
                    );
                } else {
                    assert_eq!(hand(&g), 1);
                }
            }
            72321 => {
                let x = body(&mut g, A);
                let y = body(&mut g, A);
                change(
                    &mut g,
                    x,
                    Modification::AddSubtypes(if yes {
                        vec![Subtype::Zombie, Subtype::Mutant]
                    } else {
                        vec![Subtype::Zombie]
                    }),
                );
                ch(&mut g, s, 3);
                resolve(&mut g, true);
                assert_eq!(g.counter_count(x, PLUS), 2);
                assert_eq!(g.counter_count(y, PLUS), 0);
            }
            72331 | 72334 | 72335 => {
                let x = body(&mut g, B);
                chapter(&mut g, s, Some(x));
                if yes && c.id != 72335 {
                    kill(&mut g, s);
                }
                if yes && c.id == 72335 {
                    change(&mut g, x, Modification::AddSubtypes(vec![Subtype::Mutant]));
                }
                resolve(&mut g, true);
                if c.id == 72331 {
                    assert_eq!(g.battlefield.contains(&x), yes);
                    assert_eq!(g.exile.len(), (!yes) as usize);
                } else {
                    if c.id == 72335 && !yes {
                        change(&mut g, x, Modification::AddSubtypes(vec![Subtype::Mutant]));
                    }
                    assert_eq!(g.current_controller(x), Some(if yes { B } else { A }));
                }
            }
            72332 => {
                for _ in 0..2 {
                    let x = body(&mut g, B);
                    let y = body(&mut g, B);
                    change(&mut g, x, Modification::ChangeController(A));
                    stage(&mut g, s, false, 0, vec![O(x), O(y)]);
                }
                assert_eq!(g.exile.len(), 4);
                ch(&mut g, s, 3);
                let mut dm = Select {
                    reverse: yes,
                    ..Default::default()
                };
                pick(&mut g, &mut dm);
                assert_eq!(g.player(B).unwrap().library.len(), 2);
                assert!(dm.orders > 0);
                assert_eq!(dm.chooser, Some(B));
            }
            72336 => {
                let x = body(&mut g, A);
                change(&mut g, x, Modification::AddSubtypes(vec![Subtype::Mutant]));
                stock(&mut g, A, 8);
                ch(&mut g, s, 3);
                if yes {
                    g.add_counters(x, PLUS, 2).unwrap();
                }
                resolve(&mut g, true);
                assert_eq!(hand(&g), if yes { 5 } else { 3 });
            }
            72347 => {
                let x = body(&mut g, A);
                let y = body(&mut g, B);
                if yes {
                    grant(&mut g, x, S::deathtouch());
                    grant(&mut g, x, S::lifelink());
                }
                last(&mut g, s, vec![]);
                start(&mut g, &[x]);
                block(&mut g, &[(y, x)]);
                damage(&mut g);
                gather(&mut g);
                assert_eq!(g.player(A).unwrap().life, 23);
                assert!(!g.battlefield.contains(&y));
            }
            _ => unreachable!(),
        }
    }
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "urborg" => urborg(c),
        "costs" => costs(c),
        "permit" => permit(c),
        "urza" => urza(c),
        "combat" => combat(c),
        "valley" => valley(c),
        "vault" => vault(c),
        _ => unreachable!(),
    }
}
