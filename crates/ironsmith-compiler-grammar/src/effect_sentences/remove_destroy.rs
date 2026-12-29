use super::*;
use crate::cards::builders::ConditionalEffectAst;
use crate::cards::builders::DelayedEffectAst;
use crate::cards::builders::ForEachEffectAst;
use crate::cards::builders::ObjectChoiceEffectAst;
use crate::cards::builders::SourcePredicateAst;
use crate::cards::builders::{SubjectVerbActionAst, SubjectVerbEffectAst, ZoneMoveActionAst};
use crate::effect::ChoiceCount;
use crate::grammar::effects::remove_destroy_shapes as shapes;
use crate::util::{
    helper_tag_for_tokens, parse_filter_counter_constraint_words, strip_leading_token_words_any,
};

pub fn parse_remove(tokens: &[OwnedLexToken]) -> Result<EffectAst, CardTextError> {
    let shape = shapes::parse_remove_clause_shape(tokens).map_err(|error| match error {
        shapes::RemoveShapeError::MissingAmount => CardTextError::ParseError(format!(
            "missing counter removal amount (clause: '{}')",
            crate::lexer::token_word_refs(tokens).join(" ")
        )),
        shapes::RemoveShapeError::MissingCounterKeyword => {
            CardTextError::ParseError("missing counter keyword".to_string())
        }
    })?;

    match shape {
        shapes::RemoveClauseShape::AllOfThem => {
            Ok(EffectAst::subject_verb_remove_all_of_them_counters_from_source())
        }
        shapes::RemoveClauseShape::FromCombat { target_tokens } => {
            if target_tokens.is_empty() {
                return Err(CardTextError::ParseError(format!(
                    "missing remove-from-combat target (clause: '{}')",
                    crate::lexer::token_word_refs(tokens).join(" ")
                )));
            }
            Ok(EffectAst::subject_verb_remove_from_combat(
                parse_target_phrase(target_tokens)?,
            ))
        }
        shapes::RemoveClauseShape::AllCounters {
            counter_descriptor,
            target_tokens,
            source_like_target,
            leave_one,
        } => {
            let counter_type = parse_counter_type_from_descriptor_tokens(counter_descriptor);
            let target_words = crate::lexer::token_word_refs(target_tokens);
            // Player counters belong to each participant, so both the holder
            // and the quantity are relative to that player (CR 122.1).
            if !leave_one
                && let ["each", holder @ ("player" | "opponent")] = target_words.as_slice()
                && (counter_descriptor.is_empty() || counter_type.is_some())
            {
                crate::word_claims::claim_tokens(target_tokens);
                let player = PlayerFilter::IteratedPlayer;
                let amount = match counter_type {
                    Some(kind) => Value::PlayerCounters(player.clone(), kind),
                    None => Value::CountersOn(Box::new(ChooseSpec::EachPlayer(player.clone())), None),
                };
                let effects = vec![EffectAst::subject_verb_remove_up_to_any_counters(
                    amount, TargetAst::Player(player, None), counter_type, false,
                )];
                return Ok(EffectAst::ForEach(if *holder == "opponent" {
                    ForEachEffectAst::ForEachOpponent { effects }
                } else {
                    ForEachEffectAst::ForEachPlayer { effects }
                }));
            }
            if !leave_one && target_words.first().copied() == Some("all") {
                let filter_tokens = strip_leading_token_words_any(target_tokens, &["all"]);
                let filter = parse_object_filter(filter_tokens, false)?;
                // "from all <objects>": the universal quantifier of the holders.
                crate::object_filters::claim_outside(target_tokens, filter_tokens);
                return Ok(EffectAst::subject_verb_remove_counters_all(
                    Value::CountersOn(Box::new(ChooseSpec::Iterated), counter_type),
                    filter,
                    counter_type,
                    false,
                ));
            }
            // "remove all -1/-1 counters from the creature" (Giant Oyster): a
            // bare definite noun names the same antecedent as the pronoun; an
            // all-counters removal never selects a fresh object.
            let pronoun_target = matches!(
                crate::lexer::token_word_refs(target_tokens).as_slice(),
                ["it"]
                    | [
                        "the",
                        "creature" | "permanent" | "artifact" | "land" | "enchantment"
                            | "planeswalker" | "battle"
                    ]
            );
            let target = if pronoun_target {
                crate::word_claims::claim_tokens(target_tokens);
                // "remove all -1/-1 counters from it": the pronoun names the
                // latest object antecedent (falling back to the source only
                // when there is none), not unconditionally the source.
                TargetAst::Tagged(
                    crate::tag::CompilerReferenceTag::It.bind(),
                    span_from_tokens(target_tokens),
                )
            } else if source_like_target {
                TargetAst::Source(span_from_tokens(target_tokens))
            } else {
                parse_target_phrase(target_tokens)?
            };
            // A non-source holder's count is rebound to the resolved holder
            // when the removal is lowered.
            let amount = match (&target, counter_type) {
                (TargetAst::Source(_), Some(counter_type)) => Value::CountersOnSource(counter_type),
                (TargetAst::Source(_), None) => {
                    Value::CountersOn(Box::new(ChooseSpec::Source), None)
                }
                _ => Value::CountersOn(Box::new(ChooseSpec::Source), counter_type),
            };
            let amount = if leave_one {
                Value::Add(Box::new(amount), Box::new(Value::Fixed(-1)))
            } else {
                amount
            };
            Ok(EffectAst::subject_verb_remove_up_to_any_counters(
                amount,
                target,
                counter_type,
                false,
            ))
        }
        shapes::RemoveClauseShape::Counters {
            amount,
            up_to,
            any_number,
            counter_descriptor,
            destination,
        } => {
            let counter_type = parse_counter_type_from_descriptor_tokens(counter_descriptor);
            // "any number of [kind] counters": up to every counter of that kind
            // the holder has. Lowering rebinds the source placeholder to the
            // resolved holder (or the "from among" set).
            let amount = if any_number {
                Value::CountersOn(Box::new(ChooseSpec::Source), counter_type)
            } else {
                amount
            };
            match destination {
                shapes::RemoveCounterDestination::EachOfAnyNumber { filter_tokens } => {
                    let filter = parse_object_filter(filter_tokens, false)?;
                    let selected_tag = helper_tag_for_tokens(tokens, "counter_removal_subset");
                    Ok(EffectAst::Sequence {
                        effects: vec![
                            EffectAst::ObjectChoices(ObjectChoiceEffectAst::ChooseObjects {
                                filter,
                                count: ChoiceCount::any_number(),
                                count_value: None,
                                player: PlayerAst::You,
                                tag: crate::tag::TagRef::of(selected_tag.clone()),
                            }),
                            EffectAst::ForEach(ForEachEffectAst::ForEachTagged {
                                tag: crate::tag::TagRef::of(selected_tag),
                                effects: vec![EffectAst::subject_verb_remove_up_to_any_counters(
                                    amount,
                                    TargetAst::Tagged(
                                        crate::tag::CompilerReferenceTag::It.bind(),
                                        span_from_tokens(tokens),
                                    ),
                                    counter_type,
                                    up_to,
                                )],
                            }),
                        ],
                    })
                }
                shapes::RemoveCounterDestination::EachOfExactly {
                    count,
                    filter_tokens,
                } => {
                    let filter = parse_object_filter(filter_tokens, false)?;
                    let selected_tag = helper_tag_for_tokens(tokens, "counter_removal_subset");
                    Ok(EffectAst::Sequence {
                        effects: vec![
                            EffectAst::ObjectChoices(ObjectChoiceEffectAst::ChooseObjects {
                                filter,
                                count: ChoiceCount::exactly(count),
                                count_value: None,
                                player: PlayerAst::You,
                                tag: crate::tag::TagRef::of(selected_tag.clone()),
                            }),
                            EffectAst::ForEach(ForEachEffectAst::ForEachTagged {
                                tag: crate::tag::TagRef::of(selected_tag),
                                effects: vec![EffectAst::subject_verb_remove_up_to_any_counters(
                                    amount,
                                    TargetAst::Tagged(
                                        crate::tag::CompilerReferenceTag::It.bind(),
                                        span_from_tokens(tokens),
                                    ),
                                    counter_type,
                                    up_to,
                                )],
                            }),
                        ],
                    })
                }
                shapes::RemoveCounterDestination::All { filter_tokens } => {
                    let filter = parse_object_filter(filter_tokens, false)?;
                    Ok(EffectAst::subject_verb_remove_counters_all(
                        amount,
                        filter,
                        counter_type,
                        up_to,
                    ))
                }
                shapes::RemoveCounterDestination::Among { filter_tokens } => {
                    let filter = parse_object_filter(filter_tokens, false)?;
                    Ok(EffectAst::subject_verb_remove_up_to_counters_among(
                        amount,
                        filter,
                        counter_type,
                        up_to,
                    ))
                }
                shapes::RemoveCounterDestination::ForEach {
                    target_tokens,
                    count_filter_tokens,
                    fallback_target_tokens,
                } => {
                    if let (Ok(target), Ok(count_filter)) = (
                        parse_target_phrase(target_tokens),
                        parse_object_filter(count_filter_tokens, false),
                    ) {
                        return Ok(EffectAst::ForEach(ForEachEffectAst::ForEachObject {
                            filter: count_filter,
                            effects: vec![EffectAst::subject_verb_remove_up_to_any_counters(
                                amount,
                                target,
                                counter_type,
                                up_to,
                            )],
                        }));
                    }
                    let target = parse_target_phrase(fallback_target_tokens)?;
                    Ok(EffectAst::subject_verb_remove_up_to_any_counters(
                        amount,
                        target,
                        counter_type,
                        up_to,
                    ))
                }
                shapes::RemoveCounterDestination::Single { target_tokens } => {
                    let target = parse_target_phrase(target_tokens)?;
                    Ok(EffectAst::subject_verb_remove_up_to_any_counters(
                        amount,
                        target,
                        counter_type,
                        up_to,
                    ))
                }
            }
        }
    }
}

