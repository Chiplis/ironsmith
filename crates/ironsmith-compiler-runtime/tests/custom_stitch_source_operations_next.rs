//! Exact full sources plus atomic resolving prices and exact token-owned collections.
use ironsmith::{CardDefinition, CardType, GameState, PlayerId, Zone};
use ironsmith::effects::EffectContext;
const A: PlayerId = PlayerId(0);
fn raw(name: &str, types: Vec<CardType>) -> CardDefinition {
    ironsmith::cards::builders::CardDefinitionBuilder::new(ironsmith::CardId::new(),name).card_types(types).build()
}
#[test]
fn original_arrival_binding_excludes_independent_added_exile_and_reexiled_ids() {
    use ironsmith::effect::{EffectId, EffectOutcome, ExecutionFact};
    use ironsmith::effects::EffectExecutor;
    use ironsmith::snapshot::ObjectSnapshot;
    let mut game=GameState::new(vec!["A".into(),"B".into()],20);
    let source=game.create_object_from_definition(&raw("Source",vec![CardType::Artifact]),A,Zone::Battlefield);
    let original=game.create_object_from_definition(&raw("Original",vec![CardType::Creature]),A,Zone::Exile);
    let added=game.create_object_from_definition(&raw("Addition",vec![CardType::Instant]),A,Zone::Exile);
    let capture=ironsmith_core::effect::RememberOriginalMovementArrivalsEffect {from:EffectId(77),zone:Zone::Exile,tag:"remembered".into()};
    let mut ctx=EffectContext::new_default(source,A);
    let receipt=EffectOutcome::count(1).with_execution_fact(ExecutionFact::OriginalZoneMoveCards(vec![ObjectSnapshot::from_object(game.object(original).unwrap(),&game)]));
    let addition=EffectOutcome::count(1).with_execution_fact(ExecutionFact::OriginalZoneMoveCards(vec![ObjectSnapshot::from_object(game.object(added).unwrap(),&game)]));
    ctx.store_outcome(EffectId(77),EffectOutcome::aggregate_replacement_outcomes(receipt,[addition]));
    capture.execute(&mut game,&mut ctx).unwrap();
    assert_eq!(ctx.get_tagged_all("remembered").unwrap().iter().map(|snapshot|snapshot.object_id).collect::<Vec<_>>(),vec![original]);
    let moved=game.move_object_by_effect(original,Zone::Graveyard).unwrap();game.move_object_by_effect(moved,Zone::Exile).unwrap();
    let record=ironsmith_core::RecordSourceCollectionEffect {target:ironsmith::target::ChooseSpec::Tagged("remembered".into()),source_tag:None,name:"exact remembered".into(),source_zone:None,member_zone:Zone::Exile};
    record.execute(&mut game,&mut ctx).unwrap();
    assert!(game.source_collection_objects(source,"exact remembered").is_empty(),"relation bookkeeping cannot follow an old tag into a later exile incarnation");
    capture.execute(&mut game,&mut ctx).unwrap();assert!(ctx.get_tagged_all("remembered").unwrap().is_empty());
}
