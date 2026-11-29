use winnow::error::ModalResult as WResult;
use winnow::prelude::*;

use crate::cards::builders::CardTextError;
use crate::effect::Until;
use crate::grammar::{leaf, primitives};
use crate::lexer::{LexStream, OwnedLexToken, TokenKind, trim_lexed_commas};

#[derive(Debug, Clone, PartialEq)]
pub struct SearchRestrictionDurationShape {
    pub duration: Until,
    pub remainder: Vec<OwnedLexToken>,
    pub placement: SearchRestrictionDurationPlacement,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SearchRestrictionDurationPlacement {
    Prefix,
    Suffix,
}

fn until_source_leaves<'a>(input: &mut LexStream<'a>) -> WResult<()> {
    use winnow::combinator::{alt, opt};
    primitives::kw("until").parse_next(input)?;
    alt((
        (primitives::kw("this"), opt(alt((
            primitives::kw("creature"), primitives::kw("artifact"), primitives::kw("enchantment"),
            primitives::kw("permanent"), primitives::kw("source"), primitives::kw("land"),
        )))).void(),
        primitives::kw("source").void(),
    )).parse_next(input)?;
    primitives::kw("leaves").parse_next(input)?;
    opt(primitives::kw("the")).parse_next(input)?;
    primitives::kw("battlefield").parse_next(input)?;
    primitives::sentence_end().parse_next(input)
}

/// "until a player casts a creature spell" (Soul Sculptor).
fn until_a_player_casts_a_creature_spell<'a>(input: &mut LexStream<'a>) -> WResult<()> {
    primitives::phrase(&["until", "a", "player", "casts", "a", "creature", "spell"])
        .parse_next(input)?;
    primitives::sentence_end().parse_next(input)
}

/// A complete source-lifetime tail shared by continuous effect bodies.
pub fn parse_source_lifetime_duration(tokens: &[OwnedLexToken]) -> Option<Until> {
    if primitives::parse_all(tokens, until_source_leaves, "source lifetime duration").is_ok() {
        return Some(Until::ThisLeavesTheBattlefield);
    }
    as_long_as_source_remains_on_battlefield(tokens)
        .then(Until::while_source_remains_on_battlefield)
}

/// "for as long as this artifact remains tapped" as a complete tail.
fn for_as_long_as_source_remains_tapped<'a>(input: &mut LexStream<'a>) -> WResult<()> {
    use winnow::combinator::{alt, opt};
    as_long_as_marker(input)?;
    primitives::kw("this").parse_next(input)?;
    opt(alt((
        primitives::kw("creature"), primitives::kw("artifact"), primitives::kw("enchantment"),
        primitives::kw("permanent"), primitives::kw("source"), primitives::kw("land"),
    )))
    .parse_next(input)?;
    primitives::phrase(&["remains", "tapped"]).parse_next(input)?;
    primitives::sentence_end().parse_next(input)
}

fn as_long_as_marker<'a>(input: &mut LexStream<'a>) -> WResult<()> {
    primitives::phrase(&["for", "as", "long", "as"])
        .void()
        .parse_next(input)
}

fn marker_present(tokens: &[OwnedLexToken], expected: &'static str) -> bool {
    primitives::find_prefix(tokens, || primitives::kw(expected)).is_some()
}

fn source_reference_present(tokens: &[OwnedLexToken]) -> bool {
    [
        "this",
        "thiss",
        "source",
        "artifact",
        "creature",
        "permanent",
    ]
    .into_iter()
    .any(|word| marker_present(tokens, word))
}

fn as_long_as_you_control_source(tokens: &[OwnedLexToken]) -> bool {
    marker_present(tokens, "you")
        && marker_present(tokens, "control")
        && source_reference_present(tokens)
}

fn as_long_as_source_remains_tapped(tokens: &[OwnedLexToken]) -> bool {
    marker_present(tokens, "remains")
        && marker_present(tokens, "tapped")
        && source_reference_present(tokens)
}

fn as_long_as_source_remains_on_battlefield(tokens: &[OwnedLexToken]) -> bool {
    crate::grammar::effects::control_copy_attach_shapes::parse_permanent_control_duration_shape(tokens)
        .is_some_and(|shape| shape.until == Until::while_source_remains_on_battlefield())
}

fn comma_tail(tokens: &[OwnedLexToken]) -> Option<&[OwnedLexToken]> {
    for (idx, token) in tokens.iter().enumerate() {
        if token.kind == TokenKind::Comma {
            return tokens.get(idx + 1..);
        }
    }
    None
}

