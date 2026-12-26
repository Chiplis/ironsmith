//! Exact Ada plus player scalar families through native and artifact routes.
#[path="custom_final_next_wave_support.rs"] mod source_routes;
use ironsmith::{CardDefinition,GameState,ObjectId,PlayerId,Target,Zone};
use ironsmith::decision::{DecisionMaker,LegalAction,SelectFirstDecisionMaker,compute_legal_actions};
use ironsmith::game_loop::{PriorityLoopState,PriorityResponse,apply_priority_response_with_dm,apply_decision_context_with_dm,resolve_stack_entry_with};
const A:PlayerId=PlayerId(0);const B:PlayerId=PlayerId(1);
struct Choices{extra:bool}
impl DecisionMaker for Choices {
 fn decide_number(&mut self,_:&GameState,c:&ironsmith::decisions::context::NumberContext)->u32{if self.extra{c.max.min(2).max(c.min)}else{c.min}}
 fn decide_targets(&mut self,_:&GameState,c:&ironsmith::decisions::context::TargetsContext)->Vec<Target>{let n=c.requirements.iter().map(|r|r.min_targets).sum::<usize>();if n==2{vec![Target::Player(A),Target::Player(B)]}else{vec![Target::Player(B)]}}
 fn decide_objects(&mut self,g:&GameState,c:&ironsmith::decisions::context::SelectObjectsContext)->Vec<ObjectId>{SelectFirstDecisionMaker.decide_objects(g,c)}
}
fn cast(game:&mut GameState,card:ObjectId,dm:&mut Choices){
 let action=compute_legal_actions(game,A).unwrap().into_iter().find(|a|matches!(a,LegalAction::CastSpell{spell_id,..}if *spell_id==card)).expect("native chooser budget admits this scalar role");
 let mut state=PriorityLoopState::new(2);let mut queue=ironsmith::triggers::TriggerQueue::new();let mut progress=apply_priority_response_with_dm(game,&mut queue,&mut state,&PriorityResponse::PriorityAction(action),dm).unwrap();
 for _ in 0..64{if !state.has_pending_action(){return;}let ironsmith::GameProgress::NeedsDecisionCtx(c)=progress else{panic!("{progress:?}")};progress=apply_decision_context_with_dm(game,&mut queue,&mut state,&c,dm).unwrap();}panic!("casting did not finish");
}
fn providers()->[CardDefinition;2]{
 let f:serde_json::Value=serde_json::from_str(include_str!("../../../fixtures/custom_mechanics/msem-abilities-tail.json")).unwrap();let card=f["mechanics"].as_array().unwrap().iter().flat_map(|m|m["representative_cards"].as_array().unwrap()).find(|c|c["source_card_key"]=="Ada, the Free_OPH").unwrap();source_routes::definitions(card).unwrap()
}
