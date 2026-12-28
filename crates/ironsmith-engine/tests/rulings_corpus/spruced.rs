//! Compare legal declaration sets before and after adding combat costs or restrictions.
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
    let route = name
        .to_ascii_lowercase()
        .replace([',', '\''], "")
        .replace(' ', "-");
    subject(&json!({"route":route,"faces":[name]})).remove(0)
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
fn cast_event(g: &mut GameState, id: ObjectId) {
    let event = ironsmith::TriggerEvent::new(
        ironsmith::events::SpellCastEvent::from_completed_cast(id, A, H, g),
        Default::default(),
    );
    g.queue_trigger_event(event.provenance(), event);
    let q = drain(g);
    stack(g, q);
}
fn first(c: &Case) {
    for yes in [false, true] {
        let mut g = three();
        match c.id {
            70740 => {
                let s = front(&mut g, c);
                g.add_counters(s, CounterType::Charge, if yes { 8 } else { 4 })
                    .unwrap();
                start(&mut g, &[s]);
                block(&mut g, &[]);
                let q = damage(&mut g);
                let n = 20 - g.player(B).unwrap().life;
                assert!(n > 0);
                trig(&mut g, q, s, None, yes as usize);
                if yes {
                    resolve(&mut g, true);
                }
                assert_eq!(g.player(C).unwrap().life, if yes { 20 - n } else { 20 });
                assert!(!drain(&mut g).entries.iter().any(|e| e.source == s));
            }
            70783 => {
                let s = front(&mut g, c);
                let x = card(&mut g, "Opt", A, L);
                let k = g.object(x).unwrap().stable_id;
                run_effect(&mut g, s, A, Effect::draw(1));
                let x = g.find_object_by_stable_id(k).unwrap();
                assert!(g.exile.contains(&x));
                if yes {
                    g.next_turn();
                    g.next_turn();
                    g.next_turn();
                    g.turn.phase = Phase::FirstMain;
                    g.turn.step = None;
                    g.turn.priority_player = Some(A);
                }
                fund(&mut g, "u");
                assert_eq!(offer(&g, x).is_some(), !yes);
            }
            70828 => {
                let s = front(&mut g, c);
                let x = card(&mut g, "Willbender", A, if yes { L } else { H });
                let k = g.object(x).unwrap().stable_id;
                stock(&mut g, A, if yes { 6 } else { 7 });
                let e = entry(&g, s, true, 2, vec![]);
                g.push_to_stack(e);
                resolve_stack_entry_with(&mut g, &mut First)
                    .unwrap()
                    .expect_complete();
                let y = g.find_object_by_stable_id(k).unwrap();
                assert!(g.battlefield.contains(&y) && !g.is_face_down(y));
                assert_eq!(g.current_name(y).as_deref(), Some("Willbender"));
            }
            70829 => {
                let s = card(&mut g, "Dragon Tempest", A, F);
                let id = g.create_object_from_definition(&c.def, A, H);
                g.move_object_by_effect(id, F).unwrap();
                let q = drain(&mut g);
                assert!(!q.entries.iter().any(|e| e.source == s));
                let x = card(&mut g, "Shivan Dragon", A, H);
                g.move_object_by_effect(x, F).unwrap();
                assert!(drain(&mut g).entries.iter().any(|e| e.source == s));
            }
            70843 => {
                use ironsmith::{
                    effect::ChoiceCount,
                    effects::DealDistributedDamageEffect,
                    game_state::{TargetAssignment, TargetDistribution},
                };
                let s = front(&mut g, c);
                let spec =
                    ChooseSpec::WithCount(Box::new(ChooseSpec::AnyTarget), ChoiceCount::exactly(2));
                let d = CardDefinitionBuilder::new(CardId::new(), "Divided")
                    .card_types(vec![T::Instant])
                    .with_spell_effect(vec![Effect::new(DealDistributedDamageEffect::new(
                        3,
                        spec.clone(),
                    ))])
                    .build();
                let id = push(&mut g, &d, vec![Target::Player(A), Target::Player(B)]);
                g.stack[0].target_assignments = vec![TargetAssignment {
                    spec: spec.clone(),
                    range: 0..2,
                }];
                g.stack[0].target_distributions = vec![TargetDistribution {
                    spec,
                    range: 0..2,
                    allocations: vec![(Target::Player(A), 1), (Target::Player(B), 2)],
                }];
                let mut eldrazi = unit();
                eldrazi.card.subtypes.push(Subtype::Eldrazi);
                let z = push(&mut g, &eldrazi, vec![]);
                cast_event(&mut g, z);
                assert_eq!(g.stack.last().unwrap().object_id, s);
                if yes {
                    fund(&mut g, "2");
                }
                resolve(&mut g, yes);
                assert_eq!(g.stack.len(), if yes { 4 } else { 2 });
                if yes {
                    let copy = g
                        .stack
                        .iter()
                        .find(|e| e.object_id != id && !e.target_distributions.is_empty())
                        .unwrap();
                    assert_eq!(
                        copy.target_distributions[0].allocations,
                        g.stack[0].target_distributions[0].allocations
                    );
                }
            }
            70849 => {
                if yes {
                    front(&mut g, c);
                }
                let id = push(&mut g, &c.def, vec![]);
                cast_event(&mut g, id);
                assert_eq!(g.stack.len(), 1 + yes as usize);
            }
            70858 => {
                let s = place(&mut g, B, &c.def);
                let a = card(&mut g, "Grizzly Bears", A, F);
                if yes {
                    assert!(g.set_face_down(a));
                }
                let bolt = named("Lightning Bolt");
                let x = g.create_object_from_definition(&bolt, A, H);
                fund(&mut g, "r");
                let action = offer(&g, x).unwrap();
                act(&mut g, A, action, &mut Choose(true, Some(s))).unwrap();
                assert_eq!(g.stack.len(), 2);
                resolve_stack_entry_with(&mut g, &mut First)
                    .unwrap()
                    .expect_complete();
                assert_eq!(g.battlefield.contains(&a), yes);
                assert_eq!(g.stack.len(), (!yes) as usize);
            }
            70878 | 70884 => {
                let s = push(&mut g, &c.def, vec![]);
                let x = body(&mut g, B);
                let y = body(&mut g, C);
                let n = if yes { 21 } else { 20 };
                stock(&mut g, B, n);
                let top = g
                    .player(B)
                    .unwrap()
                    .library
                    .iter()
                    .rev()
                    .map(|&o| g.object(o).unwrap().stable_id)
                    .collect::<Vec<_>>();
                cast_event(&mut g, s);
                assert_eq!(g.stack.len(), 2);
                if c.id == 70878 {
                    g.stack[1].targets = vec![Target::Object(x), Target::Object(y)];
                } else {
                    assert_eq!(g.stack[1].targets, vec![Target::Player(B)]);
                }
                resolve(&mut g, true);
                if c.id == 70878 {
                    assert_eq!(g.exile.len(), 2);
                    resolve(&mut g, true);
                    let u = g.battlefield[0];
                    g.remove_summoning_sickness(u);
                    let q = start(&mut g, &[u]);
                    trig(&mut g, q, u, None, 1);
                    resolve(&mut g, true);
                    assert_eq!(g.exile.len(), 22);
                } else {
                    assert_eq!(g.exile.len(), (n + 1) / 2);
                    for &k in &top[..(n + 1) / 2] {
                        assert!(g.exile.contains(&g.find_object_by_stable_id(k).unwrap()));
                    }
                }
                assert!(g.exile.iter().all(|&o| !g.is_face_down(o)));
            }
            70882 => {
                if yes {
                    card(&mut g, "Emrakul, the Aeons Torn", B, X);
                }
                let x = g.create_object_from_definition(&c.def, A, X);
                // Resolve a real exile-to-battlefield effect, including
                // as-enters replacements before the card leaves exile.
                let key = g.object(x).unwrap().stable_id;
                let source = g.new_object_id();
                run_effect(&mut g, source, A, Effect::new(
                    ironsmith::effects::MoveToZoneEffect::new(ChooseSpec::SpecificObject(x), F, false),
                ));
                let id = g.find_object_by_stable_id(key).unwrap();
                assert!(g.battlefield.contains(&id));
                assert_eq!(g.counter_count(id, PLUS), if yes { 15 } else { 10 });
            }
            70893 => {
                let x = card(&mut g, "Hangarback Walker", A, G);
                cast(&mut g, &c.def);
                resolve(&mut g, true);
                let mut q = drain(&mut g);
                put_triggers_on_stack_with_dm(&mut g, &mut q, &mut Choose(true, Some(x))).unwrap();
                assert_eq!(g.stack.last().unwrap().targets, vec![Target::Object(x)]);
                let original = g.object(x).unwrap().stable_id;
                if yes {
                    fund(&mut g, "4");
                }
                struct Take;
                impl DecisionMaker for Take {
                    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
                        c.can_accept
                    }
                    fn decide_options(
                        &mut self,
                        _: &GameState,
                        c: &SelectOptionsContext,
                    ) -> Vec<usize> {
                        c.options
                            .iter()
                            .filter(|o| o.legal)
                            .take(1)
                            .map(|o| o.index)
                            .collect()
                    }
                    fn decide_objects(
                        &mut self,
                        _: &GameState,
                        c: &SelectObjectsContext,
                    ) -> Vec<ObjectId> {
                        c.candidates
                            .iter()
                            .filter(|o| o.legal)
                            .take(1)
                            .map(|o| o.id)
                            .collect()
                    }
                }
                resolve_stack_entry_with(&mut g, &mut Take)
                    .unwrap()
                    .expect_complete();
                let exiled = g.find_object_by_stable_id(original).unwrap();
                assert!(g.exile.contains(&exiled), "the targeted card must stay exiled");
                assert_eq!(g.stack.len(), 1);
                assert_eq!(g.stack[0].x_value.unwrap_or(0), 0);
            }
            70894 => {
                let x = body(&mut g, B);
                for d in &c.faces {
                    g.register_linked_face_definition(d);
                }
                let s = front(&mut g, c);
                // The low-level face mutation does not publish a transform.
                run_effect(&mut g, s, A, Effect::transform(ChooseSpec::Source));
                assert_eq!(g.current_name(s).as_deref(), Some("Ulrich, Uncontested Alpha"));
                let q = drain(&mut g);
                trig(&mut g, q, s, Some(x), 1);
                if yes {
                    g.move_object_by_effect(s, X).unwrap();
                }
                resolve(&mut g, true);
                assert_eq!(g.damage_on(x) > 0, !yes);
            }
            _ => unreachable!(),
        }
    }
}
fn pw(g: &mut GameState, p: PlayerId) -> ObjectId {
    let d = CardDefinitionBuilder::new(CardId::new(), "Walker")
        .card_types(vec![CardType::Planeswalker])
        .loyalty(8)
        .build();
    let x = place(g, p, &d);
    g.add_counters(x, CounterType::Loyalty, 8).unwrap();
    x
}
fn begin(g: &mut GameState) -> TriggerQueue {
    g.turn.phase = Phase::Combat;
    g.turn.step = Some(Step::BeginCombat);
    let mut q = TriggerQueue::new();
    ironsmith::generate_and_queue_step_triggers(g, &mut q);
    q
}
fn attacks(c: &Case) {
    for yes in [false, true] {
        let mut g = game();
        let s = front(&mut g, c);
        let x = body(&mut g, A);
        let y = body(&mut g, B);
        match c.id {
            70924 | 70934 => {
                let mut d = unit();
                d.card.card_types.push(T::Artifact);
                let z = g.create_object_from_definition(&d, A, H);
                let k = g.object(z).unwrap().stable_id;
                let w = pw(&mut g, B);
                let q = start(&mut g, &[s]);
                trig(&mut g, q, s, None, 1);
                struct To(bool);
                impl DecisionMaker for To {
                    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
                        c.can_accept
                    }
                    fn decide_objects(
                        &mut self,
                        g: &GameState,
                        c: &SelectObjectsContext,
                    ) -> Vec<ObjectId> {
                        First.decide_objects(g, c)
                    }
                    fn decide_options(
                        &mut self,
                        g: &GameState,
                        c: &SelectOptionsContext,
                    ) -> Vec<usize> {
                        if self.0 {
                            if let Some(o) = c
                                .options
                                .iter()
                                .find(|o| o.legal && o.description.contains("Walker"))
                            {
                                return vec![o.index];
                            }
                        }
                        First.decide_options(g, c)
                    }
                }
                resolve_stack_entry_with(&mut g, &mut To(yes))
                    .unwrap()
                    .expect_complete();
                let t = g.find_object_by_stable_id(k).unwrap();
                assert!(g.is_tapped(t));
                assert!(!g.creature_attacked_this_turn(t));
                assert_eq!(
                    ironsmith::combat_state::get_attack_target(g.combat.as_ref().unwrap(), t),
                    Some(&if yes {
                        At::Planeswalker(w)
                    } else {
                        At::Player(B)
                    })
                );
            }
            71302 => {
                if yes {
                    g.create_object_from_definition(&unit(), A, G);
                }
                let q = start(&mut g, &[s]);
                stack(&mut g, q);
                assert_eq!(g.stack.len(), yes as usize);
                assert!(ironsmith::combat_state::is_attacking(
                    g.combat.as_ref().unwrap(),
                    s
                ));
            }
            71362 => {
                let a = body(&mut g, A);
                grant(&mut g, x, S::lifelink());
                if yes {
                    grant(&mut g, a, S::lifelink());
                }
                start(&mut g, &[x, a]);
                block(&mut g, &[]);
                let mut q = damage(&mut g);
                q.entries.extend(drain(&mut g).entries);
                trig(&mut g, q, s, None, 1 + yes as usize);
                for _ in 0..g.stack.len() {
                    resolve(&mut g, true);
                }
                assert_eq!(g.counter_count(s, PLUS), 1 + yes as u32);
            }
            71367 => {
                let id = card(&mut g, "Raging Goblin", A, G);
                let k = g.object(id).unwrap().stable_id;
                let mut h = g.clone();
                let q = start(&mut h, &[s]);
                stack(&mut h, q);
                assert!(h.stack.is_empty());
                g.add_counters(x, PLUS, 1).unwrap();
                let q = start(&mut g, &[s]);
                trig(&mut g, q, s, Some(id), 1);
                if yes {
                    g.move_object_by_effect(x, X).unwrap();
                }
                resolve(&mut g, true);
                assert_eq!(
                    g.battlefield
                        .contains(&g.find_object_by_stable_id(k).unwrap()),
                    !yes
                );
            }
            71457 => {
                let t = if yes { x } else { y };
                last(&mut g, s, vec![Target::Object(t)]);
                start(&mut g, &[x]);
                block(&mut g, &[(y, x)]);
                assert_eq!(g.current_toughness(t), Some(6));
            }
            71479 => {
                if yes {
                    front(&mut g, c);
                }
                let q = begin(&mut g);
                stack(&mut g, q);
                assert_eq!(g.stack.len(), 1 + yes as usize);
                resolve(&mut g, true);
                assert_eq!(power(&g, x), 6);
                if yes {
                    resolve(&mut g, true);
                    assert_eq!(power(&g, x), 12);
                }
            }
            71528 => {
                change(&mut g, x, Modification::AddSubtypes(vec![Subtype::Zombie]));
                start(&mut g, &[x]);
                for _ in 0..if yes { 2 } else { 1 } {
                    for n in [0, 1] {
                        stage(&mut g, s, true, n, vec![Target::Object(x)]);
                    }
                }
                block(&mut g, &[(y, x)]);
                damage(&mut g);
                gather(&mut g);
                assert_eq!(g.player(A).unwrap().life, 23);
                assert!(!g.battlefield.contains(&y));
            }
            71692 => {
                card(&mut g, "Swamp", B, F);
                let a = place(&mut g, A, &named("Bog Wraith"));
                if yes {
                    change(&mut g, s, Modification::ChangeController(B));
                }
                start(&mut g, &[a]);
                assert!(legal(&g, &[(y, a)]));
                g.move_object_by_effect(s, X).unwrap();
                assert!(!legal(&g, &[(y, a)]));
            }
            _ => unreachable!(),
        }
    }
}
fn activated(c: &Case) {
    for yes in [false, true] {
        let mut g = game();
        for d in &c.faces {
            g.register_linked_face_definition(d);
        }
        let s = front(&mut g, c);
        match c.id {
            70946 => {
                run_effect(&mut g, s, A, Effect::transform(ChooseSpec::Source));
                assert!(g.current_name(s).unwrap().contains("Primordials"));
                let e = entry(&g, s, false, 0, vec![]);
                g.push_to_stack(e);
                if yes {
                    last(&mut g, s, vec![]);
                }
                resolve(&mut g, true);
                assert!(g.current_name(s).unwrap().contains("Mystics"));
                kill(&mut g, s);
                assert_eq!(g.battlefield.contains(&s), yes);
            }
            70950 => {
                let x = body(&mut g, A);
                let y = body(&mut g, if yes { A } else { B });
                struct Fight(ObjectId, ObjectId);
                impl DecisionMaker for Fight {
                    fn decide_targets(&mut self, _: &GameState, c: &TargetsContext) -> Vec<Target> {
                        assert!(
                            c.requirements[0]
                                .legal_targets
                                .contains(&Target::Object(self.0))
                        );
                        assert!(
                            c.requirements[1]
                                .legal_targets
                                .contains(&Target::Object(self.1))
                        );
                        vec![Target::Object(self.0), Target::Object(self.1)]
                    }
                }
                fund(&mut g, "1g");
                let a = options(&g, s).into_iter().next().unwrap();
                act(&mut g, A, a, &mut Fight(x, y)).unwrap();
                resolve(&mut g, true);
                assert_eq!(g.damage_on(x), 3);
                assert_eq!(g.damage_on(y), 3);
            }
            70965 | 70966 => {
                if yes {
                    for p in [A, B] {
                        let t = card(&mut g, "True Believer", p, F);
                        grant(&mut g, t, S::shroud());
                    }
                    grant(&mut g, s, S::shroud());
                }
                let mut modes = std::collections::HashSet::new();
                for seed in 1..=18 {
                    let mut h = g.clone();
                    h.set_random_seed(seed);
                    let q = begin(&mut h);
                    trig(&mut h, q, s, None, 1);
                    let m = h.stack[0].chosen_modes.as_ref().unwrap()[0];
                    assert_eq!(h.stack[0].targets.len(), usize::from(m == 2));
                    modes.insert(m);
                }
                assert!(
                    modes.contains(&0) && modes.contains(&1),
                    "observed modes {modes:?}, no targets {yes}"
                );
                assert_eq!(modes.contains(&2), !yes);
            }
            70967 => {
                g.turn.active_player = B;
                let q = step(&mut g, true);
                trig(&mut g, q, s, None, 1);
                assert!(g.stack[0].targets.is_empty());
                let x = body(&mut g, B);
                resolve(&mut g, yes);
                assert_eq!(g.player(B).unwrap().life, if yes { 18 } else { 20 });
                assert_eq!(g.battlefield.contains(&x), yes);
            }
            70991 | 70995 => {
                struct Mode(usize, ObjectId);
                impl DecisionMaker for Mode {
                    fn decide_options(
                        &mut self,
                        g: &GameState,
                        c: &SelectOptionsContext,
                    ) -> Vec<usize> {
                        if c.options.len() == 3 {
                            return vec![self.0];
                        }
                        First.decide_options(g, c)
                    }
                    fn decide_targets(&mut self, _: &GameState, _: &TargetsContext) -> Vec<Target> {
                        vec![Target::Object(self.1)]
                    }
                }
                let x = body(&mut g, B);
                g.add_counters(s, CounterType::Charge, 1).unwrap();
                let n = if yes { 1 } else { 2 };
                let a = options(&g, s).into_iter().next().unwrap();
                act(&mut g, A, a, &mut Mode(n, x)).unwrap();
                assert_eq!(g.stack[0].chosen_modes, Some(vec![n]));
                assert_eq!(
                    g.stack[0].targets,
                    if yes { vec![Target::Object(x)] } else { vec![] }
                );
                resolve(&mut g, true);
                assert_eq!(power(&g, x), 3 - yes as i32);
            }
            71094 => {
                let mut d = unit();
                d.card.subtypes.push(Subtype::Zombie);
                let y = g.create_object_from_definition(&d, B, G);
                body(&mut g, B);
                fund(&mut g, "w");
                assert!(options(&g, s).is_empty());
                if yes {
                    d.card.subtypes = vec![Subtype::Skeleton];
                }
                let x = place(&mut g, B, &d);
                activate(&mut g, s);
                assert_eq!(g.stack[0].targets, vec![Target::Object(x)]);
                resolve(&mut g, true);
                assert!(g.player(B).unwrap().graveyard.contains(&y));
                assert_eq!(g.exile.len(), 1);
            }
            71193 => {
                let x = body(&mut g, B);
                let k = g.object(x).unwrap().stable_id;
                stock(&mut g, B, if yes { 2 } else { 6 });
                g.force_next_die_roll(4);
                last(&mut g, s, vec![Target::Object(x)]);
                let id = g.find_object_by_stable_id(k).unwrap();
                let lib = &g.player(B).unwrap().library;
                assert_eq!(lib[if yes { 0 } else { 2 }], id);
            }
            71304 => {
                let a = ironsmith::compute_legal_actions(&g, A)
                    .unwrap()
                    .into_iter()
                    .find(|a| matches!(a,LegalAction::ActivateManaAbility{source,..}if *source==s))
                    .unwrap();
                act(&mut g, A, a, &mut First).unwrap();
                assert!(g.is_tapped(s));
                if yes {
                    let x = g.move_object_by_effect(s, X).unwrap();
                    g.move_object_by_effect(x, F).unwrap();
                }
                g.turn.turn_number += 2;
                g.turn.phase = Phase::Beginning;
                g.turn.step = Some(Step::Untap);
                ironsmith::turn::execute_untap_step(&mut g);
                assert_eq!(hand(&g), (!yes) as usize);
            }
            _ => unreachable!(),
        }
    }
}
fn aura(c: &Case) {
    for yes in [false, true] {
        let mut g = game();
        let s = front(&mut g, c);
        match c.id {
            70969 | 70971 => {
                let x = body(&mut g, A);
                let a = card(
                    &mut g,
                    "Pacifism",
                    if yes && c.id == 70969 { B } else { A },
                    F,
                );
                attach(&mut g, a, x);
                let nested = c.id == 70971 && yes;
                let b = if nested {
                    let b = card(&mut g, "Confiscate", A, F);
                    attach(&mut g, b, a);
                    Some(b)
                } else {
                    None
                };
                kill(&mut g, x);
                assert!(g.battlefield.contains(&x));
                assert_eq!(g.battlefield.contains(&a), nested);
                if let Some(b) = b {
                    assert!(!g.battlefield.contains(&b));
                }
            }
            71057 => {
                let x = body(&mut g, A);
                g.add_counters(x, PLUS, 1).unwrap();
                let t = if yes {
                    card(&mut g, "Uncle Istvan", B, F)
                } else {
                    body(&mut g, B)
                };
                hit(&mut g, x, t, 1);
                assert_eq!(g.damage_on(t), if yes { 0 } else { 2 });
            }
            71069 => {
                let p = card(&mut g, "Prodigal Sorcerer", B, F);
                let x = if yes { s } else { body(&mut g, A) };
                last(&mut g, p, vec![Target::Object(x)]);
                assert_eq!(g.damage_on(x), if yes { 0 } else { 1 });
            }
            71085 => {
                let n = 1 + yes as usize;
                if yes {
                    front(&mut g, c);
                }
                let top = g.create_object_from_definition(&unit(), B, L);
                g.move_object_by_effect(top, G).unwrap();
                let q = drain(&mut g);
                assert_eq!(q.entries.len(), n);
                stack(&mut g, q);
                for i in 1..=n {
                    resolve(&mut g, true);
                    assert_eq!(tokens(&g, Subtype::Zombie), i);
                    assert_eq!(g.exile.len(), 1);
                }
            }
            71413 => {
                for p in [A, B] {
                    stock(&mut g, p, 2);
                    let x = body(&mut g, if yes { p } else { A });
                    stage(&mut g, s, false, 0, vec![Target::Object(x)]);
                }
                assert_eq!(g.exile.len(), 2);
                kill(&mut g, s);
                let q = drain(&mut g);
                stack(&mut g, q);
                while !g.stack.is_empty() {
                    resolve_stack_entry_with(&mut g, &mut First)
                        .unwrap()
                        .expect_complete();
                }
                for p in [A, B] {
                    let n = (p == A || yes) as usize;
                    assert_eq!(
                        g.battlefield
                            .iter()
                            .filter(|&&x| g.is_face_down(x) && g.current_controller(x) == Some(p))
                            .count(),
                        n
                    );
                }
            }
            _ => unreachable!(),
        }
    }
}
fn types(c: &Case) {
    for yes in [false, true] {
        let mut g = game();
        match c.id {
            70996 | 71001 => {
                let mut a = unit();
                a.card.supertypes = vec![ironsmith::Supertype::Legendary];
                a.card.subtypes = vec![Subtype::Ooze];
                let mut b = a.clone();
                b.card.card_types = if yes {
                    vec![T::Artifact, T::Creature]
                } else {
                    vec![T::Enchantment]
                };
                let land = if c.id == 71001 {
                    named("Ancient Den")
                } else {
                    named("Forest")
                };
                assert_eq!(
                    g.validate_companion_definition(&c.def, &[a, b, land], 3)
                        .is_ok(),
                    yes
                );
            }
            71516 | 71518 | 71520 => {
                front(&mut g, c);
                let mut cycled = named("Glassdust Hulk");
                cycled.card.supertypes = vec![ironsmith::Supertype::Legendary];
                let x = g.create_object_from_definition(&cycled, A, H);
                card(&mut g, "Forest", A, L);
                let found = if c.id != 71520 {
                    let name = if yes { "Sol Ring" } else { "Grizzly Bears" };
                    card(&mut g, name, A, L);
                    Some(name)
                } else {
                    None
                };
                let mut top = named("Forest");
                if yes {
                    top.card.supertypes = cycled.card.supertypes.clone();
                } else {
                    top.card.subtypes = cycled.card.subtypes.clone();
                }
                g.create_object_from_definition(&top, A, L);
                fund(&mut g, "u");
                struct Blue;
                impl DecisionMaker for Blue {
                    fn decide_options(&mut self, g: &GameState, c: &SelectOptionsContext) -> Vec<usize> {
                        if c.description.starts_with("Choose how to pay pip") {
                            return vec![c.options.iter().find(|o| o.description.starts_with("{U}")).unwrap().index];
                        }
                        First.decide_options(g, c)
                    }
                }
                let cycling = options(&g, x).into_iter().next().unwrap();
                act(&mut g, A, cycling, &mut Blue).unwrap();
                assert_eq!(g.player(A).unwrap().mana_pool.total(), 0);
                assert_eq!(
                    g.stack.len(),
                    1,
                    "cycling activation should be on the stack"
                );
                resolve_stack_entry_with(&mut g, &mut Choose(true, None))
                    .unwrap()
                    .expect_complete();
                assert_eq!(hand(&g), 0);
                assert_eq!(g.player(A).unwrap().library.len(), 2);
                assert_eq!(
                    g.stack
                        .last()
                        .and_then(|e| g.current_name(e.object_id))
                        .as_deref(),
                    found
                );
            }
            _ => unreachable!(),
        }
    }
}
fn spells(c: &Case) {
    for yes in [false, true] {
        let mut g = three();
        match c.id {
            71016 => {
                stock(&mut g, A, 1);
                let x = body(&mut g, A);
                push(&mut g, &c.def, vec![Target::Object(x)]);
                if yes {
                    change(&mut g, x, Modification::AddSubtypes(vec![Subtype::Fish]));
                }
                resolve(&mut g, true);
                assert_eq!(power(&g, x), -1);
                assert_eq!(hand(&g), yes as usize);
            }
            71151 | 71455 => {
                let x = if c.id == 71151 {
                    creature(&mut g, "Returned", if yes { 4 } else { 3 }, 4)
                } else if yes {
                    card(&mut g, "Ornithopter", A, F)
                } else {
                    body(&mut g, A)
                };
                let p = card(&mut g, "Fairgrounds Warden", B, H);
                let w = g.move_object_by_effect(p, F).unwrap();
                let q = drain(&mut g);
                trig(&mut g, q, w, Some(x), 1);
                resolve(&mut g, true);
                assert_eq!(g.exile.len(), 1);
                spell(
                    &mut g,
                    &c.def,
                    A,
                    vec![if c.id == 71151 {
                        Target::Player(B)
                    } else {
                        Target::Object(w)
                    }],
                );
                assert!(g.exile.is_empty());
                if c.id == 71151 {
                    assert_eq!(g.player(A).unwrap().life, if yes { 24 } else { 20 });
                } else {
                    assert_eq!(g.player(B).unwrap().life, if yes { 17 } else { 20 });
                }
            }
            71203 => {
                let x = body(&mut g, A);
                let y = body(&mut g, A);
                change(&mut g, x, Modification::SetColors(ironsmith::ColorSet::RED));
                let id = push(&mut g, &c.def, vec![]);
                if yes {
                    let mut paid = ironsmith::OptionalCostsPaid::from_costs(&c.def.optional_costs);
                    paid.pay_times(0, 1);
                    g.object_mut(id).unwrap().optional_costs_paid = paid.clone();
                    g.stack[0].optional_costs_paid = paid;
                }
                resolve(&mut g, true);
                start(&mut g, &[x, y]);
                block(&mut g, &[]);
                damage(&mut g);
                assert_eq!(g.player(B).unwrap().life, if yes { 17 } else { 20 });
            }
            71305 => {
                let x = body(&mut g, A);
                let y = body(&mut g, B);
                if yes {
                    change(&mut g, y, Modification::ChangeController(A));
                }
                spell(
                    &mut g,
                    &c.def,
                    A,
                    vec![Target::Object(x), Target::Object(y)],
                );
                for p in [A, B] {
                    assert_eq!(g.player(p).unwrap().hand.len(), 1);
                }
            }
            71426 => {
                stock(&mut g, A, 2);
                let x = yes.then(|| body(&mut g, A));
                let s = front(&mut g, c);
                chapter(&mut g, s, x);
                resolve(&mut g, true);
                assert_eq!(hand(&g), if yes { 2 } else { 0 });
                assert_eq!(g.player(A).unwrap().library.len(), if yes { 1 } else { 2 });
            }
            71493 => {
                for _ in 0..3 {
                    card(&mut g, "Forest", C, H);
                }
                if yes {
                    card(&mut g, "Island", B, H);
                }
                spell(&mut g, &c.def, A, vec![]);
                assert!(g.player(B).unwrap().hand.is_empty());
                assert_eq!(g.player(B).unwrap().graveyard.len(), yes as usize);
                assert_eq!(g.player(C).unwrap().hand.len(), 1);
            }
            71494 | 71498 => {
                let x = body(&mut g, A);
                let y = body(&mut g, B);
                let id = g.create_object_from_definition(&c.def, A, H);
                fund(&mut g, if yes { "1ur" } else { "2u" });
                let a = offer(&g, id).unwrap();
                act(&mut g, A, a, &mut First).unwrap();
                resolve(&mut g, true);
                if c.id == 71494 {
                    change(&mut g, x, Modification::ChangeController(B));
                    change(&mut g, y, Modification::ChangeController(A));
                } else {
                    for p in [A, B] {
                        let z = body(&mut g, p);
                        assert_eq!(power(&g, z), 3);
                    }
                }
                assert_eq!(power(&g, x), if yes { 4 } else { 3 });
                assert_eq!(power(&g, y), 2);
            }
            _ => unreachable!(),
        }
    }
}
fn modes(c: &Case) {
    for yes in [false, true] {
        let mut g = game();
        stock(&mut g, A, 8);
        stock(&mut g, B, 8);
        let x = body(&mut g, B);
        let s = card(&mut g, "Sower of Temptation", A, F);
        let (ms, ts) = match c.id {
            71436 => {
                stage(&mut g, s, false, 0, vec![Target::Object(x)]);
                assert_eq!(g.current_controller(x), Some(A));
                (
                    vec![0, 1, 1, 1, 1],
                    vec![
                        Target::Object(if yes { s } else { x }),
                        Target::Player(A),
                        Target::Player(A),
                        Target::Player(A),
                        Target::Player(A),
                    ],
                )
            }
            71439 => (
                vec![1, 1, 1, 3, 3],
                vec![
                    Target::Player(A),
                    Target::Player(A),
                    Target::Player(A),
                    Target::Player(B),
                    Target::Player(B),
                ],
            ),
            71440 => {
                let a = card(&mut g, "Sol Ring", A, F);
                let b = card(&mut g, "Indestructibility", A, F);
                attach(&mut g, b, a);
                (
                    vec![1, 1, 1, 4, 4],
                    vec![
                        Target::Player(A),
                        Target::Player(A),
                        Target::Player(B),
                        Target::Object(if yes { b } else { a }),
                        Target::Object(if yes { a } else { b }),
                    ],
                )
            }
            _ => unreachable!(),
        };
        let id = push(&mut g, &c.def, ts);
        let req = ironsmith::game_loop::extract_target_requirements_from_program_with_modes(
            &g,
            c.def.spell_effect.as_ref().unwrap(),
            A,
            Some(id),
            Some(&ms),
        );
        g.stack[0].target_assignments =
            ironsmith::game_loop::build_target_assignments(&req, &g.stack[0].targets, 0).unwrap();
        g.stack[0].chosen_modes = Some(ms.clone());
        if c.id == 71439 && yes {
            run_effect(
                &mut g,
                s,
                A,
                Effect::copy_spell(ChooseSpec::SpecificObject(id)),
            );
            assert_eq!(g.stack.len(), 2);
            assert_eq!(g.stack.last().unwrap().chosen_modes.as_ref(), Some(&ms));
        }
        resolve(&mut g, true);
        match c.id {
            71436 => {
                assert!(g.is_phased_out(if yes { s } else { x }));
                if yes {
                    assert_eq!(g.current_controller(x), Some(B));
                }
                assert_eq!(hand(&g), 4);
            }
            71439 => {
                assert_eq!(g.stack.len(), yes as usize);
                if yes {
                    resolve(&mut g, true);
                }
                assert!(hand(&g) >= 3);
            }
            71440 => {
                assert_eq!(hand(&g), 2);
                assert_eq!(g.battlefield.len(), if yes { 2 } else { 3 });
            }
            _ => unreachable!(),
        }
    }
}
fn artifact(c: &Case) {
    for yes in [false, true] {
        let mut g = game();
        for d in &c.faces {
            g.register_linked_face_definition(d);
        }
        match c.id {
            71594 => {
                let mut small = vec![];
                for p in [A, B] {
                    small.push(card(&mut g, "Grizzly Bears", p, F));
                    body(&mut g, p);
                }
                if yes {
                    cast(&mut g, &c.def);
                    resolve(&mut g, true);
                } else {
                    enter(&mut g, c, A);
                }
                let q = drain(&mut g);
                stack(&mut g, q);
                assert_eq!(g.stack.len(), yes as usize);
                if yes {
                    resolve_stack_entry_with(&mut g, &mut First)
                        .unwrap()
                        .expect_complete();
                }
                assert!(small.iter().all(|x| g.battlefield.contains(x)));
                assert_eq!(g.battlefield.len(), if yes { 3 } else { 5 });
            }
            71595 | 71599 | 71600 => {
                let s = place(&mut g, B, &c.faces[1]);
                let x = body(&mut g, A);
                let dest = if c.id == 71600 {
                    let d = CardDefinitionBuilder::new(CardId::new(), "Siege")
                        .card_types(vec![T::Battle])
                        .subtypes(vec![Subtype::Siege])
                        .defense(6)
                        .build();
                    let b = place(&mut g, A, &d);
                    assert!(g.set_battle_protector(b, B));
                    At::Battle(b)
                } else {
                    At::Player(B)
                };
                if c.id == 71599 || (c.id == 71600 && yes) {
                    stock(&mut g, A, 4);
                    cast(&mut g, &named("Opt"));
                    let q = drain(&mut g);
                    stack(&mut g, q);
                    assert_eq!(g.stack.len(), 2);
                    resolve(&mut g, true);
                    resolve(&mut g, true);
                    if yes && c.id == 71599 {
                        kill(&mut g, s);
                    }
                    assert_eq!(attack(&mut g, &[(x, dest)]).is_ok(), c.id == 71600);
                } else {
                    attack(&mut g, &[(x, dest)]).unwrap();
                    if yes {
                        kill(&mut g, s);
                    }
                    g.turn.phase = Phase::NextMain;
                    g.turn.step = None;
                    g.combat = None;
                    g.turn.priority_player = Some(A);
                    let id = card(&mut g, "Opt", A, H);
                    fund(&mut g, "u");
                    g.refresh_continuous_state().unwrap();
                    g.update_cant_effects();
                    assert_eq!(offer(&g, id).is_some(), yes || c.id == 71600);
                }
            }
            71681 | 71682 => {
                let s = front(&mut g, c);
                let x = body(&mut g, if c.id == 71681 { B } else { A });
                let k = g.object(x).unwrap().stable_id;
                let e = entry(&g, s, false, 0, vec![Target::Object(x)]);
                g.push_to_stack(e);
                if yes {
                    change(
                        &mut g,
                        x,
                        Modification::ChangeController(if c.id == 71681 { A } else { B }),
                    );
                }
                let back = yes == (c.id == 71681);
                assert_eq!(g.current_controller(x), Some(if back { A } else { B }));
                resolve(&mut g, true);
                let y = g.find_object_by_stable_id(k).unwrap();
                assert_ne!(x, y);
                assert_eq!(g.battlefield.contains(&y), back);
                if back {
                    assert!(g.is_tapped(y));
                    assert_eq!(g.current_controller(y), Some(A));
                } else {
                    assert!(g.exile.contains(&y));
                    assert_eq!(tokens(&g, Subtype::Detective), 1);
                    assert!(
                        g.battlefield
                            .iter()
                            .any(|&z| g.current_has_subtype(z, Subtype::Detective)
                                && g.current_controller(z) == Some(B))
                    );
                }
            }
            _ => unreachable!(),
        }
    }
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "first" => first(c),
        "attack" => attacks(c),
        "activate" => activated(c),
        "aura" => aura(c),
        "types" => types(c),
        "spells" => spells(c),
        "modes" => modes(c),
        "artifact" => artifact(c),
        _ => unreachable!(),
    }
}
