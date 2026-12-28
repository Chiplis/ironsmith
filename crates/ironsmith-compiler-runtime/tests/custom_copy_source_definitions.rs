//! Exact source-owned copy substitution, independent native and artifact routes.
#[path = "custom_final_next_wave_support.rs"]
mod custom_final_next_wave_support;
#[test]
fn source_replacement_missing_supplied_definition_never_uses_global_card_catalog(){
 let source=serde_json::json!({"name":"Independent missing provider","executable_text":"Type: Enchantment\nIf a player would copy a spell or cast a copy, they copy the card named Lightning Bolt instead of anything else."});
 assert!(custom_final_next_wave_support::definitions(&source).is_err());
}
