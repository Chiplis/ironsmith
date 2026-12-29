//! Readings shard 2 of 4, in rank order.

use super::super::*;
use super::Clause;
use crate::cards::builders::ConditionalEffectAst;
use crate::cards::builders::ForEachEffectAst;
use crate::cards::builders::LifeResourceActionAst;

pub(super) fn read_leading_may_additional_land_plays(
    input: &Clause<'_>,
) -> Result<Option<EffectAst>, CardTextError> {
    let tokens = input.tokens;
    let restriction_duration_shape = if find_negation_span(tokens).is_some() {
        effect_grammar::parse_search_restriction_duration_shape_lexed(tokens)?
    } else {
        None
    };
    let (
        _restriction_duration,
        _restriction_clause_tokens,
        _restriction_duration_surface,
        _has_restriction_duration,
    ) = match restriction_duration_shape {
        Some(shape) => {
            let surface = if shape.duration == Until::EndOfTurn
                && shape.placement == effect_grammar::SearchRestrictionDurationPlacement::Prefix
            {
                crate::effect::RestrictionDurationSurface::LeadingUntilEndOfTurn
            } else {
                crate::effect::RestrictionDurationSurface::Default
            };
            (shape.duration, shape.remainder, surface, true)
        }
        None => (
            Until::Forever,
            tokens.to_vec(),
            crate::effect::RestrictionDurationSurface::Default,
            false,
        ),
    };
    // In permission text such as "You may play an additional land this
    // turn", "may" describes the granted game-rule permission. It is not
    // an optional resolution action and therefore must not become a
    // MayEffect decision at resolution time.
    if let Some((another, effect_tokens)) = clause_grammar::parse_chosen_player_may_shape(tokens)
    {
        let mut effects = parse_effect_chain_with_subject_verb_primitives(effect_tokens)?;
        for effect in &mut effects {
            bind_implicit_player_context(effect, PlayerAst::That);
        }
        let filter = if another {
            PlayerFilter::NotYou
        } else {
            PlayerFilter::Any
        };
        return Ok(Some(EffectAst::Sequence {
            effects: vec![
                EffectAst::subject_verb_choose_player(
                    PlayerAst::You,
                    filter,
                    crate::tag::CompilerReferenceTag::It.bind(),
                    false,
                    0,
                ),
                EffectAst::Permissions(PermissionEffectAst::MayByPlayer {
                    player: PlayerAst::That,
                    effects,
                }),
            ],
        }));
    }
    if let Some(shape) = clause_grammar::parse_leading_may_shape(tokens) {
        if let Some(mut permission) = parse_additional_land_plays_clause(shape.effect_tokens)? {
            if let clause_grammar::LeadingMayActorShape::Player(player) = shape.actor {
                bind_implicit_player_context(&mut permission, player);
            }
            return Ok(Some(permission));
        }
        // "that creature's controller may have it deal damage ... to any
        // target of their choice" (Pandemonium): the deciding player also
        // chooses the target. Declare the target with that player as its
        // chooser ahead of the optional action, which then reuses it.
        let mut delegated_target_declaration = None;
        let mut effect_tokens = crate::util::trim_edge_punctuation_tokens(shape.effect_tokens);
        if let clause_grammar::LeadingMayActorShape::Player(player) = shape.actor
            && !matches!(player, PlayerAst::You | PlayerAst::Implicit)
        {
            let words = crate::lexer::parser_token_word_refs(effect_tokens);
            if crate::word_primitives::parse_sequence_suffix(&words, &["of", "their", "choice"])
                && effect_tokens.len() > 3
            {
                let stripped = &effect_tokens[..effect_tokens.len() - 3];
                // "put ... on target ... of their choice" delegates the
                // target in the same way as "deal ... to target ...".
                if let Some(to_idx) = stripped.iter().rposition(|token| {
                    token.matches_word("to") || token.matches_word("on")
                })
                    && stripped[to_idx + 1..]
                        .iter()
                        .any(|token| token.matches_word("target"))
                    && let Ok(target) = parse_target_phrase(&stripped[to_idx + 1..])
                {
                    delegated_target_declaration = Some(EffectAst::subject_verb(
                        crate::cards::builders::SubjectVerbRoleAst::Chooser,
                        player,
                        crate::cards::builders::SubjectVerbActionAst::TargetOnly {
                            target,
                            explicit_declaration: false,
                        },
                    ));
                    effect_tokens = stripped;
                }
            }
        }
        // "that creature's controller may have target creature of their
        // choice get -3/-3 until end of turn" (Death Match): the same
        // delegated declaration when the choice phrase closes the object of
        // "have" rather than the clause (the shape already dropped "have").
        let mut without_choice = Vec::new();
        if delegated_target_declaration.is_none()
            && let clause_grammar::LeadingMayActorShape::Player(player) = shape.actor
            && !matches!(player, PlayerAst::You | PlayerAst::Implicit)
            && effect_tokens.first().is_some_and(|token| token.is_word("target"))
            && let Some(choice_idx) = effect_tokens.windows(3).position(|window| {
                window[0].matches_word("of") && window[1].matches_word("their") && window[2].matches_word("choice")
            })
            && choice_idx > 1
            && choice_idx + 3 < effect_tokens.len()
            && let Ok(target) = parse_target_phrase(&effect_tokens[..choice_idx])
        {
            crate::word_claims::claim_tokens(&effect_tokens[choice_idx..choice_idx + 3]);
            delegated_target_declaration = Some(EffectAst::subject_verb(
                crate::cards::builders::SubjectVerbRoleAst::Chooser,
                player,
                crate::cards::builders::SubjectVerbActionAst::TargetOnly {
                    target,
                    explicit_declaration: false,
                },
            ));
            without_choice.extend_from_slice(&effect_tokens[..choice_idx]);
            without_choice.extend_from_slice(&effect_tokens[choice_idx + 3..]);
            effect_tokens = without_choice.as_slice();
        }
        let mut effects = parse_effect_chain_with_subject_verb_primitives(effect_tokens)?;
        if let Some(declaration) = delegated_target_declaration {
            effects.insert(0, declaration);
        }
        return Ok(Some(match shape.actor {
            clause_grammar::LeadingMayActorShape::Player(player) => {
                for effect in &mut effects {
                    bind_implicit_player_context(effect, player);
                }
                EffectAst::Permissions(PermissionEffectAst::MayByPlayer { player, effects })
            }
            clause_grammar::LeadingMayActorShape::Implicit => {
                EffectAst::Permissions(PermissionEffectAst::May { effects })
            }
        }));
    }
    Ok(None)
}
pub(super) fn read_tagged_plural_pump(
    input: &Clause<'_>,
) -> Result<Option<EffectAst>, CardTextError> {
    let tokens = input.tokens;
    let restriction_duration_shape = if find_negation_span(tokens).is_some() {
        effect_grammar::parse_search_restriction_duration_shape_lexed(tokens)?
    } else {
        None
    };
    let (
        _restriction_duration,
        _restriction_clause_tokens,
        _restriction_duration_surface,
        _has_restriction_duration,
    ) = match restriction_duration_shape {
        Some(shape) => {
            let surface = if shape.duration == Until::EndOfTurn
                && shape.placement == effect_grammar::SearchRestrictionDurationPlacement::Prefix
            {
                crate::effect::RestrictionDurationSurface::LeadingUntilEndOfTurn
            } else {
                crate::effect::RestrictionDurationSurface::Default
            };
            (shape.duration, shape.remainder, surface, true)
        }
        None => (
            Until::Forever,
            tokens.to_vec(),
            crate::effect::RestrictionDurationSurface::Default,
            false,
        ),
    };
    if let Some(shape) = clause_grammar::parse_tagged_plural_pump_shape(tokens)
        && let Some(effect) =
            parse_get_pump_clause(shape.subject_tokens, shape.modifier_tokens, tokens)?
    {
        return Ok(Some(effect));
    }
    Ok(None)
}
pub(super) fn read_for_each_prevent_damage(
    input: &Clause<'_>,
) -> Result<Option<EffectAst>, CardTextError> {
    let tokens = input.tokens;
    let restriction_duration_shape = if find_negation_span(tokens).is_some() {
        effect_grammar::parse_search_restriction_duration_shape_lexed(tokens)?
    } else {
        None
    };
    let (
        _restriction_duration,
        _restriction_clause_tokens,
        _restriction_duration_surface,
        _has_restriction_duration,
    ) = match restriction_duration_shape {
        Some(shape) => {
            let surface = if shape.duration == Until::EndOfTurn
                && shape.placement == effect_grammar::SearchRestrictionDurationPlacement::Prefix
            {
                crate::effect::RestrictionDurationSurface::LeadingUntilEndOfTurn
            } else {
                crate::effect::RestrictionDurationSurface::Default
            };
            (shape.duration, shape.remainder, surface, true)
        }
        None => (
            Until::Forever,
            tokens.to_vec(),
            crate::effect::RestrictionDurationSurface::Default,
            false,
        ),
    };
    if let Some(effect) = parse_for_each_prevent_damage_clause(tokens)? {
        return Ok(Some(effect));
    }
    Ok(None)
}
pub(super) fn read_for_each_counter_group_removed_this_way(
    input: &Clause<'_>,
) -> Result<Option<EffectAst>, CardTextError> {
    let tokens = input.tokens;
    let restriction_duration_shape = if find_negation_span(tokens).is_some() {
        effect_grammar::parse_search_restriction_duration_shape_lexed(tokens)?
    } else {
        None
    };
    let (
        _restriction_duration,
        _restriction_clause_tokens,
        _restriction_duration_surface,
        _has_restriction_duration,
    ) = match restriction_duration_shape {
        Some(shape) => {
            let surface = if shape.duration == Until::EndOfTurn
                && shape.placement == effect_grammar::SearchRestrictionDurationPlacement::Prefix
            {
                crate::effect::RestrictionDurationSurface::LeadingUntilEndOfTurn
            } else {
                crate::effect::RestrictionDurationSurface::Default
            };
            (shape.duration, shape.remainder, surface, true)
        }
        None => (
            Until::Forever,
            tokens.to_vec(),
            crate::effect::RestrictionDurationSurface::Default,
            false,
        ),
    };
    if let Some(effect) = parse_for_each_counter_group_removed_this_way_clause(tokens)? {
        return Ok(Some(effect));
    }
    Ok(None)
}
pub(super) fn read_turn_face_down(
    input: &Clause<'_>,
) -> Result<Option<EffectAst>, CardTextError> {
    let Some(shape) = clause_grammar::parse_turn_face_down_shape(input.tokens) else {
        return Ok(None);
    };
    Ok(Some(EffectAst::subject_verb(
        SubjectVerbRoleAst::Actor,
        PlayerAst::You,
        SubjectVerbActionAst::PermanentState(PermanentStateActionAst::TurnFaceDown {
            target: parse_target_phrase(shape.target_tokens)?,
        }),
    )))
}

