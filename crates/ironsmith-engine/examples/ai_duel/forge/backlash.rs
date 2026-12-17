// SPDX-License-Identifier: GPL-3.0-or-later
//! Conditional damage and damage reflection from SpecialCardAi.
use super::*;
use ironsmith::{
    ChooseSpec, Effect, Value,
    effects::{ConditionalEffect, DealDamageEffect, GainLifeEffect, SequenceEffect},
    object::AttachmentTarget,
};
use ironsmith_core::trigger_model::TriggerKind;
use std::cmp::Reverse;

// Identify the attachment from the damage event and the amount passed
// through to that event's source. The three combo pieces are the exact
// named exceptions in SpecialCardAi.GuiltyConscience, recognized by
// their compiled damage-reflection triggers.
pub(super) fn reflected(o: &Object) -> bool {
    o.aura_attach_filter.is_some()
        && o.abilities.iter().any(|a| {
            let AbilityKind::Triggered(t) = &a.kind else {
                return false;
            };
            t.trigger
                .compiled_model()
                .is_some_and(|model| matches!(&model.kind, TriggerKind::DealsDamage { .. }))
                && t.effects
                    .segments
                    .iter()
                    .flat_map(|s| &s.default_effects)
                    .any(|e| {
                        cards::instruction(e)
                            .downcast_ref::<DealDamageEffect>()
                            .is_some_and(|d| {
                                matches!(
                                    d.amount.unhinted(),
                                    Value::EventValue(ironsmith_core::EventValueSpec::Amount)
                                ) && matches!(d.target.base(), ChooseSpec::Tagged(_))
                            })
                    })
        })
}
pub(super) fn aura(g: &GameState, p: PlayerId, legal: &[Target]) -> Option<ObjectId> {
    let mut best = None;
    for &id in &g.battlefield {
        if !legal.contains(&Target::Object(id)) {
            continue;
        }
        let Some(o) = g.object(id) else { continue };
        let owner = g.controller_of(o);
        // GuiltyConscience names Stuffy Doll, Boros Reckoner and Spitemare.
        if owner == p && spell::reflects(o) {
            return Some(id);
        }
        if !g.are_opponents(p, owner) {
            continue;
        }
        let b = body(g, id);
        if !b.protected
            && b.power >= b.life
            && !g.battlefield.iter().any(|&i| {
                g.object(i).is_some_and(|other| {
                    other.attached_to == Some(AttachmentTarget::Object(id)) && reflected(other)
                })
            })
            && best.is_none_or(|(score, _)| score < b.value)
        {
            best = Some((b.value, id));
        }
    }
    best.map(|(_, id)| id)
}
fn drain(branch: &[Effect], amount: i64) -> bool {
    let pair = if let [e] = branch
        && let Some(s) = e.downcast_ref::<SequenceEffect>()
    {
        s.effects.as_slice()
    } else {
        branch
    };
    let [a, b] = pair else { return false };
    cards::instruction(a)
        .downcast_ref::<DealDamageEffect>()
        .is_some_and(|d| {
            matches!(d.target.base(), ChooseSpec::Tagged(_))
                && d.amount.constant_integer() == Some(amount)
        })
        && cards::instruction(b)
            .downcast_ref::<GainLifeEffect>()
            .is_some_and(|x| x.amount.constant_integer() == Some(amount))
}
pub(super) fn conditional(e: &Effect) -> bool {
    let Some(branch) = e.downcast_ref::<ConditionalEffect>() else {
        return false;
    };
    let history = |condition: &ironsmith::effect::Condition| {
        matches!(
            condition,
            ironsmith::effect::Condition::ValueComparison {
                left: Value::DamageHistory(_),
                ..
            }
        )
    };
    let damaged = match &branch.condition {
        ironsmith::effect::Condition::And(a, b) => history(a) || history(b),
        condition => history(condition),
    };
    damaged && drain(&branch.if_true, 3) && drain(&branch.if_false, 1)
}
// GrislySigil.consider starts with all opposing candidates. Its
// lethal-damage check adds qualifying cards back to the same set.
pub(super) fn damage(g: &GameState, p: PlayerId, legal: &[Target]) -> Option<ObjectId> {
    let enemies: Vec<_> = g
        .battlefield
        .iter()
        .copied()
        .filter(|&id| {
            legal.contains(&Target::Object(id))
                && g.current_controller(id)
                    .is_some_and(|q| g.are_opponents(p, q))
        })
        .collect();
    if enemies
        .iter()
        .all(|&id| g.calculated_card_types(id).contains(&CardType::Creature))
    {
        enemies
            .into_iter()
            .min_by_key(|&id| Reverse(body(g, id).value))
    } else {
        enemies.into_iter().max_by_key(|&id| {
            let auras: i32 = g
                .battlefield
                .iter()
                .filter_map(|&a| g.object(a))
                .filter(|o| {
                    o.aura_attach_filter.is_some()
                        && o.attached_to == Some(AttachmentTarget::Object(id))
                        && Some(g.controller_of(o)) == g.current_controller(id)
                })
                .map(|a| mana_value(a) + 1)
                .sum();
            g.object(id).map_or(0, mana_value) + auras
        })
    }
}
