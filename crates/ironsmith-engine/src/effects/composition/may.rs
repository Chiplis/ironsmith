//! May effect implementation.

use crate::effects::PreparedActionCapability as _;
use super::choose_objects_runtime::{FixedChoiceAvailability, fixed_choice_availability};
use crate::decision::FallbackStrategy;
use crate::effect::{Effect, EffectOutcome, ExecutionFact, OutcomeValue};
use crate::effects::helpers::{resolve_player_from_spec, resolve_value};
use crate::effects::{CostExecutableEffect, CostValidationError, EffectExecutor};
use crate::effects::{ExecutionContext, ExecutionError};
use crate::game_state::GameState;
use crate::ids::{ObjectId, PlayerId};
use crate::target::PlayerFilter;

// An object-selection prelude supplies references for the action; its object
// payload must not erase that action's numeric result (for example, how many
// permanents were sacrificed). Keep all choice facts and retain a standalone
// choice's result when the optional program contains only choices.
pub(crate) fn is_object_selection(effect: &Effect) -> bool {
    effect.0.is_object_selection_prelude()
}

struct OptionalBranchProjection {
    has_action: bool,
}
impl super::branch_program::SelectedBranchProjection for OptionalBranchProjection {
    fn empty_outcome(&self) -> EffectOutcome {
        EffectOutcome::aggregate(Vec::<EffectOutcome>::new())
    }
    fn project_child(&self, effect: &Effect, mut outcome: EffectOutcome) -> EffectOutcome {
        if self.has_action && is_object_selection(effect) {
            outcome.set_value(OutcomeValue::None);
        }
        outcome
    }
    fn complete_outcome(&self, outcome: EffectOutcome) -> EffectOutcome {
        outcome.with_execution_fact(ExecutionFact::Accepted)
    }
    fn completion_facts(&self) -> Vec<ExecutionFact> {
        vec![ExecutionFact::Accepted]
    }
}

fn optional_branch_cursor(
    effects: &[Effect],
    player: Option<Option<PlayerId>>,
) -> Box<dyn crate::effects::ActionProgramCursor> {
    super::branch_program::selected_branch_cursor_with_projection(
        vec![super::branch_program::SelectedProgramBranch {
            effects: effects.to_vec(),
            identity: vec![0],
            repetitions: 1,
            scope: crate::effects::ProgramActionScope {
                iterated_player: player,
                // Selection consumes the offer guard. An enclosing first-child
                // scope must not reintroduce it for nested offers in the body.
                optional_identity_guard: Some(None),
                ..Default::default()
            },
            // Optionality applies to child actions. Boundary matching runs in
            // the enclosing optionality and the selected participant scope.
            child_scope: Some(crate::effects::ProgramActionScope {
                optional_action: Some(true),
                ..Default::default()
            }),
            first_scope: None,
            match_before_first: false,
        }],
        Some(Box::new(OptionalBranchProjection {
            has_action: effects.iter().any(|effect| !is_object_selection(effect)),
        })),
    )
}

/// "You may pay the cost \"Exile A; Exile B\"": a paid program is one total
/// cost whose actions are its components, so all of it is paid or none is,
/// and no one object pays two components (CR 601.2h, 118.3). Lowering keeps
/// the program as one plain sequence; expose its actions as those components.
fn optional_cost_components(effects: &[Effect]) -> Vec<Effect> {
    if let [only] = effects
        && let Some(sequence) = only.downcast_ref::<super::SequenceEffect>()
        && sequence.surface == ironsmith_core::SequenceSurface::Sequential
        && sequence.result_label.is_none()
        && sequence.effects.len() > 1
    {
        return sequence.effects.clone();
    }
    effects.to_vec()
}

fn execute_optional_effects_with_outputs(
    effects: &[Effect],
    pay_as_cost: bool,
    payer: PlayerId,
    game: &mut GameState,
    ctx: &mut ExecutionContext,
    purpose: crate::effects::EffectExecutionPurpose,
) -> Result<crate::effects::CompletedEffectOutputs, ExecutionError> {
    if pay_as_cost {
        let cost = crate::costs::Cost::try_effects(optional_cost_components(effects))
            .map_err(ExecutionError::InternalError)?;
        if let ironsmith_core::TotalCostKind::All(components) = cost.kind()
            && components.iter().all(|component| component.0.supports_prepared_payment()) {
            let prepared = crate::costs::prepare_total_cost_program_action(&cost, game, ctx, payer, crate::costs::PaymentReason::Effect)?;
            if ctx.decision_maker.awaiting_choice() {
                return Ok(crate::effects::CompletedEffectOutputs::aggregate_only(EffectOutcome::count(0)));
            }
            let Some(prepared) = prepared else {
                return Ok(crate::effects::CompletedEffectOutputs::aggregate_only(EffectOutcome::impossible()));
            };
            let simultaneous = prepared.has_simultaneous_originals();
            let outputs = super::complete_prepared_original_with_outputs(prepared, game, ctx, simultaneous)?;
            if ctx.decision_maker.awaiting_choice() {
                return Ok(crate::effects::CompletedEffectOutputs::aggregate_only(EffectOutcome::count(0)));
            }
            let aggregate = outputs.outcome.clone().with_execution_fact(ExecutionFact::Accepted);
            return Ok(outputs.project_aggregate(aggregate));
        }
        return match crate::special_actions::pay_total_cost_with_choice_in_context_with_outputs(
            game, payer, ctx.source, &cost, crate::costs::PaymentReason::Effect, ctx,
        ) {
            Ok(children) if !ctx.decision_maker.awaiting_choice() => Ok(
                crate::effects::CompletedEffectOutputs::from_children(children, |outcomes| {
                    crate::costs::acknowledged_payment_program_outcome(outcomes)
                        .with_execution_fact(ExecutionFact::Accepted)
                })),
            Ok(_) => Ok(crate::effects::CompletedEffectOutputs::aggregate_only(EffectOutcome::count(0))),
            Err(crate::cost::CostPaymentError::ExecutionFailed(error)) => Err(error),
            Err(_) => Ok(crate::effects::CompletedEffectOutputs::aggregate_only(EffectOutcome::impossible())),
        };
    }
    super::action_program::execute_action_program_with_outputs(
        optional_branch_cursor(effects, None),
        game,
        ctx,
        purpose,
    )
}

/// Effect that offers an optional choice to the player.
///
/// "You may X" - the player can choose whether to execute the effects.
///
/// # Fields
///
/// * `effects` - The optional effects to execute if accepted
/// * `fallback` - Strategy when no decision maker is present (default: Decline)
///
/// # Result
///
/// - If player declines: `crate::effect::OutcomeStatus::Declined`
/// - If player accepts: the result of the last inner effect (or Count(0) if no effects)
///
/// # Example
///
/// ```ignore
/// // "You may draw a card"
/// let effect = MayEffect::new(vec![Effect::draw(1)]);
///
/// // "You may sacrifice a creature" - composed with ChooseObjectsEffect
/// let effect = MayEffect::new(vec![
///     Effect::choose_objects(ObjectFilter::creature().you_control(), 1, PlayerFilter::You, "sac"),
///     Effect::sacrifice(ChooseSpec::tagged("sac")),
/// ]);
///
/// // With auto-accept fallback
/// let effect = MayEffect::new(vec![Effect::draw(1)]).with_fallback(FallbackStrategy::Accept);
/// ```
#[derive(Debug, Clone, PartialEq)]
pub struct MayEffect {
    /// Authored optional-payment receipt, independent of any keyword name.
    pub payment_receipt:Option<String>,
    /// The optional effects to execute.
    pub effects: Vec<Effect>,
    /// Optional explicit decider for "that player may ..." patterns.
    pub decider: Option<PlayerFilter>,
    /// Strategy when no decision maker is present.
    pub fallback: FallbackStrategy,
    /// Execute all children as one TotalCost transaction.
    pub pay_as_cost: bool,
    /// The offer's wording, written by whatever built it.
    ///
    /// Offers compiled from a card quote their printed "you may" sentence.
    /// Offers the rules create (explore's "you may put that card into your
    /// graveyard", ...) have no printed sentence to quote, and quoting the
    /// source's text instead would either find nothing or pick up an unrelated
    /// "may" clause, so their creator states the offer here.
    pub offer_text: Option<String>,
}

pub(crate) struct PreparedOptionalExecution {
    pub(crate) previous_iterated_player: Option<PlayerId>,
    // The offer's decider pays; an inherited "that player" can be someone else.
    pub(crate) payment_player: PlayerId,
    /// The "Do this only once each turn" limit this acceptance recorded.
    pub(crate) limit: Option<crate::effects::DoThisLimit>,
}

