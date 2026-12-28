//! Chapter timing and state-based actions. Chapter numbers are selected
//! independently from Oracle text, including combined labels like I, II.
use super::*;
use CounterType::Lore;
use ironsmith::{
    CardType::*,
    ChooseSpec, DecisionMaker, Effect, EffectContext, EffectExecutor, SelectOptionsContext,
    StackEntry, Subtype, Target, TriggerQueue,
    continuous::{EffectTarget, Modification},
    decisions::context::{OrderContext, TargetsContext},
    effects::{ApplyContinuousEffect, MoveToZoneEffect},
    game_loop::{
        add_lore_counters_and_check_chapters, add_saga_lore_counters, check_and_apply_sbas,
        put_triggers_on_stack_with_dm, resolve_stack_entry, resolve_stack_entry_with,
        try_drain_pending_trigger_events,
    },
};

#[derive(Default)]
struct Choose {
    top: Option<ObjectId>,
    ordered: bool,
    read: Option<(usize, usize)>,
}

impl DecisionMaker for Choose {
    fn decide_options(&mut self, g: &GameState, ctx: &SelectOptionsContext) -> Vec<usize> {
        if let Some((n, max)) = self.read.take() {
            assert_eq!(ctx.player, A);
            assert_eq!(ctx.options.len(), max);
            assert!(g.stack.is_empty());
            return vec![ctx.options[n - 1].index];
        }
        ctx.options
            .iter()
            .filter(|o| o.legal)
            .take(1)
            .map(|o| o.index)
            .collect()
    }

    fn decide_order(&mut self, _: &GameState, ctx: &OrderContext) -> Vec<ObjectId> {
        assert_eq!(ctx.player, A);
        assert_eq!(ctx.items.len(), 2);
        let first = ctx
            .item_sources
            .iter()
            .position(|id| *id == self.top)
            .unwrap();
        self.ordered = true;
        vec![ctx.items[first].0, ctx.items[1 - first].0]
    }

    fn decide_targets(&mut self, _: &GameState, ctx: &TargetsContext) -> Vec<Target> {
        ctx.requirements
            .iter()
            .flat_map(|r| r.legal_targets.iter().take(r.min_targets).copied())
            .collect()
    }
}

fn add(g: &mut GameState, id: ObjectId, n: u32) -> TriggerQueue {
    let mut q = TriggerQueue::new();
    add_lore_counters_and_check_chapters(g, id, n, &mut q).unwrap();
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    q
}

fn chapter(q: &TriggerQueue, id: ObjectId, n: u32) {
    let chapters: Vec<_> = q
        .entries
        .iter()
        .filter(|e| e.source == id)
        .filter_map(|e| e.ability.trigger.saga_chapters())
        .collect();
    assert_eq!(chapters.len(), 1, "expected exactly chapter {n}");
    assert!(chapters[0].contains(&n));
}

fn enter(c: &Case, n: u32, last: u32, read: bool) {
    let mut g = game();
    let card = g.create_object_from_definition(&c.def, A, Zone::Hand);
    let stable = g.object(card).unwrap().stable_id;
    let source = creature(&mut g, "Source", 1, 1);
    g.push_to_stack(StackEntry::ability(
        source,
        A,
        vec![Effect::new(MoveToZoneEffect::new(
            ChooseSpec::SpecificObject(card),
            Zone::Battlefield,
            false,
        ))],
    ));
    let mut dm = Choose {
        read: read.then_some((n as usize, last as usize)),
        ..Default::default()
    };
    resolve_stack_entry_with(&mut g, &mut dm)
        .unwrap()
        .expect_complete();
    assert!(dm.read.is_none());
    let saga = g.find_object_by_stable_id(stable).unwrap();
    assert_eq!(g.counter_count(saga, Lore), n);
    let mut q = TriggerQueue::new();
    try_drain_pending_trigger_events(&mut g, &mut q).unwrap();
    chapter(&q, saga, n);
    assert!(g.stack.is_empty());
    if !read {
        let theirs = g.create_object_from_definition(&c.def, B, Zone::Battlefield);
        let mut q = TriggerQueue::new();
        g.turn.turn_number += 1;
        add_saga_lore_counters(&mut g, &mut q).unwrap();
        try_drain_pending_trigger_events(&mut g, &mut q).unwrap();
        assert_eq!(g.counter_count(saga, Lore), 2);
        assert_eq!(g.counter_count(theirs, Lore), 0);
        chapter(&q, saga, 2);
        assert!(g.stack.is_empty());
    }
}

