//! Retarget stack object effect implementation.
//!
//! Supports text like "Change the target of target spell" and
//! "Choose new targets for target spell or ability".

use crate::decisions::context::{
    SelectObjectsContext, SelectOptionsContext, SelectableObject, SelectableOption,
    TargetRequirementContext, TargetsContext,
};
use crate::effect::{ChoiceCount, EffectOutcome};
use crate::effects::EffectExecutor;
use crate::effects::helpers::{resolve_objects_from_spec, resolve_players_from_spec};
use crate::effects::{ExecutionContext, ExecutionError};
use crate::events::spells::BecomesTargetedEvent;
use crate::filter::ObjectFilterExt as _;
use crate::filter::PlayerFilterExt;
use crate::game_state::{GameState, StackEntry, Target};
use crate::ids::PlayerId;
use crate::target::ChooseSpec;
use crate::targeting::{
    assigned_target_ranges, assigned_target_ranges_ignoring_current_legality,
    normalize_targets_for_requirements,
};
use std::ops::Range;
use crate::triggers::TriggerEvent;
use crate::zone::Zone;
pub use ironsmith_core::{NewTargetRestriction, RetargetMode, RetargetStackObjectEffect};

pub(super) use crate::game_loop::requires_target_selection;

pub(super) fn effects_for_stack_entry(game: &GameState, entry: &StackEntry) -> Result<Vec<crate::effect::Effect>, ExecutionError> {
    if entry.is_ability { return Ok(entry.ability_effects.clone().unwrap_or_default().to_vec()); }
    game.current_spell_program(entry.object_id).map(|program| program.to_vec())
        .map_err(ExecutionError::ContinuousDiscovery)
}

/// The target requirements of a stack object whose targets are being changed
/// or chosen again (CR 115.7, 707.10c), one per target slot, with the range
/// of `entry.targets` each covers.
///
/// Slots come from the entry's announced `target_assignments`, so modal
/// spells (only the chosen modes' targets) and spells with several targets
/// get one requirement per announced "target" word. The number of targets
/// can't change, so each slot keeps its announced count. Legality uses the
/// entry's controller, source LKI and tagged objects, like the CR 608.2b
/// recheck. With `keep_unchanged` (choosing new targets, CR 115.7d), each
/// slot may keep its current targets even if they have become illegal.
pub(super) struct RetargetSlot {
    pub(super) spec: ChooseSpec,
    pub(super) range: Range<usize>,
    pub(super) requirement: TargetRequirementContext,
    /// "Another target ...": this slot's new targets can't repeat the new
    /// targets of earlier slots of the same kind (CR 115.7, 601.2c). The slots are
    /// chosen together, so this is checked on the combined proposal
    /// ([`retarget_proposal_respects_other_targets`]).
    pub(super) excludes_prior_same_kind_targets: bool,
}

/// Whether a combined new-target proposal keeps every "another target" slot
/// distinct from earlier slots of the same kind.
pub(super) fn retarget_proposal_respects_other_targets(
    slots: &[RetargetSlot],
    targets: &[Target],
) -> bool {
    slots.iter().enumerate().all(|(index, slot)| {
        // "Any other target" refers to an earlier target regardless
        // of whether that target was a permanent or a player.
        if matches!(slot.spec.base(), ChooseSpec::AnyOtherTarget) {
            let Some(own) = targets.get(slot.range.clone()) else { return false; };
            return targets[..slot.range.start].iter().all(|target| !own.contains(target));
        }
        if !slot.excludes_prior_same_kind_targets {
            return true;
        }
        let Some(own) = targets.get(slot.range.clone()) else {
            return false;
        };
        slots[..index]
            .iter()
            .filter(|prior| matches!((slot.spec.base(), prior.spec.base()),
                (ChooseSpec::Object(_), ChooseSpec::Object(_)) |
                (ChooseSpec::Player(_), ChooseSpec::Player(_))))
            .filter_map(|prior| targets.get(prior.range.clone()))
            .all(|prior_targets| !own.iter().any(|target| prior_targets.contains(target)))
    })
}

fn is_relative_player_target(filter: &crate::target::PlayerFilter) -> bool {
    use crate::target::PlayerFilter;
    match filter {
        PlayerFilter::Target(inner) | PlayerFilter::AliasedTarget(inner) => is_relative_player_target(inner),
        _ => filter.relative_target_exclusion_base().is_some(),
    }
}

