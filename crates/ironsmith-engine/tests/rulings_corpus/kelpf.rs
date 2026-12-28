//! Alphabetical card-specific cases. Preserve identity across zone changes
//! and resolve the printed abilities on the actual card under test.
use super::myriad::{act, fund};
use super::*;
use Target::{Object as O, Player as P};
use Zone::{Battlefield as F, Exile as X, Graveyard as G, Hand as H, Library as L, Stack as S};
use ironsmith::{
    AbilityKind, AttackTarget, AttackerDeclaration,
    CardType::*,
    ChooseSpec, CombatState, DecisionMaker, Effect, LegalAction, ManaCost, ObjectFilter,
    StackEntry, Step, Subtype, Target, TriggerQueue, Until,
    continuous::{ContinuousEffect, EffectTarget, Modification},
    decision::SelectFirstDecisionMaker as First,
    decisions::context::{
        BooleanContext, NumberContext, SelectObjectsContext, SelectOptionsContext, TargetsContext,
        ViewCardsContext,
    },
    game_loop::{
        apply_attacker_declarations_with_dm, generate_and_queue_step_triggers,
        put_triggers_on_stack_with_dm, resolve_stack_entry_with, try_drain_pending_trigger_events,
    },
    ids::StableId,
    triggers::Trigger,
};
use ironsmith::{StaticAbility, decision::BlockerDeclaration};
const C: PlayerId = PlayerId(2);
const PLUS: CounterType = CounterType::PlusOnePlusOne;
#[derive(Default)]
struct D {
    yes: bool,
    last: bool,
    tag: Option<&'static str>,
    order_players: Vec<PlayerId>,
    offered: Vec<ObjectId>,
    exiled: Vec<usize>,
    ordered: Vec<ObjectId>,
    x: u32,
    prefer: Option<ObjectId>,
    targets: Vec<Target>,
    seen: Vec<ObjectId>,
    choices: Vec<PlayerId>,
    objects: Vec<(PlayerId, usize)>,
    stages: Vec<(PlayerId, Zone, CardType, String)>,
    target_menus: Vec<(PlayerId, Vec<Target>)>,
    draws_at_choice: Vec<usize>,
    attack_targets: bool,
}
impl DecisionMaker for D {
    fn decide_distribute(
        &mut self,
        _: &GameState,
        c: &ironsmith::decisions::context::DistributeContext,
    ) -> Vec<(Target, u32)> {
        assert_eq!(c.min_per_target, 1);
        assert!(!self.targets.is_empty(), "must not redistribute a copy");
        if self.targets.len() == 1 {
            vec![(self.targets[0], c.total)]
        } else {
            vec![(self.targets[0], 1), (self.targets[1], c.total - 1)]
        }
    }
    fn decide_order(
        &mut self,
        _: &GameState,
        c: &ironsmith::decisions::context::OrderContext,
    ) -> Vec<ObjectId> {
        self.order_players.push(c.player);
        self.ordered = c.items.iter().rev().map(|i| i.0).collect();
        self.ordered.clone()
    }
    fn decide_partition(
        &mut self,
        _: &GameState,
        c: &ironsmith::decisions::context::PartitionContext,
    ) -> Vec<ObjectId> {
        self.choices.push(c.player);
        c.cards.iter().take(1).map(|v| v.0).collect()
    }
    fn decide_colors(
        &mut self,
        g: &GameState,
        c: &ironsmith::decisions::context::ColorsContext,
    ) -> Vec<ironsmith::Color> {
        self.draws_at_choice.push(g.players[0].hand.len());
        if self.tag == Some("Green") {
            return vec![ironsmith::Color::Green; c.count as usize];
        }
        First.decide_colors(g, c)
    }
    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        self.yes && c.can_accept
    }
    fn decide_number(&mut self, _: &GameState, c: &NumberContext) -> u32 {
        self.x.clamp(c.min, c.max)
    }
    fn decide_targets(&mut self, g: &GameState, c: &TargetsContext) -> Vec<Target> {
        for r in &c.requirements {
            self.target_menus.push((c.player, r.legal_targets.clone()));
        }
        if self.attack_targets {
            return c
                .requirements
                .iter()
                .filter_map(|r| {
                    self.targets
                        .iter()
                        .copied()
                        .find(|t| r.legal_targets.contains(t))
                })
                .collect();
        }
        if self.targets.is_empty() {
            First.decide_targets(g, c)
        } else {
            self.targets.clone()
        }
    }
    fn decide_objects(&mut self, g: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
        self.objects.push((c.player, g.stack.len()));
        self.exiled.push(g.exile.len());
        self.offered
            .extend(c.candidates.iter().filter(|x| x.legal).map(|x| x.id));
        if let Some(x) = c
            .candidates
            .iter()
            .find(|o| o.legal)
            .and_then(|o| g.object(o.id))
        {
            if let Some(t) = x.zone_card_types().first() {
                self.stages
                    .push((c.player, x.zone, *t, c.description.clone()))
            }
        }
        let mut ids: Vec<_> = c
            .candidates
            .iter()
            .filter(|x| x.legal)
            .map(|x| x.id)
            .collect();
        ids.sort_by_key(|i| Some(*i) != self.prefer);
        ids.truncate(if self.yes {
            c.max.unwrap_or(ids.len())
        } else {
            c.min
        });
        ids
    }
    fn decide_options(&mut self, g: &GameState, c: &SelectOptionsContext) -> Vec<usize> {
        if let Some(tag) = self.tag
            && let Some(o) = c.options.iter().find(|o| {
                o.legal && o.description == tag
                    || (o.legal
                        && tag == "Kicker"
                        && o.description.to_lowercase().contains("kicker"))
            })
        {
            return vec![o.index];
        }
        if let Some(t) = self.prefer
            && let Some(o) = c.options.iter().find(|o| o.legal && o.object_id == Some(t))
        {
            return vec![o.index];
        }
        self.choices.push(c.player);
        self.draws_at_choice.push(g.players[0].hand.len());
        if self.yes
            && let Some(o) = c
                .options
                .iter()
                .find(|o| o.legal && o.description == "Confirm payment")
        {
            return vec![o.index];
        }
        if self.last {
            return vec![c.options.iter().rev().find(|o| o.legal).unwrap().index];
        }
        First.decide_options(g, c)
    }
    fn view_cards(&mut self, _: &GameState, _: PlayerId, ids: &[ObjectId], _: &ViewCardsContext) {
        self.seen.extend(ids);
    }
}
fn yes() -> D {
    D {
        yes: true,
        ..Default::default()
    }
}
fn three() -> GameState {
    let mut g = GameState::new(vec!["A".into(), "B".into(), "C".into()], 20);
    g.turn.active_player = A;
    g.turn.turn_number = 2;
    g.turn.priority_player = Some(A);
    g.turn.phase = Phase::FirstMain;
    g
}
fn body(types: Vec<CardType>) -> CardDefinitionBuilder {
    CardDefinitionBuilder::new(CardId::new(), "Sample")
        .mana_cost(ManaCost::from_generic(1))
        .card_types(types)
        .power_toughness(PowerToughness::fixed(2, 3))
}
fn make(g: &mut GameState, p: PlayerId, z: Zone, t: CardType) -> ObjectId {
    g.create_object_from_definition(&body(vec![t]).build(), p, z)
}
fn stock(g: &mut GameState, p: PlayerId, z: Zone, n: usize) {
    for _ in 0..n {
        make(g, p, z, Instant);
    }
}
fn fixture(name: &str, route: &str) -> CardDefinition {
    super::subject(&serde_json::json!({"route":route,"faces":[name]})).remove(0)
}
fn key(g: &GameState, i: ObjectId) -> StableId {
    g.object(i).unwrap().stable_id
}
fn now(g: &GameState, id: StableId) -> ObjectId {
    g.find_object_by_stable_id(id).unwrap()
}
fn zone(g: &GameState, id: StableId) -> Zone {
    g.object(now(g, id)).unwrap().zone
}
fn enter(g: &mut GameState, c: &Case) -> ObjectId {
    let i = g.create_object_from_definition(&c.def, A, F);
    g.refresh_continuous_state().unwrap();
    i
}
fn change(g: &mut GameState, i: ObjectId, m: Modification) {
    let s = g.new_object_id();
    g.effect_store.continuous_effects.add_effect(
        ContinuousEffect::new(s, A, EffectTarget::Specific(i), m).until(Until::EndOfTurn),
    );
    g.refresh_continuous_state().unwrap();
}
fn resolve(g: &mut GameState, dm: &mut D) {
    resolve_stack_entry_with(g, dm).unwrap().expect_complete();
    g.refresh_continuous_state().unwrap();
}
fn done(g: &mut GameState) {
    resolve(g, &mut yes())
}
fn play(g: &mut GameState, i: ObjectId, e: Effect) {
    g.push_to_stack(StackEntry::ability(i, A, vec![e]));
    done(g)
}
fn move_to(g: &mut GameState, i: ObjectId, z: Zone) -> ObjectId {
    let k = key(g, i);
    let s = g.new_object_id();
    play(
        g,
        s,
        Effect::move_to_zone(ChooseSpec::SpecificObject(i), z, false),
    );
    now(g, k)
}
fn spell(g: &mut GameState, c: &Case, ts: Vec<Target>) -> ObjectId {
    let i = g.create_object_from_definition(&c.def, A, S);
    g.push_to_stack(StackEntry::new(i, A).with_targets(ts));
    i
}
fn drain(g: &mut GameState) -> TriggerQueue {
    let mut q = TriggerQueue::new();
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    q
}
fn stack(g: &mut GameState, mut q: TriggerQueue) {
    put_triggers_on_stack_with_dm(g, &mut q, &mut First).unwrap();
}
fn queued(g: &mut GameState) {
    let q = drain(g);
    stack(g, q)
}
fn step(g: &mut GameState, s: Step) {
    g.turn.phase = match s {
        Step::Upkeep => Phase::Beginning,
        Step::End => Phase::Ending,
        _ => Phase::Combat,
    };
    g.turn.step = Some(s);
    let mut q = TriggerQueue::new();
    generate_and_queue_step_triggers(g, &mut q);
    stack(g, q)
}
fn attack(g: &mut GameState, id: ObjectId, p: PlayerId, t: PlayerId) {
    g.turn.phase = Phase::Combat;
    g.turn.step = Some(Step::DeclareAttackers);
    g.turn.active_player = p;
    g.turn.priority_player = Some(p);
    g.remove_summoning_sickness(id);
    g.refresh_continuous_state().unwrap();
    let mut combat = CombatState::default();
    let mut q = TriggerQueue::new();
    apply_attacker_declarations_with_dm(
        g,
        &mut combat,
        &mut q,
        &[AttackerDeclaration {
            creature: id,
            target: AttackTarget::Player(t),
        }],
        &mut First,
    )
    .unwrap();
    g.combat = Some(combat);
    stack(g, q);
}
fn actions(g: &GameState) -> Vec<LegalAction> {
    ironsmith::compute_legal_actions(g, A).unwrap()
}
fn casts(g: &GameState, id: ObjectId) -> Vec<LegalAction> {
    actions(g)
        .into_iter()
        .filter(|a| matches!(a,LegalAction::CastSpell{spell_id,..} if *spell_id==id))
        .collect()
}
fn acts(g: &GameState, id: ObjectId) -> Vec<LegalAction> {
    actions(g)
        .into_iter()
        .filter(|a| matches!(a,LegalAction::ActivateAbility{source,..} if *source==id))
        .collect()
}

