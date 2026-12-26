//! Full-source Living ritual composes a real token choice and attachment transaction.
use ironsmith::{CardDefinition,GameState,PlayerId,Zone,Effect};
use ironsmith::effects::{execute_effect,EffectContext};
use ironsmith::target::ChooseSpec;
use ironsmith::decision::DecisionMaker;
use ironsmith::triggers::TriggerQueue;
use ironsmith_compiled_artifact::CompiledCardArtifact;
use ironsmith_core::custom_subtypes::CustomSubtypeDefinition;
use ironsmith_core::SubtypeFamily;
const A:PlayerId=PlayerId(0);
fn definitions(name:&str,text:&str)->[CardDefinition;2]{let(result,loss)=ironsmith_compiler::parse_loss::capture(||ironsmith_compiler::with_custom_subtypes(&[CustomSubtypeDefinition{singular:"Implement".into(),plural:"Implements".into(),family:SubtypeFamily::Artifact}],||ironsmith_compiler::word_claims::with_enforcement_options(true,true,||ironsmith_compiler_runtime::compile_to_artifact(name,text,false))).unwrap());assert!(!loss.is_lossy(),"{}",loss.reasons_text());let(artifact,direct)=result.unwrap();let restored=CompiledCardArtifact::from_json(&artifact.to_json().unwrap()).unwrap();[direct,ironsmith_runtime_catalog::artifact_materializer::materialize_artifact(&restored).unwrap()]}
struct Choice(usize);
impl DecisionMaker for Choice{fn decide_options(&mut self,_:&GameState,ctx:&ironsmith::decisions::context::SelectOptionsContext)->Vec<usize>{ctx.options.iter().find(|o|o.legal&&o.index==self.0).or_else(||ctx.options.iter().find(|o|o.legal)).map(|o|vec![o.index]).unwrap_or_default()}}
