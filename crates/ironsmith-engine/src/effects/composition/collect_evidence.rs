//! Collect evidence using one typed action for effects and costs.
use crate::decisions::{make_decision, specs::XValueSpec};
use crate::effect::{
    ChoiceAggregateConstraint, ChoiceAggregateMetric, ChoiceCount, EffectOutcome, ExecutionFact,
    OutcomeValue, Value,
};
use crate::effects::helpers::resolve_value;
use crate::effects::{
    ChooseObjectsEffect, CostExecutableEffect, CostValidationError, EffectExecutor,
    ExecutionContext, ExecutionError, ExileEffect,
};
use crate::events::{KeywordActionEvent, KeywordActionKind};
use crate::game_state::GameState;
use crate::ids::{ObjectId, PlayerId};
use crate::object::ObjectKind;
use crate::target::{ChooseSpec, ObjectFilter, PlayerFilter};
use crate::zone::Zone;

pub type CollectEvidenceEffect = ironsmith_core::CollectEvidenceEffect;
const CHOSEN_EVIDENCE: &str = "__collect_evidence_cards";

pub(crate) fn evidence_capacity(
    game: &GameState,
    player: PlayerId,
    excluded: Option<ObjectId>,
) -> u32 {
    let ids = game
        .player(player)
        .into_iter()
        .flat_map(|player| player.graveyard.iter().copied())
        .filter(|id| Some(*id) != excluded)
        .filter(|id| {
            game.object(*id).is_some_and(|object| {
                object.kind == ObjectKind::Card
                    && object.zone == Zone::Graveyard
                    && object.owner == player
            })
        });
    crate::targeting::aggregate_object_set_value(game, ids, ChoiceAggregateMetric::ManaValue).max(0)
        as u32
}

pub(crate) fn evidence_requirement(
    effect: &CollectEvidenceEffect,
    game: &GameState,
    ctx: &ExecutionContext,
) -> Result<u32, ExecutionError> {
    if matches!(effect.amount.unhinted(), Value::X) && ctx.x_value.is_none() {
        return Ok(0);
    }
    Ok(resolve_value(game, &effect.amount, ctx)?.max(0) as u32)
}

fn evidence_choice(amount: Value) -> ChooseObjectsEffect {
    let mut constraint = ChoiceAggregateConstraint::total_mana_value_at_least(0);
    constraint.minimum = Some(amount);
    ChooseObjectsEffect::new(ObjectFilter::default().nontoken().in_zone(Zone::Graveyard)
        .owned_by(PlayerFilter::You), ChoiceCount::any_number(), PlayerFilter::You, CHOSEN_EVIDENCE)
        .with_aggregate_constraint(constraint)
}

crate::effect_defaults!(CollectEvidenceEffect => CollectEvidenceEffect;
    TargetingCapability, PreparedActionCapability, ManaProductionCapability, EffectForecast
);

impl crate::effects::EffectStructure for CollectEvidenceEffect {
    fn visit_child_effects(&self, visitor: &mut dyn FnMut(&crate::effect::Effect)) {
        visitor(&crate::effect::Effect::new(evidence_choice(self.amount.clone())));
        visitor(&crate::effect::Effect::new(ExileEffect::with_spec(ChooseSpec::tagged(CHOSEN_EVIDENCE))));
    }
}

impl crate::effects::CostCapability for CollectEvidenceEffect {
    fn as_cost_executable(&self) -> Option<&dyn CostExecutableEffect> {
        Some(self)
    }

    fn references_cost_x(&self) -> bool {
        matches!(self.amount.unhinted(), Value::X)
    }

    fn max_cost_x(&self, game: &GameState, source: ObjectId, controller: PlayerId) -> Option<u32> {
        let _ = source;
        matches!(self.amount.unhinted(), Value::X)
            .then(|| evidence_capacity(game, controller, None))
    }
    fn cost_description(&self) -> Option<String> {
        self.cost_description_parts().map(|parts| parts.text())
    }

    fn cost_description_parts(&self) -> Option<crate::effects::CostDescriptionParts> {
        use crate::effects::{CostDescriptionParts, CostVerb};
        let amount = match self.amount.unhinted() {
            Value::Fixed(amount) => amount.to_string(),
            Value::X => "X".into(),
            _ => return None,
        };
        Some(if self.ordinary_exile {
            CostDescriptionParts::new(
                CostVerb::Exile,
                format!("cards with total mana value {amount} or greater from your graveyard"),
            )
        } else {
            CostDescriptionParts::new(CostVerb::CollectEvidence, amount)
        })
    }
}

