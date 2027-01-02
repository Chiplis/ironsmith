use crate::word_primitives::WordWindows as _;
use super::grammar::effects::optional_companion_shapes::parse_shared_subject_optional_companion_shape;
use super::grammar::structure::{MetadataLineKind, split_leading_result_prefix_lexed};
use super::grammar::{line_semantic_facts, preprocess as preprocess_grammar};
use super::lexer::{TokenKind, lex_line, render_token_slice, split_lexed_sentences};
use super::parser_support::{
    looks_like_spell_resolution_followup_intro_lexed, spell_card_prefers_resolution_line_merge,
};
use ironsmith_core::card::CardBuilder;

use crate::cards::builders::{
    CardTextError, LineInfo, MetadataLine, NormalizedLine, OwnedLexToken, ParseAnnotations,
};
use crate::model::provenance::{
    ProvenanceStore, ReminderTextDecision, SourceSliceKind, SourceUnitId,
};
use crate::types::CardType;

#[path = "preprocess/reminder_actions.rs"]
mod reminder_actions;

pub(crate) fn described_vehicle_activation(source: &str, parsed: &str) -> bool {
    let expanded = reminder_actions::expand_vehicle_payment(source);
    expanded != source && expanded.eq_ignore_ascii_case(parsed)
}

#[derive(Debug, Clone)]
pub struct PreprocessedDocument {
    pub card: CardBuilder,
    pub annotations: ParseAnnotations,
    pub provenance: ProvenanceStore,
    pub cst: crate::front_end::DocumentCst,
    pub items: Vec<PreprocessedItem>,
}

#[derive(Debug, Clone)]
pub enum PreprocessedItem {
    Metadata(PreprocessedMetadataLine),
    Line(PreprocessedLine),
}

#[derive(Debug, Clone)]
pub struct PreprocessedMetadataLine {
    pub info: LineInfo,
    pub value: MetadataLine,
}

#[derive(Debug, Clone)]
pub struct PreprocessedLine {
    /// Tokens of the stripped input before normalization. The reverse
    /// coverage check uses them to detect words lost during rewrites.
    /// Share this immutable stream across speculative document rewrites.
    pub(crate) normalization_input: std::sync::Arc<[OwnedLexToken]>,
    pub(crate) expansion_origins: Vec<crate::TextSpan>,
    /// Only a bare keyword with one trailing parenthetical can use it as a definition.
    pub(crate) keyword_reminder: Option<std::sync::Arc<[OwnedLexToken]>>,
    pub info: LineInfo,
    pub tokens: Vec<OwnedLexToken>,
}

fn bytes_start_with(slice: &[u8], prefix: &[u8]) -> bool {
    if prefix.len() > slice.len() {
        return false;
    }
    for (idx, expected) in prefix.iter().enumerate() {
        if slice[idx] != *expected {
            return false;
        }
    }
    true
}

fn collapse_whitespace_runs(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut pending_space = false;
    for ch in text.chars() {
        if ch.is_whitespace() {
            pending_space = !out.is_empty();
            continue;
        }
        if pending_space {
            out.push(' ');
            pending_space = false;
        }
        out.push(ch);
    }
    out
}

/// Authored rules tokens retain original byte spans and casing, but never
/// expose reminder text to downstream semantic parsers. Raw text and CST
/// provenance remain available separately for presentation and diagnostics.
fn authored_rules_tokens(tokens: &[OwnedLexToken]) -> Vec<OwnedLexToken> {
    match preprocess_grammar::parse_parenthetical_line_surface_tokens(tokens) {
        Some(preprocess_grammar::ParentheticalLineSurface::FullyWrapped) => {
            // Preserve standalone activation tokens until the document owner
            // can distinguish functional text from a typed CR 305.6 reminder.
            // A reminder is never lowered as a printed ability.
            crate::util::strip_parenthetical_tokens(&tokens[1..tokens.len() - 1])
        }
        Some(preprocess_grammar::ParentheticalLineSurface::PreserveEnchantmentNotCreature) => {
            // This parenthetical is a functional type-changing instruction.
            let mut kept = Vec::new();
            let mut depth = 0usize;
            let mut start = 0usize;
            for (index, token) in tokens.iter().enumerate() {
                match token.kind {
                    TokenKind::LParen => {
                        if depth == 0 {
                            start = index + 1;
                        }
                        depth += 1;
                    }
                    TokenKind::RParen => {
                        depth = depth.saturating_sub(1);
                        if depth == 0 {
                            let body = &tokens[start..index];
                            let words = crate::lexer::parser_token_word_refs(body);
                            if words == ["it's", "not", "a", "creature"]
                                || words == ["its", "not", "a", "creature"]
                            {
                                kept.extend_from_slice(body);
                            }
                        }
                    }
                    _ if depth == 0 => kept.push(token.clone()),
                    _ => {}
                }
            }
            kept
        }
        None => crate::util::strip_parenthetical_tokens(tokens),
    }
}

fn keyword_definition_reminder<'a>(
    authored: &'a [OwnedLexToken],
    header: &[OwnedLexToken],
) -> Option<&'a [OwnedLexToken]> {
    if header.is_empty() || header.len() > 8 {
        return None;
    }
    let [open, body @ .., close] = authored.get(header.len()..)? else {
        return None;
    };
    if open.kind != TokenKind::LParen
        || close.kind != TokenKind::RParen
        || &authored[..header.len()] != header
    {
        return None;
    }
    let name_len = header
        .iter()
        .take_while(|t| t.kind == TokenKind::Word)
        .count();
    ((1..=4).contains(&name_len)
        && header[name_len..]
            .iter()
            .all(|t| t.kind == TokenKind::ManaGroup)
        && body.iter().any(|t| t.kind == TokenKind::Word)
        && !body
            .iter()
            .any(|t| matches!(t.kind, TokenKind::LParen | TokenKind::RParen)))
    .then_some(body)
}

fn record_authored_reminder_facts(
    facts: &mut crate::model::facts::LineSemanticFacts,
    tokens: &[OwnedLexToken],
) {
    use crate::grammar::keyword_dispatch::{
        KeywordSpecialFormShape, parse_keyword_special_form_shape_tokens,
    };
    facts.intrinsic_basic_land_mana_reminder =
        preprocess_grammar::parse_intrinsic_basic_land_mana_reminder_tokens(tokens);
    if tokens
        .first()
        .is_some_and(|head| head.parser_text() == "sneak")
    {
        facts.supported_sneak_form = matches!(
            parse_keyword_special_form_shape_tokens(tokens),
            Some(KeywordSpecialFormShape::SpellSneak | KeywordSpecialFormShape::PermanentSneak)
        );
    }
    facts.station_creature_threshold =
        crate::grammar::line_families::parse_station_keyword_line(tokens, tokens)
            .and_then(|station| station.creature_threshold);
}

/// "Create a Black Lotus token. (It's a {0} artifact with "...")": a named
/// token whose only definition is the reminder that follows its creation.
/// The reminder states the token's characteristics (CR 111.4: name, mana
/// cost, color, types, P/T and abilities), so it is functional rules text
/// rather than an explanation of a predefined token. It is read as the
/// ordinary named-token description "a {0} artifact token named Black Lotus
/// with ...". A name the token grammar already defines (Food, Treasure, ...)
/// keeps its reminder as reminder text.
fn rewrite_named_token_definition_reminder(line: &str, tokens: &[OwnedLexToken]) -> Option<String> {
    use crate::token_primitives::top_level_token_indices;
    let open = top_level_token_indices(tokens, |t| t.kind == TokenKind::LParen).next()?;
    let (period, prefix) = tokens[..open].split_last()?;
    if period.kind != TokenKind::Period {
        return None;
    }
    let create = prefix.iter().rposition(|t| t.parser_text() == "create")?;
    let [count, name @ .., token] = &prefix[create + 1..] else {
        return None;
    };
    let plural = match token.parser_text() {
        "token" => false,
        "tokens" => true,
        _ => return None,
    };
    if count.as_word().is_none()
        || !name.first()?.slice.starts_with(char::is_uppercase)
        || !name.iter().all(|t| {
            t.slice.starts_with(char::is_uppercase)
                || matches!(
                    t.slice.as_str(),
                    "of" | "the" | "and" | "a" | "an" | "in" | "on" | "to" | "from"
                )
        })
    {
        return None;
    }
    let tail = &tokens[open + 1..];
    let close = top_level_token_indices(tail, |t| t.kind == TokenKind::RParen).next()?;
    let body = &tail[..close];
    let body = match body {
        [they, rest @ ..] if plural && they.is_word("they're") => rest,
        [it, article, rest @ ..]
            if !plural && it.is_word("it's") && article.is_any_word(&["a", "an"]) =>
        {
            rest
        }
        _ => return None,
    };
    let body = match body {
        [head @ .., last] if last.is_period() => head,
        _ => body,
    };
    let with = top_level_token_indices(body, |t| t.is_word("with")).next().unwrap_or(body.len());
    let (characteristics, abilities) = body.split_at(with);
    let last = characteristics.last()?;
    if crate::grammar::token_definitions::parse_token_definition_shape_tokens(&prefix[create + 2..])
        .is_some()
    {
        return None;
    }
    let mut description =
        collapse_whitespace_runs(&line[characteristics.first()?.span.start..last.span.end])
            .replace('’', "'");
    if plural && last.is_any_word(&["creatures", "artifacts", "enchantments", "lands"]) {
        // Each of the described tokens is singular.
        description.truncate(description.len() - last.slice.len());
        description.push_str(last.parser_text().strip_suffix('s')?);
    }
    let name = render_token_slice(name);
    let mut rewritten = format!(
        "{} {description} {} named {name}",
        &line[..count.span.end],
        token.slice
    );
    if let [first, ..] = abilities {
        rewritten.push(' ');
        rewritten.push_str(&line[first.span.start..body.last()?.span.end].replace('’', "'"));
    }
    if !rewritten.ends_with(['"', '”']) {
        rewritten.push('.');
    }
    let after = line[tail[close].span.end..].trim();
    if !after.is_empty() {
        rewritten.push(' ');
        rewritten.push_str(after);
    }
    Some(rewritten)
}

pub(super) fn strip_parenthetical_segments(line: &str) -> String {
    strip_parenthetical_segments_with_tokens(line, &stage_tokens(line).unwrap_or_default())
}

fn strip_parenthetical_segments_with_tokens(line: &str, tokens: &[OwnedLexToken]) -> String {
    if let Some(rewritten) = rewrite_named_token_definition_reminder(line.trim(), tokens) {
        return strip_parenthetical_segments(&rewritten);
    }
    let surface = preprocess_grammar::parse_parenthetical_line_surface_tokens(tokens);
    match surface {
        Some(preprocess_grammar::ParentheticalLineSurface::FullyWrapped) => {
            return line.to_string();
        }
        Some(preprocess_grammar::ParentheticalLineSurface::PreserveEnchantmentNotCreature) => {
            return line
                .replace("(It's not a creature.)", "It's not a creature.")
                .replace("(It's not a creature)", "It's not a creature")
                .replace("(it's not a creature.)", "it's not a creature.")
                .replace("(it's not a creature)", "it's not a creature")
                .replace("(Its not a creature.)", "Its not a creature.")
                .replace("(Its not a creature)", "Its not a creature")
                .replace("(its not a creature.)", "its not a creature.")
                .replace("(its not a creature)", "its not a creature");
        }
        None => {}
    }

    let mut out = String::with_capacity(line.len());
    let mut depth = 0u32;

    for ch in line.chars() {
        match ch {
            '(' => depth = depth.saturating_add(1),
            ')' => depth = depth.saturating_sub(1),
            _ if depth == 0 => out.push(ch),
            _ => {}
        }
    }

    collapse_whitespace_runs(out.as_str())
}

/// For the whole-line word audit: each character of the stripped rules text
/// a line's normalization starts from (its `NormalizedLine::original`) mapped
/// to its character index in the authored line `raw_line.trim()`, whose
/// offsets the authored tokens carry. It replays the strips normalization
/// applies before the name rewrite (parentheticals and whitespace runs, the
/// "round down each time" sentence, a definition header, the edge trim) and
/// answers `None` when the replay does not reproduce `stripped_original`
/// (for example a merged two-line statement), so a caller keeps the
/// stripped offsets rather than guessing.
pub(crate) fn stripped_line_authored_char_map(
    raw_line: &str,
    stripped_original: &str,
) -> Option<Vec<usize>> {
    let text_of = |chars: &[(char, usize)]| chars.iter().map(|(ch, _)| *ch).collect::<String>();
    let raw: Vec<(char, usize)> = raw_line.chars().enumerate().map(|(i, ch)| (ch, i)).collect();

    // Parentheticals and whitespace runs (`strip_parenthetical_segments`).
    let expected = strip_parenthetical_segments(raw_line);
    let mut outside = Vec::with_capacity(raw.len());
    let mut depth = 0u32;
    for &(ch, idx) in &raw {
        match ch {
            '(' => depth = depth.saturating_add(1),
            ')' => depth = depth.saturating_sub(1),
            _ if depth == 0 => outside.push((ch, idx)),
            _ => {}
        }
    }
    let mut collapsed: Vec<(char, usize)> = Vec::with_capacity(outside.len());
    let mut pending_space = None;
    for (ch, idx) in outside {
        if ch.is_whitespace() {
            if !collapsed.is_empty() {
                pending_space = Some(idx);
            }
            continue;
        }
        if let Some(space) = pending_space.take() {
            collapsed.push((' ', space));
        }
        collapsed.push((ch, idx));
    }
    let mut chars = if text_of(&collapsed) == expected {
        collapsed
    } else {
        // The surfaces kept whole, or with only their parentheses removed.
        let mut kept = Vec::with_capacity(raw.len());
        let mut source = raw.iter();
        for ch in expected.chars() {
            loop {
                let &(raw_ch, idx) = source.next()?;
                if raw_ch == ch {
                    kept.push((ch, idx));
                    break;
                }
                if raw_ch != '(' && raw_ch != ')' {
                    return None;
                }
            }
        }
        kept
    };

    // "Round down each time." (`strip_rounding_instruction_sentence`).
    const ROUNDING_SENTENCE: &str = "round down each time.";
    let text = text_of(&chars);
    if let Some(start) = text.to_ascii_lowercase().find(ROUNDING_SENTENCE) {
        let start_char = text[..start].chars().count();
        let end_char = start_char + ROUNDING_SENTENCE.chars().count();
        let mut prefix = chars[..start_char].to_vec();
        while prefix.last().is_some_and(|(ch, _)| ch.is_whitespace()) {
            prefix.pop();
        }
        let mut rest = &chars[end_char.min(chars.len())..];
        while rest.first().is_some_and(|(ch, _)| ch.is_whitespace()) {
            rest = &rest[1..];
        }
        if let Some(&(_, first_rest)) = rest.first() {
            prefix.push((' ', first_rest.saturating_sub(1)));
            prefix.extend_from_slice(rest);
        }
        chars = prefix;
    }

    // A definition header ("To forage, ..."), kept as a suffix of its input.
    let text = text_of(&chars);
    let headless = reminder_actions::strip_definition_header(&text);
    if headless != text {
        if !text.ends_with(headless.as_str()) {
            return None;
        }
        let dropped = text.chars().count() - headless.chars().count();
        chars = chars.split_off(dropped);
    }

    // The edge trim `normalize_line_for_parse` applies.
    while chars.first().is_some_and(|(ch, _)| ch.is_whitespace()) {
        chars.remove(0);
    }
    while chars.last().is_some_and(|(ch, _)| ch.is_whitespace()) {
        chars.pop();
    }
    if text_of(&chars) != stripped_original {
        return None;
    }
    // Authored tokens lex `raw_line.trim()`.
    let lead = raw_line.chars().take_while(|ch| ch.is_whitespace()).count();
    chars
        .into_iter()
        .map(|(_, idx)| idx.checked_sub(lead))
        .collect()
}

/// The tokens of one stage of the line pipeline. The document phase rewrites
/// text, and each rewritten text is tokenized once for the probes that read
/// it; `None` when the text is not rules text the lexer accepts.
fn stage_tokens(text: &str) -> Option<Vec<OwnedLexToken>> {
    crate::util::lex_fragment(text.trim(), 0)
}

/// The tokens of `tokens` that fall inside `range` of their text.
fn tokens_within(tokens: &[OwnedLexToken], range: std::ops::Range<usize>) -> &[OwnedLexToken] {
    let start = tokens.partition_point(|token| token.span.start < range.start);
    let end = tokens.partition_point(|token| token.span.end <= range.end);
    tokens.get(start..end.max(start)).unwrap_or_default()
}

/// Rules nouns that can also be source names. Both alias passes see
/// lowercase words and must preserve the same determiner contexts.
pub(crate) fn determined_rules_noun(noun: &[u8], previous: &[u8]) -> bool {
    match noun {
        // "a permanent of their choice"
        b"choice" => matches!(previous, b"their" | b"your" | b"its"),
        // "until end of turn" or "this turn"
        b"turn" => matches!(
            previous,
            b"of" | b"this" | b"that" | b"each" | b"next" | b"your" | b"their"
                | b"extra" | b"same" | b"whose" | b"a" | b"an" | b"its" | b"his" | b"her"
        ),
        _ => false,
    }
}

/// A name the document phase turns into a self reference wherever a line
/// mentions it: the lowercased text that is matched and the tokens the
/// keyword guards read. Card metadata, tokenized once per card; a name the
/// lexer rejects keeps its text and has no tokens.
struct SelfReferenceName {
    text: String,
    tokens: Option<Vec<OwnedLexToken>>,
}

/// Record the authored card name on each "this" token that stands for one
/// whole occurrence of it, so presentation text kept from the parse stream
/// (an emblem's rules text) can name the card as printed.
fn mark_self_reference_surfaces(
    tokens: &mut [OwnedLexToken],
    normalized: &NormalizedLine,
    names: [&SelfReferenceName; 2],
) {
    let original = normalized.original.to_ascii_lowercase();
    let occurrences: Vec<(usize, usize)> = names
        .iter()
        .filter(|name| !name.text.is_empty())
        .flat_map(|name| {
            original
                .match_indices(name.text.as_str())
                .map(|(at, text)| (at, at + text.len()))
        })
        .collect();
    if occurrences.is_empty() {
        return;
    }
    let sources: Vec<Option<(usize, usize)>> = tokens
        .iter()
        .map(|token| {
            if token.kind != TokenKind::Word || token.parser_text() != "this" {
                return None;
            }
            let source = crate::util::map_span_to_original(
                token.span,
                &normalized.normalized,
                &normalized.original,
                &normalized.char_map,
            );
            let range = (source.start, source.end);
            occurrences.contains(&range).then_some(range)
        })
        .collect();
    for (index, token) in tokens.iter_mut().enumerate() {
        let Some(range) = sources[index] else {
            continue;
        };
        // A typed replacement ("this creature") spreads one name over
        // several tokens; only a single-token replacement names it.
        if sources.iter().filter(|other| **other == Some(range)).count() != 1 {
            continue;
        }
        if let Some(authored) = normalized.original.get(range.0..range.1) {
            token.set_self_reference_surface(authored);
        }
    }
}

impl SelfReferenceName {
    fn new(text: String) -> Self {
        let tokens = stage_tokens(text.as_str());
        Self { text, tokens }
    }

    fn tokens(&self) -> &[OwnedLexToken] {
        self.tokens.as_deref().unwrap_or_default()
    }

    fn lexable(&self) -> bool {
        self.tokens.is_some()
    }
}

#[cfg(test)]
fn split_parse_line_variants_text(line: &str) -> Vec<String> {
    split_parse_line_variants(line, &stage_tokens(line).unwrap_or_default())
}

/// "This creature has trample as long as you control a Beast, haste as long
/// as you control a Goblin, ..., and "{B}: Regenerate this creature" as long
/// as you control a Zombie." (Tribal Golem): each conditional grant in the
/// list is its own static ability sharing the subject.
fn split_conditional_grant_list(line: &str) -> Option<Vec<String>> {
    const CONDITION: &str = " as long as you control a";
    let has_index = line.find(" has ")?;
    let subject = &line[..has_index];
    if subject.contains(',') || subject.contains('"') {
        return None;
    }
    let rest = line[has_index + " has ".len()..]
        .trim_end()
        .trim_end_matches('.');
    // Split on top-level commas only (never inside a quoted ability).
    let mut segments = Vec::new();
    let mut in_quote = false;
    let mut start = 0usize;
    for (index, ch) in rest.char_indices() {
        match ch {
            '"' | '\u{201C}' | '\u{201D}' => in_quote = !in_quote,
            ',' if !in_quote => {
                segments.push(rest[start..index].trim());
                start = index + 1;
            }
            _ => {}
        }
    }
    segments.push(rest[start..].trim());
    if segments.len() < 3 {
        return None;
    }
    let segments = segments
        .into_iter()
        .map(|segment| segment.strip_prefix("and ").unwrap_or(segment).trim())
        .collect::<Vec<_>>();
    if !segments.iter().all(|segment| {
        segment.contains(CONDITION)
            && !segment.starts_with(CONDITION.trim_start())
            && segment.matches(CONDITION).count() == 1
    }) {
        return None;
    }
    Some(
        segments
            .into_iter()
            .map(|segment| {
                // A quoted ability reads its condition first so the
                // condition is not absorbed into the quoted text.
                let split = segment.find(CONDITION).unwrap_or(segment.len());
                let (granted, condition) = segment.split_at(split);
                let granted = granted.trim();
                if granted.starts_with(['"', '\u{201C}']) {
                    let mut chars = subject.chars();
                    let subject = chars
                        .next()
                        .map(|first| first.to_lowercase().chain(chars).collect::<String>())
                        .unwrap_or_default();
                    let condition = condition.trim_start();
                    let condition = condition.strip_prefix("as").unwrap_or(condition);
                    let granted = match granted.strip_suffix(['"', '\u{201D}']) {
                        Some(inner) if !inner.ends_with('.') => format!("{inner}.\""),
                        _ => granted.to_string(),
                    };
                    format!("As{condition}, {subject} has {granted}")
                } else {
                    format!("{subject} has {segment}.")
                }
            })
            .collect(),
    )
}

/// "This creature escapes with "<ability>"" (Skyway Robber): an escaped
/// permanent has the quoted ability for as long as it remains on the
/// battlefield (CR 702.138c). Read it as a self grant gated on the permanent
/// having escaped; the renderer restores the "escapes with" surface.
fn rewrite_escapes_with_quoted_ability_line(line: &str) -> Option<String> {
    let (subject, rest) = line.split_once(" escapes with ")?;
    let rest = rest.trim();
    if !rest.starts_with(['"', '\u{201C}']) || !rest.ends_with(['"', '\u{201D}']) {
        return None;
    }
    let subject = subject.trim();
    if subject.is_empty() || subject.contains(['.', ',', '"', '\u{201C}', '\u{201D}']) {
        return None;
    }
    let lowered = subject.to_ascii_lowercase();
    let subject = if lowered.starts_with("this ") && lowered.split_whitespace().count() == 2 {
        lowered
    } else {
        "it".to_string()
    };
    Some(format!("As long as {subject} escaped, it has {rest}"))
}

/// "This creature escapes with two +1/+1 counters on it. When it enters this
/// way, ..." (Pharika's Spawn), read on the authored text so it does not
/// depend on the staged tokens: the escape entry replacement, then an ETB
/// trigger whose intervening condition is that the permanent escaped.
fn split_escapes_with_enters_this_way_line(line: &str) -> Option<Vec<String>> {
    const WHEN: &str = ". when it enters this way, ";
    let lower = line.to_ascii_lowercase();
    if lower.len() != line.len() {
        return None;
    }
    let escapes = lower.find(" escapes with ")?;
    let when = lower.find(WHEN)?;
    if when < escapes {
        return None;
    }
    let subject = line[..escapes].trim();
    if subject.is_empty() || subject.contains(['.', ',', '"']) {
        return None;
    }
    let first = line[..when].trim();
    let rest = line[when + WHEN.len()..].trim();
    if rest.is_empty() {
        return None;
    }
    Some(vec![
        format!("{first}."),
        format!("When {subject} enters, if it escaped, {rest}"),
    ])
}

