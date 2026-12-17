// SPDX-License-Identifier: GPL-3.0-or-later
//! ComputerUtilCombat.predictPowerBonusOfAttacker/Blocker and
//! predictToughnessBonusOfAttacker/Blocker, the destruction predictions
//! built on them, shieldDamage, dealsDamageAsBlocker, ComputerUtil.canRegenerate
//! and the lifeInDanger family. Forge's named combat exceptions are recognized
//! from compiled block triggers, equipment and life-floor restrictions:
//! a blocked creature destroying its blocker (Sylvan Basilisk), putting it
//! into a library (Elven Warhounds), an Equipment exiling a blocker or the
//! blocked creature (Godsend), a blocker exchanging power (Serene Master), a
//! creature copying the other's size (Shape Stealer), a damage life floor
//! (Worship, Elderscale Wurm) and halved opposing counters (Vorinclex).
// The controller reaches these predictions through combat::exchange,
// fighting_body, the life-floor check and unblocked_cut, which the block
// and forecast tallies apply to each unblocked attacker. The object-level
// functions are compared with ComputerUtilCombat directly in the reference
// tests.
#![cfg_attr(not(test), allow(dead_code))]
use super::*;
use evaluate::Body;
use ironsmith::{
    ChooseSpec, Effect,
    ability::{ActivationTiming, TriggeredAbility},
    costs::PaymentReason,
    effects::{MayEffect, PutCountersEffect},
    mana_payment::{ManaPaymentRequest, check_mana_payment},
    object::CounterType,
};
use ironsmith_core::{effect_capabilities::EffectKind as K, trigger_model::TriggerKind};

/// Combat-relevant traits read from one creature's compiled abilities.
#[derive(Default, Clone, Copy, Debug, PartialEq)]
pub(super) struct Traits {
    /// Self pump when it becomes blocked (bushido, rampage).
    blocked_pump: (i32, i32),
    /// Self pump when it blocks (bushido).
    blocks_pump: (i32, i32),
    /// Bushido magnitude, Card.getKeywordMagnitude(BUSHIDO).
    bushido: i32,
    flanking: i32,
    /// "Whenever this becomes blocked by a creature, destroy that creature."
    destroys_blocker: bool,
    /// "Whenever this blocks a creature, destroy that creature."
    destroys_blocked: bool,
    /// The blocker leaves before damage without being destroyed.
    removes_blocker: bool,
    /// "Whenever this blocks, exchange its power and the power of target
    /// creature it's blocking."
    swaps_power: bool,
    /// "Whenever this blocks or becomes blocked by a creature, change its
    /// base power and toughness to that creature's."
    copies_size: bool,
    /// Attached Equipment that exiles a creature in combat with this one.
    exiles_opponent: bool,
    /// AiBlockController rampagesOrNeedsManyToBlock (rampage) and
    /// changesPTWhenBlocked(true): a becomes-blocked trigger that pumps
    /// this creature per blocker, or lowers its blockers' toughness.
    pub(super) changes_pt_when_blocked: bool,
    /// Damage or poison this attacker would not deal to the defending
    /// player if unblocked, set by unblocked_cut for the defender's tally.
    pub(super) unblocked_cut: i32,
}

fn effects(t: &TriggeredAbility) -> Vec<&Effect> {
    let mut out = vec![];
    let mut stack: Vec<&Effect> = t
        .effects
        .segments
        .iter()
        .flat_map(|s| &s.default_effects)
        .collect();
    while let Some(e) = stack.pop() {
        let e = cards::instruction(e);
        if let Some(may) = e.downcast_ref::<MayEffect>() {
            stack.extend(&may.effects);
        } else {
            out.push(e);
        }
    }
    out.reverse();
    out
}

#[derive(Default)]
struct Events {
    blocks: bool,
    blocked: bool,
    by_object: bool,
}

fn events(kind: &TriggerKind, into: &mut Events) {
    match kind {
        TriggerKind::AnyOf(list) => list.iter().for_each(|t| events(&t.kind, into)),
        TriggerKind::Either { left, right } => {
            events(&left.kind, into);
            events(&right.kind, into);
        }
        TriggerKind::ThisBlocks => into.blocks = true,
        TriggerKind::ThisBlocksObject { .. } => {
            into.blocks = true;
            into.by_object = true;
        }
        TriggerKind::ThisBecomesBlocked => into.blocked = true,
        TriggerKind::ThisBecomesBlockedByObject { .. } => {
            into.blocked = true;
            into.by_object = true;
        }
        TriggerKind::BlocksOrBecomesBlockedByObject { .. } => {
            into.blocks = true;
            into.blocked = true;
            into.by_object = true;
        }
        _ => {}
    }
}

