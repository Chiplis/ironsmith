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
        let mut filter_ctx = ctx.filter_context(game);
        // Comparing with the permanent just put into this library uses its
        // last battlefield characteristics, before continuous effects end.
        let mut filter = self.filter.clone();
        for constraint in &mut filter.tagged_constraints {
            if constraint.relation == crate::filter::TaggedOpbjectRelation::SharesCardType {
                // A cast trigger may fail to exile the now-departed spell.
                // Its library comparison still uses the spell's last known types.
                if constraint.tag.as_str().starts_with("__sentence_helper_consult_antecedent_")
                    && ctx.get_tagged(&constraint.tag).is_none()
                    && let Some(cast) = ctx.triggering_event.as_ref()
                        .and_then(|event| event.downcast::<crate::events::SpellCastEvent>())
                    && game.object(cast.spell).is_none()
                    && let Some(spell) = &cast.snapshot
                {
                    filter_ctx.tagged_objects.insert(constraint.tag.clone(), vec![spell.clone()]);
                }
                let history = ironsmith_core::tag::pre_move_history_tag(&constraint.tag);
                if ctx.get_tagged(&history).is_some_and(|old| old.zone == crate::zone::Zone::Battlefield)
                    && ctx.get_tagged(&constraint.tag).is_some_and(|new| new.zone == crate::zone::Zone::Library)
                {
                    constraint.tag = history;
                }
            }
        }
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
                // "For each creature exiled this way" counts the recorded
                // action, even after state-based actions erase exiled tokens.
                let resolved = if let crate::effect::Value::Count(count) = value
                    && let [constraint] = count.tagged_constraints.as_slice()
                    && constraint.tag.as_str().starts_with("__sentence_helper_exiled_")
                    && *count == crate::filter::ObjectFilter::tagged(constraint.tag.clone())
                    && let Some(exiled) = ctx.get_tagged_all(&constraint.tag)
                {
                    exiled.len() as u32
                } else {
                    resolve_value(game, value, ctx)?.max(0) as u32
                };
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
            |object, game| filter.matches(object, &filter_ctx, game),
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
