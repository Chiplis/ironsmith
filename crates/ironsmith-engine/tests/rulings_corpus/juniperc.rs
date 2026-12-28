//! Third Juniper section. Inspect payment, trigger and zone outcomes on the named cards.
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
    LegalAction, compute_legal_actions,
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
    AttackTarget as At, AttackerDeclaration, ChooseSpec, ObjectKind, Supertype,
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
    Ability, continuous::PtSublayer, decisions::context::SelectOptionsContext,
    object::AttachmentTarget,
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
use ChooseSpec::{SpecificObject as Obj, SpecificPlayer as Pl};
use ironsmith::turn::execute_untap_step;
fn cast_one(g: &mut GameState, id: ObjectId, target: Option<ObjectId>) {
    use ironsmith::{
        PriorityLoopState, PriorityResponse,
        decision::GameProgress,
        game_loop::{apply_decision_context_with_dm, apply_priority_response_with_dm},
    };
    let a = offer(g, id).unwrap();

    let mut state = PriorityLoopState::new(g.players_in_game());
    let mut q = TriggerQueue::new();
    let dm = &mut Choice {
        ts: target.map(|x| vec![O(x)]).unwrap_or_default(),
        yes: true,
        x: 1,
    };
    let mut p = apply_priority_response_with_dm(
        g,
        &mut q,
        &mut state,
        &PriorityResponse::PriorityAction(a),
        dm,
    )
    .unwrap();
    for _ in 0..28 {
        if state.pending_cast.is_none() && state.pending_method_selection.is_none() {
            break;
        }
        let GameProgress::NeedsDecisionCtx(ctx) = p else {
            panic!("interrupted proposal")
        };
        // An X prompt can have an unbounded maximum. Choose the value
        // budgeted by fund() rather than maximizing the payment.
        p = if matches!(&ctx, ironsmith::decisions::context::DecisionContext::Number(n) if n.is_x_value) {
            apply_priority_response_with_dm(g, &mut q, &mut state, &PriorityResponse::XValue(1), dm)
        } else if matches!(&ctx,ironsmith::decisions::context::DecisionContext::Modes(_)) {
            apply_priority_response_with_dm(g,&mut q,&mut state,&PriorityResponse::Modes(vec![0,1]),dm)
        } else {
            apply_decision_context_with_dm(g, &mut q, &mut state, &ctx, dm)
        }.unwrap();
    }
    assert!(state.pending_cast.is_none() && state.pending_method_selection.is_none());
    put_triggers_on_stack_with_dm(g, &mut q, dm).unwrap();
}
fn cast(g: &mut GameState, x: ObjectId) {
    let a = offer(g, x).unwrap();
    act(g, A, a, &mut First).unwrap()
}
fn phase(g: &mut GameState, p: Phase, t: Step) -> TriggerQueue {
    g.turn.phase = p;
    g.turn.step = Some(t);
    let mut q = TriggerQueue::new();
    generate_and_queue_step_triggers(g, &mut q);
    q
}
fn all(g: &mut GameState) {
    let mut q = TriggerQueue::new();
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    put_triggers_on_stack_with_dm(g, &mut q, &mut First).unwrap();
}
fn hit(g: &mut GameState, s: ObjectId, x: ObjectId) {
    effect(g, s, A, Effect::deal_damage(1, Obj(x)))
}
fn typ(t: CardType) -> CardDefinition {
    body(1).card_types(vec![t]).build()
}
fn start(c: &Case) {
    let mut g = game();
    let s = put(&mut g, c);
    match c.id {
        36615 => {
            let d = body(2)
                .mana_cost(ManaCost::from_generic(3))
                .supertypes(vec![Supertype::Legendary])
                .build();
            let x = g.create_object_from_definition(&d, A, GY);
            fund(&mut g, "1");
            assert!(offer(&g, x).is_none());
            announce(&mut g, s, 0, vec![]);
            pop(&mut g);
            assert!(offer(&g, x).is_none());
            fund(&mut g, "1");
            cast(&mut g, x);
            assert_eq!(g.players[0].mana_pool.total(), 0);
            assert_eq!(g.stack.len(), 1)
        }
        36695..=36698 => {
            for p in [A, B] {
                stock(&mut g, p, 3)
            }
            let f = unit(&mut g, B);
            let twice = c.id == 36697;
            if c.id == 36698 {
                move_to(&mut g, s, GY);
            } else {
                let mut es = vec![Effect::deal_damage(1, Obj(s))];
                if twice {
                    es.push(Effect::deal_damage(1, Obj(s)))
                } else {
                    es.push(Effect::tap(Obj(s)))
                }
                g.push_to_stack(StackEntry::ability(f, B, es));
                pop(&mut g);
                assert_eq!(g.current_controller(s), Some(if twice { A } else { B }));
                assert_eq!(g.damage_on(s), 0);
                if !twice {
                    assert!(g.is_tapped(s))
                }
            }
            assert_eq!(g.players[0].hand.len(), 0);
            assert!(g.stack.is_empty());
            all(&mut g);
            assert_eq!(g.stack.len(), if twice { 2 } else { 1 });
            if twice {
                assert_eq!(g.stack.last().unwrap().controller, B);
                pop(&mut g);
                assert_eq!(g.players[1].hand.len(), 2);
                assert_eq!(g.players[0].hand.len(), 0)
            }
            assert_eq!(g.stack.last().unwrap().controller, A);
            pop(&mut g);
            assert_eq!(g.players[0].hand.len(), 2)
        }
        36699..=36702 => {
            stock(&mut g, A, 2);
            announce(&mut g, s, 0, vec![]);
            pop(&mut g);
            assert_eq!(g.exile.len(), 1);
            let x = *g.exile.iter().next().unwrap();
            assert!(!g.is_face_down(x));
            assert_eq!(g.counter_count(x, CounterType::Study), 1);
            move_to(&mut g, s, GY);
            assert_eq!(g.counter_count(x, CounterType::Study), 1);
            if c.id == 36701 {
                let y = put(&mut g, c);
                announce(&mut g, y, 1, vec![]);
                pop(&mut g);
                assert_eq!(g.counter_count(tokens(&g)[0], PLUS), 1)
            }
            if c.id >= 36701 {
                let y = g.create_object_from_definition(&c.faces[1], A, BF);
                let (mut e, _) = program(&g, y, 0);
                e.x_value = Some(0);
                g.push_to_stack(e);
                pop(&mut g);
                assert_eq!(g.players[0].library.len(), 1);
                assert_eq!(g.players[0].hand.len(), 1);
                assert!(g.exile.is_empty())
            }
        }
        36726 | 36727 => {
            let x = g.create_object_from_definition(&typ(Artifact), B, BF);
            let z = unit(&mut g, B);
            g.tap(s);
            announce(&mut g, s, 0, vec![]);
            pop(&mut g);
            assert!(g.is_tapped(x));
            let y = g.create_object_from_definition(&typ(Artifact), B, BF);
            change(&mut g, z, Modification::AddCardTypes(vec![Artifact]));
            g.tap(y);
            g.tap(z);
            g.turn.active_player = B;
            g.turn.phase = Phase::Beginning;
            g.turn.step = Some(Step::Untap);
            execute_untap_step(&mut g);
            assert!(g.is_tapped(x));
            assert!(!g.is_tapped(y) && !g.is_tapped(z));
            g.turn.active_player = A;
            execute_untap_step(&mut g);
            assert!(!g.is_tapped(s))
        }
        36728 => {
            let x = unit(&mut g, B);
            let y = unit(&mut g, A);
            change(
                &mut g,
                y,
                Modification::AddAbility(StaticAbility::lifelink()),
            );
            announce(&mut g, s, 0, vec![O(x)]);
            move_to(&mut g, s, GY);
            pop(&mut g);
            hit(&mut g, y, x);
            assert_eq!(g.players[1].graveyard.len(), 1);
            assert_eq!(g.players[0].life, 20)
        }
        36730 => {
            effect(&mut g, s, A, Effect::create_tokens(body(1).build(), 1));
            let t = tokens(&g)[0];
            fund(&mut g, "2");
            let q = phase(&mut g, Phase::Ending, Step::End);
            stack(&mut g, q, s, 1, vec![]);
            pop(&mut g);
            assert!(!g.battlefield.contains(&t));
            assert_eq!(g.calculated_power(tokens(&g)[0]), Some(4))
        }
        36766 => {
            let x = g.create_object_from_definition(
                &named("atmospheric-greenhouse", "Atmospheric Greenhouse"),
                A,
                BF,
            );
            g.add_counters(x, CounterType::Charge, 1).unwrap();
            let a = activations(&g, x).remove(0);
            let n = g.calculated_power(s).unwrap();
            act(&mut g, A, a, &mut First).unwrap();
            assert!(g.is_tapped(s));
            assert_eq!(g.stack.len(), 2);
            assert_eq!(g.stack.last().unwrap().object_id, s);
            resolve_stack_entry_with(&mut g, &mut First)
                .unwrap()
                .expect_complete();
            assert_eq!(g.counter_count(x, CounterType::Charge), 2);
            pop(&mut g);
            assert_eq!(g.counter_count(x, CounterType::Charge), 2 + n as u32)
        }
        36773 => {
            let x = unit(&mut g, B);
            let y = g.create_object_from_definition(
                &body(6)
                    .with_ability(Ability::static_ability(StaticAbility::flying()))
                    .build(),
                B,
                BF,
            );
            super::prepare::copy_as(&mut g, x, y);
            let q = phase(&mut g, Phase::Combat, Step::BeginCombat);
            stack(&mut g, q, s, 1, vec![O(x)]);
            pop(&mut g);
            assert!(g.is_tapped(x));
            assert!(
                g.current_name(s)
                    .unwrap()
                    .eq_ignore_ascii_case(c.name.as_str())
            );
            assert!(g.object_has_ability(s, &StaticAbility::flying()));
            assert!(g.object_has_ability(s, &StaticAbility::vigilance()));
            assert_eq!(g.calculated_power(s), Some(7))
        }
        36843 => {
            move_to(&mut g, s, GY);
            let x = g.create_object_from_definition(&c.def, A, H);
            g.turn.phase = Phase::Combat;
            g.turn.step = Some(Step::BeginCombat);
            fund(&mut g, "3g");
            cast(&mut g, x);
            let y = g.stack.last().unwrap().object_id;
            assert!(g.object_has_card_type(y, Creature));
            assert!(!g.object_has_card_type(y, Instant))
        }
        36853 => {
            let x = unit(&mut g, B);
            g.tap(s);
            effect(&mut g, s, A, Effect::untap(Obj(s)));
            trigger(&mut g, s, vec![O(x)]);
            pop(&mut g);
            assert_eq!(g.exile.len(), 1);
            assert_eq!(g.current_controller(tokens(&g)[0]), Some(A))
        }
        36858 | 36862 | 36864 => {
            stock(&mut g, A, 4);
            announce(&mut g, s, 0, vec![]);
            pop(&mut g);
            let x = *g.exile.iter().next().unwrap();
            fund(&mut g, "3");
            assert!(offer(&g, x).is_none());
            if c.id == 36862 {
                let other = put(&mut g, c);
                announce(&mut g, other, 1, vec![]);
                pop(&mut g);
                assert!(offer(&g, x).is_none())
            }
            announce(&mut g, s, 1, vec![]);
            pop(&mut g);
            assert!(offer(&g, x).is_some());
            if c.id == 36858 {
                cast(&mut g, x);
                let y = g.stack.pop().unwrap().object_id;
                let z = move_to(&mut g, y, X);
                assert!(offer(&g, z).is_none())
            }
            if c.id == 36864 {
                g.turn.phase = Phase::Combat;
                g.turn.step = Some(Step::BeginCombat);
                assert!(offer(&g, x).is_none())
            }
        }
        36867 => {
            let x = unit(&mut g, B);
            let id = g.create_object_from_definition(
                &named("rangers-of-ithilien", "Rangers of Ithilien"),
                A,
                H,
            );
            let r = move_to(&mut g, id, BF);
            change(&mut g, r, Modification::AddSubtypes(vec![Subtype::Spirit]));
            trigger(&mut g, r, vec![O(x)]);
            pop(&mut g);
            assert_eq!(g.current_controller(x), Some(A));
            let t = g.create_object_from_definition(&named("giant-growth", "Giant Growth"), A, H);
            fund(&mut g, "g");
            let a = offer(&g, t).unwrap();
            act(
                &mut g,
                A,
                a,
                &mut Choice {
                    ts: vec![O(r)],
                    yes: true,
                    x: 0,
                },
            )
            .unwrap();
            assert_eq!(g.stack.last().unwrap().object_id, s);
            pop(&mut g);
            assert!(g.is_phased_out(r));
            pop(&mut g);
            g.next_turn();
            g.next_turn();
            g.turn.phase = Phase::Beginning;
            g.turn.step = Some(Step::Untap);
            execute_untap_step(&mut g);
            refresh(&mut g);
            assert_eq!(g.current_controller(x), Some(B))
        }
        _ => unreachable!(),
    }
}
fn special(c: &Case) {
    let mut g = game();
    match c.id {
        36790 => {
            for n in 0..3 {
                let mut g = game();
                for p in [A, B].into_iter().take(n) {
                    g.create_object_from_definition(&c.def, p, GY);
                }
                let s = g.create_object_from_definition(&c.def, A, ST);
                announce(&mut g, s, 0, vec![P(B)]);
                pop(&mut g);
                assert_eq!(g.players[1].life, 18 - n as i32);
                assert_eq!(g.players[0].graveyard.len(), 1 + usize::from(n > 0))
            }
        }
        36793 => {
            let k = g.create_object_from_definition(
                &named("kazarov-sengir-pureblood", "Kazarov, Sengir Pureblood"),
                A,
                BF,
            );
            let x = g.create_object_from_definition(&body(7).build(), B, BF);
            for _ in 0..2 {
                g.create_object_from_definition(&body(1).build(), A, H);
            }
            let s = g.create_object_from_definition(&c.def, A, ST);
            announce(&mut g, s, 0, vec![]);
            struct Again(bool);
            impl DecisionMaker for Again {
                fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
                    c.can_accept && std::mem::take(&mut self.0)
                }
                fn decide_number(&mut self, _: &GameState, c: &NumberContext) -> u32 {
                    1u32.clamp(c.min, c.max)
                }
            }
            resolve_stack_entry_with(&mut g, &mut Again(true))
                .unwrap()
                .expect_complete();
            assert_eq!(g.damage_on(x), 2);
            assert_eq!(pending(&mut g, k).entries.len(), 2)
        }
        36830 => {
            let x = unit(&mut g, A);
            let y = g.create_object_from_definition(
                &body(5).subtypes(vec![Subtype::Elf]).build(),
                B,
                BF,
            );
            super::prepare::copy_as(&mut g, x, y);
            let s = g.create_object_from_definition(&c.def, A, ST);
            announce(&mut g, s, 0, vec![]);
            struct Elf;
            impl DecisionMaker for Elf {
                fn decide_options(
                    &mut self,
                    g: &GameState,
                    c: &SelectOptionsContext,
                ) -> Vec<usize> {
                    if let Some(o) = c.options.iter().find(|o| o.description == "Elf") {
                        return vec![o.index];
                    }
                    First.decide_options(g, c)
                }
            }
            resolve_stack_entry_with(&mut g, &mut Elf)
                .unwrap()
                .expect_complete();
            assert_eq!(tokens(&g).len(), 1);
            let t = tokens(&g)[0];
            assert_eq!(g.calculated_power(t), Some(5));
            assert!(g.object(t).unwrap().subtypes.contains(&Subtype::Elf))
        }
        36904 => {
            let s = put(&mut g, c);
            let x = unit(&mut g, B);
            let q = attack(&mut g, &[(s, At::Player(B))]);
            stack(&mut g, q, s, 1, vec![O(x)]);
            assert_eq!(g.stack.last().unwrap().targets, vec![O(x)]);
            assert!(!invalid(&g));
            pop(&mut g);
            assert!(!g.object_has_ability(x, &StaticAbility::flying()))
        }
        36911 => {
            let s = put(&mut g, c);
            let x = g.create_object_from_definition(
                &body(4)
                    .with_ability(Ability::static_ability(StaticAbility::lifelink()))
                    .build(),
                A,
                BF,
            );
            move_to(&mut g, x, GY);
            trigger(&mut g, s, vec![]);
            pop(&mut g);
            assert_eq!(g.players[0].life, 18);
            let t = tokens(&g)[0];
            let mut combat = CombatState::default();
            combat.attackers.push(AttackerInfo {
                creature: t,
                target: At::Player(B),
            });
            execute_combat_damage_step(&mut g, &combat, false);
            assert_eq!(g.players[0].life, 19);
            assert_eq!(g.players[1].life, 19);
            assert_eq!(g.players[1].poison_counters, 1)
        }
        36949 => {
            for mask in 0..4 {
                let mut g = game();
                let s = put(&mut g, c);
                let mut want = vec![];
                for (i, t) in [Creature, Land, Instant, Instant].into_iter().enumerate() {
                    let x = g.create_object_from_definition(&typ(t), A, L);
                    if mask & (1 << i) != 0 {
                        want.push(x)
                    }
                }
                struct Take(Vec<ObjectId>);
                impl DecisionMaker for Take {
                    fn decide_objects(
                        &mut self,
                        _: &GameState,
                        c: &SelectObjectsContext,
                    ) -> Vec<ObjectId> {
                        c.candidates
                            .iter()
                            .filter(|o| o.legal && self.0.contains(&o.id))
                            .map(|o| o.id)
                            .take(c.max.unwrap_or(2))
                            .collect()
                    }
                    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
                        !self.0.is_empty() && c.can_accept
                    }
                }
                announce(&mut g, s, 1, vec![]);
                let n = want.len();
                resolve_stack_entry_with(&mut g, &mut Take(want))
                    .unwrap()
                    .expect_complete();
                assert_eq!(g.players[0].hand.len(), n);
                assert_eq!(g.players[0].graveyard.len(), 4 - n)
            }
        }
        36961 | 36962 => {
            let s = put(&mut g, c);
            let w = g.create_object_from_definition(
                &body(1).card_types(vec![Planeswalker]).loyalty(4).build(),
                B,
                BF,
            );
            let d = named("kessig-cagebreakers", "Kessig Cagebreakers");
            let x = g.create_object_from_definition(&d, A, H);
            let k = g.object(x).unwrap().stable_id;
            attack(&mut g, &[(s, At::Player(B))]);
            g.push_to_stack(StackEntry::ability(
                s,
                A,
                vec![Effect::put_onto_battlefield(
                    Obj(x),
                    false,
                    ironsmith::PlayerFilter::You,
                )],
            ));
            struct Walker;
            impl DecisionMaker for Walker {
                fn decide_options(
                    &mut self,
                    g: &GameState,
                    c: &SelectOptionsContext,
                ) -> Vec<usize> {
                    if let Some(o) = c
                        .options
                        .iter()
                        .find(|o| o.legal && o.description.contains("Witness"))
                    {
                        return vec![o.index];
                    }
                    First.decide_options(g, c)
                }
            }
            resolve_stack_entry_with(&mut g, &mut Walker)
                .unwrap()
                .expect_complete();
            let y = g.find_object_by_stable_id(k).unwrap();
            assert!(g.is_tapped(y));
            let co = g.combat.as_ref().unwrap();
            let target = ironsmith::combat_state::get_attack_target(co, y).unwrap();
            if c.id == 36962 {
                assert_eq!(target, &At::Planeswalker(w))
            } else {
                assert!(pending(&mut g, y).entries.is_empty())
            }
        }
        36963 => {
            let x = arrive(&mut g, c);
            all(&mut g);
            assert_eq!(g.stack.last().unwrap().targets, vec![O(x)]);
            pop(&mut g);
            assert_eq!(g.players[0].hand.len(), 1)
        }
        36994 => {
            put(&mut g, c);
            let x = g.create_object_from_definition(&named("fallowsage", "Fallowsage"), B, ST);
            let k = g.object(x).unwrap().stable_id;
            g.push_to_stack(StackEntry::new(x, B));
            pop(&mut g);
            let t = g.find_object_by_stable_id(k).unwrap();
            assert!(g.is_tapped(t));
            assert!(pending(&mut g, t).entries.is_empty());
            effect(&mut g, t, B, Effect::untap(Obj(t)));
            effect(&mut g, t, B, Effect::tap(Obj(t)));
            assert_eq!(pending(&mut g, t).entries.len(), 1)
        }
        37038 => {
            let s = put(&mut g, c);
            stock(&mut g, A, 2);
            let x = g.create_object_from_definition(
                &body(1)
                    .subtypes(vec![Subtype::Kithkin, Subtype::Elf])
                    .build(),
                A,
                BF,
            );
            attack(&mut g, &[(x, At::Player(B))]);
            move_to(&mut g, x, GY);
            trigger(&mut g, s, vec![]);
            pop(&mut g);
            assert_eq!(g.players[0].hand.len(), 1)
        }
        37069 => {
            let s = put(&mut g, c);
            let x = unit(&mut g, B);
            let y = g.create_object_from_definition(&typ(Artifact), B, BF);
            g.remove_summoning_sickness(s);
            let a = activations(&g, s).remove(0);
            act(&mut g, A, a, &mut First).unwrap();
            assert!(g.stack[0].targets.is_empty());
            pop(&mut g);
            let z = unit(&mut g, A);
            change(&mut g, y, Modification::AddCardTypes(vec![Creature]));
            for i in [x, y, z] {
                hit(&mut g, s, i);
                assert_eq!(g.damage_on(i), u32::from(i != x))
            }
            hit(&mut g, s, x);
            assert_eq!(g.damage_on(x), 1);
            for p in [A, B] {
                effect(&mut g, s, A, Effect::deal_damage(2, Pl(p)));
                assert_eq!(g.player(p).unwrap().life, 19)
            }
        }
        37076 => {
            for n in [3, 4, 7] {
                let mut g = game();
                for _ in 0..n {
                    g.create_object_from_definition(&body(1).build(), A, H);
                }
                let s = put(&mut g, c);
                set(&mut g, s, if n == 3 { 9 } else { 1 });
                assert_eq!(g.object_has_ability(s, &StaticAbility::vigilance()), n >= 4);
                effect(&mut g, s, A, Effect::deal_damage(1, Pl(B)));
                let q = pending(&mut g, s);
                stack(&mut g, q, s, usize::from(n == 7), vec![]);
                if n == 7 {
                    pop(&mut g)
                }
                assert_eq!(g.players[0].life, if n == 7 { 27 } else { 20 })
            }
        }
        37078 => {
            let x = g.create_object_from_definition(&c.def, A, H);
            fund(&mut g, "b");
            cast(&mut g, x);
            pop(&mut g);
            assert_eq!(g.battlefield.len(), 1);
            all(&mut g);
            assert_eq!(g.stack.len(), 1);
            pop(&mut g);
            assert!(g.battlefield.is_empty());
            assert_eq!(g.players[0].graveyard.len(), 1)
        }
        37089 => {
            let s = put(&mut g, c);
            attack(&mut g, &[(s, At::Player(B))]);
            let q = phase(&mut g, Phase::Combat, Step::EndCombat);
            stack(&mut g, q, s, 1, vec![]);
            move_to(&mut g, s, GY);
            pop(&mut g);
            assert_eq!(tokens(&g).len(), 1);
            assert_eq!(g.calculated_power(tokens(&g)[0]), Some(0))
        }
        37095 => {
            for have in [false, true] {
                let mut g = game();
                if have {
                    g.create_object_from_definition(&named("plains", "Plains"), A, BF);
                }
                let x = g.create_object_from_definition(&c.def, A, H);
                let k = g.object(x).unwrap().stable_id;
                let f = unit(&mut g, A);
                effect(
                    &mut g,
                    f,
                    A,
                    Effect::put_onto_battlefield(Obj(x), false, ironsmith::PlayerFilter::You),
                );
                let y = g.find_object_by_stable_id(k).unwrap();
                assert_eq!(g.battlefield.contains(&y), have);
                assert_eq!(g.players[0].graveyard.len(), 1)
            }
        }
        37100 => {
            let s = put(&mut g, c);
            let x = unit(&mut g, A);
            let y = unit(&mut g, B);
            assert!(g.attach_object_to_target(s, AttachmentTarget::Object(x)));
            refresh(&mut g);
            assert_eq!(g.calculated_power(x), Some(3));
            announce(&mut g, s, 0, vec![O(y)]);
            pop(&mut g);
            assert_eq!(g.calculated_power(y), Some(3));
            assert_eq!(g.calculated_power(x), Some(2));
            assert_eq!(
                g.object(s).unwrap().attached_to,
                Some(AttachmentTarget::Object(y))
            )
        }
        _ => unreachable!(),
    }
}
fn late(c: &Case) {
    let mut g = game();
    match c.id {
        37114 => {
            let x = unit(&mut g, A);
            g.set_as_commander(x, A);
            let y = g.create_object_from_definition(&typ(Artifact), B, BF);
            let z = unit(&mut g, B);
            let s = g.create_object_from_definition(&c.def, A, H);
            fund(&mut g, "1rrg");
            cast_one(&mut g, s, Some(y));
            assert_eq!(
                g.stack.last().unwrap().chosen_modes.as_deref(),
                Some(&[0, 1][..])
            );
            move_to(&mut g, x, GY);
            pop(&mut g);
            assert!(!g.battlefield.contains(&y));
            assert_eq!(g.damage_on(z), 1)
        }
        37134 | 37135 => {
            let mut g = three();
            let s = put(&mut g, c);
            let land = c.id == 37134;
            let x = g.create_object_from_definition(
                &body(1)
                    .card_types(if land {
                        vec![Land, Artifact]
                    } else {
                        vec![Artifact]
                    })
                    .build(),
                B,
                GY,
            );
            announce(&mut g, s, 0, vec![O(x)]);
            pop(&mut g);
            assert_eq!(g.exile.len(), 1);
            assert_eq!(g.players[0].mana_pool.total(), u32::from(land));
            assert_eq!(g.players[0].life, if land { 20 } else { 22 });
            for p in [B, C] {
                assert_eq!(g.player(p).unwrap().life, if land { 20 } else { 18 })
            }
        }
        37148 => {
            let x = unit(&mut g, B);
            change(
                &mut g,
                x,
                Modification::AddAbility(StaticAbility::hexproof()),
            );
            g.create_object_from_definition(&named("pacifism", "Pacifism"), A, L);
            stock(&mut g, A, 1);
            let s = g.create_object_from_definition(&c.def, A, ST);
            g.object_mut(s).unwrap().x_value = Some(2);
            g.push_to_stack(StackEntry::new(s, A).with_x(2));
            pop(&mut g);
            all(&mut g);
            assert_eq!(g.stack.len(), 1);
            assert!(g.stack.last().unwrap().targets.is_empty());
            pop(&mut g);
            assert!(g.battlefield.iter().any(|&i|g.object(i).unwrap().attached_to==Some(AttachmentTarget::Object(x))))
        }
        37149 | 37151 => {
            let s = put(&mut g, c);
            let double = c.id == 37151;
            let x = if double {
                put(&mut g, c)
            } else {
                g.create_object_from_definition(
                    &body(2).subtypes(vec![Subtype::Knight]).build(),
                    A,
                    BF,
                )
            };
            refresh(&mut g);
            if double {
                assert_eq!(g.calculated_power(x), Some(3));
                assert_eq!(g.calculated_power(s), Some(3))
            }
            let wipe =
                g.create_object_from_definition(&named("wrath-of-god", "Wrath of God"), B, ST);
            g.push_to_stack(StackEntry::new(wipe, B));
            pop(&mut g);
            assert_eq!(g.battlefield.contains(&s), double);
            assert!(g.battlefield.contains(&x));
        }
        37154 => {
            let x = g.create_object_from_definition(&body(9).build(), A, BF);
            g.next_turn();
            g.next_turn();
            g.turn.phase = Phase::FirstMain;
            g.turn.step = None;
            g.turn.priority_player = Some(A);
            g.create_object_from_definition(&c.def, A, L);
            let d = named("let-the-galaxy-burn", "Let the Galaxy Burn");
            let y = g.create_object_from_definition(&d, A, H);
            fund(&mut g, "6r");
            cast_one(&mut g, y, None);
            assert_eq!(g.stack.len(), 2);
            pop(&mut g);
            assert_eq!(g.stack.len(), 2);
            let k = g
                .object(g.stack.last().unwrap().object_id)
                .unwrap()
                .stable_id;
            pop(&mut g);
            let z = g.find_object_by_stable_id(k).unwrap();
            assert!(g.battlefield.contains(&z));
            pop(&mut g);
            assert!(g.damage_on(x) >= 2);
            assert_eq!(g.damage_on(z), 0)
        }
        37207 => {
            let s = put(&mut g, c);
            change(
                &mut g,
                s,
                Modification::RemoveAbility(StaticAbility::flanking()),
            );
            let x = unit(&mut g, B);
            attack(&mut g, &[(s, At::Player(B))]);
            let q = block(&mut g, &[(x, s)]);
            assert!(!q.entries.iter().any(|e| e.source == s));
            fund(&mut g, "1w");
            let a = activations(&g, s).remove(0);
            act(&mut g, A, a, &mut First).unwrap();
            pop(&mut g);
            assert_eq!(g.calculated_power(x), Some(1));
            assert_eq!(g.calculated_toughness(x), Some(1))
        }
        37212 => {
            let s = put(&mut g, c);
            let x = unit(&mut g, B);
            effect(&mut g, s, A, Effect::regenerate(Obj(s), Until::EndOfTurn));
            let (mut e, _) = program(&g, s, usize::MAX);
            e.controller = B;
            g.push_to_stack(e);
            pop(&mut g);
            effect(&mut g, x, B, Effect::destroy(Obj(s)));
            assert!(!g.battlefield.contains(&s));
            assert_eq!(g.players[0].graveyard.len(), 1)
        }
        37214 | 37215 => {
            for pay in [false, true] {
                let mut g = game();
                let foe = c.id == 37214;
                let y = g.create_object_from_definition(
                    &body(1).subtypes(vec![Subtype::Knight]).build(),
                    B,
                    if foe { BF } else { H },
                );
                let s = arrive(&mut g, c);
                let t = if foe { y } else { s };
                trigger(&mut g, s, vec![O(t)]);
                if pay {
                    fund(&mut g, "u")
                }
                pop_as(&mut g, pay);
                assert_eq!(g.battlefield.contains(&t), pay);
                if foe {
                    assert!(g.battlefield.contains(&s))
                }
            }
        }
        37222 => {
            g.create_object_from_definition(&typ(Land), B, BF);
            let d = body(1)
                .card_types(vec![Land])
                .subtypes(vec![Subtype::Plains, Subtype::Island])
                .build();
            let x = g.create_object_from_definition(&d, A, L);
            let k = g.object(x).unwrap().stable_id;
            let s = arrive(&mut g, c);
            trigger(&mut g, s, vec![]);
            pop(&mut g);
            assert!(
                g.battlefield
                    .contains(&g.find_object_by_stable_id(k).unwrap())
            )
        }
        37235 => {
            let s = g.create_object_from_definition(&c.def, A, H);
            fund(&mut g, "4w");
            assert!(offer(&g, s).is_none());
            let x = unit(&mut g, A);
            cast(&mut g, s);
            assert_eq!(g.stack.last().unwrap().targets, vec![O(x)]);
            let k = g
                .object(g.stack.last().unwrap().object_id)
                .unwrap()
                .stable_id;
            pop(&mut g);
            let y = g.find_object_by_stable_id(k).unwrap();
            trigger(&mut g, y, vec![]);
            pop(&mut g);
            assert_eq!(tokens(&g).len(), 1);
            assert_eq!(
                g.object(y).unwrap().attached_to,
                Some(AttachmentTarget::Object(x))
            )
        }
        37282 | 37283 => {
            for n in [1, 4, 5] {
                let mut g = game();
                let d = body(1).subtypes(vec![Subtype::Spirit]).build();
                let x = g.create_object_from_definition(&d, A, GY);
                for _ in 1..n {
                    g.create_object_from_definition(&d, A, BF);
                }
                let s = put(&mut g, c);
                assert_eq!(g.calculated_power(s), Some(n));
                let y = move_to(&mut g, s, GY);
                let mut q = TriggerQueue::new();
                try_drain_pending_trigger_events(&mut g, &mut q).unwrap();
                assert_eq!(q.entries.len(), 1);
                struct Soul(ObjectId, ObjectId, bool);
                impl DecisionMaker for Soul {
                    fn decide_targets(&mut self, _: &GameState, c: &TargetsContext) -> Vec<Target> {
                        let ts = &c.requirements[0].legal_targets;
                        assert!(ts.contains(&O(self.0)));
                        assert_eq!(ts.contains(&O(self.1)), self.2);
                        vec![O(if self.2 { self.1 } else { self.0 })]
                    }
                }
                put_triggers_on_stack_with_dm(&mut g, &mut q, &mut Soul(x, y, n >= 5)).unwrap();
                assert_eq!(g.stack.len(), 1, "soulshift with {n} Spirits before death");
                pop(&mut g);
                assert_eq!(g.players[0].hand.len(), 1);
                assert_eq!(g.players[0].graveyard.contains(&y), n < 5)
            }
        }
        _ => unreachable!(),
    }
}
pub(super) fn run(c: &Case) {
    match c.id {
        36790 | 36793 | 36830 | 36904..=37100 => special(c),
        37114.. => late(c),
        _ => start(c),
    }
}
