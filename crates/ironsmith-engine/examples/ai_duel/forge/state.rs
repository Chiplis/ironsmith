// SPDX-License-Identifier: GPL-3.0-or-later
//! SetStateAi. Ask the engine to apply the real characteristic change
//! in isolation, including layers, counters and restrictions.
use super::*;
use ironsmith::{
    ChooseSpec,
    combat_state::is_unblocked,
    effects::{TransformEffect, TurnFaceDownEffect, TurnFaceUpEffect},
    object::CounterType,
    resolution::ResolutionProgram,
};

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Change {
    Up,
    Down,
    Transform,
}

pub(super) fn can_survive(
    board: &GameState,
    g: &GameState,
    attacker: ObjectId,
    defending: PlayerId,
    memory: &mut Memory,
) -> bool {
    // The battlefield still contains the original card. CombatUtil
    // checks that card's static restrictions when deciding which
    // blockers are available, even for a last-known-information copy.
    let valid_blockers = board
        .battlefield
        .iter()
        .copied()
        .filter(|&id| {
            g.current_controller(id) == Some(defending) && combat::legal_block(board, attacker, id)
        })
        .map(|id| (id, String::new()))
        .collect();
    let prompt = BlockersContext::new(
        defending,
        vec![BlockerOptionContext {
            attacker,
            attacker_name: String::new(),
            valid_blockers,
            min_blockers: if body(g, attacker).menace { 2 } else { 1 },
        }],
    );
    let group = combat::assign(g, &prompt, memory, true)
        .into_iter()
        .map(|d| combat::fighting_body(g, d.blocker, false))
        .collect::<Vec<_>>();
    // attackerWouldBeDestroyed uses withoutAbilities=true for
    // the final kill check, after the defender has predicted activations.
    !combat::exchange(&body(g, attacker), &group.iter().collect::<Vec<_>>()).killed
}

fn safe_legend(before: &GameState, after: &GameState, p: PlayerId, id: ObjectId) -> bool {
    // SetStateAi asks ignoreLegendRule on the *current* face first.
    // A nonlegendary front skips the test even for a legendary back.
    if !before.current_has_supertype(id, ironsmith::Supertype::Legendary)
        || !after.current_has_supertype(id, ironsmith::Supertype::Legendary)
    {
        return true;
    }
    let collision = ironsmith::rules::state_based::get_legend_rule_specs(after)
        .into_iter()
        .find_map(|(actor, spec)| {
            (actor == p && spec.legends.contains(&id))
                .then(|| spec.legends.into_iter().find(|&x| x != id))
                .flatten()
        });
    let Some(existing) = collision else {
        return true;
    };
    after.current_has_card_type(id, CardType::Creature)
        && (after.counter_count(existing, CounterType::Ki)
            < after.counter_count(id, CounterType::Ki)
            || equipment::useless(after, existing))
}

// SetStateAi.confirmAction asks only whether another legend would
// be displaced. It does not re-run the proactive combat comparison.
pub(super) fn confirm(g: &GameState, p: PlayerId, id: ObjectId) -> bool {
    if g.is_face_down(id) || !g.can_transform(id) {
        return false;
    }
    let mut after = g.clone();
    matches!(after.transform_permanent(id), Ok(true)) && safe_legend(g, &after, p, id)
}

pub(super) fn willing(
    g: &GameState,
    p: PlayerId,
    id: ObjectId,
    change: Change,
    memory: &mut Memory,
) -> bool {
    // Never reveal a face the deciding player cannot inspect.
    if g.is_face_down(id) && !g.can_player_look_at_face_down_permanent(id, p) {
        return false;
    }
    let mut next = g.clone();
    let changed = match change {
        Change::Up => {
            next.can_turn_face_up_permanent(id) && matches!(next.set_face_up(id), Ok(true))
        }
        Change::Down => next.can_turn_face_down_permanent(id) && next.set_face_down(id),
        Change::Transform => {
            next.can_transform(id) && matches!(next.transform_permanent(id), Ok(true))
        }
    };
    if !changed {
        return false;
    }
    // CardCopyService.getLKICopy caches the old mana value. Forge
    // keeps that value even after the hypothetical card changes face.
    if let (Some(old), Some(card)) = (g.object(id), next.object_mut(id)) {
        card.mana_cost = old.mana_cost.clone();
    }
    let before = body(g, id);
    let after = body(&next, id);
    let toughness = next.calculated_toughness(id).unwrap_or_default();
    if g.current_controller(id)
        .is_some_and(|q| g.are_opponents(p, q))
    {
        return toughness < 1 || before.value > after.value;
    }
    if toughness < 1 {
        return false;
    }
    let better = before.value <= after.value;
    let mut choose = better;
    if g.turn.active_player == p
        && (matches!(g.turn.phase, Phase::Beginning | Phase::FirstMain)
            || g.turn.step == Some(Step::BeginCombat))
    {
        // canBeBlockedProfitably runs a fresh block declaration per form,
        // even when their values would already decide the comparison.
        for opp in opponents(g, p) {
            let old = can_survive(g, g, id, opp.id, memory);
            let new = can_survive(g, &next, id, opp.id, memory);
            if old && new {
                choose = better;
                break;
            }
            choose |= new;
        }
    } else if g.turn.active_player == p
        && g.turn.step == Some(Step::DeclareBlockers)
        && g.combat.as_ref().is_some_and(|c| is_unblocked(c, id))
    {
        choose = g.calculated_power(id) <= next.calculated_power(id);
    }
    choose && (change != Change::Transform || safe_legend(g, &next, p, id))
}

pub(super) fn score(
    g: &GameState,
    p: PlayerId,
    id: ObjectId,
    program: &ResolutionProgram,
    plan: &mut Plan,
    memory: &mut Memory,
) -> Option<i32> {
    let mut iter = program
        .segments
        .iter()
        .flat_map(|s| &s.default_effects)
        .map(cards::instruction);
    let effect = iter.next()?;
    let (change, spec) = if let Some(x) = effect.downcast_ref::<TurnFaceUpEffect>() {
        (Change::Up, &x.target)
    } else if let Some(x) = effect.downcast_ref::<TurnFaceDownEffect>() {
        (Change::Down, &x.target)
    } else if let Some(x) = effect.downcast_ref::<TransformEffect>() {
        (Change::Transform, &x.target)
    } else {
        return None;
    };
    if spec.is_target() {
        let reqs = ironsmith::game_loop::extract_target_requirements_from_program_with_modes(
            g,
            program,
            p,
            Some(id),
            None,
        );
        let [req] = reqs.as_slice() else { return None };
        let picked = req
            .legal_targets
            .iter()
            .copied()
            .filter(|t| matches!(*t, Target::Object(x) if willing(g,p,x,change,memory)))
            .take(req.max_targets.unwrap_or(usize::MAX))
            .collect::<Vec<_>>();
        if picked.len() < req.min_targets {
            return Some(0);
        }
        plan.announcement.targets = Some(picked);
        Some(450)
    } else if matches!(spec.base(), ChooseSpec::Source) {
        Some(if willing(g, p, id, change, memory) {
            450
        } else {
            0
        })
    } else {
        None
    }
}
