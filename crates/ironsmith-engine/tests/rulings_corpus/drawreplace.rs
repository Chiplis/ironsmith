//! Compare actual draws against attempted draws, using the move history,
//! resulting hand and library, and the loss check at the next SBA window.
use super::*;
use ironsmith::{
    AbilityKind, ChooseSpec, DecisionMaker, Effect, ManaCost, StackEntry, Step, Target,
    TriggerQueue,
    decision::SelectFirstDecisionMaker as First,
    decisions::context::{
        BooleanContext, PartitionContext, SelectObjectsContext, SelectOptionsContext,
    },
    events::other::{CardDiscardedEvent, CardsDrawnEvent},
    game_loop::{
        generate_and_queue_step_triggers, put_triggers_on_stack_with_dm, resolve_stack_entry_with,
        try_drain_pending_trigger_events,
    },
    ids::StableId,
    object::AttachmentTarget,
};
const H: Zone = Zone::Hand;
const L: Zone = Zone::Library;
const F: Zone = Zone::Battlefield;
const G: Zone = Zone::Graveyard;
const X: Zone = Zone::Exile;
const C: PlayerId = PlayerId(2);
#[derive(Default)]
struct Pick {
    yes: bool,
    all: bool,
    pay: Vec<bool>,
}
impl DecisionMaker for Pick {
    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        if !c.can_accept {
            return false;
        }
        if !self.pay.is_empty() && c.player == B {
            return self.pay.remove(0);
        }
        self.yes
    }
    fn decide_options(&mut self, g: &GameState, c: &SelectOptionsContext) -> Vec<usize> {
        if self.yes
            && let Some(o) = c
                .options
                .iter()
                .find(|o| o.legal && o.description == "Confirm payment")
        {
            return vec![o.index];
        }
        First.decide_options(g, c)
    }
    fn decide_objects(&mut self, g: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
        if self.all || self.yes && c.min == 0 {
            return c
                .candidates
                .iter()
                .filter(|o| o.legal)
                .map(|o| o.id)
                .take(if self.all {
                    c.max.unwrap_or(usize::MAX)
                } else {
                    1
                })
                .collect();
        }
        First.decide_objects(g, c)
    }
    fn decide_partition(&mut self, _: &GameState, _: &PartitionContext) -> Vec<ObjectId> {
        vec![]
    }
}
fn yes() -> Pick {
    Pick {
        yes: true,
        ..Default::default()
    }
}
fn fixture(route: &str, n: &str) -> CardDefinition {
    super::subject(&serde_json::json!({"route":route,"faces":[n]})).remove(0)
}
fn three() -> GameState {
    let mut g = GameState::new(vec!["A".into(), "B".into(), "C".into()], 20);
    g.turn.phase = Phase::FirstMain;
    g.turn.active_player = A;
    g.turn.priority_player = Some(A);
    g.turn.turn_number = 2;
    g
}
fn body(t: CardType) -> CardDefinition {
    CardDefinitionBuilder::new(CardId::new(), "Sample")
        .card_types(vec![t])
        .mana_cost(ManaCost::from_generic(3))
        .power_toughness(PowerToughness::fixed(2, 2))
        .build()
}
fn seed(g: &mut GameState, p: PlayerId, z: Zone, n: usize) -> Vec<StableId> {
    (0..n)
        .map(|_| {
            let x = g.create_object_from_definition(&body(CardType::Instant), p, z);
            g.object(x).unwrap().stable_id
        })
        .collect()
}
fn at(g: &GameState, s: StableId, z: Zone) -> ObjectId {
    let i = g.find_object_by_stable_id(s).unwrap();
    assert_eq!(g.object(i).unwrap().zone, z);
    i
}
fn enter(g: &mut GameState, d: &CardDefinition, p: PlayerId) -> ObjectId {
    let i = g.create_object_from_definition(d, p, F);
    g.refresh_continuous_state().unwrap();
    i
}
fn draws(g: &GameState, p: PlayerId) -> usize {
    g.turn_store.turn_history.cards_drawn_by_player(p) as usize
}
fn discards(g: &GameState, p: PlayerId) -> usize {
    g.turn_store
        .turn_history
        .event_records
        .iter()
        .filter_map(|r| r.event.downcast::<CardDiscardedEvent>())
        .filter(|e| e.player == p)
        .count()
}
fn resolve(g: &mut GameState, dm: &mut Pick) {
    resolve_stack_entry_with(g, dm).unwrap().expect_complete();
    g.refresh_continuous_state().unwrap();
}
fn action(g: &mut GameState, p: PlayerId, e: Vec<Effect>, dm: &mut Pick) {
    let src = g.new_object_id();
    g.push_to_stack(StackEntry::ability(src, p, e));
    resolve(g, dm);
}
fn draw(g: &mut GameState, p: PlayerId, n: i32) {
    action(g, p, vec![Effect::draw(n)], &mut yes())
}
fn spell(g: &mut GameState, d: &CardDefinition, p: PlayerId, targets: Vec<Target>) {
    let src = g.create_object_from_definition(d, p, Zone::Stack);
    g.push_to_stack(StackEntry::new(src, p).with_targets(targets));
}
fn ability(g: &mut GameState, c: &Case, targets: Vec<Target>) -> ObjectId {
    let d = if c.id == 8156 { &c.faces[1] } else { &c.def };
    let src = enter(g, d, A);
    let mut list = d
        .abilities
        .iter()
        .enumerate()
        .filter_map(|(i, a)| match &a.kind {
            AbilityKind::Triggered(a) if c.id != 64382 => Some((i, a.effects.clone())),
            AbilityKind::Activated(a) if !matches!(c.id, 47699 | 66651 | 25358) => {
                Some((i, a.effects.clone()))
            }
            _ => None,
        });
    let (i, e) = if matches!(c.id, 34789 | 34833 | 45172 | 25358 | 66651) {
        list.next_back()
    } else {
        list.next()
    }
    .unwrap();
    g.push_to_stack(
        StackEntry::ability(src, A, e)
            .with_ability_index(i)
            .with_targets(targets),
    );
    src
}
fn step(g: &mut GameState, s: Step) {
    g.turn.phase = if s == Step::End {
        Phase::Ending
    } else {
        Phase::Beginning
    };
    g.turn.step = Some(s);
    let mut q = TriggerQueue::new();
    generate_and_queue_step_triggers(g, &mut q);
    put_triggers_on_stack_with_dm(g, &mut q, &mut First).unwrap();
}
fn actual_draw_step(g: &mut GameState) {
    g.turn.phase = Phase::Beginning;
    g.turn.step = Some(Step::Draw);
    ironsmith::turn::execute_draw_step_with(g, &mut yes()).unwrap();
}
fn sba(g: &mut GameState) {
    ironsmith::check_and_apply_sbas(g, &mut TriggerQueue::new()).unwrap();
}
fn chains(c: &Case) {
    for h in 0..=3 {
        let mut g = game();
        let count = if c.id == 10619 { 2 } else { 1 };
        for _ in 0..count {
            enter(&mut g, &c.def, B);
        }
        let old = seed(&mut g, A, H, h);
        let top = seed(&mut g, A, L, 3)[2];
        if c.id == 10620 {
            actual_draw_step(&mut g);
            at(&g, top, H);
            assert_eq!(draws(&g, A), 1);
            assert_eq!(discards(&g, A), 0);
            draw(&mut g, A, 1);
            assert_eq!(discards(&g, A), 1);
            assert_eq!(draws(&g, A), 2);
        } else {
            if c.id == 10618 {
                let v = enter(&mut g, &fixture("psychic-vortex", "Psychic Vortex"), A);
                step(&mut g, Step::Upkeep);
                resolve(&mut g, &mut yes());
                assert!(g.battlefield.contains(&v));
            } else {
                draw(&mut g, A, 1);
            }
            assert_eq!(discards(&g, A), h.min(count));
            assert_eq!(draws(&g, A), usize::from(h >= count));
            assert_eq!(g.players[0].library.len(), 2);
            at(&g, top, if h >= count { H } else { G });
            if h < count {
                for s in old {
                    at(&g, s, G);
                }
            }
        }
    }
}
fn maralen(c: &Case) {
    let mut g = game();
    enter(&mut g, &c.def, B);
    seed(&mut g, A, L, 4);
    match c.id {
        40746 => {
            let v = enter(&mut g, &fixture("psychic-vortex", "Psychic Vortex"), A);
            step(&mut g, Step::Upkeep);
            resolve(&mut g, &mut yes());
            assert!(!g.battlefield.contains(&v));
            assert_eq!(draws(&g, A), 0, "draw as a cost");
            actual_draw_step(&mut g);
            assert_eq!(draws(&g, A), 0, "turn-based draw");
            draw(&mut g, A, 2);
            assert_eq!(draws(&g, A), 0, "draw as a spell effect");
            assert_eq!(g.players[0].library.len(), 4);
        }
        40747 => {
            g.player_mut(A).unwrap().life = 3;
            step(&mut g, Step::Draw);
            resolve(&mut g, &mut yes());
            assert_eq!(g.players[0].hand.len(), 1);
            assert_eq!(draws(&g, A), 0);
            assert_eq!(g.players[0].life, 0);
            sba(&mut g);
            assert!(g.players[0].has_lost);
        }
        _ => {
            let defs = super::subject(
                &serde_json::json!({"route":"research-development","faces":["Research","Development"]}),
            );
            spell(&mut g, &defs[1], A, vec![]);
            resolve(&mut g, &mut yes());
            assert_eq!(g.battlefield.len(), 4);
            assert_eq!(draws(&g, A), 0);
        }
    }
}
fn double(c: &Case) {
    let mut g = game();
    let end = c.id == 17698;
    let hand = if end { 6 } else { 4 };
    enter(&mut g, &c.def, A);
    seed(&mut g, A, H, hand);
    seed(&mut g, A, L, 10);
    if c.id != 15139 {
        enter(
            &mut g,
            &fixture("thought-reflection", "Thought Reflection"),
            A,
        );
    }
    step(&mut g, if end { Step::End } else { Step::Upkeep });
    assert_eq!(g.stack.len(), 1);
    if c.id == 15139 {
        draw(&mut g, A, 3);
        assert_eq!(g.stack.len(), 1);
    }
    resolve(&mut g, &mut yes());
    assert_eq!(
        draws(&g, A),
        if end {
            4
        } else if c.id == 15139 {
            3
        } else {
            6
        }
    );
}
fn deal(c: &Case) {
    let mut g = three();
    for p in [A, B, C] {
        seed(&mut g, p, L, 5);
    }
    let twice = c.id == 14935;
    let d = if twice {
        fixture("thought-reflection", "Thought Reflection")
    } else {
        fixture("underrealm-lich", "Underrealm Lich")
    };
    enter(&mut g, &d, B);
    spell(&mut g, &c.def, A, vec![]);
    resolve(&mut g, &mut yes());
    assert_eq!(draws(&g, B), if twice { 2 } else { 0 });
    assert_eq!(draws(&g, C), 1);
    assert_eq!(draws(&g, A), if twice { 2 } else { 1 });
}