pub(super) fn stack_entry_retarget_requirements(
    game: &GameState,
    entry: &StackEntry,
    keep_unchanged: bool,
) -> Result<Option<Vec<RetargetSlot>>, ExecutionError> {
    let view = crate::derived_view::DerivedGameView::new(game);
    let slot_requirement =
        |spec: &ChooseSpec, range: &Range<usize>, computed: Vec<Target>, relative: bool| {
            let existing = entry.targets.get(range.clone()).unwrap_or(&[]);
            // Current targets first, so a default choice leaves them unchanged.
            let mut legal: Vec<Target> = Vec::new();
            if keep_unchanged {
                for target in existing {
                    if !legal.contains(target) {
                        legal.push(*target);
                    }
                }
            }
            for target in computed {
                if !legal.contains(&target) {
                    legal.push(target);
                }
            }
            let legal_target_sets =
                crate::targeting::legal_target_sets_for_spec(game, spec, &legal);
            let aggregate_constraint = crate::targeting::resolved_target_aggregate_constraint(
                game,
                spec,
                entry.controller,
                Some(entry.object_id),
                &legal,
            );
            RetargetSlot {
                spec: spec.clone(),
                range: range.clone(),
                requirement: TargetRequirementContext {
                    description: "new target".to_string(),
                    legal_targets: legal,
                    legal_target_sets,
                    aggregate_constraint,
                    min_targets: range.len(),
                    max_targets: Some(range.len()),
                    additional_target_budget: 0,
                    distinct_player_group: None,
                    shared_player_group: None,
                },
                excludes_prior_same_kind_targets: relative,
            }
        };

    if !entry.target_assignments.is_empty() {
        let current_assignments = crate::game_loop::current_stack_entry_target_assignments(game, entry)?;
        let mut slots = Vec::with_capacity(entry.target_assignments.len());
        for (index, assignment) in entry.target_assignments.iter().enumerate() {
            if assignment.range.end > entry.targets.len() {
                return Ok(None);
            }
            // The "another target" exclusion is against the earlier slots'
            // *new* targets, so it is checked on the combined proposal rather
            // than against the entry's current targets here.
            let crate::game_loop::AssignmentLegalTargets {
                legal_targets,
                relative_object_target,
                ..
            } = crate::game_loop::stack_entry_assignment_legal_targets(game, entry, index, &view)?;
            // A per-player target declaration consists of distinct fixed
            // participant slots, even though its authored filter is one set.
            // Offer each slot only permanents its designated player controls.
            if matches!(assignment.spec.base(), ChooseSpec::Object(filter)
                if filter.target_controller_fixed_on_announcement)
            {
                let ChooseSpec::Object(filter) = current_assignments[index].spec.base() else {
                    return Ok(None);
                };
                for target_index in assignment.range.clone() {
                    let key = crate::tag::TagKey::from(format!("__announced_target_controller_{target_index}__"));
                    let Some(controller) = entry.tagged_objects.get(&key)
                        .and_then(|snapshots| snapshots.first()).map(|snapshot| snapshot.controller)
                    else { return Err(ExecutionError::IncompleteEvidence("target slot has no announced player binding".into())); };
                    let mut bound_filter = filter.clone();
                    bound_filter.controller = Some(crate::target::PlayerFilter::Specific(controller));
                    bound_filter.target_set_different_controllers = false;
                    bound_filter.target_controller_fixed_on_announcement = false;
                    let spec = ChooseSpec::target(ChooseSpec::Object(bound_filter));
                    let legal = legal_targets.iter().copied().filter(|target|
                        matches!(target, Target::Object(id) if view.current_controller(*id) == Some(controller))
                    ).collect();
                    slots.push(slot_requirement(&spec, &(target_index..target_index + 1), legal, false));
                }
                continue;
            }
            slots.push(slot_requirement(
                &current_assignments[index].spec,
                &assignment.range,
                legal_targets,
                relative_object_target || matches!(current_assignments[index].spec.base(),
                    ChooseSpec::Player(filter) if is_relative_player_target(filter)),
            ));
        }
        return Ok(Some(slots));
    }

    // Entries without announced assignments: derive the slots from the
    // object's top-level target specs.
    let effects = effects_for_stack_entry(game, entry)?;
    let mut specs = Vec::new();
    let mut probe_requirements = Vec::new();
    for effect in &effects {
        let Some(spec) = effect.0.get_target_spec() else {
            continue;
        };
        if !requires_target_selection(spec) {
            continue;
        }
        let count: ChoiceCount = effect.0.get_target_count().unwrap_or_default();
        let legal_targets =
            crate::targeting::compute_legal_targets_with_tagged_objects_source_snapshot_with_view(
                game,
                spec,
                entry.controller,
                Some(entry.object_id),
                entry.source_snapshot.as_ref(),
                (!entry.tagged_objects.is_empty()).then_some(&entry.tagged_objects),
                &view,
            );
        probe_requirements.push(TargetRequirementContext {
            description: effect.0.target_description().to_string(),
            legal_targets,
            legal_target_sets: Vec::new(),
            aggregate_constraint: None,
            min_targets: count.min,
            max_targets: count.max,
            additional_target_budget: 0,
            distinct_player_group: None,
            shared_player_group: None,
        });
        specs.push(spec.clone());
    }
    let Some(ranges) = assigned_target_ranges(&probe_requirements, &entry.targets).or_else(|| {
        assigned_target_ranges_ignoring_current_legality(&probe_requirements, &entry.targets)
    }) else { return Ok(None); };
    Ok(Some(
        specs
            .iter()
            .zip(probe_requirements)
            .zip(ranges.iter())
            .map(|((spec, probe), range)| slot_requirement(spec, range, probe.legal_targets, false))
            .collect(),
    ))
}

