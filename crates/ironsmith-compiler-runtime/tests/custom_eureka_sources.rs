//! Full raw Eureka family and source-defined token choices, without runtime name dispatch.
#[path = "custom_final_next_wave_support.rs"]
mod source;
fn fixture() -> serde_json::Value {
    serde_json::from_str(include_str!(
        "../../../fixtures/custom_mechanics/msem-eureka-complete.json"
    ))
    .unwrap()
}
#[test]
fn missing_formal_token_blueprint_cannot_fall_back_to_an_empty_named_artifact() {
    let data = fixture();
    let mut card = data["mechanics"][0]["representative_cards"][0].clone();
    assert!(card["executable_text"].is_string());
    card["custom_token_definitions"]
        .as_array_mut()
        .unwrap()
        .pop();
    assert!(source::definitions(&card).is_err());
}
