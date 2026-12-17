// SPDX-License-Identifier: GPL-3.0-or-later
//! AiController.orderPlaySa and AiBlockController.orderBlockers and
//! orderAttackers for the public ordering prompts.
use super::*;
use ironsmith::{
    ChooseSpec,
    ability::TriggeredAbility,
    continuous::EffectTarget,
    effects::{
        ForEachObject, MayEffect, PutCountersEffect, SequenceEffect,
        continuous::ApplyContinuousEffect,
    },
};
use ironsmith_core::effect_capabilities::EffectKind as K;

pub(super) fn order(g: &GameState, c: &OrderContext) -> Option<Vec<ObjectId>> {
    if c.private || c.items.len() < 2 {
        return None;
    }
    let ids: Vec<_> = c.items.iter().map(|v| v.0).collect();
    if let (Some(source), Some(combat)) = (c.source, g.combat.as_ref()) {
        let blocks = |attacker: ObjectId, blocker: ObjectId| {
            combat
                .blockers
                .get(&attacker)
                .is_some_and(|list| list.contains(&blocker))
        };
        if ids.iter().all(|&id| blocks(source, id)) {
            return Some(damage_order(g, source, ids));
        }
        if ids.iter().all(|&id| blocks(id, source)) {
            return Some(damage_order(g, source, ids));
        }
        return None;
    }
    if c.source.is_none() && c.item_sources.len() == c.items.len() {
        return order_play_sa(g, c);
    }
    None
}

// ComputerUtilCombat.getEnoughDamageToKill for combat damage. Damage
// prevention other than indestructibility isn't predicted.
pub(super) fn enough_to_kill(target: &evaluate::Body, max: i32, source: &evaluate::Body) -> i32 {
    if (target.protected || target.shield) && !source.wither && !source.infect {
        return max + 1;
    }
    let kill = if source.touch { 1 } else { target.life.max(1) };
    if kill <= max { kill } else { max + 1 }
}

