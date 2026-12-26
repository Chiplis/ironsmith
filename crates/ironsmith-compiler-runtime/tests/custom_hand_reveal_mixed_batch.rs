//! All event-time hand authorities survive a mixed simultaneous departure.
#[path="custom_final_next_wave_support.rs"] mod source_support;
use ironsmith::{CardDefinition,GameState,ObjectId,PlayerId,Zone};
use ironsmith::decision::{DecisionMaker,SelectFirstDecisionMaker};
use ironsmith::effects::{EffectContext,execute_effect};
const A:PlayerId=PlayerId(0);const B:PlayerId=PlayerId(1);
fn definitions(name:&str,text:&str)->[CardDefinition;2]{source_support::definitions(&serde_json::json!({"name":name,"executable_text":text,"custom_keyword_identities":[],"custom_keyword_payments":[]})).unwrap()}
struct Choices { openings:Vec<(PlayerId,Vec<ObjectId>)> }
impl DecisionMaker for Choices {
 fn decide_boolean(&mut self,_:&GameState,_:&ironsmith::decisions::context::BooleanContext)->bool{true}
 fn decide_objects(&mut self,game:&GameState,ctx:&ironsmith::decisions::context::SelectObjectsContext)->Vec<ObjectId>{
  if ctx.reveal_policy==ironsmith::decisions::context::SelectionRevealPolicy::Public {
   let ids=ctx.candidates.iter().filter(|c|c.legal).map(|c|c.id).collect::<Vec<_>>();self.openings.push((ctx.player,ids.clone()));ids
  }else{SelectFirstDecisionMaker.decide_objects(game,ctx)}
 }
 fn decide_targets(&mut self,game:&GameState,ctx:&ironsmith::decisions::context::TargetsContext)->Vec<ironsmith::Target>{SelectFirstDecisionMaker.decide_targets(game,ctx)}
}
fn wipe(game:&mut GameState,definition:&CardDefinition,dm:&mut Choices){
 let source=game.create_object_from_definition(definition,A,Zone::Stack);let mut ctx=EffectContext::new_default(source,A).with_decision_maker(dm);
 for effect in definition.spell_effect.as_ref().unwrap().all_effects(){execute_effect(game,effect,&mut ctx).unwrap();}
 assert!(!ctx.decision_maker.awaiting_choice());
}
fn collect(game:&mut GameState,dm:&mut Choices){let mut queue=ironsmith::triggers::TriggerQueue::new();ironsmith::game_loop::drain_pending_trigger_events_with_dm(game,&mut queue,dm).unwrap();ironsmith::game_loop::put_triggers_on_stack_with_dm(game,&mut queue,dm).unwrap();}
const REVEAL:&str="You may reveal this card from your hand as a permanent you control leaves the battlefield. When you reveal this card this way, you may cast it by paying {1} rather than its mana cost.";