fn wrap_destroy_with_delayed_timing(
    effect: EffectAst,
    timing: Option<shapes::DelayedDestroyTimingShape>,
) -> EffectAst {
    match timing {
        None => effect,
        Some(shapes::DelayedDestroyTimingShape::EndOfCombat) => {
            EffectAst::Delayed(DelayedEffectAst::DelayedUntilEndOfCombat {
                effects: vec![effect],
            })
        }
        Some(shapes::DelayedDestroyTimingShape::NextEndStep) => {
            EffectAst::Delayed(DelayedEffectAst::DelayedUntilNextEndStep {
                player: PlayerFilter::Any,
                effects: vec![effect],
            })
        }
    }
}

fn parse_destroy_all_filter(tokens: &[OwnedLexToken]) -> Result<ObjectFilter, CardTextError> {
    // "destroy all other permanents with that name" (Eye of Singularity):
    // "that name" is the antecedent object's name, and "other" excludes that
    // same antecedent rather than the ability's source.
    {
        let trimmed = crate::util::trim_edge_punctuation_tokens(tokens);
        let words = crate::lexer::token_word_refs(trimmed);
        if words.len() > 3 && words.ends_with(&["with", "that", "name"]) {
            let view = crate::lexer::TokenWordView::new(trimmed);
            if let Some(base_end) = view.map_word_to_token_start(words.len() - 3) {
                let mut filter = parse_object_filter(&trimmed[..base_end], false)?;
                let it = crate::tag::CompilerReferenceTag::It.bind();
                if filter.other {
                    filter.other = false;
                    filter.tagged_constraints.push(crate::target::TaggedObjectConstraint {
                        tag: it.clone().into(),
                        relation: crate::target::TaggedOpbjectRelation::IsNotTaggedObject,
                    });
                }
                filter.tagged_constraints.push(crate::target::TaggedObjectConstraint {
                    tag: it.into(),
                    relation: crate::target::TaggedOpbjectRelation::SameNameAsTagged,
                });
                // "with that name", read word for word above.
                crate::word_claims::claim_tokens(&trimmed[base_end..]);
                return Ok(filter);
            }
        }
    }
    if let Some(shape) = shapes::parse_destroy_counter_constraint_shape(tokens) {
        let tail_words = crate::lexer::token_word_refs(shape.constraint_tokens);
        if let Some((counter_constraint, consumed)) =
            parse_filter_counter_constraint_words(&tail_words)
            && consumed == tail_words.len()
        {
            let mut filter = parse_object_filter(shape.base_tokens, false)?;
            match shape.kind {
                shapes::DestroyCounterConstraintKind::With => {
                    filter.with_counter = Some(counter_constraint);
                }
                shapes::DestroyCounterConstraintKind::Without => {
                    filter.without_counter = Some(counter_constraint);
                }
            }
            return Ok(filter);
        }
    }
    parse_object_filter(tokens, false)
}