fn filter_targets_with_restriction(
    targets: Vec<Target>,
    restriction: Option<&NewTargetRestriction>,
    game: &GameState,
    ctx: &ExecutionContext,
) -> Vec<Target> {
    let Some(restriction) = restriction else {
        return targets;
    };

    let filter_ctx = ctx.filter_context(game);
    targets
        .into_iter()
        .filter(|target| match (restriction, target) {
            (NewTargetRestriction::Player(player_filter), Target::Player(pid)) => {
                player_filter.matches_player(*pid, &filter_ctx)
            }
            (NewTargetRestriction::Object(object_filter), Target::Object(obj_id))
            | (
                NewTargetRestriction::PlayerOrObject {
                    object: object_filter,
                    ..
                },
                Target::Object(obj_id),
            ) => game
                .object(*obj_id)
                .is_some_and(|obj| object_filter.matches(obj, &filter_ctx, game)),
            (NewTargetRestriction::PlayerOrObject { player, .. }, Target::Player(pid)) => {
                player.matches_player(*pid, &filter_ctx)
            }
            _ => false,
        })
        .collect()
}

fn resolve_fixed_target(
    game: &GameState,
    ctx: &ExecutionContext,
    spec: &ChooseSpec,
) -> Result<Target, ExecutionError> {
    if let Ok(objects) = resolve_objects_from_spec(game, spec, ctx)
        && let Some(id) = objects.first()
    {
        return Ok(Target::Object(*id));
    }

    if let Ok(players) = resolve_players_from_spec(game, spec, ctx)
        && let Some(id) = players.first()
    {
        return Ok(Target::Player(*id));
    }

    Err(ExecutionError::InvalidTarget)
}

/// Commit a validated assignment to the exact spell or ability. Distribution
/// remapping is prepared on a clone, so failure never publishes a partial write.
/// `None` means the entry disappeared or its distribution could not be remapped.
pub(super) fn commit_retarget(
    game: &mut GameState,
    identity: crate::ids::ObjectId,
    targets: Vec<Target>,
    provenance: crate::provenance::ProvNodeId,
) -> Option<(bool, Vec<TriggerEvent>)> {
    let index = game.stack.iter().position(|entry| entry.target_id() == identity)?;
    let entry = game.stack[index].clone();
    if entry.targets == targets {
        return Some((false, Vec::new()));
    }
    for (index, target) in targets.iter().enumerate() {
        if entry.targets.get(index) == Some(target) { continue; }
        let key = crate::tag::TagKey::from(format!("__announced_target_controller_{index}__"));
        if let Some(controller) = entry.tagged_objects.get(&key)
            .and_then(|snapshots| snapshots.first()).map(|snapshot| snapshot.controller)
            && !matches!(target, Target::Object(id) if game.current_controller(*id) == Some(controller))
        { return None; }
    }
    // CR 115.7: individually legal replacements must also form a
    // legal pair. Test both proposed endpoints, since both may change.
    if let [Target::Object(first), Target::Object(second)] = targets.as_slice()
        && let Ok(program) = effects_for_stack_entry(game, &entry)
        && let Some(exchange) = crate::game_loop::target_plan::for_effects(&program)
            .and_then(|plan| plan.exchange())
        && exchange.shared_type.is_some()
        && (first == second || !crate::effects::control::exchange_types_match(game, exchange, *first, *second))
    {
        return None;
    }
    let mut updated = entry.clone();
    updated.targets = targets;
    if !updated.remap_target_distributions(&entry.targets) {
        return None;
    }
    let final_targets = updated.targets.clone();
    game.stack[index] = updated;
    game.mark_stack_entries_edited();
    game.refresh_cast_spell_lki_for_stack_index(index);
    game.drop_pending_stale_becomes_targeted_events(
        BecomesTargetedEvent::source_for_stack_entry(&entry),
        entry.is_ability,
        entry.is_ability.then(|| entry.target_id()),
        &final_targets,
    );
    let mut new_targets = Vec::new();
    let mut events = Vec::new();
    for target in final_targets {
        if entry.targets.contains(&target) || new_targets.contains(&target) {
            continue;
        }
        new_targets.push(target);
        events.push(TriggerEvent::new_with_provenance(
            BecomesTargetedEvent::from_stack_entry(target, &entry)
                .with_participant_snapshots(game),
            provenance,
        ));
    }
    Some((true, events))
}

