use super::*;
use crate::lexer::{parser_token_word_positions, parser_token_word_refs};
use ironsmith_core::{BattlefieldEntryCounterSpec, BattlefieldEntryCounterSurface, Value};
use winnow::error::{ContextError, ErrMode, ModalResult};

#[path = "search_library/duration_shapes.rs"]
mod duration_shapes;
#[path = "search_library/exile_shapes.rs"]
mod exile_shapes;
#[path = "search_library/shuffle_shapes.rs"]
mod shuffle_shapes;

pub use duration_shapes::*;
pub use exile_shapes::*;
pub use shuffle_shapes::*;

#[path = "search_library/same_name_references.rs"]
mod same_name_references;
pub use same_name_references::*;
const EACH_OF_THEM_SUBJECT: &[&str] = &["each", "of", "them"];
const DIFFERENT_NAMES_CLAUSES: &[&[&str]] = &[
    &["with", "different", "names"],
    &["that", "have", "different", "names"],
    // "Dragon cards not named Tiamat that each have different names"
    &["that", "each", "have", "different", "names"],
];
const LIFE_FOLLOWUP_PREFIXES: &[&[&str]] = &[
    &["you", "gain"],
    &["target", "player", "gains"],
    &["target", "player", "gain"],
];
const FACE_DOWN_PHRASE: &[&str] = &["face", "down"];
const BATTLEFIELD_HAND_ONE_MARKER_WORDS: &[&str] = &["battlefield", "hand", "one"];
const YOUR_OR_THEIR_LIBRARY_FOR_PREFIX_PATTERN: &[&[&str]] =
    &[&["your", "library", "for"], &["their", "library", "for"]];
const YOUR_OR_THEIR_LIBRARY_GRAVEYARD_FOR_PREFIX_PATTERN: &[&[&str]] = &[
    &["your", "library", "and/or", "graveyard", "for"],
    &["their", "library", "and/or", "graveyard", "for"],
    &["your", "library", "and", "graveyard", "for"],
    &["their", "library", "and", "graveyard", "for"],
    &["your", "library", "and", "or", "graveyard", "for"],
    &["their", "library", "and", "or", "graveyard", "for"],
    &["your", "graveyard", "and/or", "library", "for"],
    &["their", "graveyard", "and/or", "library", "for"],
    &["your", "graveyard", "and", "library", "for"],
    &["their", "graveyard", "and", "library", "for"],
    &["your", "graveyard", "and", "or", "library", "for"],
    &["their", "graveyard", "and", "or", "library", "for"],
];
const CONTROLLER_GRAVEYARD_HAND_LIBRARY_FOR_PREFIX_PATTERN: &[&[&str]] = &[
    &[
        "its",
        "controller",
        "graveyard",
        "hand",
        "and",
        "library",
        "for",
    ],
    &[
        "its",
        "controllers",
        "graveyard",
        "hand",
        "and",
        "library",
        "for",
    ],
];
const CONTROLLER_SUFFIX_GRAVEYARD_HAND_LIBRARY_FOR_PREFIX_PATTERN: &[&[&str]] = &[
    &[
        "the",
        "graveyard",
        "hand",
        "and",
        "library",
        "of",
        "that",
        "spells",
        "controller",
        "for",
    ],
    &[
        "graveyard",
        "hand",
        "and",
        "library",
        "of",
        "that",
        "spells",
        "controller",
        "for",
    ],
    &[
        "the",
        "graveyard",
        "hand",
        "and",
        "library",
        "of",
        "that",
        "objects",
        "controller",
        "for",
    ],
    &[
        "graveyard",
        "hand",
        "and",
        "library",
        "of",
        "that",
        "objects",
        "controller",
        "for",
    ],
];
const OWNER_GRAVEYARD_HAND_LIBRARY_FOR_PREFIX_PATTERN: &[&[&str]] = &[
    &["its", "owner", "graveyard", "hand", "and", "library", "for"],
    &[
        "its",
        "owners",
        "graveyard",
        "hand",
        "and",
        "library",
        "for",
    ],
];
const TARGET_PLAYER_GRAVEYARD_HAND_LIBRARY_FOR_PREFIX_PATTERN: &[&[&str]] = &[
    &[
        "target",
        "player",
        "graveyard",
        "hand",
        "and",
        "library",
        "for",
    ],
    &[
        "target",
        "players",
        "graveyard",
        "hand",
        "and",
        "library",
        "for",
    ],
];
const TARGET_OPPONENT_GRAVEYARD_HAND_LIBRARY_FOR_PREFIX_PATTERN: &[&[&str]] = &[
    &[
        "target",
        "opponent",
        "graveyard",
        "hand",
        "and",
        "library",
        "for",
    ],
    &[
        "target",
        "opponents",
        "graveyard",
        "hand",
        "and",
        "library",
        "for",
    ],
];
const TARGET_PLAYER_LIBRARY_FOR_PREFIX_PATTERN: &[&[&str]] = &[
    &["target", "player", "library", "for"],
    &["target", "players", "library", "for"],
];
const TARGET_OPPONENT_LIBRARY_FOR_PREFIX_PATTERN: &[&[&str]] = &[
    &["target", "opponent", "library", "for"],
    &["target", "opponents", "library", "for"],
];
const THAT_PLAYER_LIBRARY_FOR_PREFIX_PATTERN: &[&[&str]] = &[
    &["that", "player", "library", "for"],
    &["that", "players", "library", "for"],
];
const THAT_PLAYER_GRAVEYARD_HAND_LIBRARY_FOR_PREFIX_PATTERN: &[&[&str]] = &[
    &[
        "that",
        "player",
        "graveyard",
        "hand",
        "and",
        "library",
        "for",
    ],
    &[
        "that",
        "players",
        "graveyard",
        "hand",
        "and",
        "library",
        "for",
    ],
];
const CONTROLLER_LIBRARY_FOR_PREFIX_PATTERN: &[&[&str]] = &[
    &["its", "controller", "library", "for"],
    &["its", "controllers", "library", "for"],
];
const OWNER_LIBRARY_FOR_PREFIX_PATTERN: &[&[&str]] = &[
    &["its", "owner", "library", "for"],
    &["its", "owners", "library", "for"],
];
const ON_TOP_OF_LIBRARY_PHRASE: &[&str] = &["on", "top", "of", "library"];
const FROM_THE_TOP_PREFIX: &[&str] = &["from", "the", "top"];
const BASIC_LAND_TYPE_SEARCH_SELECTOR: &[&str] =
    &["land", "card", "of", "each", "basic", "land", "type"];
const ANY_NUMBER_PREFIX: &[&str] = &["any", "number"];
const UP_TO_PREFIX: &[&str] = &["up", "to"];
const UP_TO_X_PREFIX: &[&str] = &["up", "to", "x"];

fn search_library_token_is_any_word(token: &OwnedLexToken, words: &[&str]) -> bool {
    token.as_word().is_some_and(|_| {
        let text = token.parser_text();
        search_library_words_have_word(words, text)
    })
}

fn search_library_words_have_word(words: &[&str], expected: &str) -> bool {
    let mut idx = 0usize;
    while idx < words.len() {
        if words[idx] == expected {
            return true;
        }
        idx += 1;
    }
    false
}

fn search_library_words_equal_any(words: &[&str], phrases: &[&[&str]]) -> bool {
    let mut idx = 0usize;
    while idx < phrases.len() {
        if search_word_stream_eq_phrase(words, phrases[idx]) {
            return true;
        }
        idx += 1;
    }
    false
}

fn dynamic_search_word_phrase<'phrase, 'input>(
    phrase: &'phrase [&'phrase str],
) -> impl Parser<&'input [&'input str], (), ErrMode<ContextError>> + 'phrase {
    move |input: &mut &'input [&'input str]| {
        if phrase.is_empty() || input.len() < phrase.len() {
            return Err(primitives::backtrack_err(
                "search word phrase",
                "non-empty matching phrase",
            ));
        }
        let (candidate, rest) = input.split_at(phrase.len());
        if candidate
            .iter()
            .copied()
            .zip(phrase.iter().copied())
            .all(|(actual, expected)| actual == expected)
        {
            *input = rest;
            Ok(())
        } else {
            Err(primitives::backtrack_err(
                "search word phrase",
                "matching phrase",
            ))
        }
    }
}

fn search_word_stream_starts_with_any(words: &[&str], phrases: &[&[&str]]) -> bool {
    for phrase in phrases {
        let mut input = words;
        if dynamic_search_word_phrase(phrase)
            .parse_next(&mut input)
            .is_ok()
        {
            return true;
        }
    }
    false
}

fn search_word_stream_matches_at_some_offset(words: &[&str], phrase: &[&str]) -> bool {
    for start in 0..=words.len() {
        let mut input = &words[start..];
        if dynamic_search_word_phrase(phrase)
            .parse_next(&mut input)
            .is_ok()
        {
            return true;
        }
    }
    false
}

fn search_word_stream_eq_phrase(words: &[&str], phrase: &[&str]) -> bool {
    if words.len() != phrase.len() {
        return false;
    }
    let mut input = words;
    dynamic_search_word_phrase(phrase)
        .parse_next(&mut input)
        .is_ok()
        && input.is_empty()
}

fn search_library_words_contain_all(words: &[&str], required: &[&str]) -> bool {
    required
        .iter()
        .all(|required_word| words.iter().any(|word| word == required_word))
}

fn search_library_words_are_default_card_selector(words: &[&str]) -> bool {
    words.is_empty()
        || search_word_stream_eq_phrase(words, &["card"])
        || search_word_stream_eq_phrase(words, &["cards"])
        || search_word_stream_eq_phrase(words, &["any", "card"])
}

