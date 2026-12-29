//! Shared runtime helpers for tagged effect execution.

use crate::effect::{Effect, EffectOutcome};
use crate::effects::helpers::resolve_objects_from_spec;
use crate::effects::{ExecutionContext, ResolvedTarget};
use crate::game_state::GameState;
use crate::ids::StableId;
use crate::snapshot::ObjectSnapshot;
use crate::tag::TagKey;
use crate::zone::Zone;
use std::collections::HashSet;

pub(super) fn graveyard_result_tag(tag: &TagKey) -> TagKey {
    TagKey::from(format!("__graveyard_result__{}", tag.as_str()))
}

/// Runtime state captured before tagged effect execution.
#[derive(Debug, Clone, Default)]
pub(crate) struct TaggedRuntimeState {
    pre_snapshots: Vec<ObjectSnapshot>,
    // A stack ability has a distinct target ID. Preserve the source's
    // incarnation separately for references to "that permanent".
    ability_sources: Vec<(crate::ids::ObjectId, crate::ids::ObjectId)>,
    pre_snapshots_from_decision_hints: bool,
    preserve_departure_lki: bool,
    retain_selected_target: bool,
    collective_destruction: bool,
    stable_id_fallback: Option<StableIdFallback>,
    pub(crate) outcome_only: bool,
    result_object_reference: bool,
    tagged_battlefield_entry: bool,
    returned_to_hand: bool,
    /// The pre-snapshots are a bounded choice's whole candidate pool and the
    /// player could leave some of it unchosen, so the pool itself is never
    /// the instruction's result.
    pre_snapshots_are_choice_pool: bool,
    /// Entries already in [`BOUNDED_CHOICE_TAG`] and [`BOUNDED_CHOOSERS_TAG`]
    /// before this instruction ran.
    bounded_choice_mark: (usize, usize),
}

/// The objects a non-target bounded choice actually picked while a tagged
/// instruction ran, recorded where the choice is made. An instruction whose
/// outcome reports no affected objects is still tagged with exactly these.
pub(crate) const BOUNDED_CHOICE_TAG: &str = "__bounded_choice__";
/// The chooser of each such choice, one entry per choice (even of nothing).
pub(crate) const BOUNDED_CHOOSERS_TAG: &str = "__bounded_choosers__";

/// A non-target bounded choice ("up to one creature", "two cards from your
/// hand"): a spec naming its whole candidate pool, and the fewest it must
/// take. The pool keeps the count wrapper without a maximum, since a bare
/// object filter names a prior selection rather than every candidate.
pub(crate) fn bounded_choice_pool(
    spec: &crate::target::ChooseSpec,
) -> Option<(crate::target::ChooseSpec, usize)> {
    match spec {
        crate::target::ChooseSpec::SurfaceHinted { spec, .. } => bounded_choice_pool(spec),
        crate::target::ChooseSpec::WithCount(inner, count)
        | crate::target::ChooseSpec::WithCountValue(inner, count, _)
            if !inner.is_target() =>
        {
            let every = crate::effect::ChoiceCount {
                max: None,
                dynamic_x: false,
                up_to_x: false,
                random: false,
                ..*count
            };
            Some((crate::target::ChooseSpec::WithCount(inner.clone(), every), count.min))
        }
        _ => None,
    }
}

#[derive(Debug, Clone)]
struct StableIdFallback {
    stable_ids: Vec<StableId>,
    zone: Zone,
}

/// Capture snapshots of all object targets currently present in context.
pub(crate) fn capture_target_object_snapshots(
    game: &GameState,
    ctx: &ExecutionContext,
) -> Vec<ObjectSnapshot> {
    let mut snapshots = Vec::new();
    for target in &ctx.targets {
        if let ResolvedTarget::Object(object_id) = target
            && let Some(obj) = game.object(*object_id)
        {
            snapshots.push(ObjectSnapshot::from_object_with_calculated_characteristics(
                obj, game,
            ));
        }
    }
    snapshots
}

pub(crate) fn capture_all_effect_target_snapshots(
    game: &GameState,
    effect: &Effect,
    ctx: &ExecutionContext,
) -> Vec<ObjectSnapshot> {
    capture_effect_snapshots_with_provenance(game, effect, ctx).0
}

fn capture_effect_snapshots_with_provenance(
    game: &GameState,
    effect: &Effect,
    ctx: &ExecutionContext,
) -> (Vec<ObjectSnapshot>, bool, bool) {
    // An all-objects shuffle identifies every original without a
    // selection. Its result contains the new library IDs, so capture the
    // battlefield incarnations before the simultaneous proposal commits.
    let mut action = effect;
    while let Some(wrapper) = action.downcast_ref::<crate::effects::WithIdEffect>() {
        action = &wrapper.effect;
    }
    if let Some(shuffle) = action.downcast_ref::<crate::effects::ShuffleObjectsIntoLibraryEffect>()
        && shuffle.target.is_all()
        && let Ok(ids) = resolve_objects_from_spec(game, &shuffle.target, ctx)
    {
        let snapshots = ids.into_iter()
            .filter_map(|id| snapshot_for_object_reference(game, ctx, id)).collect();
        return (snapshots, false, false);
    }
    // "Those creatures" following damage to each matching permanent refers
    // to the set instructed to take damage, even if some damage is prevented.
    let explicit_target_spec = effect.0.get_target_spec().or_else(|| {
        effect.downcast_ref::<crate::effects::DealDamageEffect>()
            .map(|damage| &damage.target)
            .filter(|spec| spec.is_all())
    }).or_else(|| effect.downcast_ref::<crate::effects::DestroyEffect>()
        .map(|destroy| &destroy.spec).filter(|spec| spec.is_all()));
    if let Some(spec) = explicit_target_spec.filter(|spec| spec.is_target()) {
        if effect.downcast_ref::<crate::effects::DealDamageEffect>().is_some() {
            let targets = crate::effects::helpers::matching_object_targets_for_spec(game, spec, ctx);
            let snapshots = targets.into_iter()
                .filter_map(|id| snapshot_for_object_reference(game, ctx, id))
                .collect();
            return (snapshots, false, false);
        }
        let snapshots = capture_target_object_snapshots(game, ctx);
        if !snapshots.is_empty() {
            return (snapshots, false, false);
        }
    }
    let mut choice_pool = false;
    let mut seen = HashSet::new();
    let specs = explicit_target_spec.map_or_else(
        || effect.0.decision_related_object_specs(),
        |spec| vec![spec.clone()],
    );
    let mut snapshots = Vec::new();
    let hints_require_selection = specs.iter().any(|spec| !matches!(
        spec.base(), crate::target::ChooseSpec::Tagged(_) | crate::target::ChooseSpec::Source
    ));
    for spec in specs {
        if let crate::target::ChooseSpec::Tagged(tag) = spec.base() {
            let tagged = ctx.get_tagged_all(tag).map_or(&[][..], Vec::as_slice);
            // "one of those cards" chooses from the remembered set.
            choice_pool |= bounded_choice_pool(&spec).is_some_and(|(_, min)| tagged.len() > min);
            for snapshot in tagged {
                if seen.insert(snapshot.object_id) {
                    snapshots.push(snapshot.clone());
                }
            }
            continue;
        }
        // Resolving a bounded choice here makes no choice: it would take the
        // first candidates, which need not be the ones the player picks.
        let bounded = bounded_choice_pool(&spec);
        let pool = bounded.as_ref().map_or(&spec, |(pool, _)| pool);
        let Ok(object_ids) = resolve_objects_from_spec(game, pool, ctx) else {
            continue;
        };
        // The player could leave some of the pool unchosen.
        choice_pool |= bounded.is_some_and(|(_, min)| object_ids.len() > min);
        for object_id in object_ids {
            if !seen.insert(object_id) {
                continue;
            }
            if let Some(snapshot) = snapshot_for_object_reference(game, ctx, object_id) {
                snapshots.push(snapshot);
            }
        }
    }
    let from_decision_hints = explicit_target_spec.is_none() && hints_require_selection && !snapshots.is_empty();
    if snapshots.is_empty() && explicit_target_spec.is_none() {
        snapshots = capture_target_object_snapshots(game, ctx);
    }
    (snapshots, from_decision_hints, choice_pool)
}