fn split_alternative_price_paid_label_rider(line: &str) -> Option<Vec<String>> {
    const PRICE_END: &str = " rather than pay this spell's mana cost. ";
    let lower = line.to_ascii_lowercase();
    if lower.len() != line.len() || !lower.starts_with("you may pay ") {
        return None;
    }
    let end = lower.find(PRICE_END)?;
    let rest = &line[end + PRICE_END.len()..];
    let rest_lower = rest.to_ascii_lowercase();
    let label = rest_lower.strip_prefix("if its ")?.split_once(" cost was paid, ")?.0;
    if label.is_empty() || label.contains(' ') || line[..end].contains('.') {
        return None;
    }
    Some(vec![format!("{}.", line[..end + PRICE_END.len() - 2].trim()), rest.trim().to_string()])
}

/// "You may <payment> as an additional cost to cast this spell." is the
/// postposed wording of "As an additional cost to cast this spell, you may
/// <payment>." (an optional additional cost, CR 601.2b). A following "It
/// costs {1} less ..." names this spell.
fn front_postposed_optional_additional_cost(line: &str) -> Option<String> {
    const TAIL: &str = " as an additional cost to cast this spell.";
    let rest = line.strip_prefix("You may ")?;
    let at = rest.find(TAIL)?;
    let payment = &rest[..at];
    if payment.is_empty() || payment.contains(". ") {
        return None;
    }
    let follow = &rest[at + TAIL.len()..];
    let follow = follow
        .strip_prefix(" It costs ")
        .map_or_else(|| follow.to_string(), |tail| format!(" This spell costs {tail}"));
    Some(format!("As an additional cost to cast this spell, you may {payment}.{follow}"))
}

fn split_parse_line_variants(line: &str, line_tokens: &[OwnedLexToken]) -> Vec<String> {
    if let Some(rewritten) = front_postposed_optional_additional_cost(line) {
        let tokens = stage_tokens(&rewritten).unwrap_or_default();
        return split_parse_line_variants(&rewritten, &tokens);
    }
    // Independently parsed payment + modifier clauses share a reference scope.
    // Splitting them here would discard that link before semantic recognition.
    let (program, _) = crate::word_claims::speculative(||
        crate::semantic_line_parsing::parse_optional_payment_modifier_program(line_tokens));
    if matches!(program, Ok(Some(_))) { return vec![line.to_owned()]; }
    // An optional casting payment and its cast-trigger consequence retain
    // one scope for permanent and nonpermanent spells alike. This recognizes
    // only the existing structural envelope; semantic cost/effect readers
    // still validate each clause independently later.
    let (payment_trigger, _) = crate::word_claims::speculative(||
        crate::grammar::keyword_special_lines::parse_optional_cost_with_cast_trigger_tokens(line_tokens));
    if payment_trigger.is_some() { return vec![line.to_owned()]; }
    let prose = line.to_ascii_lowercase();
    if (prose.starts_with("as an additional cost to cast this spell, you may ")
        && prose.contains("any number of times."))
        || (prose.starts_with("you may pay an additional ") && prose.contains("as you cast this spell. if you do, when ")) {
        return vec![line.to_owned()];
    }
    // Keep recognized complete programs intact; their later sentences define
    // the same action, rather than independent abilities.
    if crate::effect_sentences::parse_described_effect_bundle(line_tokens).ok().flatten().is_some()
        || crate::grammar::shared_util::alternative_cost_lines::described_spell_text_substitution(line_tokens).is_some() {
        return vec![line.to_owned()];
    }
    if prose.starts_with("as an additional cost to cast this spell, you may choose an opponent.")
        && prose.contains("if this is a permanent,")
        && prose.contains("if this is an instant or sorcery spell,") {
        return vec![line.to_owned()];
    }
    if let Some(rewritten) = rewrite_escapes_with_quoted_ability_line(line) {
        return vec![rewritten];
    }
    if let Some(lines) = split_escapes_with_enters_this_way_line(line) {
        return lines;
    }
    // "You may pay {C} rather than pay this spell's mana cost. If its <label>
    // cost was paid, <instructions>" (custom Showcase): the alternative
    // price is a casting permission; the paid-label sentence is the spell's
    // own resolution rider, exactly as when it is printed on its own line.
    if let Some(lines) = split_alternative_price_paid_label_rider(line) {
        return lines;
    }
    // Separate the static tapped-entry ability from a following entry program.
    // Its pronoun names the same source, so retain the first sentence's subject.
    if let Some(period) = line_tokens.iter().position(|token| token.kind == TokenKind::Period) {
        let first = &line_tokens[..period];
        let second = &line_tokens[period + 1..];
        if matches!(
            crate::grammar::activated_lines::parse_enters_tapped_line_shape(first),
            crate::grammar::activated_lines::EntersTappedLineShape::EntersTapped
        ) && second.first().is_some_and(|token| token.is_word("as"))
            && second.get(1).is_some_and(|token| token.is_word("it"))
            && second.get(2).is_some_and(|token| token.is_word("enters"))
            && let Some(enters) = first.iter().position(|token| token.matches_word("enters"))
        {
            return vec![
                format!("{}.", render_token_slice(first)),
                format!("As {} {}", render_token_slice(&first[..enters]), render_token_slice(&second[2..])),
            ];
        }
    }
    // "This creature escapes with two +1/+1 counters on it. When it enters
    // this way, ..." (Pharika's Spawn): the escape entry replacement and an
    // ETB trigger whose intervening condition is that it escaped.
    if let Some(period) = line_tokens.iter().position(|token| token.kind == TokenKind::Period) {
        let first = &line_tokens[..period];
        let second = &line_tokens[period + 1..];
        let second_words = crate::lexer::token_word_refs(second);
        if let Some(escapes) = first.iter().position(|token| token.matches_word("escapes"))
            && escapes > 0
            && first.get(escapes + 1).is_some_and(|token| token.is_word("with"))
            && second_words.starts_with(&["when", "it", "enters", "this", "way"])
            && let Some(comma) = second.iter().position(|token| token.kind == TokenKind::Comma)
        {
            let subject = render_token_slice(&first[..escapes]);
            let rest = render_token_slice(&second[comma + 1..]);
            return vec![
                format!("{}.", render_token_slice(first)),
                format!("When {} enters, if it escaped, {}", subject.trim(), rest.trim()),
            ];
        }
    }
    if let Some(lines) = split_conditional_grant_list(line) {
        return lines;
    }
    if let Some(split) = preprocess_grammar::parse_line_variant_split_tokens(line_tokens) {
        let first = line.get(..split.first_end).unwrap_or_default().trim();
        let second = line.get(split.second_start..).unwrap_or_default().trim();
        let first_tokens = tokens_within(line_tokens, 0..split.first_end);
        let second_tokens = crate::util::strip_parenthetical_tokens(tokens_within(
            line_tokens,
            split.second_start..line.len(),
        ));
        let is_flashback_scoped_cost_adjustment = split.kind
            == preprocess_grammar::LineVariantSplitKind::CostAdjustmentFollowup
            && preprocess_grammar::is_flashback_scoped_cost_adjustment_tokens(
                first_tokens,
                &second_tokens,
            );
        // "sacrifice this creature unless you pay {10}. This cost is reduced
        // by {2} for each ..." (Draco) and "Disguise {5}{R}. This cost is
        // reduced by {1} for each ..." (Fugitive Codebreaker): the reduction
        // modifies the cost printed in the first sentence, not this spell's
        // casting cost, so the sentences stay one line.
        let second_words = crate::lexer::TokenWordView::new(&second_tokens).word_refs();
        let first_words = crate::lexer::TokenWordView::new(first_tokens).word_refs();
        if split.kind == preprocess_grammar::LineVariantSplitKind::CostAdjustmentFollowup
            && second_words.starts_with(&["this", "cost", "is", "reduced", "by"])
            && (first_words.word_windows(2).any(|window| window == ["unless", "you"])
                // "... rather than paying its mana cost. This cost is reduced
                // by {3} if ...": the reduction modifies that alternative
                // price, not this spell's ordinary casting cost.
                || first_words
                    .word_windows(5)
                    .any(|window| window == ["rather", "than", "paying", "its", "mana"])
                || first_words
                    .first()
                    .is_some_and(|word| matches!(*word, "disguise" | "morph" | "megamorph")))
        {
            return vec![line.to_string()];
        }
        if is_flashback_scoped_cost_adjustment {
            // The flashback parser binds "this way" to the alternative cast.
            // Splitting these sentences first silently broadens the reduction
            // to normal casting as well.
            return vec![line.to_string()];
        }
        if split.kind == preprocess_grammar::LineVariantSplitKind::ManaSpendFollowup
            && preprocess_grammar::is_mana_spend_bonus_followup_tokens(&second_tokens)
        {
            return vec![line.to_string()];
        }
        if let Some(restriction_start) = split.trailing_restriction_start
            && split.kind == preprocess_grammar::LineVariantSplitKind::CostAdjustmentFollowup
            && restriction_start > split.second_start
        {
            let cost = line
                .get(split.second_start..restriction_start)
                .unwrap_or_default()
                .trim();
            let restriction = line.get(restriction_start..).unwrap_or_default().trim();
            if !first.is_empty() && !cost.is_empty() && !restriction.is_empty() {
                return vec![format!("{first} {restriction}"), cost.to_string()];
            }
        }
        if !first.is_empty() && !second.is_empty() {
            return vec![first.to_string(), second.to_string()];
        }
    }

    vec![line.to_string()]
}

fn parse_metadata_line(line: &str) -> Result<Option<MetadataLine>, CardTextError> {
    let Some(surface) = preprocess_grammar::parse_metadata_surface_with(line, stage_tokens) else {
        return Ok(None);
    };

    let metadata = match surface.kind {
        MetadataLineKind::ManaCost => MetadataLine::ManaCost(surface.value),
        MetadataLineKind::TypeLine => MetadataLine::TypeLine(surface.value),
        MetadataLineKind::ColorIndicator => MetadataLine::ColorIndicator(surface.value),
        MetadataLineKind::FirstPrintedSet => MetadataLine::FirstPrintedSet(surface.value),
        MetadataLineKind::AttractionLights => MetadataLine::AttractionLights(surface.value),
        MetadataLineKind::PowerToughness => MetadataLine::PowerToughness(surface.value),
        MetadataLineKind::Loyalty => MetadataLine::Loyalty(surface.value),
        MetadataLineKind::Defense => MetadataLine::Defense(surface.value),
    };

    Ok(Some(metadata))
}

fn materialize_structural_metadata(value: &crate::front_end::MetadataLine) -> MetadataLine {
    match value {
        crate::front_end::MetadataLine::ManaCost(value) => MetadataLine::ManaCost(value.clone()),
        crate::front_end::MetadataLine::TypeLine(value) => MetadataLine::TypeLine(value.clone()),
        crate::front_end::MetadataLine::ColorIndicator(value) => {
            MetadataLine::ColorIndicator(value.clone())
        }
        crate::front_end::MetadataLine::FirstPrintedSet(value) => {
            MetadataLine::FirstPrintedSet(value.clone())
        }
        crate::front_end::MetadataLine::AttractionLights(value) => {
            MetadataLine::AttractionLights(value.clone())
        }
        crate::front_end::MetadataLine::PowerToughness(value) => {
            MetadataLine::PowerToughness(value.clone())
        }
        crate::front_end::MetadataLine::Loyalty(value) => MetadataLine::Loyalty(value.clone()),
        crate::front_end::MetadataLine::Defense(value) => MetadataLine::Defense(value.clone()),
    }
}

