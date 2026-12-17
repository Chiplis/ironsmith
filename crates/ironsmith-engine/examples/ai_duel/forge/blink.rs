// SPDX-License-Identifier: GPL-3.0-or-later
//! ChangeZoneAi.canBouncePermanent and subsequent blink preferences.
use super::*;
use ironsmith::{
    ChooseSpec, Effect,
    effects::MoveToZoneEffect,
    object::{AttachmentTarget, CounterType as Counter, ObjectKind},
};
use std::cmp::Reverse;

pub(super) fn is_return(e: &Effect) -> bool {
    e.downcast_ref::<MoveToZoneEffect>().is_some_and(|m| {
        m.zone == Zone::Battlefield && matches!(m.target.base(), ChooseSpec::Tagged(_))
    })
}

pub(super) fn endangered(g: &GameState, id: ObjectId) -> bool {
    let Some(combat) = &g.combat else {
        return false;
    };
    for (&attacker, blockers) in &combat.blockers {
        if id == attacker {
            let defenders: Vec<_> = blockers.iter().map(|&b| body(g, b)).collect();
            return combat::exchange(&body(g, id), &defenders.iter().collect::<Vec<_>>()).killed;
        }
        if blockers.contains(&id) {
            return combat::exchange(&body(g, attacker), &[&body(g, id)]).cost > 0;
        }
    }
    false
}

// ChangeZoneAi first tries to save a creature by removing the opposing
// combatant. Test each blocker separately, keeping the other blocks intact.
pub(super) fn combat_rescue(g: &GameState, p: PlayerId, legal: &[Target]) -> Option<Target> {
    if g.turn.step != Some(Step::DeclareBlockers) {
        return None;
    }
    let combat = g.combat.as_ref()?;
    let mut attackers: Vec<_> = combat.attackers.iter().map(|a| a.creature).collect();
    attackers.sort_by_key(|&a| Reverse(body(g, a).value));
    for id in attackers {
        let Some(blocked) = combat.blockers.get(&id) else {
            continue;
        };
        let attacker = combat::fighting_body(g, id, true);
        if g.current_controller(id) == Some(p) && !attacker.shield {
            let mut blockers: Vec<_> = blocked
                .iter()
                .map(|&b| (b, combat::fighting_body(g, b, false)))
                .collect();
            let loses = |group: &[(ObjectId, evaluate::Body)], except: Option<ObjectId>| {
                let left = group
                    .iter()
                    .filter(|(b, _)| Some(*b) != except)
                    .map(|(_, b)| b)
                    .collect::<Vec<_>>();
                combat::exchange(&attacker, &left).killed
            };
            if !loses(&blockers, None) {
                continue;
            }
            blockers.sort_by_key(|(_, b)| Reverse(b.value));
            for (b, _) in &blockers {
                if legal.contains(&Target::Object(*b)) && !loses(&blockers, Some(*b)) {
                    return Some(Target::Object(*b));
                }
            }
        } else if g
            .current_controller(id)
            .is_some_and(|q| g.are_opponents(p, q))
            && legal.contains(&Target::Object(id))
            && blocked.iter().any(|&b| endangered(g, b))
        {
            return Some(Target::Object(id));
        }
    }
    None
}

fn reset_creature(g: &GameState, p: PlayerId, id: ObjectId) -> bool {
    let Some(o) = g.object(id) else { return false };
    if !g.calculated_card_types(id).contains(&CardType::Creature) {
        return false;
    }
    let mut cursed = false;
    for &a in &g.battlefield {
        if let Some(aura) = g.object(a)
            && aura.aura_attach_filter.is_some()
            && aura.attached_to == Some(AttachmentTarget::Object(id))
            && !g.is_phased_out(a)
        {
            if g.controller_of(aura) == p {
                return false;
            }
            cursed |= g.are_opponents(p, g.controller_of(aura));
        }
    }
    let mut balance = 0i64;
    for (k, &n) in &o.counters {
        if proliferate::negative(g, id, k) {
            balance += i64::from(n);
        } else {
            balance -= i64::from(n);
        }
    }
    cursed || balance > 0
}