/// Capture pre-resolution tagging state for a tagged effect execution.
pub(crate) fn capture_tagged_runtime_state(
    game: &GameState,
    effect: &Effect,
    ctx: &ExecutionContext,
) -> TaggedRuntimeState {
    let (mut pre_snapshots, pre_snapshots_from_decision_hints, pre_snapshots_are_choice_pool) =
        capture_effect_snapshots_with_provenance(game, effect, ctx);
    let damage_reference = effect.downcast_ref::<crate::effects::DealDamageEffect>()
        .is_some_and(|damage| damage.target.is_target() || damage.target.is_all());
    if !damage_reference && pre_snapshots.is_empty()
        && let Some(object_id) = ctx.iteration.iterated_object
        && let Some(obj) = game.object(object_id)
    {
        pre_snapshots.push(ObjectSnapshot::from_object_with_calculated_characteristics(
            obj, game,
        ));
    }
    if !damage_reference && pre_snapshots.is_empty()
        && let Some(snapshot) = capture_effect_target_snapshot(game, effect, ctx)
    {
        pre_snapshots.push(snapshot);
    }

    // Ability targets may only be represented by a source or a transient
    // stack id. Leave their dedicated counter receipts intact.
    let targeted_spells = effect.downcast_ref::<crate::effects::CounterEffect>()
        .is_some_and(|counter| counter.target.is_target())
        && !pre_snapshots.is_empty()
        && pre_snapshots.iter().all(|object| object.zone == Zone::Stack);
    let ability_sources = if effect.downcast_ref::<crate::effects::CounterEffect>().is_some() {
        ctx.targets.iter().filter_map(|target| {
            let ResolvedTarget::Object(id) = target else { return None };
            game.stack_ability_entry(*id).map(|entry| (*id, entry.object_id))
        }).collect()
    } else {
        Vec::new()
    };
    TaggedRuntimeState {
        ability_sources,
        pre_snapshots,
        pre_snapshots_from_decision_hints,
        preserve_departure_lki: effect
            .downcast_ref::<crate::effects::SacrificeEffect>()
            .is_some()
            || effect
                .downcast_ref::<crate::effects::SacrificeTargetEffect>()
                .is_some()
            || effect
                .downcast_ref::<crate::effects::DestroyEffect>()
                .is_some(),
        collective_destruction: effect.downcast_ref::<crate::effects::DestroyNoRegenerationEffect>()
            .is_some_and(|destroy| destroy.spec.is_all())
            || effect.downcast_ref::<crate::effects::DestroyEffect>()
                .is_some_and(|destroy| destroy.spec.is_all()),
        retain_selected_target: effect
            .downcast_ref::<crate::effects::DestroyEffect>()
            .is_some_and(|destroy| destroy.spec.is_target())
            || effect.downcast_ref::<crate::effects::RegenerateEffect>()
                .is_some_and(|regenerate| regenerate.target.is_target())
            || damage_reference
            || targeted_spells,
        stable_id_fallback: capture_stable_id_fallback(game, effect, ctx),
        pre_snapshots_are_choice_pool,
        returned_to_hand: effect.downcast_ref::<crate::effects::ReturnToHandEffect>().is_some(),
        bounded_choice_mark: (
            ctx.get_tagged_all(BOUNDED_CHOICE_TAG).map_or(0, Vec::len),
            ctx.tagged_players.get(BOUNDED_CHOOSERS_TAG).map_or(0, Vec::len),
        ),
        outcome_only: false,
        tagged_battlefield_entry: effect
            .downcast_ref::<crate::effects::MoveToZoneEffect>()
            .is_some_and(|moved| {
                moved.zone == Zone::Battlefield
                    && matches!(moved.target.base(), crate::target::ChooseSpec::Tagged(_))
            }),
        // Milling exposes the exact public successors (CR 701.17c), while
        // its affected-object memories retain the original library objects.
        result_object_reference: effect.downcast_ref::<crate::effects::MillEffect>().is_some()
            || effect
                .downcast_ref::<crate::effects::MoveToZoneEffect>()
                .is_some_and(|moved| moved.is_graveyard_return()),
    }
}

/// Apply tagging semantics after the inner effect has resolved.
pub(crate) fn apply_tagged_runtime_state(
    game: &GameState,
    ctx: &mut ExecutionContext,
    tag: TagKey,
    outcome: &EffectOutcome,
    state: TaggedRuntimeState,
) {
    if !state.ability_sources.is_empty() {
        let sources = outcome.action_objects(crate::effect::PriorEffectAction::Countered, None)
            .into_iter()
            .filter_map(|snapshot| {
                let (_, id) = state.ability_sources.iter().find(|(target, _)| *target == snapshot.object_id)?;
                let source = game.object(*id).filter(|obj| obj.zone == Zone::Battlefield)?;
                Some(ObjectSnapshot::from_object_with_calculated_characteristics(source, game))
            }).collect();
        ctx.set_tagged_objects(TagKey::from(format!("__countered_source__{}", tag.as_str())), sources);
    }
    tag_instruction_result(game, ctx, tag.clone(), outcome, state);
    // A tag names cards, not incarnations: a moved card's pre-move memory and
    // its new object are one card (CR 400.7 keeps the stable id), so "the two
    // cards put on top this way" stays two. The first entry is kept; later
    // references follow its stable id to the current object.
    if let Some(snapshots) = ctx.tagged_objects.get_mut(tag.as_str()) {
        let mut seen = HashSet::new();
        snapshots.retain(|snapshot| seen.insert(snapshot.stable_id));
    }
}

