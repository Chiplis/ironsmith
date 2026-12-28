//! Typed trigger acquisition, separate from its changing executable words.
use crate::continuous::AbilityOrigin;
use crate::ids::ObjectId;
use ironsmith_core::LinkedExileDefinition;
use std::hash::{Hash, Hasher};

/// Runtime-only evidence: a retained authored occurrence acquired by one exact
/// object incarnation through one existing origin. Copies rebind the host and
/// origin; immutable text transformations retain the whole acquisition.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(crate) struct TriggerAcquisition {
    pub definition: LinkedExileDefinition,
    pub host: ObjectId,
    pub origin: AbilityOrigin,
}

impl TriggerAcquisition {
    pub fn identity(&self) -> super::TriggerIdentity {
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        b"ironsmith-trigger-acquisition-v1".hash(&mut hasher);
        self.hash(&mut hasher);
        super::TriggerIdentity(hasher.finish())
    }
}

/// Only an actual acquisition owner calls this. In particular, a missing
/// snapshot origin is never reconstructed from a donor's current abilities.
pub(crate) fn bind_ability(
    ability: &mut crate::ability::Ability,
    host: Option<ObjectId>,
    origin: &AbilityOrigin,
) {
    if let crate::ability::AbilityKind::Triggered(triggered) = &mut ability.kind {
        triggered.trigger.acquisition = host.zip(triggered.effects.retained_trigger_definition())
            .map(|(host, definition)| TriggerAcquisition {
                definition, host, origin: origin.clone(),
            });
        // Legacy quoted abilities can lack a retained definition. Two grants
        // of the same words still have independent trigger budgets. Capture
        // the actual grant occurrence without fabricating authored evidence.
        if let Some(host) = host
            && matches!(origin, AbilityOrigin::Effect { .. } | AbilityOrigin::Borrowed { .. } | AbilityOrigin::Temporary(_))
            && triggered.effects.retained_trigger_definition().is_none()
            && triggered.intervening_if.is_some()
        {
            let mut hasher = std::collections::hash_map::DefaultHasher::new();
            b"ironsmith-legacy-granted-trigger-v1".hash(&mut hasher);
            host.hash(&mut hasher);
            origin.hash(&mut hasher);
            super::compute_trigger_matching_identity(triggered).hash(&mut hasher);
            triggered.trigger.legacy_text_identity = Some(super::TriggerIdentity(hasher.finish()));
        }
    }
}

/// Whether `bind_ability` with these arguments would leave `ability` as it is.
pub(crate) fn ability_is_bound(
    ability: &crate::ability::Ability,
    host: Option<ObjectId>,
    origin: &AbilityOrigin,
) -> bool {
    let crate::ability::AbilityKind::Triggered(triggered) = &ability.kind else {
        return true;
    };
    match (
        &triggered.trigger.acquisition,
        host.zip(triggered.effects.retained_trigger_definition()),
    ) {
        (None, None) => true,
        (Some(bound), Some((host, definition))) => {
            bound.host == host && bound.definition == definition && bound.origin == *origin
        }
        _ => false,
    }
}

#[cfg(test)]
#[path = "acquisition_tests.rs"]
mod tests;
