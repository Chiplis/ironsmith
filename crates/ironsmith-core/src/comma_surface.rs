//! Printed comma placement, recorded at compile time for compiled text.
//!
//! Oracle wording is not uniform about commas a renderer could only guess:
//!
//! - Before "and"/"or": "copy that spell, and you may choose new targets"
//!   (Krark, the Thumbless) but "target opponent discards a card and you draw
//!   a card" (Psychic Symbiont).
//! - Before "except": "a copy of target land, except it has this ability"
//!   (Thespian's Stage) but "a copy of that creature except it's an artifact"
//!   (Faerie Artisans).
//! - Ending an opening clause or separating list items: "As long as this
//!   creature is on the battlefield, it has ..." (Necrotic Ooze), "each tapped
//!   artifact, creature, and land" (Toil to Renown).
//!
//! No grammar rule recovers these choices from the effect structure, so the
//! compiler records each one as a typed surface keyed by the words that follow
//! it. Compiled text applies a surface wherever it renders those same words,
//! and leaves every other comma alone.

use crate::tag::TagKeyWalk;

/// One printed comma choice, identified by the words that follow it.
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, Eq, TagKeyWalk)]
pub struct CommaSurface {
    /// The connective the comma would precede, lowercase: "and", "or",
    /// "and/or", or "except". Empty for a comma before any other word.
    pub connective: String,
    /// The words that identify the position, normalized by [`surface_word`]:
    /// the words after the connective, or for an empty connective, the words
    /// that follow the comma.
    pub following: Vec<String>,
    /// For an empty connective, the word before the comma, normalized by
    /// [`surface_word`]: a rendered position takes the comma only after the
    /// same word, never after a subject or qualifier the renderer added.
    /// Empty for connective surfaces.
    #[cfg_attr(feature = "serde", serde(default, skip_serializing_if = "String::is_empty"))]
    pub preceding: String,
    /// Whether the printed text had a comma at this position. Surfaces with an
    /// empty connective are only recorded where it did.
    pub comma: bool,
}

/// Words of context that identify a position.
const FOLLOWING_WORDS: usize = 2;

fn is_connective(word: &str) -> bool {
    matches!(word, "and" | "or" | "and/or" | "except")
}

/// Words a printed comma never follows inside a phrase; a bare surface is not
/// applied after them.
fn takes_no_comma_after(word: &str) -> bool {
    is_connective(word)
        || matches!(
            word,
            "a" | "an" | "the" | "of" | "to" | "in" | "on" | "for" | "with" | "from" | "into"
                | "onto" | "by" | "at" | "as" | "if" | "that" | "this" | "then" | "may" | "is"
                | "are" | "be" | "was" | "were" | "has" | "have" | "can't" | "don't" | "doesn't"
        )
}

/// A word compared across printed and rendered text: lowercase, without the
/// surrounding punctuation and quote marks either side may attach.
pub fn surface_word(word: &str) -> String {
    word.trim_matches(|ch: char| {
        matches!(ch, ',' | '.' | ';' | ':' | '"' | '\u{201c}' | '\u{201d}' | '(' | ')')
    })
    .to_lowercase()
}

/// Whether a word carries a trailing comma, inside a closing quote or not.
fn has_trailing_comma(word: &str) -> bool {
    word.ends_with(',') || word.ends_with(",\"") || word.ends_with(",\u{201d}")
}

/// Whether a word ends its sentence, so the next word starts a new one.
fn ends_sentence(word: &str) -> bool {
    let word = word.trim_end_matches(['"', '\u{201d}']);
    word.ends_with('.') || word.ends_with('!') || word.ends_with('?')
}

/// Drop parenthesized reminder text; its commas are never rendered as part of
/// the rules text.
fn strip_reminder_text(line: &str) -> String {
    let mut out = String::with_capacity(line.len());
    let mut depth = 0usize;
    for ch in line.chars() {
        match ch {
            '(' => depth += 1,
            ')' if depth > 0 => depth -= 1,
            _ if depth == 0 => out.push(ch),
            _ => {}
        }
    }
    out
}

fn following_words(words: &[&str], start: usize) -> Option<Vec<String>> {
    let following = words
        .get(start..)?
        .iter()
        .take(FOLLOWING_WORDS)
        .map(|word| surface_word(word))
        .collect::<Vec<_>>();
    (following.len() == FOLLOWING_WORDS && following.iter().all(|word| !word.is_empty()))
        .then_some(following)
}

