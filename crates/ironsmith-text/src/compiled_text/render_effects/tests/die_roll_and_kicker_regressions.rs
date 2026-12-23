use super::*;

fn render_creature(name: &str, text: &str) -> String {
    let card = crate::CardDefinitionBuilder::new(crate::ids::CardId::new(), name)
        .card_types(vec![CardType::Creature])
        .parse_text(text)
        .unwrap();
    crate::compiled_text::compiled_text_lines(&card).join("\n")
}

#[test]
fn delina_wild_mage_reuses_the_first_token_description() {
    let text = concat!(
        "Whenever Delina attacks, choose target creature you control, then roll a d20.\n",
        "1—14 | Create a tapped and attacking token that's a copy of that creature, ",
        "except it's not legendary and it has \"At end of combat, exile this token.\"\n",
        "15—20 | Create one of those tokens. You may roll again."
    );
    let rendered = render_creature("Delina, Wild Mage", text);
    assert!(
        rendered.contains("At end of combat, exile this token."),
        "{rendered}"
    );
    assert!(
        rendered.ends_with("15—20 | Create one of those tokens. You may roll again."),
        "{rendered}"
    );
}

#[test]
fn sphinx_of_lost_truths_preserves_negated_kicker_condition() {
    let text = "Kicker {1}{U}\nFlying\nWhen this creature enters, draw three cards. Then if it wasn't kicked, discard three cards.";
    assert_eq!(render_creature("Sphinx of Lost Truths", text), text);
}
