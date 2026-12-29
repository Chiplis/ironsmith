//! Target computation functions.
//!
//! This module provides functions for computing legal targets
//! for spells and abilities.

use crate::ability::extract_static_abilities;
use crate::filter::ObjectFilterExt as _;
use crate::filter::ObjectSubject;
use crate::filter::player_filter_matches_game;
use crate::game_state::{GameState, Target};
use crate::ids::{ObjectId, PlayerId};
use crate::object::Object;
use crate::snapshot::ObjectSnapshot;
use crate::tag::TagKey;
use crate::target::{ChooseSpec, ObjectFilter, PlayerFilter};
use crate::types::CardType;
use crate::zone::Zone;

use super::types::{TargetingInvalidReason, TargetingResult};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum TargetSetControllerConstraint {
    Same,
    Different,
    /// "two target cards from a single graveyard" (Push // Pull): every
    /// target shares one owner's graveyard.
    SameOwner,
}

fn spec_target_set_controller_constraint(
    spec: &ChooseSpec,
) -> Option<TargetSetControllerConstraint> {
    match spec {
        ChooseSpec::SurfaceHinted { spec, .. }
        | ChooseSpec::Target(spec)
        | ChooseSpec::WithCount(spec, _)
        | ChooseSpec::WithCountValue(spec, _, _) => spec_target_set_controller_constraint(spec),
        ChooseSpec::Object(filter) => {
            if filter.single_graveyard && filter.zone == Some(Zone::Graveyard) {
                Some(TargetSetControllerConstraint::SameOwner)
            } else if filter.target_set_same_controller {
                Some(TargetSetControllerConstraint::Same)
            } else if filter.target_set_different_controllers {
                Some(TargetSetControllerConstraint::Different)
            } else {
                None
            }
        }
        _ => None,
    }
}

fn spec_requires_distinct_creature_types(spec: &ChooseSpec) -> bool {
    match spec {
        ChooseSpec::SurfaceHinted { spec, .. }
        | ChooseSpec::Target(spec)
        | ChooseSpec::WithCount(spec, _)
        | ChooseSpec::WithCountValue(spec, _, _) => spec_requires_distinct_creature_types(spec),
        ChooseSpec::Object(filter) => filter.distinct_creature_types,
        _ => false,
    }
}

fn spec_requires_shared_creature_type(spec: &ChooseSpec) -> bool {
    match spec {
        ChooseSpec::SurfaceHinted { spec, .. }
        | ChooseSpec::Target(spec)
        | ChooseSpec::WithCount(spec, _)
        | ChooseSpec::WithCountValue(spec, _, _) => spec_requires_shared_creature_type(spec),
        ChooseSpec::Object(filter) => filter.target_set_shared_creature_type,
        _ => false,
    }
}

fn spec_target_set_equal_metric(spec: &ChooseSpec) -> Option<ironsmith_core::ChoiceAggregateMetric> {
    match spec {
        ChooseSpec::SurfaceHinted { spec, .. }
        | ChooseSpec::Target(spec)
        | ChooseSpec::WithCount(spec, _)
        | ChooseSpec::WithCountValue(spec, _, _) => spec_target_set_equal_metric(spec),
        ChooseSpec::Object(filter) => filter.target_set_equal_metric,
        _ => None,
    }
}

/// "... with equal toughness" (V.A.T.S.): one group per metric value among
/// the legal targets (first-seen order over the ordered legal targets, so
/// identical on every peer); a legal set is any selection from one group.
fn equal_metric_target_sets(
    game: &GameState,
    legal_targets: &[Target],
    metric: ironsmith_core::ChoiceAggregateMetric,
) -> Vec<Vec<Target>> {
    let mut by_value: Vec<(i32, Vec<Target>)> = Vec::new();
    for target in legal_targets {
        let Target::Object(object_id) = target else {
            continue;
        };
        let value = crate::targeting::aggregate_object_value(game, *object_id, metric);
        match by_value.iter_mut().find(|(existing, _)| *existing == value) {
            Some((_, group)) => group.push(*target),
            None => by_value.push((value, vec![*target])),
        }
    }
    by_value.into_iter().map(|(_, group)| group).collect()
}

/// "... that share a creature type": one group per creature type among the
/// legal targets (in first-seen order over the ordered legal targets, so
/// identical on every peer); a legal set is any selection from one group.
fn shared_creature_type_target_sets(
    game: &GameState,
    legal_targets: &[Target],
) -> Vec<Vec<Target>> {
    let mut by_type: Vec<(crate::types::Subtype, Vec<Target>)> = Vec::new();
    for target in legal_targets {
        let Target::Object(object_id) = target else {
            continue;
        };
        for subtype in game.calculated_subtypes(*object_id) {
            if !subtype.is_creature_type() {
                continue;
            }
            let index = match by_type
                .iter()
                .position(|(existing, _)| *existing == subtype)
            {
                Some(index) => index,
                None => {
                    by_type.push((subtype, Vec::new()));
                    by_type.len() - 1
                }
            };
            let group = &mut by_type[index].1;
            if !group.contains(target) {
                group.push(*target);
            }
        }
    }
    by_type.into_iter().map(|(_, group)| group).collect()
}

fn target_count_for_spec(game: &GameState, spec: &ChooseSpec) -> Option<usize> {
    match spec {
        ChooseSpec::SurfaceHinted { spec, .. } | ChooseSpec::Target(spec) => {
            target_count_for_spec(game, spec)
        }
        ChooseSpec::WithCountValue(_, count, value)
            if count.is_dynamic_x() && !count.is_up_to_dynamic_x()
                && matches!(value.unhinted(), crate::effect::Value::CountPlayers(PlayerFilter::Any)) =>
        {
            Some(game.players_in_game())
        }
        ChooseSpec::WithCount(_, count) | ChooseSpec::WithCountValue(_, count, _) => {
            if count.min == count.max.unwrap_or(count.min) && !count.dynamic_x && !count.random {
                count.max
            } else {
                None
            }
        }
        _ => None,
    }
}

fn different_controller_target_sets(grouped: &[Vec<Target>], count: usize) -> Vec<Vec<Target>> {
    fn recurse(
        grouped: &[Vec<Target>],
        count: usize,
        group_idx: usize,
        current: &mut Vec<Target>,
        out: &mut Vec<Vec<Target>>,
    ) {
        if current.len() == count {
            out.push(current.clone());
            return;
        }
        if group_idx >= grouped.len() || current.len() + (grouped.len() - group_idx) < count {
            return;
        }

        recurse(grouped, count, group_idx + 1, current, out);
        for target in &grouped[group_idx] {
            current.push(*target);
            recurse(grouped, count, group_idx + 1, current, out);
            current.pop();
        }
    }

    let mut out = Vec::new();
    recurse(grouped, count, 0, &mut Vec::new(), &mut out);
    out
}

fn distinct_creature_type_target_sets(
    game: &GameState,
    legal_targets: &[Target],
    count: usize,
    controller_constraint: Option<TargetSetControllerConstraint>,
) -> Vec<Vec<Target>> {
    fn recurse(
        game: &GameState,
        legal_targets: &[Target],
        count: usize,
        controller_constraint: Option<TargetSetControllerConstraint>,
        cursor: usize,
        current: &mut Vec<Target>,
        used_controllers: &mut std::collections::HashSet<PlayerId>,
        used_creature_types: &mut std::collections::HashSet<crate::types::Subtype>,
        out: &mut Vec<Vec<Target>>,
    ) {
        if current.len() == count {
            out.push(current.clone());
            return;
        }
        if current.len() + legal_targets.len().saturating_sub(cursor) < count {
            return;
        }

        for index in cursor..legal_targets.len() {
            let target = legal_targets[index];
            let Target::Object(object_id) = target else {
                continue;
            };
            let Some(object) = game.object(object_id) else {
                continue;
            };
            let controller = game.controller_of(object);
            let controller_allowed = match controller_constraint {
                Some(TargetSetControllerConstraint::Same) => used_controllers
                    .iter()
                    .next()
                    .is_none_or(|existing| *existing == controller),
                Some(TargetSetControllerConstraint::Different) => {
                    !used_controllers.contains(&controller)
                }
                Some(TargetSetControllerConstraint::SameOwner) | None => true,
            };
            if !controller_allowed {
                continue;
            }

            let creature_types = game
                .calculated_subtypes(object_id)
                .into_iter()
                .filter(crate::types::Subtype::is_creature_type)
                .collect::<Vec<_>>();
            if creature_types
                .iter()
                .any(|subtype| used_creature_types.contains(subtype))
            {
                continue;
            }

            let controller_was_new = used_controllers.insert(controller);
            used_creature_types.extend(creature_types.iter().copied());
            current.push(target);
            recurse(
                game,
                legal_targets,
                count,
                controller_constraint,
                index + 1,
                current,
                used_controllers,
                used_creature_types,
                out,
            );
            current.pop();
            for subtype in creature_types {
                used_creature_types.remove(&subtype);
            }
            if controller_was_new {
                used_controllers.remove(&controller);
            }
        }
    }

    let mut out = Vec::new();
    recurse(
        game,
        legal_targets,
        count,
        controller_constraint,
        0,
        &mut Vec::new(),
        &mut std::collections::HashSet::new(),
        &mut std::collections::HashSet::new(),
        &mut out,
    );
    out
}

pub fn legal_target_sets_for_spec(
    game: &GameState,
    spec: &ChooseSpec,
    legal_targets: &[Target],
) -> Vec<Vec<Target>> {
    let controller_constraint = spec_target_set_controller_constraint(spec);
    if spec_requires_shared_creature_type(spec) {
        return shared_creature_type_target_sets(game, legal_targets);
    }
    if let Some(metric) = spec_target_set_equal_metric(spec) {
        return equal_metric_target_sets(game, legal_targets, metric);
    }
    if spec_requires_distinct_creature_types(spec) {
        let Some(count) = target_count_for_spec(game, spec) else {
            return Vec::new();
        };
        return distinct_creature_type_target_sets(
            game,
            legal_targets,
            count,
            controller_constraint,
        );
    }

    let Some(constraint) = controller_constraint else {
        return Vec::new();
    };

    // Ordered by controller so target-set order (and the `first()` fallback) is
    // identical on every peer.
    let mut by_controller: std::collections::BTreeMap<PlayerId, Vec<Target>> =
        std::collections::BTreeMap::new();
    for target in legal_targets {
        let Target::Object(object_id) = target else {
            continue;
        };
        let Some(object) = game.object(*object_id) else {
            continue;
        };
        let key = if constraint == TargetSetControllerConstraint::SameOwner {
            object.owner
        } else {
            game.controller_of(object)
        };
        by_controller.entry(key).or_default().push(*target);
    }

    let grouped = by_controller.into_values().collect::<Vec<_>>();
    match constraint {
        TargetSetControllerConstraint::Same | TargetSetControllerConstraint::SameOwner => grouped,
        TargetSetControllerConstraint::Different => {
            let Some(count) = target_count_for_spec(game, spec) else {
                return Vec::new();
            };
            different_controller_target_sets(&grouped, count)
        }
    }
}

/// Drop candidates that no legal target set can contain: a target whose own
/// contribution already exceeds the set-wide limit ("any number of target
/// nonland permanents with total mana value 6 or less" never admits a mana
/// value 7 permanent, CR 601.2c). Only sound when no contribution is
/// negative, so a larger value can never be offset by another target.
pub fn retain_targets_admissible_under_aggregate(
    legal_targets: &mut Vec<Target>,
    constraint: Option<&crate::targeting::ResolvedTargetAggregateConstraint>,
) {
    let Some(constraint) = constraint else {
        return;
    };
    if constraint.target_values.iter().any(|(_, value)| *value < 0) {
        return;
    }
    legal_targets.retain(|target| constraint.allows(std::slice::from_ref(target)));
}

fn distinct_target_values(
    game: &GameState,
    spec: &ChooseSpec,
    legal_targets: &[Target],
) -> Option<Vec<(Target, i32)>> {
    let ChooseSpec::Object(filter) = spec.base() else { return None; };
    // Fixed-size controller constraints already produce explicit legal sets.
    let by_controller = filter.target_set_different_controllers
        && target_count_for_spec(game, spec).is_none();
    if !filter.distinct_mana_values && !by_controller {
        return None;
    }
    Some(legal_targets.iter().filter_map(|&target| {
        let Target::Object(id) = target else { return None; };
        let value = if filter.distinct_mana_values {
            crate::targeting::aggregate_object_value(game, id, ironsmith_core::ChoiceAggregateMetric::ManaValue)
        } else {
            game.controller_of(game.object(id)?).index() as i32
        };
        Some((target, value))
    }).collect())
}

fn slot_constraints(
    one_per_card_type: Option<Vec<(Target, u32)>>,
    distinct_values: Option<Vec<(Target, i32)>>,
) -> Option<crate::targeting::ResolvedTargetAggregateConstraint> {
    (one_per_card_type.is_some() || distinct_values.is_some()).then_some(
        crate::targeting::ResolvedTargetAggregateConstraint {
            metric: ironsmith_core::ChoiceAggregateMetric::ManaValue,
            maximum: i32::MAX,
            target_values: Vec::new(),
            one_per_card_type,
            distinct_values,
        },
    )
}

/// Resolve a set-wide target restriction for the current announcement and
/// record each legal target's contribution for decision validation.
pub fn resolved_target_aggregate_constraint(
    game: &GameState,
    spec: &ChooseSpec,
    caster: PlayerId,
    source_id: Option<ObjectId>,
    legal_targets: &[Target],
) -> Option<crate::targeting::ResolvedTargetAggregateConstraint> {
    let one_per_card_type = one_per_card_type_slot_masks(game, spec, legal_targets);
    let distinct_values = distinct_target_values(game, spec, legal_targets);
    let Some(constraint) = spec.target_set_aggregate_constraint() else {
        return slot_constraints(one_per_card_type, distinct_values);
    };
    let maximum = match constraint.maximum.unhinted() {
        crate::effect::Value::Fixed(maximum) => *maximum,
        _ => {
            let source = source_id?;
            let mut decision_maker = crate::decision::SelectFirstDecisionMaker;
            let mut ctx =
                crate::effects::ExecutionContext::new(source, caster, &mut decision_maker);
            ctx.x_value = game.object(source).and_then(|object| object.x_value);
            crate::effects::helpers::resolve_value(game, &constraint.maximum, &ctx).ok()?
        }
    };
    let target_values = legal_targets
        .iter()
        .map(|target| {
            let value = match target {
                Target::Object(id) => {
                    crate::targeting::aggregate_object_value(game, *id, constraint.metric)
                }
                Target::Player(_) => 0,
            };
            (*target, value)
        })
        .collect();

    Some(crate::targeting::ResolvedTargetAggregateConstraint {
        metric: constraint.metric,
        maximum,
        target_values,
        one_per_card_type,
        distinct_values,
    })
}

