use crate::effect::{Effect, EffectOutcome};
use crate::effects::EffectExecutor;
use crate::effects::helpers::resolve_objects_for_effect;
use crate::effects::{ExecutionContext, ExecutionError, execute_effect};
use crate::events::ReplacementPriority;
use crate::game_state::GameState;
use crate::replacement::ReplacementEffect;
use crate::target::ObjectFilter;

/// Execute an effect while temporary replacement effects are scoped to that execution.
///
/// This models self-replacement patterns like "Counter target spell. If that spell is
/// countered this way, exile it instead..." where the replacement applies only to the
/// event caused by the antecedent effect.
pub type LocalRewriteEffect = ironsmith_core::LocalRewriteEffect<Effect>;

fn resolve_zone_replacements(
    replacement: &ironsmith_core::RegisterZoneReplacementEffect,
    game: &mut GameState,
    ctx: &mut ExecutionContext,
) -> Result<Vec<ReplacementEffect>, ExecutionError> {
    let object_ids = resolve_objects_for_effect(game, ctx, &replacement.target)?;
    if object_ids.is_empty() {
        return Err(ExecutionError::InvalidTarget);
    }

    Ok(object_ids
        .into_iter()
        .map(|object_id| {
            ReplacementEffect::with_matcher(
                ctx.source,
                ctx.controller,
                crate::events::zones::matchers::WouldChangeZoneMatcher::new(
                    ObjectFilter::specific(object_id),
                    replacement.from_zone,
                    replacement.to_zone,
                ),
                crate::effects::replacement::zone_replacement_action(
                    object_id,
                    replacement.to_zone,
                    replacement.replacement_zone,
                    replacement.library_placement,
                    replacement.optional,
                    replacement.choice_description.clone(),
                    replacement.counters.clone(),
                    replacement.linked_exile_follow_up,
                ),
            )
        })
        .collect())
}

fn local_rewrite_fallback_target(effect: &Effect) -> Option<&crate::target::ChooseSpec> {
    if let Some(tagged) = effect.downcast_ref::<crate::effects::TaggedEffect>() {
        return local_rewrite_fallback_target(&tagged.effect);
    }
    if let Some(with_id) = effect.downcast_ref::<crate::effects::WithIdEffect>() {
        return local_rewrite_fallback_target(&with_id.effect);
    }
    if let Some(unless_pays) = effect.downcast_ref::<crate::effects::UnlessPaysEffect>() {
        let [inner] = unless_pays.effects.as_slice() else {
            return None;
        };
        return local_rewrite_fallback_target(inner);
    }
    effect.0.get_target_spec()
}

pub(super) fn prepare_local_replacements(
    effect: &LocalRewriteEffect,
    game: &mut GameState,
    ctx: &mut ExecutionContext,
) -> Result<Vec<ReplacementEffect>, ExecutionError> {
    let mut replacements = Vec::new();
    let fallback_target = local_rewrite_fallback_target(&effect.effect).cloned();
    for replacement in &effect.zone_replacements {
        match resolve_zone_replacements(replacement, game, ctx) {
            Ok(resolved) => {
                replacements.extend(resolved.into_iter().map(|effect| {
                    effect.with_priority_override(ReplacementPriority::SelfReplacement)
                }))
            }
            Err(ExecutionError::InvalidTarget) => {
                let Some(target_spec) = &fallback_target else {
                    continue;
                };
                let mut rebound = replacement.clone();
                rebound.target = target_spec.clone();
                if let Ok(resolved) = resolve_zone_replacements(&rebound, game, ctx) {
                    replacements.extend(resolved.into_iter().map(|effect| {
                        effect.with_priority_override(ReplacementPriority::SelfReplacement)
                    }));
                }
            }
            Err(err) => return Err(err),
        }
        if ctx.decision_maker.awaiting_choice() {
            break;
        }
    }

    Ok(replacements)
}

crate::effect_defaults!(LocalRewriteEffect => LocalRewriteEffect;
    CostCapability, PreparedActionCapability, ManaProductionCapability, EffectForecast
);

impl crate::effects::EffectStructure for LocalRewriteEffect {
    fn visit_child_effects(&self, visitor: &mut dyn FnMut(&Effect)) {
        visitor(&self.effect);
    }

    fn transparent_child_effect(&self) -> Option<&Effect> {
        Some(&self.effect)
    }
}

impl crate::effects::TargetingCapability for LocalRewriteEffect {
    fn get_target_spec(&self) -> Option<&crate::target::ChooseSpec> {
        self.effect.0.get_target_spec()
    }

    fn decision_related_object_specs(&self) -> Vec<crate::target::ChooseSpec> {
        self.effect.0.decision_related_object_specs()
    }

    fn target_description(&self) -> &'static str {
        self.effect.0.target_description()
    }

    fn get_target_count(&self) -> Option<crate::effect::ChoiceCount> {
        self.effect.0.get_target_count()
    }
}

impl EffectExecutor for LocalRewriteEffect {
    fn execute(
        &self,
        game: &mut GameState,
        ctx: &mut ExecutionContext,
    ) -> Result<EffectOutcome, ExecutionError> {
        let replacements = prepare_local_replacements(self, game, ctx)?;
        if ctx.decision_maker.awaiting_choice() {
            return Ok(EffectOutcome::count(0));
        }

        ctx.with_temp_additional_replacement_effects(replacements, |ctx| {
            execute_effect(game, &self.effect, ctx)
        })
    }
}
