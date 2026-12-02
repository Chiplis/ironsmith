//! The document-level readings tried before the sentence loop: whole-document
//! shapes ("Choose one or more —", the fight programs, the flat statement
//! split, ...) and the single-sentence statements read complete. They were a
//! first-match ladder in `dispatch_entry`; they are a registry whose rules all
//! run on every document and must agree: the order they are written in no
//! longer defines the language.

use crate::word_primitives::WordWindows as _;
use super::SubjectVerbPrimitiveClause;
use super::dispatch_entry::{
    SentenceInput, parse_complete_become_statement, parse_complete_composable_fight_program,
    parse_complete_compound_gain_statement, parse_complete_create_statement,
    parse_complete_delegated_partition_program, parse_complete_get_pump_statement,
    parse_complete_investigate_statement, parse_complete_simple_subject_verb_sentence,
    parse_delegated_partition_program_prefix, parse_each_player_coin_face_sequence,
    parse_resolving_card_countered_exile_replacement, parse_single_put_counters_effect_chain,
    parse_temporary_per_blocker_tax,
};
use super::dispatch_inner::trim_edge_punctuation;
use super::divvy::try_parse_divvy_sentence_sequence;
use super::sentence_helpers::*;
use crate::cards::builders::{
    CardTextError, ConditionalEffectAst, EffectAst, ForEachEffectAst, IfResultPredicate,
    PermissionEffectAst,
};
use crate::grammar::effects as effect_grammar;
use crate::lexer::{OwnedLexToken, TokenKind, split_lexed_sentences};
use crate::recognition::{ParseDiagnostic, ParseOutcome, RuleId, RuleMatch};
use crate::registry::{
    HeadDiscriminator, RegistryCandidate, RegistryRuleMetadata, resolve_registry_candidates,
};

/// A document handed to the readings: its tokens and its sentences.
pub(super) struct Document<'a> {
    pub(super) tokens: &'a [OwnedLexToken],
    pub(super) sentences: Vec<&'a [OwnedLexToken]>,
}

impl<'a> Document<'a> {
    pub(super) fn new(tokens: &'a [OwnedLexToken]) -> Self {
        Self {
            tokens,
            sentences: split_lexed_sentences(tokens),
        }
    }

    /// A reading's outcome: its error is a committed diagnostic on the document.
    fn outcome(
        &self,
        read: Result<Option<Vec<EffectAst>>, CardTextError>,
    ) -> ParseOutcome<Vec<EffectAst>> {
        match read {
            Ok(Some(effects)) => {
                ParseOutcome::matched(effects, crate::util::span_from_tokens(self.tokens))
            }
            Ok(None) => ParseOutcome::NoMatch,
            Err(error) => ParseOutcome::Error(ParseDiagnostic::from_card_text_error(
                RuleId::new("document-reading"),
                crate::util::span_from_tokens(self.tokens),
                error,
            )),
        }
    }
}

