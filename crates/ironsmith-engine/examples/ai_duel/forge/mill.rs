// SPDX-License-Identifier: GPL-3.0-or-later
//! MillAi: the phase restrictions, the small-library refusal, targetAI,
//! the X sizing of getNumToDiscard and the triggered choice. The shape is
//! read from the compiled program: who mills, how many cards, and what
//! the ability does with the graveyard afterwards. See NOTICE.md.
use super::*;
use ironsmith::{
    ChooseSpec, Effect, Modification, PlayerFilter, Value,
    ability::{ActivatedAbility, ActivationTiming},
    continuous::EffectTarget,
    effects::{
        ForPlayersEffect, MayEffect, MillEffect, ReturnFromGraveyardToHandEffect, SequenceEffect,
        continuous::{ApplyContinuousEffect, RuntimeModification},
    },
    resolution::ResolutionProgram,
};
use ironsmith_core::effect_capabilities::EffectKind as K;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Who {
    // Defined$ You.
    You,
    // Defined$ Player: each player.
    Each,
    // Defined$ Player.Opponent.
    Opponents,
    // ValidTgts$ Player.
    Target,
}

struct Shape {
    who: Who,
    count: Value,
    // LilianaMill: the ability then returns a creature card from our
    // graveyard to our hand.
    raise_dead: bool,
    // castSpellInMain1: a Pump drawback, always cast in main 1.
    pump: bool,
    // castSpellInMain1: a PumpAll drawback, cast in main 1 only while we
    // control a creature.
    pump_all: bool,
}

impl Shape {
    fn read(program: &ResolutionProgram) -> Option<Self> {
        let mut effects = vec![];
        for e in program.segments.iter().flat_map(|s| &s.default_effects) {
            flatten(e, &mut effects, 0);
        }
        let mut shape: Option<Self> = None;
        for e in effects {
            let kind = e.0.effect_kind();
            if let Some(found) = shape.as_mut() {
                if let Some(may) = e.downcast_ref::<MayEffect>() {
                    found.raise_dead |= may.effects.iter().any(|x| raises_dead(x));
                }
                found.raise_dead |= raises_dead(e);
                found.pump |= kind == K::ModifyPowerToughnessEffect;
                found.pump_all |= kind == K::ModifyPowerToughnessAllEffect;
                if let Some(apply) = e.downcast_ref::<ApplyContinuousEffect>()
                    && pumps(apply)
                {
                    if apply.target_spec.is_some() {
                        found.pump = true;
                    } else if matches!(
                        apply.target,
                        EffectTarget::Filter(_) | EffectTarget::AllCreatures
                    ) {
                        found.pump_all = true;
                    }
                }
                continue;
            }
            if kind == K::TargetOnlyEffect {
                continue;
            }
            let (count, who) = if let Some(mill) = e.downcast_ref::<MillEffect>() {
                let who = match mill.player {
                    PlayerFilter::You => Who::You,
                    PlayerFilter::Target(_) => Who::Target,
                    _ => return None,
                };
                (mill.count.clone(), who)
            } else if let Some(each) = e.downcast_ref::<ForPlayersEffect>() {
                let who = match each.filter {
                    PlayerFilter::Any => Who::Each,
                    PlayerFilter::Opponent => Who::Opponents,
                    _ => return None,
                };
                let [one] = each.effects.as_slice() else {
                    return None;
                };
                let mill = cards::instruction(one).downcast_ref::<MillEffect>()?;
                if mill.player != PlayerFilter::IteratedPlayer {
                    return None;
                }
                (mill.count.clone(), who)
            } else {
                // Another instruction leads: this is not MillAi's ability.
                return None;
            };
            shape = Some(Self {
                who,
                count,
                raise_dead: false,
                pump: false,
                pump_all: false,
            });
        }
        shape
    }

    fn x_paid(&self) -> bool {
        // NumCards$ X or Z (SVar$X/Times.N) with X paid.
        matches!(self.count.unhinted(), Value::X | Value::XTimes(_))
    }
}

