// SPDX-License-Identifier: GPL-3.0-or-later
//! Single-card AILogic$ values recognized from compiled instructions:
//! ChangeZoneAi's BeforeCombat for a graveyard return (Goryo's Vengeance),
//! SurpriseBlock (Surprise Deployment) and PriorityOptionalCost (Capsize,
//! with the cost check in optional.rs), ShuffleAi's OwnMain2 (Urza, Lord
//! High Artificer) and Always (Mind's Desire) and the number chosen by CountersMoveAi for counters
//! moved onto the source (Aetherborn Marauder). See NOTICE.md.
use super::change_zone::{self, Change};
use super::*;
use ironsmith::effects::{
    ChooseObjectsEffect, ExileTopOfLibraryEffect, GrantPlayTaggedEffect, MayEffect,
    MoveCountersEffect, ReturnToHandEffect, ScheduleDelayedTriggerEffect, SequenceEffect,
    ShuffleLibraryEffect, continuous::ApplyContinuousEffect,
};
use ironsmith_core::effect::CounterMoveAmount;

// Every instruction of a program in order, looking through sequences.
fn flat(program: &ResolutionProgram) -> Vec<&Effect> {
    fn walk<'a>(e: &'a Effect, out: &mut Vec<&'a Effect>, depth: u8) {
        let e = cards::instruction(e);
        if depth < 16
            && let Some(seq) = e.downcast_ref::<SequenceEffect>()
        {
            for child in &seq.effects {
                walk(child, out, depth + 1);
            }
            return;
        }
        out.push(e);
    }
    let mut out = vec![];
    for e in program.segments.iter().flat_map(|s| &s.default_effects) {
        walk(e, &mut out, 0);
    }
    out
}

fn delayed(program: &ResolutionProgram) -> Vec<&ScheduleDelayedTriggerEffect> {
    flat(program)
        .into_iter()
        .filter_map(|e| e.downcast_ref::<ScheduleDelayedTriggerEffect>())
        .collect()
}

// A haste grant to the arrival: the creature is meant to attack this turn.
fn hasty(program: &ResolutionProgram) -> bool {
    flat(program).iter().any(|e| {
        e.downcast_ref::<ApplyContinuousEffect>()
            .is_some_and(|x| match &x.modification {
                Some(ironsmith::Modification::AddAbility(grant)) => grant.id() == Key::Haste,
                _ => false,
            })
    })
}

// AILogic$ BeforeCombat on a graveyard return: the creature returns with
// haste and leaves at the next end step (Goryo's Vengeance).
fn before_combat(program: &ResolutionProgram) -> bool {
    change_zone::shape(program)
        == Some(Change::Grave {
            to: Zone::Battlefield,
        })
        && hasty(program)
        && !delayed(program).is_empty()
}

// AILogic$ SurpriseBlock: a creature put from hand onto the battlefield
// without haste that returns or leaves at the next end step can only
// block (Surprise Deployment).
fn surprise_block(program: &ResolutionProgram) -> Option<&ChooseObjectsEffect> {
    if !matches!(change_zone::shape(program), Some(Change::FromHand { .. }))
        || hasty(program)
        || delayed(program).is_empty()
    {
        return None;
    }
    flat(program).into_iter().find_map(|e| {
        e.downcast_ref::<MayEffect>()?
            .effects
            .iter()
            .find_map(|x| cards::instruction(x).downcast_ref::<ChooseObjectsEffect>())
    })
}

// ShuffleAi.canPlay for a program that starts by shuffling our library.
enum Shuffle {
    // AILogic$ OwnMain2 (Urza, Lord High Artificer): only in our second
    // main phase.
    OwnMain2,
    // AILogic$ Always (Mind's Desire): played for the subability.
    Always,
    // No logic (Hazoret's Undying Fury, Magus of the Mind): CantPlayAi.
    Never,
}

