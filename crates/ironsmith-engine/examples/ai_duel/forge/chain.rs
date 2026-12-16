// SPDX-License-Identifier: GPL-3.0-or-later
//! SpecialCardAi.ChainOfAcid and ChainOfSmog. Forge checks the drawback
//! of allowing a copy separately from the confirmation during resolution.
use super::*;
use special::Sequence;

fn noncreatures(g: &GameState, p: PlayerId) -> impl Iterator<Item = ObjectId> + '_ {
    opponents(g, p).flat_map(move |opp| {
        g.battlefield.iter().copied().filter(move |&id| {
            g.current_controller(id) == Some(opp.id)
                && !g.is_phased_out(id)
                && !g.calculated_card_types(id).contains(&CardType::Creature)
        })
    })
}

pub(super) fn safe_exchange(g: &GameState, p: PlayerId) -> bool {
    let ours = g
        .battlefield
        .iter()
        .filter(|&&id| {
            g.current_controller(id) == Some(p)
                && !g.is_phased_out(id)
                && g.calculated_card_types(id).contains(&CardType::Land)
        })
        .count();
    let theirs = noncreatures(g, p).count();
    theirs > 0 && ours > theirs + 2
}

pub(super) fn accepts_drawback(g: &GameState, p: PlayerId, seq: Sequence) -> bool {
    match seq {
        Sequence::ChainOfAcid => safe_exchange(g, p),
        Sequence::ChainOfSmog => g.players[p.index()].hand.is_empty(),
        _ => true,
    }
}

pub(super) fn target(
    g: &GameState,
    p: PlayerId,
    seq: Sequence,
    legal: &[Target],
    memory: &mut Memory,
) -> Option<Target> {
    match seq {
        Sequence::ChainOfAcid => {
            let options: Vec<_> = noncreatures(g, p)
                .filter(|&id| legal.contains(&Target::Object(id)))
                .collect();
            exile::worst_noncreature(g, &options).map(Target::Object)
        }
        Sequence::ChainOfSmog => {
            let allowed: Vec<_> = opponents(g, p)
                .filter(|who| legal.contains(&Target::Player(who.id)))
                .collect();
            if allowed.is_empty() {
                return None;
            }
            let fallback = if allowed.len() > 1 {
                memory.roll(allowed.len() as u64) as usize
            } else {
                0
            };
            Some(Target::Player(
                allowed
                    .iter()
                    .find(|who| !who.hand.is_empty())
                    .copied()
                    .unwrap_or(allowed[fallback])
                    .id,
            ))
        }
        _ => None,
    }
}
