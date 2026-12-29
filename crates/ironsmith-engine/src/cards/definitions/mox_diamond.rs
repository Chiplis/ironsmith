//! Mox Diamond card definition.

use super::CardDefinitionBuilder;
use crate::cards::CardDefinition;
use crate::ids::CardId;
use crate::mana::ManaCost;
use crate::types::CardType;

/// Creates the Mox Diamond card definition.
///
/// Mox Diamond {0}
/// Artifact
/// If Mox Diamond would enter the battlefield, you may discard a land card instead.
/// If you do, put Mox Diamond onto the battlefield. If you don't, put it into its
/// owner's graveyard.
/// {T}: Add one mana of any color.
pub fn mox_diamond() -> CardDefinition {
    CardDefinitionBuilder::new(CardId::new(), "Mox Diamond")
        .mana_cost(ManaCost::new())
        .card_types(vec![CardType::Artifact])
        .parse_text("If Mox Diamond would enter the battlefield, you may discard a land card instead. If you do, put Mox Diamond onto the battlefield. If you don't, put it into its owner's graveyard.\n{T}: Add one mana of any color.")
        .expect("Card text should be supported")
}

#[cfg(all(test, ironsmith_runtime_parser_tests))]
mod tests {
    use super::*;
    use crate::ability::AbilityKind;
    use crate::card::CardBuilder;
    use crate::effects::EffectExecutor;
    use crate::effects::ExecutionContext;
    use crate::effects::mana::AddManaOfAnyColorEffect;
    use crate::game_state::GameState;
    use crate::ids::PlayerId;
    use crate::zone::Zone;

    fn setup_game() -> GameState {
        crate::tests::test_helpers::setup_two_player_game()
    }

    fn create_land_in_hand(game: &mut GameState, owner: PlayerId) -> crate::ids::ObjectId {
        let card = CardBuilder::new(CardId::new(), "Mountain")
            .card_types(vec![CardType::Land])
            .build();
        game.create_object_from_card(&card, owner, Zone::Hand)
    }

    // =========================================================================
    // Basic Properties Tests
    // =========================================================================

    #[cfg(ironsmith_runtime_parser_tests)]
    #[test]
    fn test_mox_diamond_basic_properties() {
        let def = mox_diamond();

        // Check name
        assert_eq!(def.name(), "Mox Diamond");

        // Check it's an artifact
        assert!(def.card.is_artifact());
        assert!(def.card.card_types.contains(&CardType::Artifact));

        // Check mana cost is {0}
        assert_eq!(def.card.mana_value(), 0);

        // Check it's colorless
        assert_eq!(def.card.colors().count(), 0);
    }

    #[cfg(ironsmith_runtime_parser_tests)]
    #[test]
    fn test_mox_diamond_has_two_abilities() {
        let def = mox_diamond();

        // Should have 2 abilities: static (ETB replacement) and mana
        assert_eq!(def.abilities.len(), 2);
    }

    #[cfg(ironsmith_runtime_parser_tests)]
    #[test]
    fn test_mox_diamond_has_static_ability() {
        use crate::static_abilities::StaticAbilityId;
        let def = mox_diamond();

        // First ability should be a static ability for the ETB replacement
        assert!(matches!(def.abilities[0].kind, AbilityKind::Static(_)));

        if let AbilityKind::Static(static_ability) = &def.abilities[0].kind {
            assert!(
                static_ability.id() == StaticAbilityId::DiscardOrRedirectReplacement,
                "Should be a DiscardOrRedirectReplacement ability"
            );
        }
    }

    #[cfg(ironsmith_runtime_parser_tests)]
    #[test]
    fn test_mox_diamond_has_mana_ability() {
        let def = mox_diamond();

        // Second ability should be a mana ability
        assert!(def.abilities[1].is_mana_ability());

        if let AbilityKind::Activated(mana_ability) = &def.abilities[1].kind {
            assert!(mana_ability.is_mana_ability());
            // Should have tap cost
            assert!(mana_ability.has_tap_cost());
            // Should have effects (add mana of any color)
            assert!(!mana_ability.effects.is_empty());
        }
    }

    // =========================================================================
    // Mana Production Tests
    // =========================================================================