/// Identifies one comma position: connective, following words, and (for a
/// bare position) the preceding word.
type PositionKey = (String, Vec<String>, String);

/// The surface a word position would carry. `None` for the first word of a
/// sentence, or with too little context.
fn position_key(words: &[&str], index: usize) -> Option<PositionKey> {
    if index == 0 || ends_sentence(words[index - 1]) {
        return None;
    }
    let word = surface_word(words[index]);
    if is_connective(&word) && words[index] == word {
        Some((word, following_words(words, index + 1)?, String::new()))
    } else {
        let preceding = surface_word(words[index - 1]);
        if preceding.is_empty() {
            return None;
        }
        Some((String::new(), following_words(words, index)?, preceding))
    }
}

/// Record the printed comma choices of a card's rules text.
///
/// A position whose identifying words occur more than once with different
/// comma choices is dropped: the surface could not say which reading a
/// rendered position is. Bare positions are kept only where the printed text
/// had the comma.
pub fn record_comma_surfaces(text: &str) -> Vec<CommaSurface> {
    let mut seen: Vec<(PositionKey, bool)> = Vec::new();
    let mut conflicting: Vec<PositionKey> = Vec::new();
    for line in text.lines() {
        let line = strip_reminder_text(line);
        let words = line.split_whitespace().collect::<Vec<_>>();
        for index in 0..words.len() {
            let Some(key) = position_key(&words, index) else {
                continue;
            };
            let comma = has_trailing_comma(words[index - 1]);
            if conflicting.contains(&key) {
                continue;
            }
            match seen.iter().position(|(seen_key, _)| *seen_key == key) {
                Some(existing) if seen[existing].1 != comma => {
                    seen.remove(existing);
                    conflicting.push(key);
                }
                Some(_) => {}
                None => seen.push((key, comma)),
            }
        }
    }
    seen.into_iter()
        .filter(|((connective, _, _), comma)| !connective.is_empty() || *comma)
        .map(|((connective, following, preceding), comma)| CommaSurface {
            connective,
            following,
            preceding,
            comma,
        })
        .collect()
}

/// Add or remove a trailing comma on a word.
fn set_trailing_comma(word: &str, comma: bool) -> Option<String> {
    let (body, quote) = match word.strip_suffix('"') {
        Some(body) => (body, "\""),
        None => match word.strip_suffix('\u{201d}') {
            Some(body) => (body, "\u{201d}"),
            None => (word, ""),
        },
    };
    let has = body.ends_with(',');
    if has == comma {
        return None;
    }
    if comma {
        // Only plain word or closing-quote endings take a comma; anything
        // else (a period, a colon, a parenthesis) ends a different structure.
        let last = body.chars().last()?;
        if !(last.is_alphanumeric() || matches!(last, '}' | '\'' | '\u{2019}' | '/' | '+' | '-')) {
            return None;
        }
        Some(format!("{body},{quote}"))
    } else {
        Some(format!("{}{quote}", body.trim_end_matches(',')))
    }
}

