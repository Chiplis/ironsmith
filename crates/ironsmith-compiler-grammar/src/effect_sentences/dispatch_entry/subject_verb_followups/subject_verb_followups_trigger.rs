use crate::word_primitives::WordWindows as _;
use super::*;
use crate::cards::builders::SourcePredicateAst;

pub(super) fn bind_demonstrative_land_match_to_triggering_object(
    predicate: PredicateAst,
) -> PredicateAst {
    match predicate {
        PredicateAst::Source(SourcePredicateAst::SourceMatches(filter))
        | PredicateAst::ItMatches(filter)
        | PredicateAst::TargetMatches(filter)
            if filter.demonstrative_antecedent_surface()
                == Some(ironsmith_core::DemonstrativeAntecedentSurface::Land) =>
        {
            PredicateAst::TaggedMatches(crate::tag::CompilerReferenceTag::Triggering.bind(), filter)
        }
        PredicateAst::Not(inner) => PredicateAst::Not(Box::new(
            bind_demonstrative_land_match_to_triggering_object(*inner),
        )),
        PredicateAst::And(left, right) => PredicateAst::And(
            Box::new(bind_demonstrative_land_match_to_triggering_object(*left)),
            Box::new(bind_demonstrative_land_match_to_triggering_object(*right)),
        ),
        PredicateAst::Or(left, right) => PredicateAst::Or(
            Box::new(bind_demonstrative_land_match_to_triggering_object(*left)),
            Box::new(bind_demonstrative_land_match_to_triggering_object(*right)),
        ),
        other => other,
    }
}

pub(super) fn replace_event_amount_with_value(value: &mut Value, replacement: &Value) {
    match value {
        Value::EventValue(crate::effect::EventValueSpec::Amount) => {
            *value = replacement.clone();
        }
        Value::EventValueOffset(crate::effect::EventValueSpec::Amount, offset) => {
            *value = Value::Add(
                Box::new(replacement.clone()),
                Box::new(Value::Fixed(*offset)),
            );
        }
        Value::Add(left, right) | Value::Min(left, right) => {
            replace_event_amount_with_value(left, replacement);
            replace_event_amount_with_value(right, replacement);
        }
        Value::Scaled(inner, _)
        | Value::DividedRoundedDown(inner, _)
        | Value::HalfRoundedDown(inner)
        | Value::SurfaceHinted { value: inner, .. } => {
            replace_event_amount_with_value(inner, replacement);
        }
        _ => {}
    }
}

/// Keep an object-dependent continuation inside the reflexive trigger that
/// establishes its antecedent. A `WhenResult` lowers to a new stack entry, so
/// leaving the continuation as an outer sibling would make it execute before
/// the tagged object exists.
pub(super) fn post_rule_reflexive_object_followup(
    state: &mut SentenceDispatchState<'_>,
    _sentences: &[SentenceInput],
    _sentence_idx: usize,
    _sentence_tokens: &[OwnedLexToken],
    sentence_effects: &mut Vec<EffectAst>,
) -> Result<Option<PostParseFollowupResult>, CardTextError> {
    let references_reflexive_object = crate::tag_support::effects_reference_it_tag(sentence_effects)
            || crate::tag_support::effects_reference_its_controller(sentence_effects)
            // "..., where X is that creature's power. If ..., draw X cards":
            // the carried X names the reflexive trigger's object.
            || crate::tag_support::effects_reference_tag(
                sentence_effects,
                crate::tag::CompilerReferenceTag::WhereXObjectAntecedent.as_str(),
            )
            // "When ..., exile target card ... . Copy the exiled card. You may
            // cast the copy ..." (Saruman of Many Colors): "the exiled card"
            // is the reflexive ability's exile result, so the follow-up
            // belongs to that ability, after its exile resolves.
            || (crate::tag_support::effects_reference_tag(
                sentence_effects,
                crate::tag::CompilerReferenceTag::SourceExiled.as_str(),
            ) && matches!(
                state.effects.last(),
                Some(EffectAst::Conditionals(ConditionalEffectAst::WhenResult { effects, .. }))
                    if effects.iter().any(|effect| matches!(
                        effect,
                        EffectAst::SubjectVerb(SubjectVerbEffectAst {
                            action: SubjectVerbActionAst::ZoneMoves(
                                crate::cards::builders::ZoneMoveActionAst::Exile { .. }
                            ),
                            ..
                        })
                    ))
            ));
    if sentence_effects.is_empty() || !references_reflexive_object {
        return Ok(None);
    }
    let Some(EffectAst::Conditionals(ConditionalEffectAst::WhenResult {
        effects: reflexive_effects,
        ..
    })) = state.effects.last_mut()
    else {
        return Ok(None);
    };

    reflexive_effects.append(sentence_effects);
    Ok(Some(PostParseFollowupResult::Handled {
        consumed_sentences: 1,
    }))
}