/// Apply a combat-history predicate to the object filter of a target phrase,
/// looking through an authored count wrapper ("up to one target creature
/// that was dealt damage this turn").
fn with_target_object_filter(
    target: TargetAst,
    apply: impl FnOnce(&mut ObjectFilter),
) -> Option<TargetAst> {
    match target {
        TargetAst::Object(mut filter, target_span, it_span) => {
            apply(&mut filter);
            Some(TargetAst::Object(filter, target_span, it_span))
        }
        TargetAst::WithCount(inner, count) => {
            with_target_object_filter(*inner, apply)
                .map(|inner| TargetAst::WithCount(Box::new(inner), count))
        }
        TargetAst::WithCountValue(inner, count, value) => {
            with_target_object_filter(*inner, apply)
                .map(|inner| TargetAst::WithCountValue(Box::new(inner), count, value))
        }
        _ => None,
    }
}

fn lower_combat_history_target(
    shape: shapes::DestroyCombatHistoryShape<'_>,
) -> Result<Option<TargetAst>, CardTextError> {
    match shape {
        shapes::DestroyCombatHistoryShape::BlockHistoryFilter { target_tokens } => {
            let target = parse_target_phrase(target_tokens)?;
            Ok(matches!(&target, TargetAst::Object(..)).then_some(target))
        }
        shapes::DestroyCombatHistoryShape::DealerThisTurn { target_tokens } => {
            Ok(with_target_object_filter(parse_target_phrase(target_tokens)?, |filter| {
                filter.dealt_damage_this_turn = true;
            }))
        }
        shapes::DestroyCombatHistoryShape::DealtDamageThisTurn { target_tokens } => {
            Ok(with_target_object_filter(parse_target_phrase(target_tokens)?, |filter| {
                filter.was_dealt_damage_this_turn = true;
            }))
        }
        shapes::DestroyCombatHistoryShape::DealtDamageToPlayerThisTurn {
            target_tokens,
            player_tokens,
        } => {
            let TargetAst::Player(player, _) = parse_target_phrase(player_tokens)? else {
                return Ok(None);
            };
            Ok(with_target_object_filter(parse_target_phrase(target_tokens)?, |filter| {
                filter.dealt_damage_to_player_this_turn = Some(player);
            }))
        }
    }
}

fn lower_destroy_all_shape(shape: shapes::DestroyAllShape<'_>) -> Result<EffectAst, CardTextError> {
    match shape {
        shapes::DestroyAllShape::DealtDamageThisTurn { filter_tokens } => {
            let mut filter = parse_destroy_all_filter(filter_tokens)?;
            filter.was_dealt_damage_this_turn = true;
            Ok(EffectAst::subject_verb_destroy_all(filter))
        }
        shapes::DestroyAllShape::DealtDamageToPlayerThisTurn {
            filter_tokens,
            player_tokens,
        } => {
            let TargetAst::Player(player, _) = parse_target_phrase(player_tokens)? else {
                return Err(CardTextError::ParseError(
                    "combat-history destroy-all recipient must be a player".to_string(),
                ));
            };
            let mut filter = parse_destroy_all_filter(filter_tokens)?;
            filter.dealt_damage_to_player_this_turn = Some(player);
            Ok(EffectAst::subject_verb_destroy_all(filter))
        }
        shapes::DestroyAllShape::ControllerDealtCombatDamageBySourceThisTurn {
            filter_tokens,
            source_tokens,
        } => {
            let source_words = crate::lexer::token_word_refs(source_tokens);
            if !crate::util::is_source_reference_words(&source_words) {
                return Err(CardTextError::ParseError(format!(
                    "unsupported combat damage source in destroy-all clause: '{}'",
                    source_words.join(" ")
                )));
            }
            let sources = crate::util::source_reference_surface_for_words(&source_words)
                .map(ObjectFilter::source_with_surface)
                .unwrap_or_else(ObjectFilter::source);
            let mut filter = parse_destroy_all_filter(filter_tokens)?;
            filter.controller = Some(PlayerFilter::WasDealtCombatDamageByDistinctSourcesThisTurn {
                base: Box::new(PlayerFilter::Any),
                sources: Box::new(sources),
                minimum: 1,
            });
            Ok(EffectAst::subject_verb_destroy_all(filter))
        }
        shapes::DestroyAllShape::AttachedTo {
            filter_tokens,
            target_tokens,
        } => Ok(EffectAst::subject_verb_destroy_all_attached_to(
            parse_object_filter(filter_tokens, false)?,
            parse_target_phrase(target_tokens)?,
        )),
        shapes::DestroyAllShape::ExceptFor {
            filter_tokens,
            exception_tokens,
        } => {
            let mut filter = parse_object_filter(filter_tokens, false)?;
            let exception_filter = match parse_object_filter(exception_tokens, false) {
                Ok(filter) => filter,
                Err(_) if crate::lexer::is_bare_card_name_phrase(exception_tokens) => {
                    let mut filter = ObjectFilter::source();
                    filter.source_surface = Some(crate::target::SourceReferenceSurface::FullName(
                        crate::lexer::render_bare_card_name_surface(exception_tokens),
                    ));
                    filter
                }
                Err(error) => return Err(error),
            };
            apply_except_filter_exclusions(&mut filter, &exception_filter)?;
            filter.set_except_for_exclusions_surface(true);
            Ok(EffectAst::subject_verb_destroy_all(filter))
        }
        shapes::DestroyAllShape::ChosenColor { filter_tokens } => {
            let filter = parse_object_filter(filter_tokens, false)?;
            Ok(EffectAst::subject_verb_destroy_all_of_chosen_color(
                filter, false,
            ))
        }
        shapes::DestroyAllShape::ChosenThisWay {
            filter_tokens,
            relation,
        } => {
            let relation = match relation {
                shapes::TaggedDestroyRelation::Matching => TaggedOpbjectRelation::IsTaggedObject,
                shapes::TaggedDestroyRelation::ExceptMatching => {
                    TaggedOpbjectRelation::IsNotTaggedObject
                }
            };
            let filter = parse_object_filter(filter_tokens, false)?
                .match_tagged(crate::tag::CompilerReferenceTag::It.bind(), relation);
            Ok(EffectAst::subject_verb_destroy_all(filter))
        }
        shapes::DestroyAllShape::Plain { filter_tokens } => Ok(
            EffectAst::subject_verb_destroy_all(parse_destroy_all_filter(filter_tokens)?),
        ),
    }
}

