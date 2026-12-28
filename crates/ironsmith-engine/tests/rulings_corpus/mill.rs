//! Order decisions apply only to simultaneous arrivals, never older cards.
//! Library tests use exact sizes and observable card identities.
use super::*;
use ironsmith::{
    ChooseSpec, ColorSet, DecisionMaker, Effect, ObjectFilter, StackEntry, Step, Subtype, Target,
    TriggerQueue,
    decision::SelectFirstDecisionMaker as First,
    decisions::context::{BooleanContext, OrderContext, PartitionContext, SelectObjectsContext},
    game_loop::{
        check_and_apply_sbas, generate_and_queue_step_triggers, put_triggers_on_stack_with_dm,
        resolve_stack_entry_with, try_drain_pending_trigger_events,
    },
    object::AttachmentTarget,
};
fn fixture(route: &str, name: &str) -> CardDefinition {
    super::subject(&serde_json::json!({"route":route,"faces":[name]})).remove(0)
}
fn filler(t: CardType) -> CardDefinition {
    CardDefinitionBuilder::new(CardId::new(), "Sample")
        .card_types(vec![t])
        .power_toughness(PowerToughness::fixed(3, 5))
        .build()
}
fn seed(g: &mut GameState, p: PlayerId, z: Zone, t: CardType, n: usize) {
    for _ in 0..n {
        g.create_object_from_definition(&filler(t), p, z);
    }
}
fn resolve(g: &mut GameState, dm: &mut impl DecisionMaker) {
    resolve_stack_entry_with(g, dm).unwrap().expect_complete();
}
fn action(g: &mut GameState, e: Effect, dm: &mut impl DecisionMaker) {
    let src = g.new_object_id();
    g.push_to_stack(StackEntry::ability(src, A, vec![e]));
    resolve(g, dm);
}
fn play(g: &mut GameState, d: &CardDefinition, targets: Vec<Target>, dm: &mut impl DecisionMaker) {
    let src = g.create_object_from_definition(d, A, Zone::Stack);
    g.push_to_stack(StackEntry::new(src, A).with_targets(targets));
    resolve(g, dm);
}
fn gather(g: &mut GameState) -> TriggerQueue {
    let mut q = TriggerQueue::new();
    check_and_apply_sbas(g, &mut q).unwrap();
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    q
}
fn stack(g: &mut GameState, mut q: TriggerQueue) {
    put_triggers_on_stack_with_dm(g, &mut q, &mut First).unwrap();
}
fn trigger(g: &mut GameState) {
    let q = gather(g);
    assert_eq!(q.entries.len(), 1);
    stack(g, q);
}
fn rad(c: &Case) {
    for hits in [false, true] {
        let mut g = game();
        let watch = g.create_object_from_definition(
            &fixture("the-wise-mothman", "The Wise Mothman"),
            A,
            Zone::Battlefield,
        );
        let source = g.create_object_from_definition(&c.def, A, Zone::Hand);
        g.add_player_counters_with_source(A, CounterType::Rad, 4, Some(source), Some(A))
            .unwrap();
        if hits {
            g.create_object_from_definition(&c.def, A, Zone::Library);
            seed(&mut g, A, Zone::Library, CardType::Instant, 3);
        } else {
            seed(&mut g, A, Zone::Library, CardType::Land, 4);
        }
        let mut q = TriggerQueue::new();
        generate_and_queue_step_triggers(&mut g, &mut q);
        assert_eq!(q.entries.len(), 1);
        stack(&mut g, q);
        resolve(&mut g, &mut First);
        let q = gather(&mut g);
        assert_eq!(
            q.entries.iter().filter(|x| x.source == watch).count(),
            usize::from(hits)
        );
        let p = g.player(A).unwrap();
        assert_eq!(p.graveyard.len(), 4);
        assert_eq!(
            p.life,
            if !hits {
                20
            } else if c.def.card.is_land() {
                17
            } else {
                16
            }
        );
    }
}

