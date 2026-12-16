// SPDX-License-Identifier: GPL-3.0-or-later
//! ChooseSourceAi's prevention timing and resolution choices.
use super::*;
use ironsmith::{
    combat_state::{AttackTarget, is_unblocked},
    effects::combat::{
        PreventAllDamageEffect, PreventAllDamageToTargetEffect, PreventDamageEffect,
    },
    events::DamageTarget,
    game_state::StackEntry,
    prevention::DamageFilter,
};
use std::cmp::Reverse;

pub(super) fn inspect(e: &Effect) -> Option<&DamageFilter> {
    if let Some(d) = e.downcast_ref::<PreventAllDamageEffect>() {
        return d.source_of_your_choice.then_some(&d.damage_filter);
    }
    if let Some(d) = e.downcast_ref::<PreventAllDamageToTargetEffect>() {
        return d.source_of_your_choice.then_some(&d.damage_filter);
    }
    let d = e.downcast_ref::<PreventDamageEffect>()?;
    d.source_of_your_choice.then_some(&d.damage_filter)
}

fn avoidable(g: &GameState, p: PlayerId, id: ObjectId, amount: i32, combat: bool) -> bool {
    if amount <= 0 || !g.can_prevent_damage_from_to(id, Some(DamageTarget::Player(p)), combat, None)
    {
        return false;
    }
    let Some(colors) = g.current_colors(id) else {
        return false;
    };
    let types = g.calculated_card_types(id);
    g.effect_store
        .prevention_effects
        .clone()
        .apply_prevention_to_player(p, amount as u32, combat, id, &colors, &types, true)
        > 0
}

fn incoming(g: &GameState, p: PlayerId, s: &StackEntry) -> bool {
    let Some(plan) = threat::on_stack(g, s) else {
        return false;
    };
    if plan.unpreventable
        || !(s.targets.contains(&Target::Player(p))
            || plan.each_player
            || plan.each_opponent && g.are_opponents(p, s.controller))
    {
        return false;
    }
    matches!(plan.primary,Role::Burn(n) if avoidable(g,p,s.object_id,n,false))
}

fn attacker(g: &GameState, p: PlayerId, id: ObjectId) -> bool {
    g.combat.as_ref().is_some_and(|combat| {
        is_unblocked(combat, id)
            && combat
                .attackers
                .iter()
                .any(|a| a.creature == id && a.target == AttackTarget::Player(p))
            && avoidable(g, p, id, body(g, id).damage(), true)
    })
}

// At announcement only the top ability can justify a response. While
// resolving, the threat that prompted the spell can be deeper in the stack.
pub(super) fn willing(g: &GameState, p: PlayerId, source: ObjectId, f: &DamageFilter) -> bool {
    let mut dm = ironsmith::decision::SelectFirstDecisionMaker;
    let ctx = EffectContext::new(source, p, &mut dm);
    let valid = |id| {
        f.from_source.as_ref().is_none_or(|spec| {
            g.object(id).is_some_and(|o| {
                let filter = spec.clone().in_zone(spec.zone.unwrap_or(o.zone));
                resolve_objects_from_spec(g, &ChooseSpec::All(filter), &ctx)
                    .is_ok_and(|ids| ids.contains(&id))
            })
        }) && f.from_colors.as_ref().is_none_or(|colors| {
            g.current_colors(id)
                .is_some_and(|actual| colors.iter().any(|c| actual.contains(*c)))
        }) && f.from_card_types.as_ref().is_none_or(|types| {
            types
                .iter()
                .any(|t| g.calculated_card_types(id).contains(t))
        })
    };
    if let Some(top) = g.stack.last() {
        return !f.combat_only && valid(top.object_id) && incoming(g, p, top);
    }
    !f.noncombat_only
        && g.turn.step == Some(Step::DeclareBlockers)
        && g.combat.as_ref().is_some_and(|c| {
            c.attackers
                .iter()
                .any(|a| valid(a.creature) && attacker(g, p, a.creature))
        })
}

pub(in crate::forge) fn choose(
    g: &GameState,
    c: &SelectObjectsContext,
    m: &mut Memory,
) -> Option<Vec<ObjectId>> {
    if c.description != "Choose a source" || c.min != 1 || c.max != Some(1) {
        return None;
    }
    let p = c.player;
    let ids = || c.candidates.iter().filter(|o| o.legal).map(|o| o.id);
    if let Some(threat) = g
        .stack
        .iter()
        .rev()
        .find(|s| ids().any(|id| id == s.object_id) && incoming(g, p, s))
    {
        return Some(vec![threat.object_id]);
    }
    // Forge breaks ties by the first card in the legal menu.
    if let Some(id) = ids()
        .filter(|&id| attacker(g, p, id))
        .min_by_key(|&id| Reverse(body(g, id).value))
    {
        return Some(vec![id]);
    }
    if let Some(id) = ids()
        .filter(|&id| g.current_is_creature(id) && g.object(id).is_some_and(|o| o.owner != p))
        .min_by_key(|&id| Reverse(body(g, id).value))
    {
        return Some(vec![id]);
    }
    let mut choices: Vec<_> = ids()
        .filter(|&id| {
            g.object(id)
                .is_some_and(|o| o.owner == p && o.is_permanent() && !g.current_is_creature(id))
        })
        .collect();
    if choices.is_empty() {
        choices.extend(ids());
    }
    if choices.is_empty() {
        return None;
    }
    Some(vec![choices[m.roll(choices.len() as u64) as usize]])
}
