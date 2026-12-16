// SPDX-License-Identifier: GPL-3.0-or-later
//! MutateAi, EncodeAi, HauntAi, CloneAi and MeldAi.
use super::*;
use ironsmith::{
    CastingMethod, ChooseSpec, ObjectFilter, PlayerFilter, Subtype, object::CounterType,
};
use std::cmp::Reverse;

pub(super) fn is_mutate(o: &Object, method: &CastingMethod) -> bool {
    match method.origin_method() {
        CastingMethod::Alternative(i)
        | CastingMethod::PlayFrom {
            use_alternative: Some(i),
            ..
        } => o
            .alternative_casts
            .get(*i)
            .is_some_and(|cost| cost.is_mutate()),
        _ => false,
    }
}

pub(super) fn mutate(g: &GameState, p: PlayerId, o: &Object) -> Option<ObjectId> {
    // CR 702.140a is based on ownership. MutateAi also insists on control.
    let spec = ChooseSpec::target(ChooseSpec::Object(
        ObjectFilter::creature()
            .owned_by(PlayerFilter::Specific(o.owner))
            .without_subtype(Subtype::Human),
    ));
    ironsmith::game_loop::compute_legal_targets(g, &spec, p, Some(o.id))
        .into_iter()
        .filter_map(|t| match t {
            Target::Object(x) => Some(x),
            _ => None,
        })
        .filter(|&id| {
            g.current_controller(id) == Some(p)
                && !equipment::useless(g, id)
                && ![Key::Defender, Key::CantAttack, Key::CantBlock]
                    .iter()
                    .any(|&k| g.object_has_static_ability_id(id, k))
        })
        .min_by_key(|&id| Reverse(body(g, id).value))
}

// MutateEffect offers the spell first, followed by the permanent.
// A strict improvement in either printed stat replaces the current choice,
// even if the other stat decreases. Counters are not part of this comparison.
pub(super) fn top(g: &GameState, c: &SelectOptionsContext) -> Option<usize> {
    let [first, second] = c.options.as_slice() else {
        return None;
    };
    let host = c.source?;
    if first.object_id != Some(host) || !first.legal || !second.legal || c.max != 1 {
        return None;
    }
    let spell = g.object(host)?;
    if !spell.alternative_casts.iter().any(|a| a.is_mutate()) {
        return None;
    }
    let target = g.object(second.object_id?)?;
    if target.zone != Zone::Battlefield {
        return None;
    }
    let higher = |a: Option<ironsmith::card::PtValue>, b: Option<ironsmith::card::PtValue>| {
        a.map(|n| n.base_value()).unwrap_or_default()
            > b.map(|n| n.base_value()).unwrap_or_default()
    };
    Some(
        if higher(target.base_power, spell.base_power)
            || higher(target.base_toughness, spell.base_toughness)
        {
            second.index
        } else {
            first.index
        },
    )
}

// EncodeAi asks canBeBlocked with a null blocker. The reference
// cannot identify unblockable creatures through that query, so it
// compares next-turn attackers, falling back to all candidates.
pub(super) fn encode(
    g: &GameState,
    p: PlayerId,
    candidates: impl Iterator<Item = ObjectId>,
) -> Option<ObjectId> {
    candidates
        .filter_map(|id| {
            let o = g.object(id)?;
            let next = g.controller_of(o) == p
                && g.can_attack(id)
                && !g.object_has_static_ability_id(id, Key::Defender)
                && !g.object_has_static_ability_id(id, Key::CantAttack)
                && (!g.is_tapped(id)
                    || (g.counter_count(id, CounterType::Stun) == 0
                        && !g.object_has_static_ability_id(id, Key::DoesntUntap)));
            Some((id, next, body(g, id).value))
        })
        .min_by_key(|&(_, next, v)| Reverse((next, v)))
        .map(|(id, ..)| id)
}

pub(super) fn haunt(g: &GameState, p: PlayerId, legal: &[Target]) -> Option<ObjectId> {
    legal
        .iter()
        .filter_map(|t| {
            let &Target::Object(id) = t else { return None };
            let controller = g.current_controller(id)?;
            Some((id, g.are_opponents(p, controller), body(g, id).value))
        })
        .min_by_key(|&(_, enemy, v)| (!enemy, v))
        .map(|(id, ..)| id)
}

pub(super) fn meld(g: &GameState, p: PlayerId, id: ObjectId) -> bool {
    let Some(source) = g.object(id) else {
        return false;
    };
    let Some(partner) = g.meld_counterpart_name(&source.name) else {
        return false;
    };
    [source.name.as_str(), partner.as_str()]
        .iter()
        .all(|&name| {
            g.battlefield.iter().any(|&x| {
                !g.is_phased_out(x)
                    && g.current_controller(x) == Some(p)
                    && g.object(x)
                        .is_some_and(|o| o.owner == p && o.name.as_str() == name)
            })
        })
}

// CloneAi.chooseSingleCard filters its choices before comparing values.
// If all candidates fail that filter, Forge retries with the original list.
// The indices here are replacement indices, not positions in the menu.
pub(super) fn copy(g: &GameState, c: &SelectOptionsContext, memory: &mut Memory) -> Option<usize> {
    if c.description != "Choose what to copy as this permanent enters" {
        return None;
    }
    let source = c.source?;
    let host = g.object(source)?;
    let spec = host.abilities.iter().find_map(|a| {
        let AbilityKind::Static(ability) = &a.kind else {
            return None;
        };
        ability.enter_as_copy_as_enters()
    })?;
    let legend = ironsmith::Supertype::Legendary;
    let loses_legend = spec.removed_supertypes.contains(&legend);
    let controller = g.current_controller(source).unwrap_or(c.player);
    let can_copy_self =
        spec.filter.card_types.iter().any(|k| {
            matches!(k, CardType::Land | CardType::Artifact) && host.card_types.contains(k)
        });
    let mut candidates: Vec<_> = c
        .options
        .iter()
        .filter(|o| o.legal)
        .filter_map(|o| o.object_id)
        .collect();
    let preferred: Vec<_> = candidates
        .iter()
        .copied()
        .filter(|&id| {
            loses_legend
                || g.current_controller(id) != Some(controller)
                || !g.current_has_supertype(id, legend)
        })
        .collect();
    if !preferred.is_empty() {
        candidates = preferred;
    }
    // Avoid endless recursive replacements on a land or artifact that
    // can enter as a copy of another instance of itself.
    if can_copy_self {
        candidates.retain(|&id| g.object(id).is_some_and(|o| o.name != host.name));
    }
    let target = evaluate::best(g, &candidates, memory);
    c.options
        .iter()
        .find(|o| o.legal && o.object_id == target)
        .map(|o| o.index)
}
