//! Complete physical Surface sources and ordinary announcement/price/entry behavior.
//! Parent materializes the source-equivalent candidate before running this target.
#[path="custom_final_next_wave_support.rs"] mod source_routes;
#[path="cf8_p08/play.rs"] mod play;
use ironsmith::{CardDefinition, GameState, ObjectId, PlayerId, Target, Zone};
use ironsmith::decision::{LegalAction, compute_legal_actions};
use ironsmith::alternative_cast::CastingMethod;
use ironsmith::mana::ManaSymbol;
const A:PlayerId=PlayerId(0);const B:PlayerId=PlayerId(1);
struct MinimumTargets;
impl ironsmith::decision::DecisionMaker for MinimumTargets {
 fn decide_targets(&mut self,_game:&GameState,ctx:&ironsmith::decisions::context::TargetsContext)->Vec<Target>{ctx.requirements.iter().flat_map(|requirement|requirement.legal_targets.iter().take(requirement.min_targets).copied()).collect()}
 fn decide_options(&mut self,game:&GameState,ctx:&ironsmith::decisions::context::SelectOptionsContext)->Vec<usize>{ironsmith::decision::DecisionMaker::decide_options(&mut ironsmith::decision::SelectFirstDecisionMaker,game,ctx)}
 fn decide_boolean(&mut self,_game:&GameState,_ctx:&ironsmith::decisions::context::BooleanContext)->bool{true}
}
fn fixture()->serde_json::Value {serde_json::from_str(include_str!("../../../fixtures/custom_mechanics/revolution-surface-full-source.json")).unwrap()}
fn card(key:&str)->serde_json::Value {fixture()["mechanics"][0]["representative_cards"].as_array().unwrap().iter().find(|card|card["source_card_key"]==key).unwrap().clone()}
fn fronts(game:&mut GameState,key:&str,route:usize)->CardDefinition {
 let source=card(key);assert_eq!(source["rewrite_status"],"frontend_materialized_unverified","{}",source["name"]);
 let faces=source_routes::linked_definitions(&source).unwrap();
 for pair in &faces {game.register_linked_face_definition(&pair[route]);}
 faces[0][route].clone()
}
fn filler()->CardDefinition {source_routes::definitions(&serde_json::json!({"name":"Other graveyard card","executable_text":"Mana cost: {1}\nType: Artifact"})).unwrap()[0].clone()}
fn fill(game:&mut GameState,count:usize){for _ in 0..count{game.create_object_from_definition(&filler(),A,Zone::Graveyard);}}
fn mana(game:&mut GameState,symbol:ManaSymbol,amount:u32){game.player_mut(A).unwrap().mana_pool.add(symbol,amount);}
fn available(game:&GameState,donor:ObjectId)->Vec<LegalAction>{compute_legal_actions(game,A).unwrap().into_iter().filter(|action|matches!(action,LegalAction::CastSpell{spell_id,from_zone:Zone::Graveyard,..}if *spell_id==donor)).collect()}
fn announce<D:ironsmith::decision::DecisionMaker>(game:&mut GameState,action:LegalAction,dm:&mut D)->ObjectId {
 use ironsmith::game_loop::{PriorityLoopState,PriorityResponse,apply_priority_response_with_dm,apply_decision_context_with_dm};
 let mut state=PriorityLoopState::new(3);let mut queue=ironsmith::triggers::TriggerQueue::new();
 let mut progress=apply_priority_response_with_dm(game,&mut queue,&mut state,&PriorityResponse::PriorityAction(action),dm).unwrap();
 for _ in 0..64{if !state.has_pending_action(){return game.stack.iter().find(|entry|!entry.is_ability).expect("announced spell").object_id;}let ironsmith::GameProgress::NeedsDecisionCtx(ctx)=progress else{panic!("{progress:?}")};progress=apply_decision_context_with_dm(game,&mut queue,&mut state,&ctx,dm).unwrap();}panic!("announcement incomplete")
}
fn settle(game:&mut GameState,dm:&mut dyn ironsmith::decision::DecisionMaker){let mut queue=ironsmith::triggers::TriggerQueue::new();for _ in 0..64{ironsmith::game_loop::drain_pending_trigger_events_with_dm(game,&mut queue,dm).unwrap();ironsmith::game_loop::put_triggers_on_stack_with_dm(game,&mut queue,dm).unwrap();if game.stack.is_empty(){return}ironsmith::game_loop::resolve_stack_entry_with(game,dm).unwrap().expect_complete();}panic!("stack did not settle")}
fn move_to(game:&mut GameState,id:ObjectId,zone:Zone)->ObjectId{let stable=game.object(id).unwrap().stable_id;play::apply(game,id,ironsmith::Effect::new(ironsmith::effects::MoveToZoneEffect::new(ironsmith::target::ChooseSpec::SpecificObject(id),zone,false)));game.find_object_by_stable_id(stable).unwrap()}