fn trigger_events(t: &ironsmith::triggers::Trigger, into: &mut Events) {
    if let Some(model) = t.compiled_model() {
        events(&model.kind, into);
    } else if let Some(or) = t.downcast_ref::<ironsmith::triggers::OrTrigger>() {
        or.triggers.iter().for_each(|t| trigger_events(t, into));
    }
}

fn tagged(spec: &ChooseSpec) -> bool {
    matches!(spec.base(), ChooseSpec::Tagged(_))
}

// Rampage counts Count$Valid Creature.blockingTriggeredAttacker/Minus.1
// before the trigger has a TriggeredAttacker, so Forge predicts -N/-N.
fn amount(v: &ironsmith::Value) -> Option<i32> {
    use ironsmith::{Value, effect::EventValueSpec};
    match v {
        Value::EventValue(EventValueSpec::BlockersBeyondFirst { multiplier }) => Some(-multiplier),
        _ => v.constant_integer().and_then(|n| i32::try_from(n).ok()),
    }
}

fn pump(e: &Effect) -> Option<(i32, i32)> {
    let x = e.downcast_ref::<ironsmith::effects::ModifyPowerToughnessEffect>()?;
    if !matches!(x.target.base(), ChooseSpec::Source) {
        return None;
    }
    Some((amount(&x.power)?, amount(&x.toughness)?))
}

// Rampage, a self pump that counts the creatures blocking it, or a
// PumpAll of its blockers with a toughness penalty.
fn per_blocker_pump(e: &Effect) -> bool {
    use ironsmith::{Value, effect::EventValueSpec};
    let dynamic = |v: &Value| {
        matches!(v, Value::EventValue(EventValueSpec::BlockersBeyondFirst { .. }))
            || v.constant_integer().is_none()
    };
    if let Some(x) = e.downcast_ref::<ironsmith::effects::ModifyPowerToughnessEffect>() {
        return matches!(x.target.base(), ChooseSpec::Source)
            && (dynamic(&x.power) || dynamic(&x.toughness));
    }
    if let Some(x) = e.downcast_ref::<ironsmith::effects::ModifyPowerToughnessForEachEffect>() {
        return matches!(x.target.base(), ChooseSpec::Source);
    }
    e.downcast_ref::<ironsmith::effects::ModifyPowerToughnessAllEffect>()
        .is_some_and(|x| {
            (x.filter.blocking || x.filter.in_combat_with_source)
                && x.toughness.constant_integer().is_some_and(|n| n < 0)
        })
}

pub(super) fn traits(g: &GameState, id: ObjectId) -> Traits {
    let mut out = Traits::default();
    let Some(abilities) = g.current_abilities(id) else {
        return out;
    };
    for a in abilities.iter() {
        match &a.kind {
            AbilityKind::Static(s) if s.id() == Key::Flanking => out.flanking += 1,
            AbilityKind::Triggered(t) => {
                let mut on = Events::default();
                trigger_events(&t.trigger, &mut on);
                if !on.blocks && !on.blocked {
                    continue;
                }
                for e in effects(t) {
                    if on.blocked && per_blocker_pump(e) {
                        out.changes_pt_when_blocked = true;
                    }
                    if let Some((p, n)) = pump(e) {
                        if on.blocked {
                            out.blocked_pump.0 += p;
                            out.blocked_pump.1 += n;
                        }
                        if on.blocks {
                            out.blocks_pump.0 += p;
                            out.blocks_pump.1 += n;
                        }
                        if on.blocks && on.blocked && p == n && p > 0 {
                            out.bushido += p;
                        }
                        continue;
                    }
                    if !on.by_object && !(on.blocks && e.0.effect_kind() == K::ExchangeValuesEffect)
                    {
                        continue;
                    }
                    match e.0.effect_kind() {
                        K::DestroyEffect
                            if e
                                .downcast_ref::<ironsmith::effects::DestroyEffect>()
                                .is_some_and(|d| tagged(&d.spec)) =>
                        {
                            out.destroys_blocker |= on.blocked;
                            out.destroys_blocked |= on.blocks;
                        }
                        K::MoveToZoneEffect
                            if on.blocked
                                && e
                                    .downcast_ref::<ironsmith::effects::MoveToZoneEffect>()
                                    .is_some_and(|m| tagged(&m.target)) =>
                        {
                            out.removes_blocker = true
                        }
                        K::ExchangeValuesEffect if on.blocks && !on.blocked => {
                            out.swaps_power = true
                        }
                        K::ApplyContinuousEffect
                            if e
                                .downcast_ref::<ironsmith::effects::continuous::ApplyContinuousEffect>()
                                .is_some_and(|c| {
                                    matches!(
                                        c.modification,
                                        Some(ironsmith::Modification::SetPowerToughness { .. })
                                    ) && c.target_spec.as_ref().is_some_and(|s| {
                                        matches!(s.base(), ChooseSpec::Source)
                                    })
                                }) =>
                        {
                            out.copies_size = true
                        }
                        _ => {}
                    }
                }
            }
            _ => {}
        }
    }
    // Card.isEquippedBy("Godsend"): an attached Equipment whose block
    // trigger exiles the other creature.
    out.exiles_opponent = g.battlefield.iter().any(|&e| {
        g.object(e).is_some_and(|o| {
            o.attached_to == Some(ironsmith::object::AttachmentTarget::Object(id))
                && o.subtypes.contains(&ironsmith::Subtype::Equipment)
                && o.abilities.iter().any(|a| {
                    let AbilityKind::Triggered(t) = &a.kind else {
                        return false;
                    };
                    let mut on = Events::default();
                    trigger_events(&t.trigger, &mut on);
                    on.by_object
                        && on.blocks
                        && on.blocked
                        && effects(t)
                            .iter()
                            .any(|e| e.0.effect_kind() == K::ExileEffect)
                })
        })
    });
    out
}