fn progression(c: &Case, action: &str, last: u32) {
    let mut g = game();
    // The chapters are queued without resolving I and II. Supply the
    // creature those chapters would normally make and grow for chapter III.
    if c.name == "The First Iroan Games" {
        creature(&mut g, "Champion", 4, 4);
    }
    let id = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
    for n in 1..=last {
        chapter(&add(&mut g, id, 1), id, n);
        assert_eq!(g.counter_count(id, Lore), n);
    }
    if action == "remove" {
        let (removed, event) = g.remove_counters(id, Lore, 1, None, None).unwrap();
        assert_eq!(removed, 1);
        assert_eq!(g.counter_count(id, Lore), last - 1);
        assert!(
            !ironsmith::check_triggers(&g, &event).iter().any(|e| e
                .ability
                .trigger
                .saga_chapters()
                .is_some())
        );
        chapter(&add(&mut g, id, 1), id, last);
    } else {
        assert!(add(&mut g, id, 1).is_empty());
        let next = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
        let multiple = add(&mut g, next, last);
        assert_eq!(
            multiple
                .entries
                .iter()
                .filter(|e| e.source == next && e.ability.trigger.saga_chapters().is_some())
                .count(),
            last as usize
        );
    }
}

fn blank(c: &Case, last: u32) {
    let mut g = game();
    let saga = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
    let control = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
    let source = creature(&mut g, "Suppressor", 1, 1);
    ApplyContinuousEffect::new(
        EffectTarget::Specific(saga),
        Modification::RemoveAllAbilities,
        ironsmith::Until::EndOfTurn,
    )
    .execute(&mut g, &mut EffectContext::new_default(source, A))
    .unwrap();
    let mut q = TriggerQueue::new();
    add_saga_lore_counters(&mut g, &mut q).unwrap();
    assert_eq!(g.counter_count(saga, Lore), 0);
    assert_eq!(g.counter_count(control, Lore), 1);
    assert!(add(&mut g, saga, last).is_empty());
    check_and_apply_sbas(&mut g, &mut q).unwrap();
    assert!(g.battlefield.contains(&saga));
}

// Give required targets on both sides of the table, including graveyard cards.
fn populate(g: &mut GameState) {
    for p in [A, B] {
        for types in [vec![Creature], vec![Artifact, Creature], vec![Land]] {
            let d = CardDefinitionBuilder::new(CardId::new(), "Target")
                .card_types(types)
                .power_toughness(PowerToughness::fixed(4, 4))
                .mana_cost(ironsmith::ManaCost::from_symbols(vec![
                    ironsmith::ManaSymbol::Generic(4),
                ]))
                .build();
            g.create_object_from_definition(&d, p, Zone::Battlefield);
            g.create_object_from_definition(&d, p, Zone::Graveyard);
        }
    }
}

