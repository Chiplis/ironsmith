//! Exact physical source admission on independent native and artifact routes.
mod custom_final_next_wave_support;
use ironsmith::{CardDefinition,Effect,GameState,ObjectId,PlayerId,Zone};
use ironsmith::decision::{LegalAction,SelectFirstDecisionMaker,compute_legal_actions};
use ironsmith::effects::{EffectContext,ResolvedTarget,execute_effect};
use serde_json::Value;
use std::collections::BTreeSet;
const A:PlayerId=PlayerId(0); const B:PlayerId=PlayerId(1); const C:PlayerId=PlayerId(2);
fn fixture()->Value {serde_json::from_str(include_str!("../../../fixtures/custom_mechanics/msem-bounty-monument-source-complete.json")).unwrap()}
fn source(key:&str)->Value {fixture()["mechanics"].as_array().unwrap().iter().flat_map(|m|m["representative_cards"].as_array().unwrap()).find(|c|c["source_card_key"]==key).unwrap().clone()}
fn source_routes(key:&str)->Vec<[CardDefinition;2]> {custom_final_next_wave_support::linked_definitions(&source(key)).unwrap_or_else(|error|panic!("{key}: {error}"))}
fn reserve()->CardDefinition {ironsmith_compiler_runtime::compile_to_runtime_definition("Independent reserve","Type: Creature\nPower/Toughness: 2/2",false).unwrap()}
fn flush(game:&mut GameState){let mut queue=ironsmith::triggers::TriggerQueue::new();ironsmith::game_loop::drain_pending_trigger_events_with_dm(game,&mut queue,&mut SelectFirstDecisionMaker).unwrap();ironsmith::game_loop::put_triggers_on_stack_with_dm(game,&mut queue,&mut SelectFirstDecisionMaker).unwrap();while !game.stack.is_empty(){ironsmith::game_loop::resolve_stack_entry_with(game,&mut SelectFirstDecisionMaker).unwrap().expect_complete();}}
fn announce(game:&mut GameState,action:LegalAction){
 let mut queue=ironsmith::triggers::TriggerQueue::new();let mut state=ironsmith::game_loop::PriorityLoopState::new(2);let mut dm=SelectFirstDecisionMaker;
 let mut progress=ironsmith::game_loop::apply_priority_response_with_dm(game,&mut queue,&mut state,&ironsmith::game_loop::PriorityResponse::PriorityAction(action),&mut dm).unwrap();
 for _ in 0..96 {if !state.has_pending_action(){return}let ironsmith::GameProgress::NeedsDecisionCtx(ctx)=progress else{panic!("{progress:?}")};progress=ironsmith::game_loop::apply_decision_context_with_dm(game,&mut queue,&mut state,&ctx,&mut dm).unwrap();}panic!("cast did not finish")
}
fn move_effect(game:&mut GameState,id:ObjectId,to:Zone)->ObjectId {let stable=game.object(id).unwrap().stable_id;execute_effect(game,&Effect::new(ironsmith::effects::MoveToZoneEffect::new(ironsmith::target::ChooseSpec::SpecificObject(id),to,false)),&mut EffectContext::new_default(id,A)).unwrap();game.find_object_by_stable_id(stable).unwrap()}