fn search_library_prefix_len(
    tokens: &[OwnedLexToken],
    phrase: &'static [&'static str],
) -> Option<usize> {
    primitives::parse_prefix(tokens, primitives::phrase(phrase))
        .map(|(_, rest)| tokens.len().saturating_sub(rest.len()))
}

fn search_library_word_index(words: &[&str], expected: &str) -> Option<usize> {
    let mut idx = 0usize;
    while idx < words.len() {
        if words[idx] == expected {
            return Some(idx);
        }
        idx += 1;
    }
    None
}

pub fn last_non_article_parser_word_token_idx(
    parser_words: &[(usize, &str)],
    end_exclusive: usize,
) -> Option<usize> {
    let mut idx = end_exclusive;
    while idx > 0 {
        idx -= 1;
        if !is_article(parser_words[idx].1) {
            return Some(parser_words[idx].0);
        }
    }
    None
}

pub fn normalize_subject_routing_word(word: &str) -> String {
    let bytes = word.as_bytes();
    if bytes.len() >= 2 && bytes[bytes.len() - 2] == b'\'' && bytes[bytes.len() - 1] == b's' {
        let stem = &word[..word.len() - 2];
        return format!("{stem}s");
    }
    if bytes.last() == Some(&b'\'') {
        return word[..word.len() - 1].to_string();
    }
    word.to_string()
}

pub fn subject_routing_word_refs(tokens: &[OwnedLexToken]) -> Vec<String> {
    parser_token_word_refs(tokens)
        .into_iter()
        .map(normalize_subject_routing_word)
        .collect()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SearchLibrarySentenceHeadSplit<'a> {
    pub subject_tokens: &'a [OwnedLexToken],
    pub search_tokens: &'a [OwnedLexToken],
    pub sentence_has_direct_may: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SearchLibraryClauseMarkers {
    pub for_idx: usize,
    pub put_idx: Option<usize>,
    pub exile_idx: Option<usize>,
    pub reveal_idx: Option<usize>,
    pub shuffle_idx: Option<usize>,
    pub filter_boundary: usize,
    pub has_explicit_destination: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SearchLibraryFilterBoundary {
    pub filter_end: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SearchLibraryDiscardFollowupBoundary {
    pub discard_idx: usize,
    pub discard_end: usize,
    pub shuffle_idx: usize,
}

#[derive(Debug, Clone, PartialEq)]
pub struct SearchLibraryEffectRouting {
    pub destination: Zone,
    pub reveal: bool,
    pub reveal_reference_surface: Option<crate::effect::SearchResultReferenceSurface>,
    pub shuffle: bool,
    pub face_down_exile: bool,
    pub shuffle_face_down_pile: bool,
    pub split_battlefield_and_hand: bool,
    pub has_tapped_modifier: bool,
    pub battlefield_entry_counters: Vec<BattlefieldEntryCounterSpec>,
    /// Whether the put clause hands the found card to you ("… and put it onto
    /// the battlefield under your control"). Searching another player's library
    /// otherwise leaves the card under ITS owner's control.
    pub enters_under_your_control: bool,
    /// "… onto the battlefield under target player's control".
    pub enters_under_target_player_control: bool,
    pub library_position_from_top: Option<Value>,
    pub result_reference_surface: crate::effect::SearchResultReferenceSurface,
    pub search_top_in_any_order_surface: bool,
}

/// Parse counters authored as part of a searched card's battlefield entry,
/// for example `put it onto the battlefield tapped with a stun counter on it`.
/// The counter belongs to the enter event itself, not to a later instruction.
fn search_library_battlefield_entry_counters(words: &[&str]) -> Vec<BattlefieldEntryCounterSpec> {
    let mut counters = Vec::new();
    let Some(battlefield_idx) =
        crate::slice_primitives::select_position(words, |word| *word == "battlefield")
    else {
        return counters;
    };
    // Restrict the scan to the destination clause. Filter text before the put
    // action can contain its own `with` (for example `with mana value X or
    // less`); treating that as an entry-counter prefix duplicates the actual
    // trailing `with X additional +1/+1 counters on it` clause.
    for (relative_with_idx, word) in words[battlefield_idx + 1..].iter().enumerate() {
        if *word != "with" {
            continue;
        }
        let with_idx = battlefield_idx + 1 + relative_with_idx;
        let Some(counter_offset) =
            crate::slice_primitives::select_position(&words[with_idx + 1..], |word| {
                matches!(*word, "counter" | "counters")
            })
        else {
            continue;
        };
        let counter_idx = with_idx + 1 + counter_offset;
        if !crate::word_primitives::parse_sequence_prefix(&words[counter_idx + 1..], &["on", "it"])
        {
            continue;
        }
        let descriptor = &words[with_idx + 1..=counter_idx];
        let Some(counter_type) = crate::grammar::filters::parse_counter_type_words(descriptor)
        else {
            continue;
        };
        let mut amount = match descriptor.first().copied() {
            Some("a" | "an") => Value::Fixed(1),
            Some("x") => Value::X,
            Some(number) => crate::util::parse_number_word_i32(number)
                .filter(|amount| *amount > 0)
                .map(Value::Fixed)
                .unwrap_or(Value::Fixed(1)),
            None => continue,
        };
        if descriptor.contains(&"additional") {
            amount =
                amount.with_surface_hint(ironsmith_core::ValueSurfaceHint::AdditionalEntryCounter);
        }
        // "with <amount> [additional] <kind> counter(s) on it".
        crate::word_claims::claim_words(&words[with_idx..counter_idx + 3]);
        counters.push(BattlefieldEntryCounterSpec::new(
            counter_type,
            amount,
            BattlefieldEntryCounterSurface::Inline,
        ));
    }
    counters
}

fn search_library_reference_surface_after(
    words: &[&str],
    action: &str,
) -> Option<crate::effect::SearchResultReferenceSurface> {
    words.iter().enumerate().find_map(|(action_idx, word)| {
        if *word != action {
            return None;
        }
        match words.get(action_idx + 1..) {
            Some(["the", "card", ..]) => Some(crate::effect::SearchResultReferenceSurface::TheCard),
            Some(["that", "card", ..]) => {
                Some(crate::effect::SearchResultReferenceSurface::ThatCard)
            }
            Some(["those", "cards", ..]) => {
                Some(crate::effect::SearchResultReferenceSurface::ThoseCards)
            }
            Some(["it", ..]) => Some(crate::effect::SearchResultReferenceSurface::It),
            Some(["them", ..]) => Some(crate::effect::SearchResultReferenceSurface::Them),
            _ => None,
        }
    })
}

#[derive(Debug, Clone, PartialEq)]
pub struct SearchLibrarySubjectRouting {
    pub player: PlayerAst,
    pub search_player_target: Option<TargetAst>,
    pub forced_library_owner: Option<PlayerFilter>,
    pub search_zones_override: Option<Vec<Zone>>,
}

#[derive(Debug, Clone)]
pub struct SearchLibraryCountPrefix {
    pub count: ChoiceCount,
    pub search_mode: SearchSelectionMode,
    pub count_used: usize,
    pub count_value: Option<Value>,
}

#[derive(Debug, Clone)]
pub enum SearchLibrarySameNameReference {
    Tagged(TagKey),
    Target(TargetAst),
    Choose { filter: ObjectFilter, tag: TagKey },
}

#[derive(Debug, Clone)]
pub struct SearchLibrarySameNameSplit {
    pub filter_tokens: Vec<OwnedLexToken>,
    pub same_name_reference: Option<SearchLibrarySameNameReference>,
    pub same_name_relation: TaggedOpbjectRelation,
    pub same_name_antecedent_surface: Option<ironsmith_core::SameNameAntecedentSurface>,
}

#[derive(Debug, Clone)]
pub struct SearchLibraryLeadingPrelude<'a> {
    pub subject_tokens: &'a [OwnedLexToken],
    pub leading_effects: Vec<EffectAst>,
}

pub fn conditional_label_phrase<'a>(
    input: &mut LexStream<'a>,
) -> Result<(), ErrMode<ContextError>> {
    dispatch! {peek(primitives::word_parser_text);
        "adamant" => primitives::phrase(&["adamant"]),
        "addendum" => primitives::phrase(&["addendum"]),
        "ascend" => primitives::phrase(&["ascend"]),
        "battalion" => primitives::phrase(&["battalion"]),
        "delirium" => primitives::phrase(&["delirium"]),
        "domain" => primitives::phrase(&["domain"]),
        "ferocious" => primitives::phrase(&["ferocious"]),
        "fateful" => primitives::phrase(&["fateful", "hour"]),
        "formidable" => primitives::phrase(&["formidable"]),
        "hellbent" => primitives::phrase(&["hellbent"]),
        "metalcraft" => primitives::phrase(&["metalcraft"]),
        "morbid" => primitives::phrase(&["morbid"]),
        "radiance" => primitives::phrase(&["radiance"]),
        "raid" => primitives::phrase(&["raid"]),
        "revolt" => primitives::phrase(&["revolt"]),
        "spectacle" => primitives::phrase(&["spectacle"]),
        "spell" => primitives::phrase(&["spell", "mastery"]),
        "surge" => primitives::phrase(&["surge"]),
        "threshold" => primitives::phrase(&["threshold"]),
        "undergrowth" => primitives::phrase(&["undergrowth"]),
        _ => fail::<_, (), _>,
    }
    .parse_next(input)
}

pub fn split_search_library_sentence_head_lexed(
    tokens: &[OwnedLexToken],
) -> Option<SearchLibrarySentenceHeadSplit<'_>> {
    let mut inside_quotes = false;

    for (idx, token) in tokens.iter().enumerate() {
        if token.is_quote() {
            inside_quotes = !inside_quotes;
            continue;
        }
        if inside_quotes {
            continue;
        }
        if search_library_token_is_any_word(token, &["unless"]) {
            return None;
        }
        if search_library_token_is_any_word(token, &["may"]) {
            if tokens
                .get(idx + 1)
                .is_some_and(|next| search_library_token_is_any_word(next, &["search", "searches"]))
            {
                return Some(SearchLibrarySentenceHeadSplit {
                    subject_tokens: &tokens[..idx],
                    search_tokens: &tokens[idx + 1..],
                    sentence_has_direct_may: true,
                });
            }
            return None;
        }
        if search_library_token_is_any_word(token, &["search", "searches"]) {
            return Some(SearchLibrarySentenceHeadSplit {
                subject_tokens: &tokens[..idx],
                search_tokens: &tokens[idx..],
                sentence_has_direct_may: false,
            });
        }
    }

    None
}

