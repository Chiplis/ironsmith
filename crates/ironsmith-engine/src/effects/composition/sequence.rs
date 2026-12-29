//! Sequence effect implementation.
//!
//! Runs a list of effects in order and exposes the terminal outcome.

use crate::effects::PreparedActionCapability as _;
use crate::effect::{Effect, EffectOutcome};
use crate::effects::{CostExecutableEffect, CostValidationError, EffectExecutor, ForPlayersEffect};
use crate::effects::{ExecutionContext, ExecutionError, rebase_target_scope};
use crate::game_state::GameState;

/// Failure policy belongs to the authored program, not the child action owner.
#[derive(Clone, Copy)]
enum ProgramFailurePolicy {
    Continue,
    Stop,
}

/// An ordered program retains its selected instruction and acknowledged child
/// packets. Its scope belongs to the caller; it never rebases targets or groups
/// unrelated programs merely because their instruction positions match.
pub(crate) struct OrderedProgramCursor<'effects> {
    effects: std::borrow::Cow<'effects, [Effect]>,
    next: usize,
    selected: Option<usize>,
    children: Vec<crate::effects::CompletedEffectOutputs>,
    failure_policy: ProgramFailurePolicy,
    skip_pending_entry: bool,
    stopped: bool,
    observe_replacements: bool,
}

impl std::fmt::Debug for OrderedProgramCursor<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("OrderedProgramCursor")
            .field("next", &self.next)
            .field("selected", &self.selected)
            .field("stopped", &self.stopped)
            .finish_non_exhaustive()
    }
}

impl<'effects> OrderedProgramCursor<'effects> {
    fn new(
        effects: std::borrow::Cow<'effects, [Effect]>,
        failure_policy: ProgramFailurePolicy,
        skip_pending_entry: bool,
    ) -> Self {
        Self {
            effects,
            next: 0,
            selected: None,
            children: Vec::new(),
            failure_policy,
            skip_pending_entry,
            stopped: false,
            observe_replacements: false,
        }
    }

    pub(crate) fn replacement(effects: std::borrow::Cow<'effects, [Effect]>) -> Self {
        let mut cursor = Self::new(effects, ProgramFailurePolicy::Continue, false);
        cursor.observe_replacements = true;
        cursor
    }

    fn select_effect(&mut self, ctx: &ExecutionContext) -> Result<Option<&Effect>, ExecutionError> {
        if self.selected.is_some() {
            return Err(ExecutionError::InternalError(
                "ordered program selected another instruction before acknowledgement".into(),
            ));
        }
        if self.stopped
            || ctx.resolution_stopped()
            || (self.skip_pending_entry && ctx.decision_maker.awaiting_choice())
        {
            return Ok(None);
        }
        let Some(effect) = self.effects.get(self.next) else {
            return Ok(None);
        };
        self.selected = Some(self.next);
        self.next += 1;
        Ok(Some(effect))
    }

    fn into_children(self) -> Vec<crate::effects::CompletedEffectOutputs> {
        self.children
    }

    fn completed(self, pending: bool) -> crate::effects::CompletedEffectOutputs {
        let mut outputs = if self.observe_replacements {
            let children = self.children;
            let aggregate =
                EffectOutcome::aggregate(children.iter().map(|outputs| outputs.outcome.clone()));
            let mut outputs =
                crate::effects::CompletedEffectOutputs::aggregate_only(EffectOutcome::resolved());
            for child in children {
                outputs.retain_owned_child(child);
            }
            outputs.project_aggregate(aggregate)
        } else {
            crate::effects::CompletedEffectOutputs::from_children(
                self.children,
                EffectOutcome::aggregate,
            )
        };
        if pending {
            outputs.projections_complete = false;
        }
        outputs
    }
}

impl crate::effects::ActionProgramCursor for OrderedProgramCursor<'_> {
    fn next_action(
        &mut self,
        game: &mut GameState,
        ctx: &mut ExecutionContext,
    ) -> Result<Option<crate::effects::ProgramAction>, ExecutionError> {
        // Only the owned declaration crosses a staged boundary. Synchronous
        // execution below borrows the actual definition instead of cloning it.
        // Empty identity explicitly provides no shared-action grouping proof.
        let choice = crate::runtime_display::effect_sentences::choices::active_choice(
            game, ctx, &self.effects, self.next, None,
        );
        Ok(self
            .select_effect(ctx)?
            .cloned()
            .map(|effect| {
                let mut action = crate::effects::ProgramAction::new(effect);
                action.scope.active_choice = choice;
                action
            }))
    }

    fn select_execution_instruction(
        &mut self,
        game: &mut GameState,
        ctx: &mut ExecutionContext,
    ) -> Result<crate::effects::ProgramInstructionSelection<'_>, ExecutionError> {
        let dispatch_while_pending = !self.skip_pending_entry;
        let choice = crate::runtime_display::effect_sentences::choices::active_choice(
            game, ctx, &self.effects, self.next, None,
        );
        let instruction = self.select_effect(ctx)?;
        Ok(crate::effects::ProgramInstructionSelection::borrowed(
            instruction,
            choice,
            dispatch_while_pending,
        ))
    }
    fn accept_action(
        &mut self,
        outputs: crate::effects::CompletedEffectOutputs,
    ) -> Result<(), ExecutionError> {
        self.selected.take().ok_or_else(|| {
            ExecutionError::InternalError(
                "ordered program acknowledged an instruction it did not select".into(),
            )
        })?;
        let failed = outputs.outcome.status.is_failure();
        self.children.push(outputs);
        if failed && matches!(self.failure_policy, ProgramFailurePolicy::Stop) {
            self.stopped = true;
        }
        Ok(())
    }
    fn accept_action_with_context(
        &mut self,
        game: &mut GameState,
        ctx: &mut ExecutionContext,
        outputs: crate::effects::CompletedEffectOutputs,
    ) -> Result<(), ExecutionError> {
        self.accept_action(outputs)?;
        // Qualification still peeks at the next authored definition after a
        // failed child. Pending input skips it; future operands stay unevaluated.
        if self.observe_replacements && !ctx.decision_maker.awaiting_choice() {
            crate::effects::runtime::capture_triggers_before_added_program(
                game,
                ctx,
                self.effects.get(self.next),
                self.children
                    .iter_mut()
                    .flat_map(|outputs| outputs.outcome.events.iter_mut()),
            )?;
        }
        Ok(())
    }

    fn ends_action_unit(&self) -> bool {
        true
    }

    fn finish(self: Box<Self>) -> Result<crate::effects::ProgramCompletion, ExecutionError> {
        if self.selected.is_some() || (!self.stopped && self.next < self.effects.len()) {
            return Err(ExecutionError::InternalError(
                "ordered program finished before its selected instructions completed".into(),
            ));
        }
        Ok(crate::effects::ProgramCompletion::new(
            (*self).completed(false),
        ))
    }

    fn finish_pending(
        self: Box<Self>,
    ) -> Result<crate::effects::CompletedEffectOutputs, ExecutionError> {
        Ok((*self).completed(true))
    }

    fn finish_stopped(
        self: Box<Self>,
        _game: &mut GameState,
        _ctx: &mut ExecutionContext,
    ) -> Result<crate::effects::ProgramCompletion, ExecutionError> {
        Ok(crate::effects::ProgramCompletion::new(
            (*self).completed(false),
        ))
    }
}

/// Own the ordered child execution once. Callers retain their target/context,
/// aggregate and transaction contracts; each child keeps its action identity.
fn execute_program_children_with_outputs(
    game: &mut GameState,
    ctx: &mut ExecutionContext,
    effects: &[Effect],
    failure_policy: ProgramFailurePolicy,
    purpose: crate::effects::EffectExecutionPurpose,
) -> Result<Vec<crate::effects::CompletedEffectOutputs>, ExecutionError> {
    execute_ordered_program_cursor_with_outputs(
        game,
        ctx,
        OrderedProgramCursor::new(std::borrow::Cow::Borrowed(effects), failure_policy, true),
        purpose,
    )
}

