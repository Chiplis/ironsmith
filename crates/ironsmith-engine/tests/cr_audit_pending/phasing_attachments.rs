use ironsmith::cards::builders::CardDefinitionBuilder;
use ironsmith::object::{AttachmentTarget, CounterType};
use ironsmith::{CardId, CardType, GameState, ObjectId, PlayerId, Subtype, Zone};

fn table() -> GameState {
    GameState::new(vec!["Alice".into(), "Bob".into()], 20)
}

fn aura(game: &mut GameState, seat: u8) -> ObjectId {
    let definition = CardDefinitionBuilder::new(CardId::new(), "Enchant enchantment")
        .card_types(vec![CardType::Enchantment])
        .subtypes(vec![Subtype::Aura])
        .enchants(ironsmith::ObjectFilter::enchantment())
        .build();
    game.create_object_from_definition(&definition, PlayerId::from_index(seat), Zone::Battlefield)
}

fn enchantment(game: &mut GameState) -> ObjectId {
    let definition = CardDefinitionBuilder::new(CardId::new(), "Enchantment")
        .card_types(vec![CardType::Enchantment])
        .build();
    game.create_object_from_definition(&definition, PlayerId::from_index(0), Zone::Battlefield)
}

fn attach(game: &mut GameState, child: ObjectId, host: ObjectId) {
    assert!(game.attach_object_to_target(child, AttachmentTarget::Object(host)));
}

#[test]
fn an_indirect_attachment_waits_for_its_host_even_when_explicitly_told_to_phase_in() {
    let mut game = table();
    let host = enchantment(&mut game);
    let child = aura(&mut game, 1);
    let outer = aura(&mut game, 0);
    attach(&mut game, child, host);
    attach(&mut game, outer, child);
    game.object_mut(outer)
        .unwrap()
        .counters
        .insert(CounterType::Charge, 2);
    game.phase_out_simultaneously(&[outer, host, child]);
    game.phase_in_simultaneously(&[child, outer]);
    assert!(game.is_phased_out(child));
    assert!(game.is_phased_out(outer));
    game.phase_in(host);
    for id in [host, child, outer] {
        assert!(!game.is_phased_out(id));
    }
    assert_eq!(
        game.object(outer)
            .unwrap()
            .counters
            .get(&CounterType::Charge),
        Some(&2)
    );
    assert_eq!(
        game.object(child).unwrap().attached_to,
        Some(AttachmentTarget::Object(host))
    );
}

#[test]
fn phasing_prohibitions_apply_to_each_attachment_and_its_descendants() {
    let mut game = table();
    let root = enchantment(&mut game);
    let child = aura(&mut game, 1);
    let outer = aura(&mut game, 0);
    attach(&mut game, child, root);
    attach(&mut game, outer, child);
    game.effect_store.cant_effects.cant_phase_out.insert(child);
    game.phase_out(root);
    assert!(game.is_phased_out(root));
    assert!(!game.is_phased_out(child));
    assert!(!game.is_phased_out(outer));
    game.phase_in(root);
    game.effect_store.cant_effects.cant_phase_out.clear();
    game.phase_out(root);
    game.effect_store.cant_effects.cant_phase_in.insert(child);
    game.phase_in(root);
    assert!(!game.is_phased_out(root));
    assert!(game.is_phased_out(child));
    assert!(game.is_phased_out(outer));
}

#[test]
fn a_directly_selected_descendant_can_phase_out_across_a_prohibited_attachment() {
    let mut game = table();
    let root = enchantment(&mut game);
    let middle = aura(&mut game, 0);
    let child = aura(&mut game, 1);
    attach(&mut game, middle, root);
    attach(&mut game, child, middle);
    game.effect_store.cant_effects.cant_phase_out.insert(middle);
    game.phase_out_simultaneously(&[child, root]);
    assert!(game.is_phased_out(child));
    // The selected child belongs to Bob. Its ordinary untap step can
    // return it even though Alice's host remains phased out.
    game.turn.active_player = PlayerId::from_index(1);
    ironsmith::turn::execute_untap_step_with(
        &mut game,
        &mut ironsmith::decision::SelectFirstDecisionMaker,
    )
    .unwrap();
    assert!(!game.is_phased_out(child));
    assert!(!game.is_phased_out(middle));
    assert!(game.is_phased_out(root));
}

#[test]
fn mutually_attached_auras_phase_out_indirectly_even_when_all_are_selected() {
    for select_both in [true, false] {
        let mut game = table();
        let a = aura(&mut game, 0);
        let b = aura(&mut game, 1);
        attach(&mut game, a, b);
        attach(&mut game, b, a);
        if select_both {
            game.phase_out_simultaneously(&[a, b]);
        } else {
            game.phase_out(a);
        }
        assert!(game.is_phased_out(a) && game.is_phased_out(b));
        game.phase_in_simultaneously(&[a, b]);
        assert!(game.is_phased_out(a) && game.is_phased_out(b));
    }
}

#[test]
fn only_an_aura_equipment_or_fortification_follows_a_phasing_host() {
    let mut game = table();
    let host = enchantment(&mut game);
    let attachment = aura(&mut game, 1);
    attach(&mut game, attachment, host);
    // Losing its Aura subtype and phasing the host are consecutive effects.
    // No state-based action has yet detached the former Aura (CR 704.4).
    game.object_mut(attachment).unwrap().subtypes.clear();
    game.phase_out(host);
    assert!(game.is_phased_out(host));
    assert!(!game.is_phased_out(attachment));
}

#[test]
fn a_phase_in_prohibition_keeps_an_indirect_attachment_out_when_its_host_returns() {
    let mut game = table();
    let host = enchantment(&mut game);
    let attachment = aura(&mut game, 1);
    attach(&mut game, attachment, host);
    game.phase_out(host);
    game.effect_store
        .cant_effects
        .cant_phase_in
        .insert(attachment);
    game.phase_in(host);
    assert!(!game.is_phased_out(host));
    assert!(game.is_phased_out(attachment));
    assert_eq!(
        game.object(attachment).unwrap().attached_to,
        Some(AttachmentTarget::Object(host))
    );
}