    #[cfg(ironsmith_runtime_parser_tests)]
    #[test]
    fn test_mox_diamond_mana_ability_produces_any_color() {
        let mut game = setup_game();
        let alice = PlayerId::from_index(0);

        // Create Mox Diamond on battlefield (assuming ETB replacement was satisfied)
        let def = mox_diamond();
        let mox_id = game.create_object_from_definition(&def, alice, Zone::Battlefield);

        // Execute the mana ability effect
        let mut ctx = ExecutionContext::new_default(mox_id, alice);
        let effect = AddManaOfAnyColorEffect::you(1);
        let result = EffectExecutor::execute(&effect, &mut game, &mut ctx).unwrap();

        // Should produce 1 mana (SelectFirstDecisionMaker chooses the first WUBRG color)
        assert_eq!(result.value, crate::effect::OutcomeValue::Count(1));
        assert_eq!(game.player(alice).unwrap().mana_pool.white, 1);
    }

    #[cfg(ironsmith_runtime_parser_tests)]
    #[test]
    fn test_mox_diamond_can_tap_for_mana_immediately() {
        let mut game = setup_game();
        let alice = PlayerId::from_index(0);

        // Create Mox Diamond on battlefield
        let def = mox_diamond();
        let mox_id = game.create_object_from_definition(&def, alice, Zone::Battlefield);

        let obj = game.object(mox_id).unwrap();

        // Artifacts (non-creatures) are not affected by summoning sickness
        assert!(!obj.is_creature(), "Mox Diamond is not a creature");

        // Verify it has the mana ability
        let mana_ability = obj.abilities.iter().find(|a| a.is_mana_ability());
        assert!(mana_ability.is_some(), "Should have a mana ability");
    }

    // =========================================================================
    // ETB Replacement Effect Tests
    // (These test the expected behavior - actual implementation in game loop)
    // =========================================================================

    #[cfg(ironsmith_runtime_parser_tests)]
    #[test]
    fn test_mox_diamond_has_etb_replacement_marker() {
        let def = mox_diamond();

        // The card should have a static ability with an ETB replacement effect
        use crate::static_abilities::StaticAbilityId;
        let has_discard_replacement = def.abilities.iter().any(|a| {
            if let AbilityKind::Static(s) = &a.kind {
                s.id() == StaticAbilityId::DiscardOrRedirectReplacement
            } else {
                false
            }
        });
        assert!(
            has_discard_replacement,
            "Should have DiscardOrRedirectReplacement static ability"
        );
    }

    #[cfg(ironsmith_runtime_parser_tests)]
    #[test]
    fn test_mox_diamond_oracle_text() {
        let def = mox_diamond();

        assert!(
            crate::runtime_display::debug_compiled_lines(&def)
                .join("\n")
                .contains("discard a land card")
        );
        assert!(
            crate::runtime_display::debug_compiled_lines(&def)
                .join("\n")
                .contains("graveyard")
        );
        assert!(
            crate::runtime_display::debug_compiled_lines(&def)
                .join("\n")
                .contains("any color")
        );
    }

    #[cfg(ironsmith_runtime_parser_tests)]
    #[test]
    fn test_mox_diamond_static_display_keeps_land_restriction() {
        let def = mox_diamond();
        let static_display = match &def.abilities[0].kind {
            AbilityKind::Static(static_ability) => static_ability.display().to_ascii_lowercase(),
            other => panic!("expected static ability, got {other:?}"),
        };

        assert!(
            static_display.contains("discard a land card"),
            "expected land discard restriction in static display, got: {static_display}"
        );
        assert!(
            static_display.contains("its owner's graveyard"),
            "expected owner graveyard redirect in static display, got: {static_display}"
        );
    }

    // =========================================================================
    // Full ETB Replacement Effect Integration Tests
    // =========================================================================

    use crate::decision::{DecisionMaker, LegalAction};
    use crate::decisions::context::{PriorityContext, SelectObjectsContext};
    use crate::ids::ObjectId;

    /// A decision maker that tracks decisions and can be configured for Mox Diamond tests.
    struct MoxDiamondTestDecisionMaker {
        /// If true, discard the first available land for Mox Diamond.
        /// If false, decline (which means Mox Diamond goes to graveyard).
        discard_land: bool,
        /// Record of decisions made.
        decisions_made: Vec<String>,
    }

    impl MoxDiamondTestDecisionMaker {
        fn new(discard_land: bool) -> Self {
            Self {
                discard_land,
                decisions_made: Vec::new(),
            }
        }
    }

