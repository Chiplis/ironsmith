//! Fixed seeds make choice coverage reproducible. Exercise specific distinct
//! outcomes and eligibility, without asserting that any one permutation is due.
use super::*;
use ironsmith::{
    AbilityKind, DecisionMaker, ManaCost, StackEntry, Step, Target, TriggerEvent, TriggerQueue,
    decision::SelectFirstDecisionMaker as First,
    decisions::context::{
        BooleanContext, OrderContext, SelectObjectsContext, SelectOptionsContext, TargetsContext,
    },
    events::{DamageEvent, DamageTarget, EventCause, SpellCastEvent},
    game_loop::{
        build_target_assignments, extract_target_requirements_from_program_with_modes,
        generate_and_queue_step_triggers, put_triggers_on_stack_with_dm, resolve_stack_entry_with,
        try_drain_pending_trigger_events,
    },
    ids::StableId,
};
const C: PlayerId = PlayerId(2);
const G: Zone = Zone::Graveyard;
const L: Zone = Zone::Library;
const F: Zone = Zone::Battlefield;
const H: Zone = Zone::Hand;
const X: Zone = Zone::Exile;
#[derive(Default)]
struct Pick {
    yes: bool,
    chosen: Vec<(PlayerId, StableId)>,
    orders: Vec<Vec<ObjectId>>,
}
impl DecisionMaker for Pick {
    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        self.yes && c.can_accept
    }
    fn decide_objects(&mut self, g: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
        let selected = c
            .candidates
            .iter()
            .filter(|o| o.legal)
            .map(|o| o.id)
            .take(
                c.min
                    .max(usize::from(self.yes))
                    .min(c.max.unwrap_or(usize::MAX)),
            )
            .collect::<Vec<_>>();
        for &x in &selected {
            self.chosen.push((c.player, id(g, x)));
        }
        selected
    }
    fn decide_options(&mut self, g: &GameState, c: &SelectOptionsContext) -> Vec<usize> {
        if !self.yes && c.min == 0 {
            return vec![];
        }
        First.decide_options(g, c)
    }
    fn decide_order(&mut self, _: &GameState, c: &OrderContext) -> Vec<ObjectId> {
        let ids = c.items.iter().rev().map(|v| v.0).collect::<Vec<_>>();
        self.orders.push(ids.clone());
        ids
    }
    fn decide_targets(&mut self, g: &GameState, c: &TargetsContext) -> Vec<Target> {
        First.decide_targets(g, c)
    }
}
fn real(route: &str, name: &str) -> CardDefinition {
    super::subject(&serde_json::json!({"route":route,"faces":[name]})).remove(0)
}
fn base(t: CardType) -> CardDefinitionBuilder {
    CardDefinitionBuilder::new(CardId::new(), "Sample")
        .card_types(vec![t])
        .power_toughness(PowerToughness::fixed(2, 2))
}
fn id(g: &GameState, x: ObjectId) -> StableId {
    g.object(x).unwrap().stable_id
}
fn put(g: &mut GameState, d: &CardDefinition, p: PlayerId, z: Zone) -> StableId {
    let x = g.create_object_from_definition(d, p, z);
    id(g, x)
}
fn at(g: &GameState, s: StableId, z: Zone) -> ObjectId {
    let x = g.find_object_by_stable_id(s).unwrap();
    assert_eq!(g.object(x).unwrap().zone, z);
    x
}
fn seed(g: &mut GameState, p: PlayerId, n: usize) {
    for _ in 0..n {
        put(g, &base(CardType::Land).build(), p, L);
    }
}
fn resolve(g: &mut GameState, dm: &mut Pick) {
    resolve_stack_entry_with(g, dm).unwrap().expect_complete();
    g.refresh_continuous_state().unwrap();
}
fn three() -> GameState {
    let mut g = GameState::new(vec!["A".into(), "B".into(), "C".into()], 20);
    g.turn.active_player = A;
    g.turn.priority_player = Some(A);
    g.turn.turn_number = 3;
    g
}
fn step(g: &mut GameState, end: bool) {
    g.turn.phase = if end { Phase::Ending } else { Phase::Beginning };
    g.turn.step = Some(if end { Step::End } else { Step::Upkeep });
    let mut q = TriggerQueue::new();
    generate_and_queue_step_triggers(g, &mut q);
    put_triggers_on_stack_with_dm(g, &mut q, &mut First).unwrap();
}
fn push(g: &mut GameState, c: &Case, targets: Vec<Target>) -> ObjectId {
    let ability = matches!(c.id, 9704 | 10965 | 15740 | 55049 | 65377 | 65378 | 75861);
    let src = g.create_object_from_definition(&c.def, A, if ability { F } else { Zone::Stack });
    let mut entry = if ability {
        let mut list = c
            .def
            .abilities
            .iter()
            .enumerate()
            .filter_map(|(i, a)| match &a.kind {
                AbilityKind::Activated(a) => Some((i, a.effects.clone())),
                AbilityKind::Triggered(a) => Some((i, a.effects.clone())),
                _ => None,
            });
        let (i, p) = if matches!(c.id, 15740) {
            list.next_back()
        } else {
            list.next()
        }
        .unwrap();
        StackEntry::ability(src, A, p).with_ability_index(i)
    } else {
        StackEntry::new(src, A)
    };
    let prog = entry
        .ability_effects
        .as_ref()
        .or(c.def.spell_effect.as_ref())
        .unwrap();
    let req = extract_target_requirements_from_program_with_modes(g, prog, A, Some(src), None);
    if targets.is_empty() {
        assert!(req.is_empty(), "no targets");
    }
    entry.target_assignments = build_target_assignments(&req, &targets, 0).unwrap();
    entry.targets = targets;
    if matches!(c.id, 52477..=52479) {
        let n = 5;
        g.object_mut(src).unwrap().x_value = Some(n);
        entry.x_value = Some(n);
    }
    g.push_to_stack(entry);

    src
}
fn times(c: &Case) {
    let mut g = three();
    let count = if c.id == 68691 { 2 } else { 1 };
    let sources = (0..count)
        .map(|_| g.create_object_from_definition(&c.def, A, F))
        .collect::<Vec<_>>();
    let mut deck = |p: PlayerId, costs: &[u32]| {
        for &mv in costs.iter().rev() {
            let d = if mv == 0 {
                base(CardType::Land)
            } else {
                base(CardType::Creature).mana_cost(ManaCost::from_generic(mv))
            };
            put(&mut g, &d.build(), p, L);
        }
    };
    let (winner, exiled) = match c.id {
        68688 => {
            deck(A, &[4, 5, 1]);
            deck(B, &[4, 5, 2]);
            deck(C, &[2, 10, 10]);
            (B, 7)
        }
        68689 => {
            deck(B, &[0]);
            (B, 1)
        }
        68691 => {
            deck(A, &[5, 1]);
            deck(B, &[2, 4]);
            deck(C, &[3, 2]);
            (B, 6)
        }
        _ => {
            deck(A, &[0]);
            deck(B, &[0]);
            deck(C, &[1]);
            (C, 3)
        }
    };
    step(&mut g, false);
    assert_eq!(g.stack.len(), count);
    for _ in 0..count {
        resolve(&mut g, &mut Pick::default());
    }
    assert_eq!(g.exile.len(), exiled);
    if c.id == 68688 {
        assert_eq!(g.player(C).unwrap().library.len(), 2);
    }
    assert_eq!(g.turn_store.extra_turns.len(), count);
    for x in sources {
        g.move_object_by_effect(x, X).unwrap();
    }
    g.next_turn();
    assert_eq!(g.turn.active_player, winner);
    if count == 2 {
        g.next_turn();
        assert_eq!(g.turn.active_player, A);
    }
    g.next_turn();
    assert_eq!(g.turn.active_player, B);
}
fn fire(c: &Case) {
    let mut seen = vec![];
    let sorcery = real("divination", "Divination");
    for variant in 1..=14 {
        let mut g = game();
        g.set_random_seed(variant);
        let mut options = vec![];
        for p in [A, B] {
            let d = if c.id == 75236 && p == B {
                base(CardType::Creature).build()
            } else {
                sorcery.clone()
            };
            for _ in 0..2 {
                options.push((p, put(&mut g, &d, p, G)));
            }
        }
        g.create_object_from_definition(&c.def, A, F);
        let rng = g.random_seed();
        step(&mut g, false);
        assert_eq!(g.stack.len(), 1);
        assert!(g.stack[0].targets.is_empty());
        assert_eq!(g.random_seed(), rng);
        assert!(g.exile.is_empty());
        let mut dm = Pick {
            yes: c.id != 75241,
            ..Default::default()
        };
        resolve(&mut g, &mut dm);
        assert_ne!(g.random_seed(), rng);
        if c.id == 75236 && g.exile.is_empty() {
            assert!(g.stack.is_empty());
            seen.push(B);
        } else {
            let exiled = options
                .iter()
                .copied()
                .filter(|&(_, s)| g.exile.contains(&g.find_object_by_stable_id(s).unwrap()))
                .collect::<Vec<_>>();
            assert_eq!(exiled.len(), 1);
            let (owner, s) = exiled[0];
            seen.push(owner);
            assert!(
                dm.chosen.contains(&(owner, s)),
                "chosen player must select the card"
            );
            if c.id == 75241 {
                assert!(g.stack.is_empty());
                ironsmith::apply_state_based_actions(&mut g).unwrap();
                assert_eq!(g.exile.len(), 1);
                at(&g, s, X);
            } else {
                let spell = g.stack.last().expect("cast copy during upkeep");
                assert_eq!(spell.controller, A);
                assert_ne!(spell.object_id, at(&g, s, X));
                assert!(g.turn_store.turn_history.event_records.iter().any(|r| {
                    r.event.downcast::<SpellCastEvent>().is_some_and(|e| {
                        e.caster == A && e.spell == spell.object_id && e.from_zone == X
                    })
                }));
            }
        }
        if seen.contains(&A) && seen.contains(&B) {
            return;
        }
    }
    panic!("expected both players to participate across fixed seeds");
}
fn returns(c: &Case) {
    let mut g = game();
    let opponent = matches!(c.id, 65377 | 65378);
    let p = if opponent { B } else { A };
    let creature = matches!(c.id, 65377 | 65378 | 75861);
    let d = base(if creature {
        CardType::Creature
    } else {
        CardType::Instant
    })
    .build();
    if c.id == 75861 {
        let dead = g.create_object_from_definition(&d, B, F);
        g.move_object_by_effect(dead, G).unwrap();
    }
    let old = g.create_object_from_definition(&d, p, G);
    let initial = g.random_seed();
    let src = push(
        &mut g,
        c,
        if opponent {
            vec![Target::Player(B)]
        } else {
            vec![]
        },
    );
    assert_eq!(g.random_seed(), initial);
    g.move_object_by_effect(old, X).unwrap();
    let reap = matches!(c.id, 52477..=52479);
    let n = if reap {
        3
    } else if c.id == 40460 {
        2
    } else {
        1
    };
    let mut options = vec![];
    for _ in 0..n {
        let late = g.create_object_from_definition(&d, p, H);
        let y = g.move_object_by_effect(late, G).unwrap();
        options.push(id(&g, y));
    }
    if !(reap || matches!(c.id, 40460 | 15740)) {
        put(&mut g, &base(CardType::Land).build(), p, G);
    }
    let key = if reap { Some(id(&g, src)) } else { None };
    resolve(&mut g, &mut Pick::default());

    if opponent {
        let card = at(&g, options[0], F);
        assert_eq!(g.current_controller(card), Some(A));
    } else {
        assert_eq!(g.player(A).unwrap().hand.len(), n);
        {
            for s in options {
                at(&g, s, H);
            }
        }
    }
    if let Some(s) = key {
        at(&g, s, X);
    }
}
fn duplicate(c: &Case) {
    let mut outcomes = vec![];
    let cremate = real("cremate", "Cremate");
    for seed in 1..=16 {
        let mut g = game();
        g.set_random_seed(seed);
        let d = base(CardType::Instant).build();
        let mut cards = (0..4)
            .map(|_| g.create_object_from_definition(&d, A, G))
            .collect::<Vec<_>>();
        let marked = cards[1];
        let mark = id(&g, marked);
        let source = g.create_object_from_definition(&cremate, B, Zone::Stack);
        g.push_to_stack(StackEntry::new(source, B).with_targets(vec![Target::Object(marked)]));
        put(&mut g, &base(CardType::Land).build(), B, L);
        let before = g.random_seed();
        push(&mut g, c, vec![]);
        let mut dm = Pick::default();
        resolve(&mut g, &mut dm);
        assert_ne!(g.random_seed(), before);
        assert_eq!(g.player(A).unwrap().hand.len(), 1);
        let retained = g.player(A).unwrap().graveyard.contains(&marked);
        cards.retain(|&x| g.player(A).unwrap().graveyard.contains(&x));
        assert_eq!(cards.len(), 3);
        let after = g
            .player(A)
            .unwrap()
            .graveyard
            .iter()
            .copied()
            .filter(|x| cards.contains(x))
            .collect::<Vec<_>>();
        if c.id >= 64335 {
            assert_eq!(after, cards);
        } else if c.id == 24957 || c.id == 24955 {
            assert!(dm.orders.iter().any(|v| v.len() == 3), "offer reorder");
            assert_ne!(after, cards);
        }
        resolve(&mut g, &mut dm);
        at(&g, mark, if retained { X } else { H });
        assert_eq!(g.player(B).unwrap().hand.len(), usize::from(retained));
        outcomes.push(retained);
        if outcomes.contains(&true) && outcomes.contains(&false) {
            return;
        }
    }
    panic!("marked and unmarked duplicates must both be eligible")
}
// A land with a mana ability makes a priority window during resolution observable.
struct NoPriority;
impl DecisionMaker for NoPriority {
    fn decide_priority(
        &mut self,
        _: &GameState,
        _: &ironsmith::decisions::context::PriorityContext,
    ) -> ironsmith::LegalAction {
        panic!("priority during destruction")
    }
}
fn aim(c: &Case) {
    if c.id == 29830 {
        let mut g = game();
        g.create_object_from_definition(&c.def, A, F);
        let forest = real("forest", "Forest");
        let lands: [ObjectId; 2] = std::array::from_fn(|_| {
            let land = g.create_object_from_definition(&forest, B, F);
            g.add_counters(land, CounterType::Aim, 1).unwrap();
            land
        });
        step(&mut g, true);
        assert_eq!(g.stack.len(), 1);
        assert!(g.stack[0].targets.is_empty());
        resolve_stack_entry_with(&mut g, &mut NoPriority)
            .unwrap()
            .expect_complete();
        assert_eq!(
            lands.iter().filter(|l| g.battlefield.contains(l)).count(),
            1
        );
        assert_eq!(g.player(B).unwrap().graveyard.len(), 1);
        assert_eq!(g.player(B).unwrap().mana_pool.green, 0);
        return;
    }
    for seed in 1..=8 {
        let mut g = game();
        g.set_random_seed(seed);
        g.create_object_from_definition(&c.def, A, F);
        for _ in 0..3 {
            let x = g.create_object_from_definition(
                &base(CardType::Artifact).indestructible().build(),
                B,
                F,
            );
            g.add_counters(x, CounterType::Aim, 1);
        }
        let x = g.create_object_from_definition(&base(CardType::Artifact).build(), B, F);
        g.add_counters(x, CounterType::Aim, 1);
        g.refresh_continuous_state().unwrap();
        step(&mut g, true);
        assert_eq!(g.stack.len(), 1);
        assert!(g.stack[0].targets.is_empty());
        resolve(&mut g, &mut Pick::default());
        assert!(!g.battlefield.contains(&x));
        assert_eq!(g.battlefield.len(), 4);
    }
}
fn target(c: &Case) {
    let mut pool = vec![];
    for seed in 1..=20 {
        let mut g = three();
        g.set_random_seed(seed);
        let initial = g.random_seed();
        let legal = if c.id == 75617 {
            g.create_object_from_definition(&c.def, A, F);
            step(&mut g, true);
            vec![Target::Player(B), Target::Player(C)]
        } else {
            let a = g.create_object_from_definition(&base(CardType::Creature).build(), B, F);
            let b = g.create_object_from_definition(&base(CardType::Creature).build(), C, F);
            g.create_object_from_definition(&base(CardType::Creature).hexproof().build(), B, F);
            let hand = g.create_object_from_definition(&c.def, A, H);
            g.move_object_by_effect(hand, F).unwrap();
            let mut q = TriggerQueue::new();
            try_drain_pending_trigger_events(&mut g, &mut q).unwrap();
            put_triggers_on_stack_with_dm(&mut g, &mut q, &mut First).unwrap();
            vec![Target::Object(a), Target::Object(b)]
        };
        let ts = &g.stack.last().unwrap().targets;
        assert_eq!(ts.len(), 1);
        assert_ne!(g.random_seed(), initial);
        pool.push(
            legal
                .iter()
                .position(|t| t == &ts[0])
                .expect("legal target at announcement"),
        );
        if pool.contains(&0) && pool.contains(&1) {
            return;
        }
    }
    panic!("both opposing players' targets must be eligible")
}
fn scramble(c: &Case) {
    let mut same = false;
    let mut change = false;
    for seed in 1..=8 {
        let mut g = game();
        g.set_random_seed(seed);
        let land = g.create_object_from_definition(&base(CardType::Land).build(), A, F);
        g.tap(land);
        let mut cards = vec![];
        for p in [A, B] {
            for _ in 0..2 {
                let i = g.create_object_from_definition(&base(CardType::Artifact).build(), p, F);
                cards.push((p, i));
                g.tap(i);
            }
        }
        push(&mut g, c, vec![]);
        resolve(&mut g, &mut Pick::default());
        assert!(g.is_tapped(land));
        assert_eq!(g.current_controller(land), Some(A));
        for (p, i) in cards {
            assert!(!g.is_tapped(i));
            let new = g.current_controller(i).unwrap();
            same |= p == new;
            change |= p != new;
        }
    }
    assert!(same && change)
}
fn discard(c: &Case) {
    let mut g = game();
    let mut dm = Pick {
        yes: true,
        ..Default::default()
    };
    if c.id == 52616 {
        let d = base(CardType::Artifact).build();
        let item = put(&mut g, &d, A, H);
        push(&mut g, c, vec![]);
        resolve(&mut g, &mut dm);
        at(&g, item, G);
        assert_eq!(g.player(B).unwrap().life, 18);
        return;
    }
    if c.id == 18363 {
        let lich = real("underrealm-lich", "Underrealm Lich");
        g.create_object_from_definition(&lich, A, F);
        g.refresh_continuous_state().unwrap();
    }
    let n = match c.id {
        55049 => 3,
        18361 => 5,
        18363 => 21,
        _ => 7,
    };
    seed(&mut g, A, n);
    let old = if c.id == 18361 {
        Some(put(&mut g, &base(CardType::Instant).build(), A, H))
    } else {
        None
    };
    let initial = g.random_seed();
    let src = push(&mut g, c, vec![]);
    if let Some(s) = old {
        at(&g, s, H);
    }
    resolve(&mut g, &mut dm);
    assert_ne!(g.random_seed(), initial);
    let p = g.player(A).unwrap();
    assert_eq!(
        p.hand.len(),
        match c.id {
            55049 => 1,
            18361 => 2,
            _ => 4,
        }
    );
    assert!(p.library.is_empty());
    assert_eq!(
        g.turn_store.turn_history.cards_drawn_by_player(A) as usize,
        if c.id == 18363 { 0 } else { n }
    );
    if c.id == 55049 {
        assert_eq!(g.counter_count(src, CounterType::PlusOnePlusOne), 2);
    }
    if let Some(s) = old {
        at(&g, s, G);
        assert!(!p.has_lost);
        ironsmith::check_and_apply_sbas(&mut g, &mut TriggerQueue::new()).unwrap();
        assert!(g.player(A).unwrap().has_lost);
    }
}
fn hit(c: &Case) {
    for empty in [false, true] {
        let mut g = game();
        let src = g.create_object_from_definition(&c.def, A, F);
        seed(&mut g, A, 1);
        seed(&mut g, B, 1);
        let item = if empty {
            None
        } else {
            Some(put(&mut g, &base(CardType::Instant).build(), B, H))
        };
        let e = TriggerEvent::new_with_provenance(
            DamageEvent::with_cause(
                src,
                DamageTarget::Player(B),
                2,
                true,
                EventCause::combat_damage(src),
            ),
            Default::default(),
        );
        let mut q = TriggerQueue::new();
        q.entries.extend(ironsmith::check_triggers(&g, &e));
        put_triggers_on_stack_with_dm(&mut g, &mut q, &mut First).unwrap();
        resolve(&mut g, &mut Pick::default());
        if let Some(s) = item {
            at(&g, s, G);
        }
        assert_eq!(
            g.player(A).unwrap().hand.len(),
            usize::from(empty && c.id == 71765)
        );
        assert_eq!(
            g.player(B).unwrap().hand.len(),
            usize::from(!empty && c.id == 59722)
        );
    }
}
fn exile(c: &Case) {
    let mut g = game();
    let wand = c.id == 10965;
    let (p, z) = if wand { (B, L) } else { (A, G) };
    let mut cards = vec![];
    for t in [
        CardType::Creature,
        CardType::Land,
        CardType::Land,
        CardType::Creature,
    ] {
        cards.push(put(&mut g, &base(t).build(), p, z));
    }
    push(
        &mut g,
        c,
        if wand {
            vec![Target::Player(B)]
        } else {
            vec![]
        },
    );
    let start = g.random_seed();
    resolve(
        &mut g,
        &mut Pick {
            yes: true,
            ..Default::default()
        },
    );
    assert_ne!(g.random_seed(), start);
    assert!(g.stack.is_empty());
    assert_eq!(g.exile.len(), if wand { 0 } else { 3 });
    if wand {
        for s in cards {
            at(&g, s, L);
        }
    } else {
        assert_eq!(g.player(A).unwrap().graveyard.len(), 1);
    }
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "times" => times(c),
        "fire" => fire(c),
        "return" => returns(c),
        "duplicate" => duplicate(c),
        "aim" => aim(c),
        "target" => target(c),
        "scramble" => scramble(c),
        "discard" => discard(c),
        "hit" => hit(c),
        "exile" => exile(c),
        _ => unreachable!(),
    }
}
