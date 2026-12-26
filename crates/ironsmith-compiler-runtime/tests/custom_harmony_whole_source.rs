//! Every original Harmony/Harmonize record is admitted independently, without representative-only success.
#[path = "custom_final_next_wave_support.rs"] mod source_support;
use ironsmith::{CardDefinition,GameState,PlayerId,Zone};
use ironsmith::effects::{EffectContext,execute_effect};
use ironsmith::decision::{DecisionMaker,SelectFirstDecisionMaker};
const A:PlayerId=PlayerId(0);const B:PlayerId=PlayerId(1);
fn actual_source(key:&str)->[CardDefinition;2]{
 let fixture:serde_json::Value=serde_json::from_str(include_str!("../../../fixtures/custom_mechanics/msem-harmony-external-abilities.json")).unwrap();
 let card=fixture["mechanics"].as_array().unwrap().iter().flat_map(|row|row["representative_cards"].as_array().unwrap()).find(|card|card["source_card_key"]==key).expect("exact original source present");
 assert_eq!(card["rewrite_status"],"frontend_materialized_unverified");
 source_support::definitions(&card["executable_faces"][0]).unwrap()
}
fn harmony_program()->[CardDefinition;2]{source_support::definitions(&serde_json::json!({"name":"Independent harmonize instruction","executable_text":"Type: Sorcery\nPerform the tune ensemble action as follows: Trigger up to one harmony triggered ability of permanents you control as the tune ensemble action."})).unwrap()}
fn harmonize(game:&mut GameState,program:&CardDefinition,dm:&mut dyn DecisionMaker)->usize{
 let source=game.create_object_from_definition(program,A,Zone::Stack);let mut context=EffectContext::new(source,A,dm);let mut completed=0;
 for effect in program.spell_effect.as_ref().unwrap().all_effects(){let outcome=execute_effect(game,effect,&mut context).unwrap();completed+=outcome.events.iter().filter(|event|event.downcast::<ironsmith::events::NamedActionEvent>().is_some_and(|action|action.label=="tune ensemble")).count();}
 completed
}
fn settle(game:&mut GameState){let mut queue=ironsmith::triggers::TriggerQueue::new();ironsmith::game_loop::drain_pending_trigger_events_with_dm(game,&mut queue,&mut SelectFirstDecisionMaker).unwrap();ironsmith::game_loop::put_triggers_on_stack_with_dm(game,&mut queue,&mut SelectFirstDecisionMaker).unwrap();while !game.stack.is_empty(){ironsmith::game_loop::resolve_stack_entry_with(game,&mut SelectFirstDecisionMaker).unwrap().expect_complete();}}
struct HarmonyChoices { accept:bool, booleans:usize }
impl DecisionMaker for HarmonyChoices {
 fn decide_options(&mut self,_:&GameState,ctx:&ironsmith::decisions::context::SelectOptionsContext)->Vec<usize>{(0..ctx.max.min(ctx.options.len())).collect()}
 fn decide_boolean(&mut self,_:&GameState,_:&ironsmith::decisions::context::BooleanContext)->bool{self.booleans+=1;self.accept}
}
