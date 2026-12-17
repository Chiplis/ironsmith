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

// CountersPutAi's ChargeToBestCMC and ChargeToBestOppControlledCMC. A
// charge counter matters to another ability of the source that reads its
// count as a mana value: putting a creature card from hand onto the
// battlefield (Aether Vial) or destroying each nonland permanent
// (Ratchet Bomb).
#[derive(Clone, Copy, PartialEq)]
enum Charged {
    OwnCreatures,
    OpposingPermanents,
}

fn charged(o: &ironsmith::Object) -> Option<Charged> {
    use ironsmith::effects::{ChooseObjectsEffect, DestroyEffect};
    fn visit(e: &ironsmith::Effect, depth: u8, found: &mut Option<Charged>) {
        if depth >= 32 || found.is_some() {
            return;
        }
        let e = cards::instruction(e);
        if let Some(c) = e.downcast_ref::<ChooseObjectsEffect>()
            && c.filter.zone == Some(Zone::Hand)
            && c.filter.mana_value_eq_counters_on_source == Some(CounterType::Charge)
            && c.filter.card_types.contains(&CardType::Creature)
        {
            *found = Some(Charged::OwnCreatures);
        }
        if let Some(d) = e.downcast_ref::<DestroyEffect>()
            && let ironsmith::ChooseSpec::All(f) = d.spec.base()
            && f.mana_value_eq_counters_on_source == Some(CounterType::Charge)
        {
            *found = Some(Charged::OpposingPermanents);
        }
        e.visit_child_effects(&mut |child| visit(child, depth + 1, found));
    }
    let mut found = None;
    for a in o.abilities.iter() {
        if let AbilityKind::Activated(act) = &a.kind {
            for e in act.effects.segments.iter().flat_map(|s| &s.default_effects) {
                visit(e, 0, &mut found);
            }
        }
    }
    found
}

fn charges_self(e: &ironsmith::Effect) -> bool {
    cards::instruction(e)
        .downcast_ref::<ironsmith::effects::PutCountersEffect>()
        .is_some_and(|put| {
            put.counter_type == CounterType::Charge
                && matches!(put.target.base(), ironsmith::ChooseSpec::Source)
        })
}

// doChargeToCMCLogic and doChargeToOppCtrlCMCLogic: the most common mana
// value at least the current count, preferring the higher of equal counts.
fn best_cmc(g: &GameState, p: PlayerId, id: ObjectId, kind: Charged, memory: &Memory) -> bool {
    let counters = g.counter_count(id, CounterType::Charge);
    let values: Vec<u32> = match kind {
        // The AI knows its deck list and what remains in the library.
        Charged::OwnCreatures => memory.registered_deck.as_ref().map_or(vec![], |list| {
            deck::remaining(g, p, list)
                .filter(|d| d.card.card_types.contains(&CardType::Creature))
                .map(|d| d.card.mana_cost.as_ref().map_or(0, |m| m.mana_value()))
                .collect()
        }),
        Charged::OpposingPermanents => g
            .battlefield
            .iter()
            .filter_map(|&b| g.object(b))
            .filter(|o| g.are_opponents(p, g.controller_of(o)) && !o.is_land())
            .map(|o| mana_value(o) as u32)
            .collect(),
    };
    let Some(&top) = values.iter().max() else {
        return false;
    };
    let (mut best, mut most) = (0, 0);
    for cmc in counters..=top {
        let n = values.iter().filter(|&&v| v == cmc).count();
        if n >= most {
            most = n;
            best = cmc;
        }
    }
    counters < best
}

/// An activation that only adds a charge counter to its source.
pub(super) fn best_cmc_activation(
    g: &GameState,
    p: PlayerId,
    id: ObjectId,
    act: &ActivatedAbility,
    memory: &Memory,
) -> Option<i32> {
    let [effect] = act
        .effects
        .segments
        .iter()
        .flat_map(|s| &s.default_effects)
        .collect::<Vec<_>>()[..]
    else {
        return None;
    };
    if !charges_self(effect) {
        return None;
    }
    let kind = charged(g.object(id)?)?;
    Some(if best_cmc(g, p, id, kind, memory) {
        500
    } else {
        0
    })
}

/// doTriggerNoCost for an optional trigger adding a charge counter.
pub(super) fn confirm(g: &GameState, p: PlayerId, id: ObjectId, memory: &Memory) -> Option<bool> {
    let o = g.object(id)?;
    let program = match g
        .stack
        .iter()
        .rev()
        .find(|s| s.ability_id == Some(id) || s.object_id == id)
    {
        Some(entry) => entry.ability_effects.as_ref()?,
        None => o.abilities.iter().find_map(|a| match &a.kind {
            AbilityKind::Triggered(t) => Some(&t.effects),
            _ => None,
        })?,
    };
    let [effect] = program
        .segments
        .iter()
        .flat_map(|s| &s.default_effects)
        .collect::<Vec<_>>()[..]
    else {
        return None;
    };
    let may = cards::instruction(effect).downcast_ref::<ironsmith::effects::MayEffect>()?;
    let [inner] = may.effects.as_slice() else {
        return None;
    };
    if !charges_self(inner) {
        return None;
    }
    let kind = charged(o)?;
    Some(best_cmc(g, p, id, kind, memory))
}
