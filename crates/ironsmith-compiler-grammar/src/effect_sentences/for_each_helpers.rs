use crate::model::ast::TokenCopySourceAst;
use crate::cards::builders::{
    CardTextError, ChoiceCount, EffectAst, IfResultPredicate, ObjectChoiceEffectAst, OwnedLexToken,
    PermissionEffectAst, PlayerAst, PlayerPredicateAst, PredicateAst, SubjectVerbActionAst,
    SubjectVerbEffectAst, SubjectVerbRoleAst, TagKey, TargetAst, TokenActionAst,
};
use crate::diagnostics::TextSpan;
use crate::effect::{Until, Value};
use crate::target::{ObjectFilter, ObjectRef, PlayerFilter};
use ironsmith_core::ValueSurfaceHint;

use super::super::effect_ast_traversal::{for_each_nested_effects, for_each_nested_effects_mut};
use super::super::grammar::effects::for_each_shapes::{
    self, ForEachParticipantScope, ManaClauseShape, ModifierTailAction, OpponentSpecialShape,
    RelativeControlClauseShape, WhoClauseShape,
};
use super::super::keyword_static::parse_value_binding_clause;
use super::super::lexer::LexedClause;
use super::super::object_filters::parse_object_filter;
use super::super::util::{
    comparison_to_value_comparison_operator, parse_for_each_count_value_words, parse_target_phrase,
    replace_unbound_x_with_value, value_contains_unbound_x,
};
use super::chain_carry::{bind_implicit_player_context, release_offered_leading_discard_actor};
use super::chain_carry::{parse_effect_chain, parse_effect_chain_inner, remove_first_word};
use super::conditionals::parse_for_each_doesnt_control_lose_game;
use super::dispatch_entry::replace_unbound_x_in_effects_anywhere;

/// The participant is the iteration key; an explicit "you may" retains the
/// controller as actor/decider. Read this owner before singular permission leaves.
pub(crate) fn parse_imperative_optional_participant(tokens: &[OwnedLexToken]) -> Result<Option<EffectAst>, CardTextError> {
    let Some(participant) = for_each_shapes::parse_participant_clause_shape(tokens) else { return Ok(None); };
    if participant.participant_is_actor
        || !crate::lexer::token_word_refs(participant.inner_tokens).starts_with(&["you", "may"]) { return Ok(None); }
    // The iterated participant owns the private zone; the explicit "you"
    // remains the caster and chooser. Read the complete instruction before
    // optional-action parsing erases its actor prefix.
    let body = crate::util::trim_edge_punctuation_tokens(participant.inner_tokens);
    let words = crate::lexer::parser_token_word_refs(body);
    if words.starts_with(&["you", "may", "cast"])
        && words.ends_with(&["without", "paying", "its", "mana", "cost"])
        && let Some(from) = body.iter().position(|token| token.matches_word("from"))
        && matches!(crate::lexer::parser_token_word_refs(&body[from..]).as_slice(),
            ["from", "that", "players" | "player's", "graveyard", "without", "paying", "its", "mana", "cost"])
        && let Some(filter) = participant_scopes::player_filter(participant.scope)
    {
        let mut subject = &body[3..from];
        if subject.first().is_some_and(|token| token.is_any_word(&["a", "an"])) { subject=&subject[1..]; }
        let objects = parse_object_filter(subject, false)?;
        crate::word_claims::claim_tokens(tokens);
        return Ok(Some(EffectAst::ForEach(crate::cards::builders::ForEachEffectAst::ForEachPlayersFiltered {
            filter, sequential:true, effects:vec![EffectAst::may_cast_matching_spell_without_paying_mana_cost_from_zone_owner(
                PlayerAst::You, PlayerAst::That, objects, crate::zone::Zone::Graveyard)],
        })));
    }
    if let Some(effect) = parse_for_each_player_clause(tokens)? { return Ok(Some(effect)); }
    parse_for_each_opponent_clause(tokens)
}

// A single search instruction over several libraries lets its controller look
// through all of them before choosing. The library owners are the iterations.
fn searches_each_participants_library(effects: &[EffectAst]) -> bool {
    let [action] = effects else { return false };
    let mut action = action;
    while let EffectAst::TagAffected { effect, .. } | EffectAst::TagReferenced { effect, .. } = action {
        action = effect;
    }
    matches!(action, EffectAst::SubjectVerb(SubjectVerbEffectAst {
        action: SubjectVerbActionAst::ZoneMoves(crate::cards::builders::ZoneMoveActionAst::SearchLibrary {
            chooser: PlayerAst::You | PlayerAst::Implicit, player: PlayerAst::That, ..
        }), ..
    }))
}

fn sequential_participant_body(effect: EffectAst) -> EffectAst {
    use crate::cards::builders::ForEachEffectAst;
    let (filter, effects) = match effect {
        EffectAst::ForEach(ForEachEffectAst::ForEachOpponent { effects }) => {
            (PlayerFilter::Opponent, effects)
        }
        EffectAst::ForEach(ForEachEffectAst::ForEachPlayer { effects }) => {
            (PlayerFilter::Any, effects)
        }
        EffectAst::ForEach(ForEachEffectAst::ForEachPlayersFiltered {
            filter, effects, ..
        }) => (filter, effects),
        other => return other,
    };
    EffectAst::ForEach(ForEachEffectAst::ForEachPlayersFiltered {
        filter,
        sequential: !searches_each_participants_library(&effects),
        effects,
    })
}

fn has_independent_participant_continuation(tokens: &[OwnedLexToken]) -> bool {
    // In "for each player, you do A, then B", the player is the iteration
    // key; naming the acting controller inside that body does not end scope.
    if for_each_shapes::parse_participant_clause_shape(tokens)
        .is_some_and(|shape| !shape.participant_is_actor)
    {
        return false;
    }
    // The consequence after "who can't, ..." belongs to the quantified
    // failure clause even when it names a different actor explicitly.
    if for_each_shapes::parse_participant_clause_shape(tokens)
        .is_some_and(|shape| for_each_shapes::parse_who_clause_shape(shape.inner_tokens).is_some())
    {
        return false;
    }
    use crate::grammar::effects::{coordination, typed_clause_heads::ClauseActorHeadAst};
    matches!(coordination::recognize_coordination(tokens),
        crate::recognition::ParseOutcome::Match(plan)
            if plan.value.members.iter().skip(1).any(|member| member.head.is_some_and(|head|
                matches!(head.actor, ClauseActorHeadAst::Controller | ClauseActorHeadAst::Player)
                    && !member.tokens.first().is_some_and(|token| token.matches_word("that"))
            ))
    )
}

fn prepend_that_player_life_total_subject(tokens: &[OwnedLexToken]) -> Vec<OwnedLexToken> {
    if !for_each_shapes::starts_life_total_becomes(tokens) {
        return tokens.to_vec();
    }
    prepend_that_player_subject(tokens)
}

fn prepend_that_player_subject(tokens: &[OwnedLexToken]) -> Vec<OwnedLexToken> {
    let mut rewritten = Vec::with_capacity(tokens.len() + 2);
    rewritten.push(OwnedLexToken::word(
        "that".to_string(),
        TextSpan::synthetic(),
    ));
    rewritten.push(OwnedLexToken::word(
        "player".to_string(),
        TextSpan::synthetic(),
    ));
    rewritten.extend_from_slice(tokens);
    rewritten
}

pub fn parse_for_each_object_subject(
    subject_tokens: &[OwnedLexToken],
) -> Result<Option<ObjectFilter>, CardTextError> {
    let Some(shape) = for_each_shapes::parse_for_each_object_subject_shape(subject_tokens) else {
        return Ok(None);
    };
    Ok(Some(parse_for_each_object_filter(shape.filter_tokens)?))
}