    impl DecisionMaker for MoxDiamondTestDecisionMaker {
        fn decide_objects(
            &mut self,
            _game: &GameState,
            ctx: &SelectObjectsContext,
        ) -> Vec<ObjectId> {
            self.decisions_made
                .push(format!("ChooseCardToDiscard: {}", ctx.description));
            if self.discard_land && !ctx.candidates.is_empty() {
                // Discard the first legal land
                vec![ctx.candidates[0].id]
            } else {
                // Decline to discard
                vec![]
            }
        }

        fn decide_priority(&mut self, _game: &GameState, _ctx: &PriorityContext) -> LegalAction {
            LegalAction::PassPriority
        }
    }

    #[cfg(ironsmith_runtime_parser_tests)]
    #[test]
    fn test_mox_diamond_enters_when_land_discarded() {
        use crate::game_loop::resolve_stack_entry_with;

        let mut game = setup_game();
        let alice = PlayerId::from_index(0);

        // Create a land in Alice's hand
        let _land_id = create_land_in_hand(&mut game, alice);

        // Create Mox Diamond on the stack (simulating it being cast)
        let def = mox_diamond();
        let mox_id = game.create_object_from_definition(&def, alice, Zone::Stack);

        // Put it on the stack properly
        game.push_to_stack(crate::game_state::StackEntry {
            object_id: mox_id,
            controller: alice,
            provenance: crate::provenance::ProvNodeId::default(),
            targets: vec![],
            target_assignments: vec![],
            target_distributions: vec![],
            spliced_cards: vec![],
            x_value: None,
            iteration: Default::default(),
            activation_cost_has_x: false,
            activation_cost_has_tap: false,
            mana_spent_on_activation: Default::default(),
            activation_mana_budget: Default::default(),
            is_ability: false,
            ability_effects: None,
            linked_exile_owner: None,
            source_number_owner: None,
            mana_usage_restrictions: Vec::new(),
            mana_source_chosen_creature_type: None,
            optional_costs_paid: crate::cost::OptionalCostsPaid::default(),
            defending_player: None,
            defending_player_reference: None,
            chosen_player: None,
            casting_method: crate::alternative_cast::CastingMethod::Normal,
            chapter_ability_source: None,
            battle_defeat_source: None,
            source_stable_id: None,
            source_snapshot: None,
            source_name: None,
            intervening_if: None,
            triggering_event: None,
            event_value_amount: None,
            trigger_identity: None,
            ability_index: None,
            activation_origin: None,
            activation_definition: None,
            keyword_payment_contributions: vec![],
            crew_contributors: vec![],
            saddle_contributors: vec![],
            tagged_objects: std::collections::HashMap::new(),
            tagged_players: std::collections::HashMap::new(),
            chosen_modes: None,
            effect_outcomes: std::collections::HashMap::new(),
        });

        // Resolve with a decision maker that discards a land
        let mut dm = MoxDiamondTestDecisionMaker::new(true);
        let result = resolve_stack_entry_with(&mut game, &mut dm);
        assert!(result.is_ok(), "Resolution should succeed");

        // Verify Mox Diamond is on the battlefield (new ID after zone change)
        let mox_on_battlefield = game.battlefield.iter().any(|&id| {
            game.object(id)
                .map(|obj| obj.name == "Mox Diamond")
                .unwrap_or(false)
        });
        assert!(
            mox_on_battlefield,
            "Mox Diamond should be on the battlefield"
        );

        // Verify the land was discarded to graveyard
        let land_in_graveyard = game.player(alice).unwrap().graveyard.iter().any(|&id| {
            game.object(id)
                .map(|obj| obj.has_card_type(CardType::Land))
                .unwrap_or(false)
        });
        assert!(land_in_graveyard, "Land should be in graveyard");

        // Verify the decision was made
        assert!(
            !dm.decisions_made.is_empty(),
            "A decision should have been made"
        );
    }

