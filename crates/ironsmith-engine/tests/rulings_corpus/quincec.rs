//! Individual Sphinx through Spymaster rulings and paired controls.
use super::myriad::{act, fund};
use super::*;
use Target::{Object as O, Player as P};
use Zone::{Battlefield as BF, Exile, Graveyard as GY, Hand, Library as Lib};
use ironsmith::{
    AbilityKind, AttackTarget as At, AttackerDeclaration, ChooseSpec, CombatState, DecisionMaker,
    Effect, LegalAction, ManaCost, StackEntry, StaticAbility as SA, Step, Subtype, Target,
    TriggerQueue, Until,
    continuous::{ContinuousEffect, EffectTarget, Modification},
    decision::SelectFirstDecisionMaker as First,
    decisions::context::{
        BooleanContext, NumberContext, SelectObjectsContext, SelectOptionsContext, TargetsContext,
    },
    game_loop::{
        apply_attacker_declarations_with_dm, put_triggers_on_stack_with_dm,
        resolve_stack_entry_with, try_drain_pending_trigger_events,
    },
    object::AttachmentTarget,
};
use ironsmith::{
    ObjectFilter, decision::BlockerDeclaration, game_loop::apply_multiplayer_blocker_declarations,
};
const C: PlayerId = PlayerId(2);
fn named(name: &str) -> CardDefinition {
    let route = name.to_ascii_lowercase().replace(",", "").replace(' ', "-");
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
    apply_attacker_declarations_with_dm(g, &mut co, &mut q, &ds, &mut Pick::default())
        .map_err(|e| format!("{e:?}"))?;
    g.combat = Some(co);
    g.refresh_continuous_state().unwrap();
    Ok(q)
}
fn refresh(g: &mut GameState) {
    g.refresh_continuous_state().unwrap()
}
fn hand(g: &GameState, p: PlayerId) -> usize {
    g.player(p).unwrap().hand.len()
}
fn card(g: &mut GameState, p: PlayerId, z: Zone) -> ObjectId {
    g.create_object_from_definition(&unit(), p, z)
}
fn typed(g: &mut GameState, p: PlayerId, t: Subtype) -> ObjectId {
    let mut d = unit();
    d.card.subtypes = vec![t].into();
    place(g, p, &d)
}
fn resource(g: &mut GameState, p: PlayerId, z: Zone, n: u32) -> ObjectId {
    let d = CardDefinitionBuilder::new(CardId::new(), "Resource")
        .card_types(vec![CardType::Artifact])
        .mana_cost(ManaCost::from_generic(n))
        .build();
    g.create_object_from_definition(&d, p, z)
}
fn drain(g: &mut GameState) -> TriggerQueue {
    let mut q = TriggerQueue::new();
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    q
}
fn step(g: &mut GameState, p: PlayerId, t: Step) -> TriggerQueue {
    g.turn.active_player = p;
    g.turn.priority_player = Some(p);
    g.turn.phase = if t == Step::End {
        Phase::Ending
    } else {
        Phase::Beginning
    };
    g.turn.step = Some(t);
    refresh(g);
    let mut q = TriggerQueue::new();
    ironsmith::generate_and_queue_step_triggers(g, &mut q);
    q
}
fn pop(g: &mut GameState, d: &mut Pick) {
    resolve_stack_entry_with(g, d).unwrap().expect_complete();
    refresh(g)
}
fn resolve(g: &mut GameState, yes: bool) {
    pop(
        g,
        &mut Pick {
            skip: !yes,
            ..Default::default()
        },
    )
}
fn watch(g: &mut GameState, mut q: TriggerQueue, s: ObjectId, n: usize, d: &mut Pick) {
    q.entries.retain(|e| e.source == s);
    assert_eq!(q.entries.len(), n);
    put_triggers_on_stack_with_dm(g, &mut q, d).unwrap();
}
fn check(g: &mut GameState, q: TriggerQueue, s: ObjectId, n: usize) {
    watch(g, q, s, n, &mut Pick::default());
}
fn cast(g: &mut GameState, d: &CardDefinition, ts: Vec<Target>) {
    let x = g.create_object_from_definition(d, A, Zone::Stack);
    g.push_to_stack(StackEntry::new(x, A).with_targets(ts));
}
fn enter(g: &mut GameState, p: PlayerId, d: &CardDefinition) -> ObjectId {
    let id = g.create_object_from_definition(d, p, Hand);
    let key = g.object(id).unwrap().stable_id;
    let r = g.move_object_with_etb_processing(id, BF).unwrap();
    assert!(!r.pending && r.programs.is_empty());
    refresh(g);
    g.find_object_by_stable_id(key).unwrap()
}
fn multi() -> GameState {
    let mut g = GameState::new(vec!["A".into(), "B".into(), "C".into()], 20);
    g.turn.turn_number = 3;
    g.turn.phase = Phase::FirstMain;
    g.turn.step = None;
    g.turn.active_player = A;
    g.turn.priority_player = Some(A);
    g
}
fn change(g: &mut GameState, x: ObjectId, m: Modification) {
    let id = g.new_object_id();
    g.effect_store.continuous_effects.add_effect(
        ContinuousEffect::new(id, A, EffectTarget::Specific(x), m).until(Until::Forever),
    );
    refresh(g)
}
fn life(g: &GameState, p: PlayerId) -> i32 {
    g.player(p).unwrap().life
}
fn fill(g: &mut GameState, n: usize) {
    for _ in 0..n {
        card(g, A, Lib);
    }
}
fn at(g: &GameState, p: PlayerId, x: ObjectId) -> Option<LegalAction> {
    ironsmith::compute_legal_actions(g, p)
        .unwrap()
        .into_iter()
        .find(|a| match a {
            LegalAction::ActivateAbility { source, .. } => *source == x,
            LegalAction::CastSpell { spell_id, .. } => *spell_id == x,
            _ => false,
        })
}
fn play(g: &mut GameState, p: PlayerId, x: ObjectId, d: &mut Pick) {
    g.turn.priority_player = Some(p);
    refresh(g);
    let a = at(g, p, x).expect("legal action");
    act(g, p, a, d).unwrap();
    assert!(!g.stack.is_empty());
}
fn announce(g: &mut GameState, d: &CardDefinition, mana: &str, dm: &mut Pick) -> ObjectId {
    let x = g.create_object_from_definition(d, A, Hand);
    fund(g, mana);
    play(g, A, x, dm);
    g.stack[0].object_id
}
fn extra(g: &mut GameState, x: ObjectId, e: Effect) {
    let p = g.current_controller(x).unwrap();
    g.push_to_stack(StackEntry::ability(x, p, vec![e]));
    resolve(g, true)
}
fn kill(g: &mut GameState, x: ObjectId) {
    g.move_object_by_effect(x, GY).unwrap();
    refresh(g)
}
fn count(g: &GameState, p: PlayerId, t: Subtype) -> usize {
    g.battlefield
        .iter()
        .filter(|&&x| g.current_controller(x) == Some(p) && g.current_has_subtype(x, t))
        .count()
}
fn record(g: &mut GameState, p: PlayerId, d: &CardDefinition) -> TriggerQueue {
    let x = g.create_object_from_definition(d, p, Zone::Stack);
    g.push_to_stack(StackEntry::new(x, p));
    let ev = ironsmith::TriggerEvent::new_with_provenance(
        ironsmith::events::SpellCastEvent::from_completed_cast(x, p, Hand, g),
        Default::default(),
    );
    let mut q = TriggerQueue::new();
    q.entries.extend(ironsmith::check_triggers(g, &ev));
    q
}
fn deal(g: &mut GameState) -> TriggerQueue {
    g.turn.step = Some(Step::CombatDamage);
    let co = g.combat.clone().unwrap();
    let ev = ironsmith::execute_combat_damage_step(g, &co, false);
    let mut q = TriggerQueue::new();
    ironsmith::queue_combat_damage_triggers(g, &ev, &mut q);
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    q
}
fn real(g: &mut GameState, c: &Case) -> ObjectId {
    for f in &c.faces {
        g.register_linked_face_definition(f);
    }
    place(g, A, &c.def)
}
fn exile(g: &mut GameState, x: ObjectId) {
    g.move_object_by_effect(x, Exile).unwrap();
    refresh(g)
}
fn attach(g: &mut GameState, s: ObjectId, x: ObjectId) {
    assert!(g.attach_object_to_target(s, AttachmentTarget::Object(x)));
    refresh(g)
}
fn attack_one(g: &mut GameState, x: ObjectId) -> TriggerQueue {
    attack(g, &[(x, At::Player(B))]).unwrap()
}
fn hits(q: &TriggerQueue, s: ObjectId) -> usize {
    q.entries.iter().filter(|e| e.source == s).count()
}
fn block(g: &mut GameState, ds: &[(ObjectId, ObjectId)]) -> TriggerQueue {
    g.turn.step = Some(Step::DeclareBlockers);
    let mut co = g.combat.take().unwrap();
    let mut q = TriggerQueue::new();
    let ds = ds
        .iter()
        .map(|&(blocker, blocking)| BlockerDeclaration { blocker, blocking })
        .collect::<Vec<_>>();
    apply_multiplayer_blocker_declarations(g, &mut co, &mut q, &ds).unwrap();
    g.combat = Some(co);
    g.refresh_continuous_state().unwrap();
    q
}
use ironsmith::{
    TurnAction, TurnRunner, TurnRunnerState as State,
    decisions::context::{DistributeContext, PartitionContext, ViewCardsContext},
};
const PLUS: CounterType = CounterType::PlusOnePlusOne;
#[derive(Default)]
struct Pick {
    ts: Vec<Target>,
    skip: bool,
    seat: Option<PlayerId>,
    chosen: Vec<ObjectId>,
    prompt: Vec<PlayerId>,
    views: Vec<ObjectId>,
    parts: Vec<Vec<ObjectId>>,
    x: u32,
    split: Option<ObjectId>,
    private: bool,
}
impl Pick {
    fn aim(t: Target) -> Self {
        Self {
            ts: vec![t],
            ..Default::default()
        }
    }
}
impl DecisionMaker for Pick {
    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        self.prompt.push(c.player);
        assert!(self.prompt.len() < 20);
        !self.skip && c.can_accept
    }
    fn decide_objects(&mut self, _: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
        self.prompt.push(c.player);
        assert!(self.prompt.len() < 20);
        let mut v = c
            .candidates
            .iter()
            .filter(|o| o.legal)
            .map(|o| o.id)
            .collect::<Vec<_>>();
        v.sort_by_key(|x| {
            self.chosen
                .iter()
                .position(|z| z == x)
                .unwrap_or(usize::MAX)
        });
        v.truncate(if self.skip {
            c.min
        } else {
            c.max.unwrap_or(v.len())
        });
        v
    }
    fn decide_targets(&mut self, g: &GameState, c: &TargetsContext) -> Vec<Target> {
        if self.ts.is_empty() {
            return First.decide_targets(g, c);
        }
        c.requirements
            .iter()
            .map(|r| {
                let t = self.ts.remove(0);
                assert!(r.legal_targets.contains(&t));
                t
            })
            .collect()
    }
    fn decide_number(&mut self, _: &GameState, c: &NumberContext) -> u32 {
        self.x.clamp(c.min, c.max)
    }
    fn decide_distribute(&mut self, _: &GameState, c: &DistributeContext) -> Vec<(Target, u32)> {
        assert_eq!(c.total, self.x);
        vec![(O(self.split.unwrap()), self.x)]
    }
    fn decide_options(&mut self, g: &GameState, c: &SelectOptionsContext) -> Vec<usize> {
        if let Some(p) = self.seat {
            if !c.player_choices.is_empty() {
                return vec![c.player_choices.iter().position(|&y| y == p).unwrap()];
            }
            if let Some(o) = c
                .options
                .iter()
                .find(|o| o.legal && o.description == g.player(p).unwrap().name.to_string())
            {
                return vec![o.index];
            }
        }
        First.decide_options(g, c)
    }
    fn decide_partition(&mut self, _: &GameState, c: &PartitionContext) -> Vec<ObjectId> {
        self.parts.push(c.cards.iter().map(|x| x.0).collect());
        vec![]
    }
    fn view_cards(&mut self, _: &GameState, p: PlayerId, ids: &[ObjectId], c: &ViewCardsContext) {
        if self.private && !ids.is_empty() {
            assert_eq!(p, A);
            assert!(!c.public);
        }
        self.views.extend(ids);
    }
}
fn turn(g: &mut GameState, p: PlayerId) {
    g.turn.active_player = p;
    g.turn.priority_player = Some(p)
}
fn added(g: &mut GameState, s: ObjectId, st: Step, n: usize) {
    let q = step(g, A, st);
    check(g, q, s, n)
}
fn sba(g: &mut GameState) {
    ironsmith::apply_state_based_actions(g).unwrap();
    refresh(g)
}
fn own(g: &mut GameState, x: ObjectId, p: PlayerId) {
    change(g, x, Modification::ChangeController(p));
    assert_eq!(g.current_controller(x), Some(p))
}
fn triggered(g: &mut GameState, s: ObjectId, n: usize) {
    let q = drain(g);
    check(g, q, s, n)
}
fn barrier(g: &mut GameState, x: ObjectId, y: ObjectId, n: i32) {
    extra(g, x, Effect::deal_damage(n, ChooseSpec::SpecificObject(y)))
}
fn spider(c: &Case) {
    for yes in [false, true] {
        let mut g = multi();
        match c.id {
            61513 => {
                let s = real(&mut g, c);
                if !yes {
                    kill(&mut g, s);
                }
                fill(&mut g, 4);
                let mut r = TurnRunner::from_state_for_sync(State::NextMain);
                let mut q = TriggerQueue::new();
                let mut steps = vec![];
                for _ in 0..24 {
                    if matches!(r.state(), State::EndStep) {
                        break;
                    }
                    let a = r.advance(&mut g, &mut q).unwrap();
                    if matches!(a, TurnAction::RunPriority) {
                        if g.turn.phase == Phase::NextMain {
                            assert_eq!(hits(&q, s), usize::from(yes));
                            put_triggers_on_stack_with_dm(&mut g, &mut q, &mut First).unwrap();
                            if yes {
                                resolve(&mut g, true);
                            }
                        } else {
                            assert_eq!(g.turn.phase, Phase::Beginning);
                            steps.push(g.turn.step.unwrap());
                        }
                        r.priority_done();
                    }
                }
                assert!(matches!(r.state(), State::EndStep));
                assert_eq!(
                    steps,
                    if yes {
                        vec![Step::Upkeep, Step::Draw]
                    } else {
                        vec![]
                    }
                );
            }
            61534 => {
                let s = real(&mut g, c);
                g.add_counters(s, CounterType::Charge, 2).unwrap();
                let q = record(&mut g, A, &named("Opt"));
                watch(&mut g, q, s, 1, &mut Pick::aim(P(B)));
                if !yes {
                    kill(&mut g, s);
                }
                resolve(&mut g, true);
                assert_eq!(life(&g, B), if yes { 17 } else { 20 });
            }
            61539 => {
                let x = body(&mut g, B);
                let s = enter(&mut g, A, &c.def);
                let q = drain(&mut g);
                watch(&mut g, q, s, 1, &mut Pick::aim(O(x)));
                if !yes {
                    kill(&mut g, x);
                }
                resolve(&mut g, true);
                assert_eq!(life(&g, A), if yes { 17 } else { 20 });
                if yes {
                    assert_eq!(g.damage_on(x), 4);
                }
            }
            61547 => {
                let x = card(&mut g, A, GY);
                cast(&mut g, &c.def, vec![]);
                if yes {
                    card(&mut g, A, GY);
                } else {
                    exile(&mut g, x);
                }
                resolve(&mut g, true);
                assert_eq!(count(&g, A, Subtype::Spider), if yes { 2 } else { 0 });
            }
            61574 => {
                let s = real(&mut g, c);
                // Keep both namesakes legally in play through the legend rule.
                let mut copy = c.def.clone();
                copy.card.supertypes = vec![].into();
                let other = enter(&mut g, A, &copy);
                let q = drain(&mut g);
                assert_eq!(hits(&q, s), 0);
                assert_eq!(hits(&q, other), 1);
                let mut queue = q;
                put_triggers_on_stack_with_dm(&mut g, &mut queue, &mut First).unwrap();
                resolve(&mut g, true);
                assert_eq!(g.counter_count(s, PLUS), 1);
                g.remove_summoning_sickness(other);
                let attacker = if yes { s } else { other };
                let q = attack_one(&mut g, attacker);
                assert_eq!(hits(&q, s), usize::from(yes));
                assert_eq!(hits(&q, other), usize::from(!yes));
            }
            61595 => {
                let s = real(&mut g, c);
                let add = |g: &mut GameState| {
                    let d = named("Opt");
                    let id = g.create_object_from_definition(&d, A, Zone::Stack);
                    g.push_to_stack(StackEntry::new(id, A));
                    let e = ironsmith::TriggerEvent::new_with_provenance(
                        ironsmith::events::SpellCastEvent::from_completed_cast(id, A, Exile, g),
                        Default::default(),
                    );
                    let mut q = TriggerQueue::new();
                    q.entries.extend(ironsmith::check_triggers(g, &e));
                    q
                };
                let q = add(&mut g);
                check(&mut g, q, s, 1);
                let q = add(&mut g);
                check(&mut g, q, s, 1);
                resolve(&mut g, yes);
                assert_eq!(g.stack.len(), if yes { 4 } else { 3 });
                fill(&mut g, 6);
                if yes {
                    resolve(&mut g, true);
                }
                resolve(&mut g, true);
                assert_eq!(g.stack.len(), 2);
                resolve(&mut g, true);
                assert_eq!(g.stack.len(), if yes { 1 } else { 2 });
                let q = add(&mut g);
                assert_eq!(hits(&q, s), 0);
            }
            61602 => {
                let s = real(&mut g, c);
                g.add_counters(s, PLUS, 3).unwrap();
                let x = body(&mut g, A);
                let b = body(&mut g, B);
                attack_one(&mut g, x);
                block(&mut g, &[(b, x)]);
                if yes {
                    stage(&mut g, s, true, 1, vec![]);
                }
                deal(&mut g);
                for t in [b, x] {
                    assert_eq!(g.damage_on(t), if yes { 0 } else { 3 });
                }
            }
            61651 => {
                let x = body(&mut g, B);
                for p in [B, C] {
                    for _ in 0..2 {
                        card(&mut g, p, Lib);
                    }
                }
                let p = if yes { C } else { B };
                cast(&mut g, &c.def, vec![O(x)]);
                let mut d = Pick {
                    seat: Some(p),
                    ..Default::default()
                };
                pop(&mut g, &mut d);
                assert_eq!(g.player(B).unwrap().library.len(), 3);
                assert_eq!(d.parts.len(), 1);
                assert_eq!(d.parts[0].len(), 2);
                assert!(d.parts[0].iter().all(|&t| g.object(t).unwrap().owner == p));
            }
            _ => unreachable!(),
        }
    }
}
fn spine(c: &Case) {
    for yes in [false, true] {
        let mut g = multi();
        match c.id {
            61653 => {
                let x = body(&mut g, B);
                g.turn.phase = Phase::Combat;
                g.turn.step = Some(Step::EndCombat);
                cast(&mut g, &c.def, vec![O(x)]);
                resolve(&mut g, true);
                assert_eq!(g.current_controller(x), Some(A));
                let mut q = step(&mut g, A, Step::End);
                assert_eq!(q.entries.len(), 1);
                put_triggers_on_stack_with_dm(&mut g, &mut q, &mut First).unwrap();
                if !yes {
                    own(&mut g, x, C);
                }
                resolve(&mut g, true);
                assert_eq!(g.battlefield.contains(&x), !yes);
                assert_eq!(life(&g, A), if yes { 24 } else { 20 });
            }
            61655 => {
                let s = real(&mut g, c);
                let x = body(&mut g, B);
                g.add_counters(x, PLUS, 1).unwrap();
                g.add_counters(s, PLUS, if yes { 2 } else { 4 }).unwrap();
                play(&mut g, A, s, &mut Pick::aim(O(x)));
                sba(&mut g);
                assert_eq!(g.battlefield.contains(&s), !yes);
                resolve(&mut g, true);
                assert_eq!(g.counter_count(x, PLUS), 0);
            }
            61657 => {
                let s = real(&mut g, c);
                assert!(at(&g, A, s).is_none());
                if yes {
                    extra(&mut g, s, Effect::sacrifice_source())
                } else {
                    kill(&mut g, s);
                }
                triggered(&mut g, s, 1);
                resolve(&mut g, true);
                assert_eq!(hand(&g, A), 1);
            }
            61658 | 61660 => {
                let s = real(&mut g, c);
                let x = if c.id == 61658 {
                    real(&mut g, c);
                    typed(&mut g, A, Subtype::Sliver)
                } else {
                    change(&mut g, s, Modification::SetSubtypes(vec![Subtype::Elf]));
                    if yes {
                        typed(&mut g, A, Subtype::Sliver)
                    } else {
                        s
                    }
                };
                let p = g.current_power(x).unwrap();
                let b = body(&mut g, B);
                let d = body(&mut g, B);
                attack_one(&mut g, x);
                let pairs = if yes {
                    vec![(b, x), (d, x)]
                } else {
                    vec![(b, x)]
                };
                let mut q = block(&mut g, &pairs);
                let n = if c.id == 61658 { 2 } else { usize::from(yes) };
                assert_eq!(q.entries.len(), n);
                put_triggers_on_stack_with_dm(&mut g, &mut q, &mut First).unwrap();
                for _ in 0..n {
                    resolve(&mut g, true)
                }
                assert_eq!(g.current_power(x), Some(p + (pairs.len() * n) as i32));
            }
            61669 => {
                let src = body(&mut g, A);
                fill(&mut g, 2);
                extra(&mut g, src, Effect::draw(if yes { 2 } else { 1 }));
                let s = real(&mut g, c);
                refresh(&mut g);
                assert_eq!(g.object_has_ability(s, &SA::double_strike()), yes);
            }
            61681 => {
                let s = real(&mut g, c);
                let x = body(&mut g, B);
                let y = body(&mut g, C);
                let orig = announce(&mut g, &named("Shock"), "r", &mut Pick::aim(O(x)));
                assert_eq!(g.stack.len(), 2);
                assert_eq!(g.stack[1].object_id, s);
                let mut d = Pick {
                    ts: vec![O(y)],
                    ..Default::default()
                };
                if !yes {
                    d.ts = vec![O(x)]
                }
                pop(&mut g, &mut d);
                assert_eq!(g.stack.len(), 2);
                assert_eq!(g.stack[0].object_id, orig);
                assert_eq!(g.stack[1].targets, [O(if yes { y } else { x })]);
                for _ in 0..2 {
                    resolve(&mut g, true)
                }
                assert_eq!(
                    g.counter_count(x, CounterType::MinusOneMinusOne),
                    if yes { 2 } else { 4 }
                );
            }
            61691 | 61692 => {
                let s = real(&mut g, c);
                let x = typed(&mut g, A, Subtype::Spider);
                let y = typed(&mut g, A, Subtype::Spider);
                let ds = if yes {
                    vec![(x, At::Player(B)), (y, At::Player(B))]
                } else {
                    vec![(s, At::Player(B))]
                };
                let q = attack(&mut g, &ds).unwrap();
                check(&mut g, q, s, usize::from(yes));
                if yes {
                    resolve(&mut g, true);
                }
                assert_eq!(g.counter_count(s, PLUS), u32::from(yes));
            }
            _ => unreachable!(),
        }
    }
}
fn spirit(c: &Case) {
    for yes in [false, true] {
        let mut g = game();
        let s = real(&mut g, c);
        match c.id {
            61740 | 61742 => {
                fund(&mut g, "www");
                if c.id == 61740 {
                    enter(&mut g, A, &unit());
                } else {
                    card(&mut g, A, Hand);
                    extra(&mut g, s, Effect::discard(1));
                }
                triggered(&mut g, s, 1);
                assert_eq!(g.player(A).unwrap().mana_pool.total(), 3);
                resolve(&mut g, yes);
                assert_eq!(count(&g, A, Subtype::Spirit), usize::from(yes));
                assert_eq!(g.player(A).unwrap().mana_pool.total(), 3 - u32::from(yes));
            }
            61774 | 61775 => {
                let x = place(&mut g, A, &named("Elvish Visionary"));
                let k = g.object(x).unwrap().stable_id;
                g.add_counters(x, PLUS, 5).unwrap();
                g.tap(x);
                kill(&mut g, x);
                drain(&mut g);
                let y = g.find_object_by_stable_id(k).unwrap();
                let watcher = place(&mut g, A, &named("Soul Warden"));
                fill(&mut g, 2);
                exile(&mut g, y);
                triggered(&mut g, s, 1);
                resolve(&mut g, yes);
                assert_eq!(g.counter_count(s, PLUS), 1);
                assert!(!g.is_tapped(s));
                if yes {
                    assert_eq!(g.current_name(s).as_deref(), Some("Elvish Visionary"));
                    assert_eq!(g.current_power(s), Some(2));
                }
                let q = drain(&mut g);
                assert_eq!(hits(&q, watcher) + hits(&q, s), 0);
                assert_eq!(hand(&g, A), 0);
            }
            61782 => {
                fill(&mut g, 3);
                let w = place(&mut g, A, &named("Words of Worship"));
                extra(&mut g, w, Effect::draw(1));
                assert_eq!(hand(&g, A), 1);
                if !yes {
                    kill(&mut g, s);
                }
                stage(&mut g, w, true, 0, vec![]);
                extra(&mut g, w, Effect::draw(1));
                assert_eq!(life(&g, A), if yes { 20 } else { 25 });
                assert_eq!(hand(&g, A), 1);
            }
            61827 => {
                let y = body(&mut g, B);
                let q = step(&mut g, A, Step::Upkeep);
                check(&mut g, q, s, 1);
                assert_eq!(g.stack[0].targets, [O(s)]);
                resolve(&mut g, true);
                assert_eq!(g.damage_on(s), 3);
                assert_eq!(g.damage_on(y), 0);
            }
            61852 => {
                let x = body(&mut g, B);
                let n = if yes { 6 } else { 1 };
                barrier(&mut g, x, s, n);
                sba(&mut g);
                assert_eq!(g.battlefield.contains(&s), !yes);
                let mut q = drain(&mut g);
                assert_eq!(q.entries.len(), 1);
                put_triggers_on_stack_with_dm(&mut g, &mut q, &mut Pick::aim(P(B))).unwrap();
                resolve(&mut g, true);
                assert_eq!(life(&g, B), 20 - n);
            }
            _ => unreachable!(),
        }
    }
}
fn grave(g: &mut GameState, extra: bool) {
    card(g, B, GY);
    resource(g, B, GY, 1);
    if extra {
        g.create_object_from_definition(&named("Ornithopter"), B, GY);
    }
    g.create_object_from_definition(&named("Forest"), B, GY);
}
fn split(c: &Case) {
    for yes in [false, true] {
        let mut g = game();
        match c.id {
            61948 => {
                let ids = [0, 1, 2].map(|_| body(&mut g, B));
                let i = usize::from(yes);
                cast(&mut g, &c.def, vec![P(B)]);
                let mut d = Pick {
                    chosen: vec![ids[i], ids[2]],
                    ..Default::default()
                };
                pop(&mut g, &mut d);
                assert!(d.prompt.contains(&A));
                assert!(!d.prompt.contains(&B));
                assert_eq!(hand(&g, B), 2);
                assert!(g.battlefield.contains(&ids[1 - i]));
            }
            61952 => {
                let s = real(&mut g, c);
                let mut current = s;
                for n in 1..=if yes { 2 } else { 1 } {
                    assert!(!g.is_monstrous(current));
                    assert_eq!(g.counter_count(current, PLUS), 0);
                    stage(&mut g, current, true, 0, vec![]);
                    assert!(g.is_monstrous(current));
                    assert_eq!(g.counter_count(current, PLUS), 3);
                    triggered(&mut g, current, 1);
                    resolve(&mut g, true);
                    assert_eq!(g.battlefield.len(), 1 + n);
                    current = *g.battlefield.iter().find(|&&t| !g.is_monstrous(t)).unwrap();
                    assert_eq!(g.counter_count(current, PLUS), 0);
                }
            }
            61956 => {
                let s = enter(&mut g, A, &c.def);
                drain(&mut g);
                let y = enter(&mut g, A, &unit());
                g.create_token_object_from_definition(&unit(), A, BF);
                fill(&mut g, 5);
                let e = entry(&g, s, true, 0, vec![]);
                g.push_to_stack(e);
                if yes {
                    kill(&mut g, y);
                } else {
                    enter(&mut g, A, &unit());
                }
                resolve(&mut g, true);
                assert_eq!(hand(&g, A), if yes { 1 } else { 3 });
            }
            61963 => {
                grave(&mut g, yes);
                cast(&mut g, &c.def, vec![P(B)]);
                resolve(&mut g, true);
                let n = if yes { 3 } else { 2 };
                assert_eq!(life(&g, A), 20 + n);
                assert_eq!(g.player(A).unwrap().mana_pool.total(), n as u32);
            }
            61966 => {
                grave(&mut g, yes);
                let x = body(&mut g, A);
                let n = if yes { 3 } else { 2 };
                let mut d = Pick {
                    x: n,
                    split: Some(x),
                    ..Pick::aim(O(x))
                };
                // The fixed X is still part of the mana cost.
                announce(&mut g, &c.def, "5b", &mut d);
                assert_eq!(g.stack[0].x_value, Some(n));
                card(&mut g, B, GY);
                resolve(&mut g, true);
                assert_eq!(g.counter_count(x, PLUS), n);
            }
            _ => unreachable!(),
        }
    }
}
fn spore(c: &Case) {
    use CounterType::{Fungus, Spore};
    for yes in [false, true] {
        let mut g = multi();
        let s = real(&mut g, c);
        match c.id {
            61986 => {
                let mut d = unit();
                d.card.subtypes = if yes {
                    vec![Subtype::Fungus, Subtype::Saproling]
                } else {
                    vec![Subtype::Fungus]
                };
                let x = place(&mut g, A, &d);
                let y = place(&mut g, B, &d);
                refresh(&mut g);
                assert_eq!(g.current_power(x), Some(4));
                assert_eq!(g.current_toughness(x), Some(5));
                assert_eq!(g.current_power(y), Some(3));
            }
            61988 => {
                let x = typed(&mut g, A, Subtype::Fungus);
                let y = typed(&mut g, B, Subtype::Fungus);
                let z = body(&mut g, A);
                added(&mut g, s, Step::Upkeep, 1);
                resolve(&mut g, true);
                for id in [s, x, y, z] {
                    assert_eq!(g.counter_count(id, Spore), u32::from(id == x || id == s));
                }
            }
            61991 | 61992 => {
                let a = body(&mut g, B);
                if c.id == 61992 {
                    let mut h = game();
                    let w = real(&mut h, c);
                    let x = body(&mut h, B);
                    let y = body(&mut h, B);
                    if yes {
                        h.add_counters(w, PLUS, 7).unwrap();
                    }
                    attack_one(&mut h, w);
                    block(&mut h, &[(x, w), (y, w)]);
                    let q = deal(&mut h);
                    check(&mut h, q, w, 1);
                    sba(&mut h);
                    resolve(&mut h, true);
                    assert_eq!(life(&h, A), 21);
                    assert_eq!(count(&h, A, Subtype::Saproling), 1);
                } else {
                    barrier(&mut g, a, s, if yes { 8 } else { 1 });
                    sba(&mut g);
                    assert_eq!(g.battlefield.contains(&s), !yes);
                    let mut q = drain(&mut g);
                    assert_eq!(q.entries.len(), 1);
                    put_triggers_on_stack_with_dm(&mut g, &mut q, &mut First).unwrap();
                    resolve(&mut g, true);
                    assert_eq!(life(&g, A), 21);
                    assert_eq!(count(&g, A, Subtype::Saproling), 1);
                }
            }
            61998..=62000 => {
                let x = if c.id == 61998 && !yes {
                    resource(&mut g, A, BF, 1)
                } else {
                    body(&mut g, B)
                };
                let n = if yes { 2 } else { 1 };
                g.add_counters(x, Fungus, n).unwrap();
                let t = real(&mut g, c);
                if c.id == 62000 {
                    kill(&mut g, s);
                    let mut q = drain(&mut g);
                    assert_eq!(q.entries.len(), 1);
                    put_triggers_on_stack_with_dm(&mut g, &mut q, &mut First).unwrap();
                    resolve(&mut g, true);
                    assert_eq!(g.counter_count(x, Fungus), 0);
                    assert!(g.battlefield.contains(&t));
                } else {
                    kill(&mut g, x);
                    let mut q = drain(&mut g);
                    let expected = usize::from(c.id == 61999 || yes);
                    assert_eq!(hits(&q, s), expected);
                    assert_eq!(hits(&q, t), expected);
                    put_triggers_on_stack_with_dm(&mut g, &mut q, &mut First).unwrap();
                    for _ in 0..(2 * expected) {
                        resolve(&mut g, true);
                    }
                    assert_eq!(count(&g, A, Subtype::Saproling), 2 * expected * n as usize);
                }
            }
            62001 => {
                let x = body(&mut g, B);
                let y = body(&mut g, C);
                let z = body(&mut g, A);
                attach(&mut g, s, x);
                let p = if yes { C } else { A };
                stage(&mut g, s, false, 0, vec![P(p)]);
                assert!(g.battlefield.contains(&x));
                assert_eq!(g.battlefield.contains(&y), !yes);
                assert_eq!(g.battlefield.contains(&z), yes);
            }
            62002 => {
                place(&mut g, A, &named("Muraganda Petroglyphs"));
                let x = body(&mut g, A);
                let y = body(&mut g, B);
                refresh(&mut g);
                assert_eq!(g.current_power(x), Some(3));
                assert_eq!(g.current_power(y), Some(5));
                assert_eq!(g.counter_count(x, Spore), 0);
                kill(&mut g, s);
                assert_eq!(g.current_power(x), Some(5));
            }
            62003 => {
                let x = place(&mut g, A, &named("Thallid"));
                let n = if yes { 3 } else { 2 };
                g.add_counters(x, Spore, n).unwrap();
                refresh(&mut g);
                let actions = ironsmith::compute_legal_actions(&g, A)
                    .unwrap()
                    .into_iter()
                    .filter(|a| matches!(a,LegalAction::ActivateAbility{source,..}if *source==x))
                    .collect::<Vec<_>>();
                assert_eq!(actions.len(), if yes { 2 } else { 1 });
                let mut paid = vec![];
                for a in actions {
                    let mut h = g.clone();
                    act(&mut h, A, a, &mut First).unwrap();
                    paid.push(n - h.counter_count(x, Spore));
                    resolve(&mut h, true);
                    assert_eq!(count(&h, A, Subtype::Saproling), 1);
                }
                paid.sort();
                assert_eq!(paid, if yes { vec![2, 3] } else { vec![2] });
            }
            _ => unreachable!(),
        }
    }
}
fn spring(c: &Case) {
    for yes in [false, true] {
        let mut g = game();
        match c.id {
            62010 => {
                fill(&mut g, 12);
                let s = enter(&mut g, A, &c.def);
                triggered(&mut g, s, 1);
                g.add_counters(s, PLUS, 2).unwrap();
                refresh(&mut g);
                let n = g.current_power(s).unwrap() as usize;
                if yes {
                    kill(&mut g, s);
                }
                let mut d = Pick::default();
                pop(&mut g, &mut d);
                assert_eq!(d.parts.len(), 1);
                assert_eq!(d.parts[0].len(), n);
            }
            62021 => {
                let x = place(&mut g, B, &named("Forest"));
                let a = g.create_object_from_definition(&c.def, A, Hand);
                let key = g.object(a).unwrap().stable_id;
                fund(&mut g, "g");
                assert!(at(&g, A, a).is_none());
                let y = place(&mut g, B, &named("Swamp"));
                play(&mut g, A, a, &mut Pick::aim(O(y)));
                resolve(&mut g, true);
                let z = g.find_object_by_stable_id(key).unwrap();
                assert_eq!(
                    g.object(z).unwrap().attached_to,
                    Some(AttachmentTarget::Object(y))
                );
                if yes {
                    change(&mut g, y, Modification::SetSubtypes(vec![Subtype::Forest]));
                }
                sba(&mut g);
                assert_eq!(g.battlefield.contains(&z), !yes);
                assert!(g.battlefield.contains(&x));
                if yes {
                    assert!(
                        g.player(A)
                            .unwrap()
                            .graveyard
                            .contains(&g.find_object_by_stable_id(key).unwrap())
                    );
                }
            }
            62041 => {
                let x = place(&mut g, B, &named("Glorious Anthem"));
                let y = place(&mut g, B, &named("Propaganda"));
                let mine = place(&mut g, A, &named("Propaganda"));
                g.add_counters(x, CounterType::Shield, 1).unwrap();
                resource(&mut g, A, Lib, if yes { 5 } else { 1 });
                resource(&mut g, B, Lib, 3);
                cast(&mut g, &c.def, vec![O(x)]);
                resolve(&mut g, true);
                assert_eq!(g.battlefield.contains(&x), !yes);
                assert_eq!(g.battlefield.contains(&y), !yes);
                assert!(g.battlefield.contains(&mine));
            }
            62056 => {
                let x = body(&mut g, A);
                let s = real(&mut g, c);
                if yes {
                    g.object_mut(s).unwrap().apply_bestow_cast_overlay();
                    attach(&mut g, s, x);
                }
                fund(&mut g, "1g");
                let land = enter(&mut g, A, &named("Forest"));
                triggered(&mut g, s, 1);
                resolve(&mut g, false);
                assert_eq!(g.player(A).unwrap().mana_pool.total(), 2);
                let tok = *g
                    .battlefield
                    .iter()
                    .find(|&&id| id != s && id != x && id != land)
                    .unwrap();
                assert!(g.current_has_subtype(tok, Subtype::Insect));
                assert_eq!(
                    (g.current_power(tok), g.current_toughness(tok)),
                    (Some(1), Some(1))
                );
            }
            62063 | 62065 => {
                let s = real(&mut g, c);
                let x = typed(&mut g, A, Subtype::Goat);
                let y = typed(&mut g, A, Subtype::Goat);
                let n = if yes { 2 } else { 0 };
                let a = ironsmith::compute_legal_actions(&g, A)
                    .unwrap()
                    .into_iter()
                    .filter(
                        |a| matches!(a,LegalAction::ActivateManaAbility{source,..}if *source==s),
                    )
                    .max_by_key(|a| match a {
                        LegalAction::ActivateManaAbility { ability_index, .. } => *ability_index,
                        _ => 0,
                    })
                    .unwrap();
                act(
                    &mut g,
                    A,
                    a,
                    &mut Pick {
                        x: n,
                        skip: !yes,
                        ..Default::default()
                    },
                )
                .unwrap();
                assert_eq!(g.player(A).unwrap().mana_pool.total(), n);
                assert_eq!(life(&g, A), 20 + n as i32);
                for id in [x, y] {
                    assert_eq!(g.battlefield.contains(&id), !yes);
                }
            }
            _ => unreachable!(),
        }
    }
}
fn spy(c: &Case) {
    for yes in [false, true] {
        let mut g = game();
        match c.id {
            62109 | 62110 => {
                fill(&mut g, 5);
                let x = body(&mut g, A);
                let y = body(&mut g, A);
                let z = body(&mut g, B);
                g.add_counters(y, PLUS, 2).unwrap();
                cast(&mut g, &c.def, vec![]);
                if c.id == 62109 && !yes {
                    kill(&mut g, y);
                }
                let mut d = Pick {
                    chosen: if yes { vec![x, y] } else { vec![y, x] },
                    ..Default::default()
                };
                pop(&mut g, &mut d);
                let both = c.id == 62110 || yes;
                assert_eq!(hand(&g, A), if both { 2 } else { 0 });
                assert_eq!(g.current_power(x), Some(if both { 5 } else { 3 }));
                assert_eq!(g.object_has_ability(x, &SA::trample()), both);
                if both {
                    assert_eq!(g.current_power(y), Some(7));
                    assert!(g.object_has_ability(y, &SA::trample()));
                }
                assert_eq!(g.current_power(z), Some(3));
            }
            62111 => {
                let s = real(&mut g, c);
                let t = real(&mut g, c);
                let a = body(&mut g, B);
                let b = body(&mut g, B);
                let x = card(&mut g, B, GY);
                let y = card(&mut g, B, GY);
                turn(&mut g, B);
                attack(&mut g, &[(a, At::Player(A)), (b, At::Player(A))]).unwrap();
                for (id, target) in [(s, a), (t, b)] {
                    let e = entry(&g, id, true, 0, vec![O(x), O(y), O(target)]);
                    g.push_to_stack(e);
                }
                resolve(&mut g, true);
                assert_eq!(hand(&g, B), 2);
                assert!(!g.battlefield.contains(&b));
                if yes {
                    exile(&mut g, a);
                }
                resolve(&mut g, true);
                assert_eq!(hand(&g, B), 2);
                assert!(!g.battlefield.contains(&a));
                assert_eq!(
                    g.player(B).unwrap().graveyard.len(),
                    if yes { 1 } else { 2 }
                );
            }
            62116 => {
                let s = real(&mut g, c);
                let x = body(&mut g, A);
                if yes {
                    attach(&mut g, s, x);
                }
                for (name, gained) in [
                    ("Grizzly Bears", true),
                    ("Insectile Aberration", true),
                    ("Zombie Token", false),
                    ("Goblin Token", false),
                    ("Wandering Fumarole", false),
                    ("Isamaru, Hound of Konda", false),
                ] {
                    let before = life(&g, A);
                    extra(
                        &mut g,
                        s,
                        Effect::gain_life(ironsmith::Value::Count(
                            ObjectFilter::creature().named(name),
                        )),
                    );
                    assert_eq!(life(&g, A) - before, i32::from(yes && gained), "{name}");
                }
            }
            62117 => {
                let x = card(&mut g, B, Hand);
                let top = card(&mut g, B, Lib);
                let z = body(&mut g, B);
                if yes {
                    assert!(g.set_face_down(z));
                }
                fill(&mut g, 4);
                cast(&mut g, &c.def, vec![P(B)]);
                let mut d = Pick {
                    private: true,
                    ..Default::default()
                };
                pop(&mut g, &mut d);
                assert!(d.views.contains(&x) && d.views.contains(&top));
                assert_eq!(d.views.contains(&z), yes);
                assert_eq!(hand(&g, B), 1);
            }
            62127 => {
                let s = real(&mut g, c);
                let x = body(&mut g, A);
                let y = body(&mut g, B);
                let l = place(&mut g, A, &named("Spirit of the Labyrinth"));
                fill(&mut g, 3);
                extra(&mut g, l, Effect::draw(1));
                let z = g.player(A).unwrap().hand[0];
                exile(&mut g, z);
                if yes {
                    exile(&mut g, l);
                }
                kill(&mut g, y);
                drain(&mut g);
                assert_eq!(hand(&g, A), 0);
                stage(&mut g, s, true, 1, vec![O(x)]);
                assert_eq!(hand(&g, A), 0);
                assert_eq!(g.counter_count(x, PLUS), u32::from(yes));
            }
            _ => unreachable!(),
        }
    }
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "spider" => spider(c),
        "spine" => spine(c),
        "spirit" => spirit(c),
        "split" => split(c),
        "spore" => spore(c),
        "spring" => spring(c),
        "spy" => spy(c),
        _ => unreachable!(),
    }
}