fn has(g: &GameState, id: ObjectId, k: Key) -> bool {
    g.object_has_static_ability_id(id, k)
}
fn power(g: &GameState, id: ObjectId) -> i32 {
    g.calculated_power(id).unwrap_or_default()
}
fn toughness(g: &GameState, id: ObjectId) -> i32 {
    g.calculated_toughness(id).unwrap_or_default()
}
fn damage(g: &GameState, id: ObjectId) -> i32 {
    g.damage_on(id).min(10_000) as i32
}
fn by_toughness(g: &GameState, id: ObjectId) -> bool {
    g.object(id).is_some_and(|o| {
        o.zone == Zone::Battlefield
            && ironsmith::game_loop::creature_assigns_combat_damage_using_toughness(g, o)
    })
}
fn wither(g: &GameState, id: ObjectId) -> bool {
    has(g, id, Key::Wither) || has(g, id, Key::Infect)
}
// Card.canReceiveCounters(M1M1), which guards wither and infect damage
// in predictPowerBonusOfAttacker and predictPowerBonusOfBlocker.
fn takes_m1m1(g: &GameState, id: ObjectId) -> bool {
    g.can_have_counter_type_placed(id, CounterType::MinusOneMinusOne)
}
fn indestructible(g: &GameState, id: ObjectId) -> bool {
    has(g, id, Key::Indestructible)
}
fn deathtouch(g: &GameState, id: ObjectId) -> bool {
    has(g, id, Key::Deathtouch)
}
fn double(g: &GameState, id: ObjectId) -> bool {
    has(g, id, Key::DoubleStrike)
}
// dealsFirstStrikeDamage. canGainKeyword is not ported.
fn first_strike(g: &GameState, id: ObjectId) -> bool {
    has(g, id, Key::FirstStrike) || double(g, id)
}
// ComputerUtilCombat.getDamageToKill without prevention shields.
fn damage_to_kill(g: &GameState, id: ObjectId) -> i32 {
    (toughness(g, id) - damage(g, id)).max(0)
}

struct Activated {
    power: i32,
    toughness: i32,
    tap: bool,
}

fn payable(g: &GameState, p: PlayerId, id: ObjectId, a: &ironsmith::ActivatedAbility) -> bool {
    a.mana_cost.costs().iter().all(|c| {
        if c.requires_tap() {
            return !g.is_tapped(id) && (!g.is_summoning_sick(id) || has(g, id, Key::Haste));
        }
        c.mana_cost_ref().is_some_and(|m| {
            let request = ManaPaymentRequest::new(p, id, PaymentReason::ActivateAbility, m.clone());
            check_mana_payment(g, &request).is_ok()
        })
    })
}

