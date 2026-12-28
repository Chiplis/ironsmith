//! Real split cards and Rooms. The two halves share a physical identity.
//! The grant tests check the legal casting menu; they do not resolve the spell.
use super::*;
use ironsmith::{
    Ability, CastingMethod, ChooseSpec, Effect, LegalAction, ObjectFilter, PlayerFilter,
    StackEntry, Subtype, TriggerQueue,
    decision::SelectFirstDecisionMaker as First,
    decisions::context::TextInputContext,
    effects::MoveToZoneEffect,
    events::KeywordActionKind,
    game_loop::{resolve_stack_entry, try_drain_pending_trigger_events},
    grant::Grantable,
    special_actions::{
        RoomDoor, SpecialAction, can_perform_check, locked_room_doors, perform, unlocked_room_doors,
    },
    triggers::Trigger,
};

fn setup(c: &Case) -> GameState {
    let mut g = game();
    for d in &c.faces {
        g.register_linked_face_definition(d);
    }
    g
}
fn funds(g: &mut GameState) {
    let p = &mut g.player_mut(A).unwrap().mana_pool;
    p.red = 20;
    p.white = 20;
    p.blue = 20;
    p.black = 20;
    p.green = 20;
}
fn names(g: &mut GameState, l: &CardDefinition, r: &CardDefinition) {
    let id = g.create_object_from_definition(l, A, Zone::Hand);
    let obj = g.object(id).unwrap();
    assert!(obj.has_name(&l.card.name) && obj.has_name(&r.card.name));
    // Both physical faces can be proposed to the name validator separately.
    let text = TextInputContext::new(A, Some(id), "Choose a card name");
    for d in [l, r] {
        g.create_object_from_definition(d, A, Zone::Stack);
        assert!(text.allows_card_name(g, &d.card.name));
    }
    assert!(!text.allows_card_name(g, &format!("{} // {}", l.card.name, r.card.name)));
}

fn discard(g: &mut GameState, l: &CardDefinition, r: &CardDefinition) {
    let src = creature(g, "Observer", 1, 1);
    let id = g.create_object_from_definition(l, A, Zone::Library);
    let stable = g.object(id).unwrap().stable_id;
    g.push_to_stack(StackEntry::ability(src, A, vec![Effect::draw(1)]));
    resolve_stack_entry(g).unwrap();
    assert_eq!(g.player(A).unwrap().hand.len(), 1);
    g.push_to_stack(StackEntry::ability(src, A, vec![Effect::discard(1)]));
    resolve_stack_entry(g).unwrap();
    let owner = g.player(A).unwrap();
    assert!(owner.hand.is_empty() && owner.library.is_empty());
    assert_eq!(owner.graveyard.len(), 1);
    let obj = g.object(owner.graveyard[0]).unwrap();
    assert_eq!(obj.stable_id, stable);
    assert!(obj.has_name(&l.card.name) && obj.has_name(&r.card.name));
}

fn halves(c: &Case, l: &CardDefinition, r: &CardDefinition) {
    for (face, other) in [(l, r), (r, l)] {
        let mut g = setup(c);
        let id = g.create_object_from_definition(face, A, Zone::Stack);
        g.push_to_stack(StackEntry::new(id, A));
        assert_eq!(g.current_name(id).as_deref(), Some(face.card.name.as_str()));
        assert!(!g.object(id).unwrap().has_name(&other.card.name));
        assert_eq!(g.current_colors(id), Some(face.card.colors()));
        assert_eq!(
            g.current_card_types(id).unwrap().as_slice(),
            face.card.card_types.as_slice()
        );
        if c.scenario == "cast-room" {
            let stable = g.object(id).unwrap().stable_id;
            resolve_stack_entry(&mut g).unwrap();
            let room = g.find_object_by_stable_id(stable).unwrap();
            assert_eq!(g.object(room).unwrap().zone, Zone::Battlefield);
            assert_eq!(
                g.current_name(room).as_deref(),
                Some(face.card.name.as_str())
            );
            assert_eq!(locked_room_doors(&g, room), [RoomDoor::Linked]);
        }
    }
    if c.scenario.starts_with("fuse-") {
        let mut g = setup(c);
        let expected = l.card.colors().union(r.card.colors());
        assert!(expected.count() > 1);
        let hand = g.create_object_from_definition(l, A, Zone::Hand);
        assert_eq!(g.current_colors(hand), Some(expected));
        let id = g.create_object_from_definition(l, A, Zone::Stack);
        g.object_mut(id).unwrap().apply_fused_split_spell_overlay(r);
        g.push_to_stack(StackEntry::new(id, A).with_casting_method(CastingMethod::Fuse));
        assert_eq!(g.current_colors(id), Some(expected));
    }
}

