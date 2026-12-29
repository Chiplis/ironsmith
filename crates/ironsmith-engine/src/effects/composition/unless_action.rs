//! "Unless [player does action]" effect implementation.

use super::prepared_branch::SelectedProgramTransaction;
use super::prepared_unless::UnlessBranch;
use crate::decision::FallbackStrategy;
use crate::decisions::{make_decision_with_fallback, specs::MaySpec};
use crate::effect::{Effect, EffectOutcome};
use crate::effects::helpers::resolve_player_filter;
use crate::effects::{CostExecutableEffect, CostValidationError, EffectExecutor};
use crate::effects::{ExecutionContext, ExecutionError, ResolvedTarget};
use crate::filter::ObjectFilterExt;
use crate::game_state::GameState;
use crate::ids::{ObjectId, PlayerId};
use crate::target::PlayerFilter;

pub(super) struct SelectedUnlessBranch {
    pub(super) selected: Option<Vec<ObjectId>>,
    pub(super) effects: Vec<Effect>,
    pub(super) identity: Vec<usize>,
    pub(super) scope: crate::effects::ProgramActionScope,
    /// Any-player clauses own this target override for the complete body.
    pub(super) targets: Option<Vec<ResolvedTarget>>,
}
impl SelectedUnlessBranch {
    fn into_cursor(self) -> Box<dyn crate::effects::ActionProgramCursor> {
        super::branch_program::selected_clause_cursor(self.effects, self.identity, self.scope, self.selected)
    }
}

fn players_in_turn_order(game: &GameState) -> Vec<PlayerId> {
    game.team_apnap_player_order()
}

/// Effect that executes main effects unless a player performs an alternative action.
///
/// "Sacrifice this creature unless you sacrifice another creature" — the player
/// can choose to perform the alternative action to prevent the main effects.
///
/// # Fields
///
/// * `effects` - The effects to execute if the player does NOT perform the alternative
/// * `alternative` - The alternative action the player can choose to perform
/// * `player` - Which player chooses whether to perform the alternative
///
/// # Result
///
/// - If the player chooses a feasible alternative cost: its replacement-modified outcome
/// - If the player declines or cannot pay: the outcome of the main effects
/// - Pending input and errors leave the owning operation uncommitted
#[derive(Debug, Clone, PartialEq)]
pub struct UnlessActionEffect {
    /// The effects to execute if the player does not perform the alternative.
    pub effects: Vec<Effect>,
    /// The alternative action to prevent the main effects.
    pub alternative: Vec<Effect>,
    /// Which player chooses.
    pub player: PlayerFilter,
}

impl UnlessActionEffect {
    /// Create a new "unless action" effect.
    pub fn new(effects: Vec<Effect>, alternative: Vec<Effect>, player: PlayerFilter) -> Self {
        Self {
            effects,
            alternative,
            player,
        }
    }
}

impl UnlessActionEffect {
    /// CR 118.12: the alternative in "[effect] unless [player] [does X]"
    /// works like a cost. A player who can't do all of it can't choose to do
    /// it (Avatar of Discord: discarding one card of two doesn't keep it).
    /// Only alternatives whose feasibility can be checked are gated; an
    /// unknown shape stays offerable.
    pub(super) fn alternative_is_infeasible(
        &self,
        game: &GameState,
        ctx: &ExecutionContext,
        deciding_player: PlayerId,
    ) -> bool {
        let definitely_unpayable = |result: Result<(), CostValidationError>| -> bool {
            matches!(result, Err(err) if !matches!(err, CostValidationError::Other(_)))
        };
        // Choice effects establish bindings used by later costs. A fresh
        // cost-only context cannot resolve those tags before the choice runs.
        // Keep a read-only set of possible bindings for affordability checks;
        // the actual choice and payment still happen during execution.
        let mut planned_filter = ctx.filter_context(game);
        let mut planned_choice_limits = std::collections::HashMap::new();
        for effect in &self.alternative {
            if let Some(choice) = effect.downcast_ref::<crate::effects::ChooseObjectsEffect>() {
                // A fixed count can still depend on a participant binding.
                // Reuse this resolution for "that player" and event amounts.
                let feasibility = if choice.count_value.is_some()
                    || choice.chooser.mentions_iterated_player()
                {
                    let snapshot = crate::effects::ExecutionContextCheckpoint::capture(ctx);
                    let mut dm = crate::decision::SelectFirstDecisionMaker;
                    let mut query = snapshot.into_context(&mut dm);
                    CostExecutableEffect::can_execute_as_cost_with_context(
                        choice, game, &mut query, crate::costs::PaymentReason::Effect,
                    )
                } else {
                    CostExecutableEffect::can_execute_as_cost(choice, game, ctx.source, deciding_player)
                };
                if definitely_unpayable(feasibility) {
                    return true;
                }
                if let Ok(zones) = super::choose_objects::search_zones(choice) {
                    let snapshots = zones.into_iter()
                        .flat_map(|zone| game.objects_in_zone(zone))
                        .filter_map(|id| game.object(id))
                        .filter(|object| !game.is_phased_out(object.id)
                            && choice.filter.matches(object, &planned_filter, game))
                        .map(|object| crate::snapshot::ObjectSnapshot::from_object_with_calculated_characteristics(object, game))
                        .collect::<Vec<_>>();
                    let limit = if !choice.count.dynamic_x && choice.count_value.is_none() {
                        choice
                            .count
                            .max
                            .unwrap_or(snapshots.len())
                            .min(snapshots.len())
                    } else {
                        snapshots.len()
                    };
                    planned_choice_limits.insert(choice.tag.clone(), limit);
                    planned_filter
                        .tagged_objects
                        .insert(choice.tag.clone(), snapshots);
                }
                continue;
            }
            if let Some(sacrifice) = effect.downcast_ref::<crate::effects::SacrificeEffect>()
                && sacrifice
                    .filter
                    .tagged_constraints
                    .iter()
                    .any(|constraint| planned_choice_limits.contains_key(&constraint.tag))
            {
                // Only a fixed amount has an exact bound before choices.
                // Dynamic dependencies remain unknown rather than falsely
                // declaring an otherwise payable alternative impossible.
                if let crate::effect::Value::Fixed(amount) = sacrifice.count
                    && let Ok(player) = resolve_player_filter(game, &sacrifice.player, ctx)
                {
                    let required = amount.max(0) as usize;
                    if sacrifice.filter.tagged_constraints.iter().any(|constraint| {
                        matches!(constraint.relation,
                            crate::target::TaggedOpbjectRelation::IsTaggedObject
                            | crate::target::TaggedOpbjectRelation::SameObjectId
                            | crate::target::TaggedOpbjectRelation::IsTaggedObjectSacrificedAsSourceEntered)
                            && planned_choice_limits.get(&constraint.tag)
                                .is_some_and(|limit| *limit < required)
                    }) { return true; }
                    let available = game
                        .battlefield
                        .iter()
                        .filter_map(|id| game.object(*id))
                        .filter(|object| {
                            game.controller_of(object) == player
                                && game.can_be_sacrificed(object.id)
                                && sacrifice.filter.matches(object, &planned_filter, game)
                        })
                        .count();
                    if available < required {
                        return true;
                    }
                }
                // Payment mutates the candidate set. Do not project these
                // speculative bindings through another state-changing cost.
                planned_choice_limits.clear();
                planned_filter = ctx.filter_context(game);
                continue;
            }
            if let Some(discard) = effect.downcast_ref::<crate::effects::DiscardEffect>() {
                let Ok(discarder) = resolve_player_filter(game, &discard.player, ctx) else {
                    continue;
                };
                let mut concrete = discard.clone();
                concrete.player = PlayerFilter::Specific(discarder);
                // Both callers run this as a payment by the deciding player.
                // Keep that context: the filter may name the announced target
                // ("unless that player discards a land card").
                if definitely_unpayable(concrete.check_cost_with_context(
                    game,
                    ctx,
                    crate::costs::PaymentReason::Effect,
                    true,
                )) {
                    return true;
                }
                planned_choice_limits.clear();
                planned_filter = ctx.filter_context(game);
                continue;
            }
            if !planned_choice_limits.is_empty() {
                // An intervening action can change identities or eligibility.
                // Existing unknown-shape policy keeps this alternative offerable.
                return false;
            }
            if let Some(cost_effect) = effect.0.as_cost_executable() {
                // Keep announced targets and reference bindings in composed payments.
                let snapshot = crate::effects::ExecutionContextCheckpoint::capture(ctx);
                let mut dm = crate::decision::SelectFirstDecisionMaker;
                let mut query = snapshot.into_context(&mut dm);
                let result = CostExecutableEffect::can_execute_as_cost_with_context(
                    cost_effect, game, &mut query, crate::costs::PaymentReason::Effect,
                );
                if definitely_unpayable(result) { return true; }
            }
        }
        false
    }
}