pub fn parse_for_each_object_filter(
    filter_tokens: &[OwnedLexToken],
) -> Result<ObjectFilter, CardTextError> {
    let words = crate::lexer::token_word_refs(filter_tokens);
    // "for each card type among noncreature spells you've cast this turn"
    // (Hurkyl, Master Wizard) iterates characteristics, not objects; so does
    // every other type or color family ("land types", "colors", ...),
    // which the characteristic readers own.
    if crate::word_claims::probe_only(|| {
        crate::grammar::shared_util::value_shapes::is_type_or_color_family_iteration(&words)
    }) {
        return Err(CardTextError::ParseError(format!(
            "for-each characteristic iteration is not an object filter (clause: '{}')",
            words.join(" ")
        )));
    }
    // "permanent you control that you've put a counter on this turn" (La
    // Forge, Thoughtful as Ever): the counter-placement history relative
    // clause the family-level filter parser has no reader for.
    let mut filter = if let Some((head, constraint)) =
        crate::grammar::filters::split_trailing_counters_put_on_this_turn_clause(filter_tokens)
    {
        let mut filter = parse_object_filter(head, false)?;
        filter.counters_put_on_this_turn = Some(constraint);
        filter
    } else {
        parse_object_filter(filter_tokens, false)?
    };
    if crate::word_primitives::sequence_occurs(&words, &["chosen", "this", "way"]) {
        filter.set_prior_effect_action_surface(Some(ironsmith_core::PriorEffectAction::Chosen));
        filter = filter.match_tagged(
            crate::tag::CompilerReferenceTag::It.key(),
            crate::filter::TaggedOpbjectRelation::IsTaggedObject,
        );
    }
    // Quantified subjects use the older family-level object-filter parser,
    // so they do not pass through the grammar filter finalizer that normally
    // restores this exact coordinated Stack domain. Reassert only the
    // grammar-proven terminal noun phrase here; ordinary spell filters must
    // retain their mana-cost predicate and Spell-only domain.
    if crate::word_primitives::any_sequence_occurs(
        &words,
        &[
            &["spell", "and", "ability"],
            &["spell", "and", "abilities"],
            &["spells", "and", "ability"],
            &["spells", "and", "abilities"],
        ],
    ) {
        filter.zone = Some(crate::zone::Zone::Stack);
        filter.stack_kind = Some(crate::filter::StackObjectKind::SpellOrAbility);
        filter.has_mana_cost = false;
        filter.set_conjunctive_set_surface(true);
    }
    let owner_index = crate::word_primitives::parse_sequence_start(&words, &["you", "own"]);
    let zone_index = crate::slice_primitives::select_position(&words, |word| {
        matches!(
            *word,
            "battlefield" | "graveyard" | "hand" | "library" | "exile" | "command"
        )
    });
    if owner_index
        .zip(zone_index)
        .is_some_and(|(owner, zone)| owner < zone)
    {
        filter.set_owner_before_zone_surface(true);
    }
    let counter_index = crate::slice_primitives::select_last_position(&words, |word| {
        matches!(*word, "counter" | "counters")
    });
    if zone_index
        .zip(counter_index)
        .is_some_and(|(zone, counter)| zone < counter)
    {
        filter.set_counter_requirement_after_zone_surface(true);
    }
    if filter_tokens
        .first()
        .is_some_and(|token| token.is_word("those"))
    {
        filter.set_set_quantifier_surface(Some(ironsmith_core::SetQuantifierSurface::Those));
    }
    Ok(filter)
}

/// A personal zone is a participant scope, not an object in that zone.
/// Preserve its existence qualifier independently of the targeted action.
pub(crate) fn parse_for_each_graveyard_effect(
    filter_tokens: &[OwnedLexToken],
    body: &[OwnedLexToken],
) -> Result<Option<EffectAst>, CardTextError> {
    use crate::cards::builders::ForEachEffectAst;
    let words = crate::lexer::token_word_refs(filter_tokens);
    if words.first() != Some(&"graveyard") {
        return Ok(None);
    }
    let positions = filter_tokens.iter().enumerate()
        .filter_map(|(index, token)| token.as_word().map(|_| index))
        .collect::<Vec<_>>();
    let filter = if words.as_slice() == ["graveyard"] {
        PlayerFilter::Any
    } else if words.get(1) == Some(&"with") && words.ends_with(&["in", "it"]) {
        let start = *positions.get(2).ok_or_else(|| CardTextError::ParseError(
            "graveyard qualifier is missing its object filter".into()))?;
        let end = positions[positions.len() - 2];
        let mut objects = parse_object_filter(&filter_tokens[start..end], false)?;
        objects.zone = Some(crate::zone::Zone::Graveyard);
        crate::word_claims::claim_words(&words[..2]);
        crate::word_claims::claim_words(&words[words.len() - 2..]);
        PlayerFilter::OwnsMatchingObject { filter: Box::new(objects) }
    } else {
        return Err(CardTextError::ParseError(
            "unsupported quantified graveyard qualifier".into()));
    };
    // Make the personal-zone anaphor explicit for the normal target parser.
    let mut bound_body = Vec::with_capacity(body.len() + 1);
    for (index, token) in body.iter().enumerate() {
        bound_body.push(token.clone());
        if token.is_word("that") && body.get(index + 1).is_some_and(|next| next.is_word("graveyard")) {
            bound_body.push(OwnedLexToken::synthetic_word("players"));
        }
    }
    let effects = super::chain_carry::parse_effect_chain_lexed(&bound_body)?;
    Ok(Some(EffectAst::ForEach(ForEachEffectAst::ForEachPlayersFiltered {
        filter, effects, sequential: false,
    })))
}

pub(crate) fn parse_for_each_targeted_player_subject(subject: &[OwnedLexToken]) -> Result<Option<(ChoiceCount,crate::target::PlayerFilter)>,CardTextError> {
    let Some(shape)=for_each_shapes::parse_for_each_target_subject_shape(subject) else{return Ok(None)};
    let parsed=crate::grammar::leaf::parse_leaf_choice_count_prefix_tokens(shape.target_tokens);
    let (count,rest)=parsed.as_ref().map(|parsed|(parsed.count,&shape.target_tokens[parsed.consumed..]))
        .unwrap_or((ChoiceCount::exactly(1),shape.target_tokens));
    let words=crate::lexer::parser_token_word_refs(rest);
    let filter=match words.as_slice(){
        ["target","player"|"players"]=>crate::target::PlayerFilter::Any,
        ["target","opponent"|"opponents"]=>crate::target::PlayerFilter::Opponent,
        _=>return Ok(None),
    };
    crate::word_claims::claim_tokens(subject);
    Ok(Some((count,filter)))
}

pub fn parse_for_each_targeted_object_subject(
    subject_tokens: &[OwnedLexToken],
) -> Result<Option<TargetAst>, CardTextError> {
    let Some(shape) = for_each_shapes::parse_for_each_target_subject_shape(subject_tokens) else {
        return Ok(None);
    };
    // Only an announced object target makes this a target iterator. A
    // targeted player merely scopes a set ("for each creature target player
    // controls"), which iterates every matching object instead.
    let words = crate::lexer::token_word_refs(shape.target_tokens);
    let announces_object_target = words.iter().enumerate().any(|(index, word)| {
        *word == "target"
            && !matches!(
                words.get(index + 1).copied(),
                Some("player" | "players" | "opponent" | "opponents" | "player's" | "opponent's")
            )
    });
    if !announces_object_target {
        return Ok(None);
    }
    let target = parse_target_phrase(shape.target_tokens)?;
    let inner = match &target {
        TargetAst::WithCount(inner, _) | TargetAst::WithCountValue(inner, _, _) => inner.as_ref(),
        target => target,
    };
    if !matches!(inner, TargetAst::Object(..)) {
        return Ok(None);
    }
    Ok(Some(target))
}

