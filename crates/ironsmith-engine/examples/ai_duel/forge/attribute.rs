// SPDX-License-Identifier: GPL-3.0-or-later
//! AlterAttributeAi, SkipPhaseAi and UnattachAi.
use super::*;
use ironsmith::{Effect, resolution::ResolutionProgram};
use ironsmith_core::{ScheduledSkipKind, effect_capabilities::EffectKind as K};

pub(super) fn skip(e: &Effect) -> bool {
    match e.0.effect_kind() {
        K::SkipScheduledEffect => e
            .downcast_ref::<ironsmith::effects::SkipScheduledEffect>()
            .is_some_and(|x| {
                matches!(
                    x.kind,
                    ScheduledSkipKind::CombatPhase
                        | ScheduledSkipKind::DrawStep
                        | ScheduledSkipKind::DrawStepThisTurn
                        | ScheduledSkipKind::UntapStep
                )
            }),
        K::SkipCombatPhasesEffect
        | K::SkipDrawStepEffect
        | K::SkipMainPhasesThisTurnEffect
        | K::SkipNextCombatPhaseThisTurnEffect
        | K::SkipCombatPhasesThisTurnEffect => true,
        _ => false,
    }
}

pub(super) fn skip_target(
    g: &GameState,
    p: PlayerId,
    legal: &[Target],
    mandatory: bool,
    memory: &mut Memory,
) -> Option<Target> {
    // Forge tries only its preferred opponent, then itself if forced.
    let other = Target::Player(multiplayer::preferred(g, p, false, memory)?);
    if legal.contains(&other) {
        Some(other)
    } else if mandatory && legal.contains(&Target::Player(p)) {
        Some(Target::Player(p))
    } else {
        None
    }
}

pub(super) fn suspect(g: &GameState, p: PlayerId, legal: &[Target]) -> Option<ObjectId> {
    legal
        .iter()
        .filter_map(|target| {
            let &Target::Object(id) = target else {
                return None;
            };
            let controller = g.current_controller(id)?;
            let value = body(g, id).value;
            // Own creatures precede teammates. Only deny a blocker to an
            // opponent if neither friendly group contains a legal target.
            let rank = if g.are_opponents(p, controller) {
                let blocker = g.object_has_static_ability_id(id, Key::Vigilance)
                    || g.object_has_static_ability_id(id, Key::Defender);
                (2, !blocker, value)
            } else {
                (
                    u8::from(controller != p),
                    g.object_has_static_ability_id(id, Key::Menace),
                    -value,
                )
            };
            Some((id, rank))
        })
        .min_by_key(|&(_, rank)| rank)
        .map(|(id, _)| id)
}

pub(super) fn score(
    g: &GameState,
    p: PlayerId,
    id: ObjectId,
    program: &ResolutionProgram,
    plan: &mut Plan,
    memory: &mut Memory,
) -> Option<i32> {
    let mut effects = program
        .segments
        .iter()
        .flat_map(|part| &part.default_effects)
        .map(cards::instruction)
        .filter(|e| e.0.effect_kind() != K::TargetOnlyEffect);
    let first = effects.next()?;
    let kind = first.0.effect_kind();
    let accept = match kind {
        K::BecomeSaddledUntilEotEffect => {
            g.turn.active_player == p
                && matches!(g.turn.phase, Phase::Beginning | Phase::FirstMain)
                && !g.is_saddled(id)
                && g.object(id)
                    .is_some_and(|o| ironsmith::rules::combat::can_attack(o, g))
        }
        K::SolveCaseEffect => !g.is_case_solved(id),
        K::UnattachObjectsEffect => false,
        _ if matches!(kind, K::SuspectEffect | K::ClearSuspectedEffect) || skip(first) => {
            let reqs = ironsmith::game_loop::extract_target_requirements_from_program_with_modes(
                g,
                program,
                p,
                Some(id),
                None,
            );
            match reqs.as_slice() {
                [] => kind != K::ClearSuspectedEffect,
                [requirement] if requirement.min_targets <= 1 => {
                    let legal = &requirement.legal_targets;
                    let chosen = if skip(first) {
                        skip_target(g, p, legal, false, memory)
                    } else {
                        suspect(g, p, legal).map(Target::Object)
                    };
                    let Some(chosen) = chosen else { return Some(0) };
                    plan.announcement.targets = Some(vec![chosen]);
                    true
                }
                _ => return None,
            }
        }
        _ => return None,
    };
    Some(if accept { 450 } else { 0 })
}
