use super::*;
use ironsmith::snapshot::ObjectSnapshot;
use ironsmith_registry_test::CardRegistryArtifactExt;

#[test]
fn choice_step_quotes_the_compiled_trigger_during_replay() {
    let _guard = crate::test_id_counter_guard();
    let mut game = GameState::new(vec!["Alice".into(), "Bob".into()], 20);
    let alice = PlayerId::from_index(0);
    let (artifact, _) = ironsmith_registry_test::compile_to_artifact(
        "Dáin's Company",
        "Mana cost: {1}{R}{W}\nType: Creature — Dwarf Warrior\nPower/Toughness: 3/3\nThis creature has lifelink as long as you control another Dwarf.\nWhen this creature enters, look at the top four cards of your library. You may reveal a Dwarf or Equipment card from among them and put it into your hand. Put the rest on the bottom of your library in a random order.",
        false,
    ).unwrap();
    let mut registry = ironsmith::cards::CardRegistry::new();
    registry.register_compiled_artifact(&artifact).unwrap();
    let definition = registry.get("Dáin's Company").unwrap();
    let source = game.create_object_from_definition(definition, alice, Zone::Battlefield);
    for _ in 0..4 {
        game.create_object_from_definition(definition, alice, Zone::Library);
    }
    let captured = ObjectSnapshot::from_object(game.object(source).unwrap(), &game);
    let trigger = captured
        .abilities
        .iter()
        .find_map(|ability| match &ability.kind {
            ironsmith::ability::AbilityKind::Triggered(trigger) => Some(trigger),
            _ => None,
        })
        .unwrap();
    game.push_to_stack(
        StackEntry::ability(source, alice, trigger.effects.clone())
            .with_trigger_identity(ironsmith::triggers::compute_trigger_identity(trigger))
            .with_source_snapshot(captured),
    );
    let mut dm = WasmReplayDecisionMaker::new(&[]);
    ironsmith::game_loop::resolve_stack_entry_with(&mut game, &mut dm)
        .unwrap()
        .expect_pending();
    let (ctx, viewed, _, pending_game) = dm.finish();
    let ctx = ctx.unwrap();
    let view = |player| {
        serde_json::to_value(DecisionView::from_context(
            pending_game.as_deref().unwrap_or(&game),
            &ctx,
            player,
            viewed.as_ref(),
            None,
        ))
        .unwrap()
    };
    let choice = view(alice);
    assert_eq!(choice["kind"], "select_objects");
    assert_eq!(choice["min"], 0);
    assert_eq!(choice["max"], 1);
    let quote = choice["choice_step"]["text"]
        .as_str()
        .expect("compiled instruction");
    assert!(definition.canonical_text.contains(quote));
    assert!(
        quote.starts_with("You may reveal")
            && quote.contains("Dwarf")
            && quote.contains("Equipment")
            && quote.ends_with("into your hand."),
        "{quote}"
    );
    assert!(view(PlayerId::from_index(1)).get("choice_step").is_none());
}

#[test]
fn choice_step_tracks_ordered_destinations_across_replay() {
    let _guard = crate::test_id_counter_guard();
    let alice = PlayerId::from_index(0);
    let (artifact, _) = ironsmith_registry_test::compile_to_artifact(
        "Ordered picks",
        "Mana cost: {1}{U}\nType: Instant\nLook at the top three cards of your library. Put one of those cards into your hand, one on top of your library, and one on the bottom of your library.",
        false,
    ).unwrap();
    let mut registry = ironsmith::cards::CardRegistry::new();
    registry.register_compiled_artifact(&artifact).unwrap();
    let definition = registry.get("Ordered picks").unwrap();
    let labels = [
        "Put into your hand",
        "Put on top of your library",
        "Put on the bottom of your library",
    ];
    for (card_count, auto_select, prompts) in
        [(3, true, 2), (2, true, 1), (1, true, 0), (3, false, 3)]
    {
        let mut game = GameState::new(vec!["Alice".into(), "Bob".into()], 20);
        game.set_auto_choose_single_object_decisions(auto_select);
        let spell = game.create_object_from_definition(definition, alice, Zone::Stack);
        game.push_to_stack(StackEntry::new(spell, alice));
        let mut remaining = (0..card_count)
            .map(|_| game.create_object_from_definition(definition, alice, Zone::Library))
            .collect::<Vec<_>>();
        let mut answers = Vec::new();
        for (index, label) in labels.iter().take(prompts).enumerate() {
            let mut replay = game.clone();
            let mut dm = WasmReplayDecisionMaker::new(&answers);
            ironsmith::game_loop::resolve_stack_entry_with(&mut replay, &mut dm)
                .unwrap()
                .expect_pending();
            let (ctx, viewed, _, pending_game) = dm.finish();
            let ctx = ctx.unwrap();
            let view = serde_json::to_value(DecisionView::from_context(
                pending_game.as_deref().unwrap_or(&replay),
                &ctx,
                alice,
                viewed.as_ref(),
                None,
            ))
            .unwrap();
            assert_eq!(
                view["choice_step"],
                serde_json::json!({
                    "current": index + 1, "total": prompts, "text": label,
                }),
                "{view}"
            );
            let DecisionContext::SelectObjects(objects) = ctx else {
                panic!("expected card choice")
            };
            assert_eq!(objects.candidates.len(), remaining.len());
            assert!(
                objects
                    .candidates
                    .iter()
                    .all(|object| remaining.contains(&object.id))
            );
            let chosen = remaining.pop().unwrap();
            answers.push(ReplayDecisionAnswer::Objects(vec![chosen]));
        }
        // The last card needs no extra answer when automatic selection is enabled.
        let mut dm = WasmReplayDecisionMaker::new(&answers);
        ironsmith::game_loop::resolve_stack_entry_with(&mut game, &mut dm)
            .unwrap()
            .expect_complete();
        assert!(!dm.awaiting_choice());
        assert_eq!(game.player(alice).unwrap().hand.len(), 1);
        assert_eq!(game.player(alice).unwrap().library.len(), card_count - 1);
    }
}

#[test]
fn choice_step_declining_the_first_offer_advances_to_the_second_clause() {
    let _guard = crate::test_id_counter_guard();
    let mut game = GameState::new(vec!["Alice".into(), "Bob".into()], 20);
    let alice = PlayerId::from_index(0);
    let (artifact, _) = ironsmith_registry_test::compile_to_artifact(
        "Two offers",
        "Mana cost: {1}{U}\nType: Sorcery\nYou may draw a card. You may draw two cards.",
        false,
    )
    .unwrap();
    let mut registry = ironsmith::cards::CardRegistry::new();
    registry.register_compiled_artifact(&artifact).unwrap();
    let spell =
        game.create_object_from_definition(registry.get("Two offers").unwrap(), alice, Zone::Stack);
    game.push_to_stack(StackEntry::new(spell, alice));
    let mut dm = WasmReplayDecisionMaker::new(&[ReplayDecisionAnswer::Boolean(false)]);
    ironsmith::game_loop::resolve_stack_entry_with(&mut game, &mut dm)
        .unwrap()
        .expect_pending();
    let (ctx, _, _, _) = dm.finish();
    // The displayed step must survive rollback of the temporarily active scope.
    let view = serde_json::to_value(DecisionView::from_context(
        &game,
        &ctx.unwrap(),
        alice,
        None,
        None,
    ))
    .unwrap();
    assert_eq!(view["kind"], "select_options");
    assert_eq!(
        view["choice_step"],
        serde_json::json!({
            "current": 2, "total": 2, "text": "You may draw two cards.",
        })
    );
}
