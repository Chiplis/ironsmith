//! Track land animations through type changes, cleanup and mana activations.
use super::*;
use ironsmith::{
    AbilityKind, AttackTarget, AttackerDeclaration,
    CardType::*,
    CombatState, DecisionMaker, LegalAction, StackEntry, Step, Subtype, Supertype, Target,
    TriggerEvent, TriggerQueue, Until,
    ability::ActivatedAbilityRuntimeExt,
    continuous::{ContinuousEffect, EffectTarget, Modification},
    decision::SelectFirstDecisionMaker as First,
    events::{DamageEvent, DamageTarget, EventCause},
    game_loop::{
        put_triggers_on_stack_with_dm, resolve_stack_entry_with, try_drain_pending_trigger_events,
        validate_stack_entry_targets,
    },
    object::AttachmentTarget,
    special_actions::{SpecialAction, perform, perform_activate_mana_ability},
};
const BF: Zone = Zone::Battlefield;
fn named(n: &str) -> CardDefinition {
    super::subject(&json!({"route":n.to_lowercase().replace(',',"").replace([' ',char::from(39)],"-"),"faces":[n]})).remove(0)
}
fn solve(g: &mut GameState) {
    resolve_stack_entry_with(g, &mut First)
        .unwrap()
        .expect_complete();
    g.refresh_continuous_state().unwrap();
}
fn spell(g: &mut GameState, c: &Case, targets: Vec<Target>) {
    let id = g.create_object_from_definition(&c.def, A, Zone::Stack);
    g.push_to_stack(StackEntry::new(id, A).with_targets(targets));
}
fn stage(g: &mut GameState, id: ObjectId, trigger: bool, n: usize, targets: Vec<Target>) {
    let (i, p) = g
        .object(id)
        .unwrap()
        .abilities
        .iter()
        .enumerate()
        .filter_map(|(i, a)| match &a.kind {
            AbilityKind::Activated(t) if !trigger => Some((i, t.effects.clone())),
            AbilityKind::Triggered(t) if trigger => Some((i, t.effects.clone())),
            _ => None,
        })
        .nth(n)
        .expect("printed ability");
    g.push_to_stack(
        StackEntry::ability(id, A, p)
            .with_ability_index(i)
            .with_targets(targets),
    );
}
fn place(g: &mut GameState, d: &CardDefinition, p: PlayerId, z: Zone) -> ObjectId {
    g.create_object_from_definition(d, p, z)
}
fn test(g: &mut GameState, p: PlayerId, t: CardType) -> ObjectId {
    let d = CardDefinitionBuilder::new(CardId::new(), "Control")
        .card_types(vec![t])
        .power_toughness(PowerToughness::fixed(3, 6))
        .build();
    place(g, &d, p, BF)
}
fn attach(g: &mut GameState, x: ObjectId, y: ObjectId) {
    assert!(g.attach_object_to_target(x, AttachmentTarget::Object(y)));
    g.refresh_continuous_state().unwrap();
}
fn tick(g: &mut GameState) {
    ironsmith::turn::execute_cleanup_step(g);
    g.next_turn();
    g.turn.phase = Phase::Beginning;
    g.turn.step = Some(Step::Untap);
    ironsmith::turn::execute_untap_step(g);
}
fn pend(g: &mut GameState) -> TriggerQueue {
    let mut q = TriggerQueue::new();
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    q
}
fn stack(g: &mut GameState, mut q: TriggerQueue) {
    put_triggers_on_stack_with_dm(g, &mut q, &mut First).unwrap();
}
fn at(g: &mut GameState, s: Step) {
    g.turn.phase = match s {
        Step::End => Phase::Ending,
        Step::Upkeep => Phase::Beginning,
        _ => Phase::Combat,
    };
    g.turn.step = Some(s);
    let mut q = TriggerQueue::new();
    ironsmith::generate_and_queue_step_triggers(g, &mut q);
    stack(g, q);
}
fn declare(g: &mut GameState, a: ObjectId) -> (CombatState, TriggerQueue) {
    g.remove_summoning_sickness(a);
    g.mark_combat_phase_started();
    g.turn.phase = Phase::Combat;
    g.turn.step = Some(Step::DeclareAttackers);
    let mut combat = CombatState::default();
    let mut q = TriggerQueue::new();
    ironsmith::apply_attacker_declarations(
        g,
        &mut combat,
        &mut q,
        &[AttackerDeclaration {
            creature: a,
            target: AttackTarget::Player(B),
        }],
    )
    .unwrap();
    (combat, q)
}
fn play(g: &mut GameState, d: &CardDefinition, dm: &mut impl DecisionMaker) -> ObjectId {
    let x = place(g, d, A, Zone::Hand);
    let k = g.object(x).unwrap().stable_id;
    perform(SpecialAction::PlayLand { card_id: x }, g, A, dm).unwrap();
    let id = g.find_object_by_stable_id(k).unwrap();
    assert!(g.battlefield.contains(&id));
    id
}
fn abilities(g: &GameState, id: ObjectId) -> Vec<usize> {
    g.current_abilities(id)
        .unwrap()
        .iter()
        .enumerate()
        .filter_map(|(i, a)| match &a.kind {
            AbilityKind::Activated(x) if x.is_runtime_mana_ability(g, id, A) => Some(i),
            _ => None,
        })
        .collect()
}
fn enter(g: &mut GameState, d: &CardDefinition, p: PlayerId) -> ObjectId {
    let id = place(g, d, p, Zone::Hand);
    let k = g.object(id).unwrap().stable_id;
    let moved = g
        .move_object_with_etb_processing_with_dm(id, BF, &mut First)
        .unwrap();
    assert!(!moved.pending);
    let x = g.find_object_by_stable_id(k).unwrap();
    assert!(g.battlefield.contains(&x));
    x
}
fn triggers(g: &mut GameState, id: ObjectId, n: usize) {
    let mut q = pend(g);
    q.entries.retain(|t| t.source == id);
    assert_eq!(q.entries.len(), n, "triggers");
    stack(g, q);
}
fn clean(g: &mut GameState) {
    g.turn.phase = Phase::Ending;
    g.turn.step = Some(Step::Cleanup);
    ironsmith::turn::execute_cleanup_step(g);
    g.refresh_continuous_state().unwrap();
}
fn change(g: &mut GameState, id: ObjectId, m: Modification) {
    let src = g.new_object_id();
    g.effect_store.continuous_effects.add_effect(
        ContinuousEffect::new(src, A, EffectTarget::Specific(id), m).until(Until::EndOfTurn),
    );
    g.refresh_continuous_state().unwrap();
}
fn mana(g: &GameState, id: ObjectId) -> bool {
    ironsmith::compute_legal_actions(g, A)
        .unwrap()
        .iter()
        .any(|a| matches!(a,LegalAction::ActivateManaAbility{source,..} if *source==id))
}
fn sickness(g: &mut GameState, id: ObjectId, land: bool) {
    g.turn.priority_player = Some(A);
    g.untap(id);
    for ready in [false, true] {
        if ready {
            g.remove_summoning_sickness(id)
        } else {
            g.set_summoning_sick(id)
        }
        assert_eq!(ironsmith::can_attack(g.object(id).unwrap(), g), ready);
        if land {
            assert_eq!(mana(g, id), ready);
        }
    }
}
fn stats(g: &GameState, x: ObjectId, p: i32, t: i32) {
    assert!(g.current_is_creature(x));
    assert_eq!(
        (g.current_power(x), g.current_toughness(x)),
        (Some(p), Some(t))
    );
}
fn sba(g: &mut GameState) {
    for _ in 0..6 {
        if !ironsmith::rules::state_based::apply_state_based_actions_with(g, &mut First).unwrap() {
            return;
        }
    }
    panic!("attachments not stable")
}
fn put(g: &mut GameState, n: &str) -> ObjectId {
    place(g, &named(n), A, BF)
}
fn activate(g: &mut GameState, src: ObjectId, i: usize, x: Option<ObjectId>) {
    stage(
        g,
        src,
        false,
        i,
        x.into_iter().map(Target::Object).collect(),
    );
    solve(g);
}
fn tap(g: &mut GameState, x: ObjectId) {
    let i = abilities(g, x)[0];
    perform_activate_mana_ability(g, A, x, i, &mut First).unwrap();
    assert!(g.is_tapped(x));
}
fn use_mana(g: &mut GameState, x: ObjectId) {
    let a = ironsmith::compute_legal_actions(g, A)
        .unwrap()
        .into_iter()
        .find(|a| matches!(a,LegalAction::ActivateManaAbility{source,..} if *source==x))
        .expect("mana action");
    super::myriad::act(g, A, a, &mut First).unwrap();
    assert!(g.is_tapped(x));
}
fn animate(c: &Case) {
    let mut g = game();
    let src = place(
        &mut g,
        &c.def,
        A,
        if matches!(c.id, 38719 | 64773) {
            Zone::Stack
        } else {
            BF
        },
    );
    match c.id {
        2458 => {
            let x = put(&mut g, "Ornithopter");
            attach(&mut g, src, x);
            stats(&g, x, 0, 2);
            let y = put(&mut g, "Sol Ring");
            attach(&mut g, src, y);
            stats(&g, y, 1, 1);
        }
        2465 => {
            let x = put(&mut g, "Wall of Wood");
            attach(&mut g, src, x);
            sba(&mut g);
            assert!(g.battlefield.contains(&src));
            change(&mut g, x, Modification::SetSubtypes(vec![Subtype::Elf]));
            sba(&mut g);
            assert!(!g.battlefield.contains(&src));
        }
        9194 | 15442 => {
            let x = put(&mut g, "Forest");
            let y = put(&mut g, "Island");
            attach(&mut g, src, x);
            sba(&mut g);
            assert_eq!(
                g.object(src).unwrap().attached_to,
                Some(AttachmentTarget::Object(x))
            );
            attach(&mut g, src, y);
            sba(&mut g);
            assert_eq!(
                g.object(src).unwrap().attached_to,
                Some(AttachmentTarget::Object(y))
            );
            let z = test(&mut g, A, Creature);
            if g.attach_object_to_target(src, AttachmentTarget::Object(z)) {
                sba(&mut g);
            }
            assert_ne!(
                g.object(src).unwrap().attached_to,
                Some(AttachmentTarget::Object(z))
            );
            assert!(g.battlefield.contains(&src));
        }
        10412 | 9252 => {
            if c.id == 9252 {
                let cmd = place(&mut g, &named("Kamahl, Fist of Krosa"), A, Zone::Command);
                g.set_as_commander(cmd, A);
                put(&mut g, "Forest");
            }
            activate(&mut g, src, 1, None);
            if c.id == 9252 {
                stats(&g, src, 6, 6);
                sickness(&mut g, src, true);
            } else {
                stats(&g, src, 4, 4);
                let (co, _) = declare(&mut g, src);
                g.combat = Some(co);
                assert!(!g.is_tapped(src));
                tap(&mut g, src);
                assert!(ironsmith::combat_state::is_attacking(
                    g.combat.as_ref().unwrap(),
                    src
                ));
            }
        }
        24877 | 35420 | 37438 | 66092 => {
            let x = put(&mut g, "Swamp");
            let y = put(&mut g, "Island");
            if c.id == 24877 {
                let s = put(&mut g, "Kamahl, Fist of Krosa");
                activate(&mut g, s, 0, Some(x));
            } else if c.id != 37438 {
                put(&mut g, "Kormus Bell");
            }
            g.refresh_continuous_state().unwrap();
            assert!(g.current_has_card_type(x, Land));
            assert!(!g.current_is_creature(y));
            let n = if c.id == 24877 { 3 } else { 1 };
            stats(&g, x, n, n);
            if c.id == 35420 {
                let z = test(&mut g, A, Creature);
                for v in [x, z] {
                    let ev = TriggerEvent::new_with_provenance(
                        DamageEvent::with_cause(
                            v,
                            DamageTarget::Player(B),
                            2,
                            true,
                            EventCause::combat_damage(v),
                        ),
                        Default::default(),
                    );
                    assert_eq!(
                        ironsmith::check_triggers(&g, &ev)
                            .iter()
                            .filter(|e| e.source == src)
                            .count(),
                        usize::from(v == x)
                    );
                }
            } else if c.id == 66092 {
                g.mark_damage(x, 3);
                sba(&mut g);
                assert!(g.battlefield.contains(&x));
                let d = place(&mut g, &named("Stone Rain"), A, Zone::Stack);
                g.push_to_stack(StackEntry::new(d, A).with_targets(vec![Target::Object(x)]));
                solve(&mut g);
                assert!(g.battlefield.contains(&x));
                g.add_counters(x, CounterType::MinusOneMinusOne, 1).unwrap();
                sba(&mut g);
                assert!(!g.battlefield.contains(&x));
            } else if c.id == 37438 {
                put(&mut g, "Glorious Anthem");
                g.refresh_continuous_state().unwrap();
                stats(&g, x, 2, 2);
                g.remove_summoning_sickness(x);
                tap(&mut g, x);
                assert_eq!(g.player(A).unwrap().mana_pool.black, 1);
            }
        }
        26262 => {
            let x = put(&mut g, "Plains");
            attach(&mut g, src, x);
            for n in 1..=3 {
                activate(&mut g, src, 0, None);
                stats(&g, x, 2, 5);
                let ev = TriggerEvent::new_with_provenance(
                    DamageEvent::with_cause(
                        x,
                        DamageTarget::Player(B),
                        2,
                        true,
                        EventCause::combat_damage(x),
                    ),
                    Default::default(),
                );
                let mut q = TriggerQueue::new();
                for t in ironsmith::check_triggers(&g, &ev) {
                    q.add(t);
                }
                assert_eq!(q.entries.len(), n);
                if n == 3 {
                    stack(&mut g, q);
                    for _ in 0..3 {
                        solve(&mut g)
                    }
                    assert_eq!(g.player(A).unwrap().life, 26);
                }
            }
        }
        30053 => {
            let a = ironsmith::compute_legal_actions(&g, A)
                .unwrap()
                .into_iter()
                .find(|a| matches!(a,LegalAction::ActivateAbility{source,..} if *source==src))
                .unwrap();
            let mut h = g.clone();
            test(&mut h, A, Creature);
            assert!(
                !ironsmith::compute_legal_actions(&h, A)
                    .unwrap()
                    .contains(&a)
            );
            stage(&mut g, src, false, 0, vec![]);
            test(&mut g, A, Creature);
            solve(&mut g);
            stats(&g, src, 4, 4);
            assert!(!g.current_has_subtype(src, Subtype::Equipment));
        }
        35849 | 38719 | 37457 | 45583 => {
            let x = put(&mut g, "Snow-Covered Mountain");
            if c.id == 38719 {
                g.push_to_stack(StackEntry::new(src, A));
                solve(&mut g);
            } else {
                activate(&mut g, src, 0, Some(x));
            }
            let n = if matches!(c.id, 35849 | 38719) { 1 } else { 4 };
            stats(&g, x, n, n);
            assert!(
                g.current_has_card_type(x, Land)
                    && g.current_has_supertype(x, Supertype::Basic)
                    && g.current_has_supertype(x, Supertype::Snow)
                    && g.current_has_subtype(x, Subtype::Mountain)
            );
            sickness(&mut g, x, true);
            tap(&mut g, x);
            assert_eq!(g.player(A).unwrap().mana_pool.red, 1);
        }
        38736 | 38737 => {
            let forest = c.id == 38736;
            let watcher = put(
                &mut g,
                if forest {
                    "Soul Warden"
                } else {
                    "Tireless Tracker"
                },
            );
            let d = if forest {
                named("Forest")
            } else {
                CardDefinitionBuilder::new(CardId::new(), "Saproling")
                    .card_types(vec![Creature])
                    .subtypes(vec![Subtype::Saproling])
                    .power_toughness(PowerToughness::fixed(1, 1))
                    .build()
            };
            let x = enter(&mut g, &d, A);
            triggers(&mut g, watcher, 1);
            solve(&mut g);
            stats(&g, x, 1, 1);
            assert!(g.current_has_card_type(x, Land) && g.current_has_subtype(x, Subtype::Forest));
            if forest {
                assert_eq!(g.player(A).unwrap().life, 21);
                assert!(!mana(&g, x));
            }
        }
        42753 | 75899 => {
            let x = put(&mut g, "Forest");
            stage(&mut g, src, false, 0, vec![Target::Object(x)]);
            g.move_object_by_effect(src, Zone::Graveyard).unwrap();
            solve(&mut g);
            for _ in 0..2 {
                tick(&mut g);
                let n = if c.id == 42753 { 3 } else { 4 };
                stats(&g, x, n, n);
                assert!(g.current_has_card_type(x, Land));
                assert_eq!(g.current_has_card_type(x, Artifact), n == 3);
            }
        }
        50193 | 50194 => {
            let k = g.object(src).unwrap().stable_id;
            g.move_object_by_effect(src, Zone::Graveyard).unwrap();
            triggers(&mut g, src, 1);
            solve(&mut g);
            let moon = g.find_object_by_stable_id(k).unwrap();
            assert!(g.battlefield.contains(&moon) && g.is_tapped(moon));
            assert!(g.current_has_card_type(moon, Land) && !g.current_is_creature(moon));
            assert!(g.current_has_supertype(moon, Supertype::Legendary));
            assert_eq!(g.current_name(moon).as_deref(), Some("Moon"));
            let y = place(&mut g, &c.def, A, BF);
            sba(&mut g);
            assert!(g.battlefield.contains(&moon) && g.battlefield.contains(&y));
        }
        64773 => {
            let x = put(&mut g, "Forest");
            g.push_to_stack(StackEntry::new(src, A));
            solve(&mut g);
            stats(&g, x, 2, 2);
            tick(&mut g);
            stats(&g, x, 2, 2);
            g.tap(x);
            tick(&mut g);
            assert!(!g.current_is_creature(x) && !g.is_tapped(x));
        }
        67696 | 67697 => {
            let x = put(&mut g, "Forest");
            activate(&mut g, src, 0, None);
            stats(&g, x, 2, 3);
            if c.id == 67696 {
                change(&mut g, x, Modification::SetSubtypes(vec![Subtype::Island]));
                assert!(!g.current_has_subtype(x, Subtype::Forest));
                stats(&g, x, 2, 3);
            } else {
                let y = put(&mut g, "Kamahl, Fist of Krosa");
                activate(&mut g, y, 0, Some(x));
                stats(&g, x, 1, 1);
            }
            clean(&mut g);
            assert!(!g.current_is_creature(x));
        }
        _ => unreachable!(),
    }
}
fn production(c: &Case) {
    // Run the nonzero storage counter control before the historical claim.
    for alt in [c.id == 47494, c.id != 47494] {
        let mut g = game();
        match c.id {
            8400 => {
                let x = put(&mut g, if alt { "Wastes" } else { "Island" });
                g.tap(x);
                spell(&mut g, c, vec![Target::Object(x)]);
                assert_eq!(
                    validate_stack_entry_targets(&g, g.stack.last().unwrap())
                        .unwrap()
                        .2,
                    !alt
                );
                if alt {
                    solve(&mut g);
                    assert!(!g.battlefield.contains(&x));
                }
            }
            3533 => {
                let x = place(&mut g, &c.def, A, BF);
                g.remove_summoning_sickness(x);
                place(&mut g, &named("Forest"), A, Zone::Graveyard);
                if alt {
                    tap(&mut g, x)
                } else {
                    let s = place(&mut g, &named("Twiddle"), A, Zone::Stack);
                    g.push_to_stack(StackEntry::new(s, A).with_targets(vec![Target::Object(x)]));
                    solve(&mut g);
                    assert!(g.is_tapped(x));
                }
                triggers(&mut g, x, 1);
                solve(&mut g);
                assert_eq!(g.counter_count(x, CounterType::Oil), 1);
            }
            9248 => {
                let x = place(&mut g, &c.def, A, BF);
                let y = put(&mut g, "Wastes");
                if alt {
                    let aura = put(&mut g, "Spreading Seas");
                    attach(&mut g, aura, y);
                }
                tap(&mut g, x);
                let p = &g.player(A).unwrap().mana_pool;
                assert_eq!(p.total(), 1);
                assert_eq!(p.blue, if alt { 1 } else { 0 });
            }
            11542 | 47494 => {
                let x = if c.id == 11542 {
                    place(&mut g, &c.def, A, BF)
                } else {
                    place(&mut g, &c.def, A, BF);
                    put(&mut g, "City of Shadows")
                };
                if c.id == 11542 {
                    let a = put(&mut g, "Fertile Ground");
                    attach(&mut g, a, x);
                }
                if alt {
                    g.add_counters(x, CounterType::Storage, 1).unwrap();
                }
                use_mana(&mut g, x);
                assert_eq!(
                    g.player(A).unwrap().mana_pool.total(),
                    if alt { 2 } else { 0 }
                );
                if c.id == 47494 {
                    if alt {
                        assert_eq!(g.player(A).unwrap().life, 19, "nonzero output control");
                        continue;
                    }
                    assert_eq!(
                        g.player(A).unwrap().life,
                        20,
                        "CR 106.12a and r11542 supersede the historical zero-mana trigger"
                    );
                }
            }
            15560 => {
                let x = put(&mut g, "Forest");
                let a = place(&mut g, &c.def, if alt { B } else { A }, BF);
                attach(&mut g, a, x);
                use_mana(&mut g, x);
                assert_eq!(g.player(A).unwrap().mana_pool.total(), 3);
                assert_eq!(g.player(B).unwrap().mana_pool.total(), 0);
            }
            16711 => {
                let x = put(&mut g, "Plains");
                let y = place(&mut g, &named("Forest"), B, BF);
                if alt {
                    tap(&mut g, x);
                } else {
                    g.tap(x);
                }
                place(&mut g, &c.def, A, BF);
                at(&mut g, Step::End);
                solve(&mut g);
                assert_eq!(g.battlefield.contains(&x), !alt);
                assert!(g.battlefield.contains(&y));
                assert_eq!(g.player(A).unwrap().life, if alt { 18 } else { 20 });
            }
            21695 => {
                spell(&mut g, c, vec![]);
                solve(&mut g);
                let x = g.battlefield[0];
                assert_eq!(g.counter_count(x, CounterType::Charge), 0);
                if alt {
                    g.add_counters(x, CounterType::Charge, 2).unwrap();
                }
                tap(&mut g, x);
                assert_eq!(
                    g.player(A).unwrap().mana_pool.total(),
                    if alt { 2 } else { 0 }
                );
            }
            24880 | 24881 => {
                place(&mut g, &c.def, A, BF);
                let x = put(
                    &mut g,
                    if alt {
                        "Sol Ring"
                    } else if c.id == 24880 {
                        "Wastes"
                    } else {
                        "Island"
                    },
                );
                use_mana(&mut g, x);
                assert_eq!(
                    g.player(A).unwrap().mana_pool.colorless,
                    if alt {
                        3
                    } else if c.id == 24880 {
                        2
                    } else {
                        0
                    }
                );
                if !alt && c.id == 24881 {
                    let y = put(&mut g, "Wastes");
                    g.tap(y);
                    assert!(pend(&mut g).entries.is_empty());
                }
            }
            43790 => {
                let watch = put(&mut g, "Reckless Fireweaver");
                if alt {
                    place(&mut g, &named("Forest"), A, Zone::Hand);
                }
                spell(&mut g, c, vec![]);
                let k = g
                    .object(g.stack.last().unwrap().object_id)
                    .unwrap()
                    .stable_id;
                solve(&mut g);
                let x = g.find_object_by_stable_id(k).unwrap();
                assert_eq!(g.battlefield.contains(&x), alt);
                triggers(&mut g, watch, usize::from(alt));
                assert_eq!(mana(&g, x), alt);
            }
            51379 => {
                let x = place(&mut g, &c.def, A, BF);
                place(&mut g, &named(if alt { "Island" } else { "Wastes" }), B, BF);
                g.remove_summoning_sickness(x);
                assert!(mana(&g, x));
                tap(&mut g, x);
                let p = &g.player(A).unwrap().mana_pool;
                assert_eq!(p.total(), if alt { 1 } else { 0 });
                assert_eq!(p.blue, if alt { 1 } else { 0 });
            }
            54372 => {
                let x = if alt {
                    play(&mut g, &c.def, &mut First)
                } else {
                    place(&mut g, &c.def, A, BF)
                };
                tap(&mut g, x);
                let p = &g.player(A).unwrap().mana_pool;
                assert_eq!((p.black, p.blue), if alt { (1, 0) } else { (0, 1) });
            }
            74195 => {
                let src = place(&mut g, &c.def, B, BF);
                let x = put(&mut g, "Island");
                let y = put(&mut g, "Forest");
                tap(&mut g, x);
                triggers(&mut g, src, 1);
                assert!(!g.is_tapped(y));
                if alt {
                    tap(&mut g, y);
                }
                solve(&mut g);
                assert!(g.is_tapped(y));
                assert_eq!(
                    g.player(A).unwrap().mana_pool.total(),
                    if alt { 2 } else { 1 }
                );
                g.empty_mana_pools().unwrap();
                assert_eq!(g.player(A).unwrap().mana_pool.total(), 0);
            }
            74257 => {
                let x = place(&mut g, &c.def, A, BF);
                g.remove_summoning_sickness(x);
                if alt {
                    tick(&mut g);
                    g.turn.priority_player = Some(A);
                }
                g.refresh_continuous_state().unwrap();
                assert_eq!(g.current_is_creature(x), alt);
                tap(&mut g, x);
                assert_eq!(g.player(A).unwrap().mana_pool.colorless, 1);
            }
            76703 => {
                place(&mut g, &c.def, A, BF);
                let x = put(
                    &mut g,
                    if alt {
                        "Simic Growth Chamber"
                    } else {
                        "Azorius Chancery"
                    },
                );
                use_mana(&mut g, x);
                let p = &g.player(A).unwrap().mana_pool;
                assert_eq!(p.total(), 3);
                let other = if alt { p.green } else { p.white };
                assert!(matches!((p.blue, other), (1, 2) | (2, 1)));
            }
            37910 => {
                put(&mut g, "Mana Flare");
                put(&mut g, "Swamp");
                let x = place(&mut g, &c.def, A, BF);
                let a = ironsmith::compute_legal_actions(&g, A)
                    .unwrap()
                    .into_iter()
                    .filter(
                        |a| matches!(a,LegalAction::ActivateManaAbility{source,..} if *source==x),
                    )
                    .nth(usize::from(alt))
                    .unwrap();
                super::myriad::act(&mut g, A, a, &mut First).unwrap();
                assert_eq!(
                    g.player(A).unwrap().mana_pool.black,
                    if alt { 5 } else { 2 }
                );
            }
            43822 => {
                let src = place(&mut g, &c.def, A, BF);
                let x = put(&mut g, "Island");
                activate(&mut g, src, 2, None);
                let draw = |g: &GameState| {
                    ironsmith::compute_legal_actions(g, A)
                        .unwrap()
                        .iter()
                        .any(|a| matches!(a,LegalAction::ActivateAbility{source,..} if *source==x))
                };
                assert!(draw(&g) && mana(&g, x));
                if alt {
                    tap(&mut g, x);
                } else {
                    g.tap(x);
                }
                assert!(!draw(&g) && !mana(&g, x));
            }
            62145 => {
                let src = place(&mut g, &c.def, A, BF);
                let x = put(&mut g, if alt { "Forest" } else { "Maze of Ith" });
                let i = abilities(&g, src)[0];
                perform_activate_mana_ability(&mut g, A, src, i, &mut First).unwrap();
                assert!(!g.battlefield.contains(&x));
                assert_eq!(
                    g.player(A).unwrap().mana_pool.total(),
                    if alt { 1 } else { 0 }
                );
            }
            71303 => {
                let x = place(&mut g, &c.def, A, BF);
                let k = g.object(x).unwrap().stable_id;
                tap(&mut g, x);
                if alt {
                    g.add_counters(x, CounterType::Stun, 1).unwrap();
                }
                tick(&mut g);
                assert!(g.battlefield.contains(&x));
                tick(&mut g);
                let z = g.find_object_by_stable_id(k).unwrap();
                assert!(g.player(A).unwrap().hand.contains(&z));
            }
            _ => unreachable!(),
        }
    }
}
fn exile(c: &Case) {
    let mut g = game();
    let name = if c.id == 61902 {
        "Stalking Stones"
    } else {
        "Forest"
    };
    let x = put(&mut g, name);
    if c.id == 61902 {
        activate(&mut g, x, 1, None);
        assert!(g.current_has_card_type(x, Artifact));
    } else {
        let a = put(&mut g, "Kamahl, Fist of Krosa");
        activate(&mut g, a, 0, Some(x));
    }
    assert!(g.current_is_creature(x));
    let mut ids = vec![x];
    let mut other = vec![];
    for z in [Zone::Library, Zone::Hand, Zone::Graveyard] {
        ids.push(place(&mut g, &named(name), A, z));
        other.push(place(&mut g, &named("Snow-Covered Forest"), A, z));
    }
    let keys: Vec<_> = ids
        .iter()
        .map(|&v| g.object(v).unwrap().stable_id)
        .collect();
    spell(&mut g, c, vec![Target::Object(x)]);
    assert!(
        !validate_stack_entry_targets(&g, g.stack.last().unwrap())
            .unwrap()
            .2
    );
    solve(&mut g);
    for k in keys {
        let v = g.find_object_by_stable_id(k).unwrap();
        assert_eq!(g.object(v).unwrap().zone, Zone::Exile);
    }
    for v in other {
        assert_ne!(g.object(v).unwrap().zone, Zone::Exile);
    }
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "animate" => animate(c),
        "mana" | "historical:zero" => production(c),
        "exile" => exile(c),
        _ => unreachable!(),
    }
}
