//! Cast-source effect implementation.
//!
//! Casts the source card of the resolving effect/ability.

use crate::alternative_cast::CastingMethod;
use crate::effect::EffectOutcome;
use crate::effects::EffectExecutor;
use crate::effects::{ExecutionContext, ExecutionError};
use crate::game_state::GameState;
use crate::zone::Zone;
pub use ironsmith_core::CastSourceEffect;

use super::runtime_helpers::complete_native_cast_with_outputs;

fn restore_other_face_after_failed_cast(
    game: &mut GameState,
    source_id: crate::ids::ObjectId,
    original_source: &crate::object::Object,
    trigger_face: Option<&crate::cards::CardDefinition>,
) {
    let Some(source) = game.object_mut(source_id) else {
        return;
    };
    if let Some(trigger_face) = trigger_face {
        source.apply_definition_face(trigger_face);
    } else {
        *source = original_source.clone();
    }
}

crate::effect_defaults!(CastSourceEffect => CastSourceEffect;
    TargetingCapability, CostCapability, PreparedActionCapability, ManaProductionCapability
);

/// Effect that casts the source card immediately.
impl crate::effects::EffectStructure for CastSourceEffect {
    fn contains_current_source_suspend_cast(&self) -> bool {
        self.cast_as_suspend && self.require_exile
    }
}

impl crate::effects::EffectForecast for CastSourceEffect {
    fn result_action(&self) -> Option<crate::effect::PriorEffectAction> {
        Some(crate::effect::PriorEffectAction::Cast)
    }
}

