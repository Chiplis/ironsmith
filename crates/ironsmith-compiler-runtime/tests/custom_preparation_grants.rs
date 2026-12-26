//! Exact Reytali source grant uses an acquired grant receipt through payment.
use ironsmith::{CardDefinition,GameState,ObjectId,Zone};
use ironsmith::decision::{compute_legal_actions,LegalAction,SelectFirstDecisionMaker,DecisionMaker};
use ironsmith::special_actions::{SpecialAction,perform,can_perform_check};
use ironsmith::mana::ManaSymbol;
#[path="cf8_p08/support.rs"] mod support;
#[path="cf8_p08/play.rs"] mod play;
fn providers()->[CardDefinition;2]{
 let fixture:serde_json::Value=serde_json::from_str(include_str!("../../../fixtures/custom_mechanics/msem-orchestrate-next.json")).unwrap();
 let card=fixture["mechanics"].as_array().unwrap().iter().flat_map(|row|row["representative_cards"].as_array().unwrap()).find(|card|card["source_card_key"].as_str().is_some_and(|key|key.contains("Reytali"))).unwrap();
 support::definitions(card["name"].as_str().unwrap(),card["executable_faces"][0]["executable_text"].as_str().unwrap())
}
fn spell()->CardDefinition{support::definitions("Preparation recipient","Mana cost: {2}{R}\nType: Instant\nYou gain 1 life.")[0].clone()}
fn granted_action(game:&GameState,card:ObjectId,provider:ObjectId)->SpecialAction{
 let grants=game.effect_store.grant_registry.granted_alternative_casts_for_card(game,card,Zone::Hand,play::A);
 let (index,grant)=grants.iter().enumerate().find(|(_,grant)|grant.source_id==provider&&grant.method.exile_preparation().is_some()).unwrap();
 SpecialAction::PrepareGrantedExile{card_id:card,grant:ironsmith::alternative_cast::GrantSelection{identity:grant.permission_identity.clone().unwrap(),source:provider,index},preparation:grant.method.exile_preparation().unwrap().clone()}
}
fn own_resolution(game:&mut GameState)->ironsmith::triggers::TriggerEvent{
 let def=support::definitions("Successful spell","Type: Instant\nYou gain 1 life.")[0].clone();let id=game.create_object_from_definition(&def,play::A,Zone::Stack);
 let snapshot=ironsmith::snapshot::ObjectSnapshot::from_object(game.object(id).unwrap(),game);
 ironsmith::triggers::TriggerEvent::new_with_provenance(ironsmith::events::spells::SpellResolvedEvent::new(id,play::A,snapshot),Default::default())
}
struct SacrificeProvider{mana_source:ObjectId,used:bool,cancel:bool}
impl DecisionMaker for SacrificeProvider{
 fn decide_mana_payment(&mut self,_game:&GameState,ctx:&ironsmith::decisions::context::ManaPaymentContext)->ironsmith::mana_payment::ManaPaymentResponse{
  if !self.used {self.used=true;return ironsmith::mana_payment::ManaPaymentResponse::Activate{source:self.mana_source,ability_index:0};}
  if self.cancel {ironsmith::mana_payment::ManaPaymentResponse::Cancel}else{ironsmith::mana_payment::ManaPaymentResponse::Confirm{plan_id:ctx.plan.id,request_hash:ctx.plan.request_hash}}
 }
}
