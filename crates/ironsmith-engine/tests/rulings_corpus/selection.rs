use super::*;
use CounterType::Time;
use ironsmith::{
    AbilityKind, CastingMethod, ChooseSpec, DecisionMaker, Effect, LegalAction, ManaSymbol,
    SpecialAction, StackEntry, Step, Subtype, Target, TriggerQueue, TriggeredAbilityEntry,
    UnifiedObjectSnapshot, Until, check_triggers,
    decision::SelectFirstDecisionMaker as First,
    decisions::context::BooleanContext,
    effects::TurnFaceUpEffect,
    game_loop::{
        apply_priority_response_with_dm, extract_target_requirements_from_program_with_modes,
        put_triggers_on_stack_with_dm, resolve_stack_entry_with, try_drain_pending_trigger_events,
    },
    generate_step_trigger_events,
    special_actions::{TurnFaceUpMethod, perform},
    static_abilities::StaticAbilityId,
    targeting::get_ward_costs,
};
fn catalog(n: &str) -> CardDefinition {
    subject(&json!({"route":n.to_lowercase().replace(' ',"-"),"faces":[n]})).remove(0)
}
fn probe(c: &Case, faces: Vec<CardDefinition>, key: &str) -> Case {
    Case {
        id: c.id,
        name: faces[0].card.name.clone(),
        comment: c.comment.clone(),
        scenario: key.into(),
        subject: Subject {
            def: faces[0].clone(),
            faces,
        },
        accessed: Default::default(),
    }
}
fn resolve(g: &mut GameState) {
    resolve_stack_entry_with(g, &mut First)
        .unwrap()
        .expect_complete();
}
fn respond(g: &mut GameState, d: &CardDefinition, target: ObjectId) {
    let spell = g.create_object_from_definition(d, A, Zone::Stack);
    g.push_to_stack(StackEntry::new(spell, A).with_targets(vec![Target::Object(target)]));
    resolve(g);
}
fn form(g: &GameState, id: ObjectId) {
    assert_eq!(
        (g.current_power(id), g.current_toughness(id)),
        (Some(2), Some(2))
    );
    assert!(g.current_colors(id).unwrap().is_empty());
    if !g
        .current_card_types(id)
        .unwrap()
        .contains(&CardType::Artifact)
    {
        assert!(g.current_subtypes(id).unwrap().is_empty());
    }
    assert!(g.object(id).unwrap().mana_cost.is_none());
    assert_eq!(
        UnifiedObjectSnapshot::from_object(g.object(id).unwrap(), g).mana_value(),
        0
    );
    let name = g.current_name(id).unwrap();
    assert!(name.is_empty() || name == ironsmith::object::FACE_DOWN_DISPLAY_NAME);
}
fn cast_action(g: &GameState, card: ObjectId, method: &CastingMethod) -> Option<LegalAction> {
    ironsmith::compute_legal_actions(g, A).unwrap().into_iter().find(|action|
        matches!(action, LegalAction::CastSpell { spell_id, casting_method, .. } if *spell_id == card && casting_method == method))
}

fn spend(g: &mut GameState, card: ObjectId, method: CastingMethod) -> u32 {
    spend_with(
        g,
        card,
        method,
        &mut ironsmith::decision::SelectFirstDecisionMaker,
    )
}