/// Replacement programs retain their existing pending-entry dispatch contract.
/// Their caller owns per-event observation mode and the final result projection.
pub(crate) fn execute_observed_replacement_cursor_with_outputs<'cursor>(
    game: &mut GameState,
    ctx: &mut ExecutionContext,
    cursor: Box<dyn super::ActionProgramCursor + 'cursor>,
) -> Result<crate::effects::CompletedEffectOutputs, ExecutionError> {
    super::action_program::execute_action_program_with_outputs(
        cursor,
        game,
        ctx,
        crate::effects::EffectExecutionPurpose::Action,
    )
}

fn execute_ordered_program_cursor_with_outputs(
    game: &mut GameState,
    ctx: &mut ExecutionContext,
    mut cursor: OrderedProgramCursor,
    purpose: crate::effects::EffectExecutionPurpose,
) -> Result<Vec<crate::effects::CompletedEffectOutputs>, ExecutionError> {
    // Ordinary Sequence callers own their aggregate and pending-prefix policy.
    // Take actual acknowledged children without invoking a different finalizer.
    super::action_program::run_program_cursor(&mut cursor, game, ctx, purpose)?;
    Ok(cursor.into_children())
}

/// Execute an ordinary ordered program in its caller-owned scope. Authored
/// failures do not stop subsequent instructions; a pending choice always does.
/// The enclosing compound owns rollback and the aggregate result contract.
pub(crate) fn execute_ordered_children_with_outputs(
    game: &mut GameState,
    ctx: &mut ExecutionContext,
    effects: &[Effect],
) -> Result<Vec<crate::effects::CompletedEffectOutputs>, ExecutionError> {
    execute_ordered_children_for_purpose(
        game,
        ctx,
        effects,
        crate::effects::EffectExecutionPurpose::Action,
    )
}

/// Share ordered execution while the caller explicitly chooses payment semantics.
pub(super) fn execute_ordered_children_for_purpose(
    game: &mut GameState,
    ctx: &mut ExecutionContext,
    effects: &[Effect],
    purpose: crate::effects::EffectExecutionPurpose,
) -> Result<Vec<crate::effects::CompletedEffectOutputs>, ExecutionError> {
    execute_program_children_with_outputs(
        game,
        ctx,
        effects,
        ProgramFailurePolicy::Continue,
        purpose,
    )
}

/// Run a checked program in its caller-owned target/context scope. Payment
/// and failure programs stop after the first failed or pending child; ordinary
/// authored SequenceEffect retains its separate target and result contracts.
pub(crate) fn execute_checked_program_with_outputs(
    game: &mut GameState,
    ctx: &mut ExecutionContext,
    effects: &[Effect],
) -> Result<crate::effects::CompletedEffectOutputs, ExecutionError> {
    execute_checked_program_for_purpose(
        game,
        ctx,
        effects,
        crate::effects::EffectExecutionPurpose::Action,
    )
}

pub(super) fn execute_checked_payment_program_with_outputs(
    game: &mut GameState,
    ctx: &mut ExecutionContext,
    effects: &[Effect],
) -> Result<crate::effects::CompletedEffectOutputs, ExecutionError> {
    execute_checked_program_for_purpose(
        game,
        ctx,
        effects,
        crate::effects::EffectExecutionPurpose::Payment,
    )
}

fn execute_checked_program_for_purpose(
    game: &mut GameState,
    ctx: &mut ExecutionContext,
    effects: &[Effect],
    purpose: crate::effects::EffectExecutionPurpose,
) -> Result<crate::effects::CompletedEffectOutputs, ExecutionError> {
    let children = execute_program_children_with_outputs(
        game,
        ctx,
        effects,
        ProgramFailurePolicy::Stop,
        purpose,
    )?;
    Ok(crate::effects::CompletedEffectOutputs::from_children(
        children,
        EffectOutcome::aggregate,
    ))
}

/// Effect that executes multiple effects in sequence.
#[derive(Debug, Clone, PartialEq)]
pub struct SequenceEffect {
    /// Effects to execute in order.
    pub effects: Vec<Effect>,
    /// Whether these effects were printed as one coordinated Oracle clause.
    pub surface: ironsmith_core::SequenceSurface,
    /// Optional authored label on a numeric result-table row.
    pub result_label: Option<String>,
}

impl SequenceEffect {
    /// Create a new SequenceEffect.
    pub fn new(effects: Vec<Effect>) -> Self {
        Self {
            effects,
            surface: ironsmith_core::SequenceSurface::Sequential,
            result_label: None,
        }
    }

    pub fn sentence_leading_then(effects: Vec<Effect>) -> Self {
        Self {
            effects,
            surface: ironsmith_core::SequenceSurface::SentenceLeadingThen,
            result_label: None,
        }
    }

    pub fn comma_then(effects: Vec<Effect>) -> Self {
        Self {
            effects,
            surface: ironsmith_core::SequenceSurface::CommaThen,
            result_label: None,
        }
    }

    pub fn repeated_comma_then(effects: Vec<Effect>) -> Self {
        Self {
            effects,
            surface: ironsmith_core::SequenceSurface::RepeatedCommaThen,
            result_label: None,
        }
    }

    pub fn coordinated(effects: Vec<Effect>) -> Self {
        Self {
            effects,
            surface: ironsmith_core::SequenceSurface::Coordinated,
            result_label: None,
        }
    }

    pub fn coordinated_with_leading_duration(effects: Vec<Effect>) -> Self {
        Self {
            effects,
            surface: ironsmith_core::SequenceSurface::CoordinatedLeadingDuration,
            result_label: None,
        }
    }

    pub fn result_conjunction(effects: Vec<Effect>, leading_duration: bool) -> Self {
        Self {
            effects,
            surface: ironsmith_core::SequenceSurface::ResultConjunction { leading_duration },
            result_label: None,
        }
    }

    pub fn result_labeled(effects: Vec<Effect>, label: impl Into<String>) -> Self {
        Self {
            effects,
            surface: ironsmith_core::SequenceSurface::Sequential,
            result_label: Some(label.into()),
        }
    }

    /// A coordinated scry by the controller and a tagged group is one invitation. Compiled
    /// programs retain separate grammatical subjects for card-text rendering.
    fn coordinated_scry(&self) -> Option<ForPlayersEffect> {
        use crate::effects::{ForEachTaggedPlayerEffect, MayEffect, ScryEffect};
        use crate::target::PlayerFilter;

        let [controller, others] = self.effects.as_slice() else {
            return None;
        };
        if self.surface != ironsmith_core::SequenceSurface::Coordinated {
            return None;
        }
        let controller = controller.downcast_ref::<MayEffect>()?;
        let others = others.downcast_ref::<ForEachTaggedPlayerEffect>()?;
        let [offer] = others.effects.as_slice() else {
            return None;
        };
        let offer = offer.downcast_ref::<MayEffect>()?;
        let ([own], [theirs]) = (controller.effects.as_slice(), offer.effects.as_slice()) else {
            return None;
        };
        let own = own.downcast_ref::<ScryEffect>()?;
        let theirs = theirs.downcast_ref::<ScryEffect>()?;
        if others.require_evidence
            || controller.pay_as_cost
            || offer.pay_as_cost
            || controller.payment_receipt.is_some()
            || offer.payment_receipt.is_some()
            || controller.fallback != offer.fallback
            || !matches!(controller.decider, None | Some(PlayerFilter::You))
            || offer.decider != Some(PlayerFilter::IteratedPlayer)
            || own.player != PlayerFilter::You
            || theirs.player != PlayerFilter::IteratedPlayer
            || own.count != theirs.count
        {
            return None;
        }
        // Everyone participates except noncontrollers outside the captured set.
        let ineligible = PlayerFilter::excluding(
            PlayerFilter::NotYou,
            PlayerFilter::TaggedPlayer(others.tag.clone()),
        );
        Some(ForPlayersEffect::new(
            PlayerFilter::excluding(PlayerFilter::Any, ineligible),
            others.effects.clone(),
        ))
    }