    #[cfg(ironsmith_runtime_parser_tests)]
    #[test]
    fn test_mox_diamond_goes_to_graveyard_when_no_land_discarded() {
        use crate::game_loop::resolve_stack_entry_with;

        let mut game = setup_game();
        let alice = PlayerId::from_index(0);

        // Create a land in Alice's hand
        let land_id = create_land_in_hand(&mut game, alice);

        // Create Mox Diamond on the stack
        let def = mox_diamond();
        let mox_id = game.create_object_from_definition(&def, alice, Zone::Stack);

        // Put it on the stack
        game.push_to_stack(crate::game_state::StackEntry {
            object_id: mox_id,
            controller: alice,
            provenance: crate::provenance::ProvNodeId::default(),
            targets: vec![],
            target_assignments: vec![],
            target_distributions: vec![],
            spliced_cards: vec![],
            x_value: None,
            iteration: Default::default(),
            activation_cost_has_x: false,
            activation_cost_has_tap: false,
            mana_spent_on_activation: Default::default(),
            activation_mana_budget: Default::default(),
            is_ability: false,
            ability_effects: None,
            linked_exile_owner: None,
            source_number_owner: None,
            mana_usage_restrictions: Vec::new(),
            mana_source_chosen_creature_type: None,
            optional_costs_paid: crate::cost::OptionalCostsPaid::default(),
            defending_player: None,
            defending_player_reference: None,
            chosen_player: None,
            casting_method: crate::alternative_cast::CastingMethod::Normal,
            chapter_ability_source: None,
            battle_defeat_source: None,
            source_stable_id: None,
            source_snapshot: None,
            source_name: None,
            intervening_if: None,
            triggering_event: None,
            event_value_amount: None,
            trigger_identity: None,
            ability_index: None,
            activation_origin: None,
            activation_definition: None,
            keyword_payment_contributions: vec![],
            crew_contributors: vec![],
            saddle_contributors: vec![],
            tagged_objects: std::collections::HashMap::new(),
            tagged_players: std::collections::HashMap::new(),
            chosen_modes: None,
            effect_outcomes: std::collections::HashMap::new(),
        });

        // Resolve with a decision maker that declines to discard
        let mut dm = MoxDiamondTestDecisionMaker::new(false);
        let result = resolve_stack_entry_with(&mut game, &mut dm);
        assert!(result.is_ok(), "Resolution should succeed");

        // Verify Mox Diamond is in the graveyard
        let mox_in_graveyard = game.player(alice).unwrap().graveyard.iter().any(|&id| {
            game.object(id)
                .map(|obj| obj.name == "Mox Diamond")
                .unwrap_or(false)
        });
        assert!(mox_in_graveyard, "Mox Diamond should be in graveyard");

        // Verify Mox Diamond is NOT on the battlefield
        let mox_on_battlefield = game.battlefield.iter().any(|&id| {
            game.object(id)
                .map(|obj| obj.name == "Mox Diamond")
                .unwrap_or(false)
        });
        assert!(
            !mox_on_battlefield,
            "Mox Diamond should NOT be on the battlefield"
        );

        // Verify the land is still in hand
        assert!(
            game.player(alice).unwrap().hand.contains(&land_id),
            "Land should still be in hand"
        );
    }

    #[cfg(ironsmith_runtime_parser_tests)]
    #[test]
    fn test_mox_diamond_goes_to_graveyard_when_no_lands_in_hand() {
        use crate::game_loop::resolve_stack_entry_with;

        let mut game = setup_game();
        let alice = PlayerId::from_index(0);

        // Don't create any lands in hand - Alice's hand is empty

        // Create Mox Diamond on the stack
        let def = mox_diamond();
        let mox_id = game.create_object_from_definition(&def, alice, Zone::Stack);

        // Put it on the stack
        game.push_to_stack(crate::game_state::StackEntry {
            object_id: mox_id,
            controller: alice,
            provenance: crate::provenance::ProvNodeId::default(),
            targets: vec![],
            target_assignments: vec![],
            target_distributions: vec![],
            spliced_cards: vec![],
            x_value: None,
            iteration: Default::default(),
            activation_cost_has_x: false,
            activation_cost_has_tap: false,
            mana_spent_on_activation: Default::default(),
            activation_mana_budget: Default::default(),
            is_ability: false,
            ability_effects: None,
            linked_exile_owner: None,
            source_number_owner: None,
            mana_usage_restrictions: Vec::new(),
            mana_source_chosen_creature_type: None,
            optional_costs_paid: crate::cost::OptionalCostsPaid::default(),
            defending_player: None,
            defending_player_reference: None,
            chosen_player: None,
            casting_method: crate::alternative_cast::CastingMethod::Normal,
            chapter_ability_source: None,
            battle_defeat_source: None,
            source_stable_id: None,
            source_snapshot: None,
            source_name: None,
            intervening_if: None,
            triggering_event: None,
            event_value_amount: None,
            trigger_identity: None,
            ability_index: None,
            activation_origin: None,
            activation_definition: None,
            keyword_payment_contributions: vec![],
            crew_contributors: vec![],
            saddle_contributors: vec![],
            tagged_objects: std::collections::HashMap::new(),
            tagged_players: std::collections::HashMap::new(),
            chosen_modes: None,
            effect_outcomes: std::collections::HashMap::new(),
        });

        // Resolve with a decision maker that would discard a land (but there are none)
        let mut dm = MoxDiamondTestDecisionMaker::new(true);
        let result = resolve_stack_entry_with(&mut game, &mut dm);
        assert!(result.is_ok(), "Resolution should succeed");

        // Verify Mox Diamond is in the graveyard (because no lands to discard)
        let mox_in_graveyard = game.player(alice).unwrap().graveyard.iter().any(|&id| {
            game.object(id)
                .map(|obj| obj.name == "Mox Diamond")
                .unwrap_or(false)
        });
        assert!(
            mox_in_graveyard,
            "Mox Diamond should be in graveyard when no lands available"
        );

        // No decision should have been made (since there were no legal cards)
        assert!(
            dm.decisions_made.is_empty(),
            "No decision should be made when no lands available"
        );
    }