pub fn is_target_player_dealt_damage_by_this_turn_subject(words: &[&str]) -> bool {
    for_each_shapes::is_target_player_damage_subject_words(words)
}

pub fn is_mana_replacement_clause_words(words: &[&str]) -> bool {
    for_each_shapes::parse_mana_clause_shape_words(words) == Some(ManaClauseShape::Replacement)
}

pub fn is_mana_trigger_additional_clause_words(words: &[&str]) -> bool {
    for_each_shapes::parse_mana_clause_shape_words(words)
        == Some(ManaClauseShape::AdditionalTrigger)
}

pub fn parse_has_base_power_clause(
    tokens: &[OwnedLexToken],
) -> Result<Option<EffectAst>, CardTextError> {
    let parse_axis_target = |tokens: &[OwnedLexToken]| {
        let words = crate::lexer::token_word_refs(tokens);
        if crate::util::source_reference_surface_for_possessive_words(&words).is_some() {
            Ok(TargetAst::Source(None))
        } else {
            parse_target_phrase(tokens)
        }
    };
    if let Some(shape) = for_each_shapes::parse_base_power_or_toughness_clause_shape(tokens)? {
        let target = parse_axis_target(shape.target_tokens)?;
        return Ok(Some(EffectAst::ObjectChoices(
            ObjectChoiceEffectAst::ChooseOneOf {
                chooser: crate::target::PlayerFilter::You,
                modes: vec![
                    crate::cards::builders::ChooseOneModeAst {
                        description: String::new(),
                        effects: vec![EffectAst::subject_verb_set_base_power(
                            shape.power,
                            target.clone(),
                            shape.duration.clone(),
                        )],
                    },
                    crate::cards::builders::ChooseOneModeAst {
                        description: String::new(),
                        effects: vec![EffectAst::subject_verb_set_base_toughness(
                            shape.toughness,
                            target,
                            shape.duration,
                        )],
                    },
                ],
            },
        )));
    }
    let Some(shape) = for_each_shapes::parse_base_power_clause_shape(tokens)? else {
        let Some(shape) = for_each_shapes::parse_base_toughness_clause_shape(tokens)? else {
            return Ok(None);
        };
        let target = parse_axis_target(shape.target_tokens)?;
        return Ok(Some(EffectAst::subject_verb_set_base_toughness(
            shape.power,
            target,
            shape.duration,
        )));
    };
    let target = parse_axis_target(shape.target_tokens)?;
    Ok(Some(EffectAst::subject_verb_set_base_power(
        shape.power,
        target,
        shape.duration,
    )))
}

pub fn parse_has_base_power_toughness_clause(
    tokens: &[OwnedLexToken],
) -> Result<Option<EffectAst>, CardTextError> {
    // Coordinate a source's color/type change with its size assignment.
    if let Some(and_index) = tokens
        .windows(2)
        .position(|pair| pair[0].matches_word("and") && pair[1].matches_any_word(&["has", "have"]))
        && let Some(become_index) = tokens[..and_index]
            .iter()
            .position(|token| token.matches_any_word(&["becomes", "become"]))
    {
        let mut size_tokens = tokens[..become_index].to_vec();
        size_tokens.extend_from_slice(&tokens[and_index + 1..]);
        if let Some(size) = parse_has_base_power_toughness_clause(&size_tokens)? {
            let change = super::clause_dispatch::parse_become_clause(
                &tokens[..become_index],
                &tokens[become_index + 1..and_index],
            )?;
            return Ok(Some(EffectAst::Sequence {
                effects: vec![change, size],
            }));
        }
    }
    // Copular animation clauses such as "Each of them is a 1/1 Spirit in
    // addition to its other types" carry type/subtype semantics beyond the
    // P/T assignment. Leave those for the complete animation parser instead
    // of consuming only their leading P/T fragment here.
    if super::super::grammar::effects::clause_dispatch_shapes::parse_copular_animation_shape(tokens)
        .is_some()
    {
        return Ok(None);
    }
    // "Until end of turn, each Elf creature you control has base power and
    // toughness 5/5 and becomes a Dinosaur in addition to its other creature
    // types" (Allosaurus Shepherd): both halves apply to the same subject for
    // the same duration.
    if let Some(and_idx) = tokens.windows(2).position(|pair| {
        pair[0].matches_word("and") && (pair[1].matches_word("becomes") || pair[1].matches_word("become"))
    }) && let Some(has_idx) = tokens[..and_idx]
        .iter()
        .position(|token| token.matches_word("has") || token.matches_word("have"))
        && let Some(set_pt) = parse_has_base_power_toughness_clause(&tokens[..and_idx])?
    {
        let become_effect = super::clause_dispatch::parse_become_clause(
            &tokens[..has_idx],
            &tokens[and_idx + 2..],
        )?;
        // "and become(s)", found by the scan above.
        crate::word_claims::claim_tokens(&tokens[and_idx..and_idx + 2]);
        return Ok(Some(EffectAst::Sequence {
            effects: vec![set_pt, become_effect],
        }));
    }
    // "this creature has base power and toughness 3/3 until end of turn and
    // can't be blocked this turn" (Riverfall Mimic): the restriction is a
    // second action of the same subject with its own authored duration.
    if let Some(and_idx) = tokens.windows(2).position(|pair| {
        pair[0].matches_word("and") && pair[1].matches_any_word(&["can't", "cant", "cannot"])
    }) && let Some(has_idx) = tokens[..and_idx]
        .iter()
        .position(|token| token.matches_word("has") || token.matches_word("have"))
        && has_idx > 0
        && let Some(set_pt) = parse_has_base_power_toughness_clause(&tokens[..and_idx])?
    {
        let mut restriction_tokens = tokens[..has_idx].to_vec();
        restriction_tokens.extend_from_slice(&tokens[and_idx + 1..]);
        let mut effects = vec![set_pt];
        effects.extend(parse_effect_chain(&restriction_tokens)?);
        // The "and" joining the two actions, found by the scan above.
        crate::word_claims::claim_tokens(&tokens[and_idx..=and_idx]);
        return Ok(Some(EffectAst::Sequence { effects }));
    }
    let Some(shape) = for_each_shapes::parse_base_power_toughness_clause_shape(tokens)? else {
        return Ok(None);
    };
    // "<subject> lose all abilities and have base power and toughness N/N"
    // — the target phrase must not eat the remove-abilities half.
    let mut target_tokens = shape.target_tokens;
    let mut lose_all_abilities = false;
    {
        let mut end = target_tokens.len();
        if end > 0 && target_tokens[end - 1].is_word("and") {
            end -= 1;
        }
        if end >= 3
            && (target_tokens[end - 3].is_word("lose") || target_tokens[end - 3].is_word("loses"))
            && target_tokens[end - 2].is_word("all")
            && target_tokens[end - 1].is_word("abilities")
        {
            lose_all_abilities = true;
            target_tokens = &target_tokens[..end - 3];
        }
    }
    let target_words = crate::lexer::token_word_refs(target_tokens);
    let target = if crate::util::source_reference_surface_for_possessive_words(&target_words).is_some() {
        // "this creature's base power ...": the possessive names the source.
        crate::word_claims::claim_tokens(target_tokens);
        TargetAst::Source(None)
    } else { parse_target_phrase(target_tokens)? };
    if lose_all_abilities && shape.where_x_tokens.is_none() {
        let set_pt = EffectAst::subject_verb_set_base_power_toughness(
            shape.power.clone(),
            shape.toughness.clone(),
            target.clone(),
            shape.duration.clone(),
        );
        let remove = EffectAst::subject_verb_remove_abilities_from_target(
            target,
            Vec::new(),
            shape.duration,
        );
        return Ok(Some(EffectAst::Sequence {
            effects: vec![remove, set_pt],
        }));
    }
    let (mut power, mut toughness) = (shape.power, shape.toughness);
    if let Some(where_x_tokens) = shape.where_x_tokens {
        let clause = LexedClause::new(tokens).text();
        if !value_contains_unbound_x(&power) && !value_contains_unbound_x(&toughness) {
            return Err(CardTextError::ParseError(format!(
                "where-X base power/toughness clause missing X value (clause: '{}')",
                clause
            )));
        }
        let x_value = parse_value_binding_clause(where_x_tokens)
            .map(|value| value.with_surface_hint(ValueSurfaceHint::WhereXIs))
            .ok_or_else(|| {
                CardTextError::ParseError(format!(
                    "unsupported where-X base power/toughness clause (clause: '{}')",
                    clause
                ))
            })?;
        power = replace_unbound_x_with_value(power, &x_value, &clause)?;
        toughness = replace_unbound_x_with_value(toughness, &x_value, &clause)?;
    }
    Ok(Some(EffectAst::subject_verb_set_base_power_toughness(
        power,
        toughness,
        target,
        shape.duration,
    )))
}

