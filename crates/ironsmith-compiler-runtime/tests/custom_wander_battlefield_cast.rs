//! Next-wave witnesses; unregistered until parent integrates the scratch patch.
use ironsmith::{CardDefinition,GameState,GameProgress,ObjectId,PlayerId,Zone};
use ironsmith::decision::{compute_legal_actions,LegalAction,SelectFirstDecisionMaker};
use ironsmith::game_loop::{PriorityLoopState,PriorityResponse,apply_priority_response_with_dm,apply_decision_context_with_dm,put_triggers_on_stack,resolve_stack_entry_with};
use ironsmith_compiled_artifact::CompiledCardArtifact;
const A:PlayerId=PlayerId(0);const B:PlayerId=PlayerId(1);
fn definitions(body:&str)->[CardDefinition;2] {
 let (result,loss)=ironsmith_compiler::parse_loss::capture(||ironsmith_compiler::word_claims::with_enforcement_options(true,true,||ironsmith_compiler_runtime::compile_to_artifact("Independent battlefield cast",body,false)));
 assert!(!loss.is_lossy(),"{}",loss.reasons_text());let (artifact,direct)=result.unwrap();
 let restored=CompiledCardArtifact::from_json(&artifact.to_json().unwrap()).unwrap();assert_eq!(artifact,restored);
 [direct,ironsmith_runtime_catalog::artifact_materializer::materialize_artifact(&restored).unwrap()]
}
fn game()->GameState {let mut g=GameState::new(vec!["A".into(),"B".into()],20);g.turn.active_player=A;g.turn.priority_player=Some(A);g.turn.phase=ironsmith::game_state::Phase::FirstMain;g.turn.step=None;g}
fn offered(g:&GameState,source:ObjectId,player:PlayerId)->Vec<LegalAction> {compute_legal_actions(g,player).unwrap().into_iter().filter(|action|matches!(action,LegalAction::CastSpell{spell_id,from_zone:Zone::Battlefield,..} if *spell_id==source)).collect()}
fn cast(g:&mut GameState,action:LegalAction) {
 let mut queue=ironsmith::triggers::TriggerQueue::new();let mut state=PriorityLoopState::new(2);let mut dm=SelectFirstDecisionMaker;
 let mut progress=apply_priority_response_with_dm(g,&mut queue,&mut state,&PriorityResponse::PriorityAction(action),&mut dm).unwrap();
 for _ in 0..64 {
  if !state.has_pending_action(){put_triggers_on_stack(g,&mut queue).unwrap();return;}
  let GameProgress::NeedsDecisionCtx(ctx)=progress else {panic!("{progress:?}");};
  progress=apply_decision_context_with_dm(g,&mut queue,&mut state,&ctx,&mut dm).unwrap();
 }
 panic!("cast did not complete");
}
const PRICE:&str="You may cast this spell from the battlefield for {1}{U} rather than pay its mana cost.";
