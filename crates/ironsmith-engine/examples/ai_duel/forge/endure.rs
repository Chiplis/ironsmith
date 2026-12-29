// SPDX-License-Identifier: GPL-3.0-or-later
//! EndureAi. Endure compiles to a counters-else-token mode choice whose
//! first mode puts +1/+1 counters on the permanent and whose second mode
//! creates a white Spirit token. canPlay sizes an X paid with life, and
//! shouldPutCounters chooses the mode. See NOTICE.md.
use super::*;
use ironsmith::{
    ChooseSpec, Effect,
    ability::ActivatedAbility,
    card::PtValue,
    combat_state::AttackTarget,
    effect::Value,
    effects::{ChooseModeEffect, CreateTokenEffect, PayLifeEffect, PutCountersEffect},
    object::{CounterType, ObjectKind},
    resolution::ResolutionProgram,
};
use ironsmith_core::effect_capabilities::EffectKind;

const PLAY: i32 = 600;

struct Endure {
    amount: Value,
    token: ironsmith::CardDefinition,
}

fn token(e: &Effect, depth: u8) -> Option<ironsmith::CardDefinition> {
    if depth >= 32 {
        return None;
    }
    let e = cards::instruction(e);
    if let Some(t) = e.downcast_ref::<CreateTokenEffect>() {
        return Some(t.token.clone());
    }
    let mut found = None;
    e.visit_child_effects(&mut |child| {
        if found.is_none() {
            found = token(child, depth + 1);
        }
    });
    found
}

// The endure instruction leading a program. Fabricate shares the
// counters-else-token shape, but its token is a Servo, not a Spirit.
// "It" names the triggering object, which is the host when the ability
// triggers on its own source.
fn read(program: &ResolutionProgram, host_triggers: bool) -> Option<Endure> {
    let first = program
        .segments
        .iter()
        .flat_map(|s| &s.default_effects)
        .find(|e| cards::instruction(e).0.effect_kind() != EffectKind::TagTriggeringObjectEffect)?;
    let choice = cards::instruction(first).downcast_ref::<ChooseModeEffect>()?;
    let [counters, spirit] = choice.modes.as_slice() else {
        return None;
    };
    if !choice.endure {
        return None;
    }
    let [put] = counters.effects.as_slice() else {
        return None;
    };
    let put = cards::instruction(put).downcast_ref::<PutCountersEffect>()?;
    if put.counter_type != CounterType::PlusOnePlusOne
        || !match put.target.base() {
            ChooseSpec::Source => true,
            ChooseSpec::Tagged(tag) => host_triggers && tag.as_str() == "triggering",
            _ => false,
        }
    {
        return None;
    }
    let token = spirit.effects.iter().find_map(|e| token(e, 0))?;
    token
        .card
        .subtypes
        .contains(&ironsmith::Subtype::Spirit)
        .then(|| Endure {
            amount: put.amount.clone(),
            token,
        })
}

fn creature(g: &GameState, id: ObjectId) -> bool {
    g.calculated_card_types(id).contains(&CardType::Creature)
}

// ComputerUtilCard.isUselessCreature.
fn useless(g: &GameState, p: PlayerId, id: ObjectId) -> bool {
    let Some(o) = g.object(id) else { return true };
    if !creature(g, id) {
        return false;
    }
    (g.object_has_static_ability_id(id, Key::CantAttack)
        && g.object_has_static_ability_id(id, Key::CantBlock))
        || (g.is_tapped(id) && g.object_has_static_ability_id(id, Key::DoesntUntap))
        || (o.owner == p
            && g.current_controller(id)
                .is_some_and(|c| g.are_opponents(p, c)))
}

// CombatUtil.canAttack: the basic checks do not ask whose turn it is.
fn can_attack(g: &GameState, id: ObjectId) -> bool {
    let after_attackers = match g.turn.phase {
        Phase::Combat => !matches!(
            g.turn.step,
            None | Some(Step::BeginCombat | Step::DeclareAttackers)
        ),
        Phase::NextMain | Phase::Ending => true,
        _ => false,
    };
    let Some(o) = g.object(id) else { return false };
    creature(g, id)
        && !g.is_tapped(id)
        && !g.is_phased_out(id)
        && !after_attackers
        && g.can_attack(id)
        && !o.has_static_ability_id(Key::Defender)
        && !o.has_static_ability_id(Key::CantAttack)
        && (!g.is_summoning_sick(id) || o.has_static_ability_id(Key::Haste))
}