fn cast_as(g: &mut GameState, p: PlayerId, d: &CardDefinition, dm: &mut D) -> ObjectId {
    let i = g.create_object_from_definition(d, p, H);
    let k = key(g, i);
    g.turn.priority_player = Some(p);
    let a = ironsmith::compute_legal_actions(g, p)
        .unwrap()
        .into_iter()
        .find(|a| matches!(a,LegalAction::CastSpell{spell_id,..} if *spell_id==i))
        .expect("castable");
    act(g, p, a, dm).unwrap();
    now(g, k)
}

use ironsmith::object::AttachmentTarget;
fn attach(g: &mut GameState, s: ObjectId, t: ObjectId) {
    assert!(g.attach_object_to_target(s, AttachmentTarget::Object(t)));
    g.refresh_continuous_state().unwrap()
}
fn typed(g: &mut GameState, sub: Subtype) -> ObjectId {
    g.create_object_from_definition(&body(vec![Creature]).subtypes(vec![sub]).build(), A, F)
}
fn tokens(g: &GameState) -> Vec<ObjectId> {
    g.battlefield
        .iter()
        .copied()
        .filter(|&i| g.object(i).unwrap().kind == ironsmith::ObjectKind::Token)
        .collect()
}
fn arrive(g: &mut GameState, c: &Case, ts: Vec<Target>) -> ObjectId {
    let s = spell(g, c, vec![]);
    let k = key(g, s);
    done(g);
    let mut q = drain(g);
    put_triggers_on_stack_with_dm(
        g,
        &mut q,
        &mut D {
            targets: ts,
            ..yes()
        },
    )
    .unwrap();
    now(g, k)
}

fn real(g: &mut GameState, n: &str, p: PlayerId, z: Zone) -> ObjectId {
    let path = n.to_lowercase().replace(",", "").replace([' ', '\''], "-");
    g.create_object_from_definition(&fixture(n, &path), p, z)
}
fn blocks(g: &mut GameState, p: PlayerId, ds: &[BlockerDeclaration]) {
    g.turn.step = Some(Step::DeclareBlockers);
    let mut co = g.combat.take().unwrap();
    let mut q = TriggerQueue::new();
    ironsmith::apply_blocker_declarations(g, &mut co, &mut q, ds, p).unwrap();
    g.combat = Some(co);
    stack(g, q);
}
fn target(g: &mut GameState, t: Vec<Target>) {
    let mut q = drain(g);
    put_triggers_on_stack_with_dm(
        g,
        &mut q,
        &mut D {
            targets: t,
            ..yes()
        },
    )
    .unwrap();
}
fn hit(g: &mut GameState, i: ObjectId, p: PlayerId) {
    use ironsmith::events::{DamageEvent, DamageTarget, EventCause};
    let ev = ironsmith::TriggerEvent::new_with_provenance(
        DamageEvent::with_cause(
            i,
            DamageTarget::Player(p),
            2,
            true,
            EventCause::combat_damage(i),
        ),
        Default::default(),
    );
    g.queue_trigger_event(Default::default(), ev);
}
fn ability(g: &mut GameState, c: &Case, i: ObjectId, n: usize, ts: Vec<Target>) {
    let (j, e) = c
        .def
        .abilities
        .iter()
        .enumerate()
        .filter_map(|(j, a)| match &a.kind {
            AbilityKind::Activated(v) => Some((j, v.effects.clone())),
            AbilityKind::Triggered(v) => Some((j, v.effects.clone())),
            _ => None,
        })
        .nth(n)
        .unwrap();
    g.push_to_stack(
        StackEntry::ability(i, A, e)
            .with_ability_index(j)
            .with_targets(ts),
    );
}
fn many(g: &mut GameState, ids: &[ObjectId], ts: Vec<Target>) {
    g.turn.phase = Phase::Combat;
    g.turn.step = Some(Step::DeclareAttackers);
    let ds: Vec<_> = ids
        .iter()
        .map(|&i| {
            g.remove_summoning_sickness(i);
            AttackerDeclaration {
                creature: i,
                target: AttackTarget::Player(B),
            }
        })
        .collect();
    g.refresh_continuous_state().unwrap();
    let mut co = CombatState::default();
    let mut q = TriggerQueue::new();
    apply_attacker_declarations_with_dm(g, &mut co, &mut q, &ds, &mut First).unwrap();
    g.combat = Some(co);
    put_triggers_on_stack_with_dm(
        g,
        &mut q,
        &mut D {
            targets: ts,
            ..yes()
        },
    )
    .unwrap();
}

