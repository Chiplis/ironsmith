//! The readings of one trigger clause before the compatibility matcher: the
//! small complete shapes (beginning of combat, the source entering), the
//! "while" qualifier, the passive sacrificed-or-destroyed and attack shapes,
//! the trigger unions, combat damage and filtered attack counts. Formerly a
//! first-match ladder in `trigger_clause_core`; every reading runs, resolved
//! by rank while the overlaps are measured. The legacy aggregate matcher is
//! the fallback.

use crate::word_primitives::WordWindows as _;
use super::*;
use crate::recognition::{ParseDiagnostic, ParseOutcome, RuleId, RuleMatch};
use crate::registry::{
    HeadDiscriminator, RegistryCandidate, RegistryRuleMetadata, resolve_registry_candidates,
};

/// The input the readings read.
pub(super) struct TriggerClause<'a> {
    pub(super) tokens: &'a [OwnedLexToken],
}

impl TriggerClause<'_> {
    /// A reading's outcome: its error is a committed diagnostic on the input.
    fn outcome(
        &self,
        read: Result<Option<TriggerSpec>, CardTextError>,
    ) -> ParseOutcome<TriggerSpec> {
        let span = crate::util::span_from_tokens(self.tokens);
        match read {
            Ok(Some(value)) => ParseOutcome::matched(value, span),
            Ok(None) => ParseOutcome::NoMatch,
            Err(error) => ParseOutcome::Error(ParseDiagnostic::from_card_text_error(
                RuleId::new("trigger-clause-registry-reading"),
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
    admits: fn(&TriggerClause<'_>) -> bool,
    read: fn(&TriggerClause<'_>) -> ParseOutcome<TriggerSpec>,
}

pub(super) const REGISTRY: RuleId = RuleId::new("trigger-clause-registry");

/// The readings, in the order they were ranked.
const READINGS: &[Reading] = &[
    Reading {
        id: RuleId::new("repeated-intro-event-union"),
        head: HeadDiscriminator::Any,
        admits: |_| true,
        read: |input| input.outcome(try_parse_repeated_intro_event_union_lexed(input.tokens)),
    },
    Reading {
        id: RuleId::new("land-play-or-spell-cast"),
        head: HeadDiscriminator::Any,
        admits: |_| true,
        read: |input| input.outcome(try_parse_land_play_or_spell_cast_lexed(input.tokens)),
    },
    Reading {
        id: RuleId::new("player-plays-card"),
        head: HeadDiscriminator::Any,
        admits: |_| true,
        read: |input| input.outcome(try_parse_player_plays_card_lexed(input.tokens)),
    },
    Reading {
        id: RuleId::new("simple-end-of-combat"),
        head: HeadDiscriminator::Any,
        admits: |_| true,
        read: |input| input.outcome(Ok(try_parse_simple_end_of_combat_trigger_lexed(input.tokens))),
    },
    Reading {
        id: RuleId::new("simple-beginning-of-combat"),
        head: HeadDiscriminator::Any,
        admits: |_| true,
        read: |input| input.outcome(read_simple_beginning_of_combat(input)),
    },
    Reading {
        id: RuleId::new("simple-source-enters"),
        head: HeadDiscriminator::Any,
        admits: |_| true,
        read: |input| input.outcome(read_simple_source_enters(input)),
    },
    Reading {
        id: RuleId::new("while-qualified-event"),
        head: HeadDiscriminator::Any,
        admits: |_| true,
        read: |input| input.outcome(read_while_qualified_event(input)),
    },
    Reading {
        id: RuleId::new("passive-sacrificed-or-destroyed"),
        head: HeadDiscriminator::Any,
        admits: |_| true,
        read: |input| input.outcome(read_passive_sacrificed_or_destroyed(input)),
    },
    Reading {
        id: RuleId::new("player-attack-with-aggregate"),
        head: HeadDiscriminator::Any,
        admits: |_| true,
        read: |input| input.outcome(read_player_attack_with_aggregate(input)),
    },
    Reading {
        id: RuleId::new("player-puts-object-onto-battlefield"),
        head: HeadDiscriminator::Any,
        admits: |_| true,
        read: |input| input.outcome(read_player_puts_object_onto_battlefield(input)),
    },
    Reading {
        id: RuleId::new("player-attack-with-one-or-more"),
        head: HeadDiscriminator::Any,
        admits: |_| true,
        read: |input| input.outcome(read_player_attack_with_one_or_more(input)),
    },
    Reading {
        id: RuleId::new("source-and-another-attack-different-players"),
        head: HeadDiscriminator::Any,
        admits: |_| true,
        read: |input| input.outcome(read_source_and_another_attack_different_players(input)),
    },
    Reading {
        id: RuleId::new("shared-player-attack-draw-cast-union"),
        head: HeadDiscriminator::Any,
        admits: |_| true,
        read: |input| input.outcome(read_shared_player_attack_draw_cast_union(input)),
    },
    Reading {
        id: RuleId::new("repeated-intro-attack-union"),
        head: HeadDiscriminator::Any,
        admits: |_| true,
        read: |input| input.outcome(read_repeated_intro_attack_union(input)),
    },
    Reading {
        id: RuleId::new("shared-subject-dies-or-deals-damage"),
        head: HeadDiscriminator::Any,
        admits: |_| true,
        read: |input| input.outcome(read_shared_subject_dies_or_deals_damage(input)),
    },
    Reading {
        id: RuleId::new("trigger-union"),
        head: HeadDiscriminator::Any,
        admits: |_| true,
        read: |input| input.outcome(read_trigger_union(input)),
    },
    Reading {
        id: RuleId::new("combat-damage-trigger"),
        head: HeadDiscriminator::Any,
        admits: |_| true,
        read: |input| input.outcome(read_combat_damage_trigger(input)),
    },
    Reading {
        id: RuleId::new("first-combat-phase-end-trigger"),
        head: HeadDiscriminator::Any,
        admits: |_| true,
        read: |input| input.outcome(read_first_combat_phase_end_trigger(input)),
    },
    Reading {
        id: RuleId::new("source-with-filtered-attack-count-trigger"),
        head: HeadDiscriminator::Any,
        admits: |_| true,
        read: |input| input.outcome(read_source_with_filtered_attack_count_trigger(input)),
    },
];

/// The input's reading, if a rule has one. Every admitted reading runs.
pub(super) fn read(input: &TriggerClause<'_>) -> ParseOutcome<RuleMatch<TriggerSpec>> {
    let head = crate::lexer::parser_token_word_refs(input.tokens)
        .first()
        .copied()
        .unwrap_or("");
    let mut candidates = Vec::new();
    let mut diagnostics = Vec::new();
    for reading in READINGS {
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
    let mut distinct: Vec<RegistryCandidate<TriggerSpec>> = Vec::new();
    for candidate in candidates {
        match distinct.iter_mut().find(|kept| kept.value == candidate.value) {
            // Both rules read the same meaning; either one's words are read.
            Some(kept) => kept.claims.extend(&candidate.claims),
            None => distinct.push(candidate),
        }
    }
    if distinct.len() > 1 {
        crate::parse_trace::event(format!(
            "{REGISTRY}: {} readings: {}",
            distinct.len(),
            distinct
                .iter()
                .map(|candidate| candidate.metadata.id.to_string())
                .collect::<Vec<_>>()
                .join(", ")
        ));
    }
    let outcome = resolve_registry_candidates(REGISTRY, distinct, diagnostics);
    if let ParseOutcome::Match(matched) = &outcome {
        crate::parse_trace::event(format!("{REGISTRY}: {} read the input", matched.value.rule));
    }
    outcome
}

/// "Whenever this creature or another nontoken Spirit you control dies or
/// deals combat damage to a player" (Millicent, Restless Revenant): both
/// verbs share the whole (possibly compound) subject, so each arm is the
/// subject followed by one verb phrase.
fn read_shared_subject_dies_or_deals_damage(
    input: &TriggerClause<'_>,
) -> Result<Option<TriggerSpec>, CardTextError> {
    let tokens = input.tokens;
    let Some(dies_idx) = tokens.iter().position(|token| token.matches_word("dies")) else {
        return Ok(None);
    };
    if dies_idx == 0
        || !tokens.get(dies_idx + 1).is_some_and(|token| token.is_word("or"))
        || !tokens.get(dies_idx + 2).is_some_and(|token| token.is_word("deals"))
    {
        return Ok(None);
    }
    let left_tokens = &tokens[..=dies_idx];
    let mut right_tokens = tokens[..dies_idx].to_vec();
    right_tokens.extend_from_slice(&tokens[dies_idx + 2..]);
    let (Ok(left), Ok(right)) = (
        parse_trigger_clause_lexed(left_tokens),
        parse_trigger_clause_lexed(&right_tokens),
    ) else {
        return Ok(None);
    };
    Ok(Some(TriggerSpec::Either(Box::new(left), Box::new(right))))
}

fn read_simple_beginning_of_combat(
    input: &TriggerClause<'_>,
) -> Result<Option<TriggerSpec>, CardTextError> {
    let tokens = input.tokens;
    if let Some(trigger) = try_parse_simple_beginning_of_combat_trigger_lexed(tokens) {
        return Ok(Some(trigger));
    }
    Ok(None)
}
fn read_simple_source_enters(
    input: &TriggerClause<'_>,
) -> Result<Option<TriggerSpec>, CardTextError> {
    let tokens = input.tokens;
    // A source ETB is one of the smallest and most frequent trigger clauses.
    // Claim its complete grammar shape before entering the compatibility
    // matchers below: several of those handlers carry large typed filter
    // temporaries even when their first word cannot match this family.
    if let Some(trigger) = try_parse_simple_source_enters_trigger_lexed(tokens) {
        return Ok(Some(trigger));
    }
    Ok(None)
}
fn read_while_qualified_event(
    input: &TriggerClause<'_>,
) -> Result<Option<TriggerSpec>, CardTextError> {
    let tokens = input.tokens;
    let craft_words = crate::lexer::token_word_refs(tokens).into_iter()
        .filter(|word| !matches!(*word, "a" | "an" | "the"))
        .collect::<Vec<_>>();
    if matches!(craft_words.as_slice(),
        ["this", "creature", "is", "exiled", "from", "battlefield", "while",
         "youre" | "you're", "activating", "craft", "ability"])
    {
        // The whole clause (articles included) is this exact shape.
        crate::word_claims::claim_tokens(tokens);
        return Ok(Some(TriggerSpec::ThisExiledFromBattlefieldDuringCostOfAbilityWithMarker {
            marker: "craft".into(),
        }));
    }
    // "Whenever you choose to put one or more cards on the bottom of your
    // library while scrying" (The Temporal Anchor): `while scrying` names the
    // scry action itself (CR 701.22a), whose bottom choice is its own event.
    if matches!(
        crate::lexer::token_word_refs(&trim_edge_punctuation(tokens)).as_slice(),
        [
            "you", "choose", "to", "put", "one", "or", "more", "cards", "on", "the", "bottom",
            "of", "your", "library", "while", "scrying",
        ]
    ) {
        crate::word_claims::claim_tokens(tokens);
        return Ok(Some(TriggerSpec::KeywordAction {
            action: crate::events::KeywordActionKind::ScryToBottom,
            player: crate::cards::builders::PlayerFilter::You,
            source_filter: None,
            during_your_turn: false,
        }));
    }
    // `... while <condition>` qualifies the event itself. Preserve it as
    // a typed matcher wrapper before union parsing or the broad attack/
    // cast routes can accept only the event prefix and silently discard
    // the board-state requirement. Recursive parsing is safe because the
    // left slice no longer contains the `while` separator.
    if let Some(while_idx) =
        crate::slice_primitives::select_position(tokens, |token| token.is_word("while"))
        && while_idx > 0
        && while_idx + 1 < tokens.len()
        // "When this creature enters and whenever it attacks while saddled"
        // (Autarch Mammoth): a repeated trigger introduction before the
        // `while` makes the qualifier belong to the last event only; the
        // repeated-intro union reading owns that shape.
        && !tokens[..while_idx].windows(2).any(|pair| {
            pair[0].matches_word("and") && pair[1].matches_any_word(&["when", "whenever", "at"])
        })
    {
        let trigger_tokens = trim_edge_punctuation(&tokens[..while_idx]);
        let condition_tokens = trim_edge_punctuation(&tokens[while_idx + 1..]);
        let mut trigger = parse_trigger_clause_lexed(&trigger_tokens)?;
        // The pronoun refers to the counter-bearing source. Keep its zone in
        // the event filter so this ability also functions outside the battlefield.
        let condition_words = crate::lexer::token_word_refs(&condition_tokens);
        if matches!(condition_words.as_slice(), ["its" | "it's", "exiled"] | ["it", "is", "exiled"])
            && let TriggerSpec::CounterRemovedFrom { filter, .. } = &mut trigger
            && filter.source
        {
            filter.zone = Some(Zone::Exile);
            crate::word_claims::claim_tokens(&tokens[while_idx..]);
            return Ok(Some(trigger));
        }
        let condition = crate::grammar::structure::parse_predicate_with_grammar_entrypoint_lexed(
            &condition_tokens,
        )?;
        // "while" introduces the event-time condition (which reads itself).
        crate::word_claims::claim_tokens(&tokens[while_idx..=while_idx]);
        // The qualification keeps its authored spelling ("while you
        // control a Dinosaur").
        return Ok(Some(TriggerSpec::ConditionQualified {
            trigger: Box::new(trigger),
            condition,
            surface: crate::lexer::render_literal_token_slice(&condition_tokens)
                .trim()
                .trim_end_matches('.')
                .to_string(),
        }));
    }
    Ok(None)
}
fn read_passive_sacrificed_or_destroyed(
    input: &TriggerClause<'_>,
) -> Result<Option<TriggerSpec>, CardTextError> {
    let tokens = input.tokens;
    if let Some(trigger) = try_parse_passive_sacrificed_or_destroyed_lexed(tokens)? {
        return Ok(Some(trigger));
    }
    Ok(None)
}
fn read_player_attack_with_aggregate(
    input: &TriggerClause<'_>,
) -> Result<Option<TriggerSpec>, CardTextError> {
    let tokens = input.tokens;
    if let Some(trigger) = try_parse_player_attack_with_aggregate_lexed(tokens)? {
        return Ok(Some(trigger));
    }
    Ok(None)
}
fn read_player_puts_object_onto_battlefield(
    input: &TriggerClause<'_>,
) -> Result<Option<TriggerSpec>, CardTextError> {
    let tokens = input.tokens;
    if let Some(trigger) = try_parse_player_puts_object_onto_battlefield_lexed(tokens)? {
        return Ok(Some(trigger));
    }
    Ok(None)
}
fn read_player_attack_with_one_or_more(
    input: &TriggerClause<'_>,
) -> Result<Option<TriggerSpec>, CardTextError> {
    let tokens = input.tokens;
    if let Some(trigger) = try_parse_player_attack_with_one_or_more_lexed(tokens)? {
        return Ok(Some(trigger));
    }
    Ok(None)
}
fn read_source_and_another_attack_different_players(
    input: &TriggerClause<'_>,
) -> Result<Option<TriggerSpec>, CardTextError> {
    let tokens = input.tokens;
    if let Some(trigger) = try_parse_source_and_another_attack_different_players(tokens) {
        return Ok(Some(trigger));
    }
    Ok(None)
}
fn read_shared_player_attack_draw_cast_union(
    input: &TriggerClause<'_>,
) -> Result<Option<TriggerSpec>, CardTextError> {
    let tokens = input.tokens;
    if let Some(union) = try_parse_shared_player_attack_draw_cast_union_lexed(tokens)? {
        return Ok(Some(union));
    }
    Ok(None)
}
fn read_repeated_intro_attack_union(
    input: &TriggerClause<'_>,
) -> Result<Option<TriggerSpec>, CardTextError> {
    let tokens = input.tokens;
    if let Some(union) = try_parse_repeated_intro_attack_union_lexed(tokens) {
        return Ok(Some(union));
    }
    Ok(None)
}
fn read_trigger_union(input: &TriggerClause<'_>) -> Result<Option<TriggerSpec>, CardTextError> {
    let tokens = input.tokens;
    if let Some(union) = try_parse_trigger_union_lexed(tokens) {
        return Ok(Some(union));
    }
    Ok(None)
}
fn read_combat_damage_trigger(
    input: &TriggerClause<'_>,
) -> Result<Option<TriggerSpec>, CardTextError> {
    let tokens = input.tokens;
    if let Some(trigger) = try_parse_combat_damage_trigger_lexed(tokens)? {
        return Ok(Some(trigger));
    }
    // "Whenever an opponent is dealt combat damage by one or more creatures
    // you control" (Lolth, Spider Queen's emblem): the passive voice of "one
    // or more creatures you control deal combat damage to an opponent" — the
    // same event, once for each damaged opponent.
    let words = crate::lexer::token_word_refs(tokens);
    if let Some(is_idx) = words
        .word_windows(5)
        .position(|window| window == ["is", "dealt", "combat", "damage", "by"])
        && matches!(words[..is_idx], ["an", "opponent"] | ["a", "player"])
        && words.get(is_idx + 5..is_idx + 8) == Some(&["one", "or", "more"][..])
    {
        let view = crate::lexer::TokenWordView::new(tokens);
        let (Some(recipient_end), Some(source_start)) = (
            view.map_word_to_token_start(is_idx),
            view.map_word_to_token_start(is_idx + 5),
        ) else {
            return Ok(None);
        };
        let mut active = tokens[source_start..].to_vec();
        active.extend(crate::lexer::synthetic_word_tokens(["deal", "combat", "damage", "to"]));
        active.extend_from_slice(&tokens[..recipient_end]);
        return try_parse_combat_damage_trigger_lexed(&active);
    }
    Ok(None)
}
/// "At the end of the first combat phase on your turn" (Zariel, Archduke of
/// Avernus's emblem): end of combat on your turn, only for the turn's first
/// combat phase.
fn read_first_combat_phase_end_trigger(
    input: &TriggerClause<'_>,
) -> Result<Option<TriggerSpec>, CardTextError> {
    let words = crate::lexer::token_word_refs(input.tokens);
    if words.as_slice()
        != ["the", "end", "of", "the", "first", "combat", "phase", "on", "your", "turn"]
    {
        return Ok(None);
    }
    let end_of_combat =
        crate::lexer::synthetic_word_tokens(["end", "of", "combat", "on", "your", "turn"]);
    let trigger = super::parse_trigger_clause_lexed(&end_of_combat)?;
    // The synthetic restatement carries no authored spans; the authored
    // words matched exactly above.
    crate::word_claims::claim_tokens(input.tokens);
    Ok(Some(TriggerSpec::ConditionQualified {
        trigger: Box::new(trigger),
        condition: crate::cards::builders::PredicateAst::FirstCombatPhaseOfTurn,
        surface: "of the first combat phase".to_string(),
    }))
}
fn read_source_with_filtered_attack_count_trigger(
    input: &TriggerClause<'_>,
) -> Result<Option<TriggerSpec>, CardTextError> {
    let tokens = input.tokens;
    if let Some(trigger) = try_parse_source_with_filtered_attack_count_trigger_lexed(tokens)? {
        return Ok(Some(trigger));
    }
    Ok(None)
}