#[derive(Debug, Clone)]
struct AcceptedOptionalAction {
    payment_player: PlayerId,
    identity_guard: Option<crate::effects::context::OptionalIdentityGuard>,
    limit: Option<crate::effects::DoThisLimit>,
    player: Option<PlayerId>,
}

pub(super) fn record_optional_limit(game: &mut GameState, limit: crate::effects::DoThisLimit) {
    game.record_do_this_action(limit.source, limit.trigger_identity);
}

impl AcceptedOptionalAction {
    fn record(&self, game: &mut GameState) {
        if let Some(guard) = &self.identity_guard {
            game.record_hidden_identity_obligations(
                &[guard.object],
                &guard.filter,
                &guard.filter_ctx,
                "accepted conditional reveal",
            );
        }
        if let Some(limit) = self.limit {
            record_optional_limit(game, limit);
        }
    }
}

impl MayEffect {
    /// Create a new May effect with default Decline fallback.
    pub fn new(effects: Vec<Effect>) -> Self {
        Self {
            effects,
            decider: None,
            fallback: FallbackStrategy::Decline,
            pay_as_cost: false,
            payment_receipt:None,
            offer_text: None,
        }
    }

    /// Create a new May effect where a specific player decides.
    pub fn new_for_player(effects: Vec<Effect>, decider: PlayerFilter) -> Self {
        Self {
            effects,
            decider: Some(decider),
            fallback: FallbackStrategy::Decline,
            pay_as_cost: false,
            payment_receipt:None,
            offer_text: None,
        }
    }

    /// Create a new May effect from a single effect (convenience).
    pub fn single(effect: Effect) -> Self {
        Self::new(vec![effect])
    }

    /// Set the fallback strategy for when no decision maker is present.
    pub fn with_fallback(mut self, fallback: FallbackStrategy) -> Self {
        self.fallback = fallback;
        self
    }

    pub fn with_payment_receipt(mut self,label:impl Into<String>)->Self {
        self.payment_receipt=Some(label.into());self
    }

    /// State the offer in words, for an optional action the rules create
    /// rather than one compiled from printed text.
    pub fn with_offer_text(mut self, text: impl Into<String>) -> Self {
        self.offer_text = Some(text.into());
        self
    }

    pub fn with_pay_as_cost(mut self, pay_as_cost: bool) -> Self {
        self.pay_as_cost = pay_as_cost;
        self
    }

    /// Choose an optional action without executing its children. Simultaneous
    /// owners retain this answer while scheduling the children's action units.
    pub(super) fn prepare_optional_choice(
        &self,
        game: &mut GameState,
        ctx: &mut ExecutionContext,
    ) -> Result<bool, ExecutionError> {
        let Some(accepted) = self.prepare_optional_decision(game, ctx)? else {
            return Ok(false);
        };
        accepted.record(game);
        Ok(true)
    }

    pub(super) fn accepts_search_slot(
        &self,
        game: &GameState,
        ctx: &mut ExecutionContext,
    ) -> Result<bool, ExecutionError> {
        Ok(self.prepare_optional_decision(game, ctx)?.is_some())
    }

    /// Capture the acceptance claim without mutating the original world. The
    /// same decision owner is used by live, prepared and scheduled programs.
    fn prepare_optional_decision(
        &self,
        game: &GameState,
        ctx: &mut ExecutionContext,
    ) -> Result<Option<AcceptedOptionalAction>, ExecutionError> {
        // Direct native preparation can enter this owner without ordinary
        // dispatch. Bind only its chooser role, never an untaken child's role.
        if self.decider.as_ref().is_some_and(|decider| decider.mentions_player_filter(&PlayerFilter::Defending))
            && !ctx.bind_defending_player(game)? { return Ok(None); }
        let identity_guard = ctx.optional_identity_guard.take();
        // "Do this only once each turn" governs the ability's first optional
        // instruction. Once it has been performed the limit's number of times
        // this turn, it is no longer offered; declining doesn't count.
        let do_this_limit = ctx.do_this_limit.take();
        if do_this_limit.is_some_and(|limit| limit.reached(game)) {
            return Ok(None);
        }
        if self.should_auto_decline_without_prompt(game, ctx)? {
            return Ok(None);
        }
        let leading_choice = self.effects.first().and_then(|effect| {
            if let Some(choose) = effect.downcast_ref::<crate::effects::ChooseObjectsEffect>() {
                return Some(choose);
            }
            // A search followed by disposition and shuffle is commonly
            // grouped in a sequence. Test access before offering that sequence.
            let mut first = effect;
            loop {
                if let Some(child) = first.transparent_child_effect() {
                    first = child;
                } else if let Some(sequence) = first.downcast_ref::<super::SequenceEffect>() {
                    first = sequence.effects.first()?;
                } else {
                    return first.downcast_ref::<crate::effects::ChooseObjectsEffect>()
                        .filter(|choose| choose.is_search);
                }
            }
        });
        let availability = match leading_choice {
            Some(choose) => fixed_choice_availability(choose, game, ctx)?,
            None => FixedChoiceAvailability::Available,
        };
        if matches!(availability, FixedChoiceAvailability::Impossible) {
            return Ok(None);
        }

        // Prefer a friendly search prompt over the raw compiled lowering text
        // for same-name library searches like Doubling Chant.
        let description = self
            .effects
            .first()
            .and_then(|effect| {
                let choose = effect.downcast_ref::<crate::effects::ChooseObjectsEffect>()?;
                if !choose.is_search {
                    return None;
                }
                let max = choose.count.max.unwrap_or(choose.count.min);
                super::choose_objects_runtime::friendly_same_name_search_prompt(
                    game,
                    ctx,
                    choose,
                    choose.count.min,
                    max,
                )
            })
            .unwrap_or_else(|| self.prompt_description(game, ctx));

        // Use explicit decider when present ("that player may ..."), otherwise
        // preserve established behavior: iterated player if set, then controller.
        let deciding_player = if let Some(decider) = &self.decider {
            crate::effects::helpers::resolve_player_filter_as_chooser(game, decider, ctx)?
        } else {
            // CR 109.5: "you" in a triggered ability is its controller; the
            // event's player bound for "that player" doesn't make the choice.
            ctx.iteration
                .iterated_player
                .filter(|player| Some(*player) != ctx.iteration.trigger_bound_player)
                .unwrap_or(ctx.controller)
        };

        // CR 701.17b: a player can't choose to mill more cards than are in
        // the milling player's library.
        let mill_impossible = self.leading_mill_exceeds_library(game, ctx);
        let group_impossible = matches!(availability, FixedChoiceAvailability::Private { can_accept: false });
        let mut spec = crate::decisions::MaySpec::new(ctx.source, description).with_can_accept(
            !mill_impossible && !group_impossible
                && identity_guard.as_ref().is_none_or(|guard| guard.can_accept),
        );
        spec.private_acceptance = matches!(availability, FixedChoiceAvailability::Private { .. })
            || identity_guard.is_some();
        let should_do = super::resolved_program::optional_decision(game, ctx, deciding_player, spec, self.fallback);
        if should_do != Some(true) || mill_impossible || group_impossible { return Ok(None); }
        if identity_guard
            .as_ref()
            .is_some_and(|guard| !guard.can_accept)
        {
            return Err(ExecutionError::InvalidTarget);
        }
        let player = if self.decider_binds_iterated_player(ctx) {
            Some(deciding_player)
        } else {
            ctx.iteration.iterated_player
        };
        Ok(Some(AcceptedOptionalAction {
            payment_player: deciding_player,
            identity_guard,
            limit: do_this_limit,
            player,
        }))
    }

    /// Live execution records accepted claims before its first child action.
    pub(crate) fn prepare_optional_execution(
        &self,
        game: &mut GameState,
        ctx: &mut ExecutionContext,
    ) -> Result<Option<PreparedOptionalExecution>, ExecutionError> {
        let Some(accepted) = self.prepare_optional_decision(game, ctx)? else {
            self.publish_declined_selection(ctx);
            return Ok(None);
        };
        accepted.record(game);
        let previous_iterated_player = ctx.iteration.iterated_player;
        ctx.iteration.iterated_player = accepted.player;
        Ok(Some(PreparedOptionalExecution {
            previous_iterated_player,
            payment_player: accepted.payment_player,
            limit: accepted.limit,
        }))
    }