fn spend_with(
    g: &mut GameState,
    card: ObjectId,
    method: CastingMethod,
    dm: &mut impl ironsmith::DecisionMaker,
) -> u32 {
    let stable = g.object(card).unwrap().stable_id;
    let before = g.player(A).unwrap().mana_pool.total();
    let action = cast_action(g, card, &method).expect("offered cast");
    let mut state = ironsmith::PriorityLoopState::new(g.players_in_game());
    let mut queue = ironsmith::TriggerQueue::new();
    let mut progress = ironsmith::game_loop::apply_priority_response_with_dm(
        g,
        &mut queue,
        &mut state,
        &ironsmith::PriorityResponse::PriorityAction(action),
        dm,
    )
    .unwrap();
    for _ in 0..16 {
        let paid = state.pending_cast.is_none() && state.pending_method_selection.is_none();
        if paid
            && g.find_object_by_stable_id(stable).is_some_and(|id| {
                g.stack
                    .iter()
                    .any(|entry| entry.object_id == id && !entry.is_ability)
            })
        {
            break;
        }
        let ironsmith::decision::GameProgress::NeedsDecisionCtx(ctx) = progress else {
            panic!("cast stopped before payment");
        };
        progress = if let Some(choice) = &state.pending_method_selection {
            let index = choice
                .available_methods
                .iter()
                .position(|c| c.method == method)
                .unwrap();
            ironsmith::game_loop::apply_priority_response_with_dm(
                g,
                &mut queue,
                &mut state,
                &ironsmith::PriorityResponse::CastingMethodChoice(index),
                dm,
            )
        } else {
            ironsmith::game_loop::apply_decision_context_with_dm(
                g, &mut queue, &mut state, &ctx, dm,
            )
        }
        .unwrap();
    }
    before - g.player(A).unwrap().mana_pool.total()
}
fn disguised(c: &Case) {
    let mut g = game();
    let id = g.create_object_from_definition(&c.def, A, Zone::Hand);
    let stable = g.object(id).unwrap().stable_id;
    g.player_mut(A)
        .unwrap()
        .mana_pool
        .add(ManaSymbol::Colorless, 3);
    assert_eq!(spend(&mut g, id, CastingMethod::FaceDown), 3);
    for zone in [Zone::Stack, Zone::Battlefield] {
        let now = g.find_object_by_stable_id(stable).unwrap();
        assert_eq!(g.object(now).unwrap().zone, zone);
        assert!(g.is_face_down(now));
        form(&mut g, now);
        assert_eq!(g.current_card_types(now).unwrap(), [CardType::Creature]);
        let abilities = g.current_abilities(now).unwrap();
        assert_eq!(abilities.len(), 1);
        let AbilityKind::Static(sa) = &abilities[0].kind else {
            panic!("missing ward")
        };
        let cost = sa.ward_cost().unwrap();
        assert!(!cost.has_non_mana_costs());
        assert_eq!(
            cost.mana_cost().unwrap().pips(),
            &[vec![ManaSymbol::Generic(2)]]
        );
        assert!(get_ward_costs(&g, now, A).is_empty());
        assert_eq!(
            get_ward_costs(&g, now, B).len(),
            usize::from(zone == Zone::Battlefield)
        );
        if zone == Zone::Stack {
            resolve(&mut g)
        } else {
            g.push_to_stack(StackEntry::ability(
                now,
                A,
                vec![Effect::pump(
                    2,
                    1,
                    ChooseSpec::SpecificObject(now),
                    Until::EndOfTurn,
                )],
            ));
            resolve(&mut g);
            assert_eq!(
                (g.calculated_power(now), g.calculated_toughness(now)),
                (Some(4), Some(3))
            );
            assert_eq!(get_ward_costs(&g, now, B).len(), 1);
        }
    }
}
fn effect_up(g: &mut GameState, id: ObjectId, watch: ObjectId) -> usize {
    g.push_to_stack(StackEntry::ability(
        id,
        A,
        vec![Effect::new(TurnFaceUpEffect {
            target: ChooseSpec::SpecificObject(id),
        })],
    ));
    let mut q = TriggerQueue::new();
    let mut state = ironsmith::PriorityLoopState::new(g.players_in_game());
    for _ in 0..g.players_in_game() {
        apply_priority_response_with_dm(
            g,
            &mut q,
            &mut state,
            &ironsmith::PriorityResponse::PriorityAction(LegalAction::PassPriority),
            &mut First,
        )
        .unwrap();
    }
    assert!(!g.is_face_down(id));
    q.entries.iter().filter(|e| e.source == watch).count()
        + g.stack
            .iter()
            .filter(|e| e.is_ability && e.object_id == watch)
            .count()
}
fn morph(g: &mut GameState, id: ObjectId) {
    g.turn.priority_player = Some(A);
    perform(
        SpecialAction::TurnFaceUp {
            permanent_id: id,
            method: TurnFaceUpMethod::TurnFaceUpAbility,
        },
        g,
        A,
        &mut First,
    )
    .unwrap();
    assert!(!g.is_face_down(id));
}
fn turned(c: &Case) {
    if c.scenario == "observer" {
        for kind in [CardType::Creature, CardType::Artifact, CardType::Land] {
            let mut g = game();
            let watch = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
            let d = CardDefinitionBuilder::new(CardId::new(), "Hidden")
                .card_types(vec![kind])
                .power_toughness(PowerToughness::fixed(2, 3))
                .build();
            let id = g.create_object_from_definition(&d, B, Zone::Battlefield);
            assert!(g.set_face_down(id));
            assert_eq!(effect_up(&mut g, id, watch), 1);
        }
    } else {
        let mut base = game();
        let id = base.create_object_from_definition(&c.def, A, Zone::Battlefield);
        assert!(base.set_face_down(id));
        let stable = base.object(id).unwrap().stable_id;
        for way in ["leave", "reveal", "morph", "effect"] {
            let mut g = base.clone();
            if way == "effect" {
                assert_eq!(effect_up(&mut g, id, id), 1);
                continue;
            }
            match way {
                "leave" => {
                    g.move_object_by_effect(id, Zone::Graveyard).unwrap();
                }
                "reveal" => {
                    g.reveal_face_down_objects_at_game_end();
                    assert!(g.is_face_down(id));
                    assert!(g.public_card_reveals().any(|r| r.stable_id == stable));
                }
                _ => {
                    // X = 0. Supply exactly the fixed printed cost.
                    let pool = &mut g.player_mut(A).unwrap().mana_pool;
                    for pip in c.scenario.strip_prefix("morph:").unwrap().chars() {
                        match pip {
                            'X' => (),
                            'W' => pool.add(ManaSymbol::White, 1),
                            'U' => pool.add(ManaSymbol::Blue, 1),
                            'B' => pool.add(ManaSymbol::Black, 1),
                            'R' => pool.add(ManaSymbol::Red, 1),
                            'G' => pool.add(ManaSymbol::Green, 1),
                            n => pool.add(ManaSymbol::Colorless, n.to_digit(10).unwrap()),
                        }
                    }
                    morph(&mut g, id);
                    assert_eq!(g.player(A).unwrap().mana_pool.total(), 0);
                }
            }
            let mut q = TriggerQueue::new();
            try_drain_pending_trigger_events(&mut g, &mut q).unwrap();
            assert_eq!(
                q.entries.iter().filter(|e| e.source == id).count(),
                usize::from(way == "morph"),
                "{way}"
            );
        }
    }
}
fn cyber(d: &CardDefinition) {
    let mut g = game();
    let original = catalog("Willbender");
    let id = g.create_object_from_definition(&original, A, Zone::Battlefield);
    respond(&mut g, d, id);
    assert!(g.is_face_down(id));
    form(&mut g, id);
    let kinds = g.current_card_types(id).unwrap();
    assert!(kinds.contains(&CardType::Artifact) && kinds.contains(&CardType::Creature));
    assert_eq!(g.current_subtypes(id).unwrap(), [Subtype::Cyberman]);
    g.player_mut(A).unwrap().mana_pool.add(ManaSymbol::Blue, 2);
    morph(&mut g, id);
    assert_eq!(g.player(A).unwrap().mana_pool.total(), 0);
    assert_eq!(g.current_name(id).as_deref(), Some("Willbender"));
    assert_eq!(g.current_card_types(id).unwrap(), original.card.card_types);
    assert_eq!(g.current_subtypes(id).unwrap(), original.card.subtypes);
}
#[derive(Default)]
struct Decline(bool);
impl DecisionMaker for Decline {
    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        self.0 |= c.can_accept;
        false
    }
}
fn stack_trigger(g: &mut GameState, e: TriggeredAbilityEntry) {
    let mut q = TriggerQueue::new();
    q.add(e);
    put_triggers_on_stack_with_dm(g, &mut q, &mut First).unwrap();
    assert_eq!(g.stack.len(), 1);
    assert!(g.stack[0].is_ability);
}
fn stifle(g: &mut GameState) {
    let target = g.stack[0].target_id();
    let d = CardDefinitionBuilder::new(CardId::new(), "Stifle probe")
        .card_types(vec![CardType::Instant])
        .with_spell_effect(vec![Effect::counter_activated_or_triggered_ability()])
        .build();
    let response = g.create_object_from_definition(&d, A, Zone::Stack);
    g.push_to_stack(StackEntry::new(response, A).with_targets(vec![Target::Object(target)]));
    resolve(g);
    assert!(
        g.stack.is_empty(),
        "countered trigger remained on the stack"
    );
}
fn upkeep(g: &mut GameState, id: ObjectId, owner: PlayerId) -> Vec<TriggeredAbilityEntry> {
    g.turn.turn_number += 1;
    g.turn.phase = Phase::Beginning;
    g.turn.step = Some(Step::Upkeep);
    g.turn.active_player = owner;
    g.turn.priority_player = Some(owner);
    let event = generate_step_trigger_events(g).unwrap();
    check_triggers(g, &event)
        .into_iter()
        .filter(|e| e.source == id)
        .collect()
}
fn is_cast(trigger: &TriggeredAbilityEntry) -> bool {
    trigger
        .ability
        .effects
        .all_effects()
        .into_iter()
        .any(|e| e.0.contains_current_source_suspend_cast())
}

