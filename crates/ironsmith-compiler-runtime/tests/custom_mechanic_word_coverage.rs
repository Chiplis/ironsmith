//! Regression for the custom Ambush reminder previously accepted as a global discount.
use ironsmith_compiler_runtime::compile_to_runtime_definition;

#[test]
fn ambush_does_not_silently_discard_casting_and_entry_rules() {
    // Actual compileDraftInput expansion of Ambush {3}{R}, with its named cost bound.
    let rules = "During your declare attackers step, you may cast this spell for {3}{R}. It costs {1} less for each attacking creature. This creature enters tapped and attacking.";
    let text =
        format!("Mana cost: {{6}}{{R}}\nType: Creature — Human\nPower/Toughness: 3/3\n{rules}");
    let result = ironsmith_compiler::word_claims::with_enforcement_options(true, true, || {
        compile_to_runtime_definition("Ambush Test", &text, false)
    });
    let filter_only =
        ironsmith_compiler::word_claims::with_enforcement_options(true, false, || {
            compile_to_runtime_definition("Ambush Test", &text, false)
        });
    match filter_only {
        Err(error) => println!("Filter-only coverage: {error}"),
        Ok(definition) => println!(
            "Filter-only coverage ACCEPTED ({} alternative casting methods): {}",
            definition.alternative_casts.len(),
            ironsmith_text::compiled_text_lines(&definition).join("\n")
        ),
    }
    match result {
        Err(error) => {
            let diagnostic = error.to_string();
            // Either coverage check may be the first to reject the
            // unmodeled casting window, discount and attacking entry.
            assert!(
                diagnostic.contains("object filter does not read 'enters'")
                    || diagnostic.contains("no reader reads 'declare attackers step"),
                "Unexpected rejection: {diagnostic}"
            );
            println!("Original Ambush with both coverage checks: {diagnostic}");
        }
        Ok(definition) => panic!(
            "Ambush was accepted with {} alternative casting methods. Verify timing, its own discount, and attacking entry: {}",
            definition.alternative_casts.len(),
            ironsmith_text::compiled_text_lines(&definition).join("\n")
        ),
    }
}

#[test]
fn unknown_price_riders_and_filter_qualifiers_are_not_silently_consumed() {
    for rider in [
        "This cost is reduced by {1} for each imaginary creature.",
        "If you cast this spell this way, it enters tapped and draws a card.",
        "This cost is reduced by {1} for each attacking creature. You win the potato.",
    ] {
        let result = ironsmith_compiler::word_claims::with_enforcement_options(true, true, || {
            compile_to_runtime_definition(
                "Bad price",
                &format!(
                    "Type: Creature\nPower/Toughness: 2/2\nYou may cast this spell from your hand for {{R}} rather than pay its mana cost. {rider}"
                ),
                false,
            )
        });
        assert!(result.is_err(), "unrecognized rider was accepted: {rider}");
    }
}
