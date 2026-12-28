mod chosen_amount_damage;
mod multi_source_damage;
mod reciprocal_power_damage;
mod shared_amount_recipient_set;
use super::super::grammar::effects::fanout_shapes as fanout_grammar;
use super::super::grammar::effects::parse_serial_damage_fanout_tokens;
use super::super::keyword_static::{parse_pt_modifier, parse_pt_modifier_values};
use super::super::lexer::{OwnedLexToken, TokenKind, find_token_word_sequence_span};
use super::super::object_filters::parse_object_filter;
use super::super::util::{
    is_source_reference_words, non_article_token_word_refs, parse_target_phrase, span_from_tokens,
    trim_commas, trim_edge_punctuation,
};
use super::sentence_helpers::parse_predicate_lexed;
use super::zone_counter_helpers::{split_until_source_leaves_tail, target_object_filter_mut};
use super::zone_handlers::collapse_leading_signed_pt_modifier_tokens;
use super::{apply_where_x_to_damage_amounts, find_verb, parse_simple_gain_ability_clause};
use crate::cards::builders::ForEachEffectAst;
use crate::cards::builders::{
    CardTextError, ConditionalEffectAst, CounterActionAst, DamageActionAst, EffectAst,
    GrantActionAst, PlayerAst, PredicateAst, SubjectVerbActionAst, SubjectVerbEffectAst, TagKey,
    TargetAst, Verb,
};
use crate::effect::{EventValueSpec, Until, Value};
use crate::model::visit::for_each_nested_effects_mut;
use crate::target::{ObjectFilter, PlayerFilter, TaggedObjectConstraint, TaggedOpbjectRelation};
use crate::zone::Zone;

const TARGET_WORD: &str = "target";

fn is_authored_named_source(tokens: &[OwnedLexToken]) -> bool {
    let mut saw_word = false;
    tokens.iter().all(|token| match token.kind {
        TokenKind::Comma => true,
        TokenKind::Word => {
            saw_word = true;
            token.slice.chars().next().is_some_and(char::is_uppercase)
        }
        _ => false,
    }) && saw_word
}

fn trim_serial_modifier_tokens(mut tokens: &[OwnedLexToken]) -> &[OwnedLexToken] {
    while tokens.first().is_some_and(|token| {
        matches!(token.kind, TokenKind::Comma | TokenKind::Period) || token.as_word() == Some("and")
    }) {
        tokens = &tokens[1..];
    }
    while tokens
        .last()
        .is_some_and(|token| matches!(token.kind, TokenKind::Comma | TokenKind::Period))
    {
        tokens = &tokens[..tokens.len() - 1];
    }
    tokens
}

/// Parses three-or-more independently targeted P/T modifiers sharing one
/// leading duration. This is the typed shape used by Blue Dragon rather than
/// letting generic chain carry collapse multiple targets onto the final one.
pub fn parse_serial_target_pt_modifiers_sentence(
    tokens: &[OwnedLexToken],
) -> Result<Option<Vec<EffectAst>>, CardTextError> {
    let (duration_phrase, duration_body) = if let Some(prefix) =
        super::super::grammar::leaf::parse_leaf_turn_duration_prefix_tokens(tokens)
    {
        (prefix.duration, prefix.rest)
    } else if let Some(suffix) =
        super::super::grammar::leaf::parse_leaf_turn_duration_suffix_tokens(tokens)
    {
        // Trigger-body normalization can move a shared leading duration to
        // the end. Recover the coordinated shape before generic chain carry
        // merges equivalent target specifications.
        (suffix.duration, suffix.rest)
    } else {
        return Ok(None);
    };
    let duration = match duration_phrase {
        super::super::grammar::leaf::LeafTurnDurationPhrase::ThisTurn
        | super::super::grammar::leaf::LeafTurnDurationPhrase::UntilEndOfTurn => Until::EndOfTurn,
        super::super::grammar::leaf::LeafTurnDurationPhrase::UntilYourNextTurn => {
            Until::YourNextTurn
        }
        super::super::grammar::leaf::LeafTurnDurationPhrase::UntilYourNextTurnEnd => {
            Until::YourNextTurnEnd
        }
    };
    let body = trim_serial_modifier_tokens(duration_body);
    let mut segments = Vec::new();
    let mut start = 0usize;
    for (idx, token) in body.iter().enumerate() {
        if matches!(token.kind, TokenKind::Comma) {
            let segment = trim_serial_modifier_tokens(&body[start..idx]);
            if !segment.is_empty() {
                segments.push(segment);
            }
            start = idx + 1;
        }
    }
    let tail = trim_serial_modifier_tokens(&body[start..]);
    if !tail.is_empty() {
        segments.push(tail);
    }
    if segments.len() < 3 {
        return Ok(None);
    }

    let mut effects = Vec::with_capacity(segments.len());
    for segment in segments {
        let Some(gets_idx) = crate::slice_primitives::select_position(segment, |token| {
            token.is_any_word(&["get", "gets"])
        }) else {
            return Ok(None);
        };
        let target_tokens = trim_serial_modifier_tokens(&segment[..gets_idx]);
        let modifier_tokens = trim_serial_modifier_tokens(&segment[gets_idx + 1..]);
        let Some(modifier_word) = modifier_tokens.first().and_then(OwnedLexToken::as_word) else {
            return Ok(None);
        };
        if modifier_tokens.len() != 1 {
            return Ok(None);
        }
        let (power, toughness) = parse_pt_modifier_values(modifier_word)?;
        if !matches!(power.unhinted(), Value::Fixed(_))
            || !matches!(toughness.unhinted(), Value::Fixed(_))
        {
            return Ok(None);
        }
        effects.push(EffectAst::subject_verb_pump(
            power,
            toughness,
            parse_target_phrase(target_tokens)?,
            duration.clone(),
            None,
        ));
    }
    Ok(Some(vec![EffectAst::Coordinated {
        effects,
        leading_duration: true,
        result_conjunction: false,
    }]))
}

fn fanout_token_is_word(token: &OwnedLexToken, expected: &str) -> bool {
    token.as_word().is_some_and(|word| word == expected)
}

fn fanout_words_contain_word(tokens: &[OwnedLexToken], expected: &str) -> bool {
    tokens
        .iter()
        .any(|token| fanout_token_is_word(token, expected))
}

pub fn parse_same_name_fanout_filter(
    tokens: &[OwnedLexToken],
) -> Result<Option<ObjectFilter>, CardTextError> {
    let reference = fanout_grammar::parse_same_name_reference_span(tokens).map_err(|_| {
        CardTextError::ParseError(format!(
            "missing 'that <object>' in same-name clause (clause: '{}')",
            crate::lexer::token_word_refs(tokens).join(" ")
        ))
    })?;
    let Some(reference) = reference else {
        return Ok(None);
    };

    let mut filter_tokens = Vec::with_capacity(tokens.len());
    filter_tokens.extend_from_slice(&tokens[..reference.start]);
    filter_tokens.extend_from_slice(&tokens[reference.end..]);
    let filter_tokens = trim_commas(&filter_tokens);
    if filter_tokens.is_empty() {
        return Err(CardTextError::ParseError(format!(
            "missing object phrase in same-name fanout clause (clause: '{}')",
            crate::lexer::token_word_refs(tokens).join(" ")
        )));
    }

    let controller_shape = fanout_grammar::strip_same_controller_shape(&filter_tokens);
    let cleaned_tokens = trim_commas(&controller_shape.cleaned_tokens);
    if cleaned_tokens.is_empty() {
        return Err(CardTextError::ParseError(format!(
            "missing base object filter in same-name fanout clause (clause: '{}')",
            crate::lexer::token_word_refs(tokens).join(" ")
        )));
    }

    let mut filter = parse_object_filter(&cleaned_tokens, false).map_err(|_| {
        CardTextError::ParseError(format!(
            "unsupported same-name fanout filter (clause: '{}')",
            crate::lexer::token_word_refs(tokens).join(" ")
        ))
    })?;
    filter.tagged_constraints.push(TaggedObjectConstraint {
        tag: (crate::tag::CompilerReferenceTag::It.bind()).into(),
        relation: TaggedOpbjectRelation::SameNameAsTagged,
    });
    filter.tagged_constraints.push(TaggedObjectConstraint {
        tag: (crate::tag::CompilerReferenceTag::It.bind()).into(),
        relation: TaggedOpbjectRelation::IsNotTaggedObject,
    });
    if controller_shape.same_controller {
        filter.tagged_constraints.push(TaggedObjectConstraint {
            tag: (crate::tag::CompilerReferenceTag::It.bind()).into(),
            relation: TaggedOpbjectRelation::SameControllerAsTagged,
        });
    }
    Ok(Some(filter))
}

