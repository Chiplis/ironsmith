use crate::word_primitives::WordWindows as _;
use winnow::combinator::{alt, eof, opt, repeat_till};
use crate::grammar::primitives::peek;
use winnow::error::{ContextError, ErrMode, ModalResult as WResult};
use winnow::prelude::*;
use winnow::token::any;

use crate::effect::ChoiceCount;
use crate::target::PlayerFilter;
use crate::types::CardType;

use super::super::lexer::{LexStream, OwnedLexToken, TokenKind, TokenWordView};
use super::{leaf, primitives};

#[path = "choices/object_shapes.rs"]
mod object_shapes;
pub use object_shapes::*;

#[path = "choices/typed_object_filters.rs"]
mod typed_object_filters;
pub use typed_object_filters::*;

#[path = "choices/type_phrases.rs"]
mod type_phrases;
pub use type_phrases::*;

#[path = "choices/sequence_shapes.rs"]
mod sequence_shapes;
pub use sequence_shapes::*;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChoiceClauseActor {
    Implicit,
    You,
    Opponent,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ChoiceClauseHeadShape<'a> {
    pub actor: ChoiceClauseActor,
    /// The authored choice clause beginning at `choose`/`chooses`.  Keeping
    /// the verb lets the shared type-phrase parsers consume the same surface
    /// for implicit, controller, and opponent choosers.
    pub choice_tokens: &'a [OwnedLexToken],
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChoiceClauseSeparator {
    And,
    Become,
    Then,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ChoiceClauseSeparatorSpan {
    pub first: usize,
    pub end: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ChoiceObjectCountSource {
    CardsDiscardedThisWay,
    ThatMany,
    /// A trailing authored count such as `for each card in their graveyard`.
    /// Keep the words typed at the grammar boundary; semantic lowering turns
    /// them into the same reusable `Value` used by every other for-each count.
    ForEach(Vec<String>),
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ChoiceObjectReferenceFacts {
    pub references_it: bool,
    pub references_container_it: bool,
    pub explicit_container_reference: bool,
    /// "from among them": the container is a previously referenced group of
    /// objects (exiled, milled, revealed), never a player's hand.
    pub references_object_group: bool,
    pub excludes_chosen_this_way: bool,
    /// "a creature at random this Aura can enchant" (Infectious Rage): the
    /// chosen object must be a legal host for the source Aura.
    pub source_aura_can_enchant: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChoiceObjectClauseShape {
    pub actor: ChoiceClauseActor,
    pub filter_words: Vec<String>,
    pub count: ChoiceCount,
    pub count_source: Option<ChoiceObjectCountSource>,
    pub references: ChoiceObjectReferenceFacts,
    pub filter_facts: ChoiceObjectFilterFacts,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ChoiceObjectClauseKind {
    Object(ChoiceObjectClauseShape),
    CardName,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChoiceObjectClauseSyntaxError {
    MissingObject,
    MissingFilter,
    UnsupportedFilter,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ChoicePlayerClauseShape {
    pub filter: PlayerFilter,
    pub random: bool,
    pub exclude_previous_choices: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChoicePlayerClauseSyntaxError {
    UnsupportedFilter,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ChoiceCardTypeRevealShape {
    pub count: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct ChoiceWordSpan {
    first: usize,
    end: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ContainerReferenceSuffix {
    FromIt,
    FromThem,
    /// "from among them": the looked-at or revealed group.
    FromAmongThem,
    InIt,
    InThem,
    FromThereIn,
}

pub fn parse_choice_clause_separator_tokens(
    tokens: &[OwnedLexToken],
    separator: ChoiceClauseSeparator,
) -> Option<ChoiceClauseSeparatorSpan> {
    let mut input = LexStream::new(tokens);
    let skipped = crate::grammar::primitives::take_leaf(
        &mut input,
        repeat_till(
            0..,
            any.void(),
            peek(choice_separator_lexed(separator)).void(),
        )
        .map(|((), ())| ())
        .take(),
    )?;
    let first = skipped.len();
    crate::grammar::primitives::take_leaf(&mut input, choice_separator_lexed(separator))?;
    Some(ChoiceClauseSeparatorSpan {
        first,
        end: tokens.len().checked_sub(input.len())?,
    })
}

pub fn parse_choice_object_clause_tokens(
    tokens: &[OwnedLexToken],
) -> Result<Option<ChoiceObjectClauseKind>, ChoiceObjectClauseSyntaxError> {
    let mut input = LexStream::new(tokens);
    let actor = match parse_choice_head_lexed.parse_next(&mut input) {
        Ok(actor) => actor,
        Err(_) => return Ok(None),
    };
    let consumed = tokens.len().saturating_sub(input.len());
    let body_tokens = trim_comma_edges(tokens.get(consumed..).unwrap_or_default());
    if body_tokens.is_empty() {
        return Err(ChoiceObjectClauseSyntaxError::MissingObject);
    }

    let mut words = TokenWordView::new(body_tokens)
        .to_word_refs()
        .into_iter()
        .map(str::to_string)
        .collect::<Vec<_>>();
    let mut count_source = strip_choice_count_suffix(&mut words);
    let mut references = ChoiceObjectReferenceFacts::default();
    let before_exclusion = words.len();
    references.excludes_chosen_this_way = strip_chosen_this_way_exclusion_suffix(&mut words);
    if references.excludes_chosen_this_way {
        // "that hasn't been chosen [this way]": the running exclusion of
        // the objects already chosen, read here.
        let view = TokenWordView::new(body_tokens);
        let start = view.map_word_to_token_start(words.len()).unwrap_or(body_tokens.len());
        let end = view
            .map_word_to_token_start(before_exclusion)
            .unwrap_or(body_tokens.len());
        crate::word_claims::claim_tokens(&body_tokens[start..end.max(start)]);
    }
    while let Some(suffix) = parse_container_reference_suffix(&words) {
        let removed = match suffix {
            ContainerReferenceSuffix::FromThereIn | ContainerReferenceSuffix::FromAmongThem => 3,
            ContainerReferenceSuffix::FromIt
            | ContainerReferenceSuffix::FromThem
            | ContainerReferenceSuffix::InIt
            | ContainerReferenceSuffix::InThem => 2,
        };
        words.truncate(words.len().saturating_sub(removed));
        references.references_it = true;
        references.references_container_it = true;
        references.explicit_container_reference = true;
        if suffix == ContainerReferenceSuffix::FromAmongThem {
            references.references_object_group = true;
        }
    }

    let refs = string_word_refs(&words);
    let mut count = ChoiceCount::exactly(1);
    if phrase_is_prefix(&refs, &["up", "to", "that", "many"]) {
        count = ChoiceCount::up_to_dynamic_x();
        count_source = Some(ChoiceObjectCountSource::ThatMany);
        let end=TokenWordView::new(body_tokens).map_word_to_token_start(4).unwrap_or(body_tokens.len());
        crate::word_claims::claim_tokens(&body_tokens[..end]);
        words.drain(..4);
    } else if phrase_is_prefix(&refs, &["that", "many"]) {
        count = ChoiceCount::dynamic_x();
        count_source = Some(ChoiceObjectCountSource::ThatMany);
        let end=TokenWordView::new(body_tokens).map_word_to_token_start(2).unwrap_or(body_tokens.len());
        crate::word_claims::claim_tokens(&body_tokens[..end]);
        words.drain(..2);
    } else if let Some(parsed) = leaf::parse_leaf_choice_count_prefix_tokens(body_tokens) {
        // Read the authored count operand, not detached word copies. Token
        // primitives retain exact ownership of "up to", its amount and
        // other supported cardinality syntax in every enclosing program.
        count = parsed.count;
        let count_words=TokenWordView::new(&body_tokens[..parsed.consumed]).word_refs().len();
        words.drain(..count_words);
    } else if parse_leading_article(&refs) {
        words.drain(..1);
    }
    let mut read_at_random = false;
    while let Some(span) = parse_random_modifier_span(&string_word_refs(&words)) {
        count = count.at_random();
        words.drain(span.first..span.end);
        read_at_random = true;
    }
    if read_at_random {
        // "at random": the random choice this count carries.
        for pair in tokens.windows(2) {
            if pair[0].as_word() == Some("at") && pair[1].as_word() == Some("random") {
                crate::word_claims::claim_tokens(pair);
            }
        }
    }
    // "a different nonland card": different from every card already chosen
    // by this choice (CR 608.2c), the same running exclusion as "that
    // hasn't been chosen".
    if phrase_is_prefix(&string_word_refs(&words), &["different"]) && words.len() > 1 {
        words.drain(..1);
        references.excludes_chosen_this_way = true;
    }
    if merge_from_among_pool(&mut words) {
        // "from among [the] <noun>": the restated pool noun the merge folded
        // into the filter (the words above are copies).
        for (index, token) in tokens.iter().enumerate() {
            if token.as_word() == Some("from")
                && tokens.get(index + 1).is_some_and(|next| next.as_word() == Some("among"))
            {
                let mut end = index + 2;
                if tokens.get(end).is_some_and(|next| next.as_word() == Some("the")) {
                    end += 1;
                }
                if tokens.get(end).is_some_and(|next| {
                    matches!(next.as_word(), Some("permanents" | "cards" | "creatures"))
                }) {
                    crate::word_claims::claim_tokens(&tokens[index..=end]);
                }
                break;
            }
        }
    }
    if parse_aura_eligibility_suffix(&words) {
        words.truncate(words.len().saturating_sub(4));
        // The relative pronoun of "a creature that this Aura could enchant"
        // belongs to the eligibility clause, not the noun phrase.
        if words.len() > 1 && words.last().is_some_and(|word| word.as_str() == "that") {
            words.pop();
        }
        references.source_aura_can_enchant = true;
        // "[that] this Aura can enchant": the eligibility clause read here.
        let words_of = crate::lexer::parser_token_word_refs(body_tokens);
        if let Some(at) = words_of.windows(4).rposition(|window| {
            matches!(window[0], "this" | "that")
                && matches!(window[1], "aura" | "card")
                && matches!(window[2], "can" | "could")
                && window[3] == "enchant"
        }) {
            let view = TokenWordView::new(body_tokens);
            let start = if at > 0 && words_of[at - 1] == "that" { at - 1 } else { at };
            let first = view.map_word_to_token_start(start).unwrap_or(body_tokens.len());
            let end = view.map_word_to_token_start(at + 4).unwrap_or(body_tokens.len());
            crate::word_claims::claim_tokens(&body_tokens[first..end.max(first)]);
        }
    }
    match &count_source {
        Some(ChoiceObjectCountSource::CardsDiscardedThisWay) => {
            count = ChoiceCount::dynamic_x();
        }
        Some(ChoiceObjectCountSource::ForEach(_)) if count.is_single() => {
            count = ChoiceCount::dynamic_x();
        }
        Some(ChoiceObjectCountSource::ForEach(count_words)) => {
            // `two objects for each ...` is multiplicative, which is not the
            // same cardinality as a single dynamic-X choice. Leave that shape
            // to the repeat-effect family instead of silently weakening it.
            words.extend(count_words.iter().cloned());
            count_source = None;
        }
        Some(ChoiceObjectCountSource::ThatMany) | None => {}
    }
    if words.is_empty() {
        return Err(ChoiceObjectClauseSyntaxError::MissingFilter);
    }
    if parse_card_name_suffix(&words) {
        return Ok(Some(ChoiceObjectClauseKind::CardName));
    }

    // "of them" / "of those": the tagged antecedent the choice reads from.
    // The words above are copies, so claim the authored pair.
    let claim_of_reference = || {
        for pair in tokens.windows(2) {
            if pair[0].as_word() == Some("of") && matches!(pair[1].as_word(), Some("them" | "those")) {
                crate::word_claims::claim_tokens(pair);
                break;
            }
        }
    };
    if parse_tagged_choice_whole(&words) {
        claim_of_reference();
        references.references_it = true;
        // "one of them": the referenced group, read on word copies.
        crate::word_claims::claim_copied_words(
            &crate::lexer::parser_token_word_refs(body_tokens),
            &words,
        );
        words = vec!["card".to_string()];
    } else if words.len() > 2 && parse_tagged_reference_prefix(&words) {
        claim_of_reference();
        references.references_it = true;
        if parse_tagged_cards_whole(&words) {
            references.references_container_it = true;
        }
        crate::word_claims::claim_copied_words(
            &crate::lexer::parser_token_word_refs(body_tokens),
            &words[..2],
        );
        words.drain(..2);
    }
    while let Some(span) = parse_embedded_container_reference_span(&string_word_refs(&words)) {
        references.references_it = true;
        references.references_container_it = true;
        references.explicit_container_reference = true;
        words.drain(span.first..span.end);
    }

    let filter_facts = parse_choice_object_filter_facts_words(&string_word_refs(&words));
    Ok(Some(ChoiceObjectClauseKind::Object(
        ChoiceObjectClauseShape {
            actor,
            filter_words: words,
            count,
            count_source,
            references,
            filter_facts,
        },
    )))
}

pub fn parse_choice_clause_head_tokens(
    tokens: &[OwnedLexToken],
) -> Option<ChoiceClauseHeadShape<'_>> {
    let mut input = LexStream::new(tokens);
    let actor = crate::grammar::primitives::take_leaf(&mut input, parse_choice_head_lexed)?;
    let actor_token_count = match actor {
        ChoiceClauseActor::Implicit => 0,
        ChoiceClauseActor::You => 1,
        ChoiceClauseActor::Opponent => 2,
    };
    Some(ChoiceClauseHeadShape {
        actor,
        choice_tokens: tokens.get(actor_token_count..)?,
    })
}

pub fn parse_choice_player_clause_tokens(
    tokens: &[OwnedLexToken],
) -> Result<Option<ChoicePlayerClauseShape>, ChoicePlayerClauseSyntaxError> {
    let mut input = LexStream::new(tokens);
    if parse_choice_head_lexed.parse_next(&mut input).is_err() {
        return Ok(None);
    }

    let exclude_previous_choices = parse_choice_player_ordinal_prefix_lexed(&mut input);
    let base = match parse_choice_player_base_lexed.parse_next(&mut input) {
        Ok(base) => base,
        Err(_) => return Ok(None),
    };
    let random = opt(primitives::phrase(&["at", "random"]))
        .parse_next(&mut input)
        .is_ok_and(|value| value.is_some());
    let filter = match base {
        ChoicePlayerBase::Opponent => alt((
            parse_opponent_controlled_count_tail_lexed,
            parse_opponent_most_life_among_opponents_tail_lexed,
            parse_opponent_not_attacked_by_source_last_combat_tail_lexed,
            eof.value(PlayerFilter::Opponent),
        ))
        .parse_next(&mut input)
        .map_err(|_| ChoicePlayerClauseSyntaxError::UnsupportedFilter)?,
        ChoicePlayerBase::Player => parse_choice_player_filter_tail_lexed
            .parse_next(&mut input)
            .map_err(|_| ChoicePlayerClauseSyntaxError::UnsupportedFilter)?,
    };

    Ok(Some(ChoicePlayerClauseShape {
        filter,
        random,
        exclude_previous_choices,
    }))
}

pub fn parse_choice_card_type_reveal_shape_words(
    first: &[&str],
    second: &[&str],
) -> Option<ChoiceCardTypeRevealShape> {
    let mut first_input: primitives::WordSliceInput<'_> = first;
    crate::grammar::primitives::take_leaf(
        &mut first_input,
        repeat_till(
            0..,
            any.void(),
            peek(alt((
                primitives::word_slice_exact("choose"),
                primitives::word_slice_exact("chooses"),
            )))
            .void(),
        )
        .map(|((), ())| ()),
    )?;
    crate::grammar::primitives::take_leaf(
        &mut first_input,
        alt((
            primitives::word_slice_exact("choose"),
            primitives::word_slice_exact("chooses"),
        )),
    )?;
    crate::grammar::primitives::take_leaf(
        &mut first_input,
        opt(alt((
            primitives::word_slice_exact("a"),
            primitives::word_slice_exact("an"),
            primitives::word_slice_exact("the"),
        ))),
    )?;
    crate::grammar::primitives::take_leaf(&mut first_input, word_phrase(&["card", "type"]))?;
    crate::grammar::primitives::take_leaf(
        &mut first_input,
        word_phrase(&["then", "reveal", "the", "top"]),
    )?;
    let parsed_count = leaf::parse_leaf_number_prefix_words(first_input)?.into_fixed()?;
    first_input = first_input.get(parsed_count.1..)?;
    crate::grammar::primitives::take_leaf(
        &mut first_input,
        alt((
            primitives::word_slice_exact("card"),
            primitives::word_slice_exact("cards"),
        )),
    )?;
    word_phrase_at_end(first_input, &["of", "your", "library"])?;

    let mut second_input: primitives::WordSliceInput<'_> = second;
    crate::grammar::primitives::take_leaf(
        &mut second_input,
        alt((
            primitives::word_slice_exact("put"),
            primitives::word_slice_exact("puts"),
        )),
    )?;
    word_phrase_occurs(second, &["chosen", "type"])?;
    word_phrase_occurs(second, &["revealed", "this", "way"])?;
    word_phrase_occurs(second, &["into", "your", "hand"])?;
    word_phrase_occurs(second, &["bottom", "of", "your", "library"])?;

    Some(ChoiceCardTypeRevealShape {
        count: parsed_count.0,
    })
}

fn parse_choice_head_lexed<'a>(input: &mut LexStream<'a>) -> WResult<ChoiceClauseActor> {
    let actor = opt(alt((
        primitives::phrase(&["an", "opponent"]).value(ChoiceClauseActor::Opponent),
        primitives::kw("you").value(ChoiceClauseActor::You),
    )))
    .map(|actor| actor.unwrap_or(ChoiceClauseActor::Implicit))
    .parse_next(input)?;
    alt((primitives::kw("choose"), primitives::kw("chooses"))).parse_next(input)?;
    Ok(actor)
}

#[cfg(test)]
#[path = "choices_inline_choice_clause_head_tests.rs"]
mod choice_clause_head_tests;

fn choice_separator_lexed<'a>(
    separator: ChoiceClauseSeparator,
) -> impl Parser<LexStream<'a>, (), ErrMode<ContextError>> {
    move |input: &mut LexStream<'a>| match separator {
        ChoiceClauseSeparator::And => primitives::kw("and").void().parse_next(input),
        ChoiceClauseSeparator::Become => alt((primitives::kw("become"), primitives::kw("becomes")))
            .void()
            .parse_next(input),
        ChoiceClauseSeparator::Then => primitives::kw("then").void().parse_next(input),
    }
}

fn trim_comma_edges(mut tokens: &[OwnedLexToken]) -> &[OwnedLexToken] {
    while tokens
        .first()
        .is_some_and(|token| token.kind == TokenKind::Comma)
    {
        tokens = &tokens[1..];
    }
    while tokens
        .last()
        .is_some_and(|token| token.kind == TokenKind::Comma)
    {
        tokens = &tokens[..tokens.len().saturating_sub(1)];
    }
    tokens
}

fn string_word_refs(words: &[String]) -> Vec<&str> {
    words.iter().map(String::as_str).collect()
}

fn strip_discarded_this_way_count_suffix(
    words: &mut Vec<String>,
) -> Option<ChoiceObjectCountSource> {
    let refs = string_word_refs(words);
    let tail = refs.get(refs.len().checked_sub(6)?..)?;
    let mut input: primitives::WordSliceInput<'_> = tail;
    crate::grammar::primitives::take_leaf(
        &mut input,
        (
            primitives::word_slice_exact("for"),
            primitives::word_slice_exact("each"),
            alt((
                primitives::word_slice_exact("card"),
                primitives::word_slice_exact("cards"),
            )),
            primitives::word_slice_exact("discarded"),
            primitives::word_slice_exact("this"),
            primitives::word_slice_exact("way"),
            primitives::word_slice_eof,
        ),
    )?;
    words.truncate(words.len().saturating_sub(6));
    Some(ChoiceObjectCountSource::CardsDiscardedThisWay)
}

fn strip_choice_count_suffix(words: &mut Vec<String>) -> Option<ChoiceObjectCountSource> {
    if let Some(source) = strip_discarded_this_way_count_suffix(words) {
        return Some(source);
    }

    let count_start = crate::slice_primitives::find_last_window_by(words, 2, |pair| {
        pair[0] == "for" && pair[1] == "each"
    })?;
    if count_start == 0 || count_start + 2 >= words.len() {
        return None;
    }
    let count_words = words[count_start..].to_vec();
    words.truncate(count_start);
    Some(ChoiceObjectCountSource::ForEach(count_words))
}

fn strip_chosen_this_way_exclusion_suffix(words: &mut Vec<String>) -> bool {
    const SUFFIXES: &[&[&str]] = &[
        &["that", "hasnt", "been", "chosen", "this", "way"],
        &["that", "hasn't", "been", "chosen", "this", "way"],
        &["that", "has", "not", "been", "chosen", "this", "way"],
        &["that", "wasnt", "chosen", "this", "way"],
        &["that", "wasn't", "chosen", "this", "way"],
        &["that", "was", "not", "chosen", "this", "way"],
        &["not", "chosen", "this", "way"],
        // "a creature card in your graveyard that hasn't been chosen"
        // (Rejoin the Fight): the same running exclusion of the cards
        // chosen so far by this choice.
        &["that", "hasnt", "been", "chosen"],
        &["that", "hasn't", "been", "chosen"],
        &["that", "has", "not", "been", "chosen"],
    ];
    let Some(suffix) = SUFFIXES.iter().find(|suffix| {
        words
            .get(words.len().saturating_sub(suffix.len())..)
            .is_some_and(|tail| tail.iter().map(String::as_str).eq(suffix.iter().copied()))
    }) else {
        return false;
    };
    words.truncate(words.len().saturating_sub(suffix.len()));
    true
}

fn parse_container_reference_suffix(words: &[String]) -> Option<ContainerReferenceSuffix> {
    let refs = string_word_refs(words);
    if let Some(tail) = refs.get(refs.len().checked_sub(3)?..)
        && phrase_is_whole(tail, &["from", "there", "in"])
    {
        return Some(ContainerReferenceSuffix::FromThereIn);
    }
    if let Some(tail) = refs.get(refs.len().checked_sub(3)?..)
        && phrase_is_whole(tail, &["from", "among", "them"])
    {
        return Some(ContainerReferenceSuffix::FromAmongThem);
    }
    let tail = refs.get(refs.len().checked_sub(2)?..)?;
    for (phrase, suffix) in [
        (&["from", "it"][..], ContainerReferenceSuffix::FromIt),
        (&["from", "them"][..], ContainerReferenceSuffix::FromThem),
        (&["in", "it"][..], ContainerReferenceSuffix::InIt),
        (&["in", "them"][..], ContainerReferenceSuffix::InThem),
    ] {
        if phrase_is_whole(tail, phrase) {
            return Some(suffix);
        }
    }
    None
}

/// "up to one permanent with mana value 3 or greater from among permanents
/// your opponents control": the pool restates the chosen noun with a player
/// relation, which then restricts the choice. The relation is moved next to
/// the noun ("permanent your opponents control with mana value 3 or
/// greater") so the ordinary object-filter grammar reads one filter.
fn merge_from_among_pool(words: &mut Vec<String>) -> bool {
    let refs = string_word_refs(words);
    let Some(from) = refs
        .word_windows(2)
        .position(|pair| pair[0] == "from" && pair[1] == "among")
    else {
        return false;
    };
    let mut pool_start = from + 2;
    if refs.get(pool_start) == Some(&"the") {
        pool_start += 1;
    }
    if !matches!(refs.get(pool_start), Some(&("permanents" | "cards" | "creatures"))) {
        return false;
    }
    let relation = refs[pool_start + 1..]
        .iter()
        .map(|word| word.to_string())
        .collect::<Vec<_>>();
    if relation.is_empty() {
        return false;
    }
    let head = refs[..from].iter().map(|word| word.to_string()).collect::<Vec<_>>();
    let insert_at = head
        .iter()
        .position(|word| word == "with")
        .unwrap_or(head.len());
    let mut merged = head[..insert_at].to_vec();
    merged.extend(relation);
    merged.extend(head[insert_at..].iter().cloned());
    *words = merged;
    true
}

fn parse_leading_article(words: &[&str]) -> bool {
    let mut input: primitives::WordSliceInput<'_> = words;
    alt((
        primitives::word_slice_exact("a"),
        primitives::word_slice_exact("an"),
        primitives::word_slice_exact("the"),
    ))
    .parse_next(&mut input)
    .is_ok()
}

fn parse_random_modifier_span(words: &[&str]) -> Option<ChoiceWordSpan> {
    parse_specific_phrase_span(words, &["at", "random"])
}

fn parse_embedded_container_reference_span(words: &[&str]) -> Option<ChoiceWordSpan> {
    let mut input: primitives::WordSliceInput<'_> = words;
    let skipped = crate::grammar::primitives::take_leaf(
        &mut input,
        repeat_till(
            0..,
            any.void(),
            peek(alt((
                word_phrase(&["from", "it"]),
                word_phrase(&["from", "them"]),
                word_phrase(&["in", "it"]),
                word_phrase(&["in", "them"]),
            )))
            .void(),
        )
        .map(|((), ())| ())
        .take(),
    )?;
    crate::grammar::primitives::take_leaf(
        &mut input,
        alt((
            word_phrase(&["from", "it"]),
            word_phrase(&["from", "them"]),
            word_phrase(&["in", "it"]),
            word_phrase(&["in", "them"]),
        )),
    )?;
    Some(ChoiceWordSpan {
        first: skipped.len(),
        end: words.len().checked_sub(input.len())?,
    })
}

fn parse_specific_phrase_span(
    words: &[&str],
    phrase: &'static [&'static str],
) -> Option<ChoiceWordSpan> {
    let mut input: primitives::WordSliceInput<'_> = words;
    let skipped = crate::grammar::primitives::take_leaf(
        &mut input,
        repeat_till(0.., any.void(), peek(word_phrase(phrase)).void())
            .map(|((), ())| ())
            .take(),
    )?;
    crate::grammar::primitives::take_leaf(&mut input, word_phrase(phrase))?;
    Some(ChoiceWordSpan {
        first: skipped.len(),
        end: words.len().checked_sub(input.len())?,
    })
}

fn parse_aura_eligibility_suffix(words: &[String]) -> bool {
    let refs = string_word_refs(words);
    let Some(tail) = refs.get(refs.len().checked_sub(4).unwrap_or(usize::MAX)..) else {
        return false;
    };
    [
        &["this", "aura", "can", "enchant"][..],
        &["this", "aura", "could", "enchant"][..],
        &["that", "aura", "can", "enchant"][..],
        &["that", "aura", "could", "enchant"][..],
        // "a creature that this card could enchant" (Takklemaggot): the
        // Aura names itself as a card while it is in the graveyard.
        &["this", "card", "can", "enchant"][..],
        &["this", "card", "could", "enchant"][..],
    ]
    .into_iter()
    .any(|phrase| phrase_is_whole(tail, phrase))
}

fn parse_card_name_suffix(words: &[String]) -> bool {
    let refs = string_word_refs(words);
    refs.get(refs.len().checked_sub(2).unwrap_or(usize::MAX)..)
        .is_some_and(|tail| phrase_is_whole(tail, &["card", "name"]))
}

fn parse_tagged_choice_whole(words: &[String]) -> bool {
    let refs = string_word_refs(words);
    phrase_is_whole(&refs, &["of", "them"]) || phrase_is_whole(&refs, &["of", "those"])
}

fn parse_tagged_reference_prefix(words: &[String]) -> bool {
    let refs = string_word_refs(words);
    phrase_is_prefix(&refs, &["of", "them"]) || phrase_is_prefix(&refs, &["of", "those"])
}

fn parse_tagged_cards_whole(words: &[String]) -> bool {
    let refs = string_word_refs(words);
    phrase_is_whole(&refs, &["of", "those", "card"])
        || phrase_is_whole(&refs, &["of", "those", "cards"])
}

fn parse_choice_player_ordinal_prefix_lexed(input: &mut LexStream<'_>) -> usize {
    let mut excluded = 0usize;
    loop {
        let mut probe = input.clone();
        let parsed = alt((
            alt((
                primitives::kw("a"),
                primitives::kw("an"),
                primitives::kw("the"),
            ))
            .value(0usize),
            alt((primitives::kw("other"), primitives::kw("another"))).value(
                ironsmith_compiler_semantic::model::ast::ANOTHER_PLAYER_CHOICE,
            ),
            primitives::kw("different").value(
                ironsmith_compiler_semantic::model::ast::DISTINCT_FROM_EVERY_PRIOR_PLAYER_CHOICE,
            ),
            primitives::kw("second").value(1usize),
            primitives::kw("third").value(2usize),
        ))
        .parse_next(&mut probe);
        let Ok(parsed) = parsed else {
            break;
        };
        excluded = excluded.max(parsed);
        *input = probe;
    }
    excluded
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ChoicePlayerBase {
    Player,
    Opponent,
}

fn parse_choice_player_base_lexed<'a>(input: &mut LexStream<'a>) -> WResult<ChoicePlayerBase> {
    alt((
        primitives::kw("player").value(ChoicePlayerBase::Player),
        alt((primitives::kw("opponent"), primitives::kw("opponents")))
            .value(ChoicePlayerBase::Opponent),
        // "choose one of your opponents" (Goblin Festival) names one opponent.
        primitives::phrase(&["one", "of", "your", "opponents"]).value(ChoicePlayerBase::Opponent),
    ))
    .parse_next(input)
}

fn parse_opponent_controlled_count_tail_lexed(input: &mut LexStream<'_>) -> WResult<PlayerFilter> {
    primitives::phrase(&["who", "controls", "more"]).parse_next(input)?;
    let card_type = alt((
        primitives::kw("lands").value(CardType::Land),
        primitives::kw("creatures").value(CardType::Creature),
        primitives::kw("artifacts").value(CardType::Artifact),
        primitives::kw("enchantments").value(CardType::Enchantment),
        primitives::kw("planeswalkers").value(CardType::Planeswalker),
        primitives::kw("battles").value(CardType::Battle),
    ))
    .parse_next(input)?;
    primitives::phrase(&["than", "you"]).parse_next(input)?;
    eof.parse_next(input)?;
    Ok(PlayerFilter::OpponentWithMoreControlledObjectsThan {
        player: Box::new(PlayerFilter::You),
        filter: Box::new(crate::ObjectFilter::default().with_type(card_type)),
        fewer: false,
        as_you_activate: false,
        minimum_difference: 0,
    })
}

/// "an opponent with the most life [or tied for most life] among your
/// opponents" (The Master, Gallifrey's End; Galactus): every opponent tied
/// for the highest life total among your opponents is eligible.
fn parse_opponent_most_life_among_opponents_tail_lexed(
    input: &mut LexStream<'_>,
) -> WResult<PlayerFilter> {
    primitives::kw("with").parse_next(input)?;
    opt(primitives::kw("the")).parse_next(input)?;
    alt((
        primitives::phrase(&["most", "life"]),
        primitives::phrase(&["highest", "life", "total"]),
    )).parse_next(input)?;
    opt(primitives::phrase(&["or", "tied", "for", "most", "life"])).parse_next(input)?;
    primitives::phrase(&["among", "your", "opponents"]).parse_next(input)?;
    eof.parse_next(input)?;
    Ok(PlayerFilter::MostLifeTiedAmong {
        base: Box::new(PlayerFilter::Opponent),
    })
}

/// "choose an opponent at random that this creature didn't attack during your
/// last combat" (Territorial Hellkite): every opponent except the players the
/// source attacked in its controller's most recent combat.
fn parse_opponent_not_attacked_by_source_last_combat_tail_lexed(
    input: &mut LexStream<'_>,
) -> WResult<PlayerFilter> {
    primitives::phrase(&["that", "this", "creature", "didn't", "attack"]).parse_next(input)?;
    primitives::phrase(&["during", "your", "last", "combat"]).parse_next(input)?;
    eof.parse_next(input)?;
    Ok(PlayerFilter::excluding(
        PlayerFilter::Opponent,
        PlayerFilter::TaggedPlayer(
            ironsmith_core::tag::SOURCE_ATTACKED_DURING_YOUR_LAST_COMBAT_TAG.into(),
        ),
    ))
}

/// The complete player phrase "an opponent with the most life among your
/// opponents" outside a choice clause (Galactus's attack requirement).
pub fn parse_opponent_with_most_life_among_opponents_tokens(
    tokens: &[OwnedLexToken],
) -> Option<PlayerFilter> {
    primitives::probe_all(
        tokens,
        |input: &mut LexStream<'_>| -> WResult<PlayerFilter> {
            alt((primitives::kw("an"), primitives::kw("a"))).parse_next(input)?;
            primitives::kw("opponent").parse_next(input)?;
            parse_opponent_most_life_among_opponents_tail_lexed(input)
        },
        "opponent-with-most-life-among-opponents",
    )
}

fn controlled_count_card_type_lexed(input: &mut LexStream<'_>) -> WResult<CardType> {
    alt((
        primitives::kw("lands").value(CardType::Land),
        primitives::kw("creatures").value(CardType::Creature),
        primitives::kw("artifacts").value(CardType::Artifact),
        primitives::kw("enchantments").value(CardType::Enchantment),
        primitives::kw("planeswalkers").value(CardType::Planeswalker),
        primitives::kw("battles").value(CardType::Battle),
    ))
    .parse_next(input)
}

fn target_opponent_with_more_controlled_as_you_activate_lexed(
    input: &mut LexStream<'_>,
) -> WResult<PlayerFilter> {
    primitives::phrase(&["target", "opponent", "who", "controls", "more"]).parse_next(input)?;
    let card_type = controlled_count_card_type_lexed.parse_next(input)?;
    primitives::phrase(&["than", "you"]).parse_next(input)?;
    opt(primitives::kw("do")).parse_next(input)?;
    primitives::phrase(&["as", "you", "activate", "this", "ability"]).parse_next(input)?;
    primitives::sentence_end().parse_next(input)?;
    Ok(PlayerFilter::Target(Box::new(
        PlayerFilter::OpponentWithMoreControlledObjectsThan {
            player: Box::new(PlayerFilter::You),
            filter: Box::new(crate::ObjectFilter::default().with_type(card_type)),
            fewer: false,
            as_you_activate: true,
            minimum_difference: 0,
        },
    )))
}

/// "target opponent who controls more creatures than you do as you activate
/// this ability" (Keeper of the Beasts): a target player whose comparison is
/// checked only when the target is chosen (CR 601.2c via 602.2b).
pub fn parse_target_opponent_with_more_controlled_as_you_activate_tokens(
    tokens: &[OwnedLexToken],
) -> Option<PlayerFilter> {
    target_opponent_with_more_controlled_as_you_activate_lexed
        .parse(LexStream::new(tokens))
        .ok()
        .or_else(|| {
            target_opponent_with_graveyard_margin_as_you_activate_lexed
                .parse(LexStream::new(tokens))
                .ok()
        })
}

/// "target opponent who has at least two fewer creature cards in their
/// graveyard than you do as you activate this ability" (Keeper of the Dead):
/// each player's count is the matching cards they own in that graveyard; the
/// margin and comparison are checked as the target is chosen.
fn target_opponent_with_graveyard_margin_as_you_activate_lexed(
    input: &mut LexStream<'_>,
) -> WResult<PlayerFilter> {
    primitives::phrase(&["target", "opponent", "who", "has"]).parse_next(input)?;
    let margin = opt((primitives::phrase(&["at", "least"]), primitives::number_token))
        .map(|margin| margin.map_or(0, |(_, margin)| margin))
        .parse_next(input)?;
    let fewer = alt((
        primitives::kw("fewer").value(true),
        primitives::kw("more").value(false),
    ))
    .parse_next(input)?;
    let card_type = alt((
        primitives::kw("creature").value(CardType::Creature),
        primitives::kw("land").value(CardType::Land),
        primitives::kw("artifact").value(CardType::Artifact),
        primitives::kw("enchantment").value(CardType::Enchantment),
        primitives::kw("instant").value(CardType::Instant),
        primitives::kw("sorcery").value(CardType::Sorcery),
    ))
    .parse_next(input)?;
    primitives::phrase(&["cards", "in", "their", "graveyard", "than", "you"]).parse_next(input)?;
    opt(primitives::kw("do")).parse_next(input)?;
    primitives::phrase(&["as", "you", "activate", "this", "ability"]).parse_next(input)?;
    primitives::sentence_end().parse_next(input)?;
    let mut filter = crate::ObjectFilter::default().with_type(card_type);
    filter.zone = Some(crate::Zone::Graveyard);
    Ok(PlayerFilter::Target(Box::new(
        PlayerFilter::OpponentWithMoreControlledObjectsThan {
            player: Box::new(PlayerFilter::You),
            filter: Box::new(filter),
            fewer,
            as_you_activate: true,
            minimum_difference: margin,
        },
    )))
}

fn parse_choice_player_filter_tail_lexed<'a>(input: &mut LexStream<'a>) -> WResult<PlayerFilter> {
    alt((
        (
            primitives::kw("with"),
            opt(primitives::kw("the")),
            primitives::phrase(&["most", "life", "or", "tied", "for", "most", "life"]),
            eof,
        )
            .value(PlayerFilter::MostLifeTied),
        (
            alt((primitives::kw("who"), primitives::kw("that"))),
            primitives::kw("cast"),
            primitives::phrase(&["one", "or", "more"]),
            parse_card_type_lexed,
            alt((primitives::kw("spell"), primitives::kw("spells"))),
            primitives::phrase(&["this", "turn"]),
            eof,
        )
            .map(|(_, _, _, card_type, _, _, _)| PlayerFilter::CastCardTypeThisTurn(card_type)),
        eof.value(PlayerFilter::Any),
    ))
    .parse_next(input)
}

fn parse_card_type_lexed(input: &mut LexStream<'_>) -> WResult<CardType> {
    alt((
        primitives::kw("artifact").value(CardType::Artifact),
        primitives::kw("battle").value(CardType::Battle),
        primitives::kw("creature").value(CardType::Creature),
        primitives::kw("enchantment").value(CardType::Enchantment),
        primitives::kw("instant").value(CardType::Instant),
        primitives::kw("kindred").value(CardType::Kindred),
        primitives::kw("land").value(CardType::Land),
        primitives::kw("planeswalker").value(CardType::Planeswalker),
        primitives::kw("sorcery").value(CardType::Sorcery),
    ))
    .parse_next(input)
}

fn word_phrase<'a>(
    expected: &'static [&'static str],
) -> impl Parser<primitives::WordSliceInput<'a>, (), ErrMode<ContextError>> {
    move |input: &mut primitives::WordSliceInput<'a>| {
        for word in expected {
            primitives::word_slice_exact(word)
                .void()
                .parse_next(input)?;
        }
        Ok(())
    }
}

