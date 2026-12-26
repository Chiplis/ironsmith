//! Exact emblem source and generic source-local price transport. Parent-run only.
use ironsmith_compiled_artifact::CompiledCardArtifact;
mod custom_final_next_wave_support;

mod gameplay {
 use ironsmith::{GameState,PlayerId,Zone,GameProgress};
 use ironsmith::decision::{DecisionMaker,SelectFirstDecisionMaker,LegalAction,compute_legal_actions};
 use ironsmith::decisions::context::SelectOptionsContext;
 use ironsmith::game_loop::{PriorityLoopState,PriorityResponse,apply_priority_response_with_dm,apply_decision_context_with_dm,resolve_stack_entry_with};
 const A:PlayerId=PlayerId(0);
 struct Choices{pay:bool}
 impl DecisionMaker for Choices {
  fn decide_options(&mut self,game:&GameState,ctx:&SelectOptionsContext)->Vec<usize>{
   if ctx.description.starts_with("Choose optional costs") {return if self.pay {ctx.options.iter().filter(|option|option.legal).map(|option|option.index).collect()}else{vec![]};}
   SelectFirstDecisionMaker.decide_options(game,ctx)
  }
 }
 fn action(game:&mut GameState,action:LegalAction,dm:&mut Choices){
  let mut queue=ironsmith::triggers::TriggerQueue::new();let mut state=PriorityLoopState::new(2);
  let mut progress=apply_priority_response_with_dm(game,&mut queue,&mut state,&PriorityResponse::PriorityAction(action),dm).unwrap();
  for _ in 0..96 {
   if !state.has_pending_action(){ironsmith::game_loop::put_triggers_on_stack(game,&mut queue).unwrap();return;}
   let GameProgress::NeedsDecisionCtx(ctx)=progress else{panic!("{progress:?}")};
   progress=apply_decision_context_with_dm(game,&mut queue,&mut state,&ctx,dm).unwrap();
  }panic!("announcement did not finish");
 }
 fn source_routes()->[ironsmith::CardDefinition;2]{
  let value:serde_json::Value=serde_json::from_str(include_str!("../../../fixtures/custom_mechanics/msem-reverberate-emblem-source.json")).unwrap();
  super::custom_final_next_wave_support::definitions(&value["mechanics"][0]["representative_cards"][0]).unwrap()
 }
}
