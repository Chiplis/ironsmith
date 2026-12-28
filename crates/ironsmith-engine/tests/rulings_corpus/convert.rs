//! Converted spells, physical faces, transform triggers and meld.
use super::*;
use ironsmith::{
    Ability, CastingMethod, ChooseSpec, DecisionMaker, Effect, EffectContext, EffectExecutor,
    LegalAction, ManaSymbol, ObjectFilter, PriorityLoopState, PriorityResponse, StackEntry,
    StaticAbility, Subtype, Target, TriggerEvent, TriggerQueue, TurnRunner, TurnRunnerState,
    UnifiedObjectSnapshot,
    decision::{GameProgress, SelectFirstDecisionMaker as First},
    decisions::context::{OrderContext, SelectObjectsContext},
    effects::{ConvertEffect, CreateTokenCopyEffect, MeldEffect, MoveToZoneEffect},
    events::SpellCastEvent,
    game_loop::{
        apply_decision_context_with_dm as answer, apply_priority_response_with_dm as respond,
        resolve_stack_entry_with, try_drain_pending_trigger_events,
    },
    grant::Grantable,
    object::{AttachmentTarget, ObjectKind},
    triggers::Trigger,
};
fn named(route: &str, name: &str) -> CardDefinition {
    super::subject(&json!({"route":route,"faces":[name]})).remove(0)
}
fn face(g: &GameState, id: ObjectId, d: &CardDefinition) {
    assert_eq!(g.current_name(id).as_deref(), Some(d.card.name.as_str()));
}
fn resolve(g: &mut GameState) {
    resolve_stack_entry_with(g, &mut First)
        .unwrap()
        .expect_complete();
}
fn run_effect(g: &mut GameState, id: ObjectId, e: Effect) {
    g.push_to_stack(StackEntry::ability(id, A, vec![e]));
    resolve(g);
}
fn converted(g: &mut GameState, c: &Case, key: &str, kind: &str, cost: &str) {
    let index = c
        .def
        .alternative_casts
        .iter()
        .position(|m| m.casts_transformed())
        .expect("printed transformed cast");
    let d = &c.faces[1];
    let zone = if kind == "disturb" {
        Zone::Graveyard
    } else {
        Zone::Hand
    };
    if key == "front" {
        assert!(!d.alternative_casts.iter().any(|m| m.casts_transformed()));
    }
    for z in [zone, Zone::Exile]
        .into_iter()
        .take(if key == "grant" { 2 } else { 1 })
    {
        let mut test = g.clone();
        let g = &mut test;
        let id = g.create_object_from_definition(&c.def, A, z);
        let stable = g.object(id).unwrap().stable_id;
        let offered = |g: &GameState| {
            ironsmith::compute_legal_actions(g,A).unwrap().into_iter().find(|a|{
            let LegalAction::CastSpell{spell_id,casting_method,..}=a else{return false};
            *spell_id==id&&matches!(casting_method.origin_method(),CastingMethod::Alternative(i)|CastingMethod::PlayFrom{use_alternative:Some(i),..} if *i==index)
        })
        };
        for pip in cost.chars() {
            use ManaSymbol::*;
            let (symbol, n) = match pip {
                'U' => (Blue, 1),
                'W' => (White, 1),
                'B' => (Black, 1),
                'G' => (Green, 1),
                'R' => (Red, 1),
                x => (Colorless, x.to_digit(10).unwrap()),
            };
            g.player_mut(A).unwrap().mana_pool.add(symbol, n);
        }
        if z == Zone::Exile {
            assert!(offered(g).is_none());
            let src = creature(g, "Permission source", 1, 1);
            g.effect_store
                .grant_registry
                .grant_to_filter_until_end_of_turn(
                    ObjectFilter::default(),
                    z,
                    A,
                    Grantable::play_from(),
                    src,
                    g.turn.turn_number,
                );
        }
        if key == "cost" {
            assert!(offered(g).is_some());
            g.create_object_from_definition(
                &named("sphere-of-resistance", "Sphere of Resistance"),
                B,
                Zone::Battlefield,
            );
            assert!(offered(g).is_none(), "additional cost must apply");
            g.player_mut(A)
                .unwrap()
                .mana_pool
                .add(ManaSymbol::Colorless, 1);
            let mut free = game();
            for f in &c.faces {
                free.register_linked_face_definition(f);
            }
            free.create_object_from_definition(&c.def, A, Zone::Hand);
            let src = creature(&mut free, "Free cast", 1, 1);
            ironsmith::execute_effect(
                &mut free,
                &Effect::may_cast_matching_spell_without_paying_mana_cost(
                    ironsmith::PlayerFilter::You,
                    ObjectFilter::nonland(),
                    Zone::Hand,
                ),
                &mut EffectContext::new_default(src, A).with_decision_maker(&mut First),
            )
            .unwrap();
            face(&free, free.stack.last().unwrap().object_id, &c.def);
        }
        let a = offered(g).expect("alternative cast should be offered");
        let mut state = PriorityLoopState::new(g.players_in_game());
        let mut q = TriggerQueue::new();
        let mut p = respond(
            g,
            &mut q,
            &mut state,
            &PriorityResponse::PriorityAction(a),
            &mut First,
        )
        .unwrap();
        for _ in 0..28 {
            if state.pending_cast.is_none() && state.pending_method_selection.is_none() {
                break;
            }
            let GameProgress::NeedsDecisionCtx(ctx) = p else {
                panic!("cast interrupted")
            };
            p = answer(g, &mut q, &mut state, &ctx, &mut First).unwrap();
        }
        assert!(state.pending_cast.is_none() && state.pending_method_selection.is_none());
        assert_eq!(g.players[0].mana_pool.total(), 0);
        let spell = g.find_object_by_stable_id(stable).unwrap();
        assert_eq!(g.stack.last().unwrap().object_id, spell);
        face(g, spell, d);
        assert_eq!(
            g.current_card_types(spell).unwrap().as_slice(),
            d.card.card_types.as_slice()
        );
        assert_eq!(g.current_colors(spell), Some(d.card.colors()));
        assert_eq!(
            g.current_subtypes(spell).unwrap().as_slice(),
            d.card.subtypes.as_slice()
        );
        if key == "copy" {
            run_effect(
                g,
                spell,
                Effect::copy_spell(ChooseSpec::SpecificObject(spell)),
            );
            assert_eq!(g.stack.len(), 2);
            let copy = g.stack.last().unwrap().object_id;
            assert_ne!(copy, spell);
            face(g, copy, d);
            resolve(g);
            let token = *g
                .battlefield
                .iter()
                .find(|&&id| g.object(id).unwrap().kind == ObjectKind::Token)
                .unwrap();
            face(g, token, d);
            // CR 707.8a changed in 2023. A token copying a transforming spell
            // enters with the copied face up and can still turn over.
            assert!(g.transform_permanent(token).unwrap());
            face(g, token, &c.def);
        } else if key == "enter" {
            resolve(g);
            let now = g.find_object_by_stable_id(stable).unwrap();
            assert!(g.battlefield.contains(&now));
            face(g, now, d);
        }
    }
}
fn attach(g: &mut GameState, id: ObjectId) -> [ObjectId; 2] {
    let aura = CardDefinitionBuilder::new(CardId::new(), "Aura")
        .card_types(vec![CardType::Enchantment])
        .subtypes(vec![Subtype::Aura])
        .enchants(ObjectFilter::default())
        .build();
    let gear = CardDefinitionBuilder::new(CardId::new(), "Equipment")
        .card_types(vec![CardType::Artifact])
        .subtypes(vec![Subtype::Equipment])
        .build();
    [aura, gear].map(|d| {
        let x = g.create_object_from_definition(&d, A, Zone::Battlefield);
        assert!(g.attach_object_to_target(x, AttachmentTarget::Object(id)));
        x
    })
}
fn change(g: &mut GameState, c: &Case, key: &str) {
    let id = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
    let d = &c.faces[1];
    let watcher = CardDefinitionBuilder::new(CardId::new(), "Watch")
        .card_types(vec![CardType::Enchantment])
        .with_ability(Ability::triggered(
            Trigger::permanent_transforms(ObjectFilter::default()),
            vec![Effect::gain_life(1)],
        ))
        .build();
    let src = g.create_object_from_definition(&watcher, A, Zone::Battlefield);
    let mut attached = vec![];
    if key == "persist" {
        attached.extend(attach(g, id));
        g.add_counters(id, CounterType::Charge, 2).unwrap();
        run_effect(
            g,
            src,
            Effect::grant_abilities_all(
                ObjectFilter::creature(),
                vec![StaticAbility::deathtouch()],
                ironsmith::Until::EndOfTurn,
            ),
        );
        assert!(g.object_has_ability(id, &StaticAbility::deathtouch()));
        g.push_to_stack(
            StackEntry::ability(src, A, vec![Effect::tap(ChooseSpec::target_permanent())])
                .with_targets(vec![Target::Object(id)]),
        );
    }
    if key == "trigger" {
        let mut control = g.clone();
        run_effect(&mut control, id, Effect::transform(ChooseSpec::Source));
        let mut q = TriggerQueue::new();
        try_drain_pending_trigger_events(&mut control, &mut q).unwrap();
        assert_eq!(
            q.entries.iter().filter(|e| e.source == src).count(),
            1,
            "ordinary transform"
        );
    }
    run_effect(g, id, Effect::new(ConvertEffect::source()));
    face(g, id, d);
    match key {
        "trigger" => {
            let mut q = TriggerQueue::new();
            try_drain_pending_trigger_events(g, &mut q).unwrap();
            assert_eq!(q.entries.iter().filter(|e| e.source == src).count(), 1);
        }
        "persist" => {
            for x in attached {
                assert_eq!(
                    g.object(x).unwrap().attached_to,
                    Some(AttachmentTarget::Object(id))
                );
            }
            assert_eq!(g.counter_count(id, CounterType::Charge), 2);
            assert!(g.object_has_ability(id, &StaticAbility::deathtouch()));
            assert!(!g.is_tapped(id));
            resolve(g);
            assert!(g.is_tapped(id));
        }
        "modular" => assert_eq!(g.counter_count(id, CounterType::PlusOnePlusOne), 0),
        "metal" | "march" => {
            assert!(g.current_has_card_type(id, CardType::Artifact));
            assert!(g.current_has_card_type(id, CardType::Creature));
            let stats = |g: &GameState| (g.current_power(id), g.current_toughness(id));
            let base = stats(g);
            if key == "march" {
                g.create_object_from_definition(
                    &named("march-of-the-machines", "March of the Machines"),
                    B,
                    Zone::Battlefield,
                );
                assert_eq!(stats(g), base);
            }
            g.next_turn();
            assert_eq!(g.turn.active_player, B);
            assert_eq!(
                g.current_has_card_type(id, CardType::Creature),
                key == "march"
            );
            if key == "march" {
                let mv = c.def.card.mana_cost.as_ref().unwrap().mana_value() as i32;
                assert_eq!(stats(g), (Some(mv), Some(mv)));
            }
        }
        _ => unreachable!(),
    }
}
fn wolf(c: &Case, key: &str) {
    for (back, a, b, expect) in [
        (true, 1, 1, false),
        (true, 0, 2, true),
        (true, 2, 0, true),
        (false, 0, 0, true),
        (false, 0, 1, false),
    ] {
        if !back && key == "back" {
            continue;
        }
        let mut g = game();
        for f in &c.faces {
            g.register_linked_face_definition(f);
        }
        for (player, count) in [(A, a), (B, b)] {
            for _ in 0..count {
                let e = TriggerEvent::new_with_provenance(
                    SpellCastEvent::new(g.new_object_id(), player, Zone::Hand),
                    Default::default(),
                );
                g.turn_store.turn_history.record_event(&e, None, None);
            }
        }
        // The subject was absent when all the relevant spells were cast.
        let id = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
        if back {
            assert!(g.transform_permanent(id).unwrap());
        }
        face(&g, id, &c.faces[usize::from(back)]);
        g.next_turn();
        let mut q = TriggerQueue::new();
        try_drain_pending_trigger_events(&mut g, &mut q).unwrap();
        let mut q = TriggerQueue::new();
        TurnRunner::from_state_for_sync(TurnRunnerState::Upkeep)
            .advance(&mut g, &mut q)
            .unwrap();
        assert_eq!(
            q.entries.iter().filter(|t| t.source == id).count(),
            usize::from(expect),
            "{a} + {b} casts"
        );
    }
}
fn dfc(g: &mut GameState, c: &Case, key: &str) {
    let a = &c.def;
    let b = &c.faces[1];
    if key == "zones" || key == "faces" {
        for zone in [Zone::Hand, Zone::Graveyard, Zone::Exile, Zone::Library] {
            let id = g.create_object_from_definition(a, A, zone);
            face(g, id, a);
            assert_eq!(
                g.current_card_types(id).unwrap().as_slice(),
                a.card.card_types.as_slice()
            );
            assert_eq!(g.current_colors(id), Some(a.card.colors()));
        }
    }
    let src = creature(g, "Entry probe", 2, 2);
    for (d, back) in [(a, false), (b, true)] {
        if key == "faces" && (!back || c.comment.contains("stack or battlefield")) {
            let on_stack = g.create_object_from_definition(d, A, Zone::Stack);
            g.push_to_stack(StackEntry::new(on_stack, A));
            face(g, on_stack, d);
            assert_eq!(g.current_colors(on_stack), Some(d.card.colors()));
        }
        // A spell such as Esper Origins cannot enter with its sorcery face up.
        if !back && (a.card.is_sorcery() || a.card.is_instant()) {
            continue;
        }
        let id = g.create_object_from_definition(a, A, Zone::Exile);
        let stable = g.object(id).unwrap().stable_id;
        let mut mv =
            MoveToZoneEffect::new(ChooseSpec::SpecificObject(id), Zone::Battlefield, false);
        if back {
            mv = mv.transformed();
        }
        run_effect(g, src, Effect::new(mv));
        let current = g.find_object_by_stable_id(stable).unwrap();
        assert!(g.battlefield.contains(&current));
        face(g, current, d);
        assert_eq!(
            g.current_card_types(current).unwrap().as_slice(),
            d.card.card_types.as_slice()
        );
        assert_eq!(g.current_colors(current), Some(d.card.colors()));
        if key == "color" && back {
            assert_eq!(g.current_colors(current), d.card.color_indicator);
        }
        if key == "zones" {
            let grave = g.move_object_by_effect(current, Zone::Graveyard).unwrap();
            face(g, grave, a);
        }
    }
}
struct Choices {
    pick: ObjectId,
    asked: bool,
    order: bool,
}
impl DecisionMaker for Choices {
    fn decide_objects(&mut self, _: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
        assert!(c.candidates.iter().any(|x| x.legal && x.id == self.pick));
        self.asked = true;
        vec![self.pick]
    }
    fn decide_order(&mut self, _: &GameState, c: &OrderContext) -> Vec<ObjectId> {
        self.order = true;
        c.items.iter().rev().map(|(id, _)| *id).collect()
    }
}
fn meld(g: &mut GameState, c: &Case, key: &str) {
    let groups = [
        [
            ("Titania, Voice of Gaea", "titania-voice-of-gaea"),
            ("Argoth, Sanctum of Nature", "argoth-sanctum-of-nature"),
            ("Titania, Gaea Incarnate", "titania-gaea-incarnate"),
        ],
        [
            ("Mishra, Claimed by Gix", "mishra-claimed-by-gix"),
            ("Phyrexian Dragon Engine", "phyrexian-dragon-engine"),
            ("Mishra, Lost to Phyrexia", "mishra-lost-to-phyrexia"),
        ],
        [
            ("Urza, Lord Protector", "urza-lord-protector"),
            (
                "The Mightstone and Weakstone",
                "the-mightstone-and-weakstone",
            ),
            ("Urza, Planeswalker", "urza-planeswalker"),
        ],
        [
            ("Fang, Fearless l'Cie", "fang-fearless-l-cie"),
            ("Vanille, Cheerful l'Cie", "vanille-cheerful-l-cie"),
            (
                "Ragnarok, Divine Deliverance",
                "ragnarok-divine-deliverance",
            ),
        ],
    ];
    let group = groups
        .into_iter()
        .find(|r| r.iter().any(|(n, _)| *n == c.name))
        .unwrap();
    let [a, b, result] = group.map(|(n, r)| {
        if n == c.name {
            c.def.clone()
        } else {
            named(r, n)
        }
    });
    for f in [&a, &b, &result] {
        g.register_linked_face_definition(f);
    }
    if key == "zones" {
        for d in [&a, &b] {
            for z in [
                Zone::Hand,
                Zone::Graveyard,
                Zone::Library,
                Zone::Exile,
                Zone::Battlefield,
            ] {
                let mut probe = g.clone();
                let id = probe.create_object_from_definition(d, A, z);
                face(&probe, id, d);
                assert_eq!(
                    probe.current_card_types(id).unwrap().as_slice(),
                    d.card.card_types.as_slice()
                );
                assert_eq!(probe.current_colors(id), Some(d.card.colors()));
            }
        }
    }
    // Keep Titania alive after the two fronts leave the battlefield.
    let land = CardDefinitionBuilder::new(CardId::new(), "Support land")
        .card_types(vec![CardType::Land])
        .build();
    g.create_object_from_definition(&land, A, Zone::Battlefield);
    let first = g.create_object_from_definition(&a, A, Zone::Battlefield);
    let name = result.card.name.as_str();
    if key == "invalid" {
        let mut test = g.clone();
        let token = test.create_token_object_from_definition(&b, A, Zone::Battlefield);
        let old = test.object(first).unwrap().stable_id;
        run_effect(&mut test, first, Effect::meld(name));
        assert!(!test.battlefield.contains(&token));
        assert_eq!(
            test.object(test.find_object_by_stable_id(old).unwrap())
                .unwrap()
                .zone,
            Zone::Exile
        );
        assert_eq!(test.battlefield.len(), 1);
        let mut miss = g.clone();
        let x = creature(&mut miss, "Other card", 1, 1);
        run_effect(&mut miss, first, Effect::meld(name));
        assert!(miss.battlefield.contains(&first) && miss.battlefield.contains(&x));
    }
    let spare =
        (key == "choose").then(|| g.create_object_from_definition(&b, A, Zone::Battlefield));
    let second = g.create_object_from_definition(&b, A, Zone::Battlefield);
    let keys = [first, second].map(|id| g.object(id).unwrap().stable_id);
    let mut attached = vec![];
    if key == "new" {
        for x in [first, second] {
            g.tap(x);
            g.add_counters(x, CounterType::Charge, 3).unwrap();
        }
        attached.extend(attach(g, first));
    }
    let mut dm = Choices {
        pick: second,
        asked: false,
        order: false,
    };
    let id = MeldEffect::new(name)
        .execute(
            g,
            &mut EffectContext::new_default(first, A).with_decision_maker(&mut dm),
        )
        .unwrap()
        .first_output_object()
        .expect("meld result");
    if let Some(x) = spare {
        assert!(dm.asked && g.battlefield.contains(&x));
    }
    assert!(!g.battlefield.contains(&first) && !g.battlefield.contains(&second));
    assert!(g.battlefield.contains(&id));
    face(g, id, &result);
    let stable = g.object(id).unwrap().stable_id;
    let components = &g.melded_permanent(stable).unwrap().components;
    assert_eq!(components.len(), 2);
    for k in keys {
        assert!(components.iter().any(|x| x.stable_id == k));
    }
    match key {
        "new" => {
            assert!(!keys.contains(&stable));
            assert!(!g.is_tapped(id));
            assert_eq!(g.counter_count(id, CounterType::Charge), 0);
            for x in attached {
                assert_ne!(
                    g.object(x).and_then(|o| o.attached_to.clone()),
                    Some(AttachmentTarget::Object(id))
                );
            }
        }
        "value" => {
            let total: u32 = [&a, &b]
                .iter()
                .filter_map(|d| d.card.mana_cost.as_ref())
                .map(|m| m.mana_value())
                .sum();
            assert_eq!(
                UnifiedObjectSnapshot::from_object_id(g, id)
                    .unwrap()
                    .mana_value(),
                total
            );
            let token = CreateTokenCopyEffect::one(ChooseSpec::SpecificObject(id))
                .execute(g, &mut EffectContext::new_default(id, A))
                .unwrap()
                .first_output_object()
                .unwrap();
            face(g, token, &result);
            assert_eq!(
                UnifiedObjectSnapshot::from_object_id(g, token)
                    .unwrap()
                    .mana_value(),
                0
            );
        }
        "depart" => {
            let mut test = g.clone();
            let src = test.new_object_id();
            MoveToZoneEffect::to_top_of_library(ChooseSpec::SpecificObject(id))
                .execute(
                    &mut test,
                    &mut EffectContext::new_default(src, A).with_decision_maker(&mut dm),
                )
                .unwrap();
            assert!(dm.order);
            assert_eq!(test.players[0].library.len(), 2);
            let src = creature(g, "Move", 1, 1);
            run_effect(
                g,
                src,
                Effect::move_to_zone(ChooseSpec::SpecificObject(id), Zone::Graveyard, false),
            );
            for (k, d) in keys.into_iter().zip([&a, &b]) {
                let now = g.find_object_by_stable_id(k).unwrap();
                assert!(g.players[0].graveyard.contains(&now));
                face(g, now, d);
            }
        }
        "blink" => {
            let spell =
                g.create_object_from_definition(&named("flicker", "Flicker"), A, Zone::Stack);
            g.push_to_stack(StackEntry::new(spell, A).with_targets(vec![Target::Object(id)]));
            resolve(g);
            assert!(!g.battlefield.contains(&id));
            for (k, d) in keys.into_iter().zip([&a, &b]) {
                let now = g.find_object_by_stable_id(k).unwrap();
                assert!(g.battlefield.contains(&now));
                face(g, now, d);
            }
        }
        "color" | "result" => {
            assert_eq!(g.current_colors(id), result.card.color_indicator);
            assert_eq!(
                g.current_card_types(id).unwrap().as_slice(),
                result.card.card_types.as_slice()
            );
            assert_eq!(
                g.current_subtypes(id).unwrap().as_slice(),
                result.card.subtypes.as_slice()
            );
        }
        _ => {}
    }
}
pub(super) fn run(c: &Case) {
    let mut g = game();
    for f in &c.faces {
        g.register_linked_face_definition(f);
    }
    let mut parts = c.scenario.split(':');
    match parts.next().unwrap() {
        "meld" => meld(&mut g, c, parts.next().unwrap()),
        "wolf" => wolf(c, parts.next().unwrap()),
        "dfc" => dfc(&mut g, c, parts.next().unwrap()),
        k @ ("disturb" | "convert") => {
            converted(&mut g, c, parts.next().unwrap(), k, parts.next().unwrap())
        }
        k => change(&mut g, c, k),
    }
}