fn lich(g: &mut GameState) {
    enter(g, &fixture("underrealm-lich", "Underrealm Lich"), A);
}
fn altered(c: &Case) {
    let mut g = game();
    seed(&mut g, A, L, 12);
    if matches!(c.id, 22330 | 59359 | 47699) {
        enter(
            &mut g,
            &fixture("thought-reflection", "Thought Reflection"),
            A,
        );
        let src = ability(&mut g, c, vec![]);
        let host = enter(&mut g, &body(CardType::Creature), A);
        if c.id == 47699 {
            assert!(g.attach_object_to_target(src, AttachmentTarget::Object(host)));
            g.refresh_continuous_state().unwrap();
        }
        resolve(&mut g, &mut yes());
        assert_eq!(draws(&g, A), 2);
        assert_eq!(g.players[0].hand.len(), 2);
        assert_eq!(discards(&g, A), 0);
        assert_eq!(g.current_power(host), Some(2));
        assert_eq!(g.players[0].life, 20);
        return;
    }
    seed(&mut g, A, H, 2);
    if c.id != 2191 {
        lich(&mut g);
    }
    if c.id == 17037 {
        action(&mut g, A, vec![Effect::discard(1)], &mut yes());
    }
    match c.id {
        2190 | 2191 | 17037 => {
            spell(&mut g, &c.def, A, vec![]);
            if c.id == 2191 {
                draw(&mut g, A, 1);
            }
        }
        2622 => {
            enter(&mut g, &c.def, A);
            step(&mut g, Step::Draw);
        }
        _ => {
            ability(&mut g, c, vec![]);
        }
    }
    resolve(&mut g, &mut yes());
    let (drawn, discarded, hand, library, life) = match c.id {
        2190 => (0, 0, 4, 6, 20),
        2191 => (4, 3, 3, 8, 20),
        17037 => (0, 2, 2, 6, 22),
        64382 => (0, 0, 3, 7, 20),
        66651 => (0, 1, 2, 9, 21),
        _ => (0, 1, 2, 9, 20),
    };
    let p = &g.players[0];
    assert_eq!(
        (
            draws(&g, A),
            discards(&g, A),
            p.hand.len(),
            p.library.len(),
            p.life
        ),
        (drawn, discarded, hand, library, life)
    );
}
fn limited(c: &Case) {
    for prior in [false, true] {
        let mut g = game();
        enter(&mut g, &c.def, B);
        seed(&mut g, A, L, 9);
        if prior {
            draw(&mut g, A, 1);
        }
        lich(&mut g);
        draw(&mut g, A, 2);
        assert_eq!(draws(&g, A), usize::from(prior));
        assert_eq!(g.players[0].hand.len(), if prior { 1 } else { 2 });
        assert_eq!(g.players[0].graveyard.len(), if prior { 0 } else { 4 });
    }
}
fn crypt(c: &Case) {
    let mut g = game();
    let src = enter(&mut g, &c.def, A);
    seed(&mut g, A, L, 3);
    match c.id {
        24691 => {
            let v = seed(&mut g, A, G, 2);
            draw(&mut g, A, 2);
            for s in v {
                at(&g, s, H);
            }
            assert!(!g.players[0].has_lost);
        }
        24692 => {
            let s = g.object(src).unwrap().stable_id;
            action(
                &mut g,
                A,
                vec![Effect::destroy(ChooseSpec::SpecificObject(src))],
                &mut yes(),
            );
            at(&g, s, X);
        }
        24693 => {
            let s = seed(&mut g, A, H, 1)[0];
            action(&mut g, A, vec![Effect::discard(1)], &mut yes());
            at(&g, s, X);
            assert!(g.players[0].graveyard.is_empty());
        }
        _ => {
            draw(&mut g, A, 1);
            sba(&mut g);
            assert!(g.players[0].has_lost);
        }
    }
    assert_eq!(draws(&g, A), 0);
}
fn theft(c: &Case) {
    let mut g = game();
    let a = seed(&mut g, A, L, 2);
    let b = seed(&mut g, B, L, 2);
    if c.id < 49000 {
        enter(&mut g, &c.def, A);
        if c.id == 45818 {
            enter(&mut g, &c.def, B);
        }
    } else {
        spell(
            &mut g,
            &c.def,
            A,
            vec![Target::Player(if c.id == 49266 { A } else { B })],
        );
        resolve(&mut g, &mut yes());
        if c.id == 49267 {
            spell(&mut g, &c.def, B, vec![Target::Player(A)]);
            resolve(&mut g, &mut yes());
        }
    }
    if c.id == 45816 {
        let s = seed(&mut g, B, H, 1)[0];
        action(
            &mut g,
            B,
            vec![Effect::draw(1), Effect::discard(1)],
            &mut yes(),
        );
        at(&g, s, G);
        assert_eq!(discards(&g, B), 1);
    } else {
        draw(&mut g, B, 1);
    }
    let normal = !matches!(c.id, 45816 | 49269);
    if normal {
        draw(&mut g, A, 1);
    }
    at(&g, a[1], H);
    at(&g, b[1], if normal { H } else { L });
    assert_eq!((draws(&g, A), draws(&g, B)), (1, usize::from(normal)));
}
fn exhaust(c: &Case) {
    for both in [true, false] {
        let mut g = game();
        seed(&mut g, A, L, 1);
        seed(&mut g, B, L, if both { 1 } else { 22 });
        seed(&mut g, A, H, 3);
        match c.id {
            74988 => spell(&mut g, &c.def, A, vec![]),
            34789 => {
                ability(&mut g, c, vec![Target::Player(A), Target::Player(B)]);
            }
            _ => {
                if c.id == 45172 && both {
                    g.players[1].life = 7;
                }
                ability(&mut g, c, vec![]);
            }
        }
        resolve(&mut g, &mut Pick::default());
        assert_eq!(draws(&g, A), 1);
        assert!(!g.players[0].has_lost);
        sba(&mut g);
        assert!(g.players[0].has_lost);
        assert_eq!(g.players[1].has_lost, both);
    }
}
fn queue(g: &mut GameState) {
    let mut q = TriggerQueue::new();
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    put_triggers_on_stack_with_dm(g, &mut q, &mut First).unwrap();
}
fn short(c: &Case) {
    for n in 0..=1 {
        let mut g = game();
        let us = matches!(c.id, 56884 | 69032);
        let cards = seed(&mut g, if us { A } else { B }, L, n);
        let ts = vec![Target::Player(B)];
        match c.id {
            31545 => {
                seed(&mut g, B, H, 1 - n);
                spell(&mut g, &c.def, A, ts);
                resolve(&mut g, &mut yes());
                assert_eq!(g.players[1].graveyard.len(), 1);
                assert_eq!(discards(&g, B), 1 - n);
            }
            42178 | 42179 | 74879 => {
                ability(&mut g, c, if c.id == 74879 { vec![] } else { ts });
                resolve(&mut g, &mut yes());
                for s in cards {
                    at(&g, s, G);
                }
            }
            56884 => {
                seed(&mut g, A, H, 3);
                ability(&mut g, c, vec![]);
                resolve(&mut g, &mut Pick { all: true, ..yes() });
                for s in cards {
                    at(&g, s, H);
                }
                assert_eq!(g.players[0].library.len(), 3);
                assert_eq!(draws(&g, A), 0);
            }
            59437 | 59439 => {
                seed(&mut g, A, L, 4);
                enter(&mut g, &c.def, A);
                let land = g.create_object_from_definition(&body(CardType::Land), B, H);
                g.move_object_by_effect(land, F).unwrap();
                queue(&mut g);
                resolve(&mut g, &mut yes());
                for s in cards {
                    assert!(!g.is_face_down(at(&g, s, X)));
                }
                assert_eq!(draws(&g, A), 2);
            }
            69032 => {
                enter(&mut g, &c.def, A);
                draw(&mut g, A, 3);
                assert_eq!(g.players[0].hand.len(), n);
                assert_eq!(draws(&g, A), 0);
            }
            71306 | 73341 => {
                spell(&mut g, &c.def, A, ts);
                resolve(&mut g, &mut yes());
                assert_eq!(g.players[1].library.len(), n);
            }
            _ => {
                if n > 0 {
                    continue;
                }
                ability(&mut g, c, ts);
                resolve(&mut g, &mut yes());
            }
        }
        assert_eq!(g.players[1].life, 20);
        assert_eq!(draws(&g, B), 0);
        sba(&mut g);
        assert!(g.players.iter().all(|p| !p.has_lost));
        if c.id == 59437 {
            draw(&mut g, B, 1);
            sba(&mut g);
            assert!(g.players[1].has_lost);
        }
    }
}

