// SPDX-License-Identifier: GPL-3.0-or-later
//! BlackLotus.consider and the source exclusion in ComputerUtilMana.
use super::*;
use ironsmith::{
    ability::ActivatedAbility,
    cards::CardDefinition,
    costs::PaymentReason,
    mana_payment::{
        ManaPaymentPlan, ManaPaymentRequest, ManaPaymentResponse, manual_mana_abilities,
        plan_first_mana_payment,
    },
};
use std::collections::BTreeSet;

pub(super) fn low_curve(deck: &[CardDefinition]) -> bool {
    let (mut small, mut large) = (0, 0);
    for d in deck
        .iter()
        .filter(|d| !d.card.card_types.contains(&CardType::Land))
    {
        match d.card.mana_cost.as_ref().map_or(0, |c| c.mana_value()) {
            0..=3 => small += 1,
            5.. => large += 1,
            _ => (),
        }
    }
    small >= 25 && large <= 6
}

fn lotus(a: &ActivatedAbility) -> bool {
    let costs = a.mana_cost.costs();
    costs.iter().any(|c| c.is_sacrifice_self())
        && costs.iter().any(|c| c.requires_tap())
        && a.effects
            .segments
            .iter()
            .flat_map(|s| &s.default_effects)
            .any(|e| {
                cards::instruction(e)
                    .downcast_ref::<ironsmith_core::AddManaOfAnyOneColorEffect>()
                    .is_some_and(|add| add.amount.constant_integer() == Some(3))
            })
}

pub(super) fn spend(
    g: &GameState,
    request: &ManaPaymentRequest,
    remaining: u32,
    memory: &Memory,
) -> bool {
    if remaining != 3 {
        return remaining >= 4;
    }
    if memory.low_curve {
        return true;
    }
    let mut sources = BTreeSet::new();
    for (id, _) in manual_mana_abilities(g, request) {
        sources.insert(id);
        if sources.len() >= 3 {
            return false;
        }
    }
    true
}

// A manual restriction on sources takes precedence. Replanning can never
// relax an existing exclusion or silently change another payment choice.
pub(super) fn exclude(
    g: &GameState,
    request: &ManaPaymentRequest,
    plan: &ManaPaymentPlan,
    memory: &Memory,
) -> Option<ManaPaymentRequest> {
    if !plan.payable
        || plan.mana_ability_steps.is_empty()
        || !matches!(
            request.reason,
            PaymentReason::CastSpell | PaymentReason::ActivateAbility
        )
        || !request.preferences.required_sources.is_empty()
        || !request.preferences.required_activations.is_empty()
    {
        return None;
    }
    let mut revised = None;
    let mut due = plan.mana_cost_after_alternatives.mana_value();
    let mut pool = plan.pool_before.total();
    for step in &plan.mana_ability_steps {
        let reserved = barrens::before_main2(g) && memory.held.contains(&step.source)
            || fog::reserved(g, memory, step.source)
            || trick::reserved(g, memory, step.source);
        if !request.preferences.excluded_sources.contains(&step.source)
            && (reserved
                || (due <= 3
                    && g.current_ability(step.source, step.ability_index)
                        .is_some_and(
                            |a| matches!(&a.kind,AbilityKind::Activated(act) if lotus(act)),
                        )
                    && !spend(g, request, due, memory)))
        {
            let req = revised.get_or_insert_with(|| request.clone());
            req.preferences.excluded_sources.push(step.source);
        }
        let after = step.expected_pool_after.total();
        due = due.saturating_sub(after.saturating_sub(pool));
        pool = after;
    }
    revised
}

pub(crate) fn reserve(
    g: &GameState,
    c: &ManaPaymentContext,
    memory: &Memory,
) -> Option<ManaPaymentResponse> {
    if let Some((req, _)) = payment::reconsider(g, &c.request, &c.plan, memory) {
        return Some(ManaPaymentResponse::Replan {
            preferences: req.preferences,
        });
    }
    if let Some(revised) = exclude(g, &c.request, &c.plan, memory) {
        return Some(if plan_first_mana_payment(g, &revised).is_ok() {
            ManaPaymentResponse::Replan {
                preferences: revised.preferences,
            }
        } else {
            ManaPaymentResponse::Cancel
        });
    }
    if let Some(answer) =
        mana_order::reorder(g, c, &mana_order::targets(memory, c.request.source))
    {
        return Some(answer);
    }
    prefer_noncreatures(g, c)
}

// ComputerUtilMana puts creatures and enchanted permanents after ordinary
// sources. A soft preference still permits a necessary color or an exact
// activation, and the engine must prove the replacement payment.
fn prefer_noncreatures(g: &GameState, c: &ManaPaymentContext) -> Option<ManaPaymentResponse> {
    if !c.plan.payable
        || c.plan.mana_ability_steps.is_empty()
        || !c.request.preferences.preserve_sources.is_empty()
    {
        return None;
    }
    let preserve = |id: ObjectId| {
        g.current_has_card_type(id, CardType::Creature)
            || g.battlefield.iter().any(|&a| {
                g.object(a).is_some_and(|o| {
                    o.aura_attach_filter.is_some()
                        && o.attached_to == Some(ironsmith::object::AttachmentTarget::Object(id))
                })
            })
    };
    let uses = |plan: &ManaPaymentPlan| {
        plan.mana_ability_steps
            .iter()
            .filter(|s| preserve(s.source))
            .count()
    };
    let old = uses(&c.plan);
    if old == 0 {
        return None;
    }
    let mut req = c.request.clone();
    req.preferences.preserve_sources = g
        .battlefield
        .iter()
        .copied()
        .filter(|&id| g.current_controller(id) == Some(c.player) && preserve(id))
        .collect();
    req.preferences.normalize();
    let better = plan_first_mana_payment(g, &req).ok()?;
    (better.life_to_pay <= c.plan.life_to_pay && uses(&better) < old).then_some(
        ManaPaymentResponse::Replan {
            preferences: req.preferences,
        },
    )
}
