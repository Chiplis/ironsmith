//! Aggregate tap cost, designation event, and sacrifice compose independently.
use ironsmith::{CardDefinition, GameState, ObjectId, PlayerId, Zone};
use ironsmith::decision::{LegalAction, SelectFirstDecisionMaker, compute_legal_actions};
use ironsmith::game_loop::{PriorityLoopState, PriorityResponse, apply_priority_response_with_dm, apply_decision_context_with_dm, resolve_stack_entry_with};
const A: PlayerId = PlayerId(0);
const B: PlayerId = PlayerId(1);
const RULES: &str = "Type: Enchantment\nWhen this enchantment gains the traversed status, you gain 3 life.\nTap any number of untapped creatures you control with total power 4 or greater: Give this permanent the traversed status. Sacrifice this permanent. Activate only as a sorcery.";
fn definitions() -> [CardDefinition; 2] {
    let direct = ironsmith_compiler::word_claims::with_enforcement_options(true, true, || ironsmith_compiler_runtime::compile_to_runtime_definition("Aggregate threshold", RULES, false)).unwrap();
    let (artifact, _) = ironsmith_compiler::word_claims::with_enforcement_options(true, true, || ironsmith_compiler_runtime::compile_to_artifact("Aggregate threshold", RULES, false)).unwrap();
    let restored = ironsmith_compiled_artifact::CompiledCardArtifact::from_json(&artifact.to_json().unwrap()).unwrap();
    [direct, ironsmith_runtime_catalog::artifact_materializer::materialize_artifact(&restored).unwrap()]
}
fn body(power: i32) -> CardDefinition {
    ironsmith_compiler_runtime::compile_to_runtime_definition("Power contributor", &format!("Type: Creature\nPower/Toughness: {power}/3"), false).unwrap()
}
fn offered(game: &GameState, source: ObjectId) -> Option<LegalAction> {
    compute_legal_actions(game, A).unwrap().into_iter().find(|action| matches!(action, LegalAction::ActivateAbility {source: id, ..} if *id == source))
}
fn setup(definition: &CardDefinition) -> (GameState, ObjectId) {
    let mut game = GameState::new(vec!["A".into(), "B".into()], 20);
    game.turn.active_player = A; game.turn.priority_player = Some(A);
    game.turn.phase = ironsmith::game_state::Phase::FirstMain; game.turn.step = None;
    let source = game.create_object_from_definition(definition, A, Zone::Battlefield);
    (game, source)
}
#[test]
fn aggregate_payment_requires_own_untapped_power_and_sorcery_timing() {
    for definition in definitions() {
        let (mut game, source) = setup(&definition);
        let first = game.create_object_from_definition(&body(2), A, Zone::Battlefield);
        game.create_object_from_definition(&body(9), B, Zone::Battlefield);
        assert!(offered(&game, source).is_none(), "opponent power cannot pay");
        let second = game.create_object_from_definition(&body(2), A, Zone::Battlefield);
        game.tap(second);
        assert!(offered(&game, source).is_none(), "already tapped creature cannot pay");
        game.untap(second);
        assert!(offered(&game, source).is_some(), "sum of two2-power creatures reaches4");
        game.turn.phase = ironsmith::game_state::Phase::Combat;
        assert!(offered(&game, source).is_none());
        game.turn.phase = ironsmith::game_state::Phase::FirstMain;
        let action = offered(&game, source).unwrap();
        let mut state = PriorityLoopState::new(2);
        let mut queue = ironsmith::triggers::TriggerQueue::new();
        let mut dm = SelectFirstDecisionMaker;
        let mut progress = apply_priority_response_with_dm(&mut game, &mut queue, &mut state, &PriorityResponse::PriorityAction(action), &mut dm).unwrap();
        for _ in 0..64 {
            if !state.has_pending_action() {break;}
            let ironsmith::GameProgress::NeedsDecisionCtx(ctx) = progress else {panic!("{progress:?}")};
            progress = apply_decision_context_with_dm(&mut game, &mut queue, &mut state, &ctx, &mut dm).unwrap();
        }
        assert!(!state.has_pending_action());
        assert!(game.is_tapped(first));
        assert!(game.is_tapped(second));
        let stable = game.object(source).unwrap().stable_id;
        resolve_stack_entry_with(&mut game, &mut dm).unwrap().expect_complete();
        let departed = game.find_object_by_stable_id(stable).unwrap();
        assert_eq!(game.object(departed).unwrap().zone, Zone::Graveyard);
        assert!(!game.has_custom_status(departed, "traversed"), "designation resets after sacrifice");
        ironsmith::game_loop::drain_pending_trigger_events_with_dm(&mut game, &mut queue, &mut dm).unwrap();
        ironsmith::game_loop::put_triggers_on_stack(&mut game, &mut queue).unwrap();
        assert_eq!(game.stack.len(), 1, "gained designation is observed before source sacrifices itself");
        resolve_stack_entry_with(&mut game, &mut dm).unwrap().expect_complete();
        assert_eq!(game.player(A).unwrap().life, 23);
    }
}


fn named_payment_definitions(label: &str) -> [CardDefinition; 2] {
    let text = format!("Type: Enchantment\nTap any number of untapped creatures you control with total power 4 or greater as payment named \"{label}\": Give this permanent the traversed status. Sacrifice this permanent. Activate only as a sorcery.");
    let direct = ironsmith_compiler::word_claims::with_enforcement_options(true,true, || ironsmith_compiler_runtime::compile_to_runtime_definition("Named aggregate payment",&text,false)).unwrap();
    let (artifact,_) = ironsmith_compiler::word_claims::with_enforcement_options(true,true, || ironsmith_compiler_runtime::compile_to_artifact("Named aggregate payment",&text,false)).unwrap();
    let artifact = ironsmith_compiled_artifact::CompiledCardArtifact::from_json(&artifact.to_json().unwrap()).unwrap();
    [direct,ironsmith_runtime_catalog::artifact_materializer::materialize_artifact(&artifact).unwrap()]
}