#[derive(Debug)]
struct DeferredUnlessAction(Box<dyn crate::effects::ActionProgramCursor>);

impl crate::effects::SimultaneousEffectProposal for DeferredUnlessAction {
    fn commit_original_with_outputs(
        self: Box<Self>,
        game: &mut GameState,
        ctx: &mut ExecutionContext,
    ) -> Result<
        crate::effects::SimultaneousEffectCommit<crate::effects::CompletedEffectOutputs>,
        ExecutionError,
    > {
        SelectedProgramTransaction::Compound
            .execute(self.0, game, ctx)
            .map(crate::effects::SimultaneousEffectCommit::finished)
    }

    fn commit(
        self: Box<Self>,
        game: &mut GameState,
        ctx: &mut ExecutionContext,
    ) -> Result<EffectOutcome, ExecutionError> {
        self.commit_original_with_outputs(game, ctx)
            .map(|receipt| receipt.outcome.into_outcome())
    }
}

crate::effect_defaults!(UnlessActionEffect => UnlessActionEffect;
    ManaProductionCapability
);

impl crate::effects::EffectStructure for UnlessActionEffect {
    fn visit_child_effects(&self, visitor: &mut dyn FnMut(&Effect)) {
        for effect in &self.effects {
            visitor(effect);
        }
        for effect in &self.alternative {
            visitor(effect);
        }
    }
}

impl crate::effects::TargetingCapability for UnlessActionEffect {
    fn get_target_spec(&self) -> Option<&crate::target::ChooseSpec> {
        super::target_metadata::first_target_spec(&[&self.effects])
    }

    fn decision_related_object_specs(&self) -> Vec<crate::target::ChooseSpec> {
        super::target_metadata::related_object_specs(&[&self.effects])
    }

    fn target_description(&self) -> &'static str {
        super::target_metadata::first_target_description(&[&self.effects], "target")
    }

    fn get_target_count(&self) -> Option<crate::effect::ChoiceCount> {
        super::target_metadata::first_target_count(&[&self.effects])
    }
}

impl crate::effects::CostCapability for UnlessActionEffect {
    fn as_cost_executable(&self) -> Option<&dyn CostExecutableEffect> {
        Some(self)
    }
}

impl crate::effects::PreparedActionCapability for UnlessActionEffect {
    fn supports_prepared_action_program(&self) -> bool {
        self.player != PlayerFilter::Any
            && self
                .effects
                .iter()
                .all(super::action_program::action_program_child_is_prepared)
            && self.alternative.iter().all(|effect| {
                effect.0.as_cost_executable().is_some_and(|cost| {
                    effect.0.is_read_only_simultaneous_player_action()
                        || cost.supports_prepared_payment()
                })
            })
    }

