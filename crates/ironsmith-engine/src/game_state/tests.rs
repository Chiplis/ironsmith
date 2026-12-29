use super::*;
use crate::cards::CardDefinitionBuilder;
use crate::ids::CardId;
use crate::types::CardType;

#[test]
fn borrowed_legality_root_isolates_randomness_and_typed_simulation_failures() {
    use crate::decision::with_complete_legality_query;
    let mut game = GameState::new(vec!["A".into(), "B".into()], 20);
    game.refresh_continuous_state().unwrap();
    let next = game.clone().next_random_u64();
    let result = with_complete_legality_query(&game, |checked| {
        assert!(std::ptr::eq(checked, &game));
        assert_eq!(checked.next_random_u64(), next);
        let nested = with_complete_legality_query(checked, |inner| {
            assert!(!std::ptr::eq(checked, inner));
            let branch = inner.clone();
            let error = crate::effects::tokens::resources::limit("simulated", 2, 1);
            branch.record_token_resource_failure(&error);
            Ok(())
        });
        assert!(nested.is_err());
        assert!(checked.token_resource_failure().is_some());
        Ok(())
    });
    assert!(matches!(
        result,
        Err(crate::effects::ExecutionError::ResourceLimitExceeded { .. })
    ));
    assert!(game.token_resource_failure().is_none());
    assert!(game.can_lend_legality_root());
    assert_eq!(game.next_random_u64(), next);
    let (root, meter) = game.begin_token_resource_scope();
    assert!(root);
    with_complete_legality_query(&game, |inner| {
        assert!(!std::ptr::eq(&game, inner));
        Ok(())
    })
    .unwrap();
    assert!(!game.begin_token_resource_scope().0);
    game.end_token_resource_scope(root, &meter);
}

#[test]
fn borrowed_legality_root_keeps_replay_queues_and_restores_on_unwind() {
    use crate::decision::with_complete_legality_query;
    let mut game = GameState::new(vec!["A".into(), "B".into()], 20);
    game.refresh_continuous_state().unwrap();
    let next = game.clone().next_random_u64();
    let panic = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let _ = with_complete_legality_query::<()>(&game, |checked| {
            checked.next_random_u64();
            panic!("aborted menu");
        });
    }));
    assert!(panic.is_err());
    assert!(game.can_lend_legality_root());
    assert_eq!(game.next_random_u64(), next);
    let expected = game.clone().next_random_u64();
    with_complete_legality_query(&game, |checked| {
        checked.queue_transcript_random_seeds([999]);
        Ok(())
    })
    .unwrap();
    assert_eq!(game.next_random_u64(), expected);
    game.queue_transcript_random_seeds([123]);
    with_complete_legality_query(&game, |checked| {
        assert!(!std::ptr::eq(&game, checked));
        assert_eq!(checked.next_random_u64(), 123);
        Ok(())
    })
    .unwrap();
    assert_eq!(game.next_random_u64(), 123);
}

#[test]
fn replay_inputs_and_designations_are_independent_across_checkpoints() {
    let mut game = GameState::new(vec!["Alice".into(), "Bob".into()], 20);
    let alice = PlayerId::from_index(0);
    assert_eq!(game.take_forced_die_roll(), None);
    assert_eq!(game.take_forced_coin_flip(), None);
    assert_eq!(game.verified_hidden_library_epoch_error(), None);
    game.next_random_u64();
    assert!(game.runtime_cache.replay.get().is_none());

    game.force_next_die_roll(4);
    game.force_next_coin_flip(ironsmith_core::CoinFace::Tails);
    game.queue_transcript_random_seeds([11, 22]);
    let mut branch = game.clone();
    assert_eq!(branch.take_forced_die_roll(), Some(4));
    assert_eq!(branch.take_forced_coin_flip(), Some(ironsmith_core::CoinFace::Tails));
    assert_eq!(branch.next_random_u64(), 11);
    branch.force_next_die_roll(6);
    assert!(branch.grant_citys_blessing(alice));

    assert!(!game.has_citys_blessing(alice));
    assert_eq!(game.take_forced_die_roll(), Some(4));
    assert_eq!(game.take_forced_die_roll(), None);
    assert_eq!(game.take_forced_coin_flip(), Some(ironsmith_core::CoinFace::Tails));
    assert_eq!(game.next_random_u64(), 11);
    assert_eq!(game.next_random_u64(), 22);
    assert_eq!(branch.next_random_u64(), 22);
    assert_eq!(branch.take_forced_die_roll(), Some(6));
}

#[test]
fn shuffled_exile_piles_keep_separate_tops_and_end_previous_look_permissions() {
    let mut game = GameState::new(vec!["Alice".into(), "Bob".into()], 20);
    let alice = PlayerId::from_index(0);
    let bob = PlayerId::from_index(1);
    let card = crate::card::CardBuilder::new(CardId::new(), "Pile member").build();
    let source = game.create_object_from_card(&card, alice, Zone::Battlefield);
    let other = game.create_object_from_card(&card, bob, Zone::Battlefield);
    let mut make_pile = |source, exiler, size| {
        let mut cards = Vec::new();
        for _ in 0..size {
            let id = game.create_object_from_card(&card, alice, Zone::Exile);
            game.set_face_down(id);
            game.grant_face_down_exile_view(id, bob);
            game.add_exiled_with_source_link(source, id);
            game.record_source_exiler(id, exiler);
            cards.push(id);
        }
        game.shuffle_face_down_exile_pile(cards.clone());
        cards
    };
    let first = make_pile(source, alice, 3);
    let second = make_pile(source, bob, 2);
    let unrelated = make_pile(other, alice, 1);
    for &id in first.iter().chain(&second) {
        assert!(!game.can_player_look_at_face_down_exiled_card(id, bob));
    }
    let eligible: Vec<_> = first.iter().chain(&second).copied().collect();
    game.grant_face_down_exile_view(first[1], bob);
    for selected in [vec![first[0], first[1]], vec![first[1], first[0]]] {
        let before = game.irreversible_random_count();
        let moved = game.randomize_uninspected_exile_choices(bob, selected, &eligible);
        assert_eq!(moved.len(), 2);
        assert!(moved.contains(&first[1]));
        assert!(moved.iter().all(|member| first.contains(member)));
        assert_eq!(game.irreversible_random_count(), before + 1);
    }
    let top = game.top_cards_of_exiled_piles(game.get_exiled_with_source_links(source), Some(alice))[0];
    assert!(first.contains(&top));
    let bob_top = game.top_cards_of_exiled_piles(game.get_exiled_with_source_links(source), Some(bob))[0];
    assert!(second.contains(&bob_top));
    assert_eq!(game.top_cards_of_exiled_piles(game.get_exiled_with_source_links(source), None), vec![top, bob_top]);
    assert_eq!(game.top_cards_of_exiled_piles(game.get_exiled_with_source_links(other), None), unrelated);
    let in_hand = game.move_object(top, Zone::Hand, crate::events::EventCause::effect()).unwrap();
    game.move_object(in_hand, Zone::Exile, crate::events::EventCause::effect()).unwrap();
    let next = game.top_cards_of_exiled_piles(game.get_exiled_with_source_links(source), Some(alice));
    assert_eq!(next.len(), 1);
    assert!(first.contains(&next[0]) && next[0] != top);
    assert_eq!(game.top_cards_of_exiled_piles(game.get_exiled_with_source_links(source), Some(bob)), vec![bob_top]);
}

#[test]
fn source_leave_returns_only_cards_with_an_actual_duration_receipt() {
    let mut game = GameState::new(vec!["Alice".into(), "Bob".into()], 20);
    let alice = PlayerId::from_index(0);
    let bob = PlayerId::from_index(1);
    let creature = CardDefinitionBuilder::new(CardId::new(), "Exile duration member")
        .card_types(vec![CardType::Creature])
        .build();
    let source = game.create_object_from_definition(&creature, alice, Zone::Battlefield);
    let battlefield_return = game.create_object_from_definition(&creature, bob, Zone::Exile);
    let unrelated = game.create_object_from_definition(&creature, bob, Zone::Exile);
    let hand_return = game.create_object_from_definition(&creature, alice, Zone::Exile);
    game.add_exiled_with_source_link_returning_to(source, battlefield_return, Zone::Battlefield);
    game.add_exiled_with_source_link(source, unrelated);
    game.add_exiled_with_source_link_returning_to(source, hand_return, Zone::Hand);
    game.mark_return_exiled_when_source_leaves(source);

    game.return_exiled_for_source_leave(source);
    assert_eq!(game.auxiliary_tracking.pending_duration_end_returns,
        vec![vec![(source, vec![(battlefield_return, Zone::Battlefield), (hand_return, Zone::Hand)])]]);
    // The pending original moves still own their exile membership. Calling
    // the duration owner again cannot duplicate the scheduled returns.
    game.return_exiled_for_source_leave(source);
    assert_eq!(game.auxiliary_tracking.pending_duration_end_returns.len(), 1);
    let mut choices = crate::decision::SelectFirstDecisionMaker;
    game.process_pending_duration_end_returns(&mut choices).unwrap();
    assert!(game.object(unrelated).is_some_and(|object| object.zone == Zone::Exile));
    assert_eq!(game.get_exiled_with_source_links(source), &[unrelated]);
    assert_eq!(game.battlefield.iter().filter(|id|
        game.object(**id).is_some_and(|object| object.owner == bob)).count(), 1);
    assert_eq!(game.player(alice).unwrap().hand.len(), 1);
}

#[test]
fn full_game_action_history_shares_records_and_isolates_branch_appends() {
    let mut game = GameState::new(vec!["Alice".into(), "Bob".into()], 20);
    let alice = PlayerId::from_index(0);
    let bob = PlayerId::from_index(1);
    let record_loss = |game: &mut GameState, player, amount| {
        game.record_turn_history_event(&crate::triggers::TriggerEvent::new(
            crate::events::LifeLossEvent::new(player, amount, false),
            crate::provenance::ProvNodeId::default(),
        ));
    };
    let losses = |game: &GameState, player| {
        game.action_history_for_player(player)
            .filter_map(|record| record.event.downcast::<crate::events::LifeLossEvent>())
            .map(|event| event.amount).collect::<Vec<_>>()
    };
    for amount in 1..=130 { record_loss(&mut game, alice, amount); }
    let mut left = game.clone();
    let mut right = game.clone();
    assert!(std::ptr::eq(game.action_history_for_player(alice).next().unwrap(),
        left.action_history_for_player(alice).next().unwrap()),
        "cloning a game must share immutable full-game records");
    record_loss(&mut left, alice, 131);
    record_loss(&mut right, alice, 132);
    record_loss(&mut left, bob, 9);
    assert_eq!(losses(&game, alice), (1..=130).collect::<Vec<_>>());
    assert_eq!(losses(&left, alice), (1..=131).collect::<Vec<_>>());
    let mut expected_right = (1..=130).collect::<Vec<_>>();
    expected_right.push(132);
    assert_eq!(losses(&right, alice), expected_right);
    assert_eq!(losses(&left, bob), vec![9]);
    assert!(losses(&game, bob).is_empty());
    assert!(losses(&right, bob).is_empty());
    left.next_turn();
    assert_eq!(losses(&left, alice), (1..=131).collect::<Vec<_>>(),
        "completed-turn cleanup must retain the full ordered action history");
    assert!(std::ptr::eq(game.action_history_for_player(alice).next().unwrap(),
        left.action_history_for_player(alice).next().unwrap()),
        "appending to a branch must not copy older snapshots");
}

#[test]
fn current_turn_extra_provenance_tracks_the_selected_turn_after_queue_consumption() {
    let mut game = GameState::new(vec!["Alice".into(), "Bob".into()], 20);
    let alice = PlayerId::from_index(0);
    let bob = PlayerId::from_index(1);

    assert_eq!(game.turn.active_player, alice);
    assert!(!game.turn_store.current_turn_is_extra);

    game.turn_store.extra_turns.push(alice);
    game.next_turn();

    assert_eq!(game.turn.active_player, alice);
    assert!(game.turn_store.extra_turns.is_empty());
    assert!(
        game.turn_store.current_turn_is_extra,
        "the active turn must retain its provenance after it leaves the queue"
    );

    game.next_turn();

    assert_eq!(game.turn.active_player, bob);
    assert!(!game.turn_store.current_turn_is_extra);
}

#[test]
fn skipped_extra_turn_does_not_mark_the_following_normal_turn_as_extra() {
    let mut game = GameState::new(vec!["Alice".into(), "Bob".into()], 20);
    let alice = PlayerId::from_index(0);
    let bob = PlayerId::from_index(1);

    game.turn_store.extra_turns.push(alice);
    game.turn_store.skip_next_turn.insert(alice);
    game.next_turn();

    assert_eq!(game.turn.active_player, bob);
    assert!(game.turn_store.extra_turns.is_empty());
    assert!(!game.turn_store.current_turn_is_extra);
}

#[test]
fn grand_melee_keeps_real_extra_turn_provenance_separate_from_lane_scheduling() {
    let mut game = GameState::new(
        vec![
            "Alice".into(),
            "Bob".into(),
            "Charlie".into(),
            "Dana".into(),
        ],
        20,
    );
    let alice = PlayerId::from_index(0);
    let bob = PlayerId::from_index(1);
    let seats = (0..4).map(PlayerId::from_index).collect::<Vec<_>>();
    game.restore_grand_melee_with_starting_player(seats, alice)
        .expect("four-player Grand Melee should initialize");

    game.turn_store.extra_turns.push(alice);
    game.next_turn();

    assert_eq!(game.turn.active_player, alice);
    assert!(game.turn_store.current_turn_is_extra);

    game.next_turn();

    assert_eq!(game.turn.active_player, bob);
    assert!(
        !game.turn_store.current_turn_is_extra,
        "Grand Melee's internal lane queue must not label an ordinary turn extra"
    );
}

#[test]
fn name_sticker_character_count_is_case_insensitive_and_additive() {
    let mut game = GameState::new(vec!["Alice".to_string()], 20);
    let alice = PlayerId::from_index(0);
    let card = crate::card::CardBuilder::new(CardId::from_raw(70_001), "Sticker Host")
        .card_types(vec![CardType::Enchantment])
        .build();
    let host = game.create_object_from_card(&card, alice, Zone::Battlefield);

    game.put_name_sticker_on_object(host, "Cool");
    game.put_name_sticker_on_object(host, "ROBOT");
    game.put_sticker_on_object(host, KeywordActionKind::ArtSticker);

    assert_eq!(game.name_sticker_character_count_on_object(host, 'o'), 4);
    assert_eq!(game.name_sticker_character_count_on_object(host, 'O'), 4);
    assert_eq!(
        game.sticker_count_on_object(host, KeywordActionKind::Sticker, None),
        3
    );

    let ctx = crate::effects::ExecutionContext::new_default(host, alice);
    let value = crate::effect::Value::NameStickerCharacterCountOnSource {
        character: 'o',
        surface: None,
    };
    assert_eq!(crate::effects::resolve_value(&game, &value, &ctx), Ok(4));
}

#[test]
fn shuffle_slice_marks_irreversible_random_usage() {
    let game = GameState::new(vec!["Alice".to_string(), "Bob".to_string()], 20);
    let before = game.irreversible_random_count();
    let mut values = vec![1, 2, 3, 4];

    game.shuffle_slice(&mut values);

    assert_eq!(
        game.irreversible_random_count(),
        before + 1,
        "gameplay shuffles should mark the action chain as irreversible"
    );
}

#[test]
fn setting_the_starting_player_rotates_seating_without_consuming_randomness() {
    let names = ["Alice", "Bob", "Charlie", "Diana"]
        .map(str::to_string)
        .to_vec();
    let mut game = GameState::new(names, 20);
    let before = game.irreversible_random_count();

    game.set_starting_player(PlayerId::from_index(2));

    assert_eq!(
        game.turn_store.turn_order,
        vec![
            PlayerId::from_index(2),
            PlayerId::from_index(3),
            PlayerId::from_index(0),
            PlayerId::from_index(1),
        ],
        "seating is only rotated, so each player keeps the same neighbours"
    );
    assert_eq!(game.turn.active_player, PlayerId::from_index(2));
    assert_eq!(game.turn.priority_player, Some(PlayerId::from_index(2)));
    assert_eq!(
        game.irreversible_random_count(),
        before,
        "restoring a known starting seat must not consume match randomness"
    );
}

#[test]
fn randomizing_the_starting_player_follows_the_match_seed() {
    let seat_for_seed = |seed: u64| {
        let mut game = GameState::new(["Alice", "Bob", "Charlie"].map(str::to_string).to_vec(), 20);
        game.set_random_seed(seed);
        let chosen = game
            .randomize_starting_player()
            .expect("a seated game always has a starting player");
        assert_eq!(game.turn.active_player, chosen);
        assert_eq!(game.turn_store.turn_order.first().copied(), Some(chosen));
        chosen
    };

    let seats = (1..=32u64).map(seat_for_seed).collect::<Vec<_>>();
    assert!(
        seats.iter().any(|seat| *seat != seats[0]),
        "the draw must reach more than one seat: {seats:?}"
    );
    for (index, seed) in (1..=32u64).enumerate() {
        assert_eq!(
            seat_for_seed(seed),
            seats[index],
            "the same seed must always pick the same starting seat"
        );
    }
}

#[test]
fn cloned_hypothetical_state_does_not_burn_real_object_ids() {
    let mut game = GameState::new(vec!["Alice".to_string()], 20);
    let first = game.new_object_id();
    let next_before_clone = game.next_object_id_counter();

    let mut hypothetical = game.clone();
    assert_eq!(
        hypothetical.new_object_id(),
        ObjectId::from_raw(next_before_clone)
    );
    assert_eq!(
        hypothetical.new_object_id(),
        ObjectId::from_raw(next_before_clone + 1)
    );

    assert_eq!(game.next_object_id_counter(), next_before_clone);
    assert_eq!(game.new_object_id(), ObjectId::from_raw(first.0 + 1));
}

#[test]
fn cloned_state_shares_battlefield_flags_until_mutation() {
    let mut game = GameState::new(vec!["Alice".to_string()], 20);
    let first = ObjectId::from_raw(10_001);
    let second = ObjectId::from_raw(10_002);

    game.keep_damage_marked(first);
    let mut hypothetical = game.clone();

    assert!(Arc::ptr_eq(
        &game.battlefield_flags,
        &hypothetical.battlefield_flags
    ));

    hypothetical.keep_damage_marked(second);

    assert!(!Arc::ptr_eq(
        &game.battlefield_flags,
        &hypothetical.battlefield_flags
    ));
    assert!(game.damage_persists_on(first));
    assert!(!game.damage_persists_on(second));
    assert!(hypothetical.damage_persists_on(first));
    assert!(hypothetical.damage_persists_on(second));
}

#[test]
fn native_regeneration_history_is_isolated_and_expires_at_cleanup() {
    let mut game = GameState::new(vec!["Alice".into()], 20);
    let alice = PlayerId::from_index(0);
    let definition = CardDefinitionBuilder::new(CardId::new(), "Regeneration state fixture")
        .card_types(vec![CardType::Artifact]).build();
    let object = game.create_object_from_definition(&definition, alice, Zone::Battlefield);
    let departed = ObjectId::from_raw(77_001);
    game.add_regeneration_shield(object, 2);
    // Departed incarnations retain this-turn history until cleanup.
    game.battlefield_flags_mut().regenerated_this_turn.insert(departed, 3);
    let mut branch = game.clone();
    assert!(branch.use_regeneration_shield(object));
    assert_eq!(game.regeneration_shield_count(object), 2);
    assert_eq!(branch.regeneration_shield_count(object), 1);
    assert_eq!(game.regenerated_this_turn_count(departed), 3);
    branch.cleanup_damage_and_regeneration_end_of_turn();
    assert_eq!(branch.regeneration_shield_count(object), 0);
    assert_eq!(branch.regenerated_this_turn_count(departed), 0);
    assert_eq!(game.regeneration_shield_count(object), 2);
    assert_eq!(game.regenerated_this_turn_count(departed), 3);
}