fn tag_instruction_result(
    game: &GameState,
    ctx: &mut ExecutionContext,
    tag: TagKey,
    outcome: &EffectOutcome,
    state: TaggedRuntimeState,
) {
    let outcome = outcome.instruction_result();
    // Keep successful graveyard arrivals separate from target LKI;
    // "its controller" still references a regenerated target.
    if (state.collective_destruction || state.preserve_departure_lki)
        && let Some(arrivals) = crate::effects::outcome_recording::action_objects(
            outcome, crate::effect::PriorEffectAction::PutIntoGraveyard, None,
        )
    {
        ctx.set_tagged_objects(graveyard_result_tag(&tag), arrivals);
    }
    if state.collective_destruction {
        // The antecedent of “their total power” is the instructed set,
        // including survivors. “Destroyed this way” uses action memory.
        let objects = if !state.outcome_only && !state.pre_snapshots.is_empty() {
            state.pre_snapshots
        } else {
            outcome.affected_object_memory().unwrap_or_default().to_vec()
        };
        ctx.set_tagged_objects(tag, objects);
        return;
    }
    // A move exports the new incarnation for subsequent operations. Historical
    // queries instead read the selected object's pre-move identity. Keep both
    // receipts, scoped to this execution context, without following a later blink.
    let departed = state
        .pre_snapshots
        .iter()
        .filter(|snapshot| {
            // Decision hints contain every candidate. Only a selected card's
            // departure belongs to this instruction; a replacement may move
            // some other candidate as part of its own program.
            (!state.pre_snapshots_from_decision_hints
                || outcome.chosen_objects().is_some_and(|chosen| chosen.contains(&snapshot.object_id))
                // An all-objects move has no player selection. Its receipt
                // identifies each original that was actually affected. With
                // a selection, an affected non-chosen candidate was moved by
                // a replacement's own program, not by this instruction.
                || (outcome.chosen_objects().is_none()
                    && outcome.affected_objects().is_some_and(|affected| affected.contains(&snapshot.object_id))))
                && game.object(snapshot.object_id).is_none()
                && (game
                    .find_object_by_stable_id(snapshot.stable_id)
                    .and_then(|id| game.object(id))
                    .is_some_and(|object| object.zone != snapshot.zone)
                    // A melded permanent leaves as its component cards, none
                    // of which keeps its identity (CR 713.8c); the recorded
                    // zone-change results are its departure.
                    || game
                        .zone_change_result_ids(snapshot.object_id)
                        .iter()
                        .filter_map(|id| game.object(*id))
                        .any(|object| object.zone != snapshot.zone))
        })
        .cloned()
        .collect::<Vec<_>>();
    if !departed.is_empty() {
        ctx.set_tagged_objects(
            TagKey::from(format!("__pre_move_history__{}", tag.as_str())),
            departed.clone(),
        );
        // A group can contain both a destroyed target and a target
        // saved by a shield. "Those permanents" still refers to both.
        if state.preserve_departure_lki && !state.outcome_only && !state.retain_selected_target {
            ctx.set_tagged_objects(tag, departed);
            return;
        }
    }
    // "That spell's controller" and "that land's controller" refer to
    // the selected target even if the action was replaced. A new spell cast
    // during a counter replacement may have a different controller.
    // Outcome-only tags continue to describe successfully affected objects.
    if state.retain_selected_target && !state.outcome_only {
        // An optional destruction with no chosen target still supplies a
        // known empty antecedent, rather than missing execution evidence.
        ctx.set_tagged_objects(tag, state.pre_snapshots);
        return;
    }
    // An explicit object payload or ResultObjects fact is a result-object
    // contract: the inner effect is returning the identities that subsequent
    // effects should use. This is distinct from affected-object facts and
    // memory, which may be LKI for actions such as destroy. Prefer only this
    // explicit contract before the pre-effect zone-change fallback so tagged
    // moves follow the new object created by rule 400.7 without changing
    // destroy-then-controller semantics.
    // Outcome-only tags describe the affected set as it existed when the
    // action happened (including its origin zone and derived types). Ordinary
    // result references may instead follow the new zone-change incarnation.
    if !state.preserve_departure_lki
        && (!state.outcome_only || state.result_object_reference)
        && let Some(result_ids) = outcome
            .explicit_objects()
            .or_else(|| outcome.result_objects())
    {
        if result_ids.is_empty() {
            ctx.set_tagged_objects(tag, Vec::new());
            return;
        }
        // A compound action may carry result memories for nested moves
        // (e.g. discards while conniving). Reuse only the snapshots of
        // the objects explicitly returned by this instruction.
        let memory = outcome.result_object_memory().unwrap_or_default();
        if memory.iter().map(|snapshot| snapshot.object_id).eq(result_ids.iter().copied()) {
            ctx.set_tagged_objects(tag, memory.to_vec());
            return;
        }
        let snapshots = result_ids
            .iter()
            .filter_map(|id| {
                if let Some(snapshot) = memory.iter().find(|snapshot| snapshot.object_id == *id) {
                    return Some(snapshot.clone());
                }
                game.object(*id)
                    .map(|object| {
                        ObjectSnapshot::from_object_with_calculated_characteristics(object, game)
                    })
                    .or_else(|| game.source_last_known_snapshot(*id).cloned())
            })
            .collect::<Vec<_>>();
        if snapshots.len() != result_ids.len() {
            game.record_token_resource_failure(
                &crate::effects::ExecutionError::IncompleteEvidence(
                    "an explicit result object has no current or retained exact characteristics"
                        .into(),
                ),
            );
        }
        // The explicit result contract is authoritative even when empty, or
        // when a produced object left during a replacement follow-up. Never
        // substitute the original target (e.g. an Aura copied by a token).
        ctx.set_tagged_objects(tag, snapshots);
        return;
    }

    // A tagged input to a battlefield move already has its own memory.
    // MoveToZone publishes explicit objects when a move succeeds or is
    // redirected. With no result, copying the input's LKI
    // here would make an exiled token appear to have returned (CR 111.8).
    if state.tagged_battlefield_entry && !state.outcome_only {
        ctx.set_tagged_objects(tag, Vec::new());
        return;
    }

    // CR 713.8c: a melded or merged permanent can leave as several
    // different cards. Its stable id alone cannot identify those cards.
    // Use the original movement receipt, excluding redirects and any
    // replacement follow-ups. Preserve ordinary objects' pre-move LKI in
    // the same batch when their stable identity did survive the move.
    if state.outcome_only
        && let Some(fallback) = &state.stable_id_fallback
        && let Some(origins) = outcome.affected_object_memory()
        && origins.iter().any(|origin| origin.zone == Zone::Battlefield)
        && let Some(arrivals) = outcome.execution_facts.iter().find_map(|fact| match fact {
            crate::effect::ExecutionFact::OriginalZoneMoveCards(cards) => Some(cards),
            _ => None,
        })
        && (arrivals.len() != origins.len()
            || arrivals.iter().zip(origins).any(|(a, b)| a.stable_id != b.stable_id))
    {
        let by_identity = origins.iter()
            .map(|origin| (origin.stable_id, origin))
            .collect::<std::collections::HashMap<_, _>>();
        if arrivals.iter().any(|arrival| {
            arrival.zone == fallback.zone && !by_identity.contains_key(&arrival.stable_id)
        }) {
            let cards = arrivals.iter()
                .filter(|arrival| {
                    arrival.zone == fallback.zone && game.object(arrival.object_id).is_some()
                })
                .map(|arrival| {
                    by_identity.get(&arrival.stable_id).copied().unwrap_or(arrival).clone()
                })
                .collect();
            ctx.set_tagged_objects(tag, cards);
            return;
        }
    }

    // A redirected permanent still counts as returned (CR 118.11), but a
    // later instruction must not follow it to where it went instead.
    let redirected_return = |snapshot: &ObjectSnapshot| {
        state.returned_to_hand
            && !state.outcome_only
            && game
                .find_object_by_stable_id(snapshot.stable_id)
                .and_then(|id| game.object(id))
                .is_some_and(|object| object.zone != Zone::Hand && object.zone != snapshot.zone)
    };

    // Decision hints describe candidates, not the objects actually selected.
    // Resolve these from exact instruction facts before a destination-based
    // fallback: a replacement may redirect some or all selected objects.
    // Explicit target snapshots retain their existing LKI contract.
    if state.pre_snapshots_from_decision_hints {
        let chosen = !state.outcome_only
            && outcome.execution_facts.iter().any(|fact| {
                matches!(
                    fact,
                    crate::effect::ExecutionFact::ChosenObjectMemory(_)
                        | crate::effect::ExecutionFact::ChosenObjects(_)
                )
            });
        let mut seen = HashSet::new();
        let mut snapshots = outcome
            .execution_facts
            .iter()
            .filter_map(|fact| match fact {
                crate::effect::ExecutionFact::ChosenObjectMemory(memory) if chosen => Some(memory),
                crate::effect::ExecutionFact::AffectedObjectMemory(memory) if !chosen => {
                    Some(memory)
                }
                _ => None,
            })
            .flatten()
            .filter(|memory| seen.insert(memory.object_id))
            .map(|memory| memory.clone())
            .collect::<Vec<_>>();
        // Some producers return exact IDs without memories. Their pre-effect
        // candidate snapshots can supply LKI, but only for those exact IDs.
        for object_id in outcome
            .execution_facts
            .iter()
            .filter_map(|fact| match fact {
                crate::effect::ExecutionFact::ChosenObjects(ids) if chosen => Some(ids),
                crate::effect::ExecutionFact::AffectedObjects(ids) if !chosen => Some(ids),
                _ => None,
            })
            .flatten()
        {
            if seen.insert(*object_id) {
                if let Some(snapshot) = state
                    .pre_snapshots
                    .iter()
                    .find(|snapshot| snapshot.object_id == *object_id)
                    .cloned()
                    .or_else(|| {
                        game.object(*object_id).and_then(|object| {
                            state
                                .pre_snapshots
                                .iter()
                                .find(|snapshot| snapshot.stable_id == object.stable_id)
                                .cloned()
                        })
                    })
                    .or_else(|| snapshot_for_object_reference(game, ctx, *object_id))
                {
                    snapshots.push(snapshot);
                }
            }
        }
        // A declined or empty instruction has no chosen/affected set. Display
        // candidates must never become its result through generic fallback.
        // "Moved/exiled this way" tags qualify successful instruction
        // results by the authored destination. Ordinary reference tags still
        // retain exact selected LKI when replacements redirect the movement.
        if state.outcome_only
            && let Some(fallback) = state.stable_id_fallback.as_ref()
        {
            snapshots.retain(|snapshot| {
                game.find_object_by_stable_id(snapshot.stable_id)
                    .and_then(|id| game.object(id))
                    .is_some_and(|object| object.zone == fallback.zone)
            });
        }
        snapshots.retain(|snapshot| !redirected_return(snapshot));
        let mut distinct_snapshots = HashSet::new();
        snapshots.retain(|snapshot| distinct_snapshots.insert(snapshot.object_id));
        ctx.set_tagged_objects(tag, snapshots);
        return;
    }

    // Zone changes create a new object, but later references such as "that
    // permanent's controller" use the characteristics of the object as it
    // last existed in the old zone. Keep that LKI snapshot when the stable
    // card reached the expected destination; object-resolution helpers can
    // still follow its stable id to the new object when a later effect needs
    // to move or otherwise affect the card itself.
    if let Some(fallback) = state.stable_id_fallback.as_ref()
        && !fallback.stable_ids.is_empty()
    {
        let moved_stable_ids = fallback
            .stable_ids
            .iter()
            .copied()
            .filter(|stable_id| {
                game.find_object_by_stable_id(*stable_id)
                    .and_then(|id| game.object(id))
                    .is_some_and(|object| object.zone == fallback.zone)
            })
            .collect::<HashSet<_>>();
        let snapshots = state
            .pre_snapshots
            .iter()
            .filter(|snapshot| moved_stable_ids.contains(&snapshot.stable_id))
            .cloned()
            .collect::<Vec<_>>();
        if !snapshots.is_empty() || (state.outcome_only && !state.pre_snapshots.is_empty()) {
            ctx.set_tagged_objects(tag, snapshots);
            return;
        }
    }

    // A composition wrapper such as `ForPlayersEffect` may not expose its
    // children's object specs before execution, but its aggregate outcome
    // still carries exact last-known affected-object memories. Prefer those
    // memories before looking up the old IDs in current state; a replacement
    // can leave an object with that ID present but with a different controller
    // or characteristics.
    if state.pre_snapshots.is_empty() || state.outcome_only {
        // Outcome-only tags use the successful affected set, even when target
        // snapshots were captured. Departed target IDs have no live object.
        // A coordinated group appends one fact per child. The singular
        // accessor returns only the first fact, so collect all successful
        // affected-object memories before exposing the group's result set.
        let mut seen = HashSet::new();
        let snapshots = outcome
            .execution_facts
            .iter()
            .filter_map(|fact| match fact {
                crate::effect::ExecutionFact::AffectedObjectMemory(memory) => Some(memory),
                _ => None,
            })
            .flatten()
            .filter(|memory| seen.insert(memory.object_id))
            .filter(|memory| !redirected_return(memory))
            .map(|memory| memory.clone())
            .collect::<Vec<_>>();
        if !snapshots.is_empty() {
            ctx.set_tagged_objects(tag, snapshots);
            return;
        }
    }

    // Primary post-map path: if the effect returned object IDs, tag those.
    let output_ids = outcome_object_candidates(outcome);
    if !output_ids.is_empty() {
        let expected_zone = state
            .stable_id_fallback
            .as_ref()
            .map(|fallback| fallback.zone);
        let snapshots = output_ids
            .iter()
            .filter_map(|id| {
                game.object(*id).and_then(|obj| {
                    expected_zone.is_none_or(|zone| obj.zone == zone).then(|| {
                        ObjectSnapshot::from_object_with_calculated_characteristics(obj, game)
                    })
                })
            })
            .collect::<Vec<_>>();
        if !snapshots.is_empty() {
            ctx.set_tagged_objects(tag, snapshots);
            return;
        }
    }

    // Zone-change fallback: remap stable IDs to the objects' current zone after
    // the effect resolves. This keeps tagged follow-up effects pointed at the
    // new object ids created by rule 400.7 zone changes.
    if let Some(fallback) = state.stable_id_fallback {
        let snapshots = fallback
            .stable_ids
            .into_iter()
            .filter_map(|stable_id| game.find_object_by_stable_id(stable_id))
            .filter_map(|id| {
                game.object(id).and_then(|obj| {
                    (obj.zone == fallback.zone).then(|| {
                        ObjectSnapshot::from_object_with_calculated_characteristics(obj, game)
                    })
                })
            })
            .collect::<Vec<_>>();
        if !snapshots.is_empty() {
            ctx.set_tagged_objects(tag, snapshots);
            return;
        }
    }

    // Generic fallback: preserve the pre-effect target snapshots.
    if state.outcome_only {
        ctx.set_tagged_objects(tag, Vec::new());
    } else if state.pre_snapshots_are_choice_pool
        || ctx.tagged_players.get(BOUNDED_CHOOSERS_TAG).map_or(0, Vec::len)
            > state.bounded_choice_mark.1
    {
        // A bounded choice was made, so the captured candidates are not the
        // result: "up to one creature" with none picked leaves no "it". Tag
        // exactly what was chosen.
        let chosen = ctx
            .get_tagged_all(BOUNDED_CHOICE_TAG)
            .and_then(|choices| choices.get(state.bounded_choice_mark.0..))
            .map(<[ObjectSnapshot]>::to_vec)
            .unwrap_or_default();
        ctx.set_tagged_objects(tag, chosen);
    } else if !state.pre_snapshots.is_empty() {
        ctx.tag_objects(tag, state.pre_snapshots);
    } else {
        // A completed instruction with no selected or produced objects is
        // known empty, so a following reference is not missing evidence.
        ctx.set_tagged_objects(tag, Vec::new());
    }
}