/// Apply recorded comma surfaces to one rendered line.
pub fn apply_comma_surfaces(line: &str, surfaces: &[CommaSurface]) -> String {
    if surfaces.is_empty() {
        return line.to_string();
    }
    let mut words = line.split(' ').map(str::to_string).collect::<Vec<_>>();
    let mut changed = false;
    for index in 1..words.len() {
        let view = words.iter().map(String::as_str).collect::<Vec<_>>();
        let Some((connective, following, preceding)) = position_key(&view, index) else {
            continue;
        };
        let Some(surface) = surfaces.iter().find(|surface| {
            surface.connective == connective
                && surface.following == following
                && surface.preceding == preceding
        }) else {
            continue;
        };
        if connective.is_empty() && takes_no_comma_after(&surface_word(&words[index - 1])) {
            continue;
        }
        if let Some(updated) = set_trailing_comma(&words[index - 1], surface.comma) {
            words[index - 1] = updated;
            changed = true;
        }
    }
    if changed { words.join(" ") } else { line.to_string() }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn apply(printed: &str, rendered: &str) -> String {
        apply_comma_surfaces(rendered, &record_comma_surfaces(printed))
    }

    #[test]
    fn restores_printed_clause_comma_both_ways() {
        assert_eq!(
            apply(
                "If you win the flip, copy that spell, and you may choose new targets for the copy.",
                "If you win the flip, copy that spell and you may choose new targets for the copy.",
            ),
            "If you win the flip, copy that spell, and you may choose new targets for the copy."
        );
        assert_eq!(
            apply(
                "When this creature enters, target opponent discards a card and you draw a card.",
                "When this creature enters, target opponent discards a card, and you draw a card.",
            ),
            "When this creature enters, target opponent discards a card and you draw a card."
        );
    }

    #[test]
    fn moves_comma_inside_quotes() {
        assert_eq!(
            apply(
                "Clues you control are Equipment in addition to their other types and have \"Equipped creature gets +2/+0\" and equip {2}.",
                "Clues you control are Equipment in addition to their other types and have \"Equipped creature gets +2/+0,\" and equip {2}.",
            ),
            "Clues you control are Equipment in addition to their other types and have \"Equipped creature gets +2/+0\" and equip {2}."
        );
    }

    #[test]
    fn copy_exception_comma_follows_the_printing() {
        assert_eq!(
            apply(
                "{2}, {T}: This land becomes a copy of target land, except it has this ability.",
                "{2}, {T}: This land becomes a copy of target land except it has this ability.",
            ),
            "{2}, {T}: This land becomes a copy of target land, except it has this ability."
        );
        assert_eq!(
            apply(
                "create a token that's a copy of that creature except it's an artifact in addition to its other types.",
                "create a token that's a copy of that creature, except it's an artifact in addition to its other types.",
            ),
            "create a token that's a copy of that creature except it's an artifact in addition to its other types."
        );
    }

    #[test]
    fn restores_opening_clause_and_list_commas() {
        assert_eq!(
            apply(
                "As long as this creature is on the battlefield, it has all activated abilities of all creature cards in all graveyards.",
                "As long as this creature is on the battlefield it has all activated abilities of all creature cards in all graveyards.",
            ),
            "As long as this creature is on the battlefield, it has all activated abilities of all creature cards in all graveyards."
        );
        assert_eq!(
            apply(
                "Until end of turn, if damage would be dealt to any creature, you may have that damage dealt to you instead.",
                "Until end of turn if damage would be dealt to any creature you may have that damage dealt to you instead.",
            ),
            "Until end of turn, if damage would be dealt to any creature, you may have that damage dealt to you instead."
        );
        assert_eq!(
            apply(
                "You gain 1 life for each tapped artifact, creature, and land you control.",
                "You gain 1 life for each tapped artifact creature, and land you control.",
            ),
            "You gain 1 life for each tapped artifact, creature, and land you control."
        );
    }

    #[test]
    fn bare_commas_are_only_added_where_the_printing_is_unambiguous() {
        // "you may" follows a comma after "enters" and none after "Then":
        // each position keeps its own printing.
        let printed = "When this enters, you may draw a card. Then you may discard a card.";
        assert_eq!(
            apply(printed, "When this enters you may draw a card. Then you may discard a card."),
            printed
        );
        // A bare surface never removes a rendered comma.
        assert_eq!(
            apply("Draw a card and you may discard a card.", "Draw a card, you may discard a card."),
            "Draw a card, you may discard a card."
        );
        // Nor adds one after a function word.
        assert_eq!(
            apply("As long as it's tapped, it has flying.", "It has flying as long as it has flying."),
            "It has flying as long as it has flying."
        );
    }

    #[test]
    fn bare_comma_needs_the_printed_preceding_word() {
        // The renderer adds a subject the printing omits: "If you do, choose"
        // must not become "If you do, you, choose".
        assert_eq!(
            apply(
                "At the beginning of your end step, you may pay {1}. If you do, choose a creature.",
                "At the beginning of your end step, you may pay {1}. If you do, you choose a creature.",
            ),
            "At the beginning of your end step, you may pay {1}. If you do, you choose a creature."
        );
    }

    #[test]
    fn conflicting_printings_and_unmatched_words_leave_text_alone() {
        let printed = "Draw a card, and you gain 1 life.\nDiscard a card and you gain 1 life.";
        assert!(record_comma_surfaces(printed)
            .iter()
            .all(|surface| surface.connective.is_empty()));
        assert_eq!(
            apply("Draw a card and gain 1 life.", "Draw a card, and you lose 1 life."),
            "Draw a card, and you lose 1 life."
        );
    }

    #[test]
    fn ignores_reminder_text() {
        assert!(record_comma_surfaces("Flying (It can block, and it can fly.)").is_empty());
    }
}
