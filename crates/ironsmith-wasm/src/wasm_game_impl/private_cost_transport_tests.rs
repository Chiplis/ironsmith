fn private_transport_copy_owner_payment(owner:&WasmGame,peer:&mut WasmGame) {
    fn fingerprint(replay:&PendingReplayAction)->(u64,u64){match &replay.nested_answers[0]{
        ReplayDecisionAnswer::ManaPayment(ironsmith::mana_payment::ManaPaymentResponse::Confirm{plan_id,request_hash})=>(*plan_id,*request_hash),_=>panic!("recorded native confirmation")}}
    let owner=owner.pending_replay_action.as_ref().unwrap();
    let peer=peer.pending_replay_action.as_mut().unwrap();
    assert_eq!(fingerprint(owner),fingerprint(peer),"owner and placeholder peer must propose the same authenticated payment question");
    // The network carries the OWNER'S signed response, never a separately
    // generated peer answer that could conceal prompt divergence.
    peer.nested_answers=owner.nested_answers.clone();
}
fn private_transport_payment_answer(wasm:&WasmGame,reservation:&PrivateCostReservation)->ReplayDecisionAnswer {
    let mut dm=WasmReplayDecisionMaker::new(&[]);
    assert!(matches!(stage_private_action(&wasm.game,reservation,&mut dm).unwrap(),PrivateActionStage::AwaitingDecision));
    let Some(DecisionContext::ManaPayment(payment))=dm.pending_context else{panic!("native full price must ask the recorded mana question")};
    ReplayDecisionAnswer::ManaPayment(ironsmith::mana_payment::ManaPaymentResponse::Confirm{plan_id:payment.plan.id,request_hash:payment.plan.request_hash})
}
fn private_transport_definitions()->Vec<CardDefinition> {
    let fixture:serde_json::Value=serde_json::from_str(include_str!("../../../../fixtures/custom_mechanics/msem-premonition-full-source.json")).unwrap();
    let card=&fixture["mechanics"][0]["representative_cards"][0];
    assert_eq!(card["source_card_key"],"Cultish Sorcerer_MSY");
    let text=card["executable_text"].as_str().unwrap();
    let (direct,loss)=ironsmith_compiler::parse_loss::capture(||ironsmith_registry_test::compile_to_runtime_definition("Cultish Sorcerer",text,false));
    assert!(!loss.is_lossy(),"{}",loss.reasons_text());let direct=direct.unwrap();
    let (artifact,loss)=ironsmith_compiler::parse_loss::capture(||ironsmith_compiler_runtime_build::compile_to_artifact("Cultish Sorcerer",text,false));
    assert!(!loss.is_lossy(),"{}",loss.reasons_text());let (artifact,_)=artifact.unwrap();
    let artifact=ironsmith_compiled_artifact::CompiledCardArtifact::from_json(&artifact.to_json().unwrap()).unwrap();
    artifact.validate().unwrap();
    vec![direct,ironsmith_runtime_catalog::artifact_materializer::materialize_artifact(&artifact).unwrap()]
}
fn private_transport_source(wasm:&mut WasmGame,definition:&CardDefinition)->(ObjectId,usize) {
    let source=wasm.game.create_object_from_definition(definition,PlayerId(0),Zone::Hand);
    payment_disclosure_track_hand(wasm,source,21);
    let index=definition.abilities.iter().position(|ability|matches!(&ability.kind,ironsmith::ability::AbilityKind::Static(rule)
        if matches!(rule.compiled_model().map(|model|&model.payload),Some(ironsmith_core::StaticAbilityPayload::IntrinsicImmediateAction{..})))).unwrap();
    (source,index)
}
fn private_transport_orchestrate_definitions(name:&str)->Vec<CardDefinition>{
    let fixture:serde_json::Value=serde_json::from_str(include_str!("../../../../fixtures/custom_mechanics/msem-orchestrate-full-19.json")).unwrap();
    let row=fixture["mechanics"][0]["representative_cards"].as_array().unwrap().iter().find(|row|row["name"]==name).unwrap();
    let text=row["executable_text"].as_str().unwrap();
    let (direct,loss)=ironsmith_compiler::parse_loss::capture(||ironsmith_compiler_runtime_build::compile_to_runtime_definition(name,text,false));assert!(!loss.is_lossy(),"{}",loss.reasons_text());
    let (artifact,loss)=ironsmith_compiler::parse_loss::capture(||ironsmith_compiler_runtime_build::compile_to_artifact(name,text,false));assert!(!loss.is_lossy(),"{}",loss.reasons_text());let (artifact,_)=artifact.unwrap();
    let restored=ironsmith_compiled_artifact::CompiledCardArtifact::from_json(&artifact.to_json().unwrap()).unwrap();restored.validate().unwrap();
    vec![direct.unwrap(),ironsmith_runtime_catalog::artifact_materializer::materialize_artifact(&restored).unwrap()]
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