    // "May choose one of those cards ... put the rest ..." needs an
    // explicit empty selection if declined. This is not permission for
    // the complement operation to ignore arbitrary missing bindings.
    fn publish_declined_selection(&self, ctx: &mut ExecutionContext) {
        if self.pay_as_cost || ctx.decision_maker.awaiting_choice() {
            return;
        }
        let children = match self.effects.as_slice() {
            [only] => only.downcast_ref::<crate::effects::SequenceEffect>().map_or(self.effects.as_slice(), |seq| seq.effects.as_slice()),
            effects => effects,
        };
        if let Some(choice) = children.iter()
            .find(|effect| effect.downcast_ref::<crate::effects::TargetOnlyEffect>().is_none())
            .and_then(|effect| effect.downcast_ref::<crate::effects::ChooseObjectsEffect>())
            && choice.filter.tagged_constraints.iter().any(|constraint|
                constraint.relation == crate::filter::TaggedOpbjectRelation::IsTaggedObject
                    && constraint.tag != choice.tag)
            && ctx.get_tagged_all(&choice.tag).is_none()
        {
            ctx.set_tagged_objects(choice.tag.clone(), Vec::new());
        }
    }

    /// Outside any per-player iteration, an explicit non-controller decider
    /// ("any opponent may ...") is the player the accepted effects' "they" /
    /// "that player" name.
    fn decider_binds_iterated_player(&self, ctx: &ExecutionContext) -> bool {
        ctx.iteration.iterated_player.is_none()
            && self.decider.as_ref().is_some_and(|decider| {
                !matches!(decider, PlayerFilter::You | PlayerFilter::IteratedPlayer)
            })
    }

    /// What this offer says, phrased to follow "You may ".
    ///
    /// The optional branch was compiled from a sentence of the source's own
    /// card text, so the prompt quotes that sentence back rather than exposing
    /// the compiled structure the engine actually holds.
    fn prompt_description(&self, game: &GameState, ctx: &ExecutionContext) -> String {
        if let Some(text) = self.offer_text.as_deref().map(str::trim).filter(|text| !text.is_empty()) {
            return text.to_string();
        }
        // A nested optional retargeting instruction asks its own question.
        // Describe only the actions controlled by this outer decision.
        let prompted = self
            .effects
            .iter()
            .filter(|effect| {
                !effect
                    .downcast_ref::<crate::effects::ChooseNewTargetsEffect>()
                    .is_some_and(|choose| choose.may)
            })
            .cloned()
            .collect::<Vec<_>>();
        crate::runtime_display::effect_sentences::optional_effect_prompt(
            game,
            ctx.source,
            ctx.source_snapshot.as_ref(),
            ctx.ability_index,
            &prompted,
        )
    }
}

crate::effect_defaults!(MayEffect => MayEffect;
    ManaProductionCapability
);

impl crate::effects::EffectStructure for MayEffect {
    fn contains_current_source_suspend_cast(&self) -> bool {
        self.effects.iter().any(|effect| effect.0.contains_current_source_suspend_cast())
    }

    fn visit_child_effects(&self, visitor: &mut dyn FnMut(&Effect)) {
        for effect in &self.effects {
            visitor(effect);
        }
    }
}

impl crate::effects::TargetingCapability for MayEffect {
    fn directly_mentions_player_filter(&self, needle: &PlayerFilter) -> bool {
        self.decider.as_ref().is_some_and(|decider| decider.mentions_player_filter(needle))
    }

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

    fn get_target_distribution_value(&self) -> Option<&crate::effect::Value> {
        super::target_metadata::first_target_distribution(&[&self.effects])
    }
}

impl crate::effects::CostCapability for MayEffect {
    fn as_cost_executable(&self) -> Option<&dyn CostExecutableEffect> {
        Some(self)
    }
}

impl crate::effects::PreparedActionCapability for MayEffect {
    fn supports_prepared_action_program(&self) -> bool {
        !self.pay_as_cost && self.effects
            .iter()
            .all(super::action_program::action_program_child_is_prepared)
    }
    fn select_prepared_action_program(
        &self,
        game: &mut GameState,
        ctx: &mut ExecutionContext,
    ) -> Result<Option<Box<dyn crate::effects::ActionProgramCursor>>, ExecutionError> {
        if ctx.decision_maker.awaiting_choice() {
            return Ok(None);
        }
        let accepted = self.prepare_optional_decision(game, ctx)?;
        if ctx.decision_maker.awaiting_choice() {
            return Ok(None);
        }
        let Some(accepted) = accepted else {
            self.publish_declined_selection(ctx);
            return Ok(Some(
                super::action_program::finished_program_completion_cursor(
                    crate::effects::ProgramCompletion {
                        outputs: crate::effects::CompletedEffectOutputs::aggregate_only(
                            EffectOutcome::declined(),
                        ),
                        facts: vec![ExecutionFact::Declined],
                    },
                ),
            ));
        };
        let cursor = optional_branch_cursor(&self.effects, Some(accepted.player));
        Ok(Some(super::action_program::prepared_program_cursor(
            cursor,
            crate::effects::ProgramPreparation::new(move |game| {
                accepted.record(game);
                Ok(())
            }),
        )))
    }

    fn supports_simultaneous_player_action(&self) -> bool {
        if self.payment_receipt.is_some() {return false;}
        if !self.pay_as_cost { return true; }
        crate::costs::Cost::try_effects(optional_cost_components(&self.effects)).is_ok_and(|cost|
            matches!(cost.kind(), ironsmith_core::TotalCostKind::All(components)
                if components.iter().all(|component| component.0.supports_prepared_payment())))
    }

    fn prepare_simultaneous_player_action(
        &self,
        game: &GameState,
        ctx: &mut ExecutionContext,
    ) -> Result<Box<dyn crate::effects::SimultaneousEffectProposal>, ExecutionError> {
        if !self.supports_simultaneous_player_action() {
            return Err(ExecutionError::Impossible("optional cost requires its ordinary payment owner".into()));
        }
        let offer_context = crate::effects::ExecutionContextCheckpoint::capture(ctx);
        let mut acceptance = self.prepare_optional_decision(game, ctx)?;
        let effects = if acceptance.is_some() {
            self.effects.clone()
        } else {
            Vec::new()
        };
        let iterated_player = acceptance
            .as_ref()
            .map(|accepted| accepted.player)
            .unwrap_or(ctx.iteration.iterated_player);
        let prepared = if self.pay_as_cost && acceptance.is_some() {
            let cost = crate::costs::Cost::try_effects(optional_cost_components(&self.effects)).map_err(ExecutionError::InternalError)?;
            crate::costs::prepare_total_cost_program_action(&cost, game, ctx, acceptance.as_ref().expect("accepted payment").payment_player, crate::costs::PaymentReason::Effect)?
        } else if self.pay_as_cost { None } else { super::prepared_branch::prepare_action_branch(
            &effects,
            game,
            ctx,
            iterated_player,
            true,
            true,
        )? };
        let rejected_payment = self.pay_as_cost && acceptance.is_some() && prepared.is_none()
            && !ctx.decision_maker.awaiting_choice();
        let accepted = acceptance.is_some();
        if rejected_payment {
            acceptance = None;
            offer_context.restore(ctx);
        }
        Ok(Box::new(MayProposal {
            rejected_payment,
            pay_as_cost: self.pay_as_cost,
            accepted,
            effects,
            prepared,
            iterated_player,
            acceptance,
        }))
    }
}

impl crate::effects::EffectForecast for MayEffect {
    fn forecast_children(&self) -> crate::effects::ForecastChildren {
        crate::effects::ForecastChildren::Chosen
    }
}

impl EffectExecutor for MayEffect {
    fn supports_replacement_draw_continuation(&self) -> bool {
        !self.pay_as_cost && self.effects.iter().all(crate::effects::replacement::replacement_effect_supported)
    }
    fn prepare_replacement_draw_continuation_with_outputs(
        &self, game: &mut GameState, ctx: &mut ExecutionContext,
    ) -> Result<crate::effects::SimultaneousEffectCommit<crate::effects::CompletedEffectOutputs>, ExecutionError> {
        let parent = crate::effects::ExecutionContextCheckpoint::capture(ctx);
        let cursor = self.select_prepared_action_program(game, ctx)?;
        super::object_iteration::prepare_iteration_continuation(cursor, game, ctx, parent)
    }

    #[crate::effects::project_effect_outcome]
    fn execute_with_outputs(
        &self,
        game: &mut GameState,
        ctx: &mut ExecutionContext,
    ) -> Result<crate::effects::CompletedEffectOutputs, ExecutionError> {
        execute_may_with_outputs(
            self,
            game,
            ctx,
            crate::effects::EffectExecutionPurpose::Action,
        )
    }
}

