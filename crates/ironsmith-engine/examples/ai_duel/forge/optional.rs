// SPDX-License-Identifier: GPL-3.0-or-later
//! AiController.canPlaySpellWithoutBuyback and SpellAbilityAi.chooseOptionalCosts.
use super::*;
use ironsmith::{
    costs::PaymentReason,
    mana_payment::{ManaPaymentRequest, check_mana_payment},
};
use ironsmith_core::OptionalCostKind as Kind;

fn affordable(g: &GameState, p: PlayerId, id: ObjectId, cost: &ironsmith::ManaCost) -> bool {
    let request = ManaPaymentRequest::new(p, id, PaymentReason::CastSpell, cost.clone())
        .with_spend_policy(g.mana_spend_policy_for_cast(p, Some(id)));
    check_mana_payment(g, &request).is_ok()
}

// ComputerUtilMana.getAvailableManaEstimate(false) counts tapped
// permanents too. A dual contributes its best output only once.
fn potential(g: &GameState, p: PlayerId) -> u32 {
    let mut total = g.players[p.index()].mana_pool.total() as u32;
    let mut startup = false;
    let mut dependent = 0u32;
    for &id in &g.battlefield {
        if g.current_controller(id) != Some(p) || g.is_phased_out(id) {
            continue;
        }
        let mut best = u32::from(
            g.calculated_card_types(id).contains(&CardType::Land)
                && g.calculated_subtypes(id)
                    .iter()
                    .any(|&kind| ironsmith::Ability::basic_land_mana(kind).is_some()),
        );
        startup |= best > 0;
        for a in g.current_abilities(id).unwrap_or_default() {
            if !a.is_mana_ability() {
                continue;
            }
            let AbilityKind::Activated(act) = &a.kind else {
                continue;
            };
            let cost = act
                .mana_cost
                .mana_cost()
                .map_or(0, |cost| cost.mana_value());
            let amount = act
                .mana_output
                .as_ref()
                .map_or(1, |outputs| outputs.len() as u32)
                .saturating_sub(cost);
            if cost > 0 {
                dependent = dependent.saturating_add(amount)
            } else {
                startup = true
            }
            best = best.max(amount);
        }
        total = total.saturating_add(best);
    }
    if startup {
        total
    } else {
        total.saturating_sub(dependent)
    }
}

pub(super) fn preserve(g: &GameState, p: PlayerId, id: ObjectId, o: &Object) -> bool {
    let Some(buyback) = o
        .optional_costs
        .iter()
        .find(|opt| opt.kind == Kind::Buyback)
    else {
        return false;
    };
    let (Some(base), Some(extra)) = (o.mana_cost.as_deref(), buyback.cost.mana_cost()) else {
        return false;
    };
    if !o.additional_cost.costs().is_empty()
        || buyback.cost.costs().iter().any(|cost| !cost.is_mana_cost())
        || g.players[p.index()]
            .hand
            .iter()
            .filter(|&&x| g.object(x).is_some_and(|card| card.name == o.name))
            .take(2)
            .count()
            > 1
    {
        return false;
    }
    let full = base.combined_with(extra);
    !affordable(g, p, id, &full) && potential(g, p).saturating_add(1) >= full.mana_value()
}

/// ChangeZoneAi.checkAiLogic for PriorityOptionalCost (Capsize): a bounce
/// with buyback waits until the buyback is affordable, unless a second
/// copy is in hand or we are in danger in our declare blockers step.
/// Forge evaluates both conditions, so lifeInDanger draws its roll even
/// with a second copy or an affordable buyback.
pub(super) fn priority(
    g: &GameState,
    p: PlayerId,
    id: ObjectId,
    o: &Object,
    memory: &mut Memory,
) -> bool {
    let Some(buyback) = o
        .optional_costs
        .iter()
        .find(|opt| opt.kind == Kind::Buyback)
    else {
        return true;
    };
    let copies = g.players[p.index()]
        .hand
        .iter()
        .filter(|&&x| g.object(x).is_some_and(|card| card.name == o.name))
        .count();
    let danger = g.turn.step == Some(Step::DeclareBlockers)
        && g.combat.is_some()
        && combat_predict::life_in_danger(g, p, memory);
    if copies > 1 || danger {
        return true;
    }
    let (Some(base), Some(extra)) = (o.mana_cost.as_deref(), buyback.cost.mana_cost()) else {
        return false;
    };
    buyback.cost.costs().iter().all(|cost| cost.is_mana_cost())
        && affordable(g, p, id, &base.combined_with(extra))
}

pub(super) fn select(g: &GameState, c: &SelectOptionsContext) -> Option<Vec<usize>> {
    if c.min > 0 || !c.description.starts_with("Choose optional costs for ") {
        return None;
    }
    let id = c.source?;
    let o = g.object(id)?;
    let mut running = o.mana_cost.as_deref()?.clone();
    let mut selected = Vec::new();
    for opt in c.options.iter().filter(|opt| opt.legal) {
        if selected.len() == c.max {
            break;
        }
        let price = o.optional_costs.get(opt.index)?;
        if !matches!(
            price.kind,
            Kind::Buyback
                | Kind::Kicker
                | Kind::Multikicker
                | Kind::Replicate
                | Kind::Entwine
                | Kind::Offspring
                | Kind::Squad
        ) || price.cost.costs().iter().any(|cost| !cost.is_mana_cost())
        {
            continue;
        }
        let Some(extra) = price.cost.mana_cost() else {
            continue;
        };
        // The engine already proved each single cost. Check combinations
        // against a single pool so two kickers cannot spend the same mana.
        let cap = opt.max_count.unwrap_or(64).min(64);
        for n in 0..cap {
            if n > 0 && !opt.repeatable {
                break;
            }
            let next = running.combined_with(extra);
            if !selected.is_empty() && !affordable(g, c.player, id, &next) {
                break;
            }
            selected.push(opt.index);
            running = next;
            if selected.len() == c.max || !price.repeatable || extra.mana_value() == 0 {
                break;
            }
        }
    }
    (!selected.is_empty()).then_some(selected)
}
