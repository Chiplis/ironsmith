//! Start at resolution. Shared cases exercise the keyword or control-change
//! action independently of the named card's mode, cost or trigger.
use super::*;
use ironsmith::{
    AbilityKind, AttackTarget, AttackerInfo, ChooseSpec, Color, CombatState, Effect, EffectContext,
    ObjectFilter, StackEntry, Step, Subtype, Target, Until,
    continuous::{ContinuousEffect, EffectTarget, Modification},
    decision::SelectFirstDecisionMaker as First,
    effect::OutcomeValue,
    events::ZoneChangeEvent,
    execute_effect,
    game_loop::{compute_legal_targets, resolve_stack_entry_with},
    object::AttachmentTarget,
    static_abilities::StaticAbilityId,
    turn::execute_untap_step,
};

fn source(g: &mut GameState, c: &Case, route: &str) -> ObjectId {
    if matches!(
        c.name.as_str(),
        "Barbed Servitor"
            | "Frantic Scapegoat"
            | "Person of Interest"
            | "U.S.S. Defiant, Mirror Migrant"
    ) {
        return g.create_object_from_definition(&c.def, A, Zone::Stack);
    }
    let zone = match route {
        "generic" => Zone::Hand,
        "spell" | "exchange" | "wrong" | "all" | "opponent" | "return" => Zone::Stack,
        _ => Zone::Battlefield,
    };
    g.create_object_from_definition(&c.def, A, zone)
}

struct EntryChoice(Option<ObjectId>);
impl ironsmith::DecisionMaker for EntryChoice {
    fn decide_targets(
        &mut self,
        _: &GameState,
        ctx: &ironsmith::decisions::context::TargetsContext,
    ) -> Vec<Target> {
        let target = Target::Object(self.0.expect("only Defiant targets a creature"));
        assert!(ctx.requirements[0].legal_targets.contains(&target));
        vec![target]
    }
}

// Resolve the permanent spell to capture the completed zone-change record
// and the new object identity used by "suspect it" and "it ... phases out".
fn resolve_entry(g: &mut GameState, spell: ObjectId, target: Option<ObjectId>) -> ObjectId {
    let stable = g.object(spell).unwrap().stable_id;
    g.push_to_stack(StackEntry::new(spell, A));
    resolve_stack_entry_with(g, &mut First)
        .unwrap()
        .expect_complete();
    let entered = g.find_object_by_stable_id(stable).unwrap();
    assert!(g.battlefield.contains(&entered));
    let mut queue = ironsmith::TriggerQueue::new();
    ironsmith::game_loop::try_drain_pending_trigger_events(g, &mut queue).unwrap();
    queue.entries.retain(|e| e.source == entered);
    assert_eq!(queue.entries.len(), 1, "one entry trigger");
    ironsmith::game_loop::put_triggers_on_stack_with_dm(g, &mut queue, &mut EntryChoice(target))
        .unwrap();
    assert_eq!(
        g.stack.last().unwrap().targets,
        target.into_iter().map(Target::Object).collect::<Vec<_>>()
    );
    resolve_stack_entry_with(g, &mut First)
        .unwrap()
        .expect_complete();
    entered
}

fn resolve(g: &mut GameState, src: ObjectId, route: &str, targets: Vec<Target>) {
    let obj = g.object(src).unwrap();
    let entry = if obj.zone == Zone::Stack {
        StackEntry::new(src, A)
    } else {
        let which = match route {
            "teferi" => 1,
            "rowan" | "oko" | "voyager" => 2,
            _ => 0,
        };
        let activated = matches!(
            route,
            "act" | "equip" | "teferi" | "rowan" | "oko" | "voyager"
        ) || (route == "self" && obj.name == "Blink Dog");
        let (i, program) = obj
            .abilities
            .iter()
            .enumerate()
            .filter_map(|(i, a)| match &a.kind {
                AbilityKind::Activated(t) if activated => Some((i, t.effects.clone())),
                AbilityKind::Triggered(t) if !activated => Some((i, t.effects.clone())),
                _ => None,
            })
            .nth(which)
            .expect("printed ability");
        let entry = StackEntry::ability(src, A, program)
            .with_source_info(obj.stable_id, obj.name.to_string())
            .with_ability_index(i);
        if obj.name == "Rubblebelt Braggart" {
            entry.with_triggering_event(ironsmith::TriggerEvent::new_with_provenance(
                ironsmith::events::CreatureAttackedEvent::new(
                    src,
                    ironsmith::AttackEventTarget::Player(B),
                ),
                Default::default(),
            ))
        } else {
            entry
        }
    };
    g.push_to_stack(entry.with_targets(targets).with_x(1));
    resolve_stack_entry_with(g, &mut First)
        .unwrap()
        .expect_complete();
}