#[test]
fn cloned_state_cows_regeneration_shields() {
    let mut game = GameState::new(vec!["Alice".to_string()], 20);
    let object = ObjectId::from_raw(10_003);

    game.add_regeneration_shield(object, 2);
    let mut hypothetical = game.clone();

    assert!(Arc::ptr_eq(
        &game.battlefield_flags,
        &hypothetical.battlefield_flags
    ));
    assert!(hypothetical.use_regeneration_shield(object));

    assert!(!Arc::ptr_eq(
        &game.battlefield_flags,
        &hypothetical.battlefield_flags
    ));
    assert_eq!(game.regeneration_shield_count(object), 2);
    assert_eq!(game.regenerated_this_turn_count(object), 0);
    assert_eq!(hypothetical.regeneration_shield_count(object), 1);
    assert_eq!(hypothetical.regenerated_this_turn_count(object), 1);
}

#[test]
fn cloned_state_cows_hot_battlefield_maps() {
    let mut game = GameState::new(vec!["Alice".to_string()], 20);
    let tapped = ObjectId::from_raw(10_021);
    let damaged = ObjectId::from_raw(10_022);
    let summoning_sick = ObjectId::from_raw(10_023);
    let monstrous = ObjectId::from_raw(10_024);
    let suspected_card = CardDefinitionBuilder::new(CardId::new(), "Suspected clone fixture")
        .card_types(vec![CardType::Creature]).build();
    let suspected = game.create_object_from_definition(
        &suspected_card, PlayerId::from_index(0), Zone::Battlefield,
    );

    game.tap(tapped);
    game.mark_damage(damaged, 2);
    let mut hypothetical = game.clone();

    assert!(Arc::ptr_eq(
        &game.battlefield_flags,
        &hypothetical.battlefield_flags
    ));

    hypothetical.set_summoning_sick(summoning_sick);
    hypothetical.mark_damage(damaged, 3);
    hypothetical.set_monstrous(monstrous);
    hypothetical.set_suspected(suspected);

    assert!(!Arc::ptr_eq(
        &game.battlefield_flags,
        &hypothetical.battlefield_flags
    ));
    assert!(game.is_tapped(tapped));
    assert_eq!(game.damage_on(damaged), 2);
    assert!(!game.is_summoning_sick(summoning_sick));
    assert!(!game.is_monstrous(monstrous));
    assert!(!game.is_suspected(suspected));

    assert!(hypothetical.is_tapped(tapped));
    assert_eq!(hypothetical.damage_on(damaged), 5);
    assert!(hypothetical.is_summoning_sick(summoning_sick));
    assert!(hypothetical.is_monstrous(monstrous));
    assert!(hypothetical.is_suspected(suspected));
}

#[test]
fn summoning_sickness_change_rebuilds_continuous_state() {
    use crate::ability::Ability;
    use crate::card::PowerToughness;
    use crate::static_abilities::{StaticAbility, StaticAbilityId};
    use crate::target::ObjectFilter;
    use crate::zone::Zone;

    let mut game = GameState::new(vec!["Alice".to_string()], 20);
    let alice = PlayerId::from_index(0);
    let banner = CardDefinitionBuilder::new(CardId::from_raw(10_026), "Haste Banner")
        .card_types(vec![CardType::Artifact])
        .with_ability(Ability::static_ability(StaticAbility::grant_ability(
            ObjectFilter::creature().you_control(),
            StaticAbility::haste(),
        )))
        .build();
    let bear = CardDefinitionBuilder::new(CardId::from_raw(10_027), "Cache Bear")
        .card_types(vec![CardType::Creature])
        .power_toughness(PowerToughness::fixed(2, 2))
        .build();

    game.create_object_from_definition(&banner, alice, Zone::Battlefield);
    let bear_id = game.create_object_from_definition(&bear, alice, Zone::Battlefield);
    game.set_summoning_sick(bear_id);
    game.refresh_continuous_state().expect("test continuous state refresh succeeds");

    assert!(game.continuous_state_is_clean());
    assert!(game.current_has_static_ability_id(bear_id, StaticAbilityId::Haste));

    game.remove_summoning_sickness(bear_id);

    // No per-object recompute: a full layer pass is the only derivation that
    // stays correct when objects' characteristics depend on each other.
    assert!(!game.continuous_state_is_clean());
    game.refresh_continuous_state().expect("test continuous state refresh succeeds");
    assert!(game.current_has_static_ability_id(bear_id, StaticAbilityId::Haste));
}

#[test]
fn turn_context_neutral_effects_reuse_characteristic_cache_across_phase_changes() {
    use crate::card::PowerToughness;
    use crate::continuous::{ContinuousEffect, EffectTarget, Modification};
    use crate::zone::Zone;

    let mut game = GameState::new(vec!["Alice".to_string()], 20);
    let alice = PlayerId::from_index(0);
    let source = CardDefinitionBuilder::new(CardId::from_raw(10_028), "Plain Anthem")
        .card_types(vec![CardType::Enchantment])
        .build();
    let bear = CardDefinitionBuilder::new(CardId::from_raw(10_029), "Cache Bear")
        .card_types(vec![CardType::Creature])
        .power_toughness(PowerToughness::fixed(2, 2))
        .build();

    let source_id = game.create_object_from_definition(&source, alice, Zone::Battlefield);
    let bear_id = game.create_object_from_definition(&bear, alice, Zone::Battlefield);
    game.effect_store
        .continuous_effects
        .add_effect(ContinuousEffect::new(
            source_id,
            alice,
            EffectTarget::AllCreatures,
            Modification::ModifyPowerToughness {
                power: 1,
                toughness: 1,
            },
        ));
    game.refresh_continuous_state().expect("test continuous state refresh succeeds");

    assert_eq!(
        game.calculated_characteristics(bear_id)
            .expect("bear should have characteristics")
            .power,
        Some(3)
    );
    let after_first_lookup = game.work_counters();

    game.turn.phase = Phase::FirstMain;
    game.turn.step = None;

    assert_eq!(
        game.calculated_characteristics(bear_id)
            .expect("bear should have characteristics")
            .power,
        Some(3)
    );
    let after_phase_change_lookup = game.work_counters();
    assert_eq!(
        after_phase_change_lookup.characteristics_full_recomputes,
        after_first_lookup.characteristics_full_recomputes,
        "turn-context-neutral effects should not force a new characteristic pass"
    );
}

#[test]
fn absent_payment_restriction_skips_layered_battlefield_scans() {
    use crate::card::PowerToughness;
    use crate::continuous::{ContinuousEffect, EffectTarget, Modification};
    use crate::static_abilities::StaticAbility;
    use crate::zone::Zone;

    let mut game = GameState::new(vec!["Alice".to_string(), "Bob".to_string()], 20);
    let alice = PlayerId::from_index(0);
    let creature = CardDefinitionBuilder::new(CardId::from_raw(10_032), "Layered Creature")
        .card_types(vec![CardType::Creature])
        .power_toughness(PowerToughness::fixed(2, 2))
        .build();
    let ids = (0..96)
        .map(|_| game.create_object_from_definition(&creature, alice, Zone::Battlefield))
        .collect::<Vec<_>>();
    game.effect_store
        .continuous_effects
        .add_effect(ContinuousEffect::new(
            ids[0],
            alice,
            EffectTarget::AllCreatures,
            Modification::ModifyPowerToughness {
                power: 1,
                toughness: 1,
            },
        ));
    game.effect_store
        .continuous_effects
        .add_effect(ContinuousEffect::new(
            ids[1],
            alice,
            EffectTarget::AllCreatures,
            Modification::AddAbility(StaticAbility::flying()),
        ));
    game.refresh_continuous_state().expect("test continuous state refresh succeeds");
    let before = game.work_counters();

    for _ in 0..4 {
        assert!(!game.player_cant_pay_life_to_cast_or_activate(alice));
        assert!(!game.player_cant_sacrifice_nonland_to_cast_or_activate(alice));
    }

    let after = game.work_counters();
    assert_eq!(
        after.characteristics_full_recomputes, before.characteristics_full_recomputes,
        "an absent restriction should not calculate every permanent's characteristics"
    );
    assert_eq!(
        after.dependency_sorts, before.dependency_sorts,
        "an absent restriction should not run per-permanent dependency sorts"
    );
}

#[test]
fn payment_restriction_presence_cache_invalidates_for_printed_ability_changes() {
    use crate::ability::Ability;
    use crate::card::PowerToughness;
    use crate::static_abilities::StaticAbility;
    use crate::zone::Zone;

    let mut game = GameState::new(vec!["Alice".to_string()], 20);
    let alice = PlayerId::from_index(0);
    let creature = CardDefinitionBuilder::new(CardId::from_raw(10_033), "Restriction Source")
        .card_types(vec![CardType::Creature])
        .power_toughness(PowerToughness::fixed(2, 2))
        .build();
    let source = game.create_object_from_definition(&creature, alice, Zone::Battlefield);
    game.refresh_continuous_state().expect("test continuous state refresh succeeds");
    assert!(!game.player_cant_pay_life_to_cast_or_activate(alice));

    game.object_mut(source)
        .expect("restriction source should exist")
        .abilities_mut()
        .push(Ability::static_ability(
            StaticAbility::cant_pay_life_or_sacrifice_nonland_for_cast_or_activate(),
        ));

    assert!(game.player_cant_pay_life_to_cast_or_activate(alice));
    assert!(game.player_cant_sacrifice_nonland_to_cast_or_activate(alice));
}

#[test]
fn continuously_granted_payment_restriction_uses_layered_characteristics() {
    use crate::card::PowerToughness;
    use crate::continuous::{ContinuousEffect, EffectTarget, Modification};
    use crate::static_abilities::StaticAbility;
    use crate::zone::Zone;

    let mut game = GameState::new(vec!["Alice".to_string()], 20);
    let alice = PlayerId::from_index(0);
    let creature = CardDefinitionBuilder::new(CardId::from_raw(10_034), "Granted Restriction")
        .card_types(vec![CardType::Creature])
        .power_toughness(PowerToughness::fixed(2, 2))
        .build();
    let source = game.create_object_from_definition(&creature, alice, Zone::Battlefield);
    let target = game.create_object_from_definition(&creature, alice, Zone::Battlefield);
    game.refresh_continuous_state().expect("test continuous state refresh succeeds");
    assert!(!game.player_cant_pay_life_to_cast_or_activate(alice));

    game.effect_store
        .continuous_effects
        .add_effect(ContinuousEffect::new(
            source,
            alice,
            EffectTarget::Specific(target),
            Modification::AddAbility(
                StaticAbility::cant_pay_life_or_sacrifice_nonland_for_cast_or_activate(),
            ),
        ));

    assert!(game.player_cant_pay_life_to_cast_or_activate(alice));
    assert!(game.player_cant_sacrifice_nonland_to_cast_or_activate(alice));
}

#[test]
fn temporary_static_grant_participates_in_sparse_cant_scan() {
    use crate::card::PowerToughness;
    use crate::static_abilities::{StaticAbility, StaticAbilityId};
    use crate::zone::Zone;

    let mut game = GameState::new(vec!["Alice".to_string()], 20);
    let alice = PlayerId::from_index(0);
    let creature = CardDefinitionBuilder::new(CardId::from_raw(10_035), "Temporary Restriction")
        .card_types(vec![CardType::Creature])
        .power_toughness(PowerToughness::fixed(2, 2))
        .build();
    let target = game.create_object_from_definition(&creature, alice, Zone::Battlefield);
    game.grant_temporary_static_ability_payload_to_object_until_end_of_turn(
        target,
        StaticAbilityId::CantBlock,
        Some(StaticAbility::cant_block()),
    );
    game.refresh_continuous_state().expect("test continuous state refresh succeeds");

    game.update_cant_effects();

    assert!(
        !game.can_block(target),
        "a temporary can't-block grant must populate the cant tracker"
    );
}

#[test]
fn active_level_grant_participates_in_sparse_cant_scan() {
    use crate::ability::LevelAbility;
    use crate::card::PowerToughness;
    use crate::object::CounterType;
    use crate::static_abilities::StaticAbility;
    use crate::zone::Zone;

    let mut game = GameState::new(vec!["Alice".to_string()], 20);
    let alice = PlayerId::from_index(0);
    let creature = CardDefinitionBuilder::new(CardId::from_raw(10_036), "Leveled Restriction")
        .card_types(vec![CardType::Creature])
        .power_toughness(PowerToughness::fixed(2, 2))
        .with_level_abilities(vec![
            LevelAbility::new(1, None).with_ability(StaticAbility::cant_block()),
        ])
        .build();
    let target = game.create_object_from_definition(&creature, alice, Zone::Battlefield);
    let _ = game.add_counters(target, CounterType::Level, 1);
    game.refresh_continuous_state().expect("test continuous state refresh succeeds");

    game.update_cant_effects();

    assert!(
        !game.can_block(target),
        "an active level-granted can't-block ability must populate the cant tracker"
    );
}

#[test]
fn set_abilities_removal_uses_layered_cant_scan() {
    use crate::ability::Ability;
    use crate::card::PowerToughness;
    use crate::continuous::{ContinuousEffect, EffectTarget, Modification};
    use crate::static_abilities::StaticAbility;
    use crate::zone::Zone;

    let mut game = GameState::new(vec!["Alice".to_string()], 20);
    let alice = PlayerId::from_index(0);
    let creature = CardDefinitionBuilder::new(CardId::from_raw(10_037), "Replaced Restriction")
        .card_types(vec![CardType::Creature])
        .power_toughness(PowerToughness::fixed(2, 2))
        .with_ability(Ability::static_ability(StaticAbility::cant_block()))
        .build();
    let target = game.create_object_from_definition(&creature, alice, Zone::Battlefield);
    game.effect_store
        .continuous_effects
        .add_effect(ContinuousEffect::new(
            target,
            alice,
            EffectTarget::Specific(target),
            Modification::SetAbilities(vec![Ability::static_ability(StaticAbility::flying())]),
        ));
    game.refresh_continuous_state().expect("test continuous state refresh succeeds");

    game.update_cant_effects();

    assert!(
        game.can_block(target),
        "SetAbilities must be able to remove a printed can't-block restriction"
    );
}

#[test]
fn active_player_filters_still_invalidate_characteristic_cache() {
    use crate::card::PowerToughness;
    use crate::continuous::{ContinuousEffect, EffectTarget, Modification};
    use crate::target::{ObjectFilter, PlayerFilter};
    use crate::zone::Zone;

    let mut game = GameState::new(vec!["Alice".to_string(), "Bob".to_string()], 20);
    let alice = PlayerId::from_index(0);
    let bob = PlayerId::from_index(1);
    let source = CardDefinitionBuilder::new(CardId::from_raw(10_030), "Active Anthem")
        .card_types(vec![CardType::Enchantment])
        .build();
    let bear = CardDefinitionBuilder::new(CardId::from_raw(10_031), "Cache Bear")
        .card_types(vec![CardType::Creature])
        .power_toughness(PowerToughness::fixed(2, 2))
        .build();

    let source_id = game.create_object_from_definition(&source, alice, Zone::Battlefield);
    let bear_id = game.create_object_from_definition(&bear, alice, Zone::Battlefield);
    game.effect_store
        .continuous_effects
        .add_effect(ContinuousEffect::new(
            source_id,
            alice,
            EffectTarget::Filter(ObjectFilter::creature().controlled_by(PlayerFilter::Active)),
            Modification::ModifyPowerToughness {
                power: 1,
                toughness: 1,
            },
        ));
    game.refresh_continuous_state().expect("test continuous state refresh succeeds");

    assert_eq!(
        game.calculated_characteristics(bear_id)
            .expect("bear should have characteristics")
            .power,
        Some(3)
    );

    game.turn.active_player = bob;

    assert_eq!(
        game.calculated_characteristics(bear_id)
            .expect("bear should have characteristics")
            .power,
        Some(2),
        "active-player-sensitive filters must recompute after active player changes"
    );
}

#[test]
fn cloned_state_cows_extended_battlefield_flags() {
    let mut game = GameState::new(vec!["Alice".to_string()], 20);
    let alice = crate::ids::PlayerId::from_index(0);
    let renowned = ObjectId::from_raw(10_004);
    let face_down = ObjectId::from_raw(10_005);
    let transformed = ObjectId::from_raw(10_006);
    let phased = game.create_object_from_definition(
        &CardDefinitionBuilder::new(CardId::new(), "Phasing Probe")
            .card_types(vec![CardType::Artifact])
            .build(),
        alice,
        Zone::Battlefield,
    );

    game.set_renowned(renowned);
    let mut hypothetical = game.clone();

    assert!(Arc::ptr_eq(
        &game.battlefield_flags,
        &hypothetical.battlefield_flags
    ));

    hypothetical.set_face_down(face_down);
    hypothetical.set_manifested(face_down);
    hypothetical.mark_transformed(transformed);
    hypothetical.phase_out(phased);

    assert!(!Arc::ptr_eq(
        &game.battlefield_flags,
        &hypothetical.battlefield_flags
    ));
    assert!(game.is_renowned(renowned));
    assert!(!game.is_face_down(face_down));
    assert!(!game.is_manifested(face_down));
    assert_eq!(game.transform_count(transformed), 0);
    assert!(!game.is_phased_out(phased));

    assert!(hypothetical.is_renowned(renowned));
    assert!(hypothetical.is_face_down(face_down));
    assert!(hypothetical.is_manifested(face_down));
    assert_eq!(hypothetical.transform_count(transformed), 1);
    assert!(hypothetical.is_phased_out(phased));
    assert_eq!(
        hypothetical.phased_out_ids().collect::<Vec<_>>(),
        vec![phased]
    );
}

#[test]
fn auspicious_starrix_mutation_count_tracks_recorded_mutate_events() {
    let mut game = GameState::new(vec!["Alice".to_string()], 20);
    let alice = crate::ids::PlayerId::from_index(0);
    let starrix = ObjectId::from_raw(10_008);

    for _ in 0..2 {
        game.record_turn_history_event(&crate::triggers::TriggerEvent::new(
            crate::events::other::MutatedEvent::new(starrix, alice),
            crate::provenance::ProvNodeId::default(),
        ));
    }
    assert_eq!(game.mutation_count(starrix), 2);

    game.clear_battlefield_state(starrix);
    assert_eq!(game.mutation_count(starrix), 0);
}

#[test]
fn cloned_state_cows_cast_permission_flags() {
    let mut game = GameState::new(vec!["Alice".to_string()], 20);
    let madness = ObjectId::from_raw(10_008);
    let foretold = ObjectId::from_raw(10_009);
    let adventure_card = CardDefinitionBuilder::new(CardId::new(), "Adventure clone fixture")
        .card_types(vec![CardType::Creature]).build();
    let adventure = game.create_object_from_definition(
        &adventure_card, PlayerId::from_index(0), Zone::Exile,
    );

    game.set_madness_exiled(madness);
    let mut hypothetical = game.clone();

    assert!(Arc::ptr_eq(
        &game.cast_permission_flags,
        &hypothetical.cast_permission_flags
    ));

    hypothetical.set_foretold(foretold);
    hypothetical.set_adventure_exiled(adventure);

    assert!(!Arc::ptr_eq(
        &game.cast_permission_flags,
        &hypothetical.cast_permission_flags
    ));
    assert!(game.is_madness_exiled(madness));
    assert!(!game.is_foretold(foretold));
    assert!(!game.is_adventure_exiled(adventure));
    assert!(hypothetical.is_madness_exiled(madness));
    assert!(hypothetical.is_foretold(foretold));
    assert!(hypothetical.is_adventure_exiled(adventure));
}

#[test]
fn cloned_state_cows_exile_tracking() {
    let mut game = GameState::new(vec!["Alice".to_string()], 20);
    let alice = PlayerId::from_index(0);
    let source = ObjectId::from_raw(10_011);
    let exiled = ObjectId::from_raw(10_012);
    let plotted = ObjectId::from_raw(10_013);
    let imprinted = ObjectId::from_raw(10_014);

    game.add_exiled_with_source_link(source, exiled);
    let mut hypothetical = game.clone();

    assert!(Arc::ptr_eq(
        &game.exile_tracking,
        &hypothetical.exile_tracking
    ));

    hypothetical.set_plotted_on_turn(plotted, alice, 7);
    hypothetical.imprint_card(source, imprinted);
    hypothetical.grant_face_down_exile_view(exiled, alice);
    hypothetical.mark_return_exiled_when_source_leaves(source);
    let group_id = hypothetical.create_linked_exile_group(
        vec![StableId::from(source)],
        Zone::Battlefield,
        false,
    );

    assert!(!Arc::ptr_eq(
        &game.exile_tracking,
        &hypothetical.exile_tracking
    ));
    assert_eq!(game.get_exiled_with_source_links(source), &[exiled]);
    assert_eq!(game.plotted_by(plotted), None);
    assert!(!game.has_imprinted_cards(source));
    assert!(!game.can_player_look_at_face_down_exiled_card(exiled, alice));
    assert_eq!(
        game.return_exiled_when_source_leaves_ids()
            .copied()
            .collect::<Vec<_>>(),
        Vec::<ObjectId>::new()
    );

    assert_eq!(hypothetical.get_exiled_with_source_links(source), &[exiled]);
    assert_eq!(hypothetical.plotted_by(plotted), Some(alice));
    assert_eq!(hypothetical.plotted_turn(plotted), Some(7));
    assert_eq!(hypothetical.get_imprinted_cards(source), &[imprinted]);
    assert!(hypothetical.can_player_look_at_face_down_exiled_card(exiled, alice));
    assert_eq!(
        hypothetical
            .return_exiled_when_source_leaves_ids()
            .copied()
            .collect::<Vec<_>>(),
        vec![source]
    );
    assert!(hypothetical.take_linked_exile_group(group_id).is_some());
}