fn cast(g: &mut GameState, c: &Case, cost: &str, t: Vec<Target>) -> ObjectId {
    fund(g, cost);
    cast_as(
        g,
        A,
        &c.def,
        &mut D {
            targets: t,
            ..yes()
        },
    )
}
fn activate(g: &mut GameState, s: ObjectId, t: Vec<Target>) {
    let a = acts(g, s).remove(0);
    act(
        g,
        A,
        a,
        &mut D {
            targets: t,
            ..yes()
        },
    )
    .unwrap()
}
fn watcher(g: &mut GameState, tr: Trigger) -> ObjectId {
    g.create_object_from_definition(
        &body(vec![Creature])
            .with_trigger(tr, vec![Effect::gain_life(3)])
            .build(),
        A,
        F,
    )
}
fn attack_two(g: &mut GameState, x: ObjectId, y: Option<ObjectId>, second: AttackTarget) {
    let mut ds = vec![AttackerDeclaration {
        creature: x,
        target: if y.is_some() {
            AttackTarget::Player(B)
        } else {
            second.clone()
        },
    }];
    if let Some(i) = y {
        ds.push(AttackerDeclaration {
            creature: i,
            target: second,
        });
    }
    for d in &ds {
        g.remove_summoning_sickness(d.creature);
    }
    g.turn.phase = Phase::Combat;
    g.turn.step = Some(Step::DeclareAttackers);
    g.refresh_continuous_state().unwrap();
    let mut co = CombatState::default();
    let mut q = TriggerQueue::new();
    apply_attacker_declarations_with_dm(g, &mut co, &mut q, &ds, &mut First).unwrap();
    g.combat = Some(co);
    stack(g, q);
}
fn can_block(g: &GameState, x: ObjectId, y: ObjectId) -> bool {
    ironsmith::can_block(g.object(x).unwrap(), g.object(y).unwrap(), g)
}
fn first(c: &Case) {
    let mut g = game();
    match c.id {
        41707 | 41709 | 41710 => {
            use ironsmith::{TurnRunner, TurnRunnerState as R};
            for skip_end in [false, true] {
                let mut g = game();
                // Untap occurs before the ending procedure and that trigger is discarded.
                let before = watcher(&mut g, Trigger::becomes_untapped());
                let i = watcher(
                    &mut g,
                    Trigger::exiled(ObjectFilter::default().named("Opt")),
                );
                watcher(
                    &mut g,
                    Trigger::spell_countered(None, ironsmith::PlayerFilter::Any),
                );
                g.tap(before);
                g.tap(i);
                g.turn.phase = Phase::Combat;
                g.turn.step = Some(Step::DeclareBlockers);
                g.combat = Some(CombatState::default());
                if c.id == 41709 {
                    g.turn_store.skip_current_turn_main_phases.insert(A);
                    if skip_end {
                        g.skip_next_step(A, Step::End)
                    }
                }
                let t = real(&mut g, "Opt", B, S);
                let k = key(&g, t);
                g.push_to_stack(StackEntry::new(t, B));
                spell(&mut g, c, vec![]);
                done(&mut g);
                assert!(g.stack.is_empty());
                assert_eq!(zone(&g, k), X);
                assert!(!g.is_tapped(i));
                assert!(g.turn_store.end_combat_phase_procedure_pending);
                let mut runner = TurnRunner::from_state_for_sync(R::DeclareBlockersPriority);
                let mut q = TriggerQueue::new();
                for _ in 0..9 {
                    runner.advance(&mut g, &mut q).unwrap();
                    if matches!(
                        runner.state(),
                        R::NextMainPriority | R::EndStepPriority | R::CleanupDiscard
                    ) {
                        break;
                    }
                }
                if c.id == 41709 {
                    if skip_end {
                        assert!(matches!(runner.state(), R::CleanupDiscard))
                    } else {
                        assert!(matches!(runner.state(), R::EndStepPriority))
                    }
                } else {
                    assert!(matches!(runner.state(), R::NextMainPriority));
                    stack(&mut g, q);
                    queued(&mut g);
                    assert_eq!(g.stack.len(), 1);
                    assert_eq!(g.stack[0].object_id, i);
                    done(&mut g);
                    assert_eq!(g.players[0].life, 23);
                }
            }
        }
        41715 => {
            let a = make(&mut g, B, F, Artifact);
            let b = make(&mut g, B, F, Creature);
            cast(&mut g, c, "4wb", vec![]);
            assert_eq!(g.stack[0].chosen_modes.as_deref(), Some(&[0usize][..]));
            done(&mut g);
            assert!(!g.battlefield.contains(&a));
            assert!(g.battlefield.contains(&b));
        }
        41734 | 41736 => {
            let i = enter(&mut g, c);
            g.add_counters(i, CounterType::Oil, 2).unwrap();
            hit(&mut g, i, B);
            queued(&mut g);
            done(&mut g);
            assert_eq!(g.counter_count(i, CounterType::Oil), 0);
            let x = make(&mut g, B, F, Creature);
            let y = make(&mut g, B, F, Creature);
            fund(&mut g, "4r");
            let spell = fixture("Meteor Shower", "meteor-shower");
            let s = cast_as(
                &mut g,
                A,
                &spell,
                &mut D {
                    x: 2,
                    targets: vec![O(x), O(y)],
                    ..yes()
                },
            );
            queued(&mut g);
            let alloc = g.stack[0].target_distributions[0].allocations.clone();
            if c.id == 41734 {
                let counter = real(&mut g, "Counterspell", B, S);
                g.push_to_stack(StackEntry::new(counter, B).with_targets(vec![O(s)]));
                done(&mut g);
                assert!(!g.stack.iter().any(|e| e.object_id == s));
            }
            for _ in 0..3 {
                if g.stack.last().is_some_and(|e| e.object_id == i) {
                    resolve(&mut g, &mut D::default())
                }
            }
            // The independent oil-counter trigger may still be below the copy.
            assert_eq!(
                g.stack.iter().filter(|e| !e.is_ability).count(),
                if c.id == 41734 { 1 } else { 2 }
            );
            let e = g.stack.last().unwrap();
            assert!(!e.is_ability);
            assert_ne!(e.object_id, s);
            assert_eq!(e.target_distributions[0].allocations, alloc);
            done(&mut g);
            assert_eq!((g.damage_on(x), g.damage_on(y)), (1, 2));
            if g.stack
                .last()
                .is_some_and(|e| e.is_ability && e.object_id == i)
            {
                done(&mut g);
            }
            assert_eq!(g.counter_count(i, CounterType::Oil), 1);
            assert_eq!(g.stack.len(), usize::from(c.id == 41736));
        }
        41744 => {
            let t = make(&mut g, A, F, Artifact);
            cast(&mut g, c, "1u", vec![O(t)]);
            assert!(!g.current_has_card_type(t, Creature));
            for last in [false, true] {
                let mut h = g.clone();
                resolve(&mut h, &mut D { last, ..yes() });
                assert!(h.current_has_subtype(
                    t,
                    if last {
                        Subtype::Octopus
                    } else {
                        Subtype::Frog
                    }
                ));
                assert_eq!(h.current_power(t), Some(if last { 4 } else { 1 }));
            }
        }
        41745 => {
            let x = make(&mut g, B, F, Creature);
            let k = key(&g, x);
            change(
                &mut g,
                x,
                Modification::AddAbility(StaticAbility::indestructible()),
            );
            cast(&mut g, c, "2g", vec![O(x)]);
            assert_eq!(zone(&g, k), F);
            done(&mut g);
            assert_eq!(zone(&g, k), G);
            assert_eq!(tokens(&g).len(), 2);
            assert!(
                tokens(&g)
                    .iter()
                    .all(|&t| g.current_controller(t) == Some(B))
            );
        }
        41752 => {
            let i = enter(&mut g, c);
            g.remove_summoning_sickness(i);
            let v = make(&mut g, B, F, Creature);
            change(
                &mut g,
                v,
                Modification::AddAbility(StaticAbility::snow_landwalk(Subtype::Island)),
            );
            activate(&mut g, i, vec![O(v)]);
            done(&mut g);
            assert!(!g.battlefield.contains(&v));
        }
        41786 | 41862 => {
            let v = make(&mut g, B, F, Creature);
            let w = make(&mut g, B, F, Creature);
            let i = if c.id == 41786 {
                let i = enter(&mut g, c);
                change(
                    &mut g,
                    i,
                    Modification::AddAbility(
                        StaticAbility::can_block_additional_creature_each_combat(1),
                    ),
                );
                i
            } else {
                arrive(&mut g, c, vec![]);
                done(&mut g);
                tokens(&g)[0]
            };
            change(
                &mut g,
                v,
                Modification::AddAbility(StaticAbility::vigilance()),
            );
            attack(&mut g, v, B, A);
            let mut ds = vec![BlockerDeclaration {
                blocker: i,
                blocking: v,
            }];
            if c.id == 41786 {
                g.combat
                    .as_mut()
                    .unwrap()
                    .attackers
                    .push(ironsmith::AttackerInfo {
                        creature: w,
                        target: AttackTarget::Player(A),
                    });
                ds.push(BlockerDeclaration {
                    blocker: i,
                    blocking: w,
                });
            }
            blocks(&mut g, A, &ds);
            assert_eq!(g.stack.len(), 1);
            done(&mut g);
            assert!(!g.is_tapped(v));
        }
        41806 => {
            let s = enter(&mut g, c);
            let d = CardDefinitionBuilder::new(CardId::new(), "Walker")
                .card_types(vec![Planeswalker])
                .loyalty(3)
                .build();
            let w = g.create_object_from_definition(&d, B, F);
            let mut h = g.clone();
            attack_two(&mut g, s, None, AttackTarget::Planeswalker(w));
            assert!(g.stack.is_empty());
            attack(&mut h, s, A, B);
            assert_eq!(h.stack.len(), 1);
        }
        41814 => {
            let s = enter(&mut g, c);
            g.remove_summoning_sickness(s);
            stock(&mut g, B, G, 2);
            activate(&mut g, s, vec![P(B)]);
            let mut d = yes();
            resolve(&mut g, &mut d);
            assert!(d.objects.iter().any(|o| o.0 == B));
            assert_eq!(g.exile.len(), 1);
        }
        41837 | 42169 => {
            let mut g = three();
            let s = enter(&mut g, c);
            stock(&mut g, A, L, 3);
            let x = if c.id == 41837 {
                s
            } else {
                make(&mut g, A, F, Creature)
            };
            let y = real(&mut g, "Isamaru, Hound of Konda", A, F);
            attack_two(&mut g, x, Some(y), AttackTarget::Player(C));
            done(&mut g);
            assert_eq!(g.players[0].hand.len(), 1)
        }
        41847 | 41848 => {
            let x = real(&mut g, "Sedge Scorpion", A, F);
            let s = spell(&mut g, c, vec![O(x)]);
            let k = key(&g, s);
            done(&mut g);
            let s = now(&g, k);
            assert_eq!(g.counter_count(s, CounterType::Net), 3);
            g.turn.phase = Phase::Beginning;
            g.turn.step = Some(Step::Upkeep);
            fund(&mut g, "3");
            assert!(acts(&g, s).is_empty());
            fund(&mut g, "ggg");
            for n in (0..3).rev() {
                activate(&mut g, s, vec![]);
                done(&mut g);
                assert_eq!(g.counter_count(s, CounterType::Net), n);
            }
        }
        41849 => {
            enter(&mut g, c);
            let t = make(&mut g, A, H, Enchantment);
            move_to(&mut g, t, F);
            queued(&mut g);
            assert!(g.stack.is_empty());
            fund(&mut g, "1");
            cast_as(&mut g, A, &body(vec![Enchantment]).build(), &mut yes());
            queued(&mut g);
            assert_eq!(g.stack.len(), 2);
        }
        41872 => {
            stock(&mut g, A, L, 4);
            let x = g.new_object_id();
            play(&mut g, x, Effect::draw(2));
            let s = arrive(&mut g, c, vec![]);
            let mut h = game();
            let base = enter(&mut h, c);
            assert_eq!(g.current_power(s), h.current_power(base).map(|p| p + 2));
        }
        _ => unreachable!(),
    }
}

