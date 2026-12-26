//! Exact source admission and ordinary entry/copy-as-cast behavior. UNRUN.
#[path="custom_final_next_wave_support.rs"] mod support;
#[path="cf8_p08/play.rs"] mod play;
use ironsmith::{CardDefinition,GameState,ObjectId,PlayerId,Zone};
use ironsmith::decision::{DecisionMaker,SelectFirstDecisionMaker,LegalAction,compute_legal_actions};
use ironsmith::effects::{execute_effect,EffectContext};
use ironsmith::target::{ChooseSpec,PlayerFilter};
use std::collections::VecDeque;
const A:PlayerId=PlayerId::from_index(0);const B:PlayerId=PlayerId::from_index(1);
fn fixture()->serde_json::Value{serde_json::from_str(include_str!("../../../fixtures/custom_mechanics/revolution-reprieve-pursuit-complete.json")).unwrap()}
fn actual(name:&str)->[CardDefinition;2]{let fixture=fixture();let source=fixture["mechanics"].as_array().unwrap().iter().flat_map(|row|row["representative_cards"].as_array().unwrap()).find(|card|card["name"]==name).unwrap();support::definitions(source).unwrap_or_else(|error|panic!("{name}: {error}"))}
struct EntryChoices(VecDeque<bool>);impl DecisionMaker for EntryChoices{fn decide_boolean(&mut self,_:&GameState,_:&ironsmith::decisions::context::BooleanContext)->bool{self.0.pop_front().expect("one Boolean per independent source entry opportunity")}}
fn enter(game:&mut GameState,old:ObjectId,dm:&mut impl DecisionMaker)->ObjectId{
 let stable=game.object(old).unwrap().stable_id;
 let effect=ironsmith::Effect::put_onto_battlefield(ChooseSpec::SpecificObject(old),false,PlayerFilter::You);
 let outcome=execute_effect(game,&effect,&mut EffectContext::new(old,A,dm)).unwrap();
 for event in outcome.events{game.queue_trigger_event(event.provenance(),event);}
 game.find_object_by_stable_id(stable).unwrap()
}
fn drain(game:&mut GameState,dm:&mut impl DecisionMaker){let mut queue=ironsmith::triggers::TriggerQueue::new();ironsmith::game_loop::drain_pending_trigger_events_with_dm(game,&mut queue,dm).unwrap();ironsmith::game_loop::put_triggers_on_stack_with_dm(game,&mut queue,dm).unwrap();}
fn action(game:&GameState,donor:ObjectId)->Option<LegalAction>{compute_legal_actions(game,A).unwrap().into_iter().find(|action|matches!(action,LegalAction::CastSpell{spell_id,from_zone:Zone::Graveyard,..}if *spell_id==donor))}
fn announce(game:&mut GameState,selected:LegalAction)->Result<ObjectId,String>{
 use ironsmith::game_loop::{PriorityLoopState,PriorityResponse,apply_priority_response_with_dm,apply_decision_context_with_dm};
 let mut state=PriorityLoopState::new(3);let mut queue=ironsmith::triggers::TriggerQueue::new();let mut dm=SelectFirstDecisionMaker;
 let mut progress=apply_priority_response_with_dm(game,&mut queue,&mut state,&PriorityResponse::PriorityAction(selected),&mut dm).map_err(|e|format!("{e:?}"))?;
 for _ in 0..100{if !state.has_pending_action(){let spell=game.stack.iter().find(|entry|!entry.is_ability).ok_or("cast did not produce a spell")?.object_id;ironsmith::game_loop::put_triggers_on_stack_with_dm(game,&mut queue,&mut dm).map_err(|e|format!("{e:?}"))?;return Ok(spell);}let ironsmith::GameProgress::NeedsDecisionCtx(context)=progress else{return Err(format!("{progress:?}"));};progress=apply_decision_context_with_dm(game,&mut queue,&mut state,&context,&mut dm).map_err(|e|format!("{e:?}"))?;}Err("cast did not finish".into())
}
fn mana(game:&mut GameState){for symbol in [ironsmith::mana::ManaSymbol::Black,ironsmith::mana::ManaSymbol::Green]{game.player_mut(A).unwrap().mana_pool.add(symbol,20);}}
struct Modes{accept:bool,selected:Vec<usize>,ranges:Vec<(usize,usize)>}
impl DecisionMaker for Modes{
 fn decide_boolean(&mut self,_:&GameState,_:&ironsmith::decisions::context::BooleanContext)->bool{self.accept}
 fn decide_options(&mut self,game:&GameState,context:&ironsmith::decisions::context::SelectOptionsContext)->Vec<usize>{if context.description.to_lowercase().contains("mode"){self.ranges.push((context.min,context.max));self.selected.clone()}else{SelectFirstDecisionMaker.decide_options(game,context)}}
}
fn settle(game:&mut GameState){drain(game,&mut SelectFirstDecisionMaker);while !game.stack.is_empty(){ironsmith::game_loop::resolve_stack_entry_with(game,&mut SelectFirstDecisionMaker).unwrap().expect_complete();}}
#[test]fn actual_choir_counts_zero_one_two_and_three_completed_returns(){for definition in actual("Choir Ascendant"){for accepted in 0..=3{let mut game=play::game();let body=play::vanilla("Returnable creature","{1}","Elf",1,1);for _ in 0..3{game.create_object_from_definition(&body,A,Zone::Battlefield);}let old=game.create_object_from_definition(&definition,A,Zone::Hand);enter(&mut game,old,&mut EntryChoices((0..3).map(|index|index<accepted).collect()));settle(&mut game);assert_eq!(game.battlefield.iter().filter_map(|id|game.object(*id)).filter(|object|object.name=="Angel Token").count(),accepted);}}}
