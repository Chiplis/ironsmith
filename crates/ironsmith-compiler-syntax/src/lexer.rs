use logos::Logos;
use winnow::stream::{Location, TokenSlice};

use crate::diagnostics::{CardTextError, TextSpan};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum LexerError {
    #[default]
    InvalidToken,
}

impl std::fmt::Display for LexerError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            LexerError::InvalidToken => f.write_str("encountered an unsupported token"),
        }
    }
}

fn normalize_parser_char(ch: char) -> char {
    match ch {
        '−' => '-',
        '’' | '‘' => '\'',
        '“' | '”' => '"',
        _ => ch.to_ascii_lowercase(),
    }
}

fn normalize_parser_fragment(slice: &str) -> String {
    slice.chars().map(normalize_parser_char).collect()
}

fn parser_text_for_token(kind: TokenKind, slice: &str) -> String {
    match kind {
        TokenKind::Tilde => "this".to_string(),
        TokenKind::Half => "1/2".to_string(),
        // Thousands separators belong to the number, never to a clause.
        // Keep the literal token and its source span intact for rendering.
        TokenKind::Number => slice.replace(',', ""),
        _ => normalize_parser_fragment(slice),
    }
}

#[derive(Logos, Debug, Clone, Copy, PartialEq, Eq)]
#[logos(skip r"[ \t\r\n\f\u{200B}]+", error = LexerError)]
pub enum TokenKind {
    #[token("!")]
    Bang,
    #[token(":")]
    Colon,
    #[token(",")]
    Comma,
    #[token("[")]
    LBracket,
    #[token("(")]
    LParen,
    #[token("]")]
    RBracket,
    #[token(")")]
    RParen,
    #[token("?")]
    Question,
    #[token(".")]
    Period,
    #[token("+")]
    Plus,
    #[token("|")]
    Pipe,
    #[token(";")]
    Semicolon,
    #[token("•")]
    #[token("*")]
    Bullet,
    #[token("~")]
    Tilde,
    #[token("-")]
    #[token("−")]
    #[token("–")]
    Dash,
    #[token("—")]
    EmDash,
    #[token("½")]
    Half,
    #[token("'")]
    #[token("’")]
    #[token("‘")]
    Apostrophe,
    #[regex(r#""|“|”"#)]
    Quote,
    #[regex(r"\{[^}\r\n]+\}")]
    ManaGroup,
    #[regex(r"[0-9]+", priority = 3)]
    #[regex(r"[0-9]{1,3}(,[0-9]{3})+", priority = 4)]
    Number,
    #[token("∞")]
    #[token("&")]
    // Superscript digits and "=" occur in exponent reminder text ("2⁰ = 1",
    // Mathemagics); lex them as words so the reminder can be removed.
    // U+A789 MODIFIER LETTER COLON is part of a card name (Ratonhnhaké꞉ton).
    #[regex(
        r"(?:\+[0-9xXyY]+|-[0-9xXyY]+|[\p{L}0-9⁰¹²³⁴⁵⁶⁷⁸⁹꞉]+|=)(?:(?:['’‘](?:[\p{L}0-9]+)?)|(?:(?://)|[-−/])(?:\+[0-9xXyY]+|-[0-9xXyY]+|[\p{L}0-9]+))*"
    )]
    Word,
}

/// The authored card name a self-reference token stands for, when
/// preprocessing replaced the name with "this". Presentation data only: it
/// never takes part in token equality.
#[derive(Debug, Clone, Default)]
struct SelfReferenceSurface(Option<Box<str>>, Box<[TextSpan]>);

impl PartialEq for SelfReferenceSurface {
    fn eq(&self, _other: &Self) -> bool {
        true
    }
}

impl Eq for SelfReferenceSurface {}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OwnedLexToken {
    literal_surface: String,
    self_reference_surface: SelfReferenceSurface,
    pub kind: TokenKind,
    pub slice: String,
    pub parser_text: String,
    parser_word_pieces: Box<[TokenWordPiece]>,
    pub span: TextSpan,
}

/// Whether a complete token slice has the authored shape of a bare proper
/// name rather than an ordinary rules phrase. This is intentionally a
/// surface-only predicate: callers still decide whether their grammar slot
/// permits a named source reference.
pub fn is_authored_proper_name_phrase(tokens: &[OwnedLexToken]) -> bool {
    let mut saw_word = false;
    for token in tokens {
        let Some(_) = token.as_word() else {
            return false;
        };
        saw_word = true;
        // The literal surface survives case normalization, so a lowered
        // sentence ("untap Hydro-Man" read as a multi-sentence trigger) still
        // shows the authored capitalization.
        let authored = token
            .literal_surface()
            .trim_matches(|ch: char| !ch.is_alphabetic());
        if authored.is_empty() {
            return false;
        }
        let connector = matches!(
            token.parser_text(),
            "a" | "and" | "at" | "de" | "in" | "of" | "on" | "the" | "to"
        );
        if !connector && !authored.chars().next().is_some_and(char::is_uppercase) {
            return false;
        }
    }
    saw_word
}

/// Whether a token slice is a bare identifier-like card name. This deliberately
/// rejects every common rules-language head and is only suitable in grammar
/// slots that independently prove a named source is legal.
pub fn is_bare_card_name_phrase(tokens: &[OwnedLexToken]) -> bool {
    let words = token_word_refs(tokens);
    !words.is_empty()
        && words.len() <= 6
        && tokens.iter().all(|token| token.as_word().is_some())
        && !words.iter().any(|word| {
            matches!(
                *word,
                "a" | "all"
                    | "an"
                    | "another"
                    | "any"
                    | "artifact"
                    | "artifacts"
                    | "battle"
                    | "battles"
                    | "card"
                    | "cards"
                    | "creature"
                    | "creatures"
                    | "each"
                    | "enchantment"
                    | "enchantments"
                    | "equipped"
                    | "it"
                    | "land"
                    | "lands"
                    | "noncreature"
                    | "nonland"
                    | "nontoken"
                    | "opponent"
                    | "opponents"
                    | "permanent"
                    | "permanents"
                    | "planeswalker"
                    | "planeswalkers"
                    | "player"
                    | "players"
                    | "rest"
                    | "revealed"
                    | "source"
                    | "spell"
                    | "spells"
                    | "target"
                    | "targets"
                    | "that"
                    | "the"
                    | "them"
                    | "this"
                    | "those"
                    | "token"
                    | "tokens"
                    | "you"
                    | "your"
            )
        })
}

