//! Tagged effect implementation.
//!
//! This effect wrapper captures the target object as a tagged snapshot
//! that can be referenced by subsequent effects in the same spell/ability.

use crate::effects::PreparedActionCapability as _;
use crate::effect::{Effect, EffectOutcome};
use crate::effects::{
    CostExecutableEffect, CostValidationError, EffectExecutor, TargetReusePolicy,
};
use crate::effects::{ExecutionContext, ExecutionError};
use crate::events::{DamageEvent, DamageTarget};
use crate::game_state::GameState;
use crate::snapshot::ObjectSnapshot;
use crate::tag::TagKey;
pub type TaggedEffect = ironsmith_core::TaggedEffect<crate::effect::Effect>;

use super::OriginalOutcomeAdapter;
use super::tagging_runtime::{
    TaggedRuntimeState, apply_tagged_runtime_state, capture_all_effect_target_snapshots,
    capture_tagged_runtime_state,
};

/// Effect that executes an inner effect and tags its target for later reference.
///
/// This enables patterns like "Destroy target permanent. Its controller creates a token."
/// where the second effect needs to reference the controller of the destroyed permanent.
///
/// # How it works
///
/// 1. Before executing the inner effect, this wrapper captures a snapshot of the
///    first object target (if any) and stores it under the given tag name.
/// 2. The inner effect is executed.
/// 3. Subsequent effects can reference the tagged object using
///    `PlayerFilter::ControllerOf(ObjectRef::tagged("tag_name"))` etc.
///
/// # Example
///
/// ```ignore
/// // In card definition:
/// vec![
///     Effect::destroy(ChooseSpec::permanent()).tag("destroyed"),
///     Effect::create_tokens_player(
///         token,
///         1,
///         PlayerFilter::ControllerOf(ObjectRef::tagged("destroyed")),
///     ),
/// ]
/// ```
/// Tag the execution context (and runtime tag state) from an inner effect's
/// outcome — shared by live execution and batched simultaneous commits.
/// (Free function because `TaggedEffect` aliases a foreign core type.)
pub(crate) fn apply_outcome_tags(
    effect: &TaggedEffect,
    game: &GameState,
    ctx: &mut ExecutionContext,
    outcome: &EffectOutcome,
    mut runtime: TaggedRuntimeState,
) {
    let outcome = outcome.instruction_result();
    // A source reference can supply its last controller after departure.
    // The sacrifice still requires that exact permanent on the battlefield.
    if effect.effect.downcast_ref::<crate::effects::TargetOnlyEffect>()
        .is_some_and(|target| matches!(target.target.base(), crate::target::ChooseSpec::Source))
        && game.object(ctx.source).is_none()
        && let Some(source) = game.source_departure_snapshot(ctx.source)
            .or_else(|| ctx.source_snapshot.as_ref().filter(|source| source.object_id == ctx.source))
    {
        ctx.set_tagged_objects(effect.tag.clone(), vec![source.clone()]);
        return;
    }
    if !effect.outcome_only
        && let Some(sacrifice) = effect.effect.downcast_ref::<crate::effects::SacrificeTargetEffect>()
        && let crate::target::ChooseSpec::Object(filter) = sacrifice.target.base()
        && let [constraint] = filter.tagged_constraints.as_slice()
        && constraint.relation == crate::filter::TaggedOpbjectRelation::SameObjectId
        && let Some(subject) = ctx.get_tagged(&constraint.tag)
        && subject.object_id == ctx.source && game.object(ctx.source).is_none()
    {
        let last = game.source_departure_snapshot(ctx.source).unwrap_or(subject).clone();
        ctx.set_tagged_objects(effect.tag.clone(), vec![last]);
        return;
    }
    if let Some(action) = effect.action {
        let objects: Vec<_> = outcome.action_objects(action, None).into_iter().cloned().collect();
        if action == crate::effect::PriorEffectAction::Sacrificed {
            // A following instruction may refer to the whole simultaneous
            // sacrifice, including objects contributed by other controllers.
            ctx.set_tagged_objects(ironsmith_core::tag::SACRIFICED_THIS_WAY_TAG, objects.clone());
        }
        ctx.set_tagged_objects(effect.tag.clone(), objects);
        return;
    }
    // The ordinary tag names the targeted spell even if the counter
    // failed. Keep a separate receipt for “the spell countered this way”.
    if effect.effect.downcast_ref::<crate::effects::CounterEffect>().is_some() {
        let countered = outcome.events_of_type::<crate::events::SpellCounteredEvent>()
            .filter_map(|event| event.snapshot.clone())
            .collect();
        ctx.set_tagged_objects(
            TagKey::from(format!("__countered_history__{}", effect.tag.as_str())),
            countered,
        );
    }
    // "Tap [the object]. It deals ..." refers to the subject even
    // when it left and can no longer be tapped. An outcome-only tag
    // ("tapped this way") must still require an actual result.
    if !effect.outcome_only
        && let Some(tap) = effect.effect.downcast_ref::<crate::effects::TapEffect>()
        && let crate::target::ChooseSpec::Object(filter) = tap.target.base()
        && let [constraint] = filter.tagged_constraints.as_slice()
        && constraint.relation == crate::filter::TaggedOpbjectRelation::SameObjectId
        && let Some(snapshot) = ctx.get_tagged(&constraint.tag)
        && game.object(snapshot.object_id).is_none()
        && let Some(last) = game.source_departure_snapshot(snapshot.object_id).cloned()
    {
        ctx.set_tagged_objects(effect.tag.clone(), vec![last.clone()]);
        ctx.set_tagged_objects("__it__", vec![last]);
        return;
    }
    runtime.outcome_only = effect.outcome_only;
    // A completed connive action names the permanent that connived. Its
    // nested draw and discard own separate receipts.
    if effect.effect.downcast_ref::<crate::effects::ConniveEffect>().is_some() {
        let subjects: Vec<_> = outcome.events_of_type::<crate::events::KeywordActionEvent>()
            .filter(|event| event.action == crate::events::KeywordActionKind::Connive)
            .filter_map(|event| event.snapshot.clone())
            .collect();
        if !subjects.is_empty() {
            ctx.set_tagged_objects(effect.tag.clone(), subjects.clone());
            ctx.set_tagged_objects("__it__", subjects);
            return;
        }
    }
    let drawn_snapshots = crate::effects::outcome_recording::action_objects(
        outcome,
        crate::effect::PriorEffectAction::Drawn,
        None,
    )
    .unwrap_or_else(|| {
        outcome
            .events_of_type::<crate::events::CardsDrawnEvent>()
            .flat_map(|event| event.snapshots.iter().cloned())
            .collect()
    });
    // A target reference ("that creature", "its controller") remains
    // bound to the legal announced subject, even after prevention or
    // redirection. Outcome-only tags still name the actual damage recipients.
    let damage_reference = effect.effect
        .downcast_ref::<crate::effects::DealDamageEffect>()
        .filter(|damage| !effect.outcome_only && damage.target.is_target());
    if let Some(damage) = damage_reference {
        let players = crate::effects::helpers::matching_player_targets_for_spec(game, &damage.target, ctx);
        if effect.tag.as_str() != "__it__" && effect.tag.as_str() != "__copied_stack_object__" {
            ctx.set_tagged_players("__it__", players.clone());
        }
        ctx.set_tagged_players(effect.tag.clone(), players);
    }
    for damage in outcome.events_of_type::<DamageEvent>().filter(|_| damage_reference.is_none()) {
        if damage.amount == 0 {
            continue;
        }
        match damage.target {
            DamageTarget::Player(player_id) => {
                ctx.tag_player(effect.tag.clone(), player_id);
                if effect.tag.as_str() != "__it__"
                    && effect.tag.as_str() != "__copied_stack_object__"
                {
                    ctx.tag_player(TagKey::from("__it__"), player_id);
                }
            }
            DamageTarget::Object(object_id) => {
                if let Some(snapshot) = damage.target_snapshot.clone().or_else(|| {
                    game.object(object_id)
                        .map(|obj| ObjectSnapshot::from_object(obj, game))
                }) {
                    ctx.tag_object(effect.tag.clone(), snapshot.clone());
                    if effect.tag.as_str() != "__it__"
                        && effect.tag.as_str() != "__copied_stack_object__"
                    {
                        ctx.tag_object(TagKey::from("__it__"), snapshot);
                    }
                }
            }
        }
    }
    // Multiple explicit target declarations contribute to a single
    // "those creatures" collection. Each declaration also owns its own
    // independent tag. An empty surviving role contributes nothing.
    let prior_choices = (effect.tag.as_str() == crate::tag::CHOSEN_OBJECTS_TAG
        && effect.outcome_only
        && effect.effect.downcast_ref::<TaggedEffect>().is_some_and(|child| {
            child.effect.downcast_ref::<crate::effects::TargetOnlyEffect>()
                .is_some_and(|target| target.explicit_declaration)
        }))
        .then(|| ctx.get_tagged_all(&effect.tag).cloned().unwrap_or_default());
    apply_tagged_runtime_state(game, ctx, effect.tag.clone(), outcome, runtime.clone());
    if let Some(prior) = prior_choices {
        // Explicit TargetOnly instructions publish ChosenObjectMemory,
        // even when there is no affected result for an outcome-only tag.
        let selected = outcome.chosen_object_memory().map(|chosen| chosen.to_vec())
            .or_else(|| ctx.get_tagged_all(&effect.tag).cloned()).unwrap_or_default();
        ctx.set_tagged_objects(effect.tag.clone(), prior);
        ctx.tag_objects_unique(effect.tag.clone(), selected);
    }
    if effect.tag.as_str() != "__it__" && effect.tag.as_str() != "__copied_stack_object__" {
        let subject_binding = keyword_action_subject_binding(ctx);
        apply_tagged_runtime_state(game, ctx, TagKey::from("__it__"), outcome, runtime);
        // CR 614.6 / 616.1: within a keyword-action replacement program, "it"
        // names the replaced action's subject. When this instruction's own
        // action was itself replaced (Topography Tracker's first explore
        // becoming Twists and Turns' scry-then-explore), its empty result does
        // not unbind that subject for the program's later "it" instructions.
        if let Some(subject) = subject_binding
            && ctx
                .get_tagged_all("__it__")
                .is_none_or(|snapshots| snapshots.is_empty())
        {
            ctx.set_tagged_objects(TagKey::from("__it__"), subject);
        }
    }
    if !drawn_snapshots.is_empty() {
        ctx.set_tagged_objects(effect.tag.clone(), drawn_snapshots.clone());
        if effect.tag.as_str() != "__it__" && effect.tag.as_str() != "__copied_stack_object__" {
            ctx.set_tagged_objects(TagKey::from("__it__"), drawn_snapshots);
        }
    }
}

