// SPDX-License-Identifier: GPL-3.0-or-later
//! Reconstruct a multiset of possible library cards from the registered
//! list. A face-down card can leave an extra copy in the estimate.
use super::*;
use ironsmith::{cards::CardDefinition, object::ObjectKind};
use std::{collections::BTreeMap, sync::Arc};

impl Memory {
    pub(crate) fn register_deck(&mut self, deck: &[CardDefinition]) {
        self.low_curve = lotus::low_curve(deck);
        self.creature_scores = library::Creatures::registered(deck);
        self.registered_deck = (!deck.is_empty()).then(||{
            let mut list=deck.to_vec();
            if list.iter().any(|d| d.abilities.iter().any(|a|
                matches!(&a.kind,AbilityKind::Activated(act) if survival::matches(act)||charge::matches(act)))) {
                list.sort_by(|a,b|a.name().cmp(b.name()));
            }
            Arc::from(list)
        });
    }
}

pub(super) fn remaining<'a>(
    g: &GameState,
    p: PlayerId,
    deck: &'a [CardDefinition],
) -> impl Iterator<Item = &'a CardDefinition> + use<'a> {
    let me = &g.players[p.index()];
    let mut known = BTreeMap::<String, usize>::new();
    for id in me
        .hand
        .iter()
        .chain(&me.graveyard)
        .chain(&g.battlefield)
        .chain(&g.exile)
        .chain(&g.command_zone)
        .copied()
        .chain(
            g.stack
                .iter()
                .filter(|s| s.ability_id.is_none())
                .map(|s| s.object_id),
        )
    {
        if !g.is_face_down(id)
            && let Some(o) = g.object(id)
            && o.owner == p
            && o.kind != ObjectKind::Token
        {
            *known.entry(o.name.to_string()).or_default() += 1;
        }
    }
    deck.iter().filter(move |d| {
        if let Some(n) = known.get_mut(d.name())
            && *n > 0
        {
            *n -= 1;
            return false;
        }
        true
    })
}