pub fn render_bare_card_name_surface(tokens: &[OwnedLexToken]) -> String {
    tokens
        .iter()
        .enumerate()
        .map(|(index, token)| {
            let connector = index > 0
                && matches!(
                    token.parser_text(),
                    "a" | "and" | "at" | "de" | "in" | "of" | "on" | "the" | "to"
                );
            if connector {
                return token.parser_text().to_string();
            }
            let mut chars = token.parser_text().chars();
            let Some(first) = chars.next() else {
                return String::new();
            };
            first.to_uppercase().chain(chars).collect()
        })
        .collect::<Vec<_>>()
        .join(" ")
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TokenWordPiece {
    pub text: String,
    pub span: TextSpan,
}

fn build_token_word_pieces(
    kind: TokenKind,
    slice: &str,
    parser_text: &str,
    span: TextSpan,
) -> Box<[TokenWordPiece]> {
    let mut pieces = Vec::new();
    match kind {
        TokenKind::Number => pieces.push(TokenWordPiece {
            text: parser_text.to_string(),
            span,
        }),
        TokenKind::Word => {
            push_normalized_token_words(parser_text, span, false, &mut pieces);
        }
        TokenKind::Tilde => pieces.push(TokenWordPiece {
            text: "this".to_string(),
            span,
        }),
        TokenKind::ManaGroup => {
            let inner = slice.trim_start_matches('{').trim_end_matches('}');
            if !inner.is_empty() {
                push_normalized_token_words(
                    inner,
                    TextSpan {
                        line: span.line,
                        start: span.start.saturating_add(1),
                        end: span.end.saturating_sub(1),
                    },
                    true,
                    &mut pieces,
                );
            }
        }
        TokenKind::Half => pieces.push(TokenWordPiece {
            text: "1/2".to_string(),
            span,
        }),
        _ => {}
    }
    pieces.into_boxed_slice()
}

pub type LexToken = OwnedLexToken;

impl PartialEq<TokenKind> for OwnedLexToken {
    fn eq(&self, other: &TokenKind) -> bool {
        self.kind == *other
    }
}

impl Location for OwnedLexToken {
    fn previous_token_end(&self) -> usize {
        self.span.end
    }

    fn current_token_start(&self) -> usize {
        self.span.start
    }
}

// A dropped token's registered word addresses go back to the allocator; a
// later string at the same address must not inherit their spans.
impl Drop for OwnedLexToken {
    fn drop(&mut self) {
        crate::word_claims::forget_token_words(self);
    }
}

impl OwnedLexToken {
    pub fn new(kind: TokenKind, slice: impl Into<String>, span: TextSpan) -> Self {
        let slice = slice.into();
        let parser_text = parser_text_for_token(kind, slice.as_str());
        let parser_word_pieces =
            build_token_word_pieces(kind, slice.as_str(), parser_text.as_str(), span);
        Self {
            literal_surface: slice.clone(),
            self_reference_surface: SelfReferenceSurface::default(),
            kind,
            slice,
            parser_text,
            parser_word_pieces,
            span,
        }
    }

    pub fn word(slice: impl Into<String>, span: TextSpan) -> Self {
        Self::new(TokenKind::Word, slice, span)
    }

    /// A typed reference substituted for a parsed proper name. Keep the
    /// original word spans on the token so only a reader that consumes the
    /// reference claims them. A discarded parse carries no credit.
    pub fn reference_word(word: impl Into<String>, span: TextSpan, name: &[Self]) -> Self {
        let mut token = Self::word(word, span);
        if crate::word_claims::is_recording() {
            token.self_reference_surface.1 = name.iter()
                .flat_map(|part| part.parser_word_pieces().iter().map(|piece| piece.span))
                .collect();
        }
        token
    }

    pub(crate) fn reference_spans(&self) -> &[TextSpan] {
        &self.self_reference_surface.1
    }

    pub fn comma(span: TextSpan) -> Self {
        Self::new(TokenKind::Comma, ",", span)
    }

    pub fn period(span: TextSpan) -> Self {
        Self::new(TokenKind::Period, ".", span)
    }

    pub fn colon(span: TextSpan) -> Self {
        Self::new(TokenKind::Colon, ":", span)
    }

    pub fn semicolon(span: TextSpan) -> Self {
        Self::new(TokenKind::Semicolon, ";", span)
    }

    pub fn quote(span: TextSpan) -> Self {
        Self::new(TokenKind::Quote, "\"", span)
    }

    #[allow(dead_code)]
    pub fn synthetic_word(slice: impl Into<String>) -> Self {
        Self::word(slice, TextSpan::synthetic())
    }

    #[allow(dead_code)]
    pub fn synthetic_comma() -> Self {
        Self::comma(TextSpan::synthetic())
    }

    pub fn as_word(&self) -> Option<&str> {
        match self.kind {
            TokenKind::Word | TokenKind::Number => Some(self.slice.as_str()),
            // The token's own "this", not a shared static: the word registry
            // keys words by address, and a static would let any "this"
            // literal elsewhere claim the latest tilde's span.
            TokenKind::Tilde => Some(self.parser_text.as_str()),
            _ => None,
        }
    }

    /// Authored spelling for a literal grammar slot. A semantic rewrite must
    /// not reuse the previous token's spelling.
    pub fn literal_surface(&self) -> &str {
        if parser_text_for_token(self.kind, &self.literal_surface) == self.parser_text {
            &self.literal_surface
        } else {
            &self.slice
        }
    }

    pub fn set_literal_surface(&mut self, surface: &str) {
        if parser_text_for_token(self.kind, surface) == self.parser_text {
            self.literal_surface = surface.to_string();
        }
    }

    pub fn parser_text(&self) -> &str {
        self.parser_text.as_str()
    }

    /// The authored card name this "this" token replaced during name
    /// normalization, if any.
    pub fn self_reference_surface(&self) -> Option<&str> {
        self.self_reference_surface.0.as_deref()
    }

    pub fn set_self_reference_surface(&mut self, authored: &str) {
        self.self_reference_surface.0 = Some(authored.into());
    }

    pub fn mana_group_inner(&self) -> Option<&str> {
        if self.kind != TokenKind::ManaGroup {
            return None;
        }
        self.slice
            .strip_prefix('{')
            .and_then(|inner| inner.strip_suffix('}'))
    }

    pub fn parser_word_pieces(&self) -> &[TokenWordPiece] {
        &self.parser_word_pieces
    }

    fn refresh_parser_word_pieces(&mut self) {
        self.parser_word_pieces = build_token_word_pieces(
            self.kind,
            self.slice.as_str(),
            self.parser_text.as_str(),
            self.span,
        );
    }

    pub fn replace_word(&mut self, slice: impl Into<String>) -> bool {
        if matches!(
            self.kind,
            TokenKind::Word | TokenKind::Number | TokenKind::Tilde
        ) {
            // The replaced strings are freed; see `forget_token_words`.
            crate::word_claims::forget_token_words(self);
        }
        match self.kind {
            TokenKind::Word | TokenKind::Number => {
                let slice = slice.into();
                let replacement = parser_text_for_token(self.kind, slice.as_str());
                if replacement != self.parser_text {
                    self.literal_surface = slice.clone();
                    self.self_reference_surface = SelfReferenceSurface::default();
                }
                // A one-word token rewritten to another one-word reading
                // ("creature's" read as its stem "creature", "had" as
                // "have") still stands for the whole authored word: its
                // piece keeps the authored span, not one sized to the
                // replacement's length.
                let authored_single_piece = match &*self.parser_word_pieces {
                    [piece] => Some(piece.span),
                    _ => None,
                };
                self.parser_text = replacement;
                self.slice = slice;
                self.refresh_parser_word_pieces();
                if let (Some(span), [piece]) =
                    (authored_single_piece, &mut *self.parser_word_pieces)
                {
                    piece.span = span;
                }
                true
            }
            TokenKind::Tilde => {
                self.parser_text = "this".to_string();
                self.refresh_parser_word_pieces();
                true
            }
            _ => false,
        }
    }

    pub fn lowercase_word(&mut self) -> bool {
        match self.kind {
            TokenKind::Word | TokenKind::Number => {
                let lowered = self.slice.to_ascii_lowercase();
                self.replace_word(lowered)
            }
            TokenKind::Tilde => true,
            _ => false,
        }
    }

    fn word_eq(&self, expected: &str) -> bool {
        matches!(
            self.kind,
            TokenKind::Word | TokenKind::Number | TokenKind::Tilde
        ) && self
            .parser_text
            .chars()
            .eq(expected.chars().map(normalize_parser_char))
    }

    /// Whether this token is the word `expected`. A match reads the word
    /// (see `word_claims`).
    pub fn is_word(&self, expected: &str) -> bool {
        let matched = self.word_eq(expected);
        if matched {
            crate::word_claims::claim_tokens(std::slice::from_ref(self));
        }
        matched
    }

    pub fn is_any_word(&self, expected: &[&str]) -> bool {
        expected.iter().any(|word| self.is_word(word))
    }

    /// Whether this token is the word `expected`, without reading it: for
    /// scans that look for a word (`position`, `any`, `find` ...). The reader
    /// that goes on to use the found word claims it itself.
    pub fn matches_word(&self, expected: &str) -> bool {
        self.word_eq(expected)
    }

    /// `matches_word` for any of `expected`, without reading the word.
    pub fn matches_any_word(&self, expected: &[&str]) -> bool {
        expected.iter().any(|word| self.word_eq(word))
    }

    pub fn is_comma(&self) -> bool {
        self.kind == TokenKind::Comma
    }

    pub fn is_period(&self) -> bool {
        self.kind == TokenKind::Period
    }

    pub fn is_colon(&self) -> bool {
        self.kind == TokenKind::Colon
    }

    pub fn is_semicolon(&self) -> bool {
        self.kind == TokenKind::Semicolon
    }

    pub fn is_quote(&self) -> bool {
        self.kind == TokenKind::Quote
    }

    pub fn span(&self) -> TextSpan {
        self.span
    }
}

fn has_case_mapping(ch: char) -> bool {
    ch.to_lowercase().ne(std::iter::once(ch)) || ch.to_uppercase().ne(std::iter::once(ch))
}

/// Whether `ch` is part of a word: an ASCII letter or digit, or a letter with
/// a case mapping ("é", "É"). A modifier letter such as the superscript in
/// "2ˣ" has no case mapping and is a separator, so the count still reads "2".
pub fn is_word_char(ch: char) -> bool {
    ch.is_ascii_alphanumeric() || has_case_mapping(ch)
}

fn push_normalized_token_words(
    slice: &str,
    base_span: TextSpan,
    in_mana_braces: bool,
    out: &mut Vec<TokenWordPiece>,
) {
    let mut buffer = String::new();
    let mut piece_start: Option<usize> = None;
    let mut piece_end = base_span.start;
    let chars: Vec<(usize, char)> = slice.char_indices().collect();

    let flush = |buffer: &mut String,
                 out: &mut Vec<TokenWordPiece>,
                 piece_start: &mut Option<usize>,
                 piece_end: &mut usize| {
        if !buffer.is_empty() {
            out.push(TokenWordPiece {
                text: std::mem::take(buffer),
                span: TextSpan {
                    line: base_span.line,
                    start: piece_start.unwrap_or(base_span.start),
                    end: *piece_end,
                },
            });
        }
        *piece_start = None;
    };

    for (idx, (rel_idx, original_ch)) in chars.iter().copied().enumerate() {
        let mut normalized_ch = original_ch;
        if normalized_ch == '−' {
            normalized_ch = '-';
        }
        let prev = if idx > 0 { chars[idx - 1].1 } else { '\0' };
        let next = if idx + 1 < chars.len() {
            chars[idx + 1].1
        } else {
            '\0'
        };
        let is_counter_char = match normalized_ch {
            '+' | '-' => next.is_ascii_digit() || matches!(next, 'x' | 'X' | 'y' | 'Y'),
            '/' => {
                (prev.is_ascii_digit() || matches!(prev, 'x' | 'X' | 'y' | 'Y'))
                    && (next.is_ascii_digit()
                        || next == '-'
                        || next == '+'
                        || matches!(next, 'x' | 'X' | 'y' | 'Y'))
            }
            _ => false,
        };
        let is_mana_hybrid_slash = normalized_ch == '/' && in_mana_braces;

        // A superscript exponent ("2ˣ", Mathemagics) is its own word piece:
        // dropping it would silently read "2ˣ cards" as "2 cards".
        if normalized_ch == 'ˣ' {
            flush(&mut buffer, out, &mut piece_start, &mut piece_end);
            let start = base_span.start + rel_idx;
            out.push(TokenWordPiece {
                text: "ˣ".to_string(),
                span: TextSpan {
                    line: base_span.line,
                    start,
                    end: start + original_ch.len_utf8(),
                },
            });
            continue;
        }

        // Letters outside ASCII are letters too: a name such as "Adéwalé" is
        // one word, not "ad" and "wal" with the accented letters dropped — a
        // split that once left a stray "é" behind when the name was replaced.
        if is_word_char(normalized_ch) || is_counter_char || is_mana_hybrid_slash {
            if piece_start.is_none() {
                piece_start = Some(base_span.start + rel_idx);
            }
            piece_end = base_span.start + rel_idx + original_ch.len_utf8();
            buffer.extend(normalized_ch.to_lowercase());
            continue;
        }

        if matches!(normalized_ch, '\'' | '’' | '‘') {
            if piece_start.is_some() {
                piece_end = base_span.start + rel_idx + original_ch.len_utf8();
            }
            continue;
        }

        flush(&mut buffer, out, &mut piece_start, &mut piece_end);
    }

    flush(&mut buffer, out, &mut piece_start, &mut piece_end);
}

pub fn token_word_pieces_for_token(token: &OwnedLexToken) -> &[TokenWordPiece] {
    token.parser_word_pieces()
}

pub fn word_slice_find_phrase_start_or_zero(words: &[&str], expected: &[&str]) -> Option<usize> {
    crate::word_primitives::find_phrase_start_or_zero(words, expected)
}

pub fn word_slice_find_any_phrase_start<'p>(
    words: &[&str],
    expected: &'p [&'p [&'p str]],
) -> Option<(&'p [&'p str], usize)> {
    crate::word_primitives::find_any_phrase_start(words, expected)
}

