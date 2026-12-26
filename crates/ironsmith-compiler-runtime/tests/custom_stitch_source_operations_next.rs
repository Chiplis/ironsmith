//! Exact full sources plus atomic resolving prices and exact token-owned collections.
use ironsmith::{CardDefinition, CardType, Effect, GameState, ObjectId, PlayerId, Zone};
use ironsmith::decision::{DecisionMaker, SelectFirstDecisionMaker};
use ironsmith::decisions::context::BooleanContext;
use ironsmith::effects::{EffectContext, execute_effect};
#[path = "custom_final_next_wave_support.rs"] mod source_support;
const A: PlayerId = PlayerId(0);
#[derive(Default)] struct Decisions { accept: bool }
impl DecisionMaker for Decisions { fn decide_boolean(&mut self, _: &GameState, _: &BooleanContext) -> bool { self.accept } }
fn definitions(name: &str, text: &str) -> [CardDefinition; 2] {
    source_support::definitions(&serde_json::json!({"name":name,"executable_text":text})).unwrap_or_else(|error|panic!("{name}: {error}"))
}
fn raw(name: &str, types: Vec<CardType>) -> CardDefinition {
    ironsmith::cards::builders::CardDefinitionBuilder::new(ironsmith::CardId::new(),name).card_types(types).build()
}
fn canonical(size: i32) -> String {
    format!("Type: Sorcery\nPerform the assemble action with tokens created this way if any are created: [You may pay the cost \"Exile a creature card from your graveyard; Exile an instant or sorcery card from your graveyard\". If you do, do the following: [Remember the original cards exiled this way. Create a {size}/{size} blue Zombie creature token. Record the remembered cards in the assembled collection of the created tokens while those members remain in exile.]].")
}
fn resolve(game: &mut GameState, definition: &CardDefinition, accept: bool) {
    let source=game.create_object_from_definition(definition,A,Zone::Stack);
    let mut dm=Decisions {accept};let mut ctx=EffectContext::new_default(source,A).with_decision_maker(&mut dm);
    for effect in definition.spell_effect.as_ref().unwrap().flattened_default_effects() {execute_effect(game,effect,&mut ctx).unwrap();}
}
fn tokens(game:&GameState)->Vec<ObjectId> {game.battlefield.iter().copied().filter(|id|game.object(*id).is_some_and(|object|matches!(object.kind,ironsmith::object::ObjectKind::Token))).collect()}
fn source_routes(name:&str)->[CardDefinition;2] {
    let fixture:serde_json::Value=serde_json::from_str(include_str!("../../../fixtures/custom_mechanics/revolution-stitch-fullsource.json")).unwrap();
    let card=fixture["mechanics"].as_array().unwrap().iter().flat_map(|row|row["representative_cards"].as_array().unwrap()).find(|card|card["name"]==name).unwrap();
    source_support::definitions(card).unwrap_or_else(|error|panic!("{name}: {error}"))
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
