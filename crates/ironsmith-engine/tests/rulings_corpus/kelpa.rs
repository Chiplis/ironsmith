//! Alphabetical card-specific cases. Preserve identity across zone changes
//! and resolve the printed abilities on the actual card under test.
use super::myriad::{act, fund};
use super::*;
use Target::{Object as O, Player as P};
use Zone::{Battlefield as F, Exile as X, Graveyard as G, Hand as H, Library as L, Stack as S};
use ironsmith::{
    Ability, AbilityKind, AttackTarget, AttackerDeclaration, AttackerInfo,
    CardType::*,
    CastingMethod, ChooseSpec, CombatState, DecisionMaker, Effect, EffectContext, EffectExecutor,
    LegalAction, ManaCost, ManaSymbol, OptionalCostsPaid, SpecialAction, StackEntry, StaticAbility,
    Step, Subtype, Supertype, Target, TriggerQueue, Until,
    combat_state::is_attacking,
    continuous::{ContinuousEffect, EffectTarget, Modification, PtSublayer},
    decision::SelectFirstDecisionMaker as First,
    decisions::context::{
        BooleanContext, NumberContext, SelectObjectsContext, SelectOptionsContext, TargetsContext,
        ViewCardsContext,
    },
    effects::{ApplyContinuousEffect, RuntimeModification},
    game_loop::{
        apply_attacker_declarations_with_dm, build_target_assignments, execute_combat_damage_step,
        extract_target_requirements_from_program_with_modes as reqs,
        generate_and_queue_step_triggers, put_triggers_on_stack_with_dm,
        queue_combat_damage_triggers, resolve_stack_entry_with, try_drain_pending_trigger_events,
    },
    ids::StableId,
    object::AttachmentTarget,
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
}
impl DecisionMaker for D {
    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        self.yes && c.can_accept
    }
    fn decide_number(&mut self, _: &GameState, c: &NumberContext) -> u32 {
        self.x.clamp(c.min, c.max)
    }
    fn decide_targets(&mut self, g: &GameState, c: &TargetsContext) -> Vec<Target> {
        if self.targets.is_empty() {
            First.decide_targets(g, c)
        } else {
            self.targets.clone()
        }
    }
    fn decide_objects(&mut self, _: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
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
    let act = matches!(c.id, 39417 | 39559 | 39827 | 39828);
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

fn early(c: &Case) {
    let mut g = game();
    match c.id {
        39290 => {
            let x = enter(&mut g, c);
            let y = make(&mut g, B, F, Creature);
            for legendary in [false, true] {
                let mut d = body(vec![Land]);
                if legendary {
                    d = d.supertypes(vec![Supertype::Legendary]);
                }
                g.create_object_from_definition(&d.build(), B, F);
                g.refresh_continuous_state().unwrap();
                assert_eq!(
                    ironsmith::can_block(g.object(x).unwrap(), g.object(y).unwrap(), &g),
                    !legendary
                );
            }
        }
        39314 => {
            let x = g.create_object_from_definition(&c.def, A, H);
            let i = move_to(&mut g, x, F);
            assert_eq!(g.counter_count(i, PLUS), 1);
            assert!(!g.object(i).unwrap().has_card_type(Creature));
            change(&mut g, i, Modification::AddCardTypes(vec![Creature]));
            change(
                &mut g,
                i,
                Modification::SetPowerToughness {
                    power: 2.into(),
                    toughness: 2.into(),
                    sublayer: PtSublayer::Setting,
                },
            );
            assert_eq!(
                (g.current_power(i), g.current_toughness(i)),
                (Some(3), Some(3))
            );
        }
        39317 => {
            fund(&mut g, "2gg");
            for _ in 0..2 {
                g.create_object_from_definition(&c.def, A, L);
            }
            let i = g.create_object_from_definition(&c.def, A, H);
            move_to(&mut g, i, F);
            for n in [2, 3] {
                queued(&mut g);
                assert_eq!(g.stack.len(), 1);
                done(&mut g);
                assert_eq!(g.battlefield.len(), n);
            }
            assert!(g.players[0].library.is_empty());
        }
        39335 => {
            enter(&mut g, c);
            let a = make(&mut g, A, F, Creature);
            let b = make(&mut g, B, F, Creature);
            for direct in [false, true] {
                let e = if direct {
                    Effect::deal_damage(2, ChooseSpec::SpecificPlayer(B))
                } else {
                    Effect::fight(ChooseSpec::SpecificObject(a), ChooseSpec::SpecificObject(b))
                };
                let d = body(vec![Sorcery])
                    .subtypes(vec![Subtype::Lesson])
                    .with_spell_effect(vec![e])
                    .build();
                let s = g.create_object_from_definition(&d, A, S);
                g.push_to_stack(StackEntry::new(s, A));
                g.refresh_continuous_state().unwrap();
                done(&mut g);
                assert_eq!(g.players[0].life, if direct { 22 } else { 20 });
                assert_eq!(g.damage_on(b), 2);
            }
        }
        39344 => {
            let i = enter(&mut g, c);
            stock(&mut g, B, L, 6);
            stock(&mut g, B, G, 2);
            program(&mut g, c, i, vec![P(B)]);
            let r = g.random_seed();
            done(&mut g);
            assert_ne!(r, g.random_seed());
            assert_eq!(g.players[1].graveyard.len(), 2);
        }
        39368 => {
            let t = make(&mut g, B, F, Creature);
            g.add_counters(t, PLUS, 3).unwrap();
            assert_eq!(g.current_power(t), Some(5));
            let y = move_to(&mut g, t, G);
            let id = key(&g, y);
            let s = enter(&mut g, c);
            program(&mut g, c, s, vec![O(y)]);
            done(&mut g);
            assert_eq!(zone(&g, id), X);
            assert_eq!(g.battlefield.len(), 3);
        }
        39374..=39377 => {
            let empty = c.id == 39375;
            let mut keys = vec![];
            let mut dm = yes();
            let other = CardDefinitionBuilder::new(CardId::new(), "Other")
                .card_types(vec![Instant])
                .build();
            if !empty {
                let i = make(&mut g, B, H, Creature);
                dm.prefer = Some(i);
                keys.push(key(&g, i));
                let j = make(&mut g, B, H, Creature);
                keys.push(key(&g, j));
                g.create_object_from_definition(&other, B, H);
            }
            for z in [G, L] {
                let i = make(&mut g, B, z, Creature);
                keys.push(key(&g, i));
                g.create_object_from_definition(&other, B, z);
            }
            let battlefield = make(&mut g, B, F, Creature);
            let library = g.players[1].library.clone();
            let rng = g.random_seed();
            spell(&mut g, c, vec![P(B)]);
            resolve(&mut g, &mut dm);
            assert_ne!(rng, g.random_seed());
            assert!(g.battlefield.contains(&battlefield));
            for k in keys {
                if empty {
                    assert_ne!(zone(&g, k), X);
                } else {
                    assert_eq!(zone(&g, k), X);
                }
            }
            if empty {
                assert!(library.iter().all(|x| dm.seen.contains(x)));
            }
            assert_eq!(g.exile.len(), if empty { 0 } else { 4 });
        }
        _ => unreachable!(),
    }
}
fn middle(c: &Case) {
    let mut g = game();
    match c.id {
        39400 | 39401 | 39403 => {
            let s = enter(&mut g, c);
            let d = body(vec![Instant])
                .flashback(ManaCost::from_generic(1))
                .build();
            let a = g.create_object_from_definition(&d, A, L);
            let b = make(&mut g, B, L, if c.id == 39403 { Sorcery } else { Instant });
            let ka = key(&g, a);
            let kb = key(&g, b);
            attack(&mut g, s, A, B);
            if c.id == 39401 {
                change(&mut g, s, Modification::ChangeController(B));
            }
            done(&mut g);
            fund(&mut g, "2");
            let first = now(&g, ka);
            let second = now(&g, kb);
            assert_eq!(zone(&g, kb), G);
            if c.id == 39400 {
                let action = casts(&g, first)
                    .into_iter()
                    .find(|a| {
                        matches!(
                            a,
                            LegalAction::CastSpell {
                                casting_method: CastingMethod::Alternative(_),
                                ..
                            }
                        )
                    })
                    .unwrap();
                act(&mut g, A, action, &mut First).unwrap();
                done(&mut g);
                assert_eq!(zone(&g, ka), X);
            }
            if c.id == 39403 {
                assert!(casts(&g, second).is_empty());
                g.turn.phase = Phase::NextMain;
                g.turn.step = None;
                g.combat = None;
            }
            assert!(!casts(&g, second).is_empty());
        }
        39409 => {
            let s = enter(&mut g, c);
            let mut xs = vec![];
            for n in [0, 1, 3] {
                let i = creature(&mut g, "Bearer", 7, 7);
                if n > 0 {
                    g.add_counters(i, CounterType::MinusOneMinusOne, n).unwrap();
                }
                xs.push((i, n));
            }
            move_to(&mut g, s, G);
            queued(&mut g);
            done(&mut g);
            for (i, n) in xs {
                assert_eq!(
                    g.counter_count(i, CounterType::MinusOneMinusOne),
                    n + u32::from(n > 0)
                );
            }
        }
        39417 => {
            for n in [1, 2, 3, 4, 0] {
                let mut h = game();
                stock(&mut h, A, L, 1);
                stock(&mut h, B, L, 1);
                let s = h.create_object_from_definition(&c.def, A, F);
                let d = body(vec![Land])
                    .supertypes(vec![Supertype::Basic])
                    .subtypes(vec![Subtype::Plains])
                    .build();
                let ts = (0..n)
                    .map(|_| O(h.create_object_from_definition(&d, A, G)))
                    .collect();
                fund(&mut h, "1");
                let ability = acts(&h, s).remove(0);
                act(
                    &mut h,
                    A,
                    ability,
                    &mut D {
                        targets: ts,
                        ..Default::default()
                    },
                )
                .unwrap();
                assert_eq!(h.stack.last().unwrap().targets.len(), n);
                done(&mut h);
                assert_eq!(h.players[0].library.len(), 1 + n);
                h.next_turn();
                step(&mut h, Step::Upkeep);
                done(&mut h);
                assert_eq!(
                    h.players[0].hand.len() + h.players[1].hand.len(),
                    1,
                    "n={n}"
                );
                if n > 0 {
                    assert_eq!(h.players[0].hand.len(), 1);
                }
            }
        }
        39418 => {
            enter(&mut g, c);
            for p in [A, B] {
                for t in [Artifact, Instant, Creature] {
                    let i = make(&mut g, p, H, t);
                    let obj = g.object(i).unwrap();
                    let base = ManaCost::from_generic(1);
                    let cost =
                        ironsmith::decision::calculate_effective_mana_cost(&g, p, obj, &base);
                    assert_eq!(cost.mana_value(), if t == Artifact { 1 } else { 2 });
                }
            }
        }
        39439 => {
            let other = make(&mut g, B, S, Instant);
            g.push_to_stack(StackEntry::new(other, B));
            let i = g.create_object_from_definition(&c.def, A, H);
            stock(&mut g, A, G, 2);
            fund(&mut g, "1uu");
            let action = casts(&g, i).remove(0);
            act(
                &mut g,
                A,
                action,
                &mut D {
                    x: 3,
                    targets: vec![O(other)],
                    ..yes()
                },
            )
            .unwrap();
            assert_eq!(g.exile.len(), 2);
            assert_eq!(g.players[0].mana_pool.total(), 0);
            assert_eq!(
                g.object(g.stack.last().unwrap().object_id).unwrap().x_value,
                Some(3)
            );
        }
        39448 | 39449 => {
            for extra in [true, false] {
                let mut h = game();
                let s = enter(&mut h, c);
                let mut ds = vec![(s, B)];
                if extra {
                    let x = creature(&mut h, "Other", 1, 1);
                    if c.id == 39448 {
                        let mut co = CombatState::default();
                        co.attackers.push(AttackerInfo {
                            creature: s,
                            target: AttackTarget::Player(B),
                        });
                        co.attackers.push(AttackerInfo {
                            creature: x,
                            target: AttackTarget::Player(B),
                        });
                        h.turn.phase = Phase::Combat;
                        h.turn.step = Some(Step::CombatDamage);
                        let y = make(&mut h, B, F, Creature);
                        co.blockers.insert(x, vec![y]);
                        co.block_declaration_complete = true;
                        co.remember_blocked_attackers();
                        h.combat = Some(co.clone());
                        let mut q = TriggerQueue::new();
                        let ev = execute_combat_damage_step(&mut h, &co, false);
                        queue_combat_damage_triggers(&mut h, &ev, &mut q);
                        assert!(h.damage_on(x) >= 1);
                        assert!(q.entries.iter().all(|e| e.source != s));
                        continue;
                    }
                    ds.push((x, B));
                }
                let q = combat(&mut h, &ds);
                assert_eq!(q.entries.iter().any(|e| e.source == s), !extra);
            }
        }
        _ => unreachable!(),
    }
}

fn loot(c: &Case) {
    let mut g = game();
    match c.id {
        39512 => {
            for ours_illegal in [false, true] {
                let mut g = game();
                let x = make(&mut g, A, F, Creature);
                let y = make(&mut g, B, F, Creature);
                let s = g.create_object_from_definition(&c.def, A, S);
                let mut paid = OptionalCostsPaid::from_costs(&c.def.optional_costs);
                paid.pay_times(0, 1);
                g.object_mut(s).unwrap().optional_costs_paid = paid.clone();
                let mut e = StackEntry::new(s, A)
                    .with_optional_costs_paid(paid)
                    .with_targets(vec![O(x), O(y)]);
                let r = reqs(&g, c.def.spell_effect.as_ref().unwrap(), A, Some(s), None);
                e.target_assignments = build_target_assignments(&r, &e.targets, 0).unwrap();
                g.push_to_stack(e);
                let removed = if ours_illegal { x } else { y };
                g.move_object_by_effect(removed, X).unwrap();
                done(&mut g);
                let survivor = if ours_illegal { y } else { x };
                assert_eq!(g.counter_count(survivor, PLUS), u32::from(!ours_illegal));
                assert_eq!(g.damage_on(survivor), 0);
            }
        }
        39527 => {
            let s = enter(&mut g, c);
            let i = make(&mut g, A, H, Creature);
            move_to(&mut g, i, F);
            queued(&mut g);
            done(&mut g);
            let token = *g
                .battlefield
                .iter()
                .find(|&&x| x != s && g.object(x).unwrap().has_card_type(Artifact))
                .unwrap();
            assert!(g.object(token).unwrap().subtypes.contains(&Subtype::Clue));
            let d = fixture("Break Ties", "break-ties");
            let x = g.create_object_from_definition(&d, A, S);
            let r = ironsmith::game_loop::extract_target_requirements_from_program_with_modes(
                &g,
                d.spell_effect.as_ref().unwrap(),
                A,
                Some(x),
                Some(&[0]),
            );
            assert!(r.iter().any(|r| r.legal_targets.contains(&O(token))));
            let a = g.create_object_from_definition(
                &fixture("Breya's Apprentice", "breya-s-apprentice"),
                A,
                F,
            );
            g.remove_summoning_sickness(a);
            let action = acts(&g, a).remove(0);
            act(
                &mut g,
                A,
                action,
                &mut D {
                    prefer: Some(token),
                    ..yes()
                },
            )
            .unwrap();
            assert!(!g.battlefield.contains(&token));
        }
        39555 | 39557 => {
            stock(&mut g, A, L, 6);
            enter(&mut g, c);
            g.create_object_from_definition(&body(vec![Artifact, Land]).build(), A, F);
            step(&mut g, Step::Upkeep);
            let mut h = g.clone();
            done(&mut h);
            assert!(h.exile.is_empty());
            g.create_object_from_definition(&body(vec![Creature, Enchantment]).build(), A, F);
            done(&mut g);
            assert_eq!(g.exile.len(), 2);
        }
        39559 => {
            let i = enter(&mut g, c);
            let n = g.current_power(i).unwrap();
            for k in [n + 1, n + 1, n + 2] {
                creature(&mut g, "Team", k, 1);
            }
            program(&mut g, c, i, vec![]);
            done(&mut g);
            assert_eq!(g.players[0].mana_pool.total(), 3);
        }
        39567 => {
            enter(&mut g, c);
            let d = body(vec![Creature])
                .subtypes(vec![Subtype::Warlock])
                .build();
            let x = g.create_object_from_definition(&d, A, F);
            let y = make(&mut g, A, F, Creature);
            let k = key(&g, x);
            let l = key(&g, y);
            for i in [x, y] {
                let source = g.new_object_id();
                play(
                    &mut g,
                    source,
                    Effect::destroy(ChooseSpec::SpecificObject(i)),
                );
            }
            assert_eq!(zone(&g, k), X);
            assert_eq!(zone(&g, l), G);
        }
        39588 | 39590 => {
            let mut g = three();
            let s = enter(&mut g, c);
            g.add_counters(s, CounterType::Level, 6).unwrap();
            let x = make(&mut g, B, F, Creature);
            let y = make(&mut g, C, F, Creature);
            attack(&mut g, s, A, B);
            assert_eq!(g.stack.len(), 1);
            done(&mut g);
            assert_eq!(g.turn.step, Some(Step::DeclareAttackers));
            assert_eq!(g.damage_on(x), 6);
            assert_eq!(g.damage_on(y), 0);
        }
        39591 | 39592 => {
            for n in 0..=1 {
                let mut h = game();
                h.players[0].life = 1;
                stock(&mut h, B, L, 3);
                for _ in 0..n {
                    make(&mut h, A, F, Creature);
                }
                let i = enter(&mut h, c);
                let id = key(&h, i);
                program(&mut h, c, i, vec![P(B)]);
                done(&mut h);
                assert_eq!(h.players[0].life, -1);
                assert_eq!(zone(&h, id), G);
                assert!(h.battlefield.is_empty());
                assert_eq!(h.players[1].hand.len(), 2);
            }
        }
        39597 => {
            stock(&mut g, B, L, 6);
            let i = make(&mut g, B, L, Creature);
            let id = key(&g, i);
            let s = enter(&mut g, c);
            let q = combat(&mut g, &[(s, B)]);
            stack(&mut g, q);
            resolve(&mut g, &mut D::default());
            assert_eq!(zone(&g, id), F);
            assert_eq!(g.current_controller(now(&g, id)).unwrap(), A);
            assert_eq!(g.exile.len(), 6);
        }
        _ => unreachable!(),
    }
}
fn lost(c: &Case) {
    let mut g = game();
    match c.id {
        39609 => {
            let s = enter(&mut g, c);
            let t = g.create_object_from_definition(
                &body(vec![Creature]).subtypes(vec![Subtype::Spirit]).build(),
                A,
                F,
            );
            g.remove_summoning_sickness(t);
            for _ in 0..2 {
                program(&mut g, c, s, vec![]);
                done(&mut g);
            }
            let mut v = acts(&g, t);
            assert_eq!(v.len(), 2);
            act(&mut g, A, v.remove(0), &mut First).unwrap();
            assert!(g.is_tapped(t));
            assert!(acts(&g, t).is_empty());
            done(&mut g);
            assert_eq!(g.players[1].life, 19);
        }
        39669 => {
            let i = make(&mut g, A, F, Creature);
            let a = enter(&mut g, c);
            assert!(g.attach_object_to_target(a, AttachmentTarget::Object(i)));
            g.refresh_continuous_state().unwrap();
            let d = body(vec![Instant])
                .mana_cost(ManaCost::from_symbols(vec![ManaSymbol::Blue]).add_generic(1))
                .with_spell_effect(vec![Effect::gain_life(1)])
                .build();
            let j = g.create_object_from_definition(&d, A, G);
            let k = key(&g, j);
            let q = combat(&mut g, &[(i, B)]);
            stack(&mut g, q);
            done(&mut g);
            g.create_object_from_definition(
                &fixture("Thalia, Guardian of Thraben", "thalia-guardian-of-thraben"),
                A,
                F,
            );
            g.create_object_from_definition(
                &fixture("Sapphire Medallion", "sapphire-medallion"),
                A,
                F,
            );
            g.refresh_continuous_state().unwrap();
            fund(&mut g, "u");
            assert!(casts(&g, j).is_empty());
            fund(&mut g, "1");
            let action = casts(&g, j).remove(0);
            act(&mut g, A, action, &mut First).unwrap();
            assert_eq!(g.players[0].mana_pool.total(), 0);
            let spell = now(&g, k);
            assert_eq!(
                ironsmith::UnifiedObjectSnapshot::from_object(g.object(spell).unwrap(), &g)
                    .mana_value(),
                2
            );
            done(&mut g);
            assert_eq!(zone(&g, k), X);
        }
        39673 => {
            let x = make(&mut g, A, F, Creature);
            let a = enter(&mut g, c);
            assert!(g.attach_object_to_target(a, AttachmentTarget::Object(x)));
            stock(&mut g, A, G, 3);
            g.refresh_continuous_state().unwrap();
            g.update_cant_effects();
            let src = g.new_object_id();
            g.push_to_stack(StackEntry::ability(src, B, vec![Effect::gain_life(1)]));
            let action=actions(&g).into_iter().find(|action|matches!(action,LegalAction::SpecialAction(SpecialAction::IgnoreAttachedRestriction{source_id,..}) if *source_id==a)).expect("special action at instant timing");
            act(&mut g, A, action, &mut yes()).unwrap();
            assert_eq!(g.stack.len(), 1);
            assert_eq!(g.exile.len(), 3);
        }
        39682 => {
            enter(&mut g, c);
            let land = body(vec![Land]).subtypes(vec![Subtype::Forest]).build();
            g.create_object_from_definition(&land, A, L);
            let x = make(&mut g, B, F, Creature);
            attack(&mut g, x, B, A);
            done(&mut g);
            assert!(g.is_tapped(x));
            assert!(!is_attacking(g.combat.as_ref().unwrap(), x));
        }
        39685 => {
            for n in 0..=2 {
                let mut g = game();
                stock(&mut g, B, L, n);
                let i = make(&mut g, B, F, Artifact);
                let k = key(&g, i);
                spell(&mut g, c, vec![O(i)]);
                done(&mut g);
                assert_eq!(g.players[1].library[0], now(&g, k));
            }
        }
        _ => unreachable!(),
    }
}

fn late(c: &Case) {
    let mut g = game();
    match c.id {
        39717 => {
            let i = g.create_object_from_definition(&c.def, A, H);
            let id = key(&g, i);
            let src = g.new_object_id();
            g.push_to_stack(StackEntry::ability(
                src,
                A,
                vec![Effect::move_to_zone(
                    ChooseSpec::SpecificObject(i),
                    F,
                    false,
                )],
            ));
            resolve(&mut g, &mut D::default());
            assert_eq!(zone(&g, id), G);
            assert!(g.battlefield.is_empty());
        }
        39732 => {
            let i = enter(&mut g, c);
            stock(&mut g, A, L, 3);
            stock(&mut g, B, L, 3);
            let (j, e) = c
                .def
                .abilities
                .iter()
                .enumerate()
                .find_map(|(j, a)| {
                    if let AbilityKind::Triggered(t) = &a.kind {
                        Some((j, t.effects.clone()))
                    } else {
                        None
                    }
                })
                .unwrap();
            g.push_to_stack(
                StackEntry::ability(i, A, e)
                    .with_ability_index(j)
                    .with_targets(vec![P(B)]),
            );
            let mut control = g.clone();
            done(&mut control);
            assert_eq!(control.players[0].hand.len(), 2);
            g.create_object_from_definition(
                &fixture("Leyline of Sanctity", "leyline-of-sanctity"),
                B,
                F,
            );
            g.refresh_continuous_state().unwrap();
            done(&mut g);
            assert!(g.players[0].hand.is_empty());
        }
        39747 | 39748 => {
            let s = enter(&mut g, c);
            let t = make(&mut g, B, F, Creature);
            let id = key(&g, t);
            play(
                &mut g,
                s,
                Effect::deal_damage(1, ChooseSpec::SpecificObject(t)),
            );
            queued(&mut g);
            done(&mut g);
            if c.id == 39747 {
                let i = g.move_object_by_effect(t, X).unwrap();
                g.move_object_by_effect(i, F).unwrap();
            }
            assert_eq!(zone(&g, id), F);
            step(&mut g, Step::EndCombat);
            while !g.stack.is_empty() {
                done(&mut g);
            }
            assert_eq!(zone(&g, id), if c.id == 39747 { F } else { G });
        }
        39766 => {
            let x = creature(&mut g, "Attacker", 2, 2);
            attack(&mut g, x, A, B);
            assert!(g.is_tapped(x));
            let s = enter(&mut g, c);
            program(&mut g, c, s, vec![]);
            done(&mut g);
            assert!(g.object_has_ability(x, &StaticAbility::vigilance()));
            assert!(g.is_tapped(x));
        }
        39778 => {
            let faces = super::subject(
                &serde_json::json!({"route":"delver-of-secrets-insectile-aberration","faces":["Delver of Secrets","Insectile Aberration"]}),
            );
            for d in faces.iter().chain(&c.faces) {
                g.register_linked_face_definition(d);
            }
            let original = enter(&mut g, c);
            let i = g.create_object_from_definition(&faces[0], A, F);
            let id = key(&g, i);
            ApplyContinuousEffect::new_runtime(
                EffectTarget::Specific(i),
                RuntimeModification::CopyOf {
                    source: ChooseSpec::SpecificObject(original),
                    preserve_source_abilities: false,
                    name_override: None,
                    name_override_surface: None,
                    add_supertypes: vec![],
                    copy_exception_surface: None,
                },
                Until::EndOfTurn,
            )
            .execute(&mut g, &mut EffectContext::new_default(i, A))
            .unwrap();
            g.refresh_continuous_state().unwrap();
            assert_eq!(g.current_name(i).as_deref(), Some("Loyal Cathar"));
            move_to(&mut g, i, G);
            queued(&mut g);
            done(&mut g);
            step(&mut g, Step::End);
            done(&mut g);
            assert_eq!(zone(&g, id), F);
            assert_eq!(
                g.current_name(now(&g, id)).as_deref(),
                Some("Insectile Aberration")
            );
        }
        39806 => {
            let x = make(&mut g, A, F, Creature);
            g.set_as_commander(x, A);
            g.mark_combat_phase_started();
            enter(&mut g, c);
            step(&mut g, Step::BeginCombat);
            assert_eq!(g.stack.len(), 1, "lieutenant trigger");
            done(&mut g);
            let t = make(&mut g, A, F, Creature);
            let s = make(&mut g, B, F, Creature);
            for combat in [true, false] {
                let mut damage =
                    ironsmith::effects::DealDamageEffect::new(1, ChooseSpec::SpecificObject(t));
                damage.source_is_combat = combat;
                g.push_to_stack(StackEntry::ability(s, B, vec![Effect::new(damage)]));
                done(&mut g);
                assert_eq!(g.damage_on(t), if combat { 0 } else { 1 });
            }
        }
        39809 => {
            let i = enter(&mut g, c);
            let a = make(&mut g, A, F, Creature);
            let b = make(&mut g, B, F, Creature);
            g.set_as_commander(b, B);
            let w =
                g.create_object_from_definition(&body(vec![Planeswalker]).loyalty(5).build(), B, F);
            struct Capture(Vec<Target>);
            impl DecisionMaker for Capture {
                fn decide_targets(&mut self, g: &GameState, c: &TargetsContext) -> Vec<Target> {
                    self.0.extend(
                        c.requirements
                            .iter()
                            .flat_map(|r| r.legal_targets.iter().copied()),
                    );
                    First.decide_targets(g, c)
                }
            }
            let d = g.create_object_from_definition(
                &body(vec![Creature]).subtypes(vec![Subtype::Dragon]).build(),
                A,
                H,
            );
            fund(&mut g, "1");
            let cast = casts(&g, d).remove(0);
            let mut dm = Capture(vec![]);
            act(&mut g, A, cast, &mut dm).unwrap();
            assert_eq!(g.stack.last().unwrap().object_id, i);
            let targets = dm.0;
            for t in [P(A), P(B), O(a), O(w)] {
                assert!(targets.contains(&t), "{t:?}");
            }
            assert!(!targets.contains(&O(b)));
        }
        39814 => {
            enter(&mut g, c);
            let d = body(vec![Artifact])
                .with_ability(Ability::static_ability(
                    StaticAbility::enters_with_counters(CounterType::Charge, 2),
                ))
                .build();
            for p in [A, B] {
                let i = g.create_object_from_definition(&d, p, H);
                let x = move_to(&mut g, i, F);
                assert_eq!(
                    g.counter_count(x, CounterType::Charge),
                    if p == A { 4 } else { 2 }
                );
            }
        }
        39821 => {
            let i = enter(&mut g, c);
            for (name, route) in [("Murder", "murder"), ("Disenchant", "disenchant")] {
                let d = fixture(name, route);
                let mut h = g.clone();
                let s = h.create_object_from_definition(&d, B, S);
                let r = reqs(&h, d.spell_effect.as_ref().unwrap(), B, Some(s), None);
                assert!(r[0].legal_targets.contains(&O(i)));
                h.push_to_stack(StackEntry::new(s, B).with_targets(vec![O(i)]));
                done(&mut h);
                assert!(!h.battlefield.contains(&i));
            }
        }
        39822 | 39824 => {
            stock(&mut g, A, L, 5);
            g.create_object_from_definition(&body(vec![Creature, Artifact]).build(), A, G);
            make(&mut g, A, G, Artifact);
            spell(&mut g, c, vec![]);
            done(&mut g);
            assert_eq!(g.players[0].hand.len(), 2);
        }
        39827 | 39828 => {
            for total in [6u32, 7, 8] {
                let mut h = game();
                let s = enter(&mut h, c);
                let d = body(vec![Artifact])
                    .subtypes(vec![Subtype::Bobblehead])
                    .build();

                if total == 6 {
                    program(&mut h, c, s, vec![]);
                    h.force_next_die_roll(6);
                    done(&mut h);
                    assert!(h.players.iter().all(|player| player.is_in_game()));
                }
                program(&mut h, c, s, vec![]);
                for _ in 1..total {
                    h.create_object_from_definition(&d, A, F);
                }
                for _ in 0..total {
                    h.force_next_die_roll(6);
                }
                let before = h.turn_store.turn_history.completed_die_roll_count(A);
                done(&mut h);
                assert_eq!(
                    h.turn_store.turn_history.completed_die_roll_count(A) - before,
                    total
                );
                if c.id == 39828 {
                    // WinTheGameEffect eliminates opponents. The final
                    // surviving player's has_won flag is not set here.
                    assert!(h.player(A).unwrap().is_in_game());
                    assert_eq!(h.player(B).unwrap().has_lost, total == 7, "total={total}");
                }
            }
        }
        _ => unreachable!(),
    }
}
pub(super) fn run(c: &Case) {
    match c.id {
        39290..=39377 => early(c),
        39400..=39449 => middle(c),
        39512..=39597 => loot(c),
        39609..=39685 => lost(c),
        39717..=39828 => late(c),
        _ => unreachable!(),
    }
}
