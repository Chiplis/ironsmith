//! Generic selected sacrifice prices compose origin, payment and discount riders.
#[test]
fn sacrifice_discount_rider_rejects_missing_or_ambiguous_sacrifice_payment() {
    for cost in [
        "{4}",
        "{4} and sacrifice two creatures",
        "{4} and sacrifice a creature and sacrifice an artifact",
    ] {
        let text = format!(
            "Type: Artifact\nYou may cast this spell from your hand for {cost} rather than pay its mana cost. This cost is reduced by an amount of generic mana equal to the sacrificed permanent's mana value."
        );
        assert!(
            ironsmith_compiler_runtime::compile_to_runtime_definition(
                "Invalid payment link",
                &text,
                false
            )
            .is_err()
        );
    }
}
