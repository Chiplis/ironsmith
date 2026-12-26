//! Existing phasing composed with resolution-time stack targeting and blocking predicates.
use ironsmith::{CardDefinition, GameState, PlayerId, Zone};
use ironsmith::game_state::{StackEntry, Target};
use ironsmith_compiled_artifact::CompiledCardArtifact;
const A: PlayerId = PlayerId(0);
const B: PlayerId = PlayerId(1);
const ACTION: &str = "Choose target creature. If that creature is a nonblocking permanent that isn't the target of a spell or ability on the stack, give that creature the voyaging status until it phases in, then it phases out.";
fn definitions() -> [CardDefinition; 2] {
    let text = format!("Type: Creature\nPower/Toughness: 2/2\n{{0}}: {ACTION}");
    let (result, loss) = ironsmith_compiler::parse_loss::capture(|| ironsmith_compiler::word_claims::with_enforcement_options(true, true, || ironsmith_compiler_runtime::compile_to_artifact("Voyage operation", &text, false)));
    assert!(!loss.is_lossy(), "{}", loss.reasons_text());
    let (artifact, direct) = result.unwrap();
    let restored = CompiledCardArtifact::from_json(&artifact.to_json().unwrap()).unwrap();
    assert_eq!(artifact, restored);
    [direct, ironsmith_runtime_catalog::artifact_materializer::materialize_artifact(&restored).unwrap()]
}