fn replace_names_with_map(
    line: &str,
    line_tokens: &[OwnedLexToken],
    full_name: &SelfReferenceName,
    short_name: &SelfReferenceName,
    preserve_source_surfaces: bool,
    typed_subject: &str,
    base_char_offset: usize,
) -> (String, Vec<usize>) {
    fn has_word_boundaries_at(bytes: &[u8], idx: usize, len: usize) -> bool {
        // A byte at or above 0x80 belongs to a multibyte letter: "omer" inside
        // "Éomer" is not a word of its own.
        let is_word = |b: u8| b.is_ascii_alphanumeric() || b >= 0x80;
        let start_ok = if idx == 0 {
            true
        } else {
            !is_word(bytes[idx - 1])
        };
        let end = idx + len;
        let end_ok = if end >= bytes.len() {
            true
        } else {
            !is_word(bytes[end])
        };
        start_ok && end_ok
    }

    fn is_single_word_keyword_verb(name: &SelfReferenceName) -> bool {
        preprocess_grammar::parse_single_keyword_verb_tokens(name.tokens()).is_some()
    }

    fn starts_with_typed_keyword_action_statement(tokens: &[OwnedLexToken]) -> bool {
        let Some(statement) = split_lexed_sentences(tokens).into_iter().next() else {
            return false;
        };
        super::grammar::effects::clause_pattern_shapes::parse_keyword_mechanic_tokens(statement)
            .is_some()
    }

    fn is_keyword_ability_name(name: &SelfReferenceName) -> bool {
        preprocess_grammar::parse_keyword_ability_name_tokens(name.tokens()).is_some()
    }

    /// A keyword-marker line ("Space sculptor" on Space Beleren, before its
    /// reminder text) names the keyword, not the card, even when the card's
    /// short name opens it.
    fn is_keyword_marker_line(tokens: &[OwnedLexToken]) -> bool {
        let end = tokens
            .iter()
            .position(|token| token.kind == TokenKind::LParen)
            .unwrap_or(tokens.len());
        crate::grammar::sentence_markers::parse_keyword_marker_tokens(&tokens[..end]).is_some()
    }

    /// "The flashback cost is equal to its mana cost." on a card named
    /// Flashback: the keyword's cost, not a self-reference.
    fn followed_by_cost_word(bytes: &[u8], mut idx: usize) -> bool {
        while idx < bytes.len() && !bytes[idx].is_ascii_alphanumeric() {
            idx += 1;
        }
        let start = idx;
        while idx < bytes.len() && bytes[idx].is_ascii_alphanumeric() {
            idx += 1;
        }
        matches!(&bytes[start..idx], b"cost" | b"costs")
    }

    fn preceded_by_named_keyword(bytes: &[u8], candidate: usize) -> bool {
        let mut idx = candidate;
        while idx > 0 && !bytes[idx - 1].is_ascii_alphanumeric() {
            idx -= 1;
        }
        let end = idx;
        while idx > 0 && bytes[idx - 1].is_ascii_alphanumeric() {
            idx -= 1;
        }
        if idx < end && &bytes[idx..end] == b"named" {
            return true;
        }
        within_named_serial_list(bytes, candidate)
    }

    /// "Equipment named Sword of Kaldra, Shield of Kaldra, and Helm of
    /// Kaldra": a later entry of a comma list of names is still a name, not a
    /// self-reference.
    fn within_named_serial_list(bytes: &[u8], candidate: usize) -> bool {
        let mut cursor = candidate;
        while cursor > 0 && bytes[cursor - 1].is_ascii_whitespace() {
            cursor -= 1;
        }
        if let Some(word) = previous_word(bytes, cursor)
            && matches!(word, b"and" | b"or")
            && cursor >= word.len()
            && &bytes[cursor - word.len()..cursor] == word
        {
            cursor -= word.len();
            while cursor > 0 && bytes[cursor - 1].is_ascii_whitespace() {
                cursor -= 1;
            }
        }
        if cursor == 0 || bytes[cursor - 1] != b',' {
            return false;
        }
        let before = &bytes[..cursor - 1];
        let sentence_start = before
            .iter()
            .rposition(|byte| matches!(*byte, b'.' | b';' | b'"' | b'(' | b':'))
            .map(|at| at + 1)
            .unwrap_or(0);
        let segment = &before[sentence_start..];
        let Some(named_at) = segment
            .windows(7)
            .rposition(|window| window.eq_ignore_ascii_case(b" named "))
        else {
            return false;
        };
        segment[named_at + 7..]
            .split(|byte| byte.is_ascii_whitespace())
            .filter(|word| !word.is_empty())
            .count()
            <= 12
    }

    /// "meld them into Titania, Gaea Incarnate": the meld result's name is
    /// another card's name even when it shares the source's short name.
    /// "Roll a six-sided die" on a card named Six-Sided Die: the die rolled
    /// is a game object of that kind, not the card itself.
    fn is_rolled_die_noun(bytes: &[u8], idx: usize) -> bool {
        let Some(article) = previous_word(bytes, idx) else {
            return false;
        };
        if !matches!(article, b"a" | b"an") {
            return false;
        }
        let mut article_start = idx;
        while article_start > 0 && !bytes[article_start - 1].is_ascii_alphanumeric() {
            article_start -= 1;
        }
        while article_start > 0 && bytes[article_start - 1].is_ascii_alphanumeric() {
            article_start -= 1;
        }
        previous_word(bytes, article_start)
            .is_some_and(|word| matches!(word, b"roll" | b"rolls" | b"reroll" | b"rerolls"))
    }

    fn preceded_by_meld_into(bytes: &[u8], idx: usize) -> bool {
        let start = idx.saturating_sub(24);
        let window = bytes[start..idx].to_ascii_lowercase();
        window.ends_with(b"meld them into ") || window.ends_with(b"meld it into ")
    }

    fn previous_word(bytes: &[u8], mut idx: usize) -> Option<&[u8]> {
        while idx > 0 && !bytes[idx - 1].is_ascii_alphanumeric() {
            idx -= 1;
        }
        let end = idx;
        while idx > 0 && bytes[idx - 1].is_ascii_alphanumeric() {
            idx -= 1;
        }
        (idx < end).then_some(&bytes[idx..end])
    }

    fn next_word(bytes: &[u8], mut idx: usize) -> Option<&[u8]> {
        while idx < bytes.len() && !bytes[idx].is_ascii_alphanumeric() {
            idx += 1;
        }
        let start = idx;
        while idx < bytes.len() && bytes[idx].is_ascii_alphanumeric() {
            idx += 1;
        }
        (start < idx).then_some(&bytes[start..idx])
    }

    /// "a card exiled with Raphael" (Raphael, Most Attitude): the linked
    /// exile pool of the source names it by its short name.
    fn preceded_by_exiled_with(bytes: &[u8], idx: usize) -> bool {
        if previous_word(bytes, idx) != Some(b"with".as_slice()) {
            return false;
        }
        let mut with_start = idx;
        while with_start > 0 && !bytes[with_start - 1].is_ascii_alphanumeric() {
            with_start -= 1;
        }
        while with_start > 0 && bytes[with_start - 1].is_ascii_alphanumeric() {
            with_start -= 1;
        }
        previous_word(bytes, with_start) == Some(b"exiled".as_slice())
    }

    fn preceded_by_copy_of(bytes: &[u8], idx: usize) -> bool {
        if previous_word(bytes, idx) != Some(b"of".as_slice()) { return false; }
        let mut start = idx;
        while start > 0 && !bytes[start - 1].is_ascii_alphanumeric() { start -= 1; }
        while start > 0 && bytes[start - 1].is_ascii_alphanumeric() { start -= 1; }
        previous_word(bytes, start).is_some_and(|word| matches!(word, b"copy" | b"copies"))
    }

    fn preceded_by_ability_grant_word(bytes: &[u8], idx: usize) -> bool {
        previous_word(bytes, idx)
            .is_some_and(|word| matches!(word, b"has" | b"have" | b"gain" | b"gains"))
    }

    fn is_indefinite_become_descriptor(bytes: &[u8], idx: usize) -> bool {
        let Some(article) = previous_word(bytes, idx) else {
            return false;
        };
        if !matches!(article, b"a" | b"an") {
            return false;
        }
        let mut article_start = idx;
        while article_start > 0 && !bytes[article_start - 1].is_ascii_alphanumeric() {
            article_start -= 1;
        }
        while article_start > 0 && bytes[article_start - 1].is_ascii_alphanumeric() {
            article_start -= 1;
        }
        previous_word(bytes, article_start)
            .is_some_and(|word| matches!(word, b"become" | b"becomes" | b"became" | b"becoming"))
    }

    fn token_word_appears_before_sentence_end(bytes: &[u8], mut idx: usize) -> bool {
        while idx < bytes.len() {
            if bytes[idx] == b'.' || bytes[idx] == b';' {
                break;
            }
            if bytes_start_with(&bytes[idx..], b"token")
                && has_word_boundaries_at(bytes, idx, "token".len())
            {
                return true;
            }
            if bytes_start_with(&bytes[idx..], b"tokens")
                && has_word_boundaries_at(bytes, idx, "tokens".len())
            {
                return true;
            }
            idx += 1;
        }
        false
    }

    fn appears_to_be_created_token_name(bytes: &[u8], idx: usize, name_len: usize) -> bool {
        let Some(prev_word) = previous_word(bytes, idx) else {
            return false;
        };
        if prev_word != b"create" && prev_word != b"creates" {
            return false;
        }
        token_word_appears_before_sentence_end(bytes, idx + name_len)
    }

    /// "create Stangg Twin, a legendary 3/4 ... token. ... attached to
    /// Stangg Twin": a later mention of a created token's name that begins
    /// with the source's short name names that token, not the source.
    fn names_token_created_earlier(bytes: &[u8], idx: usize, name_len: usize) -> bool {
        const CREATE: &[u8] = b"create ";
        let mut search = 0;
        while search < idx {
            let Some(offset) = bytes[search..idx]
                .windows(CREATE.len())
                .position(|window| window == CREATE)
            else {
                return false;
            };
            let start = search + offset + CREATE.len();
            search = start;
            let Some(comma) = bytes[start..].iter().position(|byte| *byte == b',') else {
                continue;
            };
            let created = &bytes[start..start + comma];
            if created.len() <= name_len
                || created.iter().any(|byte| matches!(*byte, b'.' | b';'))
                || !created.starts_with(&bytes[idx..idx + name_len])
                || !token_word_appears_before_sentence_end(bytes, start + comma)
            {
                continue;
            }
            if bytes_start_with(&bytes[idx..], created)
                && has_word_boundaries_at(bytes, idx, created.len())
            {
                return true;
            }
        }
        false
    }

    fn should_preserve_single_word_keyword_verb_usage(
        original: &str,
        idx: usize,
        len: usize,
        keyword: &SelfReferenceName,
    ) -> bool {
        if !is_single_word_keyword_verb(keyword) {
            return false;
        }
        let Some(slice) = original.as_bytes().get(idx..idx + len) else {
            return false;
        };
        !slice.iter().any(|byte| byte.is_ascii_uppercase())
    }

    fn within_vote_choice_clause(bytes: &[u8], line_tokens: &[OwnedLexToken], idx: usize) -> bool {
        let mut sentence_start = idx;
        while sentence_start > 0 {
            let prev = bytes[sentence_start - 1];
            if prev == b'.' || prev == b';' {
                break;
            }
            sentence_start -= 1;
        }
        let clause = tokens_within(line_tokens, sentence_start..idx);
        preprocess_grammar::parse_vote_choice_surface_tokens(clause).is_some()
    }

    fn is_short_name_self_reference_context(bytes: &[u8], idx: usize, len: usize) -> bool {
        let prev = previous_word(bytes, idx);
        let next = next_word(bytes, idx + len);
        let next_char = bytes.get(idx + len).copied();
        let apostrophe_s = matches!(next_char, Some(b'\''))
            && bytes
                .get(idx + len + 1)
                .is_some_and(|byte| matches!(*byte, b's' | b'S'));
        // "Kang and that creature are goaded ..." (Kang, Suspicious
        // Captain): a sentence-initial short name joined to another subject.
        let at_sentence_start = bytes[..idx]
            .iter()
            .rev()
            .find(|byte| !byte.is_ascii_whitespace())
            .is_none_or(|byte| matches!(*byte, b'.' | b'\n'));

        prev.is_some_and(|word| {
            matches!(
                word,
                b"when"
                    | b"whenever"
                    | b"if"
                    | b"as"
                    | b"until"
                    | b"during"
                    | b"at"
                    | b"after"
                    | b"before"
                    | b"transform"
                    | b"transformed"
                    | b"exile"
                    | b"return"
                    | b"put"
                    | b"on"
                    | b"to"
                    | b"untap"
                    | b"tap"
                    | b"sacrifice"
                    | b"destroy"
                    | b"regenerate"
                    // "You can't cast Rakdos unless ..." (Rakdos, Lord of
                    // Riots): the spell being cast is this card.
                    | b"cast"
                    // "for as long as you control Kang" (Kang, Suspicious
                    // Captain): the controlled object is this permanent.
                    | b"control"
            )
        }) || (prev == Some(b"attach".as_slice()) && next == Some(b"to".as_slice()))
            || (at_sentence_start && next == Some(b"and".as_slice()))
            || next.is_some_and(|word| {
            matches!(
                word,
                b"enter"
                    | b"enters"
                    | b"leave"
                    | b"leaves"
                    | b"die"
                    | b"dies"
                    | b"attack"
                    | b"attacks"
                    | b"block"
                    | b"blocks"
                    | b"become"
                    | b"becomes"
                    | b"becoming"
                    | b"is"
                    | b"has"
                    | b"have"
                    | b"gain"
                    | b"gains"
                    | b"lose"
                    | b"loses"
                    | b"get"
                    | b"gets"
                    | b"deal"
                    | b"deals"
                    | b"dealt"
                    | b"can"
                    | b"cant"
                    | b"would"
                    | b"remains"
                    | b"onto"
                    | b"power"
                    | b"toughness"
                    | b"s"
            )
        }) || apostrophe_s
            || preceded_by_exiled_with(bytes, idx)
            || preceded_by_copy_of(bytes, idx)
    }

    fn is_result_optional_companion_short_name_context(
        bytes: &[u8],
        line_tokens: &[OwnedLexToken],
        idx: usize,
        len: usize,
    ) -> bool {
        let sentence_start = crate::slice_primitives::select_last_position(&bytes[..idx], |byte| {
            matches!(*byte, b'.' | b';')
        })
        .map_or(0, |separator| separator + 1);
        let sentence_end = crate::slice_primitives::select_position(&bytes[idx + len..], |byte| {
            matches!(*byte, b'.' | b';')
        })
        .map_or(bytes.len(), |separator| idx + len + separator);
        let tokens = tokens_within(line_tokens, sentence_start..sentence_end);
        let Some(prefix) = split_leading_result_prefix_lexed(tokens) else {
            return false;
        };
        let Some(shape) = parse_shared_subject_optional_companion_shape(prefix.trailing_tokens)
        else {
            return false;
        };
        let Some(first) = shape.first_subject_tokens.first() else {
            return false;
        };
        let Some(last) = shape.first_subject_tokens.last() else {
            return false;
        };
        first.span.start == idx && last.span.end == idx + len
    }

    fn is_created_token_lifecycle_source(
        bytes: &[u8],
        line_tokens: &[OwnedLexToken],
        idx: usize,
    ) -> bool {
        let sentence_start = crate::slice_primitives::select_last_position(&bytes[..idx], |byte| {
            matches!(*byte, b'.' | b';')
        })
        .map_or(0, |separator| separator + 1);
        let tokens = tokens_within(line_tokens, sentence_start..idx);
        crate::word_primitives::parse_sequence_suffix(
            &crate::lexer::parser_token_word_refs(tokens),
            &["exile", "that", "token", "when"],
        )
    }

    // "each creature other than Massacre Girl": the exclusion names the
    // source. The object-filter grammar has no card name, so this occurrence
    // becomes the typed self-reference ("other than this creature") the
    // filter's source-exclusion reading reads.
    fn is_other_than_source_exclusion(bytes: &[u8], idx: usize) -> bool {
        if previous_word(bytes, idx) != Some(&b"than"[..]) {
            return false;
        }
        let mut word_start = idx;
        while word_start > 0 && !bytes[word_start - 1].is_ascii_alphanumeric() {
            word_start -= 1;
        }
        while word_start > 0 && bytes[word_start - 1].is_ascii_alphanumeric() {
            word_start -= 1;
        }
        previous_word(bytes, word_start) == Some(&b"other"[..])
    }

    fn should_preserve_source_surface_context(
        bytes: &[u8],
        line_tokens: &[OwnedLexToken],
        idx: usize,
        len: usize,
    ) -> bool {
        if is_other_than_source_exclusion(bytes, idx) {
            return false;
        }
        let prev = previous_word(bytes, idx);
        let next = next_word(bytes, idx + len);
        let next_char = bytes.get(idx + len).copied();
        let apostrophe_s = matches!(next_char, Some(b'\''))
            && bytes
                .get(idx + len + 1)
                .is_some_and(|byte| matches!(*byte, b's' | b'S'));

        if prev.is_some_and(|word| word == b"as") || preceded_by_copy_of(bytes, idx) {
            return false;
        }

        // The reciprocal created-token lifecycle is represented by a typed
        // source-linked effect. Normalize the proper-name subject here so
        // the lifecycle grammar sees the same source reference as ordinary
        // `this ...` wording; the original source map still retains the
        // authored name surface.
        if prev == Some(&b"when"[..])
            && next == Some(&b"leaves"[..])
            && is_created_token_lifecycle_source(bytes, line_tokens, idx)
        {
            return false;
        }

        if prev.is_some_and(|word| word == b"is") {
            let mut word_start = idx;
            while word_start > 0 && !bytes[word_start - 1].is_ascii_alphanumeric() {
                word_start -= 1;
            }
            while word_start > 0 && bytes[word_start - 1].is_ascii_alphanumeric() {
                word_start -= 1;
            }
            if previous_word(bytes, word_start).is_some_and(|word| word == b"name") {
                return true;
            }
        }

        if prev.is_some_and(|word| word == b"to") {
            let mut word_start = idx;
            while word_start > 0 && !bytes[word_start - 1].is_ascii_alphanumeric() {
                word_start -= 1;
            }
            while word_start > 0 && bytes[word_start - 1].is_ascii_alphanumeric() {
                word_start -= 1;
            }
            if previous_word(bytes, word_start).is_some_and(|word| word == b"attached") {
                return false;
            }
        }

        apostrophe_s
            || prev.is_some_and(|word| {
                matches!(
                    word,
                    b"attach"
                        | b"destroy"
                        | b"exile"
                        | b"transform"
                        | b"convert"
                        | b"regenerate"
                        | b"return"
                        | b"tap"
                        | b"untap"
                        | b"control"
                        | b"of"
                        | b"than"
                        | b"to"
                        | b"on"
                )
            })
            || next.is_some_and(|word| {
                matches!(
                    word,
                    b"become"
                        | b"becomes"
                        | b"becoming"
                        | b"deal"
                        | b"deals"
                        | b"enter"
                        | b"enters"
                        | b"gain"
                        | b"gains"
                        | b"has"
                        | b"have"
                        | b"leave"
                        | b"leaves"
                        | b"remain"
                        | b"remains"
                        | b"power"
                        | b"toughness"
                )
            })
    }

    // A starting-life adjective describes a player quantity even when it
    // coincides with the source's short name.
    fn is_starting_life_descriptor(bytes: &[u8], idx: usize, len: usize) -> bool {
        bytes[idx..idx + len].eq_ignore_ascii_case(b"starting")
            && bytes
                .get(idx + len..)
                .is_some_and(|tail| tail.starts_with(b" life total"))
    }

    fn is_base_characteristic_descriptor(bytes: &[u8], idx: usize, len: usize) -> bool {
        bytes[idx..idx + len].eq_ignore_ascii_case(b"base")
            && bytes
                .get(idx + len..)
                .is_some_and(|tail| tail.starts_with(b" power") || tail.starts_with(b" toughness"))
    }

    fn is_rules_noun_usage(bytes: &[u8], idx: usize, len: usize) -> bool {
        previous_word(bytes, idx)
            .is_some_and(|previous| determined_rules_noun(&bytes[idx..idx + len], previous))
    }

    // The planeswalker type in the named keyword action is not a self
    // reference, even on a source with that short name (CR 701.71).
    fn is_excess_damage_descriptor(bytes: &[u8], idx: usize, len: usize) -> bool {
        bytes[idx..idx + len].eq_ignore_ascii_case(b"excess")
            && next_word(bytes, idx + len) == Some(b"damage".as_slice())
    }

    fn is_empower_jace_subtype(bytes: &[u8], idx: usize, len: usize) -> bool {
        previous_word(bytes, idx) == Some(b"empower".as_slice())
            && bytes[idx..idx + len].eq_ignore_ascii_case(b"jace")
    }

    /// "Target Assembly-Worker creature" on a card named Assembly-Worker: a
    /// name spelled as a subtype between a selecting word and a type noun
    /// describes a class of objects, not this object.
    fn is_subtype_descriptor_usage(bytes: &[u8], idx: usize, len: usize) -> bool {
        // "This Vehicle" still describes the source when the card itself
        // is named Vehicle. Substitution would produce "this this".
        if previous_word(bytes, idx) == Some(b"this")
            && std::str::from_utf8(&bytes[idx..idx + len])
                .ok()
                .and_then(crate::util::parse_subtype_flexible)
                .is_some()
        {
            return true;
        }
        if next_word(bytes, idx + len)
            .is_some_and(|word| matches!(word, b"planeswalker" | b"planeswalkers"))
            && std::str::from_utf8(&bytes[idx..idx + len])
                .ok()
                .and_then(crate::util::parse_subtype_flexible)
                .is_some_and(|subtype| subtype.is_planeswalker_subtype())
        {
            return true;
        }
        // "for each other attacking Aurochs" on Aurochs: a name spelled as a
        // creature subtype after a combat-state or `other` adjective, ending
        // the phrase, is the class of objects.
        if previous_word(bytes, idx)
            .is_some_and(|word| matches!(word, b"attacking" | b"blocking" | b"other" | b"another"))
            && bytes
                .get(idx + len)
                .is_none_or(|byte| matches!(*byte, b'.' | b',' | b';'))
            && std::str::from_utf8(&bytes[idx..idx + len])
                .ok()
                .is_some_and(|name| {
                    !name.contains(' ') && crate::util::parse_subtype_flexible(name).is_some()
                })
        {
            return true;
        }
        previous_word(bytes, idx).is_some_and(|word| {
            matches!(word, b"target" | b"other" | b"another" | b"each" | b"all")
        }) && next_word(bytes, idx + len).is_some_and(|word| {
            matches!(
                word,
                b"creature"
                    | b"creatures"
                    | b"card"
                    | b"cards"
                    | b"permanent"
                    | b"permanents"
                    | b"token"
                    | b"tokens"
                    | b"spell"
                    | b"spells"
            )
        })
    }

    /// "counters on Beast this turn" on Beast, Erudite Aerialist; "dealt to
    /// Gideon Blackblade" on Gideon Blackblade: a name whose first word is a
    /// creature subtype, right after a preposition and with no determiner, is
    /// the proper name. Keeping the authored surface there lets the filter
    /// grammar read it as "any Beast" / "any Gideon", so normalize it to the
    /// self-reference instead.
    fn is_subtype_leading_name_after_preposition(bytes: &[u8], idx: usize, len: usize) -> bool {
        if !previous_word(bytes, idx).is_some_and(|word| matches!(word, b"on" | b"to")) {
            return false;
        }
        let Ok(name) = std::str::from_utf8(&bytes[idx..idx + len]) else {
            return false;
        };
        let Some(first) = name.split([' ', ',']).next() else {
            return false;
        };
        if crate::util::parse_subtype_flexible(first).is_none() {
            return false;
        }
        // Only where a temporal qualifier follows the name directly ("on Beast
        // this turn", "to Gideon Blackblade during your turn"): there the
        // bare name is the whole object phrase that a context-free filter
        // reader would otherwise take as a subtype.
        bytes.get(idx + len) == Some(&b' ')
            && next_word(bytes, idx + len).is_some_and(|word| matches!(word, b"this" | b"during"))
    }

    /// Inside a quoted granted ability the card's name names the grantor,
    /// never the object that will hold the ability.
    fn within_double_quotes(bytes: &[u8], idx: usize) -> bool {
        bytes[..idx].iter().filter(|byte| **byte == b'"').count() % 2 == 1
    }

    fn push_replacement(
        out: &mut String,
        map: &mut Vec<usize>,
        replacement: &str,
        base: usize,
        name_len: usize,
    ) {
        let name_len = name_len.max(1);
        let len = replacement.chars().count();
        for (j, ch) in replacement.chars().enumerate() {
            out.push(ch);
            // Retain both endpoints, including when the replacement ends the
            // line: its final character must still cover the name's suffix.
            map.push(base + j * (name_len - 1) / len.saturating_sub(1).max(1));
        }
    }

    /// `Equipped creature has "... Return Trusty Boomerang to its owner's
    /// hand."`: inside an ability the Equipment (or Aura) grants to the
    /// permanent it's attached to, the card's own name names the attachment,
    /// not the ability's source (the equipped or enchanted permanent).
    /// The name is the object of an action in the granted ability's effect
    /// ("Return Trusty Boomerang ...", "you may sacrifice Trickster's
    /// Talisman"), not part of its cost ("{T}, Sacrifice Blazing Torch:").
    fn is_attachment_grant_action_object(bytes: &[u8], idx: usize, len: usize) -> bool {
        let before = std::str::from_utf8(&bytes[..idx]).unwrap_or("");
        let words = before.split(|ch: char| !ch.is_ascii_alphanumeric()).filter(|word| !word.is_empty()).collect::<Vec<_>>();
        let after = &bytes[idx + len..]; let end = after.iter().position(|byte| *byte == b'"').unwrap_or(after.len());
        crate::grammar::preprocess::attachment_grant_name_is_operand(
            words.last().copied(), words.len().checked_sub(2).map(|index| words[index]), after[..end].contains(&b':'))
    }

    fn quoted_attachment_grant_host(bytes: &[u8], idx: usize) -> Option<(&'static str, bool)> {
        let text = std::str::from_utf8(bytes).ok()?;
        crate::grammar::preprocess::attachment_grant_quote_scopes(text).into_iter()
            .find(|scope| scope.start <= idx && idx < scope.end)
            .map(|scope| (GRANTING_SOURCE_SURFACE, scope.labeled))
    }

    fn is_keyword_component(bytes: &[u8], idx: usize, len: usize) -> bool {
        &bytes[idx..idx + len] == b"upkeep"
            && previous_word(bytes, idx) == Some(b"cumulative".as_slice())
    }

    let lower = line.to_ascii_lowercase();
    let bytes = lower.as_bytes();
    let full_bytes = full_name.text.as_bytes();
    let short_bytes = short_name.text.as_bytes();
    // In the explicit `the <name> status` vocabulary, the name is opaque
    // data. Protect its full span before any full/short source alias reader
    // runs; an alias collision must not change a permanent designation.
    let mut opaque_status_names = Vec::new();
    // A grouped activation label is an identifier, even if its policy
    // and "group" happen to spell the name of the card.
    let group_label_end = lower.split_once('—').and_then(|(label, _)| {
        ironsmith_core::ActivatedAbilityKeyword::from_group_label(label)
            .map(|_| label.len())
    }).unwrap_or(0);
    for (start, word) in bytes.windows(3).enumerate() {
        if word != b"the" || !has_word_boundaries_at(bytes,start,3) { continue; }
        let mut name_start = start + 3;
        while bytes.get(name_start).is_some_and(u8::is_ascii_whitespace) { name_start += 1; }
        if name_start == start + 3 { continue; }
        // A quoted designation owns punctuation as well as words. Its closing
        // delimiter, followed by `status`, bounds the opaque name operand.
        if bytes.get(name_start) == Some(&b'"') {
            if let Some(relative_end) = bytes[name_start + 1..].iter().position(|byte| *byte == b'"') {
                let name_end = name_start + 1 + relative_end;
                let mut after = name_end + 1;
                while bytes.get(after).is_some_and(u8::is_ascii_whitespace) { after += 1; }
                if bytes.get(after..).is_some_and(|tail| tail.starts_with(b"status"))
                    && has_word_boundaries_at(bytes, after, 6)
                {
                    opaque_status_names.push(name_start..name_end + 1);
                }
            }
            continue;
        }
        for end in name_start..bytes.len() {
            // In "While <name containing the> has the <label> status",
            // the first "the" is part of the name, outside the label.
            if bytes[end..].starts_with(b"has the ") && has_word_boundaries_at(bytes, end, 3) {
                break;
            }
            if matches!(bytes[end], b'.' | b',' | b';' | b':' | b'"' | b'\n') { break; }
            if bytes[end..].starts_with(b"status") && has_word_boundaries_at(bytes,end,6) {
                let mut name_end=end;
                while name_end>name_start && bytes[name_end-1].is_ascii_whitespace(){name_end-=1;}
                if name_end>name_start {opaque_status_names.push(name_start..name_end);}
                break;
            }
        }
    }


    // Recognize the complete keyword declaration before source-name aliasing.
    // The matching name at its head is the keyword, while names elsewhere in
    // a keyword cost still retain their ordinary source-reference processing.
    let keyword_declaration = crate::word_claims::probe_only(||
        crate::clause_support::parse_ability_line_lexed(line_tokens).is_some());
    let mut out = String::new();
    let mut map = Vec::new();
    let mut idx = 0;
    let mut source_char = base_char_offset;

    while idx < bytes.len() {
        if idx < group_label_end || opaque_status_names.iter().any(|range|range.contains(&idx)) {
            let character=lower[idx..].chars().next().expect("character boundary");
            out.push(character);map.push(source_char);idx+=character.len_utf8();source_char+=1;
            continue;
        }
        let full_typed_override = preserve_source_surfaces
            && !full_bytes.is_empty()
            && bytes_start_with(&bytes[idx..], full_bytes)
            && has_word_boundaries_at(bytes, idx, full_bytes.len())
            && is_subtype_leading_name_after_preposition(bytes, idx, full_bytes.len())
            && !within_double_quotes(bytes, idx);
        let short_typed_override = preserve_source_surfaces
            && !short_bytes.is_empty()
            && bytes_start_with(&bytes[idx..], short_bytes)
            && has_word_boundaries_at(bytes, idx, short_bytes.len())
            && is_subtype_leading_name_after_preposition(bytes, idx, short_bytes.len())
            && !within_double_quotes(bytes, idx);
        let attachment_name_len = (!full_bytes.is_empty()
            && bytes_start_with(&bytes[idx..], full_bytes)
            && has_word_boundaries_at(bytes, idx, full_bytes.len())
            && is_attachment_grant_action_object(bytes, idx, full_bytes.len()))
        .then_some(full_bytes.len());
        if let Some(name_len) = attachment_name_len
            && let Some((replacement, labeled)) = quoted_attachment_grant_host(bytes, idx)
        {
            let name_chars = lower[idx..idx + name_len].chars().count();
            if labeled {
                // An ability-word line is re-read from its authored tokens;
                // keep the name so the token-level source normalizer
                // rewrites it there without shifting the source map.
                for (offset, ch) in lower[idx..idx + name_len].chars().enumerate() {
                    out.push(ch);
                    map.push(source_char + offset);
                }
            } else {
                push_replacement(&mut out, &mut map, replacement, source_char, name_chars);
            }
            idx += name_len;
            source_char += name_chars;
            continue;
        }
        if !full_bytes.is_empty()
            && bytes_start_with(&bytes[idx..], full_bytes)
            && has_word_boundaries_at(bytes, idx, full_bytes.len())
            && !(idx == 0 && keyword_declaration)
            && !(idx == 0
                && (is_single_word_keyword_verb(full_name)
                    || starts_with_typed_keyword_action_statement(line_tokens)))
            && !(is_keyword_ability_name(full_name) && preceded_by_ability_grant_word(bytes, idx))
            && !(is_keyword_ability_name(full_name)
                && followed_by_cost_word(bytes, idx + full_bytes.len()))
            && !preceded_by_named_keyword(bytes, idx)
            && !preceded_by_meld_into(bytes, idx)
            && !is_rolled_die_noun(bytes, idx)
            && !appears_to_be_created_token_name(bytes, idx, full_bytes.len())
            && !within_vote_choice_clause(bytes, line_tokens, idx)
            && !is_indefinite_become_descriptor(bytes, idx)
            && !is_empower_jace_subtype(bytes, idx, full_bytes.len())
            && !is_excess_damage_descriptor(bytes, idx, full_bytes.len())
            && !is_starting_life_descriptor(bytes, idx, full_bytes.len())
            && !is_base_characteristic_descriptor(bytes, idx, full_bytes.len())
            && !is_rules_noun_usage(bytes, idx, full_bytes.len())
            && !is_keyword_component(bytes, idx, full_bytes.len())
            && !is_subtype_descriptor_usage(bytes, idx, full_bytes.len())
            && !should_preserve_single_word_keyword_verb_usage(
                line,
                idx,
                full_bytes.len(),
                full_name,
            )
            && !(preserve_source_surfaces
                && should_preserve_source_surface_context(bytes, line_tokens, idx, full_bytes.len())
                && !full_typed_override)
        {
            let name_chars = lower[idx..idx + full_bytes.len()].chars().count();
            let replacement = if full_typed_override
                || (preserve_source_surfaces && is_other_than_source_exclusion(bytes, idx))
            {
                typed_subject
            } else {
                "this"
            };
            push_replacement(&mut out, &mut map, replacement, source_char, name_chars);
            idx += full_bytes.len();
            source_char += name_chars;
            continue;
        }
        // A printed self-reference can retain several words of a longer
        // title. Match the longest authored proper-name prefix in a source
        // slot before substituting the first word alone. A qualifier that
        // isn't part of the card name must remain in the parse stream.
        let short_bytes = if short_bytes.len() < full_bytes.len()
            && !short_bytes.is_empty()
            && bytes_start_with(&bytes[idx..], short_bytes)
        {
            full_name.text.rmatch_indices(' ').find_map(|(end, _)| {
                (end > short_bytes.len()
                    && bytes[idx..].starts_with(&full_bytes[..end])
                    && has_word_boundaries_at(bytes, idx, end)
                    && is_short_name_self_reference_context(bytes, idx, end)
                    && crate::lexer::is_authored_proper_name_phrase(
                        tokens_within(line_tokens, idx..idx + end),
                    ))
                    .then_some(&full_bytes[..end])
            }).unwrap_or(short_bytes)
        } else {
            short_bytes
        };
        if !short_bytes.is_empty()
            && bytes_start_with(&bytes[idx..], short_bytes)
            && has_word_boundaries_at(bytes, idx, short_bytes.len())
            && !(preserve_source_surfaces
                && !full_bytes.is_empty()
                && bytes_start_with(&bytes[idx..], full_bytes)
                && has_word_boundaries_at(bytes, idx, full_bytes.len()))
            && !(idx == 0 && keyword_declaration)
            && !(idx == 0
                && (is_single_word_keyword_verb(short_name)
                    || starts_with_typed_keyword_action_statement(line_tokens)))
            && !(is_keyword_ability_name(short_name) && preceded_by_ability_grant_word(bytes, idx))
            && !(is_keyword_ability_name(short_name)
                && followed_by_cost_word(bytes, idx + short_bytes.len()))
            && !(idx == 0 && is_keyword_marker_line(line_tokens))
            && !preceded_by_named_keyword(bytes, idx)
            && !preceded_by_meld_into(bytes, idx)
            && !is_rolled_die_noun(bytes, idx)
            && !appears_to_be_created_token_name(bytes, idx, short_bytes.len())
            && !names_token_created_earlier(bytes, idx, short_bytes.len())
            && !within_vote_choice_clause(bytes, line_tokens, idx)
            && !is_indefinite_become_descriptor(bytes, idx)
            && !is_empower_jace_subtype(bytes, idx, short_bytes.len())
            && !is_excess_damage_descriptor(bytes, idx, short_bytes.len())
            && !is_starting_life_descriptor(bytes, idx, short_bytes.len())
            && !is_base_characteristic_descriptor(bytes, idx, short_bytes.len())
            && !is_rules_noun_usage(bytes, idx, short_bytes.len())
            && !is_keyword_component(bytes, idx, short_bytes.len())
            && (is_short_name_self_reference_context(bytes, idx, short_bytes.len())
                || is_result_optional_companion_short_name_context(
                    bytes,
                    line_tokens,
                    idx,
                    short_bytes.len(),
                ))
            && !should_preserve_single_word_keyword_verb_usage(
                line,
                idx,
                short_bytes.len(),
                short_name,
            )
            && !(preserve_source_surfaces
                && should_preserve_source_surface_context(bytes, line_tokens, idx, short_bytes.len())
                && !short_typed_override)
        {
            let name_chars = lower[idx..idx + short_bytes.len()].chars().count();
            let replacement = if short_typed_override {
                typed_subject
            } else {
                "this"
            };
            push_replacement(&mut out, &mut map, replacement, source_char, name_chars);
            idx += short_bytes.len();
            source_char += name_chars;
            continue;
        }
        let ch = lower[idx..].chars().next().unwrap();
        out.push(ch);
        map.push(source_char);
        idx += ch.len_utf8();
        source_char += 1;
    }

    (out, map)
}

