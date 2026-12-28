//! Draw steps, upkeep decisions, main-phase ordering and turn transitions.
use super::*;
use CounterType::PlusOnePlusOne as Plus;
use ironsmith::{
    AbilityKind,
    CardType::*,
    DecisionMaker, Effect, LegalAction, ManaCost, PlayerFilter, StackEntry, Step, Subtype, Target,
    TriggerQueue, compute_legal_actions,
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
    TriggerEvent, TurnRunner, TurnRunnerState, Until,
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
fn next(g: &mut GameState) {
    ironsmith::turn::execute_cleanup_step(g);
    g.next_turn();
}
fn leave(g: &mut GameState, id: ObjectId, z: Zone) -> ObjectId {
    g.move_object_by_effect(id, z).unwrap()
}
use super::myriad::{act, fund};
use ironsmith::{
    AttackEventTarget, AttackTarget, AttackerInfo, CombatState,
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
fn damage(g: &mut GameState, s: ObjectId, t: DamageTarget, n: u32) {
    g.turn.step = Some(Step::CombatDamage);
    let ev = TriggerEvent::new_with_provenance(
        DamageEvent::with_cause(s, t, n, true, EventCause::combat_damage(s)),
        Default::default(),
    );
    g.queue_trigger_event(ev.provenance(), ev);
}
fn advance(g: &mut GameState, from: TurnRunnerState, to: TurnRunnerState) {
    let mut runner = TurnRunner::from_state_for_sync(from);
    let mut q = TriggerQueue::new();
    runner.advance(g, &mut q).unwrap();
    assert_eq!(runner.state().sync_name(), to.sync_name());
}
fn supply(g: &mut GameState, p: PlayerId, n: usize) {
    for _ in 0..n {
        g.create_object_from_definition(&body(), p, Zone::Library);
    }
}
fn etb(g: &mut GameState, d: &CardDefinition) -> ObjectId {
    let x = g.create_object_from_definition(d, A, Zone::Hand);
    let key = g.object(x).unwrap().stable_id;
    let receipt = g
        .move_object_with_etb_processing_with_dm(x, BF, &mut First)
        .unwrap();
    assert!(!receipt.pending && receipt.programs.is_empty());
    let t = g.find_object_by_stable_id(key).unwrap();
    assert_eq!(receipt.original.into_result().unwrap().new_id, t);
    assert!(g.battlefield.contains(&t));
    t
}
fn draw(g: &mut GameState, p: PlayerId) -> TriggerQueue {
    g.turn.active_player = p;
    g.turn.priority_player = Some(p);
    let mut runner = TurnRunner::from_state_for_sync(TurnRunnerState::Draw);
    let mut q = TriggerQueue::new();
    runner.advance(g, &mut q).unwrap();
    assert!(matches!(runner.state(), TurnRunnerState::DrawPriority));
    q
}
fn main_start(g: &mut GameState, first: bool) -> TriggerQueue {
    g.turn.phase = if first {
        Phase::FirstMain
    } else {
        Phase::NextMain
    };
    g.turn.step = None;
    g.mark_main_phase_started();
    let mut q = TriggerQueue::new();
    ironsmith::generate_and_queue_step_triggers(g, &mut q);
    q
}
fn expect(g: &mut GameState, q: TriggerQueue, n: usize) {
    stack(g, q);
    assert_eq!(g.stack.len(), n);
    for _ in 0..n {
        resolve(g, true);
    }
}
fn upkeep(g: &mut GameState, p: PlayerId, n: usize) {
    let q = part(g, p, Step::Upkeep);
    expect(g, q, n);
}
fn mains(c: &Case) {
    use TurnRunnerState::*;
    for p in [A, B] {
        let mut g = game();
        g.turn.active_player = p;
        g.turn.priority_player = Some(p);
        let id = if c.id == 25255 {
            etb(&mut g, &c.def)
        } else {
            g.create_object_from_definition(&c.def, A, BF)
        };
        for first in [true, false, false] {
            if c.id == 12073 && first {
                g.add_counters(id, CounterType::Charge, 2).unwrap();
            }
            let q = main_start(&mut g, first);
            let yes = match c.id {
                19641 => first,
                25255 => p == A,
                _ => first && p == A,
            };
            expect(&mut g, q, yes as usize);
            assert_eq!(
                g.player(p).unwrap().mana_pool.total(),
                if yes { 2 } else { 0 }
            );
            if c.id == 12073 && first && p == A {
                assert_eq!(g.counter_count(id, CounterType::Charge), 0);
                g.add_counters(id, CounterType::Charge, 1).unwrap();
            }
            if first {
                advance(&mut g, FirstMainPriority, BeginCombat);
            } else {
                advance(&mut g, NextMainPriority, EndStep);
            }
            assert_eq!(g.player(p).unwrap().mana_pool.total(), 0);
        }
    }
}
fn recovery(c: &Case) {
    for before in [false, true] {
        let mut g = game();
        let t =
            g.create_object_from_definition(&c.def, A, if before { Zone::Graveyard } else { BF });
        for _ in 0..2 {
            g.create_object_from_definition(&body(), A, Zone::Hand);
        }
        let q = main_start(&mut g, true);
        if !before {
            leave(&mut g, t, Zone::Graveyard);
        }
        expect(&mut g, q, before as usize);
        assert_eq!(g.player(A).unwrap().hand.len(), if before { 1 } else { 2 });
        let q = main_start(&mut g, false);
        expect(&mut g, q, 0);
    }
}
fn drain(c: &Case) {
    for own in [false, true] {
        let mut g = game();
        if !own {
            g.turn.active_player = B;
        }
        main_start(&mut g, true);
        let mut d = body();
        d.card.card_types = vec![Instant];
        d.card.mana_cost = Some(ManaCost::from_generic(3));
        let s = g.create_object_from_definition(&d, B, Zone::Stack);
        g.push_to_stack(StackEntry::new(s, B));
        cast(&mut g, &c.def, vec![Target::Object(s)]);
        assert!(g.stack.is_empty());
        assert_eq!(g.player(A).unwrap().mana_pool.total(), 0);
        let now = own && c.id == 40605;
        let q = main_start(&mut g, false);
        expect(&mut g, q, now as usize);
        assert_eq!(
            g.player(A).unwrap().mana_pool.total(),
            if now { 3 } else { 0 }
        );
        advance(
            &mut g,
            TurnRunnerState::NextMainPriority,
            TurnRunnerState::EndStep,
        );
        next(&mut g);
        if own {
            next(&mut g);
        }
        assert_eq!(g.turn.active_player, A);
        let q = main_start(&mut g, true);
        expect(&mut g, q, !now as usize);
        assert_eq!(
            g.player(A).unwrap().mana_pool.total(),
            if now { 0 } else { 3 }
        );
    }
}
fn beginning(c: &Case) {
    use TurnRunnerState::*;
    let (mut g, s) = setup(c);
    if c.id == 58010 {
        assert!(g.attach_object_to_target(s, AttachmentTarget::Player(A)));
    }
    supply(&mut g, A, 2);
    let t = creature(&mut g, "Untap", 2, 2);
    g.tap(t);
    let d = CardDefinitionBuilder::new(CardId::new(), "Clock")
        .card_types(vec![Artifact])
        .with_trigger(
            Trigger::beginning_of_upkeep(PlayerFilter::You),
            vec![Effect::gain_life(1)],
        )
        .build();
    g.create_object_from_definition(&d, A, BF);
    let q = main_start(&mut g, true);
    expect(&mut g, q, 0);
    let q = main_start(&mut g, false);
    expect(&mut g, q, 1);
    advance(&mut g, NextMainPriority, Untap);
    let mut runner = TurnRunner::from_state_for_sync(Untap);
    let mut q = TriggerQueue::new();
    for _ in 0..6 {
        runner.advance(&mut g, &mut q).unwrap();
        if matches!(runner.state(), UpkeepPriority) {
            break;
        }
    }
    assert!(matches!(runner.state(), UpkeepPriority));
    assert!(!g.is_tapped(t));
    expect(&mut g, q, 1);
    assert_eq!(g.player(A).unwrap().life, 21);
    advance(&mut g, UpkeepPriority, Draw);
    let q = draw(&mut g, A);
    expect(&mut g, q, 0);
    assert_eq!(g.player(A).unwrap().hand.len(), 1);
    advance(&mut g, DrawPriority, EndStep);
    assert_eq!(g.turn.turn_number, 2);
}
fn draw_order(c: &Case) {
    let mut order = vec![];
    for yes in [false, true] {
        let mut g = game();
        let p = if c.id == 67515 { B } else { A };
        supply(&mut g, A, 5);
        supply(&mut g, B, 5);
        let s = if c.id == 43383 {
            etb(&mut g, &c.def)
        } else {
            g.create_object_from_definition(&c.def, A, BF)
        };
        if c.id == 64785 {
            etb(&mut g, &named("monastery-siege", "Monastery Siege"));
        }
        let mut q = draw(&mut g, p);
        assert_eq!(g.player(p).unwrap().hand.len(), 1);
        assert!(g.stack.is_empty());
        if p == B {
            assert_eq!(g.player(A).unwrap().hand.len(), 0);
        }
        put_triggers_on_stack_with_dm(
            &mut g,
            &mut q,
            &mut Pay {
                last: yes,
                no: false,
            },
        )
        .unwrap();
        if c.id == 64785 {
            assert_eq!(g.stack.len(), 2);
            order.push(g.stack.last().unwrap().object_id == s);
        } else {
            assert_eq!(g.stack.len(), 1);
        }
        resolve(&mut g, yes);
        match c.id {
            67515 => assert_eq!(g.player(A).unwrap().hand.len(), 1),
            43383 => {
                assert_eq!(g.player(A).unwrap().hand.len(), 1);
                assert_eq!(g.player(A).unwrap().graveyard.len(), 1);
                assert_eq!(g.player(A).unwrap().library.len(), 3);
            }
            64787 => assert_eq!(
                g.player(A).unwrap().hand.len() + g.player(A).unwrap().library.len(),
                5
            ),
            _ => {
                assert_eq!(g.stack.len(), 1);
                resolve(&mut g, true);
                assert_eq!(g.player(A).unwrap().graveyard.len(), 1);
            }
        }
    }
    if c.id == 64785 {
        assert_ne!(order[0], order[1]);
    }
}
fn upkeep_mana(c: &Case) {
    use TurnRunnerState::*;
    let (mut g, _) = setup(c);
    let mut d = body();
    d.card.card_types = vec![Land];
    let l = g.create_object_from_definition(&d, A, BF);
    let q = part(&mut g, A, Step::Upkeep);
    stack(&mut g, q);
    assert_eq!(g.stack.len(), 1);
    if c.id == 55981 {
        g.tap(l);
        fund(&mut g, "g");
    }
    resolve(&mut g, true);
    assert!(!g.is_tapped(l));
    assert_eq!(
        g.player(A).unwrap().mana_pool.total(),
        if c.id == 55981 { 1 } else { 2 }
    );
    advance(&mut g, UpkeepPriority, Draw);
    assert_eq!(g.player(A).unwrap().mana_pool.total(), 0);
}
fn activation(g: &GameState, p: PlayerId, s: ObjectId) -> Option<LegalAction> {
    compute_legal_actions(g, p)
        .unwrap()
        .into_iter()
        .find(|a| matches!(a,LegalAction::ActivateAbility{source,..} if *source==s))
}
fn activate(g: &mut GameState, p: PlayerId, s: ObjectId) {
    let a = activation(g, p, s).expect("legal activation");
    act(g, p, a, &mut Pay::default()).unwrap();
    resolve(g, true);
}
fn well(c: &Case) {
    for p in [A, B] {
        let (mut g, s) = setup(c);
        supply(&mut g, p, 4);
        g.player_mut(p)
            .unwrap()
            .mana_pool
            .add(ironsmith::ManaSymbol::Colorless, 4);
        part(&mut g, p, Step::Upkeep);
        assert!(activation(&g, p, s).is_none());
        part(&mut g, p, Step::Draw);
        for n in 1..=2 {
            g.turn.priority_player = Some(p);
            activate(&mut g, p, s);
            assert_eq!(g.player(p).unwrap().hand.len(), n);
        }
    }
}
use ironsmith::StaticAbility;
fn later_draw(c: &Case) {
    for yes in [false, true] {
        let mut g = game();
        supply(&mut g, A, 2);
        let t = match c.id {
            9113 => {
                let mut d = body();
                d.card.card_types = vec![Instant];
                d.card.mana_cost = Some(ManaCost::from_symbols(vec![if yes {
                    ironsmith::ManaSymbol::Blue
                } else {
                    ironsmith::ManaSymbol::Red
                }]));
                let x = g.create_object_from_definition(&d, B, Zone::Stack);
                g.push_to_stack(StackEntry::new(x, B));
                Target::Object(x)
            }
            50456 => {
                let mut d = body();
                if yes {
                    d.card.card_types = vec![Land];
                }
                g.create_object_from_definition(&d, B, Zone::Library);
                Target::Player(B)
            }
            30182 => Target::Player(if yes { A } else { B }),
            _ => {
                let x = creature(&mut g, "Target", 2, 2);
                if yes && c.id == 33057 {
                    g.tap(x);
                }
                if yes && c.id == 38886 {
                    change(
                        &mut g,
                        x,
                        Modification::AddAbility(StaticAbility::first_strike()),
                    );
                }
                Target::Object(x)
            }
        };
        cast(&mut g, &c.def, vec![t]);
        if c.id == 9113 {
            assert_eq!(g.stack.len(), !yes as usize);
            if !yes {
                resolve(&mut g, true);
            }
        }
        if c.id == 50456 {
            assert_eq!(g.player(A).unwrap().life, if yes { 21 } else { 20 });
        }
        if c.id == 33057 {
            let Target::Object(x) = t else { unreachable!() };
            assert!(!g.is_tapped(x));
        }
        assert_eq!(g.player(A).unwrap().hand.len(), 0);
        next(&mut g);
        upkeep(&mut g, B, 1);
        assert_eq!(g.player(A).unwrap().hand.len(), 1);
        next(&mut g);
        upkeep(&mut g, A, 0);
    }
}
fn pact(c: &Case) {
    for yes in [false, true] {
        let mut g = game();
        let x = creature(&mut g, "Target", 2, 2);
        let s = g.create_object_from_definition(&c.def, A, Zone::Stack);
        g.push_to_stack(StackEntry::new(s, A).with_targets(vec![Target::Object(x)]));
        if yes {
            if c.id == 59954 {
                leave(&mut g, x, Zone::Exile);
            } else {
                change(
                    &mut g,
                    x,
                    Modification::AddAbility(StaticAbility::indestructible()),
                );
            }
        }
        resolve(&mut g, true);
        assert_eq!(g.battlefield.contains(&x), yes && c.id == 59955);
        next(&mut g);
        upkeep(&mut g, B, 0);
        next(&mut g);
        let lose = !yes || c.id == 59955;
        upkeep(&mut g, A, lose as usize);
        assert_eq!(g.player(A).unwrap().has_lost, lose);
    }
}
fn upkeep_count(c: &Case) {
    for yes in [false, true] {
        let (mut g, s) = setup(c);
        match c.id {
            21799 => {
                g.add_counters(s, CounterType::Oil, 2).unwrap();
                if yes {
                    g.remove_counters(s, CounterType::Oil, 2, None, None)
                        .unwrap();
                }
                ironsmith::rules::state_based::apply_state_based_actions_with(&mut g, &mut First)
                    .unwrap();
                assert!(g.battlefield.contains(&s));
                upkeep(&mut g, A, 1);
                assert_eq!(g.battlefield.contains(&s), !yes);
                if !yes {
                    assert_eq!(g.counter_count(s, CounterType::Oil), 1);
                }
            }
            22873 => {
                g.add_counters(s, CounterType::Hunger, if yes { 4 } else { 3 })
                    .unwrap();
                upkeep(&mut g, A, 1);
                assert_eq!(g.battlefield.contains(&s), !yes);
                if !yes {
                    assert_eq!(g.counter_count(s, CounterType::Hunger), 4);
                }
            }
            17883 => {
                let p = if yes { A } else { B };
                if !yes {
                    g.create_object_from_definition(&body(), B, BF);
                }
                upkeep(&mut g, p, 1);
                assert_eq!(g.battlefield.contains(&s), !yes);
                assert_eq!(g.player(p).unwrap().life, 20);
                assert_eq!(g.player(p).unwrap().graveyard.len(), 1);
            }
            21186 => {
                if yes {
                    g.create_object_from_definition(&body(), B, BF);
                }
                upkeep(&mut g, A, yes as usize);
            }
            57224 => {
                g.player_mut(A).unwrap().life = 5;
                let q = part(&mut g, A, Step::Upkeep);
                stack(&mut g, q);
                assert_eq!(g.stack.len(), 1);
                if yes {
                    leave(&mut g, s, Zone::Exile);
                }
                resolve(&mut g, true);
                assert_eq!(g.player(A).unwrap().graveyard.len(), !yes as usize);
                assert_eq!(g.turn_store.extra_turns.len(), 1);
            }
            51118 => {
                if yes {
                    change(&mut g, s, Modification::SetSubtypes(vec![Subtype::Elf]));
                    assert!(!g.current_has_subtype(s, Subtype::Giant));
                } else {
                    leave(&mut g, s, Zone::Graveyard);
                }
                upkeep(&mut g, A, yes as usize);
                assert_eq!(g.player(B).unwrap().life, if yes { 18 } else { 20 });
            }
            76218 => {
                g.create_object_from_definition(&c.def, A, BF);
                let q = part(&mut g, A, Step::Upkeep);
                stack(&mut g, q);
                assert_eq!(g.stack.len(), 2);
                resolve(&mut g, true);
                assert_eq!(g.battlefield.len(), 1);
                assert_eq!(g.player(B).unwrap().life, 13);
                if yes {
                    let x = g.battlefield[0];
                    leave(&mut g, x, Zone::Exile);
                }
                resolve(&mut g, true);
                assert!(g.battlefield.is_empty());
                assert_eq!(g.player(A).unwrap().life, if yes { 13 } else { 20 });
                assert_eq!(g.player(B).unwrap().life, if yes { 13 } else { 6 });
            }
            _ => unreachable!(),
        }
    }
}
fn upkeep_response(c: &Case) {
    for yes in [false, true] {
        let (mut g, _) = setup(c);
        supply(&mut g, A, 3);
        g.create_object_from_definition(&body(), B, Zone::Hand);
        let mut d = body();
        d.card.power_toughness = Some(PowerToughness::fixed(4, 4));
        g.create_object_from_definition(&d, B, BF);
        let x = creature(&mut g, "Fixed", 2, 3);
        let mut large = None;
        if !yes {
            large = Some(creature(&mut g, "Large", 5, 5));
        }
        let q = part(&mut g, A, Step::Upkeep);
        stack(&mut g, q);
        assert_eq!(g.stack.len(), 1);
        if let Some(t) = large {
            leave(&mut g, t, Zone::Exile);
        } else {
            creature(&mut g, "New", 5, 5);
        }
        resolve(&mut g, true);
        match c.id {
            41368 => assert_eq!(g.counter_count(x, Plus), yes as u32),
            69833 => assert_eq!(g.player(B).unwrap().hand.len(), !yes as usize),
            69834 => assert_eq!(g.player(A).unwrap().hand.len(), yes as usize),
            _ => unreachable!(),
        }
    }
}
fn aura(c: &Case) {
    let (mut g, s) = setup(c);
    let mut d = body();
    d.card.power_toughness = Some(PowerToughness::fixed(6, 6));
    let t = g.create_object_from_definition(&d, B, BF);
    assert!(g.attach_object_to_target(s, AttachmentTarget::Object(t)));
    for p in [A, B] {
        upkeep(&mut g, p, usize::from(p == A || c.id == 69588));
        if c.id == 69588 {
            assert_eq!(g.current_toughness(t), Some(if p == A { 5 } else { 4 }));
        } else {
            assert_eq!(g.counter_count(t, Plus), 1);
        }
        next(&mut g);
    }
}
fn rebuilding(c: &Case) {
    let (mut g, _) = setup(c);
    supply(&mut g, A, 6);
    let mut land = body();
    land.card.card_types = vec![Land];
    for n in [3, 0, 1] {
        for _ in 0..n {
            g.create_object_from_definition(&land, B, Zone::Library);
        }
        supply(&mut g, B, 3 - n);
        let before = g.player(A).unwrap().hand.len();
        upkeep(&mut g, A, 1);
        assert_eq!(g.player(A).unwrap().hand.len(), before + n);
        assert!(g.player(B).unwrap().library.is_empty());
        next(&mut g);
        next(&mut g);
    }
}
fn damage_later(c: &Case) {
    for count in [1, 2] {
        let (mut g, s) = setup(c);
        combat(&mut g, s, B);
        for _ in 0..count {
            damage(&mut g, s, DamageTarget::Player(B), 1);
            trigger(&mut g, s, 1);
        }
        leave(&mut g, s, Zone::Exile);
        next(&mut g);
        if c.id == 55436 {
            assert_eq!(g.player(B).unwrap().poison_counters, count);
            upkeep(&mut g, B, count as usize);
            assert_eq!(g.player(B).unwrap().poison_counters, 2 * count);
        } else {
            upkeep(&mut g, B, 0);
            let q = part(&mut g, B, Step::Draw);
            expect(&mut g, q, count as usize);
            assert_eq!(g.player(B).unwrap().life, 20 - count as i32);
        }
    }
}
fn sage(c: &Case) {
    for n in [4, 5, 12] {
        let (mut g, s) = setup(c);
        g.add_counters(s, Plus, n).unwrap();
        let a = activation(&g, A, s).unwrap();
        act(&mut g, A, a, &mut Pay::default()).unwrap();
        assert_eq!(g.counter_count(s, Plus), 0);
        assert!(g.turn_store.extra_turns.is_empty());
        resolve(&mut g, true);
        assert_eq!(g.turn_store.extra_turns.len(), (n / 5) as usize);
    }
}
fn chill(c: &Case) {
    for yes in [false, true] {
        let mut g = game();
        let t = creature(&mut g, "Attacker", 4, 5);
        let s = g.create_object_from_definition(&c.def, B, BF);
        combat(&mut g, t, B);
        g.tap(t);
        if yes {
            block(&mut g, t, s);
        }
        trigger(&mut g, s, yes as usize);
        leave(&mut g, s, Zone::Exile);
        next(&mut g);
        next(&mut g);
        ironsmith::turn::execute_untap_step(&mut g);
        assert_eq!(g.is_tapped(t), yes);
    }
}
fn turn_boundary(c: &Case) {
    let (mut g, s) = setup(c);
    if c.id == 72927 {
        let t = creature(&mut g, "Small", 2, 2);
        let other = creature(&mut g, "Large", 2, 3);
        assert_eq!(g.current_power(t), Some(4));
        next(&mut g);
        ironsmith::turn::execute_untap_step(&mut g);
        assert!(g.battlefield.contains(&t));
        part(&mut g, B, Step::Upkeep);
        ironsmith::rules::state_based::apply_state_based_actions_with(&mut g, &mut First).unwrap();
        assert!(!g.battlefield.contains(&t));
        assert!(g.battlefield.contains(&other));
    } else {
        let mut d = body();
        d.card.card_types = vec![Artifact];
        d.card.mana_cost = Some(ManaCost::from_generic(2));
        let t = g.create_object_from_definition(&d, A, BF);
        let e = ability(&g, s, false, false).with_targets(vec![Target::Object(t)]);
        pop(&mut g, e);
        assert!(g.current_has_card_type(t, Creature));
        next(&mut g);
        upkeep(&mut g, B, 0);
        assert!(g.current_has_card_type(t, Creature));
        next(&mut g);
        ironsmith::turn::execute_untap_step(&mut g);
        assert!(g.current_has_card_type(t, Creature));
        part(&mut g, A, Step::Upkeep);
        assert!(!g.current_has_card_type(t, Creature));
    }
}
fn fireheart(c: &Case) {
    for p in [A, B] {
        let (mut g, s) = setup(c);
        let mut d = body();
        d.card.card_types = vec![Land];
        let t = g.create_object_from_definition(&d, p, BF);
        let e = ability(&g, s, false, false).with_targets(vec![Target::Object(t)]);
        pop(&mut g, e);
        leave(&mut g, s, Zone::Exile);
        for player in [A, B] {
            upkeep(&mut g, player, usize::from(player == p));
            assert_eq!(
                g.player(player).unwrap().life,
                if player == p { 19 } else { 20 }
            );
            next(&mut g);
        }
    }
}
fn troll(c: &Case) {
    for yes in [false, true] {
        let (mut g, s) = setup(c);
        g.create_object_from_definition(&body(), A, Zone::Hand);
        let q = part(&mut g, A, Step::Upkeep);
        stack(&mut g, q);
        assert_eq!(g.stack.len(), 1);
        if yes {
            fund(&mut g, "bg");
            activate(&mut g, A, s);
            assert_eq!(g.counter_count(s, Plus), 1);
            assert_eq!(g.player(A).unwrap().graveyard.len(), 1);
        }
        resolve(&mut g, true);
        assert_eq!(g.battlefield.contains(&s), yes);
        if yes {
            assert_eq!(g.counter_count(s, Plus), 2);
            assert!(g.player(A).unwrap().graveyard.is_empty());
        }
    }
}
fn war(c: &Case) {
    use TurnRunnerState::*;
    let mut g = game();
    main_start(&mut g, true);
    cast(&mut g, &c.def, vec![]);
    advance(&mut g, FirstMainPriority, BeginCombat);
    g.turn.phase = Phase::Combat;
    g.turn.step = Some(Step::EndCombat);
    g.mark_combat_phase_started();
    advance(&mut g, EndCombatPriority, NextMain);
    // The spell resolved before combat schedules its phase grant for this
    // main phase. Resolve that delayed trigger before passing priority.
    let q = main_start(&mut g, false);
    expect(&mut g, q, 1);
    if c.id == 75963 {
        cast(&mut g, &c.def, vec![]);
    }
    for _ in 0..if c.id == 75963 { 2 } else { 1 } {
        advance(&mut g, NextMainPriority, BeginCombat);
        g.turn.phase = Phase::Combat;
        g.turn.step = Some(Step::EndCombat);
        g.mark_combat_phase_started();
        advance(&mut g, EndCombatPriority, NextMain);
        main_start(&mut g, false);
    }
    if c.id == 75955 {
        cast(&mut g, &c.def, vec![]);
    }
    advance(&mut g, NextMainPriority, EndStep);
}
fn extra(c: &Case) {
    let (mut g, s) = setup(c);
    g.remove_summoning_sickness(s);
    assert!(ironsmith::can_attack(g.object(s).unwrap(), &g));
    pop(
        &mut g,
        StackEntry::ability(s, A, vec![Effect::extra_turn()]),
    );
    next(&mut g);
    assert_eq!(g.turn.active_player, A);
    assert!(!ironsmith::can_attack(g.object(s).unwrap(), &g));
    next(&mut g);
    next(&mut g);
    assert_eq!(g.turn.active_player, A);
    assert!(ironsmith::can_attack(g.object(s).unwrap(), &g));
}
fn hokori(c: &Case) {
    let (mut g, _) = setup(c);
    g.create_object_from_definition(&c.def, B, BF);
    let mut d = body();
    d.card.card_types = vec![Land];
    for p in [A, B] {
        let lands: Vec<_> = (0..3)
            .map(|_| g.create_object_from_definition(&d, p, BF))
            .collect();
        for &x in &lands {
            g.tap(x);
        }
        ironsmith::turn::execute_untap_step(&mut g);
        assert!(lands.iter().all(|x| g.is_tapped(*x)));
        // Untapping an already untapped land is legal. Make distinct choices.
        let q = part(&mut g, p, Step::Upkeep);
        stack(&mut g, q);
        assert_eq!(g.stack.len(), 2);
        for last in [false, true] {
            resolve_stack_entry_with(&mut g, &mut Pay { no: false, last })
                .unwrap()
                .expect_complete();
        }
        assert_eq!(lands.iter().filter(|x| g.is_tapped(**x)).count(), 1);
        next(&mut g);
    }
}
fn sanctuary(c: &Case) {
    let (mut g, s) = setup(c);
    let mut d = body();
    d.card.card_types = vec![Land];
    let t = g.create_object_from_definition(&d, A, Zone::Library);
    let key = g.object(t).unwrap().stable_id;
    assert!(g.battlefield.contains(&s));
    upkeep(&mut g, A, 1);
    assert!(g.player(A).unwrap().hand.is_empty());
    let q = draw(&mut g, A);
    expect(&mut g, q, 0);
    assert_eq!(g.player(A).unwrap().hand.len(), 1);
    assert_eq!(
        g.object(g.player(A).unwrap().hand[0]).unwrap().stable_id,
        key
    );
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "mains" => mains(c),
        "recovery" => recovery(c),
        "drain" => drain(c),
        "beginning" => beginning(c),
        "draw_order" => draw_order(c),
        "upkeep_mana" => upkeep_mana(c),
        "well" => well(c),
        "later_draw" => later_draw(c),
        "pact" => pact(c),
        "upkeep_count" => upkeep_count(c),
        "upkeep_response" => upkeep_response(c),
        "aura" => aura(c),
        "rebuilding" => rebuilding(c),
        "damage_later" => damage_later(c),
        "sage" => sage(c),
        "chill" => chill(c),
        "turn_boundary" => turn_boundary(c),
        "fireheart" => fireheart(c),
        "troll" => troll(c),
        "war" => war(c),
        "extra" => extra(c),
        "hokori" => hokori(c),
        "sanctuary" => sanctuary(c),
        _ => unreachable!(),
    }
}