/// [`commit_retarget`] for new targets chosen as a copy is put on the stack
/// (`new_copy`): CR 700.13/707.10c, a copied triggered ability whose new
/// targets make it target an opponent (or what they control) commits a crime
/// its copied targets didn't.
pub(super) fn commit_copy_retarget(
    game: &mut GameState,
    entry: &crate::game_state::StackEntry,
    targets: Vec<Target>,
    provenance: crate::provenance::ProvNodeId,
    new_copy: bool,
) -> Option<(bool, Vec<TriggerEvent>)> {
    let triggered_copy = new_copy
        && entry.is_ability
        && entry.triggering_event.is_some()
        && game
            .object(entry.object_id)
            .is_some_and(|object| object.kind == crate::object::ObjectKind::SpellCopy);
    let previously_criminal = triggered_copy
        && crate::game_loop::targets_commit_crime(game, entry.controller, &entry.targets);
    let (did_change, mut events) = commit_retarget(game, entry.target_id(), targets, provenance)?;
    if did_change
        && triggered_copy
        && !previously_criminal
        && let Some(updated) =
            game.stack.iter().find(|candidate| candidate.target_id() == entry.target_id())
        && crate::game_loop::targets_commit_crime(game, updated.controller, &updated.targets)
    {
        events.push(TriggerEvent::new_with_provenance(
            crate::events::KeywordActionEvent::new(
                crate::events::KeywordActionKind::CommitCrime,
                updated.controller,
                entry.object_id,
                1,
            ),
            provenance,
        ));
    }
    Some((did_change, events))
}

fn resolve_retarget_objects(
    game: &GameState,
    ctx: &mut ExecutionContext,
    chooser: PlayerId,
    spec: &ChooseSpec,
) -> Result<Vec<crate::ids::ObjectId>, ExecutionError> {
    if spec.is_target() {
        return resolve_objects_from_spec(game, spec, ctx);
    }

    match spec.base() {
        ChooseSpec::Object(filter) => {
            let count = spec.count();
            let filter_ctx = ctx.filter_context(game);
            let zone = filter.zone.unwrap_or(Zone::Stack);
            let mut candidates: Vec<SelectableObject> = game
                .zone_ids(zone)
                .filter_map(|id| game.object(id).map(|obj| (id, obj)))
                .filter(|(_, obj)| filter.matches(obj, &filter_ctx, game))
                .map(|(id, obj)| SelectableObject::new(id, obj.name.to_string()))
                .collect();

            if candidates.is_empty() {
                return Ok(Vec::new());
            }

            let min = count.min;
            let max = count.max;
            if min == 0 && max == Some(0) {
                return Ok(Vec::new());
            }

            let description = format!("Choose {} to retarget", filter.description());
            let select_ctx = SelectObjectsContext::new(
                chooser,
                Some(ctx.source),
                description,
                std::mem::take(&mut candidates),
                min,
                max,
            );
            let chosen = ctx
                .decision_maker
                .decide_objects(game, &select_ctx)
                .into_iter()
                .collect();
            if ctx.decision_maker.awaiting_choice() {
                return Ok(Vec::new());
            }
            Ok(chosen)
        }
        ChooseSpec::Tagged(_) | ChooseSpec::SpecificObject(_) | ChooseSpec::Source => {
            resolve_objects_from_spec(game, spec, ctx)
        }
        _ => resolve_objects_from_spec(game, spec, ctx),
    }
}

crate::effect_defaults!(RetargetStackObjectEffect => RetargetStackObjectEffect;
    EffectStructure, CostCapability, PreparedActionCapability, ManaProductionCapability, EffectForecast
);

impl crate::effects::TargetingCapability for RetargetStackObjectEffect {
    fn get_target_spec(&self) -> Option<&ChooseSpec> {
        if self.target.is_target() {
            Some(&self.target)
        } else {
            None
        }
    }

    fn get_target_count(&self) -> Option<ChoiceCount> {
        if self.target.is_target() {
            Some(self.target.count())
        } else {
            None
        }
    }

    fn target_description(&self) -> &'static str {
        "spell or ability to retarget"
    }
}

