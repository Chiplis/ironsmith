// SPDX-License-Identifier: GPL-3.0-or-later
//! BlightAi: the opponent targeted by "target opponent blights N" and the
//! creature a blighting player puts the -1/-1 counters on. The blight
//! instruction is a PutCountersEffect completed by the blight keyword
//! action; its fixed amount stands in for Num$.
use super::*;
use ironsmith::{
    ConditionExpr, Effect, effects::PutCountersEffect, object::CounterType,
    resolution::ResolutionProgram,
};

fn walk(e: &Effect, depth: u8, f: &mut dyn FnMut(&Effect)) {
    if depth > 24 {
        return;
    }
    let e = cards::instruction(e);
    f(e);
    e.visit_child_effects(&mut |child| walk(child, depth + 1, f));
}

/// The amount of the first blight instruction of a program. Num$ defaults
/// to 1, which also covers an amount that isn't fixed.
pub(super) fn amount(program: &ResolutionProgram) -> Option<i32> {
    let mut found = None;
    for segment in &program.segments {
        for e in &segment.default_effects {
            walk(e, 0, &mut |e| {
                if found.is_none()
                    && let Some(put) = e.downcast_ref::<PutCountersEffect>()
                    && put.completion_action == Some(ironsmith_core::KeywordActionKind::Blight)
                {
                    found = Some(
                        put.amount
                            .constant_integer()
                            .map_or(1, |n| n.clamp(0, 10_000) as i32),
                    );
                }
            });
        }
    }
    found
}

// The blight amount of the ability of `source` that is resolving or
// about to: its stack entry first, then the programs of the object.
fn source_amount(g: &GameState, source: ObjectId) -> Option<i32> {
    let object = g.object(source);
    if let Some(entry) = g
        .stack
        .iter()
        .rev()
        .find(|s| s.ability_id == Some(source) || s.object_id == source)
        && let Some(program) = entry
            .ability_effects
            .as_ref()
            .or_else(|| object?.spell_effect.as_deref())
        && let Some(n) = amount(program)
    {
        return Some(n);
    }
    let o = object?;
    o.spell_effect.as_deref().and_then(amount).or_else(|| {
        o.abilities.iter().find_map(|a| match &a.kind {
            AbilityKind::Activated(act) => amount(&act.effects),
            AbilityKind::Triggered(t) => amount(&t.effects),
            _ => None,
        })
    })
}

// Undying and persist compile to a dies trigger with an intervening
// counter condition.
fn dies_without(o: &Object, k: CounterType) -> bool {
    o.abilities.iter().any(|a| {
        let AbilityKind::Triggered(t) = &a.kind else {
            return false;
        };
        matches!(t.intervening_if.as_ref(), Some(ConditionExpr::Not(inner))
            if matches!(inner.as_ref(), ConditionExpr::TriggeringObjectHadCounters { counter_type, min_count: 1 }
                if *counter_type == k))
    })
}

// CreatureEvaluator with its revive term: hasActiveUndyingOrPersist adds
// 30 for a nontoken with undying and no +1/+1 counter or with persist and
// no -1/-1 counter.
fn rating(g: &GameState, id: ObjectId) -> i32 {
    let revive = g.object(id).is_some_and(|o| {
        o.kind != ironsmith::object::ObjectKind::Token
            && ((dies_without(o, CounterType::PlusOnePlusOne)
                && g.counter_count(id, CounterType::PlusOnePlusOne) == 0)
                || (dies_without(o, CounterType::MinusOneMinusOne)
                    && g.counter_count(id, CounterType::MinusOneMinusOne) == 0))
    });
    body(g, id).value + if revive { 30 } else { 0 }
}

/// ComputerUtilCard.getWorstCreatureAI: a single option as is, otherwise
/// the first creature with the lowest evaluation.
fn worst(g: &GameState, ids: &[ObjectId]) -> Option<ObjectId> {
    if let [only] = ids {
        return Some(*only);
    }
    ids.iter()
        .copied()
        .filter(|&id| g.calculated_card_types(id).contains(&CardType::Creature))
        .min_by_key(|&id| rating(g, id))
}

fn receivable(g: &GameState, id: ObjectId) -> bool {
    !g.is_phased_out(id) && g.can_have_counter_type_placed(id, CounterType::MinusOneMinusOne)
}

// The creatures of `who` that can receive -1/-1 counters.
fn blightable(g: &GameState, who: PlayerId) -> Vec<ObjectId> {
    g.battlefield
        .iter()
        .copied()
        .filter(|&id| {
            g.current_controller(id) == Some(who)
                && g.calculated_card_types(id).contains(&CardType::Creature)
                && receivable(g, id)
        })
        .collect()
}

