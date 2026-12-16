// SPDX-License-Identifier: GPL-3.0-or-later
//! DebuffAi. Losing a keyword requires different target selection
//! from shrinking the creature or giving it a combat ability.
use super::*;
use ironsmith::{Effect, Modification, effects::continuous::ApplyContinuousEffect};
use std::cmp::Reverse;

pub(super) fn lost(e: &Effect) -> Option<Key> {
    let effect = e.downcast_ref::<ApplyContinuousEffect>()?;
    match effect.modification.as_ref()? {
        Modification::RemoveAbility(ability) => Some(ability.id()),
        Modification::RemoveAbilityGeneric { ability, .. } => match &ability.kind {
            AbilityKind::Static(s) => Some(s.id()),
            _ => None,
        },
        _ => None,
    }
}

pub(super) fn preferred(
    g: &GameState,
    p: PlayerId,
    legal: &[Target],
    key: Key,
    memory: &mut Memory,
) -> Vec<Target> {
    let Some(opp) = multiplayer::preferred(g, p, false, memory) else {
        return vec![];
    };
    let mut targets: Vec<_> = legal
        .iter()
        .filter_map(|&t| match t {
            Target::Object(id)
                if g.current_controller(id) == Some(opp)
                    && g.current_has_card_type(id, CardType::Creature)
                    && g.object_has_static_ability_id(id, key) =>
            {
                Some((t, body(g, id).value))
            }
            _ => None,
        })
        .collect();
    targets.sort_by_key(|&(_, v)| Reverse(v));
    targets.into_iter().map(|(t, _)| t).collect()
}

pub(super) fn trigger(
    g: &GameState,
    c: &TargetsContext,
    key: Key,
    memory: &mut Memory,
) -> Option<Vec<Target>> {
    let [req] = c.requirements.as_slice() else {
        return None;
    };
    let mut picks = preferred(g, c.player, &req.legal_targets, key, memory);
    if picks.len() < req.min_targets {
        // Mandatory triggers start again with all opposing creatures.
        // Spend the minimum possible number of targets on our own side.
        let mut ranks: Vec<_> = req
            .legal_targets
            .iter()
            .filter_map(|&target| {
                let Target::Object(id) = target else {
                    return None;
                };
                let actor = g.current_controller(id)?;
                let enemy = g.are_opponents(c.player, actor);
                let value = permanent(g, id);
                (enemy || actor == c.player).then_some((
                    target,
                    !enemy,
                    if enemy { -value } else { value },
                ))
            })
            .collect();
        ranks.sort_by_key(|&(_, own, v)| (own, v));
        let n = ranks
            .iter()
            .filter(|(_, own, _)| !*own)
            .count()
            .max(req.min_targets);
        picks = ranks.into_iter().take(n).map(|(t, _, _)| t).collect();
    }
    picks.truncate(req.max_targets.unwrap_or(usize::MAX));
    ironsmith::targeting::validate_flat_target_assignment(&c.requirements, &picks).then_some(picks)
}
