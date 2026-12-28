//! Damage event multiplicity, controller changes and triggers that outlive their source.
use super::*;
use ironsmith::{
    AbilityKind, AttackTarget, AttackerDeclaration, AttackerInfo,
    CardType::*,
    ChooseSpec, CombatState, DecisionMaker, Effect, StackEntry, StaticAbility, Step, Subtype,
    Target, TriggerQueue, Until,
    continuous::{ContinuousEffect, EffectTarget, Modification},
    decision::SelectFirstDecisionMaker,
    decisions::context::{BooleanContext, NumberContext, SelectObjectsContext, TargetsContext},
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
    fn decide_number(&mut self, _: &GameState, c: &NumberContext) -> u32 {
        if self.decline { 0 } else { 3.min(c.max) }
    }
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
fn ability(c: &Case, id: ObjectId, activated: bool, last: bool) -> StackEntry {
    let effects = c
        .def
        .abilities
        .iter()
        .filter_map(|a| match &a.kind {
            AbilityKind::Activated(x) if activated => Some(x.effects.clone()),
            AbilityKind::Triggered(x) if !activated => Some(x.effects.clone()),
            _ => None,
        })
        .collect::<Vec<_>>();
    StackEntry::ability(
        id,
        A,
        if last {
            effects.last().unwrap()
        } else {
            effects.first().unwrap()
        }
        .clone(),
    )
}
fn count(g: &GameState, p: PlayerId) -> usize {
    g.battlefield
        .iter()
        .filter(|&&i| g.current_controller(i) == Some(p))
        .count()
}
fn hand(g: &GameState, p: PlayerId) -> usize {
    g.player(p).unwrap().hand.len()
}
fn ty(t: Subtype, a: i32, b: i32) -> CardDefinition {
    CardDefinitionBuilder::new(CardId::new(), "Example")
        .card_types(vec![Creature])
        .subtypes(vec![t])
        .power_toughness(PowerToughness::fixed(a, b))
        .build()
}
fn typed(g: &mut GameState, p: PlayerId, t: Subtype) -> ObjectId {
    put(g, &ty(t, 2, 7), p)
}
fn grant(g: &mut GameState, id: ObjectId, a: StaticAbility) {
    change(g, id, Modification::AddAbility(a));
}
fn from(mut q: TriggerQueue, id: ObjectId) -> TriggerQueue {
    q.entries.retain(|x| x.source == id);
    q
}
fn cast(g: &mut GameState, d: &CardDefinition, p: PlayerId, x: u32, ts: Vec<Target>) {
    let id = g.create_object_from_definition(d, p, Zone::Stack);
    resolve(g, StackEntry::new(id, p).with_x(x).with_targets(ts));
}
fn trigger(g: &mut GameState, id: ObjectId, n: usize, to: Option<Target>) {
    let q = drain(g, id);
    run_queue(g, q, n, to);
}
fn multi(g: &mut GameState, x: ObjectId, n: usize, split: bool) -> TriggerQueue {
    let mut t = combat(x);
    let mut ids = vec![];
    for _ in 0..n {
        let y = unit(g, B, 1, 1);
        grant(g, y, StaticAbility::flying());
        ids.push(y);
    }
    t.blockers.insert(x, ids.clone());
    t.blocked_attackers.insert(x);
    if split {
        g.turn.phase = Phase::Combat;
        g.turn.step = Some(Step::CombatDamage);
        g.combat = Some(t.clone());
        let prompt = ironsmith::game_loop::next_combat_damage_assignment_prompt(g, &t, false, None)
            .expect("two legal blockers");
        assert_eq!(prompt.source, x);
        assert!(prompt.total >= 2);
        prompt.record(
            g,
            &[
                (Target::Object(ids[0]), 1),
                (Target::Object(ids[1]), prompt.total - 1),
            ],
        );
    }
    damage_step(g, t)
}
fn together(g: &mut GameState, a: ObjectId, b: ObjectId, p: PlayerId) -> TriggerQueue {
    let mut t = combat(a);
    t.attackers.push(AttackerInfo {
        creature: b,
        target: AttackTarget::Player(p),
    });
    damage_step(g, t)
}
fn blocked_many(c: &Case) {
    let mut g = game();
    let s = put(&mut g, &c.def, A);
    let x = if matches!(c.id, 54273 | 19899) {
        unit(&mut g, A, 5, 7)
    } else {
        s
    };
    if c.id == 24548 {
        put(&mut g, &named("High Alert", "high-alert"), A);
        stock(&mut g, 3);
        g.create_object_from_definition(&plain(), B, Zone::Library);
    }
    let q = from(
        multi(&mut g, x, if c.id == 19899 { 3 } else { 2 }, false),
        s,
    );
    assert_eq!(g.damage_on(x), if c.id == 19899 { 3 } else { 2 });
    if matches!(c.id, 73680 | 76621) {
        assert_eq!(q.entries.len(), 1);
        return;
    }
    let to = matches!(c.id, 7999 | 24548).then_some(Target::Player(B));
    run_queue(&mut g, q, if c.id == 19899 { 3 } else { 1 }, to);
    match c.id {
        7999 => assert_eq!(life(&g, B), 18),
        18618 => assert_eq!(life(&g, A), 21),
        24548 => assert_eq!((hand(&g, A), hand(&g, B)), (1, 1)),
        54273 => assert_eq!(g.counter_count(x, P), 1),
        19899 => assert_eq!(life(&g, B), 14),
        _ => unreachable!(),
    }
}
fn dealt(c: &Case) {
    let mut g = game();
    let s = put(&mut g, &c.def, A);
    if c.id != 8500 {
        for t in [Instant, Artifact, Land] {
            g.create_object_from_definition(
                &CardDefinitionBuilder::new(CardId::new(), "Type")
                    .card_types(vec![t])
                    .build(),
                A,
                Zone::Graveyard,
            );
        }
        if c.id != 2258 {
            g.create_object_from_definition(&plain(), A, Zone::Graveyard);
        }
    }
    let y = unit(&mut g, B, 2, 10);
    let q = match c.id {
        2258 => {
            let a = unit(&mut g, A, 1, 1);
            let mut t = blocked(a, y);
            t.attackers.push(AttackerInfo {
                creature: s,
                target: AttackTarget::Player(B),
            });
            let q = damage_step(&mut g, t);
            assert!(q.entries.is_empty());
            sba(&mut g);
            assert_eq!(g.player(A).unwrap().graveyard.len(), 4);
            hit(&mut g, s, B, 1);
            drain(&mut g, s)
        }
        2255 => {
            let a = unit(&mut g, B, 8, 12);
            grant(&mut g, a, StaticAbility::flying());
            let q = damage_step(&mut g, blocked(s, a));
            sba(&mut g);
            assert!(!g.battlefield.contains(&s));
            q
        }
        _ => {
            let q = multi(&mut g, s, 2, true);
            assert_eq!(
                g.battlefield
                    .iter()
                    .filter(|&&x| g.damage_on(x) > 0 && g.current_controller(x) == Some(B))
                    .count(),
                2
            );
            q
        }
    };
    run_queue(
        &mut g,
        from(q, s),
        1,
        (c.id != 8500).then_some(Target::Object(y)),
    );
    if c.id == 8500 {
        assert_eq!(count(&g, A), 2);
    } else {
        assert_eq!(g.exile.len(), 1);
    }
}
fn lethal(c: &Case) {
    let mut g = game();
    let s = put(&mut g, &c.def, B);
    let a = unit(&mut g, A, 7, 1);
    if c.id == 32410 {
        for _ in 0..10 {
            g.create_object_from_definition(&plain(), B, Zone::Library);
        }
    }
    let mut t = blocked(a, s);
    let mut extra = None;
    match c.id {
        42144 => {
            let h = typed(&mut g, A, Subtype::Human);
            t.attackers.push(AttackerInfo {
                creature: h,
                target: AttackTarget::Player(B),
            });
            extra = Some(h);
        }
        74059 => {
            let h = unit(&mut g, A, 1, 6);
            let b = unit(&mut g, B, 2, 6);
            grant(&mut g, b, StaticAbility::lifelink());
            t.attackers.push(AttackerInfo {
                creature: h,
                target: AttackTarget::Player(B),
            });
            t.blockers.insert(h, vec![b]);
            t.blocked_attackers.insert(h);
        }
        48935 | 59241 => {
            for _ in 0..8 {
                unit(&mut g, A, 1, 2);
            }
        }
        _ => (),
    }
    let q = from(damage_step(&mut g, t), s);
    assert_eq!(g.damage_on(s), 7);
    sba(&mut g);
    if matches!(c.id, 48935 | 59241) {
        assert!(!g.battlefield.contains(&a));
        assert_eq!(count(&g, A), 8);
    } else {
        assert!(!g.battlefield.contains(&s));
    }
    run_queue(&mut g, q, 1, (c.id == 69975).then_some(Target::Player(A)));
    match c.id {
        42144 => assert!(!g.battlefield.contains(&extra.unwrap())),
        74059 => assert_eq!(life(&g, B), 22),
        48935 => assert_eq!(count(&g, A), 1),
        59241 => assert_eq!(count(&g, A), 7),
        69975 => assert_eq!(life(&g, A), 13),
        23937 => assert_eq!(life(&g, B), 13),
        32410 => assert_eq!(hand(&g, B), 7),
        _ => unreachable!(),
    }
}
fn graves(c: &Case) {
    let mut g = game();
    stock(&mut g, 6);
    if c.id >= 72109 {
        let x = typed(&mut g, A, Subtype::Sliver);
        let y = unit(&mut g, B, 1, 2);
        let mut s = None;
        if c.id != 72110 {
            s = Some(put(&mut g, &c.def, A));
        }
        wound(&mut g, x, y, 1);
        match c.id {
            72109 => {
                let id = s.unwrap();
                // One event kills both 3/3 Sliver and the previously damaged witness.
                cast(&mut g, &named("Earthquake", "earthquake"), B, 3, vec![]);
                let q = from(sba(&mut g), x);
                assert!(!g.battlefield.contains(&id));
                run_queue(&mut g, q, 1, None);
            }
            72110 | 72111 => {
                if let Some(id) = s {
                    g.move_object_by_effect(id, Zone::Exile).unwrap();
                } else {
                    put(&mut g, &c.def, A);
                }
                refresh(&mut g);
                g.move_object_by_effect(y, Zone::Graveyard).unwrap();
                trigger(&mut g, x, usize::from(c.id == 72110), None);
            }
            _ => unreachable!(),
        }
        assert_eq!(g.counter_count(x, P), u32::from(c.id != 72111));
        return;
    }
    let s = put(&mut g, &c.def, A);
    let y = unit(&mut g, B, 7, 1);
    grant(&mut g, y, StaticAbility::flying());
    damage_step(&mut g, blocked(s, y));
    let q = sba(&mut g);
    assert!(g.battlefield.is_empty());
    run_queue(&mut g, q, 1, None);
    assert_eq!(hand(&g, A), usize::from(c.id == 54947));
}
fn mass(c: &Case) {
    let mut g = game();
    let s = put(&mut g, &c.def, A);
    stock(&mut g, 6);
    let enemy = unit(&mut g, B, 2, 9);
    let quake = named("Earthquake", "earthquake");
    match c.id {
        6722 => {
            cast(&mut g, &quake, A, 1, vec![]);
            assert_eq!(g.damage_on(enemy), 1);
            assert_eq!(life(&g, B), 19);
            trigger(&mut g, s, 1, None);
            assert_eq!(count(&g, A), 3);
        }
        7226 => {
            let storm = named("Hurricane", "hurricane");
            let key = g.object(s).unwrap().stable_id;
            cast(&mut g, &storm, A, 3, vec![]);
            assert!(drain(&mut g, s).entries.is_empty());
            assert!(sba(&mut g).entries.is_empty());
            let grave = g.find_object_by_stable_id(key).unwrap();
            assert!(g.player(A).unwrap().graveyard.contains(&grave));
            cast(&mut g, &storm, A, 2, vec![]);
            assert_eq!(drain(&mut g, grave).entries.len(), 1);
        }
        19898 | 24116 => {
            let v = unit(&mut g, A, 2, 5);
            cast(&mut g, &quake, B, 1, vec![]);
            assert_eq!(g.damage_on(v), 1);
            let q = drain(&mut g, s);
            assert_eq!(life(&g, A), 19);
            run_queue(&mut g, q, if c.id == 19898 { 3 } else { 2 }, None);
            assert_eq!(life(&g, B), if c.id == 19898 { 13 } else { 17 });
        }
        36289 | 36291 => {
            grant(&mut g, enemy, StaticAbility::flying());
            let z = unit(&mut g, B, 2, 9);
            grant(&mut g, z, StaticAbility::flying());
            let dead = c.id == 36289;
            cast(
                &mut g,
                &named("Hurricane", "hurricane"),
                B,
                if dead { 7 } else { 1 },
                vec![],
            );
            let q = drain(&mut g, s);
            sba(&mut g);
            run_queue(&mut g, q, 2, None);
            assert_eq!(g.battlefield.contains(&s), !dead);
            if !dead {
                assert_eq!(g.counter_count(s, P), 2);
            }
        }
        48571 => {
            resolve(&mut g, ability(c, s, true, false));
            assert_eq!(
                (g.damage_on(s), g.damage_on(enemy), life(&g, A), life(&g, B)),
                (1, 1, 19, 19)
            );
        }
        64924 => {
            cast(&mut g, &quake, A, 1, vec![]);
            trigger(&mut g, s, 2, None);
            assert_eq!(g.exile.len(), 2);
        }
        76062 => {
            typed(&mut g, A, Subtype::Dinosaur);
            cast(&mut g, &quake, B, 5, vec![]);
            let q = drain(&mut g, s);
            sba(&mut g);
            assert!(!g.battlefield.contains(&s));
            run_queue(&mut g, q, 2, Some(Target::Player(B)));
            assert_eq!(life(&g, B), 5);
        }
        _ => unreachable!(),
    }
}
fn attack(g: &mut GameState, ds: &[(ObjectId, PlayerId)]) -> TriggerQueue {
    g.turn.phase = Phase::Combat;
    g.turn.step = Some(Step::DeclareAttackers);
    g.mark_combat_phase_started();
    let mut cs = CombatState::default();
    let mut q = TriggerQueue::new();
    let declarations = ds
        .iter()
        .map(|&(creature, p)| {
            g.remove_summoning_sickness(creature);
            AttackerDeclaration {
                creature,
                target: AttackTarget::Player(p),
            }
        })
        .collect::<Vec<_>>();
    refresh(g);
    ironsmith::apply_attacker_declarations(g, &mut cs, &mut q, &declarations).unwrap();
    g.combat = Some(cs);
    q
}
fn dragons(c: &Case) {
    let mut g = table(false);
    let s = put(&mut g, &c.def, A);
    match c.id {
        18152 | 56752 => {
            typed(&mut g, A, Subtype::Dragon);
            let old = g.create_object_from_definition(&ty(Subtype::Dragon, 2, 2), A, Zone::Hand);
            let y = g.move_object_by_effect(old, BF).unwrap();
            let q = drain(&mut g, s);
            stack(&mut g, q, 1, Some(Target::Player(B)));
            g.move_object_by_effect(y, Zone::Exile).unwrap();
            pop(&mut g, &mut Pick::default());
            assert_eq!(life(&g, B), if c.id == 18152 { 19 } else { 18 });
        }
        18638 => {
            let a = put(&mut g, &ty(Subtype::Dragon, 1, 1), A);
            let b = unit(&mut g, A, 2, 2);
            let q = attack(&mut g, &[(s, B), (a, B)]);
            run_queue(&mut g, q, 2, None);
            assert_eq!((g.counter_count(a, P), g.counter_count(b, P)), (2, 2));
        }
        59213 => {
            let x = typed(&mut g, A, Subtype::Dragon);
            let y = typed(&mut g, A, Subtype::Dragon);
            let b = unit(&mut g, B, 5, 5);
            let z = unit(&mut g, C, 5, 5);
            let q = attack(&mut g, &[(s, B), (x, C), (y, C)]);
            run_queue(&mut g, q, 3, None);
            assert_eq!((g.current_power(b), g.current_power(z)), (Some(4), Some(3)));
        }
        67594 => {
            let k = put(
                &mut g,
                &named("Kaalia of the Vast", "kaalia-of-the-vast"),
                A,
            );
            let id = g.create_object_from_definition(&ty(Subtype::Dragon, 2, 7), A, Zone::Hand);
            let key = g.object(id).unwrap().stable_id;
            stock(&mut g, 3);
            let q = attack(&mut g, &[(k, B)]);
            run_queue(&mut g, q, 1, None);
            let now = g.find_object_by_stable_id(key).unwrap();
            assert!(
                g.combat
                    .as_ref()
                    .unwrap()
                    .attackers
                    .iter()
                    .any(|a| a.creature == now)
            );
            assert!(drain(&mut g, s).entries.is_empty());
            assert_eq!(hand(&g, A), 0);
        }
        67595..=67597 => {
            if c.id == 67595 {
                for _ in 0..3 {
                    g.create_object_from_definition(
                        &named("Hellrider", "hellrider"),
                        A,
                        Zone::Library,
                    );
                }
            } else {
                stock(&mut g, 4);
            }
            let a = typed(&mut g, A, Subtype::Dragon);
            let b = typed(&mut g, A, Subtype::Dragon);
            let q = attack(&mut g, &[(a, B), (b, C)]);
            stack(&mut g, q, 1, None);
            if c.id == 67596 {
                g.move_object_by_effect(a, Zone::Exile).unwrap();
            }
            let before = count(&g, A);
            pop(&mut g, &mut Pick::default());
            assert_eq!((count(&g, A) - before, hand(&g, A)), (1, 1));
            if c.id == 67595 {
                assert_eq!(g.combat.as_ref().unwrap().attackers.len(), 2);
                let mut q = TriggerQueue::new();
                try_drain_pending_trigger_events(&mut g, &mut q).unwrap();
                assert!(q.entries.is_empty());
            }
        }
        _ => unreachable!(),
    }
}
fn attacks(c: &Case) {
    let mut g = table(false);
    let owner = if matches!(c.id, 4628 | 4708) { B } else { A };
    let s = put(&mut g, &c.def, owner);
    let x = typed(&mut g, A, Subtype::Warrior);
    let y = typed(&mut g, A, Subtype::Warrior);
    stock(&mut g, 4);
    let point = CounterType::Named("point".into());
    if c.id == 4708 {
        g.add_counters(s, CounterType::Filibuster, 4).unwrap();
    }
    if c.id == 63374 {
        g.add_counters(s, point, 9).unwrap();
    }
    let q = if c.id == 63374 {
        damage_step(&mut g, combat(x))
    } else {
        together(&mut g, x, y, if c.id == 42275 { C } else { B })
    };
    run_queue(
        &mut g,
        from(q, s),
        if matches!(c.id, 42275 | 63374) { 1 } else { 2 },
        None,
    );
    match c.id {
        4628 => {
            assert!(!g.battlefield.contains(&s));
            assert_eq!(count(&g, B), 1);
            assert!(
                g.current_has_subtype(
                    *g.battlefield
                        .iter()
                        .find(|&&i| g.current_controller(i) == Some(B))
                        .unwrap(),
                    Subtype::Dragon
                )
            );
        }
        4708 => assert_eq!(g.counter_count(s, CounterType::Filibuster), 2),
        42275 => assert_eq!((life(&g, A), hand(&g, A)), (19, 1)),
        51239 => assert_eq!(g.counter_count(s, CounterType::Quest), 2),
        63371 => assert_eq!(g.counter_count(s, point), 2),
        63374 => {
            assert!(g.player(B).unwrap().has_lost);
            assert!(!g.player(C).unwrap().has_lost);
        }
        _ => unreachable!(),
    }
}
fn event(c: &Case) {
    for alt in [false, true] {
        let mut g = game();
        stock(&mut g, 6);
        match c.id {
            39820 | 45152 | 55130 => {
                let s = put(&mut g, &c.def, A);
                let terrain = put(&mut g, &named("Plains", "plains"), A);
                for _ in 0..3 {
                    g.create_object_from_definition(&plain(), B, Zone::Hand);
                }
                hit(&mut g, s, if alt { B } else { A }, 3);
                let q = drain(&mut g, s);
                run_queue(&mut g, q, usize::from(alt), None);
                match c.id {
                    39820 => assert_eq!(hand(&g, A), usize::from(alt)),
                    45152 => assert_eq!(hand(&g, B), if alt { 0 } else { 3 }),
                    55130 => assert_eq!(g.battlefield.contains(&terrain), !alt),
                    _ => unreachable!(),
                }
            }
            45626 | 22850 | 42027 => {
                let s = put(&mut g, &c.def, A);
                let x = unit(&mut g, if alt && c.id == 45626 { A } else { B }, 2, 6);
                unit(&mut g, B, 1, 2);
                unit(&mut g, B, 1, 2);
                hit(&mut g, x, A, if alt { 4 } else { 1 });
                if c.id == 22850 {
                    hit(&mut g, x, A, 2);
                }
                trigger(&mut g, s, if c.id == 22850 { 2 } else { 1 }, None);
                match c.id {
                    45626 => assert!(!g.battlefield.contains(&x)),
                    22850 => assert_eq!(hand(&g, A), 2),
                    42027 => assert_eq!(count(&g, B), 2),
                    _ => unreachable!(),
                }
            }
            53500 => {
                let x = unit(&mut g, A, 1, 2);
                let y = unit(&mut g, B, 1, 2);
                let z = unit(&mut g, A, 1, 2);
                hit(&mut g, x, B, 1);
                hit(&mut g, y, A, 1);
                g.move_object_by_effect(y, Zone::Graveyard).unwrap();
                cast(&mut g, &c.def, A, 0, vec![]);
                assert!(g.battlefield.contains(&z));
                assert_eq!(
                    (
                        hand(&g, A),
                        hand(&g, B),
                        g.player(B).unwrap().graveyard.len()
                    ),
                    (1, 0, 1)
                );
                break;
            }
            8290 => {
                let s = put(&mut g, &c.def, A);
                let y = unit(&mut g, B, 3, 4);
                g.push_to_stack(ability(c, s, true, true).with_targets(vec![Target::Object(y)]));
                g.move_object_by_effect(if alt { s } else { y }, Zone::Exile)
                    .unwrap();
                pop(&mut g, &mut Pick::default());
                assert_eq!(g.damage_on(if alt { y } else { s }), 0);
                assert!(drain(&mut g, s).entries.is_empty());
            }
            24778 => {
                let s = enter(&mut g, c, None);
                assert_eq!(g.stack[0].targets, vec![Target::Object(s)]);
                pop(&mut g, &mut Pick::default());
                assert_eq!((life(&g, A), g.damage_on(s)), (19, 1));
                break;
            }
            73738 => {
                let y = unit(&mut g, B, 1, 6);
                enter(&mut g, c, Some(Target::Object(y)));
                pop(
                    &mut g,
                    &mut Pick {
                        decline: alt,
                        ..Default::default()
                    },
                );
                assert_eq!(
                    (life(&g, A), g.damage_on(y)),
                    if alt { (20, 0) } else { (17, 3) }
                );
            }
            _ => unreachable!(),
        }
    }
}
fn end(c: &Case) {
    for alt in [false, true] {
        let mut g = table(false);
        let s = put(&mut g, &c.def, A);
        let expected = match c.id {
            18897 | 74943 => {
                hit(&mut g, s, B, 1);
                if alt {
                    change(&mut g, s, Modification::ChangeController(B));
                }
                !alt
            }
            18898 | 74944 => {
                hit(&mut g, s, B, 1);
                if alt {
                    hit(&mut g, s, C, 1);
                }
                true
            }
            18899 | 74942 => {
                hit(&mut g, s, B, 1);
                assert!(g.source_dealt_damage_to_player_this_turn(s, B));
                if alt {
                    g.concede_game(B).unwrap();
                }
                true
            }
            56340 => {
                if alt {
                    act(&mut g, B, vec![Effect::pay_life(2)]);
                }
                alt
            }
            _ => unreachable!(),
        };
        let q = step(&mut g, false);
        run_queue(&mut g, from(q, s), usize::from(expected), None);
        assert_eq!(g.counter_count(s, P), u32::from(expected));
    }
}
fn life_cases(c: &Case) {
    let mut g = game();
    let s = put(&mut g, &c.def, A);
    match c.id {
        3469 => {
            let y = unit(&mut g, A, 2, 5);
            grant(&mut g, y, StaticAbility::lifelink());
            attach(&mut g, s, y);
            let s2 = put(&mut g, &c.def, A);
            attach(&mut g, s2, y);
            hit(&mut g, y, B, 3);
            assert_eq!(life(&g, A), 23);
            let mut q = TriggerQueue::new();
            try_drain_pending_trigger_events(&mut g, &mut q).unwrap();
            run_queue(&mut g, q, 2, None);
            assert_eq!(life(&g, A), 29);
        }
        72108 => {
            let y = unit(&mut g, A, 5, 6);
            let b = unit(&mut g, B, 1, 1);
            attach(&mut g, s, y);
            let q = damage_step(&mut g, blocked(y, b));
            assert_eq!(g.damage_on(b), 5);
            run_queue(&mut g, q, 1, None);
            assert_eq!(life(&g, A), 25);
        }
        7097 => {
            let y = g.create_object_from_definition(&plain(), B, Zone::Hand);
            g.move_object_by_effect(y, BF).unwrap();
            trigger(&mut g, s, 1, None);
            assert_eq!(life(&g, B), 19);
            for yes in [false, true] {
                if yes {
                    hit(&mut g, s, B, 1);
                }
                let ogre = g.create_object_from_definition(
                    &named("Blood Ogre", "blood-ogre"),
                    A,
                    Zone::Stack,
                );
                let key = g.object(ogre).unwrap().stable_id;
                assert_eq!(
                    g.turn_store
                        .turn_history
                        .player_was_dealt_damage_this_turn(B),
                    yes
                );
                resolve(&mut g, StackEntry::new(ogre, A));
                let x = g.find_object_by_stable_id(key).unwrap();
                assert_eq!(g.object(x).unwrap().zone, BF);
                assert_eq!(
                    g.counter_count(x, P),
                    u32::from(yes),
                    "Blood Ogre, prior damage = {yes}"
                );
            }
        }
        73513 => {
            for _ in 0..2 {
                resolve(&mut g, ability(c, s, true, true));
            }
            act(&mut g, A, vec![Effect::gain_life(2)]);
            let mut q = TriggerQueue::new();
            try_drain_pending_trigger_events(&mut g, &mut q).unwrap();
            run_queue(&mut g, q, 2, None);
            assert_eq!(life(&g, B), 16);
        }
        56019 | 73410 => {
            g.write_life_total(B, 6);
            let blood = put(&mut g, &named("Exquisite Blood", "exquisite-blood"), A);
            act(&mut g, A, vec![Effect::gain_life(2)]);
            for n in [4, 2, 0] {
                trigger(&mut g, s, 1, Some(Target::Player(B)));
                assert_eq!(life(&g, B), n);
                if n != 0 {
                    trigger(&mut g, blood, 1, None);
                }
            }
            sba(&mut g);
            assert!(g.player(B).unwrap().has_lost);
            assert_eq!(life(&g, A), 26);
        }
        _ => unreachable!(),
    }
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "blocked" => blocked_many(c),
        "dealt" => dealt(c),
        "lethal" => lethal(c),
        "graves" => graves(c),
        "mass" => mass(c),
        "dragons" => dragons(c),
        "attacks" => attacks(c),
        "event" => event(c),
        "end" => end(c),
        "life" => life_cases(c),
        _ => unreachable!(),
    }
}
