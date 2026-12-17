// SPDX-License-Identifier: GPL-3.0-or-later
//! ComputerUtilMana.getAvailableManaEstimate and GameStateEvaluator.evaluateLand
//! use different estimates for the same ability. Neither is proof of payment.
use super::*;
use ironsmith::{
    ManaSymbol as M,
    effects::{AddManaEffect, AddManaOfAnyColorEffect, AddManaOfAnyOneColorEffect},
};

#[derive(Default)]
pub(super) struct Production {
    pub pips: [i32; 6],
    pub colors: i32,
    pub maximum: i32,
    pub estimate: i32,
    pub paid: i32,
    pub free: bool,
}

impl Production {
    fn symbols(&mut self, mana: &[M]) {
        let mut seen = [false; 6];
        for &symbol in mana {
            let i = match symbol {
                M::White => 0,
                M::Blue => 1,
                M::Black => 2,
                M::Red => 3,
                M::Green => 4,
                M::Colorless => 5,
                _ => continue,
            };
            // Repeated symbols of a single color are represented by
            // Produced plus Amount in the reference.
            if !seen[i] {
                self.pips[i] += 1;
            }
            seen[i] = true;
        }
    }
    pub fn from(o: &Object, f: &cards::Features, tapped: bool) -> Self {
        let mut result = Self::default();
        let mut combo = false;
        let mut any = false;
        for (i, name) in COLORS.iter().enumerate() {
            if f.contains_key(&format!("intrinsic.output.{name}")) {
                result.pips[i] += 1;
                result.maximum = 1;
                if !tapped {
                    result.estimate = 1;
                    result.free = true;
                }
            }
        }
        for ability in o.abilities.iter() {
            if !ability.is_mana_ability() {
                continue;
            }
            let AbilityKind::Activated(act) = &ability.kind else {
                continue;
            };
            let costs = act.mana_cost.costs();
            let price = costs
                .iter()
                .filter_map(|c| c.mana_cost_ref())
                .map(|m| m.mana_value().min(10000) as i32)
                .sum::<i32>();
            let mut generated = 0;
            let mut count = 0;
            // The compiler uses Some([]) for abilities whose output is
            // computed by executing a mana-producing instruction.
            if let Some(mana) = &act.mana_output
                && !mana.is_empty()
            {
                result.symbols(mana);
                generated = mana.len() as i32;
                count = generated;
            } else {
                for e in act
                    .effects
                    .segments
                    .iter()
                    .flat_map(|s| &s.default_effects)
                    .map(cards::instruction)
                {
                    if let Some(add) = e.downcast_ref::<AddManaEffect>() {
                        result.symbols(&add.mana);
                        generated += add.mana.len() as i32;
                        count += add.mana.len() as i32;
                    } else if let Some(add) = e.downcast_ref::<AddManaOfAnyColorEffect>() {
                        let n = add.amount.constant_integer().unwrap_or(1).clamp(0, 10000) as i32;
                        generated += n;
                        if let Some(choices) = &add.available_colors {
                            for &color in choices {
                                result.symbols(&[M::from_color(color)]);
                            }
                            // Java counts the "Combo" marker and each listed color.
                            combo = true;
                            count += n * (1 + choices.len() as i32);
                        } else {
                            any = true;
                            count += n;
                        }
                    } else if let Some(add) = e.downcast_ref::<AddManaOfAnyOneColorEffect>() {
                        let n = add.amount.constant_integer().unwrap_or(1).clamp(0, 10000) as i32;
                        any = true;
                        generated += n;
                        count += n;
                    }
                }
                if generated == 0 {
                    generated = 1;
                    count = 1;
                }
            }
            result.maximum = result.maximum.max(generated - price);
            if tapped && costs.iter().any(|c| c.requires_tap()) {
                continue;
            }
            // getAvailableManaEstimate subtracts CostPartMana.convertAmount()
            // (one cost part), whereas getMaxManaProduced above subtracts
            // its mana value. The engine still validates the full payment.
            let activation = i32::from(price > 0);
            let net = count - activation;
            if activation > 0 {
                result.paid += net;
            } else {
                result.free = true;
            }
            result.estimate = result.estimate.max(net);
        }
        result.colors = (result.pips.iter().filter(|&&n| n > 0).count() as i32 + i32::from(combo))
            .max(if any { 5 } else { 0 });
        result
    }
}