pub fn parse_same_name_target_fanout_sentence(
    tokens: &[OwnedLexToken],
) -> Result<Option<Vec<EffectAst>>, CardTextError> {
    let (tokens, until_source_leaves) = split_until_source_leaves_tail(tokens);
    let Some(shape) = fanout_grammar::parse_same_name_fanout_shape(tokens) else {
        return Ok(None);
    };
    match shape {
        fanout_grammar::SameNameFanoutShape::Damage {
            amount,
            first_target_tokens,
            filter_tokens,
        } => {
            let Some(filter) = parse_same_name_fanout_filter(filter_tokens)? else {
                return Ok(None);
            };
            let first_target = parse_target_phrase(first_target_tokens)?;
            Ok(Some(vec![
                EffectAst::subject_verb_damage(amount.clone(), first_target),
                EffectAst::subject_verb_damage_each(amount, filter),
            ]))
        }
        fanout_grammar::SameNameFanoutShape::Action {
            verb,
            first_target_tokens,
            filter_tokens,
            mentions_graveyard,
            mentions_your_graveyard,
        } => {
            let Some(filter) = parse_same_name_fanout_filter(filter_tokens)? else {
                return Ok(None);
            };
            let mut first_target = parse_target_phrase(first_target_tokens)?;
            if verb == fanout_grammar::SameNameFanoutVerb::Return
                && let Some(first_filter) = target_object_filter_mut(&mut first_target)
            {
                // "Return target creature card and all other cards with the
                // same name as that card from your graveyard": the trailing
                // zone scopes the first target too. A "card" noun never
                // names a permanent, so a defaulted battlefield zone yields.
                let first_names_card = first_target_tokens
                    .iter()
                    .any(|token| token.matches_word("card") || token.matches_word("cards"));
                if first_names_card
                    && first_filter.zone == Some(Zone::Battlefield)
                    && filter.zone.is_some_and(|zone| zone != Zone::Battlefield)
                {
                    first_filter.zone = None;
                }
                if first_filter.zone.is_none() {
                    first_filter.zone = filter.zone;
                    if first_filter.zone.is_none() && mentions_graveyard {
                        first_filter.zone = Some(Zone::Graveyard);
                    }
                }
                if first_filter.owner.is_none() {
                    first_filter.owner = filter.owner.clone();
                    if first_filter.owner.is_none() && mentions_your_graveyard {
                        first_filter.owner = Some(PlayerFilter::You);
                    }
                }
            }
            let first_effect = match verb {
                fanout_grammar::SameNameFanoutVerb::Destroy => {
                    EffectAst::subject_verb_destroy(first_target)
                }
                fanout_grammar::SameNameFanoutVerb::Exile if until_source_leaves => {
                    EffectAst::subject_verb_exile_until_source_leaves(first_target, false)
                }
                fanout_grammar::SameNameFanoutVerb::Exile => {
                    EffectAst::subject_verb_exile(first_target, false)
                }
                fanout_grammar::SameNameFanoutVerb::Return => {
                    EffectAst::subject_verb_return_to_hand(first_target, false)
                }
            };
            let second_effect = match verb {
                fanout_grammar::SameNameFanoutVerb::Destroy => {
                    EffectAst::subject_verb_destroy_all(filter)
                }
                fanout_grammar::SameNameFanoutVerb::Exile if until_source_leaves => {
                    EffectAst::subject_verb_exile_all_until_source_leaves(
                        TargetAst::Object(filter, None, None),
                        false,
                    )
                }
                fanout_grammar::SameNameFanoutVerb::Exile => {
                    EffectAst::subject_verb_exile_all(filter, false)
                }
                fanout_grammar::SameNameFanoutVerb::Return => {
                    EffectAst::subject_verb_return_all_to_hand(filter)
                }
            };
            Ok(Some(vec![first_effect, second_effect]))
        }
    }
}

pub fn parse_shared_color_fanout_filter(
    tokens: &[OwnedLexToken],
) -> Result<Option<ObjectFilter>, CardTextError> {
    let reference = fanout_grammar::parse_shares_color_reference_span(tokens).map_err(|_| {
        CardTextError::ParseError(format!(
            "missing 'it' in shares-color clause (clause: '{}')",
            crate::lexer::token_word_refs(tokens).join(" ")
        ))
    })?;
    let Some(reference) = reference else {
        return Ok(None);
    };

    let mut filter_tokens = Vec::with_capacity(tokens.len());
    filter_tokens.extend_from_slice(&tokens[..reference.start]);
    filter_tokens.extend_from_slice(&tokens[reference.end..]);
    let filter_tokens = trim_commas(&filter_tokens);
    if filter_tokens.is_empty() {
        return Err(CardTextError::ParseError(format!(
            "missing object phrase in shared-color fanout clause (clause: '{}')",
            crate::lexer::token_word_refs(tokens).join(" ")
        )));
    }

    let mut filter = parse_object_filter(&filter_tokens, false).map_err(|_| {
        CardTextError::ParseError(format!(
            "unsupported shared-color fanout filter (clause: '{}')",
            crate::lexer::token_word_refs(tokens).join(" ")
        ))
    })?;
    filter.tagged_constraints.push(TaggedObjectConstraint {
        tag: (crate::tag::CompilerReferenceTag::It.bind()).into(),
        relation: TaggedOpbjectRelation::SharesColorWithTagged,
    });
    filter.tagged_constraints.push(TaggedObjectConstraint {
        tag: (crate::tag::CompilerReferenceTag::It.bind()).into(),
        relation: TaggedOpbjectRelation::IsNotTaggedObject,
    });
    Ok(Some(filter))
}

fn split_full_shared_color_target(target: &TargetAst) -> Option<(TargetAst, ObjectFilter)> {
    let TargetAst::Object(filter, explicit_span, extra_span) = target else {
        return None;
    };
    let has_shared_color = filter
        .tagged_constraints
        .iter()
        .any(|constraint| constraint.relation == TaggedOpbjectRelation::SharesColorWithTagged);
    if !filter.other || !has_shared_color {
        return None;
    }

    let mut first_filter = filter.clone();
    first_filter.other = false;
    first_filter.tagged_constraints.retain(|constraint| {
        !matches!(
            constraint.relation,
            TaggedOpbjectRelation::SharesColorWithTagged | TaggedOpbjectRelation::IsNotTaggedObject
        )
    });

    Some((
        TargetAst::Object(first_filter, *explicit_span, *extra_span),
        filter.clone(),
    ))
}

fn parse_explicit_shared_color_gets_or_gains(
    tokens: &[OwnedLexToken],
) -> Result<Option<Vec<EffectAst>>, CardTextError> {
    let words_all = crate::lexer::token_word_refs(tokens);
    let Some(fanout_grammar::SharedColorFanoutShape::ExplicitGetOrGain {
        verb,
        duration_tokens,
        first_target_tokens,
        filter_tokens,
        action_tokens,
    }) = fanout_grammar::parse_shared_color_fanout_shape(tokens)
    else {
        return Ok(None);
    };
    let Some(filter) = parse_shared_color_fanout_filter(filter_tokens)? else {
        return Ok(None);
    };
    let first_target = parse_target_phrase(first_target_tokens)?;

    if verb == fanout_grammar::SharedColorVerb::Get {
        let modifier_tokens = &action_tokens[1..];
        let modifier_word = modifier_tokens
            .first()
            .and_then(OwnedLexToken::as_word)
            .ok_or_else(|| {
                CardTextError::ParseError(format!(
                    "missing modifier in shared-color gets clause (clause: '{}')",
                    words_all.join(" ")
                ))
            })?;
        let (power, toughness) = parse_pt_modifier(modifier_word).map_err(|_| {
            CardTextError::ParseError(format!(
                "invalid power/toughness modifier in shared-color gets clause (clause: '{}')",
                words_all.join(" ")
            ))
        })?;

        return Ok(Some(vec![
            EffectAst::subject_verb_pump(
                Value::Fixed(power),
                Value::Fixed(toughness),
                first_target,
                Until::EndOfTurn,
                None,
            ),
            EffectAst::subject_verb_pump_all(
                filter,
                Value::Fixed(power),
                Value::Fixed(toughness),
                Until::EndOfTurn,
            ),
        ]));
    }

    let mut first_clause = Vec::new();
    if let Some(duration_tokens) = duration_tokens {
        first_clause.extend_from_slice(duration_tokens);
    }
    first_clause.extend_from_slice(first_target_tokens);
    first_clause.extend_from_slice(action_tokens);
    let Some(first_effect) = parse_simple_gain_ability_clause(&first_clause)? else {
        return Ok(None);
    };
    let (abilities, duration) = match first_effect {
        EffectAst::SubjectVerb(SubjectVerbEffectAst {
            action:
                SubjectVerbActionAst::Grants(GrantActionAst::GrantAbilitiesToTarget {
                    abilities,
                    duration,
                    ..
                })
                | SubjectVerbActionAst::Grants(GrantActionAst::GrantAbilitiesAll {
                    abilities,
                    duration,
                    ..
                }),
            ..
        }) => (abilities, duration),
        _ => return Ok(None),
    };

    Ok(Some(vec![
        EffectAst::subject_verb_grant_abilities_to_target(
            first_target,
            abilities.clone(),
            duration.clone(),
        ),
        EffectAst::subject_verb_grant_abilities_all(filter, abilities, duration),
    ]))
}

