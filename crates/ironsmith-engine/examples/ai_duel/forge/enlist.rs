// SPDX-License-Identifier: GPL-3.0-or-later
//! PlayerControllerAi.enlistAttackers and AiCostDecision.visit(CostEnlist).
use super::*;
use std::cmp::Reverse;

// Forge chooses the best attackers first, but pays the costs in declaration
// order. Keep the ranking separate from the order of the engine's prompts.
pub(super) fn prepare(
    g: &GameState,
    attackers: impl Iterator<Item = ObjectId>,
    memory: &mut Memory,
) {
    memory.enlisting.clear();
    memory
        .enlisting
        .extend(attackers.filter(|&id| g.object_has_static_ability_id(id, Key::EnlistAttack)));
    memory
        .enlisting
        .sort_by_cached_key(|&id| Reverse(body(g, id).value));
}

pub(super) fn pay(
    g: &GameState,
    c: &SelectObjectsContext,
    memory: &mut Memory,
) -> Option<Vec<ObjectId>> {
    if c.min != 0
        || c.max != Some(1)
        || !matches!(
            c.description.as_str(),
            "Choose up to one creature to tap for enlist"
                | "Choose up to one creature to tap for the attacking creature"
        )
    {
        return None;
    }
    let source = c.source?;
    let helpers = || c.candidates.iter().filter(|x| x.legal).map(|x| x.id);
    let available = helpers()
        .filter(|&id| g.calculated_power(id).unwrap_or(0) > 0)
        .count();
    let rank = memory.enlisting.iter().position(|&id| id == source);
    if let Some(i) = rank {
        memory.enlisting.remove(i);
    }
    if rank.unwrap_or_default() >= available {
        return Some(vec![]);
    }
    let helper = helpers().min_by_key(|&id| Reverse(evaluate::combat_power(g, id)));
    Some(helper.into_iter().collect())
}
