// SPDX-License-Identifier: GPL-3.0-or-later
//! AiController.checkETBEffectsPreparedCard tests a mandatory entry
//! trigger as if it could be declined. Do this while the spell is still
//! in hand, before it can count itself among potential targets.
use super::*;
use ironsmith::{
    ChooseSpec, PlayerFilter,
    ability::TriggeredAbility,
    effects::{DealDamageEffect, DrawCardsEffect, LoseLifeEffect},
};
use ironsmith_core::{effect_capabilities::EffectKind as K, trigger_model::TriggerKind};

pub(in crate::forge) fn enters(t: &TriggeredAbility) -> bool {
    t.trigger.compiled_model().is_some_and(|m| match &m.kind {
        TriggerKind::ThisEntersBattlefield => true,
        TriggerKind::ZoneChange(z) => z.this && z.to == Some(Zone::Battlefield),
        _ => false,
    })
}

fn accepts(
    g: &GameState,
    p: PlayerId,
    id: ObjectId,
    t: &TriggeredAbility,
    m: &mut Memory,
    creature: bool,
) -> bool {
    let Some(first) = spell::leading_effect(&t.effects) else {
        return true;
    };
    // OptionalDecider triggers do not affect the cast decision.
    if first.0.effect_kind() == K::MayEffect || t.intervening_if.is_some() {
        return true;
    }
    let actor = &g.players[p.index()];
    if let Some(draw) = first.downcast_ref::<DrawCardsEffect>()
        && draw.player == PlayerFilter::You
        && let Some(n) = draw.count.constant_integer()
    {
        return g.can_draw(p)
            && n > 0
            && n.saturating_add(3) < actor.library.len() as i64
            && (actor.max_hand_size < 0 || actor.hand.len() <= actor.max_hand_size as usize);
    }
    if let Some(loss) = first.downcast_ref::<LoseLifeEffect>()
        && matches!(loss.player.base(), ChooseSpec::Player(PlayerFilter::You))
        && let Some(n) = loss.amount.constant_integer()
    {
        return n <= 0 || n.saturating_add(3) <= actor.life as i64;
    }
    if let Some(burn) = first.downcast_ref::<DealDamageEffect>()
        && matches!(
            burn.target.base(),
            ChooseSpec::Player(PlayerFilter::You) | ChooseSpec::SourceController
        )
        && let Some(n) = burn.amount.constant_integer()
    {
        return !g.can_lose_life(p) || n <= 0 || n.saturating_add(3) < actor.life as i64;
    }
    let plan = Plan::from_program(&t.effects);
    let reqs = ironsmith::game_loop::extract_target_requirements_from_program_with_modes(
        g,
        &t.effects,
        p,
        Some(id),
        None,
    );
    let [req] = reqs.as_slice() else { return true };
    if req.min_targets != 1 || req.max_targets != Some(1) || req.chooser.is_some() {
        return true;
    }
    let legal = &req.legal_targets;
    let enemy = |x| {
        g.current_controller(x)
            .is_some_and(|q| g.are_opponents(p, q))
    };
    let objects = || {
        legal.iter().filter_map(|t| match *t {
            Target::Object(x) => Some(x),
            _ => None,
        })
    };
    let willing = match plan.primary {
        Role::Burn(n) if n > 0 => {
            // DamageDealAi can freely use the player fallback on a
            // creature-or-player trigger. A player-only trigger must
            // pass shouldTgtP even when the damage is immediate.
            let any = t
                .choices
                .iter()
                .any(|s| matches!(s.base(), ChooseSpec::AnyTarget))
                || first
                    .downcast_ref::<DealDamageEffect>()
                    .is_some_and(|e| matches!(e.target.base(), ChooseSpec::AnyTarget));
            opponents(g, p).any(|q| {
                legal.contains(&Target::Player(q.id))
                    && g.can_lose_life(q.id)
                    && (any || q.life.saturating_sub(n) < 5)
            }) || objects().filter(|&x| enemy(x)).any(|x| {
                let b = body(g, x);
                !b.protected
                    && !b.shield
                    && b.life > 0
                    && (b.life <= n || g.object_has_static_ability_id(id, Key::Deathtouch))
            })
        }
        Role::Destroy => objects().any(|x| enemy(x) && g.can_be_destroyed(x)),
        Role::Exile | Role::Bounce if objects().all(|x| g.battlefield.contains(&x)) => {
            objects().any(enemy)
        }
        Role::Tap => objects().any(|x| enemy(x) && !g.is_tapped(x)),
        Role::Grow | Role::Shrink if plan.kind == Some(K::PutCountersEffect) => {
            objects().any(|x| plan.target(g, p, Target::Object(x), 0) > 0)
        }
        Role::Pump if plan.boost.is_some() => objects()
            .filter(|&x| g.current_controller(x) == Some(p))
            .any(|x| {
                if g.turn.active_player == p
                    && matches!(g.turn.phase, Phase::FirstMain | Phase::Beginning)
                {
                    timing::Timing {
                        g,
                        p,
                        id,
                        instant: false,
                    }
                    .pump(m, x, &plan)
                } else if g.combat.is_some() {
                    spell::fighting(g, x)
                } else {
                    trick::consider(m, &plan, 0.0)
                }
            }),
        _ => true,
    };
    // A missing legal target prevents the trigger from going on the
    // stack. Forge tolerates this if the body is needed to stay alive.
    willing
        || (creature
            && legal.len() < req.min_targets
            && forecast::Forecast::new(g, p).lethal(m, &[]))
}

pub(in crate::forge) fn willing(
    g: &GameState,
    p: PlayerId,
    id: ObjectId,
    o: &Object,
    m: &mut Memory,
) -> bool {
    o.abilities.iter().all(|a| {
        let AbilityKind::Triggered(t) = &a.kind else {
            return true;
        };
        !enters(t)
            || (accepts(g, p, id, t, m, o.is_creature())
                && !punishers::missing_target(g, p, id, o, t)
                && !name_exceptions::ring_lacks_opponent(g, p, id, o, t))
    })
}