pub fn parse_shared_color_target_fanout_sentence(
    tokens: &[OwnedLexToken],
) -> Result<Option<Vec<EffectAst>>, CardTextError> {
    let tokens = fanout_grammar::strip_radiance_label(tokens);
    if let Some(effects) = parse_explicit_shared_color_gets_or_gains(tokens)? {
        return Ok(Some(effects));
    }
    let words_all = crate::lexer::token_word_refs(tokens);
    let Some(shape) = fanout_grammar::parse_shared_color_fanout_shape(tokens) else {
        return Ok(None);
    };
    match shape {
        fanout_grammar::SharedColorFanoutShape::Action {
            verb,
            first_target_tokens,
            filter_tokens,
        } => {
            let Some(filter) = parse_shared_color_fanout_filter(filter_tokens)? else {
                return Ok(None);
            };
            let first_target = parse_target_phrase(first_target_tokens)?;
            let effects = match verb {
                fanout_grammar::SharedColorVerb::Destroy => vec![
                    EffectAst::subject_verb_destroy(first_target),
                    EffectAst::subject_verb_destroy_all(filter),
                ],
                fanout_grammar::SharedColorVerb::Exile => vec![
                    EffectAst::subject_verb_exile(first_target, false),
                    EffectAst::subject_verb_exile_all(filter, false),
                ],
                fanout_grammar::SharedColorVerb::Untap => vec![
                    EffectAst::subject_verb_untap(first_target),
                    EffectAst::subject_verb_untap_all(filter),
                ],
                _ => return Ok(None),
            };
            Ok(Some(effects))
        }
        fanout_grammar::SharedColorFanoutShape::Damage {
            amount,
            first_target_tokens,
            filter_tokens,
        } => {
            let Some(filter) = parse_shared_color_fanout_filter(filter_tokens)? else {
                return Ok(None);
            };
            let first_target = parse_target_phrase(first_target_tokens)?;
            Ok(Some(vec![
                EffectAst::subject_verb_damage(amount.clone(), first_target),
                EffectAst::subject_verb_damage_each(amount, filter),
            ]))
        }
        fanout_grammar::SharedColorFanoutShape::Prevent {
            amount,
            first_target_tokens,
            filter_tokens,
        } => {
            let Some(filter) = parse_shared_color_fanout_filter(filter_tokens)? else {
                return Ok(None);
            };
            let first_target = parse_target_phrase(first_target_tokens)?;
            Ok(Some(vec![
                EffectAst::subject_verb_prevent_damage(
                    amount.clone(),
                    first_target,
                    Until::EndOfTurn,
                ),
                EffectAst::subject_verb_prevent_damage_each(amount, filter, Until::EndOfTurn),
            ]))
        }
        fanout_grammar::SharedColorFanoutShape::SubjectGetOrGain {
            verb,
            subject_tokens,
            split_targets,
            action_tokens,
        } => {
            let parsed_targets = if let Ok(full_target) = parse_target_phrase(subject_tokens)
                && let Some(parts) = split_full_shared_color_target(&full_target)
            {
                Some(parts)
            } else if let Some((first_tokens, filter_tokens)) = split_targets {
                let Some(filter) = parse_shared_color_fanout_filter(filter_tokens)? else {
                    return Ok(None);
                };
                Some((parse_target_phrase(first_tokens)?, filter))
            } else {
                None
            };
            let Some((first_target, filter)) = parsed_targets else {
                return Ok(None);
            };
            if verb == fanout_grammar::SharedColorVerb::Get {
                let modifier_word = action_tokens
                    .get(1)
                    .and_then(OwnedLexToken::as_word)
                    .ok_or_else(|| {
                        CardTextError::ParseError(format!(
                            "missing modifier in shared-color gets clause (clause: '{}')",
                            words_all.join(" ")
                        ))
                    })?;
                let (power, toughness) = parse_pt_modifier(modifier_word).map_err(|_| {
                    CardTextError::ParseError(format!(
                        "invalid power/toughness modifier in shared-color gets clause (clause: '{}')",
                        words_all.join(" ")
                    ))
                })?;
                return Ok(Some(vec![
                    EffectAst::subject_verb_pump(
                        Value::Fixed(power),
                        Value::Fixed(toughness),
                        first_target,
                        Until::EndOfTurn,
                        None,
                    ),
                    EffectAst::subject_verb_pump_all(
                        filter,
                        Value::Fixed(power),
                        Value::Fixed(toughness),
                        Until::EndOfTurn,
                    ),
                ]));
            }
            let first_effect = if split_targets.is_some() {
                let mut first_clause = subject_tokens.to_vec();
                if let Some((first_tokens, _)) = split_targets {
                    first_clause = first_tokens.to_vec();
                }
                first_clause.extend_from_slice(action_tokens);
                parse_simple_gain_ability_clause(&first_clause)?
            } else {
                parse_simple_gain_ability_clause(tokens)?
            };
            let Some(EffectAst::SubjectVerb(SubjectVerbEffectAst {
                action:
                    SubjectVerbActionAst::Grants(GrantActionAst::GrantAbilitiesToTarget {
                        abilities,
                        duration,
                        ..
                    }),
                ..
            })) = first_effect
            else {
                return Ok(None);
            };
            Ok(Some(vec![
                EffectAst::subject_verb_grant_abilities_to_target(
                    first_target,
                    abilities.clone(),
                    duration.clone(),
                ),
                EffectAst::subject_verb_grant_abilities_all(filter, abilities, duration),
            ]))
        }
        fanout_grammar::SharedColorFanoutShape::ExplicitGetOrGain { .. } => {
            parse_explicit_shared_color_gets_or_gains(tokens)
        }
    }
}

#[derive(Debug, Clone)]
enum CompoundDamagePart {
    Target(TargetAst),
    OpponentChosenTarget { target: TargetAst, tag: TagKey },
    EachObject(ObjectFilter),
    EachPlayer(PlayerFilter),
}

fn target_context_for_damage_part(part: &CompoundDamagePart) -> Option<PlayerFilter> {
    match part {
        CompoundDamagePart::Target(TargetAst::Player(filter, span))
        | CompoundDamagePart::Target(TargetAst::PlayerOrPlaneswalker(filter, span))
        | CompoundDamagePart::OpponentChosenTarget {
            target: TargetAst::Player(filter, span),
            ..
        }
        | CompoundDamagePart::OpponentChosenTarget {
            target: TargetAst::PlayerOrPlaneswalker(filter, span),
            ..
        } => {
            if span.is_some() {
                Some(PlayerFilter::Target(Box::new(filter.clone())))
            } else if *filter == PlayerFilter::target_player() {
                // "deals 3 damage to that player and 1 damage to each
                // creature they control" (The Fall of Kroog): an unannounced
                // `Target(Any)` recipient is the "that player" back-reference
                // (see reference resolution's `track_target_player`), so a
                // later "they control" is the same antecedent marker, never
                // a fresh target-player slot (CR 115.1, CR 608.2c).
                Some(PlayerFilter::IteratedPlayer)
            } else {
                Some(filter.clone())
            }
        }
        CompoundDamagePart::EachPlayer(_) => Some(PlayerFilter::IteratedPlayer),
        _ => None,
    }
}

/// Bind a damage part's authored controller tail onto its object filter.
fn apply_damage_part_controller_surface(
    filter: &mut crate::target::ObjectFilter,
    surface: fanout_grammar::ControllerSurface,
    player_context: Option<PlayerFilter>,
) {
    filter.controller = Some(match surface {
        fanout_grammar::ControllerSurface::TargetPlayerOrControllerOfTarget => {
            PlayerFilter::TargetPlayerOrControllerOfTarget
        }
        fanout_grammar::ControllerSurface::ContextualTargetPlayer => {
            player_context.unwrap_or_else(PlayerFilter::target_player)
        }
        fanout_grammar::ControllerSurface::Opponent => PlayerFilter::Opponent,
        fanout_grammar::ControllerSurface::You => PlayerFilter::You,
        // "... and 1 damage to each other creature with the same controller":
        // the preceding recipient's controller, excluding that recipient.
        fanout_grammar::ControllerSurface::SameAsPriorRecipient => {
            filter.other = false;
            for relation in [
                crate::filter::TaggedOpbjectRelation::SameControllerAsTagged,
                crate::filter::TaggedOpbjectRelation::IsNotTaggedObject,
            ] {
                filter
                    .tagged_constraints
                    .push(crate::filter::TaggedObjectConstraint {
                        tag: (crate::tag::CompilerReferenceTag::It.bind()).into(),
                        relation,
                    });
            }
            return;
        }
    });
}

fn lower_damage_part_shape(
    shape: fanout_grammar::DamagePartShape,
    player_context: Option<PlayerFilter>,
) -> Result<Option<CompoundDamagePart>, CardTextError> {
    match shape {
        fanout_grammar::DamagePartShape::EachPlayer { opponent_only } => {
            let filter = if opponent_only {
                PlayerFilter::Opponent
            } else {
                PlayerFilter::Any
            };
            Ok(Some(CompoundDamagePart::EachPlayer(filter)))
        }
        fanout_grammar::DamagePartShape::EachPlayerWhoControls {
            opponent_only,
            filter_tokens,
        } => {
            let mut objects = match parse_object_filter(&filter_tokens, false) {
                Ok(filter) => filter,
                Err(_) => return Ok(None),
            };
            if objects.zone.is_none() {
                objects.zone = Some(Zone::Battlefield);
            }
            let controls = PlayerFilter::ControlsMatchingObject {
                filter: Box::new(objects),
            };
            Ok(Some(CompoundDamagePart::EachPlayer(if opponent_only {
                PlayerFilter::Excluding {
                    base: Box::new(controls),
                    excluded: Box::new(PlayerFilter::You),
                }
            } else {
                controls
            })))
        }
        fanout_grammar::DamagePartShape::EachObject {
            filter_tokens,
            controller,
        } => {
            let mut filter = match parse_object_filter(&filter_tokens, false) {
                Ok(filter) => filter,
                Err(_) => return Ok(None),
            };
            if filter.controller.is_none()
                && let Some(surface) = controller
            {
                apply_damage_part_controller_surface(&mut filter, surface, player_context);
            }
            Ok(Some(CompoundDamagePart::EachObject(filter)))
        }
        fanout_grammar::DamagePartShape::TargetYou(tokens) => Ok(Some(CompoundDamagePart::Target(
            TargetAst::Player(PlayerFilter::You, span_from_tokens(&tokens)),
        ))),
        fanout_grammar::DamagePartShape::TargetOpponent(tokens) => {
            Ok(Some(CompoundDamagePart::Target(TargetAst::Player(
                PlayerFilter::Opponent,
                span_from_tokens(&tokens),
            ))))
        }
        fanout_grammar::DamagePartShape::TargetTokens { tokens, controller } => {
            if let Some(choice) =
                crate::grammar::choices::parse_possessive_object_choice_tokens(&tokens)
                && choice.actor == crate::grammar::choices::PossessiveObjectChoiceActor::Opponent
            {
                return Ok(Some(CompoundDamagePart::OpponentChosenTarget {
                    target: parse_target_phrase(&choice.object_tokens)?,
                    tag: crate::util::helper_tag_for_tokens(&tokens, "opponent_chosen_target")
                        .into(),
                }));
            }
            let mut target = parse_target_phrase(&tokens)?;
            if let Some(controller) = controller
                && let Some(filter) = target_object_filter_mut(&mut target)
                && filter.controller.is_none()
            {
                apply_damage_part_controller_surface(filter, controller, player_context);
            }
            Ok(Some(CompoundDamagePart::Target(target)))
        }
    }
}

fn parse_each_damage_part(
    tokens: &[OwnedLexToken],
    player_context: Option<PlayerFilter>,
) -> Result<Option<CompoundDamagePart>, CardTextError> {
    let Some(shape) = fanout_grammar::parse_damage_part_shape(tokens, true) else {
        return Ok(None);
    };
    lower_damage_part_shape(shape, player_context)
}