pub fn word_slice_find_phrase_value<T: Clone>(
    words: &[&str],
    expected: &[(&[&str], T)],
) -> Option<(T, usize)> {
    crate::word_primitives::find_phrase_value(words, expected)
}

pub fn word_slice_find_any_phrase_start_or_zero<'p>(
    words: &[&str],
    expected: &'p [&'p [&'p str]],
) -> Option<(&'p [&'p str], usize)> {
    crate::word_primitives::find_any_phrase_start_or_zero(words, expected)
}

pub fn word_slice_find_window_by(
    words: &[&str],
    window_len: usize,
    predicate: impl FnMut(&[&str]) -> bool,
) -> Option<usize> {
    crate::word_primitives::find_window_by(words, window_len, predicate)
}

pub fn word_slice_contains_window_by(
    words: &[&str],
    window_len: usize,
    predicate: impl FnMut(&[&str]) -> bool,
) -> bool {
    crate::word_primitives::contains_window_by(words, window_len, predicate)
}

pub fn word_slice_contains_phrase_or_empty(words: &[&str], expected: &[&str]) -> bool {
    crate::word_primitives::sequence_or_empty_occurs(words, expected)
}

pub fn word_slice_contains_any_phrase_or_empty(words: &[&str], expected: &[&[&str]]) -> bool {
    crate::word_primitives::contains_any_phrase_or_empty(words, expected)
}

