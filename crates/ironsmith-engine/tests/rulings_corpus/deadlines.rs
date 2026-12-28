//! End-step choices, delayed returns, expiring permissions and recursive cleanup.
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
use Zone::Battlefield as BF;
use ironsmith::{TurnRunner, TurnRunnerState};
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
fn setup(c: &Case) -> (GameState, ObjectId) {
    let mut g = game();
    let id = g.create_object_from_definition(&c.def, A, BF);
    (g, id)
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
use super::myriad::{act, fund};
use ironsmith::{
    Ability, ObjectFilter, StaticAbility, TurnAction, decision::SelectFirstDecisionMaker as First,
    static_abilities::StaticAbilityId as K,
};
fn offered(g: &GameState, x: ObjectId) -> bool {
    compute_legal_actions(g, A)
        .unwrap()
        .iter()
        .any(|a| matches!(a,LegalAction::CastSpell{spell_id,..} if *spell_id==x))
}
fn card(ty: CardType, cost: u32) -> CardDefinition {
    CardDefinitionBuilder::new(CardId::new(), "Probe")
        .card_types(vec![ty])
        .mana_cost(ManaCost::from_generic(cost))
        .power_toughness(PowerToughness::fixed(2, 3))
        .build()
}
fn cleanup(c: &Case) {
    for observe in [false, true] {
        let mut g = game();
        supply(&mut g, A, 12);
        supply(&mut g, B, 12);
        if observe {
            let witness = CardDefinitionBuilder::new(CardId::new(), "Exile witness")
                .card_types(vec![Enchantment])
                .with_trigger(
                    Trigger::exiled(ObjectFilter::default()),
                    vec![Effect::gain_life(1)],
                )
                .build();
            g.create_object_from_definition(&witness, A, BF);
        }
        if matches!(c.id, 46176 | 64094) {
            let spell = g.create_object_from_definition(&card(Instant, 0), B, Zone::Stack);
            g.push_to_stack(StackEntry::new(spell, B));
            let s = g.create_object_from_definition(&c.def, A, BF);
            let e = ability(&g, s, false, false);
            pop(&mut g, e);
        } else {
            cast(&mut g, &c.def, vec![]);
        }
        assert!(g.turn_store.end_turn_procedure_pending);
        assert!(g.stack.is_empty());
        assert_eq!(g.exile.len(), 1);
        let mut r = TurnRunner::from_state_for_sync(TurnRunnerState::FirstMainPriority);
        let mut q = TriggerQueue::new();
        for _ in 0..12 {
            match r.advance(&mut g, &mut q).unwrap() {
                TurnAction::Continue => (),
                TurnAction::RunPriority | TurnAction::TurnComplete => break,
                _ => panic!("unexpected ending prompt"),
            }
        }
        assert_eq!(g.turn.step, Some(Step::Cleanup));
        if observe {
            assert!(matches!(
                r.state(),
                TurnRunnerState::CleanupRecursivePriority
            ));
            assert_eq!(g.turn.priority_player, Some(A));
            assert_eq!(q.entries.len(), 1);
            stack(&mut g, q);
            let x = g.create_object_from_definition(&card(Instant, 0), A, Zone::Hand);
            assert!(offered(&g, x));
            resolve(&mut g, true);
            assert_eq!(g.player(A).unwrap().life, 21);
            r.advance(&mut g, &mut TriggerQueue::new()).unwrap();
            assert!(matches!(
                r.state(),
                TurnRunnerState::CleanupRecursiveDiscard
            ));
        } else {
            assert!(matches!(r.state(), TurnRunnerState::Complete));
        }
    }
}
fn cast_window(c: &Case) {
    let mut g = game();
    let d = card(if c.id == 28868 { Instant } else { Sorcery }, 1);
    let x = g.create_object_from_definition(&d, if c.id == 28868 { B } else { A }, Zone::Library);
    let k = g.object(x).unwrap().stable_id;
    if c.id == 28868 {
        let s = g.create_object_from_definition(&c.def, A, BF);
        let e = ability(&g, s, false, false).with_targets(vec![Target::Player(B)]);
        pop(&mut g, e);
    } else {
        cast(&mut g, &c.def, vec![]);
    }
    let ex = g.find_object_by_stable_id(k).unwrap();
    assert!(g.exile.contains(&ex));
    fund(&mut g, "1");
    assert_eq!(offered(&g, ex), c.id == 28868);
    next(&mut g);
    end(&mut g, 0);
    g.turn.priority_player = Some(A);
    fund(&mut g, "1");
    assert_eq!(offered(&g, ex), c.id == 28868);
    next(&mut g);
    let _ = part(&mut g, A, Step::Upkeep);
    fund(&mut g, "1");
    assert!(!offered(&g, ex));
    g.turn.phase = Phase::FirstMain;
    g.turn.step = None;
    assert_eq!(offered(&g, ex), c.id == 25762);
    if c.id == 25762 {
        next(&mut g);
        next(&mut g);
        g.turn.phase = Phase::FirstMain;
        g.turn.priority_player = Some(A);
        g.turn.step = None;
        fund(&mut g, "1");
        assert!(!offered(&g, ex));
    }
}
fn orrery(c: &Case) {
    for ty in [Artifact, Creature, Enchantment, Sorcery] {
        let (mut g, s) = setup(c);
        let x = g.create_object_from_definition(&card(ty, 0), A, Zone::Hand);
        for (phase, step) in [
            (Phase::Beginning, Step::Upkeep),
            (Phase::Beginning, Step::Draw),
            (Phase::Combat, Step::DeclareBlockers),
            (Phase::Ending, Step::End),
        ] {
            g.turn.active_player = B;
            g.turn.phase = phase;
            g.turn.step = Some(step);
            g.turn.priority_player = Some(A);
            assert!(offered(&g, x));
            let mut h = g.clone();
            leave(&mut h, s, Zone::Exile);
            assert!(!offered(&h, x));
        }
    }
}
fn phoenix(c: &Case) {
    let (mut g, s) = setup(c);
    let k = g.object(s).unwrap().stable_id;
    let other = g.create_object_from_definition(&c.def, A, Zone::Hand);
    let source = g.new_object_id();
    g.refresh_continuous_state().unwrap();
    pop(
        &mut g,
        StackEntry::ability(
            source,
            B,
            vec![Effect::destroy(ChooseSpec::SpecificObject(s))],
        ),
    );
    let t = g.find_object_by_stable_id(k).unwrap();
    assert!(g.player(A).unwrap().hand.contains(&t));
    fund(&mut g, "4rr");
    assert!(offered(&g, other));
    assert!(!offered(&g, t));
    if c.id == 24008 {
        let mut h = g.clone();
        let x = leave(&mut h, t, BF);
        assert!(h.battlefield.contains(&x));
    }
    next(&mut g);
    next(&mut g);
    g.turn.phase = Phase::FirstMain;
    g.turn.step = None;
    g.turn.priority_player = Some(A);
    fund(&mut g, "4rr");
    assert!(offered(&g, t));
}
fn recur(c: &Case) {
    for gone in [false, true] {
        let mut g = game();
        let s = g.create_object_from_definition(
            &c.def,
            A,
            if c.id == 10244 { Zone::Stack } else { BF },
        );
        let t = if c.id == 51687 {
            let e = ability(&g, s, false, false).with_targets(vec![Target::Player(A)]);
            pop(&mut g, e);
            s
        } else {
            let zone = if c.id == 10244 {
                Zone::Graveyard
            } else if c.id == 44408 {
                Zone::Library
            } else {
                Zone::Hand
            };
            let x = g.create_object_from_definition(&body(), A, zone);
            let key = g.object(x).unwrap().stable_id;
            if c.id == 10244 {
                g.turn.phase = Phase::Combat;
                g.turn.step = Some(Step::BeginCombat);
                pop(
                    &mut g,
                    StackEntry::new(s, A).with_targets(vec![Target::Object(x)]),
                );
            } else {
                let e = ability(&g, s, c.id != 44408, true);
                pop(&mut g, e);
            }
            let y = g.find_object_by_stable_id(key).unwrap();
            assert!(g.battlefield.contains(&y));
            assert!(g.current_has_static_ability_id(y, K::Haste));
            y
        };
        let key = g.object(t).unwrap().stable_id;
        if gone {
            leave(&mut g, if c.id == 64618 { s } else { t }, Zone::Graveyard);
        }
        if c.id == 10244 {
            // The final sacrifice instruction has its own delayed trigger.
            // With no second creature that trigger has nothing to sacrifice.
            assert!(g.player(A).unwrap().hand.is_empty());
            end(&mut g, 2);
            resolve(&mut g, true);
            resolve(&mut g, true);
        } else {
            end(&mut g, 1);
            resolve(&mut g, true);
        }
        let y = g.find_object_by_stable_id(key).unwrap();
        assert_eq!(
            g.object(y).unwrap().zone,
            if gone && c.id != 64618 {
                Zone::Graveyard
            } else {
                Zone::Hand
            }
        );
    }
}
fn shift(c: &Case) {
    for gone in [false, true] {
        let (mut g, s) = setup(c);
        let key = g.object(s).unwrap().stable_id;
        let x = g.create_object_from_definition(&body(), A, Zone::Hand);
        let k = g.object(x).unwrap().stable_id;
        fund(&mut g, "3u");
        activate(&mut g, A, s);
        assert_eq!(g.exile.len(), 1);
        let y = g.find_object_by_stable_id(k).unwrap();
        assert!(g.battlefield.contains(&y));
        if gone {
            leave(&mut g, y, Zone::Hand);
        }
        end(&mut g, 1);
        resolve(&mut g, true);
        let z = g.find_object_by_stable_id(key).unwrap();
        assert_eq!(
            g.object(z).unwrap().zone,
            if gone { Zone::Exile } else { BF }
        );
    }
}
fn raid(c: &Case) {
    for steal in [false, true] {
        let mut g = game();
        let t = if c.id == 32617 {
            let s = g.create_object_from_definition(&c.def, A, BF);
            let x = g.create_object_from_definition(&body(), A, Zone::Library);
            let k = g.object(x).unwrap().stable_id;
            let e = ability(&g, s, false, false);
            pop(&mut g, e);
            g.find_object_by_stable_id(k).unwrap()
        } else {
            let x = g.create_object_from_definition(&body(), B, BF);
            cast(&mut g, &c.def, vec![Target::Object(x)]);
            x
        };
        g.refresh_continuous_state().unwrap();
        assert!(g.battlefield.contains(&t));
        assert_eq!(g.current_controller(t), Some(A));
        assert!(g.current_has_static_ability_id(t, K::Haste));
        end(&mut g, 1);
        if steal {
            g.set_current_controller(t, B).unwrap();
        }
        resolve(&mut g, true);
        assert_eq!(g.battlefield.contains(&t), steal);
        if steal {
            next(&mut g);
            assert_eq!(g.current_controller(t), Some(B));
            assert_eq!(g.current_has_static_ability_id(t, K::Haste), c.id == 32617);
        }
    }
}
fn skitter(c: &Case) {
    for late in [false, true] {
        let (mut g, s) = setup(c);
        let k = g.object(s).unwrap().stable_id;
        if late {
            end(&mut g, 0);
        }
        etb(&mut g, &body());
        trigger(&mut g, s, 1);
        assert_eq!(g.exile.len(), 1);
        if late {
            assert!(g.stack.is_empty());
            next(&mut g);
        }
        end(&mut g, 1);
        resolve(&mut g, true);
        let t = g.find_object_by_stable_id(k).unwrap();
        assert!(g.battlefield.contains(&t));
        assert_eq!(g.turn.active_player, if late { B } else { A });
    }
}
fn lander(c: &Case) {
    for steal in [false, true] {
        let (mut g, s) = setup(c);
        let e = ability(&g, s, true, false);
        pop(&mut g, e);
        let x = g.battlefield.iter().copied().find(|&x| x != s).unwrap();
        end(&mut g, 0);
        next(&mut g);
        end(&mut g, 0);
        next(&mut g);
        if steal {
            g.set_current_controller(x, B).unwrap();
        }
        end(&mut g, 1);
        resolve(&mut g, true);
        assert_eq!(g.battlefield.contains(&x), steal);
        assert_eq!(g.battlefield.len(), 1 + usize::from(steal));
    }
}
fn hazezon(c: &Case) {
    for gone in [false, true] {
        let (mut g, s) = setup(c);
        let e = ability(&g, s, true, false);
        pop(&mut g, e);
        if gone {
            leave(&mut g, s, Zone::Exile);
            trigger(&mut g, s, 1);
        } else {
            g.set_current_controller(s, B).unwrap();
        }
        next(&mut g);
        upkeep(&mut g, B, 0);
        next(&mut g);
        let q = part(&mut g, A, Step::Upkeep);
        stack(&mut g, q);
        assert_eq!(g.stack.len(), 1);
        for _ in 0..3 {
            g.create_object_from_definition(&card(Land, 0), A, BF);
        }
        resolve(&mut g, true);
        assert_eq!(
            g.battlefield
                .iter()
                .filter(|&&t| g.current_controller(t) == Some(A)
                    && g.current_has_card_type(t, Creature))
                .count(),
            3
        );
    }
}
fn probe() -> CardDefinition {
    CardDefinitionBuilder::new(CardId::new(), "Witness")
        .card_types(vec![Creature])
        .power_toughness(PowerToughness::fixed(2, 2))
        .with_trigger(
            Trigger::beginning_of_end_step(PlayerFilter::Any),
            vec![Effect::gain_life(1)],
        )
        .build()
}
fn late_entry(c: &Case) {
    let (mut g, s) = setup(c);
    let x = g.create_object_from_definition(&probe(), A, Zone::Library);
    let k = g.object(x).unwrap().stable_id;
    if c.id == 1232 {
        let t = creature(&mut g, "Revolt", 2, 2);
        leave(&mut g, t, Zone::Exile);
    } else {
        let e = ability(&g, s, false, true);
        pop(&mut g, e);
    }
    end(&mut g, 1);
    resolve(&mut g, true);
    let t = g.find_object_by_stable_id(k).unwrap();
    assert!(g.battlefield.contains(&t));
    assert!(pending(&mut g, t).entries.is_empty());
    assert_eq!(g.player(A).unwrap().life, 20);
    next(&mut g);
    end(&mut g, 1);
    resolve(&mut g, true);
    assert_eq!(g.player(A).unwrap().life, 21);
}
fn copied(c: &Case) {
    let (mut g, s) = setup(c);
    etb(&mut g, &probe());
    trigger(&mut g, s, 1);
    assert_eq!(g.current_name(s).as_deref(), Some("Witness"));
    end(&mut g, 2);
    resolve(&mut g, true);
    resolve(&mut g, true);
    assert_eq!(g.player(A).unwrap().life, 22);
    next(&mut g);
    assert_eq!(g.current_name(s).as_deref(), Some(c.def.card.name.as_str()));
    end(&mut g, 1);
}
fn simultaneous(c: &Case) {
    let (mut g, s) = setup(c);
    let t = if c.id == 69897 {
        let x = g.create_object_from_definition(&probe(), A, BF);
        g.set_current_controller(x, B).unwrap();
        x
    } else {
        let x = g.create_object_from_definition(&probe(), A, Zone::Hand);
        let k = g.object(x).unwrap().stable_id;
        g.turn.phase = Phase::Combat;
        g.turn.step = Some(Step::DeclareAttackers);
        let e = ability(&g, s, true, false);
        pop(&mut g, e);
        g.find_object_by_stable_id(k).unwrap()
    };
    assert!(g.battlefield.contains(&t));
    end(&mut g, 2);
    if c.id == 69897 {
        assert_eq!(g.stack.last().unwrap().controller, B);
        resolve(&mut g, true);
        assert_eq!(g.player(B).unwrap().life, 21);
        resolve(&mut g, true);
        assert_eq!(g.current_controller(t), Some(A));
        let own = CardDefinitionBuilder::new(CardId::new(), "Own turn only")
            .card_types(vec![Creature])
            .power_toughness(PowerToughness::fixed(2, 2))
            .with_trigger(
                Trigger::beginning_of_end_step(PlayerFilter::You),
                vec![Effect::gain_life(1)],
            )
            .build();
        let (mut h, _) = setup(c);
        let x = h.create_object_from_definition(&own, A, BF);
        h.set_current_controller(x, B).unwrap();
        end(&mut h, 1);
        resolve(&mut h, true);
        assert_eq!(h.current_controller(x), Some(A));
        assert!(pending(&mut h, x).entries.is_empty());
        assert_eq!(h.player(A).unwrap().life, 20);
    } else {
        if g.stack.last().unwrap().object_id == t {
            g.stack.swap(0, 1);
        }
        resolve(&mut g, true);
        assert!(!g.battlefield.contains(&t));
        resolve(&mut g, true);
        assert_eq!(g.player(A).unwrap().life, 21);
    }
}
fn counts(c: &Case) {
    for before in [false, true] {
        for after in [false, true] {
            let mut g = game();
            for d in &c.faces {
                g.register_linked_face_definition(d);
            }
            let s = g.create_object_from_definition(&c.def, A, BF);
            supply(&mut g, A, 3);
            let x = creature(&mut g, "Threshold", 1, 1);
            match c.id {
                6200 => {
                    g.add_counters(x, Plus, if before { 10 } else { 1 })
                        .unwrap();
                    g.tap(x);
                }
                40043 => {
                    g.add_counters(x, Plus, if before { 30 } else { 29 })
                        .unwrap();
                }
                63036 => {
                    for _ in 0..if before { 5 } else { 4 } {
                        g.create_object_from_definition(&card(Artifact, 1), A, BF);
                    }
                }
                68286 => {
                    if before {
                        g.tap(x);
                    }
                }
                28100 => {
                    g.create_object_from_definition(&body(), B, BF);
                    if before {
                        g.create_object_from_definition(&body(), B, BF);
                    }
                }
                _ => unreachable!(),
            }
            let q = collect(&mut g);
            stack(&mut g, q);
            let fired = before || matches!(c.id, 68286 | 28100);
            assert_eq!(g.stack.len(), usize::from(fired));
            match c.id {
                6200 => {
                    if after {
                        g.add_counters(x, Plus, 40).unwrap();
                    } else {
                        g.remove_counters(x, Plus, 10, None, None).unwrap();
                    }
                }
                40043 => {
                    if after {
                        g.add_counters(x, Plus, 1).unwrap();
                    } else {
                        g.remove_counters(x, Plus, 1, None, None).unwrap();
                    }
                }
                63036 => {
                    if after {
                        g.create_object_from_definition(&card(Artifact, 1), A, BF);
                    } else {
                        let t = *g.battlefield.last().unwrap();
                        leave(&mut g, t, Zone::Graveyard);
                    }
                }
                68286 => {
                    if after {
                        g.tap(x);
                    } else {
                        g.untap(x);
                    }
                }
                28100 => {
                    if after {
                        for _ in 0..2 {
                            g.create_object_from_definition(&body(), B, BF);
                        }
                    } else {
                        creature(&mut g, "Additional", 1, 1);
                    }
                }
                _ => unreachable!(),
            }
            if fired {
                resolve(&mut g, true);
            }
            match c.id {
                6200 => {
                    assert_eq!(
                        g.player(A).unwrap().hand.len(),
                        usize::from(before && after)
                    );
                    assert_eq!(g.is_tapped(x), !(before && after));
                    assert_eq!(
                        g.player(B).unwrap().life,
                        if before && after { 10 } else { 20 }
                    );
                }
                40043 => assert_eq!(
                    g.player(B).unwrap().life,
                    if before && after { 10 } else { 20 }
                ),
                63036 => assert_eq!(g.current_has_card_type(s, Land), before && after),
                68286 => assert_eq!(g.player(B).unwrap().life, if after { 19 } else { 20 }),
                28100 => {
                    let t = g
                        .battlefield
                        .iter()
                        .copied()
                        .find(|&t| g.current_has_subtype(t, Subtype::Salamander))
                        .unwrap();
                    assert_eq!(g.current_controller(t), Some(if after { A } else { B }));
                }
                _ => unreachable!(),
            }
        }
    }
}
fn checked(c: &Case) {
    for yes in [false, true] {
        let mut g = game();
        let s = g.create_object_from_definition(
            if c.id == 33653 { &c.faces[1] } else { &c.def },
            A,
            BF,
        );
        let x = creature(&mut g, "Test", 2, 3);
        let t = if c.id == 73999 { s } else { x };
        let test = |g: &mut GameState| match c.id {
            32164 | 33653 | 68757 => {
                leave(g, x, Zone::Graveyard);
            }
            26064 => {
                let y = g.create_object_from_definition(&body(), A, Zone::Graveyard);
                leave(g, y, Zone::Exile);
            }
            39570 | 73999 | 34364 => {
                pop(
                    g,
                    StackEntry::ability(
                        s,
                        A,
                        vec![Effect::plus_one_counters(1, ChooseSpec::SpecificObject(t))],
                    ),
                );
            }
            _ => unreachable!(),
        };
        if yes || c.id == 34364 {
            test(&mut g);
        }
        if c.id == 34364 && !yes {
            leave(&mut g, s, Zone::Exile);
        }
        let fired = match c.id {
            33653 => true,
            68757 => !yes,
            _ => yes,
        };
        end(&mut g, fired as usize);
        if !yes && c.id != 34364 {
            test(&mut g);
        }
        if fired {
            resolve(&mut g, true);
        }
        match c.id {
            32164 => assert_eq!(g.counter_count(s, Plus), yes as u32),
            33653 => assert_eq!(g.counter_count(s, Plus), 1),
            26064 => assert_eq!(
                g.player(B).unwrap().life,
                if yes {
                    20 - g.current_power(s).unwrap()
                } else {
                    20
                }
            ),
            39570 => assert_eq!(
                g.battlefield
                    .iter()
                    .filter(|&&id| g.current_has_subtype(id, Subtype::Clue))
                    .count(),
                yes as usize
            ),
            73999 => assert_eq!(g.counter_count(x, Plus), yes as u32),
            34364 => assert_eq!(
                g.battlefield
                    .iter()
                    .filter(|&&id| g.current_has_subtype(id, Subtype::Insect) && id != s)
                    .count(),
                yes as usize
            ),
            68757 => assert_eq!(g.player(A).unwrap().life, 20),
            _ => unreachable!(),
        }
    }
}
fn attack(g: &mut GameState, x: ObjectId, p: PlayerId) -> TriggerQueue {
    g.turn.phase = Phase::Combat;
    g.turn.step = Some(Step::DeclareAttackers);
    g.turn.priority_player = Some(p);
    g.mark_combat_phase_started();
    g.remove_summoning_sickness(x);
    g.refresh_continuous_state().unwrap();
    let mut q = TriggerQueue::new();
    let mut combat = ironsmith::CombatState::default();
    let targets = [ironsmith::AttackerDeclaration {
        creature: x,
        target: ironsmith::AttackTarget::Player(if p == A { B } else { A }),
    }];
    ironsmith::game_loop::apply_attacker_declarations_with_dm(
        g,
        &mut combat,
        &mut q,
        &targets,
        &mut First,
    )
    .unwrap();
    g.combat = Some(combat);
    q
}
fn every(c: &Case) {
    for p in [A, B] {
        for yes in [false, true] {
            let mut g = game();
            g.turn.active_player = p;
            if yes {
                let x = g.create_object_from_definition(&body(), p, BF);
                if c.id == 68757 {
                    leave(&mut g, x, Zone::Graveyard);
                } else {
                    attack(&mut g, x, p);
                    g.combat = None;
                }
            }
            g.create_object_from_definition(&c.def, A, BF);
            end(&mut g, !yes as usize);
            if !yes {
                resolve(&mut g, true);
            }
            assert_eq!(
                g.player(p).unwrap().life,
                if yes {
                    20
                } else if c.id == 68757 {
                    16
                } else {
                    19
                }
            );
        }
    }
}
fn beast(c: &Case) {
    for yes in [false, true] {
        let (mut g, _) = setup(c);
        let mut d = body();
        d.card.subtypes = vec![Subtype::Beast];
        let t = g.create_object_from_definition(&d, if yes { A } else { B }, BF);
        let q = collect(&mut g);
        stack(&mut g, q);
        assert_eq!(g.stack.len(), yes as usize);
        if yes {
            resolve(&mut g, true);
        }
        assert_eq!(g.counter_count(t, Plus), yes as u32);
    }
}
fn end_land(c: &Case) {
    let (mut g, s) = setup(c);
    g.set_summoning_sick(s);
    g.tap(s);
    end(&mut g, 1);
    resolve(&mut g, true);
    assert!(g.current_has_card_type(s, Land) && !g.current_has_card_type(s, Creature));
    assert!(!g.is_tapped(s));
    let a = compute_legal_actions(&g, A)
        .unwrap()
        .into_iter()
        .find(|a| matches!(a,LegalAction::ActivateManaAbility{source,..} if *source==s))
        .unwrap();
    act(&mut g, A, a, &mut Pay::default()).unwrap();
    assert_eq!(g.player(A).unwrap().mana_pool.blue, 1);
    next(&mut g);
    assert!(g.current_has_card_type(s, Land));
    next(&mut g);
    assert!(g.current_has_card_type(s, Creature));
}
fn skip(c: &Case) {
    for gone in [false, true] {
        let (mut g, s) = setup(c);
        let e = ability(&g, s, false, false);
        // Select the skip-turn program even when the tap-for-mana ability is present.
        let first = g
            .current_abilities(s)
            .unwrap()
            .iter()
            .filter(|a| matches!(a.kind, AbilityKind::Activated(_)))
            .count();
        let e = if first == 3 {
            let abilities = g.current_abilities(s).unwrap();
            let a = abilities
                .into_iter()
                .filter_map(|a| {
                    if let AbilityKind::Activated(t) = a.kind {
                        Some(t.effects)
                    } else {
                        None
                    }
                })
                .nth(1)
                .unwrap();
            StackEntry::ability(s, A, a)
        } else {
            e
        };
        g.push_to_stack(e);
        if gone {
            leave(&mut g, s, Zone::Hand);
        }
        resolve(&mut g, true);
        if !gone {
            assert_eq!(g.counter_count(s, CounterType::Eon), 1);
        }
        next(&mut g);
        assert_eq!(g.turn.active_player, B);
        next(&mut g);
        assert_eq!(g.turn.active_player, B);
    }
}
fn zirilan(c: &Case) {
    for back in [false, true] {
        let (mut g, s) = setup(c);
        let mut d = body();
        d.card.subtypes = vec![Subtype::Dragon];
        let x = g.create_object_from_definition(&d, A, Zone::Library);
        let k = g.object(x).unwrap().stable_id;
        let e = ability(&g, s, false, false);
        pop(&mut g, e);
        let t = g.find_object_by_stable_id(k).unwrap();
        assert!(g.battlefield.contains(&t));
        g.phase_out(t);
        if back {
            g.phase_in(t);
        }
        end(&mut g, 1);
        resolve(&mut g, true);
        let z = g.find_object_by_stable_id(k).unwrap();
        assert_eq!(
            g.object(z).unwrap().zone,
            if back { Zone::Exile } else { BF }
        );
    }
}
fn bear(c: &Case) {
    let (mut g, s) = setup(c);
    if c.id == 6100 {
        g.create_object_from_definition(&card(Land, 0), A, BF);
        let e = ability(&g, s, false, false);
        pop(&mut g, e);
        assert_eq!(g.current_power(s), Some(1));
        next(&mut g);
        g.create_object_from_definition(&card(Land, 0), A, BF);
        assert!(g.current_has_subtype(s, Subtype::Bear));
        assert_eq!(g.current_power(s), Some(2));
    } else {
        let t = creature(&mut g, "Target", 1, 2);
        let e = ability(&g, s, true, true).with_targets(vec![Target::Object(t)]);
        pop(&mut g, e);
        assert!(g.current_has_subtype(t, Subtype::Bear));
        leave(&mut g, s, Zone::Exile);
        next(&mut g);
        assert!(g.current_has_subtype(t, Subtype::Bear));
    }
}
fn permanent(c: &Case) {
    let mut g = game();
    let t = g.create_object_from_definition(&body(), B, BF);
    if c.id == 12839 {
        cast(&mut g, &c.def, vec![Target::Object(t)]);
        g.add_counters(t, Plus, 4).unwrap();
    } else {
        let s = g.create_object_from_definition(&c.def, A, BF);
        let e = ability(&g, s, c.id != 22284, true).with_targets(vec![Target::Object(t)]);
        if c.id == 36400 {
            leave(&mut g, s, Zone::Graveyard);
        }
        pop(&mut g, e);
        if c.id != 36400 {
            leave(&mut g, s, Zone::Exile);
        }
    }
    assert_eq!(g.current_controller(t), Some(A));
    next(&mut g);
    next(&mut g);
    assert_eq!(g.current_controller(t), Some(A));
}
fn type_change(c: &Case) {
    let mut g = game();
    let t = match c.id {
        64209 => {
            let x = g.create_object_from_definition(&body(), B, BF);
            let k = g.object(x).unwrap().stable_id;
            leave(&mut g, x, Zone::Graveyard);
            cast(&mut g, &c.def, vec![]);
            g.find_object_by_stable_id(k).unwrap()
        }
        53546 => {
            let x = g.create_object_from_definition(&c.def, A, BF);
            let k = g.object(x).unwrap().stable_id;
            g.add_counters(x, CounterType::MinusOneMinusOne, 1).unwrap();
            leave(&mut g, x, Zone::Graveyard);
            trigger(&mut g, x, 1);
            g.find_object_by_stable_id(k).unwrap()
        }
        _ => {
            let x = creature(&mut g, "Test", 1, 1);
            let s = g.create_object_from_definition(&c.def, A, BF);
            let e = ability(&g, s, true, false).with_targets(vec![Target::Object(x)]);
            pop(&mut g, e);
            x
        }
    };
    for _ in 0..2 {
        assert!(g.battlefield.contains(&t));
        match c.id {
            64209 => {
                assert!(g.current_has_card_type(t, Artifact));
                assert!(g.current_has_subtype(t, Subtype::Food));
                assert!(!g.current_has_card_type(t, Creature));
            }
            53546 => assert!(g.current_abilities(t).unwrap().is_empty()),
            _ => {
                assert!(g.current_has_subtype(t, Subtype::Lizard));
                assert_eq!(g.current_power(t), Some(4));
            }
        }
        next(&mut g);
    }
}
fn temporary(c: &Case) {
    let (mut g, s) = setup(c);
    let x = creature(&mut g, "Witness", 2, 4);
    if c.id == 12646 {
        let d = CardDefinitionBuilder::new(CardId::new(), "Flier")
            .card_types(vec![Creature])
            .power_toughness(PowerToughness::fixed(1, 2))
            .with_ability(Ability::static_ability(StaticAbility::flying()))
            .build();
        let y = g.create_object_from_definition(&d, A, BF);
        upkeep(&mut g, A, 1);
        leave(&mut g, s, Zone::Exile);
        leave(&mut g, y, Zone::Exile);
        assert!(g.current_has_static_ability_id(x, K::Flying));
        next(&mut g);
        assert!(!g.current_has_static_ability_id(x, K::Flying));
    } else if c.id == 71799 {
        let old = g.current_power(s).unwrap();
        let e = ability(&g, s, false, false);
        pop(&mut g, e);
        assert_eq!(g.current_power(s), Some(old - 1));
        let granted = |g: &GameState| {
            [K::Banding, K::Flying, K::FirstStrike, K::Trample]
                .into_iter()
                .any(|k| g.current_has_static_ability_id(s, k))
        };
        assert!(granted(&g));
        next(&mut g);
        assert!(!granted(&g));
        assert_eq!(g.current_power(s), Some(old));
    } else {
        let programs = g
            .current_abilities(s)
            .unwrap()
            .into_iter()
            .filter_map(|a| {
                if let AbilityKind::Activated(t) = a.kind {
                    Some(t.effects)
                } else {
                    None
                }
            })
            .nth(1)
            .unwrap();
        pop(&mut g, StackEntry::ability(s, A, programs));
        assert_eq!(g.counter_count(x, Plus), 1);
        g.remove_counters(x, Plus, 1, None, None).unwrap();
        assert!(g.current_has_static_ability_id(x, K::Vigilance));
        next(&mut g);
        assert!(!g.current_has_static_ability_id(x, K::Vigilance));
    }
}
fn blight(c: &Case) {
    let (mut g, s) = setup(c);
    let x = g.create_object_from_definition(&body(), B, BF);
    let y = g.create_object_from_definition(&body(), B, BF);
    assert!(g.attach_object_to_target(s, AttachmentTarget::Object(x)));
    end(&mut g, 0);
    next(&mut g);
    end(&mut g, 1);
    assert_eq!(g.stack[0].controller, B);
    resolve(&mut g, true);
    assert!(!g.battlefield.contains(&x));
    assert_eq!(
        g.object(s).unwrap().attached_to,
        Some(AttachmentTarget::Object(y))
    );
}
fn imp(c: &Case) {
    for attacked in [true, false] {
        let (mut g, s) = setup(c);
        g.turn.active_player = B;
        let x = g.create_object_from_definition(&body(), B, BF);
        g.remove_summoning_sickness(x);
        let e = ability(&g, s, false, false).with_targets(vec![Target::Object(x)]);
        pop(&mut g, e);
        leave(&mut g, s, Zone::Exile);
        if attacked {
            g.mark_creature_attacked_this_turn(x);
        }
        end(&mut g, 1);
        resolve(&mut g, true);
        assert_eq!(g.battlefield.contains(&x), attacked);
    }
}
fn damage_cleanup(c: &Case) {
    let (mut g, s) = setup(c);
    let x = g.create_token_object_from_definition(&body(), A, BF);
    assert_eq!(g.current_toughness(x), Some(6));
    pop(
        &mut g,
        StackEntry::ability(
            s,
            A,
            vec![Effect::deal_damage(4, ChooseSpec::SpecificObject(x))],
        ),
    );
    assert_eq!(g.damage_on(x), 4);
    ironsmith::turn::execute_cleanup_step(&mut g);
    assert_eq!(g.current_toughness(x), Some(6));
    assert_eq!(g.damage_on(x), 0);
    g.next_turn();
    ironsmith::apply_state_based_actions(&mut g).unwrap();
    assert_eq!(g.current_toughness(x), Some(2));
}
fn glory(c: &Case) {
    let mut g = game();
    let x = creature(&mut g, "Old", 2, 2);
    cast(&mut g, &c.def, vec![]);
    let y = creature(&mut g, "New", 2, 2);
    next(&mut g);
    assert_eq!(g.turn.active_player, A);
    end(&mut g, 1);
    g.stack.pop().unwrap();
    next(&mut g);
    assert!(g.current_has_static_ability_id(x, K::Indestructible));
    assert!(!g.current_has_static_ability_id(y, K::Indestructible));
}
fn avacyn(c: &Case) {
    for owner in [A, B] {
        let mut g = game();
        for d in &c.faces {
            g.register_linked_face_definition(d);
        }
        g.turn.active_player = owner;
        let s = g.create_object_from_definition(&c.def, A, BF);
        let x = creature(&mut g, "Witness", 2, 2);
        leave(&mut g, x, Zone::Graveyard);
        trigger(&mut g, s, 1);
        assert!(!g.is_transformed_permanent(s));
        next(&mut g);
        let p = g.turn.active_player;
        upkeep(&mut g, p, 1);
        assert!(g.is_transformed_permanent(s));
    }
}
fn argosy(c: &Case) {
    let (mut g, s) = setup(c);
    let x = creature(&mut g, "Crew", 2, 2);
    let k = g.object(x).unwrap().stable_id;
    activate(&mut g, A, s);
    assert!(g.is_tapped(x));
    let q = attack(&mut g, s, A);
    stack(&mut g, q);
    assert_eq!(g.stack.len(), 1);
    resolve(&mut g, true);
    g.combat = None;
    assert_eq!(g.exile.len(), 1);
    leave(&mut g, s, Zone::Graveyard);
    end(&mut g, 1);
    resolve(&mut g, true);
    let t = g.find_object_by_stable_id(k).unwrap();
    assert!(g.battlefield.contains(&t) && g.is_tapped(t));
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "cleanup" => cleanup(c),
        "cast_window" => cast_window(c),
        "orrery" => orrery(c),
        "phoenix" => phoenix(c),
        "recur" => recur(c),
        "shift" => shift(c),
        "raid" => raid(c),
        "skitter" => skitter(c),
        "lander" => lander(c),
        "hazezon" => hazezon(c),
        "late_entry" => late_entry(c),
        "copied" => copied(c),
        "simultaneous" => simultaneous(c),
        "counts" => counts(c),
        "checked" => checked(c),
        "every" => every(c),
        "beast" => beast(c),
        "end_land" => end_land(c),
        "skip" => skip(c),
        "zirilan" => zirilan(c),
        "bear" => bear(c),
        "permanent" => permanent(c),
        "type_change" => type_change(c),
        "temporary" => temporary(c),
        "blight" => blight(c),
        "imp" => imp(c),
        "damage_cleanup" => damage_cleanup(c),
        "glory" => glory(c),
        "avacyn" => avacyn(c),
        "argosy" => argosy(c),
        _ => unreachable!(),
    }
}