pub fn search_library_search_verb<'a>(
    input: &mut LexStream<'a>,
) -> Result<(), ErrMode<ContextError>> {
    alt((primitives::kw("search"), primitives::kw("searches")))
        .void()
        .parse_next(input)
}

pub fn search_library_put_marker<'a>(
    input: &mut LexStream<'a>,
) -> Result<(), ErrMode<ContextError>> {
    alt((primitives::kw("put"), primitives::kw("puts")))
        .void()
        .parse_next(input)
}

pub fn search_library_reveal_marker<'a>(
    input: &mut LexStream<'a>,
) -> Result<(), ErrMode<ContextError>> {
    alt((primitives::kw("reveal"), primitives::kw("reveals")))
        .void()
        .parse_next(input)
}

pub fn search_library_shuffle_marker<'a>(
    input: &mut LexStream<'a>,
) -> Result<(), ErrMode<ContextError>> {
    alt((primitives::kw("shuffle"), primitives::kw("shuffles")))
        .void()
        .parse_next(input)
}

pub fn search_library_for_marker<'a>(
    input: &mut LexStream<'a>,
) -> Result<(), ErrMode<ContextError>> {
    primitives::kw("for").void().parse_next(input)
}

pub fn search_library_exile_destination_marker<'a>(
    input: &mut LexStream<'a>,
) -> Result<(), ErrMode<ContextError>> {
    (
        alt((primitives::kw("exile"), primitives::kw("exiles"))),
        alt((
            primitives::phrase(&["it"]),
            primitives::phrase(&["them"]),
            primitives::phrase(&["that", "card"]),
            primitives::phrase(&["those", "cards"]),
        )),
    )
        .void()
        .parse_next(input)
}

pub fn search_library_then_marker<'a>(
    input: &mut LexStream<'a>,
) -> Result<(), ErrMode<ContextError>> {
    primitives::kw("then").void().parse_next(input)
}

pub fn search_library_and_marker<'a>(
    input: &mut LexStream<'a>,
) -> Result<(), ErrMode<ContextError>> {
    primitives::kw("and").void().parse_next(input)
}

pub fn search_library_discard_marker<'a>(
    input: &mut LexStream<'a>,
) -> Result<(), ErrMode<ContextError>> {
    alt((primitives::kw("discard"), primitives::kw("discards")))
        .void()
        .parse_next(input)
}

pub fn search_library_cast_marker<'a>(
    input: &mut LexStream<'a>,
) -> Result<(), ErrMode<ContextError>> {
    (
        alt((primitives::kw("and"), primitives::kw("then"))),
        primitives::kw("cast"),
    )
        .void()
        .parse_next(input)
}

pub fn search_library_reveal_or_then_marker<'a>(
    input: &mut LexStream<'a>,
) -> Result<(), ErrMode<ContextError>> {
    alt((search_library_reveal_marker, search_library_then_marker)).parse_next(input)
}

pub fn search_library_comma_filter_break_marker<'a>(
    input: &mut LexStream<'a>,
) -> Result<(), ErrMode<ContextError>> {
    (
        primitives::comma(),
        alt((
            search_library_put_marker,
            search_library_reveal_marker,
            search_library_then_marker,
        )),
    )
        .void()
        .parse_next(input)
}

pub fn search_library_with_that_name_suffix<'a>(
    input: &mut LexStream<'a>,
) -> Result<(), ErrMode<ContextError>> {
    primitives::phrase(&["with", "that", "name"])
        .void()
        .parse_next(input)
}

/// "a card with the same name" with no "as ...": the same name as the
/// object the preceding instruction chose (Mimeofacture).
pub fn search_library_with_the_same_name_suffix<'a>(
    input: &mut LexStream<'a>,
) -> Result<(), ErrMode<ContextError>> {
    primitives::any_phrase(&[&["with", "the", "same", "name"], &["with", "same", "name"]])
        .void()
        .parse_next(input)
}

pub fn search_library_with_the_chosen_name_suffix<'a>(
    input: &mut LexStream<'a>,
) -> Result<(), ErrMode<ContextError>> {
    primitives::phrase(&["with", "the", "chosen", "name"])
        .void()
        .parse_next(input)
}

pub fn search_library_with_chosen_name_suffix<'a>(
    input: &mut LexStream<'a>,
) -> Result<(), ErrMode<ContextError>> {
    primitives::phrase(&["with", "chosen", "name"])
        .void()
        .parse_next(input)
}

pub fn strip_search_library_suffix_lexed(
    tokens: &[OwnedLexToken],
    parser: for<'a> fn(&mut LexStream<'a>) -> Result<(), ErrMode<ContextError>>,
) -> Option<Vec<OwnedLexToken>> {
    let trimmed = trim_commas(tokens);
    let mut cursor = 0usize;

    while cursor < trimmed.len() {
        let Some((_, rest)) = primitives::parse_prefix(&trimmed[cursor..], parser) else {
            cursor += 1;
            continue;
        };
        if rest.is_empty() {
            return Some(trim_commas(&trimmed[..cursor]));
        }
        cursor += 1;
    }

    None
}

/// Strip a trailing `instead of <number>` from a search filter.
///
/// A count replacement restates the count it replaces: "search your library
/// for up to three basic Forest cards instead of two." The trailing phrase
/// names the count being replaced, not a characteristic of the cards being
/// searched for, so the filter grammar must never see it.
pub fn strip_search_library_instead_of_count_tokens(
    tokens: &[OwnedLexToken],
) -> Vec<OwnedLexToken> {
    let trimmed = trim_commas(tokens);
    let positions = parser_token_word_positions(&trimmed);
    let [.., (instead_index, "instead"), (_, "of"), (_, count)] = positions.as_slice() else {
        return trimmed;
    };
    if !crate::util::is_number_word(count) {
        return trimmed;
    }
    // "instead of <count>": the replaced count, read here and dropped.
    crate::word_claims::claim_tokens(&trimmed[*instead_index..]);
    trim_commas(&trimmed[..*instead_index])
}

pub fn strip_search_library_leading_count_tokens(tokens: &[OwnedLexToken]) -> Vec<OwnedLexToken> {
    let tokens = trim_commas(tokens);
    if let Some((_, rest)) = primitives::parse_prefix(&tokens, primitives::kw("exactly"))
        && let Some((_, used)) = parse_number(rest)
    {
        return trim_commas(&rest[used..]);
    }
    if let Some((_, used)) = parse_number(&tokens) {
        return trim_commas(&tokens[used..]);
    }
    tokens
}

pub fn strip_search_library_different_names_clause_lexed(
    tokens: &[OwnedLexToken],
) -> (Vec<OwnedLexToken>, bool) {
    let mut cursor = 0usize;
    while cursor < tokens.len() {
        for pattern_len in [3usize, 4usize, 5usize] {
            if cursor + pattern_len <= tokens.len()
                && search_library_words_equal_any(
                    &parser_token_word_refs(&tokens[cursor..cursor + pattern_len]),
                    DIFFERENT_NAMES_CLAUSES,
                )
            {
                // The distinct-names constraint on the searched set.
                crate::word_claims::claim_tokens(&tokens[cursor..cursor + pattern_len]);
                let mut stripped = Vec::with_capacity(tokens.len() - pattern_len);
                stripped.extend_from_slice(&tokens[..cursor]);
                stripped.extend_from_slice(&tokens[cursor + pattern_len..]);
                return (trim_commas(&stripped), true);
            }
        }
        cursor += 1;
    }

    (trim_commas(tokens), false)
}

fn strip_search_library_color_count_phrase_lexed(
    tokens: &[OwnedLexToken],
) -> Option<(Vec<OwnedLexToken>, crate::filter::Comparison)> {
    let trimmed = trim_commas(tokens);
    let patterns: [&[&str]; 4] = [
        &["thats", "exactly", "that", "many", "colors", "plus"],
        &["thats", "that", "many", "colors", "plus"],
        &["exactly", "that", "many", "colors", "plus"],
        &["that", "many", "colors", "plus"],
    ];

    for pattern in patterns {
        let mut cursor = 0usize;
        while cursor < trimmed.len() {
            let Some((_, rest)) =
                primitives::parse_prefix(&trimmed[cursor..], primitives::phrase(pattern))
            else {
                cursor += 1;
                continue;
            };
            let rest = trim_commas(rest);
            let Some((count, consumed)) = parse_number(&rest) else {
                cursor += 1;
                continue;
            };
            let mut stripped = trim_commas(&trimmed[..cursor]).to_vec();
            stripped.extend_from_slice(&trim_commas(&rest[consumed..]));
            // "a creature card that's exactly that many colors plus one": the
            // relative copula introduces the color count read here.
            if let Some(copula) = cursor.checked_sub(1).map(|index| &trimmed[index])
                && copula.matches_any_word(&["that's", "thats", "that’s"])
            {
                crate::word_claims::claim_tokens(std::slice::from_ref(copula));
            }

            let colors_expr = crate::effect::Value::ColorsAmong(
                crate::target::ObjectFilter::tagged(crate::tag::CompilerReferenceTag::It.bind()),
            );
            let comparison =
                crate::filter::Comparison::EqualExpr(Box::new(crate::effect::Value::Add(
                    Box::new(colors_expr),
                    Box::new(crate::effect::Value::Fixed(count as i32)),
                )));
            return Some((stripped, comparison));
        }
    }

    None
}