pub fn word_slice_at_is(words: &[&str], idx: usize, expected: &str) -> bool {
    crate::word_primitives::at_is(words, idx, expected)
}

pub fn word_slice_at_is_any(words: &[&str], idx: usize, expected: &[&str]) -> bool {
    crate::word_primitives::at_is_any(words, idx, expected)
}

pub fn word_slice_first_is(words: &[&str], expected: &str) -> bool {
    crate::word_primitives::first_is(words, expected)
}

pub fn word_slice_first_is_any(words: &[&str], expected: &[&str]) -> bool {
    crate::word_primitives::first_is_any(words, expected)
}

pub fn word_slice_last_is(words: &[&str], expected: &str) -> bool {
    crate::word_primitives::last_is(words, expected)
}

pub fn word_slice_last_is_any(words: &[&str], expected: &[&str]) -> bool {
    crate::word_primitives::last_is_any(words, expected)
}

pub fn word_slice_matching_phrase<'p>(
    words: &[&str],
    expected: &'p [&'p [&'p str]],
) -> Option<&'p [&'p str]> {
    crate::word_primitives::matching_phrase(words, expected)
}

pub fn word_slice_matching_value<T: Clone>(words: &[&str], expected: &[(&[&str], T)]) -> Option<T> {
    crate::word_primitives::matching_value(words, expected)
}

pub fn word_slice_ends_with_any(words: &[&str], expected: &[&[&str]]) -> bool {
    crate::word_primitives::ends_with_any(words, expected)
}

pub fn word_slice_starts_with_at(words: &[&str], idx: usize, expected: &[&str]) -> bool {
    crate::word_primitives::starts_with_at(words, idx, expected)
}

pub fn word_slice_starts_with_any(words: &[&str], expected: &[&[&str]]) -> bool {
    crate::word_primitives::starts_with_any(words, expected)
}

pub fn word_slice_strip_prefix<'a>(
    words: &'a [&'a str],
    expected: &[&str],
) -> Option<&'a [&'a str]> {
    crate::word_primitives::strip_prefix(words, expected)
}

pub fn word_slice_strip_suffix<'a>(
    words: &'a [&'a str],
    expected: &[&str],
) -> Option<&'a [&'a str]> {
    crate::word_primitives::strip_suffix(words, expected)
}

pub fn word_slice_strip_any_prefix<'a, 'p>(
    words: &'a [&'a str],
    expected: &'p [&'p [&'p str]],
) -> Option<(&'p [&'p str], &'a [&'a str])> {
    crate::word_primitives::strip_any_prefix(words, expected)
}

pub fn word_slice_strip_prefix_value<'w, 'a, T: Clone>(
    words: &'w [&'a str],
    expected: &[(&[&str], T)],
) -> Option<(T, &'w [&'a str])> {
    crate::word_primitives::strip_prefix_value(words, expected)
}

pub fn word_slice_strip_first_word<'w, 'a>(
    words: &'w [&'a str],
    expected: &str,
) -> Option<&'w [&'a str]> {
    crate::word_primitives::strip_first_word(words, expected)
}

pub fn word_slice_strip_first_word_value<'w, 'a, T: Clone>(
    words: &'w [&'a str],
    expected: &[(&str, T)],
) -> Option<(T, &'w [&'a str])> {
    crate::word_primitives::strip_first_word_value(words, expected)
}

pub fn word_slice_strip_any_suffix<'a, 'p>(
    words: &'a [&'a str],
    expected: &'p [&'p [&'p str]],
) -> Option<(&'p [&'p str], &'a [&'a str])> {
    crate::word_primitives::strip_any_suffix(words, expected)
}

pub fn word_slice_strip_suffix_value<'w, 'a, T: Clone>(
    words: &'w [&'a str],
    expected: &[(&[&str], T)],
) -> Option<(T, &'w [&'a str])> {
    crate::word_primitives::strip_suffix_value(words, expected)
}

pub fn word_slice_contains_word(words: &[&str], expected: &str) -> bool {
    crate::word_primitives::contains_word(words, expected)
}

pub fn word_slice_contains_any_word(words: &[&str], expected: &[&str]) -> bool {
    crate::word_primitives::contains_any_word(words, expected)
}

pub fn word_slice_contains_no_words(words: &[&str], expected: &[&str]) -> bool {
    crate::word_primitives::contains_no_words(words, expected)
}

pub fn word_slice_contains_all_words(words: &[&str], expected: &[&str]) -> bool {
    crate::word_primitives::contains_all_words(words, expected)
}

pub fn find_token_word_sequence(tokens: &[OwnedLexToken], expected: &[&str]) -> Option<usize> {
    if expected.is_empty() {
        return None;
    }
    crate::slice_primitives::find_window_by(tokens, expected.len(), |window| {
        window
            .iter()
            .zip(expected.iter())
            .all(|(token, expected_word)| token.is_word(expected_word))
    })
}

pub fn find_token_word_sequence_span(
    tokens: &[OwnedLexToken],
    expected: &[&str],
) -> Option<(usize, usize)> {
    find_token_word_sequence(tokens, expected).map(|start| (start, start + expected.len()))
}

pub fn find_any_token_word_sequence_span<'p>(
    tokens: &[OwnedLexToken],
    expected: &'p [&'p [&'p str]],
) -> Option<(&'p [&'p str], usize, usize)> {
    expected
        .iter()
        .filter_map(|phrase| {
            find_token_word_sequence_span(tokens, phrase).map(|(start, end)| (*phrase, start, end))
        })
        .min_by_key(|(_, start, _)| *start)
}

pub fn find_token_word_sequence_value<T: Clone>(
    tokens: &[OwnedLexToken],
    expected: &[(&[&str], T)],
) -> Option<(T, usize, usize)> {
    expected
        .iter()
        .filter_map(|(phrase, value)| {
            find_token_word_sequence_span(tokens, phrase)
                .map(|(start, end)| (value.clone(), start, end))
        })
        .min_by_key(|(_, start, _)| *start)
}

pub fn contains_token_word_sequence(tokens: &[OwnedLexToken], expected: &[&str]) -> bool {
    find_token_word_sequence(tokens, expected).is_some()
}

pub fn token_slice_at_is(tokens: &[OwnedLexToken], idx: usize, expected: &str) -> bool {
    tokens.get(idx).is_some_and(|token| token.is_word(expected))
}

pub fn token_slice_at_is_any(tokens: &[OwnedLexToken], idx: usize, expected: &[&str]) -> bool {
    tokens
        .get(idx)
        .is_some_and(|token| token.is_any_word(expected))
}

pub fn token_slice_first_is(tokens: &[OwnedLexToken], expected: &str) -> bool {
    token_slice_at_is(tokens, 0, expected)
}

pub fn token_slice_first_is_any(tokens: &[OwnedLexToken], expected: &[&str]) -> bool {
    token_slice_at_is_any(tokens, 0, expected)
}

pub fn find_token_word(tokens: &[OwnedLexToken], expected: &str) -> Option<usize> {
    crate::slice_primitives::select_position(tokens, |token| token.is_word(expected))
}

