//! Actual persistent entry-card consumers; every case runs independent source routes.
#[path="custom_final_next_wave_support.rs"] mod source;
use ironsmith::{CardDefinition,GameState,ObjectId,PlayerId,Zone};
use ironsmith::decision::{DecisionMaker,SelectFirstDecisionMaker};
const A:PlayerId=PlayerId(0);
const KEYS:[&str;4]=["Deadland Scavenger_AFM","Deadland Summoner_AFM","Chillwhisper Witch_AFM","Subturgian Proliferator_AFM"];
fn definitions(key:&str)->[CardDefinition;2]{
 let data:serde_json::Value=serde_json::from_str(include_str!("../../../fixtures/custom_mechanics/msem-alpha-engorge-fabled-complete-inventory.json")).unwrap();
 let card=data["mechanics"].as_array().unwrap().iter().flat_map(|row|row["representative_cards"].as_array().unwrap()).find(|card|card["source_card_key"]==key).unwrap();
 let mut faces=source::linked_definitions(card).unwrap_or_else(|error|panic!("{key}: {error}"));assert_eq!(faces.len(),1);faces.remove(0)
}
fn ordinary(name:&str,text:&str)->CardDefinition{ironsmith_compiler_runtime::compile_to_runtime_definition(name,text,false).unwrap()}
fn game()->GameState{let mut g=GameState::new(vec!["A".into(),"B".into()],20);g.turn.active_player=A;g.turn.priority_player=Some(A);g.turn.phase=ironsmith::Phase::FirstMain;g}
struct Answer { yes:bool, mode:Option<usize>, cancel:bool }
impl DecisionMaker for Answer {
 fn decide_boolean(&mut self,_:&GameState,_:&ironsmith::decisions::context::BooleanContext)->bool{self.yes}
 fn decide_options(&mut self,g:&GameState,c:&ironsmith::decisions::context::SelectOptionsContext)->Vec<usize>{
  if c.max==1 && c.options.len()==2 {return self.mode.into_iter().collect();}
  SelectFirstDecisionMaker.decide_options(g,c)
 }
 // An accepted payment confirms its mana plan; the two-option mode answer
 // above is for authored choices, not the payment confirmation prompt.
 fn decide_mana_payment(&mut self,g:&GameState,c:&ironsmith::decisions::context::ManaPaymentContext)->ironsmith::mana_payment::ManaPaymentResponse{
  if self.cancel {return ironsmith::mana_payment::ManaPaymentResponse::Cancel}
  SelectFirstDecisionMaker.decide_mana_payment(g,c)
 }
}
fn settle(g:&mut GameState,dm:&mut dyn DecisionMaker){let mut q=ironsmith::triggers::TriggerQueue::new();for _ in 0..64 {
 ironsmith::game_loop::drain_pending_trigger_events_with_dm(g,&mut q,dm).unwrap();ironsmith::game_loop::put_triggers_on_stack_with_dm(g,&mut q,dm).unwrap();
 if g.stack.is_empty(){return}ironsmith::game_loop::resolve_stack_entry_with(g,dm).unwrap().expect_complete();}panic!("source scenario did not settle")}
fn enter(g:&mut GameState,d:&CardDefinition,witness:&CardDefinition)->(ObjectId,ObjectId){
 let old=g.create_object_from_definition(witness,A,Zone::Library);let stable=g.object(old).unwrap().stable_id;
 let id=g.create_object_from_definition(d,A,Zone::Hand);let receipt=g.move_object_with_etb_processing_with_dm(id,Zone::Battlefield,&mut SelectFirstDecisionMaker).unwrap();
 assert!(!receipt.pending);let source=receipt.original.into_result().unwrap().new_id;
 let exiled=g.find_object_by_stable_id(stable).unwrap();assert_eq!(g.object(exiled).unwrap().zone,Zone::Exile);(source,exiled)
}
fn leave_and_return(g:&mut GameState,id:ObjectId)->ObjectId{let stable=g.object(id).unwrap().stable_id;g.move_object_by_game_rule(id,Zone::Hand).unwrap();let hand=g.find_object_by_stable_id(stable).unwrap();g.move_object_by_game_rule(hand,Zone::Exile).unwrap();let current=g.find_object_by_stable_id(stable).unwrap();assert_ne!(current,id);current}
fn independently_exiling_host(mut definition:CardDefinition,kind:&str)->CardDefinition {
 let article=if kind=="instant"{"an"}else{"a"};
 let extra=ordinary("Independent entry producer",&format!("Type: Creature\nPower/Toughness: 1/1\nAs this creature enters, exile {article} {kind} card from your graveyard."));
 definition.abilities.extend(extra.abilities);definition
}
fn enter_with_independent_producer(g:&mut GameState,d:&CardDefinition,own_kind:&str,other_kind:&str)->(ObjectId,ObjectId,ObjectId) {
 struct EntryChoice;impl DecisionMaker for EntryChoice {
  fn decide_objects(&mut self,g:&GameState,c:&ironsmith::decisions::context::SelectObjectsContext)->Vec<ObjectId>{
   if let Some(candidate)=c.candidates.iter().find(|candidate|candidate.legal&&g.object(candidate.id).is_some_and(|object|object.zone==Zone::Graveyard&&object.name=="Named entry witness")){return vec![candidate.id];}
   SelectFirstDecisionMaker.decide_objects(g,c)
  }
 }
 let own=ordinary("Named entry witness",&format!("Type: {own_kind}\n{}",if own_kind=="Creature"{"Power/Toughness: 3/5"}else{""}));
 for _ in 0..3{g.create_object_from_definition(&own,A,Zone::Library);}
 let other=ordinary("Independent entry witness",&format!("Type: {other_kind}\n{}",if other_kind=="Creature"{"Power/Toughness: 9/9"}else{""}));
 let id=g.create_object_from_definition(&other,A,Zone::Graveyard);let other_stable=g.object(id).unwrap().stable_id;
 let source=g.create_object_from_definition(d,A,Zone::Hand);
 let receipt=g.move_object_with_etb_processing_with_dm(source,Zone::Battlefield,&mut EntryChoice).unwrap();assert!(!receipt.pending);let source=receipt.original.into_result().unwrap().new_id;
 let named=&g.object(source).unwrap().cast_tagged_objects[&ironsmith::tag::TagKey::from("__entry_action_exiled_by__:engorge")];
 assert_eq!(named.len(),1);assert_eq!(named[0].name,"Named entry witness");let own=named[0].object_id;
 let other=g.find_object_by_stable_id(other_stable).unwrap();assert_eq!(g.object(other).unwrap().zone,Zone::Exile);
 let aggregate=&g.object(source).unwrap().cast_tagged_objects[&ironsmith::tag::TagKey::from("__entry_action_exiled__")];assert_eq!(aggregate.len(),2);
 (source,own,other)
}
