//! Actual Mayar source: existing kind-specific inheritance with a designation selector.
#[path = "custom_final_next_wave_support.rs"]
mod source_support;
use ironsmith::decision::{
    DecisionMaker, LegalAction, SelectFirstDecisionMaker, compute_legal_actions,
};
use ironsmith::{CardDefinition, GameState, ObjectId, PlayerId, Zone};
const A: PlayerId = PlayerId(0);
const B: PlayerId = PlayerId(1);
fn compile(name: &str, text: &str, keyword: Option<&str>) -> [CardDefinition; 2] {
    source_support::definitions(&serde_json::json!({"name":name,"executable_text":text,"custom_keyword_identities":keyword.into_iter().collect::<Vec<_>>()})).unwrap()
}
fn definitions() -> [CardDefinition; 2] {
    let fixture:serde_json::Value=serde_json::from_str(include_str!("../../../fixtures/custom_mechanics/msem-recursive-next-wave.json")).unwrap();
    let card = &fixture["mechanics"][0]["representative_cards"][0];
    assert_eq!(card["id"], "Mayar, Nullcrowned_BTB");
    compile(
        card["name"].as_str().unwrap(),
        card["executable_text"].as_str().unwrap(),
        Some("breach"),
    )
}
struct Accept;
impl DecisionMaker for Accept {
    fn decide_boolean(
        &mut self,
        _: &GameState,
        _: &ironsmith::decisions::context::BooleanContext,
    ) -> bool {
        true
    }
}
fn settle(game: &mut GameState) {
    let mut dm = Accept;
    for _ in 0..16 {
        let mut q = ironsmith::triggers::TriggerQueue::new();
        ironsmith::game_loop::drain_pending_trigger_events_with_dm(game, &mut q, &mut dm).unwrap();
        ironsmith::game_loop::put_triggers_on_stack_with_dm(game, &mut q, &mut dm).unwrap();
        if game.stack.is_empty() {
            return;
        }
        while !game.stack.is_empty() {
            ironsmith::game_loop::resolve_stack_entry_with(game, &mut dm).unwrap().expect_complete();
        }
    }
    panic!("recursive collection did not settle");
}
fn add(
    game: &mut GameState,
    name: &str,
    text: &str,
    owner: PlayerId,
    keyword: Option<&str>,
) -> ObjectId {
    game.create_object_from_definition(&compile(name, text, keyword)[0], owner, Zone::Battlefield)
}