fn parse_damage_part(
    tokens: &[OwnedLexToken],
    player_context: Option<PlayerFilter>,
) -> Result<Option<CompoundDamagePart>, CardTextError> {
    let reference_tokens = trim_edge_punctuation(tokens);
    if let Some(reference) = fanout_grammar::parse_damage_back_reference_shape(&reference_tokens) {
        let target = match reference {
            fanout_grammar::DamageBackReferenceShape::Itself => {
                TargetAst::Source(span_from_tokens(&reference_tokens))
            }
            fanout_grammar::DamageBackReferenceShape::ThatPlayerOrPlaneswalker => {
                TargetAst::PlayerOrPlaneswalker(
                    PlayerFilter::TargetPlayerOrControllerOfTarget,
                    None,
                )
            }
            fanout_grammar::DamageBackReferenceShape::ThatObject => {
                TargetAst::Tagged(crate::tag::CompilerReferenceTag::It.bind(), None)
            }
            fanout_grammar::DamageBackReferenceShape::ThatObjectController => TargetAst::Player(
                PlayerFilter::ControllerOf(crate::target::ObjectRef::tagged(
                    crate::tag::CompilerReferenceTag::It.bind(),
                )),
                None,
            ),
        };
        // In a repeated damage head (`... deals N damage to X and M damage
        // to itself`), `itself` denotes the same explicit damage source.  It
        // is not a target-selection phrase, so preserve it before the generic
        // target grammar rejects the otherwise complete paired fanout.
        return Ok(Some(CompoundDamagePart::Target(target)));
    }
    let Some(shape) = fanout_grammar::parse_damage_part_shape(tokens, false) else {
        return Ok(None);
    };

    lower_damage_part_shape(shape, player_context)
}

fn damage_player_iteration_effect(filter: PlayerFilter, effects: Vec<EffectAst>) -> EffectAst {
    match filter {
        PlayerFilter::Opponent => EffectAst::ForEach(ForEachEffectAst::ForEachOpponent { effects }),
        PlayerFilter::Any => EffectAst::ForEach(ForEachEffectAst::ForEachPlayer { effects }),
        other => EffectAst::ForEach(ForEachEffectAst::ForEachPlayersFiltered {
            sequential: false,
            filter: other,
            effects,
        }),
    }
}

fn compound_damage_part_to_effect(part: CompoundDamagePart, amount: Value) -> EffectAst {
    match part {
        CompoundDamagePart::Target(target) => EffectAst::subject_verb_damage(amount, target),
        CompoundDamagePart::OpponentChosenTarget { target, tag } => EffectAst::Sequence {
            effects: vec![
                EffectAst::TagAffected {
                    effect: Box::new(EffectAst::subject_verb_explicit_target_only_for_chooser(
                        target,
                        PlayerAst::Opponent,
                    )),
                    tag: crate::tag::TagRef::of(tag.clone()),
                },
                EffectAst::subject_verb_damage(
                    amount,
                    TargetAst::Tagged(crate::tag::TagRef::of(tag), None),
                ),
            ],
        },
        CompoundDamagePart::EachObject(filter) => {
            EffectAst::subject_verb_damage_each(amount, filter)
        }
        CompoundDamagePart::EachPlayer(filter) => damage_player_iteration_effect(
            filter,
            vec![EffectAst::subject_verb_damage(
                amount,
                TargetAst::Player(PlayerFilter::IteratedPlayer, None),
            )],
        ),
    }
}

/// "it deals that much damage to each other creature and each player": the
/// pronoun is the damage source (an antecedent object, possibly not the
/// ability's source), so each recipient part keeps that explicit source.
fn bind_pronoun_damage_source(effects: &mut [EffectAst]) {
    for effect in effects.iter_mut() {
        let replacement = match effect {
            EffectAst::SubjectVerb(SubjectVerbEffectAst {
                action:
                    SubjectVerbActionAst::Damage(DamageActionAst::DealDamage {
                        amount,
                        target,
                        unpreventable: false,
                    }),
                ..
            }) => Some(EffectAst::subject_verb_damage_with_source(
                TargetAst::Tagged(crate::tag::CompilerReferenceTag::It.bind(), None),
                amount.clone(),
                target.clone(),
            )),
            EffectAst::SubjectVerb(SubjectVerbEffectAst {
                action: SubjectVerbActionAst::Damage(DamageActionAst::DealDamageEach { amount, filter }),
                ..
            }) => {
                let mut filter = filter.clone();
                filter.set_plural_object_noun_surface(true);
                Some(EffectAst::subject_verb_damage_with_source(
                    TargetAst::Tagged(crate::tag::CompilerReferenceTag::It.bind(), None),
                    amount.clone(),
                    TargetAst::Object(filter, None, None),
                ))
            }
            _ => None,
        };
        if let Some(replacement) = replacement {
            *effect = replacement;
            continue;
        }
        crate::model::visit::for_each_nested_effects_mut(effect, true, |nested| {
            bind_pronoun_damage_source(nested);
        });
    }
}

fn object_filter_refers_to_iterated_player(filter: &ObjectFilter) -> bool {
    let iterated = |player: Option<&PlayerFilter>| matches!(player, Some(PlayerFilter::IteratedPlayer));
    iterated(filter.controller.as_ref())
        || iterated(filter.owner.as_ref())
        || iterated(filter.protected_by.as_ref())
        || iterated(filter.attacking_player_or_planeswalker_controlled_by.as_ref())
        || iterated(filter.attached_to_player.as_ref())
        || filter.any_of.iter().any(object_filter_refers_to_iterated_player)
}

fn compound_damage_effects(
    amount: Value,
    left: CompoundDamagePart,
    right: CompoundDamagePart,
) -> Vec<EffectAst> {
    match left {
        // "each player and each other creature" (Exocrine): an object set
        // that never refers back to the iterated player is dealt damage
        // once, beside the per-player loop, not once per player.
        CompoundDamagePart::EachPlayer(filter)
            if matches!(&right, CompoundDamagePart::EachObject(objects)
                if !object_filter_refers_to_iterated_player(objects)) =>
        {
            vec![
                damage_player_iteration_effect(
                    filter,
                    vec![EffectAst::subject_verb_damage(
                        amount.clone(),
                        TargetAst::Player(PlayerFilter::IteratedPlayer, None),
                    )],
                ),
                compound_damage_part_to_effect(right, amount),
            ]
        }
        CompoundDamagePart::EachPlayer(filter) => {
            let mut nested = vec![EffectAst::subject_verb_damage(
                amount.clone(),
                TargetAst::Player(PlayerFilter::IteratedPlayer, None),
            )];
            nested.push(compound_damage_part_to_effect(right, amount));
            vec![damage_player_iteration_effect(filter, nested)]
        }
        other => vec![
            compound_damage_part_to_effect(other, amount.clone()),
            compound_damage_part_to_effect(right, amount),
        ],
    }
}

fn is_mana_spent_predicate(predicate: &PredicateAst) -> bool {
    matches!(
        predicate,
        PredicateAst::ManaSpentToCastThisSpellAtLeast { .. }
            | PredicateAst::ColoredManaSpentToCastThisSpellAtLeast(_)
            | PredicateAst::SameColorManaSpentToCastThisSpellAtLeast(_)
    )
}

fn parse_conditional_damage_pair_sentence(
    tokens: &[OwnedLexToken],
) -> Result<Option<Vec<EffectAst>>, CardTextError> {
    let if_indices = tokens
        .iter()
        .enumerate()
        .filter_map(|(idx, token)| token.is_word("if").then_some(idx))
        .collect::<Vec<_>>();
    if if_indices.len() != 2 {
        return Ok(None);
    }

    let first_if = if_indices[0];
    let second_if = if_indices[1];
    let Some(and_idx) =
        crate::slice_primitives::select_position(&tokens[first_if + 1..second_if], |token| {
            token.is_word("and")
        })
        .map(|idx| first_if + 1 + idx)
    else {
        return Ok(None);
    };

    let first_condition_tokens = trim_edge_punctuation(&tokens[first_if + 1..and_idx]);
    let second_condition_tokens = trim_edge_punctuation(&tokens[second_if + 1..]);
    let Ok(first_predicate) = parse_predicate_lexed(&first_condition_tokens) else {
        return Ok(None);
    };
    let Ok(second_predicate) = parse_predicate_lexed(&second_condition_tokens) else {
        return Ok(None);
    };
    if !is_mana_spent_predicate(&first_predicate) || !is_mana_spent_predicate(&second_predicate) {
        return Ok(None);
    }

    let first_effect_tokens = trim_edge_punctuation(&tokens[..first_if]);
    let second_effect_tokens = trim_edge_punctuation(&tokens[and_idx + 1..second_if]);
    let Some((_, verb_idx)) = find_verb(&first_effect_tokens) else {
        return Ok(None);
    };
    let Ok(first_effects) = super::parse_effect_sentence_lexed(&first_effect_tokens) else {
        return Ok(None);
    };

    // Coordinated clauses omit the repeated subject and verb. Restore that
    // prefix for the second clause so it can use the ordinary damage parser,
    // then wrap each clause independently in its own condition.
    let subject_and_verb = &first_effect_tokens[..=verb_idx];
    let mut second_effect_with_prefix = subject_and_verb.to_vec();
    second_effect_with_prefix.extend_from_slice(&second_effect_tokens);
    let Ok(second_effects) = super::parse_effect_sentence_lexed(&second_effect_with_prefix) else {
        return Ok(None);
    };

    // One "gain" governs both conditional amounts. When both mana
    // conditions hold, replacements and triggers see a single life gain.
    use crate::cards::builders::LifeResourceActionAst;
    if let [EffectAst::SubjectVerb(first)] = first_effects.as_slice()
        && let [EffectAst::SubjectVerb(second)] = second_effects.as_slice()
        && matches!(first.subject.player, PlayerAst::You | PlayerAst::Implicit)
        && first.subject.player == second.subject.player
        && let SubjectVerbActionAst::LifeResources(LifeResourceActionAst::GainLife { amount: left }) = &first.action
        && let SubjectVerbActionAst::LifeResources(LifeResourceActionAst::GainLife { amount: right }) = &second.action
    {
        let mut combined = first.clone();
        combined.action = SubjectVerbActionAst::LifeResources(LifeResourceActionAst::GainLife {
            amount: Value::Add(Box::new(left.clone()), Box::new(right.clone())),
        });
        return Ok(Some(vec![EffectAst::Conditionals(ConditionalEffectAst::Conditional {
            predicate: first_predicate,
            if_true: vec![EffectAst::Conditionals(ConditionalEffectAst::Conditional {
                predicate: second_predicate.clone(),
                if_true: vec![EffectAst::SubjectVerb(combined)],
                if_false: first_effects,
            })],
            if_false: vec![EffectAst::Conditionals(ConditionalEffectAst::Conditional {
                predicate: second_predicate,
                if_true: second_effects,
                if_false: Vec::new(),
            })],
        })]));
    }

    Ok(Some(vec![EffectAst::Coordinated {
        effects: vec![
            EffectAst::Conditionals(ConditionalEffectAst::Conditional {
                predicate: first_predicate,
                if_true: first_effects,
                if_false: Vec::new(),
            }),
            EffectAst::Conditionals(ConditionalEffectAst::Conditional {
                predicate: second_predicate,
                if_true: second_effects,
                if_false: Vec::new(),
            }),
        ],
        leading_duration: false,
        result_conjunction: true,
    }]))
}

