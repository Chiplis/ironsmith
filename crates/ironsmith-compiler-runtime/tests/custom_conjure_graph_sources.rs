//! Complete source-input gates; execution belongs to the parent integration wave.
#[path = "custom_final_next_wave_support.rs"]
mod custom_final_next_wave_support;
use custom_final_next_wave_support as source;

#[test]
fn generated_self_references_survive_standalone_export_and_fresh_game() {
    use ironsmith::{GameState, PlayerId, Zone};
    use ironsmith::effects::{EffectContext, execute_effect};
    let id=ironsmith_core::CardId::new();
    let root_text="Type: Sorcery\nCreate a real card named \"Returning design\" in your hand as part of the named making action.";
    let bundle=ironsmith_compiler::compile_supplied_card_definition_bundle(id,"Returning design",root_text,true,&[],|| {
        ironsmith_compiler::CompilerFacade::new().compile_definition(
            ironsmith_compiler::CardDefinitionBuilder::new(id,"Returning design"),
            "Type: Sorcery\nCreate a real card named \"Returning design\" in your hand as part of the named making action.",
            ironsmith_compiler::CompilePolicy{allow_unsupported:false},
        ).map(|compiled|compiled.definition).map_err(|error|error.to_string())
    }).unwrap();
    let root=ironsmith_compiler_runtime::into_runtime_definition_bundle(bundle).unwrap();
    let actor=PlayerId(0);
    fn run(game:&mut GameState,actor:PlayerId,definition:&ironsmith::CardDefinition) {
        let source=game.create_object_from_definition(definition,actor,Zone::Stack);
        let mut context=EffectContext::new_default(source,actor);
        for effect in definition.spell_effect.as_ref().unwrap().flattened_default_effects() {
            execute_effect(game,effect,&mut context).unwrap();
        }
    }
    let mut game=GameState::new(vec!["A".into(),"B".into()],20);
    run(&mut game,actor,&root);
    let created=*game.player(actor).unwrap().hand.first().unwrap();
    let definition_id=game.object(created).unwrap().card.unwrap();
    let generated=game.retained_card_definition(definition_id).unwrap().clone();
    let wire=ironsmith_runtime_catalog::artifact_materializer::encode_runtime_definition(generated).unwrap();
    let json=serde_json::to_string(&wire).unwrap();
    let restored=ironsmith_runtime_catalog::artifact_materializer::materialize_definition(serde_json::from_str(&json).unwrap()).unwrap();
    // No old GameState, compiler scope, or process registry supplies this generation.
    let mut fresh=GameState::new(vec!["A".into(),"B".into()],20);
    run(&mut fresh,actor,&restored);
    let hand=&fresh.player(actor).unwrap().hand;
    assert_eq!(hand.len(),1);
    assert_eq!(fresh.object(hand[0]).unwrap().name,"Returning design");
    assert_eq!(fresh.object(hand[0]).unwrap().kind,ironsmith::object::ObjectKind::Card);
}