impl EffectExecutor for CastSourceEffect {
    #[crate::effects::project_effect_outcome]
    fn execute_with_outputs(
        &self,
        game: &mut GameState,
        ctx: &mut ExecutionContext,
    ) -> Result<crate::effects::CompletedEffectOutputs, ExecutionError> {
        let source_id = ctx.source;
        let Some(source_obj) = game.object(source_id) else {
            return Ok(crate::effects::CompletedEffectOutputs::aggregate_only(
                EffectOutcome::target_invalid(),
            ));
        };

        let original_source = source_obj.clone();
        // A copy can lose its Siege name in exile. Only the physical card's
        // linked faces determine whether it can be cast transformed. If an
        // earlier proposal already turned it over, keep that face and remember
        // the actual front for rollback.
        let is_inset = |subtypes: &[crate::types::Subtype]| {
            subtypes.contains(&crate::types::Subtype::Adventure)
                || subtypes.contains(&crate::types::Subtype::Omen)
        };
        let trigger_face = if self.cast_other_face {
            if source_obj.kind != crate::object::ObjectKind::Card
                || source_obj.linked_face_layout != crate::card::LinkedFaceLayout::TransformLike
                || is_inset(&source_obj.subtypes)
            {
                return Ok(crate::effects::CompletedEffectOutputs::aggregate_only(
                    EffectOutcome::target_invalid(),
                ));
            }
            let Some(other_def) = game.linked_face_definition_by_name_or_id(
                source_obj.other_face_name.as_deref(),
                source_obj.other_face,
            ) else {
                return Ok(crate::effects::CompletedEffectOutputs::aggregate_only(
                    EffectOutcome::target_invalid(),
                ));
            };
            // Inset spells share the linked-face representation but are not
            // physical back faces (CR 715.4, 719.4).
            if is_inset(&other_def.card.subtypes) {
                return Ok(crate::effects::CompletedEffectOutputs::aggregate_only(
                    EffectOutcome::target_invalid(),
                ));
            }
            // Applying a face leaves the physical card id unchanged. Use the
            // link pointing back to that card, even if its reverse definition
            // was registered first and the family ordering is ambiguous.
            if Some(other_def.card.id) == source_obj.card {
                Some(other_def)
            } else {
                if let Some(source_obj) = game.object_mut(source_id) {
                    source_obj.apply_definition_face(&other_def);
                }
                None
            }
        } else {
            None
        };

        let Some(source_obj) = game.object(source_id) else {
            return Ok(crate::effects::CompletedEffectOutputs::aggregate_only(
                EffectOutcome::target_invalid(),
            ));
        };

        // CR 702.62a: suspend's last-counter trigger lets its owner *play*
        // the card. A modal DFC with a land back face may instead be played
        // as that land (CR 712.12) during this resolution, if it's their turn
        // and they have a land play available (CR 305.2a, 305.3).
        if self.cast_as_suspend
            && !self.cast_other_face
            && source_obj.zone == Zone::Exile
            && game.is_active_player(ctx.controller)
            && game
                .player(ctx.controller)
                .is_some_and(|player| player.can_play_land())
            && let Some(land_face) =
                crate::decision::linked_other_face_land_definition(game, source_obj)
        {
            let options = vec![
                crate::decisions::context::SelectableOption::new(
                    0,
                    format!("Cast {}", source_obj.name),
                ),
                crate::decisions::context::SelectableOption::new(
                    1,
                    format!("Play {}", land_face.card.name),
                ),
            ];
            let question = crate::decisions::context::SelectOptionsContext::new(
                ctx.controller,
                Some(source_id),
                "Choose how to play this card",
                options,
                1,
                1,
            );
            let choice = ctx.decision_maker.decide_options(game, &question);
            if ctx.decision_maker.awaiting_choice() {
                return Ok(crate::effects::CompletedEffectOutputs::aggregate_only(
                    EffectOutcome::count(0),
                ));
            }
            if choice.first() == Some(&1) {
                let controller = ctx.controller;
                let outputs = crate::effects::zones::play_land_face_from_resolving_effect_with_outputs(
                    game,
                    ctx,
                    source_id,
                    controller,
                    Zone::Exile,
                    false,
                    true,
                )?;
                // An illegal play leaves the card exiled, showing its front face.
                if !ctx.decision_maker.awaiting_choice()
                    && game
                        .object(source_id)
                        .is_some_and(|object| object.zone == Zone::Exile)
                {
                    restore_other_face_after_failed_cast(game, source_id, &original_source, None);
                }
                return Ok(outputs);
            }
        }
        let Some(source_obj) = game.object(source_id) else {
            return Ok(crate::effects::CompletedEffectOutputs::aggregate_only(
                EffectOutcome::target_invalid(),
            ));
        };

        if source_obj.is_land() {
            if self.cast_other_face {
                restore_other_face_after_failed_cast(
                    game,
                    source_id,
                    &original_source,
                    trigger_face.as_ref(),
                );
            }
            return Ok(crate::effects::CompletedEffectOutputs::aggregate_only(
                EffectOutcome::target_invalid(),
            ));
        }
        if (self.require_exile && source_obj.zone != Zone::Exile)
            || self
                .required_zone
                .is_some_and(|zone| source_obj.zone != zone)
        {
            if self.cast_other_face {
                restore_other_face_after_failed_cast(
                    game,
                    source_id,
                    &original_source,
                    trigger_face.as_ref(),
                );
            }
            return Ok(crate::effects::CompletedEffectOutputs::aggregate_only(
                EffectOutcome::target_invalid(),
            ));
        }

        let from_zone = source_obj.zone;
        let mut suspend_alternative_index = if from_zone == Zone::Exile {
            source_obj
                .alternative_casts
                .iter()
                .position(|method| method.suspend_spec().is_some())
        } else {
            None
        };
        let mut pushed_synthetic_suspend = false;
        if self.cast_as_suspend
            && suspend_alternative_index.is_none()
            && let Some(obj) = game.object_mut(source_id)
        {
            pushed_synthetic_suspend = true;
            suspend_alternative_index = Some(obj.alternative_casts.len());
            obj.alternative_casts.push(
                crate::alternative_cast::AlternativeCastingMethod::Suspend {
                    cost: crate::mana::ManaCost::new(),
                    time: ironsmith_core::SuspendTime::Fixed(0),
                },
            );
        }
        let casting_method = CastingMethod::PlayFrom {
            source: source_id,
            zone: from_zone,
            use_alternative: suspend_alternative_index,
        };
        // A completed "when you next resolve a spell" preparation owns this
        // cast: its selected method's identity is the cast's price receipt.
        let preparation_name = (from_zone == Zone::Exile && self.without_paying_mana_cost)
            .then(|| game.next_resolution_preparation_name(source_id).map(str::to_owned))
            .flatten();
        let cast_result = if let Some(name) = preparation_name.as_deref() {
            crate::game_loop::cast_spell_from_resolving_effect_with_named_price_lock_and_outputs(
                game,
                source_id,
                from_zone,
                ctx.controller,
                &casting_method,
                true,
                Some(&crate::cost::TotalCost::free()),
                Some(name),
                None,
                None,
                ironsmith_core::value_model::ManaSpendMode::Normal,
                false,
                std::collections::HashMap::new(),
                ctx.provenance,
                &mut ctx.decision_maker,
                None,
            )
        } else {
            crate::game_loop::cast_spell_from_resolving_effect_with_outputs(
                game,
                source_id,
                from_zone,
                ctx.controller,
                &casting_method,
                self.without_paying_mana_cost,
                None,
                ctx.provenance,
                &mut ctx.decision_maker,
            )
        };
        let result = match cast_result {
            Ok(result) => result,
            Err(error) => {
                if self.cast_other_face {
                    restore_other_face_after_failed_cast(
                        game,
                        source_id,
                        &original_source,
                        trigger_face.as_ref(),
                    );
                }
                return Err(super::runtime_helpers::effect_driven_cast_error(error));
            }
        };
        let Some(cast) = result else {
            // The synthetic suspend permission exists only for this cast.
            if pushed_synthetic_suspend
                && !ctx.decision_maker.awaiting_choice()
                && let Some(obj) = game.object_mut(source_id)
                && let Some(index) = suspend_alternative_index
                && index + 1 == obj.alternative_casts.len()
            {
                let mut methods = obj.alternative_casts.to_vec();
                methods.pop();
                obj.alternative_casts = methods.into();
            }
            if self.cast_other_face && !ctx.decision_maker.awaiting_choice() {
                restore_other_face_after_failed_cast(
                    game,
                    source_id,
                    &original_source,
                    trigger_face.as_ref(),
                );
            }
            return if ctx.decision_maker.awaiting_choice() {
                Ok(crate::effects::CompletedEffectOutputs::aggregate_only(
                    EffectOutcome::count(0),
                ))
            } else {
                Ok(crate::effects::CompletedEffectOutputs::aggregate_only(
                    EffectOutcome::impossible(),
                ))
            };
        };
        complete_native_cast_with_outputs(
            EffectOutcome::with_objects(vec![cast.new_id]),
            game,
            cast,
            ctx.controller,
            from_zone,
            ctx.provenance,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::card::{CardBuilder, LinkedFaceLayout};
    use crate::cards::CardDefinitionBuilder;
    use crate::decision::SelectFirstDecisionMaker;
    use crate::effect::{OutcomeStatus, OutcomeValue};
    use crate::ids::{CardId, PlayerId};
    use crate::mana::{ManaCost, ManaSymbol};
    use crate::types::CardType;

    fn setup_game() -> GameState {
        crate::tests::test_helpers::setup_two_player_game()
    }

    #[test]
    fn cast_source_requires_exile_when_requested() {
        let mut game = setup_game();
        let alice = PlayerId::from_index(0);
        let source_id = game.create_object_from_card(
            &CardBuilder::new(CardId::new(), "Suspend Probe")
                .card_types(vec![CardType::Sorcery])
                .build(),
            alice,
            Zone::Hand,
        );

        let mut dm = SelectFirstDecisionMaker;
        let mut ctx = ExecutionContext::new(source_id, alice, &mut dm);
        let outcome = CastSourceEffect::new()
            .without_paying_mana_cost()
            .require_exile()
            .execute(&mut game, &mut ctx)
            .expect("cast source should execute");

        assert_eq!(outcome.status, OutcomeStatus::TargetInvalid);
        assert!(game.stack.is_empty());
    }

    #[test]
    fn cast_source_free_cast_sets_x_to_zero_and_emits_spell_cast_event() {
        let mut game = setup_game();
        let alice = PlayerId::from_index(0);
        let source_id = game.create_object_from_card(
            &CardBuilder::new(CardId::new(), "X Fireball")
                .card_types(vec![CardType::Sorcery])
                .mana_cost(ManaCost::from_symbols(vec![ManaSymbol::X, ManaSymbol::Red]))
                .build(),
            alice,
            Zone::Exile,
        );

        let mut dm = SelectFirstDecisionMaker;
        let mut ctx = ExecutionContext::new(source_id, alice, &mut dm);
        let outcome = CastSourceEffect::new()
            .without_paying_mana_cost()
            .require_exile()
            .execute(&mut game, &mut ctx)
            .expect("free cast from exile should resolve");

        let OutcomeValue::Objects(ids) = outcome.value else {
            panic!("expected the source card to move to the stack");
        };
        let cast_id = ids[0];

        assert_eq!(outcome.status, OutcomeStatus::Succeeded);
        assert!(
            outcome
                .events
                .iter()
                .any(|event| event.kind() == crate::events::EventKind::SpellCast),
            "cast-source should emit a SpellCast event"
        );

        let stack_entry = game
            .stack
            .iter()
            .find(|entry| entry.object_id == cast_id)
            .expect("cast object should be on the stack");
        assert_eq!(stack_entry.x_value, Some(0));

        let spell = game.object(cast_id).expect("stack spell should exist");
        assert_eq!(spell.zone, Zone::Stack);
        assert_eq!(spell.x_value, Some(0));
    }

    #[test]
    fn a_different_trigger_name_does_not_make_a_card_double_faced() {
        let mut game = setup_game();
        let alice = PlayerId::from_index(0);
        let id = game.create_object_from_card(
            &CardBuilder::new(CardId::new(), "Physical creature")
                .card_types(vec![CardType::Creature])
                .build(),
            alice,
            Zone::Exile,
        );
        let mut snapshot = crate::snapshot::ObjectSnapshot::from_object(
            game.object(id).unwrap(),
            &game,
        );
        snapshot.name = "Copied Siege".into();
        let mut dm = SelectFirstDecisionMaker;
        let mut ctx = ExecutionContext::new(id, alice, &mut dm).with_source_snapshot(snapshot);
        let outcome = CastSourceEffect::new()
            .without_paying_mana_cost()
            .require_exile()
            .other_face()
            .execute(&mut game, &mut ctx)
            .unwrap();
        assert_eq!(outcome.status, OutcomeStatus::TargetInvalid);
        assert_eq!(game.object(id).unwrap().zone, Zone::Exile);
        assert!(game.stack.is_empty());
    }

    #[test]
    fn casting_transformed_cannot_use_an_inset_spell() {
        for subtype in [crate::types::Subtype::Adventure, crate::types::Subtype::Omen] {
            let mut game = setup_game();
            let alice = PlayerId::from_index(0);
            let front_id = CardId::new();
            let inset = CardDefinitionBuilder::new(CardId::new(), "Inset")
                .card_types(vec![CardType::Sorcery])
                .subtypes(vec![subtype])
                .mana_cost(ManaCost::from_generic(1))
                .other_face(front_id)
                .other_face_name("Physical creature")
                .linked_face_layout(LinkedFaceLayout::TransformLike)
                .build();
            let front = CardDefinitionBuilder::new(front_id, "Physical creature")
                .card_types(vec![CardType::Creature])
                .other_face(inset.card.id)
                .other_face_name("Inset")
                .linked_face_layout(LinkedFaceLayout::TransformLike)
                .build();
            game.register_linked_face_definition(&inset);
            let id = game.create_object_from_definition(&front, alice, Zone::Exile);
            let mut dm = SelectFirstDecisionMaker;
            let mut ctx = ExecutionContext::new(id, alice, &mut dm);
            let outcome = CastSourceEffect::new()
                .without_paying_mana_cost()
                .require_exile()
                .other_face()
                .execute(&mut game, &mut ctx)
                .unwrap();
            assert_eq!(outcome.status, OutcomeStatus::TargetInvalid);
            assert_eq!(game.object(id).unwrap().name, "Physical creature");
            assert!(game.stack.is_empty());
        }
    }

    #[test]
    fn cast_source_can_cast_the_linked_transform_face() {
        let mut game = setup_game();
        let alice = PlayerId::from_index(0);
        let front_id = CardId::from_raw(990_001);
        let back_id = CardId::from_raw(990_002);
        let front = CardDefinitionBuilder::new(front_id, "Test Siege")
            .card_types(vec![CardType::Battle])
            .subtypes(vec![crate::types::Subtype::Siege])
            .defense(3)
            .other_face(back_id)
            .other_face_name("Test Victory")
            .linked_face_layout(LinkedFaceLayout::TransformLike)
            .build();
        let back = CardDefinitionBuilder::new(back_id, "Test Victory")
            .card_types(vec![CardType::Sorcery])
            .other_face(front_id)
            .other_face_name("Test Siege")
            .linked_face_layout(LinkedFaceLayout::TransformLike)
            .build();
        game.register_linked_face_definition(&back);
        let source_id = game.create_object_from_definition(&front, alice, Zone::Exile);
        let snapshot = crate::snapshot::ObjectSnapshot::from_object(
            game.object(source_id).expect("front face"),
            &game,
        );

        let mut dm = SelectFirstDecisionMaker;
        let mut ctx =
            ExecutionContext::new(source_id, alice, &mut dm).with_source_snapshot(snapshot);
        let outcome = CastSourceEffect::new()
            .without_paying_mana_cost()
            .require_exile()
            .other_face()
            .execute(&mut game, &mut ctx)
            .expect("linked face should be cast");

        let OutcomeValue::Objects(ids) = outcome.value else {
            panic!("expected the linked face on the stack");
        };
        assert_eq!(game.object(ids[0]).expect("spell").name, "Test Victory");
        assert!(game.stack.iter().any(|entry| entry.object_id == ids[0]));
    }

    #[test]
    fn cancelled_resumed_other_face_cast_restores_the_trigger_face() {
        let mut game = setup_game();
        let alice = PlayerId::from_index(0);
        let front_id = CardId::from_raw(990_011);
        let back_id = CardId::from_raw(990_012);
        let front = CardDefinitionBuilder::new(front_id, "Rollback Siege")
            .card_types(vec![CardType::Battle])
            .subtypes(vec![crate::types::Subtype::Siege])
            .defense(3)
            .other_face(back_id)
            .other_face_name("Uncastable Victory")
            .linked_face_layout(LinkedFaceLayout::TransformLike)
            .build();
        let back = CardDefinitionBuilder::new(back_id, "Uncastable Victory")
            .card_types(vec![CardType::Land])
            .other_face(front_id)
            .other_face_name("Rollback Siege")
            .linked_face_layout(LinkedFaceLayout::TransformLike)
            .build();
        game.register_linked_face_definition(&front);
        game.register_linked_face_definition(&back);
        let source_id = game.create_object_from_definition(&front, alice, Zone::Exile);
        let snapshot = crate::snapshot::ObjectSnapshot::from_object(
            game.object(source_id).expect("front face"),
            &game,
        );
        game.object_mut(source_id)
            .expect("source")
            .apply_definition_face(&back);

        let mut dm = SelectFirstDecisionMaker;
        let mut ctx =
            ExecutionContext::new(source_id, alice, &mut dm).with_source_snapshot(snapshot);
        let _ = CastSourceEffect::new()
            .without_paying_mana_cost()
            .require_exile()
            .other_face()
            .execute(&mut game, &mut ctx)
            .expect("the failed cast should roll back cleanly");

        let restored = game.object(source_id).expect("restored front face");
        assert_eq!(restored.name, "Rollback Siege");
        assert!(restored.card_types.contains(&CardType::Battle));
    }
}
