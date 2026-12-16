// SPDX-License-Identifier: GPL-3.0-or-later
//! SpecialCardAi.Donate and ComputerUtil.getCardPreference. Forge marks
//! eligible permanents with DonateMe. Infer those drawbacks from the
//! controller restrictions and triggered programs on the actual card.
use super::*;
use ironsmith::{
    ChooseSpec, Effect, PlayerFilter as P, Value,
    effect::Restriction,
    effects::{
        DealDamageEffect, ForPlayersEffect, LoseLifeEffect,
        continuous::{ApplyContinuousEffect, RuntimeModification},
    },
};
use ironsmith_core::{SacrificePlayerEffect, trigger_model::TriggerKind};

pub(super) fn transfer(e: &Effect) -> bool {
    let Some(x) = e.downcast_ref::<ApplyContinuousEffect>() else {
        return false;
    };
    x.until == ironsmith::Until::Forever
        && matches!(x.target_spec.as_ref().map(ChooseSpec::base),Some(ChooseSpec::Object(f)) if f.controller==Some(P::You))
        && matches!(
            x.runtime_modifications.as_slice(),
            [RuntimeModification::ChangeControllerToPlayer(P::Target(_))]
        )
}

fn rank(o: &Object) -> u8 {
    let mut priority = 0;
    for a in o.abilities.iter() {
        match &a.kind {
            AbilityKind::Static(s) => {
                match s.rule_restriction_parts() {
                    Some((Restriction::CastSpellsMatching(P::You, f), _, _))
                        if f.card_types.as_slice() == [CardType::Creature] =>
                    {
                        return 5;
                    }
                    Some((Restriction::PlayLandsMatching(P::You, _), _, _)) => return 5,
                    _ => (),
                }
                if matches!(s.compiled_model().map(|m|&m.payload),
                    Some(ironsmith_core::StaticAbilityPayload::PreventAllCombatDamageToAndByPermanentsMatching(f))
                        if f.controller==Some(P::You)&&f.card_types.as_slice()==[CardType::Creature])
                {
                    priority = priority.max(4);
                }
            }
            AbilityKind::Triggered(t) => {
                let kind = t.trigger.compiled_model().map(|m| &m.kind);
                let upkeep = matches!(
                    kind,
                    Some(TriggerKind::BeginningOfUpkeep { player: P::You })
                );
                let end = matches!(
                    kind,
                    Some(TriggerKind::BeginningOfEndStep { player: P::You, .. })
                );
                let state = matches!(kind, Some(TriggerKind::StateBased { .. }));
                fn inspect(e: &Effect, upkeep: bool, end: bool, state: bool, depth: u8) -> u8 {
                    if depth >= 32 {
                        return 0;
                    }
                    let e = cards::instruction(e);
                    if let Some(l) = e.downcast_ref::<LoseLifeEffect>() {
                        match l.amount.unhinted() {
                            Value::CountScaled(f, 2) if end && f.zone == Some(Zone::Hand) => {
                                return 5;
                            }
                            Value::Fixed(20) => return 5,
                            Value::Fixed(2 | 4) if upkeep => return 4,
                            _ => (),
                        }
                    }
                    if state
                        && e.downcast_ref::<DealDamageEffect>().is_some_and(|d| {
                            d.amount.constant_integer() == Some(7)
                                && matches!(d.target.base(), ChooseSpec::SourceController)
                        })
                    {
                        return 5;
                    }
                    if end
                        && e.downcast_ref::<SacrificePlayerEffect>().is_some_and(|s| {
                            s.player == P::You
                                && s.filter.other
                                && s.filter.card_types.contains(&CardType::Creature)
                        })
                    {
                        return 3;
                    }
                    if upkeep
                        && e.downcast_ref::<ForPlayersEffect>().is_some_and(|s| {
                            s.filter == P::Opponent
                                && s.effects.iter().any(|child| {
                                    cards::instruction(child)
                                        .downcast_ref::<ironsmith::effects::DrawCardsEffect>()
                                        .is_some()
                                })
                        })
                    {
                        return 3;
                    }
                    if e.0.effect_kind()
                        == ironsmith_core::effect_capabilities::EffectKind::LoseTheGameEffect
                    {
                        return 3;
                    }
                    let mut best = 0;
                    e.visit_child_effects(&mut |child| {
                        best = best.max(inspect(child, upkeep, end, state, depth + 1))
                    });
                    best
                }
                for e in t.effects.segments.iter().flat_map(|s| &s.default_effects) {
                    priority = priority.max(inspect(e, upkeep, end, state, 0));
                }
            }
            _ => (),
        }
    }
    priority
}

pub(super) fn targets(
    g: &GameState,
    p: PlayerId,
    players: &[Target],
    permanents: &[Target],
) -> Option<Vec<Target>> {
    let active = |id: ObjectId| !g.is_face_down(id) && !g.is_phased_out(id);
    let (_, gift) = g
        .battlefield
        .iter()
        .copied()
        .filter(|&id| {
            active(id)
                && g.current_controller(id) == Some(p)
                && permanents.contains(&Target::Object(id))
        })
        .filter_map(|id| Some((rank(g.object(id)?), id)))
        .filter(|&(r, _)| r != 0)
        .min_by_key(|&(r, _)| std::cmp::Reverse(r))?;
    let name = &g.object(gift)?.name;
    let recipient = opponents(g, p)
        .filter(|who| players.contains(&Target::Player(who.id)))
        .min_by_key(|who| {
            let mut duplicate = false;
            let mut lands = 0;
            for &id in &g.battlefield {
                if g.is_phased_out(id) || g.current_controller(id) != Some(who.id) {
                    continue;
                }
                duplicate |= active(id) && g.object(id).is_some_and(|o| &o.name == name);
                lands += usize::from(g.calculated_card_types(id).contains(&CardType::Land));
            }
            (duplicate, lands)
        })?;
    Some(vec![Target::Player(recipient.id), Target::Object(gift)])
}