pub(super) fn land_trigger(t: &ironsmith::ability::TriggeredAbility) -> bool {
    use ironsmith_core::trigger_model::TriggerKind;
    let Some(model) = t.trigger.compiled_model() else {
        return false;
    };
    let filter = match &model.kind {
        TriggerKind::ZoneChange(z) if !z.this && z.to == Some(Zone::Battlefield) => {
            z.filter.as_ref()
        }
        TriggerKind::EntersBattlefield { filter, .. } => Some(filter),
        _ => return false,
    };
    filter.is_none_or(|f| {
        !f.excluded_card_types.contains(&CardType::Land)
            && (f.card_types.is_empty() || f.card_types.contains(&CardType::Land))
            && (f.all_card_types.is_empty() || f.all_card_types.contains(&CardType::Land))
    })
}

/// getAvailableManaSources skips the drawback check for Pristine Talisman
/// and Zhur-Taa Druid by name. A rider that only gains its controller life
/// is recognized as benign instead; Zhur-Taa Druid's damage is a separate
/// trigger and never a rider.
pub(super) fn benign_rider(e: &ironsmith::Effect) -> bool {
    use ironsmith::effects::GainLifeEffect;
    cards::instruction(e)
        .downcast_ref::<GainLifeEffect>()
        .is_some_and(|gain| {
            matches!(
                gain.player.base(),
                ironsmith::ChooseSpec::Player(ironsmith::PlayerFilter::You)
                    | ironsmith::ChooseSpec::SourceController
            )
        })
}

/// Cavern of Souls: a mana ability whose mana, spent on a creature spell of
/// the source's chosen type, makes that spell uncounterable (AddsNoCounter).
pub(super) fn uncounterable_mana(act: &ironsmith::ability::ActivatedAbility) -> bool {
    act.mana_usage_restrictions.iter().any(|r| {
        matches!(
            r,
            ironsmith::ability::ManaUsageRestriction::CastSpell {
                subtype_requirement: Some(
                    ironsmith_core::ManaUsageSubtypeRequirement::ChosenTypeOfSource
                ),
                grant_uncounterable: true,
                ..
            }
        )
    })
}

fn uncounterable_ability(g: &GameState, source: ObjectId, index: usize) -> bool {
    g.current_ability(source, index)
        .is_some_and(|a| matches!(&a.kind, AbilityKind::Activated(act) if uncounterable_mana(act)))
}

/// The Cavern of Souls exception of chooseManaAbility: a source with such
/// an ability, paying for a spell of its chosen type. Generic mana comes
/// from the first untapped uncounterable ability among the candidates.
pub(super) fn chosen_type_payment(
    g: &GameState,
    source: ObjectId,
    host: ObjectId,
    candidates: impl IntoIterator<Item = (ObjectId, usize)>,
) -> Option<(ObjectId, usize)> {
    let chosen = g.chosen_creature_type(source)?;
    let has = g
        .current_abilities(source)?
        .iter()
        .any(|a| matches!(&a.kind, AbilityKind::Activated(act) if uncounterable_mana(act)));
    if !has || !g.calculated_subtypes(host).contains(&chosen) {
        return None;
    }
    candidates
        .into_iter()
        .find(|&(id, index)| !g.is_tapped(id) && uncounterable_ability(g, id, index))
}

/// A chosen-type spend restriction the spell does not meet. The engine's
/// activation inventory lists such mana, while its planner refuses it.
pub(super) fn chosen_type_mismatch(
    g: &GameState,
    source: ObjectId,
    act: &ironsmith::ability::ActivatedAbility,
    host: ObjectId,
) -> bool {
    act.mana_usage_restrictions.iter().any(|r| {
        matches!(
            r,
            ironsmith::ability::ManaUsageRestriction::CastSpell {
                subtype_requirement: Some(
                    ironsmith_core::ManaUsageSubtypeRequirement::ChosenTypeOfSource
                ),
                ..
            }
        )
    }) && !g
        .chosen_creature_type(source)
        .is_some_and(|t| g.calculated_subtypes(host).contains(&t))
}
