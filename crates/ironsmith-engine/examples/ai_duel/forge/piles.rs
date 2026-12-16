// SPDX-License-Identifier: GPL-3.0-or-later
//! TwoPilesAi, AiController.chooseCardsForEffect and
//! PlayerControllerAi.chooseCardsPile.
use super::*;
use ironsmith::{Effect, effects::ChooseObjectsEffect};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Piles {
    Revealed,
    OpponentChooses,
    Graveyard,
    TargetCreatures,
    TargetPermanents,
    Multiple,
}

pub(super) fn inspect(e: &Effect, piles: &mut Option<Piles>) {
    let Some(choice) = e.downcast_ref::<ChooseObjectsEffect>() else {
        return;
    };
    if choice.count.min != 0 || choice.count.max.is_some() || choice.is_search {
        return;
    }
    // The compiler binds the first group once. Subsequent instructions
    // refer to that group and its complement, including across choosers.
    let tag = choice.tag.as_str();
    let binary = tag.starts_with("__sentence_helper_binary_first_pile_");
    *piles = Some(match (tag, choice.zone) {
        ("divvy_pile", Some(Zone::Library)) => Piles::Revealed,
        ("divvy_pile", Some(Zone::Battlefield)) => Piles::TargetCreatures,
        ("divvy_chosen", Some(Zone::Battlefield)) => Piles::TargetPermanents,
        (_, _) if tag.starts_with("__sentence_helper_pile_program_pile_") => Piles::Multiple,
        (_, Some(Zone::Graveyard)) if binary => Piles::Graveyard,
        (_, _) if binary || tag == "divvy_pile" => Piles::OpponentChooses,
        _ => return,
    })
}

pub(super) fn willing(n: usize) -> bool {
    n > 2
}

pub(super) fn score(
    g: &GameState,
    p: PlayerId,
    plan: &mut Plan,
    memory: &mut Memory,
) -> Option<i32> {
    use Piles::*;
    let n = match plan.piles? {
        Multiple => return Some(0),
        Graveyard => g.players[p.index()]
            .graveyard
            .iter()
            .filter(|&&id| g.object(id).is_some_and(|o| o.is_creature()))
            .count(),
        kind @ (TargetCreatures | TargetPermanents) => {
            let who = multiplayer::preferred(g, p, false, memory)?;
            plan.announcement.targets = Some(vec![Target::Player(who)]);
            g.battlefield
                .iter()
                .filter(|&&id| {
                    g.current_controller(id) == Some(who)
                        && !g.is_phased_out(id)
                        && (kind == TargetPermanents
                            || g.calculated_card_types(id).contains(&CardType::Creature))
                })
                .count()
        }
        // The reveal or peek that precedes these splits owns the cast decision.
        Revealed | OpponentChooses => return None,
    };
    Some(if willing(n) { 500 } else { 0 })
}

pub(super) fn separate(
    g: &GameState,
    c: &SelectObjectsContext,
    kind: Piles,
) -> Option<Vec<ObjectId>> {
    if c.min != 0
        || c.cost_payment.is_some()
        || c.aggregate_constraint.is_some()
        || !c.alternatives.is_empty()
    {
        return None;
    }
    let pool: Vec<_> = c
        .candidates
        .iter()
        .filter(|o| o.legal)
        .map(|o| o.id)
        .collect();
    let max = c.max.unwrap_or(pool.len());
    if max < pool.len() {
        return None;
    }
    if kind == Piles::Multiple || pool.is_empty() {
        return Some(pool);
    }
    let mut high = pool[0];
    let mut low = high;
    // Equal highs replace the biggest card without updating the smallest.
    let cmc = |id| g.object(id).map(mana_value);
    for id in pool {
        let value = cmc(id)?;
        if value >= cmc(high)? {
            high = id
        } else if value <= cmc(low)? {
            low = id
        }
    }
    let mut result = vec![high];
    if max > 3 && high != low {
        result.push(low)
    }
    Some(result)
}

pub(super) fn pick(
    g: &GameState,
    left: &[ObjectId],
    right: &[ObjectId],
    worst: bool,
    hidden: bool,
) -> usize {
    if hidden {
        return usize::from(left.len() < right.len());
    }
    let creatures = left
        .iter()
        .chain(right)
        .all(|&id| g.calculated_card_types(id).contains(&CardType::Creature));
    let score = |ids: &[ObjectId]| {
        ids.iter()
            .map(|&id| {
                i64::from(if creatures {
                    body(g, id).value
                } else {
                    g.object(id).map_or(0, |o| mana_value(o) + 1)
                })
            })
            .sum::<i64>()
    };
    usize::from((score(left) < score(right)) ^ worst)
}

pub(super) fn option(g: &GameState, c: &SelectOptionsContext, kind: Piles) -> Option<usize> {
    let [a, b] = c.options.as_slice() else {
        return None;
    };
    if c.max != 1 || !a.legal || !b.legal {
        return None;
    }
    let left = a.related_object_ids.as_deref()?;
    let right = b.related_object_ids.as_deref()?;
    if left.iter().any(|id| right.contains(id)) {
        return None;
    }
    let hidden = a.description.contains("face-down pile")
        || b.description.contains("face-down pile")
        || left.iter().chain(right).any(|&id| g.is_face_down(id));
    let worst = matches!(
        kind,
        Piles::OpponentChooses
            | Piles::Graveyard
            | Piles::TargetCreatures
            | Piles::TargetPermanents
    );
    Some([a.index, b.index][pick(g, left, right, worst, hidden)])
}