pub fn is_default_search_library_card_selector(tokens: &[OwnedLexToken]) -> bool {
    let parser_words = parser_token_word_refs(tokens);
    let words = crate::util::non_article_word_refs(&parser_words);
    search_library_words_are_default_card_selector(&words)
}

pub fn parse_search_library_basic_land_type_slots_lexed(
    tokens: &[OwnedLexToken],
) -> Option<Vec<SearchLibrarySlotAst>> {
    let parser_words = parser_token_word_refs(tokens);
    let words = crate::util::non_article_word_refs(&parser_words);
    if !search_word_stream_eq_phrase(&words, BASIC_LAND_TYPE_SEARCH_SELECTOR) {
        return None;
    }
    // "a land card of each basic land type", matched exactly (articles aside).
    crate::word_claims::claim_tokens(tokens);

    Some(
        [
            Subtype::Plains,
            Subtype::Island,
            Subtype::Swamp,
            Subtype::Mountain,
            Subtype::Forest,
        ]
        .into_iter()
        .map(|subtype| SearchLibrarySlotAst {
            filter: ObjectFilter::default()
                .in_zone(Zone::Library)
                .with_type(CardType::Land)
                .with_subtype(subtype),
            optional: true,
        })
        .collect(),
    )
}

pub fn find_search_library_marker_lexed(
    tokens: &[OwnedLexToken],
    parser: for<'a> fn(&mut LexStream<'a>) -> Result<(), ErrMode<ContextError>>,
) -> Option<usize> {
    let mut cursor = 0usize;

    while cursor < tokens.len() {
        if primitives::parse_prefix(&tokens[cursor..], parser).is_some() {
            return Some(cursor);
        }
        cursor += 1;
    }

    None
}

pub fn find_last_search_library_marker_lexed(
    tokens: &[OwnedLexToken],
    parser: for<'a> fn(&mut LexStream<'a>) -> Result<(), ErrMode<ContextError>>,
) -> Option<usize> {
    let mut cursor = 0usize;
    let mut last_match = None;

    while cursor < tokens.len() {
        if primitives::parse_prefix(&tokens[cursor..], parser).is_some() {
            last_match = Some(cursor);
        }
        cursor += 1;
    }

    last_match
}

pub fn scan_search_library_clause_markers_lexed(
    search_tokens: &[OwnedLexToken],
) -> Option<SearchLibraryClauseMarkers> {
    let for_idx = find_search_library_marker_lexed(search_tokens, search_library_search_verb)
        .and_then(|search_idx| {
            find_search_library_marker_lexed(
                &search_tokens[search_idx..],
                search_library_for_marker,
            )
            .map(|relative_for_idx| search_idx + relative_for_idx)
        })
        .unwrap_or(3);
    let put_idx = find_search_library_marker_lexed(search_tokens, search_library_put_marker);
    let exile_idx =
        find_search_library_marker_lexed(search_tokens, search_library_exile_destination_marker);
    let reveal_idx = find_search_library_marker_lexed(search_tokens, search_library_reveal_marker);
    let shuffle_idx =
        find_search_library_marker_lexed(search_tokens, search_library_shuffle_marker);
    let has_explicit_destination = put_idx.is_some() || exile_idx.is_some();
    // "Search your library for ... and cast that card without paying its mana
    // cost." (Sunforger): the cast follow-up ends the filter.
    let cast_idx = find_search_library_marker_lexed(search_tokens, search_library_cast_marker);
    let filter_boundary = put_idx
        .or(exile_idx)
        .or(reveal_idx)
        .or(shuffle_idx)
        .or(cast_idx)
        .unwrap_or(search_tokens.len());

    Some(SearchLibraryClauseMarkers {
        for_idx,
        put_idx,
        exile_idx,
        reveal_idx,
        shuffle_idx,
        filter_boundary,
        has_explicit_destination,
    })
}

pub fn find_search_library_filter_boundary_lexed(
    search_tokens: &[OwnedLexToken],
    for_idx: usize,
    filter_boundary: usize,
) -> SearchLibraryFilterBoundary {
    let mut filter_end = find_search_library_marker_lexed(
        &search_tokens[for_idx + 1..filter_boundary],
        search_library_comma_filter_break_marker,
    )
    .map(|relative_idx| for_idx + 1 + relative_idx)
    .unwrap_or(filter_boundary);

    if filter_end == filter_boundary
        && let Some(idx) =
            find_search_library_marker_lexed(search_tokens, search_library_reveal_or_then_marker)
    {
        filter_end = filter_end.min(idx);
    }

    while filter_end > for_idx + 1 {
        let token = &search_tokens[filter_end - 1];
        if token.is_comma() || search_library_token_is_any_word(token, &["and", "then"]) {
            filter_end -= 1;
        } else {
            break;
        }
    }

    SearchLibraryFilterBoundary { filter_end }
}

pub fn find_search_library_discard_before_shuffle_followup_lexed(
    search_tokens: &[OwnedLexToken],
    put_idx: Option<usize>,
) -> Option<SearchLibraryDiscardFollowupBoundary> {
    let put_idx = put_idx?;
    let discard_idx =
        find_search_library_marker_lexed(search_tokens, search_library_discard_marker)?;
    let shuffle_idx =
        find_last_search_library_marker_lexed(search_tokens, search_library_shuffle_marker)?;
    if !(discard_idx > put_idx && discard_idx < shuffle_idx) {
        return None;
    }

    let mut discard_end = shuffle_idx;
    while discard_end > discard_idx {
        let token = &search_tokens[discard_end - 1];
        if token.is_comma() || search_library_token_is_any_word(token, &["and", "then"]) {
            discard_end -= 1;
            continue;
        }
        break;
    }

    Some(SearchLibraryDiscardFollowupBoundary {
        discard_idx,
        discard_end,
        shuffle_idx,
    })
}

/// Return the exact discard clause in the authored search sequence
/// `..., shuffle, then discard ...`. The ordering and separator guard keep an
/// unrelated later discard from being absorbed into the search program.
pub fn find_search_library_discard_after_shuffle_followup_lexed(
    search_tokens: &[OwnedLexToken],
    put_idx: Option<usize>,
) -> Option<&[OwnedLexToken]> {
    let put_idx = put_idx?;
    let shuffle_idx =
        find_search_library_marker_lexed(search_tokens, search_library_shuffle_marker)?;
    let discard_idx =
        find_search_library_marker_lexed(search_tokens, search_library_discard_marker)?;
    if !(put_idx < shuffle_idx && shuffle_idx < discard_idx) {
        return None;
    }
    if search_tokens[shuffle_idx + 1..discard_idx]
        .iter()
        .any(|token| {
            !token.is_comma() && !search_library_token_is_any_word(token, &["and", "then"])
        })
    {
        return None;
    }
    let discard_tokens = trim_lexed_commas(&search_tokens[discard_idx..]);
    (!discard_tokens.is_empty()).then_some(discard_tokens)
}

pub fn find_search_library_trailing_life_followup_lexed(
    search_tokens: &[OwnedLexToken],
    start_idx: usize,
) -> Option<&[OwnedLexToken]> {
    let and_idx =
        find_search_library_marker_lexed(&search_tokens[start_idx..], search_library_and_marker)?;
    let and_idx = start_idx + and_idx;
    let mut trailing_start = and_idx + 1;
    let mut trailing_end = search_tokens.len();
    while trailing_start < trailing_end && search_tokens[trailing_start].is_comma() {
        trailing_start += 1;
    }
    while trailing_end > trailing_start && search_tokens[trailing_end - 1].is_comma() {
        trailing_end -= 1;
    }
    let trailing_tokens = &search_tokens[trailing_start..trailing_end];
    if trailing_tokens.is_empty() {
        return None;
    }

    let trailing_words = parser_token_word_refs(trailing_tokens);
    let starts_with_life_clause =
        search_word_stream_starts_with_any(&trailing_words, LIFE_FOLLOWUP_PREFIXES);

    starts_with_life_clause.then_some(trailing_tokens)
}

pub fn find_search_library_trailing_create_followup_lexed(
    search_tokens: &[OwnedLexToken],
    start_idx: usize,
) -> Option<&[OwnedLexToken]> {
    let marker_idx = find_search_library_marker_lexed(
        &search_tokens[start_idx..],
        |input: &mut LexStream<'_>| {
            // "and cast that card without paying its mana cost" (Sunforger)
            // follows the found card the same way a token creation does.
            let _ = (
                alt((
                    super::super::primitives::kw("then"),
                    super::super::primitives::kw("and"),
                )),
                alt((
                    super::super::primitives::kw("create"),
                    super::super::primitives::kw("cast"),
                )),
            )
                .parse_next(input)?;
            Ok(())
        },
    )?;
    let mut trailing_start = start_idx + marker_idx;
    if search_tokens
        .get(trailing_start)
        .is_some_and(|token| search_library_token_is_any_word(token, &["and", "then"]))
    {
        trailing_start += 1;
    }
    let mut trailing_end = search_tokens.len();
    if let Some(shuffle_idx) = find_search_library_marker_lexed(
        &search_tokens[trailing_start..],
        search_library_shuffle_marker,
    ) {
        trailing_end = trailing_start + shuffle_idx;
    }
    while trailing_start < trailing_end && search_tokens[trailing_start].is_comma() {
        trailing_start += 1;
    }
    while trailing_end > trailing_start {
        let token = &search_tokens[trailing_end - 1];
        if token.is_comma() || search_library_token_is_any_word(token, &["and", "then"]) {
            trailing_end -= 1;
            continue;
        }
        break;
    }
    let trailing_tokens = &search_tokens[trailing_start..trailing_end];
    (!trailing_tokens.is_empty()
        && trailing_tokens
            .first()
            .is_some_and(|token| search_library_token_is_any_word(token, &["create", "cast"])))
    .then_some(trailing_tokens)
}