/// A player's accepted (or declined) "may" action for a simultaneous
/// each-player instruction: the choice was made at prepare time, the accepted
/// effects run in the batched commit.
#[derive(Debug)]
struct MayProposal {
    accepted: bool,
    rejected_payment: bool,
    acceptance: Option<AcceptedOptionalAction>,
    prepared: Option<Box<dyn crate::effects::SimultaneousEffectProposal>>,
    effects: Vec<crate::effect::Effect>,
    pay_as_cost: bool,
    iterated_player: Option<PlayerId>,
}

struct OptionalPaymentOutcome;
impl super::OriginalOutcomeAdapter for OptionalPaymentOutcome {
    fn finish(self: Box<Self>, _game: &mut GameState, _ctx: &mut ExecutionContext,
        result: Result<EffectOutcome, ExecutionError>) -> Result<EffectOutcome, ExecutionError> {
        result.map(|outcome| outcome.with_execution_fact(ExecutionFact::Accepted))
    }
}

impl crate::effects::SimultaneousEffectProposal for MayProposal {
    fn has_simultaneous_originals(&self) -> bool {
        self.prepared
            .as_ref()
            .is_some_and(|inner| inner.has_simultaneous_originals())
    }

    fn nominal_payment_quantity(&self) -> Option<u64> {
        self.prepared
            .as_ref()
            .and_then(|inner| inner.nominal_payment_quantity())
    }

    fn damage_action_inputs(&self) -> Option<crate::effects::damage::DamageActionInputs> {
        if self.acceptance.is_some() {
            return None;
        }
        if self.effects.is_empty() {
            Some(crate::effects::damage::DamageActionInputs::default())
        } else {
            self.prepared.as_ref()?.damage_action_inputs()
        }
    }

    fn bind_damage_action(
        self: Box<Self>,
        game: &mut GameState,
        ctx: &mut ExecutionContext,
        owner: &crate::effects::CompletedEffectOutputs,
    ) -> Result<crate::effects::DamageActionBinding, ExecutionError> {
        if self.acceptance.is_some() {
            return Err(ExecutionError::InternalError(
                "optional damage bound before acceptance preparation".into(),
            ));
        }
        if self.effects.is_empty() {
            return Ok(crate::effects::DamageActionBinding::from_outcome(
                if self.accepted {
                    EffectOutcome::resolved().with_execution_fact(ExecutionFact::Accepted)
                } else {
                    EffectOutcome::declined()
                },
            ));
        }
        let inner = self.prepared.ok_or_else(|| {
            ExecutionError::InternalError("optional damage lost its selected branch".into())
        })?;
        inner.bind_damage_action(game, ctx, owner)
    }

    fn declared_life_payment(&self) -> Option<(PlayerId, u32)> {
        self.prepared
            .as_ref()
            .and_then(|inner| inner.declared_life_payment())
    }

    fn declared_payment_resources(&self) -> Vec<crate::effects::PaymentResourceClaim> {
        self.prepared
            .as_ref()
            .map(|inner| inner.declared_payment_resources())
            .unwrap_or_default()
    }

    fn declared_life_payments(&self) -> Vec<(PlayerId, u32)> {
        self.prepared
            .as_ref()
            .map(|inner| inner.declared_life_payments())
            .unwrap_or_default()
    }

    fn prepare_selection(
        &mut self,
        game: &mut GameState,
        ctx: &mut ExecutionContext,
    ) -> Result<(), ExecutionError> {
        if ctx.decision_maker.awaiting_choice() {
            return Ok(());
        }
        if let Some(accepted) = self.acceptance.take() {
            accepted.record(game);
        }
        if let Some(inner) = &mut self.prepared {
            inner.prepare_selection(game, ctx)?;
        }
        Ok(())
    }

    fn prepare_original(
        &mut self,
        game: &mut GameState,
        ctx: &mut ExecutionContext,
    ) -> Result<(), ExecutionError> {
        if ctx.decision_maker.awaiting_choice() {
            return Ok(());
        }
        if let Some(accepted) = self.acceptance.take() {
            accepted.record(game);
        }
        if let Some(inner) = &mut self.prepared {
            inner.prepare_original(game, ctx)?;
        }
        Ok(())
    }

    fn seal_original(
        &mut self,
        game: &mut GameState,
        ctx: &mut ExecutionContext,
    ) -> Result<(), ExecutionError> {
        if ctx.decision_maker.awaiting_choice() {
            return Ok(());
        }
        if let Some(inner) = &mut self.prepared {
            inner.seal_original(game, ctx)?;
        }
        Ok(())
    }

    fn commit_original(
        self: Box<Self>,
        game: &mut GameState,
        ctx: &mut ExecutionContext,
    ) -> Result<crate::effects::SimultaneousEffectCommit, ExecutionError> {
        self.commit_original_with_outputs(game, ctx)
            .map(crate::effects::SimultaneousEffectCommit::into_aggregate)
    }

    fn commit_original_with_outputs(
        mut self: Box<Self>,
        game: &mut GameState,
        ctx: &mut ExecutionContext,
    ) -> Result<
        crate::effects::SimultaneousEffectCommit<crate::effects::CompletedEffectOutputs>,
        ExecutionError,
    > {
        if self.rejected_payment {
            return Ok(crate::effects::SimultaneousEffectCommit::finished(
                crate::effects::CompletedEffectOutputs::aggregate_only(EffectOutcome::impossible())));
        }
        if let Some(inner) = self.prepared.take() {
            let receipt = inner.commit_original_with_outputs(game, ctx)?;
            return if self.pay_as_cost {
                super::adapt_original_outcome_with_outputs(receipt, Box::new(OptionalPaymentOutcome), game, ctx)
            } else { Ok(receipt) };
        }
        if self.pay_as_cost && self.accepted && !ctx.decision_maker.awaiting_choice() {
            return Err(ExecutionError::InternalError("accepted optional cost lost its prepared total".into()));
        }
        if ctx.decision_maker.awaiting_choice() {
            return Ok(crate::effects::SimultaneousEffectCommit::finished(
                crate::effects::CompletedEffectOutputs::aggregate_only(EffectOutcome::count(0)),
            ));
        }
        let outcome = if !self.accepted {
            Ok(crate::effects::CompletedEffectOutputs::aggregate_only(
                EffectOutcome::declined(),
            ))
        } else {
            ctx.with_temp_iterated_player(self.iterated_player, |ctx| {
                execute_optional_effects_with_outputs(
                    &self.effects,
                    self.pay_as_cost,
                    ctx.iteration.iterated_player.unwrap_or(ctx.controller),
                    game,
                    ctx,
                    crate::effects::EffectExecutionPurpose::Action,
                )
            })
        };
        outcome.map(crate::effects::SimultaneousEffectCommit::finished)
    }

    fn commit(
        self: Box<Self>,
        game: &mut GameState,
        ctx: &mut ExecutionContext,
    ) -> Result<EffectOutcome, ExecutionError> {
        super::complete_prepared_original(self, game, ctx)
    }
}