    /// "Create a 1/1 Snake, a 2/2 Wolf, and a 3/3 Elephant token" (Bestial
    /// Menace): one coordinated creation instruction whose tokens are created
    /// and enter simultaneously, so "one or more tokens enter" observers see
    /// one event (CR 111.1, 603.2c; Kambal, Profiteering Mayor).
    fn is_coordinated_token_creation(&self) -> bool {
        matches!(
            self.surface,
            ironsmith_core::SequenceSurface::Coordinated
                | ironsmith_core::SequenceSurface::CoordinatedLeadingDuration
        ) && self.effects.len() >= 2
            && self
                .effects
                .iter()
                .all(super::for_each_object::is_token_creation_instruction)
    }
}

crate::effect_defaults!(SequenceEffect => SequenceEffect;
    ManaProductionCapability, EffectForecast
);

impl crate::effects::EffectStructure for SequenceEffect {
    fn visit_child_effects(&self, visitor: &mut dyn FnMut(&Effect)) {
        for effect in &self.effects {
            visitor(effect);
        }
    }
}

impl crate::effects::TargetingCapability for SequenceEffect {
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

impl crate::effects::CostCapability for SequenceEffect {
    fn references_cost_x(&self) -> bool {
        self.effects.iter().any(|effect| effect.0.references_cost_x())
    }
    fn max_cost_x(&self, game: &GameState, source: crate::ids::ObjectId, controller: crate::ids::PlayerId) -> Option<u32> {
        self.effects.iter().filter(|effect| effect.0.references_cost_x())
            .filter_map(|effect| effect.0.max_cost_x(game, source, controller)).min()
    }
    fn cost_description(&self) -> Option<String> {
        let descriptions = self.effects.iter()
            .map(|effect| effect.0.cost_description())
            .collect::<Option<Vec<_>>>()?;
        (!descriptions.is_empty()).then(|| descriptions.join(", then "))
    }

    fn cost_choice_bindings(&self) -> crate::effects::CostChoiceBindings {
        let mut bindings = crate::effects::CostChoiceBindings::default();
        for effect in &self.effects {
            bindings.append(effect.0.cost_choice_bindings());
        }
        bindings
    }

    fn as_cost_executable(&self) -> Option<&dyn CostExecutableEffect> {
        self.effects
            .iter()
            .all(|effect| effect.0.as_cost_executable().is_some())
            .then_some(self as &dyn CostExecutableEffect)
    }
}

impl crate::effects::PreparedActionCapability for SequenceEffect {
    fn supports_damage_action_cohort(&self) -> bool {
        super::coordinated_damage::is_shared_clause(self)
    }
    fn supports_simultaneous_player_action(&self) -> bool {
        self.supports_damage_action_cohort()
    }
    fn prepare_simultaneous_player_action(
        &self,
        game: &GameState,
        ctx: &mut ExecutionContext,
    ) -> Result<Box<dyn crate::effects::SimultaneousEffectProposal>, ExecutionError> {
        super::coordinated_damage::prepare(self, game, ctx)
    }

    fn supports_prepared_action_program(&self) -> bool {
        // Execute a coordinated creation as a whole so one simultaneous
        // action stays open across its children (see below).
        if self.is_coordinated_token_creation() {
            return false;
        }
        self.effects
            .iter()
            .all(super::action_program::action_program_child_is_prepared)
    }
    fn select_prepared_action_program(
        &self,
        game: &mut GameState,
        ctx: &mut ExecutionContext,
    ) -> Result<Option<Box<dyn crate::effects::ActionProgramCursor>>, ExecutionError> {
        if self.supports_damage_action_cohort() {
            let proposal = self.prepare_simultaneous_player_action(game, ctx)?;
            return Ok(Some(super::action_program::prepared_damage_program_cursor(
                Effect::new(self.clone()),
                proposal,
            )));
        }
        Ok(Some(resolving_sequence_cursor(self, game, ctx)))
    }
}

impl EffectExecutor for SequenceEffect {
    fn supports_replacement_draw_continuation(&self) -> bool {
        self.effects
            .iter()
            .all(crate::effects::replacement::replacement_effect_supported)
    }
    fn prepare_replacement_draw_continuation_with_outputs(
        &self,
        game: &mut GameState,
        ctx: &mut ExecutionContext,
    ) -> Result<
        crate::effects::SimultaneousEffectCommit<crate::effects::CompletedEffectOutputs>,
        ExecutionError,
    > {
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
        execute_sequence_with_outputs(
            self,
            game,
            ctx,
            crate::effects::EffectExecutionPurpose::Action,
        )
    }
}

fn execute_sequence_with_outputs(
    sequence: &SequenceEffect,
    game: &mut GameState,
    ctx: &mut ExecutionContext,
    purpose: crate::effects::EffectExecutionPurpose,
) -> Result<crate::effects::CompletedEffectOutputs, ExecutionError> {
    crate::effects::tokens::execute_resource_transaction_with_pending_value(
        game,
        ctx,
        || crate::effects::CompletedEffectOutputs::aggregate_only(EffectOutcome::count(0)),
        |game, ctx| {
            use crate::effects::zones::{choose_sacrifice_group, sacrifice_choice_pair, sacrifice_selected_objects_with_outputs};
            let body = sequence.effects.as_slice();
            let body = if body.first().is_some_and(|e| e.downcast_ref::<crate::effects::TargetOnlyEffect>().is_some()) {
                &body[1..]
            } else { body };
            if matches!(purpose, crate::effects::EffectExecutionPurpose::Action)
                // "Sacrifices ..., then sacrifices ..." is two actions.
                && sequence.surface.is_coordinated()
                && body.len() == 4
                && let Some(first) = sacrifice_choice_pair(&body[..2])
                && let Some(second) = sacrifice_choice_pair(&body[2..])
                && first.chooser == second.chooser
            {
                let player = crate::effects::helpers::resolve_player_filter(game, &first.chooser, ctx)?;
                let chosen = choose_sacrifice_group(game, ctx, player, first, Some(second), 1)?;
                return sacrifice_selected_objects_with_outputs(game, ctx, &[], &[], chosen);
            }
            let cursor = if matches!(purpose, crate::effects::EffectExecutionPurpose::Action)
                && sequence.supports_damage_action_cohort()
            {
                let proposal = sequence.prepare_simultaneous_player_action(game, ctx)?;
                super::action_program::prepared_damage_program_cursor(
                    Effect::new(sequence.clone()),
                    proposal,
                )
            } else {
                resolving_sequence_cursor(sequence, game, ctx)
            };
            // One exile instruction can have several distinct target
            // clauses. All observers look back to the same pre-exile state.
            let joint_exile = sequence.surface.is_coordinated() && sequence.effects.len() > 1
                && sequence.effects.iter().all(|child| {
                    let leaf = child.downcast_ref::<crate::effects::TaggedEffect>()
                        .map_or(child, |tag| tag.effect.as_ref());
                    leaf.downcast_ref::<crate::effects::ExileEffect>()
                        .is_some_and(|exile| exile.spec.is_target())
                });
            let pinned = joint_exile && crate::effects::helpers::begin_simultaneous_zone_change_lookback(game);
            let opened = matches!(purpose, crate::effects::EffectExecutionPurpose::Action)
                && (sequence.is_coordinated_token_creation() || joint_exile)
                && game.open_simultaneous_action();
            let result =
                super::action_program::execute_action_program_with_outputs(cursor, game, ctx, purpose);
            game.close_simultaneous_action(opened);
            crate::effects::helpers::end_simultaneous_zone_change_lookback(game, pinned);
            result
        },
    )
}

struct SequenceCursor {
    effects: Vec<Effect>,
    coordinated: bool,
    next: usize,
    child_assignments: Option<Vec<crate::game_state::TargetAssignment>>,
    chosen_modes: Option<Vec<usize>>,
    consumed_modal_selection: bool,
    coordinated_target_state: crate::game_loop::CoordinatedTargetState,
    declared_targets: Vec<crate::game_loop::DeclaredTarget>,
    assignment_cursor: usize,
    active_scope: Option<(
        Vec<crate::effects::ResolvedTarget>,
        Vec<crate::game_state::TargetAssignment>,
    )>,
    outputs: crate::effects::CompletedEffectOutputs,
    outcomes: Vec<EffectOutcome>,
    events: Vec<crate::events::RawEvent>,
    facts: Vec<crate::effect::ExecutionFact>,
    unit_ends: Vec<usize>,
}
impl std::fmt::Debug for SequenceCursor {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SequenceCursor")
            .field("next", &self.next)
            .finish_non_exhaustive()
    }
}
// A single coordinated "you and that player each gain ..." instruction
// gives twice the amount in one event if the two players coincide. Keep
// separate instructions and independently targeted clauses separate.
fn shared_recipient_life_gain(
    sequence: &SequenceEffect,
    game: &GameState,
    ctx: &mut ExecutionContext,
) -> Option<SequenceEffect> {
    use crate::effects::{GainLifeEffect, WithIdEffect, helpers::resolve_player_from_spec};
    use crate::target::ChooseSpec;

    let [left, right] = sequence.effects.as_slice() else { return None };
    if !sequence.surface.is_coordinated() {
        return None;
    }
    let wrapper = left.downcast_ref::<WithIdEffect>();
    let a = wrapper.map_or(left, |w| &w.effect).downcast_ref::<GainLifeEffect>()?;
    let b = right.downcast_ref::<GainLifeEffect>()?;
    if a.amount != b.amount || a.player == b.player
        || !matches!(a.player, ChooseSpec::Player(_))
        || !matches!(b.player, ChooseSpec::Player(_))
        || resolve_player_from_spec(game, &a.player, ctx).ok()?
            != resolve_player_from_spec(game, &b.player, ctx).ok()?
    {
        return None;
    }
    let amount = crate::effect::Value::Add(Box::new(a.amount.clone()), Box::new(b.amount.clone()));
    let gain = Effect::gain_life_player(amount, a.player.clone());
    let combined = match wrapper {
        Some(w) => Effect::new(WithIdEffect::new(w.id, gain)),
        None => gain,
    };
    Some(SequenceEffect::new(vec![combined]))
}

