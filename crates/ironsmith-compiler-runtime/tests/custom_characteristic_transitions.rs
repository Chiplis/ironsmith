//! Standard card-type transition observations across completed characteristic changes.
use ironsmith::{GameState,PlayerId,Zone};
use ironsmith::decision::SelectFirstDecisionMaker;
use ironsmith::object::CounterType;
use ironsmith_compiled_artifact::CompiledCardArtifact;
#[path="cf8_p08/play.rs"] mod play;
const A:PlayerId=PlayerId(0);
fn definitions(name:&str,text:&str)->[ironsmith::cards::CardDefinition;2]{
 let(result,loss)=ironsmith_compiler::parse_loss::capture(||ironsmith_compiler::word_claims::with_enforcement_options(true,true,||ironsmith_compiler_runtime::compile_to_artifact(name,text,false)));
 assert!(!loss.is_lossy(),"{}",loss.reasons_text());let(artifact,direct)=result.unwrap_or_else(|e|panic!("{name}: {e:?}"));
 let decoded=CompiledCardArtifact::from_json(&artifact.to_json().unwrap()).unwrap();assert_eq!(decoded,artifact);
 [direct,ironsmith_runtime_catalog::artifact_materializer::materialize_artifact(&decoded).unwrap()]
}
fn drain(game:&mut GameState,expected:usize){
 let mut dm=SelectFirstDecisionMaker;let mut queue=ironsmith::triggers::TriggerQueue::new();
 ironsmith::game_loop::drain_pending_trigger_events_with_dm(game,&mut queue,&mut dm).unwrap();
 assert_eq!(queue.entries.len(),expected);
 ironsmith::game_loop::put_triggers_on_stack(game,&mut queue).unwrap();
 while !game.stack.is_empty(){ironsmith::game_loop::resolve_stack_entry_with(game,&mut dm).unwrap().expect_complete();}
}
const HOMESTEAD:&str="Mana cost: {3}\nType: Artifact — Vehicle\nPower/Toughness: 1/1\nWhenever Rolling Homestead becomes a creature, you may put a +1/+1 counter on this creature. If you don't, create a 1/1 white Citizen creature token.\nCrew 2";
