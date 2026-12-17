// SPDX-License-Identifier: GPL-3.0-or-later
//! SpecialAiLogic.doAristocratLogic and doAristocratWithCountersLogic, as
//! PumpAi (Aristocrat and AristocratCounters) and CountersPutAi
//! (AristocratCounters) reach them. An outlet is a sacrifice of another
//! creature that boosts the source itself: a +X/+X or indestructible pump,
//! a +1/+1 counter, or a pump whose follow-up counter depends on the type
//! of the sacrificed creature.
use super::*;
use ironsmith::{
    ChooseSpec, Effect, Value,
    ability::ActivatedAbility,
    combat_state::AttackTarget,
    effects::{
        ConditionalEffect, PutCountersEffect,
        continuous::{ApplyContinuousEffect, RuntimeModification as R},
    },
    object::CounterType,
};
use ironsmith_core::value_model::Condition;

#[derive(Clone, Copy, PartialEq)]
enum Root {
    // PumpAi with AILogic$ Aristocrat.
    Pump,
    // PumpAi with AILogic$ AristocratCounters: a counter follows the pump.
    PumpCounters,
    // CountersPutAi with AILogic$ AristocratCounters.
    Counters,
}

struct Outlet {
    root: Root,
    power: i32,
    toughness: i32,
    indestructible: bool,
    counters: i32,
    // The creature type of the sacrifice that earns the counter.
    kind: Option<ironsmith::Subtype>,
    // The creature type of the sacrifice that earns any conditional bonus
    // (a counter, life, ...): the first SacCost preference group.
    prefer: Option<ironsmith::Subtype>,
    no_mana: bool,
    cmc: i32,
}

fn source(spec: &ChooseSpec) -> bool {
    matches!(spec.base(), ChooseSpec::Source)
}

fn fixed(v: &Value) -> Option<i32> {
    v.constant_integer().map(|n| n.clamp(-10000, 10000) as i32)
}

fn plus_one(e: &Effect) -> Option<i32> {
    let put = cards::instruction(e).downcast_ref::<PutCountersEffect>()?;
    (put.counter_type == CounterType::PlusOnePlusOne && source(&put.target))
        .then(|| fixed(&put.amount))
        .flatten()
}

fn recognize(act: &ActivatedAbility) -> Option<Outlet> {
    let parts = costs::parts(&act.mana_cost)?;
    // Sacrifice another creature (or any creature), never the source.
    let sacrifice = parts.iter().any(
        |x| matches!(x, costs::Part::Sacrifice(f, 1) if f.card_types.contains(&CardType::Creature)),
    );
    if !sacrifice
        || parts
            .iter()
            .any(|x| !matches!(x, costs::Part::Sacrifice(..) | costs::Part::Mana(_)))
    {
        return None;
    }
    let cmc = parts
        .iter()
        .filter_map(|x| match x {
            costs::Part::Mana(m) => Some(m.mana_value().min(10000) as i32),
            _ => None,
        })
        .sum::<i32>();
    let effects: Vec<_> = act
        .effects
        .segments
        .iter()
        .flat_map(|s| &s.default_effects)
        .collect();
    let (&first, rest) = effects.split_first()?;
    let mut outlet = Outlet {
        root: Root::Pump,
        power: 0,
        toughness: 0,
        indestructible: false,
        counters: 0,
        kind: None,
        prefer: None,
        no_mana: cmc == 0,
        cmc,
    };
    if let Some(n) = plus_one(first) {
        if !rest.is_empty() {
            return None;
        }
        outlet.root = Root::Counters;
        outlet.counters = n;
        return Some(outlet);
    }
    let pump = cards::instruction(first).downcast_ref::<ApplyContinuousEffect>()?;
    if !matches!(pump.target, ironsmith::continuous::EffectTarget::Source)
        || pump.until != ironsmith::Until::EndOfTurn
        || !pump.additional_modifications.is_empty()
    {
        return None;
    }
    match (&pump.modification, pump.runtime_modifications.as_slice()) {
        (None, [R::ModifyPowerToughness { power, toughness }]) => {
            outlet.power = fixed(power)?;
            outlet.toughness = fixed(toughness)?;
        }
        (Some(ironsmith::Modification::AddAbility(grant)), [])
            if grant.id() == Key::Indestructible =>
        {
            outlet.indestructible = true;
        }
        _ => return None,
    }
    if outlet.power < 0 || outlet.toughness < 0 {
        return None;
    }
    // A follow-up that depends on the sacrificed creature: a counter on
    // the source makes it AristocratCounters, anything else is a drawback.
    for e in rest {
        let Some(branch) = cards::instruction(e).downcast_ref::<ConditionalEffect>() else {
            return None;
        };
        let filter = match &branch.condition {
            Condition::TaggedObjectMatches(_, f)
            | Condition::TaggedObjectMatchedLastKnown(_, f) => f,
            _ => return None,
        };
        outlet.prefer = outlet.prefer.or(filter.subtypes.first().copied());
        if let [counter] = branch.if_true.as_slice()
            && let Some(n) = plus_one(counter)
        {
            outlet.root = Root::PumpCounters;
            outlet.counters = n;
            outlet.kind = filter.subtypes.first().copied();
        }
    }
    Some(outlet)
}

