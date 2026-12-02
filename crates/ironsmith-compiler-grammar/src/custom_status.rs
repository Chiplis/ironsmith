//! Explicit named-status syntax used by custom mechanic expansion. Names are data.
use crate::cards::builders::{
    EffectAst, KeywordActionAst, PlayerAst, PredicateAst, SourcePredicateAst, SubjectVerbActionAst,
    SubjectVerbRoleAst,
};
use crate::lexer::{OwnedLexToken, TokenKind, token_word_refs};
use crate::target::ObjectFilter;

fn words(tokens: &[OwnedLexToken]) -> Vec<&str> {
    token_word_refs(tokens)
}
fn name(tokens: &[OwnedLexToken]) -> Option<String> {
    if tokens.is_empty() { return None; }
    let tokens = if tokens.first().is_some_and(|token| token.kind == TokenKind::Quote)
        && tokens.last().is_some_and(|token| token.kind == TokenKind::Quote) && tokens.len() > 2 {
        let inner = &tokens[1..tokens.len()-1];
        if inner.iter().any(|token| token.kind == TokenKind::Quote) { return None; }
        inner
    } else {
        if tokens.iter().any(|token| token.kind != TokenKind::Word) { return None; }
        tokens
    };
    // This independently bounded operand is a literal designation name.
    // Preserve authored spelling if source-reference preprocessing annotated
    // one of its words; it is never an executable self-reference.
    let name = crate::lexer::render_literal_token_slice(tokens).to_ascii_lowercase();
    (!name.is_empty()).then_some(name)
}
fn trimmed(tokens: &[OwnedLexToken]) -> &[OwnedLexToken] {
    let end = tokens
        .iter()
        .rposition(|t| !matches!(t.kind, TokenKind::Period | TokenKind::Comma | TokenKind::Semicolon))
        .map_or(0, |i| i + 1);
    &tokens[..end]
}

/// Peel precisely `with[out] the <name> status`, retaining all other filter words.
pub(crate) fn filter_clause(
    tokens: &[OwnedLexToken],
) -> Option<(Vec<OwnedLexToken>, String, bool)> {
    let mut quoted = false;
    for start in 0..tokens.len() {
        if tokens[start].kind == TokenKind::Quote { quoted = !quoted; continue; }
        if quoted { continue; }
        let prefix = words(&tokens[start..tokens.len().min(start + 2)]);
        if !matches!(prefix.as_slice(), ["with" | "without", "the"]) {
            continue;
        }
        let mut quoted_name = false;
        let end = (start + 2..tokens.len()).find(|i| {
            if tokens[*i].kind == TokenKind::Quote { quoted_name = !quoted_name; return false; }
            !quoted_name && tokens[*i].matches_word("status")
        })?;
        let name = name(&tokens[start + 2..end])?;
        let mut base = tokens[..start].to_vec();
        base.extend_from_slice(&tokens[end + 1..]);
        crate::word_claims::claim_tokens(&tokens[start..end + 1]);
        return Some((base, name, prefix[0] == "without"));
    }
    None
}

pub(crate) fn source_condition(tokens: &[OwnedLexToken]) -> Option<PredicateAst> {
    let tokens = trimmed(tokens);
    let end = tokens.len().checked_sub(1)?;
    if words(&tokens[end..]) != ["status"] {
        return None;
    }
    let at = (0..end).find(|i| words(&tokens[*i..*i + 1]) == ["the"])?;
    if tokens[..at]
        .iter()
        .any(|token| token.kind != TokenKind::Word)
    {
        return None;
    }
    let prefix = words(&tokens[..at]);
    let prefix = prefix.strip_prefix(&["if"]).unwrap_or(&prefix);
    let (subject, negative) = if let Some(subject) = prefix.strip_suffix(&["has"]) {
        (subject, false)
    } else if let Some(subject) = prefix.strip_suffix(&["does", "not", "have"]) {
        (subject, true)
    } else if let Some(subject) = prefix.strip_suffix(&["doesn't", "have"]).or_else(|| prefix.strip_suffix(&["doesnt", "have"])) {
        (subject, true)
    } else {
        return None;
    };
    if !matches!(
        subject,
        ["this"] | ["it"]
            | [
                "this",
                "creature"
                    | "permanent"
                    | "artifact"
                    | "enchantment"
                    | "land"
                    | "planeswalker"
                    | "battle"
                    | "card"
            ]
    ) {
        return None;
    }
    let name = name(&tokens[at + 1..end])?;
    let mut filter = ObjectFilter::default();
    filter.custom_statuses.push(name);
    crate::word_claims::claim_tokens(tokens);
    let condition = if subject == ["it"] {
        PredicateAst::ItMatches(filter)
    } else {
        PredicateAst::Source(SourcePredicateAst::SourceMatches(filter))
    };
    Some(if negative {
        PredicateAst::Not(Box::new(condition))
    } else {
        condition
    })
}

