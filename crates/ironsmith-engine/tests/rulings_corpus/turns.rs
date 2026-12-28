//! Actual day/night and inspired subjects. Exert cases supply the keyword
//! action independently of the opportunity to pay it during combat.
use super::*;
use ironsmith::{
    ChooseSpec, Effect, EffectContext, EffectExecutor, ObjectFilter, PlayerFilter, StackEntry,
    Step, TriggerEvent, TriggerQueue, TurnRunner, TurnRunnerState, Until,
    decision::SelectFirstDecisionMaker,
    effect::Restriction,
    effects::{CantEffect, ExertCostEffect, MoveToZoneEffect},
    events::SpellCastEvent,
    game_loop::{resolve_stack_entry_with, try_drain_pending_trigger_events},
    turn::{execute_cleanup_step, execute_untap_step},
};

fn run_effect(g: &mut GameState, source: ObjectId, effect: Effect) {
    g.push_to_stack(StackEntry::ability(source, A, vec![effect]));
    resolve_stack_entry_with(g, &mut SelectFirstDecisionMaker)
        .unwrap()
        .expect_complete();
}
fn count(g: &mut GameState, id: ObjectId) -> usize {
    let mut q = TriggerQueue::new();
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    q.entries.iter().filter(|t| t.source == id).count()
}
fn untap(g: &mut GameState) {
    g.turn.phase = Phase::Beginning;
    g.turn.step = Some(Step::Untap);
    execute_untap_step(g);
}

fn day(c: &Case, kind: &str) {
    let mut base = game();
    assert!(!base.has_day_night());
    for f in &c.faces {
        base.register_linked_face_definition(f);
    }
    let zone = if c.name == "Sunstreak Phoenix" {
        Zone::Graveyard
    } else {
        Zone::Battlefield
    };
    let id = base.create_object_from_definition(&c.def, A, zone);
    if kind == "initial" || kind == "change" {
        // The Phoenix triggers only from the graveyard. It cannot establish
        // day while it is there, so explicitly initialize the designation.
        if zone == Zone::Graveyard {
            base.set_daytime(true);
        }
        assert!(base.is_daytime() && !base.is_night());
        assert_eq!(count(&mut base, id), 0);
        for (to, expected) in [(true, 0), (false, 1), (false, 0), (true, 1)] {
            base.set_daytime(to);
            assert!(base.has_day_night());
            assert_eq!(base.is_daytime(), to);
            assert_eq!(base.is_night(), !to);
            if c.faces.len() == 2 {
                // Daybound and nightbound transform the card as the designation
                // changes. They do not give it a day/night triggered ability.
                assert_eq!(
                    base.current_name(id).as_deref(),
                    Some(c.faces[usize::from(!to)].card.name.as_str())
                );
            } else {
                assert_eq!(count(&mut base, id), expected);
            }
        }
    } else {
        for (is_day, n, after) in [
            (true, 0, false),
            (true, 1, true),
            (false, 1, false),
            (false, 2, true),
        ] {
            if (kind == "day" && !is_day) || (kind == "night" && is_day) {
                continue;
            }
            let mut g = base.clone();
            g.set_daytime(is_day);
            let witness = CardDefinitionBuilder::new(CardId::new(), "Untap witness")
                .card_types(vec![CardType::Artifact])
                .build();
            let witness = g.create_object_from_definition(&witness, B, Zone::Battlefield);
            g.tap(witness);
            // Two opposing casts must never contribute to the threshold.
            for (player, times) in [(A, n), (B, 2)] {
                for _ in 0..times {
                    let cast = TriggerEvent::new_with_provenance(
                        SpellCastEvent::new(g.new_object_id(), player, Zone::Hand),
                        Default::default(),
                    );
                    g.turn_store.turn_history.record_event(&cast, None, None);
                }
            }
            g.next_turn();
            assert_eq!(g.turn.active_player, B);
            assert!(g.is_tapped(witness));
            assert_eq!(g.is_daytime(), is_day);
            untap(&mut g);
            assert_eq!(g.is_daytime(), after);
            assert_eq!(g.is_night(), !after);
            assert!(!g.is_tapped(witness));
            if c.faces.len() == 2 {
                assert_eq!(
                    g.current_name(id).as_deref(),
                    Some(c.faces[usize::from(!after)].card.name.as_str())
                );
            }
        }
    }
}