fn execute_may_with_outputs(
    effect: &MayEffect,
    game: &mut GameState,
    ctx: &mut ExecutionContext,
    purpose: crate::effects::EffectExecutionPurpose,
) -> Result<crate::effects::CompletedEffectOutputs, ExecutionError> {
    // The complete optional instruction owns all of its child actions.
    // Pending answers cannot become a decline or publish earlier partial
    // actions; retry must retain the original context and one-shot state.
    let receipt_payer=if effect.payment_receipt.is_some() {
        if !effect.pay_as_cost {return Err(ExecutionError::IncompleteEvidence("a named payment receipt requires an optional cost program".into()))}
        Some(match &effect.decider {
            Some(player)=>crate::effects::helpers::resolve_player_filter_as_chooser(game,player,ctx)?,None=>ctx.iteration.iterated_player.filter(|player|Some(*player)!=ctx.iteration.trigger_bound_player).unwrap_or(ctx.controller),
        })
    } else {None};
    let unpaid_checkpoint = effect.pay_as_cost.then(|| (game.clone(), crate::effects::ExecutionContextCheckpoint::capture(ctx)));
    let result = super::execute_transaction(
        game,
        ctx,
        || crate::effects::CompletedEffectOutputs::aggregate_only(EffectOutcome::count(0)),
        |game, ctx| {
            let Some(prepared) = effect.prepare_optional_execution(game, ctx)? else {
                return Ok(crate::effects::CompletedEffectOutputs::aggregate_only(
                    EffectOutcome::declined(),
                ));
            };
            // "You may draw cards equal to [a characteristic]. If you
            // do, discard that many" refers to the announced quantity.
            // Preserve the action's own draw events and replacement count,
            // while the enclosing optional instruction reports its amount.
            let amount = match effect.effects.as_slice() {
                [action] if !effect.pay_as_cost => action
                    .downcast_ref::<crate::effects::DrawCardsEffect>()
                    .filter(|draw| draw.count.has_surface_hint(ironsmith_core::ValueSurfaceHint::EqualTo)
                        && matches!(draw.count.unhinted(),
                            crate::effect::Value::PowerOf(_) | crate::effect::Value::ToughnessOf(_)))
                    .and_then(|draw| resolve_value(game, &draw.count, ctx).ok()),
                _ => None,
            };
            let result = execute_optional_effects_with_outputs(
                &effect.effects, effect.pay_as_cost, prepared.payment_player, game, ctx, purpose,
            ).map(|output| {
                if let Some(amount) = amount && output.outcome.status.is_success() {
                    let mut outcome = output.outcome.clone();
                    outcome.value = OutcomeValue::Count(i64::from(amount.max(0)));
                    if let Some(primary) = outcome.instruction_result.as_mut() {
                        primary.value = outcome.value.clone();
                    }
                    output.project_aggregate(outcome)
                } else {
                    output
                }
            });
            ctx.iteration.iterated_player = prepared.previous_iterated_player;
            // CR 603.2h: an accepted instruction that could not be performed
            // at all (an unaffordable "you may cast target card") was not
            // taken, so it stays available for a later trigger this turn.
            if let (Some(limit), Ok(outputs)) = (prepared.limit, &result)
                && !ctx.decision_maker.awaiting_choice()
                && matches!(
                    outputs.outcome.status,
                    crate::effect::OutcomeStatus::Impossible
                        | crate::effect::OutcomeStatus::Declined
                        | crate::effect::OutcomeStatus::TargetInvalid
                )
            {
                game.unrecord_do_this_action(limit.source, limit.trigger_identity);
            }
            result
        },
    );
    if result.as_ref().is_ok_and(|outputs| !outputs.outcome.status.is_success()) {
        if let Some((checkpoint, context)) = unpaid_checkpoint {
            game.restore_execution_checkpoint(checkpoint, false);
            context.restore(ctx);
        }
    }
    let mut receipt_event=None;
    if !ctx.decision_maker.awaiting_choice()
        && let (Some(label),Some(payer),Ok(output))=(&effect.payment_receipt,receipt_payer,&result)
    {
        let receipt=crate::object::NamedPaymentOutcomeReceipt {label:label.clone(),payer,paid:output.outcome.status.is_success()};
        let Some(source)=game.object_mut(ctx.source) else{return Err(ExecutionError::IncompleteEvidence("named payment producer incarnation is gone".into()))};
        let unpaid=!receipt.paid;
        source.named_payment_outcomes.push(receipt);
        if unpaid {
            let snapshot=crate::snapshot::ObjectSnapshot::from_object_id(game,ctx.source).ok_or_else(||ExecutionError::IncompleteEvidence("named payment source snapshot is unavailable".into()))?;
            let sources=game.try_trigger_source_lookback_snapshots()?;
            let event=crate::events::NamedActionEvent::new(format!("fail {label}"),payer,ctx.source,snapshot.clone(),vec![snapshot],1,ctx.cause.clone()).with_complete_source_lookback();
            // The payer performed the "fail <label>" action this turn.
            game.record_player_named_action(payer,&format!("fail {label}"))?;
            let provenance=game.alloc_child_event_provenance(ctx.provenance,crate::events::EventKind::KeywordAction);
            let event=crate::triggers::TriggerEvent::new_with_provenance(event,provenance).with_lookback_source_snapshots(sources);
            receipt_event=Some(event);
        }
    }
    result.map(|output| {
        // "You may discard ... that many" counts the original cards, not
        // the action and destination observations of the payment program.
        let output = if effect.pay_as_cost && output.outcome.status.is_success()
            && let [only] = effect.effects.as_slice()
            && let Some(discard) = only.downcast_ref::<crate::effects::DiscardEffect>()
        {
            let cards = output.outcome.events_of_type::<crate::events::other::CardDiscardedEvent>()
                .map(|event| event.card).collect::<std::collections::HashSet<_>>();
            if cards.is_empty() && !discard.any_number {
                output
            } else {
                let mut outcome = output.outcome.clone();
                if cards.is_empty() {
                    outcome = outcome.with_execution_fact(ExecutionFact::EmptyOptionalDiscard);
                }
                outcome.value = crate::effect::OutcomeValue::Count(cards.len() as i64);
                if let Some(primary) = outcome.instruction_result.as_mut() {
                    primary.value = outcome.value.clone();
                }
                output.project_aggregate(outcome)
            }
        } else {
            output
        };
        if let Some(event)=receipt_event {let outcome=output.outcome.clone().with_event(event);output.project_aggregate(outcome)} else {output}
    })
}

impl CostExecutableEffect for MayEffect {
    fn execute_payment_with_outputs(
        &self,
        game: &mut GameState,
        ctx: &mut ExecutionContext,
    ) -> Result<crate::effects::CompletedEffectOutputs, ExecutionError> {
        execute_may_with_outputs(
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
        let effects = crate::effects::canonical_cost_children(&self.effects)?;
        let mut replacement = self.clone();
        replacement.effects = effects;
        Some(crate::effect::Effect::new(replacement))
    }

    fn can_execute_as_cost(
        &self,
        _game: &GameState,
        _source: ObjectId,
        _controller: PlayerId,
    ) -> Result<(), CostValidationError> {
        Ok(())
    }
}

impl MayEffect {
    /// Some parsed patterns compile to "may (if condition, do X)" where the
    /// condition is a strict gate (no else branch). If the gate is false, skip
    /// prompting entirely so UI doesn't offer an option that cannot do anything.
    fn leading_mill_exceeds_library(&self, game: &GameState, ctx: &ExecutionContext) -> bool {
        let Some(mill) = self.effects.first().and_then(|effect| {
            let mut effect = effect;
            while let Some(child) = effect.transparent_child_effect() {
                effect = child;
            }
            effect.downcast_ref::<crate::effects::MillEffect>()
        }) else {
            return false;
        };
        let Ok(player) = crate::effects::helpers::resolve_player_filter(game, &mill.player, ctx)
        else {
            return false;
        };
        let Ok(count) = resolve_value(game, &mill.count, ctx) else {
            return false;
        };
        game.player(player)
            .is_some_and(|player| (player.library.len() as i64) < count.max(0) as i64)
    }

