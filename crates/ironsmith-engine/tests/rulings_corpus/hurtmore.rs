//! Life gained or lost as damage, destruction, targeting and control change during resolution.
use super::myriad::{act as action, fund};
use super::*;
use ironsmith::{
    AbilityKind, AttackTarget, AttackerInfo,
    CardType::*,
    ChooseSpec, ColorSet, CombatState, DecisionMaker, Effect, LegalAction, ManaCost, StackEntry,
    StaticAbility, Step, Subtype, Target, TriggerQueue, Until,
    continuous::{ContinuousEffect, EffectTarget, Modification},
    decision::SelectFirstDecisionMaker,
    decisions::context::{BooleanContext, NumberContext, SelectObjectsContext, TargetsContext},
    game_loop::{
        build_target_assignments, check_and_apply_sbas, execute_combat_damage_step,
        extract_target_requirements_from_program_with_modes, generate_and_queue_step_triggers,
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
fn spell(g: &mut GameState, d: &CardDefinition, p: PlayerId, ts: Vec<Target>) -> StackEntry {
    let id = g.create_object_from_definition(d, p, Zone::Stack);
    let mut e = StackEntry::new(id, p).with_targets(ts);
    let req = extract_target_requirements_from_program_with_modes(
        g,
        d.spell_effect.as_ref().unwrap(),
        p,
        Some(id),
        None,
    );
    if req.len() > 1 {
        e.target_assignments = build_target_assignments(&req, &e.targets, 0).unwrap();
    }
    e
}
fn gone(g: &mut GameState, id: ObjectId) {
    g.move_object_by_effect(id, Zone::Exile).unwrap();
}
fn card(t: CardType) -> CardDefinition {
    CardDefinitionBuilder::new(CardId::new(), "Object")
        .card_types(vec![t])
        .mana_cost(ManaCost::from_generic(3))
        .build()
}
fn color(g: &mut GameState, x: ObjectId, set: ColorSet) {
    change(g, x, Modification::SetColors(set));
}
fn activated(g: &GameState, x: ObjectId) -> LegalAction {
    ironsmith::compute_legal_actions(g, A)
        .unwrap()
        .into_iter()
        .find(|a| matches!(a,LegalAction::ActivateAbility{source,..} if *source==x))
        .expect("activation available")
}
fn amount(c: &Case) {
    for late in [false, true] {
        let mut g = game();
        if c.id == 49898 {
            let t = unit(&mut g, A, 2, 4);
            let e = spell(&mut g, &c.def, A, vec![Target::Object(t)]);
            if late {
                g.add_counters(t, P, 2).unwrap();
            }
            resolve(&mut g, e);
            assert_eq!(life(&g, A), if late { 30 } else { 26 });
            continue;
        }
        let s = put(&mut g, &c.def, A);
        match c.id {
            3582 | 6262 | 31708 | 31709 => {
                if c.id == 31709 {
                    let a = activated(&g, s);
                    action(&mut g, A, a, &mut SelectFirstDecisionMaker).unwrap();
                } else {
                    let e = ability(c, s, c.id != 3582, c.id != 31708);
                    if c.id == 6262 {
                        g.move_object_by_effect(s, Zone::Graveyard).unwrap();
                    }
                    g.push_to_stack(e);
                }
                if late {
                    unit(&mut g, A, 5, 7);
                } else if c.id == 31708 || c.id == 3582 {
                    unit(&mut g, A, -2, 5);
                }
                pop(&mut g, &mut Pick::default());
                assert_eq!(
                    life(&g, A),
                    if !late {
                        20
                    } else if c.id == 6262 {
                        27
                    } else {
                        25
                    }
                );
            }
            1325 => {
                g.write_life_total(A, 5);
                let e = ability(c, s, true, true);
                if late {
                    act(&mut g, A, vec![Effect::gain_life(3)]);
                }
                resolve(&mut g, e);
                assert_eq!(count(&g, A), if late { 9 } else { 6 });
            }
            4531 => {
                let e = ability(c, s, false, false);
                let v = unit(&mut g, A, 2, 3);
                grant(&mut g, v, StaticAbility::flying());
                if late {
                    gone(&mut g, s);
                }
                resolve(&mut g, e);
                assert_eq!(life(&g, A), if late { 22 } else { 24 });
            }
            31366 | 37046 => {
                let e = ability(c, s, false, false).with_targets(vec![Target::Player(B)]);
                let t = unit(&mut g, B, 1, 3);
                color(&mut g, t, ColorSet::RED.with(ironsmith::Color::Black));
                let e2 = put(&mut g, &card(Enchantment), B);
                color(&mut g, e2, ColorSet::BLACK);
                if late {
                    let y = unit(&mut g, B, 1, 2);
                    color(&mut g, y, ColorSet::RED);
                }
                resolve(&mut g, e);
                assert_eq!(
                    life(&g, A),
                    22 + if late {
                        if c.id == 37046 { 1 } else { 2 }
                    } else {
                        0
                    }
                );
            }
            42378 => {
                let e = ability(c, s, true, true);
                put(&mut g, &named("Tower Worker", "tower-worker"), A);
                if late {
                    put(
                        &mut g,
                        &named("Power Plant Worker", "power-plant-worker"),
                        A,
                    );
                }
                resolve(&mut g, e);
                assert_eq!(life(&g, A), if late { 23 } else { 21 });
            }
            _ => unreachable!(),
        }
    }
}
fn discard(c: &Case) {
    for alt in [false, true] {
        let mut g = table(false);
        match c.id {
            5406 | 37645 => {
                let s = put(&mut g, &c.def, A);
                g.create_object_from_definition(&card(Land), B, Zone::Hand);
                if alt {
                    g.create_object_from_definition(&plain(), C, Zone::Hand);
                }
                resolve(&mut g, ability(c, s, false, true));
                assert_eq!((hand(&g, B), hand(&g, C)), (0, 0));
                if c.id == 5406 {
                    assert_eq!(life(&g, A), 23);
                } else {
                    assert_eq!(
                        (life(&g, B), life(&g, C), life(&g, PlayerId(3))),
                        (17, if alt { 20 } else { 17 }, 17)
                    );
                }
            }
            17157 | 75707 => {
                let e = spell(&mut g, &c.def, A, vec![Target::Player(B)]);
                if alt {
                    if c.id == 17157 {
                        typed(&mut g, A, Subtype::Warrior);
                    } else {
                        g.create_object_from_definition(&plain(), B, Zone::Hand);
                    }
                }
                resolve(&mut g, e);
                assert_eq!(life(&g, B), if c.id == 17157 && !alt { 20 } else { 18 });
                assert_eq!(g.exile.len(), usize::from(c.id == 75707 && alt));
            }
            71152 | 71153 => {
                let n = if c.id == 71153 { 2 } else { 1 };
                for _ in 0..n {
                    unit(&mut g, A, if alt { 5 } else { 3 }, 2);
                }
                cast(&mut g, &c.def, A, 0, vec![Target::Player(B)]);
                assert_eq!(life(&g, A), if alt { 24 } else { 20 });
            }
            _ => unreachable!(),
        }
    }
}
fn changes(c: &Case) {
    for alt in [false, true] {
        let mut g = game();
        if c.id == 30187 {
            unit(&mut g, B, 2, 4);
            cast(&mut g, &c.def, A, 0, vec![Target::Player(A)]);
            assert_eq!(life(&g, A), 23);
            break;
        }
        let s = if c.id == 76212 {
            let x = g.create_object_from_definition(&c.def, B, Zone::Hand);
            let key = g.object(x).unwrap().stable_id;
            let receipt = g
                .move_object_with_etb_processing_with_dm(x, BF, &mut SelectFirstDecisionMaker)
                .unwrap();
            assert!(!receipt.pending && receipt.programs.is_empty());
            refresh(&mut g);
            let src = g.find_object_by_stable_id(key).unwrap();
            assert_eq!(g.current_controller(src), Some(A));
            src
        } else {
            put(&mut g, &c.def, A)
        };
        match c.id {
            6510 | 25116 | 72074 => {
                if c.id == 6510 {
                    g.write_life_total(A, 1);
                }
                if c.id == 72074 {
                    g.write_life_total(B, if alt { 13 } else { 8 });
                }
                let q = step(&mut g, true);
                stack(&mut g, q, 1, None);
                if c.id == 25116 && alt {
                    gone(&mut g, s);
                }
                if c.id == 72074 {
                    g.write_life_total(B, if alt { 9 } else { 12 });
                }
                pop(&mut g, &mut Pick::default());
                assert_eq!(
                    life(&g, A),
                    if c.id == 6510 {
                        0
                    } else if c.id == 72074 && alt {
                        20
                    } else {
                        19
                    }
                );
                if c.id == 6510 {
                    assert_eq!(count(&g, A), 2);
                    sba(&mut g);
                    assert!(g.player(A).unwrap().has_lost);
                    break;
                }
                if c.id == 25116 && !alt {
                    assert_eq!(g.counter_count(s, P), 1);
                }
            }
            6813 => {
                let x = unit(&mut g, B, 1, 1);
                hit(&mut g, x, A, 3);
                assert_eq!(life(&g, A), 20);
                act(&mut g, B, vec![Effect::lose_life(2)]);
                act(&mut g, A, vec![Effect::lose_life(3)]);
                assert_eq!(life(&g, A), 17);
                break;
            }
            7066 => {
                let y = unit(&mut g, A, 1, 2);
                let e = ability(c, s, true, true);
                g.move_object_by_effect(y, Zone::Graveyard).unwrap();
                if alt {
                    gone(&mut g, s);
                }
                resolve(&mut g, e);
                assert_eq!(life(&g, A), 22);
                if !alt {
                    assert_eq!(g.counter_count(s, P), 1);
                }
            }
            24837 => {
                let hp = if alt { 8 } else { 19 };
                g.write_life_total(A, hp);
                resolve(&mut g, ability(c, s, false, false));
                assert_eq!(life(&g, A), 15);
                let h = &g.turn_store.turn_history;
                assert_eq!(
                    (
                        h.total_life_gained_for_players(&[A]),
                        h.total_life_lost_for_players(&[A])
                    ),
                    if alt { (7, 0) } else { (0, 4) }
                );
            }
            40993 | 56341 => {
                let me = c.id == 40993;
                let p = if me { A } else { B };
                act(
                    &mut g,
                    p,
                    vec![if me {
                        Effect::lose_life(5)
                    } else {
                        Effect::gain_life(5)
                    }],
                );
                if alt {
                    act(
                        &mut g,
                        p,
                        vec![if me {
                            Effect::gain_life(4)
                        } else {
                            Effect::lose_life(4)
                        }],
                    );
                }
                let q = step(&mut g, false);
                assert_eq!(from(q, s).entries.len(), usize::from(alt));
            }
            76212 => {
                stock(&mut g, 3);
                fund(&mut g, "3");
                let a = activated(&g, s);
                action(&mut g, A, a, &mut SelectFirstDecisionMaker).unwrap();
                pop(&mut g, &mut Pick::default());
                assert_eq!((life(&g, A), hand(&g, A)), (18, 1));
                break;
            }
            _ => unreachable!(),
        }
    }
}
fn deal(c: &Case) {
    for prevent in [false, true] {
        let mut g = game();
        let v = unit(&mut g, B, 2, 2);
        if prevent {
            put(&mut g, &named("Mark of Asylum", "mark-of-asylum"), B);
            refresh(&mut g);
        }
        match c.id {
            8575 => {
                let y = unit(&mut g, A, 2, 9);
                for id in [v, y] {
                    color(&mut g, id, ColorSet::RED);
                }
                let e = spell(&mut g, &c.def, A, vec![Target::Object(v)]).with_x(3);
                g.object_mut(e.object_id).unwrap().x_value = Some(3);
                resolve(&mut g, e);
                assert_eq!(g.damage_on(v), if prevent { 0 } else { 3 });
                assert_eq!(g.damage_on(y), 3);
                assert_eq!(life(&g, A), if prevent { 23 } else { 26 });
            }
            13020 | 38025 | 23952 => {
                let n = match c.id {
                    13020 => 5,
                    23952 => 3,
                    _ => 2,
                };
                let ts = vec![Target::Object(v)];
                if c.id == 23952 {
                    let s = put(&mut g, &c.def, A);
                    resolve(&mut g, ability(c, s, false, false).with_targets(ts));
                } else {
                    cast(&mut g, &c.def, A, if c.id == 13020 { 5 } else { 0 }, ts);
                }
                assert_eq!(g.damage_on(v), if prevent { 0 } else { n });
                assert_eq!(life(&g, A), 20 + n as i32);
            }
            13396 | 13397 => {
                for _ in 0..6 {
                    put(&mut g, &named("Swamp", "swamp"), A);
                }
                if c.id == 13396 && prevent {
                    g.write_life_total(B, 2);
                    cast(&mut g, &c.def, A, 0, vec![Target::Player(B)]);
                    assert_eq!((life(&g, B), life(&g, A)), (-4, 26));
                } else {
                    cast(&mut g, &c.def, A, 0, vec![Target::Object(v)]);
                    assert_eq!(g.damage_on(v), if prevent { 0 } else { 6 });
                    assert_eq!(life(&g, A), if prevent { 20 } else { 26 });
                }
            }
            18278 => {
                if prevent {
                    break;
                }
                let x = unit(&mut g, A, 1, 1);
                wound(&mut g, x, v, 1);
                cast(&mut g, &c.def, A, 4, vec![Target::Object(v)]);
                assert_eq!((life(&g, A), g.damage_on(v)), (22, 5));
            }
            33330 | 33332 => {
                stock(&mut g, 7);
                let e = spell(
                    &mut g,
                    &c.def,
                    A,
                    vec![Target::Player(A), Target::Object(v)],
                );
                resolve(&mut g, e);
                assert_eq!((life(&g, A), hand(&g, A)), (25, 5));
                assert_eq!(g.damage_on(v), if prevent { 0 } else { 5 });
            }
            _ => unreachable!(),
        }
    }
}
fn targets(c: &Case) {
    for bad in [false, true] {
        let mut g = game();
        if c.id == 70155 {
            g.create_object_from_definition(&plain(), B, Zone::Graveyard);
            cast(&mut g, &c.def, A, 0, vec![]);
            assert_eq!(life(&g, A), 22);
            assert_eq!(
                g.turn_store
                    .turn_history
                    .event_kind_count(ironsmith::events::EventKind::ShuffleLibrary),
                0
            );
            break;
        }
        let v = match c.id {
            14239 | 17577 => put(&mut g, &card(Artifact), B),
            28414 | 58045 => g.create_object_from_definition(&card(Artifact), B, Zone::Graveyard),
            _ => unit(&mut g, B, 2, 7),
        };
        let ts = vec![Target::Object(v)];
        let e = match c.id {
            28414 | 69587 => {
                let s = put(&mut g, &c.def, A);
                ability(c, s, true, true).with_targets(ts)
            }
            21151 => {
                let id = g.create_object_from_definition(&c.def, A, Zone::Stack);
                StackEntry::new(id, A)
                    .with_targets(ts)
                    .with_chosen_modes(Some(vec![0]))
                    .with_x(3)
            }
            20922 | 20923 => {
                for _ in 0..6 {
                    g.create_object_from_definition(&plain(), B, Zone::Library);
                }
                spell(
                    &mut g,
                    &c.def,
                    A,
                    vec![Target::Object(v), Target::Player(B)],
                )
            }
            _ => spell(&mut g, &c.def, A, ts),
        };
        g.push_to_stack(e);
        if bad {
            if c.id == 20923 {
                put(
                    &mut g,
                    &named("Leyline of Sanctity", "leyline-of-sanctity"),
                    B,
                );
                refresh(&mut g);
            } else {
                gone(&mut g, v);
            }
        }
        pop(&mut g, &mut Pick::default());
        if matches!(c.id, 20922 | 20923) {
            assert_eq!(life(&g, A), if bad && c.id == 20922 { 20 } else { 24 });
            assert_eq!(
                g.player(B).unwrap().library.len(),
                if bad && c.id == 20923 { 6 } else { 2 }
            );
            assert!(g.battlefield.iter().any(|&x|g.current_has_subtype(x,Subtype::Army)&&g.counter_count(x,P)==4));
        } else if c.id == 65141 {
            assert_eq!(life(&g, A), 20);
            if !bad {
                assert_eq!(g.current_power(v), Some(4));
            }
        } else {
            let amount = match c.id {
                69587 => 1,
                28414 => 2,
                _ => 3,
            };
            assert_eq!(
                life(&g, if c.id == 14239 { B } else { A }),
                if bad { 20 } else { 20 + amount }
            );
        }
    }
}
fn destroy(c: &Case) {
    for tough in [false, true] {
        let mut g = game();
        stock(&mut g, 5);
        match c.id {
            15846 | 15847 | 25389 | 25390 | 36243 | 47190 | 47191 => {
                let ori = matches!(c.id, 47190 | 47191);
                let y = if ori {
                    put(&mut g, &card(Artifact), B)
                } else {
                    unit(&mut g, A, 1, 1)
                };
                unit(&mut g, B, 1, 1);
                if ori {
                    put(&mut g, &card(Enchantment), B);
                }
                if tough {
                    grant(&mut g, y, StaticAbility::indestructible());
                } else {
                    g.add_counters(y, CounterType::Finality, 1).unwrap();
                }
                if ori {
                    let s = put(&mut g, &c.def, A);
                    resolve(&mut g, ability(c, s, false, false));
                } else {
                    cast(&mut g, &c.def, A, 0, vec![]);
                }
                assert_eq!(g.battlefield.contains(&y), tough);
                assert_eq!(g.exile.len(), usize::from(!tough));
                if matches!(c.id, 15846 | 15847) {
                    assert_eq!(hand(&g, A), if tough { 1 } else { 2 });
                } else {
                    assert_eq!(
                        life(&g, A),
                        20 + i32::from(!tough) + i32::from(c.id != 36243)
                    );
                }
            }
            _ => {
                let v = unit(&mut g, B, 1, 4);
                if tough && c.id != 8441 {
                    grant(&mut g, v, StaticAbility::indestructible());
                }
                match c.id {
                    45854 => {
                        if !tough {
                            g.add_counters(v, CounterType::Finality, 1).unwrap();
                        }
                        let s = put(&mut g, &c.def, A);
                        resolve(
                            &mut g,
                            ability(c, s, false, false).with_targets(vec![Target::Object(v)]),
                        );
                        assert_eq!(g.exile.len(), usize::from(!tough));
                        assert_eq!(life(&g, A), if tough { 20 } else { 24 });
                    }
                    47294 => {
                        let id = g.create_object_from_definition(&c.def, A, Zone::Stack);
                        resolve(
                            &mut g,
                            StackEntry::new(id, A)
                                .with_chosen_modes(Some(vec![1]))
                                .with_targets(vec![Target::Object(v)]),
                        );
                        assert_eq!(life(&g, A), 16);
                    }
                    64276 => {
                        let x = unit(&mut g, A, 1, 1);
                        color(&mut g, v, ColorSet::RED);
                        g.combat = Some(blocked(x, v));
                        g.turn.phase = Phase::Combat;
                        g.turn.step = Some(Step::DeclareBlockers);
                        cast(&mut g, &c.def, A, 0, vec![Target::Object(v)]);
                        assert_eq!(life(&g, A), 22);
                    }
                    8441 => {
                        if tough {
                            color(&mut g, v, ColorSet::BLUE);
                        }
                        cast(&mut g, &c.def, A, 0, vec![Target::Object(v)]);
                        assert_eq!(life(&g, A), 20 + i32::from(tough));
                    }
                    _ => unreachable!(),
                }
                assert_eq!(g.battlefield.contains(&v), tough && c.id != 8441);
            }
        }
    }
}
fn origin(c: &Case) {
    for stolen in [false, true] {
        let mut g = game();
        let v = unit(&mut g, A, 3, 4);
        if stolen {
            change(&mut g, v, Modification::ChangeController(B));
            assert_eq!(g.current_controller(v), Some(B));
        }
        match c.id {
            42746 | 47380 | 48177 => {
                cast(&mut g, &c.def, A, 0, vec![Target::Object(v)]);
                assert!(!g.battlefield.contains(&v));
                assert_eq!(
                    (life(&g, A), life(&g, B)),
                    if c.id != 47380 {
                        (24, 20)
                    } else if stolen {
                        (20, 23)
                    } else {
                        (23, 20)
                    }
                );
            }
            38775 => {
                let s = put(&mut g, &c.def, A);
                attach(&mut g, s, v);
                let y = unit(&mut g, B, 1, 7);
                wound(&mut g, v, y, 3);
                assert_eq!(
                    (life(&g, A), life(&g, B)),
                    if stolen { (20, 23) } else { (23, 20) }
                );
            }
            61843 => {
                let s = put(&mut g, &c.def, A);
                attach(&mut g, s, v);
                grant(&mut g, v, StaticAbility::lifelink());
                let y = unit(&mut g, B, 1, 7);
                wound(&mut g, y, v, 3);
                trigger(&mut g, s, 1, None);
                let p = if stolen { B } else { A };
                assert_eq!(life(&g, p), 20);
                let h = &g.turn_store.turn_history;
                assert_eq!(
                    (
                        h.total_life_lost_for_players(&[p]),
                        h.total_life_gained_for_players(&[p])
                    ),
                    (3, 3)
                );
            }
            73408 => {
                let s = put(&mut g, &c.def, A);
                grant(&mut g, s, StaticAbility::lifelink());
                act(&mut g, A, vec![Effect::gain_life(3)]);
                trigger(&mut g, s, 1, Some(Target::Player(B)));
                assert_eq!((life(&g, A), life(&g, B)), (23, 17));
                break;
            }
            76043 => {
                grant(&mut g, v, StaticAbility::lifelink());
                grant(&mut g, v, StaticAbility::deathtouch());
                assert!(g.object_has_ability(v, &StaticAbility::lifelink()));
                assert!(g.object_has_ability(v, &StaticAbility::deathtouch()));
                cast(&mut g, &c.def, A, 0, vec![Target::Object(v)]);
                assert_eq!(g.damage_on(v), 3);
                assert_eq!(
                    (life(&g, A), life(&g, B)),
                    if stolen { (20, 23) } else { (23, 20) }
                );
                sba(&mut g);
                assert!(!g.battlefield.contains(&v));
            }
            _ => unreachable!(),
        }
    }
}
fn strike(c: &Case) {
    let mut g = game();
    match c.id {
        21415 | 21814 => {
            let s = put(&mut g, &c.def, A);
            let y = unit(&mut g, B, 2, 9);
            let z = unit(&mut g, B, 1, 4);
            let mut t = blocked(y, s);
            t.attackers.push(AttackerInfo {
                creature: z,
                target: AttackTarget::Player(A),
            });
            t.attackers[0].target = AttackTarget::Player(A);
            g.turn.active_player = B;
            g.write_life_total(A, 1);
            let q = damage_step(&mut g, t);
            assert_eq!(from(q, s).entries.len(), 1);
            assert_eq!(life(&g, A), 0);
            sba(&mut g);
            assert!(g.player(A).unwrap().has_lost);
        }
        74054 => {
            let s = put(&mut g, &c.def, B);
            let x = unit(&mut g, A, 7, 8);
            let q = damage_step(&mut g, blocked(x, s));
            sba(&mut g);
            assert!(!g.battlefield.contains(&s));
            run_queue(&mut g, q, 1, None);
            assert_eq!(life(&g, B), 27);
        }
        61074 => {
            put(&mut g, &named("High Alert", "high-alert"), A);
            let s = put(&mut g, &c.def, A);
            let y = unit(&mut g, B, 3, 10);
            let q = damage_step(&mut g, blocked(s, y));
            run_queue(&mut g, q, 1, None);
            assert_eq!(life(&g, A), 20);
            let h = &g.turn_store.turn_history;
            assert_eq!(
                (
                    h.total_life_gained_for_players(&[A]),
                    h.total_life_lost_for_players(&[A])
                ),
                (3, 3)
            );
        }
        64039 | 69700 => {
            let s = put(&mut g, &c.def, B);
            let x = unit(&mut g, A, 3, 8);
            let y = unit(&mut g, A, 3, 8);
            let b = unit(&mut g, B, 2, 2);
            grant(&mut g, b, StaticAbility::lifelink());
            let mut t = blocked(x, b);
            t.attackers.push(AttackerInfo {
                creature: y,
                target: AttackTarget::Player(B),
            });
            let host = if c.id == 64039 {
                let z = unit(&mut g, B, 1, 2);
                attach(&mut g, s, z);
                z
            } else {
                t.blockers.insert(y, vec![s]);
                t.blocked_attackers.insert(y);
                s
            };
            let q = damage_step(&mut g, t);
            sba(&mut g);
            run_queue(&mut g, q, 1, None);
            if c.id == 64039 {
                assert_eq!((life(&g, B), g.counter_count(host, P)), (19, 2));
            } else {
                assert!(!g.battlefield.contains(&host));
            }
        }
        51328 | 52269 | 56997 => {
            let s = put(&mut g, &c.def, A);
            let first = match c.id {
                52269 => 17,
                56997 => 10,
                _ => 20,
            };
            g.write_life_total(B, first);
            let x = if c.id == 52269 {
                s
            } else {
                let x = unit(&mut g, A, if c.id == 56997 { 0 } else { 1 }, 2);
                attach(&mut g, s, x);
                if c.id == 51328 {
                    let other = put(&mut g, &c.def, A);
                    attach(&mut g, other, x);
                }
                x
            };
            let q = damage_step(&mut g, combat(x));
            assert_eq!(life(&g, B), if c.id == 52269 { 15 } else { first - 1 });
            stack(&mut g, q, if c.id == 51328 { 2 } else { 1 }, None);
            pop(&mut g, &mut Pick::default());
            assert_eq!(
                life(&g, B),
                match c.id {
                    52269 => 8,
                    56997 => 4,
                    _ => 9,
                }
            );
            if c.id == 51328 {
                pop(&mut g, &mut Pick::default());
                assert_eq!(life(&g, B), 4);
            }
        }
        _ => unreachable!(),
    }
}
fn moving(c: &Case) {
    let mut g = game();
    if matches!(c.id, 37893 | 48010) {
        for mode in 0..3 {
            let mut g = game();
            let z = put(&mut g, &card(Enchantment), A);
            color(&mut g, z, ColorSet::BLACK);
            if mode == 0 {
                gone(&mut g, z);
            }
            let old = g.create_object_from_definition(&c.def, A, Zone::Hand);
            let s = g.move_object_by_effect(old, BF).unwrap();
            let q = drain(&mut g, s);
            stack(
                &mut g,
                q,
                usize::from(mode != 0),
                (c.id == 48010).then_some(Target::Player(B)),
            );
            if mode == 1 {
                gone(&mut g, z);
            }
            if mode != 0 {
                pop(&mut g, &mut Pick::default());
            }
            assert_eq!(
                life(&g, A),
                if mode == 2 {
                    if c.id == 37893 { 23 } else { 22 }
                } else {
                    20
                }
            );
        }
        return;
    }
    let s = put(&mut g, &c.def, A);
    match c.id {
        64824 | 73169 => {
            let v = if c.id == 64824 {
                unit(&mut g, A, 1, 2)
            } else {
                put(&mut g, &card(Artifact), B)
            };
            attach(&mut g, s, v);
            cast(
                &mut g,
                &named("Planar Cleansing", "planar-cleansing"),
                B,
                0,
                vec![],
            );
            assert!(g.battlefield.is_empty());
            let mut q = TriggerQueue::new();
            try_drain_pending_trigger_events(&mut g, &mut q).unwrap();
            run_queue(&mut g, q, 1, None);
            assert_eq!(life(&g, A), if c.id == 64824 { 23 } else { 26 });
        }
        49200 => {
            let x = unit(&mut g, A, 1, 2);
            let y = unit(&mut g, B, 3, 9);
            g.move_object_by_effect(s, Zone::Graveyard).unwrap();
            let mut q = TriggerQueue::new();
            try_drain_pending_trigger_events(&mut g, &mut q).unwrap();
            run_queue(&mut g, q, 1, None);
            assert_eq!((g.damage_on(x), g.damage_on(y), life(&g, A)), (7, 7, 34));
        }
        52862 => {
            let cat = typed(&mut g, A, Subtype::Cat);
            refresh(&mut g);
            assert_eq!(g.current_power(cat), Some(3));
            hit(&mut g, cat, B, 3);
            assert_eq!(life(&g, A), 23);
        }
        68026 | 68027 => {
            g.write_life_total(A, 5);
            refresh(&mut g);
            resolve(&mut g, ability(c, s, true, true));
            let y = *g.battlefield.iter().find(|&&x| x != s).unwrap();
            assert_eq!(
                (g.current_power(y), g.current_toughness(y)),
                (Some(3), Some(3))
            );
            act(&mut g, A, vec![Effect::gain_life(1)]);
            refresh(&mut g);
            assert_eq!(g.current_toughness(y), Some(1));
        }
        _ => unreachable!(),
    }
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "amount" => amount(c),
        "discard" => discard(c),
        "life" => changes(c),
        "deal" => deal(c),
        "targets" => targets(c),
        "destroy" => destroy(c),
        "origin" => origin(c),
        "strike" => strike(c),
        "moving" => moving(c),
        _ => unreachable!(),
    }
}
