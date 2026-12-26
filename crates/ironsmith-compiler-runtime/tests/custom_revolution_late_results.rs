//! Exact local payment and counter-kind result composition for source programs.
use ironsmith::{CardDefinition,GameState,PlayerId,Zone,Effect};
use ironsmith::effects::{EffectContext,execute_effect};
use ironsmith::decision::DecisionMaker;
use ironsmith_compiled_artifact::CompiledCardArtifact;
const A:PlayerId=PlayerId(0);
fn definitions(text:&str)->[CardDefinition;2] {
 let (result,loss)=ironsmith_compiler::parse_loss::capture(||ironsmith_compiler::word_claims::with_enforcement_options(true,true,||ironsmith_compiler_runtime::compile_to_artifact("Local result witness",text,false)));
 assert!(!loss.is_lossy(),"{}",loss.reasons_text());let (artifact,direct)=result.unwrap();
 let restored=CompiledCardArtifact::from_json(&artifact.to_json().unwrap()).unwrap();assert_eq!(artifact,restored);
 [direct,ironsmith_runtime_catalog::artifact_materializer::materialize_artifact(&restored).unwrap()]
}
struct Pay(u32);
impl DecisionMaker for Pay {
 fn decide_number(&mut self,_:&GameState,ctx:&ironsmith::decisions::context::NumberContext)->u32 {assert!(self.0>=ctx.min&&self.0<=ctx.max);self.0}
}
#[test]
fn amount_life_paid_never_binds_ordinary_loss_or_unrelated_x() {
 for prefix in ["You lose 3 life.","Choose a number.","You gain 3 life."] {
  let text=format!("Type: Sorcery\n{prefix} Create an X/X black Demon creature token, where X is the amount of life paid.");
  assert!(ironsmith_compiler_runtime::compile_to_runtime_definition("Unpaid source",&text,false).is_err(),"{prefix}");
 }
}