fn strip_parenthetical_with_map(text: &str, map: &[usize]) -> (String, Vec<usize>) {
    let mut out = String::new();
    let mut out_map = Vec::new();
    let mut depth = 0u32;
    let mut char_idx = 0usize;

    for ch in text.chars() {
        if ch == '(' {
            depth += 1;
            char_idx += 1;
            continue;
        }
        if ch == ')' {
            depth = depth.saturating_sub(1);
            char_idx += 1;
            continue;
        }
        if depth == 0 {
            out.push(ch);
            if let Some(mapped) = map.get(char_idx).copied() {
                out_map.push(mapped);
            }
        }
        char_idx += 1;
    }

    (out, out_map)
}

fn strip_labeled_ability_word_prefix_with_map(text: &str, map: &[usize]) -> (String, Vec<usize>) {
    let Some(surface) = stage_tokens(text)
        .and_then(|tokens| preprocess_grammar::parse_labeled_ability_prefix_tokens(&tokens))
    else {
        return (text.to_string(), map.to_vec());
    };
    let remainder = text[surface.remainder_start..].to_string();
    let remainder_char_start = text[..surface.remainder_start].chars().count();
    let remainder_map = if remainder_char_start < map.len() {
        map[remainder_char_start..].to_vec()
    } else {
        Vec::new()
    };
    (remainder, remainder_map)
}

fn strip_resolution_timing_tail_with_map(text: &str, map: &[usize]) -> (String, Vec<usize>) {
    let Some(tokens) = stage_tokens(text) else {
        return (text.to_string(), map.to_vec());
    };
    let Some(surface) = preprocess_grammar::parse_resolution_timing_tail_tokens(&tokens) else {
        return (text.to_string(), map.to_vec());
    };

    let mut out = text[..surface.tail_start].trim_end().to_string();
    let mut out_map = map[..out.chars().count().min(map.len())].to_vec();
    let kept_tokens = tokens_within(&tokens, 0..surface.tail_start);
    if surface.terminal_period && !preprocess_grammar::parse_terminal_period_tokens(kept_tokens) {
        out.push('.');
        let period_source = tokens
            .last()
            .and_then(|token| map.get(text[..token.span.start].chars().count()));
        out_map.push(*period_source.unwrap_or_else(|| map.last().unwrap_or(&0)));
    }
    (out, out_map)
}

#[cfg(test)]
fn normalize_line_for_parse_text(
    line: &str,
    full_name: &str,
    short_name: &str,
    preserve_source_surfaces: bool,
) -> Option<NormalizedLine> {
    normalize_line_for_parse(
        line,
        &SelfReferenceName::new(full_name.to_string()),
        &SelfReferenceName::new(short_name.to_string()),
        preserve_source_surfaces,
        "this",
    )
    .map(|(line, _)| line)
}

fn normalize_line_for_parse(
    line: &str,
    full_name: &SelfReferenceName,
    short_name: &SelfReferenceName,
    preserve_source_surfaces: bool,
    typed_subject: &str,
) -> Option<(NormalizedLine, Vec<OwnedLexToken>)> {
    let trimmed = line.trim();
    if trimmed.is_empty() {
        return None;
    }

    let trimmed_tokens = stage_tokens(trimmed).unwrap_or_default();
    let (replaced, map) = replace_names_with_map(
        trimmed,
        &trimmed_tokens,
        full_name,
        short_name,
        preserve_source_surfaces,
        typed_subject,
        0,
    );
    let (label_stripped, label_map) = strip_labeled_ability_word_prefix_with_map(&replaced, &map);
    let (stripped, stripped_map) = strip_parenthetical_with_map(&label_stripped, &label_map);
    let (stripped, stripped_map) = strip_resolution_timing_tail_with_map(&stripped, &stripped_map);

    if stripped.trim().is_empty() {
        let wrapped =
            preprocess_grammar::parse_wrapped_activation_surface_tokens(trimmed, &trimmed_tokens)?;
        let inner_tokens = stage_tokens(wrapped.inner.as_str()).unwrap_or_default();
        let (inner_replaced, inner_map) = replace_names_with_map(
            wrapped.inner.as_str(),
            &inner_tokens,
            full_name,
            short_name,
            preserve_source_surfaces,
            typed_subject,
            trimmed[..wrapped.inner_start].chars().count(),
        );
        return Some((
            NormalizedLine::from_char_map(trimmed, inner_replaced, inner_map),
            trimmed_tokens,
        ));
    }

    Some((
        NormalizedLine::from_char_map(trimmed, stripped, stripped_map),
        trimmed_tokens,
    ))
}

/// Tokens of a leading trigger clause ("At the beginning of each upkeep,")
/// that a repeated instruction shares, or `None` when the sentence is not a
/// trigger or its trigger carries an intervening "if" condition.
fn shared_trigger_prefix_len(sentence: &[OwnedLexToken]) -> Option<usize> {
    let first = sentence.first()?;
    if !(first.is_word("at") || first.is_word("when") || first.is_word("whenever")) {
        return None;
    }
    let comma = sentence.iter().position(|token| token.kind == TokenKind::Comma)?;
    if sentence.get(comma + 1).is_none_or(|token| token.is_word("if")) {
        return None;
    }
    Some(comma + 1)
}

fn split_same_is_true_subject_predicate(sentence: &[OwnedLexToken]) -> Option<(String, String)> {
    preprocess_grammar::parse_subject_predicate_surface_tokens(sentence)
        .map(|surface| (surface.subject, surface.predicate))
}

fn find_borrow_ability_source_phrase(sentence: &[OwnedLexToken]) -> Option<&'static str> {
    preprocess_grammar::parse_borrow_ability_surface_tokens(sentence).map(|surface| surface.phrase)
}

/// The sentence with every borrowed-ability phrase replaced by `replacement`.
fn apply_borrow_phrase_occurrences(
    tokens: &[OwnedLexToken],
    occurrences: &preprocess_grammar::BorrowPhraseTokenOccurrences,
    replacement: &str,
) -> Vec<OwnedLexToken> {
    let mut out = Vec::with_capacity(tokens.len());
    let mut cursor = 0usize;
    for range in &occurrences.ranges {
        out.extend_from_slice(&tokens[cursor..range.start]);
        out.extend(crate::lexer::synthetic_phrase_tokens(replacement));
        cursor = range.end;
    }
    out.extend_from_slice(&tokens[cursor..]);
    out
}

fn rewrite_borrow_static_condition(condition: &[OwnedLexToken], ability: &str) -> Option<String> {
    match preprocess_grammar::parse_borrow_static_condition_surface_tokens(condition, ability)? {
        preprocess_grammar::BorrowStaticConditionSurface::ExiledWithAbility {
            subject,
            tail,
            source_noun,
        } => {
            let tail = source_noun
                .map(|noun| format!("exiled with this {noun}"))
                .unwrap_or(tail);
            Some(format!("there is {subject} {tail} with {ability}"))
        }
        preprocess_grammar::BorrowStaticConditionSurface::HasAbility { subject } => {
            Some(format!("there is {subject} with {ability}"))
        }
        preprocess_grammar::BorrowStaticConditionSurface::InZone {
            plural,
            subject,
            zone_tail,
        } => {
            let intro = if plural { "there are" } else { "there is" };
            Some(format!("{intro} {subject} in {zone_tail}"))
        }
    }
}

/// A borrowed-ability static sentence, rewritten to its canonical "as long
/// as there is ..." form; the sentence text as rendered otherwise.
fn borrow_condition_is_anaphoric(sentence: &[OwnedLexToken]) -> bool {
    let Some(preprocess_grammar::BorrowStaticSentenceSurfaceTokens::Leading { condition, .. }) =
        preprocess_grammar::parse_borrow_static_sentence_surface_tokens(sentence)
    else {
        return false;
    };
    let words = crate::lexer::parser_token_word_refs(condition);
    let subject_start = usize::from(words.first() == Some(&"if"));
    matches!(
        words.get(subject_start).copied(),
        Some("it" | "that" | "the")
    )
}

fn rewrite_borrow_static_sentence(sentence: &[OwnedLexToken]) -> String {
    let rendered = || render_token_slice(sentence).trim().to_string();
    let Some(ability) = find_borrow_ability_source_phrase(sentence) else {
        return rendered();
    };
    let rendered_slice = |slice: &[OwnedLexToken]| render_token_slice(slice).trim().to_string();
    match preprocess_grammar::parse_borrow_static_sentence_surface_tokens(sentence) {
        Some(preprocess_grammar::BorrowStaticSentenceSurfaceTokens::Leading {
            condition,
            consequence,
        }) => rewrite_borrow_static_condition(condition, ability)
            .map(|rewritten| format!("as long as {rewritten}, {}", rendered_slice(consequence)))
            .unwrap_or_else(rendered),
        Some(preprocess_grammar::BorrowStaticSentenceSurfaceTokens::Trailing {
            prefix,
            condition,
        }) => rewrite_borrow_static_condition(condition, ability)
            .map(|rewritten| format!("{} as long as {rewritten}", rendered_slice(prefix)))
            .unwrap_or_else(rendered),
        None => rendered(),
    }
}

/// "The same is true for ..." sentences expanded into one sentence per
/// target, over the stage text's tokens — tokenized once for the whole line.
/// "If you cast a spell this way, mana of any type can be spent to cast it."
/// (Bloodsoaked Insight) restates the rider the permission grammar already
/// reads as "Mana of any type can be spent to cast spells this way."
/// "Your commander costs {1} less to cast for each time it's been cast from
/// the command zone this game." (Myth Unbound): the commander-spell cost
/// modifier with the commander-tax history count spelled out.
fn rewrite_commander_cost_subject_line(text: &str) -> String {
    let Some(rest) = text.strip_prefix("your commander costs ") else {
        return text.to_string();
    };
    // "it" stays the commander spell being cast: its own command-zone cast
    // count, not the sum over every commander you own (partners).
    format!("commander spells you own cost {rest}")
}

/// "As long as ..., you may cast the exiled card, and mana of any type can be
/// spent to cast that spell." (Null Summoner): a standing permission over the
/// card this permanent's own ability exiled (CR 607.2a), in the linked-exile
/// wording the source-exiled permission grammar reads.
fn rewrite_static_cast_the_exiled_card_line(text: &str) -> String {
    const PERMISSION: &str =
        "you may cast the exiled card, and mana of any type can be spent to cast that spell";
    if !text.contains("as long as ") || !text.trim_end_matches('.').ends_with(PERMISSION) {
        return text.to_string();
    }
    text.replacen(
        PERMISSION,
        "you may cast cards exiled with this creature, and mana of any type can be spent to cast those spells",
        1,
    )
}

/// "If you control an Employee, a Performer, or a Robot, ... If you control
/// all three, ..." (Done for the Day): the later "all three" / "both" names
/// every alternative of the earlier control list at once, so it is spelled
/// out as one control requirement per listed permanent.
fn rewrite_control_all_listed_line(text: &str) -> String {
    const ANAPHORS: &[(&str, usize)] = &[
        ("if you control all three", 3),
        ("if you control both", 2),
    ];
    let lower = text.to_ascii_lowercase();
    let Some((anaphor_at, anaphor, count)) = ANAPHORS
        .iter()
        .filter_map(|(anaphor, count)| lower.find(anaphor).map(|at| (at, *anaphor, *count)))
        .min_by_key(|(at, _, _)| *at)
    else {
        return text.to_string();
    };
    // The anaphor must close its own clause ("all three, ...").
    if !lower[anaphor_at + anaphor.len()..].starts_with(',') {
        return text.to_string();
    }
    const HEAD: &str = "if you control ";
    let Some(list_start) = lower[..anaphor_at].rfind(HEAD).map(|at| at + HEAD.len()) else {
        return text.to_string();
    };
    // Items: "an employee", "a performer", "or a robot" — the list ends at
    // its "or" item; a two-item list is "a x or a y".
    let mut items = Vec::new();
    let mut rest = &text[list_start..anaphor_at];
    let mut first = true;
    loop {
        let Some(comma) = rest.find(", ") else {
            return text.to_string();
        };
        let item = &rest[..comma];
        rest = &rest[comma + 2..];
        let item_lower = item.to_ascii_lowercase();
        if first && count == 2 {
            let Some(or_at) = item_lower.find(" or ") else {
                return text.to_string();
            };
            items.push(item[..or_at].to_string());
            items.push(item[or_at + 4..].to_string());
            break;
        }
        first = false;
        if item_lower.starts_with("or ") {
            items.push(item[3..].to_string());
            break;
        }
        items.push(item.to_string());
        if items.len() > count {
            return text.to_string();
        }
    }
    if items.len() != count
        || !items.iter().all(|item| {
            let item = item.to_ascii_lowercase();
            item.starts_with("a ") || item.starts_with("an ")
        })
    {
        return text.to_string();
    }
    let requirement = items
        .iter()
        .map(|item| format!("you control {item}"))
        .collect::<Vec<_>>()
        .join(" and ");
    format!(
        "{}if {requirement}{}",
        &text[..anaphor_at],
        &text[anaphor_at + anaphor.len()..]
    )
}

fn rewrite_any_type_cast_rider_line(text: &str) -> String {
    text.replace(
        "if you cast a spell this way, mana of any type can be spent to cast it",
        "mana of any type can be spent to cast spells this way",
    )
}

/// "you recruit" (The Queen of Dale): the keyword action spelled out as its
/// reminder text so the ordinary draw/discard/create grammar executes it.
/// Rewrite gendered personal pronouns that Oracle text uses for named legendary
/// characters ("he gets +1/+1") onto the neutral object pronoun the grammar
/// understands. Possessives ("his", "her") are left alone: "her" is ambiguous
/// and both carry authored source surfaces elsewhere. The object pronoun
/// "him" is left alone for the same reason as "her" — the operand grammar
/// reads `it | him | her` directly, and rewriting only the masculine form
/// erased the authored surface that the feminine one keeps.
fn personal_pronoun_replacement(core: &str, opens_activated_effect: bool) -> Option<&'static str> {
    match core {
        // The effect-opening pronoun names the ability's source, not a cost object.
        "he" | "she" if opens_activated_effect => Some("this"),
        "he" | "she" => Some("it"),
        "he's" | "she's" => Some("it's"),
        "himself" | "herself" => Some("itself"),
        _ => None,
    }
}

/// Contextual recognition may revisit the authored stream to recover a card
/// name. Retain the same pronoun vocabulary as preprocessing without rendering
/// and re-lexing that stream or replacing its original source spans.
pub(super) fn rewrite_personal_pronouns_tokens(tokens: &[OwnedLexToken]) -> Vec<OwnedLexToken> {
    let dies_return_objects = dies_trigger_return_object_pronoun_range(tokens);
    let mut previous_ends_activation_cost = false;
    tokens
        .iter()
        .enumerate()
        .map(|(index, token)| {
            // Same referent rule as `rewrite_dies_trigger_object_pronouns_line`.
            if dies_return_objects
                .as_ref()
                .is_some_and(|range| range.contains(&index))
                && let Some(word) = token.as_word()
            {
                let lower = word.to_ascii_lowercase();
                let next_is_owner = tokens
                    .get(index + 1)
                    .and_then(|next| next.as_word())
                    .is_some_and(|next| next.to_ascii_lowercase().starts_with("owner"));
                let replacement = match lower.as_str() {
                    "him" => Some("it"),
                    "her" | "his" if next_is_owner => Some("its"),
                    "her" => Some("it"),
                    _ => None,
                };
                if let Some(replacement) = replacement {
                    previous_ends_activation_cost = false;
                    return OwnedLexToken::word(replacement, token.span);
                }
            }
            // The text pass leaves quote-adjacent words untouched, including
            // literal names such as `named "He"`.
            let quote_adjacent = index
                .checked_sub(1)
                .and_then(|previous| tokens.get(previous))
                .is_some_and(|previous| previous.kind == TokenKind::Quote)
                || tokens
                    .get(index + 1)
                    .is_some_and(|next| next.kind == TokenKind::Quote);
            let replacement = (!quote_adjacent)
                .then(|| {
                    token.as_word().and_then(|word| {
                        personal_pronoun_replacement(
                            &word.to_ascii_lowercase(),
                            previous_ends_activation_cost,
                        )
                    })
                })
                .flatten();
            previous_ends_activation_cost = token.kind == TokenKind::Colon;
            replacement.map_or_else(
                || token.clone(),
                |word| OwnedLexToken::word(word, token.span),
            )
        })
        .collect()
}

/// A plural card name ("The Notary Hobbits enter") takes plural agreement and
/// plural self pronouns ("if they're not a token, create ... copies of
/// them"). Once the self reference has become `this` and the plural verb
/// proves the name is plural, rewrite that line's plural pronouns onto the
/// singular self reference the grammar reads.
fn rewrite_plural_self_reference_line(text: &str, subjects: &[&str]) -> String {
    let verbs = subjects.iter().filter(|subject| !subject.trim().is_empty()).flat_map(|subject| {
        ["enter", "attack", "die", "block"].map(|verb| format!("{} {verb}", subject.to_ascii_lowercase()))
    }).collect::<Vec<_>>();
    let Some(verb) = verbs.iter().find(|verb| {
        text.match_indices(verb.as_str()).any(|(index, _)| {
            let end = index + verb.len();
            let preceding = text[..index].split_whitespace().last();
            (index == 0 || !text[..index].ends_with(|ch: char| ch.is_ascii_alphabetic()))
                && !matches!(preceding, Some("have" | "can" | "would" | "may" | "let" | "a" | "an"))
                && !text[end..].starts_with(|ch: char| ch.is_ascii_alphabetic())
        })
    }) else {
        return text.to_string();
    };
    let singular = format!("{verb}s");
    let mut agreed = text.replacen(verb.as_str(), &singular, 1);
    // The same plural name later in the line keeps plural agreement too
    // ("until Cloak and Dagger leave the battlefield").
    for subject in subjects.iter().filter(|subject| !subject.trim().is_empty()) {
        let subject = subject.to_ascii_lowercase();
        agreed = agreed.replace(
            &format!("{subject} leave the battlefield"),
            &format!("{subject} leaves the battlefield"),
        );
    }
    let mut rewritten = Vec::new();
    for word in agreed.split(' ') {
        let trailing_len = word.len()
            - word
                .trim_end_matches(|ch: char| matches!(ch, ',' | '.' | ';' | ':'))
                .len();
        let (core, trailing) = word.split_at(word.len() - trailing_len);
        let replacement = match core {
            "they're" => Some("it's"),
            "they" => Some("it"),
            "them" => Some("it"),
            "their" => Some("its"),
            _ => None,
        };
        match replacement {
            Some(replacement) => rewritten.push(format!("{replacement}{trailing}")),
            None => rewritten.push(word.to_string()),
        }
    }
    rewritten.join(" ")
}

/// "It has flying and is an Angel in addition to its other types." (Valkyrie's
/// Call): the elided subject of the second predicate is the same object, so
/// the type addition is its own characteristic change ("it's an Angel ..."),
/// not a quoted static ability granted to it.
fn rewrite_has_and_is_type_addition_line(text: &str) -> String {
    const TAIL: &str = " in addition to its other types.";
    let Some(has_at) = text.find(". it has ") else {
        return text.to_string();
    };
    let sentence_start = has_at + 2;
    let sentence = &text[sentence_start..];
    let Some(tail_at) = sentence.find(TAIL) else {
        return text.to_string();
    };
    let clause = &sentence[..tail_at];
    let Some(is_at) = clause.find(" and is a") else {
        return text.to_string();
    };
    let granted = &clause["it has ".len()..is_at];
    if granted.is_empty() || granted.contains(['"', '.']) || granted.contains(" and ") {
        return text.to_string();
    }
    let type_phrase = &clause[is_at + " and is ".len()..];
    format!(
        "{}it has {granted} and it's {type_phrase}{}",
        &text[..sentence_start],
        &sentence[tail_at..]
    )
}

/// Token range of the first sentence of "When <source> dies, return her/him
/// ..." starting at "return", where the object pronouns name the dead card.
fn dies_trigger_return_object_pronoun_range(
    tokens: &[OwnedLexToken],
) -> Option<std::ops::Range<usize>> {
    if !tokens
        .first()
        .and_then(|token| token.as_word())
        .is_some_and(|word| word.eq_ignore_ascii_case("when"))
    {
        return None;
    }
    let comma = tokens
        .iter()
        .position(|token| token.kind == TokenKind::Comma)?;
    let dies = tokens.get(comma.checked_sub(1)?)?.as_word()?;
    if !dies.eq_ignore_ascii_case("dies") || comma > 8 {
        return None;
    }
    let return_word = tokens.get(comma + 1)?.as_word()?;
    let object = tokens.get(comma + 2)?.as_word()?;
    if !return_word.eq_ignore_ascii_case("return")
        || !(object.eq_ignore_ascii_case("her") || object.eq_ignore_ascii_case("him"))
    {
        return None;
    }
    let end = tokens[comma..]
        .iter()
        .position(|token| token.kind == TokenKind::Period)
        .map_or(tokens.len(), |offset| comma + offset);
    Some(comma + 1..end)
}

/// "When Hellcat dies, return her to the battlefield under her owner's
/// control with a +1/+1 counter on her." In the card's own dies trigger the
/// object pronoun names the card that just died — the same referent the
/// neutral "it" carries (the triggering object, CR 400.7 / 603.10a) — not
/// the source as a new battlefield object.
/// "Exile Zuko, then return him to the battlefield under an opponent's
/// control." (Zuko, Conflicted): once the source is exiled, the personal
/// object pronoun names the exiled card — the referent the neutral "it"
/// carries in "Exile Sol'Kanar, then return it ..." — not the source as a
/// battlefield object (CR 400.7). The operand grammar reads a bare "him" /
/// "her" as the source, so read this one antecedent as "it".
fn rewrite_exile_self_then_return_pronoun_line(text: &str, subjects: &[&str]) -> String {
    for subject in subjects
        .iter()
        .map(|subject| subject.trim().to_ascii_lowercase())
        .filter(|subject| !subject.is_empty())
    {
        for pronoun in ["him", "her"] {
            // Only the return to another player's control: a transformed
            // return ("return him to the battlefield transformed under his
            // owner's control") keeps its authored pronoun surface.
            let pattern = format!(
                "exile {subject}, then return {pronoun} to the battlefield under an opponent's control"
            );
            let Some(at) = text.find(pattern.as_str()) else {
                continue;
            };
            if at > 0 && text[..at].ends_with(|ch: char| ch.is_ascii_alphanumeric()) {
                continue;
            }
            let pronoun_at = at + pattern.len()
                - " to the battlefield under an opponent's control".len()
                - pronoun.len();
            return format!(
                "{}it{}",
                &text[..pronoun_at],
                &text[pronoun_at + pronoun.len()..]
            );
        }
    }
    text.to_string()
}

fn rewrite_dies_trigger_object_pronouns_line(text: &str) -> String {
    let Some(rest) = text.strip_prefix("when this dies, ") else {
        return text.to_string();
    };
    if !rest.starts_with("return her ") && !rest.starts_with("return him ") {
        return text.to_string();
    }
    let words: Vec<&str> = rest.split(' ').collect();
    let mut rewritten = Vec::with_capacity(words.len());
    for (index, word) in words.iter().enumerate() {
        let trailing_len = word.len()
            - word
                .trim_end_matches(|ch: char| matches!(ch, ',' | '.' | ';' | ':'))
                .len();
        let (core, trailing) = word.split_at(word.len() - trailing_len);
        let next = words.get(index + 1).copied().unwrap_or("");
        let replacement = match core {
            "him" => Some("it"),
            "her" | "his" if trailing.is_empty() && next.starts_with("owner") => Some("its"),
            "her" => Some("it"),
            _ => None,
        };
        match replacement {
            Some(replacement) => rewritten.push(format!("{replacement}{trailing}")),
            None => rewritten.push((*word).to_string()),
        }
    }
    format!("when this dies, {}", rewritten.join(" "))
}

fn rewrite_personal_pronouns_line(text: &str) -> String {
    let words: Vec<&str> = text.split(' ').collect();
    if !words.iter().any(|word| {
        matches!(
            word.trim_end_matches(|ch: char| matches!(ch, ',' | '.' | ';' | ':')),
            "he" | "she" | "he's" | "she's" | "himself" | "herself"
        )
    }) {
        return text.to_string();
    }
    let mut rewritten = Vec::with_capacity(words.len());
    let mut previous_ends_activation_cost = false;
    for word in words {
        let trailing_len = word.len()
            - word
                .trim_end_matches(|ch: char| matches!(ch, ',' | '.' | ';' | ':'))
                .len();
        let (core, trailing) = word.split_at(word.len() - trailing_len);
        let opens_activated_effect = previous_ends_activation_cost;
        previous_ends_activation_cost = trailing.contains(':');
        let replacement = personal_pronoun_replacement(core, opens_activated_effect);
        match replacement {
            Some(replacement) => rewritten.push(format!("{replacement}{trailing}")),
            None => rewritten.push(word.to_string()),
        }
    }
    rewritten.join(" ")
}