// A continuous P/T change or keyword grant: PumpAi's and PumpAllAi's
// effects.
fn pumps(apply: &ApplyContinuousEffect) -> bool {
    matches!(
        apply.modification,
        Some(Modification::AddAbility(_) | Modification::AddAbilityGeneric(_))
    ) || apply.runtime_modifications.iter().any(|m| {
        matches!(
            m,
            RuntimeModification::ModifyPowerToughness { .. }
                | RuntimeModification::ModifyPower { .. }
                | RuntimeModification::ModifyToughness { .. }
        )
    })
}

fn flatten<'a>(e: &'a Effect, out: &mut Vec<&'a Effect>, depth: u8) {
    if depth >= 32 {
        return;
    }
    let e = cards::instruction(e);
    if let Some(seq) = e.downcast_ref::<SequenceEffect>() {
        for child in &seq.effects {
            flatten(child, out, depth + 1);
        }
    } else {
        out.push(e);
    }
}

// A creature card returned from our own graveyard to our hand.
fn raises_dead(e: &Effect) -> bool {
    let e = cards::instruction(e);
    e.downcast_ref::<ReturnFromGraveyardToHandEffect>()
        .is_some_and(|r| {
            matches!(r.target.base(), ChooseSpec::Object(f)
                if f.zone == Some(Zone::Graveyard)
                    && f.card_types.contains(&CardType::Creature))
        })
}

// PhaseType.isBefore(MAIN2), for either player's turn.
fn before_main2(g: &GameState) -> bool {
    matches!(
        g.turn.phase,
        Phase::Beginning | Phase::FirstMain | Phase::Combat
    )
}

// ai.getCreaturesInPlay() is not empty.
fn creatures_in_play(g: &GameState, p: PlayerId) -> bool {
    g.battlefield.iter().any(|&c| {
        g.controller_of_id(c) == Some(p) && g.calculated_card_types(c).contains(&CardType::Creature)
    })
}

// The opponent's end step before our turn.
fn our_eot(g: &GameState, p: PlayerId) -> bool {
    g.turn.step == Some(Step::End) && g.upcoming_turn_player() == Some(p)
}

fn library(g: &GameState, who: PlayerId) -> i64 {
    g.players[who.index()].library.len() as i64
}

// The number of cards an ability mills, as AbilityUtils.calculateAmount
// computes it before X is paid.
fn amount(g: &GameState, p: PlayerId, id: ObjectId, count: &Value) -> i64 {
    if matches!(count.unhinted(), Value::X) {
        return 0;
    }
    let ctx = ironsmith::effects::EffectContext::new_default(id, p);
    ironsmith::effects::helpers::resolve_value(g, count, &ctx).unwrap_or(0) as i64
}

/// MillAi.targetAI. None when no legal choice satisfies it; Some(None)
/// when the requirement allows no target.
fn target(
    g: &GameState,
    p: PlayerId,
    id: ObjectId,
    shape: &Shape,
    legal: &[Target],
    min_targets: usize,
    mandatory: bool,
) -> Option<Option<PlayerId>> {
    let cards = amount(g, p, id, &shape.count);
    let mut list: Vec<(PlayerId, i64)> = vec![];
    for q in opponents(g, p) {
        if !legal.contains(&Target::Player(q.id)) {
            continue;
        }
        // A fixed or dynamic amount of zero is useless. X is still unpaid.
        if cards <= 0 && !shape.x_paid() {
            continue;
        }
        let size = q.library.len() as i64;
        if size == 0 {
            continue;
        }
        if cards >= size {
            return Some(Some(q.id));
        }
        list.push((q.id, cards));
    }
    if list.is_empty() {
        if mandatory && min_targets > 0 && legal.contains(&Target::Player(p)) {
            return Some(Some(p));
        }
        return (min_targets == 0).then_some(None);
    }
    // Collections.max over a HashMap. Ties keep the first seat.
    let best = list.iter().map(|&(_, n)| n).max()?;
    list.into_iter()
        .find(|&(_, n)| n == best)
        .map(|(who, _)| Some(who))
}

