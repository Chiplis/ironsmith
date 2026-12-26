//! Full linked source transport and exact physical-definition provenance.
#[path = "custom_final_next_wave_support.rs"]
mod source_support;
use ironsmith::effects::{EffectContext, execute_effect};
use ironsmith::target::ChooseSpec;
use ironsmith::{CardDefinition, Effect, GameState, PlayerId, Zone};
const A: PlayerId = PlayerId(0);
const B: PlayerId = PlayerId(1);
fn pairs() -> [(CardDefinition, CardDefinition); 2] {
    let fixture: serde_json::Value = serde_json::from_str(include_str!(
        "../../../fixtures/custom_mechanics/revolution-experience-source.json"
    ))
    .unwrap();
    let card = &fixture["mechanics"][0]["representative_cards"][0];
    let faces = source_support::linked_definitions(card).unwrap();
    assert_eq!(faces.len(), 2);
    [
        (faces[0][0].clone(), faces[1][0].clone()),
        (faces[0][1].clone(), faces[1][1].clone()),
    ]
}
