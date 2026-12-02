use super::*;

#[test]
fn dissection_practice_real_cast_prompts_all_targets() {
    let oracle = "Target opponent loses 1 life and you gain 1 life.\nUp to one target creature gets +1/+1 until end of turn.\nUp to one target creature gets -1/-1 until end of turn.";
    let definition = crate::CardDefinitionBuilder::new(crate::ids::CardId::new(), "Dissection Practice")
        .card_types(vec![CardType::Instant])
        .mana_cost(crate::mana::ManaCost::from_pips(vec![vec![crate::mana::ManaSymbol::Black]]))
        .parse_text(oracle).unwrap();
    let mut game = crate::game_state::GameState::new(vec!["Alice".into(), "Bob".into()], 20);
    let alice = game.players[0].id;
    game.turn.active_player = alice;
    game.turn.priority_player = Some(alice);
    game.turn.phase = crate::game_state::Phase::FirstMain;
    game.turn.step = None;
    let bear = crate::card::CardBuilder::new(crate::ids::CardId::new(), "Bear")
        .card_types(vec![CardType::Creature]).power_toughness(crate::card::PowerToughness::fixed(2, 2)).build();
    game.create_object_from_card(&bear, game.players[1].id, Zone::Battlefield);
    game.create_object_from_card(&bear, alice, Zone::Battlefield);
    let spell = game.create_object_from_definition(&definition, alice, Zone::Hand);
    game.player_mut(alice).unwrap().mana_pool.add(crate::mana::ManaSymbol::Black, 1);
    let action = crate::decision::compute_legal_actions(&game, alice).unwrap().into_iter()
        .find(|a| matches!(a, crate::decision::LegalAction::CastSpell { spell_id, .. } if *spell_id == spell))
        .expect("castable");
    let mut state = crate::game_loop::PriorityLoopState::new(game.players_in_game());
    let mut queue = crate::triggers::TriggerQueue::new();
    let mut dm = crate::decision::SelectFirstDecisionMaker;
    let mut progress = crate::game_loop::apply_priority_response(
        &mut game, &mut queue, &mut state,
        &crate::game_loop::PriorityResponse::PriorityAction(action),
    ).unwrap();
    let mut target_reqs = None;
    for _ in 0..15 {
        if game.stack.iter().any(|e| !e.is_ability) { break; }
        let crate::decision::GameProgress::NeedsDecisionCtx(choice) = progress else { panic!("stalled: {progress:?}") };
        if let crate::decisions::context::DecisionContext::Targets(t) = &choice {
            target_reqs.get_or_insert_with(|| t.requirements.iter().map(|r| (r.min_targets, r.max_targets, r.legal_targets.len())).collect::<Vec<_>>());
        }
        progress = crate::game_loop::apply_decision_context_with_dm(&mut game, &mut queue, &mut state, &choice, &mut dm).unwrap();
    }
    // Opponent is mandatory; each "up to one target creature" is its own optional slot over both creatures.
    assert_eq!(target_reqs, Some(vec![(1, Some(1), 1), (0, Some(1), 2), (0, Some(1), 2)]));
}
