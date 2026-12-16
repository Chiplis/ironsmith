// SPDX-License-Identifier: GPL-3.0-or-later
//! EarthbendAi and ComputerUtilCard.getBestLandToAnimate.
use super::*;
use ironsmith::{Subtype, Supertype, object::AttachmentTarget};
use std::cmp::Reverse;

fn reusable(g: &GameState, p: PlayerId, id: ObjectId) -> bool {
    let Some(o) = g.object(id) else { return false };
    let current = g.current_abilities(id);
    current.as_deref().unwrap_or(&o.abilities).iter().any(|a| {
        let AbilityKind::Activated(a) = &a.kind else {
            return false;
        };
        a.mana_cost
            .costs()
            .iter()
            .any(|cost| cost.is_sacrifice_self())
            && ironsmith::cost::can_pay_cost(g, id, p, &a.mana_cost).is_ok()
    })
}

pub(super) fn target(g: &GameState, p: PlayerId, legal: &[Target]) -> Option<ObjectId> {
    let lands: Vec<_> = g
        .battlefield
        .iter()
        .copied()
        .filter(|&id| {
            legal.contains(&Target::Object(id))
                && !g.is_phased_out(id)
                && g.current_controller(id) == Some(p)
                && g.calculated_card_types(id).contains(&CardType::Land)
        })
        .collect();
    let fetch: Vec<_> = lands
        .iter()
        .copied()
        .filter(|&id| reusable(g, p, id))
        .collect();
    let pool = if fetch.is_empty() { lands } else { fetch };
    let rating = |id| {
        let enchanted = g
            .battlefield
            .iter()
            .filter(|&&aura| {
                !g.is_phased_out(aura)
                    && g.object(aura)
                        .is_some_and(|o| o.attached_to == Some(AttachmentTarget::Object(id)))
                    && g.calculated_subtypes(aura).contains(&Subtype::Aura)
            })
            .count() as i32;
        let score = 2 * i32::from(!g.is_tapped(id))
            + 2 * i32::from(g.current_has_supertype(id, Supertype::Basic))
            - 4 * i32::from(g.calculated_card_types(id).contains(&CardType::Creature))
            - 5 * enchanted;
        let name = |i| g.object(i).map(|o| &o.name);
        let copies = pool
            .iter()
            .filter(|&&other| name(other) == name(id))
            .count();
        Reverse((score, copies))
    };
    pool.iter().copied().min_by_key(|&id| rating(id))
}