    fn select_prepared_action_program(
        &self,
        game: &mut GameState,
        ctx: &mut ExecutionContext,
    ) -> Result<Option<Box<dyn crate::effects::ActionProgramCursor>>, ExecutionError> {
        if self.player == PlayerFilter::Any {
            return Err(ExecutionError::Impossible(
                "any-player unless requires a retained whole-branch target frame".into(),
            ));
        }
        self.select_branch_plan(game, ctx)
            .map(|plan| plan.map(SelectedUnlessBranch::into_cursor))
    }

    fn supports_simultaneous_player_action(&self) -> bool {
        self.player == PlayerFilter::IteratedPlayer
    }

    fn prepare_simultaneous_player_action(
        &self,
        game: &GameState,
        ctx: &mut ExecutionContext,
    ) -> Result<Box<dyn crate::effects::SimultaneousEffectProposal>, ExecutionError> {
        if self.player != PlayerFilter::IteratedPlayer {
            return Err(ExecutionError::Impossible(
                "simultaneous unless-action requires an iterated-player chooser".to_string(),
            ));
        }
        let deciding_player = resolve_player_filter(game, &self.player, ctx)?;
        let combined = super::combined_object_choices::combine(self, game, ctx)?;
        let (wants_alternative, selected) = if let Some(combined) = combined {
            match combined.select(self, game, ctx)? {
                Some(plan) => (plan.scope.payment.is_some(), plan.selected),
                None => (false, None),
            }
        } else {
            (self.choose_alternative(game, ctx, deciding_player), None)
        };
        let payment_scope = wants_alternative.then(|| {
            crate::costs::PaymentScope::new(
                ctx,
                deciding_player,
                crate::costs::PaymentReason::Effect,
            )
        });
        let iterated_player = ctx.iteration.iterated_player;
        let effects = if wants_alternative {
            &self.alternative
        } else {
            &self.effects
        };
        let prepare = |ctx: &mut ExecutionContext| {
            super::prepared_branch::prepare_branch_for_purpose(
                effects,
                game,
                ctx,
                iterated_player,
                false,
                false,
                if wants_alternative {
                    crate::effects::EffectExecutionPurpose::Payment
                } else {
                    crate::effects::EffectExecutionPurpose::Action
                },
            )
        };
        let previous_selection = std::mem::replace(&mut ctx.preselected_objects, selected.clone());
        let prepared = if let Some(payment) = &payment_scope {
            payment.run(ctx, prepare)
        } else {
            prepare(ctx)
        };
        ctx.preselected_objects = previous_selection;
        if let Some(inner) = prepared? {
            return Ok(UnlessBranch::Action.prepared(inner));
        }
        let scope = crate::effects::ProgramActionScope {
            iterated_player: Some(ctx.iteration.iterated_player),
            payment: payment_scope,
            ..Default::default()
        };
        let cursor = super::branch_program::selected_clause_cursor(
            effects.clone(),
            vec![usize::from(wants_alternative)],
            scope,
            selected,
        );
        Ok(Box::new(DeferredUnlessAction(cursor)))
    }
}

impl crate::effects::EffectForecast for UnlessActionEffect {
    fn forecast_children(&self) -> crate::effects::ForecastChildren {
        crate::effects::ForecastChildren::Chosen
    }
}

impl EffectExecutor for UnlessActionEffect {
    #[crate::effects::project_effect_outcome]
    fn execute_with_outputs(
        &self,
        game: &mut GameState,
        ctx: &mut ExecutionContext,
    ) -> Result<crate::effects::CompletedEffectOutputs, ExecutionError> {
        execute_unless_action_with_outputs(
            self,
            game,
            ctx,
            crate::effects::EffectExecutionPurpose::Action,
        )
    }
}

impl UnlessActionEffect {
    // The compiler's revealed-top split stores the group and the subset
    // separately. The main branch puts the subset into hand. Restrict the
    // preview to that public operation, never to arbitrary tagged cards.
    fn revealed_piles(&self, ctx: &ExecutionContext) -> Option<[Vec<ObjectId>; 2]> {
        let pool = ctx.get_tagged_all("divvy_source")?;
        let mut first = self.effects.first()?;
        while let Some(child) = first.0.transparent_child_effect() {
            first = child;
        }
        let movement = first.downcast_ref::<crate::effects::MoveToZoneEffect>()?;
        if movement.zone != crate::zone::Zone::Hand
            || !matches!(movement.target.base(), crate::target::ChooseSpec::Tagged(tag) if tag.as_str() == "divvy_pile")
        {
            return None;
        }
        let chosen = ctx.get_tagged_all("divvy_pile");
        let mut piles = [Vec::new(), Vec::new()];
        for card in pool {
            let selected = chosen.is_some_and(|cards| {
                cards.iter().any(|c| c.stable_id == card.stable_id)
            });
            piles[usize::from(!selected)].push(card.object_id);
        }
        Some(piles)
    }

    pub(super) fn choose_alternative(
        &self,
        game: &GameState,
        ctx: &mut ExecutionContext,
        deciding_player: PlayerId,
    ) -> bool {
        let payment = crate::costs::PaymentScope::new(
            ctx,
            deciding_player,
            crate::costs::PaymentReason::Effect,
        );
        let infeasible = payment.run_value(ctx, |ctx| {
            self.alternative_is_infeasible(game, ctx, deciding_player)
        });
        if infeasible {
            return false;
        }
        let mut spec = MaySpec::new(ctx.source, "Perform alternative action to prevent effect?");
        spec.revealed_piles = self.revealed_piles(ctx);
        make_decision_with_fallback(
            game,
            &mut ctx.decision_maker,
            deciding_player,
            Some(ctx.source),
            spec,
            FallbackStrategy::Accept,
        )
    }