pub fn parse_destroy(tokens: &[OwnedLexToken]) -> Result<EffectAst, CardTextError> {
    // Repeated universal quantifiers introduce independent collections. Keep
    // them in one union so attachments are selected before any host leaves.
    if tokens.first().is_some_and(|token| token.is_word("all")) {
        for index in 1..tokens.len().saturating_sub(1) {
            if !tokens[index].is_word("and") || !tokens[index + 1].is_word("all") {
                continue;
            }
            let left = parse_destroy_all_filter(&tokens[1..index])?;
            let right = parse_destroy_all_filter(&tokens[index + 2..])?;
            let mut filter = ObjectFilter::default();
            filter.any_of = vec![left, right];
            filter.set_conjunctive_set_surface(true);
            return Ok(EffectAst::subject_verb_destroy_all(filter));
        }
    }
    // A shared destroy verb can govern independently quantified targets;
    // type alternatives inside either target remain inside that target.
    for (and_index, token) in tokens.iter().enumerate() {
        if !token.is_word("and") {
            continue;
        }
        let left = &tokens[..and_index];
        let right = &tokens[and_index + 1..];
        if left.iter().filter(|token| token.matches_word("target")).count() != 1
            || right.iter().filter(|token| token.matches_word("target")).count() != 1
            || right.iter().any(|token| {
                token.matches_any_word(&[
                    "destroy", "exile", "return", "draw", "gain", "gains", "lose", "loses",
                ])
            })
        {
            continue;
        }
        let operand = |tokens: &[OwnedLexToken]| -> Result<EffectAst, CardTextError> {
            if let Some(choice) =
                crate::grammar::choices::parse_possessive_object_choice_tokens(tokens)
                && choice.actor == crate::grammar::choices::PossessiveObjectChoiceActor::Opponent
            {
                return Ok(EffectAst::Sequence {
                    effects: vec![
                        EffectAst::subject_verb_explicit_target_only_for_chooser(
                            parse_target_phrase(&choice.object_tokens)?,
                            PlayerAst::Opponent,
                        ),
                        EffectAst::subject_verb_destroy(TargetAst::Tagged(
                            crate::tag::CompilerReferenceTag::It.bind(),
                            None,
                        )),
                    ],
                });
            }
            Ok(EffectAst::subject_verb_destroy(parse_target_phrase(
                tokens,
            )?))
        };
        let first = operand(left)?;
        let second = operand(right)?;
        return Ok(EffectAst::Coordinated {
            effects: vec![first, second],
            leading_duration: false,
            result_conjunction: false,
        });
    }
    // "destroy it and all creatures it blocked this turn" (Defiant Vanguard):
    // a bare object reference joined with an independent universal set.
    if let Some(and_index) = tokens.iter().position(|token| token.matches_word("and"))
        && tokens
            .get(and_index + 1)
            .is_some_and(|token| token.is_any_word(&["all", "each"]))
    {
        let left_words = crate::lexer::token_word_refs(&tokens[..and_index]);
        if matches!(
            left_words.as_slice(),
            ["it"] | ["that", "creature"] | ["that", "permanent"]
        ) {
            let first = EffectAst::subject_verb_destroy(TargetAst::Tagged(
                crate::tag::CompilerReferenceTag::It.bind(),
                None,
            ));
            let second = parse_destroy(&tokens[and_index + 1..])?;
            return Ok(EffectAst::Coordinated {
                effects: vec![first, second],
                leading_duration: false,
                result_conjunction: false,
            });
        }
    }
    let original_clause = crate::lexer::token_word_refs(tokens).join(" ");
    if crate::word_primitives::parse_sequence_complete(
        &crate::lexer::token_word_refs(tokens),
        &["both", "creatures"],
    ) {
        return Ok(EffectAst::Coordinated {
            effects: vec![
                // The subject half is bound by lowering to whatever the block
                // trigger watches (the source, or the equipped/enchanted
                // creature — Dead-Iron Sledge).
                EffectAst::subject_verb_destroy(TargetAst::Tagged(
                    crate::tag::TagRef::of(ironsmith_core::BLOCK_PAIR_SUBJECT_TAG),
                    None,
                )),
                EffectAst::subject_verb_destroy(TargetAst::Tagged(
                    crate::tag::CompilerReferenceTag::It.bind(),
                    None,
                )),
            ],
            leading_duration: false,
            result_conjunction: false,
        });
    }
    let shape = shapes::parse_destroy_clause_shape(tokens);
    let timing = shape.timing;
    let effect = match shape.kind {
        shapes::DestroyClauseKind::Empty => {
            return Err(CardTextError::ParseError(format!(
                "missing destroy target before delayed timing clause (clause: '{original_clause}')"
            )));
        }
        shapes::DestroyClauseKind::UnsupportedDelayedTiming => {
            return Err(CardTextError::ParseError(format!(
                "unsupported delayed destroy timing clause (clause: '{original_clause}')"
            )));
        }
        shapes::DestroyClauseKind::CombatHistory(combat_shape) => {
            let Some(target) = lower_combat_history_target(combat_shape)? else {
                return Err(CardTextError::ParseError(format!(
                    "unsupported combat-history destroy clause (clause: '{original_clause}')"
                )));
            };
            EffectAst::subject_verb_destroy(target)
        }
        shapes::DestroyClauseKind::UnsupportedCombatHistory => {
            return Err(CardTextError::ParseError(format!(
                "unsupported combat-history destroy clause (clause: '{original_clause}')"
            )));
        }
        shapes::DestroyClauseKind::All(all_shape) => {
            let mut effect = lower_destroy_all_shape(all_shape)?;
            if tokens.first().is_some_and(|token| token.is_word("each"))
                && let EffectAst::SubjectVerb(SubjectVerbEffectAst {
                    action:
                        SubjectVerbActionAst::ZoneMoves(ZoneMoveActionAst::DestroyAll {
                            filter, ..
                        }),
                    ..
                }) = &mut effect
            {
                filter.set_set_quantifier_surface(Some(ironsmith_core::SetQuantifierSurface::Each));
            }
            effect
        }
        shapes::DestroyClauseKind::UnlessTargetSetPredicate {
            target_tokens,
            predicate,
        } => {
            let predicate = match predicate {
                crate::grammar::conditions::TargetSetPredicateAst::DifferentColorSets => {
                    PredicateAst::TargetObjectsHaveDifferentColorSets
                }
            };
            EffectAst::Conditionals(ConditionalEffectAst::Conditional {
                predicate: PredicateAst::Not(Box::new(predicate)),
                if_true: vec![EffectAst::subject_verb_destroy(parse_target_phrase(
                    target_tokens,
                )?)],
                if_false: Vec::new(),
            })
        }
        shapes::DestroyClauseKind::UnlessPays {
            target_tokens,
            payment,
        } => {
            let target = parse_target_phrase(target_tokens)?;
            let player = match crate::util::parse_subject(payment.player_tokens) {
                SubjectAst::Player(player) => player,
                _ => PlayerAst::Implicit,
            };
            let cost = match payment.kind {
                crate::grammar::effects::UnlessPaymentKind::LifeEqualToItsToughness => {
                    let value = Value::ToughnessOf(Box::new(
                        crate::model::ast::choose_spec_for_target(&target),
                    ));
                    ironsmith_core::TotalCost::from_cost(crate::model::CompilerCost::Life(value))
                }
                crate::grammar::effects::UnlessPaymentKind::Cost => {
                    crate::activation_and_restrictions::parse_payment_clause_as_total_cost(
                        payment.payment_tokens,
                    )?
                    .ok_or_else(|| {
                        CardTextError::ParseError(format!(
                            "unsupported destroy-unless payment (clause: '{original_clause}')"
                        ))
                    })?
                }
            };
            EffectAst::Conditionals(ConditionalEffectAst::UnlessPays {
                effects: vec![EffectAst::subject_verb_destroy(target)],
                player,
                cost,
                before_delayed_step: false,
            })
        }
        shapes::DestroyClauseKind::UnsupportedUnless => {
            return Err(CardTextError::ParseError(format!(
                "unsupported destroy-unless clause (clause: '{original_clause}')"
            )));
        }
        shapes::DestroyClauseKind::TrailingAttackOrBlockRestriction => {
            return Err(CardTextError::ParseError(format!(
                "compound destroy plus attack/block restriction should be parsed as an effect chain (clause: '{original_clause}')"
            )));
        }
        shapes::DestroyClauseKind::Conditional {
            target_tokens,
            predicate_tokens,
        } => {
            let target = parse_target_phrase(target_tokens)?;
            let predicate_tail = parse_conditional_predicate_tail_lexed(predicate_tokens)
                .ok_or_else(|| {
                    CardTextError::ParseError(format!(
                        "unsupported conditional destroy clause (clause: '{original_clause}')"
                    ))
                })?;
            match predicate_tail {
                ConditionalPredicateTailSpec::InsteadIf {
                    base_predicate,
                    outer_predicate,
                } => EffectAst::Conditionals(ConditionalEffectAst::Conditional {
                    predicate: outer_predicate,
                    if_true: vec![EffectAst::Conditionals(ConditionalEffectAst::Conditional {
                        predicate: base_predicate,
                        if_true: vec![EffectAst::subject_verb_destroy(target)],
                        if_false: Vec::new(),
                    })],
                    if_false: Vec::new(),
                }),
                ConditionalPredicateTailSpec::Plain(PredicateAst::Source(
                    SourcePredicateAst::SourceIsInZone(Zone::Battlefield),
                )) if target_is_anaphoric_battlefield_object(&target) => {
                    // The target filter already means "that referenced
                    // object, currently on the battlefield". Keeping a
                    // separate SourceIsInZone condition would instead test
                    // the resolving spell/ability source and can suppress
                    // the whole action after a sacrifice cost.
                    EffectAst::subject_verb_destroy(target)
                }
                ConditionalPredicateTailSpec::Plain(predicate) => {
                    EffectAst::Conditionals(ConditionalEffectAst::Conditional {
                        predicate,
                        if_true: vec![EffectAst::subject_verb_destroy(target)],
                        if_false: Vec::new(),
                    })
                }
            }
        }
        shapes::DestroyClauseKind::UnsupportedConditional => {
            return Err(CardTextError::ParseError(format!(
                "unsupported conditional destroy clause (clause: '{original_clause}')"
            )));
        }
        shapes::DestroyClauseKind::TargetAndAttached(shape) => {
            let target = parse_target_phrase(shape.target_tokens)?;
            let mut attachment_filter = parse_object_filter(shape.attachment_filter_tokens, false)?;
            attachment_filter.set_demonstrative_antecedent_surface(shape.demonstrative_antecedent);
            let target_tag = helper_tag_for_tokens(tokens, "destroy_attachment_target");
            let tagged_target = TargetAst::Tagged(
                crate::tag::TagRef::of(target_tag.clone()),
                span_from_tokens(shape.target_tokens),
            );

            EffectAst::Sequence {
                effects: vec![
                    EffectAst::TagAffected {
                        effect: Box::new(EffectAst::subject_verb_explicit_target_only(target)),
                        tag: crate::tag::TagRef::of(target_tag),
                    },
                    EffectAst::subject_verb_destroy_all_attached_to(
                        attachment_filter,
                        tagged_target.clone(),
                    ),
                    EffectAst::subject_verb_destroy(tagged_target),
                ],
            }
        }
        shapes::DestroyClauseKind::InlineNoRegeneration { target_tokens } => {
            let mut effect =
                EffectAst::subject_verb_destroy_no_regeneration(parse_target_phrase(target_tokens)?);
            if let EffectAst::SubjectVerb(SubjectVerbEffectAst {
                action:
                    SubjectVerbActionAst::ZoneMoves(ZoneMoveActionAst::Destroy {
                        coordinated_rider_surface,
                        ..
                    }),
                ..
            }) = &mut effect
            {
                *coordinated_rider_surface = true;
            }
            effect
        }
        shapes::DestroyClauseKind::MultiTarget => {
            // A list of independently declared targets is a coordinated
            // destroy program. The multi-target primitive owns that shape;
            // it reads the whole sentence, so restore the verb this clause
            // parser already consumed.
            let mut sentence_tokens = vec![OwnedLexToken::word(
                "destroy".to_string(),
                crate::diagnostics::TextSpan::synthetic(),
            )];
            sentence_tokens.extend_from_slice(tokens);
            let parsed = crate::effect_sentences::subject_verb_primitives::
                parse_sentence_destroy_multi_target(
                    crate::effect_sentences::subject_verb_primitives::
                        SubjectVerbPrimitiveClause::new(&sentence_tokens),
                )?;
            match parsed.as_deref() {
                Some([effect]) => effect.clone(),
                Some(effects) if !effects.is_empty() => EffectAst::Sequence {
                    effects: effects.to_vec(),
                },
                _ => {
                    return Err(CardTextError::ParseError(format!(
                        "unsupported multi-target destroy clause (clause: '{original_clause}')"
                    )));
                }
            }
        }
        shapes::DestroyClauseKind::Blocked { target_tokens } => {
            EffectAst::subject_verb_destroy(parse_target_phrase(&target_tokens)?)
        }
        shapes::DestroyClauseKind::Plain { target_tokens } => {
            // "Destroy target creature of an opponent's choice" delegates the
            // target choice to an opponent: declare the target with that
            // chooser, then destroy the declared object.
            // "destroy target nonland permanent of that player's choice ..."
            // (Bladegriff Prototype): the referenced player announces it.
            if let Some(choice_shape) =
                crate::grammar::choices::parse_possessive_object_choice_tokens(target_tokens)
                && let Some(chooser) = match choice_shape.actor {
                    crate::grammar::choices::PossessiveObjectChoiceActor::Opponent => {
                        Some(PlayerAst::Opponent)
                    }
                    crate::grammar::choices::PossessiveObjectChoiceActor::ThatPlayer => {
                        Some(PlayerAst::That)
                    }
                    crate::grammar::choices::PossessiveObjectChoiceActor::SubjectPlayer
                        if crate::lexer::token_word_refs(&choice_shape.object_tokens)
                            .ends_with(&["that", "player", "controls"]) =>
                    {
                        Some(PlayerAst::That)
                    }
                    _ => None,
                }
            {
                let target = parse_target_phrase(&choice_shape.object_tokens)?;
                EffectAst::Sequence {
                    effects: vec![
                        EffectAst::subject_verb_explicit_target_only_for_chooser(
                            target,
                            chooser,
                        ),
                        EffectAst::subject_verb_destroy(TargetAst::Tagged(
                            crate::tag::CompilerReferenceTag::It.bind(),
                            None,
                        )),
                    ],
                }
            } else if let Some(and_index) = target_tokens.iter().position(|token| {
                token.matches_word("and")
            }) && and_index > 0
                && target_tokens
                    .get(and_index + 1)
                    .is_some_and(|token| token.is_word("this"))
                && target_tokens.len() > and_index + 2
                && !target_tokens[..and_index]
                    .iter()
                    .any(|token| token.matches_any_word(&["target", "this", "all", "each"]))
            {
                // "Destroy it and this creature" (Goblin Sappers), "destroy
                // that creature and this creature" (Loyal Sentry): a
                // referenced object and the source, each destroyed.
                EffectAst::Sequence {
                    effects: vec![
                        EffectAst::subject_verb_destroy(parse_target_phrase(
                            &target_tokens[..and_index],
                        )?),
                        EffectAst::subject_verb_destroy(parse_target_phrase(
                            &target_tokens[and_index + 1..],
                        )?),
                    ],
                }
            } else {
                EffectAst::subject_verb_destroy(parse_target_phrase(target_tokens)?)
            }
        }
    };
    Ok(wrap_destroy_with_delayed_timing(effect, timing))
}

