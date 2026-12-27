//! An exact copy property composes with arbitrary keyword identity, not payment.
// Public frozen-condition API: the engine's filter matcher is crate-private.
#[test]
fn old_filter_wire_defaults_do_not_reclassify_objects_as_copies(){
 let value=serde_json::to_value(ironsmith_core::ObjectFilter::default()).unwrap();assert!(value.get("spell_copy").is_none());let decoded:ironsmith_core::ObjectFilter=serde_json::from_value(value).unwrap();assert!(!decoded.spell_copy);
}
