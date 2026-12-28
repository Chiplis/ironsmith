//! Face-down identity, copy effects, turn-up costs and casting restrictions.
use super::myriad::{act, fund};
use super::*;
use Zone::Battlefield as BF;
use ironsmith::{
    Ability, AbilityKind, CastingMethod, ChooseSpec, Effect, LegalAction, ManaCost, StackEntry,
    StaticAbility, Subtype, Target, TriggerEvent, TriggerQueue, UnifiedObjectSnapshot,
    cost::TotalCost,
    decision::SelectFirstDecisionMaker as First,
    events::{BeginningOfEndStepEvent, BeginningOfUpkeepEvent},
    game_loop::{
        extract_target_requirements_from_program_with_modes as requirements,
        put_triggers_on_stack_with_dm, resolve_stack_entry_with, try_drain_pending_trigger_events,
    },
    special_actions::{
        SpecialAction, TurnFaceUpMethod as Method, perform, perform_activate_mana_ability,
    },
};
fn named(route: &str, name: &str) -> CardDefinition {
    super::subject(&serde_json::json!({"route":route,"faces":[name]})).remove(0)
}
fn sample() -> CardDefinition {
    named("serra-angel", "Serra Angel")
}
fn put(g: &mut GameState, d: &CardDefinition) -> ObjectId {
    g.create_object_from_definition(d, A, BF)
}
fn down(g: &mut GameState, p: PlayerId, z: Zone) -> ObjectId {
    let x = g.create_object_from_definition(&sample(), p, z);
    assert!(g.set_face_down(x));
    x
}
fn resolve(g: &mut GameState) {
    resolve_stack_entry_with(g, &mut First)
        .unwrap()
        .expect_complete();
    g.refresh_continuous_state().unwrap();
}
fn pending(g: &mut GameState, s: ObjectId, n: usize) {
    let mut q = TriggerQueue::new();
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    q.entries.retain(|e| e.source == s);
    assert_eq!(q.entries.len(), n);
    put_triggers_on_stack_with_dm(g, &mut q, &mut First).unwrap();
}
fn enter(g: &mut GameState, c: &Case) -> ObjectId {
    let x = g.create_object_from_definition(&c.def, A, Zone::Hand);
    g.move_object_with_etb_processing(x, BF)
        .unwrap()
        .original
        .into_result()
        .unwrap()
        .new_id
}
fn printed(g: &mut GameState, s: ObjectId, triggered: bool, targets: Vec<Target>) {
    let (i, program) = g
        .current_abilities(s)
        .unwrap()
        .into_iter()
        .enumerate()
        .find_map(|(i, a)| match a.kind {
            AbilityKind::Triggered(t) if triggered => Some((i, t.effects)),
            AbilityKind::Activated(t) if !triggered && !t.is_runtime_mana_ability(g, s, A) => {
                Some((i, t.effects))
            }
            _ => None,
        })
        .unwrap();
    let o = g.object(s).unwrap();
    g.push_to_stack(
        StackEntry::ability(s, A, program)
            .with_ability_index(i)
            .with_source_info(o.stable_id, o.name.to_string())
            .with_targets(targets),
    );
}
fn inspect(c: &Case) {
    let g = &mut game();
    let x = down(g, B, BF);
    assert!(!g.physical_card_viewable_by(x, A));
    let s = put(g, &c.def);
    let temporary = matches!(c.id, 39909 | 39910);
    if temporary {
        assert!(!g.physical_card_viewable_by(x, A));
        printed(g, s, false, vec![]);
        resolve(g);
    }
    g.refresh_continuous_state().unwrap();
    g.turn.priority_player = Some(B);
    for p in [A, B] {
        assert!(g.physical_card_viewable_by(x, p));
    }
    assert!(g.stack.is_empty());
    let y = down(g, B, Zone::Stack);
    g.push_to_stack(StackEntry::new(y, B));
    assert!(!g.physical_card_viewable_by(y, A));
    assert!(g.physical_card_viewable_by(y, B));
    resolve(g);
    if temporary {
        ironsmith::turn::execute_cleanup_step(g);
        g.next_turn();
        g.refresh_continuous_state().unwrap();
        assert!(!g.physical_card_viewable_by(x, A));
    }
}
fn form(g: &GameState, x: ObjectId, horror: bool) {
    assert_eq!(
        (g.current_power(x), g.current_toughness(x)),
        (Some(2), Some(2))
    );
    let name = g.current_name(x).unwrap();
    assert!(name.is_empty() || name == ironsmith::object::FACE_DOWN_DISPLAY_NAME);
    assert!(g.current_colors(x).unwrap().is_empty());
    assert_eq!(g.current_subtypes(x).unwrap().len(), usize::from(horror));
    assert_eq!(g.current_has_subtype(x, Subtype::Horror), horror);
    assert!(g.current_abilities(x).unwrap().is_empty());
    assert!(g.object(x).unwrap().mana_cost.is_none());
}
fn copy(g: &mut GameState, x: ObjectId, horror: bool) {
    let source = g.new_object_id();
    g.push_to_stack(StackEntry::ability(
        source,
        A,
        vec![Effect::create_token_copy(ChooseSpec::SpecificObject(x))],
    ));
    resolve(g);
    check_copy(g, horror);
}
fn check_copy(g: &GameState, horror: bool) {
    let tokens: Vec<_> = g
        .battlefield
        .iter()
        .copied()
        .filter(|&x| g.object(x).unwrap().kind == ironsmith::ObjectKind::Token)
        .collect();
    assert_eq!(tokens.len(), 1);
    let y = tokens[0];
    assert!(!g.is_face_down(y));
    form(g, y, horror);
}
fn alien(c: &Case) {
    let g = &mut game();
    let s = put(g, &c.def);
    let x = g.create_object_from_definition(&sample(), B, BF);
    let key = g.object(x).unwrap().stable_id;
    let y = put(g, &named("llanowar-elves", "Llanowar Elves"));
    let faces = super::subject(
        &serde_json::json!({"route":"delver-of-secrets-insectile-aberration","faces":["Delver of Secrets","Insectile Aberration"]}),
    );
    for f in &faces {
        g.register_linked_face_definition(f);
    }
    let z = put(g, &faces[0]);
    for i in [x, y, z] {
        g.tap(i);
    }
    printed(
        g,
        s,
        true,
        vec![Target::Object(x), Target::Object(y), Target::Object(z)],
    );
    resolve(g);
    assert!(g.is_face_down(x));
    assert!(g.is_face_down(y));
    match c.id {
        32329 => {
            form(g, x, true);
            copy(g, x, true);
        }
        32330 => {
            assert!(!g.public_card_reveals().any(|r| r.stable_id == key));
            g.move_object_by_effect(x, Zone::Hand).unwrap();
            assert!(g.public_card_reveals().any(|r| r.stable_id == key));
        }
        32337 => assert!(!g.is_face_down(z)),
        32338 => {
            assert_eq!(g.find_object_by_stable_id(key), Some(x));
            assert!(g.set_face_up(y).unwrap());
            assert_eq!(g.current_name(y).unwrap(), "Llanowar Elves");
            assert!(g.is_face_down(x));
            assert!(g.set_face_up(x).unwrap());
            assert_eq!(g.current_name(x).unwrap(), "Serra Angel");
        }
        32339 => {
            for (i, p, q) in [(x, B, A), (y, A, B)] {
                g.turn.priority_player = Some(q);
                assert!(g.physical_card_viewable_by(i, p));
                assert!(!g.physical_card_viewable_by(i, q));
            }
        }
        32340 => {
            assert!(g.current_has_subtype(x, Subtype::Horror));
            assert!(g.set_face_up(x).unwrap());
            g.refresh_continuous_state().unwrap();
            assert!(!g.current_has_subtype(x, Subtype::Horror));
            assert!(g.current_has_subtype(x, Subtype::Angel));
            assert_eq!(g.current_power(x), Some(4));
        }
        _ => unreachable!(),
    }
}
fn ixidron(c: &Case) {
    let g = &mut game();
    let witness = put(g, &named("soul-warden", "Soul Warden"));
    let x = put(g, &sample());
    let ix = enter(g, c);
    assert!(g.is_face_down(witness));
    assert!(g.is_face_down(x));
    assert!(!g.is_face_down(ix));
    pending(g, witness, 0);
    form(g, x, false);
    copy(g, x, false);
}
fn borrowed(c: &Case) {
    let g = &mut game();
    let s = put(g, &c.def);
    let x = g.create_object_from_definition(&sample(), B, Zone::Library);
    let key = g.object(x).unwrap().stable_id;
    if c.id == 21620 {
        g.turn.phase = Phase::Combat;
        g.turn.step = Some(ironsmith::Step::CombatDamage);
        let mut co = ironsmith::CombatState::default();
        co.attackers.push(ironsmith::AttackerInfo {
            creature: s,
            target: ironsmith::AttackTarget::Player(B),
        });
        g.combat = Some(co.clone());
        let events = ironsmith::game_loop::execute_combat_damage_step(g, &co, false);
        let mut q = TriggerQueue::new();
        ironsmith::game_loop::queue_combat_damage_triggers(g, &events, &mut q);
        try_drain_pending_trigger_events(g, &mut q).unwrap();
        assert_eq!(q.entries.len(), 1);
        put_triggers_on_stack_with_dm(g, &mut q, &mut First).unwrap();
    } else {
        g.turn.active_player = B;
        let ev =
            TriggerEvent::new_with_provenance(BeginningOfUpkeepEvent::new(B), Default::default());
        g.queue_trigger_event(ev.provenance(), ev);
        pending(g, s, 1);
    }
    resolve(g);
    let y = g.find_object_by_stable_id(key).unwrap();
    assert!(g.battlefield.contains(&y));
    assert!(g.is_face_down(y));
    assert!(g.physical_card_viewable_by(y, A));
    assert!(!g.physical_card_viewable_by(y, B));
}
fn other(c: &Case) {
    let g = &mut game();
    match c.id {
        14345 => {
            g.create_object_from_definition(&sample(), A, Zone::Library);
            let s = enter(g, c);
            pending(g, s, 1);
            g.move_object_by_effect(s, Zone::Graveyard).unwrap();
            resolve(g);
            let x = g.battlefield[0];
            assert!(g.is_face_down(x) && g.is_cloaked(x));
        }
        64216 => {
            let x = down(g, B, BF);
            let key = g.object(x).unwrap().stable_id;
            let s = g.create_object_from_definition(&c.def, A, Zone::Stack);
            g.push_to_stack(StackEntry::new(s, A).with_targets(vec![Target::Object(x)]));
            resolve(g);
            assert!(
                g.player(B)
                    .unwrap()
                    .hand
                    .contains(&g.find_object_by_stable_id(key).unwrap())
            );
            assert!(g.public_card_reveals().any(|r| r.stable_id == key));
            check_copy(g, false);
        }
        71979 | 71982 => {
            let witness = put(g, &named("soul-warden", "Soul Warden"));
            for _ in 0..4 {
                g.create_object_from_definition(&sample(), A, Zone::Library);
            }
            let s = g.create_object_from_definition(&c.def, A, Zone::Stack);
            g.object_mut(s).unwrap().x_value = Some(2);
            g.push_to_stack(StackEntry::new(s, A).with_x(2));
            resolve(g);
            assert!(g.stack.is_empty());
            let cards: Vec<_> = g
                .battlefield
                .iter()
                .copied()
                .filter(|&x| g.is_face_down(x))
                .collect();
            assert_eq!(cards.len(), 2);
            for x in cards {
                assert_eq!(g.counter_count(x, CounterType::PlusOnePlusOne), 2);
            }
            pending(g, witness, 2);
        }
        2219 => {
            let s = put(g, &c.def);
            let x = down(g, A, BF);
            put(g, &sample());
            assert_eq!(g.current_power(s), Some(5));
            assert!(g.set_face_up(x).unwrap());
            assert_eq!(g.current_power(s), Some(10));
        }
        69005 => {
            let s = put(g, &c.def);
            let x = down(g, A, BF);
            let life = g.player(A).unwrap().life;
            printed(g, s, false, vec![]);
            assert!(g.set_face_up(x).unwrap());
            down(g, A, BF);
            down(g, A, BF);
            resolve(g);
            assert_eq!(g.player(A).unwrap().life, life + 2);
        }
        70798 => {
            let x = down(g, A, BF);
            let s = enter(g, c);
            pending(g, s, 1);
            let mut h = g.clone();
            assert!(h.set_face_up(x).unwrap());
            resolve(&mut h);
            assert!(!h.battlefield.contains(&x));
            resolve(g);
            assert!(g.battlefield.contains(&x) && g.battlefield.contains(&s));
        }
        _ => unreachable!(),
    }
}
fn action(g: &GameState, id: ObjectId, m: CastingMethod) -> Option<LegalAction> {
    ironsmith::compute_legal_actions(g,A).unwrap().into_iter().find(|a|matches!(a,LegalAction::CastSpell{spell_id,casting_method,..} if *spell_id==id && *casting_method==m))
}
fn cast_down(g: &mut GameState, d: &CardDefinition) -> ObjectId {
    let id = g.create_object_from_definition(d, A, Zone::Hand);
    let a = action(g, id, CastingMethod::FaceDown).expect("cast face down");
    act(g, A, a, &mut First).unwrap();
    let s = g.stack[0].object_id;
    assert!(g.is_face_down(s));
    assert_eq!(
        UnifiedObjectSnapshot::from_object(g.object(s).unwrap(), g).mana_value(),
        0
    );
    s
}
fn cast(c: &Case) {
    let g = &mut game();
    fund(g, "3");
    match c.id {
        1454 => {
            let s = cast_down(g, &c.def);
            let key = g.object(s).unwrap().stable_id;
            let source = g.new_object_id();
            g.push_to_stack(StackEntry::ability(
                source,
                B,
                vec![Effect::counter(ChooseSpec::SpecificObject(s))],
            ));
            resolve(g);
            assert!(g.stack.is_empty());
            assert!(
                g.player(A)
                    .unwrap()
                    .graveyard
                    .contains(&g.find_object_by_stable_id(key).unwrap())
            );
        }
        17328 => {
            let s = cast_down(g, &named("akroma-angel-of-fury", "Akroma, Angel of Fury"));
            let y = g.create_object_from_definition(&sample(), A, Zone::Stack);
            g.push_to_stack(StackEntry::new(y, A));
            let id = g.create_object_from_definition(&c.def, B, Zone::Hand);
            let r = requirements(g, c.def.spell_effect.as_ref().unwrap(), B, Some(id), None);
            assert!(r[0].legal_targets.contains(&Target::Object(y)));
            assert!(!r[0].legal_targets.contains(&Target::Object(s)));
        }
        20740 => {
            let witness = put(g, &c.def);
            cast_down(g, &named("akroma-angel-of-fury", "Akroma, Angel of Fury"));
            assert_eq!(g.stack.len(), 2);
            assert_eq!(g.stack.last().unwrap().object_id, witness);
            resolve(g);
            assert_eq!(g.battlefield.len(), 1);
        }
        _ => unreachable!(),
    }
}
fn activate(g: &mut GameState, s: ObjectId) {
    g.remove_summoning_sickness(s);
    let i = g
        .current_abilities(s)
        .unwrap()
        .iter()
        .position(
            |a| matches!(&a.kind,AbilityKind::Activated(m) if m.is_runtime_mana_ability(g,s,A)),
        )
        .unwrap();
    perform_activate_mana_ability(g, A, s, i, &mut First).unwrap();
    assert!(g.stack.is_empty());
    assert!(g.player(A).unwrap().mana_pool.total() > 0);
}
fn reveal(g: &mut GameState, x: ObjectId, method: Method) {
    g.turn.priority_player = Some(A);
    perform(
        SpecialAction::TurnFaceUp {
            permanent_id: x,
            method,
        },
        g,
        A,
        &mut First,
    )
    .unwrap();
    assert!(!g.is_face_down(x));
    assert!(g.stack.is_empty());
}
fn mana(c: &Case) {
    if c.id == 12621 {
        let g = &mut game();
        let x = put(g, &c.def);
        assert!(g.set_face_down(x));
        fund(g, "2r");
        reveal(g, x, Method::DisguiseAbility);
        assert!(g.current_has_card_type(x, CardType::Artifact));
        assert!(!g.current_has_card_type(x, CardType::Creature));
        assert_eq!(g.battlefield.len(), 1);
        return;
    }
    for variant in 0..4 {
        let g = &mut game();
        let s = put(g, &c.def);
        activate(g, s);
        match c.id {
            51066 | 68709 => {
                let spell = if c.id == 68709 && variant == 1 {
                    named("hide-in-plain-sight", "Hide in Plain Sight")
                } else {
                    named("soul-summons", "Soul Summons")
                };
                let id = g.create_object_from_definition(&spell, A, Zone::Hand);
                if c.id == 68709 && variant == 1 {
                    fund(g, "2g");
                } else {
                    fund(g, "w");
                }
                assert!(action(g, id, CastingMethod::Normal).is_none());
                fund(g, "1");
                assert!(action(g, id, CastingMethod::Normal).is_some());
                if variant == 1 || c.id == 51066 {
                    break;
                }
            }
            58131 | 14518 => {
                fund(g, if c.id == 14518 { "2" } else { "1" });
                let d = if variant == 0 {
                    named("akroma-angel-of-fury", "Akroma, Angel of Fury")
                } else {
                    named("gudul-lurker", "Gudul Lurker")
                };
                cast_down(g, &d);
                assert_eq!(g.player(A).unwrap().mana_pool.total(), 0);
                if variant == 1 {
                    break;
                }
            }
            13991 | 51064 | 51067 => {
                let cost = TotalCost::mana(ManaCost::from_generic(1));
                let stat = match (c.id, variant) {
                    (13991, 0) => StaticAbility::morph(cost),
                    (13991, _) => StaticAbility::disguise(cost),
                    _ => StaticAbility::megamorph(cost),
                };
                let d = CardDefinitionBuilder::new(CardId::new(), "Student")
                    .card_types(vec![CardType::Creature])
                    .mana_cost(ManaCost::from_generic(1))
                    .power_toughness(PowerToughness::fixed(3, 3))
                    .with_ability(Ability::static_ability(stat))
                    .build();
                let x = put(g, &d);
                assert!(g.set_face_down(x));
                if variant == 2 || c.id == 51064 {
                    g.set_manifested(x);
                } else if variant == 3 {
                    g.set_cloaked(x);
                }
                let method = match (c.id, variant) {
                    (13991, 0) => Method::TurnFaceUpAbility,
                    (13991, 1) => Method::DisguiseAbility,
                    (51067, _) => Method::MegamorphAbility,
                    _ => Method::PrintedManaCost,
                };
                reveal(g, x, method);
                assert_eq!(g.player(A).unwrap().mana_pool.total(), 0);
                assert_eq!(
                    g.counter_count(x, CounterType::PlusOnePlusOne),
                    u32::from(c.id == 51067)
                );
                if c.id != 13991 {
                    break;
                }
            }
            _ => unreachable!(),
        }
    }
}
fn endstep(c: &Case) {
    for mode in 0..3 {
        let g = &mut game();
        let s = put(g, &c.def);
        let x = if c.id == 49348 {
            let x = down(g, A, BF);
            fund(g, "3w");
            let a = ironsmith::compute_legal_actions(g, A)
                .unwrap()
                .into_iter()
                .find(|a| matches!(a,LegalAction::ActivateAbility{source,..} if *source==s))
                .unwrap();
            let key = g.object(x).unwrap().stable_id;
            act(g, A, a, &mut First).unwrap();
            resolve(g);
            let y = g.find_object_by_stable_id(key).unwrap();
            assert!(g.exile.contains(&y));
            y
        } else if mode == 0 {
            let h = g.create_object_from_definition(&sample(), A, Zone::Hand);
            let y = g.move_object_by_effect(h, BF).unwrap();
            assert!(!g.is_face_down(y));
            try_drain_pending_trigger_events(g, &mut TriggerQueue::new()).unwrap();
            assert!(g.set_face_down(y));
            y
        } else {
            fund(g, "3");
            let spell = cast_down(g, &named("gudul-lurker", "Gudul Lurker"));
            let key = g.object(spell).unwrap().stable_id;
            resolve(g);
            let y = g.find_object_by_stable_id(key).unwrap();
            assert!(g.is_face_down(y));
            if mode == 1 {
                assert!(g.set_face_up(y).unwrap());
                y
            } else {
                g.move_object_by_effect(y, Zone::Graveyard).unwrap()
            }
        };
        let key = g.object(x).unwrap().stable_id;
        g.turn.phase = Phase::Ending;
        g.turn.step = Some(ironsmith::Step::End);
        let ev =
            TriggerEvent::new_with_provenance(BeginningOfEndStepEvent::new(A), Default::default());
        g.queue_trigger_event(ev.provenance(), ev);
        let mut q = TriggerQueue::new();
        try_drain_pending_trigger_events(g, &mut q).unwrap();
        put_triggers_on_stack_with_dm(g, &mut q, &mut First).unwrap();
        let expected = usize::from(c.id == 49348 || mode != 0);
        assert_eq!(g.stack.len(), expected);
        if expected == 1 {
            resolve(g);
        }
        if c.id == 49348 {
            let y = g.find_object_by_stable_id(key).unwrap();
            assert!(g.battlefield.contains(&y));
            assert!(!g.is_face_down(y));
            assert_eq!(g.current_name(y).unwrap(), "Serra Angel");
            break;
        } else {
            assert_eq!(
                g.counter_count(s, CounterType::PlusOnePlusOne),
                expected as u32
            );
        }
    }
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "inspect" => inspect(c),
        "alien" => alien(c),
        "ixidron" => ixidron(c),
        "borrowed" => borrowed(c),
        "cast" => cast(c),
        "weapon" | "mana" => mana(c),
        "endstep" => endstep(c),
        "colorless" | "copy" | "coat" | "dread" => other(c),
        _ => unreachable!(),
    }
}
use ironsmith::ability::ActivatedAbilityRuntimeExt;
