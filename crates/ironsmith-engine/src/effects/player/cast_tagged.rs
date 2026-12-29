//! Cast a previously tagged card effect implementation.
//!
//! This effect is used for one-shot "You may cast it" patterns where a prior
//! effect tagged a specific card (often from exile). The cast is performed
//! immediately during resolution and returns an outcome that can be used by
//! subsequent "If you don't" clauses.

use crate::effect::EffectOutcome;
use crate::effects::EffectExecutor;
use crate::effects::{ExecutionContext, ExecutionError};
use crate::game_state::GameState;
use crate::zone::Zone;
pub type CastTaggedEffect = ironsmith_core::CastTaggedEffect<crate::costs::Cost>;

use super::runtime_helpers::with_spell_cast_event_with_outputs;

/// The source reference denotes the resolving ability's exact incarnation.
/// Keep its copiable native definition when it has already changed zones;
/// never follow a physical card's stable id to a different incarnation.
fn effect_discards_a_card(effect: &crate::effect::Effect) -> bool {
    if effect.downcast_ref::<crate::effects::DiscardEffect>().is_some() {
        return true;
    }
    let mut found = false;
    effect.0.visit_child_effects(&mut |child| found |= effect_discards_a_card(child));
    found
}

fn source_card_copy_snapshot(game: &GameState, ctx: &ExecutionContext) -> Option<crate::snapshot::ObjectSnapshot> {
    let mut snapshot = game.object(ctx.source)
        .map(|object| crate::snapshot::ObjectSnapshot::from_object(object, game))
        .or_else(|| game.source_last_known_snapshot(ctx.source).cloned())
        .or_else(|| ctx.source_snapshot.clone())?;
    let mut copied = crate::object::Object::token_copy_from_snapshot(
        &snapshot, snapshot.object_id, snapshot.owner);
    copied.kind = crate::object::ObjectKind::Card;
    copied.card = snapshot.card;
    copied.zone = snapshot.zone;
    snapshot.revealed_cast_definition = Some(std::sync::Arc::new(copied.to_card_definition()));
    Some(snapshot)
}

/// "If the chosen card is cast as a spell, you control the player while that
/// spell is resolving." (CR 722): a waiting control record keyed to the cast
/// spell, started and ended around its resolution by the stack owner.
trait CasterControlWhileResolving {
    fn record_caster_control_while_resolving(
        &self,
        game: &mut GameState,
        ctx: &ExecutionContext,
        caster: crate::ids::PlayerId,
        spell: crate::ids::ObjectId,
    );
}

impl CasterControlWhileResolving for CastTaggedEffect {
    fn record_caster_control_while_resolving(
        &self,
        game: &mut GameState,
        ctx: &ExecutionContext,
        caster: crate::ids::PlayerId,
        spell: crate::ids::ObjectId,
    ) {
        if !self.control_caster_while_spell_resolves || caster == ctx.controller {
            return;
        }
        let Some(stable_id) = game.object(spell).map(|object| object.stable_id) else {
            return;
        };
        game.add_player_control(
            ctx.controller,
            caster,
            crate::game_state::PlayerControlStart::WhenSourceResolves,
            crate::game_state::PlayerControlDuration::UntilSourceFinishesResolving,
            Some(stable_id),
        );
    }
}

crate::effect_defaults!(CastTaggedEffect => CastTaggedEffect;
    TargetingCapability, CostCapability, PreparedActionCapability, ManaProductionCapability
);

/// Effect that casts a tagged card immediately.
impl crate::effects::EffectStructure for CastTaggedEffect {
    fn visit_child_effects(&self, visitor: &mut dyn FnMut(&crate::effect::Effect)) {
        if let Some(cost) = &self.alternative_cost {
            crate::ability::visit_total_cost_owned_effects(cost, visitor);
        }
    }
}

impl crate::effects::EffectForecast for CastTaggedEffect {
    fn forecast_children(&self) -> crate::effects::ForecastChildren {
        crate::effects::ForecastChildren::Deferred
    }

    fn result_action(&self) -> Option<crate::effect::PriorEffectAction> {
        Some(crate::effect::PriorEffectAction::Cast)
    }
}

