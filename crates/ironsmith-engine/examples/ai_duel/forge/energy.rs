// SPDX-License-Identifier: GPL-3.0-or-later
//! SpecialCardAi.ElectrostaticPummeler. Predict every affordable doubling
//! but buy one at a time, rechecking the combat and stack at each priority.
use super::*;
use ironsmith::{
    Value,
    ability::ActivatedAbility,
    combat_state::{AttackTarget, defending_player_for_attack_target},
    effects::continuous::{ApplyContinuousEffect, RuntimeModification as R},
    object::CounterType,
};

pub(super) fn matches(a: &ActivatedAbility) -> bool {
    a.mana_cost.costs().iter().any(|c|matches!(c.compiled_model(),Some(ironsmith_core::Cost::Energy(n)) if n.constant_integer()==Some(3)) ||
        c.effect_ref().and_then(|e|cards::instruction(e).downcast_ref::<ironsmith::effects::PayEnergyEffect>())
            .is_some_and(|cost|cost.amount.constant_integer()==Some(3))) &&
        a.effects.segments.iter().flat_map(|s|&s.default_effects).any(|e|
            cards::instruction(e).downcast_ref::<ApplyContinuousEffect>().is_some_and(|e|
                e.until==ironsmith::Until::EndOfTurn && matches!(e.runtime_modifications.as_slice(),
                    [R::ModifyPowerToughness{power,toughness}] if matches!(power.unhinted(),Value::SourcePower) &&
                    matches!(toughness.unhinted(),Value::SourcePower))))
}

pub(super) fn pump(g: &GameState, p: PlayerId, id: ObjectId, memory: &mut Memory) -> bool {
    let energy = g.players[p.index()].energy_counters;
    if energy < 3 {
        return false;
    }
    let mut remember = || {
        if !memory.attackers.contains(&id) {
            memory.attackers.push(id)
        }
    };
    let source = body(g, id);
    let marked = g.damage_on(id).min(10000) as i32;
    let damage = source.power;
    let health = source.life + marked;
    let factor = 1i32 << (energy / 3).min(30);
    let power = damage.saturating_mul(factor);
    let toughness = health.saturating_mul(factor);
    let remaining = toughness.saturating_sub(marked);
    if let Some(n) = spell::threat::top_damage(g, id)
        && !source.protected
        && !source.shield
        && source.life <= n
        && remaining > n
    {
        return true;
    }
    if power == 0
        || [
            Key::PreventAllDamageDealtByThisPermanent,
            Key::PreventAllDamageDealtToAndByThisPermanent,
            Key::PreventAllCombatDamageDealtByThisPermanent,
        ]
        .into_iter()
        .any(|k| g.object_has_static_ability_id(id, k))
    {
        return false;
    }
    if g.turn.step == Some(Step::BeginCombat) {
        let foe = weakest(g, p);
        let mut blockers = g
            .battlefield
            .iter()
            .copied()
            .filter(|&b| {
                g.current_controller(b) == Some(foe.id)
                    && !g.is_tapped(b)
                    && g.can_block(b)
                    && g.calculated_card_types(b).contains(&CardType::Creature)
                    && combat::legal_block(g, id, b)
            })
            .peekable();
        if blockers.peek().is_none()
            || source.trample
                && power.saturating_sub(
                    blockers
                        .map(|b| g.calculated_toughness(b).unwrap_or_default())
                        .fold(0i32, i32::saturating_add),
                ) >= foe.life
        {
            remember();
        }
        return false;
    }
    if g.turn.step != Some(Step::DeclareBlockers) {
        return false;
    }
    let Some(combat) = &g.combat else {
        return false;
    };
    let attack = combat.attackers.iter().find(|a| a.creature == id);
    let opposition = if attack.is_some() {
        combat.blockers.get(&id).cloned().unwrap_or_default()
    } else {
        let attackers = combat
            .blockers
            .iter()
            .filter_map(|(&a, bs)| bs.contains(&id).then_some(a))
            .collect::<Vec<_>>();
        if attackers.is_empty() {
            return false;
        }
        attackers
    };
    let mut opp_power = 0i32;
    let mut opp_life = 0i32;
    let mut first = false;
    let mut protected = true;
    for &opp in &opposition {
        let b = body(g, opp);
        opp_power = opp_power.saturating_add(b.power);
        opp_life = opp_life.saturating_add(g.calculated_toughness(opp).unwrap_or_default());
        first |= b.first || b.double;
        protected &= b.protected || b.shield;
    }
    let through = power.saturating_sub(opp_life);
    let connects = opposition.is_empty() || source.trample;
    if let Some(a) = attack {
        if let AttackTarget::Planeswalker(walker) = a.target {
            let loyalty = g
                .counter_count(walker, CounterType::Loyalty)
                .min(i32::MAX as u32) as i32;
            let unblocked = combat
                .attackers
                .iter()
                .filter(|other| {
                    other.target == a.target && !combat.blocked_attackers.contains(&other.creature)
                })
                .map(|other| body(g, other.creature).power)
                .fold(0i32, i32::saturating_add);
            if unblocked >= opp_life.saturating_add(loyalty) {
                return false;
            }
            if connects && through >= loyalty {
                return true;
            }
        }
        if let Some(foe) = defending_player_for_attack_target(g, &a.target)
            && ((connects && through > g.players[foe.index()].life / 2)
                || (source.trample && through > 0 && toughness > opp_power))
        {
            remember();
            return true;
        }
    }
    let safe = source.protected || source.shield;
    if first && remaining <= opp_power && !safe {
        return false;
    }
    if power < opp_life && (!safe || remaining <= opp_power) {
        return false;
    }
    if damage > opp_life && health > opp_power {
        return false;
    }
    let wither = source.infect || g.object_has_static_ability_id(id, Key::Wither);
    !(protected && !source.trample && !wither && power <= opp_life)
}
