// SPDX-License-Identifier: GPL-3.0-or-later
//! ComputerUtilCard.getBestLandAI and DestroyAi.doLandForLandRemovalLogic.
use super::*;
use ironsmith::{ChooseSpec, Subtype, Supertype, ability::ActivatedAbility};

pub(super) fn choose(g: &GameState, options: &[ObjectId], memory: &mut Memory) -> Option<ObjectId> {
    use Subtype::{Forest, Island, Mountain, Plains, Swamp};
    let random = |ids: &[ObjectId], memory: &mut Memory| match ids {
        [] => None,
        [only] => Some(*only),
        _ => Some(ids[memory.roll(ids.len() as u64) as usize]),
    };
    let nonbasic: Vec<_> = options
        .iter()
        .copied()
        .filter(|&id| !g.current_has_supertype(id, Supertype::Basic))
        .collect();
    if !nonbasic.is_empty() {
        return opening::urza(g, options, &nonbasic).or_else(|| random(&nonbasic, memory));
    }
    let lands: Vec<_> = options
        .iter()
        .map(|&id| (id, g.calculated_subtypes(id)))
        .collect();
    let least = [Plains, Island, Swamp, Mountain, Forest]
        .into_iter()
        .map(|kind| {
            lands
                .iter()
                .filter(|(_, types)| types.contains(&kind))
                .map(|(id, _)| *id)
                .collect::<Vec<_>>()
        })
        .filter(|ids| !ids.is_empty())
        .min_by_key(Vec::len);
    let group = least.as_deref().unwrap_or(options);
    group
        .iter()
        .copied()
        .find(|&id| !g.is_tapped(id))
        .or_else(|| {
            if least.is_some() {
                random(group, memory)
            } else {
                group.first().copied()
            }
        })
}

pub(super) fn produces(g: &GameState, id: ObjectId) -> bool {
    let Some(o) = g.object(id) else { return false };
    if o.zone == Zone::Battlefield {
        g.calculated_card_types(id).contains(&CardType::Land)
            && !g.is_phased_out(id)
            && (g
                .calculated_subtypes(id)
                .iter()
                .any(|&t| ironsmith::Ability::basic_land_mana(t).is_some())
                || g.current_abilities(id)
                    .is_some_and(|a| a.iter().any(|x| x.is_mana_ability())))
    } else {
        o.is_land()
            && (o
                .subtypes
                .iter()
                .any(|&t| ironsmith::Ability::basic_land_mana(t).is_some())
                || o.abilities.iter().any(|a| a.is_mana_ability()))
    }
}

fn worthwhile(
    g: &GameState,
    p: PlayerId,
    target: ObjectId,
    replaces: bool,
    profile: Profile,
) -> bool {
    let Some(q) = g.current_controller(target) else {
        return false;
    };
    let lands: Vec<_> = g
        .battlefield
        .iter()
        .copied()
        .filter(|&id| {
            g.current_controller(id) == Some(q)
                && !g.is_phased_out(id)
                && g.calculated_card_types(id).contains(&CardType::Land)
        })
        .collect();
    let (ignore_tempo, ignore_timing, lock) = profile.settings().land_removal;
    let skipped = if g.turn.active_player == p {
        g.last_turn_history_for_player(q)
            .is_none_or(|h| h.lands_entered_under_controller(q) == 0)
    } else {
        g.turn.active_player == q
            && g.turn.phase == Phase::Ending
            && g.players[q.index()].lands_played_this_turn == 0
    };
    let basic = g.current_has_supertype(target, Supertype::Basic);
    let unique = basic
        && (skipped || lands.len() > 3)
        && g.object(target).is_some_and(|land| {
            lands
                .iter()
                .copied()
                .filter(|&id| {
                    !g.is_face_down(id) && g.object(id).is_some_and(|x| x.name == land.name)
                })
                .count()
                == 1
        });
    let timing = skipped && lands.len() <= lock || unique || !basic;
    let in_play = g
        .battlefield
        .iter()
        .copied()
        .filter(|&id| g.current_controller(id) == Some(p) && produces(g, id))
        .count();
    let spare = g.players[p.index()]
        .hand
        .iter()
        .copied()
        .filter(|&id| produces(g, id))
        .count();
    let tempo = in_play >= ignore_tempo
        || ((spare > 0 || skipped) && (in_play + spare >= ignore_timing || timing));
    tempo && (!replaces || in_play > lands.len() || (in_play == lands.len() && spare > 0))
}

pub(super) fn consider(
    g: &GameState,
    p: PlayerId,
    id: ObjectId,
    act: &ActivatedAbility,
    plan: &mut Plan,
    memory: &mut Memory,
) -> Option<i32> {
    if plan.primary != Role::Destroy
        || !g.object(id)?.is_land()
        || !act.mana_cost.costs().iter().any(|c| c.is_sacrifice_self())
    {
        return None;
    }
    let [choice] = act.choices.as_slice() else {
        return None;
    };
    if !matches!(choice.base(),ChooseSpec::Object(f) if f.card_types.as_slice()==[CardType::Land]) {
        return None;
    }
    let targets = ironsmith::game_loop::compute_legal_targets(g, choice, p, Some(id));
    let options = targets
        .into_iter()
        .filter_map(|t| match t {
            Target::Object(x)
                if g.current_controller(x)
                    .is_some_and(|who| g.are_opponents(p, who))
                    && !g.object_has_static_ability_id(x, Key::Indestructible) =>
            {
                Some(x)
            }
            _ => None,
        })
        .collect::<Vec<_>>();
    let Some(target) = choose(g, &options, memory) else {
        return Some(0);
    };
    if !worthwhile(
        g,
        p,
        target,
        plan.strategy == special::Sequence::ReplaceLand,
        memory.profile,
    ) {
        return Some(0);
    }
    plan.announcement.targets = Some(vec![Target::Object(target)]);
    Some(600)
}