/// One reading: a stable id, the head that admits it, and the reader.
struct Reading {
    id: RuleId,
    head: HeadDiscriminator,
    read: fn(&Document<'_>) -> ParseOutcome<Vec<EffectAst>>,
}

pub(super) const DOCUMENT_REGISTRY: RuleId = RuleId::new("document-reading-registry");

/// The readings, in the order they were ranked.
const DOCUMENT_READINGS: &[Reading] = &[
    Reading {
        id: RuleId::new("complete-comma-filtered-play-permission"), head: HeadDiscriminator::Words(&["you", "may", "cast"]),
        read: |document| document.outcome(read_comma_filtered_play_permission(document)),
    },
    Reading {
        id: RuleId::new("explicit-status-instruction-program"), head: HeadDiscriminator::Any,
        read: |document| document.outcome(read_status_instruction_program(document)),
    },
    Reading {
        id: RuleId::new("imperative-participant-program"), head: HeadDiscriminator::Words(&["for", "each"]),
        read: |document| document.outcome(read_imperative_participant_program(document)),
    },
    Reading {
        id: RuleId::new("selected-card-copy-free-cast"), head: HeadDiscriminator::Words(&["copy"]),
        read: |document| document.outcome(read_selected_card_copy_free_cast(document)),
    },
    Reading {
        id: RuleId::new("declared-any-target-program"),
        head: HeadDiscriminator::Words(&["choose"]),
        read: |document| document.outcome(super::declared_any_target::parse(document.tokens)),
    },
    Reading {
        id: RuleId::new("resolving-card-countered-exile-replacement"),
        head: HeadDiscriminator::Any,
        read: |document| {
            document.outcome(read_resolving_card_countered_exile_replacement(document))
        },
    },
    Reading {
        id: RuleId::new("temporary-per-blocker-tax"),
        head: HeadDiscriminator::Any,
        read: |document| document.outcome(read_temporary_per_blocker_tax(document)),
    },
    Reading {
        id: RuleId::new("choice-complement"),
        head: HeadDiscriminator::Any,
        read: |document| document.outcome(read_choice_complement(document)),
    },
    Reading {
        id: RuleId::new("exile-then-return-same-object"),
        head: HeadDiscriminator::Any,
        read: |document| document.outcome(read_exile_then_return_same_object(document)),
    },
    Reading {
        id: RuleId::new("reveal-source-exiled-permanents"),
        head: HeadDiscriminator::Any,
        read: |document| document.outcome(read_reveal_source_exiled_permanents(document)),
    },
    Reading {
        id: RuleId::new("each-player-may-discard-hand-and-draw"),
        head: HeadDiscriminator::Any,
        read: |document| document.outcome(read_each_player_may_discard_hand_and_draw(document)),
    },
    Reading {
        id: RuleId::new("conditional-put-counters"),
        head: HeadDiscriminator::Any,
        read: |document| document.outcome(read_conditional_put_counters(document)),
    },
    Reading {
        id: RuleId::new("repeat-following-process"),
        head: HeadDiscriminator::Any,
        read: |document| document.outcome(read_repeat_following_process(document)),
    },
    Reading {
        id: RuleId::new("emblem-payload"),
        head: HeadDiscriminator::Any,
        read: |document| document.outcome(read_emblem_payload(document)),
    },
    Reading {
        id: RuleId::new("complete-create"),
        head: HeadDiscriminator::Any,
        read: |document| document.outcome(read_complete_create(document)),
    },
    Reading {
        id: RuleId::new("complete-investigate"),
        head: HeadDiscriminator::Any,
        read: |document| document.outcome(read_complete_investigate(document)),
    },
    Reading {
        id: RuleId::new("complete-kicked-search-replacement-bundle"),
        head: HeadDiscriminator::Any,
        read: |document| document.outcome(read_complete_kicked_search_replacement_bundle(document)),
    },
    Reading {
        id: RuleId::new("complete-delegated-partition"),
        head: HeadDiscriminator::Any,
        read: |document| document.outcome(read_complete_delegated_partition(document)),
    },
    Reading {
        id: RuleId::new("each-player-coin-face"),
        head: HeadDiscriminator::Any,
        read: |document| document.outcome(read_each_player_coin_face(document)),
    },
    Reading {
        id: RuleId::new("divvy"),
        head: HeadDiscriminator::Any,
        read: |document| document.outcome(read_divvy(document)),
    },
    Reading {
        id: RuleId::new("delegated-partition-program-prefix"),
        head: HeadDiscriminator::Any,
        read: |document| document.outcome(read_delegated_partition_program_prefix(document)),
    },
    Reading {
        id: RuleId::new("complete-composable-fight"),
        head: HeadDiscriminator::Any,
        read: |document| document.outcome(read_complete_composable_fight(document)),
    },
    Reading {
        id: RuleId::new("cant-effect"),
        head: HeadDiscriminator::Any,
        read: |document| document.outcome(read_cant_effect(document)),
    },
    Reading {
        id: RuleId::new("serial-target-pt-modifiers"),
        head: HeadDiscriminator::Any,
        read: |document| document.outcome(read_serial_target_pt_modifiers(document)),
    },
    Reading {
        id: RuleId::new("compound-damage-fanout"),
        head: HeadDiscriminator::Any,
        read: |document| document.outcome(read_compound_damage_fanout(document)),
    },
    Reading {
        id: RuleId::new("complete-compound-gain"),
        head: HeadDiscriminator::Any,
        read: |document| document.outcome(read_complete_compound_gain(document)),
    },
    Reading {
        id: RuleId::new("keyword-bundle-pump"),
        head: HeadDiscriminator::Any,
        read: |document| document.outcome(read_keyword_bundle_pump(document)),
    },
    Reading {
        id: RuleId::new("effect-clause-with-trailing-if"),
        head: HeadDiscriminator::Any,
        read: |document| document.outcome(read_effect_clause_with_trailing_if(document)),
    },
    Reading {
        // "<effect> unless a player has this creature deal N damage to
        // them" (Barbarian Bully): an any-player punisher choice.
        id: RuleId::new("unless-any-player-has-source-deal-damage"),
        head: HeadDiscriminator::Any,
        read: |document| {
            document.outcome(match document.sentences.as_slice() {
                [sentence] if crate::lexer::parser_token_word_refs(sentence)
                    .word_windows(3)
                    .any(|words| words == ["unless", "a", "player"] || words == ["unless", "any", "player"]) =>
                {
                    super::subject_verb_primitives::parse_sentence_damage_unless_controller_has_source_deal_damage(
                        super::subject_verb_primitives::SubjectVerbPrimitiveClause::new(sentence),
                    )
                }
                _ => Ok(None),
            })
        },
    },
    Reading {
        id: RuleId::new("complete-get-pump"),
        head: HeadDiscriminator::Any,
        read: |document| document.outcome(read_complete_get_pump(document)),
    },
    Reading {
        id: RuleId::new("unblock-sole-blocked-attackers"),
        head: HeadDiscriminator::Any,
        read: |document| {
            document.outcome(Ok(match document.sentences.as_slice() {
                [sentence] => super::statement_readings::parse_unblock_sole_blocked_attackers_sentence(
                    sentence,
                ),
                _ => None,
            }))
        },
    },
    Reading {
        id: RuleId::new("complete-become"),
        head: HeadDiscriminator::Any,
        read: |document| document.outcome(read_complete_become(document)),
    },
    Reading {
        id: RuleId::new("sentence-you-and-attacking-player-each-draw-and-lose"),
        head: HeadDiscriminator::Any,
        read: |document| {
            document.outcome(read_sentence_you_and_attacking_player_each_draw_and_lose(
                document,
            ))
        },
    },
    Reading {
        id: RuleId::new("sentence-each-opponent-draws-then-you-draw-per-opponent"),
        head: HeadDiscriminator::Any,
        read: |document| {
            document.outcome(read_sentence_each_opponent_draws_then_you_draw_per_opponent(document))
        },
    },
    Reading {
        id: RuleId::new("each-opponent-attacking-that-player-does-the-same"),
        head: HeadDiscriminator::Any,
        read: |document| {
            document.outcome(read_each_opponent_attacking_that_player_does_the_same(
                document,
            ))
        },
    },
    Reading {
        id: RuleId::new("next-end-step-followups"),
        head: HeadDiscriminator::Any,
        read: |document| document.outcome(read_next_end_step_followups(document)),
    },
    Reading {
        id: RuleId::new("for-each-target-players"),
        head: HeadDiscriminator::Any,
        read: |document| document.outcome(read_for_each_target_players(document)),
    },
    Reading {
        id: RuleId::new("for-each-participant"),
        head: HeadDiscriminator::Any,
        read: |document| document.outcome(read_for_each_participant(document)),
    },
    Reading {
        id: RuleId::new("complete-simple-subject-verb"),
        head: HeadDiscriminator::Any,
        read: |document| document.outcome(read_complete_simple_subject_verb(document)),
    },
    Reading {
        id: RuleId::new("leading-player-may"),
        head: HeadDiscriminator::Any,
        read: |document| document.outcome(read_leading_player_may(document)),
    },
];

/// The document's reading, if a rule has one. Every reading whose head admits
/// the document runs; two readings that disagree are an ambiguity.
pub(super) fn read_document(document: &Document<'_>) -> ParseOutcome<RuleMatch<Vec<EffectAst>>> {
    let head = crate::lexer::parser_token_word_refs(document.tokens)
        .first()
        .copied()
        .unwrap_or("");
    let mut candidates = Vec::new();
    let mut diagnostics = Vec::new();
    for reading in DOCUMENT_READINGS {
        if !reading.head.accepts(head) {
            continue;
        }
        let (registry_outcome, registry_claims) =
            crate::word_claims::scoped(|| (reading.read)(document).within(reading.id));
        match registry_outcome {
            ParseOutcome::Match(matched) => candidates.push(RegistryCandidate::new(
                RegistryRuleMetadata::distinct(reading.id, reading.head),
                matched.value,
                matched.span,
            ).with_claims(registry_claims)),
            ParseOutcome::NoMatch => {}
            ParseOutcome::Error(diagnostic) => diagnostics.push(diagnostic),
        }
    }
    // Equal readings from two rules are one reading, as the registry deduplicated.
    let mut distinct: Vec<RegistryCandidate<Vec<EffectAst>>> = Vec::new();
    for candidate in candidates {
        match distinct.iter_mut().find(|kept| kept.value == candidate.value) {
            // Both rules read the same meaning; either one's words are read.
            Some(kept) => kept.claims.extend(&candidate.claims),
            None => distinct.push(candidate),
        }
    }
    resolve_registry_candidates(DOCUMENT_REGISTRY, distinct, diagnostics)
}

fn read_resolving_card_countered_exile_replacement(
    document: &Document<'_>,
) -> Result<Option<Vec<EffectAst>>, CardTextError> {
    let tokens = document.tokens;
    if let Some(effect) = parse_resolving_card_countered_exile_replacement(tokens) {
        return Ok(Some(vec![effect]));
    }
    Ok(None)
}
fn read_temporary_per_blocker_tax(
    document: &Document<'_>,
) -> Result<Option<Vec<EffectAst>>, CardTextError> {
    let tokens = document.tokens;
    // This complete turn-scoped blocking tax contains both `can't` and an
    // `unless` payment tail. Claim its grammar-proven effect shape before
    // broad restriction-chain parsing can split that tail as a second
    // restriction subject.
    // This complete turn-scoped blocking tax contains both `can't` and an
    // `unless` payment tail. Claim its grammar-proven effect shape before
    // broad restriction-chain parsing can split that tail as a second
    // restriction subject.
    if let Some(effect) = parse_temporary_per_blocker_tax(tokens)? {
        return Ok(Some(vec![effect]));
    }
    Ok(None)
}
fn read_choice_complement(
    document: &Document<'_>,
) -> Result<Option<Vec<EffectAst>>, CardTextError> {
    let tokens = document.tokens;
    // A choice-complement program owns its comma-separated keep slots and
    // trailing `then sacrifices the rest` action. Preserve that complete
    // typed shape before generic statement coordination splits either part.
    // A choice-complement program owns its comma-separated keep slots and
    // trailing `then sacrifices the rest` action. Preserve that complete
    // typed shape before generic statement coordination splits either part.
    if split_lexed_sentences(tokens).len() == 1
        && let Some(effect) = super::dispatch_inner::parse_choice_complement_subject_verb(tokens)?
    {
        return Ok(Some(vec![effect]));
    }
    Ok(None)
}
fn read_exile_then_return_same_object(
    document: &Document<'_>,
) -> Result<Option<Vec<EffectAst>>, CardTextError> {
    let tokens = document.tokens;
    // A same-object blink owns the complete comma-then sentence, including
    // inline battlefield-entry modifiers. Claim that grammar-proven program
    // before the broad single subject/verb route accepts only exile+return
    // and silently discards `with ... counter on it`.
    // A same-object blink owns the complete comma-then sentence, including
    // inline battlefield-entry modifiers. Claim that grammar-proven program
    // before the broad single subject/verb route accepts only exile+return
    // and silently discards `with ... counter on it`.
    if let Some(effects) =
        super::dispatch_inner::parse_exile_then_return_same_object_sentence(tokens)?
    {
        return Ok(effects).map(Some);
    }
    Ok(None)
}
fn read_reveal_source_exiled_permanents(
    document: &Document<'_>,
) -> Result<Option<Vec<EffectAst>>, CardTextError> {
    let tokens = document.tokens;
    // A source-linked exile reveal owns both the face-up action and the
    // permanent subset move inside one quantified player loop. Claim the
    // complete typed sequence before broad participant-clause parsing can
    // accept the `Each player` head and reject its compound action tail.
    // A source-linked exile reveal owns both the face-up action and the
    // permanent subset move inside one quantified player loop. Claim the
    // complete typed sequence before broad participant-clause parsing can
    // accept the `Each player` head and reject its compound action tail.
    if let Some(effects) =
        super::chain_carry::parse_reveal_source_exiled_permanents_sentence_lexed(tokens)
    {
        return Ok(Some(
            super::chain_carry::preserve_coordinated_effect_chain_surface(tokens, effects),
        ));
    }
    Ok(None)
}
fn read_each_player_may_discard_hand_and_draw(
    document: &Document<'_>,
) -> Result<Option<Vec<EffectAst>>, CardTextError> {
    let tokens = document.tokens;
    // This complete optional wheel has one shared `may` scope around both
    // actions. Claim the grammar-proven program before generic coordination
    // sends the draw suffix into the discard-count parser.
    // This complete optional wheel has one shared `may` scope around both
    // actions. Claim the grammar-proven program before generic coordination
    // sends the draw suffix into the discard-count parser.
    if effect_grammar::sacrifice_discard_shapes::parse_each_player_may_discard_hand_and_draw_tokens(
        tokens,
    )
    .is_some()
    {
        return super::parse_effect_chain_lexed(tokens).map(Some);
    }
    Ok(None)
}
/// A frontend-authored bounded program uses unquoted semicolons for its
/// internal sentence boundaries so the enclosing period still closes its scope.
/// Restore those boundaries only inside the already bounded token slice.
pub(crate) fn parse_bounded_program(tokens: &[OwnedLexToken]) -> Result<Vec<EffectAst>, CardTextError> {
    let mut body = tokens.to_vec();
    let mut quoted = false;
    let mut depth = 0usize;
    for token in &mut body {
        if token.kind == TokenKind::Quote { quoted = !quoted; }
        else if !quoted {
            match token.kind {
                TokenKind::LBracket => depth += 1,
                TokenKind::RBracket => depth = depth.saturating_sub(1),
                TokenKind::Semicolon if depth == 0 => token.kind = TokenKind::Period,
                _ => {},
            }
        }
    }
    crate::clause_support::parse_effect_sentences_lexed(&body)
}




/// One non-targeted card is copied and its copy may be cast immediately.
/// Existing CastTagged(as_copy) owns CR707.12's copy/cast continuation, exactly
/// as the plural linked-exile copy/cast reader does for each selected card.
fn read_imperative_participant_program(document: &Document<'_>) -> Result<Option<Vec<EffectAst>>, CardTextError> {
    let Some(first) = document.sentences.first() else { return Ok(None); };
    let words = crate::lexer::parser_token_word_refs(first);
    if !words.starts_with(&["for", "each"]) || !words.windows(2).any(|words| words == ["you", "may"]) { return Ok(None); }
    let Some(shape) = crate::grammar::effects::for_each_shapes::parse_participant_clause_shape(first) else { return Ok(None); };
    if shape.participant_is_actor || !crate::lexer::parser_token_word_refs(shape.inner_tokens).starts_with(&["you", "may"]) { return Ok(None); }
    let effect = super::for_each_helpers::parse_imperative_optional_participant(first)?.ok_or_else(|| CardTextError::ParseError(format!("complete imperative participant program has no participant reader: {}", crate::lexer::render_token_slice(first))))?;
    crate::word_claims::claim_tokens(&first[..first.len()-shape.inner_tokens.len()]);
    let mut output = vec![effect];
    for sentence in document.sentences.iter().skip(1) { output.extend(crate::clause_support::parse_effect_sentences_lexed(sentence)?); }
    Ok(Some(output))
}

/// A leading "unless" owns its whole consequence.
pub(super) fn parse_leading_unless(tokens: &[OwnedLexToken]) -> Result<Option<Vec<EffectAst>>, CardTextError> {
    let tokens = crate::util::trim_edge_punctuation_tokens(tokens);
    let Some(split) = effect_grammar::parse_leading_unless_clause_split_tokens(tokens) else { return Ok(None) };
    let condition = crate::util::trim_edge_punctuation_tokens(&tokens[split.condition]);
    let consequence = crate::util::trim_edge_punctuation_tokens(&tokens[split.effect]);
    if condition.is_empty() || consequence.is_empty() { return Ok(None); }
    let effects = crate::clause_support::parse_effect_sentences_lexed(consequence)?;
    if effects.is_empty() { return Ok(None); }
    let Some(effect) = super::try_build_unless(effects, SubjectVerbPrimitiveClause::new(condition), 0)? else {
        return Ok(None);
    };
    Ok(Some(vec![effect]))
}




fn read_selected_card_copy_free_cast(document: &Document<'_>) -> Result<Option<Vec<EffectAst>>, CardTextError> {
    let [first, second, rest @ ..] = document.sentences.as_slice() else { return Ok(None); };
    let first = crate::util::trim_edge_punctuation_tokens(first);
    if first.len() < 3 || !first[0].is_word("copy") || !first[1].is_any_word(&["a", "an"]) { return Ok(None); }
    if crate::lexer::parser_token_word_refs(second).as_slice() != ["you", "may", "cast", "the", "copy", "without", "paying", "its", "mana", "cost"] { return Ok(None); }
    if !first.iter().any(|token| token.matches_word("card")) || first.iter().any(|token| token.matches_word("target")) { return Ok(None); }
    let filter = crate::object_filters::parse_object_filter(&first[2..], false)?;
    if !filter.zone.is_some_and(|zone| zone != crate::zone::Zone::Stack) { return Ok(None); }
    let tag = crate::util::helper_tag_for_tokens(first, "copied_card");
    crate::word_claims::claim_tokens(&first[..2]);
    crate::word_claims::claim_tokens(second);
    let mut output = vec![EffectAst::ObjectChoices(crate::cards::builders::ObjectChoiceEffectAst::ChooseObjects {
        filter, count: crate::effect::ChoiceCount::exactly(1), count_value: None,
        player: crate::cards::builders::PlayerAst::You, tag: tag.clone(),
    }), EffectAst::Permissions(crate::cards::builders::PermissionEffectAst::MayByPlayer {
        player: crate::cards::builders::PlayerAst::You,
        effects: vec![EffectAst::subject_verb_cast_tagged(tag, crate::cards::builders::PlayerAst::You, false, true, true, None)],
    })];
    for sentence in rest { output.extend(crate::clause_support::parse_effect_sentences_lexed(sentence)?); }
    Ok(Some(output))
}








/// "Repeat the following process X times. <process sentences>" (Torment of
/// Hailfire): the remaining sentences run the given number of times.
fn read_repeat_following_process(
    document: &Document<'_>,
) -> Result<Option<Vec<EffectAst>>, CardTextError> {
    let [first, rest @ ..] = document.sentences.as_slice() else {
        return Ok(None);
    };
    if rest.is_empty() {
        return Ok(None);
    }
    if first.iter().any(|token| !matches!(token.kind, TokenKind::Word | TokenKind::Comma | TokenKind::Period)) {
        return Ok(None);
    }
    let binding_start = first.iter().position(|token| token.matches_word("where"));
    let header = binding_start.map_or(*first, |index| &first[..index]);
    let words = crate::lexer::parser_token_word_refs(header);
    let count_word = match words.as_slice() {
        ["repeat", "the", "following", "process", count, "times"] => *count,
        _ => return Ok(None),
    };
    let count = if count_word == "x" {
        if let Some(index) = binding_start {
            let Some(value) = super::dispatch_entry::parse_exact_where_x_value_expression(&first[index..]) else {
                return Ok(None);
            };
            value
        } else {
            crate::effect::Value::X
        }
    } else if let Some(count) = crate::util::parse_number_word_u32(count_word) {
        if binding_start.is_some() { return Ok(None); }
        crate::effect::Value::Fixed(count as i32)
    } else {
        return Ok(None);
    };
    let first_end = first.as_ptr() as usize - document.tokens.as_ptr() as usize;
    let first_end = first_end / std::mem::size_of::<OwnedLexToken>() + first.len();
    let Some(process_tokens) = document.tokens.get(first_end..) else {
        return Ok(None);
    };
    let effects = crate::clause_support::parse_effect_sentences_lexed(process_tokens)?;
    if effects.is_empty() {
        return Ok(None);
    }
    // Only the independently validated repeat header belongs to this reader.
    // The expression and body retain their own readers and token ownership.
    crate::word_claims::claim_for_line(header);
    Ok(Some(vec![EffectAst::ForEach(
        ForEachEffectAst::RepeatEffects { count, effects },
    )]))
}

fn read_conditional_put_counters(
    document: &Document<'_>,
) -> Result<Option<Vec<EffectAst>>, CardTextError> {
    // This reader owns one conditional counter statement. Later sentences
    // (including Otherwise) belong to the document's control-flow composer.
    if document.sentences.len() != 1 {
        return Ok(None);
    }
    let tokens = document.tokens;
    if effect_grammar::split_conditional_sentence_family_head_lexed(tokens).is_some() {
        let ParseOutcome::Match(plan) = effect_grammar::control_flow::recognize_control_flow(tokens) else {
            return Ok(None);
        };
        // Ownership follows the consequence, not words in the condition:
        // "If you put ... counters this way, draw a card" is a draw body.
        let words = crate::lexer::parser_token_word_refs(plan.value.body_tokens);
        if words.first() == Some(&"put")
            && words
                .iter()
                .any(|word| matches!(*word, "counter" | "counters"))
            && let Some(effects) = effect_grammar::parse_conditional_sentence_family_lexed(
                tokens,
                parse_single_put_counters_effect_chain,
            )?
        {
            return Ok(Some(effects));
        }
    }
    Ok(None)
}

#[cfg(test)]
mod conditional_counter_ownership_tests {
    use super::*;

