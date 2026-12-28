//! Damage remembered through zone changes, combat, end steps, and intervening life gain.
use super::myriad::fund;
use super::*;
use ironsmith::{
    AttackTarget, AttackerInfo,
    CardType::*,
    ChooseSpec, CombatState, DecisionMaker, Effect, LegalAction, StackEntry, StaticAbility, Step,
    Subtype, Target, TriggerEvent, TriggerQueue, Until, check_triggers, compute_legal_actions,
    continuous::{ContinuousEffect, EffectTarget, Modification},
    decision::SelectFirstDecisionMaker,
    decisions::context::{BooleanContext, SelectObjectsContext, TargetsContext},
    events::BeginningOfPostcombatMainPhaseEvent,
    game_loop::{
        check_and_apply_sbas, execute_combat_damage_step, generate_and_queue_step_triggers,
        put_triggers_on_stack_with_dm, queue_combat_damage_triggers, resolve_stack_entry_with,
        try_drain_pending_trigger_events,
    },
    object::AttachmentTarget,
};
fn resolve(g: &mut GameState, e: StackEntry) {
    g.push_to_stack(e);
    resolve_stack_entry_with(g, &mut SelectFirstDecisionMaker)
        .unwrap()
        .expect_complete();
}
fn effect(g: &mut GameState, id: ObjectId, e: Effect) {
    let p = g.current_controller(id).unwrap();
    resolve(g, StackEntry::ability(id, p, vec![e]));
}
fn combat(id: ObjectId) -> CombatState {
    let mut t = CombatState::default();
    t.attackers.push(AttackerInfo {
        creature: id,
        target: AttackTarget::Player(B),
    });
    t
}
const C: PlayerId = PlayerId(2);
fn table(team: bool) -> GameState {
    let mut g = GameState::new(vec!["A".into(), "B".into(), "C".into(), "D".into()], 20);
    if team {
        g.enable_two_headed_giant(vec![vec![A, B], vec![C, PlayerId(3)]])
            .unwrap();
    }
    g.turn.active_player = A;
    g.turn.priority_player = Some(A);
    g.turn.turn_number = 2;
    g.turn.phase = Phase::FirstMain;
    g.turn.step = None;
    g
}
fn plain() -> CardDefinition {
    CardDefinitionBuilder::new(CardId::new(), "Test vampire")
        .card_types(vec![CardType::Creature])
        .subtypes(vec![Subtype::Vampire])
        .power_toughness(PowerToughness::fixed(2, 6))
        .build()
}
fn named(n: &str, r: &str) -> CardDefinition {
    super::subject(&serde_json::json!({"route":r,"faces":[n]})).remove(0)
}
fn put(g: &mut GameState, d: &CardDefinition, p: PlayerId) -> ObjectId {
    g.create_object_from_definition(d, p, Zone::Battlefield)
}
fn act(g: &mut GameState, p: PlayerId, effects: Vec<Effect>) {
    let src = g.create_object_from_definition(&plain(), p, Zone::Exile);
    resolve(g, StackEntry::ability(src, p, effects));
}
fn life(g: &GameState, p: PlayerId) -> i32 {
    g.player(p).unwrap().life
}
fn history(g: &mut GameState, p: PlayerId, gain: i32, loss: i32) {
    let before = life(g, p);
    if gain > 0 {
        act(g, p, vec![Effect::gain_life(gain)]);
    }
    if loss > 0 {
        act(g, p, vec![Effect::lose_life(loss)]);
    }
    assert_eq!(life(g, p), before + gain - loss);
}
fn drain(g: &mut GameState, id: ObjectId) -> TriggerQueue {
    let mut q = TriggerQueue::new();
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    q.entries.retain(|e| e.source == id);
    q
}
const BF: Zone = Zone::Battlefield;
const P: CounterType = CounterType::PlusOnePlusOne;
fn unit(g: &mut GameState, p: PlayerId, power: i32, t: i32) -> ObjectId {
    let d = CardDefinitionBuilder::new(CardId::new(), "Guard")
        .card_types(vec![Creature])
        .power_toughness(PowerToughness::fixed(power, t))
        .build();
    put(g, &d, p)
}
fn hit(g: &mut GameState, src: ObjectId, p: PlayerId, n: i32) {
    effect(
        g,
        src,
        Effect::deal_damage(n, ChooseSpec::SpecificPlayer(p)),
    );
}
fn wound(g: &mut GameState, src: ObjectId, id: ObjectId, n: i32) {
    effect(
        g,
        src,
        Effect::deal_damage(n, ChooseSpec::SpecificObject(id)),
    );
}
fn stock(g: &mut GameState, n: usize) {
    let d = CardDefinitionBuilder::new(CardId::new(), "Page")
        .card_types(vec![Land])
        .build();
    for _ in 0..n {
        g.create_object_from_definition(&d, A, Zone::Library);
    }
}
fn refresh(g: &mut GameState) {
    g.refresh_continuous_state().unwrap();
}
fn attach(g: &mut GameState, s: ObjectId, x: ObjectId) {
    assert!(g.attach_object_to_target(s, AttachmentTarget::Object(x)));
    refresh(g);
}
fn change(g: &mut GameState, x: ObjectId, m: Modification) {
    let id = g.new_object_id();
    g.effect_store.continuous_effects.add_effect(
        ContinuousEffect::new(id, A, EffectTarget::Specific(x), m).until(Until::EndOfTurn),
    );
    refresh(g);
}
fn sba(g: &mut GameState) -> TriggerQueue {
    let mut q = TriggerQueue::new();
    check_and_apply_sbas(g, &mut q).unwrap();
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    q
}
fn step(g: &mut GameState, upkeep: bool) -> TriggerQueue {
    g.turn.phase = if upkeep {
        Phase::Beginning
    } else {
        Phase::Ending
    };
    g.turn.step = Some(if upkeep { Step::Upkeep } else { Step::End });
    let mut q = TriggerQueue::new();
    generate_and_queue_step_triggers(g, &mut q);
    q
}
#[derive(Default)]
struct Pick {
    to: Option<Target>,
    decline: bool,
    asked: bool,
}
impl DecisionMaker for Pick {
    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        self.asked = true;
        !self.decline && c.can_accept
    }
    fn decide_objects(&mut self, _: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
        c.candidates
            .iter()
            .filter(|x| x.legal)
            .map(|x| x.id)
            .take(c.max.unwrap_or(usize::MAX))
            .collect()
    }
    fn decide_targets(&mut self, g: &GameState, c: &TargetsContext) -> Vec<Target> {
        if let Some(t) = self.to {
            assert!(c.requirements[0].legal_targets.contains(&t));
            vec![t]
        } else {
            SelectFirstDecisionMaker.decide_targets(g, c)
        }
    }
}
fn pop(g: &mut GameState, dm: &mut Pick) {
    resolve_stack_entry_with(g, dm).unwrap().expect_complete();
}
fn run_queue(g: &mut GameState, mut q: TriggerQueue, n: usize, to: Option<Target>) {
    assert_eq!(q.entries.len(), n);
    let mut dm = Pick {
        to,
        ..Default::default()
    };
    put_triggers_on_stack_with_dm(g, &mut q, &mut dm).unwrap();
    assert_eq!(g.stack.len(), n);
    for _ in 0..n {
        pop(g, &mut dm);
    }
}
fn enter(g: &mut GameState, c: &Case, to: Option<Target>) -> ObjectId {
    let old = g.create_object_from_definition(&c.def, A, Zone::Hand);
    let id = g.move_object_by_effect(old, BF).unwrap();
    g.refresh_continuous_state().unwrap();
    let mut q = drain(g, id);
    assert_eq!(q.entries.len(), 1);
    put_triggers_on_stack_with_dm(
        g,
        &mut q,
        &mut Pick {
            to,
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(g.stack.len(), 1);
    id
}
fn damage_step(g: &mut GameState, t: CombatState) -> TriggerQueue {
    g.turn.phase = Phase::Combat;
    g.turn.step = Some(Step::CombatDamage);
    g.combat = Some(t.clone());
    let ev = execute_combat_damage_step(g, &t, false);
    let mut q = TriggerQueue::new();
    queue_combat_damage_triggers(g, &ev, &mut q);
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    q
}
fn blocked(x: ObjectId, y: ObjectId) -> CombatState {
    let mut t = combat(x);
    t.blockers.insert(x, vec![y]);
    t.blocked_attackers.insert(x);
    t
}
fn stack(g: &mut GameState, mut q: TriggerQueue, n: usize, to: Option<Target>) {
    assert_eq!(q.entries.len(), n);
    put_triggers_on_stack_with_dm(
        g,
        &mut q,
        &mut Pick {
            to,
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(g.stack.len(), n);
}
fn spite(c: &Case) {
    for alt in [false, true] {
        let mut g = table(false);
        let s = put(&mut g, &c.def, B);
        let x = unit(&mut g, A, 7, 7);
        let mut dm = Pick::default();
        if c.id == 3151 {
            let q = damage_step(&mut g, blocked(x, s));
            assert_eq!(g.damage_on(s), 7);
            sba(&mut g);
            assert!(!g.battlefield.contains(&s));
            stack(&mut g, q, 1, None);
            pop(&mut g, &mut dm);
            assert_eq!(life(&g, A), 13);
            break;
        }
        let n = if c.id == 3152 && !alt { 2 } else { 3 };
        for _ in 1..n {
            unit(&mut g, A, 1, 1);
        }
        if c.id == 3153 {
            dm.decline = true;
            if alt {
                put(&mut g, &named("Platinum Emperion", "platinum-emperion"), A);
                refresh(&mut g);
            } else {
                g.player_mut(A).unwrap().life = 2;
            }
        }
        wound(&mut g, x, s, 3);
        let q = drain(&mut g, s);
        stack(&mut g, q, 1, None);
        if c.id == 3154 {
            change(&mut g, x, Modification::ChangeController(C));
            assert_eq!(g.current_controller(x), Some(C));
            if alt {
                g.move_object_by_effect(x, Zone::Exile).unwrap();
            }
            pop(&mut g, &mut dm);
            assert_eq!((life(&g, C), life(&g, A)), (17, 20));
            continue;
        }
        if c.id == 3155 {
            dm.decline = alt;
        }
        let before = g.battlefield.len();
        pop(&mut g, &mut dm);
        if c.id == 3153 {
            assert_eq!(life(&g, A), if alt { 20 } else { -1 });
            assert_eq!(before, g.battlefield.len());
        } else if n < 3 || dm.decline {
            assert_eq!(life(&g, A), 17);
            assert_eq!(before, g.battlefield.len());
        } else {
            assert_eq!(life(&g, A), 20);
            assert_eq!(before - g.battlefield.len(), 3);
        }
    }
}
fn pharaoh(c: &Case) {
    for alt in [false, true] {
        let mut g = game();
        let x = unit(&mut g, A, 2, 10);
        let y = unit(&mut g, A, 7, 10);
        let simultaneous = c.id == 72568 && alt;
        let s = g.create_object_from_definition(
            &c.def,
            B,
            if simultaneous { BF } else { Zone::Graveyard },
        );
        let mut t = combat(x);
        let target = if c.id == 72564 {
            let d = CardDefinitionBuilder::new(CardId::new(), "Witness")
                .card_types(vec![Planeswalker])
                .loyalty(10)
                .build();
            let w = put(&mut g, &d, B);
            AttackTarget::Planeswalker(w)
        } else {
            AttackTarget::Player(B)
        };
        t.attackers.push(AttackerInfo {
            creature: y,
            target,
        });
        if simultaneous {
            t.blockers.insert(y, vec![s]);
            t.blocked_attackers.insert(y);
        }
        let mut q = damage_step(&mut g, t);
        assert_eq!(
            life(&g, B),
            if simultaneous || c.id == 72564 {
                18
            } else {
                11
            }
        );
        if simultaneous {
            assert!(q.entries.is_empty());
            let q = sba(&mut g);
            assert!(!g.battlefield.contains(&s));
            assert!(q.entries.is_empty());
            continue;
        }
        let mut dm = Pick::default();
        if c.id == 72564 {
            assert_eq!(q.entries.len(), 2);
            // Put separate targets on the two triggers so failure cannot be a fizzle.
            for id in [y, x] {
                let mut one = TriggerQueue::new();
                one.entries.push(q.entries.pop().unwrap());
                dm.to = Some(Target::Object(id));
                put_triggers_on_stack_with_dm(&mut g, &mut one, &mut dm).unwrap();
            }
        } else {
            stack(&mut g, q, 1, Some(Target::Object(x)));
        }
        if alt && c.id == 72563 {
            g.move_object_by_effect(s, Zone::Exile).unwrap();
        }
        if alt && c.id == 72566 {
            g.move_object_by_effect(x, Zone::Exile).unwrap();
        }
        pop(&mut g, &mut dm);
        if alt && c.id == 72563 {
            assert!(g.battlefield.contains(&x));
            assert!(g.player(B).unwrap().library.is_empty());
            continue;
        }
        if alt && c.id == 72566 {
            assert!(g.player(B).unwrap().graveyard.contains(&s));
            assert!(g.player(B).unwrap().library.is_empty());
            continue;
        }
        assert!(!g.battlefield.contains(&x));
        let top = *g.player(B).unwrap().library.last().unwrap();
        assert_eq!(g.object(top).unwrap().name, c.name);
        if c.id == 72564 {
            let back = if alt {
                Some(g.move_object_by_effect(top, Zone::Graveyard).unwrap())
            } else {
                None
            };
            pop(&mut g, &mut dm);
            if let Some(back) = back {
                assert!(g.player(B).unwrap().graveyard.contains(&back));
            }
        }
        assert!(g.battlefield.contains(&y));
    }
}
fn zubera(c: &Case) {
    for n in [1, 2] {
        let mut g = game();
        stock(&mut g, 5);
        let x = put(&mut g, &c.def, A);
        let a = unit(&mut g, B, 1, 1);
        let b = unit(&mut g, A, 1, 1);
        wound(&mut g, a, x, 2);
        wound(&mut g, b, x, n);
        assert_eq!(g.damage_on(x), 2 + n as u32);
        g.move_object_by_effect(x, Zone::Graveyard).unwrap();
        let mut q = TriggerQueue::new();
        try_drain_pending_trigger_events(&mut g, &mut q).unwrap();
        run_queue(
            &mut g,
            q,
            usize::from(n == 2),
            (c.id == 9103).then_some(Target::Player(B)),
        );
        assert_eq!(life(&g, B), if n == 2 && c.id == 9103 { 17 } else { 20 });
        assert_eq!(
            g.player(A).unwrap().hand.len(),
            if n == 2 && c.id == 55307 { 3 } else { 0 }
        );
    }
}
fn dragon(c: &Case) {
    for alt in [false, true] {
        let mut g = game();
        stock(&mut g, 12);
        g.create_object_from_definition(&plain(), A, Zone::Hand);
        let x = unit(&mut g, A, 2, 9);
        let src = unit(&mut g, B, 1, 1);
        if c.id == 37249 {
            if alt {
                put(&mut g, &named("Platinum Emperion", "platinum-emperion"), B);
                refresh(&mut g);
            }
            damage_step(&mut g, combat(x));
            hit(&mut g, src, B, 2);
            assert_eq!(life(&g, B), if alt { 20 } else { 16 });
        } else {
            hit(&mut g, x, B, 4);
            history(&mut g, B, 6, 2);
            assert_eq!(life(&g, B), 20);
        }
        enter(&mut g, c, Some(Target::Player(B)));
        assert_eq!(g.stack.last().unwrap().targets, vec![Target::Player(B)]);
        let decline = c.id == 37250 && alt;
        let mut dm = Pick {
            decline,
            ..Default::default()
        };
        if c.id == 37250 {
            hit(&mut g, x, B, 2);
        }
        pop(&mut g, &mut dm);
        assert!(dm.asked);
        assert_eq!(
            g.player(A).unwrap().hand.len(),
            if decline {
                1
            } else if c.id == 37250 {
                6
            } else {
                4
            }
        );
        assert_eq!(g.player(A).unwrap().graveyard.len(), usize::from(!decline));
    }
}
fn axe(c: &Case) {
    for block in [false, true] {
        let mut g = game();
        let x = unit(&mut g, A, 2, 6);
        let y = unit(&mut g, B, 1, 10);
        if block {
            damage_step(&mut g, blocked(x, y));
            assert_eq!(g.damage_on(y), 2);
        } else if c.id == 67836 {
            damage_step(&mut g, combat(x));
            assert_eq!(life(&g, B), 18);
        } else {
            wound(&mut g, x, y, 2);
        }
        g.combat = None;
        let s = put(&mut g, &c.def, A);
        attach(&mut g, s, x);
        let q = step(&mut g, false);
        run_queue(&mut g, q, usize::from(!block), None);
        assert_eq!(g.battlefield.contains(&x), block);
    }
}
fn death(c: &Case) {
    for mode in 0..3 {
        let mut g = game();
        let s = put(&mut g, &c.def, A);
        let hunter = c.id == 69892;
        let src = if hunter { s } else { unit(&mut g, A, 1, 2) };
        let other = unit(&mut g, A, 1, 2);
        let y = unit(&mut g, if mode == 1 { A } else { B }, 1, 8);
        if hunter && mode != 2 {
            change(&mut g, y, Modification::AddAbility(StaticAbility::flying()));
        }
        wound(&mut g, src, y, 1);
        assert_eq!(g.damage_on(y), 1);
        if !hunter {
            attach(&mut g, s, if mode == 2 { other } else { src });
        }
        let grave = g.move_object_by_effect(y, Zone::Graveyard).unwrap();
        let q = drain(&mut g, s);
        stack(&mut g, q, usize::from(mode != 2), None);
        let gone = c.id == 71547 && mode == 1;
        if gone {
            g.move_object_by_effect(grave, Zone::Hand).unwrap();
        }
        let before = g.battlefield.len();
        if mode != 2 {
            pop(&mut g, &mut Pick::default());
        }
        if hunter {
            assert_eq!(g.counter_count(s, P), u32::from(mode != 2));
        } else {
            assert_eq!(
                g.battlefield.len() - before,
                usize::from(mode != 2 && !gone)
            );
            assert_eq!(
                g.objects_in_zone(Zone::Exile).len(),
                usize::from(mode != 2 && !gone)
            );
        }
    }
}
fn demon(c: &Case) {
    for short in [false, true] {
        let mut g = game();
        let s = put(&mut g, &c.def, A);
        if short {
            g.player_mut(A).unwrap().life = 2;
        }
        history(&mut g, A, 4, 3);
        let q = step(&mut g, false);
        run_queue(&mut g, q, 1, None);
        if short {
            assert_eq!(life(&g, A), 3);
            assert_eq!(g.battlefield.len(), 1);
        } else {
            assert_eq!(life(&g, A), 17);
            let y = *g.battlefield.iter().find(|&&i| i != s).unwrap();
            assert_eq!(
                (g.current_power(y), g.current_toughness(y)),
                (Some(4), Some(4))
            );
        }
    }
}
fn legal(c: &Case) {
    for yes in [false, true] {
        let mut g = game();
        let z = match c.id {
            31138 => BF,
            46149 | 46150 => Zone::Graveyard,
            _ => Zone::Hand,
        };
        match c.id {
            31138 => {
                history(&mut g, B, 2, i32::from(yes));
                fund(&mut g, "1r");
            }
            46149 | 46150 => {
                history(&mut g, A, i32::from(yes), 2);
                if c.id == 46150 {
                    fund(&mut g, "1b");
                }
            }
            56023 => {
                history(&mut g, A, if yes { 3 } else { 2 }, 5);
                g.create_object_from_definition(&plain(), A, Zone::Graveyard);
                fund(&mut g, "b");
            }
            62090 => {
                history(&mut g, A, if yes { 4 } else { 3 }, 3);
                fund(&mut g, "3gg");
            }
            69608 | 22875 => {
                let x = unit(&mut g, A, 2, 2);
                let v = unit(&mut g, B, 1, 5);
                if yes {
                    wound(&mut g, x, v, 1);
                }
                if c.id == 69608 {
                    g.move_object_by_effect(v, Zone::Exile).unwrap();
                    fund(&mut g, "1wb");
                } else {
                    fund(&mut g, "b");
                }
            }
            _ => unreachable!(),
        }
        let id = g.create_object_from_definition(&c.def, A, z);
        refresh(&mut g);
        let offered = |g: &GameState| {
            compute_legal_actions(g, A)
                .unwrap()
                .iter()
                .any(|a| match a {
                    LegalAction::CastSpell { spell_id, .. } => *spell_id == id,
                    LegalAction::ActivateAbility { source, .. } => c.id == 31138 && *source == id,
                    _ => false,
                })
        };
        if c.id == 46149 {
            assert!(!offered(&g));
            fund(&mut g, "1b");
            g.turn.phase = Phase::Combat;
            g.turn.step = Some(Step::CombatDamage);
            assert!(!offered(&g));
            g.turn.phase = Phase::FirstMain;
            g.turn.step = None;
        }
        assert_eq!(offered(&g), yes);
    }
}
fn mentor(c: &Case) {
    for lost in [false, true] {
        let mut g = game();
        history(&mut g, B, 2, i32::from(lost));
        if c.id == 23949 {
            stock(&mut g, 4);
            let x = put(&mut g, &c.def, A);
            g.turn.phase = Phase::NextMain;
            let e = TriggerEvent::new_with_provenance(
                BeginningOfPostcombatMainPhaseEvent::new(A),
                Default::default(),
            );
            let mut q = TriggerQueue::new();
            for t in check_triggers(&g, &e) {
                if t.source == x {
                    q.add(t);
                }
            }
            run_queue(&mut g, q, usize::from(lost), None);
            assert_eq!(g.player(A).unwrap().library.len(), if lost { 2 } else { 4 });
        } else {
            // An all-land hand cannot lose a card to the nonland-only branch.
            let land = CardDefinitionBuilder::new(CardId::new(), "Field")
                .card_types(vec![Land])
                .build();
            g.create_object_from_definition(&land, B, Zone::Hand);
            enter(&mut g, c, Some(Target::Player(B)));
            pop(&mut g, &mut Pick::default());
            assert_eq!(g.player(B).unwrap().hand.len(), usize::from(lost));
        }
    }
}
fn check_history(c: &Case) {
    for alt in [false, true] {
        let mut g = table(false);
        let mut dm = Pick::default();
        match c.id {
            22875 => {
                legal(c);
                break;
            }
            23713 => {
                let x = unit(&mut g, A, 2, 10);
                let y = unit(&mut g, B, 2, 10);
                wound(&mut g, y, x, 1);
                enter(&mut g, c, None);
                assert_eq!(g.stack.last().unwrap().targets, vec![Target::Object(x)]);
                dm.decline = true;
                pop(&mut g, &mut dm);
                assert!(!g.battlefield.contains(&x));
                assert!(g.battlefield.contains(&y));
                break;
            }
            25456 | 32862 => {
                let x = unit(&mut g, A, 1, 2);
                let y = unit(&mut g, B, 1, 2);
                hit(&mut g, x, B, 1);
                hit(&mut g, y, B, 2);
                if alt {
                    hit(&mut g, y, C, 4);
                }
                history(&mut g, PlayerId(3), 0, 3);
                // Bloodthirst is an as-enters replacement. Resolve the actual creature spell
                // rather than indexing the card on the battlefield by a raw zone move.
                let s = if c.id == 32862 {
                    let id = g.create_object_from_definition(&c.def, A, Zone::Stack);
                    let key = g.object(id).unwrap().stable_id;
                    resolve(&mut g, StackEntry::new(id, A));
                    let x = g.find_object_by_stable_id(key).unwrap();
                    assert!(g.battlefield.contains(&x));
                    x
                } else {
                    let old = g.create_object_from_definition(&c.def, A, Zone::Hand);
                    g.move_object_by_effect(old, BF).unwrap()
                };
                if c.id == 25456 {
                    let q = step(&mut g, false);
                    run_queue(&mut g, q, 1, None);
                }
                assert_eq!(
                    g.counter_count(s, P),
                    if c.id == 25456 {
                        if alt { 2 } else { 1 }
                    } else if alt {
                        7
                    } else {
                        3
                    }
                );
            }
            28507 => {
                if alt {
                    put(&mut g, &named("Platinum Emperion", "platinum-emperion"), C);
                    refresh(&mut g);
                }
                enter(&mut g, c, None);
                pop(&mut g, &mut dm);
                assert_eq!(
                    (life(&g, A), life(&g, B), life(&g, C), life(&g, PlayerId(3))),
                    if alt {
                        (24, 18, 20, 18)
                    } else {
                        (26, 18, 18, 18)
                    }
                );
            }
            45017 => {
                stock(&mut g, 5);
                let x = put(&mut g, &c.def, A);
                if alt {
                    change(
                        &mut g,
                        x,
                        Modification::ModifyPowerToughness {
                            power: 4,
                            toughness: 0,
                        },
                    );
                }
                let q = damage_step(&mut g, combat(x));
                assert_eq!(life(&g, B), if alt { 14 } else { 18 });
                run_queue(&mut g, q, 1, None);
                assert_eq!(g.player(A).unwrap().hand.len(), 1);
            }
            48341 => {
                let n = if alt { 8 } else { 7 };
                stock(&mut g, n);
                g.player_mut(A).unwrap().life = n as i32;
                let id = g.create_object_from_definition(&c.def, A, Zone::Stack);
                resolve(
                    &mut g,
                    StackEntry::new(id, A).with_targets(vec![Target::Player(A)]),
                );
                assert_eq!(life(&g, A), n as i32 / 2);
                assert_eq!(g.player(A).unwrap().hand.len(), 4);
            }
            48801 => {
                for _ in 0..if alt { 3 } else { 2 } {
                    put(&mut g, &c.def, A);
                }
                refresh(&mut g);
                g.player_mut(A).unwrap().life = 5;
                act(&mut g, A, vec![Effect::gain_life(2)]);
                assert_eq!(life(&g, A), if alt { 21 } else { 13 });
            }
            _ => unreachable!(),
        }
    }
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "spite" => spite(c),
        "pharaoh" => pharaoh(c),
        "zubera" => zubera(c),
        "dragon" => dragon(c),
        "axe" => axe(c),
        "death" => death(c),
        "demon" => demon(c),
        "legal" => legal(c),
        "mentor" => mentor(c),
        "history" => check_history(c),
        _ => unreachable!(),
    }
}
