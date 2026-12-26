//! Exact Architect of Ascension and Edge of Null sources, with generic tap-payment reminders.
use ironsmith::{CardDefinition,GameState,ObjectId,PlayerId,Zone};
use ironsmith::decision::{LegalAction,SelectFirstDecisionMaker,compute_legal_actions};
const A:PlayerId=PlayerId(0);
fn fixture()->serde_json::Value{serde_json::from_str(include_str!("../../../fixtures/custom_mechanics/revolution-syzygy-source-complete.json")).unwrap()}
fn definitions_for(name:&str)->[CardDefinition;2]{let fixture=fixture();let card=fixture["mechanics"][0]["representative_cards"].as_array().unwrap().iter().find(|card|card["name"]==name).unwrap();let text=card["executable_text"].as_str().unwrap();let(artifact,direct)=ironsmith_compiler::word_claims::with_enforcement_options(true,true,||ironsmith_compiler_runtime::compile_to_artifact(name,text,false)).unwrap();assert!(direct.spell_effect.is_none());let decoded=ironsmith_compiled_artifact::CompiledCardArtifact::from_json(&artifact.to_json().unwrap()).unwrap();assert_eq!(artifact,decoded);[direct,ironsmith_runtime_catalog::artifact_materializer::materialize_artifact(&decoded).unwrap()]}
fn definitions(equipment:bool)->[CardDefinition;2]{definitions_for(if equipment{"Edge of Null"}else{"Architect of Ascension"})}
fn game()->GameState{let mut game=GameState::new(vec!["A".into(),"B".into()],20);game.turn.active_player=A;game.turn.priority_player=Some(A);game.turn.phase=ironsmith::game_state::Phase::FirstMain;game.turn.step=None;game}
fn witness(game:&mut GameState)->ObjectId{let definition=ironsmith_compiler_runtime::compile_to_runtime_definition("Tap witness","Type: Creature\nPower/Toughness: 1/1",false).unwrap();game.create_object_from_definition(&definition,A,Zone::Battlefield)}
fn finish(game:&mut GameState,action:LegalAction){use ironsmith::game_loop::{PriorityLoopState,PriorityResponse,apply_priority_response_with_dm,apply_decision_context_with_dm};let mut state=PriorityLoopState::new(2);let mut queue=ironsmith::triggers::TriggerQueue::new();let mut dm=SelectFirstDecisionMaker;let mut progress=apply_priority_response_with_dm(game,&mut queue,&mut state,&PriorityResponse::PriorityAction(action),&mut dm).unwrap();for _ in 0..64{if !state.has_pending_action(){return}let ironsmith::GameProgress::NeedsDecisionCtx(ctx)=progress else{panic!("{progress:?}")};progress=apply_decision_context_with_dm(game,&mut queue,&mut state,&ctx,&mut dm).unwrap()}panic!("payment unfinished")}
fn activation(game:&GameState,source:ObjectId)->Option<LegalAction>{compute_legal_actions(game,A).unwrap().into_iter().find(|action|matches!(action,LegalAction::ActivateAbility{source:id,..}if *id==source))}
fn named_spell(name:&str)->CardDefinition{let text=format!("Mana cost: {{1}}\nType: Artifact\nFor each generic mana in this spell's total cost, you may tap an untapped creature you control rather than pay that mana. This generic tap payment is named {name}.");ironsmith_compiler_runtime::compile_to_runtime_definition("Named tap spell",&text,false).unwrap()}
fn cast_action(game:&GameState,card:ObjectId)->Option<LegalAction>{compute_legal_actions(game,A).unwrap().into_iter().find(|action|matches!(action,LegalAction::CastSpell{spell_id,..}if *spell_id==card))}
fn named_activation(name:&str)->CardDefinition{let text=format!("Type: Artifact\nFor each generic mana in the total cost of this permanent's abilities, you may tap another untapped creature you control rather than pay that mana. This generic tap payment is named {name}.\n{{1}}: You gain 1 life.");ironsmith_compiler_runtime::compile_to_runtime_definition("Alternative named tap source",&text,false).unwrap()}
fn synthetic_definitions(name:&str,text:&str)->[CardDefinition;2]{let(artifact,direct)=ironsmith_compiler::word_claims::with_enforcement_options(true,true,||ironsmith_compiler_runtime::compile_to_artifact(name,text,false)).unwrap();let restored=ironsmith_compiled_artifact::CompiledCardArtifact::from_json(&artifact.to_json().unwrap()).unwrap();[direct,ironsmith_runtime_catalog::artifact_materializer::materialize_artifact(&restored).unwrap()]}
fn composition_definitions(artifact_only:bool)->[CardDefinition;2]{
 let unit=ironsmith::mana::ManaCost::from_pips(vec![vec![ironsmith::mana::ManaSymbol::Generic(1)]]);
 let scoped=if artifact_only{unit.with_artifact_tap_payment()}else{unit.with_waterbend()};let mana=scoped.add_generic(2);
 let builder=ironsmith_compiler::CardDefinitionBuilder::new(ironsmith_compiler::ids::CardId::new(),"Scoped tap composition").mana_cost(mana);
 let text="Type: Artifact\nFor each generic mana in this spell's total cost, you may tap an untapped creature you control rather than pay that mana. This generic tap payment is named stellar weaving.";
 let(artifact,direct)=ironsmith_compiler::word_claims::with_enforcement_options(true,true,||ironsmith_compiler_runtime::compile_builder_to_artifact(builder,text,false)).unwrap();let restored=ironsmith_compiled_artifact::CompiledCardArtifact::from_json(&artifact.to_json().unwrap()).unwrap();[direct,ironsmith_runtime_catalog::artifact_materializer::materialize_artifact(&restored).unwrap()]
}
// Retain the new public nested-token regressions in this existing target.
#[path = "custom_quoted_named_tap_prohibition.rs"]
mod quoted_named_tap_prohibition;

// Full broad-source scope collectors and literal-name result-consumer scenes.
#[path="custom_older_lexical_source_collectors.rs"]mod older_lexical_source_scope;
