//! Shared target metadata forwarding helpers for composition wrappers.

use crate::effect::{ChoiceCount, Effect};
use crate::target::ChooseSpec;

pub(super) fn first_targeted_effect<'a>(groups: &[&'a [Effect]]) -> Option<&'a Effect> {
    groups
        .iter()
        .flat_map(|group| group.iter())
        .find(|effect| effect.0.get_target_spec().is_some())
}

pub(super) fn first_target_spec<'a>(groups: &[&'a [Effect]]) -> Option<&'a ChooseSpec> {
    first_targeted_effect(groups).and_then(|effect| effect.0.get_target_spec())
}

pub(super) fn first_target_description(
    groups: &[&[Effect]],
    fallback: &'static str,
) -> &'static str {
    first_targeted_effect(groups)
        .map(|effect| effect.0.target_description())
        .unwrap_or(fallback)
}

pub(super) fn first_target_count(groups: &[&[Effect]]) -> Option<ChoiceCount> {
    first_targeted_effect(groups).and_then(|effect| effect.0.get_target_count())
}

/// A synthetic target declaration can precede the operation that actually
/// divides a quantity. Only forward a division belonging to that same role.
pub(super) fn first_target_distribution<'a>(
    groups: &[&'a [Effect]],
) -> Option<&'a crate::effect::Value> {
    let spec = first_target_spec(groups)?;
    groups.iter().flat_map(|group| group.iter())
        .filter(|effect| effect.0.get_target_spec() == Some(spec))
        .find_map(|effect| effect.0.get_target_distribution_value())
}

pub(super) fn related_object_specs(groups: &[&[Effect]]) -> Vec<ChooseSpec> {
    groups
        .iter()
        .flat_map(|group| group.iter())
        .flat_map(|effect| effect.0.decision_related_object_specs())
        .collect()
}