// EndureAi.shouldPutCounters.
fn should_put_counters(
    g: &GameState,
    p: PlayerId,
    id: ObjectId,
    amount: u32,
    spirit: &ironsmith::CardDefinition,
    memory: &mut Memory,
) -> bool {
    if useless(g, p, id) {
        return false;
    }
    let mut copy = g.clone();
    if amount > 0 {
        copy.add_counters(id, CounterType::PlusOnePlusOne, amount);
    }
    if let Some(target) = g.combat.as_ref().and_then(|c| {
        c.attackers
            .iter()
            .find(|a| a.creature == id)
            .map(|a| a.target.clone())
    }) {
        let defender = match target {
            AttackTarget::Player(q) => Some(q),
            AttackTarget::Planeswalker(w) | AttackTarget::Battle(w) => g.current_controller(w),
            _ => None,
        };
        return defender
            .is_some_and(|q| g.can_lose_life(q) && state::can_survive(g, &copy, id, q, memory));
    }
    if can_attack(&copy, id) {
        for q in opponents(g, p).map(|o| o.id).collect::<Vec<_>>() {
            if g.can_lose_life(q) && state::can_survive(g, &copy, id, q, memory) {
                return true;
            }
        }
    }
    let counters = body(&copy, id).value;
    let mut board = g.clone();
    let spawned = board.create_object_from_definition(spirit, p, Zone::Battlefield);
    if let Some(o) = board.object_mut(spawned) {
        o.kind = ObjectKind::Token;
        o.base_power = Some(PtValue::Fixed(amount as i32));
        o.base_toughness = Some(PtValue::Fixed(amount as i32));
    }
    if !creature(&board, spawned) || board.calculated_toughness(spawned).unwrap_or(0) < 1 {
        return false;
    }
    body(&board, spawned).value < counters
}

fn program(g: &GameState, id: ObjectId) -> Option<(Endure, Option<u32>)> {
    if let Some(entry) = g
        .stack
        .iter()
        .rev()
        .find(|s| s.ability_id == Some(id) || s.object_id == id)
    {
        let host_triggers = entry
            .triggering_event
            .as_ref()
            .is_some_and(|event| event.object_id() == Some(id));
        return Some((
            read(entry.ability_effects.as_ref()?, host_triggers)?,
            entry.x_value,
        ));
    }
    let o = g.object(id)?;
    o.abilities.iter().find_map(|a| match &a.kind {
        AbilityKind::Triggered(t) => {
            let trigger = t.trigger.display();
            let host_triggers = trigger.starts_with("When this") || trigger.starts_with("Whenever this");
            read(&t.effects, host_triggers).map(|e| (e, None))
        }
        AbilityKind::Activated(act) => read(&act.effects, false).map(|e| (e, None)),
        _ => None,
    })
}

/// EndureAi.confirmAction: the counters mode when shouldPutCounters
/// agrees, the Spirit otherwise.
pub(super) fn option(
    g: &GameState,
    c: &SelectOptionsContext,
    memory: &mut Memory,
) -> Option<usize> {
    if c.max != 1 || c.options.len() != 2 || c.options.iter().any(|o| !o.legal) {
        return None;
    }
    let id = c.source?;
    let (endure, x) = program(g, id)?;
    let amount = match endure.amount {
        Value::X => x?,
        v => v.constant_integer()?.max(0) as u32,
    };
    let counters = should_put_counters(g, c.player, id, amount, &endure.token, memory);
    Some(c.options[usize::from(!counters)].index)
}

/// EndureAi.canPlay for an activated endure. An X paid with life waits
/// for the second main phase and keeps the life total above the danger
/// threshold.
pub(super) fn activate(
    g: &GameState,
    p: PlayerId,
    _id: ObjectId,
    act: &ActivatedAbility,
    plan: &mut Plan,
    memory: &mut Memory,
) -> Option<i32> {
    let endure = read(&act.effects, false)?;
    let life_x = act.mana_cost.costs().iter().any(|c| {
        c.effect_ref().is_some_and(|e| {
            cards::instruction(e)
                .downcast_ref::<PayLifeEffect>()
                .is_some_and(|pay| matches!(pay.amount, Value::X))
        })
    });
    let life = g.players[p.index()].life;
    if matches!(endure.amount, Value::X) && life_x {
        if g.turn.phase != Phase::NextMain {
            return Some(0);
        }
        let danger = memory.profile.settings().danger.0;
        if life <= danger {
            return Some(0);
        }
        // ComputerUtilMana.getAvailableManaEstimate, less one.
        let mana = crate::interaction::mana_up(g, p.index()) as i32 - 1;
        let x = mana.min(life - danger);
        if x <= 0 {
            return Some(0);
        }
        plan.pay_x = Some(x as u32);
        // ComputerUtilCost.checkLifeCost reads the X life payment before
        // X is announced, so it never refuses this payment.
        return Some(PLAY);
    }
    let paid = costs::components(act.mana_cost.costs())
        .iter()
        .map(|x| match x {
            costs::Part::Life(n) => *n as i32,
            _ => 0,
        })
        .sum::<i32>();
    Some(if paid > 0 && life - paid < 4 { 0 } else { PLAY })
}