/// "Counter that spell unless its controller pays {4} instead if this spell
/// was cast using teamwork." names its spell-label condition after the
/// replacement action. The leading form ("If this spell was cast using
/// teamwork, counter that spell ... instead.") is the shape the statement
/// grammar reads as a self replacement of the preceding sentence, so move the
/// condition to the front of that sentence.
/// "if this land would enter, instead sacrifice each other permanent named
/// sheltered valley you control, then put this land onto the battlefield."
/// (Sheltered Valley) is a self entry replacement whose program runs before
/// the permanent enters (CR 614.1c, 614.12) — exactly the "as this land
/// enters, <program>." form. Rewrite it to that form; the returned flag keeps
/// the authored "instead" surface for rendering. Also accepts
/// "..., <program> instead, then put ...".
fn rewrite_entry_instead_then_put_line(text: &str) -> (String, bool) {
    let unchanged = || (text.to_string(), false);
    let Some(rest) = text.strip_prefix("if this ") else {
        return unchanged();
    };
    let Some(would_idx) = rest.find(" would enter") else {
        return unchanged();
    };
    let subject = &rest[..would_idx];
    if subject.is_empty() || subject.contains([',', '.']) {
        return unchanged();
    }
    let after = &rest[would_idx + " would enter".len()..];
    let after = after.strip_prefix(" the battlefield").unwrap_or(after);
    let Some(after) = after.strip_prefix(", ") else {
        return unchanged();
    };
    let body = after.trim_end().trim_end_matches('.');
    let tail = format!(", then put this {subject} onto the battlefield");
    let Some(program) = body.strip_suffix(tail.as_str()) else {
        return unchanged();
    };
    let program = if let Some(program) = program.strip_prefix("instead ") {
        program
    } else if let Some(program) = program.strip_suffix(" instead") {
        program
    } else {
        return unchanged();
    };
    if program.is_empty() || program.contains('.') {
        return unchanged();
    }
    (format!("as this {subject} enters, {program}."), true)
}

/// "When this Aura enters attached to a creature, each other nontoken
/// creature you control becomes a copy of that creature." (Infinite
/// Reflection): an Aura on the battlefield is always attached (CR
/// 704.5m), so the trigger event is its entry; "that creature" is the object
/// it is attached to, not the entering source, and "each other" is relative
/// to that object. Read it as "enchanted <noun>" with the same identity
/// exclusion "other than enchanted creature" carries. (An Equipment can enter
/// unattached, so its "enters attached" stays a real event condition.)
fn rewrite_enters_attached_trigger_line(text: &str) -> String {
    let unchanged = || text.to_string();
    let lower = text.to_ascii_lowercase();
    let Some(rest) = lower.strip_prefix("when this ") else {
        return unchanged();
    };
    let (subject, attached_word) = if rest.starts_with("aura ") {
        ("aura", "enchanted")
    } else {
        return unchanged();
    };
    let after_subject = &rest[subject.len()..];
    let Some(after_attached) = after_subject
        .strip_prefix(" enters attached to a ")
        .or_else(|| after_subject.strip_prefix(" enters attached to an "))
    else {
        return unchanged();
    };
    let Some(comma) = after_attached.find(", ") else {
        return unchanged();
    };
    let noun = &after_attached[..comma];
    if noun.is_empty() || noun.contains(' ') {
        return unchanged();
    }
    let body_start = lower.len() - after_attached.len() + comma + 2;
    let body = &lower[body_start..];
    let sentence_end = body.find('.').unwrap_or(body.len());
    let (sentence, tail) = body.split_at(sentence_end);
    let anaphor = format!("that {noun}");
    if !sentence.split(' ').collect::<Vec<_>>().windows(2).any(|pair| {
        pair[0] == "that" && pair[1].trim_end_matches([',', ';']) == noun
    }) {
        return unchanged();
    }
    let attached = format!("{attached_word} {noun}");
    let mut sentence = sentence.replace(anaphor.as_str(), attached.as_str());
    for quantifier in ["each other ", "all other "] {
        if let Some(at) = sentence.find(quantifier) {
            let subject_start = at + quantifier.len();
            let verb = [" becomes ", " become "]
                .iter()
                .filter_map(|verb| sentence[subject_start..].find(verb))
                .min();
            if let Some(verb) = verb {
                let verb_at = subject_start + verb;
                sentence = format!(
                    "{}{}{} other than {attached}{}",
                    &sentence[..at],
                    &quantifier[..quantifier.len() - "other ".len()],
                    &sentence[subject_start..verb_at],
                    &sentence[verb_at..],
                );
            }
            break;
        }
    }
    format!("when this {subject} enters, {sentence}{tail}")
}

/// "At the beginning of your upkeep, this deals 2 damage to each opponent.
/// This ability triggers only if this is on the battlefield or if this is in
/// your graveyard and you control a Giant." (Quakebringer): the trailing
/// trigger condition is the ability's trigger-time gate, read as the
/// intervening "if" of the same trigger so the source-location alternatives
/// also decide the zones the ability functions from (CR 113.6). The boolean
/// reports the rewrite: the line's facts then mark that condition as checked
/// only when the trigger event happens, never again on resolution.
fn rewrite_trailing_trigger_only_if_line(text: &str) -> (String, bool) {
    const MARKER: &str = ". this ability triggers only if ";
    let unchanged = || (text.to_string(), false);
    let Some(marker_idx) = text.find(MARKER) else {
        return unchanged();
    };
    let tail = &text[marker_idx + MARKER.len()..];
    let Some(condition) = tail.strip_suffix('.').or(Some(tail)) else {
        return unchanged();
    };
    let condition = condition.trim();
    if condition.is_empty() || condition.contains(". ") || condition.contains('"') {
        return unchanged();
    }
    let head = &text[..marker_idx];
    if !(head.starts_with("at ") || head.starts_with("when ") || head.starts_with("whenever ")) {
        return unchanged();
    }
    let Some(comma_idx) = head.find(", ") else {
        return unchanged();
    };
    let intro = &head[..comma_idx];
    let body = head[comma_idx + 2..].trim();
    if body.is_empty() || body.starts_with("if ") || intro.contains(". ") {
        return unchanged();
    }
    (format!("{intro}, if {condition}, {body}."), true)
}

/// `Distribute N counters among permanents you control. If they aren't
/// creatures, tap them and they become 0/0 creatures in addition to their
/// other types.` (Rouse): the condition and instructions apply to each
/// recipient separately, the per-object form the complete reader owns.
/// `cards exiled by it` / `exiled by <this card>`: the custom spelling of
/// the linked-exile relation `exiled with <source>` (CR 607.2a).
fn rewrite_exiled_by_source_line(text: &str, names: &[&str]) -> String {
    let lower = text.to_ascii_lowercase();
    if !lower.contains("exiled by ") {
        return text.to_string();
    }
    let mut referents: Vec<String> = vec!["it".into(), "this ".into()];
    for name in names {
        let name = name.trim().to_ascii_lowercase();
        if !name.is_empty() { referents.push(name); }
    }
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.to_ascii_lowercase().find("exiled by ") {
        let after = &rest[at + "exiled by ".len()..];
        let after_lower = after.to_ascii_lowercase();
        let source_ref = referents.iter().any(|referent| {
            after_lower.starts_with(referent.as_str())
                && (referent.ends_with(' ')
                    || after_lower[referent.len()..].chars().next().is_none_or(|ch| !ch.is_alphanumeric()))
        });
        out.push_str(&rest[..at]);
        out.push_str(if source_ref { "exiled with " } else { &rest[at..at + "exiled by ".len()] });
        rest = after;
    }
    out.push_str(rest);
    out
}

fn rewrite_distributed_recipients_type_condition_line(text: &str) -> String {
    let lower = text.to_ascii_lowercase();
    if !lower.contains("distribute ") {
        return text.to_string();
    }
    let Some(start) = ["if they aren't creatures, ", "if they aren’t creatures, ", "if they arent creatures, "]
        .iter()
        .find_map(|marker| lower.find(marker).map(|index| (index, marker.len())))
    else {
        return text.to_string();
    };
    let (index, marker_len) = start;
    let end = lower[index..].find('.').map_or(lower.len(), |offset| index + offset);
    let body = &lower[index + marker_len..end];
    let mut rewritten = format!(" {body} ");
    for (from, to) in [
        (" them ", " it "),
        (" they become ", " it becomes "),
        (" they get ", " it gets "),
        (" they gain ", " it gains "),
        (" creatures in addition to their other types ", " creature in addition to its other types "),
        (" their ", " its "),
    ] {
        rewritten = rewritten.replace(from, to);
    }
    // "they become 0/0 creatures" -> "it becomes a 0/0 creature".
    let rewritten = match rewritten.find(" it becomes ") {
        Some(at) if rewritten[at + " it becomes ".len()..].starts_with(|ch: char| ch.is_ascii_digit()) => {
            format!("{} it becomes a {}", &rewritten[..at], &rewritten[at + " it becomes ".len()..])
        }
        _ => rewritten,
    };
    format!(
        "{}for each of those permanents that isn't a creature, {}{}",
        &text[..index],
        rewritten.trim(),
        &text[end..]
    )
}

fn rewrite_trailing_instead_if_spell_label_line(text: &str) -> String {
    const MARKER: &str = " instead if this spell ";
    let Some(marker_idx) = text.find(MARKER) else {
        return text.to_string();
    };
    let sentence_start = text[..marker_idx].rfind(". ").map_or(0, |idx| idx + 2);
    let action = text[sentence_start..marker_idx].trim();
    let after_marker = &text[marker_idx + MARKER.len()..];
    let Some(period_rel) = after_marker.find('.') else {
        return text.to_string();
    };
    let predicate = after_marker[..period_rel].trim();
    let rest = &after_marker[period_rel..];
    if action.is_empty()
        || predicate.is_empty()
        || action.starts_with("if ")
        || action.contains(", ")
        || predicate.contains(", ")
    {
        return text.to_string();
    }
    format!(
        "{}if this spell {predicate}, {action} instead{rest}",
        &text[..sentence_start]
    )
}

fn expand_recruit_keyword_line(text: &str) -> String {
    const KEYWORD: &str = "recruit";
    const EXPANSION: &str = "draw a card, then discard a card. if you discarded a nonland card this way, create a 1/1 white human soldier creature token";
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(idx) = rest.find(KEYWORD) {
        let before = &rest[..idx];
        let tail = &rest[idx + KEYWORD.len()..];
        let word_start = before
            .chars()
            .last()
            .is_none_or(|ch| !ch.is_ascii_alphanumeric());
        let word_end = tail
            .chars()
            .next()
            .is_none_or(|ch| !ch.is_ascii_alphanumeric());
        // "Freedom Fighter Recruit's power ..." names a card, not the
        // keyword action.
        let possessive = tail.starts_with('\'') || tail.starts_with('\u{2019}');
        // A trigger's subject can itself end in "Recruit". The keyword
        // action has no object and cannot introduce an "enters" predicate.
        let subject = tail.split_whitespace().next().is_some_and(|word| {
            matches!(word.trim_end_matches([',', '.']), "enter" | "enters")
        });
        if word_start && word_end && !possessive && !subject {
            let trimmed = before.trim_end();
            if let Some(without_you) = trimmed.strip_suffix("you")
                && without_you
                    .chars()
                    .last()
                    .is_none_or(|ch| !ch.is_ascii_alphanumeric())
            {
                out.push_str(without_you);
                if !without_you.is_empty() && !without_you.ends_with(' ') {
                    out.push(' ');
                }
            } else {
                out.push_str(before);
            }
            out.push_str(EXPANSION);
        } else {
            out.push_str(&rest[..idx + KEYWORD.len()]);
        }
        rest = tail;
    }
    out.push_str(rest);
    out
}

fn expand_borrow_ability_line(text: &str) -> String {
    let Some(tokens) = stage_tokens(text) else {
        return text.trim().to_string();
    };
    let Some(document) = preprocess_grammar::parse_preprocess_sentence_list_tokens(&tokens) else {
        return rewrite_borrow_static_sentence(&tokens);
    };
    if document.sentences.len() < 2 {
        return rewrite_borrow_static_sentence(&tokens);
    }

    let mut expanded: Vec<String> = Vec::new();
    let mut expanded_tokens: Vec<Vec<OwnedLexToken>> = Vec::new();
    for sentence in document.sentences {
        if let Some(same_is_true) = preprocess_grammar::parse_same_is_true_surface_tokens(sentence)
            && let Some(base_sentence) = expanded_tokens.last().cloned()
        {
            let targets = same_is_true.targets;
            if !targets.is_empty() {
                if let Some(source_phrase) = find_borrow_ability_source_phrase(&base_sentence)
                    && let Some(occurrences) =
                        preprocess_grammar::parse_borrow_phrase_occurrences_tokens(
                            &base_sentence,
                            source_phrase,
                        )
                {
                    // "At the beginning of each upkeep, creatures you control
                    // gain flying ... . The same is true for fear, ..."
                    // (Concerted Effort): one triggered ability whose
                    // instruction is repeated per keyword, so each repetition
                    // continues the same trigger rather than restating it. An
                    // intervening "if" after the trigger stays per repetition.
                    let shared_trigger_len = shared_trigger_prefix_len(&base_sentence);
                    for target in &targets {
                        let replaced = apply_borrow_phrase_occurrences(
                            &base_sentence,
                            &occurrences,
                            target.as_str(),
                        );
                        let instruction = match shared_trigger_len {
                            Some(len) if replaced.len() > len => &replaced[len..],
                            _ => &replaced[..],
                        };
                        expanded.push(rewrite_borrow_static_sentence(instruction));
                        expanded_tokens.push(replaced);
                    }
                    continue;
                }

                if let Some((_subject, predicate)) =
                    split_same_is_true_subject_predicate(&base_sentence)
                {
                    for target in &targets {
                        expanded.push(format!("{} {}", target.trim(), predicate));
                        let mut tokens = crate::lexer::synthetic_phrase_tokens(target.trim());
                        tokens.extend(crate::lexer::synthetic_phrase_tokens(&predicate));
                        expanded_tokens.push(tokens);
                    }
                    continue;
                }
            }
        }

        // A follow-up sentence whose condition names an object from the
        // previous sentence ("If the creature you control has trample, ...")
        // is a resolution-time check on that object, not a static condition.
        if !expanded.is_empty() && borrow_condition_is_anaphoric(sentence) {
            expanded.push(render_token_slice(sentence).trim().to_string());
        } else {
            expanded.push(rewrite_borrow_static_sentence(sentence));
        }
        expanded_tokens.push(sentence.to_vec());
    }

    let mut joined = expanded.join(". ");
    if document.terminal_period {
        joined.push('.');
    }
    joined
}

fn rewrite_vote_count_followups_line(text: &str) -> String {
    fn rewrite_vote_count_sentence(sentence: &[OwnedLexToken]) -> String {
        let trimmed = render_token_slice(sentence).trim().to_string();
        match preprocess_grammar::parse_vote_count_rewrite_surface_tokens(sentence) {
            Some(preprocess_grammar::VoteCountRewriteSurface::DrawForEachVote { vote }) => {
                format!("For each {vote} vote, draw a card")
            }
            Some(preprocess_grammar::VoteCountRewriteSurface::SharedSubjectPair {
                subject,
                first_action,
                first_vote,
                second_action,
                second_vote,
            }) => {
                let first = format!("{subject} {first_action}");
                let second = format!("{subject} {second_action}");
                format!(
                    "For each {first_vote} vote, {}. For each {second_vote} vote, {}",
                    first.trim(),
                    second.trim()
                )
            }
            Some(preprocess_grammar::VoteCountRewriteSurface::TrailingForEach { head, vote }) => {
                format!("For each {vote} vote, {head}")
            }
            None => trimmed,
        }
    }

    let Some(tokens) = stage_tokens(text) else {
        return text.to_string();
    };
    let Some(document) = preprocess_grammar::parse_preprocess_sentence_list_tokens(&tokens) else {
        return text.to_string();
    };
    let rewritten = document
        .sentences
        .into_iter()
        .map(rewrite_vote_count_sentence)
        .collect::<Vec<_>>()
        .join(". ");
    if document.terminal_period && !rewritten.is_empty() {
        format!("{rewritten}.")
    } else {
        rewritten
    }
}

const COPY_THEN_CAST: &str = "you may copy the exiled card and cast the copy without paying its mana cost";
const CAST_A_COPY: &str = "you may cast a copy of the exiled card without paying its mana cost";

/// A character map cannot express a moved clause or a one-to-many operator.
/// Recover the source spans for these productions only when replaying the
/// production yields exactly the parser's input. This records dependencies,
/// never claims. Every output word still needs its own committed reader.
fn expansion_origins(
    before: &NormalizedLine,
    after: &str,
    original_tokens: &[OwnedLexToken],
    output: &[OwnedLexToken],
    line: usize,
) -> Vec<crate::TextSpan> {
    use crate::word_claims::authored_word_pieces;
    let input = before.normalized.as_str();
    // Case, punctuation and pronoun edits retain the regular character map.
    if !["would enter", "recruit", COPY_THEN_CAST, "mana of any type", "your commander costs",
        "control all three", "control both", "enters attached", "triggers only if",
        "when it enters", "the last is removed", "tap any number of creatures",
        "vote", "the same is true for", "as long as"].iter().any(|marker| input.contains(marker))
    {
        return Vec::new();
    }
    // A name substitution or label removal creates a distinct intermediate
    // stage. Otherwise the normalization input already has the right spans.
    let intermediate;
    let source = if input.eq_ignore_ascii_case(&before.original) {
        original_tokens
    } else {
        intermediate = stage_tokens(input).unwrap_or_default();
        &intermediate
    };
    let src = authored_word_pieces(source);
    let dst = authored_word_pieces(output);
    if dst.is_empty() { return Vec::new(); }
    let words: Vec<_> = src.iter().map(|(_, w)| w.as_str()).collect();
    let mut operator = vec![false; src.len()];
    let mut mark = |phrase: &[&str]| {
        if let Some(i) = words.windows(phrase.len()).position(|w| w == phrase) {
            operator[i..i+phrase.len()].fill(true);
        }
    };
    // Only structural words can change or disappear. Match all remaining
    // operands one-to-one, including repeated occurrences, below.
    let canonical = |s: &str| rewrite_vote_count_followups_line(s);
    let rewritten = |s: String| s != input && canonical(&s) == after;
    if input.starts_with("tap any number of creatures")
        && described_vehicle_activation(input, after)
    {
        // The expansion inserts "other untapped" and can remove a rules
        // explanation. Retain one-to-one origins for the payment words.
        mark(&["or", "greater"]);
    } else if words.ends_with(&["when", "it", "enters"])
        && rewritten(reminder_actions::front_postposed_entry_trigger(input))
    {
        // The reordered trigger replaces only "it" with "this permanent".
        // Its condition and effect must survive word for word.
        operator[words.len() - 2] = true;
    } else if input.contains("would enter") && rewritten(rewrite_entry_instead_then_put_line(input).0) {
        mark(&["if"]);
        mark(&["would", "enter"]);
        mark(&["instead"]);
        mark(&["then", "put", "this"]);
        mark(&["onto", "the", "battlefield"]);
        // The entry grammar checks that both references have the same subject.
        if let Some(subject) = words.get(2) {
            mark(&["this", subject]);
        }
    } else if input.contains(COPY_THEN_CAST)
        && rewritten(input.replace(COPY_THEN_CAST, CAST_A_COPY))
    {
        // The copy operator moves ahead of its operand. Replay the
        // entire production, including the permission and cost rider.
        mark(&["and", "cast", "the", "copy"]);
    } else if input.contains("you recruit") && rewritten(expand_recruit_keyword_line(input)) {
        mark(&["you", "recruit"]);
    } else if input.contains("mana of any type") && rewritten(rewrite_any_type_cast_rider_line(input)) {
        mark(&["if", "you", "cast", "a", "spell", "this", "way"]);
        mark(&["to", "cast", "it"]);
    } else if rewritten(rewrite_commander_cost_subject_line(input)) {
        mark(&["your", "commander", "costs"]);
    } else if rewritten(rewrite_control_all_listed_line(input)) {
        mark(&["if", "you", "control", "all", "three"]);
        mark(&["if", "you", "control", "both"]);
    } else if rewritten(rewrite_enters_attached_trigger_line(input)) {
        mark(&["attached", "to", "a"]);
        mark(&["attached", "to", "an"]);
        if let Some(host) = words.get(7) {
            mark(&["that", host]);
        }
    } else if rewritten(rewrite_trailing_trigger_only_if_line(input).0) {
        mark(&["this", "ability", "triggers", "only", "if"]);
    } else if input.contains("vote") && canonical(input) == after {
        for sentence in crate::lexer::split_lexed_sentences(source) {
            use preprocess_grammar::VoteCountRewriteSurface::*;
            match preprocess_grammar::parse_vote_count_rewrite_surface_tokens(sentence) {
                Some(DrawForEachVote { vote }) => {
                    mark(&["you", "draw", "cards", "equal", "to", "the", "number", "of"]);
                    mark(&[&vote, "votes"]);
                }
                Some(SharedSubjectPair { first_vote, .. }) => mark(&[&first_vote, "vote", "and"]),
                _ => {}
            }
        }
    } else if rewritten(expand_borrow_ability_line(input)) {
        // "has <ability>" becomes "there is ... with <ability>".
        // A list separator becomes a sentence boundary. Each list element
        // must occur in the expanded instructions.
        if words.starts_with(&["if"]) && after.to_ascii_lowercase().starts_with("as long as there is ") {
            mark(&["if"]);
            // This source-exile production specifically binds the cards
            // exiled by delve. An unknown ability must stay an obligation.
            for link in ["with", "by"] {
                mark(&["was", "exiled", link, "this", "creatures", "delve", "ability"]);
            }
        }
        for sentence in crate::lexer::split_lexed_sentences(source) {
            if let Some(list) = preprocess_grammar::parse_same_is_true_surface_tokens(sentence) {
                mark(&["the", "same", "is", "true", "for"]);
                if let Some(last) = list.targets.last() {
                    let tail = crate::lexer::synthetic_phrase_tokens(last);
                    let mut phrase = vec!["and"];
                    phrase.extend(crate::lexer::parser_token_word_refs(&tail));
                    if let Some(i) = words.windows(phrase.len()).rposition(|w| w == phrase) {
                        operator[i] = true;
                    }
                }
                break;
            }
        }
    } else if !input.contains("the last is removed")
        || !rewritten(reminder_actions::bind_last_counter_reference(input))
    {
        // Resolving "the last" only inserts a gate and counter references.
        // Even the shorthand words must match the output one to one.
        return Vec::new();
    }

    let mut remaining = std::collections::HashMap::new();
    for (_, word) in &dst {
        *remaining.entry(word.as_str()).or_insert(0usize) += 1;
    }
    let mut origins = Vec::new();
    for ((span, word), structural) in src.iter().zip(operator) {
        if !structural {
            let count = remaining.entry(word.as_str()).or_default();
            if *count == 0 { continue; }
            *count -= 1;
        }
        let source_span = crate::TextSpan { line, ..*span };
        origins.push(crate::util::map_span_to_original(source_span, input, &before.original, &before.char_map));
    }
    origins
}

