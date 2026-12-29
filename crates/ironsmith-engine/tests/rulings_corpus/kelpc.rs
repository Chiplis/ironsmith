//! Alphabetical card-specific cases. Preserve identity across zone changes
//! and resolve the printed abilities on the actual card under test.
use super::myriad::{act, fund};
use super::*;
use Target::{Object as O, Player as P};
use Zone::{Battlefield as F, Exile as X, Graveyard as G, Hand as H, Library as L, Stack as S};
use ironsmith::{
    AbilityKind, AttackTarget, AttackerDeclaration, AttackerInfo,
    CardType::*,
    ChooseSpec, ColorSet, CombatState, DecisionMaker, Effect, LegalAction, ManaCost, ManaSymbol,
    ObjectFilter, StackEntry, StaticAbility, Step, Subtype, Target, TriggerQueue, Until,
    continuous::{ContinuousEffect, EffectTarget, Modification},
    decision::SelectFirstDecisionMaker as First,
    decisions::context::{
        BooleanContext, NumberContext, SelectObjectsContext, SelectOptionsContext, TargetsContext,
        ViewCardsContext,
    },
    game_loop::{
        apply_attacker_declarations_with_dm, execute_combat_damage_step,
        extract_target_requirements_from_program_with_modes as reqs,
        generate_and_queue_step_triggers, put_triggers_on_stack_with_dm,
        queue_combat_damage_triggers, resolve_stack_entry_with, try_drain_pending_trigger_events,
    },
    ids::StableId,
    triggers::Trigger,
};
const C: PlayerId = PlayerId(2);
const PLUS: CounterType = CounterType::PlusOnePlusOne;
#[derive(Default)]
struct D {
    yes: bool,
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
        if let Some(x) = c
            .candidates
            .iter()
            .find(|o| o.legal)
            .and_then(|o| g.object(o.id))
        {
            // Ignore mandatory ordering of an already selected discard pile.
            if c.candidates.iter().filter(|o| o.legal).count() > c.min
                && let Some(t) = x.zone_card_types().first()
            {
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
fn program(g: &mut GameState, c: &Case, s: ObjectId, ts: Vec<Target>) {
    let act = matches!(c.id, 40364 | 40366 | 40368..=40370 | 40399 | 40402 | 40667);
    let (j, e) = c
        .def
        .abilities
        .iter()
        .enumerate()
        .filter_map(|(j, a)| match &a.kind {
            AbilityKind::Activated(v) if act => Some((j, v.effects.clone())),
            AbilityKind::Triggered(v) if !act => Some((j, v.effects.clone())),
            _ => None,
        })
        .next_back()
        .unwrap();
    g.push_to_stack(
        StackEntry::ability(s, A, e)
            .with_ability_index(j)
            .with_targets(ts),
    );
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
fn combat(g: &mut GameState, ds: &[(ObjectId, PlayerId)]) -> TriggerQueue {
    g.turn.phase = Phase::Combat;
    g.turn.step = Some(Step::CombatDamage);
    let mut co = CombatState::default();
    for &(i, p) in ds {
        co.attackers.push(AttackerInfo {
            creature: i,
            target: AttackTarget::Player(p),
        });
    }
    g.combat = Some(co.clone());
    let ev = execute_combat_damage_step(g, &co, false);
    let mut q = TriggerQueue::new();
    queue_combat_damage_triggers(g, &ev, &mut q);
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    q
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
fn magus(c: &Case) {
    let mut g = game();
    match c.id {
        40364 | 40366 => {
            let mut g = three();
            let s = enter(&mut g, c);
            g.remove_summoning_sickness(s);
            fund(&mut g, "3");
            let own = make(&mut g, A, F, Creature);
            let first = make(&mut g, B, F, Creature);
            let second = make(&mut g, B, F, Creature);
            let third = make(&mut g, C, F, Creature);
            let a = acts(&g, s).remove(0);
            let mut dm = D {
                attack_targets: true,
                targets: vec![O(own), P(B), O(first)],
                ..yes()
            };
            act(&mut g, A, a, &mut dm).unwrap();
            assert_eq!(g.stack[0].targets, vec![O(own), O(first)]);
            assert_eq!(dm.target_menus.first().unwrap().0, A);
            assert_eq!(dm.target_menus.last().unwrap().0, B);
            if c.id == 40364 {
                let j = g.create_object_from_definition(
                    &fixture("Deflecting Swat", "deflecting-swat"),
                    A,
                    S,
                );
                let target = g.stack[0].target_id();
                g.push_to_stack(StackEntry::new(j, A).with_targets(vec![O(target)]));
                let mut d = D {
                    attack_targets: true,
                    targets: vec![O(own), O(second)],
                    ..yes()
                };
                resolve(&mut g, &mut d);
                let choices = &d.target_menus.last().unwrap().1;
                assert!(choices.contains(&O(second)) && !choices.contains(&O(third)));
                assert_eq!(g.stack[0].targets, vec![O(own), O(second)]);
            }
            done(&mut g);
            assert!(g.is_tapped(own));
            assert!(g.is_tapped(if c.id == 40364 { second } else { first }));
        }
        40368..=40370 => {
            let mut g = three();
            let s = g.create_object_from_definition(&c.def, A, G);
            for (p, n) in [(A, 3), (B, 2), (C, usize::from(c.id != 40368))] {
                stock(&mut g, p, H, n);
                for _ in 0..n {
                    make(&mut g, p, F, Land);
                    let d = body(vec![Creature])
                        .with_trigger(Trigger::this_dies(), vec![Effect::gain_life(1)])
                        .build();
                    g.create_object_from_definition(&d, p, F);
                }
            }
            program(&mut g, c, s, vec![]);
            let mut dm = yes();
            resolve(&mut g, &mut dm);
            let kept = usize::from(c.id != 40368);
            for p in [A, B, C] {
                assert_eq!(g.player(p).unwrap().hand.len(), kept);
                for ty in [Land, Creature] {
                    assert_eq!(
                        g.battlefield
                            .iter()
                            .filter(|&&i| g.current_controller(i) == Some(p)
                                && g.current_has_card_type(i, ty))
                            .count(),
                        kept
                    );
                }
            }
            assert!(g.stack.is_empty());
            let q = drain(&mut g);
            assert_eq!(q.entries.len(), 5 - 2 * kept);
            if c.id == 40370 {
                let mut choices: Vec<_> = dm
                    .stages
                    .iter()
                    .filter(|(p, z, _, _)| *p != C && (*z == H || *z == F))
                    .map(|(p, z, t, _)| (*p, *z, *t))
                    .collect();
                choices.dedup();
                assert_eq!(
                    choices,
                    vec![
                        (A, F, Land),
                        (B, F, Land),
                        (A, H, Instant),
                        (B, H, Instant),
                        (A, F, Creature),
                        (B, F, Creature)
                    ],
                    "{:?}",
                    dm.stages
                );
            }
        }
        40372 | 40374 => {
            let s = enter(&mut g, c);
            if c.id == 40372 {
                let i = g.create_token_object_from_definition(&body(vec![Creature]).build(), B, F);
                change(&mut g, i, Modification::ChangeController(A));
                assert_eq!(g.current_controller(i), Some(A));
                move_to(&mut g, i, G);
                queued(&mut g);
                done(&mut g);
                assert!(!g.battlefield.contains(&s));
                assert_eq!(g.exile.len(), 1);
            } else {
                for active in [false, true] {
                    let mut h = g.clone();
                    if !active {
                        h.move_object_by_effect(s, G).unwrap();
                        drain(&mut h);
                    }
                    let i = make(&mut h, A, F, Creature);
                    move_to(&mut h, i, G);
                    let q = drain(&mut h);
                    assert_eq!(q.entries.len(), usize::from(active));
                }
            }
        }
        40377 | 40378 => {
            enter(&mut g, c);
            let next = make(&mut g, A, L, Land);
            let land = make(&mut g, A, L, Land);
            let a = LegalAction::PlayLand { land_id: land };
            assert!(actions(&g).contains(&a));
            let mut h = g.clone();
            h.turn.phase = Phase::Combat;
            h.turn.step = Some(Step::BeginCombat);
            assert!(!actions(&h).contains(&a));
            let mut h = g.clone();
            let src = h.new_object_id();
            h.push_to_stack(StackEntry::ability(src, A, vec![Effect::gain_life(1)]));
            assert!(!actions(&h).contains(&a));
            act(&mut g, A, a, &mut First).unwrap();
            assert!(!actions(&g).contains(&LegalAction::PlayLand { land_id: next }));
        }
        40382 => {
            stock(&mut g, A, H, 7);
            stock(&mut g, A, L, 4);
            for _ in 0..2 {
                let s = enter(&mut g, c);
                g.remove_summoning_sickness(s);
                let a = acts(&g, s).remove(0);
                act(&mut g, A, a, &mut First).unwrap();
            }
            assert_eq!(g.stack.len(), 2);
            done(&mut g);
            done(&mut g);
            assert_eq!(g.players[0].hand.len(), 9);
        }
        40396 => {
            let s = enter(&mut g, c);
            g.remove_summoning_sickness(s);
            let d = body(vec![Creature])
                .color_indicator(ColorSet::GREEN)
                .build();
            let other = g.create_object_from_definition(&d, A, F);
            g.create_object_from_definition(&d, A, L);
            change(&mut g, s, Modification::SetColors(ColorSet::BLUE));
            fund(&mut g, "g");
            let a = acts(&g, s).remove(0);
            act(
                &mut g,
                A,
                a,
                &mut D {
                    prefer: Some(other),
                    ..yes()
                },
            )
            .unwrap();
            assert!(g.battlefield.is_empty());
            assert_eq!(g.players[0].graveyard.len(), 2);
            done(&mut g);
            assert_eq!(g.battlefield.len(), 1);
        }
        40399 | 40402 => {
            let mut g = three();
            let s = enter(&mut g, c);
            let i = make(&mut g, B, F, Artifact);
            g.tap(i);
            program(&mut g, c, s, vec![O(i)]);
            done(&mut g);
            assert_eq!(g.current_controller(i), Some(A));
            assert!(!g.is_tapped(i));
            if c.id == 40399 {
                g.effect_store.continuous_effects.cleanup_end_of_turn();
                g.refresh_continuous_state().unwrap();
            } else {
                change(&mut g, i, Modification::ChangeController(C));
            }
            assert_eq!(
                g.current_controller(i),
                Some(if c.id == 40399 { B } else { C })
            );
            assert!(!g.is_tapped(i));
            queued(&mut g);
            done(&mut g);
            assert!(g.is_tapped(i));
        }
        40403 => {
            enter(&mut g, c);
            let mut q = TriggerQueue::new();
            generate_and_queue_step_triggers(&mut g, &mut q);
            stack(&mut g, q);
            resolve(&mut g, &mut D::default());
            assert_eq!(g.players[0].mana_pool.green, 2);
        }
        _ => unreachable!(),
    }
}
fn majestic(c: &Case) {
    let mut g = game();
    let s = enter(&mut g, c);
    match c.id {
        40439 | 40442 | 40443 | 40444 => {
            let x = make(&mut g, A, F, Creature);
            step(&mut g, Step::BeginCombat);
            if c.id == 40444 {
                for color in [ColorSet::RED, ColorSet::WHITE] {
                    change(
                        &mut g,
                        x,
                        Modification::AddAbility(StaticAbility::hexproof_from(
                            ObjectFilter::default().with_colors(color),
                        )),
                    );
                }
            } else {
                for _ in 0..2 {
                    change(&mut g, x, Modification::AddAbility(StaticAbility::flying()));
                }
            }
            done(&mut g);
            g.move_object_by_effect(x, G).unwrap();
            g.refresh_continuous_state().unwrap();
            if c.id == 40444 {
                for color in [ColorSet::RED, ColorSet::WHITE] {
                    assert!(g.current_abilities(s).unwrap().iter().any(|v|matches!(&v.kind,AbilityKind::Static(a) if a.hexproof_from_filter().is_some_and(|f|f.colors==Some(color)))));
                }
            } else {
                assert!(g.object_has_ability(s, &StaticAbility::flying()));
                assert!(!g.object_has_ability(s, &StaticAbility::haste()));
            }
        }
        40464..=40466 => {
            let mut h = three();
            let i = enter(&mut h, c);
            let x = make(&mut h, A, F, Creature);
            let y = make(&mut h, A, F, Creature);
            let mut co = CombatState::default();
            let mut q = TriggerQueue::new();
            let mut ds = vec![];
            for (id, p) in [(i, B), (x, C), (y, C)] {
                h.remove_summoning_sickness(id);
                ds.push(AttackerDeclaration {
                    creature: id,
                    target: AttackTarget::Player(p),
                });
            }
            h.turn.phase = Phase::Combat;
            h.turn.step = Some(Step::DeclareAttackers);
            apply_attacker_declarations_with_dm(&mut h, &mut co, &mut q, &ds, &mut First).unwrap();
            h.combat = Some(co);
            stack(&mut h, q);
            assert_eq!(h.stack.len(), 1);
            h.move_object_by_effect(x, X).unwrap();
            h.move_object_by_effect(y, X).unwrap();
            done(&mut h);
            assert_eq!(h.counter_count(i, PLUS), 1);
        }
        40476 => {
            let x = make(&mut g, A, F, Creature);
            attack(&mut g, x, A, B);
            let a = g.create_object_from_definition(
                &body(vec![Creature]).subtypes(vec![Subtype::Ally]).build(),
                A,
                H,
            );
            move_to(&mut g, a, F);
            queued(&mut g);
            done(&mut g);
            assert!(g.object_has_ability(x, &StaticAbility::vigilance()));
            assert!(g.is_tapped(x));
        }
        _ => unreachable!(),
    }
}

fn mal(c: &Case) {
    let mut g = game();
    match c.id {
        40463 => {
            for _ in 0..3 {
                make(&mut g, B, F, Creature);
            }
            spell(&mut g, c, vec![]);
            let mut d = yes();
            resolve(&mut g, &mut d);
            assert!(d.choices.contains(&A) || d.objects.iter().any(|v| v.0 == A));
            assert!(d.choices.contains(&B) || d.objects.iter().any(|v| v.0 == B));
            assert!(!g.players[1].graveyard.is_empty());
        }
        40516 => {
            for _ in 0..3 {
                let x = make(&mut g, A, H, Artifact);
                move_to(&mut g, x, F);
            }
            let s = enter(&mut g, c);
            step(&mut g, Step::End);
            assert_eq!(g.stack[0].object_id, s);
            done(&mut g);
            assert_eq!(g.battlefield.len(), 5);
        }
        40517 | 40521 => {
            let s = enter(&mut g, c);
            g.add_counters(s, CounterType::Named("chorus".into()), 4)
                .unwrap();
            let t = if c.id == 40517 {
                let d = body(vec![Instant])
                    .with_spell_effect(vec![Effect::gain_life(2)])
                    .build();
                g.create_object_from_definition(&d, A, L)
            } else {
                make(&mut g, A, L, Land)
            };
            let k = key(&g, t);
            let q = combat(&mut g, &[(s, B)]);
            stack(&mut g, q);
            if c.id == 40517 {
                let mut control = g.clone();
                done(&mut control);
                assert_eq!(zone(&control, k), S, "source still in play");
                g.move_object_by_effect(s, X).unwrap();
            }
            done(&mut g);
            assert_eq!(g.turn_store.turn_history.cards_drawn_by_player(A), 1);
            assert!(g.players[0].hand.is_empty());
            assert_eq!(zone(&g, k), if c.id == 40517 { S } else { G });
            if c.id == 40521 {
                g.turn.phase = Phase::NextMain;
                g.turn.step = None;
                assert!(!actions(&g).contains(&LegalAction::PlayLand {
                    land_id: now(&g, k)
                }));
            }
        }
        40522 => {
            let s = enter(&mut g, c);
            play(
                &mut g,
                s,
                Effect::deal_damage(2, ChooseSpec::SpecificPlayer(B)),
            );
            queued(&mut g);
            done(&mut g);
            assert_eq!(g.players[1].life, 18);
            assert_eq!(
                g.battlefield
                    .iter()
                    .filter(|&&i| g.current_has_subtype(i, Subtype::Treasure))
                    .count(),
                1
            );
        }
        40550 | 40551 => {
            let s = enter(&mut g, c);
            stock(&mut g, A, L, 5);
            for _ in 0..2 {
                g.create_object_from_definition(
                    &body(vec![Artifact])
                        .with_trigger(Trigger::this_dies(), vec![Effect::gain_life(1)])
                        .build(),
                    A,
                    F,
                );
            }
            program(&mut g, c, s, vec![]);
            for yes in [false, true] {
                let mut h = g.clone();
                resolve(
                    &mut h,
                    &mut D {
                        yes,
                        ..Default::default()
                    },
                );
                let n = if yes { 2 } else { 0 };
                assert_eq!(h.players[0].hand.len(), n);
                assert!(h.stack.is_empty());
                assert_eq!(h.players[0].life, 20);
                let q = drain(&mut h);
                assert_eq!(q.entries.len(), n);
            }
        }
        40553 => {
            let s = enter(&mut g, c);
            stock(&mut g, A, H, 4);
            make(&mut g, B, F, Creature);
            program(&mut g, c, s, vec![]);
            resolve(&mut g, &mut D::default());
            assert_eq!(g.players[0].graveyard.len(), 4);
            assert!(g.players[0].hand.is_empty());
            assert_eq!(g.players[1].graveyard.len(), 1);
        }
        40558 => {
            let t = make(&mut g, B, F, Creature);
            let x = make(&mut g, A, F, Creature);
            move_to(&mut g, x, G);
            fund(&mut g, "bb");
            let s = cast_as(
                &mut g,
                A,
                &c.def,
                &mut D {
                    targets: vec![O(t)],
                    ..yes()
                },
            );
            assert_eq!(g.stack.len(), 2);
            done(&mut g);
            queued(&mut g);
            assert_eq!(g.stack.len(), 2);
            assert_eq!(g.stack[0].object_id, s);
            assert!(!g.stack[1].is_ability);
            assert_ne!(g.stack[1].object_id, s);
        }
        40570 | 40572 => {
            let base = CardDefinitionBuilder::new(CardId::new(), "Model")
                .card_types(vec![Creature])
                .power_toughness(PowerToughness::fixed(4, 5))
                .build();
            let t = if c.id == 40570 {
                g.create_object_from_definition(&base, B, F)
            } else {
                g.create_token_object_from_definition(&base, B, F)
            };
            g.add_counters(t, PLUS, 2).unwrap();
            let i = g.create_object_from_definition(&c.def, A, H);
            let id = key(&g, i);
            if c.id == 40570 {
                make(&mut g, B, H, Creature);
            }
            let src = g.new_object_id();
            let effect = Effect::move_to_zone(
                ChooseSpec::All(ObjectFilter::default().in_zone(H)),
                F,
                false,
            );
            g.push_to_stack(StackEntry::ability(src, A, vec![effect]));
            resolve(
                &mut g,
                &mut D {
                    prefer: Some(t),
                    ..yes()
                },
            );
            let copy = now(&g, id);
            assert_eq!(g.current_name(copy).as_deref(), Some("Model"));
            assert_eq!(g.current_power(copy), Some(4));
            assert_ne!(g.object(copy).unwrap().kind, ironsmith::ObjectKind::Token);
            assert!(g.current_has_subtype(copy, Subtype::Faerie));
            assert!(g.object_has_ability(copy, &StaticAbility::flying()));
        }
        40595 => {
            let i = g.create_object_from_definition(&c.def, A, H);
            let id = key(&g, i);
            let s = move_to(&mut g, i, F);
            queued(&mut g);
            assert_eq!(g.stack[0].targets, vec![O(s)]);
            done(&mut g);
            assert_eq!(zone(&g, id), H);
        }
        _ => unreachable!(),
    }
}
fn mana(c: &Case) {
    let mut g = game();
    match c.id {
        40597 | 40598 => {
            let i = enter(&mut g, c);
            let x = make(&mut g, B, F, Land);
            let y = make(&mut g, B, F, Land);
            let id = key(&g, y);
            g.players[1].mana_pool.add(ManaSymbol::Colorless, 1);
            cast_as(
                &mut g,
                B,
                &body(vec![Instant])
                    .with_spell_effect(vec![Effect::gain_life(1)])
                    .build(),
                &mut yes(),
            );
            assert_eq!(g.stack[1].controller, A);
            assert_eq!(g.stack[1].object_id, i);
            let mut d = D {
                prefer: Some(y),
                ..yes()
            };
            resolve(&mut g, &mut d);
            assert!(d.objects.iter().any(|v| v.0 == B));
            assert_eq!(zone(&g, id), H);
            assert!(g.battlefield.contains(&x));
        }
        40600 | 40601 => {
            use ironsmith_core::CoinFace::{Heads, Tails};
            for face in [Tails, Tails, Tails, Heads, Heads, Heads] {
                g.force_next_coin_flip(face);
            }
            let s = spell(&mut g, c, vec![P(B)]);
            let r = reqs(&g, c.def.spell_effect.as_ref().unwrap(), A, Some(s), None);
            assert_eq!(r[0].legal_targets, vec![P(B)]);
            done(&mut g);
            assert_eq!((g.players[0].life, g.players[1].life), (18, 19));
            let hits: Vec<_> = g
                .turn_store
                .turn_history
                .event_records
                .iter()
                .filter_map(|r| r.event.downcast::<ironsmith::events::DamageEvent>())
                .map(|e| e.amount)
                .collect();
            assert_eq!(hits, vec![1, 1, 1]);
        }
        40603 => {
            use ironsmith_core::CoinFace::{Heads, Tails};
            enter(&mut g, c);
            step(&mut g, Step::Upkeep);
            let mut results = vec![];
            for flip in [Heads, Tails] {
                let mut h = g.clone();
                h.force_next_coin_flip(flip);
                done(&mut h);
                assert!(h.stack.is_empty());
                assert_eq!(h.turn_store.turn_history.completed_coin_flip_count(A), 1);
                results.push(h.players[0].life);
            }
            results.sort();
            assert_eq!(results, [17, 20]);
        }
        40606 => {
            enter(&mut g, c);
            let d = body(vec![Creature])
                .subtypes(vec![Subtype::Human, Subtype::Warrior])
                .build();
            for _ in 0..2 {
                g.create_object_from_definition(&d, A, F);
            }
            let i = g.create_object_from_definition(&d, A, H);
            move_to(&mut g, i, F);
            queued(&mut g);
            done(&mut g);
            assert_eq!(g.players[0].mana_pool.total(), 3);
        }
        40610 => {
            enter(&mut g, c);
            let i = g.create_object_from_definition(
                &fixture("Unclaimed Territory", "unclaimed-territory"),
                A,
                H,
            );
            let s = move_to(&mut g, i, F);
            let j = g
                .current_abilities(s)
                .unwrap()
                .iter()
                .enumerate()
                .filter_map(|(j, a)| matches!(a.kind, AbilityKind::Activated(_)).then_some(j))
                .last()
                .unwrap();
            ironsmith::special_actions::perform_activate_mana_ability(&mut g, A, s, j, &mut First)
                .unwrap();
            queued(&mut g);
            if !g.stack.is_empty() {
                done(&mut g);
            }
            assert_eq!(g.players[0].mana_pool.total(), 2);
            let d = body(vec![Instant])
                .with_spell_effect(vec![Effect::gain_life(1)])
                .build();
            cast_as(&mut g, A, &d, &mut yes());
            done(&mut g);
            assert_eq!(g.players[0].life, 21);
            let z = g.create_object_from_definition(&d, A, H);
            assert!(casts(&g, z).is_empty());
        }
        40613 | 40615 => {
            enter(&mut g, c);
            for p in [A, B] {
                for t in [Sorcery, Instant, Enchantment] {
                    let cost = ManaCost::from_generic(4);
                    let i = g.create_object_from_definition(
                        &body(vec![t]).mana_cost(cost.clone()).build(),
                        p,
                        H,
                    );
                    let actual = ironsmith::decision::calculate_effective_mana_cost(
                        &g,
                        p,
                        g.object(i).unwrap(),
                        &cost,
                    );
                    assert_eq!(
                        actual.mana_value(),
                        if p == A && t != Sorcery { 2 } else { 4 }
                    );
                }
            }
        }
        40617 => {
            enter(&mut g, c);
            fund(&mut g, "3");
            let d = body(vec![Instant])
                .color_indicator(ColorSet::BLUE)
                .with_spell_effect(vec![Effect::gain_life(1)])
                .build();
            let s = cast_as(&mut g, A, &d, &mut yes());
            change(&mut g, s, Modification::SetColors(ColorSet::RED));
            let blue = g.create_object_from_definition(&d, A, H);
            let red = g.create_object_from_definition(
                &body(vec![Instant])
                    .color_indicator(ColorSet::RED)
                    .with_spell_effect(vec![Effect::gain_life(1)])
                    .build(),
                A,
                H,
            );
            assert!(casts(&g, blue).is_empty());
            assert!(!casts(&g, red).is_empty());
            done(&mut g);
            assert!(casts(&g, blue).is_empty());
        }
        40623 | 40625 => {
            g.players[1].mana_pool.add(ManaSymbol::Colorless, 3);
            let i = make(&mut g, B, F, Land);
            let d = body(vec![Instant])
                .with_spell_effect(vec![Effect::gain_life(1)])
                .build();
            if c.id == 40625 {
                spell(&mut g, c, vec![P(B)]);
            }
            cast_as(&mut g, B, &d, &mut yes());
            if c.id == 40623 {
                spell(&mut g, c, vec![P(B)]);
            }
            done(&mut g);
            assert_eq!(g.players[1].life, if c.id == 40625 { 21 } else { 20 });
            done(&mut g);
            assert_eq!(g.players[1].life, 21);
            assert!(g.is_tapped(i));
            assert_eq!(g.players[1].mana_pool.total(), 0);
        }
        _ => unreachable!(),
    }
}

fn final_cards(c: &Case) {
    let mut g = game();
    match c.id {
        40628 => {
            let i = enter(&mut g, c);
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
            let t = g.stack[0].target_id();
            let src = g.new_object_id();
            play(&mut g, src, Effect::counter(ChooseSpec::SpecificObject(t)));
            assert!(g.stack.is_empty());
            assert!(g.battlefield.contains(&i));
            let mut q = drain(&mut g);
            ironsmith::game_loop::check_and_apply_sbas_with(&mut g, &mut q, &mut First).unwrap();
            stack(&mut g, q);
            assert_eq!(g.stack.len(), 1);
            assert_eq!(g.stack[0].object_id, i);
            done(&mut g);
            assert!(!g.battlefield.contains(&i));
        }
        40629 => {
            fund(&mut g, "1uu");
            let land = make(&mut g, A, F, Land);
            let i = cast_as(&mut g, A, &c.def, &mut yes());
            let k = key(&g, i);
            assert_eq!(g.stack.len(), 2);
            assert!(g.stack[1].is_ability && !g.stack[0].is_ability);
            for pay in [false, true] {
                let mut h = g.clone();
                resolve(
                    &mut h,
                    &mut D {
                        yes: pay,
                        ..Default::default()
                    },
                );
                assert_eq!(h.battlefield.contains(&land), !pay);
                assert_eq!(zone(&h, k), if pay { S } else { G });
            }
        }
        40640 => {
            enter(&mut g, c);
            for _ in 0..2 {
                make(&mut g, A, H, Land);
            }
            stock(&mut g, A, H, 3);
            step(&mut g, Step::End);
            done(&mut g);
            assert!(g.players[0].hand.is_empty());
            assert_eq!(g.players[0].graveyard.len(), 3);
            assert_eq!(
                g.battlefield
                    .iter()
                    .filter(|&&i| g.current_has_card_type(i, Land))
                    .count(),
                2
            );
        }
        40645 => {
            stock(&mut g, A, L, 3);
            spell(&mut g, c, vec![]);
            let mut d = yes();
            resolve(&mut g, &mut d);
            assert_eq!(g.players[0].mana_pool.total(), 2);
            assert_eq!(g.players[0].hand.len(), 1);
            assert!(!d.draws_at_choice.is_empty());
            assert!(d.draws_at_choice.iter().all(|&n| n == 0));
        }
        40648 | 40649 => {
            let i = enter(&mut g, c);
            stock(&mut g, A, L, 5);
            let bridge = g.create_object_from_definition(
                &fixture("Mosswort Bridge", "mosswort-bridge"),
                A,
                H,
            );
            let land = move_to(&mut g, bridge, F);
            queued(&mut g);
            assert_eq!(g.stack.len(), 1);
            assert_eq!(g.stack[0].object_id, land);
            done(&mut g);
            let abilities = g.current_abilities(i).unwrap();
            assert!(
                abilities
                    .iter()
                    .all(|a| !matches!(a.kind, AbilityKind::Triggered(_)))
            );
            assert!(
                abilities
                    .iter()
                    .filter(|a| matches!(a.kind, AbilityKind::Activated(_)))
                    .count()
                    >= 2
            );
            if c.id == 40649 {
                assert_eq!(g.exile.len(), 1);
                let exiled = g.exile[0];
                creature(&mut g, "Large", 10, 10);
                fund(&mut g, "g");
                g.untap(i);
                let a = acts(&g, i).remove(0);
                act(&mut g, A, a, &mut First).unwrap();
                done(&mut g);
                assert!(g.exile.contains(&exiled));
                assert!(g.stack.is_empty());
            }
        }
        40650 => {
            let i = enter(&mut g, c);
            g.create_object_from_definition(&fixture("Endless Sands", "endless-sands"), A, F);
            let x = make(&mut g, A, F, Creature);
            let k = key(&g, x);
            fund(&mut g, "6");
            g.untap(i);
            g.refresh_continuous_state().unwrap();
            let mut abilities = acts(&g, i);
            assert_eq!(abilities.len(), 2);
            let a = abilities.remove(0);
            act(
                &mut g,
                A,
                a,
                &mut D {
                    targets: vec![O(x)],
                    ..yes()
                },
            )
            .unwrap();
            done(&mut g);
            assert_eq!(zone(&g, k), X);
            g.untap(i);
            let action = acts(&g, i).into_iter().last().unwrap();
            act(&mut g, A, action, &mut First).unwrap();
            done(&mut g);
            assert_eq!(zone(&g, k), F);
        }
        40667 => {
            let s = enter(&mut g, c);
            let t = make(&mut g, B, F, Creature);
            let k = key(&g, t);
            let id = key(&g, s);
            program(&mut g, c, s, vec![O(t)]);
            g.move_object_by_effect(s, G).unwrap();
            done(&mut g);
            assert_eq!(zone(&g, k), X);
            assert_eq!(zone(&g, id), G);
        }
        40669 | 40670 => {
            let i = g.create_object_from_definition(&c.def, A, H);
            let k = key(&g, i);
            let src = make(&mut g, B, F, Creature);
            g.push_to_stack(StackEntry::ability(
                src,
                B,
                vec![Effect::discard_player(
                    1,
                    ironsmith::PlayerFilter::Specific(A),
                    false,
                )],
            ));
            done(&mut g);
            queued(&mut g);
            assert_eq!(g.players[0].life, 20);
            done(&mut g);
            assert_eq!(g.players[0].life, 22);
            assert_eq!(zone(&g, k), G);
            for moved in [false, true] {
                let mut h = g.clone();
                if moved {
                    let t = now(&h, k);
                    let x = h.move_object_by_effect(t, X).unwrap();
                    h.move_object_by_effect(x, G).unwrap();
                }
                step(&mut h, Step::End);
                if !h.stack.is_empty() {
                    done(&mut h);
                }
                assert_eq!(zone(&h, k), if moved { G } else { H });
            }
        }
        _ => unreachable!(),
    }
}
pub(super) fn run(c: &Case) {
    match c.id {
        40364..=40403 => magus(c),
        40439..=40444 | 40464..=40476 => majestic(c),
        40463 | 40516..=40595 => mal(c),
        40597..=40625 => mana(c),
        40628..=40670 => final_cards(c),
        _ => unreachable!(),
    }
}