fn target_is_anaphoric_battlefield_object(target: &TargetAst) -> bool {
    match target {
        TargetAst::Tagged(_, _) => true,
        TargetAst::Object(filter, _, _) => {
            (filter.zone == Some(Zone::Battlefield)
                && (!filter.tagged_constraints.is_empty()
                    || matches!(
                        filter.source_surface,
                        Some(crate::target::SourceReferenceSurface::ThisPermanentType(_))
                    )))
                // "destroy that artifact if it's on the battlefield" (Ouphe
                // Vandals): a demonstrative reference with no zone of its own
                // is destroyed only while it is a permanent anyway.
                || (filter.zone.is_none()
                    && filter.tagged_constraints.iter().any(|constraint| {
                        constraint.tag.as_str() == crate::tag::CompilerReferenceTag::It.as_str()
                            && constraint.relation
                                == crate::filter::TaggedOpbjectRelation::IsTaggedObject
                    }))
        }
        TargetAst::WithCount(inner, _) | TargetAst::WithCountValue(inner, _, _) => {
            target_is_anaphoric_battlefield_object(inner)
        }
        _ => false,
    }
}

pub fn apply_except_filter_exclusions(
    base: &mut ObjectFilter,
    exception: &ObjectFilter,
) -> Result<(), CardTextError> {
    // "except for creatures the player hasn't controlled continuously since
    // the beginning of the turn": the exception restates the base noun and
    // narrows it with one relative qualifier. Since every candidate already
    // has the base's types, excluding (type AND qualifier) is excluding the
    // qualifier alone.
    if let Some(polarity) = exception.controlled_continuously_since_turn_began {
        let restates_base_noun = exception
            .card_types
            .iter()
            .all(|card_type| base.card_types.contains(card_type))
            && exception.subtypes.is_empty()
            && exception.all_card_types.is_empty();
        let mut residual = exception.clone();
        residual.controlled_continuously_since_turn_began = None;
        residual.card_types.clear();
        residual.zone = None;
        residual.union_surface = Default::default();
        if !restates_base_noun
            || residual != ObjectFilter::default()
            || base
                .controlled_continuously_since_turn_began
                .is_some_and(|existing| existing == polarity)
        {
            return Err(CardTextError::ParseError(format!(
                "unsupported qualified destroy-all exception (exception: '{}')",
                exception.description()
            )));
        }
        base.controlled_continuously_since_turn_began = Some(!polarity);
        if !polarity {
            base.set_continuous_control_exception_surface(true);
        }
        return Ok(());
    }
    for branch in &exception.any_of {
        apply_except_filter_exclusions(base, branch)?;
    }
    // A proper-name self-reference in an exception denotes the source object,
    // not every permanent that happens to share its name. Preserve that as the
    // ordinary source-identity exclusion (`other`) while retaining the authored
    // name solely as surface metadata.
    if exception.source {
        base.other = true;
        base.source_surface = exception.source_surface.clone();
    }
    // Literal named exceptions are name predicates rather than source
    // references. Carry those structurally instead of silently dropping them.
    if let Some(name) = &exception.name {
        base.excluded_name = Some(name.clone());
    }
    // "except for basic lands" (Eye of Singularity): only lands are basic
    // (CR 205.4c), so excluding the Basic supertype excludes exactly the
    // basic lands without excluding every land.
    let basic_land_exception = exception.supertypes == [crate::types::Supertype::Basic]
        && exception
            .card_types
            .iter()
            .chain(exception.all_card_types.iter())
            .all(|card_type| *card_type == crate::types::CardType::Land);
    if basic_land_exception {
        if !base.excluded_supertypes.contains(&crate::types::Supertype::Basic) {
            base.excluded_supertypes.push(crate::types::Supertype::Basic);
        }
    }
    for card_type in exception
        .card_types
        .iter()
        .copied()
        .chain(exception.all_card_types.iter().copied())
        .filter(|_| !basic_land_exception)
    {
        if !base.excluded_card_types.contains(&card_type) {
            base.excluded_card_types.push(card_type);
        }
    }
    for subtype in exception.subtypes.iter().copied() {
        if !base.excluded_subtypes.contains(&subtype) {
            base.excluded_subtypes.push(subtype);
        }
    }
    // "except for commanders" (Slash the Ranks) — previously dropped
    // silently, which destroyed commanders at runtime.
    if exception.is_commander {
        base.noncommander = true;
    }
    if exception.token {
        base.nontoken = true;
    }
    // Everything above transports a single exclusion per field. Any other
    // predicate on the exception would be silently dropped (or, worse, turn
    // "except for creatures <qualifier>" into "noncreature"), so refuse it.
    let mut residual = exception.clone();
    residual.any_of.clear();
    residual.source = false;
    residual.source_surface = None;
    residual.name = None;
    residual.card_types.clear();
    residual.all_card_types.clear();
    residual.subtypes.clear();
    if basic_land_exception {
        residual.supertypes.clear();
    }
    residual.is_commander = false;
    residual.token = false;
    residual.zone = None;
    residual.union_surface = Default::default();
    residual.name_surface = Default::default();
    if residual != ObjectFilter::default() {
        return Err(CardTextError::ParseError(format!(
            "unsupported destroy-all exception qualifier (exception: '{}')",
            exception.description()
        )));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cards::builders::ZoneMoveActionAst;
    use crate::clause_support::parse_effect_sentences_lexed;
    use crate::model::ast::{SubjectVerbActionAst, SubjectVerbEffectAst};
    use crate::{CardType, Subtype};

    #[test]
    fn destroy_all_except_lands_and_tokens_transports_both_union_exclusions() {
        let tokens = crate::lexer::lex_line(
            "Destroy all other permanents except for lands and tokens.",
            0,
        )
        .expect("destroy exception should lex");
        let effect = parse_destroy(&tokens[1..]).expect("destroy exception should parse");
        let EffectAst::SubjectVerb(SubjectVerbEffectAst {
            action: SubjectVerbActionAst::ZoneMoves(ZoneMoveActionAst::DestroyAll { filter, .. }),
            ..
        }) = effect
        else {
            panic!("expected typed destroy-all action: {effect:#?}");
        };
        assert!(filter.other, "{filter:#?}");
        assert!(filter.nontoken, "{filter:#?}");
        assert!(filter.excluded_card_types.contains(&CardType::Land));
    }

    #[test]
    fn destroy_all_single_exception_does_not_synthesize_the_other_exception() {
        fn parsed_filter(text: &str) -> ObjectFilter {
            let tokens = crate::lexer::lex_line(text, 0).expect("destroy exception should lex");
            let effect = parse_destroy(&tokens[1..]).expect("destroy exception should parse");
            let EffectAst::SubjectVerb(SubjectVerbEffectAst {
                action:
                    SubjectVerbActionAst::ZoneMoves(ZoneMoveActionAst::DestroyAll { filter, .. }),
                ..
            }) = effect
            else {
                panic!("expected typed destroy-all action: {effect:#?}");
            };
            filter
        }

        let lands = parsed_filter("Destroy all other permanents except for lands.");
        assert_eq!(lands.excluded_card_types, [CardType::Land]);
        assert!(
            !lands.nontoken,
            "lands-only exception must still destroy tokens"
        );

        let tokens = parsed_filter("Destroy all other permanents except for tokens.");
        assert!(tokens.excluded_card_types.is_empty());
        assert!(
            tokens.nontoken,
            "tokens-only exception must still destroy lands"
        );
    }

    #[test]
    fn destroy_all_plural_shared_color_keeps_tagged_relation() {
        let tokens =
            crate::lexer::lex_line("Destroy all other creatures that share a color with it.", 0)
                .expect("shared-color destroy clause should lex");
        let effect = parse_destroy(&tokens[1..]).expect("shared-color destroy clause should parse");
        let debug = format!("{effect:#?}");

        assert!(debug.contains("SharesColorWithTagged"), "{debug}");
        assert!(
            debug.contains(crate::tag::CompilerReferenceTag::It.as_str()),
            "{debug}"
        );
    }

    #[test]
    fn repeated_or_if_destroy_condition_is_one_disjunction() {
        let tokens = crate::lexer::lex_line(
            "target nonland permanent if it's a creature or if {G}{W} was spent to cast this spell",
            0,
        )
        .expect("conditional destroy should lex");
        let effect = parse_destroy(&tokens).expect("conditional destroy should parse");
        let EffectAst::Conditionals(ConditionalEffectAst::Conditional {
            predicate: PredicateAst::Or(left, right),
            if_true,
            if_false,
        }) = effect
        else {
            panic!("expected one disjunctive condition: {effect:#?}");
        };
        assert!(if_false.is_empty());
        assert_eq!(if_true.len(), 1);
        assert!(matches!(*left, PredicateAst::ItMatches(_)));
        assert!(matches!(
            *right,
            PredicateAst::And(_, _) | PredicateAst::ManaSpentToCastThisSpellAtLeast { .. }
        ));
    }

    #[test]
    fn destroy_all_except_named_source_keeps_identity_exclusion_and_regeneration_rider() {
        let effects = (|| {
            let tokens = crate::lexer::lex_line(
                "Destroy all creatures except for Mageta. Those creatures can't be regenerated.",
                0,
            )
            .expect("Mageta destroy clause should lex");
            parse_effect_sentences_lexed(&tokens)
                .expect("Mageta destroy and regeneration rider should parse together")
        })();

        let [EffectAst::SubjectVerb(subject_verb)] = effects.as_slice() else {
            panic!("expected one destroy-all effect, got {effects:#?}");
        };
        let SubjectVerbActionAst::ZoneMoves(ZoneMoveActionAst::DestroyAll {
            filter,
            no_regeneration,
            ..
        }) = &subject_verb.action
        else {
            panic!("expected destroy-all action, got {subject_verb:#?}");
        };
        assert!(
            *no_regeneration,
            "the destroyed set must ignore regeneration"
        );
        assert!(
            filter.other,
            "the source object must be excluded by identity"
        );
        assert_eq!(
            filter
                .source_surface
                .as_ref()
                .map(|surface| surface.display_text())
                .as_deref(),
            Some("Mageta")
        );
    }

    #[test]
    fn inline_same_object_regeneration_rider_sets_destroy_semantics() {
        let tokens = crate::lexer::lex_line("target Knight and it can't be regenerated", 0)
            .expect("destroy clause should lex");
        let effect = parse_destroy(&tokens).expect("inline rider should parse");
        let EffectAst::SubjectVerb(SubjectVerbEffectAst { action, .. }) = effect else {
            panic!("expected one destroy action, got {effect:#?}");
        };
        let SubjectVerbActionAst::ZoneMoves(ZoneMoveActionAst::Destroy {
            target,
            no_regeneration,
            ..
        }) = action
        else {
            panic!("expected a destroy action, got {action:#?}");
        };
        assert!(no_regeneration);
        assert!(
            matches!(target, TargetAst::Object(filter, _, _) if filter.subtypes == [Subtype::Knight])
        );
    }
}