/// "up to one target ... of each card type": the slot bitmask each legal
/// target could fill. Slots are the filter's listed card types, or every
/// card type when none is listed.
fn one_per_card_type_slot_masks(
    game: &GameState,
    spec: &ChooseSpec,
    legal_targets: &[Target],
) -> Option<Vec<(Target, u32)>> {
    fn object_filter(spec: &ChooseSpec) -> Option<&ObjectFilter> {
        match spec {
            ChooseSpec::SurfaceHinted { spec, .. }
            | ChooseSpec::Target(spec)
            | ChooseSpec::WithCount(spec, _)
            | ChooseSpec::WithCountValue(spec, _, _) => object_filter(spec),
            ChooseSpec::Object(filter) | ChooseSpec::ObjectOrPlayer(filter, _) => Some(filter),
            _ => None,
        }
    }
    let filter = object_filter(spec).filter(|filter| filter.one_per_card_type)?;
    let slot_types = &filter.card_types;
    Some(
        legal_targets
            .iter()
            .map(|target| {
                let mask = match target {
                    Target::Object(id) => game
                        .current_card_types(*id)
                        .or_else(|| game.object(*id).map(|object| object.card_types.to_vec()))
                        .unwrap_or_default()
                        .into_iter()
                        .filter(|card_type| slot_types.is_empty() || slot_types.contains(card_type))
                        .fold(0u32, |mask, card_type| mask | (1u32 << card_type as u32)),
                    Target::Player(_) => 0,
                };
                (*target, mask)
            })
            .collect(),
    )
}

pub fn has_enough_legal_targets_for_spec(
    game: &GameState,
    spec: &ChooseSpec,
    legal_targets: &[Target],
    min_targets: usize,
) -> bool {
    if min_targets == 0 {
        return true;
    }
    let legal_target_sets = legal_target_sets_for_spec(game, spec, legal_targets);
    if legal_target_sets.is_empty() {
        if spec_target_set_controller_constraint(spec).is_some()
            || spec_requires_distinct_creature_types(spec)
            || spec_requires_shared_creature_type(spec)
            || spec_target_set_equal_metric(spec).is_some()
        {
            false
        } else {
            legal_targets.len() >= min_targets
        }
    } else {
        legal_target_sets.iter().any(|set| set.len() >= min_targets)
    }
}

/// Check if a source can target a specific object.
///
/// This function performs all targeting legality checks:
/// - Shroud (can't be targeted by anything)
/// - Hexproof (can't be targeted by opponents)
/// - HexproofFrom (can't be targeted by opponents' sources matching filter)
/// - Protection (can't be targeted by sources matching quality)
/// - "Can't be targeted" effects
///
/// Note: This does NOT check ward - ward only triggers when the spell/ability
/// is actually cast/activated with the target, not during target computation.
pub fn can_target_object(
    game: &GameState,
    target_id: ObjectId,
    source_id: ObjectId,
    caster: PlayerId,
) -> TargetingResult {
    if !game.continuous_state_is_clean() {
        let mut refreshed = game.clone();
        if let Err(error) = refreshed.refresh_continuous_state() {
            game.record_token_resource_failure(&crate::effects::ExecutionError::ContinuousDiscovery(error));
            return TargetingResult::Invalid(TargetingInvalidReason::CantBeTargeted);
        }
        let view = crate::derived_view::DerivedGameView::new(&refreshed);
        return can_target_object_with_view(&refreshed, target_id, source_id, caster, &view);
    }
    let view = crate::derived_view::DerivedGameView::new(game);
    can_target_object_with_view(game, target_id, source_id, caster, &view)
}

pub(crate) fn can_target_object_with_view(
    game: &GameState,
    target_id: ObjectId,
    source_id: ObjectId,
    caster: PlayerId,
    view: &crate::derived_view::DerivedGameView<'_>,
) -> TargetingResult {
    can_target_object_with_view_and_source_snapshot(game, target_id, source_id, None, caster, view)
}

pub(crate) fn can_target_object_with_view_and_source_snapshot(
    game: &GameState,
    target_id: ObjectId,
    source_id: ObjectId,
    source_snapshot: Option<&ObjectSnapshot>,
    caster: PlayerId,
    view: &crate::derived_view::DerivedGameView<'_>,
) -> TargetingResult {
    let Some(target) = game.object(target_id) else {
        // An ability on the stack has no hexproof, shroud or protection.
        if game.stack_ability_entry(target_id).is_some()
            && (game.grand_melee().is_none() || game.object_is_on_current_stack(target_id))
        {
            return TargetingResult::legal();
        }
        return TargetingResult::Invalid(TargetingInvalidReason::DoesntExist);
    };
    if game.grand_melee().is_some()
        && target.zone == Zone::Stack
        && !game.object_is_on_current_stack(target_id)
    {
        return TargetingResult::Invalid(TargetingInvalidReason::DoesntExist);
    }

    // Prefer a present live source; use retained characteristics after it leaves
    // or phases out.
    // A source with neither a live object nor retained characteristics (for
    // example a dungeon's room ability, CR 309.4c) still can't target a
    // permanent with shroud, or an opponent's permanent with hexproof
    // (CR 702.11b, 702.18a): those checks depend only on the controller.
    let source = match (game.object(source_id), source_snapshot) {
        (Some(object), _) if !game.is_phased_out(object.id) => Some(ObjectSubject::Live(object)),
        (_, Some(snapshot)) => Some(ObjectSubject::Snapshot(snapshot)),
        (_, None) => None,
    };
    // Permission belongs to the targeting spell/ability's retained
    // controller. The physical source (including its LKI controller) supplies
    // source qualities only; theft or departure cannot transfer permission.
    let permission_player = caster;

    // Rule restrictions are not hexproof/shroud and apply in every authored
    // zone, to either controller. A permission to ignore those abilities never
    // overrides a separate prohibition (e.g. Ground Seal or Dense Foliage).
    let targeting_with_ability = !view.is_casting_spell(source_id)
        && (source_snapshot.is_some()
            || source.is_none_or(|source| !(source.is_live() && source.zone() == Zone::Stack)));
    if !game
        .effect_store
        .cant_effects
        .can_target_object_from_subject(game, target_id, source, targeting_with_ability, caster)
    {
        return TargetingResult::Invalid(TargetingInvalidReason::CantBeTargeted);
    }

    // Printed permanent abilities generally do not function in other zones.
    // The independent rule restrictions above have already been checked.
    if target.zone != Zone::Battlefield && target.zone != Zone::Stack {
        return TargetingResult::legal();
    }

    // Get calculated abilities for the target (to account for effects like Humility).
    // A spell's printed permanent abilities (hexproof, shroud, "hexproof from")
    // don't function on the stack (CR 113.6, 702.11b, 702.18a): a creature
    // spell with hexproof can be targeted by Counterspell. The calculated
    // characteristics carry every printed static, so keep only those that
    // function in the target's current zone, as the protection check does.
    let target_abilities = if target.zone == Zone::Battlefield {
        view.static_abilities_rc(target_id)
            .unwrap_or_else(|| std::sync::Arc::new(extract_static_abilities(&target.abilities)))
    } else {
        let abilities = view.abilities_rc(target_id);
        let abilities = abilities
            .as_deref()
            .map(Vec::as_slice)
            .unwrap_or(&target.abilities);
        std::sync::Arc::new(
            abilities
                .iter()
                .filter(|ability| ability.functions_in(&target.zone))
                .filter_map(|ability| match &ability.kind {
                    crate::ability::AbilityKind::Static(static_ability) => {
                        Some(static_ability.clone())
                    }
                    _ => None,
                })
                .collect(),
        )
    };
    let ignores_shroud = game
        .effect_store
        .cant_effects
        .ignores_target_ability_for_object(
            game,
            target_id,
            permission_player,
            crate::static_abilities::StaticAbilityId::Shroud,
        );
    let ignores_hexproof = game
        .effect_store
        .cant_effects
        .ignores_target_ability_for_object(
            game,
            target_id,
            permission_player,
            crate::static_abilities::StaticAbilityId::Hexproof,
        );

    // Check for shroud
    if target_abilities.iter().any(|a| a.has_shroud()) && !ignores_shroud {
        return TargetingResult::Invalid(TargetingInvalidReason::HasShroud);
    }

    // Check for hexproof (only blocks opponents; teammates aren't opponents
    // in team formats, CR 702.11b / 810.2)
    if target_abilities.iter().any(|a| a.has_hexproof())
        && game.are_opponents(game.controller_of(target), caster)
        && !ignores_hexproof
    {
        return TargetingResult::Invalid(TargetingInvalidReason::HasHexproof);
    }

    let Some(source) = source else {
        // Without source characteristics only the colorless, "everything"
        // and chosen-player protection qualities can be evaluated; the
        // synthetic sources that reach here are colorless.
        let protected = view
            .abilities_rc(target_id)
            .as_deref()
            .map(Vec::as_slice)
            .unwrap_or(&target.abilities)
            .iter()
            .filter(|ability| ability.functions_in(&target.zone))
            .filter_map(|ability| match &ability.kind {
                crate::ability::AbilityKind::Static(static_ability)
                    if static_ability.has_protection() =>
                {
                    static_ability.protection_from()
                }
                _ => None,
            })
            .any(|protection_from| match protection_from {
                crate::ability::ProtectionFrom::Everything
                | crate::ability::ProtectionFrom::Colorless => true,
                crate::ability::ProtectionFrom::ChosenPlayer => {
                    game.chosen_player(target_id) == Some(caster)
                }
                _ => false,
            });
        if protected {
            return TargetingResult::Invalid(TargetingInvalidReason::HasProtection);
        }
        return TargetingResult::legal();
    };

    // Check for HexproofFrom. A permission to target "as though it didn't
    // have hexproof" also covers "hexproof from [quality]" (CR 702.11e).
    if game.are_opponents(
        game.controller_of(target),
        caster,
    ) && !ignores_hexproof
        && !game
            .effect_store
            .cant_effects
            .ignores_hexproof_from_for_object(game, target_id, permission_player)
    {
        let mut hexproof_ctx = game.filter_context_for(caster, Some(source.object_id()));
        // "hexproof from each of its colors": the protected object is the
        // relation anchor, not the targeting source.
        hexproof_ctx.tagged_objects.insert(
            crate::tag::TagKey::from(crate::tag::HEXPROOF_PROTECTED_OBJECT_TAG),
            vec![ObjectSnapshot::from_object(target, game)],
        );
        // A live object on the stack is a spell; any other targeting source
        // (a permanent, a card in another zone, or last-known information)
        // is targeting with one of its abilities. That ability isn't on the
        // stack while its targets are chosen (CR 602.2b, 603.3d) and has
        // left it by the resolution recheck (CR 608.2b), so a stack-kind
        // quality can't be read from a stack entry. A card whose castability
        // is being checked before it moves to the stack is a spell too (the
        // caller marks it on the view). A live spell on the stack is
        // targeting with an ability when it's the source of one (a cast
        // trigger, CR 603.3d, 608.2b): ability callers pass the ability's
        // source snapshot. Spell resolution also retains snapshots, so the
        // stack-entry validation caller explicitly marks spell targeting on
        // the view; snapshot presence alone is not an ability-kind proof.
        for ability in target_abilities.iter() {
            let Some(filter) = ability.hexproof_from_filter() else {
                continue;
            };
            let matches = source.matches(filter, &hexproof_ctx, game)
                || (targeting_with_ability
                    && ability_kind_quality_filter(filter)
                        .is_some_and(|filter| source.matches(&filter, &hexproof_ctx, game)));
            if matches {
                return TargetingResult::Invalid(TargetingInvalidReason::HasHexproofFrom);
            }
        }
    }

    // Check for protection
    if has_protection_from_subject_with_view(game, target_id, source, view) {
        return TargetingResult::Invalid(TargetingInvalidReason::HasProtection);
    }

    if source.is_live()
        && !game.object_is_within_range(
            source.protection_controller(game),
            target_id,
            Some(source.object_id()),
        )
    {
        return TargetingResult::Invalid(TargetingInvalidReason::CantBeTargeted);
    }

    TargetingResult::legal()
}

/// Check if a permanent has protection from a source.
pub fn has_protection_from_source(
    game: &GameState,
    target_id: ObjectId,
    source_id: ObjectId,
) -> bool {
    let view = crate::derived_view::DerivedGameView::new(game);
    has_protection_from_source_with_view(game, target_id, source_id, &view)
}

/// Check if a permanent has protection from an object described by a
/// snapshot that need not exist in the game (for example a token that is
/// about to be created, CR 303.4i).
pub fn has_protection_from_snapshot(
    game: &GameState,
    target_id: ObjectId,
    source: &crate::snapshot::ObjectSnapshot,
) -> bool {
    let view = crate::derived_view::DerivedGameView::new(game);
    has_protection_from_subject_with_view(game, target_id, ObjectSubject::Snapshot(source), &view)
}

