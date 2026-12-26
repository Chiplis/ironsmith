//! Retained Ada target groups are native atomic recipients, never sibling copies.
#[path="custom_final_next_wave_support.rs"] mod source_routes;
#[path="cf8_p08/play.rs"] mod play;
use ironsmith::{CardDefinition, CardId, GameState, Target, Zone};

fn providers()->[CardDefinition;2] {
    let fixture:serde_json::Value=serde_json::from_str(include_str!("../../../fixtures/custom_mechanics/msem-abilities-tail.json")).unwrap();
    let card=fixture["mechanics"].as_array().unwrap().iter().flat_map(|row|row["representative_cards"].as_array().unwrap()).find(|card|card["source_card_key"]=="Ada, the Free_OPH").unwrap();
    source_routes::definitions(card).unwrap()
}
fn definitions(name:&str,text:&str)->[CardDefinition;2] {
    source_routes::definitions(&serde_json::json!({"name":name,"executable_text":text})).unwrap()
}
fn linked(game:&mut GameState,route:usize,name:&str,back_type:&str,back_rules:&str)->CardDefinition {
    let ids=[CardId::new(),CardId::new()];let mut faces=Vec::new();
    for (i,(face,body)) in [(format!("{name} Front"),"Type: Creature — Human\nPower/Toughness: 2/2".to_string()),(format!("{name} Back"),format!("Type: {back_type}\nPower/Toughness: 3/3\n{back_rules}"))].into_iter().enumerate() {
        let builder=ironsmith_compiler::CardDefinitionBuilder::new(ids[i],&face).other_face(ids[1-i]).other_face_name(if i==0{format!("{name} Back")}else{format!("{name} Front")}).linked_face_layout(ironsmith::card::LinkedFaceLayout::TransformLike).transforming_dfc(true);
        let (compiled,loss)=ironsmith_compiler::parse_loss::capture(||ironsmith_compiler::word_claims::with_enforcement_options(true,true,||ironsmith_compiler::CompilerFacade::new().compile_definition(builder,body.clone(),ironsmith_compiler::CompilePolicy{allow_unsupported:false})));
        assert!(!loss.is_lossy(),"{}",loss.reasons_text());let compiled=compiled.unwrap().definition;
        let direct=ironsmith_compiler_runtime::into_runtime_definition(compiled.clone()).unwrap();
        let wire=ironsmith_compiled_artifact::wire_definition_from_serializable(&compiled).unwrap();
        let artifact=ironsmith_compiled_artifact::CompiledCardArtifact::new(ironsmith_compiled_artifact::ArtifactCardIdentity{local_id:ironsmith_compiled_artifact::ArtifactCardId(ids[i].0),name:face,face_name:None,other_face:Some(ironsmith_compiled_artifact::ArtifactCardId(ids[1-i].0)),linked_face_layout:Some("transform_like".into())},ironsmith_compiled_artifact::CompiledCardPayload{definition:wire,canonical_text:ironsmith_text::compiled_text_lines(&direct).join("\n"),ability_labels:ironsmith_text::ability_surface_texts(&direct)},"ada-specialized-target-test",body.as_bytes());
        let decoded=ironsmith_compiled_artifact::CompiledCardArtifact::from_json(&artifact.to_json().unwrap()).unwrap();assert_eq!(artifact,decoded);
        let face=if route==0{direct}else{ironsmith_runtime_catalog::artifact_materializer::materialize_artifact(&decoded).unwrap()};game.register_linked_face_definition(&face);faces.push(face);
    }
    faces.remove(0)
}
fn settle(game:&mut GameState, dm:&mut play::Script) {
    let mut queue=ironsmith::triggers::TriggerQueue::new();
    for _ in 0..32 {
        ironsmith::game_loop::drain_pending_trigger_events_with_dm(game,&mut queue,dm).unwrap();
        ironsmith::game_loop::put_triggers_on_stack_with_dm(game,&mut queue,dm).unwrap();
        if game.stack.is_empty(){return;}
        ironsmith::game_loop::resolve_stack_entry_with(game,dm).unwrap().expect_complete();
    }
    panic!("unsettled target packet");
}
fn spell(route:usize,body:&str)->CardDefinition { definitions("Independent recipient instruction",&format!("Mana cost: {{0}}\nType: Instant\n{body}"))[route].clone() }