pub fn parse_get_for_each_count_value(
    tokens: &[OwnedLexToken],
) -> Result<Option<Value>, CardTextError> {
    // "gets +1/+1 for each supertype, card type, and subtype it has"
    // (Embiggen): the pumped object's own type count.
    // The tail may still carry the leading "+N/+N" modifier token, so read
    // the words from the authored "for each" on.
    if crate::lexer::token_word_refs(crate::util::trim_edge_punctuation_tokens(tokens))
        .ends_with(&["for", "each", "supertype", "card", "type", "and", "subtype", "it", "has"])
        && crate::lexer::token_word_refs(tokens)
            .iter()
            .filter(|word| **word == "for")
            .count()
            == 1
    {
        // "for each supertype, card type, and subtype it has".
        let words = crate::lexer::token_word_refs(crate::util::trim_edge_punctuation_tokens(tokens));
        crate::word_claims::claim_words(&words[words.len() - 9..]);
        return Ok(Some(
            Value::TypeCountOf(Box::new(crate::target::ChooseSpec::Tagged(
                crate::tag::CompilerReferenceTag::It.bind().into(),
            ).with_surface_hint(crate::target::ChooseSpecSurfaceHint::SourceReference(
                crate::target::SourceReferenceSurface::ThisPermanentType("it".into()),
            ))))
            .with_surface_hint(ValueSurfaceHint::ForEach),
        ));
    }
    // "gets -1/-1 until end of turn for each {E} paid this way" (Die Young):
    // one per energy counter the earlier "pay any amount of {E}" removed.
    {
        let mut rest = crate::util::trim_edge_punctuation_tokens(tokens);
        if rest.len() >= 2 && rest[0].is_word("for") && rest[1].is_word("each") {
            rest = &rest[2..];
        }
        if rest
            .first()
            .and_then(|token| token.mana_group_inner())
            .is_some_and(|inner| inner.eq_ignore_ascii_case("e"))
            && crate::lexer::token_word_refs(&rest[1..]) == ["paid", "this", "way"]
        {
            crate::word_claims::claim_tokens(&rest[1..]);
            return Ok(Some(
                Value::PendingPriorEffectMetric(
                    ironsmith_core::PriorEffectMetricQuery::new(
                        ironsmith_core::EffectMetricSource::Outcome,
                        ironsmith_core::EffectMetric::Count,
                    )
                    .with_action(ironsmith_core::PriorEffectAction::Removed)
                    .with_counter_type(Some(crate::object::CounterType::Energy)),
                )
                .with_surface_hint(ValueSurfaceHint::EnergyPaidThisWay),
            ));
        }
    }
    // Mana symbols name the actual symbols paid, not an object-filter count.
    // Keep the disjunction as a set so each spent unit is counted once.
    {
        let trimmed = crate::util::trim_edge_punctuation_tokens(tokens);
        let mut rest = trimmed;
        if rest.len() >= 2 && rest[0].is_word("for") && rest[1].is_word("each") {
            rest = &rest[2..];
        }
        if rest.len() >= 4
            && crate::lexer::token_word_refs(&rest[rest.len() - 3..]) == ["spent", "this", "way"]
        {
            let mut colors = crate::color::ColorSet::COLORLESS;
            let mut expect_symbol = true;
            let mut valid = true;
            for token in &rest[..rest.len() - 3] {
                if expect_symbol {
                    let color = match token.mana_group_inner().map(str::to_ascii_uppercase).as_deref() {
                        Some("W") => Some(crate::color::Color::White),
                        Some("U") => Some(crate::color::Color::Blue),
                        Some("B") => Some(crate::color::Color::Black),
                        Some("R") => Some(crate::color::Color::Red),
                        Some("G") => Some(crate::color::Color::Green),
                        _ => None,
                    };
                    if let Some(color) = color { colors = colors.with(color); }
                    else { valid = false; break; }
                } else if !token.is_word("or") { valid = false; break; }
                expect_symbol = !expect_symbol;
            }
            if valid && !expect_symbol {
                // Every word was walked: optional "for each", the symbol
                // disjunction, and "spent this way".
                crate::word_claims::claim_tokens(trimmed);
                return Ok(Some(Value::EventValue(crate::effect::EventValueSpec::ManaSpentOnKeyword { colors })
                    .with_surface_hint(ValueSurfaceHint::ForEach)));
            }
        }
    }
    let Some(shape) = for_each_shapes::parse_for_each_target_subject_shape(tokens) else {
        return Ok(None);
    };
    if let Some(value) =
        crate::grammar::shared_util::value_semantics::parse_turn_history_count_value(tokens)
    {
        return Ok(Some(value.with_surface_hint(ValueSurfaceHint::ForEach)));
    }
    // Parse the authored object phrase at the grammar boundary before the
    // broad value vocabulary is considered. This preserves punctuation and
    // subtype-list provenance without a downstream semantic repair pass.
    // A surface enrichment only: its reading counts only when the value
    // below keeps it.
    let (authored_filter, authored_probe) = crate::word_claims::speculative(|| {
        crate::grammar::primitives::probe_shape(parse_object_filter(shape.target_tokens, false))
    });
    let authored_kept = std::cell::Cell::new(false);
    let words = LexedClause::new(tokens).word_refs();
    let Some((value, used)) = parse_for_each_count_value_words(&words) else {
        return Err(CardTextError::ParseError(
            "missing filter after 'for each' in gets clause".to_string(),
        ));
    };
    if crate::effect_sentences::life_unit_programs::is_life_unit_count(&value)
        && used != words.len()
    {
        return Err(CardTextError::ParseError(
            "unconsumed per-unit life quantity qualification".into(),
        ));
    }
    let exact_surface_filter = |original: ObjectFilter| {
        let Some(authored) = authored_filter.clone() else {
            return original;
        };
        // The authored filter is only a surface enrichment. Preserve a
        // specialized semantic count (for example, the cast-time snapshot tag
        // for "modified creatures you controlled as you cast this spell")
        // whenever the ordinary object-filter parse denotes a different set.
        if authored == original {
            authored_kept.set(true);
            authored
        } else {
            original
        }
    };
    let value = match value {
        Value::Count(original) => Value::Count(exact_surface_filter(original)),
        Value::CountScaled(original, multiplier) => {
            Value::CountScaled(exact_surface_filter(original), multiplier)
        }
        other => other,
    };
    if authored_kept.get() {
        authored_probe.keep();
    } else {
        drop(authored_probe);
    }
    Ok(Some(value.with_surface_hint(ValueSurfaceHint::ForEach)))
}