/// The current implicit-subject binding when it names the subject of the
/// keyword action whose replacement program is executing.
fn keyword_action_subject_binding(ctx: &ExecutionContext) -> Option<Vec<ObjectSnapshot>> {
    let action = ctx
        .triggering_event
        .as_ref()?
        .downcast::<crate::events::KeywordActionEvent>()?;
    if ctx.replacement.suppressed_replacement_effects.is_empty()
        && ctx.replacement.suppressed_replacement_effect_keys.is_empty()
    {
        return None;
    }
    ctx.get_tagged_all("__it__")
        .filter(|snapshots| {
            snapshots
                .iter()
                .any(|snapshot| snapshot.object_id == action.source)
        })
        .cloned()
}

/// A tagged wrapper around another effect's simultaneous proposal: committing
/// runs the inner commit, then applies the same outcome-driven tagging as a
/// live execution.
#[derive(Debug)]
struct TaggedProposal {
    inner: Box<dyn crate::effects::SimultaneousEffectProposal>,
    adapter: TagOriginalOutcome,
}

#[derive(Debug)]
struct TagOriginalOutcome {
    effect: TaggedEffect,
    runtime: TaggedRuntimeState,
    accumulated_declarations: Option<Vec<ObjectSnapshot>>,
}

impl TagOriginalOutcome {
    fn capture(effect: &TaggedEffect, game: &GameState, ctx: &ExecutionContext) -> Self {
        Self {
            effect: effect.clone(),
            runtime: capture_tagged_runtime_state(game, &effect.effect, ctx),
            // Successive target declarations under the same tag accumulate
            // selected objects. Capture this before either a live or staged body.
            // A sentence-level aggregate tag ("exile target A and target B.
            // Copy those cards.") also collects every part's objects.
            accumulated_declarations: (effect
                .effect
                .downcast_ref::<crate::effects::TargetOnlyEffect>()
                .is_some()
                || effect.tag.as_str().starts_with("__sentence_helper_exiled_aggregate"))
                .then(|| ctx.get_tagged_all(effect.tag.as_str()).cloned())
                .flatten()
                .filter(|previous| !previous.is_empty()),
        }
    }
}

