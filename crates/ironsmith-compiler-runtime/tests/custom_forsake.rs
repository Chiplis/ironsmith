//! MSEM C702.298/C751: generic preparation and selected characteristic transport.
//! Requires next-wave categories patch and actual frontend materialization.
use ironsmith::{CardDefinition, GameState, ObjectId, Zone};
use ironsmith::decision::{compute_legal_actions, LegalAction, SelectFirstDecisionMaker};
use ironsmith::game_loop::{PriorityLoopState,PriorityResponse,apply_priority_response_with_dm,apply_decision_context_with_dm,resolve_stack_entry_with};
use ironsmith::special_actions::{SpecialAction,can_perform_check,perform};
use ironsmith::mana::ManaSymbol;
use ironsmith::triggers::TriggerQueue;
#[path="cf8_p08/support.rs"] mod support;
#[path="cf8_p08/play.rs"] mod play;

fn definitions(name:&str)->[CardDefinition;2] {
 let fixture:serde_json::Value=serde_json::from_str(include_str!("../../../fixtures/custom_mechanics/msem-forsake.json")).unwrap();
 let card=fixture["mechanics"][0]["representative_cards"].as_array().unwrap().iter().find(|card|card["name"]==name).unwrap();
 support::definitions(name,card["executable_text"].as_str().expect("materialize actual frontend after scratch patch integration"))
}
fn casts(game:&GameState,player:ironsmith::PlayerId,id:ObjectId)->Vec<LegalAction> {
 compute_legal_actions(game,player).unwrap().into_iter().filter(|action|matches!(action,LegalAction::CastSpell{spell_id,..} if *spell_id==id)).collect()
}
fn preparation_action(game:&GameState,id:ObjectId,index:usize)->SpecialAction {
 SpecialAction::PrepareExile{card_id:id,method_index:index,preparation:game.object(id).unwrap().alternative_casts[index].exile_preparation().unwrap().clone()}
}
fn prepare(game:&mut GameState,definition:&CardDefinition)->ObjectId {
 let id=game.create_object_from_definition(definition,play::A,Zone::Hand);
 play::give_mana(game,play::A,ManaSymbol::Colorless,2);
 let action=preparation_action(game,id,0);
 assert!(can_perform_check(&action,game,play::A).is_ok());
 perform(action,game,play::A,&mut SelectFirstDecisionMaker).unwrap();
 let id=*game.exile.last().unwrap();
 assert!(game.is_face_down(id));
 assert!(!game.is_foretold(id),"described preparation does not acquire the official Foretell identity");
 assert!(game.can_player_look_at_face_down_exiled_card(id,play::A));
 assert!(!game.can_player_look_at_face_down_exiled_card(id,play::B));
 assert!(game.stack.is_empty(),"preparation is a no-stack special action");
 assert!(!game.has_foretold_this_turn(play::A),"custom preparation is not a Foretell action");
 assert_eq!(game.player(play::A).unwrap().mana_pool.total(),0);
 assert!(casts(game,play::A,id).is_empty(),"the same turn never supplies the cast");
 id
}
fn later(game:&mut GameState) {
 game.next_turn();game.turn.active_player=play::A;game.turn.priority_player=Some(play::A);
 game.turn.phase=ironsmith::game_state::Phase::FirstMain;game.turn.step=None;
}
fn cast_existing(game:&mut GameState,id:ObjectId)->ObjectId {
 let actions=casts(game,play::A,id);
 assert!(!actions.is_empty());
 assert!(actions.iter().all(|action|matches!(action,LegalAction::CastSpell{casting_method:ironsmith::alternative_cast::CastingMethod::Alternative(_),..})),"the prepared permission supplies its selected method, never a normal cast");
 let mut queue=TriggerQueue::new();let mut state=PriorityLoopState::new(3);let mut dm=play::Script::default();
 let mut progress=apply_priority_response_with_dm(game,&mut queue,&mut state,&PriorityResponse::PriorityAction(actions[0].clone()),&mut dm).unwrap();
 for _ in 0..64 {
  if state.pending_cast.is_none() && state.pending_method_selection.is_none(){break;}
  let ironsmith::GameProgress::NeedsDecisionCtx(ctx)=progress else{panic!("{progress:?}")};
  progress=apply_decision_context_with_dm(game,&mut queue,&mut state,&ctx,&mut dm).unwrap();
 }
 assert!(state.pending_cast.is_none());game.stack.last().unwrap().object_id
}
