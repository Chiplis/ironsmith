//! Front and back are physical faces from one catalog record. Check the
//! restrictions on the chosen action separately from direct zone movement.
use super::*;
use ironsmith::{
    ChooseSpec, Effect, EffectContext, EffectExecutor, LegalAction, ObjectFilter, StackEntry,
    decision::SelectFirstDecisionMaker as First,
    decisions::context::TextInputContext,
    effects::{ConvertEffect, CreateTokenCopyEffect, MoveToZoneEffect, TransformEffect},
    game_loop::resolve_stack_entry,
    grant::Grantable,
    special_actions::{SpecialAction, perform},
};

fn permanent(d: &CardDefinition) -> bool {
    !d.card
        .card_types
        .iter()
        .any(|t| matches!(t, CardType::Instant | CardType::Sorcery))
}

fn face(g: &GameState, id: ObjectId, d: &CardDefinition) {
    assert_eq!(g.current_name(id).as_deref(), Some(d.card.name.as_str()));
}

fn enter(
    g: &mut GameState,
    d: &CardDefinition,
    transformed: bool,
    expected: Option<&CardDefinition>,
) {
    let src = creature(g, "Entry source", 1, 1);
    let id = g.create_object_from_definition(d, A, Zone::Exile);
    let stable = g.object(id).unwrap().stable_id;
    let mut effect =
        MoveToZoneEffect::new(ChooseSpec::SpecificObject(id), Zone::Battlefield, false);
    if transformed {
        effect = effect.transformed();
    }
    g.push_to_stack(StackEntry::ability(src, A, vec![Effect::new(effect)]));
    resolve_stack_entry(g).unwrap();
    let now = g.find_object_by_stable_id(stable).unwrap();
    if let Some(face_def) = expected {
        assert_ne!(now, id);
        assert_eq!(g.object(now).unwrap().zone, Zone::Battlefield);
        face(g, now, face_def);
    } else {
        assert_eq!(now, id);
        assert_eq!(g.object(now).unwrap().zone, Zone::Exile);
    }
}

fn transform(g: &mut GameState, id: ObjectId) {
    TransformEffect::source()
        .execute(g, &mut EffectContext::new_default(id, A))
        .unwrap();
}

fn land_options(g: &GameState, id: ObjectId) -> (bool, bool) {
    let list = ironsmith::compute_legal_actions(g, A).unwrap();
    (
        list.contains(&LegalAction::PlayLand { land_id: id }),
        list.contains(&LegalAction::PlayLandBackFace { land_id: id }),
    )
}

fn land(g: &mut GameState, c: &Case, front: &CardDefinition, back: &CardDefinition) {
    let both = front.card.card_types.contains(&CardType::Land);
    let zone = match c.scenario.as_str() {
        "land-grant" => Zone::Graveyard,
        "play-grant" => Zone::Exile,
        _ => Zone::Hand,
    };
    let id = g.create_object_from_definition(front, A, zone);
    let stable = g.object(id).unwrap().stable_id;
    if zone != Zone::Hand {
        let source = creature(g, "Permission source", 1, 1);
        assert_eq!(land_options(g, id), (false, false));
        // A nonland spell permission cannot be used to play the land face.
        let grant = |g: &mut GameState, filter: ObjectFilter| {
            g.effect_store
                .grant_registry
                .grant_to_filter_until_end_of_turn(
                    filter,
                    zone,
                    A,
                    Grantable::play_from(),
                    source,
                    g.turn.turn_number,
                );
        };
        if zone == Zone::Exile {
            grant(g, ObjectFilter::nonland());
            assert_eq!(land_options(g, id), (false, false));
        }
        grant(
            g,
            if zone == Zone::Graveyard {
                // land() defaults to permanents on the battlefield. This
                // permission evaluates the proposed land face in the graveyard.
                ObjectFilter::land().in_zone(zone)
            } else {
                ObjectFilter::default()
            },
        );
    }
    assert_eq!(land_options(g, id), (true, both));
    g.player_mut(A).unwrap().lands_played_this_turn = 1;
    assert_eq!(land_options(g, id), (false, false));
    g.player_mut(A).unwrap().lands_played_this_turn = 0;
    let action = if both {
        SpecialAction::PlayLandBackFace { card_id: id }
    } else {
        SpecialAction::PlayLand { card_id: id }
    };
    perform(action, g, A, &mut First).unwrap();
    let now = g.find_object_by_stable_id(stable).unwrap();
    assert_eq!(g.object(now).unwrap().zone, Zone::Battlefield);
    face(g, now, back);
    assert_eq!(g.player(A).unwrap().lands_played_this_turn, 1);
}