#[derive(Default)]
struct Order {
    reverse: bool,
    choices: Vec<(PlayerId, Vec<ObjectId>)>,
}
impl DecisionMaker for Order {
    fn decide_order(&mut self, _: &GameState, c: &OrderContext) -> Vec<ObjectId> {
        let mut list: Vec<_> = c.items.iter().map(|p| p.0).collect();
        if self.reverse {
            list.reverse();
        }
        self.choices.push((c.player, list.clone()));
        list
    }
}
fn gy(g: &GameState, p: PlayerId) -> Vec<ObjectId> {
    g.player(p).unwrap().graveyard.iter().copied().collect()
}
fn order(c: &Case, key: &str) {
    for reverse in [true, false] {
        let mut g = game();
        let mut dm = Order {
            reverse,
            ..Default::default()
        };
        let old = g.create_object_from_definition(&filler(CardType::Land), A, Zone::Graveyard);
        if key == "aura" {
            let id = creature(&mut g, "Host", 3, 4);
            let aura = g.create_object_from_definition(
                &fixture("pacifism", "Pacifism"),
                A,
                Zone::Battlefield,
            );
            assert!(g.attach_object_to_target(aura, AttachmentTarget::Object(id)));
            if reverse {
                action(
                    &mut g,
                    Effect::destroy_all(ObjectFilter::permanent()),
                    &mut dm,
                );
                assert_eq!(dm.choices.len(), 1);
                assert_eq!(gy(&g, A)[1..], dm.choices[0].1);
            } else {
                action(
                    &mut g,
                    Effect::destroy(ChooseSpec::SpecificObject(id)),
                    &mut dm,
                );
                let _ = gather(&mut g);
                let cards = gy(&g, A);
                assert_eq!(g.object(cards[1]).unwrap().name, "Host");
                assert_eq!(g.object(cards[2]).unwrap().name, "Pacifism");
                assert!(dm.choices.is_empty());
            }
        } else if key == "wrath" {
            for p in [A, B] {
                seed(&mut g, p, Zone::Battlefield, CardType::Creature, 2);
            }
            play(
                &mut g,
                &fixture("wrath-of-god", "Wrath of God"),
                vec![],
                &mut dm,
            );
            assert_eq!(dm.choices.len(), 2);
            for p in [A, B] {
                let order = &dm.choices.iter().find(|x| x.0 == p).unwrap().1;
                assert_eq!(order.len(), 2);
                let start = usize::from(p == A);
                assert_eq!(&gy(&g, p)[start..start + 2], order);
            }
            assert_eq!(
                g.object(*gy(&g, A).last().unwrap()).unwrap().name,
                "Wrath of God"
            );
        } else if key == "top" {
            let id = g.create_object_from_definition(&c.def, A, Zone::Hand);
            let first = g.move_object_by_effect(id, Zone::Graveyard).unwrap();
            assert_eq!(gy(&g, A), vec![old, first]);
            let x = g.create_object_from_definition(&filler(CardType::Instant), A, Zone::Hand);
            let last = g.move_object_by_effect(x, Zone::Graveyard).unwrap();
            assert_eq!(gy(&g, A), vec![old, first, last]);
        } else {
            let named = g.create_object_from_definition(
                &c.def,
                A,
                if key == "batch" {
                    Zone::Library
                } else {
                    Zone::Graveyard
                },
            );
            let before = gy(&g, A);
            seed(&mut g, A, Zone::Library, CardType::Sorcery, 2);
            action(&mut g, Effect::mill(3), &mut dm);
            let cards = gy(&g, A);
            assert_eq!(&cards[..before.len()], before.as_slice());
            assert_eq!(dm.choices.len(), 1);
            assert_eq!(dm.choices[0].0, A);
            assert_eq!(cards[before.len()..], dm.choices[0].1);
            if key == "preserve" {
                assert!(!dm.choices[0].1.contains(&named));
            } else {
                assert!(
                    cards
                        .iter()
                        .any(|x| g.object(*x).unwrap().name == c.def.card.name)
                );
            }
        }
        assert_eq!(gy(&g, A)[0], old);
    }
}
fn small(c: &Case, key: &str) {
    let max = match c.id {
        24684 | 3535 => 3,
        15340 | 69030 | 71226 => 2,
        _ => 1,
    };
    for n in 0..=max {
        let mut g = game();
        seed(&mut g, A, Zone::Library, CardType::Instant, n);
        let mut targets = vec![];
        if c.id == 51775 {
            targets.push(Target::Player(B));
        }
        if key == "draw" {
            g.create_object_from_definition(&c.def, A, Zone::Battlefield);
            action(&mut g, Effect::draw(1), &mut First);
        } else {
            play(&mut g, &c.def, targets, &mut First);
            if matches!(key, "mill" | "etb-hand") {
                trigger(&mut g);
                resolve(&mut g, &mut First);
            }
        }
        let p = g.player(A).unwrap();
        assert!(!p.attempted_draw_from_empty_library);
        assert_eq!(
            p.hand.len(),
            if key == "mill" {
                0
            } else if c.id == 15340 {
                n
            } else {
                n.min(1)
            }
        );
        assert_eq!(
            p.library.len(),
            if c.id == 69030 {
                n.saturating_sub(1)
            } else {
                0
            }
        );
        assert_eq!(
            p.graveyard.len(),
            usize::from(key == "hand") + n - p.hand.len() - p.library.len()
        );
    }
}
fn opt(c: &Case) {
    let needed = if matches!(c.id, 18756 | 38047 | 63715) {
        3
    } else {
        2
    };
    for n in 0..=needed {
        let mut g = game();
        if c.id == 38047 {
            seed(&mut g, A, Zone::Battlefield, CardType::Land, needed);
        }
        seed(&mut g, A, Zone::Library, CardType::Instant, n);
        let mut targets = vec![];
        if c.id == 60724 {
            let id = creature(&mut g, "Host", 3, 5);
            targets.push(Target::Object(id));
        }
        let spell = c
            .def
            .card
            .card_types
            .iter()
            .any(|t| matches!(t, CardType::Instant | CardType::Sorcery));
        play(&mut g, &c.def, targets, &mut First);
        if !spell {
            trigger(&mut g);
            resolve(&mut g, &mut First);
        }
        let p = g.player(A).unwrap();
        assert_eq!(
            p.library.len(),
            if n == needed { 0 } else { n },
            "initial library size {n}"
        );
        assert_eq!(
            p.graveyard.len(),
            usize::from(spell) + if n == needed { n } else { 0 }
        );
    }
}
#[derive(Default)]
struct Observe {
    sizes: Vec<usize>,
    gone: Option<ObjectId>,
    discarded: bool,
}
impl DecisionMaker for Observe {
    fn decide_partition(&mut self, g: &GameState, c: &PartitionContext) -> Vec<ObjectId> {
        if let Some(x) = self.gone {
            assert!(!g.battlefield.contains(&x));
            assert!(!g.stack.iter().any(|e| e.object_id == x));
        }
        if self.discarded {
            assert_eq!(g.player(B).unwrap().graveyard.len(), 1);
        }
        self.sizes.push(c.cards.len());
        c.cards.iter().map(|p| p.0).collect()
    }
    fn decide_objects(&mut self, g: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
        First.decide_objects(g, c)
    }
    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        c.can_accept
    }
}
fn dream(c: &Case) {
    for n in 0..4 {
        let mut g = game();
        seed(&mut g, A, Zone::Library, CardType::Instant, n);
        let victim =
            g.create_object_from_definition(&filler(CardType::Creature), B, Zone::Battlefield);
        play(&mut g, &c.def, vec![], &mut First);
        trigger(&mut g);
        assert!(g.stack.last().unwrap().targets.is_empty());
        resolve(&mut g, &mut Observe::default());
        assert_eq!(gy(&g, A).len(), n);
        assert!(g.battlefield.contains(&victim));
        trigger(&mut g);
        assert_eq!(
            g.stack.last().unwrap().targets,
            vec![Target::Object(victim)]
        );
        resolve(&mut g, &mut First);
        assert_eq!(g.player(B).unwrap().hand.len(), 1);
    }
}
fn surveil(c: &Case, key: &str) {
    let mut g = game();
    let mut dm = Observe::default();
    match key {
        "catcher" => {
            let id = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
            for n in 0..3 {
                seed(&mut g, A, Zone::Library, CardType::Instant, n);
                action(&mut g, Effect::surveil(3), &mut dm);
                assert!(g.player(A).unwrap().library.is_empty());
                let q = gather(&mut g);
                assert_eq!(q.entries.iter().filter(|e| e.source == id).count(), 1);
            }
        }
        "reanimate" => {
            let d = if c.id == 11062 { &c.def } else { &c.faces[1] };
            let old = c.id == 11062;
            let target = g.create_object_from_definition(
                &filler(CardType::Creature),
                A,
                if old { Zone::Graveyard } else { Zone::Library },
            );
            let stable = g.object(target).unwrap().stable_id;
            seed(
                &mut g,
                A,
                Zone::Library,
                CardType::Land,
                if old { 3 } else { 2 },
            );
            play(&mut g, d, vec![], &mut dm);
            assert_eq!(dm.sizes, vec![3]);
            assert!(
                g.battlefield
                    .contains(&g.find_object_by_stable_id(stable).unwrap())
            );
            assert!(g.stack.is_empty());
        }
        "sequence" => {
            let mut targets = vec![];
            let n = match c.id {
                62470 => 2,
                67946 | 67948 => {
                    targets.push(Target::Player(B));
                    if c.id == 67948 {
                        seed(&mut g, B, Zone::Hand, CardType::Instant, 1);
                        dm.discarded = true;
                    }
                    1
                }
                59394 => {
                    let other = g.create_object_from_definition(
                        &filler(CardType::Creature),
                        B,
                        Zone::Stack,
                    );
                    g.push_to_stack(StackEntry::new(other, B));
                    targets.push(Target::Object(other));
                    dm.gone = Some(other);
                    1
                }
                _ => {
                    let other = if c.id == 15822 {
                        fixture("blood-artist", "Blood Artist")
                    } else {
                        filler(CardType::Creature)
                    };
                    let id = g.create_object_from_definition(&other, B, Zone::Battlefield);
                    dm.gone = Some(id);
                    targets.push(Target::Object(id));
                    if matches!(c.id, 15822 | 21032 | 49083) {
                        2
                    } else {
                        1
                    }
                }
            };
            seed(&mut g, A, Zone::Library, CardType::Land, n);
            let top = g.player(A).unwrap().library.last().copied().unwrap();
            seed(&mut g, A, Zone::Library, CardType::Instant, 1);
            play(&mut g, &c.def, targets, &mut dm);
            assert_eq!(dm.sizes, vec![n]);
            assert_eq!(gy(&g, A).len(), n + 1);
            if c.id == 62470 {
                let hand = g.player(A).unwrap().hand.last().copied().unwrap();
                assert!(g.object(hand).unwrap().card_types.contains(&CardType::Land));
                assert!(!g.player(A).unwrap().library.contains(&top));
            }
            if c.id == 15822 {
                assert_eq!(gather(&mut g).entries.len(), 1);
            }
        }
        _ => panic!(),
    }
}
fn seven(c: &Case) {
    let mut g = game();
    let id = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
    let victim = if c.id == 45938 || c.id == 17593 {
        let mut d = filler(CardType::Creature);
        d.card.color_indicator = Some(ColorSet::WHITE);
        d.card.subtypes.push(Subtype::Squirrel);
        g.create_object_from_definition(&d, A, Zone::Battlefield)
    } else {
        id
    };
    seed(&mut g, A, Zone::Graveyard, CardType::Land, 6);
    let base = g.current_toughness(victim).unwrap();
    let seventh = g.create_object_from_definition(&filler(CardType::Instant), A, Zone::Graveyard);
    assert!(g.current_toughness(victim).unwrap() > base);
    g.mark_damage(victim, base as u32);
    let _ = gather(&mut g);
    assert!(g.battlefield.contains(&victim));
    g.move_object_by_effect(seventh, Zone::Exile).unwrap();
    assert_eq!(g.current_toughness(victim), Some(base));
    let _ = gather(&mut g);
    assert!(!g.battlefield.contains(&victim));
}
fn eight(c: &Case) {
    let mut g = GameState::new(vec!["A".into(), "B".into(), "C".into()], 20);
    let id = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
    let power = g.current_power(id).unwrap();
    for p in [B, PlayerId(2)] {
        seed(&mut g, p, Zone::Graveyard, CardType::Land, 7);
    }
    assert_eq!(g.current_power(id), Some(power));
    let extra = match c.id {
        6547 => 3,
        60532 => 1,
        67806 => 2,
        _ => panic!(),
    };
    for p in [PlayerId(2), B] {
        for n in [1, 6] {
            seed(&mut g, p, Zone::Graveyard, CardType::Land, n);
            assert_eq!(g.current_power(id), Some(power + extra));
        }
    }
}
fn delirium(c: &Case) {
    for stage in 0..3 {
        let mut g = game();
        let id = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
        let enemy =
            g.create_object_from_definition(&filler(CardType::Creature), B, Zone::Battlefield);
        seed(&mut g, B, Zone::Library, CardType::Land, 5);
        for t in [
            CardType::Creature,
            CardType::Land,
            CardType::Artifact,
            CardType::Land,
        ] {
            seed(&mut g, A, Zone::Graveyard, t, 1);
        }
        let fourth = (stage > 0).then(|| {
            g.create_object_from_definition(&filler(CardType::Instant), A, Zone::Graveyard)
        });
        g.turn.active_player = if c.id == 60963 { A } else { B };
        g.turn.phase = Phase::Beginning;
        g.turn.step = Some(Step::Upkeep);
        let mut q = TriggerQueue::new();
        generate_and_queue_step_triggers(&mut g, &mut q);
        assert_eq!(q.entries.len(), usize::from(stage > 0));
        if let Some(card) = fourth {
            stack(&mut g, q);
            g.move_object_by_effect(card, Zone::Exile).unwrap();
            if stage == 2 {
                seed(&mut g, A, Zone::Graveyard, CardType::Sorcery, 1);
            }
            resolve(&mut g, &mut First);
        }
        let applies = stage == 2;
        let p = g.player(B).unwrap();
        match c.id {
            26692 => assert_eq!(p.life, if applies { 19 } else { 20 }),
            40682 => assert_eq!(p.library.len(), if applies { 2 } else { 5 }),
            46280 => assert_eq!(
                g.counter_count(id, CounterType::PlusOnePlusOne),
                u32::from(applies)
            ),
            60963 => assert_eq!(
                g.counter_count(id, CounterType::PlusOnePlusOne),
                3 * u32::from(applies)
            ),
            69046 => assert_eq!(g.current_power(enemy), Some(if applies { 2 } else { 3 })),
            69129 => assert_eq!(g.is_tapped(enemy), applies),
            _ => panic!(),
        }
    }
}
fn mastery(c: &Case) {
    for enabled in [false, true] {
        let mut g = game();
        seed(&mut g, A, Zone::Library, CardType::Land, 2);
        seed(&mut g, A, Zone::Graveyard, CardType::Instant, 1);
        let victim = g.create_object_from_definition(
            &filler(CardType::Creature),
            B,
            if c.id == 44739 {
                Zone::Graveyard
            } else {
                Zone::Battlefield
            },
        );
        let stable = g.object(victim).unwrap().stable_id;
        let id = g.create_object_from_definition(&c.def, A, Zone::Stack);
        let mut entry = StackEntry::new(id, A);
        if c.id != 15375 {
            entry.targets.push(Target::Object(victim));
        }
        if c.id == 52189 {
            entry.x_value = Some(3);
        }
        g.push_to_stack(entry);
        if enabled {
            seed(&mut g, A, Zone::Graveyard, CardType::Sorcery, 1);
        }
        resolve(&mut g, &mut First);
        let a = g.player(A).unwrap();
        match c.id {
            15375 => assert_eq!(a.mana_pool.black, if enabled { 3 } else { 0 }),
            23589 => assert_eq!(g.damage_on(victim), if enabled { 3 } else { 2 }),
            44739 => {
                let new = g.find_object_by_stable_id(stable).unwrap();
                assert!(g.battlefield.contains(&new));
                assert_eq!(
                    g.counter_count(new, CounterType::PlusOnePlusOne),
                    if enabled { 2 } else { 0 }
                );
            }
            52189 => {
                assert_eq!(g.damage_on(victim), 3);
                assert_eq!(g.player(B).unwrap().life, if enabled { 17 } else { 20 });
            }
            71400 => {
                assert!(!g.battlefield.contains(&victim));
                assert_eq!(a.life, if enabled { 22 } else { 20 });
            }
            _ => panic!(),
        }
    }
}
fn extra(c: &Case) {
    for n in 0..=1 {
        let mut g = game();
        if c.id == 42221 {
            seed(&mut g, B, Zone::Hand, CardType::Instant, n);
            seed(&mut g, B, Zone::Library, CardType::Land, 1);
            play(&mut g, &c.def, vec![Target::Player(B)], &mut First);
            let b = g.player(B).unwrap();
            assert!(b.hand.is_empty() && b.library.is_empty());
            assert_eq!(b.graveyard.len(), n + 1);
            assert_eq!((b.life, g.player(A).unwrap().life), (19, 21));
        } else {
            seed(&mut g, A, Zone::Graveyard, CardType::Creature, n + 1);
            seed(&mut g, A, Zone::Library, CardType::Land, 2);
            play(&mut g, &c.def, vec![], &mut First);
            assert!(g.player(A).unwrap().library.is_empty());
            assert_eq!(g.player(A).unwrap().hand.len(), n + 1);
            assert_eq!(gy(&g, A).len(), 3);
        }
    }
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "rad" => rad(c),
        "shared:aura" => order(c, "aura"),
        "shared:wrath" => order(c, "wrath"),
        key @ ("top" | "batch" | "preserve") => order(c, key),
        key @ ("hand" | "etb-hand" | "draw" | "mill") => small(c, key),
        "optional" => opt(c),
        "dream" => dream(c),
        key @ ("sequence" | "reanimate" | "catcher") => surveil(c, key),
        "threshold" => seven(c),
        "eight" => eight(c),
        "upkeep" => delirium(c),
        "mastery" => mastery(c),
        "old" | "drain" => extra(c),
        _ => panic!(),
    }
}