    fn select_branch_plan(
        &self,
        game: &GameState,
        ctx: &mut ExecutionContext,
    ) -> Result<Option<SelectedUnlessBranch>, ExecutionError> {
        // "Unless an opponent has you draw" gives every opponent an
        // offer in turn order. The spell controller still draws the card.
        let opponent_offers_draw = self.player == PlayerFilter::Opponent
            && matches!(self.alternative.as_slice(), [only]
                if only.downcast_ref::<crate::effects::DrawCardsEffect>()
                    .is_some_and(|draw| draw.player == PlayerFilter::You));
        if self.player != PlayerFilter::Any && !opponent_offers_draw {
            let player = resolve_player_filter(game, &self.player, ctx)?;
            let bound = ctx.iteration.iterated_player.or(Some(player));
            let combined = ctx.with_temp_iterated_player(bound, |ctx| {
                super::combined_object_choices::combine(self, game, ctx)
            })?;
            if let Some(combined) = combined {
                return ctx.with_temp_iterated_player(bound, |ctx| combined.select(self, game, ctx));
            }
        }
        let deciding_players = if opponent_offers_draw {
            crate::effects::ForPlayersEffect::new(PlayerFilter::Opponent, Vec::new())
                .selected_players(game, ctx)?
        } else if matches!(self.player, PlayerFilter::Any) {
            players_in_turn_order(game)
        } else {
            vec![resolve_player_filter(game, &self.player, ctx)?]
        };
        let bound_player = match deciding_players.as_slice() {
            [player] if ctx.iteration.iterated_player.is_none() => Some(*player),
            _ => ctx.iteration.iterated_player,
        };
        ctx.with_temp_iterated_player(bound_player, |ctx| {
            for (index, deciding_player) in deciding_players.into_iter().enumerate() {
                let wants_alternative = self.choose_alternative(game, ctx, deciding_player);
                if ctx.decision_maker.awaiting_choice() {
                    return Ok(None);
                }
                if !wants_alternative {
                    continue;
                }
                // Accepted alternatives remain payment after replacements.
                return Ok(Some(SelectedUnlessBranch {
                    selected: None,
                    effects: self.alternative.clone(),
                    identity: vec![1, index],
                    scope: crate::effects::ProgramActionScope {
                        iterated_player: Some(bound_player),
                        payment: Some(crate::costs::PaymentScope::new(
                            ctx,
                            if opponent_offers_draw { ctx.controller } else { deciding_player },
                            crate::costs::PaymentReason::Effect,
                        )),
                        ..Default::default()
                    },
                    targets: matches!(self.player, PlayerFilter::Any)
                        .then(|| vec![ResolvedTarget::Player(deciding_player)]),
                }));
            }
            Ok(Some(SelectedUnlessBranch {
                selected: None,
                effects: self.effects.clone(),
                identity: vec![0],
                scope: crate::effects::ProgramActionScope {
                    iterated_player: Some(bound_player),
                    ..Default::default()
                },
                targets: None,
            }))
        })
    }
}

fn execute_unless_action_with_outputs(
    effect: &UnlessActionEffect,
    game: &mut GameState,
    ctx: &mut ExecutionContext,
    purpose: crate::effects::EffectExecutionPurpose,
) -> Result<crate::effects::CompletedEffectOutputs, ExecutionError> {
    super::execute_transaction(
        game,
        ctx,
        || crate::effects::CompletedEffectOutputs::aggregate_only(EffectOutcome::count(0)),
        |game, ctx| {
            let Some(mut plan) = effect.select_branch_plan(game, ctx)? else {
                return Ok(crate::effects::CompletedEffectOutputs::aggregate_only(
                    EffectOutcome::count(0),
                ));
            };
            // Clear assignments once for the whole any-player clause, exactly
            // as the existing target owner does; retain body-produced bindings.
            let targets = plan.targets.take();
            let run = |ctx: &mut ExecutionContext| {
                super::action_program::execute_action_program_with_outputs(
                    plan.into_cursor(), game, ctx, purpose,
                )
            };
            match targets {
                Some(targets) => ctx.with_temp_targets(targets, run),
                None => run(ctx),
            }
        },
    )
}

impl CostExecutableEffect for UnlessActionEffect {
    fn execute_payment_with_outputs(
        &self,
        game: &mut GameState,
        ctx: &mut ExecutionContext,
    ) -> Result<crate::effects::CompletedEffectOutputs, ExecutionError> {
        execute_unless_action_with_outputs(
            self,
            game,
            ctx,
            crate::effects::EffectExecutionPurpose::Payment,
        )
    }

    fn payment_bindings_are_owned_by_children(&self) -> bool {
        true
    }