pub fn derive_search_library_effect_routing_lexed(
    tokens: &[OwnedLexToken],
    search_tokens: &[OwnedLexToken],
    clause_markers: SearchLibraryClauseMarkers,
    trailing_discard_before_shuffle: bool,
) -> SearchLibraryEffectRouting {
    let words_all = parser_token_word_refs(tokens);
    let put_clause_words = clause_markers
        .put_idx
        .map(|put_idx| parser_token_word_refs(&search_tokens[put_idx..]));
    let destination = if let Some(put_clause_words) = put_clause_words.as_ref() {
        if search_library_words_have_word(put_clause_words, "graveyard") {
            Zone::Graveyard
        } else if search_library_words_have_word(put_clause_words, "hand") {
            Zone::Hand
        } else if search_library_words_have_word(put_clause_words, "top") {
            Zone::Library
        } else {
            Zone::Battlefield
        }
    } else {
        Zone::Exile
    };
    // "into your hand" / "into their graveyard" / "on top [of your
    // library]" / "onto the battlefield": the zone the destination names.
    if let Some(words) = put_clause_words.as_ref() {
        let zone_word = match destination {
            Zone::Hand => "hand",
            Zone::Graveyard => "graveyard",
            Zone::Library => "top",
            Zone::Battlefield => "battlefield",
            _ => "",
        };
        if let Some(zone) = words.iter().position(|word| *word == zone_word) {
            let start = match words[..zone] {
                // "into that player's graveyard" (Quiet Speculation): the
                // searched library's owner, whose graveyard the cards go to.
                [.., "into", "that", "player's" | "players"] => zone - 3,
                [.., "into" | "on", "your" | "their"] => zone - 2,
                [.., "onto", "the"] => zone - 2,
                [.., "into" | "on" | "onto"] => zone - 1,
                _ => zone,
            };
            let end = match words.get(zone + 1..zone + 4) {
                Some(["of", "your" | "their", "library"]) if zone_word == "top" => zone + 3,
                _ => zone,
            };
            crate::word_claims::claim_words(&words[start..=end]);
            // "put that card onto the battlefield": the put clause moves the
            // card the search found.
            if let Some(reference) = words.get(1..start)
                && matches!(
                    reference,
                    ["that" | "the", "card"] | ["those" | "the", "cards"] | ["it"] | ["them"]
                )
            {
                crate::word_claims::claim_words(reference);
            }
        }
    }
    let reveal = clause_markers.reveal_idx.is_some();
    // "reveal that card" / "reveal it": the revealed object is the found card.
    if let Some(reveal_idx) = clause_markers.reveal_idx
        && let Some(after) = search_tokens.get(reveal_idx + 1..)
    {
        let reveal_words = parser_token_word_refs(after);
        let len = match reveal_words.as_slice() {
            ["that" | "the", "card" | "cards", ..] | ["those", "cards", ..] => 2,
            ["it" | "them", ..] => 1,
            _ => 0,
        };
        crate::word_claims::claim_words(&reveal_words[..len]);
    }
    let face_down_exile = clause_markers.exile_idx.is_some_and(|idx| {
        let exile_words = parser_token_word_refs(&search_tokens[idx..]);
        let face_down = search_word_stream_matches_at_some_offset(&exile_words, FACE_DOWN_PHRASE);
        // "exile it face down": the face-down exile read here.
        if face_down
            && let Some(at) = exile_words.windows(2).position(|pair| pair == FACE_DOWN_PHRASE)
        {
            crate::word_claims::claim_words(&exile_words[at..at + 2]);
        }
        face_down
    });
    // "exile them in a face-down pile, and shuffle that pile" (Mangara's
    // Tome, Parallel Thoughts): the shuffle randomizes the exiled pile, not a
    // library (CR 701.24a). Keep it separate from any following library shuffle.
    let pile_shuffle = face_down_exile
        && clause_markers.shuffle_idx.is_some_and(|idx| {
            let exile_words = clause_markers
                .exile_idx
                .map(|exile| parser_token_word_refs(&search_tokens[exile..idx]))
                .unwrap_or_default();
            let shuffle_words = parser_token_word_refs(&search_tokens[idx..]);
            let pile = exile_words.windows(4).position(|window| window == ["in", "a", "face", "down"])
                .filter(|at| exile_words.get(at + 4) == Some(&"pile"));
            let shuffled = matches!(shuffle_words.as_slice(), ["shuffle", "that", "pile", ..]);
            if let (Some(at), true) = (pile, shuffled) {
                crate::word_claims::claim_words(&exile_words[at..at + 5]);
                crate::word_claims::claim_words(&shuffle_words[..3]);
                true
            } else {
                false
            }
        });
    let shuffle = clause_markers.shuffle_idx.is_some()
        && !trailing_discard_before_shuffle
        && !pile_shuffle;
    // "..., then the player shuffles" (Rootwater Thief): the searched
    // library's owner named as the shuffling player.
    if shuffle
        && let Some(shuffle_idx) = clause_markers.shuffle_idx
        && shuffle_idx >= 2
        && let [the, player] = &search_tokens[shuffle_idx - 2..shuffle_idx]
        && matches!(the.parser_text(), "the" | "that")
        && player.parser_text() == "player"
    {
        crate::word_claims::claim_tokens(&search_tokens[shuffle_idx - 2..shuffle_idx]);
    }
    let split_battlefield_and_hand = clause_markers.put_idx.is_some()
        && search_library_words_contain_all(&words_all, BATTLEFIELD_HAND_ONE_MARKER_WORDS)
        && (search_library_words_have_word(&words_all, "other")
            || search_library_words_have_word(&words_all, "rest"));
    // "put one onto the battlefield [tapped] and the other|rest into your
    // hand": the split names one card for the battlefield and the remainder
    // for the hand.
    if split_battlefield_and_hand && let Some(words) = put_clause_words.as_ref() {
        if let Some(one) = words.iter().position(|word| *word == "one")
            && let Some(battlefield) = words.iter().position(|word| *word == "battlefield")
            && battlefield > one
        {
            crate::word_claims::claim_words(&words[one..=one]);
            // "one of them": the partitioned group's anaphor.
            if words.get(one + 1..one + 3) == Some(&["of", "them"][..]) {
                crate::word_claims::claim_words(&words[one + 1..one + 3]);
            }
            let start = match words[..battlefield] {
                [.., "onto", "the"] => battlefield - 2,
                _ => battlefield,
            };
            let end = match words.get(battlefield + 1) {
                Some(&"tapped") => battlefield + 1,
                _ => battlefield,
            };
            crate::word_claims::claim_words(&words[start..=end]);
        }
        if let Some(other) = words
            .windows(2)
            .position(|pair| matches!(pair, ["the", "other" | "rest"]))
        {
            crate::word_claims::claim_words(&words[other..other + 2]);
        }
    }
    let has_tapped_modifier = search_library_words_have_word(&words_all, "tapped");
    // "put it onto the battlefield tapped": the entry status of the put card.
    if has_tapped_modifier
        && destination == Zone::Battlefield
        && let Some(words) = put_clause_words.as_ref()
    {
        let _ = crate::word_primitives::parse_sequence_start(words, &["tapped"]);
    }
    let battlefield_entry_counters = if destination == Zone::Battlefield {
        search_library_battlefield_entry_counters(&words_all)
    } else {
        Vec::new()
    };

    // "search their library ... put it onto the battlefield under their
    // control": the searching player puts the card, so it enters under their
    // control by default.
    if destination == Zone::Battlefield
        && crate::word_primitives::sequence_occurs(&words_all, &["their", "library"])
        && let Some(words) = put_clause_words.as_ref()
    {
        let _ = crate::word_primitives::parse_sequence_start(words, &["under", "their", "control"]);
    }
    let enters_under_your_control = put_clause_words.as_ref().is_some_and(|words| {
        crate::word_primitives::sequence_occurs(words, &["under", "your", "control"])
    });
    let enters_under_target_player_control = destination == Zone::Battlefield
        && put_clause_words.as_ref().is_some_and(|words| {
            crate::word_primitives::sequence_occurs(
                words,
                &["under", "target", "player's", "control"],
            ) || crate::word_primitives::sequence_occurs(
                words,
                &["under", "target", "players", "control"],
            )
        });
    // "under target player's control": the entering controller read here.
    if enters_under_target_player_control
        && let Some(words) = put_clause_words.as_ref()
        && let Some(under) = words
            .windows(4)
            .position(|window| window[0] == "under" && window[1] == "target" && window[3] == "control")
    {
        crate::word_claims::claim_words(&words[under..under + 4]);
    }

    SearchLibraryEffectRouting {
        destination,
        reveal,
        reveal_reference_surface: reveal
            .then(|| search_library_reference_surface_after(&words_all, "reveal"))
            .flatten(),
        shuffle,
        face_down_exile,
        shuffle_face_down_pile: pile_shuffle,
        split_battlefield_and_hand,
        has_tapped_modifier,
        battlefield_entry_counters,
        enters_under_your_control,
        enters_under_target_player_control,
        library_position_from_top: put_clause_words
            .as_ref()
            .and_then(|words| search_library_put_position_from_top_words(words)),
        result_reference_surface: search_library_reference_surface_after(&words_all, "put")
            .unwrap_or(crate::effect::SearchResultReferenceSurface::It),
        // "put those cards on top in any order": the searcher orders them.
        search_top_in_any_order_surface: crate::word_primitives::parse_sequence_start(
            &words_all,
            &["in", "any", "order"],
        )
        .is_some(),
    }
}