pub fn find_token_any_word(tokens: &[OwnedLexToken], expected: &[&str]) -> Option<usize> {
    crate::slice_primitives::select_position(tokens, |token| token.is_any_word(expected))
}

pub fn rfind_token_word(tokens: &[OwnedLexToken], expected: &str) -> Option<usize> {
    crate::slice_primitives::select_last_position(tokens, |token| token.is_word(expected))
}

pub fn contains_token_word(tokens: &[OwnedLexToken], expected: &str) -> bool {
    find_token_word(tokens, expected).is_some()
}

pub fn contains_token_any_word(tokens: &[OwnedLexToken], expected: &[&str]) -> bool {
    find_token_any_word(tokens, expected).is_some()
}

pub fn find_token_kind(tokens: &[OwnedLexToken], expected: TokenKind) -> Option<usize> {
    crate::slice_primitives::select_position(tokens, |token| token.kind == expected)
}

pub fn contains_token_kind(tokens: &[OwnedLexToken], expected: TokenKind) -> bool {
    find_token_kind(tokens, expected).is_some()
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TokenWordView<'a> {
    words: Vec<&'a str>,
    token_start_indices: Vec<usize>,
    token_end_indices: Vec<usize>,
    token_len: usize,
}

impl<'a> TokenWordView<'a> {
    pub fn new(tokens: &'a [OwnedLexToken]) -> Self {
        crate::word_claims::register_tokens(tokens);
        let mut words = Vec::with_capacity(tokens.len());
        let mut token_start_indices = Vec::with_capacity(tokens.len());
        let mut token_end_indices = Vec::with_capacity(tokens.len());
        let mut token_idx = 0usize;
        while token_idx < tokens.len() {
            let token = &tokens[token_idx];
            let pieces = token_word_pieces_for_token(token);
            if pieces.is_empty() {
                token_idx += 1;
                continue;
            }
            for piece in pieces {
                words.push(piece.text.as_str());
                token_start_indices.push(token_idx);
                token_end_indices.push(token_idx + 1);
            }
            token_idx += 1;
        }
        Self {
            words,
            token_start_indices,
            token_end_indices,
            token_len: tokens.len(),
        }
    }

    pub fn is_empty(&self) -> bool {
        self.words.is_empty()
    }

    pub fn len(&self) -> usize {
        self.words.len()
    }

    pub fn get(&self, idx: usize) -> Option<&'a str> {
        self.words.get(idx).copied()
    }

    pub fn parses_prefix(&self, expected: &[&str]) -> bool {
        crate::word_primitives::parse_sequence_prefix(&self.words, expected)
    }

    pub fn parses_prefix_at(&self, idx: usize, expected: &[&str]) -> bool {
        self.words
            .get(idx..)
            .is_some_and(|tail| crate::word_primitives::parse_sequence_prefix(tail, expected))
    }

    pub fn parses_any_prefix(&self, expected: &[&[&str]]) -> bool {
        expected.iter().any(|phrase| self.parses_prefix(phrase))
    }

    pub fn parses_complete_at(&self, idx: usize, expected: &[&str]) -> bool {
        self.words
            .get(idx..)
            .is_some_and(|tail| crate::word_primitives::parse_sequence_complete(tail, expected))
    }

    pub fn parses_any_complete_at(&self, idx: usize, expected: &[&[&str]]) -> bool {
        expected
            .iter()
            .any(|phrase| self.parses_complete_at(idx, phrase))
    }

    pub fn slice_eq(&self, start: usize, expected: &[&str]) -> bool {
        self.words
            .get(start..start.saturating_add(expected.len()))
            .is_some_and(|slice| {
                let matched = slice
                    .iter()
                    .copied()
                    .zip(expected.iter().copied())
                    .all(|(actual, expected)| actual == expected);
                if matched {
                    crate::word_claims::claim_words(slice);
                }
                matched
            })
    }

    pub fn parse_phrase_start(&self, expected: &[&str]) -> Option<usize> {
        crate::word_primitives::parse_sequence_start(&self.words, expected)
    }

    pub fn parse_any_phrase_start<'p>(
        &self,
        expected: &'p [&'p [&'p str]],
    ) -> Option<(&'p [&'p str], usize)> {
        crate::word_primitives::find_any_phrase_start(&self.words, expected)
    }

    pub fn parse_any_phrase_span(&self, expected: &[&[&str]]) -> Option<(usize, usize)> {
        crate::word_primitives::find_any_phrase_span(&self.words, expected)
            .map(|(_, start, len)| (start, len))
    }

    pub fn find_phrase_value<T: Clone>(&self, expected: &[(&[&str], T)]) -> Option<(T, usize)> {
        word_slice_find_phrase_value(&self.words, expected)
    }

    pub fn find_window_by(
        &self,
        window_len: usize,
        predicate: impl FnMut(&[&str]) -> bool,
    ) -> Option<usize> {
        word_slice_find_window_by(&self.words, window_len, predicate)
    }

    pub fn contains_window_by(
        &self,
        window_len: usize,
        predicate: impl FnMut(&[&str]) -> bool,
    ) -> bool {
        word_slice_contains_window_by(&self.words, window_len, predicate)
    }

    pub fn parses_phrase_anywhere(&self, expected: &[&str]) -> bool {
        crate::word_primitives::sequence_occurs(&self.words, expected)
    }

    pub fn parses_any_phrase_anywhere(&self, expected: &[&[&str]]) -> bool {
        crate::word_primitives::any_sequence_occurs(&self.words, expected)
    }

    pub fn parse_word_position(&self, expected: &str) -> Option<usize> {
        crate::word_primitives::find_word(&self.words, expected)
    }

    pub fn parse_any_word_position(&self, expected: &[&str]) -> Option<usize> {
        crate::word_primitives::find_any_word(&self.words, expected)
    }

    pub fn parse_any_word_position_from(&self, expected: &[&str], start: usize) -> Option<usize> {
        let tail = self.words.get(start..)?;
        crate::word_primitives::find_any_word(tail, expected).map(|idx| start + idx)
    }

    pub fn parse_last_word_position(&self, expected: &str) -> Option<usize> {
        crate::word_primitives::select_last_word_position(&self.words, |word| word == expected)
    }

    pub fn contains_word(&self, expected: &str) -> bool {
        word_slice_contains_word(&self.words, expected)
    }

    pub fn contains_any_word(&self, expected: &[&str]) -> bool {
        word_slice_contains_any_word(&self.words, expected)
    }

    pub fn contains_no_words(&self, expected: &[&str]) -> bool {
        word_slice_contains_no_words(&self.words, expected)
    }

    pub fn contains_all_words(&self, expected: &[&str]) -> bool {
        word_slice_contains_all_words(&self.words, expected)
    }

    pub fn parses_word_at(&self, idx: usize, expected: &str) -> bool {
        word_slice_at_is(&self.words, idx, expected)
    }

    pub fn parses_any_word_at(&self, idx: usize, expected: &[&str]) -> bool {
        word_slice_at_is_any(&self.words, idx, expected)
    }

    pub fn parses_first_word(&self, expected: &str) -> bool {
        word_slice_first_is(&self.words, expected)
    }

    pub fn parses_any_first_word(&self, expected: &[&str]) -> bool {
        word_slice_first_is_any(&self.words, expected)
    }

    pub fn parses_last_word(&self, expected: &str) -> bool {
        word_slice_last_is(&self.words, expected)
    }

    pub fn parses_any_last_word(&self, expected: &[&str]) -> bool {
        word_slice_last_is_any(&self.words, expected)
    }

    pub fn matching_phrase<'p>(&self, expected: &'p [&'p [&'p str]]) -> Option<&'p [&'p str]> {
        word_slice_matching_phrase(&self.words, expected)
    }

    pub fn parse_complete_value<T: Clone>(&self, expected: &[(&[&str], T)]) -> Option<T> {
        word_slice_matching_value(&self.words, expected)
    }

    pub fn parse_prefix_value<'w, T: Clone>(
        &'w self,
        expected: &[(&[&str], T)],
    ) -> Option<(T, &'w [&'a str])> {
        word_slice_strip_prefix_value(&self.words, expected)
    }

    pub fn parse_suffix_value<'w, T: Clone>(
        &'w self,
        expected: &[(&[&str], T)],
    ) -> Option<(T, &'w [&'a str])> {
        word_slice_strip_suffix_value(&self.words, expected)
    }

    pub fn parse_first_word_value<'w, T: Clone>(
        &'w self,
        expected: &[(&str, T)],
    ) -> Option<(T, &'w [&'a str])> {
        word_slice_strip_first_word_value(&self.words, expected)
    }

    pub fn first(&self) -> Option<&str> {
        self.get(0)
    }

    pub fn word_refs(&self) -> Vec<&'a str> {
        self.words.clone()
    }

    pub fn join(&self, separator: &str) -> String {
        self.words.join(separator)
    }

    pub fn owned_words(&self) -> Vec<String> {
        self.words.iter().map(|word| (*word).to_string()).collect()
    }

    pub fn to_word_refs(&self) -> Vec<&'a str> {
        self.word_refs()
    }

    pub fn map_word_to_token_start(&self, word_idx: usize) -> Option<usize> {
        self.token_start_indices.get(word_idx).copied()
    }

    pub fn map_word_to_token_boundary(&self, word_idx: usize) -> Option<usize> {
        self.map_word_to_token_start(word_idx)
    }

    pub fn map_word_or_end_to_token_start(&self, word_idx: usize) -> Option<usize> {
        if word_idx == self.len() {
            Some(self.token_len)
        } else {
            self.map_word_to_token_start(word_idx)
        }
    }

    pub fn map_word_or_end_to_token_boundary(&self, word_idx: usize) -> Option<usize> {
        self.map_word_or_end_to_token_start(word_idx)
    }

    pub fn token_start_indices(&self) -> &[usize] {
        &self.token_start_indices
    }

    pub fn token_index_after_words(&self, word_count: usize) -> Option<usize> {
        if word_count == 0 {
            return Some(0);
        }
        if word_count > self.len() {
            return None;
        }
        self.token_end_indices.get(word_count - 1).copied()
    }

    pub fn token_index_after_words_or_end(&self, word_count: usize) -> Option<usize> {
        if word_count == 0 {
            return Some(0);
        }
        if word_count > self.len() {
            return None;
        }
        if word_count == self.len() {
            return Some(self.token_len);
        }
        self.token_index_after_words(word_count)
    }

    pub fn map_word_span_to_token_range(
        &self,
        start_word: usize,
        end_word: usize,
    ) -> Option<std::ops::Range<usize>> {
        if start_word > end_word || end_word > self.len() {
            return None;
        }
        let start = if start_word == end_word {
            self.token_index_after_words(start_word)?
        } else {
            self.map_word_to_token_start(start_word)?
        };
        let end = self.token_index_after_words(end_word)?;
        Some(start..end)
    }

    pub fn token_span_for_words(
        &self,
        start_word: usize,
        end_word: usize,
    ) -> Option<std::ops::Range<usize>> {
        self.map_word_span_to_token_range(start_word, end_word)
    }
}