pub(super) fn target(
    g: &GameState,
    p: PlayerId,
    source: ObjectId,
    legal: &[Target],
    memory: &mut Memory,
) -> Option<ObjectId> {
    if let Some(walker) = name_exceptions::copy_walker(g, p, source, legal) {
        return Some(walker);
    }
    let host = g.object(source)?;
    let cards = g
        .battlefield
        .iter()
        .copied()
        .filter(|&id| {
            !g.is_face_down(id) && !g.is_phased_out(id) && legal.contains(&Target::Object(id))
        })
        .collect::<Vec<_>>();
    let ours = cards
        .iter()
        .copied()
        .filter(|&id| g.current_controller(id) == Some(p));
    let owned = |id| {
        g.object(id)
            .is_some_and(|o| o.owner == p && o.kind != ObjectKind::Token)
    };
    let best = |&id: &ObjectId| Reverse(permanent(g, id));
    if !g.stack.is_empty() {
        if let Some(id) = ours
            .clone()
            .filter(|&id| spell::threat::on_board(g, id, Role::Exile))
            .min_by_key(best)
        {
            return Some(id);
        }
    } else if g.turn.step == Some(Step::DeclareBlockers) {
        if let Some(id) = ours
            .clone()
            .filter(|&id| owned(id) && endangered(g, id))
            .min_by_key(best)
        {
            return Some(id);
        }
    } else if host.card_types.contains(&CardType::Sorcery) || g.turn.active_player != p {
        let walkers = ours
            .clone()
            .filter_map(|id| Some((id, g.object(id)?.base_loyalty?)))
            .collect::<Vec<_>>();
        let (chance, difference) = memory.profile.settings().blink_walker;
        if !walkers.is_empty()
            && memory.percent_roll() < chance
            && let Some((id, _)) = walkers
                .into_iter()
                .filter_map(|(id, initial)| {
                    let now = g.counter_count(id, Counter::Loyalty);
                    (now <= 2 && initial.saturating_sub(now) >= difference).then_some((id, now))
                })
                .min_by_key(|&(_, n)| n)
        {
            return Some(id);
        }
    }
    if let Some(unit) = ours
        .clone()
        .filter(|&id| reset_creature(g, p, id))
        .min_by_key(best)
    {
        return Some(unit);
    }
    if let Some(stolen) = cards
        .iter()
        .copied()
        .filter(|&id| {
            owned(id)
                && g.current_controller(id)
                    .is_some_and(|who| g.are_opponents(p, who))
        })
        .min_by_key(best)
    {
        return Some(stolen);
    }
    if host.zone == Zone::Battlefield || matches!(g.turn.phase, Phase::NextMain | Phase::Ending) {
        if let Some(id) = ours
            .filter(|&id| owned(id) && g.object(id).is_some_and(permanent::entry_trigger))
            .min_by_key(best)
        {
            return Some(id);
        }
    }
    cards
        .iter()
        .copied()
        .filter(|&id| {
            g.object(id).is_some_and(|o| {
                o.kind == ObjectKind::Token && g.are_opponents(p, g.controller_of(o))
            })
        })
        .min_by_key(best)
}

// AirbendAi first tries to rescue a threatened creature whose mana cost
// exceeds the recast cost. Otherwise it opens an attack on our next turn.
pub(super) fn airbend(g: &GameState, p: PlayerId, choices: &[Target]) -> Option<Target> {
    let legal = || {
        g.battlefield.iter().copied().filter(|&id| {
            choices.contains(&Target::Object(id))
                && g.calculated_card_types(id).contains(&CardType::Creature)
        })
    };
    if let Some(id) = legal()
        .filter(|&id| {
            g.object(id).is_some_and(|o| {
                g.controller_of(o) == p && o.kind != ObjectKind::Token && mana_value(o) > 2
            }) && (spell::threat::on_board(g, id, Role::Exile) || endangered(g, id))
        })
        .min_by_key(|&id| Reverse(body(g, id).value))
    {
        return Some(Target::Object(id));
    }
    if !(g.turn.phase == Phase::FirstMain && g.turn.active_player == p
        || g.turn.step == Some(Step::End) && g.upcoming_turn_player() == Some(p))
    {
        return None;
    }
    legal()
        .filter(|&id| {
            g.current_controller(id)
                .is_some_and(|q| g.are_opponents(p, q))
        })
        .min_by_key(|&id| Reverse(body(g, id).value))
        .map(Target::Object)
}