pub fn derive_search_library_subject_routing_lexed(
    search_tokens: &[OwnedLexToken],
    chooser: PlayerAst,
) -> Option<SearchLibrarySubjectRouting> {
    let search_word_storage = subject_routing_word_refs(search_tokens);
    let search_words = search_word_storage
        .iter()
        .map(String::as_str)
        .collect::<Vec<_>>();
    let search_body_words = &search_words[1..];
    // The words are a normalized copy: a matched prefix claims the authored
    // tokens it covers (after the "search" verb).
    let starts_with_any = |phrases: &[&[&str]]| {
        let Some(len) = phrases
            .iter()
            .find(|phrase| search_word_stream_starts_with_any(search_body_words, &[**phrase]))
            .map(|phrase| phrase.len())
        else {
            return false;
        };
        if let Some(range) =
            crate::lexer::TokenWordView::new(search_tokens).token_span_for_words(1, 1 + len)
        {
            crate::word_claims::claim_tokens(&search_tokens[range]);
        }
        true
    };
    let mut player = chooser;
    let mut search_player_target: Option<TargetAst> = None;
    let mut forced_library_owner: Option<PlayerFilter> = None;
    let mut search_zones_override: Option<Vec<Zone>> = None;
    let mut outside_game_zone = false;

    let their_library_owner = |chooser| match chooser {
        // In a coordinated fragment such as "Target player gains life, then
        // searches their library", the search subject is deliberately
        // implicit until chain carry binds it to the preceding target.  Do
        // not freeze the possessive to `You` before that binding can happen.
        PlayerAst::Implicit => None,
        PlayerAst::Target => Some(PlayerFilter::target_player()),
        PlayerAst::TargetOpponent => Some(PlayerFilter::target_opponent()),
        PlayerAst::Opponent => Some(PlayerFilter::Opponent),
        PlayerAst::NotYou => Some(PlayerFilter::NotYou),
        PlayerAst::That | PlayerAst::Any => Some(PlayerFilter::IteratedPlayer),
        PlayerAst::ThatPlayerOrTargetController => {
            Some(PlayerFilter::TargetPlayerOrControllerOfTarget)
        }
        PlayerAst::ItsController => {
            Some(PlayerFilter::ControllerOf(crate::filter::ObjectRef::Target))
        }
        PlayerAst::ItsOwner => Some(PlayerFilter::OwnerOf(crate::filter::ObjectRef::Target)),
        _ => Some(PlayerFilter::You),
    };

    if starts_with_any(
        YOUR_OR_THEIR_LIBRARY_GRAVEYARD_FOR_PREFIX_PATTERN,
    ) {
        forced_library_owner = if search_body_words.first() == Some(&"their") {
            their_library_owner(chooser)
        } else {
            Some(PlayerFilter::You)
        };
        let graveyard_first = crate::slice_primitives::select_position(search_body_words, |word| {
            *word == "graveyard"
        })
        .zip(crate::slice_primitives::select_position(
            search_body_words,
            |word| *word == "library",
        ))
        .is_some_and(|(graveyard, library)| graveyard < library);
        search_zones_override = Some(if graveyard_first {
            vec![Zone::Graveyard, Zone::Library]
        } else {
            vec![Zone::Library, Zone::Graveyard]
        });
    } else if starts_with_any(
        YOUR_OR_THEIR_LIBRARY_FOR_PREFIX_PATTERN,
    ) {
        if search_body_words.first() == Some(&"their") {
            forced_library_owner = their_library_owner(chooser);
        }
    } else if starts_with_any(
        CONTROLLER_GRAVEYARD_HAND_LIBRARY_FOR_PREFIX_PATTERN,
    ) || starts_with_any(
        CONTROLLER_SUFFIX_GRAVEYARD_HAND_LIBRARY_FOR_PREFIX_PATTERN,
    ) {
        player = PlayerAst::ItsController;
        forced_library_owner = Some(PlayerFilter::ControllerOf(crate::filter::ObjectRef::Target));
        search_zones_override = Some(vec![Zone::Graveyard, Zone::Hand, Zone::Library]);
    } else if starts_with_any(
        OWNER_GRAVEYARD_HAND_LIBRARY_FOR_PREFIX_PATTERN,
    ) {
        player = PlayerAst::ItsOwner;
        forced_library_owner = Some(PlayerFilter::OwnerOf(crate::filter::ObjectRef::Target));
        search_zones_override = Some(vec![Zone::Graveyard, Zone::Hand, Zone::Library]);
    } else if starts_with_any(
        TARGET_PLAYER_GRAVEYARD_HAND_LIBRARY_FOR_PREFIX_PATTERN,
    ) {
        player = PlayerAst::That;
        search_player_target = Some(TargetAst::Player(
            PlayerFilter::target_player(),
            span_from_tokens(&search_tokens[1..3]),
        ));
        forced_library_owner = Some(PlayerFilter::target_player());
        search_zones_override = Some(vec![Zone::Graveyard, Zone::Hand, Zone::Library]);
    } else if starts_with_any(
        TARGET_OPPONENT_GRAVEYARD_HAND_LIBRARY_FOR_PREFIX_PATTERN,
    ) {
        player = PlayerAst::That;
        search_player_target = Some(TargetAst::Player(
            PlayerFilter::target_opponent(),
            span_from_tokens(&search_tokens[1..3]),
        ));
        forced_library_owner = Some(PlayerFilter::target_opponent());
        search_zones_override = Some(vec![Zone::Graveyard, Zone::Hand, Zone::Library]);
    } else if starts_with_any(
        TARGET_PLAYER_LIBRARY_FOR_PREFIX_PATTERN,
    ) {
        player = PlayerAst::That;
        search_player_target = Some(TargetAst::Player(
            PlayerFilter::target_player(),
            span_from_tokens(&search_tokens[1..3]),
        ));
        forced_library_owner = Some(PlayerFilter::target_player());
    } else if starts_with_any(
        TARGET_OPPONENT_LIBRARY_FOR_PREFIX_PATTERN,
    ) {
        player = PlayerAst::That;
        search_player_target = Some(TargetAst::Player(
            PlayerFilter::target_opponent(),
            span_from_tokens(&search_tokens[1..3]),
        ));
        forced_library_owner = Some(PlayerFilter::target_opponent());
    } else if starts_with_any(
        THAT_PLAYER_LIBRARY_FOR_PREFIX_PATTERN,
    ) {
        player = PlayerAst::That;
        // Keep this as a discourse-level player reference. The contextual
        // placeholder resolves to a preceding target in ordinary spell text
        // and remains IteratedPlayer only inside a real player loop.
        forced_library_owner = Some(PlayerFilter::IteratedPlayer);
    } else if starts_with_any(
        THAT_PLAYER_GRAVEYARD_HAND_LIBRARY_FOR_PREFIX_PATTERN,
    ) {
        player = PlayerAst::That;
        forced_library_owner = Some(PlayerFilter::IteratedPlayer);
        search_zones_override = Some(vec![Zone::Graveyard, Zone::Hand, Zone::Library]);
    } else if starts_with_any(
        CONTROLLER_LIBRARY_FOR_PREFIX_PATTERN,
    ) {
        player = PlayerAst::ItsController;
    } else if starts_with_any(
        OWNER_LIBRARY_FOR_PREFIX_PATTERN,
    ) {
        player = PlayerAst::ItsOwner;
    } else if search_body_words
        .first()
        .is_some_and(|word| *word == "your")
        && let Some(for_pos) = search_library_word_index(search_body_words, "for")
        && for_pos > 1
    {
        let zone_words = &search_body_words[1..for_pos];
        let mut zones = Vec::new();
        let mut saw_library = false;
        let mut saw_graveyard = false;
        let mut saw_hand = false;
        let mut saw_outside_game = false;
        for word in zone_words {
            match *word {
                "graveyard" | "graveyards" if !saw_graveyard => {
                    zones.push(Zone::Graveyard);
                    saw_graveyard = true;
                }
                "hand" | "hands" if !saw_hand => {
                    zones.push(Zone::Hand);
                    saw_hand = true;
                }
                "library" | "libraries" if !saw_library => {
                    zones.push(Zone::Library);
                    saw_library = true;
                }
                "outside"
                    if !saw_outside_game && search_library_words_have_word(zone_words, "game") =>
                {
                    zones.push(Zone::OutsideGame);
                    saw_outside_game = true;
                }
                _ => {}
            }
        }
        if !saw_library || zones.is_empty() {
            return None;
        }
        outside_game_zone = saw_outside_game;
        search_zones_override = Some(zones);
    } else {
        return None;
    }
    // Every routing above read the head before "for": the possessor of the
    // searched zones ("your", "their", "target player's", "its
    // controller's", ...) and the zones themselves ("library", "graveyard,
    // hand, and library"). `search_words` are normalized copies, so claim
    // the registered views of those words.
    let head_len = search_body_words
        .iter()
        .take_while(|word| {
            matches!(
                **word,
                "your" | "their" | "his" | "her" | "target" | "that" | "its" | "player's"
                    | "players" | "opponent's" | "opponents" | "owner's" | "owners"
                    | "controller's" | "controllers" | "library" | "libraries" | "graveyard"
                    | "graveyards" | "hand" | "hands" | "and" | "or" | "and/or"
            ) || (outside_game_zone && matches!(**word, "outside" | "the" | "game"))
        })
        .count();
    if head_len > 0 {
        let authored = parser_token_word_refs(search_tokens);
        if let Some(head) = authored.get(1..1 + head_len) {
            crate::word_claims::claim_words(head);
        }
    }

    Some(SearchLibrarySubjectRouting {
        player,
        search_player_target,
        forced_library_owner,
        search_zones_override,
    })
}

