//! Complete source equations, strict independent routes; no excluded Lucid augmentation.
mod custom_final_next_wave_support;
use ironsmith::{CardDefinition,GameState,PlayerId,Zone};
use ironsmith::decision::{DecisionMaker,LegalAction,SelectFirstDecisionMaker,compute_legal_actions};
use serde_json::Value;use std::collections::BTreeSet;
const A:PlayerId=PlayerId(0);
fn fixture()->Value {serde_json::from_str(include_str!("../../../fixtures/custom_mechanics/msem-tail-seven-complete-sources.json")).unwrap()}
fn source(key:&str)->Value {fixture()["mechanics"].as_array().unwrap().iter().flat_map(|r|r["representative_cards"].as_array().unwrap()).find(|c|c["source_card_key"]==key).unwrap().clone()}
fn definitions(key:&str)->[CardDefinition;2]{custom_final_next_wave_support::definitions(&source(key)).unwrap_or_else(|error|panic!("{key}: {error}"))}
fn announce(game:&mut GameState,action:LegalAction){
 let mut queue=ironsmith::triggers::TriggerQueue::new();let mut state=ironsmith::game_loop::PriorityLoopState::new(2);let mut dm=SelectFirstDecisionMaker;
 let mut progress=ironsmith::game_loop::apply_priority_response_with_dm(game,&mut queue,&mut state,&ironsmith::game_loop::PriorityResponse::PriorityAction(action),&mut dm).unwrap();
 for _ in 0..96{if !state.has_pending_action(){ironsmith::game_loop::drain_pending_trigger_events_with_dm(game,&mut queue,&mut dm).unwrap();ironsmith::game_loop::put_triggers_on_stack_with_dm(game,&mut queue,&mut dm).unwrap();return}let ironsmith::GameProgress::NeedsDecisionCtx(ctx)=progress else{panic!("{progress:?}")};progress=ironsmith::game_loop::apply_decision_context_with_dm(game,&mut queue,&mut state,&ctx,&mut dm).unwrap();}panic!("unfinished cast")
}
#[test]
fn actual_sylph_multitude_is_one_alternative_total_price_and_only_paid_cast_has_copy_trigger(){
 for definition in definitions("Sylph of the Tugae_BLR"){for alternative in [false,true]{
  let mut game=GameState::new(vec!["A".into(),"B".into()],20);game.turn.phase=ironsmith::game_state::Phase::FirstMain;game.turn.step=None;game.turn.active_player=A;game.turn.priority_player=Some(A);
  let source=game.create_object_from_definition(&definition,A,Zone::Hand);game.player_mut(A).unwrap().mana_pool.add(ironsmith::mana::ManaSymbol::White,1);game.player_mut(A).unwrap().mana_pool.add(ironsmith::mana::ManaSymbol::Colorless,5);
  let action=compute_legal_actions(&game,A).unwrap().into_iter().find(|action|matches!(action,LegalAction::CastSpell{spell_id,casting_method,..}if *spell_id==source&&matches!(casting_method,ironsmith::alternative_cast::CastingMethod::Alternative(_))==alternative)).unwrap();announce(&mut game,action);
  assert_eq!(game.player(A).unwrap().mana_pool.total(),if alternative{0}else{3},"printed3 versus alternative6, not printed plus additional6");
  assert_eq!(game.stack.len(),if alternative{2}else{1});
  while !game.stack.is_empty(){ironsmith::game_loop::resolve_stack_entry_with(&mut game,&mut SelectFirstDecisionMaker).unwrap().expect_complete();}
  let creatures=game.battlefield.iter().filter(|id|game.object(**id).unwrap().card_types.contains(&ironsmith::CardType::Creature)).collect::<Vec<_>>();assert_eq!(creatures.len(),if alternative{2}else{1});
  assert_eq!(creatures.iter().filter(|id|game.object(***id).unwrap().kind==ironsmith::object::ObjectKind::Token).count(),usize::from(alternative));
  for id in creatures{assert!(game.object(*id).unwrap().has_static_ability_id(ironsmith::static_abilities::StaticAbilityId::Vigilance));}
 }}
}
struct Choice(usize);impl DecisionMaker for Choice{fn decide_options(&mut self,_:&GameState,ctx:&ironsmith::decisions::context::SelectOptionsContext)->Vec<usize>{ctx.options.iter().find(|o|o.legal&&o.index==self.0).or_else(||ctx.options.iter().find(|o|o.legal)).map(|o|vec![o.index]).unwrap_or_default()}}