    #[test]
    fn repeat_header_composes_an_exact_value_binding_with_independent_actions() {
        let tokens = crate::lexer::lex_line(
            "Repeat the following process X times, where X is this creature's power. Draw a card. You gain 1 life.", 0).unwrap();
        let effects = read_repeat_following_process(&Document::new(&tokens)).unwrap().unwrap();
        let [EffectAst::ForEach(ForEachEffectAst::RepeatEffects { count, effects })] = effects.as_slice() else {
            panic!("missing complete repeat program: {effects:?}");
        };
        assert!(matches!(count.unhinted(), crate::effect::Value::PowerOf(source)
            if matches!(source.unhinted(), crate::target::ChooseSpec::Source)));
        assert_eq!(effects.len(), 2);
        for header in [
            "Repeat the following process X times, where Y is this creature's power",
            "Repeat the following process 3 times, where X is this creature's power",
            "Repeat the following process X times, where X is this creature's power unless you pay",
            "Repeat the following process X times {2}",
        ] {
            let tokens = crate::lexer::lex_line(&format!("{header}. Draw a card."), 0).unwrap();
            assert!(read_repeat_following_process(&Document::new(&tokens)).unwrap().is_none(), "{header}");
        }
    }

    #[test]
    fn conditional_counter_reader_owns_only_counter_consequences() {
        let draw = crate::lexer::lex_line(
            "if you put two or more +1/+1 counters on creatures this way, draw a card.", 0).unwrap();
        assert!(read_conditional_put_counters(&Document::new(&draw)).unwrap().is_none());
        let put = crate::lexer::lex_line(
            "if you control an artifact, put a +1/+1 counter on target creature.", 0).unwrap();
        assert!(read_conditional_put_counters(&Document::new(&put)).unwrap().is_some());
    }
}

fn read_emblem_payload(document: &Document<'_>) -> Result<Option<Vec<EffectAst>>, CardTextError> {
    let tokens = document.tokens;
    if effect_grammar::emblem_shapes::parse_damaged_player_emblem_payload_tokens(tokens)
        .or_else(|| effect_grammar::emblem_shapes::parse_emblem_payload_tokens(tokens))
        .is_some_and(|shape| shape.requires_whole_sentence_dispatch)
        && let Some(effect) = super::zone_handlers::parse_emblem_action(tokens, None)
    {
        return Ok(Some(vec![effect]));
    }
    Ok(None)
}
fn read_complete_create(document: &Document<'_>) -> Result<Option<Vec<EffectAst>>, CardTextError> {
    let tokens = document.tokens;
    if let Some(effects) = parse_complete_create_statement(tokens)? {
        return Ok(Some(effects));
    }
    Ok(None)
}
fn read_complete_investigate(
    document: &Document<'_>,
) -> Result<Option<Vec<EffectAst>>, CardTextError> {
    let tokens = document.tokens;
    if let Some(effects) = parse_complete_investigate_statement(tokens)? {
        return Ok(Some(effects));
    }
    Ok(None)
}
fn read_complete_kicked_search_replacement_bundle(
    document: &Document<'_>,
) -> Result<Option<Vec<EffectAst>>, CardTextError> {
    let tokens = document.tokens;
    if let Some(effects) =
        super::bundle_rules::parse_complete_kicked_search_replacement_bundle(tokens)?
    {
        return Ok(Some(effects));
    }
    Ok(None)
}
fn read_complete_delegated_partition(
    document: &Document<'_>,
) -> Result<Option<Vec<EffectAst>>, CardTextError> {
    let tokens = document.tokens;
    if let Some(effects) = parse_complete_delegated_partition_program(tokens) {
        return Ok(Some(effects));
    }
    Ok(None)
}
fn read_each_player_coin_face(
    document: &Document<'_>,
) -> Result<Option<Vec<EffectAst>>, CardTextError> {
    let sentences = &document.sentences;
    // A physical heads/tails follow-up is correlated with the result of the
    // preceding per-player flip. Claim the grammar-proven pair before broad
    // independent-statement parsing turns both sentences into unrelated
    // `ForEachPlayer` programs.
    // A physical heads/tails follow-up is correlated with the result of the
    // preceding per-player flip. Claim the grammar-proven pair before broad
    // independent-statement parsing turns both sentences into unrelated
    // `ForEachPlayer` programs.
    if let Some(effects) = parse_each_player_coin_face_sequence(&sentences)? {
        return Ok(Some(effects));
    }
    Ok(None)
}
fn read_divvy(document: &Document<'_>) -> Result<Option<Vec<EffectAst>>, CardTextError> {
    let sentences = &document.sentences;
    let divvy_sentences = sentences
        .iter()
        .map(|sentence| SentenceInput::from_lexed(sentence))
        .collect::<Vec<_>>();
    if let Some(effects) = try_parse_divvy_sentence_sequence(&divvy_sentences)? {
        return Ok(Some(effects));
    }
    Ok(None)
}
fn read_delegated_partition_program_prefix(
    document: &Document<'_>,
) -> Result<Option<Vec<EffectAst>>, CardTextError> {
    let sentences = &document.sentences;
    if let Some(effects) = parse_delegated_partition_program_prefix(&sentences)? {
        return Ok(Some(effects));
    }
    Ok(None)
}
fn read_complete_composable_fight(
    document: &Document<'_>,
) -> Result<Option<Vec<EffectAst>>, CardTextError> {
    let tokens = document.tokens;
    if let Some(effects) = parse_complete_composable_fight_program(tokens)? {
        return Ok(Some(effects));
    }
    Ok(None)
}
fn read_cant_effect(document: &Document<'_>) -> Result<Option<Vec<EffectAst>>, CardTextError> {
    let sentences = &document.sentences;
    if let [sentence] = sentences.as_slice()
        // The outer conditional owns its predicate and consequence. A nested
        // restriction's duration cannot commit this whole-document probe to
        // parsing the predicate as a restriction subject. Keep the same
        // ownership boundary as the statement registry; the low-level cant
        // grammar still supports its specialized conditional restriction forms.
        && !sentence
            .first()
            .is_some_and(|token| token.is_any_word(&["if", "unless"]))
        && !sentence.iter().any(|token| token.kind == TokenKind::Quote)
        && super::lex_chain_helpers::split_effect_chain_on_and_lexed(sentence).len() == 1
        && let Some(effects) = super::parse_cant_effect_sentence_lexed(sentence)?
    {
        return Ok(Some(effects));
    }
    Ok(None)
}
fn read_serial_target_pt_modifiers(
    document: &Document<'_>,
) -> Result<Option<Vec<EffectAst>>, CardTextError> {
    let sentences = &document.sentences;
    if let [sentence] = sentences.as_slice()
        && !sentence.iter().any(|token| token.kind == TokenKind::Quote)
        && let Some(effects) =
            super::fanout_family::parse_serial_target_pt_modifiers_sentence(sentence)?
    {
        return Ok(Some(effects));
    }
    Ok(None)
}
fn read_compound_damage_fanout(
    document: &Document<'_>,
) -> Result<Option<Vec<EffectAst>>, CardTextError> {
    let sentences = &document.sentences;
    // A paired damage sentence with one spent-to-cast condition per arm is
    // one grammar-proven fanout. The broad standalone subject/verb leaf below
    // can otherwise accept only the final damage arm after preprocessing has
    // normalized the source text, silently dropping the first condition.
    // A paired damage sentence with one spent-to-cast condition per arm is
    // one grammar-proven fanout. The broad standalone subject/verb leaf below
    // can otherwise accept only the final damage arm after preprocessing has
    // normalized the source text, silently dropping the first condition.
    if let [sentence] = sentences.as_slice()
        && let Some(effects) =
            super::fanout_family::parse_compound_damage_fanout_sentence(sentence)?
    {
        return Ok(Some(effects));
    }
    Ok(None)
}
fn read_complete_compound_gain(
    document: &Document<'_>,
) -> Result<Option<Vec<EffectAst>>, CardTextError> {
    let sentences = &document.sentences;
    if let [sentence] = sentences.as_slice()
        && !sentence.iter().any(|token| token.kind == TokenKind::Quote)
        && let Some(effects) = parse_complete_compound_gain_statement(sentence)?
    {
        return Ok(Some(effects));
    }
    Ok(None)
}
fn read_keyword_bundle_pump(
    document: &Document<'_>,
) -> Result<Option<Vec<EffectAst>>, CardTextError> {
    let sentences = &document.sentences;
    // Every `if it has ...` fragment in a keyword ladder is a condition on
    // one pump arm, not a trailing condition on the complete sentence. Give
    // the grammar-proven ladder priority over the broad trailing-if route.
    // Every `if it has ...` fragment in a keyword ladder is a condition on
    // one pump arm, not a trailing condition on the complete sentence. Give
    // the grammar-proven ladder priority over the broad trailing-if route.
    if let [sentence] = sentences.as_slice()
        && let Some(effects) =
            super::subject_verb_special_recognizers::parse_keyword_bundle_pump_sentence(sentence)?
    {
        return Ok(Some(effects));
    }
    Ok(None)
}
fn read_effect_clause_with_trailing_if(
    document: &Document<'_>,
) -> Result<Option<Vec<EffectAst>>, CardTextError> {
    let sentences = &document.sentences;
    let [sentence] = sentences.as_slice() else {
        return Ok(None);
    };
    // Two conditions joined by "and" are the conditional damage pair's; a run of them is the keyword bundle's.
    if sentence.iter().filter(|token| token.matches_word("if")).count() >= 2 {
        return Ok(None);
    }
    // "..., except it has X if it doesn't have X": the condition belongs to
    // the copy exception, not to the whole effect (the become reading owns it).
    if crate::grammar::structure::split_trailing_if_clause_lexed(sentence)
        .is_some_and(|trailing| trailing.leading_tokens.iter().any(|token| token.matches_word("except")))
    {
        return Ok(None);
    }
    // A pump-and-grant with a trailing condition is the compound gain statement's, which keeps the condition.
    if crate::grammar::structure::split_trailing_if_clause_lexed(sentence).is_some_and(|trailing| {
        effect_grammar::gain_ability_shapes::parse_get_then_ability_shape(trailing.leading_tokens)
            .is_some()
            || effect_grammar::gain_ability_shapes::parse_gain_then_get_shape(
                trailing.leading_tokens,
            )
            .is_some()
    }) {
        return Ok(None);
    }
    if let [sentence] = sentences.as_slice()
        && !sentence.iter().any(|token| token.kind == TokenKind::Quote)
        && effect_grammar::subject_verb_registry_shapes::parse_registry_next_end_step_shape(
            sentence,
        )
        .is_none()
        && crate::grammar::structure::split_trailing_if_clause_lexed(sentence).is_some()
        && let Ok(effect) = super::chain_carry::parse_effect_clause_with_trailing_if_lexed(sentence)
    {
        return Ok(Some(vec![effect]));
    }
    Ok(None)
}
fn read_complete_get_pump(
    document: &Document<'_>,
) -> Result<Option<Vec<EffectAst>>, CardTextError> {
    let sentences = &document.sentences;
    if let [sentence] = sentences.as_slice()
        && !sentence.iter().any(|token| token.kind == TokenKind::Quote)
        && let Some(effect) = parse_complete_get_pump_statement(sentence)?
    {
        return Ok(Some(vec![effect]));
    }
    Ok(None)
}
fn read_complete_become(document: &Document<'_>) -> Result<Option<Vec<EffectAst>>, CardTextError> {
    let sentences = &document.sentences;
    if let [sentence] = sentences.as_slice()
        && !sentence.iter().any(|token| token.kind == TokenKind::Quote)
        && let Some(effect) = parse_complete_become_statement(sentence)?
    {
        return Ok(Some(vec![effect]));
    }
    Ok(None)
}
/// "Create a Gold token. Each opponent attacking that player does the same."
/// (Curse of Opulence): the first sentence's actions are repeated for every
/// opponent attacking the enchanted player.
fn read_each_opponent_attacking_that_player_does_the_same(
    document: &Document<'_>,
) -> Result<Option<Vec<EffectAst>>, CardTextError> {
    let sentences = &document.sentences;
    let [first, second] = sentences.as_slice() else {
        return Ok(None);
    };
    let second_words = crate::lexer::token_word_refs(second);
    let Some(tail) = second_words.strip_prefix(&["each", "opponent", "attacking", "that", "player"]) else {
        return Ok(None);
    };
    let effects = crate::clause_support::parse_effect_sentences_lexed(first)?;
    let repeated_basis = if tail == ["does", "the", "same"] {
        effects.clone()
    } else {
        // The same relational player subject may carry its own explicit
        // action ("... untaps all nonland permanents they control").
        let start = crate::lexer::parser_token_word_positions(second)
            .get(5)
            .map(|(index, _)| *index)
            .unwrap_or(second.len());
        if start == second.len() {
            return Ok(None);
        }
        crate::clause_support::parse_effect_sentences_lexed(&second[start..])?
    };
    let mut repeated = Vec::with_capacity(repeated_basis.len());
    for effect in repeated_basis {
        let EffectAst::SubjectVerb(mut subject_verb) = effect else {
            return Ok(None);
        };
        subject_verb.subject.player = crate::cards::builders::PlayerAst::That;
        repeated.push(EffectAst::SubjectVerb(subject_verb));
    }
    // The relational subject, and "does the same" when it replays the
    // first sentence.
    let read = if tail == ["does", "the", "same"] { second_words.len() } else { 5 };
    crate::word_claims::claim_words(&second_words[..read]);
    let mut out = effects;
    out.push(EffectAst::ForEach(ForEachEffectAst::ForEachPlayersFiltered {
        sequential: false,
        filter: crate::target::PlayerFilter::opponents_attacking_event_defender(),
        effects: repeated,
    }));
    Ok(Some(out))
}

fn read_sentence_each_opponent_draws_then_you_draw_per_opponent(
    document: &Document<'_>,
) -> Result<Option<Vec<EffectAst>>, CardTextError> {
    let sentences = &document.sentences;
    if let [sentence] = sentences.as_slice()
        && let Some(effects) = super::subject_verb_primitives::
            parse_sentence_each_opponent_draws_then_you_draw_per_opponent(
                SubjectVerbPrimitiveClause::new(sentence),
            )?
    {
        return Ok(Some(effects));
    }
    Ok(None)
}
fn read_sentence_you_and_attacking_player_each_draw_and_lose(
    document: &Document<'_>,
) -> Result<Option<Vec<EffectAst>>, CardTextError> {
    let sentences = &document.sentences;
    if let [sentence] = sentences.as_slice()
            && !sentence.iter().any(|token| token.kind == TokenKind::Quote)
            && let Some(effects) = super::subject_verb_primitives::
                parse_sentence_you_and_attacking_player_each_draw_and_lose(
                    SubjectVerbPrimitiveClause::new(sentence),
                )?
        {
            return Ok(Some(effects));
        }
    Ok(None)
}
fn read_next_end_step_followups(
    document: &Document<'_>,
) -> Result<Option<Vec<EffectAst>>, CardTextError> {
    let sentences = &document.sentences;
    if let [sentence] = sentences.as_slice()
        && effect_grammar::subject_verb_registry_shapes::parse_registry_next_end_step_shape(
            sentence,
        )
        .is_some()
        // "exile this permanent and return it ... at the beginning of the
        // next end step" (Frenetic Sliver) coordinates an immediate action
        // with the delayed one; the single delayed-action shape would read
        // the second action as part of the exiled object's noun phrase.
        && !crate::lexer::token_word_refs(sentence)
            .word_windows(2)
            .any(|window| window == ["and", "return"])
    {
        let clause = SubjectVerbPrimitiveClause::new(sentence);
        if let Some(effects) =
            super::subject_verb_primitives::parse_sentence_sacrifice_it_next_end_step(clause)?
        {
            return Ok(Some(effects));
        }
        if let Some(effects) =
            super::subject_verb_primitives::parse_sentence_exile_it_next_end_step(
                SubjectVerbPrimitiveClause::new(sentence),
            )?
        {
            return Ok(Some(effects));
        }
    }
    Ok(None)
}
fn read_for_each_target_players(
    document: &Document<'_>,
) -> Result<Option<Vec<EffectAst>>, CardTextError> {
    let sentences = &document.sentences;
    if let [sentence] = sentences.as_slice()
        && !sentence.iter().any(|token| token.kind == TokenKind::Quote)
        && let Some(effect) =
            super::for_each_helpers::parse_for_each_target_players_clause(sentence)?
    {
        return Ok(Some(vec![effect]));
    }
    Ok(None)
}
fn read_for_each_participant(
    document: &Document<'_>,
) -> Result<Option<Vec<EffectAst>>, CardTextError> {
    let sentences = &document.sentences;
    let [sentence] = sentences.as_slice() else {
        return Ok(None);
    };
    if let Some(effects) = super::subject_verb_primitives::parse_sentence_each_player_may_reveal_selected_cards_in_their_hand(
        SubjectVerbPrimitiveClause::new(sentence),
    )? {
        return Ok(Some(effects));
    }
    // An explicitly named actor after a coordination boundary starts a new
    // participant scope. Let chain composition keep it outside this loop.
    if !(sentence.first().is_some_and(|token| token.is_word("for"))
        && sentence.iter().any(|token| token.matches_word("who")))
        && let crate::recognition::ParseOutcome::Match(plan) =
            effect_grammar::coordination::recognize_coordination(sentence)
        && plan.value.members.iter().skip(1).any(|member| {
            member.head.is_some_and(|head| {
                matches!(
                    head.actor,
                    effect_grammar::typed_clause_heads::ClauseActorHeadAst::Controller
                        | effect_grammar::typed_clause_heads::ClauseActorHeadAst::Player
                        | effect_grammar::typed_clause_heads::ClauseActorHeadAst::Iterated
                )
            })
        })
    {
        return Ok(None);
    }
    // A choice complement ("each player chooses ... then sacrifices the rest") is the complement statement's.
    if super::dispatch_inner::is_choice_complement_shape(sentence) {
        return Ok(None);
    }
    // "Each player may discard their hand and draw seven cards" is its own statement.
    if effect_grammar::sacrifice_discard_shapes::parse_each_player_may_discard_hand_and_draw_tokens(
        sentence,
    )
    .is_some()
    {
        return Ok(None);
    }
    // A loop with a trailing condition is the conditional statement's.
    if crate::grammar::structure::split_trailing_if_clause_lexed(sentence).is_some() {
        return Ok(None);
    }
    // A loop that opens with a creation ("each player creates ...") is the create statement's.
    if effect_grammar::for_each_shapes::parse_participant_clause_shape(sentence).is_some_and(
        |shape| {
            shape.participant_is_actor
                && shape
                    .inner_tokens
                    .first()
                    .is_some_and(|token| token.is_any_word(&["create", "creates"]))
        },
    ) {
        return Ok(None);
    }
    if let [sentence] = sentences.as_slice()
        && !sentence.iter().any(|token| token.kind == TokenKind::Quote)
        && effect_grammar::for_each_shapes::parse_participant_clause_shape(sentence).is_some()
        && let Some(effect) = super::for_each_helpers::parse_for_each_player_clause(sentence)?
    {
        return Ok(Some(vec![effect]));
    }
    Ok(None)
}
fn read_complete_simple_subject_verb(
    document: &Document<'_>,
) -> Result<Option<Vec<EffectAst>>, CardTextError> {
    let sentences = &document.sentences;
    if let [sentence] = sentences.as_slice()
        && !sentence.iter().any(|token| token.kind == TokenKind::Quote)
        && let Some(effect) = parse_complete_simple_subject_verb_sentence(sentence)?
    {
        return Ok(Some(vec![effect]));
    }
    Ok(None)
}
/// "You may cast X ... as though ..." grants a permission; its `may` is part of
/// the permission, never an optional wrapper over the sentence's other effects.
fn leading_may_is_cast_as_though_permission(tokens: &[OwnedLexToken]) -> bool {
    let words = crate::lexer::parser_token_word_refs(tokens);
    crate::word_primitives::parse_sequence_prefix(&words, &["you", "may", "cast"])
        && crate::word_primitives::sequence_occurs(&words, &["as", "though"])
}
fn read_leading_player_may(
    document: &Document<'_>,
) -> Result<Option<Vec<EffectAst>>, CardTextError> {
    let sentences = &document.sentences;
    // A quoted restriction grant is a complete typed effect shape, but its
    // whole-sentence recognizer must not absorb a leading player choice.
    // Preserve that choice before independent-statement dispatch flattens a
    // following `If you do` clause away from its antecedent.
    // A quoted restriction grant is a complete typed effect shape, but its
    // whole-sentence recognizer must not absorb a leading player choice.
    // Preserve that choice before independent-statement dispatch flattens a
    // following `If you do` clause away from its antecedent.
    if let Some(first_sentence) = sentences.first().copied()
        && first_sentence
            .iter()
            .any(|token| token.kind == TokenKind::Quote)
        && !leading_may_is_cast_as_though_permission(first_sentence)
        && let Some(player) = super::parse_leading_player_may_lexed(first_sentence)
    {
        let mut stripped = super::chain_carry::remove_through_first_word(first_sentence);
        if let Some(rest) =
            super::super::front_end::grammar::effects::chain_carry::strip_leading_have_tokens(
                &stripped,
            )
        {
            stripped = rest.to_vec();
        }
        let mut optional_effects =
            super::dispatch_entry::parse_effect_sentences_lexed_inner(&stripped)?;
        for effect in &mut optional_effects {
            super::chain_carry::bind_implicit_player_context(effect, player);
        }
        let mut effects = vec![EffectAst::Permissions(PermissionEffectAst::MayByPlayer {
            player,
            effects: optional_effects,
        })];
        for sentence in sentences.iter().skip(1) {
            if let Some(followup) =
                super::super::grammar::sentence_markers::parse_conditional_followup_tokens(sentence)
            {
                let continuation = trim_edge_punctuation(followup.tail_tokens);
                effects.push(EffectAst::Conditionals(ConditionalEffectAst::IfResult {
                    predicate: IfResultPredicate::Did,
                    effects: super::dispatch_entry::parse_effect_sentences_lexed_inner(
                        &continuation,
                    )?,
                }));
            } else {
                effects.extend(super::dispatch_entry::parse_effect_sentences_lexed_inner(
                    sentence,
                )?);
            }
        }
        return Ok(Some(effects));
    }
    Ok(None)
}


#[cfg(test)]
#[test]
fn independent_program_headers_do_not_become_creator_subjects() {
    for text in ["Create zero 1/1 green Saproling creature tokens.","You create a 1/1 white Soldier creature token."] {
        let tokens=crate::lexer::lex_line(text,0).unwrap();
        assert!(parse_complete_create_statement(&tokens).unwrap().is_some(),"ordinary creator clauses remain independent: {text}");
    }
}



// Explicit status operations own their full sequential instruction, including
// `, then` siblings. Quoted labels never supply structural commas.
fn read_status_instruction_program(document:&Document<'_>)->Result<Option<Vec<EffectAst>>,CardTextError>{
    let Some(first)=document.sentences.first().copied() else{return Ok(None)};
    let mut quoted=false;let mut boundaries=Vec::new();
    for (index,token) in first.iter().enumerate(){
        if token.kind==TokenKind::Quote{quoted=!quoted;}
        else if !quoted && token.kind==TokenKind::Comma{boundaries.push(index);}
    }
    let mut body=first;let mut predicate=None;
    if first.first().is_some_and(|token|token.is_word("if")){
        let Some(comma)=boundaries.iter().copied().find(|index|crate::custom_status::source_condition(&first[..*index]).is_some()) else{return Ok(None)};
        predicate=crate::custom_status::source_condition(&first[..comma]);
        body=&first[comma+1..];crate::word_claims::claim_tokens(&first[comma..comma+1]);
    }
    let mut quoted=false;let mut cuts=Vec::new();
    for (index,token) in body.iter().enumerate(){
        if token.kind==TokenKind::Quote{quoted=!quoted;}
        else if !quoted && token.kind==TokenKind::Comma && body.get(index+1).is_some_and(|token|token.is_word("then")){cuts.push(index);}
    }
    if cuts.is_empty(){return Ok(None);}
    let Some(initial)=crate::custom_status::source_effect(&body[..cuts[0]]) else{return Ok(None)};
    let mut program=vec![initial];let mut start=cuts[0]+2;
    crate::word_claims::claim_tokens(&body[cuts[0]..start]);
    for end in cuts.iter().copied().skip(1).chain(std::iter::once(body.len())){
        if crate::lexer::token_word_refs(&body[start..end]).is_empty(){
            return Err(CardTextError::ParseError("empty instruction after status-program then separator".into()));
        }
        program.extend(crate::clause_support::parse_effect_sentences_lexed(&body[start..end])?);
        if end<body.len(){crate::word_claims::claim_tokens(&body[end..end+2]);start=end+2;}
    }
    let mut result=if let Some(predicate)=predicate{vec![EffectAst::Conditionals(ConditionalEffectAst::Conditional{predicate,if_true:program,if_false:Vec::new()})]}else{program};
    let consumed=first.len();
    if consumed<document.tokens.len(){result.extend(crate::clause_support::parse_effect_sentences_lexed(&document.tokens[consumed..])?);}
    Ok(Some(result))
}

fn read_comma_filtered_play_permission(document:&Document<'_>)->Result<Option<Vec<EffectAst>>,CardTextError>{
 let Some(first)=document.sentences.first().copied() else{return Ok(None)};
 if !first.iter().any(|token|token.kind==TokenKind::Comma){return Ok(None)}
 let Some(permission)=crate::permission_helpers::parse_cast_or_play_tagged_clause(first)? else{return Ok(None)};
 let mut result=vec![permission];
 if first.len()<document.tokens.len(){result.extend(crate::clause_support::parse_effect_sentences_lexed(&document.tokens[first.len()..])?);}
 Ok(Some(result))
}

#[cfg(test)]
mod explicit_status_program_boundary_tests {
 use super::*;
 #[test]
 fn trailing_then_is_not_an_empty_successful_instruction(){
  let tokens=crate::util::tokenize_line("Remove the locked status from this card in the command zone, then.",0);
  assert!(read_status_instruction_program(&Document::new(&tokens)).is_err());
 }
 #[test]
 fn quoted_condition_comma_and_following_sibling_keep_their_scopes(){
  let tokens=crate::util::tokenize_line("If this card has the \"ready, now\" status, remove the locked status from this card in the command zone, then give this card the unlocked status in the command zone. Draw a card.",0);
  let program=read_status_instruction_program(&Document::new(&tokens)).unwrap().unwrap();
  assert_eq!(program.len(),2,"later draw stays outside conditional status program");
  let EffectAst::Conditionals(ConditionalEffectAst::Conditional{if_true,..})=&program[0] else{panic!("status condition lost")};
  assert_eq!(if_true.len(),2);
 }
}













