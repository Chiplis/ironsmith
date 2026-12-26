//! Actual source clauses plus independent initial-state and trigger-provider negatives.
#[path="custom_final_next_wave_support.rs"] mod support;
use ironsmith::{GameState,CardDefinition,PlayerId,ObjectId,Zone,Effect};
use ironsmith::effects::{execute_effect,EffectContext};
use ironsmith::effect::{Restriction,Until};
const A:PlayerId=PlayerId(0);const B:PlayerId=PlayerId(1);
const FIND:&str="This turn, players can't search libraries, bring cards from outside the game into game zones, or move cards that began the game face down in the command zone out of the command zone. (An unlocked puzzlebox cannot be unlocked again.)\nDraw a card.";
fn routes(name:&str,text:&str)->[CardDefinition;2]{support::definitions(&serde_json::json!({"name":name,"executable_text":text})).unwrap()}
fn blank()->CardDefinition{ironsmith_compiler_runtime::compile_to_runtime_definition("Ordinary witness","Type: Creature — Fox\nPower/Toughness: 2/2",false).unwrap()}
fn prohibit(game:&mut GameState,source:ObjectId){execute_effect(game,&Effect::cant_until(Restriction::MoveBetweenZones{from:Zone::Command,to:None,initial_state:Some((Zone::Command,true)),cards_only:true},Until::EndOfTurn),&mut EffectContext::new_default(source,A)).unwrap();}
#[test]
fn initial_facts_are_not_current_face_state_or_a_later_command_arrival(){
 let mut game=GameState::new(vec!["A".into(),"B".into()],20);let d=blank();
 let started_down=game.create_object_from_definition(&d,A,Zone::Command);assert!(game.set_face_down(started_down));
 let started_up=game.create_object_from_definition(&d,B,Zone::Command);
 let late=game.create_object_from_definition(&d,B,Zone::Hand);
 game.capture_game_start_object_states();
 game.set_face_up(started_down).unwrap();game.set_face_down(started_up);
 let late=game.move_object_by_effect(late,Zone::Command).unwrap();game.set_face_down(late);
 // Repeating the boundary cannot turn a late arrival into a game-start fact.
 game.capture_game_start_object_states();prohibit(&mut game,started_down);
 assert!(game.move_object_by_effect(started_down,Zone::Hand).is_none());
 assert_eq!(game.object(started_down).unwrap().zone,Zone::Command);
 assert!(game.move_object_by_effect(started_up,Zone::Hand).is_some());
 assert!(game.move_object_by_effect(late,Zone::Hand).is_some());
 game.turn.turn_number+=1;game.update_cant_effects();
 assert!(game.move_object_by_effect(started_down,Zone::Hand).is_some());
}
#[test]
fn immutable_initial_fact_survives_incarnations_and_missing_proof_fails_visibly(){
 let mut game=GameState::new(vec!["A".into(),"B".into()],20);let d=blank();let id=game.create_object_from_definition(&d,A,Zone::Command);game.set_face_down(id);
 let restriction=Effect::cant_until(Restriction::MoveBetweenZones{from:Zone::Command,to:None,initial_state:Some((Zone::Command,true)),cards_only:true},Until::EndOfTurn);
 assert!(matches!(execute_effect(&mut game,&restriction,&mut EffectContext::new_default(id,A)),Err(ironsmith::effects::ExecutionError::IncompleteEvidence(_))));
 game.capture_game_start_object_states();let hand=game.move_object_by_effect(id,Zone::Hand).unwrap();let returned=game.move_object_by_effect(hand,Zone::Command).unwrap();assert_ne!(id,returned);
 prohibit(&mut game,returned);assert!(game.move_object_by_effect(returned,Zone::Graveyard).is_none());
}
#[test]
fn card_scoped_rule_does_not_forbid_virtual_copy_or_token_but_object_scoped_rule_can() {
 let mut game=GameState::new(vec!["A".into(),"B".into()],20);let d=blank();
 let card=game.create_object_from_definition(&d,A,Zone::Graveyard);
 let copy=game.create_object_from_definition(&d,A,Zone::Graveyard);
 game.object_mut(copy).unwrap().kind=ironsmith::object::ObjectKind::SpellCopy;
 let token=game.create_object_from_definition(&d,A,Zone::Graveyard);
 game.object_mut(token).unwrap().kind=ironsmith::object::ObjectKind::Token;
 let effect=Effect::cant_until(Restriction::MoveBetweenZones{from:Zone::Graveyard,to:None,initial_state:None,cards_only:true},Until::EndOfTurn);
 execute_effect(&mut game,&effect,&mut EffectContext::new_default(card,A)).unwrap();
 assert!(game.zone_move_is_prohibited(card,Zone::Hand));
 assert!(!game.zone_move_is_prohibited(copy,Zone::Hand));
 assert!(!game.zone_move_is_prohibited(token,Zone::Hand));
 let effect=Effect::cant_until(Restriction::MoveBetweenZones{from:Zone::Graveyard,to:None,initial_state:None,cards_only:false},Until::EndOfTurn);
 execute_effect(&mut game,&effect,&mut EffectContext::new_default(card,A)).unwrap();
 assert!(game.zone_move_is_prohibited(copy,Zone::Hand));
 assert!(game.zone_move_is_prohibited(token,Zone::Hand));
}