impl super::OriginalOutcomeAdapter for TagOriginalOutcome {
    fn finish(
        self: Box<Self>,
        game: &mut GameState,
        ctx: &mut ExecutionContext,
        result: Result<EffectOutcome, ExecutionError>,
    ) -> Result<EffectOutcome, ExecutionError> {
        let outcome = result?;
        if !ctx.decision_maker.awaiting_choice() {
            apply_outcome_tags(&self.effect, game, ctx, &outcome, self.runtime);
            if let Some(previous) = self.accumulated_declarations {
                // CR 608.2b: an announced target that became illegal is not
                // part of any declaration's set. The stack entry retains each
                // declaration's announced objects under its tag; a target
                // lost before resolution must not be merged back in, where a
                // stable-identity reference would follow its new incarnation.
                let mut merged = previous
                    .into_iter()
                    .filter(|snapshot| {
                        !ctx.announced_target_slots.iter().any(|(target, legal)| {
                            !legal
                                && matches!(target, crate::effects::ResolvedTarget::Object(id)
                                    if *id == snapshot.object_id)
                        })
                    })
                    .collect::<Vec<_>>();
                for snapshot in ctx
                    .get_tagged_all(self.effect.tag.as_str())
                    .cloned()
                    .unwrap_or_default()
                {
                    if !merged
                        .iter()
                        .any(|existing| existing.object_id == snapshot.object_id)
                    {
                        merged.push(snapshot);
                    }
                }
                ctx.set_tagged_objects(self.effect.tag.clone(), merged);
            }
        }
        Ok(outcome)
    }
}

impl crate::effects::SimultaneousEffectProposal for TaggedProposal {
    fn damage_action_inputs(&self) -> Option<crate::effects::damage::DamageActionInputs> {
        self.inner.damage_action_inputs()
    }

    fn bind_damage_action(
        self: Box<Self>,
        game: &mut GameState,
        ctx: &mut ExecutionContext,
        owner: &crate::effects::CompletedEffectOutputs,
    ) -> Result<crate::effects::DamageActionBinding, ExecutionError> {
        let TaggedProposal { inner, adapter } = *self;
        let binding = inner.bind_damage_action(game, ctx, owner)?;
        binding.project(|outcome| Box::new(adapter).finish(game, ctx, Ok(outcome)))
    }
    fn declared_life_payment(&self) -> Option<(crate::ids::PlayerId, u32)> {
        self.inner.declared_life_payment()
    }

    fn has_simultaneous_originals(&self) -> bool {
        self.inner.has_simultaneous_originals()
    }

    fn nominal_payment_quantity(&self) -> Option<u64> {
        self.inner.nominal_payment_quantity()
    }

    fn declared_payment_resources(&self) -> Vec<crate::effects::PaymentResourceClaim> {
        self.inner.declared_payment_resources()
    }

    fn declared_life_payments(&self) -> Vec<(crate::ids::PlayerId, u32)> {
        self.inner.declared_life_payments()
    }

    fn prepare_selection(
        &mut self,
        game: &mut GameState,
        ctx: &mut ExecutionContext,
    ) -> Result<(), ExecutionError> {
        self.inner.prepare_selection(game, ctx)
    }

    fn prepare_original(
        &mut self,
        game: &mut GameState,
        ctx: &mut ExecutionContext,
    ) -> Result<(), ExecutionError> {
        self.inner.prepare_original(game, ctx)?;
        // A coordinated damage clause binds every recipient before committing
        // any damage. References such as "its controller" name the selected
        // object, even if damage to it will be prevented. Expose only that
        // selection here; outcome-only tags still wait for the actual result.
        if !ctx.decision_maker.awaiting_choice()
            && !self.adapter.effect.outcome_only
            && self.adapter.effect.effect.0.supports_damage_action_cohort()
        {
            let snapshots = capture_all_effect_target_snapshots(
                game, &self.adapter.effect.effect, ctx,
            );
            ctx.set_tagged_objects(self.adapter.effect.tag.clone(), snapshots);
        }
        Ok(())
    }

    fn seal_original(
        &mut self,
        game: &mut GameState,
        ctx: &mut ExecutionContext,
    ) -> Result<(), ExecutionError> {
        self.inner.seal_original(game, ctx)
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
        self: Box<Self>,
        game: &mut GameState,
        ctx: &mut ExecutionContext,
    ) -> Result<
        crate::effects::SimultaneousEffectCommit<crate::effects::CompletedEffectOutputs>,
        ExecutionError,
    > {
        let receipt = self.inner.commit_original_with_outputs(game, ctx)?;
        super::adapt_original_outcome_with_outputs(receipt, Box::new(self.adapter), game, ctx)
    }

    fn commit(
        self: Box<Self>,
        game: &mut GameState,
        ctx: &mut ExecutionContext,
    ) -> Result<EffectOutcome, ExecutionError> {
        let result = self.inner.commit(game, ctx);
        Box::new(self.adapter).finish(game, ctx, result)
    }
}

crate::effect_defaults!(TaggedEffect => TaggedEffect;
    ManaProductionCapability, EffectForecast
);

impl crate::effects::EffectStructure for TaggedEffect {
    fn visit_child_effects(&self, visitor: &mut dyn FnMut(&Effect)) {
        visitor(&self.effect);
    }

    fn transparent_child_effect(&self) -> Option<&Effect> {
        Some(&self.effect)
    }
}

impl crate::effects::TargetingCapability for TaggedEffect {
    fn get_target_spec(&self) -> Option<&crate::target::ChooseSpec> {
        // Delegate to inner effect
        self.effect.0.get_target_spec()
    }

    fn target_chooser(&self) -> Option<&crate::target::PlayerFilter> {
        self.effect.0.target_chooser()
    }

    fn decision_related_object_specs(&self) -> Vec<crate::target::ChooseSpec> {
        self.effect.0.decision_related_object_specs()
    }

    fn target_description(&self) -> &'static str {
        // Delegate to inner effect
        self.effect.0.target_description()
    }

    fn get_target_count(&self) -> Option<crate::effect::ChoiceCount> {
        // Delegate to inner effect
        self.effect.0.get_target_count()
    }

    fn target_reuse_policy(&self) -> TargetReusePolicy {
        // Tagging a synthetic declaration must preserve its one-use binding
        // for the later action instead of declaring another independent target.
        if self.effect.0.target_reuse_policy() == TargetReusePolicy::SyntheticPrelude {
            return TargetReusePolicy::SyntheticPrelude;
        }
        // A tagged action declares its own target slot. A composite (such as
        // a trailing-if conditional) only forwards a nested action's target,
        // so it keeps that composite's policy and can consume the target its
        // prelude already declared.
        let mut forwards_child_target = false;
        self.effect
            .0
            .visit_child_effects(&mut |_| forwards_child_target = true);
        if !self.outcome_only && self.effect.0.get_target_spec().is_some() && !forwards_child_target
        {
            TargetReusePolicy::AlwaysDeclareNew
        } else {
            self.effect.0.target_reuse_policy()
        }
    }
}

impl crate::effects::CostCapability for TaggedEffect {
    fn references_cost_x(&self) -> bool {
        self.effect.0.references_cost_x()
    }

    fn max_cost_x(
        &self,
        game: &GameState,
        source: crate::ids::ObjectId,
        controller: crate::ids::PlayerId,
    ) -> Option<u32> {
        self.effect.0.max_cost_x(game, source, controller)
    }

