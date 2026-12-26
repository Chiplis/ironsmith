//! Link result-dependent continuations before resolving pronouns or splitting
//! sentences into independently lowered resolution segments.
use super::*;
use crate::cards::builders::{IfResultPredicate, ReplacementActionAst};
use ironsmith_core::tag::TagKeyWalk;

fn action(effect: &EffectAst) -> Option<&SubjectVerbActionAst> {
    match sentence_tail(effect) {
        EffectAst::SubjectVerb(verb) => Some(&verb.action),
        _ => None,
    }
}

fn is_arrival(effect: &EffectAst) -> bool {
    matches!(
        action(effect),
        Some(SubjectVerbActionAst::ZoneMoves(
            ZoneMoveActionAst::ReturnToBattlefield { .. }
                | ZoneMoveActionAst::MoveToZone {
                    zone: crate::zone::Zone::Battlefield,
                    ..
                }
        ))
    )
}

fn is_rider(effect: &EffectAst) -> bool {
    if let EffectAst::Coordination(group) = sentence_tail(effect) {
        return !group.members.is_empty()
            && group.members.iter().all(|m| {
                !m.effects.is_empty()
                    && m.effects.iter().all(|e| {
                        is_rider(e)
                            && e.contains_tag_key(crate::tag::CompilerReferenceTag::It.as_str())
                    })
            });
    }
    matches!(
        action(effect),
        Some(
            SubjectVerbActionAst::Grants(GrantActionAst::GrantAbilitiesToTarget { .. })
                | SubjectVerbActionAst::Replacements(
                    ReplacementActionAst::RegisterZoneReplacement { .. }
                )
                | SubjectVerbActionAst::PermanentState(
                    crate::cards::builders::PermanentStateActionAst::Untap { .. }
                )
        )
    )
}

fn delay(effect: &mut EffectAst) -> Option<&mut Vec<EffectAst>> {
    match sentence_tail_mut(effect) {
        EffectAst::Delayed(
            DelayedEffectAst::DelayedUntilNextUpkeep { effects, .. }
            | DelayedEffectAst::DelayedUntilNextEndStep { effects, .. }
            | DelayedEffectAst::DelayedUntilEndOfCombat { effects, .. }
            | DelayedEffectAst::DelayedTriggerThisTurn { effects, .. }
            | DelayedEffectAst::DelayedTriggerForDuration { effects, .. },
        ) => Some(effects),
        _ => None,
    }
}

fn result_body(effect: &mut EffectAst) -> Option<&mut Vec<EffectAst>> {
    match sentence_tail_mut(effect) {
        EffectAst::Conditionals(ConditionalEffectAst::IfResult {
            predicate: IfResultPredicate::Did | IfResultPredicate::DidNot,
            effects,
        }) => Some(effects),
        EffectAst::Conditionals(ConditionalEffectAst::Conditional {
            if_true, if_false, ..
        }) if if_false.is_empty() => Some(if_true),
        _ => None,
    }
}

