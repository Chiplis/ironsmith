//! Token production, sacrifice, targeting, and type changes.
use super::*;
use ironsmith::{
    Ability, AbilityKind, AttackTarget,
    CardType::*,
    ChooseSpec, CombatState, DecisionMaker, Effect, ObjectFilter, StackEntry, StaticAbility, Step,
    Subtype, Supertype, Target, TriggerQueue, Until,
    cards::tokens::*,
    continuous::{ContinuousEffect, EffectTarget, Modification},
    decision::SelectFirstDecisionMaker as First,
    decisions::context::BooleanContext,
    decisions::context::SelectObjectsContext,
    game_loop::{
        execute_combat_damage_step, generate_and_queue_step_triggers,
        put_triggers_on_stack_with_dm, queue_combat_damage_triggers, resolve_stack_entry_with,
        try_drain_pending_trigger_events,
    },
    object::AttachmentTarget,
    rules::state_based::apply_state_based_actions_with,
};
const D: PlayerId = PlayerId(3);
const PLUS: CounterType = CounterType::PlusOnePlusOne;
struct Yes;
impl DecisionMaker for Yes {
    fn decide_objects(&mut self, _: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
        c.candidates
            .iter()
            .filter(|x| x.legal)
            .map(|x| x.id)
            .take(c.max.unwrap_or(usize::MAX))
            .collect()
    }
    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        c.can_accept
    }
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
fn resolve(g: &mut GameState) {
    resolve_stack_entry_with(g, &mut First)
        .unwrap()
        .expect_complete();
}
fn play(g: &mut GameState, e: StackEntry) {
    g.push_to_stack(e);
    resolve(g);
}
fn act(g: &mut GameState, p: PlayerId, es: Vec<Effect>) {
    let src = g.create_object_from_definition(&body(), p, Zone::Exile);
    play(g, StackEntry::ability(src, p, es));
}
fn cast(g: &mut GameState, d: &CardDefinition, p: PlayerId, targets: Vec<Target>) -> ObjectId {
    let id = g.create_object_from_definition(d, p, Zone::Stack);
    let stable = g.object(id).unwrap().stable_id;
    play(g, StackEntry::new(id, p).with_targets(targets));
    g.find_object_by_stable_id(stable).unwrap()
}
fn body() -> CardDefinition {
    CardDefinitionBuilder::new(CardId::new(), "Guard")
        .card_types(vec![CardType::Creature])
        .power_toughness(PowerToughness::fixed(4, 9))
        .build()
}
fn put(g: &mut GameState, d: &CardDefinition, p: PlayerId) -> ObjectId {
    g.create_object_from_definition(d, p, Zone::Battlefield)
}
fn library(g: &mut GameState, p: PlayerId, n: usize) {
    let d = body();
    for _ in 0..n {
        g.create_object_from_definition(&d, p, Zone::Library);
    }
}
fn life(g: &GameState, p: PlayerId) -> i32 {
    g.player(p).unwrap().life
}
fn sba(g: &mut GameState) {
    apply_state_based_actions_with(g, &mut First).unwrap();
}
fn drain(g: &mut GameState, id: ObjectId) -> TriggerQueue {
    let mut q = TriggerQueue::new();
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    q.entries.retain(|e| e.source == id);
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
fn combat(g: &mut GameState, id: ObjectId, t: &CombatState) -> TriggerQueue {
    let ev = execute_combat_damage_step(g, t, false);
    let mut q = TriggerQueue::new();
    queue_combat_damage_triggers(g, &ev, &mut q);
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    q.entries.retain(|e| e.source == id);
    q
}
fn queue(g: &mut GameState, mut q: TriggerQueue, id: ObjectId, n: usize) {
    q.entries.retain(|e| e.source == id);
    assert_eq!(q.entries.len(), n, "trigger count for {id:?}");
    put_triggers_on_stack_with_dm(g, &mut q, &mut First).unwrap();
    assert_eq!(g.stack.len(), n);
}
fn phase(g: &mut GameState, id: ObjectId, upkeep: bool, n: usize) {
    let q = step(g, upkeep);
    queue(g, q, id, n);
}
fn pending(g: &mut GameState, id: ObjectId, n: usize) {
    let q = drain(g, id);
    queue(g, q, id, n);
}
fn accept(g: &mut GameState) {
    resolve_stack_entry_with(g, &mut Yes)
        .unwrap()
        .expect_complete();
}
fn change(g: &mut GameState, x: ObjectId, m: Modification) {
    let id = g.new_object_id();
    g.effect_store.continuous_effects.add_effect(
        ContinuousEffect::new(id, A, EffectTarget::Specific(x), m).until(Until::EndOfTurn),
    );
    g.refresh_continuous_state().unwrap();
}
const F: Subtype = Subtype::Food;
const T: Subtype = Subtype::Treasure;
const L: Subtype = Subtype::Clue;
const R: Subtype = Subtype::Blood;
const BF: Zone = Zone::Battlefield;
fn named(n: &str, route: &str) -> CardDefinition {
    super::subject(&json!({"route":route,"faces":[n]})).remove(0)
}
fn token(g: &mut GameState, p: PlayerId, k: Subtype) -> ObjectId {
    let d = match k {
        F => food_token_definition(),
        T => treasure_token_definition(),
        L => clue_token_definition(),
        R => blood_token_definition(),
        _ => unreachable!(),
    };
    g.create_token_object_from_definition(&d, p, BF)
}
fn num(g: &GameState, p: PlayerId, k: Subtype) -> usize {
    g.battlefield
        .iter()
        .filter(|&&x| {
            g.current_controller(x) == Some(p)
                && g.current_has_subtype(x, k)
                && g.object(x).unwrap().kind == ironsmith::ObjectKind::Token
        })
        .count()
}
fn sac(g: &mut GameState, x: ObjectId) {
    let p = g.current_controller(x).unwrap();
    play(
        g,
        StackEntry::ability(x, p, vec![Effect::sacrifice_source()]),
    );
    assert!(!g.battlefield.contains(&x));
}
fn land(basic: bool) -> CardDefinition {
    let mut d = CardDefinitionBuilder::new(CardId::new(), "Site")
        .card_types(vec![Land])
        .build();
    if basic {
        d.card.supertypes = vec![Supertype::Basic];
    }
    d
}
fn item(k: Subtype, creature: bool) -> CardDefinition {
    let mut d = CardDefinitionBuilder::new(CardId::new(), "Snack")
        .card_types(vec![Artifact])
        .subtypes(vec![k]);
    if creature {
        d = d
            .card_types(vec![Creature, Artifact])
            .power_toughness(PowerToughness::fixed(2, 2));
    }
    d.build()
}
fn entry(c: &Case, id: ObjectId, trigger: bool, index: usize) -> StackEntry {
    let (i, es) = c
        .def
        .abilities
        .iter()
        .enumerate()
        .filter_map(|(i, a)| match &a.kind {
            AbilityKind::Triggered(t) if trigger => Some((i, t.effects.clone())),
            AbilityKind::Activated(t) if !trigger && !t.is_mana_ability() => {
                Some((i, t.effects.clone()))
            }
            _ => None,
        })
        .nth(index)
        .unwrap();
    StackEntry::ability(id, A, es).with_ability_index(i)
}
fn spell(g: &mut GameState, c: &Case, ts: Vec<Target>) {
    let id = g.create_object_from_definition(&c.def, A, Zone::Stack);
    g.push_to_stack(StackEntry::new(id, A).with_targets(ts));
}
fn invalid(c: &Case) {
    let optional = matches!(c.id, 30135 | 46404 | 61543);
    let food = optional || c.id == 38050;
    let fault = matches!(c.id, 73673 | 73674);
    for mode in 0..=if optional || fault || c.id == 73917 {
        2
    } else {
        1
    } {
        let mut g = table(false);
        library(&mut g, A, 2);
        let victim = match c.id {
            2065 => {
                let id = g.create_object_from_definition(&named("Opt", "opt"), B, Zone::Stack);
                g.push_to_stack(StackEntry::new(id, B));
                id
            }
            30135 | 38050 => g.create_object_from_definition(&body(), A, Zone::Graveyard),
            73673 | 73674 => {
                g.create_object_from_definition(&land(true), B, Zone::Library);
                put(&mut g, &land(false), B)
            }
            61543 => put(&mut g, &item(L, false), B),
            _ => put(&mut g, &body(), B),
        };
        let key = g.object(victim).unwrap().stable_id;
        let ts = if optional && mode == 2 {
            vec![]
        } else if c.id == 72098 {
            vec![Target::Player(B)]
        } else {
            vec![Target::Object(victim)]
        };
        if matches!(c.id, 30135 | 46404 | 73673 | 73674 | 73917) {
            let id = put(&mut g, &c.def, A);
            let e = entry(
                c,
                id,
                matches!(c.id, 30135 | 46404),
                usize::from(c.id == 73917),
            )
            .with_targets(ts);
            g.push_to_stack(e);
            if fault {
                g.move_object_by_effect(id, Zone::Graveyard).unwrap();
            }
        } else {
            spell(&mut g, c, ts);
        }
        if mode == 0 {
            if c.id == 72098 {
                g.concede_game(B).unwrap();
            } else if c.id == 2065 {
                act(
                    &mut g,
                    A,
                    vec![Effect::counter(ChooseSpec::SpecificObject(victim))],
                );
                assert_eq!(g.stack.len(), 1);
            } else {
                g.move_object_by_effect(victim, Zone::Exile).unwrap();
            }
        } else if mode == 2 && !optional {
            change(
                &mut g,
                victim,
                Modification::AddAbility(StaticAbility::indestructible()),
            );
        }
        accept(&mut g);
        let ok = usize::from(mode != 0);
        match c.id {
            2065 => {
                assert_eq!(num(&g, B, T), 2 * ok);
                assert!(g.stack.is_empty());
            }
            72098 => {
                assert_eq!(num(&g, A, R), 2 * ok);
                assert_eq!(life(&g, A), 20 + 2 * ok as i32);
            }
            _ => assert_eq!(num(&g, A, if food { F } else { T }), ok),
        }
        if c.id == 24409 {
            assert_eq!(g.player(A).unwrap().hand.len(), ok);
        }
        if fault {
            assert_eq!(g.player(B).unwrap().library.len(), 1 - ok);
        }
        if fault || c.id == 73917 {
            assert_eq!(g.battlefield.contains(&victim), mode == 2);
        }
        if c.id == 38050 && mode == 1 {
            assert!(
                g.battlefield
                    .contains(&g.find_object_by_stable_id(key).unwrap())
            );
        }
    }
}
fn food(c: &Case) {
    match c.id {
        26638 | 26639 | 33198 | 33199 | 49150 | 49151 => {
            let giant = c.id < 30000;
            for mode in 0..4 {
                let mut g = game();
                let x = creature(&mut g, "Target", 2, 3);
                let n = if giant { 4 } else { 1 };
                if mode != 1 {
                    for _ in 0..n {
                        token(&mut g, A, F);
                    }
                }
                spell(
                    &mut g,
                    c,
                    if giant {
                        vec![]
                    } else {
                        vec![Target::Object(x)]
                    },
                );
                if mode == 1 {
                    for _ in 0..n {
                        token(&mut g, A, F);
                    }
                }
                assert_eq!(num(&g, A, F), n);
                if mode == 0 && !giant {
                    g.move_object_by_effect(x, Zone::Exile).unwrap();
                }
                if mode == 2 {
                    resolve_stack_entry_with(&mut g, &mut No)
                        .unwrap()
                        .expect_complete();
                } else {
                    accept(&mut g);
                }
                if giant {
                    assert_eq!(num(&g, A, F), if mode == 2 { 7 } else { 2 });
                    assert_eq!(num(&g, A, Subtype::Giant), usize::from(mode != 2));
                } else {
                    let paid = mode == 1 || mode == 3;
                    assert_eq!(num(&g, A, F), usize::from(!paid));
                    if mode != 0 {
                        let boost = if c.id < 40000 { 3 } else { 2 } + if paid { 2 } else { 0 };
                        assert_eq!(g.current_power(x), Some(2 + boost));
                        assert_eq!(g.current_toughness(x), Some(3 + boost));
                    }
                }
            }
        }
        65421 => {
            for n in [0, 1, 4] {
                let mut g = game();
                for _ in 0..n {
                    put(&mut g, &body(), B);
                }
                spell(&mut g, c, vec![]);
                accept(&mut g);
                assert_eq!(num(&g, A, F), 3);
                assert_eq!(g.player(B).unwrap().graveyard.len(), n.min(3));
            }
        }
        31230 | 27872 => {
            let mut g = game();
            let x = put(&mut g, &body(), B);
            let k = if c.id == 31230 { F } else { T };
            token(&mut g, B, k);
            spell(&mut g, c, vec![Target::Object(x)]);
            let one = put(&mut g, &item(k, true), A);
            token(&mut g, A, k);
            resolve(&mut g);
            if k == F {
                assert_eq!(g.damage_on(x), 3);
            } else {
                assert_eq!(g.current_power(x), Some(10));
                sac(&mut g, one);
                assert_eq!(g.current_power(x), Some(10));
            }
        }
        19321 => {
            let mut g = game();
            let src = cast(&mut g, &c.def, A, vec![]);
            pending(&mut g, src, 1);
            assert!(g.stack[0].targets.is_empty());
            resolve(&mut g);
            assert_eq!(num(&g, A, F), 1);
            pending(&mut g, src, 1);
            assert_eq!(g.stack[0].targets, vec![Target::Object(src)]);
            let old = g.current_power(src).unwrap();
            token(&mut g, A, F);
            resolve(&mut g);
            assert_eq!(g.current_power(src), Some(old + 2));
        }
        _ => unreachable!(),
    }
}
struct No;
impl DecisionMaker for No {
    fn decide_boolean(&mut self, _: &GameState, _: &BooleanContext) -> bool {
        false
    }
    fn decide_objects(&mut self, _: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
        c.candidates
            .iter()
            .filter(|x| x.legal)
            .map(|x| x.id)
            .take(c.min)
            .collect()
    }
}
fn set(g: &mut GameState, x: ObjectId) {
    change(
        g,
        x,
        Modification::SetPowerToughness {
            power: 7.into(),
            toughness: 9.into(),
            sublayer: ironsmith::continuous::PtSublayer::Setting,
        },
    );
}
fn sacrifice(c: &Case) {
    if matches!(c.id, 8501 | 19658 | 19659) {
        let patrol = c.id == 8501;
        let need = if patrol { 3 } else { 1 };
        for n in [need - 1, need, 4] {
            let mut g = game();
            let key = if patrol {
                g.create_object_from_definition(&body(), A, Zone::Hand)
            } else {
                g.create_object_from_definition(&land(true), A, Zone::Library)
            };
            let key = g.object(key).unwrap().stable_id;
            for _ in 0..n {
                let t = token(&mut g, A, if patrol { L } else { F });
                sac(&mut g, t);
            }
            let id = put(&mut g, &c.def, A);
            phase(&mut g, id, false, usize::from(n >= need));
            if n >= need {
                accept(&mut g);
            } else {
                let t = token(&mut g, A, if patrol { L } else { F });
                sac(&mut g, t);
                pending(&mut g, id, 0);
            }
            let next = g.find_object_by_stable_id(key).unwrap();
            assert_eq!(g.battlefield.contains(&next), n >= need);
            if !patrol && n >= need {
                assert!(g.is_tapped(next));
            }
        }
    } else if matches!(c.id, 56045 | 56046) {
        let mut g = game();
        let id = put(&mut g, &c.def, A);
        for i in 0..2 {
            if i == 1 {
                if c.id == 56046 {
                    set(&mut g, id);
                }
                change(
                    &mut g,
                    id,
                    Modification::ModifyPowerToughness {
                        power: 1,
                        toughness: -1,
                    },
                );
                assert_eq!(
                    g.current_toughness(id),
                    Some(if c.id == 56046 { 8 } else { 2 })
                );
            }
            let x = token(&mut g, A, R);
            sac(&mut g, x);
            pending(&mut g, id, 1);
            accept(&mut g);
            assert_eq!(
                (g.current_power(id), g.current_toughness(id)),
                (Some(3 + i), Some(3 - i))
            );
        }
    } else if c.id == 76418 {
        let mut g = game();
        let id = put(&mut g, &c.def, A);
        for (i, p) in [A, B].into_iter().enumerate() {
            let x = put(&mut g, &body(), p);
            assert!(g.current_has_subtype(x, F));
            act(
                &mut g,
                A,
                vec![Effect::destroy(ChooseSpec::SpecificObject(x))],
            );
            pending(&mut g, id, 1);
            resolve(&mut g);
            assert_eq!(g.counter_count(id, PLUS), 2 * (i as u32 + 1));
        }
    } else {
        for valid in [false, true] {
            let mut g = game();
            let id = put(&mut g, &c.def, A);
            let sierra = matches!(c.id, 59002 | 59003);
            if sierra {
                g.add_counters(id, CounterType::Quest, 3);
            }
            let before = g.current_power(id);
            let k = if c.id == 9734 { T } else { F };
            let x = if c.id == 9024 {
                if valid {
                    token(&mut g, A, L)
                } else {
                    put(&mut g, &item(L, false), A)
                }
            } else if matches!(c.id, 45874 | 59002) {
                put(&mut g, &item(if valid { k } else { L }, false), A)
            } else {
                token(&mut g, A, if valid { k } else { L })
            };
            sac(&mut g, x);
            pending(&mut g, id, usize::from(valid));
            if valid {
                resolve(&mut g);
            }
            assert_eq!(life(&g, A), 20);
            match c.id {
                9024 => assert_eq!(g.object_has_ability(id, &StaticAbility::flying()), valid),
                45874 | 45875 => {
                    assert_eq!(num(&g, A, T), usize::from(valid));
                    if valid {
                        assert!(g.is_tapped(*g.battlefield.last().unwrap()));
                    }
                }
                52024 => assert_eq!(g.counter_count(id, PLUS), u32::from(valid)),
                _ => assert_eq!(
                    g.current_power(id),
                    Some(before.unwrap() + if valid { if sierra { 3 } else { 1 } } else { 0 })
                ),
            }
        }
    }
}
fn check(c: &Case) {
    for mode in 0..3 {
        let mut g = game();
        for d in &c.faces {
            g.register_linked_face_definition(d);
        }
        let id = if c.id == 73745 {
            put(&mut g, &c.faces[0], A)
        } else {
            put(&mut g, &c.def, A)
        };
        match c.id {
            9165 | 9166 => {
                if mode == 0 {
                    token(&mut g, A, F);
                }
                phase(&mut g, id, false, usize::from(mode != 0));
                if mode == 1 {
                    token(&mut g, A, F);
                }
                if mode != 0 {
                    resolve(&mut g);
                }
                assert_eq!(num(&g, A, F), 1);
            }
            53664 => {
                for _ in 0..if mode == 0 { 9 } else { 10 } {
                    token(&mut g, A, T);
                }
                phase(&mut g, id, true, usize::from(mode != 0));
                if mode == 1 {
                    let x = *g.battlefield.last().unwrap();
                    sac(&mut g, x);
                }
                if mode != 0 {
                    resolve(&mut g);
                }
                assert_eq!(g.player(B).unwrap().has_lost, mode == 2);
            }
            73745 => {
                for _ in 0..if mode == 0 { 3 } else { 4 } {
                    token(&mut g, A, R);
                }
                act(
                    &mut g,
                    A,
                    vec![Effect::create_tokens(blood_token_definition(), 1)],
                );
                pending(&mut g, id, usize::from(mode != 0));
                if mode == 1 {
                    let x = *g.battlefield.last().unwrap();
                    sac(&mut g, x);
                }
                if mode != 0 {
                    resolve(&mut g);
                }
                assert_eq!(
                    g.current_name(id).unwrap(),
                    if mode == 2 {
                        "Bloodbat Summoner"
                    } else {
                        "Voldaren Bloodcaster"
                    }
                );
            }
            19522 => {
                let mut d = body();
                d.card.subtypes = vec![Subtype::Assassin, Subtype::Pirate];
                for i in 0..3 {
                    let x = put(&mut g, &d, A);
                    if i < mode {
                        g.tap(x);
                    }
                }
                let x = put(&mut g, &d, B);
                g.tap(x);
                phase(&mut g, id, false, 1);
                resolve(&mut g);
                assert_eq!(num(&g, A, T), mode);
            }
            45955 => {
                let x = g.create_object_from_definition(&body(), A, Zone::Graveyard);
                let key = g.object(x).unwrap().stable_id;
                play(
                    &mut g,
                    entry(c, id, true, 0).with_targets(vec![Target::Object(x)]),
                );
                assert_eq!(
                    g.object(g.find_object_by_stable_id(key).unwrap())
                        .unwrap()
                        .zone,
                    Zone::Exile
                );
                if mode == 0 {
                    token(&mut g, A, L);
                }
                phase(&mut g, id, false, usize::from(mode != 0));
                if mode == 1 {
                    token(&mut g, A, L);
                }
                if mode != 0 {
                    resolve(&mut g);
                }
                assert_eq!(g.player(A).unwrap().hand.len(), usize::from(mode == 2));
            }
            _ => unreachable!(),
        }
    }
}
fn enter(c: &Case) {
    let mut g = table(false);
    match c.id {
        31382 | 31383 => {
            let mut d = item(F, true);
            d.card.subtypes.push(Subtype::Squirrel);
            put(&mut g, &d, A);
            token(&mut g, A, F);
            put(&mut g, &d, B);
            let id = cast(&mut g, &c.def, A, vec![]);
            pending(&mut g, id, 1);
            resolve(&mut g);
            assert_eq!(g.counter_count(id, PLUS), 2);
            cast(&mut g, &d, A, vec![]);
            pending(&mut g, id, 1);
            resolve(&mut g);
            assert_eq!(g.counter_count(id, PLUS), 3);
        }
        34288 => {
            for p in [A, B, B, C, C, C] {
                put(&mut g, &body(), p);
            }
            let id = cast(&mut g, &c.def, A, vec![]);
            assert_eq!(g.counter_count(id, CounterType::Named("suspect".into())), 3);
        }
        46391 => {
            let mut d = body();
            for a in [StaticAbility::flying(), StaticAbility::haste()] {
                d.abilities.push(Ability::static_ability(a));
            }
            put(&mut g, &d, A);
            put(&mut g, &d, A);
            let id = cast(&mut g, &c.def, A, vec![]);
            pending(&mut g, id, 1);
            resolve(&mut g);
            assert_eq!(num(&g, A, R), 2);
        }
        42745 => {
            let mut d = body();
            d.card.card_types.push(Land);
            let x = g.create_object_from_definition(&d, B, Zone::Graveyard);
            let id = cast(&mut g, &c.def, A, vec![]);
            pending(&mut g, id, 1);
            assert_eq!(g.stack[0].targets, vec![Target::Object(x)]);
            resolve(&mut g);
            assert_eq!((num(&g, A, T), num(&g, A, Subtype::Rogue)), (1, 1));
        }
        6219 | 6220 => {
            for mode in 0..3 {
                let mut h = table(false);
                library(&mut h, A, 2);
                if mode == 2 {
                    put(
                        &mut h,
                        &named("March of the Machines", "march-of-the-machines"),
                        A,
                    );
                }
                let id = cast(&mut h, &c.def, A, vec![]);
                pending(&mut h, id, 1);
                if mode != 0 {
                    put(&mut h, &land(false), B);
                }
                h.write_life_total(C, 24);
                put(&mut h, &body(), C);
                put(&mut h, &body(), C);
                h.create_object_from_definition(&body(), D, Zone::Hand);
                resolve(&mut h);
                assert_eq!(num(&h, A, T), usize::from(mode != 0));
                assert_eq!(life(&h, A), 24);
                assert_eq!(g_hand(&h, A), 1);
                assert_eq!(num(&h, A, Subtype::Fish), if mode == 2 { 0 } else { 2 });
            }
        }
        _ => unreachable!(),
    }
}
fn g_hand(g: &GameState, p: PlayerId) -> usize {
    g.player(p).unwrap().hand.len()
}
fn combat_cases(c: &Case) {
    for many in [false, true] {
        let mut g = table(c.id == 46869);
        let aura = c.id == 58601;
        let p = if aura { B } else { A };
        let pillage = matches!(c.id, 30276 | 30277);
        let src = if pillage {
            None
        } else {
            Some(put(&mut g, &c.def, A))
        };
        let mut d = body();
        d.card.subtypes = vec![Subtype::Pirate, Subtype::Halfling];
        let mut attackers = vec![];
        if c.id == 51522 || c.id == 7361 {
            attackers.push((src.unwrap(), B));
        } else if aura {
            let x = put(&mut g, &d, B);
            assert!(g.attach_object_to_target(src.unwrap(), AttachmentTarget::Object(x)));
            attackers.push((x, C));
        } else if !pillage || many {
            attackers.push((put(&mut g, &d, p), C));
            if many {
                attackers.push((put(&mut g, &d, p), C));
                attackers.push((put(&mut g, &d, p), D));
            }
        }
        g.turn.active_player = p;
        g.turn.priority_player = Some(p);
        g.turn.phase = Phase::Combat;
        g.turn.step = Some(Step::DeclareAttackers);
        if c.id == 7361 {
            for player in [A, B, C, C] {
                token(&mut g, player, R);
            }
            if many {
                token(&mut g, B, R);
            }
        }
        if c.id == 51522 && many {
            library(&mut g, B, 1);
        }
        let declared = attackers
            .iter()
            .map(|&(creature, player)| {
                g.remove_summoning_sickness(creature);
                ironsmith::AttackerDeclaration {
                    creature,
                    target: AttackTarget::Player(player),
                }
            })
            .collect::<Vec<_>>();
        let mut q = TriggerQueue::new();
        let mut state = CombatState::default();
        if !declared.is_empty() {
            ironsmith::apply_attacker_declarations(&mut g, &mut state, &mut q, &declared).unwrap();
        }
        g.combat = Some(state.clone());
        if pillage {
            if c.id == 30277 {
                g.create_object_from_definition(&body(), B, Zone::Hand);
            }
            g.turn.phase = Phase::NextMain;
            g.turn.step = None;
            g.combat = None;
            spell(&mut g, c, vec![Target::Player(B)]);
            resolve(&mut g);
            assert_eq!(g_hand(&g, B), 0);
            assert_eq!(num(&g, A, T), usize::from(many));
            continue;
        }
        let id = src.unwrap();
        if matches!(c.id, 40523 | 46869 | 51522) {
            g.turn.step = Some(Step::CombatDamage);
            q = combat(&mut g, id, &state);
        }
        let old = g.current_power(id);
        let n = if many && matches!(c.id, 41807 | 46869) {
            2
        } else {
            1
        };
        queue(&mut g, q, id, n);
        for _ in 0..n {
            resolve(&mut g);
        }
        match c.id {
            7361 => assert_eq!(
                g.current_power(id),
                Some(old.unwrap() + 1 + i32::from(many))
            ),
            40523 => assert_eq!(num(&g, A, T), 1 + usize::from(many)),
            41807 => assert_eq!(num(&g, A, F), n),
            46869 | 67937 => assert_eq!(num(&g, A, L), n),
            _ => {
                assert_eq!(num(&g, A, T), 1);
                assert_eq!(num(&g, B, T), 0);
            }
        }
    }
}
fn types(c: &Case) {
    let mut g = game();
    let id = if c.id == 20282 {
        put(&mut g, &named("Goldhound", "goldhound"), A)
    } else {
        put(&mut g, &c.def, A)
    };
    match c.id {
        28190 | 51608 | 57575 => {
            let k = if c.id == 57575 { L } else { F };
            assert!(!g.current_has_subtype(id, k));
            change(&mut g, id, Modification::AddCardTypes(vec![Artifact]));
            assert!(g.current_has_subtype(id, k));
            let x = put(&mut g, &item(T, false), B);
            assert!(!g.current_has_subtype(x, k));
            if c.id == 28190 {
                g.next_turn();
                g.refresh_continuous_state().unwrap();
                assert!(!g.current_has_subtype(id, F));
            }
        }
        17184 | 27931 | 20282 => {
            if c.id == 17184 {
                play(&mut g, entry(c, id, false, 0));
                assert_eq!(g.current_power(id), Some(5));
            }
            if c.id == 20282 {
                let p = g.current_power(id).unwrap();
                spell(&mut g, c, vec![Target::Object(id)]);
                resolve(&mut g);
                assert_eq!(g.current_power(id), Some(p + 4));
            }
            assert!(g.current_has_subtype(id, T));
            assert!(T.is_artifact_subtype() && !T.is_creature_type());
            if c.id != 17184 {
                assert!(g.current_has_subtype(id, Subtype::Dog));
                assert!(!Subtype::Dog.is_artifact_subtype() && Subtype::Dog.is_creature_type());
            }
            change(&mut g, id, Modification::RemoveCardTypes(vec![Artifact]));
            assert!(!g.current_has_subtype(id, T));
            if c.id != 17184 {
                assert!(g.current_has_subtype(id, Subtype::Dog));
            }
        }
        65332 | 65333 | 73017 | 73020 => {
            let clue = c.id < 70000;
            let k = if clue { L } else { T };
            let mut d = item(k, true);
            d.abilities
                .push(Ability::static_ability(StaticAbility::flying()));
            let x = put(&mut g, &d, A);
            let other = put(&mut g, &d, B);
            set(&mut g, x);
            change(
                &mut g,
                x,
                Modification::ModifyPowerToughness {
                    power: 1,
                    toughness: -1,
                },
            );
            g.add_counters(x, PLUS, 1);
            assert_eq!(g.current_power(x), Some(9));
            g.turn.phase = Phase::Combat;
            g.turn.step = Some(Step::BeginCombat);
            let mut q = TriggerQueue::new();
            generate_and_queue_step_triggers(&mut g, &mut q);
            queue(&mut g, q, id, 1);
            accept(&mut g);
            let base = if clue { 6 } else { 3 };
            assert_eq!(
                (g.current_power(x), g.current_toughness(x)),
                (Some(base + 2), Some(base))
            );
            assert!(g.object_has_ability(x, &StaticAbility::flying()));
            assert!(g.current_has_subtype(x, k));
            assert_eq!(g.current_power(other), Some(2));
        }
        37024 | 37025 | 37026 | 73912 => {
            let mut d = body();
            d.card.subtypes = vec![Subtype::Elf];
            d.card.supertypes = vec![Supertype::Snow];
            let x = put(&mut g, &d, B);
            let y = put(&mut g, &d, A);
            let vraska = c.id == 73912;
            let ts = if vraska {
                vec![Target::Object(x)]
            } else {
                vec![Target::Object(x), Target::Object(y)]
            };
            if c.id == 37025 {
                // Use the actual enters trigger to retain per-player assignments
                // when the engine rechecks targets during resolution.
                struct Both(ObjectId, ObjectId);
                impl DecisionMaker for Both {
                    fn decide_targets(
                        &mut self,
                        _: &GameState,
                        ctx: &ironsmith::decisions::context::TargetsContext,
                    ) -> Vec<Target> {
                        let mut chosen = vec![];
                        for req in &ctx.requirements {
                            for id in [self.0, self.1] {
                                let t = Target::Object(id);
                                if req.legal_targets.contains(&t) && !chosen.contains(&t) {
                                    chosen.push(t);
                                }
                            }
                        }
                        chosen
                    }
                }
                let away = g.move_object_by_effect(id, Zone::Hand).unwrap();
                let src = g.move_object_by_effect(away, BF).unwrap();
                let mut q = drain(&mut g, src);
                assert_eq!(q.entries.len(), 1);
                put_triggers_on_stack_with_dm(&mut g, &mut q, &mut Both(y, x)).unwrap();
                assert_eq!(g.stack.len(), 1);
                assert_eq!(g.stack[0].targets.len(), 2);
                for t in ts {
                    assert!(g.stack[0].targets.contains(&t));
                }
                change(&mut g, y, Modification::AddAbility(StaticAbility::shroud()));
                assert!(g.object_has_ability(y, &StaticAbility::shroud()));
                resolve(&mut g);
                assert_eq!(g.current_subtypes(x).unwrap(), vec![T]);
                assert!(!g.current_is_creature(x));
                assert!(g.current_is_creature(y) && g.current_has_subtype(y, Subtype::Elf));
                g.move_object_by_effect(src, Zone::Exile).unwrap();
                assert!(g.current_is_creature(x) && g.current_has_subtype(x, Subtype::Elf));
                return;
            }
            g.push_to_stack(entry(c, id, !vraska, usize::from(vraska)).with_targets(ts));
            if c.id == 37024 {
                g.move_object_by_effect(id, Zone::Exile).unwrap();
            }
            resolve(&mut g);
            if c.id != 37024 {
                assert_eq!(g.current_card_types(x).unwrap(), vec![Artifact]);
                assert_eq!(g.current_subtypes(x).unwrap(), vec![T]);
                assert!(g.current_supertypes(x).unwrap().contains(&Supertype::Snow));
                if !vraska {
                    assert!(!g.current_is_creature(y));
                    g.move_object_by_effect(id, Zone::Exile).unwrap();
                }
            }
            if !vraska {
                assert!(g.current_is_creature(x) && g.current_is_creature(y));
                assert!(g.current_has_subtype(x, Subtype::Elf));
            }
        }
        42399 | 63652 => {
            let x = put(&mut g, &body(), B);
            let aura = put(&mut g, &named("Pacifism", "pacifism"), A);
            let gear = put(&mut g, &named("Short Sword", "short-sword"), B);
            for a in [aura, gear, id] {
                assert!(g.attach_object_to_target(a, AttachmentTarget::Object(x)));
            }
            let key = g.object(aura).unwrap().stable_id;
            sba(&mut g);
            assert!(!g.current_is_creature(x));
            assert!(g.current_has_subtype(x, if c.id == 63652 { F } else { T }));
            assert!(g.object(gear).unwrap().attached_to.is_none());
            assert!(g.battlefield.contains(&id));
            assert_eq!(
                g.object(g.find_object_by_stable_id(key).unwrap())
                    .unwrap()
                    .zone,
                Zone::Graveyard
            );
        }
        _ => unreachable!(),
    }
}
fn death(c: &Case) {
    let mut g = table(false);
    match c.id {
        22531 | 22532 => {
            let token_case = c.id == 22531;
            let x = if token_case {
                g.create_token_object_from_definition(&body(), B, BF)
            } else {
                put(&mut g, &body(), C)
            };
            if !token_case {
                g.set_current_controller(x, B).unwrap();
            }
            assert_eq!(g.current_controller(x), Some(B));
            let key = g.object(x).unwrap().stable_id;
            spell(&mut g, c, vec![Target::Object(x)]);
            resolve(&mut g);
            act(
                &mut g,
                A,
                vec![Effect::destroy(ChooseSpec::SpecificObject(x))],
            );
            sba(&mut g);
            pending(&mut g, x, 1);
            resolve(&mut g);
            for p in [A, B, C] {
                assert_eq!(num(&g, p, T), usize::from(p == B));
            }
            if token_case {
                assert!(g.find_object_by_stable_id(key).is_none());
            } else {
                let next = g.find_object_by_stable_id(key).unwrap();
                assert_eq!(g.current_controller(next), Some(C));
                assert!(g.is_tapped(next));
            }
        }
        31738 => {
            for _ in 0..2 {
                put(&mut g, &c.def, A);
            }
            library(&mut g, B, 3);
            act(&mut g, B, vec![Effect::draw(1)]);
            assert_eq!(num(&g, A, T), 1);
            assert_eq!(g_hand(&g, B), 0);
        }
        51159 | 51160 => {
            put(&mut g, &c.def, A);
            let x = token(&mut g, A, T);
            let y = token(&mut g, A, F);
            g.refresh_continuous_state().unwrap();
            assert!(!g.can_be_sacrificed(x));
            assert!(g.can_be_sacrificed(y));
            act(
                &mut g,
                A,
                vec![Effect::sacrifice(ObjectFilter::artifact(), 1)],
            );
            assert!(g.battlefield.contains(&x));
            assert!(!g.battlefield.contains(&y));
            act(
                &mut g,
                A,
                vec![Effect::sacrifice(ObjectFilter::artifact(), 1)],
            );
            assert!(g.battlefield.contains(&x));
        }
        _ => unreachable!(),
    }
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "invalid" => invalid(c),
        "food" => food(c),
        "sac" => sacrifice(c),
        "check" => check(c),
        "entry" => enter(c),
        "combat" => combat_cases(c),
        "types" => types(c),
        "death" => death(c),
        _ => unreachable!(),
    }
}
