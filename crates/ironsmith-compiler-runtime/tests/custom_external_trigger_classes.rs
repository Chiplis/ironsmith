//! External invocation labels retain normal triggered programs and artifact identity.
use ironsmith::{CardDefinition,GameState,PlayerId,Zone};
use ironsmith_compiled_artifact::CompiledCardArtifact;
fn definitions(text:&str)->[CardDefinition;2]{
 let(result,loss)=ironsmith_compiler::parse_loss::capture(||ironsmith_compiler::word_claims::with_enforcement_options(true,true,||ironsmith_compiler_runtime::compile_to_artifact("External class witness",text,false)));
 assert!(!loss.is_lossy(),"{}",loss.reasons_text());let(artifact,direct)=result.unwrap();let decoded=CompiledCardArtifact::from_json(&artifact.to_json().unwrap()).unwrap();assert_eq!(artifact,decoded);let indirect=ironsmith_runtime_catalog::artifact_materializer::materialize_artifact(&decoded).unwrap();assert_eq!(ironsmith_text::compiled_text_lines(&direct),ironsmith_text::compiled_text_lines(&indirect));[direct,indirect]
}
#[test]
fn empty_or_unreadable_external_programs_fail_instead_of_losing_the_body(){
 for text in ["Type: Artifact\nExternally triggered ability named resonance —","Type: Artifact\nExternally triggered ability named resonance — Dance the unsupported dance."]{
  let(result,loss)=ironsmith_compiler::parse_loss::capture(||ironsmith_compiler::word_claims::with_enforcement_options(true,true,||ironsmith_compiler_runtime::compile_to_artifact("Unknown body",text,false)));assert!(result.is_err()||loss.is_lossy());
 }
}
