//! Named Case conditions, solved permissions, and previous-turn history.
use super::*;
use ironsmith::{
    AbilityKind, AttackTarget, AttackerDeclaration, ChooseSpec, CombatState, Effect, EffectContext,
    EffectExecutor, LegalAction, ManaSymbol, ObjectKind, StackEntry, Step, Subtype, Target,
    TriggerEvent, TriggerQueue, apply_attacker_declarations, compute_legal_actions,
    decision::SelectFirstDecisionMaker as First,
    effects::GainLifeEffect,
    events::SpellCastEvent,
    game_loop::{
        put_triggers_on_stack_with_dm, resolve_stack_entry_with, try_drain_pending_trigger_events,
    },
    object::AttachmentTarget,
    static_abilities::StaticAbilityId,
};
fn resolve(g: &mut GameState) {
    resolve_stack_entry_with(g, &mut First)
        .unwrap()
        .expect_complete();
}
fn stack(g: &mut GameState, q: &mut TriggerQueue) {
    put_triggers_on_stack_with_dm(g, q, &mut First).unwrap();
}
fn pending(g: &mut GameState) -> TriggerQueue {
    let mut q = TriggerQueue::new();
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    q
}
fn step(g: &mut GameState, id: ObjectId, s: Step) -> TriggerQueue {
    g.turn.phase = match s {
        Step::End => Phase::Ending,
        Step::Upkeep => Phase::Beginning,
        _ => Phase::Combat,
    };
    g.turn.step = Some(s);
    let mut q = TriggerQueue::new();
    ironsmith::generate_and_queue_step_triggers(g, &mut q);
    q.entries.retain(|e| e.source == id);
    q
}
fn body(types: Vec<Subtype>) -> CardDefinition {
    CardDefinitionBuilder::new(CardId::new(), "Witness")
        .card_types(vec![CardType::Creature])
        .subtypes(types)
        .power_toughness(PowerToughness::fixed(2, 3))
        .haste()
        .build()
}
fn attacks(g: &mut GameState, n: usize, damage: bool) -> TriggerQueue {
    g.turn.phase = Phase::Combat;
    g.turn.step = Some(Step::DeclareAttackers);
    let d = body(vec![]);
    let ds = (0..n)
        .map(|_| AttackerDeclaration {
            creature: g.create_object_from_definition(&d, A, Zone::Battlefield),
            target: AttackTarget::Player(B),
        })
        .collect::<Vec<_>>();
    let mut combat = CombatState::default();
    let mut q = TriggerQueue::new();
    apply_attacker_declarations(g, &mut combat, &mut q, &ds).unwrap();
    if damage {
        g.combat = Some(combat.clone());
        g.turn.step = Some(Step::CombatDamage);
        ironsmith::execute_combat_damage_step(g, &combat, false);
        assert_eq!(g.player(B).unwrap().life, 20 - 2 * n as i32);
        pending(g);
    }
    q
}
fn cast(g: &mut GameState, d: &CardDefinition, player: PlayerId) -> ObjectId {
    let id = g.create_object_from_definition(d, player, Zone::Stack);
    let entry = StackEntry::new(id, player);
    g.push_to_stack(entry.clone());
    g.record_resolving_spell_lki(&entry);
    let ev = TriggerEvent::new_with_provenance(
        SpellCastEvent::from_completed_cast(id, player, Zone::Hand, g),
        Default::default(),
    );
    g.queue_trigger_event(ev.provenance(), ev);
    id
}
fn wolf(c: &Case) {
    for (x, y) in [(0, 0), (0, 1), (2, 0), (0, 2), (1, 1)] {
        let mut g = game();
        let spell = CardDefinitionBuilder::new(CardId::new(), "Cantrip")
            .card_types(vec![CardType::Instant])
            .build();
        for (p, n) in [(A, x), (B, y)] {
            for _ in 0..n {
                cast(&mut g, &spell, p);
                pending(&mut g);
                resolve(&mut g);
            }
        }
        g.next_turn();
        assert_eq!(g.turn.active_player, B);
        for face in &c.faces {
            g.register_linked_face_definition(face);
        }
        for back in [false, true] {
            let mut h = g.clone();
            if c.name.starts_with("Sage of Ancient Lore") {
                // Both faces have hand-dependent toughness. A zero-card
                // setup causes an unrelated state-based death.
                h.create_object_from_definition(&spell, A, Zone::Hand);
            }
            let moon = c.scenario == "moon";
            let id = h.create_object_from_definition(&c.faces[0], A, Zone::Battlefield);
            if moon {
                let subject = creature(&mut h, "Host", 3, 3);
                assert!(h.attach_object_to_target(id, AttachmentTarget::Object(subject)));
            } else if back {
                assert!(h.transform_permanent(id).unwrap());
            }
            if back && moon {
                // This turn's cast cannot supplement a single previous-turn spell.
                cast(&mut h, &spell, B);
                pending(&mut h);
                resolve(&mut h);
            }
            let mut q = step(&mut h, id, Step::Upkeep);
            let yes = if moon || back {
                x >= 2 || y >= 2
            } else {
                x + y == 0
            };
            assert_eq!(
                q.entries.len(),
                usize::from(yes),
                "casts {x}/{y}, back={back}"
            );
            if yes {
                stack(&mut h, &mut q);
                resolve(&mut h);
                if moon {
                    assert!(!h.battlefield.contains(&id));
                } else {
                    assert_eq!(
                        h.current_name(id).as_deref(),
                        Some(c.faces[usize::from(!back)].card.name.as_str())
                    );
                }
            }
        }
    }
}
fn setup(c: &Case, g: &mut GameState, src: ObjectId, full: bool) {
    let n = usize::from(!full);
    match c.name.as_str() {
        "Case of the Burning Masks" => {
            if c.scenario == "combat" {
                attacks(g, 3 - n, true);
            } else {
                let victim = creature(g, "Target", 1, 10);
                let mut sources = vec![];
                for _ in 0..3 - n {
                    sources.push(creature(g, "Pinger", 1, 1));
                }
                for id in [sources[0], sources[1], *sources.last().unwrap()] {
                    g.push_to_stack(StackEntry::ability(
                        id,
                        A,
                        vec![Effect::deal_damage(1, ChooseSpec::SpecificObject(victim))],
                    ));
                    resolve(g);
                    pending(g);
                }
                assert_eq!(g.damage_on(victim), 3);
                if c.scenario == "gone" {
                    g.move_object_by_effect(sources[0], Zone::Graveyard)
                        .unwrap();
                    g.set_current_controller(sources[1], B).unwrap();
                }
            }
        }
        "Case of the Crimson Pulse" => {
            if !full {
                g.create_object_from_definition(&c.def, A, Zone::Hand);
            }
        }
        "Case of the Gateway Express" => {
            attacks(g, 3 - n, false);
        }
        "Case of the Gorgon's Kiss" => {
            let d = body(vec![]);
            for _ in 0..3 - n {
                let id = g.create_object_from_definition(&d, A, Zone::Hand);
                g.move_object_by_effect(id, Zone::Graveyard).unwrap();
            }
            pending(g);
            let mut control = g.clone();
            assert_eq!(
                step(&mut control, src, Step::End).entries.len(),
                usize::from(full),
                "creature cards only"
            );
            let token = g.create_token_object_from_definition(&d, A, Zone::Battlefield);
            g.move_object_by_effect(token, Zone::Graveyard).unwrap();
            ironsmith::apply_state_based_actions(g).unwrap();
            pending(g);
        }
        "Case of the Locked Hothouse" | "Case of the Filched Falcon" => {
            let land = c.name.ends_with("Hothouse");
            let d = CardDefinitionBuilder::new(CardId::new(), "Material")
                .card_types(vec![if land {
                    CardType::Land
                } else {
                    CardType::Artifact
                }])
                .build();
            for _ in 0..(if land { 7 } else { 3 }) - n {
                g.create_object_from_definition(&d, A, Zone::Battlefield);
            }
        }
        "Case of the Pilfered Proof" => {
            for _ in 0..3 - n {
                g.create_object_from_definition(
                    &body(vec![Subtype::Detective]),
                    A,
                    Zone::Battlefield,
                );
            }
        }
        "Case of the Ransacked Lab" => {
            for i in 0..4 - n {
                let d = CardDefinitionBuilder::new(CardId::new(), "Spell")
                    .card_types(vec![if i % 2 == 0 {
                        CardType::Sorcery
                    } else {
                        CardType::Instant
                    }])
                    .build();
                cast(g, &d, A);
                pending(g);
                resolve(g);
            }
        }
        "Case of the Shattered Pact" => {
            for color in [
                ManaSymbol::Green,
                ManaSymbol::Red,
                ManaSymbol::White,
                ManaSymbol::Blue,
                ManaSymbol::Black,
            ]
            .into_iter()
            .take(5 - n)
            {
                let d = CardDefinitionBuilder::new(CardId::new(), "Color")
                    .card_types(vec![CardType::Enchantment])
                    .mana_cost(ironsmith::ManaCost::from_symbols(vec![color]))
                    .build();
                g.create_object_from_definition(&d, A, Zone::Battlefield);
            }
        }
        "Case of the Shifting Visage" => {
            for _ in 0..15 - n {
                g.create_object_from_definition(&body(vec![]), A, Zone::Graveyard);
            }
        }
        "Case of the Stashed Skeleton" => {
            let id = g.create_object_from_definition(
                &body(vec![Subtype::Skeleton]),
                A,
                Zone::Battlefield,
            );
            if !full {
                assert!(g.set_suspected(id));
            }
        }
        "Case of the Trampled Garden" => {
            creature(g, "Strong", 8 - n as i32, 8);
        }
        "Case of the Uneaten Feast" => {
            let out = GainLifeEffect::you(5 - n as i32)
                .execute(g, &mut EffectContext::new_default(src, A))
                .unwrap();
            for e in out.events {
                g.queue_trigger_event(e.provenance(), e);
            }
            pending(g);
        }
        _ => unreachable!(),
    }
}
fn lifecycle(c: &Case) {
    let mut g = game();
    let id = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
    let before = g.current_abilities(id).unwrap();
    let mut fail = g.clone();
    setup(c, &mut fail, id, false);
    assert!(
        step(&mut fail, id, Step::End).entries.is_empty(),
        "insufficient evidence for solve, including any tokens"
    );
    assert!(!fail.is_case_solved(id));
    setup(c, &mut g, id, true);
    let mut q = step(&mut g, id, Step::End);
    assert_eq!(q.entries.len(), 1);
    stack(&mut g, &mut q);
    assert!(!g.is_case_solved(id));
    if c.name.ends_with("Pact") {
        let mut broken = g.clone();
        let e = *broken.battlefield.iter().find(|&&x| x != id).unwrap();
        broken.move_object_by_effect(e, Zone::Exile).unwrap();
        resolve(&mut broken);
        assert!(!broken.is_case_solved(id));
    }
    resolve(&mut g);
    assert!(g.is_case_solved(id));
    let after = g.current_abilities(id).unwrap();
    for old in before {
        assert!(after.iter().any(|new| std::mem::discriminant(&old.kind)
            == std::mem::discriminant(&new.kind)
            && old.functional_zones == new.functional_zones));
    }
    assert!(step(&mut g, id, Step::End).entries.is_empty());
    g.next_turn();
    assert!(g.is_case_solved(id));
    let exiled = g.move_object_by_effect(id, Zone::Exile).unwrap();
    let back = g.move_object_by_effect(exiled, Zone::Battlefield).unwrap();
    assert!(!g.is_case_solved(back));
}
fn gate(d: &CardDefinition, kind: &str) {
    for solved in [false, true] {
        let mut g = game();
        let id = g.create_object_from_definition(d, A, Zone::Battlefield);
        if solved {
            assert!(g.solve_case(id));
        }
        let witness = creature(&mut g, "Witness", 2, 2);
        g.refresh_continuous_state().unwrap();
        match kind {
            "activated" => {
                let marker = CardDefinitionBuilder::new(CardId::new(), "Stone")
                    .card_types(vec![CardType::Artifact])
                    .build();
                g.create_object_from_definition(&marker, A, Zone::Battlefield);
                for mana in [ManaSymbol::Blue, ManaSymbol::Black, ManaSymbol::Colorless] {
                    g.player_mut(A).unwrap().mana_pool.add(mana, 1);
                }
                let actions = compute_legal_actions(&g, A).unwrap();
                assert_eq!(
                    actions.iter().any(
                        |a| matches!(a,LegalAction::ActivateAbility{source,..} if *source==id)
                    ),
                    solved
                );
            }
            "trigger" => {
                let mut q = match d.card.name.as_str() {
                    "Case of the Crimson Pulse" => step(&mut g, id, Step::Upkeep),
                    "Case of the Shattered Pact" => step(&mut g, id, Step::BeginCombat),
                    "Case of the Trampled Garden" => attacks(&mut g, 1, false),
                    "Case of the Shifting Visage" => {
                        cast(&mut g, &body(vec![]), A);
                        pending(&mut g)
                    }
                    "Case of the Ransacked Lab" => {
                        let spell = CardDefinitionBuilder::new(CardId::new(), "Bolt")
                            .card_types(vec![CardType::Instant])
                            .build();
                        cast(&mut g, &spell, A);
                        pending(&mut g)
                    }
                    _ => unreachable!(),
                };
                q.entries.retain(|e| e.source == id);
                assert_eq!(q.entries.len(), usize::from(solved));
            }
            "static" => match d.card.name.as_str() {
                "Case of the Gateway Express" => {
                    assert_eq!(g.current_power(witness), Some(if solved { 3 } else { 2 }))
                }
                "Case of the Gorgon's Kiss" => {
                    assert_eq!(g.current_is_creature(id), solved);
                    assert_eq!(g.current_has_subtype(id, Subtype::Gorgon), solved);
                    if solved {
                        assert_eq!(g.current_power(id), Some(4));
                        assert!(g.current_has_static_ability_id(id, StaticAbilityId::Deathtouch));
                    }
                }
                "Case of the Locked Hothouse" => {
                    let land = CardDefinitionBuilder::new(CardId::new(), "Land")
                        .card_types(vec![CardType::Land])
                        .build();
                    let top = g.create_object_from_definition(&land, A, Zone::Library);
                    let hand = g.create_object_from_definition(&land, A, Zone::Hand);
                    g.player_mut(A).unwrap().record_land_play();
                    let legal = compute_legal_actions(&g, A).unwrap();
                    assert!(legal.contains(&LegalAction::PlayLand { land_id: hand }));
                    assert_eq!(
                        legal.contains(&LegalAction::PlayLand { land_id: top }),
                        solved
                    );
                }
                "Case of the Pilfered Proof" => {
                    g.push_to_stack(StackEntry::ability(
                        id,
                        A,
                        vec![Effect::create_tokens(body(vec![]), 1)],
                    ));
                    resolve(&mut g);
                    assert_eq!(
                        g.battlefield
                            .iter()
                            .filter(|&&x| g.current_has_subtype(x, Subtype::Clue))
                            .count(),
                        usize::from(solved)
                    );
                }
                _ => unreachable!(),
            },
            _ => unreachable!(),
        }
    }
}
fn extra(c: &Case) {
    let mut g = game();
    let id = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
    match c.scenario.as_str() {
        "empty" => {
            for _ in 0..2 {
                g.create_object_from_definition(&c.def, A, Zone::Library);
            }
            let e = c
                .def
                .abilities
                .iter()
                .find_map(|a| match &a.kind {
                    AbilityKind::Triggered(t) => Some(t.effects.clone()),
                    _ => None,
                })
                .unwrap();
            g.push_to_stack(StackEntry::ability(id, A, e));
            resolve(&mut g);
            assert_eq!(g.player(A).unwrap().hand.len(), 2);
        }
        "copy" => {
            assert!(g.solve_case(id));
            if c.id == 10068 {
                let d = super::subject(
                    &json!({"route":"case-of-the-pilfered-proof","faces":["Case of the Pilfered Proof"]}),
                );
                let watch = g.create_object_from_definition(&d[0], A, Zone::Battlefield);
                assert!(g.solve_case(watch));
            }
            let spell = cast(&mut g, &body(vec![]), A);
            let mut q = pending(&mut g);
            q.entries.retain(|e| e.source == id);
            assert_eq!(q.entries.len(), 1);
            stack(&mut g, &mut q);
            assert_eq!(g.stack.len(), 2);
            resolve(&mut g);
            assert_eq!(g.stack.len(), 2);
            assert_eq!(g.stack[0].object_id, spell);
            resolve(&mut g);
            assert_eq!(g.stack.len(), 1);
            let tokens = g
                .battlefield
                .iter()
                .filter(|&&x| g.object(x).unwrap().kind == ObjectKind::Token)
                .copied()
                .collect::<Vec<_>>();
            assert_eq!(tokens.len(), 1);
            assert_eq!(g.current_name(tokens[0]).as_deref(), Some("Witness"));
            resolve(&mut g);
            assert_eq!(
                g.battlefield
                    .iter()
                    .filter(|&&x| g.current_name(x).as_deref() == Some("Witness"))
                    .count(),
                2
            );
        }
        _ => {
            let equip = c.scenario == "equipment";
            let subtype = if equip {
                Subtype::Equipment
            } else {
                Subtype::Vehicle
            };
            let target = CardDefinitionBuilder::new(CardId::new(), "Gear")
                .card_types(vec![CardType::Artifact])
                .subtypes(vec![subtype])
                .power_toughness(PowerToughness::fixed(7, 7))
                .build();
            let gear = g.create_object_from_definition(&target, A, Zone::Battlefield);
            g.set_summoning_sick(gear);
            if equip {
                let host = creature(&mut g, "Host", 2, 3);
                assert!(g.attach_object_to_target(gear, AttachmentTarget::Object(host)));
            }
            assert!(g.solve_case(id));
            let program = c
                .def
                .abilities
                .iter()
                .find_map(|a| match &a.kind {
                    AbilityKind::Activated(a) => Some(a.effects.clone()),
                    _ => None,
                })
                .unwrap();
            g.push_to_stack(
                StackEntry::ability(id, A, program).with_targets(vec![Target::Object(gear)]),
            );
            g.move_object_by_effect(id, Zone::Graveyard).unwrap();
            resolve(&mut g);
            ironsmith::rules::state_based::apply_state_based_actions_with(&mut g, &mut First)
                .unwrap();
            assert!(g.object(gear).unwrap().attached_to.is_none());
            assert!(
                g.current_has_subtype(gear, subtype) && g.current_has_subtype(gear, Subtype::Bird)
            );
            assert!(
                g.current_card_types(gear)
                    .unwrap()
                    .contains(&CardType::Artifact)
            );
            assert!(g.current_is_creature(gear));
            assert_eq!(g.current_power(gear), Some(4));
            assert_eq!(g.counter_count(gear, CounterType::PlusOnePlusOne), 4);
            if c.scenario == "sick" {
                assert!(!ironsmith::can_attack(g.object(gear).unwrap(), &g));
                g.remove_summoning_sickness(gear);
                assert!(ironsmith::can_attack(g.object(gear).unwrap(), &g));
            }
        }
    }
}
fn pack(c: &Case) {
    let mut g = game();
    let id = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
    let before = g.current_power(id);
    let d = body(vec![Subtype::Wolf, Subtype::Werewolf]);
    let card = g.create_object_from_definition(&d, A, Zone::Hand);
    let stable = g.object(card).unwrap().stable_id;
    let commit = g
        .move_object_with_etb_processing(card, Zone::Battlefield)
        .unwrap();
    assert!(!commit.pending && commit.programs.is_empty());
    let member = g.find_object_by_stable_id(stable).unwrap();
    g.refresh_continuous_state().unwrap();
    match c.scenario.as_str() {
        "counter" => assert_eq!(g.counter_count(member, CounterType::PlusOnePlusOne), 1),
        "pack" | "pup" => {
            let pup = c.scenario == "pup";
            if pup {
                g.create_object_from_definition(&d, A, Zone::Battlefield);
            }
            let mut q = step(
                &mut g,
                id,
                if pup { Step::BeginCombat } else { Step::Upkeep },
            );
            assert_eq!(q.entries.len(), 1);
            stack(&mut g, &mut q);
            resolve(&mut g);
            if pup {
                assert_eq!(g.counter_count(id, CounterType::PlusOnePlusOne), 1);
            } else {
                assert_eq!(
                    g.battlefield
                        .iter()
                        .filter(|&&x| g.object(x).unwrap().kind == ObjectKind::Token)
                        .count(),
                    2
                );
            }
        }
        "burn" => {
            let program = c
                .def
                .abilities
                .iter()
                .find_map(|a| match &a.kind {
                    AbilityKind::Activated(a) => Some(a.effects.clone()),
                    _ => None,
                })
                .unwrap();
            g.push_to_stack(
                StackEntry::ability(id, A, program).with_targets(vec![Target::Player(B)]),
            );
            resolve(&mut g);
            assert_eq!(g.player(B).unwrap().life, 18);
        }
        "buff" if c.id == 31789 => {
            assert_eq!(g.current_power(id), before.map(|n| n + 1));
            g.create_object_from_definition(&d, A, Zone::Battlefield);
            assert_eq!(g.current_power(id), before.map(|n| n + 1));
        }
        "buff" => {
            assert_eq!(g.current_power(member), Some(3));
            assert_eq!(g.current_toughness(member), Some(4));
            assert_eq!(g.current_power(id), before);
        }
        _ => unreachable!(),
    }
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "life" | "damage" | "combat" | "gone" | "grave" => lifecycle(c),
        "wolf" | "moon" => wolf(c),
        "copy" | "equipment" | "vehicle" | "sick" | "empty" => extra(c),
        "counter" | "pack" | "pup" | "burn" | "buff" => pack(c),
        s if s.starts_with("shared:") => {
            let key = &s[7..];
            let (route, name) = match key {
                "activated" => ("case-of-the-burning-masks", "Case of the Burning Masks"),
                "trigger" => ("case-of-the-crimson-pulse", "Case of the Crimson Pulse"),
                "static" => ("case-of-the-gateway-express", "Case of the Gateway Express"),
                _ => unreachable!(),
            };
            let defs = super::subject(&json!({"route":route,"faces":[name]}));
            gate(&defs[0], key);
        }
        key => gate(&c.def, key),
    }
}
