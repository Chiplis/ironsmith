// SPDX-License-Identifier: GPL-3.0-or-later
//! SpecialCardAi.SurvivalOfTheFittest. Before the search, infer the
//! remaining creatures from a deck list and visible cards. Never query
//! the order or identity of objects in a hidden library.
use super::*;
use ironsmith::{PlayerFilter, ability::ActivatedAbility, effects::SearchLibraryEffect};
use std::cmp::Reverse;

pub(super) fn matches(a: &ActivatedAbility) -> bool {
    let costs = a.mana_cost.costs();
    costs
        .iter()
        .any(|c|matches!(c.compiled_model(),Some(ironsmith_core::Cost::Discard{count:1,card_types}) if card_types.as_slice()==[CardType::Creature])
            || c.discard_details()==Some((1,Some(CardType::Creature)))
            || c.effect_ref().and_then(|e|cards::instruction(e).downcast_ref::<ironsmith::effects::DiscardEffect>())
                .is_some_and(|d|d.count.constant_integer()==Some(1)&&d.card_filter.as_ref().is_some_and(|f|f.card_types.as_slice()==[CardType::Creature])))
        && !costs.iter().any(|c| c.requires_tap())
        && a.effects
            .segments
            .iter()
            .flat_map(|s| &s.default_effects)
            .any(|e| {
                cards::instruction(e)
                    .downcast_ref::<SearchLibraryEffect>()
                    .is_some_and(|s| {
                        s.destination == Zone::Hand
                            && s.player == PlayerFilter::You
                            && s.filter.card_types.as_slice() == [CardType::Creature]
                    })
            })
}

pub(super) fn source(g: &GameState, source: ObjectId) -> bool {
    !g.is_face_down(source)
        && g.object(source).is_some_and(|o| {
            o.abilities
                .iter()
                .any(|a| matches!(&a.kind,AbilityKind::Activated(act) if matches(act)))
        })
}

fn mana(g: &GameState, p: PlayerId) -> i32 {
    let lands = g
        .battlefield
        .iter()
        .filter(|&&id| {
            g.current_controller(id) == Some(p)
                && (land_removal::produces(g, id)
                    || g.current_abilities(id)
                        .is_some_and(|a| a.iter().any(|a| a.is_mana_ability())))
        })
        .count();
    let next = g.players[p.index()]
        .hand
        .iter()
        .any(|&id| land_removal::produces(g, id));
    lands as i32 + i32::from(next)
}

// ComputerUtilMana.getAvailableManaSources(checkPlayable=false) includes
// sources in hand and tapped permanents. The separate quantity estimate
// counts at most one additional land. Project this only in the private view.
fn ready(g: &GameState, p: PlayerId) -> GameState {
    let mut view = simulation::observation(g, p);
    for &id in &g.players[p.index()].hand {
        if land_removal::produces(g, id)
            || g.object(id)
                .is_some_and(|o| o.abilities.iter().any(|a| a.is_mana_ability()))
        {
            view.move_object_by_effect(id, Zone::Battlefield);
        }
    }
    for &id in &g.battlefield {
        if g.current_controller(id) == Some(p)
            && g.is_tapped(id)
            && !g.object_has_static_ability_id(id, Key::DoesntUntap)
        {
            view.untap(id);
        }
    }
    view
}

fn best(
    g: &GameState,
    p: PlayerId,
    ids: &[ObjectId],
    available: i32,
    memory: &mut Memory,
) -> Option<ObjectId> {
    let mut values = ids.iter().copied().filter_map(|id| {
        let o = g.object(id)?;
        let cost = o.mana_cost.as_deref()?;
        let playable = ordering::payment(g, p, id, cost, memory).is_some();
        let mv = mana_value(o);
        (playable || mv >= available).then_some((id, playable, mv))
    });
    values
        .by_ref()
        .min_by_key(|&(_, playable, mv)| Reverse((playable, mv)))
        .map(|(id, _, _)| id)
}