fn casting(g: &mut GameState, c: &Case, l: &CardDefinition) {
    funds(g);
    let donor = CardDefinitionBuilder::new(CardId::new(), "Construct")
        .card_types(vec![
            CardType::Creature,
            CardType::Artifact,
            CardType::Enchantment,
        ])
        .power_toughness(PowerToughness::fixed(3, 3))
        .build();
    let src = creature(g, "Source", 3, 3);
    for player in [A, B] {
        for z in [Zone::Battlefield, Zone::Graveyard] {
            g.create_object_from_definition(&donor, player, z);
        }
        let land = CardDefinitionBuilder::new(CardId::new(), "Nonbasic")
            .card_types(vec![CardType::Land])
            .build();
        g.create_object_from_definition(&land, player, Zone::Battlefield);
    }
    let zone = if c.scenario == "no-fuse" {
        Zone::Hand
    } else {
        Zone::Exile
    };
    let id = g.create_object_from_definition(l, A, zone);
    if matches!(l.card.name.as_str(), "Failure" | "Reduce" | "Refuse") {
        let other = g.create_object_from_definition(&donor, B, Zone::Stack);
        g.push_to_stack(StackEntry::new(other, B));
    }
    let methods = |g: &GameState| {
        ironsmith::compute_legal_actions(g, A)
            .unwrap()
            .into_iter()
            .filter_map(|a| match a {
                LegalAction::CastSpell {
                    spell_id,
                    casting_method,
                    ..
                } if spell_id == id => Some(casting_method),
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    if zone == Zone::Exile {
        assert!(methods(g).is_empty());
        g.effect_store
            .grant_registry
            .grant_to_filter_until_end_of_turn(
                ObjectFilter::default(),
                zone,
                A,
                Grantable::play_from(),
                src,
                g.turn.turn_number,
            );
    }
    let choices = methods(g);
    assert!(!choices.is_empty(), "No half was legally castable");
    assert!(
        choices
            .iter()
            .all(|m| !matches!(m.origin_method(), CastingMethod::Fuse))
    );
    if c.scenario == "aftermath-exile" {
        assert!(choices.iter().all(|m| !matches!(
            m.origin_method(),
            CastingMethod::SplitOtherHalf | CastingMethod::SplitOtherHalfPlayFrom { .. }
        )));
    }
}

fn events(g: &mut GameState, observer: ObjectId) -> usize {
    let mut q = TriggerQueue::new();
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    q.entries.iter().filter(|t| t.source == observer).count()
}

fn room(g: &mut GameState, c: &Case, l: &CardDefinition) {
    let fully = c.scenario == "full-trigger";
    let kind = if fully {
        KeywordActionKind::FullyUnlockRoom
    } else {
        KeywordActionKind::UnlockDoor
    };
    let observer = CardDefinitionBuilder::new(CardId::new(), "Room observer")
        .card_types(vec![CardType::Artifact])
        .with_ability(Ability::triggered(
            Trigger::keyword_action(kind, PlayerFilter::You),
            vec![Effect::gain_life(1)],
        ))
        .build();
    let src = g.create_object_from_definition(&observer, A, Zone::Battlefield);
    let old = g.create_object_from_definition(l, A, Zone::Graveyard);
    let stable = g.object(old).unwrap().stable_id;
    g.push_to_stack(StackEntry::ability(
        src,
        A,
        vec![Effect::new(MoveToZoneEffect::new(
            ChooseSpec::SpecificObject(old),
            Zone::Battlefield,
            false,
        ))],
    ));
    resolve_stack_entry(g).unwrap();
    let id = g.find_object_by_stable_id(stable).unwrap();
    assert_eq!(g.object(id).unwrap().zone, Zone::Battlefield);
    assert!(g.room_has_no_unlocked_door(id));
    assert!(g.current_has_subtype(id, Subtype::Room));
    assert!(g.current_has_card_type(id, CardType::Enchantment));
    assert!(g.current_abilities(id).unwrap().is_empty());
    assert!(g.current_name(id).unwrap().is_empty());
    assert_eq!(events(g, src), 0);
    assert_eq!(locked_room_doors(g, id).len(), 2);
    assert!(unlocked_room_doors(g, id).is_empty());
    let unlock = |door| SpecialAction::UnlockRoomDoor { room_id: id, door };
    let first = unlock(RoomDoor::Current);
    assert!(can_perform_check(&first, g, A).is_err());
    funds(g);
    if c.scenario == "timing" {
        g.turn.active_player = B;
        assert!(can_perform_check(&first, g, A).is_err());
        g.turn.active_player = A;
        g.push_to_stack(StackEntry::ability(src, A, vec![Effect::gain_life(1)]));
        assert!(can_perform_check(&first, g, A).is_err());
        resolve_stack_entry(g).unwrap();
    }
    assert!(can_perform_check(&first, g, A).is_ok());
    perform(first, g, A, &mut First).unwrap();
    assert!(g.stack.is_empty());
    assert_eq!(events(g, src), usize::from(!fully));
    assert_eq!(g.current_name(id).as_deref(), Some(l.card.name.as_str()));
    assert_eq!(locked_room_doors(g, id), [RoomDoor::Linked]);
    assert_eq!(unlocked_room_doors(g, id), [RoomDoor::Current]);
    assert!(can_perform_check(&unlock(RoomDoor::Current), g, A).is_err());
    perform(unlock(RoomDoor::Linked), g, A, &mut First).unwrap();
    // Fractured Realm is now unlocked and doubles the observer's trigger.
    assert_eq!(
        events(g, src),
        if c.faces.iter().any(|f| f.card.name == "Fractured Realm") {
            2
        } else {
            1
        }
    );
    assert!(g.is_room_fully_unlocked(id));
    assert_eq!(unlocked_room_doors(g, id).len(), 2);
    assert!(locked_room_doors(g, id).is_empty());
    assert!(can_perform_check(&unlock(RoomDoor::Linked), g, A).is_err());
}

pub(super) fn run(c: &Case) {
    let [l, r] = c.faces.as_slice() else {
        panic!("missing split half")
    };
    let mut g = setup(c);
    match c.scenario.as_str() {
        "names" => names(&mut g, l, r),
        "discard" => discard(&mut g, l, r),
        "stack" | "cast-room" | "fuse-single" | "fuse-multicolor" => halves(c, l, r),
        "no-fuse" | "fuse-origin" | "aftermath-exile" => casting(&mut g, c, l),
        "timing" | "full-trigger" | "door-trigger" | "locked-entry" | "no-name" | "lock-domain"
        | "unlock-domain" => room(&mut g, c, l),
        _ => panic!("unhandled split case"),
    }
}
