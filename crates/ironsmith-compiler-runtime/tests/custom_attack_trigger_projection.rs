//! An explicit event projection matches retained abilities, never creates attackers.
use ironsmith::{CardDefinition,GameState,PlayerId,Zone,Effect};
use ironsmith::combat_state::{CombatState,AttackTarget};
use ironsmith::decision::{AttackerDeclaration,SelectFirstDecisionMaker};
use ironsmith::game_loop::{apply_attacker_declarations,put_triggers_on_stack_with_dm,resolve_stack_entry_with};
use ironsmith::effects::{execute_effect,EffectContext};
use ironsmith::target::ChooseSpec;
use ironsmith::triggers::TriggerQueue;
use ironsmith_compiled_artifact::CompiledCardArtifact;
const A:PlayerId=PlayerId(0);const B:PlayerId=PlayerId(1);
fn definitions()->[CardDefinition;2]{let fixture:serde_json::Value=serde_json::from_str(include_str!("../../../fixtures/custom_mechanics/msem-abilities-tail.json")).unwrap();let row=fixture["mechanics"].as_array().unwrap().iter().find(|m|m["id"]=="msem-939").unwrap();let card=&row["representative_cards"][0];let(result,loss)=ironsmith_compiler::parse_loss::capture(||ironsmith_compiler::word_claims::with_enforcement_options(true,true,||ironsmith_compiler_runtime::compile_to_artifact(card["name"].as_str().unwrap(),card["executable_text"].as_str().unwrap(),false)));assert!(!loss.is_lossy(),"{}",loss.reasons_text());let(artifact,direct)=result.unwrap();let decoded=CompiledCardArtifact::from_json(&artifact.to_json().unwrap()).unwrap();assert_eq!(decoded,artifact);[direct,ironsmith_runtime_catalog::artifact_materializer::materialize_artifact(&decoded).unwrap()]}