pub fn parse_compound_damage_fanout_sentence(
    tokens: &[OwnedLexToken],
) -> Result<Option<Vec<EffectAst>>, CardTextError> {
    // Keep a coordinated recipient list intact before generic conjunction
    // carry tries to turn its final target into a second damage clause.
    if find_token_word_sequence_span(tokens, &["damage", "to", "each", "of"]).is_some()
        && let Some(effect @ EffectAst::Coordinated { .. }) =
            super::clause_primitives::parse_anaphoric_object_deals_damage_clause(tokens)?
    {
        return Ok(Some(vec![effect]));
    }
    if let Some(effects) = chosen_amount_damage::parse(tokens)? {
        return Ok(Some(effects));
    }
    if let Some(effects) = reciprocal_power_damage::parse(tokens)? {
        return Ok(Some(effects));
    }
    if let Some(effects) = multi_source_damage::parse(tokens)? {
        return Ok(Some(effects));
    }
    if let Some(effects) = shared_amount_recipient_set::parse(tokens)? {
        return Ok(Some(effects));
    }
    if tokens
        .first()
        .is_some_and(|token| token.is_word("if") || token.is_word("unless"))
    {
        return Ok(None);
    }
    if let Some(conditional_pair) = parse_conditional_damage_pair_sentence(tokens)? {
        return Ok(Some(conditional_pair));
    }
    let tokens =
        super::super::grammar::effects::zone_counter_shapes::strip_trailing_instead(tokens);
    // "If the gift was promised, instead Wildfire Howl deals 1 damage to any
    // target and 2 damage to each creature." The leading replacement marker
    // belongs to the enclosing self-replacement (read from the sentence
    // surface), not to the damage source.
    let tokens = match tokens.first() {
        Some(first) if first.is_word("instead") => &tokens[1..],
        _ => tokens,
    };

    if let Some(serial) = parse_serial_damage_fanout_tokens(tokens)? {
        let source_words = non_article_token_word_refs(&serial.source);
        if !serial.source.is_empty()
            && !crate::word_primitives::parse_sequence_complete(&source_words, &["it"])
            && !is_source_reference_words(&source_words)
            && !is_authored_named_source(&serial.source)
        {
            return Ok(None);
        }
        let mut effects = Vec::with_capacity(serial.parts.len());
        let mut player_context = None;
        for part in serial.parts {
            let target_tokens = trim_commas(&part.target_tokens);
            if target_tokens.is_empty() {
                return Ok(None);
            }
            if let Some(target_part) = parse_damage_part(&target_tokens, player_context.clone())? {
                player_context = target_context_for_damage_part(&target_part);
                effects.push(compound_damage_part_to_effect(target_part, part.amount));
                continue;
            }
            // "... and 1 damage to you and each creature you control" (Hail
            // Storm): one amount shared by a recipient and an each-set.
            let Some((left_tokens, right_tokens)) =
                fanout_grammar::split_damage_part_recipient_set(&target_tokens)
            else {
                return Ok(None);
            };
            let Some(left) = parse_damage_part(&left_tokens, player_context.clone())? else {
                return Ok(None);
            };
            let right_context = target_context_for_damage_part(&left).or(player_context.clone());
            let Some(right) = parse_each_damage_part(&right_tokens, right_context)? else {
                return Ok(None);
            };
            player_context = target_context_for_damage_part(&left);
            effects.extend(compound_damage_effects(part.amount, left, right));
        }
        apply_where_x_to_damage_amounts(tokens, &mut effects)?;
        return Ok(Some(vec![EffectAst::Coordinated {
            effects,
            leading_duration: false,
            result_conjunction: false,
        }]));
    }

    let Some(shape) = fanout_grammar::parse_compound_damage_shape(tokens) else {
        return Ok(None);
    };
    let source_words = non_article_token_word_refs(&shape.source_tokens);
    if !shape.source_tokens.is_empty()
        && !crate::word_primitives::parse_sequence_complete(&source_words, &["it"])
        && !is_source_reference_words(&source_words)
        && !is_authored_named_source(&shape.source_tokens)
    {
        // The fanout grammar locates the first `deal(s)` so it can parse a
        // compact shared-recipient clause. Text before that verb still has to
        // be the damage source, not an earlier action or a leading condition.
        // Otherwise a sentence such as `remove ..., and it deals ...` loses
        // the producer action before chain parsing can preserve it.
        return Ok(None);
    }
    let Some(left) = parse_damage_part(&shape.left_tokens, None)? else {
        return Ok(None);
    };
    let right_context = target_context_for_damage_part(&left);
    let right = if shape.right_is_each {
        parse_each_damage_part(&shape.right_tokens, right_context)?
    } else {
        parse_damage_part(&shape.right_tokens, right_context)?
    };
    let Some(right) = right else {
        return Ok(None);
    };

    // "it deals that much damage to each other creature and each player"
    // (Arcbond): "other" is measured against the damage source, so the
    // pronoun source must stay explicit for the exclusion to name it.
    let excludes_damage_source = matches!(
        &left,
        CompoundDamagePart::EachObject(filter) if filter.other
    ) || matches!(&right, CompoundDamagePart::EachObject(filter) if filter.other);
    let mut effects = compound_damage_effects(shape.amount, left, right);
    if (excludes_damage_source || !shape.right_is_each)
        && crate::word_primitives::parse_sequence_complete(&source_words, &["it"])
    {
        // The recipients are dealt damage simultaneously. Deal the player
        // part first so the object part's damage result cannot become the
        // pronoun's antecedent for the player part.
        effects.sort_by_key(|effect| !matches!(effect, EffectAst::ForEach(_)));
        bind_pronoun_damage_source(&mut effects);
    }
    apply_where_x_to_damage_amounts(tokens, &mut effects)?;
    Ok(Some(vec![EffectAst::Coordinated {
        effects,
        leading_duration: false,
        result_conjunction: false,
    }]))
}

fn source_counter_removal(effect: &EffectAst) -> Option<crate::object::CounterType> {
    let EffectAst::SubjectVerb(SubjectVerbEffectAst {
        action:
            SubjectVerbActionAst::Counters(CounterActionAst::RemoveUpToAnyCounters {
                amount,
                target: TargetAst::Source(_),
                counter_type: Some(counter_type),
                up_to: false,
                distributed_across_all: false,
                all_of_them: false,
            }),
        ..
    }) = effect
    else {
        return None;
    };
    matches!(amount.unhinted(), Value::CountersOnSource(kind) if kind == counter_type)
        .then_some(*counter_type)
}

fn bind_damage_amount_to_removed_counter_count(
    effect: &mut EffectAst,
    counter_type: crate::object::CounterType,
) -> usize {
    let mut bound = 0;
    if let EffectAst::SubjectVerb(SubjectVerbEffectAst { action, .. }) = effect {
        let amount = match action {
            SubjectVerbActionAst::Damage(DamageActionAst::DealDamage { amount, .. })
            | SubjectVerbActionAst::Damage(DamageActionAst::DealDamageEqualToPower {
                amount,
                ..
            })
            | SubjectVerbActionAst::Damage(DamageActionAst::DealDistributedDamage {
                amount, ..
            })
            | SubjectVerbActionAst::Damage(DamageActionAst::DealDamageEach { amount, .. })
            | SubjectVerbActionAst::Damage(DamageActionAst::DealDamageToRecipients {
                amount,
                ..
            })
            | SubjectVerbActionAst::Damage(DamageActionAst::DealDamageBySources {
                amount, ..
            }) => Some(amount),
            _ => None,
        };
        if let Some(amount) = amount
            && matches!(amount.unhinted(), Value::EventValue(EventValueSpec::Amount))
        {
            let hints = amount.surface_hints().to_vec();
            *amount = Value::PendingPriorEffectMetric(
                ironsmith_core::PriorEffectMetricQuery::new(
                    ironsmith_core::EffectMetricSource::Outcome,
                    ironsmith_core::EffectMetric::Count,
                )
                .with_action(ironsmith_core::PriorEffectAction::Removed)
                .with_counter_type(Some(counter_type)),
            )
            .with_surface_hints(hints);
            bound += 1;
        }
    }
    for_each_nested_effects_mut(effect, true, |nested| {
        for child in nested {
            bound += bind_damage_amount_to_removed_counter_count(child, counter_type);
        }
    });
    bound
}