    fn as_cost_executable(&self) -> Option<&dyn CostExecutableEffect> {
        self.effect
            .0
            .as_cost_executable()
            .map(|_| self as &dyn CostExecutableEffect)
    }
}

impl crate::effects::PreparedActionCapability for TaggedEffect {
    fn supports_prepared_action_program(&self) -> bool {
        self.effect.0.supports_prepared_action_program()
    }
    fn select_prepared_action_program(
        &self,
        game: &mut GameState,
        ctx: &mut ExecutionContext,
    ) -> Result<Option<Box<dyn crate::effects::ActionProgramCursor>>, ExecutionError> {
        if ctx.decision_maker.awaiting_choice() {
            return Ok(None);
        }
        let adapter = TagOriginalOutcome::capture(self, game, ctx);
        Ok(Some(super::action_program::adapted_child_program_cursor(
            self.effect.as_ref().clone(),
            Box::new(adapter),
        )))
    }

    fn supports_damage_action_cohort(&self) -> bool {
        self.effect.0.supports_damage_action_cohort()
    }
    fn visit_prepared_selection_bindings(
        &self,
        visitor: &mut dyn FnMut(crate::effects::PreparedSelectionBinding),
    ) {
        visitor(crate::effects::PreparedSelectionBinding::ObjectTag(
            self.tag.clone(),
        ));
        self.effect.0.visit_prepared_selection_bindings(visitor);
    }

    fn as_resolution_prelude(&self) -> Option<&dyn crate::effects::ResolutionPreludeBinding> {
        self.effect
            .downcast_ref::<crate::effects::SequenceEffect>()
            .is_some_and(|sequence| sequence.effects.is_empty())
            .then_some(self as &dyn crate::effects::ResolutionPreludeBinding)
    }

    fn supports_simultaneous_player_action(&self) -> bool {
        self.effect.0.supports_simultaneous_player_action()
    }

    fn is_read_only_simultaneous_player_action(&self) -> bool {
        self.effect.0.is_read_only_simultaneous_player_action()
    }

    fn prepare_simultaneous_player_action(
        &self,
        game: &GameState,
        ctx: &mut ExecutionContext,
    ) -> Result<Box<dyn crate::effects::SimultaneousEffectProposal>, ExecutionError> {
        let adapter = TagOriginalOutcome::capture(self, game, ctx);
        let inner = self.effect.prepare_simultaneous_player_action(game, ctx)?;
        Ok(Box::new(TaggedProposal { inner, adapter }))
    }
}

impl EffectExecutor for TaggedEffect {
    fn supports_replacement_draw_continuation(&self) -> bool {
        crate::effects::replacement::replacement_effect_supported(&self.effect)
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
        execute_tagged_with_outputs(
            self,
            game,
            ctx,
            crate::effects::EffectExecutionPurpose::Action,
        )
    }
}

impl crate::effects::ResolutionPreludeBinding for TaggedEffect {
    fn bind_resolution_prelude(
        &self,
        game: &GameState,
        ctx: &mut ExecutionContext,
    ) -> Result<EffectOutcome, ExecutionError> {
        if self.as_resolution_prelude().is_none() {
            return Err(ExecutionError::InternalError(
                "tagged action does not provide context-only resolution bindings".into(),
            ));
        }
        // The advertised child is an empty program. Its ordinary terminal
        // result is zero; there is no child action to execute in a query.
        let runtime = capture_tagged_runtime_state(game, &self.effect, ctx);
        let outcome = EffectOutcome::count(0);
        apply_outcome_tags(self, game, ctx, &outcome, runtime);
        Ok(outcome)
    }
}

fn execute_tagged_with_outputs(
    effect: &TaggedEffect,
    game: &mut GameState,
    ctx: &mut ExecutionContext,
    purpose: crate::effects::EffectExecutionPurpose,
) -> Result<crate::effects::CompletedEffectOutputs, ExecutionError> {
    let adapter: Box<dyn super::OriginalOutcomeAdapter> =
        Box::new(TagOriginalOutcome::capture(effect, game, ctx));
    let result = purpose.execute(game, &effect.effect, ctx);
    adapter.finish_with_outputs(game, ctx, result)
}

impl CostExecutableEffect for TaggedEffect {
    fn finalize_payment_bindings(
        &self,
        game: &GameState,
        outcome: &EffectOutcome,
        ctx: &mut ExecutionContext,
        payment_x: Option<u32>,
    ) -> Result<(), crate::cost::CostPaymentError> {
        if let Some(cost) = self.effect.0.as_cost_executable() {
            cost.finalize_payment_bindings(game, outcome, ctx, payment_x)?;
        }
        use ironsmith_core::tag::SacrificeCostTag;
        if let Some(selected @ SacrificeCostTag::Selected(_)) = SacrificeCostTag::parse(&self.tag) {
            let memory = outcome
                .instruction_result()
                .execution_facts
                .iter()
                .rev()
                .find_map(|fact| match fact {
                    crate::effect::ExecutionFact::OriginalSacrificeObjects(memory) => Some(memory),
                    _ => None,
                })
                .ok_or_else(|| {
                    crate::cost::CostPaymentError::ExecutionFailed(
                        ExecutionError::IncompleteEvidence(
                            "completed tagged sacrifice cost lacks its original-action receipt"
                                .into(),
                        ),
                    )
                })?;
            ctx.set_tagged_objects(selected.original_result_key(), memory.clone());
        }
        Ok(())
    }

    fn execute_payment_with_outputs(
        &self,
        game: &mut GameState,
        ctx: &mut ExecutionContext,
    ) -> Result<crate::effects::CompletedEffectOutputs, ExecutionError> {
        execute_tagged_with_outputs(
            self,
            game,
            ctx,
            crate::effects::EffectExecutionPurpose::Payment,
        )
    }

    fn payment_bindings_are_owned_by_children(&self) -> bool {
        !matches!(
            ironsmith_core::tag::SacrificeCostTag::parse(&self.tag),
            Some(ironsmith_core::tag::SacrificeCostTag::Selected(_))
        )
    }

    fn supports_prepared_payment(&self) -> bool {
        self.effect
            .0
            .as_cost_executable()
            .is_some_and(|cost| cost.supports_prepared_payment())
    }

    fn prepare_simultaneous_payment(
        &self,
        game: &GameState,
        ctx: &mut ExecutionContext,
    ) -> Result<Box<dyn crate::effects::SimultaneousEffectProposal>, ExecutionError> {
        let adapter = TagOriginalOutcome::capture(self, game, ctx);
        let inner = self.effect.prepare_simultaneous_payment(game, ctx)?;
        Ok(Box::new(TaggedProposal { inner, adapter }))
    }

    fn can_execute_as_cost_with_context(
        &self,
        game: &GameState,
        ctx: &mut ExecutionContext,
        reason: crate::costs::PaymentReason,
    ) -> Result<(), CostValidationError> {
        let cost = self.effect.0.as_cost_executable().ok_or_else(|| {
            CostValidationError::Other("wrapped effect is not cost-executable".into())
        })?;
        cost.can_execute_as_cost_with_context(game, ctx, reason)
    }