fn resized_char_map_for_rewrite(original_map: &[usize], previous: &str, normalized: &str) -> Vec<usize> {
    let before: Vec<_> = previous.chars().collect();
    let after: Vec<_> = normalized.chars().collect();
    // Lexical spacing around punctuation can separate initials ("A.B."
    // becomes "a. b."). Preserve every non-space character's exact origin
    // instead of interpolating offsets across the changed range.
    if original_map.len() == before.len()
        && before.iter().filter(|c| !c.is_whitespace()).eq(after.iter().filter(|c| !c.is_whitespace()))
    {
        let mut positions = before.iter().enumerate().filter(|(_, c)| !c.is_whitespace());
        let mut previous = 0;
        return after.iter().map(|ch| {
            if !ch.is_whitespace() {
                previous = positions.next().expect("same non-space characters").0;
            }
            original_map[previous]
        }).collect();
    }
    if let Some(mapped) = word_substitution_char_map(original_map, &before, &after) {
        return mapped;
    }
    if let Some(mapped) = separate_insertions_char_map(original_map, &before, &after) {
        return mapped;
    }
    let mut prefix = 0;
    while prefix < before.len().min(after.len()) && before[prefix] == after[prefix] { prefix += 1; }
    let mut suffix = 0;
    while suffix < before.len().min(after.len()) - prefix
        && before[before.len() - suffix - 1] == after[after.len() - suffix - 1] { suffix += 1; }
    let mut mapped = Vec::with_capacity(after.len());
    mapped.extend_from_slice(&original_map[..prefix.min(original_map.len())]);
    // Rewrites may insert or remove words in the middle of a line. The
    // unchanged suffix retains its original source positions and spelling.
    let middle_end = after.len() - suffix;
    // A pure insertion that extends the word before it ("attack" -> "attacks",
    // "leave" -> "leaves": agreement for a plural self-reference) belongs to
    // that word: map it onto the word's last character, so the rewritten
    // word still maps back to exactly the authored word.
    let inflects_previous_word = prefix > 0
        && prefix + suffix == before.len()
        && before[prefix - 1].is_alphanumeric()
        && after[prefix..middle_end].iter().all(|ch| ch.is_alphanumeric())
        && after.get(middle_end).is_none_or(|ch| !ch.is_alphanumeric());
    let fill = if inflects_previous_word {
        original_map.get(prefix - 1).copied()
    } else {
        original_map.get(prefix).copied()
    }
    .or_else(|| original_map.last().copied())
    .unwrap_or(0);
    mapped.resize(middle_end, fill);
    let source_suffix = before.len() - suffix;
    mapped.extend((source_suffix..before.len()).map(|i| original_map.get(i).copied().unwrap_or(fill)));
    mapped
}

/// The char map for a rewrite that edits short runs at two or more separate
/// places (a card name replaced by "this", spaced closing quotes). A single
/// prefix/suffix diff would fill everything between the first and last edit
/// with one position; aligning each run keeps the text between edits at its
/// authored positions, and a replaced run maps onto the run it replaced.
/// `None` when an edit is not short, and when there is only one edit (the
/// caller's diff is exact then).
fn separate_insertions_char_map(original_map: &[usize], before: &[char], after: &[char]) -> Option<Vec<usize>> {
    const MAX_RUN: usize = 24;
    const RESYNC: usize = 4;
    if before == after || original_map.len() != before.len() {
        return None;
    }
    let resyncs = |i: usize, j: usize| {
        let len = RESYNC.min(before.len() - i).min(after.len() - j);
        (i + len == before.len() && j + len == after.len() || len == RESYNC)
            && before[i..i + len] == after[j..j + len]
    };
    let (mut i, mut j, mut edits) = (0, 0, 0);
    let mut mapped = Vec::with_capacity(after.len());
    while j < after.len() || i < before.len() {
        if i < before.len() && j < after.len() && before[i] == after[j] {
            mapped.push(original_map[i]);
            i += 1;
            j += 1;
            continue;
        }
        // The smallest edit (removed, inserted) after which both sides agree.
        let (removed, inserted) = (1..=2 * MAX_RUN).find_map(|total| {
            (0..=total.min(MAX_RUN)).find_map(|inserted| {
                let removed = total - inserted;
                (removed <= MAX_RUN && i + removed <= before.len() && j + inserted <= after.len()
                    && resyncs(i + removed, j + inserted))
                    .then_some((removed, inserted))
            })
        })?;
        edits += 1;
        let fill = original_map.get(i).or(original_map.last()).copied().unwrap_or(0);
        mapped.extend((0..inserted).map(|k| {
            if removed == 0 { fill } else { original_map[i + k.min(removed - 1)] }
        }));
        i += removed;
        j += inserted;
    }
    (edits > 1).then_some(mapped)
}

/// The char map for a rewrite that only substitutes whole words in place:
/// personal pronouns ("he" -> "it", "his" -> "its", "they" -> "it") and verb
/// agreement ("attack" -> "attacks"), in any combination. Each replacement
/// word maps onto exactly the authored word it replaced (both endpoints), so
/// the rewritten word still maps back to that authored word's span. `None`
/// when the rewrite does anything else (inserts or removes words, reorders,
/// substitutes other words); the caller then keeps its coarse diff.
fn word_substitution_char_map(
    original_map: &[usize],
    before: &[char],
    after: &[char],
) -> Option<Vec<usize>> {
    fn words(chars: &[char]) -> Vec<std::ops::Range<usize>> {
        let mut ranges = Vec::new();
        let mut start = 0;
        for (index, ch) in chars.iter().enumerate() {
            if *ch == ' ' {
                ranges.push(start..index);
                start = index + 1;
            }
        }
        ranges.push(start..chars.len());
        ranges
    }
    fn split_trailing(word: &[char]) -> (&[char], &[char]) {
        let core_len = word.len()
            - word
                .iter()
                .rev()
                .take_while(|ch| matches!(ch, ',' | '.' | ';' | ':'))
                .count();
        word.split_at(core_len)
    }
    if before == after || original_map.len() != before.len() {
        return None;
    }
    let before_words = words(before);
    let after_words = words(after);
    if before_words.len() != after_words.len() {
        return None;
    }
    let mut mapped = Vec::with_capacity(after.len());
    for (index, (b, a)) in before_words.iter().zip(&after_words).enumerate() {
        if index > 0 {
            // The separating space maps to the authored separator.
            mapped.push(original_map[b.start - 1]);
        }
        let (b_word, a_word) = (&before[b.clone()], &after[a.clone()]);
        if b_word == a_word {
            mapped.extend_from_slice(&original_map[b.clone()]);
            continue;
        }
        let (b_core, b_trailing) = split_trailing(b_word);
        let (a_core, a_trailing) = split_trailing(a_word);
        let a_text: String = a_core.iter().collect();
        let substitution = b_trailing == a_trailing
            && !b_core.is_empty()
            && !a_core.is_empty()
            && (matches!(a_text.as_str(), "it" | "its" | "it's" | "itself" | "this")
                || a_core.starts_with(b_core)
                || b_core.starts_with(a_core));
        if !substitution {
            return None;
        }
        // Spread the replacement core over the authored core, keeping both
        // endpoints; the trailing punctuation maps one to one.
        let (b_len, a_len) = (b_core.len(), a_core.len());
        for j in 0..a_len {
            let offset = if a_len == 1 { 0 } else { j * (b_len - 1) / (a_len - 1) };
            mapped.push(original_map[b.start + offset]);
        }
        mapped.extend_from_slice(&original_map[b.start + b_len..b.end]);
    }
    (mapped.len() == after.len()).then_some(mapped)
}

/// "If X is 4 or more, do all of the above." (Multiple Choice): the earlier
/// "If X is N, ..." paragraphs repeat, in order, under this paragraph's own
/// condition. Each copy keeps its paragraph's sentences together, exactly as
/// the original paragraph parses.
fn expand_do_all_of_the_above_line<'a>(
    line: &str,
    previous_lines: impl Iterator<Item = &'a str>,
) -> Option<Vec<String>> {
    let trimmed = line.trim().trim_end_matches('.');
    let lower = trimmed.to_ascii_lowercase();
    let condition = lower.strip_suffix(", do all of the above")?;
    let threshold = condition.strip_prefix("if x is ")?.strip_suffix(" or more")?;
    if threshold.is_empty() || threshold.contains(' ') {
        return None;
    }
    let prefix = &trimmed[..condition.len()];
    let bodies = previous_lines
        .filter_map(|previous| {
            let previous = previous.trim();
            let lower = previous.to_ascii_lowercase();
            let rest = lower.strip_prefix("if x is ")?;
            let comma = rest.find(", ")?;
            let value = &rest[..comma];
            (!value.is_empty() && !value.contains(' '))
                .then(|| previous["if x is ".len() + comma + 2..].to_string())
        })
        .collect::<Vec<_>>();
    if bodies.is_empty() || bodies.len() > 7 {
        return None;
    }
    Some(bodies.into_iter().map(|body| format!("{prefix}, {body}")).collect())
}

/// "Exile this card from your graveyard: ... It gains this card's other
/// abilities." (Symbiote Spider-Man): the card's other printed abilities are
/// known from its own text, so the grant is the quoted list of those lines.
/// "choose a player or planeswalker that opponent is attacking. <Subject> is
/// attacking that player or planeswalker." (Tahngarth, First Mate) is one
/// instruction: the subject enters combat attacking one of the things that
/// player is attacking. Fold the pair into the single clause
/// "<Subject> is attacking a player or planeswalker attacked by that opponent."
/// so a leading "If you do," keeps governing both halves.
fn fold_chosen_attacked_target_line(line: &str) -> Option<String> {
    const CHOOSE: &str = "choose a player or planeswalker that ";
    const MIDDLE: &str = " is attacking. ";
    const TAIL: &str = " is attacking that player or planeswalker.";
    let lower = line.to_ascii_lowercase();
    if lower.len() != line.len() {
        return None;
    }
    let start = lower.find(CHOOSE)?;
    let player_start = start + CHOOSE.len();
    let player_len = lower[player_start..].find(MIDDLE)?;
    let player = &line[player_start..player_start + player_len];
    let subject_start = player_start + player_len + MIDDLE.len();
    let subject_len = lower[subject_start..].find(TAIL)?;
    let subject = &line[subject_start..subject_start + subject_len];
    if player.is_empty()
        || subject.is_empty()
        || player.contains('.')
        || subject.contains('.')
        || player.split_whitespace().count() > 2
    {
        return None;
    }
    let rest = &line[subject_start + subject_len + TAIL.len()..];
    Some(format!(
        "{}{subject} is attacking a player or planeswalker attacked by that {player}.{rest}",
        &line[..start]
    ))
}

fn expand_gains_this_cards_other_abilities_line<'a>(
    line: &str,
    line_index: usize,
    all_lines: impl Iterator<Item = &'a str>,
) -> Option<String> {
    const PHRASE: &str = "gains this card's other abilities";
    let lower = line.to_ascii_lowercase();
    let start = lower.find(PHRASE)?;
    let mut others = Vec::new();
    for (index, other) in all_lines.enumerate() {
        if index == line_index {
            continue;
        }
        let other = other.trim();
        if other.is_empty() || matches!(parse_metadata_line(other), Ok(Some(_))) {
            continue;
        }
        // Reminder text is not part of the ability; nested quotes cannot be
        // re-quoted faithfully.
        let mut stripped = String::new();
        let mut depth = 0usize;
        for ch in other.chars() {
            match ch {
                '(' => depth += 1,
                ')' => depth = depth.saturating_sub(1),
                _ if depth == 0 => stripped.push(ch),
                _ => {}
            }
        }
        let stripped = collapse_whitespace_runs(stripped.trim());
        if stripped.is_empty() || stripped.contains('"') {
            return None;
        }
        others.push(stripped);
    }
    if others.is_empty() || others.len() > 6 {
        return None;
    }
    let quoted = others
        .iter()
        .map(|ability| format!("\"{}\"", ability.trim_end_matches('.').to_string() + "."))
        .collect::<Vec<_>>()
        .join(" and ");
    Some(format!(
        "{}gains {}{}",
        &line[..start],
        quoted,
        &line[start + PHRASE.len()..]
    ))
}

fn is_ignorable_unparsed_line(line: &str) -> bool {
    stage_tokens(line).is_some_and(|tokens| {
        preprocess_grammar::parse_ignorable_parenthetical_line_tokens(&tokens)
    })
}

/// Surface the preprocess writes for the card's own name inside an ability an
/// Equipment or Aura grants (`Equipped creature has "... Return Trusty
/// Boomerang to its owner's hand."`). The target and sacrifice grammars read
/// it as the object that granted the ability
/// (`CompilerReferenceTag::GrantingSource`), never as a filter.
pub const GRANTING_SOURCE_SURFACE: &str = "granting permanent";

/// [`GRANTING_SOURCE_SURFACE`] as parser words.
pub const GRANTING_SOURCE_SURFACE_WORDS: &[&str] = &["granting", "permanent"];

pub fn preprocess_document(
    card: CardBuilder,
    text: &str,
) -> Result<PreprocessedDocument, CardTextError> {
    let provenance = ProvenanceStore::capture(SourceUnitId(0), text, card.name_ref().trim());
    preprocess_document_with_provenance(card, text, provenance)
}