fn word_phrase_at_end(words: &[&str], expected: &'static [&'static str]) -> Option<()> {
    let mut input: primitives::WordSliceInput<'_> = words;
    crate::grammar::primitives::take_leaf(
        &mut input,
        repeat_till(0.., any.void(), peek((word_phrase(expected), eof)).void()).map(|((), ())| ()),
    )?;
    crate::grammar::primitives::take_leaf(&mut input, word_phrase(expected))?;
    input.is_empty().then_some(())
}

fn word_phrase_occurs(words: &[&str], expected: &'static [&'static str]) -> Option<()> {
    let mut input: primitives::WordSliceInput<'_> = words;
    crate::grammar::primitives::take_leaf(
        &mut input,
        repeat_till(0.., any.void(), peek(word_phrase(expected)).void()).map(|((), ())| ()),
    )?;
    word_phrase(expected).parse_next(&mut input).ok()
}

fn phrase_is_whole(words: &[&str], expected: &'static [&'static str]) -> bool {
    primitives::parse_full_word_slice(words, word_phrase(expected)).is_some()
}

fn phrase_is_prefix(words: &[&str], expected: &'static [&'static str]) -> bool {
    let mut input: primitives::WordSliceInput<'_> = words;
    word_phrase(expected).parse_next(&mut input).is_ok()
}

#[cfg(test)]
#[path = "choices_inline_tests_2.rs"]
mod tests;
