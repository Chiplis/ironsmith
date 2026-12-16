// SPDX-License-Identifier: GPL-3.0-or-later
//! SpecialCardAi.NykthosShrineToNyx and ChooseColorAi.
use super::*;
use ironsmith::{
    Color, ManaCost, Value,
    ability::ActivatedAbility,
    costs::PaymentReason,
    mana_payment::{ManaPaymentRequest, manual_mana_abilities},
};

pub(super) fn matches(act: &ActivatedAbility) -> bool {
    let mut effects = act.effects.segments.iter().flat_map(|s| &s.default_effects);
    let (Some(choose), Some(add), None) = (effects.next(), effects.next(), effects.next()) else {
        return false;
    };
    cards::instruction(choose)
        .downcast_ref::<ironsmith::effects::ChooseColorEffect>()
        .is_some()
        && cards::instruction(add)
            .downcast_ref::<ironsmith::effects::AddManaOfChosenColorEffect>()
            .is_some_and(|a| matches!(a.amount.unhinted(), Value::DevotionToChosenColor(_)))
}

// CardFactoryUtil counts colored permanents once per color, even when
// the permanent contributes more than one symbol toward devotion.
fn prominent(g: &GameState, p: PlayerId, options: &[Color]) -> Option<Color> {
    let mut count = [0u32; 5];
    for &id in &g.battlefield {
        if g.current_controller(id) != Some(p) || g.is_phased_out(id) {
            continue;
        }
        if let Some(colors) = g.current_colors(id) {
            for (n, color) in count.iter_mut().zip(Color::ALL) {
                *n += u32::from(colors.contains(color));
            }
        }
    }
    Color::ALL
        .into_iter()
        .zip(count)
        .filter(|(c, _)| options.contains(c))
        .min_by_key(|(_, n)| std::cmp::Reverse(*n))
        .map(|(c, _)| c)
}

pub(super) fn color(g: &GameState, c: &ColorsContext) -> Option<Color> {
    let abilities = g.current_abilities(c.source?)?;
    if c.count != 1
        || !abilities
            .iter()
            .any(|a| matches!(&a.kind,AbilityKind::Activated(act) if matches(act)))
    {
        return None;
    }
    prominent(
        g,
        c.player,
        c.available_colors.as_deref().unwrap_or(&Color::ALL),
    )
}

pub(super) fn activate(
    g: &GameState,
    p: PlayerId,
    source: ObjectId,
    act: &ActivatedAbility,
    memory: &mut Memory,
) -> bool {
    if g.turn.active_player != p || !matches!(g.turn.phase, Phase::NextMain | Phase::Ending) {
        return false;
    }
    let Some(color) = prominent(g, p, &Color::ALL) else {
        return false;
    };
    let devotion = g.devotion_to_color(p, color);
    let costs = act.mana_cost.costs();
    let price = costs
        .iter()
        .map(|c| {
            c.mana_cost_ref().map_or(0, |m| m.mana_value() as usize) + usize::from(c.requires_tap())
        })
        .sum::<usize>();
    if devotion <= price {
        return false;
    }
    let request = ManaPaymentRequest::new(
        p,
        source,
        PaymentReason::ActivateAbility,
        ManaCost::from_generic(1),
    );
    let mut available = std::collections::BTreeSet::new();
    let mut palette = [false; 6];
    for (id, _) in manual_mana_abilities(g, &request) {
        if g.is_tapped(id) || !available.insert(id) {
            continue;
        }
        if let Some(o) = g.object(id) {
            for (has, can_make) in palette.iter_mut().zip(outputs(&cards::features(o))) {
                *has |= can_make;
            }
        }
    }
    let budget = devotion + available.len() - price;
    let worthwhile = |cost: &ManaCost| {
        if cost.mana_value() as usize > budget || (cost.mana_value() == 0 && !cost.has_x()) {
            return false;
        }
        let has = |c| {
            Color::ALL
                .iter()
                .position(|&k| k == c)
                .is_some_and(|i| palette[i])
        };
        // Forge admits the entire cost when any colored shard matches
        // the prominent color. Actual payment is still proven separately.
        cost.pips()
            .iter()
            .flatten()
            .any(|s| s.unit_color() == Some(color))
            || cost
                .pips()
                .iter()
                .all(|pip| pip.iter().any(|s| s.unit_color().is_none_or(has)))
    };
    for &id in g.players[p.index()]
        .hand
        .iter()
        .chain(g.battlefield.iter())
        .chain(g.command_zone.iter())
    {
        let Some(o) = g.object(id) else { continue };
        if source == id || g.controller_of(o) != p || g.is_face_down(id) || g.is_phased_out(id) {
            continue;
        }
        if o.zone != Zone::Battlefield
            && !o.is_land()
            && (o.zone != Zone::Command || g.is_commander_object(id))
        {
            let mut methods = vec![ironsmith::CastingMethod::Normal];
            methods.extend(
                o.alternative_casts
                    .iter()
                    .enumerate()
                    .filter(|(_, alt)| alt.cast_from_zone() == o.zone)
                    .map(|(i, _)| ironsmith::CastingMethod::Alternative(i)),
            );
            for method in methods {
                let cost = match method {
                    ironsmith::CastingMethod::Alternative(i) => o.alternative_casts[i]
                        .mana_cost()
                        .or(o.mana_cost.as_deref()),
                    _ => o.mana_cost.as_deref(),
                };
                if cost.is_some_and(worthwhile) && spell::cast(g, p, id, o, &method, memory).0 > 0 {
                    return true;
                }
            }
        }
        if let Some(abilities) = g.current_abilities(id) {
            for ability in abilities.iter() {
                let AbilityKind::Activated(a) = &ability.kind else {
                    continue;
                };
                if !ability.functions_in(&o.zone)
                    || matches(a)
                    || a.is_mana_ability()
                    || !a
                        .mana_cost
                        .costs()
                        .iter()
                        .any(|c| c.mana_cost_ref().is_some_and(worthwhile))
                {
                    continue;
                }
                if spell::program_score(g, p, id, &a.effects, false, Some(a), memory).0 > 0 {
                    return true;
                }
            }
        }
    }
    false
}