/// Rewrite a "hexproof from [activated/triggered] abilities" quality for a
/// source that is targeting with an ability not (or no longer) on the stack
/// (Volatile Stormdrake, CR 702.11d). Ability-kind stack constraints are
/// treated as satisfied and spell-only branches are dropped; the remaining
/// characteristics are still read from the source. Returns `None` when the
/// filter has no ability-kind constraint, so the ordinary match stands.
///
/// The targeting ability's exact kind isn't known here, so "activated" and
/// "triggered" both match; no printed quality names only one of them.
fn ability_kind_quality_filter(
    filter: &crate::target::ObjectFilter,
) -> Option<crate::target::ObjectFilter> {
    use crate::filter::StackObjectKind;
    fn rewrite(
        filter: &crate::target::ObjectFilter,
    ) -> Option<(crate::target::ObjectFilter, bool)> {
        let mut rewritten = filter.clone();
        let mut changed = false;
        match filter.stack_kind {
            Some(StackObjectKind::Spell) => return None,
            Some(
                StackObjectKind::Ability
                | StackObjectKind::ActivatedAbility
                | StackObjectKind::TriggeredAbility
                | StackObjectKind::SpellOrAbility,
            ) => {
                rewritten.stack_kind = None;
                if rewritten.zone == Some(Zone::Stack) {
                    rewritten.zone = None;
                }
                changed = true;
            }
            None => {}
        }
        if !filter.any_of.is_empty() {
            rewritten.any_of.clear();
            for branch in &filter.any_of {
                if let Some((branch, branch_changed)) = rewrite(branch) {
                    changed |= branch_changed;
                    rewritten.any_of.push(branch);
                } else {
                    changed = true;
                }
            }
            if rewritten.any_of.is_empty() {
                return None;
            }
        }
        Some((rewritten, changed))
    }
    rewrite(filter).and_then(|(filter, changed)| changed.then_some(filter))
}

pub(crate) fn has_protection_from_source_with_view(
    game: &GameState,
    target_id: ObjectId,
    source_id: ObjectId,
    view: &crate::derived_view::DerivedGameView<'_>,
) -> bool {
    let Some(source) = game.object(source_id) else {
        return false;
    };
    has_protection_from_subject_with_view(game, target_id, ObjectSubject::Live(source), view)
}

fn has_protection_from_subject_with_view(
    game: &GameState,
    target_id: ObjectId,
    source: ObjectSubject<'_>,
    view: &crate::derived_view::DerivedGameView<'_>,
) -> bool {
    has_applicable_protection(game, target_id, source, view, |_| false)
}

/// CR 702.16n/p: an attachment exemption belongs only to the protection
/// supplied by that particular grant. All other protection still applies.
pub(crate) fn has_applicable_protection(
    game: &GameState,
    target_id: ObjectId,
    source: ObjectSubject<'_>,
    view: &crate::derived_view::DerivedGameView<'_>,
    ignores_grant: impl Fn(&crate::continuous::AbilityEffectOrigin) -> bool,
) -> bool {
    let Some(target) = game.object(target_id) else {
        return false;
    };

    if !protection_characteristics_available(game, target_id) { return false; }
    // A card can have protection in its text box without that ability
    // functioning in its current zone (for example, in a graveyard).
    let target_abilities = view.abilities_rc(target_id);
    let target_abilities = target_abilities
        .as_deref()
        .map(Vec::as_slice)
        .unwrap_or(&target.abilities);
    let characteristics = protection_current_characteristics(game, target_id, view);
    for (slot, ability) in target_abilities
        .iter().enumerate()
        .filter(|(_, ability)| ability.functions_in(&target.zone))
    {
        let crate::ability::AbilityKind::Static(ability) = &ability.kind else {
            continue;
        };
        if ability.has_protection()
            && let Some(protection_from) = ability.protection_from()
        {
            let origin = characteristics.as_ref().and_then(|chars| chars.abilities.origin(slot));
            if let Some(crate::continuous::AbilityOrigin::Effect { effect, .. }) = origin
                && ignores_grant(effect)
            {
                continue;
            }
            if protection_from_subject_with_origin(game, target_id, source, protection_from, view, origin) {
                return true;
            }
        }
    }

    false
}

/// A boolean protection query runs beneath checked targeting/combat/damage
/// owners. Preserve unavailable discovery on their shared failure latch;
/// negation must never turn incomplete characteristics into permission.
fn protection_characteristics_available(game: &GameState, id: ObjectId) -> bool {
    match game.try_current_characteristics(id) {
        Ok(Some(_)) => true,
        Ok(None) => false,
        Err(error) => {
            game.record_token_resource_failure(&crate::effects::ExecutionError::ContinuousDiscovery(error));
            false
        }
    }
}

fn protection_current_characteristics(
    game: &GameState,
    id: ObjectId,
    view: &crate::derived_view::DerivedGameView<'_>,
) -> Option<std::sync::Arc<crate::continuous::CalculatedCharacteristics>> {
    if !protection_characteristics_available(game, id) { return None; }
    let chars = view.current_characteristics_arc(id);
    if chars.is_none() {
        game.record_token_resource_failure(&crate::effects::ExecutionError::ContinuousDiscovery(
            crate::static_ability_processor::StaticEffectDiscoveryError::UnavailableCharacteristics { object: id },
        ));
    }
    chars
}

/// Evaluate one protection quality against live or last-known source data.
/// Shared by targeting and damage prevention.
pub(crate) fn protection_from_subject_with_view(
    game: &GameState,
    target_id: ObjectId,
    source: ObjectSubject<'_>,
    protection_from: &crate::ability::ProtectionFrom,
    view: &crate::derived_view::DerivedGameView<'_>,
) -> bool {
    if matches!(protection_from, crate::ability::ProtectionFrom::ChosenColor) {
        return protection_current_characteristics(game, target_id, view).is_some_and(|chars| {
            chars.abilities.iter().enumerate().any(|(slot, ability)| {
                let crate::ability::AbilityKind::Static(ability) = &ability.kind else { return false; };
                ability.protection_from() == Some(protection_from)
                    && protection_from_subject_with_origin(game, target_id, source, protection_from, view, chars.abilities.origin(slot))
            })
        });
    }
    protection_from_subject_with_origin(game, target_id, source, protection_from, view, None)
}

pub(crate) fn protection_from_subject_with_origin(
    game: &GameState, target_id: ObjectId, source: ObjectSubject<'_>,
    protection_from: &crate::ability::ProtectionFrom,
    view: &crate::derived_view::DerivedGameView<'_>,
    origin: Option<&crate::continuous::AbilityOrigin>,
) -> bool {
    let Some(target) = game.object(target_id) else {
        return false;
    };
    if !protection_characteristics_available(game, target_id)
        || matches!(source, ObjectSubject::Live(object) if !protection_characteristics_available(game, object.id))
    { return false; }
    match protection_from {
        crate::ability::ProtectionFrom::OwnColors => {
            protection_current_characteristics(game, target_id, view)
                .is_some_and(|chars| !chars.colors.intersection(source.protection_colors(game, view)).is_empty())
        }
        crate::ability::ProtectionFrom::ColorsAmong { filter, reference_source } => {
            let reference_id = reference_source.unwrap_or(target_id);
            let Some(reference) = protection_current_characteristics(game, reference_id, view) else { return false; };
            let controller = reference.controller;
            let context = game.filter_context_for(controller, Some(reference_id));
            let colors = source.protection_colors(game, view);
            crate::object_query::candidate_ids_for_filter(game, filter).into_iter().any(|id| {
                !game.is_phased_out(id)
                    && protection_current_characteristics(game, id, view).is_some_and(|chars| !chars.colors.intersection(colors).is_empty())
                    && game.object(id).is_some_and(|object| filter.matches_with_view(object, &context, game, view))
            })
        }
        crate::ability::ProtectionFrom::ChosenPlayer => game
            .chosen_player(target_id)
            .is_some_and(|chosen| source.is_from_player(game, chosen)),
        crate::ability::ProtectionFrom::ChosenColor => {
            let colors = source.protection_colors(game, view);
            game.chosen_color_for_ability(target_id, origin)
                .or_else(|| {
                    let grant = origin?.effect_source()?;
                    target.attachments.contains(&grant).then(|| game.chosen_color(grant)).flatten()
                })
                .is_some_and(|chosen| colors.contains(chosen))
        }
        crate::ability::ProtectionFrom::EachManaValueAmong(filter) => {
            mana_value_matches_scope(game, target_id, source.protection_mana_value(game), filter)
        }
        crate::ability::ProtectionFrom::ManaValuesOtherThanChosenNumber => {
            game.chosen_number(target_id).is_some_and(|number| {
                number != source.protection_mana_value(game)
            })
        }
        crate::ability::ProtectionFrom::ColorsOutsideCommanderIdentity => {
            !colors_outside_commander_identity(game, game.controller_of(target))
                .intersection(source.protection_colors(game, view))
                .is_empty()
        }
        // "Protection from creatures your opponents control" (Crypsis): the
        // quality is read from the protected permanent's point of view, as
        // blocking already does (`protection_prevents_blocking_with_view`).
        crate::ability::ProtectionFrom::Permanents(filter) => {
            // Unbound intrinsic qualities refer to the protected permanent's
            // choices and characteristics. Granted choices were bound to the
            // granting object when its continuous grant was constructed.
            let mut filter_ctx =
                game.filter_context_for(game.controller_of(target), Some(target_id));
            // CR 702.16a: a card type used as a protection quality also
            // describes sources outside the battlefield. Keep the type and
            // controller constraints, removing the implicit permanent zone.
            let mut quality;
            let filter = if source.zone() != Zone::Battlefield
                && filter.zone == Some(Zone::Battlefield)
                && !filter.card_types.is_empty()
                && filter.stack_kind.is_none()
            {
                quality = filter.clone();
                quality.zone = None;
                &quality
            } else {
                filter
            };
            let prospective_spell =
                source.zone() != Zone::Stack && view.is_casting_spell(source.object_id());
            if view.is_casting_spell(source.object_id()) {
                filter_ctx.caster = Some(source.protection_controller(game));
            }
            if prospective_spell
                && let Some(qualities) = prospective_spell_protection_qualities(filter)
            {
                return source.matches(&qualities, &filter_ctx, game);
            }
            // "protection from each of the exiled card's card types" (Mirror
            // Golem): the linked collection is the protected permanent's,
            // not the source's being checked.
            if filter
                .tagged_constraints
                .iter()
                .any(|constraint| constraint.tag.as_str() == crate::tag::SOURCE_EXILED_TAG)
            {
                let linked = game
                    .get_exiled_with_source_links(target_id)
                    .iter()
                    .filter_map(|id| game.object(*id))
                    .filter(|object| object.zone == Zone::Exile)
                    .map(|object| ObjectSnapshot::from_object(object, game))
                    .collect();
                filter_ctx
                    .tagged_objects
                    .insert(crate::tag::SOURCE_EXILED_TAG.into(), linked);
            }
            source.matches(filter, &filter_ctx, game)
        }
        _ => subject_matches_protection(source, protection_from, game, view),
    }
}

/// Check if a source matches a protection quality.
pub fn source_matches_protection(
    source: &Object,
    protection: &crate::ability::ProtectionFrom,
    game: &GameState,
) -> bool {
    let view = crate::derived_view::DerivedGameView::new(game);
    source_matches_protection_with_view(source, protection, game, &view)
}

pub(crate) fn source_matches_protection_with_view(
    source: &Object,
    protection: &crate::ability::ProtectionFrom,
    game: &GameState,
    view: &crate::derived_view::DerivedGameView<'_>,
) -> bool {
    subject_matches_protection(ObjectSubject::Live(source), protection, game, view)
}

/// "Protection from spells" / "from colored spells" read against a card whose
/// castability is being checked before it moves to the stack. That card is
/// the spell that would target (CR 601.2c chooses targets with the spell on
/// the stack, CR 702.16b), so its stack-spell kind is satisfied and only its
/// other qualities are compared. `None` when the quality isn't spell-only.
fn prospective_spell_protection_qualities(filter: &ObjectFilter) -> Option<ObjectFilter> {
    if filter.stack_kind != Some(crate::filter::StackObjectKind::Spell) || !filter.any_of.is_empty()
    {
        return None;
    }
    let mut qualities = filter.clone();
    qualities.stack_kind = None;
    qualities.has_mana_cost = false;
    if qualities.zone == Some(Zone::Stack) {
        qualities.zone = None;
    }
    Some(qualities)
}

fn subject_matches_protection(
    source: ObjectSubject<'_>,
    protection: &crate::ability::ProtectionFrom,
    game: &GameState,
    view: &crate::derived_view::DerivedGameView<'_>,
) -> bool {
    use crate::ability::ProtectionFrom;

    if matches!(source, ObjectSubject::Live(object) if !protection_characteristics_available(game, object.id)) {
        return false;
    }
    let source_colors = source.protection_colors(game, view);

    match protection {
        // Protection from a color or set of colors
        ProtectionFrom::Color(color_set) => {
            // Check if source has any of the colors in the set
            !source_colors.intersection(*color_set).is_empty()
        }
        // Protection from all colors
        ProtectionFrom::AllColors => !source_colors.is_empty(),
        // Protection from creatures
        ProtectionFrom::Creatures => source.protection_has_card_type(view, CardType::Creature),
        // Protection from the chosen player is target-specific and handled by the caller.
        ProtectionFrom::OwnColors | ProtectionFrom::ColorsAmong { .. } => false,
        ProtectionFrom::ChosenPlayer => false,
        ProtectionFrom::ChosenColor => false,
        // Relative to the protected permanent's controller; handled by
        // `protection_from_subject_with_view`.
        ProtectionFrom::ColorsOutsideCommanderIdentity => false,
        // Materialized to `Color` when the granting instruction resolves;
        // an unmaterialized reference protects from nothing.
        ProtectionFrom::ColorsOf(_) | ProtectionFrom::ColorsAmongAtResolution(_) => false,
        // Protection from a card type
        ProtectionFrom::CardType(card_type) => source.protection_has_card_type(view, *card_type),
        // Protection from permanents matching a filter
        ProtectionFrom::Permanents(filter) => {
            let controller = source.protection_controller(game);
            let mut filter_ctx = game.filter_context_for(controller, Some(source.object_id()));
            let prospective_spell =
                source.zone() != Zone::Stack && view.is_casting_spell(source.object_id());
            if view.is_casting_spell(source.object_id()) {
                filter_ctx.caster = Some(controller);
            }
            if prospective_spell
                && let Some(qualities) = prospective_spell_protection_qualities(filter)
            {
                return source.matches(&qualities, &filter_ctx, game);
            }
            source.matches(filter, &filter_ctx, game)
        }
        ProtectionFrom::EachManaValueAmong(_) => false,
        // Relative to the protected permanent's chosen number; handled by
        // `protection_from_subject_with_view`.
        ProtectionFrom::ManaValuesOtherThanChosenNumber => false,
        // Protection from everything
        ProtectionFrom::Everything => true,
        // Protection from colorless (sources with no colors)
        ProtectionFrom::Colorless => source_colors.is_empty(),
    }
}