/// "At the beginning of the next end step, return that card to the
/// battlefield ... If it entered under your control, ...": a condition about
/// the returned object is checked when the delayed return happens.
pub(super) fn post_rule_delayed_return_condition_followup(
    state: &mut SentenceDispatchState<'_>,
    _sentences: &[SentenceInput],
    _sentence_idx: usize,
    _sentence_tokens: &[OwnedLexToken],
    sentence_effects: &mut Vec<EffectAst>,
) -> Result<Option<PostParseFollowupResult>, CardTextError> {
    if !crate::effect_sentences::dispatch_entry::is_single_condition_on_it(sentence_effects) {
        return Ok(None);
    }
    let Some(delayed_body) = state
        .effects
        .last_mut()
        .and_then(crate::effect_sentences::dispatch_entry::trailing_delayed_return_body_mut)
    else {
        return Ok(None);
    };
    delayed_body.append(sentence_effects);
    Ok(Some(PostParseFollowupResult::Handled {
        consumed_sentences: 1,
    }))
}

/// A later delayed trigger whose subject is "the targeted ..." watches the
/// exact object selected by the nearest earlier target declaration. Keeping
/// only the noun filter (for example, `creature`) makes every matching object
/// capable of firing the delayed trigger.
pub(super) fn post_rule_targeted_object_delayed_leave(
    state: &mut SentenceDispatchState<'_>,
    _sentences: &[SentenceInput],
    _sentence_idx: usize,
    sentence_tokens: &[OwnedLexToken],
    sentence_effects: &mut Vec<EffectAst>,
) -> Result<Option<PostParseFollowupResult>, CardTextError> {
    let words = crate::lexer::parser_token_word_refs(sentence_tokens);
    if !crate::word_primitives::parse_any_sequence_prefix(
        &words,
        &[
            &["when", "the", "targeted"],
            &["whenever", "the", "targeted"],
        ],
    ) {
        return Ok(None);
    }
    let Some(tag) = state.effects.iter().rev().find_map(|effect| match effect {
        EffectAst::ObjectChoices(ObjectChoiceEffectAst::ChooseObjects { tag, .. }) => {
            Some(tag.clone())
        }
        // A delayed watcher's explicit target declaration ("Whenever target
        // creature deals combat damage ... this turn").
        EffectAst::TagAffected { effect, tag } | EffectAst::TagReferenced { effect, tag, .. }
            if matches!(
                effect.as_ref(),
                EffectAst::SubjectVerb(SubjectVerbEffectAst {
                    action: SubjectVerbActionAst::TargetOnly { .. },
                    ..
                })
            ) =>
        {
            Some(tag.clone())
        }
        _ => None,
    }) else {
        return Ok(None);
    };
    for effect in sentence_effects {
        if let EffectAst::Delayed(DelayedEffectAst::DelayedTriggerThisTurn { trigger, .. })
        | EffectAst::Delayed(DelayedEffectAst::DelayedTriggerForDuration { trigger, .. }) =
            effect
        {
            bind_targeted_leaves_filter(trigger, &tag);
        }
    }
    Ok(Some(PostParseFollowupResult::Annotated))
}

