//! Second Juniper section. Inspect payment, trigger and zone outcomes on the named cards.
use super::*;
use Target::{Object as O, Player as P};
use ironsmith::{
    AbilityKind, AttackTarget, AttackerInfo,
    CardType::*,
    CombatState, DecisionMaker, Effect, ManaCost, StackEntry, StaticAbility, Step, Subtype, Target,
    TriggerQueue, Until,
    continuous::{ContinuousEffect, EffectTarget, Modification},
    decision::SelectFirstDecisionMaker as First,
    decisions::context::{BooleanContext, TargetsContext},
    game_loop::{
        build_target_assignments, extract_target_requirements_from_program_with_modes as reqs,
        put_triggers_on_stack_with_dm, resolve_stack_entry_with, try_drain_pending_trigger_events,
        validate_stack_entry_targets,
    },
    resolution::ResolutionProgram as Program,
};
const BF: Zone = Zone::Battlefield;
const GY: Zone = Zone::Graveyard;
const ST: Zone = Zone::Stack;
const PLUS: CounterType = CounterType::PlusOnePlusOne;
fn body(n: i32) -> CardDefinitionBuilder {
    CardDefinitionBuilder::new(CardId::new(), "Witness")
        .card_types(vec![Creature])
        .mana_cost(ManaCost::from_generic(1))
        .power_toughness(PowerToughness::fixed(n, n))
}
fn unit(g: &mut GameState, p: PlayerId) -> ObjectId {
    g.create_object_from_definition(&body(2).build(), p, BF)
}
fn refresh(g: &mut GameState) {
    g.refresh_continuous_state().unwrap();
    g.update_cant_effects();
}
fn change(g: &mut GameState, id: ObjectId, m: Modification) {
    let s = g.new_object_id();
    g.effect_store.continuous_effects.add_effect(
        ContinuousEffect::new(s, A, EffectTarget::Specific(id), m).until(Until::EndOfTurn),
    );
    refresh(g);
}
fn hide(g: &mut GameState, id: ObjectId) {
    change(g, id, Modification::AddAbility(StaticAbility::shroud()));
}
fn invalid(g: &GameState) -> bool {
    validate_stack_entry_targets(g, g.stack.last().unwrap())
        .unwrap()
        .2
}
fn program(g: &GameState, s: ObjectId, i: usize) -> (StackEntry, Program) {
    let o = g.object(s).unwrap();
    if o.zone == ST {
        return (
            StackEntry::new(s, A),
            o.spell_effect.as_deref().unwrap().clone(),
        );
    }
    let mut choices = o
        .abilities
        .iter()
        .enumerate()
        .filter_map(|(j, a)| match &a.kind {
            AbilityKind::Triggered(t) => Some((j, t.effects.clone())),
            AbilityKind::Activated(t) => Some((j, t.effects.clone())),
            _ => None,
        });
    let (j, p) = if i == usize::MAX {
        choices.last()
    } else {
        choices.nth(i)
    }
    .expect("ability");
    (
        StackEntry::ability(s, A, p.clone())
            .with_source_info(o.stable_id, o.name.to_string())
            .with_ability_index(j),
        p,
    )
}
fn announce(g: &mut GameState, s: ObjectId, i: usize, ts: Vec<Target>) {
    refresh(g);
    let (mut e, p) = program(g, s, i);
    let r = reqs(g, &p, A, Some(s), None);
    for t in &ts {
        assert!(
            r.iter().any(|q| q.legal_targets.contains(t)),
            "missing legal target {t:?}"
        );
    }
    e.target_assignments = build_target_assignments(&r, &ts, 0).unwrap();
    e.targets = ts;
    g.push_to_stack(e);
    assert!(!invalid(g), "legal initially");
}
use ironsmith::{
    LegalAction, ManaSymbol, compute_legal_actions,
    decisions::context::{NumberContext, SelectObjectsContext},
    game_loop::execute_combat_damage_step,
};
struct Choice {
    ts: Vec<Target>,
    yes: bool,
    x: u32,
}
impl DecisionMaker for Choice {
    fn decide_targets(&mut self, _: &GameState, _: &TargetsContext) -> Vec<Target> {
        self.ts.clone()
    }
    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        self.yes && c.can_accept
    }
    fn decide_number(&mut self, _: &GameState, c: &NumberContext) -> u32 {
        self.x.clamp(c.min, c.max)
    }
    fn decide_objects(&mut self, _: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
        c.candidates
            .iter()
            .filter(|o| o.legal)
            .take(if self.yes {
                c.max.unwrap_or(c.candidates.len())
            } else {
                c.min
            })
            .map(|o| o.id)
            .collect()
    }
}
fn pop_as(g: &mut GameState, yes: bool) {
    resolve_stack_entry_with(
        g,
        &mut Choice {
            ts: vec![],
            yes,
            x: 4,
        },
    )
    .unwrap()
    .expect_complete();
    refresh(g);
}
fn pop(g: &mut GameState) {
    pop_as(g, true)
}
fn pending(g: &mut GameState, id: ObjectId) -> TriggerQueue {
    let mut q = TriggerQueue::new();
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    q.entries.retain(|e| e.source == id);
    q
}
fn damage(g: &mut GameState, s: ObjectId, attacker: ObjectId) {
    let mut t = CombatState::default();
    t.attackers.push(AttackerInfo {
        creature: attacker,
        target: AttackTarget::Player(B),
    });
    execute_combat_damage_step(g, &t, false);
    let mut q = pending(g, s);
    assert_eq!(q.entries.len(), 1);
    put_triggers_on_stack_with_dm(
        g,
        &mut q,
        &mut Choice {
            ts: vec![],
            yes: true,
            x: 0,
        },
    )
    .unwrap();
    assert_eq!(g.stack.len(), 1);
}
fn stock(g: &mut GameState, p: PlayerId, n: usize) {
    for _ in 0..n {
        g.create_object_from_definition(&body(1).build(), p, Zone::Library);
    }
}
fn attack(g: &mut GameState, ds: &[(ObjectId, At)]) -> TriggerQueue {
    ready(g);
    let mut combat = CombatState::default();
    let mut q = TriggerQueue::new();
    let ds = ds
        .iter()
        .map(|(x, t)| AttackerDeclaration {
            creature: *x,
            target: t.clone(),
        })
        .collect::<Vec<_>>();
    apply_attacker_declarations_with_dm(g, &mut combat, &mut q, &ds, &mut First).unwrap();
    g.combat = Some(combat);
    q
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
    apply_blocker_declarations(g, &mut combat, &mut q, &ds, B).unwrap();
    g.combat = Some(combat);
    q
}
use super::myriad::{act, fund};
use ironsmith::{
    AttackTarget as At, AttackerDeclaration, ChooseSpec, ObjectFilter, ObjectKind, Supertype,
    decision::BlockerDeclaration,
    game_loop::{
        apply_attacker_declarations_with_dm, apply_blocker_declarations,
        generate_and_queue_step_triggers,
    },
};
fn ready(g: &mut GameState) {
    g.turn.phase = Phase::Combat;
    g.turn.step = Some(Step::DeclareAttackers);
    g.mark_combat_phase_started();
    for x in g.battlefield.clone() {
        g.remove_summoning_sickness(x);
    }
    refresh(g);
}
fn put(g: &mut GameState, c: &Case) -> ObjectId {
    let s = g.create_object_from_definition(&c.def, A, BF);
    refresh(g);
    s
}
fn named(route: &str, n: &str) -> CardDefinition {
    subject(&json!({"route":route,"faces":[n]})).remove(0)
}
fn step(g: &mut GameState, p: PlayerId, step: Step) -> TriggerQueue {
    g.turn.active_player = p;
    g.turn.phase = if step == Step::End {
        Phase::Ending
    } else {
        Phase::Beginning
    };
    g.turn.step = Some(step);
    let mut q = TriggerQueue::new();
    generate_and_queue_step_triggers(g, &mut q);
    q
}
fn stack(g: &mut GameState, mut q: TriggerQueue, s: ObjectId, n: usize, ts: Vec<Target>) {
    q.entries.retain(|e| e.source == s);
    assert_eq!(q.entries.len(), n);
    put_triggers_on_stack_with_dm(
        g,
        &mut q,
        &mut Choice {
            ts,
            yes: true,
            x: 2,
        },
    )
    .unwrap();
}
fn offer(g: &GameState, id: ObjectId) -> Option<LegalAction> {
    compute_legal_actions(g, A)
        .unwrap()
        .into_iter()
        .find(|a| matches!(a,LegalAction::CastSpell{spell_id,..} if *spell_id==id))
}
fn activations(g: &GameState, id: ObjectId) -> Vec<LegalAction> {
    compute_legal_actions(g, A)
        .unwrap()
        .into_iter()
        .filter(|a| matches!(a,LegalAction::ActivateAbility{source,..} if *source==id))
        .collect()
}
fn effect(g: &mut GameState, id: ObjectId, p: PlayerId, e: Effect) {
    g.push_to_stack(StackEntry::ability(id, p, vec![e]));
    pop(g);
}
use Zone::{Exile as X, Hand as H, Library as L};
use ironsmith::{
    Ability, ColorSet, continuous::PtSublayer, decisions::context::SelectOptionsContext,
    events::SpellCastEvent, object::AttachmentTarget, triggers::TriggerEvent,
};
const C: PlayerId = PlayerId(2);
fn tokens(g: &GameState) -> Vec<ObjectId> {
    g.battlefield
        .iter()
        .copied()
        .filter(|&x| g.object(x).unwrap().kind == ObjectKind::Token)
        .collect()
}
fn three() -> GameState {
    let mut g = GameState::new(vec!["A".into(), "B".into(), "C".into()], 20);
    g.turn = game().turn;
    g
}
fn move_to(g: &mut GameState, x: ObjectId, z: Zone) -> ObjectId {
    g.move_object_by_effect(x, z).unwrap()
}
fn arrive(g: &mut GameState, c: &Case) -> ObjectId {
    let x = g.create_object_from_definition(&c.def, A, H);
    move_to(g, x, BF)
}
fn trigger(g: &mut GameState, s: ObjectId, ts: Vec<Target>) {
    let q = pending(g, s);
    stack(g, q, s, 1, ts)
}
fn set(g: &mut GameState, x: ObjectId, n: i32) {
    change(
        g,
        x,
        Modification::SetPowerToughness {
            power: n.into(),
            toughness: n.into(),
            sublayer: PtSublayer::Setting,
        },
    )
}
fn run_early(c: &Case) {
    let mut g = game();
    match c.id {
        36075 => {
            struct Pick(bool, Vec<PlayerId>);
            impl DecisionMaker for Pick {
                fn decide_options(
                    &mut self,
                    g: &GameState,
                    c: &SelectOptionsContext,
                ) -> Vec<usize> {
                    let v: Vec<_> = c
                        .options
                        .iter()
                        .filter(|o| o.legal)
                        .map(|o| o.index)
                        .collect();
                    if v.len() == 2 {
                        self.1.push(c.player);
                        return vec![v[self.0 as usize]];
                    }
                    First.decide_options(g, c)
                }
            }
            let mut outcomes = vec![];
            for second in [true, false] {
                let mut g = game();
                let s = put(&mut g, c);
                let x = unit(&mut g, A);
                let f = unit(&mut g, B);
                assert!(g.set_face_down(s));
                effect(
                    &mut g,
                    s,
                    A,
                    Effect::new(ironsmith::effects::TurnFaceUpEffect::new(
                        ChooseSpec::Source,
                    )),
                );
                trigger(&mut g, s, vec![O(x)]);
                pop(&mut g);
                effect(&mut g, f, B, Effect::prevent_all_damage(Until::EndOfTurn));
                g.push_to_stack(StackEntry::ability(
                    f,
                    B,
                    vec![Effect::deal_damage(1, ChooseSpec::SpecificObject(s))],
                ));
                let mut dm = Pick(second, vec![]);
                resolve_stack_entry_with(&mut g, &mut dm)
                    .unwrap()
                    .expect_complete();
                assert_eq!(dm.1, vec![A]);
                assert_eq!(g.damage_on(s), 0);
                outcomes.push(g.damage_on(x))
            }
            assert_eq!(outcomes, [0, 0]);
        }
        36082 => {
            for flip in [false, true] {
                let mut g = game();
                let s = put(&mut g, c);
                let x = unit(&mut g, B);
                change(
                    &mut g,
                    if flip { s } else { x },
                    Modification::AddAbility(StaticAbility::first_strike()),
                );
                let n = g.calculated_power(s).unwrap();
                announce(&mut g, s, 0, vec![O(x)]);
                pop(&mut g);
                assert_eq!(g.damage_on(x), n as u32);
                assert_eq!(g.damage_on(s), 2)
            }
        }
        36121 => {
            for colored in [false, true] {
                let mut g = game();
                put(&mut g, c);
                let d = body(3)
                    .card_types(vec![Planeswalker])
                    .loyalty(9)
                    .color_indicator(if colored {
                        ColorSet::RED
                    } else {
                        ColorSet::COLORLESS
                    })
                    .build();
                let x = g.create_object_from_definition(&d, A, BF);
                refresh(&mut g);
                for color in [ColorSet::BLUE, ColorSet::COLORLESS, ColorSet::RED] {
                    g.create_object_from_definition(
                        &body(1)
                            .card_types(vec![Instant])
                            .color_indicator(color)
                            .build(),
                        A,
                        L,
                    );
                }
                assert_eq!(
                    g.current_colors(x),
                    Some(if colored {
                        ColorSet::RED
                    } else {
                        ColorSet::COLORLESS
                    })
                );
                let a = activations(&g, x).pop().expect("granted loyalty");
                act(&mut g, A, a, &mut First).unwrap();
                pop(&mut g);
                assert_eq!(g.players[0].library.len(), if colored { 2 } else { 3 });
                if colored {
                    let i = g.stack.last().unwrap().object_id;
                    assert_eq!(g.object(i).unwrap().colors(), ColorSet::RED)
                }
            }
        }
        36144 => {
            let s = put(&mut g, c);
            let x = unit(&mut g, A);
            set(&mut g, x, 7);
            g.add_counters(x, PLUS, 2).unwrap();
            assert_eq!(g.calculated_power(x), Some(9));
            let (mut e, _) = program(&g, s, 1);
            e.x_value = Some(4);
            g.push_to_stack(e);
            pop(&mut g);
            assert_eq!(g.calculated_power(x), Some(6));
            assert_eq!(g.calculated_toughness(x), Some(6))
        }
        36155 | 36156 => {
            let s = put(&mut g, c);
            let x = unit(&mut g, A);
            let y = g.create_object_from_definition(&body(1).build(), A, X);
            for (i, n) in [(y, 3), (x, 2)] {
                effect(
                    &mut g,
                    s,
                    A,
                    Effect::put_counters(CounterType::Time, n, ChooseSpec::SpecificObject(i)),
                );
                let q = pending(&mut g, s);
                if c.id == 36155 {
                    stack(&mut g, q, s, usize::from(i == x), vec![]);
                    if i == x {
                        pop(&mut g);
                        assert_eq!(tokens(&g).len(), 1)
                    }
                }
            }
            if c.id == 36156 {
                fund(&mut g, "8");
                let base = g.calculated_power(s).unwrap();
                let q = attack(&mut g, &[(s, At::Player(B))]);
                stack(&mut g, q, s, 1, vec![]);
                pop(&mut g);
                assert_eq!(g.calculated_power(s), Some(base + 2));
                assert_eq!(g.calculated_power(x), Some(2));
            }
        }
        36157 => {
            let s = put(&mut g, c);
            g.add_counters(s, PLUS, 4).unwrap();
            damage(&mut g, s, s);
            move_to(&mut g, s, X);
            pop(&mut g);
            assert_eq!(tokens(&g).len(), 2);
            assert_eq!(g.players[0].graveyard.len(), 0);
        }
        36172..=36175 => {
            let other = unit(&mut g, A);
            let mut d = body(1);
            if c.id == 36175 {
                d = d.with_ability(Ability::static_ability(StaticAbility::hexproof()));
                for color in [ColorSet::WHITE, ColorSet::BLACK] {
                    d = d.with_ability(Ability::static_ability(StaticAbility::hexproof_from(
                        ObjectFilter::default().with_colors(color),
                    )))
                }
            } else {
                d = d
                    .with_ability(Ability::static_ability(StaticAbility::flying()))
                    .with_ability(Ability::static_ability(StaticAbility::trample()))
            }
            let d = d.build();
            for _ in 0..2 {
                g.create_object_from_definition(&d, A, GY);
            }
            let s = arrive(&mut g, c);
            trigger(&mut g, s, vec![]);
            struct Spread(ObjectId, ObjectId, usize);
            impl DecisionMaker for Spread {
                fn decide_objects(
                    &mut self,
                    _: &GameState,
                    c: &SelectObjectsContext,
                ) -> Vec<ObjectId> {
                    let target = if self.2 == 0 { self.0 } else { self.1 };
                    self.2 += 1;
                    assert!(c.candidates.iter().any(|o| o.id == target && o.legal));
                    vec![target]
                }
            }
            resolve_stack_entry_with(&mut g, &mut Spread(other, s, 0))
                .unwrap()
                .expect_complete();
            assert!(g.stack.is_empty());
            let ks = if c.id == 36175 {
                vec![
                    CounterType::Hexproof,
                    CounterType::Named("hexproof from white".into()),
                    CounterType::Named("hexproof from black".into()),
                ]
            } else {
                vec![CounterType::Flying, CounterType::Trample]
            };
            assert_eq!(g.counter_count(s, PLUS), ks.len() as u32);
            for k in ks {
                assert_eq!(g.counter_count(other, k.clone()) + g.counter_count(s, k), 1)
            }
            if c.id == 36172 {
                assert_eq!(g.counter_count(other, CounterType::Flying), 1);
                assert_eq!(g.counter_count(s, CounterType::Trample), 1)
            }
        }
        36186 => {
            for late in [true, false] {
                let mut g = game();
                let s = put(&mut g, c);
                let x = unit(&mut g, A);
                stock(&mut g, A, 1);
                assert!(g.set_face_down(x));
                if !late {
                    effect(
                        &mut g,
                        x,
                        A,
                        Effect::new(ironsmith::effects::TurnFaceUpEffect::new(
                            ChooseSpec::Source,
                        )),
                    );
                    assert!(!g.is_face_down(x));
                }
                let mut t = CombatState::default();
                t.attackers.push(AttackerInfo {
                    creature: x,
                    target: At::Player(B),
                });
                let events = execute_combat_damage_step(&mut g, &t, false);
                let mut q = TriggerQueue::new();
                ironsmith::game_loop::queue_combat_damage_triggers(&mut g, &events, &mut q);
                try_drain_pending_trigger_events(&mut g, &mut q).unwrap();
                if late {
                    effect(
                        &mut g,
                        x,
                        A,
                        Effect::new(ironsmith::effects::TurnFaceUpEffect::new(
                            ChooseSpec::Source,
                        )),
                    );
                    assert!(!g.is_face_down(x));
                }

                stack(&mut g, q, s, usize::from(!late), vec![]);
                if !late {
                    pop(&mut g)
                }
                assert_eq!(g.players[0].hand.len(), usize::from(!late))
            }
        }
        36187 => {
            g.create_object_from_definition(&named("doubling-season", "Doubling Season"), A, BF);
            refresh(&mut g);
            let s = arrive(&mut g, c);
            trigger(&mut g, s, vec![]);
            pop(&mut g);
            assert_eq!(tokens(&g).len(), 2);
            for p in [B, A] {
                g.next_turn();
                let q = step(&mut g, p, Step::End);
                put_triggers_on_stack_with_dm(&mut g, &mut { q }, &mut First).unwrap();
                while !g.stack.is_empty() {
                    pop(&mut g)
                }
                assert_eq!(tokens(&g).len(), if p == A { 0 } else { 2 })
            }
        }
        _ => unreachable!(),
    }
}
fn kaya(c: &Case) {
    let mut g = three();
    match c.id {
        36224 | 36228 => {
            let s = put(&mut g, c);
            let x = unit(&mut g, A);
            let n = if c.id == 36224 { 2 } else { 1 };
            for _ in 0..n {
                announce(&mut g, s, 0, vec![O(x)]);
                pop(&mut g)
            }
            let ghost = CounterType::Named("ghostform".into());
            assert_eq!(g.counter_count(x, ghost.clone()), n);
            if c.id == 36228 {
                g.remove_counters(x, ghost, 1, None, None).unwrap();
            }
            move_to(&mut g, x, GY);
            let mut q = TriggerQueue::new();
            try_drain_pending_trigger_events(&mut g, &mut q).unwrap();
            assert_eq!(q.entries.len(), n as usize);
            put_triggers_on_stack_with_dm(&mut g, &mut q, &mut First).unwrap();
            for _ in 0..n {
                pop(&mut g)
            }
            assert_eq!(g.players[0].hand.len(), 1);
            assert_eq!(tokens(&g).len(), n as usize)
        }
        36227 => {
            for seen in [false, true] {
                let mut g = game();
                let s = put(&mut g, c);
                announce(&mut g, s, 2, vec![]);
                pop(&mut g);
                let x = g.create_object_from_definition(
                    &body(1).supertypes(vec![Supertype::Legendary]).build(),
                    A,
                    X,
                );
                assert!(g.set_face_down(x));
                if seen {
                    g.grant_face_down_exile_view(x, A)
                }
                assert_eq!(g.can_player_look_at_face_down_exiled_card(x, A), seen);
                g.next_turn();
                g.next_turn();
                let mut q = step(&mut g, A, Step::Upkeep);
                put_triggers_on_stack_with_dm(&mut g, &mut q, &mut First).unwrap();
                pop(&mut g);
                assert_eq!(g.stack.len(), usize::from(seen))
            }
        }
        36237 | 36381 => {
            let x = unit(&mut g, B);
            let y = unit(&mut g, C);
            unit(&mut g, B);
            unit(&mut g, C);
            if c.id == 36237 {
                let id = g.create_object_from_definition(&c.def, A, ST);
                g.push_to_stack(StackEntry::new(id, A).with_chosen_modes(Some(vec![0, 3])))
            } else {
                let s = put(&mut g, c);
                announce(&mut g, s, 1, vec![])
            }
            struct Sac(Vec<PlayerId>, ObjectId, ObjectId);
            impl DecisionMaker for Sac {
                fn decide_objects(
                    &mut self,
                    g: &GameState,
                    c: &SelectObjectsContext,
                ) -> Vec<ObjectId> {
                    assert!(g.battlefield.contains(&self.1) && g.battlefield.contains(&self.2));
                    self.0.push(c.player);
                    vec![if c.player == B { self.1 } else { self.2 }]
                }
            }
            let mut dm = Sac(vec![], x, y);
            resolve_stack_entry_with(&mut g, &mut dm)
                .unwrap()
                .expect_complete();
            assert_eq!(dm.0, [B, C]);
            assert!(!g.battlefield.contains(&x) && !g.battlefield.contains(&y));
            assert_eq!(g.players[1].graveyard.len(), 1);
            assert_eq!(g.players[2].graveyard.len(), 1);
        }
        36245 => {
            let s = put(&mut g, c);
            announce(&mut g, s, 1, vec![]);
            pop(&mut g);
            g.create_object_from_definition(&body(1).build(), B, GY);
            announce(&mut g, s, 2, vec![]);
            pop(&mut g);
            assert_eq!(tokens(&g).len(), 2);
            for t in tokens(&g) {
                assert_eq!(g.calculated_power(t), Some(1));
                assert_eq!(g.current_colors(t), Some(ColorSet::WHITE));
                assert!(g.object_has_ability(t, &StaticAbility::flying()));
                assert!(g.object(t).unwrap().subtypes.contains(&Subtype::Spirit))
            }
        }
        36247 | 36248 => {
            let s = put(&mut g, c);
            let x = unit(&mut g, A);
            let illegal = c.id == 36248;
            announce(&mut g, s, 0, if illegal { vec![O(x)] } else { vec![] });
            if illegal {
                hide(&mut g, x);
                assert!(invalid(&g))
            } else {
                move_to(&mut g, s, GY);
            }
            pop(&mut g);
            assert_eq!(g.players[0].life, if illegal { 20 } else { 18 });
            assert_eq!(g.battlefield.contains(&s), illegal);
            assert!(g.battlefield.contains(&x));
            assert!(g.exile.is_empty())
        }
        36255 => {
            for aura in [true, false] {
                let mut g = game();
                let s = put(&mut g, c);
                let x = g.create_object_from_definition(
                    &body(2).card_types(vec![Creature, Enchantment]).build(),
                    B,
                    BF,
                );
                if aura {
                    let t = unit(&mut g, B);
                    change(&mut g, x, Modification::SetCardTypes(vec![Enchantment]));
                    change(&mut g, x, Modification::AddSubtypes(vec![Subtype::Aura]));
                    assert!(g.attach_object_to_target(x, AttachmentTarget::Object(t)));
                    assert!(g.current_has_subtype(x, Subtype::Aura));
                }
                announce(&mut g, s, 2, vec![O(x)]);
                pop(&mut g);
                assert_eq!(g.exile.len(), 1);
                assert_eq!(tokens(&g).len(), usize::from(!aura));
            }
        }
        36257 => {
            let s = put(&mut g, c);
            for p in [A, B, B, B] {
                g.create_object_from_definition(&body(1).build(), p, X);
            }
            effect(&mut g, s, A, Effect::prevent_all_damage(Until::EndOfTurn));
            announce(&mut g, s, 2, vec![P(B)]);
            pop(&mut g);
            assert_eq!(g.players[1].life, 20);
            assert_eq!(g.players[0].life, 23)
        }
        36259 | 36260 | 36261 => {
            let s = put(&mut g, c);
            if c.id == 36261 {
                let x = unit(&mut g, A);
                let y = unit(&mut g, B);
                let z = unit(&mut g, C);
                let u = unit(&mut g, C);
                announce(&mut g, s, 3, vec![O(x), O(y), O(z)]);
                pop(&mut g);
                assert_eq!(g.exile.len(), 3);
                assert!(g.battlefield.contains(&u));
                assert!([x, y, z].iter().all(|i| !g.battlefield.contains(i)));
            } else {
                announce(&mut g, s, 2, vec![]);
                pop(&mut g);
                let t = tokens(&g)[0];
                let x = unit(&mut g, A);
                let z = g.create_object_from_definition(&body(6).build(), A, BF);
                super::prepare::copy_as(&mut g, x, z);
                assert_eq!(g.calculated_power(x), Some(6));
                let y = move_to(&mut g, x, X);
                trigger(&mut g, s, vec![O(t)]);
                if c.id == 36259 {
                    move_to(&mut g, y, GY);
                }
                pop(&mut g);
                assert_eq!(
                    g.calculated_power(t),
                    Some(if c.id == 36259 { 1 } else { 2 })
                );
                assert!(g.object_has_ability(t, &StaticAbility::flying()))
            }
        }
        36290 => {
            let s = put(&mut g, c);
            let x = g.create_object_from_definition(&body(7).build(), B, BF);
            let m = named("kessig-malcontents", "Kessig Malcontents");
            for _ in 0..2 {
                g.create_object_from_definition(
                    &body(1).subtypes(vec![Subtype::Human]).build(),
                    A,
                    BF,
                );
            }
            let u = g.create_object_from_definition(&m, A, H);
            let v = g.create_object_from_definition(
                &body(8)
                    .card_types(vec![Planeswalker, Creature])
                    .loyalty(10)
                    .build(),
                B,
                BF,
            );
            let u = move_to(&mut g, u, BF);
            trigger(&mut g, u, vec![O(v)]);
            pop(&mut g);
            assert_eq!(g.damage_on(v), 3);
            assert_eq!(g.damage_on(x), 0);
            trigger(&mut g, s, vec![]);
            pop(&mut g);
            assert_eq!(g.counter_count(s, PLUS), 1)
        }
        36306 => {
            for pay in [true, false] {
                let mut g = game();
                let s = g.create_object_from_definition(&c.def, B, BF);
                let x = unit(&mut g, A);
                fund(&mut g, "3");
                let q = attack(&mut g, &[(x, At::Player(B))]);
                stack(&mut g, q, s, 1, vec![]);
                pop_as(&mut g, pay);
                assert_eq!(tokens(&g).len(), usize::from(!pay));
                assert_eq!(g.players[0].mana_pool.total(), if pay { 0 } else { 3 })
            }
        }
        36317 => {
            for n in 0..3 {
                let mut g = game();
                let s = put(&mut g, c);
                let r = g.create_object_from_definition(
                    &body(1).color_indicator(ColorSet::RED).build(),
                    A,
                    if n == 0 { H } else { BF },
                );
                stock(&mut g, B, 1);
                effect(&mut g, r, B, Effect::draw(1));
                let q = pending(&mut g, s);
                stack(&mut g, q, s, usize::from(n != 0), vec![]);
                if n == 1 {
                    move_to(&mut g, r, GY);
                }
                if n != 0 {
                    pop(&mut g)
                }
                assert_eq!(g.players[1].life, if n == 2 { 19 } else { 20 })
            }
        }
        36331 => {
            let s = put(&mut g, c);
            let x = unit(&mut g, B);
            assert!(g.attach_object_to_target(s, AttachmentTarget::Object(x)));
            stock(&mut g, A, 1);
            for p in [A, C] {
                effect(
                    &mut g,
                    x,
                    B,
                    Effect::deal_damage(1, ChooseSpec::SpecificPlayer(p)),
                );
                let q = pending(&mut g, s);
                stack(&mut g, q, s, usize::from(p == C), vec![]);
                if p == C {
                    pop(&mut g)
                }
                assert_eq!(g.players[0].hand.len(), usize::from(p == C))
            }
        }
        _ => unreachable!(),
    }
}
fn kellan(c: &Case) {
    let split = subject(&json!({"route":"fire-ice","faces":["Fire","Ice"]}));
    for n in 0..if c.id == 36501 { 8 } else { 2 } {
        let mut g = game();
        for d in &split {
            g.register_linked_face_definition(d)
        }
        if c.id < 36500 {
            let d = if c.id == 36455 && n == 0 {
                split[0].clone()
            } else if c.id == 36449 && n == 0 {
                CardDefinitionBuilder::new(CardId::new(), "No cost")
                    .card_types(vec![Artifact])
                    .build()
            } else {
                body(2)
                    .mana_cost(ManaCost::from_generic(if c.id == 36449 { 4 } else { 3 }))
                    .build()
            };
            let x = g.create_object_from_definition(&d, A, H);
            let s = arrive(&mut g, c);
            trigger(&mut g, s, vec![]);
            pop(&mut g);
            let permitted = (c.id == 36449) == (n == 0);
            assert_eq!(g.players[0].hand.contains(&x), !permitted);
            assert_eq!(g.exile.len(), usize::from(permitted));
            continue;
        }
        let s = put(&mut g, c);
        let typ = if c.id == 36501 {
            [
                Artifact,
                Battle,
                Creature,
                Enchantment,
                Planeswalker,
                Instant,
                Sorcery,
                Land,
            ][n]
        } else {
            Creature
        };
        let mv = if c.id == 36501 { 2 } else { 2 + n };
        let x = g.create_object_from_definition(
            &body(3)
                .card_types(vec![typ])
                .mana_cost(ManaCost::from_generic(mv as u32))
                .build(),
            A,
            H,
        );
        let d = match c.id {
            36504 => split[0].clone(),
            36503 => body(1)
                .mana_cost(ManaCost::from_symbols(vec![ManaSymbol::X, ManaSymbol::Red]))
                .build(),
            _ => body(1).mana_cost(ManaCost::from_generic(2)).build(),
        };
        let y = g.create_object_from_definition(&d, A, ST);
        let mut e = StackEntry::new(y, A);
        if c.id == 36503 {
            e.x_value = Some(1);
            g.object_mut(y).unwrap().x_value = Some(1)
        }
        g.push_to_stack(e);
        let ev = TriggerEvent::new(
            SpellCastEvent::from_completed_cast(y, A, X, &g),
            Default::default(),
        );
        g.queue_trigger_event(ev.provenance(), ev);
        trigger(&mut g, s, vec![]);
        pop(&mut g);
        let cast = if c.id == 36501 { n < 5 } else { n == 0 };
        assert_eq!(
            g.stack.len(),
            1 + usize::from(cast),
            "type {typ:?} value {mv}"
        );
        assert_eq!(g.players[0].hand.contains(&x), !cast && typ != Land);
    }
}
fn middle(c: &Case) {
    let mut g = game();
    match c.id {
        36382 | 36385 => {
            let mut g = three();
            let s = put(&mut g, c);
            let d = body(2).build();
            g.create_object_from_definition(&d, B, GY);
            g.create_object_from_definition(
                &body(3).mana_cost(ManaCost::from_generic(2)).build(),
                C,
                GY,
            );
            g.turn.phase = Phase::Ending;
            g.turn.step = Some(Step::End);
            let mut q = TriggerQueue::new();
            generate_and_queue_step_triggers(&mut g, &mut q);
            stack(&mut g, q, s, 1, vec![]);
            pop_as(&mut g, c.id == 36385);
            if c.id == 36382 {
                assert_eq!(g.exile.len(), 2);
                assert!(g.stack.is_empty());
                assert_eq!(g.players[1].life, 20)
            } else {
                assert_eq!(g.stack.len(), 2);
                assert_eq!(g.players[1].life, 19);
                assert_eq!(g.players[2].life, 18);
                let a = g
                    .object(g.stack.last().unwrap().object_id)
                    .unwrap()
                    .stable_id;
                pop(&mut g);
                assert_eq!(g.stack.len(), 1);
                assert!(
                    g.battlefield
                        .iter()
                        .any(|&x| g.object(x).unwrap().stable_id == a)
                );
            }
        }
        36388 => {
            let s = put(&mut g, c);
            let land =
                g.create_object_from_definition(&body(1).card_types(vec![Land]).build(), A, BF);
            stock(&mut g, A, 1);
            announce(&mut g, s, 0, vec![]);
            assert!(g.stack.last().unwrap().targets.is_empty());
            struct Return(ObjectId);
            impl DecisionMaker for Return {
                fn decide_boolean(&mut self, g: &GameState, _: &BooleanContext) -> bool {
                    assert_eq!(g.players[0].hand.len(), 1);
                    true
                }
                fn decide_objects(
                    &mut self,
                    g: &GameState,
                    c: &SelectObjectsContext,
                ) -> Vec<ObjectId> {
                    assert_eq!(g.players[0].hand.len(), 1);
                    assert!(c.candidates.iter().any(|o| o.id == self.0));
                    vec![self.0]
                }
            }
            resolve_stack_entry_with(&mut g, &mut Return(land))
                .unwrap()
                .expect_complete();
            assert_eq!(g.players[0].hand.len(), 2);
            assert!(!g.battlefield.contains(&land))
        }
        36401 => {
            let s = put(&mut g, c);
            stock(&mut g, A, 9);
            let q = attack(&mut g, &[(s, At::Player(B))]);
            stack(&mut g, q, s, 1, vec![]);
            g.add_counters(s, PLUS, 3).unwrap();
            let n = g.calculated_power(s).unwrap();
            move_to(&mut g, s, GY);
            struct Seen(usize);
            impl DecisionMaker for Seen {
                fn view_cards(
                    &mut self,
                    _: &GameState,
                    _: PlayerId,
                    ids: &[ObjectId],
                    _: &ironsmith::decisions::context::ViewCardsContext,
                ) {
                    self.0 += ids.len()
                }
            }
            let mut dm = Seen(0);
            resolve_stack_entry_with(&mut g, &mut dm)
                .unwrap()
                .expect_complete();
            assert_eq!(dm.0, n as usize)
        }
        36422 => {
            let s = put(&mut g, c);
            g.remove_summoning_sickness(s);
            fund(&mut g, "1r");
            let a = activations(&g, s).pop().unwrap();
            act(
                &mut g,
                A,
                a,
                &mut Choice {
                    yes: true,
                    ts: vec![P(B)],
                    x: 0,
                },
            )
            .unwrap();
            g.create_object_from_definition(&body(1).build(), A, H);
            pop(&mut g);
            assert_eq!(g.players[1].life, 19)
        }
        36439 => {
            let s = put(&mut g, c);
            let d = named("the-flame-of-keld", "The Flame of Keld");
            let x = g.create_object_from_definition(&d, A, BF);
            g.add_counters(x, CounterType::Lore, 1).unwrap();
            let _ = pending(&mut g, x);
            stock(&mut g, A, 2);
            let q = attack(&mut g, &[(s, At::Player(B))]);
            stack(&mut g, q, s, 1, vec![O(x)]);
            pop(&mut g);
            assert_eq!(g.counter_count(x, CounterType::Lore), 2);
            trigger(&mut g, x, vec![]);
            pop(&mut g);
            assert_eq!(g.turn.step, Some(Step::DeclareAttackers));
            assert_eq!(g.players[0].hand.len(), 2)
        }
        36449 | 36455 | 36501 | 36503 | 36504 => kellan(c),
        36480 => {
            let s = put(&mut g, c);
            stock(&mut g, A, 1);
            let x = g.create_object_from_definition(
                &body(1)
                    .card_types(vec![Artifact])
                    .with_ability(Ability::static_ability(StaticAbility::indestructible()))
                    .build(),
                A,
                BF,
            );
            let q = attack(&mut g, &[(s, At::Player(B))]);
            stack(&mut g, q, s, 1, vec![O(x)]);
            pop(&mut g);
            assert!(g.battlefield.contains(&x));
            assert_eq!(g.players[0].hand.len(), 1)
        }
        36537 | 36538 => {
            let id = g.create_object_from_definition(&c.def, A, H);
            fund(&mut g, "2");
            assert!(offer(&g, id).is_none());
            let x = g.create_object_from_definition(
                &body(2)
                    .subtypes(vec![Subtype::Samurai])
                    .mana_cost(ManaCost::from_symbols(vec![
                        ManaSymbol::Red,
                        ManaSymbol::Red,
                    ]))
                    .build(),
                A,
                H,
            );
            assert!(offer(&g, x).is_none());
            let s = put(&mut g, c);
            assert!(offer(&g, x).is_some());
            if c.id == 36537 {
                g.turn.phase = Phase::Combat;
                g.turn.step = Some(Step::BeginCombat);
                assert!(offer(&g, x).is_none())
            } else {
                move_to(&mut g, s, GY);
                refresh(&mut g);
                assert!(offer(&g, x).is_none());
                fund(&mut g, "w");
                assert!(offer(&g, id).is_some())
            }
        }
        36540 => {
            let s = put(&mut g, c);
            let x = g.create_object_from_definition(
                &named("chandra-novice-pyromancer", "Chandra, Novice Pyromancer"),
                A,
                BF,
            );
            g.add_counters(x, CounterType::Loyalty, 3).unwrap();
            let a = activations(&g, x).remove(0);
            act(&mut g, A, a, &mut First).unwrap();
            assert_eq!(g.stack.len(), 2);
            assert_eq!(g.stack.last().unwrap().object_id, s);
            pop(&mut g);
            assert_eq!(g.players[1].life, 19);
            assert_eq!(g.stack.last().unwrap().object_id, x)
        }
        36541 => {
            let s = put(&mut g, c);
            stock(&mut g, A, 1);
            g.create_object_from_definition(&body(1).card_types(vec![Land]).build(), A, L);
            effect(&mut g, s, A, Effect::draw(1));
            assert_eq!(g.players[0].hand.len(), 1);
            trigger(&mut g, s, vec![]);
            pop(&mut g);
            assert_eq!(g.players[0].hand.len(), 2);
            assert!(pending(&mut g, s).entries.is_empty())
        }
        _ => unreachable!(),
    }
}
fn late(c: &Case) {
    let mut g = game();
    match c.id {
        36580 => {
            let s = put(&mut g, c);
            let x = g.create_object_from_definition(&body(1).build(), A, GY);
            let q = attack(&mut g, &[(s, At::Player(B))]);
            stack(&mut g, q, s, 1, vec![]);
            move_to(&mut g, x, X);
            for _ in 0..3 {
                g.create_object_from_definition(&body(1).build(), A, GY);
            }
            pop(&mut g);
            assert_eq!(tokens(&g).len(), 3);
            for x in tokens(&g) {
                assert!(g.is_tapped(x));
                assert!(
                    g.combat
                        .as_ref()
                        .unwrap()
                        .attackers
                        .iter()
                        .any(|a| a.creature == x)
                );
            }
        }
        36586 => {
            for early in [false, true] {
                let mut g = game();
                let s = put(&mut g, c);
                let x = unit(&mut g, B);
                for typ in [Land, Instant, Sorcery] {
                    g.create_object_from_definition(&body(1).card_types(vec![typ]).build(), A, GY);
                }
                if early {
                    g.create_object_from_definition(&body(1).build(), A, GY);
                }
                let other = unit(&mut g, A);
                let y = g.create_object_from_definition(&body(3).build(), B, BF);
                attack(&mut g, &[(s, At::Player(B)), (other, At::Player(B))]);
                block(&mut g, &[(x, s), (y, other)]);
                assert_eq!(g.object_has_ability(s, &StaticAbility::trample()), early);
                let combat = g.combat.clone().unwrap();
                execute_combat_damage_step(&mut g, &combat, false);
                ironsmith::rules::state_based::apply_state_based_actions_with(&mut g, &mut First)
                    .unwrap();
                refresh(&mut g);
                assert!(!g.battlefield.contains(&other));
                assert!(g.object_has_ability(s, &StaticAbility::trample()));
                assert_eq!(g.players[1].life, if early { 16 } else { 20 });
            }
        }
        36591 => {
            let s = arrive(&mut g, c);
            trigger(&mut g, s, vec![P(B)]);
            for p in [A, A, B] {
                g.create_object_from_definition(
                    &body(1).subtypes(vec![Subtype::Human]).build(),
                    p,
                    BF,
                );
            }
            pop(&mut g);
            assert_eq!(g.players[1].life, 17)
        }
        36606..=36608 => {
            let s = put(&mut g, c);
            let p = if c.id == 36608 { B } else { A };
            g.turn.active_player = p;
            g.turn.priority_player = Some(p);
            let x = g.create_object_from_definition(
                &body(2)
                    .card_types(if c.id == 36608 {
                        vec![Creature]
                    } else {
                        vec![Creature, Enchantment]
                    })
                    .build(),
                p,
                BF,
            );
            let aura = g.create_object_from_definition(
                &body(1)
                    .card_types(vec![Enchantment])
                    .subtypes(vec![Subtype::Aura])
                    .build(),
                A,
                BF,
            );
            assert!(g.attach_object_to_target(aura, AttachmentTarget::Object(x)));
            let mut ds = vec![(x, At::Player(if p == A { B } else { A }))];
            if c.id == 36607 {
                ds.push((s, At::Player(B)))
            }
            stock(&mut g, A, 3);
            let q = attack(&mut g, &ds);
            let n = match c.id {
                36606 => 1,
                36607 => 2,
                _ => 0,
            };
            stack(&mut g, q, s, n, vec![]);
            for _ in 0..n {
                pop(&mut g)
            }
            assert_eq!(g.players[0].hand.len(), n)
        }
        _ => unreachable!(),
    }
}
pub(super) fn run(c: &Case) {
    match c.id {
        ..=36187 => run_early(c),
        ..=36381 => kaya(c),
        ..=36541 => middle(c),
        _ => late(c),
    }
}