/// Protection from each color outside a commander's identity grants no abilities
/// when that identity is undefined (CR 903.4f).
pub(crate) fn colors_outside_commander_identity(
    game: &GameState,
    player: crate::ids::PlayerId,
) -> crate::color::ColorSet {
    let Some(identity) = game.defined_commander_color_identity(player) else {
        return crate::color::ColorSet::COLORLESS;
    };
    let mut outside = crate::color::ColorSet::new();
    for color in [
        crate::color::ColorSet::WHITE,
        crate::color::ColorSet::BLUE,
        crate::color::ColorSet::BLACK,
        crate::color::ColorSet::RED,
        crate::color::ColorSet::GREEN,
    ] {
        if identity.intersection(color).is_empty() {
            outside = outside.union(color);
        }
    }
    outside
}

fn mana_value_matches_scope(
    game: &GameState,
    protected_id: ObjectId,
    mana_value: i32,
    scope: &ObjectFilter,
) -> bool {
    let Some(protected) = game.object(protected_id) else {
        return false;
    };
    let filter_ctx = game.filter_context_for(game.controller_of(protected), Some(protected_id));
    let zone = scope.zone.unwrap_or(Zone::Battlefield);
    game.zone_ids(zone).any(|object_id| {
        let Some(object) = game.object(object_id) else {
            return false;
        };
        scope.matches(object, &filter_ctx, game)
            && crate::filter::object_current_mana_value(game, object_id) as i32 == mana_value
    })
}

// These adapters choose characteristics only; protection rules are interpreted
// once above, for both live sources and retained last-known information.
impl ObjectSubject<'_> {
    fn protection_controller(self, game: &GameState) -> PlayerId {
        match self {
            Self::Live(object) => game.controller_of(object),
            Self::Snapshot(snapshot) => snapshot.controller,
        }
    }
    /// CR 702.16k: an object is "from" a player for protection if that
    /// player controls it, or owns it and no other player controls it (only
    /// objects on the battlefield or the stack have a controller).
    fn is_from_player(self, game: &GameState, player: PlayerId) -> bool {
        let (zone, owner) = match self {
            Self::Live(object) => (object.zone, object.owner),
            Self::Snapshot(snapshot) => (snapshot.zone, snapshot.owner),
        };
        if matches!(zone, Zone::Battlefield | Zone::Stack) {
            self.protection_controller(game) == player
        } else {
            owner == player
        }
    }
    fn protection_colors(
        self,
        game: &GameState,
        view: &crate::derived_view::DerivedGameView<'_>,
    ) -> crate::color::ColorSet {
        match self {
            Self::Live(object) => protection_current_characteristics(game, object.id, view).map(|chars| chars.colors).unwrap_or_default(),
            Self::Snapshot(snapshot) => snapshot.colors,
        }
    }
    fn protection_has_card_type(
        self,
        view: &crate::derived_view::DerivedGameView<'_>,
        card_type: CardType,
    ) -> bool {
        match self {
            Self::Live(object) => view.object_has_card_type(object.id, card_type),
            Self::Snapshot(snapshot) => snapshot.card_types.contains(&card_type),
        }
    }
    fn protection_mana_value(self, game: &GameState) -> i32 {
        match self {
            Self::Live(object) => crate::filter::object_current_mana_value(game, object.id) as i32,
            Self::Snapshot(_) => self.mana_value(game),
        }
    }
}

/// Compute all legal targets for a target specification.
///
/// This is the main entry point for determining what can be targeted.
pub fn compute_legal_targets(
    game: &GameState,
    spec: &ChooseSpec,
    caster: PlayerId,
    source_id: Option<ObjectId>,
) -> Vec<Target> {
    let view = crate::derived_view::DerivedGameView::new(game);
    compute_legal_targets_with_tagged_objects_with_view(game, spec, caster, source_id, None, &view)
}

/// Compute legal targets with optional tagged-object filter context.
///
/// This is used by effects that target objects based on previously tagged objects
/// (for example, "creatures that crewed it this turn").
pub fn compute_legal_targets_with_tagged_objects(
    game: &GameState,
    spec: &ChooseSpec,
    caster: PlayerId,
    source_id: Option<ObjectId>,
    tagged_objects: Option<
        &std::collections::HashMap<TagKey, Vec<crate::snapshot::ObjectSnapshot>>,
    >,
) -> Vec<Target> {
    let view = crate::derived_view::DerivedGameView::new(game);
    compute_legal_targets_with_tagged_objects_with_view(
        game,
        spec,
        caster,
        source_id,
        tagged_objects,
        &view,
    )
}

/// Target selection during an ability must retain values and identities produced
/// by earlier instructions, rather than reconstructing them from the source.
pub fn compute_legal_targets_with_execution_context(
    game: &GameState,
    spec: &ChooseSpec,
    ctx: &crate::effects::ExecutionContext,
) -> Vec<Target> {
    let view = crate::derived_view::DerivedGameView::new(game);
    compute_legal_targets_with_execution_context_and_view(game, spec, ctx, &view)
}

pub(crate) fn compute_legal_targets_with_execution_context_and_view(
    game: &GameState,
    spec: &ChooseSpec,
    ctx: &crate::effects::ExecutionContext,
    view: &crate::derived_view::DerivedGameView<'_>,
) -> Vec<Target> {
    if spec.mentions_player_filter(&PlayerFilter::Defending)
        && ctx.combat.defending_player_reference.is_some()
        && let Err(error) = ctx.defending_players(game)
    {
        game.record_token_resource_failure(&error);
        return Vec::new();
    }
    let objects = |filter: &ObjectFilter| {
        compute_object_targets_with_filter_context(
            game,
            filter,
            ctx.controller,
            Some(ctx.source),
            ctx.source_snapshot.as_ref(),
            None,
            None,
            Some(ctx.filter_context(game)),
            view,
        )
    };
    let players = |filter: &PlayerFilter| {
        let filter = match filter {
            PlayerFilter::Target(inner) => inner.as_ref(),
            other => other,
        };
        let mut filter_ctx = ctx.filter_context(game);
        if game.source_snapshot_is_exempt_from_range(Some(ctx.source), ctx.source_snapshot.as_ref())
        {
            filter_ctx.players_in_range = None;
        }
        game.players
            .iter()
            .filter(|p| p.is_in_game())
            .filter(|p| {
                game.can_target_player_from_source_or_snapshot(
                    p.id,
                    Some(ctx.source),
                    ctx.source_snapshot.as_ref(),
                    ctx.controller,
                )
            })
            .filter(|p| player_filter_matches_game(filter, p.id, game, &filter_ctx))
            .map(|p| Target::Player(p.id))
            .collect::<Vec<_>>()
    };
    match spec.base() {
        ChooseSpec::Object(filter) => objects(filter),
        ChooseSpec::Player(filter) => players(filter),
        ChooseSpec::ObjectOrPlayer(object, player) => {
            let mut targets = objects(object);
            targets.extend(players(player));
            targets
        }
        _ => compute_legal_targets_with_tagged_objects_source_snapshot_with_view(
            game,
            spec,
            ctx.controller,
            Some(ctx.source),
            ctx.source_snapshot.as_ref(),
            Some(&ctx.tagged_objects),
            view,
        ),
    }
}

/// Unlike an absent restriction, an unresolvable authored limit is an error.
pub fn resolved_target_aggregate_constraint_with_context(
    game: &GameState,
    spec: &ChooseSpec,
    ctx: &crate::effects::ExecutionContext,
    legal_targets: &[Target],
) -> Result<
    Option<crate::targeting::ResolvedTargetAggregateConstraint>,
    crate::effects::ExecutionError,
> {
    let one_per_card_type = one_per_card_type_slot_masks(game, spec, legal_targets);
    let distinct_values = distinct_target_values(game, spec, legal_targets);
    let Some(constraint) = spec.target_set_aggregate_constraint() else {
        return Ok(slot_constraints(one_per_card_type, distinct_values));
    };
    let maximum = crate::effects::helpers::resolve_value(game, &constraint.maximum, ctx)?;
    Ok(Some(crate::targeting::ResolvedTargetAggregateConstraint {
        metric: constraint.metric,
        maximum,
        one_per_card_type,
        distinct_values,
        target_values: legal_targets
            .iter()
            .map(|target| {
                (
                    *target,
                    match target {
                        Target::Object(id) => {
                            crate::targeting::aggregate_object_value(game, *id, constraint.metric)
                        }
                        Target::Player(_) => 0,
                    },
                )
            })
            .collect(),
    }))
}

pub(crate) fn compute_legal_targets_with_tagged_objects_with_view(
    game: &GameState,
    spec: &ChooseSpec,
    caster: PlayerId,
    source_id: Option<ObjectId>,
    tagged_objects: Option<
        &std::collections::HashMap<TagKey, Vec<crate::snapshot::ObjectSnapshot>>,
    >,
    view: &crate::derived_view::DerivedGameView<'_>,
) -> Vec<Target> {
    compute_legal_targets_with_tagged_objects_source_snapshot_with_view(
        game,
        spec,
        caster,
        source_id,
        None,
        tagged_objects,
        view,
    )
}

pub(crate) fn compute_legal_targets_with_tagged_objects_combat_context_with_view(
    game: &GameState,
    spec: &ChooseSpec,
    caster: PlayerId,
    source_id: Option<ObjectId>,
    source_snapshot: Option<&ObjectSnapshot>,
    tagged_objects: Option<
        &std::collections::HashMap<TagKey, Vec<crate::snapshot::ObjectSnapshot>>,
    >,
    combat_context: Option<(PlayerId, PlayerId)>,
    view: &crate::derived_view::DerivedGameView<'_>,
) -> Vec<Target> {
    match spec {
        ChooseSpec::SurfaceHinted { spec, .. }
        | ChooseSpec::Target(spec)
        | ChooseSpec::WithCount(spec, _)
        | ChooseSpec::WithCountValue(spec, _, _) => {
            compute_legal_targets_with_tagged_objects_combat_context_with_view(
                game,
                spec,
                caster,
                source_id,
                source_snapshot,
                tagged_objects,
                combat_context,
                view,
            )
        }
        ChooseSpec::Object(filter) => compute_object_targets_with_view(
            game,
            filter,
            caster,
            source_id,
            source_snapshot,
            tagged_objects,
            combat_context,
            view,
        ),
        ChooseSpec::ObjectOrPlayer(object_filter, player_filter) => {
            let mut targets = compute_object_targets_with_view(
                game,
                object_filter,
                caster,
                source_id,
                source_snapshot,
                tagged_objects,
                combat_context,
                view,
            );
            targets.extend(compute_player_targets(
                game,
                player_filter,
                caster,
                source_id,
                source_snapshot,
                combat_context,
            ));
            targets
        }
        ChooseSpec::Player(filter) => compute_player_targets(
            game,
            filter,
            caster,
            source_id,
            source_snapshot,
            combat_context,
        ),
        _ => compute_legal_targets_with_tagged_objects_source_snapshot_with_view(
            game,
            spec,
            caster,
            source_id,
            source_snapshot,
            tagged_objects,
            view,
        ),
    }
}

pub(crate) fn compute_legal_targets_with_tagged_objects_source_snapshot_with_view(
    game: &GameState,
    spec: &ChooseSpec,
    caster: PlayerId,
    source_id: Option<ObjectId>,
    source_snapshot: Option<&ObjectSnapshot>,
    tagged_objects: Option<
        &std::collections::HashMap<TagKey, Vec<crate::snapshot::ObjectSnapshot>>,
    >,
    view: &crate::derived_view::DerivedGameView<'_>,
) -> Vec<Target> {
    let tagged_objects = tagged_objects.or_else(|| view.target_reference_bindings());
    match spec {
        ChooseSpec::SurfaceHinted { spec, .. } => {
            compute_legal_targets_with_tagged_objects_source_snapshot_with_view(
                game,
                spec,
                caster,
                source_id,
                source_snapshot,
                tagged_objects,
                view,
            )
        }
        // Target wrapper - recursively compute targets from inner spec
        ChooseSpec::Target(inner) => {
            compute_legal_targets_with_tagged_objects_source_snapshot_with_view(
                game,
                inner,
                caster,
                source_id,
                source_snapshot,
                tagged_objects,
                view,
            )
        }
        // WithCount wrapper - recursively compute targets from inner spec
        ChooseSpec::WithCount(inner, _) | ChooseSpec::WithCountValue(inner, _, _) => {
            compute_legal_targets_with_tagged_objects_source_snapshot_with_view(
                game,
                inner,
                caster,
                source_id,
                source_snapshot,
                tagged_objects,
                view,
            )
        }
        ChooseSpec::AnyTarget => {
            compute_any_targets_with_view(game, caster, source_id, source_snapshot, view)
        }
        ChooseSpec::AnyOtherTarget => {
            compute_any_other_targets_with_view(game, caster, source_id, source_snapshot, view)
        }
        ChooseSpec::PlayerOrPlaneswalker(filter) => {
            compute_player_or_planeswalker_targets_with_view(
                game,
                filter,
                caster,
                source_id,
                source_snapshot,
                view,
            )
        }
        ChooseSpec::AttackedPlayerOrPlaneswalker => Vec::new(),
        ChooseSpec::Player(filter) => {
            compute_player_targets(game, filter, caster, source_id, source_snapshot, None)
        }
        ChooseSpec::Object(filter) => compute_object_targets_with_view(
            game,
            filter,
            caster,
            source_id,
            source_snapshot,
            tagged_objects,
            None,
            view,
        ),
        ChooseSpec::ObjectOrPlayer(object_filter, player_filter) => {
            let mut targets = compute_object_targets_with_view(
                game,
                object_filter,
                caster,
                source_id,
                source_snapshot,
                tagged_objects,
                None,
                view,
            );
            targets.extend(compute_player_targets(
                game,
                player_filter,
                caster,
                source_id,
                source_snapshot,
                None,
            ));
            targets
        }
        // These don't require selection - they're resolved at execution time
        ChooseSpec::Source
        | ChooseSpec::SourceController
        | ChooseSpec::SourceOwner
        | ChooseSpec::SpecificObject(_)
        | ChooseSpec::SpecificPlayer(_)
        | ChooseSpec::Tagged(_)
        | ChooseSpec::All(_)
        | ChooseSpec::EachPlayer(_)
        | ChooseSpec::Iterated => Vec::new(),
    }
}

