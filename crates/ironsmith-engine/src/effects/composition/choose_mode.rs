//! ChooseMode effect implementation.

use crate::effect::{EffectOutcome, Value};
use crate::effects::executor_trait::{ModalEffectSpec, ModalSpec};
use crate::effects::{CostExecutableEffect, CostValidationError, EffectExecutor};
use crate::effects::{ExecutionContext, ExecutionError};
use crate::game_state::GameState;
pub type ChooseModeEffect = ironsmith_core::ChooseModeEffect<crate::effect::Effect>;

crate::effect_defaults!(ChooseModeEffect => ChooseModeEffect;
    ManaProductionCapability, EffectForecast
);

impl crate::effects::EffectStructure for ChooseModeEffect {
    fn visit_child_effects(&self, visitor: &mut dyn FnMut(&crate::effect::Effect)) {
        for effect in &self.common_prefix_effects {
            visitor(effect);
        }
        for mode in &self.modes {
            for effect in &mode.effects {
                visitor(effect);
            }
        }
    }
}

pub(super) fn alternative_action(mut effect: &crate::effect::Effect) -> &crate::effect::Effect {
    while let Some(inner) = effect.transparent_child_effect() {
        effect = inner;
    }
    effect
}

// An untargeted "tap all ... or untap all ..." instruction is a choice
// on resolution. Printed modal lists carry faces_dilemma (CR 700.2).
pub(super) fn resolving_alternative(effect: &ChooseModeEffect) -> bool {
    let [first, second] = effect.modes.as_slice() else { return false };
    let ([tap], [untap]) = (first.effects.as_slice(), second.effects.as_slice())
        else { return false };
    if !effect.faces_dilemma
        && let Some(put) = alternative_action(tap).downcast_ref::<crate::effects::PutCountersEffect>()
        && let Some(remove) = alternative_action(untap).downcast_ref::<crate::effects::RemoveCountersEffect>()
        && put.counter_type == remove.counter_type
        && matches!(put.target.base(), crate::target::ChooseSpec::Source)
        && matches!(remove.target.base(), crate::target::ChooseSpec::Source)
    {
        return true;
    }
    !effect.faces_dilemma
        && tap.downcast_ref::<crate::effects::TapEffect>()
            .is_some_and(|action| matches!(action.target.base(), crate::target::ChooseSpec::All(_)))
        && untap.downcast_ref::<crate::effects::UntapEffect>()
            .is_some_and(|action| matches!(action.target.base(), crate::target::ChooseSpec::All(_)))
}

impl crate::effects::TargetingCapability for ChooseModeEffect {
    // "Target creature endures 2": the player picks counters or a token on
    // resolution, but the creature is targeted as the spell is cast.
    fn get_target_spec(&self) -> Option<&crate::target::ChooseSpec> {
        if !self.endure {
            return None;
        }
        self.modes
            .first()?
            .effects
            .iter()
            .find_map(|effect| effect.0.get_target_spec())
            .filter(|spec| spec.is_target())
    }

    fn get_modal_spec(&self) -> Option<ModalSpec> {
        // Fabricate and endure are resolution instructions, not modal
        // abilities. The source can leave before counters are chosen.
        if resolving_alternative(self) || self.endure || self.chooser.is_some() || self.announced_modes.is_some() {
            return None;
        }
        Some(ModalSpec {
            faces_dilemma: self.faces_dilemma,
            mode_descriptions: self.modes.iter().map(|m| m.source_text.clone()).collect(),
            max_modes: self.choose_count.clone(),
            min_modes: self.min_choose_count.clone(),
            allow_repeated_modes: self.allow_repeated_modes,
            mode_point_costs: self.mode_point_costs.clone(),
            spree: self.spree,
            mode_additional_mana_costs: self.mode_additional_mana_costs.clone(),
            distinct_player_targets_per_mode: self.distinct_player_targets_per_mode,
            conditional_mode_range: self.conditional_mode_range.clone(),
            cast_chooser: self.cast_chooser.clone(),
            optional_choice: self.optional_choice,
        })
    }

    fn modal_effect_spec(&self) -> Option<ModalEffectSpec<'_>> {
        if resolving_alternative(self) || self.endure || self.chooser.is_some() {
            return None;
        }
        Some(ModalEffectSpec {
            announced_modes: self.announced_modes.as_deref(),
            modes: &self.modes,
            max_modes: &self.choose_count,
            min_modes: &self.min_choose_count,
            allow_repeated_modes: self.allow_repeated_modes,
            mode_point_costs: &self.mode_point_costs,
            spree: self.spree,
            mode_additional_mana_costs: &self.mode_additional_mana_costs,
            disallow_previously_chosen_modes: self.disallow_previously_chosen_modes,
            disallow_previously_chosen_modes_this_turn: self
                .disallow_previously_chosen_modes_this_turn,
            distinct_player_targets_per_mode: self.distinct_player_targets_per_mode,
            conditional_mode_range: self.conditional_mode_range.as_ref(),
            allowed_mode_counts: &self.allowed_mode_counts,
        })
    }
}

