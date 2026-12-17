// SPDX-License-Identifier: GPL-3.0-or-later
//! Card-name branches inside Forge's ability handlers, recognized from
//! compiled shapes instead of names. See NOTICE.md.
//!
//! - FightAi.canFight drops Savage Punch's +2/+2 without ferocious: a pump
//!   gated by "you control a ..." counts only while that holds.
//! - PermanentNoncreatureAi: Suspension Field and Detention Sphere, the
//!   optional exile-until-leaves enchantments, only target opponents.
//! - TokenAi.willPayUnlessCost: Marionette Master and Cultivator of Blades
//!   put fabricate counters when the permanents their power-scaled ability
//!   counts already reach the boosted power.
//! - ChangeZoneAi.canBouncePermanent: Felidar Guardian blinks Saheeli Rai,
//!   a planeswalker that copies our creatures.
use super::*;
use ironsmith::{
    ChooseSpec, ConditionExpr, Effect, PlayerFilter, Value,
    ability::TriggeredAbility,
    combat_state::AttackTarget,
    continuous::EffectTarget,
    effects::{
        ChooseModeEffect, ConditionalEffect, CreateTokenCopyEffect, CreateTokenEffect,
        LoseLifeEffect, MoveToZoneEffect, PutCountersEffect,
        continuous::{ApplyContinuousEffect, RuntimeModification as R},
    },
    object::{CounterType, ObjectKind},
    resolution::ResolutionProgram,
};
use ironsmith_core::{effect_capabilities::EffectKind as K, trigger_model::TriggerKind};

fn any(e: &Effect, depth: u8, f: &mut dyn FnMut(&Effect) -> bool) -> bool {
    if depth >= 32 {
        return false;
    }
    if f(e) {
        return true;
    }
    let mut found = false;
    e.visit_child_effects(&mut |child| {
        found = found || any(child, depth + 1, f);
    });
    found
}

fn effects(program: &ResolutionProgram) -> impl Iterator<Item = &Effect> {
    program.segments.iter().flat_map(|s| &s.default_effects)
}

fn in_program(program: &ResolutionProgram, f: &mut dyn FnMut(&Effect) -> bool) -> bool {
    effects(program).any(|e| any(e, 0, f))
}

fn controls(g: &GameState, p: PlayerId, types: &[CardType]) -> usize {
    g.battlefield
        .iter()
        .filter(|&&id| {
            !g.is_phased_out(id)
                && g.current_controller(id) == Some(p)
                && g.calculated_card_types(id)
                    .iter()
                    .any(|t| types.contains(t))
        })
        .count()
}

/// FightAi.canFight's Savage Punch branch. The bonus of a pump that only
/// applies while we control a matching permanent (ferocious) is dropped
/// when no such permanent is on the battlefield.
pub(in crate::forge) fn fight_bonus(
    g: &GameState,
    p: PlayerId,
    id: ObjectId,
    program: &ResolutionProgram,
    bonus: (i32, i32),
) -> (i32, i32) {
    let mut gated = None;
    in_program(program, &mut |e| {
        let Some(branch) = cards::instruction(e).downcast_ref::<ConditionalEffect>() else {
            return false;
        };
        let pump = branch.if_true.iter().any(|x| {
            cards::instruction(x)
                .downcast_ref::<ApplyContinuousEffect>()
                .is_some_and(|c| {
                    c.runtime_modifications
                        .iter()
                        .any(|m| matches!(m, R::ModifyPowerToughness { .. }))
                })
        });
        if pump
            && matches!(
                &branch.condition,
                ConditionExpr::PlayerControls {
                    player: PlayerFilter::You,
                    ..
                } | ConditionExpr::YouControl(_)
            )
        {
            gated = Some(branch.condition.clone());
        }
        gated.is_some()
    });
    match gated {
        Some(condition)
            if !ironsmith::condition_eval::evaluate_condition_cast_time(g, &condition, p, id) =>
        {
            (0, 0)
        }
        _ => bonus,
    }
}