fn compute_player_or_planeswalker_targets_with_view(
    game: &GameState,
    player_filter: &PlayerFilter,
    caster: PlayerId,
    source_id: Option<ObjectId>,
    source_snapshot: Option<&ObjectSnapshot>,
    view: &crate::derived_view::DerivedGameView<'_>,
) -> Vec<Target> {
    let mut targets = compute_player_targets(
        game,
        player_filter,
        caster,
        source_id,
        source_snapshot,
        None,
    );

    view.prewarm_characteristics(&game.battlefield);
    for &obj_id in &game.battlefield {
        let Some(_obj) = game.object(obj_id) else {
            continue;
        };
        if !view.object_has_card_type(obj_id, CardType::Planeswalker) {
            continue;
        }
        if !game.source_snapshot_is_exempt_from_range(source_id, source_snapshot)
            && !game.object_is_within_range(caster, obj_id, source_id)
        {
            continue;
        }

        if let Some(src_id) = source_id {
            match can_target_object_with_view_and_source_snapshot(
                game,
                obj_id,
                src_id,
                source_snapshot,
                caster,
                view,
            ) {
                TargetingResult::Legal { .. } => targets.push(Target::Object(obj_id)),
                TargetingResult::Invalid(_) => {}
            }
        } else {
            let is_untargetable = game.is_untargetable(obj_id);
            if !is_untargetable {
                targets.push(Target::Object(obj_id));
            }
        }
    }

    targets
}

fn compute_any_targets_with_view(
    game: &GameState,
    caster: PlayerId,
    source_id: Option<ObjectId>,
    source_snapshot: Option<&ObjectSnapshot>,
    view: &crate::derived_view::DerivedGameView<'_>,
) -> Vec<Target> {
    let mut targets = Vec::new();

    let range_exempt = game.source_snapshot_is_exempt_from_range(source_id, source_snapshot);

    // All players in the game and in the source controller's range that the
    // source can target (player hexproof, shroud and protection, CR 115.4).
    for player in &game.players {
        if player.is_in_game()
            && (range_exempt || game.player_is_within_range(caster, player.id))
            && game.can_target_player_from_source_or_snapshot(
                player.id,
                source_id,
                source_snapshot,
                caster,
            )
        {
            targets.push(Target::Player(player.id));
        }
    }

    // All creatures, planeswalkers, and battles on the battlefield
    view.prewarm_characteristics(&game.battlefield);
    for &obj_id in &game.battlefield {
        if let Some(_obj) = game.object(obj_id) {
            if !view.object_has_card_type(obj_id, CardType::Creature)
                && !view.object_has_card_type(obj_id, CardType::Planeswalker)
                && !view.object_has_card_type(obj_id, CardType::Battle)
            {
                continue;
            }
            if !range_exempt && !game.object_is_within_range(caster, obj_id, source_id) {
                continue;
            }

            // Check targeting legality
            if let Some(src_id) = source_id {
                match can_target_object_with_view_and_source_snapshot(
                    game,
                    obj_id,
                    src_id,
                    source_snapshot,
                    caster,
                    view,
                ) {
                    TargetingResult::Legal { .. } => targets.push(Target::Object(obj_id)),
                    TargetingResult::Invalid(_) => {}
                }
            } else {
                // No source - still enforce independent rule prohibitions
                let is_untargetable = game.is_untargetable(obj_id);
                if !is_untargetable {
                    targets.push(Target::Object(obj_id));
                }
            }
        }
    }

    targets
}

fn compute_any_other_targets_with_view(
    game: &GameState,
    caster: PlayerId,
    source_id: Option<ObjectId>,
    source_snapshot: Option<&ObjectSnapshot>,
    view: &crate::derived_view::DerivedGameView<'_>,
) -> Vec<Target> {
    let mut targets = compute_any_targets_with_view(game, caster, source_id, source_snapshot, view);
    if let Some(source_id) = source_id {
        targets.retain(|target| !matches!(target, Target::Object(id) if *id == source_id));
    }
    targets
}

/// Compute legal player targets.
fn compute_player_targets(
    game: &GameState,
    filter: &PlayerFilter,
    controller: PlayerId,
    source_id: Option<ObjectId>,
    source_snapshot: Option<&ObjectSnapshot>,
    combat_context: Option<(PlayerId, PlayerId)>,
) -> Vec<Target> {
    // Unwrap Target wrapper — during legal target computation we want to know
    // which players *could be* targeted, not which are already targeted.
    let filter = match filter {
        PlayerFilter::Target(inner) => inner.as_ref(),
        other => other,
    };

    let mut filter_ctx = target_filter_context(game, controller, source_id);
    if game.source_snapshot_is_exempt_from_range(source_id, source_snapshot) {
        filter_ctx.players_in_range = None;
    }
    apply_combat_target_filter_context(game, &mut filter_ctx, combat_context);

    game.players
        .iter()
        .filter(|p| p.is_in_game())
        .filter(|p| {
            game.can_target_player_from_source_or_snapshot(
                p.id,
                source_id,
                source_snapshot,
                controller,
            )
        })
        .filter(|p| player_filter_matches_game(filter, p.id, game, &filter_ctx))
        .map(|p| Target::Player(p.id))
        .collect()
}

fn compute_object_targets_with_view(
    game: &GameState,
    filter: &ObjectFilter,
    caster: PlayerId,
    source_id: Option<ObjectId>,
    source_snapshot: Option<&ObjectSnapshot>,
    tagged_objects: Option<
        &std::collections::HashMap<TagKey, Vec<crate::snapshot::ObjectSnapshot>>,
    >,
    combat_context: Option<(PlayerId, PlayerId)>,
    view: &crate::derived_view::DerivedGameView<'_>,
) -> Vec<Target> {
    compute_object_targets_with_filter_context(
        game,
        filter,
        caster,
        source_id,
        source_snapshot,
        tagged_objects,
        combat_context,
        None,
        view,
    )
}

fn compute_object_targets_with_filter_context(
    game: &GameState,
    filter: &ObjectFilter,
    caster: PlayerId,
    source_id: Option<ObjectId>,
    source_snapshot: Option<&ObjectSnapshot>,
    tagged_objects: Option<&std::collections::HashMap<TagKey, Vec<ObjectSnapshot>>>,
    combat_context: Option<(PlayerId, PlayerId)>,
    execution_filter: Option<crate::target::FilterContext>,
    view: &crate::derived_view::DerivedGameView<'_>,
) -> Vec<Target> {
    let mut targets = Vec::new();

    let mut candidate_filter;
    let filter = if matches!(
        filter.controller,
        Some(
            crate::target::PlayerFilter::TargetPlayerOrControllerOfTarget
                | crate::target::PlayerFilter::TargetPlayerOrRelatedPlayerOfTarget(_)
        )
    ) {
        candidate_filter = filter.clone();
        candidate_filter.controller = None;
        &candidate_filter
    } else {
        filter
    };

    // Build filter context
    let mut filter_ctx =
        execution_filter.unwrap_or_else(|| target_filter_context(game, caster, source_id));
    filter_ctx.counter_removal_declaration = view.counter_removal_declaration();
    if filter_ctx.source_snapshot.is_none() {
        filter_ctx.source_snapshot = source_snapshot.cloned();
    }
    if filter_ctx.defending_player_reference.is_none()
        && filter_ctx.defending_player.is_none() && filter_ctx.defending_players.is_empty() {
        let combat_filter = target_filter_context(game, caster, source_id);
        filter_ctx.defending_player = combat_filter.defending_player;
        filter_ctx.defending_players = combat_filter.defending_players;
    }
    if game.source_snapshot_is_exempt_from_range(source_id, source_snapshot) {
        filter_ctx.players_in_range = None;
    }
    apply_combat_target_filter_context(game, &mut filter_ctx, combat_context);
    if let Some(tagged) = tagged_objects {
        filter_ctx = filter_ctx.with_tagged_objects(tagged);
    }

    fn uses_source_exiled_collection(filter: &ObjectFilter) -> bool {
        filter
            .tagged_constraints
            .iter()
            .any(|constraint| constraint.tag.as_str() == crate::tag::SOURCE_EXILED_TAG)
            || filter.any_of.iter().any(uses_source_exiled_collection)
    }
    if uses_source_exiled_collection(filter)
        && let Some(source) = source_id
    {
        // Linked-card targets are chosen before an execution context exists.
        // Rebuild the live collection here for both announcement and target
        // revalidation; an old stack snapshot must not restore a broken link.
        let linked = game
            .get_exiled_with_source_links(source)
            .iter()
            .filter_map(|id| {
                game.object(*id).map(|object| {
                    ObjectSnapshot::from_object_with_calculated_characteristics(object, game)
                })
            })
            .collect();
        filter_ctx
            .tagged_objects
            .insert(crate::tag::SOURCE_EXILED_TAG.into(), linked);
    }

    // Target selection commonly follows a zone change (for example, moving a
    // spell from hand to the stack), while continuous state is deliberately
    // still dirty. Candidate narrowing itself can inspect derived card types
    // and controllers, so the batch must happen before that narrowing. Doing
    // it afterwards lets a creature-target filter run one full layer pass per
    // battlefield object before reaching the prewarm below the cliff.
    //
    // Preserve the cheap path for a filter naming one specific object: the
    // broad zone candidate set would otherwise prewarm an entire battlefield
    // for a single-id query.
    let mut prewarm_ids = filter.specific.map_or_else(
        || view.candidate_ids_for_filter(filter),
        |object_id| vec![object_id],
    );
    // Protection and source-qualified targeting rules can inspect the live
    // source's derived colors, types, or abilities. Include it in the same
    // batch so the first protected candidate cannot trigger a singleton
    // full-board baseline after candidate prewarming has completed.
    if let Some(source_id) = source_id
        && !prewarm_ids.contains(&source_id)
    {
        prewarm_ids.push(source_id);
    }
    view.prewarm_characteristics(&prewarm_ids);

    let mut candidate_ids = view.candidate_ids_for_filter_with_context(filter, &filter_ctx);
    // "Target activated or triggered ability" is a disjunction of two
    // stack-kind filters, so the branches say whether it names stack objects.
    fn names_stack_objects(filter: &ObjectFilter) -> bool {
        filter.zone == Some(Zone::Stack)
            || filter.stack_kind.is_some()
            || filter.any_of.iter().any(names_stack_objects)
    }
    let stack_filter = names_stack_objects(filter);
    if stack_filter {
        // Resolution takes the entry off game.stack before processing its
        // instructions. The spell remains targetable until it actually leaves
        // Zone::Stack (CR 608.2). Use only retained spells still in that zone,
        // never an ability sharing a source or a card mid-announcement.
        candidate_ids.extend(game.turn_store.cast_spell_lki.keys().copied().filter(|id| {
            game.object(*id).is_some_and(|object| object.zone == Zone::Stack)
                && !game.stack.iter().any(|entry| !entry.is_ability && entry.object_id == *id)
        }));
    }
    // An ability on the stack is neither a spell nor a permanent (CR 113.1a,
    // 115.1): match stack entries only against the branches that name stack
    // objects, so a "spell or permanent" union doesn't offer the abilities of
    // a matching permanent.
    fn stack_branches_only(filter: &ObjectFilter) -> ObjectFilter {
        if filter.zone == Some(Zone::Stack) || filter.stack_kind.is_some() {
            return filter.clone();
        }
        let mut restricted = filter.clone();
        restricted.any_of = filter
            .any_of
            .iter()
            .filter(|branch| names_stack_objects(branch))
            .map(stack_branches_only)
            .collect();
        restricted
    }
    let stack_entry_filter = stack_filter.then(|| stack_branches_only(filter));
    let mut seen_candidates = std::collections::HashSet::new();
    for object_id in candidate_ids {
        if stack_filter && !seen_candidates.insert(object_id) {
            continue;
        }
        let Some(object) = game.object(object_id) else {
            continue;
        };
        if stack_filter {
            // Each ability on the stack is its own target, named by its
            // `ability_id`, even when several share one source (two
            // activations of one permanent, a storm trigger and its spell).
            for entry in game
                .stack
                .iter()
                .filter(|entry| entry.object_id == object_id)
            {
                let Some(ability_id) = entry.ability_id else {
                    continue;
                };
                if game.grand_melee().is_some() && !game.object_is_on_current_stack(ability_id) {
                    continue;
                }
                let mut entry_ctx = filter_ctx.clone();
                entry_ctx.stack_entry = Some(ability_id);
                let entry_filter = stack_entry_filter.as_ref().unwrap_or(filter);
                if entry_filter.matches_with_view(object, &entry_ctx, game, view) {
                    targets.push(Target::Object(ability_id));
                }
            }
        }
        // The object itself matches a stack branch only as its own stack
        // object (a spell, or an ability copy that has its own object): for
        // a permanent whose abilities are on the stack the hint names no
        // entry, so only the filter's other branches can match it.
        let stack_object_ctx = (stack_filter
            && game.stack.iter().any(|entry| entry.object_id == object_id))
        .then(|| {
            let mut own_ctx = filter_ctx.clone();
            own_ctx.stack_entry = Some(object_id);
            own_ctx
        });
        let candidate_filter_ctx = stack_object_ctx.as_ref().unwrap_or(&filter_ctx);
        if game.grand_melee().is_some()
            && object.zone == Zone::Stack
            && !game.object_is_on_current_stack(object_id)
        {
            continue;
        }
        if !filter.matches_with_view(object, candidate_filter_ctx, game, view) {
            continue;
        }
        // A modal spell is limited to a scope only if every possible
        // targeting mode is limited to it, even after modes are announced.
        if game.effect_store.cant_effects.cant_be_targeted_by_limited_requirements
            .iter().any(|restriction| {
                let scope = &restriction.requirement_scope;
                restriction.object == object_id
                    && crate::game_state::target_requirement_limited_to_scope(filter, scope)
                    && !source_id.and_then(|id| game.object(id))
                        .and_then(|source| source.spell_effect.as_ref())
                        .is_some_and(|program| program.iter().any(|effect| {
                            effect.modal_effect_spec().is_some_and(|modal| {
                                modal.modes.iter().flat_map(|mode| &mode.effects).any(|child| {
                                    child.target_selection_profile().is_some_and(|target| {
                                        target.spec.is_target() && match target.spec.base() {
                                            ChooseSpec::Object(other) =>
                                                !crate::game_state::target_requirement_limited_to_scope(other, scope),
                                            _ => true,
                                        }
                                    })
                                })
                            })
                        }))
            })
        {
            continue;
        }

        if let Some(src_id) = source_id {
            if can_target_object_with_view_and_source_snapshot(
                game,
                object_id,
                src_id,
                source_snapshot,
                caster,
                view,
            )
            .is_legal()
            {
                targets.push(Target::Object(object_id));
            }
            continue;
        }

        let is_untargetable = game.is_untargetable(object_id);
        if !is_untargetable {
            targets.push(Target::Object(object_id));
        }
    }

    if let Some(entry_filter) = stack_entry_filter.as_ref() {
        // A stacked ability survives its source's departure. Its retained
        // source characteristics still qualify it, while stack identity,
        // controller and announced targets come from the live stack entry.
        for entry in game.stack.iter().filter(|entry| entry.is_ability && game.object(entry.object_id).is_none()) {
            let Some(snapshot) = entry.source_snapshot.as_ref() else { continue; };
            let ability_id = entry.target_id();
            if game.grand_melee().is_some() && !game.object_is_on_current_stack(ability_id) {
                continue;
            }
            let mut entry_ctx = filter_ctx.clone();
            entry_ctx.stack_entry = Some(ability_id);
            if entry_filter.matches_snapshot(snapshot, &entry_ctx, game) {
                targets.push(Target::Object(ability_id));
            }
        }
    }
    targets
}