fn creatures(g: &GameState, p: PlayerId) -> Vec<ObjectId> {
    g.battlefield
        .iter()
        .copied()
        .filter(|&id| {
            g.current_controller(id) == Some(p)
                && !g.is_phased_out(id)
                && g.calculated_card_types(id).contains(&CardType::Creature)
        })
        .collect()
}

// ComputerUtilCard.evaluateCreature. CreatureEvaluator lowers the value of
// an ability only when it sacrifices the creature itself; evaluate.rs lowers
// it for any sacrifice cost, so restore the difference for outlets that
// sacrifice another permanent.
fn worth(g: &GameState, id: ObjectId) -> i32 {
    let outlets = g.current_abilities(id).map_or(0, |abilities| {
        abilities
            .iter()
            .filter(|a| {
                let AbilityKind::Activated(act) = &a.kind else {
                    return false;
                };
                costs::parts(&act.mana_cost).is_some_and(|parts| {
                    parts
                        .iter()
                        .any(|x| matches!(x, costs::Part::Sacrifice(..)))
                        && !parts
                            .iter()
                            .any(|x| matches!(x, costs::Part::SacrificeSelf))
                })
            })
            .count() as i32
    });
    body(g, id).value + 20 * outlets
}

// ComputerUtilCard.isUselessCreature.
fn useless(g: &GameState, p: PlayerId, id: ObjectId) -> bool {
    let Some(o) = g.object(id) else { return true };
    (g.object_has_static_ability_id(id, Key::CantAttack)
        && g.object_has_static_ability_id(id, Key::CantBlock))
        || (g.is_tapped(id) && g.object_has_static_ability_id(id, Key::DoesntUntap))
        || (o.owner == p
            && g.current_controller(id)
                .is_some_and(|c| g.are_opponents(p, c)))
}

// ComputerUtil.predictThreatenedObjects(ai, null, true).
fn threatened(g: &GameState, id: ObjectId) -> bool {
    spell::threat::on_board(g, id, Role::Save)
}

// ComputerUtilMana.getAvailableManaEstimate with untapped sources only.
fn tapped_out(g: &GameState, p: PlayerId) -> bool {
    let (mut mana, mut paid, mut free) = (0, 0, false);
    for &id in &g.battlefield {
        let Some(o) = g.object(id) else { continue };
        if g.controller_of(o) != p
            || g.is_phased_out(id)
            || (!o.is_land() && !o.abilities.iter().any(|a| a.is_mana_ability()))
        {
            continue;
        }
        let src = production::Production::from(
            o,
            &cards::features(o),
            g.is_tapped(id) || (o.is_creature() && g.is_summoning_sick(id)),
        );
        mana += src.estimate;
        paid += src.paid;
        free |= src.free;
    }
    if !free && paid > 0 {
        mana -= paid;
    }
    mana + g.players[p.index()].mana_pool.total() as i32 == 0
}

