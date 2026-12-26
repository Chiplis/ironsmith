//! Exact source Sightsee uses independently chosen real supplied cards.
use ironsmith::{GameState, PlayerId, Zone};
use ironsmith::decision::{DecisionMaker, SelectFirstDecisionMaker};
#[path="custom_final_next_wave_support.rs"] mod source_support;
const A: PlayerId = PlayerId(0);
fn fixture() -> serde_json::Value { serde_json::from_str(include_str!("../../../fixtures/custom_mechanics/msem-sightsee-complete-source.json")).unwrap() }
fn card<'a>(fixture: &'a serde_json::Value, name: &str) -> &'a serde_json::Value {
 fixture["mechanics"][0]["representative_cards"].as_array().unwrap().iter().find(|card| card["name"]==name).unwrap()
}
struct Names {wanted:Vec<&'static str>,next:usize}
impl DecisionMaker for Names {
 fn decide_options(&mut self,g:&GameState,c:&ironsmith::decisions::context::SelectOptionsContext)->Vec<usize> {
  if c.description=="Choose a card name" {
   let name=self.wanted[self.next];self.next+=1;
   return vec![c.options.iter().find(|option|option.description.eq_ignore_ascii_case(name)).expect("complete basic-land menu").index];
  }
  SelectFirstDecisionMaker.decide_options(g,c)
 }
}
fn settle(game:&mut GameState,dm:&mut impl DecisionMaker) {
 let mut queue=ironsmith::triggers::TriggerQueue::new();
 for step in 0..60 {
  ironsmith::game_loop::drain_pending_trigger_events_with_dm(game,&mut queue,dm).unwrap();
  ironsmith::game_loop::put_triggers_on_stack_with_dm(game,&mut queue,dm).unwrap();
  if game.stack_is_empty(){return;}
  assert!(step<59,"source work did not settle");
  ironsmith::game_loop::resolve_stack_entry_with(game,dm).unwrap().expect_complete();
 }
}
