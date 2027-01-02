use winnow::combinator::alt;
use winnow::error::ModalResult as WResult;
use winnow::prelude::*;
use winnow::token::{any, rest};

use super::super::lexer::{LexStream, OwnedLexToken, TokenKind};
use super::primitives;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TokenBoundary {
    pub token: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WordBoundary {
    pub word: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TokenSpan {
    pub start: usize,
    pub end: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PregameBattlefieldShape {
    pub battlefield: TokenSpan,
    pub if_you_do: Option<TokenSpan>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ComposedAnthemHead {
    Temporary,
    Permanent { action: Option<TokenBoundary> },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PlayerCounterGainHead {
    pub get: TokenBoundary,
    pub has_counter_resource: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AsEntersSubject<'a> {
    This(Option<&'a str>),
    It,
    SourceReference,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AsEntersSubjectShape<'a> {
    pub subject: AsEntersSubject<'a>,
    pub tail_word: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AnimationVerbShape {
    pub be: TokenBoundary,
    pub has: TokenBoundary,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SubtypeGrantVerbShape {
    pub be: TokenBoundary,
    pub with: TokenBoundary,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PayLifeEtbShape {
    pub pay: TokenBoundary,
    pub saw_enter: bool,
    pub saw_may: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AffinityForFilter<'a> {
    pub filter_tokens: &'a [OwnedLexToken],
    pub is_artifacts: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConditionalSpellKeyword {
    Flash,
    Cascade,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ConditionalSpellKeywordShape<'a> {
    pub keyword: ConditionalSpellKeyword,
    pub condition_tokens: &'a [OwnedLexToken],
}

pub fn parse_affinity_for_filter(tokens: &[OwnedLexToken]) -> Option<AffinityForFilter<'_>> {
    crate::grammar::primitives::probe_all(
        tokens,
        parse_affinity_for_filter_lexed,
        "affinity-for-filter",
    )
}

pub fn parse_conditional_spell_keyword(
    tokens: &[OwnedLexToken],
) -> Option<ConditionalSpellKeywordShape<'_>> {
    crate::grammar::primitives::probe_all(
        tokens,
        parse_conditional_spell_keyword_lexed,
        "conditional-spell-keyword",
    )
}

pub fn parse_attachment_restriction_span(tokens: &[OwnedLexToken]) -> Option<TokenSpan> {
    phrase_span(tokens, &["can", "be", "attached", "only", "to"])
}

pub fn parse_count_as_card_count_word(words: &[&str]) -> Option<WordBoundary> {
    first_word(words, &["count"])
}

pub fn parse_player_counter_gain_head(tokens: &[OwnedLexToken]) -> Option<PlayerCounterGainHead> {
    let get = first_token_word(tokens, &["get", "gets"])?;
    let mut input = LexStream::new(tokens);
    let mut has_counter_resource = false;
    loop {
        let parsed: WResult<&OwnedLexToken> = any.parse_next(&mut input);
        let Ok(token) = parsed else {
            break;
        };
        if token
            .as_word()
            .is_some_and(|word| matches!(word, "energy" | "poison" | "ticket" | "e" | "tk"))
            || (token.kind == TokenKind::ManaGroup
                && token.mana_group_inner().is_some_and(|inner| {
                    inner.eq_ignore_ascii_case("e") || inner.eq_ignore_ascii_case("tk")
                }))
        {
            has_counter_resource = true;
        }
    }
    Some(PlayerCounterGainHead {
        get,
        has_counter_resource,
    })
}

pub fn parse_pregame_battlefield_shape(
    tokens: &[OwnedLexToken],
) -> Option<PregameBattlefieldShape> {
    Some(PregameBattlefieldShape {
        battlefield: phrase_span(tokens, &["on", "the", "battlefield"])?,
        if_you_do: phrase_span(tokens, &["if", "you", "do"]),
    })
}

pub fn parse_composed_anthem_head(tokens: &[OwnedLexToken]) -> ComposedAnthemHead {
    let mut quoted = false;
    let mut action = None;
    for (index, token) in tokens.iter().enumerate() {
        if token.kind == TokenKind::Quote { quoted = !quoted; continue; }
        if quoted { continue; }
        // A duration in a quoted activation belongs to that activation,
        // not to the enclosing permanent static grant.
        if tokens.get(index..index + 4).is_some_and(|part| part.iter()
            .zip(["until", "end", "of", "turn"]).all(|(token, word)| token.is_word(word))) {
            return ComposedAnthemHead::Temporary;
        }
        if action.is_none() && token.is_any_word(&["get", "gets", "have", "has"]) {
            action = Some(TokenBoundary { token: index });
        }
    }
    ComposedAnthemHead::Permanent { action }
}

pub fn parse_as_enters_subject<'a>(
    words: &[&'a str],
    allowed_this_kinds: &[&str],
) -> Option<AsEntersSubjectShape<'a>> {
    if words.first().copied()? != "as" {
        return None;
    }
    let mut cursor = 1usize;
    let subject = match words.get(cursor).copied()? {
        "this" => {
            cursor += 1;
            let kind = words.get(cursor).copied().filter(|candidate| {
                allowed_this_kinds
                    .iter()
                    .any(|allowed| candidate == allowed)
            });
            if kind.is_some() {
                cursor += 1;
            }
            AsEntersSubject::This(kind)
        }
        "it" => {
            cursor += 1;
            AsEntersSubject::It
        }
        _ => {
            let enters = first_word(&words[cursor + 1..], &["enters"])?;
            let enters_word = cursor + 1 + enters.word;
            crate::util::source_reference_surface_for_words(&words[cursor..enters_word])?;
            cursor = enters_word;
            AsEntersSubject::SourceReference
        }
    };
    if words.get(cursor).copied() != Some("enters") {
        return None;
    }
    cursor += 1;
    if words.get(cursor..cursor + 2) == Some(&["the", "battlefield"][..]) {
        cursor += 2;
    }
    // "As this <kind> enters [the battlefield]": the replacement's subject
    // and event are read here.
    crate::word_claims::claim_words(&words[..cursor]);
    Some(AsEntersSubjectShape {
        subject,
        tail_word: cursor,
    })
}

pub fn parse_choice_word(words: &[&str]) -> Option<WordBoundary> {
    first_word(words, &["choose"])
}

pub fn parse_trigger_duplication_triggers_word(words: &[&str]) -> Option<WordBoundary> {
    first_word(words, &["triggers"])
}

pub fn parse_trigger_duplication_causes_word(words: &[&str]) -> Option<WordBoundary> {
    first_word(words, &["causes"])
}

pub fn parse_copy_exception_type_removal_span(tokens: &[OwnedLexToken]) -> Option<TokenSpan> {
    let (start, remove_len, _) = primitives::find_prefix(tokens, || copy_exception_type_removal)?;
    let remove_start = start.checked_add(4)?;
    Some(TokenSpan {
        start: remove_start,
        end: remove_start.checked_add(remove_len)?,
    })
}

fn copy_exception_type_removal(input: &mut LexStream<'_>) -> WResult<usize> {
    primitives::kw("except").parse_next(input)?;
    alt((primitives::kw("its"), primitives::kw("it's"))).parse_next(input)?;
    primitives::kw("an").parse_next(input)?;
    alt((
        (
            primitives::kw("artifact"),
            primitives::phrase(&["and", "it", "loses", "all", "other", "card", "types"]),
        )
            .value(7usize),
        (
            primitives::kw("enchantment"),
            primitives::phrase(&["and", "it", "loses", "all", "other", "card", "types"]),
        )
            .value(7usize),
        (
            primitives::kw("enchantment"),
            primitives::phrase(&["and", "loses", "all", "other", "card", "types"]),
        )
            .value(6usize),
    ))
    .parse_next(input)
}

pub fn parse_animation_verbs(tokens: &[OwnedLexToken]) -> Option<AnimationVerbShape> {
    let be = parse_animation_copula(tokens)?;
    let tail = &tokens[be.token + 1..];
    let relative_has = first_outer_token_word(tail, &["have", "has"])?;
    Some(AnimationVerbShape {
        be,
        has: TokenBoundary {
            token: be.token + 1 + relative_has.token,
        },
    })
}

pub fn parse_animation_copula(tokens: &[OwnedLexToken]) -> Option<TokenBoundary> {
    first_outer_token_word(tokens, &["is", "are", "it's", "it’s", "its"])
}

pub fn parse_animation_creature_word(words: &[&str]) -> Option<WordBoundary> {
    first_word(words, &["creature", "creatures"])
}

pub fn parse_subtype_grant_verbs(tokens: &[OwnedLexToken]) -> Option<SubtypeGrantVerbShape> {
    let be = first_token_word(tokens, &["is", "are"])?;
    let relative_with = first_token_word(&tokens[be.token + 1..], &["with"])?;
    Some(SubtypeGrantVerbShape {
        be,
        with: TokenBoundary {
            token: be.token + 1 + relative_with.token,
        },
    })
}

pub fn parse_pay_life_etb_shape(tokens: &[OwnedLexToken]) -> Option<PayLifeEtbShape> {
    let pay = first_token_word(tokens, &["pay"])?;
    let prefix = &tokens[..pay.token];
    // CR 700.15 permits the long form of the entry verb.
    let entry = primitives::find_prefix(prefix, || {
        (
            alt((primitives::kw("enter"), primitives::kw("enters"))),
            winnow::combinator::opt(primitives::phrase(&["the", "battlefield"])),
        )
    });
    Some(PayLifeEtbShape {
        pay,
        saw_enter: entry.is_some(),
        saw_may: first_token_word(prefix, &["may"]).is_some(),
    })
}

fn parse_affinity_for_filter_lexed<'a>(
    input: &mut LexStream<'a>,
) -> WResult<AffinityForFilter<'a>> {
    primitives::phrase(&["affinity", "for"]).parse_next(input)?;
    let filter_tokens: &'a [OwnedLexToken] = rest.parse_next(input)?;
    if filter_tokens.is_empty() {
        return Err(primitives::backtrack_err(
            "affinity filter",
            "one or more filter tokens",
        ));
    }
    let mut filter_input = LexStream::new(filter_tokens);
    let is_artifacts = (primitives::kw("artifacts"), winnow::combinator::eof)
        .parse_next(&mut filter_input)
        .is_ok();
    Ok(AffinityForFilter {
        filter_tokens,
        is_artifacts,
    })
}

fn parse_conditional_spell_keyword_lexed<'a>(
    input: &mut LexStream<'a>,
) -> WResult<ConditionalSpellKeywordShape<'a>> {
    primitives::phrase(&["this", "spell", "has"]).parse_next(input)?;
    let keyword = alt((
        primitives::kw("flash").value(ConditionalSpellKeyword::Flash),
        primitives::kw("cascade").value(ConditionalSpellKeyword::Cascade),
    ))
    .parse_next(input)?;
    primitives::phrase(&["as", "long", "as"]).parse_next(input)?;
    let condition_tokens: &'a [OwnedLexToken] = rest.parse_next(input)?;
    if condition_tokens.is_empty() {
        return Err(primitives::backtrack_err(
            "spell keyword condition",
            "one or more condition tokens",
        ));
    }
    Ok(ConditionalSpellKeywordShape {
        keyword,
        condition_tokens,
    })
}

/// A verb in a quoted ability (or a quoted identity) belongs to that
/// nested grammar. It cannot delimit the subject of an outer animation.
/// Preserve token offsets so existing subject/descriptor readers own exactly
/// the same outer slices. Unlike contractions/possessives, standalone single
/// quotes have their own token kind and may delimit a nested granted ability.
fn first_outer_token_word(tokens: &[OwnedLexToken], expected: &[&str]) -> Option<TokenBoundary> {
    let mut quotes = Vec::<TokenKind>::new();
    for (index, token) in tokens.iter().enumerate() {
        if matches!(token.kind, TokenKind::Quote | TokenKind::Apostrophe) {
            if quotes.last() == Some(&token.kind) { quotes.pop(); }
            else { quotes.push(token.kind); }
            continue;
        }
        if quotes.is_empty() && token.as_word().is_some_and(|word|expected.contains(&word)) {
            return Some(TokenBoundary {token:index});
        }
    }
    None
}

fn first_token_word(tokens: &[OwnedLexToken], expected: &[&str]) -> Option<TokenBoundary> {
    let mut input = LexStream::new(tokens);
    let initial_len = input.len();
    loop {
        let token_offset = initial_len.saturating_sub(input.len());
        let parsed: WResult<&OwnedLexToken> = any.parse_next(&mut input);
        let token = parsed.ok()?;
        let Some(candidate) = token.as_word() else {
            continue;
        };
        if crate::slice_primitives::contains(expected, &candidate) {
            return Some(TokenBoundary {
                token: token_offset,
            });
        }
    }
}

fn first_word(words: &[&str], expected: &[&str]) -> Option<WordBoundary> {
    let mut input: primitives::WordSliceInput<'_> = words;
    let initial_len = input.len();
    loop {
        let word = initial_len.saturating_sub(input.len());
        let parsed: WResult<&str> = any.parse_next(&mut input);
        let candidate = parsed.ok()?;
        if expected.contains(&candidate) {
            return Some(WordBoundary { word });
        }
    }
}

fn phrase_span(tokens: &[OwnedLexToken], expected: &'static [&'static str]) -> Option<TokenSpan> {
    let mut input = LexStream::new(tokens);
    let initial_len = input.len();
    loop {
        let start = initial_len.saturating_sub(input.len());
        let mut candidate = input.clone();
        if primitives::phrase(expected)
            .parse_next(&mut candidate)
            .is_ok()
        {
            return Some(TokenSpan {
                start,
                end: initial_len.saturating_sub(candidate.len()),
            });
        }
        let parsed: WResult<&OwnedLexToken> = any.parse_next(&mut input);
        parsed.ok()?;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cards::builders::TextSpan;

    fn tokens(words: &[&str]) -> Vec<OwnedLexToken> {
        words
            .iter()
            .map(|word| OwnedLexToken::word((*word).to_string(), TextSpan::synthetic()))
            .collect()
    }

    #[test]
    fn parses_pregame_and_attachment_shapes() {
        let line = tokens(&[
            "if",
            "this",
            "is",
            "on",
            "the",
            "battlefield",
            "if",
            "you",
            "do",
        ]);
        let shape = parse_pregame_battlefield_shape(&line).unwrap();
        assert_eq!(shape.battlefield, TokenSpan { start: 3, end: 6 });
        assert_eq!(shape.if_you_do, Some(TokenSpan { start: 6, end: 9 }));
        let attach = tokens(&["this", "can", "be", "attached", "only", "to", "creatures"]);
        assert_eq!(parse_attachment_restriction_span(&attach).unwrap().end, 6);
    }

    #[test]
    fn parses_as_enters_and_animation_verbs() {
        let words = ["as", "this", "creature", "enters", "choose", "a", "color"];
        let shape = parse_as_enters_subject(&words, &["creature"]).unwrap();
        assert_eq!(shape.subject, AsEntersSubject::This(Some("creature")));
        assert_eq!(shape.tail_word, 4);
        let line = tokens(&["lands", "are", "creatures", "and", "have", "flying"]);
        assert_eq!(
            parse_animation_verbs(&line),
            Some(AnimationVerbShape {
                be: TokenBoundary { token: 1 },
                has: TokenBoundary { token: 4 },
            })
        );
        let contracted = tokens(&[
            "it's",
            "a",
            "0/0",
            "creature",
            "in",
            "addition",
            "to",
            "its",
            "other",
            "types",
            "and",
            "it",
            "has",
            "annihilator",
            "2",
        ]);
        assert_eq!(
            parse_animation_verbs(&contracted),
            Some(AnimationVerbShape {
                be: TokenBoundary { token: 0 },
                has: TokenBoundary { token: 12 },
            })
        );
        let no_grant = tokens(&[
            "it's", "a", "1/1", "insect", "creature", "in", "addition", "to", "its", "other",
            "types",
        ]);
        assert_eq!(
            parse_animation_copula(&no_grant),
            Some(TokenBoundary { token: 0 })
        );
    }

    #[test]
    fn parses_copy_exception_boundary() {
        let copy = tokens(&[
            "it", "enters", "as", "a", "copy", "except", "its", "an", "artifact", "and", "it",
            "loses", "all", "other", "card", "types",
        ]);
        assert_eq!(
            parse_copy_exception_type_removal_span(&copy),
            Some(TokenSpan { start: 9, end: 16 })
        );
    }

    #[test]
    fn parses_affinity_and_conditional_spell_keyword_shapes() {
        let affinity = tokens(&["affinity", "for", "creatures", "you", "control"]);
        let parsed = parse_affinity_for_filter(&affinity).unwrap();
        assert_eq!(parsed.filter_tokens.len(), 3);
        assert!(!parsed.is_artifacts);

        let affinity = tokens(&["affinity", "for", "artifacts"]);
        assert!(parse_affinity_for_filter(&affinity).unwrap().is_artifacts);

        let conditional = tokens(&[
            "this", "spell", "has", "cascade", "as", "long", "as", "you", "have", "seven", "cards",
        ]);
        let parsed = parse_conditional_spell_keyword(&conditional).unwrap();
        assert_eq!(parsed.keyword, ConditionalSpellKeyword::Cascade);
        assert_eq!(parsed.condition_tokens.len(), 4);
    }
    #[test]
    fn quoted_granted_programs_never_supply_outer_animation_verbs() {
        let source = r###"Each instant and sorcery card you own that isn't on the battlefield has custom keyword "inscribe", and "Pay this card's mana cost, Reveal this card from your hand: Choose a creature you control. If you do, exile this card from your hand. If you do, Record that creature in the inscribed host collection of the exiled card while that source remains in exile and those members remain on the battlefield. If you do, that creature gains 'Whenever this creature attacks, you may cast a copy of the exiled card without paying its mana cost.' for as long as this card remains exiled and that creature remains on the battlefield only while the exiled card has custom keyword 'Inscribe'. Activate only if this card is in your hand. Activate only as a sorcery.", and "This card is an Inscription in addition to its other types."."###;
        let tokens=crate::lexer::lex_line(source,0).unwrap();
        assert!(parse_animation_verbs(&tokens).is_none(),"quoted program is not an outer animation");
        assert!(parse_animation_copula(&tokens).is_none(),"an inner copula cannot own an outer subject");
        let source = r###"Each instant and sorcery card with mana value 3 or less in your hand has custom keyword "inscribe", and "Pay this card's mana cost, {1}{U/R}, Reveal this card from your hand: Choose a creature you control. If you do, exile this card from your hand. If you do, Record that creature in the inscribed host collection of the exiled card while that source remains in exile and those members remain on the battlefield. If you do, that creature gains 'Whenever this creature attacks, you may cast a copy of the exiled card without paying its mana cost.' for as long as this card remains exiled and that creature remains on the battlefield only while the exiled card has custom keyword 'Inscribe'. Activate only if this card is in your hand. Activate only as a sorcery.", and "This card is an Inscription in addition to its other types."."###;
        let tokens=crate::lexer::lex_line(source,0).unwrap();
        assert!(parse_animation_verbs(&tokens).is_none(),"quoted program is not an outer animation");
        assert!(parse_animation_copula(&tokens).is_none(),"an inner copula cannot own an outer subject");
        for source in [
            "Creatures you control have \"This creature is a Wizard and has flying.\".",
            "Creatures you control have 'This creature is a Wizard and has flying.'.",
            "Creatures you control are 2/2 creatures in addition to their other types and have \"Whenever this creature attacks, it is blocked if able.\".",
        ] {
            let tokens=crate::lexer::lex_line(source,0).unwrap();
            let verbs=parse_animation_verbs(&tokens);
            if source.contains(" are 2/2") {assert!(verbs.is_some());}
            else {assert!(verbs.is_none());}
        }
        let source="Creatures named \"What It Is\" are 2/2 creatures in addition to their other types and have flying.";
        let tokens=crate::lexer::lex_line(source,0).unwrap();
        let verbs=parse_animation_verbs(&tokens).expect("a quoted name does not hide the real outer animation");
        assert!(tokens[verbs.be.token].is_word("are"));assert!(tokens[verbs.has.token].is_word("have"));
        let source="This artifact is a creature with \"This creature has flying.\".";
        let tokens=crate::lexer::lex_line(source,0).unwrap();assert!(parse_animation_verbs(&tokens).is_none(),"inner has cannot complete an outer copula");
    }

}
