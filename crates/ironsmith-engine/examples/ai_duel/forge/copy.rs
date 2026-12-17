// SPDX-License-Identifier: GPL-3.0-or-later
//! CopyPermanentAi, the targeted CloneAi logics and RepeatAi's
//! CopyBestCreature. Each strategy is recognized from the compiled copy
//! instructions: the token copy's target and exceptions, a token copy for
//! each permanent we control, and a permanent becoming a copy.
use super::*;
use ironsmith::{
    ChooseSpec, Effect, PlayerFilter, Supertype,
    effects::{
        CreateTokenCopyEffect, ForEachObject, TaggedEffect,
        continuous::{ApplyContinuousEffect, RuntimeModification},
    },
    resolution::ResolutionProgram,
};

fn visit(e: &Effect, depth: u8, f: &mut impl FnMut(&Effect)) {
    if depth >= 32 {
        return;
    }
    let e = cards::instruction(e);
    f(e);
    e.visit_child_effects(&mut |child| visit(child, depth + 1, f));
}

fn effects(program: &ResolutionProgram) -> impl Iterator<Item = &Effect> {
    program.segments.iter().flat_map(|s| &s.default_effects)
}

fn first_copy(program: &ResolutionProgram) -> Option<CreateTokenCopyEffect> {
    let mut found = None;
    for e in effects(program) {
        visit(e, 0, &mut |e| {
            if found.is_none() {
                found = e.downcast_ref::<CreateTokenCopyEffect>().cloned();
            }
        });
    }
    found
}

// The tag of a leading "choose target ..." whose object a later
// instruction copies (Delina, Wild Mage).
fn leading_target_tag(program: &ResolutionProgram) -> Option<String> {
    let mut e = cards::instruction(effects(program).next()?);
    for _ in 0..32 {
        if let Some(seq) = e.downcast_ref::<ironsmith::effects::SequenceEffect>() {
            e = seq.effects.first()?;
            continue;
        }
        if let Some(t) = e.downcast_ref::<TaggedEffect>() {
            return (cards::instruction(&t.effect).0.effect_kind()
                == ironsmith_core::effect_capabilities::EffectKind::TargetOnlyEffect)
                .then(|| t.tag.as_str().to_string());
        }
        return None;
    }
    None
}

/// The token copy instructions CopyPermanentAi targets for.
#[derive(Clone, Copy)]
struct Targeted {
    // NonLegendary$: a legendary permanent we control stays eligible.
    nonlegendary: bool,
    // AILogic$ Different: skip permanents named like the source.
    different: bool,
    // The AtEOT$ parameter limits activation to the first main phase.
    at_eot: bool,
}

fn targeted(program: &ResolutionProgram) -> Option<Targeted> {
    let copy = first_copy(program)?;
    let other = match copy.target.base() {
        ChooseSpec::Object(f) if copy.target.is_target() => f.other,
        ChooseSpec::Tagged(tag) if leading_target_tag(program).as_deref() == Some(tag.as_str()) => {
            false
        }
        _ => return None,
    };
    Some(Targeted {
        nonlegendary: copy.removed_supertypes.contains(&Supertype::Legendary),
        different: other,
        at_eot: copy.sacrifice_at_next_end_step || copy.exile_at_next_end_step,
    })
}

// The program's leading primary instruction: the first default effect,
// stepping into the head of nested sequences.
fn leading(program: &ResolutionProgram) -> Option<&Effect> {
    let mut e = cards::instruction(effects(program).next()?);
    for _ in 0..32 {
        let Some(seq) = e.downcast_ref::<ironsmith::effects::SequenceEffect>() else {
            return Some(e);
        };
        e = cards::instruction(seq.effects.first()?);
    }
    None
}

/// AILogic$ DuplicatePerms: a copy of each permanent we control that
/// matches a filter, which needs at least two such permanents.
struct Duplicates {
    filter: ironsmith::ObjectFilter,
    // The AtEOT$ parameter limits activation to the first main phase.
    at_eot: bool,
}

// Only a leading for-each copy is the CopyPermanent API itself. When a
// choice or another effect comes first (Kindred Charge's "choose a
// creature type"), that effect's handler decides and the copy is a
// sub-ability, so this returns None.
fn duplicates(program: &ResolutionProgram) -> Option<Duplicates> {
    let each = leading(program)?.downcast_ref::<ForEachObject>()?;
    if each.filter.controller != Some(PlayerFilter::You) {
        return None;
    }
    let copy = each.effects.iter().find_map(|child| {
        cards::instruction(child)
            .downcast_ref::<CreateTokenCopyEffect>()
            .filter(|c| matches!(c.target.base(), ChooseSpec::Iterated))
    })?;
    Some(Duplicates {
        filter: each.filter.clone(),
        at_eot: copy.sacrifice_at_next_end_step || copy.exile_at_next_end_step,
    })
}