impl EffectExecutor for CastTaggedEffect {
    #[crate::effects::project_effect_outcome]
    fn execute_with_outputs(
        &self,
        game: &mut GameState,
        ctx: &mut ExecutionContext,
    ) -> Result<crate::effects::CompletedEffectOutputs, ExecutionError> {
        if ctx.decision_maker.awaiting_choice() {
            return Ok(crate::effects::CompletedEffectOutputs::aggregate_only(
                EffectOutcome::count(0),
            ));
        }
        // A linked resolution has already seeded its exact exile pool.
        // Preserve every member, and never widen a missing or empty pool
        // to the host's unrelated exiles. An attempted exile earlier in
        // this resolution takes precedence, even when it moved nothing.
        if self.tag.as_str() == crate::tag::PRIOR_EXILED_CARD_TAG
            && !ctx.exact_object_reference_tags.contains(&self.tag)
            && ctx.get_tagged_all(self.tag.as_str()).is_none()
            && ctx.linked_exile_owner.is_some()
        {
            let mut linked = self.clone();
            linked.tag = ironsmith_core::tag::SOURCE_EXILED_TAG.into();
            if ctx.get_tagged(linked.tag.as_str()).is_none() {
                return Ok(crate::effects::CompletedEffectOutputs::aggregate_only(
                    EffectOutcome::target_invalid(),
                ));
            }
            return linked.execute_child_with_outputs(game, ctx);
        }
        // CR 607.2a: "the exiled card" of a linked ability refers to every
        // card the linked ability exiled (Hideaway triggering more than once
        // links each exiled card). Play each linked card in turn, under the
        // one permission this instruction grants.
        if self.tag.as_str() == ironsmith_core::tag::SOURCE_EXILED_TAG
            && !ctx.exact_object_reference_tags.contains(&self.tag)
            && ctx
                .get_tagged_all(self.tag.as_str())
                .is_some_and(|linked| linked.len() > 1)
        {
            let caster =
                crate::effects::helpers::resolve_player_filter_as_chooser(game, &self.player, ctx)?;
            let mut each = self.clone();
            each.tag = crate::tag::TagKey::from("__it__");
            each.player = crate::target::PlayerFilter::Specific(caster);
            return crate::effects::ForEachTaggedEffect::new(
                self.tag.clone(),
                vec![crate::effect::Effect::new(each)],
            )
            .execute_child_with_outputs(game, ctx);
        }
        let mut retained_children = Vec::new();
        let instruction = crate::effects::tokens::execute_resource_transaction_atomically(
            game,
            ctx,
            |game, ctx| {
                use crate::alternative_cast::CastingMethod;
                use crate::effects::helpers::resolve_player_filter;

                if ctx.exact_object_reference_tags.contains(&self.tag)
                    && ctx.get_tagged(self.tag.as_str()).is_none()
                {return Ok(EffectOutcome::target_invalid());}
                let Some(snapshot) = ctx.get_tagged(self.tag.as_str()).cloned().or_else(|| {
                    game.object(ctx.source).and_then(|source| source.cast_tagged_objects.get(&self.tag))
                        .and_then(|objects| objects.first()).cloned()
                }).or_else(|| {
                    (self.as_copy && self.tag.as_str() == ironsmith_core::tag::SOURCE_OBJECT_TAG)
                        .then(|| source_card_copy_snapshot(game, ctx)).flatten()
                }).or_else(|| {
                    // CR 607.2a: with no exile earlier in this resolution,
                    // "the exiled card" of a linked ability (Hideaway, CR
                    // 702.75a) is the card its linked ability exiled. An
                    // attempted exile here that moved nothing binds an empty
                    // set and never falls back.
                    (self.tag.as_str() == crate::tag::PRIOR_EXILED_CARD_TAG
                        && ctx.get_tagged_all(self.tag.as_str()).is_none())
                    .then(|| game.get_exiled_with_source_links(ctx.source).first().copied())
                    .flatten()
                    .and_then(|id| game.object(id))
                    .map(|object| crate::snapshot::ObjectSnapshot::from_object(object, game))
                }) else {
                    return Ok(EffectOutcome::target_invalid());
                };
                // A copy made from the noted name needs only that name, not
                // the noted card's current incarnation.
                if ctx.exact_object_reference_tags.contains(&self.tag) && !self.copy_named_definition
                    && game.object(snapshot.object_id).is_none_or(|object|object.stable_id!=snapshot.stable_id||game.find_object_by_stable_id(snapshot.stable_id)!=Some(snapshot.object_id))
                {return Ok(EffectOutcome::target_invalid());}
                let named_copy = if self.copy_named_definition {
                    let definition = game.printed_definition_for_noted_name(&snapshot.name)
                        .ok_or_else(|| ExecutionError::IncompleteEvidence(format!("missing printed definition for noted name {}", snapshot.name)))?;
                    Some(crate::object::Object::from_card_definition(game.new_object_id(), &definition, ctx.controller, Zone::Command))
                } else { None };

                let first_draw_reference = ctx
                    .triggering_event
                    .as_ref()
                    .and_then(|event| event.downcast::<crate::events::CardRevealedEvent>())
                    .and_then(|event| event.first_draw.as_ref())
                    .is_some_and(|draw| {
                        draw.owner.is_some()
                            && draw.drawn_card == snapshot.object_id
                            && draw.drawn_stable_id == snapshot.stable_id
                    });
                // This exact draw-time link requires retained LKI. Other tagged
                // copy owners keep their existing reference-following policy.
                let retained_copy = if named_copy.is_some() { named_copy } else if self.as_copy
                    && game.object(snapshot.object_id).is_none()
                    && (first_draw_reference || snapshot.revealed_cast_definition.is_some())
                {
                    let definition = snapshot.revealed_cast_definition.as_ref().ok_or_else(||
                        ExecutionError::IncompleteEvidence("copy of a departed revealed card requires its complete native cast definition".into()))?;
                    let mut object = crate::object::Object::from_card_definition(
                        snapshot.object_id,
                        definition,
                        snapshot.owner,
                        snapshot.zone,
                    );
                    if !snapshot
                        .copiable_values
                        .spell_effect
                        .has_complete_definition()
                    {
                        return Err(ExecutionError::ContinuousDiscovery(
                            crate::static_ability_processor::StaticEffectDiscoveryError::TextChangeDomain(
                                crate::continuous::text_changes::TextChangeDomainError::SpellProgram)));
                    }
                    object.copy_copiable_values_from_values(&snapshot.copiable_values);
                    Some(object)
                } else {
                    None
                };
                let mut object_id = snapshot.object_id;
                if game.object(object_id).is_none() && retained_copy.is_none() {
                    if ctx.exact_object_reference_tags.contains(&self.tag) {
                        return Ok(EffectOutcome::target_invalid());
                    }

                    // A priced instruction refers to this exact result incarnation;
                    // a blink/re-exile cannot revive its authorization.
                    if self.alternative_cost.is_some() || self.alternative_payment.is_some() {
                        let arrival = ctx
                            .effect_outcomes
                            .values()
                            .filter(|outcome| {
                                outcome.affected_object_memory().is_some_and(|memory| {
                                    memory
                                        .iter()
                                        .any(|object| object.object_id == snapshot.object_id)
                                })
                            })
                            .filter_map(|outcome| outcome.result_objects())
                            .flatten()
                            .copied()
                            // A tagged move need not also have a WithId slot.
                            // Its direct successor is exact even then.
                            .chain(game.zone_change_result_ids(snapshot.object_id).iter().copied())
                            .find(|id| {
                                game.object(*id).is_some_and(|object| {
                                    object.stable_id == snapshot.stable_id
                                        && object.zone == Zone::Exile
                                })
                            });
                        let Some(arrival) = arrival else {
                            return Ok(EffectOutcome::target_invalid());
                        };
                        object_id = arrival;
                    }
                    if game.object(object_id).is_some() {
                        // The stored result identified its exact completed arrival.
                    } else if let Some(found) = game.find_object_by_stable_id(snapshot.stable_id) {
                        object_id = found;
                    } else {
                        return Ok(EffectOutcome::target_invalid());
                    }
                }

                let (is_land, from_zone) = {
                    let Some(obj) = retained_copy.as_ref().or_else(|| game.object(object_id))
                    else {
                        return Ok(EffectOutcome::target_invalid());
                    };
                    (obj.is_land(), obj.zone)
                };
                // "cast it from your graveyard": the permission covers only
                // the card in the named zone, never a card a replacement put
                // elsewhere (a discard redirected to exile).
                if self
                    .required_zone
                    .is_some_and(|zone| zone != from_zone)
                {
                    return Ok(EffectOutcome::target_invalid());
                }

                let caster = resolve_player_filter(game, &self.player, ctx)?;

                // CR 118.8c: an effect requiring a player to cast a spell
                // doesn't require paying an additional cost that involves a
                // card in a hidden zone; the player may decline such a cast.
                if !is_land
                    && let Some(obj) = retained_copy.as_ref().or_else(|| game.object(object_id))
                    && let Some(costs) = obj.additional_cost.as_all()
                    && costs.iter().any(|cost| {
                        let text = cost.display().to_ascii_lowercase();
                        cost.is_discard()
                            || cost.is_exile_from_hand()
                            || cost.effect_ref().is_some_and(effect_discards_a_card)
                            || text.contains("discard")
                            || text.contains("from your hand")
                            || text.starts_with("reveal")
                    })
                {
                    let name = obj.name.to_string();
                    let choice = crate::decisions::context::BooleanContext::new(
                        caster,
                        Some(object_id),
                        format!("cast {name}, paying its additional cost"),
                    );
                    let accepted = ctx.decision_maker.decide_boolean(game, &choice);
                    if ctx.decision_maker.awaiting_choice() {
                        return Ok(EffectOutcome::count(0));
                    }
                    if !accepted {
                        return Ok(EffectOutcome::declined());
                    }
                }

                if self.alternative_cost.is_some()
                    && (self.alternative_payment.is_some() || self.without_paying_mana_cost)
                {
                    return Err(ExecutionError::InternalError(
                        "multiple resolving-effect alternative prices".into(),
                    ));
                }
                let legacy_payment = match self.alternative_payment {
                    Some(ironsmith_core::CastTaggedAlternativePayment::EnergyEqualToManaValue) => {
                        Some(crate::cost::TotalCost::from_cost(
                            crate::costs::Cost::effect(crate::effects::PayEnergyEffect::new(
                                crate::effect::Value::ManaValueOf(Box::new(
                                    crate::target::ChooseSpec::Source,
                                )),
                                crate::target::ChooseSpec::Player(crate::target::PlayerFilter::You),
                            )),
                        ))
                    }
                    None => None,
                };
                let alternative_cost = self.alternative_cost.as_ref().or(legacy_payment.as_ref());
                let without_paying_mana_cost = self.without_paying_mana_cost;

                if self.as_copy {
                    // CR 712.12 / 707.12: "you may play the copy" of a modal
                    // DFC whose front isn't a land lets the caster choose its
                    // land face instead, if they could play a land now
                    // (CR 305.2a).
                    let land_face_choice = if !is_land
                        && self.allow_land
                        && game.is_active_player(caster)
                        && game
                            .player(caster)
                            .is_some_and(|player| player.can_play_land())
                    {
                        retained_copy
                            .as_ref()
                            .or_else(|| game.object(object_id))
                            .and_then(|obj| {
                                crate::decision::linked_other_face_land_definition(game, obj)
                                    .map(|land| (obj.name.to_string(), land.card.name.to_string()))
                            })
                    } else {
                        None
                    };
                    let play_land_face = if let Some((spell_name, land_name)) = land_face_choice {
                        let options = vec![
                            crate::decisions::context::SelectableOption::new(
                                0,
                                format!("Cast {spell_name}"),
                            ),
                            crate::decisions::context::SelectableOption::new(
                                1,
                                format!("Play {land_name}"),
                            ),
                        ];
                        let question = crate::decisions::context::SelectOptionsContext::new(
                            caster,
                            Some(ctx.source),
                            "Choose how to play the copy",
                            options,
                            1,
                            1,
                        );
                        let choice = ctx.decision_maker.decide_options(game, &question);
                        if ctx.decision_maker.awaiting_choice() {
                            return Ok(EffectOutcome::count(0));
                        }
                        choice.first() == Some(&1)
                    } else {
                        false
                    };
                    let copy_id = game.new_object_id();

                    let source_obj = match retained_copy.as_ref().or_else(|| game.object(object_id))
                    {
                        Some(obj) => obj.clone(),
                        None => return Ok(EffectOutcome::target_invalid()),
                    };
                    let mut copy_obj =
                        crate::object::Object::token_copy_of(&source_obj, copy_id, caster);

                    if play_land_face {
                        copy_obj.zone = Zone::Command;
                        game.add_object(copy_obj);
                        return crate::effects::zones::play_land_face_from_resolving_effect_with_outputs(
                            game, ctx, copy_id, caster, from_zone, true, true,
                        ).map(|outputs| {
                            let outcome = outputs.outcome.clone();
                            retained_children.push(outputs);
                            outcome
                        });
                    }
                    if is_land {
                        if !self.allow_land {
                            return Ok(EffectOutcome::target_invalid());
                        }
                        copy_obj.zone = Zone::Command;
                        game.add_object(copy_obj);
                        return crate::effects::zones::play_land_from_resolving_effect_with_outputs(
                            game, ctx, copy_id, caster, from_zone, true,
                        ).map(|outputs| {
                            let outcome = outputs.outcome.clone();
                            retained_children.push(outputs);
                            outcome
                        });
                    }

                    // A copy of a card proposed as a spell is a spell copy,
                    // rather than a token permanent. This identity lets the
                    // normal cast owner apply copy-source replacements too.
                    copy_obj.kind = crate::object::ObjectKind::SpellCopy;
                    copy_obj.zone = from_zone;
                    copy_obj.cast_copy_zone_owner = Some(source_obj.cast_zone_holder());
                    game.add_object(copy_obj);
                    let casting_method = if from_zone == Zone::Hand {
                        CastingMethod::Normal
                    } else {
                        CastingMethod::PlayFrom {
                            source: ctx.source,
                            zone: from_zone,
                            use_alternative: None,
                        }
                    };
                    let cast_tags = ctx.tagged_objects.clone();
                    let requirement_ctx =
                        self.required_spell.as_ref().map(|_| ctx.filter_context(game));
                    let result =
                        crate::game_loop::cast_spell_from_resolving_effect_with_named_price_lock_and_outputs(
                            game,
                            copy_id,
                            from_zone,
                            caster,
                            &casting_method,
                            without_paying_mana_cost,
                            alternative_cost,
                            self.alternative_cost_label.as_deref(),
                            self.cost_reduction.as_ref(),
                            self.additional_mana_cost.as_ref(),
                            self.mana_spend_mode,
                            self.caster_land_mana_abilities_only,
                            cast_tags,
                            ctx.provenance,
                            &mut ctx.decision_maker,
                            self.required_spell.as_ref().zip(requirement_ctx.as_ref()),
                        );

                    let result=result.map_err(super::runtime_helpers::effect_driven_cast_error)?;
                    let Some(cast) = result else {
                        game.remove_object(copy_id);
                        return if ctx.decision_maker.awaiting_choice() {
                            Ok(EffectOutcome::count(0))
                        } else {
                            Ok(EffectOutcome::impossible())
                        };
                    };
                    let new_id = cast.new_id;
                    self.record_caster_control_while_resolving(game, ctx, caster, new_id);
                    let mut outputs = with_spell_cast_event_with_outputs(
                        EffectOutcome::with_objects(vec![new_id]),
                        game,
                        new_id,
                        caster,
                        from_zone,
                        ctx.provenance,
                    )?;
                    outputs.retain_published_references([cast.outputs]);
                    let outcome = outputs.outcome.clone();
                    retained_children.push(outputs);
                    return Ok(outcome);
                }

                if is_land {
                    if !self.allow_land {
                        return Ok(EffectOutcome::target_invalid());
                    }

                    return crate::effects::zones::play_land_from_resolving_effect_with_outputs(
                        game, ctx, object_id, caster, from_zone, false,
                    )
                    .map(|outputs| {
                        let outcome = outputs.outcome.clone();
                        retained_children.push(outputs);
                        outcome
                    });
                }

                let casting_method = if from_zone == Zone::Hand {
                    CastingMethod::Normal
                } else {
                    CastingMethod::PlayFrom {
                        source: ctx.source,
                        zone: from_zone,
                        use_alternative: None,
                    }
                };

                let mut requirement = self.required_spell.clone();
                if let Some(filter) = &mut requirement
                    && let Some(bound) = filter.target_set_aggregate_constraint.take()
                    && bound.metric == crate::effect::ChoiceAggregateMetric::ManaValue
                {
                    let mut remaining = crate::effects::helpers::resolve_value(game, &bound.maximum, ctx)?;
                    for previous in ctx.get_tagged_all(ironsmith_core::PREVIOUS_ITERATED_OBJECTS_TAG)
                        .into_iter().flatten()
                    {
                        if let Some(entry) = game.stack.iter().find(|entry| !entry.is_ability
                            && game.cast_origin_snapshot(entry.object_id)
                                .is_some_and(|origin| origin.object_id == previous.object_id))
                        {
                            remaining = remaining.saturating_sub(
                                crate::filter::object_current_mana_value(game, entry.object_id) as i32);
                        }
                    }
                    filter.mana_value = Some(crate::filter::Comparison::LessThanOrEqual(remaining));
                }
                let cast_tags = ctx.tagged_objects.clone();
                let requirement_ctx =
                    requirement.as_ref().map(|_| ctx.filter_context(game));
                let result =
                    crate::game_loop::cast_spell_from_resolving_effect_with_named_price_lock_and_outputs(
                        game,
                        object_id,
                        from_zone,
                        caster,
                        &casting_method,
                        without_paying_mana_cost,
                        alternative_cost,
                        self.alternative_cost_label.as_deref(),
                        self.cost_reduction.as_ref(),
                        self.additional_mana_cost.as_ref(),
                        self.mana_spend_mode,
                        self.caster_land_mana_abilities_only,
                        cast_tags,
                        ctx.provenance,
                        &mut ctx.decision_maker,
                        requirement.as_ref().zip(requirement_ctx.as_ref()),
                    );

                let result=result.map_err(super::runtime_helpers::effect_driven_cast_error)?;
                let Some(cast) = result else {
                    return if ctx.decision_maker.awaiting_choice() {
                        Ok(EffectOutcome::count(0))
                    } else {
                        Ok(EffectOutcome::impossible())
                    };
                };
                let new_id = cast.new_id;
                self.record_caster_control_while_resolving(game, ctx, caster, new_id);
                let mut outputs = with_spell_cast_event_with_outputs(
                    EffectOutcome::with_objects(vec![new_id]),
                    game,
                    new_id,
                    caster,
                    from_zone,
                    ctx.provenance,
                )?;
                outputs.retain_published_references([cast.outputs]);
                let outcome = outputs.outcome.clone();
                retained_children.push(outputs);
                Ok(outcome)
            },
        );
        if ctx.decision_maker.awaiting_choice() {
            instruction.map(|_| {
                crate::effects::CompletedEffectOutputs::aggregate_only(EffectOutcome::count(0))
            })
        } else {
            instruction.map(|outcome| {
                crate::effects::CompletedEffectOutputs::from_children(retained_children, |_| {
                    outcome
                })
            })
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::card::CardBuilder;
    use crate::decision::SelectFirstDecisionMaker;
    use crate::events::traits::GameEventType;
    use crate::ids::{CardId, PlayerId};
    use crate::mana::{ManaCost, ManaSymbol};
    use crate::snapshot::ObjectSnapshot;
    use crate::tag::TagKey;
    use crate::target::PlayerFilter;
    use crate::target::{ObjectFilter, TaggedObjectConstraint, TaggedOpbjectRelation};
    use crate::triggers::matcher_trait::{TriggerContext, TriggerMatcher};
    use crate::types::CardType;

    fn setup_game() -> GameState {
        crate::tests::test_helpers::setup_two_player_game()
    }

    #[test]
    fn cast_tagged_spell_emits_spell_cast_event_and_bookkeeping() {
        let mut game = setup_game();
        let alice = PlayerId::from_index(0);
        let card = CardBuilder::new(CardId::new(), "Tagged Spell")
            .card_types(vec![CardType::Sorcery])
            .build();
        let exiled_id = game.create_object_from_card(&card, alice, Zone::Exile);
        let snapshot =
            ObjectSnapshot::from_object(game.object(exiled_id).expect("tagged card"), &game);
        let mut tags = std::collections::HashMap::new();
        tags.insert(TagKey::from("it"), vec![snapshot]);

        let source = game.new_object_id();
        let mut dm = SelectFirstDecisionMaker;
        let mut ctx = ExecutionContext::new(source, alice, &mut dm).with_tagged_objects(tags);

        let outcome = CastTaggedEffect::new("it", PlayerFilter::You)
            .without_paying_mana_cost()
            .execute(&mut game, &mut ctx)
            .expect("cast tagged should resolve");

        let crate::effect::OutcomeValue::Objects(ids) = outcome.value else {
            panic!("expected cast tagged to create a stack object");
        };
        let cast_id = ids[0];
        for event in &outcome.events {
            game.stage_turn_history_event(event);
        }
        assert!(game.stack.iter().any(|entry| entry.object_id == cast_id));
        assert_eq!(game.turn_store.turn_history.spells_cast_by_player(alice), 1);
        assert!(
            game.turn_store
                .turn_history
                .spell_cast_order(cast_id)
                .is_some()
        );
        assert!(
            outcome
                .events
                .iter()
                .any(|event| event.kind() == crate::events::EventKind::SpellCast),
            "cast-tagged spells should emit SpellCastEvent"
        );
    }

    #[test]
    fn cast_tagged_pays_additional_mana_and_retains_linked_spell_identity() {
        let mut game = setup_game();
        let alice = PlayerId::from_index(0);
        game.player_mut(alice)
            .expect("alice exists")
            .mana_pool
            .add(ManaSymbol::Red, 3);
        let card = CardBuilder::new(CardId::new(), "Linked Graveyard Spell")
            .card_types(vec![CardType::Sorcery])
            .mana_cost(ManaCost::from_symbols(vec![ManaSymbol::Generic(1)]))
            .build();
        let graveyard_id = game.create_object_from_card(&card, alice, Zone::Graveyard);
        let snapshot =
            ObjectSnapshot::from_object(game.object(graveyard_id).expect("tagged card"), &game);
        let mut tags = std::collections::HashMap::new();
        tags.insert(TagKey::from("chosen_spell"), vec![snapshot.clone()]);
        tags.insert(TagKey::from("__it__"), vec![snapshot]);

        let source = game.new_object_id();
        let mut dm = SelectFirstDecisionMaker;
        let mut ctx = ExecutionContext::new(source, alice, &mut dm).with_tagged_objects(tags);
        let outcome = CastTaggedEffect::new("chosen_spell", PlayerFilter::You)
            .additional_mana_cost(ManaCost::from_symbols(vec![
                ManaSymbol::Red,
                ManaSymbol::Red,
            ]))
            .execute(&mut game, &mut ctx)
            .expect("cast tagged should resolve");

        let crate::effect::OutcomeValue::Objects(ids) = &outcome.value else {
            panic!("expected linked cast on the stack: {outcome:#?}");
        };
        let cast_id = ids[0];
        assert_eq!(game.player(alice).expect("alice exists").mana_pool.red, 0);
        assert!(
            game.object(cast_id)
                .expect("cast spell")
                .cast_tagged_objects
                .contains_key(&TagKey::from("__it__"))
        );

        let spell_cast = outcome
            .events
            .iter()
            .find_map(|event| event.downcast::<crate::events::spells::SpellCastEvent>())
            .expect("spell cast event");
        let mut linked_filter = ObjectFilter::spell();
        linked_filter
            .tagged_constraints
            .push(TaggedObjectConstraint {
                tag: TagKey::from("__it__"),
                relation: TaggedOpbjectRelation::IsTaggedObject,
            });
        let trigger =
            crate::triggers::SpellCastTrigger::new(Some(linked_filter), PlayerFilter::You);
        let event =
            crate::triggers::TriggerEvent::new_with_provenance(spell_cast.clone(), ctx.provenance);
        assert!(trigger.matches(&event, &TriggerContext::for_source(source, alice, &game),));
    }

    #[test]
    fn cast_tagged_any_type_mode_is_scoped_to_that_cast() {
        let mut game = setup_game();
        let alice = PlayerId::from_index(0);
        game.player_mut(alice)
            .expect("alice exists")
            .mana_pool
            .add(ManaSymbol::Red, 1);
        let card = CardBuilder::new(CardId::new(), "Blue Graveyard Spell")
            .card_types(vec![CardType::Sorcery])
            .mana_cost(ManaCost::from_symbols(vec![ManaSymbol::Blue]))
            .build();
        let graveyard_id = game.create_object_from_card(&card, alice, Zone::Graveyard);
        let snapshot =
            ObjectSnapshot::from_object(game.object(graveyard_id).expect("tagged card"), &game);
        let mut tags = std::collections::HashMap::new();
        tags.insert(TagKey::from("chosen_spell"), vec![snapshot]);

        let source = game.new_object_id();
        let mut dm = SelectFirstDecisionMaker;
        let mut ctx = ExecutionContext::new(source, alice, &mut dm).with_tagged_objects(tags);
        let outcome = CastTaggedEffect::new("chosen_spell", PlayerFilter::You)
            .mana_spend_mode(ironsmith_core::value_model::ManaSpendMode::AnyType)
            .execute(&mut game, &mut ctx)
            .expect("any-type cast should resolve");

        assert!(outcome.status.is_success(), "{outcome:#?}");
        assert_eq!(game.stack.len(), 1);
        assert_eq!(game.player(alice).expect("alice exists").mana_pool.red, 0);
        assert_eq!(
            game.mana_spend_policy(alice, None).mode,
            ironsmith_core::value_model::ManaSpendMode::Normal,
            "the resolving instruction must not create a lasting permission"
        );
    }

    #[test]
    fn ordinary_cast_tagged_does_not_spend_red_mana_as_blue() {
        let mut game = setup_game();
        let alice = PlayerId::from_index(0);
        game.player_mut(alice)
            .expect("alice exists")
            .mana_pool
            .add(ManaSymbol::Red, 1);
        let card = CardBuilder::new(CardId::new(), "Blue Graveyard Spell")
            .card_types(vec![CardType::Sorcery])
            .mana_cost(ManaCost::from_symbols(vec![ManaSymbol::Blue]))
            .build();
        let graveyard_id = game.create_object_from_card(&card, alice, Zone::Graveyard);
        let snapshot =
            ObjectSnapshot::from_object(game.object(graveyard_id).expect("tagged card"), &game);
        let mut tags = std::collections::HashMap::new();
        tags.insert(TagKey::from("chosen_spell"), vec![snapshot]);

        let source = game.new_object_id();
        let mut dm = SelectFirstDecisionMaker;
        let mut ctx = ExecutionContext::new(source, alice, &mut dm).with_tagged_objects(tags);
        let outcome = CastTaggedEffect::new("chosen_spell", PlayerFilter::You)
            .execute(&mut game, &mut ctx)
            .expect("declined ordinary cast should not fail resolution");

        assert!(!outcome.status.is_success(), "{outcome:#?}");
        assert!(game.stack.is_empty());
        assert_eq!(game.player(alice).expect("alice exists").mana_pool.red, 1);
    }

    #[test]
    fn swindlers_scheme_style_cast_tagged_uses_the_triggering_opponent_as_caster() {
        let mut game = setup_game();
        let alice = PlayerId::from_index(0);
        let bob = PlayerId::from_index(1);
        let card = CardBuilder::new(CardId::new(), "Revealed Spell")
            .card_types(vec![CardType::Sorcery])
            .build();
        let exiled_id = game.create_object_from_card(&card, alice, Zone::Exile);
        let snapshot =
            ObjectSnapshot::from_object(game.object(exiled_id).expect("tagged card"), &game);
        let mut tags = std::collections::HashMap::new();
        tags.insert(TagKey::from("revealed_0"), vec![snapshot]);

        let source = game.new_object_id();
        let mut dm = SelectFirstDecisionMaker;
        let mut ctx = ExecutionContext::new(source, alice, &mut dm).with_tagged_objects(tags);

        let outcome = CastTaggedEffect::new("revealed_0", PlayerFilter::Specific(bob))
            .without_paying_mana_cost()
            .execute(&mut game, &mut ctx)
            .expect("cast tagged should resolve");

        let crate::effect::OutcomeValue::Objects(ids) = outcome.value else {
            panic!("expected cast tagged to create a stack object");
        };
        let cast_id = ids[0];
        let stack_entry = game
            .stack
            .iter()
            .find(|entry| entry.object_id == cast_id)
            .expect("cast spell should be on the stack");
        assert_eq!(stack_entry.controller, bob);
        let spell_cast = outcome
            .events
            .iter()
            .find_map(|event| event.downcast::<crate::events::spells::SpellCastEvent>())
            .expect("cast tagged should emit a spell-cast event");
        assert_eq!(spell_cast.caster, bob);
        assert!(
            spell_cast.snapshot().is_some(),
            "spell-cast event should preserve the triggering spell snapshot"
        );
    }

    #[test]
    fn cast_tagged_land_emits_land_play_and_etb_events() {
        let mut game = setup_game();
        let alice = PlayerId::from_index(0);
        let card = CardBuilder::new(CardId::new(), "Tagged Land")
            .card_types(vec![CardType::Land])
            .build();
        let exiled_id = game.create_object_from_card(&card, alice, Zone::Exile);
        let snapshot =
            ObjectSnapshot::from_object(game.object(exiled_id).expect("tagged land"), &game);
        let mut tags = std::collections::HashMap::new();
        tags.insert(TagKey::from("it"), vec![snapshot]);

        let source = game.new_object_id();
        let mut dm = SelectFirstDecisionMaker;
        let mut ctx = ExecutionContext::new(source, alice, &mut dm).with_tagged_objects(tags);

        let outcome = CastTaggedEffect::new("it", PlayerFilter::You)
            .allow_land()
            .execute(&mut game, &mut ctx)
            .expect("play tagged land should resolve");

        let crate::effect::OutcomeValue::Objects(ids) = outcome.value else {
            panic!("expected played land to move to battlefield");
        };
        let land_id = ids[0];
        assert!(game.battlefield.contains(&land_id));
        assert_eq!(
            game.player(alice)
                .expect("alice exists")
                .lands_played_this_turn,
            1
        );

        let pending = game.take_pending_trigger_events();
        assert!(
            pending
                .iter()
                .any(|event| event.kind() == crate::events::EventKind::EnterBattlefield),
            "playing a tagged land should queue an ETB event"
        );
        assert!(
            pending
                .iter()
                .any(|event| event.kind() == crate::events::EventKind::LandPlayed),
            "playing a tagged land should queue a LandPlayedEvent"
        );
    }

    #[test]
    fn tagged_land_plays_preserve_resolved_saga_entry_counters() {
        use crate::events::MarkersChangedEvent;
        use crate::object::CounterType;
        use crate::replacement::ReplacementAction;
        use crate::types::Subtype;

        // Exercise both live notification callers: playing the original and
        // playing a newly created copy. Non-Saga and ordinary Saga controls
        // ensure this helper no longer owns any counter placement.
        for as_copy in [false, true] {
            for mode in 0..3 {
                let mut game = setup_game();
                let alice = PlayerId::from_index(0);
                let card = CardBuilder::new(CardId::new(), "Tagged entry land")
                    .card_types(vec![CardType::Land])
                    .subtypes(if mode == 0 {
                        vec![]
                    } else {
                        vec![Subtype::Saga]
                    })
                    .build();
                let original = game.create_object_from_card(&card, alice, Zone::Exile);
                let source = game.create_object_from_card(
                    &CardBuilder::new(CardId::new(), "Entry replacement source").build(),
                    alice,
                    Zone::Battlefield,
                );
                let prevention = if mode == 2 {
                    let mut replacement =
                        crate::static_abilities::StaticAbility::double_counters_replacement(
                            ObjectFilter::default()
                                .with_type(CardType::Land)
                                .with_subtype(Subtype::Saga),
                            Some(CounterType::Lore),
                            "Prevent entry lore".into(),
                        )
                        .generate_replacement_effect(source, alice)
                        .unwrap();
                    replacement.replacement = ReplacementAction::Prevent;
                    Some(
                        game.effect_store
                            .replacement_effects
                            .add_one_shot_effect(replacement),
                    )
                } else {
                    None
                };
                let snapshot = ObjectSnapshot::from_object(game.object(original).unwrap(), &game);
                let mut tags = std::collections::HashMap::new();
                tags.insert(TagKey::from("it"), vec![snapshot]);
                game.take_pending_trigger_events();
                let mut dm = SelectFirstDecisionMaker;
                let mut ctx =
                    ExecutionContext::new(source, alice, &mut dm).with_tagged_objects(tags);
                let mut effect = CastTaggedEffect::new("it", PlayerFilter::You).allow_land();
                if as_copy {
                    effect = effect.as_copy();
                }
                let outcome = effect.execute(&mut game, &mut ctx).unwrap();
                assert!(!ctx.decision_maker.awaiting_choice());
                let crate::effect::OutcomeValue::Objects(ids) = outcome.value else {
                    panic!("expected a completed land play");
                };
                assert_eq!(ids.len(), 1);
                let entered = ids[0];
                assert!(game.battlefield.contains(&entered));
                assert_eq!(
                    game.counter_count(entered, CounterType::Lore),
                    u32::from(mode == 1)
                );
                assert_eq!(game.has_processed_saga_entry_lore(entered), mode != 0);
                assert_eq!(game.player(alice).unwrap().lands_played_this_turn, 1);
                if as_copy {
                    assert_eq!(game.object(original).unwrap().zone, Zone::Exile);
                } else {
                    assert!(game.object(original).is_none());
                }
                if let Some(prevention) = prevention {
                    assert!(
                        game.effect_store
                            .replacement_effects
                            .get_effect(prevention)
                            .is_none()
                    );
                }
                let mut events = outcome.events;
                events.extend(game.take_pending_trigger_events());
                assert_eq!(
                    events
                        .iter()
                        .filter(|event| event.kind() == crate::events::EventKind::LandPlayed)
                        .count(),
                    1
                );
                assert_eq!(
                    events
                        .iter()
                        .filter(|event| event.kind() == crate::events::EventKind::EnterBattlefield)
                        .count(),
                    1
                );
                let placements = events
                    .iter()
                    .filter_map(|event| {
                        if let Some(counter) = event.downcast::<crate::events::CounterPlacedEvent>()
                        {
                            Some((counter.permanent, counter.counter_type, counter.amount))
                        } else if let Some(marker) = event.downcast::<MarkersChangedEvent>() {
                            if let (
                                crate::marker::MarkerLocation::Object(object),
                                crate::marker::Marker::Counter(kind),
                            ) = (&marker.location, &marker.marker)
                            {
                                marker.is_added().then_some((*object, *kind, marker.amount))
                            } else {
                                None
                            }
                        } else {
                            None
                        }
                    })
                    .collect::<Vec<_>>();
                assert_eq!(
                    placements,
                    if mode == 1 {
                        vec![(entered, CounterType::Lore, 1)]
                    } else {
                        vec![]
                    }
                );
            }
        }
    }

    #[test]
    fn cast_tagged_land_is_invalid_without_play_permission() {
        let mut game = setup_game();
        let alice = PlayerId::from_index(0);
        let card = CardBuilder::new(CardId::new(), "Tagged Land")
            .card_types(vec![CardType::Land])
            .build();
        let exiled_id = game.create_object_from_card(&card, alice, Zone::Exile);
        let snapshot =
            ObjectSnapshot::from_object(game.object(exiled_id).expect("tagged land"), &game);
        let mut tags = std::collections::HashMap::new();
        tags.insert(TagKey::from("it"), vec![snapshot]);

        let source = game.new_object_id();
        let mut dm = SelectFirstDecisionMaker;
        let mut ctx = ExecutionContext::new(source, alice, &mut dm).with_tagged_objects(tags);

        let outcome = CastTaggedEffect::new("it", PlayerFilter::You)
            .execute(&mut game, &mut ctx)
            .expect("cast tagged should resolve");

        assert_eq!(outcome.status, crate::effect::OutcomeStatus::TargetInvalid);
        assert!(game.stack.is_empty());
        assert!(!game.battlefield.contains(&exiled_id));
    }

    #[test]
    fn cast_tagged_copy_applies_inline_cost_reduction() {
        let mut game = setup_game();
        let alice = PlayerId::from_index(0);
        game.player_mut(alice)
            .expect("alice exists")
            .mana_pool
            .add(ManaSymbol::Blue, 2);

        let card = CardBuilder::new(CardId::new(), "Reduced Copy Spell")
            .card_types(vec![CardType::Instant])
            .mana_cost(ManaCost::from_symbols(vec![
                ManaSymbol::Generic(3),
                ManaSymbol::Blue,
            ]))
            .build();
        let hand_id = game.create_object_from_card(&card, alice, Zone::Hand);
        let snapshot =
            ObjectSnapshot::from_object(game.object(hand_id).expect("tagged card"), &game);
        let mut tags = std::collections::HashMap::new();
        tags.insert(TagKey::from("it"), vec![snapshot]);

        let source = game.new_object_id();
        let mut dm = SelectFirstDecisionMaker;
        let mut ctx = ExecutionContext::new(source, alice, &mut dm).with_tagged_objects(tags);

        let outcome = CastTaggedEffect::new("it", PlayerFilter::You)
            .as_copy()
            .cost_reduction(ManaCost::from_symbols(vec![ManaSymbol::Generic(2)]))
            .execute(&mut game, &mut ctx)
            .expect("cast tagged should resolve");

        assert!(
            outcome.status.is_success(),
            "expected reduced copy cast to succeed"
        );
        assert_eq!(
            game.player(alice).expect("alice exists").mana_pool.blue,
            0,
            "expected the reduced cost to spend exactly the available mana"
        );
        assert_eq!(
            game.stack.len(),
            1,
            "expected the copied spell on the stack"
        );
    }
}

#[cfg(test)]
mod replacement_cast_tagged_land_owner_contract_tests {
    use super::*;
    use crate::card::CardBuilder;
    use crate::decision::DecisionMaker;
    use crate::effect::{Effect, Value};
    use crate::ids::{CardId, ObjectId, PlayerId};
    use crate::object::CounterType;
    use crate::replacement::{ReplacementAction, ReplacementEffect};
    use crate::snapshot::ObjectSnapshot;
    use crate::target::{ChooseSpec, ObjectFilter, PlayerFilter};
    use crate::types::CardType;
    struct Answers {
        player: PlayerId,
        pause: bool,
        pending: bool,
        calls: usize,
        binding: bool,
    }
    impl DecisionMaker for Answers {
        fn decide_boolean(
            &mut self,
            game: &GameState,
            _: &crate::decisions::context::BooleanContext,
        ) -> bool {
            self.calls += 1;
            let lands = game
                .battlefield
                .iter()
                .copied()
                .filter(|id| game.object(*id).unwrap().is_land())
                .collect::<Vec<_>>();
            assert_eq!(lands.len(), 1, "the original land arrives before additions");
            assert_eq!(
                game.player(self.player).unwrap().lands_played_this_turn,
                1,
                "authored land-play bookkeeping precedes additions"
            );
            if self.binding {
                assert_eq!(game.counter_count(lands[0], CounterType::PlusOnePlusOne), 1);
            }
            self.pending = self.pause;
            !self.pending
        }
        fn awaiting_choice(&self) -> bool {
            self.pending
        }
    }
    fn card(game: &mut GameState, owner: PlayerId, kind: CardType, zone: Zone) -> ObjectId {
        game.create_object_from_card(
            &CardBuilder::new(CardId::new(), "Tagged land fixture")
                .card_types(vec![kind])
                .build(),
            owner,
            zone,
        )
    }
    fn check(as_copy: bool, mode: u8) {
        let mut game = crate::tests::test_helpers::setup_two_player_game();
        let alice = PlayerId::from_index(0);
        let bob = PlayerId::from_index(1);
        let parent = card(&mut game, alice, CardType::Artifact, Zone::Battlefield);
        let source = card(&mut game, bob, CardType::Artifact, Zone::Battlefield);
        let target = card(&mut game, alice, CardType::Land, Zone::Exile);
        let selected = ObjectSnapshot::from_object(game.object(target).unwrap(), &game);
        let sentinel = ObjectSnapshot::from_object(game.object(parent).unwrap(), &game);
        let effects = match mode {
            1 => vec![Effect::gain_life(3), Effect::lose_life(Value::X)],
            3 => vec![
                Effect::new(crate::effects::PutCountersEffect::new(
                    CounterType::PlusOnePlusOne,
                    1,
                    ChooseSpec::tagged("it"),
                )),
                Effect::may(vec![Effect::gain_life(0)]),
            ],
            _ => vec![
                Effect::gain_life(3),
                Effect::may(vec![Effect::gain_life(4)]),
            ],
        };
        let shield = game.effect_store.replacement_effects.add_one_shot_effect(
            ReplacementEffect::with_matcher(
                source,
                bob,
                crate::events::zones::matchers::WouldChangeZoneMatcher::new(
                    ObjectFilter::default().with_type(CardType::Land),
                    Some(if as_copy { Zone::Command } else { Zone::Exile }),
                    Some(Zone::Battlefield),
                ),
                ReplacementAction::Additionally(effects),
            ),
        );
        game.take_pending_trigger_events();
        let before_ids = game.next_object_id_counter();
        let before_objects = game.objects_in_deterministic_order().len();
        let mut dm = Answers {
            player: alice,
            pause: mode == 2,
            pending: false,
            calls: 0,
            binding: mode == 3,
        };
        let mut ctx = ExecutionContext::new(parent, alice, &mut dm);
        ctx.set_tagged_objects("casted", vec![selected.clone()]);
        ctx.set_tagged_objects("it", vec![sentinel.clone()]);
        let mut effect = CastTaggedEffect::new("casted", PlayerFilter::You).allow_land();
        if as_copy {
            effect = effect.as_copy();
        }
        let result = effect.execute(&mut game, &mut ctx);
        if mode == 1 {
            assert!(matches!(result, Err(ExecutionError::UnresolvableValue(_))));
        } else if mode == 2 {
            assert!(ctx.decision_maker.awaiting_choice());
            assert!(result.unwrap().events.is_empty());
        } else {
            let outcome = result.unwrap();
            assert_eq!(outcome.objects().unwrap().len(), 1);
            let arrival = outcome.objects().unwrap()[0];
            assert!(game.battlefield.contains(&arrival));
            assert_eq!(game.player(alice).unwrap().lands_played_this_turn, 1);
            assert_eq!(game.player(alice).unwrap().life, 20);
            assert_eq!(
                game.player(bob).unwrap().life,
                if mode == 3 { 20 } else { 27 }
            );
            if mode == 3 {
                assert_eq!(game.counter_count(arrival, CounterType::PlusOnePlusOne), 1);
                assert!(
                    outcome
                        .execution_facts
                        .iter()
                        .filter_map(|fact| match fact {
                            crate::effect::ExecutionFact::AffectedObjectMemory(memory) =>
                                Some(memory.as_slice()),
                            _ => None,
                        })
                        .flatten()
                        .any(|memory| memory.object_id == arrival
                            && memory.zone == Zone::Battlefield)
                );
                assert!(
                    !outcome
                        .affected_object_memory()
                        .unwrap_or(&[])
                        .iter()
                        .any(|memory| memory.object_id == arrival
                            && memory.zone == Zone::Battlefield),
                    "auxiliary post-move counter memory is not original movement memory"
                );
            } else {
                assert_eq!(
                    outcome
                        .events
                        .iter()
                        .filter_map(|event| event.downcast::<crate::events::LifeGainEvent>())
                        .map(|event| (event.player, event.amount))
                        .collect::<Vec<_>>(),
                    vec![(bob, 3), (bob, 4)]
                );
            }
            // Added programs capture the completed original's triggers before
            // executing their instructions, consuming the pending queue.
            assert_eq!(
                game.turn_store
                    .turn_history
                    .event_kind_count(crate::events::EventKind::LandPlayed),
                1
            );
            let played = game.turn_store.turn_history.projected_records()
                .find_map(|record| record.event.downcast::<crate::events::LandPlayedEvent>())
                .expect("original completed land-play notice");
            assert_eq!(played.completed_destination, Some(Zone::Battlefield));
            let snapshot = played.snapshot.as_ref().expect("checked original play snapshot");
            assert_eq!(snapshot.object_id, arrival);
            assert_eq!(snapshot.counters.get(&CounterType::PlusOnePlusOne).copied().unwrap_or(0), 0,
                "original play evidence precedes the replacement's additional counter instruction");
            assert_eq!(
                game.objects_in_deterministic_order().len(),
                before_objects + usize::from(as_copy)
            );
            if as_copy {
                assert_eq!(game.object(target).unwrap().zone, Zone::Exile);
            }
            assert!(
                game.effect_store
                    .replacement_effects
                    .get_effect(shield)
                    .is_none()
            );
        }
        assert_eq!(ctx.source, parent);
        assert_eq!(ctx.controller, alice);
        assert_eq!(
            ctx.get_tagged_all("it").unwrap()[0].object_id,
            sentinel.object_id
        );
        assert_eq!(
            ctx.get_tagged_all("casted").unwrap()[0].object_id,
            selected.object_id
        );
        assert_eq!(game.counter_count(parent, CounterType::PlusOnePlusOne), 0);
        if mode == 1 || mode == 2 {
            assert_eq!(game.next_object_id_counter(), before_ids);
            assert_eq!(game.objects_in_deterministic_order().len(), before_objects);
            assert_eq!(game.object(target).unwrap().zone, Zone::Exile);
            assert_eq!(game.player(alice).unwrap().lands_played_this_turn, 0);
            assert_eq!(game.player(bob).unwrap().life, 20);
            assert!(game.command_zone.is_empty());
            assert!(
                game.effect_store
                    .replacement_effects
                    .get_effect(shield)
                    .is_some()
            );
            assert!(game.take_pending_trigger_events().is_empty());
        }
        drop(ctx);
        if mode == 0 || mode == 3 {
            assert_eq!(dm.calls, 1);
        }
        if mode == 2 {
            assert_eq!(dm.calls, 1);
            dm.pause = false;
            dm.pending = false;
            let mut ctx = ExecutionContext::new(parent, alice, &mut dm);
            ctx.set_tagged_objects("casted", vec![selected]);
            let outcome = effect.execute(&mut game, &mut ctx).unwrap();
            assert_eq!(outcome.objects().unwrap().len(), 1);
            assert_eq!(game.player(bob).unwrap().life, 27);
            assert_eq!(game.player(alice).unwrap().lands_played_this_turn, 1);
            assert!(
                game.effect_store
                    .replacement_effects
                    .get_effect(shield)
                    .is_none()
            );
            assert!(!ctx.decision_maker.awaiting_choice());
            drop(ctx);
            assert_eq!(dm.calls, 2);
        }
    }
    #[test]
    fn land_additions_follow_original_play() {
        check(false, 0);
    }
    #[test]
    fn land_error_restores_entire_play() {
        check(false, 1);
    }
    #[test]
    fn land_pending_replays_entire_play() {
        check(false, 2);
    }
    #[test]
    fn land_addition_binds_arrival_and_returns_facts() {
        check(false, 3);
    }
    #[test]
    fn copy_additions_follow_original_play() {
        check(true, 0);
    }
    #[test]
    fn copy_error_restores_provisional_copy_and_play() {
        check(true, 1);
    }
    #[test]
    fn copy_pending_replays_provisional_copy_and_play() {
        check(true, 2);
    }
    #[test]
    fn copy_addition_binds_arrival_and_returns_facts() {
        check(true, 3);
    }
}

#[cfg(test)]
mod captured_cast_current_incarnation_tests {
    use super::*;
    #[test]
    fn retained_old_object_record_does_not_restore_a_captured_cast_reference(){
        let player=crate::PlayerId(0);let mut game=GameState::new(vec!["A".into(),"B".into()],20);
        let card=crate::card::CardBuilder::new(crate::CardId::new(),"Retained exile witness").card_types(vec![crate::CardType::Sorcery]).build();
        let old=game.create_object_from_card(&card,player,Zone::Exile);let snapshot=crate::snapshot::ObjectSnapshot::from_object(game.object(old).unwrap(),&game);
        let mut newer=game.object(old).unwrap().clone();newer.id=game.new_object_id();let newer_id=newer.id;game.add_object(newer);
        assert!(game.object(old).is_some());assert_eq!(game.find_object_by_stable_id(snapshot.stable_id),Some(newer_id));
        let mut ctx=ExecutionContext::new_default(old,player);ctx.set_tagged_objects("saved",vec![snapshot]);ctx.exact_object_reference_tags.insert(crate::tag::TagKey::from("saved"));
        let outcome=CastTaggedEffect::new("saved",crate::target::PlayerFilter::You).as_copy().execute(&mut game,&mut ctx).unwrap();
        assert_eq!(outcome.status,crate::effect::OutcomeStatus::TargetInvalid);assert!(game.stack.is_empty());
    }
}


#[cfg(test)]
mod captured_price_receipt_tests {
    use super::*;
    use crate::{ObjectId,PlayerId};
    use crate::card::CardBuilder;
    use crate::ids::CardId;
    use crate::mana::{ManaCost,ManaSymbol};
    use crate::target::PlayerFilter;
    const A:PlayerId=PlayerId(0);
    const LABEL:&str="captured announcement price";
    fn price()->crate::cost::TotalCost{crate::cost::TotalCost::from_costs(vec![
        crate::costs::Cost::mana(ManaCost::new().add_generic(1)),crate::costs::Cost::life(2),
    ])}
    struct Payment { cancel:bool,asked:usize }
    impl crate::decision::DecisionMaker for Payment {
        fn decide_mana_payment(&mut self,game:&GameState,ctx:&crate::decisions::context::ManaPaymentContext)->crate::mana_payment::ManaPaymentResponse{
            self.asked+=1;
            let spell=game.object(ctx.source).unwrap();
            assert!(!spell.optional_costs_paid.paid_custom_keyword(LABEL),"price intent is not a completed payment");
            assert!(spell.cast_alternative_method.is_none(),"proposal must not install a receipt on the object");
            if self.cancel{crate::mana_payment::ManaPaymentResponse::Cancel}else{
                crate::decision::DecisionMaker::decide_mana_payment(&mut crate::decision::SelectFirstDecisionMaker,game,ctx)
            }
        }
    }
    fn setup(zone:Zone)->(GameState,ObjectId,CastTaggedEffect,crate::snapshot::ObjectSnapshot){
        let mut game=crate::tests::test_helpers::setup_two_player_game();
        let card=CardBuilder::new(CardId::new(),"Captured-price spell")
            .card_types(vec![crate::CardType::Sorcery]).mana_cost(ManaCost::new().add_generic(9)).build();
        let id=game.create_object_from_card(&card,A,zone);
        let snapshot=crate::snapshot::ObjectSnapshot::from_object(game.object(id).unwrap(),&game);
        let mut effect=CastTaggedEffect::new("captured",PlayerFilter::You).with_alternative_cost(price());
        effect.alternative_cost_label=Some(LABEL.into());
        (game,id,effect,snapshot)
    }
    #[test]
    fn named_price_is_recorded_before_cast_observers_only_after_full_success_and_survives_copy(){
        for zone in [Zone::Hand,Zone::Exile]{for as_copy in [false,true]{
            let (mut game,original,mut effect,snapshot)=setup(zone);
            if as_copy{effect=effect.as_copy();}
            game.player_mut(A).unwrap().mana_pool.add(ManaSymbol::Colorless,1);
            let source=game.new_object_id();let mut dm=Payment{cancel:false,asked:0};
            let mut ctx=ExecutionContext::new(source,A,&mut dm);ctx.set_tagged_objects("captured",vec![snapshot]);
            let outcome=effect.execute(&mut game,&mut ctx).unwrap();drop(ctx);assert!(dm.asked>0);
            let crate::effect::OutcomeValue::Objects(ids)=&outcome.value else{panic!("one completed cast")};assert_eq!(ids.len(),1);let spell=ids[0];
            assert_eq!(game.player(A).unwrap().mana_pool.total(),0);assert_eq!(game.player(A).unwrap().life,18);
            let object=game.object(spell).unwrap();assert!(object.optional_costs_paid.paid_custom_keyword(LABEL));
            let method=object.cast_alternative_method.as_deref().unwrap();assert_eq!(method.name(),LABEL);assert_eq!(method.total_cost().unwrap().costs().len(),2,"full mana plus life recipe retained");
            if as_copy{assert_eq!(game.object(original).unwrap().zone,zone);assert!(!game.object(original).unwrap().optional_costs_paid.paid_custom_keyword(LABEL));}
            let copy_id=game.new_object_id();
            let copy=crate::object::Object::spell_copy_of(game.object(spell).unwrap(),copy_id,A);
            assert!(copy.optional_costs_paid.paid_custom_keyword(LABEL));assert_eq!(copy.cast_alternative_method.as_deref().unwrap().total_cost().unwrap().costs().len(),2);
            let mut events=outcome.events;events.extend(game.take_pending_trigger_events());
            let mut seen=std::collections::HashSet::new();let casts=events.iter().filter(|event|event.downcast::<crate::events::spells::SpellCastEvent>().is_some_and(|cast|cast.spell==spell)&&seen.insert(event.occurrence_key())).collect::<Vec<_>>();
            assert_eq!(casts.len(),1,"one completed announcement publishes one cast occurrence");
            let cast=casts[0].downcast::<crate::events::spells::SpellCastEvent>().unwrap();
            assert!(cast.snapshot.as_ref().unwrap().optional_costs_paid.paid_custom_keyword(LABEL),"cast observer captures receipt, never a later mutation");
        }}
    }
    #[test]
    fn canceled_or_unpayable_named_price_leaves_no_marker_recipe_or_cast(){
        for cancel in [false,true]{
            let (mut game,original,effect,snapshot)=setup(Zone::Hand);
            if cancel{game.player_mut(A).unwrap().mana_pool.add(ManaSymbol::Colorless,1);}
            let source=game.new_object_id();let mut dm=Payment{cancel,asked:0};
            let mut ctx=ExecutionContext::new(source,A,&mut dm);ctx.set_tagged_objects("captured",vec![snapshot]);
            let _=effect.execute(&mut game,&mut ctx);drop(ctx);
            assert!(game.stack.is_empty());assert_eq!(game.object(original).unwrap().zone,Zone::Hand);
            assert!(!game.object(original).unwrap().optional_costs_paid.paid_custom_keyword(LABEL));assert!(game.object(original).unwrap().cast_alternative_method.is_none());
            assert_eq!(game.player(A).unwrap().mana_pool.total(),u32::from(cancel));assert_eq!(game.player(A).unwrap().life,20);
            assert_eq!(game.turn_store.turn_history.spells_cast_by_player(A),0);
        }
    }
    #[test]
    fn unnamed_price_never_infers_a_paid_name_from_stale_object_metadata(){
        let (mut game,original,mut effect,snapshot)=setup(Zone::Hand);effect.alternative_cost_label=None;
        game.object_mut(original).unwrap().cast_alternative_method=Some(Box::new(
            crate::alternative_cast::AlternativeCastingMethod::Composed{name:"stale price".into(),total_cost:price(),condition:None,prototype_power_toughness:None,uses_land_play:false,instructions:ironsmith_core::ZoneCastInstructions::default()}));
        game.player_mut(A).unwrap().mana_pool.add(ManaSymbol::Colorless,1);
        let source=game.new_object_id();let mut dm=crate::decision::SelectFirstDecisionMaker;
        let mut ctx=ExecutionContext::new(source,A,&mut dm);ctx.set_tagged_objects("captured",vec![snapshot]);
        let outcome=effect.execute(&mut game,&mut ctx).unwrap();
        let crate::effect::OutcomeValue::Objects(ids)=outcome.value else{panic!("cast result")};
        assert!(!game.object(ids[0]).unwrap().optional_costs_paid.paid_custom_keyword("stale price"));
        assert!(!game.object(ids[0]).unwrap().optional_costs_paid.paid_custom_keyword(LABEL));
    }
    #[test]
    fn malformed_named_price_is_rejected_before_proposal_or_payment(){
        for missing_cost in [false,true]{
            let (mut game,original,mut effect,snapshot)=setup(Zone::Hand);
            if missing_cost{effect.alternative_cost=None;}else{effect.alternative_cost_label=Some(String::new());}
            game.player_mut(A).unwrap().mana_pool.add(ManaSymbol::Colorless,1);
            let source=game.new_object_id();let mut dm=Payment{cancel:false,asked:0};
            let mut ctx=ExecutionContext::new(source,A,&mut dm);ctx.set_tagged_objects("captured",vec![snapshot]);
            assert!(effect.execute(&mut game,&mut ctx).is_err());drop(ctx);assert_eq!(dm.asked,0);
            assert_eq!(game.object(original).unwrap().zone,Zone::Hand);assert!(game.stack.is_empty());
            assert_eq!(game.player(A).unwrap().mana_pool.total(),1);assert_eq!(game.player(A).unwrap().life,20);
            assert!(game.object(original).unwrap().cast_alternative_method.is_none());
        }
    }

}