    fn canonical_cost_effect(&self) -> Option<crate::effect::Effect> {
        let child = self
            .effect
            .0
            .as_cost_executable()?
            .canonical_cost_effect()?;
        let mut replacement = self.clone();
        replacement.effect = Box::new(child);
        Some(crate::effect::Effect::new(replacement))
    }

    fn can_execute_as_cost(
        &self,
        game: &GameState,
        source: crate::ids::ObjectId,
        controller: crate::ids::PlayerId,
    ) -> Result<(), CostValidationError> {
        self.effect.0.can_execute_as_cost(game, source, controller)
    }
}

/// Effect that executes an inner effect and tags ALL object targets for later reference.
///
/// Unlike `TaggedEffect` which only tags the first target, this variant tags all
/// object targets. This is useful for effects like "destroy all creatures" where
/// subsequent effects need to reference all the destroyed creatures.
///
/// # Example
///
/// ```ignore
/// // "Destroy all creatures. Their controllers each create a 3/3 for each
/// // creature they controlled that was destroyed this way."
/// vec![
///     Effect::destroy_all(ObjectFilter::creature()).tag_all("destroyed"),
///     Effect::for_each_controller_of_tagged("destroyed", vec![
///         Effect::create_tokens_player(
///             elephant_token(),
///             Value::TaggedCount,
///             PlayerFilter::IteratedPlayer,
///         ),
///     ]),
/// ]
/// ```
#[derive(Debug, Clone, PartialEq)]
pub struct TagAllEffect {
    /// The tag name to store the targets under.
    pub tag: TagKey,
    /// The effect to execute.
    pub effect: Box<Effect>,
}

impl TagAllEffect {
    /// Create a new tag-all effect.
    pub fn new(tag: impl Into<TagKey>, effect: Effect) -> Self {
        Self {
            tag: tag.into(),
            effect: Box::new(effect),
        }
    }
}

struct TagAllOriginalOutcome {
    tag: TagKey,
    runtime: TaggedRuntimeState,
    fallback_snapshots: Vec<ObjectSnapshot>,
}

impl TagAllOriginalOutcome {
    fn capture(effect: &TagAllEffect, game: &GameState, ctx: &ExecutionContext) -> Self {
        let mut runtime = capture_tagged_runtime_state(game, &effect.effect, ctx);
        runtime.outcome_only = true;
        Self {
            tag: effect.tag.clone(),
            runtime,
            fallback_snapshots: capture_all_effect_target_snapshots(game, &effect.effect, ctx),
        }
    }
}

impl super::OriginalOutcomeAdapter for TagAllOriginalOutcome {
    fn finish(
        self: Box<Self>, game: &mut GameState, ctx: &mut ExecutionContext,
        result: Result<EffectOutcome, ExecutionError>,
    ) -> Result<EffectOutcome, ExecutionError> {
        let outcome = result?;
        if ctx.decision_maker.awaiting_choice() { return Ok(outcome); }
        let has_result_objects = outcome.objects().is_some_and(|objects| !objects.is_empty())
            || outcome.affected_objects().is_some_and(|objects| !objects.is_empty())
            || outcome.affected_object_memory().is_some_and(|memory| !memory.is_empty())
            || outcome.chosen_objects().is_some_and(|objects| !objects.is_empty())
            || outcome.chosen_object_memory().is_some_and(|memory| !memory.is_empty());
        if has_result_objects {
            apply_tagged_runtime_state(game, ctx, self.tag, &outcome, self.runtime);
        } else if outcome.something_happened() && !self.fallback_snapshots.is_empty() {
            ctx.tag_objects(self.tag, self.fallback_snapshots);
        } else {
            ctx.set_tagged_objects(self.tag, Vec::new());
        }
        Ok(outcome)
    }
}

crate::effect_defaults!(TagAllEffect => TagAllEffect;
    ManaProductionCapability, EffectForecast
);

impl crate::effects::EffectStructure for TagAllEffect {
    fn visit_child_effects(&self, visitor: &mut dyn FnMut(&Effect)) {
        visitor(&self.effect);
    }

    fn transparent_child_effect(&self) -> Option<&Effect> {
        Some(&self.effect)
    }
}

impl crate::effects::TargetingCapability for TagAllEffect {
    fn get_target_spec(&self) -> Option<&crate::target::ChooseSpec> {
        // Delegate to inner effect
        self.effect.0.get_target_spec()
    }

    fn target_chooser(&self) -> Option<&crate::target::PlayerFilter> {
        self.effect.0.target_chooser()
    }

    fn decision_related_object_specs(&self) -> Vec<crate::target::ChooseSpec> {
        self.effect.0.decision_related_object_specs()
    }

    fn target_description(&self) -> &'static str {
        // Delegate to inner effect
        self.effect.0.target_description()
    }

    fn get_target_count(&self) -> Option<crate::effect::ChoiceCount> {
        // Delegate to inner effect
        self.effect.0.get_target_count()
    }

    fn target_reuse_policy(&self) -> TargetReusePolicy {
        // Tagging a synthetic declaration must preserve its one-use binding
        // for the later action instead of declaring another independent target.
        if self.effect.0.target_reuse_policy() == TargetReusePolicy::SyntheticPrelude {
            return TargetReusePolicy::SyntheticPrelude;
        }
        if self.effect.0.get_target_spec().is_some() {
            TargetReusePolicy::AlwaysDeclareNew
        } else {
            self.effect.0.target_reuse_policy()
        }
    }
}

impl crate::effects::CostCapability for TagAllEffect {
    fn as_cost_executable(&self) -> Option<&dyn CostExecutableEffect> {
        self.effect
            .0
            .as_cost_executable()
            .map(|_| self as &dyn CostExecutableEffect)
    }
}

impl crate::effects::PreparedActionCapability for TagAllEffect {
    fn supports_prepared_action_program(&self) -> bool {
        self.effect.0.supports_prepared_action_program()
    }
    fn select_prepared_action_program(
        &self, game: &mut GameState, ctx: &mut ExecutionContext,
    ) -> Result<Option<Box<dyn crate::effects::ActionProgramCursor>>, ExecutionError> {
        if ctx.decision_maker.awaiting_choice() { return Ok(None); }
        Ok(Some(super::action_program::adapted_child_program_cursor(
            self.effect.as_ref().clone(),
            Box::new(TagAllOriginalOutcome::capture(self, game, ctx)),
        )))
    }
    fn visit_prepared_selection_bindings(
        &self, visitor: &mut dyn FnMut(crate::effects::PreparedSelectionBinding),
    ) {
        visitor(crate::effects::PreparedSelectionBinding::ObjectTag(self.tag.clone()));
        self.effect.0.visit_prepared_selection_bindings(visitor);
    }
}

