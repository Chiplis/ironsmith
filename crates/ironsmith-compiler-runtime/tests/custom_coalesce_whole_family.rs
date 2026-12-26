//! Complete operative Coalesce family, independent of reminder-seed associations.
#[path = "custom_final_next_wave_support.rs"] mod source;
use ironsmith::{CardDefinition,GameState,ObjectId,PlayerId,Zone};
use ironsmith::decision::{compute_legal_actions,LegalAction,SelectFirstDecisionMaker};
const A:PlayerId=PlayerId(0);
fn fixture()->serde_json::Value {
    serde_json::from_str(include_str!("../../../fixtures/custom_mechanics/coalesce-complete-source-fulfillment.json")).unwrap()
}
fn actual_card(key:&str)->serde_json::Value {
    fixture()["mechanics"].as_array().unwrap().iter()
        .flat_map(|row|row["representative_cards"].as_array().unwrap())
        .find(|card|card["source_card_key"]==key).unwrap().clone()
}
fn cast(game:&mut GameState,source:ObjectId) {
    use ironsmith::game_loop::{PriorityLoopState,PriorityResponse,apply_priority_response_with_dm,apply_decision_context_with_dm};
    let action=compute_legal_actions(game,A).unwrap().into_iter().find(|action|matches!(action,LegalAction::CastSpell{spell_id,..}if *spell_id==source)).unwrap();
    let mut state=PriorityLoopState::new(2);let mut queue=ironsmith::triggers::TriggerQueue::new();let mut dm=SelectFirstDecisionMaker;
    let mut progress=apply_priority_response_with_dm(game,&mut queue,&mut state,&PriorityResponse::PriorityAction(action),&mut dm).unwrap();
    for _ in 0..64 {
        if !state.has_pending_action() {break;}
        let ironsmith::GameProgress::NeedsDecisionCtx(context)=progress else {panic!("{progress:?}");};
        progress=apply_decision_context_with_dm(game,&mut queue,&mut state,&context,&mut dm).unwrap();
    }
    assert!(!state.has_pending_action());
}
fn setup(definition:&CardDefinition,green:u32)->(GameState,ObjectId) {
    let mut game=GameState::new(vec!["A".into(),"B".into()],20);
    game.turn.active_player=A;game.turn.priority_player=Some(A);game.turn.phase=ironsmith::Phase::FirstMain;game.turn.step=None;
    game.register_linked_face_definition(definition);
    let source=game.create_object_from_definition(definition,A,Zone::Graveyard);
    game.player_mut(A).unwrap().mana_pool.add(ironsmith::mana::ManaSymbol::Green,green);
    (game,source)
}
fn basic_land()->CardDefinition {
    ironsmith_compiler_runtime::compile_to_runtime_definition("Source search control","Type: Basic Land — Forest",false).unwrap()
}
