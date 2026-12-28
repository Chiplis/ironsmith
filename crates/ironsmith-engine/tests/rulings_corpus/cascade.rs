//! Conditional cascade, granted suspend and Omen spell resolution. The
//! shared rows reuse the same consultation and suspend tests as printed cards.
use super::*;
use CounterType::Time;
use ironsmith::{
    CastingMethod, ChooseSpec, DecisionMaker, Effect, EffectContext, LegalAction, ManaCost,
    ManaSymbol, SpecialAction, StackEntry, Step, Target, TriggerQueue, check_triggers,
    compute_legal_actions,
    decision::SelectFirstDecisionMaker as First,
    decisions::context::{BooleanContext, SelectOptionsContext},
    effects::ForEachCounterKindPutOrRemoveEffect,
    events::SpellCastEvent,
    execute_effect,
    game_loop::{
        build_target_assignments, extract_target_requirements_from_program_with_modes,
        put_triggers_on_stack, resolve_stack_entry, resolve_stack_entry_with,
        try_drain_pending_trigger_events,
    },
    static_abilities::StaticAbilityId,
    triggers::{TriggerEvent, generate_step_trigger_events},
};
use std::sync::OnceLock;

fn sample(key: &str) -> &'static [CardDefinition] {
    static CARDS: OnceLock<std::collections::HashMap<&'static str, Vec<CardDefinition>>> =
        OnceLock::new();
    &CARDS.get_or_init(|| {
        [
            ("errant-ephemeron", vec!["Errant Ephemeron"]),
            ("bloodbraid-elf", vec!["Bloodbraid Elf"]),
            ("apex-devastator", vec!["Apex Devastator"]),
            (
                "all-of-history-all-at-once",
                vec!["All of History, All at Once"],
            ),
            (
                "twinmaw-stormbrood-charring-bite",
                vec!["Twinmaw Stormbrood", "Charring Bite"],
            ),
        ]
        .into_iter()
        .map(|(route, names)| {
            (
                route,
                super::subject(&serde_json::json!({"route":route,"faces":names})),
            )
        })
        .collect()
    })[key]
}