fn resolving_sequence_cursor(
    sequence: &SequenceEffect,
    game: &GameState,
    ctx: &mut ExecutionContext,
) -> Box<dyn crate::effects::ActionProgramCursor> {
    if let Some(grouped) = shared_recipient_life_gain(sequence, game, ctx) {
        return sequence_cursor(&grouped, ctx);
    }
    if let Some(grouped) = super::owner_library_moves::put_then_shuffle(sequence, game, ctx) {
        return sequence_cursor(&grouped, ctx);
    }
    sequence_cursor(sequence, ctx)
}

pub(super) fn sequence_cursor(
    sequence: &SequenceEffect,
    ctx: &ExecutionContext,
) -> Box<dyn crate::effects::ActionProgramCursor> {
    if let Some(scry) = sequence.coordinated_scry() {
        let grouped = SequenceEffect::new(vec![Effect::new(scry)]);
        return Box::new(SequenceCursor::new(&grouped, ctx));
    }
    Box::new(SequenceCursor::new(sequence, ctx))
}

pub(super) fn coordinated_child_scopes(
    sequence: &SequenceEffect,
    ctx: &ExecutionContext,
) -> Vec<crate::effects::ProgramActionScope> {
    let mut cursor = SequenceCursor::new(sequence, ctx);
    sequence
        .effects
        .iter()
        .map(|effect| {
            cursor.bind_targets(effect, ctx);
            crate::effects::ProgramActionScope {
                targets: cursor.active_scope.clone(),
                ..Default::default()
            }
        })
        .collect()
}

/// CR 611.2c: "creatures ... get/gain ... and can't be blocked" locks
/// the characteristic change at resolution, but the coordinated blocking
/// rule uses the original group at declaration. A targeted grant has no
/// group filter and stays bound to the announced object.
fn coordinated_blocking_scope(effects: &mut [Effect]) {
    use crate::effects::{ApplyContinuousEffect, CantEffect, TaggedEffect, TargetOnlyEffect};
    use crate::effect::Restriction;
    use crate::target::ChooseSpec;
    let [first, reference, last] = effects else { return };
    let Some(grant) = first.downcast_ref::<TaggedEffect>() else { return };
    let Some(change) = grant.effect.downcast_ref::<ApplyContinuousEffect>() else { return };
    let crate::continuous::EffectTarget::Filter(group) = &change.target else { return };
    if !change.lock_filter_at_resolution || change.target_spec.is_some() || change.condition.is_some() {
        return;
    }
    let Some(reference) = reference.downcast_ref::<TaggedEffect>()
        .and_then(|tag| tag.effect.downcast_ref::<TargetOnlyEffect>()) else { return };
    if !matches!(&reference.target, ChooseSpec::Tagged(tag) if *tag == grant.tag) {
        return;
    }
    let Some(rule) = last.downcast_ref::<CantEffect>() else { return };
    if let Restriction::BeBlocked(filter) = &rule.restriction
        && *filter == crate::target::ObjectFilter::tagged(grant.tag.clone())
    {
        let mut live = rule.clone();
        live.restriction = Restriction::be_blocked(group.clone());
        *last = Effect::new(live);
    }
}