#[test]
fn cloned_state_cows_object_annotations() {
    let mut game = GameState::new(vec!["Alice".to_string()], 20);
    let alice = PlayerId::from_index(0);
    let source = ObjectId::from_raw(10_015);
    let other_source = ObjectId::from_raw(10_016);

    assert_eq!(game.note_life_total_for_source(source, alice), Some(20));
    let mut hypothetical = game.clone();

    assert!(Arc::ptr_eq(
        &game.object_annotations,
        &hypothetical.object_annotations
    ));

    assert_eq!(
        hypothetical.note_life_total_for_source(other_source, alice),
        Some(20)
    );

    assert!(!Arc::ptr_eq(
        &game.object_annotations,
        &hypothetical.object_annotations
    ));
    assert_eq!(game.noted_life_total_for_source(source), Some(20));
    assert_eq!(game.noted_life_total_for_source(other_source), None);
    assert_eq!(hypothetical.noted_life_total_for_source(source), Some(20));
    assert_eq!(
        hypothetical.noted_life_total_for_source(other_source),
        Some(20)
    );
}

#[test]
fn cloned_state_cows_commander_tracking() {
    let mut game = GameState::new(vec!["Alice".to_string()], 20);
    let alice = PlayerId::from_index(0);
    let commander = ObjectId::from_raw(10_017);

    game.set_as_commander(commander, alice);
    let mut hypothetical = game.clone();

    assert!(Arc::ptr_eq(
        &game.commander_tracking,
        &hypothetical.commander_tracking
    ));

    hypothetical.record_commander_cast_from_command_zone(commander);
    hypothetical.decline_commander_command_zone_move(commander);

    assert!(!Arc::ptr_eq(
        &game.commander_tracking,
        &hypothetical.commander_tracking
    ));
    assert!(game.commander_objects().contains(&commander));
    assert!(hypothetical.commander_objects().contains(&commander));
    assert_eq!(game.commander_cast_count(commander), 0);
    assert!(!game.commander_command_zone_move_declined(commander));
    assert_eq!(hypothetical.commander_cast_count(commander), 1);
    assert!(hypothetical.commander_command_zone_move_declined(commander));
}

#[test]
fn cloned_state_cows_combat_transients() {
    let mut game = GameState::new(vec!["Alice".to_string(), "Bob".to_string()], 20);
    let alice = PlayerId::from_index(0);
    let bob = PlayerId::from_index(1);
    let source = ObjectId::from_raw(10_018);
    let soulbond_left = ObjectId::from_raw(10_019);
    let soulbond_right = ObjectId::from_raw(10_020);

    game.record_ninjutsu_attack_target(source, crate::combat_state::AttackTarget::Player(bob));
    let mut hypothetical = game.clone();

    assert!(Arc::ptr_eq(
        &game.combat_transients,
        &hypothetical.combat_transients
    ));

    hypothetical.record_sneak_attack_target(source, crate::combat_state::AttackTarget::Player(bob));
    hypothetical.record_combat_damage_player_batch_hit(source, bob);
    hypothetical.mark_speed_increase_triggered_this_turn(alice);
    hypothetical
        .combat_transients_mut()
        .soulbond_pairs
        .insert(soulbond_left, soulbond_right);

    assert!(!Arc::ptr_eq(
        &game.combat_transients,
        &hypothetical.combat_transients
    ));
    assert_eq!(
        game.last_ninjutsu_attack_target(source).cloned(),
        Some(crate::combat_state::AttackTarget::Player(bob))
    );
    assert_eq!(game.last_sneak_attack_target(source), None);
    assert!(game.combat_damage_player_batch_hits().is_empty());
    assert!(!game.speed_increase_triggered_this_turn(alice));
    assert!(!game.soulbond_pairs().contains_key(&soulbond_left));

    assert_eq!(
        hypothetical.last_ninjutsu_attack_target(source).cloned(),
        Some(crate::combat_state::AttackTarget::Player(bob))
    );
    assert_eq!(
        hypothetical.last_sneak_attack_target(source).cloned(),
        Some(crate::combat_state::AttackTarget::Player(bob))
    );
    assert_eq!(
        hypothetical.combat_damage_player_batch_hits(),
        &[(source, bob)]
    );
    assert!(hypothetical.speed_increase_triggered_this_turn(alice));
    assert_eq!(
        hypothetical.soulbond_pairs().get(&soulbond_left).copied(),
        Some(soulbond_right)
    );
}

#[test]
fn cloned_state_cows_auxiliary_tracking() {
    let mut game = GameState::new(vec!["Alice".to_string(), "Bob".to_string()], 20);
    let alice = PlayerId::from_index(0);
    let bob = PlayerId::from_index(1);

    game.set_draft_noted_highest_number(alice, "Cogwork Librarian", 1);
    let mut hypothetical = game.clone();

    assert!(Arc::ptr_eq(
        &game.auxiliary_tracking,
        &hypothetical.auxiliary_tracking
    ));

    hypothetical.set_draft_noted_highest_number(alice, "Lore Seeker", 2);
    hypothetical.create_hidden_card_placeholder(alice, Zone::Library, 7, "commitment".to_string());
    hypothetical.set_active_dungeon(
        alice,
        crate::dungeon::ActiveDungeonProgress::new("Lost Mine of Phandelver", "Cave Entrance"),
    );
    hypothetical.record_completed_dungeon(alice, "Tomb of Annihilation");
    hypothetical.add_player_control(
        bob,
        alice,
        PlayerControlStart::Immediate,
        PlayerControlDuration::UntilEndOfTurn,
        None,
    );
    hypothetical.add_scoped_player_control(bob, alice, None);
    hypothetical.add_combat_choice_control(bob, true, false);

    assert!(!Arc::ptr_eq(
        &game.auxiliary_tracking,
        &hypothetical.auxiliary_tracking
    ));
    assert_eq!(
        game.draft_noted_highest_number(alice, "Cogwork Librarian"),
        1
    );
    assert_eq!(game.draft_noted_highest_number(alice, "Lore Seeker"), 0);
    assert_eq!(game.hidden_card_entries().count(), 0);
    assert!(game.active_dungeon(alice).is_none());
    assert!(game.completed_dungeons(alice).is_empty());
    assert_eq!(game.controlling_player_for(alice), alice);
    assert_eq!(game.combat_choice_controller_for_attackers(), None);

    assert_eq!(
        hypothetical.draft_noted_highest_number(alice, "Cogwork Librarian"),
        1
    );
    assert_eq!(
        hypothetical.draft_noted_highest_number(alice, "Lore Seeker"),
        2
    );
    assert_eq!(hypothetical.hidden_card_entries().count(), 1);
    assert_eq!(
        hypothetical
            .active_dungeon(alice)
            .map(|progress| progress.room_name.as_str()),
        Some("Cave Entrance")
    );
    assert_eq!(
        hypothetical.completed_dungeons(alice),
        &["Tomb of Annihilation".to_string()]
    );
    assert_eq!(hypothetical.controlling_player_for(alice), bob);
    assert_eq!(
        hypothetical.combat_choice_controller_for_attackers(),
        Some(bob)
    );
}

#[test]
fn face_down_exile_visibility_follows_current_player_control() {
    let mut game = GameState::new(vec!["Alice".to_string(), "Bob".to_string()], 20);
    let alice = PlayerId::from_index(0);
    let bob = PlayerId::from_index(1);
    let card = CardDefinitionBuilder::new(CardId::from_raw(98_003), "Exile Probe").build();
    let exiled = game.create_object_from_definition(&card, alice, Zone::Exile);
    game.set_face_down(exiled);
    game.grant_face_down_exile_view(exiled, alice);

    assert!(game.can_player_look_at_face_down_exiled_card(exiled, alice));
    assert!(!game.can_player_look_at_face_down_exiled_card(exiled, bob));

    let control_token = game.add_scoped_player_control(bob, alice, None);
    assert!(game.can_player_look_at_face_down_exiled_card(exiled, alice));
    assert!(game.can_player_look_at_face_down_exiled_card(exiled, bob));

    game.remove_scoped_player_control(control_token);
    assert!(game.can_player_look_at_face_down_exiled_card(exiled, alice));
    assert!(!game.can_player_look_at_face_down_exiled_card(exiled, bob));
}

#[test]
fn cloned_state_cows_choice_store() {
    let mut game = GameState::new(vec!["Alice".to_string(), "Bob".to_string()], 20);
    let alice = PlayerId::from_index(0);
    let source = ObjectId::from_raw(10_026);

    game.set_chosen_color(source, crate::color::Color::Blue);
    let mut hypothetical = game.clone();

    assert!(Arc::ptr_eq(&game.choice_store, &hypothetical.choice_store));

    hypothetical.set_chosen_player(source, alice);
    hypothetical.set_chosen_card_type(source, CardType::Creature);
    hypothetical.set_chosen_named_option(source, "left".to_string());
    hypothetical.record_ability_mode_choice(source, 0, 1, false);

    assert!(!Arc::ptr_eq(&game.choice_store, &hypothetical.choice_store));
    assert_eq!(game.chosen_color(source), Some(crate::color::Color::Blue));
    assert_eq!(game.chosen_player(source), None);
    assert_eq!(game.chosen_card_type(source), None);
    assert_eq!(game.chosen_named_option(source), None);
    assert!(!game.ability_mode_was_chosen(source, 0, 1, false));

    assert_eq!(
        hypothetical.chosen_color(source),
        Some(crate::color::Color::Blue)
    );
    assert_eq!(hypothetical.chosen_player(source), Some(alice));
    assert_eq!(
        hypothetical.chosen_card_type(source),
        Some(CardType::Creature)
    );
    assert_eq!(hypothetical.chosen_named_option(source), Some("left"));
    assert!(hypothetical.ability_mode_was_chosen(source, 0, 1, false));
}

#[test]
fn crypto_audit_journal_records_hidden_library_to_hand_move() {
    let mut game = GameState::new(vec!["Alice".to_string()], 20);
    let alice = PlayerId::from_index(0);
    let hidden =
        game.create_hidden_card_placeholder(alice, Zone::Library, 7, "alice-slot-7".to_string());
    let checkpoint = game.crypto_audit_checkpoint();

    let drawn = game.draw_cards(alice, 1);

    assert_eq!(drawn.len(), 1);
    let hand_id = drawn[0];
    let operations = game.crypto_audit_operations_since(checkpoint);
    assert!(operations.iter().any(|operation| {
        matches!(
            operation,
            HiddenInfoOperation::HiddenMove {
                owner,
                old_object_id,
                new_object_id,
                from,
                to,
                slot,
                commitment,
            } if *owner == alice
                && *old_object_id == hidden
                && *new_object_id == hand_id
                && *from == Zone::Library
                && *to == Zone::Hand
                && *slot == 7
                && commitment == "alice-slot-7"
        )
    }));
}

#[test]
fn ui_zone_transition_feed_records_central_moves() {
    let mut game = GameState::new(vec!["Alice".to_string()], 20);
    let alice = PlayerId::from_index(0);
    let spell = CardDefinitionBuilder::new(CardId::from_raw(42), "Stack Spell")
        .card_types(vec![CardType::Instant])
        .build();
    let hand_id = game.create_object_from_definition(&spell, alice, Zone::Hand);

    let stack_id = game
        .move_object_by_effect(hand_id, Zone::Stack)
        .expect("spell should move to stack");
    let graveyard_id = game
        .move_object_by_effect(stack_id, Zone::Graveyard)
        .expect("spell should move to graveyard");

    let transitions: Vec<_> = game.ui_zone_transitions().collect();
    assert!(
        transitions.iter().any(|transition| {
            transition.old_object_id == hand_id
                && transition.new_object_id == stack_id
                && transition.from == Zone::Hand
                && transition.to == Zone::Stack
        }),
        "expected hand-to-stack transition, got {transitions:?}"
    );
    assert!(
        transitions.iter().any(|transition| {
            transition.old_object_id == stack_id
                && transition.new_object_id == graveyard_id
                && transition.from == Zone::Stack
                && transition.to == Zone::Graveyard
        }),
        "expected stack-to-graveyard transition, got {transitions:?}"
    );
}

#[test]
fn ordinary_return_from_exile_uses_transform_like_default_face() {
    let mut game = GameState::new(vec!["Alice".to_string()], 20);
    let alice = PlayerId::from_index(0);
    let front_id = CardId::from_raw(79_400);
    let back_id = CardId::from_raw(79_401);

    let mut front = CardDefinitionBuilder::new(front_id, "Default Face Creature")
        .card_types(vec![CardType::Creature])
        .power_toughness(crate::card::PowerToughness::fixed(2, 2))
        .build();
    front.card.other_face = Some(back_id);
    front.card.other_face_name = Some("Back Face Land".to_string());
    front.card.linked_face_layout = LinkedFaceLayout::TransformLike;

    let mut back = CardDefinitionBuilder::new(back_id, "Back Face Land")
        .card_types(vec![CardType::Land])
        .build();
    back.card.other_face = Some(front_id);
    back.card.other_face_name = Some("Default Face Creature".to_string());
    back.card.linked_face_layout = LinkedFaceLayout::TransformLike;

    game.register_linked_face_definition(&front);
    game.register_linked_face_definition(&back);

    let back_permanent = game.create_object_from_definition(&back, alice, Zone::Battlefield);
    let exiled_back = game
        .move_object_by_effect(back_permanent, Zone::Exile)
        .expect("back face should move to exile");
    let returned_back = game
        .move_object_by_effect(exiled_back, Zone::Battlefield)
        .expect("back face should return to the battlefield");
    let returned = game
        .object(returned_back)
        .expect("returned permanent should exist");
    assert_eq!(returned.name, "Default Face Creature");
    assert!(returned.card_types.contains(&CardType::Creature));
    assert!(!returned.card_types.contains(&CardType::Land));

    let front_permanent = game.create_object_from_definition(&front, alice, Zone::Battlefield);
    let exiled_front = game
        .move_object_by_effect(front_permanent, Zone::Exile)
        .expect("front face should move to exile");
    let returned_front = game
        .move_object_by_effect(exiled_front, Zone::Battlefield)
        .expect("front face should return to the battlefield");
    assert_eq!(
        game.object(returned_front)
            .expect("returned front face should exist")
            .name,
        "Default Face Creature"
    );
}

#[test]
fn crypto_audit_journal_records_library_shuffle() {
    let mut game = GameState::new(vec!["Alice".to_string()], 20);
    let alice = PlayerId::from_index(0);
    game.create_hidden_card_placeholder(alice, Zone::Library, 0, "slot-0".to_string());
    game.create_hidden_card_placeholder(alice, Zone::Library, 1, "slot-1".to_string());
    game.create_hidden_card_placeholder(alice, Zone::Library, 2, "slot-2".to_string());
    let before_order = game.player(alice).expect("alice").library.clone();
    let before_random = game.irreversible_random_count();
    let checkpoint = game.crypto_audit_checkpoint();

    game.shuffle_player_library(alice);

    let after_order = game.player(alice).expect("alice").library.clone();
    let operations = game.crypto_audit_operations_since(checkpoint);
    assert!(operations.iter().any(|operation| {
        matches!(
            operation,
            HiddenInfoOperation::LibraryShuffle {
                player,
                before_order: recorded_before,
                after_order: recorded_after,
                input_commitments: _,
                random_count_before,
                random_count_after,
            } if *player == alice
                && *recorded_before == before_order
                && *recorded_after == after_order
                && *random_count_before == before_random
                && *random_count_after == before_random + 1
        )
    }));
}

#[test]
fn transcript_library_shuffle_order_is_localized_to_live_pre_shuffle_order() {
    let mut game = GameState::new(vec!["Alice".to_string()], 20);
    let alice = PlayerId::from_index(0);
    let first = game.create_hidden_card_placeholder(alice, Zone::Library, 0, "slot-0".to_string());
    let second = game.create_hidden_card_placeholder(alice, Zone::Library, 1, "slot-1".to_string());
    let third = game.create_hidden_card_placeholder(alice, Zone::Library, 2, "slot-2".to_string());
    let transcript_before = vec![
        ObjectId::from_raw(10_001),
        ObjectId::from_raw(10_002),
        ObjectId::from_raw(10_003),
    ];
    let transcript_after = vec![
        transcript_before[2],
        transcript_before[0],
        transcript_before[1],
    ];

    game.queue_transcript_library_shuffle_order(alice, transcript_before, transcript_after);
    game.shuffle_player_library(alice);

    assert_eq!(
        game.player(alice).expect("alice").library,
        vec![third, first, second],
        "queued transcript order should map by before-order position onto live object ids"
    );
}

#[test]
fn stack_to_battlefield_preserves_cast_x_value_for_permanent() {
    use crate::card::CardBuilder;

    let mut game = GameState::new(vec!["Alice".to_string()], 20);
    let alice = PlayerId::from_index(0);
    let card = CardBuilder::new(CardId::from_raw(99), "X Creature")
        .card_types(vec![CardType::Creature])
        .build();
    let stack_id = game.create_object_from_card(&card, alice, Zone::Stack);
    game.object_mut(stack_id).expect("stack object").x_value = Some(3);

    let battlefield_id = game
        .move_object_by_effect(stack_id, Zone::Battlefield)
        .expect("creature should enter");

    assert_eq!(
        game.object(battlefield_id).expect("permanent").x_value,
        Some(3)
    );

    let graveyard_id = game
        .move_object_by_effect(battlefield_id, Zone::Graveyard)
        .expect("permanent should move to graveyard");
    assert_eq!(game.object(graveyard_id).expect("card").x_value, None);
}

#[test]
fn instant_and_sorcery_cards_remain_in_their_previous_zone_instead_of_entering() {
    let mut game = GameState::new(vec!["Alice".to_string()], 20);
    let alice = PlayerId::from_index(0);
    let instant = CardDefinitionBuilder::new(CardId::from_raw(79_410), "Blocked Instant")
        .card_types(vec![CardType::Instant])
        .build();
    let sorcery = CardDefinitionBuilder::new(CardId::from_raw(79_411), "Blocked Sorcery")
        .card_types(vec![CardType::Sorcery])
        .build();
    let instant_id = game.create_object_from_definition(&instant, alice, Zone::Hand);
    let sorcery_id = game.create_object_from_definition(&sorcery, alice, Zone::Graveyard);

    assert_eq!(
        game.move_object_by_effect(instant_id, Zone::Battlefield),
        None
    );
    assert_eq!(
        game.move_object_by_game_rule(sorcery_id, Zone::Battlefield),
        None
    );
    assert_eq!(
        game.object(instant_id).expect("instant remains").zone,
        Zone::Hand
    );
    assert_eq!(
        game.object(sorcery_id).expect("sorcery remains").zone,
        Zone::Graveyard
    );
    assert!(!game.battlefield.contains(&instant_id));
    assert!(!game.battlefield.contains(&sorcery_id));
}

#[test]
fn crypto_audit_journal_records_hidden_library_reorder() {
    let mut game = GameState::new(vec!["Alice".to_string()], 20);
    let alice = PlayerId::from_index(0);
    let bottom = game.create_hidden_card_placeholder(alice, Zone::Library, 0, "slot-0".to_string());
    let top = game.create_hidden_card_placeholder(alice, Zone::Library, 1, "slot-1".to_string());
    let checkpoint = game.crypto_audit_checkpoint();

    assert!(game.set_player_library_order_with_audit(alice, vec![top, bottom], "test reorder",));

    let operations = game.crypto_audit_operations_since(checkpoint);
    assert!(operations.iter().any(|operation| {
        matches!(
            operation,
            HiddenInfoOperation::LibraryReorder {
                player,
                before_order,
                after_order,
                reason,
            } if *player == alice
                && *before_order == vec![bottom, top]
                && *after_order == vec![top, bottom]
                && reason == "test reorder"
        )
    }));
}

