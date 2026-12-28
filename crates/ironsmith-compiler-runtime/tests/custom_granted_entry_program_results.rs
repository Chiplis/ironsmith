//! Complete quoted entry programs keep their own sacrifice-result scope.
#[path = "custom_final_next_wave_support.rs"] mod routes;
#[test]
fn quoted_entry_counter_without_local_producer_does_not_borrow_enclosing_spell_result() {
 let source=serde_json::json!({"name":"Missing local producer","executable_text":"Mana cost: {G}\nType: Instant\nCreate a 1/1 green Squirrel creature token.\nThe next creature spell you cast this turn can be cast as though it had flash. As you cast that spell, it gains \"As this permanent enters, this permanent enters with that many +1/+1 counters on it.\"."});
 assert!(routes::definitions(&source).is_err(),"the outer token creation cannot satisfy a missing entry-program result");
}
