use crate::word_primitives::WordWindows as _;
use super::*;
use crate::lexer::{TokenKind, parser_token_word_positions, render_token_slice};
use winnow::error::{ContextError, ErrMode};

const ENTERED_SINCE_LAST_TURN_WITH_THAT_PREFIX: &[&str] =
    &["that", "entered", "since", "your", "last", "turn", "ended"];
const ENTERED_SINCE_LAST_TURN_PREFIX: &[&str] =
    &["entered", "since", "your", "last", "turn", "ended"];
const COLOR_OR_COLORS_WORDS: &[&str] = &["color", "colors"];
const NOT_ALL_COLORS_WITH_THAT_PREFIX: &[&str] = &["that", "isnt", "all", "colors"];
const NOT_ALL_COLORS_PREFIX: &[&str] = &["isnt", "all", "colors"];
const NOT_EXACTLY_TWO_COLORS_WITH_THAT_PREFIXES: &[&[&str]] = &[
    &["that", "isnt", "exactly", "two", "colors"],
    &["that", "arent", "exactly", "two", "colors"],
];
const NOT_EXACTLY_TWO_COLORS_PREFIXES: &[&[&str]] = &[
    &["isnt", "exactly", "two", "colors"],
    &["arent", "exactly", "two", "colors"],
];
const EXACTLY_TWO_COLORS_WITH_THAT_PREFIXES: &[&[&str]] = &[
    &["that", "is", "exactly", "two", "colors"],
    &["that", "are", "exactly", "two", "colors"],
];
const EXACTLY_TWO_COLORS_PREFIXES: &[&[&str]] = &[
    &["is", "exactly", "two", "colors"],
    &["are", "exactly", "two", "colors"],
];
const MANA_VALUE_COUNTERS_ON_SOURCE_PREFIX: &[&str] = &["with", "mana", "value"];
const MANA_VALUE_EQUAL_WORDS: &[&str] = &["equal", "to"];
const MANA_VALUE_LT_WORDS: &[&str] = &["less", "than"];
const MANA_VALUE_LTE_WORDS: &[&str] = &["less", "than", "or", "equal", "to"];
const MANA_VALUE_GT_WORDS: &[&str] = &["greater", "than"];
const MANA_VALUE_GTE_WORDS: &[&str] = &["greater", "than", "or", "equal", "to"];
const NUMBER_OF_WORDS: &[&str] = &["number", "of"];
const COUNTER_OR_COUNTERS_WORDS: &[&str] = &["counter", "counters"];
const ON_IT_TAIL: &[&str] = &["on", "it"];
const OTHER_THAN_PREFIX: &[&str] = &["other", "than"];
const ONE_OF_PREFIX: &[&str] = &["one", "of"];
const DIFFERENT_ONE_OF_PREFIX: &[&str] = &["different", "one", "of"];
const OF_OR_FROM_WORDS: &[&str] = &["of", "from"];
const POWER_OR_TOUGHNESS_PREFIX: &[&str] = &["power", "or", "toughness"];
const NAMED_WORD: &str = "named";
const IT_OR_THEM_WORDS: &[&str] = &["it", "them"];
const REVEALED_CARD_PREFIXES: &[&[&str]] = &[&["revealed", "card"], &["revealed", "cards"]];
const EXILED_CARD_PREFIXES: &[&[&str]] = &[&["exiled", "card"], &["exiled", "cards"]];
const ENCHANTED_PLAYER_PREFIX: &[&str] = &["enchanted", "player"];
const ATTACHED_TO_TAGGED_OBJECT_PREFIXES: &[&[&str]] = &[
    &["it"],
    &["that", "object"],
    &["that", "creature"],
    &["that", "permanent"],
    &["that", "equipment"],
    &["that", "aura"],
];
const THAT_WORD: &str = "that";
const BE_VERB_WORDS: &[&str] = &["were", "was", "is", "are"];
const NOT_NAMED_PHRASE: &[&str] = &["not", "named"];
const SINGLE_GRAVEYARD_PHRASE: &[&str] = &["single", "graveyard"];
const ITS_ATTACHED_TO_PHRASE: &[&str] = &["its", "attached", "to"];
const EXILED_WITH_PHRASE: &[&str] = &["exiled", "with"];
const USED_TO_CRAFT_PHRASE: &[&str] = &["used", "to", "craft"];
const REFERENCE_HEAD_WORDS: &[&str] = &["this", "that", "the", "it", "them"];
const REFERENCE_OBJECT_NOUN_WORDS: &[&str] = &[
    "artifact",
    "creature",
    "enchantment",
    "land",
    "permanent",
    "planeswalker",
    "card",
    "spell",
    "source",
];
const SHARE_WORDS: &[&str] = &["share", "shares"];
const SHARED_CARD_TYPE_PHRASES: &[&[&str]] = &[
    &["card", "type"],
    &["card", "types"],
    &["permanent", "type"],
    &["permanent", "types"],
];

fn shared_type_relation(words: &[&str]) -> TaggedOpbjectRelation {
    if find_any_phrase_start(words, &[&["permanent", "type"], &["permanent", "types"]]).is_some() {
        TaggedOpbjectRelation::SharesPermanentType
    } else {
        TaggedOpbjectRelation::SharesCardType
    }
}
const CREATURE_TYPE_PHRASES: &[&[&str]] = &[&["creature", "type"], &["creature", "types"]];
const TAPPED_THIS_WAY_PHRASE: &[&str] = &["tapped", "this", "way"];
const EACH_CREATURE_TAPPED_THIS_WAY_PHRASE: &[&str] =
    &["each", "creature", "tapped", "this", "way"];
const EXILED_CARD_REFERENCE_PHRASES: &[&[&str]] = &[
    &["with", "exiled", "card"],
    &["with", "exiled", "cards"],
    &["with", "the", "exiled", "card"],
    &["with", "the", "exiled", "cards"],
];
const NO_WORD: &str = "no";
const OR_WORD: &str = "or";
const ABILITY_OR_ABILITIES_WORDS: &[&str] = &["ability", "abilities"];
const COLORLESS_WORD: &str = "colorless";
const MULTICOLORED_WORD: &str = "multicolored";
const ODD_MANA_VALUE_PHRASES: &[&[&str]] = &[&["odd", "mana", "value"], &["odd", "mana", "values"]];
const EVEN_MANA_VALUE_PHRASES: &[&[&str]] =
    &[&["even", "mana", "value"], &["even", "mana", "values"]];
const ODD_POWER_PHRASE: &[&str] = &["odd", "power"];
const EVEN_POWER_PHRASE: &[&str] = &["even", "power"];
const SAME_MANA_VALUE_AS_PHRASE: &[&str] = &["same", "mana", "value", "as"];
const EQUAL_OR_LESSER_MANA_VALUE_PHRASE: &[&str] = &["equal", "or", "lesser", "mana", "value"];
const LTE_MANA_VALUE_THAN_THAT_SPELL_PHRASES: &[&[&str]] = &[
    &[
        "equal", "or", "lesser", "mana", "value", "than", "that", "spell",
    ],
    &[
        "less", "than", "or", "equal", "to", "that", "spells", "mana", "value",
    ],
];
const LTE_MANA_VALUE_AS_TAGGED_PHRASES: &[&[&str]] = &[
    &[
        "equal", "or", "lesser", "mana", "value", "than", "that", "spell",
    ],
    &[
        "equal", "or", "lesser", "mana", "value", "than", "that", "card",
    ],
    &[
        "equal", "or", "lesser", "mana", "value", "than", "that", "object",
    ],
    &[
        "less", "than", "or", "equal", "to", "that", "spells", "mana", "value",
    ],
    &[
        "less", "than", "or", "equal", "to", "that", "cards", "mana", "value",
    ],
    &[
        "less", "than", "or", "equal", "to", "that", "objects", "mana", "value",
    ],
];
const LESSER_MANA_VALUE_PHRASE: &[&str] = &["lesser", "mana", "value"];
const ADDITIONAL_COST_OBJECT_REFERENCE_PHRASES: &[&[&str]] = &[
    &["the", "sacrificed", "creature"],
    &["the", "sacrificed", "artifact"],
    &["the", "sacrificed", "enchantment"],
    &["the", "sacrificed", "permanent"],
    &["a", "sacrificed", "creature"],
    &["a", "sacrificed", "artifact"],
    &["a", "sacrificed", "enchantment"],
    &["a", "sacrificed", "permanent"],
    &["sacrificed", "creature"],
    &["sacrificed", "artifact"],
    &["sacrificed", "enchantment"],
    &["sacrificed", "permanent"],
    &["the", "exiled", "creature"],
    &["the", "exiled", "artifact"],
    &["the", "exiled", "enchantment"],
    &["the", "exiled", "permanent"],
    &["an", "exiled", "creature"],
    &["an", "exiled", "artifact"],
    &["an", "exiled", "enchantment"],
    &["an", "exiled", "permanent"],
    &["exiled", "creature"],
    &["exiled", "artifact"],
    &["exiled", "enchantment"],
    &["exiled", "permanent"],
];
const IT_OR_ITS_REFERENCE_WORDS: &[&str] = &["it", "its"];
const ATTACKING_THAT_PLAYER_PHRASES: &[&[&str]] = &[
    &["attacking", "that", "player"],
    &["attacking", "that", "players"],
];
const ATTACKING_DEFENDING_PLAYER_PHRASES: &[&[&str]] = &[
    &["attacking", "defending", "player"],
    &["attacking", "defending", "players"],
];
const ATTACKING_TARGET_PLAYER_PHRASES: &[&[&str]] = &[
    &["attacking", "target", "player"],
    &["attacking", "target", "players"],
];
const ATTACKING_TARGET_OPPONENT_PHRASES: &[&[&str]] = &[
    &["attacking", "target", "opponent"],
    &["attacking", "target", "opponents"],
];
const ATTACKING_CHOSEN_PLAYER_PHRASES: &[&[&str]] = &[
    &["attacking", "the", "last", "chosen", "player"],
    &["attacking", "last", "chosen", "player"],
    &["attacking", "the", "chosen", "player"],
    &["attacking", "chosen", "player"],
];
const ATTACKING_YOU_PHRASE: &[&str] = &["attacking", "you"];
const ATTACKING_ENCHANTED_PLAYER_PHRASE: &[&str] = &["attacking", "enchanted", "player"];
const ATTACKING_THEM_PHRASE: &[&str] = &["attacking", "them"];
const ATTACKING_OPPONENT_PHRASES: &[&[&str]] = &[
    &["attacking", "opponent"],
    &["attacking", "opponents"],
    &["attacking", "your", "opponent"],
    &["attacking", "your", "opponents"],
    &["attacking", "one", "of", "your", "opponents"],
];
const EQUIPPED_WORD: &str = "equipped";
const ENCHANTED_WORD: &str = "enchanted";
const ATTACHED_WORD: &str = "attached";
const TO_WORD: &str = "to";
const CONVOKED_THIS_SPELL_TAG_PHRASES: &[&[&str]] = &[
    &["that", "convoked", "this", "spell"],
    // A permanent spell becomes "this creature" once it is on the
    // battlefield, but the recorded convoke payment still belongs to the
    // spell that produced it.  Keep both oracle surfaces on the same tag.
    &["that", "convoked", "this", "creature"],
    &["that", "convoked", "it"],
];
const CREWED_IT_THIS_TURN_TAG_PHRASE: &[&str] = &["that", "crewed", "it", "this", "turn"];
const SADDLED_IT_THIS_TURN_TAG_PHRASE: &[&str] = &["that", crate::keyword_forms::SADDLED, "it", "this", "turn"];
const AMASSED_ARMY_TAG_PHRASES: &[&[&str]] = &[
    &["army", "you", "amassed"],
    &["amassed", "army"],
    &["amassed", "armys"],
];
const TAGGED_OBJECT_REFERENCE_FOR_MANA_VALUE_PHRASES: &[&[&str]] = &[
    &["same", "mana", "value", "as", "object"],
    &["same", "mana", "value", "as", "creature"],
    &["same", "mana", "value", "as", "artifact"],
    &["same", "mana", "value", "as", "permanent"],
    &["same", "mana", "value", "as", "spell"],
    &["same", "mana", "value", "as", "card"],
    &["that", "object"],
    &["that", "creature"],
    &["that", "artifact"],
    &["that", "permanent"],
    &["that", "spell"],
    &["that", "card"],
    &["the", "object"],
    &["the", "creature"],
    &["the", "artifact"],
    &["the", "permanent"],
    &["the", "spell"],
    &["the", "card"],
];
const SAME_NAME_AS_TAGGED_OBJECT_PHRASES: &[&[&str]] = &[
    &["same", "name", "as", "spell"],
    &["same", "name", "as", "card"],
    &["same", "name", "as", "object"],
    &["same", "name", "as", "creature"],
    &["same", "name", "as", "permanent"],
    &["same", "name", "as", "the", "spell"],
    &["same", "name", "as", "the", "card"],
    &["same", "name", "as", "the", "object"],
    &["same", "name", "as", "the", "creature"],
    &["same", "name", "as", "the", "permanent"],
    &["same", "name", "as", "that", "spell"],
    &["same", "name", "as", "that", "card"],
    &["same", "name", "as", "that", "object"],
    &["same", "name", "as", "that", "creature"],
    &["same", "name", "as", "that", "permanent"],
    &["same", "name", "as", "this", "spell"],
    &["same", "name", "as", "this", "card"],
    &["same", "name", "as", "this", "object"],
    &["same", "name", "as", "this", "creature"],
    &["same", "name", "as", "this", "permanent"],
];

