//! Independent strict/artifact routes for the composed player-rule declaration.
use ironsmith::{CardDefinition,Effect,GameState,ObjectId,PlayerId,Zone};
use ironsmith::effects::{EffectContext,execute_effect};
use ironsmith_compiled_artifact::CompiledCardArtifact;
const A:PlayerId=PlayerId(0);const B:PlayerId=PlayerId(1);
fn definitions(event_only:bool,witness:bool)->[CardDefinition;2] {
 let extra=if event_only {"event "} else {""};let after=if witness {" You gain 1 life."} else {""};
 let text=format!("Type: Sorcery\nExile the top card of your library face up. Give it the journeyed status while in exile. Register a persistent rule named \"journey retrieval\" for you with {extra}condition \"You own a card in exile with the journeyed status\" and ability \"Whenever a creature you control deals combat damage to an opponent, put a card you own in exile with the journeyed status into your hand.{after}\"");
 let (result,loss)=ironsmith_compiler::parse_loss::capture(||ironsmith_compiler::word_claims::with_enforcement_options(true,true,||ironsmith_compiler_runtime::compile_to_artifact("Rale",&text,false)));
 assert!(!loss.is_lossy(),"{}",loss.reasons_text());let (artifact,direct)=result.unwrap();let restored=CompiledCardArtifact::from_json(&artifact.to_json().unwrap()).unwrap();assert_eq!(artifact,restored);
 [direct,ironsmith_runtime_catalog::artifact_materializer::materialize_artifact(&restored).unwrap()]
}
fn creature(game:&mut GameState,player:PlayerId,zone:Zone)->ObjectId {
 let def=ironsmith_compiler_runtime::compile_to_runtime_definition("Independent traveler","Type: Creature\nPower/Toughness: 2/2",false).unwrap();game.create_object_from_definition(&def,player,zone)
}
fn try_run(game:&mut GameState,def:&CardDefinition)->Result<ObjectId,ironsmith::effects::ExecutionError> {
 let source=game.create_object_from_definition(def,A,Zone::Stack);let program=Effect::new(ironsmith::effects::SequenceEffect::new(def.spell_effect.as_ref().unwrap().all_effects_owned()));execute_effect(game,&program,&mut EffectContext::new_default(source,A))?;Ok(source)
}
fn run(game:&mut GameState,def:&CardDefinition)->ObjectId {try_run(game,def).unwrap()}
fn damage(source:ObjectId)->ironsmith::triggers::TriggerEvent {
 ironsmith::triggers::TriggerEvent::new_with_provenance(ironsmith::events::DamageEvent::with_cause(source,ironsmith::events::DamageTarget::Player(B),2,true,ironsmith::events::EventCause::combat_damage(source)),Default::default())
}
