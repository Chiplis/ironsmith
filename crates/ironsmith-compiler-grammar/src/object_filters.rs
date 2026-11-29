pub(crate) mod source_noted_names;
mod named_action_object_names;
pub(crate) use named_action_object_names::split_clause as split_named_action_object_name_clause;
mod related_exile;
use crate::word_primitives::WordWindows as _;
use crate::cards::builders::CardTextError;
#[cfg(test)]
use crate::filter::Comparison;
use crate::filter::ObjectFilterUnionConnective;
#[cfg(test)]
use crate::{CardType, Subtype};
use crate::{ColorSet, ObjectFilter, PlayerFilter, TaggedOpbjectRelation, Zone};

pub use super::grammar::filters::parse_simple_object_filter_words;
use super::grammar::filters::{
    apply_filter_tail_decoration, parse_branch_scoped_object_filter_union_lexed,
    parse_extremum_object_filter_lexed, parse_extremum_object_filter_words,
    parse_filter_distinct_names_tokens, parse_filter_lexed_envelope,
    parse_filter_tail_decoration_split_words, parse_filter_tail_decoration_tokens,
    parse_filter_word_envelope, parse_repeated_selector_domain_union_lexed,
    parse_simple_object_filter_lexed, preserve_branch_scoped_card_type_union,
    preserve_filter_counter_constraint_surface_tokens,
    preserve_filter_counter_constraint_surface_words,
};
use super::grammar::primitives::split_lexed_slices_on_or;
use super::lexer::{
    OwnedLexToken, TokenWordView, parser_token_word_refs, render_token_slice, token_slice_at_is,
};
use super::util::{
    apply_filter_keyword_constraint, non_article_word_refs, parse_card_type,
    parse_filter_keyword_constraint_words, parse_number_word_u32, parse_subtype_flexible,
    parse_supertype_word,
};

const ORIGINAL_PRINTING_SET_PREFIX: &[&str] =
    &["with", "a", "name", "originally", "printed", "in", "the"];
const SACRIFICED_AS_IT_ENTERED_SUFFIX: &[&str] = &["sacrificed", "as", "it", "entered"];
const DRAFTED_NOTED_NAME_QUALIFIER: &[&str] =
    &["with", "a", "name", "you", "noted", "for", "cards", "named"];
const EXILED_WITH_CARDS_NAMED_QUALIFIER: &[&str] =
    &["you", "exiled", "with", "cards", "named"];

/// "a card you exiled with cards named Volatile Chimera": the base selector
/// (words before the qualifier) plus the named card group. The cards are in
/// exile.
fn split_exiled_with_cards_named_qualifier_words<'a>(
    words: &'a [&'a str],
) -> Option<(&'a [&'a str], String)> {
    let start = crate::word_primitives::parse_sequence_start(words, EXILED_WITH_CARDS_NAMED_QUALIFIER)?;
    let name_start = start + EXILED_WITH_CARDS_NAMED_QUALIFIER.len();
    if start == 0 || name_start >= words.len() {
        return None;
    }
    let name = words[name_start..].join(" ").trim().trim_end_matches('.').to_string();
    (!name.is_empty()).then(|| (&words[..start], name))
}

fn parse_exiled_with_cards_named_filter_words(
    words: &[&str],
    other: bool,
) -> Option<Result<ObjectFilter, CardTextError>> {
    let (base, card_name) = split_exiled_with_cards_named_qualifier_words(words)?;
    Some(parse_object_filter_words(base, other).map(|mut filter| {
        // The qualifier and the card name are read into the named group.
        crate::word_claims::claim_words(&words[base.len()..]);
        filter.zone = Some(Zone::Exile);
        filter.controller = None;
        filter.exiled_with_cards_named = Some(card_name);
        filter
    }))
}

/// "creatures with a name you noted for cards named Noble Banneret": the
/// base selector plus the named draft-note card group.
pub(crate) fn split_drafted_noted_name_qualifier_tokens(
    tokens: &[OwnedLexToken],
) -> Option<(Vec<OwnedLexToken>, String)> {
    let view = TokenWordView::new(tokens);
    let words = view.to_word_refs();
    let (qualifier_start, qualifier_len) = [
        DRAFTED_NOTED_NAME_QUALIFIER,
        &["with", "a", "name", "noted", "as", "you", "drafted", "cards", "named"][..],
    ].into_iter().find_map(|phrase| {
        crate::word_primitives::parse_sequence_start(&words, phrase)
            .map(|start| (start, phrase.len()))
    })?;
    let name_start = qualifier_start + qualifier_len;
    if qualifier_start == 0 || name_start >= words.len() {
        return None;
    }
    let base_token_end = view.map_word_or_end_to_token_boundary(qualifier_start)?;
    let name_token_start = view.map_word_or_end_to_token_boundary(name_start)?;
    let name = render_token_slice(tokens.get(name_token_start..)?)
        .trim()
        .trim_end_matches('.')
        .to_string();
    (!name.is_empty()).then(|| (super::util::trim_commas(&tokens[..base_token_end]), name))
}

pub(crate) fn split_drafted_noted_creature_types_qualifier_tokens(
    tokens: &[OwnedLexToken],
) -> Option<(Vec<OwnedLexToken>, String)> {
    let view = TokenWordView::new(tokens);
    let words = view.to_word_refs();
    let phrase = &["of", "a", "type", "you", "noted", "for", "cards", "named"];
    let start = crate::word_primitives::parse_sequence_start(&words, phrase)?;
    let name_start = start + phrase.len();
    if start == 0 || name_start >= words.len() { return None; }
    let base_end = view.map_word_or_end_to_token_boundary(start)?;
    let name_token = view.map_word_or_end_to_token_boundary(name_start)?;
    let name = render_token_slice(tokens.get(name_token..)?).trim().trim_end_matches('.').to_string();
    (!name.is_empty()).then(|| (super::util::trim_commas(&tokens[..base_end]), name))
}

const DRAFTED_COLOR_QUALIFIER: &[&str] = &[
    "one", "or", "more", "of", "the", "colors", "chosen", "as", "you", "drafted", "cards", "named",
];

pub(crate) fn split_drafted_color_qualifier_tokens(
    tokens: &[OwnedLexToken],
) -> Option<(Vec<OwnedLexToken>, String)> {
    let view = TokenWordView::new(tokens);
    let words = view.to_word_refs();
    let qualifier_start =
        crate::word_primitives::parse_sequence_start(&words, DRAFTED_COLOR_QUALIFIER)?;
    let name_start = qualifier_start + DRAFTED_COLOR_QUALIFIER.len();
    if qualifier_start == 0 || name_start >= words.len() {
        return None;
    }
    let base_word_end = if matches!(words[qualifier_start - 1], "thats" | "that's") {
        qualifier_start - 1
    } else {
        qualifier_start
    };
    if base_word_end == 0 {
        return None;
    }
    let base_token_end = view.map_word_or_end_to_token_boundary(base_word_end)?;
    let name_token_start = view.map_word_or_end_to_token_boundary(name_start)?;
    let name = render_token_slice(tokens.get(name_token_start..)?)
        .trim()
        .trim_end_matches('.')
        .to_string();
    (!name.is_empty()).then(|| (super::util::trim_commas(&tokens[..base_token_end]), name))
}

fn split_distinct_combat_damage_controller_tokens(
    tokens: &[OwnedLexToken],
) -> Option<(Vec<OwnedLexToken>, Vec<OwnedLexToken>, u32)> {
    const PREFIX: &[&str] = &[
        "controlled",
        "by",
        "a",
        "player",
        "who",
        "was",
        "dealt",
        "combat",
        "damage",
        "by",
    ];
    const TURN_SUFFIX: &[&str] = &["this", "turn"];

    let view = TokenWordView::new(tokens);
    let words = view.to_word_refs();
    let prefix_start = crate::word_primitives::parse_sequence_start(&words, PREFIX)?;
    if prefix_start == 0 || !crate::word_primitives::parse_sequence_suffix(&words, TURN_SUFFIX) {
        return None;
    }
    let threshold_start = prefix_start + PREFIX.len();
    if !words
        .get(threshold_start + 1..)
        .is_some_and(|tail| crate::word_primitives::parse_sequence_prefix(tail, &["or", "more"]))
    {
        return None;
    }
    let minimum = parse_number_word_u32(words.get(threshold_start).copied()?)?;
    let source_start = threshold_start + 3;
    let source_end = words.len().checked_sub(TURN_SUFFIX.len())?;
    if minimum == 0 || source_start >= source_end {
        return None;
    }

    let base_end = view.map_word_or_end_to_token_boundary(prefix_start)?;
    let source_token_start = view.map_word_or_end_to_token_boundary(source_start)?;
    let source_token_end = view.map_word_or_end_to_token_boundary(source_end)?;
    Some((
        super::util::trim_commas(&tokens[..base_end]),
        super::util::trim_commas(&tokens[source_token_start..source_token_end]),
        minimum,
    ))
}

fn split_sacrificed_as_it_entered_tokens(tokens: &[OwnedLexToken]) -> Option<Vec<OwnedLexToken>> {
    let word_view = TokenWordView::new(tokens);
    let words = word_view.to_word_refs();
    if words.len() <= SACRIFICED_AS_IT_ENTERED_SUFFIX.len()
        || !crate::word_primitives::parse_sequence_suffix(&words, SACRIFICED_AS_IT_ENTERED_SUFFIX)
    {
        return None;
    }
    let base_word_count = words.len() - SACRIFICED_AS_IT_ENTERED_SUFFIX.len();
    let base_token_end = word_view.map_word_or_end_to_token_boundary(base_word_count)?;
    Some(super::util::trim_commas(&tokens[..base_token_end]))
}

const SHARES_CARD_TYPE_WITH_CYCLED_CARD_SUFFIX: &[&str] =
    &["that", "shares", "a", "card", "type", "with", "the", "cycled", "card"];

fn split_shares_card_type_with_cycled_card_tokens(
    tokens: &[OwnedLexToken],
) -> Option<Vec<OwnedLexToken>> {
    let word_view = TokenWordView::new(tokens);
    let words = word_view.to_word_refs();
    if words.len() <= SHARES_CARD_TYPE_WITH_CYCLED_CARD_SUFFIX.len()
        || !crate::word_primitives::parse_sequence_suffix(
            &words,
            SHARES_CARD_TYPE_WITH_CYCLED_CARD_SUFFIX,
        )
    {
        return None;
    }
    let base_word_count = words.len() - SHARES_CARD_TYPE_WITH_CYCLED_CARD_SUFFIX.len();
    let base_token_end = word_view.map_word_or_end_to_token_boundary(base_word_count)?;
    Some(super::util::trim_commas(&tokens[..base_token_end]))
}

fn apply_sacrificed_as_it_entered_relation(
    mut filter: ObjectFilter,
    present: bool,
) -> ObjectFilter {
    if present {
        filter = filter.match_tagged(
            crate::tag::CompilerReferenceTag::Sacrificed0.bind(),
            TaggedOpbjectRelation::IsTaggedObjectSacrificedAsSourceEntered,
        );
    }
    filter
}

fn apply_sacrificed_card_type_relation(
    mut filter: ObjectFilter,
    tokens: &[OwnedLexToken],
) -> ObjectFilter {
    let words = TokenWordView::new(tokens).to_word_refs();
    let shares_card_type = crate::word_primitives::any_sequence_occurs(
        &words,
        &[
            &["shares", "a", "card", "type"],
            &["shares", "card", "type", "with"],
        ],
    );
    let references_sacrificed_permanent = crate::word_primitives::any_sequence_occurs(
        &words,
        &[
            &["sacrificed", "permanent"],
            &["the", "sacrificed", "permanent"],
        ],
    );
    if shares_card_type && references_sacrificed_permanent {
        filter = filter.match_tagged(
            crate::tag::CompilerReferenceTag::Sacrificed0.bind(),
            TaggedOpbjectRelation::SharesCardType,
        );
    }
    filter
}

fn deduplicate_tagged_constraints(mut filter: ObjectFilter) -> ObjectFilter {
    for branch in &mut filter.any_of {
        *branch = deduplicate_tagged_constraints(std::mem::take(branch));
    }
    let mut unique = Vec::with_capacity(filter.tagged_constraints.len());
    for constraint in filter.tagged_constraints.drain(..) {
        if !unique.contains(&constraint) {
            unique.push(constraint);
        }
    }
    filter.tagged_constraints = unique;
    filter
}

fn original_printing_set_word_span(words: &[&str]) -> Option<(usize, std::ops::Range<usize>)> {
    if words.last().copied() != Some("expansion") {
        return None;
    }
    let set_end = words.len().checked_sub(1)?;
    for suffix_start in (0..set_end).rev() {
        let prefix_end = suffix_start.checked_add(ORIGINAL_PRINTING_SET_PREFIX.len())?;
        if prefix_end < set_end
            && words.get(suffix_start..prefix_end) == Some(ORIGINAL_PRINTING_SET_PREFIX)
        {
            return Some((suffix_start, prefix_end..set_end));
        }
    }
    None
}

