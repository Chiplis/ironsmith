//! Bare described entry is independent of manifest's printed-cost permission.
use ironsmith::{CardDefinition, Effect, GameState, PlayerId, Zone};
use ironsmith::effects::{EffectContext, ResolvedTarget, execute_effect};
use ironsmith_compiled_artifact::CompiledCardArtifact;
const A: PlayerId = PlayerId(0);
const B: PlayerId = PlayerId(1);
fn definitions(text: &str) -> [CardDefinition; 2] { definitions_named("Described entry program", text) }
fn definitions_named(name: &str, text: &str) -> [CardDefinition; 2] {
    let (result, loss) = ironsmith_compiler::parse_loss::capture(|| ironsmith_compiler::word_claims::with_enforcement_options(true, true, || ironsmith_compiler_runtime::compile_to_artifact(name, text, false)));
    assert!(!loss.is_lossy(), "{}", loss.reasons_text());
    let (artifact, direct) = result.unwrap();
    let restored = CompiledCardArtifact::from_json(&artifact.to_json().unwrap()).unwrap();
    assert_eq!(restored, artifact);
    [direct, ironsmith_runtime_catalog::artifact_materializer::materialize_artifact(&restored).unwrap()]
}
#[test]
fn event_status_applications_coexist_with_permanent_and_other_event_scopes() {
    use ironsmith_core::CustomStatusExpiryEvent::{PhasesIn, TurnsFaceUp};
    let mut game = GameState::new(vec!["A".into(), "B".into()], 20);
    let body = ironsmith_compiler_runtime::compile_to_runtime_definition("Scope witness", "Type: Creature\nPower/Toughness: 2/2", false).unwrap();
    let id = game.create_object_from_definition(&body, A, Zone::Battlefield);
    game.set_face_down(id);
    assert!(game.apply_custom_status_until_event(id, "shared", TurnsFaceUp));
    assert!(!game.apply_custom_status_until_event(id, "shared", PhasesIn));
    assert!(!game.apply_custom_status(id, "shared", false));
    assert!(game.apply_custom_status_until_event(id, "temporary", TurnsFaceUp));
    game.set_face_up(id).unwrap();
    assert!(!game.has_custom_status(id, "temporary"));
    assert!(game.has_custom_status(id, "shared"), "other applications survive face-up expiry");
    game.phase_out(id);
    game.phase_in(id);
    assert!(game.has_custom_status(id, "shared"), "permanent application survives phase-in expiry");
    assert!(game.apply_custom_status_until_event(id, "voyaging", PhasesIn));
    game.phase_out(id);
    assert!(game.has_custom_status(id, "voyaging"));
    game.phase_in(id);
    assert!(!game.has_custom_status(id, "voyaging"));
    assert!(game.has_custom_status(id, "shared"));
}

#[test]
fn named_phase_in_expiry_roundtrips_through_the_ordinary_status_reader() {
    for definition in definitions("Type: Sorcery\nGive target creature the travelling status until it phases in.") {
        let mut game = GameState::new(vec!["A".into(), "B".into()], 20);
        let source = game.create_object_from_definition(&definition, A, Zone::Stack);
        let body = ironsmith_compiler_runtime::compile_to_runtime_definition("Phasing witness", "Type: Creature\nPower/Toughness: 2/2", false).unwrap();
        let id = game.create_object_from_definition(&body, A, Zone::Battlefield);
        let effects = definition.spell_effect.as_ref().unwrap().all_effects_owned();
        execute_effect(&mut game, &Effect::new(ironsmith::effects::SequenceEffect::new(effects)), &mut EffectContext::new_default(source, A).with_targets(vec![ResolvedTarget::Object(id)])).unwrap();
        assert!(game.has_custom_status(id, "travelling"));
        game.phase_out(id);
        game.phase_in(id);
        assert!(!game.has_custom_status(id, "travelling"));
    }
}