fn day(g: &mut GameState, c: &Case, front: &CardDefinition, back: &CardDefinition) {
    assert!(!g.has_day_night());
    g.set_daytime(false);
    if c.scenario == "night-stack" {
        let spell = g.create_object_from_definition(front, A, Zone::Stack);
        let stable = g.object(spell).unwrap().stable_id;
        g.push_to_stack(StackEntry::new(spell, A));
        face(g, spell, front);
        resolve_stack_entry(g).unwrap();
        let id = g.find_object_by_stable_id(stable).unwrap();
        assert_eq!(g.object(id).unwrap().zone, Zone::Battlefield);
        face(g, id, back);
    } else if c.scenario == "night-enter" {
        enter(g, front, false, Some(back));
    } else {
        g.set_daytime(true);
        let id = g.create_object_from_definition(front, A, Zone::Battlefield);
        transform(g, id);
        face(g, id, front);
        g.set_daytime(false);
        assert!(g.is_night());
        face(g, id, back);
        transform(g, id);
        face(g, id, back);
        g.set_daytime(true);
        assert!(g.is_daytime());
        face(g, id, front);
    }
}

pub(super) fn run(c: &Case) {
    let [front, back] = c.faces.as_slice() else {
        panic!("expected both catalog faces")
    };
    let mut g = game();
    for def in &c.faces {
        g.register_linked_face_definition(def);
    }
    match c.scenario.as_str() {
        "names" => {
            let hand = g.create_object_from_definition(front, A, Zone::Hand);
            let other = g.create_object_from_definition(back, A, Zone::Battlefield);
            let input = TextInputContext::new(A, Some(hand), "Choose a card name");
            assert!(input.allows_card_name(&g, &front.card.name));
            assert!(input.allows_card_name(&g, &back.card.name));
            assert!(
                !input.allows_card_name(&g, &format!("{} // {}", front.card.name, back.card.name))
            );
            face(&g, hand, front);
            face(&g, other, back);
        }
        "no-transform" => {
            // The old prohibition was superseded in September 2025 (r19475).
            // Test the current rule from either legal battlefield face.
            for (shown, other) in [(front, back), (back, front)] {
                if !permanent(shown) {
                    continue;
                }
                let id = g.create_object_from_definition(shown, A, Zone::Battlefield);
                face(&g, id, shown);
                transform(&mut g, id);
                face(&g, id, if permanent(other) { other } else { shown });
            }
            enter(&mut g, front, true, permanent(back).then_some(back));
        }
        "ordinary" => {
            let id = g.create_object_from_definition(front, A, Zone::Graveyard);
            face(&g, id, front);
            assert_eq!(
                g.current_has_card_type(id, CardType::Land),
                front.card.card_types.contains(&CardType::Land)
            );
            enter(&mut g, front, false, permanent(front).then_some(front));
        }
        "both-entries" => {
            enter(&mut g, front, false, Some(front));
            enter(&mut g, front, true, Some(back));
        }
        "single-entry" => {
            let single = CardDefinitionBuilder::new(CardId::new(), "Physical single-faced card")
                .card_types(vec![CardType::Artifact])
                .build();
            enter(&mut g, &single, true, None);
            enter(&mut g, front, true, Some(back));
        }
        "land-turn" | "land-grant" | "play-grant" => land(&mut g, c, front, back),
        "day-cycle" | "night-enter" | "night-stack" => day(&mut g, c, front, back),
        "faces" | "convert" | "token" => {
            let id = g.create_object_from_definition(front, A, Zone::Battlefield);
            face(&g, id, front);
            g.add_counters(id, CounterType::Charge, 1);
            transform(&mut g, id);
            face(&g, id, back);
            assert_eq!(g.counter_count(id, CounterType::Charge), 1);
            match c.scenario.as_str() {
                "token" => {
                    CreateTokenCopyEffect::one(ChooseSpec::SpecificObject(id))
                        .execute(&mut g, &mut EffectContext::new_default(id, A))
                        .unwrap();
                    let token = *g.battlefield.iter().find(|v| **v != id).unwrap();
                    face(&g, token, back);
                    assert_eq!(g.counter_count(token, CounterType::Charge), 0);
                    transform(&mut g, token);
                    face(&g, token, front);
                    face(&g, id, back);
                }
                "convert" => {
                    ConvertEffect::source()
                        .execute(&mut g, &mut EffectContext::new_default(id, A))
                        .unwrap();
                    face(&g, id, front);
                }
                _ => {
                    let grave = g.move_object_by_effect(id, Zone::Graveyard).unwrap();
                    face(&g, grave, front);
                    for ty in [
                        CardType::Land,
                        CardType::Creature,
                        CardType::Artifact,
                        CardType::Enchantment,
                        CardType::Planeswalker,
                    ] {
                        assert_eq!(
                            g.current_has_card_type(grave, ty),
                            front.card.card_types.contains(&ty)
                        );
                    }
                }
            }
        }
        key => panic!("unknown modal case {key}"),
    }
}
