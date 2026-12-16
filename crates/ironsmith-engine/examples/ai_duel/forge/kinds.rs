// SPDX-License-Identifier: GPL-3.0-or-later
//! ComputerUtil.chooseSomeType for card and land types.
use super::*;
use ironsmith::{Subtype, ability::ProtectionFrom};
use std::cmp::Reverse;

const BASICS: [Subtype; 5] = [
    Subtype::Plains,
    Subtype::Island,
    Subtype::Swamp,
    Subtype::Mountain,
    Subtype::Forest,
];

pub(super) fn string_hash(name: &str) -> u32 {
    name.encode_utf16()
        .fold(0u32, |h, ch| h.wrapping_mul(31).wrapping_add(u32::from(ch)))
}

pub(super) fn bucket(name: &str, capacity: usize) -> usize {
    let hash = string_hash(name);
    (hash ^ (hash >> 16)) as usize & (capacity - 1)
}

fn own_cards(
    g: &GameState,
    p: PlayerId,
    m: &Memory,
    mut count: impl FnMut(&[CardType], &[Subtype], bool),
) {
    // Include registered cards once and apply current characteristics to
    // visible permanents. The order of the library is never inspected.
    let me = &g.players[p.index()];
    for id in g
        .battlefield
        .iter()
        .chain(&me.hand)
        .chain(&me.graveyard)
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
        let Some(o) = g.object(id) else { continue };
        if g.is_face_down(id) {
            continue;
        }
        if o.zone == Zone::Battlefield {
            if g.controller_of(o) == p {
                count(
                    &g.calculated_card_types(id),
                    &g.calculated_subtypes(id),
                    true,
                );
            }
        } else if o.owner == p {
            count(&o.card_types, &o.subtypes, o.zone == Zone::Hand);
        }
    }
    if let Some(deck) = m.registered_deck.as_deref() {
        for def in deck::remaining(g, p, deck) {
            count(&def.card.card_types, &def.card.subtypes, false);
        }
    }
}

fn needed(g: &GameState, p: PlayerId, m: &Memory) -> Option<Subtype> {
    let mut have = [0; 5];
    own_cards(g, p, m, |_, types, visible| {
        for (i, t) in BASICS.iter().enumerate() {
            if types.contains(t) {
                have[i] = have[i].max(if visible { 2 } else { 1 });
            }
        }
    });
    // The Java loop retains the last match in the basic-type HashSet.
    (0..5)
        .filter(|&i| have[i] > 0)
        .max_by_key(|&i| (Reverse(have[i]), bucket(&BASICS[i].to_string(), 16)))
        .map(|i| BASICS[i])
}

pub(super) fn option(g: &GameState, c: &SelectOptionsContext, m: &mut Memory) -> Option<usize> {
    if c.max != 1 || c.options.is_empty() || c.options.iter().any(|o| o.object_id.is_some()) {
        return None;
    }
    let src = c.source.and_then(|s| g.object(s));
    let p = c.player;
    let has = |key| src.is_some_and(|o| o.has_static_ability_id(key));
    let lookup = |name: &str| {
        c.options
            .iter()
            .find(|o| o.legal && o.description.eq_ignore_ascii_case(name))
            .map(|o| o.index)
    };
    let desc = c.description.as_str();
    if has(Key::ChooseBasicLandTypeAsEnters)
        || has(Key::ChooseLandTypeAsEnters)
        || matches!(desc, "Choose a basic land type" | "Choose a land type")
    {
        if src.is_some_and(|obj|obj.abilities.iter().any(|a|matches!(&a.kind,AbilityKind::Static(s) if matches!(s.compiled_model().map(|m|&m.payload),Some(ironsmith_core::StaticAbilityPayload::AddChosenBasicLandType{filter,..}) if !filter.source))))
            && let Some(t) = needed(g, p, m)
            && let Some(idx) = lookup(&t.to_string())
        {
            return Some(idx);
        }
        if has(Key::AttachedChosenLandwalkGrant)
            && let Some(q) = multiplayer::preferred(g, p, false, m)
        {
            // ChosenLandwalk keeps the first legal type of the last matching land.
            for &id in g.battlefield.iter().rev() {
                if g.current_controller(id) != Some(q)
                    || !g.calculated_card_types(id).contains(&CardType::Land)
                {
                    continue;
                }
                if let Some(i) = g
                    .calculated_subtypes(id)
                    .iter()
                    .filter(|s| s.is_land_subtype())
                    .find_map(|s| lookup(&s.to_string()))
                {
                    return Some(i);
                }
            }
        }
        return lookup("Island");
    }
    let untap = g.turn.step == Some(Step::Untap)
        && (desc == "Choose the card type of permanents you untap this step"
            || has(Key::UntapStepChosenCardTypeOnly));
    let mut protect = false;
    let mut reduce = false;
    if let Some(src) = src {
        for ability in src.abilities.iter() {
            if let AbilityKind::Static(s) = &ability.kind {
                protect |= matches!(s.compiled_model().map(|m|&m.payload),Some(ironsmith_core::StaticAbilityPayload::PlayerProtectionFrom{source_filter,..}) if source_filter.chosen_card_type);
                reduce |= s
                    .cost_reduction()
                    .is_some_and(|r| r.filter.chosen_card_type || r.filter.chosen_creature_type);
                if let Some(a) = s.granted_inline_ability()
                    && let AbilityKind::Static(grant) = &a.kind
                {
                    protect |= matches!(grant.protection_from(),Some(ProtectionFrom::Permanents(filter)) if filter.chosen_card_type);
                }
            }
        }
    }
    if !untap
        && !protect
        && !reduce
        && !matches!(desc, "Choose a card type" | "Choose a permanent type")
    {
        return None;
    }
    let mut choices = vec![];
    for o in c.options.iter().filter(|o| o.legal) {
        let kind = *CardType::ALL
            .iter()
            .find(|t| o.description.eq_ignore_ascii_case(t.name()))?;
        choices.push((kind, o.index, 0usize));
    }
    if choices.is_empty() {
        return None;
    }
    if untap {
        for &id in &g.battlefield {
            if !g.is_tapped(id) || g.current_controller(id) != Some(p) {
                continue;
            }
            let types = g.calculated_card_types(id);
            for (kind, _, score) in &mut choices {
                if types.contains(kind) {
                    *score += if *kind == CardType::Creature { 3 } else { 2 };
                }
            }
        }
        if let Some(&(_, index, _)) = choices
            .iter()
            .filter(|x| x.2 > 0)
            .min_by_key(|x| Reverse(x.2))
        {
            return Some(index);
        }
    } else if protect || reduce {
        let mut count = |types: &[CardType]| {
            for (kind, _, score) in &mut choices {
                if types.contains(kind)
                    && *kind != CardType::Land
                    && (!protect || matches!(kind, CardType::Creature | CardType::Planeswalker))
                {
                    *score += 1;
                }
            }
        };
        if protect {
            for &id in &g.battlefield {
                if g.current_controller(id)
                    .is_some_and(|q| g.are_opponents(p, q))
                {
                    count(&g.calculated_card_types(id));
                }
            }
        } else {
            own_cards(g, p, m, |types, _, _| count(types));
        }
        // Java hashes the capitalized core type names for equal counts.
        if let Some(&(_, index, _)) = choices
            .iter()
            .filter(|x| x.2 > 0)
            .min_by_key(|x| (Reverse(x.2), bucket(&format!("{:?}", x.0), 16)))
        {
            return Some(index);
        }
        if protect {
            return lookup("Creature");
        }
    }
    Some(choices[m.roll(choices.len() as u64) as usize].1)
}
