//! Exact source-owned copy substitution, independent native and artifact routes.
mod custom_final_next_wave_support;
use ironsmith::{CardDefinition,GameState,ObjectId,PlayerId,Zone};
use ironsmith::decision::{SelectFirstDecisionMaker,LegalAction};
use ironsmith::effects::{EffectContext,execute_effect};
use ironsmith::target::ChooseSpec;
const A:PlayerId=PlayerId(0);const B:PlayerId=PlayerId(1);
fn definitions(source:&serde_json::Value)->[CardDefinition;2]{custom_final_next_wave_support::definitions(source).unwrap_or_else(|error|panic!("{}: {error}",source["name"]))}
fn simple(name:&str,text:&str)->[CardDefinition;2]{definitions(&serde_json::json!({"name":name,"executable_text":text}))}
fn actual_source()->serde_json::Value{serde_json::from_str::<serde_json::Value>(include_str!("../../../fixtures/custom_mechanics/msem-repository-warden-copy-source.json")).unwrap()["mechanics"][0]["representative_cards"][0].clone()}
fn provider(name:&str,definition_name:&str,text:&str)->serde_json::Value{serde_json::json!({
 "name":name,"executable_text":format!("Type: Enchantment\nIf a player would copy a spell or cast a copy, they copy the card named {definition_name} instead of anything else."),
 "supplied_card_definitions":[{"name":definition_name,"text":text,"customKeywordIdentities":[],"customKeywordPayments":[],"customSubtypes":[]}]
})}
fn stack_spell(game:&mut GameState,definition:&CardDefinition,player:PlayerId)->ObjectId{
 let id=game.create_object_from_definition(definition,player,Zone::Stack);game.stack.push(ironsmith::game_state::StackEntry::new(id,player));id
}
fn library(game:&mut GameState,player:PlayerId,count:usize){let definition=ironsmith_compiler_runtime::compile_to_runtime_definition("Independent library card","Type: Artifact",false).unwrap();for _ in 0..count{game.create_object_from_definition(&definition,player,Zone::Library);}}
fn cast_action(game:&GameState,donor:ObjectId)->LegalAction{ironsmith::decision::compute_legal_actions(game,A).unwrap().into_iter().find(|action|matches!(action,LegalAction::CastSpell{spell_id,from_zone:Zone::Graveyard,..} if *spell_id==donor)).expect("original donor permission is legally available")}
fn announce(game:&mut GameState,action:LegalAction){
 use ironsmith::game_loop::{PriorityLoopState,PriorityResponse,apply_priority_response_with_dm,apply_decision_context_with_dm};
 let mut state=PriorityLoopState::new(2);let mut queue=ironsmith::triggers::TriggerQueue::new();let mut dm=SelectFirstDecisionMaker;
 let mut progress=apply_priority_response_with_dm(game,&mut queue,&mut state,&PriorityResponse::PriorityAction(action),&mut dm).unwrap();
 for _ in 0..64{if !state.has_pending_action(){return;}let ironsmith::GameProgress::NeedsDecisionCtx(context)=progress else{panic!("{progress:?}")};progress=apply_decision_context_with_dm(game,&mut queue,&mut state,&context,&mut dm).unwrap();}panic!("unfinished cast");
}
const FIXED_DONOR:&str="Mana cost: {7}\nType: Creature — Bird\nPower/Toughness: 8/8\nYou may cast a copy of this card from your graveyard by paying {1}{U} and exiling this card from your graveyard rather than paying its mana cost.";
#[test]
fn source_replacement_missing_supplied_definition_never_uses_global_card_catalog(){
 let source=serde_json::json!({"name":"Independent missing provider","executable_text":"Type: Enchantment\nIf a player would copy a spell or cast a copy, they copy the card named Lightning Bolt instead of anything else."});
 assert!(custom_final_next_wave_support::definitions(&source).is_err());
}
