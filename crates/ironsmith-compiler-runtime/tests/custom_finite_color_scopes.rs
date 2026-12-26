//! A finite color loop owns a lexical object-quality binding, not a chosen color.
use ironsmith::{GameState,PlayerId,Zone,CardDefinition};
use ironsmith::effects::{EffectContext,execute_effect};
use ironsmith::decision::DecisionMaker;
const A:PlayerId=PlayerId(0);
struct Decisions(bool);
impl DecisionMaker for Decisions{
 fn decide_boolean(&mut self,_:&GameState,_:&ironsmith::decisions::context::BooleanContext)->bool{self.0}
 fn decide_objects(&mut self,_:&GameState,ctx:&ironsmith::decisions::context::SelectObjectsContext)->Vec<ironsmith::ObjectId>{ctx.candidates.iter().filter(|object|object.legal).take(ctx.min).map(|object|object.id).collect()}
}
fn pairs(text:&str)->[CardDefinition;2]{let(result,loss)=ironsmith_compiler::parse_loss::capture(||ironsmith_compiler::word_claims::with_enforcement_options(true,true,||ironsmith_compiler_runtime::compile_to_artifact("Finite color source",text,false)));assert!(!loss.is_lossy(),"{}",loss.reasons_text());let(artifact,direct)=result.unwrap();let restored=ironsmith_compiled_artifact::CompiledCardArtifact::from_json(&artifact.to_json().unwrap()).unwrap();[direct,ironsmith_runtime_catalog::artifact_materializer::materialize_artifact(&restored).unwrap()]}
