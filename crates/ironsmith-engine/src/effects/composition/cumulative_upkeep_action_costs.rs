//! Bounded action costs for the cumulative-upkeep owner. Choices belong to
//! installments (CR 702.24a); the resulting actions do not prove payment by
//! their output count (CR 118.11).

use crate::decisions::context::{SelectObjectsContext, SelectableObject};
use crate::effect::{Effect, EffectOutcome, OutcomeStatus};
use crate::effects::{CompletedEffectOutputs, ExecutionContext, ExecutionError, execute_effect_with_outputs};
use crate::filter::ObjectFilterExt;
use crate::game_state::GameState;
use crate::ids::ObjectId;
use crate::target::{ChooseSpec, PlayerFilter};
use crate::zone::Zone;

pub(super) enum ActionCost<'a> {
    Mana(&'a Effect),
    OpponentLife(&'a crate::effects::GainLifeEffect),
    Counters(&'a crate::effects::PutCountersEffect, &'a crate::target::ObjectFilter),
    Control(&'a crate::effects::ApplyContinuousEffect, &'a crate::target::ObjectFilter),
    Draw(&'a Effect, &'a crate::effects::DrawCardsEffect),
    MoveGroup(&'a crate::effects::ChooseObjectsEffect, &'a crate::effects::MoveToZoneEffect),
}

fn payload(mut effect: &Effect) -> &Effect {
    while let Some(child) = effect.transparent_child_effect() { effect = child; }
    effect
}

impl<'a> ActionCost<'a> {
    pub(super) fn read(effects: &'a [Effect]) -> Option<Self> {
        match effects {
            [effect] => {
                if let Some(gain) = effect.downcast_ref::<crate::effects::GainLifeEffect>()
                    && gain.player == ChooseSpec::Player(PlayerFilter::Opponent)
                {
                    return Some(Self::OpponentLife(gain));
                }
                if let Some(put) = effect.downcast_ref::<crate::effects::PutCountersEffect>()
                    && let ChooseSpec::Object(filter) = &put.target
                    && filter.controller == Some(PlayerFilter::Opponent)
                    && !put.distributed && put.target_count.is_none()
                {
                    return Some(Self::Counters(put, filter));
                }
                if let Some(change) = effect.downcast_ref::<crate::effects::ApplyContinuousEffect>()
                    && matches!(change.runtime_modifications.as_slice(),
                        [crate::effects::RuntimeModification::ChangeControllerToEffectController])
                    && let Some(spec) = &change.target_spec
                    && !spec.is_target() && spec.count().min == 1 && spec.count().max == Some(1)
                    && let ChooseSpec::Object(filter) = spec.base()
                    && filter.controller == Some(PlayerFilter::NotYou)
                {
                    return Some(Self::Control(change, filter));
                }
                if payload(effect).downcast_ref::<crate::effects::AddManaEffect>()
                    .is_some_and(|add| add.player == PlayerFilter::You)
                { return Some(Self::Mana(effect)); }
                let draw = payload(effect).downcast_ref::<crate::effects::DrawCardsEffect>()?;
                (draw.player == PlayerFilter::You).then_some(Self::Draw(effect, draw))
            }
            [choice, movement] => {
                let choice = choice.downcast_ref::<crate::effects::ChooseObjectsEffect>()?;
                let movement = movement.downcast_ref::<crate::effects::MoveToZoneEffect>()?;
                let expected_choice = crate::effects::ChooseObjectsEffect::new(
                    crate::target::ObjectFilter::default().in_zone(Zone::Graveyard).single_graveyard(),
                    choice.count, PlayerFilter::You, choice.tag.clone(),
                );
                let mut expected_movement = crate::effects::MoveToZoneEffect::new(
                    ChooseSpec::Tagged(choice.tag.clone()), Zone::Library, false,
                );
                expected_movement.library_order = movement.library_order.clone();
                // Public-zone choices with fixed installment cardinality. Other
                // cost programs retain their existing owner, not an inferred
                // approximation of this bounded protocol.
                (choice == &expected_choice && movement == &expected_movement
                    && matches!(movement.library_order, None | Some(crate::effects::LibraryPlacementOrder::Owners))
                    && !choice.count.dynamic_x && !choice.count.up_to_x
                    && choice.count.min > 0 && choice.count.max == Some(choice.count.min)
                )
                    .then_some(Self::MoveGroup(choice, movement))
            }
            _ => None,
        }
    }

    fn groups(
        choice: &crate::effects::ChooseObjectsEffect,
        game: &GameState,
        ctx: &ExecutionContext,
        reserved: &[ObjectId],
    ) -> Vec<Vec<ObjectId>> {
        let filter_ctx = ctx.filter_context(game);
        game.players.iter().map(|player| {
            player.graveyard.iter().copied().filter(|id| {
                !reserved.contains(id) && game.object(*id).is_some_and(|object| {
                    choice.filter.matches(object, &filter_ctx, game)
                })
            }).collect::<Vec<_>>()
        }).filter(|ids| ids.len() >= choice.count.min).collect()
    }

    fn eligible_objects(&self, game: &GameState, ctx: &ExecutionContext) -> Vec<ObjectId> {
        let filter = match self {
            Self::Control(_, filter) | Self::Counters(_, filter) => filter,
            _ => return Vec::new(),
        };
        let frame = ctx.filter_context(game);
        game.battlefield.iter().copied().filter(|id| {
            game.object(*id).is_some_and(|object| filter.matches(object, &frame, game))
                && match self {
                    Self::Counters(put, _) => game.can_have_counter_type_placed(*id, put.counter_type.clone()),
                    _ => true,
                }
        }).collect()
    }

    pub(super) fn can_pay(
        &self, game: &GameState, ctx: &ExecutionContext, repetitions: usize,
    ) -> Result<bool, ExecutionError> {
        if repetitions == 0 { return Ok(true); }
        match self {
            Self::OpponentLife(_) => Ok(game.opponents_in_source_range(ctx.controller, Some(ctx.source))
                .any(|player| game.can_gain_life(player.id))),
            Self::Counters(_, _) => Ok(!self.eligible_objects(game, ctx).is_empty()),
            Self::Control(_, _) => Ok(self.eligible_objects(game, ctx).len() >= repetitions),
            Self::Mana(_) => Ok(true),
            Self::Draw(_, draw) => {
                let count = crate::effects::helpers::resolve_value(game, &draw.count, ctx)?.max(0) as usize;
                let total = count.saturating_mul(repetitions);
                // CR 121.2b/121.3: a prohibition is different from a draw
                // replacement. An empty library is not a prohibition.
                Ok(total == 0 || (game.can_draw(ctx.controller)
                    && (game.can_draw_extra_cards(ctx.controller)
                        || (total == 1 && game.turn_store.turn_history.cards_drawn_by_player(ctx.controller) == 0))))
            }
            Self::MoveGroup(choice, _) => Ok(Self::groups(choice, game, ctx, &[])
                .iter().map(|group| group.len() / choice.count.min).sum::<usize>() >= repetitions),
        }
    }

    pub(super) fn pay(
        &self, game: &mut GameState, ctx: &mut ExecutionContext, repetitions: usize,
    ) -> Result<CompletedEffectOutputs, ExecutionError> {
        match self {
            Self::OpponentLife(_) | Self::Counters(_, _) | Self::Control(_, _) => {
                // CR 702.24a: choose a recipient for each installment. A
                // permanent taken under our control cannot pay again, but a
                // creature or opponent may receive several payments.
                let mut installments = Vec::new();
                let mut available = self.eligible_objects(game, ctx);
                let chooser = ctx.controller;
                for _ in 0..repetitions {
                    if let Self::OpponentLife(gain) = self {
                        let options = game.opponents_in_source_range(chooser, Some(ctx.source))
                            .filter(|player| game.can_gain_life(player.id))
                            .map(|player| (player.id, player.name.to_string())).collect::<Vec<_>>();
                        let selected = if options.len() == 1 {
                            Some(options[0].0)
                        } else {
                            super::super::scoped_choice::select_typed_option(
                                game, ctx, chooser, "Choose an opponent to gain life", &options,
                                super::super::scoped_choice::SingleChoicePolicy::Strict,
                            )?
                        };
                        let Some(player) = selected else {
                            return Ok(CompletedEffectOutputs::aggregate_only(EffectOutcome::count(0)));
                        };
                        let mut action = (**gain).clone();
                        action.player = ChooseSpec::SpecificPlayer(player);
                        installments.push(Effect::new(action));
                        continue;
                    }
                    let candidates = available.iter().map(|id| SelectableObject::new(
                        *id, game.object(*id).unwrap().name.to_string(),
                    )).collect();
                    let menu = SelectObjectsContext::new(
                        chooser, Some(ctx.source), "Choose a permanent for cumulative upkeep",
                        candidates, 1, Some(1),
                    );
                    let selection = ctx.decision_maker.decide_objects(game, &menu);
                    if ctx.decision_maker.awaiting_choice() {
                        return Ok(CompletedEffectOutputs::aggregate_only(EffectOutcome::count(0)));
                    }
                    if selection.len() != 1 || !available.contains(&selection[0]) {
                        return Err(ExecutionError::Impossible("invalid upkeep recipient".into()));
                    }
                    let id = selection[0];
                    if let Self::Control(change, _) = self {
                        available.retain(|candidate| *candidate != id);
                        let mut action = (**change).clone();
                        action.target_spec = Some(ChooseSpec::SpecificObject(id));
                        installments.push(Effect::new(action));
                    } else if let Self::Counters(put, _) = self {
                        let mut action = (**put).clone();
                        action.target = ChooseSpec::SpecificObject(id);
                        installments.push(Effect::new(action));
                    }
                }
                let mut outcomes = Vec::new();
                for installment in installments {
                    let mut outcome = execute_effect_with_outputs(game, &installment, ctx)?;
                    if ctx.decision_maker.awaiting_choice() {
                        return Ok(CompletedEffectOutputs::aggregate_only(EffectOutcome::count(0)));
                    }
                    crate::effects::capture_triggers_before_added_program(game, ctx, None, outcome.outcome.events.iter_mut())?;
                    outcomes.push(outcome);
                }
                Ok(CompletedEffectOutputs::from_children(outcomes, EffectOutcome::aggregate_summing_counts))
            }
            Self::Mana(effect) | Self::Draw(effect, _) => {
                let mut outcomes = Vec::new();
                for _ in 0..repetitions {
                    let mut outcome = execute_effect_with_outputs(game, effect, ctx)?;
                    if ctx.decision_maker.awaiting_choice() { return Ok(CompletedEffectOutputs::aggregate_only(EffectOutcome::count(0))); }
                    crate::effects::capture_triggers_before_added_program(game, ctx, None, outcome.outcome.events.iter_mut())?;
                    // A payment action has been attempted. Replacement/prevention
                    // receipts remain intact, while the enclosing payment succeeds.
                    outcome.outcome.status = OutcomeStatus::Succeeded;
                    outcomes.push(outcome);
                }
                Ok(CompletedEffectOutputs::from_children(outcomes, EffectOutcome::aggregate_summing_counts))
            }
            Self::MoveGroup(choice, movement) => {
                let mut installments = Vec::new();
                let mut reserved = Vec::new();
                for age in 0..repetitions {
                    let groups = Self::groups(choice, game, ctx, &reserved);
                    let candidates = groups.iter().flatten().map(|id| {
                        let object = game.object(*id).expect("current graveyard candidate");
                        SelectableObject::new(*id, object.name.to_string())
                    }).collect();
                    let decision = SelectObjectsContext::new(
                        ctx.controller, Some(ctx.source),
                        format!("Choose {} cards from one graveyard for age counter {} of {}", choice.count.min, age + 1, repetitions),
                        candidates, choice.count.min, Some(choice.count.min),
                    ).require_explicit_choice().with_relation_filter(choice.filter.clone());
                    let selected = ctx.decision_maker.decide_objects(game, &decision);
                    if ctx.decision_maker.awaiting_choice() { return Ok(CompletedEffectOutputs::aggregate_only(EffectOutcome::count(0))); }
                    let unique = selected.iter().copied().collect::<std::collections::HashSet<_>>();
                    if selected.len() != choice.count.min || unique.len() != selected.len()
                        || !groups.iter().any(|group| selected.iter().all(|id| group.contains(id)))
                    {
                        return Err(ExecutionError::IncompleteEvidence(
                            "cumulative upkeep requires a complete, disjoint single-graveyard choice for every age counter".into(),
                        ));
                    }
                    reserved.extend(selected.iter().copied());
                    installments.push(selected);
                }
                if repetitions == 0 { return Ok(CompletedEffectOutputs::aggregate_only(EffectOutcome::count(0))); }
                // Every separately constrained installment is selected before
                // the original movement. The native multi-object action owns
                // simultaneous proposals, owner ordering, replacements and
                // trigger capture before any added program.
                let snapshots = installments.into_iter().flatten().map(|id| {
                    game.object(id).map(|object| game.cached_object_snapshot_with_calculated_characteristics(object))
                        .ok_or_else(|| ExecutionError::IncompleteEvidence("selected upkeep object disappeared before payment".into()))
                }).collect::<Result<Vec<_>, _>>()?;
                ctx.set_tagged_objects(choice.tag.clone(), snapshots);
                let mut movement = (**movement).clone();
                movement.library_order = Some(crate::effects::LibraryPlacementOrder::Owners);
                let mut outcome = execute_effect_with_outputs(game, &Effect::new(movement), ctx)?;
                if ctx.decision_maker.awaiting_choice() { return Ok(CompletedEffectOutputs::aggregate_only(EffectOutcome::count(0))); }
                crate::effects::capture_triggers_before_added_program(game, ctx, None, outcome.outcome.events.iter_mut())?;
                outcome.outcome.status = OutcomeStatus::Succeeded;
                Ok(outcome)
            }
        }
    }
}