// The exile of an optional entry trigger, returned when the source
// leaves: an exile-until-leaves instruction, or a plain exile paired
// with a leaves-the-battlefield trigger that returns the cards.
fn optional_ring(o: &Object, t: &TriggeredAbility) -> bool {
    let Some(first) = effects(&t.effects).next() else {
        return false;
    };
    if cards::instruction(first).0.effect_kind() != K::MayEffect {
        return false;
    }
    let mut until = false;
    let exiles = in_program(&t.effects, &mut |e| {
        let kind = e.0.effect_kind();
        until |= kind == K::ExileUntilEffect;
        matches!(kind, K::ExileEffect | K::ExileUntilEffect)
    });
    let returned = until
        || o.abilities.iter().any(|a| {
            let AbilityKind::Triggered(leave) = &a.kind else {
                return false;
            };
            let leaves = leave.trigger.compiled_model().is_some_and(|m| {
                matches!(&m.kind, TriggerKind::ZoneChange(z)
                    if z.this && z.from == Some(Zone::Battlefield))
            });
            leaves
                && in_program(&leave.effects, &mut |e| {
                    e.0.effect_kind() == K::ReturnAllToBattlefieldEffect
                        || e.downcast_ref::<MoveToZoneEffect>()
                            .is_some_and(|m| m.zone == Zone::Battlefield)
                })
        });
    exiles && returned
}

/// PermanentNoncreatureAi's OblivionRing check for Suspension Field and
/// Detention Sphere: an optional exile-until-leaves entry trigger needs a
/// legal target controlled by an opponent.
pub(in crate::forge) fn ring_lacks_opponent(
    g: &GameState,
    p: PlayerId,
    id: ObjectId,
    o: &Object,
    t: &TriggeredAbility,
) -> bool {
    if o.is_creature() || !optional_ring(o, t) {
        return false;
    }
    let reqs = ironsmith::game_loop::extract_target_requirements_from_program_with_modes(
        g,
        &t.effects,
        p,
        Some(id),
        None,
    );
    let Some(req) = reqs.first() else {
        return true;
    };
    !req.legal_targets.iter().any(|t| match *t {
        Target::Object(x) => g
            .current_controller(x)
            .is_some_and(|q| g.are_opponents(p, q)),
        _ => false,
    })
}

struct Fabricate {
    amount: u32,
    token: ironsmith::CardDefinition,
}

// Fabricate compiles to the counters-else-token choice that endure uses,
// with a Servo instead of a Spirit.
fn fabricate(program: &ResolutionProgram) -> Option<Fabricate> {
    let first = effects(program).next()?;
    let choice = cards::instruction(first).downcast_ref::<ChooseModeEffect>()?;
    let [counters, tokens] = choice.modes.as_slice() else {
        return None;
    };
    let [put] = counters.effects.as_slice() else {
        return None;
    };
    let put = cards::instruction(put).downcast_ref::<PutCountersEffect>()?;
    if !choice.endure
        || put.counter_type != CounterType::PlusOnePlusOne
        || !matches!(put.target.base(), ChooseSpec::Source)
    {
        return None;
    }
    let mut token = None;
    for e in &tokens.effects {
        any(e, 0, &mut |x| {
            if let Some(t) = x.downcast_ref::<CreateTokenEffect>() {
                token = Some(t.token.clone());
            }
            token.is_some()
        });
    }
    let token = token?;
    if token.card.subtypes.contains(&ironsmith::Subtype::Spirit) {
        return None;
    }
    Some(Fabricate {
        amount: put.amount.constant_integer()?.max(0) as u32,
        token,
    })
}

fn source_power(v: &Value) -> bool {
    matches!(v, Value::PowerOf(s) if matches!(s.base(), ChooseSpec::Source))
}