fn outcome_object_candidates(outcome: &EffectOutcome) -> Vec<crate::ids::ObjectId> {
    let mut ids = Vec::new();
    if let Some(objects) = outcome.objects() {
        ids.extend(objects.iter().copied());
    }
    if let Some(results) = outcome.result_objects() {
        ids.extend(results.iter().copied());
    }
    if let Some(affected) = outcome.affected_objects() {
        ids.extend(affected.iter().copied());
    }
    if let Some(memory) = outcome.affected_object_memory() {
        ids.extend(memory.iter().map(|memory| memory.object_id));
    }
    if ids.is_empty()
        && let Some(chosen) = outcome.chosen_objects()
    {
        ids.extend(chosen.iter().copied());
    }
    if ids.is_empty()
        && let Some(memory) = outcome.chosen_object_memory()
    {
        ids.extend(memory.iter().map(|memory| memory.object_id));
    }
    let mut seen = HashSet::new();
    ids.retain(|id| seen.insert(*id));
    ids
}

fn capture_stable_id_fallback(
    game: &GameState,
    effect: &Effect,
    ctx: &ExecutionContext,
) -> Option<StableIdFallback> {
    // A candidate already in the destination zone proves nothing by being
    // found there afterward: "put one of them back on top of your library"
    // leaves every unchosen candidate in the library too. Only candidates
    // outside the destination can witness a move. A bounded choice watches
    // its whole pool, since the player may pick any of it.
    let capture = |spec: &crate::target::ChooseSpec, zone: Zone| {
        let bounded = bounded_choice_pool(spec);
        let pool = bounded.as_ref().map_or(spec, |(pool, _)| pool);
        resolve_objects_from_spec(game, pool, ctx)
            .ok()
            .map(|ids| StableIdFallback {
                stable_ids: ids
                    .into_iter()
                    .filter_map(|id| game.object(id))
                    .filter(|obj| obj.zone != zone)
                    .map(|obj| obj.stable_id)
                    .collect::<Vec<_>>(),
                zone,
            })
    };

    if let Some(exile) = effect.downcast_ref::<crate::effects::ExileEffect>() {
        return capture(&exile.spec, Zone::Exile);
    }
    if let Some(move_to_zone) = effect.downcast_ref::<crate::effects::MoveToZoneEffect>() {
        return capture(&move_to_zone.target, move_to_zone.zone);
    }
    if let Some(return_to_hand) = effect.downcast_ref::<crate::effects::ReturnToHandEffect>() {
        return capture(&return_to_hand.spec, Zone::Hand);
    }
    if let Some(return_all) = effect.downcast_ref::<crate::effects::ReturnAllToBattlefieldEffect>()
    {
        let spec = crate::target::ChooseSpec::all(return_all.filter.clone());
        return capture(&spec, Zone::Battlefield);
    }

    None
}

