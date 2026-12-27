//! Candidate exact Way source tests; materialize overlay through the frontend
//! after integrating iteration/action readers before registering this target.
use ironsmith::{GameState, PlayerId, Zone};
use ironsmith::decision::DecisionMaker;
use std::collections::VecDeque;
const A:PlayerId=PlayerId(0);const B:PlayerId=PlayerId(1);
#[path="custom_final_next_wave_support.rs"] mod optional_foreach_source_routes;
#[test]
fn generic_bounded_foreach_asks_independently_and_keeps_the_whole_optional_body(){
 let input=serde_json::json!({"name":"Independent optional body","executable_text":"Type: Sorcery\nFor each creature you control, you may do the following: [You gain 1 life; You gain 2 life]. You gain 4 life."});
 struct IndependentChoices{answers:VecDeque<bool>,prompts:usize}
 impl DecisionMaker for IndependentChoices{
  fn decide_boolean(&mut self,_:&GameState,ctx:&ironsmith::decisions::context::BooleanContext)->bool{assert_eq!(ctx.player,A);self.prompts+=1;self.answers.pop_front().expect("one decision per own subject")}
 }
 for definition in optional_foreach_source_routes::definitions(&input).unwrap(){
  let mut game=GameState::new(vec!["A".into(),"B".into()],20);let body=ironsmith_compiler_runtime::compile_to_runtime_definition("Ordinary subject","Type: Creature\nPower/Toughness: 1/1",false).unwrap();
  game.create_object_from_definition(&body,A,Zone::Battlefield);game.create_object_from_definition(&body,A,Zone::Battlefield);game.create_object_from_definition(&body,B,Zone::Battlefield);
  let source=game.create_object_from_definition(&definition,A,Zone::Stack);let mut dm=IndependentChoices{answers:vec![false,true].into(),prompts:0};
  ironsmith::effects::execute_effect(&mut game,&ironsmith::Effect::new(ironsmith::effects::SequenceEffect::new(definition.spell_effect.as_ref().unwrap().all_effects_owned())),&mut ironsmith::effects::EffectContext::new_default(source,A).with_decision_maker(&mut dm)).unwrap();
  assert_eq!(dm.prompts,2);assert!(dm.answers.is_empty());assert_eq!(game.player(A).unwrap().life,27,"declined subject does neither body statement; accepted subject does both; tail executes once");assert_eq!(game.player(B).unwrap().life,20);
 }
}

#[test]
fn malformed_optional_foreach_header_cannot_be_losslessly_admitted_by_another_owner(){
 for body in ["For each creature you control, you may do following: [You gain 1 life]","For each creature you control, you might do the following: [You gain 1 life]"]{
  let input=serde_json::json!({"name":"Invalid optional iteration","executable_text":format!("Type: Sorcery\n{body}")});
  assert!(optional_foreach_source_routes::definitions(&input).is_err(),"{body}");
 }
}
