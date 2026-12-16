// SPDX-License-Identifier: GPL-3.0-or-later
//! CountersProliferateAi.checkApiLogic and chooseSingleEntity.
//! Paying for the effect and picking recipients use different criteria.
use super::*;
use ironsmith::decisions::specs::ProliferateResponse;

pub(super) use counter_choice::negative;

pub(super) fn willing(g: &GameState, p: PlayerId, mana: i32) -> bool {
    if mana == 0 {
        return true;
    }
    let mut poisoned = false;
    let mut resources = false;
    for who in g.players.iter().filter(|who| who.is_in_game()) {
        if g.are_opponents(p, who.id) {
            if g.can_get_poison_counters(who.id) && who.poison_counters > 0 {
                if who.poison_counters >= 9 && g.can_lose_game(who.id) {
                    return true;
                }
                poisoned = true;
            }
        } else {
            resources |= who.energy_counters > 0 || who.experience_counters > 0;
        }
    }
    let mut total = 2 * i32::from(poisoned) + i32::from(resources);
    for &id in &g.battlefield {
        let Some(o) = g.object(id) else { continue };
        if g.is_phased_out(id) || !o.counters.values().any(|&n| n > 0) {
            continue;
        }
        let enemy = g.are_opponents(p, g.controller_of(o));
        if g.calculated_card_types(id)
            .contains(&CardType::Planeswalker)
        {
            if !enemy {
                total += 3
            }
        } else if o
            .counters
            .iter()
            .any(|(k, &n)| n > 0 && negative(g, id, k) == enemy)
        {
            total += 1
        }
    }
    total >= mana
}

fn permanent(g: &GameState, p: PlayerId, id: ObjectId) -> bool {
    let Some(o) = g.object(id) else { return false };
    let enemy = g.are_opponents(p, g.controller_of(o));
    let kinds = g.calculated_card_types(id);
    if kinds.contains(&CardType::Planeswalker) {
        return !enemy;
    }
    if kinds.contains(&CardType::Battle) {
        return g
            .battle_protector(id)
            .is_some_and(|who| !g.are_opponents(p, who));
    }
    if !kinds.contains(&CardType::Creature) {
        return !enemy && !o.counters.iter().any(|(k, &n)| n > 0 && negative(g, id, k));
    }
    // Forge evaluates a copy with every existing type incremented.
    // An unchanged score is acceptable only for a friendly creature.
    let mut after = g.clone();
    if let Some(copy) = after.object_mut(id) {
        for (k, &n) in &o.counters {
            if n > 0 && n < u32::MAX {
                copy.add_counters(k.clone(), 1);
            }
        }
    }
    (body(&after, id).value < body(g, id).value) == enemy
}

pub(crate) fn proliferate(
    g: &GameState,
    c: &ProliferateContext,
    profile: Profile,
) -> ProliferateResponse {
    let mut r = ProliferateResponse::default();
    for &(id, _) in &c.eligible_permanents {
        if permanent(g, c.player, id) {
            r.permanents.push(id);
        }
    }
    for &(p, _) in &c.eligible_players {
        let who = &g.players[p.index()];
        let poison = who.poison_counters;
        let accepts = if g.are_opponents(c.player, p) {
            poison > 0 && g.can_get_poison_counters(p)
        } else {
            !g.can_get_poison_counters(p)
                || (poison == 0 || (poison <= 5 && profile.settings().aggro))
                    && (who.energy_counters > 0 || who.experience_counters > 0)
        };
        if accepts {
            r.players.push(p)
        }
    }
    r
}