pub fn parse_get_modifier_values_with_tail(
    modifier_tokens: &[OwnedLexToken],
    power: Value,
    toughness: Value,
) -> Result<(Value, Value, Until, Option<PredicateAst>), CardTextError> {
    parse_get_modifier_values_with_tail_for_subject(modifier_tokens, power, toughness, false)
}

pub fn parse_get_modifier_values_with_tail_for_subject(
    modifier_tokens: &[OwnedLexToken],
    power: Value,
    toughness: Value,
    subject_is_target: bool,
) -> Result<(Value, Value, Until, Option<PredicateAst>), CardTextError> {
    let clause = LexedClause::new(modifier_tokens).text();
    let mut out_power = power;
    let mut out_toughness = toughness;
    let shape = for_each_shapes::parse_modifier_tail_shape(modifier_tokens);

    if let ModifierTailAction::DynamicForEach(count_tokens) = shape.action {
        let Some(count) = parse_get_for_each_count_value(count_tokens)? else {
            return Err(CardTextError::ParseError(
                "missing filter after 'for each' in gets clause".to_string(),
            ));
        };
        let scale_modifier = |modifier: Value| -> Result<Value, CardTextError> {
            match modifier {
                Value::Fixed(0) => Ok(Value::Fixed(0)),
                Value::Fixed(1) => Ok(count.clone()),
                Value::Fixed(multiplier) => Ok(Value::Scaled(Box::new(count.clone()), multiplier)),
                other if value_contains_unbound_x(&other) => {
                    replace_unbound_x_with_value(other, &count, &clause)
                }
                _ => Err(CardTextError::ParseError(format!(
                    "unsupported dynamic gets-for-each clause (clause: '{}')",
                    clause
                ))),
            }
        };
        out_power = scale_modifier(out_power)?;
        out_toughness = scale_modifier(out_toughness)?;
        return Ok((out_power, out_toughness, shape.duration, shape.condition));
    }

    let ModifierTailAction::WhereX(binding_tokens) = shape.action else {
        return match shape.action {
            ModifierTailAction::Complete => {
                Ok((out_power, out_toughness, shape.duration, shape.condition))
            }
            ModifierTailAction::Unsupported => Err(CardTextError::ParseError(format!(
                "unsupported trailing gets clause (clause: '{}')",
                clause
            ))),
            ModifierTailAction::DynamicForEach(_) | ModifierTailAction::WhereX(_) => unreachable!(),
        };
    };
    if !value_contains_unbound_x(&out_power) && !value_contains_unbound_x(&out_toughness) {
        return Err(CardTextError::ParseError(format!(
            "where-X gets clause missing X modifier (clause: '{}')",
            clause
        )));
    }
    let x_value =
        crate::grammar::effects::sentence_predicate_shapes::parse_where_x_value_shape_tokens(
            binding_tokens,
            subject_is_target,
        )
        .and_then(super::dispatch_inner::lower_where_x_shape)
        .map(|(_, value)| value)
        .or_else(|| parse_value_binding_clause(binding_tokens))
        .or_else(|| parse_power_toughness_difference_binding(binding_tokens))
        .map(|value| value.with_surface_hint(ValueSurfaceHint::WhereXIs))
        .ok_or_else(|| {
            CardTextError::ParseError(format!(
                "unsupported where-X gets clause (clause: '{}')",
                clause
            ))
        })?;
    out_power = replace_unbound_x_with_value(out_power, &x_value, &clause)?;
    out_toughness = replace_unbound_x_with_value(out_toughness, &x_value, &clause)?;
    Ok((out_power, out_toughness, shape.duration, shape.condition))
}

/// "Each opponent may create a token that's a copy of ...": the offered
/// participant, not the controller, creates (and controls) the copy. The
/// stripped imperative body reads its actor as "you"; release it so the
/// quantified participant binds instead.
fn release_offered_leading_token_copy_actor(
    body_tokens: &[OwnedLexToken],
    effects: &mut [EffectAst],
) {
    if !body_tokens
        .first()
        .is_some_and(|token| token.is_word("create"))
    {
        return;
    }
    if let Some(EffectAst::SubjectVerb(SubjectVerbEffectAst {
        subject,
        action:
            SubjectVerbActionAst::Tokens(
                TokenActionAst::CreateTokenCopy { player, .. },
            ),
    })) = effects.first_mut()
    {
        if subject.player == PlayerAst::You {
            subject.player = PlayerAst::Implicit;
        }
        if *player == PlayerAst::You {
            *player = PlayerAst::Implicit;
        }
    }
}

pub fn force_implicit_token_controller_you(effects: &mut [EffectAst]) {
    for effect in effects {
        match effect {
            EffectAst::SubjectVerb(SubjectVerbEffectAst {
                action:
                    SubjectVerbActionAst::Tokens(TokenActionAst::CreateTokenWithMods { player, .. })
                    | SubjectVerbActionAst::Tokens(TokenActionAst::CreateTokenCopy { player, .. }),
                ..
            }) => {
                if matches!(*player, PlayerAst::Implicit) {
                    *player = PlayerAst::You;
                }
            }
            _ => for_each_nested_effects_mut(effect, true, |nested| {
                force_implicit_token_controller_you(nested);
            }),
        }
    }
}

fn bind_implicit_choose_chooser(effects: &mut [EffectAst], chooser: PlayerAst) {
    for effect in effects {
        match effect {
            EffectAst::ObjectChoices(ObjectChoiceEffectAst::ChooseObjects { player, .. })
            | EffectAst::ObjectChoices(
                ObjectChoiceEffectAst::ChooseObjectsWithAggregateConstraint { player, .. },
            )
            | EffectAst::ObjectChoices(ObjectChoiceEffectAst::ChooseSourceLinkedCollection {
                player, ..
            })
            | EffectAst::ObjectChoices(ObjectChoiceEffectAst::ChooseObjectsBottomOfLibrary {
                player,
                ..
            })
            | EffectAst::ObjectChoices(ObjectChoiceEffectAst::ChooseObjectsTopOfZone {
                player,
                ..
            })
            | EffectAst::ObjectChoices(ObjectChoiceEffectAst::ChooseObjectsAcrossZones {
                player,
                ..
            })
            | EffectAst::ObjectChoices(ObjectChoiceEffectAst::ChooseTaggedObjectsInZone {
                player,
                ..
            }) if matches!(*player, PlayerAst::Implicit) => {
                *player = chooser;
            }
            _ => for_each_nested_effects_mut(effect, true, |nested| {
                bind_implicit_choose_chooser(nested, chooser);
            }),
        }
    }
}

/// Give a participant's standalone choice a stable aggregate tag.
///
/// An implicit `__it__` choice is normally iteration-local: the runtime
/// replaces it for the next participant so an immediate nested consumer sees
/// only that participant's choice. When the participant clause consists only
/// of the choice, however, a later sentence can refer to the union ("chosen
/// this way"). Use a source-anchored explicit tag so those selections
/// accumulate across the participant loop without colliding with another
/// standalone participant choice in the same ability.
fn stabilize_standalone_participant_choice_tag(
    effects: &mut [EffectAst],
    source_tokens: &[OwnedLexToken],
) {
    let [effect] = effects else {
        return;
    };
    let tag = match effect {
        EffectAst::ObjectChoices(ObjectChoiceEffectAst::ChooseObjects { tag, .. })
        | EffectAst::ObjectChoices(ObjectChoiceEffectAst::ChooseObjectsWithAggregateConstraint {
            tag,
            ..
        })
        | EffectAst::ObjectChoices(ObjectChoiceEffectAst::ChooseSourceLinkedCollection {
            tag,
            ..
        })
        | EffectAst::ObjectChoices(ObjectChoiceEffectAst::ChooseObjectsBottomOfLibrary {
            tag,
            ..
        })
        | EffectAst::ObjectChoices(ObjectChoiceEffectAst::ChooseObjectsTopOfZone { tag, .. })
        | EffectAst::ObjectChoices(ObjectChoiceEffectAst::ChooseObjectsAcrossZones {
            tag, ..
        })
        | EffectAst::ObjectChoices(ObjectChoiceEffectAst::ChooseTaggedObjectsInZone {
            tag, ..
        }) => tag,
        _ => return,
    };
    if tag.as_str() != crate::tag::CompilerReferenceTag::It.as_str() {
        return;
    }
    let anchor = source_tokens
        .first()
        .map(|token| token.span)
        .unwrap_or_else(TextSpan::synthetic);
    *tag = crate::tag::CompilerProvenanceTag::ParticipantChoice {
        line: anchor.line,
        start: anchor.start,
    }
    .key();
}