fn stacked(c: &Case, action: &str, n: u32) {
    let mut g = game();
    populate(&mut g);
    if c.name == "Summon: Primal Garuda" {
        let body = CardDefinitionBuilder::new(CardId::new(), "Aerial Blast target")
            .card_types(vec![Creature])
            .power_toughness(PowerToughness::fixed(4, 4))
            .build();
        let tapped = g.create_object_from_definition(&body, B, Zone::Battlefield);
        g.tap(tapped);
    }
    if c.name == "The Mirari Conjecture" {
        let spell = CardDefinitionBuilder::new(CardId::new(), "Returned instant")
            .card_types(vec![Instant])
            .build();
        g.create_object_from_definition(&spell, A, Zone::Graveyard);
    }
    if c.name == "Niko Defies Destiny" {
        let foretell = subject(&serde_json::json!({
            "route": "behold-the-multiverse", "faces": ["Behold the Multiverse"]
        }));
        g.create_object_from_definition(&foretell[0], A, Zone::Graveyard);
    }
    let mut def = c.def.clone();
    if action == "single" {
        // A single-faced permanent has copied the front's text, not its back face.
        def.card.other_face = None;
        def.card.other_face_name = None;
        def.card.linked_face_layout = Default::default();
    }
    let saga = g.create_object_from_definition(&def, A, Zone::Battlefield);
    let stable = g.object(saga).unwrap().stable_id;
    if n > 1 {
        let _ = add(&mut g, saga, n - 1);
    }
    let mut q = add(&mut g, saga, 1);
    chapter(&q, saga, n);
    if action == "order" {
        let d = CardDefinitionBuilder::new(CardId::new(), "Simultaneous Saga")
            .card_types(vec![Enchantment])
            .subtypes(vec![Subtype::Saga])
            .with_chapter(1, vec![Effect::gain_life(2)])
            .build();
        let witness = g.create_object_from_definition(&d, A, Zone::Battlefield);
        add_lore_counters_and_check_chapters(&mut g, witness, 1, &mut q).unwrap();
        try_drain_pending_trigger_events(&mut g, &mut q).unwrap();
        chapter(&q, witness, 1);
        for (top, bottom) in [(witness, saga), (saga, witness)] {
            let mut trial = g.clone();
            let mut dm = Choose {
                top: Some(top),
                ..Default::default()
            };
            put_triggers_on_stack_with_dm(&mut trial, &mut q.clone(), &mut dm).unwrap();
            assert!(dm.ordered);
            assert_eq!(
                trial
                    .stack
                    .iter()
                    .map(|e| e.chapter_ability_source)
                    .collect::<Vec<_>>(),
                [Some(bottom), Some(top)]
            );
            if top == witness {
                resolve_stack_entry(&mut trial).unwrap();
                assert_eq!(trial.player(A).unwrap().life, 22);
                assert_eq!(trial.stack.len(), 1);
            }
        }
    } else {
        if action == "sacrifice" {
            check_and_apply_sbas(&mut g, &mut q).unwrap();
            assert!(g.battlefield.contains(&saga));
        }
        put_triggers_on_stack_with_dm(&mut g, &mut q, &mut Choose::default()).unwrap();
        assert_eq!(g.stack.len(), 1);
        assert_eq!(g.stack[0].chapter_ability_source, Some(saga));
        let key = g.stack[0].target_id();
        match action {
            "sacrifice" => {
                check_and_apply_sbas(&mut g, &mut q).unwrap();
                assert!(g.battlefield.contains(&saga));
                let responder = creature(&mut g, "Responder", 1, 1);
                g.push_to_stack(StackEntry::ability(
                    responder,
                    A,
                    vec![Effect::counter(ChooseSpec::SpecificObject(key))],
                ));
                resolve_stack_entry(&mut g).unwrap();
                assert!(g.stack.is_empty());
                check_and_apply_sbas(&mut g, &mut q).unwrap();
                assert_eq!(
                    g.object(g.find_object_by_stable_id(stable).unwrap())
                        .unwrap()
                        .zone,
                    Zone::Graveyard
                );
                assert!(g.stack.is_empty());
            }
            "independent" => {
                let before = g.stack[0].targets.clone();
                let _ = add(&mut g, saga, 1);
                g.remove_counters(saga, Lore, 1, None, None).unwrap();
                g.move_object_by_effect(saga, Zone::Graveyard).unwrap();
                assert_eq!(g.stack.len(), 1);
                assert_eq!(g.stack[0].target_id(), key);
                assert_eq!(g.stack[0].targets, before);
                assert!(g.stack[0].ability_effects.is_some());
            }
            "single" => {
                resolve_stack_entry(&mut g).unwrap();
                assert_eq!(
                    g.object(g.find_object_by_stable_id(stable).unwrap())
                        .unwrap()
                        .zone,
                    Zone::Exile
                );
            }
            "stack" => {
                let responder = creature(&mut g, "Responder", 1, 1);
                g.push_to_stack(StackEntry::ability(
                    responder,
                    A,
                    vec![Effect::gain_life(3)],
                ));
                resolve_stack_entry(&mut g).unwrap();
                assert_eq!(g.player(A).unwrap().life, 23);
                assert_eq!(g.stack[0].target_id(), key);
            }
            _ => panic!("unknown Saga scenario"),
        }
    }
}

pub(super) fn run(c: &Case) {
    let (action, n) = c.scenario.split_once(':').unwrap();
    let n: u32 = n.parse().unwrap();
    match action {
        "read" => {
            for i in 1..=n {
                enter(c, i, n, true);
            }
        }
        "entry" => enter(c, 1, n, false),
        "remove" | "cross" => progression(c, action, n),
        "blank" => blank(c, n),
        _ => stacked(c, action, n),
    }
}
