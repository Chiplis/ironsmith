use winnow::ascii::space1;
use winnow::combinator::{alt, eof};
use winnow::error::{ContextError, ErrMode, ModalResult as WResult};
use winnow::prelude::*;
use winnow::token::{literal, rest, take_until, take_while};

use crate::target::SourceReferenceSurface;

use super::super::super::lexer::{lex_line, parser_token_word_refs};
use super::super::primitives;
use super::filter_atoms::{
    parse_leaf_card_type, parse_leaf_card_type_complete, parse_leaf_color_complete,
    parse_leaf_subtype_flexible, parse_leaf_subtype_flexible_complete,
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LeafSourceReferenceAlias {
    pub words: Vec<String>,
    pub surface: SourceReferenceSurface,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LeafSourceAnaphor {
    It,
    Its,
    This(SourceReferenceSurface),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum LeafThisSourceNoun {
    Generic,
    CardType,
    Subtype,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct LeafRomanNumeral;

pub fn parse_leaf_source_reference_aliases_for_name(name: &str) -> Vec<LeafSourceReferenceAlias> {
    let mut aliases = Vec::new();
    let trimmed = name.trim();
    if trimmed.is_empty() {
        return aliases;
    }

    let mut full_names = Vec::new();
    push_unique_name(&mut full_names, trimmed);
    if let Some(front_face) = parse_name_prefix(trimmed, parse_front_face_name) {
        push_unique_name(&mut full_names, front_face);
    }
    let base_full_names = full_names.clone();
    for full_name in base_full_names {
        if let Some(stripped) = parse_name_prefix(&full_name, parse_digital_variant_name) {
            push_unique_name(&mut full_names, stripped);
        }
        if let Some(stripped) = strip_trailing_roman_numeral(&full_name) {
            push_unique_name(&mut full_names, stripped);
        }
    }

    for full_name in &full_names {
        push_leaf_source_reference_alias(
            &mut aliases,
            full_name,
            SourceReferenceSurface::FullName(full_name.clone()),
        );
        if let Some(without_article) = parse_name_prefix(full_name, parse_leading_name_article) {
            push_leaf_source_reference_alias(
                &mut aliases,
                without_article,
                SourceReferenceSurface::FullName(full_name.clone()),
            );
        }
    }

    for full_name in &full_names {
        if let Some(short_name) = parse_multiword_name_before_of(full_name) {
            push_leaf_source_reference_alias(
                &mut aliases,
                short_name,
                SourceReferenceSurface::ShortName(short_name.to_string()),
            );
        }
        if let Some(short_name) = parse_name_prefix(full_name, parse_comma_short_name) {
            let short_name = short_name.trim();
            push_leaf_source_reference_alias(
                &mut aliases,
                short_name,
                SourceReferenceSurface::ShortName(short_name.to_string()),
            );
            // A comma epithet does not change the established rank/surname
            // abbreviation of the personal name before it.
            if let Some(titled_short_name) = parse_titled_personal_name(short_name) {
                push_leaf_source_reference_alias(
                    &mut aliases,
                    &titled_short_name,
                    SourceReferenceSurface::ShortName(titled_short_name.clone()),
                );
            }
            if let Some(unmarked) = parse_name_prefix(short_name, parse_digital_variant_name) {
                push_leaf_source_reference_alias(
                    &mut aliases,
                    unmarked,
                    SourceReferenceSurface::ShortName(unmarked.to_string()),
                );
            }
        } else if let Some(unmarked) = parse_name_prefix(full_name, parse_digital_variant_name) {
            let unmarked = unmarked.trim();
            push_leaf_source_reference_alias(
                &mut aliases,
                unmarked,
                SourceReferenceSurface::ShortName(unmarked.to_string()),
            );
        } else if let Some(short_name) = parse_titled_personal_name(full_name) {
            push_leaf_source_reference_alias(
                &mut aliases, &short_name,
                SourceReferenceSurface::ShortName(short_name.clone()),
            );
        } else if let Some(short_name) = parse_name_prefix(full_name, parse_first_name_word) {
            let short_name = short_name.trim();
            if short_name_is_distinct_name(short_name) {
                push_leaf_source_reference_alias(
                    &mut aliases,
                    short_name,
                    SourceReferenceSurface::ShortName(short_name.to_string()),
                );
            }
        }
    }

    sort_leaf_source_reference_aliases(&mut aliases);
    aliases
}

/// Shorten a titled personal name without treating its title alone as a name.
/// Ranks keep the title and surname too ("Lieutenant Hikaru Sulu" ->
/// "Lieutenant Sulu", "Ensign Pavel Chekov" -> "Ensign Chekov").
pub fn parse_titled_personal_name(name: &str) -> Option<String> {
    let parts: Vec<_> = name.split_whitespace().collect();
    if parts.len() < 2 || name.contains(',')
        || !matches!(
            parts[0].to_ascii_lowercase().as_str(),
            "dr." | "doctor" | "captain" | "lieutenant" | "ensign" | "commander"
        )
        || parts.iter().any(|part| matches!(part.to_ascii_lowercase().as_str(), "of" | "the" | "and" | "&")) {
        return None;
    }
    Some(format!("{} {}", parts[0], parts[parts.len() - 1]))
}

/// A multiword personal name can precede an epithet introduced by "of".
/// Keep the whole personal name so replacing its first word cannot strand
/// the rest of that name in a source-reference clause.
pub fn parse_multiword_name_before_of(name: &str) -> Option<&str> {
    let (prefix, epithet) = name.split_once(" of ")?;
    (prefix.split_whitespace().count() >= 2 && !epithet.trim().is_empty()).then_some(prefix.trim())
}

pub fn push_leaf_source_reference_alias(
    aliases: &mut Vec<LeafSourceReferenceAlias>,
    raw: &str,
    surface: SourceReferenceSurface,
) {
    for words in parse_source_reference_word_variants(raw) {
        push_leaf_source_reference_alias_words(aliases, words, surface.clone());
    }
}

pub fn push_leaf_source_reference_alias_words(
    aliases: &mut Vec<LeafSourceReferenceAlias>,
    words: Vec<String>,
    surface: SourceReferenceSurface,
) {
    if !words.is_empty() && !aliases.iter().any(|alias| alias.words == words) {
        aliases.push(LeafSourceReferenceAlias { words, surface });
    }
}

pub fn sort_leaf_source_reference_aliases(aliases: &mut [LeafSourceReferenceAlias]) {
    aliases.sort_by_key(|alias| std::cmp::Reverse(alias.words.len()));
}

pub fn parse_leaf_source_reference_alias_words(
    aliases: &[LeafSourceReferenceAlias],
    words: &[&str],
) -> Option<SourceReferenceSurface> {
    parse_leaf_source_reference_alias_words_with_mode(aliases, words, false)
}

pub fn parse_leaf_source_reference_possessive_alias_words(
    aliases: &[LeafSourceReferenceAlias],
    words: &[&str],
) -> Option<SourceReferenceSurface> {
    parse_leaf_source_reference_alias_words_with_mode(aliases, words, true)
}

fn parse_leaf_source_reference_alias_words_with_mode(
    aliases: &[LeafSourceReferenceAlias],
    words: &[&str],
    allow_possessive: bool,
) -> Option<SourceReferenceSurface> {
    let normalized = words
        .iter()
        .map(|word| word.to_ascii_lowercase())
        .collect::<Vec<_>>()
        .join(" ");
    for alias in aliases {
        if alias.words.len() != words.len() {
            continue;
        }
        let mut input = normalized.as_str();
        let parsed = parse_dynamic_alias(&mut input, alias, allow_possessive);
        if let Ok(surface) = parsed {
            // parse_dynamic_alias requires the complete reference, including EOF.
            ironsmith_compiler_syntax::word_claims::claim_words(words);
            return Some(surface);
        }
    }
    None
}

fn parse_dynamic_alias(
    input: &mut &str,
    alias: &LeafSourceReferenceAlias,
    allow_possessive: bool,
) -> WResult<SourceReferenceSurface> {
    for (index, expected) in alias.words.iter().enumerate() {
        if index > 0 {
            space1.parse_next(input)?;
        }
        if allow_possessive && index + 1 == alias.words.len() {
            let possessive = format!("{expected}s");
            alt((literal(possessive.as_str()), literal(expected.as_str())))
                .void()
                .parse_next(input)?;
        } else {
            literal(expected.as_str()).parse_next(input)?;
        }
    }
    eof.parse_next(input)?;
    Ok(alias.surface.clone())
}

pub fn parse_leaf_this_source_reference_surface(
    permanent_type: &str,
) -> Option<SourceReferenceSurface> {
    let permanent_type = permanent_type.trim();
    if permanent_type.is_empty() {
        return None;
    }
    let lower = permanent_type.to_ascii_lowercase();
    let noun = if parse_leaf_card_type_complete(&lower).is_ok() {
        lower
    } else {
        permanent_type.to_string()
    };
    Some(SourceReferenceSurface::ThisPermanentType(format!(
        "this {noun}"
    )))
}

pub fn parse_leaf_this_source_reference_words(words: &[&str]) -> Option<SourceReferenceSurface> {
    // Parser word pieces omit apostrophes ("card's" becomes "cards").
    // Apply the existing source-noun canonicalization before recognition too,
    // so generic nouns behave like card-type nouns such as "creatures".
    let normalized = words.iter().enumerate()
        .map(|(index, word)| canonical_this_source_word(index, word))
        .collect::<Vec<_>>().join(" ");
    let mut input = normalized.as_str();
    let surface = crate::grammar::primitives::take_leaf(&mut input, |input: &mut &str| {
        parse_this_source_reference(input, words)
    })?;
    // The whole reference ("this creature") names the source.
    if input.is_empty() {
        ironsmith_compiler_syntax::word_claims::claim_words(words);
    }
    Some(surface)
}

pub fn parse_leaf_source_anaphor_words(words: &[&str]) -> Option<LeafSourceAnaphor> {
    let normalized = words.join(" ");
    let mut input = normalized.as_str();
    let anaphor = read_leaf_source_anaphor(&mut input, words)?;
    // The whole anaphor ("it", "this creature") names the source.
    if input.is_empty() {
        ironsmith_compiler_syntax::word_claims::claim_words(words);
    }
    Some(anaphor)
}

fn read_leaf_source_anaphor(input: &mut &str, words: &[&str]) -> Option<LeafSourceAnaphor> {
    crate::grammar::primitives::take_leaf(
        input,
        alt((
            (literal("its"), eof).value(LeafSourceAnaphor::Its),
            (literal("it"), eof).value(LeafSourceAnaphor::It),
            |input: &mut &str| {
                parse_this_source_reference(input, words).map(LeafSourceAnaphor::This)
            },
        )),
    )
}

fn parse_this_source_reference(
    input: &mut &str,
    surface_words: &[&str],
) -> WResult<SourceReferenceSurface> {
    alt((literal("thiss"), literal("this")))
        .void()
        .parse_next(input)?;
    if input.is_empty() {
        return Ok(canonical_this_source_surface(surface_words));
    }

    space1.parse_next(input)?;
    let mut of_input = *input;
    if literal::<_, _, winnow::error::ContextError>("of")
        .parse_next(&mut of_input)
        .is_ok()
    {
        space1.parse_next(&mut of_input)?;
        rest.verify(|tail: &str| !tail.is_empty())
            .parse_next(&mut of_input)?;
        *input = of_input;
        return Ok(canonical_this_source_surface(surface_words));
    }

    parse_this_source_noun.parse_next(input)?;
    eof.parse_next(input)?;
    Ok(canonical_this_source_surface(surface_words))
}

fn parse_this_source_noun(input: &mut &str) -> WResult<LeafThisSourceNoun> {
    alt((
        parse_leaf_card_type.value(LeafThisSourceNoun::CardType),
        parse_leaf_subtype_flexible.value(LeafThisSourceNoun::Subtype),
        alt((
            literal("source"),
            literal("spell"),
            literal("permanent"),
            literal("card"),
            literal("creature"),
            literal("token"),
            literal("case"),
            // "this emblem deals 2 damage" (CR 114.4): an emblem is the
            // source of its own abilities.
            literal("emblem"),
        ))
        .value(LeafThisSourceNoun::Generic),
    ))
    .parse_next(input)
}

fn canonical_this_source_surface(words: &[&str]) -> SourceReferenceSurface {
    let text = words
        .iter()
        .enumerate()
        .map(|(index, word)| {
            let word = canonical_this_source_word(index, word);
            if index == 1 { printed_this_source_noun(&word) } else { word }
        })
        .collect::<Vec<_>>()
        .join(" ");
    SourceReferenceSurface::ThisPermanentType(text)
}

fn canonical_this_source_word(index: usize, word: &str) -> String {
    if index == 0 && word == "thiss" {
        return "this".to_string();
    }

    let stripped = strip_leaf_source_possessive_suffix(word);
    if index == 1 {
        let fixed_singular = match stripped {
            "cards" => Some("card"),
            "creatures" => Some("creature"),
            "permanents" => Some("permanent"),
            "sources" => Some("source"),
            "spells" => Some("spell"),
            _ => None,
        };
        if let Some(singular) = fixed_singular {
            return singular.to_string();
        }
        if let Some(singular) = stripped.strip_suffix('s')
            && (parse_leaf_card_type_complete(singular).is_ok()
                || parse_leaf_subtype_flexible_complete(singular).is_ok())
        {
            return singular.to_string();
        }
    }
    stripped.to_string()
}

/// A subtype names the source with its printed capital ("this Aura", "this
/// Equipment"); a card type stays lowercase ("this creature").
pub fn printed_this_source_noun(noun: &str) -> String {
    if parse_leaf_card_type_complete(noun).is_err()
        && let Ok(subtype) = parse_leaf_subtype_flexible_complete(noun)
        && subtype.to_string().eq_ignore_ascii_case(noun)
    {
        return subtype.to_string();
    }
    noun.to_string()
}

pub fn strip_leaf_source_possessive_suffix(word: &str) -> &str {
    word.strip_suffix("'s")
        .or_else(|| word.strip_suffix("’s"))
        .or_else(|| word.strip_suffix("s'"))
        .or_else(|| word.strip_suffix("s’"))
        .unwrap_or(word)
}

fn parse_source_reference_word_variants(text: &str) -> Vec<Vec<String>> {
    let parser_words = parse_reference_words(text);
    let lexed_words = lexed_reference_words(text);
    let token_words = parse_reference_token_words(text);
    let mut variants = vec![parser_words.clone()];
    if !lexed_words.is_empty() && lexed_words != parser_words {
        variants.push(lexed_words);
    }
    if token_words != parser_words {
        variants.push(token_words);
    }

    let without_articles = parser_words
        .iter()
        .filter(|word| !is_name_article(word))
        .cloned()
        .collect::<Vec<_>>();
    if !without_articles.is_empty() && !variants.iter().any(|variant| variant == &without_articles)
    {
        variants.push(without_articles);
    }
    variants
}

fn parse_reference_words(text: &str) -> Vec<String> {
    let mut input = text;
    parse_normalized_reference_words
        .parse_next(&mut input)
        .unwrap_or_default()
}

fn parse_normalized_reference_words(input: &mut &str) -> WResult<Vec<String>> {
    let mut words = Vec::new();
    while !input.is_empty() {
        take_while(0.., is_reference_word_separator).parse_next(input)?;
        if input.is_empty() {
            break;
        }
        let raw = take_while(1.., is_reference_word_character).parse_next(input)?;
        let normalized = raw
            .chars()
            .filter_map(|ch| match ch {
                '\'' | '’' | '‘' => None,
                _ if ch.is_ascii_alphanumeric() => Some(ch.to_ascii_lowercase()),
                _ => None,
            })
            .collect::<String>();
        if !normalized.is_empty() {
            words.push(normalized);
        }
    }
    Ok(words)
}

fn parse_reference_token_words(text: &str) -> Vec<String> {
    let mut input = text;
    parse_surface_token_words
        .parse_next(&mut input)
        .unwrap_or_default()
}

fn parse_surface_token_words(input: &mut &str) -> WResult<Vec<String>> {
    let mut words = Vec::new();
    while !input.is_empty() {
        take_while(0.., is_surface_token_separator).parse_next(input)?;
        if input.is_empty() {
            break;
        }
        let raw = take_while(1.., is_surface_token_character).parse_next(input)?;
        words.push(
            raw.chars()
                .map(|ch| match ch {
                    '’' | '‘' => '\'',
                    '−' => '-',
                    _ => ch.to_ascii_lowercase(),
                })
                .collect(),
        );
    }
    Ok(words)
}

fn lexed_reference_words(text: &str) -> Vec<String> {
    match lex_line(text, 0) {
        Ok(tokens) => parser_token_word_refs(&tokens)
            .into_iter()
            .map(str::to_string)
            .collect(),
        Err(_) => Vec::new(),
    }
}

fn is_reference_word_character(ch: char) -> bool {
    ch.is_ascii_alphanumeric() || matches!(ch, '\'' | '’' | '‘')
}

fn is_reference_word_separator(ch: char) -> bool {
    !is_reference_word_character(ch)
}

fn is_surface_token_character(ch: char) -> bool {
    ch.is_ascii_alphanumeric() || matches!(ch, '\'' | '’' | '-')
}

fn is_surface_token_separator(ch: char) -> bool {
    !is_surface_token_character(ch)
}

fn is_name_article(word: &str) -> bool {
    matches!(word, "a" | "an" | "the")
}

/// Closed-class rules-text words (conjunctions, prepositions, determiners and
/// pronouns). A card name that merely begins with one ("And They Shall Know
/// No Fear", "Into the Roil", "No Mercy") never uses it as a short name, and
/// aliasing it would rewrite ordinary connectives into source references.
fn is_rules_function_word(word: &str) -> bool {
    matches!(
        word,
        "and"
            | "or"
            | "of"
            | "to"
            | "in"
            | "into"
            | "on"
            | "onto"
            | "for"
            | "from"
            | "with"
            | "without"
            | "by"
            | "at"
            | "as"
            | "if"
            | "when"
            | "whenever"
            | "then"
            | "unless"
            | "until"
            | "it"
            | "its"
            | "they"
            | "their"
            | "them"
            | "you"
            | "your"
            | "all"
            | "each"
            | "no"
            | "not"
            | "that"
            | "this"
            | "out"
            | "over"
            | "under"
            | "up"
            | "down"
    )
}

fn short_name_is_distinct_name(short_name: &str) -> bool {
    let lower = short_name.to_ascii_lowercase();
    !is_name_article(&lower)
        && !is_rules_function_word(&lower)
        // These are ordinary instructions/ability text even when a card's
        // full name starts with them (for example, "Cast Down").
        && !matches!(lower.as_str(), "cast" | "casts" | "play" | "plays" | "protection" | "roll" | "rolls")
        // Attraction rules words (CR 702.159b): "Visit — Claim the prize!"
        // and the "Prize —" paragraph never name the card itself.
        && !matches!(lower.as_str(), "prize" | "visit" | "claim")
        && parse_leaf_color_complete(&lower).is_err()
        && parse_leaf_card_type_complete(&lower).is_err()
        && match parse_leaf_subtype_flexible_complete(&lower) {
            Ok(subtype) => subtype.is_planeswalker_subtype(),
            Err(_) => true,
        }
}

fn push_unique_name(names: &mut Vec<String>, raw: &str) {
    let raw = raw.trim();
    if !raw.is_empty() && !names.iter().any(|name| name == raw) {
        names.push(raw.to_string());
    }
}

fn parse_name_prefix<'a>(
    raw: &'a str,
    parser: impl Parser<&'a str, &'a str, ErrMode<ContextError>>,
) -> Option<&'a str> {
    let mut input = raw;
    crate::grammar::primitives::take_leaf(&mut input, parser)
}

fn parse_front_face_name<'a>(input: &mut &'a str) -> WResult<&'a str> {
    let name = take_until(0.., " // ").parse_next(input)?;
    literal(" // ").parse_next(input)?;
    Ok(name)
}

