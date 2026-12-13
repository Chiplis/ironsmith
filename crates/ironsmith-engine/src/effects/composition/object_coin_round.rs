//! One flip per object followed by an action on the matching results (CR 608.2f).
use super::prepared_iteration::IterationTagScope;
use crate::effect::{Effect, EffectOutcome, EffectPredicate};
use crate::effects::{
    ActionProgramCursor, CompletedEffectOutputs, DestroyEffect, ExecutionContext, ExecutionError,
    FlipCoinEffect, IfEffect, PreventAllCombatDamageEffect, ProgramAction, ProgramCompletion,
    WithIdEffect,
};
use crate::game_state::GameState;
use crate::ids::ObjectId;
use crate::snapshot::ObjectSnapshot;
use crate::tag::TagKey;
use crate::target::{ChooseSpec, PlayerFilter};
use ironsmith_core::{CoinFlipKind, CombatDamagePreventionTarget};

pub(super) fn cursor(
    effects: &[Effect],
    matching: &[(ObjectId, ObjectSnapshot)],
    game: &GameState,
) -> Result<Option<Box<dyn ActionProgramCursor>>, ExecutionError> {
    let [producer, consumer] = effects else {
        return Ok(None);
    };
    let Some(producer) = producer.downcast_ref::<WithIdEffect>() else {
        return Ok(None);
    };
    let Some(flip) = producer.effect.downcast_ref::<FlipCoinEffect>() else {
        return Ok(None);
    };
    let Some(branch) = consumer.downcast_ref::<IfEffect>() else {
        return Ok(None);
    };
    if branch.condition != producer.id
        || branch.per_player_result
        || !branch.else_.is_empty()
        || !matches!(
            branch.predicate,
            EffectPredicate::Value(_) | EffectPredicate::Happened | EffectPredicate::DidNotHappen
        )
        || flip.player != PlayerFilter::You
        || flip.count != 1
        || flip.repeat_until_loss
        || flip.count_value.is_some()
        || flip.opponent_results.is_some()
        || flip.loss_action.is_some()
        || flip.stop_condition.is_some()
    {
        return Ok(None);
    }
    let [action] = branch.then.as_slice() else {
        return Ok(None);
    };
    let tag = TagKey::from("__coin_result_objects__");
    let spec = ChooseSpec::tagged(tag.clone());
    let action = if action
        .downcast_ref::<DestroyEffect>()
        .is_some_and(|destroy| destroy.spec == ChooseSpec::Iterated)
    {
        Effect::new(DestroyEffect::with_spec(spec))
    } else if let Some(prevent) = action.downcast_ref::<PreventAllCombatDamageEffect>()
        && prevent.target == CombatDamagePreventionTarget::From(ChooseSpec::Iterated)
    {
        Effect::new(PreventAllCombatDamageEffect {
            target: CombatDamagePreventionTarget::From(spec),
            ..prevent.clone()
        })
    } else {
        return Ok(None);
    };
    if matching.is_empty() {
        return Ok(Some(super::action_program::finished_program_cursor(
            CompletedEffectOutputs::aggregate_only(EffectOutcome::count(0)),
        )));
    }
    let mut grouped = flip.clone();
    grouped.count =
        u32::try_from(matching.len()).map_err(|_| ExecutionError::ResourceAllocationFailed {
            resource: "object-associated coin batch",
            requested: matching.len(),
        })?;
    grouped.association_labels = matching
        .iter()
        .map(|(id, card)| {
            let name = if game.is_face_down(*id) {
                "Face-down permanent"
            } else {
                &card.name
            };
            format!("{name} (#{})", id.0)
        })
        .collect();
    Ok(Some(Box::new(ObjectCoinRound {
        flip: Some(Effect::new(WithIdEffect::new(
            producer.id,
            Effect::new(grouped),
        ))),
        kind: flip.kind,
        predicate: branch.predicate.clone(),
        objects: matching.iter().map(|(_, o)| o.clone()).collect(),
        action: Some(action),
        tag,
        scope: None,
        outputs: Vec::new(),
    })))
}

struct ObjectCoinRound {
    flip: Option<Effect>,
    kind: CoinFlipKind,
    predicate: EffectPredicate,
    objects: Vec<ObjectSnapshot>,
    action: Option<Effect>,
    tag: TagKey,
    scope: Option<IterationTagScope>,
    outputs: Vec<CompletedEffectOutputs>,
}

impl std::fmt::Debug for ObjectCoinRound {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ObjectCoinRound")
            .field("objects", &self.objects.len())
            .finish()
    }
}

impl ActionProgramCursor for ObjectCoinRound {
    fn next_action(
        &mut self,
        _game: &mut GameState,
        ctx: &mut ExecutionContext,
    ) -> Result<Option<ProgramAction>, ExecutionError> {
        if let Some(flip) = self.flip.take() {
            return Ok(Some(ProgramAction::new(flip)));
        }
        if let Some(scope) = self.scope.take() {
            scope.leave(ctx);
        }
        let Some(action) = self.action.take() else {
            return Ok(None);
        };
        let flips = self
            .outputs
            .first()
            .and_then(|packet| packet.outcome.coin_flip_results())
            .filter(|flips| flips.len() == self.objects.len())
            .ok_or_else(|| {
                ExecutionError::InternalError("a coin round lost its object associations".into())
            })?;
        let selected = self
            .objects
            .drain(..)
            .zip(flips)
            .filter_map(|(object, flip)| {
                let positive = match self.kind {
                    CoinFlipKind::Called => flip.winner == Some(flip.player),
                    CoinFlipKind::FaceOnly => flip.face == ironsmith_core::CoinFace::Heads,
                };
                let applies = match &self.predicate {
                    EffectPredicate::Happened => positive,
                    EffectPredicate::DidNotHappen => !positive,
                    EffectPredicate::Value(test) => test.evaluate(i32::from(positive)),
                    _ => unreachable!("only coin count predicates form an object coin round"),
                };
                applies.then_some(object)
            })
            .collect::<Vec<_>>();
        if selected.is_empty() {
            return Ok(None);
        }
        self.scope = Some(IterationTagScope::enter(
            ctx,
            [(self.tag.clone(), Some(selected))],
        ));
        ctx.exact_object_reference_tags.insert(self.tag.clone());
        Ok(Some(ProgramAction::new(action)))
    }

    fn accept_action(&mut self, outputs: CompletedEffectOutputs) -> Result<(), ExecutionError> {
        self.outputs.push(outputs);
        Ok(())
    }

    fn finish(self: Box<Self>) -> Result<ProgramCompletion, ExecutionError> {
        Ok(ProgramCompletion::new(
            CompletedEffectOutputs::from_children(
                self.outputs,
                EffectOutcome::aggregate_summing_counts,
            ),
        ))
    }

    fn finish_stopped(
        mut self: Box<Self>,
        _: &mut GameState,
        ctx: &mut ExecutionContext,
    ) -> Result<ProgramCompletion, ExecutionError> {
        if let Some(scope) = self.scope.take() {
            scope.leave(ctx);
        }
        self.finish()
    }
}