/// MillAi.getNumToDiscard: the largest affected library, keeping five
/// cards of our own when we mill too, within the payable X.
fn num_to_discard(
    g: &GameState,
    p: PlayerId,
    id: ObjectId,
    shape: &Shape,
    chosen: Option<PlayerId>,
    memory: &mut Memory,
) -> i64 {
    let affected: Vec<PlayerId> = match shape.who {
        Who::Target => chosen.into_iter().collect(),
        Who::You => vec![p],
        Who::Each => g
            .players
            .iter()
            .filter(|q| q.is_in_game())
            .map(|q| q.id)
            .collect(),
        Who::Opponents => opponents(g, p).map(|q| q.id).collect(),
    };
    let Some(mut cards) = affected.iter().map(|&q| library(g, q)).max() else {
        return 0;
    };
    if affected.contains(&p) {
        cards = cards.min(library(g, p) - 5);
    }
    match payable_x(g, p, id, 99, Some(memory)) {
        Some(max) => cards.min(i64::from(max)),
        None => cards,
    }
}

/// MillAi.canPlayAI for a spell or an activated ability. None for
/// programs that MillAi does not handle.
pub(super) fn score(
    g: &GameState,
    p: PlayerId,
    id: ObjectId,
    program: &ResolutionProgram,
    activation: Option<&ActivatedAbility>,
    plan: &mut spell::Plan,
    memory: &mut Memory,
) -> Option<i32> {
    let shape = Shape::read(program)?;
    let source = g.object(id)?;
    // checkAiLogic: LilianaMill only mills with a creature card to return.
    if shape.raise_dead
        && !g.players[p.index()]
            .graveyard
            .iter()
            .any(|&c| g.object(c).is_some_and(|o| o.is_creature()))
    {
        return Some(0);
    }
    // checkPhaseRestrictions.
    let planeswalker = activation.is_some_and(|a| a.is_loyalty_ability);
    let sorcery_speed = match activation {
        Some(a) => a.is_loyalty_ability || a.timing == ActivationTiming::SorcerySpeed,
        None => {
            !source.card_types.contains(&CardType::Instant)
                && !source.has_static_ability_id(Key::Flash)
        }
    };
    let eot = our_eot(g, p);
    if !planeswalker && shape.who == Who::You && !(!sorcery_speed && eot) {
        return Some(0);
    }
    let taps = activation.is_some_and(|a| a.mana_cost.costs().iter().any(|c| c.requires_tap()));
    if source.zone == Zone::Battlefield
        && g.calculated_card_types(id).contains(&CardType::Creature)
        && taps
    {
        if !eot {
            return Some(0);
        }
    } else if before_main2(g) && !(shape.pump || shape.pump_all && creatures_in_play(g, p)) {
        return Some(0);
    }
    // checkApiLogic: keep our library for self and each player mills.
    if matches!(shape.who, Who::You | Who::Each) && library(g, p) < 10 {
        return Some(0);
    }
    let mut chosen = None;
    if shape.who == Who::Target {
        let reqs = ironsmith::game_loop::extract_target_requirements_from_program_with_modes(
            g,
            program,
            p,
            Some(id),
            None,
        );
        let [req] = reqs.as_slice() else {
            return None;
        };
        let Some(who) = target(g, p, id, &shape, &req.legal_targets, req.min_targets, false) else {
            return Some(0);
        };
        chosen = who;
    }
    if shape.x_paid() {
        let x = num_to_discard(g, p, id, &shape, chosen, memory);
        if x <= 0 {
            return Some(0);
        }
        plan.pay_x = Some(x.min(99) as u32);
    }
    if let Some(who) = chosen {
        plan.announcement.targets = Some(vec![Target::Player(who)]);
        plan.prefer_player = Some(who);
    }
    Some(450)
}

/// MillAi.doTriggerNoCost: None declines the trigger, otherwise the
/// targeted player, if any.
// Exercised by the reference comparison. The trigger target prompt does
// not consult it yet.
#[cfg_attr(not(test), allow(dead_code))]
pub(super) fn trigger(
    g: &GameState,
    p: PlayerId,
    id: ObjectId,
    program: &ResolutionProgram,
    mandatory: bool,
) -> Option<Option<PlayerId>> {
    let shape = Shape::read(program)?;
    if shape.who != Who::Target {
        return Some(None);
    }
    let reqs = ironsmith::game_loop::extract_target_requirements_from_program_with_modes(
        g,
        program,
        p,
        Some(id),
        None,
    );
    let [req] = reqs.as_slice() else {
        return None;
    };
    target(
        g,
        p,
        id,
        &shape,
        &req.legal_targets,
        req.min_targets,
        mandatory,
    )
}