fn toughness(g: &GameState, id: ObjectId) -> i32 {
    g.calculated_toughness(id).unwrap_or_default()
}

fn blockers(c: &ironsmith::CombatState, id: ObjectId) -> Vec<ObjectId> {
    c.blockers.get(&id).cloned().unwrap_or_default()
}

fn attacking(c: &ironsmith::CombatState, id: ObjectId) -> bool {
    c.attackers.iter().any(|a| a.creature == id)
}

// The lethal amount for the player the source attacks: life, or the
// poison counters left for an infect source.
fn lethal(g: &GameState, c: &ironsmith::CombatState, id: ObjectId) -> Option<(i32, bool)> {
    let target = &c.attackers.iter().find(|a| a.creature == id)?.target;
    let &AttackTarget::Player(defender) = target else {
        return None;
    };
    let who = &g.players[defender.index()];
    let lethal = if body(g, id).infect {
        10 - who.poison_counters as i32
    } else {
        who.life
    };
    Some((lethal, tapped_out(g, defender)))
}

// ComputerUtilCombat.combatantWouldBeDestroyed for a creature in combat.
fn would_die(g: &GameState, c: &ironsmith::CombatState, id: ObjectId) -> bool {
    if attacking(c, id) {
        let group: Vec<_> = blockers(c, id)
            .iter()
            .map(|&b| combat::fighting_body(g, b, false))
            .collect();
        if group.is_empty() {
            return false;
        }
        let me = combat::fighting_body(g, id, true);
        return combat::exchange(&me, &group.iter().collect::<Vec<_>>()).killed;
    }
    c.blockers.iter().any(|(&a, group)| {
        group.contains(&id) && {
            let a = combat::fighting_body(g, a, true);
            let me = combat::fighting_body(g, id, false);
            combat::exchange(&a, &[&me]).cost > 0
        }
    })
}

/// SpecialAiLogic.doAristocratLogic.
fn aristocrat(g: &GameState, p: PlayerId, id: ObjectId, o: &Outlet) -> bool {
    let mine = creatures(g, p);
    let others = mine.len().saturating_sub(1) as i32;
    if others == 0 {
        return false;
    }
    let value = worth(g, id);
    let fodder = || {
        mine.iter()
            .filter(|&&c| useless(g, p, c) || worth(g, c) < value)
            .count() as i32
    };
    if threatened(g, id) && (o.toughness > 0 || o.indestructible) {
        let Some(n) = spell::threat::top_damage(g, id) else {
            return false;
        };
        let dmg = n + g.damage_on(id).min(10000) as i32;
        let t = toughness(g, id);
        let need = if o.indestructible {
            1
        } else {
            ((dmg - t + 1) / o.toughness).max(1)
        };
        if need > 1 {
            return false;
        }
        if o.indestructible || (t <= dmg && t + o.toughness * need > dmg) {
            return fodder() >= need;
        }
        return false;
    }
    let Some(c) = &g.combat else { return false };
    if !attacking(c, id) {
        return fodder() > 0;
    }
    let dmg = evaluate::combat_power(g, id);
    let guards = blockers(c, id);
    if guards.is_empty() {
        let Some((lethal, tapped_out)) = lethal(g, c, id) else {
            return false;
        };
        let need = if o.indestructible {
            1
        } else {
            (lethal - dmg) / if o.power != 0 { o.power } else { 1 }
        };
        return (tapped_out || need < others / 2)
            && dmg < lethal
            && dmg + others * o.power >= lethal;
    }
    if fodder() == 0 {
        return false;
    }
    let min = guards.iter().map(|&b| toughness(g, b)).min().unwrap_or(0);
    let power = if o.indestructible {
        0
    } else {
        guards
            .iter()
            .map(|&b| g.calculated_power(b).unwrap_or_default())
            .sum()
    };
    toughness(g, id) - g.damage_on(id).min(10000) as i32 <= power || dmg < min
}

