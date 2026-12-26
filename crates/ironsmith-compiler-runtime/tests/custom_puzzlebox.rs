//! Per-source command-zone setup and exact persistent chosen-card consumption.
use ironsmith::decision::{LegalAction, SelectFirstDecisionMaker, compute_legal_actions};
use ironsmith::effects::{EffectContext, execute_effect};
use ironsmith::target::ChooseSpec;
use ironsmith::{CardDefinition, Effect, GameState, ObjectId, PlayerId, Zone};
const A: PlayerId = PlayerId(0);
#[path="custom_final_next_wave_support.rs"] mod source_routes;
fn routes(text: &str) -> [CardDefinition; 2] {
    source_routes::definitions(&serde_json::json!({"name":"Ancient Maze","executable_text":text})).unwrap()
}

const SETUP: &str = "Before the game begins, while this card is in the command zone, Put another card you own from outside the game into the command zone. Turn it face down. Give it the locked status in the command zone. Give this card the locked status in the command zone. Remember the moved card as the chosen card.";
fn drain(game: &mut GameState) {
    let mut queue = ironsmith::triggers::TriggerQueue::new();
    ironsmith::game_loop::drain_pending_trigger_events_with_dm(
        game,
        &mut queue,
        &mut SelectFirstDecisionMaker,
    )
    .unwrap();
    assert!(queue.entries.is_empty());
}
fn activate(game: &mut GameState, source: ObjectId, index: usize) {
    game.turn.priority_player = Some(A);
    let action = compute_legal_actions(game, A)
        .unwrap()
        .into_iter()
        .find(|action| {
            matches!(action, LegalAction::ActivateAbility { source: id, ability_index }
            if *id == source && *ability_index == index)
        })
        .expect("printed activation legal");
    use ironsmith::game_loop::{
        PriorityLoopState, PriorityResponse, apply_decision_context_with_dm,
        apply_priority_response_with_dm,
    };
    let mut state = PriorityLoopState::new(2);
    let mut queue = ironsmith::triggers::TriggerQueue::new();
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
            ironsmith::game_loop::resolve_stack_entry_with(game, &mut dm).unwrap().expect_complete();
            drain(game);
            return;
        }
        let ironsmith::GameProgress::NeedsDecisionCtx(ctx) = progress else {
            panic!("{progress:?}")
        };
        progress =
            apply_decision_context_with_dm(game, &mut queue, &mut state, &ctx, &mut dm).unwrap();
    }
    panic!("activation did not finish");
}

fn outside(game: &mut GameState, owner: PlayerId, name: &str) -> ObjectId {
    let definition = ironsmith_compiler_runtime::compile_to_runtime_definition(
        name,
        "Type: Creature — Fox\nPower/Toughness: 2/2",
        false,
    )
    .unwrap();
    game.create_object_from_definition(&definition, owner, Zone::OutsideGame)
}
#[test]
fn incomplete_status_sequence_cannot_be_admitted_as_a_paid_activation(){
 for text in [
  "Type: Conspiracy\n{0}: Remove the locked status from this card in the command zone, then.",
  "Type: Conspiracy\n{0}: If this card has the locked status, remove the locked status from this card in the command zone, then.",
 ]{
  let input=serde_json::json!({"name":"Incomplete status sequence","executable_text":text});
  assert!(source_routes::definitions(&input).is_err(),"trailing then must not silently discard a claimed paid instruction");
 }
}