pub(crate) fn source_effect(tokens: &[OwnedLexToken]) -> Option<EffectAst> {
    let tokens = trimmed(tokens);
    if words(tokens).starts_with(&["remove", "the"]) {
        let end = tokens.iter().position(|token| token.matches_word("status"))?;
        if !tokens.get(end + 1).is_some_and(|token| token.is_word("from")) { return None; }
        let in_at = (end + 2..tokens.len()).find(|i| tokens[*i].matches_word("in"))?;
        let zone = match words(&tokens[in_at..]).as_slice() {
            ["in", "the", "command", "zone"] => crate::zone::Zone::Command,
            ["in", "exile"] => crate::zone::Zone::Exile,
            _ => return None,
        };
        let status_name = name(&tokens[2..end])?;
        let target = crate::util::parse_target_phrase(&tokens[end + 2..in_at]).ok()?;
        crate::word_claims::claim_tokens(tokens);
        return Some(EffectAst::subject_verb(SubjectVerbRoleAst::Actor, PlayerAst::You,
            SubjectVerbActionAst::KeywordActions(KeywordActionAst::SetPermanentDesignation {
                target, designation: ironsmith_core::PermanentDesignation::CustomStatusInZone {
                    name: status_name, zone, present: false, carry_to_stack: false,
                },
            })));
    }
    // Do not treat an enclosing activation cost as part of this instruction.
    if !tokens.first().is_some_and(|token| token.is_word("give")) {
        return None;
    }
    // The status operand's article is the last unquoted "the" before the
    // status word: the recipient phrase may contain its own ("Give the most
    // recently exiled card the cached status").
    let first_status = tokens.iter().position(|t| words(std::slice::from_ref(t)) == ["status"]);
    let at = match first_status {
        Some(status) if !tokens[..status].iter().any(|token| token.kind == TokenKind::Quote) =>
            tokens[..status].iter().rposition(|t| words(std::slice::from_ref(t)) == ["the"])?,
        _ => tokens.iter().position(|t| words(std::slice::from_ref(t)) == ["the"])?,
    };
    let end = if tokens.get(at + 1).is_some_and(|token| token.kind == TokenKind::Quote) {
        let close = (at + 2..tokens.len()).find(|index| tokens[*index].kind == TokenKind::Quote)?;
        let end = close + 1;
        if words(tokens.get(end..end+1)?) != ["status"] { return None; }
        end
    } else {
        tokens.iter().position(|t| words(std::slice::from_ref(t)) == ["status"])?
    };
    // The ordinary target reader owns target/non-target/reference distinctions.
    // Never infer Source from an arbitrary recipient phrase.
    let target = crate::util::parse_target_phrase(&tokens[1..at]).ok()?;
    // "until it has no +1/+1 counters": a counter-absence lifetime. The kind
    // is read by the ordinary counter-type reader.
    let tail_tokens = trimmed(&tokens[end + 1..]);
    let tail_words = words(tail_tokens);
    if let ["until", "it", "has", "no", ..] = tail_words.as_slice()
        && tail_tokens.len() > 4
        && tokens[..at].iter().all(|token| token.kind == TokenKind::Word)
        && let Some(counter_type) = crate::grammar::filters::parse_counter_type_from_tokens(&tail_tokens[4..])
    {
        let name = name(&tokens[at + 1..end])?;
        crate::word_claims::claim_tokens(tokens);
        return Some(EffectAst::subject_verb(
            SubjectVerbRoleAst::Actor,
            PlayerAst::You,
            SubjectVerbActionAst::KeywordActions(KeywordActionAst::SetPermanentDesignation {
                target,
                designation: ironsmith_core::PermanentDesignation::CustomStatusUntilEvent {
                    name, event: ironsmith_core::CustomStatusExpiryEvent::NoCounters(counter_type),
                },
            }),
        ));
    }
    if tokens[..at]
        .iter()
        .chain(tokens[end + 1..].iter())
        .any(|token| token.kind != TokenKind::Word)
    {
        return None;
    }
    let tail = words(&tokens[end + 1..]);
    let name = name(&tokens[at + 1..end])?;
    let designation = match tail.as_slice() {
        ["in", "exile", "and", "on", "the", "spell", "it", "becomes"] => ironsmith_core::PermanentDesignation::CustomStatusInZone { name, zone: crate::zone::Zone::Exile, present: true, carry_to_stack: true },
        ["in", "the", "command", "zone"] => ironsmith_core::PermanentDesignation::CustomStatusInZone { name, zone: crate::zone::Zone::Command, present: true, carry_to_stack: false },
        ["in", "exile"] => ironsmith_core::PermanentDesignation::CustomStatusInZone { name, zone: crate::zone::Zone::Exile, present: true, carry_to_stack: false },
        [] => ironsmith_core::PermanentDesignation::CustomStatus { name, until_end_of_turn: false },
        ["while", "in", "exile"] => ironsmith_core::PermanentDesignation::CustomStatusInZone { name, zone: ironsmith_core::Zone::Exile, present: true, carry_to_stack: false },
        ["until", "end", "of", "turn"] => ironsmith_core::PermanentDesignation::CustomStatus { name, until_end_of_turn: true },
        ["until", "it", "turns", "face", "up"] => ironsmith_core::PermanentDesignation::CustomStatusUntilEvent { name, event: ironsmith_core::CustomStatusExpiryEvent::TurnsFaceUp },
        ["until", "it", "phases", "in"] => ironsmith_core::PermanentDesignation::CustomStatusUntilEvent { name, event: ironsmith_core::CustomStatusExpiryEvent::PhasesIn },
        _ => return None,
    };
    crate::word_claims::claim_tokens(tokens);
    Some(EffectAst::subject_verb(
        SubjectVerbRoleAst::Actor,
        PlayerAst::You,
        SubjectVerbActionAst::KeywordActions(KeywordActionAst::SetPermanentDesignation {
            target,
            designation,
        }),
    ))
}

pub(crate) fn gained_trigger(tokens: &[OwnedLexToken]) -> Option<(Vec<OwnedLexToken>, String)> {
    let tokens = trimmed(tokens);
    let end = tokens.len().checked_sub(1)?;
    if words(&tokens[end..]) != ["status"] {
        return None;
    }
    let at = (0..end).find(|i| {
        matches!(
            words(&tokens[*i..tokens.len().min(*i + 2)]).as_slice(),
            ["gains" | "gain", "the"]
        )
    })?;
    let name = name(&tokens[at + 2..end])?;
    crate::word_claims::claim_tokens(&tokens[at..]);
    Some((tokens[..at].to_vec(), name))
}
