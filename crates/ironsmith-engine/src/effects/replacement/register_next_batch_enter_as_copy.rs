use crate::effect::{EffectOutcome, OutcomeStatus};
use crate::effects::helpers::resolve_objects_for_effect;
use crate::effects::{EffectExecutionCategory, EffectExecutor, ExecutionContext, ExecutionError};
use crate::events::zones::matchers::WouldEnterBattlefieldMatcher;
use crate::game_state::GameState;
use crate::replacement::{ReplacementAction, ReplacementEffect};

pub type RegisterNextBatchEnterAsCopyEffect = ironsmith_core::RegisterNextBatchEnterAsCopyEffect;

crate::effect_defaults!(RegisterNextBatchEnterAsCopyEffect => RegisterNextBatchEnterAsCopyEffect;
    EffectStructure, TargetingCapability, CostCapability, PreparedActionCapability, ManaProductionCapability
);

impl crate::effects::EffectForecast for RegisterNextBatchEnterAsCopyEffect {
    fn primary_execution_category(&self) -> EffectExecutionCategory {
        EffectExecutionCategory::ReplacementRegistration
    }
}

impl EffectExecutor for RegisterNextBatchEnterAsCopyEffect {
    fn execute(
        &self,
        game: &mut GameState,
        ctx: &mut ExecutionContext,
    ) -> Result<EffectOutcome, ExecutionError> {
        // The copied object is fixed as the instruction resolves; the later
        // entry uses its copiable values (CR 707.2).
        let copy_source = match resolve_objects_for_effect(game, ctx, &self.copy_source) {
            Ok(ids) => ids.into_iter().next(),
            Err(ExecutionError::InvalidTarget) => None,
            Err(error) => return Err(error),
        };
        let Some(copy_source) = copy_source else {
            return Ok(EffectOutcome::target_invalid());
        };
        // "Have this creature enter as a copy of ..." (a cast trigger): the
        // source's own next entry, followed across its zone change by its
        // stable identity rather than the object id it has now (CR 400.7).
        let matcher = if self.filter.source
            && let Some(stable_id) = game.object(ctx.source).map(|object| object.stable_id)
        {
            let mut filter = self.filter.clone();
            filter.source = false;
            WouldEnterBattlefieldMatcher::new(filter).with_stable_id(stable_id)
        } else {
            WouldEnterBattlefieldMatcher::new(self.filter.clone())
        };
        let replacement = ReplacementEffect::with_matcher(
            ctx.source,
            ctx.controller,
            matcher,
            ReplacementAction::EnterAsCopy {
                source: copy_source,
                enters_tapped: false,
                copy_duration: None,
                linked_exile_objects: Vec::new(),
                additional_counters: Vec::new(),
                name_override: None,
                added_colors: crate::color::ColorSet::new(),
                added_card_types: Vec::new(),
                removes_other_card_types: false,
                added_supertypes: Vec::new(),
                removed_supertypes: Vec::new(),
                added_subtypes: Vec::new(),
                added_abilities: Vec::new(),
                set_base_power_toughness: None,
                copy_followups: Vec::new(),
            },
        )
        .with_priority_override(crate::events::ReplacementPriority::CopyEffect);
        game.effect_store
            .replacement_effects
            .add_batch_one_shot_effect(replacement);
        Ok(EffectOutcome::from_status(OutcomeStatus::Succeeded))
    }
}
