// SPDX-License-Identifier: GPL-3.0-or-later
//! SpecialCardAi.Intuition. Build the candidate groups out of the controller's
//! revealed search menu. No access to the order or contents of the library.
use super::*;
use ironsmith::{
    ChooseSpec, Effect, Value,
    effects::{DrawCardsEffect, GainLifeEffect, LoseLifeEffect, MoveToZoneEffect},
    resolution::ResolutionProgram,
};
use std::cmp::Reverse;

#[derive(Default)]
struct Traits {
    donate: bool,
    gain: bool,
    lose: bool,
    reanimator: bool,
    grave: bool,
}
pub(super) fn reanimation(o: &Object) -> bool {
    Traits::read(o).reanimator
}
impl Traits {
    fn illusions(&self) -> bool {
        self.gain && self.lose
    }

    fn read(o: &Object) -> Self {
        let mut result = Self::default();
        if let Some(program) = o.spell_effect.as_deref() {
            result.program(program, o, false);
        }
        for a in o.abilities.iter() {
            if let AbilityKind::Triggered(t) = &a.kind {
                result.program(&t.effects, o, true);
            }
        }
        result
    }
    fn program(&mut self, program: &ResolutionProgram, o: &Object, trigger: bool) {
        for e in program.segments.iter().flat_map(|s| &s.default_effects) {
            self.observe(e, o, trigger, 0);
        }
    }
    fn observe(&mut self, e: &Effect, o: &Object, trigger: bool, depth: u8) {
        if depth >= 32 {
            return;
        }
        let e = cards::instruction(e);
        if let Some(x) = e.downcast_ref::<MoveToZoneEffect>()
            && x.zone == Zone::Battlefield
        {
            match x.target.base() {
                ChooseSpec::Object(f)
                    if f.zone == Some(Zone::Graveyard)
                        && f.card_types.contains(&CardType::Creature) =>
                {
                    self.reanimator |= !trigger;
                    self.grave |= trigger
                        && f.name
                            .as_deref()
                            .is_some_and(|n| n.eq_ignore_ascii_case(&o.name));
                }
                ChooseSpec::Source if trigger => self.grave = true,
                _ => {}
            }
        }
        if trigger {
            self.gain |= e
                .downcast_ref::<GainLifeEffect>()
                .and_then(|x| x.amount.constant_integer())
                == Some(20);
            self.lose |= e
                .downcast_ref::<LoseLifeEffect>()
                .and_then(|x| x.amount.constant_integer())
                == Some(20);
        } else {
            self.donate |= donate::transfer(e);
            self.grave |= e.downcast_ref::<DrawCardsEffect>().is_some_and(|x| matches!(x.count.unhinted(),
                Value::Count(f) if f.zone==Some(Zone::Graveyard) && f.name.as_deref().is_some_and(|n|n.eq_ignore_ascii_case(&o.name))));
        }
        e.visit_child_effects(&mut |child| self.observe(child, o, trigger, depth + 1));
    }
}

pub(super) fn select(
    g: &GameState,
    c: &SelectObjectsContext,
    source: ObjectId,
    memory: &mut Memory,
) -> Option<Vec<ObjectId>> {
    let p = c.player;
    let source = g.object(source)?;
    let mut groups: Vec<(&Object, Traits, Vec<ObjectId>)> = Vec::new();
    for item in &c.candidates {
        if !item.legal || g.is_face_down(item.id) {
            continue;
        }
        let Some(o) = g.object(item.id) else { continue };
        if o.owner != p
            || o.zone != Zone::Library
            || o.name.as_str() != item.name
            || o.name == source.name
            || o.is_land()
        {
            continue;
        }
        if let Some((_, _, ids)) = groups.iter_mut().find(|(x, _, _)| x.name == o.name) {
            ids.push(item.id);
        } else {
            groups.push((o, Traits::read(o), vec![item.id]));
        }
    }
    // Forge forms its pile before spending mana. Keep only a redacted
    // observation at that point and supply the candidates once authorized.
    // Cards moved in response must still be present on the live menu.
    let mut before = memory
        .search_origin
        .as_ref()
        .filter(|(id, _)| *id == source.stable_id.object_id())
        .map(|(_, state)| state.as_ref().clone());
    if let Some(state) = &mut before {
        for (_, _, ids) in &groups {
            for &id in ids {
                if let (Some(slot), Some(shown)) = (state.object_mut(id), g.object(id)) {
                    *slot = shown.clone();
                }
            }
        }
    }
    let origin = before.as_ref().unwrap_or(g);
    let hand = origin.players[p.index()]
        .hand
        .iter()
        .filter_map(|&id| origin.object(id))
        .map(|o| (o, Traits::read(o)))
        .collect::<Vec<_>>();
    let in_play = origin.battlefield.iter().any(|&id| {
        !origin.is_face_down(id)
            && !origin.is_phased_out(id)
            && origin.current_controller(id) == Some(p)
            && origin
                .object(id)
                .is_some_and(|o| Traits::read(o).illusions())
    });
    let combo = in_play || opponents(origin, p).any(|o| o.life < 20);
    if combo {
        let illusions = hand.iter().any(|(_, t)| t.illusions());
        let donate = hand.iter().any(|(_, t)| t.donate);
        for (_, t, group) in &groups {
            if group.len() >= 3
                && ((in_play || illusions) && !donate && t.donate
                    || donate && !illusions && t.illusions())
            {
                // Forge returns every copy here. The actual prompt permits three.
                return Some(group[..3].to_vec());
            }
        }
    }
    let reanimator = hand.iter().any(|(_, t)| t.reanimator)
        || groups
            .iter()
            .filter(|(_, t, _)| t.reanimator)
            .map(|(_, _, ids)| ids.len())
            .sum::<usize>()
            >= 3;
    groups.sort_by_key(|(o, _, ids)| Reverse((ids.len(), mana_value(o))));
    let mut grave = vec![];
    let mut ready = vec![];
    let mut other = vec![];
    for (o, t, ids) in groups {
        if ids.len() > 4 || !combo && (t.donate || t.illusions()) {
            continue;
        }
        let in_hand = hand.iter().any(|(x, _)| x.name == o.name);
        if t.grave || reanimator && o.is_creature() {
            grave.extend_from_slice(&ids);
        }
        // Duplicate copies use the same mana test. Preserve the reservation
        // rolls that Forge makes for the additional copies.
        if !in_hand && let Some(cost) = o.mana_cost.as_ref() {
            let payment = ordering::payment(origin, p, ids[0], cost, memory);
            let steps = payment.unwrap_or_else(|| {
                crate::interaction::mana_up(origin, p.index()).min(cost.mana_value() as usize)
            });
            for _ in 0..(ids.len() - 1) * steps {
                memory.percent_roll();
            }
            if payment.is_some() {
                ready.extend(ids);
                continue;
            }
        }
        other.extend(ids);
    }
    if reanimator {
        grave.sort_by_key(|&id| Reverse(g.object(id).map(mana_value)));
    }
    // If none of these pools is sufficient Forge delegates to ChangeZoneAi.
    let mut cards = [grave, ready, other].into_iter().find(|v| v.len() >= 3)?;
    cards.truncate(3);
    Some(cards)
}
