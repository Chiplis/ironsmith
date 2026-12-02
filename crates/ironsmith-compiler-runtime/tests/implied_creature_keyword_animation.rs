//! Source-authored and deliberately unrun (cf8 p04): "Each of them is a 1/1
//! Spirit with flying in addition to its other types" (Storm of Souls). A
//! creature subtype implies the creature type (CR 205.3m); the returned
//! creatures keep their other types and gain flying (layer 6).
use ironsmith::cards::CardDefinition;
use ironsmith_compiled_artifact::CompiledCardArtifact;
use ironsmith_compiler_runtime::{compile_to_artifact, compile_to_runtime_definition};
use ironsmith_runtime_catalog::artifact_materializer::materialize_artifact;

fn definitions() -> [CardDefinition; 2] {
    let rows: Vec<serde_json::Value> = serde_json::from_str(include_str!(
        "../../../fixtures/implied_creature_keyword_animation.json.fixture"
    ))
    .unwrap();
    let row = &rows[0];
    let name = row["name"].as_str().unwrap();
    let text = row["text"].as_str().unwrap();
    let (direct, loss) = ironsmith_compiler::parse_loss::capture(|| {
        compile_to_runtime_definition(name, text, false)
    });
    assert!(!loss.is_lossy(), "{}", loss.reasons_text());
    let (compiled, loss) =
        ironsmith_compiler::parse_loss::capture(|| compile_to_artifact(name, text, false));
    assert!(!loss.is_lossy(), "{}", loss.reasons_text());
    let (artifact, _) = compiled.unwrap();
    let restored = CompiledCardArtifact::from_json(&artifact.to_json().unwrap()).unwrap();
    assert_eq!(artifact, restored);
    [direct.unwrap(), materialize_artifact(&restored).unwrap()]
}

#[test]
fn storm_of_souls_returns_creatures_as_flying_spirits() {
    for definition in definitions() {
        assert!(!ironsmith::cards::generated_definition_has_unimplemented_content(&definition));
        let debug = format!("{definition:?}");
        assert!(debug.contains("Spirit"), "{debug}");
        assert!(debug.contains("Flying"), "{debug}");
        // The returned cards enter as 1/1s: a typed entry rider on the
        // return (base power and toughness), not a post-entry P/T layer.
        assert!(debug.contains("base_power_toughness: Some((1, 1))"), "{debug}");
        // The animation names the returned cards, not every creature.
        assert!(debug.contains("Tagged"), "{debug}");
    }
}
