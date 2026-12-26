//! Complete source inventory and preparation-price scenarios; parent owns execution.
#[path="custom_final_next_wave_support.rs"] mod source_routes;
use ironsmith::{GameState,PlayerId,Zone};
use ironsmith::decision::{LegalAction,SelectFirstDecisionMaker,compute_legal_actions};
use ironsmith::special_actions::{can_perform_check,perform};
use ironsmith::mana::ManaSymbol;
const A:PlayerId=PlayerId(0);
fn fixture()->serde_json::Value {serde_json::from_str(include_str!("../../../fixtures/custom_mechanics/msem-orchestrate-full-19.json")).unwrap()}
fn card(name:&str)->serde_json::Value {fixture()["mechanics"][0]["representative_cards"].as_array().unwrap().iter().find(|card|card["name"]==name).unwrap().clone()}
fn ready()->GameState {let mut g=GameState::new(vec!["A".into(),"B".into()],20);g.turn.active_player=A;g.turn.priority_player=Some(A);g.turn.phase=ironsmith::game_state::Phase::FirstMain;g}
fn offered(game:&GameState,source:ironsmith::ObjectId)->Option<ironsmith::special_actions::SpecialAction> {
 compute_legal_actions(game,A).unwrap().into_iter().find_map(|action|match action {LegalAction::SpecialAction(action @ ironsmith::special_actions::SpecialAction::PrepareExile{card_id,..}) if card_id==source=>Some(action),_=>None})
}