// Activated Pump and +1/+1 PutCounter abilities of the creature itself
// that ComputerUtilCost.canPayCost accepts. Each one counts once.
fn activated(g: &GameState, id: ObjectId) -> Vec<Activated> {
    let mut out = vec![];
    let (Some(p), Some(abilities)) = (g.current_controller(id), g.current_abilities(id)) else {
        return out;
    };
    for ability in abilities.iter() {
        let AbilityKind::Activated(a) = &ability.kind else {
            continue;
        };
        if a.timing != ActivationTiming::AnyTime || !ability.functions_in(&Zone::Battlefield) {
            continue;
        }
        let Some(e) = a
            .effects
            .segments
            .first()
            .and_then(|s| s.default_effects.first())
            .map(cards::instruction)
        else {
            continue;
        };
        let (spec, pw, tg) = if let Some(put) = e.downcast_ref::<PutCountersEffect>() {
            if put.counter_type != CounterType::PlusOnePlusOne {
                continue;
            }
            let n = put.amount.constant_integer().unwrap_or(1) as i32;
            (&put.target, n, n)
        } else if let Some((spec, pw, tg, _)) = cards::boost(e) {
            (
                spec,
                pw.unwrap_or_default() as i32,
                tg.unwrap_or_default() as i32,
            )
        } else {
            continue;
        };
        if !matches!(spec.base(), ChooseSpec::Source) || !payable(g, p, id, a) {
            continue;
        }
        out.push(Activated {
            power: pw,
            toughness: tg,
            tap: a.mana_cost.costs().iter().any(|c| c.requires_tap()),
        });
    }
    out
}

/// ComputerUtil.canRegenerate: an affordable regeneration ability of a
/// permanent its controller controls applies to the creature.
pub(super) fn can_regenerate(g: &GameState, id: ObjectId) -> bool {
    if !g.can_be_regenerated(id) {
        return false;
    }
    let Some(p) = g.current_controller(id) else {
        return false;
    };
    g.battlefield.iter().any(|&host| {
        g.current_controller(host) == Some(p)
            && g.current_abilities(host).is_some_and(|abilities| {
                abilities.iter().any(|ability| {
                    let AbilityKind::Activated(a) = &ability.kind else {
                        return false;
                    };
                    ability.functions_in(&Zone::Battlefield)
                        && a.timing == ActivationTiming::AnyTime
                        && a.effects
                            .segments
                            .iter()
                            .flat_map(|s| &s.default_effects)
                            .filter_map(|e| {
                                cards::instruction(e)
                                    .downcast_ref::<ironsmith::effects::RegenerateEffect>()
                            })
                            .any(|r| match r.target.base() {
                                ChooseSpec::Source => host == id,
                                spec => spec.is_target(),
                            })
                        && payable(g, p, host, a)
                })
            })
    })
}

// ComputerUtilCombat.combatantCantBeDestroyed.
fn cant_be_destroyed(g: &GameState, id: ObjectId) -> bool {
    g.counter_count(id, CounterType::Shield) > 0
        || g.regeneration_shield_count(id) > 0 && g.can_be_regenerated(id)
        || indestructible(g, id)
        || can_regenerate(g, id)
}

/// The two combatants of a single block and their compiled traits.
pub(super) struct Pair<'a> {
    g: &'a GameState,
    a: ObjectId,
    b: Option<ObjectId>,
    at: Traits,
    bt: Traits,
}

impl<'a> Pair<'a> {
    pub(super) fn new(g: &'a GameState, attacker: ObjectId, blocker: Option<ObjectId>) -> Self {
        Self {
            g,
            a: attacker,
            b: blocker,
            at: traits(g, attacker),
            bt: blocker.map(|b| traits(g, b)).unwrap_or_default(),
        }
    }

    fn flanking(&self) -> i32 {
        if self.bt.flanking > 0 {
            0
        } else {
            self.at.flanking
        }
    }

    pub(super) fn attacker_power_bonus(&self, without_abilities: bool) -> i32 {
        let (g, a) = (self.g, self.a);
        let mut n = 0;
        if let Some(b) = self.b {
            if self.bt.swaps_power || self.at.copies_size {
                n += power(g, b) - power(g, a);
            }
            if first_strike(g, b) && wither(g, b) && !first_strike(g, a) && takes_m1m1(g, a) {
                n -= evaluate::combat_power(g, b);
            }
            n += self.at.blocked_pump.0;
        }
        if !without_abilities {
            n += activated(g, a)
                .iter()
                .filter(|x| !x.tap && x.power > 0)
                .map(|x| x.power)
                .sum::<i32>();
        }
        n
    }

    pub(super) fn attacker_toughness_bonus(&self, without_abilities: bool) -> i32 {
        let (g, a) = (self.g, self.a);
        let mut n = 0;
        if let Some(b) = self.b {
            if self.at.copies_size {
                n += toughness(g, b) - toughness(g, a);
            }
            n += self.at.blocked_pump.1;
        }
        if !without_abilities {
            let vigilance = has(g, a, Key::Vigilance);
            n += activated(g, a)
                .iter()
                .filter(|x| (!x.tap || vigilance) && x.toughness > 0)
                .map(|x| x.toughness)
                .sum::<i32>();
        }
        n
    }

