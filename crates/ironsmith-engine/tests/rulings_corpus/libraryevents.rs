//! Distinguish simultaneous zone changes from independent instructions.
//! Count triggers before target selection and verify resolution separately.
use super::*;
use ironsmith::{
    ChooseSpec, DecisionMaker, Effect, ManaCost, ObjectFilter, StackEntry, Subtype, Supertype,
    Target, TriggerQueue,
    decision::SelectFirstDecisionMaker as First,
    decisions::context::{BooleanContext, SelectObjectsContext},
    game_loop::{
        put_triggers_on_stack_with_dm, resolve_stack_entry_with, try_drain_pending_trigger_events,
    },
    ids::StableId,
};
const G: Zone = Zone::Graveyard;
const F: Zone = Zone::Battlefield;
const H: Zone = Zone::Hand;
const L: Zone = Zone::Library;
const X: Zone = Zone::Exile;
const PLUS: CounterType = CounterType::PlusOnePlusOne;
struct Yes;
impl DecisionMaker for Yes {
    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        c.can_accept
    }
    fn decide_objects(&mut self, g: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
        First.decide_objects(g, c)
    }
}
fn fixture(route: &str, name: &str) -> CardDefinition {
    super::subject(&serde_json::json!({"route":route,"faces":[name]})).remove(0)
}
fn piece(t: CardType) -> CardDefinitionBuilder {
    CardDefinitionBuilder::new(CardId::new(), "Observer sample")
        .card_types(vec![t])
        .power_toughness(PowerToughness::fixed(5, 5))
        .mana_cost(ManaCost::from_generic(2))
}
fn id(g: &GameState, i: ObjectId) -> StableId {
    g.object(i).unwrap().stable_id
}
fn at(g: &GameState, s: StableId, z: Zone) -> ObjectId {
    let x = g.find_object_by_stable_id(s).unwrap();
    assert_eq!(g.object(x).unwrap().zone, z);
    x
}
fn resolve(g: &mut GameState) {
    resolve_stack_entry_with(g, &mut Yes)
        .unwrap()
        .expect_complete();
    g.refresh_continuous_state().unwrap();
}
fn action(g: &mut GameState, e: Effect) {
    let src = g.new_object_id();
    g.push_to_stack(StackEntry::ability(src, A, vec![e]));
    resolve(g);
}
fn destroy(g: &mut GameState, x: ObjectId) {
    action(g, Effect::destroy(ChooseSpec::SpecificObject(x)))
}
fn wipe(g: &mut GameState) {
    action(g, Effect::destroy_all(ObjectFilter::permanent()))
}
fn drain(g: &mut GameState) -> TriggerQueue {
    let mut q = TriggerQueue::new();
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    q
}
fn stage(g: &mut GameState, n: usize) {
    let mut q = drain(g);
    assert_eq!(q.entries.len(), n, "trigger count before stacking");
    put_triggers_on_stack_with_dm(g, &mut q, &mut First).unwrap();
}
fn leave(c: &Case) {
    for separate in [true, false] {
        let mut g = game();
        let src = g.create_object_from_definition(&c.def, A, F);
        if c.id == 603 {
            g.set_class_level(src, 2);
        }
        if c.id == 62911 {
            for _ in 0..3 {
                g.create_object_from_definition(&piece(CardType::Land).build(), A, L);
            }
        }
        g.refresh_continuous_state().unwrap();
        let d = piece(CardType::Creature)
            .card_types(vec![CardType::Artifact, CardType::Creature])
            .build();
        let cards = (0..3)
            .map(|_| g.create_object_from_definition(&d, A, G))
            .collect::<Vec<_>>();
        let n = if separate { 3 } else { 1 };
        if separate {
            for x in cards {
                action(&mut g, Effect::exile(ChooseSpec::SpecificObject(x)));
                stage(&mut g, 1);
            }
        } else {
            let trap = fixture("ravenous-trap", "Ravenous Trap");
            let x = g.create_object_from_definition(&trap, B, Zone::Stack);
            g.push_to_stack(StackEntry::new(x, B).with_targets(vec![Target::Player(A)]));
            resolve(&mut g);
            stage(&mut g, 1);
        }
        assert_eq!(g.exile.len(), 3);
        assert_eq!(g.stack.len(), n);
        for _ in 0..n {
            resolve(&mut g);
        }
        match c.id {
            603 | 25394 => assert_eq!(
                g.player(B).unwrap().life,
                20 - (if c.id == 603 { 2 } else { 1 }) * n as i32
            ),
            37890 => assert_eq!(g.counter_count(src, PLUS), n as u32),
            32502 | 51367 | 59548 => assert_eq!(
                g.battlefield.len(),
                1 + n * if c.id == 32502 { 2 } else { 1 }
            ),
            _ => {}
        }
    }
}
fn mill(c: &Case) {
    for separate in [false, true] {
        let mut g = game();
        let d = piece(if matches!(c.id, 16899 | 58963) {
            CardType::Creature
        } else {
            CardType::Land
        })
        .build();
        let src = if matches!(c.id, 10506 | 25582) {
            None
        } else {
            Some(g.create_object_from_definition(&c.def, A, F))
        };
        if c.id == 13566 {
            g.create_object_from_definition(&piece(CardType::Instant).build(), A, L);
        }
        let original = src.and_then(|s| g.current_power(s));
        for _ in 0..3 {
            g.create_object_from_definition(&d, A, L);
        }
        if matches!(c.id, 10506 | 25582) {
            g.create_object_from_definition(&c.def, A, L);
        }
        if c.id == 10506 {
            g.player_mut(A).unwrap().mana_pool.green = 2;
        }
        if c.id == 13566 {
            g.turn.phase = Phase::Beginning;
            g.turn.step = Some(ironsmith::Step::Upkeep);
            let mut q = TriggerQueue::new();
            ironsmith::generate_and_queue_step_triggers(&mut g, &mut q);
            put_triggers_on_stack_with_dm(&mut g, &mut q, &mut First).unwrap();
            assert_eq!(g.stack.len(), 1);
            resolve(&mut g);
            assert!(g.stack.is_empty());
            assert_eq!(g.player(A).unwrap().graveyard.len(), 3);
        } else if separate && src.is_some() {
            for _ in 0..3 {
                action(&mut g, Effect::mill(1));
            }
        } else {
            action(&mut g, Effect::mill(if src.is_some() { 3 } else { 4 }));
        }
        let n = match c.id {
            10506 | 13566 => 3,
            13966 | 25582 => 1,
            _ if separate => 3,
            _ => 1,
        };
        if src.is_none() {
            assert_eq!(g.player(A).unwrap().graveyard.len(), 4);
        }
        stage(&mut g, n);
        assert_eq!(g.stack.len(), n);
        for _ in 0..n {
            resolve(&mut g);
        }
        match c.id {
            10506 => assert_eq!(g.player(A).unwrap().hand.len(), 1),
            13566 => assert_eq!(g.counter_count(src.unwrap(), PLUS), 3),
            16899 => assert_eq!(
                g.current_power(src.unwrap()),
                Some(original.unwrap() + n as i32)
            ),
            25582 => assert_eq!(g.player(A).unwrap().library.len(), 4),
            _ => assert_eq!(g.battlefield.len(), 1 + n),
        }
        if matches!(c.id, 10506 | 13566 | 25582) {
            break;
        }
    }
}
fn yard(c: &Case) {
    use CardType::*;
    for ready in [true, false] {
        let mut g = game();
        let src = g.create_object_from_definition(
            &c.def,
            A,
            if ready {
                G
            } else if c.id == 50290 {
                F
            } else {
                H
            },
        );
        g.refresh_continuous_state().unwrap();
        match c.id {
            21154 => {
                let x = g.create_object_from_definition(&piece(Creature).build(), B, G);
                g.move_object_by_effect(x, X).unwrap();
            }
            43700 => {
                let x = creature(&mut g, "Receiver", 2, 2);
                action(
                    &mut g,
                    Effect::put_counters(PLUS, 2, ChooseSpec::SpecificObject(x)),
                );
            }
            50793 => action(
                &mut g,
                Effect::gain_life_player(2, ChooseSpec::SpecificPlayer(B)),
            ),
            _ => {
                let d = match c.id {
                    7104 => piece(Creature).subtypes(vec![Subtype::Demon]),
                    31485 => piece(Land),
                    47475 => piece(Artifact),
                    72422 => piece(Land).subtypes(vec![Subtype::Swamp]),
                    _ => piece(Creature).power_toughness(PowerToughness::fixed(1, 1)),
                }
                .build();
                let x = g.create_object_from_definition(&d, A, if c.id == 50290 { G } else { H });
                g.move_object_by_effect(x, F).unwrap();
            }
        }
        let q = drain(&mut g);
        assert_eq!(
            q.entries.iter().filter(|e| e.source == src).count(),
            usize::from(ready)
        );
        if !ready {
            g.move_object_by_effect(src, G).unwrap();
            assert!(drain(&mut g).entries.is_empty());
        }
    }
}
fn dies(c: &Case) {
    use CardType::*;
    for exiled in [false, true] {
        let mut g = game();
        let src = g.create_object_from_definition(&c.def, A, F);
        let n = match c.id {
            1028 | 41086 | 48227 | 56012 | 59940 => 2,
            _ => 1,
        };
        let p = if matches!(c.id, 48227 | 56012) { B } else { A };
        let t = if matches!(c.id, 1472 | 40327 | 48995 | 56807 | 59940 | 75942) {
            Artifact
        } else {
            Creature
        };
        let d = if c.id == 76450 {
            piece(t).supertypes(vec![Supertype::Legendary]).build()
        } else {
            piece(t).build()
        };
        let others = (0..n)
            .map(|_| {
                let x = g.create_object_from_definition(&d, p, F);
                id(&g, x)
            })
            .collect::<Vec<_>>();
        if c.id == 41086 {
            g.create_object_from_definition(&piece(Land).build(), A, F);
        }
        if c.id == 56807 {
            g.create_object_from_definition(
                &piece(Artifact).mana_cost(ManaCost::from_generic(1)).build(),
                A,
                G,
            );
        }
        g.refresh_continuous_state().unwrap();
        if exiled {
            action(&mut g, Effect::exile_all(ObjectFilter::permanent()));
        } else {
            wipe(&mut g);
        }
        assert!(!g.battlefield.contains(&src));
        for &s in &others {
            at(&g, s, if exiled { X } else { G });
        }
        let mut q = drain(&mut g);
        let expected = n + usize::from(matches!(c.id, 1028 | 1472 | 41086 | 44095 | 56807 | 59940));
        assert_eq!(q.entries.len(), expected, "simultaneous departure triggers");
        if matches!(c.id, 75942 | 76450 | 48227 | 44095 | 59940) {
            put_triggers_on_stack_with_dm(&mut g, &mut q, &mut First).unwrap();
            for _ in 0..expected {
                resolve(&mut g);
            }
            match c.id {
                75942 | 76450 => {
                    at(&g, others[0], H);
                }
                48227 => assert_eq!(g.players[1].life, 18),
                44095 => assert_eq!(g.players[0].life, 30),
                59940 => {
                    assert_eq!(g.battlefield.len(), 3);
                    assert!(g.battlefield.iter().all(|&x| g.is_tapped(x)));
                }
                _ => unreachable!(),
            }
        }
        if c.id != 59940 {
            break;
        }
    }
}
fn absent(c: &Case) {
    for simultaneous in [false, true] {
        let mut g = game();
        let src = g.create_object_from_definition(&c.def, A, F);
        let d = if matches!(c.id, 55956 | 59652 | 76569) {
            piece(CardType::Land).subtypes(vec![Subtype::Desert])
        } else {
            piece(CardType::Creature)
        }
        .build();
        let x = g.create_object_from_definition(&d, if c.id == 50312 { B } else { A }, F);
        if simultaneous {
            wipe(&mut g);
        } else {
            destroy(&mut g, x);
        }
        assert!(!g.battlefield.contains(&x));
        assert_eq!(g.battlefield.contains(&src), !simultaneous);
        assert_eq!(
            drain(&mut g).entries.len(),
            usize::from(!simultaneous),
            "from-anywhere trigger"
        );
    }
}
fn token(c: &Case) {
    for token in [true, false] {
        let mut g = game();
        let src = g.create_object_from_definition(&c.def, A, F);
        let d = piece(CardType::Creature)
            .subtypes(vec![Subtype::Rat])
            .build();
        let p = if c.id == 1032 { A } else { B };
        let x = if token {
            g.create_token_object_from_definition(&d, p, F)
        } else {
            g.create_object_from_definition(&d, p, F)
        };
        destroy(&mut g, x);
        let n = usize::from(c.id != 73956 || !token);
        let mut q = TriggerQueue::new();
        ironsmith::game_loop::check_and_apply_sbas(&mut g, &mut q).unwrap();
        try_drain_pending_trigger_events(&mut g, &mut q).unwrap();
        assert_eq!(q.entries.len(), n);
        put_triggers_on_stack_with_dm(&mut g, &mut q, &mut First).unwrap();
        assert_eq!(g.player(p).unwrap().graveyard.len(), usize::from(!token));
        if n > 0 {
            resolve(&mut g);
        }
        if c.id != 1032 {
            assert_eq!(g.counter_count(src, PLUS), n as u32);
        }
    }
}
fn respond(c: &Case) {
    for mode in 0..=2 {
        let mut g = game();
        let self_dead = matches!(c.id, 2269 | 5262 | 29152);
        let src = g.create_object_from_definition(
            &c.def,
            A,
            if self_dead || c.id == 20784 {
                F
            } else if mode == 2 && c.id == 8512 {
                H
            } else {
                G
            },
        );
        let probe = id(&g, src);
        if c.id == 2269 && mode == 2 {
            g.create_object_from_definition(&fixture("rest-in-peace", "Rest in Peace"), A, F);
        }
        g.refresh_continuous_state().unwrap();
        let mut tracked = probe;
        let mut extra = None;
        if c.id == 5262 {
            let x = g.create_object_from_definition(&piece(CardType::Creature).build(), A, G);
            extra = Some(id(&g, x));
        }
        if self_dead {
            destroy(&mut g, src);
        } else if c.id == 52367 {
            let land = g.create_object_from_definition(&fixture("forest", "Forest"), A, H);
            g.move_object_by_effect(land, F).unwrap();
        } else {
            let x = g.create_object_from_definition(
                &piece(CardType::Creature)
                    .subtypes(vec![Subtype::Dragon])
                    .build(),
                A,
                F,
            );
            if c.id == 20784 {
                tracked = id(&g, x);
            }
            destroy(&mut g, x);
        }
        if mode == 2 && matches!(c.id, 2269 | 8512) {
            if c.id == 2269 {
                at(&g, probe, X);
            }
            assert_eq!(drain(&mut g).entries.len(), 0);
            continue;
        }
        stage(&mut g, 1);
        assert_eq!(g.stack.len(), 1);
        let x = at(&g, tracked, G);
        if mode != 0 {
            let ex = g.move_object_by_effect(x, X).unwrap();
            if mode == 2 {
                g.move_object_by_effect(ex, G).unwrap();
            }
        }
        g.player_mut(A).unwrap().mana_pool.black = 1;
        g.player_mut(A).unwrap().mana_pool.white = 1;
        g.player_mut(A).unwrap().mana_pool.colorless = 1;
        resolve(&mut g);
        if let Some(s) = extra {
            at(&g, s, L);
        }
        if c.id == 8512 {
            assert_eq!(g.battlefield.len(), usize::from(mode == 0));
            continue;
        }
        let dst = match c.id {
            2269 | 29152 => L,
            5262 => X,
            7820 => F,
            _ => H,
        };
        at(
            &g,
            tracked,
            match mode {
                0 => dst,
                1 => X,
                // Returned Barishi is a new object, included among all creature cards.
                2 if c.id == 5262 => L,
                _ => G,
            },
        );
    }
}
fn jailer(c: &Case) {
    for present in [false, true] {
        let mut g = game();
        let target = if c.id == 2268 {
            c.def.clone()
        } else {
            match c.id {
                76445 => fixture("narcomoeba", "Narcomoeba"),
                76446 => fixture("doomed-traveler", "Doomed Traveler"),
                76447 => fixture("arcbound-worker", "Arcbound Worker"),
                76448 => fixture("darksteel-colossus", "Darksteel Colossus"),
                _ => unreachable!(),
            }
        };
        if c.id == 2268 {
            let d = if present {
                fixture("yixlid-jailer", "Yixlid Jailer")
            } else {
                fixture("humility", "Humility")
            };
            g.create_object_from_definition(&d, B, F);
        } else if present {
            g.create_object_from_definition(&c.def, B, F);
        }
        let x = g.create_object_from_definition(
            &target,
            A,
            match c.id {
                76445 | 76448 => L,
                76447 => G,
                _ => F,
            },
        );
        let s = id(&g, x);
        g.refresh_continuous_state().unwrap();
        match c.id {
            76445 | 76448 => action(&mut g, Effect::mill(1)),
            76447 => {
                let result = g
                    .move_object_with_etb_processing_with_dm(x, F, &mut Yes)
                    .unwrap();
                assert!(!result.pending && result.programs.is_empty());
            }
            _ => destroy(&mut g, x),
        }
        match c.id {
            76447 => assert_eq!(g.counter_count(at(&g, s, F), PLUS), 1),
            76448 => {
                at(&g, s, L);
                assert!(g.player(A).unwrap().graveyard.is_empty());
                assert!(drain(&mut g).entries.is_empty());
            }
            _ => {
                let n = usize::from(match c.id {
                    2268 => present,
                    76445 => !present,
                    _ => true,
                });
                stage(&mut g, n);
                if n > 0 {
                    resolve(&mut g);
                }
                match c.id {
                    2268 => {
                        at(&g, s, if present { L } else { G });
                    }
                    76445 => {
                        at(&g, s, if present { G } else { F });
                    }
                    76446 => assert_eq!(g.battlefield.len(), 1 + usize::from(present)),
                    _ => unreachable!(),
                }
            }
        }
    }
}
fn well(c: &Case) {
    let mut g = game();
    let x = g.create_object_from_definition(&c.def, A, H);
    let src = g.move_object_by_effect(x, F).unwrap();
    stage(&mut g, 1);
    assert_eq!(g.stack.len(), 1);
    destroy(&mut g, src);
    stage(&mut g, 1);
    assert_eq!(g.stack.len(), 2);
}
fn returns(c: &Case) {
    let mut g = game();
    let src = g.create_object_from_definition(&c.def, A, if c.id == 2411 { F } else { G });
    let s = id(&g, src);
    for _ in 0..2 {
        g.create_object_from_definition(&piece(CardType::Creature).build(), A, F);
    }
    action(&mut g, Effect::destroy_all(ObjectFilter::creature()));
    stage(&mut g, 2);
    g.player_mut(A).unwrap().mana_pool.black = 2;
    resolve(&mut g);
    assert_eq!(g.battlefield.len(), 1);
    if c.id == 44954 {
        let x = at(&g, s, F);
        destroy(&mut g, x);
    }
    resolve(&mut g);
    at(&g, s, G);
    assert_eq!(g.battlefield.len(), usize::from(c.id == 2411));
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "leave" => leave(c),
        "mill" => mill(c),
        "yard" => yard(c),
        "dies" => dies(c),
        "absent" => absent(c),
        "token" => token(c),
        "respond" => respond(c),
        "jailer" => jailer(c),
        "well" => well(c),
        "return" => returns(c),
        _ => unreachable!(),
    }
}