/// A result-dependent continuation of a player loop is evaluated once per
/// player, in the same frame as the action whose result it references.
pub(super) fn post_rule_iterated_result_followup(
    state: &mut SentenceDispatchState<'_>,
    _sentences: &[SentenceInput],
    _sentence_idx: usize,
    _sentence_tokens: &[OwnedLexToken],
    sentence_effects: &mut Vec<EffectAst>,
) -> Result<Option<PostParseFollowupResult>, CardTextError> {
    fn is_result(effects: &[EffectAst]) -> bool {
        matches!(
            effects,
            [EffectAst::Conditionals(
                ConditionalEffectAst::IfResult { .. } | ConditionalEffectAst::WhenResult { .. }
            )]
        ) || matches!(effects, [EffectAst::ControlFlow(control)]
        if matches!(&control.node, crate::model::ControlFlowNodeAst::Condition {
            condition: crate::model::ControlConditionAst {
                predicate: crate::model::ControlPredicateAst::Result(_), ..
            }, ..
        }))
    }
    let Some(EffectAst::ForEach(loop_ast)) = state.effects.last_mut() else {
        return Ok(None);
    };
    let body = match loop_ast {
        ForEachEffectAst::ForEachOpponent { effects }
        | ForEachEffectAst::ForEachPlayer { effects }
        | ForEachEffectAst::ForEachPlayersFiltered { effects, .. } => effects,
        _ => return Ok(None),
    };
    if !is_result(sentence_effects) {
        return Ok(None);
    }
    // "Each player exiles a card from their graveyard. When one or more
    // nonland cards are exiled this way, ..." (Augusta, Order Returned): a
    // passive one-or-more result aggregates every player's action, so it is
    // one reflexive trigger after the loop, not one per player.
    if let [EffectAst::Conditionals(ConditionalEffectAst::WhenResult {
        predicate: crate::cards::builders::IfResultPredicate::PriorEffectResult(surface),
        effects: reflexive_body,
    })] = sentence_effects.as_mut_slice()
        && surface.actor == ironsmith_core::PriorEffectResultActor::Passive
        && surface.quantifier == ironsmith_core::PriorEffectResultQuantifier::OneOrMore
    {
        // Its "that many" counts the matching objects of every player's
        // action ("put that many +1/+1 counters"), not every object moved.
        if surface.filter != crate::filter::ObjectFilter::default() {
            let matching = Value::PendingPriorEffectMetric(
                ironsmith_core::PriorEffectMetricQuery::new(
                    ironsmith_core::EffectMetricSource::AffectedObjects,
                    ironsmith_core::EffectMetric::Count,
                )
                .with_filter(surface.filter.clone())
                .with_action(surface.action),
            );
            let mut rebound = false;
            for effect in reflexive_body.iter_mut() {
                if let EffectAst::SubjectVerb(SubjectVerbEffectAst {
                    action:
                        SubjectVerbActionAst::Counters(
                            crate::cards::builders::CounterActionAst::PutCounters { count, .. },
                        )
                        | SubjectVerbActionAst::LifeResources(
                            crate::cards::builders::LifeResourceActionAst::Draw { count }
                            | crate::cards::builders::LifeResourceActionAst::GainLife {
                                amount: count,
                            }
                            | crate::cards::builders::LifeResourceActionAst::LoseLife {
                                amount: count,
                            },
                        ),
                    ..
                }) = effect
                {
                    let before = count.clone();
                    replace_event_amount_with_value(count, &matching);
                    rebound |= *count != before;
                }
            }
            if rebound {
                return Ok(Some(PostParseFollowupResult::Annotated));
            }
        }
        return Ok(None);
    }
    // "Each opponent mills two cards. When one or more cards are milled this
    // way, ..." (Saruman of Many Colors): the passive one-or-more result
    // names the loop's aggregate outcome even after its unqualified reading
    // was normalized to "when you do", so it is one reflexive trigger after
    // the loop rather than one per player (CR 603.12).
    // The dispatcher has already normalized an unqualified result prefix to
    // "when you do"; read the authored sentence.
    let authored = _sentences
        .get(_sentence_idx)
        .map(|sentence| sentence.lexed())
        .unwrap_or(_sentence_tokens);
    let sentence_words = crate::lexer::parser_token_word_refs(authored);
    if matches!(
        sentence_effects.as_slice(),
        [EffectAst::Conditionals(ConditionalEffectAst::WhenResult { .. })]
    ) && sentence_words.starts_with(&["when", "one", "or", "more"])
        && sentence_words.word_windows(2).any(|pair| pair == ["this", "way"])
    {
        return Ok(None);
    }
    body.append(sentence_effects);
    Ok(Some(PostParseFollowupResult::Handled {
        consumed_sentences: 1,
    }))
}

