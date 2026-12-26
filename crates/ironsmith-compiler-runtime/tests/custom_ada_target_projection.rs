//! Exact Ada source plus independent direct/artifact routes; parent owns execution.
#[path = "custom_final_next_wave_support.rs"] mod source_routes;
use ironsmith::{GameState,PlayerId,Zone,Target};
use ironsmith::decision::{DecisionMaker,LegalAction,compute_legal_actions};
use ironsmith::game_loop::{PriorityLoopState,PriorityResponse,apply_priority_response_with_dm,apply_decision_context_with_dm,resolve_stack_entry_with};
const A:PlayerId=PlayerId(0); const B:PlayerId=PlayerId(1);
struct Choices { extra:bool, targets:Option<Vec<Target>> }
impl DecisionMaker for Choices {
 fn decide_number(&mut self,_:&GameState,ctx:&ironsmith::decisions::context::NumberContext)->u32 {
  if self.extra {ctx.max.min(2).max(ctx.min)} else {ctx.min}
 }
 fn decide_targets(&mut self,_:&GameState,ctx:&ironsmith::decisions::context::TargetsContext)->Vec<Target> {
  let count=ctx.requirements.iter().map(|requirement|requirement.min_targets).sum::<usize>();
  if let Some(targets)=&self.targets{return targets.iter().take(count).copied().collect();}
  if count==2 {vec![Target::Player(A),Target::Player(B)]} else {vec![Target::Player(B)]}
 }
}
fn cast<D:DecisionMaker>(game:&mut GameState,card:ironsmith::ObjectId,dm:&mut D) {
 let action=compute_legal_actions(game,A).unwrap().into_iter().find(|action|matches!(action,LegalAction::CastSpell{spell_id,..}if *spell_id==card)).expect("spell has legal original targets");
 let mut state=PriorityLoopState::new(2);let mut queue=ironsmith::triggers::TriggerQueue::new();
 let mut progress=apply_priority_response_with_dm(game,&mut queue,&mut state,&PriorityResponse::PriorityAction(action),dm).unwrap();
 for _ in 0..64 {if !state.has_pending_action(){return;}let ironsmith::GameProgress::NeedsDecisionCtx(context)=progress else{panic!("{progress:?}")};progress=apply_decision_context_with_dm(game,&mut queue,&mut state,&context,dm).unwrap();}
 panic!("target announcement did not finish: last progress={progress:?}, pending cast={:?}",state.pending_cast);
}

struct XThenTargetCount { numbers:Vec<(bool,u32)> }
impl DecisionMaker for XThenTargetCount {
 fn decide_number(&mut self,_:&GameState,ctx:&ironsmith::decisions::context::NumberContext)->u32 {
  let value=if ctx.is_x_value {2} else {1};assert!(value>=ctx.min&&value<=ctx.max);
  self.numbers.push((ctx.is_x_value,value));value
 }
 fn decide_targets(&mut self,_:&GameState,_:&ironsmith::decisions::context::TargetsContext)->Vec<Target>{vec![Target::Player(B)]}
}