    fn should_auto_decline_without_prompt(
        &self,
        game: &GameState,
        ctx: &mut ExecutionContext,
    ) -> Result<bool, ExecutionError> {
        // CR 307.5: nobody has priority during resolution. An instruction
        // to cast now cannot override an "only as a sorcery" restriction.
        // A "play" instruction may still allow a land.
        if let [effect] = self.effects.as_slice()
            && let Some(cast) = effect.downcast_ref::<crate::effects::CastTaggedEffect>()
            && !cast.allow_land
            && !game.effect_store.cant_effects.cast_spells_only_as_sorcery.is_empty()
        {
            let caster = crate::effects::helpers::resolve_player_filter_as_chooser(
                game, &cast.player, ctx,
            )?;
            if game.effect_store.cant_effects.cast_spells_only_as_sorcery.contains(&caster) {
                return Ok(true);
            }
        }
        // A single optional control transfer requires both a legal
        // recipient and a legal permanent before offering the choice.
        if !ctx.all_targets_legal
            && let [recipient, transfer] = self.effects.as_slice()
            && recipient.downcast_ref::<crate::effects::TargetOnlyEffect>().is_some()
        {
            let mut action = transfer;
            while let Some(inner) = action.transparent_child_effect() {
                action = inner;
            }
            if let Some(change) = action.downcast_ref::<crate::effects::ApplyContinuousEffect>()
                && change.target_spec.as_ref().is_some_and(|target| target.is_target())
                && matches!(change.runtime_modifications.as_slice(), [
                    crate::effects::RuntimeModification::ChangeControllerToPlayer(PlayerFilter::Target(_))
                ])
            {
                return Ok(true);
            }
        }
        // "You may copy that spell. The copy targets this permanent."
        // The fixed recipient must be legal before creating the copy.
        if let [first, second] = self.effects.as_slice()
            && let Some(retarget) = second.downcast_ref::<crate::effects::RetargetStackObjectEffect>()
            && matches!(&retarget.mode, crate::effects::RetargetMode::AllToFixed(crate::target::ChooseSpec::Source))
        {
            let mut action = first;
            while let Some(child) = action.transparent_child_effect() {
                action = child;
            }
            if let Some(copy) = action.downcast_ref::<crate::effects::CopySpellEffect>()
                && let crate::target::ChooseSpec::Tagged(tag) = copy.target.base()
                && let Some(spell) = ctx.get_tagged(tag)
                && let Some(entry) = game.stack.iter().find(|entry| entry.object_id == spell.object_id)
                    .or_else(|| game.turn_store.cast_spell_lki.get(&spell.object_id).map(|saved| &saved.1))
            {
                let copier = crate::effects::helpers::resolve_player_filter(game, &copy.copier, ctx)?;
                let fixed = crate::game_state::Target::Object(ctx.source);
                if entry.target_assignments.iter().any(|assignment| {
                    !assignment.range.is_empty() && !crate::targeting::compute_legal_targets_with_tagged_objects(
                        game, &assignment.spec, copier, Some(entry.object_id), Some(&entry.tagged_objects)
                    ).contains(&fixed)
                }) {
                    return Ok(true);
                }
            }
        }
        if let [only] = self.effects.as_slice() {
            let mut action = only;
            while let Some(child) = action.transparent_child_effect() {
                action = child;
            }
            if let Some(ret) = action.downcast_ref::<crate::effects::ReturnToHandEffect>()
                && let crate::target::ChooseSpec::WithCount(inner, count) = ret.spec.unhinted()
                && let crate::target::ChooseSpec::Object(filter) = inner.as_ref()
                && count.min > 0
            {
                let all = crate::target::ChooseSpec::All(filter.clone());
                if crate::effects::helpers::resolve_objects_from_spec(game, &all, ctx)?.len() < count.min {
                    return Ok(true);
                }
            }
        }
        // "You may pay ... and exile it" is one optional payment. A
        // required card must still be the incarnation left by the event
        // before the player can spend the mana (CR 118.12, 400.7).
        if let [only] = self.effects.as_slice()
            && let Some(sequence) = only.downcast_ref::<crate::effects::SequenceEffect>()
            && sequence.surface == ironsmith_core::SequenceSurface::Coordinated
            && let [mana, movement] = sequence.effects.as_slice()
            && mana.downcast_ref::<crate::effects::PayManaEffect>().is_some()
            && let Some(exile) = movement.downcast_ref::<crate::effects::ExileEffect>()
            && let crate::target::ChooseSpec::Tagged(tag) = exile.spec.base()
            && tag.as_str() == "triggering"
            && let Some(event) = ctx.triggering_event.as_ref()
                .and_then(|event| event.downcast::<crate::events::ZoneChangeEvent>())
            && !ctx.get_tagged_all(tag).into_iter().flatten().any(|snapshot| {
                crate::effects::helpers::resolve_tagged_object_id(game, ctx, snapshot)
                    .is_some_and(|id| game.find_object_by_stable_id(snapshot.stable_id) == Some(id)
                        && game.object(id).is_some_and(|object| object.zone == event.to))
            })
        {
            return Ok(true);
        }
        if self.pay_as_cost {
            let cost = crate::costs::Cost::try_effects(optional_cost_components(&self.effects)).map_err(ExecutionError::InternalError)?;
            let payer = match self.decider.as_ref() {
                Some(filter) => crate::effects::helpers::resolve_player_filter_as_chooser(game, filter, ctx)?,
                None => ctx.controller,
            };
            let possible = if matches!(cost.kind(), ironsmith_core::TotalCostKind::All(parts) if parts.len() > 1) {
                crate::special_actions::can_potentially_pay_total_cost_in_context_with_view(
                    game, payer, ctx.source, &cost, crate::costs::PaymentReason::Effect, ctx,
                    &crate::derived_view::DerivedGameView::new(game),
                )
            } else {
                crate::special_actions::can_pay_non_mana_parts_of_cost_in_context(
                    game, payer, ctx.source, &cost, crate::costs::PaymentReason::Effect, ctx,
                )
            };
            if crate::costs::acknowledged_total_cost(possible)?.is_none() { return Ok(true); }
        }
        // A coordinated exile is one choice. Check public, fixed groups
        // before moving even the first object (which can be the spell itself).
        if let Some(sequence) = self.effects.first().and_then(|e| e.downcast_ref::<super::SequenceEffect>())
            && sequence.surface == ironsmith_core::SequenceSurface::Coordinated
        {
            for mut effect in &sequence.effects {
                while let Some(child) = effect.transparent_child_effect() {
                    effect = child;
                }
                if let Some(exile) = effect.downcast_ref::<crate::effects::ExileEffect>()
                    && let crate::target::ChooseSpec::WithCount(inner, count) = &exile.spec
                    && count.min > 0
                    && let crate::target::ChooseSpec::Object(filter) = inner.as_ref()
                    && filter.zone == Some(crate::zone::Zone::Graveyard)
                {
                    let all = crate::target::ChooseSpec::All(filter.clone());
                    if crate::effects::helpers::resolve_objects_from_spec(game, &all, ctx)?.len() < count.min {
                        return Ok(true);
                    }
                }
            }
        }
        // A fixed movement of several cards is a single choice. Replacing
        // their destination cannot make the same card available twice.
        if let Some(movement) = self.effects.first().and_then(|effect| {
            let mut effect = effect;
            while let Some(child) = effect.transparent_child_effect() {
                effect = child;
            }
            effect.downcast_ref::<crate::effects::MoveToZoneEffect>()
        }) && let crate::target::ChooseSpec::WithCount(inner, count) = &movement.target
            && count.min > 0
            && let crate::target::ChooseSpec::Object(filter) = inner.as_ref()
            && matches!(filter.zone, Some(crate::zone::Zone::Exile | crate::zone::Zone::Graveyard))
        {
            let all = crate::target::ChooseSpec::All(filter.clone());
            if crate::effects::helpers::resolve_objects_from_spec(game, &all, ctx)?.len() < count.min {
                return Ok(true);
            }
        }
        // A fixed optional discard must be possible in full before accepting
        // the offer. Accepting with an empty hand must not suppress an
        // attached "if they don't" consequence via the Accepted receipt.
        if let Some(discard) = self.effects.first().and_then(|effect| {
            let mut effect = effect;
            while let Some(child) = effect.transparent_child_effect() {
                effect = child;
            }
            effect.downcast_ref::<crate::effects::DiscardEffect>()
        }) && !discard.any_number {
            let player = crate::effects::helpers::resolve_player_filter(game, &discard.player, ctx)?;
            let mut payment = discard.clone();
            payment.player = PlayerFilter::Specific(player);
            if matches!(payment.check_cost_with_context(game, ctx,
                crate::costs::PaymentReason::Effect, false),
                Err(CostValidationError::NotEnoughCards)) {
                return Ok(true);
            }
        }

        if let Some(put) = self.effects.first().and_then(|effect| {
            let mut effect = effect;
            while let Some(child) = effect.transparent_child_effect() {
                effect = child;
            }
            effect.downcast_ref::<crate::effects::PutCountersEffect>()
        }) && put.completion_action == Some(crate::events::KeywordActionKind::Blight)
        {
            return Ok(crate::effects::CostExecutableEffect::can_execute_as_cost(
                put,
                game,
                ctx.source,
                ctx.controller,
            )
            .is_err());
        }
        if let Some(evidence) = self.effects.first().and_then(|effect| {
            let mut effect = effect;
            while let Some(child) = effect.transparent_child_effect() {
                effect = child;
            }
            effect.downcast_ref::<crate::effects::CollectEvidenceEffect>()
        }) {
            let required = super::collect_evidence::evidence_requirement(evidence, game, ctx)?;
            return Ok(
                super::collect_evidence::evidence_capacity(game, ctx.controller, None) < required,
            );
        }
        // CR 121.2b/121.3: a player can't choose to draw cards when a draw
        // prohibition makes drawing all of them impossible.
        if let Some(draw) = self.effects.first().and_then(|effect| {
            let mut effect = effect;
            while let Some(child) = effect.transparent_child_effect() {
                effect = child;
            }
            effect.downcast_ref::<crate::effects::DrawCardsEffect>()
        }) && let Ok(player) = crate::effects::helpers::resolve_player_filter(game, &draw.player, ctx)
            && let Ok(count) = resolve_value(game, &draw.count, ctx)
            && count > 0
        {
            if !game.can_draw(player) {
                return Ok(true);
            }
            if !game.can_draw_extra_cards(player) {
                let has_drawn = game
                    .turn_store
                    .turn_history
                    .has_drawn_cards_this_turn(player)
                    .unwrap_or(false);
                if count > 1 || has_drawn {
                    return Ok(true);
                }
            }
        }
        // CR 701.26a: only an untapped permanent can become tapped. "They may
        // tap that permanent. If they don't, ..." (Charismatic Conqueror)
        // offers nothing once the permanent is tapped or gone, so the player
        // doesn't tap it and the consequence follows.
        if let [only] = self.effects.as_slice() {
            let mut effect = only;
            while let Some(child) = effect.transparent_child_effect() {
                effect = child;
            }
            if let Some(tap) = effect.downcast_ref::<crate::effects::TapEffect>()
                && !tap.target.is_target()
            {
                use crate::filter::ObjectFilterExt as _;
                let untapped_on_battlefield = |id: ObjectId| {
                    game.object(id).is_some_and(|object| {
                        object.zone == crate::zone::Zone::Battlefield && !game.is_tapped(id)
                    })
                };
                let available = match tap.target.base() {
                    crate::target::ChooseSpec::All(filter) => {
                        let filter_ctx = ctx.filter_context(game);
                        Some(game.battlefield.iter().any(|id| {
                            untapped_on_battlefield(*id)
                                && game
                                    .object(*id)
                                    .is_some_and(|object| filter.matches(object, &filter_ctx, game))
                        }))
                    }
                    crate::target::ChooseSpec::Tagged(tag) => ctx.get_tagged_all(tag.as_str()).map(|snapshots| {
                        snapshots.iter().any(|snapshot| {
                            game.find_object_by_stable_id(snapshot.stable_id)
                                .is_some_and(untapped_on_battlefield)
                        })
                    }),
                    crate::target::ChooseSpec::Source => Some(untapped_on_battlefield(ctx.source)),
                    _ => None,
                };
                if available == Some(false) {
                    return Ok(true);
                }
            }
        }

        if self.effects.len() != 1 {
            return Ok(false);
        }

        if let Some(pay_life) = self.effects[0].downcast_ref::<crate::effects::PayLifeEffect>() {
            let player = resolve_player_from_spec(game, &pay_life.player, ctx)?;
            let Some(amount) = crate::effects::helpers::resolve_payment_amount(game, &pay_life.amount, ctx)? else {
                return Ok(true);
            };
            return Ok(!game.can_pay_life_with_reason(
                player,
                amount,
                crate::costs::PaymentReason::Effect,
            ));
        }

        let Some(conditional) = self.effects[0].downcast_ref::<crate::effects::ConditionalEffect>()
        else {
            return Ok(false);
        };

        if !conditional.if_false.is_empty() {
            return Ok(false);
        }

        // Don't suppress the choice based on the card's off-stack face.
        // The cast itself enforces this same restriction on the proposal.
        if let Some(cast) = super::conditional::spell_qualified_cast(conditional)
            && let Some(filter) = cast.required_spell
            && let Some(snapshot) = ctx.get_tagged(&cast.tag)
            && let Some(id) = crate::effects::helpers::resolve_tagged_object_id(game, ctx, snapshot)
            && let Some(card) = game.object(id)
        {
            let filter_ctx = ctx.filter_context(game);
            let caster = crate::effects::helpers::resolve_player_filter(game, &cast.player, ctx)?;
            let qualifies = |face: &crate::object::Object| {
                if face.is_land() {
                    return Ok(false);
                }
                crate::decision::proposed_spell_matches_requirement(
                    game, caster, face, &filter, &filter_ctx,
                )
            };
            if let Some(other) = crate::decision::spell_view_for_split_other_half_cast(game, card)
                && qualifies(&other)?
            {
                return Ok(false);
            }
            return Ok(!qualifies(card.projected_front_half().as_ref().unwrap_or(card))?);
        }

        let condition_met = crate::condition_eval::evaluate_condition_resolution(
            game,
            &conditional.condition,
            ctx,
        )?;
        Ok(!condition_met)
    }
}

#[cfg(test)]
mod tests {
    use crate::effects::TargetingCapability as _;
    use super::*;
    use crate::card::PowerToughness;
    use crate::cards::tokens::lander_token_definition;
    use crate::effect::{Condition, ExecutionFact};
    use crate::effect::{EffectId, EffectPredicate};
    use crate::effects::{ExecutionContext, execute_effect};
    use crate::ids::{CardId, PlayerId};
    use crate::object::CounterType;
    use crate::target::{ChooseSpec, PlayerFilter};
    use crate::types::CardType;
    use crate::zone::Zone;