fn is_removed_counter_damage_fanout_member(effect: &EffectAst) -> bool {
    match effect {
        EffectAst::SubjectVerb(SubjectVerbEffectAst { action, .. }) => matches!(
            action,
            SubjectVerbActionAst::Damage(DamageActionAst::DealDamage { .. })
                | SubjectVerbActionAst::Damage(DamageActionAst::DealDamageEqualToPower { .. })
                | SubjectVerbActionAst::Damage(DamageActionAst::DealDistributedDamage { .. })
                | SubjectVerbActionAst::Damage(DamageActionAst::DealDamageEach { .. })
                | SubjectVerbActionAst::Damage(DamageActionAst::DealDamageToRecipients { .. })
                | SubjectVerbActionAst::Damage(DamageActionAst::DealDamageBySources { .. })
        ),
        EffectAst::Sequence { effects }
        | EffectAst::CommaThen { effects }
        | EffectAst::SourceSentence { effects, .. }
        | EffectAst::Coordinated { effects, .. }
        | EffectAst::ForEach(ForEachEffectAst::ForEachOpponent { effects })
        | EffectAst::ForEach(ForEachEffectAst::ForEachPlayer { effects })
        | EffectAst::ForEach(ForEachEffectAst::ForEachPlayersFiltered { effects, .. })
        | EffectAst::ForEach(ForEachEffectAst::ForEachObject { effects, .. }) => {
            !effects.is_empty() && effects.iter().all(is_removed_counter_damage_fanout_member)
        }
        _ => false,
    }
}

/// Recover a shared removed-counter result after a broader public parser has
/// already constructed the exact typed removal-plus-damage fanout shape.
///
/// Some full-card routes normalize source-name references after the narrow
/// sentence recognizer runs. At that earlier point the removal does not yet
/// look source-bound, so each `that much` damage arm is still represented by
/// an ordinary event amount. Once the target is a typed source removal, bind
/// every arm to the same removal outcome. Requiring an all-damage tail and at
/// least two replaced arms prevents an unrelated later damage instruction
/// from inheriting this provenance.
fn bind_removed_counter_damage_fanout_flat(effects: &mut [EffectAst]) -> bool {
    let [removal, damage @ ..] = effects else {
        return false;
    };
    let Some(counter_type) = source_counter_removal(removal) else {
        return false;
    };
    if damage.is_empty() || !damage.iter().all(is_removed_counter_damage_fanout_member) {
        return false;
    }

    let mut rebound = damage.to_vec();
    let bound = rebound
        .iter_mut()
        .map(|effect| bind_damage_amount_to_removed_counter_count(effect, counter_type))
        .sum::<usize>();
    if bound < 2 {
        return false;
    }
    damage.clone_from_slice(&rebound);
    true
}

fn bind_removed_counter_damage_coordination(effect: &mut EffectAst) -> bool {
    let EffectAst::Coordination(coordination) = effect else {
        return false;
    };
    let [removal_member, damage_members @ ..] = coordination.members.as_mut_slice() else {
        return false;
    };
    let [removal] = removal_member.effects.as_slice() else {
        return false;
    };
    let Some(counter_type) = source_counter_removal(removal) else {
        return false;
    };
    if damage_members.is_empty()
        || damage_members.iter().any(|member| {
            member.effects.is_empty()
                || !member
                    .effects
                    .iter()
                    .all(is_removed_counter_damage_fanout_member)
        })
    {
        return false;
    }

    let mut rebound = damage_members.to_vec();
    let bound = rebound
        .iter_mut()
        .flat_map(|member| member.effects.iter_mut())
        .map(|damage| bind_damage_amount_to_removed_counter_count(damage, counter_type))
        .sum::<usize>();
    if bound < 2 {
        return false;
    }
    damage_members.clone_from_slice(&rebound);
    true
}

/// Bind removed-counter result provenance in either the legacy flat effect
/// sequence or the canonical coordination/control-flow representation.
pub fn bind_removed_counter_damage_fanout(effects: &mut [EffectAst]) -> bool {
    let mut bound = bind_removed_counter_damage_fanout_flat(effects);
    for effect in effects {
        bound |= bind_removed_counter_damage_coordination(effect);
        crate::model::visit::for_each_nested_effects_mut(effect, true, |nested| {
            bound |= bind_removed_counter_damage_fanout(nested);
        });
    }
    bound
}

/// Parse an authored result chain of the form
/// `remove all [kind] counters from SOURCE, and it deals that much damage ...`.
///
/// The typed `Removed` metric is important for a multi-recipient fanout: both
/// damage arms read the same removal outcome. The first damage effect must not
/// become the numeric producer for the second arm.
pub fn parse_remove_counters_then_shared_damage_fanout(
    tokens: &[OwnedLexToken],
) -> Result<Option<Vec<EffectAst>>, CardTextError> {
    if tokens
        .first()
        .is_some_and(|token| token.is_word("if") || token.is_word("unless"))
    {
        // The conditional parser owns the complete consequence. It will call
        // this specialist again with only the consequence tokens, ensuring
        // every damage arm remains inside the condition.
        return Ok(None);
    }
    for (and_idx, token) in tokens.iter().enumerate() {
        if !token.is_word("and") {
            continue;
        }
        let first_tokens = trim_edge_punctuation(&tokens[..and_idx]);
        let second_tokens = trim_edge_punctuation(&tokens[and_idx + 1..]);
        let Some(first_action_tokens) = first_tokens
            .first()
            .is_some_and(|token| token.is_word("remove"))
            .then(|| trim_edge_punctuation(&first_tokens[1..]))
        else {
            continue;
        };
        if !second_tokens
            .first()
            .is_some_and(|token| token.is_word("it"))
        {
            continue;
        }
        let Ok(removal) = super::zone_handlers::parse_remove(&first_action_tokens) else {
            continue;
        };
        if source_counter_removal(&removal).is_none() {
            continue;
        }
        let Some(mut damage) = parse_compound_damage_fanout_sentence(&second_tokens)? else {
            continue;
        };
        let [
            EffectAst::Coordinated {
                effects: damage_effects,
                ..
            },
        ] = damage.as_mut_slice()
        else {
            continue;
        };
        let mut effects = vec![removal];
        effects.append(damage_effects);
        if bind_removed_counter_damage_fanout(&mut effects) {
            return Ok(Some(effects));
        }
    }
    Ok(None)
}

pub fn parse_same_name_gets_fanout_sentence(
    tokens: &[OwnedLexToken],
) -> Result<Option<Vec<EffectAst>>, CardTextError> {
    let Some((verb, verb_idx)) = find_verb(tokens) else {
        return Ok(None);
    };
    if verb != Verb::Get || verb_idx == 0 || verb_idx + 1 >= tokens.len() {
        return Ok(None);
    }

    let subject_tokens = &tokens[..verb_idx];
    if let Some((and_idx, end)) = find_token_word_sequence_span(subject_tokens, &["and", "each", "other"])
        .or_else(|| find_token_word_sequence_span(subject_tokens, &["and", "all", "other"]))
        && is_source_reference_words(&non_article_token_word_refs(&subject_tokens[..and_idx]))
    {
        let mut filter = parse_object_filter(&subject_tokens[end..], true)?;
        let source = crate::tag::CompilerReferenceTag::SourceObject;
        let mut has_name_reference = false;
        for constraint in &mut filter.tagged_constraints {
            if constraint.relation == TaggedOpbjectRelation::SameNameAsTagged
                && constraint.tag.as_str() == crate::tag::CompilerReferenceTag::It.as_str()
            {
                constraint.tag = source.bind().into();
                has_name_reference = true;
            }
        }
        if !has_name_reference { return Ok(None); }
        filter.other = true;
        filter.set_same_name_antecedent_surface(
            non_article_token_word_refs(&subject_tokens[..and_idx]).last()
                .and_then(|noun| ironsmith_core::SameNameAntecedentSurface::from_noun(noun)),
        );
        let collapsed = collapse_leading_signed_pt_modifier_tokens(&tokens[verb_idx + 1..]);
        let authored_modifier_len = if collapsed.is_some() { 2 } else { 1 };
        let modifiers = collapsed.unwrap_or_else(|| tokens[verb_idx + 1..].to_vec());
        let Some(modifier) = modifiers.first().and_then(OwnedLexToken::as_word) else { return Ok(None); };
        let (power, toughness) = parse_pt_modifier_values(modifier)?;
        // The verb and the authored modifier ("-3/-3", or "-" + "3/-3"
        // before collapsing).
        crate::word_claims::claim_tokens(
            tokens
                .get(verb_idx..(verb_idx + 1 + authored_modifier_len).min(tokens.len()))
                .unwrap_or_default(),
        );
        let (power, toughness, duration, condition) = super::for_each_helpers::parse_get_modifier_values_with_tail(
            &modifiers, power, toughness,
        )?;
        let effects = vec![
            EffectAst::subject_verb_pump(power.clone(), toughness.clone(), TargetAst::Source(None), duration.clone(), None),
            EffectAst::subject_verb_pump_all(filter, power, toughness, duration),
        ];
        // A trailing condition gates both pumps ("... get +1/+1 until end of
        // turn if you control a Wizard").
        return Ok(Some(match condition {
            Some(predicate) => vec![EffectAst::Conditionals(ConditionalEffectAst::TrailingIf {
                predicate,
                effects,
            })],
            None => effects,
        }));
    }
    let Some((and_idx, _and_end)) =
        find_token_word_sequence_span(subject_tokens, &["and", "all", "other"])
    else {
        return Ok(None);
    };
    if and_idx == 0 {
        return Ok(None);
    }

    let first_target_tokens = trim_commas(&subject_tokens[..and_idx]);
    if first_target_tokens.is_empty()
        || !fanout_words_contain_word(&first_target_tokens, TARGET_WORD)
    {
        return Ok(None);
    }
    let second_clause_tokens = trim_commas(&subject_tokens[and_idx + 3..]);
    if second_clause_tokens.is_empty() {
        return Ok(None);
    }
    let Some(filter) = parse_same_name_fanout_filter(&second_clause_tokens)? else {
        return Ok(None);
    };

    let modifier_tokens = &tokens[verb_idx + 1..];
    let collapsed_modifier_tokens = collapse_leading_signed_pt_modifier_tokens(modifier_tokens)
        .unwrap_or_else(|| modifier_tokens.to_vec());
    let modifier_word = collapsed_modifier_tokens
        .first()
        .and_then(OwnedLexToken::as_word)
        .ok_or_else(|| {
            CardTextError::ParseError(format!(
                "missing modifier in same-name gets clause (clause: '{}')",
                crate::lexer::token_word_refs(tokens).join(" ")
            ))
        })?;
    let (power, toughness) = parse_pt_modifier(modifier_word).map_err(|_| {
        CardTextError::ParseError(format!(
            "invalid power/toughness modifier in same-name gets clause (clause: '{}')",
            crate::lexer::token_word_refs(tokens).join(" ")
        ))
    })?;
    let first_target = parse_target_phrase(&first_target_tokens)?;
    // The tail after the modifier is read by the ordinary pump tail grammar:
    // a duration ("until end of turn", "this turn", "until your next turn",
    // none for the effect's default), a "for each" scaling, or a trailing
    // condition, so custom wordings are modelled rather than dropped.
    let (power, toughness, duration, condition) =
        super::for_each_helpers::parse_get_modifier_values_with_tail(
            &collapsed_modifier_tokens,
            Value::Fixed(power),
            Value::Fixed(toughness),
        )?;
    // The verb and the authored modifier ("-3/-3", or "-" + "3/-3").
    let authored_modifier_len =
        if collapse_leading_signed_pt_modifier_tokens(modifier_tokens).is_some() { 2 } else { 1 };
    crate::word_claims::claim_tokens(
        tokens
            .get(verb_idx..(verb_idx + 1 + authored_modifier_len).min(tokens.len()))
            .unwrap_or_default(),
    );

    let effects = vec![
        EffectAst::subject_verb_pump(
            power.clone(),
            toughness.clone(),
            first_target,
            duration.clone(),
            None,
        ),
        EffectAst::subject_verb_pump_all(filter, power, toughness, duration),
    ];
    Ok(Some(match condition {
        Some(predicate) => vec![EffectAst::Conditionals(ConditionalEffectAst::TrailingIf {
            predicate,
            effects,
        })],
        None => effects,
    }))
}

