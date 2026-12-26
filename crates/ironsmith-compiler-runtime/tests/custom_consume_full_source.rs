//! Consume uses one atomic optional resource program with the authored payer.
#[path="custom_final_next_wave_support.rs"] mod source_support;
use ironsmith::{CardDefinition, Effect, GameState, ObjectId, PlayerId, Zone};
use ironsmith::decision::DecisionMaker;
use ironsmith::effects::{EffectContext, execute_effect};
use ironsmith::object::CounterType;
const A: PlayerId = PlayerId(0); const B: PlayerId = PlayerId(1);
fn fixture() -> serde_json::Value { serde_json::from_str(include_str!("../../../fixtures/custom_mechanics/msem-consume-actions.json")).unwrap() }
fn card(name: &str) -> (String, String) {
 let f=fixture(); let c=f["mechanics"].as_array().unwrap().iter().flat_map(|m|m["representative_cards"].as_array().unwrap()).find(|c|c["name"]==name).unwrap();
 (name.into(),c["executable_text"].as_str().unwrap().into())
}
fn definitions(name:&str,text:&str)->[CardDefinition;2]{
 let f=fixture();
 let card=f["mechanics"].as_array().unwrap().iter().flat_map(|row|row["representative_cards"].as_array().unwrap())
  .find(|card|card["name"]==name && card["executable_text"]==text);
 let authored=serde_json::json!({"name":name,"executable_text":text});
 source_support::definitions(card.unwrap_or(&authored))
  .unwrap_or_else(|error|panic!("{name} independent native/artifact: {error}"))
}

fn body()->CardDefinition { ironsmith_compiler_runtime::compile_to_runtime_definition("Resource body","Type: Creature — Fox\nPower/Toughness: 1/1",false).unwrap() }
fn triggers(def:&CardDefinition)->Vec<Vec<Effect>> {def.abilities.iter().filter_map(|a|match &a.kind {ironsmith::ability::AbilityKind::Triggered(t)=>Some(t.effects.all_effects_owned()),_=>None}).collect()}
struct Choices { accept:bool, expected_payer:PlayerId, offers:Vec<bool> }
impl DecisionMaker for Choices {
 fn decide_boolean(&mut self,_:&GameState,c:&ironsmith::decisions::context::BooleanContext)->bool {assert_eq!(c.player,self.expected_payer);self.offers.push(c.can_accept);self.accept}
 fn decide_objects(&mut self,g:&GameState,c:&ironsmith::decisions::context::SelectObjectsContext)->Vec<ObjectId>{assert_eq!(c.player,self.expected_payer);let mut fallback=ironsmith::decision::SelectFirstDecisionMaker;fallback.decide_objects(g,c)}
 fn decide_options(&mut self,g:&GameState,c:&ironsmith::decisions::context::SelectOptionsContext)->Vec<usize>{assert_eq!(c.player,self.expected_payer);let mut fallback=ironsmith::decision::SelectFirstDecisionMaker;fallback.decide_options(g,c)}
}
fn execute_program(game:&mut GameState,source:ObjectId,effects:Vec<Effect>,actor:PlayerId,dm:&mut dyn DecisionMaker){
 let spell=game.create_object_from_definition(&body(),actor,Zone::Stack);
 let event=ironsmith::triggers::TriggerEvent::new(ironsmith::events::SpellCastEvent::new(spell,actor,Zone::Hand),Default::default());
 let mut ctx=EffectContext::new_default(source,A).with_decision_maker(dm);
 // Only the opposing cast trigger needs an event-bound player. Other source
 // programs use the permanent's own source operand rather than this spell.
 if actor == B { ctx = ctx.with_triggering_event(event); }
 execute_effect(game,&Effect::new(ironsmith::effects::SequenceEffect::new(effects)),&mut ctx).unwrap();
}
fn resolve_actual_trigger(game:&mut GameState,source:ObjectId,event:ironsmith::triggers::TriggerEvent,dm:&mut impl DecisionMaker){
 let entries:Vec<_>=ironsmith::triggers::check_triggers(game,&event).into_iter().filter(|entry|entry.source==source).collect();
 assert_eq!(entries.len(),1,"one actual source trigger for the typed event");
 let mut queue=ironsmith::triggers::TriggerQueue::new();for entry in entries{queue.add(entry);}
 ironsmith::game_loop::put_triggers_on_stack_with_dm(game,&mut queue,dm).unwrap();assert_eq!(game.stack.len(),1);
 ironsmith::game_loop::resolve_stack_entry_with(game,dm).unwrap().expect_complete();
}