impl EffectExecutor for RetargetStackObjectEffect {
    fn execute(
        &self,
        game: &mut GameState,
        ctx: &mut ExecutionContext,
    ) -> Result<EffectOutcome, ExecutionError> {
        let chooser_id =
            crate::effects::helpers::resolve_player_filter_as_chooser(game, &self.chooser, ctx)?;
        let object_ids = resolve_retarget_objects(game, ctx, chooser_id, &self.target)?;
        if object_ids.is_empty() {
            return Ok(EffectOutcome::resolved());
        }

        let mut changed = 0;
        let mut events = Vec::new();

        for object_id in object_ids {
            // Abilities share their source's object ID: prefer the most
            // recent entry of the targeted kind (CR 113.1a).
            let kind = super::counter::counter_target_stack_kind(&self.target);
            let Some(stack_idx) = game
                .stack
                .iter()
                .position(|e| e.ability_id == Some(object_id))
                .or_else(|| {
                    kind.and_then(|kind| {
                        game.stack.iter().rposition(|e| {
                            e.object_id == object_id
                                && <crate::filter::ObjectFilter as crate::filter::ObjectFilterExt>::stack_entry_matches_kind(e, kind)
                        })
                    })
                })
                .or_else(|| game.stack.iter().position(|e| e.object_id == object_id))
            else {
                continue;
            };

            if !game.stack[stack_idx].is_ability
                && game
                    .object(object_id)
                    .is_none_or(|obj| obj.zone != Zone::Stack)
            {
                continue;
            }

            let entry = game.stack[stack_idx].clone();
            // "Choose new targets" may leave targets unchanged (CR 115.7d);
            // "change the target" must pick a new legal one if it can
            // (CR 115.7a).
            // Random reselection draws only from currently legal targets.
            // An old, illegal target may stay only if no legal choice exists.
            let keep_unchanged = !self.random_targets
                && ((matches!(self.mode, RetargetMode::All) && !self.require_change)
                    || matches!(self.mode, RetargetMode::One));
            let Some(slots) = stack_entry_retarget_requirements(game, &entry, keep_unchanged)?
            else {
                continue;
            };

            if slots.is_empty() {
                continue;
            }
            let requirements: Vec<TargetRequirementContext> =
                slots.iter().map(|slot| slot.requirement.clone()).collect();

            match &self.mode {
                RetargetMode::One => {
                    // CR 115.7b: choose an occurrence first, including an
                    // occurrence within a multiple-target requirement. Keep
                    // every other occurrence (and its assigned share) intact.
                    let mut eligible = Vec::new();
                    for (slot_index, slot) in slots.iter().enumerate() {
                        let candidates = filter_targets_with_restriction(
                            slot.requirement.legal_targets.clone(),
                            self.new_target_restriction.as_ref(), game, ctx);
                        for index in slot.range.clone() {
                            let legal: Vec<Target> = candidates.iter().copied().filter(|candidate| {
                                if entry.targets[index] == *candidate { return false; }
                                let mut proposal = entry.targets.clone();
                                proposal[index] = *candidate;
                                normalize_targets_for_requirements(&requirements, proposal.clone()).is_some()
                                    && retarget_proposal_respects_other_targets(&slots, &proposal)
                            }).collect();
                            if !legal.is_empty() { eligible.push((index, slot_index, legal)); }
                        }
                    }
                    if eligible.is_empty() { continue; }
                    let chosen = if eligible.len() == 1 { 0 } else {
                        let options = eligible.iter().enumerate().map(|(option, (index, _, _))|
                            SelectableOption::new(option, format!("Change target {}", index + 1))).collect();
                        let context = SelectOptionsContext::new(chooser_id, Some(ctx.source),
                            "Choose target to change", options, 1, 1);
                        let answer = ctx.decision_maker.decide_options(game, &context);
                        if ctx.decision_maker.awaiting_choice() { return Ok(EffectOutcome::count(0)); }
                        let Some(chosen) = answer.first().copied().filter(|index| *index < eligible.len())
                            else { continue; };
                        chosen
                    };
                    let (index, slot_index, legal) = &eligible[chosen];
                    let mut requirement = requirements[*slot_index].clone();
                    requirement.min_targets = 1;
                    requirement.max_targets = Some(1);
                    requirement.legal_targets = legal.clone();
                    // The complete original slot was validated above. Its
                    // count/set constraints do not apply to this single pick.
                    requirement.legal_target_sets.clear();
                    requirement.aggregate_constraint = None;
                    let source_name = game.object(object_id).map(|object| object.name.to_string())
                        .unwrap_or_else(|| "spell or ability".to_string());
                    let context = TargetsContext::new(chooser_id, object_id, source_name,
                        vec![requirement]);
                    let answer = ctx.decision_maker.decide_targets(game, &context);
                    if ctx.decision_maker.awaiting_choice() { return Ok(EffectOutcome::count(0)); }
                    let [target] = answer.as_slice() else { continue; };
                    if !legal.contains(target) { continue; }
                    let mut proposal = entry.targets.clone();
                    proposal[*index] = *target;
                    if let Some((did_change, completion)) = commit_copy_retarget(
                        game, &entry, proposal, ctx.provenance, !self.target.is_target())
                    {
                        changed += i32::from(did_change);
                        events.extend(completion);
                    }
                }
                RetargetMode::All => {
                    let mut adjusted = requirements.clone();
                    let mut any_choice = false;
                    for (req, slot) in adjusted.iter_mut().zip(slots.iter()) {
                        let existing_targets = entry.targets.get(slot.range.clone()).unwrap_or(&[]);
                        let restricted = filter_targets_with_restriction(
                            req.legal_targets.clone(),
                            self.new_target_restriction.as_ref(),
                            game,
                            ctx,
                        );
                        let mut legal: Vec<Target> = req
                            .legal_targets
                            .iter()
                            .copied()
                            .filter(|t| {
                                (keep_unchanged
                                    && !self.random_targets
                                    && existing_targets.contains(t))
                                    || restricted.contains(t)
                            })
                            .collect();

                        if self.require_change {
                            let filtered: Vec<Target> = legal
                                .iter()
                                .copied()
                                .filter(|t| !existing_targets.contains(t))
                                .collect();
                            if filtered.len() >= req.min_targets {
                                legal = filtered;
                            }
                        }

                        // A slot with too few legal new targets stays
                        // unchanged (CR 115.7a).
                        if legal.len() < req.min_targets {
                            legal = existing_targets.to_vec();
                        } else if legal.iter().any(|t| !existing_targets.contains(t)) {
                            any_choice = true;
                        }

                        req.legal_target_sets =
                            crate::targeting::legal_target_sets_for_spec(game, &slot.spec, &legal);
                        req.legal_targets = legal;
                    }

                    if !any_choice {
                        continue;
                    }

                    let source_name = game
                        .object(object_id)
                        .map(|o| o.name.to_string())
                        .unwrap_or_else(|| "spell".to_string());

                    let targets_ctx =
                        TargetsContext::new(chooser_id, object_id, source_name, adjusted.clone());
                    let proposed = if self.random_targets {
                        // CR 115.7: "at random" replaces the chooser; each
                        // slot keeps its number of targets.
                        let mut proposal = Vec::new();
                        for (req, slot) in adjusted.iter().zip(slots.iter()) {
                            let existing = entry.targets.get(slot.range.clone()).unwrap_or(&[]);
                            let mut pool = req.legal_targets.clone();
                            game.shuffle_slice(&mut pool);
                            let wanted = existing.len().max(req.min_targets).min(pool.len());
                            proposal.extend(pool.into_iter().take(wanted));
                        }
                        proposal
                    } else {
                        let proposed = ctx.decision_maker.decide_targets(game, &targets_ctx);
                        if ctx.decision_maker.awaiting_choice() {
                            return Ok(EffectOutcome::count(0));
                        }
                        proposed
                    };
                    let Some(new_targets) = normalize_targets_for_requirements(&adjusted, proposed)
                    else {
                        continue;
                    };
                    // CR 115.7a: never commit a partial change-all proposal.
                    // A fixed slot may be shown unchanged in the decision,
                    // but then the entire original target set is retained.
                    if self.require_change && slots.iter().any(|slot| {
                        let old = entry.targets.get(slot.range.clone()).unwrap_or(&[]);
                        new_targets.get(slot.range.clone()).unwrap_or(&[]).iter()
                            .any(|target| old.contains(target))
                    }) { continue; }
                    if !retarget_proposal_respects_other_targets(&slots, &new_targets) {
                        continue;
                    }

                    if let Some((did_change, completion)) =
                        commit_copy_retarget(
                            game, &entry, new_targets, ctx.provenance, !self.target.is_target(),
                        )
                    {
                        changed += i32::from(did_change);
                        events.extend(completion);
                    }
                }
                // "The copy targets that creature" (Feather): every target
                // instance whose slot can legally take the fixed object
                // becomes it; other slots stay unchanged (CR 115.7, 707.10c).
                RetargetMode::AllToFixed(spec) => {
                    let fixed_target = match resolve_fixed_target(game, ctx, spec) {
                        Ok(target) => target,
                        Err(_) => continue,
                    };
                    if let Some(restriction) = &self.new_target_restriction
                        && filter_targets_with_restriction(
                            vec![fixed_target],
                            Some(restriction),
                            game,
                            ctx,
                        )
                        .is_empty()
                    {
                        continue;
                    }
                    let mut new_targets = entry.targets.clone();
                    for (req, slot) in requirements.iter().zip(slots.iter()) {
                        let legal = filter_targets_with_restriction(
                            req.legal_targets.clone(),
                            self.new_target_restriction.as_ref(),
                            game,
                            ctx,
                        );
                        if !legal.contains(&fixed_target) {
                            continue;
                        }
                        for idx in slot.range.clone() {
                            if let Some(target) = new_targets.get_mut(idx) {
                                *target = fixed_target;
                            }
                        }
                    }
                    if new_targets == entry.targets
                        || !retarget_proposal_respects_other_targets(&slots, &new_targets)
                    {
                        continue;
                    }
                    if let Some((did_change, completion)) =
                        commit_copy_retarget(
                            game, &entry, new_targets, ctx.provenance, !self.target.is_target(),
                        )
                    {
                        changed += i32::from(did_change);
                        events.extend(completion);
                    }
                }
                RetargetMode::OneToFixed(spec) => {
                    let fixed_target = match resolve_fixed_target(game, ctx, spec) {
                        Ok(target) => target,
                        Err(_) => continue,
                    };

                    if let Some(restriction) = &self.new_target_restriction {
                        let filtered = filter_targets_with_restriction(
                            vec![fixed_target],
                            Some(restriction),
                            game,
                            ctx,
                        );
                        if filtered.is_empty() {
                            continue;
                        }
                    }

                    let mut eligible_indices = Vec::new();
                    for (req, slot) in requirements.iter().zip(slots.iter()) {
                        let range = &slot.range;
                        let legal = filter_targets_with_restriction(
                            req.legal_targets.clone(),
                            self.new_target_restriction.as_ref(),
                            game,
                            ctx,
                        );
                        if !legal.contains(&fixed_target) {
                            continue;
                        }
                        // CR 115.3, 115.7d: one instance of "target" can't
                        // name the same object twice, so a requirement that
                        // already targets the fixed object has no change to
                        // it (Spellskite on a divided Fiery Justice).
                        if entry
                            .targets
                            .get(range.clone())
                            .is_some_and(|chosen| chosen.contains(&fixed_target))
                        {
                            continue;
                        }
                        for idx in range.clone() {
                            if entry.targets.get(idx).is_some_and(|t| *t == fixed_target) {
                                continue;
                            }
                            let mut proposal = entry.targets.clone();
                            proposal[idx] = fixed_target;
                            if !retarget_proposal_respects_other_targets(&slots, &proposal) {
                                continue;
                            }
                            eligible_indices.push(idx);
                        }
                    }

                    if eligible_indices.is_empty() {
                        continue;
                    }

                    let chosen_idx = if eligible_indices.len() == 1 {
                        eligible_indices[0]
                    } else {
                        let mut options = Vec::new();
                        for (opt_idx, target_idx) in eligible_indices.iter().enumerate() {
                            let target = entry.targets.get(*target_idx).copied();
                            let description = match target {
                                Some(Target::Player(pid)) => game
                                    .player(pid)
                                    .map(|p| format!("target player {}", p.name))
                                    .unwrap_or_else(|| "target player".to_string()),
                                Some(Target::Object(obj_id)) => game
                                    .object(obj_id)
                                    .map(|o| format!("target {}", o.name))
                                    .unwrap_or_else(|| "target object".to_string()),
                                _ => "target".to_string(),
                            };
                            options.push(SelectableOption::new(opt_idx, description));
                        }
                        let select_ctx = SelectOptionsContext::new(
                            chooser_id,
                            Some(ctx.source),
                            "Choose target to change",
                            options,
                            1,
                            1,
                        );
                        let choice = ctx.decision_maker.decide_options(game, &select_ctx);
                        if ctx.decision_maker.awaiting_choice() {
                            continue;
                        }
                        let Some(idx) = choice.first().copied() else {
                            continue;
                        };
                        let Some(selected) = eligible_indices.get(idx).copied() else {
                            continue;
                        };
                        selected
                    };

                    let mut new_targets = entry.targets.clone();
                    new_targets[chosen_idx] = fixed_target;
                    if let Some((did_change, completion)) =
                        commit_copy_retarget(
                            game, &entry, new_targets, ctx.provenance, !self.target.is_target(),
                        )
                    {
                        changed += i32::from(did_change);
                        events.extend(completion);
                    }
                }
            }
        }

        if self.doesnt_trigger_same_named_sources {
            // "Changing targets this way doesn't trigger abilities of
            // permanents named <this card>" (Psychic Battle).
            let name = game
                .object(ctx.source)
                .map(|object| object.name.to_string())
                .or_else(|| {
                    ctx.source_snapshot
                        .as_ref()
                        .map(|snapshot| snapshot.name.to_string())
                });
            let provenance = ctx.provenance;
            events = events
                .into_iter()
                .map(|event| {
                    let retagged = event.downcast::<BecomesTargetedEvent>().map(|targeted| {
                        targeted.clone().with_untriggered_source_name(name.clone())
                    });
                    match retagged {
                        Some(targeted) => TriggerEvent::new_with_provenance(targeted, provenance),
                        None => event,
                    }
                })
                .collect();
        }
        Ok(EffectOutcome::count(changed).with_events(events))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use crate::card::CardBuilder;
    use crate::effect::Effect;
    use crate::ids::{CardId, PlayerId};
    use crate::resolution::ResolutionProgram;
    use crate::types::CardType;

    #[test]
    fn retarget_to_player_emits_becomes_targeted_event_for_new_player() {
        let mut game = crate::tests::test_helpers::setup_two_player_game();
        let alice = PlayerId::from_index(0);
        let bob = PlayerId::from_index(1);
        let spell = CardBuilder::new(CardId::new(), "Retarget Test Bolt")
            .card_types(vec![CardType::Instant])
            .build();
        let spell_id = game.create_object_from_card(&spell, alice, Zone::Stack);
        game.object_mut(spell_id)
            .expect("spell object exists")
            .spell_effect = Some(
            ResolutionProgram::from_effects(vec![Effect::deal_damage(
                1,
                ChooseSpec::target_player(),
            )])
            .into(),
        );
        game.push_to_stack(
            StackEntry::new(spell_id, alice)
                .with_targets(vec![Target::Player(alice)])
                .with_target_assignments(vec![crate::game_state::TargetAssignment {
                    spec: ChooseSpec::target_player(),
                    range: 0..1,
                }])
                .with_target_distributions(vec![crate::game_state::TargetDistribution {
                    spec: ChooseSpec::target_player(),
                    range: 0..1,
                    allocations: vec![(Target::Player(alice), 3)],
                }]),
        );
        let retarget_source = game.new_object_id();
        let mut ctx = ExecutionContext::new_default(retarget_source, bob);
        let retarget = RetargetStackObjectEffect::new(ChooseSpec::SpecificObject(spell_id))
            .with_mode(RetargetMode::OneToFixed(ChooseSpec::SpecificPlayer(bob)))
            .with_chooser(crate::target::PlayerFilter::You);

        let outcome = retarget
            .execute(&mut game, &mut ctx)
            .expect("retarget should resolve");

        assert_eq!(game.stack[0].targets, vec![Target::Player(bob)]);
        assert_eq!(
            game.stack[0].target_distributions[0].allocations,
            vec![(Target::Player(bob), 3)],
            "the announced amount follows its target slot and cannot be redivided"
        );
        assert!(outcome.events.iter().any(|event| {
            event
                .downcast::<BecomesTargetedEvent>()
                .is_some_and(|becomes_targeted| {
                    becomes_targeted.target_player() == Some(bob)
                        && becomes_targeted.source == spell_id
                        && becomes_targeted.source_controller == alice
                })
        }));
    }
    #[test]
    fn shared_commit_deduplicates_events_and_leaves_unchanged_targets_silent() {
        let mut game = crate::tests::test_helpers::setup_two_player_game();
        let a = PlayerId(0);
        let b = PlayerId(1);
        let source = game.new_object_id();
        game.stack.push(StackEntry::new(source, a).with_targets(vec![Target::Player(a), Target::Player(a)]));
        let provenance = ExecutionContext::new_default(source, a).provenance;
        let (changed, events) = commit_retarget(&mut game, source, vec![Target::Player(b), Target::Player(b)], provenance).unwrap();
        assert!(changed);
        assert_eq!(events.len(), 1);
        let (changed, events) = commit_retarget(&mut game, source, vec![Target::Player(b), Target::Player(b)], provenance).unwrap();
        assert!(!changed);
        assert!(events.is_empty());
    }

    #[test]
    fn shared_commit_preserves_the_original_on_bad_division_and_missing_identity() {
        let mut game = crate::tests::test_helpers::setup_two_player_game();
        let a = PlayerId(0);
        let source = game.new_object_id();
        game.stack.push(StackEntry::new(source, a).with_targets(vec![Target::Player(a)])
            .with_target_distributions(vec![crate::game_state::TargetDistribution {
                spec: ChooseSpec::target_player(), range: 0..2, allocations: vec![(Target::Player(a), 3)],
            }]));
        let provenance = ExecutionContext::new_default(source, a).provenance;
        assert!(commit_retarget(&mut game, source, vec![Target::Player(PlayerId(1))], provenance).is_none());
        assert_eq!(game.stack[0].targets, vec![Target::Player(a)]);
        assert_eq!(game.stack[0].target_distributions[0].allocations, vec![(Target::Player(a), 3)]);
        let absent = game.new_object_id();
        assert!(commit_retarget(&mut game, absent, vec![], provenance).is_none());
    }

    #[test]
    fn shared_commit_uses_ability_identity_when_the_source_has_multiple_entries() {
        let mut game = crate::tests::test_helpers::setup_two_player_game();
        let a = PlayerId(0);
        let source = game.new_object_id();
        let first = game.new_object_id();
        let second = game.new_object_id();
        for identity in [first, second] {
            let mut entry = StackEntry::new(source, a).with_targets(vec![Target::Player(a)]);
            entry.is_ability = true;
            entry.ability_id = Some(identity);
            game.stack.push(entry);
        }
        let provenance = ExecutionContext::new_default(source, a).provenance;
        let (_, events) = commit_retarget(&mut game, second, vec![Target::Player(PlayerId(1))], provenance).unwrap();
        assert_eq!(game.stack[0].targets, vec![Target::Player(a)]);
        assert_eq!(game.stack[1].targets, vec![Target::Player(PlayerId(1))]);
        assert_eq!(events.len(), 1);
    }

}