// The scripted shapes: shuffle our library, exile its top card and grant
// its play until end of turn. Urza's {5} ability is OwnMain2 and the spell
// form (Mind's Desire) is Always. Every other shuffle-first program (more
// than one card, X cards, a sacrifice or tap cost) is never played.
fn shuffle_logic(
    program: &ResolutionProgram,
    activation: Option<&ironsmith::ability::ActivatedAbility>,
) -> Option<Shuffle> {
    let effects = flat(program);
    let first = effects.first()?.downcast_ref::<ShuffleLibraryEffect>()?;
    if first.player != ironsmith::PlayerFilter::You {
        return None;
    }
    let single = effects.get(1).is_some_and(|e| {
        e.downcast_ref::<ExileTopOfLibraryEffect>()
            .is_some_and(|x| {
                x.player == ironsmith::PlayerFilter::You && x.count.constant_integer() == Some(1)
            })
    });
    let grant = effects[1..]
        .iter()
        .any(|e| e.downcast_ref::<GrantPlayTaggedEffect>().is_some());
    Some(match activation {
        _ if !single || !grant => Shuffle::Never,
        None => Shuffle::Always,
        Some(act) if act.mana_cost.costs().iter().all(|c| c.is_mana_cost()) => Shuffle::OwnMain2,
        Some(_) => Shuffle::Never,
    })
}

/// SpellAbilityAi.checkPhaseRestrictions and checkAiLogic for the logics
/// above. None defers to the general strategy.
#[allow(clippy::too_many_arguments)]
pub(super) fn score(
    g: &GameState,
    p: PlayerId,
    id: ObjectId,
    program: &ResolutionProgram,
    instant: bool,
    activation: Option<&ironsmith::ability::ActivatedAbility>,
    plan: &mut Plan,
    memory: &mut Memory,
) -> Option<i32> {
    if let Some(logic) = shuffle_logic(program, activation) {
        let main2 = g.turn.active_player == p && g.turn.phase == Phase::NextMain;
        return Some(match logic {
            Shuffle::Always => 450,
            Shuffle::OwnMain2 if main2 => 450,
            _ => 0,
        });
    }
    if before_combat(program) {
        // !phase.isAfter(COMBAT_BEGIN), on either turn.
        if !(matches!(g.turn.phase, Phase::Beginning | Phase::FirstMain)
            || g.turn.step == Some(Step::BeginCombat))
        {
            return Some(0);
        }
        // The delayed exile marks the spell as an exile sequence; Forge
        // asks ChangeZoneAi's known-origin logic for the target.
        let saved = std::mem::take(&mut plan.strategy);
        let result = change_zone::score(g, p, id, program, instant, activation, plan, memory);
        plan.strategy = saved;
        if result.is_none() {
            // No legal target: nothing would return.
            let reqs = ironsmith::game_loop::extract_target_requirements_from_program_with_modes(
                g,
                program,
                p,
                Some(id),
                None,
            );
            if reqs.iter().all(|r| r.legal_targets.is_empty()) {
                return Some(0);
            }
        }
        return result;
    }
    if let Some(choice) = surprise_block(program) {
        if g.turn.phase != Phase::Combat || matches!(g.turn.step, None | Some(Step::BeginCombat)) {
            return Some(0);
        }
        // hiddenOriginCanPlayAI: no valid card in hand.
        use ironsmith::object::{AttachmentTarget, AuraAttachmentFilterRuntimeExt as _};
        let ctx = g.filter_context_for(p, Some(id));
        let filter = ironsmith_core::AuraAttachmentFilter::Object(choice.filter.clone());
        if !g.players[p.index()]
            .hand
            .iter()
            .any(|&x| x != id && filter.matches_target(AttachmentTarget::Object(x), &ctx, g))
        {
            return Some(0);
        }
        return None;
    }
    if activation.is_none()
        && flat(program)
            .first()
            .and_then(|e| e.downcast_ref::<ReturnToHandEffect>())
            .is_some_and(|r| r.spec.is_target())
        && let Some(o) = g.object(id)
        && !optional::priority(g, p, id, o, memory)
    {
        return Some(0);
    }
    None
}

/// CountersMoveAi.chooseNumber returns the maximum for every donor the
/// AI chooses, and both FromValid and the default card choice take every
/// donor: "move any number of counters from other permanents onto this".
pub(in crate::forge) fn number(g: &GameState, c: &NumberContext) -> Option<u32> {
    if c.is_x_value {
        return None;
    }
    let o = g.object(c.source?)?;
    o.abilities
        .iter()
        .filter_map(|a| match &a.kind {
            AbilityKind::Triggered(t) => Some(&t.effects),
            AbilityKind::Activated(act) => Some(&act.effects),
            _ => None,
        })
        .flat_map(flat)
        .any(|e| {
            e.downcast_ref::<MoveCountersEffect>().is_some_and(|m| {
                m.count == CounterMoveAmount::AnyNumber
                    && !m.from.is_target()
                    && matches!(m.to.base(), ironsmith::ChooseSpec::Source)
            })
        })
        .then_some(c.max)
}
