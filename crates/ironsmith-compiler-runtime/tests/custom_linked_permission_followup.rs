#[path = "custom_final_next_wave_support.rs"]
mod source_support;
use ironsmith::{GameState, PlayerId, Zone};
const A: PlayerId = PlayerId(0);
const B: PlayerId = PlayerId(1);
fn defs(name: &str, text: &str) -> [ironsmith::CardDefinition; 2] {
    source_support::definitions(&serde_json::json!({"name":name,"executable_text":text})).unwrap()
}