impl EffectExecutor for CollectEvidenceEffect {
    #[crate::effects::project_effect_outcome]
    fn execute_with_outputs(
        &self,
        game: &mut GameState,
        ctx: &mut ExecutionContext,
    ) -> Result<crate::effects::CompletedEffectOutputs, ExecutionError> {
        super::execute_transaction(
            game,
            ctx,
            || crate::effects::CompletedEffectOutputs::aggregate_only(EffectOutcome::count(0)),
            |game, ctx| {
                let tagged_before = ctx.tagged_objects.clone();
                let available = evidence_capacity(game, ctx.controller, None);
                if matches!(self.amount.unhinted(), Value::X) && ctx.x_value.is_none() {
                    let selected = make_decision(
                        game,
                        ctx.decision_maker,
                        ctx.controller,
                        Some(ctx.source),
                        XValueSpec::new(ctx.source, available),
                    );
                    if ctx.decision_maker.awaiting_choice() {
                        return Ok(crate::effects::CompletedEffectOutputs::aggregate_only(
                            EffectOutcome::count(0),
                        ));
                    }
                    if selected > available {
                        return Err(ExecutionError::InvalidTarget);
                    }
                    // This is an announcement made by the action, not the total
                    // value overpaid. Reflexive follow-ups retain this chosen X.
                    ctx.x_value = Some(selected);
                }
                let required = evidence_requirement(self, game, ctx)?;
                if available < required {
                    return Ok(crate::effects::CompletedEffectOutputs::aggregate_only(
                        EffectOutcome::declined(),
                    ));
                }
                let choose = evidence_choice(Value::Fixed(required as i32));
                ctx.tagged_objects.remove(CHOSEN_EVIDENCE);
                let choice = choose.execute_child_with_outputs(game, ctx)?;
                if ctx.decision_maker.awaiting_choice() {
                    return Ok(crate::effects::CompletedEffectOutputs::aggregate_only(
                        EffectOutcome::count(0),
                    ));
                }
                let chosen = ctx
                    .tagged_objects
                    .get(CHOSEN_EVIDENCE)
                    .cloned()
                    .unwrap_or_default();
                let ids: Vec<_> = chosen.iter().map(|snapshot| snapshot.object_id).collect();
                let identities_valid = ids.iter().all(|id| {
                    game.object(*id).is_some_and(|object| {
                        object.kind == ObjectKind::Card
                            && object.zone == Zone::Graveyard
                            && object.owner == ctx.controller
                    })
                });
                let total = crate::targeting::aggregate_object_set_value(
                    game,
                    ids.iter().copied(),
                    ChoiceAggregateMetric::ManaValue,
                )
                .max(0) as u32;
                if !identities_valid || total < required {
                    return Err(ExecutionError::InvalidTarget);
                }
                let mut outcomes = vec![choice];
                // The normal zone-change pipeline owns replacements and source
                // linkage. There is no substitute direct object move here.
                if !ids.is_empty() {
                    outcomes.push(
                        ExileEffect::with_spec(ChooseSpec::Tagged(CHOSEN_EVIDENCE.into()))
                            .execute_child_with_outputs(game, ctx)?,
                    );
                }
                if ctx.decision_maker.awaiting_choice() {
                    return Ok(crate::effects::CompletedEffectOutputs::aggregate_only(
                        EffectOutcome::count(0),
                    ));
                }
                ctx.tagged_objects = tagged_before;
                let exiled_count = if ids.is_empty() { 0 } else { outcomes.last().map(|output| output.outcome.count_or_zero()).unwrap_or(0) };
                let mut outputs = crate::effects::CompletedEffectOutputs::from_children(
                    outcomes,
                    EffectOutcome::aggregate,
                );
                outputs.outcome = outputs
                    .outcome
                    .with_execution_fact(ExecutionFact::ChosenObjects(ids));
                if self.ordinary_exile {
                    outputs.outcome.set_value(OutcomeValue::Count(exiled_count));
                    return Ok(outputs);
                }
                // Collecting zero (including choosing no cards) is one completed
                // action and triggers “whenever you collect evidence”.
                outputs.outcome.set_value(OutcomeValue::Count(1));
                outputs
                    .outcome
                    .set_status(crate::effect::OutcomeStatus::Succeeded);
                super::complete_keyword_action_with_outputs(
                    game,
                    ctx,
                    outputs,
                    KeywordActionEvent::new(
                        KeywordActionKind::CollectEvidence,
                        ctx.controller,
                        ctx.source,
                        required,
                    ),
                )
            },
        )
    }
}
impl CostExecutableEffect for CollectEvidenceEffect {
    fn payment_x_from_outcome(
        &self,
        _outcome: &EffectOutcome,
        execution: &ExecutionContext,
    ) -> Result<Option<u32>, CostValidationError> {
        // Evidence may exceed the announced X; that does not redefine it.
        Ok(execution.x_value)
    }

    fn can_execute_as_cost(
        &self,
        game: &GameState,
        source: ObjectId,
        controller: PlayerId,
    ) -> Result<(), CostValidationError> {
        CostExecutableEffect::can_execute_as_cost_with_reason(
            self,
            game,
            source,
            controller,
            crate::costs::PaymentReason::ActivateAbility,
        )
    }
    fn can_execute_as_cost_with_reason(
        &self,
        game: &GameState,
        source: ObjectId,
        controller: PlayerId,
        reason: crate::costs::PaymentReason,
    ) -> Result<(), CostValidationError> {
        let ctx = ExecutionContext::new_default(source, controller);
        let required = evidence_requirement(self, game, &ctx)
            .map_err(|error| CostValidationError::Other(format!("{error:?}")))?;
        let exclude = matches!(reason, crate::costs::PaymentReason::CastSpell).then_some(source);
        if evidence_capacity(game, controller, exclude) < required {
            return Err(CostValidationError::NotEnoughCards);
        }
        Ok(())
    }
}
