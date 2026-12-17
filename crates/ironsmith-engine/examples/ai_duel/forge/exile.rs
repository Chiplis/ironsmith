// SPDX-License-Identifier: GPL-3.0-or-later
//! Optional targeted exile from SpecialCardAi. Select only from the actual
//! menu at announcement, and use public zones for the earlier may prompt.
use super::*;
use ironsmith::Supertype;
use std::cmp::Reverse;

// ComputerUtilCard.getWorstLand.
pub(super) fn worst_land(g: &GameState, lands: &[ObjectId]) -> Option<ObjectId> {
    lands.iter().copied().min_by_key(|&id| {
        let mut score = 2 * i32::from(g.is_tapped(id))
            + i32::from(g.current_has_supertype(id, Supertype::Basic))
            - 4 * i32::from(g.calculated_card_types(id).contains(&CardType::Creature));
        for &a in &g.battlefield {
            if let Some(aura) = g.object(a)
                && aura.aura_attach_filter.is_some()
                && aura.attached_to == Some(ironsmith::object::AttachmentTarget::Object(id))
            {
                score += if g
                    .current_controller(id)
                    .is_some_and(|p| g.are_opponents(p, g.controller_of(aura)))
                {
                    5
                } else {
                    -5
                };
            }
        }
        let copies = lands
            .iter()
            .filter(|&&x| {
                g.object(x)
                    .zip(g.object(id))
                    .is_some_and(|(a, b)| a.name == b.name)
            })
            .count();
        Reverse((score, copies))
    })
}

fn imprint(g: &GameState, p: PlayerId, allowed: impl Fn(ObjectId) -> bool) -> Option<ObjectId> {
    let mut most = vec![];
    // Forge stops updating bestBasicSelfOnly after the first eligible type.
    for name in ["Plains", "Island", "Swamp", "Mountain", "Forest"] {
        let mut own = vec![];
        let mut shared = false;
        for &id in &g.battlefield {
            if let Some(o) = g.object(id)
                && o.name == name
                && land_removal::produces(g, id)
            {
                if g.controller_of(o) == p && allowed(id) {
                    own.push(id)
                }
                shared |= g.are_opponents(p, g.controller_of(o));
            }
        }
        if own.len() > 1 && !shared {
            return worst_land(g, &own);
        }
        if own.len() > most.len() {
            most = own;
        }
    }
    worst_land(g, &most)
}

// ComputerUtilCard.getWorstPermanentAI prefers artifacts and enchantments
// unless the list is all lands or contains more than six. Its cheapest
// permanent comparison uses <=, so the last equal-cost option wins.
pub(super) fn worst_noncreature(g: &GameState, cards: &[ObjectId]) -> Option<ObjectId> {
    let lands: Vec<_> = cards
        .iter()
        .copied()
        .filter(|&id| g.calculated_card_types(id).contains(&CardType::Land))
        .collect();
    if lands.len() > 6 || lands.len() == cards.len() {
        return worst_land(g, &lands);
    }
    cards.iter().rev().copied().min_by_key(|&id| {
        let types = g.calculated_card_types(id);
        (
            !(types.contains(&CardType::Artifact) || types.contains(&CardType::Enchantment)),
            g.object(id).map_or(0, mana_value),
        )
    })
}

fn scavenger(
    g: &GameState,
    p: PlayerId,
    source: ObjectId,
    allowed: impl Fn(ObjectId) -> bool,
) -> Option<ObjectId> {
    let select = |creature: bool| {
        for opposing in [true, false] {
            let cards: Vec<_> = g
                .players
                .iter()
                .filter(|who| {
                    if opposing {
                        g.are_opponents(p, who.id)
                    } else {
                        who.id == p
                    }
                })
                .flat_map(|who| who.graveyard.iter().copied())
                .filter(|&id| {
                    allowed(id) && g.object(id).is_some_and(|o| o.is_creature() == creature)
                })
                .collect();
            if cards.is_empty() {
                continue;
            }
            if creature {
                return cards.into_iter().min_by_key(|&i| body(g, i).value);
            }
            return worst_noncreature(g, &cards);
        }
        None
    };
    let me = &g.players[p.index()];
    let creature = select(true);
    if creature.is_some() && me.life <= me.starting_life / 4 {
        return creature;
    }
    if g.combat
        .as_ref()
        .is_some_and(|c| c.attackers.iter().any(|a| a.creature == source))
    {
        return select(false).or(creature);
    }
    creature
}