#[test]
fn production_effects_do_not_mutate_player_library_directly() {
    fn collect_rs_files(dir: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
        let Ok(entries) = std::fs::read_dir(dir) else {
            return;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                collect_rs_files(&path, out);
            } else if path.extension().is_some_and(|extension| extension == "rs") {
                out.push(path);
            }
        }
    }

    let manifest_dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let mut files = Vec::new();
    collect_rs_files(&manifest_dir.join("src/effects"), &mut files);
    collect_rs_files(&manifest_dir.join("src/events"), &mut files);

    let forbidden = [
        ".library.push(",
        ".library.insert(",
        ".library.remove(",
        ".library.retain(",
        ".library.splice(",
        "player.library =",
    ];
    let mut violations = Vec::new();
    for path in files {
        let Ok(source) = std::fs::read_to_string(&path) else {
            continue;
        };
        let production_source = source
            .split("#[cfg(test)]")
            .next()
            .unwrap_or(source.as_str());
        for (index, line) in production_source.lines().enumerate() {
            if forbidden.iter().any(|pattern| line.contains(pattern)) {
                violations.push(format!(
                    "{}:{}: {}",
                    path.strip_prefix(&manifest_dir).unwrap_or(&path).display(),
                    index + 1,
                    line.trim()
                ));
            }
        }
    }

    assert!(
        violations.is_empty(),
        "production hidden-library code must use GameState audited order helpers:\n{}",
        violations.join("\n")
    );
}

#[cfg(ironsmith_runtime_parser_tests)]
#[test]
fn creatures_controlled_by_includes_animated_land() {
    use crate::card::{CardBuilder, PowerToughness};
    use crate::cards::definitions::basic_mountain;
    use crate::effect::Effect;
    use crate::effects::EarthbendEffect;
    use crate::effects::{ExecutionContext, execute_effect};
    use crate::ids::CardId;
    use crate::target::ChooseSpec;
    use crate::types::CardType;
    use crate::zone::Zone;

    let mut game = GameState::new(vec!["Alice".to_string()], 20);
    let alice = PlayerId::from_index(0);

    let source_card = CardBuilder::new(CardId::from_raw(200), "Kyoshi")
        .card_types(vec![CardType::Creature])
        .power_toughness(PowerToughness::fixed(1, 1))
        .build();
    let source_id = game.create_object_from_card(&source_card, alice, Zone::Battlefield);
    let land_id = game.create_object_from_definition(&basic_mountain(), alice, Zone::Battlefield);

    let effect = Effect::new(EarthbendEffect::new(ChooseSpec::SpecificObject(land_id), 8));
    let mut ctx = ExecutionContext::new_default(source_id, alice);
    execute_effect(&mut game, &effect, &mut ctx).expect("earthbend should resolve");

    let creatures = game.creatures_controlled_by(alice);
    assert!(
        creatures.contains(&land_id),
        "animated lands should be counted by creature-control helpers"
    );
}

#[cfg(ironsmith_runtime_parser_tests)]
#[test]
fn current_characteristic_helpers_reflect_animation() {
    use crate::card::{CardBuilder, PowerToughness};
    use crate::cards::definitions::basic_mountain;
    use crate::effect::Effect;
    use crate::effects::EarthbendEffect;
    use crate::effects::{ExecutionContext, execute_effect};
    use crate::ids::CardId;
    use crate::static_abilities::StaticAbilityId;
    use crate::target::ChooseSpec;
    use crate::types::CardType;
    use crate::zone::Zone;

    let mut game = GameState::new(vec!["Alice".to_string()], 20);
    let alice = PlayerId::from_index(0);

    let source_card = CardBuilder::new(CardId::from_raw(201), "Kyoshi")
        .card_types(vec![CardType::Creature])
        .power_toughness(PowerToughness::fixed(1, 1))
        .build();
    let source_id = game.create_object_from_card(&source_card, alice, Zone::Battlefield);
    let land_id = game.create_object_from_definition(&basic_mountain(), alice, Zone::Battlefield);

    let effect = Effect::new(EarthbendEffect::new(ChooseSpec::SpecificObject(land_id), 8));
    let mut ctx = ExecutionContext::new_default(source_id, alice);
    execute_effect(&mut game, &effect, &mut ctx).expect("earthbend should resolve");

    assert!(game.current_is_creature(land_id));
    assert!(
        game.current_card_types(land_id)
            .is_some_and(|types| types.contains(&CardType::Creature))
    );
    assert_eq!(game.current_power(land_id), Some(8));
    assert_eq!(game.current_toughness(land_id), Some(8));
    assert!(game.current_has_static_ability_id(land_id, StaticAbilityId::Haste));
}

#[test]
fn current_subtypes_reflect_graveyard_effects_and_changeling() {
    use crate::ability::Ability;
    use crate::card::{CardBuilder, PowerToughness};
    use crate::static_abilities::StaticAbility;
    use crate::target::{ObjectFilter, PlayerFilter};
    use crate::types::Subtype;
    use crate::zone::Zone;

    let mut game = GameState::new(vec!["Alice".to_string()], 20);
    let alice = PlayerId::from_index(0);

    let _beacon_id = game.create_object_from_definition(
        &CardDefinitionBuilder::new(CardId::from_raw(202), "Graveyard Beacon")
            .card_types(vec![CardType::Artifact])
            .with_ability(Ability::static_ability(StaticAbility::add_subtypes(
                ObjectFilter::default()
                    .in_zone(Zone::Graveyard)
                    .owned_by(PlayerFilter::You)
                    .with_type(CardType::Creature),
                vec![Subtype::Wizard],
            )))
            .build(),
        alice,
        Zone::Battlefield,
    );

    let graveyard_creature_id = game.create_object_from_card(
        &CardBuilder::new(CardId::from_raw(203), "Vanilla Bear")
            .card_types(vec![CardType::Creature])
            .power_toughness(PowerToughness::fixed(2, 2))
            .build(),
        alice,
        Zone::Graveyard,
    );

    assert!(game.current_has_subtype(graveyard_creature_id, Subtype::Wizard));
    assert!(
        game.current_subtypes(graveyard_creature_id)
            .is_some_and(|subtypes| subtypes.contains(&Subtype::Wizard))
    );

    let changeling_spell_id = game.create_object_from_definition(
        &CardDefinitionBuilder::new(CardId::from_raw(204), "Velis Probe")
            .card_types(vec![CardType::Kindred, CardType::Instant])
            .with_ability(Ability::static_ability(StaticAbility::changeling()))
            .build(),
        alice,
        Zone::Graveyard,
    );

    assert!(game.current_has_subtype(changeling_spell_id, Subtype::Wizard));
    assert!(game.current_has_subtype(changeling_spell_id, Subtype::Elf));
    assert!(
        game.current_subtypes(changeling_spell_id)
            .is_some_and(|subtypes| subtypes.contains(&Subtype::Wizard))
    );
}

#[test]
fn battlefield_changeling_uses_layered_type_effects() {
    use crate::ability::Ability;
    use crate::card::{CardBuilder, PowerToughness};
    use crate::continuous::{ContinuousEffect, EffectTarget, Modification};
    use crate::effect::Until;
    use crate::static_abilities::{StaticAbility, StaticAbilityId};
    use crate::types::{Subtype, SubtypeFamily};
    use crate::zone::Zone;

    let mut game = GameState::new(vec!["Alice".to_string()], 20);
    let alice = PlayerId::from_index(0);
    let source_id = game.create_object_from_card(
        &CardBuilder::new(CardId::from_raw(205), "Layer Source")
            .card_types(vec![CardType::Creature])
            .power_toughness(PowerToughness::fixed(1, 1))
            .build(),
        alice,
        Zone::Battlefield,
    );
    let changeling_id = game.create_object_from_definition(
        &CardDefinitionBuilder::new(CardId::from_raw(206), "Changeling Probe")
            .card_types(vec![CardType::Creature])
            .subtypes(vec![Subtype::Shapeshifter])
            .power_toughness(PowerToughness::fixed(2, 2))
            .with_ability(Ability::static_ability(StaticAbility::changeling()))
            .build(),
        alice,
        Zone::Battlefield,
    );

    assert!(game.current_has_subtype(changeling_id, Subtype::Goblin));

    game.effect_store.continuous_effects.add_effect(
        ContinuousEffect::new(
            source_id,
            alice,
            EffectTarget::Specific(changeling_id),
            Modification::RemoveAllSubtypesOfFamily(SubtypeFamily::Creature),
        )
        .until(Until::EndOfTurn),
    );

    assert!(!game.current_has_subtype(changeling_id, Subtype::Shapeshifter));
    assert!(game.current_has_static_ability_id(changeling_id, StaticAbilityId::Changeling));

    let mut ability_loss_game = GameState::new(vec!["Alice".to_string()], 20);
    let source_id = ability_loss_game.create_object_from_card(
        &CardBuilder::new(CardId::from_raw(207), "Ability Loss Source")
            .card_types(vec![CardType::Creature])
            .power_toughness(PowerToughness::fixed(1, 1))
            .build(),
        alice,
        Zone::Battlefield,
    );
    let changeling_id = ability_loss_game.create_object_from_definition(
        &CardDefinitionBuilder::new(CardId::from_raw(208), "Ability Loss Changeling")
            .card_types(vec![CardType::Creature])
            .subtypes(vec![Subtype::Shapeshifter])
            .power_toughness(PowerToughness::fixed(2, 2))
            .with_ability(Ability::static_ability(StaticAbility::changeling()))
            .build(),
        alice,
        Zone::Battlefield,
    );
    ability_loss_game
        .effect_store
        .continuous_effects
        .add_effect(
            ContinuousEffect::new(
                source_id,
                alice,
                EffectTarget::Specific(changeling_id),
                Modification::RemoveAllAbilities,
            )
            .until(Until::EndOfTurn),
        );

    assert!(ability_loss_game.current_has_subtype(changeling_id, Subtype::Goblin));
    assert!(
        !ability_loss_game
            .current_has_static_ability_id(changeling_id, StaticAbilityId::Changeling)
    );
}

#[cfg(ironsmith_runtime_parser_tests)]
#[test]
fn azusa_after_first_land_grants_two_remaining_land_plays() {
    let mut game = GameState::new(vec!["Alice".to_string(), "Bob".to_string()], 20);
    let alice = PlayerId::from_index(0);

    let azusa = CardDefinitionBuilder::new(CardId::new(), "Azusa, Lost but Seeking")
        .card_types(vec![CardType::Creature])
        .parse_text("You may play two additional lands on each of your turns.")
        .expect("Azusa text should parse");

    game.player_mut(alice)
        .expect("alice should exist")
        .record_land_play();
    assert!(
        !game
            .player(alice)
            .expect("alice should exist")
            .can_play_land(),
        "a player who already played a land should be out of normal land plays"
    );

    game.create_object_from_definition(&azusa, alice, Zone::Battlefield);
    game.refresh_continuous_state().expect("test continuous state refresh succeeds");

    assert_eq!(
        game.player(alice)
            .expect("alice should exist")
            .land_plays_per_turn,
        3,
        "Azusa should raise the land-play limit to three total for the turn"
    );
    assert!(
        game.player(alice)
            .expect("alice should exist")
            .can_play_land(),
        "after Azusa enters, the player should still have two land plays remaining"
    );

    game.player_mut(alice)
        .expect("alice should exist")
        .record_land_play();
    assert!(
        game.player(alice)
            .expect("alice should exist")
            .can_play_land(),
        "the second land play after Azusa should still leave one more available"
    );

    game.player_mut(alice)
        .expect("alice should exist")
        .record_land_play();
    assert!(
        !game
            .player(alice)
            .expect("alice should exist")
            .can_play_land(),
        "the third total land play should exhaust Azusa's extra allowance"
    );
}

#[test]
fn filtered_activation_mana_spend_permissions_match_allowed_sources() {
    use crate::card::CardBuilder;
    use crate::effect::ManaSpendPermission;

    let mut game = GameState::new(vec!["Alice".to_string(), "Bob".to_string()], 20);
    let alice = PlayerId::from_index(0);
    let bob = PlayerId::from_index(1);

    let creature_card = CardBuilder::new(CardId::from_raw(300), "Test Creature")
        .card_types(vec![CardType::Creature])
        .build();
    let artifact_card = CardBuilder::new(CardId::from_raw(301), "Test Artifact")
        .card_types(vec![CardType::Artifact])
        .build();

    let alice_creature = game.create_object_from_card(&creature_card, alice, Zone::Battlefield);
    let bob_creature = game.create_object_from_card(&creature_card, bob, Zone::Battlefield);
    let alice_artifact = game.create_object_from_card(&artifact_card, alice, Zone::Battlefield);

    game.effect_store
        .mana_spend_effects
        .permissions
        .push(ActiveManaSpendPermission {
            play_permission_identities: None,
            permission: ManaSpendPermission::any_color_for_activation(
                crate::target::PlayerFilter::You,
                crate::target::ObjectFilter::creature().you_control(),
            ),
            controller: alice,
            source: ManaSpendPermissionSource::StaticAbility,
        });

    assert!(game.can_spend_mana_as_any_color(alice, Some(alice_creature)));
    assert!(!game.can_spend_mana_as_any_color(alice, Some(alice_artifact)));
    assert!(!game.can_spend_mana_as_any_color(alice, Some(bob_creature)));
    assert!(!game.can_spend_mana_as_any_color(bob, Some(bob_creature)));
}

#[test]
fn source_filtered_mana_spend_permissions_match_mana_sources() {
    use crate::card::CardBuilder;
    use crate::effect::ManaSpendPermission;

    let mut game = GameState::new(vec!["Alice".to_string(), "Bob".to_string()], 20);
    let alice = PlayerId::from_index(0);
    let bob = PlayerId::from_index(1);

    let creature_card = CardBuilder::new(CardId::from_raw(302), "Test Creature")
        .card_types(vec![CardType::Creature])
        .build();
    let snow_land_card = CardBuilder::new(CardId::from_raw(303), "Snow Land")
        .supertypes(vec![crate::types::Supertype::Snow])
        .card_types(vec![CardType::Land])
        .build();
    let land_card = CardBuilder::new(CardId::from_raw(304), "Regular Land")
        .card_types(vec![CardType::Land])
        .build();

    let alice_creature = game.create_object_from_card(&creature_card, alice, Zone::Battlefield);
    let alice_snow_land = game.create_object_from_card(&snow_land_card, alice, Zone::Battlefield);
    let alice_land = game.create_object_from_card(&land_card, alice, Zone::Battlefield);

    game.effect_store
        .mana_spend_effects
        .permissions
        .push(ActiveManaSpendPermission {
            play_permission_identities: None,
            permission: ManaSpendPermission::any_color_for_activation(
                crate::target::PlayerFilter::You,
                crate::target::ObjectFilter::creature().you_control(),
            )
            .with_mana_source_filter(
                crate::target::ObjectFilter::default()
                    .with_supertype(crate::types::Supertype::Snow),
            ),
            controller: alice,
            source: ManaSpendPermissionSource::StaticAbility,
        });

    assert!(!game.can_spend_mana_as_any_color(alice, Some(alice_creature)));
    assert!(game.can_spend_mana_as_any_color_from_mana_source(
        alice,
        Some(alice_creature),
        alice_snow_land
    ));
    assert!(!game.can_spend_mana_as_any_color_from_mana_source(
        alice,
        Some(alice_creature),
        alice_land
    ));
    assert!(!game.can_spend_mana_as_any_color_from_mana_source(
        alice,
        Some(alice_land),
        alice_snow_land
    ));
    assert!(!game.can_spend_mana_as_any_color_from_mana_source(
        bob,
        Some(alice_creature),
        alice_snow_land
    ));
}

#[test]
fn source_filtered_casting_permission_matches_stack_spell_origin_snapshot() {
    use crate::card::CardBuilder;
    use crate::effect::ManaSpendPermission;
    use crate::object::CounterType;

    let mut game = GameState::new(vec!["Alice".to_string(), "Bob".to_string()], 20);
    let alice = PlayerId::from_index(0);
    let bob = PlayerId::from_index(1);

    let bear_card = CardBuilder::new(CardId::from_raw(305), "Grizzly Bears")
        .card_types(vec![CardType::Creature])
        .build();
    let snow_land_card = CardBuilder::new(CardId::from_raw(306), "Snow Land")
        .supertypes(vec![crate::types::Supertype::Snow])
        .card_types(vec![CardType::Land])
        .build();

    let exiled_bear = game.create_object_from_card(&bear_card, bob, Zone::Exile);
    game.object_mut(exiled_bear)
        .expect("exiled bear")
        .add_counters(CounterType::Ice, 1);
    let snow_land = game.create_object_from_card(&snow_land_card, alice, Zone::Battlefield);

    let mut spell_filter = crate::target::ObjectFilter::from(ironsmith_core::filter_model::ObjectFilterFields {
        zone: Some(Zone::Exile),
        owner: Some(crate::target::PlayerFilter::Opponent),
        with_counter: Some(crate::filter::CounterConstraint::Typed(CounterType::Ice)),
        ..ironsmith_core::filter_model::ObjectFilterFields::from(crate::target::ObjectFilter::default())
    });
    spell_filter.excluded_card_types.push(CardType::Land);

    game.effect_store
        .mana_spend_effects
        .permissions
        .push(ActiveManaSpendPermission {
            play_permission_identities: None,
            permission: ManaSpendPermission::any_color_from_sources_for_casting_matching(
                crate::target::PlayerFilter::You,
                spell_filter,
                crate::target::ObjectFilter::default()
                    .with_supertype(crate::types::Supertype::Snow),
            ),
            controller: alice,
            source: ManaSpendPermissionSource::StaticAbility,
        });

    let origin_snapshot =
        ObjectSnapshot::from_object(game.object(exiled_bear).expect("origin"), &game);
    let stack_bear = game
        .move_object_by_effect(exiled_bear, Zone::Stack)
        .expect("spell should move to stack");
    game.set_cast_origin_snapshot(stack_bear, origin_snapshot);

    assert!(
        game.has_source_filtered_mana_spend_permission(alice, Some(stack_bear)),
        "stack spell should match its exiled origin snapshot"
    );
    assert!(game.can_spend_mana_as_any_color_from_mana_source(alice, Some(stack_bear), snow_land));
}

#[test]
fn current_controller_skips_unrelated_stop_controlling_effects_before_duration_check() {
    use crate::card::{CardBuilder, PowerToughness};

    let mut game = GameState::new(vec!["Alice".to_string(), "Bob".to_string()], 20);
    let alice = PlayerId::from_index(0);
    let bob = PlayerId::from_index(1);

    let source_card = CardBuilder::new(CardId::from_raw(400), "Control Source")
        .card_types(vec![CardType::Creature])
        .power_toughness(PowerToughness::fixed(3, 3))
        .build();
    let target_card = CardBuilder::new(CardId::from_raw(401), "Control Target")
        .card_types(vec![CardType::Creature])
        .power_toughness(PowerToughness::fixed(2, 2))
        .build();

    let source_id = game.create_object_from_card(&source_card, alice, Zone::Battlefield);
    let target_id = game.create_object_from_card(&target_card, bob, Zone::Battlefield);
    let other_target_id = game.create_object_from_card(&target_card, bob, Zone::Battlefield);

    for recipient in [target_id, other_target_id] {
        game.effect_store.continuous_effects.add_effect(
            ContinuousEffect::gain_control(source_id, alice, recipient, alice)
                .until(Until::YouStopControllingThis),
        );
    }

    game.refresh_continuous_state().expect("control effects refresh");
    assert_eq!(game.current_controller(source_id), Some(alice));
    assert_eq!(game.current_controller(target_id), Some(alice));
    assert_eq!(game.current_controller(other_target_id), Some(alice));

    let aura = CardDefinitionBuilder::new(CardId::new(), "Control Aura")
        .card_types(vec![CardType::Enchantment])
        .subtypes(vec![crate::types::Subtype::Aura])
        .with_ability(crate::ability::Ability::static_ability(
            crate::static_abilities::StaticAbility::control_attached_permanent(
                "You control enchanted creature.".to_string(),
            ),
        ))
        .build();
    let aura_id = game.create_object_from_definition(&aura, bob, Zone::Battlefield);
    assert!(game.attach_object_to_target(
        aura_id,
        crate::object::AttachmentTarget::Object(source_id)
    ));
    game.refresh_continuous_state().expect("attached control applies");
    assert_eq!(game.current_controller(source_id), Some(bob));
    assert_eq!(game.current_controller(target_id), Some(bob));
    assert_eq!(game.current_controller(other_target_id), Some(bob));

    game.move_object_by_effect(aura_id, Zone::Graveyard).expect("aura leaves");
    game.refresh_continuous_state().expect("attached control ends");
    assert_eq!(game.current_controller(source_id), Some(alice));
    assert_eq!(game.current_controller(target_id), Some(bob));
    assert_eq!(game.current_controller(other_target_id), Some(bob));
}