/// SpecialAiLogic.doAristocratWithCountersLogic.
fn with_counters(g: &GameState, p: PlayerId, id: ObjectId, o: &Outlet) -> bool {
    let mine = creatures(g, p);
    if mine.len() <= 1 {
        return false;
    }
    let blockers_step = g.turn.step == Some(Step::DeclareBlockers);
    if (blockers_step || threatened(g, id)) && aristocrat(g, p, id, o) {
        return true;
    }
    let relevant: Vec<_> = mine
        .iter()
        .copied()
        .filter(|&c| c != id && o.kind.is_none_or(|k| g.calculated_subtypes(c).contains(&k)))
        .collect();
    if relevant.is_empty() {
        return false;
    }
    let value = worth(g, id);
    let n = o.counters;
    let combat = g.combat.as_ref();
    if let Some(c) = combat
        && attacking(c, id)
        && blockers_step
    {
        let guards = blockers(c, id);
        if guards.is_empty() {
            let Some((lethal, tapped_out)) = lethal(g, c, id) else {
                return false;
            };
            let forced = relevant.iter().any(|&x| {
                threatened(g, x)
                    || (attacking(c, x) && c.blocked_attackers.contains(&x) && would_die(g, c, x))
            });
            if forced {
                return true;
            }
            let dmg = evaluate::combat_power(g, id);
            let need = ((lethal - dmg) / n.max(1)).max(0);
            let count = relevant.len() as i32;
            return (tapped_out || need < count / 2) && dmg < lethal && dmg + count * n >= lethal;
        }
        let worse = relevant
            .iter()
            .any(|&x| useless(g, p, x) || worth(g, x) < value || threatened(g, x));
        if !worse {
            return false;
        }
        let cant_die = body(g, id).protected;
        let min = guards.iter().map(|&b| toughness(g, b)).min().unwrap_or(0);
        let power = if cant_die {
            0
        } else {
            guards
                .iter()
                .map(|&b| g.calculated_power(b).unwrap_or_default())
                .sum()
        };
        return toughness(g, id) - g.damage_on(id).min(10000) as i32 <= power
            || evaluate::combat_power(g, id) < min;
    }
    let blocking = combat.is_some_and(|c| c.blockers.values().any(|group| group.contains(&id)));
    relevant
        .iter()
        .any(|&x| useless(g, p, x) || (blocking && worth(g, x) < value) || threatened(g, x))
}

