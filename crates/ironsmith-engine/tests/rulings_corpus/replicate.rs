//! Start at a completed spell announcement, including optional-cost receipts.
//! Each copy trigger comes from the compiled card and its actual cast event.
use super::*;
use ironsmith::{
    ChooseSpec, Effect, EffectContext, EffectExecutor, ObjectKind, OptionalCostsPaid, PlayerFilter,
    StackEntry, TriggerQueue, check_triggers,
    decision::SelectFirstDecisionMaker,
    effects::{CopySpellEffect, CreateTokenCopyEffect},
    events::SpellCastEvent,
    game_loop::{
        build_target_assignments, extract_target_requirements_from_program_with_modes,
        put_triggers_on_stack_with_dm, resolve_stack_entry, try_drain_pending_trigger_events,
    },
    special_actions::{RoomDoor, locked_room_doors, room_door_name, unlocked_room_doors},
    triggers::{Trigger, TriggerEvent},
};
use ironsmith_core::OptionalCostKind;

fn kicked() {
    // This reminder is printed on instants too. A spell copy inherits
    // payment, whereas a token copying the resulting permanent does not.
    let d = CardDefinitionBuilder::new(CardId::new(), "Kicker donor")
        .card_types(vec![CardType::Creature])
        .power_toughness(PowerToughness::fixed(2, 2))
        .kicker_mana(ironsmith::ManaCost::from_generic(1))
        .build();
    let mut g = game();
    let spell = g.create_object_from_definition(&d, A, Zone::Stack);
    let mut paid = OptionalCostsPaid::from_costs(&d.optional_costs);
    paid.pay_times(0, 1);
    g.object_mut(spell).unwrap().optional_costs_paid = paid.clone();
    g.push_to_stack(StackEntry::new(spell, A).with_optional_costs_paid(paid));
    let mut ctx = EffectContext::new_default(g.new_object_id(), A);
    CopySpellEffect::single(ChooseSpec::SpecificObject(spell))
        .execute(&mut g, &mut ctx)
        .unwrap();
    assert_eq!(g.stack.len(), 2);
    resolve_stack_entry(&mut g).unwrap();
    resolve_stack_entry(&mut g).unwrap();
    assert_eq!(g.battlefield.len(), 2);
    for donor in g.battlefield.iter().copied().collect::<Vec<_>>() {
        assert!(g.object(donor).unwrap().optional_costs_paid.was_kicked());
        let mut ctx = EffectContext::new_default(g.new_object_id(), A);
        let result = CreateTokenCopyEffect::one(ChooseSpec::SpecificObject(donor))
            .execute(&mut g, &mut ctx)
            .unwrap();
        let ironsmith::effect::OutcomeValue::Objects(ids) = result.value else {
            panic!("token missing")
        };
        assert_eq!(ids.len(), 1);
        let copy = g.object(ids[0]).unwrap();
        assert_eq!(copy.zone, Zone::Battlefield);
        assert_eq!(copy.kind, ObjectKind::Token);
        assert_eq!(copy.name, d.card.name);
        assert!(!copy.optional_costs_paid.was_kicked());
        assert!(g.object(donor).unwrap().optional_costs_paid.was_kicked());
    }
}

fn room(c: &Case) {
    let [left, right] = c.faces.as_slice() else {
        panic!("missing door")
    };
    for (chosen, other) in [(left, right), (right, left)] {
        let mut g = game();
        for d in &c.faces {
            g.register_linked_face_definition(d);
        }
        let spell = g.create_object_from_definition(chosen, A, Zone::Stack);
        g.push_to_stack(StackEntry::new(spell, A));
        let mut ctx = EffectContext::new_default(g.new_object_id(), A);
        CopySpellEffect::single(ChooseSpec::SpecificObject(spell))
            .execute(&mut g, &mut ctx)
            .unwrap();
        assert_eq!(g.stack.len(), 2);
        let copy = g.stack[1].object_id;
        assert_ne!(copy, spell);
        assert_eq!(g.object(copy).unwrap().kind, ObjectKind::SpellCopy);
        for id in [spell, copy] {
            assert_eq!(
                g.current_name(id).as_deref(),
                Some(chosen.card.name.as_str())
            );
            assert!(!g.object(id).unwrap().has_name(&other.card.name));
            assert_eq!(g.current_colors(id), Some(chosen.card.colors()));
        }
        resolve_stack_entry(&mut g).unwrap();
        assert_eq!(g.stack[0].object_id, spell);
        assert_eq!(g.battlefield.len(), 1);
        let token = g.battlefield[0];
        assert_eq!(g.object(token).unwrap().kind, ObjectKind::Token);
        assert_eq!(
            g.current_name(token).as_deref(),
            Some(chosen.card.name.as_str())
        );
        assert_eq!(unlocked_room_doors(&g, token), [RoomDoor::Current]);
        assert_eq!(locked_room_doors(&g, token), [RoomDoor::Linked]);
        assert_eq!(
            room_door_name(&g, token, RoomDoor::Linked).as_deref(),
            Some(other.card.name.as_str())
        );
    }
}