fn sequence(c: &Case) {
    let mut g = game();
    let b = vec![Target::Player(B)];
    match c.id {
        607 => {
            let v = seed(&mut g, A, L, 6);
            spell(&mut g, &c.def, A, vec![]);
            resolve(&mut g, &mut yes());
            at(&g, v[0], H);
            assert_eq!(draws(&g, A), 1);
        }
        8156 => {
            for n in 1..=3 {
                let mut g = game();
                seed(&mut g, A, L, n);
                let i = ability(&mut g, c, vec![]);
                let s = g.object(i).unwrap().stable_id;
                resolve(&mut g, &mut yes());
                assert_eq!(draws(&g, A), 1);
                assert_eq!(g.players[0].library[0], at(&g, s, L));
            }
        }
        18682 | 22530 | 25358 | 26965 => {
            seed(&mut g, A, L, 4);
            match c.id {
                22530 => spell(&mut g, &c.def, A, vec![]),
                26965 => spell(&mut g, &c.def, A, b),
                _ => {
                    ability(&mut g, c, vec![]);
                }
            }
            resolve(&mut g, &mut yes());
            assert_eq!(discards(&g, A), 0);
            assert_eq!(g.players[0].hand.len(), if c.id == 25358 { 3 } else { 1 });
        }
        33439 => {
            for land in [true, false] {
                let mut g = game();
                seed(&mut g, A, L, 2);
                let d = if land {
                    CardDefinitionBuilder::new(CardId::new(), "Land")
                        .card_types(vec![CardType::Land])
                        .build()
                } else {
                    body(CardType::Instant)
                };
                let id = g.create_object_from_definition(&d, A, L);
                let s = g.object(id).unwrap().stable_id;
                spell(&mut g, &c.def, A, vec![]);
                resolve(&mut g, &mut yes());
                assert_eq!(draws(&g, A), if land { 0 } else { 3 });
                at(&g, s, if land { L } else { H });
            }
        }
        34791 => {
            let v = seed(&mut g, A, L, 2);
            ability(&mut g, c, vec![Target::Player(A)]);
            resolve(&mut g, &mut yes());
            at(&g, v[1], H);
            at(&g, v[0], G);
        }
        34833 => {
            let v = seed(&mut g, B, L, 3);
            ability(&mut g, c, b);
            resolve(&mut g, &mut yes());
            for s in v {
                at(&g, s, X);
            }
            sba(&mut g);
            assert!(!g.players[1].has_lost);
            draw(&mut g, B, 1);
            sba(&mut g);
            assert!(g.players[1].has_lost);
        }
        48382 => {
            for _ in 0..2 {
                g.create_object_from_definition(&body(CardType::Land), A, L);
            }
            ability(&mut g, c, vec![]);
            resolve(&mut g, &mut yes());
            assert_eq!(draws(&g, A), 2);
            assert_eq!(g.battlefield.len(), 3);
            assert!(g.players[0].hand.is_empty());
        }
        54365 | 54368 => {
            let v = seed(&mut g, A, L, 4);
            enter(&mut g, &c.def, A);
            actual_draw_step(&mut g);
            at(&g, v[0], H);
            draw(&mut g, A, 1);
            at(&g, v[1], H);
            assert_eq!(draws(&g, A), 2);
        }
        73343 => {
            for extra in [false, true] {
                let mut g = game();
                seed(&mut g, A, G, 19);
                seed(&mut g, A, L, 5);
                spell(&mut g, &c.def, A, vec![]);
                if extra {
                    seed(&mut g, A, G, 1);
                }
                resolve(&mut g, &mut yes());
                assert_eq!(draws(&g, A), if extra { 3 } else { 1 });
            }
        }
        75430 => {
            seed(&mut g, A, H, 2);
            seed(&mut g, B, H, 4);
            spell(&mut g, &c.def, A, vec![]);
            resolve(&mut g, &mut yes());
            assert_eq!((draws(&g, A), draws(&g, B)), (2, 4));
        }
        _ => unreachable!(),
    }
}
fn renew(c: &Case) {
    let mut g = game();
    enter(&mut g, &c.def, A);
    let d = body(CardType::Creature);
    if c.id == 20781 {
        let id = g.create_object_from_definition(&d, A, L);
        let s = g.object(id).unwrap().stable_id;
        g.move_object_by_effect(id, H).unwrap();
        let i = g.create_object_from_definition(&d, A, L);
        let other = g.object(i).unwrap().stable_id;
        draw(&mut g, A, 1);
        at(&g, s, H);
        at(&g, other, G);
        assert_eq!(draws(&g, A), 0);
    } else {
        let token = c.id == 20783;
        let id = if token {
            g.create_token_object_from_definition(&d, A, F)
        } else {
            enter(&mut g, &d, A)
        };
        let s = g.object(id).unwrap().stable_id;
        action(
            &mut g,
            A,
            vec![Effect::destroy(ChooseSpec::SpecificObject(id))],
            &mut yes(),
        );
        let mut q = TriggerQueue::new();
        ironsmith::check_and_apply_sbas(&mut g, &mut q).unwrap();
        try_drain_pending_trigger_events(&mut g, &mut q).unwrap();
        put_triggers_on_stack_with_dm(&mut g, &mut q, &mut First).unwrap();
        assert_eq!(g.stack.len(), 1);
        if !token {
            let dead = at(&g, s, G);
            g.move_object_by_effect(dead, X).unwrap();
        }
        resolve(&mut g, &mut yes());
        assert!(g.players[0].hand.is_empty());
        if token {
            assert!(g.find_object_by_stable_id(s).is_none());
        } else {
            at(&g, s, X);
        }
    }
}
fn weird(c: &Case) {
    let mut g = game();
    enter(&mut g, &c.def, A);
    let v = seed(&mut g, A, L, 2);
    action(
        &mut g,
        A,
        vec![Effect::draw(2)],
        &mut Pick {
            pay: vec![true, false],
            ..Default::default()
        },
    );
    at(&g, v[1], G);
    at(&g, v[0], H);
    assert_eq!(g.players[1].life, 18);
    assert_eq!((draws(&g, A), discards(&g, A)), (1, 0));
}
fn random(c: &Case) {
    let mut g = three();
    let (n, d) = if c.id == 9075 { (3, 3) } else { (2, 1) };
    for p in [A, B, C] {
        seed(&mut g, p, H, 2);
        seed(&mut g, p, L, 5);
    }
    let rng = g.random_seed();
    if c.id == 9075 {
        spell(&mut g, &c.def, A, vec![]);
    } else {
        ability(&mut g, c, vec![]);
    }
    resolve(&mut g, &mut yes());
    assert_ne!(rng, g.random_seed());
    let mut order = vec![];
    let mut discarding = false;
    for r in g.turn_store.turn_history.event_records.iter() {
        if r.event.downcast::<CardDiscardedEvent>().is_some() {
            discarding = true;
        }
        if let Some(e) = r.event.downcast::<CardsDrawnEvent>() {
            assert!(!discarding);
            order.extend(vec![e.player; e.cards.len()]);
        }
    }
    assert_eq!(order, [vec![A; n], vec![B; n], vec![C; n]].concat());
    for p in [A, B, C] {
        assert_eq!(discards(&g, p), d);
    }
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "chains" => chains(c),
        "maralen" => maralen(c),
        "double" => double(c),
        "deal" => deal(c),
        "altered" => altered(c),
        "limited" => limited(c),
        "crypt" => crypt(c),
        "theft" => theft(c),
        "exhaust" => exhaust(c),
        "short" => short(c),
        "sequence" => sequence(c),
        "renew" => renew(c),
        "weird" => weird(c),
        "random" => random(c),
        _ => unreachable!(),
    }
}
