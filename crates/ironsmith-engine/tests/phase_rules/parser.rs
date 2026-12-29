use ironsmith_compiler_runtime::compile_to_runtime_definition;

fn rejects(name: &str, text: &str) {
    assert!(
        compile_to_runtime_definition(name, text, false).is_err(),
        "strict compilation silently changed the meaning of {text}"
    );
}

#[test]
fn phase_rules_fractional_stats_cannot_disappear() {
    rejects("Vile Bile", "Type: Creature — Ooze\nPower/Toughness: 2½/2½");
    rejects("Test", "Type: Creature — Ooze\nPower/Toughness: 1/0.5");
    compile_to_runtime_definition("Test", "Type: Creature — Ooze\nPower/Toughness: 2/2", false)
        .unwrap();
}

#[test]
fn phase_rules_fractional_mana_cannot_round_down() {
    rejects(
        "City of Ass",
        "Type: Land\nThis land enters tapped.\n{T}: Add one and one-half mana of any one color.",
    );
    compile_to_runtime_definition(
        "Test",
        "Type: Land\n{T}: Add one mana of any one color.",
        false,
    )
    .unwrap();
}

#[test]
fn phase_rules_supertype_assertion_cannot_swallow_prior_grant() {
    rejects(
        "Robby, Another Dwarf",
        "Type: Creature\nDwarf creature spells, legendary creature spells, and Equipment spells you cast have squad {2}. Tokens created this way aren't legendary.",
    );
    compile_to_runtime_definition(
        "Test",
        "Type: Creature\nTokens you control aren't legendary.",
        false,
    )
    .unwrap();
}

#[test]
fn phase_rules_booster_opening_cannot_be_skipped() {
    rejects(
        "Booster Tutor",
        "Type: Instant\nOpen a sealed Magic booster pack, reveal the cards, and put one of them into your hand.",
    );
}

#[test]
fn phase_rules_named_conjure_cannot_be_absorbed_into_trigger() {
    rejects(
        "Calim, Djinn Emperor",
        "Type: Creature\nWhen you discard Calim, conjure a card named Calim, Djinn Emperor into your library seventh from the top.",
    );
}

#[test]
fn phase_rules_seek_cannot_disappear_before_a_move() {
    use ironsmith::{GameState, PlayerId, StackEntry, Zone, decision::SelectFirstDecisionMaker};
    let spell = compile_to_runtime_definition(
        "Variable Solutions",
        "Type: Sorcery\nIf X is 1, seek a basic land card and put it onto the battlefield tapped.\nIf X is 2, each opponent sacrifices an artifact of their choice.",
        false,
    ).unwrap();
    let island =
        compile_to_runtime_definition("Island", "Type: Basic Land — Island", false).unwrap();
    let forest =
        compile_to_runtime_definition("Forest", "Type: Basic Land — Forest", false).unwrap();
    let player = PlayerId(0);
    for (x, has_match) in [(0, true), (1, true), (1, false)] {
        let mut game = GameState::new(vec!["A".into(), "B".into()], 20);
        let original = game.create_object_from_definition(&forest, player, Zone::Hand);
        if has_match {
            game.create_object_from_definition(&island, player, Zone::Library);
        }
        let source = game.create_object_from_definition(&spell, player, Zone::Stack);
        game.object_mut(source).unwrap().x_value = Some(x);
        game.push_to_stack(StackEntry::new(source, player).with_x(x));
        ironsmith::game_loop::resolve_stack_entry_with(&mut game, &mut SelectFirstDecisionMaker)
            .unwrap()
            .expect_complete();
        assert_eq!(game.players[0].hand, vec![original]);
        if x == 0 || !has_match {
            assert!(game.battlefield.is_empty());
            assert_eq!(game.players[0].library.len(), usize::from(has_match));
        } else {
            assert_eq!(game.battlefield.len(), 1);
            let id = game.battlefield[0];
            assert_eq!(game.object(id).unwrap().name, "Island");
            assert!(game.is_tapped(id));
        }
    }
}