#[derive(Debug, Clone, Copy)]
pub struct LexCursor<'a> {
    tokens: &'a [OwnedLexToken],
    pos: usize,
}

pub type LexStream<'a> = TokenSlice<'a, LexToken>;

impl<'a> LexCursor<'a> {
    pub fn new(tokens: &'a [OwnedLexToken]) -> Self {
        Self { tokens, pos: 0 }
    }

    pub fn peek(&self) -> Option<&'a OwnedLexToken> {
        self.tokens.get(self.pos)
    }

    pub fn peek_n(&self, offset: usize) -> Option<&'a OwnedLexToken> {
        self.tokens.get(self.pos + offset)
    }

    pub fn advance(&mut self) -> Option<&'a OwnedLexToken> {
        let token = self.peek()?;
        self.pos += 1;
        Some(token)
    }

    pub fn remaining(&self) -> &'a [OwnedLexToken] {
        self.tokens.get(self.pos..).unwrap_or_default()
    }

    pub fn position(&self) -> usize {
        self.pos
    }
}

pub fn token_word_refs(tokens: &[OwnedLexToken]) -> Vec<&str> {
    crate::word_claims::register_tokens(tokens);
    tokens.iter().filter_map(OwnedLexToken::as_word).collect()
}

pub fn synthetic_word_tokens<I, W>(words: I) -> Vec<OwnedLexToken>
where
    I: IntoIterator<Item = W>,
    W: AsRef<str>,
{
    words
        .into_iter()
        .map(|word| {
            // While claims are recorded, a word handed out from authored
            // tokens keeps its source span, so readers of the rebuilt tokens
            // claim the authored word.
            if let Some(span) = crate::word_claims::authored_word_span(word.as_ref()) {
                let mut token = OwnedLexToken::word(word.as_ref(), span);
                // A normalized word ("wasnt" from "wasn't") is shorter than
                // its authored span; its one piece still covers that span.
                if let [piece] = &mut *token.parser_word_pieces {
                    piece.span = span;
                }
                return token;
            }
            OwnedLexToken::synthetic_word(word.as_ref())
        })
        .collect()
}

/// Word tokens for a phrase the grammar holds as text — a created token's
/// name, a source reference it rendered earlier. The word pieces come out the
/// same as the lexer would produce for those words, without lexing at parse
/// time; punctuation stays attached to its word and is ignored by matching.
pub fn synthetic_phrase_tokens(phrase: &str) -> Vec<OwnedLexToken> {
    synthetic_word_tokens(phrase.split_whitespace())
}

pub fn parser_token_word_refs(tokens: &[OwnedLexToken]) -> Vec<&str> {
    crate::word_claims::register_tokens(tokens);
    let mut words = Vec::new();
    for token in tokens {
        for piece in token.parser_word_pieces() {
            words.push(piece.text.as_str());
        }
    }
    words
}

pub fn parser_token_word_positions(tokens: &[OwnedLexToken]) -> Vec<(usize, &str)> {
    crate::word_claims::register_tokens(tokens);
    let mut positions = Vec::new();
    for (token_idx, token) in tokens.iter().enumerate() {
        for piece in token.parser_word_pieces() {
            positions.push((token_idx, piece.text.as_str()));
        }
    }
    positions
}

