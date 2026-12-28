fn private_transport_payment_answer(wasm:&WasmGame,reservation:&PrivateCostReservation)->ReplayDecisionAnswer {
    let mut dm=WasmReplayDecisionMaker::new(&[]);
    assert!(matches!(stage_private_action(&wasm.game,reservation,&mut dm).unwrap(),PrivateActionStage::AwaitingDecision));
    let Some(DecisionContext::ManaPayment(payment))=dm.pending_context else{panic!("native full price must ask the recorded mana question")};
    ReplayDecisionAnswer::ManaPayment(ironsmith::mana_payment::ManaPaymentResponse::Confirm{plan_id:payment.plan.id,request_hash:payment.plan.request_hash})
}
fn private_transport_source(wasm:&mut WasmGame,definition:&CardDefinition)->(ObjectId,usize) {
    let source=wasm.game.create_object_from_definition(definition,PlayerId(0),Zone::Hand);
    payment_disclosure_track_hand(wasm,source,21);
    let index=definition.abilities.iter().position(|ability|matches!(&ability.kind,ironsmith::ability::AbilityKind::Static(rule)
        if matches!(rule.compiled_model().map(|model|&model.payload),Some(ironsmith_core::StaticAbilityPayload::IntrinsicImmediateAction{..})))).unwrap();
    (source,index)
}
#[test]
fn authenticated_private_action_body_pause_keeps_exact_pending_world_without_publishing_price_twice(){
    let _ids=crate::test_id_counter_guard();
    // Exercise the authenticated transport independently of custom syntax.
    use ironsmith::effect::Effect;
    use ironsmith::target::{ChooseSpec, PlayerFilter};
    let rule = ironsmith::static_abilities::StaticAbility::from_model(ironsmith_core::StaticAbility {
        id: Some(ironsmith_core::StaticAbilityId::IntrinsicImmediateAction),
        label: "Private action body pause".into(),
        payload: ironsmith_core::StaticAbilityPayload::IntrinsicImmediateAction {
            cost: ironsmith::cost::TotalCost::mana(ironsmith::mana::ManaCost::from_pips(vec![vec![ManaSymbol::Generic(1)]])),
            timing: ironsmith_core::static_ability_model::ImmediateActionTiming::Sorcery,
            source_zone: Zone::Hand, player: PlayerFilter::You, condition: None,
            shared_turn_group: None, once: false,
            effects: vec![
                Effect::move_to_zone(ChooseSpec::Source, Zone::Exile, false),
                Effect::may(vec![Effect::gain_life(1)]),
            ],
        },
    });
    let mut definition = ironsmith::cards::CardDefinition::new(ironsmith::CardBuilder::new(ironsmith::ids::CardId::new(), "Private action body pause")
        .card_types(vec![ironsmith::types::CardType::Sorcery]).build());
    definition.abilities.push(ironsmith::ability::Ability::static_ability(rule).in_zones(vec![Zone::Hand]));
    let (mut wasm,_)=manual_payment_fixture();
    let (source,index)=private_transport_source(&mut wasm,&definition);
    wasm.game.player_mut(PlayerId(0)).unwrap().mana_pool.add(ManaSymbol::Colorless,1);
    let occurrence=PrivateActionOccurrence::Intrinsic{ability_index:index};
    let cost=private_action_cost(&wasm.game,PlayerId(0),source,&occurrence).unwrap();
    let reservation=reserve_private_action_with_incarnation(&wasm.game,PlayerId(0),source,Some(0),occurrence,cost).unwrap();
    let payment=private_transport_payment_answer(&wasm,&reservation);
    wasm.pending_replay_action=Some(PendingReplayAction{checkpoint:wasm.capture_replay_checkpoint(),root:ReplayRoot::PrivateHandSpecialAction(reservation),nested_answers:vec![payment]});
    let info=wasm.game.hidden_card_info(source).unwrap().clone();
    wasm.record_verified_public_hidden_opening_input(VerifiedPublicPrivateActionOpening{object_id:source.0,owner:0,slot:info.slot,commitment:info.commitment}).unwrap();
    let replay=wasm.pending_replay_action.as_ref().unwrap().clone();
    let stable=replay.checkpoint.game.object(source).unwrap().stable_id;
    assert!(matches!(wasm.execute_with_replay(&replay.checkpoint,&replay.root,&replay.nested_answers).unwrap(),ReplayOutcome::NeedsDecision(DecisionContext::Boolean(_))));
    assert_eq!(wasm.game.object(source).unwrap().zone,Zone::Hand,"incomplete body never publishes isolated price/program");
    assert_eq!(wasm.game.player(PlayerId(0)).unwrap().mana_pool.total(),1);
    let exact=wasm.pending_decision_game.as_deref().expect("authenticated body keeps exact candidate world");
    assert_eq!(exact.object(exact.find_object_by_stable_id(stable).unwrap()).unwrap().zone,Zone::Exile);
    let mut answers=replay.nested_answers;answers.push(ReplayDecisionAnswer::Boolean(true));
    wasm.execute_with_replay(&replay.checkpoint,&replay.root,&answers).unwrap();
    assert_eq!(wasm.game.player(PlayerId(0)).unwrap().mana_pool.total(),0);
    assert_eq!(wasm.game.player(PlayerId(0)).unwrap().life,21);
    assert_eq!(wasm.game.object(wasm.game.find_object_by_stable_id(stable).unwrap()).unwrap().zone,Zone::Exile);
}

/// Drawing a card opens it by position first and by its committed face when
/// it is played. A checkpoint that missed the first opening still held the
/// drawn card under its ciphertext and rejected the second as changed.
#[test]
fn a_drawn_cards_position_opening_reaches_every_action_checkpoint(){
    let _ids=crate::test_id_counter_guard();
    let mut wasm=WasmGame::new();
    wasm.initialize_empty_match(vec!["Alice".into(),"Bob".into()],20,1);
    let position="ziffle:draw-deck:7";
    let drawn=wasm.game.create_hidden_card_placeholder(PlayerId(0),Zone::Hand,7,position.into());
    wasm.pending_action_checkpoint=Some(wasm.capture_replay_checkpoint());
    wasm.priority_epoch_checkpoint=Some(wasm.capture_replay_checkpoint());
    let input:RevealHiddenPositionInput=serde_json::from_value(serde_json::json!({
        "owner":0,"objectId":drawn.0,"position":7,"originalSlot":40,"cardName":"Swamp",
        "positionCommitment":position,"commitment":"private-slot-40",
    })).unwrap();
    wasm.ensure_card_definitions_loaded(["Swamp"]);
    let reveal=wasm.validate_hidden_position_reveal(&input).unwrap();
    wasm.apply_validated_hidden_position_reveal(&reveal).unwrap();
    let info=wasm.game.hidden_card_info(drawn).unwrap().clone();
    wasm.record_verified_public_hidden_opening_input(VerifiedPublicPrivateActionOpening{
        object_id:drawn.0,owner:0,slot:info.slot,commitment:info.commitment,
    }).unwrap();
    for checkpoint in [&wasm.pending_action_checkpoint,&wasm.priority_epoch_checkpoint] {
        let game=&checkpoint.as_ref().unwrap().game;
        assert_eq!(game.object(drawn).unwrap().name,"Swamp");
        assert!(!game.is_hidden_card_placeholder(drawn));
    }
}