    pub(super) fn blocker_power_bonus(&self, without_abilities: bool) -> i32 {
        let (g, a, b) = (self.g, self.a, self.b.expect("blocker"));
        let mut n = 0;
        if self.bt.swaps_power || self.bt.copies_size {
            n += power(g, a) - power(g, b);
        }
        if first_strike(g, a) && wither(g, a) && !first_strike(g, b) && takes_m1m1(g, b) {
            n -= evaluate::combat_power(g, a);
        }
        n += self.bt.blocks_pump.0 - self.flanking();
        if !without_abilities {
            n += activated(g, b)
                .iter()
                .filter(|x| x.power > 0)
                .map(|x| x.power)
                .sum::<i32>();
        }
        n
    }

    pub(super) fn blocker_toughness_bonus(&self, without_abilities: bool) -> i32 {
        let (g, a, b) = (self.g, self.a, self.b.expect("blocker"));
        let mut n = 0;
        if self.bt.copies_size {
            n += toughness(g, a) - toughness(g, b);
        }
        n += self.bt.blocks_pump.1 - self.flanking();
        if !without_abilities {
            n += activated(g, b)
                .iter()
                .filter(|x| x.toughness > 0)
                .map(|x| x.toughness)
                .sum::<i32>();
        }
        n
    }

    // Flanking checks shared by several predictions.
    fn flanking_kills_blocker(&self, lethal: i32) -> bool {
        let (g, b) = (self.g, self.b.expect("blocker"));
        let n = self.flanking();
        n > 0 && (n >= toughness(g, b) || n >= lethal && !indestructible(g, b))
    }

    pub(super) fn blocker_dies_first(&self, without_abilities: bool) -> bool {
        let (g, b) = (self.g, self.b.expect("blocker"));
        if self.at.exiles_opponent || self.at.removes_blocker {
            return true;
        }
        if self.flanking_kills_blocker(damage_to_kill(g, b)) {
            return true;
        }
        if indestructible(g, b) || can_regenerate(g, b) {
            return false;
        }
        damage_to_kill(g, b) + self.blocker_toughness_bonus(without_abilities) <= 0
            || self.at.destroys_blocker
    }

    pub(super) fn attacker_dies_first(&self, without_abilities: bool) -> bool {
        let g = self.g;
        if self.bt.exiles_opponent {
            return true;
        }
        if cant_be_destroyed(g, self.a) {
            return false;
        }
        damage_to_kill(g, self.a) + self.attacker_toughness_bonus(without_abilities) <= 0
            || self.bt.destroys_blocked
    }

    fn damages(&self, without_abilities: bool) -> (i32, i32) {
        let (g, a, b) = (self.g, self.a, self.b.expect("blocker"));
        let defender = if by_toughness(g, b) {
            toughness(g, b) + self.blocker_toughness_bonus(without_abilities)
        } else {
            power(g, b) + self.blocker_power_bonus(without_abilities)
        };
        let attacker = if by_toughness(g, a) {
            toughness(g, a) + self.attacker_toughness_bonus(without_abilities)
        } else {
            power(g, a) + self.attacker_power_bonus(without_abilities)
        };
        (defender, attacker)
    }

    /// ComputerUtilCombat.canDestroyAttacker. Damage prevention and
    /// gained keywords are not predicted.
    pub(super) fn can_destroy_attacker(&self, without_abilities: bool) -> bool {
        let (g, a, b) = (self.g, self.a, self.b.expect("blocker"));
        if self.attacker_dies_first(without_abilities) {
            return true;
        }
        if self.blocker_dies_first(without_abilities) {
            return false;
        }
        if self.flanking_kills_blocker(toughness(g, b) - damage(g, b)) {
            return false;
        }
        if (indestructible(g, a) || !without_abilities && can_regenerate(g, a)) && !wither(g, b) {
            return false;
        }
        let (defender, attacker) = self.damages(without_abilities);
        let defender_life = damage_to_kill(g, b) + self.blocker_toughness_bonus(without_abilities);
        let attacker_life = damage_to_kill(g, a) + self.attacker_toughness_bonus(without_abilities);
        if double(g, b) {
            if defender > 0 && deathtouch(g, b) || defender >= attacker_life {
                return true;
            }
            if first_strike(g, a) && !indestructible(g, b) {
                if attacker >= defender_life || attacker > 0 && deathtouch(g, a) {
                    return false;
                }
            }
            return attacker_life <= 2 * defender;
        }
        if first_strike(g, a) && !indestructible(g, b) && !first_strike(g, b) {
            if attacker >= defender_life || attacker > 0 && deathtouch(g, a) {
                return false;
            }
        }
        if defender > 0 && deathtouch(g, b) {
            return true;
        }
        defender >= attacker_life
    }

