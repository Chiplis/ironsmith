//! Original source reminders supply the Weapon blueprint through ordinary metadata.
#[path="custom_final_next_wave_support.rs"] mod source_support;
use ironsmith::{GameState,ObjectId,PlayerId,Zone};
use ironsmith::decision::{LegalAction,SelectFirstDecisionMaker,compute_legal_actions};
const A:PlayerId=PlayerId(0);
fn settle(g:&mut GameState){
 let mut queue=ironsmith::triggers::TriggerQueue::new();let mut dm=SelectFirstDecisionMaker;
 for _ in 0..16{ironsmith::game_loop::drain_pending_trigger_events_with_dm(g,&mut queue,&mut dm).unwrap();ironsmith::game_loop::put_triggers_on_stack_with_dm(g,&mut queue,&mut dm).unwrap();if g.stack.is_empty(){return}ironsmith::game_loop::resolve_stack_entry_with(g,&mut dm).unwrap().expect_complete();}panic!("source token program did not finish")
}
fn activate_equip(g:&mut GameState,token:ObjectId,index:usize){
 use ironsmith::game_loop::{PriorityLoopState,PriorityResponse,apply_priority_response_with_dm,apply_decision_context_with_dm};
 let action=compute_legal_actions(g,A).unwrap().into_iter().find(|action|matches!(action,LegalAction::ActivateAbility{source,ability_index}if *source==token&&*ability_index==index)).expect("the supplied equip price is payable");
 let mut queue=ironsmith::triggers::TriggerQueue::new();let mut state=PriorityLoopState::new(2);let mut dm=SelectFirstDecisionMaker;
 let mut progress=apply_priority_response_with_dm(g,&mut queue,&mut state,&PriorityResponse::PriorityAction(action),&mut dm).unwrap();
 for _ in 0..32{if !state.has_pending_action(){break}let ironsmith::GameProgress::NeedsDecisionCtx(ctx)=progress else{panic!("{progress:?}")};progress=apply_decision_context_with_dm(g,&mut queue,&mut state,&ctx,&mut dm).unwrap();}assert!(!state.has_pending_action());ironsmith::game_loop::put_triggers_on_stack_with_dm(g,&mut queue,&mut dm).unwrap();settle(g);
}