#[cfg(test)]
mod coordinated_target_tests {
    use super::*;
    use crate::cards::builders::LifeResourceActionAst;
    use crate::cards::builders::StatChangeActionAst;
    use crate::cards::builders::TurnEventPredicateAst;
    use crate::lexer::lex_line;
    use crate::model::ast::SubjectVerbRoleAst;

    #[test]
    fn prefixed_action_is_not_mistaken_for_damage_source() {
        let tokens = lex_line(
            "Remove all +1/+1 counters from this creature, and it deals that much damage to each creature and each player.",
            0,
        )
        .unwrap();

        assert!(
            parse_compound_damage_fanout_sentence(&tokens)
                .unwrap()
                .is_none(),
            "a preceding counter action is not the source of the damage fanout"
        );
    }

    #[test]
    fn paired_damage_head_can_refer_back_to_its_source() {
        let tokens = lex_line(
            "This creature deals 2 damage to any target and 3 damage to itself.",
            0,
        )
        .unwrap();
        let parsed = parse_compound_damage_fanout_sentence(&tokens)
            .unwrap()
            .expect("paired source-damage fanout");
        let debug = format!("{parsed:#?}");

        assert_eq!(parsed.len(), 1, "{debug}");
        assert_eq!(debug.matches("DealDamage").count(), 2, "{debug}");
        assert!(debug.contains("Source("), "{debug}");

        let changed = lex_line(
            "This creature deals 2 damage to any target and 3 damage to those creatures.",
            0,
        )
        .unwrap();
        assert!(
            parse_compound_damage_fanout_sentence(&changed)
                .unwrap()
                .is_none(),
            "an unbound plural reference must not acquire source semantics"
        );
    }

    #[test]
    fn removal_damage_fanout_shares_one_typed_removed_count() {
        let tokens = lex_line(
            "Remove all +1/+1 counters from this creature, and it deals that much damage to each creature and each player.",
            0,
        )
        .unwrap();
        let parsed = parse_remove_counters_then_shared_damage_fanout(&tokens)
            .unwrap()
            .expect("counter-removal damage chain");
        let debug = format!("{parsed:#?}");

        assert_eq!(parsed.len(), 3, "{debug}");
        assert_eq!(debug.matches("RemoveUpToAnyCounters").count(), 1, "{debug}");
        assert_eq!(
            debug.matches("PendingPriorEffectMetric").count(),
            2,
            "{debug}"
        );
        assert_eq!(debug.matches("Removed").count(), 2, "{debug}");
    }

    #[test]
    fn normalized_player_and_creature_fanout_recovers_shared_removed_count() {
        let counter_type = crate::object::CounterType::PlusOnePlusOne;
        let removal = EffectAst::subject_verb_remove_up_to_any_counters(
            Value::CountersOnSource(counter_type),
            TargetAst::Source(None),
            Some(counter_type),
            false,
        );
        let mut creature_filter = ObjectFilter::creature().in_zone(Zone::Battlefield);
        creature_filter.controller = Some(PlayerFilter::IteratedPlayer);
        let mut effects = vec![
            removal,
            EffectAst::ForEach(ForEachEffectAst::ForEachPlayer {
                effects: vec![
                    EffectAst::subject_verb_damage(
                        Value::EventValue(EventValueSpec::Amount),
                        TargetAst::Player(PlayerFilter::IteratedPlayer, None),
                    ),
                    EffectAst::subject_verb_damage_each(
                        Value::EventValue(EventValueSpec::Amount),
                        creature_filter,
                    ),
                ],
            }),
        ];

        assert!(bind_removed_counter_damage_fanout(&mut effects));
        let debug = format!("{effects:#?}");
        assert_eq!(
            debug.matches("PendingPriorEffectMetric").count(),
            2,
            "{debug}"
        );
        assert_eq!(debug.matches("Removed").count(), 2, "{debug}");
        assert!(
            !debug.contains("EventValue(\n                    Amount"),
            "{debug}"
        );
    }

    #[test]
    fn normalized_removed_count_recovery_rejects_a_non_damage_tail() {
        let counter_type = crate::object::CounterType::PlusOnePlusOne;
        let mut effects = vec![
            EffectAst::subject_verb_remove_up_to_any_counters(
                Value::CountersOnSource(counter_type),
                TargetAst::Source(None),
                Some(counter_type),
                false,
            ),
            EffectAst::subject_verb_damage(
                Value::EventValue(EventValueSpec::Amount),
                TargetAst::Player(PlayerFilter::IteratedPlayer, None),
            ),
            EffectAst::subject_verb(
                crate::cards::builders::SubjectVerbRoleAst::AffectedPlayer,
                crate::cards::builders::PlayerAst::You,
                SubjectVerbActionAst::LifeResources(LifeResourceActionAst::Draw {
                    count: Value::Fixed(1),
                }),
            ),
        ];

        assert!(!bind_removed_counter_damage_fanout(&mut effects));
        let debug = format!("{effects:#?}");
        assert!(!debug.contains("PendingPriorEffectMetric"), "{debug}");
    }

    #[test]
    fn leading_ability_ordinal_condition_owns_removal_and_both_damage_arms() {
        let tokens = lex_line(
            "If this is the third time this ability has resolved this turn, remove all +1/+1 counters from this creature, and it deals that much damage to each creature and each player.",
            0,
        )
        .unwrap();
        let parsed = super::super::parse_effect_sentence_lexed(&tokens)
            .expect("conditional counter-removal fanout");
        let debug = format!("{parsed:#?}");

        assert!(
            matches!(
                parsed.as_slice(),
                [EffectAst::Conditionals(ConditionalEffectAst::Conditional {
                    predicate: PredicateAst::TurnEvents(TurnEventPredicateAst::ThisAbilityResolvedThisTurnExactly(3)),
                    if_false,
                    ..
                })] if if_false.is_empty()
            ),
            "{debug}"
        );
        assert_eq!(debug.matches("RemoveUpToAnyCounters").count(), 1, "{debug}");
        assert_eq!(
            debug.matches("PendingPriorEffectMetric").count(),
            2,
            "{debug}"
        );
        assert_eq!(debug.matches("DealDamageEach").count(), 1, "{debug}");
        assert_eq!(debug.matches("ForEachPlayer").count(), 1, "{debug}");
    }

    #[test]
    fn punctuation_normalized_ordinal_fanout_keeps_removed_count_provenance() {
        let tokens = lex_line(
            "If this is the third time this ability has resolved this turn remove all +1/+1 counters from this creature and it deals that much damage to each creature and each player",
            0,
        )
        .unwrap();
        let parsed = super::super::parse_effect_sentence_lexed(&tokens)
            .expect("normalized conditional counter-removal fanout");
        let debug = format!("{parsed:#?}");

        assert!(
            matches!(
                parsed.as_slice(),
                [EffectAst::Conditionals(ConditionalEffectAst::Conditional {
                    predicate: PredicateAst::TurnEvents(TurnEventPredicateAst::ThisAbilityResolvedThisTurnExactly(3)),
                    if_false,
                    ..
                })] if if_false.is_empty()
            ),
            "{debug}"
        );
        assert_eq!(debug.matches("RemoveUpToAnyCounters").count(), 1, "{debug}");
        assert_eq!(
            debug.matches("PendingPriorEffectMetric").count(),
            2,
            "both normalized fanout arms must consume the removal outcome: {debug}"
        );
        assert_eq!(debug.matches("Removed").count(), 2, "{debug}");
    }