fn tagged_predicate(filter_tokens: Option<&[OwnedLexToken]>) -> Option<PredicateAst> {
    let filter_tokens = filter_tokens?;
    // "who didn't discard two nonland cards this way" (Garruk, Veiled
    // Butcher): a count of that player's matching tagged cards, not a
    // single-match test.
    if let Some(count) = filter_tokens
        .first()
        .and_then(|token| token.as_word())
        .and_then(crate::util::parse_number_word_u32)
        .filter(|count| *count >= 2)
        && filter_tokens.len() > 1
    {
        let rest = &filter_tokens[1..];
        let mut filter =
            crate::grammar::primitives::probe_shape(parse_object_filter(rest, false))?;
        if filter.zone == Some(crate::zone::Zone::Battlefield)
            && rest
                .iter()
                .any(|token| token.matches_word("card") || token.matches_word("cards"))
        {
            filter.zone = None;
        }
        filter.owner = Some(PlayerFilter::IteratedPlayer);
        return Some(PredicateAst::ValueComparison {
            left: Value::TaggedSnapshotCount {
                tag: crate::tag::CompilerReferenceTag::It.key(),
                filter,
            },
            operator: crate::effect::ValueComparisonOperator::GreaterThanOrEqual,
            right: Value::Fixed(count as i32),
        });
    }
    let mut filter =
        crate::grammar::primitives::probe_shape(parse_object_filter(filter_tokens, false))?;
    // "didn't discard a creature card this way" (Strongarm Tactics): the
    // tagged object is a card, never a permanent, so the permanent-type noun's
    // battlefield default would reject every discarded card.
    if filter.zone == Some(crate::zone::Zone::Battlefield)
        && filter_tokens
            .iter()
            .any(|token| token.matches_word("card") || token.matches_word("cards"))
    {
        filter.zone = None;
    }
    Some(PredicateAst::Player(
        PlayerPredicateAst::PlayerTaggedObjectMatches {
            player: PlayerAst::That,
            tag: crate::tag::CompilerReferenceTag::It.bind(),
            filter,
            mode: ironsmith_core::TaggedObjectMatchMode::CurrentOrLastKnown,
        },
    ))
}

fn tagged_past_action_predicate(
    filter_tokens: Option<&[OwnedLexToken]>,
    action_tokens: &[OwnedLexToken],
) -> Option<PredicateAst> {
    let mut predicate = tagged_predicate(filter_tokens)?;
    if action_tokens
        .iter()
        .any(|token| token.matches_word("sacrificed"))
        && let PredicateAst::Player(PlayerPredicateAst::PlayerTaggedObjectMatches { mode, .. }) =
            &mut predicate
    {
        // Eligibility is determined when the permanent was sacrificed, not
        // by the characteristics of its new graveyard object.
        *mode = ironsmith_core::TaggedObjectMatchMode::LastKnown;
    }
    Some(predicate)
}

fn parse_maybe_effects(
    tokens: &[OwnedLexToken],
    parse_inner: bool,
    scope_may_to_that_player: bool,
) -> Result<Vec<EffectAst>, CardTextError> {
    let parse_body = |tokens: &[OwnedLexToken]| -> Result<Vec<EffectAst>, CardTextError> {
        // The inner chain dispatcher deliberately skips standalone front doors
        // to avoid rediscovering its outer quantified clause. Preserve the
        // complete typed create leaf explicitly before entering that dispatcher;
        // otherwise adjective conjunctions in token definitions can fall
        // through to a lossy generic subject/verb interpretation.
        if let Some(effects) = super::parse_complete_create_statement(tokens)? {
            return Ok(effects);
        }
        if parse_inner {
            parse_effect_chain_inner(tokens)
        } else {
            parse_effect_chain(tokens)
        }
    };

    if !for_each_shapes::contains_may(tokens) {
        return parse_body(tokens);
    }
    // "For each opponent, you may put ...": an authored "you" names the
    // player offered the option; the iterated participant is only the key.
    let offered_to_you = tokens.len() > 2 && tokens[0].is_word("you") && tokens[1].is_word("may");
    let stripped = remove_first_word(tokens);
    let mut effects = parse_body(&stripped)?;
    // The quantified participant, not the controller, is the actor of a
    // bare `may discard`.
    release_offered_leading_discard_actor(&stripped, &mut effects);
    if scope_may_to_that_player {
        release_offered_leading_token_copy_actor(&stripped, &mut effects);
    }
    if scope_may_to_that_player {
        // The quantified wrapper supplies the actor. Keep the inner Oracle
        // imperative in its base-verb form (`copy`, `choose`, ...), then bind
        // otherwise implicit player roles to the iterated participant. Adding
        // a synthetic `that player` subject ahead of an uninflected verb
        // creates invalid prose such as `that player copy that spell` and
        // prevents the typed verb registry from claiming the action.
        for effect in &mut effects {
            bind_implicit_player_context(effect, PlayerAst::That);
        }
    }
    if offered_to_you {
        return Ok(vec![EffectAst::Permissions(
            PermissionEffectAst::MayByPlayer {
                player: PlayerAst::You,
                effects,
            },
        )]);
    }
    Ok(vec![EffectAst::Permissions(PermissionEffectAst::May {
        effects,
    })])
}

