//! Whole-cost reduction choices survive legality, announcement and payment.
#[path="custom_final_next_wave_support.rs"] mod routes;
#[path="cf8_p08/play.rs"] mod play;
use ironsmith::{CardDefinition, GameState, GameProgress, ObjectId, Zone};
use ironsmith::decision::{DecisionMaker, SelectFirstDecisionMaker, LegalAction, compute_legal_actions};
use ironsmith::mana::ManaSymbol;
use ironsmith::game_loop::{PriorityLoopState, PriorityResponse, apply_priority_response_with_dm, apply_decision_context_with_dm};
const REDUCER:&str="Type: Enchantment\nSpells you cast cost one mana of any color less to cast.";
fn definitions(name:&str,text:&str)->[CardDefinition;2] {
    routes::definitions(&serde_json::json!({"name":name,"executable_text":text})).unwrap()
}
#[derive(Default)]
struct ChooseCost { wanted:String, offered:Vec<String> }
impl DecisionMaker for ChooseCost {
 fn decide_options(&mut self,game:&GameState,ctx:&ironsmith::decisions::SelectOptionsContext)->Vec<usize> {
  if ctx.description=="Choose the total mana cost" {
   self.offered=ctx.options.iter().filter(|option|option.legal).map(|option|option.description.clone()).collect();
   return vec![ctx.options.iter().find(|option|option.legal&&option.description==format!("Pay {}",self.wanted)).expect("desired complete total is offered").index];
  }
  SelectFirstDecisionMaker.decide_options(game,ctx)
 }
}
fn cast(game:&mut GameState,id:ObjectId,dm:&mut ChooseCost) {
 let action=LegalAction::CastSpell {spell_id:id,from_zone:Zone::Hand,casting_method:ironsmith::alternative_cast::CastingMethod::Normal};
 assert!(compute_legal_actions(game,play::A).unwrap().contains(&action),"some complete reduced total is payable");
 let mut queue=ironsmith::triggers::TriggerQueue::new();let mut state=PriorityLoopState::new(3);
 let mut progress=apply_priority_response_with_dm(game,&mut queue,&mut state,&PriorityResponse::PriorityAction(action),dm).unwrap();
 for _ in 0..64 {
  if !state.has_pending_action(){return;}
  let GameProgress::NeedsDecisionCtx(ctx)=progress else {panic!("{progress:?}")};
  progress=apply_decision_context_with_dm(game,&mut queue,&mut state,&ctx,dm).unwrap();
 }
 panic!("cast failed to finish");
}