pub(super) fn post_rule_delayed_trigger_result_followup(
    state: &mut SentenceDispatchState<'_>,
    _sentences: &[SentenceInput],
    _sentence_idx: usize,
    sentence_tokens: &[OwnedLexToken],
    sentence_effects: &mut Vec<EffectAst>,
) -> Result<Option<PostParseFollowupResult>, CardTextError> {
    // A delayed change of control can continue across sentence boundaries.
    // Keep its untap and ability riders in the same resolution as the change.
    if crate::tag_support::effects_reference_it_tag(sentence_effects)
        && matches!(
            sentence_effects.as_slice(),
            [EffectAst::SubjectVerb(SubjectVerbEffectAst {
                action: SubjectVerbActionAst::PermanentState(PermanentStateActionAst::Untap { .. })
                    | SubjectVerbActionAst::Grants(GrantActionAst::GrantAbilitiesToTarget { .. }),
                ..
            })]
        )
        && let Some(body) = state.effects.last_mut().and_then(trailing_delayed_trigger_effects_mut)
        && matches!(
            body.first(),
            Some(EffectAst::SubjectVerb(SubjectVerbEffectAst {
                action: SubjectVerbActionAst::Control(ControlActionAst::GainControl { .. }),
                ..
            }))
        )
    {
        body.append(sentence_effects);
        return Ok(Some(PostParseFollowupResult::Handled { consumed_sentences: 1 }));
    }
    if crate::lexer::parser_token_word_refs(sentence_tokens).word_windows(2).any(|words| words == ["that", "combat"])
        && (crate::tag_support::effects_reference_it_tag(sentence_effects)
            || crate::tag_support::effects_reference_tag(sentence_effects, crate::tag::CompilerReferenceTag::SourceExiled.as_str()))
        && let Some(body) = state.effects.last_mut().and_then(super::super::trailing_delayed_return_body_mut)
    {
        for effect in sentence_effects.iter_mut() {
            ironsmith_core::tag::TagKeyWalk::map_tag_keys(effect, &mut |key| {
                if key.as_str() == crate::tag::CompilerReferenceTag::SourceExiled.as_str() {
                    *key = crate::tag::CompilerReferenceTag::It.bind().into();
                }
            });
        }
        body.append(sentence_effects);
        return Ok(Some(PostParseFollowupResult::Handled { consumed_sentences: 1 }));
    }
    let [
        EffectAst::Conditionals(ConditionalEffectAst::IfResult { .. })
        | EffectAst::Conditionals(ConditionalEffectAst::WhenResult { .. }),
    ] = sentence_effects.as_slice()
    else {
        return Ok(None);
    };
    let Some(
        EffectAst::Delayed(DelayedEffectAst::DelayedTriggerThisTurn { effects, .. })
        | EffectAst::Delayed(DelayedEffectAst::DelayedTriggerForDuration { effects, .. })
        | EffectAst::Delayed(DelayedEffectAst::DelayedUntilNextEndStep { effects, .. })
        | EffectAst::Delayed(DelayedEffectAst::DelayedUntilNextCleanupStep { effects, .. })
        | EffectAst::Delayed(DelayedEffectAst::DelayedUntilNextUntapStep { effects, .. })
        | EffectAst::Delayed(DelayedEffectAst::DelayedUntilNextUpkeep { effects, .. })
        | EffectAst::Delayed(DelayedEffectAst::DelayedUntilNextDrawStep { effects, .. })
        | EffectAst::Delayed(DelayedEffectAst::DelayedUntilNextMainPhase { effects, .. })
        | EffectAst::Delayed(DelayedEffectAst::DelayedUntilNextFirstMainPhase { effects, .. })
        | EffectAst::Delayed(DelayedEffectAst::DelayedUntilNextDeclareAttackersStep {
            effects, ..
        })
        | EffectAst::Delayed(DelayedEffectAst::DelayedUntilEndOfCombat { effects }),
    ) = state.effects.last_mut()
    else {
        return Ok(None);
    };
    effects.append(sentence_effects);
    Ok(Some(PostParseFollowupResult::Handled {
        consumed_sentences: 1,
    }))
}