fn crew(g: &mut GameState, s: ObjectId, pilots: &[ObjectId]) -> TriggerQueue {
    use ironsmith::{
        PriorityLoopState, PriorityResponse, game_loop::apply_priority_response_with_dm,
    };
    struct Pay(Vec<ObjectId>);
    impl DecisionMaker for Pay {
        fn decide_objects(&mut self, _: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
            for &i in &self.0 {
                assert!(c.candidates.iter().any(|o| o.id == i && o.legal));
            }
            self.0.clone()
        }
    }
    let a = acts(g, s).remove(0);
    act(g, A, a, &mut Pay(pilots.to_vec())).unwrap();
    assert!(pilots.iter().all(|&x| g.is_tapped(x)));
    let mut state = PriorityLoopState::new(g.players_in_game());
    let mut q = TriggerQueue::new();
    g.turn.priority_player = Some(A);
    for _ in 0..g.players_in_game() {
        apply_priority_response_with_dm(
            g,
            &mut q,
            &mut state,
            &PriorityResponse::PriorityAction(LegalAction::PassPriority),
            &mut First,
        )
        .unwrap();
    }
    g.refresh_continuous_state().unwrap();
    q
}
fn meld(g: &mut GameState, c: &Case) -> ObjectId {
    let rats = fixture("Graf Rats", "graf-rats");
    let scav = if c.id == 42094 {
        c.def.clone()
    } else {
        fixture("Midnight Scavengers", "midnight-scavengers")
    };
    let host = fixture("Chittering Host", "chittering-host");
    for d in [&rats, &scav, &host] {
        g.register_linked_face_definition(d);
    }
    g.create_object_from_definition(&rats, A, F);
    g.create_object_from_definition(&scav, A, F);
    step(g, Step::BeginCombat);
    done(g);
    queued(g);
    let t = g
        .battlefield
        .iter()
        .copied()
        .find(|&i| g.current_name(i).as_deref() == Some("Chittering Host"))
        .unwrap();
    assert!(g.melded_permanent(key(g, t)).is_some());
    t
}
fn middle(c: &Case) {
    let mut g = game();
    match c.id {
        41880 | 41881 => {
            let d = body(vec![Creature])
                .subtypes(vec![Subtype::Shapeshifter])
                .build();
            let mimic = g.create_object_from_definition(&c.def, A, G);
            let k = key(&g, mimic);
            let v = g.create_object_from_definition(&d, A, G);
            let j = key(&g, v);
            let r = real(&mut g, "Rise of the Dark Realms", A, S);
            g.push_to_stack(StackEntry::new(r, A));
            resolve(
                &mut g,
                &mut D {
                    tag: Some("Shapeshifter"),
                    ..yes()
                },
            );
            let s = now(&g, k);
            assert_eq!(zone(&g, k), F);
            assert_eq!(zone(&g, j), F);
            assert_eq!(g.counter_count(now(&g, j), PLUS), 0);
            let a = g.create_object_from_definition(&d, A, H);
            let a = move_to(&mut g, a, F);
            assert_eq!(g.counter_count(a, PLUS), 1);
            if c.id == 41881 {
                let donor = real(&mut g, "Grizzly Bears", A, F);
                let clone = real(&mut g, "Clone", A, S);
                let ck = key(&g, clone);
                g.push_to_stack(StackEntry::new(clone, A));
                resolve(
                    &mut g,
                    &mut D {
                        prefer: Some(donor),
                        ..yes()
                    },
                );
                assert_eq!(g.current_name(now(&g, ck)), g.current_name(donor));
                assert_eq!(g.counter_count(now(&g, ck), PLUS), 0);
                assert!(g.current_has_subtype(s, Subtype::Shapeshifter));
            }
        }
        41903 => {
            let i = enter(&mut g, c);
            g.remove_summoning_sickness(i);
            make(&mut g, A, H, Artifact);
            let a = actions(&g)
                .into_iter()
                .find(|a| matches!(a,LegalAction::ActivateManaAbility{source,..} if *source==i))
                .unwrap();
            act(&mut g, A, a, &mut D::default()).unwrap();
            assert!(g.is_tapped(i));
            assert_eq!(g.players[0].mana_pool.total(), 0);
            assert_eq!(g.players[0].hand.len(), 1);
        }
        41904 | 41913 => {
            let host = creature(&mut g, "Host", 2, 2);
            let model = creature(&mut g, "Model", 5, 6);
            let other =
                g.create_object_from_definition(&body(vec![Enchantment, Creature]).build(), A, G);
            let j = key(&g, other);
            let mut d = D {
                prefer: Some(model),
                ..yes()
            };
            if c.id == 41904 {
                // The model is selectable for copying, but cannot be the Aura's host.
                change(
                    &mut g,
                    model,
                    Modification::AddAbility(StaticAbility::protection(
                        ironsmith::ability::ProtectionFrom::CardType(Enchantment),
                    )),
                );
                let m = g.create_object_from_definition(&c.def, A, G);
                let k = key(&g, m);
                let r = real(&mut g, "Replenish", A, S);
                g.push_to_stack(StackEntry::new(r, A));
                resolve(&mut g, &mut d);
                assert_eq!(zone(&g, k), F);
                assert_eq!(zone(&g, j), F);
                assert_eq!(
                    g.object(now(&g, k)).unwrap().attached_to,
                    Some(AttachmentTarget::Object(host))
                );
                assert!(!d.offered.contains(&now(&g, j)));
                assert_eq!(g.current_name(host).as_deref(), Some("Model"));
            } else {
                spell(&mut g, c, vec![O(host)]);
                resolve(&mut g, &mut d);
                assert_eq!(g.current_name(host).as_deref(), Some("Model"));
                assert!(!d.offered.contains(&other));
            }
        }
        41928 => {
            g.create_object_from_definition(
                &body(vec![Creature])
                    .mana_cost(ManaCost::from_generic(4))
                    .build(),
                A,
                F,
            );
            cast(&mut g, c, "g", vec![]);
            resolve(
                &mut g,
                &mut D {
                    tag: Some("Green"),
                    ..yes()
                },
            );
            assert_eq!(g.players[0].mana_pool.total(), 5);
            let x = cast_as(
                &mut g,
                A,
                &fixture("Kavu Titan", "kavu-titan"),
                &mut D {
                    tag: Some("Kicker"),
                    ..yes()
                },
            );
            let k = key(&g, x);
            done(&mut g);
            assert_eq!(g.players[0].mana_pool.total(), 0);
            assert_eq!(g.counter_count(now(&g, k), PLUS), 3)
        }
        41946 => {
            let i = enter(&mut g, c);
            let k = key(&g, i);
            make(&mut g, A, H, Creature);
            make(&mut g, A, H, Creature);
            fund(&mut g, "2uu");
            for _ in 0..2 {
                let a = acts(&g, i).remove(0);
                act(&mut g, A, a, &mut D { x: 1, ..yes() }).unwrap();
            }
            assert_eq!(g.stack.len(), 2);
            done(&mut g);
            done(&mut g);
            assert_eq!(zone(&g, k), H);
            assert_eq!(g.battlefield.len(), 2)
        }
        41947 => {
            let x = enter(&mut g, c);
            let y = make(&mut g, B, F, Creature);
            let eq = real(&mut g, "Bonesplitter", A, F);
            attach(&mut g, eq, x);
            assert!(can_block(&g, x, y));
            let aura = real(&mut g, "Holy Strength", A, F);
            attach(&mut g, aura, x);
            assert!(!can_block(&g, x, y))
        }
        41951 | 41952 => {
            for n in 0..=2 {
                let mut g = game();
                let v = make(&mut g, B, F, Creature);
                let ts = if n == 0 { vec![P(B)] } else { vec![O(v), P(B)] };
                fund(&mut g, "4r");
                cast_as(
                    &mut g,
                    A,
                    &c.def,
                    &mut D {
                        x: n,
                        targets: ts,
                        ..yes()
                    },
                );
                assert_eq!(g.players[0].mana_pool.total(), 4 - 2 * n);
                done(&mut g);
                assert_eq!(g.damage_on(v), u32::from(n > 0));
                assert_eq!(g.players[1].life, 20 - (n.max(1) as i32));
            }
        }
        41972 | 42168 | 42172 => {
            enter(&mut g, c);
            let i = g.battlefield[0];
            let x = make(&mut g, A, F, Creature);
            let y = make(&mut g, A, F, Creature);
            stock(&mut g, A, L, 4);
            if c.id == 42172 {
                many(&mut g, &[i, x], vec![O(y)]);
                assert_eq!(g.stack[0].targets, vec![O(y)]);
                done(&mut g);
                assert!(!g.is_tapped(y));
            } else {
                for t in [x, y] {
                    g.add_counters(t, PLUS, 1).unwrap();
                }
                many(&mut g, &[x, y], vec![]);
                assert_eq!(g.stack.len(), 1);
                if c.id == 42168 {
                    move_to(&mut g, x, G);
                    move_to(&mut g, y, G);
                }
                done(&mut g);
                assert_eq!(g.players[0].hand.len(), 1);
            }
        }
        41981 | 42061 => {
            let i = enter(&mut g, c);
            stock(&mut g, A, L, 5);
            fund(&mut g, "3");
            move_to(&mut g, i, G);
            queued(&mut g);
            assert_eq!(g.stack.len(), 1);
            resolve(
                &mut g,
                &mut D {
                    yes: c.id == 41981,
                    ..D::default()
                },
            );
            assert_eq!(g.players[0].hand.len(), 1);
            assert_eq!(g.players[0].life, 19);
            assert_eq!(
                g.players[0].mana_pool.total(),
                if c.id == 41981 { 2 } else { 3 }
            );
        }
        42029 | 42143 => {
            enter(&mut g, c);
            if c.id == 42029 {
                let s = make(&mut g, B, F, Creature);
                make(&mut g, B, F, Land);
                g.push_to_stack(StackEntry::ability(
                    s,
                    B,
                    vec![Effect::deal_damage(2, ChooseSpec::SpecificPlayer(A)); 2],
                ));
                done(&mut g);
                queued(&mut g);
                assert_eq!(g.stack.len(), 2);
                done(&mut g);
                done(&mut g);
                assert_eq!(g.players[1].graveyard.len(), 2)
            } else {
                let s = typed(&mut g, Subtype::Human);
                let k = key(&g, s);
                play(
                    &mut g,
                    s,
                    Effect::deal_damage(1, ChooseSpec::SpecificPlayer(A)),
                );
                queued(&mut g);
                done(&mut g);
                assert_eq!(zone(&g, k), G);
            }
        }
        42050 => {
            let rock = real(&mut g, "Sol Ring", B, F);
            let other = real(&mut g, "Bonesplitter", B, F);
            spell(&mut g, c, vec![]);
            done(&mut g);
            let mut q = drain(&mut g);
            let mut d = D {
                targets: vec![O(other)],
                ..yes()
            };
            put_triggers_on_stack_with_dm(&mut g, &mut q, &mut d).unwrap();
            assert!(
                d.target_menus
                    .iter()
                    .any(|(_, ts)| ts.contains(&O(other)) && !ts.contains(&O(rock)))
            );
            done(&mut g);
            assert!(g.battlefield.contains(&rock));
            assert!(!g.battlefield.contains(&other));
        }
        42057 => {
            let s = enter(&mut g, c);
            let x = make(&mut g, B, F, Creature);
            change(
                &mut g,
                x,
                Modification::AddAbility(StaticAbility::defender()),
            );
            let pilot = make(&mut g, A, F, Creature);
            let q = crew(&mut g, s, &[pilot]);
            stack(&mut g, q);
            attack(&mut g, s, A, B);
            resolve(
                &mut g,
                &mut D {
                    last: true,
                    ..yes()
                },
            );
            assert_eq!(g.current_controller(x), Some(A));
            assert!(ironsmith::combat_state::is_attacking(
                g.combat.as_ref().unwrap(),
                x
            ));
            assert!(!g.creature_attacked_this_turn(x))
        }
        42094 | 42195 => {
            if c.id == 42094 {
                let x = make(&mut g, A, F, Creature);
                meld(&mut g, c);
                done(&mut g);
                let z = make(&mut g, A, F, Creature);
                assert_eq!(g.current_power(x), Some(3));
                assert_eq!(g.current_power(z), Some(2));
                assert!(g.object_has_ability(x, &StaticAbility::menace()));
                assert!(!g.object_has_ability(z, &StaticAbility::menace()));
            } else {
                let s = enter(&mut g, c);
                let t = meld(&mut g, c);
                done(&mut g);
                let src = g.new_object_id();
                play(
                    &mut g,
                    src,
                    Effect::move_to_zone(ChooseSpec::SpecificObject(t), G, false),
                );
                queued(&mut g);
                done(&mut g);
                assert_eq!(g.exile.len(), 2);
                fund(&mut g, "3");
                activate(&mut g, s, vec![]);
                done(&mut g);
                assert_eq!(tokens(&g).len(), 1);
                assert!(matches!(
                    g.current_name(tokens(&g)[0]).as_deref(),
                    Some("Graf Rats" | "Midnight Scavengers")
                ));
            }
        }
        42105 => {
            enter(&mut g, c);
            creature(&mut g, "Big", 6, 6);
            let v = make(&mut g, B, F, Creature);
            step(&mut g, Step::BeginCombat);
            assert_eq!(g.stack[0].targets, vec![O(v)]);
            done(&mut g);
            assert_eq!(g.current_controller(v), Some(A));
        }
        42130 => {
            for (p, t) in [(A, B), (B, A)] {
                let mut g = game();
                enter(&mut g, c);
                let x = make(&mut g, p, F, Creature);
                attack(&mut g, x, p, t);
                g.refresh_continuous_state().unwrap();
                assert_eq!(g.current_power(x), Some(3));
            }
        }
        42137 => {
            for n in [1, 2] {
                let mut g = game();
                let s = enter(&mut g, c);
                let xs: Vec<_> = (0..n)
                    .map(|_| creature(&mut g, "Pilot", 4 / n, 4))
                    .collect();
                stock(&mut g, A, L, 3);
                let q = crew(&mut g, s, &xs);
                stack(&mut g, q);
                assert_eq!(g.stack.len(), usize::from(n == 2));
                if n == 2 {
                    done(&mut g);
                }
                hit(&mut g, s, B);
                queued(&mut g);
                if n == 2 {
                    done(&mut g);
                }
                assert_eq!(g.players[0].hand.len(), if n == 2 { 2 } else { 0 });
            }
        }
        42138 | 42139 => {
            enter(&mut g, c);
            let t = g.create_object_from_definition(
                &body(vec![Creature]).subtypes(vec![Subtype::Dragon]).build(),
                A,
                H,
            );
            let t = move_to(&mut g, t, F);
            queued(&mut g);
            if c.id == 42138 {
                let d = creature(&mut g, "New model", 6, 7);
                super::prepare::copy_as(&mut g, t, d);
            } else {
                g.add_counters(t, PLUS, 3).unwrap();
            }
            done(&mut g);
            assert_eq!(tokens(&g).len(), 1);
            let i = tokens(&g)[0];
            assert_eq!(g.current_power(i), Some(if c.id == 42138 { 6 } else { 2 }));
            assert_eq!(g.counter_count(i, PLUS), 0)
        }
        42140..=42142 => {
            let mut lost = false;
            for seed in 1..=32 {
                let mut g = game();
                g.set_random_seed(seed * 0x9e3779b9);
                let s = enter(&mut g, c);
                let watch = real(&mut g, "Beastmaster Ascension", A, F);
                attack(&mut g, s, A, B);
                assert_eq!(g.stack.len(), 2);
                if (g.stack.last().unwrap().object_id == s) != (c.id == 42141) {
                    g.stack.swap(0, 1);
                }
                done(&mut g);
                if c.id != 42141 {
                    assert_eq!(g.counter_count(watch, CounterType::Quest), 1);
                }
                done(&mut g);
                assert_eq!(g.counter_count(watch, CounterType::Quest), 1);
                assert!(g.creature_attacked_this_turn(s));
                if !ironsmith::combat_state::is_attacking(g.combat.as_ref().unwrap(), s) {
                    lost = true;
                    assert!(g.is_tapped(s));
                    break;
                }
            }
            assert!(lost);
        }
        42180 => {
            let s = enter(&mut g, c);
            stock(&mut g, B, L, 2);
            let mut d = yes();
            fund(&mut g, "2");
            activate(&mut g, s, vec![P(B)]);
            resolve(&mut g, &mut d);
            assert_eq!(g.players[1].graveyard.len(), 2);
            assert_eq!(d.order_players, vec![B]);
            assert_eq!(d.ordered.len(), 2)
        }
        42182 => {
            let s = enter(&mut g, c);
            fund(&mut g, "2");
            activate(&mut g, s, vec![]);
            done(&mut g);
            assert!(g.current_has_card_type(s, Creature));
            assert!(g.current_has_subtype(s, Subtype::Treasure));
            assert!(g.current_has_subtype(s, Subtype::Shapeshifter));
        }
        _ => unreachable!(),
    }
}