impl SequenceCursor {
    fn new(sequence: &SequenceEffect, ctx: &ExecutionContext) -> Self {
        let mut outputs =
            crate::effects::CompletedEffectOutputs::aggregate_only(EffectOutcome::count(0));
        outputs.projections_complete = true;
        let mut effects = sequence.effects.clone();
        if sequence.surface.is_coordinated() {
            coordinated_blocking_scope(&mut effects);
            // A shared group can be lowered as a targeted size change, a
            // grant referring to that tag, and a type change repeating the
            // original spec. A single announced group owns all three.
            if ctx.target_assignments.len() == 1
                && let [first, grant, last] = effects.as_mut_slice()
                && let Some(first) = first.downcast_ref::<crate::effects::TaggedEffect>()
                && let Some(size) = first.effect.downcast_ref::<crate::effects::ApplyContinuousEffect>()
                && let Some(spec) = size.target_spec.as_ref().filter(|spec| spec.is_target())
                && let Some(grant) = grant.downcast_ref::<crate::effects::TaggedEffect>()
                    .and_then(|tag| tag.effect.downcast_ref::<crate::effects::ApplyContinuousEffect>())
                && matches!(grant.target_spec.as_ref(), Some(crate::target::ChooseSpec::Tagged(tag)) if *tag == first.tag)
                && let Some(wrapper) = last.downcast_ref::<crate::effects::TaggedEffect>()
                && let Some(change) = wrapper.effect.downcast_ref::<crate::effects::ApplyContinuousEffect>()
                && change.target_spec.as_ref() == Some(spec)
            {
                let mut change = change.clone();
                change.target_spec = grant.target_spec.clone();
                let mut binding = wrapper.clone();
                binding.effect = Box::new(Effect::new(change));
                *last = Effect::new(binding);
            }
        }
        Self {
            effects,
            coordinated: sequence.surface.is_coordinated(),
            next: 0,
            // Presentation-only one-child sequences inherit their caller's scope.
            child_assignments: (sequence.effects.len() > 1 && !ctx.target_assignments.is_empty())
                .then(|| {
                    let mut assignments = ctx.target_assignments.clone();
                    // "For each opponent, exile up to one target creature
                    // they control and ..." reserves one declaration per
                    // player. Skip the other players' slots before the
                    // sequence cursor binds its first action.
                    if let Some(player) = ctx.iteration.iterated_player
                        && let Some(spec) = super::target_metadata::first_target_spec(&[&sequence.effects])
                    {
                        assignments.retain(|assignment| {
                            !crate::targeting::target_spec_matches_chooser_assignment(spec, &assignment.spec)
                                || matches!(assignment.spec.base(), crate::target::ChooseSpec::Object(f)
                                    if f.controller == Some(crate::target::PlayerFilter::Specific(player)))
                        });
                    }
                    assignments
                }),
            chosen_modes: ctx.chosen_modes.clone(),
            consumed_modal_selection: false,
            coordinated_target_state: crate::game_loop::CoordinatedTargetState::default(),
            declared_targets: Vec::new(),
            assignment_cursor: 0,
            active_scope: None,
            outputs,
            outcomes: Vec::new(),
            events: Vec::new(),
            facts: Vec::new(),
            unit_ends: super::action_units::partition_action_units(
                &sequence.effects,
                |_| None,
                |_, _| true,
            )
            .into_iter()
            .filter_map(|unit| unit.last().copied())
            .collect(),
        }
    }
    fn bind_targets(&mut self, effect: &Effect, ctx: &ExecutionContext) {
        if let Some(assignments) = self.child_assignments.as_ref() {
            let selected = if self.coordinated {
                let (count, reused) = crate::game_loop::coordinated_child_target_slots(
                    effect,
                    self.chosen_modes.as_deref(),
                    &mut self.consumed_modal_selection,
                    &mut self.coordinated_target_state,
                );
                let end = self.assignment_cursor.saturating_add(count).min(assignments.len());
                let mut selected: Vec<_> = reused.iter().filter_map(|index| assignments.get(*index).cloned()).collect();
                selected.extend_from_slice(&assignments[self.assignment_cursor..end]);
                self.assignment_cursor = end;
                selected
            } else {
                // Use the same declaration history as announcement. A later
                // composite may reuse multiple earlier targets, even after a
                // preceding child narrowed its own execution scope.
                crate::game_loop::active_target_assignments_for_effect(
                    effect,
                    self.chosen_modes.as_deref(),
                    &mut self.consumed_modal_selection,
                    &mut self.declared_targets,
                    assignments,
                    &mut self.assignment_cursor,
                )
            };
            if !selected.is_empty() {
                self.active_scope = Some(rebase_target_scope(&ctx.targets, &selected));
            }
        }
    }
    fn completed(mut self, pending: bool) -> crate::effects::CompletedEffectOutputs {
        let Some(_) = self.outcomes.last() else {
            return crate::effects::CompletedEffectOutputs::aggregate_only(EffectOutcome::count(0));
        };
        if pending {
            self.outputs.projections_complete = false;
        }
        let mut outcome = EffectOutcome::aggregate_terminal(self.outcomes);
        outcome.events = self.events;
        // Result/selection facts are set-valued. Leaving one fact per child
        // makes their readers see only the first child's objects when a
        // following plural reference tags the whole sequence.
        outcome.execution_facts = EffectOutcome::merge_execution_facts(self.facts);
        self.outputs.project_aggregate(outcome)
    }
}
impl crate::effects::ActionProgramCursor for SequenceCursor {
    fn finish_stopped(
        self: Box<Self>,
        _game: &mut GameState,
        _ctx: &mut ExecutionContext,
    ) -> Result<crate::effects::ProgramCompletion, ExecutionError> {
        Ok(crate::effects::ProgramCompletion::new(
            (*self).completed(false),
        ))
    }
    fn next_action(
        &mut self,
        game: &mut GameState,
        ctx: &mut ExecutionContext,
    ) -> Result<Option<crate::effects::ProgramAction>, ExecutionError> {
        if ctx.resolution_stopped() {
            return Ok(None);
        }
        let Some(effect) = self.effects.get(self.next).cloned() else {
            return Ok(None);
        };
        if self.next > 0 {
            crate::effects::match_triggers_at_instruction_boundary(
                game,
                ctx,
                Some(&effect),
                self.events.iter(),
            )?;
        }
        self.bind_targets(&effect, ctx);
        if self.coordinated && let Some(next) = self.effects.get_mut(self.next + 1) {
            super::coordinated_damage::bind_shared_amount(
                &effect, next, game, ctx, self.active_scope.as_ref(),
            )?;
        }
        let index = self.next;
        self.next += 1;
        Ok(Some(crate::effects::ProgramAction {
            native: None,
            effect: effect.clone(),
            identity: vec![index],
            scope: crate::effects::ProgramActionScope {
                targets: self.active_scope.clone(),
                active_choice: crate::runtime_display::effect_sentences::choices::active_choice(
                    game, ctx, &self.effects, index, None,
                ),
                public_search_reveal_tag: Some(super::choose_objects_runtime::revealed_search_tag(
                    &effect,
                    self.effects.get(index + 1),
                )),
                entry_attachment_receipts: Some(if index > 0
                    && crate::effects::permanents::entry_attachment_for_move(
                        &self.effects[index - 1], Some(&effect),
                    ).is_some()
                {
                    Some(self.outcomes.last().and_then(EffectOutcome::entry_attachments)
                        .ok_or_else(|| ExecutionError::InternalError(
                            "entry instruction lost its attachment receipt".into(),
                        ))?)
                } else { None }),
                pending_entry_attachment: Some(
                    crate::effects::permanents::entry_attachment_for_move(
                        &effect,
                        self.effects.get(index + 1),
                    ),
                ),
                ..Default::default()
            },
        }))
    }
    fn accept_action(
        &mut self,
        child: crate::effects::CompletedEffectOutputs,
    ) -> Result<(), ExecutionError> {
        let outcome = child.outcome.clone();
        let outputs = std::mem::replace(
            &mut self.outputs,
            crate::effects::CompletedEffectOutputs::aggregate_only(EffectOutcome::count(0)),
        );
        self.outputs = outputs.append_owned_child(child);
        self.events.extend(outcome.events.clone());
        self.facts.extend(outcome.execution_facts.clone());
        self.outcomes.push(outcome);
        Ok(())
    }
    fn ends_action_unit(&self) -> bool {
        self.next
            .checked_sub(1)
            .is_some_and(|index| self.unit_ends.contains(&index))
    }
    fn continues_past_illegal_targets(&self) -> bool {
        true
    }
    fn finish(self: Box<Self>) -> Result<crate::effects::ProgramCompletion, ExecutionError> {
        Ok(crate::effects::ProgramCompletion::new(
            (*self).completed(false),
        ))
    }
    fn finish_pending(
        self: Box<Self>,
    ) -> Result<crate::effects::CompletedEffectOutputs, ExecutionError> {
        Ok((*self).completed(true))
    }
}


