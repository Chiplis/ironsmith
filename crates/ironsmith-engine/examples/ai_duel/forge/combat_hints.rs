// SPDX-License-Identifier: GPL-3.0-or-later
//! The combat hints of Forge's card scripts, recognized from compiled
//! triggers: HasCombatEffect, HasBlockEffect and HasAttackEffect Blocked
//! (AiAttackController.SpellAbilityFactors), LikeLifeLink
//! (DamageAiBase.avoidTargetP) and SacrificeEndCombat
//! (CreatureEvaluator). Forge authors these SVars by hand. See NOTICE.md
//! for the scripted cards each shape covers.
use super::*;
use ironsmith::{
    ChooseSpec, Effect, PlayerFilter, Value,
    effects::{GainLifeEffect, SacrificeTargetEffect, ScheduleDelayedTriggerEffect},
    object::AttachmentTarget,
    resolution::ResolutionProgram,
    target::ObjectFilter,
    triggers::EndOfCombatTrigger,
};
use ironsmith_core::{EventValueSpec, trigger_model::TriggerKind};

// The triggered abilities of an object that function on the battlefield.
fn triggers(g: &GameState, id: ObjectId) -> Vec<(TriggerKind, ResolutionProgram)> {
    g.current_abilities(id)
        .unwrap_or_default()
        .into_iter()
        .filter(|a| a.functions_in(&Zone::Battlefield))
        .filter_map(|a| match a.kind {
            AbilityKind::Triggered(t) => {
                let kind = t.trigger.compiled_model()?.kind.clone();
                Some((kind, t.effects))
            }
            _ => None,
        })
        .collect()
}

// The events of a trigger, with "attacks or blocks" split in two.
fn events(kind: &TriggerKind) -> Vec<&TriggerKind> {
    match kind {
        TriggerKind::Either { left, right } => {
            let mut out = events(&left.kind);
            out.extend(events(&right.kind));
            out
        }
        other => vec![other],
    }
}

fn walk(e: &Effect, test: &mut dyn FnMut(&Effect) -> bool, depth: u8) -> bool {
    if depth > 32 {
        return false;
    }
    let inner = cards::instruction(e);
    if test(e) || !std::ptr::eq(inner, e) && test(inner) {
        return true;
    }
    let mut found = false;
    e.visit_child_effects(&mut |child| found = found || walk(child, test, depth + 1));
    found
}

fn any(program: &ResolutionProgram, mut test: impl FnMut(&Effect) -> bool) -> bool {
    program
        .segments
        .iter()
        .flat_map(|s| &s.default_effects)
        .any(|e| walk(e, &mut test, 0))
}

fn source(f: &ObjectFilter) -> bool {
    f.source
}

// "Whenever this deals damage" (to anything but a player) and "whenever
// this is dealt damage" (enrage, or a source dealing damage to this): the damage triggers of HasCombatEffect.
// Damage to a player is left out; Forge's scripts don't hint it, since an
// unblocked attacker deals that damage anyway.
fn damage_event(kind: &TriggerKind) -> bool {
    match kind {
        TriggerKind::ThisDealsDamage
        | TriggerKind::ThisDealsDamageTo { .. }
        | TriggerKind::ThisDealsCombatDamage
        | TriggerKind::ThisDealsCombatDamageTo { .. } => true,
        TriggerKind::DealsDamage { filter, .. } | TriggerKind::DealsCombatDamage { filter, .. } => {
            source(filter)
        }
        // "Whenever a source deals damage to this" (Phyrexian Obliterator)
        // as well as "whenever this deals damage to".
        TriggerKind::DealsDamageTo {
            source: s,
            target: t,
            ..
        }
        | TriggerKind::DealsCombatDamageTo {
            source: s,
            target: t,
        } => source(s) || source(t),
        TriggerKind::IsDealtDamage { target, .. } => match target.base() {
            ChooseSpec::Source => true,
            ChooseSpec::Object(f) => source(f),
            _ => false,
        },
        _ => false,
    }
}

// "Whenever this becomes blocked": HasAttackEffect Blocked, and afflict,
// which IronSmith compiles to the same trigger.
fn blocked_event(kind: &TriggerKind) -> bool {
    match kind {
        TriggerKind::ThisBecomesBlocked | TriggerKind::ThisBecomesBlockedByObject { .. } => true,
        TriggerKind::BecomesBlocked { filter, .. } => source(filter),
        TriggerKind::BlocksOrBecomesBlockedByObject { subject, .. } => source(subject),
        _ => false,
    }
}