fn exert(c: &Case, kind: &str) {
    for paid in [false, true] {
        let mut g = game();
        let owner = if kind == "borrow" { B } else { A };
        let id = g.create_object_from_definition(&c.def, owner, Zone::Battlefield);
        let source = creature(&mut g, "Source", 1, 1);
        if kind == "borrow" {
            run_effect(
                &mut g,
                source,
                Effect::gain_control_with_duration(
                    ChooseSpec::SpecificObject(id),
                    Until::EndOfTurn,
                ),
            );
            assert_eq!(g.controller_of_id(id), Some(A));
        }
        g.tap(id);
        if paid {
            for _ in 0..if kind == "repeat" { 2 } else { 1 } {
                run_effect(
                    &mut g,
                    id,
                    Effect::new(ExertCostEffect::new("Exert this permanent")),
                );
            }
        } else if kind == "freeze" {
            CantEffect::new(
                Restriction::untap(ObjectFilter::specific(id)),
                Until::PlayersNextUntapStep {
                    player: PlayerFilter::Specific(A),
                },
            )
            .execute(&mut g, &mut EffectContext::new_default(source, A))
            .unwrap();
        }
        assert_eq!(g.object_exerted_this_turn(id), paid);
        if kind == "expiry" && paid {
            run_effect(
                &mut g,
                source,
                Effect::untap(ChooseSpec::SpecificObject(id)),
            );
            assert!(!g.is_tapped(id));
        }
        g.turn.phase = Phase::Ending;
        g.turn.step = Some(Step::Cleanup);
        execute_cleanup_step(&mut g);
        g.next_turn();
        assert_eq!(g.controller_of_id(id), Some(owner));
        if owner == A {
            g.next_turn();
        }
        assert_eq!(g.turn.active_player, owner);
        untap(&mut g);
        assert_eq!(
            g.is_tapped(id),
            kind == "freeze" || (kind == "repeat" && paid)
        );
        g.tap(id);
        g.next_turn();
        g.next_turn();
        untap(&mut g);
        assert!(!g.is_tapped(id));
    }
}

fn inspired(c: &Case, kind: &str) {
    let mut g = game();
    let source = creature(&mut g, "Untapper", 1, 1);
    let hand = g.create_object_from_definition(&c.def, A, Zone::Hand);
    let stable = g.object(hand).unwrap().stable_id;
    run_effect(
        &mut g,
        source,
        Effect::new(MoveToZoneEffect::new(
            ChooseSpec::SpecificObject(hand),
            Zone::Battlefield,
            false,
        )),
    );
    let id = g.find_object_by_stable_id(stable).unwrap();
    assert_eq!(g.object(id).unwrap().zone, Zone::Battlefield);
    assert_eq!(count(&mut g, id), 0);
    g.tap(id);
    assert_eq!(count(&mut g, id), 0);
    if kind != "upkeep" {
        let mut spell = g.clone();
        run_effect(
            &mut spell,
            source,
            Effect::untap(ChooseSpec::SpecificObject(id)),
        );
        assert!(!spell.is_tapped(id));
        assert_eq!(count(&mut spell, id), 1);
        run_effect(
            &mut spell,
            source,
            Effect::untap(ChooseSpec::SpecificObject(id)),
        );
        assert_eq!(count(&mut spell, id), 0);
    }
    untap(&mut g);
    assert!(!g.is_tapped(id));
    assert!(g.stack.is_empty());
    g.turn.step = Some(Step::Upkeep);
    assert_eq!(count(&mut g, id), 1);
}

fn order(c: &Case) {
    for (first, last) in [(A, B), (B, A)] {
        let mut g = game();
        let source = g.create_object_from_definition(&c.def, A, Zone::Hand);
        for p in [first, last] {
            run_effect(
                &mut g,
                source,
                Effect::extra_turn_player(PlayerFilter::Specific(p)),
            );
        }
        for expected in [last, first, B] {
            g.next_turn();
            assert_eq!(g.turn.active_player, expected);
        }
    }
}