/// ComputerUtilCard.shouldPumpCard in the declare blockers step, for a
/// pump of the outlet itself.
fn should_pump(g: &GameState, p: PlayerId, id: ObjectId, o: &Outlet, m: &mut Memory) -> bool {
    let Some(c) = &g.combat else { return false };
    if toughness(g, id) + o.toughness <= 0 {
        return false;
    }
    let before = combat::fighting_body(g, id, attacking(c, id));
    let mut pumped = before.clone();
    pumped.power += o.power;
    pumped.life += o.toughness;
    pumped.protected |= o.indestructible;
    let enemy = weakest(g, p);
    let mut chance = 0.0;
    if attacking(c, id) {
        let group: Vec<_> = blockers(c, id)
            .iter()
            .map(|&b| combat::fighting_body(g, b, false))
            .collect();
        let refs: Vec<_> = group.iter().collect();
        if !refs.is_empty() {
            let old = combat::exchange(&before, &refs);
            let new = combat::exchange(&pumped, &refs);
            if old.killed && !new.killed && !before.protected || new.cost > old.cost {
                return true;
            }
        }
        if enemy.life > 0 {
            let blocked = c.blocked_attackers.contains(&id);
            let shield: i32 = blockers(c, id)
                .iter()
                .map(|&b| body(g, b).life.max(0))
                .sum();
            let dmg = if blocked && !before.trample {
                0
            } else {
                before.damage()
            };
            let improved = if !blocked {
                pumped.damage()
            } else if before.trample {
                pumped.damage() - shield
            } else {
                0
            };
            if improved > dmg {
                if improved >= enemy.life {
                    return true;
                }
                let mut total = 0;
                for a in &c.attackers {
                    let x = a.creature;
                    let unit = body(g, x);
                    if c.blocked_attackers.contains(&x) && !unit.trample {
                        continue;
                    }
                    total += if x == id {
                        improved
                    } else {
                        unit.damage()
                            - blockers(c, x)
                                .iter()
                                .map(|&b| body(g, b).life.max(0))
                                .sum::<i32>()
                    };
                }
                if total >= enemy.life || total > dmg && o.no_mana {
                    return true;
                }
            }
            if improved > dmg {
                chance += if o.power > 0 {
                    (improved - dmg) as f32 * (o.power / o.cmc.max(1)) as f32
                } else {
                    (improved - dmg) as f32 / enemy.life as f32
                };
            }
        }
    } else {
        for (&attacker, group) in &c.blockers {
            if !group.contains(&id) {
                continue;
            }
            let a = combat::fighting_body(g, attacker, true);
            let old = combat::exchange(&a, &[&before]);
            let new = combat::exchange(&a, &[&pumped]);
            if old.cost > 0 && new.cost == 0 && !before.protected || new.killed && !old.killed {
                return true;
            }
            if a.trample && o.toughness > 0 {
                return true;
            }
        }
    }
    trick::consider(m, &Plan::default(), chance)
}

// ComputerUtil.getCardPreference with the outlet's SacCost preference: the
// worst other creature, of the type that earns the bonus when there is one.
fn fodder_choice(g: &GameState, p: PlayerId, id: ObjectId, o: &Outlet) -> Option<ObjectId> {
    let others: Vec<_> = creatures(g, p).into_iter().filter(|&c| c != id).collect();
    let worst = |list: &[ObjectId]| list.iter().copied().min_by_key(|&c| worth(g, c));
    o.prefer
        .and_then(|k| {
            let typed: Vec<_> = others
                .iter()
                .copied()
                .filter(|&c| g.calculated_subtypes(c).contains(&k))
                .collect();
            worst(&typed)
        })
        .or_else(|| worst(&others))
}

/// The decision for a recognized outlet, or None for any other ability.
/// A positive decision names the creature to sacrifice.
pub(super) fn activate(
    g: &GameState,
    p: PlayerId,
    id: ObjectId,
    act: &ActivatedAbility,
    plan: &mut Plan,
    m: &mut Memory,
) -> Option<bool> {
    let o = recognize(act)?;
    let blockers_step = g.turn.step == Some(Step::DeclareBlockers);
    let willing = match o.root {
        Root::Pump => {
            // PumpAi.checkAiLogic and the Aristocrat phase restriction.
            // canPumpAgainstRemoval then never sees a source saved by a
            // pump that costs another permanent, so any spell on the stack
            // ends it.
            aristocrat(g, p, id, &o)
                && (blockers_step || threatened(g, id))
                && g.stack.is_empty()
                && should_pump(g, p, id, &o, m)
        }
        Root::PumpCounters => {
            // PumpAi.checkPhaseRestrictions: an instant-speed pump waits
            // for combat while the stack is empty.
            let outside = g.turn.phase != Phase::Combat
                || matches!(g.turn.step, Some(Step::CombatDamage | Step::EndCombat));
            with_counters(g, p, id, &o) && !(g.stack.is_empty() && outside)
        }
        Root::Counters => with_counters(g, p, id, &o),
    };
    // willPayCosts: the preference always finds another creature.
    plan.sacrifice = fodder_choice(g, p, id, &o);
    Some(willing && plan.sacrifice.is_some())
}