fn record(g: &mut GameState, id: ObjectId, who: PlayerId, zone: Zone) -> TriggerEvent {
    // Directly assembling a completed cast bypasses priority_mana's
    // snapshot of the original spell. Preserve the targets and optional
    // payments so a copy trigger can still read them after a counter.
    let entry = g.stack.last().unwrap().clone();
    assert_eq!(entry.object_id, id);
    assert!(!entry.is_ability);
    g.record_resolving_spell_lki(&entry);
    assert!(g.turn_store.cast_spell_lki.contains_key(&id));
    let event = TriggerEvent::new(
        SpellCastEvent::from_completed_cast(id, who, zone, g),
        Default::default(),
    );
    g.turn_store.turn_history.record_event(&event, None, None);
    event
}

fn counter(g: &mut GameState, victim: ObjectId) {
    let source = g.new_object_id();
    let mut ctx = EffectContext::new_default(source, B);
    ironsmith::effects::execute_effect(
        g,
        &Effect::counter(ChooseSpec::SpecificObject(victim)),
        &mut ctx,
    )
    .unwrap();
    assert!(!g.stack.iter().any(|e| e.target_id() == victim));
}

fn commander(g: &mut GameState, name: &str) -> ObjectId {
    let d = CardDefinitionBuilder::new(CardId::new(), name)
        .card_types(vec![CardType::Creature])
        .supertypes(vec![ironsmith::Supertype::Legendary])
        .power_toughness(PowerToughness::fixed(2, 2))
        .partner()
        .build();
    let id = g.create_object_from_definition(&d, A, Zone::Command);
    g.set_as_commander(id, A);
    id
}

