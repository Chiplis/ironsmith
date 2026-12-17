// SPDX-License-Identifier: GPL-3.0-or-later
//! DelayedTriggerAi and ImmediateTriggerAi. The Forge AILogic values are
//! read from the compiled delayed or reflexive trigger: a copy of the next
//! instant or sorcery (SpellCopy), rebound for it (NarsetRebound), a
//! return when a targeted creature dies (SaveCreature) and a reflexive
//! destroy after a creature sacrifice (WeakerCreature). Other reflexive
//! programs ask the handler of their Execute. See NOTICE.md.
use super::*;
use ironsmith::triggers::{SpellCastTrigger, ZoneChangeTrigger, ZonePattern};
use ironsmith::{
    ManaCost, Modification,
    effects::{
        MayEffect, ReflexiveTriggerEffect, ScheduleDelayedTriggerEffect,
        continuous::ApplyContinuousEffect,
    },
};
use ironsmith_core::trigger_model::TriggerKind;

fn walk(e: &Effect, test: &mut impl FnMut(&Effect) -> bool, depth: u8) -> bool {
    if depth >= 32 {
        return false;
    }
    let e = cards::instruction(e);
    if test(e) {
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

// The first resolving instruction. A target announcement ("choose target
// creature") precedes the delayed trigger of Reincarnation.
fn leading(program: &ResolutionProgram) -> Option<&Effect> {
    program
        .segments
        .iter()
        .flat_map(|s| &s.default_effects)
        .map(cards::instruction)
        .find(|e| {
            !matches!(
                e.0.effect_kind(),
                K::TargetOnlyEffect | K::TagTriggeringObjectEffect
            )
        })
}

// "When you cast your next instant or sorcery spell this turn": a delayed
// SpellCast trigger for your own spells. A delayed trigger keeps its
// runtime matcher rather than a compiled model.
fn next_spell(d: &ScheduleDelayedTriggerEffect) -> bool {
    let (filter, caster) = match d.trigger.compiled_model().map(|m| &m.kind) {
        Some(
            TriggerKind::SpellCast { filter, caster }
            | TriggerKind::SpellCastQualified { filter, caster, .. },
        ) => (filter, caster),
        Some(_) => return false,
        None => {
            let Some(t) = d.trigger.downcast_ref::<SpellCastTrigger>() else {
                return false;
            };
            (&t.filter, &t.caster)
        }
    };
    *caster == ironsmith::PlayerFilter::You
        && filter.as_ref().is_none_or(|f| {
            f.card_types.is_empty()
                || f.card_types
                    .iter()
                    .all(|t| matches!(t, CardType::Instant | CardType::Sorcery))
        })
}

// "When that creature dies": a delayed trigger into a graveyard.
fn dies(d: &ScheduleDelayedTriggerEffect) -> bool {
    match d.trigger.compiled_model().map(|m| &m.kind) {
        Some(TriggerKind::ZoneChange(z)) => z.to == Some(Zone::Graveyard),
        Some(_) => false,
        None => d
            .trigger
            .downcast_ref::<ZoneChangeTrigger>()
            .is_some_and(|z| matches!(z.to, ZonePattern::Specific(Zone::Graveyard))),
    }
}

fn copies(d: &ScheduleDelayedTriggerEffect) -> bool {
    any(&d.effects, |e| {
        matches!(
            e.0.effect_kind(),
            K::CopySpellEffect | K::CopySpellForEachTargetEffect
        )
    })
}

fn rebound(d: &ScheduleDelayedTriggerEffect) -> bool {
    any(&d.effects, |e| {
        e.downcast_ref::<ApplyContinuousEffect>().is_some_and(|x| {
            std::iter::once(&x.modification)
                .flatten()
                .chain(&x.additional_modifications)
                .any(|m| matches!(m, Modification::AddAbility(grant) if grant.id() == Key::Rebound))
        })
    })
}

fn delayed(e: &Effect) -> Option<&ScheduleDelayedTriggerEffect> {
    e.downcast_ref::<ScheduleDelayedTriggerEffect>()
}

/// AILogic SpellCopy: the program copies the next instant or sorcery
/// spell (Doublecast, Howl of the Horde). Also the AIPriorityModifier of
/// those cards in ComputerUtilAbility.saEvaluator.
pub(in crate::forge) fn copies_next(program: &ResolutionProgram) -> bool {
    any(program, |e| {
        delayed(e).is_some_and(|d| next_spell(d) && copies(d))
    })
}

/// A battlefield trigger copying your instant or sorcery spells (Sevinne).
/// saEvaluator gives these the same AIPriorityModifier.
pub(in crate::forge) fn copies_casts(o: &Object) -> bool {
    o.abilities.iter().any(|a| {
        let AbilityKind::Triggered(t) = &a.kind else {
            return false;
        };
        matches!(
            t.trigger.compiled_model().map(|m| &m.kind),
            Some(
                TriggerKind::SpellCast {
                    caster: ironsmith::PlayerFilter::You,
                    ..
                } | TriggerKind::SpellCastQualified {
                    caster: ironsmith::PlayerFilter::You,
                    ..
                }
            )
        ) && any(&t.effects, |e| e.0.effect_kind() == K::CopySpellEffect)
    })
}

// getAbilitySourceName compares card names; a spell with the same name or
// another copy spell never counts.
fn candidate(
    g: &GameState,
    p: PlayerId,
    host: ObjectId,
    id: ObjectId,
    copy: bool,
    extra: Option<&ManaCost>,
    memory: &mut Memory,
) -> bool {
    let (Some(h), Some(o)) = (g.object(host), g.object(id)) else {
        return false;
    };
    let instant = o.card_types.contains(&CardType::Instant);
    if id == host
        || !(instant || o.card_types.contains(&CardType::Sorcery))
        || (!copy && o.has_static_ability_id(Key::Rebound))
        || h.name == o.name
    {
        return false;
    }
    let Some(program) = o.spell_effect.as_deref() else {
        return false;
    };
    if copy && copies_next(program) {
        return false;
    }
    // SpellAbility.canPlay: the timing of the spell itself.
    if !instant
        && !o.has_static_ability_id(Key::Flash)
        && (g.turn.active_player != p
            || !g.stack.is_empty()
            || !matches!(g.turn.phase, Phase::FirstMain | Phase::NextMain))
    {
        return false;
    }
    let (score, _) = cast(g, p, id, o, &ironsmith::CastingMethod::Normal, memory);
    if score <= 0 {
        return false;
    }
    // Both costs together for a copy, the spell alone for rebound.
    let Some(own) = o.mana_cost.as_deref() else {
        return true;
    };
    let total = match extra {
        Some(cost) => ManaCost::from_pips(own.pips().iter().chain(cost.pips()).cloned().collect()),
        None => own.clone(),
    };
    if total.mana_value() == 0 && !total.has_x() {
        return true;
    }
    let request = ironsmith::mana_payment::ManaPaymentRequest::new(
        p,
        id,
        ironsmith::costs::PaymentReason::CastSpell,
        total,
    )
    .with_spend_policy(g.mana_spend_policy_for_cast(p, Some(id)));
    ironsmith::mana_payment::check_mana_payment(g, &request).is_ok()
}

// An instant or sorcery in hand the AI would cast this turn.
fn reason(g: &GameState, p: PlayerId, host: ObjectId, copy: bool, memory: &mut Memory) -> bool {
    let extra = copy
        .then(|| g.object(host).and_then(|h| h.mana_cost.as_deref().cloned()))
        .flatten();
    g.players[p.index()]
        .hand
        .clone()
        .into_iter()
        .filter(|&id| candidate(g, p, host, id, copy, extra.as_ref(), memory))
        .count()
        > 0
}

// ComputerUtilCard.isUselessCreature for a creature of our own.
fn useful(g: &GameState, id: ObjectId) -> bool {
    !equipment::useless(g, id)
}

fn save_creature(
    g: &GameState,
    p: PlayerId,
    id: ObjectId,
    program: &ResolutionProgram,
    plan: &mut Plan,
    memory: &Memory,
) -> i32 {
    let reqs = ironsmith::game_loop::extract_target_requirements_from_program_with_modes(
        g,
        program,
        p,
        Some(id),
        None,
    );
    let [req] = reqs.as_slice() else {
        return 0;
    };
    // DelayedTrigger is none of the saviour APIs predictThreatenedObjects
    // checks for destruction; lethal damage still counts.
    let threatened: Vec<_> = g
        .battlefield
        .iter()
        .copied()
        .filter(|&c| {
            g.current_controller(c) == Some(p)
                && g.calculated_card_types(c).contains(&CardType::Creature)
                && req.legal_targets.contains(&Target::Object(c))
                && useful(g, c)
                && threat::dying(g, c, memory.profile, Role::Destroy)
        })
        .collect();
    let Some(best) = threatened
        .iter()
        .copied()
        .min_by_key(|&c| std::cmp::Reverse(body(g, c).value))
    else {
        return 0;
    };
    plan.announcement.targets = Some(vec![Target::Object(best)]);
    1000 + body(g, best).value
}

// CopySpellAbilityAi.chkDrawback for the Execute of a later delayed copy
// (the raid half of Howl of the Horde). The Execute copies the triggering
// spell by Defined$, without targeting, and is neither mandatory nor
// AILogic Always: checkApiLogic refuses it with an empty stack, and with a
// spell on the stack it either fails CHANCE_TO_COPY_OWN_SPELL_WHILE_ON_STACK
// or skips the targeting block and reaches the same mandatory/Always check.
// So it is refused whatever is on the stack.
fn later_copy(program: &ResolutionProgram) -> bool {
    let mut copies_found = 0;
    any(program, |e| {
        if delayed(e).is_some_and(|d| next_spell(d) && copies(d)) {
            copies_found += 1;
        }
        false
    });
    copies_found > 1
}

/// DelayedTriggerAi.canPlay and ImmediateTriggerAi.canPlay for a program
/// led by a delayed or reflexive trigger.
pub(super) fn score(
    g: &GameState,
    p: PlayerId,
    id: ObjectId,
    program: &ResolutionProgram,
    activation: Option<&ironsmith::ability::ActivatedAbility>,
    plan: &mut Plan,
    memory: &mut Memory,
) -> Option<i32> {
    let first = leading(program)?;
    if let Some(d) = delayed(first) {
        if next_spell(d) && copies(d) {
            let willing = reason(g, p, id, true, memory) && !later_copy(program);
            return Some(if willing { 900 } else { 0 });
        }
        if next_spell(d) && rebound(d) {
            return Some(if reason(g, p, id, false, memory) {
                900
            } else {
                0
            });
        }
        if dies(d)
            && program
                .segments
                .iter()
                .flat_map(|s| &s.default_effects)
                .any(|e| cards::instruction(e).0.effect_kind() == K::TargetOnlyEffect)
        {
            return Some(save_creature(g, p, id, program, plan, memory));
        }
        // The generic path asks canPlaySa of the delayed Execute now.
        let [segment] = program.segments.as_slice() else {
            return None;
        };
        let [_] = segment.default_effects.as_slice() else {
            return None;
        };
        let (score, _) = program_score(g, p, id, &d.effects, false, activation, memory);
        return Some(score);
    }
    reflexive(g, p, id, program, activation, memory)
}

// An optional sacrifice of a creature you control, then "when you do".
fn sacrifice_then<'a>(
    program: &'a ResolutionProgram,
) -> Option<(&'a MayEffect, &'a ReflexiveTriggerEffect)> {
    // The reflexive trigger is compiled as its own segment.
    let top: Vec<_> = program
        .segments
        .iter()
        .flat_map(|s| &s.default_effects)
        .collect();
    let [may, then] = top.as_slice() else {
        return None;
    };
    let may = cards::instruction(*may).downcast_ref::<MayEffect>()?;
    let then = cards::instruction(*then).downcast_ref::<ReflexiveTriggerEffect>()?;
    let creature = |f: &ironsmith::ObjectFilter| f.card_types.contains(&CardType::Creature);
    let sacrifice = may
        .effects
        .iter()
        .any(|e| cards::instruction(e).0.effect_kind() == K::SacrificePlayerEffect);
    let creatures = may.effects.iter().map(cards::instruction).any(|e| {
        e.downcast_ref::<ironsmith_core::SacrificePlayerEffect>()
            .is_some_and(|s| creature(&s.filter))
            || e.downcast_ref::<ironsmith::effects::ChooseObjectsEffect>()
                .is_some_and(|c| creature(&c.filter))
    });
    (sacrifice && creatures).then_some((may, then))
}

// ImmediateTriggerAi.canPlay: a program led by a reflexive trigger, or by
// an optional cost ("you may ...") followed by "when you do", is played
// when its Execute would be played (canPlaySa(Execute) == WillPlay).
fn immediate(program: &ResolutionProgram) -> Option<&ReflexiveTriggerEffect> {
    if let Some(r) = leading(program).and_then(|e| e.downcast_ref::<ReflexiveTriggerEffect>()) {
        return Some(r);
    }
    let top: Vec<_> = program
        .segments
        .iter()
        .flat_map(|s| &s.default_effects)
        .map(cards::instruction)
        .collect();
    let [may, then] = top.as_slice() else {
        return None;
    };
    may.downcast_ref::<MayEffect>()?;
    then.downcast_ref::<ReflexiveTriggerEffect>()
}

// AILogic WeakerCreature (an optional creature sacrifice, then a reflexive
// destroy): the sacrifice must buy removal of a much better creature.
// ImmediateTriggerAi then asks canPlaySa of the Execute.
fn reflexive(
    g: &GameState,
    p: PlayerId,
    id: ObjectId,
    program: &ResolutionProgram,
    activation: Option<&ironsmith::ability::ActivatedAbility>,
    memory: &mut Memory,
) -> Option<i32> {
    let then = immediate(program)?;
    let weaker = sacrifice_then(program).is_some_and(|(_, t)| {
        t.effects
            .iter()
            .any(|e| cards::instruction(e).0.effect_kind() == K::DestroyEffect)
    });
    if weaker && !weaker_creature(g, p) {
        return Some(0);
    }
    let execute = ResolutionProgram::from(then.effects.clone());
    let (score, _) = program_score(g, p, id, &execute, true, activation, memory);
    Some(score)
}

fn weaker_creature(g: &GameState, p: PlayerId) -> bool {
    let ours: Vec<_> = g
        .battlefield
        .iter()
        .copied()
        .filter(|&c| {
            g.current_controller(c) == Some(p)
                && g.calculated_card_types(c).contains(&CardType::Creature)
        })
        .collect();
    // getWorstCreatureAI keeps the first of equal values.
    let Some(worst) = ours.iter().map(|&c| body(g, c).value).min() else {
        return false;
    };
    g.battlefield.iter().any(|&c| {
        g.current_controller(c)
            .is_some_and(|owner| g.are_opponents(p, owner))
            && g.calculated_card_types(c).contains(&CardType::Creature)
            && worst + 100 < body(g, c).value
    })
}