fn last(g: &mut GameState, id: ObjectId) {
    let count = g.counter_count(id, Time);
    assert!(count > 0);
    let (_, event) = g.remove_counters(id, Time, count, None, None).unwrap();
    let mut triggers = check_triggers(g, &event)
        .into_iter()
        .filter(|e| e.source == id && is_cast(e));
    stack_trigger(g, triggers.next().expect("last time counter must trigger"));
    assert!(triggers.next().is_none());
    assert!(g.stack[0].targets.is_empty());
    assert_eq!(g.counter_count(id, Time), 0);
}

fn timing(d: &CardDefinition, aura: bool) {
    let mut base = game();
    let card_id = base.create_object_from_definition(d, A, Zone::Hand);
    let stable = base.object(card_id).unwrap().stable_id;
    let pool = &mut base.player_mut(A).unwrap().mana_pool;
    if aura {
        pool.add(ManaSymbol::Green, 1)
    } else {
        pool.add(ManaSymbol::Blue, 1);
        pool.add(ManaSymbol::Colorless, 2)
    }
    assert!(base.battlefield.is_empty());
    perform(SpecialAction::Suspend { card_id }, &mut base, A, &mut First).unwrap();
    assert!(base.stack.is_empty());
    let id = base.find_object_by_stable_id(stable).unwrap();
    assert_eq!(base.object(id).unwrap().zone, Zone::Exile);
    assert_eq!(base.counter_count(id, Time), if aura { 2 } else { 3 });
    last(&mut base, id);
    // Only the last-counter trigger is pending when this target appears.
    let mut g = base.clone();
    let new = creature(&mut g, "Late arrival", 2, 3);
    resolve(&mut g);
    assert_eq!(g.stack.len(), 1);
    assert!(!g.stack[0].is_ability);
    assert_eq!(g.stack[0].targets, [Target::Object(new)]);
    resolve(&mut base);
    assert!(base.stack.is_empty());
    assert_eq!(base.object(id).unwrap().zone, Zone::Exile);
}
fn eligible(g: &GameState, id: ObjectId) -> bool {
    let d = catalog("Clockspinning");
    extract_target_requirements_from_program_with_modes(
        g,
        d.spell_effect.as_ref().unwrap(),
        A,
        None,
        None,
    )[0]
    .legal_targets
    .contains(&Target::Object(id))
}
fn grant(c: &Case) {
    let mut g = game();
    let delay = c.name == "Delay";
    let old = creature(&mut g, "Original", 2, 2);
    let original = if delay {
        let spell = g.create_object_from_definition(&catalog("Boomerang"), A, Zone::Stack);
        g.push_to_stack(StackEntry::new(spell, A).with_targets(vec![Target::Object(old)]));
        spell
    } else {
        old
    };
    let stable = g.object(original).unwrap().stable_id;
    respond(&mut g, &c.def, original);
    assert!(g.stack.is_empty());
    let id = g.find_object_by_stable_id(stable).unwrap();
    assert_eq!(g.object(id).unwrap().zone, Zone::Exile);
    assert!(!g.is_face_down(id));
    assert!(g.physical_card_viewable_by(id, B));
    let count = if delay { 3 } else { 2 };
    assert_eq!(g.counter_count(id, Time), count);
    if delay {
        g.move_object_by_effect(old, Zone::Graveyard).unwrap();
    }
    assert!(eligible(&g, id));
    if c.scenario == "status" {
        let plain = CardDefinitionBuilder::new(CardId::new(), "Plain")
            .card_types(vec![CardType::Sorcery])
            .build();
        let plain = g.create_object_from_definition(&plain, A, Zone::Exile);
        g.add_counters(plain, Time, 1);
        assert!(!eligible(&g, plain));
    }
    if c.scenario == "counter-tick" {
        assert!(upkeep(&mut g, id, B).is_empty());
        for counter in [true, false] {
            let mut ticks = upkeep(&mut g, id, A);
            assert_eq!(ticks.len(), 1);
            stack_trigger(&mut g, ticks.pop().unwrap());
            if counter {
                stifle(&mut g)
            } else {
                resolve(&mut g)
            }
            assert_eq!(
                g.counter_count(id, Time),
                if counter { count } else { count - 1 }
            );
        }
    }
    last(&mut g, id);
    assert!(!eligible(&g, id));
    let new = creature(&mut g, "New", 3, 4);
    match c.scenario.as_str() {
        "counter-cast" | "decline" => {
            if c.scenario == "decline" {
                let mut dm = Decline::default();
                resolve_stack_entry_with(&mut g, &mut dm)
                    .unwrap()
                    .expect_complete();
                assert!(dm.0);
            } else {
                stifle(&mut g)
            }
            assert!(g.stack.is_empty());
            assert_eq!(g.object(id).unwrap().zone, Zone::Exile);
            assert_eq!(g.counter_count(id, Time), 0);
        }
        _ => {
            resolve(&mut g);
            assert_eq!(g.stack.len(), 1);
            assert!(!g.stack[0].is_ability);
            assert_eq!(
                g.find_object_by_stable_id(stable),
                Some(g.stack[0].object_id)
            );
            if delay {
                assert_eq!(g.stack[0].targets, [Target::Object(new)])
            }
            resolve(&mut g);
            if delay {
                assert!(!g.battlefield.contains(&new));
                assert_eq!(g.player(A).unwrap().hand.len(), 1)
            } else {
                let body = g.find_object_by_stable_id(stable).unwrap();
                assert!(g.battlefield.contains(&body));
                assert!(g.current_has_static_ability_id(body, StaticAbilityId::Haste));
                g.set_current_controller(body, B).unwrap();
                assert!(!g.current_has_static_ability_id(body, StaticAbilityId::Haste));
            }
        }
    }
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "disguise" => disguised(c),
        k if k == "observer" || k.starts_with("morph:") => turned(c),
        "cyber" => cyber(&c.def),
        "shared:cyber" => cyber(&catalog("Cyber Conversion")),
        "aura" => timing(&c.def, true),
        "shared:suspend-control" | "shared:suspend" => {
            if c.scenario == "shared:suspend-control" {
                super::suspend::run(&probe(c, c.faces.clone(), "external"));
            }
            timing(&catalog("Reality Strobe"), false);
        }
        "shared:prepare-control" | "shared:prepare" => {
            // The printed panel lacks targets. Check the real host on cast and
            // compare a different host that can actually lose its only target.
            if c.scenario == "shared:prepare-control" {
                super::prepare::run(&probe(c, c.faces.clone(), "cast"));
            }
            let faces = subject(
                &json!({"route":"emeritus-of-conflict","faces":["Emeritus of Conflict","Lightning Bolt"]}),
            );
            super::prepare::run(&probe(c, faces, "fizzle"));
        }
        "counter-tick" | "counter-cast" | "decline" | "status" | "grant" | "haste" => grant(c),
        _ => unreachable!(),
    }
}