#[test]
fn stop_controlling_duration_does_not_self_justify_control_effect() {
    use crate::card::{CardBuilder, PowerToughness};

    let mut game = GameState::new(vec!["Alice".to_string(), "Bob".to_string()], 20);
    let alice = PlayerId::from_index(0);
    let bob = PlayerId::from_index(1);

    let source_card = CardBuilder::new(CardId::from_raw(402), "Self Referencing Source")
        .card_types(vec![CardType::Creature])
        .power_toughness(PowerToughness::fixed(3, 3))
        .build();
    let source_id = game.create_object_from_card(&source_card, bob, Zone::Battlefield);

    game.effect_store.continuous_effects.add_effect(
        ContinuousEffect::gain_control(source_id, alice, source_id, alice)
            .until(Until::YouStopControllingThis),
    );

    assert_eq!(game.current_controller(source_id), Some(bob));
}

struct PendingBattleProtectorDecisionMaker {
    prompted: bool,
}

impl crate::decision::DecisionMaker for PendingBattleProtectorDecisionMaker {
    fn awaiting_choice(&self) -> bool {
        self.prompted
    }

    fn decide_options(
        &mut self,
        _game: &GameState,
        context: &crate::decisions::context::SelectOptionsContext,
    ) -> Vec<usize> {
        assert_eq!(
            context.description,
            "Choose a player to protect this battle"
        );
        assert_eq!(context.options.len(), 2);
        self.prompted = true;
        Vec::new()
    }
}

#[test]
fn pending_siege_protector_choice_does_not_commit_entry() {
    use crate::card::CardBuilder;

    let mut game = GameState::new(
        vec![
            "Alice".to_string(),
            "Bob".to_string(),
            "Charlie".to_string(),
        ],
        20,
    );
    let alice = PlayerId::from_index(0);
    let siege = CardBuilder::new(CardId::from_raw(403), "Pending Siege")
        .card_types(vec![CardType::Battle])
        .subtypes(vec![crate::types::Subtype::Siege])
        .defense(4)
        .build();
    let siege_id = game.create_object_from_card(&siege, alice, Zone::Hand);
    let mut decision_maker = PendingBattleProtectorDecisionMaker { prompted: false };

    let result = game.move_object_with_etb_processing_with_dm(
        siege_id,
        Zone::Battlefield,
        &mut decision_maker,
    ).expect("replacement operation must execute successfully in this scenario");

    assert!(result.pending);
    assert!(result.programs.is_empty());
    assert!(decision_maker.prompted);
    assert_eq!(
        game.object(siege_id).map(|object| object.zone),
        Some(Zone::Hand)
    );
    assert_eq!(
        game.counter_count(siege_id, crate::object::CounterType::Defense),
        0
    );
    assert_eq!(game.battle_protector(siege_id), None);
}

#[test]
fn multiplayer_leave_game_applies_800_4a_in_order_without_owned_object_zone_changes() {
    use crate::card::{CardBuilder, PowerToughness};
    use crate::events::EventKind;

    let mut game = GameState::new(vec!["Alice".into(), "Bob".into(), "Charlie".into()], 20);
    let alice = PlayerId::from_index(0);
    let bob = PlayerId::from_index(1);
    let charlie = PlayerId::from_index(2);
    let creature = CardBuilder::new(CardId::from_raw(50_001), "Leave Game Creature")
        .card_types(vec![CardType::Creature])
        .power_toughness(PowerToughness::fixed(2, 2))
        .build();
    let spell = CardBuilder::new(CardId::from_raw(50_002), "Borrowed Stack Card")
        .card_types(vec![CardType::Sorcery])
        .build();

    let owned_permanent = game.create_object_from_card(&creature, alice, Zone::Battlefield);
    let owned_hand_card = game.create_object_from_card(&spell, alice, Zone::Hand);
    let borrowed_permanent = game.create_object_from_card(&creature, bob, Zone::Battlefield);
    let surviving_source = game.create_object_from_card(&creature, charlie, Zone::Battlefield);
    let borrowed_spell = game.create_object_from_card(&spell, bob, Zone::Stack);
    let borrowed_spell_stable = game.object(borrowed_spell).expect("spell").stable_id;

    game.effect_store.continuous_effects.add_effect(
        ContinuousEffect::gain_control(owned_permanent, alice, borrowed_permanent, alice)
            .until(Until::Forever),
    );
    game.push_to_stack(StackEntry::new(borrowed_spell, alice));
    let mut copied_ability = StackEntry::new(surviving_source, alice);
    copied_ability.is_ability = true;
    game.push_to_stack(copied_ability);
    game.effect_store.replacement_effects.add_effect(
        crate::replacement::ReplacementEffect::prevent_damage(surviving_source, alice, 1),
    );
    game.effect_store.prevention_effects.add_shield(
        crate::prevention::PreventionShield::prevent_next_n(
            surviving_source,
            alice,
            crate::prevention::PreventionTarget::You,
            1,
        ),
    );
    game.turn.active_player = alice;
    game.turn.priority_player = Some(alice);
    game.turn_store.extra_turns.extend([charlie, alice]);
    game.set_monarch(Some(alice)).expect("checked designation/departure fixture");
    game.set_initiative(Some(alice));
    game.effect_store.pending_trigger_events.clear();

    assert!(game.mark_player_lost(alice).expect("checked designation/departure fixture"));

    assert!(game.object(owned_permanent).is_none());
    assert!(game.object(owned_hand_card).is_none());
    assert_eq!(game.current_controller(borrowed_permanent), Some(bob));
    assert!(game.stack.is_empty());
    let exiled_spell = game
        .find_object_by_stable_id(borrowed_spell_stable)
        .expect("remaining controlled card spell should be exiled");
    assert_eq!(
        game.object(exiled_spell).map(|object| object.zone),
        Some(Zone::Exile)
    );
    assert_eq!(game.turn.active_player, alice, "the current turn continues");
    assert_eq!(game.turn.priority_player, Some(bob));
    assert_eq!(game.turn_store.extra_turns, vec![charlie]);
    assert_eq!(game.monarch(), Some(bob));
    assert_eq!(game.initiative(), Some(bob));
    assert!(game.object(surviving_source).is_some());
    assert_eq!(game.effect_store.replacement_effects.effects().len(), 1);
    assert_eq!(game.effect_store.prevention_effects.shields().len(), 1);
    assert_eq!(
        game.effect_store
            .pending_trigger_events
            .iter()
            .filter(|event| event.kind() == EventKind::ZoneChange)
            .count(),
        1,
        "only exiling the remaining controlled spell is a zone change"
    );
    assert!(
        game.effect_store
            .pending_trigger_events
            .iter()
            .any(|event| {
                event.kind() == EventKind::PlayerLosesGame && event.player() == Some(alice)
            })
    );
}

#[test]
fn multiplayer_leave_game_active_turn_continues_without_an_active_player() {
    let mut game = GameState::new(vec!["Alice".into(), "Bob".into(), "Charlie".into()], 20);
    let alice = PlayerId::from_index(0);
    let bob = PlayerId::from_index(1);

    game.turn.active_player = alice;
    game.turn.priority_player = Some(alice);

    assert!(game.leave_game(alice).expect("checked designation/departure fixture"));

    assert_eq!(
        game.turn.active_player, alice,
        "the departed player's turn remains the turn-progression anchor"
    );
    assert!(
        game.active_player().is_none(),
        "CR 800.4j says the rest of this turn has no active player"
    );
    assert!(
        game.active_player_mut().is_none(),
        "mutable active-player access must not expose departed live storage"
    );
    let filter_context = game.filter_context_for(bob, None);
    assert_eq!(
        filter_context.active_player, None,
        "object/player filters must not retain the departed turn anchor as an active player"
    );
    assert!(
        !crate::target::PlayerFilter::Active.matches_player(alice, &filter_context),
        "shared player-filter matching must observe the rules-active player, not the turn anchor"
    );
    assert!(
        !crate::triggers::player_filter_matches_with_context(
            &crate::target::PlayerFilter::Active,
            alice,
            bob,
            &game,
            None,
        ),
        "trigger matchers must not treat the departed player as active"
    );
    let context = crate::effects::ExecutionContext::new_default(ObjectId::from_raw(50_011), bob);
    assert!(
        crate::effects::helpers::resolve_player_filter(
            &game,
            &crate::target::PlayerFilter::Active,
            &context,
        )
        .is_err(),
        "effects cannot resolve an active-player recipient after that player leaves"
    );
    assert_eq!(
        game.turn.priority_player,
        Some(bob),
        "priority passes to the next player still in the game"
    );
}

#[test]
fn multiplayer_leave_game_clamps_next_turn_ability_grants_to_the_would_be_boundary() {
    use crate::effects::{EffectExecutor, ExecutionContext, GrantEffect, ResolvedTarget};
    use crate::grant::{GrantDuration, Grantable};
    use crate::static_abilities::StaticAbility;
    use crate::target::{ChooseSpec, ObjectFilter};

    let mut game = GameState::new(vec!["Alice".into(), "Bob".into(), "Charlie".into()], 20);
    let alice = PlayerId::from_index(0);
    let bob = PlayerId::from_index(1);
    let charlie = PlayerId::from_index(2);
    let source_card = crate::card::CardBuilder::new(CardId::from_raw(50_009), "Grant Source")
        .card_types(vec![CardType::Artifact])
        .build();
    let target_card = crate::card::CardBuilder::new(CardId::from_raw(50_010), "Grant Target")
        .card_types(vec![CardType::Creature])
        .build();
    let source = game.create_object_from_card(&source_card, bob, Zone::Battlefield);
    let target = game.create_object_from_card(&target_card, charlie, Zone::Hand);
    let flash = StaticAbility::flash();
    game.turn.active_player = alice;
    game.turn.priority_player = Some(alice);

    let mut context = ExecutionContext::new_default(source, bob);
    context.targets = vec![ResolvedTarget::Object(target)];
    GrantEffect::new(
        Grantable::ability(flash.clone()),
        ChooseSpec::Object(ObjectFilter::default().in_zone(Zone::Hand)),
        GrantDuration::UntilYourNextTurnEnd,
    )
    .execute(&mut game, &mut context)
    .expect("the turn-relative grant should resolve");
    assert!(game.effect_store.grant_registry.card_has_granted_ability(
        &game,
        target,
        Zone::Hand,
        charlie,
        &flash,
    ));

    assert!(game.leave_game(bob).expect("checked designation/departure fixture"));
    assert!(
        game.effect_store.grant_registry.card_has_granted_ability(
            &game,
            target,
            Zone::Hand,
            charlie,
            &flash,
        ),
        "CR 800.4m keeps the effect until Bob's next turn would begin"
    );

    game.next_turn();
    assert_eq!(game.turn.active_player, charlie);
    assert!(
        !game.effect_store.grant_registry.card_has_granted_ability(
            &game,
            target,
            Zone::Hand,
            charlie,
            &flash,
        ),
        "the grant must expire when Bob's next turn would have begun"
    );
}

#[test]
fn multiplayer_leave_game_800_4i_k_m_preserves_lki_and_expires_at_would_be_turn() {
    use crate::card::{CardBuilder, PowerToughness};
    use crate::events::LifeLossEvent;

    let mut game = GameState::new(vec!["Alice".into(), "Bob".into(), "Charlie".into()], 20);
    let alice = PlayerId::from_index(0);
    let bob = PlayerId::from_index(1);
    let charlie = PlayerId::from_index(2);
    let creature = CardBuilder::new(CardId::from_raw(50_005), "Duration Creature")
        .card_types(vec![CardType::Creature])
        .power_toughness(PowerToughness::fixed(2, 2))
        .build();
    let source = game.create_object_from_card(&creature, bob, Zone::Battlefield);
    let target = game.create_object_from_card(&creature, charlie, Zone::Battlefield);
    game.effect_store.continuous_effects.add_effect(
        ContinuousEffect::pump(source, bob, target, 2, 2, Until::YourNextTurn)
            .with_expires_end_of_turn(game.turn.turn_number),
    );
    game.add_goad_effect(target, bob, Until::YourNextTurn, source);
    game.add_restriction_effect(
        crate::effect::Restriction::Attack(crate::target::ObjectFilter::specific(target)),
        Until::YourNextTurn,
        source,
        bob,
        None,
    );
    game.player_mut(bob).expect("Bob").life = 7;
    game.record_turn_history_event(&crate::triggers::TriggerEvent::new(
        LifeLossEvent::new(bob, 3, false),
        crate::provenance::ProvNodeId::default(),
    ));
    game.turn.active_player = alice;
    game.turn.priority_player = Some(alice);
    game.set_monarch(Some(bob)).expect("checked designation/departure fixture");
    game.set_initiative(Some(bob));
    game.refresh_continuous_state().expect("test continuous state refresh succeeds");
    assert_eq!(game.calculated_power(target), Some(4));

    assert!(game.leave_game(bob).expect("checked designation/departure fixture"));

    assert_eq!(game.player(bob).map(|player| player.life), Some(7));
    assert_eq!(
        game.turn_store
            .turn_history
            .total_life_lost_for_players(&[bob]),
        3,
        "actions by the departed player remain observable"
    );
    assert_eq!(game.calculated_power(target), Some(4));
    assert!(game.effect_store.goad_effects[0].is_active(&game, game.turn.turn_number));
    assert!(game.effect_store.restriction_effects[0].is_active(&game, game.turn.turn_number));
    assert_eq!(game.monarch(), Some(alice));
    assert_eq!(game.initiative(), Some(alice));

    game.next_turn();

    assert_eq!(
        game.turn.active_player, charlie,
        "Bob's future turn is skipped"
    );
    assert_eq!(game.calculated_power(target), Some(2));
    assert!(game.effect_store.goad_effects.is_empty());
    assert!(game.effect_store.restriction_effects.is_empty());
}

#[test]
fn multiplayer_leave_game_800_4i_freezes_player_information_before_owned_objects_leave() {
    use crate::card::CardBuilder;

    let mut game = GameState::new(vec!["Alice".into(), "Bob".into(), "Charlie".into()], 20);
    let bob = PlayerId::from_index(1);
    let card = CardBuilder::new(CardId::from_raw(50_006), "Departing Hand Card").build();
    let first = game.create_object_from_card(&card, bob, Zone::Hand);
    let second = game.create_object_from_card(&card, bob, Zone::Hand);
    game.player_mut(bob).expect("Bob").life = 7;

    assert!(game.leave_game(bob).expect("checked designation/departure fixture"));

    assert!(game.object(first).is_none());
    assert!(game.object(second).is_none());
    let lki = game
        .player_last_known_information(bob)
        .expect("departed player LKI should be retained");
    assert_eq!(lki.life, 7);
    assert_eq!(lki.hand.len(), 2);
    assert!(lki.has_left_game);
    assert_eq!(game.player(bob).map(|player| player.hand.len()), Some(2));

    game.player_mut(bob)
        .expect("live storage remains addressable")
        .life = 1;
    assert_eq!(
        game.player_last_known_information(bob)
            .expect("LKI remains frozen")
            .life,
        7,
        "post-departure storage changes must not rewrite player LKI"
    );
    assert_eq!(game.player(bob).map(|player| player.life), Some(7));
}

#[test]
fn multiplayer_leave_game_800_4i_retains_actions_and_expires_last_turn_at_would_be_boundary() {
    use crate::card::CardBuilder;
    use crate::effect::Condition;
    use crate::effects::ExecutionContext;
    use crate::events::LifeLossEvent;
    use crate::events::spells::SpellCastEvent;

    let mut game = GameState::new(vec!["Alice".into(), "Bob".into(), "Charlie".into()], 20);
    let alice = PlayerId::from_index(0);
    let bob = PlayerId::from_index(1);
    let charlie = PlayerId::from_index(2);
    let spell_card = CardBuilder::new(CardId::from_raw(50_007), "Historical Spell")
        .card_types(vec![CardType::Instant])
        .build();
    let source_card = CardBuilder::new(CardId::from_raw(50_008), "History Observer")
        .card_types(vec![CardType::Artifact])
        .build();
    let source = game.create_object_from_card(&source_card, alice, Zone::Battlefield);
    let lost_life_last_turn = Condition::TurnHistory(
        ironsmith_core::TurnHistoryCondition::PlayerLostLifeLastTurn(
            crate::target::PlayerFilter::Specific(bob),
        ),
    );
    let context = ExecutionContext::new_default(source, alice);

    game.next_turn();
    assert_eq!(game.turn.active_player, bob);
    let spell = game.create_object_from_card(&spell_card, bob, Zone::Stack);
    let snapshot = ObjectSnapshot::from_object(game.object(spell).expect("spell"), &game);
    game.record_turn_history_event(&crate::triggers::TriggerEvent::new(
        SpellCastEvent::new_with_snapshot(spell, bob, Zone::Hand, snapshot),
        crate::provenance::ProvNodeId::default(),
    ));
    game.record_turn_history_event(&crate::triggers::TriggerEvent::new(
        LifeLossEvent::new(bob, 3, false),
        crate::provenance::ProvNodeId::default(),
    ));
    game.move_object_by_effect(spell, Zone::Graveyard);
    game.next_turn();
    assert_eq!(game.turn.active_player, charlie);

    assert!(game.leave_game(bob).expect("checked designation/departure fixture"));
    assert_eq!(
        game.action_history_for_player(bob)
            .filter(|record| {
                record
                    .event
                    .downcast::<SpellCastEvent>()
                    .is_some_and(|event| event.caster == bob)
            })
            .count(),
        1,
        "unqualified action history remains available for departed players"
    );
    assert_eq!(
        game.last_turn_history_for_player(bob)
            .map(|history| history.spells_cast_by_player(bob)),
        Some(1)
    );
    assert!(
        crate::condition_eval::evaluate_condition_resolution(
            &game,
            &lost_life_last_turn,
            &context,
        )
        .expect("last-turn condition should evaluate")
    );

    game.next_turn();
    assert_eq!(game.turn.active_player, alice);
    assert_eq!(
        game.last_turn_history_for_player(bob)
            .map(|history| history.spells_cast_by_player(bob)),
        Some(1),
        "Bob's last-turn actions remain visible before his turn would begin"
    );
    // The unqualified "lost life last turn" is about Charlie's turn,
    // regardless of how long Bob's own last turn remains available.
    assert!(!crate::condition_eval::evaluate_condition_resolution(
        &game,
        &lost_life_last_turn,
        &context,
    ).expect("the immediately preceding turn contained no life loss"));

    game.next_turn();
    assert_eq!(game.turn.active_player, charlie);
    assert!(
        game.last_turn_history_for_player(bob).is_none(),
        "Bob's last-turn window expires exactly when his next turn would have begun"
    );
    assert!(
        !crate::condition_eval::evaluate_condition_resolution(
            &game,
            &lost_life_last_turn,
            &context,
        )
        .expect("expired last-turn condition should evaluate")
    );
    assert_eq!(
        game.action_history_for_player(bob)
            .filter(|record| {
                record
                    .event
                    .downcast::<SpellCastEvent>()
                    .is_some_and(|event| event.caster == bob)
            })
            .count(),
        1,
        "ordinary action history does not expire with the narrower last-turn window"
    );
}

#[test]
fn multiplayer_leave_game_800_4c_exiles_when_default_controller_already_left() {
    use crate::card::{CardBuilder, PowerToughness};

    let mut game = GameState::new(vec!["Alice".into(), "Bob".into(), "Charlie".into()], 20);
    let alice = PlayerId::from_index(0);
    let bob = PlayerId::from_index(1);
    let charlie = PlayerId::from_index(2);
    let creature = CardBuilder::new(CardId::from_raw(50_003), "Orphaned Permanent")
        .card_types(vec![CardType::Creature])
        .power_toughness(PowerToughness::fixed(2, 2))
        .build();
    let source = game.create_object_from_card(&creature, charlie, Zone::Battlefield);
    let permanent = game.create_object_from_card(&creature, alice, Zone::Battlefield);
    let stable_id = game.object(permanent).expect("permanent").stable_id;
    game.effect_store.continuous_effects.add_effect(
        ContinuousEffect::gain_control(source, charlie, permanent, bob).until(Until::Forever),
    );
    game.player_mut(alice).expect("Alice").has_left_game = true;
    assert_eq!(game.current_controller(permanent), Some(bob));

    assert!(game.leave_game(bob).expect("checked designation/departure fixture"));

    let exiled = game
        .find_object_by_stable_id(stable_id)
        .expect("orphaned permanent should still be represented in exile");
    assert_eq!(
        game.object(exiled).map(|object| object.zone),
        Some(Zone::Exile)
    );
}

