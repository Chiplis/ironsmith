//! Exact Mettalia source composes finite color choices and source-owned protection.
use ironsmith::{CardDefinition, GameState, PlayerId, Zone};
use ironsmith::effects::{EffectContext, execute_effect};
use ironsmith::decision::DecisionMaker;
const A:PlayerId=PlayerId(0); const B:PlayerId=PlayerId(1);
struct Decisions(bool);
impl DecisionMaker for Decisions {
    fn decide_boolean(&mut self,_:&GameState,_:&ironsmith::decisions::context::BooleanContext)->bool{self.0}
    fn decide_objects(&mut self,_:&GameState,ctx:&ironsmith::decisions::context::SelectObjectsContext)->Vec<ironsmith::ObjectId>{ctx.candidates.iter().filter(|object|object.legal).take(ctx.min).map(|object|object.id).collect()}
}
fn pairs(name:&str,text:&str)->[CardDefinition;2]{
    let (result,loss)=ironsmith_compiler::parse_loss::capture(||ironsmith_compiler::word_claims::with_enforcement_options(true,true,||ironsmith_compiler_runtime::compile_to_artifact(name,text,false)));
    assert!(!loss.is_lossy(),"{name}: {}",loss.reasons_text());let(artifact,direct)=result.unwrap();
    let restored=ironsmith_compiled_artifact::CompiledCardArtifact::from_json(&artifact.to_json().unwrap()).unwrap();
    [direct,ironsmith_runtime_catalog::artifact_materializer::materialize_artifact(&restored).unwrap()]
}
fn body(name:&str,cost:&str,legendary:bool)->CardDefinition{pairs(name,&format!("Mana cost: {cost}\nType: {}Creature\nPower/Toughness: 2/2",if legendary{"Legendary "}else{""}))[0].clone()}
