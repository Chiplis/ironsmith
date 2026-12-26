//! Exact-source Foreshadow, direct and artifact; parent owns execution.
#[path = "custom_final_next_wave_support.rs"]
mod source_support;
use ironsmith::{CardDefinition, GameState, PlayerId, Zone};
const A: PlayerId = PlayerId(0);
fn definitions() -> [CardDefinition; 2] {
    let fixture:serde_json::Value=serde_json::from_str(include_str!("../../../fixtures/custom_mechanics/msem-foreshadow-next-wave.json")).unwrap();
    let row = &fixture["mechanics"][0];
    let card = &row["representative_cards"][0];
    assert!(card["executable_text"].is_string(), "{card}");
    source_support::definitions(card).unwrap()
}