    #[cfg(ironsmith_runtime_parser_tests)]
    #[test]
    fn test_mox_diamond_can_tap_after_entering_with_land_discard() {
        use crate::game_loop::resolve_stack_entry_with;

        let mut game = setup_game();
        let alice = PlayerId::from_index(0);

        // Create a land in Alice's hand
        let _land_id = create_land_in_hand(&mut game, alice);

        // Create Mox Diamond on the stack
        let def = mox_diamond();
        let mox_id = game.create_object_from_definition(&def, alice, Zone::Stack);

        // Put it on the stack
        game.push_to_stack(crate::game_state::StackEntry {
            object_id: mox_id,
            controller: alice,
            provenance: crate::provenance::ProvNodeId::default(),
            targets: vec![],
            target_assignments: vec![],
            target_distributions: vec![],
            spliced_cards: vec![],
            x_value: None,
            iteration: Default::default(),
            activation_cost_has_x: false,
            activation_cost_has_tap: false,
            mana_spent_on_activation: Default::default(),
            activation_mana_budget: Default::default(),
            is_ability: false,
            ability_effects: None,
            linked_exile_owner: None,
            source_number_owner: None,
            mana_usage_restrictions: Vec::new(),
            mana_source_chosen_creature_type: None,
            optional_costs_paid: crate::cost::OptionalCostsPaid::default(),
            defending_player: None,
            defending_player_reference: None,
            chosen_player: None,
            casting_method: crate::alternative_cast::CastingMethod::Normal,
            chapter_ability_source: None,
            battle_defeat_source: None,
            source_stable_id: None,
            source_snapshot: None,
            source_name: None,
            intervening_if: None,
            triggering_event: None,
            event_value_amount: None,
            trigger_identity: None,
            ability_index: None,
            activation_origin: None,
            activation_definition: None,
            keyword_payment_contributions: vec![],
            crew_contributors: vec![],
            saddle_contributors: vec![],
            tagged_objects: std::collections::HashMap::new(),
            tagged_players: std::collections::HashMap::new(),
            chosen_modes: None,
            effect_outcomes: std::collections::HashMap::new(),
        });

        // Resolve with a decision maker that discards a land
        let mut dm = MoxDiamondTestDecisionMaker::new(true);
        let _ = resolve_stack_entry_with(&mut game, &mut dm);

        // Find the Mox Diamond on the battlefield
        let mox_on_bf = game
            .battlefield
            .iter()
            .find(|&&id| {
                game.object(id)
                    .map(|obj| obj.name == "Mox Diamond")
                    .unwrap_or(false)
            })
            .copied();

        assert!(mox_on_bf.is_some(), "Mox Diamond should be on battlefield");
        let mox_id = mox_on_bf.unwrap();

        // Verify it's not tapped
        assert!(!game.is_tapped(mox_id), "Mox Diamond should start untapped");

        // Activate the mana ability
        let mut ctx = ExecutionContext::new_default(mox_id, alice);
        let effect = AddManaOfAnyColorEffect::you(1);
        let result = EffectExecutor::execute(&effect, &mut game, &mut ctx);
        assert!(result.is_ok(), "Mana ability should succeed");

        // Verify mana was added
        assert_eq!(game.player(alice).unwrap().mana_pool.total(), 1);
    }