fn until_from_leaf(duration: leaf::LeafDurationPhrase) -> Option<Until> {
    Some(match duration {
        leaf::LeafDurationPhrase::ThisTurn | leaf::LeafDurationPhrase::UntilEndOfTurn => {
            Until::EndOfTurn
        }
        leaf::LeafDurationPhrase::UntilEndOfCombat => Until::EndOfCombat,
        leaf::LeafDurationPhrase::UntilEndOfCombatOnYourNextTurn => return None,
        leaf::LeafDurationPhrase::UntilYourNextTurn => Until::YourNextTurn,
        leaf::LeafDurationPhrase::UntilYourNextTurnEnd => Until::YourNextTurnEnd,
        leaf::LeafDurationPhrase::UntilYourNextUpkeep => Until::YourNextUpkeep,
        leaf::LeafDurationPhrase::ControllersNextUntapStep => Until::ControllersNextUntapStep,
        leaf::LeafDurationPhrase::YourNextUntapStep => Until::YourNextUntapStep,
        leaf::LeafDurationPhrase::UntilControllersNextUntapStep => return None,
        leaf::LeafDurationPhrase::PlayersNextUntapStep => return None,
        leaf::LeafDurationPhrase::UntilThatPlayersNextTurn => return None,
        leaf::LeafDurationPhrase::UntilNextEndStep => Until::NextEndStep,
        leaf::LeafDurationPhrase::UntilBeginningOfYourNextEndStep => Until::YourNextEndStep,
        leaf::LeafDurationPhrase::Forever => Until::Forever,
    })
}

/// "... for as long as it has a saurian counter on it" (Sauron, Dino
/// Devotee): the trailing duration lasts while the affected object keeps a
/// counter of the named kind (CR 611.2b). Returns the counter kind and the
/// body before the duration.
pub fn parse_affected_object_counter_duration_suffix(
    tokens: &[OwnedLexToken],
) -> Option<(crate::object::CounterType, &[OwnedLexToken])> {
    use winnow::combinator::{alt, opt};
    let (start, (), suffix) = primitives::find_prefix(tokens, || {
        (
            as_long_as_marker,
            primitives::phrase(&["it", "has"]),
            opt(alt((primitives::kw("a"), primitives::kw("an")))),
        )
            .void()
    })?;
    let (counter_tokens, ()) = primitives::split_lexed_once_before_suffix(suffix, 1, || {
        (
            primitives::kw("counter"),
            primitives::phrase(&["on", "it"]),
            primitives::sentence_end(),
        )
            .void()
    })?;
    let counter_type = crate::grammar::filters::parse_counter_type_from_tokens(counter_tokens)?;
    let body = trim_lexed_commas(&tokens[..start]);
    (!body.is_empty()).then_some((counter_type, body))
}

