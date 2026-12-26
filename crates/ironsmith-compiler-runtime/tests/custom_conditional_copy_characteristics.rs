//! Full Imitator source, independent native/artifact routes and entering-object exceptions.
#[path="custom_final_next_wave_support.rs"] mod support;
use ironsmith::{CardDefinition,GameState,ObjectId,PlayerId,Zone,Effect};
use ironsmith::decision::{DecisionMaker,LegalAction,SelectFirstDecisionMaker,compute_legal_actions};
use ironsmith::decisions::context::{SelectOptionsContext,BooleanContext};
use ironsmith::effects::{EffectContext,execute_effect};
const A:PlayerId=PlayerId(0);
fn sources()->[CardDefinition;2] {
 let fixture:serde_json::Value=serde_json::from_str(include_str!("../../../fixtures/custom_mechanics/msem-growth-actions.json")).unwrap();
 let card=fixture["mechanics"].as_array().unwrap().iter().flat_map(|row|row["representative_cards"].as_array().unwrap()).find(|card|card["source_card_key"]=="Imitator of Success_MSC").unwrap();
 assert!(card["original_text"].as_str().unwrap().contains("if it's a token"));support::definitions(card).unwrap()
}
fn donor()->CardDefinition {support::definitions(&serde_json::json!({"name":"Chosen donor","executable_text":"Mana cost: {4}{R}\nType: Creature — Giant\nPower/Toughness: 6/7\nVigilance"})).unwrap()[0].clone()}
struct CopyChoice;
impl DecisionMaker for CopyChoice {
 fn decide_boolean(&mut self,_:&GameState,_:&BooleanContext)->bool{true}
 fn decide_options(&mut self,game:&GameState,ctx:&SelectOptionsContext)->Vec<usize>{
  ctx.options.iter().find(|option|option.legal&&option.description.contains("Chosen donor")).map(|option|vec![option.index]).unwrap_or_else(||SelectFirstDecisionMaker.decide_options(game,ctx))
 }
}
fn game()->GameState {let mut game=GameState::new(vec!["A".into(),"B".into()],20);game.turn.active_player=A;game.turn.priority_player=Some(A);game.turn.phase=ironsmith::Phase::FirstMain;game.turn.step=None;game}
fn activate(game:&mut GameState,source:ObjectId,index:usize,dm:&mut CopyChoice) {
 use ironsmith::game_loop::{PriorityLoopState,PriorityResponse,apply_priority_response_with_dm,apply_decision_context_with_dm};
 let action=LegalAction::ActivateAbility{source,ability_index:index};assert!(compute_legal_actions(game,A).unwrap().contains(&action));
 let mut queue=ironsmith::triggers::TriggerQueue::new();let mut state=PriorityLoopState::new(2);
 let mut progress=apply_priority_response_with_dm(game,&mut queue,&mut state,&PriorityResponse::PriorityAction(action),dm).unwrap();
 for _ in 0..60 {if !state.has_pending_action(){break;}let ironsmith::GameProgress::NeedsDecisionCtx(ctx)=progress else{panic!("{progress:?}")};progress=apply_decision_context_with_dm(game,&mut queue,&mut state,&ctx,dm).unwrap();}
 assert!(!state.has_pending_action());assert_eq!(game.stack.len(),1);
 while !game.stack.is_empty(){ironsmith::game_loop::resolve_stack_entry_with(game,dm).unwrap().expect_complete();}
}
