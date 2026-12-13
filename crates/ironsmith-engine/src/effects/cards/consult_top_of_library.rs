use crate::effects::CompletedEffectOutputs;
use crate::effect::EffectOutcome;
use crate::effects::helpers::{resolve_player_filter, resolve_value};
use crate::effects::{EffectExecutor, consult_helpers::*};
use crate::effects::{ExecutionContext, ExecutionError};
use crate::filter::ObjectFilterExt as _;
use crate::game_state::GameState;
pub use ironsmith_core::{ConsultTopOfLibraryEffect, ConsultTopOfLibraryStopRule};

crate::effect_defaults!(ConsultTopOfLibraryEffect => ConsultTopOfLibraryEffect;
    EffectStructure, TargetingCapability, CostCapability, PreparedActionCapability, ManaProductionCapability, EffectForecast
);

impl EffectExecutor for ConsultTopOfLibraryEffect {
    #[crate::effects::project_effect_outcome]
    fn execute_with_outputs(
        &self,
        game: &mut GameState,
        ctx: &mut ExecutionContext,
    ) -> Result<CompletedEffectOutputs, ExecutionError> {
        let player = resolve_player_filter(game, &self.player, ctx)?;
        let filter_ctx = ctx.filter_context(game);
        let stop_rule = match (&self.stop_rule, &self.max_exposed) {
            (ConsultTopOfLibraryStopRule::TotalManaValue(value), _) => {
                LibraryConsultStopRule::TotalManaValue(
                    resolve_value(game, value, ctx)?.max(0) as u32
                )
            }
            (ConsultTopOfLibraryStopRule::FirstMatch, Some(max_exposed)) => {
                let resolved = resolve_value(game, max_exposed, ctx)?.max(0) as u32;
                LibraryConsultStopRule::FirstMatchOrExposedCount(resolved)
            }
            (ConsultTopOfLibraryStopRule::FirstMatch, None) => LibraryConsultStopRule::FirstMatch,
            (ConsultTopOfLibraryStopRule::MatchCount(value), _) => {
                let resolved = resolve_value(game, value, ctx)?.max(0) as u32;
                LibraryConsultStopRule::MatchCount(resolved)
            }
        };

        let result = execute_library_consult_with_outputs(
            game,
            ctx,
            player,
            self.mode,
            stop_rule,
            Some(&self.all_tag),
            Some(&self.match_tag),
            |object, game| self.filter.matches(object, &filter_ctx, game),
        )?;

        if let Some(tag) = &self.accumulated_match_tag {
            ctx.tag_objects_unique(tag.clone(), result.matched_snapshots.clone());
        }
        if result.exposed_object_ids.is_empty() {
            Ok(result.attach_to_outputs(EffectOutcome::count(0)))
        } else {
            let objects = result.exposed_object_ids.clone();
            Ok(result.attach_to_outputs(EffectOutcome::with_objects(objects)))
        }
    }
}