fn attach(g: &mut GameState, id: ObjectId, host: ObjectId) {
    assert!(g.attach_object_to_target(id, AttachmentTarget::Object(host)));
}

fn attachments(g: &mut GameState, id: ObjectId, owner: PlayerId) -> [ObjectId; 2] {
    let aura = CardDefinitionBuilder::new(CardId::new(), "Aura")
        .card_types(vec![CardType::Enchantment])
        .subtypes(vec![Subtype::Aura])
        .enchants(ObjectFilter::creature())
        .build();
    let gear = CardDefinitionBuilder::new(CardId::new(), "Equipment")
        .card_types(vec![CardType::Artifact])
        .subtypes(vec![Subtype::Equipment])
        .build();
    [aura, gear].map(|d| {
        let a = g.create_object_from_definition(&d, owner, Zone::Battlefield);
        attach(g, a, id);
        a
    })
}

fn body(g: &mut GameState, p: PlayerId, token: bool, zone: Zone) -> ObjectId {
    let d = CardDefinitionBuilder::new(CardId::new(), "Subject")
        .card_types(vec![CardType::Creature])
        .power_toughness(PowerToughness::fixed(3, 4))
        .build();
    if token {
        g.create_token_object_from_definition(&d, p, zone)
    } else {
        g.create_object_from_definition(&d, p, zone)
    }
}

fn control(c: &Case, route: &str) {
    let mut g = game();
    let src = source(&mut g, c, route);
    let (owner, recipient) = if route == "wrong" { (A, B) } else { (B, A) };
    let id = body(&mut g, owner, false, Zone::Battlefield);
    let gear = attachments(&mut g, id, owner);
    assert_eq!(g.current_controller(id), Some(owner));
    match route {
        "aura" => {
            attach(&mut g, src, id);
            g.refresh_continuous_state().unwrap();
        }
        "generic" => {
            execute_effect(
                &mut g,
                &Effect::gain_control_with_duration(
                    ChooseSpec::SpecificObject(id),
                    Until::EndOfTurn,
                ),
                &mut EffectContext::new_default(src, A),
            )
            .unwrap();
        }
        "exchange" | "trade" | "oko" => {
            let other = creature(&mut g, "Exchange", 2, 2);
            resolve(
                &mut g,
                src,
                route,
                vec![Target::Object(other), Target::Object(id)],
            );
            assert_eq!(g.current_controller(other), Some(B));
        }
        "rowan" => resolve(&mut g, src, route, vec![]),
        "wrong" => resolve(
            &mut g,
            src,
            route,
            vec![Target::Player(B), Target::Object(id)],
        ),
        _ => resolve(&mut g, src, route, vec![Target::Object(id)]),
    }
    assert_eq!(g.current_controller(id), Some(recipient));
    for item in gear {
        assert_eq!(g.current_controller(item), Some(owner));
        assert_eq!(
            g.object(item).unwrap().attached_to,
            Some(AttachmentTarget::Object(id))
        );
    }
}

fn mark(g: &mut GameState, src: ObjectId, id: ObjectId, expected: i64) {
    let outcome = execute_effect(
        g,
        &Effect::suspect(ChooseSpec::SpecificObject(id)),
        &mut EffectContext::new_default(src, A),
    )
    .unwrap();
    assert_eq!(outcome.value, OutcomeValue::Count(expected));
}
fn status(g: &GameState, id: ObjectId, suspected: bool, abilities: bool) {
    assert_eq!(g.is_suspected(id), suspected);
    for key in [StaticAbilityId::Menace, StaticAbilityId::CantBlock] {
        assert_eq!(g.current_has_static_ability_id(id, key), abilities);
    }
}

