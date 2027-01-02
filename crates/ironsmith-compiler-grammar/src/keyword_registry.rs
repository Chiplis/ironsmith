use crate::cards::builders::{CardTextError, LineAst};
use crate::recognition::{ParseOutcome, RuleId};
use crate::registry::{
    HeadDiscriminator, RegistryCandidate, RegistryRuleMetadata, resolve_registry_candidates,
};

use super::grammar::document_shapes::{LabelPrefixKind, parse_label_prefix_kind_tokens};
use super::ir::RewriteKeywordLine;
use super::keyword_families::{keyword_line_rules, parse_keyword_dispatch_hint};
use super::lexer::OwnedLexToken;
use super::preprocess::PreprocessedLine;
use super::recognized_document::RecognizedKeywordLine;
use super::token_primitives::split_em_dash_label_prefix_tokens;

pub(super) use super::keyword_payloads::*;

pub fn recognize_keyword_line(
    line: &PreprocessedLine,
) -> Result<Option<RecognizedKeywordLine>, CardTextError> {
    match recognize_keyword_line_cst(line) {
        ParseOutcome::NoMatch => Ok(None),
        ParseOutcome::Match(matched) => Ok(Some(matched.value)),
        ParseOutcome::Error(diagnostic) => Err(diagnostic.into_card_text_error()),
    }
}

pub fn recognize_keyword_line_cst(line: &PreprocessedLine) -> ParseOutcome<RecognizedKeywordLine> {
    let tokens = rewrite_keyword_dash_parse_tokens(&line.tokens);
    let full_parse_tokens = line.info.source_tokens.clone();
    let Some(hint) = parse_keyword_dispatch_hint(&tokens) else {
        return ParseOutcome::NoMatch;
    };
    let rules = keyword_line_rules();
    let mut candidates = Vec::new();
    let mut diagnostics = Vec::new();

    for rule in &rules {
        if !rule.hints.iter().any(|candidate| candidate == &hint) {
            continue;
        }
        let (outcome, registry_claims) =
            crate::word_claims::scoped(|| (rule.parse)(line, &tokens, &full_parse_tokens).within(rule.id));
        match outcome {
            ParseOutcome::Match(matched) => {
                candidates.push(RegistryCandidate::new(
                    RegistryRuleMetadata::distinct(
                        rule.id,
                        HeadDiscriminator::words(hint.head_words()),
                    ),
                    (rule.cst_kind, matched.value),
                    matched.span,
                ).with_claims(registry_claims));
            }
            ParseOutcome::NoMatch => {}
            ParseOutcome::Error(diagnostic) => diagnostics.push(diagnostic),
        }
    }

    match resolve_registry_candidates(
        RuleId::new("keyword-line-registry"),
        candidates,
        diagnostics,
    ) {
        ParseOutcome::Match(matched) => {
            let rule_match = matched.value;
            let (kind, payload) = rule_match.value;
            ParseOutcome::matched(
                RecognizedKeywordLine {
                    info: line.info.clone(),
                    parse_tokens: tokens,
                    full_parse_tokens,
                    kind,
                    payload,
                },
                rule_match.span,
            )
        }
        ParseOutcome::NoMatch => ParseOutcome::NoMatch,
        ParseOutcome::Error(diagnostic) => ParseOutcome::Error(diagnostic),
    }
}
pub fn lower_keyword_line_ast(line: &RewriteKeywordLine) -> Result<LineAst, CardTextError> {
    Ok(line.payload.to_line_ast())
}

#[cfg(any(test, feature = "test-support"))]
pub fn parse_keyword_payload_for_kind(
    mut info: crate::cards::builders::LineInfo,
    text: &str,
    parse_tokens: &[OwnedLexToken],
    full_parse_tokens: &[OwnedLexToken],
    kind: super::recognized_document::KeywordLineKind,
) -> Result<LineAst, CardTextError> {
    info.normalized.normalized = text.to_string();
    let line = PreprocessedLine {
        normalization_input: Default::default(),
        expansion_origins: Vec::new(),
        keyword_reminder: None,
        info,
        tokens: parse_tokens.to_vec(),
    };
    let rule = keyword_line_rules()
        .into_iter()
        .find(|rule| rule.cst_kind == kind)
        .ok_or_else(|| {
            CardTextError::InvariantViolation(format!("no keyword parser registered for {kind:?}"))
        })?;
    let payload = match (rule.parse)(&line, parse_tokens, full_parse_tokens).within(rule.id) {
        ParseOutcome::Match(matched) => matched.value,
        ParseOutcome::NoMatch => {
            return Err(CardTextError::ParseError(format!(
                "keyword parser for {kind:?} did not recognize '{}'",
                line.info.raw_line
            )));
        }
        ParseOutcome::Error(diagnostic) => return Err(diagnostic.into_card_text_error()),
    };
    Ok(payload.to_line_ast())
}

pub fn rewrite_keyword_dash_parse_tokens(tokens: &[OwnedLexToken]) -> Vec<OwnedLexToken> {
    let Some((label_tokens, body_tokens)) = split_em_dash_label_prefix_tokens(tokens) else {
        return tokens.to_vec();
    };

    match parse_label_prefix_kind_tokens(label_tokens) {
        Some(LabelPrefixKind::CouncilChoice) => return body_tokens.to_vec(),
        Some(LabelPrefixKind::PreservedKeyword(_)) => {
            let mut rewritten = Vec::with_capacity(label_tokens.len() + body_tokens.len());
            rewritten.extend(label_tokens.iter().cloned());
            rewritten.extend(body_tokens.iter().cloned());
            return rewritten;
        }
        None => {}
    }

    tokens.to_vec()
}