    /// ComputerUtilCombat.canDestroyBlocker.
    pub(super) fn can_destroy_blocker(&self, without_abilities: bool) -> bool {
        let (g, a, b) = (self.g, self.a, self.b.expect("blocker"));
        if self.blocker_dies_first(without_abilities) {
            return true;
        }
        if (indestructible(g, b) || !without_abilities && can_regenerate(g, b)) && !wither(g, a) {
            return false;
        }
        if self.attacker_dies_first(without_abilities) {
            return false;
        }
        let (defender, mut attacker) = self.damages(without_abilities);
        if let Some(combat) = &g.combat {
            for (other, blockers) in &combat.blockers {
                if *other != a && blockers.contains(&b) {
                    attacker += evaluate::combat_power(g, *other);
                }
            }
        }
        let defender_life = damage_to_kill(g, b) + self.blocker_toughness_bonus(without_abilities);
        let attacker_life = damage_to_kill(g, a) + self.attacker_toughness_bonus(without_abilities);
        if double(g, a) {
            if attacker >= defender_life || attacker > 0 && deathtouch(g, a) {
                return true;
            }
            if first_strike(g, b) && !indestructible(g, a) {
                if defender >= attacker_life || defender > 0 && deathtouch(g, b) {
                    return false;
                }
            }
            return defender_life <= 2 * attacker;
        }
        if first_strike(g, b) && !indestructible(g, a) && !first_strike(g, a) {
            if defender >= attacker_life || defender > 0 && deathtouch(g, b) {
                return false;
            }
        }
        if attacker > 0 && deathtouch(g, a) {
            return true;
        }
        attacker >= defender_life
    }

    // predictDamageByBlockerWithoutDoubleStrike.
    fn blocker_damage(&self) -> i32 {
        let (g, a, b) = (self.g, self.a, self.b.expect("blocker"));
        if self.at.destroys_blocker && !indestructible(g, b) {
            return 0;
        }
        if self.flanking_kills_blocker(toughness(g, b) - damage(g, b)) {
            return 0;
        }
        if indestructible(g, a) && !wither(g, b) {
            return 0;
        }
        if by_toughness(g, b) {
            toughness(g, b) + self.blocker_toughness_bonus(true)
        } else {
            power(g, b) + self.blocker_power_bonus(true)
        }
    }

    /// ComputerUtilCombat.dealsDamageAsBlocker.
    pub(super) fn deals_damage_as_blocker(&self) -> i32 {
        let n = self.blocker_damage();
        if double(self.g, self.b.expect("blocker")) {
            2 * n
        } else {
            n
        }
    }

    /// ComputerUtilCombat.shieldDamage, the damage a blocker absorbs.
    pub(super) fn shield_damage(&self) -> i32 {
        let (g, b) = (self.g, self.b.expect("blocker"));
        if self.blocker_dies_first(false) {
            return 0;
        }
        if self.flanking_kills_blocker(toughness(g, b) - damage(g, b)) {
            return 0;
        }
        toughness(g, b) - damage(g, b) - self.flanking() + self.bt.bushido
    }
}

fn blockers_of(g: &GameState, attacker: ObjectId) -> Vec<ObjectId> {
    g.combat
        .as_ref()
        .and_then(|c| c.blockers.get(&attacker))
        .cloned()
        .unwrap_or_default()
}

/// ComputerUtilCombat.totalDamageOfBlockers. A blocker-exiling
/// Equipment removes the first blocker.
pub(super) fn total_damage_of_blockers(
    g: &GameState,
    attacker: ObjectId,
    list: &[ObjectId],
) -> i32 {
    let skip = usize::from(traits(g, attacker).exiles_opponent && !list.is_empty());
    list[skip..]
        .iter()
        .map(|&b| Pair::new(g, attacker, Some(b)).deals_damage_as_blocker())
        .sum()
}

/// ComputerUtilCombat.totalShieldDamage.
pub(super) fn total_shield_damage(g: &GameState, attacker: ObjectId, list: &[ObjectId]) -> i32 {
    list.iter()
        .map(|&b| Pair::new(g, attacker, Some(b)).shield_damage())
        .sum()
}