fn discard(g: &GameState, p: PlayerId, memory: &mut Memory) -> Option<ObjectId> {
    let me = &g.players[p.index()];
    if me.library.is_empty() {
        return None;
    }
    let hand: Vec<_> = me
        .hand
        .iter()
        .filter_map(|&id| {
            let card = g.object(id)?;
            card.is_creature().then_some((id, mana_value(card)))
        })
        .collect();
    if hand.is_empty() {
        return None;
    }
    let deck = memory.registered_deck.clone()?;
    let mut view = ready(g, p);
    let mut remaining = vec![];
    let mut reanimate = 0;
    for def in deck::remaining(g, p, &deck) {
        if def.card.card_types.contains(&CardType::Creature) {
            remaining.push(view.create_object_from_definition(def, p, Zone::Library));
        } else if intuition::reanimation(&cards::face(def)) {
            reanimate += 1;
        }
    }
    let n = mana(g, p);
    let preferred = best(&view, p, &remaining, n, memory)?;
    let cost = mana_value(view.object(preferred)?);
    let above = hand
        .iter()
        .copied()
        .filter(|&(_, mv)| mv > n)
        .min_by_key(|&(_, mv)| Reverse(mv));
    if let Some((id, mv)) = above {
        if mv - n >= 3 || (mv < cost && cost >= 3) {
            return Some(id);
        }
    } else if let Some(&(id, _)) = hand
        .iter()
        .filter(|&&(_, mv)| mv < n)
        .min_by_key(|&&(_, mv)| mv)
        && body(&view, preferred).value > body(g, id).value
    {
        return Some(id);
    }
    if reanimate >= 3
        || me
            .hand
            .iter()
            .any(|&id| g.object(id).is_some_and(intuition::reanimation))
    {
        return hand
            .into_iter()
            .min_by_key(|&(_, mv)| Reverse(mv))
            .map(|(id, _)| id);
    }
    None
}

// SpecialCardAi.VolrathsShapeshifter. The original permanent retains
// the full-text substitution instruction even after taking on new text.
pub(super) fn shapeshift(
    g: &GameState,
    p: PlayerId,
    source: ObjectId,
    act: &ActivatedAbility,
    plan: &mut Plan,
    memory: &mut Memory,
) -> Option<i32> {
    if plan.primary != Role::Discard
        || !g
            .object(source)?
            .has_static_ability_id(Key::SourceHasFullTextOfTopGraveyardCard)
    {
        return None;
    }
    let mut effects = act.effects.segments.iter().flat_map(|s| &s.default_effects);
    let discard =
        cards::instruction(effects.next()?).downcast_ref::<ironsmith::effects::DiscardEffect>()?;
    if effects.next().is_some()
        || discard.player != PlayerFilter::You
        || discard.count.constant_integer() != Some(1)
    {
        return None;
    }
    if matches!(g.turn.phase, Phase::Beginning | Phase::FirstMain) {
        return Some(0);
    }
    let me = &g.players[p.index()];
    let candidates: Vec<_> = me
        .hand
        .iter()
        .copied()
        .filter(|&id| g.object(id).is_some_and(|o| o.is_creature()))
        .collect();
    let Some(id) = candidates
        .iter()
        .copied()
        .min_by_key(|&id| Reverse(body(g, id).value))
    else {
        return Some(0);
    };
    if let Some(&top) = me.graveyard.last()
        && g.object(top).is_some_and(|o| o.is_creature())
        && body(g, id).value <= body(g, top).value.saturating_add(80)
    {
        return Some(0);
    }
    if candidates.len() == 1
        && g.object(id)?
            .mana_cost
            .as_deref()
            .is_some_and(|cost| ordering::payment(g, p, id, cost, memory).is_some())
    {
        return Some(0);
    }
    plan.discard = Some(id);
    Some(600)
}

pub(super) fn activate(
    g: &GameState,
    p: PlayerId,
    act: &ActivatedAbility,
    plan: &mut Plan,
    memory: &mut Memory,
) -> Option<i32> {
    if !matches(act) {
        return None;
    }
    plan.strategy = special::Sequence::Survival;
    if g.turn.step != Some(Step::End)
        || g.next_player_in_game_after(g.turn.active_player) != Some(p)
    {
        return Some(0);
    }
    plan.discard = discard(g, p, memory);
    Some(if plan.discard.is_some() { 600 } else { 0 })
}

pub(super) fn select(
    g: &GameState,
    c: &SelectObjectsContext,
    memory: &mut Memory,
) -> Option<ObjectId> {
    let p = c.player;
    let mut candidates = vec![];
    for item in &c.candidates {
        let id = item.id;
        if item.legal
            && !g.is_face_down(id)
            && let Some(o) = g.object(id)
            && o.owner == p
            && o.name.as_str() == item.name
            && o.is_creature()
        {
            if o.zone == Zone::Library && c.private_search {
                candidates.push(id);
            }
        }
    }
    if candidates.is_empty() {
        return None;
    }
    let mut view = ready(g, p);
    for &id in &candidates {
        if let (Some(o), Some(shown)) = (view.object_mut(id), g.object(id)) {
            *o = shown.clone();
        }
    }
    best(&view, p, &candidates, mana(g, p), memory)
}
