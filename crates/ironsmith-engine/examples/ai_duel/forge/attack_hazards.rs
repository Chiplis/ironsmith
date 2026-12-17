// SPDX-License-Identifier: GPL-3.0-or-later
//! AiAttackController.isEffectiveAttacker with the attack triggers of
//! ComputerUtilCombat.combatTriggerWillTrigger, and the card logics of
//! declareAttackers and doAssault that Forge keys on card names: Lightmine
//! Field, Revenge of Ravens, Season of the Witch, Rabble Rousing against
//! Darien, King of Kjeldor and Kazuul, Tyrant of the Cliffs, and Beastmaster
//! Ascension. Each card is recognized from its compiled triggers.
use super::*;
use evaluate::Body;
use ironsmith::{
    ConditionExpr, Effect, PlayerFilter, Value,
    effects::{
        CreateTokenEffect, DealDamageEachEffect, DestroyEffect, ForEachObject, LoseLifeEffect,
        ModifyPowerToughnessEffect, PutCountersEffect,
    },
    object::{AttachmentTarget, AuraAttachmentFilterRuntimeExt as _, CounterType},
    resolution::ResolutionProgram,
    target::ObjectFilter,
};
use ironsmith_core::{EventValueSpec, trigger_model::TriggerKind};

fn permanents(g: &GameState, p: PlayerId) -> impl Iterator<Item = ObjectId> + '_ {
    g.battlefield
        .iter()
        .copied()
        .filter(move |&id| g.current_controller(id) == Some(p) && !g.is_phased_out(id))
}

// The triggers of a permanent that function on the battlefield.
fn triggers(g: &GameState, id: ObjectId) -> Vec<(TriggerKind, ResolutionProgram)> {
    conditioned(g, id)
        .into_iter()
        .map(|(kind, program, _)| (kind, program))
        .collect()
}

