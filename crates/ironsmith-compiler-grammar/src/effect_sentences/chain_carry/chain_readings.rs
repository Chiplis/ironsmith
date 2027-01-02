//! The readings of one uncoordinated effect chain: the typed chain shapes the
//! carry parser knew before composing subject/verb primitives ("you may cast
//! it", the consult traversals, "any player may ...", the coordinated "and"
//! segments, ...). Formerly a first-match ladder in `chain_carry`; every
//! reading runs, resolved by rank while the overlaps are measured.

use super::*;
use crate::cards::builders::ForEachEffectAst;
use crate::cards::builders::PermissionEffectAst;
use crate::recognition::{ParseDiagnostic, ParseOutcome, RuleId, RuleMatch};
use crate::registry::{
    HeadDiscriminator, RegistryCandidate, RegistryRuleMetadata, resolve_ranked_candidates,
    resolve_registry_candidates,
};

/// One effect chain, read as a whole, with the composition readings that claim
/// it computed once on demand.
pub(super) struct Chain<'a> {
    pub(super) tokens: &'a [OwnedLexToken],
    pub(super) claims: std::cell::RefCell<std::collections::HashMap<&'static str, bool>>,
    /// Which readings of this registry read this input, once asked.
    pub(super) read_by_cache: std::cell::RefCell<std::collections::HashMap<&'static str, bool>>,
}

impl Chain<'_> {
    /// Whether the composition reading `id` reads this chain; a specific
    /// reading the ladder ranked after that rung admits the chain only when it
    /// does not.
    fn claimed_by(&self, id: &'static str) -> bool {
        if let Some(claimed) = self.claims.borrow().get(id) {
            return *claimed;
        }
        let claimed = CHAIN_COMPOSITION
            .iter()
            .find(|reading| reading.id.as_str() == id)
            .is_some_and(|reading| {
                crate::word_claims::probe_only(|| {
                    (reading.admits)(self)
                        && matches!((reading.read)(self), ParseOutcome::Match(_))
                })
            });
        self.claims.borrow_mut().insert(id, claimed);
        claimed
    }

    /// Whether the reading `id` of this registry reads this input; a reading
    /// ranked below it admits the input only when it does not.
    fn read_by(&self, id: &'static str) -> bool {
        if let Some(read) = self.read_by_cache.borrow().get(id) {
            return *read;
        }
        let read = CHAIN_READINGS
            .iter()
            .find(|reading| reading.id.as_str() == id)
            .is_some_and(|reading| {
                crate::word_claims::probe_only(|| {
                    (reading.admits)(self)
                        && matches!((reading.read)(self), ParseOutcome::Match(_))
                })
            });
        self.read_by_cache.borrow_mut().insert(id, read);
        read
    }
    /// A reading's outcome: its error is a committed diagnostic on the chain.
    fn outcome(
        &self,
        read: Result<Option<Vec<EffectAst>>, CardTextError>,
    ) -> ParseOutcome<Vec<EffectAst>> {
        let span = crate::util::span_from_tokens(self.tokens);
        match read {
            Ok(Some(effects)) => ParseOutcome::matched(effects, span),
            Ok(None) => ParseOutcome::NoMatch,
            Err(error) => ParseOutcome::Error(ParseDiagnostic::from_card_text_error(
                RuleId::new("chain-reading"),
                span,
                error,
            )),
        }
    }
}