fn title_case_set_surface(surface: &str) -> String {
    let surface = surface.trim();
    if surface.chars().any(char::is_uppercase) {
        return surface.to_string();
    }
    surface
        .split_whitespace()
        .map(|word| {
            let mut chars = word.chars();
            match chars.next() {
                Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
                None => String::new(),
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

pub(crate) fn split_original_printing_set_tokens(
    tokens: &[OwnedLexToken],
) -> Option<(Vec<OwnedLexToken>, String)> {
    let word_view = TokenWordView::new(tokens);
    let words = word_view.to_word_refs();
    let (suffix_start, set_words) = original_printing_set_word_span(&words)?;
    let suffix_token_start = word_view.map_word_or_end_to_token_boundary(suffix_start)?;
    let set_tokens = word_view.token_span_for_words(set_words.start, set_words.end)?;
    let set_name = title_case_set_surface(&render_token_slice(&tokens[set_tokens]));
    if set_name.is_empty() {
        return None;
    }
    crate::word_claims::claim_tokens(&tokens[suffix_token_start..]);
    Some((
        super::util::trim_commas(&tokens[..suffix_token_start]),
        set_name,
    ))
}

fn split_original_printing_set_words<'a>(words: &'a [&'a str]) -> Option<(&'a [&'a str], String)> {
    let (suffix_start, set_words) = original_printing_set_word_span(words)?;
    let set_name = title_case_set_surface(&words[set_words].join(" "));
    if set_name.is_empty() {
        return None;
    }
    crate::word_claims::claim_words(&words[suffix_start..]);
    Some((&words[..suffix_start], set_name))
}

fn apply_original_printing_set(mut filter: ObjectFilter, set_name: Option<String>) -> ObjectFilter {
    if let Some(set_name) = set_name {
        filter.name_originally_printed_in_set = Some(set_name);
    }
    filter
}

fn split_trailing_where_x_filter_clause(tokens: &[OwnedLexToken]) -> Option<&[OwnedLexToken]> {
    let view = TokenWordView::new(tokens);
    let where_word = view.parse_phrase_start(&["where", "x", "is"])?;
    let where_token = view.map_word_to_token_start(where_word)?;
    let comma = where_token.checked_sub(1)?;
    (comma > 0
        && tokens.get(comma).is_some_and(OwnedLexToken::is_comma)
        && view.len() > where_word + 3)
        .then_some(&tokens[..comma])
}

fn excluded_cast_zone_owner(tokens: &[OwnedLexToken]) -> Option<ironsmith_core::filter_model::CastZoneOwner> {
    use ironsmith_core::filter_model::CastZoneOwner;
    let words = parser_token_word_refs(tokens);
    match words.as_slice() {
        [.., "from", "your", _] => Some(CastZoneOwner::You),
        [.., "from", "their", _] => Some(CastZoneOwner::Caster),
        [.., "from", "its", "owners" | "owner's", _] => Some(CastZoneOwner::ObjectOwner),
        _ => None,
    }
}

fn excluded_cast_origin_zone(tokens: &[OwnedLexToken]) -> Option<crate::Zone> {
    let words = parser_token_word_refs(tokens);
    let origin_start = crate::word_primitives::parse_last_sequence_start(
        &words,
        &["that", "wasnt", "cast", "from"],
    )
    .map(|index| index + 4)
    .or_else(|| {
        crate::word_primitives::parse_last_sequence_start(
            &words,
            &["that", "was", "not", "cast", "from"],
        )
        .map(|index| index + 5)
    })?;
    let origin_words = words.get(origin_start..)?;

    let last = origin_words.last().copied()?;
    match last {
        "hand" => Some(crate::Zone::Hand),
        "graveyard" | "graveyards" => Some(crate::Zone::Graveyard),
        "library" | "libraries" => Some(crate::Zone::Library),
        "exile" => Some(crate::Zone::Exile),
        "battlefield" => Some(crate::Zone::Battlefield),
        "stack" => Some(crate::Zone::Stack),
        "ante" => Some(crate::Zone::Ante),
        "game"
            if crate::word_primitives::parse_sequence_suffix(
                origin_words,
                &["outside", "the", "game"],
            ) =>
        {
            Some(crate::Zone::OutsideGame)
        }
        "zone"
            if crate::word_primitives::parse_sequence_suffix(
                origin_words,
                &["command", "zone"],
            ) =>
        {
            Some(crate::Zone::Command)
        }
        _ => None,
    }
}

/// The origin clause `excluded_cast_origin_zone` reads is read here too when
/// nothing between "from" and the zone narrows it: "its owner's hand" (Wash
/// Away) is the only hand a spell is cast from.
fn claim_excluded_cast_origin(tokens: &[OwnedLexToken]) {
    let words = parser_token_word_refs(tokens);
    let Some(start) = crate::word_primitives::parse_last_sequence_start(
        &words,
        &["that", "wasnt", "cast", "from"],
    )
    .map(|index| (index, index + 4))
    .or_else(|| {
        crate::word_primitives::parse_last_sequence_start(
            &words,
            &["that", "was", "not", "cast", "from"],
        )
        .map(|index| (index, index + 5))
    }) else {
        return;
    };
    let (clause_start, origin_start) = start;
    let Some((_, between)) = words[origin_start..].split_last() else {
        return;
    };
    if between
        .iter()
        .all(|word| matches!(*word, "its" | "owners" | "owner's" | "their" | "the"))
    {
        crate::word_claims::claim_words(&words[clause_start..]);
    }
}

/// "spell ... that wasn't cast" (Errant, Street Artist): a terminal relative
/// clause denying the cast itself, with no origin zone after it.
fn denies_spell_was_cast(tokens: &[OwnedLexToken]) -> bool {
    let words = parser_token_word_refs(tokens);
    crate::word_primitives::parse_sequence_suffix(&words, &["that", "wasnt", "cast"])
        || crate::word_primitives::parse_sequence_suffix(&words, &["that", "was", "not", "cast"])
        || crate::word_primitives::parse_sequence_suffix(&words, &["that", "werent", "cast"])
        || crate::word_primitives::parse_sequence_suffix(&words, &["that", "were", "not", "cast"])
}

fn positive_cast_origin_zone(tokens: &[OwnedLexToken]) -> Option<crate::Zone> {
    let words = parser_token_word_refs(tokens);
    let from = crate::word_primitives::parse_last_sequence_start(&words, &["cast", "from"])
        .map(|index| index + 2)?;
    let origin_words = words.get(from..)?;

    if crate::word_primitives::parse_sequence_prefix(origin_words, &["outside", "the", "game"]) {
        return Some(crate::Zone::OutsideGame);
    }
    if crate::word_primitives::parse_any_sequence_prefix(
        origin_words,
        &[&["the", "command", "zone"], &["command", "zone"]],
    ) {
        return Some(crate::Zone::Command);
    }
    // The origin is a prefix of the remaining subject, not necessarily its
    // final word: `from your hand with mana value 7 or greater` must retain
    // Hand even though characteristic qualifiers follow it.
    origin_words
        .iter()
        .take(4)
        .find_map(|word| super::util::parse_zone_word(word))
}

fn object_filter_word_is_any(word: &str, candidates: &[&str]) -> bool {
    candidates.contains(&word)
}

fn object_filter_word_is_other_or_another(word: &str) -> bool {
    object_filter_word_is_any(word, &["other", "another"])
}

fn preserve_union_surface(filter: &mut ObjectFilter, tokens: &[OwnedLexToken]) {
    if tokens.iter().any(|token| token.matches_word("and/or")) {
        filter.set_union_connective(ObjectFilterUnionConnective::AndOr);
    }

    let selector_member_count = filter.card_types.len()
        + filter.all_card_types.len()
        + filter.subtypes.len()
        + filter.all_subtypes.len()
        + filter.supertypes.len();
    let words = parser_token_word_refs(tokens);
    let is_selector_member = |word: &str| {
        parse_card_type(word).is_some_and(|card_type| {
            filter.card_types.iter().any(|item| item == &card_type)
                || filter.all_card_types.iter().any(|item| item == &card_type)
        }) || parse_subtype_flexible(word).is_some_and(|subtype| {
            filter.subtypes.iter().any(|item| item == &subtype)
                || filter.all_subtypes.iter().any(|item| item == &subtype)
        }) || parse_supertype_word(word)
            .is_some_and(|supertype| filter.supertypes.iter().any(|item| item == &supertype))
    };
    let has_plain_and = words.iter().enumerate().any(|(index, word)| {
        *word == "and"
            && index > 0
            && words
                .get(index - 1)
                .is_some_and(|left| is_selector_member(left))
            && words
                .get(index + 1)
                .is_some_and(|right| is_selector_member(right))
    });
    let has_disjunction = tokens
        .iter()
        .any(|token| token.matches_word("or") || token.matches_word("and/or"));
    if selector_member_count >= 2 && has_plain_and && !has_disjunction {
        // A shared terminal noun can flatten "instant and sorcery card" to
        // one executable filter. Retain the inclusive authored conjunction
        // even though no `any_of` branches are needed for matching.
        filter.set_conjunctive_set_surface(true);
    }

    let subtype_member_count = filter.subtypes.len() + filter.excluded_subtypes.len();
    if subtype_member_count < 2 {
        return;
    }

    let serial_or = subtype_member_count >= 3
        && filter.union_connective() == ObjectFilterUnionConnective::Or
        && tokens.iter().any(OwnedLexToken::is_comma)
        && crate::word_primitives::sequence_occurs(&words, &["or"]);
    filter.set_serial_or_list_surface(serial_or);

    let first_member = crate::slice_primitives::select_position(&words, |word| {
        parse_subtype_flexible(word).is_some_and(|subtype| {
            filter.subtypes.iter().any(|item| item == &subtype)
                || filter.excluded_subtypes.iter().any(|item| item == &subtype)
        })
    });
    let shared_article = first_member
        .and_then(|index| index.checked_sub(1))
        .and_then(|index| words.get(index))
        .is_some_and(|word| matches!(*word, "a" | "an"))
        && !filter.has_explicit_union_branch_articles();
    filter.set_shared_indefinite_article_surface(shared_article);
}

fn preserve_controller_qualifier_order_words(filter: &mut ObjectFilter, words: &[&str]) {
    if filter.controller.is_none() {
        return;
    }

    // This is presentation-only metadata: retain any authored restrictive
    // phrase that precedes controller scope, rather than limiting the signal
    // to keyword-ability tails. Numeric comparisons ("with power 4 or
    // greater") and chosen-characteristic predicates ("of the chosen type")
    // need the same ordering treatment.
    let qualifier = words.iter().enumerate().find_map(|(idx, word)| {
        (matches!(
            *word,
            "with" | "without" | "chosen" | "that's" | "named" | "attached" | "cast" | "put"
        ) || matches!(*word, "that" | "which")
            && words.get(idx + 1).is_some_and(|next| {
                matches!(
                    *next,
                    "has"
                        | "have"
                        | "is"
                        | "isn't"
                        | "isnt"
                        | "was"
                        | "were"
                        | "shares"
                        | "shared"
                        | "entered"
                        | "dealt"
                        | "attacked"
                        | "blocked"
                        | "died"
                )
            }))
        .then_some(idx)
    });
    let controller = crate::slice_primitives::select_position(words, |word| {
        matches!(*word, "control" | "controls")
    });
    filter.set_controller_after_qualifiers_surface(
        matches!((qualifier, controller), (Some(qualifier), Some(controller)) if qualifier < controller),
    );
}

fn preserve_controller_qualifier_order(filter: &mut ObjectFilter, tokens: &[OwnedLexToken]) {
    let words = parser_token_word_refs(tokens);
    preserve_controller_qualifier_order_words(filter, &words);
}

/// Parse an explicitly generic card noun whose only characteristic is a
/// typed tail decoration, such as "a card with doctor's companion". Sending
/// the whole phrase through the characteristic grammar lets words inside the
/// ability name masquerade as card characteristics (for example, `doctor's`
/// as the Doctor subtype) before the same tail is also recognized as an
/// ability marker.
fn parse_generic_card_tail_filter(tokens: &[OwnedLexToken]) -> Option<ObjectFilter> {
    let words = TokenWordView::new(tokens).to_word_refs();
    let words = non_article_word_refs(&words);
    if words.len() > 2
        && matches!(words[0], "card" | "cards")
        && matches!(words[1], "with" | "without")
        && let Some((constraint, consumed)) = parse_filter_keyword_constraint_words(&words[2..])
        && consumed == words.len() - 2
    {
        // "card with flash": the card noun and the with/without link are
        // read here; the keyword constraint read its own words.
        crate::word_claims::claim_words(&words[..2]);
        let mut filter = ObjectFilter::default();
        filter.set_explicit_card_noun(true);
        apply_filter_keyword_constraint(&mut filter, constraint, words[1] == "without");
        return Some(filter);
    }

    let split = parse_filter_tail_decoration_tokens(tokens)?;
    let base_words = parser_token_word_refs(&split.base_tokens);
    let base_words = non_article_word_refs(&base_words);
    if !crate::word_primitives::parse_any_sequence_complete(&base_words, &[&["card"], &["cards"]]) {
        return None;
    }

    let mut filter = ObjectFilter::default();
    filter.set_explicit_card_noun(true);
    apply_filter_tail_decoration(&mut filter, split.decoration);
    Some(filter)
}

fn normalize_generic_card_ability_tail(tokens: &[OwnedLexToken], filter: &mut ObjectFilter) {
    let words = TokenWordView::new(tokens).to_word_refs();
    let words = non_article_word_refs(&words);
    let generic_card_tail = words.len() > 2
        && matches!(words[0], "card" | "cards")
        && matches!(words[1], "with" | "without");
    let has_typed_ability_constraint = !filter.static_abilities.is_empty()
        || !filter.excluded_static_abilities.is_empty()
        || !filter.ability_markers.is_empty()
        || !filter.excluded_ability_markers.is_empty();
    if !generic_card_tail || !has_typed_ability_constraint {
        return;
    }

    // The noun before the tail is deliberately untyped. Characteristic words
    // found inside an ability name therefore cannot also constrain the card's
    // type (for example, Doctor in "doctor's companion").
    // Only clear the battlefield zone that was inferred from a characteristic
    // word inside the ability name (for example, Doctor in "doctor's
    // companion"). Explicit source locations such as "card with cycling from
    // your graveyard" are semantic and must survive this normalization.
    if filter.zone == Some(crate::Zone::Battlefield)
        && !crate::word_primitives::sequence_occurs(&words, &["battlefield"])
    {
        filter.zone = None;
    }
    filter.card_types.clear();
    filter.all_card_types.clear();
    filter.excluded_card_types.clear();
    filter.subtypes.clear();
    filter.all_subtypes.clear();
    filter.excluded_subtypes.clear();
    filter.supertypes.clear();
    filter.excluded_supertypes.clear();
    filter.set_explicit_card_noun(true);
}

/// Parse an explicit union whose Oracle text repeats a complete card noun for
/// every arm, such as "a Doctor card, a card with cycling, or a Vehicle card"
/// or "Assassin card or card with freerunning from your graveyard."
/// The ordinary characteristic-union grammar intentionally merges shorter
/// forms like "an instant or sorcery card"; repeated complete nouns instead
/// need independent filters so branch-local predicates are not lost.
fn parse_explicit_card_filter_disjunction(
    tokens: &[OwnedLexToken],
    other: bool,
) -> Result<Option<ObjectFilter>, CardTextError> {
    let segments = split_lexed_slices_on_or(tokens);
    let explicit_branch_articles = segments.iter().all(|segment| {
        parser_token_word_refs(segment)
            .first()
            .is_some_and(|word| matches!(*word, "a" | "an"))
    });
    if segments.len() < 2
        || !segments.iter().all(|segment| {
            let words = parser_token_word_refs(segment);
            words.iter().any(|word| matches!(*word, "card" | "cards"))
        })
    {
        return Ok(None);
    }

    let mut arms = Vec::with_capacity(segments.len());
    for &segment in &segments {
        arms.push(parse_object_filter(segment, other)?);
    }

    // A source-zone phrase authored only after the last complete union arm
    // scopes the whole selection: "Assassin card or card with freerunning
    // from your graveyard." The standalone arm parser necessarily gives the
    // earlier card noun its ordinary battlefield default. Lift the explicit
    // nonbattlefield scope only when every earlier arm has exactly that
    // default and the final arm's own words name its parsed zone.
    let final_words = segments
        .last()
        .copied()
        .map(parser_token_word_refs)
        .unwrap_or_default();
    let shared_zone = arms.last().and_then(|arm| arm.zone).filter(|zone| {
        *zone != Zone::Battlefield
            && final_words.iter().any(|word| {
                matches!(
                    (*zone, *word),
                    (Zone::Graveyard, "graveyard")
                        | (Zone::Hand, "hand")
                        | (Zone::Library, "library")
                        | (Zone::Exile, "exile")
                        | (Zone::Command, "command")
                )
            })
    });
    let shared_owner = arms.last().and_then(|arm| arm.owner.clone());
    if let Some(shared_zone) = shared_zone
        && arms[..arms.len() - 1].iter().all(|arm| {
            matches!(arm.zone, None | Some(Zone::Battlefield))
                && arm.owner.is_none()
                && arm.controller.is_none()
        })
    {
        for arm in &mut arms {
            arm.zone = None;
            arm.owner = None;
        }
        let mut union = ObjectFilter::from(ironsmith_core::filter_model::ObjectFilterFields {
            zone: Some(shared_zone),
            owner: shared_owner,
            any_of: arms,
            ..ironsmith_core::filter_model::ObjectFilterFields::from(ObjectFilter::default())
        });
        preserve_union_surface(&mut union, tokens);
        union.set_explicit_union_branch_articles(explicit_branch_articles);
        return Ok(Some(union));
    }

    let mut union = ObjectFilter::from(ironsmith_core::filter_model::ObjectFilterFields {
        any_of: arms,
        ..ironsmith_core::filter_model::ObjectFilterFields::from(ObjectFilter::default())
    });
    preserve_union_surface(&mut union, tokens);
    union.set_explicit_union_branch_articles(explicit_branch_articles);
    Ok(Some(union))
}

/// Preserve a subtype-or-colored-permanent selector as a real disjunction.
///
/// A shared terminal noun normally lets the characteristic grammar flatten
/// forms such as `instant or sorcery spell`. That is not valid for
/// `an Island or blue permanent`: the subtype belongs to one arm while the
/// color and permanent domain belong to the other. Reuse the branch-scoped
/// union parser, but claim only this mixed selector shape so ordinary shared
/// terminal type lists keep their established representation.
fn parse_subtype_or_colored_permanent_disjunction(
    tokens: &[OwnedLexToken],
    other: bool,
) -> Option<ObjectFilter> {
    let words = parser_token_word_refs(tokens);
    if !words
        .iter()
        .any(|word| matches!(*word, "permanent" | "permanents"))
        || words.iter().filter(|word| **word == "or").count() != 1
    {
        return None;
    }

    let union = parse_branch_scoped_object_filter_union_lexed(tokens, other)?;
    let has_subtype_arm = union.any_of.iter().any(|branch| {
        !branch.subtypes.is_empty()
            && branch.colors.is_none()
            && branch.card_types.is_empty()
            && branch.all_card_types.is_empty()
    });
    let has_colored_permanent_arm = union.any_of.iter().any(|branch| {
        branch.colors.is_some()
            && (!branch.card_types.is_empty()
                || !branch.all_card_types.is_empty()
                // The zone-only battlefield noun "permanent" (CR 110.4c).
                || branch.zone == Some(Zone::Battlefield)
                || union.zone == Some(Zone::Battlefield))
    });
    (has_subtype_arm && has_colored_permanent_arm).then_some(union)
}

/// Preserve a color-or-card-type selector as a real disjunction.
///
/// In `a black or artifact creature` or `a red or artifact source you
/// control`, the color and the card-type adjective are the two alternatives
/// and the terminal noun (with its controller/zone tail) is shared. The
/// characteristic grammar would otherwise fold the color onto the filter and
/// read `or` as joining the two card-type words (`black artifact or
/// creature`). Claim only `[article] <color> or <card type> <noun> ...` with a
/// single `or`; color-or-color and type-or-type lists keep their established
/// representation.
fn parse_color_or_card_type_disjunction(
    tokens: &[OwnedLexToken],
    other: bool,
    parse_rest: fn(&[OwnedLexToken], bool) -> Result<ObjectFilter, CardTextError>,
) -> Result<Option<ObjectFilter>, CardTextError> {
    if tokens.iter().filter(|token| token.matches_word("or")).count() != 1 {
        return Ok(None);
    }
    let Some(or_idx) = tokens.iter().position(|token| token.matches_word("or")) else {
        return Ok(None);
    };
    if or_idx == 0 {
        return Ok(None);
    }
    let color_idx = or_idx - 1;
    let type_idx = or_idx + 1;
    let (Some(color), Some(card_type)) = (
        tokens[color_idx].as_word().and_then(super::util::parse_color),
        tokens.get(type_idx).and_then(OwnedLexToken::as_word).and_then(parse_card_type),
    ) else {
        return Ok(None);
    };
    // A bare `red or artifact` is the descriptor before a separately parsed
    // head noun (`a red or artifact source you control`), so the alternatives
    // carry no shared selector of their own.
    let noun = tokens.get(type_idx + 1).map(OwnedLexToken::as_word);
    let noun_is_object = match noun {
        None => true,
        Some(None) => false,
        Some(Some(noun)) => parse_card_type(noun).is_some()
        || matches!(
            noun,
            "permanent"
                | "permanents"
                | "source"
                | "sources"
                | "card"
                | "cards"
                | "spell"
                | "spells"
        ),
    };
    // Only an optional article may precede the color alternative.
    let prefix_is_article = tokens[..color_idx]
        .iter()
        .all(|token| token.as_word().is_some_and(|word| matches!(word, "a" | "an")));
    if !noun_is_object || !prefix_is_article {
        return Ok(None);
    }

    let mut filter = if noun.is_none() {
        ObjectFilter::from(ironsmith_core::filter_model::ObjectFilterFields {
            other,
            ..ironsmith_core::filter_model::ObjectFilterFields::from(ObjectFilter::default())
        })
    } else {
        let mut rest = tokens[..color_idx].to_vec();
        rest.extend_from_slice(&tokens[type_idx + 1..]);
        parse_rest(&rest, other)?
    };
    if !filter.any_of.is_empty() || filter.colors.is_some() {
        return Ok(None);
    }
    filter.any_of = vec![
        ObjectFilter::from(ironsmith_core::filter_model::ObjectFilterFields {
            colors: Some(color),
            ..ironsmith_core::filter_model::ObjectFilterFields::from(ObjectFilter::default())
        }),
        ObjectFilter::default().with_type(card_type),
    ];
    filter.set_union_connective(ObjectFilterUnionConnective::Or);
    // `<color> or <card type>`, read word by word above.
    crate::word_claims::claim_tokens(&tokens[color_idx..=type_idx]);
    Ok(Some(filter))
}

pub(super) fn slice_has<T: PartialEq>(items: &[T], expected: &T) -> bool {
    crate::slice_primitives::contains(items, expected)
}

pub(super) fn set_has<T: Eq + std::hash::Hash>(
    items: &std::collections::HashSet<T>,
    expected: &T,
) -> bool {
    items.iter().any(|item| item == expected)
}

pub(super) fn push_unique<T: PartialEq>(items: &mut Vec<T>, value: T) {
    if !items.contains(&value) {
        items.push(value);
    }
}

pub(super) fn parse_attached_reference_or_another_disjunction(
    tokens: &[OwnedLexToken],
) -> Result<Option<ObjectFilter>, CardTextError> {
    let segments = split_lexed_slices_on_or(tokens);
    if segments.len() != 2 {
        return Ok(None);
    }

    let first_word_view = TokenWordView::new(segments[0]);
    let first_words = non_article_word_refs(&first_word_view.to_word_refs());
    let second_word_view = TokenWordView::new(segments[1]);
    let second_words = non_article_word_refs(&second_word_view.to_word_refs());

    let first_is_attached_reference = first_words.first().is_some_and(|word| {
        object_filter_word_is_any(word, &["attached", "equipped", "enchanted"])
    });
    let second_starts_with_other = second_words
        .first()
        .is_some_and(|word| object_filter_word_is_other_or_another(word));
    if !first_is_attached_reference || !second_starts_with_other {
        return Ok(None);
    }

    let first_other = first_words
        .first()
        .is_some_and(|word| object_filter_word_is_other_or_another(word));
    let second_other = second_words
        .first()
        .is_some_and(|word| object_filter_word_is_other_or_another(word));

    let first_filter = parse_object_filter(segments[0], first_other)?;
    let second_filter = parse_object_filter(segments[1], second_other)?;

    let mut disjunction = ObjectFilter::default();
    disjunction.any_of = vec![first_filter, second_filter];
    Ok(Some(disjunction))
}

/// A terminal `spell` noun scopes over every characteristic in a preceding
/// coordinated list.
///
/// For example, `instant or sorcery spell you control with mana value X`
/// names one stack-object filter. Treating the two card types as independently
/// scoped union arms strands `spell`, controller, and mana-value facts on only
/// the final arm. The ordinary complete-filter grammar already preserves the
/// shared typed facts, so keep this shape out of the branch-scoped union path.
pub fn has_shared_terminal_object_noun(tokens: &[OwnedLexToken]) -> bool {
    let is_shared_noun = |token: &OwnedLexToken| {
        token.is_word("card")
            || token.is_word("cards")
            || token.is_word("spell")
            || token.is_word("spells")
            || token.is_word("permanent")
            || token.is_word("permanents")
    };
    let Some(noun_idx) = crate::slice_primitives::select_last_position(tokens, is_shared_noun)
    else {
        return false;
    };
    // A noun immediately after a conjunction is its own arm: "Giant,
    // Wizard, or spell" includes subtype permanents and arbitrary spells.
    // In "Giant or Wizard spell", the terminal noun is instead shared.
    if tokens[..noun_idx].iter().rev().find_map(OwnedLexToken::as_word)
        .is_some_and(|word| matches!(word, "or" | "and" | "and/or")) {
        return false;
    }
    if tokens[..=noun_idx]
        .iter()
        .filter(|token| is_shared_noun(token))
        .count()
        != 1
    {
        return false;
    }
    if !tokens[..noun_idx]
        .iter()
        .any(|token| token.matches_word("and") || token.matches_word("or") || token.matches_word("and/or"))
    {
        return false;
    }

    let Some(head) = parse_simple_object_filter_lexed(&tokens[..=noun_idx], false) else {
        return false;
    };
    // A branch-local exclusion such as `non-Aura` is represented by the
    // simple grammar as selector-only `any_of` arms. Those arms still share
    // the one terminal `card` noun and its trailing domain; treating them as
    // independently scoped domains strands the graveyard and mana-value
    // qualifiers on only the final arm.
    let selector_only_card_type_union = !head.any_of.is_empty()
        && head.any_of.iter().all(|branch| {
            if branch.card_types.len() != 1 || !branch.all_card_types.is_empty() {
                return false;
            }
            let mut remainder = branch.clone();
            remainder.card_types.clear();
            remainder.excluded_card_types.clear();
            remainder.excluded_subtypes.clear();
            remainder.excluded_supertypes.clear();
            remainder.excluded_colors = ColorSet::new();
            remainder == ObjectFilter::default()
        });
    let characteristic_count = if selector_only_card_type_union {
        head.any_of
            .iter()
            .map(|branch| branch.card_types.len())
            .sum()
    } else {
        head.card_types.len()
            + head.all_card_types.len()
            + head.subtypes.len()
            + head.all_subtypes.len()
            + head.supertypes.len()
    };
    let shared_spell_noun = tokens[noun_idx].is_word("spell") || tokens[noun_idx].is_word("spells");
    characteristic_count >= 2
        && (head.any_of.is_empty() || selector_only_card_type_union)
        && head.excluded_card_types.is_empty()
        && head.excluded_subtypes.is_empty()
        && head.excluded_supertypes.is_empty()
        && (!shared_spell_noun
            || (head.zone == Some(crate::Zone::Stack)
                && head.stack_kind == Some(crate::filter::StackObjectKind::Spell)))
}

fn has_requantified_comma_collection(tokens: &[OwnedLexToken]) -> bool {
    tokens.iter().filter(|token| token.is_comma()).count() >= 2
        && tokens
            .iter()
            .filter(|token| token.matches_word("all") || token.matches_word("each"))
            .count()
            >= 2
}

fn preserve_explicit_spell_domain(filter: &mut ObjectFilter, tokens: &[OwnedLexToken]) {
    // "spell or permanent that's red or green" (Aether Gust): the spell noun
    // names one arm of a mixed-domain union; hoisting the stack domain onto
    // the whole filter would exclude the permanent arm.
    if filter
        .any_of
        .iter()
        .any(|arm| arm.zone.is_some_and(|zone| zone != crate::Zone::Stack))
    {
        return;
    }
    let words = TokenWordView::new(tokens).to_word_refs();
    let has_domain_noun = words.iter().enumerate().any(|(index, word)| {
        matches!(*word, "spell" | "spells")
            && !index
                .checked_sub(1)
                .and_then(|previous| words.get(previous))
                .is_some_and(|previous| matches!(*previous, "this" | "that" | "the" | "triggering"))
            // "the exiled spell's mana value": a possessor inside a value
            // expression names another object, not this filter's domain.
            && !words.get(index + 1).is_some_and(|next| {
                matches!(
                    *next,
                    "mana" | "power" | "toughness" | "controller" | "owner" | "name" | "colors"
                )
            })
    });
    if has_domain_noun {
        filter.zone = Some(crate::Zone::Stack);
        filter.stack_kind = Some(crate::filter::StackObjectKind::Spell);
        filter.has_mana_cost = true;
    }
}

fn preserve_public_spell_filter_facts(filter: &mut ObjectFilter, tokens: &[OwnedLexToken]) {
    if let Some(zone) = excluded_cast_origin_zone(tokens) {
        filter.excluded_cast_origin_zone = Some(zone);
        filter.excluded_cast_zone_owner = excluded_cast_zone_owner(tokens);
        claim_excluded_cast_origin(tokens);
        preserve_explicit_spell_domain(filter, tokens);
    }
    if denies_spell_was_cast(tokens) {
        filter.not_cast = true;
        preserve_explicit_spell_domain(filter, tokens);
    }

    let words = parser_token_word_refs(tokens);
    // Retain all three characteristic alternatives and their source-owned
    // numeric reference before the generic adjective union can narrow them.
    if let Some(axes) = crate::grammar::filters::parse_source_number_spell_axes(&words) {
        filter.any_of = axes.any_of.clone();
        filter.mana_value = None;
        filter.power = None;
        filter.toughness = None;
    }
    if filter.zone == Some(Zone::Stack)
        && filter.stack_kind == Some(crate::filter::StackObjectKind::Spell)
        && crate::word_primitives::parse_sequence_suffix(&words, &["with", "a", "single", "target"])
    {
        filter.target_count = Some(crate::effect::ChoiceCount::exactly(1));
    }
}

fn preserve_terminal_characteristic_union_domain(
    filter: &mut ObjectFilter,
    tokens: &[OwnedLexToken],
) {
    let words = parser_token_word_refs(tokens);
    let has_one_shared_card_noun = words
        .iter()
        .filter(|word| matches!(**word, "card" | "cards"))
        .count()
        == 1;
    let characteristic_only_union = filter.any_of.len() >= 2
        && filter.any_of.iter().all(|branch| {
            branch.card_types.is_empty()
                && branch.all_card_types.is_empty()
                && branch.controller.is_none()
                && (!branch.supertypes.is_empty() || !branch.subtypes.is_empty())
        });
    if !has_one_shared_card_noun || !characteristic_only_union {
        return;
    }

    let mut shared_zone = filter.zone;
    if shared_zone.is_none() {
        for branch in &filter.any_of {
            if let Some(zone) = branch.zone
                && zone != Zone::Battlefield
            {
                shared_zone = Some(zone);
                break;
            }
        }
    }
    let shared_owner = filter
        .owner
        .clone()
        .or_else(|| filter.any_of.iter().find_map(|branch| branch.owner.clone()));
    if shared_zone.is_none() && shared_owner.is_none() {
        return;
    }

    filter.zone = shared_zone;
    filter.owner = shared_owner;
    for branch in &mut filter.any_of {
        branch.zone = None;
        branch.owner = None;
    }
}

/// "enchantment, instant, or sorcery card ... from an opponent's graveyard"
/// (Saruman of Many Colors): one terminal `card` noun and one zone phrase
/// qualify every listed card type. A permanent-type arm left on the default
/// battlefield domain would make the union reach an unrelated permanent, so
/// the arms adopt the one non-battlefield zone (and its owner) the list names.
fn share_terminal_card_type_union_zone(filter: &mut ObjectFilter, tokens: &[OwnedLexToken]) {
    let words = parser_token_word_refs(tokens);
    let has_one_shared_card_noun = words
        .iter()
        .filter(|word| matches!(**word, "card" | "cards"))
        .count()
        == 1;
    // An arm with its own explicit zone ("target creature on the battlefield
    // or creature card in a graveyard", Taskmaster; "creatures from the
    // battlefield and/or creature cards from graveyards", Angel of Serenity)
    // keeps it; and a repeated type ("creature ... or creature card") means
    // the arms are separate noun phrases, not one shared-noun type list.
    let names_battlefield = words.iter().any(|word| *word == "battlefield");
    let mut seen_types = Vec::new();
    let repeated_type = filter.any_of.iter().any(|branch| {
        branch.card_types.iter().any(|card_type| {
            let repeated = seen_types.contains(card_type);
            seen_types.push(*card_type);
            repeated
        })
    });
    if !has_one_shared_card_noun
        || names_battlefield
        || repeated_type
        || filter.any_of.len() < 2
        || !filter.any_of.iter().all(|branch| {
            !branch.card_types.is_empty() && branch.controller.is_none() && branch.any_of.is_empty()
        })
    {
        return;
    }
    let mut shared = None;
    for branch in &filter.any_of {
        let Some(zone) = branch.zone.filter(|zone| *zone != Zone::Battlefield) else {
            continue;
        };
        match &shared {
            None => shared = Some((zone, branch.owner.clone())),
            Some((seen_zone, seen_owner)) => {
                if *seen_zone != zone || *seen_owner != branch.owner {
                    return;
                }
            }
        }
    }
    let Some((zone, owner)) = shared else {
        return;
    };
    for branch in &mut filter.any_of {
        if branch.zone == Some(Zone::Battlefield) && branch.owner.is_none() {
            branch.zone = Some(zone);
            branch.owner = owner.clone();
        }
    }
}

/// A singular chosen-object noun identifies the earlier choice (CR 700.7).
/// Keep its authored noun for rendering without imposing a current card type.
/// Qualified or plural filters retain their ordinary type predicates.
pub(crate) fn preserve_chosen_object_reference_noun(
    filter: &mut ObjectFilter,
    tokens: &[OwnedLexToken],
) {
    let Some(chosen) = crate::grammar::targets::parse_chosen_object_target(tokens) else {
        return;
    };
    let words = crate::lexer::token_word_refs(chosen.filter_tokens);
    use crate::types::CardType;
    let card_type = match words.as_slice() {
        ["creature"] => CardType::Creature,
        ["artifact"] => CardType::Artifact,
        ["enchantment"] => CardType::Enchantment,
        ["land"] => CardType::Land,
        ["planeswalker"] => CardType::Planeswalker,
        ["battle"] => CardType::Battle,
        _ => return,
    };
    if filter.card_types.as_slice() == [card_type]
        && filter.all_card_types.is_empty()
        && filter.tagged_constraints.iter().any(|constraint| {
            constraint.tag.as_str()
                == crate::tag::CompilerReferenceTag::ChosenObjects
                    .key()
                    .as_str()
                && constraint.relation == crate::filter::TaggedOpbjectRelation::IsTaggedObject
        })
    {
        filter.card_types.clear();
        filter.set_explicit_card_type_noun(Some(card_type));
    }
}

/// "cards in your graveyard that are instant cards, sorcery cards, and/or
/// have an Adventure" (Frantic Firebolt): every relative-selector branch
/// counts in the authored zone domain. A branch-scoped union can leave the
/// zone/owner on its first branch only, so a later branch (here "have an
/// Adventure") would otherwise default to the battlefield.
fn share_relative_selector_zone_domain(filter: &mut ObjectFilter, filter_words: &[&str]) {
    let Some(relative_idx) = filter_words.iter().position(|word| matches!(*word, "that" | "which"))
    else {
        return;
    };
    if !filter_words[..relative_idx]
        .iter()
        .any(|word| matches!(*word, "graveyard" | "graveyards" | "exile" | "hand" | "library"))
    {
        return;
    }
    if filter.any_of.len() < 2 {
        return;
    }
    let Some(domain) = filter
        .any_of
        .iter()
        .find(|branch| matches!(branch.zone, Some(zone) if zone != Zone::Battlefield))
        .map(|branch| (branch.zone, branch.owner.clone(), branch.single_graveyard))
    else {
        return;
    };
    for branch in &mut filter.any_of {
        if matches!(branch.zone, None | Some(Zone::Battlefield))
            && branch.owner.is_none()
            && branch.controller.is_none()
        {
            branch.zone = domain.0;
            branch.owner = domain.1.clone();
            branch.single_graveyard = domain.2;
        }
    }
}

fn finalize_public_object_filter(
    mut filter: ObjectFilter,
    tokens: &[OwnedLexToken],
) -> ObjectFilter {
    share_relative_selector_zone_domain(&mut filter, &parser_token_word_refs(tokens));
    apply_phyrexian_mana_cost_predicate(&mut filter, tokens);
    split_enchanted_or_equipped_disjunction(&mut filter, tokens);
    let words = parser_token_word_refs(tokens);
    if words
        .word_windows(3)
        .any(|part| crate::word_primitives::equals(&part, &["that", "are", "enchanted"]))
        || words
            .word_windows(2)
            .any(|part| crate::word_primitives::equals(&part, &["enchanted", "creatures"]))
        || words
            .word_windows(3)
            .any(|part| crate::word_primitives::equals(&part, &["an", "enchanted", "creature"]))
        // "untap each enchanted permanent you control" (Estrid, the Masked;
        // Preston Garvey, Minuteman): a quantified selector never names the
        // single object this Aura enchants.
        || words.word_windows(2).any(|part| {
            crate::word_primitives::equals(&part, &["each", "enchanted"])
                || crate::word_primitives::equals(&part, &["all", "enchanted"])
                || crate::word_primitives::equals(&part, &["enchanted", "permanents"])
        })
    {
        filter
            .tagged_constraints
            .retain(|constraint| constraint.tag.as_str() != "enchanted");
        let mut aura = ObjectFilter::default();
        aura.subtypes.push(crate::types::Subtype::Aura);
        // "creatures that are enchanted by an Aura you control": the Aura's
        // controller constrains the attachment, not the enchanted creature.
        if words.word_windows(6).any(|part| {
            crate::word_primitives::equals(&part, &["enchanted", "by", "an", "aura", "you", "control"])
        }) || words
            .word_windows(5)
            .any(|part| crate::word_primitives::equals(&part, &["enchanted", "by", "auras", "you", "control"]))
        {
            aura.controller = Some(PlayerFilter::You);
        }
        filter.with_attached_object = Some(Box::new(aura));
    }

    super::grammar::filters::apply_supertype_or_mana_capability_union(&mut filter, tokens);
    preserve_combat_role_disjunction(&mut filter, tokens);
    crate::util::split_cross_dimension_adjective_disjunction(
        &mut filter,
        &parser_token_word_refs(tokens),
    );
    preserve_public_spell_filter_facts(&mut filter, tokens);
    // A quantified stack-object selector still includes the ability arm.
    // The noun pass's spell defaults must not require that arm to have a
    // mana cost or turn "spell or ability" into "spell".
    let head = words.strip_prefix(&["a"]).unwrap_or(&words);
    if matches!(head, ["spell" | "spells", "or", "ability" | "abilities", ..]) {
        filter.zone = Some(Zone::Stack);
        filter.stack_kind = Some(crate::filter::StackObjectKind::SpellOrAbility);
        filter.has_mana_cost = false;
    }
    preserve_terminal_characteristic_union_domain(&mut filter, tokens);
    share_terminal_card_type_union_zone(&mut filter, tokens);
    preserve_chosen_object_reference_noun(&mut filter, tokens);
    expand_scoped_subtype_filter_atoms(deduplicate_tagged_constraints(filter))
}

/// Operate only on semantic subtype atoms already consumed by a reader.
/// Names, quoted text and ordinary nouns are never rewritten.
fn expand_scoped_subtype_filter_atoms(mut filter: ObjectFilter) -> ObjectFilter {
    filter.any_of = filter.any_of.clone().into_iter().map(expand_scoped_subtype_filter_atoms).collect();
    for field in { let fields__ = &mut *filter; [&mut fields__.mana_from_source_spent_to_cast, &mut fields__.targets_object,
        &mut fields__.targets_only_object, &mut fields__.not_targeted_by_ability_from,
        &mut fields__.attached_to_object,
        &mut fields__.with_attached_object, &mut fields__.without_attached_object,
        &mut fields__.could_enchant_object, &mut fields__.controller_controls,
        &mut fields__.blocked_or_was_blocked_by_this_turn] } {
        if let Some(inner) = field.take() { *field = Some(Box::new(expand_scoped_subtype_filter_atoms(*inner))); }
    }
    if let Some(would) = filter.would_act_on.as_mut() {
        *would.object = expand_scoped_subtype_filter_atoms(std::mem::take(&mut *would.object));
    }
    // Positive disjunction and negative exclusion are both idempotent: a
    // repeated finalization only encounters members already in the vector.
    // A spelling's alternatives are limited to the families its card-type
    // noun admits: "Urza's land" is the land type, never the planeswalker
    // type Urza.
    let card_types = filter.card_types.clone();
    let admitted = |variant: &crate::types::Subtype| {
        use crate::types::CardType as T;
        use crate::types::SubtypeFamily as F;
        card_types.is_empty() || card_types.iter().any(|card_type| {
            let families: &[F] = match card_type {
                T::Land => &[F::Land],
                T::Creature | T::Kindred => &[F::Creature],
                T::Artifact => &[F::Artifact],
                T::Enchantment => &[F::Enchantment],
                T::Planeswalker => &[F::Planeswalker],
                T::Instant | T::Sorcery => &[F::Spell, F::Creature],
                T::Battle => &[F::Battle],
                _ => return true,
            };
            families.iter().any(|family| variant.belongs_to_family(*family))
        })
    };
    for subtype in filter.subtypes.clone() {
        for variant in crate::grammar::leaf::ambiguous_subtype_spellings(&subtype.to_string()) {
            if !filter.subtypes.contains(&variant) && admitted(&variant) { filter.subtypes.push(variant); }
        }
    }
    for subtype in filter.excluded_subtypes.clone() {
        for variant in crate::grammar::leaf::ambiguous_subtype_spellings(&subtype.to_string()) {
            if !filter.excluded_subtypes.contains(&variant) && admitted(&variant) { filter.excluded_subtypes.push(variant); }
        }
    }
    // Each required printed subtype is a separate conjunction. A wrapper's
    // positive OR tests that name's family alternatives while its single
    // nested arm retains every other original constraint. No ambiguous
    // conjunction atoms remain, so nested re-finalization is idempotent.
    let required: Vec<_> = filter.all_subtypes.iter().filter_map(|subtype| {
        let choices = crate::grammar::leaf::ambiguous_subtype_spellings(&subtype.to_string());
        (!choices.is_empty()).then_some((*subtype, choices))
    }).collect();
    filter.all_subtypes.retain(|subtype| !required.iter().any(|(original, _)| original == subtype));
    for (_, choices) in required {
        filter = ObjectFilter::from(ironsmith_core::filter_model::ObjectFilterFields { subtypes: choices, any_of: vec![filter], ..Default::default() });
    }
    filter
}

/// Preserve a shared-terminal combat-role union as alternatives rather than
/// an impossible intersection. The ordinary atom parser intentionally
/// carries the terminal noun backward across `attacking or blocking
/// creature`, but its flat boolean representation would otherwise require a
/// candidate to be both attacking and blocking at once.
fn preserve_combat_role_disjunction(filter: &mut ObjectFilter, tokens: &[OwnedLexToken]) {
    if !filter.any_of.is_empty() {
        return;
    }
    // "attacking or blocking creature", "attacking or tapped creature"
    // (Dire Downdraft): two state adjectives sharing one terminal noun are
    // alternatives, not an intersection.
    let words = parser_token_word_refs(tokens);
    let state_word = |word: &str| matches!(word, "attacking" | "blocking" | "tapped");
    // "attacking, blocking, or tapped creature" (Sonar Strike): a serial
    // list of state adjectives (commas are not words) is one disjunction.
    let Some(states) = (0..words.len()).find_map(|start| {
        if !state_word(words[start]) {
            return None;
        }
        let mut states = vec![words[start]];
        let mut saw_or = false;
        let mut index = start + 1;
        while index < words.len() {
            if words[index] == "or"
                && words.get(index + 1).is_some_and(|word| state_word(word))
            {
                saw_or = true;
                states.push(words[index + 1]);
                index += 2;
            } else if state_word(words[index]) {
                states.push(words[index]);
                index += 1;
            } else {
                break;
            }
        }
        let mut distinct = states.clone();
        distinct.dedup();
        (saw_or && distinct.len() == states.len() && states.len() >= 2).then_some(states)
    }) else {
        return;
    };
    // The noun after the pair must be shared: "tapped or attacking creature".
    let flag = |filter: &ObjectFilter, word: &str| match word {
        "attacking" => filter.attacking,
        "blocking" => filter.blocking,
        _ => filter.tapped,
    };
    if !states.iter().any(|state| flag(filter, state)) {
        return;
    }
    if !states.contains(&"tapped") && !(filter.attacking && filter.blocking) {
        return;
    }

    filter.attacking = false;
    filter.blocking = false;
    filter.tapped = false;
    let card_types = std::mem::take(&mut filter.card_types);
    let all_card_types = std::mem::take(&mut filter.all_card_types);
    let explicit_card_type_noun = filter.explicit_card_type_noun();
    filter.set_explicit_card_type_noun(None);
    let branch = |word: &str| {
        let mut branch = ObjectFilter::default();
        match word {
            "attacking" => branch.attacking = true,
            "blocking" => branch.blocking = true,
            _ => branch.tapped = true,
        }
        branch.card_types = card_types.clone();
        branch.all_card_types = all_card_types.clone();
        branch.set_explicit_card_type_noun(explicit_card_type_noun);
        branch
    };
    filter.any_of = states.iter().map(|state| branch(state)).collect();
    filter.set_union_connective(ObjectFilterUnionConnective::Or);
}

/// The noun after `same name as` describes the comparison object, not
/// the selected objects. Parse the two operands independently.
pub(crate) fn parse_terminal_same_name_filter(
    tokens: &[OwnedLexToken],
    other: bool,
) -> Result<Option<ObjectFilter>, CardTextError> {
    let trimmed = crate::util::trim_edge_punctuation_tokens(tokens);
    // "Counter all spells with those names" (Grimoire Thief): the names of
    // the cards exiled with this source (CR 607.2a).
    if trimmed.len() > 3
        && parser_token_word_refs(&trimmed[trimmed.len() - 3..]) == ["with", "those", "names"]
    {
        let mut filter = parse_object_filter(&trimmed[..trimmed.len() - 3], other)?;
        crate::word_claims::claim_tokens(&trimmed[trimmed.len() - 3..]);
        filter
            .tagged_constraints
            .push(crate::target::TaggedObjectConstraint {
                tag: crate::tag::CompilerReferenceTag::SourceExiled.bind().into(),
                relation: TaggedOpbjectRelation::SameNameAsTagged,
            });
        return Ok(Some(filter));
    }
    let Some((start, _, reference)) = crate::grammar::primitives::find_prefix(trimmed, || {
        crate::grammar::primitives::any_phrase(&[
            &["with", "the", "same", "name", "as"],
            &["with", "same", "name", "as"],
            &["which", "have", "the", "same", "name", "as"],
            &["that", "has", "the", "same", "name", "as"],
            // "that shares a name with it": the same comparison (CR 201.2).
            &["that", "shares", "a", "name", "with"],
            &["that", "share", "a", "name", "with"],
        ])
    }) else {
        return Ok(None);
    };
    if start == 0 {
        return Ok(None);
    }
    // "all cards with the same name as that spell from their graveyard"
    // (Bloodbond March), "all other cards with the same name as that card
    // from your graveyard" (Rat King, Verminister): a zone qualifier after the
    // two-word reference still qualifies the head noun phrase.
    let (reference, head_tail): (&[OwnedLexToken], &[OwnedLexToken]) = match reference {
        [head, noun, tail @ ..]
            if (head.is_word("that") || head.is_word("this"))
                && !tail.is_empty()
                && noun
                    .as_word()
                    .and_then(ironsmith_core::SameNameAntecedentSurface::from_noun)
                    .is_some()
                && tail
                    .first()
                    .is_some_and(|token| token.is_any_word(&["from", "in", "on"])) =>
        {
            (&reference[..2], tail)
        }
        _ => (reference, &[]),
    };
    let reference_shape = match reference {
        [head, noun] if head.is_word("that") || head.is_word("this") => noun.as_word()
            .and_then(ironsmith_core::SameNameAntecedentSurface::from_noun)
            .map(|surface| (
                if head.is_word("this") { crate::tag::CompilerReferenceTag::SourceObject }
                else { crate::tag::CompilerReferenceTag::It }, Some(surface),
            )),
        [article, chosen, noun] if article.is_word("the") && chosen.is_word("chosen") => noun.as_word()
            .and_then(ironsmith_core::SameNameAntecedentSurface::from_noun)
            .map(|surface| (crate::tag::CompilerReferenceTag::It, Some(surface))),
        [article, exiled, card] if article.is_word("the") && exiled.is_word("exiled") && card.is_word("card") => {
            Some((crate::tag::CompilerReferenceTag::SourceExiled, Some(ironsmith_core::SameNameAntecedentSurface::Card)))
        }
        // "a card with the same name as one of the exiled cards" (Search the
        // City): any card linked to this source (CR 607.2a).
        [one, of, article, exiled, cards]
            if one.is_word("one")
                && of.is_word("of")
                && article.is_word("the")
                && exiled.is_word("exiled")
                && cards.is_word("cards") =>
        {
            Some((crate::tag::CompilerReferenceTag::SourceExiled, Some(ironsmith_core::SameNameAntecedentSurface::Card)))
        }
        [it] if it.is_word("it") => Some((crate::tag::CompilerReferenceTag::It, None)),
        _ => None,
    };
    let Some((tag, surface)) = reference_shape else {
        let words = parser_token_word_refs(reference);
        let recognized_reference = matches!(words.as_slice(),
            ["it", ..] | ["the", "exiled" | "chosen", ..] | ["that" | "this", ..]);
        if recognized_reference {
            return Err(CardTextError::ParseError("malformed terminal same-name reference".into()));
        }
        return Ok(None);
    };
    let mut filter = if head_tail.is_empty() {
        parse_object_filter(&trimmed[..start], other)?
    } else {
        let mut head = trimmed[..start].to_vec();
        head.extend_from_slice(head_tail);
        parse_object_filter(&head, other)?
    };
    // The relation marker and its reference are read here; a trailing zone
    // qualifier was read with the head.
    crate::word_claims::claim_tokens(&trimmed[start..trimmed.len() - head_tail.len()]);
    filter.set_same_name_antecedent_surface(surface);
    filter
        .tagged_constraints
        .push(crate::target::TaggedObjectConstraint {
            tag: tag.bind().into(),
            relation: TaggedOpbjectRelation::SameNameAsTagged,
        });
    Ok(Some(filter))
}

/// "<filter> with a different name than that spell": the trailing noun
/// names the comparison object, so the operands are parsed independently.
fn parse_terminal_different_name_filter(
    tokens: &[OwnedLexToken],
    other: bool,
) -> Result<Option<ObjectFilter>, CardTextError> {
    let trimmed = crate::util::trim_edge_punctuation_tokens(tokens);
    let Some((base_end, (), reference)) = crate::grammar::primitives::find_prefix(trimmed, || {
        winnow::combinator::alt((
            crate::grammar::primitives::phrase(&["with", "a", "different", "name", "than"]),
            crate::grammar::primitives::phrase(&["with", "a", "different", "name", "from"]),
        ))
    }) else {
        return Ok(None);
    };
    let (surface, tag) = match parser_token_word_refs(reference).as_slice() {
        ["that", noun] => (
            ironsmith_core::SameNameAntecedentSurface::from_noun(noun),
            crate::tag::CompilerReferenceTag::It.bind().into(),
        ),
        ["this", noun] => (
            ironsmith_core::SameNameAntecedentSurface::from_noun(noun),
            crate::tag::CompilerReferenceTag::SourceObject.bind().into(),
        ),
        _ => return Ok(None),
    };
    let Some(surface) = surface else {
        return Ok(None);
    };
    if base_end == 0 {
        return Ok(None);
    }
    let mut filter = parse_object_filter(&trimmed[..base_end], other)?;
    crate::word_claims::claim_tokens(&trimmed[base_end..]);
    filter.set_same_name_antecedent_surface(Some(surface));
    filter
        .tagged_constraints
        .push(crate::target::TaggedObjectConstraint {
            tag,
            relation: TaggedOpbjectRelation::DifferentNameFromTagged,
        });
    Ok(Some(filter))
}

/// "attacking or blocking creature whose controller controls an Island"
/// (Dwarven Sea Clan): the selector and the permanent its controller must
/// control.
fn split_whose_controller_controls(
    tokens: &[OwnedLexToken],
) -> Option<(&[OwnedLexToken], &[OwnedLexToken], &[OwnedLexToken])> {
    let index = tokens.windows(3).position(|window| {
        window[0].matches_word("whose")
            && window[1].matches_word("controller")
            && window[2].matches_word("controls")
    })?;
    let base = &tokens[..index];
    let mut controlled = &tokens[index + 3..];
    if controlled
        .first()
        .is_some_and(|token| token.is_word("a") || token.is_word("an"))
    {
        controlled = &controlled[1..];
    }
    (!base.is_empty() && !controlled.is_empty())
        .then_some((base, &tokens[index..index + 3], controlled))
}

fn parse_whose_controller_controls_filter(
    tokens: &[OwnedLexToken],
    other: bool,
    parse: fn(&[OwnedLexToken], bool) -> Result<ObjectFilter, CardTextError>,
) -> Result<Option<ObjectFilter>, CardTextError> {
    let Some((base, relation, controlled)) = split_whose_controller_controls(tokens) else {
        return Ok(None);
    };
    let mut filter = parse(base, other)?;
    let mut controlled = parse(controlled, false)?;
    // "whose controller controls": the relation the filter was split at.
    crate::word_claims::claim_tokens(relation);
    controlled.zone = Some(Zone::Battlefield);
    filter.controller_controls = Some(Box::new(controlled));
    Ok(Some(filter))
}

/// Split "<head> that isn't the target of an ability from <source filter>"
/// (Goblin Artisans). The trailing filter describes the sources of abilities
/// on the stack that target the object, not the object itself.
fn split_not_targeted_by_ability_from(
    tokens: &[OwnedLexToken],
) -> Option<(&[OwnedLexToken], &[OwnedLexToken])> {
    const PHRASES: &[&[&str]] = &[
        &[
            "that", "isn't", "the", "target", "of", "an", "ability", "from",
        ],
        &[
            "that", "isnt", "the", "target", "of", "an", "ability", "from",
        ],
        &[
            "that", "is", "not", "the", "target", "of", "an", "ability", "from",
        ],
    ];
    let view = crate::lexer::TokenWordView::new(tokens);
    let words = view.to_word_refs();
    let starts = view.token_start_indices();
    for start in 1..words.len() {
        for phrase in PHRASES {
            if words.get(start..start + phrase.len()) != Some(*phrase) {
                continue;
            }
            let tail_word = start + phrase.len();
            if tail_word >= words.len() {
                return None;
            }
            let head_end = *starts.get(start)?;
            let tail_start = *starts.get(tail_word)?;
            return Some((&tokens[..head_end], &tokens[tail_start..]));
        }
    }
    None
}

fn parse_not_targeted_by_ability_from_filter(
    tokens: &[OwnedLexToken],
    other: bool,
    parse_head: fn(&[OwnedLexToken], bool) -> Result<ObjectFilter, CardTextError>,
) -> Result<Option<ObjectFilter>, CardTextError> {
    let Some((head, tail)) = split_not_targeted_by_ability_from(tokens) else {
        return Ok(None);
    };
    // "another creature named ..." excludes the ability's own source.
    let (tail, source_other) = match tail.first() {
        Some(first) if first.is_word("another") && tail.len() > 1 => (&tail[1..], true),
        _ => (tail, false),
    };
    let relation = &tokens[head.len()..tokens.len() - tail.len()];
    let Ok(mut source_filter) = parse_object_filter(tail, source_other) else {
        return Ok(None);
    };
    source_filter.other |= source_other;
    let mut filter = parse_head(head, other)?;
    filter.not_targeted_by_ability_from = Some(Box::new(source_filter));
    crate::word_claims::claim_tokens(relation);
    Ok(Some(filter))
}

/// "an artifact or creature card from among those cards" (Spirit of
/// Resilience): a selection restricted to the referenced set, wherever those
/// cards now are. Returns the tokens before the scope phrase.
pub(crate) fn split_from_among_those_cards_suffix(
    tokens: &[OwnedLexToken],
) -> Option<Vec<OwnedLexToken>> {
    let view = TokenWordView::new(tokens);
    let words = view.to_word_refs();
    let scope_len = if crate::word_primitives::parse_sequence_suffix(
        &words,
        &["from", "among", "those", "cards"],
    ) {
        4
    } else if crate::word_primitives::parse_sequence_suffix(&words, &["among", "those", "cards"]) {
        3
    } else if crate::word_primitives::parse_sequence_suffix(&words, &["from", "among", "them"]) {
        // "exile up to two creature cards from among them" (Dubious
        // Challenge): the same referenced collection.
        3
    } else {
        return None;
    };
    if words.len() <= scope_len {
        return None;
    }
    let end = view.map_word_or_end_to_token_boundary(words.len() - scope_len)?;
    let base = super::util::trim_commas(&tokens[..end]);
    (!base.is_empty()).then_some(base)
}

pub(crate) fn clear_zone_for_referenced_cards(filter: &mut ObjectFilter) {
    filter.zone = None;
    for branch in &mut filter.any_of {
        clear_zone_for_referenced_cards(branch);
    }
}

/// "the number of cards named Aether Burst in all graveyards as you cast
/// this spell": the trailing clause is the time the count is read, not a
/// "cast by you" relation on the counted objects.
fn strip_as_you_cast_this_spell_suffix(tokens: &[OwnedLexToken]) -> Option<&[OwnedLexToken]> {
    const SUFFIX: [&str; 5] = ["as", "you", "cast", "this", "spell"];
    let mut end = tokens.len();
    while end > 0 && tokens[end - 1].kind == super::lexer::TokenKind::Period {
        end -= 1;
    }
    if end <= SUFFIX.len() {
        return None;
    }
    let start = end - SUFFIX.len();
    tokens[start..end]
        .iter()
        .zip(SUFFIX)
        .all(|(token, word)| token.is_word(word))
        .then(|| crate::util::trim_edge_punctuation_tokens(&tokens[..start]))
        .filter(|base| !base.is_empty())
}

/// "lands that player controls that could produce any type of mana that
/// land could produce" (Mana Web): the trailing capability clause relates each
/// candidate to the triggering land.
fn split_shares_producible_mana_type_suffix(tokens: &[OwnedLexToken]) -> Option<&[OwnedLexToken]> {
    const SUFFIX: &[&str] = &[
        "that", "could", "produce", "any", "type", "of", "mana", "that", "land", "could", "produce",
    ];
    let word_positions = tokens
        .iter()
        .enumerate()
        .filter(|(_, token)| token.as_word().is_some())
        .collect::<Vec<_>>();
    if word_positions.len() <= SUFFIX.len() {
        return None;
    }
    let tail = &word_positions[word_positions.len() - SUFFIX.len()..];
    if !tail
        .iter()
        .zip(SUFFIX)
        .all(|((_, token), expected)| token.is_word(expected))
    {
        return None;
    }
    let start = tail[0].0;
    Some(crate::lexer::trim_lexed_commas(&tokens[..start]))
}

fn shares_producible_mana_type_with_triggering() -> crate::filter::TaggedObjectConstraint {
    crate::filter::TaggedObjectConstraint {
        tag: crate::tag::CompilerReferenceTag::Triggering.key(),
        relation: crate::filter::TaggedOpbjectRelation::SharesProducibleManaTypeWithTagged,
    }
}

/// Source-relative relation phrases that must be lifted out of an object
/// filter before its noun list is parsed.
pub(crate) struct SourceRelationPhraseSplit {
    pub(crate) tokens: Vec<OwnedLexToken>,
    pub(crate) attacking_same_defender_as_source: bool,
    pub(crate) could_be_enchanted_by_source: bool,
}

/// "another target creature attacking the same player or planeswalker"
/// (Kitesail Skirmisher) relates the candidate to the source's attack
/// target; its "or planeswalker" must never join the noun list. "a creature
/// at random this Aura can enchant" (Infectious Rage) requires a legal
/// attachment host for the source Aura.
pub(crate) fn split_source_relation_phrases(
    tokens: &[OwnedLexToken],
) -> Option<SourceRelationPhraseSplit> {
    let mut kept = tokens.to_vec();
    let mut attacking_same_defender_as_source = false;
    if let Some(start) = kept.windows(6).position(|window| {
        window[0].matches_word("attacking")
            && window[1].matches_word("the")
            && window[2].matches_word("same")
            && window[3].matches_word("player")
            && window[4].matches_word("or")
            && window[5].matches_word("planeswalker")
    }) {
        attacking_same_defender_as_source = true;
        crate::word_claims::claim_drained(kept.drain(start + 1..start + 6));
    }
    let could_be_enchanted_by_source = kept.len() >= 4 && {
        let tail = &kept[kept.len() - 4..];
        tail[0].is_word("this")
            && tail[1].is_word("aura")
            && tail[2].is_any_word(&["can", "could"])
            && tail[3].is_word("enchant")
    };
    if could_be_enchanted_by_source {
        kept.truncate(kept.len() - 4);
    }
    (attacking_same_defender_as_source || could_be_enchanted_by_source).then_some(
        SourceRelationPhraseSplit {
            tokens: kept,
            attacking_same_defender_as_source,
            could_be_enchanted_by_source,
        },
    )
}

/// "two target blocking creatures controlled by the same opponent" (Sorrow's
/// Path): a target-set relation, not a controller of each candidate alone.
/// Returns the noun tokens and whether the shared controller is an opponent.
fn split_same_controller_suffix(tokens: &[OwnedLexToken]) -> Option<(&[OwnedLexToken], bool)> {
    let words = crate::lexer::TokenWordView::new(tokens);
    let refs = words.to_word_refs();
    let (tail_len, opponent) = match refs.as_slice() {
        [.., "controlled", "by", "the", "same", "player"] => (5, false),
        [.., "controlled", "by", "the", "same", "opponent"] => (5, true),
        [.., "controlled", "by", "same", "player"] => (4, false),
        [.., "controlled", "by", "same", "opponent"] => (4, true),
        _ => return None,
    };
    let head_words = refs.len().checked_sub(tail_len)?;
    if head_words == 0 {
        return None;
    }
    let token_end = *words.token_start_indices().get(head_words)?;
    Some((&tokens[..token_end], opponent))
}

fn apply_same_controller_suffix(filter: &mut ObjectFilter, opponent: bool) {
    filter.target_set_same_controller = true;
    if opponent {
        filter.controller = Some(crate::target::PlayerFilter::Opponent);
    }
}

/// "with the same power and/or same toughness as this creature" (or as a
/// referenced object, "as that creature"): each named characteristic of the
/// candidate equals that object's. Several
/// characteristics joined by "and" must all match; joined by "or" or
/// "and/or", any one suffices.
struct SamePowerToughnessAsSource {
    power: bool,
    toughness: bool,
    disjunctive: bool,
    and_or: bool,
    source: crate::target::ChooseSpec,
}

pub(crate) fn parse_same_power_toughness_as_source_filter(
    tokens: &[OwnedLexToken],
    other: bool,
) -> Option<Result<ObjectFilter, CardTextError>> {
    let (base, relation) = split_same_power_toughness_as_source_suffix(tokens)?;
    Some(
        crate::grammar::filters::parse_object_filter_with_grammar_entrypoint_lexed(base, other)
            .map(|filter| apply_same_power_toughness_as_source(filter, &relation)),
    )
}

fn split_same_power_toughness_as_source_suffix(
    tokens: &[OwnedLexToken],
) -> Option<(&[OwnedLexToken], SamePowerToughnessAsSource)> {
    let words = crate::lexer::TokenWordView::new(tokens);
    let refs = words.to_word_refs();
    let with_index = refs.iter().rposition(|word| *word == "with")?;
    let mut rest = &refs[with_index + 1..];
    if rest.first() == Some(&"the") {
        rest = &rest[1..];
    }
    if rest.first() != Some(&"same") {
        return None;
    }
    rest = &rest[1..];
    let axis = |word: &str| match word {
        "power" => Some(true),
        "toughness" => Some(false),
        _ => None,
    };
    let first_is_power = axis(rest.first()?)?;
    rest = &rest[1..];
    let mut second_is_power = None;
    let mut disjunctive = false;
    let mut and_or = false;
    // The word view splits "and/or" into "and", "or".
    if let Some(connective @ ("and" | "or" | "and/or")) = rest.first().copied() {
        and_or = connective == "and/or" || (connective == "and" && rest.get(1) == Some(&"or"));
        disjunctive = connective != "and" || and_or;
        rest = &rest[if and_or && connective == "and" { 2 } else { 1 }..];
        if rest.first() == Some(&"the") {
            rest = &rest[1..];
        }
        if rest.first() == Some(&"same") {
            rest = &rest[1..];
        }
        let second = axis(rest.first()?)?;
        if second == first_is_power {
            return None;
        }
        second_is_power = Some(second);
        rest = &rest[1..];
    }
    if rest.first() != Some(&"as") {
        return None;
    }
    let source = same_power_toughness_reference(&rest[1..])?;

    let token_end = *words.token_start_indices().get(with_index)?;
    if token_end == 0 {
        return None;
    }
    let both = second_is_power.is_some();
    Some((
        &tokens[..token_end],
        SamePowerToughnessAsSource {
            power: first_is_power || both,
            toughness: !first_is_power || both,
            disjunctive: both && disjunctive,
            and_or,
            source,
        },
    ))
}

/// The object after "as": this object, or a previously referenced one
/// ("it", "that creature", "the creature") bound to the "it" tag.
fn same_power_toughness_reference(words: &[&str]) -> Option<crate::target::ChooseSpec> {
    if let Some(surface) = crate::util::source_reference_surface_for_words(words) {
        return Some(crate::util::source_choose_spec_for_surface(surface));
    }
    match words {
        ["it"]
        | [
            "that" | "the",
            "creature" | "permanent" | "object" | "card" | "artifact" | "spell",
        ] => Some(crate::target::ChooseSpec::Tagged(
            crate::tag::CompilerReferenceTag::It.bind().into(),
        )),
        _ => None,
    }
}

fn apply_same_power_toughness_as_source(
    mut filter: ObjectFilter,
    relation: &SamePowerToughnessAsSource,
) -> ObjectFilter {
    let power =
        || crate::filter::Comparison::EqualExpr(Box::new(crate::effect::Value::PowerOf(Box::new(relation.source.clone()))));
    let toughness =
        || crate::filter::Comparison::EqualExpr(Box::new(crate::effect::Value::ToughnessOf(Box::new(relation.source.clone()))));
    if !relation.disjunctive {
        if relation.power {
            filter.power = Some(power());
        }
        if relation.toughness {
            filter.toughness = Some(toughness());
        }
        return filter;
    }
    // Mirrors "power or toughness N or less": one branch per characteristic,
    // each carrying the whole candidate filter.
    let mut power_branch = filter.clone();
    power_branch.power = Some(power());
    let mut toughness_branch = filter;
    toughness_branch.toughness = Some(toughness());
    let mut disjunction = ObjectFilter::default();
    disjunction.any_of = vec![power_branch, toughness_branch];
    if relation.and_or {
        disjunction.set_union_connective(ObjectFilterUnionConnective::AndOr);
    }
    disjunction
}

fn apply_source_relation_phrases(filter: &mut ObjectFilter, split: &SourceRelationPhraseSplit) {
    filter.attacking_same_defender_as_source |= split.attacking_same_defender_as_source;
    filter.could_be_enchanted_by_source |= split.could_be_enchanted_by_source;
}

/// A trailing space-sculptor sector qualifier (CR 702.158b): "creatures in
/// the alpha sector", or "each creature in the sector" / "in the chosen
/// sector" for the sector chosen as the instruction resolves.
fn split_trailing_sector_qualifier(
    tokens: &[OwnedLexToken],
) -> Option<(&[OwnedLexToken], ironsmith_core::filter_model::SectorPredicate)> {
    use ironsmith_core::filter_model::{SectorName, SectorPredicate};
    let mut end = tokens.len();
    while end > 0 && tokens[end - 1].as_word().is_none() {
        end -= 1;
    }
    let tokens = &tokens[..end];
    if end >= 4
        && tokens[end - 3].is_word("in")
        && tokens[end - 2].is_word("the")
        && tokens[end - 1].is_word("sector")
    {
        return Some((&tokens[..end - 3], SectorPredicate::ChosenBySource));
    }
    if end < 5
        || !tokens[end - 4].is_word("in")
        || !tokens[end - 3].is_word("the")
        || !tokens[end - 1].is_word("sector")
    {
        return None;
    }
    let predicate = if tokens[end - 2].is_word("chosen") {
        SectorPredicate::ChosenBySource
    } else {
        SectorPredicate::In(
            SectorName::ALL
                .into_iter()
                .find(|sector| tokens[end - 2].matches_word(sector.word()))?,
        )
    };
    Some((&tokens[..end - 4], predicate))
}

/// "a spell with power, toughness, or mana value 4" (The Fantastic Four):
/// the serial commas list characteristics of one comparison, not union
/// members. Drop them so the characteristic disjunction reader owns the list.
fn without_characteristic_list_commas(tokens: &[OwnedLexToken]) -> Option<Vec<OwnedLexToken>> {
    let position = tokens.windows(6).position(|window| {
        window[0].matches_word("power")
            && window[1].is_comma()
            && window[2].matches_word("toughness")
            && window[3].is_comma()
            && window[4].matches_word("or")
            && window[5].matches_word("mana")
    })?;
    let mut rewritten = tokens.to_vec();
    rewritten.remove(position + 3);
    rewritten.remove(position + 1);
    Some(rewritten)
}

/// "goaded and/or suspected creatures" (Hot Pursuit): two designation flags
/// joined by "or"/"and/or" over one shared noun phrase select objects with
/// either designation, so each flag becomes its own arm of the union.
fn parse_status_flag_union(
    tokens: &[OwnedLexToken],
    other: bool,
) -> Result<Option<ObjectFilter>, CardTextError> {
    const FLAGS: &[&str] = &[crate::keyword_forms::GOADED, crate::keyword_forms::SUSPECTED];
    let tokens = match tokens {
        [all, rest @ ..] if all.is_word("all") => rest,
        _ => tokens,
    };
    let [first, connective, second, rest @ ..] = tokens else {
        return Ok(None);
    };
    if rest.is_empty()
        || !connective.is_any_word(&["or", "and/or"])
        || !first.is_any_word(FLAGS)
        || !second.is_any_word(FLAGS)
    {
        return Ok(None);
    }
    let branch = |flag: &OwnedLexToken| -> Result<ObjectFilter, CardTextError> {
        let mut branch_tokens = Vec::with_capacity(rest.len() + 1);
        branch_tokens.push(flag.clone());
        branch_tokens.extend(rest.iter().cloned());
        parse_object_filter(&branch_tokens, other)
    };
    let mut left = branch(first)?;
    let mut right = branch(second)?;
    if left == right {
        return Ok(None);
    }
    let mut union = ObjectFilter::default();
    if left.zone == right.zone {
        union.zone = left.zone;
        left.zone = None;
        right.zone = None;
    }
    union.any_of = vec![left, right];
    Ok(Some(union))
}

/// Explicit source-relative mana values survive costs that move the source:
/// resolution evaluates Source through the ability's retained snapshot.
fn parse_text_addition_source_filter(words:&[&str],other:bool)->Option<Result<ObjectFilter,CardTextError>>{
    let marker=["with","text","added","from"];
    let start=words.windows(marker.len()).position(|part|part==marker)?;
    if !crate::util::is_source_reference_words(&words[start+marker.len()..]){return None;}
    let base=&words[..start];
    let parsed=if matches!(base,["sources"]|["source"]){Ok(ObjectFilter::default())}else{parse_object_filter_words(base,other)};
    Some(parsed.map(|mut filter|{filter.text_added_from_source=true;crate::word_claims::claim_words(words);filter}))
}

pub(crate) fn parse_custom_identity_filter(tokens:&[OwnedLexToken],other:bool)->Option<Result<ObjectFilter,CardTextError>> {
    let (base,name,negative)=crate::custom_identity_filters::filter_clause(tokens)?;
    if crate::custom_identity_filters::has_unquoted_union(tokens)
        && let Some(filter)=parse_branch_scoped_object_filter_union_lexed(tokens,other) {
        return Some(Ok(filter));
    }
    Some(parse_object_filter(&base,other).map(|filter|
        if negative {filter.without_ability_marker(name)} else {filter.with_ability_marker(name)}))
}

fn parse_source_mana_value_filter(words: &[&str], other: bool) -> Option<Result<ObjectFilter, CardTextError>> {
    use crate::filter::Comparison;
    let markers: &[(&[&str], u8)] = &[
        (&["with", "the", "same", "mana", "value", "as"], 0),
        (&["with", "same", "mana", "value", "as"], 0),
        (&["with", "mana", "value", "less", "than"], 1),
        (&["with", "mana", "value", "greater", "than"], 2),
    ];
    for &(marker, kind) in markers {
        if let Some(start) = words.windows(marker.len()).position(|part| part == marker)
            && start > 0
        {
            let rhs = &words[start + marker.len()..];
            let source = rhs.strip_suffix(&["mana", "value"]).unwrap_or(rhs);
            if !crate::util::is_source_reference_words(source) {
                continue;
            }
            return Some(parse_object_filter_words(&words[..start], other).map(|mut filter| {
                crate::word_claims::claim_words(&words[start..]);
                let value = Box::new(crate::effect::Value::ManaValueOf(Box::new(crate::target::ChooseSpec::Source)));
                filter.mana_value = Some(match kind {
                    1 => Comparison::LessThanExpr(value),
                    2 => Comparison::GreaterThanExpr(value),
                    _ => Comparison::EqualExpr(value),
                });
                filter
            }));
        }
    }
    None
}

/// "lands you control at that time", "Wizards you control as this ability
/// resolves": a count is taken when the ability resolves, so the suffix only
/// restates when the filter is read.
fn strip_resolution_time_suffix(tokens: &[OwnedLexToken]) -> Option<&[OwnedLexToken]> {
    const SUFFIXES: &[&[&str]] = &[
        &["at", "that", "time"],
        &["as", "this", "ability", "resolves"],
        &["as", "this", "spell", "resolves"],
    ];
    let words = crate::lexer::parser_token_word_refs(tokens);
    SUFFIXES.iter().find_map(|suffix| {
        let base_len = words.len().checked_sub(suffix.len())?;
        (base_len > 0 && words[base_len..] == **suffix && tokens.len() == words.len())
            .then(|| &tokens[..base_len])
    })
}

/// Claim the words of `tokens` outside `base`: a fast path that split a
/// recognized suffix or prefix off and parsed the rest read the whole input.
pub(crate) fn claim_outside(tokens: &[OwnedLexToken], base: &[OwnedLexToken]) {
    if !crate::word_claims::is_recording() {
        return;
    }
    let base_spans: Vec<_> = base.iter().map(|token| token.span).collect();
    for token in tokens {
        if !base_spans.contains(&token.span) {
            crate::word_claims::claim_tokens(std::slice::from_ref(token));
        }
    }
}

/// Parse an object filter. In claim-audit mode the authored words it did not
/// read are reported against the calling site.
#[track_caller]
pub fn parse_object_filter(
    tokens: &[OwnedLexToken],
    other: bool,
) -> Result<ObjectFilter, CardTextError> {
    let caller = std::panic::Location::caller();
    crate::word_claims::audit_filter(tokens, caller, || {
        read_relative_copulas(tokens, || parse_object_filter_unaudited(tokens, other))
    })
}

/// Finite verbs that open a relative clause after "that": "creatures you
/// control that entered this turn", "that shares a color with it", "that
/// don't have the same name". A demonstrative "that" is never followed by one.
const RELATIVE_CLAUSE_VERBS: &[&str] = &[
    "entered", "has", "have", "had", "shares", "share", "attacked", "blocked", "dealt",
    "died", "isn't", "isnt", "aren't", "arent", "don't", "dont", "doesn't", "doesnt",
    "didn't", "didnt", "wasn't", "wasnt", "weren't", "werent", "was", "were",
];

/// "creature that's attacking you", "permanents you control that are
/// creatures and/or Vehicles", "creatures that entered this turn": a
/// relative pronoun (with its copula) only links the head noun to the
/// predicate after it, so it is read exactly when the filter read that
/// predicate's first word. The readers of the predicates locate the clause
/// by scanning and leave the relative words themselves unclaimed.
fn read_relative_copulas(
    tokens: &[OwnedLexToken],
    parse: impl FnOnce() -> Result<ObjectFilter, CardTextError>,
) -> Result<ObjectFilter, CardTextError> {
    let (result, claims) = crate::word_claims::observe(parse);
    if result.is_err() || claims.is_empty() {
        return result;
    }
    for (index, token) in tokens.iter().enumerate() {
        let copula_len = if token.matches_any_word(&["that's", "thats", "that’s"]) {
            1
        } else if token.matches_word("that")
            && tokens.get(index + 1).is_some_and(|next| next.matches_any_word(&["is", "are"]))
        {
            2
        } else if index > 0
            && token.matches_word("that")
            && tokens.get(index + 1).is_some_and(|next| next.matches_any_word(RELATIVE_CLAUSE_VERBS))
        {
            1
        } else {
            continue;
        };
        // The predicate's first content word ("that's a Wolf": "Wolf").
        if let Some(head) = tokens[index + copula_len..]
            .iter()
            .find(|token| !token.matches_any_word(&["a", "an", "the"]))
            && head.as_word().is_some()
            && head.span.end > head.span.start
            && !claims.leaves_unread(std::slice::from_ref(head))
        {
            crate::word_claims::claim_tokens(&tokens[index..index + copula_len]);
        }
    }
    result
}

/// "<head> [that] it can enchant": the head tokens before the Aura-legality
/// relative clause whose subject is a back-reference to an Aura.
fn split_it_can_enchant_suffix(tokens: &[OwnedLexToken]) -> Option<&[OwnedLexToken]> {
    let mut end = tokens.len();
    while end > 0 && tokens[end - 1].kind == super::lexer::TokenKind::Period {
        end -= 1;
    }
    let [.., it, can, enchant] = &tokens[..end] else {
        return None;
    };
    if !(it.is_word("it") && can.is_any_word(&["can", "could"]) && enchant.is_word("enchant")) {
        return None;
    }
    let mut head_end = end - 3;
    if head_end > 0 && tokens[head_end - 1].is_word("that") {
        head_end -= 1;
    }
    (head_end > 0).then(|| &tokens[..head_end])
}

/// "two cards that share a card type from graveyards" (Purge): a selection-set
/// relation among the chosen objects, independent of each object's own
/// filter. A comparison ("... with <object>") has its own reader.
fn parse_shared_card_type_selection_filter(tokens:&[OwnedLexToken],other:bool)->Option<Result<ObjectFilter,CardTextError>>{
    let at=tokens.windows(5).position(|part|part[0].matches_word("that")&&part[1].matches_any_word(&["share","shares"])
        &&part[2].matches_word("a")&&part[3].matches_word("card")&&part[4].matches_word("type"))?;
    if at==0 || tokens.get(at+5).is_some_and(|token|token.is_word("with")) {return None;}
    let mut base=tokens[..at].to_vec();
    base.extend_from_slice(&tokens[at+5..]);
    Some(parse_object_filter_lexed(&base,other).map(|mut filter|{
        filter.shares_card_type=true;
        crate::word_claims::claim_tokens(&tokens[at..at+5]);
        filter
    }))
}

/// "artifact creature or Equipment spell" (The Everforger): when one arm of
/// an "or" type list is a compound card type ("artifact creature"), each arm
/// is a complete alternative with all of its own types. Read as one flat
/// list, the compound arm's types would each be enough alone. Only plain
/// type-word arms sharing one trailing noun take this reading.
fn compound_type_arm_union(
    tokens: &[OwnedLexToken],
    other: bool,
    parse_arm: fn(&[OwnedLexToken], bool) -> Result<ObjectFilter, CardTextError>,
) -> Option<Result<ObjectFilter, CardTextError>> {
    use crate::grammar::primitives::probe_shape;
    let words = crate::lexer::parser_token_word_refs(tokens);
    if words.len() != tokens.len() {
        return None;
    }
    let (noun, heads) = words.split_last()?;
    if !matches!(*noun, "spell" | "spells" | "card" | "cards" | "permanent" | "permanents") {
        return None;
    }
    let noun_index = tokens.len() - 1;
    let is_card_type =
        |word: &str| probe_shape(crate::grammar::leaf::parse_leaf_card_type_complete(word)).is_some();
    let is_type_word = |word: &str| {
        is_card_type(word)
            || probe_shape(crate::grammar::leaf::parse_leaf_supertype_complete(word)).is_some()
            || probe_shape(crate::grammar::leaf::parse_leaf_subtype_complete(word)).is_some()
    };
    let mut arms: Vec<(usize, usize)> = Vec::new();
    let mut start = 0usize;
    for (index, word) in heads.iter().enumerate() {
        if *word == "or" {
            arms.push((start, index));
            start = index + 1;
        }
    }
    arms.push((start, heads.len()));
    if arms.len() < 2 {
        return None;
    }
    let arm_words = |(from, to): (usize, usize)| {
        let arm = &heads[from..to];
        match arm.first() {
            Some(&("a" | "an")) => &arm[1..],
            _ => arm,
        }
    };
    if arms.iter().any(|arm| {
        let words = arm_words(*arm);
        words.is_empty() || !words.iter().all(|word| is_type_word(word))
    }) || !arms
        .iter()
        .any(|arm| arm_words(*arm).iter().filter(|word| is_card_type(word)).count() >= 2)
    {
        return None;
    }
    let mut branches = Vec::with_capacity(arms.len());
    for (from, to) in arms.iter().copied() {
        let mut arm_tokens = tokens[from..to].to_vec();
        arm_tokens.push(tokens[noun_index].clone());
        match parse_arm(&arm_tokens, other) {
            Ok(branch) => branches.push(branch),
            Err(error) => return Some(Err(error)),
        }
    }
    for (_, to) in arms.iter().take(arms.len() - 1) {
        crate::word_claims::claim_tokens(&tokens[*to..*to + 1]);
    }
    crate::word_claims::claim_tokens(&tokens[noun_index..]);
    // The shared noun's zone and stack kind belong to the union, so each
    // branch stays a plain characteristic alternative.
    let mut union = ObjectFilter::default();
    if let Some(first) = branches.first()
        && branches
            .iter()
            .all(|branch| branch.zone == first.zone && branch.stack_kind == first.stack_kind)
    {
        union.zone = first.zone;
        union.stack_kind = first.stack_kind;
        for branch in &mut branches {
            branch.zone = None;
            branch.stack_kind = None;
        }
    }
    union.any_of = branches;
    Some(Ok(union))
}

fn parse_object_filter_unaudited(
    tokens: &[OwnedLexToken],
    other: bool,
) -> Result<ObjectFilter, CardTextError> {
    if let Some((base,owner))=source_noted_names::split_clause(tokens){
        let mut filter=if base.is_empty(){ObjectFilter::default()}else{parse_object_filter(&base,other)?};
        filter.name_noted_for=Some(Box::new(owner));return Ok(filter);
    }
    if let Some((base,history))=split_named_action_object_name_clause(tokens) {
        let mut filter=parse_object_filter(&base,other)?;
        filter.shares_name_with_named_action_objects=Some(history);
        return Ok(filter);
    }
    if let Some(result)=crate::util::payment_receipt_references::negative_tap_filter(tokens,other){return result;}
    if let Some(filter)=parse_named_action_role_filter(tokens){return Ok(filter);}
    // "artifact linked by overclock to this permanent": the directed-link
    // relation, as the lexed entrypoint reads it.
    {
        let link_words = crate::lexer::parser_token_word_refs(tokens);
        if let Some(index) = link_words.windows(2).position(|words| words == ["linked", "by"])
            && index > 0
            && link_words.ends_with(&["to", "this", "permanent"])
            && index + 2 < link_words.len() - 3
            && link_words[index + 2..link_words.len() - 3].iter().all(|word| !word.is_empty()
                && word.chars().all(|ch| ch.is_ascii_alphabetic() || matches!(ch, '-' | '\'')))
        {
            let relation = link_words[index + 2..link_words.len() - 3].join(" ");
            let end = crate::lexer::LexedClause::new(tokens).token_index_after_words(index).unwrap_or(index);
            let mut filter = parse_object_filter(&tokens[..end], other)?;
            filter.linked_from_source = Some(relation);
            crate::word_claims::claim_tokens(&tokens[end..]);
            return Ok(filter);
        }
    }
    // "creatures in group owned by this creature" / "... in the same group
    // as that creature": the words-path group relation, for token callers.
    for (phrase, same) in [(&["in", "group", "owned", "by"][..], false), (&["in", "the", "same", "group", "as"][..], true)] {
        let words = crate::lexer::parser_token_word_refs(tokens);
        let Some(split) = words.windows(phrase.len()).rposition(|window| window == phrase) else { continue };
        if split == 0 || split + phrase.len() == words.len() { continue; }
        let clause = crate::lexer::LexedClause::new(tokens);
        let (Some(start), Some(rest)) = (clause.token_index_after_words(split), clause.token_index_after_words(split + phrase.len())) else { continue };
        let mut filter = parse_object_filter(&tokens[..start], other)?;
        let owner = parse_object_filter(&tokens[rest..], false)?;
        let reference = if owner.source { crate::target::ChooseSpec::Source } else { crate::target::ChooseSpec::Object(owner) };
        crate::word_claims::claim_tokens(&tokens[start..rest]);
        if same { filter.same_group_as = Some(Box::new(reference)) } else { filter.group_member_of = Some(Box::new(reference)) }
        return Ok(filter);
    }
    if let Some(result) = compound_type_arm_union(tokens, other, parse_object_filter) { return result; }
    if let Some(filter)=related_exile::read(tokens,other)? {return Ok(filter);}
    if let Some(result)=parse_custom_identity_filter(tokens,other){return result;}
    if let Some(result) = parse_entry_reference_filter(tokens, other) { return result; }
    if let Some(result)=parse_shared_card_type_selection_filter(tokens,other){return result;}
    if let Some((base, name, negative)) = crate::custom_status::filter_clause(tokens) {
        let mut filter = parse_object_filter(&base, other)?;
        if negative {
            filter.excluded_custom_statuses.push(name);
        } else { filter.custom_statuses.push(name); }
        return Ok(filter);
    }
    if let Some(result)=parse_text_addition_source_filter(&crate::lexer::token_word_refs(tokens),other){return result;}
    if let Some(result) = parse_source_mana_value_filter(&crate::lexer::token_word_refs(tokens), other) { return result; }
    if let Some(base) = strip_resolution_time_suffix(tokens) {
        let filter = parse_object_filter(base, other)?;
        claim_outside(tokens, base);
        return Ok(filter);
    }
    if let Some(rewritten) = without_characteristic_list_commas(tokens) {
        return parse_object_filter(&rewritten, other);
    }
    if let Some((base, relation)) = split_same_power_toughness_as_source_suffix(tokens) {
        let filter = parse_object_filter(base, other)?;
        claim_outside(tokens, base);
        return Ok(apply_same_power_toughness_as_source(filter, &relation));
    }
    if let Some(filter) = parse_status_flag_union(tokens, other)? {
        return Ok(filter);
    }
    if let Some((head, sector)) = split_trailing_sector_qualifier(tokens) {
        let mut filter = parse_object_filter(head, other)?;
        claim_outside(tokens, head);
        filter.sector = Some(sector);
        return Ok(filter);
    }
    // "the creature it enchants" (Hope Spot, after a Role is created): the
    // host the referenced Aura is attached to.
    if tokens.len() > 2
        && tokens[tokens.len() - 2].is_word("it")
        && tokens[tokens.len() - 1].is_any_word(&["enchants", "equips"])
    {
        let head = &tokens[..tokens.len() - 2];
        let mut filter = parse_object_filter(head, other)?;
        claim_outside(tokens, head);
        filter.tagged_constraints.push(crate::target::TaggedObjectConstraint {
            tag: crate::tag::CompilerReferenceTag::It.bind().into(),
            relation: TaggedOpbjectRelation::WasHostOfTaggedObject,
        });
        return Ok(filter);
    }
    if let Some(head) = split_it_can_enchant_suffix(tokens) {
        // "another permanent it can enchant" (Aura Graft): a legal new host
        // for the referenced Aura (CR 303.4).
        let mut filter = parse_object_filter(head, other)?;
        claim_outside(tokens, head);
        filter
            .tagged_constraints
            .push(crate::target::TaggedObjectConstraint {
                tag: crate::tag::CompilerReferenceTag::It.bind().into(),
                relation: TaggedOpbjectRelation::CouldBeEnchantedByTagged,
            });
        return Ok(filter);
    }
    // "creature card in your graveyard that's an artifact or that has mana
    // value 3 or less" (Desdemona, Freedom's Edge): the head noun is required
    // and the two relative clauses are alternatives.
    {
        let words = crate::lexer::TokenWordView::new(tokens);
        let words_ref = words.word_refs();
        if let Some(rel) = words_ref.iter().position(|word| matches!(*word, "that's" | "thats"))
            && rel > 0
            && let Some(or_rel) = words_ref
                .word_windows(3)
                .position(|window| crate::word_primitives::equals(&window, &["or", "that", "has"]))
            && or_rel > rel + 1
            && let Some(&rel_start) = words.token_start_indices().get(rel)
            && let Some(&or_start) = words.token_start_indices().get(or_rel)
        {
            let head = &tokens[..rel_start];
            let first = &tokens[rel_start + 1..or_start];
            let second = &tokens[or_start + 3..];
            let mut base = parse_object_filter(head, other)?;
            let mut type_branch = parse_object_filter(first, false)?;
            crate::word_claims::claim_tokens(&tokens[rel_start..rel_start + 1]);
            let span = tokens[or_start].span;
            let mut with_tokens = vec![
                crate::lexer::OwnedLexToken::word("card".to_string(), span),
                crate::lexer::OwnedLexToken::word("with".to_string(), span),
            ];
            with_tokens.extend_from_slice(second);
            let mut quality_branch = parse_object_filter(&with_tokens, false)?;
            for branch in [&mut type_branch, &mut quality_branch] {
                branch.zone = None;
            }
            if !type_branch.card_types.is_empty() && quality_branch.mana_value.is_some() {
                base.any_of = vec![type_branch, quality_branch];
                return Ok(base);
            }
        }
    }
    // "card in a graveyard that was discarded or put there from a library
    // this turn" (Ghost of Ramirez DePietro): one graveyard card with either
    // recent history, not a graveyard-or-library union.
    {
        let words = crate::lexer::TokenWordView::new(tokens);
        let words_ref = words.word_refs();
        const TAIL: &[&str] = &[
            "discarded", "or", "put", "there", "from", "a", "library", "this", "turn",
        ];
        let head_words = words_ref.len().saturating_sub(TAIL.len() + 2);
        if words_ref.len() > TAIL.len() + 2
            && words_ref.ends_with(TAIL)
            && words_ref[head_words] == "that"
            && matches!(words_ref[head_words + 1], "was" | "were")
            && let Some(&boundary) = words.token_start_indices().get(head_words)
        {
            let mut filter = parse_object_filter(&tokens[..boundary], other)?;
            filter.any_of = vec![
                ObjectFilter::from(ironsmith_core::filter_model::ObjectFilterFields {
                    discarded_or_cycled_this_turn_by: Some(PlayerFilter::Any),
                    ..ironsmith_core::filter_model::ObjectFilterFields::from(ObjectFilter::default())
                }),
                ObjectFilter::from(ironsmith_core::filter_model::ObjectFilterFields {
                    entered_graveyard_this_turn: true,
                    entered_graveyard_from_library_this_turn: true,
                    ..ironsmith_core::filter_model::ObjectFilterFields::from(ObjectFilter::default())
                }),
            ];
            claim_outside(tokens, &tokens[..boundary]);
            return Ok(filter);
        }
    }
    if let Some(base) = split_shares_card_type_with_cycled_card_tokens(tokens) {
        // "a card that shares a card type with the cycled card": the cycled
        // card is the source of the cycling ability the event came from,
        // bound at execution as the triggering source.
        let base_filter = parse_object_filter(&base, other)?;
        claim_outside(tokens, &base);
        return Ok(base_filter.match_tagged(
            crate::tag::CompilerReferenceTag::TriggeringSource.bind(),
            TaggedOpbjectRelation::SharesCardType,
        ));
    }
    if let Some(result) = crate::grammar::filters::parse_live_name_relation(tokens, other) {
        return result;
    }
    // Commit this complete cross-zone noun phrase before the branch-shape
    // registry can mistake an unknown suspended-card qualifier for a zone arm.
    if let Some(result) = super::grammar::filters::reference_tag_stage::parse_complete_permanent_or_suspended_card_filter(tokens, other) {
        let mut filter = result?;
        preserve_union_surface(&mut filter, tokens);
        preserve_controller_qualifier_order(&mut filter, tokens);
        preserve_filter_counter_constraint_surface_tokens(&mut filter, tokens);
        return Ok(finalize_public_object_filter(filter, tokens));
    }
    let words = crate::lexer::TokenWordView::new(tokens);
    let words_ref = words.word_refs();
    // A seat-qualified controller is one complete relative player phrase.
    // Keep it out of the permissive object noun scan, which otherwise drops it.
    for start in 1..words_ref.len() {
        let tail = &words_ref[start..];
        let tail = tail.strip_prefix(&["the"]).unwrap_or(tail);
        let player = match tail {
            ["player", "to", "your", "left", "controls" | "control"] => {
                Some(PlayerFilter::PlayerToYourLeft)
            }
            // "the opponent to your left" skips teammates (Barroom Brawl).
            ["opponent", "to", "your", "left", "controls" | "control"] => {
                Some(PlayerFilter::OpponentToYourLeft)
            }
            // "creatures the monarch controls" (Azure Fleet Admiral).
            ["monarch", "controls" | "control"] | ["controlled", "by", "the", "monarch"] => {
                Some(PlayerFilter::Monarch)
            }
            [
                "player" | "opponent",
                "to",
                "your",
                "right",
                "controls" | "control",
            ] => Some(PlayerFilter::PlayerToYourRight),
            // "the player to their left": relative to the player the
            // enclosing per-player process is for (Grenzo's Rebuttal).
            [
                "player",
                "to",
                "their",
                "left",
                "controls" | "control",
            ]
            | ["controlled", "by", "the", "player", "to", "their", "left"] => Some(
                PlayerFilter::PlayerToLeftOf(Box::new(PlayerFilter::IteratedPlayer)),
            ),
            _ => None,
        };
        if let Some(player) = player {
            let boundary = words.token_start_indices()[start];
            crate::word_claims::claim_tokens(&tokens[boundary..]);
            let base_filter = parse_object_filter(&tokens[..boundary], other)?;
            claim_outside(tokens, &tokens[..boundary]);
            return Ok(base_filter.controlled_by(player));
        }
    }
    if let Some((index, relation_len)) =
        crate::word_primitives::find_current_block_partner_relation(&words_ref)
        && crate::util::is_block_partner_source_words(&words_ref[index + relation_len..])
        && let Some(token_index) = words.token_start_indices().get(index)
    {
        crate::word_claims::claim_tokens(&tokens[*token_index..]);
        let mut filter = parse_object_filter(&tokens[..*token_index], other)?;
        claim_outside(tokens, &tokens[..*token_index]);
        filter.in_combat_with_source = true;
        return Ok(filter);
    }

    if let Some(split) = split_source_relation_phrases(tokens) {
        let mut filter = parse_object_filter(&split.tokens, other)?;
        claim_outside(tokens, &split.tokens);
        apply_source_relation_phrases(&mut filter, &split);
        return Ok(filter);
    }
    if let Some((base, opponent)) = split_same_controller_suffix(tokens) {
        let mut filter = parse_object_filter(base, other)?;
        claim_outside(tokens, base);
        apply_same_controller_suffix(&mut filter, opponent);
        return Ok(filter);
    }
    if let Some(base) = strip_as_you_cast_this_spell_suffix(tokens) {
        let filter = parse_object_filter(base, other)?;
        claim_outside(tokens, base);
        return Ok(filter);
    }
    if let Some(base) = split_shares_producible_mana_type_suffix(tokens) {
        let mut filter = parse_object_filter(base, other)?;
        claim_outside(tokens, base);
        filter
            .tagged_constraints
            .push(shares_producible_mana_type_with_triggering());
        return Ok(filter);
    }
    if let Some(base) = split_from_among_those_cards_suffix(tokens) {
        let mut filter = parse_object_filter(&base, other)?;
        claim_outside(tokens, &base);
        clear_zone_for_referenced_cards(&mut filter);
        filter
            .tagged_constraints
            .push(crate::filter::TaggedObjectConstraint {
                tag: crate::tag::CompilerReferenceTag::ThoseCardsReference.key(),
                relation: crate::filter::TaggedOpbjectRelation::IsTaggedObject,
            });
        return Ok(filter);
    }
    if let Some((base, host)) = split_could_enchant_suffix(tokens)? {
        let mut filter = parse_object_filter(&base, other)?;
        claim_outside(tokens, &base);
        filter.could_enchant_object = Some(Box::new(host));
        return Ok(filter);
    }
    if let Some(filter) =
        parse_not_targeted_by_ability_from_filter(tokens, other, parse_object_filter)?
    {
        return Ok(filter);
    }
    if let Some(filter) =
        parse_whose_controller_controls_filter(tokens, other, parse_object_filter)?
    {
        return Ok(filter);
    }
    if let Some(filter) = parse_terminal_same_name_filter(tokens, other)? {
        return Ok(filter);
    }
    if let Some(filter) = parse_terminal_different_name_filter(tokens, other)? {
        return Ok(filter);
    }
    if let Some((base_tokens, card_name)) = split_drafted_color_qualifier_tokens(tokens) {
        let mut filter = parse_object_filter_inner(&base_tokens, other)?;
        claim_outside(tokens, &base_tokens);
        filter.colors_chosen_while_drafting_named = Some(card_name);
        return Ok(finalize_public_object_filter(filter, &base_tokens));
    }
    if let Some((base_tokens, card_name)) = split_drafted_noted_creature_types_qualifier_tokens(tokens) {
        let mut filter = parse_object_filter_inner(&base_tokens, other)?;
        claim_outside(tokens, &base_tokens);
        filter.creature_types_noted_while_drafting_named = Some(card_name);
        return Ok(finalize_public_object_filter(filter, &base_tokens));
    }
    if let Some((base_tokens, card_name)) = split_drafted_noted_name_qualifier_tokens(tokens) {
        let mut filter = parse_object_filter_inner(&base_tokens, other)?;
        claim_outside(tokens, &base_tokens);
        filter.name_noted_while_drafting_named = Some(card_name);
        return Ok(finalize_public_object_filter(filter, &base_tokens));
    }
    {
        let view = TokenWordView::new(tokens);
        let words = view.to_word_refs();
        if let Some(result) = parse_exiled_with_cards_named_filter_words(&words, other) {
            return result;
        }
    }
    let mut filter = parse_object_filter_inner(tokens, other)?;
    // "a creature card they revealed this way" (Valki): revealed cards are
    // never on the battlefield, so the permanent-type noun's battlefield
    // default does not apply; the revealed-set tag locates them.
    if filter.prior_effect_action_surface() == Some(ironsmith_core::PriorEffectAction::Revealed)
        && filter.zone == Some(crate::zone::Zone::Battlefield)
    {
        clear_zone_for_referenced_cards(&mut filter);
    }
    Ok(finalize_public_object_filter(filter, tokens))
}

/// "a creature that's enchanted or equipped" (Reyav, Master Smith) is a
/// disjunction of two attachment states. The adjective scan records both as
/// conjunctive tagged constraints; move them into `any_of` alternatives.
pub(crate) fn split_enchanted_or_equipped_disjunction(
    filter: &mut ObjectFilter,
    tokens: &[OwnedLexToken],
) {
    let words = crate::lexer::token_word_refs(tokens);
    let disjunction = words.word_windows(3).any(|window| {
        matches!(
            window,
            ["enchanted", "or", "equipped"] | ["equipped", "or", "enchanted"]
        )
    });
    if !disjunction || !filter.any_of.is_empty() {
        return;
    }
    let is_state = |constraint: &crate::target::TaggedObjectConstraint,
                    tag: crate::tag::CompilerReferenceTag| {
        constraint.relation == TaggedOpbjectRelation::IsTaggedObject
            && constraint.tag.as_str() == tag.as_str()
    };
    let enchanted = crate::tag::CompilerReferenceTag::Enchanted;
    let equipped = crate::tag::CompilerReferenceTag::Equipped;
    let (Some(enchanted_idx), Some(equipped_idx)) = (
        filter
            .tagged_constraints
            .iter()
            .position(|constraint| is_state(constraint, enchanted)),
        filter
            .tagged_constraints
            .iter()
            .position(|constraint| is_state(constraint, equipped)),
    ) else {
        return;
    };
    let enchanted_constraint = filter.tagged_constraints[enchanted_idx].clone();
    let equipped_constraint = filter.tagged_constraints[equipped_idx].clone();
    let (first, second) = if enchanted_idx > equipped_idx {
        (enchanted_idx, equipped_idx)
    } else {
        (equipped_idx, enchanted_idx)
    };
    filter.tagged_constraints.remove(first);
    filter.tagged_constraints.remove(second);
    let card_types = filter.card_types.clone();
    let alternative = |constraint: crate::target::TaggedObjectConstraint| {
        let mut branch = ObjectFilter::default();
        // Repeat the base noun so each branch reads "enchanted creature".
        branch.card_types = card_types.clone();
        branch.tagged_constraints.push(constraint);
        branch
    };
    filter.any_of = vec![
        alternative(enchanted_constraint),
        alternative(equipped_constraint),
    ];
}

fn apply_phyrexian_mana_cost_predicate(filter: &mut ObjectFilter, tokens: &[OwnedLexToken]) {
    if let Some(index) = tokens.iter().enumerate().position(|(index, token)| {
        token
            .mana_group_inner()
            .is_some_and(|inner| inner.eq_ignore_ascii_case("H"))
            && tokens
                .get(index + 1)
                .is_some_and(|token| token.matches_word("in"))
            && tokens
                .get(index + 2)
                .is_some_and(|token| token.matches_word("its") || token.matches_word("their"))
            && tokens
                .get(index + 3)
                .is_some_and(|token| token.matches_word("mana"))
            && tokens
                .get(index + 4)
                .is_some_and(|token| token.matches_word("cost"))
    }) {
        // "{H} in its mana cost": the symbol and its cost location.
        crate::word_claims::claim_tokens(&tokens[index..index + 5]);
        filter.has_mana_cost = true;
        filter.has_phyrexian_mana_symbol = true;
    }
}

#[path = "object_filters/filter_shape_readings.rs"]
mod filter_shape_readings;

fn parse_object_filter_inner(
    tokens: &[OwnedLexToken],
    other: bool,
) -> Result<ObjectFilter, CardTextError> {
    if let Some((base, relation)) = split_same_power_toughness_as_source_suffix(tokens) {
        let filter = parse_object_filter_inner(base, other)?;
        return Ok(apply_same_power_toughness_as_source(filter, &relation));
    }
    // "creature you control that wasn't cast from your hand" (Venser,
    // Visionary Traveler): the terminal cast-origin relative is provenance,
    // not the zone the object is in now.
    if let Some((base, zone)) = split_excluded_cast_origin_suffix(tokens) {
        let mut filter = parse_object_filter_inner(base, other)?;
        filter.excluded_cast_origin_zone = Some(zone);
        filter.excluded_cast_zone_owner = excluded_cast_zone_owner(tokens);
        claim_outside(tokens, base);
        return Ok(filter);
    }
    let input = filter_shape_readings::FilterPhrase {
        tokens,
        other,
        read_by_cache: Default::default(),
    };
    match filter_shape_readings::read(&input) {
        crate::recognition::ParseOutcome::Match(matched) => return Ok(matched.value.value),
        crate::recognition::ParseOutcome::NoMatch => {}
        crate::recognition::ParseOutcome::Error(diagnostic) => {
            return Err(diagnostic.into_card_text_error());
        }
    }
    let (entry_sacrifice_tokens, sacrificed_as_it_entered) =
        split_sacrificed_as_it_entered_tokens(tokens)
            .map(|tokens| (tokens, true))
            .unwrap_or_else(|| (tokens.to_vec(), false));
    let tokens = entry_sacrifice_tokens.as_slice();
    let (original_printing_tokens, original_printing_set) =
        split_original_printing_set_tokens(tokens)
            .map(|(tokens, set_name)| (tokens, Some(set_name)))
            .unwrap_or_else(|| (tokens.to_vec(), None));
    let tokens = original_printing_tokens.as_slice();
    let envelope = parse_filter_distinct_names_tokens(tokens);
    let tokens = envelope.core_tokens.as_slice();
    let mut filter = if let Some(split) = parse_filter_tail_decoration_tokens(tokens) {
        let mut filter = super::grammar::filters::parse_object_filter_with_grammar_entrypoint(
            &split.base_tokens,
            other,
        )?;
        preserve_branch_scoped_card_type_union(&mut filter, &split.base_tokens, other);
        apply_filter_tail_decoration(&mut filter, split.decoration);
        filter
    } else {
        let mut filter =
            super::grammar::filters::parse_object_filter_with_grammar_entrypoint(tokens, other)?;
        preserve_branch_scoped_card_type_union(&mut filter, tokens, other);
        filter
    };
    filter = envelope.decorations.apply_distinct_names_only(filter);
    preserve_explicit_spell_domain(&mut filter, tokens);
    if let Some(zone) = excluded_cast_origin_zone(tokens) {
        filter.excluded_cast_origin_zone = Some(zone);
        filter.excluded_cast_zone_owner = excluded_cast_zone_owner(tokens);
        claim_excluded_cast_origin(tokens);
    }
    if denies_spell_was_cast(tokens) {
        filter.not_cast = true;
    }
    let is_explicit_stack_spell = filter.zone == Some(Zone::Stack)
        && filter.stack_kind == Some(crate::filter::StackObjectKind::Spell);
    if ((filter.has_mana_cost && filter.cast_by.is_some()) || is_explicit_stack_spell)
        && let Some(zone) = positive_cast_origin_zone(tokens)
    {
        // Filters such as "spells you cast from exile" and "spell cast from
        // a graveyard" describe the spell's cast origin, not its current
        // stack location. Cast-event matching and rendering both consume this
        // zone as provenance.
        filter.zone = Some(zone);
    }
    preserve_union_surface(&mut filter, tokens);
    // "a red source you control": the generic noun adds no constraint, so no
    // grammar reads it; the filter it heads is the reading.
    for token in tokens.iter().filter(|token| token.matches_word("source") || token.matches_word("sources")) {
        crate::word_claims::claim_tokens(std::slice::from_ref(token));
    }
    preserve_controller_qualifier_order(&mut filter, tokens);
    preserve_filter_counter_constraint_surface_tokens(&mut filter, tokens);
    normalize_generic_card_ability_tail(tokens, &mut filter);
    let filter = apply_sacrificed_card_type_relation(filter, tokens);
    Ok(apply_sacrificed_as_it_entered_relation(
        apply_original_printing_set(filter, original_printing_set),
        sacrificed_as_it_entered,
    ))
}

#[track_caller]
pub fn parse_object_filter_words(
    word_refs: &[&str],
    other: bool,
) -> Result<ObjectFilter, CardTextError> {
    let caller = std::panic::Location::caller();
    crate::word_claims::audit_filter_words(word_refs, caller, || {
        read_relative_copula_words(word_refs, || parse_object_filter_words_unaudited(word_refs, other))
    })
}

/// [`read_relative_copulas`] for a filter given registered words.
fn read_relative_copula_words(
    words: &[&str],
    parse: impl FnOnce() -> Result<ObjectFilter, CardTextError>,
) -> Result<ObjectFilter, CardTextError> {
    let (result, claims) = crate::word_claims::observe(parse);
    if result.is_err() || claims.is_empty() {
        return result;
    }
    for (index, word) in words.iter().enumerate() {
        let copula_len = match (*word, words.get(index + 1).copied()) {
            ("that's" | "thats" | "that’s", _) => 1,
            ("that", Some("is" | "are")) => 2,
            ("that", Some(next)) if index > 0 && RELATIVE_CLAUSE_VERBS.contains(&next) => 1,
            _ => continue,
        };
        if let Some(head) = words[index + copula_len..]
            .iter()
            .find(|word| !matches!(**word, "a" | "an" | "the"))
            && !crate::word_claims::word_spans(head).is_empty()
            && !claims.leaves_words_unread(std::slice::from_ref(head))
        {
            crate::word_claims::claim_words(&words[index..index + copula_len]);
        }
    }
    result
}

fn parse_object_filter_words_unaudited(
    word_refs: &[&str],
    other: bool,
) -> Result<ObjectFilter, CardTextError> {
    if word_refs.contains(&"linked") {
        let tokens = crate::lexer::synthetic_word_tokens(word_refs.iter().copied());
        if let Some(filter) = related_exile::read(&tokens, other)? { return Ok(filter); }
    }
    if let Some(result)=parse_text_addition_source_filter(word_refs,other){return result;}
    // Word streams have lost the quotes of an explicit custom identity
    // ("card with custom keyword \"pursuit\" you own in exile"); a
    // one-word name is still exactly delimited.
    if let Some(start)=word_refs.windows(3).position(|words|matches!(words,["with"|"without","custom","keyword"]))
        && let Some(name)=word_refs.get(start+3)
        && start>0
        && !matches!(*name,"and"|"or"|"you"|"your"|"in"|"from"|"that"|"they"|"on"|"among")
    {
        let negative=word_refs[start]=="without";
        let mut base=word_refs[..start].to_vec();base.extend_from_slice(&word_refs[start+4..]);
        let name=name.to_ascii_lowercase();
        crate::word_claims::claim_words(&word_refs[start..start+4]);
        return parse_object_filter_words(&base,other).map(|filter|if negative{filter.without_ability_marker(name)}else{filter.with_ability_marker(name)});
    }
    for (phrase,same) in [(&["in","group","owned","by"][..],false),(&["in","the","same","group","as"][..],true)] {
        if let Some(split)=word_refs.windows(phrase.len()).rposition(|words|words==phrase) {
            if split==0||split+phrase.len()==word_refs.len(){continue}
            let mut filter=parse_object_filter_words(&word_refs[..split],other)?;
            let owner=parse_object_filter_words(&word_refs[split+phrase.len()..],false)?;
            let reference=if owner.source{crate::target::ChooseSpec::Source}else{crate::target::ChooseSpec::Object(owner)};
            crate::word_claims::claim_words(&word_refs[split..split+phrase.len()]);
            if same{filter.same_group_as=Some(Box::new(reference))}else{filter.group_member_of=Some(Box::new(reference))}
            return Ok(filter)
        }
    }

    if let Some(result) = parse_source_mana_value_filter(word_refs, other) { return result; }
    if let Some(result) = parse_exiled_with_cards_named_filter_words(word_refs, other) {
        return result;
    }
    if word_refs
        .word_windows(5)
        .any(|words| crate::word_primitives::equals(&words, &["with", "the", "same", "name", "as"]))
    {
        let tokens = super::lexer::synthetic_word_tokens(word_refs.iter().copied());
        if let Some(result) = crate::grammar::filters::parse_live_name_relation(&tokens, other) {
            return result;
        }
    }
    let (entry_sacrifice_words, sacrificed_as_it_entered) = if word_refs.len()
        > SACRIFICED_AS_IT_ENTERED_SUFFIX.len()
        && crate::word_primitives::parse_sequence_suffix(word_refs, SACRIFICED_AS_IT_ENTERED_SUFFIX)
    {
        (
            &word_refs[..word_refs.len() - SACRIFICED_AS_IT_ENTERED_SUFFIX.len()],
            true,
        )
    } else {
        (word_refs, false)
    };
    let (original_printing_words, original_printing_set) =
        split_original_printing_set_words(entry_sacrifice_words)
            .map(|(words, set_name)| (words, Some(set_name)))
            .unwrap_or((entry_sacrifice_words, None));
    let envelope = parse_filter_word_envelope(original_printing_words);
    if let Some(mut filter) = parse_extremum_object_filter_words(&envelope.core_words, other)? {
        preserve_controller_qualifier_order_words(&mut filter, &envelope.core_words);
        preserve_filter_counter_constraint_surface_words(&mut filter, &envelope.core_words);
        return Ok(apply_sacrificed_as_it_entered_relation(
            apply_original_printing_set(envelope.decorations.apply(filter), original_printing_set),
            sacrificed_as_it_entered,
        ));
    }
    if let Some(mut filter) = parse_simple_object_filter_words(&envelope.core_words, other) {
        preserve_controller_qualifier_order_words(&mut filter, &envelope.core_words);
        preserve_filter_counter_constraint_surface_words(&mut filter, &envelope.core_words);
        return Ok(apply_sacrificed_as_it_entered_relation(
            apply_original_printing_set(envelope.decorations.apply(filter), original_printing_set),
            sacrificed_as_it_entered,
        ));
    }
    if let Some(split) = parse_filter_tail_decoration_split_words(&envelope.core_words)
        && let Some(mut filter) = parse_simple_object_filter_words(split.base_words, other)
    {
        apply_filter_tail_decoration(&mut filter, split.decoration);
        preserve_controller_qualifier_order_words(&mut filter, &envelope.core_words);
        preserve_filter_counter_constraint_surface_words(&mut filter, &envelope.core_words);
        return Ok(apply_sacrificed_as_it_entered_relation(
            apply_original_printing_set(envelope.decorations.apply(filter), original_printing_set),
            sacrificed_as_it_entered,
        ));
    }

    // The lexed parser owns envelope normalization for the complex path. The
    // historical-printing suffix has already been preserved as a typed field.
    let tokens = super::lexer::synthetic_word_tokens(original_printing_words.iter().copied());
    let filter = parse_object_filter_lexed(&tokens, other)?;
    Ok(apply_sacrificed_as_it_entered_relation(
        apply_original_printing_set(filter, original_printing_set),
        sacrificed_as_it_entered,
    ))
}

/// "an Aura card that could enchant that creature": split the terminal
/// enchantability relation from the Aura's own description. The host is a
/// back-reference ("it", "that creature") or an ordinary object phrase.
fn split_could_enchant_suffix(
    tokens: &[OwnedLexToken],
) -> Result<Option<(Vec<OwnedLexToken>, ObjectFilter)>, CardTextError> {
    let words = super::lexer::parser_token_word_positions(tokens);
    let Some(index) = words.windows(3).position(|window| {
        window[0].1 == "that" && matches!(window[1].1, "could" | "can") && window[2].1 == "enchant"
    }) else {
        return Ok(None);
    };
    if index == 0 || index + 3 >= words.len() {
        return Ok(None);
    }
    let host_words = words[index + 3..]
        .iter()
        .map(|(_, word)| *word)
        .collect::<Vec<_>>();
    let it = || ObjectFilter::tagged(crate::tag::CompilerReferenceTag::It.bind());
    // The back-reference is one or two words; any trailing words ("from your
    // graveyard") still describe the Aura card itself.
    let (host, consumed) = match host_words.as_slice() {
        ["it", ..] => (it(), 1),
        ["that", "object" | "permanent", ..] => (it(), 2),
        ["that", noun, ..] if parse_card_type(noun).is_some() => {
            let mut host = it();
            host.card_types = parse_card_type(noun).into_iter().collect();
            (host, 2)
        }
        _ => (
            parse_object_filter_lexed(&tokens[words[index + 3].0..], false)?,
            host_words.len(),
        ),
    };
    let mut base = tokens[..words[index].0].to_vec();
    if let Some((token_index, _)) = words.get(index + 3 + consumed) {
        base.extend_from_slice(&tokens[*token_index..]);
    }
    Ok(Some((base, host)))
}

/// Parse an object filter. In claim-audit mode the authored words it did not
/// read are reported against the calling site.
#[track_caller]
pub fn parse_object_filter_lexed(
    tokens: &[OwnedLexToken],
    other: bool,
) -> Result<ObjectFilter, CardTextError> {
    let caller = std::panic::Location::caller();
    crate::word_claims::audit_filter(tokens, caller, || {
        read_relative_copulas(tokens, || parse_object_filter_lexed_unaudited(tokens, other))
    })
}

fn split_cast_for_named_cost_suffix(tokens: &[OwnedLexToken]) -> Option<(&[OwnedLexToken], String)> {
    let [base @ .., for_word, its, label, cost] = tokens else { return None; };
    if !for_word.is_word("for") || !its.is_word("its") || !cost.is_word("cost")
        || label.kind != crate::lexer::TokenKind::Word
        || label.is_any_word(&["mana", "life", "alternative", "total", "additional", "full"])
        || !label.parser_text().chars().all(|ch| ch.is_ascii_alphabetic())
        || !base.iter().any(|token| token.matches_any_word(&["spell", "spells"]))
    {
        return None;
    }
    crate::word_claims::claim_tokens(&tokens[base.len()..]);
    let word = label.parser_text();
    let mut chars = word.chars();
    let first = chars.next()?;
    Some((base, format!("{}{}", first.to_ascii_uppercase(), chars.as_str().to_ascii_lowercase())))
}

/// A count or word route rebuilds its filter from words, losing the quotes
/// of an explicit custom identity ("each creature you control with custom
/// keyword \"chronicle\""). A one-word name is still exactly delimited.
fn parse_unquoted_custom_keyword_filter(
    tokens: &[OwnedLexToken],
    other: bool,
) -> Option<Result<ObjectFilter, CardTextError>> {
    if tokens.iter().any(|token| token.kind == crate::lexer::TokenKind::Quote) {
        return None;
    }
    let start = tokens.windows(3).position(|window| {
        window[0].matches_any_word(&["with", "without"]) && window[1].matches_word("custom") && window[2].matches_word("keyword")
    })?;
    let name = tokens.get(start + 3)?;
    if start == 0
        || name.kind != crate::lexer::TokenKind::Word
        || name.is_any_word(&["and", "or", "you", "your", "in", "from", "that", "they", "on", "among"])
    {
        return None;
    }
    let negative = tokens[start].is_word("without");
    let marker = name.parser_text().to_ascii_lowercase();
    let mut base = tokens[..start].to_vec();
    base.extend_from_slice(&tokens[start + 4..]);
    crate::word_claims::claim_tokens(&tokens[start..start + 4]);
    Some(parse_object_filter_lexed(&base, other).map(|filter| {
        if negative { filter.without_ability_marker(marker) } else { filter.with_ability_marker(marker) }
    }))
}

fn parse_object_filter_lexed_unaudited(
    tokens: &[OwnedLexToken],
    other: bool,
) -> Result<ObjectFilter, CardTextError> {
    // "a spell for its showcase cost" (Budding Couturier): the spell's own
    // cast receipt names the paid cost, including a custom-named
    // alternative cost (CR 601.2b, 118.9).
    if let Some((base, label)) = split_cast_for_named_cost_suffix(tokens) {
        let mut filter = parse_object_filter_lexed(base, other)?;
        filter.cast_paid_label = Some(crate::cost::OptionalCostRef::from(label));
        return Ok(filter);
    }
    if let Some((base,owner))=source_noted_names::split_clause(tokens){
        let mut filter=if base.is_empty(){ObjectFilter::default()}else{parse_object_filter_lexed(&base,other)?};
        filter.name_noted_for=Some(Box::new(owner));return Ok(filter);
    }
    if let Some((base,history))=split_named_action_object_name_clause(tokens) {
        let mut filter=parse_object_filter_lexed(&base,other)?;
        filter.shares_name_with_named_action_objects=Some(history);
        return Ok(filter);
    }
    if let Some(result)=parse_unquoted_custom_keyword_filter(tokens,other){return result;}
    if let Some(filter)=parse_named_action_role_filter(tokens){return Ok(filter);}
    if let Some(result) = compound_type_arm_union(tokens, other, parse_object_filter_lexed) { return result; }
    if let Some(filter)=related_exile::read(tokens,other)? {return Ok(filter);}
    if let Some(result)=parse_custom_identity_filter(tokens,other){return result;}
    if let Some(result) = parse_entry_reference_filter(tokens, other) { return result; }
    if let Some(result)=parse_shared_card_type_selection_filter(tokens,other){return result;}
    if let Some(group)=tokens.windows(2).rposition(|pair|pair[0].matches_word("in")&&pair[1].matches_word("group")) {
        let tail=&tokens[group+2..];
        if let Some((_,owner))=crate::grammar::primitives::parse_prefix(tail,crate::grammar::primitives::phrase(&["owned","by"])) {
            let owner=crate::util::parse_target_phrase(owner)?;
            let mut filter=parse_object_filter_lexed(&tokens[..group],other)?;
            filter.group_member_of=Some(Box::new(crate::model::ast::choose_spec_for_target(&owner)));
            crate::word_claims::claim_tokens(&tokens[group..group+4]);
            return Ok(filter);
        }
    }
    if let Some(group)=tokens.windows(5).rposition(|tail|tail[0].matches_word("in")&&tail[1].matches_word("the")&&tail[2].matches_word("same")&&tail[3].matches_word("group")&&tail[4].matches_word("as")) {
        let owner=crate::util::parse_target_phrase(&tokens[group+5..])?;
        let mut filter=parse_object_filter_lexed(&tokens[..group],other)?;
        filter.same_group_as=Some(Box::new(crate::model::ast::choose_spec_for_target(&owner)));
        crate::word_claims::claim_tokens(&tokens[group..group+5]);
        return Ok(filter);
    }

    if let Some((base, name, negative)) = crate::custom_status::filter_clause(tokens) {
        let mut filter = parse_object_filter_lexed(&base, other)?;
        if negative {
            filter.excluded_custom_statuses.push(name);
        } else { filter.custom_statuses.push(name); }
        return Ok(filter);
    }
    if let Some(result)=parse_text_addition_source_filter(&crate::lexer::token_word_refs(tokens),other){return result;}
    if let Some(result) = parse_source_mana_value_filter(&crate::lexer::token_word_refs(tokens), other) { return result; }
    if let Some(base) = strip_resolution_time_suffix(tokens) {
        let filter = parse_object_filter_lexed(base, other)?;
        claim_outside(tokens, base);
        return Ok(filter);
    }
    if let Some(rewritten) = without_characteristic_list_commas(tokens) {
        return parse_object_filter_lexed(&rewritten, other);
    }
    if let Some(result) = super::grammar::filters::reference_tag_stage::parse_complete_permanent_or_suspended_card_filter(tokens, other) {
        let mut filter = result?;
        preserve_union_surface(&mut filter, tokens);
        preserve_controller_qualifier_order(&mut filter, tokens);
        preserve_filter_counter_constraint_surface_tokens(&mut filter, tokens);
        return Ok(finalize_public_object_filter(filter, tokens));
    }
    let words = crate::lexer::TokenWordView::new(tokens);
    let words_ref = words.word_refs();
    if let Some((index, relation_len)) =
        crate::word_primitives::find_current_block_partner_relation(&words_ref)
        && crate::util::is_block_partner_source_words(&words_ref[index + relation_len..])
        && let Some(token_index) = words.token_start_indices().get(index)
    {
        crate::word_claims::claim_tokens(&tokens[*token_index..]);
        let mut filter = parse_object_filter(&tokens[..*token_index], other)?;
        claim_outside(tokens, &tokens[..*token_index]);
        filter.in_combat_with_source = true;
        return Ok(filter);
    }

    if let Some(result) = crate::grammar::filters::parse_live_name_relation(tokens, other) {
        return result;
    }
    if let Some(split) = split_source_relation_phrases(tokens) {
        let mut filter = parse_object_filter_lexed(&split.tokens, other)?;
        claim_outside(tokens, &split.tokens);
        apply_source_relation_phrases(&mut filter, &split);
        return Ok(filter);
    }
    if let Some((base, relation)) = split_same_power_toughness_as_source_suffix(tokens) {
        let filter = parse_object_filter_lexed(base, other)?;
        claim_outside(tokens, base);
        return Ok(apply_same_power_toughness_as_source(filter, &relation));
    }
    if let Some((base, opponent)) = split_same_controller_suffix(tokens) {
        let mut filter = parse_object_filter_lexed(base, other)?;
        claim_outside(tokens, base);
        apply_same_controller_suffix(&mut filter, opponent);
        return Ok(filter);
    }
    if let Some(base) = strip_as_you_cast_this_spell_suffix(tokens) {
        let filter = parse_object_filter_lexed(base, other)?;
        claim_outside(tokens, base);
        return Ok(filter);
    }
    if let Some(base) = split_shares_producible_mana_type_suffix(tokens) {
        let mut filter = parse_object_filter_lexed(base, other)?;
        claim_outside(tokens, base);
        filter
            .tagged_constraints
            .push(shares_producible_mana_type_with_triggering());
        return Ok(filter);
    }
    if let Some((base, host)) = split_could_enchant_suffix(tokens)? {
        let mut filter = parse_object_filter_lexed(&base, other)?;
        claim_outside(tokens, &base);
        filter.could_enchant_object = Some(Box::new(host));
        return Ok(filter);
    }
    if let Some(filter) =
        parse_not_targeted_by_ability_from_filter(tokens, other, parse_object_filter_lexed)?
    {
        return Ok(filter);
    }
    if let Some(filter) =
        parse_whose_controller_controls_filter(tokens, other, parse_object_filter_lexed)?
    {
        return Ok(filter);
    }
    if let Some(filter) = parse_terminal_same_name_filter(tokens, other)? {
        return Ok(filter);
    }
    if let Some((base_tokens, card_name)) = split_drafted_color_qualifier_tokens(tokens) {
        let mut filter = parse_object_filter_lexed_inner(&base_tokens, other)?;
        filter.colors_chosen_while_drafting_named = Some(card_name);
        return Ok(finalize_public_object_filter(filter, &base_tokens));
    }
    if let Some((base_tokens, card_name)) = split_drafted_noted_creature_types_qualifier_tokens(tokens) {
        let mut filter = parse_object_filter_lexed_inner(&base_tokens, other)?;
        filter.creature_types_noted_while_drafting_named = Some(card_name);
        return Ok(finalize_public_object_filter(filter, &base_tokens));
    }
    if let Some((base_tokens, card_name)) = split_drafted_noted_name_qualifier_tokens(tokens) {
        let mut filter = parse_object_filter_lexed_inner(&base_tokens, other)?;
        filter.name_noted_while_drafting_named = Some(card_name);
        return Ok(finalize_public_object_filter(filter, &base_tokens));
    }
    let filter = parse_object_filter_lexed_inner(tokens, other)?;
    Ok(finalize_public_object_filter(filter, tokens))
}

#[path = "object_filters/lexed_filter_shape_readings.rs"]
mod lexed_filter_shape_readings;

fn parse_object_filter_lexed_inner(
    tokens: &[OwnedLexToken],
    other: bool,
) -> Result<ObjectFilter, CardTextError> {
    let link_words = crate::lexer::parser_token_word_refs(tokens);
    if let Some(index)=link_words.windows(2).position(|words|words==["linked","by"]) {
        if index>0 && link_words.ends_with(&["to","this","permanent"]) && index+2<link_words.len()-3 {
            let relation=&link_words[index+2..link_words.len()-3];
            if relation.iter().all(|word|!word.is_empty() && word.chars().all(|ch|ch.is_ascii_alphabetic()||matches!(ch,'-'|'\''))) {
                let end=crate::lexer::LexedClause::new(tokens).token_index_after_words(index).unwrap_or(index);
                let mut filter=parse_object_filter_lexed(&tokens[..end],other)?;
                filter.linked_from_source=Some(relation.join(" "));
                crate::word_claims::claim_words(&link_words[index..]);
                return Ok(filter);
            }
        }
    }
    let input = lexed_filter_shape_readings::FilterPhrase {
        tokens,
        other,
        read_by_cache: Default::default(),
    };
    match lexed_filter_shape_readings::read(&input) {
        crate::recognition::ParseOutcome::Match(matched) => return Ok(matched.value.value),
        crate::recognition::ParseOutcome::NoMatch => {}
        crate::recognition::ParseOutcome::Error(diagnostic) => {
            return Err(diagnostic.into_card_text_error());
        }
    }
    let has_shared_terminal_noun = has_shared_terminal_object_noun(tokens);
    let (original_printing_tokens, original_printing_set) =
        split_original_printing_set_tokens(tokens)
            .map(|(tokens, set_name)| (tokens, Some(set_name)))
            .unwrap_or_else(|| (tokens.to_vec(), None));
    let tokens = original_printing_tokens.as_slice();
    let envelope = parse_filter_lexed_envelope(tokens);
    if tokens_contain_permanent_or_suspended_card_disjunction(&envelope.core_tokens) {
        let mut filter = super::grammar::filters::parse_object_filter_with_grammar_entrypoint(
            &envelope.core_tokens,
            other,
        )?;
        preserve_union_surface(&mut filter, &envelope.core_tokens);
        preserve_controller_qualifier_order(&mut filter, &envelope.core_tokens);
        return Ok(apply_original_printing_set(
            envelope.decorations.apply(filter),
            original_printing_set,
        ));
    }
    if !has_shared_terminal_noun
        && let Some(mut filter) = super::grammar::filters::parse_domain_union_object_filter_lexed(
            &envelope.core_tokens,
            other,
        )
    {
        preserve_union_surface(&mut filter, &envelope.core_tokens);
        preserve_controller_qualifier_order(&mut filter, &envelope.core_tokens);
        preserve_filter_counter_constraint_surface_tokens(&mut filter, &envelope.core_tokens);
        return Ok(apply_original_printing_set(
            envelope.decorations.apply(filter),
            original_printing_set,
        ));
    }
    if let Some(mut filter) = parse_extremum_object_filter_lexed(&envelope.core_tokens, other)? {
        preserve_union_surface(&mut filter, &envelope.core_tokens);
        preserve_controller_qualifier_order(&mut filter, &envelope.core_tokens);
        preserve_filter_counter_constraint_surface_tokens(&mut filter, &envelope.core_tokens);
        return Ok(apply_original_printing_set(
            envelope.decorations.apply(filter),
            original_printing_set,
        ));
    }
    if let Some(mut filter) = parse_simple_object_filter_lexed(&envelope.core_tokens, other) {
        preserve_union_surface(&mut filter, &envelope.core_tokens);
        preserve_controller_qualifier_order(&mut filter, &envelope.core_tokens);
        preserve_filter_counter_constraint_surface_tokens(&mut filter, &envelope.core_tokens);
        preserve_explicit_spell_domain(&mut filter, &envelope.core_tokens);
        return Ok(apply_original_printing_set(
            envelope.decorations.apply(filter),
            original_printing_set,
        ));
    }
    let filter = parse_object_filter(&envelope.core_tokens, other)?;
    // Historical behavior intentionally drops the vote-winner tag on this
    // complex fallback while retaining the different-names fact.
    Ok(apply_original_printing_set(
        envelope.decorations.apply_distinct_names_only(filter),
        original_printing_set,
    ))
}

fn tokens_contain_permanent_or_suspended_card_disjunction(tokens: &[OwnedLexToken]) -> bool {
    let words = parser_token_word_refs(tokens);
    let has_permanent = words
        .iter()
        .any(|word| matches!(*word, "permanent" | "permanents"));
    let has_suspended_card = crate::word_primitives::any_sequence_occurs(
        &words,
        &[&[crate::keyword_forms::SUSPENDED, "card"], &[crate::keyword_forms::SUSPENDED, "cards"]],
    );
    let has_connector = words
        .iter()
        .any(|word| matches!(*word, "and" | "or" | "and/or"));
    has_permanent && has_suspended_card && has_connector
}

pub fn spell_filter_has_identity(filter: &ObjectFilter) -> bool {
    !filter.card_types.is_empty()
        || !filter.all_card_types.is_empty()
        || !filter.excluded_card_types.is_empty()
        || !filter.subtypes.is_empty()
        || !filter.all_subtypes.is_empty()
        || !filter.excluded_subtypes.is_empty()
        || !filter.supertypes.is_empty()
        || !filter.excluded_supertypes.is_empty()
        || !filter.static_abilities.is_empty()
        || !filter.excluded_static_abilities.is_empty()
        || !filter.ability_markers.is_empty()
        || !filter.excluded_ability_markers.is_empty()
        || filter.has_x_in_cost
        || filter.chosen_color
        || filter.colors_chosen_while_drafting_named.is_some()
        || filter.name_noted_while_drafting_named.is_some()
        || filter.name_noted_for.is_some()
        || filter.creature_types_noted_while_drafting_named.is_some()
        || filter.chosen_creature_type
        || filter.chosen_card_type
        || filter.excluded_chosen_creature_type
        || filter.excluded_any_chosen_creature_type
        || filter.colors.is_some()
        || filter.required_colors.is_some()
        || filter.colorless
        || filter.multicolored
        || filter.monocolored
        || filter.historic
        || filter.nonhistoric
        || filter.sticker.is_some()
        || filter.color_count.is_some()
        || filter.power.is_some()
        || filter.power_parity.is_some()
        || filter.toughness.is_some()
        || filter.power_toughness_relation.is_some()
        || filter.mana_value.is_some()
        || filter.mana_value_parity.is_some()
        || filter.total_counters_parity.is_some()
        || filter.cast_by.is_some()
        || filter.owner.is_some()
        || filter.zone.is_some()
        || filter.name.is_some()
        || filter.shares_name_with_named_action_objects.is_some()
        || filter.name_originally_printed_in_set.is_some()
        || filter.targets_player.is_some()
        || filter.targets_object.is_some()
        || filter.targets_only_player.is_some()
        || filter.targets_only_object.is_some()
        || filter.target_count.is_some()
        || filter.could_be_targeted_by.is_some()
        || filter.alternative_cast.is_some()
        || !filter.characteristic_relations.is_empty()
        || filter.shares_creature_type_with_source
        || !filter.tagged_constraints.is_empty()
        || !filter.any_of.is_empty()
}

pub fn merge_spell_filters(base: &mut ObjectFilter, extra: ObjectFilter) {
    for constraint in &extra.tagged_constraints {
        if !base.tagged_constraints.contains(constraint) {
            base.tagged_constraints.push(constraint.clone());
        }
    }
    if base.shares_name_with_named_action_objects.is_none(){base.shares_name_with_named_action_objects=extra.shares_name_with_named_action_objects.clone();}

    for card_type in extra.card_types.clone() {
        push_unique(&mut base.card_types, card_type);
    }
    for card_type in extra.excluded_card_types.clone() {
        push_unique(&mut base.excluded_card_types, card_type);
    }
    for subtype in extra.subtypes.clone() {
        push_unique(&mut base.subtypes, subtype);
    }
    for subtype in extra.excluded_subtypes.clone() {
        push_unique(&mut base.excluded_subtypes, subtype);
    }
    for supertype in extra.supertypes.clone() {
        push_unique(&mut base.supertypes, supertype);
    }
    for supertype in extra.excluded_supertypes.clone() {
        push_unique(&mut base.excluded_supertypes, supertype);
    }
    for ability in extra.static_abilities.clone() {
        push_unique(&mut base.static_abilities, ability);
    }
    for ability in extra.excluded_static_abilities.clone() {
        push_unique(&mut base.excluded_static_abilities, ability);
    }
    for marker in extra.ability_markers.clone() {
        push_unique(&mut base.ability_markers, marker);
    }
    for marker in extra.excluded_ability_markers.clone() {
        push_unique(&mut base.excluded_ability_markers, marker);
    }
    if let Some(colors) = extra.colors {
        let existing = base.colors.unwrap_or_default();
        base.colors = Some(existing.union(colors));
    }
    if let Some(colors) = extra.required_colors {
        let existing = base.required_colors.unwrap_or_default();
        base.required_colors = Some(existing.union(colors));
    }
    base.colorless |= extra.colorless;
    base.multicolored |= extra.multicolored;
    base.monocolored |= extra.monocolored;
    base.historic |= extra.historic;
    base.nonhistoric |= extra.nonhistoric;
    base.has_mana_cost |= extra.has_mana_cost;
    base.has_x_in_cost |= extra.has_x_in_cost;
    base.has_phyrexian_mana_symbol |= extra.has_phyrexian_mana_symbol;
    if base.mana_symbol_count.is_none() { base.mana_symbol_count = extra.mana_symbol_count; }
    if base.colored_mana_symbol_count.is_none() { base.colored_mana_symbol_count = extra.colored_mana_symbol_count; }
    base.chosen_color |= extra.chosen_color;
    if base.colors_chosen_while_drafting_named.is_none() {
        base.colors_chosen_while_drafting_named = extra.colors_chosen_while_drafting_named.clone();
    }
    if base.name_noted_for.is_none(){base.name_noted_for=extra.name_noted_for.clone();base.noted_name_pair=extra.noted_name_pair;}
    if base.name_noted_while_drafting_named.is_none() {
        base.name_noted_while_drafting_named = extra.name_noted_while_drafting_named.clone();
    }
    if base.creature_types_noted_while_drafting_named.is_none() {
        base.creature_types_noted_while_drafting_named = extra.creature_types_noted_while_drafting_named.clone();
    }
    base.chosen_creature_type |= extra.chosen_creature_type;
    base.chosen_card_type |= extra.chosen_card_type;
    base.excluded_chosen_creature_type |= extra.excluded_chosen_creature_type;
    base.excluded_any_chosen_creature_type |= extra.excluded_any_chosen_creature_type;
    if base.color_count.is_none() {
        base.color_count = extra.color_count.clone();
    }
    if base.alternative_cast.is_none() {
        base.alternative_cast = extra.alternative_cast;
    }
    if base.power.is_none() {
        base.power = extra.power.clone();
    }
    if base.power_parity.is_none() {
        base.power_parity = extra.power_parity;
    }
    if base.power_toughness_relation.is_none() {
        base.power_toughness_relation = extra.power_toughness_relation;
    }
    if base.toughness.is_none() {
        base.toughness = extra.toughness.clone();
    }
    if base.mana_value.is_none() {
        base.mana_value = extra.mana_value.clone();
    }
    if base.mana_value_parity.is_none() {
        base.mana_value_parity = extra.mana_value_parity;
    }
    if base.total_counters_parity.is_none() {
        base.total_counters_parity = extra.total_counters_parity;
    }
    if base.cast_by.is_none() {
        base.cast_by = extra.cast_by.clone();
    }
    if base.excluded_cast_origin_zone.is_none() {
        base.excluded_cast_origin_zone = extra.excluded_cast_origin_zone;
        base.excluded_cast_zone_owner = extra.excluded_cast_zone_owner;
    }
    if base.owner.is_none() {
        base.owner = extra.owner.clone();
    }
    if base.zone.is_none() {
        base.zone = extra.zone;
    }
    if base.name.is_none() {
        base.name = extra.name.clone();
    }
    if base.name_originally_printed_in_set.is_none() {
        base.name_originally_printed_in_set = extra.name_originally_printed_in_set.clone();
    }
    if base.targets_player.is_none() {
        base.targets_player = extra.targets_player.clone();
    }
    if base.targets_object.is_none() {
        base.targets_object = extra.targets_object.clone();
    }
    base.targets_any_of |= extra.targets_any_of;
    if base.targets_only_player.is_none() {
        base.targets_only_player = extra.targets_only_player.clone();
    }
    if base.targets_only_object.is_none() {
        base.targets_only_object = extra.targets_only_object.clone();
    }
    base.targets_only_any_of |= extra.targets_only_any_of;
    if base.target_count.is_none() {
        base.target_count = extra.target_count;
    }
    if base.could_be_targeted_by.is_none() {
        base.could_be_targeted_by = extra.could_be_targeted_by.clone();
    }
    base.shares_creature_type_with_source |= extra.shares_creature_type_with_source;
    for relation in extra.characteristic_relations.clone() {
        crate::slice_primitives::push_unique(&mut base.characteristic_relations, relation);
    }
    for constraint in extra.tagged_constraints.clone() {
        crate::slice_primitives::push_unique(&mut base.tagged_constraints, constraint);
    }
    for branch in extra.any_of.clone() {
        crate::slice_primitives::push_unique(&mut base.any_of, branch);
    }
}

pub fn is_comparison_or_delimiter(tokens: &[OwnedLexToken], idx: usize) -> bool {
    if !token_slice_at_is(tokens, idx, "or") {
        return false;
    }
    let previous_word = (0..idx).rev().find_map(|i| tokens[i].as_word());
    let next_word = tokens.get(idx + 1).and_then(OwnedLexToken::as_word);
    if next_word
        .is_some_and(|word| object_filter_word_is_any(word, &["less", "greater", "more", "fewer"]))
    {
        return true;
    }
    if previous_word.is_some_and(|word| word == "than")
        && next_word.is_some_and(|word| word == "equal")
    {
        return true;
    }
    // "mana value 2 or 3": a numeric alternative list is one comparison.
    let previous_immediate = idx
        .checked_sub(1)
        .and_then(|i| tokens.get(i))
        .and_then(OwnedLexToken::as_word);
    if previous_immediate.is_some_and(|word| word.parse::<i32>().is_ok())
        && next_word.is_some_and(|word| word.parse::<i32>().is_ok())
    {
        return true;
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::TagKey;
    use crate::mana::ManaSymbol;
    use crate::util::tokenize_line;

    fn assert_supertype_or_mana_capability_union(filter: &ObjectFilter) {
        assert_eq!(filter.card_types, [CardType::Land], "{filter:#?}");
        assert!(filter.supertypes.is_empty(), "{filter:#?}");
        assert_eq!(filter.any_of.len(), 2, "{filter:#?}");
        assert!(filter.any_of.iter().any(|branch| {
            branch.supertypes == [crate::types::Supertype::Snow]
                && branch.could_produce_mana.is_empty()
        }));
        assert!(filter.any_of.iter().any(|branch| {
            branch.supertypes.is_empty() && branch.could_produce_mana == [ManaSymbol::Colorless]
        }));
    }

    #[test]
    fn public_filter_roots_apply_terminal_supertype_or_mana_capability_union() {
        let tokens = tokenize_line("land that is snow or could produce {C}", 0);

        let ordinary = parse_object_filter(&tokens, false)
            .expect("ordinary family filter root should preserve the capability union");
        assert_supertype_or_mana_capability_union(&ordinary);

        let lexed = parse_object_filter_lexed(&tokens, false)
            .expect("lexed family filter root should preserve the capability union");
        assert_supertype_or_mana_capability_union(&lexed);
    }

    fn assert_distinct_combat_damage_controller_filter(filter: &ObjectFilter) {
        assert_eq!(filter.excluded_card_types, [CardType::Land], "{filter:#?}");
        assert!(filter.subtypes.is_empty(), "{filter:#?}");
        let Some(PlayerFilter::WasDealtCombatDamageByDistinctSourcesThisTurn {
            base,
            sources,
            minimum,
        }) = filter.controller.as_ref()
        else {
            panic!("expected historical controller filter, got {filter:#?}");
        };
        assert_eq!(base.as_ref(), &PlayerFilter::Any);
        assert_eq!(*minimum, 3);
        assert_eq!(sources.subtypes, [Subtype::Pirate], "{sources:#?}");
        assert_eq!(
            filter.description(),
            "a nonland permanent controlled by a player who was dealt combat damage by three or more Pirates this turn"
        );
    }

    #[test]
    fn public_filter_roots_preserve_distinct_combat_damage_controller_scope() {
        let tokens = tokenize_line(
            "nonland permanent controlled by a player who was dealt combat damage by three or more Pirates this turn",
            0,
        );

        let ordinary = parse_object_filter(&tokens, false)
            .expect("ordinary root should preserve the historical controller filter");
        assert_distinct_combat_damage_controller_filter(&ordinary);

        let lexed = parse_object_filter_lexed(&tokens, false)
            .expect("lexed root should preserve the historical controller filter");
        assert_distinct_combat_damage_controller_filter(&lexed);
    }

    #[test]
    fn public_filter_roots_preserve_bare_single_target_spell_arity() {
        let tokens = tokenize_line("instant or sorcery spell with a single target", 0);

        for filter in [
            parse_object_filter(&tokens, false)
                .expect("ordinary family root should preserve bare target arity"),
            parse_object_filter_lexed(&tokens, false)
                .expect("lexed family root should preserve bare target arity"),
        ] {
            assert_eq!(filter.zone, Some(Zone::Stack), "{filter:#?}");
            assert_eq!(
                filter.stack_kind,
                Some(crate::filter::StackObjectKind::Spell),
                "{filter:#?}"
            );
            assert_eq!(
                filter.target_count,
                Some(crate::effect::ChoiceCount::exactly(1)),
                "{filter:#?}"
            );
            assert_eq!(
                filter.description(),
                "instant or sorcery spell with a single target"
            );
        }

        let ordinary = tokenize_line("instant or sorcery spell", 0);
        let ordinary = parse_object_filter(&ordinary, false)
            .expect("ordinary spell-domain near miss should remain parseable");
        assert_eq!(ordinary.target_count, None, "{ordinary:#?}");
    }

    #[test]
    fn couldnt_attack_exception_is_an_executable_eligibility_constraint() {
        let tokens = tokenize_line(
            "untapped creatures that didn't attack this turn except for creatures that couldn't attack",
            0,
        );
        let filter = parse_object_filter(&tokens, false)
            .expect("attack-eligibility exception should remain one creature filter");

        assert_eq!(filter.card_types, [CardType::Creature], "{filter:#?}");
        assert!(filter.excluded_card_types.is_empty(), "{filter:#?}");
        assert!(filter.untapped, "{filter:#?}");
        assert!(filter.didnt_attack_this_turn, "{filter:#?}");
        assert!(filter.could_have_attacked_this_turn, "{filter:#?}");
        assert_eq!(
            filter.description(),
            "untapped creature that didn't attack this turn, except for creatures that couldn't attack"
        );
    }

    #[test]
    fn hyphenated_compound_subtype_survives_an_attacking_filter() {
        let tokens = tokenize_line("attacking Assembly-Worker", 0);
        let filter = parse_object_filter(&tokens, false)
            .expect("hyphenated compound subtype should remain typed");
        assert!(filter.attacking, "{filter:#?}");
        assert_eq!(filter.subtypes, [Subtype::AssemblyWorker], "{filter:#?}");
    }

    #[test]
    fn leading_tap_state_stays_in_its_independent_zone_domain() {
        for (word, tapped) in [("untapped", false), ("tapped", true)] {
            let tokens = tokenize_line(&format!("{word} creatures you control or cards from your graveyard"), 0);
            let filter = parse_object_filter(&tokens, false).unwrap();
            assert_eq!(filter.any_of.len(), 2, "{filter:#?}");
            let battlefield = filter.any_of.iter().find(|branch| branch.zone == Some(Zone::Battlefield)).unwrap();
            let graveyard = filter.any_of.iter().find(|branch| branch.zone == Some(Zone::Graveyard)).unwrap();
            assert_eq!(battlefield.tapped, tapped);
            assert_eq!(battlefield.untapped, !tapped);
            assert!(!graveyard.tapped && !graveyard.untapped, "{filter:#?}");
            assert_eq!(graveyard.owner, Some(PlayerFilter::You));
        }
    }

    #[test]
    fn shared_untapped_type_union_keeps_controller_scope() {
        let tokens = tokenize_line("untapped artifacts and/or creatures you control", 0);
        let filter =
            parse_object_filter(&tokens, false).expect("shared-state type union should parse");

        assert_eq!(filter.controller, Some(PlayerFilter::You), "{filter:#?}");
        assert_eq!(filter.zone, Some(Zone::Battlefield), "{filter:#?}");
        assert_eq!(
            filter.union_connective(),
            ironsmith_core::ObjectFilterUnionConnective::AndOr
        );
        assert_eq!(filter.any_of.len(), 2, "{filter:#?}");
        assert!(
            filter.any_of.iter().all(|branch| branch.untapped),
            "{filter:#?}"
        );
        assert_eq!(
            filter.description(),
            "an untapped artifact and/or creature you control"
        );
    }

    #[test]
    fn explicit_card_filter_disjunction_preserves_branch_local_predicates() {
        let tokens = tokenize_line(
            "a Doctor card, a card with doctor's companion, or a Vehicle card",
            0,
        );

        let filter = parse_object_filter(&tokens, false)
            .expect("explicit repeated-card filter union should parse");

        assert_eq!(filter.any_of.len(), 3, "{filter:#?}");
        assert_eq!(filter.any_of[0].subtypes, [Subtype::Doctor]);
        assert!(filter.any_of[1].subtypes.is_empty(), "{filter:#?}");
        assert_eq!(filter.any_of[1].zone, None, "{filter:#?}");
        assert_eq!(
            filter.any_of[1].ability_markers,
            ["doctor's companion".to_string()]
        );
        assert_eq!(filter.any_of[2].subtypes, [Subtype::Vehicle]);
        assert_eq!(
            filter.description(),
            "a Doctor card, a card with doctor's companion, or a Vehicle card"
        );
    }

    #[test]
    fn lexed_generic_card_ability_tail_does_not_invent_a_subtype() {
        let tokens = crate::lexer::lex_line("a card with doctor's companion", 0)
            .expect("generic card ability filter should lex");
        let filter =
            parse_object_filter(&tokens, false).expect("generic card ability filter should parse");

        assert!(filter.subtypes.is_empty(), "{filter:#?}");
        assert_eq!(filter.zone, None, "{filter:#?}");
        assert_eq!(filter.ability_markers, ["doctor's companion".to_string()]);
        assert_eq!(filter.description(), "card with doctor's companion");
    }

    #[test]
    fn generic_card_ability_tail_preserves_explicit_graveyard_location() {
        let tokens = crate::lexer::lex_line("cards with cycling from your graveyard", 0)
            .expect("generic card ability filter should lex");

        let filter =
            parse_object_filter(&tokens, false).expect("generic card ability filter should parse");

        assert_eq!(filter.zone, Some(Zone::Graveyard), "{filter:#?}");
        assert_eq!(filter.owner, Some(PlayerFilter::You), "{filter:#?}");
        assert_eq!(filter.ability_markers, ["cycling".to_string()]);
        assert_eq!(filter.description(), "card with cycling in your graveyard");
    }

    #[test]
    fn repeated_card_union_lifts_shared_graveyard_scope_and_keeps_ability_marker() {
        let tokens = crate::lexer::lex_line(
            "Assassin card or card with freerunning from your graveyard",
            0,
        )
        .expect("repeated card union should lex");

        let filter = parse_object_filter(&tokens, false).expect("repeated card union should parse");

        assert_eq!(filter.zone, Some(Zone::Graveyard), "{filter:#?}");
        assert_eq!(filter.owner, Some(PlayerFilter::You), "{filter:#?}");
        assert_eq!(filter.any_of.len(), 2, "{filter:#?}");
        assert!(filter.any_of.iter().all(|arm| arm.zone.is_none()));
        assert!(
            filter
                .any_of
                .iter()
                .any(|arm| { arm.subtypes == [Subtype::Assassin] && arm.has_explicit_card_noun() })
        );
        assert!(filter.any_of.iter().any(|arm| {
            arm.ability_markers == ["freerunning".to_string()] && arm.has_explicit_card_noun()
        }));
    }

    #[test]
    fn ability_filter_preserves_authored_controller_qualifier_order() {
        let permanent_tokens = tokenize_line("permanent with fading you control", 0);
        let permanent = parse_object_filter(&permanent_tokens, false)
            .expect("postpositive permanent ability filter should parse");
        // CR 110.4c: the battlefield noun "permanent" is zone-only.
        assert!(permanent.card_types.is_empty(), "{permanent:#?}");
        assert_eq!(permanent.zone, Some(Zone::Battlefield), "{permanent:#?}");
        assert_eq!(permanent.ability_markers, ["fading".to_string()]);
        assert!(
            permanent.has_controller_after_qualifiers_surface(),
            "{permanent:#?}"
        );
        let permanent_lexed = parse_object_filter_lexed(&permanent_tokens, false)
            .expect("lexed postpositive permanent ability filter should parse");
        assert!(
            permanent_lexed.has_controller_after_qualifiers_surface(),
            "{permanent_lexed:#?}"
        );
        let permanent_words =
            parse_object_filter_words(&["permanent", "with", "fading", "you", "control"], false)
                .expect("word-based postpositive permanent ability filter should parse");
        assert!(
            permanent_words.has_controller_after_qualifiers_surface(),
            "{permanent_words:#?}"
        );

        let postpositive_creature_tokens = tokenize_line("creature with defender you control", 0);
        let postpositive_creature = parse_object_filter(&postpositive_creature_tokens, false)
            .expect("postpositive creature ability filter should parse");
        assert_eq!(postpositive_creature.card_types, [CardType::Creature]);
        assert!(
            postpositive_creature.has_controller_after_qualifiers_surface(),
            "{postpositive_creature:#?}"
        );

        let canonical_tokens = tokenize_line("creature you control with defender", 0);
        let canonical = parse_object_filter(&canonical_tokens, false)
            .expect("canonical creature ability filter should parse");
        assert_eq!(canonical.card_types, [CardType::Creature]);
        assert!(
            !canonical.has_controller_after_qualifiers_surface(),
            "{canonical:#?}"
        );
    }

    #[test]
    fn numeric_and_chosen_filters_preserve_authored_controller_qualifier_order() {
        let numeric_tokens = tokenize_line("creature with power 4 or greater you control", 0);
        let numeric = parse_object_filter(&numeric_tokens, false)
            .expect("postpositive numeric filter should parse");
        assert_eq!(numeric.power, Some(Comparison::GreaterThanOrEqual(4)));
        assert!(
            numeric.has_controller_after_qualifiers_surface(),
            "{numeric:#?}"
        );

        let chosen_tokens = tokenize_line("permanent of the chosen type you control", 0);
        let chosen = parse_object_filter(&chosen_tokens, false)
            .expect("postpositive chosen-type filter should parse");
        assert!(chosen.chosen_creature_type, "{chosen:#?}");
        assert!(
            chosen.has_controller_after_qualifiers_surface(),
            "{chosen:#?}"
        );

        let canonical_tokens = tokenize_line("creature you control with power 4 or greater", 0);
        let canonical = parse_object_filter(&canonical_tokens, false)
            .expect("canonical numeric filter should parse");
        assert!(
            !canonical.has_controller_after_qualifiers_surface(),
            "{canonical:#?}"
        );

        let that_player_tokens =
            tokenize_line("creature that player controls with power 4 or greater", 0);
        let that_player = parse_object_filter(&that_player_tokens, false)
            .expect("that-player controller filter should parse");
        assert!(
            !that_player.has_controller_after_qualifiers_surface(),
            "{that_player:#?}"
        );
    }

    #[test]
    fn subtype_union_preserves_shared_article_and_serial_or_surface() {
        let tokens = tokenize_line("a Kraken, Leviathan, Merfolk, Octopus, or Serpent", 0);
        let filter =
            parse_object_filter(&tokens, false).expect("serial subtype union should parse");

        assert_eq!(
            filter.subtypes,
            [
                Subtype::Kraken,
                Subtype::Leviathan,
                Subtype::Merfolk,
                Subtype::Octopus,
                Subtype::Serpent,
            ]
        );
        assert!(filter.has_serial_or_list_surface(), "{filter:#?}");
        assert!(
            filter.has_shared_indefinite_article_surface(),
            "{filter:#?}"
        );
        assert_eq!(
            filter.description(),
            "a Kraken, Leviathan, Merfolk, Octopus, or Serpent"
        );

        let excluded_tokens = tokenize_line(
            "creature that isn't a Kraken, Leviathan, Merfolk, Octopus, or Serpent",
            0,
        );
        let excluded = parse_object_filter(&excluded_tokens, false)
            .expect("negative serial subtype union should parse");
        assert!(excluded.has_serial_or_list_surface(), "{excluded:#?}");
        assert_eq!(excluded.card_types, [CardType::Creature]);
        assert!(excluded.subtypes.is_empty(), "{excluded:#?}");
        assert_eq!(
            excluded.excluded_subtypes,
            [
                Subtype::Kraken,
                Subtype::Leviathan,
                Subtype::Merfolk,
                Subtype::Octopus,
                Subtype::Serpent,
            ],
        );
        assert!(excluded.any_of.is_empty(), "{excluded:#?}");
        assert_eq!(
            ironsmith_core::filter_model::describe_relative_characteristic_list_filter(&excluded)
                .as_deref(),
            Some("creature that isn't a Kraken, Leviathan, Merfolk, Octopus, or Serpent")
        );

        let each_tokens = tokenize_line(
            "each creature that isn't an Insect, Rat, Spider, or Squirrel",
            0,
        );
        let each = parse_object_filter(&each_tokens, false)
            .expect("quantified negative subtype list should parse");
        assert_eq!(each.card_types, [CardType::Creature]);
        assert_eq!(
            each.excluded_subtypes,
            [
                Subtype::Insect,
                Subtype::Rat,
                Subtype::Spider,
                Subtype::Squirrel,
            ],
        );
        assert!(
            each.subtypes.is_empty() && each.any_of.is_empty(),
            "{each:#?}"
        );
        assert_eq!(
            ironsmith_core::filter_model::describe_relative_characteristic_list_filter(&each)
                .as_deref(),
            Some("creature that isn't an Insect, Rat, Spider, or Squirrel"),
        );
    }

    #[test]
    fn general_filter_entrypoint_keeps_branch_scoped_comma_collection() {
        let tokens = tokenize_line(
            "enchantments you both own and control, all Auras you own attached to permanents you control, and all Auras you own attached to attacking creatures your opponents control",
            0,
        );
        let filter =
            parse_object_filter(&tokens, false).expect("branch-scoped collection should parse");

        assert_eq!(filter.any_of.len(), 3, "{filter:#?}");
        assert!(filter.has_conjunctive_set_surface());
        assert_eq!(filter.owner, Some(PlayerFilter::You));
        assert!(filter.any_of.iter().any(|branch| {
            branch.subtypes == [Subtype::Aura]
                && branch.attached_to_object.as_deref().is_some_and(|host| {
                    host.attacking && host.controller == Some(PlayerFilter::Opponent)
                })
        }));
    }

    #[test]
    fn repeated_or_subtype_union_does_not_infer_serial_comma_surface() {
        let tokens = tokenize_line("a Kraken or Leviathan or Merfolk or Octopus or Serpent", 0);
        let filter =
            parse_object_filter(&tokens, false).expect("repeated-or subtype union should parse");

        assert!(!filter.has_serial_or_list_surface(), "{filter:#?}");
        assert!(
            filter.has_shared_indefinite_article_surface(),
            "{filter:#?}"
        );
        assert_eq!(
            filter.description(),
            "a Kraken or Leviathan or Merfolk or Octopus or Serpent"
        );
    }

    #[test]
    fn parsed_card_noun_remains_visible_after_context_clears_the_zone() {
        let tokens = tokenize_line("instant or sorcery card", 0);
        let mut filter =
            parse_object_filter_lexed(&tokens, false).expect("typed card filter should parse");

        filter.zone = None;
        assert!(filter.has_explicit_card_noun());
        assert_eq!(filter.description(), "instant or sorcery card");
    }

    #[test]
    fn shared_card_noun_preserves_plain_and_as_an_inclusive_set_surface() {
        let tokens = tokenize_line("instant and sorcery card in your graveyard", 0);
        let filter =
            parse_object_filter(&tokens, false).expect("conjunctive card filter should parse");

        assert!(filter.any_of.is_empty(), "{filter:#?}");
        assert_eq!(
            filter.card_types,
            [CardType::Instant, CardType::Sorcery],
            "{filter:#?}"
        );
        assert!(filter.has_conjunctive_set_surface(), "{filter:#?}");
        assert_eq!(
            filter.description(),
            "instant and sorcery card in your graveyard"
        );

        let disjunctive = tokenize_line("instant or sorcery card in your graveyard", 0);
        let disjunctive =
            parse_object_filter(&disjunctive, false).expect("disjunctive filter should parse");
        assert!(
            !disjunctive.has_conjunctive_set_surface(),
            "{disjunctive:#?}"
        );
        assert_eq!(
            disjunctive.description(),
            "instant or sorcery card in your graveyard"
        );

        let compound_type = tokenize_line("artifact creature with flying and vigilance", 0);
        let compound_type =
            parse_object_filter(&compound_type, false).expect("compound type filter should parse");
        assert!(
            !compound_type.has_conjunctive_set_surface(),
            "an `and` in a later qualifier must not join adjacent card types: {compound_type:#?}"
        );
        assert!(
            !compound_type
                .description()
                .starts_with("artifact and creature"),
            "{}",
            compound_type.description()
        );
    }

    #[test]
    fn parse_object_filter_preserves_original_printing_set_qualifier() {
        let tokens = tokenize_line(
            "nontoken permanent with a name originally printed in the Antiquities expansion",
            0,
        );

        let filter = parse_object_filter_lexed(&tokens, false)
            .expect("historical printing qualifier should parse");

        assert!(filter.nontoken);
        assert_eq!(filter.zone, Some(Zone::Battlefield));
        assert_eq!(
            filter.name_originally_printed_in_set.as_deref(),
            Some("Antiquities")
        );
        assert_eq!(
            filter.description(),
            "nontoken permanent with a name originally printed in the Antiquities expansion"
        );
    }

    #[test]
    fn parse_object_filter_preserves_named_draft_color_history() {
        let tokens = crate::lexer::lex_line(
            "creature that's one or more of the colors chosen as you drafted cards named Draft Test",
            0,
        )
        .expect("draft-color filter should lex losslessly");
        let filter =
            parse_object_filter_lexed(&tokens, false).expect("draft-color qualifier should parse");

        assert_eq!(filter.card_types, [CardType::Creature]);
        assert!(filter.name.is_none(), "{filter:#?}");
        assert_eq!(
            filter.colors_chosen_while_drafting_named.as_deref(),
            Some("Draft Test")
        );
        assert_eq!(
            filter.description(),
            "creature that's one or more of the colors chosen as you drafted cards named Draft Test"
        );
    }

    #[test]
    fn parse_object_filter_preserves_plural_counter_surface_semantically() {
        let plural_tokens = tokenize_line("creatures you control with +1/+1 counters on them", 0);
        let plural = parse_object_filter_lexed(&plural_tokens, false)
            .expect("plural counter filter should parse");
        assert_eq!(
            plural.with_counter,
            Some(crate::filter::CounterConstraint::Typed(
                crate::object::CounterType::PlusOnePlusOne,
            ))
        );
        assert!(
            plural
                .description()
                .ends_with("with +1/+1 counters on them"),
            "{}",
            plural.description()
        );

        let singular_tokens = tokenize_line("a creature you control with a +1/+1 counter on it", 0);
        let singular = parse_object_filter_lexed(&singular_tokens, false)
            .expect("singular counter filter should parse");
        assert!(
            singular
                .description()
                .ends_with("with a +1/+1 counter on it"),
            "{}",
            singular.description()
        );
        assert_eq!(plural, singular);
    }

    #[test]
    fn parse_attached_reference_or_another_disjunction_handles_articles_without_word_view() {
        let tokens = tokenize_line("enchanted creature or another creature", 0);

        let filter = parse_attached_reference_or_another_disjunction(&tokens)
            .expect("attached-reference disjunction should parse")
            .expect("attached-reference disjunction should be recognized");

        assert_eq!(filter.any_of.len(), 2);
        assert!(
            filter.any_of[0]
                .tagged_constraints
                .iter()
                .any(|constraint| {
                    constraint.tag.as_str() == crate::tag::CompilerReferenceTag::Enchanted.as_str()
                        && constraint.relation == TaggedOpbjectRelation::IsTaggedObject
                }),
            "{filter:?}"
        );
        assert_eq!(filter.any_of[0].card_types, vec![CardType::Creature]);
        assert_eq!(filter.any_of[1].card_types, vec![CardType::Creature]);
        assert!(filter.any_of[1].other);
    }

    #[test]
    fn card_filters_keep_only_authored_zone_restrictions() {
        for (phrase, zone) in [
            ("a creature card", None),
            ("an artifact card", None),
            ("a creature", Some(Zone::Battlefield)),
            ("an artifact", Some(Zone::Battlefield)),
            ("a creature card in your graveyard", Some(Zone::Graveyard)),
            ("an artifact card in your hand", Some(Zone::Hand)),
        ] {
            let filter = parse_object_filter_lexed(&tokenize_line(phrase, 0), false)
                .expect("card or permanent filter");
            assert_eq!(filter.zone, zone, "{phrase}: {filter:?}");
        }
    }

    #[test]
    fn parse_object_filter_lexed_parses_suffix_owned_zone() {
        let tokens = tokenize_line("artifact card from your graveyard", 0);

        let filter = parse_object_filter_lexed(&tokens, false).expect("object filter should parse");

        assert_eq!(filter.owner, Some(PlayerFilter::You));
        assert_eq!(filter.zone, Some(Zone::Graveyard));
        assert_eq!(filter.card_types, vec![CardType::Artifact]);
    }

    #[test]
    fn spell_filter_keeps_shared_type_comparison_domains_nested() {
        let tokens = tokenize_line(
            "creature spell that doesn't share a creature type with a creature you control or a creature card in your graveyard",
            0,
        );

        let filter = parse_object_filter_lexed(&tokens, false)
            .expect("shared-creature-type spell filter should parse");

        assert_eq!(filter.zone, Some(Zone::Stack), "{filter:#?}");
        assert_eq!(
            filter.stack_kind,
            Some(crate::filter::StackObjectKind::Spell),
            "{filter:#?}"
        );
        assert_eq!(filter.card_types, vec![CardType::Creature]);
        assert_eq!(filter.no_shared_creature_types_with.len(), 2);
        assert_eq!(
            filter.no_shared_creature_types_with[0].zone,
            Some(Zone::Battlefield)
        );
        assert_eq!(
            filter.no_shared_creature_types_with[1].zone,
            Some(Zone::Graveyard)
        );
        assert_eq!(
            filter.owner, None,
            "the comparison owner is not the spell owner"
        );
        assert!(
            filter
                .description()
                .contains("doesn't share a creature type with"),
            "{}",
            filter.description()
        );
    }

    #[test]
    fn mana_value_comparison_rhs_does_not_leak_source_type_into_filter_union() {
        let tokens = tokenize_line(
            "instant or sorcery card with mana value less than or equal to this creature's power from your graveyard",
            0,
        );

        let filter = parse_object_filter_lexed(&tokens, false).expect("object filter should parse");

        assert_eq!(
            filter.card_types,
            vec![CardType::Instant, CardType::Sorcery]
        );
        assert!(!filter.card_types.contains(&CardType::Creature));
        assert_eq!(filter.owner, Some(PlayerFilter::You));
        assert_eq!(filter.zone, Some(Zone::Graveyard));
        assert!(
            matches!(
                filter.mana_value.as_ref(),
                Some(crate::filter::Comparison::LessThanOrEqualExpr(value))
                    if matches!(
                        value.unhinted(),
                        crate::effect::Value::PowerOf(spec)
                            if matches!(spec.unhinted(), crate::target::ChooseSpec::Source)
                    )
            ),
            "{filter:#?}"
        );
    }

    #[test]
    fn shared_terminal_card_noun_lifts_dynamic_mana_value_over_type_union() {
        let tokens = tokenize_line(
            "instant or sorcery card with mana value less than or equal to his power from your graveyard",
            0,
        );

        let filter = parse_object_filter_lexed(&tokens, false).expect("object filter should parse");

        assert!(filter.any_of.is_empty(), "{filter:#?}");
        assert_eq!(
            filter.card_types,
            vec![CardType::Instant, CardType::Sorcery]
        );
        assert_eq!(filter.owner, Some(PlayerFilter::You));
        assert_eq!(filter.zone, Some(Zone::Graveyard));
        assert!(matches!(
            filter.mana_value.as_ref(),
            Some(crate::filter::Comparison::LessThanOrEqualExpr(value))
                if value.unhinted() == &crate::effect::Value::SourcePower
                    && value.has_surface_hint(
                        ironsmith_core::ValueSurfaceHint::MasculineSourcePossessive
                    )
        ));
    }

    #[test]
    fn shared_terminal_card_noun_scopes_graveyard_over_and_or_type_arms() {
        let tokens = crate::lexer::lex_line("artifact and/or creature card in your graveyard", 0)
            .expect("shared-domain filter should lex");
        assert!(
            has_shared_terminal_object_noun(&tokens),
            "the one terminal card noun must scope both selector arms"
        );

        let filter = parse_object_filter(&tokens, false).expect("shared card domain should parse");

        assert!(filter.any_of.is_empty(), "{filter:#?}");
        assert_eq!(
            filter.card_types,
            [CardType::Artifact, CardType::Creature],
            "{filter:#?}"
        );
        assert_eq!(filter.owner, Some(PlayerFilter::You), "{filter:#?}");
        assert_eq!(filter.zone, Some(Zone::Graveyard), "{filter:#?}");
        assert_eq!(
            filter.union_connective(),
            ObjectFilterUnionConnective::AndOr
        );
        assert_eq!(
            filter.description(),
            "artifact and/or creature card in your graveyard"
        );
    }

    #[test]
    fn independently_nouned_and_or_arms_keep_their_own_domains() {
        let tokens = crate::lexer::lex_line(
            "artifacts you control and/or creature cards in your graveyard",
            0,
        )
        .expect("independently scoped filter should lex");
        assert!(
            !has_shared_terminal_object_noun(&tokens),
            "independently nouned domains must not inherit a shared suffix"
        );

        let filter =
            parse_object_filter(&tokens, false).expect("independently scoped domains should parse");

        assert_eq!(filter.any_of.len(), 2, "{filter:#?}");
        assert!(filter.any_of.iter().any(|branch| {
            branch.card_types == [CardType::Artifact]
                && branch.controller == Some(PlayerFilter::You)
                && branch.zone == Some(Zone::Battlefield)
                && branch.owner.is_none()
        }));
        assert!(filter.any_of.iter().any(|branch| {
            branch.card_types == [CardType::Creature]
                && branch.owner == Some(PlayerFilter::You)
                && branch.zone == Some(Zone::Graveyard)
                && branch.controller.is_none()
        }));
    }

    #[test]
    fn shared_terminal_card_noun_keeps_branch_exclusion_and_common_graveyard_domain() {
        for (text, expected_types, has_mana_value) in [
            (
                "artifact or non-Aura enchantment card from your graveyard",
                vec![CardType::Artifact, CardType::Enchantment],
                false,
            ),
            (
                "artifact, creature, or non-Aura enchantment card with mana value 3 or less from your graveyard",
                vec![
                    CardType::Artifact,
                    CardType::Creature,
                    CardType::Enchantment,
                ],
                true,
            ),
        ] {
            let tokens = tokenize_line(text, 0);
            assert!(
                has_shared_terminal_object_noun(&tokens),
                "the terminal card noun must scope every union arm: {text}"
            );
            let filter =
                parse_object_filter_lexed(&tokens, false).expect("object filter should parse");

            assert_eq!(filter.owner, Some(PlayerFilter::You), "{filter:#?}");
            assert_eq!(filter.zone, Some(Zone::Graveyard), "{filter:#?}");
            assert_eq!(filter.mana_value.is_some(), has_mana_value, "{filter:#?}");
            assert!(filter.card_types.is_empty(), "{filter:#?}");
            assert!(filter.excluded_subtypes.is_empty(), "{filter:#?}");
            assert_eq!(filter.any_of.len(), expected_types.len(), "{filter:#?}");
            for card_type in expected_types {
                let branch = filter
                    .any_of
                    .iter()
                    .find(|branch| branch.card_types == [card_type])
                    .unwrap_or_else(|| panic!("missing {card_type:?} arm: {filter:#?}"));
                if card_type == CardType::Enchantment {
                    assert_eq!(branch.excluded_subtypes, [Subtype::Aura], "{filter:#?}");
                } else {
                    assert!(branch.excluded_subtypes.is_empty(), "{filter:#?}");
                }
            }
        }
    }

    #[test]
    fn repeated_card_nouns_keep_trailing_mana_value_branch_local() {
        let tokens = tokenize_line(
            "land card or creature card with mana value less than or equal to his power from your graveyard",
            0,
        );

        let filter = parse_object_filter_lexed(&tokens, false).expect("object filter should parse");

        assert_eq!(filter.any_of.len(), 2, "{filter:#?}");
        let land = filter
            .any_of
            .iter()
            .find(|branch| branch.card_types == [CardType::Land])
            .expect("land arm");
        let creature = filter
            .any_of
            .iter()
            .find(|branch| branch.card_types == [CardType::Creature])
            .expect("creature arm");
        assert!(land.mana_value.is_none(), "{land:#?}");
        assert!(matches!(
            creature.mana_value.as_ref(),
            Some(crate::filter::Comparison::LessThanOrEqualExpr(value))
                if value.unhinted() == &crate::effect::Value::SourcePower
        ));
    }

    #[test]
    fn parse_object_filter_lexed_parses_controller_without_owner_suffix() {
        let tokens = tokenize_line("land you control but don't own", 0);

        let filter = parse_object_filter_lexed(&tokens, false).expect("object filter should parse");

        assert_eq!(filter.controller, Some(PlayerFilter::You));
        assert_eq!(filter.owner, Some(PlayerFilter::NotYou));
        assert_eq!(filter.zone, Some(Zone::Battlefield));
        assert_eq!(filter.card_types, vec![CardType::Land]);
    }

    #[test]
    fn parse_object_filter_lexed_distinguishes_basic_land_type_from_basic_supertype() {
        for text in [
            "land card with a basic land type",
            "land cards that each have a basic land type",
        ] {
            let tokens = tokenize_line(text, 0);
            let filter = parse_object_filter_lexed(&tokens, false).expect("basic-land-type filter");

            assert_eq!(filter.card_types, vec![CardType::Land], "{filter:#?}");
            assert!(filter.has_basic_land_type, "{filter:#?}");
            assert!(filter.supertypes.is_empty(), "{filter:#?}");
            assert_eq!(filter.description(), "land card with a basic land type");
        }
    }

    #[test]
    fn parse_object_filter_lexed_treats_adjacent_card_types_as_conjunctive() {
        let tokens = tokenize_line("artifact creature", 0);

        let filter = parse_object_filter_lexed(&tokens, false).expect("object filter should parse");

        assert!(filter.card_types.is_empty(), "{filter:#?}");
        assert_eq!(
            filter.all_card_types,
            vec![CardType::Artifact, CardType::Creature]
        );
        assert_eq!(filter.zone, Some(Zone::Battlefield));
    }

    #[test]
    fn parse_object_filter_lexed_preserves_adjacent_compound_subtypes() {
        let tokens = crate::lexer::lex_line("Eldrazi Spawn creatures you control", 0)
            .expect("compound subtype fixture should lex");
        let filter =
            parse_object_filter_lexed(&tokens, false).expect("compound subtype should parse");

        assert!(filter.subtypes.is_empty(), "{filter:#?}");
        assert_eq!(filter.all_subtypes, vec![Subtype::Eldrazi, Subtype::Spawn]);
    }

    #[test]
    fn parse_object_filter_lexed_keeps_explicit_type_lists_disjunctive() {
        let tokens = tokenize_line("artifact, creature, or land", 0);

        let filter = parse_object_filter_lexed(&tokens, false).expect("object filter should parse");

        assert_eq!(
            filter.card_types,
            vec![CardType::Artifact, CardType::Creature, CardType::Land]
        );
        assert!(filter.all_card_types.is_empty(), "{filter:#?}");
        assert_eq!(filter.zone, Some(Zone::Battlefield));
    }

    #[test]
    fn parse_object_filter_lexed_keeps_comma_only_type_lists_disjunctive() {
        let tokens = tokenize_line("artifact, creature, enchantment", 0);

        let filter = parse_object_filter_lexed(&tokens, false).expect("object filter should parse");

        assert_eq!(
            filter.card_types,
            vec![
                CardType::Artifact,
                CardType::Creature,
                CardType::Enchantment
            ]
        );
        assert!(filter.all_card_types.is_empty(), "{filter:#?}");
        assert_eq!(filter.zone, Some(Zone::Battlefield));
    }

    #[test]
    fn parse_object_filter_words_parses_target_and_iterated_controller_suffixes() {
        let target_filter =
            parse_simple_object_filter_words(&["artifact", "target", "player", "controls"], false)
                .expect("target-player controller suffix should parse");
        assert_eq!(
            target_filter.controller,
            Some(PlayerFilter::target_player())
        );
        assert_eq!(target_filter.zone, Some(Zone::Battlefield));
        assert_eq!(target_filter.card_types, vec![CardType::Artifact]);

        let iterated_filter =
            parse_simple_object_filter_words(&["creature", "that", "player", "controls"], false)
                .expect("that-player controller suffix should parse");
        assert_eq!(
            iterated_filter.controller,
            Some(PlayerFilter::IteratedPlayer)
        );
        assert_eq!(iterated_filter.zone, Some(Zone::Battlefield));
        assert_eq!(iterated_filter.card_types, vec![CardType::Creature]);
    }

    #[test]
    fn parse_object_filter_lexed_parses_controlled_spells_on_stack() {
        let tokens = tokenize_line("spells you control", 0);

        let filter = parse_object_filter_lexed(&tokens, false).expect("object filter should parse");

        assert_eq!(filter.controller, Some(PlayerFilter::You));
        assert_eq!(filter.zone, Some(Zone::Stack));
        assert_eq!(
            filter.stack_kind,
            Some(crate::filter::StackObjectKind::Spell)
        );
        assert!(filter.has_mana_cost);
    }

    #[test]
    fn phyrexian_mana_placeholder_becomes_an_executable_mana_cost_predicate() {
        let tokens = tokenize_line("spell with {H} in its mana cost", 0);
        let filter = parse_object_filter(&tokens, false)
            .expect("the Phyrexian-mana spell filter should parse");

        assert_eq!(filter.zone, Some(Zone::Stack), "{filter:#?}");
        assert_eq!(
            filter.stack_kind,
            Some(crate::filter::StackObjectKind::Spell),
            "{filter:#?}"
        );
        assert!(filter.has_mana_cost, "{filter:#?}");
        assert!(filter.has_phyrexian_mana_symbol, "{filter:#?}");
        assert_eq!(filter.description(), "spell with {H} in its mana cost");

        let lexed = parse_object_filter_lexed(&tokens, false)
            .expect("the trigger-facing lexed parser should retain the predicate");
        assert!(lexed.has_phyrexian_mana_symbol, "{lexed:#?}");

        let ordinary = parse_object_filter(&tokenize_line("spell with a mana cost", 0), false)
            .expect("ordinary mana-cost filter should parse");
        assert!(!ordinary.has_phyrexian_mana_symbol, "{ordinary:#?}");
    }

    #[test]
    fn parse_object_filter_preserves_excluded_cast_origin_zone() {
        let tokens = tokenize_line("spell that wasn't cast from its owner's hand", 0);

        let filter = parse_object_filter(&tokens, false)
            .expect("negative spell cast-origin filter should parse");

        assert_eq!(filter.zone, Some(Zone::Stack), "{filter:#?}");
        assert_eq!(
            filter.stack_kind,
            Some(crate::filter::StackObjectKind::Spell),
            "{filter:#?}"
        );
        assert_eq!(
            filter.excluded_cast_origin_zone,
            Some(Zone::Hand),
            "{filter:#?}"
        );
        assert_eq!(
            filter.description(),
            "spell that wasn't cast from its owner's hand"
        );
    }

    #[test]
    fn parse_object_filter_preserves_positive_cast_origin_zone() {
        let tokens = tokenize_line("spells you cast from exile", 0);

        let filter =
            parse_object_filter(&tokens, false).expect("positive cast-origin filter should parse");

        assert_eq!(filter.zone, Some(Zone::Exile), "{filter:#?}");
        assert_eq!(filter.cast_by, Some(PlayerFilter::You), "{filter:#?}");
        assert!(filter.has_mana_cost, "{filter:#?}");

        let qualified = tokenize_line(
            "colorless spells you cast from your hand with mana value 7 or greater",
            0,
        );
        let qualified = parse_object_filter(&qualified, false)
            .expect("trailing spell qualifiers must not hide the cast origin");
        assert_eq!(qualified.zone, Some(Zone::Hand), "{qualified:#?}");
        assert_eq!(qualified.cast_by, Some(PlayerFilter::You), "{qualified:#?}");
        assert_eq!(
            qualified.mana_value,
            Some(Comparison::GreaterThanOrEqual(7)),
            "{qualified:#?}"
        );
    }

    #[test]
    fn explicit_stack_spell_preserves_positive_cast_origin_without_cast_by() {
        let tokens = tokenize_line("spell cast from a graveyard", 0);

        let filter = parse_object_filter_lexed(&tokens, false)
            .expect("positive cast-origin stack-spell filter should parse");

        assert_eq!(filter.zone, Some(Zone::Graveyard), "{filter:#?}");
        assert_eq!(filter.cast_by, None, "{filter:#?}");
        assert_eq!(
            filter.stack_kind,
            Some(crate::filter::StackObjectKind::Spell),
            "{filter:#?}"
        );
        assert!(filter.has_mana_cost, "{filter:#?}");
    }

    #[test]
    fn shared_terminal_spell_noun_scopes_over_type_union_and_qualifiers() {
        let tokens = tokenize_line("instant or sorcery spell you control with mana value X", 0);

        let filter =
            parse_object_filter(&tokens, false).expect("shared-noun spell filter should parse");

        assert!(filter.any_of.is_empty(), "{filter:#?}");
        assert_eq!(
            filter.card_types,
            [CardType::Instant, CardType::Sorcery],
            "{filter:#?}"
        );
        assert_eq!(filter.zone, Some(Zone::Stack), "{filter:#?}");
        assert_eq!(filter.controller, Some(PlayerFilter::You), "{filter:#?}");
        assert_eq!(
            filter.stack_kind,
            Some(crate::filter::StackObjectKind::Spell),
            "{filter:#?}"
        );
        assert!(matches!(
            filter.mana_value.as_ref(),
            Some(Comparison::EqualExpr(value))
                if value.unhinted() == &crate::effect::Value::X
        ));
        assert_eq!(
            filter.description(),
            "an instant or sorcery spell you control with mana value X"
        );
    }

    #[test]
    fn parse_object_filter_lexed_parses_split_face_state_and_chosen_type_atoms() {
        let tokens = tokenize_line("face down chosen type creatures", 0);

        let filter = parse_object_filter_lexed(&tokens, false).expect("object filter should parse");

        assert_eq!(filter.face_down, Some(true));
        assert!(filter.chosen_creature_type);
        assert_eq!(filter.card_types, vec![CardType::Creature]);
        assert_eq!(filter.zone, Some(Zone::Battlefield));
    }

    #[test]
    fn parse_object_filter_lexed_parses_hyphenated_face_state_and_nonchosen_type_atoms() {
        let tokens = tokenize_line("face-up nonchosen type creatures", 0);

        let filter = parse_object_filter_lexed(&tokens, false).expect("object filter should parse");

        assert_eq!(filter.face_down, Some(false));
        assert!(filter.excluded_chosen_creature_type);
        assert_eq!(filter.card_types, vec![CardType::Creature]);
        assert_eq!(filter.zone, Some(Zone::Battlefield));
    }

    #[test]
    fn parse_object_filter_lexed_parses_negated_chosen_type_suffix() {
        let tokens = tokenize_line("creatures that aren't of the chosen type", 0);

        let filter = parse_object_filter_lexed(&tokens, false).expect("object filter should parse");

        assert_eq!(filter.card_types, vec![CardType::Creature]);
        assert!(!filter.chosen_creature_type);
        assert!(filter.excluded_chosen_creature_type);
        assert_eq!(filter.zone, Some(Zone::Battlefield));
    }

    #[test]
    fn parse_object_filter_lexed_preserves_all_types_chosen_this_way() {
        let tokens = tokenize_line("creatures that aren't of a type chosen this way", 0);

        let filter = parse_object_filter_lexed(&tokens, false).expect("object filter should parse");

        assert_eq!(filter.card_types, vec![CardType::Creature]);
        assert!(!filter.excluded_chosen_creature_type);
        assert!(filter.excluded_any_chosen_creature_type, "{filter:#?}");
        assert!(filter.has_chosen_type_this_way_surface(), "{filter:#?}");
        assert_eq!(
            filter.description(),
            "creature that aren't of a type chosen this way"
        );
    }

    #[test]
    fn relative_unions_keep_the_common_domain_outside_the_union_arms() {
        let mycotyrant = tokenize_line("creatures you control that are Fungi and/or Saprolings", 0);
        let mycotyrant =
            parse_object_filter_lexed(&mycotyrant, false).expect("relative subtype union");
        assert_eq!(mycotyrant.card_types, [CardType::Creature]);
        assert_eq!(mycotyrant.subtypes, [Subtype::Fungus, Subtype::Saproling]);
        assert!(!mycotyrant.type_or_subtype_union, "{mycotyrant:#?}");
        assert!(mycotyrant.any_of.is_empty(), "{mycotyrant:#?}");
        assert!(mycotyrant.has_relative_characteristic_list_surface());
        assert_eq!(
            mycotyrant.union_connective(),
            ObjectFilterUnionConnective::AndOr
        );

        let zombies_or_tokens =
            tokenize_line("creatures you control that are Zombies and/or tokens", 0);
        let zombies_or_tokens =
            parse_object_filter_lexed(&zombies_or_tokens, false).expect("relative mixed union");
        assert_eq!(zombies_or_tokens.card_types, [CardType::Creature]);
        assert_eq!(zombies_or_tokens.controller, Some(PlayerFilter::You));
        assert!(!zombies_or_tokens.token, "{zombies_or_tokens:#?}");
        assert!(
            zombies_or_tokens.subtypes.is_empty(),
            "{zombies_or_tokens:#?}"
        );
        assert_eq!(zombies_or_tokens.any_of.len(), 2, "{zombies_or_tokens:#?}");
        assert!(
            zombies_or_tokens
                .any_of
                .iter()
                .any(|arm| arm.subtypes == [Subtype::Zombie]),
            "{zombies_or_tokens:#?}"
        );
        assert!(
            zombies_or_tokens.any_of.iter().any(|arm| arm.token),
            "{zombies_or_tokens:#?}"
        );
        assert!(zombies_or_tokens.has_relative_characteristic_list_surface());

        let token_or_rabbit =
            tokenize_line("other creature you control that's a token or a Rabbit", 0);
        let token_or_rabbit =
            parse_object_filter_lexed(&token_or_rabbit, false).expect("relative mixed union");
        assert_eq!(token_or_rabbit.card_types, [CardType::Creature]);
        assert_eq!(token_or_rabbit.controller, Some(PlayerFilter::You));
        assert!(token_or_rabbit.other);
        assert_eq!(token_or_rabbit.any_of.len(), 2, "{token_or_rabbit:#?}");
        assert!(
            token_or_rabbit.any_of.iter().any(|arm| arm.token),
            "{token_or_rabbit:#?}"
        );
        assert!(
            token_or_rabbit
                .any_of
                .iter()
                .any(|arm| arm.subtypes == [Subtype::Rabbit]),
            "{token_or_rabbit:#?}"
        );
        assert!(token_or_rabbit.has_relative_characteristic_list_surface());
        assert_eq!(
            token_or_rabbit.description(),
            "another creature you control that's a token or a Rabbit"
        );

        let spirits_or_enchantments = tokenize_line(
            "permanents you control that are Spirits and/or enchantments",
            0,
        );
        let spirits_or_enchantments = parse_object_filter_lexed(&spirits_or_enchantments, false)
            .expect("relative type-or-subtype union");
        assert!(spirits_or_enchantments.card_types.is_empty());
        assert!(spirits_or_enchantments.subtypes.is_empty());
        assert_eq!(spirits_or_enchantments.any_of.len(), 2);
        assert!(
            spirits_or_enchantments
                .any_of
                .iter()
                .any(|arm| arm.subtypes == [Subtype::Spirit])
        );
        assert!(
            spirits_or_enchantments
                .any_of
                .iter()
                .any(|arm| arm.card_types == [CardType::Enchantment])
        );
        assert!(spirits_or_enchantments.has_relative_characteristic_list_surface());
    }

    #[test]
    fn comparison_qualified_union_keeps_the_comparison_on_its_authored_arm() {
        let tokens = tokenize_line("creatures with power 2 or less and/or Walls", 0);
        let filter = parse_object_filter_lexed(&tokens, false)
            .expect("comparison-qualified characteristic union");

        assert_eq!(filter.zone, Some(Zone::Battlefield));
        assert!(filter.card_types.is_empty(), "{filter:#?}");
        assert!(filter.subtypes.is_empty(), "{filter:#?}");
        assert!(filter.power.is_none(), "{filter:#?}");
        assert_eq!(filter.any_of.len(), 2, "{filter:#?}");

        let creature_arm = filter
            .any_of
            .iter()
            .find(|arm| arm.card_types == [CardType::Creature])
            .expect("creature arm");
        assert_eq!(creature_arm.power, Some(Comparison::LessThanOrEqual(2)));
        let wall_arm = filter
            .any_of
            .iter()
            .find(|arm| arm.subtypes == [Subtype::Wall])
            .expect("Wall arm");
        assert!(wall_arm.power.is_none());
        assert_eq!(
            filter.description(),
            "creature with power 2 or less and/or Wall"
        );
    }

    #[test]
    fn subtype_or_colored_permanent_keeps_independent_union_arms() {
        for (text, subtype, color) in [
            (
                "an Island or blue permanent",
                Subtype::Island,
                ColorSet::BLUE,
            ),
            (
                "a Swamp or black permanent",
                Subtype::Swamp,
                ColorSet::BLACK,
            ),
        ] {
            let tokens = tokenize_line(text, 0);
            let filter = parse_object_filter_lexed(&tokens, false)
                .expect("mixed permanent selector should parse");

            assert_eq!(filter.any_of.len(), 2, "{text}: {filter:#?}");
            assert!(
                filter.any_of.iter().any(|arm| arm.subtypes == [subtype]
                    && arm.colors.is_none()
                    && arm.card_types.is_empty()),
                "{text}: {filter:#?}"
            );
            assert!(
                filter.any_of.iter().any(|arm| arm.colors == Some(color)
                    && (arm.zone == Some(crate::zone::Zone::Battlefield)
                        || filter.zone == Some(crate::zone::Zone::Battlefield))
                    && arm.subtypes.is_empty()),
                "{text}: {filter:#?}"
            );
        }
    }

    #[test]
    fn color_or_card_type_selector_is_a_disjunction_over_the_shared_noun() {
        for (text, color, card_type, noun) in [
            (
                "a black or artifact creature",
                ColorSet::BLACK,
                CardType::Artifact,
                Some(CardType::Creature),
            ),
            ("a blue or artifact spell", ColorSet::BLUE, CardType::Artifact, None),
            ("a blue or artifact card", ColorSet::BLUE, CardType::Artifact, None),
            ("red or artifact", ColorSet::RED, CardType::Artifact, None),
        ] {
            let tokens = tokenize_line(text, 0);
            let filter = parse_object_filter_lexed(&tokens, false)
                .expect("color-or-type selector should parse");

            assert!(filter.colors.is_none(), "{text}: {filter:#?}");
            assert_eq!(
                filter.card_types,
                noun.into_iter().collect::<Vec<_>>(),
                "{text}: {filter:#?}"
            );
            assert_eq!(
                filter.any_of,
                vec![
                    ObjectFilter::from(ironsmith_core::filter_model::ObjectFilterFields {
                        colors: Some(color),
                        ..ironsmith_core::filter_model::ObjectFilterFields::from(ObjectFilter::default())
                    }),
                    ObjectFilter::default().with_type(card_type),
                ],
                "{text}: {filter:#?}"
            );
        }

        // Color-or-color and type-or-type lists keep their representation.
        let filter =
            parse_object_filter_lexed(&tokenize_line("white or blue creature", 0), false).unwrap();
        assert!(filter.any_of.is_empty(), "{filter:#?}");
        assert_eq!(filter.colors, Some(ColorSet::WHITE.union(ColorSet::BLUE)));
        let filter =
            parse_object_filter_lexed(&tokenize_line("artifact or creature", 0), false).unwrap();
        assert!(filter.colors.is_none(), "{filter:#?}");
        assert_eq!(filter.card_types, [CardType::Artifact, CardType::Creature]);
    }

    #[test]
    fn ordinary_shared_terminal_type_union_is_not_claimed_as_mixed_permanents() {
        let tokens = tokenize_line("an artifact or creature permanent", 0);
        let filter = parse_object_filter_lexed(&tokens, false)
            .expect("shared-terminal type union should parse");

        assert!(filter.any_of.is_empty(), "{filter:#?}");
        assert!(filter.card_types.contains(&CardType::Artifact));
        assert!(filter.card_types.contains(&CardType::Creature));
    }

    #[test]
    fn where_x_comparison_clause_is_not_an_object_filter_union_arm() {
        let tokens = tokenize_line(
            "creature with toughness X or less, where X is the number of Shrines you control",
            0,
        );
        let filter = parse_object_filter_lexed(&tokens, false)
            .expect("dynamic toughness filter should parse");

        assert_eq!(filter.card_types, [CardType::Creature], "{filter:#?}");
        assert!(filter.controller.is_none(), "{filter:#?}");
        assert!(filter.any_of.is_empty(), "{filter:#?}");
        let Some(crate::filter::Comparison::LessThanOrEqualExpr(value)) = filter.toughness.as_ref()
        else {
            panic!("expected dynamic toughness comparison: {filter:#?}");
        };
        assert_eq!(value.unhinted(), &crate::effect::Value::X, "{filter:#?}");
    }

    #[test]
    fn parse_object_filter_lexed_parses_split_hyphenated_non_subtype_and_type() {
        let tokens = tokenize_line("Non-Elf creatures", 0);
        let filter = parse_object_filter_lexed(&tokens, false).expect("object filter should parse");

        assert_eq!(filter.card_types, vec![CardType::Creature]);
        assert_eq!(filter.excluded_subtypes, vec![Subtype::Elf]);
        assert_eq!(filter.zone, Some(Zone::Battlefield));

        let tokens = tokenize_line("non-artifact creatures", 0);
        let filter = parse_object_filter_lexed(&tokens, false).expect("object filter should parse");

        assert_eq!(filter.card_types, vec![CardType::Creature]);
        assert_eq!(filter.excluded_card_types, vec![CardType::Artifact]);
        assert_eq!(filter.zone, Some(Zone::Battlefield));
    }

    #[test]
    fn parse_object_filter_lexed_preserves_chosen_color_and_type_qualifiers() {
        let color_tokens = tokenize_line("creatures you control of the chosen color", 0);
        let color_filter =
            parse_object_filter_lexed(&color_tokens, false).expect("object filter should parse");

        assert!(color_filter.chosen_color);
        assert_eq!(color_filter.controller, Some(PlayerFilter::You));
        assert_eq!(color_filter.card_types, vec![CardType::Creature]);

        let demonstrative_color_tokens = tokenize_line("creatures of that color", 0);
        let demonstrative_color_filter =
            parse_object_filter_lexed(&demonstrative_color_tokens, false)
                .expect("demonstrative chosen-color filter should parse");
        assert!(demonstrative_color_filter.chosen_color);
        assert_eq!(
            demonstrative_color_filter.card_types,
            vec![CardType::Creature]
        );

        let type_tokens = tokenize_line("other creatures you control of the chosen type", 0);
        let type_filter =
            parse_object_filter_lexed(&type_tokens, false).expect("object filter should parse");

        assert!(type_filter.other);
        assert!(type_filter.chosen_creature_type);
        assert_eq!(type_filter.controller, Some(PlayerFilter::You));
        assert_eq!(type_filter.card_types, vec![CardType::Creature]);

        let that_type_tokens = tokenize_line("cards of that type from their graveyard", 0);
        let that_type_filter = parse_object_filter_lexed(&that_type_tokens, false)
            .expect("that-type graveyard filter should parse");

        assert!(that_type_filter.chosen_creature_type);
        assert_eq!(that_type_filter.zone, Some(Zone::Graveyard));
        assert_eq!(that_type_filter.owner, Some(PlayerFilter::IteratedPlayer));
    }

    #[test]
    fn parse_object_filter_lexed_treats_other_than_types_as_exclusions() {
        let tokens = tokenize_line("creatures other than Werewolves and Wolves", 0);

        let filter = parse_object_filter_lexed(&tokens, false).expect("object filter should parse");

        assert!(!filter.other);
        assert_eq!(filter.card_types, vec![CardType::Creature]);
        assert_eq!(
            filter.excluded_subtypes,
            vec![Subtype::Werewolf, Subtype::Wolf]
        );
    }

    #[test]
    fn parse_object_filter_lexed_preserves_power_toughness_inequality() {
        let tokens = tokenize_line(
            "target non-Elf creature whose power and toughness aren't equal",
            0,
        );

        let filter = parse_object_filter(&tokens, false).expect("object filter should parse");

        assert_eq!(
            filter.power_toughness_relation,
            Some(crate::filter::PowerToughnessRelation::NotEqual)
        );
        assert_eq!(filter.card_types, vec![CardType::Creature]);
        assert_eq!(filter.excluded_subtypes, vec![Subtype::Elf]);
    }

    #[test]
    fn public_filter_route_preserves_supertype_or_subtype_disjunction() {
        let tokens = tokenize_line(
            "up to one target legendary or Rat card from your graveyard",
            0,
        );

        let filter = parse_object_filter(&tokens, false).expect("object filter should parse");

        assert_eq!(
            filter.zone,
            Some(crate::zone::Zone::Graveyard),
            "{filter:#?}"
        );
        assert_eq!(
            filter.owner,
            Some(crate::target::PlayerFilter::You),
            "{filter:#?}"
        );
        assert_eq!(filter.any_of.len(), 2, "{filter:#?}");
        assert!(filter.any_of.iter().any(|branch| {
            branch.supertypes == [crate::types::Supertype::Legendary] && branch.subtypes.is_empty()
        }));
        assert!(
            filter.any_of.iter().any(|branch| {
                branch.subtypes == [Subtype::Rat] && branch.supertypes.is_empty()
            })
        );
        assert!(
            filter
                .any_of
                .iter()
                .all(|branch| branch.zone.is_none() && branch.owner.is_none())
        );
    }

    #[test]
    fn sacrificed_permanent_card_type_relation_is_deduplicated() {
        let tokens = tokenize_line(
            "a permanent that shares a card type with the sacrificed permanent",
            0,
        );

        let filter = parse_object_filter(&tokens, false).expect("object filter should parse");
        let matching = filter
            .tagged_constraints
            .iter()
            .filter(|constraint| {
                constraint.tag == *crate::tag::CompilerReferenceTag::Sacrificed0.bind()
                    && constraint.relation == TaggedOpbjectRelation::SharesCardType
            })
            .count();

        assert_eq!(matching, 1, "{filter:#?}");
    }

    #[test]
    fn parse_object_filter_words_treats_other_than_types_as_exclusions_without_synthetic_tokens() {
        let filter = parse_simple_object_filter_words(
            &["creatures", "other", "than", "werewolves", "and", "wolves"],
            false,
        )
        .expect("object filter should parse");

        assert!(!filter.other);
        assert_eq!(filter.card_types, vec![CardType::Creature]);
        assert_eq!(
            filter.excluded_subtypes,
            vec![Subtype::Werewolf, Subtype::Wolf]
        );
    }

    #[test]
    fn parse_object_filter_lexed_preserves_outer_controller_across_aggregate_scope() {
        let tokens = tokenize_line(
            "a creature an opponent controls with the greatest power among creatures that player controls",
            0,
        );

        let filter = parse_object_filter_lexed(&tokens, false).expect("object filter should parse");

        assert_eq!(filter.controller, Some(PlayerFilter::Opponent));
        assert_eq!(filter.card_types, vec![CardType::Creature]);
    }

    #[test]
    fn parse_object_filter_lexed_parses_permanent_or_owned_suspended_card_disjunction() {
        let tokens = tokenize_line("a permanent you control or suspended card you own", 0);

        let filter = parse_object_filter_lexed(&tokens, false).expect("object filter should parse");

        assert_eq!(filter.any_of.len(), 2, "{filter:?}");
        assert!(
            filter.any_of.iter().any(|arm| {
                arm.zone == Some(Zone::Battlefield)
                    && arm.controller == Some(PlayerFilter::You)
                    && arm.alternative_cast.is_none()
            }),
            "{filter:?}"
        );
        assert!(
            filter.any_of.iter().any(|arm| {
                arm.zone == Some(Zone::Exile)
                    && arm.owner == Some(PlayerFilter::You)
                    && arm.alternative_cast == Some(crate::filter::AlternativeCastKind::Suspend)
            }),
            "{filter:?}"
        );
    }

    #[test]
    fn parse_object_filter_lexed_parses_nonland_permanent_or_suspended_card_disjunction() {
        let tokens = tokenize_line("target nonland permanent or suspended card", 0);

        let filter = parse_object_filter_lexed(&tokens, false).expect("object filter should parse");

        assert_eq!(filter.any_of.len(), 2, "{filter:#?}");
        assert!(filter.any_of.iter().any(|arm| {
            arm.zone == Some(Zone::Battlefield)
                && arm.excluded_card_types == [CardType::Land]
                && arm.alternative_cast.is_none()
        }));
        assert!(filter.any_of.iter().any(|arm| {
            arm.zone == Some(Zone::Exile)
                && arm.alternative_cast == Some(crate::filter::AlternativeCastKind::Suspend)
                && arm.with_counter
                    == Some(crate::filter::CounterConstraint::Typed(
                        crate::object::CounterType::Time,
                    ))
        }));
    }

    #[test]
    fn compound_subtype_outranks_matching_current_source_alias_in_object_filters() {
        let target =
            parse_object_filter_lexed(&tokenize_line("target Time Lord you control", 0), false)
                .expect("typed target should parse");
        assert!(!target.source, "{target:#?}");
        assert_eq!(target.subtypes, [Subtype::TimeLord]);
        assert_eq!(target.controller, Some(PlayerFilter::You));

        let card = parse_object_filter_lexed(&tokenize_line("a Time Lord creature card", 0), false)
            .expect("typed card should parse");
        assert!(!card.source, "{card:#?}");
        assert_eq!(card.subtypes, [Subtype::TimeLord]);
        assert_eq!(card.card_types, [CardType::Creature]);
    }

    #[test]
    fn parse_object_filter_lexed_keeps_repeated_each_suspended_and_permanent_domains() {
        let tokens = tokenize_line(
            "suspended card you own and each other permanent you control with a time counter on it",
            0,
        );

        let filter = parse_object_filter_lexed(&tokens, false).expect("object filter should parse");

        assert_eq!(filter.any_of.len(), 2, "{filter:#?}");
        assert!(filter.any_of.iter().any(|arm| {
            arm.zone == Some(Zone::Exile)
                && arm.owner == Some(PlayerFilter::You)
                && arm.alternative_cast == Some(crate::filter::AlternativeCastKind::Suspend)
        }));
        assert!(filter.any_of.iter().any(|arm| {
            arm.zone == Some(Zone::Battlefield)
                && arm.controller == Some(PlayerFilter::You)
                && arm.other
                && arm.with_counter
                    == Some(crate::filter::CounterConstraint::Typed(
                        crate::object::CounterType::Time,
                    ))
        }));
    }
}

#[cfg(test)]
mod same_name_operand_tests {
    #[test]
    fn complete_name_reference_tokens_reject_internal_punctuation_in_all_readers() {
        for text in [
            "land with the same name as the exiled: card",
            "basic land cards which have the same name as the chosen: land",
            "creature with the same name as that: creature",
            "creature with the same name as this: creature",
        ] {
            let tokens = crate::lexer::lex_line(text, 0).unwrap();
            assert!(super::parse_object_filter(&tokens, false).is_err(), "{text}");
            assert!(super::parse_object_filter_lexed(&tokens, false).is_err(), "{text}");
            assert!(crate::grammar::filters::parse_object_filter_with_grammar_entrypoint_lexed(&tokens, false).is_err(), "{text}");
            assert!(crate::grammar::filters::parse_object_filter_with_grammar_entrypoint(&tokens, false).is_err(), "{text}");
        }
    }

    #[test]
    fn terminal_name_references_preserve_the_reference_domain() {
        use crate::tag::CompilerReferenceTag;
        for (text, tag) in [
            ("land with the same name as the exiled card", CompilerReferenceTag::SourceExiled),
            ("land an opponent controls with the same name as the exiled card", CompilerReferenceTag::SourceExiled),
            ("land on the battlefield with the same name as the exiled card", CompilerReferenceTag::SourceExiled),
            ("basic land cards which have the same name as the chosen land", CompilerReferenceTag::It),
            ("creature with the same name as this creature", CompilerReferenceTag::SourceObject),
        ] {
            let tokens = crate::lexer::lex_line(text, 0).unwrap();
            for filter in [
                super::parse_object_filter(&tokens, false).unwrap(),
                super::parse_object_filter_lexed(&tokens, false).unwrap(),
                crate::grammar::filters::parse_object_filter_with_grammar_entrypoint_lexed(&tokens, false).unwrap(),
            ] {
                let names: Vec<_> = filter.tagged_constraints.iter().filter(|constraint| {
                    constraint.relation == crate::target::TaggedOpbjectRelation::SameNameAsTagged
                }).collect();
                assert_eq!(names.len(), 1, "{text}: {filter:?}");
                assert_eq!(names[0].tag.as_str(), tag.as_str(), "{text}");
                assert_ne!(filter.zone, Some(crate::zone::Zone::Exile), "the reference does not move the candidate into exile");
                assert_eq!(filter.controller, text.contains("opponent").then_some(crate::target::PlayerFilter::Opponent));
            }
        }
    }

    #[test]
    fn comparison_creature_does_not_constrain_the_selected_tokens() {
        let tokens =
            crate::lexer::lex_line("tokens with the same name as that creature", 0).unwrap();
        for filter in [
            super::parse_object_filter(&tokens, false).unwrap(),
            super::parse_object_filter_lexed(&tokens, false).unwrap(),
        ] {
            assert!(filter.token);
            assert!(filter.card_types.is_empty(), "{filter:#?}");
            assert!(
                filter
                    .tagged_constraints
                    .iter()
                    .any(|constraint| constraint.relation
                        == crate::target::TaggedOpbjectRelation::SameNameAsTagged)
            );
        }
    }
}

#[cfg(test)]
mod morph_ability_filter_tests {
    use super::*;

    #[test]
    fn morph_ability_nouns_keep_real_keywords_and_source_exclusion() {
        for text in ["creature with a morph ability", "creatures with morph abilities"] {
            let tokens = crate::lexer::lex_line(text, 0).unwrap();
            let filter = parse_object_filter(&tokens, false).unwrap();
            assert_eq!(filter.static_abilities, [crate::static_abilities::StaticAbilityId::Morph]);
            assert!(filter.ability_markers.is_empty());
        }
        let tokens = crate::lexer::lex_line("creatures with morph abilities other than this creature", 0).unwrap();
        let filter = parse_object_filter(&tokens, false).unwrap();
        assert!(filter.other);
        assert_eq!(filter.static_abilities, [crate::static_abilities::StaticAbilityId::Morph]);
    }
}

#[cfg(test)]
mod indefinite_enchanted_filter_tests {
    use super::*;

    #[test]
    fn indefinite_enchanted_creature_uses_any_attached_aura() {
        let tokens = crate::lexer::lex_line("an enchanted creature", 0).unwrap();
        let filter = crate::activation_and_restrictions::trigger_subject_filters::parse_trigger_subject_filter_lexed(&tokens).unwrap().unwrap();
        assert_eq!(filter.card_types, [crate::types::CardType::Creature]);
        assert!(filter.tagged_constraints.is_empty(), "{filter:#?}");
        assert_eq!(filter.with_attached_object.clone().unwrap().subtypes, [crate::types::Subtype::Aura]);

        let tokens = crate::lexer::lex_line("enchanted creature", 0).unwrap();
        let filter = parse_object_filter_lexed(&tokens, false).unwrap();
        assert!(filter.tagged_constraints.iter().any(|constraint| constraint.tag.as_str() == "enchanted"));
    }
}

#[cfg(test)]
mod source_mana_value_comparison_tests {
    use super::*;
    #[test]
    fn strict_source_relative_mana_value_filters_preserve_card_type_and_direction() {
        for (direction, lesser) in [("less",true),("greater",false)] {
            let tokens=crate::lexer::lex_line(&format!("creature card with mana value {direction} than this creature"),0).unwrap();
            let filter=parse_object_filter_lexed(&tokens,false).unwrap();
            assert_eq!(filter.card_types,vec![crate::types::CardType::Creature]);
            let value=match filter.mana_value.as_ref().unwrap() {
                crate::filter::Comparison::LessThanExpr(value) if lesser => value,
                crate::filter::Comparison::GreaterThanExpr(value) if !lesser => value,
                other => panic!("incorrect strict comparator {other:?}"),
            };
            assert!(matches!(value.unhinted(),crate::effect::Value::ManaValueOf(source) if matches!(source.unhinted(),crate::target::ChooseSpec::Source)));
        }
    }
    #[test]
    fn arbitrary_comparison_rhs_is_not_silently_bound_to_source() {
        assert!(parse_source_mana_value_filter(&["creature","card","with","mana","value","less","than","target","artifact"],false).is_none());
    }
}

#[cfg(test)]
mod explicit_custom_identity_filter_tests {
    use super::*;
    #[test]
    fn recipient_keyword_membership_is_separate_from_granting_the_program() {
        for (relation,negative) in [("with",false),("without",true)] {
            let tokens=crate::lexer::lex_line(&format!("spell {relation} custom keyword \"moon compose\""),0).unwrap();
            let filter=parse_object_filter_lexed(&tokens,false).unwrap();
            assert_eq!(filter.stack_kind,Some(crate::filter::StackObjectKind::Spell));
            if negative {assert_eq!(filter.excluded_ability_markers,["moon compose"]);assert!(filter.ability_markers.is_empty());}
            else {assert_eq!(filter.ability_markers,["moon compose"]);assert!(filter.excluded_ability_markers.is_empty());}
        }
    }
}

pub(crate) fn parse_entry_reference_filter(tokens: &[OwnedLexToken], other: bool) -> Option<Result<ObjectFilter, CardTextError>> {
    let original=tokens;
    let (tokens,label)=crate::util::split_entry_exile_designation(tokens)?;
    let reference_tag=crate::util::entry_exiled_tag(label.as_deref(),false);
    let entry_view = crate::lexer::TokenWordView::new(tokens);
    let entry_words = entry_view.word_refs();
    if crate::util::is_entry_exiled_reference_words(&entry_words) {
        crate::word_claims::claim_tokens(tokens);
        crate::word_claims::claim_tokens(&original[tokens.len()..]);
        return Some(Ok(crate::util::entry_exiled_filter_for_tag(reference_tag)));
    }
    for relation in [
        &["that", "share", "a", "type", "with"][..],
        &["that", "share", "a", "card", "type", "with"],
        &["that", "shares", "a", "card", "type", "with"],
    ] {
        if let Some(index) = entry_words.windows(relation.len()).position(|part| part == relation)
            && index > 0
            && crate::util::is_entry_exiled_reference_words(&entry_words[index+relation.len()..])
        {
            let boundary = entry_view.token_start_indices()[index];
            let mut filter = match parse_object_filter_lexed(&tokens[..boundary], other) { Ok(filter) => filter, Err(error) => return Some(Err(error)) };
            crate::word_claims::claim_tokens(&tokens[boundary..]);
            filter.tagged_constraints.push(crate::target::TaggedObjectConstraint {
                tag: reference_tag.clone(),
                relation: TaggedOpbjectRelation::SharesCardType,
            });
            crate::word_claims::claim_tokens(&original[tokens.len()..]);
            return Some(Ok(filter));
        }
    }
    if let Some(index) = entry_words.windows(2).position(|part| part == ["exiled", "as"])
        && index > 0 && entry_words.last() == Some(&"entered")
        && crate::util::is_source_reference_words(&entry_words[index+2..entry_words.len()-1])
        && matches!(entry_words.get(index-1),Some(&"card" | &"cards"))
    {
        let boundary=entry_view.token_start_indices()[index];
        let mut filter=match parse_object_filter_lexed(&tokens[..boundary],other) {
            Ok(filter)=>filter,Err(error)=>return Some(Err(error)),
        };
        crate::word_claims::claim_tokens(&tokens[boundary..]);
        filter.zone=Some(crate::zone::Zone::Exile);
        filter.tagged_constraints.push(crate::target::TaggedObjectConstraint {
            tag:reference_tag.clone(),relation:TaggedOpbjectRelation::SameObjectId,
        });
        crate::word_claims::claim_tokens(&original[tokens.len()..]);
        return Some(Ok(filter));
    }
    None
}

#[cfg(test)]
mod entry_reference_filter_tests {
    use super::*;
    #[test]
    fn exact_entry_noun_and_type_comparison_are_independent_operands() {
        let tokens=crate::lexer::lex_line("the card exiled as this creature entered",0).unwrap();
        for filter in [parse_object_filter(&tokens,false).unwrap(),parse_object_filter_lexed(&tokens,false).unwrap()] {
            assert_eq!(filter.zone,Some(crate::zone::Zone::Exile));
            assert_eq!(filter.tagged_constraints[0].tag.as_str(),crate::util::ENTRY_EXILED_REFERENCE_TAG);
            assert_eq!(filter.tagged_constraints[0].relation,TaggedOpbjectRelation::SameObjectId);
        }
        let tokens=crate::lexer::lex_line("spells you cast that share a type with the card exiled as this permanent entered",0).unwrap();
        let filter=parse_object_filter_lexed(&tokens,false).unwrap();
        assert_ne!(filter.zone,Some(crate::zone::Zone::Exile));
        assert_eq!(filter.tagged_constraints[0].relation,TaggedOpbjectRelation::SharesCardType);
        for text in ["the card exiled as another creature entered","the card exiled as this creature attacks","a creature card exiled as this creature entered"] {
            assert!(!crate::util::is_entry_exiled_reference_words(&crate::lexer::token_word_refs(&crate::lexer::lex_line(text,0).unwrap())));
        }
    }
}

/// Event role nouns are bounded references also in filter-only positions
/// (pump subjects, counter recipients and prohibition subjects).
pub(crate) fn parse_named_action_role_filter(tokens:&[OwnedLexToken])->Option<ObjectFilter> {
    let words=crate::lexer::parser_token_word_refs(tokens);
    let tag = match words.as_slice() {
        ["the", "action", "performer"] => ironsmith_core::tag::NAMED_ACTION_PERFORMER_TAG,
        words => crate::grammar::shared_util::reference_shapes::named_action_role(words)?,
    };
    crate::word_claims::claim_tokens(tokens);
    Some(ObjectFilter::default().match_tagged(tag,TaggedOpbjectRelation::SameObjectId))
}
#[cfg(test)]
mod named_action_role_filter_tests {
    use super::*;
    #[test]
    fn event_role_nouns_keep_exact_identity_in_both_filter_front_doors() {
        for (text,tag) in [("the performer of this action","__named_action_source"),("the participants in this action","__named_action_objects")] {
            let tokens=crate::util::tokenize_line(text,0);
            for filter in [parse_object_filter(&tokens,false).unwrap(),parse_object_filter_lexed(&tokens,false).unwrap()] {
                assert!(filter.zone.is_none());assert_eq!(filter.tagged_constraints.len(),1);
                assert_eq!(filter.tagged_constraints[0].tag.as_str(),tag);
                assert_eq!(filter.tagged_constraints[0].relation,TaggedOpbjectRelation::SameObjectId);
            }
        }
    }
    #[test]
    fn first_participant_reference_is_claimed_in_a_complete_named_action_program() {
        let text="Type: Creature — Human\nPower/Toughness: 1/1\nWhenever another creature you control attacks, you may tap this creature. If this creature was tapped this way, have the first creature perform the cadence action with objects tapped this way.";
        let (result,loss)=crate::parse_loss::capture(||crate::word_claims::with_enforcement_options(true,true,||crate::compile_card_text(ironsmith_compiler_lowering::CardDefinitionBuilder::new(crate::CardId::new(),"Role witness"),text,false)));
        assert!(result.is_ok(),"{result:?}");assert!(!loss.is_lossy(),"{}",loss.reasons_text());
    }
}

/// A permanent filter ending in "that wasn't cast from <zone>" split before
/// the relative: the base tokens and the excluded cast origin. Spell subjects
/// keep their own spell-domain path.
fn split_excluded_cast_origin_suffix(
    tokens: &[OwnedLexToken],
) -> Option<(&[OwnedLexToken], crate::Zone)> {
    let zone = excluded_cast_origin_zone(tokens)?;
    let view = crate::lexer::TokenWordView::new(tokens);
    let words = view.to_word_refs();
    let clause_start = crate::word_primitives::parse_last_sequence_start(
        &words,
        &["that", "wasnt", "cast", "from"],
    )
    .or_else(|| {
        crate::word_primitives::parse_last_sequence_start(
            &words,
            &["that", "was", "not", "cast", "from"],
        )
    })?;
    if words[..clause_start]
        .iter()
        .any(|word| matches!(*word, "spell" | "spells"))
    {
        return None;
    }
    let token_end = view.map_word_to_token_start(clause_start)?;
    if token_end == 0 {
        return None;
    }
    Some((&tokens[..token_end], zone))
}
