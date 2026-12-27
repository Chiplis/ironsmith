//! External invocation labels retain normal triggered programs and artifact identity.
#[test]
fn empty_or_unreadable_external_programs_fail_instead_of_losing_the_body(){
 for text in ["Type: Artifact\nExternally triggered ability named resonance —","Type: Artifact\nExternally triggered ability named resonance — Dance the unsupported dance."]{
  let(result,loss)=ironsmith_compiler::parse_loss::capture(||ironsmith_compiler::word_claims::with_enforcement_options(true,true,||ironsmith_compiler_runtime::compile_to_artifact("Unknown body",text,false)));assert!(result.is_err()||loss.is_lossy());
 }
}
