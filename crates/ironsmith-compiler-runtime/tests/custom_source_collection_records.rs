//! Explicit relationship primitive composed with existing static collection filters.
use ironsmith::{CardDefinition,GameState,PlayerId,Zone};
use ironsmith::effects::{EffectContext,ResolvedTarget,execute_effect};
const A:PlayerId=PlayerId(0);const B:PlayerId=PlayerId(1);
fn definitions(text:&str)->[CardDefinition;2]{
    let (result,loss)=ironsmith_compiler::parse_loss::capture(||ironsmith_compiler::word_claims::with_enforcement_options(true,true,||ironsmith_compiler_runtime::compile_to_artifact("Source collection witness",text,false)));
    assert!(!loss.is_lossy(),"{}",loss.reasons_text());let (artifact,direct)=result.unwrap();
    let restored=ironsmith_compiled_artifact::CompiledCardArtifact::from_json(&artifact.to_json().unwrap()).unwrap();assert_eq!(artifact,restored);
    [direct,ironsmith_runtime_catalog::artifact_materializer::materialize_artifact(&restored).unwrap()]
}
fn move_to(game:&mut GameState,id:ironsmith::ObjectId,zone:Zone)->ironsmith::ObjectId{
    let stable=game.object(id).unwrap().stable_id;
    execute_effect(game,&ironsmith::Effect::new(ironsmith::effects::MoveToZoneEffect::new(ironsmith::target::ChooseSpec::SpecificObject(id),zone,false)),&mut EffectContext::new_default(id,A)).unwrap();game.find_object_by_stable_id(stable).unwrap()
}
#[test]
fn source_departure_and_reexile_does_not_restore_an_old_relationship(){
    let sources=definitions("Type: Artifact\nAs long as this card is in exile, creatures from the scripted host collection get +2/+1.");let hosts=definitions("Type: Creature\nPower/Toughness: 2/2");
    for index in 0..2{
        let mut game=GameState::new(vec!["A".into(),"B".into()],20);let source=game.create_object_from_definition(&sources[index],A,Zone::Exile);let host=game.create_object_from_definition(&hosts[index],A,Zone::Battlefield);
        let effect=ironsmith::Effect::new(ironsmith_core::RecordSourceCollectionEffect{target:ironsmith::target::ChooseSpec::SpecificObject(host),source_tag:None,name:"scripted host".into(),source_zone:Some(Zone::Exile),member_zone:Zone::Battlefield});execute_effect(&mut game,&effect,&mut EffectContext::new_default(source,A)).unwrap();assert_eq!(game.calculated_characteristics(host).unwrap().power,Some(4));
        let hand=move_to(&mut game,source,Zone::Hand);let exile=move_to(&mut game,hand,Zone::Exile);assert_ne!(source,exile);assert_eq!(game.calculated_characteristics(host).unwrap().power,Some(2));assert!(game.source_collection_objects(source,"scripted host").is_empty());assert!(game.source_collection_objects(exile,"scripted host").is_empty());
    }
}
#[test]
fn missing_or_wrong_zone_exact_owner_cannot_record_member(){
    let body=definitions("Type: Creature\nPower/Toughness: 2/2");
    for definition in body{
        let mut game=GameState::new(vec!["A".into(),"B".into()],20);let source=game.create_object_from_definition(&definition,A,Zone::Hand);let host=game.create_object_from_definition(&definition,A,Zone::Battlefield);
        for source_tag in [None,Some("missing".into())]{let effect=ironsmith::Effect::new(ironsmith_core::RecordSourceCollectionEffect{target:ironsmith::target::ChooseSpec::SpecificObject(host),source_tag,name:"scripted host".into(),source_zone:Some(Zone::Exile),member_zone:Zone::Battlefield});execute_effect(&mut game,&effect,&mut EffectContext::new_default(source,A)).unwrap();}
        assert!(game.source_collection_objects(source,"scripted host").is_empty());
    }
}
#[test]
fn death_consumer_looks_back_at_exact_departed_membership(){
    let sources=definitions("Type: Sorcery\nYou gain 1 life.\nWhen a creature from the scripted host collection dies, if this card is in exile, you gain 2 life.");let hosts=definitions("Type: Creature\nPower/Toughness: 2/2");
    for index in 0..2{
        let mut game=GameState::new(vec!["A".into(),"B".into()],20);let source=game.create_object_from_definition(&sources[index],A,Zone::Exile);let host=game.create_object_from_definition(&hosts[index],A,Zone::Battlefield);
        let effect=ironsmith::Effect::new(ironsmith_core::RecordSourceCollectionEffect{target:ironsmith::target::ChooseSpec::SpecificObject(host),source_tag:None,name:"scripted host".into(),source_zone:Some(Zone::Exile),member_zone:Zone::Battlefield});execute_effect(&mut game,&effect,&mut EffectContext::new_default(source,A)).unwrap();
        move_to(&mut game,host,Zone::Graveyard);assert!(game.source_collection_objects(source,"scripted host").is_empty());
        let mut queue=ironsmith::triggers::TriggerQueue::new();let mut dm=ironsmith::decision::SelectFirstDecisionMaker;
        ironsmith::game_loop::drain_pending_trigger_events_with_dm(&mut game,&mut queue,&mut dm).unwrap();ironsmith::game_loop::put_triggers_on_stack_with_dm(&mut game,&mut queue,&mut dm).unwrap();assert_eq!(game.stack.len(),1,"departing exact host was linked immediately before it died");
        ironsmith::game_loop::resolve_stack_entry_with(&mut game,&mut dm).unwrap().expect_complete();assert_eq!(game.player(A).unwrap().life,22);
    }
}