pub fn parse_search_library_count_prefix_lexed(
    count_tokens: &[OwnedLexToken],
) -> SearchLibraryCountPrefix {
    let mut count = ChoiceCount::exactly(1);
    let mut search_mode = SearchSelectionMode::Exact;
    let mut count_used = 0usize;
    let mut count_value = None;

    if count_tokens
        .first()
        .is_some_and(|token| search_library_token_is_any_word(token, &["any"]))
        && search_library_prefix_len(count_tokens, ANY_NUMBER_PREFIX).is_none()
    {
        if let Some((value, used)) = parse_number(&count_tokens[1..]) {
            count = ChoiceCount::up_to(value as usize);
            search_mode = SearchSelectionMode::Optional;
            count_used = 1 + used;
        }
    } else if search_library_prefix_len(count_tokens, THAT_MANY_PREFIX).is_some() {
        count = ChoiceCount::dynamic_x();
        count_value = Some(Value::EventValue(crate::effect::EventValueSpec::Amount));
        count_used = 2;
    } else if search_library_prefix_len(count_tokens, UP_TO_X_PREFIX).is_some() {
        count = ChoiceCount::up_to_dynamic_x();
        search_mode = SearchSelectionMode::Optional;
        count_used = 3;
    } else if token_slice_first_is(count_tokens, "all") {
        count = ChoiceCount::any_number();
        search_mode = SearchSelectionMode::AllMatching;
        count_used = 1;
    } else if search_library_prefix_len(count_tokens.get(2..).unwrap_or(&[]), THAT_MANY_PREFIX)
        .is_some()
        && search_library_prefix_len(count_tokens, UP_TO_PREFIX).is_some()
    {
        count = ChoiceCount::up_to_dynamic_x();
        search_mode = SearchSelectionMode::Optional;
        count_value = Some(Value::EventValue(crate::effect::EventValueSpec::Amount));
        count_used = 4;
    } else if token_slice_first_is(count_tokens, "exactly") {
        if let Some((value, used)) = parse_number(&count_tokens[1..]) {
            count = ChoiceCount::exactly(value as usize).with_explicit_exactly();
            count_used = 1 + used;
        }
    } else if let Some((parsed_count, used)) =
        parse_choice_count_token_prefix_consumed(count_tokens)
    {
        let is_optional_count = parsed_count.is_any_number()
            || parsed_count.is_up_to_dynamic_x()
            || (parsed_count.min == 0 && parsed_count.max.is_some() && !parsed_count.dynamic_x);
        count = parsed_count;
        if is_optional_count {
            search_mode = SearchSelectionMode::Optional;
        }
        count_used = used;
    }

    if token_slice_at_is(count_tokens, count_used, "of") {
        count_used += 1;
    }

    SearchLibraryCountPrefix {
        count,
        search_mode,
        count_used,
        count_value,
    }
}

pub fn parse_search_library_same_name_reference_lexed(
    raw_filter_tokens: &[OwnedLexToken],
    mut filter_tokens: Vec<OwnedLexToken>,
    clause_display: &str,
) -> Result<SearchLibrarySameNameSplit, CardTextError> {
    let mut same_name_reference: Option<SearchLibrarySameNameReference> = None;
    let mut same_name_relation = TaggedOpbjectRelation::SameNameAsTagged;
    let mut same_name_antecedent_surface = None;
    if let Some(base_tokens) =
        strip_search_library_suffix_lexed(raw_filter_tokens, search_library_with_that_name_suffix)
    {
        filter_tokens = base_tokens;
        same_name_reference = Some(SearchLibrarySameNameReference::Tagged(
            (crate::tag::CompilerReferenceTag::ChosenName.bind()).into(),
        ));
    } else if let Some(base_tokens) = strip_search_library_suffix_lexed(
        raw_filter_tokens,
        search_library_with_the_chosen_name_suffix,
    ) {
        filter_tokens = base_tokens;
        same_name_reference = Some(SearchLibrarySameNameReference::Tagged(
            (crate::tag::CompilerReferenceTag::ChosenName.bind()).into(),
        ));
    } else if let Some(base_tokens) =
        strip_search_library_suffix_lexed(raw_filter_tokens, search_library_with_chosen_name_suffix)
    {
        filter_tokens = base_tokens;
        same_name_reference = Some(SearchLibrarySameNameReference::Tagged(
            (crate::tag::CompilerReferenceTag::ChosenName.bind()).into(),
        ));
    } else if let Some(base_tokens) = strip_search_library_suffix_lexed(
        raw_filter_tokens,
        search_library_with_the_same_name_suffix,
    ) {
        filter_tokens = base_tokens;
        same_name_reference = Some(SearchLibrarySameNameReference::Tagged(
            (crate::tag::CompilerReferenceTag::It.bind()).into(),
        ));
    } else if let Some((base_filter_tokens, reference_tokens, relation)) =
        split_search_same_name_reference_filter(raw_filter_tokens)
            .map(|(base_filter_tokens, reference_tokens)| {
                (
                    base_filter_tokens,
                    reference_tokens,
                    TaggedOpbjectRelation::SameNameAsTagged,
                )
            })
            .or_else(|| {
                split_search_different_name_reference_filter(raw_filter_tokens).map(
                    |(base_filter_tokens, reference_tokens)| {
                        (
                            base_filter_tokens,
                            reference_tokens,
                            TaggedOpbjectRelation::DifferentNameFromTagged,
                        )
                    },
                )
            })
    {
        if base_filter_tokens.is_empty() || reference_tokens.is_empty() {
            return Err(CardTextError::ParseError(format!(
                "incomplete same-name search filter in search-library sentence (clause: '{}')",
                clause_display
            )));
        }
        filter_tokens = base_filter_tokens;
        same_name_relation = relation;
        let reference_words = token_word_refs(&reference_tokens);
        same_name_antecedent_surface = same_name_antecedent_surface_words(&reference_words);
        let source_exiled_reference = primitives::parse_all(
            &reference_tokens,
            (
                primitives::any_phrase(&[&["the", "exiled", "card"], &["the", "exiled", "cards"]]),
                primitives::sentence_end(),
            )
                .void(),
            "source-exiled same-name reference",
        )
        .is_ok();
        same_name_reference = if source_exiled_reference {
            Some(SearchLibrarySameNameReference::Tagged(
                (crate::tag::CompilerReferenceTag::SourceExiled.bind()).into(),
            ))
        } else if is_same_name_that_reference_words(&reference_words) {
            if reference_tokens.iter().any(|token| token.as_word().is_none()) {
                return Err(CardTextError::ParseError("malformed bound same-name search reference".into()));
            }
            Some(SearchLibrarySameNameReference::Tagged(
                (crate::tag::CompilerReferenceTag::It.bind()).into(),
            ))
        } else if search_library_words_have_word(&reference_words, "target") {
            let target = parse_target_phrase(&reference_tokens).map_err(|_| {
                CardTextError::ParseError(format!(
                    "unsupported target same-name reference in search-library sentence (clause: '{}')",
                    clause_display
                ))
            })?;
            Some(SearchLibrarySameNameReference::Target(target))
        } else {
            let mut reference_filter_tokens = reference_tokens.clone();
            let mut other_reference = false;
            if reference_filter_tokens
                .first()
                .is_some_and(|token| search_library_token_is_any_word(token, &["another", "other"]))
            {
                other_reference = true;
                // "another creature you control": the other-object constraint.
                crate::word_claims::claim_tokens(&reference_filter_tokens[..1]);
                reference_filter_tokens = trim_commas(&reference_filter_tokens[1..]);
            }
            let reference_filter = parse_object_filter(&reference_filter_tokens, other_reference)
                .map_err(|_| {
                    CardTextError::ParseError(format!(
                        "unsupported same-name reference filter in search-library sentence (clause: '{}')",
                        clause_display
                    ))
                })?;
            Some(SearchLibrarySameNameReference::Choose {
                filter: reference_filter,
                tag: (crate::tag::CompilerReferenceTag::SameNameReference.bind()).into(),
            })
        };
    }

    Ok(SearchLibrarySameNameSplit {
        filter_tokens,
        same_name_reference,
        same_name_relation,
        same_name_antecedent_surface,
    })
}

