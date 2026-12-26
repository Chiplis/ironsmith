//! Generic attached-copy source and recipient-type exceptions in layer 1.
//! Requires the isolated abilities_middle/embody production patch.
use ironsmith::effects::{EffectContext, execute_effect};
use ironsmith::object::CounterType;
use ironsmith::target::{ChooseSpec, PlayerFilter};
use ironsmith::types::{CardType, Subtype, Supertype};
use ironsmith::{CardDefinition, Effect, GameState, PlayerId, Zone};
use ironsmith_compiled_artifact::CompiledCardArtifact;
const A: PlayerId = PlayerId(0);
const COPY: &str = "Mana cost: {1}{R}\nType: Legendary Enchantment — Aura\nPower/Toughness: 3/4\nEnchant creature\nEnchanted creature is a copy of this permanent except for its card types, supertypes, and subtypes.\nFlying";
fn routes(text: &str) -> [CardDefinition; 2] {
    let (result, loss) = ironsmith_compiler::parse_loss::capture(|| {
        ironsmith_compiler::word_claims::with_enforcement_options(true, true, || {
            ironsmith_compiler_runtime::compile_to_artifact("Attached copy source", text, false)
        })
    });
    assert!(!loss.is_lossy(), "{}", loss.reasons_text());
    let (artifact, direct) = result.unwrap();
    let restored = CompiledCardArtifact::from_json(&artifact.to_json().unwrap()).unwrap();
    assert_eq!(artifact, restored);
    [
        direct,
        ironsmith_runtime_catalog::artifact_materializer::materialize_artifact(&restored).unwrap(),
    ]
}
fn body() -> CardDefinition {
    ironsmith_compiler_runtime::compile_to_runtime_definition(
        "Snow Goblin",
        "Type: Snow Artifact Creature — Goblin\nPower/Toughness: 1/2\nVigilance",
        false,
    )
    .unwrap()
}
