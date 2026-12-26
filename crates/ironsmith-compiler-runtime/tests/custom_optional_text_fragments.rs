//! Complete source and layer3 behavior; parent runs after subset compiler integration.
use ironsmith::{GameState,PlayerId,Zone};
use ironsmith::continuous::{ContinuousEffect,Modification};
use ironsmith::effect::Until;
use ironsmith_compiled_artifact::CompiledCardArtifact;
fn compile(text:&str)->ironsmith::cards::CardDefinition {
 ironsmith_compiler_runtime::compile_to_artifact("Optional document",text,false).unwrap().1
}
fn activation(game:&GameState,id:ironsmith::ObjectId)->ironsmith::resolution::ResolutionProgram {
 game.calculated_characteristics(id).unwrap().abilities.iter().find_map(|ability| match &ability.kind {
  ironsmith::ability::AbilityKind::Activated(ability)=>Some(ability.effects.clone()),_=>None
 }).unwrap()
}
#[test]
fn movement_artifact_retains_nonempty_typed_arrival_modifications_and_exact_lifetime() {
 use ironsmith_compiled_artifact::{ArtifactCardId,ArtifactCardIdentity,CompiledCardPayload,wire_definition_from_serializable};
 use ironsmith::target::ChooseSpec;
 let mut model=ironsmith_compiler::CardDefinitionBuilder::new(ironsmith::CardId::new(),"Arrival instructions")
  .card_types(vec![ironsmith_core::CardType::Sorcery]).build();
 let mut movement=ironsmith_compiler::effects::MoveToZoneEffect::new(ChooseSpec::Tagged("arrival".into()),Zone::Battlefield,false).under_you_control();
 movement.entry_modifications=vec![ironsmith_compiler::continuous::Modification::SetName("Arrived form".into()),ironsmith_compiler::continuous::Modification::AddSubtypes(vec![ironsmith_core::Subtype::Wizard])];
 model.spell_effect=Some(vec![ironsmith_compiler::effect::Effect::new(movement)].into());
 model.spell_effect.as_mut().unwrap().object_reference_imports.push("arrival".into());
 let direct=ironsmith_compiler_runtime::into_runtime_definition(model.clone()).unwrap();
 let artifact=CompiledCardArtifact::new(ArtifactCardIdentity{local_id:ArtifactCardId(model.card.id.0),name:model.card.name.clone(),face_name:None,other_face:None,linked_face_layout:None},CompiledCardPayload{
  definition:wire_definition_from_serializable(&model).unwrap(),canonical_text:String::new(),ability_labels:Vec::new(),
 },"typed-arrival-control",b"typed-arrival-control");
 let decoded=CompiledCardArtifact::from_json(&artifact.to_json().unwrap()).unwrap();
 let restored=ironsmith_runtime_catalog::artifact_materializer::materialize_artifact(&decoded).unwrap();
 for definition in [direct,restored] {
  let movement=definition.spell_effect.as_ref().unwrap()[0].downcast_ref::<ironsmith::effects::MoveToZoneEffect>().unwrap();
  assert_eq!(movement.entry_modifications.len(),2,"the typed codec must preserve arrival modifications rather than erase them to unit payloads");
  let a=PlayerId(0);let b=PlayerId(1);let mut game=GameState::new(vec!["A".into(),"B".into()],20);
  let source=game.create_object_from_definition(&definition,a,Zone::Stack);
  let victim=compile("Type: Creature — Human\nPower/Toughness: 2/2");
  let target=game.create_object_from_definition(&victim,b,Zone::Graveyard);let stable=game.object(target).unwrap().stable_id;
  let mut context=ironsmith::effects::EffectContext::new_default(source,a);
  context.tagged_objects.insert("arrival".into(),vec![ironsmith::snapshot::ObjectSnapshot::from_object(game.object(target).unwrap(),&game)]);
  ironsmith::effects::execute_effect(&mut game,&definition.spell_effect.as_ref().unwrap()[0],&mut context).unwrap();
  let arrived=game.find_object_by_stable_id(stable).unwrap();
  assert_eq!(game.current_controller(arrived),Some(a));
  let chars=game.current_characteristics(arrived).unwrap();assert_eq!(chars.name.as_ref(),"Arrived form");
  assert!(chars.subtypes.contains(&ironsmith_core::Subtype::Human));assert!(chars.subtypes.contains(&ironsmith_core::Subtype::Wizard));
  assert_eq!(game.calculated_copiable_values(arrived).unwrap().name.as_str(),"Optional document","arrival changes do not overwrite copiable definition metadata");
  game.move_object_by_effect(arrived,Zone::Hand).unwrap();let returned=game.find_object_by_stable_id(stable).unwrap();
  assert_eq!(game.current_characteristics(returned).unwrap().name.as_ref(),"Optional document");
  assert!(!game.current_characteristics(returned).unwrap().subtypes.contains(&ironsmith_core::Subtype::Wizard),"a new incarnation cannot inherit the old arrival modification");
 }
}