fn skip(c: &Case, phase: bool) {
    let mut g = game();
    let source = g.create_object_from_definition(&c.def, A, Zone::Hand);
    let id = creature(&mut g, "Witness", 2, 2);
    g.tap(id);
    if phase {
        run_effect(
            &mut g,
            source,
            Effect::phase_out(ChooseSpec::SpecificObject(id)),
        );
    }
    for _ in 0..2 {
        g.skip_next_step(A, Step::Untap);
    }
    for remaining in [1, 0, 0] {
        g.next_turn();
        g.next_turn();
        assert_eq!(g.turn.active_player, A);
        let before = g.pending_step_skips(A, Step::Untap);
        let mut runner = TurnRunner::from_state_for_sync(TurnRunnerState::BeginTurn);
        runner.advance(&mut g, &mut TriggerQueue::new()).unwrap();
        assert_eq!(g.pending_step_skips(A, Step::Untap), remaining);
        assert_eq!(g.is_phased_out(id), phase && before > 0);
        assert_eq!(g.is_tapped(id), before > 0);
    }
}
fn control(c: &Case) {
    let mut g = game();
    let source = g.create_object_from_definition(&c.def, A, Zone::Hand);
    run_effect(
        &mut g,
        source,
        Effect::control_player_next_turn(PlayerFilter::Specific(B)),
    );
    run_effect(
        &mut g,
        source,
        Effect::skip_turn_player(PlayerFilter::Specific(B)),
    );
    g.next_turn();
    assert_eq!(g.turn.active_player, A);
    assert_eq!(g.controlling_player_for(B), B);
    g.next_turn();
    assert_eq!(g.turn.active_player, B);
    assert_eq!(g.controlling_player_for(B), A);
    // Control lasts through the whole turn, including cleanup.
    g.cleanup_player_control_end_of_turn();
    assert_eq!(g.controlling_player_for(B), A);
    g.next_turn();
    assert_eq!(g.turn.active_player, A);
    assert_eq!(g.controlling_player_for(B), B);
}

fn reflection(c: &Case, kind: &str) {
    let mut g = game();
    let id = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
    let d = CardDefinitionBuilder::new(CardId::new(), "Reflection")
        .card_types(vec![CardType::Creature])
        .subtypes(vec![ironsmith::Subtype::Reflection])
        .power_toughness(PowerToughness::fixed(3, 2))
        .build();
    let other = g.create_object_from_definition(&d, A, Zone::Battlefield);
    g.tap(id);
    untap(&mut g);
    assert!(g.is_tapped(id));
    if kind == "outside" {
        g.turn.phase = Phase::FirstMain;
        g.turn.step = None;
        run_effect(&mut g, other, Effect::untap(ChooseSpec::SpecificObject(id)));
    } else {
        g.move_object_by_effect(other, Zone::Exile).unwrap();
        assert!(g.is_tapped(id));
        g.next_turn();
        g.next_turn();
        untap(&mut g);
    }
    assert!(!g.is_tapped(id));
}

fn equipped(c: &Case) {
    let mut g = game();
    let equipment = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
    let first = creature(&mut g, "First", 1, 1);
    let second = creature(&mut g, "Second", 1, 1);
    for id in [first, second] {
        assert!(
            g.attach_object_to_target(equipment, ironsmith::object::AttachmentTarget::Object(id))
        );
        g.tap(id);
    }
    untap(&mut g);
    assert!(!g.is_tapped(first));
    assert!(g.is_tapped(second));
}

pub(super) fn run(c: &Case) {
    let kind = c.scenario.trim_start_matches("shared:");
    match kind {
        "day" | "night" | "boundary" | "initial" | "change" => day(c, kind),
        "expiry" | "repeat" | "borrow" | "freeze" => exert(c, kind),
        "entry" | "untap" | "upkeep" => inspired(c, kind),
        "reverse" => order(c),
        "skip-control" => control(c),
        "outside" | "reflection" => reflection(c, kind),
        "equipped" => equipped(c),
        "skip" | "phased" => skip(c, kind == "phased"),
        _ => panic!("unknown turn case {kind}"),
    }
}