const SAME_NAME_AS_SOURCE_OBJECT_PHRASES: &[&[&str]] = &[
    &["same", "name", "as", "this", "spell"],
    &["same", "name", "as", "this", "card"],
    &["same", "name", "as", "this", "object"],
    &["same", "name", "as", "this", "creature"],
    &["same", "name", "as", "this", "permanent"],
];

fn same_name_antecedent_surface(
    words: &[&str],
) -> Option<ironsmith_core::SameNameAntecedentSurface> {
    let start = crate::word_primitives::parse_sequence_start(words, &["same", "name", "as"])?;
    words[start + 3..]
        .iter()
        .copied()
        .find_map(ironsmith_core::SameNameAntecedentSurface::from_noun)
}

fn find_any_phrase_start(words: &[&str], phrases: &[&[&str]]) -> Option<usize> {
    let mut start = 0usize;
    while start < words.len() {
        let mut input: primitives::WordSliceInput<'_> = &words[start..];
        if parse_any_word_phrase(&mut input, phrases).is_ok() {
            return Some(start);
        }
        start += 1;
    }
    None
}

fn additional_cost_object_surface(
    words: &[&str],
) -> Option<ironsmith_core::AdditionalCostObjectSurface> {
    for (idx, word) in words.iter().enumerate() {
        let action = match *word {
            "sacrificed" => ironsmith_core::AdditionalCostObjectAction::Sacrificed,
            "exiled" => ironsmith_core::AdditionalCostObjectAction::Exiled,
            _ => continue,
        };
        let kind = match words.get(idx + 1).copied() {
            Some("creature" | "creatures") => ironsmith_core::SacrificedObjectKind::Creature,
            Some("artifact" | "artifacts") => ironsmith_core::SacrificedObjectKind::Artifact,
            Some("enchantment" | "enchantments") => {
                ironsmith_core::SacrificedObjectKind::Enchantment
            }
            Some("permanent" | "permanents") => ironsmith_core::SacrificedObjectKind::Permanent,
            _ => continue,
        };
        crate::word_claims::claim_words(&words[idx..idx + 2]);
        return Some(ironsmith_core::AdditionalCostObjectSurface::new(
            action, kind,
        ));
    }
    None
}

fn find_phrase_start(words: &[&str], phrase: &[&str]) -> Option<usize> {
    find_any_phrase_start(words, &[phrase])
}

fn words_start_with_phrase(words: &[&str], phrase: &[&str]) -> bool {
    let mut input: primitives::WordSliceInput<'_> = words;
    parse_word_phrase(&mut input, phrase).is_ok()
}

fn words_start_with_any_phrase(words: &[&str], phrases: &[&[&str]]) -> Option<usize> {
    let mut input: primitives::WordSliceInput<'_> = words;
    crate::grammar::primitives::take_leaf(&mut input, |input: &mut _| {
        parse_any_word_phrase(input, phrases)
    })?;
    words.len().checked_sub(input.len())
}

fn parse_any_word_phrase(
    input: &mut primitives::WordSliceInput<'_>,
    phrases: &[&[&str]],
) -> Result<(), ErrMode<ContextError>> {
    for phrase in phrases {
        let mut probe = *input;
        if parse_word_phrase(&mut probe, phrase).is_ok() {
            *input = probe;
            return Ok(());
        }
    }
    Err(primitives::backtrack_err(
        "filter phrase",
        "one of the expected filter phrases",
    ))
}

fn parse_word_phrase(
    input: &mut primitives::WordSliceInput<'_>,
    phrase: &[&str],
) -> Result<(), ErrMode<ContextError>> {
    let start = *input;
    for expected in phrase {
        let Some((actual, rest)) = input.split_first() else {
            return Err(primitives::backtrack_err(
                "filter phrase",
                "expected filter word",
            ));
        };
        if actual != expected {
            return Err(primitives::backtrack_err(
                "filter phrase",
                "expected filter word",
            ));
        }
        *input = rest;
    }
    crate::word_claims::claim_words(&start[..start.len() - input.len()]);
    Ok(())
}

fn word_is_any(word: &str, expected: &[&str]) -> bool {
    let mut idx = 0usize;
    while idx < expected.len() {
        if expected[idx] == word {
            crate::word_claims::claim_word(word);
            return true;
        }
        idx += 1;
    }
    false
}

fn words_contain_word(words: &[&str], expected: &str) -> bool {
    words.contains(&expected)
}

fn words_contain_any_word(words: &[&str], expected: &[&str]) -> bool {
    expected.iter().any(|word| words_contain_word(words, word))
}

fn words_contain_all(words: &[&str], expected: &[&str]) -> bool {
    expected.iter().all(|word| words_contain_word(words, word))
}

fn word_index_for_exact(words: &[&str], expected: &str) -> Option<usize> {
    let mut idx = 0usize;
    while idx < words.len() {
        if words[idx] == expected {
            crate::word_claims::claim_word(words[idx]);
            return Some(idx);
        }
        idx += 1;
    }
    None
}

pub(super) fn remove_word_range(words: &mut Vec<&str>, start: usize, end: usize) {
    crate::word_claims::claim_words(&words[start..end]);
    let mut remaining = Vec::with_capacity(words.len());
    remaining.extend_from_slice(&words[..start]);
    remaining.extend_from_slice(&words[end..]);
    *words = remaining;
}

