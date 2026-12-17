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

// The energy amount of an activation cost.
fn energy_cost(a: &ActivatedAbility) -> Option<u32> {
    a.mana_cost.costs().iter().find_map(|c| {
        let n = match c.compiled_model() {
            Some(ironsmith_core::Cost::Energy(n)) => n.constant_integer(),
            _ => c
                .effect_ref()
                .and_then(|e| {
                    cards::instruction(e).downcast_ref::<ironsmith::effects::PayEnergyEffect>()
                })
                .and_then(|cost| cost.amount.constant_integer()),
        }?;
        Some(n.clamp(0, u32::MAX as i64) as u32)
    })
}

/// CountersPutAi AILogic PayEnergyConservatively: energy pays for a
/// +1/+1 counter on the source, optionally granting the source hexproof.
pub(super) struct Conservative {
    cost: u32,
    hexproof: bool,
}

impl Conservative {
    pub(super) fn inspect(a: &ActivatedAbility) -> Option<Self> {
        use ironsmith::{ChooseSpec, effects::PutCountersEffect};
        let cost = energy_cost(a)?;
        let mut effects = a
            .effects
            .segments
            .iter()
            .flat_map(|s| &s.default_effects)
            .map(|e| cards::instruction(e));
        let first = effects.next()?.downcast_ref::<PutCountersEffect>()?;
        if first.counter_type != CounterType::PlusOnePlusOne
            || !matches!(first.target.base(), ChooseSpec::Source)
            || first.amount.constant_integer() != Some(1)
        {
            return None;
        }
        let mut hexproof = false;
        for e in effects {
            let grant = e.downcast_ref::<ApplyContinuousEffect>()?;
            let Some(ironsmith::Modification::AddAbility(ability)) = &grant.modification else {
                return None;
            };
            if grant.until != ironsmith::Until::EndOfTurn
                || !matches!(grant.target_spec.as_ref().map(|s| s.base()), Some(ChooseSpec::Source))
                || ability.id() != Key::Hexproof
            {
                return None;
            }
            hexproof = true;
        }
        Some(Self { cost, hexproof })
    }

    pub(super) fn willing(&self, g: &GameState, p: PlayerId, id: ObjectId, memory: &Memory) -> bool {
        let settings = memory.profile.settings();
        let (only_in_combat, only_defensively) = settings.conservative_energy;
        if settings.aggro {
            return true;
        }
        let energy = g.players[p.index()].energy_counters;
        if let Some(combat) = &g.combat {
            if combat.attackers.iter().any(|a| a.creature == id) {
                if !only_defensively {
                    return true;
                }
            } else {
                let blocked: Vec<_> = combat
                    .blockers
                    .iter()
                    .filter(|(_, bs)| bs.contains(&id))
                    .map(|(&a, _)| a)
                    .collect();
                if !blocked.is_empty() {
                    let toughness = |id| g.calculated_toughness(id).unwrap_or_default();
                    let power: i32 = blocked.iter().map(|&a| body(g, a).power).sum();
                    let least = blocked.iter().map(|&a| toughness(a)).min().unwrap_or(0);
                    let n = (energy / self.cost.max(1)).min(i32::MAX as u32) as i32;
                    return toughness(id) + n > power || body(g, id).power + n >= least;
                }
            }
            return false;
        }
        if self.hexproof && !self.activated_this_turn(g, id) {
            // predictThreatenedObjects with a +1/+1 counter saviour: the
            // threat is lethal now and one counter would not survive it
            // with a point to spare.
            let life = body(g, id).life;
            return spell::threat::top_damage(g, id).is_some_and(|n| n >= life && n - 1 < life);
        }
        energy > max_energy_cost(g, p) + self.cost && !only_in_combat
    }

    fn activated_this_turn(&self, g: &GameState, id: ObjectId) -> bool {
        g.current_abilities(id).is_some_and(|abilities| {
            abilities.iter().enumerate().any(|(i, a)| {
                matches!(&a.kind, AbilityKind::Activated(act) if Self::inspect(act).is_some())
                    && g.ability_activated_this_turn(id, i)
            })
        })
    }
}

// ComputerUtilCard.getMaxSAEnergyCostOnBattlefield
fn max_energy_cost(g: &GameState, p: PlayerId) -> u32 {
    g.battlefield
        .iter()
        .filter(|&&id| g.current_controller(id) == Some(p))
        .filter_map(|&id| g.current_abilities(id))
        .flat_map(|abilities| {
            abilities
                .iter()
                .filter_map(|a| match &a.kind {
                    AbilityKind::Activated(act) => energy_cost(act),
                    _ => None,
                })
                .collect::<Vec<_>>()
        })
        .max()
        .unwrap_or(0)
}