impl crate::effects::CostCapability for ChooseModeEffect {
    fn as_cost_executable(&self) -> Option<&dyn CostExecutableEffect> {
        Some(self)
    }
}

impl crate::effects::PreparedActionCapability for ChooseModeEffect {
    fn supports_prepared_action_program(&self) -> bool {
        !self.has_resolution_mana_costs() && self.common_prefix_effects
            .iter()
            .chain(self.modes.iter().flat_map(|mode| mode.effects.iter()))
            .all(super::action_program::action_program_child_is_prepared)
    }

    fn select_prepared_action_program(
        &self,
        game: &mut GameState,
        ctx: &mut ExecutionContext,
    ) -> Result<Option<Box<dyn crate::effects::ActionProgramCursor>>, ExecutionError> {
        if self.has_resolution_mana_costs() { return Ok(None); }
        Ok(
            super::choose_mode_runtime::select_mode_program(self, game, ctx, crate::effects::EffectExecutionPurpose::Action)?.map(|program| {
                super::choose_mode_runtime::selected_mode_cursor(self, program, ctx)
            }),
        )
    }

    fn supports_simultaneous_player_action(&self) -> bool {
        !self.has_resolution_mana_costs()
    }

    fn prepare_simultaneous_player_action(
        &self,
        _game: &GameState,
        ctx: &mut ExecutionContext,
    ) -> Result<Box<dyn crate::effects::SimultaneousEffectProposal>, ExecutionError> {
        Ok(super::prepared_branch::prepare_selected_ordered_program(
            crate::effect::Effect::new(self.clone()),
            ctx,
            super::prepared_branch::SelectedProgramTransaction::Compound,
        ))
    }
}

impl EffectExecutor for ChooseModeEffect {
    fn execute(
        &self,
        game: &mut GameState,
        ctx: &mut ExecutionContext,
    ) -> Result<EffectOutcome, ExecutionError> {
        super::choose_mode_runtime::run_choose_mode(self, game, ctx)
    }

    fn execute_with_outputs(
        &self,
        game: &mut GameState,
        ctx: &mut ExecutionContext,
    ) -> Result<crate::effects::CompletedEffectOutputs, ExecutionError> {
        super::choose_mode_runtime::run_choose_mode_with_outputs(
            self,
            game,
            ctx,
            crate::effects::EffectExecutionPurpose::Action,
        )
    }
}

impl CostExecutableEffect for ChooseModeEffect {
    fn execute_payment_with_outputs(
        &self,
        game: &mut GameState,
        ctx: &mut ExecutionContext,
    ) -> Result<crate::effects::CompletedEffectOutputs, ExecutionError> {
        super::choose_mode_runtime::run_choose_mode_with_outputs(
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
        let mut replacement = self.clone();
        let mut changed = false;
        if let Some(effects) = crate::effects::canonical_cost_children(&self.common_prefix_effects)
        {
            replacement.common_prefix_effects = effects;
            changed = true;
        }
        for mode in &mut replacement.modes {
            if let Some(effects) = crate::effects::canonical_cost_children(&mode.effects) {
                mode.effects = effects;
                changed = true;
            }
        }
        changed.then(|| crate::effect::Effect::new(replacement))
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

    fn can_execute_as_cost_with_context(
        &self,
        game: &GameState,
        ctx: &mut ExecutionContext,
        reason: crate::costs::PaymentReason,
    ) -> Result<(), CostValidationError> {
        match self.choose_count {
            Value::Fixed(_) => {}
            _ => {
                return Err(CostValidationError::Other(
                    "dynamic modal cost counts are not supported".to_string(),
                ));
            }
        }
        let min_modes = match &self.min_choose_count {
            Value::Fixed(value) => (*value).max(0) as usize,
            _ => {
                return Err(CostValidationError::Other(
                    "dynamic modal cost counts are not supported".to_string(),
                ));
            }
        };

        if min_modes == 0 {
            return crate::costs::check_effect_cost_program(
                &self.common_prefix_effects,
                game,
                ctx,
                reason,
            );
        }
        let mut legal_mode_count = 0;
        let mut unknown_mode_count = 0;
        for mode in &self.modes {
            let program = self
                .common_prefix_effects
                .iter()
                .chain(&mode.effects)
                .cloned()
                .collect::<Vec<_>>();
            // The shared cost query owner isolates speculative bindings.
            let result = crate::costs::check_effect_cost_program(&program, game, ctx, reason);
            match result {
                Ok(()) => legal_mode_count += 1,
                Err(CostValidationError::Other(_)) => unknown_mode_count += 1,
                Err(_) => {}
            }
        }

        if legal_mode_count >= min_modes {
            Ok(())
        } else if legal_mode_count + unknown_mode_count >= min_modes {
            Err(CostValidationError::Other(
                "modal cost feasibility is unresolved".to_string(),
            ))
        } else {
            Err(CostValidationError::NotEnoughLegalModes)
        }
    }
}
