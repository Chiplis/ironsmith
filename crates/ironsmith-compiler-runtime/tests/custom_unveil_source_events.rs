//! Complete linked source faces for the existing transform operation in Unveil.
use ironsmith::decision::{LegalAction, SelectFirstDecisionMaker, compute_legal_actions};
use ironsmith::game_loop::{
    PriorityLoopState, PriorityResponse, apply_decision_context_with_dm,
    apply_priority_response_with_dm,
};
use ironsmith::{CardDefinition, CardId, GameState, ObjectId, PlayerId, Zone};
use ironsmith_compiled_artifact::CompiledCardArtifact;
const A: PlayerId = PlayerId(0);
fn action(game: &GameState, source: ObjectId) -> Option<LegalAction> {
    compute_legal_actions(game, A)
        .unwrap()
        .into_iter()
        .find(|a| matches!(a, LegalAction::ActivateAbility {source: id, ..} if *id == source))
}
fn linked(game: &mut GameState, artifact_route: bool) -> CardDefinition {
    let fixture: serde_json::Value = serde_json::from_str(include_str!(
        "../../../fixtures/custom_mechanics/msem-unveil-source-events.json"
    ))
    .unwrap();
    let row = fixture["mechanics"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["id"] == "msem-773")
        .unwrap();
    let faces = row["representative_cards"][0]["executable_faces"]
        .as_array()
        .unwrap();
    assert_eq!(faces.len(), 2);
    let ids = [CardId::new(), CardId::new()];
    let mut definitions = Vec::new();
    for i in 0..2 {
        let mut builder = ironsmith_compiler::CardDefinitionBuilder::new(
            ids[i],
            faces[i]["name"].as_str().unwrap(),
        )
        .other_face(ids[1 - i])
        .other_face_name(faces[1 - i]["name"].as_str().unwrap())
        .linked_face_layout(ironsmith::card::LinkedFaceLayout::TransformLike)
        .transforming_dfc(true);
        for keyword in faces[i]["custom_keyword_identities"].as_array().unwrap() {
            builder = builder.with_custom_keyword(keyword.as_str().unwrap());
        }
        let (result, loss) = ironsmith_compiler::parse_loss::capture(|| {
            ironsmith_compiler::word_claims::with_enforcement_options(true, true, || {
                ironsmith_compiler_runtime::compile_builder_to_artifact(
                    builder,
                    faces[i]["executable_text"].as_str().unwrap(),
                    false,
                )
            })
        });
        assert!(!loss.is_lossy(), "{}", loss.reasons_text());
        let (artifact, direct) = result.unwrap();
        let restored = CompiledCardArtifact::from_json(&artifact.to_json().unwrap()).unwrap();
        assert_eq!(artifact, restored);
        let definition = if artifact_route {
            ironsmith_runtime_catalog::artifact_materializer::materialize_artifact(&restored)
                .unwrap()
        } else {
            direct
        };
        game.register_linked_face_definition(&definition);
        definitions.push(definition);
    }
    definitions.remove(0)
}
