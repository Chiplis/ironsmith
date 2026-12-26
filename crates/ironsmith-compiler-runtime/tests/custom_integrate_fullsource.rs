//! All immutable Revolution Integrate sources, admitted through actual frontend metadata.
#[path = "custom_final_next_wave_support.rs"] mod support;
#[path = "cf8_p08/support.rs"] mod compiled;
use ironsmith::{Effect, Zone};
use ironsmith::effects::{EffectContext,execute_effect,LinkExiledCardsEffect};
use ironsmith::target::ChooseSpec;
const A: ironsmith::PlayerId = ironsmith::PlayerId::from_index(0);
const B: ironsmith::PlayerId = ironsmith::PlayerId::from_index(1);
fn link(game:&mut ironsmith::GameState,host:ironsmith::ObjectId,card:ironsmith::ObjectId){
 let effect=Effect::new(LinkExiledCardsEffect{cards:ChooseSpec::SpecificObject(card),host:ChooseSpec::SpecificObject(host),relationship:"archive".into()});
 execute_effect(game,&effect,&mut EffectContext::new_default(host,A)).unwrap();
}
#[test]
fn relationships_use_exact_zone_incarnations_and_survive_control_change(){
 for definition in compiled::definitions("Ordinary relationship host","Type: Creature\nPower/Toughness: 1/1\nThis creature gets +1/+1 for each card linked to this permanent under the archive relationship."){
  let mut game=ironsmith::GameState::new(vec!["A".into(),"B".into()],20);
  let host=game.create_object_from_definition(&definition,A,Zone::Battlefield);
  let card=game.create_object_from_definition(&definition,B,Zone::Exile);
  link(&mut game,host,card);link(&mut game,host,card);
  assert_eq!(game.calculated_power(host),Some(2),"same exact association cannot duplicate");
  game.set_current_controller(host,B).unwrap();
  assert_eq!(game.calculated_power(host),Some(2));
  let returned=game.move_object_by_effect(card,Zone::Graveyard).unwrap();
  let reexiled=game.move_object_by_effect(returned,Zone::Exile).unwrap();
  assert_ne!(reexiled,card);assert_eq!(game.calculated_power(host),Some(1));
  link(&mut game,host,reexiled);assert_eq!(game.calculated_power(host),Some(2));
  let absent=game.move_object_by_effect(host,Zone::Exile).unwrap();
  let new_host=game.move_object_by_effect(absent,Zone::Battlefield).unwrap();
  assert_ne!(new_host,host);assert_eq!(game.calculated_power(new_host),Some(1));
 }
}
#[test]
fn a_card_outside_exile_cannot_be_associated(){
 for definition in compiled::definitions("Admission host","Type: Creature\nPower/Toughness: 1/1\nThis creature gets +1/+1 for each card linked to this permanent under the archive relationship."){
  let mut game=ironsmith::GameState::new(vec!["A".into(),"B".into()],20);
  let host=game.create_object_from_definition(&definition,A,Zone::Battlefield);
  let card=game.create_object_from_definition(&definition,A,Zone::Graveyard);
  link(&mut game,host,card);assert_eq!(game.calculated_power(host),Some(1));
 }
}

#[path = "cf8_p08/play.rs"] mod play;
#[test]
fn sacrificed_source_reads_its_last_known_relationship_collection(){
 for definition in compiled::definitions("Sacrificed archive host","Type: Creature\nPower/Toughness: 1/1\n{0}, Sacrifice this creature: You gain 1 life for each card linked to this permanent under the archive relationship."){
  let mut game=play::game();
  let host=game.create_object_from_definition(&definition,A,Zone::Battlefield);
  let member=game.create_object_from_definition(&definition,B,Zone::Exile);
  link(&mut game,host,member);
  let mut dm=play::Script::default();
  play::activate(&mut game,host,play::activated_at(&definition,0),&mut dm);
  assert!(!game.battlefield.contains(&host));
  ironsmith::game_loop::resolve_stack_entry_with(&mut game,&mut dm).unwrap().expect_complete();
  assert_eq!(game.player(A).unwrap().life,21);
 }
}

const CAPTURE_PROGRAM:&str="Type: Sorcery\nPerform the archive action on the top two cards of your library as follows: [Exile the proposed objects. For each card exiled this way, do the following: [You may do the following: [Choose a nonland permanent; Link the iterated card to the chosen permanent under the archive relationship.]]].";
fn actual(name:&str)->[ironsmith::CardDefinition;2]{
 let fixture:serde_json::Value=serde_json::from_str(include_str!("../../../fixtures/custom_mechanics/revolution-integrate-complete.json")).unwrap();
 let card=fixture["mechanics"].as_array().unwrap().iter().flat_map(|row|row["representative_cards"].as_array().unwrap()).find(|card|card["name"]==name).unwrap();
 support::definitions(card).unwrap()
}