fn parse_digital_variant_name<'a>(input: &mut &'a str) -> WResult<&'a str> {
    take_while(1..=1, |ch: char| ch.is_ascii_alphabetic()).parse_next(input)?;
    literal('-').parse_next(input)?;
    let name = rest.parse_next(input)?;
    let name = name.trim();
    if name.is_empty() {
        Err(primitives::backtrack_err(
            "digital source name",
            "letter-hyphen name prefix",
        ))
    } else {
        Ok(name)
    }
}

fn parse_leading_name_article<'a>(input: &mut &'a str) -> WResult<&'a str> {
    alt((literal("The "), literal("A "), literal("An "))).parse_next(input)?;
    let name = rest.parse_next(input)?.trim();
    if name.is_empty() {
        Err(primitives::backtrack_err(
            "source-name article",
            "name following article",
        ))
    } else {
        Ok(name)
    }
}

fn parse_comma_short_name<'a>(input: &mut &'a str) -> WResult<&'a str> {
    let name = take_until(0.., ',').parse_next(input)?;
    literal(',').parse_next(input)?;
    Ok(name)
}

fn parse_first_name_word<'a>(input: &mut &'a str) -> WResult<&'a str> {
    let name = take_until(0.., ' ').parse_next(input)?;
    literal(' ').parse_next(input)?;
    Ok(name)
}

