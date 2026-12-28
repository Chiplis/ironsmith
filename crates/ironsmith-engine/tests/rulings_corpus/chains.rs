//! Follow the actual copy through each change of controller, and check
//! priority at the boundary between two stack entries.
use super::myriad::{act, fund};
use super::*;
use Target::{Object as O, Player as P};
use Zone::{Battlefield as BF, Exile, Graveyard as GY, Hand, Library};
use ironsmith::{
    AbilityKind, ChooseSpec, ColorSet, DecisionMaker, Effect, LegalAction, ManaCost, ObjectFilter,
    PlayerFilter, PriorityLoopState, PriorityResponse, StackEntry, Step, Subtype, Target,
    TriggerQueue, TurnAction, TurnRunner, TurnRunnerState,
    decision::{GameProgress, SelectFirstDecisionMaker as First},
    decisions::context::{BooleanContext, DecisionContext, SelectObjectsContext, TargetsContext},
    events::{DamageEvent, DamageTarget, EventCause},
    game_loop::{
        apply_decision_context_with_dm, apply_priority_response_with_dm, build_target_assignments,
        check_and_apply_sbas, extract_target_requirements_from_program_with_modes as reqs,
        put_triggers_on_stack_with_dm, resolve_stack_entry_with, try_drain_pending_trigger_events,
    },
    triggers::Trigger,
};
const C: PlayerId = PlayerId(2);
const PLUS: CounterType = CounterType::PlusOnePlusOne;
fn table() -> GameState {
    let mut g = GameState::new(vec!["A".into(), "B".into(), "C".into()], 20);
    g.turn.active_player = A;
    g.turn.priority_player = Some(A);
    g.turn.turn_number = 2;
    g.turn.phase = Phase::FirstMain;
    g.turn.step = None;
    g
}
fn body(name: &str, n: u32) -> CardDefinitionBuilder {
    CardDefinitionBuilder::new(CardId::new(), name)
        .card_types(vec![CardType::Creature])
        .mana_cost(ManaCost::from_generic(n))
        .power_toughness(PowerToughness::fixed(2, 12))
}
fn card(g: &mut GameState, p: PlayerId, z: Zone) -> ObjectId {
    g.create_object_from_definition(&body("Probe", 2).build(), p, z)
}
fn fill(g: &mut GameState, p: PlayerId, z: Zone, n: usize) {
    for _ in 0..n {
        card(g, p, z);
    }
}
fn land(g: &mut GameState, p: PlayerId, z: Zone) -> ObjectId {
    let d = CardDefinitionBuilder::new(CardId::new(), "Site")
        .card_types(vec![CardType::Land])
        .build();
    g.create_object_from_definition(&d, p, z)
}
fn real(n: &str) -> CardDefinition {
    subject(&json!({"route":n.to_lowercase().replace(' ',"-"),"faces":[n]})).remove(0)
}
fn life(g: &GameState, p: PlayerId) -> i32 {
    g.player(p).unwrap().life
}
fn hand(g: &GameState, p: PlayerId) -> usize {
    g.player(p).unwrap().hand.len()
}
fn refresh(g: &mut GameState) {
    g.refresh_continuous_state().unwrap();
}
fn spell(g: &mut GameState, d: &CardDefinition, p: PlayerId, ts: Vec<Target>) -> ObjectId {
    let id = g.create_object_from_definition(d, p, Zone::Stack);
    let mut e = StackEntry::new(id, p).with_targets(ts);
    let r = reqs(g, d.spell_effect.as_ref().unwrap(), p, Some(id), None);
    if !r.is_empty() {
        e.target_assignments = build_target_assignments(&r, &e.targets, 0).unwrap();
    }
    let t = e.target_id();
    g.push_to_stack(e);
    t
}
fn program(g: &GameState, id: ObjectId, active: bool) -> StackEntry {
    let (i, p) = g
        .current_abilities(id)
        .unwrap()
        .into_iter()
        .enumerate()
        .find_map(|(i, a)| match a.kind {
            AbilityKind::Activated(t) if active => Some((i, t.effects)),
            AbilityKind::Triggered(t) if !active => Some((i, t.effects)),
            _ => None,
        })
        .unwrap();
    let o = g.object(id).unwrap();
    StackEntry::ability(id, A, p)
        .with_ability_index(i)
        .with_source_info(o.stable_id, o.name.to_string())
}
fn drain(g: &mut GameState) -> TriggerQueue {
    let mut q = TriggerQueue::new();
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    q
}
fn observer(g: &mut GameState, t: Trigger) -> ObjectId {
    let d = body("Watch", 1)
        .with_trigger(t, vec![Effect::gain_life(1)])
        .build();
    g.create_object_from_definition(&d, A, BF)
}
#[derive(Default)]
struct Script {
    yes: bool,
    keep: bool,
    offered: Vec<PlayerId>,
    new: Vec<Target>,
    pick: Option<ObjectId>,
    limit: Option<usize>,
    taken: usize,
    damage: Option<ObjectId>,
    order: Vec<PlayerId>,
    explosion: bool,
    reverse: bool,
}
impl DecisionMaker for Script {
    fn decide_boolean(&mut self, g: &GameState, c: &BooleanContext) -> bool {
        assert!(self.offered.len() < 30, "offer repeated without progress");
        if self.explosion {
            assert_eq!(hand(g, A), 1);
            assert_eq!(hand(g, B), 0);
            assert_eq!(hand(g, C), 0);
        }
        if let Some(x) = self.damage {
            assert!(g.battlefield.contains(&x));
            assert_eq!(g.damage_on(x), 2 * (1 + self.offered.len() as u32));
        }
        self.offered.push(c.player);
        if self.damage.is_some() && self.offered.len() >= 3 {
            return false;
        }
        let answer = self.yes && c.can_accept && (!self.keep || self.offered.len() == 1);
        if let Some(n) = self.limit {
            return answer && self.taken < n;
        }
        answer
    }
    fn decide_targets(&mut self, g: &GameState, c: &TargetsContext) -> Vec<Target> {
        self.order.push(c.player);
        if self.new.is_empty() {
            return if self.keep {
                vec![]
            } else {
                First.decide_targets(g, c)
            };
        }
        let mut out = vec![];
        for r in &c.requirements {
            let mut xs = self
                .new
                .iter()
                .copied()
                .filter(|t| r.legal_targets.contains(t) && !out.contains(t))
                .take(r.max_targets.unwrap_or(10))
                .collect::<Vec<_>>();
            out.append(&mut xs);
        }
        out
    }
    fn decide_objects(&mut self, g: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
        if let Some(x) = self.pick {
            if c.candidates.iter().any(|o| o.legal && o.id == x) {
                return vec![x];
            }
        }
        if self.limit.is_some_and(|n| self.taken >= n) && c.min == 0 {
            return vec![];
        }
        if self.yes
            && let Some(o) = c.candidates.iter().find(|o| o.legal)
        {
            self.taken += 1;
            return vec![o.id];
        }
        First.decide_objects(g, c)
    }
    fn decide_order(
        &mut self,
        _: &GameState,
        c: &ironsmith::decisions::context::OrderContext,
    ) -> Vec<ObjectId> {
        let mut ids = c.items.iter().map(|(id, _)| *id).collect::<Vec<_>>();
        if self.reverse {
            ids.reverse()
        }
        ids
    }
}
fn yes() -> Script {
    Script {
        yes: true,
        ..Default::default()
    }
}
fn resolve(g: &mut GameState, dm: &mut Script) {
    resolve_stack_entry_with(g, dm).unwrap().expect_complete();
    refresh(g);
}
fn pop(g: &mut GameState) {
    resolve(g, &mut Script::default())
}
fn brawl(c: &Case) {
    let mut g = if c.id == 5337 { game() } else { table() };
    let a = card(&mut g, A, BF);
    let b = card(&mut g, B, BF);
    let z = if c.id == 5337 { a } else { card(&mut g, C, BF) };
    let old = vec![O(a), O(b)];
    spell(&mut g, &c.def, A, old.clone());
    if matches!(c.id, 5334 | 5335) {
        g.move_object_by_effect(a, Exile).unwrap();
    }
    if c.id == 5334 {
        g.move_object_by_effect(b, Exile).unwrap();
    }
    let mut dm = Script {
        keep: c.id == 5336,
        new: if c.id == 5336 {
            vec![]
        } else {
            vec![O(b), O(z)]
        },
        ..yes()
    };
    resolve(&mut g, &mut dm);
    if c.id == 5334 {
        assert!(g.stack.is_empty() && dm.offered.is_empty());
        return;
    }
    assert_eq!(g.damage_on(b), if c.id == 5335 { 0 } else { 2 });
    assert_eq!(g.stack.len(), 1);
    assert_eq!(g.stack[0].controller, B);
    assert_eq!(
        g.stack[0].targets,
        if c.id == 5336 { old } else { vec![O(b), O(z)] }
    );
    if c.id == 5333 {
        let mut next = Script {
            new: vec![O(z), O(a)],
            ..yes()
        };
        resolve(&mut g, &mut next);
        assert_eq!(g.stack.len(), 1);
        assert_eq!(g.stack[0].controller, C);
        assert_eq!(g.stack[0].targets, [O(z), O(a)]);
        pop(&mut g);
        assert_eq!([a, b, z].map(|id| g.damage_on(id)), [4, 4, 4]);
    } else {
        let mut last = Script::default();
        resolve(&mut g, &mut last);
        if c.id == 5336 {
            assert_eq!(g.damage_on(b), 2);
            assert!(last.offered.is_empty());
        } else {
            assert_eq!(g.damage_on(z), if c.id == 5337 { 4 } else { 2 });
        }
    }
    assert!(g.stack.is_empty());
}
fn string(c: &Case) {
    let mut g = table();
    let xs = [B, C, A].map(|p| card(&mut g, p, BF));
    let w = observer(&mut g, Trigger::spell_cast(None, PlayerFilter::Any));
    g.player_mut(B).unwrap().mana_pool.blue = 4;
    g.player_mut(C).unwrap().mana_pool.blue = 2;
    spell(&mut g, &c.def, A, vec![O(xs[0])]);
    if c.id == 63358 {
        g.move_object_by_effect(xs[0], Exile).unwrap();
    }
    for i in 0..2 {
        let mut dm = Script {
            new: vec![O(xs[i + 1])],
            ..yes()
        };
        resolve(&mut g, &mut dm);
        if c.id == 63358 {
            assert!(g.stack.is_empty() && dm.offered.is_empty());
            assert_eq!(g.player(B).unwrap().mana_pool.blue, 4);
            return;
        }
        let p = [B, C][i];
        assert_eq!(hand(&g, p), 1);
        assert_eq!(g.stack.len(), 1);
        assert_eq!(g.stack[0].controller, p);
        assert_eq!(g.stack[0].targets, [O(xs[i + 1])]);
        assert_eq!(
            g.player(p).unwrap().mana_pool.blue,
            if i == 0 { 2 } else { 0 }
        );
        assert!(!drain(&mut g).entries.iter().any(|e| e.source == w));
    }
    pop(&mut g);
    assert!(g.stack.is_empty());
    assert_eq!(hand(&g, A), 1);
}
fn action(g: &GameState, p: PlayerId, id: ObjectId) -> Option<LegalAction> {
    ironsmith::compute_legal_actions(g, p)
        .unwrap()
        .into_iter()
        .find(|a| matches!(a,LegalAction::ActivateAbility{source,..}if *source==id))
}
fn cast(g: &GameState, p: PlayerId, id: ObjectId) -> Option<LegalAction> {
    ironsmith::compute_legal_actions(g, p)
        .unwrap()
        .into_iter()
        .find(|a| matches!(a,LegalAction::CastSpell{spell_id,..}if *spell_id==id))
}
fn pass(g: &mut GameState, dm: &mut Script) {
    let mut s = PriorityLoopState::new(g.players_in_game());
    let mut q = TriggerQueue::new();
    for _ in 0..g.players_in_game() {
        let mut out = apply_priority_response_with_dm(
            g,
            &mut q,
            &mut s,
            &PriorityResponse::PriorityAction(LegalAction::PassPriority),
            dm,
        )
        .unwrap();
        for _ in 0..12 {
            let GameProgress::NeedsDecisionCtx(ctx) = out else {
                break;
            };
            if matches!(&ctx, DecisionContext::Priority(_)) {
                break;
            }
            out = apply_decision_context_with_dm(g, &mut q, &mut s, &ctx, dm).unwrap();
        }
    }
}
fn storm(c: &Case) {
    let mut g = table();
    let who = if c.id == 38912 { B } else { A };
    let mut target = P(C);
    let id = g.create_object_from_definition(&c.def, who, Hand);
    let stable = g.object(id).unwrap().stable_id;
    if c.id == 38915 {
        target = O(card(&mut g, C, BF));
    }
    for p in [A, B, C] {
        land(&mut g, p, Hand);
    }
    g.turn.priority_player = Some(who);
    assert!(action(&g, who, id).is_none());
    g.player_mut(who).unwrap().mana_pool.red = 3;
    let a = cast(&g, who, id).expect("cast Lightning Storm");
    act(
        &mut g,
        who,
        a,
        &mut Script {
            new: vec![target],
            ..yes()
        },
    )
    .unwrap();
    let x = g.find_object_by_stable_id(stable).unwrap();
    assert_eq!(g.stack.len(), 1);
    assert_eq!(g.stack[0].targets, [target]);
    assert_eq!(g.turn.priority_player, Some(who));
    if c.id == 38916 {
        assert!(action(&g, who, x).is_some());
        let mut declined = g.clone();
        pass(&mut declined, &mut Script::default());
        assert!(declined.stack.is_empty());
        assert_eq!(life(&declined, C), 17);
    }
    if c.id == 38913 {
        for p in [A, B, C] {
            let mut h = g.clone();
            h.turn.priority_player = Some(p);
            assert!(action(&h, p, x).is_some(), "seat {p:?}");
        }
    }
    let by = if c.id == 38913 { C } else { who };
    g.turn.priority_player = Some(by);
    let a = action(&g, by, x).expect("discard a land on the stack");
    act(&mut g, by, a, &mut yes()).unwrap();
    assert_eq!(g.stack.len(), 2);
    assert!(g.stack[1].is_ability);
    assert_eq!(g.counter_count(x, CounterType::Charge), 0);
    if c.id == 38915 {
        let O(t) = target else { unreachable!() };
        g.move_object_by_effect(t, Exile).unwrap();
        for p in [A, B, C] {
            g.create_object_from_definition(&real("Ivory Mask"), p, BF);
        }
        refresh(&mut g);
    }
    pass(&mut g, &mut Script::default());
    assert_eq!(g.stack.len(), 1);
    assert_eq!(g.stack[0].targets, [target]);
    assert_eq!(g.turn.priority_player, Some(A));
    assert_eq!(g.counter_count(x, CounterType::Charge), 2);
    pass(&mut g, &mut Script::default());
    assert!(g.stack.is_empty());
    let y = g.find_object_by_stable_id(stable).unwrap();
    assert_eq!(g.object(y).unwrap().zone, GY);
    assert_eq!(g.counter_count(y, CounterType::Charge), 0);
    assert_eq!(life(&g, C), if c.id == 38915 { 20 } else { 15 });
    assert!(action(&g, who, y).is_none());
}
fn boon(name: &str, n: i32) -> CardDefinition {
    CardDefinitionBuilder::new(CardId::new(), name)
        .card_types(vec![CardType::Instant])
        .mana_cost(ManaCost::from_generic(1))
        .with_spell_effect(vec![Effect::gain_life(n)])
        .build()
}
fn copy(c: &Case) {
    for flag in [false, true] {
        let mut g = table();
        if c.id == 9818 {
            let x = g.create_object_from_definition(&c.def, A, Hand);
            fund(&mut g, "2uu");
            fill(&mut g, B, Library, 9);
            let a = cast(&g, A, x).unwrap();
            act(
                &mut g,
                A,
                a,
                &mut Script {
                    new: vec![P(B)],
                    ..yes()
                },
            )
            .unwrap();
            let t = g.stack[0].target_id();
            let src = g.new_object_id();
            g.push_to_stack(StackEntry::ability(
                src,
                A,
                vec![Effect::copy_spell(ChooseSpec::SpecificObject(t))],
            ));
            pop(&mut g);
            assert_eq!(g.stack.len(), 2);
            pop(&mut g);
            assert_eq!(hand(&g, B), 1);
            assert_eq!(g.player(B).unwrap().graveyard.len(), 3);
            pop(&mut g);
            assert_eq!(hand(&g, B), 3);
            continue;
        }
        let w = observer(&mut g, Trigger::spell_cast(None, PlayerFilter::Any));
        if c.id == 53681 {
            let p = if flag { B } else { C };
            let a = spell(&mut g, &boon("Life", 3), p, vec![]);
            spell(&mut g, &c.def, A, vec![O(a)]);
            pop(&mut g);
            pop(&mut g);
            assert_eq!(life(&g, A), 23);
            assert_eq!(life(&g, p), 20);
            pop(&mut g);
            assert_eq!(life(&g, p), 23);
            continue;
        }
        if matches!(c.id, 17395..=17397) {
            let a = spell(&mut g, &boon("First", 2), B, vec![]);
            let b = spell(&mut g, &boon("Second", 3), C, vec![]);
            let ts = if flag {
                vec![O(b), O(a)]
            } else {
                vec![O(a), O(b)]
            };
            spell(&mut g, &c.def, A, ts);
            resolve(&mut g, &mut Script::default());
            assert_eq!(g.stack.len(), 4);
            assert!(!drain(&mut g).entries.iter().any(|e| e.source == w));
            assert!(g.stack[2..].iter().all(|e| e.controller == A));
            pop(&mut g);
            let gain = life(&g, A) - 20;
            assert!([2, 3].contains(&gain));
            pop(&mut g);
            assert_eq!(life(&g, A), 25);
            if c.id == 17396 {
                assert_eq!(gain, if flag { 2 } else { 3 });
            }
            continue;
        }
        let original = if c.id == 65904 {
            let d = CardDefinitionBuilder::new(CardId::new(), "Time")
                .card_types(vec![CardType::Sorcery])
                .with_spell_effect(vec![Effect::extra_turn()])
                .build();
            spell(&mut g, &d, B, vec![])
        } else if c.id == 65900 {
            spell(&mut g, &real("Lightning Bolt"), B, vec![P(C)])
        } else {
            spell(&mut g, &boon("Life", 1), B, vec![])
        };
        spell(&mut g, &c.def, A, vec![O(original)]);
        let mut dm = if c.id == 65900 {
            Script {
                new: vec![P(A)],
                ..yes()
            }
        } else if flag {
            yes()
        } else {
            Script::default()
        };
        resolve(&mut g, &mut dm);
        assert!(!drain(&mut g).entries.iter().any(|e| e.source == w));
        if c.id == 65900 {
            assert_eq!(g.stack[0].targets, [P(C)]);
            assert_eq!(g.stack.len(), 6);
            assert!(g.stack.iter().skip(1).all(|e| e.targets == [P(A)]));
            continue;
        }
        let expected = if flag {
            vec![B, B, C, A, A, A]
        } else {
            vec![B, A]
        };
        assert_eq!(
            g.stack.iter().map(|e| e.controller).collect::<Vec<_>>(),
            expected
        );
        for &p in expected.iter().rev() {
            let before = life(&g, p);
            pop(&mut g);
            if c.id == 65904 {
                assert_eq!(g.turn_store.extra_turns.last(), Some(&p));
            } else {
                assert_eq!(life(&g, p), before + 1);
            }
        }
        if c.id == 65904 {
            assert_eq!(
                g.turn_store
                    .extra_turns
                    .iter()
                    .rev()
                    .copied()
                    .collect::<Vec<_>>(),
                expected
            );
        }
    }
}
fn mill(c: &Case) {
    for run in [false, true] {
        let mut g = game();
        let x = g.create_object_from_definition(&c.def, A, BF);
        if c.id == 56494 {
            for i in (0..16).rev() {
                let n = if run && i < 8 && i % 4 == 1 { i - 1 } else { i };
                g.create_object_from_definition(&body(&format!("Name {n}"), 1).build(), B, Library);
            }
            let event = ironsmith::TriggerEvent::new_with_provenance(
                DamageEvent::with_cause(
                    x,
                    DamageTarget::Player(B),
                    1,
                    true,
                    EventCause::combat_damage(x),
                ),
                Default::default(),
            );
            let e = program(&g, x, false).with_triggering_event(event);
            g.push_to_stack(e);
            pop(&mut g);
            assert_eq!(g.exile.len(), if run { 12 } else { 4 });
        } else {
            for i in (0..8).rev() {
                let mut d = body("Mill", 1);
                if run && i < 6 {
                    d = d.color_indicator(if i % 2 == 0 {
                        ColorSet::BLUE.union(ColorSet::GREEN)
                    } else {
                        ColorSet::GREEN
                    });
                    if i == 5 && c.id == 61533 {
                        d = d.card_types(vec![CardType::Land]);
                    }
                }
                g.create_object_from_definition(&d.build(), B, Library);
            }
            g.push_to_stack(program(&g, x, c.id == 28860).with_targets(vec![P(B)]));
            pop(&mut g);
            assert_eq!(
                g.player(B).unwrap().graveyard.len(),
                if !run {
                    2
                } else if c.id == 61533 {
                    6
                } else {
                    8
                }
            );
        }
    }
}
fn repeat(c: &Case) {
    let mut g = game();
    let x = if matches!(c.id, 36791..=36795) {
        spell(&mut g, &c.def, A, vec![])
    } else {
        g.create_object_from_definition(&c.def, A, BF)
    };
    match c.id {
        14516 | 14517 => {
            let w = observer(
                &mut g,
                Trigger::enters_battlefield(ObjectFilter::land(), None),
            );
            land(&mut g, A, BF);
            for _ in 0..4 {
                land(&mut g, A, Hand);
            }
            fill(&mut g, A, Library, 4);
            let _ = drain(&mut g);
            g.push_to_stack(program(&g, x, false));
            let mut dm = Script {
                limit: Some(2),
                ..yes()
            };
            resolve(&mut g, &mut dm);
            assert_eq!(g.player(A).unwrap().library.len(), 2);
            assert_eq!(hand(&g, A), 4);
            assert_eq!(
                g.battlefield.iter().filter(|&&id| g.is_tapped(id)).count(),
                2
            );
            assert!(g.stack.is_empty());
            assert_eq!(
                drain(&mut g)
                    .entries
                    .iter()
                    .filter(|t| t.source == w)
                    .count(),
                2
            );
        }
        76807 => {
            let paid = card(&mut g, A, BF);
            let spare = card(&mut g, A, BF);
            for _ in 0..7 {
                land(&mut g, A, BF);
            }
            for _ in 0..3 {
                land(&mut g, A, Library);
            }
            g.remove_summoning_sickness(x);
            let a = action(&g, A, x).unwrap();
            act(
                &mut g,
                A,
                a,
                &mut Script {
                    pick: Some(paid),
                    ..yes()
                },
            )
            .unwrap();
            assert!(!g.battlefield.contains(&paid));
            resolve(&mut g, &mut yes());
            assert!(g.battlefield.contains(&spare));
            assert_eq!(g.player(A).unwrap().graveyard.len(), 1);
            assert_eq!(g.player(A).unwrap().library.len(), 1);
            assert_eq!(
                g.battlefield
                    .iter()
                    .filter(|&&id| g.object_has_card_type(id, CardType::Land) && g.is_tapped(id))
                    .count(),
                2
            );
        }
        20789 => {
            let y = g.create_object_from_definition(&c.def, A, BF);
            let src = g.new_object_id();
            g.push_to_stack(StackEntry::ability(
                src,
                A,
                vec![Effect::put_counters(
                    CounterType::PlusOnePlusOne,
                    1,
                    ChooseSpec::SpecificObject(x),
                )],
            ));
            pop(&mut g);
            for (i, next) in [y, x, y, x].into_iter().enumerate() {
                let mut q = drain(&mut g);
                assert_eq!(q.entries.len(), 1);
                assert_eq!(q.entries[0].source, next);
                put_triggers_on_stack_with_dm(&mut g, &mut q, &mut First).unwrap();
                resolve(
                    &mut g,
                    &mut Script {
                        yes: i != 3,
                        ..Default::default()
                    },
                );
            }
            assert!(drain(&mut g).entries.is_empty());
            assert_eq!([x, y].map(|id| g.counter_count(id, PLUS)), [2, 2]);
        }
        _ => {
            let y = creature(&mut g, "Fragile", 2, 2);
            fill(&mut g, A, Hand, 3);
            let regen = matches!(c.id, 36792 | 36794);
            if regen {
                // Use an actual replacement effect. Incrementing the shield count
                // alone does not install the destruction replacement.
                spell(&mut g, &real("Regenerate"), A, vec![O(y)]);
                pop(&mut g);
            }
            let mut dm = Script {
                damage: Some(y),
                ..yes()
            };
            resolve(&mut g, &mut dm);
            assert!(dm.offered.len() >= 2);
            assert_eq!(g.damage_on(y), 6);
            assert_eq!(hand(&g, A), 0);
            check_and_apply_sbas(&mut g, &mut TriggerQueue::new()).unwrap();
            assert_eq!(g.battlefield.contains(&y), regen);
            if regen {
                assert!(g.is_tapped(y));
                assert_eq!(g.regeneration_shield_count(y), 0);
                assert_eq!(g.damage_on(y), 0);
            }
        }
    }
}
fn cleanup(c: &Case) {
    let mut g = game();
    let x = g.create_object_from_definition(&c.def, A, BF);
    if c.id == 42066 && g.counter_count(x, CounterType::Hour) == 0 {
        g.add_counters(x, CounterType::Hour, 7).unwrap();
    }
    let y = card(&mut g, B, BF);
    fill(&mut g, A, Hand, 8);
    fill(&mut g, A, Library, 4);
    refresh(&mut g);
    g.turn.phase = Phase::Ending;
    g.turn.step = Some(Step::End);
    let mut r = TurnRunner::from_state_for_sync(TurnRunnerState::CleanupDiscard);
    let mut q = TriggerQueue::new();
    let TurnAction::Decision(DecisionContext::SelectObjects(ctx)) =
        r.advance(&mut g, &mut q).unwrap()
    else {
        panic!("discard to seven")
    };
    assert_eq!(ctx.min, 1);
    r.respond_discard(vec![ctx.candidates[0].id]);
    for _ in 0..8 {
        match r.advance(&mut g, &mut q).unwrap() {
            TurnAction::Continue => (),
            TurnAction::RunPriority => break,
            _ => panic!("cleanup did not reach priority"),
        }
    }
    assert!(matches!(
        r.state(),
        TurnRunnerState::CleanupRecursivePriority
    ));
    assert_eq!(q.entries.len(), 1);
    assert_eq!(q.entries[0].source, x);
    put_triggers_on_stack_with_dm(&mut g, &mut q, &mut First).unwrap();
    assert_eq!(g.stack.len(), 1);
    pop(&mut g);
    match c.id {
        3147 => assert_eq!(g.counter_count(y, CounterType::MinusOneMinusOne), 1),
        42066 => assert_eq!(life(&g, A), 19),
        53921 => assert_eq!(hand(&g, A), 8),
        _ => assert_eq!(hand(&g, A), 7),
    }
    assert!(matches!(
        r.advance(&mut g, &mut q).unwrap(),
        TurnAction::Continue
    ));
    assert!(matches!(
        r.state(),
        TurnRunnerState::CleanupRecursiveDiscard
    ));
    if c.id == 53921 {
        assert!(matches!(
            r.advance(&mut g, &mut q).unwrap(),
            TurnAction::Decision(DecisionContext::SelectObjects(_))
        ));
    }
}
fn priority(c: &Case) {
    let mut g = game();
    if c.id == 68316 {
        let d = CardDefinitionBuilder::new(CardId::new(), "Black spell")
            .card_types(vec![CardType::Instant])
            .color_indicator(ColorSet::BLACK)
            .with_spell_effect(vec![Effect::gain_life(1)])
            .build();
        let id = spell(&mut g, &d, B, vec![]);
        let x = g.create_object_from_definition(&c.def, A, BF);
        g.player_mut(B).unwrap().mana_pool.black = 2;
        for remaining in [1, 0] {
            g.turn.priority_player = Some(A);
            fund(&mut g, "1b");
            let a = action(&g, A, x).unwrap();
            act(
                &mut g,
                A,
                a,
                &mut Script {
                    new: vec![O(id)],
                    ..yes()
                },
            )
            .unwrap();
            resolve(&mut g, &mut yes());
            assert_eq!(g.stack.len(), 1);
            assert_eq!(g.player(B).unwrap().mana_pool.black, remaining);
        }
        g.turn.priority_player = Some(A);
        fund(&mut g, "1b");
        let a = action(&g, A, x).unwrap();
        act(
            &mut g,
            A,
            a,
            &mut Script {
                new: vec![O(id)],
                ..yes()
            },
        )
        .unwrap();
        pop(&mut g);
        assert!(g.stack.is_empty());
        return;
    }
    let d = body("Probe Dragon", 1)
        .subtypes(vec![Subtype::Dragon])
        .build();
    card(&mut g, A, BF);
    let t = g.create_object_from_definition(&d, A, Hand);
    let id = g.create_object_from_definition(&c.def, A, Zone::Stack);
    g.push_to_stack(StackEntry::new(id, A));
    g.turn.priority_player = Some(B);
    assert!(cast(&g, A, t).is_none());
    pass(&mut g, &mut Script::default());
    assert_eq!(g.turn.priority_player, Some(A));
    assert!(g.stack.is_empty());
    let a = cast(&g, A, t).expect("active player may cast Dragon before an opponent acts");
    if matches!(c.id, 18084 | 46753 | 46757) {
        let mut h = g.clone();
        h.turn.phase = Phase::Combat;
        h.turn.step = Some(Step::BeginCombat);
        assert!(cast(&h, A, t).is_none());
        let mut h = g.clone();
        h.turn.active_player = B;
        assert!(cast(&h, A, t).is_none());
    }
    act(&mut g, A, a, &mut Script::default()).unwrap();
    assert_eq!(g.stack.len(), 1);
}
fn turnorder(c: &Case) {
    let mut g = table();
    if c.id == 22090 {
        for p in [A, B, C] {
            fill(&mut g, p, Library, 2);
        }
        spell(&mut g, &c.def, A, vec![]);
        assert!(g.stack[0].targets.is_empty());
        let mut dm = Script {
            explosion: true,
            ..yes()
        };
        resolve(&mut g, &mut dm);
        assert_eq!(dm.offered, [B, C]);
        assert_eq!([A, B, C].map(|p| hand(&g, p)), [1, 1, 1]);
        let mut q = drain(&mut g);
        put_triggers_on_stack_with_dm(&mut g, &mut q, &mut First).unwrap();
        assert_eq!(g.stack.len(), 3);
        for e in g.stack.iter() {
            assert!(matches!(e.targets.as_slice(),[Target::Player(p)] if *p==B||*p==C));
        }
    } else {
        let w = observer(
            &mut g,
            Trigger::deals_damage_to_player(ObjectFilter::default(), PlayerFilter::Any),
        );
        for n in [3, 2, 1] {
            g.create_object_from_definition(&body("Card", n).build(), A, Library);
        }
        spell(&mut g, &c.def, A, vec![P(C), P(B), P(A)]);
        pop(&mut g);
        assert_eq!([A, B, C].map(|p| life(&g, p)), [19, 18, 17]);
        assert!(g.stack.is_empty());
        if c.id == 61050 {
            assert_eq!(
                drain(&mut g)
                    .entries
                    .iter()
                    .filter(|e| e.source == w)
                    .count(),
                3
            );
        }
    }
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "brawl" => brawl(c),
        "storm" => storm(c),
        "string" => string(c),
        "copy" => copy(c),
        "mill" => mill(c),
        "repeat" => repeat(c),
        "cleanup" => cleanup(c),
        "priority" => priority(c),
        "turnorder" => turnorder(c),
        _ => unreachable!(),
    }
}
