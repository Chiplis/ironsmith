#[path = "custom_final_next_wave_support.rs"]
mod source_support;
// Generic selected sacrifice prices compose origin, payment and discount riders.
use ironsmith::alternative_cast::CastingMethod;
use ironsmith::decision::{LegalAction, SelectFirstDecisionMaker, compute_legal_actions};
use ironsmith::effects::{EffectContext, execute_effect};
use ironsmith::game_loop::{
    PriorityLoopState, PriorityResponse, apply_decision_context_with_dm,
    apply_priority_response_with_dm,
};
use ironsmith::mana::ManaSymbol;
use ironsmith::target::ChooseSpec;
use ironsmith::{CardDefinition, Effect, GameState, PlayerId, Zone};
const A: PlayerId = PlayerId(0);
fn definitions(name: &str, text: &str, payment: Option<&str>) -> [CardDefinition; 2] {
    source_support::definitions(&serde_json::json!({
        "name":name,"executable_text":text,
        "custom_keyword_identities":payment.into_iter().collect::<Vec<_>>(),
        "custom_keyword_payments":payment.into_iter().collect::<Vec<_>>()
    }))
    .unwrap()
}
fn game() -> GameState {
    let mut game = GameState::new(vec!["A".into(), "B".into()], 20);
    game.turn.active_player = A;
    game.turn.priority_player = Some(A);
    game.turn.phase = ironsmith::Phase::FirstMain;
    game.turn.step = None;
    game
}
fn act(game: &mut GameState, action: LegalAction) {
    let mut queue = ironsmith::triggers::TriggerQueue::new();
    let mut state = PriorityLoopState::new(2);
    let mut dm = SelectFirstDecisionMaker;
    let mut progress = apply_priority_response_with_dm(
        game,
        &mut queue,
        &mut state,
        &PriorityResponse::PriorityAction(action),
        &mut dm,
    )
    .unwrap();
    for _ in 0..64 {
        if !state.has_pending_action() {
            return;
        }
        let ironsmith::GameProgress::NeedsDecisionCtx(ctx) = progress else {
            panic!("{progress:?}")
        };
        progress =
            apply_decision_context_with_dm(game, &mut queue, &mut state, &ctx, &mut dm).unwrap();
    }
    panic!("unfinished action");
}
fn settle(game: &mut GameState) {
    let mut dm = SelectFirstDecisionMaker;
    let mut queue = ironsmith::triggers::TriggerQueue::new();
    for _ in 0..32 {
        ironsmith::game_loop::drain_pending_trigger_events_with_dm(game, &mut queue, &mut dm)
            .unwrap();
        ironsmith::game_loop::put_triggers_on_stack_with_dm(game, &mut queue, &mut dm).unwrap();
        if game.stack.is_empty() {
            return;
        }
        ironsmith::game_loop::resolve_stack_entry_with(game, &mut dm).unwrap().expect_complete();
    }
    panic!("unsettled");
}
const LEGACY: &str = "Mana cost: {0}\nType: Enchantment\nYou may cast this card from your graveyard, but not from anywhere else.\nIf this spell would leave the stack other than being put onto the battlefield, exile it instead.\nIf this permanent would leave the battlefield, exile it instead.";
fn source_faces(game: &mut GameState, row_id: &str, artifact_route: bool) -> [CardDefinition; 2] {
    let fixture: serde_json::Value = serde_json::from_str(include_str!(
        "../../../fixtures/custom_mechanics/msem-legacy.json"
    ))
    .unwrap();
    let row = fixture["mechanics"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["id"] == row_id)
        .unwrap();
    let card = &row["representative_cards"][0];
    assert_eq!(card["source_shape"], "doubleface");
    assert_eq!(card["source_layout"], "modal_dfc");
    let faces = source_support::linked_definitions(card).unwrap();
    assert_eq!(faces.len(), 2);
    let route = usize::from(artifact_route);
    let pair = [faces[0][route].clone(), faces[1][route].clone()];
    assert!(!pair[0].card.transforming_dfc && !pair[1].card.transforming_dfc);
    assert_eq!(pair[0].card.other_face, Some(pair[1].card.id));
    assert_eq!(pair[1].card.other_face, Some(pair[0].card.id));
    for face in &pair {
        game.register_linked_face_definition(face);
    }
    pair
}
fn fund(game: &mut GameState) {
    for symbol in [
        ManaSymbol::Colorless,
        ManaSymbol::Black,
        ManaSymbol::Red,
        ManaSymbol::Green,
    ] {
        game.player_mut(A).unwrap().mana_pool.add(symbol, 20);
    }
}
fn is_back(method: &CastingMethod) -> bool {
    matches!(
        method.origin_method().without_exact_permission(),
        CastingMethod::SplitOtherHalf | CastingMethod::SplitOtherHalfPlayFrom { .. }
    )
}
