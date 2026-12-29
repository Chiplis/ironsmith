//! Phasing preserves object identity and does not create zone changes.
use super::*;
use ironsmith::{
    AbilityKind, AttackTarget, AttackerInfo, ChooseSpec, Color, CombatState, Effect, LegalAction,
    ObjectFilter, StackEntry, Step, Subtype, Target, TriggerQueue, Until,
    continuous::{ContinuousEffect, EffectTarget, Modification},
    decision::SelectFirstDecisionMaker as First,
    events::ZoneChangeEvent,
    game_loop::{
        compute_legal_targets, put_triggers_on_stack_with_dm, resolve_stack_entry_with,
        try_drain_pending_trigger_events,
    },
    object::AttachmentTarget,
    turn::execute_untap_step,
};
const BF: Zone = Zone::Battlefield;
fn resolve(g: &mut GameState) {
    resolve_stack_entry_with(g, &mut First)
        .unwrap()
        .expect_complete();
}
fn push(g: &mut GameState, e: StackEntry) {
    g.push_to_stack(e);
    resolve(g)
}
fn ability(g: &GameState, id: ObjectId, trigger: bool, n: usize) -> StackEntry {
    let o = g.object(id).unwrap();
    let (i, effects) = o
        .abilities
        .iter()
        .enumerate()
        .filter_map(|(i, a)| match &a.kind {
            AbilityKind::Triggered(t) if trigger => Some((i, t.effects.clone())),
            AbilityKind::Activated(t) if !trigger => Some((i, t.effects.clone())),
            _ => None,
        })
        .nth(n)
        .expect("printed instruction");
    StackEntry::ability(id, A, effects)
        .with_ability_index(i)
        .with_source_info(o.stable_id, o.name.to_string())
}
fn body() -> CardDefinition {
    CardDefinitionBuilder::new(CardId::new(), "Test creature")
        .card_types(vec![CardType::Creature])
        .power_toughness(PowerToughness::fixed(3, 5))
        .with_tap_ability(vec![Effect::gain_life(1)])
        .build()
}
fn source(g: &mut GameState, p: PlayerId) -> ObjectId {
    g.create_object_from_definition(&body(), p, Zone::Battlefield)
}
fn untap(g: &mut GameState, p: PlayerId) {
    for _ in 0..4 {
        g.next_turn();
        if g.turn.active_player == p {
            break;
        }
    }
    assert_eq!(g.turn.active_player, p);
    g.turn.phase = Phase::Beginning;
    g.turn.step = Some(Step::Untap);
    execute_untap_step(g);
}
fn targetable(g: &GameState, id: ObjectId, p: PlayerId) -> bool {
    compute_legal_targets(
        g,
        &ChooseSpec::target(ChooseSpec::Object(ObjectFilter::creature())),
        p,
        None,
    )
    .contains(&Target::Object(id))
}

fn no_zoning(g: &mut GameState, id: ObjectId) {
    for e in g.take_pending_trigger_events() {
        if let Some(change) = e.downcast::<ZoneChangeEvent>() {
            assert!(!change.objects.contains(&id) && !change.result_objects.contains(&id));
        }
    }
}

