// SPDX-License-Identifier: GPL-3.0-or-later
//! SpecialCardAi.BrainInAJar followed by ScryAi.checkApiLogic.
use super::*;
use ironsmith::{Value, ability::ActivatedAbility, object::CounterType};

pub(super) fn matches(act: &ActivatedAbility) -> bool {
    act.mana_cost.costs().iter().any(|cost| {
        cost.effect_ref()
            .and_then(|e| {
                cards::instruction(e)
                    .downcast_ref::<ironsmith::effects::RemoveAnyCountersFromSourceEffect>()
            })
            .is_some_and(|e| e.display_x && e.counter_type == Some(CounterType::Charge))
    }) && act
        .effects
        .segments
        .iter()
        .flat_map(|s| &s.default_effects)
        .any(|e| {
            cards::instruction(e)
                .downcast_ref::<ironsmith::effects::ScryEffect>()
                .is_some_and(|s| matches!(s.count.unhinted(), Value::X))
        })
}

pub(super) fn activate(
    g: &GameState,
    p: PlayerId,
    id: ObjectId,
    act: &ActivatedAbility,
    plan: &mut Plan,
    memory: &mut Memory,
) -> Option<i32> {
    if !matches(act) {
        return None;
    }
    let charges = g.counter_count(id, CounterType::Charge);
    let me = &g.players[p.index()];
    if charges == 0 || me.library.is_empty() || g.turn.phase != Phase::Ending {
        return Some(0);
    }
    let spell = |types: &[CardType]| {
        types.contains(&CardType::Instant) || types.contains(&CardType::Sorcery)
    };
    let mut aligned = false;
    for &card in &me.hand {
        if let Some(o) = g.object(card)
            && spell(&o.card_types)
        {
            let cost = mana_value(o) as u32;
            if cost == charges.saturating_add(1) {
                return Some(0);
            }
            aligned |= cost == charges;
        }
    }
    if !aligned
        && let Some(list) = &memory.registered_deck
        && deck::remaining(g, p, list).any(|d| {
            spell(&d.card.card_types)
                && d.card
                    .mana_cost
                    .as_ref()
                    .is_some_and(|m| m.mana_value() > charges)
        })
    {
        return Some(0);
    }
    // ScryAi overwrites the initial X from BrainInAJar with getMaxXValue.
    // The counter cost makes this non-reusable.
    plan.pay_x = Some(charges);
    Some(if memory.fraction() <= 0.4 { 500 } else { 0 })
}