// "Whenever this blocks": HasBlockEffect.
fn block_event(kind: &TriggerKind) -> bool {
    match kind {
        TriggerKind::ThisBlocks | TriggerKind::ThisBlocksObject { .. } => true,
        TriggerKind::Blocks { filter } | TriggerKind::BlocksOneOrMore { filter } => source(filter),
        TriggerKind::BlocksOrBecomesBlockedByObject { subject, .. } => source(subject),
        TriggerKind::BlocksObject { blocker, .. }
        | TriggerKind::BlocksObjectWithLesserPower { blocker, .. } => source(blocker),
        _ => false,
    }
}

fn attack_event(kind: &TriggerKind) -> bool {
    match kind {
        TriggerKind::ThisAttacks => true,
        TriggerKind::Attacks { filter, .. } => source(filter),
        _ => false,
    }
}

// A sacrifice at end of combat is a cost of attacking or blocking, not a
// combat effect (Forge's scripts with SacrificeEndCombat carry no other
// hint).
fn has_trigger(g: &GameState, id: ObjectId, test: impl Fn(&TriggerKind) -> bool) -> bool {
    triggers(g, id).iter().any(|(kind, program)| {
        events(kind).into_iter().any(&test) && !any(program, sacrifices_at_end_of_combat)
    })
}

// SpellAbilityFactors.hasCombatEffect apart from wither and lifelink:
// HasCombatEffect, HasAttackEffect Blocked and afflict.
pub(super) fn combat_effect(g: &GameState, id: ObjectId) -> bool {
    has_trigger(g, id, |k| damage_event(k) || blocked_event(k))
}

// The blocker test of SpellAbilityFactors.calculate apart from wither and
// lifelink: HasCombatEffect or HasBlockEffect.
pub(super) fn block_effect(g: &GameState, id: ObjectId) -> bool {
    has_trigger(g, id, |k| damage_event(k) || block_event(k))
}

// "Whenever enchanted creature deals damage, you gain that much life"
// (Spirit Link, Armadillo Cloak).
fn links_life(kind: &TriggerKind, program: &ResolutionProgram) -> bool {
    let TriggerKind::DealsDamage { filter, .. } = kind else {
        return false;
    };
    filter
        .tagged_constraints
        .iter()
        .any(|c| c.tag.as_str() == "enchanted")
        && any(program, |e| {
            e.downcast_ref::<GainLifeEffect>().is_some_and(|x| {
                matches!(x.amount, Value::EventValue(EventValueSpec::Amount))
                    && matches!(x.player.base(), ChooseSpec::Player(PlayerFilter::You))
            })
        })
}

// LikeLifeLink: DamageAiBase.avoidTargetP treats a creature enchanted by
// such an Aura, whoever controls the Aura, as having lifelink.
pub(super) fn like_lifelink(g: &GameState, id: ObjectId) -> bool {
    g.battlefield.iter().any(|&a| {
        g.object(a).is_some_and(|o| {
            o.aura_attach_filter.is_some()
                && o.attached_to == Some(AttachmentTarget::Object(id))
                && triggers(g, a)
                    .iter()
                    .any(|(kind, program)| links_life(kind, program))
        })
    })
}

// A delayed end of combat trigger that sacrifices the triggering creature.
fn sacrifices_at_end_of_combat(e: &Effect) -> bool {
    let Some(d) = e.downcast_ref::<ScheduleDelayedTriggerEffect>() else {
        return false;
    };
    let end_of_combat = match d.trigger.compiled_model().map(|m| &m.kind) {
        Some(kind) => matches!(kind, TriggerKind::EndOfCombat),
        None => d.trigger.downcast_ref::<EndOfCombatTrigger>().is_some(),
    };
    end_of_combat
        && any(&d.effects, |e| {
            e.downcast_ref::<SacrificeTargetEffect>()
                .is_some_and(|s| match s.target.base() {
                    ChooseSpec::Source | ChooseSpec::Tagged(_) => true,
                    ChooseSpec::Object(f) => {
                        source(f)
                            || f.tagged_constraints
                                .iter()
                                .any(|c| c.tag.as_str() == "triggering")
                    }
                    _ => false,
                })
        })
}

// SacrificeEndCombat: "when this attacks or blocks, sacrifice it at end of
// combat" (Mardu Blazebringer, Crumbling Colossus, Stoic Ephemera). Takes
// the creature's current abilities, which CreatureEvaluator already holds.
pub(super) fn sac_end_combat(abilities: &[ironsmith::ability::Ability]) -> bool {
    abilities.iter().any(|a| {
        let AbilityKind::Triggered(t) = &a.kind else {
            return false;
        };
        a.functions_in(&Zone::Battlefield)
            && t.trigger.compiled_model().is_some_and(|m| {
                events(&m.kind)
                    .into_iter()
                    .any(|k| attack_event(k) || block_event(k))
            })
            && any(&t.effects, sacrifices_at_end_of_combat)
    })
}