    fn setup_game() -> GameState {
        crate::tests::test_helpers::setup_two_player_game()
    }

    #[test]
    fn explicit_optional_payer_does_not_charge_the_trigger_context_player() {
        let mut game = setup_game();
        let alice = PlayerId::from_index(0);
        let bob = PlayerId::from_index(1);
        let source = game.create_object_from_definition(
            &source_creature_definition(), alice, Zone::Battlefield,
        );
        game.player_mut(alice).unwrap().mana_pool.colorless = 3;
        let mut decision_maker = crate::decision::SelectFirstDecisionMaker;
        let mut ctx = ExecutionContext::new(source, alice, &mut decision_maker);
        ctx.iteration.iterated_player = Some(bob);
        let mut optional = MayEffect::new_for_player(vec![Effect::new(crate::effects::PayManaEffect::new(
            crate::mana::ManaCost::from_pips(vec![vec![crate::mana::ManaSymbol::Generic(3)]]),
            ChooseSpec::Player(PlayerFilter::You),
        ))], PlayerFilter::You);
        optional.pay_as_cost = true;
        let outcome = execute_effect(&mut game, &Effect::new(optional), &mut ctx).unwrap();
        assert!(outcome.status.is_success());
        assert_eq!(game.player(alice).unwrap().mana_pool.total(), 0);
        assert_eq!(game.player(bob).unwrap().mana_pool.total(), 0);
        assert_eq!(ctx.iteration.iterated_player, Some(bob));
    }

    fn source_creature_definition() -> crate::cards::CardDefinition {
        crate::cards::CardDefinitionBuilder::new(CardId::new(), "Terrapact Source")
            .card_types(vec![CardType::Creature])
            .power_toughness(PowerToughness::fixed(2, 2))
            .build()
    }

    fn terrapact_style_effects(fallback: crate::decision::FallbackStrategy) -> Vec<Effect> {
        vec![
            Effect::with_id(
                0,
                Effect::new(
                    MayEffect::new_for_player(
                        vec![Effect::create_tokens(lander_token_definition(), 2)],
                        PlayerFilter::target_opponent(),
                    )
                    .with_fallback(fallback),
                ),
            ),
            Effect::if_then(
                EffectId(0),
                EffectPredicate::DidNotHappen,
                vec![Effect::put_counters_on_source(
                    CounterType::PlusOnePlusOne,
                    2,
                )],
            ),
        ]
    }

    fn count_lander_tokens(game: &GameState, controller: PlayerId) -> usize {
        game.battlefield
            .iter()
            .filter(|&&id| {
                game.object(id).is_some_and(|obj| {
                    matches!(obj.kind, crate::object::ObjectKind::Token)
                        && obj.name == "Lander Token"
                        && game.controller_of(obj) == controller
                })
            })
            .count()
    }

    #[test]
    fn test_may_auto_decline_without_decision_maker() {
        let mut game = setup_game();
        let alice = PlayerId::from_index(0);
        let source = game.new_object_id();
        // Use AutoPassDecisionMaker which declines boolean choices
        let mut dm = crate::decision::AutoPassDecisionMaker;
        let mut ctx = ExecutionContext::new_default(source, alice).with_decision_maker(&mut dm);

        let initial_life = game.player(alice).unwrap().life;

        let effect = MayEffect::new(vec![Effect::gain_life(5)]);
        let result = effect.execute(&mut game, &mut ctx).unwrap();

        assert_eq!(result.status, crate::effect::OutcomeStatus::Declined);
        // Life should not have changed
        assert_eq!(game.player(alice).unwrap().life, initial_life);
    }

    #[test]
    fn test_may_clone_box() {
        let effect = MayEffect::new(vec![Effect::gain_life(1)]);
        let cloned = effect.clone_box();
        assert!(format!("{:?}", cloned).contains("MayEffect"));
    }

