//! Generic matching-characteristic and frozen targeting-history gates.
use ironsmith::{CardDefinition, GameState, ObjectId, PlayerId, Zone};
use ironsmith::decision::{compute_legal_actions, LegalAction};
use ironsmith::special_actions::SpecialAction;
use ironsmith_compiled_artifact::CompiledCardArtifact;
const A:PlayerId=PlayerId(0);const B:PlayerId=PlayerId(1);
fn definitions(condition:&str)->[CardDefinition;2] {
 let text=format!("Type: Enchantment\nSpecial action \"Condition witness\" — Any time you could cast a sorcery, you may pay {{0}} to take a special action. If you do, you gain 1 life. Take this action only if {condition}. Actions of this permanent in group \"test witnesses\" share one use each turn.");
 let (result,loss)=ironsmith_compiler::parse_loss::capture(||ironsmith_compiler::word_claims::with_enforcement_options(true,true,||ironsmith_compiler_runtime::compile_to_artifact("Conditional witness",&text,false)));
 assert!(!loss.is_lossy(),"{}",loss.reasons_text());let (artifact,direct)=result.unwrap();
 let restored=CompiledCardArtifact::from_json(&artifact.to_json().unwrap()).unwrap();assert_eq!(artifact,restored);
 [direct,ironsmith_runtime_catalog::artifact_materializer::materialize_artifact(&restored).unwrap()]
}
fn game()->GameState {
 let mut game=GameState::new(vec!["A".into(),"B".into()],20);
 game.turn.active_player=A;game.turn.priority_player=Some(A);game.turn.phase=ironsmith::game_state::Phase::FirstMain;game.turn.step=None;game
}
fn allowed(game:&GameState,source:ObjectId)->bool {
 compute_legal_actions(game,A).unwrap().iter().any(|action|matches!(action,LegalAction::SpecialAction(SpecialAction::PerformIntrinsicAction {source_id,..}) if *source_id==source))
}
fn object(game:&mut GameState,owner:PlayerId,types:&str,pt:&str)->ObjectId {
 let text=format!("Type: {types}\nPower/Toughness: {pt}");let def=ironsmith_compiler_runtime::compile_to_runtime_definition("Characteristic witness",&text,false).unwrap();game.create_object_from_definition(&def,owner,Zone::Battlefield)
}
fn announce(game:&mut GameState,target:ObjectId,source:ObjectId,controller:PlayerId,ability:bool) {
 let event=ironsmith::events::BecomesTargetedEvent::new(target,source,controller,ability).with_participant_snapshots(game);
 let event=ironsmith::triggers::TriggerEvent::new_with_provenance(event,Default::default());game.turn_store.turn_history.record_event(&event,None,None);
}
