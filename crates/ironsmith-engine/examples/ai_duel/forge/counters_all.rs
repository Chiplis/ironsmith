// SPDX-License-Identifier: GPL-3.0-or-later
//! CountersPutAllAi. The shape comes from compiled instructions: counters
//! put on each object of a filter. Forge's IsCurse marks the -1/-1
//! placements. The AILogic values are read from the activation:
//! OwnCreatsAndOtherPWs is a loyalty ability that also puts loyalty
//! counters on our other planeswalkers. AtOppEOT is an activation whose
//! cost taps or sacrifices other creatures, or whose noncreature, nonland
//! source does not tap. Other activations wait like AtEOTOrBlock for an
//! end step or a declare blockers step. See NOTICE.md.
use super::*;
use ironsmith::{
    ChooseSpec, Effect, ObjectFilter,
    ability::{ActivatedAbility, ActivationTiming},
    effect::Value,
    effects::{
        EffectContext, ForEachObject, MayEffect, PutCountersEffect, TagMatchingObjectsEffect,
        TaggedEffect,
        helpers::resolve_objects_from_spec,
    },
    object::CounterType,
    resolution::ResolutionProgram,
};

const PLAY: i32 = 600;

struct Placement {
    filter: ObjectFilter,
    counter: CounterType,
    amount: Value,
}

// The instructions under compiler tags and sequences.
fn unwrap(e: &Effect) -> &Effect {
    let mut e = cards::instruction(e);
    for _ in 0..8 {
        match e.downcast_ref::<TaggedEffect>() {
            Some(t) => e = cards::instruction(&t.effect),
            None => break,
        }
    }
    e
}

fn placement(e: &Effect) -> Option<Placement> {
    let each = unwrap(e).downcast_ref::<ForEachObject>()?;
    let [inner] = each.effects.as_slice() else {
        return None;
    };
    let put = cards::instruction(inner).downcast_ref::<PutCountersEffect>()?;
    matches!(put.target.base(), ChooseSpec::Iterated).then(|| Placement {
        filter: each.filter.clone(),
        counter: put.counter_type,
        amount: put.amount.clone(),
    })
}

// The leading placement and any further ones of the same program.
fn read(effects: &[Effect]) -> Option<Vec<Placement>> {
    let first = placement(effects.first()?)?;
    let mut all = vec![first];
    all.extend(effects[1..].iter().filter_map(placement));
    Some(all)
}

fn program_effects(program: &ResolutionProgram) -> Vec<Effect> {
    program
        .segments
        .iter()
        .flat_map(|s| &s.default_effects)
        // The instructed set is named before the counters are placed.
        .filter(|e| {
            cards::instruction(e)
                .downcast_ref::<TagMatchingObjectsEffect>()
                .is_none()
        })
        .cloned()
        .collect()
}

#[derive(Clone, Copy, PartialEq)]
enum Logic {
    None,
    AtEOTOrBlock,
    AtOppEOT,
    OwnCreatsAndOtherPWs,
}

fn logic(g: &GameState, id: ObjectId, act: &ActivatedAbility, all: &[Placement]) -> Logic {
    if act.is_loyalty_ability {
        let walkers = all.iter().skip(1).any(|x| {
            x.counter == CounterType::Loyalty
                && x.filter.card_types.contains(&CardType::Planeswalker)
        });
        return if walkers {
            Logic::OwnCreatsAndOtherPWs
        } else {
            Logic::None
        };
    }
    // No Forge script pairs AtEOTOrBlock or AtOppEOT with SorcerySpeed, and
    // neither window is reachable at sorcery speed.
    if act.timing != ActivationTiming::AnyTime {
        return Logic::None;
    }
    let parts = costs::components(act.mana_cost.costs());
    let creatures =
        |f: &ObjectFilter| f.card_types.is_empty() || f.card_types.contains(&CardType::Creature);
    let ties_creatures = parts.iter().any(|x| match x {
        costs::Part::TapOther(..) => true,
        costs::Part::Sacrifice(f, _) => creatures(f),
        _ => false,
    });
    let types = g.calculated_card_types(id);
    let taps = parts.iter().any(|x| matches!(x, costs::Part::Tap));
    if ties_creatures
        || !taps && !types.contains(&CardType::Creature) && !types.contains(&CardType::Land)
    {
        Logic::AtOppEOT
    } else {
        Logic::AtEOTOrBlock
    }
}

fn hits(g: &GameState, p: PlayerId, id: ObjectId, filter: &ObjectFilter) -> Vec<ObjectId> {
    let mut decisions = ironsmith::decision::SelectFirstDecisionMaker;
    let context = EffectContext::new(id, p, &mut decisions);
    let found = resolve_objects_from_spec(g, &ChooseSpec::All(filter.clone()), &context)
        .unwrap_or_default();
    g.battlefield
        .iter()
        .copied()
        .filter(|b| found.contains(b))
        .collect()
}

