//! Snapshot attack, block, resolution and damage-step values separately.
use super::*;
use ironsmith::{
    AbilityKind, AttackTarget as At, AttackerDeclaration, CombatState, DecisionMaker, StackEntry,
    StaticAbility as S, Step, Target, TriggerQueue, Until,
    combat_state::is_attacking,
    continuous::{ContinuousEffect, EffectTarget, Modification},
    decision::{BlockerDeclaration, SelectFirstDecisionMaker as First},
    decisions::context::{BooleanContext, TargetsContext},
    game_loop::{
        apply_attacker_declarations_with_dm, apply_multiplayer_blocker_declarations,
        put_triggers_on_stack_with_dm, resolve_stack_entry_with,
    },
    object::AttachmentTarget,
};
const C: PlayerId = PlayerId(2);
fn named(name: &str) -> CardDefinition {
    let route = name.to_ascii_lowercase().replace(",", "").replace(' ', "-");
    subject(&json!({"route":route,"faces":[name]})).remove(0)
}
fn place(g: &mut GameState, p: PlayerId, d: &CardDefinition) -> ObjectId {
    let x = g.create_object_from_definition(d, p, Zone::Battlefield);
    g.remove_summoning_sickness(x);
    x
}
fn unit() -> CardDefinition {
    CardDefinitionBuilder::new(CardId::new(), "Witness")
        .card_types(vec![CardType::Creature])
        .power_toughness(PowerToughness::fixed(3, 4))
        .build()
}
fn body(g: &mut GameState, p: PlayerId) -> ObjectId {
    place(g, p, &unit())
}
fn grant(g: &mut GameState, x: ObjectId, s: S) {
    let src = g.new_object_id();
    g.effect_store.continuous_effects.add_effect(
        ContinuousEffect::new(
            src,
            A,
            EffectTarget::Specific(x),
            Modification::AddAbility(s),
        )
        .until(Until::EndOfTurn),
    );
    g.refresh_continuous_state().unwrap();
}
struct Choose(bool, Option<ObjectId>);
impl DecisionMaker for Choose {
    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        self.0 && c.can_accept
    }
    fn decide_targets(&mut self, g: &GameState, c: &TargetsContext) -> Vec<Target> {
        if let Some(t) = self.1 {
            assert!(c.requirements[0].legal_targets.contains(&Target::Object(t)));
            vec![Target::Object(t)]
        } else {
            First.decide_targets(g, c)
        }
    }
}
fn resolve(g: &mut GameState, yes: bool) {
    resolve_stack_entry_with(g, &mut Choose(yes, None))
        .unwrap()
        .expect_complete();
    g.refresh_continuous_state().unwrap();
}
fn entry(g: &GameState, s: ObjectId, activated: bool, n: usize, ts: Vec<Target>) -> StackEntry {
    let (i, es) = g
        .current_abilities(s)
        .unwrap()
        .into_iter()
        .enumerate()
        .filter_map(|(i, a)| match a.kind {
            AbilityKind::Activated(a) if activated => Some((i, a.effects)),
            AbilityKind::Triggered(a) if !activated => Some((i, a.effects)),
            _ => None,
        })
        .nth(n)
        .expect("printed ability");
    let obj = g.object(s).unwrap();
    StackEntry::ability(s, g.current_controller(s).unwrap(), es)
        .with_ability_index(i)
        .with_source_info(obj.stable_id, obj.name.to_string())
        .with_targets(ts)
}
fn stage(g: &mut GameState, s: ObjectId, act: bool, n: usize, ts: Vec<Target>) {
    let e = entry(g, s, act, n, ts);
    g.push_to_stack(e);
    resolve(g, true);
}
fn spell(g: &mut GameState, d: &CardDefinition, p: PlayerId, ts: Vec<Target>) {
    let s = g.create_object_from_definition(d, p, Zone::Stack);
    g.push_to_stack(StackEntry::new(s, p).with_targets(ts));
    resolve(g, true)
}
fn attack(g: &mut GameState, pairs: &[(ObjectId, At)]) -> Result<TriggerQueue, String> {
    g.turn.phase = Phase::Combat;
    g.turn.step = Some(Step::DeclareAttackers);
    g.mark_combat_phase_started();
    g.refresh_continuous_state().unwrap();
    let mut co = CombatState::default();
    let mut q = TriggerQueue::new();
    let ds = pairs
        .iter()
        .map(|(x, t)| AttackerDeclaration {
            creature: *x,
            target: t.clone(),
        })
        .collect::<Vec<_>>();
    apply_attacker_declarations_with_dm(g, &mut co, &mut q, &ds, &mut Choose(true, None))
        .map_err(|e| format!("{e:?}"))?;
    g.combat = Some(co);
    g.refresh_continuous_state().unwrap();
    Ok(q)
}
fn start(g: &mut GameState, xs: &[ObjectId]) -> TriggerQueue {
    attack(
        g,
        &xs.iter().map(|&x| (x, At::Player(B))).collect::<Vec<_>>(),
    )
    .unwrap()
}
fn trig(g: &mut GameState, mut q: TriggerQueue, s: ObjectId, t: Option<ObjectId>, n: usize) {
    q.entries.retain(|e| e.source == s);
    assert_eq!(q.entries.len(), n);
    put_triggers_on_stack_with_dm(g, &mut q, &mut Choose(true, t)).unwrap();
    assert_eq!(g.stack.len(), n);
}
use ironsmith::{
    CardType as T, ChooseSpec, Effect, Subtype,
    combat_state::is_blocked,
    continuous::PtSublayer,
    decisions::context::SelectObjectsContext,
    game_loop::{check_and_apply_sbas, try_drain_pending_trigger_events},
};
const PLUS: CounterType = CounterType::PlusOnePlusOne;
fn change(g: &mut GameState, x: ObjectId, m: Modification) {
    let src = g.new_object_id();
    g.effect_store.continuous_effects.add_effect(
        ContinuousEffect::new(src, A, EffectTarget::Specific(x), m).until(Until::EndOfTurn),
    );
    g.refresh_continuous_state().unwrap();
}
fn set(g: &mut GameState, x: ObjectId, p: i32, t: i32) {
    change(
        g,
        x,
        Modification::SetPowerToughness {
            power: p.into(),
            toughness: t.into(),
            sublayer: PtSublayer::Setting,
        },
    )
}
fn power(g: &GameState, x: ObjectId) -> i32 {
    g.current_power(x).unwrap()
}
fn pending(g: &mut GameState) -> TriggerQueue {
    let mut q = TriggerQueue::new();
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    q
}
fn block(g: &mut GameState, ds: &[(ObjectId, ObjectId)]) -> TriggerQueue {
    g.turn.step = Some(Step::DeclareBlockers);
    let mut co = g.combat.take().unwrap();
    let mut q = TriggerQueue::new();
    let ds = ds
        .iter()
        .map(|&(blocker, blocking)| BlockerDeclaration { blocker, blocking })
        .collect::<Vec<_>>();
    apply_multiplayer_blocker_declarations(g, &mut co, &mut q, &ds).unwrap();
    g.combat = Some(co);
    g.refresh_continuous_state().unwrap();
    q
}
fn damage_step(g: &mut GameState, first: bool) -> TriggerQueue {
    g.turn.step = Some(Step::CombatDamage);
    let co = g.combat.clone().unwrap();
    let es = ironsmith::execute_combat_damage_step(g, &co, first);
    let mut q = TriggerQueue::new();
    ironsmith::queue_combat_damage_triggers(g, &es, &mut q);
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    q
}
fn attach(g: &mut GameState, s: ObjectId, x: ObjectId) {
    assert!(g.attach_object_to_target(s, AttachmentTarget::Object(x)));
    g.refresh_continuous_state().unwrap();
}
fn leave(g: &mut GameState, x: ObjectId) {
    g.move_object_by_effect(x, Zone::Exile).unwrap();
    g.refresh_continuous_state().unwrap();
}
fn active(g: &GameState, x: ObjectId) -> bool {
    is_attacking(g.combat.as_ref().unwrap(), x)
}
fn sub(g: &mut GameState, p: PlayerId, t: Subtype) -> ObjectId {
    let d = CardDefinitionBuilder::new(CardId::new(), "Soldier")
        .card_types(vec![T::Creature])
        .subtypes(vec![t])
        .power_toughness(PowerToughness::fixed(3, 4))
        .build();
    place(g, p, &d)
}
fn sba(g: &mut GameState) {
    check_and_apply_sbas(g, &mut TriggerQueue::new()).unwrap();
}
fn resolve_all(g: &mut GameState) {
    while !g.stack.is_empty() {
        resolve(g, true)
    }
}
fn table() -> GameState {
    let mut g = GameState::new(vec!["A".into(), "B".into(), "C".into()], 20);
    g.turn.active_player = A;
    g.turn.priority_player = Some(A);
    g.turn.turn_number = 3;
    g.turn.phase = Phase::FirstMain;
    g.turn.step = None;
    g
}
fn deal(g: &mut GameState, x: ObjectId, t: ChooseSpec, n: i32) -> TriggerQueue {
    let p = g.current_controller(x).unwrap();
    g.push_to_stack(StackEntry::ability(x, p, vec![Effect::deal_damage(n, t)]));
    resolve(g, true);
    pending(g)
}
fn fill(g: &mut GameState, p: PlayerId, z: Zone, n: usize) {
    for _ in 0..n {
        g.create_object_from_definition(&unit(), p, z);
    }
}
fn life(g: &GameState, p: PlayerId) -> i32 {
    g.player(p).unwrap().life
}
fn hand(g: &GameState, p: PlayerId) -> usize {
    g.player(p).unwrap().hand.len()
}
fn count(q: &TriggerQueue, x: ObjectId) -> usize {
    q.entries.iter().filter(|e| e.source == x).count()
}
fn pw(g: &mut GameState, p: PlayerId, l: u32) -> ObjectId {
    let d = CardDefinitionBuilder::new(CardId::new(), "Walker")
        .card_types(vec![T::Planeswalker])
        .loyalty(l)
        .build();
    let x = place(g, p, &d);
    assert_eq!(g.counter_count(x, CounterType::Loyalty), l);
    x
}
fn combat(g: &mut GameState, x: ObjectId, b: Option<ObjectId>, first: bool) -> TriggerQueue {
    start(g, &[x]);
    block(g, &b.into_iter().map(|b| (b, x)).collect::<Vec<_>>());
    damage_step(g, first)
}
fn player(c: &Case) {
    for normal in [false, true] {
        let mut g = game();
        let x = if matches!(c.id, 3466 | 17462 | 19690 | 30550 | 61750) {
            body(&mut g, A)
        } else {
            place(&mut g, A, &c.def)
        };
        let mut source = x;
        let b = body(&mut g, B);
        let land = place(&mut g, B, &named("Forest"));
        fill(&mut g, B, Zone::Hand, 3);
        fill(&mut g, A, Zone::Library, 4);
        match c.id {
            3466 => spell(&mut g, &c.def, A, vec![]),
            16839 => {
                set(&mut g, x, 6, 6);
                let mut h = g.clone();
                let q = deal(&mut h, x, ChooseSpec::SpecificPlayer(B), 5);
                assert_eq!(count(&q, x), 0);
            }
            17462 => source = place(&mut g, B, &c.def),
            19690 | 61750 => {
                source = place(&mut g, A, &c.def);
                attach(&mut g, source, x);
            }
            30550 => {
                let a = place(&mut g, B, &c.def);
                change(
                    &mut g,
                    x,
                    Modification::SetColors(
                        ironsmith::ColorSet::BLUE.union(ironsmith::ColorSet::BLACK),
                    ),
                );
                attach(&mut g, a, x);
                let mut h = g.clone();
                let q = deal(&mut h, x, ChooseSpec::SpecificPlayer(A), 1);
                assert!(q.entries.is_empty());
            }
            55129 => {
                place(&mut g, A, &named("Island"));
            }
            74333 => {
                g.create_object_from_definition(&named("Goblin Piker"), A, Zone::Hand);
            }
            75692 => {
                g.add_counters(x, CounterType::MinusOneMinusOne, 2).unwrap();
            }
            _ => (),
        }
        let hit = if normal {
            power(&g, x)
        } else if c.id == 16839 {
            6
        } else {
            1
        };
        let q = if normal {
            combat(&mut g, x, None, matches!(c.id, 37086 | 74333))
        } else {
            deal(&mut g, x, ChooseSpec::SpecificPlayer(B), hit)
        };
        assert_eq!(life(&g, B), 20 - hit);
        trig(
            &mut g,
            q,
            source,
            match c.id {
                3466 => Some(b),
                16839 => Some(land),
                _ => None,
            },
            if c.id == 30550 { 2 } else { 1 },
        );
        resolve_all(&mut g);
        match c.id {
            3466 => assert!(!g.battlefield.contains(&b)),
            16839 => assert!(!g.battlefield.contains(&land)),
            17462 => assert_eq!(hand(&g, A), 1),
            19690 => assert_eq!(hand(&g, B), 1),
            24396 => assert_eq!(life(&g, A), 20 - hit),
            30550 => assert_eq!((hand(&g, A), hand(&g, B)), (1, 2)),
            37086 | 61750 => assert_eq!(life(&g, A), 20 + hit),
            46403 | 74767 => assert_eq!(hand(&g, B), 2),
            55129 => assert_eq!(g.player(A).unwrap().graveyard.len(), 1),
            72381 => assert_eq!(hand(&g, A), 1),
            74333 => assert_eq!(hand(&g, A), 0),
            75692 => assert_eq!(g.counter_count(x, CounterType::MinusOneMinusOne), 0),
            _ => unreachable!(),
        }
    }
}
struct Aim(PlayerId);
impl DecisionMaker for Aim {
    fn decide_targets(&mut self, _: &GameState, c: &TargetsContext) -> Vec<Target> {
        let t = Target::Player(self.0);
        assert!(c.requirements.iter().any(|r| r.legal_targets.contains(&t)));
        vec![t]
    }
}
fn aimed(g: &mut GameState, mut q: TriggerQueue, x: ObjectId, p: PlayerId) {
    q.entries.retain(|e| e.source == x);
    assert_eq!(q.entries.len(), 1);
    put_triggers_on_stack_with_dm(g, &mut q, &mut Aim(p)).unwrap();
    resolve(g, true);
}
fn splash(c: &Case) {
    let mut g = table();
    let b = body(&mut g, B);
    set(&mut g, b, 1, 12);
    let obs = place(&mut g, A, &named("Bident of Thassa"));
    let quest = place(&mut g, A, &named("Quest for the Gemblades"));
    let x = if c.id == 3022 {
        body(&mut g, A)
    } else {
        place(&mut g, A, &c.def)
    };
    match c.id {
        1903 | 31919 | 73080 | 73081 => {
            let vincent = matches!(c.id, 73080 | 73081);
            if vincent {
                set(&mut g, x, 5, 5);
            }
            let hit = power(&g, x);
            let q = combat(&mut g, x, None, false);
            assert_eq!(count(&q, obs), 1);
            trig(&mut g, q, x, None, if vincent { 2 } else { 1 });
            if vincent {
                let mut h = g.clone();
                resolve_all(&mut h);
                assert_eq!(life(&h, C), 20);
                set(&mut g, x, 7, 7);
            }
            resolve_all(&mut g);
            assert_eq!(life(&g, C), 20 - hit);
            let q = pending(&mut g);
            assert_eq!((count(&q, x), count(&q, obs)), (0, 0));
        }
        3022 | 7998 | 23936 => {
            if c.id == 3022 {
                spell(&mut g, &c.def, A, vec![Target::Object(x)]);
            }
            let q = combat(&mut g, x, Some(b), false);
            assert_eq!(count(&q, obs), 0);
            if c.id == 7998 {
                aimed(&mut g, q, x, C);
            } else {
                let mut q = q;
                q.entries.retain(|e| e.source != quest);
                put_triggers_on_stack_with_dm(&mut g, &mut q, &mut First).unwrap();
                assert_eq!(g.stack.len(), 1);
                resolve(&mut g, true);
            }
            assert_eq!(life(&g, if c.id == 23936 { A } else { C }), 19);
            let q = pending(&mut g);
            assert_eq!((count(&q, obs), count(&q, quest)), (0, 0));
        }
        4977 => {
            let p = power(&g, x);
            let q = combat(&mut g, x, None, false);
            trig(&mut g, q, x, None, 1);
            resolve(&mut g, true);
            assert_eq!(g.damage_on(b), p as u32);
            assert_eq!(count(&pending(&mut g), quest), 0);
        }
        11013 => {
            let p = power(&g, x);
            let q = combat(&mut g, x, None, false);
            assert_eq!(life(&g, B), 20 - 2 * p);
            assert_eq!(count(&q, obs), 1);
        }
        32971 => {
            start(&mut g, &[x]);
            let q = block(&mut g, &[(b, x)]);
            trig(&mut g, q, x, None, 1);
            resolve(&mut g, true);
            assert_eq!(g.damage_on(b), 3);
            assert_eq!(count(&pending(&mut g), quest), 0);
            let q = damage_step(&mut g, false);
            assert_eq!(count(&q, quest), 1);
            assert_eq!(g.damage_on(b), 3 + power(&g, x) as u32);
        }
        51586 | 56682 => {
            let q = start(&mut g, &[x]);
            if c.id == 51586 {
                aimed(&mut g, q, x, B);
            } else {
                trig(&mut g, q, x, None, 1);
                resolve(&mut g, true);
            }
            assert_eq!(life(&g, B), 19);
            assert_eq!(count(&pending(&mut g), obs), 0);
            block(&mut g, &[]);
            assert_eq!(count(&damage_step(&mut g, false), obs), 1);
        }
        _ => unreachable!(),
    }
}
struct All;
impl DecisionMaker for All {
    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        c.can_accept
    }
    fn decide_objects(&mut self, _: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
        c.candidates
            .iter()
            .filter(|a| a.legal)
            .take(c.max.unwrap_or(c.candidates.len()))
            .map(|a| a.id)
            .collect()
    }
}
fn multi(c: &Case) {
    let mut g = game();
    let s = place(
        &mut g,
        if matches!(c.id, 29196 | 66289) { B } else { A },
        &c.def,
    );
    fill(&mut g, A, Zone::Library, 6);
    match c.id {
        2828 | 34453 | 51251 => {
            let x = if c.id == 51251 { body(&mut g, A) } else { s };
            set(&mut g, x, 6, 7);
            let b = body(&mut g, B);
            let d = body(&mut g, B);
            set(&mut g, b, 2, 2);
            set(&mut g, d, 3, 2);
            start(&mut g, &[x]);
            block(&mut g, &[(b, x), (d, x)]);
            g.turn_store
                .combat_damage_assignments
                .insert(x, [(b, 3), (d, 3)].into_iter().collect());
            let q = damage_step(&mut g, false);
            assert!(g.damage_on(b) > 0 && g.damage_on(d) > 0);
            if c.id == 34453 {
                assert_eq!(g.damage_on(x), 0);
                assert_eq!(g.counter_count(x, PLUS), 2);
            } else {
                let n = if c.id == 2828 { 1 } else { 2 };
                trig(&mut g, q, s, None, n);
                resolve_all(&mut g);
                if c.id == 2828 {
                    assert_eq!(g.player(A).unwrap().library.len(), 5);
                } else {
                    assert_eq!(g.counter_count(s, CounterType::Quest), 2);
                }
            }
        }
        46561 => {
            for n in 0..=2 {
                let mut h = g.clone();
                fill(&mut h, B, Zone::Hand, n);
                let q = combat(&mut h, s, None, false);
                trig(&mut h, q, s, None, 1);
                resolve(&mut h, true);
                assert_eq!(hand(&h, B), 0);
                assert_eq!(h.player(B).unwrap().graveyard.len(), n);
            }
        }
        50462 | 74332 => {
            if c.id == 74332 {
                for _ in 0..2 {
                    g.create_object_from_definition(&named("Goblin Piker"), A, Zone::Hand);
                }
            }
            start(&mut g, &[s]);
            block(&mut g, &[]);
            for (i, first) in [true, false].into_iter().enumerate() {
                let q = damage_step(&mut g, first);
                trig(&mut g, q, s, None, 1);
                resolve_stack_entry_with(&mut g, &mut All)
                    .unwrap()
                    .expect_complete();
                if c.id == 50462 {
                    assert_eq!(g.exile.len(), i + 1);
                } else {
                    assert_eq!(hand(&g, A), 1 - i);
                }
            }
        }
        65261 | 65264 | 65265 => {
            let x = body(&mut g, A);
            let y = body(&mut g, if c.id == 65264 { B } else { A });
            let ts = if c.id == 65264 {
                vec![Target::Object(y)]
            } else {
                vec![Target::Object(x), Target::Object(y)]
            };
            stage(&mut g, s, true, 0, ts);
            if c.id == 65265 {
                leave(&mut g, s);
            }
            if c.id == 65264 {
                start(&mut g, &[x]);
                block(&mut g, &[(y, x)]);
            } else {
                start(&mut g, &[x, y]);
                block(&mut g, &[]);
            }
            let mut q = damage_step(&mut g, false);
            let n = if c.id == 65264 { 1 } else { 2 };
            assert_eq!(q.entries.len(), n);
            put_triggers_on_stack_with_dm(&mut g, &mut q, &mut First).unwrap();
            resolve_all(&mut g);
            assert_eq!(hand(&g, A), n);
            assert_eq!(hand(&g, B), 0);
        }
        66289 => {
            let x = body(&mut g, A);
            let q = combat(&mut g, x, None, false);
            trig(&mut g, q, s, None, 1);
            resolve(&mut g, true);
            assert!(!g.battlefield.contains(&x));
            let spirit = *g
                .battlefield
                .iter()
                .find(|&&k| g.current_has_subtype(k, Subtype::Spirit))
                .unwrap();
            assert_eq!(g.current_controller(spirit), Some(B));
        }
        _ => {
            let x = if matches!(c.id, 38128 | 38129) {
                s
            } else {
                sub(&mut g, A, Subtype::Warrior)
            };
            let y = sub(&mut g, A, Subtype::Warrior);
            if matches!(c.id, 40077 | 62403) {
                grant(&mut g, x, S::lifelink());
                grant(&mut g, y, S::lifelink());
            }
            if c.id == 28762 {
                assert!(g.attach_object_to_target(s, AttachmentTarget::Player(B)));
                g.refresh_continuous_state().unwrap();
            }
            let initial = g.counter_count(s, CounterType::Time);
            start(&mut g, &[x, y]);
            block(&mut g, &[]);
            let q = damage_step(&mut g, false);
            if c.id == 29196 {
                assert_eq!(life(&g, B), 16);
                return;
            }
            if c.id == 28762 {
                assert_eq!(life(&g, B), 14);
            }
            let n = if c.id == 28762 { 1 } else { 2 };
            trig(&mut g, q, s, None, n);
            if c.id == 51634 {
                let mut h = g.clone();
                resolve(&mut h, false);
                resolve(&mut h, true);
                assert_eq!((life(&h, A), hand(&h, A)), (19, 1));
            }
            resolve_all(&mut g);
            match c.id {
                28762 => assert_eq!(life(&g, B), 7),
                38128 | 38129 => assert_eq!(g.counter_count(s, CounterType::Time), initial + 2),
                40077 => assert_eq!(g.counter_count(s, PLUS), 2),
                51634 => assert_eq!((life(&g, A), hand(&g, A)), (18, 2)),
                62403 => assert_eq!(life(&g, B), 12),
                _ => unreachable!(),
            }
        }
    }
}
fn blocked(c: &Case) {
    let mut g = game();
    let s = if matches!(c.id, 10435 | 53903 | 53904) {
        g.new_object_id()
    } else {
        place(
            &mut g,
            if matches!(c.id, 64516 | 74054) { B } else { A },
            &c.def,
        )
    };
    let x = match c.id {
        18616 | 30032 | 46186 | 46187 | 46190 | 62780 => s,
        28616 => sub(&mut g, A, Subtype::Archer),
        _ => body(&mut g, A),
    };
    let b = if matches!(c.id, 64516 | 74054) {
        s
    } else {
        body(&mut g, B)
    };
    match c.id {
        10435 | 19151 | 53903 | 53904 => {
            if c.id == 19151 {
                attach(&mut g, s, b);
            }
            start(&mut g, &[x]);
            let q = block(&mut g, &[(b, x)]);
            if c.id == 19151 {
                trig(&mut g, q, s, None, 1);
                resolve(&mut g, true);
            } else {
                spell(
                    &mut g,
                    &c.def,
                    A,
                    vec![if c.id == 10435 {
                        Target::Player(B)
                    } else {
                        Target::Object(b)
                    }],
                );
            }
            assert!(!g.battlefield.contains(&b));
            assert!(is_blocked(g.combat.as_ref().unwrap(), x));
            damage_step(&mut g, false);
            assert_eq!(
                life(&g, B),
                if matches!(c.id, 53903 | 53904) {
                    17
                } else {
                    20
                }
            );
        }
        18616 => {
            grant(&mut g, b, S::reach());
            set(&mut g, b, 1, 2);
            fill(&mut g, A, Zone::Library, 3);
            let q = combat(&mut g, x, Some(b), true);
            trig(&mut g, q, s, None, 1);
            resolve(&mut g, true);
            sba(&mut g);
            assert!(!g.battlefield.contains(&b));
            let l = life(&g, A);
            assert!(l > 20);
            assert_eq!(count(&damage_step(&mut g, false), s), 0);
            assert_eq!(life(&g, A), l);
            assert_eq!(hand(&g, A), 1);
        }
        28616 | 30032 => {
            for regular in [true, false] {
                let mut h = g.clone();
                let amount = if regular { power(&h, x) } else { 2 };
                let q = if regular {
                    combat(&mut h, x, Some(b), false)
                } else {
                    deal(&mut h, x, ChooseSpec::SpecificObject(b), amount)
                };
                if c.id == 28616 {
                    trig(&mut h, q, s, None, 1);
                    resolve(&mut h, true);
                    assert_eq!(life(&h, B), 20 - amount);
                } else {
                    assert_eq!(
                        h.counter_count(b, CounterType::MinusOneMinusOne),
                        amount as u32
                    );
                    assert_eq!(h.damage_on(b), 0);
                }
            }
        }
        33188 => {
            attach(&mut g, s, x);
            for n in 2..=3 {
                let more = place(&mut g, A, &c.def);
                attach(&mut g, more, x);
                let mut h = g.clone();
                combat(&mut h, x, Some(b), false);
                assert_eq!((h.damage_on(b), h.damage_on(x)), (3u32 << n, 3u32 << n));
            }
        }
        46186 | 46187 | 46190 => {
            set(
                &mut g,
                b,
                if c.id == 46186 { 9 } else { 1 },
                if c.id == 46187 { 1 } else { 10 },
            );
            if c.id == 46190 {
                set(&mut g, x, 5, 6);
            }
            let q = combat(&mut g, x, Some(b), false);
            sba(&mut g);
            trig(&mut g, q, s, None, 1);
            resolve(&mut g, true);
            assert_eq!(g.battlefield.contains(&s), c.id != 46186);
            assert_eq!(g.battlefield.contains(&b), c.id != 46187);
            if c.id != 46187 {
                assert_eq!(g.counter_count(b, CounterType::MinusOneMinusOne), 1);
            }
            assert_eq!(count(&pending(&mut g), s), usize::from(c.id == 46190));
        }
        62780 => {
            grant(&mut g, b, S::reach());
            let q = combat(&mut g, x, Some(b), false);
            sba(&mut g);
            assert!(g.battlefield.contains(&b));
            trig(&mut g, q, s, None, 1);
            resolve(&mut g, true);
            assert!(!g.battlefield.contains(&b));
        }
        64516 => {
            fill(&mut g, A, Zone::Library, 6);
            combat(&mut g, x, Some(b), false);
            assert_eq!((hand(&g, A), hand(&g, B)), (3, 0));
            assert_eq!(g.damage_on(b), 0);
        }
        74054 => {
            set(&mut g, x, 7, 7);
            let q = combat(&mut g, x, Some(b), false);
            sba(&mut g);
            assert!(!g.battlefield.contains(&b));
            trig(&mut g, q, s, None, 1);
            resolve(&mut g, true);
            assert_eq!(life(&g, B), 27);
        }
        _ => unreachable!(),
    }
}
fn entering(g: &mut GameState, d: &CardDefinition, source: ObjectId) -> ObjectId {
    let y = g.create_object_from_definition(d, A, Zone::Hand);
    let key = g.object(y).unwrap().stable_id;
    let e = ironsmith::effects::MoveToZoneEffect::new(
        ChooseSpec::SpecificObject(y),
        Zone::Battlefield,
        false,
    )
    .tapped()
    .attacking();
    g.push_to_stack(StackEntry::ability(source, A, vec![Effect::new(e)]));
    resolve(g, true);
    let id = g.find_object_by_stable_id(key).unwrap();
    assert!(active(g, id));
    id
}
fn during(c: &Case) {
    let mut g = table();
    let x = body(&mut g, A);
    let y = body(&mut g, A);
    if c.id == 1100 {
        start(&mut g, &[x]);
        let s = entering(&mut g, &c.def, x);
        assert!(!g.object_has_ability(s, &S::indestructible()));
        return;
    }
    if c.id == 31945 {
        fill(&mut g, A, Zone::Library, 2);
        let id = g.create_object_from_definition(&c.def, A, Zone::Hand);
        super::myriad::fund(&mut g, "2u");
        let a = ironsmith::compute_legal_actions(&g, A)
            .unwrap()
            .into_iter()
            .find(|a| matches!(a,ironsmith::LegalAction::CastSpell{spell_id,..}if *spell_id==id))
            .unwrap();
        super::myriad::act(&mut g, A, a, &mut First).unwrap();
        resolve(&mut g, true);
        assert_eq!(hand(&g, A), 1);
        return;
    }
    let p = if matches!(c.id, 2567 | 13165 | 16688 | 48224 | 74681) {
        C
    } else {
        A
    };
    let s = place(&mut g, p, &c.def);
    match c.id {
        362 | 71529 => {
            let z = sub(&mut g, A, Subtype::Zombie);
            start(&mut g, &[z]);
            let attrs = if c.id == 362 {
                vec![S::indestructible()]
            } else {
                vec![S::lifelink(), S::deathtouch()]
            };
            for (i, a) in attrs.into_iter().enumerate() {
                let mut h = g.clone();
                stage(&mut h, s, true, i, vec![Target::Object(z)]);
                h.turn.phase = Phase::NextMain;
                h.turn.step = None;
                h.combat = None;
                h.refresh_continuous_state().unwrap();
                assert!(h.object_has_ability(z, &a));
            }
        }
        1105 => {
            let w = pw(&mut g, B, 4);
            assert!(!g.object_has_ability(s, &S::indestructible()));
            attack(&mut g, &[(s, At::Planeswalker(w))]).unwrap();
            assert!(g.object_has_ability(s, &S::indestructible()));
            leave(&mut g, w);
            g.combat = None;
            g.turn.phase = Phase::NextMain;
            g.turn.step = None;
            g.refresh_continuous_state().unwrap();
            assert!(g.object_has_ability(s, &S::indestructible()));
        }
        1216 => {
            let p = power(&g, s);
            let t = g.current_toughness(s).unwrap();
            let q = start(&mut g, &[s, x]);
            trig(&mut g, q, s, None, 1);
            resolve(&mut g, true);
            assert_eq!((power(&g, s), g.current_toughness(s)), (p + 2, Some(t + 2)));
            assert_eq!(power(&g, x), 3);
        }
        2567 | 2569 => {
            let w = pw(&mut g, B, 4);
            g.player_mut(p).unwrap().mana_pool.colorless = 12;
            let q = attack(&mut g, &[(x, At::Player(B)), (y, At::Planeswalker(w))]).unwrap();
            trig(&mut g, q, s, None, 2);
            for _ in 0..2 {
                resolve(&mut g, true);
                let mut q = pending(&mut g);
                put_triggers_on_stack_with_dm(&mut g, &mut q, &mut First).unwrap();
                if g.stack.last().is_some_and(|e| e.object_id == s) && g.stack.len() == 2 {
                    resolve(&mut g, true);
                }
            }
            resolve_all(&mut g);
            let mut q = pending(&mut g);
            put_triggers_on_stack_with_dm(&mut g, &mut q, &mut First).unwrap();
            resolve_all(&mut g);
            assert_eq!([x, y].map(|id| g.counter_count(id, PLUS)), [1, 1]);
            assert_eq!(g.player(p).unwrap().mana_pool.total(), 6);
        }
        3389 => {
            let b = body(&mut g, B);
            attach(&mut g, s, x);
            let q = start(&mut g, &[x]);
            trig(&mut g, q, s, Some(b), 1);
            resolve(&mut g, true);
            assert!(!g.battlefield.contains(&b));
            assert_eq!(g.turn.step, Some(Step::DeclareAttackers));
        }
        3957 => {
            set(&mut g, x, 2, 3);
            combat(&mut g, x, None, false);
            assert_eq!(life(&g, B), 17);
            assert_eq!(power(&g, x), 2);
        }
        5594 => {
            g.turn.phase = Phase::Combat;
            g.turn.step = Some(Step::BeginCombat);
            let mut q = TriggerQueue::new();
            ironsmith::generate_and_queue_step_triggers(&mut g, &mut q);
            trig(&mut g, q, s, Some(x), 1);
            resolve(&mut g, true);
            assert_eq!(power(&g, x), 5);
            start(&mut g, &[x]);
            assert!(active(&g, x));
        }
        5679 => {
            grant(&mut g, x, S::vigilance());
            let q = start(&mut g, &[x, s]);
            assert!(!g.is_tapped(x));
            trig(&mut g, q, s, Some(x), 1);
            resolve(&mut g, true);
            assert_eq!(g.current_toughness(x), Some(6));
        }
        13165 | 16688 | 74681 => {
            start(&mut g, &[x]);
            if c.id == 16688 {
                block(&mut g, &[]);
                damage_step(&mut g, false);
                g.turn.step = Some(Step::EndCombat);
                let own = place(&mut g, A, &c.def);
                for (src, who) in [(own, A), (s, C)] {
                    g.turn.priority_player = Some(who);
                    let a=ironsmith::compute_legal_actions(&g,who).unwrap().into_iter().find(|a|matches!(a,ironsmith::LegalAction::ActivateAbility{source,..}if *source==src)).expect("Desert may target attacker");
                    super::myriad::act(&mut g, who, a, &mut Choose(true, Some(x))).unwrap();
                    resolve(&mut g, true);
                }
                assert_eq!(g.damage_on(x), 2);
            } else {
                if c.id == 13165 {
                    let n = g
                        .current_abilities(s)
                        .unwrap()
                        .iter()
                        .filter(|a| matches!(a.kind, AbilityKind::Activated(_)))
                        .count();
                    stage(&mut g, s, true, n - 1, vec![]);
                }
                assert_eq!(power(&g, x), if c.id == 13165 { 4 } else { 2 });
                assert_eq!(power(&g, y), 3);
            }
        }
        35158 | 35159 => {
            set(&mut g, x, 4, 5);
            grant(&mut g, x, S::trample());
            let b = body(&mut g, B);
            set(&mut g, b, 2, 2);
            for n in 1..=if c.id == 35158 { 1 } else { 3 } {
                stage(&mut g, s, true, 0, vec![Target::Object(x)]);
                let mut h = g.clone();
                h.write_life_total(B, 200);
                combat(&mut h, x, Some(b), false);
                assert_eq!(h.damage_on(b), 2);
                assert_eq!(life(&h, B), 200 - 2 * 3i32.pow(n));
            }
        }
        38876 | 38878 | 38879 => {
            let q = start(&mut g, &[x, y]);
            trig(&mut g, q, s, None, 1);
            let z = entering(&mut g, &unit(), s);
            let maze = place(&mut g, A, &named("Labyrinth of Skophos"));
            let n = g
                .current_abilities(maze)
                .unwrap()
                .iter()
                .filter(|a| matches!(a.kind, AbilityKind::Activated(_)))
                .count();
            stage(&mut g, maze, true, n - 1, vec![Target::Object(x)]);
            assert!(!active(&g, x));
            resolve(&mut g, true);
            assert_eq!([x, y, z].map(|k| g.damage_on(k)), [2, 2, 0]);
        }
        45829 | 45831 => {
            let z = place(&mut g, A, &c.def);
            let b = body(&mut g, B);
            let mut q = start(&mut g, &[s, z]);
            put_triggers_on_stack_with_dm(&mut g, &mut q, &mut First).unwrap();
            assert_eq!(g.stack.len(), 2);
            resolve_all(&mut g);
            assert!([s, z, b].iter().all(|k| !g.battlefield.contains(k)));
            assert_eq!(g.turn.step, Some(Step::DeclareAttackers));
        }
        48224 | 48225 => {
            let q = start(&mut g, &[x, y]);
            trig(&mut g, q, s, None, 2);
            resolve_all(&mut g);
            assert_eq!(life(&g, p), 22);
        }
        56681 => {
            let b = body(&mut g, B);
            let w = pw(&mut g, B, 1);
            let q = attack(&mut g, &[(s, At::Planeswalker(w))]).unwrap();
            trig(&mut g, q, s, None, 1);
            resolve(&mut g, true);
            sba(&mut g);
            assert!(!g.battlefield.contains(&w) && active(&g, s));
            block(&mut g.clone(), &[(b, s)]);
            block(&mut g, &[]);
            damage_step(&mut g, false);
            assert_eq!(life(&g, B), 20);
        }
        61718 => {
            let mut a = vec![];
            assert!(attack(&mut g.clone(), &[(s, At::Player(B))]).is_err());
            for _ in 0..3 {
                a.push(place(&mut g, A, &named("Bonesplitter")));
            }
            start(&mut g, &[s]);
            leave(&mut g, a[0]);
            assert!(active(&g, s));
        }
        75415 => {
            fill(&mut g, A, Zone::Library, 3);
            let q = start(&mut g, &[s]);
            trig(&mut g, q, s, None, 1);
            resolve(&mut g, true);
            assert_eq!(hand(&g, A), 1);
        }
        _ => unreachable!(),
    }
}
fn effects(c: &Case) {
    let mut g = game();
    let x = body(&mut g, A);
    let b = body(&mut g, B);
    match c.id {
        21880 | 21881 => {
            let id = g.create_object_from_definition(&c.def, A, Zone::Hand);
            super::myriad::fund(&mut g, "wb");
            let cast = |h: &GameState| {
                ironsmith::compute_legal_actions(h,A).unwrap().into_iter().find(|a|matches!(a,ironsmith::LegalAction::CastSpell{spell_id,..}if *spell_id==id))
            };
            assert!(cast(&g).is_none());
            for n in 0..3 {
                let mut h = g.clone();
                if n == 2 {
                    combat(&mut h, x, None, false);
                } else {
                    deal(
                        &mut h,
                        x,
                        if n == 0 {
                            ChooseSpec::SpecificPlayer(B)
                        } else {
                            ChooseSpec::SpecificObject(b)
                        },
                        1,
                    );
                }
                h.turn.priority_player = Some(A);
                let a = cast(&h).unwrap();
                super::myriad::act(&mut h, A, a, &mut Choose(true, Some(x))).unwrap();
                resolve(&mut h, true);
                assert_eq!(power(&h, x), -2);
            }
        }
        51264 => {
            let s = place(&mut g, A, &c.def);
            let w = pw(&mut g, B, 10);
            place(&mut g, A, &named("Solphim, Mayhem Dominus"));
            let q = combat(&mut g, s, None, false);
            assert_eq!(life(&g, B), 16);
            trig(&mut g, q, s, Some(w), 1);
            resolve(&mut g, true);
            assert_eq!(g.counter_count(w, CounterType::Loyalty), 2);
        }
        53778 => {
            let s = place(&mut g, A, &c.def);
            let eq = place(&mut g, A, &named("Bonesplitter"));
            assert_eq!(count(&start(&mut g.clone(), &[x]), s), 0);
            attach(&mut g, eq, x);
            let q = start(&mut g, &[x]);
            trig(&mut g, q, s, None, 1);
            leave(&mut g, eq);
            resolve(&mut g, true);
            assert!(g.object_has_ability(x, &S::double_strike()));
        }
        65329 => {
            let y = body(&mut g, A);
            start(&mut g, &[x, y]);
            spell(&mut g, &c.def, A, vec![]);
            grant(&mut g, x, S::trample());
            block(&mut g, &[]);
            damage_step(&mut g, false);
            assert_eq!(life(&g, B), 17);
            assert!(g.source_dealt_combat_damage_to_player_this_turn(x));
            assert!(!g.source_dealt_combat_damage_to_player_this_turn(y));
        }
        71084 => {
            let z = sub(&mut g, A, Subtype::Zombie);
            fill(&mut g, B, Zone::Library, 8);
            for _ in 0..2 {
                place(&mut g, A, &c.def);
                let mut h = g.clone();
                combat(&mut h, z, None, false);
                assert_eq!(life(&h, B), 20);
                assert_eq!(h.player(B).unwrap().library.len(), 5);
                assert_eq!(h.player(B).unwrap().graveyard.len(), 3);
            }
        }
        _ => unreachable!(),
    }
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "player" => player(c),
        "splash" => splash(c),
        "multi" => multi(c),
        "block" => blocked(c),
        "during" => during(c),
        "effects" => effects(c),
        _ => unreachable!(),
    }
}