    fn canonical_cost_effect(&self) -> Option<crate::effect::Effect> {
        let effects = crate::effects::canonical_cost_children(&self.effects);
        let alternative = crate::effects::canonical_cost_children(&self.alternative);
        if effects.is_none() && alternative.is_none() {
            return None;
        }
        let mut replacement = self.clone();
        if let Some(effects) = effects {
            replacement.effects = effects;
        }
        if let Some(alternative) = alternative {
            replacement.alternative = alternative;
        }
        Some(crate::effect::Effect::new(replacement))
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
            crate::costs::PaymentReason::Other,
        )
    }

    fn can_execute_as_cost_with_reason(
        &self,
        game: &GameState,
        source: ObjectId,
        controller: PlayerId,
        reason: crate::costs::PaymentReason,
    ) -> Result<(), CostValidationError> {
        let mut decision_maker = crate::decision::SelectFirstDecisionMaker;
        let mut ctx = ExecutionContext::new(source, controller, &mut decision_maker);
        CostExecutableEffect::can_execute_as_cost_with_context(self, game, &mut ctx, reason)
    }

    fn can_execute_as_cost_with_context(
        &self,
        game: &GameState,
        ctx: &mut ExecutionContext,
        reason: crate::costs::PaymentReason,
    ) -> Result<(), CostValidationError> {
        let main = crate::costs::check_effect_cost_program(&self.effects, game, ctx, reason);
        let alternative =
            crate::costs::check_effect_cost_program(&self.alternative, game, ctx, reason);
        if main.is_ok() || alternative.is_ok() {
            Ok(())
        } else {
            Err(CostValidationError::Other(format!(
                "neither unless-action branch can be paid as a cost: main={main:?}; alternative={alternative:?}"
            )))
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::effects::PreparedActionCapability as _;
    use crate::effects::TargetingCapability as _;
    use super::*;
    use crate::card::CardBuilder;
    use crate::decision::DecisionMaker;
    use crate::effects::{ChooseObjectsEffect, DestroyEffect, ForEachObject, SacrificeEffect};
    use crate::filter::{ObjectFilter, TaggedOpbjectRelation};
    use crate::ids::{CardId, ObjectId, PlayerId};
    use crate::tag::TagKey;
    use crate::target::ChooseSpec;
    use crate::types::CardType;
    use crate::zone::Zone;
    use std::collections::HashMap;

    fn setup_game() -> GameState {
        crate::tests::test_helpers::setup_two_player_game()
    }

    fn create_creature(game: &mut GameState, name: &str, owner: PlayerId) -> crate::ids::ObjectId {
        let card = CardBuilder::new(CardId::from_raw(game.new_object_id().0 as u32), name)
            .card_types(vec![CardType::Creature])
            .build();
        game.create_object_from_card(&card, owner, Zone::Battlefield)
    }

    fn create_land(game: &mut GameState, name: &str, owner: PlayerId) -> ObjectId {
        let card = CardBuilder::new(CardId::from_raw(game.new_object_id().0 as u32), name)
            .card_types(vec![CardType::Land])
            .build();
        game.create_object_from_card(&card, owner, Zone::Battlefield)
    }

    #[derive(Default)]
    struct AcceptBooleanDecisionMaker;

    impl DecisionMaker for AcceptBooleanDecisionMaker {
        fn decide_boolean(
            &mut self,
            _game: &GameState,
            _ctx: &crate::decisions::context::BooleanContext,
        ) -> bool {
            true
        }
    }

    struct ByPlayerBooleanDecisionMaker {
        responses: HashMap<PlayerId, bool>,
    }

    impl ByPlayerBooleanDecisionMaker {
        fn new(responses: impl IntoIterator<Item = (PlayerId, bool)>) -> Self {
            Self {
                responses: responses.into_iter().collect(),
            }
        }
    }

    impl DecisionMaker for ByPlayerBooleanDecisionMaker {
        fn decide_boolean(
            &mut self,
            _game: &GameState,
            ctx: &crate::decisions::context::BooleanContext,
        ) -> bool {
            self.responses.get(&ctx.player).copied().unwrap_or(false)
        }
    }

    fn sacrifice_creature_alternative(player: PlayerFilter, chooser: PlayerFilter) -> Vec<Effect> {
        vec![
            Effect::new(ChooseObjectsEffect::new(
                ObjectFilter::creature().controlled_by(player.clone()),
                1,
                chooser,
                "sacrificed",
            )),
            Effect::new(SacrificeEffect::player(
                ObjectFilter::tagged("sacrificed"),
                1,
                player,
            )),
        ]
    }

    #[test]
    fn impossible_alternatives_are_not_offered_by_unless() {
        use crate::effects::{
            ConspireCostEffect, CrewCostEffect, ExertCostEffect, NinjutsuCostEffect, PutCountersEffect,
            SaddleCostEffect, SneakCostEffect,
        };
        let mut game = setup_game();
        let alice = PlayerId(0);
        let source = create_land(&mut game, "Source", alice);
        let mut dm = AcceptBooleanDecisionMaker;
        let ctx = ExecutionContext::new(source, alice, &mut dm);
        let mut offered = Vec::new();
        for (name, cost) in [
            ("crew", Effect::new(CrewCostEffect::new(1))),
            ("saddle", Effect::new(SaddleCostEffect::new(1))),
            ("conspire", Effect::new(ConspireCostEffect::new())),
            ("ninjutsu", Effect::new(NinjutsuCostEffect::new())),
            ("sneak", Effect::new(SneakCostEffect::new())),
            (
                "put counters",
                Effect::new(PutCountersEffect::new(
                    crate::CounterType::MinusOneMinusOne,
                    1,
                    ChooseSpec::Object(ObjectFilter::creature().you_control()),
                )),
            ),
        ] {
            let clause =
                UnlessActionEffect::new(vec![Effect::gain_life(1)], vec![cost], PlayerFilter::You);
            if !clause.alternative_is_infeasible(&game, &ctx, alice) {
                offered.push(name);
            }
        }
        let exert = UnlessActionEffect::new(
            vec![Effect::gain_life(1)],
            vec![Effect::new(ExertCostEffect::new("Exert this land"))],
            PlayerFilter::You,
        );
        assert!(!exert.alternative_is_infeasible(&game, &ctx, alice));
        game.phase_out(source);
        if !exert.alternative_is_infeasible(&game, &ctx, alice) {
            offered.push("exert phased-out source");
        }
        assert!(
            offered.is_empty(),
            "impossible alternatives offered: {offered:?}"
        );
    }

    #[test]
    fn prohibited_zone_moves_cannot_pay_unless_but_an_empty_graveyard_can() {
        use crate::effect::{Restriction, Until};
        use crate::effects::{CantEffect, ExileEffect, MoveToZoneEffect};
        let mut game = setup_game();
        let alice = PlayerId(0);
        let mut filter = ObjectFilter::default().in_zone(Zone::Graveyard);
        filter.owner = Some(PlayerFilter::You);
        let all = Effect::new(ExileEffect::with_spec(ChooseSpec::All(filter)));
        let clause =
            |cost| UnlessActionEffect::new(vec![Effect::gain_life(1)], vec![cost], PlayerFilter::You);
        let guard = create_land(&mut game, "Guardian", alice);
        let mut ctx = ExecutionContext::new_default(guard, alice);
        CantEffect::new(
            Restriction::MoveBetweenZones {
                from: Zone::Graveyard,
                to: None,
                initial_state: None,
                cards_only: true,
            },
            Until::EndOfTurn,
        )
        .execute(&mut game, &mut ctx)
        .unwrap();
        assert!(!clause(all.clone()).alternative_is_infeasible(&game, &ctx, alice));
        let card = CardBuilder::new(CardId::new(), "Locked")
            .card_types(vec![CardType::Creature])
            .build();
        let id = game.create_object_from_card(&card, alice, Zone::Graveyard);
        assert!(game.zone_move_is_prohibited(id, Zone::Exile));
        let ctx = ExecutionContext::new_default(id, alice);
        for cost in [
            all,
            Effect::new(ExileEffect::with_spec(ChooseSpec::Source)),
            Effect::new(MoveToZoneEffect::new(ChooseSpec::Source, Zone::Hand, false)),
        ] {
            assert!(clause(cost).alternative_is_infeasible(&game, &ctx, alice));
        }
    }

    #[test]
    fn counted_placement_charges_each_eligible_recipient_once() {
        use crate::effects::PutCountersEffect;
        let mut game = setup_game();
        let alice = PlayerId(0);
        let source = create_land(&mut game, "Source", alice);
        let first = create_creature(&mut game, "First", alice);
        let other = create_creature(&mut game, "Opponent", PlayerId(1));
        let cost = PutCountersEffect::new(
            crate::CounterType::PlusOnePlusOne,
            1,
            ChooseSpec::Object(ObjectFilter::creature().you_control())
                .with_count(crate::effect::ChoiceCount::exactly(2)),
        );
        let clause = UnlessActionEffect::new(
            vec![Effect::gain_life(1)],
            vec![Effect::new(cost)],
            PlayerFilter::You,
        );
        let mut dm = AcceptBooleanDecisionMaker;
        let mut ctx = ExecutionContext::new(source, alice, &mut dm);
        assert!(clause.alternative_is_infeasible(&game, &ctx, alice));
        let second = create_creature(&mut game, "Second", alice);
        assert!(!clause.alternative_is_infeasible(&game, &ctx, alice));
        clause.execute(&mut game, &mut ctx).unwrap();
        for id in [first, second] {
            assert_eq!(
                game.counter_count(id, crate::CounterType::PlusOnePlusOne),
                1
            );
        }
        assert_eq!(
            game.counter_count(other, crate::CounterType::PlusOnePlusOne),
            0
        );
    }

    #[test]
    fn test_unless_action_falls_back_to_main_when_alternative_noops() {
        let mut game = setup_game();
        let alice = PlayerId::from_index(0);
        let source = game.new_object_id();
        let mut dm = AcceptBooleanDecisionMaker;
        let mut ctx = ExecutionContext::new_default(source, alice).with_decision_maker(&mut dm);

        let initial_life = game.player(alice).expect("alice").life;
        let effect = UnlessActionEffect::new(
            vec![Effect::gain_life(3)],
            sacrifice_creature_alternative(PlayerFilter::You, PlayerFilter::You),
            PlayerFilter::You,
        );

        let result = effect
            .execute(&mut game, &mut ctx)
            .expect("unless resolves");

        // Alternative was chosen, but no creature existed to sacrifice, so main effect applies.
        assert_eq!(result.value, crate::effect::OutcomeValue::Count(3));
        assert_eq!(game.player(alice).expect("alice").life, initial_life + 3);
    }

    #[test]
    fn test_unless_action_prevents_main_when_alternative_happens() {
        let mut game = setup_game();
        let alice = PlayerId::from_index(0);
        let creature = create_creature(&mut game, "Test Creature", alice);
        let source = game.new_object_id();
        let mut dm = AcceptBooleanDecisionMaker;
        let mut ctx = ExecutionContext::new_default(source, alice).with_decision_maker(&mut dm);

        let initial_life = game.player(alice).expect("alice").life;
        let effect = UnlessActionEffect::new(
            vec![Effect::gain_life(3)],
            sacrifice_creature_alternative(PlayerFilter::You, PlayerFilter::You),
            PlayerFilter::You,
        );

        let result = effect
            .execute(&mut game, &mut ctx)
            .expect("unless resolves");

        assert!(result.something_happened());
        assert_eq!(game.player(alice).expect("alice").life, initial_life);
        assert!(!game.battlefield.contains(&creature));
    }

    #[test]
    fn test_unless_action_uses_main_when_declined() {
        let mut game = setup_game();
        let alice = PlayerId::from_index(0);
        let source = game.new_object_id();
        let mut dm = crate::decision::AutoPassDecisionMaker;
        let mut ctx = ExecutionContext::new_default(source, alice).with_decision_maker(&mut dm);

        let initial_life = game.player(alice).expect("alice").life;
        let effect = UnlessActionEffect::new(
            vec![Effect::gain_life(2)],
            vec![Effect::gain_life(100)],
            PlayerFilter::You,
        );

        let result = effect
            .execute(&mut game, &mut ctx)
            .expect("unless resolves");

        assert_eq!(result.value, crate::effect::OutcomeValue::Count(2));
        assert_eq!(game.player(alice).expect("alice").life, initial_life + 2);
    }

    #[test]
    fn unless_action_forwards_main_target_spec() {
        let effect = UnlessActionEffect::new(
            vec![Effect::counter(ChooseSpec::target_spell())],
            vec![Effect::gain_life(1)],
            PlayerFilter::You,
        );

        assert!(effect.get_target_spec().is_some());
        assert_eq!(effect.target_description(), "spell to counter");
    }

    #[test]
    fn test_unless_action_any_player_declines_then_main_effect_happens() {
        let mut game = setup_game();
        let alice = PlayerId::from_index(0);
        let bob = PlayerId::from_index(1);
        let land = create_land(&mut game, "Test Land", alice);
        let source = game.new_object_id();
        let mut dm = ByPlayerBooleanDecisionMaker::new([(alice, false), (bob, false)]);
        let mut ctx = ExecutionContext::new_default(source, alice).with_decision_maker(&mut dm);

        let effect = ForEachObject::new(
            ObjectFilter::land(),
            vec![Effect::unless_action(
                vec![Effect::new(DestroyEffect::with_spec(ChooseSpec::Object(
                    ObjectFilter::land().match_tagged(
                        TagKey::from("__it__"),
                        TaggedOpbjectRelation::IsTaggedObject,
                    ),
                )))],
                vec![Effect::lose_life_player(1, PlayerFilter::Any)],
                PlayerFilter::Any,
            )],
        );

        effect
            .execute(&mut game, &mut ctx)
            .expect("unless action resolves");

        assert!(!game.battlefield.contains(&land));
        assert_eq!(game.player(alice).expect("alice").life, 20);
        assert_eq!(game.player(bob).expect("bob").life, 20);
    }

    #[test]
    fn test_unless_action_any_player_can_pay_to_prevent_main_effect() {
        let mut game = setup_game();
        let alice = PlayerId::from_index(0);
        let bob = PlayerId::from_index(1);
        let land = create_land(&mut game, "Test Land", alice);
        let source = game.new_object_id();
        let mut dm = ByPlayerBooleanDecisionMaker::new([(alice, false), (bob, true)]);
        let mut ctx = ExecutionContext::new_default(source, alice).with_decision_maker(&mut dm);

        let effect = ForEachObject::new(
            ObjectFilter::land(),
            vec![Effect::unless_action(
                vec![Effect::new(DestroyEffect::with_spec(ChooseSpec::Object(
                    ObjectFilter::land().match_tagged(
                        TagKey::from("__it__"),
                        TaggedOpbjectRelation::IsTaggedObject,
                    ),
                )))],
                vec![Effect::lose_life_player(1, PlayerFilter::Any)],
                PlayerFilter::Any,
            )],
        );

        effect
            .execute(&mut game, &mut ctx)
            .expect("unless action resolves");

        assert!(game.battlefield.contains(&land));
        assert_eq!(game.player(alice).expect("alice").life, 20);
        assert_eq!(game.player(bob).expect("bob").life, 19);
    }
    #[test]
    fn unless_preflight_retains_prior_choice_bindings() {
        let mut game = setup_game();
        let alice = PlayerId::from_index(0);
        create_creature(&mut game, "Selectable", alice);
        let source = game.new_object_id();
        let ctx = ExecutionContext::new_default(source, alice);
        let effect = UnlessActionEffect::new(
            vec![Effect::gain_life(3)],
            sacrifice_creature_alternative(PlayerFilter::You, PlayerFilter::You),
            PlayerFilter::You,
        );
        assert!(!effect.alternative_is_infeasible(&game, &ctx, alice));
        assert!(
            ctx.tagged_objects.is_empty(),
            "preflight must not make the choice"
        );
    }

    #[test]
    fn unless_preflight_respects_selected_tag_cardinality() {
        let mut game = setup_game();
        let alice = PlayerId::from_index(0);
        create_creature(&mut game, "First eligible", alice);
        create_creature(&mut game, "Second eligible", alice);
        let source = game.new_object_id();
        let ctx = ExecutionContext::new_default(source, alice);
        let alternative = vec![
            Effect::new(ChooseObjectsEffect::new(
                ObjectFilter::creature().controlled_by(PlayerFilter::You),
                1,
                PlayerFilter::You,
                "chosen",
            )),
            Effect::new(SacrificeEffect::player(
                ObjectFilter::tagged("chosen"),
                2,
                PlayerFilter::You,
            )),
        ];
        let effect =
            UnlessActionEffect::new(vec![Effect::gain_life(3)], alternative, PlayerFilter::You);
        assert!(
            effect.alternative_is_infeasible(&game, &ctx, alice),
            "one chosen object cannot pay a two-object sacrifice"
        );
        assert!(ctx.tagged_objects.is_empty());
    }

    #[test]
    fn unless_chosen_payable_sacrifice_prevented_by_replacement_still_pays_cost() {
        let mut game = setup_game();
        let alice = PlayerId::from_index(0);
        let creature = create_creature(&mut game, "Payment subject", alice);
        let source = game.new_object_id();
        let shield = game.effect_store.replacement_effects.add_one_shot_effect(
            crate::replacement::ReplacementEffect::with_matcher(
                creature,
                alice,
                crate::events::zones::matchers::WouldChangeZoneMatcher::new(
                    ObjectFilter::creature().controlled_by(PlayerFilter::You),
                    Some(Zone::Battlefield),
                    Some(Zone::Graveyard),
                ),
                crate::replacement::ReplacementAction::Prevent,
            ),
        );
        game.take_pending_trigger_events();
        let mut dm = AcceptBooleanDecisionMaker;
        let mut ctx = ExecutionContext::new_default(source, alice).with_decision_maker(&mut dm);
        let effect = UnlessActionEffect::new(
            vec![Effect::gain_life(3)],
            vec![Effect::new(SacrificeEffect::player(
                ObjectFilter::creature(),
                1,
                PlayerFilter::You,
            ))],
            PlayerFilter::You,
        );
        let _outcome = effect
            .execute(&mut game, &mut ctx)
            .expect("payable optional cost resolves through replacement");
        assert!(!ctx.decision_maker.awaiting_choice());
        assert_eq!(game.object(creature).unwrap().zone, Zone::Battlefield);
        assert_eq!(
            game.player(alice).unwrap().life,
            20,
            "choosing to pay the feasible cost suppresses the unless branch even when payment's event is prevented"
        );
        assert!(
            game.effect_store
                .replacement_effects
                .get_effect(shield)
                .is_none()
        );
        let events = game
            .turn_store
            .turn_history
            .projected_records()
            .map(|record| &record.event)
            .collect::<Vec<_>>();
        assert!(
            !events
                .iter()
                .any(|event| event.downcast::<crate::events::LifeGainEvent>().is_some())
        );
        assert!(
            !events
                .iter()
                .any(|event| event.downcast::<crate::events::SacrificeEvent>().is_some())
        );
    }

    struct PausePaymentPayload {
        pause: bool,
        pending: bool,
        questions: usize,
    }
    impl DecisionMaker for PausePaymentPayload {
        fn decide_boolean(
            &mut self,
            _game: &GameState,
            _context: &crate::decisions::context::BooleanContext,
        ) -> bool {
            self.questions += 1;
            if self.pause && self.questions == 2 {
                self.pending = true;
                false
            } else {
                true
            }
        }
        fn awaiting_choice(&self) -> bool {
            self.pending
        }
    }

    fn run_optional_payment_owner(
        effect: &UnlessActionEffect,
        game: &mut GameState,
        ctx: &mut ExecutionContext,
        simultaneous: bool,
    ) -> Result<EffectOutcome, ExecutionError> {
        if simultaneous {
            let proposal = effect.prepare_simultaneous_player_action(game, ctx)?;
            proposal.commit(game, ctx)
        } else {
            effect.execute(game, ctx)
        }
    }

    fn check_optional_payment_payload_owner(simultaneous: bool, pending: bool) {
        let mut game = setup_game();
        let alice = PlayerId::from_index(0);
        let creature = create_creature(&mut game, "Cost replacement object", alice);
        let source = game.new_object_id();
        let effects = if pending {
            vec![
                Effect::gain_life(2),
                Effect::may(vec![Effect::gain_life(4)]),
                Effect::gain_life(8),
            ]
        } else {
            vec![
                Effect::gain_life(2),
                Effect::lose_life(crate::effect::Value::X),
                Effect::gain_life(8),
            ]
        };
        let shield = game.effect_store.replacement_effects.add_one_shot_effect(
            crate::replacement::ReplacementEffect::with_matcher(
                creature,
                alice,
                crate::events::zones::matchers::WouldChangeZoneMatcher::new(
                    ObjectFilter::creature().controlled_by(PlayerFilter::You),
                    Some(Zone::Battlefield),
                    Some(Zone::Graveyard),
                ),
                crate::replacement::ReplacementAction::Instead(effects),
            ),
        );
        let effect = UnlessActionEffect::new(
            vec![Effect::gain_life(3)],
            vec![Effect::new(SacrificeEffect::player(
                ObjectFilter::creature(),
                1,
                PlayerFilter::You,
            ))],
            if simultaneous {
                PlayerFilter::IteratedPlayer
            } else {
                PlayerFilter::You
            },
        );
        game.take_pending_trigger_events();
        let before_live = game.objects_in_deterministic_order().len();
        let before_id = game.next_object_id_counter();
        let mut dm = PausePaymentPayload {
            pause: pending,
            pending: false,
            questions: 0,
        };
        let mut ctx = ExecutionContext::new_default(source, alice).with_decision_maker(&mut dm);
        if simultaneous {
            ctx.iteration.iterated_player = Some(alice);
        }
        let result = run_optional_payment_owner(&effect, &mut game, &mut ctx, simultaneous);
        if pending {
            let outcome = result.expect("a pending payment is not an error");
            assert!(ctx.decision_maker.awaiting_choice());
            assert!(outcome.events.is_empty());
        } else {
            assert!(matches!(result, Err(ExecutionError::UnresolvableValue(_))));
            assert!(!ctx.decision_maker.awaiting_choice());
        }
        assert_eq!(ctx.source, source);
        assert_eq!(ctx.controller, alice);
        assert!(ctx.replacement.suppressed_replacement_effects.is_empty());
        drop(ctx);
        assert_eq!(game.player(alice).unwrap().life, 20);
        assert_eq!(game.object(creature).unwrap().zone, Zone::Battlefield);
        assert_eq!(game.objects_in_deterministic_order().len(), before_live);
        assert_eq!(game.next_object_id_counter(), before_id);
        assert!(
            game.effect_store
                .replacement_effects
                .get_effect(shield)
                .is_some()
        );
        assert!(game.take_pending_trigger_events().is_empty());
        if pending {
            assert_eq!(dm.questions, 2);
            let mut replay = PausePaymentPayload {
                pause: false,
                pending: false,
                questions: 0,
            };
            let mut ctx =
                ExecutionContext::new_default(source, alice).with_decision_maker(&mut replay);
            if simultaneous {
                ctx.iteration.iterated_player = Some(alice);
            }
            let _outcome =
                run_optional_payment_owner(&effect, &mut game, &mut ctx, simultaneous).unwrap();
            assert!(!ctx.decision_maker.awaiting_choice());
            drop(ctx);
            assert_eq!(replay.questions, 2);
            assert_eq!(game.player(alice).unwrap().life, 34);
            assert_eq!(game.object(creature).unwrap().zone, Zone::Battlefield);
            assert!(
                game.effect_store
                    .replacement_effects
                    .get_effect(shield)
                    .is_none()
            );
            let events = game
                .turn_store
                .turn_history
                .projected_records()
                .map(|record| &record.event)
                .collect::<Vec<_>>();
            let mut gains = events
                .iter()
                .filter_map(|event| event.downcast::<crate::events::LifeGainEvent>())
                .map(|gain| gain.amount)
                .collect::<Vec<_>>();
            gains.sort();
            assert_eq!(gains, vec![2, 4, 8]);
        }
    }
    #[test]
    fn unless_direct_payment_payload_error_restores_owner() {
        check_optional_payment_payload_owner(false, false);
    }
    #[test]
    fn unless_direct_payment_payload_pending_replays_once() {
        check_optional_payment_payload_owner(false, true);
    }
    #[test]
    fn unless_simultaneous_payment_payload_error_restores_owner() {
        check_optional_payment_payload_owner(true, false);
    }
    #[test]
    fn unless_simultaneous_payment_payload_pending_replays_once() {
        check_optional_payment_payload_owner(true, true);
    }
}
