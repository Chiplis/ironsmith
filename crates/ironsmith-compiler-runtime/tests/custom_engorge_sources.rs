//! Actual Abhorrent Exhumer entry mill/exile receipt and historical type gate.
use ironsmith::{CardDefinition,GameState,ObjectId,PlayerId,Zone};use ironsmith::decision::SelectFirstDecisionMaker;
const A:PlayerId=PlayerId(0);
fn definitions()->[CardDefinition;2]{
 let fixture:serde_json::Value=serde_json::from_str(include_str!("../../../fixtures/custom_mechanics/msem-engorge-source-complete.json")).unwrap();let text=fixture["mechanics"][0]["representative_cards"][0]["executable_text"].as_str().unwrap();
 let compiled=ironsmith_compiler::word_claims::with_enforcement_options(true,true,||ironsmith_compiler::CompilerFacade::new().compile_definition(ironsmith_compiler::CardDefinitionBuilder::new(ironsmith_compiler::ids::CardId::new(),"Abhorrent Exhumer").with_custom_keyword("Engorge"),text.to_string(),ironsmith_compiler::CompilePolicy{allow_unsupported:false})).unwrap();
 let direct=ironsmith_compiler_runtime::into_runtime_definition(compiled.definition.clone()).unwrap();
 let wire=ironsmith_compiled_artifact::wire_definition_from_serializable(&compiled.definition).unwrap();
 let artifact=ironsmith_compiled_artifact::CompiledCardArtifact::new(ironsmith_compiled_artifact::ArtifactCardIdentity{local_id:ironsmith_compiled_artifact::ArtifactCardId(compiled.definition.card.id.0),name:compiled.definition.card.name.clone(),face_name:None,other_face:None,linked_face_layout:None},ironsmith_compiled_artifact::CompiledCardPayload{definition:wire,canonical_text:ironsmith_text::compiled_text_lines(&direct).join("\n"),ability_labels:ironsmith_text::ability_surface_texts(&direct)},"engorge-entry-source",text.as_bytes());
 let restored=ironsmith_compiled_artifact::CompiledCardArtifact::from_json(&artifact.to_json().unwrap()).unwrap();assert_eq!(artifact,restored);
 [direct,ironsmith_runtime_catalog::artifact_materializer::materialize_artifact(&restored).unwrap()]
}
fn card(name:&str,creature:bool)->CardDefinition{ironsmith_compiler_runtime::compile_to_runtime_definition(name,if creature{"Mana cost: {1}\nType: Creature\nPower/Toughness: 1/1"}else{"Mana cost: {1}\nType: Artifact"},false).unwrap()}
fn enter(game:&mut GameState,source:ObjectId)->ObjectId{let stable=game.object(source).unwrap().stable_id;let effect=ironsmith::Effect::new(ironsmith::effects::MoveToZoneEffect::new(ironsmith::ChooseSpec::SpecificObject(source),Zone::Battlefield,false));let result=ironsmith::effects::execute_effect(game,&effect,&mut ironsmith::effects::EffectContext::new_default(source,A)).unwrap();for event in result.events{game.queue_trigger_event(Default::default(),event);}game.find_object_by_stable_id(stable).unwrap()}
fn queue(game:&mut GameState)->ironsmith::triggers::TriggerQueue{let mut queue=ironsmith::triggers::TriggerQueue::new();ironsmith::game_loop::drain_pending_trigger_events_with_dm(game,&mut queue,&mut SelectFirstDecisionMaker).unwrap();queue}
