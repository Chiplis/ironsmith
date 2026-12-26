//! Complete source inventory; every native/artifact sibling is compiled independently.
#[path = "custom_final_next_wave_support.rs"]
mod source_support;
fn source_pairs(name: &str) -> Vec<(ironsmith::CardDefinition, ironsmith::CardDefinition)> {
    let fixture: serde_json::Value = serde_json::from_str(include_str!(
        "../../../fixtures/custom_mechanics/revolution-bless-complete.json"
    ))
    .unwrap();
    let card = fixture["mechanics"]
        .as_array()
        .unwrap()
        .iter()
        .flat_map(|row| row["representative_cards"].as_array().unwrap())
        .find(|card| card["name"] == name)
        .unwrap();
    let faces = source_support::linked_definitions(card).unwrap();
    assert_eq!(faces.len(), 2);
    vec![
        (faces[0][0].clone(), faces[1][0].clone()),
        (faces[0][1].clone(), faces[1][1].clone()),
    ]
}
