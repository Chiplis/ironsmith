// SPDX-License-Identifier: GPL-3.0-or-later
//! ComputerUtil.getCardPreference and chooseSacrificeType.
use super::*;
use ironsmith::object::ObjectKind;

// SaviorOfOllenbock records a preference on the permanent, including
// the newly chosen graveyard card before the ability resolves. It survives
// the turn boundary, but never a zone change to a new object.
pub(super) fn remember(
    g: &GameState,
    p: PlayerId,
    source: ObjectId,
    target: ObjectId,
    m: &mut Memory,
) {
    if !g.players[p.index()].graveyard.contains(&target) {
        return;
    }
    let mut balance = body(g, target).value;
    for &id in g.get_exiled_with_source_links(source) {
        if !g.is_face_down(id)
            && let Some(o) = g.object(id).filter(|o| o.zone == Zone::Exile)
        {
            let value = body(g, id).value;
            balance += if o.owner == p { value } else { -value };
        }
    }
    m.sacrifice
        .retain(|&id| id != source && g.battlefield.contains(&id));
    if balance > 150 {
        m.sacrifice.push(source)
    }
}

pub(super) fn preference(g: &GameState, m: &Memory, ids: &[ObjectId]) -> Option<ObjectId> {
    // Forge checks the default preference after an empty priority-six
    // list, before considering priority five (including the Savior).
    if let Some((max_cost, max_value)) = m.profile.settings().sacrifice {
        let result = ids
            .iter()
            .copied()
            .rev()
            .filter_map(|id| {
                let o = g.object(id)?;
                if g.calculated_card_types(id).contains(&CardType::Creature)
                    && body(g, id).value > max_value
                {
                    return None;
                }
                let cheap = mana_value(o) <= max_cost
                    && !matches!(
                        o.name.as_str(),
                        "Black Lotus"
                            | "Mox Pearl"
                            | "Mox Jet"
                            | "Mox Emerald"
                            | "Mox Ruby"
                            | "Mox Sapphire"
                            | "Lotus Petal"
                    );
                (o.kind == ObjectKind::Token || cheap).then_some((id, mana_value(o)))
            })
            .min_by_key(|(_, cost)| *cost);
        if let Some((id, _)) = result {
            return Some(id);
        }
    }
    ids.iter()
        .copied()
        .find(|id| m.sacrifice.contains(id))
        .or_else(|| {
            ids.iter()
                .copied()
                .find(|&id| spell::threat::on_board(g, id, Role::Save))
        })
}

// The sacrifice preference for moving a disabling Aura tries a token,
// a nonland costing at most two, then a basic land, in that order.
pub(super) fn reattach_payment(g: &GameState, m: &Memory, ids: &[ObjectId]) -> Option<ObjectId> {
    for group in 0..3 {
        let cards: Vec<_> = ids
            .iter()
            .copied()
            .filter(|&id| {
                g.object(id).is_some_and(|o| match group {
                    0 => o.kind == ObjectKind::Token,
                    1 => !o.is_land() && mana_value(o) <= 2,
                    _ => o.is_land() && o.has_supertype(ironsmith::Supertype::Basic),
                })
            })
            .collect();
        if !cards.is_empty() {
            return worst(g, &cards);
        }
    }
    preference(g, m, ids)
}

pub(super) fn worst(g: &GameState, ids: &[ObjectId]) -> Option<ObjectId> {
    let mut lands = 0;
    let mut other = Vec::new();
    let mut creatures = Vec::new();
    for &id in ids {
        let types = g.calculated_card_types(id);
        lands += usize::from(types.contains(&CardType::Land));
        if types.contains(&CardType::Enchantment) || types.contains(&CardType::Artifact) {
            other.push(id)
        }
        if types.contains(&CardType::Creature) {
            creatures.push(id)
        }
    }
    if lands > 6 || lands == ids.len() {
        return exile::worst_noncreature(g, ids);
    }
    if !other.is_empty() {
        return exile::worst_noncreature(g, &other);
    }
    creatures
        .into_iter()
        .min_by_key(|&id| body(g, id).value)
        .or_else(|| exile::worst_noncreature(g, ids))
}

pub(super) fn choose(g: &GameState, c: &SelectObjectsContext, m: &Memory) -> Option<Vec<ObjectId>> {
    if c.min == 0
        || c.allow_partial_completion
        || !(c.description.contains(" to sacrifice") || c.description.starts_with("Sacrifice "))
    {
        return None;
    }
    let mut ids = Vec::new();
    for item in c.candidates.iter().filter(|s| s.legal) {
        if g.current_controller(item.id) != Some(c.player)
            || !g.battlefield.contains(&item.id)
            || g.is_face_down(item.id)
        {
            return None;
        }
        if !ids.contains(&item.id) {
            ids.push(item.id)
        }
    }
    if ids.len() < c.min {
        return None;
    }
    let mut chosen = Vec::new();
    while chosen.len() < c.min {
        let planned = c
            .source
            .and_then(|source| Plan::current(g, source, m).sacrifice)
            .filter(|id| ids.contains(id));
        let id = planned
            .or_else(|| preference(g, m, &ids))
            .or_else(|| worst(g, &ids))?;
        ids.retain(|&v| v != id);
        chosen.push(id);
    }
    let mut menu = c.clone();
    menu.candidates.retain(|i| chosen.contains(&i.id));
    fallback::objects(g, &menu)?;
    Some(chosen)
}

// LegendaryRuleAi discards all but one card using chooseCardToSacrifice.
// Unlike a cost payment, this does not use the cheap-token preference.
pub(super) fn legend(g: &GameState, c: &SelectObjectsContext, m: &Memory) -> Option<ObjectId> {
    use ironsmith::object::CounterType;
    if c.source.is_some()
        || c.min != 1
        || c.max != Some(1)
        || !c.description.ends_with(" (legend rule)")
    {
        return None;
    }
    let options: Vec<_> = c
        .candidates
        .iter()
        .filter(|o| o.legal)
        .map(|o| o.id)
        .collect();
    let mut left = options.clone();
    while left.len() > 1 {
        let id = left
            .iter()
            .copied()
            .find(|id| m.sacrifice.contains(id))
            .or_else(|| {
                if left
                    .iter()
                    .all(|&id| g.calculated_card_types(id).contains(&CardType::Creature))
                {
                    left.iter().copied().min_by_key(|&id| body(g, id).value)
                } else {
                    worst(g, &left)
                }
            })?;
        left.retain(|&v| v != id);
    }
    let mut keep = *left.first()?;
    // Recognize the countdown on a land from its compiled self-removal
    // ability. An ordinary land with an ice counter has no such incentive.
    let o = g.object(keep)?;
    let ice = o.is_land()
        && o.abilities.iter().any(|a| {
            let AbilityKind::Activated(act) = &a.kind else {
                return false;
            };
            act.effects.flattened_default_effects().iter().any(|e| {
                cards::instruction(e)
                    .downcast_ref::<ironsmith_core::RemoveCountersEffect>()
                    .is_some_and(|r| {
                        r.counter_type == CounterType::Ice
                            && matches!(r.target.base(), ironsmith::ChooseSpec::Source)
                    })
            })
        });
    if ice || g.counter_count(keep, CounterType::Ki) > 0 {
        for id in options {
            let better = if ice {
                g.counter_count(id, CounterType::Ice) < g.counter_count(keep, CounterType::Ice)
            } else {
                g.counter_count(id, CounterType::Ki) > g.counter_count(keep, CounterType::Ki)
            };
            if better {
                keep = id;
            }
        }
    }
    Some(keep)
}