// Some(None) means Forge declines the optional effect.
pub(super) fn choice(
    g: &GameState,
    p: PlayerId,
    id: ObjectId,
    plan: &Plan,
    legal: Option<&[Target]>,
) -> Option<Option<ObjectId>> {
    let allowed = |id| legal.is_none_or(|targets| targets.contains(&Target::Object(id)));
    match plan.strategy {
        special::Sequence::Scavenger => Some(scavenger(g,p,id,allowed)),
        special::Sequence::Scarab => Some(scarab(g,p,allowed)),
        special::Sequence::ExileLand if g.object(id)?.abilities.iter().any(|a| {
            matches!(&a.kind,AbilityKind::Triggered(t) if t.effects.segments.iter().flat_map(|s|&s.default_effects)
                .any(|e|cards::instruction(e).0.effect_kind()==ironsmith_core::effect_capabilities::EffectKind::AddManaOfLandProducedTypesEffect))
        }) => Some(imprint(g,p,allowed)),
        _=>None,
    }
}

// SpecialCardAi.MairsilThePretender. The first eligible ability wins,
// including activated mana abilities. Only the owner's visible exiled
// cards with cage counters suppress duplicates.
pub(super) fn cage(g: &GameState, p: PlayerId, id: ObjectId) -> bool {
    if g.is_face_down(id) {
        return false;
    }
    let Some(o) = g.object(id) else { return false };
    o.owner == p
        && matches!(o.zone, Zone::Hand | Zone::Graveyard)
        && (o.is_creature() || o.card_types.contains(&CardType::Artifact))
        && o.abilities
            .iter()
            .any(|a| matches!(&a.kind, AbilityKind::Activated(_)))
        && !g.exile.iter().any(|&other| {
            !g.is_face_down(other)
                && g.object(other)
                    .is_some_and(|x| x.owner == p && x.name == o.name)
                && g.counter_count(other, ironsmith::object::CounterType::Named("cage".into())) > 0
        })
}

// SpecialCardAi.TheScarabGod denies opponents their best recursion
// target before considering the weakest creature in its own graveyard.
fn scarab(g: &GameState, p: PlayerId, allowed: impl Fn(ObjectId) -> bool) -> Option<ObjectId> {
    let creature = |&&id: &&ObjectId| {
        allowed(id) && !g.is_face_down(id) && g.object(id).is_some_and(|o| o.is_creature())
    };
    opponents(g, p)
        .flat_map(|who| who.graveyard.iter())
        .filter(creature)
        .min_by_key(|&&id| std::cmp::Reverse(body(g, id).value))
        .or_else(|| {
            g.players[p.index()]
                .graveyard
                .iter()
                .filter(creature)
                .min_by_key(|&&id| body(g, id).value)
        })
        .copied()
}

// SpecialCardAi.SaviorOfOllenbock. The training trigger comes before the
// targeting trigger on the permanent. Inspect its other abilities as well
// when choosing targets before the new stack entry is available.
pub(super) fn savior(g: &GameState, source: ObjectId) -> bool {
    let Some(o) = g.object(source) else {
        return false;
    };
    if o.zone != Zone::Battlefield {
        return false;
    }
    let mut exile = false;
    let mut returns = false;
    for a in o.abilities.iter() {
        let AbilityKind::Triggered(t) = &a.kind else {
            continue;
        };
        for e in t.effects.segments.iter().flat_map(|s| &s.default_effects) {
            let e = cards::instruction(e);
            if let Some(x) = e.downcast_ref::<ironsmith::effects::ExileEffect>()
                && let ironsmith::ChooseSpec::Object(f) = x.spec.base()
                && f.other
                && f.any_of.len() == 2
                && [Zone::Graveyard, Zone::Battlefield].iter().all(|&z| {
                    f.any_of.iter().any(|q| {
                        q.zone == Some(z) && q.card_types.as_slice() == [CardType::Creature]
                    })
                })
            {
                exile = true;
            }
            if let Some(x) = e.downcast_ref::<ironsmith::effects::MoveToZoneEffect>()
                && x.zone == Zone::Battlefield
            {
                returns = true;
            }
        }
    }
    exile && returns
}
pub(super) fn rescue(
    g: &GameState,
    p: PlayerId,
    legal: &[Target],
    profile: Profile,
) -> Option<ObjectId> {
    let allowed = |id: ObjectId| legal.contains(&Target::Object(id));
    let threat = opponents(g, p)
        .flat_map(|who| {
            g.battlefield
                .iter()
                .copied()
                .filter(move |&id| g.current_controller(id) == Some(who.id))
        })
        .filter(|&id| {
            allowed(id)
                && (g.can_attack(id) || g.can_block(id))
                && !(g.is_tapped(id) && g.object_has_static_ability_id(id, Key::DoesntUntap))
        })
        .min_by_key(|&id| Reverse(body(g, id).value));
    if threat.is_some()
        && ((g.players[p.index()].life <= profile.settings().danger.0 && g.can_lose_game(p))
            || g.turn_store.turn_history.player_lost_life_this_turn(p)
            || g.turn_store
                .previous_turn_history
                .player_lost_life_this_turn(p))
    {
        return threat;
    }
    g.players[p.index()]
        .graveyard
        .iter()
        .copied()
        .filter(|&id| allowed(id))
        .min_by_key(|&id| Reverse(body(g, id).value))
        .or(threat)
}
