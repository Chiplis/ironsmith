use winnow::combinator::repeat;
use winnow::error::ModalResult as WResult;
use winnow::prelude::*;
use winnow::token::any;

use crate::cards::builders::InsteadSemantics;

use super::super::super::lexer::{LexStream, OwnedLexToken};
use super::super::primitives;

const THE_NEXT_TIME: &[&str] = &["the", "next", "time"];
const COUNTERED_THIS_WAY: &[&str] = &["countered", "this", "way"];
const INSTEAD_OF: &[&str] = &["instead", "of"];
const GRAVEYARD: &[&str] = &["graveyard"];
const INSTEAD_OF_PUTTING_IT_INTO: &[&str] = &["instead", "of", "putting", "it", "into"];
const INSTEAD_OF_PUTTING_THEM_INTO: &[&str] = &["instead", "of", "putting", "them", "into"];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InsteadFollowupShape {
    pub semantics: InsteadSemantics,
    pub conditional_intro: bool,
    pub leading_instead_surface: bool,
    /// "until end of turn instead" (Take the Fall).
    pub repeated_duration_surface: bool,
}

pub fn parse_instead_followup_semantics_lexed<'a>(
    input: &mut LexStream<'a>,
) -> WResult<InsteadSemantics> {
    let tokens: Vec<&OwnedLexToken> = repeat(0.., any).parse_next(input)?;
    let would_outside_conditional_head = would_outside_conditional_head(&tokens);
    let words = tokens
        .into_iter()
        .filter_map(|token| token.as_word().map(|_| token.parser_text()))
        .collect::<Vec<_>>();
    Ok(classify_instead_words(&words, would_outside_conditional_head))
}

/// "If this spell was kicked, prevent the next 4 damage that would be dealt
/// to that permanent or player this turn instead." (Orim's Touch): the
/// "would" belongs to the replacing prevention, not to a future event the
/// sentence watches. A future replacement names its event in the conditional
/// head ("If a creature would die this turn, ..."). True when a leading-if
/// head ends at a comma without "would" and "would" occurs only after it.
fn would_outside_conditional_head(tokens: &[&OwnedLexToken]) -> bool {
    let Some(if_idx) = tokens.iter().position(|token| token.matches_word("if")) else {
        return false;
    };
    let Some(comma_offset) = tokens[if_idx..].iter().position(|token| token.is_comma()) else {
        return false;
    };
    let head = &tokens[if_idx..if_idx + comma_offset];
    !tokens[..if_idx + comma_offset]
        .iter()
        .any(|token| token.matches_word("would"))
        && !head.is_empty()
}

/// Classifying the follow-up only inspects it; the reading that commits
/// claims what it reads.
pub fn classify_instead_followup_semantics_tokens(tokens: &[OwnedLexToken]) -> InsteadSemantics {
    crate::word_claims::probe_only(|| classify_instead_followup_semantics_tokens_inner(tokens))
}

fn classify_instead_followup_semantics_tokens_inner(tokens: &[OwnedLexToken]) -> InsteadSemantics {
    if tokens.iter().any(|token| token.kind == crate::lexer::TokenKind::Quote) {
        // A quoted granted ability owns its own replacement semantics.
        // It must not turn the enclosing grant into a self-replacement.
        let mut quoted = false;
        let outer: Vec<_> = tokens.iter().filter_map(|token| {
            if token.kind == crate::lexer::TokenKind::Quote {
                quoted = !quoted;
                None
            } else if quoted { None } else { Some(token.clone()) }
        }).collect();
        return classify_instead_followup_semantics_tokens_inner(&outer);
    }
    // A spell's eventual resolution destination is a future zone event,
    // including the "that card" reference used by cast-trigger bodies.
    if super::is_resolving_spell_exile_instead_shape(tokens) {
        return InsteadSemantics::FutureReplacement;
    }
    if super::super::lowering_surfaces::parse_statement_replacement_surface_tokens(tokens).is_some()
    {
        return InsteadSemantics::SelfReplacement;
    }
    primitives::parse_prefix(tokens, parse_instead_followup_semantics_lexed)
        .map(|(semantics, _)| semantics)
        .unwrap_or(InsteadSemantics::NonReplacement)
}

pub fn parse_instead_followup_shape_tokens(tokens: &[OwnedLexToken]) -> InsteadFollowupShape {
    crate::word_claims::probe_only(|| parse_instead_followup_shape_tokens_inner(tokens))
}

fn parse_instead_followup_shape_tokens_inner(tokens: &[OwnedLexToken]) -> InsteadFollowupShape {
    let leading_instead_surface = crate::slice_primitives::find_window_by(tokens, 2, |pair| {
        (pair[0].is_comma() && pair[1].is_word("instead"))
            || (pair[0].is_word("may") && pair[1].is_word("instead"))
    })
    .is_some();
    let repeated_duration_surface = crate::slice_primitives::find_window_by(tokens, 5, |window| {
        window[0].is_word("until")
            && window[1].is_word("end")
            && window[2].is_word("of")
            && window[3].is_word("turn")
            && window[4].is_word("instead")
    })
    .is_some();
    InsteadFollowupShape {
        semantics: classify_instead_followup_semantics_tokens(tokens),
        conditional_intro: primitives::parse_prefix(tokens, primitives::kw("if")).is_some(),
        leading_instead_surface,
        repeated_duration_surface,
    }
}

