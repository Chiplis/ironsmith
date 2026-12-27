//! Exact source-owned copy substitution, independent native and artifact routes.
#[path = "custom_final_next_wave_support.rs"]
mod custom_final_next_wave_support;
use ironsmith::CardDefinition;
fn definitions(source:&serde_json::Value)->[CardDefinition;2]{custom_final_next_wave_support::definitions(source).unwrap_or_else(|error|panic!("{}: {error}",source["name"]))}
fn provider(name:&str,definition_name:&str,text:&str)->serde_json::Value{serde_json::json!({
 "name":name,"executable_text":format!("Type: Enchantment\nIf a player would copy a spell or cast a copy, they copy the card named {definition_name} instead of anything else."),
 "supplied_card_definitions":[{"name":definition_name,"text":text,"customKeywordIdentities":[],"customKeywordPayments":[],"customSubtypes":[]}]
})}
#[test]
fn source_replacement_missing_supplied_definition_never_uses_global_card_catalog(){
 let source=serde_json::json!({"name":"Independent missing provider","executable_text":"Type: Enchantment\nIf a player would copy a spell or cast a copy, they copy the card named Lightning Bolt instead of anything else."});
 assert!(custom_final_next_wave_support::definitions(&source).is_err());
}