fn trigger(c: &Case, kind: &str, rule: &str, stifle: bool) {
    let mut g = game();
    let witness = CardDefinitionBuilder::new(CardId::new(), "Copy target")
        .card_types(vec![CardType::Artifact, CardType::Creature])
        .power_toughness(PowerToughness::fixed(2, 2))
        .build();
    let instant = CardDefinitionBuilder::new(CardId::new(), "Earlier spell")
        .card_types(vec![CardType::Instant])
        .build();
    let land = CardDefinitionBuilder::new(CardId::new(), "Mountain")
        .card_types(vec![CardType::Land])
        .subtypes(vec![ironsmith::Subtype::Mountain])
        .build();
    g.create_object_from_definition(&witness, B, Zone::Battlefield);
    g.create_object_from_definition(&witness, A, Zone::Battlefield);
    g.create_object_from_definition(&witness, A, Zone::Graveyard);
    g.create_object_from_definition(&land, A, Zone::Battlefield);
    let mut expected = 2;
    let mut late = None;
    if kind == "commander" {
        let first = commander(&mut g, "Commander I");
        let second = commander(&mut g, "Commander II");
        g.record_commander_cast_from_command_zone_by(first, A);
        g.record_commander_cast_from_command_zone_by(second, A);
        if rule == "partners" {
            g.record_commander_cast_from_command_zone_by(second, A);
            expected = 3;
        }
        if rule == "late" {
            late = Some(second);
        }
        if rule == "countered" {
            let id = g.move_object_by_effect(first, Zone::Stack).unwrap();
            g.push_to_stack(StackEntry::new(id, A));
            record(&mut g, id, A, Zone::Command);
            counter(&mut g, id);
        }
    }
    if kind == "gravestorm" {
        let one = g.create_token_object_from_definition(&witness, A, Zone::Battlefield);
        let two = g.create_object_from_definition(&witness, B, Zone::Battlefield);
        let other = g.create_object_from_definition(&witness, B, Zone::Battlefield);
        for id in [one, two] {
            g.move_object_by_effect(id, Zone::Graveyard).unwrap();
        }
        g.move_object_by_effect(other, Zone::Exile).unwrap();
    }
    // One countered spell cast from exile and one opposing spell still on
    // stack. The latter also gives Flusterstorm and Lose Focus a legal target.
    let first = g.create_object_from_definition(&instant, A, Zone::Stack);
    g.push_to_stack(StackEntry::new(first, A));
    record(&mut g, first, A, Zone::Exile);
    counter(&mut g, first);
    let previous = g.create_object_from_definition(&instant, B, Zone::Stack);
    g.push_to_stack(StackEntry::new(previous, B));
    record(&mut g, previous, B, Zone::Hand);
    let observer = CardDefinitionBuilder::new(CardId::new(), "Cast observer")
        .card_types(vec![CardType::Enchantment])
        .with_trigger(
            Trigger::spell_cast(None, PlayerFilter::You),
            vec![Effect::gain_life(1)],
        )
        .build();
    let watch = g.create_object_from_definition(&observer, A, Zone::Battlefield);
    let spell = g.create_object_from_definition(&c.def, A, Zone::Stack);
    let mut entry = StackEntry::new(spell, A);
    if kind == "replicate" {
        let index = c
            .def
            .optional_costs
            .iter()
            .position(|x| x.kind == OptionalCostKind::Replicate)
            .expect("replicate cost");
        let mut paid = OptionalCostsPaid::from_costs(&c.def.optional_costs);
        paid.pay_times(index, 2);
        g.object_mut(spell).unwrap().optional_costs_paid = paid.clone();
        entry = entry.with_optional_costs_paid(paid);
    }
    if let Some(program) = &c.def.spell_effect {
        let req =
            extract_target_requirements_from_program_with_modes(&g, program, A, Some(spell), None);
        for slot in &req {
            assert!(
                slot.legal_targets.len() >= slot.min_targets,
                "missing legal target for {}",
                c.name
            );
            entry
                .targets
                .extend(slot.legal_targets.iter().take(slot.min_targets).copied());
        }
        entry.target_assignments = build_target_assignments(&req, &entry.targets, 0).unwrap();
    }
    g.push_to_stack(entry);
    let cast = record(&mut g, spell, A, Zone::Hand);
    let triggers = check_triggers(&g, &cast);
    assert_eq!(triggers.iter().filter(|e| e.source == watch).count(), 1);
    let mut q = TriggerQueue::new();
    for e in triggers.into_iter().filter(|e| e.source == spell) {
        q.add(e);
    }
    assert_eq!(q.entries.len(), 1, "copy trigger");
    put_triggers_on_stack_with_dm(&mut g, &mut q, &mut SelectFirstDecisionMaker).unwrap();
    assert_eq!(g.stack.len(), 3);
    let trigger = g.stack.last().unwrap().target_id();
    assert_ne!(trigger, spell);
    if stifle {
        counter(&mut g, trigger);
        assert_eq!(g.stack.len(), 2);
        assert_eq!(g.stack[1].object_id, spell);
        assert!(!g.stack[1].is_ability);
        return;
    }
    if rule == "gone" {
        counter(&mut g, spell);
    }
    assert_eq!(g.stack.last().unwrap().target_id(), trigger);
    let before = g.turn_store.turn_history.total_spells_cast_this_turn();
    resolve_stack_entry(&mut g).unwrap();
    if let Some(id) = late {
        g.record_commander_cast_from_command_zone_by(id, A);
    }
    let offset = if rule == "gone" { 1 } else { 2 };
    assert_eq!(g.stack.len(), offset + expected, "copy count");
    assert_eq!(g.stack[0].object_id, previous);
    if offset == 2 {
        assert_eq!(g.stack[1].object_id, spell);
    }
    for e in &g.stack[offset..] {
        let o = g.object(e.object_id).unwrap();
        assert_eq!(o.kind, ObjectKind::SpellCopy);
        assert_eq!(o.name, c.def.card.name);
        assert_eq!(e.controller, A);
    }
    try_drain_pending_trigger_events(&mut g, &mut q).unwrap();
    assert!(
        !q.entries.iter().any(|e| e.source == watch),
        "copy triggered a cast"
    );
    assert_eq!(
        g.turn_store.turn_history.total_spells_cast_this_turn(),
        before
    );
    if rule == "independent" {
        let a = g.stack[2].object_id;
        let b = g.stack[3].object_id;
        counter(&mut g, spell);
        assert_eq!(g.stack.len(), 3);
        counter(&mut g, a);
        assert_eq!(g.stack.len(), 2);
        assert_eq!(g.stack[1].object_id, b);
    }
    if rule == "ooze" {
        for n in 0..3 {
            resolve_stack_entry(&mut g).unwrap();
            let oozes: Vec<_> = g
                .battlefield
                .iter()
                .copied()
                .filter(|&id| g.object(id).unwrap().name == c.def.card.name)
                .collect();
            assert_eq!(oozes.len(), n + 1);
            assert_eq!(
                g.counter_count(oozes[n], CounterType::PlusOnePlusOne),
                n as u32
            );
        }
    }
}

pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "shared:kicked" => kicked(),
        "room" => room(c),
        key => {
            let (kind, rule) = key.split_once(':').unwrap();
            trigger(c, kind, rule, false);
            if rule == "stifle" {
                trigger(c, kind, rule, true);
            }
        }
    }
}