/// ComputerUtilCombat.attackerWouldBeDestroyed.
pub(super) fn attacker_would_be_destroyed(g: &GameState, attacker: ObjectId) -> bool {
    let list = blockers_of(g, attacker);
    let mut first = 0;
    for &b in &list {
        if !wither(g, b) && Pair::new(g, attacker, Some(b)).can_destroy_attacker(true) {
            return true;
        }
        if first_strike(g, b) {
            first += evaluate::combat_power(g, b);
        }
    }
    if first_strike(g, attacker) {
        return first >= damage_to_kill(g, attacker);
    }
    total_damage_of_blockers(g, attacker, &list) >= damage_to_kill(g, attacker)
}

/// ComputerUtilCombat.blockerWouldBeDestroyed.
pub(super) fn blocker_would_be_destroyed(g: &GameState, blocker: ObjectId) -> bool {
    g.combat.iter().flat_map(|c| &c.blockers).any(|(&a, list)| {
        list.contains(&blocker)
            && !wither(g, a)
            && Pair::new(g, a, Some(blocker)).can_destroy_blocker(true)
    })
}

/// Forge's lifeInDanger exceptions for Worship and Elderscale Wurm: an
/// active damage life floor at or below the current life total.
pub(super) fn life_floor_holds(g: &GameState, p: PlayerId) -> bool {
    g.damage_life_floor(p)
        .is_some_and(|floor| i64::from(g.players[p.index()].life) >= i64::from(floor))
}

// Vorinclex, Monstrous Raider: an opponent of the attacking player halves
// the counters that player would put.
fn halves_counters(g: &GameState, attacker: ObjectId) -> bool {
    let Some(p) = g.current_controller(attacker) else {
        return false;
    };
    g.battlefield.iter().any(|&id| {
        g.current_controller(id).is_some_and(|c| c != p)
            && g.current_abilities(id).is_some_and(|abilities| {
                abilities.iter().any(|a| {
                    matches!(&a.kind, AbilityKind::Static(s) if matches!(
                        s.compiled_model().map(|m| &m.payload),
                        Some(ironsmith_core::StaticAbilityPayload::DoubleCountersReplacement {
                            halve: true,
                            actor: Some(ironsmith::PlayerFilter::Opponent),
                            ..
                        })
                    ))
                })
            })
    })
}

/// How much less than `body.damage()` an unblocked attacker deals to `p`
/// in sumDamageIfUnblocked and sumPoisonIfUnblocked: the per-source
/// damage floor of Player.staticReplaceDamage, and poisonIfUnblocked
/// dropping a single poison counter that an opponent of the attacking
/// player halves away (Vorinclex). Trample damage past blockers takes
/// neither, so exchange subtracts the cut only from the unblocked total.
pub(super) fn unblocked_cut(g: &GameState, p: PlayerId, attacker: ObjectId, body: &Body) -> i32 {
    if body.power <= 0 {
        return 0;
    }
    let pd = damage_to_player(g, p, body.power);
    let hit = if body.infect && pd == 1 && halves_counters(g, attacker) {
        0
    } else {
        pd
    };
    body.damage() - hit * (1 + i32::from(body.double))
}

fn unblocked_damage(g: &GameState, attacker: ObjectId) -> i32 {
    evaluate::combat_power(g, attacker) + Pair::new(g, attacker, None).attacker_power_bonus(false)
}

// Player.staticReplaceDamage predicts Elderscale Wurm's floor, a floor
// above 1, for each source. It does not model Worship.
fn damage_to_player(g: &GameState, p: PlayerId, n: i32) -> i32 {
    let life = g.players[p.index()].life;
    match g.damage_life_floor(p).map(|f| f.min(10_000) as i32) {
        Some(floor) if floor > 1 && life >= floor && life - n < floor => (life - floor).max(0),
        _ => n,
    }
}

fn attack(g: &GameState, attacker: ObjectId) -> i32 {
    evaluate::combat_power(g, attacker) * (1 + i32::from(double(g, attacker)))
}

fn attackers_of(g: &GameState, p: PlayerId) -> Vec<ObjectId> {
    g.combat
        .iter()
        .flat_map(|c| &c.attackers)
        .filter(|a| matches!(a.target, ironsmith::combat_state::AttackTarget::Player(x) if x == p))
        .map(|a| a.creature)
        .collect()
}

