//! Spirited invokes a current activated occurrence through the real activation
//! pipeline, with its complete cost waived and its restrictions retained.
use ironsmith::Effect;
#[path="custom_final_next_wave_support.rs"] mod source_routes;
#[test]
fn chosen_type_does_not_reuse_an_obsolete_domain_across_an_optional_choice() {
    let prefix = "Type: Instant\nChoose artifact or enchantment. You may choose a creature type. ";
    let ambiguous = format!("{prefix}Target nonland permanent becomes the chosen type in addition to its other types until end of turn.");
    assert!(ironsmith_compiler_runtime::compile_to_runtime_definition("Ambiguous choice", &ambiguous, false).is_err());
    let explicit = format!("{prefix}Target creature becomes the chosen creature type in addition to its other types until end of turn.");
    source_routes::definitions(&serde_json::json!({"name":"Explicit domain","executable_text":explicit})).unwrap();
}

#[test]
fn explicit_chosen_card_type_text_retains_its_typed_domain_on_both_routes() {
    let text = "Type: Instant\nChoose artifact or enchantment. Target nonland permanent becomes the chosen card type in addition to its other types until end of turn.";
    for definition in source_routes::definitions(&serde_json::json!({"name":"Explicit card domain","executable_text":text})).unwrap() {
        fn has_card_domain(effect: &Effect) -> bool {
            if let Some(change) = effect.downcast_ref::<ironsmith::effects::BecomeCreatureTypeChoiceEffect>() {
                return change.use_source_chosen_type && change.use_source_chosen_card_type;
            }
            let mut found = false;
            effect.visit_child_effects(&mut |child| found |= has_card_domain(child));
            found
        }
        assert!(definition.spell_effect.as_ref().unwrap().all_effects_owned().iter().any(has_card_domain));
    }
}