/// BlightAi.canPlayWithTargeting: among the targetable opponents with a
/// creature that can receive -1/-1 counters, the first whose worst such
/// creature dies from them, else the first. A mandatory ability falls back
/// to the first targetable opponent.
fn choose(
    g: &GameState,
    p: PlayerId,
    legal: &[PlayerId],
    amount: i32,
    mandatory: bool,
) -> Option<PlayerId> {
    let opponents: Vec<_> = multiplayer::opponents(g, p)
        .map(|o| o.id)
        .filter(|id| legal.contains(id))
        .collect();
    let candidates: Vec<_> = opponents
        .iter()
        .copied()
        .filter(|&o| !blightable(g, o).is_empty())
        .collect();
    let kills = |o: PlayerId| {
        worst(g, &blightable(g, o))
            .is_some_and(|id| g.calculated_toughness(id).unwrap_or_default() <= amount)
    };
    candidates
        .iter()
        .copied()
        .find(|&o| kills(o))
        .or_else(|| candidates.first().copied())
        .or_else(|| mandatory.then(|| opponents.first().copied()).flatten())
}

// The players of a requirement made only of player targets.
fn players(legal: &[Target]) -> Option<Vec<PlayerId>> {
    let list: Vec<_> = legal
        .iter()
        .filter_map(|t| match t {
            Target::Player(x) => Some(*x),
            _ => None,
        })
        .collect();
    (!list.is_empty() && list.len() == legal.len()).then_some(list)
}

/// BlightAi.checkApiLogic for a spell or activated ability. An untargeted
/// blight is WillPlay; a targeted one records the chosen opponent or
/// fails to target.
pub(super) fn score(
    g: &GameState,
    p: PlayerId,
    id: ObjectId,
    program: &ResolutionProgram,
    plan: &mut Plan,
) -> Option<i32> {
    if !plan.blight {
        return None;
    }
    let reqs = ironsmith::game_loop::extract_target_requirements_from_program_with_modes(
        g,
        program,
        p,
        Some(id),
        None,
    );
    let Some(legal) = reqs.iter().find_map(|r| players(&r.legal_targets)) else {
        return (plan.primary == Role::Shrink && plan.targets.is_empty()).then_some(450);
    };
    let n = amount(program).unwrap_or(1);
    Some(match choose(g, p, &legal, n, false) {
        Some(target) => {
            plan.announcement.targets = Some(vec![Target::Player(target)]);
            450
        }
        None => 0,
    })
}

/// BlightAi.doTriggerNoCost: the player target of a triggered blight.
pub(super) fn trigger_targets(
    g: &GameState,
    c: &TargetsContext,
    memory: &Memory,
) -> Option<Vec<Target>> {
    let [req] = c.requirements.as_slice() else {
        return None;
    };
    let source = g.object(c.source)?;
    if matches!(source.zone, Zone::Hand)
        || memory
            .intent
            .as_ref()
            .is_some_and(|(stable, _)| *stable == source.stable_id.object_id())
    {
        return None;
    }
    let legal = players(&req.legal_targets)?;
    let n = source_amount(g, c.source)?;
    let mandatory = req.min_targets > 0;
    match choose(g, c.player, &legal, n, mandatory) {
        Some(target) => Some(vec![Target::Player(target)]),
        None if !mandatory => Some(vec![]),
        None => None,
    }
}

/// BlightAi.chooseSingleCard: the blighting player's creature. A creature
/// with undying that survives the counters and has no more +1/+1 counters
/// than the amount comes first; otherwise the worst creature.
pub(super) fn objects(g: &GameState, c: &SelectObjectsContext) -> Option<Vec<ObjectId>> {
    if c.cost_payment.is_some() || c.max != Some(1) || c.min > 1 {
        return None;
    }
    let n = source_amount(g, c.source?)?;
    let legal: Vec<_> = c
        .candidates
        .iter()
        .filter(|v| v.legal)
        .map(|v| v.id)
        .collect();
    if legal.is_empty()
        || !legal.iter().all(|&id| {
            g.current_controller(id) == Some(c.player)
                && g.calculated_card_types(id).contains(&CardType::Creature)
        })
    {
        return None;
    }
    // BlightEffect offers only creatures that can receive -1/-1 counters.
    let options: Vec<_> = legal.into_iter().filter(|&id| receivable(g, id)).collect();
    let undying: Vec<_> = options
        .iter()
        .copied()
        .filter(|&id| {
            g.object(id)
                .is_some_and(|o| dies_without(o, CounterType::PlusOnePlusOne))
                && g.counter_count(id, CounterType::PlusOnePlusOne) as i64 <= n as i64
                && g.calculated_toughness(id).unwrap_or_default() > n
        })
        .collect();
    let pick = if undying.is_empty() {
        worst(g, &options)
    } else {
        worst(g, &undying)
    }?;
    Some(vec![pick])
}