/// One reading: a stable id, the head that admits it, a further admission
/// test, and the reader.
struct Reading {
    id: RuleId,
    head: HeadDiscriminator,
    admits: fn(&Chain<'_>) -> bool,
    read: fn(&Chain<'_>) -> ParseOutcome<Vec<EffectAst>>,
}

pub(super) const CHAIN_REGISTRY: RuleId = RuleId::new("chain-reading-registry");
pub(super) const CHAIN_COMPOSITION_REGISTRY: RuleId = RuleId::new("chain-composition-registry");

/// The readings, in the order they were ranked.
const CHAIN_READINGS: &[Reading] = &[
    Reading {
        id: RuleId::new("effect-and-delayed-schedule"),
        head: HeadDiscriminator::Any,
        admits: |_| true,
        read: |input| input.outcome(read_effect_and_delayed_schedule(input)),
    },
    Reading {
        id: RuleId::new("put-triggering-counter-kind"),
        head: HeadDiscriminator::Any,
        admits: |_| true,
        read: |input| input.outcome(read_put_triggering_counter_kind(input)),
    },
    Reading {
        id: RuleId::new("die-result-arithmetic"),
        head: HeadDiscriminator::Any,
        admits: |_| true,
        read: |input| input.outcome(read_die_result_arithmetic(input)),
    },
    Reading {
        id: RuleId::new("sentence-each-player-may-reveal-selected-cards-in-their-hand"),
        head: HeadDiscriminator::Any,
        admits: |_| true,
        read: |input| {
            input.outcome(read_sentence_each_player_may_reveal_selected_cards_in_their_hand(input))
        },
    },
    Reading {
        id: RuleId::new("named-token-appositive"),
        head: HeadDiscriminator::Any,
        admits: |_| true,
        read: |input| input.outcome(read_named_token_appositive(input)),
    },
    Reading {
        id: RuleId::new("look-tagged-exile-permission"),
        head: HeadDiscriminator::Any,
        admits: |_| true,
        read: |input| input.outcome(crate::permission_helpers::parse_look_tagged_exile_permission(input.tokens)
            .map(|effect| effect.map(|effect| vec![effect]))),
    },
    Reading {
        id: RuleId::new("cast-or-play-tagged-permission"),
        head: HeadDiscriminator::Any,
        admits: |_| true,
        read: |input| input.outcome(read_cast_or_play_tagged_permission(input)),
    },
    Reading {
        id: RuleId::new("inline-looked-card-partition-chain"),
        head: HeadDiscriminator::Any,
        admits: |_| true,
        read: |input| input.outcome(read_inline_looked_card_partition_chain(input)),
    },
    Reading {
        id: RuleId::new("shuffle-graveyard-into-library"),
        head: HeadDiscriminator::Any,
        admits: |_| true,
        read: |input| input.outcome(read_shuffle_graveyard_into_library(input)),
    },
    Reading {
        id: RuleId::new("mill-then-followup"),
        head: HeadDiscriminator::Any,
        admits: |_| true,
        read: |input| input.outcome(read_mill_then_followup(input)),
    },
    Reading {
        id: RuleId::new("leading-then-shuffle"),
        head: HeadDiscriminator::Any,
        admits: |_| true,
        read: |input| input.outcome(read_leading_then_shuffle(input)),
    },
    Reading {
        id: RuleId::new("reveal-source-exiled-permanents-sentence"),
        head: HeadDiscriminator::Any,
        admits: |_| true,
        read: |input| input.outcome(read_reveal_source_exiled_permanents_sentence(input)),
    },
    Reading {
        id: RuleId::new("may-cast-it"),
        head: HeadDiscriminator::Any,
        admits: |input| {
            let tokens = input.tokens;
            // A cast permission the tagged-permission reading claims in full is that reading's.
            true
                && !(clause_may_contain_cast_or_play_permission_lexed(tokens) && matches!(parse_cast_or_play_tagged_clause(tokens), Ok(Some(_))) && matches!(immediate_tagged_permission_spec(tokens), Ok(true)))
                // Readings ranked above this one that read the input read it.
                && !input.read_by("cast-or-play-tagged-permission")
                // Composition readings the ladder ranked above this one read the chain first.
                && !input.claimed_by("comma-then-chain")
        },
        read: |input| input.outcome(read_may_cast_it(input)),
    },
    Reading {
        id: RuleId::new("for-each-exiled-this-way"),
        head: HeadDiscriminator::Any,
        admits: |input| {
            // Composition readings the ladder ranked above this one read the chain first.
            true && !input.claimed_by("comma-then-chain")
        },
        read: |input| input.outcome(read_for_each_exiled_this_way(input)),
    },
    Reading {
        id: RuleId::new("for-each-object-effect-chain"),
        head: HeadDiscriminator::Any,
        admits: |input| {
            // Composition readings the ladder ranked above this one read the chain first.
            true && !input.claimed_by("comma-then-chain")
        },
        read: |input| input.outcome(read_for_each_object_effect_chain(input)),
    },
    Reading {
        id: RuleId::new("attacking-doesnt-tap-if-source-untapped"),
        head: HeadDiscriminator::Any,
        admits: |input| {
            // Composition readings the ladder ranked above this one read the chain first.
            true && !input.claimed_by("comma-then-chain")
        },
        read: |input| input.outcome(read_attacking_doesnt_tap_if_source_untapped(input)),
    },
    Reading {
        id: RuleId::new("additional-phases"),
        head: HeadDiscriminator::Any,
        admits: |input| {
            // Composition readings the ladder ranked above this one read the chain first.
            true && !input.claimed_by("comma-then-chain")
        },
        read: |input| input.outcome(read_additional_phases(input)),
    },
    Reading {
        id: RuleId::new("tap-object-union-then"),
        head: HeadDiscriminator::Any,
        admits: |input| {
            // Composition readings the ladder ranked above this one read the chain first.
            true && !input.claimed_by("comma-then-chain")
        },
        read: |input| input.outcome(read_tap_object_union_then(input)),
    },
    Reading {
        id: RuleId::new("may-have-any-number-tagged-phase-out"),
        head: HeadDiscriminator::Any,
        admits: |input| {
            // Composition readings the ladder ranked above this one read the chain first.
            true && !input.claimed_by("comma-then-chain")
        },
        read: |input| input.outcome(read_may_have_any_number_tagged_phase_out(input)),
    },
    Reading {
        id: RuleId::new("destroy-then-temporary-cant-attack-block-chain"),
        head: HeadDiscriminator::Any,
        admits: |input| {
            // Composition readings the ladder ranked above this one read the chain first.
            true && !input.claimed_by("comma-then-chain")
        },
        read: |input| input.outcome(read_destroy_then_temporary_cant_attack_block_chain(input)),
    },
    Reading {
        id: RuleId::new("exile-library-then-shuffle-graveyard-chain"),
        head: HeadDiscriminator::Any,
        admits: |input| {
            // Composition readings the ladder ranked above this one read the chain first.
            true && !input.claimed_by("comma-then-chain")
        },
        read: |input| input.outcome(read_exile_library_then_shuffle_graveyard_chain(input)),
    },
    Reading {
        id: RuleId::new("each-player-may-discard-hand-and-draw"),
        head: HeadDiscriminator::Any,
        admits: |input| {
            // Composition readings the ladder ranked above this one read the chain first.
            true && !input.claimed_by("comma-then-chain")
        },
        read: |input| input.outcome(read_each_player_may_discard_hand_and_draw(input)),
    },
    Reading {
        id: RuleId::new("generic-top-cards-put-counted-into-hand-rest-graveyard"),
        head: HeadDiscriminator::Any,
        admits: |input| {
            let tokens = input.tokens;
            // A looked-card partition chain is the partition reading's.
            true
                && parse_inline_looked_card_partition_chain(tokens).is_none()
                // Composition readings the ladder ranked above this one read the chain first.
                && !input.claimed_by("comma-then-chain")
        },
        read: |input| {
            input.outcome(read_generic_top_cards_put_counted_into_hand_rest_graveyard(
                input,
            ))
        },
    },
    Reading {
        id: RuleId::new("meld-them-into"),
        head: HeadDiscriminator::Any,
        admits: |input| {
            // Composition readings the ladder ranked above this one read the chain first.
            true && !input.claimed_by("comma-then-chain")
        },
        read: |input| input.outcome(read_meld_them_into(input)),
    },
    Reading {
        id: RuleId::new("any-player-or-opponent-may"),
        head: HeadDiscriminator::Any,
        admits: |input| {
            // Composition readings the ladder ranked above this one read the chain first.
            true && !input.claimed_by("comma-then-chain")
        },
        read: |input| input.outcome(read_any_player_or_opponent_may(input)),
    },
    Reading {
        id: RuleId::new("any-player-may-sacrifice"),
        head: HeadDiscriminator::Any,
        admits: |input| {
            // Composition readings the ladder ranked above this one read the chain first.
            true && !input.claimed_by("comma-then-chain")
        },
        read: |input| input.outcome(read_any_player_may_sacrifice(input)),
    },
    Reading {
        id: RuleId::new("any-player-may-have-source-deal-damage"),
        head: HeadDiscriminator::Any,
        admits: |input| {
            // Composition readings the ladder ranked above this one read the chain first.
            true && !input.claimed_by("comma-then-chain")
        },
        read: |input| input.outcome(read_any_player_may_have_source_deal_damage(input)),
    },
    Reading {
        id: RuleId::new("generic-consult-reveal-until-battlefield-bottom"),
        head: HeadDiscriminator::Any,
        admits: |input| {
            // Composition readings the ladder ranked above this one read the chain first.
            true && !input.claimed_by("comma-then-chain")
                && !input.claimed_by("trailing-if-player-may")
                && !input.claimed_by("player-may")
                && !input.claimed_by("leading-may")
        },
        read: |input| input.outcome(read_generic_consult_reveal_until_battlefield_bottom(input)),
    },
    Reading {
        id: RuleId::new("consult-traversal-with-inline-followup"),
        head: HeadDiscriminator::Any,
        admits: |input| {
            let tokens = input.tokens;
            // A consult that reveals until a match and puts the rest on the bottom is the generic consult reading's.
            true
                && !(split_leading_result_prefix_lexed(tokens).is_none() && matches!(super::super::dispatch_inner::parse_generic_consult_reveal_until_battlefield_bottom_subject_verb(tokens), Ok(Some(_))))
                // Composition readings the ladder ranked above this one read the chain first.
                && !input.claimed_by("comma-then-chain")
                && !input.claimed_by("trailing-if-player-may")
                && !input.claimed_by("player-may")
                && !input.claimed_by("leading-may")
        },
        read: |input| input.outcome(read_consult_traversal_with_inline_followup(input)),
    },
    Reading {
        id: RuleId::new("consult-traversal"),
        head: HeadDiscriminator::Any,
        admits: |input| {
            let tokens = input.tokens;
            // A consult with an inline followup is the followup reading's.
            true
                && !matches!(super::super::consult_family::parse_consult_traversal_with_inline_followup(tokens), Ok(Some(_)))
                // A consult that reveals until a match and puts the rest on the bottom is the generic consult reading's.
                && !(split_leading_result_prefix_lexed(tokens).is_none() && matches!(super::super::dispatch_inner::parse_generic_consult_reveal_until_battlefield_bottom_subject_verb(tokens), Ok(Some(_))))
                // Composition readings the ladder ranked above this one read the chain first.
                && !input.claimed_by("comma-then-chain")
                && !input.claimed_by("trailing-if-player-may")
                && !input.claimed_by("player-may")
                && !input.claimed_by("leading-may")
        },
        read: |input| input.outcome(read_consult_traversal(input)),
    },
    Reading {
        id: RuleId::new("tap-or-untap-all-choice"),
        head: HeadDiscriminator::Any,
        admits: |input| {
            // Composition readings the ladder ranked above this one read the chain first.
            true && !input.claimed_by("comma-then-chain")
                && !input.claimed_by("trailing-if-player-may")
                && !input.claimed_by("player-may")
                && !input.claimed_by("leading-may")
        },
        read: |input| input.outcome(read_tap_or_untap_all_choice(input)),
    },
    Reading {
        id: RuleId::new("unless-payment-choice"),
        head: HeadDiscriminator::Any,
        admits: |input| {
            // Composition readings the ladder ranked above this one read the chain first.
            true && !input.claimed_by("comma-then-chain")
                && !input.claimed_by("trailing-if-player-may")
                && !input.claimed_by("player-may")
                && !input.claimed_by("leading-may")
        },
        read: |input| input.outcome(read_unless_payment_choice(input)),
    },
    Reading {
        id: RuleId::new("or-action-clause"),
        head: HeadDiscriminator::Any,
        admits: |input| {
            // Composition readings the ladder ranked above this one read the chain first.
            true && !input.claimed_by("comma-then-chain")
                && !input.claimed_by("trailing-if-player-may")
                && !input.claimed_by("player-may")
                && !input.claimed_by("leading-may")
        },
        read: |input| input.outcome(read_or_action_clause(input)),
    },
    Reading {
        id: RuleId::new("cast-or-play-tagged-permission-late"),
        head: HeadDiscriminator::Any,
        admits: |input| {
            // Composition readings the ladder ranked above this one read the chain first.
            true && !input.claimed_by("comma-then-chain")
                && !input.claimed_by("trailing-if-player-may")
                && !input.claimed_by("player-may")
                && !input.claimed_by("leading-may")
        },
        read: |input| input.outcome(read_cast_or_play_tagged_permission_late(input)),
    },
];

/// The composition readers: the general chain grammar (", then" chains, "<player>
/// may ...", coordinated "and" segments). They read what no specific reading
/// claims, in this order; the overlaps among them are measured.
const CHAIN_COMPOSITION: &[Reading] = &[
    Reading {
        id: RuleId::new("comma-then-chain"),
        head: HeadDiscriminator::Any,
        admits: |_| true,
        read: |input| input.outcome(read_comma_then_chain(input)),
    },
    Reading {
        id: RuleId::new("trailing-if-player-may"),
        head: HeadDiscriminator::Any,
        admits: |_| true,
        read: |input| input.outcome(read_trailing_if_player_may(input)),
    },
    Reading {
        id: RuleId::new("player-may"),
        head: HeadDiscriminator::Any,
        // A trailing condition scopes whether the optional choice is offered.
        // Its dedicated reading owns that shape; a second generic reading
        // would instead place the condition inside the optional action.
        admits: |input| split_trailing_if_clause_lexed(input.tokens).is_none(),
        read: |input| input.outcome(read_player_may(input)),
    },
    Reading {
        id: RuleId::new("leading-may"),
        head: HeadDiscriminator::Any,
        admits: |_| true,
        read: |input| input.outcome(read_leading_may(input)),
    },
    Reading {
        id: RuleId::new("explicit-comma-then-boundary"),
        head: HeadDiscriminator::Any,
        // A complete ", then" chain owns its continuation. Only split a
        // boundary here if the chain reader did not account for it.
        admits: |input| !input.claimed_by("comma-then-chain"),
        read: |input| input.outcome(read_explicit_comma_then_boundary(input)),
    },
    Reading {
        id: RuleId::new("coordinated-and-segments"),
        head: HeadDiscriminator::Any,
        // In "<player> may A and B" the choice scopes both actions.
        // Splitting at "and" here would make B mandatory.
        admits: |input| !input.claimed_by("player-may"),
        read: |input| input.outcome(read_coordinated_and_segments(input)),
    },
];

/// The chain's reading: a specific reading if one claims it, else the first
/// composition reader that does. A specific reading's committed error stands
/// only when composition has no reading either.
pub(super) fn read_chain(input: &Chain<'_>) -> ParseOutcome<RuleMatch<Vec<EffectAst>>> {
    match collect(CHAIN_REGISTRY, CHAIN_READINGS, input) {
        ParseOutcome::Match(matched) => ParseOutcome::Match(matched),
        ParseOutcome::NoMatch => collect(CHAIN_COMPOSITION_REGISTRY, CHAIN_COMPOSITION, input),
        ParseOutcome::Error(specific) => {
            match collect(CHAIN_COMPOSITION_REGISTRY, CHAIN_COMPOSITION, input) {
                ParseOutcome::NoMatch => ParseOutcome::Error(specific),
                outcome => outcome,
            }
        }
    }
}

fn collect(
    registry: RuleId,
    readings: &[Reading],
    input: &Chain<'_>,
) -> ParseOutcome<RuleMatch<Vec<EffectAst>>> {
    let head = crate::lexer::parser_token_word_refs(input.tokens)
        .first()
        .copied()
        .unwrap_or("");
    let mut candidates = Vec::new();
    let mut diagnostics = Vec::new();
    for reading in readings {
        if !reading.head.accepts(head) || !crate::word_claims::probe_only(|| (reading.admits)(input)) {
            continue;
        }
        let (registry_outcome, registry_claims) =
            crate::word_claims::scoped(|| (reading.read)(input).within(reading.id));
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
    // Equal readings from two rules are one reading.
    let mut distinct: Vec<RegistryCandidate<Vec<EffectAst>>> = Vec::new();
    for candidate in candidates {
        match distinct.iter_mut().find(|kept| kept.value == candidate.value) {
            // Both rules read the same meaning; either one's words are read.
            Some(kept) => kept.claims.extend(&candidate.claims),
            None => distinct.push(candidate),
        }
    }
    if distinct.len() > 1 {
        crate::parse_trace::event(format!(
            "{registry}: {} readings: {}",
            distinct.len(),
            distinct
                .iter()
                .map(|candidate| candidate.metadata.id.to_string())
                .collect::<Vec<_>>()
                .join(", ")
        ));
    }
    // The specific readings are strict: two different readings of one chain
    // are an ambiguity error. The composition tier is ranked while its
    // overlaps are measured.
    let outcome = if registry == CHAIN_REGISTRY {
        resolve_registry_candidates(registry, distinct, diagnostics)
    } else {
        resolve_ranked_candidates(registry, distinct, diagnostics, || {
            crate::lexer::parser_token_word_refs(input.tokens).join(" ")
        })
    };
    match &outcome {
        ParseOutcome::Match(matched) => {
            crate::parse_trace::event(format!("{registry}: {} read the input", matched.value.rule));
        }
        ParseOutcome::Error(diagnostic) => {
            crate::parse_trace::event(format!("{registry}: error: {}", diagnostic.message));
        }
        ParseOutcome::NoMatch => {}
    }
    outcome
}

fn immediate_tagged_permission_spec(tokens: &[OwnedLexToken]) -> Result<bool, CardTextError> {
    Ok(matches!(
        parse_permission_clause_spec_lexed(tokens)?,
        Some(PermissionClauseSpec::Tagged {
            lifetime: PermissionLifetime::Immediate,
            ..
        })
    ))
}

fn read_sentence_each_player_may_reveal_selected_cards_in_their_hand(
    input: &Chain<'_>,
) -> Result<Option<Vec<EffectAst>>, CardTextError> {
    let tokens = input.tokens;
    if let Some(effects) = parse_sentence_each_player_may_reveal_selected_cards_in_their_hand(
        SubjectVerbPrimitiveClause::new(tokens),
    )? {
        return Ok(Some(effects));
    }
    Ok(None)
}
fn read_named_token_appositive(input: &Chain<'_>) -> Result<Option<Vec<EffectAst>>, CardTextError> {
    parse_named_token_appositive_tokens(input.tokens)
}
pub(super) fn parse_named_token_appositive_tokens(tokens: &[OwnedLexToken]) -> Result<Option<Vec<EffectAst>>, CardTextError> {
    let named_token_appositive = tokens.first().is_some_and(|token| token.is_word("create"))
        && crate::slice_primitives::select_position(tokens, OwnedLexToken::is_comma).is_some_and(
            |comma| {
                !tokens[..comma].iter().any(|token| token.matches_word("token"))
                    && tokens[comma + 1..]
                        .iter()
                        .any(|token| token.matches_word("token"))
            },
        );
    if named_token_appositive {
        // `Create Name, a legendary ... token, then attach this Equipment to
        // it`: the sequenced instruction after the complete token description
        // is its own clause (its pronoun names the created token).
        let mut in_quote = false;
        let token_word = tokens.iter().position(|token| {
            if token.kind == crate::lexer::TokenKind::Quote { in_quote = !in_quote; }
            !in_quote && (token.matches_word("token") || token.matches_word("tokens"))
        });
        let mut quoted = false;
        let then_split = tokens.iter().enumerate().position(|(index, token)| {
            if token.kind == crate::lexer::TokenKind::Quote { quoted = !quoted; }
            !quoted
                && token_word.is_some_and(|word| index > word)
                && token.is_comma()
                && tokens.get(index + 1).is_some_and(|next| next.matches_word("then"))
                && tokens.len() > index + 2
        });
        if let Some(split) = then_split {
            let mut effects = vec![super::super::creation_handlers::parse_create(&tokens[..split], None)?];
            crate::word_claims::claim_tokens(&tokens[split..split + 2]);
            effects.extend(parse_effect_chain_lexed(&tokens[split + 2..])?);
            return Ok(Some(effects));
        }
        // A lifted quoted rule took the comma before "then" with it
        // ("... with flying, indestructible then attach ..."): an unquoted
        // "then" heading a verb still sequences the next instruction.
        let mut quoted = false;
        let bare_then = tokens.iter().enumerate().position(|(index, token)| {
            if token.kind == crate::lexer::TokenKind::Quote { quoted = !quoted; }
            !quoted
                && token_word.is_some_and(|word| index > word)
                && token.matches_word("then")
                && tokens.get(index + 1).is_some_and(|next| next.matches_any_word(&["attach", "put", "tap", "untap", "exile", "sacrifice", "return", "draw"]))
        });
        if let Some(split) = bare_then {
            let mut effects = vec![super::super::creation_handlers::parse_create(&tokens[..split], None)?];
            crate::word_claims::claim_tokens(&tokens[split..split + 1]);
            effects.extend(parse_effect_chain_lexed(&tokens[split + 1..])?);
            return Ok(Some(effects));
        }
        return Ok(Some(vec![super::super::creation_handlers::parse_create(
            tokens, None,
        )?]));
    }
    Ok(None)
}
fn read_cast_or_play_tagged_permission(
    input: &Chain<'_>,
) -> Result<Option<Vec<EffectAst>>, CardTextError> {
    let tokens = input.tokens;
    // A complete tagged permission may include its own coordinated
    // any-color mana rider. Preserve that atomic grammar before the
    // generic leading-`may` path removes the first modal subject and
    // leaves the rider as a verb-less `spend mana ...` clause.
    if clause_may_contain_cast_or_play_permission_lexed(tokens)
        && let Some(effect) = parse_cast_or_play_tagged_clause(tokens)?
    {
        if immediate_tagged_permission_spec(tokens)?
            && let Some(player) = parse_leading_player_may_lexed(tokens)
        {
            return Ok(Some(vec![EffectAst::Permissions(
                PermissionEffectAst::MayByPlayer {
                    player,
                    effects: vec![effect],
                },
            )]));
        }
        // "you may cast it by paying {1} rather than paying its mana cost"
        // (Jadzi): an immediate cast the permission spec does not classify
        // still keeps its authored optionality; a bare CastTagged is
        // mandatory at resolution.
        if let Some(kept) = crate::permission_helpers::parse_cast_or_play_tagged_clause_keeping_may(tokens)? {
            return Ok(Some(vec![kept]));
        }
        return Ok(Some(vec![effect]));
    }
    Ok(None)
}
fn read_inline_looked_card_partition_chain(
    input: &Chain<'_>,
) -> Result<Option<Vec<EffectAst>>, CardTextError> {
    let tokens = input.tokens;
    if let Some(effects) = parse_inline_looked_card_partition_chain(tokens) {
        return Ok(Some(effects));
    }
    Ok(None)
}
fn read_shuffle_graveyard_into_library(
    input: &Chain<'_>,
) -> Result<Option<Vec<EffectAst>>, CardTextError> {
    let tokens = input.tokens;
    // A hand/graveyard-into-library shuffle owns its complete clause even
    // when a participant loop already stripped the subject; coordination
    // would otherwise sever the zone list from the shuffle verb. An optional
    // shuffle keeps its `may` scope through the may-aware routes.
    if parse_leading_player_may_lexed(tokens).is_none()
        && !chain_grammar::starts_with_may_tokens(tokens)
        && super::super::super::grammar::effects::parse_shuffle_graveyard_shape_lexed(tokens)
            .is_some_and(|shape| shape.has_hand_clause)
        && let Some(effects) =
            super::super::search_library::parse_shuffle_graveyard_into_library_sentence(tokens)?
    {
        return Ok(Some(effects));
    }
    Ok(None)
}
fn read_mill_then_followup(input: &Chain<'_>) -> Result<Option<Vec<EffectAst>>, CardTextError> {
    let tokens = input.tokens;
    let comma_then_segments = split_segments_on_comma_then_lexed(vec![tokens]);
    if let [mill_tokens, followup_tokens] = comma_then_segments.as_slice() {
        let inline_sentences = [
            SentenceInput::from_lexed(mill_tokens),
            SentenceInput::from_lexed(followup_tokens),
        ];
        if let Some(effects) =
                super::super::sequence_rules::generic_subject_verb_sequences::reference_linked_programs::parse_mill_then_may_put_from_among_into_hand(
                    &inline_sentences,
                    0,
                )?
            {
                return Ok(Some(effects));
            }
    }
    Ok(None)
}
fn read_leading_then_shuffle(input: &Chain<'_>) -> Result<Option<Vec<EffectAst>>, CardTextError> {
    let tokens = input.tokens;
    let comma_then_segments = split_segments_on_comma_then_lexed(vec![tokens]);
    if let [leading_tokens, shuffle_tokens] = comma_then_segments.as_slice() {
        let leading_segments = split_segments_on_comma_effect_head_lexed(vec![leading_tokens]);
        if let [look_tokens, deployment_tokens] = leading_segments.as_slice() {
            let inline_sentences = [
                SentenceInput::from_lexed(look_tokens),
                SentenceInput::from_lexed(deployment_tokens),
                SentenceInput::from_lexed(shuffle_tokens),
            ];
            if let Some(effects) =
                super::super::sequence_rules::try_parse_document_program(&inline_sentences, 0)?
                    .filter(|matched| matched.consumed_sentences == inline_sentences.len())
                    .map(|matched| matched.effects)
            {
                return Ok(Some(effects));
            }
        }
    }
    Ok(None)
}
fn read_reveal_source_exiled_permanents_sentence(
    input: &Chain<'_>,
) -> Result<Option<Vec<EffectAst>>, CardTextError> {
    let tokens = input.tokens;
    if let Some(effects) = parse_reveal_source_exiled_permanents_sentence_lexed(tokens) {
        return Ok(Some(effects));
    }
    Ok(None)
}
fn read_comma_then_chain(input: &Chain<'_>) -> Result<Option<Vec<EffectAst>>, CardTextError> {
    let tokens = input.tokens;
    let comma_then_segments = split_segments_on_comma_then_lexed(vec![tokens]);
    // Once the conservative typed splitter has proved a real `, then`
    // boundary, route the complete chain before any prefix-tolerant
    // specialist can claim only its final verb. The inner chain pass retains
    // carried players, result values, tags, and authored ordering across the
    // separately parsed arms.
    if comma_then_segments.len() > 1 {
        // A bare follow-up verb shares the initial optional instruction.
        // Splitting first would copy `may` onto every arm and create several
        // independent choices. Explicit later subjects keep their own scope.
        if comma_then_segments
            .iter()
            .skip(1)
            .all(|segment| find_verb_lexed(segment).is_some_and(|(_, index)| index == 0))
        {
            if parse_leading_player_may_lexed(tokens).is_some() {
                return read_player_may(input);
            }
            if chain_grammar::starts_with_may_tokens(tokens) {
                return read_leading_may(input);
            }
        }
        return parse_effect_chain_inner_lexed(tokens).map(Some);
    }
    Ok(None)
}
fn read_may_cast_it(input: &Chain<'_>) -> Result<Option<Vec<EffectAst>>, CardTextError> {
    let tokens = input.tokens;
    // An immediate "you may cast/play" instruction is an optional action,
    // not a persistent permission. Claim it before the generic leading-may
    // path strips `may` while probing broader cast-permission surfaces.
    if let Some(spec) = parse_may_cast_it_sentence(tokens) {
        // The may-cast facts match the whole clause, so every word is read.
        crate::word_claims::claim_tokens(tokens);
        return Ok(Some(vec![build_may_cast_tagged_effect(&spec)]));
    }
    Ok(None)
}
fn read_for_each_exiled_this_way(
    input: &Chain<'_>,
) -> Result<Option<Vec<EffectAst>>, CardTextError> {
    let tokens = input.tokens;
    if let Some(effects) = parse_for_each_exiled_this_way_sentence(tokens)? {
        return Ok(Some(effects));
    }
    Ok(None)
}
fn read_for_each_object_effect_chain(
    input: &Chain<'_>,
) -> Result<Option<Vec<EffectAst>>, CardTextError> {
    let tokens = input.tokens;
    if let Some(effects) = parse_for_each_object_effect_chain_shape(tokens)? {
        return Ok(Some(effects));
    }
    Ok(None)
}
fn read_attacking_doesnt_tap_if_source_untapped(
    input: &Chain<'_>,
) -> Result<Option<Vec<EffectAst>>, CardTextError> {
    let tokens = input.tokens;
    if let Some(shape) = super::super::super::grammar::effects::sentence_predicate_shapes::
            parse_attacking_doesnt_tap_if_source_untapped_tokens(tokens)
        {
            let filter = parse_object_filter(shape.affected_tokens, false)?;
            return Ok(Some(vec![
                EffectAst::subject_verb_grant_abilities_all_dynamically_with_condition(
                    filter,
                    vec![crate::cards::builders::GrantedAbilityAst::KeywordAction(
                        Box::new(crate::payload::KeywordAction::Vigilance),
                    )],
                    Until::EndOfCombat,
                    PredicateAst::Source(SourcePredicateAst::SourceIsUntapped),
                ),
            ]));
        }
    Ok(None)
}
fn read_additional_phases(input: &Chain<'_>) -> Result<Option<Vec<EffectAst>>, CardTextError> {
    let tokens = input.tokens;
    // A phase-insertion clause has no ordinary subject/verb head ("there is
    // an additional combat phase").  Conditional and labeled effect bodies
    // enter through the chain parser, so route the already-typed phase shape
    // before generic verb discovery as well as at the sentence entrypoint.
    if let Some(shape) = parse_additional_phases_shape(tokens) {
        return Ok(Some(vec![EffectAst::subject_verb_additional_phases(
            shape.phases,
        )]));
    }
    if let Some(effect) =
        crate::effect_sentences::zone_handlers::parse_there_is_additional_step_sentence(tokens)
    {
        return Ok(Some(vec![effect]));
    }
    Ok(None)
}
fn read_tap_object_union_then(input: &Chain<'_>) -> Result<Option<Vec<EffectAst>>, CardTextError> {
    let tokens = input.tokens;
    // Preserve coordinated object operands as one tap result so a subsequent
    // "them" refers to the entire affected set, not only the first operand.
    if let Some(shape) = parse_tap_object_union_then_tokens(tokens) {
        let first = parse_target_phrase(shape.first_target_tokens)?;
        let first_filter = match first {
            TargetAst::Source(_) => ObjectFilter::source(),
            TargetAst::Object(filter, None, _) => filter,
            TargetAst::Tagged(tag, _) => ObjectFilter::tagged(tag),
            _ => {
                return Err(CardTextError::ParseError(
                    "coordinated tap operand must be a non-target object reference".to_string(),
                ))
                .map(Some);
            }
        };
        let all_filter = parse_object_filter(shape.all_filter_tokens, false)?;
        let mut union = ObjectFilter::default();
        union.any_of = vec![first_filter, all_filter];
        let mut effects = vec![EffectAst::subject_verb_tap_all(union)];
        effects.extend(parse_effect_chain_lexed(shape.followup_tokens)?);
        return Ok(Some(effects));
    }
    Ok(None)
}
fn read_may_have_any_number_tagged_phase_out(
    input: &Chain<'_>,
) -> Result<Option<Vec<EffectAst>>, CardTextError> {
    let tokens = input.tokens;
    if let Some(effect) = parse_may_have_any_number_tagged_phase_out_lexed(tokens) {
        return Ok(Some(vec![effect]));
    }
    Ok(None)
}
fn read_destroy_then_temporary_cant_attack_block_chain(
    input: &Chain<'_>,
) -> Result<Option<Vec<EffectAst>>, CardTextError> {
    let tokens = input.tokens;
    if let Some(effects) = parse_destroy_then_temporary_cant_attack_block_chain_lexed(tokens)? {
        return Ok(Some(effects));
    }
    Ok(None)
}
fn read_exile_library_then_shuffle_graveyard_chain(
    input: &Chain<'_>,
) -> Result<Option<Vec<EffectAst>>, CardTextError> {
    let tokens = input.tokens;
    if let Some(effects) = parse_exile_library_then_shuffle_graveyard_chain_lexed(tokens)? {
        return Ok(Some(effects));
    }
    Ok(None)
}
fn read_each_player_may_discard_hand_and_draw(
    input: &Chain<'_>,
) -> Result<Option<Vec<EffectAst>>, CardTextError> {
    let tokens = input.tokens;
    if let Some(shape) =
        sacrifice_discard_grammar::parse_each_player_may_discard_hand_and_draw_tokens(tokens)
    {
        let optional_effects = vec![
            EffectAst::subject_verb_discard_hand(PlayerAst::That),
            EffectAst::subject_verb(
                crate::cards::builders::SubjectVerbRoleAst::AffectedPlayer,
                PlayerAst::That,
                SubjectVerbActionAst::LifeResources(LifeResourceActionAst::Draw {
                    count: shape.draw_count,
                }),
            ),
        ];
        return Ok(Some(vec![EffectAst::ForEach(
            ForEachEffectAst::ForEachPlayer {
                effects: vec![EffectAst::Permissions(PermissionEffectAst::May {
                    effects: optional_effects,
                })],
            },
        )]));
    }
    Ok(None)
}
fn read_generic_top_cards_put_counted_into_hand_rest_graveyard(
    input: &Chain<'_>,
) -> Result<Option<Vec<EffectAst>>, CardTextError> {
    let tokens = input.tokens;
    if let Some(effects) =
            super::super::dispatch_inner::parse_generic_top_cards_put_counted_into_hand_rest_graveyard_subject_verb(tokens)
        {
            return Ok(Some(effects));
        }
    Ok(None)
}
fn read_meld_them_into(input: &Chain<'_>) -> Result<Option<Vec<EffectAst>>, CardTextError> {
    let tokens = input.tokens;
    if let Some(result_tokens) = chain_grammar::parse_meld_them_into_tokens(tokens) {
        let result_words = token_word_refs(result_tokens);
        if result_words.is_empty() {
            return Err(CardTextError::ParseError(format!(
                "missing meld result name (clause: '{}')",
                token_word_refs(tokens).join(" ")
            )))
            .map(Some);
        }
        // The melded card's name is the result's identity.
        crate::word_claims::claim_tokens(result_tokens);
        return Ok(Some(vec![EffectAst::subject_verb_meld(
            result_words.join(" "),
            false,
            false,
        )]));
    }
    Ok(None)
}
fn read_any_player_or_opponent_may(
    input: &Chain<'_>,
) -> Result<Option<Vec<EffectAst>>, CardTextError> {
    let tokens = input.tokens;
    if let Some(offer) = parse_any_other_player_may_pay_lexed(tokens)? {
        return Ok(Some(vec![offer]));
    }
    // "Any player may pay ..." is a turn-order offer that ends when one
    // player accepts, rather than a single optional action performed by an
    // arbitrary player. Keep the payer and payer-relative dynamic values
    // inside the existing sequential AnyPlayerMay scope.
    if let Some(player) = parse_leading_player_may_lexed(tokens)
        && matches!(player, PlayerAst::Any | PlayerAst::Opponent)
    {
        let stripped = remove_through_first_word(tokens);
        let stripped = crate::util::trim_edge_punctuation_tokens(&stripped);
        if stripped.first().is_some_and(|token| token.is_word("have"))
            && stripped.get(1).is_some_and(|token| token.is_word("you"))
        {
            let effects = parse_effect_chain_lexed(&stripped[1..])?;
            return Ok(Some(vec![EffectAst::Permissions(
                PermissionEffectAst::AnyPlayerMay {
                    players: if player == PlayerAst::Opponent {
                        PlayerFilter::Opponent
                    } else {
                        PlayerFilter::Any
                    },
                    effects,
                },
            )]));
        }
        if stripped.first().is_some_and(|token| token.is_word("pay")) {
            let payment = super::super::zone_handlers::parse_pay(
                crate::util::trim_edge_punctuation_tokens(&stripped[1..]),
                Some(crate::cards::builders::SubjectAst::Player(PlayerAst::That)),
            )?;
            return Ok(Some(vec![EffectAst::Permissions(
                PermissionEffectAst::AnyPlayerMay {
                    players: if player == PlayerAst::Opponent {
                        PlayerFilter::Opponent
                    } else {
                        PlayerFilter::Any
                    },
                    effects: vec![payment],
                },
            )]));
        }
    }
    Ok(None)
}
/// "Whenever a player casts a spell, any other player may pay ..." (Ice
/// Cave): the same turn-order offer as "any player may pay", made to every
/// player except the one the trigger names (the triggering spell's
/// controller).
pub fn parse_any_other_player_may_pay_lexed(
    tokens: &[OwnedLexToken],
) -> Result<Option<EffectAst>, CardTextError> {
    let words = crate::lexer::token_word_refs(tokens);
    if !words.starts_with(&["any", "other", "player", "may", "pay"]) {
        return Ok(None);
    }
    let stripped = remove_through_first_word(tokens);
    let stripped = crate::util::trim_edge_punctuation_tokens(&stripped);
    if !stripped.first().is_some_and(|token| token.is_word("pay")) {
        return Ok(None);
    }
    let payment = super::super::zone_handlers::parse_pay(
        crate::util::trim_edge_punctuation_tokens(&stripped[1..]),
        Some(crate::cards::builders::SubjectAst::Player(PlayerAst::That)),
    )?;
    // "any other player may pay": the offered players, excluding the
    // trigger's controller, and the optional payment verb.
    let head_end = crate::lexer::TokenWordView::new(tokens)
        .map_word_to_token_start(5)
        .unwrap_or(tokens.len());
    crate::word_claims::claim_tokens(&tokens[..head_end]);
    Ok(Some(EffectAst::Permissions(PermissionEffectAst::AnyPlayerMay {
        players: PlayerFilter::Excluding {
            base: Box::new(PlayerFilter::Any),
            excluded: Box::new(PlayerFilter::ControllerOf(crate::filter::ObjectRef::tagged(
                crate::tag::CompilerReferenceTag::Triggering.bind(),
            ))),
        },
        effects: vec![payment],
    })))
}
fn read_any_player_may_sacrifice(
    input: &Chain<'_>,
) -> Result<Option<Vec<EffectAst>>, CardTextError> {
    let tokens = input.tokens;
    if let Some(shape) = parse_any_player_may_sacrifice_shape(tokens) {
        let sacrifice = super::super::zone_handlers::parse_sacrifice(
            shape.action_tokens,
            Some(crate::cards::builders::SubjectAst::Player(PlayerAst::That)),
            None,
        )?;
        return Ok(Some(vec![EffectAst::Permissions(
            PermissionEffectAst::AnyPlayerMay {
                players: shape.players,
                effects: vec![sacrifice],
            },
        )]));
    }
    Ok(None)
}
fn read_any_player_may_have_source_deal_damage(
    input: &Chain<'_>,
) -> Result<Option<Vec<EffectAst>>, CardTextError> {
    let tokens = input.tokens;
    // Claim the complete causative damage offer before the broad leading-may
    // handler strips its participant and lowers only the inner damage. The
    // specialist distinguishes sequential "any player/opponent" offers from
    // a single targeted player's choice.
    if let Some(effects) =
        super::super::dispatch_inner::parse_any_player_may_have_source_deal_damage(tokens)?
    {
        return Ok(Some(effects));
    }
    Ok(None)
}
fn read_trailing_if_player_may(input: &Chain<'_>) -> Result<Option<Vec<EffectAst>>, CardTextError> {
    let tokens = input.tokens;
    let leading_scope = chain_grammar::parse_leading_chain_scope_tokens(tokens);
    let starts_with_each_opponent =
        leading_scope == Some(chain_grammar::ChainPlayerScope::EachOpponent);
    let starts_with_each_player =
        leading_scope == Some(chain_grammar::ChainPlayerScope::EachPlayer);
    if let Some(trailing_if) = split_trailing_if_clause_lexed(tokens) {
        if let Some(player) = parse_leading_player_may_lexed(trailing_if.leading_tokens) {
            let mut stripped = remove_through_first_word(trailing_if.leading_tokens);
            if let Some(rest) = chain_grammar::strip_leading_choose_to_tokens(&stripped) {
                stripped = rest.to_vec();
            }
            if let Some(rest) = chain_grammar::strip_leading_have_tokens(&stripped) {
                stripped = rest.to_vec();
            }
            let mut effects = parse_effect_chain_lexed(&stripped)?;
            for effect in &mut effects {
                bind_implicit_player_context(effect, player);
            }
            return Ok(Some(vec![EffectAst::Conditionals(
                ConditionalEffectAst::TrailingIf {
                    predicate: trailing_if.predicate,
                    effects: vec![EffectAst::Permissions(PermissionEffectAst::MayByPlayer {
                        player,
                        effects,
                    })],
                },
            )]));
        }

        if chain_grammar::starts_with_may_tokens(trailing_if.leading_tokens)
            && !starts_with_each_opponent
            && !starts_with_each_player
        {
            let stripped = remove_first_word(trailing_if.leading_tokens);
            let effects = parse_effect_chain_lexed(&stripped)?;
            return Ok(Some(vec![EffectAst::Conditionals(
                ConditionalEffectAst::TrailingIf {
                    predicate: trailing_if.predicate,
                    effects: vec![EffectAst::Permissions(PermissionEffectAst::May { effects })],
                },
            )]));
        }
    }
    Ok(None)
}
fn read_player_may(input: &Chain<'_>) -> Result<Option<Vec<EffectAst>>, CardTextError> {
    let tokens = input.tokens;
    if let Some(player) = parse_leading_player_may_lexed(tokens) {
        // The clause reader retains delegated target choice before parsing
        // the optional body. Do not strip its actor here first.
        let words = crate::lexer::parser_token_word_refs(tokens);
        // "may have target creature of their choice get -3/-3" (Death
        // Match) delegates the choice from inside the clause.
        if !matches!(player, PlayerAst::You | PlayerAst::Implicit)
            && (words.ends_with(&["of", "their", "choice"])
                || words.windows(2).any(|pair| pair == ["have", "target"])
                    && words.windows(3).any(|window| window == ["of", "their", "choice"]))
            && words.contains(&"target")
        {
            return super::super::clause_dispatch::parse_effect_clause(tokens)
                .map(|effect| Some(vec![effect]));
        }
        let mut stripped = remove_through_first_word(tokens);
        if let Some(rest) = chain_grammar::strip_leading_choose_to_tokens(&stripped) {
            stripped = rest.to_vec();
        }
        if let Some(rest) = chain_grammar::strip_leading_have_tokens(&stripped) {
            stripped = rest.to_vec();
        }
        if let Some(mut permission) = parse_additional_land_plays_clause_lexed(&stripped)? {
            bind_implicit_player_context(&mut permission, player);
            return Ok(Some(vec![permission]));
        }
        // "you may look at face-down creatures you don't control any time"
        // (Lumbering Laundry): the `may` belongs to the look permission
        // itself (CR 708.6), not an optional choice made on resolution.
        if matches!(player, PlayerAst::You | PlayerAst::Implicit) && {
            let mut line = crate::lexer::synthetic_word_tokens(&["you", "may"]);
            line.extend_from_slice(&stripped);
            crate::grammar::abilities::face_down_look_permission_objects_lexed(&line).is_some()
        } {
            return super::super::clause_dispatch::parse_effect_clause(&stripped)
                .map(|effect| Some(vec![effect]));
        }
        // "you may pay {G} up to three times" (Tranquil Frillback): a bounded
        // repeated optional payment whose result counts the payments made.
        if let Some((max, body, tail)) = split_up_to_times_suffix(&stripped)
            && let Ok(mut effects) = parse_effect_chain_lexed(body)
            && is_repeatable_optional_payment(&effects)
        {
            crate::word_claims::claim_tokens(tail);
            for effect in &mut effects {
                bind_implicit_player_context(effect, player);
            }
            return Ok(Some(vec![EffectAst::ForEach(ForEachEffectAst::RepeatProcess {
                effects: vec![EffectAst::Permissions(PermissionEffectAst::MayByPlayer {
                    player,
                    effects,
                })],
                continue_effect_index: 0,
                continue_predicate: crate::cards::builders::IfResultPredicate::Did,
                max_iterations: Some(max),
            })]));
        }
        let stripped_words = crate::lexer::parser_token_word_refs(&stripped);
        let has_copy_exception =
            crate::slice_primitives::select_last_position(&stripped_words, |word| {
                matches!(*word, "become" | "becomes")
            })
            .is_some_and(|become_word_idx| {
                let view = TokenWordView::new(&stripped);
                let body_start = view
                    .map_word_or_end_to_token_boundary(become_word_idx + 1)
                    .unwrap_or(stripped.len());
                super::super::super::grammar::effects::become_shapes::parse_become_rest_shape(
                    &stripped[body_start..],
                )
                .copy_exception
                .is_some()
            });
        // "You may have this land enter tapped" (Mariposa Military Base): in
        // an entry program, tapping the entering source makes it enter tapped.
        let self_enter_tapped = matches!(
            stripped_words.as_slice(),
            ["this", noun, "enter", "tapped"] if !noun.is_empty()
        );
        let mut effects = if self_enter_tapped {
            vec![EffectAst::subject_verb_tap(
                crate::cards::builders::TargetAst::Source(None),
            )]
        } else if let Some(effect) =
            super::super::damage_counter_replacement::parse(&stripped)?
        {
            // "may choose that for each 1 damage that would be dealt to you
            // ..., you remove ... instead" (Soul Echo): one replacement, not
            // a comma-split chain.
            vec![effect]
        } else if matches!(
            crate::grammar::effects::clause_dispatch_shapes::parse_direct_clause_shape(&stripped),
            Some(crate::grammar::effects::clause_dispatch_shapes::DirectClauseShape::SetX(_))
        ) {
            // "you may have the value of X become 5" (Glava): the stack
            // object's X, not a "become" characteristic change.
            vec![super::super::clause_dispatch::parse_effect_clause(&stripped)?]
        } else if let Some(effect) =
            super::super::dispatch_entry::parse_complete_become_statement(&stripped)?
        {
            vec![effect]
        } else if has_copy_exception {
            super::super::parse_effect_sentence_lexed(&stripped)?
        } else {
            parse_effect_chain_lexed(&stripped)?
        };
        if player != PlayerAst::You {
            release_offered_leading_discard_actor(&stripped, &mut effects);
        }
        for effect in &mut effects {
            bind_implicit_player_context(effect, player);
        }
        if leading_may_is_permission_clause_lexed(&stripped)? {
            if immediate_tagged_permission_spec(&stripped)? {
                return Ok(Some(vec![EffectAst::Permissions(
                    PermissionEffectAst::MayByPlayer { player, effects },
                )]));
            }
            return Ok(Some(effects));
        }
        if has_any_number_of_times_suffix(&stripped) && is_repeatable_optional_payment(&effects) {
            return Ok(Some(vec![EffectAst::ForEach(
                ForEachEffectAst::RepeatProcess {
                    effects: vec![EffectAst::Permissions(PermissionEffectAst::MayByPlayer {
                        player,
                        effects,
                    })],
                    continue_effect_index: 0,
                    continue_predicate: crate::cards::builders::IfResultPredicate::Did,
                    max_iterations: None,
                },
            )]));
        }
        return Ok(Some(vec![EffectAst::Permissions(
            PermissionEffectAst::MayByPlayer { player, effects },
        )]));
    }
    Ok(None)
}
fn read_leading_may(input: &Chain<'_>) -> Result<Option<Vec<EffectAst>>, CardTextError> {
    let tokens = input.tokens;
    let leading_scope = chain_grammar::parse_leading_chain_scope_tokens(tokens);
    let starts_with_each_opponent =
        leading_scope == Some(chain_grammar::ChainPlayerScope::EachOpponent);
    let starts_with_each_player =
        leading_scope == Some(chain_grammar::ChainPlayerScope::EachPlayer);
    if chain_grammar::starts_with_may_tokens(tokens)
        && !starts_with_each_opponent
        && !starts_with_each_player
    {
        let stripped = remove_first_word(tokens);
        if let Some(permission) = parse_additional_land_plays_clause_lexed(&stripped)? {
            return Ok(Some(vec![permission]));
        }
        if let Some((max, body, tail)) = split_up_to_times_suffix(&stripped)
            && let Ok(effects) = parse_effect_chain_lexed(body)
            && is_repeatable_optional_payment(&effects)
        {
            crate::word_claims::claim_tokens(tail);
            return Ok(Some(vec![EffectAst::ForEach(ForEachEffectAst::RepeatProcess {
                effects: vec![EffectAst::Permissions(PermissionEffectAst::May { effects })],
                continue_effect_index: 0,
                continue_predicate: crate::cards::builders::IfResultPredicate::Did,
                max_iterations: Some(max),
            })]));
        }
        let effects = parse_effect_chain_lexed(&stripped)?;
        if leading_may_is_permission_clause_lexed(&stripped)? {
            if immediate_tagged_permission_spec(&stripped)? {
                return Ok(Some(vec![EffectAst::Permissions(
                    PermissionEffectAst::May { effects },
                )]));
            }
            return Ok(Some(effects));
        }
        if has_any_number_of_times_suffix(&stripped) && is_repeatable_optional_payment(&effects) {
            return Ok(Some(vec![EffectAst::ForEach(
                ForEachEffectAst::RepeatProcess {
                    effects: vec![EffectAst::Permissions(PermissionEffectAst::May { effects })],
                    continue_effect_index: 0,
                    continue_predicate: crate::cards::builders::IfResultPredicate::Did,
                    max_iterations: None,
                },
            )]));
        }
        return Ok(Some(vec![EffectAst::Permissions(
            PermissionEffectAst::May { effects },
        )]));
    }
    Ok(None)
}
fn read_generic_consult_reveal_until_battlefield_bottom(
    input: &Chain<'_>,
) -> Result<Option<Vec<EffectAst>>, CardTextError> {
    let tokens = input.tokens;
    // The broad consult recognizer intentionally accepts a traversal prefix.
    // Claim the complete inline consult/disposition program first so a result-
    // prefixed clause does not silently lose its battlefield move and library
    // remainder after the traversal.
    if split_leading_result_prefix_lexed(tokens).is_none()
            && let Some(effects) =
            super::super::dispatch_inner::parse_generic_consult_reveal_until_battlefield_bottom_subject_verb(
                tokens,
            )?
        {
            return Ok(Some(effects));
        }
    Ok(None)
}
fn read_consult_traversal_with_inline_followup(
    input: &Chain<'_>,
) -> Result<Option<Vec<EffectAst>>, CardTextError> {
    let tokens = input.tokens;
    // A consult traversal can continue after its stop condition in the same
    // sentence. Preserve that complete procedure before the bare traversal
    // fallback intentionally returns only the consult action.
    if let Some(effects) =
        super::super::consult_family::parse_consult_traversal_with_inline_followup(tokens)?
    {
        return Ok(Some(effects));
    }
    Ok(None)
}
fn read_consult_traversal(input: &Chain<'_>) -> Result<Option<Vec<EffectAst>>, CardTextError> {
    let tokens = input.tokens;
    // Consult traversal has a `reveal` verb, but its `until` stop rule is
    // what gives the sentence its semantics. Claim the complete traversal
    // before the ordinary subject/verb registry lowers only the leading
    // reveal as a plain top-of-library effect.
    if let Some(parts) = super::super::consult_family::parse_consult_traversal_sentence(tokens)? {
        return Ok(Some(parts.effects));
    }
    Ok(None)
}
fn read_tap_or_untap_all_choice(
    input: &Chain<'_>,
) -> Result<Option<Vec<EffectAst>>, CardTextError> {
    let tokens = input.tokens;
    if chain_grammar::parse_tap_or_untap_all_choice_tokens(tokens) {
        let action_tokens = remove_first_word(tokens);
        return Ok(Some(vec![super::super::zone_handlers::parse_tap(
            &action_tokens,
        )?]));
    }
    Ok(None)
}
fn read_unless_payment_choice(input: &Chain<'_>) -> Result<Option<Vec<EffectAst>>, CardTextError> {
    let tokens = input.tokens;
    // An `or` inside a grammar-proven trailing payment is cost structure,
    // not effect coordination. Route the complete clause through the typed
    // trailing-unless builder before the generic chain splitter sees either
    // alternative as a sibling action.
    if has_unless_payment_choice(tokens)? {
        return Ok(Some(vec![parse_effect_clause_lexed(tokens)?]));
    }
    Ok(None)
}
fn read_or_action_clause(input: &Chain<'_>) -> Result<Option<Vec<EffectAst>>, CardTextError> {
    let tokens = input.tokens;
    // "in any combination of {U}, {B}, and/or {R}" (Relic of Sauron) lists
    // mana symbols; its "or" is not an action alternative.
    if tokens.windows(3).any(|window| {
        window[0].matches_word("any") && window[1].matches_word("combination") && window[2].matches_word("of")
    }) {
        return Ok(None);
    }
    if let Some(unless_action) = parse_or_action_clause_lexed(tokens)? {
        return Ok(Some(vec![unless_action]));
    }
    Ok(None)
}
fn read_cast_or_play_tagged_permission_late(
    input: &Chain<'_>,
) -> Result<Option<Vec<EffectAst>>, CardTextError> {
    let tokens = input.tokens;
    if clause_may_contain_cast_or_play_permission_lexed(tokens)
        && let Some(effect) = parse_cast_or_play_tagged_clause(tokens)?
    {
        if immediate_tagged_permission_spec(tokens)?
            && let Some(player) = parse_leading_player_may_lexed(tokens)
        {
            return Ok(Some(vec![EffectAst::Permissions(
                PermissionEffectAst::MayByPlayer {
                    player,
                    effects: vec![effect],
                },
            )]));
        }
        // "you may cast it by paying {1} rather than paying its mana cost"
        // (Jadzi): an immediate cast the permission spec does not classify
        // still keeps its authored optionality; a bare CastTagged is
        // mandatory at resolution.
        if let Some(kept) = crate::permission_helpers::parse_cast_or_play_tagged_clause_keeping_may(tokens)? {
            return Ok(Some(vec![kept]));
        }
        return Ok(Some(vec![effect]));
    }
    Ok(None)
}
fn read_explicit_comma_then_boundary(
    input: &Chain<'_>,
) -> Result<Option<Vec<EffectAst>>, CardTextError> {
    let tokens = input.tokens;
    if let Some(effects) = super::super::subject_verb_primitives::parse_sentence_random_hand_reveal_then_loses_mana_value_life(
        super::super::SubjectVerbPrimitiveClause::new(tokens),
    )? {
        return Ok(Some(effects));
    }
    // Some specialized subject/verb parsers accept a valid leading clause
    // without requiring end-of-input. Split a genuine top-level conjunction
    // before entering that registry, otherwise a first arm such as `copy that
    // spell` or `deals damage` can silently consume the whole sentence and
    // drop the following action.
    if has_explicit_comma_then_boundary_lexed(tokens) {
        return parse_effect_chain_inner_lexed(tokens).map(Some);
    }
    Ok(None)
}
fn read_coordinated_and_segments(
    input: &Chain<'_>,
) -> Result<Option<Vec<EffectAst>>, CardTextError> {
    let tokens = input.tokens;
    // The first conjunction in "exile this source and each ..." joins
    // recipients. Let the exile reader retain the set's own conjunctions.
    if tokens.first().is_some_and(|token| token.is_word("exile"))
        && let Some(and_index) = tokens.windows(2)
            .position(|pair| pair[0].matches_word("and") && pair[1].matches_word("each"))
        && and_index > 1
        && crate::util::is_source_reference_words(&crate::lexer::token_word_refs(&tokens[1..and_index]))
    {
        // "exile this artifact and each creature without a rope counter on
        // it, then remove all rope counters from all creatures" (Fraying
        // Line): the recipient set ends at the comma-then boundary; the
        // following action is its own effect, never part of the filter.
        if let Some(comma_index) = tokens[and_index..]
            .windows(2)
            .position(|pair| pair[0].is_comma() && pair[1].matches_word("then"))
            .map(|offset| and_index + offset)
            && comma_index + 2 < tokens.len()
        {
            let mut effects = vec![crate::effect_sentences::zone_handlers::parse_exile(
                &tokens[1..comma_index],
                None,
            )?];
            effects.extend(parse_effect_chain_inner_lexed(&tokens[comma_index + 2..])?);
            return Ok(Some(effects));
        }
        return crate::effect_sentences::zone_handlers::parse_exile(&tokens[1..], None)
            .map(|effect| Some(vec![effect]));
    }
    // A non-actor participant prefix scopes the whole coordinated body.
    // Keep its per-player object reference inside that one iteration.
    if for_each_shapes::parse_participant_clause_shape(tokens)
        .is_some_and(|shape| !shape.participant_is_actor)
    {
        if let Some(effect) = super::super::parse_for_each_opponent_clause(tokens)? {
            return Ok(Some(vec![effect]));
        }
        if let Some(effect) = super::super::parse_for_each_player_clause(tokens)? {
            return Ok(Some(vec![effect]));
        }
    }
    // A shown hand is a zone antecedent, distinct from the object antecedent
    // in a following same-name restriction. Expand only the bound zone phrase.
    if let Some(hand) = tokens.windows(3).position(|w| {
        w[0].matches_any_word(&["reveal", "reveals"]) && w[1].matches_word("their") && w[2].matches_word("hand")
    }) && let Some(from) = tokens[hand + 3..]
        .windows(2)
        .position(|w| w[0].matches_word("from") && w[1].matches_word("it"))
    {
        let from = hand + 3 + from;
        if tokens[hand + 3..from]
            .iter()
            .any(|token| token.matches_any_word(&["exile", "exiles"]))
        {
            let mut expanded = tokens[..from + 1].to_vec();
            expanded.extend(crate::lexer::synthetic_word_tokens(&["their", "hand"]));
            expanded.extend_from_slice(&tokens[from + 2..]);
            let mut effects = parse_effect_chain_inner_lexed(&expanded)?;
            let alias = crate::util::helper_tag_for_tokens(tokens, "name_antecedent_before_hand");
            fn pin_named_antecedent(
                effect: &mut EffectAst,
                alias: &crate::tag::TagKey,
                pinned: &mut bool,
            ) {
                if let EffectAst::SubjectVerb(subject) = effect
                    && let crate::cards::builders::SubjectVerbActionAst::ZoneMoves(
                        crate::cards::builders::ZoneMoveActionAst::ExileAll { filter, .. },
                    ) = &mut subject.action
                    && filter.union_surface.same_name_antecedent().is_some()
                {
                    for constraint in &mut filter.tagged_constraints {
                        if constraint.relation
                            == crate::target::TaggedOpbjectRelation::SameNameAsTagged
                            && constraint.tag.as_str()
                                == crate::tag::CompilerReferenceTag::It.as_str()
                        {
                            constraint.tag = alias.clone();
                            *pinned = true;
                        }
                    }
                }
                for_each_nested_effects_mut(effect, true, |nested| {
                    for child in nested {
                        pin_named_antecedent(child, alias, pinned);
                    }
                });
            }
            let mut pinned = false;
            for effect in &mut effects {
                pin_named_antecedent(effect, &alias, &mut pinned);
            }
            if pinned {
                effects.insert(
                    0,
                    EffectAst::SnapshotLastObjectTag {
                        into: crate::tag::TagRef::of(alias),
                    },
                );
            }
            // The pronoun "it", read as the shown hand it was expanded to.
            crate::word_claims::claim_tokens(&tokens[from + 1..from + 2]);
            return Ok(Some(effects));
        }
    }
    // "Add two mana in any combination of {U}, {B}, and/or {R}." (Relic of
    // Sauron) lists mana symbols; the conjunction is not a chain boundary.
    if super::super::lex_chain_helpers::lists_mana_combination_without_chain_boundary(tokens) {
        return Ok(None);
    }
    let split_segments = split_effect_chain_on_and_lexed(tokens);
    let executable_heads = split_segments
        .iter()
        .filter(|segment| super::super::lex_chain_helpers::segment_has_effect_head_lexed(segment))
        .count();
    let has_expandable_shared_verb_operand = split_segments
        .iter()
        .zip(split_segments.iter().skip(1))
        .any(|(left, right)| expand_missing_verb_segment_lexed(left, right).is_some());
    if split_leading_result_prefix_lexed(tokens).is_none()
        && split_segments.len() > 1
        && (executable_heads > 1 || has_expandable_shared_verb_operand)
    {
        return parse_effect_chain_inner_lexed(tokens).map(Some);
    }
    Ok(None)
}

// A numeric modifier belongs to the same random instruction. Splitting at
// "and" would misread the modifier as a mana-producing add action.
/// "[they|you] put the same number and kind of counters on <target>"
/// (Captain Marvel, Bold Plagiarist): the counters copy the triggering
/// counter placement. The "and" is part of the noun phrase, not a
/// coordination of two actions.
fn read_put_triggering_counter_kind(
    input: &Chain<'_>,
) -> Result<Option<Vec<EffectAst>>, CardTextError> {
    let tokens = crate::util::trim_edge_punctuation(input.tokens);
    let words = crate::lexer::token_word_refs(&tokens);
    let Some(put) = words.iter().position(|word| matches!(*word, "put" | "puts")) else {
        return Ok(None);
    };
    if !matches!(
        &words[..put],
        [] | ["you"] | ["they"] | ["that", "player"] | ["its", "controller"]
    ) {
        return Ok(None);
    }
    let after = &words[put + 1..];
    const NOUN: usize = 8;
    const EACH_NOUN: usize = 9;
    let one_of_each = after.len() > EACH_NOUN
        && after[..EACH_NOUN]
            == ["one", "of", "each", "of", "those", "kinds", "of", "counters", "on"];
    let noun = if one_of_each { EACH_NOUN } else { NOUN };
    if !one_of_each
        && (after.len() <= NOUN
            || !(after[..NOUN] == ["the", "same", "number", "and", "kind", "of", "counters", "on"]
                || after[..NOUN]
                    == ["the", "same", "kind", "and", "number", "of", "counters", "on"]))
    {
        return Ok(None);
    }
    let token_view = TokenWordView::new(&tokens);
    let starts = token_view.token_start_indices();
    let Some(&target_start) = starts.get(put + 1 + noun) else {
        return Ok(None);
    };
    let target = crate::util::parse_target_phrase(&tokens[target_start..])?;
    // The subject, "put" and the exact counter noun phrase before the target.
    crate::word_claims::claim_tokens(&tokens[..target_start]);
    Ok(Some(vec![EffectAst::PutTriggeringCounterKind {
        placer_from_trigger: matches!(&words[..put], ["they"] | ["that", "player"]),
        target,
        one_of_each,
    }]))
}

fn read_die_result_arithmetic(input: &Chain<'_>) -> Result<Option<Vec<EffectAst>>, CardTextError> {
    let tokens = input.tokens;
    let start = if tokens.first().is_some_and(|token| token.is_word("you")) { 1 } else { 0 };
    if !tokens.get(start).is_some_and(|token| token.is_word("roll")) { return Ok(None); }
    let body = &tokens[start + 1..];
    let Some(shape) = crate::grammar::effects::misc_action_shapes::parse_roll_die_prefix_tokens(body) else { return Ok(None); };
    let tail = &body[shape.consumed..];
    // "roll a d20 for each player being attacked and ignore all but the
    // highest roll" (Iron Mastiff): the "and ignore" belongs to the roll, not
    // a sibling action; the roll reader owns the whole clause.
    if matches!(
        crate::lexer::token_word_refs(tail).as_slice(),
        ["for", "each", "player" | "opponent", "being", "attacked", "and", "ignore", "all", "but", "the", "highest", "roll"]
    ) {
        return super::super::zone_handlers::misc_actions::parse_roll(body, None)
            .map(|effect| Some(vec![effect]));
    }
    if !tail.first().is_some_and(|token| token.is_word("and"))
        || !tail.get(1).is_some_and(|token| token.is_any_word(&["add", "subtract"]))
        || tail.get(2).is_some_and(|token| token.kind == crate::lexer::TokenKind::ManaGroup)
    { return Ok(None); }
    super::super::zone_handlers::misc_actions::parse_roll(body, None).map(|effect| Some(vec![effect]))
}

/// "this creature assigns no combat damage this turn and at the beginning of
/// your next main phase this turn, you add an amount of {C} equal to the
/// amount of mana that player lost this way" (Pygmy Hippo): an action
/// coordinated with a complete delayed schedule sentence. The coordinated
/// segment reader would hand the delayed half to the trigger-line reader.
fn read_effect_and_delayed_schedule(
    input: &Chain<'_>,
) -> Result<Option<Vec<EffectAst>>, CardTextError> {
    let tokens = input.tokens;
    let Some(and_idx) = (1..tokens.len()).find(|&idx| {
        tokens[idx].matches_word("and")
            && tokens.get(idx + 1).is_some_and(|next| next.matches_word("at"))
            && crate::grammar::effects::delayed_sentence_shapes::parse_delayed_schedule_sentence_shape(
                &tokens[idx + 1..],
            )
            .is_some()
    }) else {
        return Ok(None);
    };
    let (head, tail) = (&tokens[..and_idx], &tokens[and_idx + 1..]);
    let Ok(mut effects) = crate::effect_sentences::parse_effect_sentence_lexed(head) else {
        return Ok(None);
    };
    let Ok(mut delayed) = crate::effect_sentences::parse_effect_sentence_lexed(tail) else {
        return Ok(None);
    };
    if effects.is_empty() || delayed.is_empty() {
        return Ok(None);
    }
    for effect in &mut delayed {
        freeze_prior_result_amount_into_delayed(effect);
    }
    effects.extend(delayed);
    Ok(Some(effects))
}

/// A delayed body can't read the scheduling instruction's result when it
/// resolves later. Bind that amount as X while scheduling and let the body
/// read X, which the delayed trigger retains.
pub(crate) fn freeze_prior_result_amount_into_delayed(effect: &mut EffectAst) {
    fn take_prior_result_amount(effect: &mut EffectAst) -> Option<crate::effect::Value> {
        use crate::cards::builders::{LifeResourceActionAst, ManaActionAst};
        if let EffectAst::SubjectVerb(subject_verb) = effect {
            let slot = match &mut subject_verb.action {
                SubjectVerbActionAst::Mana(ManaActionAst::AddManaScaled { amount, .. })
                | SubjectVerbActionAst::LifeResources(LifeResourceActionAst::GainLife { amount })
                | SubjectVerbActionAst::LifeResources(LifeResourceActionAst::LoseLife { amount })
                | SubjectVerbActionAst::LifeResources(LifeResourceActionAst::Draw {
                    count: amount,
                }) => Some(amount),
                _ => None,
            };
            if let Some(slot) = slot
                && matches!(
                    slot.unhinted(),
                    crate::effect::Value::PendingPriorEffectMetric(_)
                )
            {
                return Some(std::mem::replace(slot, crate::effect::Value::X));
            }
        }
        let mut found = None;
        crate::model::visit::for_each_nested_effects_mut(effect, false, |nested| {
            for inner in nested {
                if found.is_none() {
                    found = take_prior_result_amount(inner);
                }
            }
        });
        found
    }
    if !matches!(effect, EffectAst::Delayed(_)) {
        return;
    }
    let Some(value) = take_prior_result_amount(effect) else {
        return;
    };
    let delayed = std::mem::replace(effect, EffectAst::ResolvesDespiteIllegalTargets);
    *effect = EffectAst::BindX {
        value,
        effects: vec![delayed],
    };
}