/// Parse a coordinated action program whose actor is supplied by an outer
/// quantified-participant clause. The wrapper owns the player subject, so
/// each materialized member receives that subject exactly once and is parsed
/// through the inner dispatcher. This prevents a multi-action body from
/// rediscovering its outer `each player`/`each opponent` sentence.
fn parse_quantified_participant_actor_program(
    tokens: &[OwnedLexToken],
) -> Result<Option<Vec<EffectAst>>, CardTextError> {
    // Expand the shared terminal quantity before coordination separates
    // the otherwise incomplete "loses life" member from its amount.
    if let Some(expanded) = super::chain_carry::expand_shared_life_equal_to_amount(tokens) {
        return parse_quantified_participant_actor_program(&expanded);
    }
    if tokens.iter().any(|token| token.matches_word("rest")) {
        let normalized = prepend_that_player_subject(tokens);
        if let Some(effects) = crate::activation_and_restrictions::choice_object_clauses::parse_hand_choice_then_shuffle_remainder(&normalized)? {
            return Ok(Some(effects));
        }
    }
    // An `or` inside a trailing unless payment belongs to the payer, not to
    // the quantified participant's outer action program. Leave the complete
    // body to the unless parser so it can materialize `TotalCost::OneOf`
    // instead of repeating the second payment arm after the consequence.
    if super::has_unless_payment_choice(tokens)? {
        return Ok(None);
    }

    fn starts_object_domain_list_arm(words: &[&str]) -> bool {
        let words = if crate::word_primitives::first_is_any(words, &["and", "or", "and/or"]) {
            &words[1..]
        } else {
            words
        };
        let words = if crate::word_primitives::first_is_any(
            words,
            &["basic", "nonbasic", "token", "nontoken"],
        ) {
            &words[1..]
        } else {
            words
        };
        crate::word_primitives::first_is_any(
            words,
            &[
                "artifact",
                "artifacts",
                "battle",
                "battles",
                "creature",
                "creatures",
                "enchantment",
                "enchantments",
                "instant",
                "instants",
                "land",
                "lands",
                "planeswalker",
                "planeswalkers",
                "sorcery",
                "sorceries",
                "kindred",
            ],
        )
    }

    let plan = match super::super::grammar::effects::coordination::recognize_coordination(tokens) {
        crate::recognition::ParseOutcome::Match(matched) => matched.value,
        crate::recognition::ParseOutcome::NoMatch => return Ok(None),
        crate::recognition::ParseOutcome::Error(diagnostic) => {
            return Err(diagnostic.into_card_text_error());
        }
    };
    let raw_segments = plan.member_segments();
    if raw_segments.len() > 1
        && raw_segments.iter().skip(1).all(|segment| {
            let words = crate::lexer::parser_token_word_refs(segment);
            starts_object_domain_list_arm(&words)
        })
    {
        // A comma-separated object-domain union is one operand of the
        // quantified action, not a coordinated action program. Leave the
        // complete clause to the ordinary subject/verb parser so qualifiers
        // such as the terminal `nonbasic` in
        // `artifacts, enchantments, and nonbasic lands` stay on their arm.
        return Ok(None);
    }
    let segments = plan.materialized_segments().unwrap_or(raw_segments);
    if segments.len() < 2 {
        return Ok(None);
    }
    let member_count = segments.len();

    let mut effects = Vec::new();
    for segment in segments {
        let normalized = prepend_that_player_subject(&segment);
        let mut segment_effects = parse_maybe_effects(&normalized, true, true)?;
        if !segment.first().is_some_and(|token| token.is_word("you")) {
            bind_quantified_participant_actor(&mut segment_effects);
        }
        effects.extend(segment_effects);
    }
    if effects.len() == member_count
        && let Some(coordination) = plan.into_ast(effects.clone())
    {
        return Ok(Some(vec![EffectAst::Coordination(coordination)]));
    }
    Ok(Some(effects))
}

fn bind_quantified_participant_actor(effects: &mut [EffectAst]) {
    for effect in effects {
        match effect {
            EffectAst::SubjectVerb(SubjectVerbEffectAst {
                subject,
                action:
                    SubjectVerbActionAst::Tokens(TokenActionAst::CreateTokenWithMods { player, .. })
                    | SubjectVerbActionAst::Tokens(TokenActionAst::CreateTokenCopy { player, .. }),
            }) => {
                if subject.role == SubjectVerbRoleAst::Actor
                    && matches!(subject.player, PlayerAst::Implicit | PlayerAst::You)
                {
                    subject.player = PlayerAst::That;
                }
                if matches!(*player, PlayerAst::Implicit | PlayerAst::You) {
                    *player = PlayerAst::That;
                }
            }
            EffectAst::SubjectVerb(SubjectVerbEffectAst { subject, .. }) => {
                if subject.role == SubjectVerbRoleAst::Actor
                    && matches!(subject.player, PlayerAst::Implicit | PlayerAst::You)
                {
                    subject.player = PlayerAst::That;
                }
            }
            EffectAst::ObjectChoices(ObjectChoiceEffectAst::ChooseObjects { player, .. })
            | EffectAst::ObjectChoices(
                ObjectChoiceEffectAst::ChooseObjectsWithAggregateConstraint { player, .. },
            )
            | EffectAst::ObjectChoices(ObjectChoiceEffectAst::ChooseSourceLinkedCollection {
                player, ..
            })
            | EffectAst::ObjectChoices(ObjectChoiceEffectAst::ChooseObjectsBottomOfLibrary {
                player,
                ..
            })
            | EffectAst::ObjectChoices(ObjectChoiceEffectAst::ChooseObjectsTopOfZone {
                player,
                ..
            })
            | EffectAst::ObjectChoices(ObjectChoiceEffectAst::ChooseObjectsAcrossZones {
                player,
                ..
            })
            | EffectAst::ObjectChoices(ObjectChoiceEffectAst::ChooseTaggedObjectsInZone {
                player,
                ..
            }) => {
                if matches!(*player, PlayerAst::Implicit | PlayerAst::You) {
                    *player = PlayerAst::That;
                }
            }
            _ => for_each_nested_effects_mut(effect, true, |nested| {
                bind_quantified_participant_actor(nested);
            }),
        }
    }
}

fn find_word_phrase(tokens: &[OwnedLexToken], phrase: &'static [&'static str]) -> Option<usize> {
    super::super::grammar::primitives::find_prefix(tokens, || {
        super::super::grammar::primitives::phrase(phrase)
    })
    .map(|(idx, _, _)| idx)
}

/// Normalize Oracle's prose upper bound
/// "a number of <objects> less than or equal to the difference" to the typed
/// dynamic-choice surface understood by the ordinary search parser. The
/// caller subsequently binds X to the actual count difference, so runtime
/// semantics do not depend on the authored shorthand.
fn rewrite_difference_bounded_search(tokens: &[OwnedLexToken]) -> Option<Vec<OwnedLexToken>> {
    const COUNT_PREFIX: &[&str] = &["a", "number", "of"];
    const DIFFERENCE_SUFFIX: &[&str] = &["less", "than", "or", "equal", "to", "the", "difference"];

    let prefix = find_word_phrase(tokens, COUNT_PREFIX)?;
    let selector_start = prefix + COUNT_PREFIX.len();
    let suffix_relative = find_word_phrase(tokens.get(selector_start..)?, DIFFERENCE_SUFFIX)?;
    let suffix = selector_start + suffix_relative;
    if suffix == selector_start {
        return None;
    }

    let mut rewritten =
        Vec::with_capacity(tokens.len() + 3 - COUNT_PREFIX.len() - DIFFERENCE_SUFFIX.len());
    rewritten.extend_from_slice(&tokens[..prefix]);
    for word in ["up", "to", "x"] {
        rewritten.push(OwnedLexToken::word(word.to_string(), TextSpan::synthetic()));
    }
    rewritten.extend_from_slice(&tokens[selector_start..suffix]);
    rewritten.extend_from_slice(&tokens[suffix + DIFFERENCE_SUFFIX.len()..]);
    Some(rewritten)
}

/// "where X is the difference between its power and toughness" (Doran,
/// Besieged by Time): the absolute difference, never negative whichever of
/// the two is greater.
fn parse_power_toughness_difference_binding(binding_tokens: &[OwnedLexToken]) -> Option<Value> {
    let words = crate::lexer::token_word_refs(binding_tokens);
    let words =
        crate::word_primitives::strip_any_prefix(&words, &[&["where", "x", "is"], &["x", "is"]])
            .map_or(words.as_slice(), |(_, rest)| rest);
    let object = |reference: &str| match reference {
        "its" => Some(crate::target::ChooseSpec::Tagged(
            (crate::tag::CompilerReferenceTag::It.bind()).into(),
        )),
        "this" => Some(crate::target::ChooseSpec::Source),
        _ => None,
    };
    let (owner, first, second) = match words {
        ["the", "difference", "between", owner, first, "and", second]
        | ["difference", "between", owner, first, "and", second] => (*owner, *first, *second),
        _ => return None,
    };
    let spec = object(owner)?;
    let (left, right) = match (first, second) {
        ("power", "toughness") => (
            Value::PowerOf(Box::new(spec.clone())),
            Value::ToughnessOf(Box::new(spec)),
        ),
        ("toughness", "power") => (
            Value::ToughnessOf(Box::new(spec.clone())),
            Value::PowerOf(Box::new(spec)),
        ),
        _ => return None,
    };
    // Every word of the binding matched an exact slot above.
    crate::word_claims::claim_tokens(binding_tokens);
    Some(Value::absolute_difference(left, right).with_surface_hint(ValueSurfaceHint::Difference))
}

