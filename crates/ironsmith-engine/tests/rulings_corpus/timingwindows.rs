//! Combat deadlines, additional phases and next-turn boundaries.
use super::*;
use CounterType::PlusOnePlusOne as Plus;
use ironsmith::{
    AbilityKind,
    CardType::*,
    ChooseSpec, DecisionMaker, Effect, LegalAction, ManaCost, PlayerFilter, StackEntry, Step,
    Subtype, Target, TriggerQueue, compute_legal_actions,
    decisions::context::{BooleanContext, OrderContext, SelectObjectsContext, TargetsContext},
    game_loop::{
        put_triggers_on_stack_with_dm, resolve_stack_entry_with, try_drain_pending_trigger_events,
    },
    object::AttachmentTarget,
    triggers::Trigger,
};
#[derive(Default)]
struct Pay {
    no: bool,
    last: bool,
}
impl DecisionMaker for Pay {
    fn decide_boolean(&mut self, _: &GameState, b: &BooleanContext) -> bool {
        !self.no && b.can_accept
    }
    fn decide_objects(&mut self, _: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
        let mut v: Vec<_> = c
            .candidates
            .iter()
            .filter(|o| o.legal)
            .map(|o| o.id)
            .collect();
        if self.last {
            v.reverse();
        }
        v.truncate(if self.no { c.min } else { c.min.max(1) });
        v
    }
    fn decide_targets(&mut self, _: &GameState, c: &TargetsContext) -> Vec<Target> {
        c.requirements
            .iter()
            .flat_map(|r| r.legal_targets.iter().take(r.min_targets.max(1)).copied())
            .collect()
    }
    fn decide_order(&mut self, _: &GameState, c: &OrderContext) -> Vec<ObjectId> {
        let mut v: Vec<_> = c.items.iter().map(|o| o.0).collect();
        if self.last {
            v.reverse();
        }
        v
    }
}
fn resolve(g: &mut GameState, yes: bool) {
    resolve_stack_entry_with(
        g,
        &mut Pay {
            no: !yes,
            last: false,
        },
    )
    .unwrap()
    .expect_complete();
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
    if step == Step::Upkeep {
        g.mark_upkeep_began(p);
    }
    let mut q = TriggerQueue::new();
    ironsmith::generate_and_queue_step_triggers(g, &mut q);
    q
}
fn stack(g: &mut GameState, mut q: TriggerQueue) {
    put_triggers_on_stack_with_dm(g, &mut q, &mut Pay::default()).unwrap();
}
fn pending(g: &mut GameState, id: ObjectId) -> TriggerQueue {
    let mut q = TriggerQueue::new();
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    q.entries.retain(|e| e.source == id);
    q
}
fn named(route: &str, name: &str) -> CardDefinition {
    super::subject(&serde_json::json!({"route":route,"faces":[name]})).remove(0)
}
fn ability(g: &GameState, id: ObjectId, triggered: bool, last: bool) -> StackEntry {
    let mut programs = g
        .current_abilities(id)
        .unwrap()
        .into_iter()
        .filter_map(|a| match a.kind {
            AbilityKind::Triggered(t) if triggered => Some(t.effects),
            AbilityKind::Activated(a) if !triggered => Some(a.effects),
            _ => None,
        });
    let program = if last {
        programs.last()
    } else {
        programs.next()
    }
    .unwrap();
    StackEntry::ability(id, A, program)
}
fn change(g: &mut GameState, id: ObjectId, m: Modification) {
    let src = g.new_object_id();
    g.effect_store.continuous_effects.add_effect(
        ContinuousEffect::new(src, A, EffectTarget::Specific(id), m).until(Until::EndOfTurn),
    );
    g.refresh_continuous_state().unwrap();
}
use Zone::Battlefield as BF;
use ironsmith::{
    Supertype, TriggerEvent, TurnRunner, TurnRunnerState, Until,
    continuous::{ContinuousEffect, EffectTarget, Modification},
};
fn pop(g: &mut GameState, e: StackEntry) {
    g.push_to_stack(e);
    resolve(g, true);
}
fn cast(g: &mut GameState, d: &CardDefinition, ts: Vec<Target>) {
    let s = g.create_object_from_definition(d, A, Zone::Stack);
    pop(g, StackEntry::new(s, A).with_targets(ts));
}
fn body() -> CardDefinition {
    CardDefinitionBuilder::new(CardId::new(), "Observer")
        .card_types(vec![Creature])
        .power_toughness(PowerToughness::fixed(1, 2))
        .build()
}
fn collect(g: &mut GameState) -> TriggerQueue {
    g.turn_store.end_steps_started_this_turn += 1;
    part(g, g.turn.active_player, Step::End)
}
fn end(g: &mut GameState, n: usize) {
    let q = collect(g);
    assert_eq!(q.entries.len(), n, "end-step triggers");
    stack(g, q);
    assert_eq!(g.stack.len(), n);
}
fn next(g: &mut GameState) {
    ironsmith::turn::execute_cleanup_step(g);
    g.next_turn();
}
fn leave(g: &mut GameState, id: ObjectId, z: Zone) -> ObjectId {
    g.move_object_by_effect(id, z).unwrap()
}
use super::myriad::{act, fund};
use ironsmith::{
    AttackEventTarget, AttackTarget, AttackerInfo, ColorSet, CombatState,
    decision::SelectFirstDecisionMaker as First,
    events::{CreatureAttackedEvent, CreatureBlockedEvent, DamageEvent, DamageTarget, EventCause},
};
fn setup(c: &Case) -> (GameState, ObjectId) {
    let mut g = game();
    let id = g.create_object_from_definition(&c.def, A, BF);
    (g, id)
}
fn combat(g: &mut GameState, att: ObjectId, def: PlayerId) {
    g.turn.phase = Phase::Combat;
    g.turn.step = Some(Step::DeclareAttackers);
    g.mark_combat_phase_started();
    let mut t = CombatState::default();
    t.attackers.push(AttackerInfo {
        creature: att,
        target: AttackTarget::Player(def),
    });
    g.combat = Some(t);
    let ev = TriggerEvent::new_with_provenance(
        CreatureAttackedEvent::new(att, AttackEventTarget::Player(def)),
        Default::default(),
    );
    g.queue_trigger_event(ev.provenance(), ev);
}
fn block(g: &mut GameState, att: ObjectId, b: ObjectId) {
    g.turn.step = Some(Step::DeclareBlockers);
    let t = g.combat.as_mut().unwrap();
    t.blockers.insert(att, vec![b]);
    t.blocked_attackers.insert(att);
    t.block_declaration_complete = true;
    let ev =
        TriggerEvent::new_with_provenance(CreatureBlockedEvent::new(b, att), Default::default());
    g.queue_trigger_event(ev.provenance(), ev);
}
fn trigger(g: &mut GameState, s: ObjectId, n: usize) {
    let q = pending(g, s);
    assert_eq!(q.entries.len(), n, "initial trigger");
    stack(g, q);
    assert_eq!(g.stack.len(), n);
    for _ in 0..n {
        resolve(g, true);
    }
}
fn close(g: &mut GameState, n: usize) {
    g.turn.phase = Phase::Combat;
    g.turn.step = Some(Step::EndCombat);
    let mut q = TriggerQueue::new();
    ironsmith::generate_and_queue_step_triggers(g, &mut q);
    assert_eq!(q.entries.len(), n, "end of combat");
    stack(g, q);
    assert_eq!(g.stack.len(), n);
}
fn damage(g: &mut GameState, s: ObjectId, t: DamageTarget, n: u32) {
    g.turn.step = Some(Step::CombatDamage);
    let ev = TriggerEvent::new_with_provenance(
        DamageEvent::with_cause(s, t, n, true, EventCause::combat_damage(s)),
        Default::default(),
    );
    g.queue_trigger_event(ev.provenance(), ev);
}
fn gear(g: &mut GameState, v: ObjectId) -> ObjectId {
    let d = CardDefinitionBuilder::new(CardId::new(), "Blade")
        .card_types(vec![Artifact])
        .subtypes(vec![Subtype::Equipment])
        .build();
    let t = g.create_object_from_definition(&d, B, BF);
    assert!(g.attach_object_to_target(t, AttachmentTarget::Object(v)));
    t
}
fn delayed(c: &Case) {
    for response in [false, true] {
        let (mut g, id) = setup(c);
        let v = g.create_object_from_definition(&body(), B, BF);
        if c.id == 170 {
            change(&mut g, v, Modification::SetColors(ColorSet::GREEN));
        }
        let mut blade = None;
        if matches!(c.id, 13393 | 13394) {
            blade = Some(gear(&mut g, v));
        }
        let atk = matches!(c.id, 5375);
        let (att, b) = if atk { (id, v) } else { (v, id) };
        if !atk {
            g.turn.active_player = B;
        }
        combat(&mut g, att, if atk { B } else { A });
        block(&mut g, att, b);
        trigger(&mut g, id, 1);
        assert!(g.battlefield.contains(&id) && g.battlefield.contains(&v));
        g.turn.step = Some(Step::CombatDamage);
        assert_eq!(g.damage_on(v), 0);
        let mut late = None;
        match c.id {
            170 => change(&mut g, v, Modification::SetColors(ColorSet::BLUE)),
            3611 => change(
                &mut g,
                v,
                Modification::ModifyPowerToughness {
                    power: 4,
                    toughness: 0,
                },
            ),
            28117 => change(&mut g, v, Modification::SetColors(ColorSet::BLACK)),
            13393 if response => {
                leave(&mut g, v, Zone::Graveyard);
            }
            13394 => {
                if response {
                    leave(&mut g, id, Zone::Graveyard);
                }
            }
            803 | 5375 if response => {
                leave(&mut g, v, Zone::Graveyard);
            }
            68632 if response => g.set_current_controller(id, B).unwrap(),
            74058 if response => {
                let old = leave(&mut g, id, Zone::Exile);
                late = Some(leave(&mut g, old, BF));
            }
            56436 | 12120 | 67771 if response => {
                leave(&mut g, id, Zone::Graveyard);
            }
            _ => {}
        }
        if c.id == 75102 {
            assert_eq!(g.counter_count(id, CounterType::MinusOneMinusOne), 0);
        }
        close(&mut g, 1);
        if c.id == 13394 {
            let spare = creature(&mut g, "Spare", 2, 3);
            assert!(g.attach_object_to_target(blade.unwrap(), AttachmentTarget::Object(spare)));
            late = Some(gear(&mut g, v));
        }
        resolve(&mut g, true);
        match c.id {
            170 | 12120 | 28117 | 67771 => assert!(!g.battlefield.contains(&v)),
            3611 => assert!(!g.battlefield.contains(&id)),
            803 => assert_eq!(g.player(B).unwrap().hand.len(), usize::from(!response)),
            5375 => {
                assert!(!g.battlefield.contains(&v));
                assert_eq!(g.battlefield.len(), if response { 1 } else { 2 });
            }
            13393 => assert!(!g.battlefield.contains(&blade.unwrap())),
            13394 => {
                assert!(g.battlefield.contains(&blade.unwrap()));
                assert!(!g.battlefield.contains(&late.unwrap()));
            }
            56436 => assert_eq!(g.damage_on(v), 1),
            68630 | 68632 => {
                assert_eq!(g.battlefield.contains(&id), c.id == 68632 && response);
                assert_eq!(
                    g.player(A).unwrap().life,
                    15,
                    "control change={response}, B life={}",
                    g.player(B).unwrap().life
                );
            }
            74058 => {
                assert_eq!(g.player(A).unwrap().hand.len(), usize::from(!response));
                if let Some(x) = late {
                    assert!(g.battlefield.contains(&x));
                }
            }
            75102 => assert_eq!(g.counter_count(id, CounterType::MinusOneMinusOne), 1),
            _ => unreachable!(),
        }
    }
}
fn declare(g: &mut GameState, a: ObjectId, b: Option<ObjectId>) -> TriggerQueue {
    g.turn.phase = Phase::Combat;
    g.turn.step = Some(Step::DeclareAttackers);
    g.mark_combat_phase_started();
    g.remove_summoning_sickness(a);
    let mut q = TriggerQueue::new();
    let mut state = CombatState::default();
    ironsmith::apply_attacker_declarations(
        g,
        &mut state,
        &mut q,
        &[ironsmith::AttackerDeclaration {
            creature: a,
            target: AttackTarget::Player(B),
        }],
    )
    .unwrap();
    g.combat = Some(state.clone());
    if let Some(x) = b {
        g.turn.step = Some(Step::DeclareBlockers);
        ironsmith::apply_blocker_declarations(
            g,
            &mut state,
            &mut q,
            &[ironsmith::decision::BlockerDeclaration {
                blocker: x,
                blocking: a,
            }],
            B,
        )
        .unwrap();
        g.combat = Some(state);
    }
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    q
}
fn current(c: &Case) {
    for gone in [false, true] {
        let (mut g, id) = setup(c);
        let b = g.create_object_from_definition(&body(), B, BF);
        let mut a = id;
        if c.id == 30321 {
            a = creature(&mut g, "Attacker", 2, 2);
        }
        if c.id == 26092 {
            leave(&mut g, id, Zone::Graveyard);
            a = creature(&mut g, "Attacker", 2, 2);
        }
        if matches!(c.id, 26092 | 37088) {
            let _ = declare(&mut g, a, Some(b));
        } else {
            combat(&mut g, a, B);
            let _ = pending(&mut g, id);
            block(&mut g, a, b);
            let _ = pending(&mut g, id);
        }
        if c.id == 26092 {
            cast(&mut g, &c.def, vec![Target::Object(a)]);
        }
        if gone {
            if c.id == 37084 {
                let maze = g.create_object_from_definition(
                    &named("labyrinth-of-skophos", "Labyrinth of Skophos"),
                    A,
                    BF,
                );
                let e = ability(&g, maze, false, true).with_targets(vec![Target::Object(a)]);
                pop(&mut g, e);
            } else {
                leave(&mut g, a, Zone::Graveyard);
            }
        }
        let yes = !gone || matches!(c.id, 30321 | 37084 | 26092);
        close(&mut g, usize::from(yes));
        if yes {
            resolve(&mut g, true);
        }
        match c.id {
            35516 => assert_eq!(g.is_tapped(b), yes),
            37088 => assert_eq!(g.battlefield.len(), if yes { 3 } else { 1 }),
            30321 | 26092 => assert!(!g.battlefield.contains(&b)),
            37084 => assert_eq!(g.battlefield.contains(&b), gone),
            _ => unreachable!(),
        }
    }
}
fn during(c: &Case) {
    for step in [None, Some(Step::DeclareBlockers), Some(Step::EndCombat)] {
        let (mut g, id) = setup(c);
        if let Some(st) = step {
            g.turn.phase = Phase::Combat;
            g.turn.step = Some(st);
            g.combat = Some(CombatState::default());
        }
        let gy = leave(&mut g, id, Zone::Graveyard);
        let mut q = TriggerQueue::new();
        try_drain_pending_trigger_events(&mut g, &mut q).unwrap();
        q.entries.retain(|e| e.source == id || e.source == gy);
        assert_eq!(q.entries.len(), usize::from(step.is_some()));
        if c.id == 43392 && step.is_some() {
            stack(&mut g, q);
            resolve(&mut g, true);
            assert_eq!(g.battlefield.len(), 4);
        }
    }
}
fn legality(c: &Case) {
    for step in [Step::DeclareBlockers, Step::CombatDamage, Step::EndCombat] {
        let (mut g, id) = setup(c);
        g.remove_summoning_sickness(id);
        fund(&mut g, "r");
        let other = creature(&mut g, "Other", 1, 2);
        let _b = g.create_object_from_definition(&body(), B, BF);
        for involved in [false, true] {
            let mut h = g.clone();
            combat(&mut h, if involved && c.id == 2209 { id } else { other }, B);
            h.turn.step = Some(step);
            let _ = pending(&mut h, id);
            let offered = compute_legal_actions(&h, A)
                .unwrap()
                .iter()
                .any(|a| matches!(a,LegalAction::ActivateAbility{source,..} if *source==id));
            assert_eq!(
                offered,
                if c.id == 2209 {
                    involved
                } else {
                    step == Step::EndCombat
                }
            );
        }
    }
}
fn advance(g: &mut GameState, from: TurnRunnerState, to: TurnRunnerState) {
    let mut runner = TurnRunner::from_state_for_sync(from);
    let mut q = TriggerQueue::new();
    runner.advance(g, &mut q).unwrap();
    assert_eq!(runner.state().sync_name(), to.sync_name());
}
fn charge(c: &Case) {
    use TurnRunnerState::*;
    let (mut g, id) = setup(c);
    let s = if matches!(c.id, 23762 | 30859 | 80819) {
        let mut d = body();
        d.card.supertypes = vec![Supertype::Legendary];
        g.create_object_from_definition(&d, A, BF)
    } else {
        id
    };
    if c.id == 30859 {
        assert!(g.attach_object_to_target(id, AttachmentTarget::Object(s)));
    }
    if c.id == 1388 {
        g.add_counters(s, Plus, 1).unwrap();
    }
    if c.id == 23080 {
        for kind in [Land, Artifact, Creature, Instant] {
            let mut d = body();
            d.card.card_types = vec![kind];
            g.create_object_from_definition(&d, A, Zone::Graveyard);
        }
    }
    if c.id == 68592 {
        g.add_counters(s, Plus, 7).unwrap();
    }
    if c.id == 30514 {
        fund(&mut g, "5rr");
    }
    let declared = if c.id == 36004 {
        Some(declare(&mut g, s, None))
    } else {
        g.tap(s);
        combat(&mut g, s, B);
        None
    };
    if c.id == 80819 {
        leave(&mut g, s, Zone::Graveyard);
    }
    if c.id == 68592 {
        damage(&mut g, s, DamageTarget::Player(B), 9);
    }
    if c.id == 44423 {
        let e = ability(&g, id, false, false);
        pop(&mut g, e);
    } else {
        let q = declared.unwrap_or_else(|| pending(&mut g, id));
        assert!(!q.entries.is_empty());
        stack(&mut g, q);
        while !g.stack.is_empty() {
            resolve(&mut g, true);
        }
    }
    assert_eq!(g.turn_store.additional_phases, vec![Phase::Combat]);
    g.turn.step = Some(Step::EndCombat);
    advance(&mut g, EndCombatPriority, BeginCombat);
    g.turn.phase = Phase::Combat;
    g.turn.step = Some(Step::EndCombat);
    g.mark_combat_phase_started();
    advance(&mut g, EndCombatPriority, NextMain);
}
fn direct(c: &Case) {
    use TurnRunnerState::*;
    let mut g = game();
    if c.id == 25383 {
        g.turn.phase = Phase::NextMain;
        g.mark_main_phase_started();
        cast(&mut g, &c.def, vec![]);
        assert_eq!(
            g.turn_store.additional_phases,
            vec![Phase::Combat, Phase::Combat]
        );
        advance(&mut g, NextMainPriority, BeginCombat);
    } else {
        let enemy = c.id == 65157;
        if enemy {
            g.turn.active_player = B;
        }
        let v = g.create_object_from_definition(&body(), if enemy { B } else { A }, BF);
        combat(&mut g, v, if enemy { A } else { B });
        if c.id == 53411 {
            cast(&mut g, c.faces.last().unwrap(), vec![]);
            use ironsmith::static_abilities::StaticAbilityId;
            assert!(g.current_has_static_ability_id(v, StaticAbilityId::FirstStrike));
            assert!(g.current_has_static_ability_id(v, StaticAbilityId::Vigilance));
            assert!(g.turn_store.additional_phases.is_empty());
            advance(&mut g, EndCombatPriority, NextMain);
            return;
        }
        if c.id == 28591 {
            let s = g.create_object_from_definition(&c.def, A, Zone::Stack);
            pop(
                &mut g,
                StackEntry::new(s, A).with_chosen_modes(Some(vec![0])),
            );
        } else {
            cast(&mut g, &c.def, vec![]);
        }
        assert_eq!(g.turn_store.additional_phases, vec![Phase::Combat]);
    }
    g.turn.phase = Phase::Combat;
    g.turn.step = Some(Step::EndCombat);
    advance(&mut g, EndCombatPriority, BeginCombat);
    g.turn.phase = Phase::Combat;
    g.turn.step = Some(Step::EndCombat);
    advance(
        &mut g,
        EndCombatPriority,
        if c.id == 25383 { EndStep } else { NextMain },
    );
}
fn split(c: &Case) {
    use TurnRunnerState::*;
    let (mut g, id) = setup(c);
    let witness = CardDefinitionBuilder::new(CardId::new(), "Clock")
        .card_types(vec![Artifact])
        .with_trigger(
            Trigger::beginning_of_upkeep(PlayerFilter::You),
            vec![Effect::gain_life(1)],
        )
        .build();
    g.create_object_from_definition(&witness, A, BF);
    combat(&mut g, id, B);
    damage(&mut g, id, DamageTarget::Player(B), 2);
    trigger(&mut g, id, 1);
    assert_eq!(g.turn.step, Some(Step::CombatDamage));
    close(&mut g, 0);
    if c.id == 46181 {
        let d = named("great-train-heist", "Great Train Heist");
        let s = g.create_object_from_definition(&d, A, Zone::Stack);
        pop(
            &mut g,
            StackEntry::new(s, A).with_chosen_modes(Some(vec![0])),
        );
        advance(&mut g, EndCombatPriority, BeginCombat);
        g.turn.phase = Phase::Combat;
        g.turn.step = Some(Step::EndCombat);
        g.mark_combat_phase_started();
    }
    advance(&mut g, EndCombatPriority, Upkeep);
    let mut runner = TurnRunner::from_state_for_sync(Upkeep);
    for i in 1..=2 {
        let mut q = TriggerQueue::new();
        runner.advance(&mut g, &mut q).unwrap();
        assert_eq!(g.turn.phase, Phase::Beginning);
        assert_eq!(g.turn.step, Some(Step::Upkeep));
        assert_eq!(q.entries.len(), 1);
        stack(&mut g, q);
        resolve(&mut g, true);
        assert_eq!(g.player(A).unwrap().life, 20 + i);
        runner.advance(&mut g, &mut TriggerQueue::new()).unwrap();
        assert_eq!(
            runner.state().sync_name(),
            (if i == 1 { Upkeep } else { NextMain }).sync_name()
        );
    }
    assert_eq!(g.turn.turn_number, 2);
}
fn beginning(c: &Case) {
    let mut g = game();
    let id = g.create_object_from_definition(&c.def, A, BF);
    if c.id == 58009 {
        assert!(g.attach_object_to_target(id, AttachmentTarget::Player(A)));
    }
    let t = creature(&mut g, "Large", 5, 6);
    g.tap(t);
    cast(
        &mut g,
        &named("mass-diminish", "Mass Diminish"),
        vec![Target::Player(A)],
    );
    assert_eq!(g.current_power(t), Some(1));
    g.turn.phase = Phase::NextMain;
    g.turn.step = None;
    g.mark_main_phase_started();
    let e = ability(&g, id, true, false);
    pop(&mut g, e);
    advance(
        &mut g,
        TurnRunnerState::NextMainPriority,
        TurnRunnerState::Untap,
    );
    let mut runner = TurnRunner::from_state_for_sync(TurnRunnerState::Untap);
    let mut q = TriggerQueue::new();
    for _ in 0..6 {
        runner.advance(&mut g, &mut q).unwrap();
        if matches!(runner.state(), TurnRunnerState::UpkeepPriority) {
            break;
        }
    }
    assert!(matches!(runner.state(), TurnRunnerState::UpkeepPriority));
    assert!(!g.is_tapped(t));
    assert_eq!(g.turn.turn_number, 2);
    assert_eq!(g.current_power(t), Some(1));
    next(&mut g);
    assert_eq!(g.current_power(t), Some(1));
    next(&mut g);
    assert_eq!(g.current_power(t), Some(5));
}
fn whelp(c: &Case) {
    for n in [3, 4, 5] {
        let (mut g, id) = setup(c);
        let late = matches!(c.id, 18159 | 18161);
        let power = g.current_power(id).unwrap();
        for i in 0..n {
            if i == 3 && late {
                end(&mut g, 0);
            }
            fund(&mut g, "r");
            let a = compute_legal_actions(&g, A)
                .unwrap()
                .into_iter()
                .find(|a| matches!(a,LegalAction::ActivateAbility{source,..}if *source==id))
                .unwrap();
            act(&mut g, A, a, &mut Pay::default()).unwrap();
            resolve(&mut g, true);
            g.turn.priority_player = Some(A);
            assert_eq!(g.current_power(id), Some(power + i + 1));
        }
        if late && n > 3 {
            next(&mut g);
            assert!(g.battlefield.contains(&id));
        }
        end(&mut g, (n - 3) as usize);
        while !g.stack.is_empty() {
            resolve(&mut g, true);
        }
        assert_eq!(g.battlefield.contains(&id), n == 3);
    }
}
fn tokens(c: &Case) {
    let (mut g, id) = setup(c);
    let mut s = id;
    if matches!(c.id, 34301 | 19857 | 19859) {
        s = creature(&mut g, "Host", 2, 3);
        assert!(g.attach_object_to_target(id, AttachmentTarget::Object(s)));
    }
    if matches!(c.id, 19857 | 19859) {
        if c.id != 19859 {
            end(&mut g, 0);
        }
        let e = ability(&g, s, false, false);
        pop(&mut g, e);
        if c.id == 19859 {
            leave(&mut g, s, Zone::Graveyard);
            leave(&mut g, id, Zone::Graveyard);
        } else {
            next(&mut g);
        }
        assert_eq!(g.battlefield.len(), if c.id == 19859 { 2 } else { 4 });
        end(&mut g, 1);
        resolve(&mut g, true);
        assert_eq!(g.battlefield.len(), if c.id == 19859 { 0 } else { 2 });
    } else {
        if c.id == 26108 {
            g.create_object_from_definition(&named("doubling-season", "Doubling Season"), A, BF);
        }
        let before = g.battlefield.len();
        combat(&mut g, s, B);
        trigger(&mut g, s, 1);
        let n = if c.id == 26108 { 2 } else { 1 };
        assert_eq!(g.battlefield.len(), before + n);
        let made = g
            .battlefield
            .iter()
            .skip(before)
            .copied()
            .collect::<Vec<_>>();
        if c.id != 26108 {
            leave(&mut g, s, Zone::Graveyard);
            if s != id {
                leave(&mut g, id, Zone::Graveyard);
            }
        }
        close(&mut g, 1);
        resolve(&mut g, true);
        assert!(made.iter().all(|t| !g.battlefield.contains(t)));
    }
}
fn duration(c: &Case) {
    const C: PlayerId = PlayerId(2);
    let mut g = GameState::new(vec!["A".into(), "B".into(), "C".into()], 20);
    g.turn.phase = Phase::FirstMain;
    g.turn.active_player = A;
    g.turn.priority_player = Some(A);
    g.turn.turn_number = 2;
    let mut d = body();
    d.card.power_toughness = Some(PowerToughness::fixed(7, 7));
    let v = g.create_object_from_definition(&d, B, BF);
    let mut probe = body();
    probe.card.card_types = vec![Instant];
    probe.card.mana_cost = Some(ManaCost::new());
    let spell = g.create_object_from_definition(&probe, B, Zone::Hand);
    d.card.mana_cost = Some(ManaCost::new());
    let creature_spell = g.create_object_from_definition(&d, B, Zone::Hand);
    let mut party = vec![];
    let id = if matches!(c.id, 41147 | 59375) {
        cast(
            &mut g,
            &c.def,
            if c.id == 41147 {
                vec![Target::Player(B)]
            } else {
                vec![]
            },
        );
        None
    } else {
        let s = g.create_object_from_definition(&c.def, A, BF);
        if matches!(c.id, 39100 | 39104) {
            for sub in [
                Subtype::Cleric,
                Subtype::Warrior,
                Subtype::Rogue,
                Subtype::Wizard,
            ] {
                let mut d = body();
                d.card.subtypes = vec![sub];
                party.push(g.create_object_from_definition(&d, A, BF));
            }
        }
        if matches!(c.id, 31430 | 31432 | 31434) {
            combat(&mut g, s, B);
            damage(&mut g, s, DamageTarget::Player(B), 1);
            let _ = pending(&mut g, s);
        }
        let mut e = if matches!(c.id, 20064 | 20068) {
            let p = g
                .current_abilities(s)
                .unwrap()
                .into_iter()
                .filter_map(|a| match a.kind {
                    AbilityKind::Triggered(t) => Some(t.effects),
                    _ => None,
                })
                .nth(1)
                .unwrap();
            StackEntry::ability(s, A, p)
        } else {
            ability(
                &g,
                s,
                matches!(c.id, 39100 | 39104),
                matches!(c.id, 65685 | 65686),
            )
        };
        if !matches!(c.id, 20064 | 20068) {
            e = e.with_targets(vec![
                if matches!(c.id, 31430 | 31432 | 31434 | 65685 | 65686) {
                    Target::Player(B)
                } else {
                    Target::Object(v)
                },
            ]);
        }
        if matches!(c.id, 31430 | 31432 | 31434) {
            leave(&mut g, s, Zone::Graveyard);
            g.combat = None;
        }
        pop(&mut g, e);
        Some(s)
    };
    let observe = |g: &GameState, on: bool| {
        let mut h = g.clone();
        h.turn.phase = Phase::FirstMain;
        h.turn.step = None;
        h.turn.priority_player = Some(B);
        h.refresh_continuous_state().unwrap();
        h.update_cant_effects();
        match c.id {
            18024 => {
                let other = h.create_object_from_definition(&body(), C, BF);
                pop(
                    &mut h,
                    StackEntry::ability(
                        other,
                        C,
                        vec![Effect::deal_damage(2, ChooseSpec::SpecificObject(v))],
                    ),
                );
                assert_eq!(h.damage_on(v), if on { 0 } else { 2 });
            }
            20064 | 20068 | 31430 | 31432 | 31434 | 59375 => {
                let card = if c.id == 59375 { creature_spell } else { spell };
                if c.id == 59375 {
                    h.turn.active_player = B;
                }
                let can = compute_legal_actions(&h, B)
                    .unwrap()
                    .iter()
                    .any(|a| matches!(a,LegalAction::CastSpell{spell_id,..}if *spell_id==card));
                assert_eq!(
                    can, !on,
                    "active {:?}, turn {}, restriction active {on}",
                    g.turn.active_player, g.turn.turn_number
                );
            }
            39100 | 39104 => {
                h.turn.active_player = B;
                h.remove_summoning_sickness(v);
                h.turn.phase = Phase::Combat;
                h.turn.step = Some(Step::DeclareAttackers);
                assert_eq!(ironsmith::can_attack(h.object(v).unwrap(), &h), !on);
            }
            41147 | 43816 | 43820 => {
                let debuff = match c.id {
                    41147 => 1,
                    43816 => 2,
                    _ => 5,
                };
                assert_eq!(h.current_power(v), Some(if on { debuff } else { 7 }));
            }
            65685 | 65686 => {
                assert!(h.is_phased_out(v));
                assert_eq!(
                    h.can_phase_in(v),
                    !on,
                    "active {:?}, turn {}, restriction active {on}",
                    g.turn.active_player,
                    g.turn.turn_number
                );
            }
            _ => unreachable!(),
        }
    };
    observe(&g, true);
    if c.id == 31430 {
        let s = g.create_object_from_definition(&d, A, BF);
        pop(
            &mut g,
            StackEntry::ability(
                s,
                A,
                vec![Effect::skip_turn_player(PlayerFilter::Specific(A))],
            ),
        );
    }
    next(&mut g);
    assert_eq!(g.turn.active_player, B);
    let gone = matches!(
        c.id,
        18024 | 20064 | 31434 | 39100 | 41147 | 43816 | 43820 | 59375 | 65685
    );
    if gone {
        g.concede_game(A).unwrap();
    } else if matches!(c.id, 20068 | 39104) {
        leave(&mut g, id.unwrap(), Zone::Exile);
        for x in party {
            leave(&mut g, x, Zone::Exile);
        }
    }
    observe(&g, true);
    if c.id == 65686 {
        ironsmith::turn::execute_untap_step(&mut g);
        assert!(g.is_phased_out(v));
    }
    next(&mut g);
    assert_eq!(g.turn.active_player, C);
    observe(&g, true);
    next(&mut g);
    if c.id == 31430 {
        assert_eq!(g.turn.active_player, B);
        observe(&g, true);
        next(&mut g);
        next(&mut g);
    }
    if c.id == 65686 {
        observe(&g, true);
        next(&mut g);
        ironsmith::turn::execute_untap_step(&mut g);
        assert!(!g.is_phased_out(v));
    } else {
        if c.id == 31432 {
            part(&mut g, A, Step::Upkeep);
        }
        observe(&g, false);
    }
}
fn upkeep(c: &Case) {
    for n in 0..3 {
        let (mut g, id) = setup(c);
        match c.id {
            21039 => {
                for _ in 0..n {
                    let s = g.create_object_from_definition(&body(), A, Zone::Hand);
                    leave(&mut g, s, BF);
                }
                let other = g.create_object_from_definition(&body(), B, Zone::Hand);
                leave(&mut g, other, BF);
                g.create_object_from_definition(&body(), A, Zone::Library);
                // Dispatch the entry events on the turn they happened.
                assert!(pending(&mut g, id).entries.is_empty());
                next(&mut g);
                let q = part(&mut g, B, Step::Upkeep);
                assert_eq!(q.entries.len(), usize::from(n > 0));
                if n > 0 {
                    stack(&mut g, q);
                    resolve(&mut g, true);
                    assert_eq!(g.player(A).unwrap().hand.len(), 1);
                }
                next(&mut g);
                assert!(g.turn_store.entered_battlefield_last_turn.is_empty());
                let q = part(&mut g, A, Step::Upkeep);
                assert!(
                    q.entries.iter().all(|t| t.source != id),
                    "unexpected Ephara trigger after empty turn, n={n}"
                );
            }
            29619 => {
                let t = creature(&mut g, "Target", 5, 6);
                let q = part(&mut g, A, Step::Upkeep);
                stack(&mut g, q);
                resolve(&mut g, true);
                assert_eq!(g.current_power(id), Some(5));
                leave(&mut g, t, Zone::Graveyard);
                g.finish_upkeep_duration_tracking();
                next(&mut g);
                part(&mut g, B, Step::Upkeep);
                g.finish_upkeep_duration_tracking();
                next(&mut g);
                let q = part(&mut g, A, Step::Upkeep);
                stack(&mut g, q);
                assert!(g.stack.is_empty());
                assert_eq!(g.current_power(id), Some(5));
                g.finish_upkeep_duration_tracking();
                assert_eq!(g.current_power(id), Some(3));
                break;
            }
            58205 | 66242 => {
                g.turn.turn_number += 1;
                let q = part(&mut g, A, Step::Upkeep);
                let size = if c.id == 58205 { 1 } else { 2 };
                assert_eq!(q.entries.len(), size);
                let mut h = g.clone();
                let mut r = q.clone();
                let mut first = q;
                ironsmith::game_loop::put_triggers_on_stack_with_dm(
                    &mut g,
                    &mut first,
                    &mut Pay::default(),
                )
                .unwrap();
                ironsmith::game_loop::put_triggers_on_stack_with_dm(
                    &mut h,
                    &mut r,
                    &mut Pay {
                        last: true,
                        no: false,
                    },
                )
                .unwrap();
                assert_eq!(g.stack.len(), size);
                assert_eq!(h.stack.len(), size);
                if size == 2 {
                    assert_ne!(g.stack[0].trigger_identity, h.stack[0].trigger_identity);
                    assert_eq!(g.stack[0].trigger_identity, h.stack[1].trigger_identity);
                }
                if c.id == 58205 {
                    assert!(part(&mut h, B, Step::Upkeep).entries.is_empty());
                }
                break;
            }
            _ => unreachable!(),
        }
    }
}
fn temporary(c: &Case) {
    let (mut g, id) = setup(c);
    let t = g.create_object_from_definition(&body(), B, BF);
    match c.id {
        52287 => {
            g.tap(t);
            leave(&mut g, id, Zone::Graveyard);
            cast(&mut g, &c.def, vec![Target::Object(t)]);
            end(&mut g, 0);
            assert_eq!(g.current_controller(t).unwrap(), A);
            assert!(!g.is_tapped(t));
            ironsmith::turn::execute_cleanup_step(&mut g);
            assert_eq!(g.current_controller(t).unwrap(), B);
            if c.id == 52287 {
                let mut q = TriggerQueue::new();
                try_drain_pending_trigger_events(&mut g, &mut q).unwrap();
                assert_eq!(q.entries.len(), 1);
                stack(&mut g, q);
                resolve(&mut g, true);
                assert!(g.is_tapped(t));
            }
        }
        75476 => {
            change(&mut g, t, Modification::ChangeController(A));
            assert!(g.attach_object_to_target(id, AttachmentTarget::Object(t)));
            let a = compute_legal_actions(&g, A)
                .unwrap()
                .into_iter()
                .find(|a| matches!(a,LegalAction::ActivateAbility{source,..} if *source==id))
                .unwrap();
            act(&mut g, A, a, &mut Pay::default()).unwrap();
            resolve(&mut g, true);
            assert!(!g.battlefield.contains(&id));
            end(&mut g, 1);
            resolve(&mut g, true);
            assert!(!g.battlefield.contains(&t));
        }
        29892 => {
            assert_eq!(g.current_toughness(id), Some(4));
            g.mark_damage(id, 3);
            end(&mut g, 0);
            ironsmith::rules::state_based::apply_state_based_actions_with(&mut g, &mut First)
                .unwrap();
            next(&mut g);
            assert_eq!(g.damage_on(id), 0);
            assert_eq!(g.current_toughness(id), Some(2));
            assert!(g.battlefield.contains(&id));
        }
        5282 => {
            g.add_counters(id, Plus, 1).unwrap();
            g.mark_damage(id, 2);
            fund(&mut g, "1");
            let a = compute_legal_actions(&g, A)
                .unwrap()
                .into_iter()
                .find(|a| matches!(a,LegalAction::ActivateAbility{source,..} if *source==id))
                .unwrap();
            act(&mut g, A, a, &mut Pay::default()).unwrap();
            ironsmith::rules::state_based::apply_state_based_actions_with(&mut g, &mut First)
                .unwrap();
            assert!(!g.battlefield.contains(&id));
        }
        53539 => {
            let v = creature(&mut g, "Bearer", 2, 3);
            let key = g.object(v).unwrap().stable_id;
            assert!(g.attach_object_to_target(id, AttachmentTarget::Object(v)));
            leave(&mut g, v, Zone::Graveyard);
            trigger(&mut g, id, 1);
            leave(&mut g, id, Zone::Exile);
            end(&mut g, 1);
            resolve(&mut g, true);
            assert!(
                g.battlefield
                    .contains(&g.find_object_by_stable_id(key).unwrap())
            );
        }
        71957 => {
            gear(&mut g, id);
            let e = ability(&g, id, true, false);
            pop(&mut g, e);
            assert_eq!(g.battlefield.len(), 4);
            leave(&mut g, id, Zone::Exile);
            end(&mut g, 1);
            resolve(&mut g, true);
            assert_eq!(g.battlefield.len(), 2);
        }
        49364 => {
            let d = named("jace-beleren", "Jace Beleren");
            g.create_object_from_definition(&d, A, Zone::Hand);
            let e = ability(&g, id, false, false);
            pop(&mut g, e);
            assert_eq!(g.battlefield.len(), 3);
            leave(&mut g, id, Zone::Exile);
            end(&mut g, 1);
            resolve(&mut g, true);
            assert_eq!(g.battlefield.len(), 1);
            assert_eq!(g.player(A).unwrap().graveyard.len(), 1);
        }
        _ => unreachable!(),
    }
}
fn late(c: &Case) {
    let mut g = game();
    if c.id != 27723 {
        end(&mut g, 0);
    }
    match c.id {
        931 | 69609 => {
            let ours = c.id == 931;
            let v = g.create_object_from_definition(
                &body(),
                if ours { A } else { B },
                if ours { Zone::Library } else { Zone::Hand },
            );
            let key = g.object(v).unwrap().stable_id;
            cast(
                &mut g,
                &c.def,
                if ours {
                    vec![]
                } else {
                    vec![Target::Player(B)]
                },
            );
            let moved = g.find_object_by_stable_id(key).unwrap();
            assert!(g.battlefield.contains(&moved));
            next(&mut g);
            assert!(g.battlefield.contains(&moved));
            if ours {
                end(&mut g, 0);
                next(&mut g);
            }
            end(&mut g, 1);
            resolve(&mut g, true);
            assert_eq!(
                g.object(g.find_object_by_stable_id(key).unwrap())
                    .unwrap()
                    .zone,
                if ours { Zone::Hand } else { Zone::Graveyard }
            );
        }
        27723 => {
            let s = g.create_object_from_definition(&c.def, A, BF);
            let a = creature(&mut g, "Attacker", 1, 1);
            combat(&mut g, a, B);
            close(&mut g, 0);
            let e = ability(&g, s, false, false).with_targets(vec![Target::Object(a)]);
            pop(&mut g, e);
            g.combat = None;
            next(&mut g);
            assert!(g.battlefield.contains(&s) && g.battlefield.contains(&a));
            g.turn.phase = Phase::Combat;
            g.combat = Some(CombatState::default());
            close(&mut g, 1);
            resolve(&mut g, true);
            assert!(g.battlefield.is_empty());
        }
        _ => unreachable!(),
    }
}
fn boundary(c: &Case) {
    let mut g = game();
    let v = g.create_object_from_definition(&body(), B, BF);
    let key = g.object(v).unwrap().stable_id;
    g.turn.active_player = B;
    combat(&mut g, v, A);
    g.turn.step = Some(Step::EndCombat);
    match c.id {
        44251 | 44252 | 44855 => {
            if c.id == 44855 {
                cast(&mut g, &c.def, vec![Target::Object(v)]);
                assert_eq!(g.battlefield.len(), 1);
            } else {
                let s = g.create_object_from_definition(&c.def, A, BF);
                let e = ability(&g, s, false, true).with_targets(vec![Target::Object(v)]);
                pop(&mut g, e);
                leave(&mut g, s, Zone::Graveyard);
            }
            assert!(g.exile.contains(&g.find_object_by_stable_id(key).unwrap()));
            g.combat = None;
            end(&mut g, 1);
            resolve(&mut g, true);
            if c.id == 44855 {
                assert!(g.battlefield.is_empty());
            } else {
                let now = g.find_object_by_stable_id(key).unwrap();
                assert!(g.battlefield.contains(&now));
                assert!(g.is_tapped(now));
                assert_eq!(g.current_controller(now).unwrap(), B);
            }
        }
        41706 | 41708 => {
            let s = g.create_object_from_definition(&named("heat-stroke", "Heat Stroke"), A, BF);
            let b = creature(&mut g, "Blocker", 2, 2);
            block(&mut g, v, b);
            let mut control = g.clone();
            close(&mut control, 1);
            resolve(&mut control, true);
            assert!(!control.battlefield.contains(&v));
            g.push_to_stack(StackEntry::ability(s, B, vec![Effect::gain_life(5)]));
            cast(&mut g, &c.def, vec![]);
            assert!(g.stack.is_empty());
            assert!(g.turn_store.end_combat_phase_procedure_pending);
            let mut runner =
                TurnRunner::from_state_for_sync(TurnRunnerState::DeclareBlockersPriority);
            let mut q = TriggerQueue::new();
            for _ in 0..4 {
                runner.advance(&mut g, &mut q).unwrap();
                if matches!(runner.state(), TurnRunnerState::NextMain) {
                    break;
                }
            }
            assert!(matches!(runner.state(), TurnRunnerState::NextMain));
            assert!(q.entries.is_empty());
            assert!(g.battlefield.contains(&b) && g.battlefield.contains(&v));
            assert_eq!(g.player(B).unwrap().life, 20);
        }
        _ => unreachable!(),
    }
}
fn until_combat(c: &Case) {
    let (mut g, id) = setup(c);
    let mut d = body();
    d.card.subtypes = vec![Subtype::Spirit];
    let v = g.create_object_from_definition(&d, A, BF);
    let t = if c.id == 69886 { id } else { v };
    combat(&mut g, t, B);
    if c.id != 69886 {
        let e = ability(&g, id, false, false);
        pop(&mut g, e);
    }
    close(&mut g, 0);
    let check = |g: &GameState, active: bool| match c.id {
        69886 => assert_eq!(
            g.current_has_static_ability_id(
                id,
                ironsmith::static_abilities::StaticAbilityId::Hexproof
            ),
            !active
        ),
        34895 => assert_eq!(
            g.current_card_types(id).unwrap().contains(&Creature),
            active
        ),
        7033 => assert_eq!(g.current_power(v), Some(2)),
        _ => unreachable!(),
    };
    check(&g, true);
    advance(
        &mut g,
        TurnRunnerState::EndCombatPriority,
        TurnRunnerState::NextMain,
    );
    check(&g, false);
    if c.id == 7033 {
        next(&mut g);
        assert_eq!(g.current_power(v), Some(1));
    }
}

pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "delayed" => delayed(c),
        "current" => current(c),
        "during" => during(c),
        "legality" => legality(c),
        "charge" => charge(c),
        "direct" => direct(c),
        "split" => split(c),
        "beginning" => beginning(c),
        "whelp" => whelp(c),
        "tokens" => tokens(c),
        "duration" => duration(c),
        "upkeep" => upkeep(c),
        "temporary" => temporary(c),
        "late" => late(c),
        "boundary" => boundary(c),
        "until_combat" => until_combat(c),
        _ => unreachable!(),
    }
}
