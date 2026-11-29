use crate::lexer::OwnedLexToken;

use super::{
    TriggerControllerReference, exact_phrase_occurs, exact_word_occurs, word_slice_is,
    word_slice_is_any,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SpellOriginSurface {
    Graveyard,
    Exile,
    Hand,
    /// "Whenever you cast an instant or sorcery spell from your library"
    /// (Melek, Izzet Paragon).
    Library,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SpellOwnerSurface {
    SubjectActor,
    /// A possessive pronoun agreeing with the already parsed casting actor
    /// (`a player casts a spell from their hand`). The trigger owns this
    /// correlation; it is not a standalone object-owner filter.
    SubjectActorPronoun,
    Opponent,
}

impl SpellOwnerSurface {
    pub fn zone_owner(self) -> crate::target::PlayerFilter {
        use crate::target::PlayerFilter;
        match self {
            Self::SubjectActor => PlayerFilter::You,
            Self::SubjectActorPronoun => PlayerFilter::IteratedPlayer,
            Self::Opponent => PlayerFilter::Opponent,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SpellActivitySurfaceFacts {
    pub has_spell_noun: bool,
    pub during_combat: bool,
    pub during_their_turn: bool,
    pub during_turn: Option<TriggerControllerReference>,
    pub exact_spells_this_turn: Option<u32>,
    pub min_spells_this_turn: Option<u32>,
    pub count_all_spells_this_turn: bool,
    pub from_not_hand: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DrawTurnSurfaceFacts {
    pub exact_draws_this_turn: Option<u32>,
    pub draw_numbers_this_turn: Vec<u32>,
    pub except_first_in_draw_step: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SpellFilterSurfaceFacts<'a> {
    pub is_unqualified_spell: bool,
    pub has_spell_noun: bool,
    pub origin: Option<SpellOriginSurface>,
    pub owner: Option<SpellOwnerSurface>,
    pub qualifier_words: Option<Vec<&'a str>>,
    pub chosen_color_qualifier: bool,
}

pub fn parse_spell_activity_surface_facts(words: &[&str]) -> SpellActivitySurfaceFacts {
    let has_spell_noun = exact_word_occurs(words, &["spell", "spells"]);
    let during_their_turn = any_sequence_present(
        words,
        &[
            &["during", "their", "turn"],
            &["during", "that", "players", "turn"],
        ],
    );
    let during_turn = if any_sequence_present(
        words,
        &[
            &["during", "your", "turn"],
            &["during", "each", "of", "your", "turns"],
        ],
    ) {
        Some(TriggerControllerReference::You)
    } else if any_sequence_present(words, opponent_turn_phrases()) {
        Some(TriggerControllerReference::Opponent)
    } else {
        None
    };
    let other_than_first_spell =
        any_sequence_present(
            words,
            &[
                &["other", "than", "your", "first", "spell"],
                &["other", "than", "the", "first", "spell"],
            ],
        ) || (exact_phrase_occurs(words, &["other", "than", "the", "first"])
            && all_words_present(words, &["spell", "casts", "turn"]));
    let first_spell_each_turn = !other_than_first_spell && first_spell_turn_surface(words);
    let second_spell_each_turn = !other_than_first_spell && second_spell_turn_surface(words);
    let global_exact_spells_this_turn = global_exact_spell_count_surface(words);
    let exact_spells_this_turn = global_exact_spells_this_turn
        .or_else(|| exact_spell_count_surface(words))
        .or_else(|| first_spell_each_turn.then_some(1))
        .or_else(|| second_spell_each_turn.then_some(2))
        .or_else(|| {
            (!other_than_first_spell)
                .then(|| qualified_ordinal_spell_count_surface(words))
                .flatten()
        });

    SpellActivitySurfaceFacts {
        has_spell_noun,
        during_combat: exact_phrase_occurs(words, &["during", "combat"]),
        during_their_turn,
        during_turn,
        exact_spells_this_turn,
        min_spells_this_turn: (exact_spells_this_turn.is_none() && other_than_first_spell)
            .then_some(2),
        count_all_spells_this_turn: global_exact_spells_this_turn.is_some(),
        from_not_hand: cast_from_outside_hand_surface(words),
    }
}

pub fn parse_draw_turn_surface_facts(words: &[&str]) -> DrawTurnSurfaceFacts {
    let except_first_in_draw_step = draw_except_first_surface(words);
    let draw_numbers_this_turn = if except_first_in_draw_step {
        Vec::new()
    } else {
        draw_number_set_surface(words)
    };
    let exact_draws_this_turn = match draw_numbers_this_turn.as_slice() {
        [card_number] => Some(*card_number),
        _ if except_first_in_draw_step => Some(2),
        _ => None,
    };
    DrawTurnSurfaceFacts {
        exact_draws_this_turn,
        draw_numbers_this_turn,
        except_first_in_draw_step,
    }
}

pub fn parse_spell_filter_surface_facts<'a>(words: &[&'a str]) -> SpellFilterSurfaceFacts<'a> {
    let is_unqualified_spell =
        word_slice_is_any(words, &[&["a", "spell"], &["spells"], &["spell"]]);
    let has_spell_noun = exact_word_occurs(words, &["spell", "spells"]);
    let (origin, owner) = direct_spell_origin_surface(words)
        .map(|(origin, owner)| (Some(origin), owner))
        .unwrap_or((None, None));

    let mut compact_words = words
        .iter()
        .copied()
        .filter(|word| !matches!(*word, "a" | "an" | "the"))
        .collect::<Vec<_>>();
    let qualifier_words = compact_words
        .last()
        .is_some_and(|word| matches!(*word, "spell" | "spells"))
        .then(|| {
            compact_words.pop();
            compact_words
                .into_iter()
                .filter(|word| !matches!(*word, "or" | "and"))
                .collect::<Vec<_>>()
        });
    let chosen_color_qualifier = qualifier_words.as_deref().is_some_and(|qualifier| {
        word_slice_is_any(
            qualifier,
            &[
                &["of", "the", "chosen", "color"],
                &["of", "chosen", "color"],
            ],
        )
    });

    SpellFilterSurfaceFacts {
        is_unqualified_spell,
        has_spell_noun,
        origin,
        owner,
        qualifier_words,
        chosen_color_qualifier,
    }
}

/// Return only an origin phrase that modifies the spell candidate itself.
///
/// A zone word elsewhere in the filter can belong to a nested comparison
/// object, as in "a creature spell that doesn't share a creature type with a
/// creature card in your graveyard." Treating that nested graveyard as the
/// spell's origin changes the event to "cast from your graveyard." Requiring
/// an authored `from` phrase, and rejecting one whose nearest spell noun has
/// already introduced another object head, keeps that scope distinction.
fn direct_spell_origin_surface(
    words: &[&str],
) -> Option<(SpellOriginSurface, Option<SpellOwnerSurface>)> {
    for (from, word) in words.iter().enumerate() {
        if *word != "from" {
            continue;
        }
        let Some(spell) = crate::slice_primitives::select_last_position(&words[..from], |word| {
            matches!(*word, "spell" | "spells")
        }) else {
            continue;
        };
        if words[spell + 1..from]
            .iter()
            .any(|word| is_nested_object_head(word))
        {
            continue;
        }

        let tail = &words[from + 1..];
        if tail.starts_with(&["anywhere", "other", "than"]) {
            continue;
        }
        let Some((zone_offset, origin)) = tail.iter().enumerate().find_map(|(offset, word)| {
            let origin = match *word {
                "graveyard" | "graveyards" => SpellOriginSurface::Graveyard,
                "exile" => SpellOriginSurface::Exile,
                "hand" | "hands" => SpellOriginSurface::Hand,
                "library" | "libraries" => SpellOriginSurface::Library,
                _ => return None,
            };
            Some((offset, origin))
        }) else {
            continue;
        };
        let origin_words = &tail[..=zone_offset];
        let owner = if exact_word_occurs(origin_words, &["your"]) {
            Some(SpellOwnerSurface::SubjectActor)
        } else if exact_word_occurs(origin_words, &["their"]) {
            Some(SpellOwnerSurface::SubjectActorPronoun)
        } else if exact_word_occurs(origin_words, &["opponent", "opponents"]) {
            Some(SpellOwnerSurface::Opponent)
        } else {
            None
        };
        return Some((origin, owner));
    }
    None
}

fn is_nested_object_head(word: &str) -> bool {
    matches!(
        word,
        "artifact"
            | "artifacts"
            | "battle"
            | "battles"
            | "card"
            | "cards"
            | "creature"
            | "creatures"
            | "enchantment"
            | "enchantments"
            | "land"
            | "lands"
            | "object"
            | "objects"
            | "permanent"
            | "permanents"
            | "planeswalker"
            | "planeswalkers"
            | "player"
            | "players"
            | "source"
            | "sources"
    )
}

pub fn spell_activity_words_are_or_separator(words: &[&str]) -> bool {
    word_slice_is(words, &["or"])
}

pub fn trim_trailing_spell_auxiliary_tokens(tokens: &[OwnedLexToken]) -> &[OwnedLexToken] {
    let mut end = tokens.len();
    while tokens[..end]
        .last()
        .and_then(OwnedLexToken::as_word)
        .is_some_and(|word| matches!(word, "is" | "are" | "was" | "were" | "be" | "been"))
    {
        end -= 1;
    }
    &tokens[..end]
}

pub fn spell_tokens_have_noun(tokens: &[OwnedLexToken]) -> bool {
    tokens
        .iter()
        .filter_map(OwnedLexToken::as_word)
        .any(|word| matches!(word, "spell" | "spells"))
}

fn exact_spell_count_surface(words: &[&str]) -> Option<u32> {
    for (ordinal, count) in ordinal_counts(3) {
        let patterns: &[&[&str]] = &[
            &[ordinal, "spell", "cast", "this", "turn"],
            &[ordinal, "spell", "this", "turn"],
            &["your", ordinal, "spell", "each", "turn"],
            &["their", ordinal, "spell", "each", "turn"],
            &["your", ordinal, "spell", "this", "turn"],
            &["their", ordinal, "spell", "this", "turn"],
            &[ordinal, "spell", "each", "turn"],
            &["your", ordinal, "spell", "in", "a", "turn"],
            &["their", ordinal, "spell", "in", "a", "turn"],
            &[ordinal, "spell", "in", "a", "turn"],
        ];
        if any_sequence_present(words, patterns) {
            return Some(count);
        }
    }
    None
}

/// `your fourth noncreature spell each turn` / `their first noncreature
/// spell each turn`: an ordinal over spells matching the qualifier between
/// the ordinal and the spell noun, not over every spell cast.
pub fn qualified_ordinal_spell_count_surface(words: &[&str]) -> Option<u32> {
    for (idx, word) in words.iter().enumerate() {
        if !matches!(*word, "your" | "their") {
            continue;
        }
        let Some((_, count)) = words
            .get(idx + 1)
            .and_then(|ordinal| ordinal_counts(1).find(|(name, _)| name == ordinal))
        else {
            continue;
        };
        let Some(spell_offset) = words[idx + 2..]
            .iter()
            .take(4)
            .position(|candidate| *candidate == "spell")
        else {
            continue;
        };
        if spell_offset == 0 {
            continue;
        }
        let mut spell_idx = idx + 2 + spell_offset;
        // "your first instant or sorcery spell from your graveyard each
        // turn" (Sevinne, the Chronoclasm): a cast-origin phrase between the
        // spell noun and the turn scope still qualifies the counted spells.
        if words.get(spell_idx + 1) == Some(&"from")
            && let Some(scope) = words[spell_idx + 2..]
                .iter()
                .take(4)
                .position(|word| matches!(*word, "each" | "this"))
        {
            spell_idx += 1 + scope;
        }
        if matches!(
            words.get(spell_idx + 1..spell_idx + 3),
            Some(["each" | "this", "turn"])
        ) || matches!(
            words.get(spell_idx + 1..spell_idx + 4),
            Some(["in", "a", "turn"])
        ) {
            return Some(count);
        }
    }
    None
}

fn global_exact_spell_count_surface(words: &[&str]) -> Option<u32> {
    ordinal_counts(1).find_map(|(ordinal, count)| {
        any_sequence_present(
            words,
            &[
                &["the", ordinal, "spell", "of", "a", "turn"],
                &[ordinal, "spell", "of", "a", "turn"],
            ],
        )
        .then_some(count)
    })
}

fn draw_number_set_surface(words: &[&str]) -> Vec<u32> {
    let Some((card_idx, turn_len)) = words.iter().enumerate().find_map(|(idx, word)| {
        if !matches!(*word, "card" | "cards") {
            return None;
        }
        if matches!(words.get(idx + 1..idx + 3), Some(["each" | "this", "turn"])) {
            return Some((idx, 2));
        }
        // "When you draw your third card in a turn" (Tamiyo, Inquisitive
        // Student); "draws their second card during their turn" (The Council
        // of Four)
        (matches!(words.get(idx + 1..idx + 4), Some(["in", "a", "turn"]))
            || matches!(
                words.get(idx + 1..idx + 4),
                Some(["during", "their" | "your", "turn"])
            ))
        .then_some((idx, 3))
    }) else {
        return Vec::new();
    };
    let ordinal_phrase = &words[..card_idx];
    if ordinal_phrase.iter().any(|word| {
        ironsmith_core::parse_ordinal_word(word).is_none()
            && !matches!(*word, "your" | "their" | "the" | "a" | "or" | "and")
    }) {
        return Vec::new();
    }
    let mut card_numbers = ordinal_phrase
        .iter()
        .filter_map(|word| ironsmith_core::parse_ordinal_word(word))
        .filter(|number| *number > 0)
        .collect::<Vec<_>>();
    card_numbers.sort_unstable();
    card_numbers.dedup();
    if !card_numbers.is_empty() {
        // The ordinal phrase, its possessor, the card noun and the turn frame.
        crate::word_claims::claim_words(&words[..=card_idx + turn_len]);
    }
    card_numbers
}

fn first_spell_turn_surface(words: &[&str]) -> bool {
    let turn_context = any_sequence_present(
        words,
        &[
            &["each", "turn"],
            &["this", "turn"],
            &["of", "a", "turn"],
            &["during", "your", "turn"],
            &["during", "each", "of", "your", "turns"],
            &["during", "their", "turn"],
        ],
    ) || any_sequence_present(words, opponent_turn_phrases());
    if !turn_context {
        return false;
    }

    words.iter().enumerate().any(|(index, word)| {
        *word == "first"
            && words[index + 1..(index + 8).min(words.len())]
                .iter()
                .any(|candidate| matches!(*candidate, "spell" | "spells"))
    })
}

fn second_spell_turn_surface(words: &[&str]) -> bool {
    any_sequence_present(
        words,
        &[
            &["second", "spell", "cast", "this", "turn"],
            &["second", "spell", "this", "turn"],
            &["your", "second", "spell", "each", "turn"],
            &["their", "second", "spell", "each", "turn"],
            &["your", "second", "spell", "this", "turn"],
            &["their", "second", "spell", "this", "turn"],
            &["second", "spell", "each", "turn"],
            &["second", "spell", "during", "your", "turn"],
            &["second", "spell", "during", "their", "turn"],
            &["second", "spell", "during", "an", "opponents", "turn"],
            &["second", "spell", "during", "opponents", "turn"],
            &["second", "spell", "during", "each", "opponents", "turn"],
        ],
    )
}

#[cfg(test)]
#[path = "spell_activity_facts_inline_tests.rs"]
mod tests;

#[path = "spell_activity_facts/core.rs"]
mod core_programs;
use core_programs::{
    all_words_present, any_sequence_present, opponent_turn_phrases, ordinal_counts,
};
#[path = "spell_activity_facts/resource.rs"]
mod resource_programs;
use resource_programs::draw_except_first_surface;
#[path = "spell_activity_facts/permission.rs"]
mod permission_programs;
use permission_programs::cast_from_outside_hand_surface;
