//! Tag the triggering damage target object snapshot for later reference.

use crate::effect::EffectOutcome;
use crate::effects::EffectExecutor;
use crate::effects::{ExecutionContext, ExecutionError};
use crate::events::DamageEvent;
use crate::events::DamageTarget;
use crate::game_state::GameState;
use crate::snapshot::ObjectSnapshot;
use crate::tag::TagKey;

/// Effect that tags the object that was dealt damage in the triggering event.
#[derive(Debug, Clone, PartialEq)]
pub struct TagTriggeringDamageTargetEffect {
    /// Tag name to store the damaged object snapshot under.
    pub tag: TagKey,
}

impl TagTriggeringDamageTargetEffect {
    /// Create a new effect that tags the triggering damage target object.
    pub fn new(tag: impl Into<TagKey>) -> Self {
        Self { tag: tag.into() }
    }
}

crate::effect_defaults!(TagTriggeringDamageTargetEffect => TagTriggeringDamageTargetEffect;
    EffectStructure, TargetingCapability, CostCapability, ManaProductionCapability, EffectForecast
);

impl crate::effects::PreparedActionCapability for TagTriggeringDamageTargetEffect {
    fn as_resolution_prelude(&self) -> Option<&dyn crate::effects::ResolutionPreludeBinding> {
        Some(self)
    }
}

impl EffectExecutor for TagTriggeringDamageTargetEffect {
    fn execute(
        &self,
        game: &mut GameState,
        ctx: &mut ExecutionContext,
    ) -> Result<EffectOutcome, ExecutionError> {
        crate::effects::ResolutionPreludeBinding::bind_resolution_prelude(self, game, ctx)
    }
}

impl crate::effects::ResolutionPreludeBinding for TagTriggeringDamageTargetEffect {
    fn bind_resolution_prelude(
        &self,
        game: &GameState,
        ctx: &mut ExecutionContext,
    ) -> Result<EffectOutcome, ExecutionError> {
        let event = ctx.triggering_event.as_ref().ok_or_else(|| {
            ExecutionError::UnresolvableValue("missing triggering event".to_string())
        })?;
        let Some(damage_event) = event.downcast::<DamageEvent>() else {
            return Ok(EffectOutcome::count(0));
        };
        let DamageTarget::Object(target_id) = damage_event.target else {
            return Ok(EffectOutcome::count(0));
        };
        let snapshot = damage_event.target_snapshot.clone().or_else(|| {
            game.object(target_id)
                .map(|target_obj| ObjectSnapshot::from_object(target_obj, game))
        });
        let Some(snapshot) = snapshot else {
            return Ok(EffectOutcome::count(0));
        };

        ctx.tag_object(self.tag.clone(), snapshot);
        Ok(EffectOutcome::count(1))
    }
}
