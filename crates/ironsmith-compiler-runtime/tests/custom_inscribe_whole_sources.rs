//! Whole operative Inscribe corpus: frozen26 plus additive13, never a representative-only proof.
mod custom_final_next_wave_support;
use ironsmith::{CardDefinition,Effect,GameState,ObjectId,PlayerId,Zone};
use ironsmith::ability::AbilityKind;
use ironsmith::decision::{DecisionMaker,LegalAction,SelectFirstDecisionMaker,compute_legal_actions};
use ironsmith::effects::{EffectContext,execute_effect};
const A:PlayerId=PlayerId(0);const B:PlayerId=PlayerId(1);
fn inputs()->Vec<serde_json::Value>{[("IRONSMITH_INSCRIBE_SOURCE_FIXTURE","msem-inscribe-all-sources-candidate.json"),("IRONSMITH_INSCRIBE_ADDITIONAL_FIXTURE","msem-inscribe-additional-sources.json"),("IRONSMITH_INSCRIBE_OBSERVER_FIXTURE","msem-inscribe-observer-sources.json")].into_iter().map(|(env,name)|{let path=std::env::var(env).unwrap_or_else(|_|format!("{}/../../fixtures/custom_mechanics/{name}",env!("CARGO_MANIFEST_DIR")));serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()}).collect()}
fn definitions(name:&str)->[CardDefinition;2]{let fixtures=inputs();let card=fixtures.iter().flat_map(|f|f["mechanics"].as_array().unwrap()).flat_map(|r|r["representative_cards"].as_array().unwrap()).find(|c|c["name"]==name).unwrap();let mut faces=custom_final_next_wave_support::linked_definitions(card).unwrap();assert_eq!(faces.len(),1);faces.remove(0)}
fn ordinary(name:&str,text:&str)->CardDefinition{ironsmith_compiler_runtime::compile_to_runtime_definition(name,text,false).unwrap()}
fn game()->GameState{let mut g=GameState::new(vec!["A".into(),"B".into()],20);g.turn.active_player=A;g.turn.priority_player=Some(A);g.turn.phase=ironsmith::Phase::FirstMain;g.turn.step=None;g}
struct HostChoice{host:ObjectId}
impl DecisionMaker for HostChoice{
 fn decide_boolean(&mut self,_:&GameState,_:&ironsmith::decisions::context::BooleanContext)->bool{false}
 fn decide_objects(&mut self,g:&GameState,c:&ironsmith::decisions::context::SelectObjectsContext)->Vec<ObjectId>{if c.candidates.iter().any(|candidate|candidate.id==self.host&&candidate.legal){vec![self.host]}else{SelectFirstDecisionMaker.decide_objects(g,c)}}
}
fn announce(g:&mut GameState,source:ObjectId,dm:&mut HostChoice){use ironsmith::game_loop::{PriorityLoopState,PriorityResponse,apply_priority_response_with_dm,apply_decision_context_with_dm};let action=compute_legal_actions(g,A).unwrap().into_iter().find(|a|matches!(a,LegalAction::ActivateAbility{source:id,..}if *id==source)).expect("actual source's inscribe activation");let mut q=ironsmith::triggers::TriggerQueue::new();let mut state=PriorityLoopState::new(2);let mut progress=apply_priority_response_with_dm(g,&mut q,&mut state,&PriorityResponse::PriorityAction(action),dm).unwrap();for _ in 0..64{if !state.has_pending_action(){break;}let ironsmith::GameProgress::NeedsDecisionCtx(context)=progress else{panic!("{progress:?}");};progress=apply_decision_context_with_dm(g,&mut q,&mut state,&context,dm).unwrap();}assert!(!state.has_pending_action());}
fn activate(g:&mut GameState,source:ObjectId,dm:&mut HostChoice){announce(g,source,dm);ironsmith::game_loop::resolve_stack_entry_with(g,dm).unwrap().expect_complete();}
fn move_to(g:&mut GameState,id:ObjectId,zone:Zone)->ObjectId{let stable=g.object(id).unwrap().stable_id;execute_effect(g,&Effect::new(ironsmith::effects::MoveToZoneEffect::new(ironsmith::target::ChooseSpec::SpecificObject(id),zone,false)),&mut EffectContext::new_default(id,A)).unwrap();g.find_object_by_stable_id(stable).unwrap()}
fn has(g:&GameState,source:ObjectId,id:ironsmith::static_abilities::StaticAbilityId)->bool{g.current_abilities(source).unwrap_or_default().iter().any(|a|matches!(&a.kind,AbilityKind::Static(a)if a.id()==id))}