    #[test]
    fn test_may_with_multiple_effects() {
        let mut game = setup_game();
        let alice = PlayerId::from_index(0);
        let source = game.new_object_id();
        // Use AutoPassDecisionMaker which declines boolean choices
        let mut dm = crate::decision::AutoPassDecisionMaker;
        let mut ctx = ExecutionContext::new_default(source, alice).with_decision_maker(&mut dm);

        // Create a May with multiple effects
        let effect = MayEffect::new(vec![Effect::gain_life(2), Effect::lose_life(1)]);
        let result = effect.execute(&mut game, &mut ctx).unwrap();

        // With AutoPassDecisionMaker, should decline
        assert_eq!(result.status, crate::effect::OutcomeStatus::Declined);
    }

    #[test]
    fn test_may_single_convenience() {
        let effect = MayEffect::single(Effect::gain_life(1));
        assert_eq!(effect.effects.len(), 1);
    }

    #[test]
    fn test_may_for_specific_player_constructor() {
        let effect =
            MayEffect::new_for_player(vec![Effect::draw(1)], PlayerFilter::target_player());
        assert!(matches!(effect.decider, Some(PlayerFilter::Target(_))));
    }

    #[test]
    fn may_forwards_inner_target_spec() {
        let effect = MayEffect::new(vec![Effect::counter(ChooseSpec::target_spell())]);

        assert!(effect.get_target_spec().is_some());
        assert_eq!(effect.target_description(), "spell to counter");
    }

    #[derive(Default)]
    struct PanicOnBooleanDecisionMaker;

    impl crate::decision::DecisionMaker for PanicOnBooleanDecisionMaker {
        fn decide_boolean(
            &mut self,
            _game: &GameState,
            _ctx: &crate::decisions::context::BooleanContext,
        ) -> bool {
            panic!("boolean prompt should be skipped for false guarded condition");
        }
    }

    #[test]
    fn may_skips_prompt_for_single_guarded_conditional_when_false() {
        let mut game = setup_game();
        let alice = PlayerId::from_index(0);
        let source = game.new_object_id();
        let mut dm = PanicOnBooleanDecisionMaker;
        let mut ctx = ExecutionContext::new_default(source, alice).with_decision_maker(&mut dm);
        let initial_life = game.player(alice).expect("alice should exist").life;

        let guarded = Effect::new(crate::effects::ConditionalEffect::if_only(
            Condition::LifeTotalOrLess(0),
            vec![Effect::gain_life(5)],
        ));
        let effect = MayEffect::new(vec![guarded]);

        let result = effect
            .execute(&mut game, &mut ctx)
            .expect("effect should execute");

        assert_eq!(result.status, crate::effect::OutcomeStatus::Declined);
        assert_eq!(
            game.player(alice).expect("alice should exist").life,
            initial_life
        );
    }

    fn create_battlefield_creature(
        game: &mut GameState,
        name: &str,
        controller: PlayerId,
    ) -> crate::ids::ObjectId {
        let definition = crate::cards::CardDefinitionBuilder::new(CardId::new(), name)
            .card_types(vec![CardType::Creature])
            .power_toughness(PowerToughness::fixed(2, 2))
            .build();
        game.create_object_from_definition(&definition, controller, Zone::Battlefield)
    }

    fn sacrifice_two_effects(chooser: PlayerFilter) -> Vec<Effect> {
        let mut chosen = crate::filter::ObjectFilter::creature();
        chosen.controller = Some(chooser.clone());
        let mut sacrificed = crate::filter::ObjectFilter::creature();
        sacrificed
            .tagged_constraints
            .push(crate::filter::TaggedObjectConstraint {
                tag: crate::TagKey::from("sacrificed_0"),
                relation: crate::filter::TaggedOpbjectRelation::IsTaggedObject,
            });
        vec![
            Effect::choose_objects(chosen, 2, chooser.clone(), "sacrificed_0"),
            Effect::sacrifice_player(sacrificed, 2, chooser),
        ]
    }

    /// "Any player may sacrifice two creatures of their choice" (Prowling
    /// Pangolin): a player who controls only one creature can't sacrifice two,
    /// so the option is never offered to them.
    #[test]
    fn may_sacrifice_two_is_not_offered_when_only_one_creature_is_available() {
        let mut game = setup_game();
        let alice = PlayerId::from_index(0);
        let source = game.new_object_id();
        let lone_creature = create_battlefield_creature(&mut game, "Lone Bear", alice);

        let mut dm = PanicOnBooleanDecisionMaker;
        let mut ctx = ExecutionContext::new_default(source, alice).with_decision_maker(&mut dm);

        let effect = MayEffect::new(sacrifice_two_effects(PlayerFilter::You))
            .with_fallback(FallbackStrategy::Accept);
        let result = effect
            .execute(&mut game, &mut ctx)
            .expect("effect should execute");

        assert_eq!(result.status, crate::effect::OutcomeStatus::Declined);
        assert!(
            !result.execution_facts().contains(&ExecutionFact::Accepted),
            "an unperformable optional action must not count as taken"
        );
        assert!(
            game.battlefield.contains(&lone_creature),
            "the lone creature must not be sacrificed"
        );
    }

    #[test]
    fn may_sacrifice_two_is_offered_when_two_creatures_are_available() {
        let mut game = setup_game();
        let alice = PlayerId::from_index(0);
        let source = game.new_object_id();
        let first = create_battlefield_creature(&mut game, "Bear One", alice);
        let second = create_battlefield_creature(&mut game, "Bear Two", alice);

        let mut ctx = ExecutionContext::new_default(source, alice);

        let effect = MayEffect::new(sacrifice_two_effects(PlayerFilter::You))
            .with_fallback(FallbackStrategy::Accept);
        let result = effect
            .execute(&mut game, &mut ctx)
            .expect("effect should execute");

        assert!(result.execution_facts().contains(&ExecutionFact::Accepted));
        assert!(!game.battlefield.contains(&first));
        assert!(!game.battlefield.contains(&second));
    }

    /// The whole card: "any player may sacrifice two creatures of their choice.
    /// If a player does, sacrifice this creature." The controller, holding one
    /// creature, is skipped rather than allowed to half-pay, so the offer
    /// passes on to the next player in turn order.
    #[test]
    fn any_player_may_sacrifice_two_skips_players_who_control_only_one() {
        let mut game = setup_game();
        let alice = PlayerId::from_index(0);
        let bob = PlayerId::from_index(1);
        let source = game.new_object_id();
        let alice_creature = create_battlefield_creature(&mut game, "Alice Bear", alice);
        let bob_first = create_battlefield_creature(&mut game, "Bob Bear One", bob);
        let bob_second = create_battlefield_creature(&mut game, "Bob Bear Two", bob);

        let mut ctx = ExecutionContext::new_default(source, alice);

        let each_player = Effect::new(
            super::super::ForPlayersEffect::new_starting_with_controller(
                PlayerFilter::Any,
                vec![Effect::new(
                    MayEffect::new_for_player(
                        sacrifice_two_effects(PlayerFilter::IteratedPlayer),
                        PlayerFilter::IteratedPlayer,
                    )
                    .with_fallback(FallbackStrategy::Accept),
                )],
            )
            .stop_after_first_happened(),
        );

        execute_effect(&mut game, &each_player, &mut ctx).expect("effect should resolve");

        assert!(
            game.battlefield.contains(&alice_creature),
            "a player controlling one creature can't sacrifice two"
        );
        assert!(!game.battlefield.contains(&bob_first));
        assert!(!game.battlefield.contains(&bob_second));
    }

    #[test]
    fn may_acceptance_emits_execution_fact() {
        let mut game = setup_game();
        let alice = PlayerId::from_index(0);
        let source = game.new_object_id();
        let mut ctx = ExecutionContext::new_default(source, alice);

        let effect =
            MayEffect::new(vec![Effect::gain_life(1)]).with_fallback(FallbackStrategy::Accept);
        let result = effect
            .execute(&mut game, &mut ctx)
            .expect("effect should execute");

        assert!(result.execution_facts().contains(&ExecutionFact::Accepted));
    }

    #[test]
    fn terrapact_style_choice_creates_landers_when_accepted() {
        let mut game = setup_game();
        let alice = PlayerId::from_index(0);
        let bob = PlayerId::from_index(1);
        let source = game.create_object_from_definition(
            &source_creature_definition(),
            alice,
            Zone::Battlefield,
        );
        let mut ctx = ExecutionContext::new_default(source, alice)
            .with_targets(vec![crate::effects::ResolvedTarget::Player(bob)]);

        for effect in terrapact_style_effects(crate::decision::FallbackStrategy::Accept) {
            execute_effect(&mut game, &effect, &mut ctx).expect("effect should resolve");
        }

        assert_eq!(count_lander_tokens(&game, alice), 2);
        assert_eq!(game.counter_count(source, CounterType::PlusOnePlusOne), 0);
    }
}