fn strip_trailing_roman_numeral(name: &str) -> Option<&str> {
    let trimmed = name.trim();
    let (boundary, _) = trimmed
        .char_indices()
        .rev()
        .find(|(_, ch)| ch.is_whitespace())?;
    let prefix = trimmed.get(..boundary)?.trim();
    let suffix = trimmed.get(boundary..)?.trim();
    let suffix = suffix.trim_matches(|ch: char| !ch.is_ascii_alphabetic());
    if prefix.is_empty() {
        return None;
    }
    let mut input = suffix;
    if parse_roman_numeral.parse_next(&mut input).is_err() {
        return None;
    }
    Some(prefix)
}

fn parse_roman_numeral(input: &mut &str) -> WResult<LeafRomanNumeral> {
    take_while(2.., |ch: char| {
        matches!(
            ch.to_ascii_uppercase(),
            'I' | 'V' | 'X' | 'L' | 'C' | 'D' | 'M'
        )
    })
    .parse_next(input)?;
    eof.parse_next(input)?;
    Ok(LeafRomanNumeral)
}

#[cfg(test)]
#[path = "source_references_inline_tests.rs"]
mod tests;

#[cfg(test)]
mod ambiguous_short_names {
    use super::*;

    #[test]
    fn rules_words_do_not_become_inferred_short_names() {
        for name in ["Cast Down", "Play with Fire", "Protection context grant"] {
            let aliases = parse_leaf_source_reference_aliases_for_name(name);
            assert!(aliases.iter().any(|alias| matches!(alias.surface, SourceReferenceSurface::FullName(_))));
            assert!(!aliases.iter().any(|alias| alias.words.len() == 1));
        }
        assert!(parse_leaf_source_reference_aliases_for_name("Jaya Ballard").iter()
            .any(|alias| alias.words == ["jaya"]));
    }
}
