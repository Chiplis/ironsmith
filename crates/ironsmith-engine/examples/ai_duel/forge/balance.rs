// SPDX-License-Identifier: GPL-3.0-or-later
//! BalanceAi. Identify each equalized zone from the compiler's
//! least-count keep selection and the disposition of the remaining cards.
use super::*;
use ironsmith::{
    effects::{ChooseObjectsEffect, ForPlayersEffect},
    resolution::ResolutionProgram,
};
use ironsmith_core::effect_capabilities::EffectKind as K;

#[derive(PartialEq, Eq, Clone, Copy)]
enum Pool {
    Lands,
    Creatures,
    Permanents,
    Hand,
}

fn pool(e: &ironsmith::Effect) -> Option<Pool> {
    let each = cards::instruction(e).downcast_ref::<ForPlayersEffect>()?;
    let [choose, rest] = each.effects.as_slice() else {
        return None;
    };
    let choose = cards::instruction(choose).downcast_ref::<ChooseObjectsEffect>()?;
    let ironsmith::Value::LeastCount(filter) = choose.count_value.as_ref()?.unhinted() else {
        return None;
    };
    if filter.zone != choose.zone || filter.card_types != choose.filter.card_types {
        return None;
    }
    let rest = cards::instruction(rest).0.effect_kind();
    match (choose.zone?, filter.card_types.as_slice(), rest) {
        (Zone::Battlefield, [CardType::Land], K::SacrificePlayerEffect) => Some(Pool::Lands),
        (Zone::Battlefield, [CardType::Creature], K::SacrificePlayerEffect) => {
            Some(Pool::Creatures)
        }
        (Zone::Battlefield, [], K::SacrificePlayerEffect) => Some(Pool::Permanents),
        (Zone::Hand, [], K::DiscardEffect) => Some(Pool::Hand),
        _ => None,
    }
}
pub(super) fn willing(
    g: &GameState,
    p: PlayerId,
    program: &ResolutionProgram,
    memory: &mut Memory,
) -> Option<bool> {
    use Pool::*;
    let mut pools = program
        .segments
        .iter()
        .flat_map(|s| &s.default_effects)
        .map(pool);
    let all = match (pools.next()??, pools.next()??) {
        (Permanents, Hand) => true,
        (Lands, Creatures) if pools.next()?? == Hand => false,
        (Lands, Hand) if pools.next()?? == Creatures => false,
        _ => return None,
    };
    if pools.next().is_some() {
        return None;
    }
    let permanents = |who: PlayerId| {
        g.battlefield
            .iter()
            .copied()
            .filter(move |&id| g.current_controller(id) == Some(who) && !g.is_phased_out(id))
    };
    // Initialize with the weakest opponent and replace only on a strict
    // improvement. Hand and creature counts can differ on ties.
    let mut other = multiplayer::weakest(g, p);
    let mut size = permanents(other.id).count();
    for opponent in opponents(g, p) {
        let n = permanents(opponent.id).count();
        if n < size {
            other = opponent;
            size = n;
        }
    }
    let mut diff = if all {
        size as i32 - permanents(p).count() as i32
    } else {
        let count = |who, t| {
            permanents(who)
                .filter(|&id| g.calculated_card_types(id).contains(&t))
                .count() as i32
        };
        let delta = |t| count(other.id, t) - count(p, t);
        // Java compound assignment truncates the entire sum after
        // adding the weighted creature count, then again after hands.
        (2 * delta(CardType::Land) + 3 * delta(CardType::Creature)) / 2
    };
    if diff < 0 {
        return Some(false);
    }
    diff = (diff * 2 + other.hand.len() as i32 - g.players[p.index()].hand.len() as i32) / 2;
    Some(diff > 2 && memory.percent_roll() < (diff * 10) as u64)
}