#[test]
fn multiplayer_leave_game_routes_800_4g_h_choices_and_rejects_800_4f_costs() {
    use crate::card::CardBuilder;

    let mut game = GameState::new(vec!["Alice".into(), "Bob".into(), "Charlie".into()], 20);
    let alice = PlayerId::from_index(0);
    let bob = PlayerId::from_index(1);
    let charlie = PlayerId::from_index(2);
    let card = CardBuilder::new(CardId::from_raw(50_004), "Choice Source")
        .card_types(vec![CardType::Artifact])
        .build();
    let source = game.create_object_from_card(&card, charlie, Zone::Battlefield);
    game.effect_store.pending_replacement_choice = Some(PendingReplacementChoice {
        event: crate::events::Event::player_loses_game(alice),
        applicable_effects: Vec::new(),
        applied_effects: HashSet::new(),
        applied_effect_keys: HashSet::new(),
        player: alice,
    });

    assert!(game.leave_game(alice).expect("checked designation/departure fixture"));

    assert_eq!(game.controlling_player_for(charlie), charlie);
    assert_eq!(game.controlling_player_for(alice), bob);
    assert!(
        game.effect_store.pending_replacement_choice.is_none(),
        "a pending choice with no surviving applicable effects should be discarded"
    );
    assert!(
        crate::cost::can_pay_cost(&game, source, alice, &crate::cost::TotalCost::free()).is_err()
    );
}

#[test]
fn enchanted_combat_history_uses_the_interval_since_controllers_previous_upkeep() {
    use crate::card::{CardBuilder, PowerToughness};
    use crate::events::combat::{AttackEventTarget, CreatureAttackedEvent};
    use crate::object::AttachmentTarget;

    let mut game = GameState::new(vec!["Alice".into(), "Bob".into()], 20);
    let alice = PlayerId::from_index(0);
    let bob = PlayerId::from_index(1);
    let creature_card = CardBuilder::new(CardId::from_raw(50_005), "Tracked Creature")
        .card_types(vec![CardType::Creature])
        .power_toughness(PowerToughness::fixed(2, 2))
        .build();
    let aura_card = CardBuilder::new(CardId::from_raw(50_006), "Tracking Aura")
        .card_types(vec![CardType::Enchantment])
        .build();
    let creature = game.create_object_from_card(&creature_card, alice, Zone::Battlefield);
    let aura = game.create_object_from_card(&aura_card, alice, Zone::Battlefield);
    game.object_mut(aura).expect("aura").attached_to = Some(AttachmentTarget::Object(creature));

    game.turn.turn_number = 1;
    game.mark_upkeep_began(alice);
    game.record_turn_history_event(&crate::triggers::TriggerEvent::new(
        CreatureAttackedEvent::new(creature, AttackEventTarget::Player(bob)),
        crate::provenance::ProvNodeId::default(),
    ));
    game.turn.turn_number = 2;
    game.mark_upkeep_began(alice);
    assert!(game.enchanted_permanent_attacked_or_blocked_since_last_upkeep(aura, alice));

    game.turn.turn_number = 3;
    game.mark_upkeep_began(alice);
    assert!(
        !game.enchanted_permanent_attacked_or_blocked_since_last_upkeep(aura, alice),
        "an attack before the previous upkeep must age out of the predicate"
    );
}

#[test]
fn source_block_history_tracks_blocker_and_blocked_attacker_separately() {
    use crate::card::{CardBuilder, PowerToughness};
    use crate::events::combat::CreatureBlockedEvent;

    let mut game = GameState::new(vec!["Alice".into(), "Bob".into()], 20);
    let alice = PlayerId::from_index(0);
    let creature_card = CardBuilder::new(CardId::from_raw(50_007), "Tracked Creature")
        .card_types(vec![CardType::Creature])
        .power_toughness(PowerToughness::fixed(2, 2))
        .build();
    let blocker = game.create_object_from_card(&creature_card, alice, Zone::Battlefield);
    let attacker = game.create_object_from_card(&creature_card, alice, Zone::Battlefield);

    game.turn.turn_number = 1;
    game.mark_upkeep_began(alice);
    game.record_turn_history_event(&crate::triggers::TriggerEvent::new(
        CreatureBlockedEvent::new(blocker, attacker),
        crate::provenance::ProvNodeId::default(),
    ));
    game.turn.turn_number = 2;
    game.mark_upkeep_began(alice);
    assert!(game.source_blocked_or_became_blocked_since_last_upkeep(blocker, alice));
    assert!(game.source_blocked_or_became_blocked_since_last_upkeep(attacker, alice));

    game.turn.turn_number = 3;
    game.mark_upkeep_began(alice);
    assert!(!game.source_blocked_or_became_blocked_since_last_upkeep(blocker, alice));
    assert!(!game.source_blocked_or_became_blocked_since_last_upkeep(attacker, alice));
}

#[test]
fn ordinary_untap_keeps_unrelated_characteristics_warm_and_clones_independent() {
    use crate::card::PowerToughness;
    use crate::zone::Zone;
    let mut game = GameState::new(vec!["Alice".into(), "Bob".into()], 20);
    let alice = PlayerId::from_index(0);
    let creature = CardDefinitionBuilder::new(CardId::from_raw(90_011), "Cache Test Creature")
        .card_types(vec![CardType::Creature])
        .power_toughness(PowerToughness::fixed(2, 2))
        .build();
    let ids: Vec<_> = (0..200)
        .map(|_| game.create_object_from_definition(&creature, alice, Zone::Battlefield))
        .collect();
    game.tap(ids[0]);
    game.refresh_continuous_state().expect("test continuous state refresh succeeds");
    game.prewarm_calculated_characteristics(&ids);
    let before = game.work_counters();
    let mut branch = game.clone();
    branch.untap(ids[0]);
    branch.prewarm_calculated_characteristics(&ids);
    assert!(game.is_tapped(ids[0]));
    assert!(!branch.is_tapped(ids[0]));
    assert!(branch.work_counters().characteristics_full_recomputes <= 1);
    assert_eq!(branch.work_counters().continuous_global_invalidations, 0);
    assert_eq!(game.work_counters(), before);
    branch.object_mut(ids[1]).unwrap().name = "Changed in branch".into();
    assert_eq!(
        game.object(ids[1]).unwrap().name.as_str(),
        "Cache Test Creature"
    );
    assert_eq!(game.battlefield, branch.battlefield);
}

#[test]
fn clearing_goad_ends_prior_sources_but_allows_later_goad() {
    let mut game = GameState::new(vec!["Alice".into(), "Bob".into(), "Carol".into()], 20);
    let alice = game.players[0].id;
    let bob = game.players[1].id;
    let carol = game.players[2].id;
    let card = crate::card::CardBuilder::new(CardId::new(), "Goad fixture")
        .card_types(vec![CardType::Creature])
        .build();
    let target = game.create_object_from_card(&card, alice, Zone::Battlefield);
    let untouched = game.create_object_from_card(&card, alice, Zone::Battlefield);
    let source = game.create_object_from_card(&card, bob, Zone::Battlefield);
    std::sync::Arc::make_mut(&mut game.object_mut(target).unwrap().abilities).push(
        crate::ability::Ability::static_ability(
            crate::static_abilities::StaticAbility::goaded_by_source_controller(source),
        ),
    );
    game.add_goad_effect(target, carol, Until::YourNextTurn, source);
    game.add_goad_effect(untouched, carol, Until::YourNextTurn, source);
    game.refresh_continuous_state().expect("test continuous state refresh succeeds");
    assert_eq!(
        game.active_goaders_for(target),
        [bob, carol].into_iter().collect()
    );
    game.clear_goad(target);
    assert!(!game.is_goaded(target));
    assert!(game.is_goaded(untouched));
    game.add_goad_effect(target, carol, Until::YourNextTurn, source);
    assert_eq!(
        game.active_goaders_for(target),
        [carol].into_iter().collect()
    );
    game.clear_goad(target);
    game.effect_store
        .continuous_effects
        .record_attachment(source);
    assert_eq!(game.active_goaders_for(target), [bob].into_iter().collect());
}

#[test]
fn verified_library_epoch_forgets_old_identity_and_aliases() {
    let mut game = GameState::new(vec!["Alice".into()], 20);
    let alice = PlayerId::from_index(0);
    let old = (0..3).map(|slot| game.create_hidden_card_placeholder(
        alice, Zone::Library, slot, format!("ziffle:old:{slot}"),
    )).collect::<Vec<_>>();
    let old_stable = old.iter().map(|id| game.object(*id).unwrap().stable_id).collect::<HashSet<_>>();
    let definition = CardDefinitionBuilder::new(CardId::from_raw(120_001), "Previously Known")
        .card_types(vec![CardType::Land]).build();
    game.reveal_hidden_card_with_definition(old[0], &definition).unwrap();
    game.queue_verified_hidden_library_epoch(alice, "fresh".into(), 3, 0,
        Some((0..3).map(|slot| format!("ziffle:old:{slot}")).collect())).unwrap();
    game.shuffle_player_library(alice);
    assert!(game.verified_hidden_library_epoch_error().is_none());
    for (position, id) in game.player(alice).unwrap().library.iter().enumerate() {
        let info = game.hidden_card_info(*id).unwrap();
        assert_eq!(info.origin_commitment.as_deref(), Some(format!("ziffle:fresh:{position}").as_str()));
        assert!(!old.contains(id), "verified shuffle must retire old object IDs");
        assert!(!old_stable.contains(&game.object(*id).unwrap().stable_id));
        assert!(game.object(*id).unwrap().card.is_none());
    }
    for id in old {
        assert!(game.object(id).is_none());
        assert!(game.hidden_card_info(id).is_none());
        assert!(game.current_object_id_after_zone_change(id).is_none());
    }
}

#[test]
fn verified_library_epoch_replays_shuffle_draw_and_repeated_insert_without_aliases() {
    let mut game = GameState::new(vec!["Alice".into()], 20);
    let alice = PlayerId::from_index(0);
    for slot in 0..3 {
        game.create_hidden_card_placeholder(alice, Zone::Library, slot, format!("ziffle:old:{slot}"));
    }
    game.queue_verified_hidden_library_epoch(alice, "first".into(), 3, 0, None).unwrap();
    let mut replay = game.clone();
    game.shuffle_player_library(alice);
    replay.shuffle_player_library(alice);
    let first_ids = game.player(alice).unwrap().library.to_vec();
    assert_eq!(replay.player(alice).unwrap().library.to_vec(), first_ids);
    let drawn = game.draw_cards(alice, 1)[0];
    assert_eq!(replay.draw_cards(alice, 1), vec![drawn]);
    assert_eq!(game.hidden_card_info(drawn).unwrap().public_commitment.as_deref(), Some("ziffle:first:2"));
    assert_eq!(game.object(drawn).unwrap().stable_id, StableId::from(first_ids[2]));
    let returned = game.move_object_by_game_rule(drawn, Zone::Library).unwrap();
    game.queue_verified_hidden_library_epoch(alice, "second".into(), 3, 1,
        Some((0..3).map(|slot| format!("ziffle:first:{slot}")).collect())).unwrap();
    game.shuffle_player_library(alice);
    assert!(game.verified_hidden_library_epoch_error().is_none());
    for old in first_ids.into_iter().chain([drawn, returned]) {
        assert!(game.current_object_id_after_zone_change(old).is_none());
        assert!(game.hidden_card_info(old).is_none());
    }
    for info in game.hidden_card_entries().map(|(_, info)| info) {
        assert!(info.commitment.starts_with("ziffle:second:"));
        assert!(info.origin_commitment.as_ref().unwrap().starts_with("ziffle:second:"));
    }
}

#[test]
fn verified_library_epoch_keeps_tutor_exclusion_and_reinsertion() {
    let mut game = GameState::new(vec!["Alice".into()], 20);
    let alice = PlayerId::from_index(0);
    let old = (0..3).map(|slot| game.create_hidden_card_placeholder(
        alice, Zone::Library, slot, format!("ziffle:old:{slot}"),
    )).collect::<Vec<_>>();
    let chosen = old[1];
    game.queue_verified_hidden_library_epoch(alice, "tutor".into(), 2, 0,
        Some(vec!["ziffle:old:0".into(), "ziffle:old:2".into()])).unwrap();
    assert!(game.shuffle_library_except_then_insert_from_top(alice, &[chosen], 1, "tutor"));
    assert!(game.verified_hidden_library_epoch_error().is_none());
    assert_eq!(game.player(alice).unwrap().library.last(), Some(&chosen));
    assert_eq!(game.hidden_card_info(chosen).unwrap().commitment, "ziffle:old:1");
    for position in 0..2 {
        let id = game.player(alice).unwrap().library[position];
        assert!(!old.contains(&id));
        assert_eq!(game.hidden_card_info(id).unwrap().commitment, format!("ziffle:tutor:{position}"));
    }
}

#[test]
fn verified_library_epoch_rejects_wrong_ciphertext_set_without_fallback() {
    for (count, inputs) in [(2, None), (3, Some(vec!["ziffle:old:0".into(), "ziffle:old:1".into(), "ziffle:other:2".into()]))] {
        let mut game = GameState::new(vec!["Alice".into()], 20);
        let alice = PlayerId::from_index(0);
        let old = (0..3).map(|slot| game.create_hidden_card_placeholder(
            alice, Zone::Library, slot, format!("ziffle:old:{slot}"),
        )).collect::<Vec<_>>();
        game.queue_verified_hidden_library_epoch(alice, "invalid".into(), count, 0, inputs).unwrap();
        game.shuffle_player_library(alice);
        assert!(game.verified_hidden_library_epoch_error().is_some());
        assert_eq!(game.player(alice).unwrap().library.to_vec(), old);
        assert_eq!(game.hidden_card_entries().count(), 3);
    }
}

#[test]
fn verified_library_epoch_singleton_rotates_identity_and_empty_epoch_is_valid() {
    for count in 0..2 {
        let mut game = GameState::new(vec!["Alice".into()], 20);
        let alice = PlayerId::from_index(0);
        for slot in 0..count {
            game.create_hidden_card_placeholder(alice, Zone::Library, slot as u16, format!("ziffle:old:{slot}"));
        }
        let old = game.player(alice).unwrap().library.to_vec();
        game.queue_verified_hidden_library_epoch(alice, "small".into(), count, 0, None).unwrap();
        game.shuffle_player_library(alice);
        assert!(game.verified_hidden_library_epoch_error().is_none());
        assert_eq!(game.player(alice).unwrap().library.len(), count);
        assert!(game.player(alice).unwrap().library.iter().all(|id| !old.contains(id)));
    }
}

#[test]
fn verified_library_epoch_private_replay_openings_wait_for_their_zone_or_view() {
    let alice = PlayerId::from_index(0);
    let bob = PlayerId::from_index(1);
    let definition = CardDefinitionBuilder::new(CardId::from_raw(120_002), "Private land")
        .card_types(vec![CardType::Land]).build();
    for zone in [Zone::Hand, Zone::Library] {
        let mut game = GameState::new(vec!["Alice".into(), "Bob".into()], 20);
        for slot in 0..3 {
            game.create_hidden_card_placeholder(alice, Zone::Library, slot, format!("ziffle:old:{slot}"));
        }
        game.queue_verified_hidden_library_epoch(alice, "private".into(), 3, 0, None).unwrap();
        let info = HiddenCardInfo {
                incarnation: Some(0),
            owner: alice, zone, slot: 7, commitment: "manifest:7".into(),
            origin_slot: Some(2), origin_commitment: Some("ziffle:private:2".into()),
            public_slot: Some(2), public_commitment: Some("ziffle:private:2".into()),
        };
        assert!(game.queue_verified_hidden_library_replay_opening(&info, &definition, alice).unwrap());
        game.shuffle_player_library(alice);
        let top = *game.player(alice).unwrap().library.last().unwrap();
        assert!(game.is_hidden_card_placeholder(top), "a private identity must not be installed at shuffle time");
        if zone == Zone::Hand {
            let drawn = game.draw_cards(alice, 1)[0];
            assert_eq!(game.object(drawn).unwrap().name, "Private land");
            assert_eq!(game.hidden_card_info(drawn).unwrap().origin_commitment.as_deref(), Some("ziffle:private:2"));
        } else {
            game.hydrate_verified_library_replay_view(&[top], &[bob], false);
            assert!(game.is_hidden_card_placeholder(top), "an unrelated private view must not hydrate the card");
            game.hydrate_verified_library_replay_view(&[top], &[alice], false);
            assert_eq!(game.object(top).unwrap().name, "Private land");
            assert!(game.player(alice).unwrap().library.iter().take(2).all(|id| game.is_hidden_card_placeholder(*id)));
        }
    }
}

#[cfg(test)]
mod departure_notification_contract_tests {
    use super::*;
    use crate::ability::Ability;
    use crate::effect::Effect;
    use crate::triggers::{Trigger, TriggerQueue};
    use crate::target::ObjectFilter;
    fn check(phased: bool) {
        let mut game = GameState::new(vec!["Alice".into(),"Bob".into(),"Charlie".into()],20);
        let alice = PlayerId::from_index(0); let bob = PlayerId::from_index(1);
        let departing = CardDefinitionBuilder::new(CardId::new(),"Departing creature")
            .card_types(vec![CardType::Creature]).build();
        let id = game.create_object_from_definition(&departing,alice,Zone::Battlefield);
        if phased { game.phase_out(id); }
        let watcher = CardDefinitionBuilder::new(CardId::new(),"Departure observer")
            .card_types(vec![CardType::Enchantment])
            .with_ability(Ability::triggered(Trigger::leaves_battlefield(ObjectFilter::creature()),vec![Effect::gain_life(1)]))
            .with_ability(Ability::triggered(Trigger::dies(ObjectFilter::creature()),vec![Effect::gain_life(10)]))
            .with_ability(Ability::triggered(Trigger::new(crate::triggers::zone_changes::ZoneChangeTrigger::new()),vec![Effect::gain_life(100)]))
            .build();
        game.create_object_from_definition(&watcher,bob,Zone::Battlefield);
        game.take_pending_trigger_events();
        assert!(game.leave_game(alice).expect("checked designation/departure fixture")); assert!(game.object(id).is_none());
        let events = game.take_pending_trigger_events();
        let departures = events.iter().filter(|event| event.object_id() == Some(id)).collect::<Vec<_>>();
        assert_eq!(departures.len(),usize::from(!phased));
        let mut queue = TriggerQueue::new();
        for event in &departures {
            assert_ne!(event.kind(),crate::events::EventKind::ZoneChange,"departure is not a zone change");
            assert!(event.downcast::<crate::events::ZoneChangeEvent>().is_none(),"departure must not claim destination objects");
            let entries=crate::triggers::check_triggers(&game,event);
            assert_eq!(entries.len(),1,"only the leaves-the-battlefield ability triggers");
            assert_eq!(entries[0].controller,bob);
            assert_eq!(entries[0].triggering_event.snapshot().unwrap().object_id,id);
            for entry in entries { queue.add(entry); }
        }
        crate::game_loop::put_triggers_on_stack(&mut game,&mut queue).unwrap();
        assert_eq!(game.stack.len(),usize::from(!phased));
        if !phased { crate::game_loop::resolve_stack_entry(&mut game).unwrap(); }
        assert_eq!(game.player(bob).unwrap().life,20+i32::from(!phased));
    }
    #[test] fn phased_in_departure_has_only_ltb_notification_and_resolves() { check(false); }
    #[test] fn phased_out_departure_emits_no_ltb_notification() { check(true); }
}