/// Zone-qualified consumers refer to disjoint parts of the initial selection.
/// Capture every part before either physical payment can move a chosen object.
fn freeze_selection_zone_partitions(effects: Vec<Effect>) -> Option<Vec<Effect>> {
    use crate::target::ChooseSpec;
    fn partition(spec: &ChooseSpec, tag: &crate::tag::TagKey) -> Option<(crate::target::ObjectFilter, crate::zone::Zone)> {
        let filter = match spec {
            ChooseSpec::SurfaceHinted {spec, ..} => return partition(spec, tag),
            ChooseSpec::All(filter) => filter,
            ChooseSpec::Object(filter) if filter.has_plural_object_noun_surface() => filter,
            // Counted and actual targeted selections keep their declaration.
            _ => return None,
        };
        let zone = filter.zone?;
        if filter.tagged_constraints.len() != 1
            || !matches!(filter.owner, None | Some(crate::target::PlayerFilter::You))
            || !matches!(filter.controller, None | Some(crate::target::PlayerFilter::You)) { return None; }
        let mut remainder = filter.clone();
        remainder.zone = None; remainder.tagged_constraints.clear(); remainder.card_types.clear(); remainder.owner = None; remainder.controller = None;
        remainder.union_surface = Default::default();
        if remainder != crate::target::ObjectFilter::default() { return None; }
        filter.tagged_constraints.iter().any(|entry| entry.tag == *tag && entry.relation == crate::filter::TaggedOpbjectRelation::IsTaggedObject).then(|| (filter.clone(), zone))
    }
    fn rebind(spec: &mut ChooseSpec, from: &crate::tag::TagKey, to: &crate::tag::TagKey) {
        match spec {
            ChooseSpec::SurfaceHinted {spec, ..} | ChooseSpec::Target(spec) => rebind(spec, from, to),
            ChooseSpec::All(filter) => for entry in &mut filter.tagged_constraints { if entry.tag == *from { entry.tag = to.clone(); } },
            ChooseSpec::Object(filter) if filter.has_plural_object_noun_surface() => {
                let mut filter = filter.clone();
                for entry in &mut filter.tagged_constraints { if entry.tag == *from { entry.tag = to.clone(); } }
                *spec = ChooseSpec::All(filter);
            },
            _ => {},
        }
    }
    fn base_effect(mut effect: &Effect) -> &Effect {
        loop {
            if let Some(wrapper) = effect.downcast_ref::<crate::effects::WithIdEffect>() { effect = &wrapper.effect; }
            else if let Some(wrapper) = effect.downcast_ref::<crate::effects::TaggedEffect>() { effect = &wrapper.effect; }
            else { return effect; }
        }
    }
    fn rebind_effect(effect: &Effect, from: &crate::tag::TagKey, to: &crate::tag::TagKey) -> Effect {
        if let Some(wrapper) = effect.downcast_ref::<crate::effects::WithIdEffect>() {
            return Effect::new(crate::effects::WithIdEffect::new(wrapper.id, rebind_effect(&wrapper.effect, from, to)));
        }
        if let Some(wrapper) = effect.downcast_ref::<crate::effects::TaggedEffect>() {
            let mut wrapper = wrapper.clone(); wrapper.effect = Box::new(rebind_effect(&wrapper.effect, from, to)); return Effect::new(wrapper);
        }
        if let Some(tap) = effect.downcast_ref::<crate::effects::TapEffect>() { let mut tap = tap.clone(); rebind(&mut tap.target, from, to); return Effect::new(tap); }
        if let Some(exile) = effect.downcast_ref::<crate::effects::ExileEffect>() { let mut exile = exile.clone(); rebind(&mut exile.spec, from, to); return Effect::new(exile); }
        effect.clone()
    }
    let mut result = effects.clone();
    let mut insertions: Vec<(usize, Effect)> = Vec::new();
    for (index, effect) in effects.iter().enumerate() {
        let Some(choose) = base_effect(effect).downcast_ref::<crate::effects::ChooseObjectsEffect>() else { continue; };
        if !choose.aggregate_constraint.as_ref().is_some_and(|constraint| constraint.metric == crate::effect::ChoiceAggregateMetric::DistinctColorRepresentatives)
            || choose.filter.any_of.len() < 2 { continue; }
        let checkpoint = result.clone();
        let insertion_checkpoint = insertions.len();
        let mut groups: Vec<(crate::target::ObjectFilter, crate::zone::Zone, crate::tag::TagKey)> = Vec::new();
        for consumer in result.iter_mut().skip(index + 1) {
            if consumer.0.cost_choice_bindings().published.contains(&choose.tag) { break; }
            let leaf = base_effect(consumer);
            let parsed = if let Some(tap) = leaf.downcast_ref::<crate::effects::TapEffect>() { partition(&tap.target, &choose.tag) }
                else if let Some(exile) = leaf.downcast_ref::<crate::effects::ExileEffect>() { partition(&exile.spec, &choose.tag) }
                else { None };
            let Some((filter, zone)) = parsed else { break; };
            let tag = if let Some((_, _, tag)) = groups.iter().find(|(existing_filter, existing_zone, _)| *existing_zone == zone && *existing_filter == filter) { tag.clone() }
                else {
                    let tag: crate::tag::TagKey = format!("__cost_partition/{}/{zone:?}/{}", choose.tag, groups.len()).into();
                    let capture = crate::effects::TagMatchingObjectsEffect::new(filter.clone(), tag.clone()).from_filtered_tagged_sources([choose.tag.clone()]);
                    insertions.push((index + 1, Effect::new(capture)));
                    groups.push((filter, zone, tag.clone())); tag
                };
            *consumer = rebind_effect(consumer, &choose.tag, &tag);
        }
        let zones = groups.iter().map(|(_, zone, _)| *zone).collect::<std::collections::HashSet<_>>();
        if zones.len() < 2 { result = checkpoint; insertions.truncate(insertion_checkpoint); }
    }
    if insertions.is_empty() { return None; }
    for (index, effect) in insertions.into_iter().rev() { result.insert(index, effect); }
    Some(result)
}

impl CostExecutableEffect for SequenceEffect {
    fn execute_payment_with_outputs(
        &self,
        game: &mut GameState,
        ctx: &mut ExecutionContext,
    ) -> Result<crate::effects::CompletedEffectOutputs, ExecutionError> {
        execute_sequence_with_outputs(
            self,
            game,
            ctx,
            crate::effects::EffectExecutionPurpose::Payment,
        )
    }

    fn payment_bindings_are_owned_by_children(&self) -> bool {
        true
    }

    fn can_execute_as_cost_with_context(
        &self,
        game: &GameState,
        ctx: &mut ExecutionContext,
        reason: crate::costs::PaymentReason,
    ) -> Result<(), CostValidationError> {
        crate::costs::check_effect_cost_program(&self.effects, game, ctx, reason)
    }

    fn canonical_cost_effect(&self) -> Option<crate::effect::Effect> {
        let children = crate::effects::canonical_cost_children(&self.effects);
        let effects = freeze_selection_zone_partitions(children.clone().unwrap_or_else(|| self.effects.clone())).or(children)?;
        let mut replacement = self.clone();
        replacement.effects = effects;
        Some(crate::effect::Effect::new(replacement))
    }

    fn can_execute_as_cost(
        &self,
        game: &GameState,
        source: crate::ids::ObjectId,
        controller: crate::ids::PlayerId,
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
        source: crate::ids::ObjectId,
        controller: crate::ids::PlayerId,
        reason: crate::costs::PaymentReason,
    ) -> Result<(), CostValidationError> {
        let mut decision_maker = crate::decision::SelectFirstDecisionMaker;
        let mut execution =
            ExecutionContext::new(source, controller, &mut decision_maker).with_x(0);
        CostExecutableEffect::can_execute_as_cost_with_context(self, game, &mut execution, reason)
    }
}

#[cfg(test)]
mod tests {
    use crate::effects::TargetingCapability as _;
    use super::*;
    use crate::card::{CardBuilder, PowerToughness};
    use crate::decision::DecisionMaker;
    use crate::decisions::context::BooleanContext;
    use crate::effect::{ChoiceCount, Until, Value};
    use crate::effects::ResolvedTarget;
    use crate::effects::continuous::RuntimeModification;
    use crate::game_state::TargetAssignment;
    use crate::ids::{CardId, ObjectId, PlayerId};
    use crate::effects::execute_effect;
    use crate::mana::{ManaCost, ManaSymbol};
    use crate::object::Object;
    use crate::target::ChooseSpec;
    use crate::types::CardType;
    use crate::zone::Zone;

    fn create_creature(game: &mut GameState, name: &str, controller: PlayerId) -> ObjectId {
        let id = game.new_object_id();
        let card = CardBuilder::new(CardId::from_raw(id.0 as u32), name)
            .mana_cost(ManaCost::from_pips(vec![vec![ManaSymbol::Generic(2)]]))
            .card_types(vec![CardType::Creature])
            .power_toughness(PowerToughness::fixed(2, 2))
            .build();
        game.add_object(Object::from_card(id, &card, controller, Zone::Battlefield));
        id
    }

    #[derive(Clone, Debug)]
    struct PendingChoiceEffect;

    crate::effect_defaults!(PendingChoiceEffect => Native;
        EffectStructure, TargetingCapability, CostCapability, PreparedActionCapability, ManaProductionCapability, EffectForecast
    );

    impl EffectExecutor for PendingChoiceEffect {
        fn execute(
            &self,
            game: &mut GameState,
            ctx: &mut ExecutionContext,
        ) -> Result<EffectOutcome, ExecutionError> {
            let prompt = BooleanContext::new(ctx.controller, Some(ctx.source), "pause");
            ctx.decision_maker.decide_boolean(game, &prompt);
            Ok(EffectOutcome::count(0))
        }
    }

    #[derive(Clone, Debug)]
    struct PreventedEffect;

    crate::effect_defaults!(PreventedEffect => Native;
        EffectStructure, TargetingCapability, CostCapability, PreparedActionCapability, ManaProductionCapability, EffectForecast
    );

    impl EffectExecutor for PreventedEffect {
        fn execute(
            &self,
            _game: &mut GameState,
            _ctx: &mut ExecutionContext,
        ) -> Result<EffectOutcome, ExecutionError> {
            Ok(EffectOutcome::prevented())
        }
    }