// The triggers with their intervening-if conditions.
fn conditioned(
    g: &GameState,
    id: ObjectId,
) -> Vec<(TriggerKind, ResolutionProgram, Option<ConditionExpr>)> {
    g.current_abilities(id)
        .unwrap_or_default()
        .into_iter()
        .filter(|a| a.functions_in(&Zone::Battlefield))
        .filter_map(|a| match a.kind {
            AbilityKind::Triggered(t) => {
                let kind = t.trigger.compiled_model()?.kind.clone();
                Some((kind, t.effects, t.intervening_if))
            }
            _ => None,
        })
        .collect()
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

fn matches(
    g: &GameState,
    filter: &ObjectFilter,
    p: PlayerId,
    source: ObjectId,
    id: ObjectId,
) -> bool {
    // The attacked defender is unknown before the declaration. Forge only
    // rejects attacks on the source controller, which a trigger of ours
    // can't see from our own attackers.
    let mut filter = filter.clone();
    filter.attacking_player_or_planeswalker_controlled_by = None;
    filter.attacking_player_only = false;
    filter.targets_only_player = None;
    let ctx = g.filter_context_for(p, Some(source));
    ironsmith_core::AuraAttachmentFilter::Object(filter).matches_target(
        AttachmentTarget::Object(id),
        &ctx,
        g,
    )
}

// Trigger.requirementsCheck: the IsPresent$ of "attacks while you control"
// and the intervening-if condition (CheckSVar$ and Condition$) in the
// current state. A condition the evaluator can't decide before the event
// doesn't reject the trigger.
fn requirements(
    g: &GameState,
    p: PlayerId,
    source: ObjectId,
    kind: &TriggerKind,
    condition: Option<&ConditionExpr>,
) -> bool {
    let holds = |c: &ConditionExpr| {
        ironsmith::condition_eval::evaluate_condition_cast_time_checked(g, c, p, source)
            .unwrap_or(true)
    };
    match kind {
        TriggerKind::ThisAttacksWhileYouControl { filter }
            if !permanents(g, p).any(|id| matches(g, filter, p, source, id)) =>
        {
            return false;
        }
        TriggerKind::ConditionQualified {
            trigger, condition, ..
        } if !holds(condition) || !requirements(g, p, source, &trigger.kind, None) => {
            return false;
        }
        _ => {}
    }
    condition.is_none_or(holds)
}

// combatTriggerWillTrigger for an attacker with no blocker yet: the Attacks
// and AttackerUnblocked modes. An attack trigger also counts for any other
// attacker once its own source is attacking, unless it requires attacking
// alone.
fn will_trigger(
    g: &GameState,
    p: PlayerId,
    source: ObjectId,
    kind: &TriggerKind,
    attacker: ObjectId,
    declared: &[ObjectId],
    candidates: usize,
) -> bool {
    let attacking = declared.contains(&source);
    match kind {
        // "While" qualifiers are checked with the requirements.
        TriggerKind::ConditionQualified { trigger, .. } => {
            will_trigger(g, p, source, &trigger.kind, attacker, declared, candidates)
        }
        TriggerKind::ThisAttacks
        | TriggerKind::ThisAttacksWhileYouControl { .. }
        | TriggerKind::ThisAttacksPlayerWhoControlsAtLeast { .. }
        | TriggerKind::ThisAttacksPlayerWithMostLife
        | TriggerKind::ThisAttacksWithGreaterPower
        | TriggerKind::ThisAttacksWhileSaddled => attacker == source || attacking,
        TriggerKind::Attacks { filter } | TriggerKind::AttacksWhileSaddled { filter } => {
            matches(g, filter, p, source, attacker)
                || attacking && matches(g, filter, p, source, source)
        }
        TriggerKind::AttacksAlone { filter } => {
            candidates == 1 && matches(g, filter, p, source, attacker)
        }
        TriggerKind::ThisAttacksAndIsntBlocked => attacker == source,
        TriggerKind::AttacksAndIsntBlocked { filter } => matches(g, filter, p, source, attacker),
        _ => false,
    }
}

// isEffectiveAttacker. `declared` holds the attackers already in combat and
// `candidates` the number of creatures that can attack.
#[allow(clippy::too_many_arguments)]
pub(super) fn effective(
    g: &GameState,
    p: PlayerId,
    id: ObjectId,
    a: &Body,
    exalted: i32,
    declared: &[ObjectId],
    candidates: usize,
    aggression6: bool,
) -> bool {
    if a.life <= 0 {
        return false;
    }
    if attack_rules::effective(
        a.damage(),
        exalted,
        declared.is_empty(),
        candidates,
        aggression6,
    ) {
        return true;
    }
    permanents(g, p).any(|source| {
        conditioned(g, source).iter().any(|(kind, _, condition)| {
            will_trigger(g, p, source, kind, id, declared, candidates)
                && requirements(g, p, source, kind, condition.as_ref())
        })
    })
}

// The HasAttackEffect hint (and annihilator in SpellAbilityFactors). Forge
// scripts set it by hand on about half of the creatures with an attack
// trigger of their own, so it isn't derivable from the trigger. An
// unconditional attack trigger of the creature itself with an effect stands
// in for it, so a creature that survives a harmless block attacks for the
// trigger. "While" and intervening-if triggers don't count.
pub(super) fn has_attack_effect(g: &GameState, id: ObjectId) -> bool {
    let Some(p) = g.current_controller(id) else {
        return false;
    };
    conditioned(g, id).iter().any(|(kind, program, condition)| {
        condition.is_none()
            && !matches!(
                kind,
                TriggerKind::ConditionQualified { .. }
                    | TriggerKind::ThisAttacksWhileYouControl { .. }
            )
            && will_trigger(g, p, id, kind, id, &[], 0)
            && any(program, |_| true)
    })
}

// predictPowerBonusOfAttacker for battle cry: once a source whose attack
// trigger boosts each other attacking creature is declared, the attackers
// after it are evaluated with that bonus.
pub(super) fn battle_cry(g: &GameState, declared: &[ObjectId], attacker: ObjectId) -> i32 {
    let mut bonus = 0i32;
    for &source in declared.iter().filter(|&&s| s != attacker) {
        let Some(p) = g.current_controller(source) else {
            continue;
        };
        for (kind, program, condition) in conditioned(g, source) {
            if !will_trigger(g, p, source, &kind, source, &[], 0)
                || !requirements(g, p, source, &kind, condition.as_ref())
            {
                continue;
            }
            any(&program, |e| {
                if let Some(each) = e.downcast_ref::<ForEachObject>()
                    && each.filter.attacking
                    && each.filter.other
                {
                    for inner in &each.effects {
                        if let Some(x) =
                            cards::instruction(inner).downcast_ref::<ModifyPowerToughnessEffect>()
                            && let Some(n) = x.power.constant_integer()
                        {
                            bonus = bonus.saturating_add(n.clamp(-100, 100) as i32);
                        }
                    }
                }
                false
            });
        }
    }
    bonus
}

// Season of the Witch: an end step trigger that destroys the untapped
// creatures that didn't attack. Every creature that can attack does.
pub(super) fn season(g: &GameState) -> bool {
    g.battlefield.iter().any(|&id| {
        triggers(g, id).iter().any(|(kind, program)| {
            matches!(kind, TriggerKind::BeginningOfEndStep { .. })
                && any(program, |e| {
                    e.downcast_ref::<DestroyEffect>().is_some_and(|d| {
                        let ironsmith::ChooseSpec::All(f) = d.spec.base() else {
                            return false;
                        };
                        f.untapped && f.didnt_attack_this_turn
                    })
                })
        })
    })
}

// Lightmine Field: a trigger for one or more attacking creatures that
// damages each of them.
fn lightmine(g: &GameState) -> bool {
    g.battlefield.iter().any(|&id| {
        triggers(g, id).iter().any(|(kind, program)| {
            matches!(kind, TriggerKind::AttacksOneOrMore { .. })
                && any(program, |e| {
                    e.downcast_ref::<DealDamageEachEffect>().is_some()
                })
        })
    })
}

// Revenge of Ravens: a defending permanent drains the controller of each
// creature attacking it.
fn ravens(g: &GameState, foe: PlayerId) -> bool {
    permanents(g, foe).any(|id| {
        triggers(g, id).iter().any(|(kind, program)| {
            matches!(kind, TriggerKind::AttacksYou { .. })
                && any(program, |e| {
                    e.downcast_ref::<LoseLifeEffect>().is_some_and(|x| {
                        matches!(
                            x.player.base(),
                            ironsmith::ChooseSpec::Player(PlayerFilter::ControllerOf(_))
                        )
                    })
                })
        })
    })
}

fn creates_tokens(program: &ResolutionProgram, counted: bool) -> bool {
    any(program, |e| {
        e.downcast_ref::<CreateTokenEffect>().is_some_and(|t| {
            !counted || matches!(t.count, Value::EventValue(EventValueSpec::Amount))
        })
    })
}

// Rabble Rousing, counted against Darien, King of Kjeldor and Kazuul,
// Tyrant of the Cliffs. Forge only makes decisive attacks into a player
// whose token makers outnumber ours.
fn outnumbered_by_tokens(g: &GameState, p: PlayerId, foe: PlayerId) -> bool {
    let count = |player: PlayerId, test: &dyn Fn(&TriggerKind, &ResolutionProgram) -> bool| {
        permanents(g, player)
            .filter(|&id| triggers(g, id).iter().any(|(k, prog)| test(k, prog)))
            .count()
    };
    let rousing = count(p, &|kind, program| {
        matches!(kind, TriggerKind::AttacksOneOrMore { filter } if filter.controller == Some(PlayerFilter::You))
            && creates_tokens(program, true)
    });
    let darien = count(foe, &|kind, program| {
        matches!(
            kind,
            TriggerKind::DealsDamageToPlayer {
                player: PlayerFilter::You,
                ..
            }
        ) && creates_tokens(program, true)
    });
    let kazuul = count(foe, &|kind, program| {
        matches!(kind, TriggerKind::Attacks { filter } if filter.controller == Some(PlayerFilter::Opponent))
            && creates_tokens(program, false)
    });
    (rousing as i64) - (darien as i64) - (kazuul as i64) < 0
}

// Beastmaster Ascension: a quest counter for each attacking creature of
// ours. doAssault attacks with everything when at least two creatures can
// attack and enough of them reach Forge's seven counters.
pub(super) fn ascension(g: &GameState, p: PlayerId, candidates: usize) -> bool {
    if candidates <= 1 {
        return false;
    }
    let mut needed = None::<usize>;
    for id in permanents(g, p) {
        let quests = triggers(g, id).iter().any(|(kind, program)| {
            matches!(kind, TriggerKind::Attacks { filter } if filter.controller == Some(PlayerFilter::You))
                && any(program, |e| {
                    e.downcast_ref::<PutCountersEffect>().is_some_and(|x| {
                        x.counter_type == CounterType::Quest
                            && matches!(x.target.base(), ironsmith::ChooseSpec::Source)
                    })
                })
        });
        if quests {
            let have = g.counter_count(id, CounterType::Quest) as usize;
            let left = 7usize.saturating_sub(have);
            needed = Some(needed.map_or(left, |n| n.min(left)));
        }
    }
    needed.is_some_and(|n| candidates >= n.min(7))
}

// The attackers that remain after the forced ones in declareAttackers.
// None means Forge stops with only the forced attackers.
#[allow(clippy::too_many_arguments)]
pub(super) fn remaining(
    g: &GameState,
    p: PlayerId,
    foe: PlayerId,
    army: &[ObjectId],
    forced: &[ObjectId],
    defenders: &[(ObjectId, Body)],
    assault: bool,
    max: Option<usize>,
    aggro: bool,
) -> Option<Vec<ObjectId>> {
    // this.attackers after doAssault's sortByPowerDesc.
    let mut left: Vec<_> = army
        .iter()
        .copied()
        .filter(|id| !forced.contains(id))
        .collect();
    left.sort_by_key(|&id| std::cmp::Reverse(evaluate::combat_power(g, id)));
    if lightmine(g) {
        // doLightmineFieldAttackLogic: an attacker survives if its toughness
        // exceeds the number of attackers so far, plus the strongest
        // blocker's power for profiles that don't play aggro.
        let toughness = |id| g.calculated_toughness(id).unwrap_or_default();
        let mut sorted = left.clone();
        sorted.sort_by_key(|&id| std::cmp::Reverse(toughness(id)));
        let blockers: Vec<_> = defenders
            .iter()
            .filter(|(b, _)| {
                !g.is_tapped(*b)
                    && g.can_block(*b)
                    && army.iter().any(|&a| combat::legal_block(g, a, *b))
            })
            .map(|(b, _)| g.calculated_power(*b).unwrap_or_default())
            .collect();
        let reference = if !aggro {
            blockers.iter().copied().max().unwrap_or(0)
        } else {
            0
        };
        let mut i = forced.len() as i32;
        let mut unsafe_ = vec![];
        for id in sorted {
            i += 1;
            if i + reference >= toughness(id) {
                unsafe_.push(id);
            }
        }
        left.retain(|id| !unsafe_.contains(id));
    }
    if ravens(g, foe) {
        // doRevengeOfRavensAttackLogic: never pay our life total.
        // canLoseLife && !cantLoseForZeroOrLessLife.
        let life = if g.can_lose_life(p)
            && g.can_lose_game(p)
            && !g
                .effect_store
                .cant_effects
                .cant_lose_game_for_zero_life
                .contains(&p)
        {
            g.players[p.index()].life.max(0) as usize
        } else {
            usize::MAX
        };
        let max = max.unwrap_or(usize::MAX - 1);
        if max.min(forced.len()) >= life {
            return None;
        }
        left.retain(|&id| evaluate::combat_power(g, id) > 1);
        if max.min(left.len()) >= life {
            return None;
        }
    }
    if !assault && outnumbered_by_tokens(g, p, foe) {
        return None;
    }
    Some(left)
}