pub(super) fn read_turn_target_face_up(
    input: &Clause<'_>,
) -> Result<Option<EffectAst>, CardTextError> {
    let tokens = input.tokens;
    let restriction_duration_shape = if find_negation_span(tokens).is_some() {
        effect_grammar::parse_search_restriction_duration_shape_lexed(tokens)?
    } else {
        None
    };
    let (
        _restriction_duration,
        _restriction_clause_tokens,
        _restriction_duration_surface,
        _has_restriction_duration,
    ) = match restriction_duration_shape {
        Some(shape) => {
            let surface = if shape.duration == Until::EndOfTurn
                && shape.placement == effect_grammar::SearchRestrictionDurationPlacement::Prefix
            {
                crate::effect::RestrictionDurationSurface::LeadingUntilEndOfTurn
            } else {
                crate::effect::RestrictionDurationSurface::Default
            };
            (shape.duration, shape.remainder, surface, true)
        }
        None => (
            Until::Forever,
            tokens.to_vec(),
            crate::effect::RestrictionDurationSurface::Default,
            false,
        ),
    };
    if let Some(shape) = clause_grammar::parse_turn_target_face_up_shape(tokens) {
        return Ok(Some(EffectAst::subject_verb(
            SubjectVerbRoleAst::Actor,
            PlayerAst::You,
            SubjectVerbActionAst::PermanentState(PermanentStateActionAst::TurnFaceUp {
                target: parse_target_phrase(shape.target_tokens)?,
            }),
        )));
    }
    Ok(None)
}
pub(super) fn read_direct_clause_shape(
    input: &Clause<'_>,
) -> Result<Option<EffectAst>, CardTextError> {
    let tokens = input.tokens;
    let restriction_duration_shape = if find_negation_span(tokens).is_some() {
        effect_grammar::parse_search_restriction_duration_shape_lexed(tokens)?
    } else {
        None
    };
    let (
        _restriction_duration,
        _restriction_clause_tokens,
        _restriction_duration_surface,
        _has_restriction_duration,
    ) = match restriction_duration_shape {
        Some(shape) => {
            let surface = if shape.duration == Until::EndOfTurn
                && shape.placement == effect_grammar::SearchRestrictionDurationPlacement::Prefix
            {
                crate::effect::RestrictionDurationSurface::LeadingUntilEndOfTurn
            } else {
                crate::effect::RestrictionDurationSurface::Default
            };
            (shape.duration, shape.remainder, surface, true)
        }
        None => (
            Until::Forever,
            tokens.to_vec(),
            crate::effect::RestrictionDurationSurface::Default,
            false,
        ),
    };
    if let Some(shape) = clause_grammar::parse_direct_clause_shape(tokens) {
        return Ok(Some(lower_direct_clause_shape(shape, tokens)));
    }
    Ok(None)
}
pub(super) fn read_shared_ability_gain(
    input: &Clause<'_>,
) -> Result<Option<EffectAst>, CardTextError> {
    let tokens = input.tokens;
    let restriction_duration_shape = if find_negation_span(tokens).is_some() {
        effect_grammar::parse_search_restriction_duration_shape_lexed(tokens)?
    } else {
        None
    };
    let (
        _restriction_duration,
        _restriction_clause_tokens,
        _restriction_duration_surface,
        _has_restriction_duration,
    ) = match restriction_duration_shape {
        Some(shape) => {
            let surface = if shape.duration == Until::EndOfTurn
                && shape.placement == effect_grammar::SearchRestrictionDurationPlacement::Prefix
            {
                crate::effect::RestrictionDurationSurface::LeadingUntilEndOfTurn
            } else {
                crate::effect::RestrictionDurationSurface::Default
            };
            (shape.duration, shape.remainder, surface, true)
        }
        None => (
            Until::Forever,
            tokens.to_vec(),
            crate::effect::RestrictionDurationSurface::Default,
            false,
        ),
    };
    if let Some(shape) = clause_grammar::parse_shared_ability_gain_shape(tokens) {
        return Ok(Some(EffectAst::subject_verb_grant_abilities_to_target(
            TargetAst::Tagged(
                crate::tag::CompilerReferenceTag::It.bind(),
                Some(crate::cards::builders::TextSpan::synthetic()),
            ),
            shape
                .abilities
                .into_iter()
                .map(GrantedAbilityAst::from)
                .collect(),
            Until::Forever,
        )));
    }
    Ok(None)
}
pub(super) fn read_take_extra_turn(input: &Clause<'_>) -> Result<Option<EffectAst>, CardTextError> {
    let tokens = input.tokens;
    let restriction_duration_shape = if find_negation_span(tokens).is_some() {
        effect_grammar::parse_search_restriction_duration_shape_lexed(tokens)?
    } else {
        None
    };
    let (
        _restriction_duration,
        _restriction_clause_tokens,
        _restriction_duration_surface,
        _has_restriction_duration,
    ) = match restriction_duration_shape {
        Some(shape) => {
            let surface = if shape.duration == Until::EndOfTurn
                && shape.placement == effect_grammar::SearchRestrictionDurationPlacement::Prefix
            {
                crate::effect::RestrictionDurationSurface::LeadingUntilEndOfTurn
            } else {
                crate::effect::RestrictionDurationSurface::Default
            };
            (shape.duration, shape.remainder, surface, true)
        }
        None => (
            Until::Forever,
            tokens.to_vec(),
            crate::effect::RestrictionDurationSurface::Default,
            false,
        ),
    };
    if let Some(effect) = parse_take_extra_turn_sentence(tokens)? {
        return Ok(Some(effect));
    }
    Ok(None)
}
pub(super) fn read_additional_phase(
    input: &Clause<'_>,
) -> Result<Option<EffectAst>, CardTextError> {
    let tokens = input.tokens;
    let restriction_duration_shape = if find_negation_span(tokens).is_some() {
        effect_grammar::parse_search_restriction_duration_shape_lexed(tokens)?
    } else {
        None
    };
    let (
        _restriction_duration,
        _restriction_clause_tokens,
        _restriction_duration_surface,
        _has_restriction_duration,
    ) = match restriction_duration_shape {
        Some(shape) => {
            let surface = if shape.duration == Until::EndOfTurn
                && shape.placement == effect_grammar::SearchRestrictionDurationPlacement::Prefix
            {
                crate::effect::RestrictionDurationSurface::LeadingUntilEndOfTurn
            } else {
                crate::effect::RestrictionDurationSurface::Default
            };
            (shape.duration, shape.remainder, surface, true)
        }
        None => (
            Until::Forever,
            tokens.to_vec(),
            crate::effect::RestrictionDurationSurface::Default,
            false,
        ),
    };
    if let Some(effect) = parse_additional_phase_sentence(tokens) {
        return Ok(Some(effect));
    }
    Ok(None)
}
pub(super) fn read_mana_replacement_clause(
    input: &Clause<'_>,
) -> Result<Option<EffectAst>, CardTextError> {
    let tokens = input.tokens;
    let restriction_duration_shape = if find_negation_span(tokens).is_some() {
        effect_grammar::parse_search_restriction_duration_shape_lexed(tokens)?
    } else {
        None
    };
    let (
        _restriction_duration,
        _restriction_clause_tokens,
        _restriction_duration_surface,
        _has_restriction_duration,
    ) = match restriction_duration_shape {
        Some(shape) => {
            let surface = if shape.duration == Until::EndOfTurn
                && shape.placement == effect_grammar::SearchRestrictionDurationPlacement::Prefix
            {
                crate::effect::RestrictionDurationSurface::LeadingUntilEndOfTurn
            } else {
                crate::effect::RestrictionDurationSurface::Default
            };
            (shape.duration, shape.remainder, surface, true)
        }
        None => (
            Until::Forever,
            tokens.to_vec(),
            crate::effect::RestrictionDurationSurface::Default,
            false,
        ),
    };
    if let Some(spec) = parse_mana_replacement_clause_spec_lexed(tokens) {
        return Ok(Some(EffectAst::subject_verb_register_mana_replacement(
            ObjectFilter::land().you_control(),
            vec![spec.replacement_mana],
            crate::effects::ReplacementApplyMode::UntilEndOfTurn,
        )));
    }
    Ok(None)
}
pub(super) fn read_for_each_card_payment(
    input: &Clause<'_>,
) -> Result<Option<EffectAst>, CardTextError> {
    let tokens = input.tokens;
    let restriction_duration_shape = if find_negation_span(tokens).is_some() {
        effect_grammar::parse_search_restriction_duration_shape_lexed(tokens)?
    } else {
        None
    };
    let (
        _restriction_duration,
        _restriction_clause_tokens,
        _restriction_duration_surface,
        _has_restriction_duration,
    ) = match restriction_duration_shape {
        Some(shape) => {
            let surface = if shape.duration == Until::EndOfTurn
                && shape.placement == effect_grammar::SearchRestrictionDurationPlacement::Prefix
            {
                crate::effect::RestrictionDurationSurface::LeadingUntilEndOfTurn
            } else {
                crate::effect::RestrictionDurationSurface::Default
            };
            (shape.duration, shape.remainder, surface, true)
        }
        None => (
            Until::Forever,
            tokens.to_vec(),
            crate::effect::RestrictionDurationSurface::Default,
            false,
        ),
    };
    if let Some(shape) = clause_grammar::parse_for_each_card_payment_shape(tokens) {
        let mut filter = ObjectFilter::default();
        filter
            .tagged_constraints
            .push(crate::target::TaggedObjectConstraint {
                tag: (crate::tag::CompilerReferenceTag::It.bind()).into(),
                relation: crate::target::TaggedOpbjectRelation::IsTaggedObject,
            });
        return Ok(Some(EffectAst::ForEach(ForEachEffectAst::ForEachObject {
            filter,
            effects: vec![EffectAst::Conditionals(
                ConditionalEffectAst::UnlessAction {
                    effects: vec![EffectAst::subject_verb_move_to_zone(
                        TargetAst::Tagged(
                            crate::tag::CompilerReferenceTag::It.bind(),
                            span_from_tokens(tokens),
                        ),
                        crate::zone::Zone::Library,
                        true,
                        ReturnControllerAst::Preserve,
                        false,
                        None,
                    )],
                    alternative: vec![EffectAst::subject_verb(
                        SubjectVerbRoleAst::AffectedPlayer,
                        PlayerAst::You,
                        SubjectVerbActionAst::LifeResources(LifeResourceActionAst::LoseLife {
                            amount: Value::Fixed(shape.life_amount as i32),
                        }),
                    )],
                    player: PlayerAst::You,
                },
            )],
        })));
    }
    Ok(None)
}
pub(super) fn read_opponent_return_choice(
    input: &Clause<'_>,
) -> Result<Option<EffectAst>, CardTextError> {
    let tokens = input.tokens;
    let restriction_duration_shape = if find_negation_span(tokens).is_some() {
        effect_grammar::parse_search_restriction_duration_shape_lexed(tokens)?
    } else {
        None
    };
    let (
        _restriction_duration,
        _restriction_clause_tokens,
        _restriction_duration_surface,
        _has_restriction_duration,
    ) = match restriction_duration_shape {
        Some(shape) => {
            let surface = if shape.duration == Until::EndOfTurn
                && shape.placement == effect_grammar::SearchRestrictionDurationPlacement::Prefix
            {
                crate::effect::RestrictionDurationSurface::LeadingUntilEndOfTurn
            } else {
                crate::effect::RestrictionDurationSurface::Default
            };
            (shape.duration, shape.remainder, surface, true)
        }
        None => (
            Until::Forever,
            tokens.to_vec(),
            crate::effect::RestrictionDurationSurface::Default,
            false,
        ),
    };
    if let Some(shape) = clause_grammar::parse_opponent_return_choice_shape(tokens) {
        let target = parse_target_phrase(shape.target_tokens)?;
        return Ok(Some(EffectAst::ForEach(
            ForEachEffectAst::ForEachOpponent {
                effects: vec![
                    EffectAst::subject_verb_target_only(target),
                    EffectAst::Conditionals(ConditionalEffectAst::UnlessAction {
                        effects: vec![EffectAst::subject_verb_return_to_hand(
                            TargetAst::Tagged(crate::tag::CompilerReferenceTag::It.bind(), None),
                            false,
                        )],
                        alternative: vec![EffectAst::subject_verb(
                            SubjectVerbRoleAst::AffectedPlayer,
                            PlayerAst::You,
                            SubjectVerbActionAst::LifeResources(LifeResourceActionAst::Draw {
                                count: Value::Fixed(1),
                            }),
                        )],
                        player: PlayerAst::ItsController,
                    }),
                ],
            },
        )));
    }
    Ok(None)
}
pub(super) fn read_delayed_next_step_unless_pays(
    input: &Clause<'_>,
) -> Result<Option<EffectAst>, CardTextError> {
    let tokens = input.tokens;
    let restriction_duration_shape = if find_negation_span(tokens).is_some() {
        effect_grammar::parse_search_restriction_duration_shape_lexed(tokens)?
    } else {
        None
    };
    let (
        _restriction_duration,
        _restriction_clause_tokens,
        _restriction_duration_surface,
        _has_restriction_duration,
    ) = match restriction_duration_shape {
        Some(shape) => {
            let surface = if shape.duration == Until::EndOfTurn
                && shape.placement == effect_grammar::SearchRestrictionDurationPlacement::Prefix
            {
                crate::effect::RestrictionDurationSurface::LeadingUntilEndOfTurn
            } else {
                crate::effect::RestrictionDurationSurface::Default
            };
            (shape.duration, shape.remainder, surface, true)
        }
        None => (
            Until::Forever,
            tokens.to_vec(),
            crate::effect::RestrictionDurationSurface::Default,
            false,
        ),
    };
    if let Some(effects) =
        parse_sentence_delayed_next_step_unless_pays(SubjectVerbPrimitiveClause::new(tokens))?
    {
        return Ok(Some(match effects.as_slice() {
            [effect] => effect.clone(),
            _ => EffectAst::Sequence { effects },
        }));
    }
    Ok(None)
}
pub(super) fn read_each_opponent_exiles_card_from_their_hand_or_permanent_they_control(
    input: &Clause<'_>,
) -> Result<Option<EffectAst>, CardTextError> {
    let tokens = input.tokens;
    let restriction_duration_shape = if find_negation_span(tokens).is_some() {
        effect_grammar::parse_search_restriction_duration_shape_lexed(tokens)?
    } else {
        None
    };
    let (
        _restriction_duration,
        _restriction_clause_tokens,
        _restriction_duration_surface,
        _has_restriction_duration,
    ) = match restriction_duration_shape {
        Some(shape) => {
            let surface = if shape.duration == Until::EndOfTurn
                && shape.placement == effect_grammar::SearchRestrictionDurationPlacement::Prefix
            {
                crate::effect::RestrictionDurationSurface::LeadingUntilEndOfTurn
            } else {
                crate::effect::RestrictionDurationSurface::Default
            };
            (shape.duration, shape.remainder, surface, true)
        }
        None => (
            Until::Forever,
            tokens.to_vec(),
            crate::effect::RestrictionDurationSurface::Default,
            false,
        ),
    };
    if let Some(effect) =
        parse_each_opponent_exiles_card_from_their_hand_or_permanent_they_control(tokens)
    {
        return Ok(Some(effect));
    }
    Ok(None)
}
pub(super) fn read_clause_primitives(
    input: &Clause<'_>,
) -> Result<Option<EffectAst>, CardTextError> {
    let tokens = input.tokens;
    let restriction_duration_shape = if find_negation_span(tokens).is_some() {
        effect_grammar::parse_search_restriction_duration_shape_lexed(tokens)?
    } else {
        None
    };
    let (
        _restriction_duration,
        _restriction_clause_tokens,
        _restriction_duration_surface,
        _has_restriction_duration,
    ) = match restriction_duration_shape {
        Some(shape) => {
            let surface = if shape.duration == Until::EndOfTurn
                && shape.placement == effect_grammar::SearchRestrictionDurationPlacement::Prefix
            {
                crate::effect::RestrictionDurationSurface::LeadingUntilEndOfTurn
            } else {
                crate::effect::RestrictionDurationSurface::Default
            };
            (shape.duration, shape.remainder, surface, true)
        }
        None => (
            Until::Forever,
            tokens.to_vec(),
            crate::effect::RestrictionDurationSurface::Default,
            false,
        ),
    };
    if let Some(effect) = run_clause_primitives(tokens)? {
        return Ok(Some(effect));
    }
    Ok(None)
}
pub(super) fn read_unless_clause(input: &Clause<'_>) -> Result<Option<EffectAst>, CardTextError> {
    let tokens = input.tokens;
    let clause = SubjectVerbPrimitiveClause::new(tokens);
    let restriction_duration_shape = if find_negation_span(tokens).is_some() {
        effect_grammar::parse_search_restriction_duration_shape_lexed(tokens)?
    } else {
        None
    };
    let (
        _restriction_duration,
        _restriction_clause_tokens,
        _restriction_duration_surface,
        _has_restriction_duration,
    ) = match restriction_duration_shape {
        Some(shape) => {
            let surface = if shape.duration == Until::EndOfTurn
                && shape.placement == effect_grammar::SearchRestrictionDurationPlacement::Prefix
            {
                crate::effect::RestrictionDurationSurface::LeadingUntilEndOfTurn
            } else {
                crate::effect::RestrictionDurationSurface::Default
            };
            (shape.duration, shape.remainder, surface, true)
        }
        None => (
            Until::Forever,
            tokens.to_vec(),
            crate::effect::RestrictionDurationSurface::Default,
            false,
        ),
    };
    if let Some(unless_idx) = find_unquoted_token_word(clause, "unless") {
        let main_tokens = trim_commas(&tokens[..unless_idx]);
        if !main_tokens.is_empty()
            && let Ok(main_effect) = parse_effect_clause(&main_tokens)
            && let Some(unless_effect) = try_build_unless(vec![main_effect], clause, unless_idx)?
        {
            return Ok(Some(unless_effect));
        }
    }
    Ok(None)
}
pub(super) fn read_has_base_power(input: &Clause<'_>) -> Result<Option<EffectAst>, CardTextError> {
    let tokens = input.tokens;
    let restriction_duration_shape = if find_negation_span(tokens).is_some() {
        effect_grammar::parse_search_restriction_duration_shape_lexed(tokens)?
    } else {
        None
    };
    let (
        _restriction_duration,
        _restriction_clause_tokens,
        _restriction_duration_surface,
        _has_restriction_duration,
    ) = match restriction_duration_shape {
        Some(shape) => {
            let surface = if shape.duration == Until::EndOfTurn
                && shape.placement == effect_grammar::SearchRestrictionDurationPlacement::Prefix
            {
                crate::effect::RestrictionDurationSurface::LeadingUntilEndOfTurn
            } else {
                crate::effect::RestrictionDurationSurface::Default
            };
            (shape.duration, shape.remainder, surface, true)
        }
        None => (
            Until::Forever,
            tokens.to_vec(),
            crate::effect::RestrictionDurationSurface::Default,
            false,
        ),
    };
    if let Some(effect) = parse_has_base_power_clause(tokens)? {
        return Ok(Some(effect));
    }
    Ok(None)
}
pub(super) fn read_has_base_power_toughness(
    input: &Clause<'_>,
) -> Result<Option<EffectAst>, CardTextError> {
    let tokens = input.tokens;
    let restriction_duration_shape = if find_negation_span(tokens).is_some() {
        effect_grammar::parse_search_restriction_duration_shape_lexed(tokens)?
    } else {
        None
    };
    let (
        _restriction_duration,
        _restriction_clause_tokens,
        _restriction_duration_surface,
        _has_restriction_duration,
    ) = match restriction_duration_shape {
        Some(shape) => {
            let surface = if shape.duration == Until::EndOfTurn
                && shape.placement == effect_grammar::SearchRestrictionDurationPlacement::Prefix
            {
                crate::effect::RestrictionDurationSurface::LeadingUntilEndOfTurn
            } else {
                crate::effect::RestrictionDurationSurface::Default
            };
            (shape.duration, shape.remainder, surface, true)
        }
        None => (
            Until::Forever,
            tokens.to_vec(),
            crate::effect::RestrictionDurationSurface::Default,
            false,
        ),
    };
    if let Some(effect) = parse_has_base_power_toughness_clause(tokens)? {
        return Ok(Some(effect));
    }
    Ok(None)
}
pub(super) fn read_passive_sacrifice_by_controller(
    input: &Clause<'_>,
) -> Result<Option<EffectAst>, CardTextError> {
    let tokens = input.tokens;
    let restriction_duration_shape = if find_negation_span(tokens).is_some() {
        effect_grammar::parse_search_restriction_duration_shape_lexed(tokens)?
    } else {
        None
    };
    let (
        _restriction_duration,
        _restriction_clause_tokens,
        _restriction_duration_surface,
        _has_restriction_duration,
    ) = match restriction_duration_shape {
        Some(shape) => {
            let surface = if shape.duration == Until::EndOfTurn
                && shape.placement == effect_grammar::SearchRestrictionDurationPlacement::Prefix
            {
                crate::effect::RestrictionDurationSurface::LeadingUntilEndOfTurn
            } else {
                crate::effect::RestrictionDurationSurface::Default
            };
            (shape.duration, shape.remainder, surface, true)
        }
        None => (
            Until::Forever,
            tokens.to_vec(),
            crate::effect::RestrictionDurationSurface::Default,
            false,
        ),
    };
    if let Some(effect) = parse_passive_sacrifice_by_controller_clause(tokens)? {
        return Ok(Some(effect));
    }
    Ok(None)
}
pub(super) fn read_copular_base_pt_animation(
    input: &Clause<'_>,
) -> Result<Option<EffectAst>, CardTextError> {
    let tokens = input.tokens;
    let restriction_duration_shape = if find_negation_span(tokens).is_some() {
        effect_grammar::parse_search_restriction_duration_shape_lexed(tokens)?
    } else {
        None
    };
    let (
        _restriction_duration,
        _restriction_clause_tokens,
        _restriction_duration_surface,
        _has_restriction_duration,
    ) = match restriction_duration_shape {
        Some(shape) => {
            let surface = if shape.duration == Until::EndOfTurn
                && shape.placement == effect_grammar::SearchRestrictionDurationPlacement::Prefix
            {
                crate::effect::RestrictionDurationSurface::LeadingUntilEndOfTurn
            } else {
                crate::effect::RestrictionDurationSurface::Default
            };
            (shape.duration, shape.remainder, surface, true)
        }
        None => (
            Until::Forever,
            tokens.to_vec(),
            crate::effect::RestrictionDurationSurface::Default,
            false,
        ),
    };
    if let Some(effect) = parse_copular_base_pt_animation_clause(tokens)? {
        return Ok(Some(effect));
    }
    Ok(None)
}