fn copy_of(e: &Effect) -> Option<(&ApplyContinuousEffect, &ChooseSpec)> {
    let apply = e.downcast_ref::<ApplyContinuousEffect>()?;
    apply.runtime_modifications.iter().find_map(|m| match m {
        RuntimeModification::CopyOf { source, .. }
        | RuntimeModification::CopyOfWithAbilities { source, .. } => Some((apply, source)),
        _ => None,
    })
}

fn becomes_copy(program: &ResolutionProgram) -> bool {
    let mut found = false;
    for e in effects(program) {
        visit(e, 0, &mut |e| found |= copy_of(e).is_some());
    }
    found
}

// CloneBestCreature and CloneAttacker: the source becomes a copy of a
// target creature.
fn source_copies_target(program: &ResolutionProgram) -> bool {
    let mut found = false;
    for e in effects(program) {
        visit(e, 0, &mut |e| {
            if let Some((apply, from)) = copy_of(e) {
                found |= matches!(apply.target, ironsmith::continuous::EffectTarget::Source)
                    && from.is_target();
            }
        });
    }
    found
}

fn objects(legal: &[Target]) -> Vec<ObjectId> {
    legal
        .iter()
        .filter_map(|t| match t {
            Target::Object(id) => Some(*id),
            _ => None,
        })
        .collect()
}

// Java lists valid targets in battlefield order.
fn in_order(g: &GameState, ids: &[ObjectId]) -> Vec<ObjectId> {
    let mut out: Vec<_> = g
        .battlefield
        .iter()
        .copied()
        .filter(|id| ids.contains(id))
        .collect();
    let rest: Vec<_> = ids.iter().copied().filter(|id| !out.contains(id)).collect();
    out.extend(rest);
    out
}

fn is_creature(g: &GameState, id: ObjectId) -> bool {
    g.calculated_card_types(id).contains(&CardType::Creature)
}

// ComputerUtilCard.getBestCreatureAI keeps the first of equal value and
// returns a single candidate regardless of its type.
fn best_creature(g: &GameState, ids: &[ObjectId]) -> Option<ObjectId> {
    if let [only] = ids {
        return Some(*only);
    }
    let mut best = None;
    let mut top = i32::MIN;
    for &id in ids.iter().filter(|&&id| is_creature(g, id)) {
        let v = body(g, id).value;
        if v > top {
            top = v;
            best = Some(id);
        }
    }
    best
}

// ComputerUtilCard.getMostExpensivePermanentAI keeps the last tie and
// counts the auras attached by the permanent's controller.
fn most_expensive(g: &GameState, ids: &[ObjectId]) -> Option<ObjectId> {
    let mut best = None;
    let mut top = -1;
    for &id in ids {
        let Some(o) = g.object(id) else { continue };
        let auras: i32 = g
            .battlefield
            .iter()
            .filter_map(|&a| {
                let aura = g.object(a)?;
                (aura.aura_attach_filter.is_some()
                    && aura.attached_to == Some(ironsmith::object::AttachmentTarget::Object(id))
                    && g.current_controller(a) == g.current_controller(id))
                .then(|| mana_value(aura) + 1)
            })
            .sum();
        let cmc = mana_value(o) + auras;
        if cmc >= top {
            top = cmc;
            best = Some(id);
        }
    }
    best
}

// CopyPermanentAi.doTriggerNoCost for a single target.
fn choose(
    g: &GameState,
    p: PlayerId,
    host: ObjectId,
    rule: Targeted,
    legal: &[Target],
) -> Option<ObjectId> {
    let name = g.object(host).map(|o| o.name.clone());
    let list: Vec<_> = in_order(g, &objects(legal))
        .into_iter()
        .filter(|&id| !rule.different || g.object(id).map(|o| &o.name) != name.as_ref())
        .filter(|&id| {
            rule.nonlegendary
                || g.current_controller(id) != Some(p)
                || !g.current_has_supertype(id, Supertype::Legendary)
        })
        .collect();
    if list.iter().any(|&id| is_creature(g, id)) {
        best_creature(g, &list)
    } else {
        most_expensive(g, &list)
    }
}