fn representative(c: &Case, key: &str, scenario: &str) -> Case {
    let faces = sample(key);
    Case {
        id: c.id,
        name: faces[0].card.name.to_string(),
        comment: c.comment.clone(),
        scenario: scenario.into(),
        subject: Subject {
            def: faces[0].clone(),
            faces: faces.to_vec(),
        },
        accessed: Default::default(),
    }
}
fn aimed(g: &mut GameState, d: &CardDefinition, id: ObjectId, targets: Vec<Target>) -> StackEntry {
    let req = extract_target_requirements_from_program_with_modes(
        g,
        d.spell_effect.as_ref().unwrap(),
        A,
        Some(id),
        None,
    );
    let assignments = build_target_assignments(&req, &targets, 0).unwrap();
    StackEntry::new(id, A)
        .with_targets(targets)
        .with_target_assignments(assignments)
}
fn spell(g: &mut GameState, d: &CardDefinition, targets: Vec<Target>) -> ObjectId {
    let id = g.create_object_from_definition(d, A, Zone::Stack);
    let e = aimed(g, d, id, targets);
    g.push_to_stack(e);
    id
}
fn probe(n: u32) -> CardDefinition {
    CardDefinitionBuilder::new(CardId::new(), "Reference spell")
        .card_types(vec![CardType::Sorcery])
        .mana_cost(ManaCost::from_generic(n))
        .with_spell_effect(vec![Effect::gain_life(1)])
        .build()
}
fn mana(g: &mut GameState, d: &CardDefinition) {
    for p in d.card.mana_cost.as_ref().unwrap().pips() {
        let pool = &mut g.player_mut(A).unwrap().mana_pool;
        match p[0] {
            ManaSymbol::Generic(n) => pool.add(ManaSymbol::Colorless, n as u32),
            ManaSymbol::X => {}
            s => pool.add(s, 1),
        }
    }
}
fn omen(c: &Case, k: &str) {
    let ds = if c.scenario.starts_with("shared:") {
        sample("twinmaw-stormbrood-charring-bite")
    } else {
        &c.faces
    };
    let mut g = game();
    for d in ds {
        g.register_linked_face_definition(d);
    }
    let target = if ds[1].card.name == "Chilling Screech" {
        let s = g.create_object_from_definition(&probe(2), B, Zone::Stack);
        g.push_to_stack(StackEntry::new(s, B));
        s
    } else {
        creature(&mut g, "Small creature", 2, 3)
    };
    let id = g.create_object_from_definition(&ds[0], A, Zone::Hand);
    let stable = g.object(id).unwrap().stable_id;
    if k == "choice" {
        for (i, face) in ds.iter().enumerate() {
            let mut test = g.clone();
            if i == 0 && !test.stack.is_empty() {
                resolve_stack_entry(&mut test).unwrap();
            }
            let offer = |g: &GameState| {
                compute_legal_actions(g,A).unwrap().iter().any(|a|matches!(a,LegalAction::CastSpell{spell_id,casting_method,..}if *spell_id==id && matches!(casting_method.origin_method(),CastingMethod::SplitOtherHalf)==(i==1)))
            };
            assert!(!offer(&test));
            mana(&mut test, face);
            assert!(offer(&test), "face {} payable", face.card.name);
        }
    } else {
        let cast = g.move_object_by_effect(id, Zone::Stack).unwrap();
        g.object_mut(cast).unwrap().apply_definition_face(&ds[1]);
        let entry = aimed(&mut g, &ds[1], cast, vec![Target::Object(target)])
            .with_casting_method(CastingMethod::SplitOtherHalf);
        g.push_to_stack(entry);
        let mut legal = g.clone();
        resolve_stack_entry_with(&mut legal, &mut First)
            .unwrap()
            .expect_complete();
        assert_eq!(
            legal
                .object(legal.find_object_by_stable_id(stable).unwrap())
                .unwrap()
                .zone,
            Zone::Library
        );
        g.move_object_by_effect(target, Zone::Exile).unwrap();
        resolve_stack_entry(&mut g).unwrap();
        assert_eq!(
            g.object(g.find_object_by_stable_id(stable).unwrap())
                .unwrap()
                .zone,
            Zone::Graveyard
        );
        assert!(g.player(A).unwrap().library.is_empty());
        assert!(g.player(A).unwrap().hand.is_empty());
    }
}
fn cascade(c: &Case, k: &str) {
    let mut g = game();
    let src = creature(&mut g, "Response", 1, 1);
    let d = if k == "phoenix" {
        &sample("bloodbraid-elf")[0]
    } else {
        &c.def
    };
    let id = g.create_object_from_definition(d, A, Zone::Stack);
    g.push_to_stack(StackEntry::new(id, A));
    let event = |g: &GameState| {
        TriggerEvent::new(
            SpellCastEvent::from_completed_cast(id, A, Zone::Hand, g),
            Default::default(),
        )
    };
    if k == "phoenix" {
        let phoenix = g.create_object_from_definition(&c.def, A, Zone::Hand);
        assert!(
            check_triggers(&g, &event(&g))
                .iter()
                .all(|t| t.source != phoenix)
        );
        let grave = g.move_object_by_effect(phoenix, Zone::Graveyard).unwrap();
        assert_eq!(
            check_triggers(&g, &event(&g))
                .iter()
                .filter(|t| t.source == grave)
                .count(),
            1
        );
        return;
    }
    if k == "delirium" || k.starts_with("marauder:") {
        for ty in [CardType::Instant, CardType::Sorcery, CardType::Artifact] {
            let d = CardDefinitionBuilder::new(CardId::new(), "Type")
                .card_types(vec![ty])
                .build();
            g.create_object_from_definition(&d, A, Zone::Graveyard);
        }
        assert!(
            check_triggers(&g, &event(&g))
                .iter()
                .all(|t| t.source != id)
        );
        let last = creature(&mut g, "Fourth type", 2, 2);
        g.move_object_by_effect(last, Zone::Graveyard).unwrap();
    }
    let mut q = TriggerQueue::new();
    for t in check_triggers(&g, &event(&g)) {
        if t.source == id {
            q.add(t)
        }
    }
    let count = k
        .strip_prefix("repeat:")
        .map(|s| s.parse::<usize>().unwrap())
        .unwrap_or(1);
    assert_eq!(q.entries.len(), count);
    put_triggers_on_stack(&mut g, &mut q).unwrap();
    if k == "marauder:counter" {
        g.push_to_stack(StackEntry::ability(
            src,
            B,
            vec![Effect::counter(ChooseSpec::SpecificObject(id))],
        ));
        resolve_stack_entry(&mut g).unwrap();
        assert_eq!(g.stack.len(), 1);
    }
    let mv = d.card.mana_cost.as_ref().unwrap().mana_value();
    for i in 0..count {
        let hit = if i == 0 { 1 } else { mv - 1 };
        let desired = g.create_object_from_definition(&probe(hit), A, Zone::Library);
        let key = g.object(desired).unwrap().stable_id;
        g.create_object_from_definition(&probe(mv), A, Zone::Library);
        assert!(g.stack.last().unwrap().is_ability);
        if k == "marauder:decline" {
            struct Refuse(bool);
            impl DecisionMaker for Refuse {
                fn decide_boolean(&mut self, g: &GameState, _: &BooleanContext) -> bool {
                    assert_eq!(g.exile.len(), 2);
                    self.0 = true;
                    false
                }
            }
            let mut no = Refuse(false);
            resolve_stack_entry_with(&mut g, &mut no)
                .unwrap()
                .expect_complete();
            assert!(no.0 && g.exile.is_empty() && g.player(A).unwrap().library.len() == 2);
            assert_eq!(g.stack.len(), 1);
            return;
        }
        resolve_stack_entry_with(&mut g, &mut First)
            .unwrap()
            .expect_complete();
        let top = g.stack.last().unwrap();
        assert!(!top.is_ability);
        assert_eq!(g.object(top.object_id).unwrap().stable_id, key);
        if k != "marauder:counter" {
            assert_eq!(g.stack[0].object_id, id);
        }
        resolve_stack_entry(&mut g).unwrap();
    }
    assert_eq!(g.player(A).unwrap().life, 20 + count as i32);
}
fn stifle(g: &mut GameState) {
    let target = g.stack.last().unwrap().target_id();
    let d = CardDefinitionBuilder::new(CardId::new(), "Counter trigger")
        .card_types(vec![CardType::Instant])
        .with_spell_effect(vec![Effect::counter_activated_or_triggered_ability()])
        .build();
    let id = g.create_object_from_definition(&d, A, Zone::Stack);
    g.push_to_stack(StackEntry::new(id, A).with_targets(vec![Target::Object(target)]));
    resolve_stack_entry(g).unwrap();
    assert!(g.stack.is_empty());
}
fn ticking(g: &mut GameState, id: ObjectId) {
    g.turn.turn_number += 1;
    g.turn.phase = Phase::Beginning;
    g.turn.step = Some(Step::Upkeep);
    let event = generate_step_trigger_events(g).unwrap();
    let mut q = TriggerQueue::new();
    for t in check_triggers(g, &event) {
        if t.source == id
            && t.ability.effects.all_effects().into_iter().any(|e| {
                e.downcast_ref::<ironsmith::effects::RemoveCountersEffect>()
                    .is_some()
            })
        {
            q.add(t);
        }
    }
    assert_eq!(q.entries.len(), 1);
    put_triggers_on_stack(g, &mut q).unwrap();
}
fn suspend(c: &Case, k: &str) {
    let mut g = game();
    let src = creature(&mut g, "Source", 2, 2);
    if k == "command" {
        let id = g.create_object_from_definition(&c.def, A, Zone::Command);
        g.set_as_commander(id, A);
        let hand = g.create_object_from_definition(&c.def, A, Zone::Hand);
        g.player_mut(A).unwrap().mana_pool.blue = 1;
        g.player_mut(A).unwrap().mana_pool.white = 1;
        let can = |card_id| {
            compute_legal_actions(&g, A)
                .unwrap()
                .contains(&LegalAction::SpecialAction(SpecialAction::Suspend {
                    card_id,
                }))
        };
        assert!(!can(id));
        assert!(can(hand));
        return;
    }
    let original = if k.starts_with("epoch:") {
        let id = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
        let key = g.object(id).unwrap().stable_id;
        g.push_to_stack(StackEntry::ability(
            src,
            A,
            vec![Effect::destroy(ChooseSpec::SpecificObject(id))],
        ));
        resolve_stack_entry(&mut g).unwrap();
        let mut q = TriggerQueue::new();
        try_drain_pending_trigger_events(&mut g, &mut q).unwrap();
        put_triggers_on_stack(&mut g, &mut q).unwrap();
        assert!(!g.stack.is_empty(), "death trigger");
        resolve_stack_entry(&mut g).unwrap();
        key
    } else if k.starts_with("curse") {
        let card_id = g.create_object_from_definition(&c.def, A, Zone::Hand);
        let key = g.object(card_id).unwrap().stable_id;
        g.player_mut(A).unwrap().mana_pool.black = 4;
        ironsmith::special_actions::perform(
            SpecialAction::Suspend { card_id },
            &mut g,
            A,
            &mut First,
        )
        .unwrap();
        assert_eq!(g.player(A).unwrap().mana_pool.total(), 0);
        key
    } else if k == "delay" {
        let d = CardDefinitionBuilder::new(CardId::new(), "Hidden creature")
            .card_types(vec![CardType::Creature])
            .mana_cost(ManaCost::from_generic(4))
            .power_toughness(PowerToughness::fixed(3, 4))
            .build();
        let id = g.create_object_from_definition(&d, A, Zone::Stack);
        let key = g.object(id).unwrap().stable_id;
        assert!(g.set_face_down(id));
        g.push_to_stack(StackEntry::new(id, A).with_casting_method(CastingMethod::FaceDown));
        spell(&mut g, &c.def, vec![Target::Object(id)]);
        resolve_stack_entry(&mut g).unwrap();
        key
    } else {
        let id = spell(&mut g, &c.def, vec![Target::Object(src)]);
        let key = g.object(id).unwrap().stable_id;
        if k == "blade-fizzle" {
            g.move_object_by_effect(src, Zone::Exile).unwrap();
        }
        resolve_stack_entry(&mut g).unwrap();
        let new = g.find_object_by_stable_id(key).unwrap();
        if k == "blade-fizzle" {
            assert_eq!(g.object(new).unwrap().zone, Zone::Graveyard);
            assert_eq!(g.counter_count(new, Time), 0);
            return;
        }
        assert_eq!(g.damage_on(src), 2);
        key
    };
    let id = g.find_object_by_stable_id(original).unwrap();
    let n = if k.starts_with("curse") { 2 } else { 3 };
    assert!(g.exile.contains(&id) && !g.is_face_down(id));
    assert_eq!(g.counter_count(id, Time), n);
    if k == "epoch:face_up" {
        assert!(g.physical_card_viewable_by(id, B));
        return;
    }
    if matches!(k, "epoch:stifle_tick" | "curse") {
        ticking(&mut g, id);
        stifle(&mut g);
        assert_eq!(g.counter_count(id, Time), n);
        ticking(&mut g, id);
        resolve_stack_entry(&mut g).unwrap();
        assert_eq!(g.counter_count(id, Time), n - 1);
        return;
    }
    let mut q = TriggerQueue::new();
    if k.starts_with("epoch:") {
        let (_, event) = g.remove_counters(id, Time, n, Some(src), Some(A)).unwrap();
        for t in check_triggers(&g, &event) {
            if t.source == id {
                q.add(t)
            }
        }
    } else {
        for left in (0..n).rev() {
            ticking(&mut g, id);
            resolve_stack_entry(&mut g).unwrap();
            assert_eq!(g.counter_count(id, Time), left);
        }
        try_drain_pending_trigger_events(&mut g, &mut q).unwrap();
    }
    assert_eq!(q.entries.iter().filter(|t| t.source == id).count(), 1);
    put_triggers_on_stack(&mut g, &mut q).unwrap();
    if k == "epoch:external" || k == "curse-cycle" {
        assert!(g.stack.last().unwrap().is_ability);
    } else if k == "epoch:stifle_cast" || k == "epoch:decline" {
        if k == "epoch:stifle_cast" {
            stifle(&mut g);
        } else {
            struct Decline;
            impl DecisionMaker for Decline {}
            resolve_stack_entry_with(&mut g, &mut Decline)
                .unwrap()
                .expect_complete();
        }
        assert!(g.stack.is_empty() && g.exile.contains(&id));
        assert_eq!(g.counter_count(id, Time), 0);
    } else {
        resolve_stack_entry_with(&mut g, &mut First)
            .unwrap()
            .expect_complete();
        assert!(!g.stack.last().unwrap().is_ability);
        let spell = g.find_object_by_stable_id(original).unwrap();
        assert_eq!(g.object(spell).unwrap().zone, Zone::Stack);
        assert!(!g.is_face_down(spell));
        resolve_stack_entry_with(&mut g, &mut First)
            .unwrap()
            .expect_complete();
        let new = g.find_object_by_stable_id(original).unwrap();
        if k == "blade" {
            assert!(g.exile.contains(&new));
            assert_eq!(g.counter_count(new, Time), 3);
        } else {
            assert!(g.battlefield.contains(&new));
            assert!(g.current_has_static_ability_id(new, StaticAbilityId::Haste));
            g.set_current_controller(new, B).unwrap();
            assert!(!g.current_has_static_ability_id(new, StaticAbilityId::Haste));
        }
    }
}

