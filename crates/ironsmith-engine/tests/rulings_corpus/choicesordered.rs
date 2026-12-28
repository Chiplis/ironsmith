//! Against both the next and the last seat, distinguish a selected opponent
//! from "each opponent", and simultaneous comparisons from aggregate counts.
use super::*;
use Zone::{Battlefield as BF, Exile, Graveyard as GY, Hand, Library};
use ironsmith::{
    AbilityKind, ChooseSpec, ColorSet, DecisionMaker, Effect, LegalAction, ManaCost, ObjectKind,
    StackEntry, StaticAbility, Step, Subtype, Supertype, Target, TriggerQueue, Until,
    continuous::{ContinuousEffect, EffectTarget, Modification},
    decision::SelectFirstDecisionMaker as First,
    decisions::context::{BooleanContext, SelectObjectsContext, SelectOptionsContext},
    game_loop::{
        check_and_apply_sbas, put_triggers_on_stack_with_dm, resolve_stack_entry_with,
        try_drain_pending_trigger_events,
    },
    object::AttachmentTarget,
};
const C: PlayerId = PlayerId(2);
const ALL: [PlayerId; 3] = [A, B, C];
fn table(life: i32) -> GameState {
    let mut g = GameState::new(vec!["Alice".into(), "Bob".into(), "Carol".into()], life);
    g.turn.active_player = A;
    g.turn.priority_player = Some(A);
    g.turn.turn_number = 2;
    g.turn.phase = Phase::FirstMain;
    g.turn.step = None;
    g
}
fn body() -> CardDefinitionBuilder {
    CardDefinitionBuilder::new(CardId::new(), "Witness")
        .card_types(vec![CardType::Creature])
        .power_toughness(PowerToughness::fixed(2, 2))
        .mana_cost(ManaCost::from_generic(2))
}
fn put(g: &mut GameState, p: PlayerId, z: Zone) -> ObjectId {
    g.create_object_from_definition(&body().build(), p, z)
}
fn fill(g: &mut GameState, p: PlayerId, z: Zone, n: usize) {
    for _ in 0..n {
        put(g, p, z);
    }
}
fn land(g: &mut GameState, p: PlayerId, z: Zone, ty: Subtype) -> ObjectId {
    let d = CardDefinitionBuilder::new(CardId::new(), format!("{ty:?}"))
        .card_types(vec![CardType::Land])
        .supertypes(vec![Supertype::Basic])
        .subtypes(vec![ty])
        .build();
    g.create_object_from_definition(&d, p, z)
}
fn source(g: &mut GameState, c: &Case) -> ObjectId {
    let d = if c.id == 10809 {
        c.faces.last().unwrap()
    } else {
        &c.def
    };
    g.create_object_from_definition(d, A, BF)
}
fn refresh(g: &mut GameState) {
    g.refresh_continuous_state().unwrap();
}
fn leave(g: &mut GameState, p: PlayerId) {
    assert!(g.leave_game(p).unwrap());
    refresh(g);
}
fn life(g: &GameState, p: PlayerId) -> i32 {
    g.player(p).unwrap().life
}
fn tokens(g: &GameState, p: PlayerId, t: Subtype) -> usize {
    g.battlefield
        .iter()
        .filter(|&&id| g.current_controller(id) == Some(p) && g.current_has_subtype(id, t))
        .count()
}
fn hand(g: &GameState, p: PlayerId) -> usize {
    g.player(p).unwrap().hand.len()
}
fn change(g: &mut GameState, x: ObjectId, p: PlayerId) {
    let src = g.new_object_id();
    g.effect_store.continuous_effects.add_effect(
        ContinuousEffect::new(
            src,
            A,
            EffectTarget::Specific(x),
            Modification::ChangeController(p),
        )
        .until(Until::Forever),
    );
    refresh(g);
    assert_eq!(g.current_controller(x), Some(p));
}
#[derive(Default)]
struct Pick {
    appoint: bool,
    order: Vec<PlayerId>,
    offers: Vec<PlayerId>,
    last_accepts: bool,
    face_up: bool,
    skip: bool,
}
impl DecisionMaker for Pick {
    fn decide_boolean(&mut self, g: &GameState, c: &BooleanContext) -> bool {
        self.offers.push(c.player);
        assert!(self.offers.len() < 12);
        if self.face_up {
            assert_eq!(g.exile.len(), 1);
            for p in ALL {
                assert!(g.physical_card_viewable_by(g.exile[0], p));
            }
        }
        c.can_accept && !self.skip && (!self.last_accepts || c.player == C)
    }
    fn decide_options(&mut self, g: &GameState, c: &SelectOptionsContext) -> Vec<usize> {
        if let Some(i) = c.player_choices.iter().position(|&p| p == C).or_else(|| {
            c.options
                .iter()
                .find(|o| o.legal && o.description == "Carol")
                .map(|o| o.index)
        }) {
            assert_eq!(c.player, A);
            self.appoint = true;
            return vec![i];
        }
        First.decide_options(g, c)
    }
    fn decide_objects(&mut self, _: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
        self.order.push(c.player);
        assert!(self.order.len() < 20);
        let xs: Vec<_> = c
            .candidates
            .iter()
            .filter(|o| o.legal)
            .map(|o| o.id)
            .collect();
        let n = if self.skip {
            c.min
        } else {
            c.max.unwrap_or(xs.len())
        };
        xs.into_iter().take(n).collect()
    }
}
fn resolve(g: &mut GameState, dm: &mut Pick) {
    resolve_stack_entry_with(g, dm).unwrap().expect_complete();
    refresh(g)
}
fn one(g: &mut GameState) {
    resolve(g, &mut Pick::default())
}
fn spell(g: &mut GameState, c: &Case) {
    let x = g.create_object_from_definition(&c.def, A, Zone::Stack);
    g.push_to_stack(StackEntry::new(x, A));
}
fn use_ability(g: &mut GameState, x: ObjectId, act: bool, n: usize, targets: Vec<Target>) {
    let (i, p) = g
        .current_abilities(x)
        .unwrap()
        .into_iter()
        .enumerate()
        .filter_map(|(i, a)| match a.kind {
            AbilityKind::Activated(t) if act => Some((i, t.effects)),
            AbilityKind::Triggered(t) if !act => Some((i, t.effects)),
            _ => None,
        })
        .nth(n)
        .expect("ability");
    let o = g.object(x).unwrap();
    let who = g.current_controller(x).unwrap();
    let e = StackEntry::ability(x, who, p)
        .with_ability_index(i)
        .with_source_info(o.stable_id, o.name.to_string())
        .with_targets(targets);
    g.push_to_stack(e)
}
fn effect(g: &mut GameState, p: PlayerId, e: Effect) {
    let x = g.new_object_id();
    g.push_to_stack(StackEntry::ability(x, p, vec![e]));
    one(g)
}
fn enter(g: &mut GameState, c: &Case, dm: &mut Pick) -> ObjectId {
    let x = g.create_object_from_definition(&c.def, A, Hand);
    let key = g.object(x).unwrap().stable_id;
    let src = g.new_object_id();
    g.push_to_stack(StackEntry::ability(
        src,
        A,
        vec![Effect::move_to_zone(
            ChooseSpec::SpecificObject(x),
            BF,
            false,
        )],
    ));
    resolve(g, dm);
    let y = g.find_object_by_stable_id(key).unwrap();
    assert!(g.battlefield.contains(&y));
    y
}
fn triggers(g: &mut GameState, x: ObjectId, step: Option<Step>) -> usize {
    let mut q = TriggerQueue::new();
    if let Some(st) = step {
        g.turn.phase = if st == Step::End {
            Phase::Ending
        } else {
            Phase::Beginning
        };
        g.turn.step = Some(st);
        ironsmith::generate_and_queue_step_triggers(g, &mut q);
    } else {
        try_drain_pending_trigger_events(g, &mut q).unwrap();
    }
    q.entries.retain(|e| e.source == x);
    let n = q.entries.len();
    put_triggers_on_stack_with_dm(g, &mut q, &mut First).unwrap();
    n
}
fn locked(c: &Case) {
    let mut g = table(20);
    for p in ALL {
        let n = if p == C {
            if c.id == 6541 {
                6
            } else if c.id == 14835 {
                5
            } else {
                2
            }
        } else {
            1
        };
        fill(&mut g, p, Hand, n);
        for _ in 0..n {
            g.create_object_from_definition(
                &body().color_indicator(ColorSet::GREEN).build(),
                p,
                GY,
            );
        }
    }
    let mut dm = Pick::default();
    let x = enter(&mut g, c, &mut dm);
    assert_eq!(g.chosen_player(x), Some(C));
    for swapped in [false, true] {
        if swapped {
            change(&mut g, x, B);
        }
        assert_eq!(g.chosen_player(x), Some(C));
        match c.id {
            6541 | 67377 => {
                for p in ALL {
                    let mut h = g.clone();
                    h.turn.active_player = p;
                    h.turn.priority_player = Some(p);
                    assert_eq!(triggers(&mut h, x, Some(Step::Upkeep)), usize::from(p == C));
                    if p == C {
                        one(&mut h);
                        assert_eq!(life(&h, p), if c.id == 6541 { 18 } else { 19 });
                    }
                }
            }
            14835 => {
                assert_eq!(g.player(C).unwrap().max_hand_size, 4);
                assert_eq!(g.player(A).unwrap().max_hand_size, 7);
            }
            30058 => assert_eq!(g.current_power(x), Some(3)),
            46025 => assert_eq!(g.current_power(x), Some(5)),
            _ => {
                assert_eq!(g.current_power(x), Some(2));
                assert_eq!(g.current_toughness(x), Some(2));
            }
        }
    }
    leave(&mut g, C);
    assert!(g.battlefield.contains(&x));
    match c.id {
        6541 | 67377 => {
            for p in [A, B] {
                g.turn.active_player = p;
                assert_eq!(triggers(&mut g, x, Some(Step::Upkeep)), 0);
            }
        }
        14835 => {
            for p in [A, B] {
                assert_eq!(g.player(p).unwrap().max_hand_size, 7);
            }
        }
        30058 => assert_eq!(g.current_power(x), Some(1)),
        46025 => assert_eq!(g.current_power(x), Some(7)),
        _ => {
            assert_eq!(g.current_power(x), Some(0));
            assert_eq!(g.current_toughness(x), Some(0));
            check_and_apply_sbas(&mut g, &mut TriggerQueue::new()).unwrap();
            assert_eq!(g.player(A).unwrap().graveyard.len(), 2);
        }
    }
}
fn depart(c: &Case) {
    let mut g = table(20);
    let x = source(&mut g, c);
    match c.id {
        1119 => {
            let t = put(&mut g, B, BF);
            use_ability(&mut g, x, false, 0, vec![Target::Object(t)]);
            one(&mut g);
            assert_eq!(g.current_controller(t), Some(A));
            g.move_object_by_effect(x, Exile).unwrap();
            g.turn.phase = Phase::Ending;
            g.turn.step = Some(Step::Cleanup);
            ironsmith::turn::execute_cleanup_step(&mut g);
            refresh(&mut g);
            assert_eq!(g.current_controller(t), Some(A));
            leave(&mut g, A);
            assert_eq!(g.current_controller(t), Some(B));
        }
        20251 | 20252 => {
            let y = put(&mut g, A, BF);
            super::myriad::fund(&mut g, "2r");
            use_ability(&mut g, x, false, 0, vec![]);
            if c.id == 20251 {
                leave(&mut g, C);
            }
            one(&mut g);
            let power = if c.id == 20251 { 3 } else { 4 };
            assert_eq!(g.current_power(y), Some(power));
            if c.id == 20252 {
                leave(&mut g, C);
                assert_eq!(g.current_power(y), Some(power));
            }
        }
        75590 => {
            fill(&mut g, A, Library, 3);
            use_ability(&mut g, x, true, 0, vec![]);
            let mut dm = Pick::default();
            resolve(&mut g, &mut dm);
            assert!(dm.appoint);
            assert_eq!(hand(&g, A), 1);
            assert_eq!(g.current_controller(x), Some(C));
            leave(&mut g, C);
            assert_eq!(g.current_controller(x), Some(A));
        }
        76411 | 76412 => {
            use_ability(&mut g, x, true, 0, vec![Target::Player(B)]);
            one(&mut g);
            assert_eq!(g.current_controller(x), Some(B));
            g.turn.active_player = B;
            g.turn.priority_player = Some(B);
            use_ability(&mut g, x, true, 0, vec![Target::Player(C)]);
            one(&mut g);
            assert_eq!(g.current_controller(x), Some(C));
            if c.id == 76411 {
                leave(&mut g, C);
                assert_eq!(g.current_controller(x), Some(B));
            } else {
                leave(&mut g, A);
                assert!(g.object(x).is_none());
            }
        }
        _ => {
            let affected = if matches!(c.id, 25967 | 46151) {
                vec![C]
            } else {
                vec![B, C]
            };
            let ts = if affected.len() == 1 {
                vec![Target::Player(C)]
            } else {
                vec![]
            };
            use_ability(
                &mut g,
                x,
                true,
                match c.id {
                    10789 => 0,
                    25967 => 3,
                    _ => 2,
                },
                ts,
            );
            one(&mut g);
            let mut emblem = vec![];
            for &p in &affected {
                let id = *g
                    .command_zone
                    .iter()
                    .find(|&&e| {
                        g.object(e).is_some_and(|o| {
                            o.kind == ObjectKind::Emblem && o.owner == p && g.controller_of(o) == p
                        })
                    })
                    .expect("recipient owns and controls emblem");
                emblem.push(id);
            }
            leave(&mut g, A);
            for &e in &emblem {
                assert!(g.command_zone.contains(&e));
            }
            if c.id == 10789 {
                g.turn.active_player = B;
                g.turn.priority_player = Some(B);
                let before = life(&g, B);
                assert_eq!(triggers(&mut g, emblem[0], Some(Step::Upkeep)), 1);
                one(&mut g);
                assert_eq!(life(&g, B), before - 1);
            }
        }
    }
}
fn chosen(c: &Case) {
    let mut g = table(20);
    let mut dm = Pick::default();
    match c.id {
        1434 | 1435 => {
            let x = enter(&mut g, c, &mut dm);
            assert_eq!(triggers(&mut g, x, None), 1);
            assert!(g.stack.last().unwrap().targets.is_empty());
            resolve(&mut g, &mut dm);
            assert!(dm.appoint);
            assert_eq!(g.current_controller(x), Some(C));
            if c.id == 1435 {
                g.turn.active_player = C;
                g.turn.priority_player = Some(C);
                assert_eq!(triggers(&mut g, x, Some(Step::Upkeep)), 1);
                one(&mut g);
                assert_eq!(ALL.map(|p| tokens(&g, p, Subtype::Soldier)), [1, 1, 0]);
            }
        }
        4865 => {
            let x = source(&mut g, c);
            let t = put(&mut g, B, BF);
            use_ability(&mut g, x, false, 0, vec![Target::Object(t)]);
            one(&mut g);
            assert_eq!(g.exile.len(), 1);
            use_ability(&mut g, x, false, 1, vec![Target::Player(C)]);
            g.move_object_by_effect(x, GY).unwrap();
            one(&mut g);
            assert_eq!(ALL.map(|p| tokens(&g, p, Subtype::Dinosaur)), [0, 0, 1]);
        }
        15570 | 15571 => {
            let x = source(&mut g, c);
            fill(&mut g, A, GY, 2);
            if c.id == 15570 {
                fill(&mut g, C, GY, 2)
            }
            use_ability(&mut g, x, false, 0, vec![]);
            resolve(&mut g, &mut dm);
            if c.id == 15571 {
                assert!(dm.appoint);
            }
            assert!(dm.order.contains(&C));
            assert_eq!(g.player(A).unwrap().graveyard.len(), 1);
            assert_eq!(
                g.player(C).unwrap().graveyard.len(),
                usize::from(c.id == 15570)
            );
            assert_eq!(g.battlefield.len(), 2 + usize::from(c.id == 15570));
        }
        17469 | 17470 => {
            fill(&mut g, A, Library, 5);
            spell(&mut g, c);
            dm.last_accepts = true;
            dm.face_up = true;
            resolve(&mut g, &mut dm);
            assert_eq!(dm.offers, [B, C]);
            assert_eq!(hand(&g, A), 1);
            assert!(g.exile.is_empty());
        }
        40705 => {
            for n in [0, 1, 3] {
                let mut h = g.clone();
                fill(&mut h, A, Library, n);
                for _ in n..10 {
                    land(&mut h, A, Library, Subtype::Forest);
                }
                spell(&mut h, c);
                one(&mut h);
                assert_eq!(hand(&h, A), n.min(2));
                assert!(
                    h.player(A)
                        .unwrap()
                        .hand
                        .iter()
                        .all(|&id| h.object_has_card_type(id, CardType::Creature))
                );
            }
        }
        _ => unreachable!(),
    }
}
fn compare(c: &Case) {
    for high in [false, true] {
        let mut g = table(if c.id == 31355 { 40 } else { 20 });
        match c.id {
            650 => {
                fill(&mut g, A, Library, 5);
                fill(&mut g, A, BF, 2);
                fill(&mut g, B, BF, 1);
                fill(&mut g, C, BF, if high { 2 } else { 1 });
                spell(&mut g, c);
                one(&mut g);
                assert_eq!(hand(&g, A), if high { 1 } else { 2 });
            }
            1470 | 16648 => {
                fill(&mut g, A, Hand, 2);
                fill(&mut g, B, Hand, 1);
                fill(&mut g, C, Hand, if high { 2 } else { 1 });
                if c.id == 1470 {
                    let x = g.create_object_from_definition(&c.def, A, GY);
                    land(&mut g, A, BF, Subtype::Swamp);
                    refresh(&mut g);
                    assert_eq!(triggers(&mut g, x, Some(Step::Upkeep)), usize::from(!high));
                } else {
                    let x = source(&mut g, c);
                    refresh(&mut g);
                    assert_eq!(g.current_power(x), Some(if high { 2 } else { 3 }));
                    assert_eq!(g.current_toughness(x), Some(if high { 3 } else { 5 }));
                }
            }
            6218 => {
                let x = source(&mut g, c);
                fill(&mut g, A, Library, 3);
                if high {
                    land(&mut g, C, BF, Subtype::Island);
                    g.write_life_total(B, 22);
                    fill(&mut g, B, BF, 2);
                    put(&mut g, C, Hand);
                }
                use_ability(&mut g, x, false, 0, vec![]);
                one(&mut g);
                assert_eq!(life(&g, A), if high { 24 } else { 20 });
                assert_eq!(tokens(&g, A, Subtype::Treasure), usize::from(high));
                assert_eq!(tokens(&g, A, Subtype::Fish), 2 * usize::from(high));
                assert_eq!(hand(&g, A), usize::from(high));
            }
            11589 | 11590 | 56616 => {
                let sponsor = c.id == 56616;
                let ns = if sponsor {
                    [4, 6, 7]
                } else if c.id == 11590 {
                    [3, 3, if high { 4 } else { 3 }]
                } else {
                    [3, 4, if high { 5 } else { 4 }]
                };
                let mut last = None;
                for (p, n) in ALL.into_iter().zip(ns) {
                    for _ in 0..n {
                        last = Some(land(&mut g, p, BF, Subtype::Island));
                    }
                    for _ in 0..4 {
                        land(&mut g, p, Library, Subtype::Plains);
                    }
                }
                let x = enter(&mut g, c, &mut Pick::default());
                let n = triggers(&mut g, x, None);
                assert_eq!(n, usize::from(c.id != 11590 || high));
                if n == 1 {
                    if c.id == 11590 {
                        g.move_object_by_effect(last.unwrap(), GY).unwrap();
                    }
                    one(&mut g);
                }
                let results = ALL.map(|p| tokens(&g, p, Subtype::Plains));
                assert_eq!(
                    results,
                    if sponsor {
                        [3, 1, 0]
                    } else if c.id == 11590 {
                        [0, 0, 0]
                    } else {
                        [if high { 2 } else { 1 }, 0, 0]
                    }
                );
                assert!(
                    g.battlefield
                        .iter()
                        .filter(|&&id| g.current_has_subtype(id, Subtype::Plains))
                        .all(|&id| g.is_tapped(id))
                );
            }
            21309 | 51442 | 74245 | 74487 | 31355 => {
                let x = source(&mut g, c);
                refresh(&mut g);
                if c.id == 31355 {
                    g.write_life_total(A, 24);
                    refresh(&mut g);
                }
                let p = g.current_power(x).unwrap();
                let t = g.current_toughness(x).unwrap();
                let who = if high { C } else { A };
                for pl in [who, if high { B } else { A }] {
                    match c.id {
                        21309 => {
                            g.create_object_from_definition(&body().flying().build(), pl, BF);
                        }
                        51442 => {
                            g.create_object_from_definition(
                                &body().color_indicator(ColorSet::BLACK).build(),
                                pl,
                                BF,
                            );
                        }
                        74245 => {
                            put(&mut g, pl, Exile);
                        }
                        74487 => {
                            land(&mut g, pl, BF, Subtype::Island);
                        }
                        _ => {
                            g.write_life_total(A, if high { 25 } else { 24 });
                        }
                    }
                    refresh(&mut g);
                    if c.id == 21309 {
                        assert_eq!(g.object_has_ability(x, &StaticAbility::flying()), high);
                    } else {
                        let (dp, dt) = if !high {
                            (0, 0)
                        } else {
                            match c.id {
                                51442 => (1, 2),
                                74245 => (2, 2),
                                74487 => (0, 1),
                                _ => (2, 1),
                            }
                        };
                        assert_eq!(
                            (g.current_power(x), g.current_toughness(x)),
                            (Some(p + dp), Some(t + dt))
                        );
                    }
                }
            }
            23458 => {
                g.write_life_total(B, 32);
                g.write_life_total(C, if high { 29 } else { 30 });
                spell(&mut g, c);
                one(&mut g);
                assert_eq!(life(&g, A), 30);
                assert_eq!(tokens(&g, A, Subtype::Giant), usize::from(high));
            }
            25980 => {
                let x = source(&mut g, c);
                if high {
                    for p in [B, C] {
                        fill(&mut g, p, BF, 3);
                    }
                }
                let before = g.counter_count(x, CounterType::Loyalty);
                use_ability(&mut g, x, true, 1, vec![]);
                one(&mut g);
                assert_eq!(tokens(&g, A, Subtype::Beast), 1);
                assert_eq!(
                    g.counter_count(x, CounterType::Loyalty),
                    before + u32::from(high)
                );
            }
            39107 => {
                g.write_life_total(B, 21);
                let ids = [put(&mut g, B, BF), put(&mut g, B, BF)];
                let x = enter(&mut g, c, &mut Pick::default());
                assert_eq!(triggers(&mut g, x, None), 2);
                g.write_life_total(B, 20);
                for y in ids {
                    g.move_object_by_effect(y, GY).unwrap();
                }
                if high {
                    g.write_life_total(C, 21);
                    fill(&mut g, C, BF, 2);
                }
                one(&mut g);
                one(&mut g);
                assert_eq!(life(&g, A), if high { 25 } else { 20 });
                assert_eq!(tokens(&g, A, Subtype::Angel), 1 + usize::from(high));
            }
            68684 | 68685 => {
                spell(&mut g, c);
                if high {
                    g.write_life_total(B, 21);
                    put(&mut g, C, BF);
                }
                one(&mut g);
                assert_eq!(life(&g, A), if high { 26 } else { 20 });
                assert_eq!(tokens(&g, A, Subtype::Soldier), if high { 3 } else { 0 });
            }
            _ => unreachable!(),
        }
    }
}
fn players(c: &Case) {
    for high in [false, true] {
        let mut g = table(20);
        match c.id {
            19054 => {
                if !high {
                    g = game();
                }
                let x = source(&mut g, c);
                for p in [A, B] {
                    g.write_life_total(p, 2);
                    put(&mut g, p, Library);
                }
                if high {
                    put(&mut g, C, Library);
                }
                use_ability(&mut g, x, false, 0, vec![]);
                one(&mut g);
                assert_eq!([life(&g, A), life(&g, B)], [0, 0]);
                if high {
                    assert_eq!(life(&g, C), 18);
                }
                check_and_apply_sbas(&mut g, &mut TriggerQueue::new()).unwrap();
                for p in [A, B] {
                    assert!(g.player(p).unwrap().has_lost);
                }
                if high {
                    assert!(!g.player(C).unwrap().has_lost);
                }
            }
            22458 => {
                let x = source(&mut g, c);
                g.turn.active_player = B;
                use_ability(&mut g, x, false, 0, vec![]);
                let mut dm = Pick {
                    skip: !high,
                    ..Default::default()
                };
                resolve(&mut g, &mut dm);
                assert_eq!(dm.offers, [A]);
                let n = if high { 19 } else { 20 };
                assert_eq!(ALL.map(|p| life(&g, p)), [20, n, n]);
            }
            68715 => {
                let x = source(&mut g, c);
                fill(&mut g, A, Library, 3);
                for p in [B, C] {
                    fill(&mut g, p, Hand, 2);
                    if high {
                        effect(&mut g, p, Effect::discard(2));
                    }
                }
                let n = triggers(&mut g, x, Some(Step::End));
                assert_eq!(n, usize::from(high));
                if n == 1 {
                    one(&mut g);
                }
                assert_eq!(hand(&g, A), n);
                assert_eq!(life(&g, A), 20 - n as i32);
            }
            _ => {
                fill(&mut g, C, Hand, 3);
                fill(&mut g, A, Library, 5);
                match c.id {
                    2435 | 31448 => {
                        let x = source(&mut g, c);
                        use_ability(&mut g, x, c.id == 2435, 0, vec![]);
                    }
                    _ => {
                        if c.id == 3639 && high {
                            g.create_object_from_definition(
                                &body().subtypes(vec![Subtype::Vampire]).build(),
                                A,
                                BF,
                            );
                        }
                        spell(&mut g, c);
                    }
                }
                one(&mut g);
                let lost = if c.id == 3639 && !high { 0 } else { 2 };
                for p in [B, C] {
                    assert_eq!(life(&g, p), 20 - lost);
                }
                assert_eq!(hand(&g, B), 0);
                assert_eq!(hand(&g, C), if matches!(c.id, 4834 | 3639) { 1 } else { 2 });
                assert_eq!(hand(&g, A), if c.id == 4834 { 2 } else { 0 });
                assert_eq!(
                    life(&g, A),
                    match c.id {
                        4834 => 18,
                        3639 if high => 22,
                        _ => 20,
                    }
                );
            }
        }
    }
}
fn can(g: &GameState, p: PlayerId, x: ObjectId) -> bool {
    ironsmith::compute_legal_actions(g, p)
        .unwrap()
        .iter()
        .any(|a| matches!(a,LegalAction::ActivateAbility{source,..} if *source==x))
}
fn legal(c: &Case) {
    for high in [false, true] {
        let mut g = table(20);
        if c.id == 29560 {
            let x = g.create_object_from_definition(&c.def, A, Hand);
            if high {
                land(&mut g, B, BF, Subtype::Island);
            }
            for last in [false, true] {
                if last {
                    land(&mut g, C, BF, Subtype::Forest);
                }
                let o = g.object(x).unwrap();
                let cost = o.mana_cost_owned().unwrap();
                let reduced = ironsmith::decision::calculate_effective_mana_cost(&g, A, o, &cost);
                assert_eq!(
                    reduced.generic_mana_total(),
                    cost.generic_mana_total() - u32::from(!(high && last))
                );
            }
            continue;
        }
        let x = source(&mut g, c);
        match c.id {
            16815 => {
                let y = put(&mut g, B, BF);
                assert!(g.attach_object_to_target(x, AttachmentTarget::Object(y)));
                refresh(&mut g);
                for p in ALL {
                    g.turn.active_player = p;
                    g.turn.priority_player = Some(p);
                    g.player_mut(p).unwrap().mana_pool.colorless = 3;
                    assert_eq!(can(&g, p, x), p != A);
                }
            }
            22571 | 67689 => {
                if c.id == 67689 {
                    land(&mut g, A, Library, Subtype::Forest);
                    use_ability(&mut g, x, false, 0, vec![]);
                    one(&mut g);
                    assert_eq!(g.exile.len(), 1);
                }
                if high {
                    effect(&mut g, C, Effect::lose_life(1));
                    effect(&mut g, C, Effect::gain_life(2));
                    assert_eq!(life(&g, C), 21);
                }
                g.turn.priority_player = Some(A);
                if c.id == 22571 {
                    super::myriad::fund(&mut g, "1r");
                    put(&mut g, A, Hand);
                    assert_eq!(can(&g, A, x), high);
                } else {
                    let id = g.exile[0];
                    assert_eq!(
                        ironsmith::compute_legal_actions(&g, A)
                            .unwrap()
                            .iter()
                            .any(|a| matches!(a,LegalAction::PlayLand{land_id,..}if *land_id==id)),
                        high,
                        "permission before departure"
                    );
                    leave(&mut g, C);
                    g.turn.priority_player = Some(A);
                    assert_eq!(
                        ironsmith::compute_legal_actions(&g, A)
                            .unwrap()
                            .iter()
                            .any(|a| matches!(a,LegalAction::PlayLand{land_id,..}if *land_id==id)),
                        high
                    );
                }
            }
            58405 => {
                fill(&mut g, B, GY, 7);
                fill(&mut g, C, GY, if high { 8 } else { 7 });
                super::myriad::fund(&mut g, "4b");
                refresh(&mut g);
                assert_eq!(can(&g, A, x), high);
            }
            _ => unreachable!(),
        }
    }
}
fn range(c: &Case) {
    let n = if c.id == 2862 { 4 } else { 5 };
    let ps = (0..n).map(PlayerId).collect::<Vec<_>>();
    let mut g = GameState::new(ps.iter().map(|p| format!("Seat {}", p.0)).collect(), 20);
    g.turn.active_player = A;
    g.turn.priority_player = Some(A);
    g.turn.turn_number = 2;
    g.enable_limited_range_of_influence(ps.clone(), vec![1; ps.len()])
        .unwrap();
    assert!(g.player_is_within_range(A, B) && !g.player_is_within_range(A, C));
    let d = if c.id == 19668 {
        c.faces.last().unwrap()
    } else {
        &c.def
    };
    let x = g.create_object_from_definition(d, A, BF);
    match c.id {
        2862 => {
            for (&p, l) in ps.iter().zip([4, 8, 11, 7]) {
                g.write_life_total(p, l);
            }
            use_ability(&mut g, x, false, 0, vec![]);
            one(&mut g);
            assert_eq!(
                ps.iter().map(|&p| life(&g, p)).collect::<Vec<_>>(),
                vec![8, 11, 11, 11]
            );
        }
        17575 => {
            use_ability(&mut g, x, false, 1, vec![]);
            one(&mut g);
            for (i, p) in ps.into_iter().enumerate() {
                let pl = g.player(p).unwrap();
                assert_eq!(pl.is_in_game(), matches!(i, 2 | 3));
                assert!(!pl.has_lost && !pl.has_won);
            }
        }
        _ => {
            effect(&mut g, A, Effect::win_the_game());
            for (i, p) in ps.into_iter().enumerate() {
                let pl = g.player(p).unwrap();
                assert_eq!(pl.has_lost, matches!(i, 1 | 4));
                assert!(!pl.has_won);
            }
            assert_eq!(triggers(&mut g, x, None), 2);
            one(&mut g);
            one(&mut g);
            assert_eq!(
                g.counter_count(x, CounterType::PlusOnePlusOne),
                if c.id == 7120 { 10 } else { 26 }
            );
        }
    }
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "range" => range(c),
        "locked" => locked(c),
        "depart" => depart(c),
        "chosen" => chosen(c),
        "compare" => compare(c),
        "players" => players(c),
        "legal" => legal(c),
        _ => unreachable!(),
    }
}