pub fn parse_search_restriction_duration_shape_lexed(
    tokens: &[OwnedLexToken],
) -> Result<Option<SearchRestrictionDurationShape>, CardTextError> {
    if tokens.is_empty() {
        return Ok(None);
    }

    if let Some((_, rest)) = primitives::parse_prefix(tokens, primitives::phrase(&["until", "a", "player", "planeswalks"]))
        && rest.first().is_some_and(|token| token.kind == TokenKind::Comma)
        && !trim_lexed_commas(rest).is_empty()
    {
        return Ok(Some(SearchRestrictionDurationShape {
            duration: Until::APlayerPlaneswalks { planeswalks_observed: 0 },
            remainder: trim_lexed_commas(rest).to_vec(),
            placement: SearchRestrictionDurationPlacement::Prefix,
        }));
    }

    // A bounded leading turn boundary; the restriction body remains owned by
    // the ordinary sentence/action readers.
    if let Some((_, rest)) = primitives::parse_prefix(tokens, |input: &mut LexStream<'_>| -> WResult<()> {
        use winnow::combinator::alt;
        primitives::phrase(&["until", "an"]).parse_next(input)?;
        alt((primitives::kw("opponents"), primitives::kw("opponent's"))).parse_next(input)?;
        primitives::phrase(&["next", "turn"]).parse_next(input)?;
        Ok(())
    }) {
        if rest.first().is_some_and(|token| token.kind == TokenKind::Comma)
            && !trim_lexed_commas(rest).is_empty() {
            return Ok(Some(SearchRestrictionDurationShape {
                duration: Until::OpponentsNextTurn,
                remainder: trim_lexed_commas(rest).to_vec(),
                placement: SearchRestrictionDurationPlacement::Prefix,
            }));
        }
    }

    if let Some(parsed) = leaf::parse_leaf_restriction_duration_prefix_tokens(tokens) {
        let Some(duration) = until_from_leaf(parsed.duration) else { return Ok(None); };
        return Ok(Some(SearchRestrictionDurationShape {
            duration,
            remainder: trim_lexed_commas(parsed.rest).to_vec(),
            placement: SearchRestrictionDurationPlacement::Prefix,
        }));
    }

    if primitives::parse_prefix(tokens, as_long_as_marker).is_some() {
        // "For as long as this creature remains on the battlefield, the
        // chosen permanents become ..." (Kitesail Larcenist): the leading
        // source-presence duration owns only the clause before its comma.
        let head_end = tokens
            .iter()
            .position(|token| token.kind == TokenKind::Comma)
            .unwrap_or(tokens.len());
        if head_end < tokens.len()
            && as_long_as_source_remains_on_battlefield(&tokens[..head_end])
            && let Some(after) = comma_tail(tokens)
            && !trim_lexed_commas(after).is_empty()
        {
            return Ok(Some(SearchRestrictionDurationShape {
                duration: Until::while_source_remains_on_battlefield(),
                remainder: trim_lexed_commas(after).to_vec(),
                placement: SearchRestrictionDurationPlacement::Prefix,
            }));
        }
        if !as_long_as_you_control_source(tokens) {
            return Ok(None);
        }
        let Some(after) = comma_tail(tokens) else {
            return Err(CardTextError::ParseError(
                "missing comma after duration prefix".to_string(),
            ));
        };
        return Ok(Some(SearchRestrictionDurationShape {
            duration: Until::YouStopControllingThis,
            remainder: trim_lexed_commas(after).to_vec(),
            placement: SearchRestrictionDurationPlacement::Prefix,
        }));
    }

    if let Some((start, (), rest)) = primitives::find_prefix(tokens, || until_source_leaves)
        && rest.is_empty() && start > 0
        && tokens[..start].iter().filter(|token| token.is_quote()).count() % 2 == 0
    {
        return Ok(Some(SearchRestrictionDurationShape {
            duration: Until::ThisLeavesTheBattlefield,
            remainder: trim_lexed_commas(&tokens[..start]).to_vec(),
            placement: SearchRestrictionDurationPlacement::Suffix,
        }));
    }

    if let Some((start, (), rest)) =
        primitives::find_prefix(tokens, || until_a_player_casts_a_creature_spell)
        && rest.is_empty() && start > 0
        && tokens[..start].iter().filter(|token| token.is_quote()).count() % 2 == 0
    {
        return Ok(Some(SearchRestrictionDurationShape {
            duration: Until::AnyPlayerCastsCreatureSpell { creature_spells_observed: 0 },
            remainder: trim_lexed_commas(&tokens[..start]).to_vec(),
            placement: SearchRestrictionDurationPlacement::Suffix,
        }));
    }

    if let Some(parsed) = leaf::parse_leaf_restriction_duration_suffix_tokens(tokens) {
        let Some(duration) = until_from_leaf(parsed.duration) else { return Ok(None); };
        let remainder = trim_lexed_commas(parsed.rest).to_vec();
        if !remainder.is_empty() {
            return Ok(Some(SearchRestrictionDurationShape {
                duration,
                remainder,
                placement: SearchRestrictionDurationPlacement::Suffix,
            }));
        }
    }

    if let Some((start, (), _)) = primitives::find_prefix(tokens, || as_long_as_marker) {
        let suffix = &tokens[start..];
        // The exact tail reads every word of the source-tapped duration; the
        // marker test below keeps the looser established surfaces.
        let duration = if primitives::parse_all(
            suffix,
            for_as_long_as_source_remains_tapped,
            "source-tapped duration",
        )
        .is_ok()
            || as_long_as_source_remains_tapped(suffix)
        {
            Some(Until::SourceUntaps)
        } else if as_long_as_source_remains_on_battlefield(suffix) {
            Some(Until::while_source_remains_on_battlefield())
        } else if as_long_as_you_control_source(suffix) {
            Some(Until::YouStopControllingThis)
        } else {
            None
        };
        if let Some(duration) = duration {
            return Ok(Some(SearchRestrictionDurationShape {
                duration,
                remainder: trim_lexed_commas(&tokens[..start]).to_vec(),
                placement: SearchRestrictionDurationPlacement::Suffix,
            }));
        }
    }

    if primitives::find_prefix(tokens, || primitives::phrase(&["this", "turn"])).is_some() {
        let cleaned = leaf::strip_leaf_this_turn_tokens(tokens);
        let remainder = trim_lexed_commas(&cleaned).to_vec();
        if !remainder.is_empty() {
            return Ok(Some(SearchRestrictionDurationShape {
                duration: Until::EndOfTurn,
                remainder,
                placement: SearchRestrictionDurationPlacement::Suffix,
            }));
        }
    }

    Ok(None)
}

#[cfg(test)]
#[path = "duration_shapes_inline_tests.rs"]
mod tests;

#[cfg(test)]
mod exact_source_departure_tests {
    use super::*;
    #[test]
    fn until_source_leaves_is_complete_and_never_a_quoted_inner_duration() {
        let lex=|text|crate::lexer::lex_line(text,0).unwrap();
        let parsed=parse_search_restriction_duration_shape_lexed(&lex("a Forest until this creature leaves the battlefield.")).unwrap().unwrap();
        assert_eq!(parsed.duration,Until::ThisLeavesTheBattlefield);
        for text in ["a Forest until target creature leaves the battlefield", "a Forest until this creature leaves the battlefield and draw a card", "a creature with \"It becomes a Forest until this creature leaves the battlefield.\""] {
            assert!(parse_search_restriction_duration_shape_lexed(&lex(text)).unwrap().is_none(),"{text}");
        }
    }
}
