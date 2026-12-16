// SPDX-License-Identifier: GPL-3.0-or-later
//! AiAttackController.chooseDefender and reassignment after lethal damage.
use super::*;
use ironsmith::{
    combat_state::AttackTarget, decisions::spec::AttackerDeclaration, object::CounterType,
};
use std::cmp::Reverse;

// Forge uses an "Ultimate" annotation. For a compiled planeswalker, look
// for the largest loyalty payment above its starting loyalty.
fn rank(g: &GameState, id: ObjectId) -> (bool, u32, i32) {
    let Some(o) = g.object(id) else {
        return (false, 0, 0);
    };
    let abilities = g.current_abilities(id);
    let ultimate = abilities
        .as_deref()
        .unwrap_or(&o.abilities)
        .iter()
        .filter_map(|a| {
            let AbilityKind::Activated(ability) = &a.kind else {
                return None;
            };
            if !ability.is_loyalty_ability {
                return None;
            }
            ability.mana_cost.costs().iter().find_map(|c| {
                if let Some(ironsmith_core::Cost::RemoveCounters {
                    counter_type: CounterType::Loyalty,
                    count,
                }) = c.compiled_model()
                {
                    return Some(*count);
                }
                let effect = cards::instruction(c.effect_ref()?)
                    .downcast_ref::<ironsmith_core::RemoveCountersEffect>()?;
                if effect.counter_type != CounterType::Loyalty {
                    return None;
                }
                effect.count.constant_integer()?.try_into().ok()
            })
        })
        .max()
        .filter(|cost| *cost > o.base_loyalty.unwrap_or_default());
    if let Some(cost) = ultimate {
        let loyalty = g.counter_count(id, CounterType::Loyalty);
        let bonus = if cost <= loyalty.saturating_add(1) {
            10_000
        } else {
            0
        };
        return (true, loyalty.saturating_mul(10).saturating_add(bonus), 0);
    }
    (false, 0, mana_value(o))
}

pub(super) fn assign(
    g: &GameState,
    c: &AttackersContext,
    foe: PlayerId,
    assault: bool,
    defenders: &[(ObjectId, evaluate::Body)],
    out: &mut [AttackerDeclaration],
) {
    use AttackTarget::*;
    if assault || out.is_empty() {
        return;
    }
    let mut walkers = Vec::new();
    let mut battles = Vec::new();
    for target in c.attacker_options.iter().flat_map(|o| &o.valid_targets) {
        match *target {
            Planeswalker(id) if !walkers.contains(&id) => walkers.push(id),
            Battle(id) if !battles.contains(&id) => battles.push(id),
            _ => (),
        }
    }
    let mut order = Vec::new();
    if !walkers.is_empty() {
        walkers.sort_by_cached_key(|&id| Reverse(rank(g, id)));
        for id in walkers {
            if order.is_empty() || g.current_controller(id) == Some(foe) {
                order.push((Planeswalker(id), g.counter_count(id, CounterType::Loyalty)));
            }
        }
    } else if let Some((id, hp)) = battles
        .into_iter()
        .filter_map(|id| {
            let owner = g.current_controller(id)?;
            (!g.are_opponents(c.player, owner))
                .then_some((id, g.counter_count(id, CounterType::Defense)))
        })
        .min_by_key(|&(id, hp)| (g.current_controller(id) != Some(c.player), hp))
    {
        order.push((Battle(id), hp));
    }
    if order.is_empty() {
        return;
    }
    // notNeededAsBlockers retains battlefield order for ordinary attackers.
    // Re-evaluate the strongest blockable attackers after every assignment.
    out.sort_by_key(|a| g.battlefield.iter().position(|id| *id == a.creature));
    let mut assigned: Vec<Vec<(i32, i32, bool)>> = vec![vec![]; order.len()];
    for a in out {
        let Some(opt) = c.attacker_options.iter().find(|o| o.creature == a.creature) else {
            continue;
        };
        for ((target, hp), group) in order.iter_mut().zip(&mut assigned) {
            if *hp == 0 || !opt.valid_targets.contains(target) {
                continue;
            }
            a.target = target.clone();
            let unit = body(g, a.creature);
            let min = if unit.menace { 2 } else { 1 };
            let blockable = defenders
                .iter()
                .filter(|(id, _)| combat::legal_block(g, a.creature, *id))
                .count()
                >= min;
            group.push((unit.power, unit.damage(), blockable));
            group.sort_by_key(|v| Reverse(v.0));
            let mut count = defenders.len();
            let mut damage = 0u32;
            for &(_, n, can_block) in group.iter() {
                if count > 0 && can_block {
                    count -= 1;
                } else {
                    damage = damage.saturating_add(n as u32);
                }
            }
            if damage >= *hp {
                *hp = 0;
            }
            break;
        }
    }
}
