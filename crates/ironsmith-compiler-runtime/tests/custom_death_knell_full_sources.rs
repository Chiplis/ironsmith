//! Source-owned externally invoked programs keep selection, stack and LKI semantics.
use ironsmith::{GameState,PlayerId,Zone,ObjectId};
use ironsmith::decision::{DecisionMaker,SelectFirstDecisionMaker};
#[path="custom_final_next_wave_support.rs"] mod source_support;
const A:PlayerId=PlayerId(0);const B:PlayerId=PlayerId(1);
fn fixture()->serde_json::Value {serde_json::from_str(include_str!("../../../fixtures/custom_mechanics/msem-death-knell-complete-source.json")).unwrap()}
fn card<'a>(fixture:&'a serde_json::Value,name:&str)->&'a serde_json::Value {fixture["mechanics"][0]["representative_cards"].as_array().unwrap().iter().find(|card|card["name"]==name).unwrap()}
struct Pick {wanted:Option<ObjectId>,offers:Vec<(PlayerId,usize)>}
impl DecisionMaker for Pick {
 fn decide_options(&mut self,g:&GameState,c:&ironsmith::decisions::context::SelectOptionsContext)->Vec<usize> {
  if c.description.contains("death knell triggered program") {
   self.offers.push((c.player,c.options.len()));
   return self.wanted.and_then(|id|c.options.iter().find(|option|option.object_id==Some(id)).map(|option|vec![option.index])).unwrap_or_default();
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
  assert!(step<59,"source work did not settle");ironsmith::game_loop::resolve_stack_entry_with(game,dm).unwrap().expect_complete();
 }
}
fn move_card(game:&mut GameState,id:ObjectId,to:Zone,dm:&mut impl DecisionMaker) {
 let outcome=ironsmith::effects::execute_effect(game,&ironsmith::Effect::new(ironsmith::effects::MoveToZoneEffect::new(
  ironsmith::target::ChooseSpec::SpecificObject(id),to,false)),&mut ironsmith::effects::EffectContext::new(id,A,dm)).unwrap();
 for event in outcome.events {game.queue_trigger_event(Default::default(),event);}
 settle(game,dm);
}
fn vanilla()->ironsmith::CardDefinition {ironsmith_compiler_runtime::compile_to_runtime_definition("Vanilla subject","Type: Creature\nPower/Toughness: 2/2",false).unwrap()}