pub fn parse_search_library_object_filter_lexed(
    filter_tokens: &[OwnedLexToken],
    clause_display: &str,
) -> Result<ObjectFilter, CardTextError> {
    // "an additional Plains card": another card beyond the one the previous
    // search in this instruction already found (it is still in the library).
    let words = parser_token_word_refs(filter_tokens);
    let additional_idx = match words.as_slice() {
        ["additional", ..] => Some(0),
        ["a" | "an", "additional", ..] => Some(1),
        _ => None,
    };
    if let Some(idx) = additional_idx
        && let Some(position) = filter_tokens
            .iter()
            .enumerate()
            .filter(|(_, token)| token.as_word().is_some())
            .nth(idx + 1)
            .map(|(position, _)| position)
    {
        // "[an] additional": the not-the-earlier-card constraint below.
        crate::word_claims::claim_tokens(&filter_tokens[..position]);
        let mut filter =
            parse_search_library_object_filter_lexed(&filter_tokens[position..], clause_display)?;
        filter
            .tagged_constraints
            .push(crate::filter::TaggedObjectConstraint {
                tag: crate::tag::CompilerReferenceTag::It.bind().into(),
                relation: crate::filter::TaggedOpbjectRelation::IsNotTaggedObject,
            });
        return Ok(filter);
    }
    let filter_tokens = &strip_search_library_instead_of_count_tokens(filter_tokens);
    let (filter_tokens, color_count) = if let Some((stripped, color_count)) =
        strip_search_library_color_count_phrase_lexed(filter_tokens)
    {
        (stripped, Some(color_count))
    } else {
        (filter_tokens.to_vec(), None)
    };
    let (filter_tokens, distinct_names) =
        strip_search_library_different_names_clause_lexed(&filter_tokens);
    // "named" inside a draft-note group identifies whose recorded names
    // are read. It is not a literal name constraint on the searched card.
    if crate::object_filters::split_drafted_noted_name_qualifier_tokens(&filter_tokens).is_some() {
        let mut filter = parse_object_filter(&filter_tokens, false)?;
        if let Some(color_count) = color_count { filter.color_count = Some(color_count); }
        filter.distinct_names |= distinct_names;
        return Ok(filter);
    }
    let raw_filter_words = parser_token_word_refs(&filter_tokens);
    let filter_words = crate::util::non_article_word_refs(&raw_filter_words);
    let parser_words = parser_token_word_positions(&filter_tokens);

    let parser_word_refs = parser_words
        .iter()
        .map(|(_, word)| *word)
        .collect::<Vec<_>>();
    if let Some(named_idx) = search_library_word_index(&parser_word_refs, "named") {
        // A name following an explicit selector union belongs to that arm,
        // not to the whole search ("a land card or a card named ...").
        if parser_word_refs[..named_idx].iter().any(|word| matches!(*word, "or" | "and/or")) {
            let mut filter = parse_object_filter(&filter_tokens, false)?;
            if let Some(color_count) = color_count { filter.color_count = Some(color_count); }
            filter.distinct_names |= distinct_names;
            return Ok(filter);
        }
        let negated_named = crate::slice_primitives::select_last_position(
            &parser_words[..named_idx],
            |(_, word)| !is_article(word),
        )
        .and_then(|idx| parser_words.get(idx).map(|(_, word)| *word))
            == Some("not");
        let base_token_end = if negated_named {
            last_non_article_parser_word_token_idx(&parser_words, named_idx).unwrap_or(0)
        } else {
            parser_words[named_idx].0
        };
        let name_words = parser_words
            .iter()
            .skip(named_idx + 1)
            .map(|(_, word)| *word)
            .take_while(|word| !matches!(*word, "that" | "with"))
            .collect::<Vec<_>>();
        let name = name_words.join(" ");
        if name.is_empty() {
            return Err(CardTextError::ParseError(format!(
                "missing card name in named search clause (clause: '{}')",
                clause_display
            )));
        }
        let base_tokens =
            strip_search_library_leading_count_tokens(&filter_tokens[..base_token_end]);
        let mut base_filter = if is_default_search_library_card_selector(&base_tokens) {
            ObjectFilter::default()
        } else {
            parse_object_filter(&base_tokens, false).map_err(|_| {
                CardTextError::ParseError(format!(
                    "unsupported named search filter in search-library sentence (clause: '{}')",
                    clause_display
                ))
            })?
        };
        let name_start = parser_words[named_idx + 1].0;
        let name_end = parser_words
            .get(named_idx + 1 + name_words.len())
            .map_or(filter_tokens.len(), |(index, _)| *index);
        let surface =
            crate::lexer::render_literal_token_slice(&filter_tokens[name_start..name_end])
                .trim()
                .trim_end_matches([',', '.'])
                .trim()
                .to_string();
        // "a card named Hellkite Overlord": the literal name is the filter's
        // name constraint, and a bare "card" selector is the default filter.
        crate::word_claims::claim_tokens(&filter_tokens[name_start..name_end]);
        let named_token = parser_words[named_idx].0;
        crate::word_claims::claim_tokens(&filter_tokens[named_token..=named_token]);
        // "not named <name>": the negation read for the excluded name.
        if negated_named {
            crate::word_claims::claim_tokens(&filter_tokens[base_token_end..named_token]);
        }
        if is_default_search_library_card_selector(&base_tokens) {
            crate::word_claims::claim_tokens(&base_tokens);
        }
        if negated_named {
            base_filter.excluded_name = Some(name);
            base_filter.set_excluded_name_surface(surface);
        } else if let Some((left, right)) = surface.split_once(" or ")
            && [left, right].iter().all(|arm| {
                // Require two independently title-cased phrases, preserving
                // single titles with a connective such as “Fact or Fiction”.
                arm.split_whitespace().count() >= 2
                    && arm.split_whitespace().all(|word| word.starts_with(char::is_uppercase))
            })
            && let Some((first, second)) = name.split_once(" or ").or_else(|| name.split_once(" Or "))
        {
            for (value, spelling) in [(first, left), (second, right)] {
                let mut arm = ObjectFilter::default();
                arm.name = Some(value.to_owned());
                arm.set_name_surface(spelling.to_owned());
                base_filter.any_of.push(arm);
            }
        } else {
            base_filter.name = Some(name);
            base_filter.set_name_surface(surface);
        }
        if let Some(color_count) = color_count {
            base_filter.color_count = Some(color_count);
        }
        base_filter.distinct_names |= distinct_names;
        Ok(base_filter)
    } else if search_library_words_are_default_card_selector(&filter_words) {
        // "a card" / "any card": every card qualifies.
        crate::word_claims::claim_words(&raw_filter_words);
        let mut filter = ObjectFilter::default();
        if let Some(color_count) = color_count {
            filter.color_count = Some(color_count);
        }
        filter.distinct_names |= distinct_names;
        Ok(filter)
    } else if search_library_words_have_word(&filter_words, "or")
        || search_library_words_have_word(&filter_words, "and/or")
    {
        // `or` can belong to a scalar comparison rather than to the card
        // selector (`artifact creature card with mana value X or less`). In
        // that shape the search-specific disjunction splitter widens the
        // intersecting types to `artifact or creature`. Let the full typed
        // filter grammar consume comparison-bearing phrases first; retain the
        // specialized disjunction parser as the fallback for real selector
        // unions.
        let comparison_or = crate::word_primitives::any_sequence_occurs(
            &filter_words,
            &[&["or", "less"], &["or", "more"], &["or", "greater"]],
        );
        let mut filter = if comparison_or {
            crate::grammar::primitives::probe_shape(parse_object_filter(&filter_tokens, false))
                .or_else(|| parse_search_library_disjunction_filter(&filter_tokens))
        } else {
            parse_search_library_disjunction_filter(&filter_tokens).or_else(|| {
                crate::grammar::primitives::probe_shape(parse_object_filter(&filter_tokens, false))
            })
        }
        .ok_or_else(|| {
            CardTextError::ParseError(format!(
                "unsupported search filter in search-library sentence (clause: '{}')",
                clause_display
            ))
        })?;
        // "a creature, instant, or sorcery card with mana value less than or
        // equal to ..." (Bring to Light): the trailing comparison qualifies
        // every type arm, not only the last one.
        crate::grammar::filters::reference_tag_stage::lift_shared_trailing_mana_value_from_type_union(
            &mut filter,
            &filter_tokens,
        );
        if comparison_or
            && filter.all_card_types.is_empty()
            && filter.card_types.len() >= 2
            && let Some(qualifier_idx) =
                crate::slice_primitives::select_position(&filter_tokens, |token| {
                    token.as_word() == Some("with")
                })
            && let Some(prefix_filter) = crate::grammar::filters::parse_simple_object_filter_lexed(
                &filter_tokens[..qualifier_idx],
                false,
            )
            && prefix_filter.all_card_types.len() >= 2
            && prefix_filter.card_types.is_empty()
            && prefix_filter.all_card_types == filter.card_types
        {
            // The complex predicate parser preserves every selected type but
            // can lose their adjacency once it consumes `mana value ... or
            // less`. The simple characteristic prefix proves that no authored
            // selector conjunction separated those types.
            filter.all_card_types = std::mem::take(&mut filter.card_types);
        }
        if let Some(color_count) = color_count {
            filter.color_count = Some(color_count);
        }
        filter.distinct_names |= distinct_names;
        Ok(filter)
    } else {
        let mut filter = parse_object_filter(&filter_tokens, false).map_err(|_| {
            CardTextError::ParseError(format!(
                "unsupported search filter in search-library sentence (clause: '{}')",
                clause_display
            ))
        })?;
        if let Some(color_count) = color_count {
            filter.color_count = Some(color_count);
        }
        filter.distinct_names |= distinct_names;
        Ok(filter)
    }
}

#[cfg(test)]
#[path = "search_library_inline_tests.rs"]
mod tests;

#[path = "search_library/library.rs"]
mod library_programs;
pub use library_programs::{
    parse_search_library_iterated_object_subject_lexed,
    parse_search_library_leading_effect_prelude_lexed,
    search_library_counted_colors_prelude_lexed,
    search_library_has_unsupported_top_position_probe,
    search_library_has_unsupported_top_position_probe_lexed,
    search_library_put_position_from_top_words, search_library_starts_with_search_verb_lexed,
    search_library_subject_player_iteration_filter_lexed,
    search_library_subject_wraps_each_target_player_lexed, split_search_named_item_filters_lexed,
};