/// ComputerUtilCombat.lifeThatWouldRemain.
pub(super) fn life_that_would_remain(g: &GameState, p: PlayerId) -> i32 {
    let mut damage = 0;
    if g.can_lose_life(p) {
        for a in attackers_of(g, p) {
            let list = blockers_of(g, a);
            if list.is_empty() {
                if !has(g, a, Key::Infect) {
                    damage += damage_to_player(g, p, unblocked_damage(g, a))
                        * (1 + i32::from(double(g, a)));
                }
            } else if has(g, a, Key::Trample) && !has(g, a, Key::Infect) {
                damage += (attack(g, a) - total_shield_damage(g, a, &list)).max(0);
            }
        }
    }
    g.players[p.index()].life - damage
}

/// ComputerUtilCombat.resultingPoison.
pub(super) fn resulting_poison(g: &GameState, p: PlayerId) -> i32 {
    let current = g.players[p.index()].poison_counters as i32;
    if !g.can_get_poison_counters(p) {
        return current;
    }
    let mut poison = 0;
    for a in attackers_of(g, p) {
        let list = blockers_of(g, a);
        let infect = has(g, a, Key::Infect);
        if list.is_empty() {
            if infect {
                let n = damage_to_player(g, p, unblocked_damage(g, a));
                if n > 1 || !halves_counters(g, a) {
                    poison += n * (1 + i32::from(double(g, a)));
                }
            }
        } else if has(g, a, Key::Trample) && infect {
            poison += (attack(g, a) - total_shield_damage(g, a, &list)).max(0);
        }
    }
    current + poison
}

fn defending(g: &GameState, p: PlayerId) -> bool {
    g.combat.is_some() && g.turn.active_player != p && g.can_lose_game(p)
}

/// ComputerUtilCombat.lifeInDanger.
pub(super) fn life_in_danger(g: &GameState, p: PlayerId, memory: &mut Memory) -> bool {
    if !defending(g, p) || life_floor_holds(g, p) {
        return false;
    }
    if resulting_poison(g, p) > (g.players[p.index()].poison_counters as i32).max(7) {
        return true;
    }
    let threshold = memory.danger_threshold();
    g.can_lose_life(p) && life_that_would_remain(g, p) < threshold.min(g.players[p.index()].life)
}

/// ComputerUtilCombat.lifeInSeriousDanger.
pub(super) fn life_in_serious_danger(g: &GameState, p: PlayerId) -> bool {
    if !g.combat.is_some() || !g.can_lose_game(p) {
        return false;
    }
    resulting_poison(g, p) >= 10 || g.can_lose_life(p) && life_that_would_remain(g, p) < 1
}

/// The bodies of one block after the predicted block triggers, as
/// canDestroyAttacker and canDestroyBlocker see them. Removed blockers
/// leave before combat damage, and a removed attacker deals none.
pub(super) struct Prepared {
    pub(super) attacker: Body,
    pub(super) blockers: Vec<(Body, bool)>,
    pub(super) attacker_removed: bool,
}

pub(super) fn prepare(a: &Body, group: &[&Body]) -> Prepared {
    let at = a.traits;
    let mut attacker = a.clone();
    let single = group.len() == 1;
    if !group.is_empty() {
        attacker.power += at.blocked_pump.0;
        attacker.life += at.blocked_pump.1;
    }
    let mut attacker_removed = false;
    let mut blockers = vec![];
    for (i, &b) in group.iter().enumerate() {
        let bt = b.traits;
        let mut blocker = b.clone();
        let flank = if bt.flanking == 0 { at.flanking } else { 0 };
        blocker.power += bt.blocks_pump.0 - flank;
        blocker.life += bt.blocks_pump.1 - flank;
        if single {
            if bt.swaps_power || at.copies_size {
                attacker.power += b.power - a.power;
            }
            if at.copies_size {
                attacker.life += b.life - a.life;
            }
            if bt.swaps_power || bt.copies_size {
                blocker.power += a.power - b.power;
            }
            if bt.copies_size {
                blocker.life += a.life - b.life;
            }
        }
        let removed = at.exiles_opponent && i == 0
            || at.removes_blocker
            || flank > 0 && flank >= b.life
            || !b.protected && (at.destroys_blocker || blocker.life <= 0 && b.life > 0);
        attacker_removed |= bt.exiles_opponent || bt.destroys_blocked && !a.protected;
        blocker.power = blocker.power.max(0);
        blockers.push((blocker, removed));
    }
    attacker_removed |=
        !group.is_empty() && attacker.life <= 0 && a.life > 0 && !a.protected && !a.shield;
    attacker.power = attacker.power.max(0);
    Prepared {
        attacker,
        blockers,
        attacker_removed,
    }
}