fn end(c: &Case) {
    let mut g = game();
    match c.id {
        42201 | 42203 => {
            let s = enter(&mut g, c);
            let t = make(&mut g, A, F, Creature);
            let normal = make(&mut g, B, F, Creature);
            let shade = make(&mut g, B, F, Creature);
            change(
                &mut g,
                shade,
                Modification::AddAbility(StaticAbility::shadow()),
            );
            if c.id == 42203 {
                change(&mut g, t, Modification::AddAbility(StaticAbility::shadow()));
                assert!(can_block(&g, t, shade));
            }
            fund(&mut g, "3b");
            activate(&mut g, s, vec![O(t)]);
            done(&mut g);
            assert!(g.current_has_subtype(t, Subtype::Wraith));
            assert!(g.object_has_ability(t, &StaticAbility::shadow()));
            assert!(!can_block(&g, t, normal));
            assert!(can_block(&g, t, shade));
        }
        42206..=42208 => {
            stock(&mut g, A, H, 2);
            stock(&mut g, A, L, 6);
            let s = enter(&mut g, c);
            let y = typed(&mut g, Subtype::Human);
            for i in [s, y] {
                change(
                    &mut g,
                    i,
                    Modification::AddAbility(StaticAbility::vigilance()),
                );
            }
            many(&mut g, &[s, y], vec![]);
            assert!(!g.is_tapped(s) && !g.is_tapped(y));
            let mut d = yes();
            resolve(&mut g, &mut d);
            assert!(g.is_tapped(s) && g.is_tapped(y));
            assert!(ironsmith::combat_state::is_attacking(
                g.combat.as_ref().unwrap(),
                y
            ));
            assert_eq!(g.players[0].hand.len(), 4);
            assert!(g.stack.is_empty());
        }
        42223 => {
            real(&mut g, "Watchwolf", A, F);
            real(&mut g, "Llanowar Elves", B, H);
            real(&mut g, "Soul Warden", B, H);
            let x = real(&mut g, "Opt", B, H);
            cast(&mut g, c, "2b", vec![P(B)]);
            assert!(g.battlefield.is_empty());
            done(&mut g);
            assert_eq!(g.players[1].hand.len(), 1);
            assert_eq!(g.players[1].hand[0], x);
            assert_eq!(g.players[1].graveyard.len(), 2)
        }
        42230 => {
            make(&mut g, A, H, Creature);
            let s = arrive(&mut g, c, vec![]);
            resolve(&mut g, &mut D::default());
            assert_eq!(g.players[0].hand.len(), 1);
            assert_eq!(g.counter_count(s, PLUS), 0);
        }
        42231 | 42256 => {
            for p in [A, B] {
                stock(&mut g, p, H, 3);
            }
            if c.id == 42231 {
                fund(&mut g, "1b");
                let x = g.create_object_from_definition(&c.def, A, H);
                let a=casts(&g,x).into_iter().find(|a|matches!(a,LegalAction::CastSpell{casting_method,..} if casting_method.is_alternative())).unwrap();
                act(&mut g, A, a, &mut First).unwrap();
                assert!(g.stack[0].targets.is_empty());
                done(&mut g);
            } else {
                spell(&mut g, c, vec![]);
                let mut dm = yes();
                resolve(&mut g, &mut dm);
                assert_eq!(
                    dm.objects.iter().map(|e| e.0).collect::<Vec<_>>(),
                    vec![A, B]
                );
                assert_eq!(dm.exiled, vec![0, 0]);
                assert_eq!(g.exile.len(), 4);
            }
            for p in [A, B] {
                assert_eq!(g.player(p).unwrap().hand.len(), 1);
            }
        }
        42259 => {
            let s = enter(&mut g, c);
            stock(&mut g, A, L, 6);
            g.add_counters(s, CounterType::Lore, 2).unwrap();
            step(&mut g, Step::Upkeep);
            resolve(&mut g, &mut D::default());
            assert_eq!(g.counter_count(s, CounterType::Lore), 3);
            assert_eq!(g.players[0].hand.len(), 3)
        }
        42260 => {
            stock(&mut g, B, H, 4);
            let x = g.players[1].hand[3];
            let k = key(&g, x);
            let i = g.create_object_from_definition(&c.def, A, S);
            g.object_mut(i).unwrap().x_value = Some(2);
            g.push_to_stack(StackEntry::new(i, A).with_targets(vec![P(B)]).with_x(2));
            let mut dm = D {
                prefer: Some(x),
                ..yes()
            };
            resolve(&mut g, &mut dm);
            assert_eq!(dm.objects[0].0, A);
            assert_eq!(dm.order_players, vec![B]);
            assert_eq!(zone(&g, k), G);
            assert_eq!(g.players[1].graveyard.len(), 2)
        }
        42263 => {
            stock(&mut g, A, L, 5);
            spell(&mut g, c, vec![]);
            done(&mut g);
            assert_eq!(g.exile.len(), 1);
            let v = g.exile[0];
            assert!(!g.is_face_down(v));
            assert!(!casts(&g, v).is_empty())
        }
        42274 => {
            let mut g = three();
            enter(&mut g, c);
            let x = g.create_object_from_definition(
                &body(vec![Creature])
                    .subtypes(vec![Subtype::Warrior])
                    .build(),
                B,
                F,
            );
            stock(&mut g, A, L, 3);
            hit(&mut g, x, C);
            queued(&mut g);
            resolve(&mut g, &mut D::default());
            assert_eq!(g.players[0].hand.len(), 1);
            assert_eq!(g.players[0].life, 19)
        }
        42290 | 42292 => {
            for ty in [Creature, Instant] {
                let mut g = game();
                let s = enter(&mut g, c);
                let x = make(&mut g, B, H, ty);
                let k = key(&g, x);
                g.turn.phase = Phase::Combat;
                g.turn.step = Some(Step::CombatDamage);
                hit(&mut g, s, B);
                queued(&mut g);
                done(&mut g);
                assert_eq!(zone(&g, k), S);
                assert_eq!(g.stack[0].controller, A);
                done(&mut g);
                if ty == Creature {
                    assert_eq!(zone(&g, k), F);
                    assert_eq!(g.current_controller(now(&g, k)), Some(A))
                } else {
                    assert_eq!(zone(&g, k), G);
                    assert!(g.players[1].graveyard.contains(&now(&g, k)));
                }
            }
        }
        42303 | 42306 => {
            let s = enter(&mut g, c);
            let model = body(vec![Creature]).subtypes(vec![Subtype::Elf]).build();
            let p = if c.id == 42303 {
                let x = creature(&mut g, "Imitator", 1, 1);
                let y = g.create_object_from_definition(&model, A, F);
                super::prepare::copy_as(&mut g, x, y);
                x
            } else {
                g.create_token_object_from_definition(&model, A, F)
            };
            let q = crew(&mut g, s, &[p]);
            stack(&mut g, q);
            done(&mut g);
            assert_eq!(g.current_name(s), g.current_name(p));
            assert!(g.current_has_subtype(s, Subtype::Elf));
            assert_ne!(g.object(s).unwrap().kind, ironsmith::ObjectKind::Token);
            assert_eq!(g.current_power(s), Some(4));
            assert!(g.object_has_ability(s, &StaticAbility::flying()))
        }
        42314 | 42315 => {
            let s = enter(&mut g, c);
            stock(&mut g, A, L, 6);
            stock(&mut g, A, H, 2);
            fund(&mut g, "2");
            let first = g.players[0].hand[0];
            let second = g.players[0].hand[1];
            let a = casts(&g, first).remove(0);
            act(&mut g, A, a, &mut First).unwrap();
            queued(&mut g);
            assert_eq!(g.stack.len(), 2);
            if c.id == 42314 {
                done(&mut g);
                assert_ne!(g.players[0].hand[0], second);
            }
            let x = g.players[0].hand[0];
            let a = casts(&g, x).remove(0);
            act(&mut g, A, a, &mut First).unwrap();
            queued(&mut g);
            assert_eq!(g.stack.last().unwrap().object_id, s);
            assert_eq!(g.stack.len(), if c.id == 42314 { 3 } else { 4 });
        }
        42320 => {
            let i = enter(&mut g, c);
            let k = key(&g, i);
            stock(&mut g, B, L, 3);
            ability(&mut g, c, i, 0, vec![P(B)]);
            done(&mut g);
            assert_eq!(g.exile.len(), 3);
            fund(&mut g, "uu");
            let x = make(&mut g, B, S, Instant);
            g.push_to_stack(StackEntry::new(x, B));
            assert!(!acts(&g, i).is_empty());
            let y = move_to(&mut g, i, X);
            let z = move_to(&mut g, y, F);
            assert_eq!(now(&g, k), z);
            assert!(acts(&g, z).is_empty());
        }
        42322 => {
            for p in [A, B] {
                stock(&mut g, p, L, 6);
            }
            fund(&mut g, "2");
            spell(&mut g, c, vec![]);
            resolve(&mut g, &mut D { x: 2, ..yes() });
            assert_eq!(g.players[0].mana_pool.total(), 0);
            for p in [A, B] {
                assert_eq!(g.player(p).unwrap().hand.len(), 2);
            }
        }
        42359 => {
            let s = enter(&mut g, c);
            stock(&mut g, B, H, 5);
            let x = g.players[1].hand[4];
            let k = key(&g, x);
            attack(&mut g, s, A, B);
            blocks(&mut g, B, &[]);
            let mut dm = D {
                prefer: Some(x),
                ..yes()
            };
            resolve(&mut g, &mut dm);
            assert!(dm.objects.iter().any(|o| o.0 == B));
            assert_eq!(g.players[1].hand.len(), 2);
            assert_eq!(zone(&g, k), G);
            assert!(!g.battlefield.contains(&s));
        }
        42428 => {
            enter(&mut g, c);
            let i = typed(&mut g, Subtype::Illusion);
            g.add_counters(i, PLUS, 2).unwrap();
            let card = g.create_object_from_definition(
                &body(vec![Artifact])
                    .mana_cost(ManaCost::from_generic(4))
                    .build(),
                A,
                H,
            );
            let k = key(&g, card);
            move_to(&mut g, i, G);
            queued(&mut g);
            done(&mut g);
            assert_eq!(zone(&g, k), F)
        }
        42430 | 42431 => {
            let s = enter(&mut g, c);
            let x = typed(&mut g, Subtype::Hamster);
            let v = creature(&mut g, "Victim", 5, 5);
            stock(&mut g, A, L, 6);
            ability(&mut g, c, s, 2, vec![]);
            resolve(
                &mut g,
                &mut D {
                    prefer: Some(x),
                    targets: vec![O(v)],
                    ..yes()
                },
            );
            target(&mut g, vec![O(v)]);
            assert!(!g.battlefield.contains(&x));
            assert_eq!(g.stack[0].targets, vec![O(v)]);
            if c.id == 42430 {
                change(&mut g, v, Modification::AddAbility(StaticAbility::shroud()));
            }
            done(&mut g);
            let n = if c.id == 42430 { 0 } else { 2 };
            assert_eq!(g.damage_on(v), n);
            assert_eq!(g.players[0].hand.len(), n as usize)
        }
        42432 => {
            arrive(&mut g, c, vec![]);
            done(&mut g);
            assert_eq!(tokens(&g).len(), 1);
            let v = tokens(&g)[0];
            assert!(g.current_has_subtype(v, Subtype::Hamster));
            assert_eq!(g.current_name(v).as_deref(), Some("Boo"));
            assert!(g.current_has_supertype(v, ironsmith::Supertype::Legendary));
        }
        42433 => {
            let s = enter(&mut g, c);
            let i = make(&mut g, A, F, Creature);
            change(
                &mut g,
                i,
                Modification::SetPowerToughness {
                    power: 7.into(),
                    toughness: 8.into(),
                    sublayer: ironsmith::continuous::PtSublayer::Setting,
                },
            );
            g.add_counters(i, PLUS, 2).unwrap();
            fund(&mut g, "3");
            let a = acts(&g, s).remove(0);
            assert_eq!(
                (g.current_power(i), g.current_toughness(i)),
                (Some(9), Some(10))
            );
            let mut dm = D {
                x: 3,
                targets: vec![O(i)],
                ..yes()
            };
            let result = act(&mut g, A, a, &mut dm);
            assert!(
                result.is_ok(),
                "one target creature, X=3; menus {:?}, result {result:?}",
                dm.target_menus
            );
            done(&mut g);
            assert_eq!(g.current_power(i), Some(5));
            assert_eq!(g.current_toughness(i), Some(5));
            assert!(g.current_has_subtype(i, Subtype::Giant));
        }
        42443 => {
            real(&mut g, "Mentor of the Meek", A, F);
            let t = make(&mut g, A, G, Creature);
            let k = key(&g, t);
            stock(&mut g, A, L, 3);
            fund(&mut g, "1");
            spell(&mut g, c, vec![O(t)]);
            done(&mut g);
            queued(&mut g);
            assert_eq!(g.current_power(now(&g, k)), Some(3));
            assert_eq!(g.stack.len(), 1);
            done(&mut g);
            assert_eq!(g.players[0].hand.len(), 1)
        }
        42457 => {
            watcher(
                &mut g,
                Trigger::enters_battlefield_one_or_more(ObjectFilter::default().token(), None),
            );
            let a = g.create_object_from_definition(&body(vec![Artifact, Creature]).build(), A, F);
            let b = creature(&mut g, "Organic", 2, 2);
            let s = g.create_object_from_definition(&c.def, A, S);
            let mut paid = ironsmith::OptionalCostsPaid::from_costs(&c.def.optional_costs);
            paid.pay_times(0, 1);
            g.object_mut(s).unwrap().optional_costs_paid = paid.clone();
            g.push_to_stack(
                StackEntry::new(s, A)
                    .with_optional_costs_paid(paid)
                    .with_chosen_modes(Some(vec![0, 1]))
                    .with_targets(vec![O(a), O(b)]),
            );
            done(&mut g);
            queued(&mut g);
            let ts = tokens(&g);
            assert_eq!(ts.len(), 2);
            assert!(g.current_has_card_type(ts[0], Artifact));
            assert!(!g.current_has_card_type(ts[1], Artifact));
            assert_eq!(g.stack.len(), 2);
            assert_eq!(g.players[0].life, 20);
        }
        42470 | 42471 => {
            let s = enter(&mut g, c);
            let x = make(&mut g, A, F, Creature);
            let y = make(&mut g, A, F, Creature);
            let k = key(&g, x);
            attach(&mut g, s, x);
            play(
                &mut g,
                y,
                Effect::deal_damage(1, ChooseSpec::SpecificObject(x)),
            );
            queued(&mut g);
            assert_eq!(g.stack.len(), 1);
            if c.id == 42470 {
                attach(&mut g, s, y);
            }
            done(&mut g);
            assert_eq!(zone(&g, k), G);
            assert!(g.battlefield.contains(&y))
        }
        42496 => {
            let d = CardDefinitionBuilder::new(CardId::new(), "Elvish ritual")
                .card_types(vec![Kindred, Instant])
                .subtypes(vec![Subtype::Elf])
                .build();
            let t = g.create_object_from_definition(&d, A, G);
            let k = key(&g, t);
            arrive(&mut g, c, vec![O(t)]);
            done(&mut g);
            assert_eq!(zone(&g, k), H);
            assert_eq!(g.players[0].life, 20)
        }
        _ => unreachable!(),
    }
}
pub(super) fn run(c: &Case) {
    match c.id {
        41707..=41872 | 42169 => first(c),
        41880..=42195 => middle(c),
        42201..=42496 => end(c),
        _ => unreachable!(),
    }
}