thread_local! {
    /// The named actions the card being preprocessed declares ("Perform the
    /// revive action ..."), lowercase labels.
    static DECLARED_NAMED_ACTIONS: std::cell::RefCell<Vec<String>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// The labels of every "perform the <label> action" in `text`.
fn declared_named_action_labels(text: &str) -> Vec<String> {
    let lower = text.to_ascii_lowercase();
    let mut labels = Vec::new();
    let mut rest = lower.as_str();
    while let Some(at) = rest.find("perform the ") {
        rest = &rest[at + "perform the ".len()..];
        if let Some(end) = rest.find(" action") {
            let label = &rest[..end];
            let words = label.split(' ').count();
            if !label.is_empty() && words <= 3 && label.chars().all(|ch| ch.is_ascii_alphabetic() || ch == ' ' || ch == '-')
                && !labels.iter().any(|known| known == label)
            {
                labels.push(label.to_string());
            }
        }
    }
    labels
}

/// Restores the enclosing document's declared actions when a nested
/// preprocessing pass ends.
struct DeclaredNamedActionsScope(Vec<String>);
impl Drop for DeclaredNamedActionsScope {
    fn drop(&mut self) {
        let previous = std::mem::take(&mut self.0);
        DECLARED_NAMED_ACTIONS.with(|labels| *labels.borrow_mut() = previous);
    }
}

pub fn preprocess_document_with_provenance(
    mut card: CardBuilder,
    text: &str,
    mut provenance: ProvenanceStore,
) -> Result<PreprocessedDocument, CardTextError> {
    let declared = declared_named_action_labels(text);
    let _declared_scope = DeclaredNamedActionsScope(
        DECLARED_NAMED_ACTIONS.with(|labels| std::mem::replace(&mut *labels.borrow_mut(), declared)),
    );
    let cst =
        crate::front_end::parse_document_cst(provenance.source().id, text, card.name_ref().trim())?;
    for node in cst.lines.iter().flat_map(|line| &line.nodes) {
        let (kind, reminder_text) = match &node.kind {
            crate::front_end::CstNodeKind::SelfReference(_) => (
                SourceSliceKind::SelfReference,
                ReminderTextDecision::NotReminderText,
            ),
            crate::front_end::CstNodeKind::Quotation(_) => (
                SourceSliceKind::Quotation,
                ReminderTextDecision::NotReminderText,
            ),
            crate::front_end::CstNodeKind::AbilityWord { .. } => (
                SourceSliceKind::AbilityWord,
                ReminderTextDecision::NotReminderText,
            ),
            crate::front_end::CstNodeKind::ReminderText(decision) => {
                (SourceSliceKind::ReminderText, *decision)
            }
            crate::front_end::CstNodeKind::Symbol => (
                SourceSliceKind::Symbol,
                ReminderTextDecision::NotReminderText,
            ),
            crate::front_end::CstNodeKind::FaceSeparator => (
                SourceSliceKind::FaceSeparator,
                ReminderTextDecision::NotReminderText,
            ),
            crate::front_end::CstNodeKind::ChapterHeader { .. } => (
                SourceSliceKind::ChapterHeader,
                ReminderTextDecision::NotReminderText,
            ),
            crate::front_end::CstNodeKind::ClassHeader { .. } => (
                SourceSliceKind::ClassHeader,
                ReminderTextDecision::NotReminderText,
            ),
            crate::front_end::CstNodeKind::LevelHeader { .. } => (
                SourceSliceKind::LevelHeader,
                ReminderTextDecision::NotReminderText,
            ),
            crate::front_end::CstNodeKind::ModeMarker(_) => (
                SourceSliceKind::ModeMarker,
                ReminderTextDecision::NotReminderText,
            ),
            crate::front_end::CstNodeKind::Punctuation(_) => (
                SourceSliceKind::Punctuation,
                ReminderTextDecision::NotReminderText,
            ),
        };
        provenance.record_structural_span(kind, node.span, reminder_text);
    }
    fn strip_rounding_instruction_sentence(line: &str) -> String {
        const SENTENCE: &str = "round down each time.";
        let lower = line.to_ascii_lowercase();
        let Some(start) = lower.find(SENTENCE) else {
            return line.to_string();
        };
        let mut out = String::with_capacity(line.len());
        out.push_str(line[..start].trim_end());
        let rest = line[start + SENTENCE.len()..].trim_start();
        if !rest.is_empty() {
            out.push(' ');
            out.push_str(rest);
        }
        out
    }

    fn normalize_card_name_for_self_reference(name: &str) -> String {
        let lower = name.to_ascii_lowercase();
        let bytes = lower.as_bytes();
        // Only the Alchemy rebalance marker ("A-Name") is a printed-name
        // prefix the rules text omits. Other single-letter hyphenated names
        // ("O-Kagachi Made Manifest", "X-23, Deadly Weapon") are the name.
        if bytes.len() > 2 && bytes[1] == b'-' && bytes[0] == b'a' {
            lower[2..].to_string()
        } else {
            lower
        }
    }

    fn normalize_non_metadata_line(
        raw_line: &str,
        line_index: usize,
        display_line_index: usize,
        full_name: &SelfReferenceName,
        short_name: &SelfReferenceName,
        preserve_source_surfaces: bool,
        typed_subject: &str,
        sibling_face_name: Option<(&str, &str)>,
        annotations: &mut ParseAnnotations,
        provenance: &mut ProvenanceStore,
    ) -> Result<Option<PreprocessedLine>, CardTextError> {
        // A linked face naming its sibling face in full ("put a loyalty
        // counter on Reytali, Song of the Sand" on Reytali of Endless Muses)
        // names this same object (CR 711.4b: one object, two faces). Every
        // stream of the line, authored and normalized, reads the one name.
        let sibling_rewrite = sibling_face_name
            .filter(|(other, _)| raw_line.contains(*other))
            .map(|(other, own)| raw_line.replace(other, own));
        let raw_line = sibling_rewrite.as_deref().unwrap_or(raw_line);
        // A quoted rule that already ends its own sentence closes the outer
        // one too: 'with "...: Draw a card.".' reads as 'with "...: Draw a
        // card."' (the doubled period is punctuation, not an empty sentence).
        // Only a mid-line occurrence separates two sentences; a line-final
        // '".' keeps its authored surface.
        // When the line has such a mid-line boundary, its final '".' closes
        // the last sentence the same way.
        let closed_quote = (raw_line.contains(".\". ") || raw_line.contains(".\u{201d}. "))
            .then(|| {
                let line = raw_line.replace(".\". ", ".\" ").replace(".\u{201d}. ", ".\u{201d} ");
                let trimmed = line.trim_end();
                if let Some(head) = trimmed.strip_suffix(".\".").or_else(|| trimmed.strip_suffix(".\u{201d}.")) {
                    let close = if trimmed.ends_with(".\".") { ".\"" } else { ".\u{201d}" };
                    format!("{head}{close}")
                } else { line }
            });
        let raw_line = closed_quote.as_deref().unwrap_or(raw_line);
        // "When you cast this spell for its pursuit cost, copy it." names the
        // casting method by its alternative-cost name: the cast trigger with
        // the intervening receipt condition 'if it was cast using "Pursuit"'.
        let named_cast_trigger = raw_line.find("When you cast this spell for its ").and_then(|start| {
            let after = &raw_line[start + "When you cast this spell for its ".len()..];
            let (name, rest) = after.split_once(" cost, ")?;
            (!name.is_empty() && name.chars().all(|ch| ch.is_alphabetic() || ch == '-'))
                .then(|| format!("{}When you cast this spell, if it was cast using \"{name}\", {rest}", &raw_line[..start]))
        });
        let raw_line = named_cast_trigger.as_deref().unwrap_or(raw_line);
        // "When you cast Zam Wesell, ..." is the older template of "When you
        // cast this spell, ..." (CR 603.2, 601.2i): the card names itself as
        // the spell being cast, whatever its permanent type.
        let self_cast_trigger = (!full_name.text.is_empty())
            .then(|| format!("when you cast {},", full_name.text.to_ascii_lowercase()))
            .and_then(|needle| {
                let start = raw_line.to_ascii_lowercase().find(&needle)?;
                raw_line.is_char_boundary(start + needle.len()).then(|| {
                    format!(
                        "{}{}this spell,{}",
                        &raw_line[..start],
                        &raw_line[start..start + "when you cast ".len()],
                        &raw_line[start + needle.len()..]
                    )
                })
            });
        let raw_line = self_cast_trigger.as_deref().unwrap_or(raw_line);
        // "Untap that permanent unless it's a creature. If it is, tap it."
        // (Migu's Totem): the elliptical "If it is," restates the preceding
        // "unless it's <noun phrase>" test as its own condition.
        let elliptical_if = raw_line.find(" unless it's ").and_then(|start| {
            let after = &raw_line[start + " unless it's ".len()..];
            let (noun, rest) = after.split_once(". If it is, ")?;
            (!noun.is_empty() && noun.split(' ').count() <= 4 && !noun.contains(['.', ',']))
                .then(|| format!("{} unless it's {noun}. If it's {noun}, {rest}", &raw_line[..start]))
        });
        let raw_line = elliptical_if.as_deref().unwrap_or(raw_line);
        // "Once each turn, when you discard a card ..., <effect>." is the
        // trigger with its once-each-turn limit (CR 603.2h).
        let once_each_turn = raw_line.trim_start().strip_prefix("Once each turn, when ").and_then(|rest| {
            let rest = rest.trim_end();
            rest.ends_with('.').then(|| format!("When {rest} This ability triggers only once each turn."))
        });
        let raw_line = once_each_turn.as_deref().unwrap_or(raw_line);
        // "<this> gets +2/+1 and is a Beast ... while it's tapped." is the
        // static condition "As long as it's tapped, <this> gets ..." of one
        // statement, not a duration on its last clause.
        let trailing_while_state = ["tapped", "untapped"].iter().find_map(|state| {
            let body = raw_line.trim_end().strip_suffix(&format!(" while it's {state}."))?;
            let plain_static = !body.contains([':', '"', '.'])
                && !["When", "Whenever", "At ", "As long"].iter().any(|head| body.starts_with(head));
            plain_static.then(|| format!("As long as it's {state}, {body}."))
        });
        let raw_line = trailing_while_state.as_deref().unwrap_or(raw_line);
        // "teach target creature [you control] <keyword>" is the keyword
        // action its reminder text defines: choose the creature; if it has
        // the keyword it gets a +1/+1 counter, otherwise a keyword counter;
        // and a creature given a +1/+1 counter this way can't be blocked
        // this turn.
        let taught = ["Teach target creature ", "teach target creature "].iter().find_map(|head| {
            let at = raw_line.find(head)?;
            let rest = &raw_line[at + head.len()..];
            let (scope, rest) = rest.strip_prefix("you control ").map_or(("", rest), |rest| (" you control", rest));
            let keyword_end = rest.find(|ch: char| !ch.is_ascii_alphabetic()).unwrap_or(rest.len());
            let keyword = &rest[..keyword_end];
            let tail = &rest[keyword_end..];
            (!keyword.is_empty() && (tail.is_empty() || tail.starts_with('.'))).then(|| {
                let choose = if head.starts_with('T') { "Choose" } else { "choose" };
                format!(
                    "{}{choose} target creature{scope}. If it has {keyword}, put a +1/+1 counter on it. Otherwise, put a {keyword} counter on it. If you put a +1/+1 counter on it this way, it can't be blocked this turn{}",
                    &raw_line[..at], tail
                )
            })
        });
        let raw_line = taught.as_deref().unwrap_or(raw_line);
        // "Whenever you spend three or more colors of mana to cast a spell,
        // <effect>": the cast trigger whose condition is that spell's payment.
        let colors_spent_trigger = raw_line.strip_prefix("Whenever you spend ").and_then(|rest| {
            let (amount, rest) = rest.split_once(" or more colors of mana to cast a spell, ")?;
            (!amount.contains(' ')).then(|| format!(
                "Whenever you cast a spell, if {amount} or more colors of mana were spent to cast it, {rest}"
            ))
        });
        let raw_line = colors_spent_trigger.as_deref().unwrap_or(raw_line);
        // "if it was revived": the participle of a named action this card
        // declares is membership among that action's objects. Spell it
        // explicitly so no reader guesses at an undeclared participle.
        let declared_participle = DECLARED_NAMED_ACTIONS.with(|labels| {
            labels.borrow().iter().find_map(|label| {
                let participle = ironsmith_core::keyword_forms::derive_participle(label);
                ["if it was ", "If it was "].iter().find_map(|head| {
                    let phrase = format!("{head}{participle},");
                    raw_line.contains(&phrase).then(|| raw_line.replacen(
                        &phrase,
                        &format!("{head}an object of the {label} action this turn,"),
                        1,
                    ))
                })
            })
        });
        let raw_line = declared_participle.as_deref().unwrap_or(raw_line);
        // "Draw a card, gain 3 life, then If you control a Clique, <A>.
        // Otherwise, <B>.": a capitalized "If" after "then" begins an inlined
        // conditional program (a materialized mechanic), its own sentences
        // after the instructions before it.
        let spliced_conditional = raw_line.find(", then If ").map(|at| {
            format!("{}. If {}", &raw_line[..at], &raw_line[at + ", then If ".len()..])
        });
        let raw_line = spliced_conditional.as_deref().unwrap_or(raw_line);
        // "Look at the top three cards ... You may reveal a creature card and
        // put it into your hand.": the revealed card is one of the cards
        // looked at, as "from among them" says explicitly.
        let elided_among = raw_line.contains("ook at the top ").then(|| {
            raw_line.find(". You may reveal a ").and_then(|at| {
                let rest = &raw_line[at + ". You may reveal a ".len()..];
                let end = rest.find('.').unwrap_or(rest.len());
                let sentence = &rest[..end];
                let join = sentence.find(" card and put it into ")?;
                (!sentence.contains(" from among ")).then(|| {
                    let split = at + ". You may reveal a ".len() + join + " card".len();
                    format!("{} from among them{}", &raw_line[..split], &raw_line[split..])
                })
            })
        }).flatten();
        let raw_line = elided_among.as_deref().unwrap_or(raw_line);
        // "Activate this ability only <when>" is the older wording of the
        // activation restriction "Activate only <when>" (CR 602.5b).
        let older_activate_only = raw_line.contains("Activate this ability only ")
            .then(|| raw_line.replace("Activate this ability only ", "Activate only "));
        let raw_line = older_activate_only.as_deref().unwrap_or(raw_line);
        // "onto the battlefield tapped and under your control" is the single
        // entry state "tapped under your control", not a second instruction.
        let tapped_and_under = raw_line.contains(" the battlefield tapped and under ")
            .then(|| raw_line.replace(" the battlefield tapped and under ", " the battlefield tapped under "));
        let raw_line = tapped_and_under.as_deref().unwrap_or(raw_line);
        // "<it> must be blocked if able and must be blocked by two or more
        // creatures if able" is two blocking requirements of one subject.
        let paired_block_requirement = raw_line.find(" must be blocked if able and must be blocked ").map(|at| {
            let subject = raw_line[..at].trim();
            let rest = &raw_line[at + " must be blocked if able and must be blocked ".len()..];
            format!("{subject} must be blocked if able. {subject} must be blocked {rest}")
        });
        let raw_line = paired_block_requirement.as_deref().unwrap_or(raw_line);
        let authored = lex_line(raw_line.trim(), line_index)?;
        let source_tokens = authored_rules_tokens(&authored);
        // The source lexer is authoritative about layout-only lines. Some
        // exported layout characters (such as U+200B) are skipped tokens but
        // are deliberately retained in raw source/provenance, so raw trim
        // cannot decide whether there is an authored rules instruction.
        if source_tokens.is_empty() { return Ok(None); }

        let stripped = strip_parenthetical_segments_with_tokens(raw_line, &authored);
        // "Round down each time." (Hydroid Krasis) restates the default
        // rounding of the "half X" values in the same line.
        let stripped = strip_rounding_instruction_sentence(&stripped);
        // "*(Reminder.)*": the italic markers around a stripped reminder are
        // typography, not rules text.
        if stripped.trim().chars().all(|ch| ch == '*' || ch.is_whitespace()) {
            return Ok(None);
        }

        let stripped = reminder_actions::strip_definition_header(&stripped);
        let normalized = normalize_line_for_parse(
            stripped.as_str(),
            full_name,
            short_name,
            preserve_source_surfaces,
            typed_subject,
        );
        let Some((normalized, normalization_input)) = normalized else {
            if is_ignorable_unparsed_line(raw_line) {
                return Ok(None);
            }
            return Err(CardTextError::ParseError(format!(
                "rewrite preprocessing could not normalize line: '{raw_line}'"
            )));
        };

        let (entry_rewritten, entry_instead_surface) =
            rewrite_entry_instead_then_put_line(normalized.normalized.as_str());
        let expanded_normalized = expand_borrow_ability_line(entry_rewritten.as_str());
        let expanded_normalized = expand_recruit_keyword_line(expanded_normalized.as_str());
        let expanded_normalized = reminder_actions::strip_global_payment_explanation(expanded_normalized.as_str());
        let expanded_normalized = reminder_actions::expand_vehicle_payment(expanded_normalized.as_str());
        let expanded_normalized = reminder_actions::strip_definition_header(expanded_normalized.as_str());
        let expanded_normalized = reminder_actions::front_postposed_entry_trigger(expanded_normalized.as_str());
        let expanded_normalized = reminder_actions::bind_last_counter_reference(expanded_normalized.as_str());
        let expanded_normalized = rewrite_any_type_cast_rider_line(expanded_normalized.as_str());
        let expanded_normalized = rewrite_commander_cost_subject_line(expanded_normalized.as_str());
        let expanded_normalized =
            rewrite_static_cast_the_exiled_card_line(expanded_normalized.as_str());
        let expanded_normalized = rewrite_personal_pronouns_line(expanded_normalized.as_str());
        let expanded_normalized =
            rewrite_dies_trigger_object_pronouns_line(expanded_normalized.as_str());
        let expanded_normalized = rewrite_exile_self_then_return_pronoun_line(
            expanded_normalized.as_str(),
            &["this", typed_subject, full_name.text.as_str(), short_name.text.as_str()],
        );
        let enters_attached_input = expanded_normalized;
        let expanded_normalized =
            rewrite_enters_attached_trigger_line(enters_attached_input.as_str());
        let enters_attached_host = (expanded_normalized != enters_attached_input)
            .then(|| enters_attached_trigger_host_type(enters_attached_input.as_str()))
            .flatten();
        let expanded_normalized =
            rewrite_has_and_is_type_addition_line(expanded_normalized.as_str());
        let expanded_normalized =
            rewrite_plural_self_reference_line(expanded_normalized.as_str(),
                &["this", typed_subject, full_name.text.as_str(), short_name.text.as_str()]);
        let expanded_normalized =
            rewrite_trailing_instead_if_spell_label_line(expanded_normalized.as_str());
        let expanded_normalized =
            rewrite_distributed_recipients_type_condition_line(expanded_normalized.as_str());
        // "Until end of turn, if <objects> would die, instead exile it and
        // <instruction>." (That Fateful Tuesday): the timed replacement
        // program form ("if ... would die this turn, do the following
        // instead: [exile it; <instruction>]").
        let expanded_normalized = {
            let lower = expanded_normalized.to_ascii_lowercase();
            let head = "until end of turn, if ";
            if let Some(start) = lower.find(head)
                && let Some(would) = lower[start..].find(" would die, instead exile it and ").map(|at| start + at)
            {
                let subject = &expanded_normalized[start + head.len()..would];
                let rest_start = would + " would die, instead exile it and ".len();
                let rest_end = lower[rest_start..].find('.').map(|at| rest_start + at).unwrap_or(lower.len());
                format!("{}if {subject} would die this turn, do the following instead: [exile it; {}]{}",
                    &expanded_normalized[..start], &expanded_normalized[rest_start..rest_end], &expanded_normalized[rest_end..])
            } else { expanded_normalized }
        };
        // "non-Angel, non-God creatures": a comma between stacked "non-"
        // modifiers of one noun is not a clause boundary.
        let expanded_normalized = join_stacked_non_modifiers(expanded_normalized.as_str());
        // "you may copy the exiled card and cast the copy without paying its
        // mana cost" (custom Showcase's Bard): one optional instruction that
        // casts a copy of that card, the same as "you may cast a copy of the
        // exiled card without paying its mana cost".
        let expanded_normalized = expanded_normalized.replace(COPY_THEN_CAST, CAST_A_COPY);
        let expanded_normalized = rewrite_exiled_by_source_line(
            expanded_normalized.as_str(),
            &[full_name.text.as_str(), short_name.text.as_str()],
        );
        let expanded_normalized =
            rewrite_control_all_listed_line(expanded_normalized.as_str());
        let (expanded_normalized, trigger_only_intervening_if) =
            rewrite_trailing_trigger_only_if_line(expanded_normalized.as_str());
        let rewritten_normalized = rewrite_vote_count_followups_line(expanded_normalized.as_str());
        // Keep explicit exile/return sentences intact. The effect-sequence bundle
        // parser folds them into one source-leaves runtime effect while retaining
        // that the authored surface used two sentences.
        let mut tokens = lex_line(&rewritten_normalized, line_index)?;
        let expansion_origins = if crate::word_claims::line_audit_enabled()
            && rewritten_normalized != normalized.normalized {
            expansion_origins(
                &normalized, &rewritten_normalized, &normalization_input, &tokens, line_index,
            )
        } else {
            Vec::new()
        };
        let normalized = if rewritten_normalized != normalized.normalized {
            let char_map =
                resized_char_map_for_rewrite(&normalized.char_map, &normalized.normalized, &rewritten_normalized);
            NormalizedLine::from_char_map(normalized.original, rewritten_normalized, char_map)
        } else {
            normalized
        };

        annotations.record_original_line(line_index, &normalized.original);
        annotations.record_normalized_line(line_index, &normalized.normalized);
        annotations.record_char_map(line_index, normalized.char_map.clone());
        provenance.record_normalized_line(
            display_line_index,
            &normalized.original,
            &normalized.normalized,
            &normalized.char_map,
        );

        // Normalization may rewrite rules, but casing of an unchanged token
        // remains useful lexical data (in particular for literal card names).
        // Restore only exact case-insensitive matches at the mapped source span.
        for token in &mut tokens {
            let source_span = crate::util::map_span_to_original(
                token.span,
                &normalized.normalized,
                &normalized.original,
                &normalized.char_map,
            );
            if let Some(authored) = normalized.original.get(source_span.start..source_span.end)
                && authored.eq_ignore_ascii_case(&token.slice)
            {
                token.set_literal_surface(authored);
            }
        }
        // "Activate this ability only once per turn." is the activation limit
        // "... only once each turn" (CR 602.5b); one spelling reaches readers.
        for index in 1..tokens.len().saturating_sub(1) {
            if tokens[index].is_word("per")
                && tokens[index - 1].is_word("once")
                && tokens[index + 1].is_word("turn")
                && tokens[..index].iter().any(|token| token.matches_word("activate"))
            {
                let span = tokens[index].span;
                tokens[index] = OwnedLexToken::word("each", span);
            }
        }
        mark_self_reference_surfaces(&mut tokens, &normalized, [full_name, short_name]);
        let mut semantic_facts = line_semantic_facts::parse_line_semantic_facts_tokens(&tokens);
        record_authored_reminder_facts(&mut semantic_facts, &authored);
        semantic_facts.named_token_definition_reminder =
            rewrite_named_token_definition_reminder(raw_line.trim(), &authored).is_some();
        semantic_facts.enters_attached_host_trigger = enters_attached_host;
        if entry_instead_surface
            && let Some(as_enters) = semantic_facts.statement.as_enters_effect_program.as_mut()
        {
            as_enters.entry_instead_surface = true;
        }
        if let Some(as_enters) = semantic_facts.statement.as_enters_effect_program.as_mut()
            && as_enters.uses_enters_with_counter_surface
            && !as_enters.source_reference_enters_with_counter_surface
        {
            // "As <Name> enters, ... . <Name> enters with ...": the leading
            // name was normalized to `this`, while the follow-up subject kept
            // its proper-name surface. Both name the source.
            let words = crate::lexer::token_word_refs(&tokens)
                .into_iter()
                .map(str::to_ascii_lowercase)
                .collect::<Vec<_>>();
            let words = words.iter().map(String::as_str).collect::<Vec<_>>();
            as_enters.source_reference_enters_with_counter_surface = [full_name, short_name]
                .into_iter()
                .filter(|name| name.lexable())
                .any(|name| {
                    let mut expected = crate::lexer::token_word_refs(name.tokens())
                        .into_iter()
                        .map(str::to_ascii_lowercase)
                        .collect::<Vec<_>>();
                    if expected.is_empty() {
                        return false;
                    }
                    expected.extend(["enters".to_string(), "with".to_string()]);
                    let expected = expected.iter().map(String::as_str).collect::<Vec<_>>();
                    crate::word_primitives::parse_sequence_start(&words, &expected).is_some()
                });
        }
        // The normalized parse stream removes the trigger header's leading
        // `unless` clause before later lowering consumes line facts. Retain
        // only this grammar-proven punctuation fact from the authored stream;
        // all semantic parsing continues to use normalized tokens.
        semantic_facts.triggered_ability.leading_unless_surface =
            line_semantic_facts::parse_line_semantic_facts_tokens(&source_tokens)
                .triggered_ability
                .leading_unless_surface;
        semantic_facts
            .triggered_ability
            .intervening_if_checked_only_on_trigger = trigger_only_intervening_if;
        Ok(Some(PreprocessedLine {
            normalization_input: normalization_input.into(),
            expansion_origins,
            keyword_reminder: keyword_definition_reminder(&authored, &source_tokens).map(Into::into),
            info: LineInfo {
                line_index,
                display_line_index,
                raw_line: raw_line.trim().to_string(),
                source_tokens,
                normalized,
                semantic_facts,
            },
            tokens,
        }))
    }

    let card_name = card.name_ref().to_string();
    // Only a transform-like sibling is the same object under another face;
    // split halves and adventures name genuinely different spells.
    let sibling_face_name = card.other_face_name_ref()
        .filter(|other| card.linked_face_layout_ref() == crate::card::LinkedFaceLayout::TransformLike
            && other.contains(' ') && !card_name.contains(*other))
        .map(str::to_owned);
    let front_face_name = card_name
        .split(" // ")
        .next()
        .unwrap_or(card_name.as_str())
        .trim()
        .to_string();
    // The card name is metadata: tokenized here, once per card, for the
    // short alias and for the keyword guards every line's name matching asks.
    let front_face_tokens = stage_tokens(front_face_name.as_str()).unwrap_or_default();
    let short_name = preprocess_grammar::parse_short_self_reference_name_tokens(
        front_face_name.as_str(),
        &front_face_tokens,
    );
    // A shortened self-reference is the convention for legendary names
    // ("Brago" for "Brago, King Eternal"). When the type line says the card
    // is not legendary, a lone first word of its name ("Zone" of "Zone
    // witness", "Recite" of "Recite witness") is ordinary rules text.
    let declared_nonlegendary = !card.supertypes_ref().contains(&crate::types::Supertype::Legendary)
        && cst.lines.iter().any(|line| matches!(
            &line.kind,
            crate::front_end::CstLineKind::Metadata(crate::front_end::MetadataLine::TypeLine(_))
        ))
        && !cst.lines.iter().any(|line| matches!(
            &line.kind,
            crate::front_end::CstLineKind::Metadata(crate::front_end::MetadataLine::TypeLine(value))
                if value.to_ascii_lowercase().contains("legendary")
        ));
    let short_name = if declared_nonlegendary && !front_face_name.contains(',') {
        front_face_name.clone()
    } else {
        short_name
    };
    let full_name = SelfReferenceName::new(normalize_card_name_for_self_reference(
        front_face_name.as_str(),
    ));
    let short_name =
        SelfReferenceName::new(normalize_card_name_for_self_reference(short_name.as_str()));
    let source_surface_name_is_lexable =
        full_name.lexable() || (short_name.text != full_name.text && short_name.lexable());
    let mut annotations = ParseAnnotations::default();
    let mut items = Vec::new();
    // CR 123.2: a sticker sheet is not a card; each of its rules lines is a
    // ticket-cost row whose body is one sticker (CR 123.7, 123.8).
    let is_sticker_sheet = cst.lines.iter().any(|line| {
        matches!(
            &line.kind,
            crate::front_end::CstLineKind::Metadata(crate::front_end::MetadataLine::TypeLine(value))
                if value.trim().eq_ignore_ascii_case("Stickers")
        )
    });

    for (line_index, raw_line) in text.lines().enumerate() {
        let structural_line = cst.line(line_index);
        if structural_line.is_some_and(|line| {
            matches!(
                &line.kind,
                crate::front_end::CstLineKind::Blank | crate::front_end::CstLineKind::FaceSeparator
            )
        }) {
            continue;
        }
        if structural_line.is_some_and(|line| {
            matches!(&line.kind, crate::front_end::CstLineKind::ReminderOnly)
                && !line.nodes.iter().any(|node| {
                    matches!(
                        &node.kind,
                        crate::front_end::CstNodeKind::ReminderText(
                            ReminderTextDecision::TreatedAsRulesText
                        )
                    )
                })
        }) && lex_line(raw_line.trim(), line_index).ok()
            .and_then(|tokens| preprocess_grammar::parse_intrinsic_basic_land_mana_reminder_tokens(&tokens))
            .is_none()
        {
            continue;
        }
        // Keep a recognized intrinsic reminder through preprocessing so the
        // document owner can validate its metadata and preserve source evidence.
        // Generic reminder-only lines still follow the CST exclusion above.
        let line = raw_line.trim();
        if line.is_empty() {
            continue;
        }

        if let Some(meta) = structural_line.and_then(|line| match &line.kind {
            crate::front_end::CstLineKind::Metadata(value) => {
                Some(materialize_structural_metadata(value))
            }
            _ => None,
        }) {
            let normalized = NormalizedLine::identity(line);
            card = crate::card_metadata::apply_compiler_metadata_line(card, meta.clone())?;
            annotations.record_original_line(line_index, &normalized.original);
            annotations.record_normalized_line(line_index, &normalized.normalized);
            annotations.record_char_map(line_index, normalized.char_map.clone());
            provenance.record_normalized_line(
                line_index,
                &normalized.original,
                &normalized.normalized,
                &normalized.char_map,
            );
            items.push(PreprocessedItem::Metadata(PreprocessedMetadataLine {
                info: make_line_info(line_index, line, normalized),
                value: meta,
            }));
            continue;
        }

        let mut line_tokens = stage_tokens(line).unwrap_or_default();
        // A sticker row's ticket cost is typed here; its body is read as the
        // line's text, so the body parses as the ability it grants.
        let mut sticker_ticket_cost = None;
        let mut sticker_self_noun = None;
        let mut line = line;
        if is_sticker_sheet
            && let Some(shape) = super::grammar::line_families::parse_sticker_ticket_marker(&line_tokens)
            && let Some(body_start) = line_tokens.get(shape.body_start).map(|token| token.span.start)
            && let Some(body) = line.get(body_start..)
        {
            sticker_ticket_cost = Some(shape.tickets);
            line = body.trim();
            line_tokens = stage_tokens(line).unwrap_or_default();
            let words = super::lexer::parser_token_word_refs(&line_tokens);
            sticker_self_noun = words.windows(2).find_map(|pair| match pair {
                ["this", noun @ ("creature" | "permanent" | "artifact" | "enchantment" | "land")] => {
                    Some(noun.to_string())
                }
                _ => None,
            });
        }
        let source_card_other_abilities_grant =
            expand_gains_this_cards_other_abilities_line(line, line_index, text.lines()).is_some();
        let variants = reminder_actions::expand_attachment_pair(line)
            .or_else(|| reminder_actions::expand_counter_threshold_activation(line))
            .or_else(|| expand_do_all_of_the_above_line(line, text.lines().take(line_index)))
            .or_else(|| {
                expand_gains_this_cards_other_abilities_line(line, line_index, text.lines())
                    .map(|expanded| vec![expanded])
            })
            .or_else(|| {
                fold_chosen_attacked_target_line(line).map(|folded| {
                    let folded_tokens = stage_tokens(&folded).unwrap_or_default();
                    split_parse_line_variants(&folded, &folded_tokens)
                })
            })
            .unwrap_or_else(|| split_parse_line_variants(line, &line_tokens));
        for (split_index, split_line) in variants.into_iter().enumerate() {
            let preserve_source_surfaces = source_surface_name_is_lexable
                && card.card_types_ref().iter().any(|card_type| {
                    matches!(
                        card_type,
                        CardType::Artifact
                            | CardType::Battle
                            | CardType::Creature
                            | CardType::Enchantment
                            | CardType::Land
                            | CardType::Planeswalker
                    )
                });
            let typed_subject = crate::document_parser::named_source_subject_for_builder(&card);
            let virtual_line_index = line_index.saturating_mul(8).saturating_add(split_index);
            let split_tokens = lex_line(split_line.as_str(), virtual_line_index).ok();
            let looks_like_resolution_followup = split_tokens
                .as_deref()
                .map(looks_like_spell_resolution_followup_intro_lexed)
                .unwrap_or(false);
            let is_standalone_keyword_action = split_tokens
                .as_deref()
                .and_then(|tokens| {
                    split_lexed_sentences(tokens)
                        .into_iter()
                        .next()
                        .map(|sentence| {
                            super::grammar::effects::clause_pattern_shapes::parse_keyword_mechanic_tokens(
                                sentence,
                            )
                            .is_some()
                        })
                })
                .unwrap_or(false);

            if (spell_card_prefers_resolution_line_merge(&card)
                && looks_like_resolution_followup
                && !is_standalone_keyword_action
                && !split_tokens.as_deref().is_some_and(|tokens| {
                    super::grammar::document_shapes::parse_statement_label_split_tokens(tokens).is_some()
                }))
                && let Some(PreprocessedItem::Line(previous)) = items.last_mut()
            {
                let combined_raw_line =
                    format!("{} {}", previous.info.raw_line.trim(), split_line.trim());
                let Some((normalized, normalization_input)) = normalize_line_for_parse(
                    &strip_parenthetical_segments(&combined_raw_line),
                    &full_name,
                    &short_name,
                    preserve_source_surfaces,
                    typed_subject,
                ) else {
                    return Err(CardTextError::ParseError(format!(
                        "rewrite preprocessing could not normalize merged line: '{combined_raw_line}'"
                    )));
                };
                annotations.record_original_line(previous.info.line_index, &normalized.original);
                annotations
                    .record_normalized_line(previous.info.line_index, &normalized.normalized);
                annotations.record_char_map(previous.info.line_index, normalized.char_map.clone());
                provenance.record_normalized_line(
                    previous.info.display_line_index,
                    &normalized.original,
                    &normalized.normalized,
                    &normalized.char_map,
                );
                previous.tokens =
                    lex_line(normalized.normalized.as_str(), previous.info.line_index)?;
                // The authored stream follows the authored line: readers of
                // `source_tokens` must see the merged line, not the first half.
                let authored = lex_line(combined_raw_line.trim(), previous.info.line_index)?;
                previous.info.source_tokens = authored_rules_tokens(&authored);
                previous.keyword_reminder = keyword_definition_reminder(&authored, &previous.info.source_tokens).map(Into::into);
                previous.normalization_input = normalization_input.into();
                previous.expansion_origins.clear();
                previous.info.raw_line = combined_raw_line;
                previous.info.normalized = normalized.clone();
                continue;
            }
            if let Some(parsed_line) = normalize_non_metadata_line(
                split_line.as_str(),
                virtual_line_index,
                line_index,
                &full_name,
                &short_name,
                preserve_source_surfaces,
                typed_subject,
                sibling_face_name.as_deref().map(|other| (other, front_face_name.as_str())),
                &mut annotations,
                &mut provenance,
            )? {
                let mut parsed_line = parsed_line;
                parsed_line.info.semantic_facts.sticker_ticket_cost = sticker_ticket_cost;
                parsed_line.info.semantic_facts.sticker_self_noun = sticker_self_noun.clone();
                parsed_line.info.semantic_facts.source_card_other_abilities_grant =
                    source_card_other_abilities_grant;
                items.push(PreprocessedItem::Line(parsed_line));
            }
        }
    }

    if items
        .iter()
        .any(|item| matches!(item, PreprocessedItem::Line(_)))
    {
        // A sticker row's body is its line; its ticket cost is typed. The
        // card's text keeps the row as printed: ticket symbols, dash, body.
        let mut previous_display_line = None;
        let oracle_text = items
            .iter()
            .filter_map(|item| match item {
                PreprocessedItem::Metadata(_) => None,
                PreprocessedItem::Line(line) => {
                    let starts_row =
                        previous_display_line.replace(line.info.display_line_index)
                            != Some(line.info.display_line_index);
                    Some(match line.info.semantic_facts.sticker_ticket_cost {
                        Some(tickets) if starts_row => format!(
                            "{} \u{2014} {}",
                            ironsmith_core::static_ability_model::ticket_cost_symbols(tickets),
                            line.info.raw_line
                        ),
                        _ => line.info.raw_line.clone(),
                    })
                }
            })
            .collect::<Vec<_>>()
            .join("\n");
        let card = card.oracle_text(oracle_text);
        return Ok(PreprocessedDocument {
            card,
            annotations,
            provenance,
            cst,
            items,
        });
    }

    Ok(PreprocessedDocument {
        card,
        annotations,
        provenance,
        cst,
        items,
    })
}

pub fn make_line_info(
    line_index: usize,
    raw_line: impl Into<String>,
    normalized: NormalizedLine,
) -> LineInfo {
    let raw_line = raw_line.into();
    let authored = lex_line(&raw_line, line_index).unwrap_or_default();
    let source_tokens = authored_rules_tokens(&authored);
    let mut semantic_facts = crate::model::facts::LineSemanticFacts::default();
    record_authored_reminder_facts(&mut semantic_facts, &authored);
    LineInfo {
        line_index,
        display_line_index: line_index,
        raw_line,
        source_tokens,
        normalized,
        semantic_facts,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ids::CardId;
    use ironsmith_core::card::CardBuilder;


    #[test]
    fn normalized_card_name_is_a_self_reference_replacement() {
        let name = SelfReferenceName::new("grizzly bears".to_string());
        let (normalized, _) = normalize_line_for_parse(
            "When Grizzly Bears enters, draw a card.",
            &name,
            &name,
            false,
            "this",
        )
        .unwrap();
        let tokens = lex_line(normalized.normalized.as_str(), 0).unwrap();
        let subject = tokens.iter().find(|token| token.is_word("this")).unwrap();
        let source = crate::util::map_span_to_original(
            subject.span, &normalized.normalized, &normalized.original, &normalized.char_map,
        );
        assert_eq!(&normalized.original[source.start..source.end], "Grizzly Bears");
    }

    #[test]
    fn shortened_source_keeps_the_whole_name_but_no_extra_modifiers() {
        let full = SelfReferenceName::new("burning dawn ascendant".into());
        let short = SelfReferenceName::new("burning".into());
        let normalize = |text: &str| {
            normalize_line_for_parse(text, &full, &short, false, "this")
                .unwrap().0.normalized
        };
        assert_eq!(normalize("Burning Dawn deals 2 damage to you."), "this deals 2 damage to you.");
        assert_eq!(normalize("Attach Burning Dawn to target player."), "attach this to target player.");
        assert!(normalize("Burning Dawn blorp deals 2 damage to you.").contains("blorp"));
    }

    #[test]
    fn intrinsic_reminder_survives_cst_exclusion_as_typed_source_evidence() {
        let document = preprocess_document(CardBuilder::new(CardId::new(), "Typed reminder"),
            "({T}: Add {G}.)\nType: Land — Forest").unwrap();
        let PreprocessedItem::Line(line) = &document.items[0] else { panic!("typed reminder line"); };
        assert_eq!(line.info.semantic_facts.intrinsic_basic_land_mana_reminder,
            Some(vec![crate::types::Subtype::Forest]));
        assert_eq!(line.info.raw_line, "({T}: Add {G}.)");
        assert!(document.card.oracle_text_ref().contains("({T}: Add {G}.)"));
    }

    #[test]
    fn authored_rules_strip_reminders_before_keyword_recognition() {
        let raw = "Flashback—Sacrifice a Mountain. (You may cast this card from your graveyard for its flashback cost. Then exile it.)";
        let document =
            preprocess_document(CardBuilder::new(CardId::new(), "Lava Dart"), raw).unwrap();
        let PreprocessedItem::Line(line) = &document.items[0] else {
            panic!("expected rules line")
        };
        let full_card = preprocess_document(
            CardBuilder::new(CardId::new(), "Lava Dart"),
            &format!("Lava Dart deals 1 damage to any target.\n{raw}"),
        )
        .unwrap();
        crate::document_parser::recognize_document(&full_card, false)
            .expect("the complete Lava Dart must recognize in strict mode");
        assert_eq!(line.info.raw_line, raw);
        assert_eq!(
            render_token_slice(&line.info.source_tokens),
            render_token_slice(&lex_line("Flashback—Sacrifice a Mountain.", 0).unwrap())
        );
        let keyword = crate::keyword_registry::recognize_keyword_line(line)
            .unwrap()
            .expect("flashback should parse with reminder text");
        let crate::recognized_document::KeywordLinePayload::Ast(ast) = keyword.payload else {
            panic!("expected AST")
        };
        assert!(matches!(
            *ast,
            crate::cards::builders::LineAst::AlternativeCastingMethod(
                crate::model::CompilerAlternativeCastingMethod::Flashback { .. }
            )
        ));
    }

    #[test]
    fn authored_rules_preserve_spans_after_nested_reminders() {
        let raw = "Draw a card. (Reminder (nested).) Then discard a card.";
        let tokens = authored_rules_tokens(&lex_line(raw, 3).unwrap());
        assert!(!render_token_slice(&tokens).contains("Reminder"));
        let then = tokens.iter().find(|token| token.slice == "Then").unwrap();
        assert_eq!(then.span.start, raw.find("Then").unwrap());
        assert_eq!(&raw[then.span.start..then.span.end], "Then");
        let info = make_line_info(3, raw, NormalizedLine::identity(raw));
        assert_eq!(
            render_token_slice(&info.source_tokens),
            render_token_slice(&tokens)
        );
    }

    #[test]
    fn authored_rules_keep_functional_parentheticals_only() {
        let mana = "({T}: Add {G}.)";
        assert_eq!(
            render_token_slice(&authored_rules_tokens(&lex_line(mana, 0).unwrap())),
            "{T}: Add {G}."
        );
        let text = "It's an enchantment in addition to its other types. (It's not a creature.) (Reminder.)";
        let tokens = authored_rules_tokens(&lex_line(text, 0).unwrap());
        let rendered = render_token_slice(&tokens);
        assert!(rendered.contains("not a creature"), "{rendered}");
        assert!(!rendered.contains("Reminder"), "{rendered}");
    }

    #[test]
    fn named_token_reminder_uses_only_top_level_abilities() {
        let text = "Create a Harbor Sprite token. (It's a 1/1 blue creature (with flying).)";
        assert_eq!(strip_parenthetical_segments(text), "Create a 1/1 blue creature token named Harbor Sprite.");
        let text = "Create a Harbor Sprite token. (It's a 1/1 blue creature with flying.)";
        assert_eq!(strip_parenthetical_segments(text), "Create a 1/1 blue creature token named Harbor Sprite with flying.");
    }

    #[test]
    fn preprocessing_extracts_station_fact_before_stripping_reminder() {
        let raw = "Station (This artifact is an artifact creature at 12+.)";
        let document =
            preprocess_document(CardBuilder::new(CardId::new(), "Station Test"), raw).unwrap();
        let PreprocessedItem::Line(line) = &document.items[0] else {
            panic!("expected station")
        };
        assert_eq!(render_token_slice(&line.info.source_tokens), "Station");
        assert_eq!(
            line.info.semantic_facts.station_creature_threshold,
            Some(12)
        );
    }

    #[test]
    fn parse_metadata_line_routes_supported_labels_through_structure_parser() {
        assert!(matches!(
            parse_metadata_line("Mana Cost: {2}{W}"),
            Ok(Some(MetadataLine::ManaCost(value))) if value == "{2}{W}"
        ));
        assert!(matches!(
            parse_metadata_line("Type: Legendary Creature — Human"),
            Ok(Some(MetadataLine::TypeLine(value))) if value == "Legendary Creature — Human"
        ));
        assert!(matches!(
            parse_metadata_line("First printed set: Antiquities"),
            Ok(Some(MetadataLine::FirstPrintedSet(value))) if value == "Antiquities"
        ));
        assert!(matches!(
            parse_metadata_line(" Power/Toughness: 2/3 "),
            Ok(Some(MetadataLine::PowerToughness(value))) if value == "2/3"
        ));
        assert!(matches!(
            parse_metadata_line("Loyalty: 4"),
            Ok(Some(MetadataLine::Loyalty(value))) if value == "4"
        ));
        assert!(matches!(
            parse_metadata_line("Defense: 5"),
            Ok(Some(MetadataLine::Defense(value))) if value == "5"
        ));
        assert!(matches!(parse_metadata_line("Draw a card."), Ok(None)));
    }

    #[test]
    fn parse_metadata_line_keeps_unlexable_values_by_parsing_only_the_label() {
        assert!(matches!(
            parse_metadata_line("Power/Toughness: */*"),
            Ok(Some(MetadataLine::PowerToughness(value))) if value == "*/*"
        ));
        assert!(matches!(
            parse_metadata_line("Power/Toughness: 1+*/1+*"),
            Ok(Some(MetadataLine::PowerToughness(value))) if value == "1+*/1+*"
        ));
        assert!(matches!(
            parse_metadata_line("Type Line: Artifact // Creature"),
            Ok(Some(MetadataLine::TypeLine(value))) if value == "Artifact // Creature"
        ));
    }

    #[test]
    fn preprocess_document_keeps_metadata_values_after_structure_cutover() {
        let card = CardBuilder::new(CardId::new(), "Metadata Variant");
        let preprocessed = preprocess_document(
            card,
            "Mana Cost: {2}{W}\nType Line: Legendary Creature — Human\nFirst printed set: Antiquities\nDraw a card.",
        )
        .expect("metadata-bearing text should preprocess");

        assert!(matches!(
            preprocessed.items.first(),
            Some(PreprocessedItem::Metadata(PreprocessedMetadataLine {
                value: MetadataLine::ManaCost(value),
                ..
            })) if value == "{2}{W}"
        ));
        assert!(matches!(
            preprocessed.items.get(1),
            Some(PreprocessedItem::Metadata(PreprocessedMetadataLine {
                value: MetadataLine::TypeLine(value),
                ..
            })) if value == "Legendary Creature — Human"
        ));
        assert!(matches!(
            preprocessed.items.get(2),
            Some(PreprocessedItem::Metadata(PreprocessedMetadataLine {
                value: MetadataLine::FirstPrintedSet(value),
                ..
            })) if value == "Antiquities"
        ));
        assert!(matches!(
            preprocessed.items.get(3),
            Some(PreprocessedItem::Line(_))
        ));
        assert_eq!(
            preprocessed.card.build().first_printed_set_name.as_deref(),
            Some("Antiquities")
        );
    }

    #[test]
    fn created_token_lifecycle_normalizes_named_source_after_token_name() {
        let document = preprocess_document(
            CardBuilder::new(CardId::new(), "Stangg"),
            "Type: Creature\nWhen Stangg enters, create Stangg Twin, a legendary 3/4 creature token. Exile that token when Stangg leaves the battlefield. Sacrifice Stangg when that token leaves the battlefield.",
        )
        .expect("created-token lifecycle should preprocess");
        let Some(PreprocessedItem::Line(line)) = document.items.get(1) else {
            panic!("expected lifecycle line: {:#?}", document.items);
        };
        assert_eq!(
            line.info.normalized.normalized,
            "when stangg enters, create stangg twin, a legendary 3/4 creature token. exile that token when this leaves the battlefield. sacrifice this when that token leaves the battlefield."
        );
    }

    #[test]
    fn typed_line_shapes_preserve_preprocess_rewrite_behavior() {
        assert_eq!(
            split_parse_line_variants_text(
                "As an additional cost to cast this spell, discard a card. Draw two cards."
            ),
            vec![
                "As an additional cost to cast this spell, discard a card.".to_string(),
                "Draw two cards.".to_string(),
            ]
        );

        let flashback = "Flashback {8}{B}{B}. This spell costs {X} less to cast this way, where X is the greatest mana value of a commander you own on the battlefield or in the command zone.";
        assert_eq!(
            split_parse_line_variants_text(flashback),
            vec![flashback.to_string()],
            "flashback-scoped cost adjustments must reach the compound keyword parser"
        );

        assert_eq!(
            strip_parenthetical_segments(
                "It's an enchantment in addition to its other types. (It's not a creature.)"
            ),
            "It's an enchantment in addition to its other types. It's not a creature."
        );

        let normalized =
            normalize_line_for_parse_text("Draw a card as it resolves.", "", "", false)
                .expect("resolution line should normalize");
        assert_eq!(normalized.normalized, "draw a card.");
    }

    #[test]
    fn preprocess_preserves_empower_jace_keyword_subtype_on_a_jace_source() {
        let line = normalize_line_for_parse_text(
            "Empower Jace X, where X is the number of Islands you control.",
            "jace, reality sculptor",
            "jace",
            false,
        )
        .unwrap();
        assert!(
            line.normalized.starts_with("empower jace x"),
            "{}",
            line.normalized
        );
        let ordinary = normalize_line_for_parse_text(
            "Put a loyalty counter on Jace.",
            "jace, reality sculptor",
            "jace",
            false,
        )
        .unwrap();
        assert!(
            !ordinary.normalized.contains("on jace"),
            "ordinary source references still normalize"
        );
    }

    #[test]
    fn preprocess_preserves_typed_multiword_keyword_action_matching_card_name() {
        let document = preprocess_document(
            CardBuilder::new(CardId::new(), "Manifest Dread"),
            "Manifest dread.",
        )
        .expect("the keyword action should preprocess without becoming a source reference");
        let Some(PreprocessedItem::Line(line)) = document.items.first() else {
            panic!("expected one preprocessed keyword-action line");
        };
        assert_eq!(line.info.normalized.normalized, "manifest dread.");

        let reference = normalize_line_for_parse_text(
            "When Manifest Dread enters, draw a card.",
            "manifest dread",
            "manifest dread",
            false,
        )
        .expect("an ordinary card-name reference should still normalize");
        assert_eq!(reference.normalized, "when this enters, draw a card.");
    }

    #[test]
    fn preprocess_preserves_front_face_name_used_as_become_subtype_descriptor() {
        let document = preprocess_document(
            CardBuilder::new(CardId::new(), "Coward // Killer")
                .card_types(vec![CardType::Sorcery]),
            "Target creature can't block this turn and becomes a Coward in addition to its other types until end of turn.\nTime travel.",
        )
        .expect("combined-card face text should preprocess");
        let Some(PreprocessedItem::Line(line)) = document.items.first() else {
            panic!("expected Coward's first rules line: {:#?}", document.items);
        };

        assert_eq!(
            line.info.normalized.normalized,
            "target creature can't block this turn and becomes a coward in addition to its other types until end of turn."
        );
        assert_eq!(
            document.items.len(),
            2,
            "an independently executable keyword action on its own Oracle line must retain that source boundary: {:#?}",
            document.items
        );
    }

    #[test]
    fn typed_borrow_vote_and_return_shapes_drive_textual_rewrites() {
        assert_eq!(
            rewrite_borrow_static_sentence(
                &stage_tokens(
                    "as long as a creature with flying is in your graveyard, creatures you control have flying"
                )
                .expect("lexes")
            ),
            "as long as there is a creature with flying in your graveyard, creatures you control have flying"
        );
        assert_eq!(
            expand_borrow_ability_line(
                "As long as a creature card with flying is in a graveyard, this creature has flying. The same is true for first strike and vigilance."
            ),
            "as long as there is a creature card with flying in a graveyard, this creature has flying. as long as there is a creature card with first strike in a graveyard, this creature has first strike. as long as there is a creature card with vigilance in a graveyard, this creature has vigilance."
        );
        assert_eq!(
            rewrite_vote_count_followups_line("You draw cards equal to the number of truth votes."),
            "For each truth vote, draw a card."
        );
    }

    #[test]
    fn peacekeeper_tie_clause_is_not_fingerprint_dropped() {
        let oracle = "At the beginning of your upkeep, the player with the lowest life total gains control of this creature. If two or more players are tied for lowest life total, you choose one of them, and that player gains control of this creature.";
        let document = preprocess_document(
            CardBuilder::new(CardId::new(), "Loxodon Peacekeeper"),
            oracle,
        )
        .expect("Peacekeeper text should preprocess generically");
        let Some(PreprocessedItem::Line(line)) = document.items.first() else {
            panic!("expected one preprocessed line: {:#?}", document.items);
        };
        assert!(
            line.info
                .normalized
                .normalized
                .contains("if two or more players are tied for lowest life total"),
            "the tie clause must remain parser input: {}",
            line.info.normalized.normalized
        );
    }

    #[test]
    fn typed_text_rewrites_keep_source_maps_aligned() {
        for oracle in [
            "As long as a creature with flying is in your graveyard, creatures you control have flying. The same is true for first strike and vigilance.",
            "You draw cards equal to the number of truth votes.",
            "Exile target creature. Return that card to the battlefield under its owner's control when this artifact leaves the battlefield.",
        ] {
            let document =
                preprocess_document(CardBuilder::new(CardId::new(), "Preprocess Test"), oracle)
                    .expect("typed rewrite should preprocess");
            let Some(PreprocessedItem::Line(line)) = document.items.first() else {
                panic!("expected rewritten line: {:#?}", document.items);
            };
            assert_eq!(
                line.info.normalized.char_map.len(),
                line.info.normalized.normalized.chars().count(),
                "source map length must follow rewritten text: {}",
                line.info.normalized.normalized
            );
            assert!(
                line.info
                    .normalized
                    .char_map
                    .iter()
                    .all(|offset| *offset <= oracle.len()),
                "source map offset escaped original line: {:?}",
                line.info.normalized.char_map
            );
        }
    }
}

#[cfg(test)]
#[path = "preprocess_unicode_tests.rs"]
mod unicode_tests;

#[cfg(test)]
#[test]
fn authored_pronoun_retry_keeps_original_spans_and_literal_names() {
    let tokens = lex_line("When Madame Masque enters, she connives.", 7).unwrap();
    let rewritten = rewrite_personal_pronouns_tokens(&tokens);
    assert_eq!(tokens.len(), rewritten.len());
    for (before, after) in tokens.iter().zip(&rewritten) {
        assert_eq!(before.span, after.span);
    }
    assert!(rewritten.iter().any(|token| token.matches_word("it")));
    assert!(!rewritten.iter().any(|token| token.matches_word("she")));
    let tokens = lex_line("Create a token named \"He\".", 0).unwrap();
    assert_eq!(rewrite_personal_pronouns_tokens(&tokens), tokens);
}

/// Reuse the action grammar for a complete described face-down operation.
/// The caller must retain its descriptive provenance after recognition.
pub(crate) fn described_face_down_action(text: &str) -> Option<String> {
    if text.split(|c: char| !c.is_alphabetic()).any(|word| word.eq_ignore_ascii_case("manifest") || word.eq_ignore_ascii_case("cloak")) { return None; }
    let expanded = reminder_actions::canonicalize(text);
    (expanded != text).then_some(expanded)
}

#[cfg(test)]
mod opaque_status_name_alias_tests {
    use super::*;
    #[test]
    fn full_and_short_source_aliases_do_not_rewrite_status_name_operands() {
        for label in ["alpha","alpha creature","moon blessed", "\"unlocked alpha named canvas, dusk\"", "\"alpha creature: dawn\""] {
            let line=format!("Give Alpha creature the {label} status. If Alpha creature has the {label} status, tap Alpha creature.");
            let tokens=stage_tokens(&line).unwrap();
            let (normalized,_)=replace_names_with_map(&line,&tokens,&SelfReferenceName::new("alpha creature".into()),&SelfReferenceName::new("alpha".into()),false,"this creature",0);
            assert!(normalized.contains(&format!("the {label} status")),"{normalized}");
            assert!(normalized.starts_with("give this the "),"source recipient remains a source reference: {normalized}");
            assert!(normalized.ends_with("tap this."),"outside operands aliases must still normalize: {normalized}");
            assert_eq!(normalized.matches(&format!("the {label} status")).count(),2,"{normalized}");
        }
    }
}

/// "put a <kind> counter on <it>. Then if it has <N> or more, <rest>" =
/// "... Then if it has <N> or more <kind> counters on it, <rest>" (Mina,
/// Jeweled Minnow), on the authored tokens a named-source trigger rebuilds.
pub(crate) fn rewrite_elliptical_counter_threshold_tokens(tokens: &[OwnedLexToken]) -> Vec<OwnedLexToken> {
    let word = |index: usize| tokens.get(index).and_then(OwnedLexToken::as_word).map(str::to_ascii_lowercase);
    for period in 0..tokens.len() {
        if !tokens[period].is_period() { continue; }
        // "then if it has <amount> or more ,"
        let lead = period + 1;
        let expected = ["then", "if", "it", "has"];
        if !(0..4).all(|offset| word(lead + offset).as_deref() == Some(expected[offset])
            || (offset == 2 && matches!(word(lead + 2).as_deref(), Some("she" | "he")))) { continue; }
        let amount = lead + 4;
        if word(amount).is_none() || word(amount + 1).as_deref() != Some("or") || word(amount + 2).as_deref() != Some("more") { continue; }
        let comma = amount + 3;
        if !tokens.get(comma).is_some_and(OwnedLexToken::is_comma) { continue; }
        // "... put a|an <kind> counter on <object> ."
        if period < 4 { continue; }
        let object = word(period - 1);
        if !matches!(object.as_deref(), Some("it" | "her" | "him" | "this")) { continue; }
        if word(period - 2).as_deref() != Some("on") || word(period - 3).as_deref() != Some("counter") { continue; }
        let Some(put) = (0..period).rev().find(|index| word(*index).as_deref() == Some("put")) else { continue };
        if !matches!(word(put + 1).as_deref(), Some("a" | "an")) { continue; }
        let kind: Vec<String> = (put + 2..period - 3).filter_map(|index| word(index)).collect();
        if kind.is_empty() || kind.len() > 2 || kind.len() != period - 3 - (put + 2) { continue; }
        let end = (comma..tokens.len()).find(|index| tokens[*index].is_period()).unwrap_or(tokens.len());
        let mut out = tokens[..comma].to_vec();
        // The counter's recipient is the same object the threshold reads.
        if matches!(object.as_deref(), Some("her" | "him")) {
            out[period - 1] = OwnedLexToken::word("it", tokens[period - 1].span);
            crate::word_claims::claim_tokens(std::slice::from_ref(&tokens[period - 1]));
        }
        // The completed noun phrase repeats the preceding sentence's own
        // words, so it carries their authored spans.
        out.extend_from_slice(&tokens[put + 2..period - 3]);
        out.push(OwnedLexToken::word("counters", tokens[period - 3].span));
        out.push(tokens[period - 2].clone());
        out.push(OwnedLexToken::word("it", tokens[period - 1].span));
        for token in &tokens[comma..end] {
            if token.as_word().is_some_and(|word| matches!(word.to_ascii_lowercase().as_str(), "her" | "him")) {
                // The personal pronoun is read as that same object.
                crate::word_claims::claim_tokens(std::slice::from_ref(token));
                out.push(OwnedLexToken::word("it", token.span));
            } else {
                out.push(token.clone());
            }
        }
        out.extend_from_slice(&tokens[end..]);
        return out;
    }
    tokens.to_vec()
}

/// "non-angel, non-god creatures" = "non-angel non-god creatures".
fn join_stacked_non_modifiers(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find(", non-") {
        let before = &rest[..at];
        let previous_word = before.rsplit(' ').next().unwrap_or("");
        out.push_str(before);
        if previous_word.to_ascii_lowercase().starts_with("non-") {
            out.push(' ');
        } else {
            out.push_str(", ");
        }
        rest = &rest[at + 2..];
    }
    out.push_str(rest);
    out
}


/// The host card type of "When this Aura enters attached to a <type>, ...",
/// the authored shape [`rewrite_enters_attached_trigger_line`] reads as the
/// Aura's attached object.
fn enters_attached_trigger_host_type(text: &str) -> Option<CardType> {
    let lower = text.to_ascii_lowercase();
    let rest = lower.strip_prefix("when this aura enters attached to ")?;
    let rest = rest.strip_prefix("a ").or_else(|| rest.strip_prefix("an "))?;
    let (noun, _) = rest.split_once(", ")?;
    crate::word_claims::probe_only(|| crate::util::parse_card_type(noun))
}

pub(crate) fn global_payment_explanation_start(text: &str) -> Option<usize> {
    let prefix = reminder_actions::strip_global_payment_explanation(text);
    (prefix.len() < text.len()).then_some(prefix.len())
}