#[cfg(test)]
mod departure_lki_batch_contract_tests {
    use super::*;
    use crate::ability::Ability;
    use crate::effect::Effect;
    use crate::target::ObjectFilter;
    use crate::triggers::{Trigger, TriggerQueue};
    #[test]
    fn surviving_controller_gets_departed_sources_lki_trigger() {
        let mut game=GameState::new(vec!["Alice".into(),"Bob".into(),"Charlie".into()],20);
        let alice=PlayerId::from_index(0);let bob=PlayerId::from_index(1);
        let card=CardDefinitionBuilder::new(CardId::new(),"Borrowed departure source")
            .card_types(vec![CardType::Creature])
            .with_ability(Ability::triggered(Trigger::this_leaves_battlefield(),vec![Effect::gain_life(2)])).build();
        let object=game.create_object_from_definition(&card,alice,Zone::Battlefield);
        game.set_current_controller(object,bob).expect("finite controller fixture must refresh successfully");game.take_pending_trigger_events();
        assert!(game.leave_game(alice).expect("checked designation/departure fixture"));assert!(game.object(object).is_none());
        let mut queue=TriggerQueue::new();
        crate::game_loop::put_triggers_on_stack(&mut game,&mut queue).unwrap();
        assert_eq!(game.stack.len(),1,"the removed source's LKI ability belongs to surviving Bob");
        assert_eq!(game.stack[0].controller,bob);
        crate::game_loop::resolve_stack_entry(&mut game).unwrap();
        assert_eq!(game.player(bob).unwrap().life,22);
    }
    #[test]
    fn simultaneous_departures_group_one_or_more_and_keep_each() {
        use crate::triggers::zone_changes::{ZoneChangeTrigger,CountMode};
        let mut game=GameState::new(vec!["Alice".into(),"Bob".into(),"Charlie".into()],20);
        let alice=PlayerId::from_index(0);let bob=PlayerId::from_index(1);
        let card=CardDefinitionBuilder::new(CardId::new(),"Batch departing creature").card_types(vec![CardType::Creature]).build();
        for _ in 0..2 {game.create_object_from_definition(&card,alice,Zone::Battlefield);}
        let watcher=CardDefinitionBuilder::new(CardId::new(),"Batch departure observer")
            .card_types(vec![CardType::Enchantment])
            .with_ability(Ability::triggered(Trigger::leaves_battlefield(ObjectFilter::creature()),vec![Effect::gain_life(1)]))
            .with_ability(Ability::triggered(Trigger::new(ZoneChangeTrigger::leaves_battlefield(ObjectFilter::creature()).count(CountMode::OneOrMore)),vec![Effect::gain_life(10)]))
            .build();game.create_object_from_definition(&watcher,bob,Zone::Battlefield);game.take_pending_trigger_events();
        assert!(game.leave_game(alice).expect("checked designation/departure fixture"));let mut queue=TriggerQueue::new();
        crate::game_loop::put_triggers_on_stack(&mut game,&mut queue).unwrap();
        assert_eq!(game.stack.len(),3,"two per-object and one grouped LTB trigger");
        while !game.stack.is_empty() {crate::game_loop::resolve_stack_entry(&mut game).unwrap();}
        assert_eq!(game.player(bob).unwrap().life,32);
    }
}

#[test]
fn hidden_incarnation_tracks_zone_cycles_and_survives_hydration_and_native_rollback() {
    let alice = PlayerId::from_index(0);
    let mut game = GameState::new(vec!["Alice".into(), "Bob".into()], 20);
    let old = game.create_hidden_card_placeholder(alice, Zone::Exile, 7, "same-commitment".into());
    let original = game.hidden_card_info(old).unwrap().clone();
    assert_eq!(original.incarnation, Some(0));
    let before = game.clone();
    let hand = game.move_object_by_game_rule(old, Zone::Hand).unwrap();
    assert_eq!(game.hidden_card_info(hand).unwrap().incarnation, Some(1));
    let exiled = game.move_object_by_game_rule(hand, Zone::Exile).unwrap();
    let reentered = game.hidden_card_info(exiled).unwrap().clone();
    assert_ne!(old, exiled); assert_eq!(reentered.incarnation, Some(2));
    assert_eq!((reentered.owner, reentered.zone, reentered.slot, &reentered.commitment),
        (original.owner, original.zone, original.slot, &original.commitment));
    let definition = CardDefinitionBuilder::new(CardId::new(), "Authenticated incarnation")
        .card_types(vec![CardType::Sorcery]).build();
    game.reveal_hidden_card_with_definition(exiled, &definition).unwrap();
    assert_eq!(game.hidden_card_info(exiled).unwrap().incarnation, Some(2));
    let mut updated = game.hidden_card_info(exiled).unwrap().clone(); updated.incarnation = Some(0);
    game.set_hidden_card_info(exiled, updated);
    assert_eq!(game.hidden_card_info(exiled).unwrap().incarnation, Some(2), "hydration cannot reset generation");
    let grave = game.move_object_by_game_rule(exiled, Zone::Graveyard).unwrap();
    let hidden_again = game.move_object_by_game_rule(grave, Zone::Exile).unwrap();
    assert_eq!(game.hidden_card_info(hidden_again).unwrap().incarnation, Some(4), "public zones retain the generation");
    game.restore_execution_checkpoint(before, false);
    assert_eq!(game.hidden_card_info(old).unwrap(), &original);
    assert!(game.object(hidden_again).is_none());
}

#[test]
fn hidden_incarnation_exhaustion_rejects_before_mutation_and_unknown_does_not_restart() {
    let alice = PlayerId::from_index(0);
    let mut game = GameState::new(vec!["Alice".into()], 20);
    let card = game.create_hidden_card_placeholder(alice, Zone::Exile, 7, "commitment".into());
    game.auxiliary_tracking_mut().hidden_cards.get_mut(&card).unwrap().incarnation = Some(u64::MAX);
    let ids = game.next_object_id_counter(); let before = game.hidden_card_info(card).unwrap().clone();
    assert!(game.move_object_by_game_rule(card, Zone::Hand).is_none());
    assert_eq!(game.next_object_id_counter(), ids); assert_eq!(game.hidden_card_info(card).unwrap(), &before);
    assert_eq!(game.object(card).unwrap().zone, Zone::Exile);
    game.auxiliary_tracking_mut().hidden_cards.get_mut(&card).unwrap().incarnation = None;
    let moved = game.move_object_by_game_rule(card, Zone::Hand).unwrap();
    assert_eq!(game.hidden_card_info(moved).unwrap().incarnation, None);
    let mut refreshed = game.hidden_card_info(moved).unwrap().clone(); refreshed.incarnation = Some(0);
    game.set_hidden_card_info(moved, refreshed);
    assert_eq!(game.hidden_card_info(moved).unwrap().incarnation, None);
}

#[test]
fn anonymous_hidden_epochs_do_not_reuse_an_earlier_incarnation_even_with_the_same_ciphertext_hash() {
    let alice = PlayerId::from_index(0);
    let mut game = GameState::new(vec!["Alice".into()], 20);
    let card = game.create_hidden_card_placeholder(alice, Zone::Library, 0, "ziffle:reused:0".into());
    let original = game.hidden_card_info(card).unwrap().clone();
    game.queue_verified_hidden_library_epoch(alice, "reused".into(), 1, game.irreversible_random_count(), None).unwrap();
    game.shuffle_player_library(alice);
    assert!(game.verified_hidden_library_epoch_error().is_none());
    let first = game.player(alice).unwrap().library[0];
    let first_info = game.hidden_card_info(first).unwrap().clone();
    assert_eq!(first_info.commitment, original.commitment);
    assert!(first_info.incarnation > original.incarnation);
    let hand = game.move_object_by_game_rule(first, Zone::Hand).unwrap();
    let exile = game.move_object_by_game_rule(hand, Zone::Exile).unwrap();
    let offered = game.hidden_card_info(exile).unwrap().incarnation;
    let _library = game.move_object_by_game_rule(exile, Zone::Library).unwrap();
    let before = game.clone(); let high_water = game.hidden_incarnation_high_water();
    game.queue_verified_hidden_library_epoch(alice, "reused".into(), 1, game.irreversible_random_count(), None).unwrap();
    game.shuffle_player_library(alice);
    assert!(game.verified_hidden_library_epoch_error().is_none());
    let second = game.player(alice).unwrap().library[0];
    assert_eq!(game.hidden_card_info(second).unwrap().commitment, original.commitment);
    assert!(game.hidden_card_info(second).unwrap().incarnation > offered);
    assert!(game.hidden_incarnation_high_water() > high_water);
    game.restore_execution_checkpoint(before, false);
    assert_eq!(game.hidden_incarnation_high_water(), high_water);
    game.auxiliary_tracking_mut().hidden_incarnation_high_water = u64::MAX;
    let library = game.player(alice).unwrap().library.clone();
    assert!(game.reserve_hidden_incarnation_epoch().is_err());
    assert_eq!(game.player(alice).unwrap().library, library);
}

#[test]
fn scoped_cast_activation_payment_restrictions_filter_objects_and_refresh_when_dirty() {
    use crate::ability::Ability;
    use crate::static_abilities::StaticAbility;
    use crate::effect::Restriction;
    use crate::target::{ObjectFilter, PlayerFilter};
    use crate::costs::{Cost, PaymentReason};
    let mut game = GameState::new(vec!["Alice".into(), "Bob".into()], 20);
    let alice = PlayerId::from_index(0); let bob = PlayerId::from_index(1);
    let lock = CardDefinitionBuilder::new(CardId::new(), "Filtered cost restriction")
        .card_types(vec![CardType::Enchantment])
        .with_ability(Ability::static_ability(StaticAbility::restriction(Restriction::CastOrActivatePayments {
            player: PlayerFilter::Opponent, pay_life: true, sacrifice: Some(ObjectFilter::creature()),
            exempt_mana_abilities: false,
        }, "Opponent casting and activation payment restriction".to_string()))).build();
    let lock = game.create_object_from_definition(&lock, alice, Zone::Battlefield);
    let card = |types| CardDefinitionBuilder::new(CardId::new(), "Cost subject").card_types(types).build();
    let creature = game.create_object_from_definition(&card(vec![CardType::Creature]), bob, Zone::Battlefield);
    let land_creature = game.create_object_from_definition(&card(vec![CardType::Land,CardType::Creature]), bob, Zone::Battlefield);
    let artifact = game.create_object_from_definition(&card(vec![CardType::Artifact]), bob, Zone::Battlefield);
    // Dirty queries must see a newly introduced prohibition before an explicit refresh.
    assert!(game.player_cant_pay_life_to_cast_or_activate(bob));
    assert!(!game.player_cant_pay_life_to_cast_or_activate(alice));
    for reason in [PaymentReason::CastSpell, PaymentReason::ActivateAbility, PaymentReason::ActivateManaAbility] {
        assert!(!game.can_pay_life_with_reason(bob, 1, reason));
        assert!(game.can_pay_life_with_reason(alice, 1, reason));
        assert!(game.validate_cost_for_payment_reason(bob,creature,&Cost::life(0),reason).is_ok(), "zero life is a legal payment");
        for subject in [creature,land_creature] { assert!(game.validate_cost_for_payment_reason(bob,subject,&Cost::sacrifice_self(),reason).is_err()); }
        assert!(game.validate_cost_for_payment_reason(bob,artifact,&Cost::sacrifice_self(),reason).is_ok());
    }
    game.refresh_continuous_state().unwrap();
    assert!(game.can_pay_life_with_reason(bob, 1, PaymentReason::Effect));
    assert!(game.validate_cost_for_payment_reason(bob,creature,&Cost::sacrifice_self(),PaymentReason::Effect).is_ok());
    game.object_mut(creature).unwrap().card_types = vec![CardType::Artifact].into();
    assert!(!game.player_cant_sacrifice_object_to_cast_or_activate(bob,creature), "current derived types, not printed types");
    game.move_object_by_effect(lock, Zone::Graveyard).unwrap();
    assert!(!game.player_cant_pay_life_to_cast_or_activate(bob), "dirty source removal invalidates cached restriction");
    assert!(!game.player_cant_sacrifice_object_to_cast_or_activate(bob,land_creature));
    let alice_creature = game.create_object_from_definition(&card(vec![CardType::Creature]), alice, Zone::Battlefield);
    game.refresh_continuous_state().unwrap();
    let mut tracker = CantEffectTracker::default();
    crate::effect::RestrictionExt::apply(&Restriction::CastOrActivatePayments {
        player: PlayerFilter::Any, pay_life: false,
        sacrifice: Some(ObjectFilter::creature().controlled_by(PlayerFilter::IteratedPlayer)),
        exempt_mana_abilities: false,
    }, &mut game, &mut tracker, alice, None, Some(bob));
    game.effect_store.cant_effects.merge(tracker);
    assert!(game.player_cant_sacrifice_object_to_cast_or_activate(bob,land_creature), "retain the generating iteration's binding");
    assert!(!game.player_cant_sacrifice_object_to_cast_or_activate(alice,alice_creature));
}


#[test]
fn lasting_designation_without_generated_effects_survives_mana_cache_optimization() {
    let mut game = GameState::new(vec!["Alice".into(), "Bob".into()], 20);
    let alice = PlayerId::from_index(0);
    let marker = CardDefinitionBuilder::new(CardId::new(), "Static threshold")
        .card_types(vec![CardType::Artifact])
        .with_ability(crate::ability::Ability::static_ability(
            crate::static_abilities::StaticAbility::keyword_marker(
                "If you control one or more tapped permanents, you are in your threshold for the rest of the game."
            )
        ))
        .build();
    let source = game.create_object_from_definition(&marker, alice, Zone::Battlefield);
    game.refresh_continuous_state().unwrap();
    assert!(!game.has_player_designation(alice, "threshold"));
    game.tap(source);
    game.with_player_mana_mut(alice, |player| {
        player.mana_pool.add(crate::mana::ManaSymbol::Colorless, 1);
    });
    assert!(!game.retain_continuous_state_after_mana_activation(),
        "a tap-dependent static rule still needs its refresh even with no generated effects");
    game.refresh_continuous_state().unwrap();
    assert!(game.has_player_designation(alice, "threshold"));
    game.untap(source);
    game.refresh_continuous_state().unwrap();
    assert!(game.has_player_designation(alice, "threshold"));
}

#[test]
fn battlefield_special_action_summary_tracks_ignore_permissions_and_rooms() {
    let mut game = GameState::new(vec!["Alice".into(), "Bob".into()], 20);
    let alice = PlayerId::from_index(0);
    let card = crate::card::CardBuilder::new(CardId::new(), "Permission source")
        .card_types(vec![CardType::Enchantment]).build();
    let id = game.create_object_from_card(&card, alice, Zone::Battlefield);
    assert!(!game.board_static_summary().battlefield_special_action);
    let mut fork = game.clone();
    let rule = ironsmith_core::StaticAbility::attached_controller_may_sacrifice_permanent_to_ignore_source_effect_until_end_of_turn(
        "Sacrifice a permanent to ignore this effect until end of turn",
    );
    fork.object_mut(id).unwrap().abilities_mut().push(crate::ability::Ability::static_ability(
        crate::static_abilities::StaticAbility::from_model(rule),
    ));
    assert!(fork.board_static_summary().battlefield_special_action);
    assert!(!game.board_static_summary().battlefield_special_action);
    game.object_mut(id).unwrap().linked_face_layout = crate::card::LinkedFaceLayout::Split;
    assert!(game.board_static_summary().battlefield_special_action);
}

#[test]
fn prewarming_duplicate_and_absent_ids_retains_the_valid_result() {
    use crate::continuous::{ContinuousEffect, EffectTarget, Modification};
    let mut game = GameState::new(vec!["Alice".into()], 20);
    let player = PlayerId::from_index(0);
    let bear = CardDefinitionBuilder::new(CardId::new(), "Prewarm Bear")
        .card_types(vec![CardType::Creature])
        .power_toughness(crate::card::PowerToughness::fixed(2, 2))
        .build();
    let id = game.create_object_from_definition(&bear, player, Zone::Battlefield);
    let absent = ObjectId::from_raw(999999);
    let check = |game: &GameState, expected| {
        game.runtime_cache.characteristics_cache.clear();
        game.prewarm_calculated_characteristics(&[id, absent, id]);
        let held = game.calculated_characteristics_if_held(id).unwrap().unwrap();
        assert_eq!(held.power, Some(expected));
        assert!(game.calculated_characteristics_arc(absent).is_none());
    };
    game.refresh_continuous_state().unwrap();
    check(&game, 2);
    game.effect_store.continuous_effects.add_effect(ContinuousEffect::new(
        id, player, EffectTarget::AllCreatures,
        Modification::ModifyPowerToughness { power: 1, toughness: 1 },
    ));
    game.refresh_continuous_state().unwrap();
    check(&game, 3);
}

#[test]
fn isolated_recipient_tracks_effect_identity_expiration_and_object_edits() {
    use crate::continuous::{ContinuousEffect, EffectSourceType};
    use crate::effect::Until;
    use crate::static_abilities::{StaticAbility, StaticAbilityId};

    let mut game = GameState::new(vec!["A".into(), "B".into()], 20);
    let player = PlayerId::from_index(0);
    let bear = CardDefinitionBuilder::new(CardId::new(), "Independent recipient")
        .card_types(vec![CardType::Creature])
        .power_toughness(crate::card::PowerToughness::fixed(2, 2))
        .build();
    let a = game.create_object_from_definition(&bear, player, Zone::Battlefield);
    let b = game.create_object_from_definition(&bear, player, Zone::Battlefield);
    game.refresh_continuous_state().unwrap();
    let mut fork = game.clone();
    let grant =
        ContinuousEffect::grant_ability(a, player, b, StaticAbility::flying(), Until::EndOfTurn)
            .with_source_type(EffectSourceType::Resolution {
                locked_targets: vec![b],
            });
    let registration = game.effect_store.continuous_effects.add_effect(grant);
    fork.effect_store
        .continuous_effects
        .add_effect(ContinuousEffect::pump(a, player, b, 2, 1, Until::EndOfTurn));
    let check = |game: &mut GameState, power, flying| {
        game.refresh_continuous_state().unwrap();
        game.runtime_cache.characteristics_cache.clear();
        game.prewarm_calculated_characteristics(&[a, b, b]);
        let current = game.calculated_characteristics_arc(b).unwrap();
        assert_eq!(current.power, Some(power));
        assert_eq!(
            current
                .static_abilities
                .iter()
                .any(|ability| ability.id() == StaticAbilityId::Flying),
            flying
        );
        let other = game.calculated_characteristics_arc(a).unwrap();
        assert_eq!(other.power, Some(2));
        assert!(
            !other
                .static_abilities
                .iter()
                .any(|ability| ability.id() == StaticAbilityId::Flying)
        );
        current
    };
    let granted = check(&mut game, 2, true);
    assert!(
        game.runtime_cache
            .effect_free_baseline
            .borrow()
            .isolated
            .is_some()
    );
    game.runtime_cache.characteristics_cache.clear();
    assert!(Arc::ptr_eq(
        &granted,
        &game.calculated_characteristics_arc(b).unwrap()
    ));
    check(&mut fork, 4, false);
    game.object_mut(b)
        .unwrap()
        .counters
        .insert(crate::CounterType::PlusOnePlusOne, 1);
    check(&mut game, 3, true);
    game.effect_store
        .continuous_effects
        .remove_effect(registration);
    check(&mut game, 3, false);
    check(&mut fork, 4, false);
    fork.effect_store
        .continuous_effects
        .add_effect(ContinuousEffect::pump(a, player, b, 3, 2, Until::EndOfTurn));
    assert!(crate::continuous::independent_layers(&fork.all_continuous_effects()));
    check(&mut fork, 7, false);
}