fn normalized_literal_name_key(name: &str) -> String {
    name.chars()
        .filter(|ch| ch.is_ascii_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}

fn literal_name_surface_after_marker(tokens: &[OwnedLexToken], marker: &[&str]) -> Option<String> {
    let positions = parser_token_word_positions(tokens);
    let position_words = positions.iter().map(|(_, word)| *word).collect::<Vec<_>>();
    let marker_start = crate::word_primitives::parse_sequence_start(&position_words, marker)?;
    let name_start = marker_start + marker.len();
    let start_token = positions.get(name_start)?.0;
    let name_end =
        crate::slice_primitives::select_position(&positions[name_start + 1..], |(_, word)| {
            is_name_clause_boundary(word)
        })
        .map(|offset| name_start + 1 + offset)
        .unwrap_or(positions.len());
    let mut end_token = positions
        .get(name_end)
        .map(|(token_idx, _)| *token_idx)
        .unwrap_or(tokens.len());
    while end_token > start_token
        && matches!(
            tokens[end_token - 1].kind,
            TokenKind::Period | TokenKind::Semicolon
        )
    {
        end_token -= 1;
    }
    let surface = crate::lexer::render_literal_token_slice(&tokens[start_token..end_token])
        .trim()
        .to_string();
    (!surface.is_empty()).then_some(surface)
}

pub(super) fn try_apply_not_named_clause<'a, F, G>(
    filter: &mut ObjectFilter,
    all_words: &mut Vec<&'a str>,
    all_words_with_articles: &[&'a str],
    map_non_article_index: &F,
    map_non_article_end: &G,
    source_tokens: &[OwnedLexToken],
) -> Result<bool, CardTextError>
where
    F: Fn(usize) -> Option<usize>,
    G: Fn(usize) -> Option<usize>,
{
    let Some(not_named_idx) = find_phrase_start(all_words.as_slice(), NOT_NAMED_PHRASE) else {
        return Ok(false);
    };
    let (name, name_end) = extract_name_clause_text(
        all_words.as_slice(),
        all_words_with_articles,
        not_named_idx,
        2,
        map_non_article_index,
        map_non_article_end,
        "not-named",
    )?;
    let parsed_surface = literal_name_surface_after_marker(source_tokens, NOT_NAMED_PHRASE);
    filter.excluded_name = Some(name);
    if let Some(surface) = parsed_surface {
        filter.set_excluded_name_surface(surface);
    }
    remove_word_range(all_words, not_named_idx, name_end);
    Ok(true)
}

pub(super) fn try_apply_named_clause<'a, F, G>(
    filter: &mut ObjectFilter,
    all_words: &mut Vec<&'a str>,
    all_words_with_articles: &[&'a str],
    map_non_article_index: &F,
    map_non_article_end: &G,
    source_tokens: &[OwnedLexToken],
) -> Result<bool, CardTextError>
where
    F: Fn(usize) -> Option<usize>,
    G: Fn(usize) -> Option<usize>,
{
    let Some(named_idx) = word_index_for_exact(all_words.as_slice(), NAMED_WORD) else {
        return Ok(false);
    };
    // This name identifies the draft-note scalar's group. It is not a
    // name restriction on the creature whose characteristic is compared.
    let draft_scalar = &["highest", "number", "you", "noted", "for", "cards"];
    if named_idx >= draft_scalar.len()
        && all_words[named_idx - draft_scalar.len()..named_idx] == draft_scalar[..]
    {
        return Ok(false);
    }
    let (name, name_end) = extract_name_clause_text(
        all_words.as_slice(),
        all_words_with_articles,
        named_idx,
        1,
        map_non_article_index,
        map_non_article_end,
        "named",
    )?;
    remove_word_range(all_words, named_idx, name_end);
    // "creatures with a name you noted for cards named Noble Banneret": the
    // name is the draft-note card group, not the candidate's name.
    for qualifier in [
        &["with", "a", "name", "you", "noted", "for", "cards"][..],
        &["with", "name", "you", "noted", "for", "cards"][..],
    ] {
        if named_idx >= qualifier.len()
            && all_words[named_idx - qualifier.len()..named_idx] == *qualifier
        {
            remove_word_range(all_words, named_idx - qualifier.len(), named_idx);
            let card_name = literal_name_surface_after_marker(source_tokens, &[NAMED_WORD])
                .unwrap_or(name);
            filter.name_noted_while_drafting_named = Some(card_name);
            return Ok(true);
        }
    }
    // "a permanent named A or a permanent named B" / "a card named A and/or a
    // card named B": each "named" starts its own name. The repeated head noun
    // matches the outer filter, so the alternatives are name-only branches.
    let alternative_names = split_repeated_named_alternatives(&name);
    if alternative_names.len() > 1 && filter.any_of.is_empty() {
        filter.any_of = alternative_names
            .into_iter()
            .map(|name| ObjectFilter::from(ironsmith_core::filter_model::ObjectFilterFields {
                name: Some(name),
                ..ironsmith_core::filter_model::ObjectFilterFields::from(ObjectFilter::default())
            }))
            .collect();
        return Ok(true);
    }
    let literal_surface = literal_name_surface_after_marker(source_tokens, &[NAMED_WORD]);
    // "Equipment named Sword of Kaldra, Shield of Kaldra, and Helm of
    // Kaldra": a serial comma list of names, any of which matches.
    if let Some(serial_names) = literal_surface
        .as_deref()
        .and_then(split_serial_name_list)
        && filter.any_of.is_empty()
    {
        filter.any_of = serial_names
            .into_iter()
            .map(|surface| {
                let mut branch = ObjectFilter::from(ironsmith_core::filter_model::ObjectFilterFields {
                    name: Some(surface.to_ascii_lowercase()),
                    ..ironsmith_core::filter_model::ObjectFilterFields::from(ObjectFilter::default())
                });
                branch.set_name_surface(surface);
                branch
            })
            .collect();
        return Ok(true);
    }
    filter.name = Some(name);
    if let Some(surface) = literal_surface {
        filter.set_name_surface(surface);
    }
    Ok(true)
}

/// "A, B, and C" / "A, B, or C" (three or more comma-separated names with a
/// final connective). Two-name lists stay whole: card names themselves contain
/// commas ("Guan Yu, Sainted Warrior") and "and" ("Fire and Ice").
fn split_serial_name_list(surface: &str) -> Option<Vec<String>> {
    if !(surface.contains(", and ") || surface.contains(", or ")) {
        return None;
    }
    let names = surface
        .split(',')
        .map(|part| {
            let part = part.trim();
            part.strip_prefix("and ")
                .or_else(|| part.strip_prefix("or "))
                .unwrap_or(part)
                .trim()
                .to_string()
        })
        .collect::<Vec<_>>();
    (names.len() >= 3 && names.iter().all(|name| !name.is_empty())).then_some(names)
}

/// Split "A or a permanent named B" (the text after the first "named") into
/// its separately named alternatives. A single name returns one entry.
fn split_repeated_named_alternatives(name: &str) -> Vec<String> {
    let words = name.split_whitespace().collect::<Vec<_>>();
    let mut names = Vec::new();
    let mut start = 0usize;
    let mut idx = 0usize;
    while idx < words.len() {
        if words[idx] == NAMED_WORD && idx > start {
            // Walk back over the repeated head ("or a permanent", "and/or a
            // card") to the connective that ends the previous name.
            let Some(connective) = (start..idx)
                .rev()
                .find(|&at| matches!(words[at], "or" | "and/or"))
            else {
                return vec![name.to_string()];
            };
            let mut previous_end = connective;
            if previous_end > start && words[previous_end - 1] == "and" {
                previous_end -= 1;
            }
            if previous_end <= start || idx - connective > 4 {
                return vec![name.to_string()];
            }
            names.push(words[start..previous_end].join(" "));
            start = idx + 1;
        }
        idx += 1;
    }
    if start == 0 || start >= words.len() {
        return vec![name.to_string()];
    }
    names.push(words[start..].join(" "));
    names
}

pub(super) fn parse_entered_since_your_last_turn_ended_words(words: &[&str]) -> Option<usize> {
    if words_start_with_phrase(words, ENTERED_SINCE_LAST_TURN_WITH_THAT_PREFIX) {
        Some(ENTERED_SINCE_LAST_TURN_WITH_THAT_PREFIX.len())
    } else if words_start_with_phrase(words, ENTERED_SINCE_LAST_TURN_PREFIX) {
        Some(ENTERED_SINCE_LAST_TURN_PREFIX.len())
    } else {
        None
    }
}

pub(super) fn try_apply_entered_since_your_last_turn_ended_clause(
    filter: &mut ObjectFilter,
    all_words: &mut Vec<&str>,
) -> bool {
    let Some((idx, consumed)) = find_filter_prefix_consumed(
        all_words.as_slice(),
        parse_entered_since_your_last_turn_ended_words,
    ) else {
        return false;
    };
    filter.entered_since_your_last_turn_ended = true;
    crate::word_claims::claim_drained(all_words.drain(idx..idx + consumed));
    true
}

/// Reads "[that] (the|that) [active] player (has|hasn't|didn't) control(led)
/// continuously since the beginning of the turn" at the start of `words`.
/// Returns the consumed length, the polarity (`true` for "has controlled"),
/// and whether the player is named as the active player.
fn parse_controlled_continuously_since_turn_began_words(
    words: &[&str],
) -> Option<(usize, bool, bool)> {
    // Articles are usually already stripped from filter words, so "the" is
    // optional everywhere; "that" may be a relative pronoun, a demonstrative,
    // or both ("that that player").
    let mut idx = 0usize;
    while idx < 2 && matches!(words.get(idx), Some(&"the" | &"that")) {
        idx += 1;
    }
    let active = words.get(idx) == Some(&"active");
    if active {
        idx += 1;
    }
    // "a creature of their choice that they controlled since the beginning
    // of the turn" (Keldon Twilight): the pronoun names the controller.
    let pronoun_subject = !active && words.get(idx) == Some(&"they");
    if words.get(idx) != Some(&"player") && !pronoun_subject {
        return None;
    }
    idx += 1;
    let positive = match words.get(idx..) {
        Some(["controlled", ..]) if pronoun_subject => true,
        Some(["has", "not", ..]) | Some(["did", "not", ..]) => {
            idx += 2;
            false
        }
        Some(["hasn't" | "hasnt" | "didn't" | "didnt", ..]) => {
            idx += 1;
            false
        }
        Some(["has", ..]) => {
            idx += 1;
            true
        }
        _ => return None,
    };
    let verb = words.get(idx)?;
    if !matches!(*verb, "controlled" | "control") {
        return None;
    }
    idx += 1;
    const TAIL: &[&str] = &["continuously", "since", "beginning", "of", "turn"];
    for expected in TAIL {
        if words.get(idx) == Some(&"the") {
            idx += 1;
        }
        if pronoun_subject && *expected == "continuously" && words.get(idx) == Some(&"since") {
            continue;
        }
        if words.get(idx) != Some(expected) {
            return None;
        }
        idx += 1;
    }
    Some((idx, positive, active))
}

/// CR 302.6: "... the active player has controlled continuously since the
/// beginning of the turn" is the summoning-sickness relation, not a player
/// reference or disposable surface text.
pub(super) fn try_apply_controlled_continuously_since_turn_began_clause(
    filter: &mut ObjectFilter,
    all_words: &mut Vec<&str>,
) -> bool {
    let Some((start, (consumed, positive, active))) = (0..all_words.len()).find_map(|start| {
        parse_controlled_continuously_since_turn_began_words(&all_words[start..])
            .map(|parsed| (start, parsed))
    }) else {
        return false;
    };
    filter.controlled_continuously_since_turn_began = Some(positive);
    filter.zone = Some(Zone::Battlefield);
    if active && filter.controller.is_none() {
        filter.controller = Some(PlayerFilter::Active);
    }
    crate::word_claims::claim_drained(all_words.drain(start..start + consumed));
    true
}

/// "a creature you control that was turned face up this turn" (Kaust, Eyes
/// of the Glade): a turn-history predicate, never the current face state.
pub(super) fn strip_turned_face_up_this_turn_words(
    filter: &mut ObjectFilter,
    all_words: &mut Vec<&str>,
) {
    const PHRASES: [&[&str]; 4] = [
        &["that", "was", "turned", "face", "up", "this", "turn"],
        &["that", "were", "turned", "face", "up", "this", "turn"],
        &["that's", "been", "turned", "face", "up", "this", "turn"],
        &["turned", "face", "up", "this", "turn"],
    ];
    for phrase in PHRASES {
        if let Some(start) = find_phrase_start(all_words.as_slice(), phrase) {
            filter.turned_face_up_this_turn = true;
            crate::word_claims::claim_drained(all_words.drain(start..start + phrase.len()));
            return;
        }
    }
}

pub(super) fn strip_object_filter_face_state_words(
    filter: &mut ObjectFilter,
    all_words: &mut Vec<&str>,
) {
    let mut idx = 0usize;
    while idx < all_words.len() {
        let Some((face_down, consumed)) = parse_filter_face_state_words(&all_words[idx..]) else {
            idx += 1;
            continue;
        };
        filter.face_down = Some(face_down);
        crate::word_claims::claim_drained(all_words.drain(idx..idx + consumed));
    }
}

pub(super) fn strip_single_graveyard_phrase(filter: &mut ObjectFilter, all_words: &mut Vec<&str>) {
    while let Some(idx) = find_phrase_start(all_words.as_slice(), SINGLE_GRAVEYARD_PHRASE) {
        filter.single_graveyard = true;
        crate::word_claims::claim_drained([all_words.remove(idx)]);
    }
    // "cards from a player's graveyard" (articles and apostrophes are already
    // stripped here): one unspecified player's graveyard, so every chosen card
    // must share it. A qualified owner ("target/that/each player's") keeps its
    // qualifier between "from" and "players" and is not matched.
    // A singular opponent's graveyard is also one location. Retain the
    // opponent owner filter as well as the shared graveyard constraint.
    if find_phrase_start(all_words.as_slice(), &["from", "players", "graveyard"]).is_some()
        || find_phrase_start(all_words.as_slice(), &["from", "opponents", "graveyard"]).is_some()
        || find_phrase_start(all_words.as_slice(), &["from", "opponent", "graveyard"]).is_some()
    {
        filter.single_graveyard = true;
    }
}

fn parse_color_count_number_words(words: &[&str]) -> Option<(u32, usize)> {
    let word = words.first().copied()?;
    parse_number_word_u32(word)
        .or_else(|| crate::util::decimal_count(word))
        .map(|count| (count, 1))
}

fn parse_min_color_count_quantity_prefix(words: &[&str]) -> Option<(u32, usize)> {
    if words_start_with_phrase(words, &["at", "least"]) {
        let (count, used) = parse_color_count_number_words(words.get(2..).unwrap_or_default())?;
        return Some((count, used + 2));
    }

    if word_is_any(words.first().copied()?, &["more", "greater"])
        && words.get(1).copied() == Some("than")
    {
        let (count, used) = parse_color_count_number_words(words.get(2..).unwrap_or_default())?;
        return Some((count.saturating_add(1), used + 2));
    }

    let (count, used) = parse_color_count_number_words(words)?;
    if words.get(used).copied() == Some("or")
        && words
            .get(used + 1)
            .is_some_and(|word| word_is_any(word, &["more", "greater"]))
    {
        return Some((count, used + 2));
    }

    None
}

pub(super) fn parse_color_count_phrase_words(words: &[&str]) -> Option<(u32, usize)> {
    let (count, used) = parse_min_color_count_quantity_prefix(words)?;
    words
        .get(used)
        .is_some_and(|word| word_is_any(word, COLOR_OR_COLORS_WORDS))
        .then_some((count, used + 1))
}

pub(super) fn try_apply_card_type_count_phrase(
    filter: &mut ObjectFilter,
    all_words: &mut Vec<&str>,
) -> bool {
    let found =
        all_words.iter().enumerate().find_map(|(index, _)| {
            let (count, used) = parse_min_color_count_quantity_prefix(&all_words[index..])?;
            (all_words.get(index + used..index + used + 2) == Some(&["card", "types"][..]))
                .then_some((index, count, used + 2))
        });
    let Some((index, count, consumed)) = found else {
        // "creatures with two or more creature types": a per-candidate count
        // of distinct creature types (CR 205.3m).
        let found = all_words.iter().enumerate().find_map(|(index, _)| {
            let (count, used) = parse_min_color_count_quantity_prefix(&all_words[index..])?;
            (all_words.get(index + used..index + used + 2) == Some(&["creature", "types"][..]))
                .then_some((index, count, used + 2))
        });
        let Some((index, count, consumed)) = found else {
            return false;
        };
        filter.creature_type_count =
            Some(crate::filter::Comparison::GreaterThanOrEqual(count as i32));
        crate::word_claims::claim_drained(all_words.drain(index..index + consumed));
        return true;
    };
    // "any number of cards ... with four or more card types among them"
    // (Winter, Cynical Opportunist) constrains the chosen set as a whole
    // (CR 205.2a types counted across the selection), not each card.
    if all_words.get(index + consumed..index + consumed + 2) == Some(&["among", "them"][..]) {
        filter.target_set_aggregate_constraint = Some(Box::new(
            ironsmith_core::ChoiceAggregateConstraint::at_least(
                ironsmith_core::ChoiceAggregateMetric::DistinctCardTypes,
                count as i32,
            ),
        ));
        crate::word_claims::claim_drained(all_words.drain(index..index + consumed + 2));
        return true;
    }
    filter.card_type_count = Some(crate::filter::Comparison::GreaterThanOrEqual(count as i32));
    crate::word_claims::claim_drained(all_words.drain(index..index + consumed));
    true
}

pub(super) fn try_apply_color_count_phrase(
    filter: &mut ObjectFilter,
    all_words: &mut Vec<&str>,
) -> Result<bool, CardTextError> {
    let Some((color_count_idx, (count, consumed), exact)) =
        all_words.iter().enumerate().find_map(|(idx, word)| {
            if *word == "exactly" {
                let (count, used) = parse_color_count_number_words(&all_words[idx + 1..])?;
                if all_words.get(idx + 1 + used).is_some_and(|word| word_is_any(word, COLOR_OR_COLORS_WORDS)) {
                    return Some((idx, (count, used + 2), true));
                }
            }
            parse_color_count_phrase_words(&all_words[idx..]).map(|matched| (idx, matched, false))
        })
    else {
        return Ok(false);
    };

    if count > i32::MAX as u32 {
        return Err(CardTextError::ParseError(format!(
            "out-of-range color-count object filter '{}'",
            all_words[color_count_idx..color_count_idx + consumed].join(" ")
        )));
    }

    if exact {
        filter.color_count = Some(crate::filter::Comparison::Equal(count as i32));
    } else if count == 1 {
        let any_color: ColorSet = Color::ALL.into_iter().collect();
        filter.colors = Some(any_color);
    } else {
        filter.color_count = Some(crate::filter::Comparison::GreaterThanOrEqual(count as i32));
    }

    // "creatures of one or more colors" / "permanent that's one or more
    // colors" (Ugin, Eye of the Storms): the linking word belongs to the
    // color-count phrase.
    let drain_start = if color_count_idx > 0
        && matches!(
            all_words[color_count_idx - 1],
            "of" | "thats" | "that's" | "that" | "with"
        ) {
        color_count_idx - 1
    } else {
        color_count_idx
    };
    crate::word_claims::claim_drained(all_words.drain(drain_start..color_count_idx + consumed));
    Ok(true)
}

pub(super) fn try_apply_pt_literal_prefix(
    filter: &mut ObjectFilter,
    all_words: &mut Vec<&str>,
) -> bool {
    let pt_index = usize::from(
        all_words
            .first()
            .is_some_and(|word| matches!(*word, "all" | "each")),
    );
    let Some((power, toughness)) = all_words
        .get(pt_index)
        .and_then(|word| parse_unsigned_pt_word(word))
    else {
        return false;
    };
    filter.power = Some(crate::filter::Comparison::Equal(power));
    filter.toughness = Some(crate::filter::Comparison::Equal(toughness));
    crate::word_claims::claim_drained([all_words.remove(pt_index)]);
    true
}

pub(super) fn parse_not_all_colors_words(words: &[&str]) -> Option<usize> {
    if words_start_with_phrase(words, NOT_ALL_COLORS_WITH_THAT_PREFIX) {
        Some(NOT_ALL_COLORS_WITH_THAT_PREFIX.len())
    } else if words_start_with_phrase(words, NOT_ALL_COLORS_PREFIX) {
        Some(NOT_ALL_COLORS_PREFIX.len())
    } else {
        None
    }
}

pub(super) fn try_apply_not_all_colors_clause(
    filter: &mut ObjectFilter,
    all_words: &mut Vec<&str>,
) -> bool {
    let Some((idx, consumed)) =
        find_filter_prefix_consumed(all_words.as_slice(), parse_not_all_colors_words)
    else {
        return false;
    };
    filter.all_colors = Some(false);
    crate::word_claims::claim_drained(all_words.drain(idx..idx + consumed));
    true
}

fn parse_phrase_choice_len(words: &[&str], phrases: &[&[&str]]) -> Option<usize> {
    phrases
        .iter()
        .find(|phrase| words_start_with_phrase(words, phrase))
        .map(|phrase| phrase.len())
}

pub(super) fn parse_not_exactly_two_colors_words(words: &[&str]) -> Option<usize> {
    parse_phrase_choice_len(words, NOT_EXACTLY_TWO_COLORS_WITH_THAT_PREFIXES)
        .or_else(|| parse_phrase_choice_len(words, NOT_EXACTLY_TWO_COLORS_PREFIXES))
}

pub(super) fn parse_exactly_two_colors_words(words: &[&str]) -> Option<usize> {
    parse_phrase_choice_len(words, EXACTLY_TWO_COLORS_WITH_THAT_PREFIXES)
        .or_else(|| parse_phrase_choice_len(words, EXACTLY_TWO_COLORS_PREFIXES))
}

pub(super) fn try_apply_not_exactly_two_colors_clause(
    filter: &mut ObjectFilter,
    all_words: &mut Vec<&str>,
) -> bool {
    let Some((idx, consumed)) =
        find_filter_prefix_consumed(all_words.as_slice(), parse_not_exactly_two_colors_words)
    else {
        return false;
    };
    filter.exactly_two_colors = Some(false);
    crate::word_claims::claim_drained(all_words.drain(idx..idx + consumed));
    true
}

pub(super) fn try_apply_exactly_two_colors_clause(
    filter: &mut ObjectFilter,
    all_words: &mut Vec<&str>,
) -> bool {
    let Some((idx, consumed)) =
        find_filter_prefix_consumed(all_words.as_slice(), parse_exactly_two_colors_words)
    else {
        return false;
    };
    filter.exactly_two_colors = Some(true);
    crate::word_claims::claim_drained(all_words.drain(idx..idx + consumed));
    true
}

fn source_counter_tail_consumed(words: &[&str]) -> Option<usize> {
    if words.first() == Some(&"on")
        && words.get(1..3).is_some_and(|reference| this_source_surface_for_words(reference).is_some())
    {
        Some(3)
    } else if words_start_with_phrase(words, ON_IT_TAIL) {
        Some(ON_IT_TAIL.len())
    } else {
        None
    }
}

fn comparison_from_mana_value_counter_operator(
    operator: crate::effect::ValueComparisonOperator,
    counter_type: crate::object::CounterType,
) -> crate::filter::Comparison {
    let value = Box::new(crate::effect::Value::CountersOnSource(counter_type));
    match operator {
        crate::effect::ValueComparisonOperator::Equal => {
            crate::filter::Comparison::EqualExpr(value)
        }
        crate::effect::ValueComparisonOperator::NotEqual => {
            crate::filter::Comparison::NotEqualExpr(value)
        }
        crate::effect::ValueComparisonOperator::LessThan => {
            crate::filter::Comparison::LessThanExpr(value)
        }
        crate::effect::ValueComparisonOperator::LessThanOrEqual => {
            crate::filter::Comparison::LessThanOrEqualExpr(value)
        }
        crate::effect::ValueComparisonOperator::GreaterThan => {
            crate::filter::Comparison::GreaterThanExpr(value)
        }
        crate::effect::ValueComparisonOperator::GreaterThanOrEqual => {
            crate::filter::Comparison::GreaterThanOrEqualExpr(value)
        }
    }
}

pub(super) fn parse_mana_value_counters_on_source_words(
    words: &[&str],
) -> Option<(
    crate::filter::Comparison,
    Option<crate::object::CounterType>,
    usize,
)> {
    if !words_start_with_phrase(words, MANA_VALUE_COUNTERS_ON_SOURCE_PREFIX) {
        return None;
    }
    let after_axis = &words[MANA_VALUE_COUNTERS_ON_SOURCE_PREFIX.len()..];
    let (operator, operator_len) = if words_start_with_phrase(after_axis, MANA_VALUE_LTE_WORDS) {
        (
            crate::effect::ValueComparisonOperator::LessThanOrEqual,
            MANA_VALUE_LTE_WORDS.len(),
        )
    } else if words_start_with_phrase(after_axis, MANA_VALUE_GTE_WORDS) {
        (
            crate::effect::ValueComparisonOperator::GreaterThanOrEqual,
            MANA_VALUE_GTE_WORDS.len(),
        )
    } else if words_start_with_phrase(after_axis, MANA_VALUE_EQUAL_WORDS) {
        (
            crate::effect::ValueComparisonOperator::Equal,
            MANA_VALUE_EQUAL_WORDS.len(),
        )
    } else if words_start_with_phrase(after_axis, MANA_VALUE_LT_WORDS) {
        (
            crate::effect::ValueComparisonOperator::LessThan,
            MANA_VALUE_LT_WORDS.len(),
        )
    } else if words_start_with_phrase(after_axis, MANA_VALUE_GT_WORDS) {
        (
            crate::effect::ValueComparisonOperator::GreaterThan,
            MANA_VALUE_GT_WORDS.len(),
        )
    } else {
        return None;
    };
    let mut after_operator = &after_axis[operator_len..];
    let mut optional_article_len = 0usize;
    if after_operator.first().copied() == Some("the") {
        after_operator = &after_operator[1..];
        optional_article_len = 1;
    }
    if !words_start_with_phrase(after_operator, NUMBER_OF_WORDS) {
        return None;
    }
    let counter_idx = NUMBER_OF_WORDS.len();
    let counter_type = parse_counter_type_word(after_operator.get(counter_idx)?)?;
    if !after_operator
        .get(counter_idx + 1)
        .is_some_and(|word| word_is_any(word, COUNTER_OR_COUNTERS_WORDS))
    {
        return None;
    }
    let tail = &after_operator[counter_idx + 2..];
    let tail_len = source_counter_tail_consumed(tail)?;
    let consumed = MANA_VALUE_COUNTERS_ON_SOURCE_PREFIX.len()
        + operator_len
        + optional_article_len
        + NUMBER_OF_WORDS.len()
        + 2
        + tail_len;
    let equality_counter_type =
        (operator == crate::effect::ValueComparisonOperator::Equal).then_some(counter_type);
    Some((
        comparison_from_mana_value_counter_operator(operator, counter_type),
        equality_counter_type,
        consumed,
    ))
}

pub(super) fn try_apply_mana_value_counters_on_source_clause(
    filter: &mut ObjectFilter,
    all_words: &mut Vec<&str>,
    segment_tokens: &mut Vec<OwnedLexToken>,
) -> bool {
    let Some((idx, (comparison, equality_counter_type, consumed))) =
        all_words.iter().enumerate().find_map(|(idx, _)| {
            parse_mana_value_counters_on_source_words(&all_words[idx..])
                .map(|matched| (idx, matched))
        })
    else {
        return false;
    };
    if let Some(counter_type) = equality_counter_type {
        filter.mana_value_eq_counters_on_source = Some(counter_type);
    } else {
        filter.mana_value = Some(comparison);
    }
    crate::word_claims::claim_drained(all_words.drain(idx..idx + consumed));

    let segment_words_view = GrammarFilterNormalizedWords::new(segment_tokens.as_slice());
    let segment_words = segment_words_view.to_word_refs();
    let segment_match = find_mana_value_counter_phrase_bounds(&segment_words);
    if let Some((start_word_idx, end_word_idx)) = segment_match
        && let Some(token_range) =
            segment_words_view.token_span_for_words(start_word_idx, end_word_idx)
        && token_range.start < token_range.end
        && token_range.end <= segment_tokens.len()
    {
        crate::word_claims::claim_drained(segment_tokens.drain(token_range));
    }

    true
}

pub(super) fn try_apply_attached_exclusion_phrases(
    filter: &mut ObjectFilter,
    all_words: &mut Vec<&str>,
) {
    let mut idx = 0usize;
    while idx + 2 < all_words.len() {
        if !words_start_with_phrase(&all_words[idx..], OTHER_THAN_PREFIX) {
            idx += 1;
            continue;
        }

        let Some(tag) = (match all_words.get(idx + 2).copied() {
            Some("enchanted") => Some(crate::tag::CompilerReferenceTag::Enchanted.bind()),
            Some("equipped") => Some(crate::tag::CompilerReferenceTag::Equipped.bind()),
            _ => None,
        }) else {
            idx += 1;
            continue;
        };

        let mut drain_end = idx + 3;
        if all_words
            .get(drain_end)
            .is_some_and(|word| is_demonstrative_object_head(word))
        {
            drain_end += 1;
        }
        filter.tagged_constraints.push(TaggedObjectConstraint {
            tag: tag.key.clone(),
            relation: TaggedOpbjectRelation::IsNotTaggedObject,
        });
        crate::word_claims::claim_drained(all_words.drain(idx..drain_end));
    }
}

pub(super) fn strip_object_filter_leading_prefixes(all_words: &mut Vec<&str>) {
    while words_start_with_phrase(all_words.as_slice(), ONE_OF_PREFIX) {
        crate::word_claims::claim_drained(all_words.drain(0..ONE_OF_PREFIX.len()));
    }
    while words_start_with_phrase(all_words.as_slice(), DIFFERENT_ONE_OF_PREFIX) {
        crate::word_claims::claim_drained(all_words.drain(0..DIFFERENT_ONE_OF_PREFIX.len()));
    }
    while all_words
        .first()
        .is_some_and(|word| word_is_any(word, OF_OR_FROM_WORDS))
    {
        crate::word_claims::claim_drained([all_words.remove(0)]);
    }
}

pub(super) fn parse_spell_filter_power_or_toughness_words(words: &[&str]) -> Option<usize> {
    words_start_with_phrase(words, POWER_OR_TOUGHNESS_PREFIX)
        .then_some(POWER_OR_TOUGHNESS_PREFIX.len())
}

pub(super) fn apply_spell_filter_word_atoms(filter: &mut ObjectFilter, words: &[&str]) {
    if [
        &["with", "x", "in", "its", "mana", "cost"][..],
        &["with", "x", "in", "their", "mana", "cost"],
        &["with", "x", "in", "their", "mana", "costs"],
        &["mana", "cost", "that", "contains", "x"],
    ]
    .iter()
    .any(|phrase| find_any_phrase_start(words, &[*phrase]).is_some())
    {
        filter.has_x_in_cost = true;
    }
    if let Some(kicked) = words
        .iter()
        .find(|word| matches!(**word, crate::keyword_forms::KICKED | "kick"))
    {
        crate::word_claims::claim_word(kicked);
        filter.ability_markers.push(crate::keyword_forms::KICKED.to_string());
    }
    let mut idx = 0usize;
    while idx < words.len() {
        if let Some((kind, consumed)) = parse_alternative_cast_words(&words[idx..]) {
            filter.alternative_cast = Some(kind);
            idx += consumed;
            continue;
        }

        let word = words[idx];
        // "instant or sorcery", "Cleric, Rogue, Warrior, or Wizard": a
        // connective between two type atoms is the union the collected
        // type lists match (any listed type).
        if matches!(word, "or" | "and/or")
            && idx > 0
            && let Some(next) = words.get(idx + 1)
        {
            // Only like with like: card types and subtypes are separate
            // lists, so a mixed pair would not be one union.
            let prev = words[idx - 1];
            let both_card_types = parse_card_type(prev).is_some() && parse_card_type(next).is_some();
            let both_subtypes =
                parse_subtype_flexible(prev).is_some() && parse_subtype_flexible(next).is_some();
            // "red or green creature spell": the color list collects into
            // `colors`, which matches any listed color.
            let both_colors = crate::util::parse_color(prev).is_some()
                && crate::util::parse_color(next).is_some();
            if both_card_types || both_subtypes || both_colors {
                crate::word_claims::claim_word(word);
            }
        }
        // "instant and/or sorcery": the lexer splits "and/or" into two word
        // pieces; between two like atoms they are the same union.
        if word == "and"
            && idx > 0
            && words.get(idx + 1) == Some(&"or")
            && let Some(next) = words.get(idx + 2)
        {
            let prev = words[idx - 1];
            let like = (parse_card_type(prev).is_some() && parse_card_type(next).is_some())
                || (parse_subtype_flexible(prev).is_some() && parse_subtype_flexible(next).is_some())
                || (crate::util::parse_color(prev).is_some() && crate::util::parse_color(next).is_some());
            if like {
                crate::word_claims::claim_words(&words[idx..idx + 2]);
            }
        }
        // The multi-word "Time Lord" creature type is one subtype atom.
        if words.get(idx..idx + 2) == Some(&["time", "lord"][..]) {
            crate::word_claims::claim_words(&words[idx..idx + 2]);
            push_unique_filter_value(&mut filter.subtypes, Subtype::TimeLord);
            idx += 2;
            continue;
        }
        // The two-word "sea monster" batch names five creature types.
        if matches!(words.get(idx..idx + 2), Some(&["sea", "monster" | "monsters"])) {
            crate::word_claims::claim_words(&words[idx..idx + 2]);
            crate::util::push_sea_monster_subtypes(&mut filter.subtypes);
            idx += 2;
            continue;
        }
        // Spell subtypes that double as English nouns ("Omen", "Chorus") are
        // rejected by the rules-text subtype classifier; directly before
        // "spell(s)" they can only be the spell type ("cast a Dragon spell or
        // an Omen spell", Maelstrom of the Spirit Dragon).
        if matches!(words.get(idx + 1).copied(), Some("spell" | "spells"))
            && let Some(subtype) = match word {
                "omen" => Some(Subtype::Omen),
                "chorus" => Some(Subtype::Chorus),
                _ => None,
            }
        {
            crate::word_claims::claim_word(word);
            push_unique_filter_value(&mut filter.subtypes, subtype);
            idx += 1;
            continue;
        }
        // `permanent` is an aggregate spell characteristic rather than a
        // literal card type. Preserve its complete executable domain before
        // applying trailing relative qualifiers such as `that have an
        // Adventure`; otherwise the qualifier survives while the permanent
        // restriction is silently discarded.
        if matches!(word, "permanent" | "permanents") {
            crate::word_claims::claim_word(word);
            for card_type in [
                CardType::Artifact,
                CardType::Creature,
                CardType::Enchantment,
                CardType::Land,
                CardType::Planeswalker,
                CardType::Battle,
            ] {
                push_unique_filter_value(&mut filter.card_types, card_type);
            }
            idx += 1;
            continue;
        }
        if word == "non"
            && let Some(subtype) = words.get(idx + 1).copied().and_then(parse_subtype_flexible)
        {
            crate::word_claims::claim_word(word);
            push_unique_filter_value(&mut filter.excluded_subtypes, subtype);
            idx += 2;
            continue;
        }
        if word == "with"
            && let Some((constraint, consumed)) =
                parse_filter_keyword_constraint_words(&words[idx + 1..])
        {
            apply_filter_keyword_constraint(filter, constraint, false);
            idx += consumed + 1;
            continue;
        }
        if let Some((face_down, consumed)) = parse_filter_face_state_words(&words[idx..]) {
            filter.face_down = Some(face_down);
            idx += consumed;
            continue;
        }
        if let Some(card_type) = parse_card_type(word) {
            push_unique_filter_value(&mut filter.card_types, card_type);
        }
        if let Some(card_type) = parse_non_type(word) {
            push_unique_filter_value(&mut filter.excluded_card_types, card_type);
        }
        if let Some(supertype) = parse_supertype_word(word) {
            push_unique_filter_value(&mut filter.supertypes, supertype);
        }
        if let Some(subtype) = word.strip_prefix("non-").and_then(parse_subtype_flexible) {
            push_unique_filter_value(&mut filter.excluded_subtypes, subtype);
        } else if let Some(subtype) = parse_subtype_flexible(word) {
            push_unique_filter_value(&mut filter.subtypes, subtype);
        }
        // The head noun of a spell filter: this reading is the spell domain.
        if matches!(word, "spell" | "spells") {
            crate::word_claims::claim_word(word);
        }
        // "spells you cast this turn that are black and/or red" (Rowan, Scion
        // of War), "each spell you cast that's a Demon" (Ancient Cellarspawn):
        // a relative copula before a color or type atom only says the spell
        // has the characteristics this loop collects.
        let copula_len = match (word, words.get(idx + 1).copied()) {
            ("that", Some("are" | "is")) => 2,
            ("thats" | "that's", _) => 1,
            _ => 0,
        };
        if copula_len > 0
            && words.get(idx + copula_len).is_some_and(|next| {
                parse_color(next).is_some()
                    || parse_card_type(next).is_some()
                    || parse_subtype_flexible(next).is_some()
            })
        {
            crate::word_claims::claim_words(&words[idx..idx + copula_len]);
        }
        if word == COLORLESS_WORD {
            crate::word_claims::claim_word(word);
            filter.colorless = true;
        }
        if word == MULTICOLORED_WORD {
            crate::word_claims::claim_word(word);
            filter.multicolored = true;
        }
        // "Commander spells you cast cost {1} less" (Myth Unbound, rewritten
        // from "Your commander costs ..."). The cost-modifier line hands
        // over the subject without its "spells" head noun, so a lone
        // "commander" subject is the same commander-spell qualifier ("with
        // your commander" relations never reach here as a one-word subject).
        if matches!(word, "commander" | "commanders")
            && match words.get(idx + 1) {
                Some(next) => matches!(*next, "spell" | "spells"),
                None => words.len() == 1,
            }
        {
            crate::word_claims::claim_word(word);
            filter.is_commander = true;
        }
        // "Historic spells you cast cost {1} less" (Jhoira's Familiar,
        // CR 700.6) and "monocolored spells".
        match word {
            "historic" => filter.historic = true,
            "nonhistoric" => filter.nonhistoric = true,
            "monocolored" => filter.monocolored = true,
            _ => {}
        }
        // The spell noun this filter describes, and its plain qualifiers.
        if matches!(word, "historic" | "nonhistoric" | "monocolored" | "spell" | "spells") {
            crate::word_claims::claim_word(word);
        }
        if let Some(color) = parse_color(word) {
            let existing = filter.colors.unwrap_or_default();
            filter.colors = Some(existing.union(color));
        }
        idx += 1;
    }
}

pub(super) fn apply_spell_filter_chosen_type_reference(filter: &mut ObjectFilter, words: &[&str]) {
    let has_phrase = |phrase: &[&str]| {
        let Some(start) = crate::word_primitives::parse_sequence_start(words, phrase) else {
            return false;
        };
        // "spells of the chosen type": the preposition attaches the choice.
        if start >= 2 && words[start - 2] == "of" && words[start - 1] == "the" {
            crate::word_claims::claim_words(&words[start - 2..start]);
        } else if start >= 1 && words[start - 1] == "of" {
            // The article may already be stripped from these words.
            crate::word_claims::claim_words(&words[start - 1..start]);
        }
        true
    };

    if has_phrase(&["chosen", "card", "type"]) {
        filter.chosen_card_type = true;
    }
    if has_phrase(&["chosen", "creature", "type"])
        || has_phrase(&["chosen", "type"])
        || has_phrase(&["that", "type"])
    {
        // The generic "chosen type" surface is intentionally represented by
        // this predicate: runtime matching first consults the source's chosen
        // creature type and then falls back to its chosen card type. That is
        // what lets one spell-filter shape serve both Herald's Horn-style
        // creature choices and Cloud Key-style card-type choices.
        filter.chosen_creature_type = true;
    }
}

pub(super) fn apply_spell_filter_comparisons(
    filter: &mut ObjectFilter,
    words: &[&str],
    clause_words: &[&str],
) {
    let mut cmp_idx = 0usize;
    while cmp_idx < words.len() {
        let Some((axis, axis_word_count)) =
            parse_spell_filter_comparison_axis_words(&words[cmp_idx..])
        else {
            cmp_idx += 1;
            continue;
        };

        let value_tokens = if cmp_idx + axis_word_count < words.len() {
            &words[cmp_idx + axis_word_count..]
        } else {
            &[]
        };
        let parsed = crate::grammar::primitives::probe_shape(parse_filter_comparison_tokens(
            axis.as_str(),
            value_tokens,
            clause_words,
        ))
        .flatten();
        let Some((cmp, consumed)) = parsed else {
            cmp_idx += 1;
            continue;
        };

        axis.assign(filter, cmp);
        cmp_idx += axis_word_count + consumed;
    }
}

pub(super) fn build_spell_filter_power_or_toughness_disjunction(
    filter: &ObjectFilter,
    words: &[&str],
    clause_words: &[&str],
) -> Option<ObjectFilter> {
    for idx in 0..words.len() {
        let Some(consumed) = parse_spell_filter_power_or_toughness_words(&words[idx..]) else {
            continue;
        };
        let value_tokens = if idx + consumed < words.len() {
            &words[idx + consumed..]
        } else {
            &[]
        };
        let Some((cmp, _)) = crate::grammar::primitives::probe_shape(
            parse_filter_comparison_tokens("power", value_tokens, clause_words),
        )
        .flatten() else {
            continue;
        };

        let mut base = filter.clone();
        base.any_of.clear();
        base.power = None;
        base.toughness = None;

        let mut power_branch = base.clone();
        power_branch.power = Some(cmp.clone());

        let mut toughness_branch = base;
        toughness_branch.toughness = Some(cmp);

        let mut disjunction = ObjectFilter::default();
        disjunction.any_of = vec![power_branch, toughness_branch];
        return Some(disjunction);
    }

    None
}

pub(crate) fn parse_source_number_spell_axes(words: &[&str]) -> Option<ObjectFilter> {
    let mut filter = ObjectFilter::default();
    if let Some(start) = words.word_windows(3).position(|window| crate::word_primitives::equals(&window, &["with", "mana", "value"])) {
        let suffix = words[start..].iter().copied().filter(|word| !matches!(*word, "," | "the")).collect::<Vec<_>>();
        if crate::word_primitives::equals(&suffix, &["with", "mana", "value", "power", "or", "toughness", "equal", "to", "chosen", "number"]) {
            apply_spell_filter_word_atoms(&mut filter, &words[..start]);
            let comparison = crate::filter::Comparison::EqualExpr(Box::new(
                crate::effect::Value::SourceChosenNumber { if_unset: None, pair: None },
            ));
            let mut mana_value = ObjectFilter::default(); mana_value.mana_value = Some(comparison.clone());
            let mut power = ObjectFilter::default(); power.power = Some(comparison.clone());
            let mut toughness = ObjectFilter::default(); toughness.toughness = Some(comparison);
            filter.any_of = vec![mana_value, power, toughness];
            return Some(filter);
        }
    }
    None
}

pub(super) fn parse_spell_filter_from_words(words: &[&str]) -> ObjectFilter {
    if let Some(filter) = parse_source_number_spell_axes(words) { return filter; }
    let mut filter = ObjectFilter::default();
    // "Other Dragon spells" excludes the ability's source. A later
    // "other than your hand" instead belongs to the cast-origin qualifier.
    filter.other = matches!(words.first(), Some(&"other" | &"another"));
    if filter.other {
        crate::word_claims::claim_word(words[0]);
    }

    apply_spell_filter_word_atoms(&mut filter, words);
    apply_spell_filter_chosen_type_reference(&mut filter, words);
    apply_spell_filter_comparisons(&mut filter, words, words);
    apply_spell_filter_power_toughness_relation(&mut filter, words);
    apply_spell_filter_tagged_relations(&mut filter, words);
    apply_spell_filter_source_creature_type_relation(&mut filter, words);
    apply_spell_filter_parity_phrases(words, &mut filter);
    apply_spell_filter_cast_origin_tail(&mut filter, words);
    apply_spell_filter_exact_color_count(&mut filter, words);
    // "artifact creature spell" (Võx, Child of the Collective): adjacent card
    // types with no connective between them name one spell with every type,
    // unlike the "instant or sorcery" list union.
    // These words carry no commas, so any list connective at all ("instant,
    // sorcery, Demon, and Spirit spells", Séance Board) marks a list.
    let has_list_connective = words
        .iter()
        .any(|word| matches!(*word, "and" | "or" | "and/or" | "nor"));
    if filter.card_types.len() > 1 && filter.all_card_types.is_empty() && !has_list_connective {
        let positions = words
            .iter()
            .enumerate()
            .filter(|(_, word)| parse_card_type(word).is_some())
            .map(|(index, _)| index)
            .collect::<Vec<_>>();
        if positions.len() == filter.card_types.len()
            && positions.windows(2).all(|pair| pair[1] == pair[0] + 1)
        {
            filter.all_card_types = std::mem::take(&mut filter.card_types);
        }
    }
    // "instant, sorcery, Demon, and Spirit spells" (Séance Board): a serial
    // list whose every item is one type or subtype word, with a single item
    // after its connective, names each item as its own alternative. "Elf or
    // Warrior creature spells" instead ends in a modified head noun.
    if !filter.card_types.is_empty() && !filter.subtypes.is_empty() {
        let is_atom =
            |word: &str| parse_card_type(word).is_some() || parse_subtype_flexible(word).is_some();
        let head = words
            .iter()
            .position(|word| matches!(*word, "spell" | "spells"))
            .unwrap_or(words.len());
        let list = &words[..head];
        let connectives = list
            .iter()
            .enumerate()
            .filter(|(_, word)| matches!(**word, "and" | "or" | "and/or"))
            .map(|(index, _)| index)
            .collect::<Vec<_>>();
        if let [connective] = connectives.as_slice()
            && *connective >= 2
            && list.len() == connective + 2
            && list
                .iter()
                .enumerate()
                .all(|(index, word)| index == *connective || is_atom(word))
        {
            filter.type_or_subtype_union = true;
        }
    }

    build_spell_filter_power_or_toughness_disjunction(&filter, words, words).unwrap_or(filter)
}

/// "spells with exactly three colors" (Meeting of the Five's mana
/// restriction): an exact color count on the spell.
fn apply_spell_filter_exact_color_count(filter: &mut ObjectFilter, words: &[&str]) {
    let Some(index) = words.iter().position(|word| *word == "exactly") else {
        return;
    };
    if index == 0 || !matches!(words[index - 1], "with" | "of" | "thats" | "that's") {
        return;
    }
    let Some((count, used)) = parse_color_count_number_words(&words[index + 1..]) else {
        return;
    };
    if !words
        .get(index + 1 + used)
        .is_some_and(|word| matches!(*word, "color" | "colors"))
    {
        return;
    }
    crate::word_claims::claim_word(words[index]);
    crate::word_claims::claim_word(words[index + 1 + used]);
    if count == 2 {
        filter.exactly_two_colors = Some(true);
    } else if let Ok(count) = i32::try_from(count) {
        filter.color_count = Some(crate::filter::Comparison::Equal(count));
    }
}

#[cfg(test)]
#[test]
fn spell_filter_retains_leading_other_without_confusing_origin_exclusions() {
    assert!(parse_spell_filter_from_words(&["other", "dragon"]).other);
    assert!(!parse_spell_filter_from_words(&[
        "creature", "spells", "cast", "from", "anywhere", "other", "than", "your", "hand",
    ]).other);
}

/// "creature spell with toughness greater than its power" (Doran, Besieged
/// by Time) compares the spell's own two stats. The scalar comparison pass
/// reads the pronoun operand as a back-reference (or rejects "their"), so the
/// relational phrase owns the axis instead.
fn apply_spell_filter_power_toughness_relation(filter: &mut ObjectFilter, words: &[&str]) {
    use crate::filter::PowerToughnessRelation;
    let relation = [
        (["toughness", "greater", "than", "power"], PowerToughnessRelation::ToughnessGreaterThanPower),
        (["power", "less", "than", "toughness"], PowerToughnessRelation::ToughnessGreaterThanPower),
        (["power", "greater", "than", "toughness"], PowerToughnessRelation::PowerGreaterThanToughness),
        (["toughness", "less", "than", "power"], PowerToughnessRelation::PowerGreaterThanToughness),
    ]
    .into_iter()
    .find_map(|([axis, cmp, than, other], relation)| {
        words
            .word_windows(5)
            .any(|window| {
                window[0] == axis
                    && window[1] == cmp
                    && window[2] == than
                    && matches!(window[3], "its" | "their")
                    && window[4] == other
            })
            .then_some((axis, relation))
    });
    let Some((axis, relation)) = relation else {
        return;
    };
    filter.power_toughness_relation = Some(relation);
    if axis == "toughness" {
        filter.toughness = None;
    } else {
        filter.power = None;
    }
}

/// A terminal "cast from <zone> [or [from] <zone>]" constrains the
/// spell's origin, rather than a nested card mentioned elsewhere in the filter.
fn apply_spell_filter_cast_origin_tail(filter: &mut ObjectFilter, words: &[&str]) {
    let start = if let Some(start) = words.word_windows(2).rposition(|pair| crate::word_primitives::equals(&pair, &["cast", "from"])) {
        start + 2
    } else if words.first() == Some(&"from") {
        // Cost-modifier grammar extracts the caster phrase separately.
        1
    } else {
        return;
    };
    let mut rest = &words[start..];
    let mut origins = Vec::new();
    loop {
        let Some((word, tail)) = rest.split_first() else {
            return;
        };
        let zone = match *word {
            "graveyard" | "graveyards" => Zone::Graveyard,
            "exile" => Zone::Exile,
            "hand" | "hands" => Zone::Hand,
            "library" | "libraries" => Zone::Library,
            "command" if tail.first() == Some(&"zone") => Zone::Command,
            _ => return,
        };
        origins.push(zone);
        rest = if zone == Zone::Command {
            &tail[1..]
        } else {
            tail
        };
        if rest.is_empty() {
            break;
        }
        if rest.first() != Some(&"or") {
            return;
        }
        rest = &rest[1..];
        if rest.first() == Some(&"from") {
            rest = &rest[1..];
        }
    }
    // "from <zone> [or [from] <zone>]...": the whole origin tail was read.
    crate::word_claims::claim_words(&words[start - 1..]);
    if origins.len() == 1 {
        filter.zone = Some(origins[0]);
        filter.stack_kind = Some(crate::filter::StackObjectKind::Spell);
    } else {
        // Preserve an existing disjunction as a nested constraint in every
        // origin branch instead of flattening two independent OR conditions.
        let inner = std::mem::take(&mut filter.any_of);
        filter.any_of = origins
            .into_iter()
            .map(|zone| {
                let mut origin = ObjectFilter::spell().in_zone(zone);
                origin.any_of = inner.clone();
                origin
            })
            .collect();
    }
}

/// The word span of "[that] share(s) <type> with <reference>", read as one
/// contiguous relation: `types` names the shared characteristic, `references`
/// what it is shared with.
fn spell_filter_share_relation_span(
    words: &[&str],
    types: &[&[&str]],
    references: &[&[&str]],
) -> Option<std::ops::Range<usize>> {
    (0..words.len()).find_map(|share| {
        if !SHARE_WORDS.contains(&words[share]) {
            return None;
        }
        let after_share = &words[share + 1..];
        let type_len = types.iter().find(|phrase| after_share.starts_with(phrase))?.len();
        let after_type = &after_share[type_len..];
        let reference_len =
            references.iter().find(|phrase| after_type.starts_with(phrase))?.len();
        let start = if share > 0 && words[share - 1] == "that" { share - 1 } else { share };
        Some(start..share + 1 + type_len + reference_len)
    })
}

/// "creature spells you cast that share a creature type with this creature"
/// (Mistform Warchief).
fn apply_spell_filter_source_creature_type_relation(filter: &mut ObjectFilter, words: &[&str]) {
    let Some(span) = spell_filter_share_relation_span(
        words,
        CREATURE_TYPE_PHRASES,
        &[&["with", "this", "creature"], &["with", "this", "permanent"]],
    ) else {
        return;
    };
    crate::word_claims::claim_words(&words[span]);
    filter.shares_creature_type_with_source = true;
}

/// "spells you cast that share a card type with the exiled card" (Semblance
/// Anvil).
fn apply_spell_filter_tagged_relations(filter: &mut ObjectFilter, words: &[&str]) {
    let Some(span) =
        spell_filter_share_relation_span(words, SHARED_CARD_TYPE_PHRASES, EXILED_CARD_REFERENCE_PHRASES)
    else {
        return;
    };
    crate::word_claims::claim_words(&words[span]);
    filter.tagged_constraints.push(TaggedObjectConstraint {
        tag: (crate::tag::CompilerReferenceTag::SourceExiled.bind()).into(),
        relation: shared_type_relation(words),
    });
}

pub(super) fn parse_with_no_abilities_words(words: &[&str]) -> Option<usize> {
    (words.len() >= 2 && words[0] == NO_WORD && word_is_any(words[1], ABILITY_OR_ABILITIES_WORDS))
        .then_some(2)
}

/// The "with ..." constraints a filter tail can carry, each applied by one
/// reader that reports the words it consumed. The tail is one constraint,
/// so the table is a lookup over exclusive shapes, not a ranking.
const WITH_CLAUSE_APPLIERS: &[fn(&mut ObjectFilter, &[&str]) -> Option<usize>] = &[
    apply_with_sticker,
    apply_with_no_abilities,
    apply_with_without_counter,
    apply_with_alternative_cast,
    apply_with_with_counter,
    apply_with_keyword_constraint,
    apply_with_greater_source_stat,
    apply_with_triggering_spell_mana_value,
];

/// "all permanents with that spell's mana value" (Celestial Kirin): the
/// mana value of the spell that triggered the ability.
fn apply_with_triggering_spell_mana_value(
    filter: &mut ObjectFilter,
    words: &[&str],
) -> Option<usize> {
    let [that, spell, mana, value, ..] = words else {
        return None;
    };
    if *that != "that"
        || !matches!(*spell, "spell's" | "spells")
        || *mana != "mana"
        || *value != "value"
        || filter.mana_value.is_some()
    {
        return None;
    }
    filter.tagged_constraints.push(TaggedObjectConstraint {
        tag: (crate::tag::CompilerReferenceTag::Triggering.bind()).into(),
        relation: TaggedOpbjectRelation::SameManaValueAsTagged,
    });
    Some(4)
}

/// "creatures with greater power" (Locke, Éowyn): greater than the source
/// object's own power or toughness.
/// "with greater power than this creature" names the source itself, and
/// "with greater power than it" its antecedent (bound by reference
/// resolution, the source in a static ability's condition).
fn apply_with_greater_source_stat(filter: &mut ObjectFilter, words: &[&str]) -> Option<usize> {
    let [greater, stat, rest @ ..] = words else {
        return None;
    };
    if *greater != "greater" {
        return None;
    }
    let antecedent = || {
        Box::new(crate::ChooseSpec::Tagged(
            (crate::tag::CompilerReferenceTag::It.bind()).into(),
        ))
    };
    let (power, toughness, used) = match rest {
        ["than", "this", "creature" | "permanent", ..] => {
            (crate::effect::Value::SourcePower, crate::effect::Value::SourceToughness, 5)
        }
        ["than", "it", ..] => (
            crate::effect::Value::PowerOf(antecedent()),
            crate::effect::Value::ToughnessOf(antecedent()),
            4,
        ),
        [next, ..] if matches!(*next, "than" | "or" | "and" | "also") => return None,
        _ => (crate::effect::Value::SourcePower, crate::effect::Value::SourceToughness, 2),
    };
    match *stat {
        "power" if filter.power.is_none() => {
            filter.power = Some(crate::filter::Comparison::GreaterThanExpr(Box::new(power)));
        }
        "toughness" if filter.toughness.is_none() => {
            filter.toughness = Some(crate::filter::Comparison::GreaterThanExpr(Box::new(toughness)));
        }
        _ => return None,
    }
    Some(used)
}

pub(super) fn try_apply_with_clause_tail(
    filter: &mut ObjectFilter,
    words: &[&str],
) -> Option<usize> {
    WITH_CLAUSE_APPLIERS
        .iter()
        .find_map(|apply| apply(filter, words))
}

pub(super) fn try_apply_without_clause_tail(
    filter: &mut ObjectFilter,
    words: &[&str],
) -> Option<usize> {
    // "without flying or reach": the object has none of the listed keywords.
    if let Some((constraints, _connective, consumed)) =
        parse_filter_keyword_constraint_list_words(words)
        && constraints.len() > 1
    {
        for constraint in constraints {
            apply_filter_keyword_constraint(filter, constraint, true);
        }
        filter.set_without_keyword_list_surface(true);
        return Some(consumed);
    }
    if let Some((constraint, consumed)) = parse_filter_keyword_constraint_words(words) {
        apply_filter_keyword_constraint(filter, constraint, true);
        return Some(consumed);
    }
    if let Some((counter_constraint, consumed)) = parse_filter_counter_constraint_words(words) {
        filter.without_counter = Some(counter_constraint);
        return Some(consumed);
    }

    None
}

pub(super) fn apply_spell_filter_parity_phrases(words: &[&str], filter: &mut ObjectFilter) {
    if find_any_phrase_start(words, ODD_MANA_VALUE_PHRASES).is_some() {
        filter.mana_value_parity = Some(crate::filter::ParityRequirement::Odd);
    }
    if find_any_phrase_start(words, EVEN_MANA_VALUE_PHRASES).is_some() {
        filter.mana_value_parity = Some(crate::filter::ParityRequirement::Even);
    }
    if find_phrase_start(words, ODD_POWER_PHRASE).is_some() {
        filter.power_parity = Some(crate::filter::ParityRequirement::Odd);
    }
    if find_phrase_start(words, EVEN_POWER_PHRASE).is_some() {
        filter.power_parity = Some(crate::filter::ParityRequirement::Even);
    }
}

pub(super) fn find_any_filter_phrase_start(words: &[&str], phrases: &[&[&str]]) -> Option<usize> {
    find_any_phrase_start(words, phrases)
}

pub(super) fn find_mana_value_counter_phrase_bounds(words: &[&str]) -> Option<(usize, usize)> {
    (0..words.len()).find_map(|idx| {
        let (_, _, consumed) = parse_mana_value_counters_on_source_words(&words[idx..])?;
        Some((idx, idx + consumed))
    })
}

pub(super) fn attacking_player_filter_from_words(
    words: &[&str],
    pronoun_player_filter: &PlayerFilter,
) -> Option<PlayerFilter> {
    if find_any_phrase_start(words, ATTACKING_THAT_PLAYER_PHRASES).is_some() {
        return Some(PlayerFilter::IteratedPlayer);
    }
    if find_any_phrase_start(words, ATTACKING_DEFENDING_PLAYER_PHRASES).is_some() {
        return Some(PlayerFilter::Defending);
    }
    if find_any_phrase_start(words, ATTACKING_TARGET_PLAYER_PHRASES).is_some() {
        return Some(PlayerFilter::target_player());
    }
    if find_any_phrase_start(words, ATTACKING_TARGET_OPPONENT_PHRASES).is_some() {
        return Some(PlayerFilter::target_opponent());
    }
    if find_any_phrase_start(words, ATTACKING_CHOSEN_PLAYER_PHRASES).is_some() {
        return Some(PlayerFilter::ChosenPlayer);
    }
    if find_phrase_start(words, ATTACKING_YOU_PHRASE).is_some() {
        return Some(PlayerFilter::You);
    }
    // "Creatures attacking enchanted player" (Curse of Hospitality): the
    // Curse's enchanted player, as in "creatures enchanted player controls".
    if find_phrase_start(words, ATTACKING_ENCHANTED_PLAYER_PHRASE).is_some() {
        return Some(PlayerFilter::TaggedPlayer("enchanted".into()));
    }
    if find_phrase_start(words, ATTACKING_THEM_PHRASE).is_some() {
        return Some(pronoun_player_filter.clone());
    }
    if find_any_phrase_start(words, ATTACKING_OPPONENT_PHRASES).is_some() {
        return Some(PlayerFilter::Opponent);
    }

    None
}

pub(super) struct ReferenceTagStageResult {
    pub(super) source_linked_exile_reference: bool,
    pub(super) early_return: bool,
}

/// Find a trailing "that hasn't been phased out with <this source>"
/// relation (Ferris Wheel), returning where "that" starts.
fn find_not_phased_out_with_source_phrase(words: &[&str]) -> Option<usize> {
    const HEADS: &[&[&str]] = &[
        &["that", "hasn't", "been", "phased", "out", "with"],
        &["that", "hasnt", "been", "phased", "out", "with"],
        &["that", "has", "not", "been", "phased", "out", "with"],
    ];
    (0..words.len()).find(|&idx| {
        HEADS.iter().any(|head| {
            words_start_with_phrase(&words[idx..], head)
                && idx + head.len() < words.len()
                && is_source_reference_words(&words[idx + head.len()..])
        })
    })
}

/// Find a trailing "crewed by <this source> this turn" relation.
fn find_crewed_by_source_this_turn_phrase(words: &[&str]) -> Option<usize> {
    const CREWED_BY: &[&str] = &["crewed", "by"];
    const THIS_TURN: &[&str] = &["this", "turn"];
    if !words.ends_with(THIS_TURN) {
        return None;
    }
    let reference_end = words.len() - THIS_TURN.len();
    (0..reference_end).find(|&idx| {
        words_start_with_phrase(&words[idx..], CREWED_BY)
            && idx + CREWED_BY.len() < reference_end
            && is_source_reference_words(&words[idx + CREWED_BY.len()..reference_end])
    })
}

/// Find a trailing "tapped this turn to pay for its abilities" relation.
fn find_tapped_to_pay_for_source_abilities_phrase(words: &[&str]) -> Option<usize> {
    const PHRASES: &[&[&str]] = &[
        &["tapped", "this", "turn", "to", "pay", "for", "its", "abilities"],
        &["tapped", "this", "turn", "to", "pay", "for", "its", "ability"],
    ];
    PHRASES.iter().find_map(|phrase| {
        words
            .ends_with(phrase)
            .then(|| words.len() - phrase.len())
    })
}

fn find_blocking_or_blocked_by_source_phrase(words: &[&str]) -> Option<usize> {
    words.iter().enumerate().find_map(|(idx, _)| {
        let len = crate::word_primitives::current_block_partner_relation_prefix_len(&words[idx..])?;
        crate::util::is_block_partner_source_words(&words[idx + len..]).then_some(idx)
    })
}

/// Find the directional combat relation in object phrases such as
/// "creature blocking it" and "creature blocking this creature".
///
/// `blocking` by itself only means that the candidate is blocking *some*
/// attacker.  The following source reference narrows it to the current
/// grammatical source.  Keep that direction separate from the existing
/// symmetric "blocking or blocked by" spelling: combining `blocking` with
/// `in_combat_with_source` represents exactly a blocker of the source.
fn find_blocking_source_phrase(words: &[&str]) -> Option<usize> {
    words.iter().enumerate().find_map(|(idx, word)| {
        if *word != "blocking" {
            return None;
        }
        let reference = &words[idx + 1..];
        (!reference.is_empty()
            && (crate::word_primitives::parse_sequence_complete(reference, &["it"])
                || is_source_reference_words(reference)))
        .then_some(idx)
    })
}

fn source_reference_prefix_surface(
    words: &[&str],
    segment_tokens: &[OwnedLexToken],
) -> Option<(usize, crate::target::SourceReferenceSurface)> {
    for prefix_len in (1..=words.len()).rev() {
        if prefix_len == 1 && words.len() > 1 {
            continue;
        }
        let prefix = &words[..prefix_len];
        let Some(surface) = source_reference_surface_for_words(prefix)
            .or_else(|| this_source_surface_for_words(prefix))
        else {
            continue;
        };
        // In object-filter grammar, a valid subtype noun outranks a coincident
        // short alias of the current source. This matters for names beginning
        // with a subtype (for example, "Time Lord Regeneration"): "target
        // Time Lord you control" and "a Time Lord creature card" describe a
        // typed object, not the named source. A complete longer source name is
        // unaffected because its prefix length is greater than the subtype.
        if super::reference_tag_stage::compound_filter_subtype_prefix_word_len(words)
            == Some(prefix_len)
        {
            continue;
        }
        if source_reference_prefix_is_unquoted(prefix, segment_tokens) {
            let surface = match surface {
                crate::target::SourceReferenceSurface::ThisPermanentType(_) => {
                    let token_len = super::reference_tag_stage::token_index_after_word_prefix(
                        segment_tokens,
                        prefix_len,
                    )?;
                    crate::target::SourceReferenceSurface::ThisPermanentType(
                        super::render_display_token_slice(&segment_tokens[..token_len])
                            .trim()
                            .to_string(),
                    )
                }
                surface => surface,
            };
            return Some((prefix_len, surface));
        }
    }
    None
}

fn source_reference_prefix_is_unquoted(
    prefix_words: &[&str],
    segment_tokens: &[OwnedLexToken],
) -> bool {
    if !segment_tokens.iter().any(OwnedLexToken::is_quote) {
        return true;
    }

    let mut outside_tokens = Vec::new();
    let mut inside_quotes = false;
    for token in segment_tokens {
        if token.is_quote() {
            inside_quotes = !inside_quotes;
            continue;
        }
        if !inside_quotes {
            outside_tokens.push(token.clone());
        }
    }

    let outside_view = GrammarFilterNormalizedWords::new(outside_tokens.as_slice());
    let outside_words = outside_view.to_word_refs();
    let outside_words = non_article_word_refs(&outside_words);
    outside_words
        .get(..prefix_words.len())
        .is_some_and(|head| head.iter().copied().eq(prefix_words.iter().copied()))
}

fn drain_source_reference_prefix_tokens(
    segment_tokens: &mut Vec<OwnedLexToken>,
    prefix_word_len: usize,
) {
    let segment_words_view = GrammarFilterNormalizedWords::new(segment_tokens.as_slice());
    let Some(end_token_idx) = segment_words_view.map_word_or_end_to_token_boundary(prefix_word_len)
    else {
        return;
    };
    crate::word_claims::claim_drained(segment_tokens.drain(..end_token_idx));
}

#[path = "naming_and_reference/naming_and_reference_reference.rs"]
mod naming_and_reference_reference_programs;
pub(super) use naming_and_reference_reference_programs::apply_reference_and_tag_stage;

fn apply_with_sticker(filter: &mut ObjectFilter, words: &[&str]) -> Option<usize> {
    if let Some((sticker, consumed)) = parse_sticker_filter_words(words) {
        filter.sticker = Some(sticker);
        return Some(consumed);
    }
    None
}

fn apply_with_no_abilities(filter: &mut ObjectFilter, words: &[&str]) -> Option<usize> {
    if words == ["abilities"] {
        filter.ability_markers.push("abilities".into());
        return Some(1);
    }
    if let Some(consumed) = parse_with_no_abilities_words(words) {
        filter.no_abilities = true;
        return Some(consumed);
    }
    None
}

fn apply_with_without_counter(filter: &mut ObjectFilter, words: &[&str]) -> Option<usize> {
    if words.first().is_some_and(|word| *word == NO_WORD)
        && let Some((counter_constraint, consumed)) =
            parse_filter_counter_constraint_words(&words[1..])
    {
        filter.without_counter = Some(counter_constraint);
        return Some(1 + consumed);
    }
    None
}

fn apply_with_alternative_cast(filter: &mut ObjectFilter, words: &[&str]) -> Option<usize> {
    if let Some((kind, consumed)) = parse_alternative_cast_words(words) {
        filter.alternative_cast = Some(kind);
        return Some(consumed);
    }
    None
}

fn apply_with_with_counter(filter: &mut ObjectFilter, words: &[&str]) -> Option<usize> {
    if let Some((counter_constraint, consumed)) = parse_filter_counter_constraint_words(words) {
        filter.with_counter = Some(counter_constraint);
        return Some(consumed);
    }
    None
}

fn apply_with_keyword_constraint(filter: &mut ObjectFilter, words: &[&str]) -> Option<usize> {
    if let Some((constraint, consumed)) = parse_filter_keyword_constraint_words(words) {
        if words.get(consumed).is_some_and(|word| *word == OR_WORD)
            && let Some((rhs_constraint, rhs_consumed)) =
                parse_filter_keyword_constraint_words(&words[consumed + 1..])
        {
            let mut left = ObjectFilter::default();
            apply_filter_keyword_constraint(&mut left, constraint, false);
            let mut right = ObjectFilter::default();
            apply_filter_keyword_constraint(&mut right, rhs_constraint, false);
            filter.any_of = vec![left, right];
            return Some(consumed + 1 + rhs_consumed);
        }

        apply_filter_keyword_constraint(filter, constraint, false);
        return Some(consumed);
    }
    None
}

#[cfg(test)]
mod spell_cast_origin_tail_tests {
    use super::*;

    #[test]
    fn origin_disjunction_retains_each_zone_and_the_caster() {
        // The cost grammar binds the caster independently before merging
        // descriptor filters. Origin recognition must preserve that binding.
        let mut filter = ObjectFilter::default();
        filter.cast_by = Some(PlayerFilter::Opponent);
        apply_spell_filter_cast_origin_tail(
            &mut filter,
            &[
                "spells",
                "your",
                "opponents",
                "cast",
                "from",
                "graveyards",
                "or",
                "from",
                "exile",
            ],
        );
        assert_eq!(filter.cast_by, Some(PlayerFilter::Opponent));
        assert_eq!(filter.any_of.len(), 2);
        assert_eq!(filter.any_of[0].zone, Some(Zone::Graveyard));
        assert_eq!(filter.any_of[1].zone, Some(Zone::Exile));
        let fragment = parse_spell_filter_from_words(&["from", "graveyards", "or", "exile"]);
        assert_eq!(fragment.any_of, filter.any_of);
    }

    #[test]
    fn nested_zone_and_nonterminal_from_phrases_do_not_become_cast_origins() {
        let filter = parse_spell_filter_from_words(&[
            "creature", "spells", "with", "power", "greater", "than", "a", "card", "from", "exile",
        ]);
        assert!(filter.any_of.is_empty());
        assert_eq!(filter.zone, None);
        let filter = parse_spell_filter_from_words(&[
            "spells", "you", "cast", "from", "exile", "this", "turn",
        ]);
        assert!(filter.any_of.is_empty());
    }
}