fn target_filter_context(
    game: &GameState,
    controller: PlayerId,
    source_id: Option<ObjectId>,
) -> crate::target::FilterContext {
    let mut filter_ctx = game.filter_context_for(controller, source_id);
    if let Some(source_id) = source_id
        && let Some((defending_player, attacking_player)) =
            combat_players_for_attacking_source(game, source_id)
    {
        apply_combat_target_filter_context(
            game,
            &mut filter_ctx,
            Some((defending_player, attacking_player)),
        );
    }
    filter_ctx
}

fn apply_combat_target_filter_context(
    game: &GameState,
    filter_ctx: &mut crate::target::FilterContext,
    combat_context: Option<(PlayerId, PlayerId)>,
) {
    let Some((defending_player, attacking_player)) = combat_context else {
        return;
    };
    filter_ctx.defending_player = Some(defending_player);
    filter_ctx.attacking_player = Some(attacking_player);
    filter_ctx.defending_players.clear();
    filter_ctx.attacking_players.clear();
    if game.shared_team_turns_enabled() {
        filter_ctx.attacking_players = game.team_players_for(attacking_player);
    }
}

fn combat_players_for_attacking_source(
    game: &GameState,
    source_id: ObjectId,
) -> Option<(PlayerId, PlayerId)> {
    let attack_target = game.current_attack_target_across_lanes(source_id)?;
    let defending_player =
        crate::combat_state::defending_player_for_attack_target(game, attack_target)?;
    let source = game.object(source_id)?;
    Some((defending_player, game.controller_of(source)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ability::{Ability, AbilityKind, ProtectionFrom};
    use crate::card::{CardBuilder, PowerToughness};
    use crate::color::{Color, ColorSet};
    use crate::effect::Comparison;
    use crate::ids::CardId;
    use crate::mana::{ManaCost, ManaSymbol};
    use crate::static_abilities::{
        AnthemCountExpression, GrantAbility, StaticAbility, StaticAbilityId,
    };

    fn create_test_game() -> GameState {
        GameState::new(vec!["Alice".to_string(), "Bob".to_string()], 20)
    }

    fn add_hand_card(game: &mut GameState, id: u32, owner: PlayerId) {
        let card = CardBuilder::new(CardId::from_raw(id), format!("Hand Card {id}"))
            .mana_cost(ManaCost::from_pips(vec![vec![ManaSymbol::Generic(1)]]))
            .card_types(vec![CardType::Creature])
            .power_toughness(PowerToughness::fixed(1, 1))
            .build();
        game.create_object_from_card(&card, owner, Zone::Hand);
    }

    fn create_creature(id: u32, name: &str, controller: PlayerId) -> Object {
        let card = CardBuilder::new(CardId::from_raw(id), name)
            .mana_cost(ManaCost::from_pips(vec![vec![ManaSymbol::Generic(2)]]))
            .card_types(vec![CardType::Creature])
            .power_toughness(PowerToughness::fixed(2, 2))
            .build();

        Object::from_card(
            ObjectId::from_raw(id as u64),
            &card,
            controller,
            Zone::Battlefield,
        )
    }

    fn create_artifact(id: u32, name: &str, controller: PlayerId, mana_value: u8) -> Object {
        let card = CardBuilder::new(CardId::from_raw(id), name)
            .mana_cost(ManaCost::from_pips(vec![vec![ManaSymbol::Generic(
                mana_value,
            )]]))
            .card_types(vec![CardType::Artifact])
            .build();

        Object::from_card(
            ObjectId::from_raw(id as u64),
            &card,
            controller,
            Zone::Battlefield,
        )
    }

    fn create_battle(id: u32, name: &str, controller: PlayerId) -> Object {
        let card = CardBuilder::new(CardId::from_raw(id), name)
            .mana_cost(ManaCost::from_pips(vec![vec![ManaSymbol::Generic(4)]]))
            .card_types(vec![CardType::Battle])
            .build();

        Object::from_card(
            ObjectId::from_raw(id as u64),
            &card,
            controller,
            Zone::Battlefield,
        )
    }

    fn create_planeswalker(id: u32, name: &str, controller: PlayerId) -> Object {
        let card = CardBuilder::new(CardId::from_raw(id), name)
            .mana_cost(ManaCost::from_pips(vec![vec![ManaSymbol::Generic(4)]]))
            .card_types(vec![CardType::Planeswalker])
            .build();

        Object::from_card(
            ObjectId::from_raw(id as u64),
            &card,
            controller,
            Zone::Battlefield,
        )
    }

    fn create_land(id: u32, name: &str, controller: PlayerId) -> Object {
        let card = CardBuilder::new(CardId::from_raw(id), name)
            .card_types(vec![CardType::Land])
            .build();

        Object::from_card(
            ObjectId::from_raw(id as u64),
            &card,
            controller,
            Zone::Battlefield,
        )
    }

    fn add_static_ability(obj: &mut Object, ability: StaticAbility) {
        obj.abilities_mut().push(Ability {
            kind: AbilityKind::Static(ability),
            designations: Default::default(),
            functional_zones: vec![Zone::Battlefield],
        });
    }

    #[test]
    fn dirty_wide_creature_target_enumeration_batches_before_candidate_narrowing() {
        use crate::continuous::{ContinuousEffect, EffectTarget, Modification};

        let mut game = create_test_game();
        let alice = PlayerId::from_index(0);
        let creatures = (1..=96)
            .map(|id| {
                let mut creature = create_creature(id, &format!("Creature {id}"), alice);
                if id == 1 {
                    // Force target legality to inspect the live spell source's
                    // derived color after the broad candidate batch.
                    add_static_ability(
                        &mut creature,
                        StaticAbility::protection(ProtectionFrom::Color(ColorSet::from(
                            Color::Red,
                        ))),
                    );
                }
                let creature_id = creature.id;
                game.add_object(creature);
                creature_id
            })
            .collect::<Vec<_>>();

        let spell_card = CardBuilder::new(CardId::from_raw(10_000), "Targeted Spell")
            .mana_cost(ManaCost::from_pips(vec![vec![ManaSymbol::Green]]))
            .card_types(vec![CardType::Instant])
            .build();
        let spell_id = ObjectId::from_raw(10_000);
        game.add_object(Object::from_card(spell_id, &spell_card, alice, Zone::Stack));

        for modification in [
            Modification::AddAbility(StaticAbility::flying()),
            Modification::AddAbility(StaticAbility::vigilance()),
            Modification::ModifyPowerToughness {
                power: 1,
                toughness: 1,
            },
            Modification::ModifyPowerToughness {
                power: 2,
                toughness: 2,
            },
        ] {
            game.effect_store
                .continuous_effects
                .add_effect(ContinuousEffect::new(
                    creatures[0],
                    alice,
                    EffectTarget::AllCreatures,
                    modification,
                ));
        }
        game.refresh_continuous_state().expect("test continuous state refresh succeeds");

        // The cast pipeline mutates announced/optional-cost state after moving
        // a spell to the stack. `object_mut` conservatively dirties continuous
        // state, matching the state in which target options are enumerated.
        game.object_mut(spell_id)
            .expect("spell should exist")
            .optional_costs_paid = Default::default();
        assert!(!game.continuous_state_is_clean());

        let before = game.work_counters();
        let legal_targets = compute_legal_targets(
            &game,
            &ChooseSpec::target(ChooseSpec::Object(ObjectFilter::creature())),
            alice,
            Some(spell_id),
        );
        let after = game.work_counters();

        assert_eq!(legal_targets.len(), creatures.len());
        assert!(
            after.characteristics_full_recomputes <= before.characteristics_full_recomputes + 1,
            "wide target enumeration must not run one characteristic pass per candidate: before={before:?}, after={after:?}"
        );
        assert!(
            after.dependency_sorts <= before.dependency_sorts + 2,
            "the two layered effect groups should be sorted once per batch, not once per candidate: before={before:?}, after={after:?}"
        );
        assert!(
            after.dependency_pairs_probed <= before.dependency_pairs_probed + 32,
            "dependency probes should scale with the effect set, not the target count: before={before:?}, after={after:?}"
        );
    }

    #[test]
    fn dirty_nonbattlefield_target_filter_reuses_view_prewarms() {
        use crate::continuous::{ContinuousEffect, EffectTarget, Modification};

        let mut game = create_test_game();
        let alice = PlayerId::from_index(0);
        let sources = [
            create_creature(1, "Layer Source One", alice),
            create_creature(2, "Layer Source Two", alice),
        ];
        for source in sources {
            game.add_object(source);
        }
        for card_type in [CardType::Artifact, CardType::Enchantment] {
            game.effect_store
                .continuous_effects
                .add_effect(ContinuousEffect::new(
                    ObjectId::from_raw(1),
                    alice,
                    EffectTarget::AllCreatures,
                    Modification::AddCardTypes(vec![card_type]),
                ));
        }

        let hand_ids = (0..32)
            .map(|index| {
                let card = CardBuilder::new(
                    CardId::from_raw(20_000 + index),
                    format!("Hand Creature {index}"),
                )
                .card_types(vec![CardType::Creature])
                .power_toughness(PowerToughness::fixed(1, 1))
                .build();
                game.create_object_from_card(&card, alice, Zone::Hand)
            })
            .collect::<Vec<_>>();
        game.refresh_continuous_state()
            .expect("finite prewarm fixture refresh");
        game.object_mut(hand_ids[0])
            .expect("hand card should exist")
            .optional_costs_paid = Default::default();

        let before = game.work_counters();
        let legal_targets = compute_legal_targets(
            &game,
            &ChooseSpec::Object(ObjectFilter::creature().in_zone(Zone::Hand)),
            alice,
            None,
        );
        let after = game.work_counters();

        assert_eq!(legal_targets.len(), hand_ids.len());
        assert_eq!(
            after.characteristics_full_recomputes, before.characteristics_full_recomputes,
            "nonbattlefield candidates should read their pass-local prewarmed characteristics"
        );
        let total_sorts = after
            .dependency_sorts
            .checked_sub(before.dependency_sorts)
            .expect("dependency sort counter is monotonic");
        let shadow_sorts = after
            .shadow_dependency_sorts
            .checked_sub(before.shadow_dependency_sorts)
            .expect("shadow sort counter is monotonic");
        let production_sorts = total_sorts
            .checked_sub(shadow_sorts)
            .expect("reference sorts are included in the total counter");
        assert!(
            production_sorts <= 1,
            "nonbattlefield filter matching should sort the type layer once, not once per card: before={before:?}, after={after:?}"
        );
        #[cfg(feature = "shadow-continuous")]
        assert!(
            shadow_sorts > 0,
            "this fixture must exercise reference validation"
        );
        #[cfg(not(feature = "shadow-continuous"))]
        assert_eq!(
            shadow_sorts, 0,
            "reference work is absent without the shadow feature"
        );
    }

    #[test]
    fn test_can_target_basic_creature() {
        let mut game = create_test_game();
        let p0 = PlayerId::from_index(0);
        let p1 = PlayerId::from_index(1);

        let target = create_creature(1, "Target Creature", p1);
        let source = create_creature(2, "Source Creature", p0);

        let target_id = target.id;
        let source_id = source.id;

        game.add_object(target);
        game.add_object(source);

        let result = can_target_object(&game, target_id, source_id, p0);
        assert!(result.is_legal(), "Basic creature should be targetable");
    }

    #[test]
    fn test_shroud_blocks_all_targeting() {
        let mut game = create_test_game();
        let p0 = PlayerId::from_index(0);
        let p1 = PlayerId::from_index(1);

        let mut target = create_creature(1, "Shrouded Creature", p1);
        add_static_ability(&mut target, StaticAbility::shroud());

        let source = create_creature(2, "Source Creature", p0);

        let target_id = target.id;
        let source_id = source.id;

        game.add_object(target);
        game.add_object(source);

        // Opponent can't target
        let result = can_target_object(&game, target_id, source_id, p0);
        assert!(matches!(
            result,
            TargetingResult::Invalid(TargetingInvalidReason::HasShroud)
        ));

        // Even controller can't target a shrouded permanent
        let result = can_target_object(&game, target_id, source_id, p1);
        assert!(matches!(
            result,
            TargetingResult::Invalid(TargetingInvalidReason::HasShroud)
        ));
    }

    #[test]
    fn targeting_as_though_permission_is_scoped_to_the_allowed_source_controller() {
        let mut game = GameState::new(
            vec![
                "Alice".to_string(),
                "Bob".to_string(),
                "Charlie".to_string(),
            ],
            20,
        );
        let alice = PlayerId::from_index(0);
        let bob = PlayerId::from_index(1);
        let charlie = PlayerId::from_index(2);
        let mut target = create_creature(1, "Hexproof Target", bob);
        add_static_ability(&mut target, StaticAbility::hexproof());
        let alice_source = create_creature(2, "Allowed Source", alice);
        let charlie_source = create_creature(3, "Disallowed Source", charlie);
        let target_id = target.id;
        let alice_source_id = alice_source.id;
        let charlie_source_id = charlie_source.id;
        game.add_object(target);
        game.add_object(alice_source);
        game.add_object(charlie_source);
        game.refresh_continuous_state().unwrap();
        game.effect_store
            .cant_effects
            .targeting_as_though_overrides
            .push(crate::game_state::TargetingAsThoughOverride {
                objects: Some(ObjectFilter::creature().controlled_by(PlayerFilter::Opponent)),
                players: None,
                allowed_source_controller: Some(alice),
                ignored_ability: StaticAbilityId::Hexproof,
                controller: alice,
                source: alice_source_id,
            });

        assert!(
            can_target_object(&game, target_id, alice_source_id, alice).is_legal(),
            "the explicitly permitted controller may target through hexproof"
        );
        assert!(matches!(
            can_target_object(&game, target_id, charlie_source_id, charlie),
            TargetingResult::Invalid(TargetingInvalidReason::HasHexproof)
        ));
    }

    #[test]
    fn test_conditional_granted_shroud_blocks_targeting_when_no_untapped_lands() {
        let mut game = create_test_game();
        let p0 = PlayerId::from_index(0);
        let p1 = PlayerId::from_index(1);

        let mut target = create_creature(1, "Vintara Snapper Variant", p1);
        add_static_ability(
            &mut target,
            StaticAbility::new(
                GrantAbility::source(StaticAbility::shroud()).with_condition(
                    crate::ConditionExpr::CountComparison {
                        count: AnthemCountExpression::MatchingFilter(
                            ObjectFilter::land().you_control().untapped(),
                        ),
                        comparison: Comparison::LessThanOrEqual(0),
                        display: Some("you control no untapped lands".to_string()),
                    },
                ),
            ),
        );

        let source = create_creature(2, "Source Creature", p0);
        let land = create_land(3, "Forest", p1);

        let target_id = target.id;
        let source_id = source.id;
        let land_id = land.id;

        game.add_object(target);
        game.add_object(source);
        game.add_object(land);

        let result = can_target_object(&game, target_id, source_id, p0);
        assert!(
            result.is_legal(),
            "Creature should be targetable while its controller still has an untapped land"
        );

        game.tap(land_id);

        let result = can_target_object(&game, target_id, source_id, p0);
        assert!(matches!(
            result,
            TargetingResult::Invalid(TargetingInvalidReason::HasShroud)
        ));
    }

    #[test]
    fn test_hexproof_blocks_opponent_targeting() {
        let mut game = create_test_game();
        let p0 = PlayerId::from_index(0);
        let p1 = PlayerId::from_index(1);

        let mut target = create_creature(1, "Hexproof Creature", p1);
        add_static_ability(&mut target, StaticAbility::hexproof());

        let source = create_creature(2, "Source Creature", p0);

        let target_id = target.id;
        let source_id = source.id;

        game.add_object(target);
        game.add_object(source);

        // Opponent can't target
        let result = can_target_object(&game, target_id, source_id, p0);
        assert!(matches!(
            result,
            TargetingResult::Invalid(TargetingInvalidReason::HasHexproof)
        ));

        // Controller CAN target their own hexproof creature
        let result = can_target_object(&game, target_id, source_id, p1);
        assert!(
            result.is_legal(),
            "Controller should be able to target own hexproof creature"
        );
    }

    #[test]
    fn test_any_target_includes_battles() {
        let mut game = create_test_game();
        let p0 = PlayerId::from_index(0);
        let p1 = PlayerId::from_index(1);

        let source = create_creature(1, "Source Creature", p0);
        let battle = create_battle(2, "Invasion of Test", p1);
        let battle_id = battle.id;
        let source_id = source.id;

        game.add_object(source);
        game.add_object(battle);

        let legal_targets =
            compute_legal_targets(&game, &ChooseSpec::AnyTarget, p0, Some(source_id));

        assert!(
            legal_targets.contains(&Target::Object(battle_id)),
            "battle permanents should be legal 'any target' choices"
        );
    }

    #[test]
    fn object_or_player_target_unions_matching_objects_and_players() {
        let mut game = create_test_game();
        let alice = PlayerId::from_index(0);
        let bob = PlayerId::from_index(1);

        let source = create_battle(1, "Source Siege", alice);
        let other_battle = create_battle(2, "Other Siege", bob);
        let creature = create_creature(3, "Unrelated Creature", bob);
        let source_id = source.id;
        let other_battle_id = other_battle.id;
        let creature_id = creature.id;
        game.add_object(source);
        game.add_object(other_battle);
        game.add_object(creature);

        let spec = ChooseSpec::target(ChooseSpec::ObjectOrPlayer(
            ObjectFilter::default().with_type(CardType::Battle).other(),
            PlayerFilter::Opponent,
        ));
        let legal_targets = compute_legal_targets(&game, &spec, alice, Some(source_id));

        assert!(legal_targets.contains(&Target::Object(other_battle_id)));
        assert!(legal_targets.contains(&Target::Player(bob)));
        assert!(!legal_targets.contains(&Target::Object(source_id)));
        assert!(!legal_targets.contains(&Target::Object(creature_id)));
        assert!(!legal_targets.contains(&Target::Player(alice)));
    }

    #[test]
    fn price_of_betrayal_target_union_keeps_all_types_and_only_opponents() {
        let mut game = create_test_game();
        let alice = PlayerId::from_index(0);
        let bob = PlayerId::from_index(1);

        let source = create_creature(10, "Price Source", alice);
        let artifact = create_artifact(11, "Eligible Artifact", bob, 2);
        let creature = create_creature(12, "Eligible Creature", bob);
        let planeswalker = create_planeswalker(13, "Eligible Planeswalker", bob);
        let land = create_land(14, "Ineligible Land", bob);
        let source_id = source.id;
        let artifact_id = artifact.id;
        let creature_id = creature.id;
        let planeswalker_id = planeswalker.id;
        let land_id = land.id;
        game.add_object(source);
        game.add_object(artifact);
        game.add_object(creature);
        game.add_object(planeswalker);
        game.add_object(land);

        let spec = ChooseSpec::target(ChooseSpec::ObjectOrPlayer(
            ObjectFilter::default()
                .in_zone(Zone::Battlefield)
                .with_type(CardType::Artifact)
                .with_type(CardType::Creature)
                .with_type(CardType::Planeswalker),
            PlayerFilter::Opponent,
        ));
        let legal_targets = compute_legal_targets(&game, &spec, alice, Some(source_id));

        assert!(legal_targets.contains(&Target::Object(artifact_id)));
        assert!(legal_targets.contains(&Target::Object(creature_id)));
        assert!(legal_targets.contains(&Target::Object(planeswalker_id)));
        assert!(legal_targets.contains(&Target::Player(bob)));
        assert!(!legal_targets.contains(&Target::Object(land_id)));
        assert!(!legal_targets.contains(&Target::Player(alice)));
    }

    #[test]
    fn endless_detour_target_union_keeps_stack_battlefield_and_graveyard_domains() {
        let mut game = create_test_game();
        let alice = PlayerId::from_index(0);
        let bob = PlayerId::from_index(1);

        let source = create_creature(20, "Detour Source", alice);
        let spell_card = CardBuilder::new(CardId::from_raw(21), "Eligible Spell")
            .mana_cost(ManaCost::from_pips(vec![vec![ManaSymbol::Blue]]))
            .card_types(vec![CardType::Instant])
            .build();
        let graveyard_land_card = CardBuilder::new(CardId::from_raw(22), "Eligible Graveyard Land")
            .card_types(vec![CardType::Land])
            .build();
        let hand_card = CardBuilder::new(CardId::from_raw(23), "Ineligible Hand Card")
            .card_types(vec![CardType::Creature])
            .power_toughness(PowerToughness::fixed(2, 2))
            .build();
        let permanent = create_creature(24, "Eligible Permanent", bob);
        let battlefield_land = create_land(25, "Ineligible Battlefield Land", bob);
        let spell = Object::from_card(ObjectId::from_raw(21), &spell_card, bob, Zone::Stack);
        let graveyard_land = Object::from_card(
            ObjectId::from_raw(22),
            &graveyard_land_card,
            bob,
            Zone::Graveyard,
        );
        let hand_object = Object::from_card(ObjectId::from_raw(23), &hand_card, bob, Zone::Hand);
        let source_id = source.id;
        let spell_id = spell.id;
        let permanent_id = permanent.id;
        let graveyard_land_id = graveyard_land.id;
        let battlefield_land_id = battlefield_land.id;
        let hand_id = hand_object.id;
        game.add_object(source);
        game.add_object(spell);
        game.add_object(permanent);
        game.add_object(graveyard_land);
        game.add_object(battlefield_land);
        game.add_object(hand_object);
        game.push_to_stack(crate::game_state::StackEntry::new(spell_id, bob));

        let filter = ObjectFilter::from(ironsmith_core::filter_model::ObjectFilterFields {
            any_of: vec![
                ObjectFilter::spell(),
                ObjectFilter::nonland_permanent(),
                ObjectFilter::default().in_zone(Zone::Graveyard),
            ],
            ..ironsmith_core::filter_model::ObjectFilterFields::from(ObjectFilter::default())
        });
        let spec = ChooseSpec::target(ChooseSpec::Object(filter));
        let legal_targets = compute_legal_targets(&game, &spec, alice, Some(source_id));

        assert!(legal_targets.contains(&Target::Object(spell_id)));
        assert!(legal_targets.contains(&Target::Object(permanent_id)));
        assert!(legal_targets.contains(&Target::Object(graveyard_land_id)));
        assert!(!legal_targets.contains(&Target::Object(battlefield_land_id)));
        assert!(!legal_targets.contains(&Target::Object(hand_id)));
    }

    #[test]
    fn legal_targets_filter_attackers_attacking_you_or_planeswalker_you_control() {
        let mut game = create_test_game();
        let alice = PlayerId::from_index(0);
        let bob = PlayerId::from_index(1);

        let source = create_creature(1, "Trap Door Source", alice);
        let attacking_alice = create_creature(2, "Attacking Alice", bob);
        let attacking_alice_walker = create_creature(3, "Attacking Walker", bob);
        let attacking_bob = create_creature(4, "Attacking Bob", alice);
        let not_attacking = create_creature(5, "Not Attacking", bob);
        let alice_walker = create_planeswalker(6, "Alice Walker", alice);
        let source_id = source.id;
        let attacking_alice_id = attacking_alice.id;
        let attacking_alice_walker_id = attacking_alice_walker.id;
        let attacking_bob_id = attacking_bob.id;
        let not_attacking_id = not_attacking.id;
        let alice_walker_id = alice_walker.id;

        game.add_object(source);
        game.add_object(attacking_alice);
        game.add_object(attacking_alice_walker);
        game.add_object(attacking_bob);
        game.add_object(not_attacking);
        game.add_object(alice_walker);
        game.combat = Some(crate::combat_state::CombatState {
            block_declaration_complete: true,
            attackers: vec![
                crate::combat_state::AttackerInfo {
                    creature: attacking_alice_id,
                    target: crate::combat_state::AttackTarget::Player(alice),
                },
                crate::combat_state::AttackerInfo {
                    creature: attacking_alice_walker_id,
                    target: crate::combat_state::AttackTarget::Planeswalker(alice_walker_id),
                },
                crate::combat_state::AttackerInfo {
                    creature: attacking_bob_id,
                    target: crate::combat_state::AttackTarget::Player(bob),
                },
            ],
            ..Default::default()
        });

        let filter = ObjectFilter::creature()
            .attacking_player_or_planeswalker_controlled_by(PlayerFilter::You);
        let legal_targets =
            compute_legal_targets(&game, &ChooseSpec::Object(filter), alice, Some(source_id));

        assert!(legal_targets.contains(&Target::Object(attacking_alice_id)));
        assert!(legal_targets.contains(&Target::Object(attacking_alice_walker_id)));
        assert!(!legal_targets.contains(&Target::Object(attacking_bob_id)));
        assert!(!legal_targets.contains(&Target::Object(not_attacking_id)));
    }

    #[test]
    fn legal_targets_filter_creatures_defending_player_controls_for_attacking_source() {
        let mut game = create_test_game();
        let alice = PlayerId::from_index(0);
        let bob = PlayerId::from_index(1);

        let source = create_creature(1, "Attacking Source", alice);
        let defending_creature = create_creature(2, "Defending Creature", bob);
        let attacking_creature = create_creature(3, "Attacking Creature", alice);
        let defending_creature_id = defending_creature.id;
        let attacking_creature_id = attacking_creature.id;
        let source_id = source.id;

        game.add_object(source);
        game.add_object(defending_creature);
        game.add_object(attacking_creature);
        game.combat = Some(crate::combat_state::CombatState {
            block_declaration_complete: true,
            attackers: vec![crate::combat_state::AttackerInfo {
                creature: source_id,
                target: crate::combat_state::AttackTarget::Player(bob),
            }],
            ..Default::default()
        });

        let filter = ObjectFilter::creature().controlled_by(PlayerFilter::Defending);
        let legal_targets =
            compute_legal_targets(&game, &ChooseSpec::Object(filter), alice, Some(source_id));

        assert!(legal_targets.contains(&Target::Object(defending_creature_id)));
        assert!(!legal_targets.contains(&Target::Object(attacking_creature_id)));
    }

    #[test]
    fn legal_player_targets_include_planeswalker_controller_as_defending_player() {
        let mut game = create_test_game();
        let alice = PlayerId::from_index(0);
        let bob = PlayerId::from_index(1);

        let source = create_creature(1, "Attacking Source", alice);
        let bob_walker = create_planeswalker(2, "Bob Walker", bob);
        let source_id = source.id;
        let bob_walker_id = bob_walker.id;

        game.add_object(source);
        game.add_object(bob_walker);
        game.combat = Some(crate::combat_state::CombatState {
            block_declaration_complete: true,
            attackers: vec![crate::combat_state::AttackerInfo {
                creature: source_id,
                target: crate::combat_state::AttackTarget::Planeswalker(bob_walker_id),
            }],
            ..Default::default()
        });

        let legal_targets = compute_legal_targets(
            &game,
            &ChooseSpec::Player(PlayerFilter::Defending),
            alice,
            Some(source_id),
        );

        assert!(legal_targets.contains(&Target::Player(bob)));
        assert!(!legal_targets.contains(&Target::Player(alice)));
    }

    #[test]
    fn test_hexproof_from_blocks_matching_sources() {
        let mut game = create_test_game();
        let p0 = PlayerId::from_index(0);
        let p1 = PlayerId::from_index(1);

        // Target has "Hexproof from black"
        let mut target = create_creature(1, "Protected Creature", p1);
        let black_filter = ObjectFilter::from(ironsmith_core::filter_model::ObjectFilterFields {
            colors: Some(ColorSet::from(Color::Black)),
            ..Default::default()
        });
        add_static_ability(&mut target, StaticAbility::hexproof_from(black_filter));

        // Create a black source
        let card = CardBuilder::new(CardId::from_raw(2), "Black Source")
            .mana_cost(ManaCost::from_pips(vec![vec![ManaSymbol::Black]]))
            .card_types(vec![CardType::Instant])
            .build();
        let black_source = Object::from_card(ObjectId::from_raw(2), &card, p0, Zone::Battlefield);
        let own_black_source =
            Object::from_card(ObjectId::from_raw(3), &card, p1, Zone::Battlefield);

        let target_id = target.id;
        let black_source_id = black_source.id;
        let own_black_source_id = own_black_source.id;

        game.add_object(target);
        game.add_object(black_source);
        game.add_object(own_black_source);

        // Black source can't target creature with hexproof from black
        let result = can_target_object(&game, target_id, black_source_id, p0);
        assert!(matches!(
            result,
            TargetingResult::Invalid(TargetingInvalidReason::HasHexproofFrom)
        ));

        // Hexproof from black still allows the protected creature's controller
        // to target it with their own black source.
        let result = can_target_object(&game, target_id, own_black_source_id, p1);
        assert!(result.is_legal());
    }

    #[test]
    fn test_player_hexproof_from_blocks_matching_sources() {
        let mut game = create_test_game();
        let p0 = PlayerId::from_index(0);
        let p1 = PlayerId::from_index(1);

        let card = CardBuilder::new(CardId::from_raw(1), "Blue Source")
            .mana_cost(ManaCost::from_pips(vec![vec![ManaSymbol::Blue]]))
            .card_types(vec![CardType::Instant])
            .build();
        let source = Object::from_card(ObjectId::from_raw(1), &card, p0, Zone::Battlefield);
        let own_source = Object::from_card(ObjectId::from_raw(2), &card, p1, Zone::Battlefield);
        let source_id = source.id;
        let own_source_id = own_source.id;
        game.add_object(source);
        game.add_object(own_source);

        game.effect_store
            .cant_effects
            .player_hexproof_from
            .push(crate::game_state::PlayerCantBeTargetedFrom {
                player: p1,
                source_filter: ObjectFilter::from(ironsmith_core::filter_model::ObjectFilterFields {
                    colors: Some(ColorSet::from(Color::Blue)),
                    ..Default::default()
                }),
                controller: p1,
            });

        let legal_targets = compute_legal_targets(
            &game,
            &ChooseSpec::Player(PlayerFilter::Any),
            p0,
            Some(source_id),
        );

        assert!(
            !legal_targets.contains(&Target::Player(p1)),
            "player with hexproof-from-blue should not be targetable by blue sources"
        );
        assert!(
            legal_targets.contains(&Target::Player(p0)),
            "other legal players should remain targetable"
        );

        let legal_targets = compute_legal_targets(
            &game,
            &ChooseSpec::Player(PlayerFilter::Any),
            p1,
            Some(own_source_id),
        );

        assert!(
            legal_targets.contains(&Target::Player(p1)),
            "hexproof-from player restrictions should not block that player's own matching source"
        );
    }

    #[test]
    fn test_hand_advantage_player_filter_targets_only_qualified_opponent() {
        let mut game = create_test_game();
        let alice = PlayerId::from_index(0);
        let bob = PlayerId::from_index(1);

        add_hand_card(&mut game, 101, alice);
        add_hand_card(&mut game, 102, bob);
        add_hand_card(&mut game, 103, bob);

        let filter = PlayerFilter::CardsInHandAtLeastMoreThanYou {
            base: Box::new(PlayerFilter::Opponent),
            count: 2,
        };
        let legal_targets =
            compute_legal_targets(&game, &ChooseSpec::Player(filter.clone()), alice, None);

        assert!(
            !legal_targets.contains(&Target::Player(bob)),
            "Bob should not be legal while only one card ahead"
        );

        add_hand_card(&mut game, 104, bob);
        let legal_targets = compute_legal_targets(&game, &ChooseSpec::Player(filter), alice, None);

        assert!(
            legal_targets.contains(&Target::Player(bob)),
            "Bob should be legal once he has at least two more cards than Alice"
        );
        assert!(
            !legal_targets.contains(&Target::Player(alice)),
            "the base opponent filter should still exclude Alice"
        );
    }

    #[test]
    fn test_protection_prevents_targeting() {
        let mut game = create_test_game();
        let p0 = PlayerId::from_index(0);
        let p1 = PlayerId::from_index(1);

        // Target has protection from red
        let mut target = create_creature(1, "Pro-Red Creature", p1);
        add_static_ability(
            &mut target,
            StaticAbility::protection(ProtectionFrom::Color(ColorSet::from(Color::Red))),
        );

        // Create a red source
        let card = CardBuilder::new(CardId::from_raw(2), "Red Source")
            .mana_cost(ManaCost::from_pips(vec![vec![ManaSymbol::Red]]))
            .card_types(vec![CardType::Instant])
            .build();
        let red_source = Object::from_card(ObjectId::from_raw(2), &card, p0, Zone::Battlefield);

        let target_id = target.id;
        let red_source_id = red_source.id;

        game.add_object(target);
        game.add_object(red_source);

        // Red source can't target creature with protection from red
        let result = can_target_object(&game, target_id, red_source_id, p0);
        assert!(matches!(
            result,
            TargetingResult::Invalid(TargetingInvalidReason::HasProtection)
        ));
    }

    #[test]
    fn rebbec_architect_of_ascension_mana_value_protection_targets_only_matching_values_you_control()
     {
        let mut game = create_test_game();
        let alice = PlayerId::from_index(0);
        let bob = PlayerId::from_index(1);

        let mut protected = create_artifact(1, "Rebbec-protected artifact", bob, 2);
        add_static_ability(
            &mut protected,
            StaticAbility::protection(ProtectionFrom::EachManaValueAmong(
                ObjectFilter::artifact().controlled_by(PlayerFilter::You),
            )),
        );
        let protected_id = protected.id;

        let matching_source = create_artifact(2, "Mana Value Two Source", alice, 2);
        let matching_source_id = matching_source.id;
        let nonmatching_source = create_artifact(3, "Mana Value Three Source", alice, 3);
        let nonmatching_source_id = nonmatching_source.id;
        let opponent_artifact_same_as_nonmatching =
            create_artifact(4, "Opponent Artifact With Mana Value Three", alice, 3);

        game.add_object(protected);
        game.add_object(matching_source);
        game.add_object(nonmatching_source);
        game.add_object(opponent_artifact_same_as_nonmatching);

        let result = can_target_object(&game, protected_id, matching_source_id, alice);
        assert!(
            matches!(
                result,
                TargetingResult::Invalid(TargetingInvalidReason::HasProtection)
            ),
            "Rebbec, Architect of Ascension should make the artifact illegal to target from a source whose mana value is among artifacts its controller controls"
        );

        let result = can_target_object(&game, protected_id, nonmatching_source_id, alice);
        assert!(
            result.is_legal(),
            "Rebbec, Architect of Ascension should not count artifacts controlled by another player for the protected artifact's mana-value set"
        );
    }

    #[test]
    fn test_protection_from_all_colors() {
        let mut game = create_test_game();
        let p0 = PlayerId::from_index(0);
        let p1 = PlayerId::from_index(1);

        // Target has protection from all colors
        let mut target = create_creature(1, "Pro-Colors Creature", p1);
        add_static_ability(
            &mut target,
            StaticAbility::protection(ProtectionFrom::AllColors),
        );

        // Create a blue source
        let card = CardBuilder::new(CardId::from_raw(2), "Blue Source")
            .mana_cost(ManaCost::from_pips(vec![vec![ManaSymbol::Blue]]))
            .card_types(vec![CardType::Instant])
            .build();
        let blue_source = Object::from_card(ObjectId::from_raw(2), &card, p0, Zone::Battlefield);

        let target_id = target.id;
        let blue_source_id = blue_source.id;

        game.add_object(target);
        game.add_object(blue_source);

        // Colored source can't target creature with protection from all colors
        let result = can_target_object(&game, target_id, blue_source_id, p0);
        assert!(matches!(
            result,
            TargetingResult::Invalid(TargetingInvalidReason::HasProtection)
        ));
    }

    #[test]
    fn test_colorless_bypasses_pro_colors() {
        let mut game = create_test_game();
        let p0 = PlayerId::from_index(0);
        let p1 = PlayerId::from_index(1);

        // Target has protection from all colors
        let mut target = create_creature(1, "Pro-Colors Creature", p1);
        add_static_ability(
            &mut target,
            StaticAbility::protection(ProtectionFrom::AllColors),
        );

        // Create a colorless source
        let card = CardBuilder::new(CardId::from_raw(2), "Colorless Source")
            .mana_cost(ManaCost::from_pips(vec![vec![ManaSymbol::Generic(2)]]))
            .card_types(vec![CardType::Instant])
            .build();
        let colorless_source =
            Object::from_card(ObjectId::from_raw(2), &card, p0, Zone::Battlefield);

        let target_id = target.id;
        let colorless_source_id = colorless_source.id;

        game.add_object(target);
        game.add_object(colorless_source);

        // Colorless source CAN target creature with protection from all colors
        let result = can_target_object(&game, target_id, colorless_source_id, p0);
        assert!(
            result.is_legal(),
            "Colorless source should bypass protection from all colors"
        );
    }

    #[test]
    fn test_protection_from_creatures() {
        let mut game = create_test_game();
        let p0 = PlayerId::from_index(0);
        let p1 = PlayerId::from_index(1);

        // Target has protection from creatures
        let mut target = create_creature(1, "Pro-Creatures", p1);
        add_static_ability(
            &mut target,
            StaticAbility::protection(ProtectionFrom::Creatures),
        );

        // Create a creature source
        let source = create_creature(2, "Attacker", p0);

        let target_id = target.id;
        let source_id = source.id;

        game.add_object(target);
        game.add_object(source);

        // Creature source can't target creature with protection from creatures
        let result = can_target_object(&game, target_id, source_id, p0);
        assert!(matches!(
            result,
            TargetingResult::Invalid(TargetingInvalidReason::HasProtection)
        ));
    }

    #[test]
    fn test_nonexistent_target() {
        let game = create_test_game();
        let p0 = PlayerId::from_index(0);

        let nonexistent_target = ObjectId::from_raw(999);
        let source_id = ObjectId::from_raw(1);

        let result = can_target_object(&game, nonexistent_target, source_id, p0);
        assert!(matches!(
            result,
            TargetingResult::Invalid(TargetingInvalidReason::DoesntExist)
        ));
    }

    #[test]
    fn test_target_not_on_battlefield() {
        let mut game = create_test_game();
        let p0 = PlayerId::from_index(0);
        let p1 = PlayerId::from_index(1);

        // Create a creature in the graveyard
        let card = CardBuilder::new(CardId::from_raw(1), "Dead Creature")
            .mana_cost(ManaCost::from_pips(vec![vec![ManaSymbol::Generic(2)]]))
            .card_types(vec![CardType::Creature])
            .power_toughness(PowerToughness::fixed(2, 2))
            .build();
        let target = Object::from_card(ObjectId::from_raw(1), &card, p1, Zone::Graveyard);

        let source = create_creature(2, "Source", p0);

        let target_id = target.id;
        let source_id = source.id;

        game.add_object(target);
        game.add_object(source);

        let result = can_target_object(&game, target_id, source_id, p0);
        // Zone filtering is now the caller's responsibility (via ObjectFilter),
        // so can_target_object considers non-battlefield objects targetable.
        assert!(matches!(result, TargetingResult::Legal { .. }));
    }
}

#[cfg(test)]
#[path = "subject_tests.rs"]
mod subject_tests;

#[cfg(test)]
#[path = "player_subject_tests.rs"]
mod player_subject_tests;