#[test]
fn independent_layers_keep_replacements_and_off_board_cards_in_sync() {
    use crate::ability::ProtectionFrom;
    use crate::continuous::{ContinuousEffect, ContinuousEffectGroupId, EffectSourceType};
    use crate::effect::Until;
    use crate::static_abilities::StaticAbility;
    let mut game = GameState::new(vec!["A".into(), "B".into()], 20);
    let player = PlayerId::from_index(0);
    let card = CardDefinitionBuilder::new(CardId::new(), "Observer")
        .card_types(vec![CardType::Creature])
        .power_toughness(crate::card::PowerToughness::fixed(2, 2))
        .with_ability(crate::Ability::static_ability(
            StaticAbility::enters_tapped_ability(),
        ))
        .build();
    let a = game.create_object_from_definition(&card, player, Zone::Battlefield);
    let b = game.create_object_from_definition(&card, player, Zone::Battlefield);
    let c = game.create_object_from_definition(&card, player, Zone::Battlefield);
    let hidden = game.create_object_from_definition(&card, player, Zone::Hand);
    let grave = game.create_object_from_definition(&card, player, Zone::Graveyard);
    let ids = [hidden, a, b, c, grave];
    let check = |game: &mut GameState, protection: Option<ObjectId>, power: i32| {
        game.refresh_continuous_state().unwrap();
        game.update_replacement_effects().unwrap();
        let effects = game.all_continuous_effects_arc();
        assert!(crate::continuous::independent_layers(&effects));
        let expected = game.calculated_characteristics_batch_with_effects(&ids, &effects);
        game.runtime_cache.characteristics_cache.clear();
        game.prewarm_calculated_characteristics(&ids);
        for id in ids {
            let actual = game.calculated_characteristics_arc(id).unwrap();
            assert_eq!(format!("{actual:?}"), format!("{:?}", expected[&id]));
            if id == hidden || id == grave {
                let cache = game.runtime_cache.effect_free_baseline.borrow();
                assert!(Arc::ptr_eq(&actual, &cache.entries[&id].characteristics));
            }
        }
        assert_eq!(expected[&b].power, Some(power));
        for id in [a, b, c] {
            let count = game
                .effect_store
                .replacement_effects
                .static_ability_effects()
                .filter(|effect| effect.source == id)
                .count();
            assert_eq!(count, 1 + usize::from(Some(id) == protection));
        }
    };
    game.refresh_continuous_state().unwrap();
    game.update_replacement_effects().unwrap();
    let grant = |target| {
        ContinuousEffect::grant_ability(
            c,
            player,
            target,
            StaticAbility::protection(ProtectionFrom::Creatures),
            Until::EndOfTurn,
        )
        .with_source_type(EffectSourceType::Resolution {
            locked_targets: vec![target],
        })
    };
    let pump = ContinuousEffect::pump(c, player, b, 2, 1, Until::EndOfTurn);
    let pump_id = game
        .effect_store
        .continuous_effects
        .add_effect(pump.clone());
    let mut branch = game.clone();
    let protection_id = game.effect_store.continuous_effects.add_effect(grant(a));
    branch.effect_store.continuous_effects.add_effect(grant(b));
    check(&mut game, Some(a), 4);
    check(&mut branch, Some(b), 4);
    game.effect_store
        .continuous_effects
        .remove_effect(protection_id);
    check(&mut game, None, 4);
    branch
        .effect_store
        .continuous_effects
        .remove_effect(pump_id);
    check(&mut branch, Some(b), 2);
    let mut grouped = grant(b);
    grouped.group = Some(ContinuousEffectGroupId(42));
    assert!(!crate::continuous::independent_layers(&[pump, grouped]));
}

#[test]
fn direct_refresh_reuses_checked_characteristics_only_in_publication_order() {
    use crate::continuous::{ContinuousEffect, EffectTarget, Modification};
    let mut game = GameState::new(vec!["Alice".into()], 20);
    let player = PlayerId::from_index(0);
    let bear = CardDefinitionBuilder::new(CardId::new(), "Range Bear")
        .card_types(vec![CardType::Creature])
        .power_toughness(crate::card::PowerToughness::fixed(2, 2))
        .build();
    let first = game.create_object_from_definition(&bear, player, Zone::Battlefield);
    game.effect_store
        .continuous_effects
        .add_effect(ContinuousEffect::pump(
            first,
            player,
            first,
            3,
            2,
            crate::effect::Until::EndOfTurn,
        ));
    game.update_static_ability_effects().unwrap();
    let revision = game.effect_store.continuous_effects.revision();
    let cached = game
        .clean_characteristics_hit(first, revision)
        .unwrap()
        .unwrap();
    assert_eq!(cached.power, Some(5));
    let mut sibling = game.clone();
    sibling
        .effect_store
        .continuous_effects
        .add_effect(ContinuousEffect::new(
            first,
            player,
            EffectTarget::Specific(first),
            Modification::SetPower {
                value: crate::effect::Value::Fixed(4),
                sublayer: crate::continuous::PtSublayer::Setting,
            },
        ));
    assert!(!sibling.registered_effect_order_matches(
        &sibling.effect_store.continuous_effects.effects_sorted(),
    ));
    sibling.update_static_ability_effects().unwrap();
    let revision = sibling.effect_store.continuous_effects.revision();
    assert!(sibling.clean_characteristics_hit(first, revision).is_none());
    assert_eq!(
        sibling.calculated_characteristics_arc(first).unwrap().power,
        Some(7)
    );
    assert_eq!(
        game.calculated_characteristics_arc(first).unwrap().power,
        Some(5)
    );
}

#[test]
fn effect_free_reads_share_unchanged_objects_but_respect_new_layers() {
    use crate::continuous::{ContinuousEffect, EffectTarget, Modification};

    let mut game = GameState::new(vec!["Alice".into()], 20);
    let player = PlayerId::from_index(0);
    let bear = CardDefinitionBuilder::new(CardId::new(), "Cache Bear")
        .card_types(vec![CardType::Creature])
        .power_toughness(crate::card::PowerToughness::fixed(2, 2))
        .build();
    let first = game.create_object_from_definition(&bear, player, Zone::Battlefield);
    let before = game.calculated_characteristics_arc(first).unwrap();
    let mut fork = game.clone();
    let second = fork.create_object_from_definition(&bear, player, Zone::Battlefield);
    let after = fork.calculated_characteristics_arc(first).unwrap();
    assert_eq!(after.power, Some(2));
    if std::env::var_os("IRONSMITH_EFFECT_FREE_SHADOW").is_none() {
        assert!(Arc::ptr_eq(&before, &after));
    }
    let mut targeted = fork.clone();
    targeted.effect_store.continuous_effects.add_effect(ContinuousEffect::pump(
        first, player, second, 2, 1, crate::effect::Until::EndOfTurn,
    ));
    let untouched = targeted.calculated_characteristics_arc(first).unwrap();
    assert!(Arc::ptr_eq(&untouched, &after));
    assert_eq!(targeted.calculated_characteristics_arc(second).unwrap().power, Some(4));
    assert_eq!(fork.calculated_characteristics_arc(second).unwrap().power, Some(2));

    fork.effect_store.continuous_effects.add_effect(ContinuousEffect::new(
        second, player, EffectTarget::AllCreatures,
        Modification::ModifyPowerToughness { power: 1, toughness: 1 },
    ));
    assert_eq!(fork.calculated_characteristics_arc(first).unwrap().power, Some(3));
    assert_eq!(game.calculated_characteristics_arc(first).unwrap().power, Some(2));
}

#[test]
fn trigger_summary_tracks_ability_mutations_on_a_fork() {
    use crate::ability::Ability;
    use crate::effect::Effect;
    use crate::triggers::Trigger;

    let mut game = GameState::new(vec!["Alice".into()], 20);
    let card = crate::card::CardBuilder::new(CardId::new(), "Source").build();
    let id = game.create_object_from_card(&card, PlayerId::from_index(0), Zone::Battlefield);
    let initial = game.board_static_summary();
    assert!(!initial.mana_trigger && !initial.state_trigger);
    let mut fork = game.clone();
    fork.object_mut(id).unwrap().abilities_mut().push(Ability::triggered(
        Trigger::state_based("When this is tapped"),
        vec![Effect::add_mana(vec![crate::mana::ManaSymbol::Green])],
    ));
    let added = fork.board_static_summary();
    assert!(added.mana_trigger && added.state_trigger);
    assert_eq!(game.board_static_summary(), initial);
    fork.object_mut(id).unwrap().abilities_mut().clear();
    assert_eq!(fork.board_static_summary(), initial);
}

#[test]
fn activation_summary_respects_as_though_zone_grants() {
    use crate::ability::Ability;
    use crate::derived_view::DerivedGameView;
    use crate::static_abilities::StaticAbility;

    let mut game = GameState::new(vec!["Alice".into()], 20);
    let alice = PlayerId::from_index(0);
    let card = crate::card::CardBuilder::new(CardId::new(), "Grant source")
        .card_types(vec![CardType::Enchantment]).build();
    let id = game.create_object_from_card(&card, alice, Zone::Battlefield);
    assert!(!DerivedGameView::new(&game).may_activate_off_battlefield());
    let model: crate::static_abilities::CompiledStaticAbility = ironsmith_core::StaticAbility {
        id: None,
        label: "Cycling from the graveyard".into(),
        payload: ironsmith_core::StaticAbilityPayload::ActivateAbilitiesAsThoughZone {
            filter: Default::default(),
            designation: "cycling".into(),
            from: Zone::Graveyard,
            as_though: Zone::Hand,
            display: "Cycling from the graveyard".into(),
        },
    };
    game.object_mut(id).unwrap().abilities_mut().push(
        Ability::static_ability(StaticAbility::from_model(model)),
    );
    assert!(game.board_static_summary().off_board_activation);
    assert!(DerivedGameView::new(&game).may_activate_off_battlefield());
}

#[test]
fn effect_free_reads_track_counters_on_attached_equipment() {
    let mut game = GameState::new(vec!["Alice".into()], 20);
    let player = PlayerId::from_index(0);
    let bear = CardDefinitionBuilder::new(CardId::new(), "Bear")
        .card_types(vec![CardType::Creature])
        .power_toughness(crate::card::PowerToughness::fixed(2, 2))
        .build();
    let gear = CardDefinitionBuilder::new(CardId::new(), "Gear")
        .card_types(vec![CardType::Artifact])
        .subtypes(vec![crate::types::Subtype::Equipment])
        .build();
    let id = game.create_object_from_definition(&bear, player, Zone::Battlefield);
    let equipment = game.create_object_from_definition(&gear, player, Zone::Battlefield);
    assert!(game.attach_object_to_target(equipment, crate::object::AttachmentTarget::Object(id)));
    assert_eq!(game.current_power(id), Some(2));
    game.add_counters(equipment, crate::object::CounterType::Named("hone".into()), 2);
    assert_eq!(game.current_power(id), Some(4));
}

#[test]
fn simple_source_tap_respects_tap_state_and_summoning_sickness() {
    let mut game = GameState::new(vec!["Alice".into()], 20);
    let player = PlayerId::from_index(0);
    let forest = CardDefinitionBuilder::new(CardId::new(), "Forest")
        .card_types(vec![CardType::Land, CardType::Creature])
        .subtypes(vec![crate::types::Subtype::Forest])
        .power_toughness(crate::card::PowerToughness::fixed(1, 1))
        .build();
    let id = game.create_object_from_definition(&forest, player, Zone::Battlefield);
    let output = |game: &GameState| {
        let ability = game.current_ability(id, 0).unwrap();
        crate::decision::simple_battlefield_mana_ability_output(
            game, player, id, 0, &ability, &crate::derived_view::DerivedGameView::new(game),
        )
    };
    game.set_summoning_sick(id);
    assert_eq!(output(&game), None);
    game.remove_summoning_sickness(id);
    assert_eq!(output(&game), Some(vec![crate::mana::ManaSymbol::Green]));
    game.tap(id);
    assert_eq!(output(&game), None);
}

#[test]
fn day_night_summary_preserves_granted_and_printed_keywords_on_forks() {
    use crate::ability::Ability;
    use crate::continuous::{ContinuousEffect, EffectTarget, Modification};
    use crate::static_abilities::StaticAbility;

    let mut game = GameState::new(vec!["Alice".into()], 20);
    let alice = PlayerId::from_index(0);
    let source = CardDefinitionBuilder::new(CardId::new(), "Source")
        .card_types(vec![CardType::Enchantment]).build();
    let id = game.create_object_from_definition(&source, alice, Zone::Battlefield);
    game.refresh_continuous_state().unwrap();
    assert!(!game.board_static_summary().day_night);
    let mut printed = game.clone();
    printed.object_mut(id).unwrap().abilities_mut()
        .push(Ability::static_ability(StaticAbility::daybound()));
    assert!(printed.board_static_summary().day_night);
    printed.refresh_continuous_state().unwrap();
    assert!(printed.is_daytime());

    let mut granted = game.clone();
    granted.effect_store.continuous_effects.add_effect(ContinuousEffect::new(
        id, alice, EffectTarget::Specific(id), Modification::AddAbility(StaticAbility::nightbound()),
    ));
    granted.refresh_continuous_state().unwrap();
    assert!(granted.is_night());
    assert!(!game.board_static_summary().day_night);
    assert!(!game.has_day_night());
}

#[test]
fn replacement_sources_follow_text_changes_and_independent_forks() {
    use crate::ability::Ability;
    use crate::static_abilities::StaticAbility;

    let mut game = GameState::new(vec!["Alice".into()], 20);
    let player = PlayerId::from_index(0);
    let card = crate::card::CardBuilder::new(CardId::new(), "Member").build();
    let a = game.create_object_from_card(&card, player, Zone::Battlefield);
    let b = game.create_object_from_card(&card, player, Zone::Battlefield);
    assert!(game.replacement_source_ids(&[]).is_empty());

    let locked_pt = crate::continuous::ContinuousEffect::from_resolution(
        a, player, vec![b, b], crate::continuous::Modification::ModifyPower(1),
    );
    assert!(game.replacement_source_ids(&[locked_pt]).is_empty());
    let locked_repl = crate::continuous::ContinuousEffect::from_resolution(
        a,
        player,
        vec![b, b],
        crate::continuous::Modification::AddAbility(StaticAbility::enters_tapped_ability()),
    );
    assert_eq!(*game.replacement_source_ids(&[locked_repl]), [b]);
    assert!(game.replacement_source_ids(&[]).is_empty());
    let mut fork = game.clone();
    for id in [b, a] {
        fork.object_mut(id)
            .unwrap()
            .abilities_mut()
            .push(Ability::static_ability(
                StaticAbility::enters_tapped_ability(),
            ));
    }
    assert_eq!(*fork.replacement_source_ids(&[]), [a, b]);
    fork.update_replacement_effects().unwrap();
    assert_eq!(
        fork.effect_store
            .replacement_effects
            .static_ability_effects()
            .count(),
        2
    );
    fork.object_mut(a).unwrap().abilities_mut().clear();
    fork.remove_object(b);
    fork.update_replacement_effects().unwrap();
    assert!(fork.replacement_source_ids(&[]).is_empty());
    assert_eq!(
        fork.effect_store
            .replacement_effects
            .static_ability_effects()
            .count(),
        0
    );
    assert!(game.replacement_source_ids(&[]).is_empty());
    assert_eq!(*game.non_inert_object_ids(&[]), [a, b]);
}

#[test]
fn non_inert_sources_follow_forks_hidden_cards_and_effect_targets() {
    use crate::continuous::{ContinuousEffect, EffectTarget, Modification};

    let mut game = GameState::new(vec!["Alice".into()], 20);
    let player = PlayerId::from_index(0);
    let card = crate::card::CardBuilder::new(CardId::new(), "Member").build();
    let hidden = game.create_object_from_card(&card, player, Zone::Hand);
    let visible = game.create_object_from_card(&card, player, Zone::Battlefield);
    let last = game.create_object_from_card(&card, player, Zone::Graveyard);
    assert_eq!(game.non_inert_object_ids(&[]).as_slice(), &[visible]);

    let mut fork = game.clone();
    fork.object_mut(last).unwrap().counters.insert(crate::CounterType::PlusOnePlusOne, 1);
    fork.object_mut(hidden).unwrap().counters.insert(crate::CounterType::PlusOnePlusOne, 1);
    assert_eq!(fork.non_inert_object_ids(&[]).as_slice(), &[hidden, visible, last]);
    fork.remove_object(visible);
    assert_eq!(fork.non_inert_object_ids(&[]).as_slice(), &[hidden, last]);

    let anthem = ContinuousEffect::new(
        visible, player, EffectTarget::AllCreatures,
        Modification::ModifyPowerToughness { power: 1, toughness: 1 },
    );
    let ids = game.non_inert_object_ids(&[]);
    assert!(std::sync::Arc::ptr_eq(&ids, &game.non_inert_object_ids(&[anthem.clone()])));
    let mut locked = ContinuousEffect::from_resolution(
        visible, player, vec![last], Modification::ModifyPowerToughness { power: 1, toughness: 1 },
    );
    locked.applies_to = EffectTarget::Specific(last);
    assert_eq!(game.non_inert_object_ids(&[anthem, locked]).as_slice(), &[visible, last]);
    assert_eq!(game.non_inert_object_ids(&[]).as_slice(), &[visible]);
    let effect = ContinuousEffect::new(
        visible, player, EffectTarget::Specific(hidden),
        Modification::ModifyPowerToughness { power: 1, toughness: 1 },
    );
    assert_eq!(game.non_inert_object_ids(&[effect]).as_slice(), &[hidden, visible]);
    assert_eq!(game.non_inert_object_ids(&[]).as_slice(), &[visible]);
}

#[test]
fn empty_trigger_pass_requires_a_settled_control_baseline() {
    let mut game = GameState::new(vec!["Alice".into(), "Bob".into()], 20);
    game.refresh_continuous_state().unwrap();
    assert!(game.trigger_stack_pass_is_empty());
    let mut fork = game.clone();
    let card = crate::card::CardBuilder::new(CardId::new(), "Member").build();
    fork.create_object_from_card(&card, PlayerId::from_index(0), Zone::Battlefield);
    assert!(!fork.trigger_stack_pass_is_empty());
    assert!(game.trigger_stack_pass_is_empty());
    fork.refresh_continuous_state().unwrap();
    fork.effect_store.trigger_matching_holds += 1;
    assert!(!fork.trigger_stack_pass_is_empty());
}

#[test]
fn effect_registry_writes_stay_in_their_own_game() {
    let mut game = GameState::new(vec!["Alice".into()], 20);
    let player = PlayerId::from_index(0);
    game.effect_store.library_top_revisions.insert(player, 2);
    let mut fork = game.clone();
    assert!(std::ptr::eq(&*game.effect_store, &*fork.effect_store));

    fork.effect_store.library_top_revisions.insert(player, 3);
    game.effect_store.attack_player_requirements.push((ObjectId::from_raw(1), player, 2));
    assert_eq!(game.effect_store.library_top_revisions[&player], 2);
    assert_eq!(fork.effect_store.library_top_revisions[&player], 3);
    assert!(fork.effect_store.attack_player_requirements.is_empty());
}

#[test]
fn publishing_history_shares_schedule_and_isolates_counters() {
    use crate::events::EventKind;
    let game = GameState::new(vec!["Alice".into(), "Bob".into()], 20);
    let mut fork = game.clone();
    let key = TurnCounterKey::EventKind(EventKind::SpellCast);
    let counts = &mut fork.turn_store.turn_history.turn_counters;
    counts.increment_event_kind(EventKind::SpellCast);
    counts.increment(key.clone());
    counts.increment_event_kind(EventKind::Damage);
    counts.increment_named("test");
    assert_eq!(counts.get(&key), 2);
    assert_eq!(counts.snapshot().len(), 3);
    assert!(std::ptr::eq(&*game.turn_store.state, &*fork.turn_store.state));
    assert_eq!(game.turn_store.turn_history.turn_counters.get(&key), 0);
    let mut later = fork.clone();
    later.turn_store.turn_history.turn_counters.clear();
    later.turn_store.turn_order.reverse();
    assert!(later.turn_store.turn_history.turn_counters.snapshot().is_empty());
    assert_ne!(later.turn_store.turn_order, fork.turn_store.turn_order);
    assert_eq!(fork.turn_store.turn_history.turn_counters.get(&key), 2);
    assert_eq!(game.turn_store.turn_order, fork.turn_store.turn_order);
}

#[test]
fn empty_restriction_refresh_shares_only_untouched_state() {
    let game = GameState::new(vec!["Alice".into(), "Bob".into()], 20);
    let mut fork = game.clone();
    fork.update_cant_effects();
    assert!(fork.effect_store.cant_effects.is_pristine());
    assert!(std::ptr::eq(&*game.effect_store, &*fork.effect_store));
    assert!(std::ptr::eq(&game.players[0], &fork.players[0]));

    let player = PlayerId::from_index(0);
    fork.players[0].max_hand_size = 10;
    fork.players[0].land_plays_per_turn = 3;
    fork.effect_store.cant_effects.cant_gain_life.insert(player);
    assert!(game.effect_store.cant_effects.cant_gain_life.is_empty());
    fork.update_cant_effects();
    assert!(fork.effect_store.cant_effects.cant_gain_life.is_empty());
    assert_eq!(fork.players[0].max_hand_size, 7);
    assert_eq!(fork.players[0].land_plays_per_turn, 1);
}
