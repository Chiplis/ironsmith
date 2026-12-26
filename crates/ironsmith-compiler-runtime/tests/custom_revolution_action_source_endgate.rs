//! Exact physical scope, independent strict native/artifact routes and actual source programs.
#[path="custom_final_next_wave_support.rs"] mod source_support;
#[path="cf8_p08/play.rs"] mod play;
use ironsmith::{CardDefinition,PlayerId,Zone};
use ironsmith::effects::{EffectContext,execute_effect};
use ironsmith::decision::{compute_legal_actions,LegalAction};
const A:PlayerId=PlayerId(0);const B:PlayerId=PlayerId(1);
fn fixture()->serde_json::Value {serde_json::from_str(include_str!("../../../fixtures/custom_mechanics/revolution-actions-source-endgate.json")).unwrap()}
fn routes(name:&str)->[CardDefinition;2] {
 let fixture=fixture();let card=fixture["mechanics"].as_array().unwrap().iter().flat_map(|row|row["representative_cards"].as_array().unwrap()).find(|card|card["name"]==name).unwrap();
 source_support::definitions(card).unwrap_or_else(|error|panic!("{name}: {error}"))
}
fn ordinary(name:&str,text:&str)->CardDefinition {source_support::definitions(&serde_json::json!({"name":name,"executable_text":text})).unwrap()[0].clone()}
#[test]
fn actual_gato_dare_pays_its_activation_and_preserves_other_characteristics_until_cleanup() {
 for definition in routes("Gato Vigilante") {
  let mut game=play::game();let source=game.create_object_from_definition(&definition,A,Zone::Battlefield);let before=game.current_characteristics(source).unwrap();
  let old_power=game.calculated_power(source);let old_subtypes=before.subtypes.clone();
  play::give_mana(&mut game,A,ironsmith::mana::ManaSymbol::White,1);play::give_mana(&mut game,A,ironsmith::mana::ManaSymbol::Colorless,1);
  play::activate(&mut game,source,play::activated_at(&definition,0),&mut play::Script::default());assert_eq!(game.player(A).unwrap().mana_pool.total(),0);
  play::resolve_all(&mut game,&mut play::Script::default());
  let view=game.current_characteristics(source).unwrap();assert!(view.supertypes.contains(&ironsmith::types::Supertype::Legendary));assert!(view.subtypes.contains(&ironsmith::types::Subtype::Rebel));
  assert!(old_subtypes.iter().all(|kind|view.subtypes.contains(kind)));assert_eq!(game.calculated_power(source),Some(4));assert_eq!(game.calculated_toughness(source),Some(4));
  ironsmith::turn::execute_cleanup_step(&mut game);assert_eq!(game.calculated_power(source),old_power);assert!(!game.current_characteristics(source).unwrap().subtypes.contains(&ironsmith::types::Subtype::Rebel));
 }
}
#[test]
fn actual_uiki_flow_uses_native_creature_taps_only_for_generic_mana() {
 for definition in routes("Uiki Initiate") {for white in [false,true] {
  let mut game=play::game();let source=game.create_object_from_definition(&definition,A,Zone::Battlefield);
  let body=ordinary("Tapper","Type: Creature\nPower/Toughness: 1/1");let own=game.create_object_from_definition(&body,A,Zone::Battlefield);
  let opposing=game.create_object_from_definition(&body,B,Zone::Battlefield);
  if white{play::give_mana(&mut game,A,ironsmith::mana::ManaSymbol::White,1);}
  let index=play::activated_at(&definition,0);let action=LegalAction::ActivateAbility{source,ability_index:index};
  assert_eq!(compute_legal_actions(&game,A).unwrap().contains(&action),white,"creature tap cannot pay white");
  if !white {continue;}
  play::activate(&mut game,source,index,&mut play::Script::default());
  assert!(game.is_tapped(source));assert!(game.is_tapped(own));assert!(!game.is_tapped(opposing));assert_eq!(game.player(A).unwrap().mana_pool.total(),0);
  play::resolve_all(&mut game,&mut play::Script::default());assert_eq!(game.calculated_power(source),Some(4));assert_eq!(game.calculated_toughness(source),Some(4));
 }}
}
#[test]
fn actual_crystal_lion_chooses_counter_or_treasure_without_targeting() {
 for definition in routes("Crystal Lion") {for decline in [false,true] {
  let mut game=play::game();let source=game.create_object_from_definition(&definition,A,Zone::Battlefield);
  let trigger=definition.abilities.iter().find_map(|ability|match &ability.kind {ironsmith::ability::AbilityKind::Triggered(trigger)=>Some(trigger),_=>None}).unwrap();
  let mut dm=play::Script{decline,..Default::default()};let mut ctx=EffectContext::new(source,A,&mut dm);
  for effect in trigger.effects.all_effects(){execute_effect(&mut game,effect,&mut ctx).unwrap();}
  assert_eq!(game.counter_count(source,ironsmith::CounterType::PlusOnePlusOne),u32::from(!decline));
  assert_eq!(game.battlefield.iter().filter(|id|game.object(**id).unwrap().name.as_ref()=="Treasure Token").count(),usize::from(decline));
 }}
}
#[test]
fn actual_voidform_source_exile_cost_preserves_both_crystallize_actions_and_mill_sibling() {
 for definition in routes("Voidform Stonekin") {
  let mut game=play::game();let source=game.create_object_from_definition(&definition,A,Zone::Graveyard);let stable=game.object(source).unwrap().stable_id;
  for _ in 0..3 {game.create_object_from_definition(&ordinary("Mill witness","Type: Artifact"),A,Zone::Library);}
  play::give_mana(&mut game,A,ironsmith::mana::ManaSymbol::Black,1);play::give_mana(&mut game,A,ironsmith::mana::ManaSymbol::Colorless,3);
  play::activate(&mut game,source,play::activated_at(&definition,0),&mut play::Script{decline:true,..Default::default()});
  assert_eq!(game.object(game.find_object_by_stable_id(stable).unwrap()).unwrap().zone,Zone::Exile);assert_eq!(game.player(A).unwrap().mana_pool.total(),0);
  play::resolve_all(&mut game,&mut play::Script{decline:true,..Default::default()});
  assert_eq!(game.battlefield.iter().filter(|id|game.object(**id).unwrap().name.as_ref()=="Treasure Token").count(),2);
  assert_eq!(game.player(A).unwrap().graveyard.len(),2);assert_eq!(game.player(A).unwrap().library.len(),1);
 }
}