// AiBlockController.orderBlockers and orderAttackers share the same
// greedy: sort by evaluation, then kill the best creatures possible.
// The engine requests the final damage assignment order, first first.
fn damage_order(g: &GameState, dealer: ObjectId, mut ids: Vec<ObjectId>) -> Vec<ObjectId> {
    let source = body(g, dealer);
    let mut damage = evaluate::combat_power(g, dealer);
    ids.sort_by_key(|&id| std::cmp::Reverse(body(g, id).value));
    let (mut first, mut last) = (vec![], vec![]);
    for id in ids {
        let lethal = enough_to_kill(&body(g, id), damage, &source);
        if lethal > damage {
            last.push(id);
        } else {
            first.push(id);
            damage -= lethal;
        }
    }
    first.extend(last);
    first
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Api {
    Discard,
    Draw,
    PutCounter,
    PutCounterAll,
    Evolve,
    Token,
    Pump,
    PumpAll,
    Other,
}

// SpellAbility.getApi is the root instruction. A "you may" root is an
// optional trigger, as with OptionalDecider.
fn classify(t: &TriggeredAbility) -> (Api, bool) {
    let Some(first) = t
        .effects
        .segments
        .first()
        .and_then(|s| s.default_effects.first())
    else {
        return (Api::Other, false);
    };
    let mut e = cards::instruction(first);
    let mut optional = false;
    for _ in 0..8 {
        if let Some(may) = e.downcast_ref::<MayEffect>()
            && let Some(inner) = may.effects.first()
        {
            optional = true;
            e = cards::instruction(inner);
            continue;
        }
        // A sub-ability chain: the root is the first instruction.
        if let Some(sequence) = e.downcast_ref::<SequenceEffect>()
            && let Some(inner) = sequence.effects.first()
        {
            e = cards::instruction(inner);
            continue;
        }
        break;
    }
    let api = match e.0.effect_kind() {
        K::DiscardEffect | K::DiscardHandEffect => Api::Discard,
        K::DrawCardsEffect => Api::Draw,
        K::EvolveEffect => Api::Evolve,
        K::PutCountersEffect => match e
            .downcast_ref::<PutCountersEffect>()
            .map(|x| x.target.base())
        {
            Some(ChooseSpec::All(_)) => Api::PutCounterAll,
            _ => Api::PutCounter,
        },
        K::ForEachObject
            if e.downcast_ref::<ForEachObject>().is_some_and(|each| {
                each.effects
                    .iter()
                    .any(|x| cards::instruction(x).0.effect_kind() == K::PutCountersEffect)
            }) =>
        {
            Api::PutCounterAll
        }
        K::CreateTokenEffect => Api::Token,
        K::ApplyContinuousEffect => e
            .downcast_ref::<ApplyContinuousEffect>()
            .filter(|x| pumps(x))
            .map_or(Api::Other, |x| match x.target {
                EffectTarget::Filter(_) | EffectTarget::AllPermanents
                    if x.target_spec.is_none() =>
                {
                    Api::PumpAll
                }
                _ => Api::Pump,
            }),
        K::ModifyPowerToughnessEffect | K::GrantAbilitiesTargetEffect => Api::Pump,
        K::ModifyPowerToughnessAllEffect
        | K::ModifyPowerToughnessForEachEffect
        | K::GrantAbilitiesAllEffect => Api::PumpAll,
        _ => Api::Other,
    };
    (api, optional)
}

// ApiType Pump and PumpAll: power/toughness changes and granted
// abilities, not other continuous changes such as animation.
fn pumps(x: &ApplyContinuousEffect) -> bool {
    use ironsmith::{Modification as N, effects::continuous::RuntimeModification as M};
    matches!(
        x.modification,
        Some(
            N::ModifyPowerToughness { .. }
                | N::ModifyPowerToughnessValue { .. }
                | N::AddAbility(_)
                | N::AddAbilityGeneric(_)
        )
    ) || x
        .runtime_modifications
        .iter()
        .any(|m| matches!(m, M::ModifyPowerToughness { .. }))
}

// The pending trigger behind an ordering item: the source's triggered
// ability whose rendered trigger condition appears in the item label.
fn triggered(g: &GameState, source: ObjectId, label: &str) -> Option<TriggeredAbility> {
    let abilities = g.current_abilities(source).or_else(|| {
        g.object(source)
            .map(|o| o.abilities.iter().cloned().collect())
    })?;
    let mut found: Vec<TriggeredAbility> = abilities
        .into_iter()
        .filter_map(|a| match a.kind {
            AbilityKind::Triggered(t) => Some(t),
            _ => None,
        })
        .collect();
    if found.len() > 1
        && let Some(i) = found.iter().position(|t| {
            let text = t.trigger.display();
            !text.is_empty() && label.contains(text.as_str())
        })
    {
        return Some(found.swap_remove(i));
    }
    found.into_iter().next()
}

// AiController.orderPlaySa. The Java list is the order the abilities are
// put on the stack; the engine wants the top of the stack first.
fn order_play_sa(g: &GameState, c: &OrderContext) -> Option<Vec<ObjectId>> {
    let mut groups: [Vec<ObjectId>; 10] = Default::default();
    const REST: usize = 0;
    const EARLY_DISCARD: usize = 1;
    const DISCARD: usize = 2;
    const DRAW: usize = 3;
    const COUNTER_ALL: usize = 4;
    const COUNTER: usize = 5;
    const EVOLVE: usize = 6;
    const PUMP_ALL: usize = 7;
    const PUMP: usize = 8;
    const TOKEN: usize = 9;
    let hand = &g.players[c.player.index()].hand;
    // Mandatory discards go early unless the hand is empty or holds a
    // card that wants to be discarded (DiscardMe).
    let early = !hand.is_empty()
        && !hand.iter().any(|&id| {
            g.object(id)
                .is_some_and(|o| tribute::discard_me(o).is_some())
        });
    let mut late = vec![];
    for (i, (id, label)) in c.items.iter().enumerate() {
        let ability = c.item_sources[i].and_then(|source| triggered(g, source, label));
        let Some(t) = ability else {
            groups[REST].push(*id);
            continue;
        };
        let (api, optional) = classify(&t);
        let group = match api {
            Api::Discard if !optional => {
                if early {
                    EARLY_DISCARD
                } else {
                    late.push(*id);
                    continue;
                }
            }
            Api::Discard => DISCARD,
            Api::Draw => DRAW,
            Api::PutCounterAll => COUNTER_ALL,
            Api::Evolve => EVOLVE,
            Api::PutCounter => COUNTER,
            Api::PumpAll => PUMP_ALL,
            Api::Pump => PUMP,
            Api::Token => TOKEN,
            Api::Other => REST,
        };
        groups[group].push(*id);
    }
    let mut stack: Vec<_> = groups.into_iter().flatten().collect();
    stack.extend(late);
    stack.reverse();
    Some(stack)
}