fn real(g: &mut GameState, n: &str, p: PlayerId, z: Zone) -> ObjectId {
    let d = subject(&json!({"route":n.to_lowercase().replace(' ',"-"),"faces":[n]})).remove(0);
    g.create_object_from_definition(&d, p, z)
}
fn put(g: &mut GameState, c: &Case, p: PlayerId) -> ObjectId {
    for d in &c.faces {
        g.register_linked_face_definition(d);
    }
    g.create_object_from_definition(&c.def, p, BF)
}
fn refresh(g: &mut GameState) {
    g.refresh_continuous_state().unwrap();
    g.update_cant_effects();
}
fn pending(g: &mut GameState, s: ObjectId, n: usize) {
    let mut q = TriggerQueue::new();
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    q.entries.retain(|e| e.source == s);
    assert_eq!(q.entries.len(), n);
    put_triggers_on_stack_with_dm(g, &mut q, &mut First).unwrap();
}
fn quiet(c: &Case) {
    let mut g = game();
    let s = put(&mut g, c, A);
    let x = match c.id {
        1704 => {
            g.set_chosen_color(s, Color::Blue);
            s
        }
        48878 => s,
        22257 => {
            source(&mut g, A);
            source(&mut g, B)
        }
        49716 => {
            source(&mut g, A);
            source(&mut g, A);
            source(&mut g, B)
        }
        63663 => {
            let d = CardDefinitionBuilder::new(CardId::new(), "Spirit")
                .card_types(vec![CardType::Creature])
                .subtypes(vec![Subtype::Djinn])
                .power_toughness(PowerToughness::fixed(3, 3))
                .build();
            g.create_object_from_definition(&d, B, BF)
        }
        _ => source(&mut g, B),
    };
    g.untap(x);
    g.take_pending_trigger_events();
    g.phase_out(x);
    assert!(g.is_phased_out(x));
    g.phase_in(x);
    assert!(!g.is_phased_out(x));
    pending(&mut g, s, 0);
    assert!(!g.is_tapped(x));
    if c.id == 1704 {
        assert_eq!(g.chosen_color(x), Some(Color::Blue));
    }
    if c.id == 2389 {
        let src = source(&mut g, A);
        push(
            &mut g,
            StackEntry::ability(
                src,
                A,
                vec![Effect::gain_control_with_duration(
                    ChooseSpec::SpecificObject(x),
                    Until::EndOfTurn,
                )],
            ),
        );
        assert_eq!(g.current_controller(x), Some(A));
        pending(&mut g, s, 0);
    }
}
fn watch(c: &Case) {
    let mut g = game();
    let s = put(&mut g, c, A);
    match c.id {
        21107 => {
            let d = CardDefinitionBuilder::new(CardId::new(), "Relic")
                .card_types(vec![CardType::Artifact, CardType::Creature])
                .power_toughness(PowerToughness::fixed(1, 1))
                .build();
            let x = g.create_object_from_definition(&d, B, BF);
            let y = source(&mut g, B);
            source(&mut g, A);
            let e = ability(&g, s, true, 0).with_targets(vec![Target::Player(B)]);
            push(&mut g, e);
            assert!(g.is_phased_out(x));
            assert!(!g.is_phased_out(y));
        }
        21258 => {
            assert!(g.can_phase_out(s));
            let e = ability(&g, s, false, 0);
            push(&mut g, e);
            refresh(&mut g);
            assert!(!g.can_phase_out(s));
            g.phase_out(s);
            assert!(!g.is_phased_out(s));
        }
        36870 => {
            let d = CardDefinitionBuilder::new(CardId::new(), "Spirit")
                .card_types(vec![CardType::Creature])
                .subtypes(vec![Subtype::Spirit])
                .power_toughness(PowerToughness::fixed(3, 3))
                .build();
            let x = g.create_object_from_definition(&d, A, BF);
            let y = source(&mut g, A);
            g.phase_out_simultaneously(&[x, y, s]);
            g.take_pending_trigger_events();
            g.phase_in_simultaneously(&[x, y, s]);
            pending(&mut g, s, 2);
        }
        58586 | 58587 => {
            if c.id == 58586 {
                g.phase_out(s);
                g.phase_in(s);
                pending(&mut g, s, 1);
                resolve(&mut g);
                assert!(g.is_phased_out(s));
            } else {
                let t = put(&mut g, c, A);
                let y = source(&mut g, B);
                g.phase_out_simultaneously(&[s, t]);
                g.take_pending_trigger_events();
                g.phase_in_simultaneously(&[s, t]);
                let mut q = TriggerQueue::new();
                try_drain_pending_trigger_events(&mut g, &mut q).unwrap();
                assert_eq!(q.entries.len(), 2);
                struct Pick(ObjectId);
                impl ironsmith::DecisionMaker for Pick {
                    fn decide_targets(
                        &mut self,
                        _: &GameState,
                        _: &ironsmith::decisions::context::TargetsContext,
                    ) -> Vec<Target> {
                        vec![Target::Object(self.0)]
                    }
                }
                put_triggers_on_stack_with_dm(&mut g, &mut q, &mut Pick(y)).unwrap();
                resolve(&mut g);
                resolve(&mut g);
                assert!(g.is_phased_out(y) && !g.is_phased_out(s) && !g.is_phased_out(t));
            }
        }
        65584 => {
            real(&mut g, "Forest", A, Zone::Library);
            g.phase_out(s);
            pending(&mut g, s, 1);
            resolve(&mut g);
            assert_eq!(g.player(A).unwrap().hand.len(), 0);
            g.phase_in(s);
            pending(&mut g, s, 1);
            resolve(&mut g);
            assert_eq!(g.player(A).unwrap().hand.len(), 1);
        }
        67613 => {
            let x = source(&mut g, A);
            let mut h = g.clone();
            h.phase_out(x);
            pending(&mut h, s, 1);
            resolve(&mut h);
            assert_eq!(h.counter_count(s, ironsmith::CounterType::Time), 1);
            // The historical ruling says this won't trigger, but CR
            // 603.10b requires looking back before both permanents phase
            // out. The absent source cannot receive a counter (702.26b).
            g.phase_out_simultaneously(&[s, x]);
            pending(&mut g, s, 1);
            resolve(&mut g);
            assert!(g.is_phased_out(s));
            g.phase_in(s);
            assert_eq!(g.counter_count(s, ironsmith::CounterType::Time), 0);
        }
        _ => unreachable!(),
    }
}
fn ready(g: &mut GameState, x: ObjectId, p: PlayerId) {
    g.turn.phase = Phase::FirstMain;
    g.turn.step = None;
    g.turn.priority_player = Some(p);
    assert!(!g.is_phased_out(x) && !g.is_summoning_sick(x));
    assert!(ironsmith::can_attack(g.object(x).unwrap(), g));
    assert!(
        ironsmith::compute_legal_actions(g, p)
            .unwrap()
            .iter()
            .any(|a| matches!(a,LegalAction::ActivateAbility{source,..}if *source==x))
    );
}
fn hold(c: &Case) {
    let mut g = game();
    let s = put(&mut g, c, A);
    refresh(&mut g);
    let x = source(&mut g, B);
    match c.id {
        17268 | 17271 => {
            let y = source(&mut g, A);
            g.phase_out_simultaneously(&[x, y]);
            untap(&mut g, B);
            assert!(g.is_phased_out(x));
            untap(&mut g, A);
            assert!(g.is_phased_out(y));
            g.phase_out(s);
            refresh(&mut g);
            untap(&mut g, B);
            assert!(!g.is_phased_out(x));
            untap(&mut g, A);
            assert!(!g.is_phased_out(s) && !g.is_phased_out(y));
        }
        17269 => {
            let z = real(&mut g, "Oubliette", A, BF);
            let e = ability(&g, z, true, 0).with_targets(vec![Target::Object(x)]);
            push(&mut g, e);
            assert!(g.is_phased_out(x));
            g.move_object_by_effect(z, Zone::Exile).unwrap();
            pending(&mut g, z, 0);
            assert!(g.is_phased_out(x));
            g.move_object_by_effect(s, Zone::Exile).unwrap();
            refresh(&mut g);
            untap(&mut g, B);
            assert!(g.is_phased_out(x));
        }
        23403 | 67355 | 67356 => {
            g.add_counters(x, CounterType::Fate, 2).unwrap();
            let e = ability(&g, s, true, 0).with_targets(vec![Target::Object(x)]);
            push(&mut g, e);
            refresh(&mut g);
            assert!(g.is_phased_out(x));
            untap(&mut g, B);
            assert!(g.is_phased_out(x));
            if c.id == 23403 {
                g.release_visit_roll_phase_out_holds(A, 5);
                assert!(g.is_phased_out(x));
                g.release_visit_roll_phase_out_holds(A, 3);
            } else {
                g.move_object_by_effect(s, Zone::Exile).unwrap();
                refresh(&mut g);
                assert!(g.is_phased_out(x));
                untap(&mut g, B);
                ready(&mut g, x, B);
            }
            assert!(!g.is_phased_out(x));
            assert_eq!(g.counter_count(x, CounterType::Fate), 2);
        }
        47364 | 67240 | 67246 => {
            let y = real(&mut g, "Stonybrook Schoolmaster", A, BF);
            if c.id != 47364 {
                g.tap(y);
                g.take_pending_trigger_events();
            }
            let e = ability(&g, s, c.id == 47364, 0).with_targets(vec![Target::Object(y)]);
            if c.id == 67246 {
                g.move_object_by_effect(s, Zone::Exile).unwrap();
            }
            push(&mut g, e);
            if c.id == 67246 {
                assert!(!g.is_tapped(y) && !g.is_phased_out(y));
                return;
            }
            assert!(g.is_phased_out(y));
            g.move_object_by_effect(s, Zone::Exile).unwrap();
            pending(&mut g, y, 0);
            assert!(!g.is_phased_out(y));
            if c.id == 47364 {
                assert!(g.is_tapped(y));
            }
        }
        _ => unreachable!(),
    }
}
fn phase(c: &Case) {
    let mut g = game();
    let borrowed = matches!(c.id, 6934 | 17598 | 31578 | 53162);
    let enemy = matches!(c.id, 17598 | 65665 | 65680);
    let owner = if enemy == borrowed { A } else { B };
    let player = if enemy { B } else { A };
    let self_phase = matches!(
        c.id,
        6931 | 6934 | 31575..=31582 | 35772 | 35775 | 53159 | 53162
    );
    let s = match c.id {
        11776 | 17598 | 40844 => g.create_object_from_definition(&c.def, A, Zone::Stack),
        70614 | 70618 => {
            let id = g.create_object_from_definition(&c.def, A, Zone::Stack);
            g.move_object_by_effect(id, BF).unwrap()
        }
        35772 | 35775 => {
            let id = g.create_object_from_definition(&c.def, A, Zone::Hand);
            g.move_object_by_effect(id, BF).unwrap()
        }
        _ => put(&mut g, c, if self_phase { owner } else { A }),
    };
    if matches!(c.id, 31575..=31582) {
        assert!(g.transform_permanent(s).unwrap());
    }
    let x = if self_phase { s } else { source(&mut g, owner) };
    let y = source(&mut g, B);
    if borrowed {
        let src = source(&mut g, player);
        push(
            &mut g,
            StackEntry::ability(
                src,
                player,
                vec![Effect::gain_control_with_duration(
                    ChooseSpec::SpecificObject(x),
                    Until::EndOfTurn,
                )],
            ),
        );
        assert_eq!(g.current_controller(x), Some(player));
    }
    let expire = matches!(c.id, 6931 | 17264 | 23398 | 53159);
    if expire {
        g.effect_store.continuous_effects.add_effect(
            ContinuousEffect::new(
                x,
                A,
                EffectTarget::Specific(y),
                Modification::ModifyPowerToughness {
                    power: 2,
                    toughness: 2,
                },
            )
            .until(Until::YouStopControllingThis),
        );
        refresh(&mut g);
        assert_eq!(g.calculated_power(y), Some(5));
    }
    let aura = if c.id == 35772 {
        let a = real(&mut g, "Confiscate", A, BF);
        assert!(g.attach_object_to_target(a, AttachmentTarget::Object(x)));
        Some(a)
    } else {
        None
    };
    let held = if c.id == 31581 {
        let id = real(&mut g, "Savannah Lions", A, Zone::Exile);
        g.add_exiled_with_source_link(x, id);
        Some(id)
    } else {
        None
    };
    if c.id == 31577 {
        let mut combat = CombatState::default();
        combat.attackers.push(AttackerInfo {
            creature: x,
            target: AttackTarget::Player(B),
        });
        g.combat = Some(combat);
    }
    if c.id == 31582 {
        assert!(targetable(&g, x, B));
    }
    let entries = g.take_pending_trigger_events();
    let t = vec![Target::Object(x)];
    match c.id {
        17264 => {
            struct KeepRecipient(ObjectId);
            impl ironsmith::DecisionMaker for KeepRecipient {
                fn decide_objects(
                    &mut self,
                    _: &GameState,
                    c: &ironsmith::decisions::context::SelectObjectsContext,
                ) -> Vec<ObjectId> {
                    if c.candidates.iter().any(|v| v.id == self.0 && v.legal) {
                        vec![self.0]
                    } else {
                        vec![]
                    }
                }
            }
            let e = ability(&g, s, true, 0);
            g.push_to_stack(e);
            resolve_stack_entry_with(&mut g, &mut KeepRecipient(y))
                .unwrap()
                .expect_complete();
            assert!(!g.is_phased_out(y));
        }
        11776 | 17598 | 40844 => {
            g.object_mut(s).unwrap().x_value = Some(1);
            push(&mut g, StackEntry::new(s, A).with_x(1).with_targets(t));
        }
        70614 | 70618 => {
            // Retain the real destination identity and snapshot from entry.
            let ev = entries.into_iter().find(|event| {
                event.downcast::<ZoneChangeEvent>().is_some_and(|change| {
                    change.to == BF && change.result_objects.contains(&s)
                })
            }).expect("completed battlefield entry");
            let entry = ability(&g, s, true, 0).with_triggering_event(ev);
            if c.id == 70618 {
                let mut h = g.clone();
                h.move_object_by_effect(x, Zone::Exile).unwrap();
                push(&mut h, entry.clone().with_targets(t));
                assert!(!h.is_phased_out(s));
                push(&mut g, entry);
                assert!(g.is_phased_out(s));
                assert!(!g.is_phased_out(x));
                return;
            }
            push(&mut g, entry.with_targets(t));
        }
        _ => {
            let trig = matches!(c.id, 23398 | 35772 | 35775 | 53159 | 53162);
            let i = match c.id {
                65665 => 1,
                65680 => 2,
                _ => 0,
            };
            let targets = match c.id {
                65680 => vec![Target::Player(B)],
                53159 | 53162 => vec![Target::Object(y)],
                _ if self_phase => vec![],
                _ => t,
            };
            let e = ability(&g, s, trig, i).with_targets(targets);
            push(&mut g, e);
        }
    }
    refresh(&mut g);
    assert!(g.is_phased_out(x));
    if let Some(a) = aura {
        assert!(g.is_phased_out(a));
    }
    if c.id == 31577 {
        assert!(g.combat.as_ref().unwrap().attackers.is_empty());
    }
    if c.id == 31582 {
        assert!(!targetable(&g, x, B));
    }
    if c.id == 70614 {
        assert!(g.is_phased_out(s));
    }
    no_zoning(&mut g, x);
    if borrowed {
        g.effect_store.continuous_effects.cleanup_end_of_turn();
        refresh(&mut g);
    }
    if c.id == 17264 {
        g.move_object_by_effect(s, Zone::Exile).unwrap();
        refresh(&mut g);
    }
    if c.id == 23398 {
        g.release_visit_roll_phase_out_holds(A, 2);
    }
    if c.id == 65680 {
        for _ in 0..3 {
            g.turn.phase = Phase::Ending;
            g.turn.step = Some(Step::Cleanup);
            ironsmith::turn::execute_cleanup_step(&mut g);
            g.next_turn();
        }
    }
    untap(&mut g, player);
    assert!(!g.is_phased_out(x));
    assert_eq!(g.current_controller(x), Some(owner));
    no_zoning(&mut g, x);
    if expire {
        assert_eq!(g.calculated_power(y), Some(3));
    }
    if let Some(a) = aura {
        assert!(!g.is_phased_out(a));
        assert_eq!(
            g.object(a).unwrap().attached_to,
            Some(AttachmentTarget::Object(x))
        );
    }
    if let Some(link) = held {
        assert!(g.get_exiled_with_source_links(x).contains(&link));
    }
    if c.id == 31580 {
        assert_eq!(g.current_name(x).as_deref(), Some("Creeping Inn"));
    }
    if c.id == 31575 {
        assert!(ironsmith::can_attack(g.object(x).unwrap(), &g));
    }
    if matches!(c.id, 65665 | 65680) {
        ready(&mut g, x, player);
    }
    if c.id == 35775 {
        g.turn.phase = Phase::Ending;
        g.turn.step = Some(Step::End);
        let mut q = TriggerQueue::new();
        ironsmith::generate_and_queue_step_triggers(&mut g, &mut q);
        assert!(!q.entries.iter().any(|e| e.source == x));
    }
}
fn transform(c: &Case) {
    let mut g = game();
    let x = put(&mut g, c, A);
    match c.id {
        20144 | 73829 => {
            let y = source(&mut g, B);
            let (a, b) = if c.id == 20144 { (x, y) } else { (y, x) };
            let mut combat = CombatState::default();
            combat.attackers.push(AttackerInfo {
                creature: a,
                target: AttackTarget::Player(if a == x { B } else { A }),
            });
            combat.blockers.insert(a, vec![b]);
            g.combat = Some(combat);
            assert!(g.transform_permanent(x).unwrap());
            assert_eq!(g.combat.as_ref().unwrap().blockers.get(&a), Some(&vec![b]));
        }
        26100 => {
            g.set_summoning_sick(x);
            assert!(ironsmith::can_attack(g.object(x).unwrap(), &g));
            assert!(g.transform_permanent(x).unwrap());
            assert!(!ironsmith::can_attack(g.object(x).unwrap(), &g));
        }
        26101 => {
            let sources = [x, put(&mut g, c, A), put(&mut g, c, A)];
            for s in sources {
                assert!(g.transform_permanent(s).unwrap());
            }
            g.take_pending_trigger_events();
            let h = g.create_object_from_definition(&c.def, A, Zone::Hand);
            let y = g.move_object_by_effect(h, BF).unwrap();
            let mut q = TriggerQueue::new();
            try_drain_pending_trigger_events(&mut g, &mut q).unwrap();
            assert_eq!(q.entries.len(), 3);
            put_triggers_on_stack_with_dm(&mut g, &mut q, &mut First).unwrap();
            for count in 1..=3 {
                resolve(&mut g);
                assert_eq!(
                    g.transform_count(y),
                    count,
                    "source transform counts {:?}",
                    sources.map(|source| g.transform_count(source))
                );
            }
        }
        44829 => {
            let y = source(&mut g, A);
            assert!(g.attach_object_to_target(x, AttachmentTarget::Object(y)));
            assert!(g.transform_permanent(x).unwrap());
            assert_eq!(
                g.object(x).unwrap().attached_to,
                Some(AttachmentTarget::Object(y))
            );
            assert_eq!(g.calculated_power(y), Some(6));
        }
        _ => unreachable!(),
    }
}
fn hidden(c: &Case) {
    let mut g = game();
    match c.id {
        24977 | 24978 => {
            let x = source(&mut g, B);
            assert!(g.set_face_down(x));
            assert!(!g.can_player_look_at_face_down_permanent(x, A));
            put(&mut g, c, A);
            refresh(&mut g);
            g.turn.priority_player = Some(B);
            assert!(g.can_player_look_at_face_down_permanent(x, A));
            let y = g.create_object_from_definition(&body(), B, Zone::Stack);
            g.push_to_stack(StackEntry::new(y, B));
            assert!(g.set_face_down(y));
            assert!(!g.can_player_look_at_face_down_permanent(y, A));
            assert_eq!(g.stack.len(), 1);
        }
        27334 | 27335 => {
            for _ in 0..2 {
                real(&mut g, "Forest", A, Zone::Library);
            }
            let s = g.create_object_from_definition(&c.def, A, Zone::Hand);
            if c.id == 27334 {
                let mut h = g.clone();
                let x = source(&mut h, A);
                assert!(h.set_face_down(x));
                let id = h.move_object_by_effect(s, BF).unwrap();
                pending(&mut h, id, 0);
            }
            let id = g.move_object_by_effect(s, BF).unwrap();
            pending(&mut g, id, 1);
            if c.id == 27334 {
                let x = source(&mut g, A);
                assert!(g.set_face_down(x));
                resolve(&mut g);
                assert!(g.battlefield.contains(&id));
                assert_eq!(g.player(A).unwrap().library.len(), 2);
            } else {
                g.move_object_by_effect(id, Zone::Exile).unwrap();
                resolve(&mut g);
                assert!(g.battlefield.iter().any(|&i| g.is_face_down(i)));
            }
        }
        42913 => {
            let x = put(&mut g, c, A);
            let y = real(&mut g, "Serra Angel", B, BF);
            let allowed = |g: &GameState| {
                compute_legal_targets(g, &ChooseSpec::target_permanent(), B, Some(y))
                    .contains(&Target::Object(x))
            };
            assert!(!allowed(&g));
            assert!(g.set_face_down(y));
            assert!(allowed(&g));
        }
        _ => unreachable!(),
    }
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "quiet" => quiet(c),
        "watch" => watch(c),
        "hold" => hold(c),
        "phase" => phase(c),
        "transform" => transform(c),
        "hidden" => hidden(c),
        _ => unreachable!(),
    }
}