fn capture_effect_target_snapshot(
    game: &GameState,
    effect: &Effect,
    ctx: &ExecutionContext,
) -> Option<ObjectSnapshot> {
    let spec = effect.0.get_target_spec()?;
    if let crate::target::ChooseSpec::Tagged(tag) = spec.base() {
        return ctx
            .get_tagged_all(tag)
            .and_then(|snapshots| snapshots.first().cloned());
    }
    let object_id = resolve_objects_from_spec(game, spec, ctx)
        .ok()?
        .into_iter()
        .next()?;
    snapshot_for_object_reference(game, ctx, object_id)
}

fn snapshot_for_object_reference(
    game: &GameState,
    ctx: &ExecutionContext,
    object_id: crate::ids::ObjectId,
) -> Option<ObjectSnapshot> {
    if let Some(obj) = game.object(object_id) {
        return Some(ObjectSnapshot::from_object_with_calculated_characteristics(
            obj, game,
        ));
    }
    if let Some(entry) = game.stack_ability_entry(object_id)
        && let Some(mut snapshot) = entry.source_snapshot.clone()
    {
        // A stack ability has its own identity even after its source leaves.
        // References to the chosen ability must keep that stack-entry id.
        snapshot.object_id = object_id;
        snapshot.zone = Zone::Stack;
        snapshot.controller = entry.controller;
        return Some(snapshot);
    }
    if let Some(snapshot) = ctx.target_snapshots.get(&object_id) {
        return Some(snapshot.clone());
    }
    if let Some(snapshot) = ctx.source_snapshot.as_ref()
        && snapshot.object_id == object_id
    {
        return Some(snapshot.clone());
    }
    ctx.tagged_objects
        .values()
        .flat_map(|snapshots| snapshots.iter())
        .find(|snapshot| snapshot.object_id == object_id)
        .cloned()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::card::{CardBuilder, PowerToughness};
    use crate::effects::ResolvedTarget;
    use crate::ids::{CardId, PlayerId};
    use crate::mana::{ManaCost, ManaSymbol};
    use crate::object::Object;
    use crate::types::CardType;

    fn setup_game() -> GameState {
        crate::tests::test_helpers::setup_two_player_game()
    }

    fn create_creature(game: &mut GameState, owner: PlayerId) -> crate::ids::ObjectId {
        let id = game.new_object_id();
        let card = CardBuilder::new(CardId::from_raw(id.0 as u32), "Test Creature")
            .mana_cost(ManaCost::from_pips(vec![
                vec![ManaSymbol::Generic(1)],
                vec![ManaSymbol::Green],
            ]))
            .card_types(vec![CardType::Creature])
            .power_toughness(PowerToughness::fixed(2, 2))
            .build();
        game.add_object(Object::from_card(id, &card, owner, Zone::Battlefield));
        id
    }

    fn assert_candidate_preview_uses_exact_results(kind: u8) {
        let mut game = setup_game();
        let alice = PlayerId::from_index(0);
        let selected = [
            create_creature(&mut game, alice),
            create_creature(&mut game, alice),
        ];
        let unchosen = create_creature(&mut game, alice);
        let source = game.new_object_id();
        let mut ctx = ExecutionContext::new_default(source, alice);
        let effect = Effect::new(crate::effects::SacrificeEffect::player(
            crate::filter::ObjectFilter::creature(),
            2,
            crate::target::PlayerFilter::You,
        ));
        let mut runtime = capture_tagged_runtime_state(&game, &effect, &ctx);
        assert!(runtime.pre_snapshots_from_decision_hints);
        runtime.outcome_only = kind == 1;
        let memories = selected
            .iter()
            .map(|id| {
                Clone::clone(&ObjectSnapshot::from_object(
                    game.object(*id).unwrap(),
                    &game,
                ))
            })
            .collect();
        if kind != 3 {
            game.move_object_by_effect(selected[0], Zone::Graveyard)
                .unwrap();
            game.move_object_by_effect(selected[1], Zone::Exile)
                .unwrap();
        }
        let outcome = match kind {
            0 => EffectOutcome::count(2).with_chosen_object_memory(memories),
            1 => EffectOutcome::count(2)
                .with_affected_object_memory(memories)
                .with_affected_objects(vec![
                    game.player(alice).unwrap().graveyard[0],
                    game.exile[0],
                ]),
            2 => EffectOutcome::count(2).with_execution_fact(
                crate::effect::ExecutionFact::ChosenObjects(selected.to_vec()),
            ),
            3 => EffectOutcome::declined(),
            _ => unreachable!(),
        };
        apply_tagged_runtime_state(&game, &mut ctx, TagKey::new("chosen"), &outcome, runtime);
        let snapshots = ctx.get_tagged_all("chosen").cloned().unwrap_or_default();
        let actual = snapshots
            .iter()
            .map(|snapshot| snapshot.object_id)
            .collect::<HashSet<_>>();
        let expected = if kind == 3 {
            HashSet::new()
        } else {
            HashSet::from(selected)
        };
        assert_eq!(actual, expected);
        assert!(!actual.contains(&unchosen));
        assert!(
            snapshots
                .iter()
                .all(|snapshot| snapshot.zone == Zone::Battlefield && snapshot.controller == alice)
        );
        assert_eq!(snapshots.len(), expected.len());
        assert!(snapshots.iter().all(|snapshot| snapshot.card.is_some()));
    }

    #[test]
    fn preview_chosen_memory_preserves_both_original_and_redirected_destinations() {
        assert_candidate_preview_uses_exact_results(0);
    }

    #[test]
    fn preview_outcome_only_memory_preserves_both_destinations() {
        assert_candidate_preview_uses_exact_results(1);
    }

    #[test]
    fn preview_chosen_ids_preserve_exact_selection_without_memory() {
        assert_candidate_preview_uses_exact_results(2);
    }

    #[test]
    fn preview_declined_action_does_not_tag_candidates() {
        assert_candidate_preview_uses_exact_results(3);
    }

    #[test]
    fn preview_exile_outcome_tag_qualifies_destination_but_reference_tag_keeps_redirected_lki() {
        for outcome_only in [false, true] {
            let mut game = setup_game();
            let alice = PlayerId::from_index(0);
            let first = create_creature(&mut game, alice);
            let second = create_creature(&mut game, alice);
            let source = game.new_object_id();
            let mut ctx = ExecutionContext::new_default(source, alice);
            let effect = Effect::new(crate::effects::ExileEffect::all(
                crate::filter::ObjectFilter::creature(),
            ));
            let mut runtime = capture_tagged_runtime_state(&game, &effect, &ctx);
            runtime.outcome_only = outcome_only;
            let memories = [first, second]
                .iter()
                .map(|id| {
                    Clone::clone(&ObjectSnapshot::from_object(
                        game.object(*id).unwrap(),
                        &game,
                    ))
                })
                .collect();
            let exile = game.move_object_by_effect(first, Zone::Exile).unwrap();
            let grave = game.move_object_by_effect(second, Zone::Graveyard).unwrap();
            let outcome = EffectOutcome::count(1)
                .with_affected_object_memory(memories)
                .with_affected_objects(vec![exile, grave]);
            apply_tagged_runtime_state(&game, &mut ctx, TagKey::new("exiled"), &outcome, runtime);
            let snapshots = ctx.get_tagged_all("exiled").unwrap();
            assert_eq!(snapshots.len(), if outcome_only { 1 } else { 2 });
            assert_eq!(snapshots[0].object_id, first);
            assert!(
                snapshots
                    .iter()
                    .all(|snapshot| snapshot.zone == Zone::Battlefield && snapshot.card.is_some())
            );
            assert_eq!(
                snapshots
                    .iter()
                    .any(|snapshot| snapshot.object_id == second),
                !outcome_only
            );
        }
    }

    #[test]
    fn test_capture_target_object_snapshots() {
        let mut game = setup_game();
        let alice = PlayerId::from_index(0);
        let creature = create_creature(&mut game, alice);
        let source = game.new_object_id();
        let ctx = ExecutionContext::new_default(source, alice)
            .with_targets(vec![ResolvedTarget::Object(creature)]);

        let snapshots = capture_target_object_snapshots(&game, &ctx);
        assert_eq!(snapshots.len(), 1);
        assert_eq!(snapshots[0].object_id, creature);
    }

    #[test]
    fn failed_tagged_entry_preserves_input_but_has_no_returned_permanent() {
        let mut game = setup_game();
        let alice = PlayerId::from_index(0);
        let creature = create_creature(&mut game, alice);
        let snapshot = ObjectSnapshot::from_object(game.object(creature).unwrap(), &game);
        game.move_object_by_effect(creature, Zone::Exile).unwrap();
        let mut ctx = ExecutionContext::new_default(game.new_object_id(), alice);
        ctx.set_tagged_objects("input", vec![snapshot]);
        let effect = Effect::new(crate::effects::MoveToZoneEffect::new(
            crate::target::ChooseSpec::Tagged(TagKey::from("input")),
            Zone::Battlefield,
            false,
        ));
        let runtime = capture_tagged_runtime_state(&game, &effect, &ctx);
        apply_tagged_runtime_state(
            &game, &mut ctx, TagKey::new("returned"), &EffectOutcome::prevented(), runtime,
        );
        assert_eq!(ctx.get_tagged("input").unwrap().object_id, creature);
        assert!(ctx.get_tagged_all("returned").unwrap().is_empty());
    }

    #[test]
    fn test_capture_tagged_target_snapshot_preserves_lki_object_id() {
        let mut game = setup_game();
        let alice = PlayerId::from_index(0);
        let creature = create_creature(&mut game, alice);
        let source = game.new_object_id();
        let snapshot = ObjectSnapshot::from_object(game.object(creature).expect("creature"), &game);
        game.move_object_by_effect(creature, Zone::Graveyard)
            .expect("creature should move");
        let mut ctx = ExecutionContext::new_default(source, alice);
        ctx.set_tagged_objects("subject", vec![snapshot.clone()]);

        let effect = Effect::tap(crate::target::ChooseSpec::Tagged(TagKey::from("subject")));
        let snapshots = capture_all_effect_target_snapshots(&game, &effect, &ctx);

        assert_eq!(snapshots.len(), 1);
        assert_eq!(snapshots[0].object_id, creature);
        assert_eq!(snapshots[0].stable_id, snapshot.stable_id);
    }

    #[test]
    fn test_capture_non_target_mass_continuous_filter_precedes_ambient_target() {
        let mut game = setup_game();
        let alice = PlayerId::from_index(0);
        let first = create_creature(&mut game, alice);
        let second = create_creature(&mut game, alice);
        let opposing = create_creature(&mut game, PlayerId::from_index(1));
        let source = game.new_object_id();
        let ctx = ExecutionContext::new_default(source, alice)
            .with_targets(vec![ResolvedTarget::Object(opposing)]);

        let mut controlled_creature = crate::target::ObjectFilter::creature();
        controlled_creature.controller = Some(crate::target::PlayerFilter::You);
        let effect = Effect::new(crate::effects::ApplyContinuousEffect::new_runtime(
            crate::continuous::EffectTarget::Filter(controlled_creature),
            crate::effects::continuous::RuntimeModification::ModifyPowerToughness {
                power: crate::effect::Value::Fixed(1),
                toughness: crate::effect::Value::Fixed(1),
            },
            crate::effect::Until::EndOfTurn,
        ));
        let snapshots = capture_all_effect_target_snapshots(&game, &effect, &ctx);
        let ids = snapshots
            .iter()
            .map(|snapshot| snapshot.object_id)
            .collect::<HashSet<_>>();

        assert_eq!(ids, HashSet::from([first, second]));
    }

    #[test]
    fn test_capture_explicit_target_precedes_non_target_affected_set_metadata() {
        let mut game = setup_game();
        let alice = PlayerId::from_index(0);
        let explicit_target = create_creature(&mut game, PlayerId::from_index(1));
        let _other_creature = create_creature(&mut game, alice);
        let source = game.new_object_id();
        let ctx = ExecutionContext::new_default(source, alice)
            .with_targets(vec![ResolvedTarget::Object(explicit_target)]);

        let effect = Effect::new(crate::effects::ApplyContinuousEffect::with_spec_runtime(
            crate::target::ChooseSpec::target(crate::target::ChooseSpec::Object(
                crate::target::ObjectFilter::creature(),
            )),
            crate::effects::continuous::RuntimeModification::ModifyPowerToughness {
                power: crate::effect::Value::Fixed(1),
                toughness: crate::effect::Value::Fixed(1),
            },
            crate::effect::Until::EndOfTurn,
        ));
        let snapshots = capture_all_effect_target_snapshots(&game, &effect, &ctx);

        assert_eq!(
            snapshots
                .iter()
                .map(|snapshot| snapshot.object_id)
                .collect::<Vec<_>>(),
            vec![explicit_target]
        );
    }

    #[test]
    fn aggregate_tag_keeps_each_childs_last_known_affected_objects() {
        let mut game = setup_game();
        let alice = PlayerId::from_index(0);
        let bob = PlayerId::from_index(1);
        let a = create_creature(&mut game, alice);
        let b = create_creature(&mut game, bob);
        let memories = [a, b].map(|id| {
            Clone::clone(
                &ObjectSnapshot::from_object_with_calculated_characteristics(
                    game.object(id).unwrap(),
                    &game,
                ),
            )
        });
        game.move_object_by_effect(a, Zone::Graveyard).unwrap();
        game.move_object_by_effect(b, Zone::Graveyard).unwrap();
        let outcome = EffectOutcome::count(2)
            .with_affected_object_memory(vec![memories[0].clone()])
            .with_affected_object_memory(vec![memories[1].clone()]);
        let source = game.new_object_id();
        let mut ctx = ExecutionContext::new_default(source, alice);
        apply_tagged_runtime_state(
            &game,
            &mut ctx,
            TagKey::new("group"),
            &outcome,
            TaggedRuntimeState::default(),
        );
        let snapshots = ctx.get_tagged_all("group").unwrap();
        assert_eq!(
            snapshots
                .iter()
                .map(|s| (s.object_id, s.controller, s.zone))
                .collect::<Vec<_>>(),
            vec![(a, alice, Zone::Battlefield), (b, bob, Zone::Battlefield)]
        );
    }

    #[test]
    fn test_apply_tagged_runtime_state_uses_outcome_objects() {
        let mut game = setup_game();
        let alice = PlayerId::from_index(0);
        let creature = create_creature(&mut game, alice);
        let source = game.new_object_id();
        let mut ctx = ExecutionContext::new_default(source, alice);

        let outcome = EffectOutcome::with_objects(vec![creature]);
        apply_tagged_runtime_state(
            &game,
            &mut ctx,
            TagKey::new("tagged"),
            &outcome,
            TaggedRuntimeState::default(),
        );

        let tagged = ctx.get_tagged("tagged").expect("tagged object");
        assert_eq!(tagged.object_id, creature);
    }

    #[test]
    fn test_explicit_result_object_overrides_zone_change_lki_fallback() {
        let mut game = setup_game();
        let alice = PlayerId::from_index(0);
        let creature = create_creature(&mut game, alice);
        let source = game.new_object_id();
        let pre_move_snapshot =
            ObjectSnapshot::from_object(game.object(creature).expect("creature"), &game);
        let mut ctx = ExecutionContext::new_default(source, alice)
            .with_targets(vec![ResolvedTarget::Object(creature)]);

        let runtime = capture_tagged_runtime_state(
            &game,
            &Effect::new(crate::effects::MoveToZoneEffect::new(
                crate::target::ChooseSpec::SpecificObject(creature),
                Zone::Graveyard,
                false,
            )),
            &ctx,
        );
        let graveyard_id = game
            .move_object_by_effect(creature, Zone::Graveyard)
            .expect("creature should move");
        let outcome = EffectOutcome::count(1)
            .with_result_objects(vec![graveyard_id])
            .with_affected_objects(vec![graveyard_id])
            .with_affected_object_memory(vec![Clone::clone(&pre_move_snapshot)]);

        apply_tagged_runtime_state(&game, &mut ctx, TagKey::new("moved"), &outcome, runtime);

        let tagged = ctx.get_tagged("moved").expect("moved result object");
        assert_eq!(tagged.object_id, graveyard_id);
        assert_eq!(tagged.zone, Zone::Graveyard);
    }

    #[test]
    fn test_apply_tagged_runtime_state_falls_back_to_pre_snapshot() {
        let mut game = setup_game();
        let alice = PlayerId::from_index(0);
        let creature = create_creature(&mut game, alice);
        let source = game.new_object_id();
        let mut ctx = ExecutionContext::new_default(source, alice)
            .with_targets(vec![ResolvedTarget::Object(creature)]);

        let runtime = capture_tagged_runtime_state(&game, &Effect::gain_life(1), &ctx);
        let outcome = EffectOutcome::resolved();
        apply_tagged_runtime_state(&game, &mut ctx, TagKey::new("tagged"), &outcome, runtime);

        let tagged = ctx.get_tagged("tagged").expect("tagged object");
        assert_eq!(tagged.object_id, creature);
    }

    #[test]
    fn test_composed_tag_uses_affected_memory_when_no_target_prelude_exists() {
        let mut game = setup_game();
        let alice = PlayerId::from_index(0);
        let bob = PlayerId::from_index(1);
        let first = create_creature(&mut game, alice);
        let second = create_creature(&mut game, bob);
        game.set_current_controller(first, bob)
            .expect("finite controller fixture must refresh successfully");
        game.set_current_controller(second, alice)
            .expect("finite controller fixture must refresh successfully");
        let source = game.new_object_id();
        let first_snapshot = ObjectSnapshot::from_object(game.object(first).unwrap(), &game);
        let second_snapshot = ObjectSnapshot::from_object(game.object(second).unwrap(), &game);
        let first_memory = Clone::clone(&first_snapshot);
        let second_memory = Clone::clone(&second_snapshot);
        game.set_current_controller(first, alice)
            .expect("finite controller fixture must refresh successfully");
        game.set_current_controller(second, bob)
            .expect("finite controller fixture must refresh successfully");
        let outcome = EffectOutcome::aggregate_summing_counts([
            EffectOutcome::count(1).with_affected_object_memory(vec![first_memory]),
            EffectOutcome::count(1).with_affected_object_memory(vec![second_memory]),
        ]);
        let mut ctx = ExecutionContext::new_default(source, alice);

        apply_tagged_runtime_state(
            &game,
            &mut ctx,
            TagKey::new("sacrificed"),
            &outcome,
            TaggedRuntimeState::default(),
        );

        let tagged = ctx
            .get_tagged_all("sacrificed")
            .expect("complete sacrifice LKI result set");
        assert_eq!(tagged.len(), 2);
        let tagged_first = tagged
            .iter()
            .find(|snapshot| snapshot.object_id == first)
            .expect("first sacrificed permanent");
        let tagged_second = tagged
            .iter()
            .find(|snapshot| snapshot.object_id == second)
            .expect("second sacrificed permanent");
        assert_eq!(tagged_first.controller, bob);
        assert_eq!(tagged_second.controller, alice);
        assert_eq!(tagged_first.zone, Zone::Battlefield);
        assert_eq!(tagged_second.zone, Zone::Battlefield);
    }

    #[test]
    fn test_apply_tagged_runtime_state_ignores_objects_outside_expected_zone() {
        let mut game = setup_game();
        let alice = PlayerId::from_index(0);
        let creature = create_creature(&mut game, alice);
        let source = game.new_object_id();
        let mut ctx = ExecutionContext::new_default(source, alice)
            .with_targets(vec![ResolvedTarget::Object(creature)]);

        let runtime = capture_tagged_runtime_state(
            &game,
            &Effect::new(crate::effects::ExileEffect::specific(creature)),
            &ctx,
        );
        let exile_id = game
            .move_object(
                creature,
                Zone::Hand,
                crate::events::cause::EventCause::effect(),
            )
            .expect("creature should move");
        let outcome = EffectOutcome::replaced().with_affected_objects(vec![exile_id]);

        apply_tagged_runtime_state(&game, &mut ctx, TagKey::new("tagged"), &outcome, runtime);

        let tagged = ctx.get_tagged("tagged").expect("tagged object");
        assert_eq!(tagged.zone, Zone::Battlefield);
        assert_eq!(tagged.stable_id, game.object(exile_id).unwrap().stable_id);
    }

    #[test]
    fn test_zone_change_tag_preserves_last_known_controller() {
        let mut game = setup_game();
        let alice = PlayerId::from_index(0);
        let bob = PlayerId::from_index(1);
        let creature = create_creature(&mut game, alice);
        game.set_current_controller(creature, bob)
            .expect("finite controller fixture must refresh successfully");
        let equipment = crate::card::CardBuilder::new(crate::ids::CardId::new(), "LKI Equipment")
            .card_types(vec![crate::types::CardType::Artifact])
            .subtypes(vec![crate::types::Subtype::Equipment])
            .build();
        let attachment = game.create_object_from_card(&equipment, alice, Zone::Battlefield);
        assert!(
            crate::effects::permanents::attach_battlefield_object_to_target(
                &mut game,
                attachment,
                crate::object::AttachmentTarget::Object(creature),
            )
        );
        let source = game.new_object_id();
        let mut ctx = ExecutionContext::new_default(source, alice)
            .with_targets(vec![ResolvedTarget::Object(creature)]);

        let runtime = capture_tagged_runtime_state(
            &game,
            &Effect::new(crate::effects::ReturnToHandEffect::with_spec(
                crate::target::ChooseSpec::SpecificObject(creature),
            )),
            &ctx,
        );
        let hand_id = game
            .move_object_by_effect(creature, Zone::Hand)
            .expect("creature should return to its owner's hand");
        let outcome = EffectOutcome::resolved().with_affected_objects(vec![hand_id]);

        apply_tagged_runtime_state(&game, &mut ctx, TagKey::new("returned"), &outcome, runtime);

        let tagged = ctx.get_tagged("returned").expect("returned object LKI");
        assert_eq!(tagged.object_id, creature);
        assert_eq!(tagged.controller, bob);
        assert_eq!(tagged.zone, Zone::Battlefield);
        assert_eq!(tagged.stable_id, game.object(hand_id).unwrap().stable_id);
        assert_eq!(
            tagged.attachments,
            vec![attachment],
            "zone-change tags must retain the complete pre-move attachment set"
        );
    }
}