    #[derive(Default)]
    struct CapturingDecisionMaker {
        pending: bool,
    }

    impl DecisionMaker for CapturingDecisionMaker {
        fn awaiting_choice(&self) -> bool {
            self.pending
        }

        fn decide_boolean(&mut self, _game: &GameState, _ctx: &BooleanContext) -> bool {
            self.pending = true;
            false
        }
    }

    #[test]
    fn sequence_forwards_inner_target_spec() {
        let effect = SequenceEffect::new(vec![
            Effect::gain_life(1),
            Effect::counter(ChooseSpec::target_spell()),
        ]);

        assert!(effect.get_target_spec().is_some());
        assert_eq!(effect.target_description(), "spell to counter");
    }

    #[test]
    fn sentence_leading_then_preserves_each_sequential_target_slot() {
        let effect = Effect::new(SequenceEffect::sentence_leading_then(vec![
            Effect::new(crate::effects::TargetOnlyEffect::explicit(
                ChooseSpec::target(ChooseSpec::Object(crate::filter::ObjectFilter::creature())),
            )),
            Effect::new(crate::effects::TargetOnlyEffect::explicit(
                ChooseSpec::target(ChooseSpec::Object(crate::filter::ObjectFilter::artifact())),
            )),
        ]));
        let mut consumed_modal_selection = false;

        assert_eq!(
            crate::game_loop::count_target_selection_slots_for_isolated_effect(
                &effect,
                None,
                &mut consumed_modal_selection,
            ),
            2
        );
    }

    #[test]
    fn sequence_exposes_terminal_summary_for_multiple_meaningful_results() {
        let mut game = crate::tests::test_helpers::setup_two_player_game();
        let alice = crate::ids::PlayerId::from_index(0);
        let source = game.new_object_id();
        let mut ctx = ExecutionContext::new_default(source, alice);

        let result = SequenceEffect::new(vec![Effect::gain_life(1), Effect::gain_life(2)])
            .execute(&mut game, &mut ctx)
            .expect("sequence should execute");

        assert_eq!(result.status, crate::effect::OutcomeStatus::Succeeded);
        assert_eq!(result.value, crate::effect::OutcomeValue::Count(2));
        assert_eq!(
            result
                .events_of_type::<crate::events::LifeGainEvent>()
                .count(),
            2,
            "terminal summary selection must retain events from earlier steps"
        );
    }

    #[test]
    fn tagged_tap_sequence_retains_both_children_including_already_tapped_objects() {
        let mut game = crate::tests::test_helpers::setup_two_player_game();
        let alice = PlayerId::from_index(0);
        let first = create_creature(&mut game, "First", alice);
        let second = create_creature(&mut game, "Second", alice);
        game.tap(second);
        let sequence = Effect::new(SequenceEffect::coordinated(vec![
            Effect::tap(ChooseSpec::SpecificObject(first)),
            Effect::tap(ChooseSpec::SpecificObject(second)),
        ])).tag("tapped_group");
        let mut ctx = ExecutionContext::new_default(first, alice);
        execute_effect(&mut game, &sequence, &mut ctx).unwrap();
        let tagged = ctx.get_tagged_all("tapped_group").unwrap();
        assert_eq!(tagged.iter().map(|object| object.object_id).collect::<Vec<_>>(), vec![first, second]);
    }

    #[test]
    fn direct_and_dispatched_sequences_keep_all_original_object_results_and_all_replacement_actions() {
        use crate::replacement::{ReplacementAction, ReplacementEffect};
        for dispatched in [false, true] {
            let mut game = crate::tests::test_helpers::setup_two_player_game();
            let alice = PlayerId::from_index(0);
            let source = create_creature(&mut game, "Source", alice);
            let first = create_creature(&mut game, "First original", alice);
            let second = create_creature(&mut game, "Second original", alice);
            let added = create_creature(&mut game, "Replacement-only", alice);
            game.effect_store.replacement_effects.add_one_shot_effect(ReplacementEffect::with_matcher(source, alice,
                crate::events::zones::matchers::WouldChangeZoneMatcher::new(crate::ObjectFilter::specific(first), Some(Zone::Battlefield), Some(Zone::Graveyard)),
                ReplacementAction::Additionally(vec![Effect::destroy(ChooseSpec::SpecificObject(added))])));
            let sequence = SequenceEffect::coordinated(vec![
                Effect::destroy(ChooseSpec::SpecificObject(first)),
                Effect::destroy(ChooseSpec::SpecificObject(second)),
            ]);
            let mut ctx = ExecutionContext::new_default(source, alice);
            let outcome = if dispatched { execute_effect(&mut game, &Effect::new(sequence), &mut ctx) }
                else { sequence.execute(&mut game, &mut ctx) }.unwrap();
            assert_eq!(outcome.instruction_result().status, crate::effect::OutcomeStatus::Succeeded);
            assert_eq!(outcome.instruction_result().value, crate::effect::OutcomeValue::None,
                "a single-target destruction has a successful uncounted summary");
            let memory = outcome.affected_object_memory().unwrap();
            assert_eq!(memory.iter().map(|object| object.object_id).collect::<Vec<_>>(), vec![first, second]);
            assert!(game.object(first).is_none() && game.object(second).is_none() && game.object(added).is_none());
            let id = crate::effect::EffectId(17); ctx.effect_outcomes.insert(id, outcome);
            let quantity = Value::PriorEffectMetric { effect_id: id,
                query: ironsmith_core::PriorEffectMetricQuery::new(ironsmith_core::EffectMetricSource::AffectedObjects,
                    ironsmith_core::EffectMetric::TotalManaValue).with_filter(crate::ObjectFilter::creature())
                    .with_action(ironsmith_core::PriorEffectAction::Destroyed) };
            assert_eq!(crate::effects::helpers::resolve_value_wide(&game, &quantity, &ctx).unwrap(), 4);
        }
    }

    #[test]
    fn native_sequence_pending_and_resource_error_restore_prefix_receipts_before_replay() {
        for dispatched in [false, true] { for pending in [false, true] {
            let mut game = crate::tests::test_helpers::setup_two_player_game();
            let alice = PlayerId::from_index(0); let source = create_creature(&mut game, "Source", alice);
            let suffix = if pending { Effect::new(PendingChoiceEffect) } else {
                Effect::new(crate::effects::CreateTokenEffect::you(crate::cards::tokens::treasure_token_definition(), 1))
            };
            // Token counts clamp to the creation budget; the instruction work guard still fails.
            if !pending { game.set_token_creation_limits(crate::effects::tokens::TokenCreationLimits { max_instructions: 0, ..Default::default() }); }
            let sequence = SequenceEffect::new(vec![Effect::with_id(11, Effect::gain_life(3)), suffix]);
            let mut dm = CapturingDecisionMaker::default();
            let mut ctx = ExecutionContext::new(source, alice, &mut dm);
            ctx.effect_outcomes.insert(crate::effect::EffectId(99), EffectOutcome::count(7));
            let before = game.next_object_id_counter(); let history = game.turn_store.turn_history.event_records.len();
            let result = if dispatched { execute_effect(&mut game, &Effect::new(sequence.clone()), &mut ctx) }
                else { sequence.execute(&mut game, &mut ctx) };
            if pending { assert!(result.is_ok() && ctx.decision_maker.awaiting_choice()); }
            else { assert!(matches!(result, Err(ExecutionError::ResourceLimitExceeded { .. })), "{result:?}"); }
            assert_eq!(game.player(alice).unwrap().life, 20);
            assert_eq!(game.next_object_id_counter(), before); assert_eq!(game.turn_store.turn_history.event_records.len(), history);
            assert_eq!(ctx.effect_outcomes.len(), 1); assert_eq!(ctx.effect_outcomes[&crate::effect::EffectId(99)].count_or_zero(), 7);
            assert!(!game.effect_store.has_pending_trigger_work());
            drop(ctx); game.set_token_creation_limits(Default::default());
            let mut replay = ExecutionContext::new_default(source, alice);
            sequence.execute(&mut game, &mut replay).unwrap();
            assert_eq!(game.player(alice).unwrap().life, 23, "prefix executes once after the suspended/failed attempt rolls back");
            assert_eq!(replay.effect_outcomes[&crate::effect::EffectId(11)].count_or_zero(), 3);
        }}
    }

