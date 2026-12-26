//! Complete Cache source cohort and independent linked-token behavior.
mod custom_final_next_wave_support;
use ironsmith::{CardDefinition,Effect,GameState,ObjectId,PlayerId,Zone};
use ironsmith::decision::{DecisionMaker,LegalAction,SelectFirstDecisionMaker,compute_legal_actions};
use ironsmith::effects::{EffectContext,execute_effect};
use ironsmith::game_loop::{PriorityLoopState,PriorityResponse,apply_priority_response_with_dm,apply_decision_context_with_dm,resolve_stack_entry_with};
const A:PlayerId=PlayerId(0);const B:PlayerId=PlayerId(1);
fn fixture()->serde_json::Value{serde_json::from_str(include_str!("../../../fixtures/custom_mechanics/revolution-cache-linked.json")).unwrap()}
fn definitions(name:&str)->[CardDefinition;2]{let f=fixture();let source=f["mechanics"].as_array().unwrap().iter().flat_map(|m|m["representative_cards"].as_array().unwrap()).find(|c|c["name"]==name).unwrap();custom_final_next_wave_support::linked_definitions(source).unwrap().remove(0)}
fn ordinary(name:&str,text:&str)->CardDefinition{ironsmith_compiler_runtime::compile_to_runtime_definition(name,text,false).unwrap()}
fn game()->GameState{let mut g=GameState::new(vec!["A".into(),"B".into()],20);g.turn.active_player=A;g.turn.priority_player=Some(A);g.turn.phase=ironsmith::game_state::Phase::FirstMain;g.turn.step=None;g}
struct Choices{all:bool}
impl DecisionMaker for Choices{
 fn decide_boolean(&mut self,_:&GameState,_:&ironsmith::decisions::context::BooleanContext)->bool{true}
 fn decide_objects(&mut self,_:&GameState,c:&ironsmith::decisions::context::SelectObjectsContext)->Vec<ObjectId>{let n=if self.all{c.max.unwrap_or(c.candidates.len())}else{c.min};c.candidates.iter().filter(|c|c.legal).take(n).map(|c|c.id).collect()}
}
fn flush(game:&mut GameState,dm:&mut impl DecisionMaker)->usize{let mut q=ironsmith::triggers::TriggerQueue::new();ironsmith::game_loop::drain_pending_trigger_events_with_dm(game,&mut q,dm).unwrap();let n=q.entries.len();ironsmith::game_loop::put_triggers_on_stack_with_dm(game,&mut q,dm).unwrap();n}
fn enter(game:&mut GameState,definition:&CardDefinition,dm:&mut impl DecisionMaker)->ObjectId{let hand=game.create_object_from_definition(definition,A,Zone::Hand);let stable=game.object(hand).unwrap().stable_id;let outcome=execute_effect(game,&Effect::new(ironsmith::effects::MoveToZoneEffect::new(ironsmith::target::ChooseSpec::SpecificObject(hand),Zone::Battlefield,false)),&mut EffectContext::new_default(hand,A)).unwrap();for event in outcome.events{game.queue_trigger_event(Default::default(),event);}assert_eq!(flush(game,dm),1);resolve_stack_entry_with(game,dm).unwrap().expect_complete();game.find_object_by_stable_id(stable).unwrap()}
fn memories(game:&GameState)->Vec<ObjectId>{game.battlefield.iter().copied().filter(|id|game.object(*id).unwrap().name=="Memory").collect()}
fn act(game:&mut GameState,action:LegalAction){let mut q=ironsmith::triggers::TriggerQueue::new();let mut state=PriorityLoopState::new(2);let mut dm=SelectFirstDecisionMaker;let mut progress=apply_priority_response_with_dm(game,&mut q,&mut state,&PriorityResponse::PriorityAction(action),&mut dm).unwrap();for _ in 0..64{if !state.has_pending_action(){break;}let ironsmith::GameProgress::NeedsDecisionCtx(context)=progress else{panic!("{progress:?}");};progress=apply_decision_context_with_dm(game,&mut q,&mut state,&context,&mut dm).unwrap();}assert!(!state.has_pending_action());if !q.entries.is_empty(){ironsmith::game_loop::put_triggers_on_stack_with_dm(game,&mut q,&mut dm).unwrap();}}
#[test]
fn several_created_sources_independently_supply_controller_inspection(){
 let mut g=GameState::new(vec!["A".into(),"B".into(),"C".into()],20);let c=PlayerId(2);let definition=ordinary("Inspection host","Type: Artifact");let first=g.create_object_from_definition(&definition,A,Zone::Battlefield);let second=g.create_object_from_definition(&definition,A,Zone::Battlefield);let card=g.create_object_from_definition(&definition,A,Zone::Exile);g.set_face_down(card);
 for source in [first,second]{execute_effect(&mut g,&Effect::new(ironsmith_core::GrantExileControllerInspectionEffect{target:ironsmith::target::ChooseSpec::SpecificObject(card),sources:ironsmith::target::ChooseSpec::SpecificObject(source)}),&mut EffectContext::new_default(source,A)).unwrap();}
 for (source,player) in [(first,B),(second,c)]{execute_effect(&mut g,&Effect::new(ironsmith::effects::GainControlEffect::permanent(ironsmith::target::ChooseSpec::SpecificObject(source))),&mut EffectContext::new_default(source,player)).unwrap();g.refresh_continuous_state().unwrap();assert!(g.can_player_look_at_face_down_exiled_card(card,player));}
 assert!(g.can_player_look_at_face_down_exiled_card(card,A));let hand=g.move_object(card,Zone::Hand,ironsmith::events::EventCause::effect()).unwrap();let returned=g.move_object(hand,Zone::Exile,ironsmith::events::EventCause::effect()).unwrap();g.set_face_down(returned);assert!(!g.can_player_look_at_face_down_exiled_card(returned,B));assert!(!g.can_player_look_at_face_down_exiled_card(returned,c));
}

