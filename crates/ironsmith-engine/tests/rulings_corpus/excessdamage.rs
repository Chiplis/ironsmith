//! Noncombat damage, source identity, prevention and lethal thresholds.
use super::*;
use ironsmith::{
    Ability, AbilityKind, AttackTarget, AttackerInfo,
    CardType::*,
    ChooseSpec, ColorSet, CombatState, DecisionMaker, Effect, EffectContext, EffectExecutor,
    StackEntry, StaticAbility, Step, Subtype, Target, TriggerQueue, Until,
    continuous::{ContinuousEffect, EffectTarget, Modification},
    decision::SelectFirstDecisionMaker,
    decisions::context::{
        BooleanContext, NumberContext, SelectObjectsContext, SelectOptionsContext, TargetsContext,
    },
    effects::DealDamageEffect,
    game_loop::{
        execute_combat_damage_step, resolve_stack_entry_with, try_drain_pending_trigger_events,
    },
    game_loop::{put_triggers_on_stack_with_dm, queue_combat_damage_triggers},
    game_state::{TargetAssignment, TargetDistribution},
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
fn spell(g: &mut GameState, c: &Case) -> StackEntry {
    StackEntry::new(g.create_object_from_definition(&c.def, A, Zone::Stack), A)
}
fn count(g: &mut GameState, id: ObjectId) -> usize {
    let mut q = TriggerQueue::new();
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    q.entries.iter().filter(|x| x.source == id).count()
}
fn combat(id: ObjectId) -> CombatState {
    let mut t = CombatState::default();
    t.attackers.push(AttackerInfo {
        creature: id,
        target: AttackTarget::Player(B),
    });
    t
}
fn grant(g: &mut GameState, id: ObjectId, a: StaticAbility) {
    let src = g.new_object_id();
    g.effect_store.continuous_effects.add_effect(
        ContinuousEffect::new(
            src,
            A,
            EffectTarget::Specific(id),
            Modification::AddAbility(a),
        )
        .until(Until::EndOfTurn),
    );
    g.refresh_continuous_state().unwrap();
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
fn named(n: &str, r: &str) -> CardDefinition {
    super::subject(&serde_json::json!({"route":r,"faces":[n]})).remove(0)
}
fn put(g: &mut GameState, d: &CardDefinition, p: PlayerId) -> ObjectId {
    g.create_object_from_definition(d, p, Zone::Battlefield)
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
const M: CounterType = CounterType::MinusOneMinusOne;
fn unit(g: &mut GameState, p: PlayerId, power: i32, t: i32) -> ObjectId {
    let d = CardDefinitionBuilder::new(CardId::new(), "Guard")
        .card_types(vec![Creature])
        .power_toughness(PowerToughness::fixed(power, t))
        .build();
    put(g, &d, p)
}
fn red(g: &mut GameState) -> ObjectId {
    let d = CardDefinitionBuilder::new(CardId::new(), "Ember")
        .card_types(vec![Creature])
        .color_indicator(ColorSet::RED)
        .lifelink()
        .power_toughness(PowerToughness::fixed(2, 5))
        .build();
    put(g, &d, A)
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
fn delirium(g: &mut GameState) {
    for ty in [Instant, Sorcery, Land, Artifact] {
        let d = CardDefinitionBuilder::new(CardId::new(), "Delirium")
            .card_types(vec![ty])
            .build();
        g.create_object_from_definition(&d, A, Zone::Graveyard);
    }
}
#[derive(Default)]
struct Pick {
    to: Option<Target>,
    pay: u32,
    replacement: Option<ObjectId>,
    asked: bool,
}
impl DecisionMaker for Pick {
    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        c.can_accept
    }
    fn decide_number(&mut self, _: &GameState, c: &NumberContext) -> u32 {
        self.pay.clamp(c.min, c.max)
    }
    fn decide_options(&mut self, g: &GameState, c: &SelectOptionsContext) -> Vec<usize> {
        if let Some(id) = self.replacement {
            let legal = c.options.iter().filter(|x| x.legal).collect::<Vec<_>>();
            assert_eq!(c.player, B);
            assert_eq!(legal.len(), 2);
            self.asked = true;
            vec![
                legal
                    .iter()
                    .find(|x| x.object_id == Some(id))
                    .unwrap()
                    .index,
            ]
        } else {
            SelectFirstDecisionMaker.decide_options(g, c)
        }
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
fn trigger(g: &mut GameState, id: ObjectId, n: usize, to: Option<Target>) {
    let q = drain(g, id);
    run_queue(g, q, n, to);
}
fn energy(c: &Case) {
    if c.id == 834 {
        for leave in [false, true] {
            let mut g = game();
            let x = put(&mut g, &c.def, A);
            let src = unit(&mut g, A, 1, 1);
            hit(&mut g, src, B, 1);
            assert_eq!(life(&g, B), 19);
            let v = unit(&mut g, A, 1, 1);
            let exile = g.move_object_by_effect(v, Zone::Exile).unwrap();
            g.move_object_by_effect(exile, BF).unwrap();
            hit(&mut g, src, B, 1);
            assert_eq!(life(&g, B), 16);
            if leave {
                g.move_object_by_effect(x, Zone::Exile).unwrap();
            } else {
                g.next_turn();
            }
            hit(&mut g, src, B, 1);
            assert_eq!(life(&g, B), 15);
        }
    } else {
        for spend in [0, 2, 3] {
            let mut g = game();
            let id = put(&mut g, &c.def, A);
            let x = unit(&mut g, B, 1, 8);
            let spell = g.create_object_from_definition(
                &named("Harnessed Lightning", "harnessed-lightning"),
                A,
                Zone::Stack,
            );
            g.push_to_stack(StackEntry::new(spell, A).with_targets(vec![Target::Object(x)]));
            pop(
                &mut g,
                &mut Pick {
                    pay: spend,
                    ..Default::default()
                },
            );
            assert_eq!(g.damage_on(x), spend);
            assert_eq!(g.player(A).unwrap().energy_counters, 3 - spend);
            trigger(&mut g, id, 1, Some(Target::Player(B)));
            assert_eq!(life(&g, B), 17);
        }
    }
}
fn empower(g: &mut GameState, c: &Case) -> ObjectId {
    let d = if matches!(c.id, 61611 | 61613 | 61618) {
        &c.faces[1]
    } else {
        &c.faces[0]
    };
    let id = put(g, d, A);
    match c.id {
        830 | 831 | 838 => {
            let x = unit(g, A, 1, 1);
            g.move_object_by_effect(x, Zone::Exile).unwrap();
        }
        14681..=14684 => assert!(g.attach_object_to_target(id, AttachmentTarget::Player(B))),
        22899..=22901 => {
            g.add_counters(id, CounterType::Named("fire".into()), 2);
        }
        65059 | 65061 => {
            let e = ability(c, id, true, true).with_x(2);
            resolve(g, e);
        }
        67423..=67425 => delirium(g),
        _ => {}
    }
    g.refresh_continuous_state().unwrap();
    id
}
fn amplify(c: &Case) {
    let mut g = table(false);
    let id = empower(&mut g, c);
    let src = red(&mut g);
    let doubled = matches!(c.id,14681..=14684|67423..=67425);
    let ojer = matches!(c.id, 46475 | 46478 | 46479);
    let bonus = if matches!(c.id, 20270..=20272) { 1 } else { 2 };
    let amount = |n: i32| {
        if doubled {
            n * 2
        } else if ojer {
            n.max(4)
        } else {
            n + bonus
        }
    };
    match c.id {
        830 | 14683 | 20271 | 22899 | 46475 | 61611 | 65059 | 67423 => {
            let armor = put(&mut g, &named("Urza's Armor", "urza-s-armor"), B);
            for shield_first in [true, false] {
                let mut h = g.clone();
                h.push_to_stack(StackEntry::ability(
                    src,
                    A,
                    vec![Effect::deal_damage(1, ChooseSpec::SpecificPlayer(B))],
                ));
                let mut dm = Pick {
                    replacement: Some(if shield_first { armor } else { id }),
                    ..Default::default()
                };
                pop(&mut h, &mut dm);
                assert!(dm.asked);
                let n = if shield_first { 0 } else { amount(1) - 1 };
                assert_eq!((life(&h, A), life(&h, B)), (20 + n, 20 - n));
            }
        }
        831 | 22900 | 46479 | 61613 | 67424 => {
            let players = matches!(c.id, 46479 | 61613);
            let x = unit(&mut g, B, 1, 10);
            let ts = [
                Target::Player(B),
                if players {
                    Target::Player(C)
                } else {
                    Target::Object(x)
                },
            ];
            let d = named("Chandra's Pyrohelix", "chandra-s-pyrohelix");
            let s = g.create_object_from_definition(&d, A, Zone::Stack);
            let req = ironsmith::game_loop::extract_target_requirements_from_program_with_modes(
                &g,
                d.spell_effect.as_ref().unwrap(),
                A,
                Some(s),
                None,
            )
            .pop()
            .unwrap();
            for t in ts {
                assert!(req.legal_targets.contains(&t));
            }
            let mut e = StackEntry::new(s, A).with_targets(ts.to_vec());
            e.target_assignments.push(TargetAssignment {
                spec: req.spec.clone(),
                range: 0..2,
            });
            e.target_distributions.push(TargetDistribution {
                spec: req.spec,
                range: 0..2,
                allocations: vec![(ts[0], 1), (ts[1], 1)],
            });
            resolve(&mut g, e);
            assert_eq!(life(&g, B), 20 - amount(1));
            if players {
                assert_eq!(life(&g, C), 20 - amount(1));
            } else {
                assert_eq!(g.damage_on(x), amount(1) as u32);
            }
        }
        14682 | 20272 => {
            empower(&mut g, c);
            hit(&mut g, src, B, 2);
            let n = if doubled { 8 } else { 4 };
            assert_eq!((life(&g, A), life(&g, B)), (20 + n, 20 - n));
        }
        14681 => {
            let opp = unit(&mut g, B, 1, 1);
            hit(&mut g, opp, B, 2);
            assert_eq!(life(&g, B), 16);
            execute_combat_damage_step(&mut g, &combat(src), false);
            assert_eq!(life(&g, B), 12);
            hit(&mut g, src, C, 2);
            assert_eq!(life(&g, C), 18);
        }
        46478 => {
            g.push_to_stack(StackEntry::ability(
                src,
                A,
                vec![Effect::deal_damage(2, ChooseSpec::SpecificPlayer(B))],
            ));
            g.add_counters(id, M, 3);
            assert_eq!(g.current_power(id), Some(1));
            pop(&mut g, &mut Pick::default());
            assert_eq!(life(&g, B), 18);
            g.remove_counters(id, M, 3, None, None);
            hit(&mut g, src, B, 2);
            assert_eq!(life(&g, B), 14);
        }
        _ => {
            hit(&mut g, src, B, 3);
            assert_eq!((life(&g, A), life(&g, B)), (20 + amount(3), 20 - amount(3)));
        }
    }
}
fn events(c: &Case) {
    if c.id == 65060 {
        for n in [2, 4, 5] {
            let mut g = game();
            stock(&mut g, 3);
            let id = put(&mut g, &c.def, A);
            let x = unit(&mut g, B, 1, 4);
            g.mark_damage(x, 2);
            wound(&mut g, id, x, n);
            trigger(&mut g, id, usize::from(n == 4), None);
            assert_eq!(g.player(A).unwrap().hand.len(), usize::from(n == 4));
        }
        return;
    }
    let mut g = table(false);
    stock(&mut g, 16);
    let id = put(&mut g, &c.faces[0], A);
    let src = unit(&mut g, A, 2, 8);
    let fear = matches!(c.id, 23056..=23058);
    let targets = [B, C, PlayerId(3)].map(|p| unit(&mut g, p, 2, 10));
    if fear {
        hit(&mut g, src, B, 2);
        assert_eq!(count(&mut g, id), 0);
        delirium(&mut g);
    }
    let base = g.current_power(id);
    g.turn.phase = Phase::Combat;
    g.turn.step = Some(Step::CombatDamage);
    let ev = execute_combat_damage_step(&mut g, &combat(src), false);
    let mut q = TriggerQueue::new();
    queue_combat_damage_triggers(&mut g, &ev, &mut q);
    try_drain_pending_trigger_events(&mut g, &mut q).unwrap();
    assert!(!q.entries.iter().any(|x| x.source == id));
    let s = g.create_object_from_definition(&named("Flame Rift", "flame-rift"), A, Zone::Stack);
    resolve(&mut g, StackEntry::new(s, A));
    trigger(&mut g, id, 3, None);
    if fear {
        for x in targets {
            assert_eq!(g.damage_on(x), 4);
        }
    } else if c.id == 73174 {
        assert_eq!(g.player(A).unwrap().library.len(), 4);
    } else {
        let bonus = if matches!(c.id, 10777 | 10778) { 9 } else { 3 };
        assert_eq!(g.current_power(id), Some(base.unwrap() + bonus));
        if c.id == 10767 {
            assert!(g.object_has_ability(id, &StaticAbility::double_strike()));
        }
        if matches!(c.id, 75244 | 75245) {
            assert_eq!(g.current_power(src), Some(5));
        }
    }
}
fn block(c: &Case) {
    let mut g = game();
    let id = put(&mut g, &c.def, A);
    let x = unit(&mut g, A, 2, 3);
    let z = unit(&mut g, B, 2, 8);
    g.turn.phase = Phase::Combat;
    g.turn.step = Some(Step::CombatDamage);
    if matches!(c.id, 14394 | 65111 | 67606) {
        if c.id == 67606 && g.counter_count(id, CounterType::Loyalty) == 0 {
            g.add_counters(id, CounterType::Loyalty, 5);
        }
        let s = g.create_object_from_definition(
            &named("Hour of Devastation", "hour-of-devastation"),
            B,
            Zone::Stack,
        );
        resolve(&mut g, StackEntry::new(s, B));
        assert_eq!(g.damage_on(z), 5);
        assert_eq!(g.damage_on(x), 0);
        if c.id == 67606 {
            assert_eq!(g.counter_count(id, CounterType::Loyalty), 0);
        } else {
            assert_eq!(g.damage_on(id), 5);
        }
        ironsmith::apply_state_based_actions(&mut g).unwrap();
        assert!(!g.battlefield.contains(&id));
        assert!(g.battlefield.contains(&x));
        wound(&mut g, z, x, 1);
        assert_eq!(g.damage_on(x), 1);
    } else {
        if c.id == 40245 {
            assert!(g.attach_object_to_target(id, AttachmentTarget::Object(x)));
        }
        wound(&mut g, z, x, 2);
        assert_eq!(g.damage_on(x), 0);
        hit(&mut g, z, A, 2);
        assert_eq!(life(&g, A), if c.id == 6812 { 20 } else { 18 });
        let mut t = combat(x);
        t.blockers.insert(x, vec![z]);
        t.blocked_attackers.insert(x);
        execute_combat_damage_step(&mut g, &t, false);
        assert_eq!(g.damage_on(x), 2);
    }
}
fn blocked(g: &mut GameState, x: ObjectId, z: ObjectId) -> TriggerQueue {
    let mut t = combat(x);
    t.blockers.insert(x, vec![z]);
    t.blocked_attackers.insert(x);
    g.turn.phase = Phase::Combat;
    g.turn.step = Some(Step::CombatDamage);
    let ev = execute_combat_damage_step(g, &t, false);
    let mut q = TriggerQueue::new();
    queue_combat_damage_triggers(g, &ev, &mut q);
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    q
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
fn wither(c: &Case) {
    let mut g = game();
    let x = unit(&mut g, A, 2, 2);
    let id = if c.id == 5214 {
        enter(&mut g, c, Some(Target::Object(x)))
    } else {
        put(&mut g, &c.def, A)
    };
    let z = unit(&mut g, B, 4, 4);
    match c.id {
        61004 | 61005 => {
            let controller = if c.id == 61004 { B } else { A };
            let action = Effect::new(ironsmith::effects::FightEffect::new(
                ChooseSpec::SpecificObject(x),
                ChooseSpec::SpecificObject(z),
            ));
            resolve(
                &mut g,
                StackEntry::ability(
                    if controller == A { id } else { z },
                    controller,
                    vec![action],
                ),
            );
            assert_eq!(g.damage_on(x), 4);
            assert_eq!(g.counter_count(x, M), 0);
            assert_eq!(g.damage_on(z), 0);
            assert_eq!(g.counter_count(z, M), 2);
        }
        61006 => {
            let prevent = put(&mut g, &named("Mark of Asylum", "mark-of-asylum"), B);
            for replace in [false, true] {
                let mut h = g.clone();
                h.push_to_stack(StackEntry::ability(
                    x,
                    A,
                    vec![Effect::deal_damage(2, ChooseSpec::SpecificObject(z))],
                ));
                let mut dm = Pick {
                    replacement: Some(if replace { id } else { prevent }),
                    ..Default::default()
                };
                pop(&mut h, &mut dm);
                assert!(dm.asked);
                assert_eq!(h.damage_on(z), 0);
                assert_eq!(h.counter_count(z, M), if replace { 2 } else { 0 });
            }
        }
        61007 => {
            put(&mut g, &named("Mark of Asylum", "mark-of-asylum"), B);
            DealDamageEffect::new(2, ChooseSpec::SpecificObject(z))
                .with_unpreventable(true)
                .execute(&mut g, &mut EffectContext::new_default(x, A))
                .unwrap();
            assert_eq!(g.damage_on(z), 0);
            assert_eq!(g.counter_count(z, M), 2);
        }
        _ => {
            let source = if matches!(c.id, 5214 | 41181) { x } else { id };
            if c.id == 5214 {
                pop(&mut g, &mut Pick::default());
                assert_eq!(
                    g.object(id).unwrap().attached_to,
                    Some(AttachmentTarget::Object(x))
                );
            }
            let victim = unit(&mut g, B, 1, 20);
            let p = g.current_power(source).unwrap();
            wound(&mut g, source, victim, 2);
            assert_eq!(g.counter_count(victim, M), 2);
            blocked(&mut g, source, victim);
            assert_eq!(g.counter_count(victim, M), 2 + p as u32);
            assert_eq!(g.damage_on(victim), 0);
        }
    }
}
fn goblin(c: &Case) {
    for mode in 0..4 {
        let mut g = table(false);
        let id = put(&mut g, &c.def, A);
        let src = unit(&mut g, C, 2, 3);
        g.remove_summoning_sickness(id);
        if mode == 0 {
            effect(&mut g, src, Effect::lose_life(3));
        } else if mode == 1 {
            put(&mut g, &named("Blessed Sanctuary", "blessed-sanctuary"), B);
            hit(&mut g, src, B, 4);
            assert_eq!(life(&g, B), 20);
        } else {
            hit(&mut g, src, B, 4);
            let theirs = unit(&mut g, B, 2, 4);
            effect(&mut g, theirs, Effect::gain_life(6));
            assert_eq!(life(&g, B), 22);
            if mode == 3 {
                g.next_turn();
                g.turn.active_player = A;
            }
        }
        g.turn.phase = Phase::Combat;
        g.turn.step = Some(Step::DeclareAttackers);
        assert_eq!(ironsmith::can_attack(g.object(id).unwrap(), &g), mode == 2);
        if mode == 2 {
            assert!(super::myriad::attacks(&g, &[(id, C)]));
        }
    }
}
fn excess(c: &Case) {
    if c.id == 69146 {
        let mut g = game();
        let src = put(&mut g, &c.faces[0], A);
        let x = unit(&mut g, B, 2, 2);
        let y = unit(&mut g, B, 2, 3);
        let z = unit(&mut g, A, 1, 1);
        wound(&mut g, z, x, 8);
        trigger(&mut g, src, 1, Some(Target::Object(y)));
        assert_eq!(g.damage_on(y), 6);
        trigger(&mut g, src, 1, Some(Target::Player(B)));
        assert_eq!(life(&g, B), 17);
        return;
    }
    for mode in 0..=if c.id == 44389 { 3 } else { 1 } {
        let mut g = game();
        stock(&mut g, 12);
        let power = match c.id {
            3074 | 3078 => 4,
            44388 | 44389 => 5,
            47507 => 2,
            _ => 6,
        };
        let marked = if mode % 2 == 0 { 0 } else { 1 };
        let death = matches!(c.id, 3078 | 13885);
        let walker = matches!(c.id, 44389 | 73123);
        let x = if walker {
            let battle = mode >= 2;
            let mut d = CardDefinitionBuilder::new(CardId::new(), "Target")
                .card_types(vec![if battle { Battle } else { Planeswalker }]);
            let health = (power - marked) as u32;
            d = if battle {
                d.defense(health)
            } else {
                d.loyalty(health)
            };
            let x = put(&mut g, &d.build(), B);
            let k = if battle {
                CounterType::Defense
            } else {
                CounterType::Loyalty
            };
            if g.counter_count(x, k) == 0 {
                g.add_counters(x, k, health);
            }
            assert_eq!(g.counter_count(x, k), health);
            x
        } else {
            let x = unit(&mut g, B, 1, if death { 10 } else { power });
            if marked > 0 {
                g.mark_damage(x, marked as u32);
            }
            x
        };
        let extra = if death { power - 1 } else { marked };
        let ts = vec![Target::Object(x)];
        match c.id {
            3074 | 3078 => {
                let e = spell(&mut g, c).with_targets(ts);
                let o = g.object_mut(e.object_id).unwrap();
                o.mana_spent_to_cast.red = 2;
                o.mana_spent_to_cast.green = 1;
                o.mana_spent_to_cast.blue = 1;
                o.mana_spent_to_cast.white = 1;
                if death {
                    o.abilities_mut()
                        .push(Ability::static_ability(StaticAbility::deathtouch()));
                }
                resolve(&mut g, e);
                assert_eq!(g.damage_on(x), (power + marked) as u32);
                assert_eq!(g.exile.len(), extra as usize);
            }
            13880 | 13885 => {
                let id = put(&mut g, &c.faces[0], A);
                if death {
                    grant(&mut g, id, StaticAbility::deathtouch());
                }
                resolve(&mut g, ability(c, id, false, false).with_targets(ts));
                assert_eq!(g.damage_on(x), (power + marked) as u32);
                assert_eq!(life(&g, A), 20 + extra);
            }
            44388 | 44389 => {
                struct Look(usize);
                impl DecisionMaker for Look {
                    fn view_cards(
                        &mut self,
                        _: &GameState,
                        p: PlayerId,
                        ids: &[ObjectId],
                        _: &ironsmith::decisions::context::ViewCardsContext,
                    ) {
                        assert_eq!(p, A);
                        self.0 = self.0.max(ids.len());
                    }
                    fn decide_objects(
                        &mut self,
                        _: &GameState,
                        c: &SelectObjectsContext,
                    ) -> Vec<ObjectId> {
                        self.0 = self.0.max(c.candidates.len());
                        c.candidates
                            .iter()
                            .filter(|x| x.legal)
                            .map(|x| x.id)
                            .take(c.min)
                            .collect()
                    }
                    fn decide_boolean(&mut self, _: &GameState, _: &BooleanContext) -> bool {
                        true
                    }
                }
                let mut dm = Look(0);
                let e = spell(&mut g, c).with_targets(ts);
                g.push_to_stack(e);
                resolve_stack_entry_with(&mut g, &mut dm)
                    .unwrap()
                    .expect_complete();
                assert_eq!(dm.0, extra as usize);
            }
            73122 | 73123 => {
                let e = spell(&mut g, c).with_targets(ts);
                resolve(&mut g, e);
                let jace = g
                    .battlefield
                    .iter()
                    .copied()
                    .filter(|&id| g.current_has_subtype(id, Subtype::Jace))
                    .collect::<Vec<_>>();
                assert_eq!(jace.len(), usize::from(extra > 0));
                if extra > 0 {
                    assert_eq!(g.counter_count(jace[0], CounterType::Loyalty), extra as u32);
                }
            }
            47507 => {
                let id = put(&mut g, &c.def, A);
                let mut q = blocked(&mut g, id, x);
                q.entries.retain(|e| e.source == id);
                run_queue(&mut g, q, usize::from(extra > 0), None);
                assert_eq!(g.player(A).unwrap().energy_counters, extra as u32);
            }
            52262 => {
                let id = put(&mut g, &c.def, A);
                grant(&mut g, x, StaticAbility::indestructible());
                g.turn.phase = Phase::Combat;
                g.turn.step = Some(Step::DeclareAttackers);
                g.remove_summoning_sickness(id);
                let mut t = CombatState::default();
                let mut q = TriggerQueue::new();
                ironsmith::apply_attacker_declarations(
                    &mut g,
                    &mut t,
                    &mut q,
                    &[ironsmith::AttackerDeclaration {
                        creature: id,
                        target: AttackTarget::Player(B),
                    }],
                )
                .unwrap();
                g.combat = Some(t);
                run_queue(&mut g, q, 1, Some(Target::Object(x)));
                assert_eq!(g.damage_on(x), 6);
                assert_eq!(life(&g, B), 20 - extra);
            }
            7636 => {
                let food = unit(&mut g, A, 6, 6);
                let id = put(&mut g, &c.def, A);
                let e = ability(c, id, false, false);
                g.push_to_stack(e);
                pop(&mut g, &mut Pick::default());
                assert!(!g.battlefield.contains(&food));
                trigger(&mut g, id, 1, Some(Target::Object(x)));
                assert_eq!(g.damage_on(x), 6 + marked as u32);
                let total = g
                    .battlefield
                    .iter()
                    .filter(|&&id| g.current_has_subtype(id, Subtype::Army))
                    .map(|&id| g.counter_count(id, P))
                    .sum::<u32>();
                assert_eq!(total, extra as u32);
            }
            _ => unreachable!(),
        }
    }
}
fn other(c: &Case) {
    let mut g = game();
    match c.id {
        32883 => {
            let x = unit(&mut g, A, 1, 3);
            let y = unit(&mut g, A, 2, 3);
            let z = unit(&mut g, A, 2, 3);
            let mut t = combat(x);
            t.attackers.push(AttackerInfo {
                creature: y,
                target: AttackTarget::Player(B),
            });
            execute_combat_damage_step(&mut g, &t, false);
            assert_eq!(life(&g, B), 17);
            hit(&mut g, z, B, 2);
            g.move_object_by_effect(y, Zone::Graveyard).unwrap();
            let s = g.create_object_from_definition(&c.faces[1], A, Zone::Stack);
            resolve(&mut g, StackEntry::new(s, A));
            assert_eq!(
                g.battlefield
                    .iter()
                    .filter(|&&v| g.current_has_subtype(v, Subtype::Treasure))
                    .count(),
                2
            );
        }
        61844..=61846 => {
            let src = put(&mut g, &c.def, A);
            let mut t = combat(src);
            let x = unit(&mut g, B, 3, 4);
            let y = unit(&mut g, B, 4, 4);
            t.blockers.insert(src, vec![x, y]);
            t.blocked_attackers.insert(src);
            if c.id == 61844 {
                put(&mut g, &named("Blessed Sanctuary", "blessed-sanctuary"), B);
            }
            let ev = execute_combat_damage_step(&mut g, &t, false);
            let mut q = TriggerQueue::new();
            queue_combat_damage_triggers(&mut g, &ev, &mut q);
            try_drain_pending_trigger_events(&mut g, &mut q).unwrap();
            q.entries.retain(|e| e.source == src);
            assert_eq!(g.damage_on(src), 7);
            ironsmith::apply_state_based_actions(&mut g).unwrap();
            assert!(!g.battlefield.contains(&src));
            run_queue(&mut g, q, 1, Some(Target::Player(B)));
            assert_eq!(life(&g, B), if c.id == 61844 { 20 } else { 13 });
        }
        66883..=66886 => {
            let id = put(&mut g, &c.def, A);
            hit(&mut g, id, B, 1);
            hit(&mut g, id, B, 3);
            assert_eq!(life(&g, B), 16);
            let mut src = id;
            match c.id {
                66883 => {
                    let h = g.move_object_by_effect(id, Zone::Hand).unwrap();
                    src = g.move_object_by_effect(h, BF).unwrap();
                }
                66884 => {
                    effect(
                        &mut g,
                        id,
                        Effect::phase_out(ChooseSpec::SpecificObject(id)),
                    );
                    assert!(g.is_phased_out(id));
                    g.phase_in(id);
                }
                66885 => {
                    g.set_current_controller(id, B).unwrap();
                    g.turn.active_player = B;
                }
                _ => {}
            }
            g.turn.phase = Phase::Beginning;
            g.turn.step = Some(Step::Upkeep);
            let mut q = TriggerQueue::new();
            ironsmith::generate_and_queue_step_triggers(&mut g, &mut q);
            q.entries.retain(|e| e.source == src);
            run_queue(&mut g, q, 1, None);
            assert_eq!(
                life(&g, B),
                if matches!(c.id, 66884 | 66886) {
                    15
                } else {
                    16
                }
            );
            assert_eq!(life(&g, A), 20);
        }
        75067 | 75068 | 75070 => {
            stock(&mut g, 4);
            let a = unit(&mut g, A, 1, 5);
            let b = unit(&mut g, A, 1, 5);
            if c.id == 75068 {
                put(&mut g, &named("Mark of Asylum", "mark-of-asylum"), A);
            }
            let id = enter(&mut g, c, None);
            if c.id == 75067 {
                g.move_object_by_effect(id, Zone::Exile).unwrap();
            }
            pop(&mut g, &mut Pick::default());
            assert_eq!(
                g.damage_on(a) + g.damage_on(b),
                if c.id == 75068 { 0 } else { 2 }
            );
            assert_eq!(
                g.player(A).unwrap().hand.len(),
                1,
                "draw after accepting Wicked Guardian's offer"
            );
        }
        _ => unreachable!(),
    }
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "energy" => energy(c),
        "amplify" => amplify(c),
        "count" => events(c),
        "block" => block(c),
        "excess" => excess(c),
        "wither" => wither(c),
        "goblin" => goblin(c),
        "other" => other(c),
        _ => unreachable!(),
    }
}