// Marionette Master and Cultivator of Blades: another triggered ability
// of the source scales with its power. The median group is the card type
// of the objects whose zone change triggers it (artifacts), else the
// objects the power-scaled pump affects (creatures).
fn median_group(o: &Object) -> Option<Vec<CardType>> {
    o.abilities.iter().find_map(|a| {
        let AbilityKind::Triggered(t) = &a.kind else {
            return None;
        };
        let mut affected = None;
        let scaled = in_program(&t.effects, &mut |e| {
            if let Some(loss) = e.downcast_ref::<LoseLifeEffect>() {
                return source_power(loss.amount.unhinted());
            }
            let Some(pump) = e.downcast_ref::<ApplyContinuousEffect>() else {
                return false;
            };
            let scaled = pump.runtime_modifications.iter().any(|m| {
                matches!(m, R::ModifyPowerToughness { power, .. } if source_power(power.unhinted()))
            });
            if scaled && let EffectTarget::Filter(f) = &pump.target {
                affected = Some(f.card_types.clone());
            }
            scaled
        });
        if !scaled {
            return None;
        }
        let watched = t.trigger.compiled_model().and_then(|m| match &m.kind {
            TriggerKind::ZoneChange(z) if !z.this => {
                z.filter.as_ref().map(|f| f.card_types.clone())
            }
            _ => None,
        });
        watched.or(affected).filter(|types| !types.is_empty())
    })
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

// CombatUtil.canAttack without the turn check.
fn can_attack(g: &GameState, id: ObjectId) -> bool {
    let late = match g.turn.phase {
        Phase::Combat => !matches!(
            g.turn.step,
            None | Some(Step::BeginCombat | Step::DeclareAttackers)
        ),
        Phase::NextMain | Phase::Ending => true,
        _ => false,
    };
    let Some(o) = g.object(id) else { return false };
    g.calculated_card_types(id).contains(&CardType::Creature)
        && !g.is_tapped(id)
        && !g.is_phased_out(id)
        && !late
        && g.can_attack(id)
        && !o.has_static_ability_id(Key::Defender)
        && !o.has_static_ability_id(Key::CantAttack)
        && (!g.is_summoning_sick(id) || o.has_static_ability_id(Key::Haste))
}

fn program_of(g: &GameState, id: ObjectId) -> Option<Fabricate> {
    if let Some(entry) = g
        .stack
        .iter()
        .rev()
        .find(|s| s.ability_id == Some(id) || s.object_id == id)
        && let Some(f) = entry.ability_effects.as_ref().and_then(|p| fabricate(p))
    {
        return Some(f);
    }
    g.object(id)?.abilities.iter().find_map(|a| match &a.kind {
        AbilityKind::Triggered(t) => fabricate(&t.effects),
        _ => None,
    })
}

/// TokenAi.willPayUnlessCost for fabricate on a source that medians its
/// power with a group of permanents (Marionette Master, Cultivator of
/// Blades). Other fabricate sources are left to the generic choice.
pub(in crate::forge) fn fabricate_option(
    g: &GameState,
    c: &SelectOptionsContext,
    memory: &mut Memory,
) -> Option<usize> {
    if c.max != 1 || c.options.len() != 2 || c.options.iter().any(|o| !o.legal) {
        return None;
    }
    let id = c.source?;
    let p = c.player;
    let source = g.object(id)?;
    let group = median_group(source)?;
    let fab = program_of(g, id)?;
    let counters = 'decide: {
        if useless(g, p, id) {
            break 'decide false;
        }
        let mut copy = g.clone();
        if fab.amount > 0 {
            copy.add_counters(id, CounterType::PlusOnePlusOne, fab.amount);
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
            break 'decide defender.is_some_and(|q| {
                g.can_lose_life(q) && state::can_survive(g, &copy, id, q, memory)
            });
        }
        if can_attack(&copy, id) {
            for q in opponents(g, p).map(|o| o.id).collect::<Vec<_>>() {
                if g.can_lose_life(q) && state::can_survive(g, &copy, id, q, memory) {
                    break 'decide true;
                }
            }
        }
        let mut board = g.clone();
        let spawned = board.create_object_from_definition(&fab.token, p, Zone::Battlefield);
        if let Some(o) = board.object_mut(spawned) {
            o.kind = ObjectKind::Token;
        }
        // The token would not survive: Forge pays the counters instead.
        if !board
            .calculated_card_types(spawned)
            .contains(&CardType::Creature)
            || board.calculated_toughness(spawned).unwrap_or(0) < 1
        {
            break 'decide true;
        }
        controls(g, p, &group) as i32 >= copy.calculated_power(id).unwrap_or(0)
    };
    Some(c.options[usize::from(!counters)].index)
}

/// ChangeZoneAi.canBouncePermanent's Felidar Guardian and Saheeli Rai
/// combo: a creature blinking our permanent on entry takes a planeswalker
/// of ours that can copy it, which makes another blink.
pub(in crate::forge) fn copy_walker(
    g: &GameState,
    p: PlayerId,
    source: ObjectId,
    legal: &[Target],
) -> Option<ObjectId> {
    let host = g.object(source)?;
    let entry = host
        .abilities
        .iter()
        .any(|a| matches!(&a.kind, AbilityKind::Triggered(t) if spell::entrance::enters(t)));
    if !host.is_creature() || !entry {
        return None;
    }
    g.battlefield.iter().copied().find(|&id| {
        legal.contains(&Target::Object(id))
            && g.current_controller(id) == Some(p)
            && g.calculated_card_types(id)
                .contains(&CardType::Planeswalker)
            && g.object(id).is_some_and(|o| {
                o.abilities.iter().any(|a| {
                    let AbilityKind::Activated(act) = &a.kind else {
                        return false;
                    };
                    in_program(&act.effects, &mut |e| {
                        e.downcast_ref::<CreateTokenCopyEffect>()
                            .is_some_and(|copy| {
                                matches!(copy.target.base(), ChooseSpec::Object(f)
                                if f.controller == Some(PlayerFilter::You)
                                    && f.card_types.contains(&CardType::Creature))
                            })
                    })
                })
            })
    })
}