fn render_needs_space(prev: &OwnedLexToken, current: &OwnedLexToken) -> bool {
    // Adjacent spans mean the authored text had no space between them. A
    // synthesized token has no position, so it can never be adjacent.
    let positioned = prev.span != TextSpan::synthetic() && current.span != TextSpan::synthetic();
    if positioned && prev.span.end == current.span.start {
        return false;
    }
    if positioned && prev.kind == TokenKind::Quote && current.kind == TokenKind::Word
        && prev.span.end < current.span.start {
        return true;
    }

    if matches!(
        current.kind,
        TokenKind::Comma
            | TokenKind::Period
            | TokenKind::Colon
            | TokenKind::Semicolon
            | TokenKind::Question
            | TokenKind::Bang
            | TokenKind::RParen
            | TokenKind::RBracket
    ) {
        return false;
    }

    !matches!(
        prev.kind,
        TokenKind::LBracket
            | TokenKind::LParen
            | TokenKind::Quote
            | TokenKind::Apostrophe
            | TokenKind::Plus
            | TokenKind::Dash
    )
}

/// Render a grammar-proven literal token span with its preserved spelling.
pub fn render_literal_token_slice(tokens: &[OwnedLexToken]) -> String {
    let mut literal_tokens = tokens.to_vec();
    for token in &mut literal_tokens {
        token.slice = token.literal_surface().to_string();
    }
    render_token_slice(&literal_tokens)
}

pub fn render_token_slice(tokens: &[OwnedLexToken]) -> String {
    fn needs_space(prev: &OwnedLexToken, current: &OwnedLexToken) -> bool {
        render_needs_space(prev, current)
    }

    let mut rendered = String::new();
    let mut previous_token = None;

    for token in tokens {
        if let Some(previous_token) = previous_token
            && needs_space(previous_token, token)
        {
            rendered.push(' ');
        }
        rendered.push_str(&token.slice);
        previous_token = Some(token);
    }

    rendered
}

#[allow(dead_code)]
pub fn trim_lexed_commas(tokens: &[OwnedLexToken]) -> &[OwnedLexToken] {
    let mut start = 0usize;
    let mut end = tokens.len();
    while start < end && tokens[start].kind == TokenKind::Comma {
        start += 1;
    }
    while end > start && tokens[end - 1].kind == TokenKind::Comma {
        end -= 1;
    }
    &tokens[start..end]
}

pub fn split_lexed_sentences(tokens: &[OwnedLexToken]) -> Vec<&[OwnedLexToken]> {
    let mut sentences = Vec::new();
    let mut start = 0usize;
    let mut paren_depth = 0u32;
    // Explicit program brackets define an outer instruction scope. Periods
    // and child-quote endings inside them belong to that nested program.
    let mut bracket_depth = 0u32;
    let mut inside_quotes = false;
    let mut last_inner_token_was_period = false;

    let quoted_period_continues_sentence =
        |next: Option<&OwnedLexToken>, after: Option<&OwnedLexToken>, third: Option<&OwnedLexToken>, fourth: Option<&OwnedLexToken>, fifth: Option<&OwnedLexToken>| match next {
            // A choice separator continues the enclosing instruction even
            // when a mode ends in a complete quoted child ability.
            Some(token) if matches!(token.kind, TokenKind::Comma | TokenKind::Semicolon | TokenKind::Pipe) => true,
            Some(token)
                if token.kind == TokenKind::Word
                    && matches!(
                        token.parser_text(),
                        "and" | "attached" | "during" | "for" | "until" | "where" | "with" | "without"
                    ) =>
            {
                true
            }
            Some(token) if token.is_word("as") && after.is_some_and(|t|t.is_word("you"))
                && third.is_some_and(|t|t.is_word("cast"))
                && (fourth.is_some_and(|t|t.is_any_word(&["it","them"]))
                    || (fourth.is_some_and(|t|t.is_word("that"))&&fifth.is_some_and(|t|t.is_word("spell")))) => true,
            // `"..." this turn` continues the sentence; `"..." this creature
            // loses ...` (a normalized card name) starts a new one.
            Some(token) if token.kind == TokenKind::Word && token.parser_text() == "this" => {
                after.is_some_and(|after| {
                    after.kind == TokenKind::Word && matches!(after.parser_text(), "turn" | "way")
                })
            }
            _ => false,
        };

    for (idx, token) in tokens.iter().enumerate() {
        match token.kind {
            TokenKind::LParen => {
                paren_depth = paren_depth.saturating_add(1);
                last_inner_token_was_period = false;
            }
            TokenKind::RParen => {
                paren_depth = paren_depth.saturating_sub(1);
                last_inner_token_was_period = false;
            }
            TokenKind::LBracket if !inside_quotes => {
                bracket_depth = bracket_depth.saturating_add(1);
                last_inner_token_was_period = false;
            }
            TokenKind::RBracket if !inside_quotes => {
                bracket_depth = bracket_depth.saturating_sub(1);
                last_inner_token_was_period = false;
            }
            TokenKind::Quote => {
                if inside_quotes
                    && paren_depth == 0
                    && bracket_depth == 0
                    && last_inner_token_was_period
                    && !quoted_period_continues_sentence(tokens.get(idx + 1), tokens.get(idx + 2),tokens.get(idx+3),tokens.get(idx+4),tokens.get(idx+5))
                {
                    sentences.push(&tokens[start..=idx]);
                    start = idx + 1;
                }
                inside_quotes = !inside_quotes;
                last_inner_token_was_period = false;
            }
            TokenKind::Period if inside_quotes => {
                last_inner_token_was_period = true;
            }
            // A nested single-quoted rule closing right after its own period
            // keeps that period sentence-final for the enclosing quote.
            TokenKind::Apostrophe if inside_quotes && last_inner_token_was_period => {}
            TokenKind::Period if paren_depth == 0 && bracket_depth == 0 && !inside_quotes => {
                if start < idx {
                    sentences.push(&tokens[start..idx]);
                }
                start = idx + 1;
                last_inner_token_was_period = false;
            }
            _ => last_inner_token_was_period = false,
        }
    }

    if start < tokens.len() {
        sentences.push(&tokens[start..]);
    }

    sentences
}

/// Lex compiler-generated rules text (a defined expansion). Every token and
/// word piece carries the synthetic span, so no authored word is claimed or
/// left unread through these tokens.
pub fn lex_synthetic(text: &str) -> Result<Vec<OwnedLexToken>, CardTextError> {
    let mut tokens = lex_line(text, 0)?;
    for token in &mut tokens {
        token.span = TextSpan::synthetic();
        for piece in token.parser_word_pieces.iter_mut() {
            piece.span = TextSpan::synthetic();
        }
    }
    Ok(tokens)
}