// "If you do, create/return ... . [It gains ... .] Exile it at ..."
// A delay that only disposes of this result has no independent subject.
// An unrelated sentence terminates the chain.
fn destination<'a>(
    previous: &'a mut EffectAst,
    next: &EffectAst,
) -> Option<&'a mut Vec<EffectAst>> {
    let it = crate::tag::CompilerReferenceTag::It.as_str();
    if !next.contains_tag_key(it) {
        return None;
    }
    // Preserve independent actions that happen to share a sentence.
    if matches!(next, EffectAst::SourceSentence{effects,..} if effects.len()!=1) {
        return None;
    }
    if matches!(sentence_tail(previous), EffectAst::Delayed(_)) && is_rider(next) {
        let delayed = delay(previous)?;
        let last = delayed.iter().rev().find(|e| !is_rider(e))?;
        if is_arrival(last)
            || matches!(
                action(last),
                Some(SubjectVerbActionAst::Counters(
                    CounterActionAst::PutCounters { .. }
                ))
            ) && last.contains_tag_key(it)
        {
            return Some(delayed);
        }
        return None;
    }
    // A delayed return needs the optional exile to have happened.
    if matches!(
        sentence_tail(previous),
        EffectAst::Conditionals(ConditionalEffectAst::TrailingIf { .. })
    ) {
        let EffectAst::Conditionals(ConditionalEffectAst::TrailingIf { effects, .. }) =
            sentence_tail_mut(previous)
        else {
            return None;
        };
        let [EffectAst::Permissions(PermissionEffectAst::MayByPlayer { effects, .. })] =
            effects.as_mut_slice()
        else {
            return None;
        };
        let [exile] = effects.as_slice() else {
            return None;
        };
        let EffectAst::Delayed(DelayedEffectAst::DelayedUntilNextEndStep {
            effects: returns, ..
        }) = sentence_tail(next)
        else {
            return None;
        };
        let [arrival] = returns.as_slice() else {
            return None;
        };
        return (is_arrival(arrival)
            && matches!(
                action(exile),
                Some(SubjectVerbActionAst::ZoneMoves(
                    ZoneMoveActionAst::Exile { .. }
                ))
            ))
        .then_some(effects);
    }
    let branch = result_body(previous);
    if let Some(body) = branch {
        let last = body.last()?;
        if matches!(sentence_tail(last), EffectAst::Delayed(_))
            && is_rider(next)
            && !matches!(action(next), Some(SubjectVerbActionAst::Replacements(_)))
        {
            let delayed = delay(body.last_mut()?)?;
            if delayed.last().is_some_and(is_arrival) {
                return Some(delayed);
            }
            return None;
        }
        let produced = body
            .iter()
            .rev()
            .find(|e| !is_rider(e) && !matches!(sentence_tail(e), EffectAst::Delayed(_)))?;
        if matches!(action(next), Some(SubjectVerbActionAst::Cant { .. }))
            && matches!(
                action(produced),
                Some(
                    SubjectVerbActionAst::StatChanges(StatChangeActionAst::Pump { .. })
                        | SubjectVerbActionAst::PermanentState(
                            crate::cards::builders::PermanentStateActionAst::Tap { .. }
                                | crate::cards::builders::PermanentStateActionAst::TapAll { .. }
                        )
                )
            )
        {
            return Some(body);
        }
        if matches!(
            sentence_tail(next),
            EffectAst::Delayed(DelayedEffectAst::DelayedTriggerThisTurn { .. })
        ) && matches!(sentence_tail(produced), EffectAst::ObjectChoices(_))
        {
            return Some(body);
        }
        if matches!(
            sentence_tail(next),
            EffectAst::Conditionals(ConditionalEffectAst::Conditional {
                predicate: PredicateAst::ItMatches(_),
                ..
            })
        ) && matches!(
            action(produced),
            Some(SubjectVerbActionAst::RevealLook(
                RevealLookActionAst::RevealTop
            ))
        ) {
            return Some(body);
        }
        if !is_arrival(produced)
            && !matches!(action(produced), Some(SubjectVerbActionAst::Tokens(_)))
        {
            return None;
        }
        if is_rider(next)
            || matches!(
                sentence_tail(next),
                EffectAst::Delayed(
                    DelayedEffectAst::DelayedUntilNextEndStep { .. }
                        | DelayedEffectAst::DelayedUntilEndOfCombat { .. }
                )
            )
        {
            return Some(body);
        }
    }
    None
}

pub(super) fn bind(effects: &mut Vec<EffectAst>) {
    if effects.len() < 2 {
        return;
    }
    let mut out = Vec::with_capacity(effects.len());
    for (i, mut current) in effects.drain(..).enumerate() {
        let Some(previous) = out.last_mut() else {
            out.push(current);
            continue;
        };
        let next = &mut current;
        // Opposite outcomes of a copy choice share the original selection.
        if let EffectAst::Conditionals(ConditionalEffectAst::Conditional {
            predicate,
            if_true,
            if_false,
        }) = sentence_tail_mut(previous)
            && if_false.is_empty()
            && let EffectAst::Conditionals(ConditionalEffectAst::Conditional {
                predicate: PredicateAst::Not(negative),
                if_true: alternative,
                if_false: empty,
            }) = sentence_tail_mut(next)
            && empty.is_empty()
            && negative.as_ref() == predicate
            && let [EffectAst::Permissions(PermissionEffectAst::MayByPlayer { effects: copy, .. })] =
                if_true.as_slice()
            && let [copy] = copy.as_slice()
            && matches!(
                action(copy),
                Some(SubjectVerbActionAst::Tokens(
                    crate::cards::builders::TokenActionAst::CreateTokenCopy { .. }
                ))
            )
        {
            *if_false = std::mem::take(alternative);
            continue;
        }
        if let Some(body) = destination(previous, next) {
            body.push(current);
            continue;
        }
        // A reflexive "when you put ... this way" consumes the object
        // *after* the zone change. The alternative (e.g. put into hand)
        // must neither supply the tag nor become the reflexive source.
        if let EffectAst::Conditionals(ConditionalEffectAst::WhenResult {
            predicate: IfResultPredicate::PriorEffectResult(result),
            effects: follow,
        }) = sentence_tail_mut(next)
            && result.action == ironsmith_core::PriorEffectAction::PutOntoBattlefield
            && result.quantifier == ironsmith_core::PriorEffectResultQuantifier::One
            && let Some(first) = follow.first_mut()
            && first.contains_tag_key(crate::tag::CompilerReferenceTag::It.as_str())
            && let EffectAst::Conditionals(ConditionalEffectAst::Conditional { if_true, .. }) =
                sentence_tail_mut(previous)
            && let [arrival] = if_true.as_mut_slice()
            && is_arrival(arrival)
        {
            let tag = ironsmith_compiler_semantic::tag::sentence_helper_tag("arrival", 0, i, 0);
            first.map_tag_keys(&mut |key| {
                if key.as_str() == crate::tag::CompilerReferenceTag::It.as_str() {
                    *key = tag.key.clone();
                }
            });
            let inner = std::mem::replace(arrival, EffectAst::Sequence { effects: vec![] });
            *arrival = EffectAst::TagAffected {
                effect: Box::new(inner),
                tag,
            };
        }
        out.push(current);
    }
    *effects = out;
}