/// Recover an authored where-X binding from the body of a participant-scoped
/// clause. These clauses are lowered before the ordinary sentence-level
/// where-X pass, so a binding that follows a complete search procedure (for
/// example, after its battlefield destination) would otherwise leave the
/// search's dynamic choice count unbound.
fn parse_participant_body_where_x_value(tokens: &[OwnedLexToken]) -> Option<Value> {
    let where_idx = find_word_phrase(tokens, &["where", "x", "is"])?;
    parse_value_binding_clause(&tokens[where_idx..])
        .map(|value| value.with_surface_hint(ValueSurfaceHint::WhereXIs))
}

#[cfg(test)]
#[path = "for_each_helpers_inline_dynamic_modifier_surface_tests.rs"]
mod dynamic_modifier_surface_tests;

#[cfg(test)]
#[path = "for_each_helpers_inline_participant_choice_ownership_tests_2.rs"]
mod participant_choice_ownership_tests;

pub(crate) fn parse_each_player_sacrifice_list(
    tokens: &[OwnedLexToken],
) -> Result<Option<EffectAst>, CardTextError> {
    // All nouns in "each player sacrifices a ..., a ..., and a ..."
    // belong to a single action. Keep them together before comma dispatch.
    if let [each, player, verb, body @ ..] = crate::util::trim_edge_punctuation_tokens(tokens)
        && each.is_word("each") && player.is_word("player") && verb.is_word("sacrifices")
        && crate::effect_sentences::zone_handlers::sacrifice_object_list_members(body).is_some()
        && let action @ EffectAst::Sequence { .. } =
            crate::effect_sentences::zone_handlers::parse_sacrifice(
                body, Some(crate::util::SubjectAst::Player(PlayerAst::That)), None,
            )?
    {
        crate::word_claims::claim_tokens(tokens);
        return Ok(Some(EffectAst::ForEach(
            crate::cards::builders::ForEachEffectAst::ForEachPlayer { effects: vec![action] },
        )));
    }
    Ok(None)
}

#[path = "for_each_helpers/participant_scopes.rs"]
mod participant_scopes;
use participant_scopes::{
    opponent_filter, player_filter, reanchor_other_player_copy_filter, wrap_players,
};
pub use participant_scopes::{
    parse_for_each_participant_you_clause, parse_for_each_player_clause,
    parse_for_each_target_players_clause,
};
#[path = "for_each_helpers/combat_history.rs"]
mod combat_history;
use combat_history::parse_combat_damage_history_participant;
#[path = "for_each_helpers/predicates.rs"]
mod predicates;
pub use predicates::parse_who_did_this_way_predicate;
#[path = "for_each_helpers/opponent_iteration.rs"]
mod opponent_iteration;
pub use opponent_iteration::parse_for_each_opponent_clause;
use opponent_iteration::wrap_opponents;
#[path = "for_each_helpers/relative_control.rs"]
mod relative_control;
use relative_control::parse_relative_control_conditional;
#[path = "for_each_helpers/triggering_stack_copy.rs"]
mod triggering_stack_copy;
use triggering_stack_copy::effect_copies_triggering_stack_object;
#[path = "for_each_helpers/participant_choices.rs"]
mod participant_choices;
use participant_choices::{
    parse_participant_choice_complement_effects, parse_participant_creature_type_choice,
};

/// A result consequence that loops over a set: "When you sacrifice an Aura
/// this way, for each other attacking creature you control, create a token
/// that's a copy of that Aura attached to that creature" (Three Dog, Galaxy
/// News DJ). Inside the loop `that creature` is the iterated object, but a
/// `that <noun>` the loop can't iterate (an Aura while iterating creatures)
/// still names the result's antecedent; it is bound once before the loop.
pub(crate) fn parse_result_consequence_for_each_object(
    tokens: &[OwnedLexToken],
) -> Result<Option<Vec<EffectAst>>, CardTextError> {
    use crate::cards::builders::ForEachEffectAst;
    let Some(shape) = for_each_shapes::parse_for_each_object_effect_shape(tokens) else {
        return Ok(None);
    };
    let filter_words = crate::lexer::token_word_refs(shape.filter_tokens);
    if filter_words.iter().any(|word| matches!(*word, "target" | "player" | "opponent")) {
        return Ok(None);
    }
    let Ok(filter) = parse_for_each_object_filter(shape.filter_tokens) else {
        return Ok(None);
    };
    let Ok(mut effects) = super::parse_effect_sentence_lexed(shape.effect_tokens) else {
        return Ok(None);
    };
    let alias = crate::util::helper_tag_for_tokens(tokens, "result_antecedent");
    let mut rebound = false;
    for effect in &mut effects {
        rebound |= rebind_outer_that_copy_sources(effect, &filter, &alias);
    }
    // Without an outer antecedent the ordinary consequence readers own it.
    if !rebound {
        return Ok(None);
    }
    let for_each = EffectAst::ForEach(ForEachEffectAst::ForEachObject { filter, effects });
    Ok(Some(vec![EffectAst::SnapshotLastObjectTag { into: alias }, for_each]))
}

/// Whether an object described by `reference` can never be one of the
/// objects `iterated` ranges over (an Aura can't be an iterated creature).
fn reference_names_object_outside_iteration(
    reference: &ObjectFilter,
    iterated: &ObjectFilter,
) -> bool {
    use crate::types::{CardType, Subtype};
    if iterated.card_types.is_empty() {
        return false;
    }
    if !reference.card_types.is_empty()
        && reference
            .card_types
            .iter()
            .all(|card_type| !iterated.card_types.contains(card_type))
    {
        return true;
    }
    let subtype_fits = |subtype: &Subtype, card_type: &CardType| match card_type {
        CardType::Creature | CardType::Kindred => subtype.is_creature_type(),
        CardType::Artifact => subtype.is_artifact_subtype(),
        CardType::Enchantment => subtype.is_enchantment_subtype(),
        CardType::Land => subtype.is_land_subtype(),
        _ => true,
    };
    !reference.subtypes.is_empty()
        && reference.subtypes.iter().all(|subtype| {
            iterated
                .card_types
                .iter()
                .all(|card_type| !subtype_fits(subtype, card_type))
        })
}

fn rebind_outer_that_copy_sources(
    effect: &mut EffectAst,
    iterated: &ObjectFilter,
    alias: &crate::tag::TagRef,
) -> bool {
    let mut rebound = false;
    if let EffectAst::SubjectVerb(SubjectVerbEffectAst {
        action: SubjectVerbActionAst::Tokens(TokenActionAst::CreateTokenCopy { source: TokenCopySourceAst::Target(source), .. }),
        ..
    }) = effect
        && let TargetAst::Object(filter, _, span) = source
        && filter.tagged_constraints.iter().any(|constraint| {
            constraint.relation == crate::filter::TaggedOpbjectRelation::IsTaggedObject
                && constraint.tag.as_str() == crate::tag::CompilerReferenceTag::It.as_str()
        })
        && reference_names_object_outside_iteration(filter, iterated)
    {
        let span = *span;
        *source = TargetAst::Tagged(alias.clone(), span);
        rebound = true;
    }
    for_each_nested_effects_mut(effect, true, |nested| {
        for inner in nested {
            rebound |= rebind_outer_that_copy_sources(inner, iterated, alias);
        }
    });
    rebound
}