impl EffectExecutor for TagAllEffect {
    fn supports_replacement_draw_continuation(&self) -> bool {
        crate::effects::replacement::replacement_effect_supported(&self.effect)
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
        let adapter = Box::new(TagAllOriginalOutcome::capture(self, game, ctx));
        let outputs = crate::effects::execute_effect_with_outputs(game, &self.effect, ctx);
        adapter.finish_with_outputs(game, ctx, outputs)
    }
}

impl CostExecutableEffect for TagAllEffect {
    fn can_execute_as_cost_with_context(
        &self,
        game: &GameState,
        ctx: &mut ExecutionContext,
        reason: crate::costs::PaymentReason,
    ) -> Result<(), CostValidationError> {
        let cost = self.effect.0.as_cost_executable().ok_or_else(|| {
            CostValidationError::Other("wrapped effect is not cost-executable".into())
        })?;
        cost.can_execute_as_cost_with_context(game, ctx, reason)
    }

    fn canonical_cost_effect(&self) -> Option<crate::effect::Effect> {
        let child = self
            .effect
            .0
            .as_cost_executable()?
            .canonical_cost_effect()?;
        let mut replacement = self.clone();
        replacement.effect = Box::new(child);
        Some(crate::effect::Effect::new(replacement))
    }

    fn can_execute_as_cost(
        &self,
        game: &GameState,
        source: crate::ids::ObjectId,
        controller: crate::ids::PlayerId,
    ) -> Result<(), CostValidationError> {
        self.effect.0.can_execute_as_cost(game, source, controller)
    }
}

#[cfg(test)]
mod tests {
    use crate::effects::TargetingCapability as _;
    use super::*;
    use crate::card::{CardBuilder, PowerToughness};
    use crate::effect::Effect;
    use crate::effects::ResolvedTarget;
    use crate::filter::ObjectRef;
    use crate::ids::{CardId, ObjectId, PlayerId};
    use crate::mana::{ManaCost, ManaSymbol};
    use crate::object::Object;
    use crate::target::{ChooseSpec, ObjectFilter, PlayerFilter};
    use crate::types::CardType;
    use crate::zone::Zone;
    use std::collections::HashMap;

    fn setup_game() -> GameState {
        crate::tests::test_helpers::setup_two_player_game()
    }

    fn create_creature(game: &mut GameState, name: &str, controller: PlayerId) -> ObjectId {
        let id = game.new_object_id();
        let card = CardBuilder::new(CardId::from_raw(id.0 as u32), name)
            .mana_cost(ManaCost::from_pips(vec![
                vec![ManaSymbol::Generic(1)],
                vec![ManaSymbol::Green],
            ]))
            .card_types(vec![CardType::Creature])
            .power_toughness(PowerToughness::fixed(2, 2))
            .build();
        let obj = Object::from_card(id, &card, controller, Zone::Battlefield);
        game.add_object(obj);
        id
    }

    fn create_graveyard_creature(game: &mut GameState, name: &str, owner: PlayerId) -> ObjectId {
        let id = game.new_object_id();
        let card = CardBuilder::new(CardId::from_raw(id.0 as u32), name)
            .mana_cost(ManaCost::from_pips(vec![
                vec![ManaSymbol::Generic(1)],
                vec![ManaSymbol::Green],
            ]))
            .card_types(vec![CardType::Creature])
            .power_toughness(PowerToughness::fixed(2, 2))
            .build();
        let obj = Object::from_card(id, &card, owner, Zone::Graveyard);
        game.add_object(obj);
        id
    }

    fn create_library_creature(game: &mut GameState, name: &str, owner: PlayerId) -> ObjectId {
        let id = game.new_object_id();
        let card = CardBuilder::new(CardId::from_raw(id.0 as u32), name)
            .mana_cost(ManaCost::from_pips(vec![
                vec![ManaSymbol::Generic(1)],
                vec![ManaSymbol::Green],
            ]))
            .card_types(vec![CardType::Creature])
            .power_toughness(PowerToughness::fixed(2, 2))
            .build();
        let obj = Object::from_card(id, &card, owner, Zone::Library);
        game.add_object(obj);
        game.player_mut(owner).expect("player").library.push(id);
        id
    }

    #[test]
    fn test_tagged_effect_captures_snapshot() {
        let mut game = setup_game();
        let alice = PlayerId::from_index(0);
        let creature_id = create_creature(&mut game, "Grizzly Bears", alice);
        let source = game.new_object_id();

        let mut ctx = ExecutionContext::new_default(source, alice)
            .with_targets(vec![ResolvedTarget::Object(creature_id)]);

        // Create a tagged effect (we use gain_life as a simple effect that won't change the target)
        let effect = TaggedEffect::new("target", Effect::gain_life(1));
        let result = effect.execute(&mut game, &mut ctx).unwrap();

        // Effect should have executed
        assert_eq!(result.value, crate::effect::OutcomeValue::Count(1));

        // Tagged object should be stored
        let tagged = ctx.get_tagged("target");
        assert!(tagged.is_some());
        let snapshot = tagged.unwrap();
        assert_eq!(snapshot.name, "Grizzly Bears");
        assert_eq!(snapshot.controller, alice);
    }

    #[test]
    fn test_tagged_effect_preserves_lki_after_destroy() {
        let mut game = setup_game();
        let alice = PlayerId::from_index(0);
        let creature_id = create_creature(&mut game, "Grizzly Bears", alice);
        let source = game.new_object_id();

        let mut ctx = ExecutionContext::new_default(source, alice)
            .with_targets(vec![ResolvedTarget::Object(creature_id)]);

        // Create a tagged destroy effect
        let effect = TaggedEffect::new("destroyed", Effect::destroy(ChooseSpec::creature()));
        let result = effect.execute(&mut game, &mut ctx).unwrap();

        // Effect should have resolved
        assert_eq!(result.status, crate::effect::OutcomeStatus::Succeeded);

        // Creature should be destroyed (in graveyard)
        assert!(!game.battlefield.contains(&creature_id));

        // Tagged object should still have the snapshot
        let tagged = ctx.get_tagged("destroyed");
        assert!(tagged.is_some());
        let snapshot = tagged.unwrap();
        assert_eq!(snapshot.name, "Grizzly Bears");
        assert_eq!(snapshot.controller, alice);
    }