fn travel(c: &Case, k: &str) {
    struct Adjust {
        eligible: [ObjectId; 3],
        calls: usize,
    }
    impl DecisionMaker for Adjust {
        fn decide_options(&mut self, g: &GameState, ctx: &SelectOptionsContext) -> Vec<usize> {
            assert!(ctx.description.starts_with("Choose for time counter"));
            // All three choices precede the simultaneous adjustment.
            for id in self.eligible {
                assert_eq!(g.counter_count(id, Time), 2);
            }
            let answer = self.calls;
            self.calls += 1;
            assert_eq!(ctx.options.len(), 3);
            vec![answer]
        }
    }
    let mut g = game();
    let d = if c.scenario.starts_with("shared:") {
        &sample("all-of-history-all-at-once")[0]
    } else {
        &c.def
    };
    let src = g.create_object_from_definition(d, A, Zone::Stack);
    let time = d
        .spell_effect
        .as_ref()
        .unwrap()
        .flattened_default_effects()
        .iter()
        .find(|e| {
            e.downcast_ref::<ForEachCounterKindPutOrRemoveEffect>()
                .is_some_and(|e| e.fixed_counter_type == Some(Time))
        })
        .unwrap();
    let suspended = &sample("errant-ephemeron")[0];
    let a = creature(&mut g, "Traveler", 2, 2);
    let b = g.create_object_from_definition(suspended, A, Zone::Exile);
    let other = g.create_object_from_definition(suspended, B, Zone::Exile);
    let theirs = g.create_object_from_definition(suspended, B, Zone::Battlefield);
    let plain = g.create_object_from_definition(&probe(2), A, Zone::Exile);
    let saga = CardDefinitionBuilder::new(CardId::new(), "Saga")
        .card_types(vec![CardType::Enchantment])
        .subtypes(vec![ironsmith::Subtype::Saga])
        .build();
    let s = g.create_object_from_definition(&saga, A, Zone::Battlefield);
    g.add_counters(s, CounterType::Lore, 1);
    let third = if k == "lore" {
        creature(&mut g, "Second traveler", 1, 2)
    } else {
        s
    };
    for id in [a, b, third, other, theirs, plain] {
        g.add_counters(id, Time, 2);
    }
    let mut dm = Adjust {
        eligible: [a, b, third],
        calls: 0,
    };
    execute_effect(&mut g, time, &mut EffectContext::new(src, A, &mut dm)).unwrap();
    assert_eq!(dm.calls, 3);
    let mut counts = [a, b, third].map(|id| g.counter_count(id, Time));
    counts.sort();
    assert_eq!(counts, [1, 2, 3]);
    for id in [other, theirs, plain] {
        assert_eq!(g.counter_count(id, Time), 2);
    }
    assert_eq!(g.counter_count(s, CounterType::Lore), 1);
    if k == "lore" {
        assert_eq!(g.counter_count(s, Time), 0);
    }
}
fn daring(c: &Case) {
    for n in 0..=2 {
        let mut g = game();
        let a = creature(&mut g, "Removed", 2, 2);
        let b = creature(&mut g, "Remaining", 3, 3);
        let test = creature(&mut g, "Attacker", 1, 1);
        let hit = g.create_object_from_definition(&probe(4), A, Zone::Library);
        let key = g.object(hit).unwrap().stable_id;
        spell(
            &mut g,
            &c.def,
            [a, b][..n].iter().copied().map(Target::Object).collect(),
        );
        g.move_object_by_effect(a, Zone::Exile).unwrap();
        resolve_stack_entry_with(&mut g, &mut First)
            .unwrap()
            .expect_complete();
        let hit = g.find_object_by_stable_id(key).unwrap();
        assert_eq!(
            g.object(hit).unwrap().zone,
            if n == 1 { Zone::Library } else { Zone::Stack }
        );
        assert_eq!(
            ironsmith::can_block(g.object(test).unwrap(), g.object(b).unwrap(), &g),
            n != 2
        );
    }
}
pub(super) fn run(c: &Case) {
    let key = c.scenario.strip_prefix("shared:").unwrap_or(&c.scenario);
    if let Some(k) = key.strip_prefix("suspend:") {
        let route = if k == "timing" { "sorcery" } else { k };
        super::suspend::run(&representative(c, "errant-ephemeron", route));
    } else if c.scenario.starts_with("shared:") && key.contains(':') {
        let source = if key == "multi:cascade" {
            "apex-devastator"
        } else {
            "bloodbraid-elf"
        };
        let mut sample_case = representative(c, source, key);
        if key.ends_with(":4") {
            sample_case.subject.def = c.def.clone();
        }
        super::exilecast::run(&sample_case);
    } else {
        match key {
            "choice" | "fizzle" => omen(c, key),
            "travel" | "lore" => travel(c, key),
            "daring" => daring(c),
            "denial" => {
                let mut g = game();
                let id = g.create_object_from_definition(&c.def, A, Zone::Hand);
                mana(&mut g, &c.def);
                let available = |g: &GameState| {
                    compute_legal_actions(g, A)
                        .unwrap()
                        .iter()
                        .any(|a| matches!(a,LegalAction::CastSpell{spell_id,..}if *spell_id==id))
                };
                assert!(!available(&g));
                let target = g.create_object_from_definition(&probe(1), B, Zone::Stack);
                g.push_to_stack(StackEntry::new(target, B));
                assert!(available(&g));
            }
            "delirium" | "phoenix" | "repeat:2" | "repeat:4" | "marauder:order"
            | "marauder:counter" | "marauder:decline" => cascade(c, key),
            _ => suspend(c, key),
        }
    }
}
