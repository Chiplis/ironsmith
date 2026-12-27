//! Identity-independent transformed graveyard casting and printed back replacement.
const RULES: &str = "You may cast this card transformed from your graveyard by paying {1}{G} rather than paying its mana cost.";
#[test]
fn transformed_permission_rejects_unread_price_and_riders() {
    for rules in [RULES.replace("{1}{G}", "a banana"), format!("{RULES} Remember an impossible thing.")] {
        assert!(ironsmith_compiler::word_claims::with_enforcement_options(true, true, || ironsmith_compiler_runtime::compile_to_runtime_definition("Unread permission", &format!("Type: Creature\nPower/Toughness: 1/1\n{rules}"), false)).is_err());
    }
}