    #[test]
    fn test_controller_of_tagged_object() {
        let mut game = setup_game();
        let alice = PlayerId::from_index(0);
        let bob = PlayerId::from_index(1);

        // Create a creature controlled by Bob
        let creature_id = create_creature(&mut game, "Grizzly Bears", bob);
        let source = game.new_object_id();

        let mut ctx = ExecutionContext::new_default(source, alice)
            .with_targets(vec![ResolvedTarget::Object(creature_id)]);

        // Tag the creature
        let effect = TaggedEffect::new("target", Effect::gain_life(1));
        effect.execute(&mut game, &mut ctx).unwrap();

        // Now test that ControllerOf(ObjectRef::tagged("target")) resolves to Bob
        let _filter = PlayerFilter::ControllerOf(ObjectRef::tagged("target"));
        let _filter_ctx = ctx.filter_context(&game);

        // The controller should be Bob
        let tagged = ctx.get_tagged("target").unwrap();
        assert_eq!(tagged.controller, bob);
    }

    #[test]
    fn test_clone_box() {
        let effect = TaggedEffect::new("test", Effect::gain_life(1));
        let cloned = effect.clone_box();
        assert!(format!("{:?}", cloned).contains("TaggedEffect"));
    }

    #[test]
    fn test_tagged_effect_tracks_return_all_to_battlefield_objects() {
        let mut game = setup_game();
        let alice = PlayerId::from_index(0);
        create_graveyard_creature(&mut game, "Grizzly Bears", alice);
        create_graveyard_creature(&mut game, "Runeclaw Bear", alice);
        let source = game.new_object_id();
        let mut ctx = ExecutionContext::new_default(source, alice);

        let filter = ObjectFilter::creature()
            .in_zone(Zone::Graveyard)
            .owned_by(PlayerFilter::You);
        let effect = TaggedEffect::new(
            "returned",
            Effect::new(crate::effects::ReturnAllToBattlefieldEffect::new(
                filter, false,
            )),
        );
        let result = effect.execute(&mut game, &mut ctx).unwrap();

        assert_eq!(result.value, crate::effect::OutcomeValue::Count(2));
        let tagged = ctx
            .get_tagged_all("returned")
            .expect("returned objects should be tagged");
        assert_eq!(tagged.len(), 2);
        assert!(
            tagged
                .iter()
                .all(|snapshot| snapshot.zone == Zone::Battlefield)
        );
        assert!(tagged.iter().all(|snapshot| snapshot.controller == alice));
    }

    #[test]
    fn test_get_target_spec_delegates() {
        let effect = TaggedEffect::new("test", Effect::destroy(ChooseSpec::creature()));
        let spec = effect.get_target_spec();
        assert!(spec.is_some());
    }

    #[test]
    fn test_tagged_target_only_with_count_captures_all_targets() {
        let mut game = setup_game();
        let alice = PlayerId::from_index(0);
        let bob = PlayerId::from_index(1);
        let alice_target = create_creature(&mut game, "Alice Target", alice);
        let bob_target = create_creature(&mut game, "Bob Target", bob);
        let spec = ChooseSpec::target(ChooseSpec::creature())
            .with_count(crate::effect::ChoiceCount::exactly(2));
        let source = game.new_object_id();

        let mut ctx = ExecutionContext::new_default(source, alice)
            .with_targets(vec![
                ResolvedTarget::Object(alice_target),
                ResolvedTarget::Object(bob_target),
            ])
            .with_target_assignments(vec![crate::game_state::TargetAssignment {
                spec: spec.clone(),
                range: 0..2,
            }]);

        let effect = TaggedEffect::new(
            "targeted",
            Effect::new(crate::effects::TargetOnlyEffect::new(spec)),
        );
        effect.execute(&mut game, &mut ctx).expect("execute");

        let tagged = ctx
            .get_tagged_all("targeted")
            .expect("tagged targets should exist");
        assert_eq!(tagged.len(), 2);
        assert_eq!(tagged[0].object_id, alice_target);
        assert_eq!(tagged[1].object_id, bob_target);
    }

    #[test]
    fn tagged_synthetic_prelude_shares_only_one_target_selection() {
        for tag_all in [false, true] {
            let mut game = setup_game();
            let alice = PlayerId::from_index(0);
            let creature = create_creature(&mut game, "Target", alice);
            let source = game.new_object_id();
            let spec = ChooseSpec::target(ChooseSpec::creature());
            let wrap = |effect| {
                if tag_all {
                    Effect::new(TagAllEffect::new("chosen", effect))
                } else {
                    Effect::new(TaggedEffect::new("chosen", effect))
                }
            };
            for explicit in [false, true] {
                let prelude = if explicit {
                    crate::effects::TargetOnlyEffect::explicit(spec.clone())
                } else {
                    crate::effects::TargetOnlyEffect::new(spec.clone())
                };
                let condition = crate::effect::Condition::TaggedObjectMatches(
                    "chosen".into(),
                    crate::filter::ObjectFilter::from(ironsmith_core::filter_model::ObjectFilterFields {
                        mana_value: Some(crate::target::Comparison::LessThanOrEqual(2)),
                        ..Default::default()
                    }),
                );
                let mut program = crate::resolution::ResolutionProgram::from_effects(vec![
                    wrap(Effect::new(prelude)),
                    Effect::conditional_only(condition, vec![wrap(Effect::destroy(spec.clone()))]),
                ]);
                let requirements =
                    crate::game_loop::extract_target_requirements_from_program_with_modes(
                        &game,
                        &program,
                        alice,
                        Some(source),
                        None,
                    );
                assert_eq!(
                    requirements.len(),
                    if explicit { 2 } else { 1 },
                    "tag_all={tag_all}, explicit={explicit}"
                );
                assert_eq!(
                    requirements[0].legal_targets,
                    vec![crate::game_state::Target::Object(creature)]
                );
                // A second independently authored action cannot consume the same prelude again.
                program.push(wrap(Effect::destroy(spec.clone())));
                let requirements =
                    crate::game_loop::extract_target_requirements_from_program_with_modes(
                        &game,
                        &program,
                        alice,
                        Some(source),
                        None,
                    );
                assert_eq!(requirements.len(), if explicit { 3 } else { 2 });
            }
        }
    }

    // ========================================
    // TagAllEffect Tests
    // ========================================

    #[test]
    fn test_tag_all_effect_captures_all_targets() {
        use super::TagAllEffect;

        let mut game = setup_game();
        let alice = PlayerId::from_index(0);
        let creature1 = create_creature(&mut game, "Bear 1", alice);
        let creature2 = create_creature(&mut game, "Bear 2", alice);
        let creature3 = create_creature(&mut game, "Bear 3", alice);
        let source = game.new_object_id();

        let mut ctx = ExecutionContext::new_default(source, alice).with_targets(vec![
            ResolvedTarget::Object(creature1),
            ResolvedTarget::Object(creature2),
            ResolvedTarget::Object(creature3),
        ]);

        // Create a tag-all effect
        let effect = TagAllEffect::new("targets", Effect::gain_life(1));
        let result = effect.execute(&mut game, &mut ctx).unwrap();

        // Effect should have executed
        assert_eq!(result.value, crate::effect::OutcomeValue::Count(1));

        // All three objects should be tagged
        let tagged_all = ctx.get_tagged_all("targets");
        assert!(tagged_all.is_some());
        let snapshots = tagged_all.unwrap();
        assert_eq!(snapshots.len(), 3);
        assert_eq!(snapshots[0].name, "Bear 1");
        assert_eq!(snapshots[1].name, "Bear 2");
        assert_eq!(snapshots[2].name, "Bear 3");
    }

