//! Generic selected characteristic-conversion costs; requires the scratch overwrite and cost patches.
use ironsmith::{PlayerId,Zone};
use ironsmith::decision::{compute_legal_actions,LegalAction};
use ironsmith_compiled_artifact::CompiledCardArtifact;
#[path="cf8_p08/play.rs"] mod play;
const A:PlayerId=PlayerId(0);
const B:PlayerId=PlayerId(1);
fn definitions(name:&str,text:&str)->[ironsmith::cards::CardDefinition;2] {
    let (result,loss)=ironsmith_compiler::parse_loss::capture(||ironsmith_compiler::word_claims::with_enforcement_options(true,true,||ironsmith_compiler_runtime::compile_to_artifact(name,text,false)));
    assert!(!loss.is_lossy(),"{}",loss.reasons_text());
    let (artifact,direct)=result.unwrap_or_else(|e|panic!("{name}: {text}\n{e:?}"));
    let decoded=CompiledCardArtifact::from_json(&artifact.to_json().unwrap()).unwrap();
    assert_eq!(decoded,artifact);
    [direct,ironsmith_runtime_catalog::artifact_materializer::materialize_artifact(&decoded).unwrap()]
}