    // =========================================================================
    // Mox Comparison Tests
    // =========================================================================

    #[cfg(ironsmith_runtime_parser_tests)]
    #[test]
    fn test_mox_diamond_is_zero_cost() {
        let def = mox_diamond();
        assert_eq!(def.card.mana_value(), 0);
    }

    #[cfg(ironsmith_runtime_parser_tests)]
    #[test]
    fn test_mox_diamond_is_permanent() {
        let def = mox_diamond();
        assert!(def.is_permanent());
    }

    /// Test that the ETB replacement prompt works through the priority loop
    #[cfg(ironsmith_runtime_parser_tests)]
    #[test]
    fn test_mox_diamond_via_priority_loop() {
        use crate::game_loop::run_priority_loop_with;
        use crate::triggers::TriggerQueue;

        struct TestDM {
            decisions: Vec<String>,
        }

        impl DecisionMaker for TestDM {
            fn decide_priority(&mut self, game: &GameState, ctx: &PriorityContext) -> LegalAction {
                // Find Mox Diamond cast action
                for (i, action) in ctx.actions.iter().enumerate() {
                    if let LegalAction::CastSpell { spell_id, .. } = action
                        && let Some(obj) = game.object(*spell_id)
                        && obj.name == "Mox Diamond"
                    {
                        self.decisions
                            .push(format!("Casting Mox Diamond (action {})", i));
                        return action.clone();
                    }
                }
                // Otherwise pass priority
                LegalAction::PassPriority
            }

            fn decide_objects(
                &mut self,
                _game: &GameState,
                ctx: &SelectObjectsContext,
            ) -> Vec<ObjectId> {
                self.decisions.push(format!(
                    "ChooseCardToDiscard: {}, cards: {:?}",
                    ctx.description,
                    ctx.candidates.len()
                ));
                if !ctx.candidates.is_empty() {
                    vec![ctx.candidates[0].id]
                } else {
                    vec![]
                }
            }
        }

        let mut game = setup_game();
        let alice = PlayerId::from_index(0);

        // Create a land in Alice's hand
        let _land_id = create_land_in_hand(&mut game, alice);

        // Create Mox Diamond in Alice's hand
        let mox_def = mox_diamond();
        let _mox_id = game.create_object_from_definition(&mox_def, alice, Zone::Hand);

        // Set up the turn so Alice has priority in main phase
        game.turn.active_player = alice;
        game.turn.priority_player = Some(alice);
        game.turn.phase = crate::Phase::FirstMain;
        game.turn.step = None;

        println!("=== Initial State ===");
        println!("Active player: {:?}", game.turn.active_player);
        println!("Priority player: {:?}", game.turn.priority_player);
        println!("Phase: {:?}", game.turn.phase);
        println!(
            "Hand size: {}",
            game.player(alice).map(|p| p.hand.len()).unwrap_or(0)
        );

        let mut trigger_queue = TriggerQueue::default();
        let mut dm = TestDM {
            decisions: Vec::new(),
        };

        // Run the priority loop - this should cast Mox Diamond and prompt for discard
        let result = run_priority_loop_with(&mut game, &mut trigger_queue, &mut dm);

        // Print decisions for debugging
        println!("=== Results ===");
        println!("Loop result: {:?}", result);
        println!("Decisions made: {:?}", dm.decisions);

        // Check that ChooseCardToDiscard was one of the decisions
        let had_discard_prompt = dm
            .decisions
            .iter()
            .any(|d| d.contains("ChooseCardToDiscard"));
        assert!(
            had_discard_prompt,
            "Should have been prompted to choose a card to discard. Decisions: {:?}",
            dm.decisions
        );

        // Check that Mox Diamond ended up on the battlefield
        let mox_on_battlefield = game.battlefield.iter().any(|&id| {
            game.object(id)
                .map(|obj| obj.name == "Mox Diamond")
                .unwrap_or(false)
        });
        assert!(
            mox_on_battlefield,
            "Mox Diamond should be on the battlefield after discarding a land"
        );
    }
}