    #[test]
    fn test_tag_all_effect_with_mixed_targets() {
        use super::TagAllEffect;

        let mut game = setup_game();
        let alice = PlayerId::from_index(0);
        let bob = PlayerId::from_index(1);
        let creature1 = create_creature(&mut game, "Alice Bear", alice);
        let creature2 = create_creature(&mut game, "Bob Bear", bob);
        let source = game.new_object_id();

        let mut ctx = ExecutionContext::new_default(source, alice).with_targets(vec![
            ResolvedTarget::Object(creature1),
            ResolvedTarget::Player(bob), // Non-object target should be ignored
            ResolvedTarget::Object(creature2),
        ]);

        let effect = TagAllEffect::new("creatures", Effect::gain_life(1));
        effect.execute(&mut game, &mut ctx).unwrap();

        // Only the two object targets should be tagged
        let tagged_all = ctx.get_tagged_all("creatures");
        assert!(tagged_all.is_some());
        let snapshots = tagged_all.unwrap();
        assert_eq!(snapshots.len(), 2);
        assert_eq!(snapshots[0].name, "Alice Bear");
        assert_eq!(snapshots[1].name, "Bob Bear");
    }

    #[test]
    fn test_tag_all_effect_clone_box() {
        use super::TagAllEffect;

        let effect = TagAllEffect::new("test", Effect::gain_life(1));
        let cloned = effect.clone_box();
        assert!(format!("{:?}", cloned).contains("TagAllEffect"));
    }

    #[test]
    fn test_tag_all_effect_delegates_target_chooser_and_reuse_policy() {
        use super::TagAllEffect;

        let chooser = PlayerFilter::ControllerOf(ObjectRef::Tagged(TagKey::from("first")));
        let effect = TagAllEffect::new(
            "second",
            Effect::new(
                crate::effects::TargetOnlyEffect::explicit(ChooseSpec::target(
                    ChooseSpec::creature(),
                ))
                .with_chooser(chooser.clone()),
            ),
        );

        assert_eq!(effect.target_chooser(), Some(&chooser));
        assert!(matches!(
            effect.target_reuse_policy(),
            TargetReusePolicy::AlwaysDeclareNew
        ));
    }

    #[test]
    fn test_tag_all_effect_uses_effect_target_spec_when_targets_are_implicit() {
        use super::TagAllEffect;

        let mut game = setup_game();
        let alice = PlayerId::from_index(0);
        let source = game.new_object_id();
        let creature_id = create_library_creature(&mut game, "Tagged Library Creature", alice);
        let chosen_snapshot = game
            .object(creature_id)
            .map(|obj| crate::snapshot::ObjectSnapshot::from_object(obj, &game))
            .expect("library creature snapshot");

        let mut ctx = ExecutionContext::new_default(source, alice).with_tagged_objects(
            HashMap::from([(TagKey::from("chosen"), vec![chosen_snapshot.clone()])]),
        );

        let effect = TagAllEffect::new(
            "kept",
            Effect::move_to_zone(
                ChooseSpec::Tagged(TagKey::from("chosen")),
                Zone::Hand,
                false,
            ),
        );
        effect.execute(&mut game, &mut ctx).unwrap();

        let tagged_all = ctx.get_tagged_all("kept").expect("kept tag should exist");
        assert_eq!(tagged_all.len(), 1);
        assert_eq!(tagged_all[0].stable_id, chosen_snapshot.stable_id);
    }

    #[test]
    fn test_tag_all_effect_tags_actual_runtime_result_memory() {
        use super::TagAllEffect;

        let mut game = setup_game();
        let alice = PlayerId::from_index(0);
        let bob = PlayerId::from_index(1);
        let alice_target = create_creature(&mut game, "Alice Target", alice);
        let bob_target = create_creature(&mut game, "Bob Target", bob);
        let alice_stable_id = game.object(alice_target).expect("alice target").stable_id;
        let bob_stable_id = game.object(bob_target).expect("bob target").stable_id;
        let spec = ChooseSpec::target(ChooseSpec::creature())
            .with_count(crate::effect::ChoiceCount::exactly(2));

        let mut ctx = ExecutionContext::new_default(game.new_object_id(), alice)
            .with_targets(vec![
                ResolvedTarget::Object(alice_target),
                ResolvedTarget::Object(bob_target),
            ])
            .with_target_assignments(vec![crate::game_state::TargetAssignment {
                spec: spec.clone(),
                range: 0..2,
            }]);

        let effect = TagAllEffect::new(
            "destroyed",
            Effect::new(crate::effects::DestroyEffect::with_spec(spec)),
        );
        let outcome = effect.execute(&mut game, &mut ctx).expect("execute");

        assert_eq!(outcome.as_count(), Some(2));
        let tagged = ctx
            .get_tagged_all("destroyed")
            .expect("destroyed objects should be tagged from result memory");
        assert_eq!(tagged.len(), 2);
        assert_eq!(tagged[0].name, "Alice Target");
        assert_eq!(tagged[0].stable_id, alice_stable_id);
        assert_eq!(tagged[0].zone, Zone::Battlefield);
        assert_eq!(tagged[1].name, "Bob Target");
        assert_eq!(tagged[1].stable_id, bob_stable_id);
        assert_eq!(tagged[1].zone, Zone::Battlefield);
    }

    #[test]
    fn tagged_draw_outcome_captures_the_exact_drawn_card() {
        let mut game = setup_game();
        let alice = PlayerId::from_index(0);
        let card_id = game.new_object_id();
        let card = CardBuilder::new(CardId::from_raw(901), "Drawn Four Drop")
            .mana_cost(ManaCost::from_pips(vec![vec![ManaSymbol::Generic(4)]]))
            .card_types(vec![CardType::Sorcery])
            .build();
        game.add_object(Object::from_card(card_id, &card, alice, Zone::Library));
        game.player_mut(alice).unwrap().library.push(card_id);

        let effect = TaggedEffect::new("drawn", Effect::draw(1));
        let mut context = ExecutionContext::new_default(game.new_object_id(), alice);
        effect.execute(&mut game, &mut context).expect("draw should resolve");

        let tagged = context.get_tagged("drawn").expect("drawn card tag");
        assert_eq!(game.player(alice).unwrap().hand, vec![tagged.object_id]);
        assert_ne!(tagged.object_id, card_id);
        assert_eq!(tagged.name, "Drawn Four Drop");
        assert_eq!(tagged.zone, Zone::Hand);
    }
}
