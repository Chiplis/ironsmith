//! Selected front-face spell resolution followed by transformed battlefield entry.
const RULES: &str = "You may cast this spell from your graveyard for {1}{G} rather than pay its mana cost. If you cast this spell this way, put it onto the battlefield transformed as it resolves. If this spell would leave the stack other than being put onto the battlefield, exile it instead. If the permanent this spell becomes would leave the battlefield, exile it instead.";
#[test]
fn unknown_selected_replacement_tail_is_not_silently_discarded() {
    for rules in [
        RULES.replace("exile it instead.", "exile it instead {2}."),
        format!("{RULES} Also remember seven impossible things."),
        "You may cast this card from your graveyard transformed for a banana. If this spell would leave the stack other than being put onto the battlefield, exile it instead.".into(),
        format!("{RULES} If the permanent this spell becomes would leave the battlefield, draw seven cards instead."),
    ] {
        let text = format!("Type: Instant\nYou gain 1 life.\n{rules}");
        let result = ironsmith_compiler::word_claims::with_enforcement_options(true, true, || ironsmith_compiler_runtime::compile_to_runtime_definition("Unknown rider", &text, false));
        assert!(result.is_err(), "unsupported combined program compiled: {rules}");
    }
}