pub(super) fn trailing_delayed_trigger_effects_mut(
    effect: &mut EffectAst,
) -> Option<&mut Vec<EffectAst>> {
    match effect {
        EffectAst::Delayed(DelayedEffectAst::DelayedTriggerThisTurn { effects, .. })
        | EffectAst::Delayed(DelayedEffectAst::DelayedTriggerForDuration { effects, .. }) => {
            Some(effects)
        }
        EffectAst::SourceSentence { effects, .. }
        | EffectAst::Sequence { effects }
        | EffectAst::Coordinated { effects, .. } => effects
            .last_mut()
            .and_then(trailing_delayed_trigger_effects_mut),
        EffectAst::Conditionals(ConditionalEffectAst::Conditional { if_true, .. }) => if_true
            .last_mut()
            .and_then(trailing_delayed_trigger_effects_mut),
        _ => None,
    }
}

pub(super) fn append_copy_retarget_to_trailing_delayed_trigger(
    previous: &mut EffectAst,
    followups: &mut Vec<EffectAst>,
) -> bool {
    if !effects_are_copy_retarget_followup(followups) {
        return false;
    }
    let Some(delayed_effects) = trailing_delayed_trigger_effects_mut(previous) else {
        return false;
    };
    if !effects_copy_a_stack_object(delayed_effects) {
        return false;
    }
    delayed_effects.append(followups);
    true
}

/// Sequence dispatch can claim a complete optional retarget sentence before
/// the post-parse follow-up registry runs. Repair that exact adjacency at the
/// public family root as well: a retarget of the copied-stack result belongs
/// inside the immediately preceding delayed trigger that creates that result,
/// never on the outer resolution program where the copy does not exist yet.
pub(in super::super) fn transport_copy_retarget_into_trailing_delayed_trigger(
    effects: &mut Vec<EffectAst>,
) {
    let mut index = 1usize;
    while index < effects.len() {
        let mut followups = vec![effects[index].clone()];
        if append_copy_retarget_to_trailing_delayed_trigger(&mut effects[index - 1], &mut followups)
        {
            effects.remove(index);
        } else {
            index += 1;
        }
    }
}

pub(super) fn post_rule_delayed_trigger_copy_retarget_followup(
    state: &mut SentenceDispatchState<'_>,
    _sentences: &[SentenceInput],
    _sentence_idx: usize,
    _sentence_tokens: &[OwnedLexToken],
    sentence_effects: &mut Vec<EffectAst>,
) -> Result<Option<PostParseFollowupResult>, CardTextError> {
    let Some(previous) = state.effects.last_mut() else {
        return Ok(None);
    };
    if !append_copy_retarget_to_trailing_delayed_trigger(previous, sentence_effects) {
        return Ok(None);
    }
    Ok(Some(PostParseFollowupResult::Handled {
        consumed_sentences: 1,
    }))
}