pub fn lex_line(line: &str, line_index: usize) -> Result<Vec<OwnedLexToken>, CardTextError> {
    let mut tokens = Vec::new();

    for (kind_result, span) in TokenKind::lexer(line).spanned() {
        let start = span.start;
        let end = span.end;
        let slice = &line[start..end];
        let span = TextSpan {
            line: line_index,
            start,
            end,
        };

        let Ok(kind) = kind_result else {
            let display_line = line_index + 1;
            return Err(CardTextError::ParseError(format!(
                "rewrite lexer encountered an unsupported token {slice:?} on line {display_line} at {start}..{end}",
            )));
        };

        tokens.push(OwnedLexToken::new(kind, slice, span));
    }

    Ok(tokens)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn grouped_decimal_numbers_preserve_literal_spans_and_normalized_values() {
        let line = "When there are 1,000 counters, each opponent loses 1,000,000 life.";
        let tokens = lex_line(line, 7).unwrap();
        let numbers = tokens
            .iter()
            .filter(|token| token.kind == TokenKind::Number)
            .collect::<Vec<_>>();
        assert_eq!(numbers.len(), 2);
        for (number, literal, normalized) in [
            (numbers[0], "1,000", "1000"),
            (numbers[1], "1,000,000", "1000000"),
        ] {
            assert_eq!(number.literal_surface(), literal);
            assert_eq!(number.parser_text(), normalized);
            assert_eq!(&line[number.span.start..number.span.end], literal);
            assert_eq!(
                number.parser_word_pieces(),
                &[TokenWordPiece {
                    text: normalized.into(),
                    span: number.span
                }]
            );
        }
        assert_eq!(tokens.iter().filter(|token| token.is_comma()).count(), 1);
        assert_eq!(render_token_slice(&tokens), line);
        for list in ["1, 000", "1, 2, 3", "1,00", "12,34"] {
            assert!(
                lex_line(list, 0)
                    .unwrap()
                    .iter()
                    .any(|token| token.is_comma()),
                "list or malformed grouping: {list}"
            );
        }
    }

    #[test]
    fn lex_line_normalizes_tilde_and_curly_punctuation() {
        let tokens = lex_line("~ deals ½ damage — it’s fine.", 0).expect("line should lex");

        assert_eq!(tokens[0].parser_text(), "this");
        assert_eq!(tokens[2].parser_text(), "1/2");
        assert_eq!(tokens[4].kind, TokenKind::EmDash);
        assert_eq!(tokens[5].parser_text(), "it's");
    }

    #[test]
    fn lex_line_preserves_ampersand_name_connectors() {
        let tokens = lex_line("Minsc & Boo deals damage.", 0).expect("card name should lex");
        assert_eq!(tokens[1].kind, TokenKind::Word);
        assert_eq!(tokens[1].as_word(), Some("&"));
        assert_eq!(render_token_slice(&tokens[..3]), "Minsc & Boo");

        assert!(
            lex_line("Minsc % Boo deals damage.", 0).is_err(),
            "unrelated symbols must remain unsupported"
        );
    }

    #[test]
    fn split_lexed_sentences_starts_an_outside_then_after_a_closed_quote() {
        let tokens =
            lex_line("Gain \"Draw a card.\" Then scry 1. Untap this creature.", 0).expect("lex");
        let sentences = split_lexed_sentences(&tokens);

        assert_eq!(sentences.len(), 3);
        assert_eq!(render_token_slice(sentences[0]), "Gain \"Draw a card.\"");
        assert_eq!(render_token_slice(sentences[1]), "Then scry 1");
        assert_eq!(render_token_slice(sentences[2]), "Untap this creature");
    }

    #[test]
    fn split_lexed_sentences_keeps_then_inside_an_open_quote() {
        let tokens =
            lex_line("Gain \"Draw a card. Then scry 1.\" Untap this creature.", 0).expect("lex");
        let sentences = split_lexed_sentences(&tokens);

        assert_eq!(sentences.len(), 2);
        assert_eq!(
            render_token_slice(sentences[0]),
            "Gain \"Draw a card. Then scry 1.\""
        );
        assert_eq!(render_token_slice(sentences[1]), "Untap this creature");
    }

    #[test]
    fn token_word_view_tracks_split_mana_words() {
        let tokens = lex_line("{W/U} and target non-Human creature", 0).expect("lex");
        let view = TokenWordView::new(&tokens);

        assert_eq!(
            view.word_refs(),
            vec!["w/u", "and", "target", "non", "human", "creature"]
        );
        assert_eq!(
            view.parse_phrase_start(&["target", "non", "human"]),
            Some(2)
        );
    }
}

#[cfg(test)]
mod literal_surface_tests {
    use super::*;

    #[test]
    fn literal_surface_survives_case_normalization_but_not_semantic_replacement() {
        let mut token = OwnedLexToken::word("Nature's", TextSpan::synthetic());
        token.lowercase_word();
        assert_eq!(token.as_word(), Some("nature's"));
        assert_eq!(token.literal_surface(), "Nature's");
        token.replace_word("creature");
        assert_eq!(token.literal_surface(), "creature");
        token.set_literal_surface("Nissa");
        assert_eq!(token.literal_surface(), "creature");
    }
}

#[cfg(test)]
mod cast_grant_quote_boundaries {
 use super::*;
 #[test]
 fn a_cast_grant_suffix_remains_with_its_quoted_program(){
  for suffix in ["as you cast it","as you cast them","as you cast that spell"]{
   let tokens=lex_line(&format!("The next creature spell you cast this turn gains \"This spell costs {{1}} less to cast.\" {suffix}. Draw a card."),0).unwrap();
   let sentences=split_lexed_sentences(&tokens);assert_eq!(sentences.len(),2);assert!(render_token_slice(sentences[0]).ends_with(suffix));
  }
 }
 #[test]
 fn an_independent_cast_announcement_starts_a_new_sentence(){
  let tokens=lex_line("This creature gains \"Draw a card.\" As you cast this spell, choose a color.",0).unwrap();
  assert_eq!(split_lexed_sentences(&tokens).len(),2);
 }
}

#[cfg(test)]
mod quoted_instruction_menu_sentence_tests {
    use super::*;
    #[test]
    fn quoted_branch_period_does_not_end_an_explicit_pipe_menu(){
        let text="Choose one instruction — Create an artifact token with \"Flying.\" | Create an artifact token with \"Haste.\". Draw a card.";
        let tokens=lex_line(text,0).unwrap();let sentences=split_lexed_sentences(&tokens);
        assert_eq!(sentences.len(),2,"only the explicit outer period ends the instruction menu");
        assert!(sentences[0].iter().any(|token|token.kind==TokenKind::Pipe));
        assert_eq!(parser_token_word_refs(sentences[1]),["draw","a","card"]);
    }
}

#[cfg(test)]
mod bounded_program_sentence_scope_tests {
    use super::*;
    #[test]
    fn nested_bracket_program_and_quoted_cost_keep_one_outer_instruction() {
        let text="Perform the example action with tokens created this way if any are created: [You may pay the cost \"Exile a creature card; Exile an instant or sorcery card\". If you do, do the following: [You gain 1 life. Draw a card.]]. The token enters tapped.";
        let tokens=lex_line(text,0).unwrap();let sentences=split_lexed_sentences(&tokens);
        assert_eq!(sentences.len(),2);assert_eq!(sentences[0].last().unwrap().kind,TokenKind::RBracket);
        assert_eq!(sentences[0].iter().filter(|token|token.kind==TokenKind::RBracket).count(),2);
        assert_eq!(token_word_refs(sentences[1]),["The","token","enters","tapped"]);
        assert_eq!(parser_token_word_refs(sentences[1]),["the","token","enters","tapped"]);
    }
    #[test]
    fn child_rule_quote_end_cannot_split_its_enclosing_bounded_program() {
        let tokens=lex_line("Do the following: [Target creature gains \"Whenever this creature attacks, draw a card.\". You gain 1 life.]. Draw a card.",0).unwrap();
        let sentences=split_lexed_sentences(&tokens);assert_eq!(sentences.len(),2);
        assert_eq!(sentences[0].last().unwrap().kind,TokenKind::RBracket);
        assert_eq!(token_word_refs(sentences[1]),["Draw","a","card"]);
        assert_eq!(parser_token_word_refs(sentences[1]),["draw","a","card"]);
    }
}