#[test]
fn token_with_its_own_exile_family_cannot_borrow_its_creators_unrelated_card(){
 let raw:Vec<serde_json::Value>=serde_json::from_str(include_str!("../../../fixtures/linked_exile_static_permissions.json.fixture")).unwrap();let oracle=raw.iter().find(|row|row["name"]=="Bane Alley Broker").unwrap()["oracle_text"].as_str().unwrap().replace("Bane Alley Broker","Observer");
 let input=serde_json::json!({"name":"Creator","executable_text":"Type: Sorcery\nExile the top card of your library. Create a 2/2 colorless creature token named Observer.","custom_token_definitions":[{"name":"Observer","token":true,"executable_text":format!("Type: Creature — Human Rogue\nPower/Toughness: 2/2\n{oracle}")}]});
 for definition in custom_final_next_wave_support::definitions(&input).unwrap(){
  let mut g=game();let payload=ordinary("Unrelated exile","Type: Instant\nYou gain 1 life.");g.create_object_from_definition(&payload,A,Zone::Library);let source=g.create_object_from_definition(&definition,A,Zone::Stack);let mut ctx=EffectContext::new_default(source,A);for effect in definition.spell_effect.as_ref().unwrap().all_effects(){execute_effect(&mut g,effect,&mut ctx).unwrap();}drop(ctx);let token=*g.battlefield.iter().find(|id|g.object(**id).unwrap().name=="Observer").unwrap();assert_eq!(g.get_exiled_with_source_links(source).len(),1);assert!(g.get_exiled_with_source_links(token).is_empty(),"an internal token producer must retain its own acquisition");
  assert!(g.object(token).unwrap().abilities.iter().any(|ability|matches!(&ability.kind,ironsmith::ability::AbilityKind::Static(ability)if ability.source_exiled_inspection_pair().flatten().is_some())));
 }
}