fn suspect(c: &Case, route: &str, test: &str) {
    let mut g = game();
    let src = source(&mut g, c, route);
    let mut id = match route {
        "self" | "act" => src,
        "return" => body(&mut g, A, false, Zone::Graveyard),
        _ => body(
            &mut g,
            if c.name == "Hot Pursuit" { B } else { A },
            false,
            Zone::Battlefield,
        ),
    };
    let stable = g.object(id).unwrap().stable_id;
    let other = creature(&mut g, "Prior suspect", 2, 2);
    mark(&mut g, src, other, 1);
    match route {
        "self" if g.object(src).unwrap().zone == Zone::Stack => {
            id = resolve_entry(&mut g, src, None);
        }
        "generic" => mark(&mut g, src, id, 1),
        "clear" | "clear_aura" => {
            mark(&mut g, src, id, 1);
            if route == "clear_aura" {
                attach(&mut g, src, id);
            }
            resolve(&mut g, src, route, vec![]);
            status(&g, id, false, false);
            if route == "clear" {
                status(&g, other, false, false);
                mark(&mut g, src, other, 1);
            } else {
                // Airtight Alibi also prevents a new designation while attached.
                mark(&mut g, other, id, 0);
                status(&g, id, false, false);
                g.move_object_by_effect(src, Zone::Graveyard).unwrap();
                g.refresh_continuous_state().unwrap();
            }
            mark(&mut g, other, id, 1);
        }
        "aura" => {
            attach(&mut g, src, id);
            resolve(&mut g, src, route, vec![]);
        }
        "trigger" | "return" => {
            resolve(&mut g, src, route, vec![Target::Object(id)]);
            id = g.find_object_by_stable_id(stable).unwrap();
            assert!(g.battlefield.contains(&id));
        }
        "token" => {
            resolve(&mut g, src, route, vec![]);
            id = g
                .battlefield
                .iter()
                .copied()
                .find(|&i| g.current_has_subtype(i, Subtype::Skeleton))
                .unwrap();
        }
        _ => resolve(&mut g, src, route, vec![]),
    }
    status(&g, id, true, true);
    status(&g, other, true, true);
    match test {
        "repeat" => {
            mark(&mut g, other, id, 0);
            status(&g, id, true, true);
        }
        "strip" => {
            g.effect_store.continuous_effects.add_effect(
                ContinuousEffect::new(
                    other,
                    A,
                    EffectTarget::Specific(id),
                    Modification::RemoveAllAbilities,
                )
                .until(Until::EndOfTurn),
            );
            g.refresh_continuous_state().unwrap();
            status(&g, id, true, false);
        }
        "many" => {
            for _ in 0..4 {
                let more = creature(&mut g, "Additional suspect", 2, 3);
                mark(&mut g, other, more, 1);
                status(&g, more, true, true);
            }
            status(&g, id, true, true);
            status(&g, other, true, true);
        }
        "status" => {
            execute_effect(
                &mut g,
                &Effect::clear_suspected(ChooseSpec::SpecificObject(id)),
                &mut EffectContext::new_default(other, A),
            )
            .unwrap();
            status(&g, id, false, false);
            mark(&mut g, other, id, 1);
            let away = g.move_object_by_effect(id, Zone::Exile).unwrap();
            assert!(!g.is_suspected(away));
            if route != "token" {
                let back = g.move_object_by_effect(away, Zone::Battlefield).unwrap();
                status(&g, back, false, false);
            }
        }
        _ => unreachable!(),
    }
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

fn untap(g: &mut GameState, p: PlayerId) {
    if g.turn.active_player != p {
        g.next_turn();
    }
    assert_eq!(g.turn.active_player, p);
    g.turn.phase = Phase::Beginning;
    g.turn.step = Some(Step::Untap);
    execute_untap_step(g);
}

fn no_zoning(g: &mut GameState, id: ObjectId) {
    for e in g.take_pending_trigger_events() {
        if let Some(change) = e.downcast::<ZoneChangeEvent>() {
            assert!(!change.objects.contains(&id) && !change.result_objects.contains(&id));
        }
    }
}

fn phase(c: &Case, route: &str, test: &str, block: bool) {
    let mut g = game();
    let src = source(&mut g, c, route);
    let owner = if matches!(route, "opponent" | "teferi" | "voyager") || c.name == "Divine Smite" {
        B
    } else {
        A
    };
    let opponent = if owner == A { B } else { A };
    let id = if route == "self" {
        src
    } else {
        body(&mut g, owner, test == "token", Zone::Battlefield)
    };
    let stable = g.object(id).unwrap().stable_id;
    let gear = if test == "attached" {
        Some(attachments(&mut g, id, opponent))
    } else {
        None
    };
    if route == "equip" {
        attach(&mut g, src, id);
    }
    g.add_counters(id, CounterType::Fate, 3).unwrap();
    g.set_chosen_color(id, Color::Green);
    g.set_chosen_creature_type(id, Subtype::Elf);
    if test == "combat" {
        let mut combat = CombatState::default();
        g.turn.phase = Phase::Combat;
        g.turn.step = Some(Step::DeclareBlockers);
        let attacker = if block {
            body(&mut g, opponent, false, Zone::Battlefield)
        } else {
            id
        };
        g.turn.active_player = if block { opponent } else { owner };
        combat.attackers.push(AttackerInfo {
            creature: attacker,
            target: AttackTarget::Player(if block { owner } else { opponent }),
        });
        if block {
            combat.blockers.insert(attacker, vec![id]);
        }
        g.combat = Some(combat);
    }
    if test == "untap" {
        g.tap(id);
    }
    assert!(!g.is_phased_out(id));
    assert!(targetable(&g, id, owner));
    g.take_pending_trigger_events();
    match route {
        "trigger" if c.name == "U.S.S. Defiant, Mirror Migrant" => {
            let defiant = resolve_entry(&mut g, src, Some(id));
            assert!(g.is_phased_out(defiant));
        }
        "generic" => {
            execute_effect(
                &mut g,
                &Effect::phase_out(ChooseSpec::SpecificObject(id)),
                &mut EffectContext::new_default(src, A),
            )
            .unwrap();
        }
        "self" | "equip" | "mass" | "all" => resolve(&mut g, src, route, vec![]),
        "opponent" | "voyager" => resolve(&mut g, src, route, vec![Target::Player(B)]),
        _ => resolve(&mut g, src, route, vec![Target::Object(id)]),
    }
    assert!(g.is_phased_out(id), "subject must phase out");
    assert!(!targetable(&g, id, owner));
    if test == "events" {
        no_zoning(&mut g, id);
    }
    if route == "equip" {
        assert!(g.is_phased_out(src));
    }
    if let Some(gear) = gear {
        for a in gear {
            assert!(g.is_phased_out(a));
        }
    }
    if test == "combat" {
        let combat = g.combat.as_ref().unwrap();
        assert!(!combat.attackers.iter().any(|a| a.creature == id));
        assert!(!combat.blockers.values().any(|v| v.contains(&id)));
    }
    if matches!(c.name.as_str(), "Out of Time" | "Oubliette" | "The Moment") {
        if test == "linked" {
            g.next_turn();
            untap(&mut g, owner);
            assert!(g.is_phased_out(id));
        }
        g.move_object_by_effect(src, Zone::Graveyard).unwrap();
    } else if test == "untap" || test == "token" {
        g.next_turn();
        untap(&mut g, owner);
        assert!(!g.is_tapped(id));
        assert!(!g.is_summoning_sick(id));
    } else if c.name == "Ferris Wheel" {
        g.release_visit_roll_phase_out_holds(A, 4);
        assert!(g.is_phased_out(id));
        g.release_visit_roll_phase_out_holds(A, 3);
    } else {
        if c.name == "The Pandorica" {
            g.move_object_by_effect(src, Zone::Graveyard).unwrap();
        }
        if route == "voyager" {
            for _ in 0..3 {
                g.turn.phase = Phase::Ending;
                g.turn.step = Some(Step::Cleanup);
                ironsmith::turn::execute_cleanup_step(&mut g);
                g.next_turn();
            }
        }
        g.phase_in(id);
    }
    assert!(!g.is_phased_out(id));
    assert_eq!(g.object(id).unwrap().stable_id, stable);
    assert_eq!(g.object(id).unwrap().zone, Zone::Battlefield);
    assert_eq!(g.counter_count(id, CounterType::Fate), 3);
    assert_eq!(g.chosen_color(id), Some(Color::Green));
    assert_eq!(g.chosen_creature_type(id), Some(Subtype::Elf));
    if test == "events" {
        no_zoning(&mut g, id);
    }
    if route == "equip" {
        assert!(!g.is_phased_out(src));
        assert_eq!(
            g.object(src).unwrap().attached_to,
            Some(AttachmentTarget::Object(id))
        );
    }
    if test == "absent" {
        assert!(targetable(&g, id, owner));
    }
    if let Some(gear) = gear {
        for a in gear {
            assert!(!g.is_phased_out(a));
            assert_eq!(
                g.object(a).unwrap().attached_to,
                Some(AttachmentTarget::Object(id))
            );
        }
    }
}

pub(super) fn run(c: &Case) {
    let key = c.scenario.strip_prefix("shared:").unwrap_or(&c.scenario);
    let mut parts = key.split(':');
    let action = parts.next().unwrap();
    let route = parts.next().unwrap();
    match action {
        "control" => control(c, route),
        "suspect" => suspect(c, route, parts.next().unwrap()),
        "phase" => {
            let test = parts.next().unwrap();
            phase(c, route, test, false);
            if test == "combat" && c.comment.contains("blocking") {
                phase(c, route, test, true);
            }
        }
        _ => unreachable!(),
    }
}
