//! Exact source through independent direct/artifact routes; parent owns execution.
#[path="custom_final_next_wave_support.rs"] mod source_routes;
use ironsmith::{GameState,PlayerId,Zone};
use ironsmith::decision::{LegalAction,SelectFirstDecisionMaker,compute_legal_actions};
use ironsmith::special_actions::{SpecialAction,can_perform_check,perform};
use ironsmith::ability::AbilityKind;
use ironsmith::mana::ManaSymbol;
const A:PlayerId=PlayerId(0);const B:PlayerId=PlayerId(1);
fn source()->serde_json::Value {
 let fixture:serde_json::Value=serde_json::from_str(include_str!("../../../fixtures/custom_mechanics/msem-premonition-full-source.json")).unwrap();
 let card=fixture["mechanics"][0]["representative_cards"][0].clone();
 assert_eq!(card["source_card_key"],"Cultish Sorcerer_MSY");card
}
fn ready()->GameState {let mut game=GameState::new(vec!["A".into(),"B".into()],20);game.turn.active_player=A;game.turn.priority_player=Some(A);game.turn.phase=ironsmith::game_state::Phase::FirstMain;game.turn.step=None;game}
fn settle(game:&mut GameState) {
 let mut queue=ironsmith::triggers::TriggerQueue::new();let mut dm=SelectFirstDecisionMaker;
 for _ in 0..32 {ironsmith::game_loop::drain_pending_trigger_events_with_dm(game,&mut queue,&mut dm).unwrap();ironsmith::game_loop::put_triggers_on_stack_with_dm(game,&mut queue,&mut dm).unwrap();if game.stack.is_empty(){return;}ironsmith::game_loop::resolve_stack_entry_with(game,&mut dm).unwrap().expect_complete();}
 panic!("entry trigger resolution did not settle");
}
fn can_cast(game:&GameState,id:ironsmith::ObjectId)->bool {compute_legal_actions(game,A).unwrap().iter().any(|action|matches!(action,LegalAction::CastSpell{spell_id,..}if *spell_id==id))}
