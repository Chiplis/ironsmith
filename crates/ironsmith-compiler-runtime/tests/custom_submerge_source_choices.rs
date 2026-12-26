//! Complete Submerge sources retain viewed-set partitioning and optional scope.
use ironsmith::{CardDefinition, Effect, GameState, ObjectId, PlayerId, Zone};
use ironsmith::decision::{DecisionMaker, SelectFirstDecisionMaker};
use ironsmith::effects::{EffectContext, ResolvedTarget, execute_effect};
use ironsmith_compiled_artifact::CompiledCardArtifact;
const A:PlayerId=PlayerId(0);const B:PlayerId=PlayerId(1);
fn definitions(name:&str)->[CardDefinition;2]{let fixture:serde_json::Value=serde_json::from_str(include_str!("../../../fixtures/custom_mechanics/msem-linked-face-down.json")).unwrap();let card=fixture["mechanics"][0]["representative_cards"].as_array().unwrap().iter().find(|card|card["name"]==name).unwrap();assert_eq!(card["rewrite_status"],"frontend_materialized_unverified");let(result,loss)=ironsmith_compiler::parse_loss::capture(||ironsmith_compiler::word_claims::with_enforcement_options(true,true,||ironsmith_compiler_runtime::compile_to_artifact(name,card["executable_text"].as_str().unwrap(),false)));assert!(!loss.is_lossy(),"{name}: {}",loss.reasons_text());let(artifact,direct)=result.unwrap();let decoded=CompiledCardArtifact::from_json(&artifact.to_json().unwrap()).unwrap();assert_eq!(artifact,decoded);[direct,ironsmith_runtime_catalog::artifact_materializer::materialize_artifact(&decoded).unwrap()]}
struct Choices{accept:bool,choose:ObjectId}
impl DecisionMaker for Choices{
fn decide_boolean(&mut self,_:&GameState,_:&ironsmith::decisions::context::BooleanContext)->bool{self.accept}
fn decide_objects(&mut self,game:&GameState,ctx:&ironsmith::decisions::context::SelectObjectsContext)->Vec<ObjectId>{if ctx.candidates.iter().any(|candidate|candidate.legal&&candidate.id==self.choose){vec![self.choose]}else{SelectFirstDecisionMaker.decide_objects(game,ctx)}}
}
fn body()->CardDefinition{ironsmith_compiler_runtime::compile_to_runtime_definition("Choice witness","Mana cost: {G}\nType: Creature — Elf\nPower/Toughness: 4/5",false).unwrap()}
fn apply(game:&mut GameState,source:ObjectId,definition:&CardDefinition,dm:&mut dyn DecisionMaker,targets:Vec<ResolvedTarget>){let effects=definition.spell_effect.as_ref().unwrap().all_effects_owned();execute_effect(game,&Effect::new(ironsmith::effects::SequenceEffect::new(effects)),&mut EffectContext::new_default(source,A).with_targets(targets).with_decision_maker(dm)).unwrap();}
struct All;
impl DecisionMaker for All{
fn decide_boolean(&mut self,_:&GameState,_:&ironsmith::decisions::context::BooleanContext)->bool{true}
fn decide_objects(&mut self,_:&GameState,ctx:&ironsmith::decisions::context::SelectObjectsContext)->Vec<ObjectId>{ctx.candidates.iter().filter(|candidate|candidate.legal).take(ctx.max.unwrap_or(usize::MAX)).map(|candidate|candidate.id).collect()}
}