/// CopyPermanentAi.checkApiLogic and CloneAi.checkApiLogic for a spell or
/// activation offered at priority.
pub(super) fn score(
    g: &GameState,
    p: PlayerId,
    id: ObjectId,
    program: &ResolutionProgram,
    plan: &mut Plan,
) -> Option<i32> {
    let reqs = || {
        ironsmith::game_loop::extract_target_requirements_from_program_with_modes(
            g,
            program,
            p,
            Some(id),
            None,
        )
    };
    if let Some(Duplicates { filter, at_eot }) = duplicates(program) {
        let mut decisions = ironsmith::decision::SelectFirstDecisionMaker;
        let context = ironsmith::effects::EffectContext::new(id, p, &mut decisions);
        let count = ironsmith::effects::helpers::resolve_objects_from_spec(
            g,
            &ChooseSpec::All(filter),
            &context,
        )
        .map_or(0, |hits| {
            hits.iter().filter(|x| g.battlefield.contains(x)).count()
        });
        if count < 2 {
            return Some(0);
        }
        // Java's AtEOT gate runs after the DuplicatePerms count.
        return Some(if at_eot && g.turn.phase != Phase::FirstMain {
            0
        } else {
            500
        });
    }
    if let Some(rule) = targeted(program) {
        if rule.at_eot && g.turn.phase != Phase::FirstMain {
            return Some(0);
        }
        let [req] = reqs().try_into().ok()?;
        let target = choose(g, p, id, rule, &req.legal_targets);
        return Some(match target {
            Some(t) => {
                plan.announcement.targets = Some(vec![Target::Object(t)]);
                500
            }
            None => 0,
        });
    }
    // CloneAi.checkPhaseRestrictions admits only an opponent's declare
    // attackers step, and cloneTgtAI targets only for AILogic values set
    // on triggered abilities.
    (becomes_copy(program) && !reqs().is_empty()).then_some(0)
}

fn programs(o: &Object) -> impl Iterator<Item = &ResolutionProgram> {
    o.abilities
        .iter()
        .filter_map(|a| match &a.kind {
            AbilityKind::Activated(a) => Some(&a.effects),
            AbilityKind::Triggered(t) => Some(&t.effects),
            _ => None,
        })
        .chain(o.spell_effect.as_deref())
}

fn program<'a>(g: &'a GameState, source: ObjectId) -> Option<&'a ResolutionProgram> {
    if let Some(entry) = g
        .stack
        .iter()
        .rev()
        .find(|s| s.ability_id == Some(source) || s.object_id == source)
        && let Some(program) = entry.ability_effects.as_ref()
    {
        return Some(program);
    }
    programs(g.object(source)?)
        .find(|program| targeted(program).is_some() || source_copies_target(program))
}

/// Targets for a triggered copy: CopyPermanentAi.doTriggerNoCost, RepeatAi
/// CopyBestCreature and CloneAi.cloneTgtAI with CloneBestCreature.
pub(super) fn targets(g: &GameState, c: &TargetsContext) -> Option<Vec<Target>> {
    let [req] = c.requirements.as_slice() else {
        return None;
    };
    let program = program(g, c.source)?;
    let id = if let Some(rule) = targeted(program) {
        choose(g, c.player, c.source, rule, &req.legal_targets)?
    } else if source_copies_target(program) {
        best_creature(g, &in_order(g, &objects(&req.legal_targets)))?
    } else {
        return None;
    };
    Some(vec![Target::Object(id)])
}

/// CloneAi.confirmAction with CloneBestCreature: become the copy only when
/// it evaluates higher than the source.
pub(super) fn confirm(g: &GameState, p: PlayerId, source: ObjectId) -> Option<bool> {
    let o = g.object(source)?;
    let program = programs(o).find(|program| {
        source_copies_target(program)
            && effects(program).any(|e| {
                cards::instruction(e)
                    .downcast_ref::<ironsmith::effects::MayEffect>()
                    .is_some()
            })
    })?;
    let chosen = g
        .stack
        .iter()
        .rev()
        .find(|s| s.object_id == source && s.ability_id.is_some())
        .and_then(|s| s.targets.first().copied())
        .and_then(|t| match t {
            Target::Object(id) => Some(id),
            _ => None,
        });
    let target = match chosen {
        Some(id) => id,
        None => {
            let reqs = ironsmith::game_loop::extract_target_requirements_from_program_with_modes(
                g,
                program,
                p,
                Some(source),
                None,
            );
            let [req] = reqs.as_slice() else {
                return Some(false);
            };
            match best_creature(g, &in_order(g, &objects(&req.legal_targets))) {
                Some(id) => id,
                None => return Some(false),
            }
        }
    };
    Some(body(g, target).value > body(g, source).value)
}