    #[test]
    fn searing_blaze_second_target_keeps_prior_recipient_controller_relation() {
        let tokens = lex_line(
            "This spell deals 1 damage to target player or planeswalker and 1 damage to target creature that player or that planeswalker's controller controls.",
            0,
        )
        .unwrap();
        let parsed = parse_compound_damage_fanout_sentence(&tokens)
            .unwrap()
            .expect("damage pair");
        let [EffectAst::Coordinated { effects, .. }] = parsed.as_slice() else {
            panic!("expected coordinated damage pair: {parsed:#?}");
        };
        let [
            _,
            EffectAst::SubjectVerb(SubjectVerbEffectAst {
                action: SubjectVerbActionAst::Damage(DamageActionAst::DealDamage { target, .. }),
                ..
            }),
        ] = effects.as_slice()
        else {
            panic!("expected two damage effects: {effects:#?}");
        };
        let TargetAst::Object(filter, _, _) = target else {
            panic!("expected creature target: {target:#?}");
        };
        assert_eq!(
            filter.controller,
            Some(PlayerFilter::TargetPlayerOrControllerOfTarget)
        );
    }

    #[test]
    fn paired_damage_carries_the_first_object_into_its_controller_recipient() {
        let tokens = lex_line(
            "This creature deals 3 damage to that creature and 3 damage to that creature's controller.",
            0,
        )
        .unwrap();
        let parsed = super::super::parse_effect_sentence_lexed(&tokens)
            .expect("paired object/controller damage should use the typed fanout route");
        let [EffectAst::Coordinated { effects, .. }] = parsed.as_slice() else {
            panic!("expected coordinated damage pair: {parsed:#?}");
        };
        let [
            _,
            EffectAst::SubjectVerb(SubjectVerbEffectAst {
                action: SubjectVerbActionAst::Damage(DamageActionAst::DealDamage { target, .. }),
                ..
            }),
        ] = effects.as_slice()
        else {
            panic!("expected two damage effects: {effects:#?}");
        };
        assert!(matches!(
            target,
            TargetAst::Player(PlayerFilter::ControllerOf(reference), None)
                if matches!(reference, crate::target::ObjectRef::Tagged(tag) if tag.as_str() == crate::tag::CompilerReferenceTag::It.as_str())
        ));

        let owner = lex_line(
            "This creature deals 3 damage to that creature and 3 damage to that creature's owner.",
            0,
        )
        .unwrap();
        assert!(
            parse_compound_damage_fanout_sentence(&owner)
                .unwrap()
                .is_none()
        );
    }

    #[test]
    fn leading_condition_keeps_a_terminal_instead_damage_pair_atomic() {
        let tokens = lex_line(
            "If you had a land enter the battlefield under your control this turn, this spell deals 3 damage to that player or planeswalker and 3 damage to that creature instead.",
            0,
        )
        .unwrap();
        let parsed = super::super::parse_effect_sentence_lexed(&tokens)
            .expect("conditional replacement damage pair");
        let debug = format!("{parsed:#?}");
        assert_eq!(debug.matches("DealDamage").count(), 2, "{debug}");
    }

    #[test]
    fn repeated_damage_keeps_opponent_chooser_on_second_target() {
        let tokens = lex_line(
            "This spell deals 7 damage to target creature you don't control and 7 damage to target creature of an opponent's choice you don't control.",
            0,
        )
        .unwrap();
        let parsed = parse_compound_damage_fanout_sentence(&tokens)
            .unwrap()
            .expect("damage pair");
        let [EffectAst::Coordinated { effects, .. }] = parsed.as_slice() else {
            panic!("expected coordinated damage pair: {parsed:#?}");
        };
        let [_, EffectAst::Sequence { effects: chosen }] = effects.as_slice() else {
            panic!("the second damage must retain its delegated choice: {effects:#?}");
        };
        let [
            EffectAst::TagAffected {
                effect: target_only,
                tag: chosen_tag,
            },
            EffectAst::SubjectVerb(damage),
        ] = chosen.as_slice()
        else {
            panic!("expected target declaration followed by damage: {chosen:#?}");
        };
        let EffectAst::SubjectVerb(target_only) = target_only.as_ref() else {
            panic!("expected tagged target declaration: {target_only:#?}");
        };
        assert_eq!(target_only.subject.role, SubjectVerbRoleAst::Chooser);
        assert_eq!(target_only.subject.player, PlayerAst::Opponent);
        assert!(matches!(
            target_only.action,
            SubjectVerbActionAst::TargetOnly {
                explicit_declaration: true,
                ..
            }
        ));
        assert!(matches!(
            &damage.action,
            SubjectVerbActionAst::Damage(DamageActionAst::DealDamage {
                target: TargetAst::Tagged(tag, _),
                amount: Value::Fixed(7),
                ..
            }) if tag == chosen_tag
        ));
    }

    #[test]
    fn shared_dynamic_damage_keeps_player_or_planeswalker_controller_fanout() {
        let tokens = lex_line(
            "This enchantment deals X damage to target player or planeswalker and each creature \
             that player or that planeswalker's controller controls, where X is twice the number \
             of age counters on this enchantment minus 2.",
            0,
        )
        .unwrap();
        let parsed = parse_compound_damage_fanout_sentence(&tokens)
            .unwrap()
            .expect("shared dynamic damage fanout");
        let [EffectAst::Coordinated { effects, .. }] = parsed.as_slice() else {
            panic!("expected coordinated damage fanout: {parsed:#?}");
        };
        let [
            _,
            EffectAst::SubjectVerb(SubjectVerbEffectAst {
                action: SubjectVerbActionAst::Damage(DamageActionAst::DealDamageEach { filter, .. }),
                ..
            }),
        ] = effects.as_slice()
        else {
            panic!("expected target damage plus creature fanout: {effects:#?}");
        };
        assert_eq!(
            filter.controller,
            Some(PlayerFilter::TargetPlayerOrControllerOfTarget)
        );
    }

    #[test]
    fn serial_target_modifiers_keep_all_targets_and_shared_next_turn_duration() {
        let tokens = lex_line(
            "Until your next turn, target creature an opponent controls gets -3/-0, up to one other target creature gets -2/-0, and up to one other target creature gets -1/-0.",
            0,
        )
        .unwrap();
        let parsed = parse_serial_target_pt_modifiers_sentence(&tokens)
            .unwrap()
            .expect("serial modifiers");
        assert!(
            super::super::parse_effect_sentences_lexed(&tokens).is_ok(),
            "the public sentence boundary must route the typed serial modifier shape"
        );
        let [
            EffectAst::Coordinated {
                effects,
                leading_duration: true,
                result_conjunction: false,
            },
        ] = parsed.as_slice()
        else {
            panic!("expected coordinated leading-duration modifiers: {parsed:#?}");
        };
        assert_eq!(effects.len(), 3);
        assert!(effects.iter().all(|effect| matches!(
            effect,
            EffectAst::SubjectVerb(SubjectVerbEffectAst {
                action: SubjectVerbActionAst::StatChanges(StatChangeActionAst::Pump {
                    duration: Until::YourNextTurn,
                    ..
                }),
                ..
            })
        )));
        assert!(effects.iter().all(|effect| {
            let EffectAst::SubjectVerb(SubjectVerbEffectAst {
                action: SubjectVerbActionAst::StatChanges(StatChangeActionAst::Pump { target, .. }),
                ..
            }) = effect
            else {
                return false;
            };
            crate::model::ast::choose_spec_for_target(target).is_target()
        }));
        let (_, choices) = crate::compile_support::compile_trigger_effects(None, &parsed)
            .expect("the typed serial targets should lower");
        assert_eq!(choices.len(), 3, "lowered choices: {choices:#?}");
        let (_, prepared) = crate::lowering_support::stage_triggered_effects_for_lowering(
            crate::cards::builders::TriggerSpec::ThisEntersBattlefield {
                origin_condition: None,
            },
            &parsed,
            crate::model::reference_state::ReferenceImports::default(),
        )
        .expect("the typed serial targets should prepare");
        let (lowered, _) =
            crate::compile_support::materialize_prepared_triggered_effects(&prepared)
                .expect("the prepared serial targets should materialize");
        assert_eq!(
            lowered.choices.len(),
            3,
            "prepared choices: {:#?}\nprogram: {:#?}",
            lowered.choices,
            lowered.effects
        );
        let [coordinated] = lowered.effects.flattened_default_effects() else {
            panic!(
                "expected one coordinated runtime effect: {:#?}",
                lowered.effects
            );
        };
        let coordinated = coordinated
            .downcast_ref::<crate::effects::SequenceEffect>()
            .expect("serial modifiers should retain their coordinated runtime surface");
        assert_eq!(
            coordinated.effects.len(),
            3,
            "all independently targeted modifiers must remain executable: {coordinated:#?}"
        );
    }

    #[test]
    fn serial_target_modifiers_recover_a_normalized_trailing_duration() {
        let tokens = lex_line(
            "Target creature an opponent controls gets -3/-0, up to one other target creature gets -2/-0, and up to one other target creature gets -1/-0 until your next turn.",
            0,
        )
        .unwrap();
        let parsed = parse_serial_target_pt_modifiers_sentence(&tokens)
            .unwrap()
            .expect("serial modifiers");
        let [EffectAst::Coordinated { effects, .. }] = parsed.as_slice() else {
            panic!("expected coordinated modifiers: {parsed:#?}");
        };
        assert_eq!(effects.len(), 3);
    }

    #[test]
    fn serial_target_modifiers_support_end_of_turn_surface() {
        let tokens = lex_line(
            "Until end of turn, target creature gets +3/+3, up to one other target creature gets +2/+2, and up to one other target creature gets +1/+1.",
            0,
        )
        .unwrap();
        let parsed = parse_serial_target_pt_modifiers_sentence(&tokens)
            .unwrap()
            .expect("serial end-of-turn modifiers");
        let [EffectAst::Coordinated { effects, .. }] = parsed.as_slice() else {
            panic!("expected coordinated modifiers: {parsed:#?}");
        };
        assert_eq!(effects.len(), 3);
        assert!(super::super::parse_effect_sentences_lexed(&tokens).is_ok());
    }
}