    #[test]
    fn sequence_preserves_full_resolution_stop_with_terminal_original_receipts() {
        #[derive(Debug, Clone)] struct Stop;
        crate::effect_defaults!(Stop => Native;
            EffectStructure, TargetingCapability, CostCapability, PreparedActionCapability, ManaProductionCapability, EffectForecast
        );

        impl EffectExecutor for Stop {
            fn execute(&self, _: &mut GameState, ctx: &mut ExecutionContext) -> Result<EffectOutcome, ExecutionError> {
                ctx.stop_resolution(); Ok(EffectOutcome::count(7))
            }
        }
        let mut game = crate::tests::test_helpers::setup_two_player_game(); let alice = PlayerId::from_index(0);
        let source = create_creature(&mut game, "Source", alice); let mut ctx = ExecutionContext::new_default(source, alice);
        let outcome = SequenceEffect::new(vec![Effect::gain_life(2), Effect::new(Stop), Effect::gain_life(9)])
            .execute(&mut game, &mut ctx).unwrap();
        assert!(ctx.resolution_stopped()); assert_eq!(game.player(alice).unwrap().life, 22);
        assert_eq!(outcome.instruction_result().count_or_zero(), 7);
    }

    #[test]
    fn sequence_stops_before_later_effects_when_inner_effect_needs_choice() {
        let mut game = crate::tests::test_helpers::setup_two_player_game();
        let alice = PlayerId::from_index(0);
        let starting_life = game.player(alice).expect("Alice exists").life;
        let source = game.new_object_id();
        let mut dm = CapturingDecisionMaker::default();
        let mut ctx = ExecutionContext::new(source, alice, &mut dm);

        SequenceEffect::new(vec![Effect::new(PendingChoiceEffect), Effect::gain_life(3)])
            .execute(&mut game, &mut ctx)
            .expect("sequence should surface the pending choice");

        assert!(ctx.decision_maker.awaiting_choice());
        assert_eq!(
            game.player(alice).expect("Alice exists").life,
            starting_life,
            "later sequence effects must not run before the pending choice is answered"
        );
    }

    #[test]
    fn ordered_sequences_continue_after_a_prevented_child() {
        let alice = PlayerId::from_index(0);

        let mut coordinated_game = crate::tests::test_helpers::setup_two_player_game();
        let source = coordinated_game.new_object_id();
        let mut coordinated_ctx = ExecutionContext::new_default(source, alice);
        let coordinated =
            SequenceEffect::coordinated(vec![Effect::new(PreventedEffect), Effect::gain_life(3)]);
        let outcome = coordinated
            .execute(&mut coordinated_game, &mut coordinated_ctx)
            .expect("coordinated sequence should resolve");
        assert_eq!(
            coordinated_game.player(alice).expect("Alice").life,
            23,
            "a prevented sibling must not suppress an independent coordinated action"
        );
        assert_eq!(outcome.status, crate::effect::OutcomeStatus::Succeeded);

        let mut sequential_game = crate::tests::test_helpers::setup_two_player_game();
        let source = sequential_game.new_object_id();
        let mut sequential_ctx = ExecutionContext::new_default(source, alice);
        let sequential =
            SequenceEffect::new(vec![Effect::new(PreventedEffect), Effect::gain_life(3)]);
        let outcome = sequential
            .execute(&mut sequential_game, &mut sequential_ctx)
            .expect("sequential sequence should resolve");
        assert_eq!(
            sequential_game.player(alice).expect("Alice").life,
            23,
            "instruction order does not require the preceding instruction to succeed"
        );
        assert_eq!(outcome.status, crate::effect::OutcomeStatus::Succeeded);
    }

    #[test]
    fn repeated_child_rebinds_an_earlier_target_after_a_second_declaration() {
        let mut game = crate::tests::test_helpers::setup_two_player_game();
        let alice = PlayerId(0);
        let source = create_creature(&mut game, "Source", alice);
        let enemy = create_creature(&mut game, "Enemy", PlayerId(1));
        let own = create_creature(&mut game, "Own", alice);
        let enemy_stable = game.object(enemy).unwrap().stable_id;
        let enemy_spec = ChooseSpec::target(ChooseSpec::Object(crate::ObjectFilter::creature().opponent_controls()));
        let own_spec = ChooseSpec::target(ChooseSpec::Object(crate::ObjectFilter::creature().you_control()));
        let sequence = SequenceEffect::new(vec![
            Effect::new(crate::effects::TargetOnlyEffect::new(enemy_spec.clone())),
            Effect::new(crate::effects::TargetOnlyEffect::new(own_spec.clone())),
            Effect::new(crate::effects::RepeatProcessEffect::new(
                vec![Effect::destroy(enemy_spec.clone()), Effect::with_id(73, Effect::gain_life(0))],
                crate::effect::EffectId(73),
                crate::effect::EffectPredicate::Value(crate::effect::Comparison::GreaterThan(0)),
            )),
        ]);
        let mut ctx = ExecutionContext::new_default(source, alice)
            .with_targets(vec![ResolvedTarget::Object(enemy), ResolvedTarget::Object(own)])
            .with_target_assignments(vec![
                TargetAssignment { spec: enemy_spec, range: 0..1 },
                TargetAssignment { spec: own_spec, range: 1..2 },
            ]);
        sequence.execute(&mut game, &mut ctx).unwrap();
        let departed = game.find_object_by_stable_id(enemy_stable).unwrap();
        assert_eq!(game.object(departed).unwrap().zone, Zone::Graveyard);
        assert_eq!(game.object(own).unwrap().zone, Zone::Battlefield);
    }

    #[test]
    fn coordinated_runtime_effects_use_independent_equal_target_assignments() {
        let mut game = crate::tests::test_helpers::setup_two_player_game();
        let alice = PlayerId::from_index(0);
        let source = create_creature(&mut game, "Blue Dragon", alice);
        let first = create_creature(&mut game, "First Target", alice);
        let second = create_creature(&mut game, "Second Target", alice);
        let third = create_creature(&mut game, "Third Target", alice);
        let spec = ChooseSpec::target(ChooseSpec::creature()).with_count(ChoiceCount::up_to(1));
        let pump = |amount, tag: &'static str| {
            Effect::new(
                crate::effects::ApplyContinuousEffect::with_spec_runtime(
                    spec.clone(),
                    RuntimeModification::ModifyPowerToughness {
                        power: Value::Fixed(amount),
                        toughness: Value::Fixed(0),
                    },
                    Until::YourNextTurn,
                )
                .require_creature_target(),
            )
            .tag(tag)
        };
        let sequence = SequenceEffect::coordinated(vec![
            pump(-3, "first"),
            pump(-2, "second"),
            pump(-1, "third"),
        ]);
        let mut consumed_modal_selection = false;
        assert_eq!(
            crate::game_loop::count_target_selection_slots_for_isolated_effect(
                &Effect::new(sequence.clone()),
                None,
                &mut consumed_modal_selection,
            ),
            3,
            "the runtime planner must retain all three target words"
        );
        let mut ctx = ExecutionContext::new_default(source, alice)
            .with_targets(vec![
                ResolvedTarget::Object(first),
                ResolvedTarget::Object(second),
                ResolvedTarget::Object(third),
            ])
            .with_target_assignments(vec![
                TargetAssignment {
                    spec: spec.clone(),
                    range: 0..1,
                },
                TargetAssignment {
                    spec: spec.clone(),
                    range: 1..2,
                },
                TargetAssignment { spec, range: 2..3 },
            ]);

        sequence
            .execute(&mut game, &mut ctx)
            .expect("execute coordinated pumps");

        assert_eq!(game.calculated_power(first), Some(-1));
        assert_eq!(game.calculated_power(second), Some(0));
        assert_eq!(game.calculated_power(third), Some(1));
    }
}