fn classify_instead_words(
    words: &[&str],
    would_outside_conditional_head: bool,
) -> InsteadSemantics {
    let Some(first_instead) = first_word_offset(words, "instead") else {
        return InsteadSemantics::NonReplacement;
    };

    if (!would_outside_conditional_head
        && first_word_offset(words, "would").is_some_and(|offset| offset < first_instead))
        || grammar_phrase_present(words, THE_NEXT_TIME)
    {
        return InsteadSemantics::FutureReplacement;
    }

    if grammar_phrase_present(words, COUNTERED_THIS_WAY)
        && grammar_phrase_present(words, INSTEAD_OF)
        && grammar_phrase_present(words, GRAVEYARD)
    {
        return InsteadSemantics::FutureReplacement;
    }

    if grammar_phrase_present(words, INSTEAD_OF_PUTTING_IT_INTO)
        || grammar_phrase_present(words, INSTEAD_OF_PUTTING_THEM_INTO)
    {
        return InsteadSemantics::FutureReplacement;
    }

    InsteadSemantics::SelfReplacement
}

fn first_word_offset(words: &[&str], expected: &str) -> Option<usize> {
    let mut input: primitives::WordSliceInput<'_> = words;
    let initial_len = input.len();
    loop {
        let offset = initial_len.saturating_sub(input.len());
        let parsed: WResult<&str> = any.parse_next(&mut input);
        let word = parsed.ok()?;
        if word == expected {
            return Some(offset);
        }
    }
}

fn grammar_phrase_present(words: &[&str], phrase: &[&str]) -> bool {
    let mut input: primitives::WordSliceInput<'_> = words;
    loop {
        let mut candidate = input;
        if parse_word_phrase(&mut candidate, phrase).is_ok() {
            return true;
        }
        let consumed: WResult<&str> = any.parse_next(&mut input);
        if consumed.is_err() {
            return false;
        }
    }
}

fn parse_word_phrase(input: &mut primitives::WordSliceInput<'_>, phrase: &[&str]) -> WResult<()> {
    if phrase.is_empty() {
        return Err(primitives::backtrack_err(
            "instead phrase",
            "non-empty phrase",
        ));
    }
    for expected in phrase {
        let word: &str = any.parse_next(input)?;
        if word != *expected {
            return Err(primitives::backtrack_err(
                "instead phrase",
                "expected phrase word",
            ));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::super::super::super::lexer::lex_line;
    use super::*;

    fn classify(raw: &str) -> InsteadSemantics {
        let tokens = lex_line(raw, 0).unwrap();
        classify_instead_followup_semantics_tokens(&tokens)
    }

    #[test]
    fn distinguishes_non_self_and_future_replacements() {
        assert_eq!(classify("draw a card"), InsteadSemantics::NonReplacement);
        assert_eq!(
            classify("exile it instead"),
            InsteadSemantics::SelfReplacement
        );
        assert_eq!(
            classify("the next time it would die, exile it instead"),
            InsteadSemantics::FutureReplacement
        );
        assert_eq!(
            classify("countered this way, exile it instead of putting it into its graveyard"),
            InsteadSemantics::FutureReplacement
        );
        assert_eq!(
            classify(
                "If this spell was bargained, put one of those cards with mana value 4 or less onto the battlefield instead of putting it into your hand"
            ),
            InsteadSemantics::SelfReplacement
        );
    }

    #[test]
    fn followup_shape_preserves_conditional_intro() {
        let tokens = lex_line("If you do, exile it instead", 0).unwrap();
        let shape = parse_instead_followup_shape_tokens(&tokens);
        assert!(shape.conditional_intro);
        assert!(!shape.leading_instead_surface);
        assert_eq!(shape.semantics, InsteadSemantics::SelfReplacement);
    }

    #[test]
    fn followup_shape_preserves_leading_instead_surface() {
        let tokens = lex_line(
            "Draw a card. If you control an artifact, instead draw two cards.",
            0,
        )
        .unwrap();
        let shape = parse_instead_followup_shape_tokens(&tokens);
        assert!(shape.leading_instead_surface);
        assert_eq!(shape.semantics, InsteadSemantics::SelfReplacement);
    }

    #[test]
    fn followup_shape_preserves_may_instead_before_the_replacement_action() {
        let tokens = lex_line(
            "Look at the top four cards of your library. If you gained life this turn, you may instead reveal two cards.",
            0,
        )
        .unwrap();
        let shape = parse_instead_followup_shape_tokens(&tokens);
        assert!(shape.leading_instead_surface);
        assert_eq!(shape.semantics, InsteadSemantics::SelfReplacement);
    }

    #[test]
    fn unrelated_self_replacement_is_not_a_conditional_intro() {
        let tokens = lex_line(
            "Return target creature to its owner's hand. If it was attacking, exile it instead.",
            0,
        )
        .unwrap();
        let shape = parse_instead_followup_shape_tokens(&tokens);
        assert!(!shape.conditional_intro);
        assert_eq!(shape.semantics, InsteadSemantics::SelfReplacement);
    }
}