// CountersPutAllAi.checkApiLogic, after the phase restrictions.
fn willing(
    g: &GameState,
    p: PlayerId,
    id: ObjectId,
    all: &[Placement],
    logic: Logic,
    amount: i32,
) -> bool {
    let opp = weakest(g, p).id;
    let affected: Vec<ObjectId> = if logic == Logic::OwnCreatsAndOtherPWs {
        let mut list = vec![];
        for x in all {
            for b in hits(g, p, id, &x.filter) {
                if !list.contains(&b) {
                    list.push(b);
                }
            }
        }
        list
    } else {
        hits(g, p, id, &all[0].filter)
    };
    let ours: Vec<_> = affected
        .iter()
        .copied()
        .filter(|&b| g.current_controller(b) == Some(p))
        .collect();
    let theirs: Vec<_> = affected
        .iter()
        .copied()
        .filter(|&b| opp != p && g.current_controller(b) == Some(opp))
        .collect();
    if logic == Logic::AtEOTOrBlock
        && g.turn.step != Some(Step::End)
        && g.turn.step != Some(Step::DeclareBlockers)
    {
        return false;
    }
    match all[0].counter {
        CounterType::MinusOneMinusOne => {
            theirs
                .iter()
                .filter(|&&c| g.calculated_toughness(c).unwrap_or(0) <= amount)
                .count()
                > 2
        }
        _ => theirs.len() < ours.len(),
    }
}

/// CountersPutAllAi.canPlay for a spell or an activated ability whose
/// program begins with a mass counter placement.
#[allow(clippy::too_many_arguments)]
pub(super) fn score(
    g: &GameState,
    p: PlayerId,
    id: ObjectId,
    program: &ResolutionProgram,
    act: Option<&ActivatedAbility>,
    plan: &mut Plan,
    memory: &mut Memory,
) -> Option<i32> {
    let all = read(&program_effects(program))?;
    let logic = act.map_or(Logic::None, |a| logic(g, id, a, &all));
    if logic == Logic::AtOppEOT {
        let next = g
            .upcoming_turn_player()
            .or_else(|| g.next_player_in_game_after(g.turn.active_player));
        if g.turn.step != Some(Step::End) || next != Some(p) {
            return Some(0);
        }
    }
    let amount = match &all[0].amount {
        // ComputerUtilCost.getMaxXValue.
        Value::X => {
            let x = choices::payable_x(g, p, id, 99, Some(memory)).unwrap_or(0);
            plan.pay_x = Some(x);
            x as i32
        }
        v => v
            .constant_integer()
            .map_or(1, |n| n.clamp(-10000, 10000) as i32),
    };
    if !willing(g, p, id, &all, logic, amount) {
        return Some(0);
    }
    // willPayCosts: sacrifices and life payments of the activation.
    let parts = act
        .map(|a| costs::components(a.mana_cost.costs()))
        .unwrap_or_default();
    if parts
        .iter()
        .any(|x| matches!(x, costs::Part::Sacrifice(..)))
        && !costs::sacrifice_ok(g, p, id, &parts, true, memory)
    {
        return Some(0);
    }
    let life = parts
        .iter()
        .map(|x| match x {
            costs::Part::Life(n) => *n as i32,
            _ => 0,
        })
        .sum::<i32>();
    if life > 0 && g.players[p.index()].life - life < 4 {
        return Some(0);
    }
    Some(PLAY)
}

// The optional trigger being resolved, or the source's first one.
fn trigger_effects(g: &GameState, id: ObjectId) -> Option<Vec<Effect>> {
    if let Some(entry) = g
        .stack
        .iter()
        .rev()
        .find(|s| s.ability_id == Some(id) || s.object_id == id)
    {
        return entry.ability_effects.as_ref().map(program_effects);
    }
    let o = g.object(id)?;
    o.abilities.iter().find_map(|a| match &a.kind {
        AbilityKind::Triggered(t) => Some(program_effects(&t.effects)),
        _ => None,
    })
}

/// doTriggerNoCost for an optional mass counter placement: without
/// targets the trigger is played when canPlay accepts it.
pub(super) fn confirm(g: &GameState, p: PlayerId, id: ObjectId) -> Option<bool> {
    let effects = trigger_effects(g, id)?;
    let may = cards::instruction(effects.first()?).downcast_ref::<MayEffect>()?;
    let all = read(&may.effects)?;
    let amount = all[0].amount.constant_integer()?.clamp(-10000, 10000) as i32;
    Some(willing(g, p, id, &all, Logic::None, amount))
}
