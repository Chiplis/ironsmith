//! Live static copy donors share a finite layer-1 effect universe.
use ironsmith::{CardDefinition,GameState,PlayerId,Zone};
use ironsmith::types::CardType;
const A:PlayerId=PlayerId(0);
fn routes(name:&str,power:u8)->[CardDefinition;2]{
 let text=format!("Mana cost: {{2}}{{U}}\nType: Enchantment — Aura\nPower/Toughness: {power}/{power}\nEnchant permanent\nEnchanted permanent is a copy of this permanent except for its card types, supertypes, and subtypes.\nFlying");
 let (result,loss)=ironsmith_compiler::parse_loss::capture(||
  ironsmith_compiler::word_claims::with_enforcement_options(true,true,||
   ironsmith_compiler::CompilerFacade::new().compile_definition(
    ironsmith_compiler::CardDefinitionBuilder::new(ironsmith_compiler::ids::CardId::new(),name),
    text.clone(),ironsmith_compiler::CompilePolicy{allow_unsupported:false})));
 assert!(!loss.is_lossy(),"{}",loss.reasons_text());
 let direct=ironsmith_compiler_runtime::into_runtime_definition(result.unwrap().definition).unwrap();
 let (artifact,_)=ironsmith_compiler_runtime::compile_to_artifact(name,&text,false).unwrap();
 let decoded=ironsmith_compiled_artifact::CompiledCardArtifact::from_json(&artifact.to_json().unwrap()).unwrap();
 [direct,ironsmith_runtime_catalog::artifact_materializer::materialize_artifact(&decoded).unwrap()]
}
fn host()->CardDefinition{ironsmith_compiler_runtime::compile_to_runtime_definition("Host","Type: Creature — Goblin\nPower/Toughness: 1/2",false).unwrap()}
fn attach(game:&mut GameState,source:ironsmith::ObjectId,target:ironsmith::ObjectId){assert!(game.attach_object_to_target(source,ironsmith::object::AttachmentTarget::Object(target)));}
