//! Complete source linkage across descriptive exile/return and delayed face-up.
use ironsmith::{CardDefinition, Effect, GameState, ObjectId, PlayerId, Zone};
use ironsmith::effects::{EffectContext, execute_effect};
use ironsmith::game_state::{StackEntry, Target};
use ironsmith_compiled_artifact::CompiledCardArtifact;
const A: PlayerId = PlayerId(0);
const B: PlayerId = PlayerId(1);
fn definitions(name: &str) -> [CardDefinition; 2] {
    let fixture: serde_json::Value = serde_json::from_str(include_str!("../../../fixtures/custom_mechanics/msem-linked-face-down.json")).unwrap();
    let card = fixture["mechanics"][0]["representative_cards"].as_array().unwrap().iter().find(|c| c["name"] == name).unwrap();
    assert_eq!(card["rewrite_status"], "frontend_materialized_unverified", "{name}");
    let (result, loss) = ironsmith_compiler::parse_loss::capture(|| ironsmith_compiler::word_claims::with_enforcement_options(true, true, || ironsmith_compiler_runtime::compile_to_artifact(name, card["executable_text"].as_str().unwrap(), false)));
    assert!(!loss.is_lossy(), "{name}: {}", loss.reasons_text());
    let (artifact, direct) = result.unwrap();
    let restored = CompiledCardArtifact::from_json(&artifact.to_json().unwrap()).unwrap();
    assert_eq!(restored, artifact);
    [direct, ironsmith_runtime_catalog::artifact_materializer::materialize_artifact(&restored).unwrap()]
}
fn move_card(game: &mut GameState, source: ObjectId, card: ObjectId, zone: Zone) {
    execute_effect(game, &Effect::new(ironsmith::effects::MoveToZoneEffect::new(ironsmith::target::ChooseSpec::SpecificObject(card), zone, false)), &mut EffectContext::new_default(source, A)).unwrap();
}
fn settle(game: &mut GameState) {
    let mut dm = ironsmith::decision::SelectFirstDecisionMaker;
    let mut queue = ironsmith::triggers::TriggerQueue::new();
    ironsmith::game_loop::drain_pending_trigger_events_with_dm(game, &mut queue, &mut dm).unwrap();
    ironsmith::game_loop::put_triggers_on_stack_with_dm(game, &mut queue, &mut dm).unwrap();
    while !game.stack.is_empty() { ironsmith::game_loop::resolve_stack_entry_with(game, &mut dm).unwrap().expect_complete(); }
}
