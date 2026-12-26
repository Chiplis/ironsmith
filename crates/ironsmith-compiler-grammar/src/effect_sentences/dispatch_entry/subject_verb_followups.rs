use crate::word_primitives::WordWindows as _;
use super::*;
use crate::ChoiceCount;
use crate::cards::builders::ForEachEffectAst;
use crate::cards::builders::SourcePredicateAst;
use crate::cards::builders::SubjectVerbSubjectAst;
use crate::grammar::effects::followup_shapes;
use crate::grammar::structure::parse_trailing_if_predicate_lexed;
use crate::recognition::{ParseDiagnostic, ParseOutcome, RuleId};
use crate::registry::{
    HeadDiscriminator, RegistryCandidate, RegistryRuleMetadata, resolve_registry_candidates,
};

pub(super) enum PreParseFollowupResult {
    Handled {
        consumed_sentences: usize,
        route: Option<&'static str>,
    },
    Plan(SentenceParsePlan),
}

pub(super) enum PostParseFollowupResult {
    Handled {
        consumed_sentences: usize,
    },
    /// The rule refined the already-parsed state or sentence effects in
    /// place; the dispatcher must still append the sentence normally.
    Annotated,
}

type PreParseFollowupRuleFn = for<'a> fn(
    &mut SentenceDispatchState<'a>,
    &[SentenceInput],
    usize,
    &[OwnedLexToken],
) -> ParseOutcome<PreParseFollowupResult>;

type PostParseFollowupRuleFn = for<'a> fn(
    &mut SentenceDispatchState<'a>,
    &[SentenceInput],
    usize,
    &[OwnedLexToken],
    &mut Vec<EffectAst>,
) -> ParseOutcome<PostParseFollowupResult>;

struct SubjectVerbFollowupRuleDef {
    id: &'static str,
    heads: &'static [&'static str],
    run: PreParseFollowupRuleFn,
}

struct SubjectVerbPostParseRuleDef {
    id: &'static str,
    heads: &'static [&'static str],
    run: PostParseFollowupRuleFn,
}

fn pre_followup_outcome(
    rule: RuleId,
    sentence_tokens: &[OwnedLexToken],
    result: Result<Option<PreParseFollowupResult>, CardTextError>,
) -> ParseOutcome<PreParseFollowupResult> {
    let span = crate::util::span_from_tokens(sentence_tokens);
    match result {
        Ok(Some(result)) => ParseOutcome::matched(result, span),
        Ok(None) => ParseOutcome::NoMatch,
        Err(error) => ParseOutcome::Error(ParseDiagnostic::from_card_text_error(rule, span, error)),
    }
}

fn post_followup_outcome(
    rule: RuleId,
    sentence_tokens: &[OwnedLexToken],
    result: Result<Option<PostParseFollowupResult>, CardTextError>,
) -> ParseOutcome<PostParseFollowupResult> {
    let span = crate::util::span_from_tokens(sentence_tokens);
    match result {
        Ok(Some(result)) => ParseOutcome::matched(result, span),
        Ok(None) => ParseOutcome::NoMatch,
        Err(error) => ParseOutcome::Error(ParseDiagnostic::from_card_text_error(rule, span, error)),
    }
}

macro_rules! pre_followup_rule {
    ($id:literal, $heads:expr, $run:path) => {
        SubjectVerbFollowupRuleDef {
            id: $id,
            heads: $heads,
            run: |state, sentences, sentence_idx, sentence_tokens| {
                pre_followup_outcome(
                    RuleId::new($id),
                    sentence_tokens,
                    $run(state, sentences, sentence_idx, sentence_tokens),
                )
            },
        }
    };
}

macro_rules! post_followup_rule {
    ($id:literal, $heads:expr, $run:path) => {
        SubjectVerbPostParseRuleDef {
            id: $id,
            heads: $heads,
            run: |state, sentences, sentence_idx, sentence_tokens, sentence_effects| {
                post_followup_outcome(
                    RuleId::new($id),
                    sentence_tokens,
                    $run(
                        state,
                        sentences,
                        sentence_idx,
                        sentence_tokens,
                        sentence_effects,
                    ),
                )
            },
        }
    };
}

fn effect_contains_search_library(effect: &EffectAst) -> bool {
    if matches!(
        effect,
        EffectAst::SubjectVerb(SubjectVerbEffectAst {
            action: SubjectVerbActionAst::ZoneMoves(ZoneMoveActionAst::SearchLibrary { .. }),
            ..
        })
    ) {
        return true;
    }

    let mut found = false;
    for_each_nested_effects(effect, true, |nested| {
        if !found {
            found = nested.iter().any(effect_contains_search_library);
        }
    });
    found
}

fn last_demonstrative_collection_filter(effects: &[EffectAst]) -> Option<ObjectFilter> {
    match effects.last()? {
        EffectAst::SubjectVerb(SubjectVerbEffectAst {
            action: SubjectVerbActionAst::LifeResources(LifeResourceActionAst::Draw { count }),
            ..
        }) => {
            let Value::Count(filter) = count.unhinted() else {
                return None;
            };
            Some(filter.clone())
        }
        EffectAst::SubjectVerb(SubjectVerbEffectAst {
            action: SubjectVerbActionAst::StatChanges(StatChangeActionAst::PumpAll { filter, .. }),
            ..
        }) => Some(filter.clone()),
        EffectAst::SubjectVerb(SubjectVerbEffectAst {
            action:
                SubjectVerbActionAst::PermanentState(PermanentStateActionAst::ScalePowerToughnessAll {
                    filter,
                    ..
                }),
            ..
        }) => Some(filter.clone()),
        EffectAst::ForEach(ForEachEffectAst::ForEachObject { filter, .. }) => Some(filter.clone()),
        _ => None,
    }
}

fn starts_with_demonstrative_object_gain(words: &[&str]) -> bool {
    let subject_is_demonstrative = words
        .first()
        .is_some_and(|word| matches!(*word, "that" | "those"))
        || (words.len() >= 3
            && matches!(words[0], "each" | "all")
            && words[1] == "of"
            && matches!(words[2], "that" | "those"));
    subject_is_demonstrative && words.iter().any(|word| matches!(*word, "gain" | "gains"))
}

fn build_grant_all_from_demonstrative_gain(
    filter: ObjectFilter,
    sentence_tokens: &[OwnedLexToken],
) -> Result<Option<EffectAst>, CardTextError> {
    let mut parsed = parse_effect_sentence_lexed(sentence_tokens)?;
    let [effect] = parsed.as_mut_slice() else {
        return Ok(None);
    };
    let EffectAst::SubjectVerb(SubjectVerbEffectAst { action, .. }) = effect else {
        return Ok(None);
    };
    let (abilities, duration, condition, parsed_set_quantifier_surface) = match action.clone() {
        SubjectVerbActionAst::Grants(GrantActionAst::GrantAbilitiesToTarget {
            abilities,
            duration,
            condition,
            set_quantifier_surface,
            ..
        })
        | SubjectVerbActionAst::Grants(GrantActionAst::GrantAbilitiesAll {
            abilities,
            duration,
            condition,
            set_quantifier_surface,
            ..
        }) => (abilities, duration, condition, set_quantifier_surface),
        _ => return Ok(None),
    };
    let authored_words = LexedClause::new(sentence_tokens).word_refs();
    let authored_set_quantifier_surface = (authored_words.first() == Some(&"those")
        || crate::word_primitives::parse_any_sequence_prefix(
            &authored_words,
            &[&["each", "of", "those"], &["all", "of", "those"]],
        ))
    .then_some(ironsmith_core::SetQuantifierSurface::Those);
    let set_quantifier_surface = parsed_set_quantifier_surface.or(authored_set_quantifier_surface);
    let mut rebuilt = if let Some(condition) = condition {
        EffectAst::subject_verb_grant_abilities_all_with_condition(
            filter, abilities, duration, condition,
        )
    } else {
        EffectAst::subject_verb_grant_abilities_all(filter, abilities, duration)
    };
    if let EffectAst::SubjectVerb(SubjectVerbEffectAst {
        action:
            SubjectVerbActionAst::Grants(GrantActionAst::GrantAbilitiesAll {
                set_quantifier_surface: rebuilt_surface,
                ..
            }),
        ..
    }) = &mut rebuilt
    {
        *rebuilt_surface = set_quantifier_surface;
    }
    Ok(Some(rebuilt))
}

#[cfg(test)]
#[path = "subject_verb_followups_inline_demonstrative_grant_surface_tests.rs"]
mod demonstrative_grant_surface_tests;

fn effect_needs_followup_library_shuffle(effect: &EffectAst) -> bool {
    if matches!(
        effect,
        EffectAst::ObjectChoices(ObjectChoiceEffectAst::ChooseObjectsAcrossZones { zones, .. })
            if zones.iter().any(|zone| zone == &Zone::Library)
    ) {
        return true;
    }

    let mut found = false;
    for_each_nested_effects(effect, true, |nested| {
        if !found {
            found = nested.iter().any(effect_needs_followup_library_shuffle);
        }
    });
    found
}

fn shuffle_library_if_previous_effect_happened() -> EffectAst {
    EffectAst::Conditionals(ConditionalEffectAst::IfResult {
        predicate: IfResultPredicate::SearchedLibrary,
        effects: vec![EffectAst::subject_verb(
            SubjectVerbRoleAst::LibraryOwner,
            PlayerAst::You,
            SubjectVerbActionAst::Library(LibraryActionAst::ShuffleLibrary),
        )],
    })
}

fn append_library_shuffle_followup_to_latest_search(effects: &mut Vec<EffectAst>) -> bool {
    let Some(last) = effects.last_mut() else {
        return false;
    };

    if let EffectAst::Votes(VoteEffectAst::VoteOption { effects, .. }) = last
        && effects.iter().any(effect_contains_search_library)
    {
        effects.push(shuffle_library_if_previous_effect_happened());
        return true;
    }

    if effect_contains_search_library(last) {
        effects.push(shuffle_library_if_previous_effect_happened());
        return true;
    }

    false
}

fn is_if_you_search_library_this_way_shuffle_sentence(tokens: &[OwnedLexToken]) -> bool {
    matches!(
        followup_shapes::parse_library_shuffle_followup_shape(tokens),
        Some(followup_shapes::LibraryShuffleFollowupShape::IfSearchedThisWay)
    )
}

fn is_then_that_player_shuffles_sentence(tokens: &[OwnedLexToken]) -> bool {
    matches!(
        followup_shapes::parse_library_shuffle_followup_shape(tokens),
        Some(followup_shapes::LibraryShuffleFollowupShape::ThatPlayer)
    )
}

fn is_if_you_do_return_source_exiled_cards_sentence(tokens: &[OwnedLexToken]) -> bool {
    let words = crate::util::non_article_token_word_refs(tokens);
    if words.len() < 7
        || !crate::word_primitives::parse_sequence_prefix(
            &words,
            &["if", "you", "do", "return", "those"],
        )
    {
        return false;
    }
    if words.get(5) != Some(&"cards") || words.get(6) != Some(&"to") {
        return false;
    }
    crate::word_primitives::sequence_occurs(&words, &["battlefield"])
        && words
            .iter()
            .any(|word| matches!(*word, "owner" | "owners" | "owner's" | "owners'"))
        && crate::word_primitives::sequence_occurs(&words, &["control"])
}

fn sacrifice_effect_targets_tagged_it(effect: &EffectAst) -> bool {
    let EffectAst::SubjectVerb(SubjectVerbEffectAst {
        action:
            SubjectVerbActionAst::ZoneMoves(ZoneMoveActionAst::Sacrifice {
                filter,
                count,
                target,
                one_of_referenced_set,
            }),
        ..
    }) = effect
    else {
        return false;
    };
    *count == 1
        && !*one_of_referenced_set
        && target.is_none()
        && filter.tagged_constraints.len() == 1
        && filter.tagged_constraints[0].tag.as_str()
            == crate::tag::CompilerReferenceTag::It.as_str()
        && filter.tagged_constraints[0].relation == TaggedOpbjectRelation::IsTaggedObject
}

fn sacrifice_effect_targets_source(effect: &EffectAst) -> bool {
    let EffectAst::SubjectVerb(SubjectVerbEffectAst {
        action:
            SubjectVerbActionAst::ZoneMoves(ZoneMoveActionAst::Sacrifice {
                filter,
                count,
                target,
                ..
            }),
        ..
    }) = effect
    else {
        return false;
    };
    *count == 1 && target.is_none() && filter.source
}

fn rule_matches_sentence_head(heads: &[&str], tokens: &[OwnedLexToken]) -> bool {
    if heads.is_empty() {
        return true;
    }
    LexedClause::new(tokens)
        .first_word()
        .is_some_and(|head| heads.iter().any(|candidate| candidate == &head))
}

fn pre_followup_subject_verb_route(id: &str) -> &'static str {
    match id {
        "library-shuffle" => {
            "subject-verb verb=Shuffle subject=implicit recognizer=library-followup"
        }
        "still-lands" => {
            "subject-verb verb=Remain subject=implicit recognizer=land-animation-followup"
        }
        "cant-be-regenerated" => {
            "subject-verb verb=Cant subject=implicit recognizer=regeneration-followup"
        }
        "damage-cant-be-prevented" => {
            "subject-verb verb=Deal subject=previous recognizer=unpreventable-damage-followup"
        }
        "copy-and-cast" => "subject-verb verb=Copy subject=implicit recognizer=copy-cast-followup",
        "token-followups" => "subject-verb verb=Create subject=implicit recognizer=token-followup",
        "exile-this-way" => "subject-verb verb=Exile subject=implicit recognizer=this-way-followup",
        "tap-damage-this-way" => {
            "subject-verb verb=Tap subject=implicit recognizer=damage-this-way-followup"
        }
        "destroy-those-creatures" => {
            "subject-verb verb=Destroy subject=implicit recognizer=referential-followup"
        }
        "otherwise" => "subject-verb verb=Do subject=implicit recognizer=otherwise-followup",
        _ => "subject-verb verb=Do subject=implicit recognizer=pre-parse-followup",
    }
}

pub(super) fn parse_animation_size_replacement_document(
    tokens: &[OwnedLexToken],
) -> Result<Option<Vec<EffectAst>>, CardTextError> {
    let sentences = crate::lexer::split_lexed_sentences(tokens);
    let Some(index) = sentences.iter().position(|sentence| {
        let words = crate::lexer::parser_token_word_refs(sentence);
        words.first() == Some(&"if")
            && words.last() == Some(&"instead")
            && words
                .word_windows(6)
                .any(|part| part == ["it", "has", "base", "power", "and", "toughness"])
    }) else {
        return Ok(None);
    };
    if index == 0 {
        return Err(CardTextError::ParseError(
            "animation size replacement lacks a preceding animation".into(),
        ));
    }
    let mut effects = crate::effect_sentences::parse_effect_sentences_lexed(sentences[index - 1])?;
    let mut carried_context = None;
    let mut state = SentenceDispatchState {
        effects: &mut effects,
        carried_context: &mut carried_context,
    };
    if pre_rule_animation_base_pt_replacement(&mut state, &[], index, sentences[index])?.is_none() {
        return Ok(None);
    }
    let mut prefix = Vec::new();
    for sentence in &sentences[..index - 1] {
        prefix.extend(crate::effect_sentences::parse_effect_sentences_lexed(
            sentence,
        )?);
    }
    prefix.extend(effects);
    for sentence in &sentences[index + 1..] {
        prefix.extend(crate::effect_sentences::parse_effect_sentences_lexed(
            sentence,
        )?);
    }
    Ok(Some(prefix))
}

pub(super) fn run_pre_parse_followup_registry(
    state: &mut SentenceDispatchState<'_>,
    sentences: &[SentenceInput],
    sentence_idx: usize,
    sentence_tokens: &[OwnedLexToken],
) -> Result<Option<PreParseFollowupResult>, CardTextError> {
    struct Candidate {
        result: PreParseFollowupResult,
        effects: Vec<EffectAst>,
        carried_context: Option<CarryContext>,
    }

    let baseline_effects = state.effects.clone();
    let baseline_carried_context = *state.carried_context;
    let mut candidates = Vec::new();
    let mut diagnostics = Vec::new();

    for rule in PRE_PARSE_SUBJECT_VERB_FOLLOWUP_RULES
        .iter()
        .filter(|rule| rule_matches_sentence_head(rule.heads, sentence_tokens))
    {
        let mut effects = baseline_effects.clone();
        let mut carried_context = baseline_carried_context;
        let mut candidate_state = SentenceDispatchState {
            effects: &mut effects,
            carried_context: &mut carried_context,
        };
        let (registry_outcome, registry_claims) = crate::word_claims::scoped(|| {
            (rule.run)(&mut candidate_state, sentences, sentence_idx, sentence_tokens)
        });
        match registry_outcome {
            ParseOutcome::Match(matched) => candidates.push(RegistryCandidate::new(
                RegistryRuleMetadata::distinct(
                    RuleId::new(rule.id),
                    HeadDiscriminator::words(rule.heads),
                ),
                Candidate {
                    result: matched.value,
                    effects,
                    carried_context,
                },
                matched.span,
            ).with_claims(registry_claims)),
            ParseOutcome::NoMatch => {}
            ParseOutcome::Error(diagnostic) => diagnostics.push(diagnostic),
        }
    }

    match resolve_registry_candidates(
        RuleId::new("subject-verb-pre-followup-registry"),
        candidates,
        diagnostics,
    ) {
        ParseOutcome::NoMatch => Ok(None),
        ParseOutcome::Error(diagnostic) => Err(diagnostic.into_card_text_error()),
        ParseOutcome::Match(matched) => {
            let rule_match = matched.value;
            let mut candidate = rule_match.value;
            *state.effects = candidate.effects;
            *state.carried_context = candidate.carried_context;
            parser_trace(
                format!(
                    "parse_effect_sentences:subject-verb-followup-pre:{}",
                    rule_match.rule
                )
                .as_str(),
                sentence_tokens,
            );
            if let PreParseFollowupResult::Handled { route, .. } = &mut candidate.result
                && route.is_none()
            {
                *route = Some(pre_followup_subject_verb_route(rule_match.rule.as_str()));
            }
            Ok(Some(candidate.result))
        }
    }
}

pub(super) fn run_post_parse_followup_registry(
    state: &mut SentenceDispatchState<'_>,
    sentences: &[SentenceInput],
    sentence_idx: usize,
    sentence_tokens: &[OwnedLexToken],
    sentence_effects: &mut Vec<EffectAst>,
) -> Result<Option<PostParseFollowupResult>, CardTextError> {
    struct Candidate {
        result: PostParseFollowupResult,
        effects: Vec<EffectAst>,
        carried_context: Option<CarryContext>,
        sentence_effects: Vec<EffectAst>,
    }

    let baseline_effects = state.effects.clone();
    let baseline_carried_context = *state.carried_context;
    let baseline_sentence_effects = sentence_effects.clone();
    let mut candidates = Vec::new();
    let mut diagnostics = Vec::new();

    for rule in POST_PARSE_SUBJECT_VERB_FOLLOWUP_RULES
        .iter()
        .filter(|rule| rule_matches_sentence_head(rule.heads, sentence_tokens))
    {
        let mut effects = baseline_effects.clone();
        let mut carried_context = baseline_carried_context;
        let mut candidate_sentence_effects = baseline_sentence_effects.clone();
        let mut candidate_state = SentenceDispatchState {
            effects: &mut effects,
            carried_context: &mut carried_context,
        };
        let (registry_outcome, registry_claims) = crate::word_claims::scoped(|| {
            (rule.run)(
                &mut candidate_state,
                sentences,
                sentence_idx,
                sentence_tokens,
                &mut candidate_sentence_effects,
            )
        });
        match registry_outcome {
            ParseOutcome::Match(matched) => candidates.push(RegistryCandidate::new(
                RegistryRuleMetadata::distinct(
                    RuleId::new(rule.id),
                    HeadDiscriminator::words(rule.heads),
                ),
                Candidate {
                    result: matched.value,
                    effects,
                    carried_context,
                    sentence_effects: candidate_sentence_effects,
                },
                matched.span,
            ).with_claims(registry_claims)),
            ParseOutcome::NoMatch => {}
            ParseOutcome::Error(diagnostic) => diagnostics.push(diagnostic),
        }
    }

    match resolve_registry_candidates(
        RuleId::new("subject-verb-post-followup-registry"),
        candidates,
        diagnostics,
    ) {
        ParseOutcome::NoMatch => Ok(None),
        ParseOutcome::Error(diagnostic) => Err(diagnostic.into_card_text_error()),
        ParseOutcome::Match(matched) => {
            let rule_match = matched.value;
            let candidate = rule_match.value;
            *state.effects = candidate.effects;
            *state.carried_context = candidate.carried_context;
            *sentence_effects = candidate.sentence_effects;
            parser_trace(
                format!(
                    "parse_effect_sentences:subject-verb-followup-post:{}",
                    rule_match.rule
                )
                .as_str(),
                sentence_tokens,
            );
            crate::parse_trace::event(format!("post-parse followup rule: {}", rule_match.rule));
            Ok(Some(candidate.result))
        }
    }
}

fn pre_rule_library_shuffle_followups(
    state: &mut SentenceDispatchState<'_>,
    _sentences: &[SentenceInput],
    _sentence_idx: usize,
    sentence_tokens: &[OwnedLexToken],
) -> Result<Option<PreParseFollowupResult>, CardTextError> {
    if is_if_you_search_library_this_way_shuffle_sentence(sentence_tokens) {
        if state
            .effects
            .iter()
            .any(effect_needs_followup_library_shuffle)
        {
            state
                .effects
                .push(shuffle_library_if_previous_effect_happened());
            return Ok(Some(PreParseFollowupResult::Handled {
                consumed_sentences: 1,
                route: None,
            }));
        }
        if append_library_shuffle_followup_to_latest_search(state.effects) {
            return Ok(Some(PreParseFollowupResult::Handled {
                consumed_sentences: 1,
                route: None,
            }));
        }
    }

    if is_then_that_player_shuffles_sentence(sentence_tokens)
        && state.effects.iter().any(effect_contains_search_library)
    {
        state.effects.push(EffectAst::subject_verb(
            SubjectVerbRoleAst::LibraryOwner,
            PlayerAst::That,
            SubjectVerbActionAst::Library(LibraryActionAst::ShuffleLibrary),
        ));
        return Ok(Some(PreParseFollowupResult::Handled {
            consumed_sentences: 1,
            route: None,
        }));
    }

    Ok(None)
}

/// Parse the optional source-exile plus collect-evidence procedure as one
/// correlated result. The evidence cards are a real graveyard selection with
/// an aggregate lower bound, and the `if you do` return is linked to the exact
/// source object moved to exile by the optional branch.
/// "The next time target creature adapts this turn, it adapts as though it
/// had no +1/+1 counters on it." (Biomancer's Familiar)
/// "Note the type of mana spent to pay this activation cost." (Jeweled Amulet)
fn pre_rule_note_activation_mana_type(
    _state: &mut SentenceDispatchState<'_>,
    _sentences: &[SentenceInput],
    _sentence_idx: usize,
    sentence_tokens: &[OwnedLexToken],
) -> Result<Option<PreParseFollowupResult>, CardTextError> {
    let words = crate::lexer::parser_token_word_refs(sentence_tokens);
    if words.as_slice()
        != [
            "note",
            "the",
            "type",
            "of",
            "mana",
            "spent",
            "to",
            "pay",
            "this",
            "activation",
            "cost",
        ]
    {
        return Ok(None);
    }
    crate::word_claims::claim_words(&words);
    Ok(Some(PreParseFollowupResult::Plan(SentenceParsePlan {
        tokens: sentence_tokens.to_vec(),
        wrap_if_result: None,
        direct_effects: Some(vec![EffectAst::NoteActivationManaType]),
        consumed_sentences: 1,
    })))
}

/// "Choose 1, 2, or 3 at random." (Tibalt's Trickery): a random number that a
/// following "that many" reads.
fn pre_rule_choose_number_at_random(
    _state: &mut SentenceDispatchState<'_>,
    _sentences: &[SentenceInput],
    _sentence_idx: usize,
    sentence_tokens: &[OwnedLexToken],
) -> Result<Option<PreParseFollowupResult>, CardTextError> {
    let words = crate::lexer::parser_token_word_refs(sentence_tokens);
    let Some(list) = words
        .strip_prefix(&["choose"][..])
        .and_then(|rest| rest.strip_suffix(&["at", "random"][..]))
    else {
        return Ok(None);
    };
    let mut choices = Vec::new();
    for (idx, word) in list.iter().enumerate() {
        if matches!(*word, "or" | "and") && idx + 2 == list.len() {
            continue;
        }
        let Some(number) = word
            .parse::<u32>()
            .ok()
            .or_else(|| crate::util::parse_number_word_u32(word))
        else {
            return Ok(None);
        };
        choices.push(number);
    }
    if choices.len() < 2 {
        return Ok(None);
    }
    Ok(Some(PreParseFollowupResult::Plan(SentenceParsePlan {
        tokens: sentence_tokens.to_vec(),
        wrap_if_result: None,
        direct_effects: Some(vec![EffectAst::subject_verb(
            SubjectVerbRoleAst::Actor,
            PlayerAst::Implicit,
            SubjectVerbActionAst::Random(
                crate::cards::builders::RandomActionAst::ChooseNumberAtRandom { choices },
            ),
        )]),
        consumed_sentences: 1,
    })))
}

fn pre_rule_next_adapt_ignores_counters(
    _state: &mut SentenceDispatchState<'_>,
    _sentences: &[SentenceInput],
    _sentence_idx: usize,
    sentence_tokens: &[OwnedLexToken],
) -> Result<Option<PreParseFollowupResult>, CardTextError> {
    const TAIL: &[&str] = &[
        "adapts", "this", "turn", "it", "adapts", "as", "though", "it", "had", "no", "+1/+1",
        "counters", "on", "it",
    ];
    let words = crate::lexer::parser_token_word_refs(sentence_tokens);
    let Some(rest) = words.strip_prefix(&["the", "next", "time"][..]) else {
        return Ok(None);
    };
    let Some(target_words) = rest.strip_suffix(TAIL) else {
        return Ok(None);
    };
    if target_words.is_empty() {
        return Ok(None);
    }
    let view = crate::lexer::TokenWordView::new(sentence_tokens);
    let (Some(start), Some(end)) = (
        view.map_word_to_token_start(3),
        view.map_word_to_token_start(3 + target_words.len()),
    ) else {
        return Ok(None);
    };
    let target = crate::util::parse_target_phrase(&sentence_tokens[start..end])?;
    // The exact frame around the target phrase.
    crate::word_claims::claim_words(&words[..3]);
    crate::word_claims::claim_words(&words[words.len() - TAIL.len()..]);
    Ok(Some(PreParseFollowupResult::Plan(SentenceParsePlan {
        tokens: sentence_tokens.to_vec(),
        wrap_if_result: None,
        direct_effects: Some(vec![EffectAst::subject_verb(
            SubjectVerbRoleAst::Actor,
            PlayerAst::Implicit,
            SubjectVerbActionAst::Counters(
                crate::cards::builders::CounterActionAst::NextAdaptIgnoresCounters { target },
            ),
        )]),
        consumed_sentences: 1,
    })))
}

/// "This ability still resolves if its target becomes illegal." (Gilded
/// Drake): suspends the all-targets-illegal rule (CR 608.2b) for the ability.
fn pre_rule_resolves_despite_illegal_targets(
    _state: &mut SentenceDispatchState<'_>,
    _sentences: &[SentenceInput],
    _sentence_idx: usize,
    sentence_tokens: &[OwnedLexToken],
) -> Result<Option<PreParseFollowupResult>, CardTextError> {
    let words = crate::lexer::parser_token_word_refs(sentence_tokens);
    let matches = crate::word_primitives::strip_any_prefix(
        &words,
        &[
            &[
                "this", "ability", "still", "resolves", "if", "its", "target", "becomes", "illegal",
            ],
            &[
                "this", "ability", "still", "resolves", "if", "its", "targets", "become", "illegal",
            ],
        ],
    )
    .is_some_and(|(_, rest)| rest.is_empty());
    if !matches {
        return Ok(None);
    }
    Ok(Some(PreParseFollowupResult::Plan(SentenceParsePlan {
        tokens: sentence_tokens.to_vec(),
        wrap_if_result: None,
        direct_effects: Some(vec![EffectAst::ResolvesDespiteIllegalTargets]),
        consumed_sentences: 1,
    })))
}

fn pre_rule_optional_source_exile_and_collect_evidence(
    _state: &mut SentenceDispatchState<'_>,
    sentences: &[SentenceInput],
    sentence_idx: usize,
    sentence_tokens: &[OwnedLexToken],
) -> Result<Option<PreParseFollowupResult>, CardTextError> {
    let words = crate::lexer::parser_token_word_refs(sentence_tokens);
    let expected_head = ["you", "may", "exile", "it", "and", "collect", "evidence"];
    if words.len() != 8
        || !words[..7]
            .iter()
            .zip(expected_head)
            .all(|(word, expected)| word.eq_ignore_ascii_case(expected))
    {
        return Ok(None);
    }
    let Some(amount) = crate::util::parse_number_word_u32(words[7]) else {
        return Ok(None);
    };
    let Some(followup) = sentences.get(sentence_idx + 1) else {
        return Ok(None);
    };
    let followup_words = crate::lexer::token_word_refs(followup.lexed());
    let expected_followup = [
        "if",
        "you",
        "do",
        "return",
        "this",
        "card",
        "to",
        "the",
        "battlefield",
        "tapped",
    ];
    if followup_words.len() != expected_followup.len()
        || !followup_words
            .iter()
            .zip(expected_followup)
            .all(|(word, expected)| word.eq_ignore_ascii_case(expected))
    {
        return Ok(None);
    }

    let source_exiled_tag = crate::util::helper_tag_for_tokens(sentence_tokens, "exiled");
    let evidence_tag = crate::util::helper_tag_for_tokens(sentence_tokens, "evidence");
    let evidence_filter = ObjectFilter::default()
        .in_zone(Zone::Graveyard)
        .owned_by(PlayerFilter::You)
        .match_tagged(
            crate::tag::CompilerReferenceTag::Triggering.bind(),
            crate::filter::TaggedOpbjectRelation::IsNotTaggedObject,
        );
    let choose_evidence = EffectAst::ObjectChoices(
        ObjectChoiceEffectAst::ChooseObjectsWithAggregateConstraint {
            filter: evidence_filter,
            count: ChoiceCount::any_number(),
            player: PlayerAst::You,
            tag: crate::tag::TagRef::of(evidence_tag.clone()),
            constraint: crate::effect::ChoiceAggregateConstraint::total_mana_value_at_least(amount),
        },
    );
    let exile_source = EffectAst::TagAffected {
        effect: Box::new(EffectAst::subject_verb_exile(
            TargetAst::Tagged(crate::tag::CompilerReferenceTag::Triggering.bind(), None),
            false,
        )),
        tag: crate::tag::TagRef::of(source_exiled_tag.clone()),
    };
    let collect_evidence = EffectAst::MoveTaggedGroupToZone {
        tag: crate::tag::TagRef::of(evidence_tag),
        zone: Zone::Exile,
    };
    let return_source = EffectAst::subject_verb_return_to_battlefield(
        TargetAst::Tagged(crate::tag::TagRef::of(source_exiled_tag), None),
        true,
        false,
        false,
        ReturnControllerAst::Preserve,
        None,
    );

    Ok(Some(PreParseFollowupResult::Plan(SentenceParsePlan {
        tokens: sentence_tokens.to_vec(),
        wrap_if_result: None,
        direct_effects: Some(vec![
            EffectAst::Permissions(PermissionEffectAst::May {
                effects: vec![
                    choose_evidence,
                    exile_source,
                    collect_evidence,
                    EffectAst::subject_verb_emit_keyword_action(
                        crate::events::KeywordActionKind::CollectEvidence,
                        amount,
                    ),
                ],
            }),
            EffectAst::Conditionals(ConditionalEffectAst::IfResult {
                predicate: IfResultPredicate::Did,
                effects: vec![return_source],
            }),
        ]),
        consumed_sentences: 2,
    })))
}

fn pre_rule_search_exiled_cards_owner(
    state: &mut SentenceDispatchState<'_>,
    sentences: &[SentenceInput],
    sentence_idx: usize,
    sentence_tokens: &[OwnedLexToken],
) -> Result<Option<PreParseFollowupResult>, CardTextError> {
    let words = crate::lexer::parser_token_word_refs(sentence_tokens);
    let words = words.strip_prefix(&["then"]).unwrap_or(&words);
    if !words.starts_with(&["search", "its", "owners"])
        && !words.starts_with(&["search", "its", "owner's"])
    {
        return Ok(None);
    }
    if !words
        .word_windows(3)
        .any(|words| words == ["with", "that", "name"])
    {
        return Ok(None);
    }
    let Some(EffectAst::Conditionals(ConditionalEffectAst::Conditional { if_true, .. })) =
        state.effects.last_mut()
    else {
        return Ok(None);
    };
    if !tag_latest_prior_exile(if_true) {
        return Ok(None);
    }
    let mut combined = sentence_tokens.to_vec();
    let mut consumed = 1;
    if let Some(next) = sentences.get(sentence_idx + 1) {
        let next_words = crate::lexer::parser_token_word_refs(next.lexed());
        if next_words.starts_with(&["that", "player"]) {
            combined.extend(crate::lexer::lex_line(".", 0)?);
            combined.extend_from_slice(next.lexed());
            consumed += 1;
        }
    }
    let mut effects = parse_effect_sentences_lexed(&combined)?;
    fn bind_name(effects: &mut [EffectAst]) {
        for effect in effects {
            if let EffectAst::ObjectChoices(ObjectChoiceEffectAst::ChooseObjectsAcrossZones {
                filter,
                ..
            }) = effect
            {
                if matches!(
                    filter.owner,
                    Some(PlayerFilter::OwnerOf(crate::target::ObjectRef::Target))
                ) {
                    filter.owner = Some(PlayerFilter::OwnerOf(crate::target::ObjectRef::Tagged(
                        crate::tag::CompilerReferenceTag::PriorExiledCard.key(),
                    )));
                }
                for constraint in &mut filter.tagged_constraints {
                    if constraint.tag == crate::tag::CompilerReferenceTag::ChosenName.key() {
                        constraint.tag = crate::tag::CompilerReferenceTag::PriorExiledCard.key();
                    }
                }
            }
            for_each_nested_effects_mut(effect, true, bind_name);
        }
    }
    bind_name(&mut effects);
    if_true.push(EffectAst::ForEach(ForEachEffectAst::ForEachTagged {
        tag: crate::tag::CompilerReferenceTag::PriorExiledCard.bind(),
        effects,
    }));
    Ok(Some(PreParseFollowupResult::Handled {
        consumed_sentences: consumed,
        route: None,
    }))
}

#[cfg(test)]
#[path = "subject_verb_followups_inline_collect_evidence_followup_tests_2.rs"]
mod collect_evidence_followup_tests;

fn pre_rule_return_source_exiled_cards_if_source_sacrificed(
    state: &mut SentenceDispatchState<'_>,
    _sentences: &[SentenceInput],
    _sentence_idx: usize,
    sentence_tokens: &[OwnedLexToken],
) -> Result<Option<PreParseFollowupResult>, CardTextError> {
    if !is_if_you_do_return_source_exiled_cards_sentence(sentence_tokens) {
        return Ok(None);
    }

    let Some(previous) = state.effects.last_mut() else {
        return Ok(None);
    };
    if sacrifice_effect_targets_tagged_it(previous) {
        *previous =
            EffectAst::subject_verb_sacrifice(PlayerAst::You, ObjectFilter::source(), 1, None);
    } else if !sacrifice_effect_targets_source(previous) {
        return Ok(None);
    }

    state
        .effects
        .push(EffectAst::Conditionals(ConditionalEffectAst::IfResult {
            predicate: IfResultPredicate::Did,
            effects: vec![EffectAst::subject_verb_return_all_to_battlefield(
                ObjectFilter::tagged(crate::tag::CompilerReferenceTag::SourceExiled.bind())
                    .in_zone(Zone::Exile),
                false,
                false,
                ReturnControllerAst::Owner,
            )],
        }));
    Ok(Some(PreParseFollowupResult::Handled {
        consumed_sentences: 1,
        route: Some(
            "subject-verb verb=Return subject=source-exiled recognizer=source-sacrifice-followup",
        ),
    }))
}

fn pre_rule_future_zone_replacement_followup(
    _state: &mut SentenceDispatchState<'_>,
    _sentences: &[SentenceInput],
    _sentence_idx: usize,
    sentence_tokens: &[OwnedLexToken],
) -> Result<Option<PreParseFollowupResult>, CardTextError> {
    if !sentence_contains(sentence_tokens, WOULD_DIE_THIS_TURN_PHRASE) {
        return Ok(None);
    }
    if !matches!(
        classify_instead_followup_tokens(sentence_tokens),
        InsteadSemantics::FutureReplacement
    ) {
        return Ok(None);
    }
    let Some(replacement) = future_zone_replacement_from_sentence_tokens(sentence_tokens) else {
        return Ok(None);
    };
    Ok(Some(PreParseFollowupResult::Plan(SentenceParsePlan {
        tokens: sentence_tokens.to_vec(),
        wrap_if_result: None,
        direct_effects: Some(vec![replacement]),
        consumed_sentences: 1,
    })))
}

fn pre_rule_skip_tapped_source_turn_replacement(
    _state: &mut SentenceDispatchState<'_>,
    sentences: &[SentenceInput],
    sentence_idx: usize,
    sentence_tokens: &[OwnedLexToken],
) -> Result<Option<PreParseFollowupResult>, CardTextError> {
    if !followup_shapes::is_skip_tapped_source_turn_replacement(sentence_tokens) {
        return Ok(None);
    }
    // CR 614.10: "If you would begin your turn ..., you may skip that turn
    // instead" replaces the turn's beginning. The whole line is the static
    // ability `MaySkipTurnWhileSourceTappedThenUntap`
    // (keyword_static::parse_may_skip_turn_while_source_tapped_line), which
    // the turn runner offers before the next turn begins. Lowering it here as
    // a resolution check produced an effect that never runs (and skipped the
    // *next* turn when it did), so any sentence-level reading is refused.
    if sentences.is_empty() || sentence_idx < sentences.len() {
        return Err(CardTextError::ParseError(
            "unsupported turn-begin skip replacement (CR 614.10): 'if you would begin your turn while this artifact is tapped, you may skip that turn instead'".to_string(),
        ));
    }
    let has_untap_followup = sentences
        .get(sentence_idx + 1)
        .is_some_and(|sentence| followup_shapes::is_if_did_untap_source_followup(sentence.lexed()));
    let mut optional_skip_effects = vec![EffectAst::subject_verb_skip_turn(PlayerAst::You)];
    if has_untap_followup {
        optional_skip_effects.push(EffectAst::Conditionals(ConditionalEffectAst::IfResult {
            predicate: IfResultPredicate::Did,
            effects: vec![EffectAst::subject_verb_untap(TargetAst::Source(None))],
        }));
    }
    let if_true = vec![EffectAst::Permissions(PermissionEffectAst::May {
        effects: optional_skip_effects,
    })];
    Ok(Some(PreParseFollowupResult::Plan(SentenceParsePlan {
        tokens: sentence_tokens.to_vec(),
        wrap_if_result: None,
        direct_effects: Some(vec![EffectAst::Conditionals(
            ConditionalEffectAst::Conditional {
                predicate: PredicateAst::Source(SourcePredicateAst::SourceIsTapped),
                if_true,
                if_false: Vec::new(),
            },
        )]),
        consumed_sentences: if has_untap_followup { 2 } else { 1 },
    })))
}

/// "Whenever a card is drawn this way, <effects>." (Explosion of Riches):
/// one reflexive trigger per card the preceding instructions drew (CR 603.12),
/// whoever drew it. Each single-card draw of the program is followed by its
/// own "when you do" reflexive trigger, so a declined optional draw (or an
/// empty library) creates none.
fn pre_rule_whenever_card_drawn_this_way_followup(
    state: &mut SentenceDispatchState<'_>,
    _sentences: &[SentenceInput],
    _sentence_idx: usize,
    sentence_tokens: &[OwnedLexToken],
) -> Result<Option<PreParseFollowupResult>, CardTextError> {
    const HEAD: &[&str] = &["whenever", "a", "card", "is", "drawn", "this", "way"];
    let tokens = crate::util::trim_edge_punctuation_tokens(sentence_tokens);
    let view = crate::lexer::TokenWordView::new(tokens);
    let words = view.word_refs();
    if !words.starts_with(HEAD) || words.len() == HEAD.len() {
        return Ok(None);
    }
    let Some(body_start) = view.token_start_indices().get(HEAD.len()).copied() else {
        return Ok(None);
    };
    let body = trim_commas(&tokens[body_start..]);
    if body.is_empty() {
        return Ok(None);
    }
    let reflexive_body = crate::clause_support::parse_effect_sentences_lexed(&body)?;
    if reflexive_body.is_empty() {
        return Ok(None);
    }
    fn single_draw(effect: &EffectAst) -> Option<bool> {
        match effect {
            EffectAst::SubjectVerb(SubjectVerbEffectAst {
                action: SubjectVerbActionAst::LifeResources(LifeResourceActionAst::Draw { count }),
                ..
            }) => Some(matches!(count.unhinted(), Value::Fixed(1))),
            _ => None,
        }
    }
    /// Returns (single draws bound, other draws seen).
    fn bind(effects: &mut [EffectAst], body: &[EffectAst]) -> (usize, usize) {
        let (mut bound, mut other) = (0, 0);
        for slot in effects.iter_mut() {
            match single_draw(slot) {
                Some(true) => {
                    let draw = std::mem::replace(slot, EffectAst::Sequence { effects: Vec::new() });
                    *slot = EffectAst::Sequence {
                        effects: vec![
                            draw,
                            EffectAst::Conditionals(ConditionalEffectAst::WhenResult {
                                predicate: IfResultPredicate::Did,
                                effects: body.to_vec(),
                            }),
                        ],
                    };
                    bound += 1;
                }
                Some(false) => other += 1,
                None => for_each_nested_effects_mut(slot, true, |nested| {
                    let (b, o) = bind(nested, body);
                    bound += b;
                    other += o;
                }),
            }
        }
        (bound, other)
    }
    let mut rewritten = state.effects.clone();
    let (bound, other) = bind(&mut rewritten, &reflexive_body);
    if bound == 0 || other != 0 {
        return Err(CardTextError::ParseError(
            "'whenever a card is drawn this way' requires preceding single-card draws".into(),
        ));
    }
    *state.effects = rewritten;
    *state.carried_context = None;
    crate::word_claims::claim_words(&words[..HEAD.len()]);
    Ok(Some(PreParseFollowupResult::Handled {
        consumed_sentences: 1,
        route: Some("whenever-card-drawn-this-way-reflexive"),
    }))
}

fn pre_rule_damage_this_way_player_followup(
    _state: &mut SentenceDispatchState<'_>,
    _sentences: &[SentenceInput],
    _sentence_idx: usize,
    sentence_tokens: &[OwnedLexToken],
) -> Result<Option<PreParseFollowupResult>, CardTextError> {
    let direct_effects = match followup_shapes::parse_damaged_player_followup_shape(sentence_tokens)
    {
        Some(followup_shapes::DamagedPlayerFollowupShape::CantCastNoncreatureSpellsThisTurn) => {
            vec![EffectAst::ForEach(ForEachEffectAst::ForEachTaggedPlayer {
                require_evidence: false,
                tag: crate::tag::CompilerReferenceTag::Damaged0.bind(),
                effects: vec![EffectAst::subject_verb_cant(
                    crate::effect::Restriction::cast_spells_matching(
                        PlayerFilter::IteratedPlayer,
                        ObjectFilter::noncreature_spell(),
                    ),
                    crate::effect::Until::EndOfTurn,
                    None,
                )],
            })]
        }
        Some(followup_shapes::DamagedPlayerFollowupShape::CantGainLifeRestOfGame) => {
            vec![EffectAst::Conditionals(ConditionalEffectAst::IfResult {
                predicate: IfResultPredicate::DealtDamageToPlayer,
                effects: vec![EffectAst::subject_verb_cant(
                    crate::effect::Restriction::gain_life(PlayerFilter::DamagedPlayer),
                    crate::effect::Until::Forever,
                    None,
                )],
            })]
        }
        None => return Ok(None),
    };
    Ok(Some(PreParseFollowupResult::Plan(SentenceParsePlan {
        tokens: sentence_tokens.to_vec(),
        wrap_if_result: None,
        direct_effects: Some(direct_effects),
        consumed_sentences: 1,
    })))
}

fn pre_rule_tap_damage_this_way_followup(
    _state: &mut SentenceDispatchState<'_>,
    _sentences: &[SentenceInput],
    _sentence_idx: usize,
    sentence_tokens: &[OwnedLexToken],
) -> Result<Option<PreParseFollowupResult>, CardTextError> {
    if !followup_shapes::is_tap_damaged_creatures_followup(sentence_tokens) {
        return Ok(None);
    }

    Ok(Some(PreParseFollowupResult::Plan(SentenceParsePlan {
        tokens: sentence_tokens.to_vec(),
        wrap_if_result: None,
        // "Tap each creature dealt damage this way" (Aurelia's Fury): the
        // remembered damage recipients can include players, planeswalkers and
        // battles; only the creatures among them are tapped.
        direct_effects: Some(vec![EffectAst::subject_verb_tap_all(
            ObjectFilter::creature().match_tagged(
                crate::tag::CompilerReferenceTag::Damaged0.bind(),
                crate::filter::TaggedOpbjectRelation::IsTaggedObject,
            ),
        )]),
        consumed_sentences: 1,
    })))
}

fn pre_rule_still_lands_followup(
    state: &mut SentenceDispatchState<'_>,
    sentences: &[SentenceInput],
    sentence_idx: usize,
    sentence_tokens: &[OwnedLexToken],
) -> Result<Option<PreParseFollowupResult>, CardTextError> {
    let is_still_lands_followup = is_still_lands_followup_sentence(sentence_tokens);
    let previous_sentence_is_land_animation =
        previous_sentence_is_temporary_land_animation(sentences, sentence_idx);
    let marked_preceding_animation = is_still_lands_followup
        && match followup_shapes::parse_still_single_subtyped_land_followup(sentence_tokens) {
            // "It's still a Cave land." (Cavernous Maw)
            Some(subtype) => mark_last_animation_retaining(
                state.effects,
                ironsmith_core::TypeRetentionSurface::StillASubtypedLand(subtype),
            ),
            None => mark_last_animation_as_still_a_land(state.effects),
        };
    if is_still_lands_followup
        && (marked_preceding_animation || previous_sentence_is_land_animation)
    {
        return Ok(Some(PreParseFollowupResult::Handled {
            consumed_sentences: 1,
            route: None,
        }));
    }
    // "It's still an enchantment." (Cacophony Unleashed): the animated
    // object keeps its other card types (CR 205.1b), so the preceding
    // animation adds the creature type instead of replacing its types.
    if let Some(card_type) = followup_shapes::parse_still_card_type_followup(sentence_tokens)
        && card_type != crate::types::CardType::Land
        && mark_last_animation_retaining(
            state.effects,
            ironsmith_core::TypeRetentionSurface::StillACardTypeSentence(card_type),
        )
    {
        return Ok(Some(PreParseFollowupResult::Handled {
            consumed_sentences: 1,
            route: None,
        }));
    }
    Ok(None)
}

fn mark_last_animation_as_still_a_land(effects: &mut [EffectAst]) -> bool {
    mark_last_animation_retaining(effects, ironsmith_core::TypeRetentionSurface::StillALand)
}

fn mark_last_animation_retaining(
    effects: &mut [EffectAst],
    surface: ironsmith_core::TypeRetentionSurface,
) -> bool {
    for effect in effects.iter_mut().rev() {
        if mark_animation_retaining(effect, surface) {
            return true;
        }
    }
    false
}

fn mark_animation_retaining(
    effect: &mut EffectAst,
    surface: ironsmith_core::TypeRetentionSurface,
) -> bool {
    if let EffectAst::SubjectVerb(SubjectVerbEffectAst {
        action:
            SubjectVerbActionAst::Characteristics(CharacteristicActionAst::BecomeBasePtCreature {
                preserve_other_types,
                type_retention_surface,
                ..
            }),
        ..
    }) = effect
    {
        *preserve_other_types = true;
        *type_retention_surface = Some(surface);
        return true;
    }

    let mut marked = false;
    for_each_nested_effects_mut(effect, true, |nested| {
        if !marked {
            marked = mark_last_animation_retaining(nested, surface);
        }
    });
    marked
}

pub(super) fn is_still_lands_followup_sentence(sentence_tokens: &[OwnedLexToken]) -> bool {
    followup_shapes::is_still_land_followup(sentence_tokens)
}

pub(super) fn previous_sentence_is_temporary_land_animation(
    sentences: &[SentenceInput],
    sentence_idx: usize,
) -> bool {
    sentence_idx
        .checked_sub(1)
        .and_then(|idx| sentences.get(idx))
        .is_some_and(|previous_sentence| {
            followup_shapes::is_temporary_land_animation_sentence(previous_sentence.lowered())
        })
}

fn pre_rule_extremum_choice_followup(
    state: &mut SentenceDispatchState<'_>,
    _sentences: &[SentenceInput],
    _sentence_idx: usize,
    sentence_tokens: &[OwnedLexToken],
) -> Result<Option<PreParseFollowupResult>, CardTextError> {
    if super::super::chain_carry::bind_extremum_choice_followup(state.effects, sentence_tokens) {
        return Ok(Some(PreParseFollowupResult::Handled {
            consumed_sentences: 1,
            route: None,
        }));
    }
    Ok(None)
}

fn pre_rule_cant_be_regenerated_followup(
    state: &mut SentenceDispatchState<'_>,
    _sentences: &[SentenceInput],
    _sentence_idx: usize,
    sentence_tokens: &[OwnedLexToken],
) -> Result<Option<PreParseFollowupResult>, CardTextError> {
    let Some(shape) = followup_shapes::parse_cant_be_regenerated_followup(sentence_tokens) else {
        return Ok(None);
    };
    let applied = if matches!(
        shape.subject,
        followup_shapes::CantBeRegeneratedSubject::They
            | followup_shapes::CantBeRegeneratedSubject::GroupDestroyedThisWay
    ) {
        apply_cant_be_regenerated_to_last_destroy_group(state.effects)
    } else {
        apply_cant_be_regenerated_to_last_destroy_effect(state.effects)
    };
    if applied {
        if matches!(
            shape.subject,
            followup_shapes::CantBeRegeneratedSubject::CreatureDestroyedThisWay
                | followup_shapes::CantBeRegeneratedSubject::GroupDestroyedThisWay
        ) {
            super::mark_last_destroy_creature_destroyed_this_way_surface(state.effects);
        }
        if shape.subject == followup_shapes::CantBeRegeneratedSubject::TheCreature {
            super::mark_last_destroy_definite_noun_rider_surface(state.effects);
        }
        return Ok(Some(PreParseFollowupResult::Handled {
            consumed_sentences: 1,
            route: None,
        }));
    }
    if is_cant_be_regenerated_this_turn_followup_sentence(sentence_tokens)
        && apply_cant_be_regenerated_to_last_target_effect(state.effects)
    {
        return Ok(Some(PreParseFollowupResult::Handled {
            consumed_sentences: 1,
            route: None,
        }));
    }
    Err(CardTextError::ParseError(format!(
        "unsupported standalone cant-be-regenerated clause (clause: '{}')",
        LexedClause::new(sentence_tokens).text()
    )))
}

fn pre_rule_copy_and_cast_followups(
    state: &mut SentenceDispatchState<'_>,
    sentences: &[SentenceInput],
    sentence_idx: usize,
    sentence_tokens: &[OwnedLexToken],
) -> Result<Option<PreParseFollowupResult>, CardTextError> {
    if let Some(spec) = parse_same_sentence_copy_and_may_cast_copy(sentence_tokens)? {
        state.effects.push(build_may_cast_tagged_effect(&spec));
        return Ok(Some(PreParseFollowupResult::Handled {
            consumed_sentences: 1,
            route: None,
        }));
    }

    if sentence_idx + 1 < sentences.len() && is_simple_copy_reference_sentence(sentence_tokens) {
        let next_tokens = strip_embedded_token_rules_text(sentences[sentence_idx + 1].lexed());
        if let Some(spec) = parse_may_cast_it_sentence(&next_tokens)
            && spec.as_copy
        {
            return Ok(Some(PreParseFollowupResult::Plan(SentenceParsePlan {
                tokens: sentence_tokens.to_vec(),
                wrap_if_result: None,
                direct_effects: Some(vec![build_may_cast_tagged_effect(&spec)]),
                consumed_sentences: 2,
            })));
        }
    }

    if let Some(reduction) =
        crate::activation_and_restrictions::parse_copy_reference_cost_reduction_sentence(
            sentence_tokens,
        )
    {
        if attach_copy_cost_reduction_to_effects(state.effects, &reduction) {
            return Ok(Some(PreParseFollowupResult::Handled {
                consumed_sentences: 1,
                route: None,
            }));
        }
        return Err(CardTextError::ParseError(format!(
            "unsupported standalone copy cost-reduction clause (clause: '{}')",
            LexedClause::new(sentence_tokens).text()
        )));
    }

    if let Some(reduction) =
        crate::activation_and_restrictions::parse_cast_this_way_cost_reduction_sentence(
            sentence_tokens,
        )
        && attach_cast_cost_reduction_to_effects(state.effects, &reduction)
    {
        return Ok(Some(PreParseFollowupResult::Handled {
            consumed_sentences: 1,
            route: None,
        }));
    }

    if let Some(spec) = parse_may_cast_it_sentence(sentence_tokens) {
        let mut cast = build_may_cast_tagged_effect(&spec);
        if spec.as_copy
            && let Some(delayed_effects) = state
                .effects
                .last_mut()
                .and_then(trailing_delayed_trigger_effects_mut)
        {
            if delayed_effects
                .iter()
                .any(effect_references_prior_exiled_card)
            {
                bind_cast_tag_to_prior_exiled_card(&mut cast);
            }
            delayed_effects.push(cast);
        } else {
            state.effects.push(cast);
        }
        return Ok(Some(PreParseFollowupResult::Handled {
            consumed_sentences: 1,
            route: None,
        }));
    }

    Ok(None)
}

fn pre_rule_damage_cant_be_prevented_followup(
    state: &mut SentenceDispatchState<'_>,
    _sentences: &[SentenceInput],
    _sentence_idx: usize,
    sentence_tokens: &[OwnedLexToken],
) -> Result<Option<PreParseFollowupResult>, CardTextError> {
    if effect_grammar::clause_dispatch_shapes::parse_direct_clause_shape(sentence_tokens)
        != Some(effect_grammar::clause_dispatch_shapes::DirectClauseShape::DamageCantBePrevented)
    {
        return Ok(None);
    }
    if !mark_last_deal_damage_unpreventable(state.effects) {
        return Err(CardTextError::ParseError(format!(
            "unpreventable-damage rider has no preceding damage effect (clause: '{}')",
            LexedClause::new(sentence_tokens).text()
        )));
    }
    Ok(Some(PreParseFollowupResult::Handled {
        consumed_sentences: 1,
        route: None,
    }))
}

fn mark_last_deal_damage_unpreventable(effects: &mut [EffectAst]) -> bool {
    for index in (0..effects.len()).rev() {
        if mark_deal_damage_unpreventable_in_effect(&mut effects[index]) {
            // "It deals an amount of damage of your choice to you and target
            // creature. The damage can't be prevented.": one shared amount
            // split into adjacent per-recipient instructions is one damage.
            let shared = top_level_deal_damage_amount(&effects[index]).cloned();
            let mut previous = index;
            while let Some(amount) = shared.as_ref()
                && previous > 0
                && top_level_deal_damage_amount(&effects[previous - 1]) == Some(amount)
            {
                previous -= 1;
                mark_deal_damage_unpreventable_in_effect(&mut effects[previous]);
            }
            return true;
        }
    }
    false
}

fn top_level_deal_damage_amount(effect: &EffectAst) -> Option<&crate::effect::Value> {
    match effect {
        EffectAst::SubjectVerb(subject_verb) => match &subject_verb.action {
            SubjectVerbActionAst::Damage(DamageActionAst::DealDamage { amount, .. }) => Some(amount),
            _ => None,
        },
        _ => None,
    }
}

fn mark_deal_damage_unpreventable_in_effect(effect: &mut EffectAst) -> bool {
    match effect {
        EffectAst::SubjectVerb(subject_verb) => match &mut subject_verb.action {
            SubjectVerbActionAst::Damage(DamageActionAst::DealDamage { unpreventable, .. }) => {
                *unpreventable = true;
                true
            }
            SubjectVerbActionAst::Damage(DamageActionAst::DealDamageEqualToPower {
                unpreventable,
                ..
            }) => {
                *unpreventable = true;
                true
            }
            _ => false,
        },
        _ => {
            let mut marked = false;
            for_each_nested_effects_mut(effect, true, |nested| {
                if marked {
                    return;
                }
                for nested_effect in nested.iter_mut().rev() {
                    if mark_deal_damage_unpreventable_in_effect(nested_effect) {
                        marked = true;
                        break;
                    }
                }
            });
            marked
        }
    }
}

fn has_trailing_unpreventable_damage_rider(tokens: &[OwnedLexToken]) -> bool {
    let words = LexedClause::new(tokens).word_refs();
    const RIDERS: &[&[&str]] = &[
        &["the", "damage", "cant", "be", "prevented"],
        &["the", "damage", "can't", "be", "prevented"],
        &["damage", "cant", "be", "prevented"],
        &["damage", "can't", "be", "prevented"],
        &["that", "damage", "cant", "be", "prevented"],
        &["that", "damage", "can't", "be", "prevented"],
    ];
    RIDERS.iter().any(|rider| {
        words
            .get(words.len().saturating_sub(rider.len())..)
            .is_some_and(|tail| tail == *rider)
    })
}

/// Bind a conditional entry modifier to the immediately preceding typed token
/// producer. This keeps the modifier executable: the true branch creates the
/// token tapped and attacking, while the false branch preserves the authored
/// ordinary creation. A standalone conditional sentence, or a different
/// token follow-up, deliberately stays on the ordinary parser path.
pub(super) fn is_conditional_token_entry_followup_sentence(
    sentence_tokens: &[OwnedLexToken],
) -> bool {
    if !sentence_tokens
        .first()
        .is_some_and(|token| token.is_word("if"))
    {
        return false;
    }
    let Some(comma_idx) =
        crate::slice_primitives::select_position(sentence_tokens, OwnedLexToken::is_comma)
    else {
        return false;
    };
    let followup_tokens = trim_commas(&sentence_tokens[comma_idx + 1..]);
    matches!(
        parse_token_copy_followup_sentence_lexed(&followup_tokens),
        Some(TokenCopyFollowup::EnterTappedAndAttacking)
    )
}

pub(super) fn try_bind_conditional_token_entry_followup(
    effects: &mut Vec<EffectAst>,
    sentence_tokens: &[OwnedLexToken],
) -> Result<bool, CardTextError> {
    if !is_conditional_token_entry_followup_sentence(sentence_tokens) {
        return Ok(false);
    }
    let Some(comma_idx) =
        crate::slice_primitives::select_position(sentence_tokens, OwnedLexToken::is_comma)
    else {
        return Ok(false);
    };
    let predicate_tokens = trim_commas(&sentence_tokens[1..comma_idx]);
    let followup_tokens = trim_commas(&sentence_tokens[comma_idx + 1..]);
    if predicate_tokens.is_empty() || followup_tokens.is_empty() {
        return Ok(false);
    }
    let followup = TokenCopyFollowup::EnterTappedAndAttacking;
    let Some(previous) = effects.last().cloned() else {
        return Ok(false);
    };
    // "You may put a creature card from your hand onto the battlefield. If
    // that card is an enchantment card, it enters tapped and attacking."
    // (Summoner's Grimoire): a put of a card from a hand is no token
    // producer. "That card" names the card the put chooses, so it must be
    // chosen before the condition is tested. Wrapping the whole put here
    // would test the trigger's object (or the source) instead. The
    // conditional-entry-modifier follow-up chooses the card, then branches.
    if conditional_entry_previous_is_hand_card_battlefield_put(&previous) {
        return Ok(false);
    }
    let mut modified = vec![previous.clone()];
    if !try_apply_token_copy_followup(&mut modified, followup)? {
        return Ok(false);
    }
    let predicate = crate::grammar::filters::parse_condition_predicate_lexed(&predicate_tokens)?;

    effects.pop();
    effects.push(EffectAst::Conditionals(ConditionalEffectAst::Conditional {
        predicate,
        if_true: modified,
        if_false: vec![previous],
    }));
    Ok(true)
}

#[cfg(test)]
#[path = "subject_verb_followups_inline_moved_object_entry_followup_tests_3.rs"]
mod moved_object_entry_followup_tests;

struct PriorTokenCreateFollowup {
    predicate: PredicateAst,
    create: EffectAst,
    instead: bool,
}

#[cfg(test)]
#[path = "subject_verb_followups_inline_choose_for_each_player_instead_tests_4.rs"]
mod choose_for_each_player_instead_tests;

#[cfg(test)]
#[path = "subject_verb_followups_inline_numeric_result_branch_label_tests_5.rs"]
mod numeric_result_branch_label_tests;

#[cfg(test)]
#[path = "subject_verb_followups_inline_each_player_coin_face_followup_tests_6.rs"]
mod each_player_coin_face_followup_tests;

#[cfg(test)]
#[path = "subject_verb_followups_inline_revealed_same_mana_value_iterator_tests_7.rs"]
mod revealed_same_mana_value_iterator_tests;

#[cfg(test)]
#[path = "subject_verb_followups_inline_correlated_plural_sacrifice_result_tests_8.rs"]
mod correlated_plural_sacrifice_result_tests;

#[cfg(test)]
#[path = "subject_verb_followups_inline_delayed_copy_retarget_followup_tests_9.rs"]
mod delayed_copy_retarget_followup_tests;

/// "That spell has undaunted." after an exile cast permission (Durnan of
/// the Yawning Portal): a spell cast through that permission costs {1} less
/// for each opponent (CR 702.125a).
fn pre_rule_permission_spell_undaunted(
    state: &mut SentenceDispatchState<'_>,
    _sentences: &[SentenceInput],
    _sentence_idx: usize,
    tokens: &[OwnedLexToken],
) -> Result<Option<PreParseFollowupResult>, CardTextError> {
    let words = crate::lexer::parser_token_word_refs(tokens);
    if !matches!(
        words.as_slice(),
        ["that" | "the", "spell", "has", "undaunted"]
    ) {
        return Ok(None);
    }
    fn annotate(effect: &mut EffectAst) -> bool {
        if let EffectAst::SubjectVerb(SubjectVerbEffectAst {
            action:
                SubjectVerbActionAst::Grants(GrantActionAst::GrantPlayTaggedForAsLongAsExiled {
                    spell_cost_reduction_per_opponent,
                    ..
                }),
            ..
        }) = effect
        {
            *spell_cost_reduction_per_opponent = 1;
            return true;
        }
        let mut found = false;
        crate::model::visit::for_each_nested_effects_mut(effect, false, |nested| {
            for child in nested.iter_mut().rev() {
                if !found {
                    found = annotate(child);
                }
            }
        });
        found
    }
    let mut found = false;
    for effect in state.effects.iter_mut().rev() {
        if annotate(effect) {
            found = true;
            break;
        }
    }
    if !found {
        return Ok(None);
    }
    Ok(Some(PreParseFollowupResult::Handled {
        consumed_sentences: 1,
        route: Some("permission-spell-undaunted"),
    }))
}

/// "For each card exiled this way, the player who exiled it may play it for
/// as long as it remains exiled." (Vulcan Mind-Meld): one lasting play
/// permission over every card this resolution exiled, each held by the player
/// recorded as that card's exiler rather than by a single named player.
fn pre_rule_each_exiler_play_permission(
    state: &mut SentenceDispatchState<'_>,
    _sentences: &[SentenceInput],
    _sentence_idx: usize,
    tokens: &[OwnedLexToken],
) -> Result<Option<PreParseFollowupResult>, CardTextError> {
    const HEAD: [&str; 12] = [
        "for", "each", "card", "exiled", "this", "way", "the", "player", "who", "exiled", "it",
        "may",
    ];
    let tokens = crate::util::trim_edge_punctuation_tokens(tokens);
    let view = crate::lexer::TokenWordView::new(&tokens);
    let words = view.word_refs();
    if words.len() <= HEAD.len() || words[..HEAD.len()] != HEAD {
        return Ok(None);
    }
    let Some(may_idx) = view.token_start_indices().get(HEAD.len() - 1).copied() else {
        return Ok(None);
    };
    let mut permission = vec![OwnedLexToken::synthetic_word("you")];
    permission.extend_from_slice(&tokens[may_idx..]);
    let Some(EffectAst::SubjectVerb(mut grant)) =
        crate::permission_helpers::parse_cast_or_play_tagged_clause(&permission)?
    else {
        return Ok(None);
    };
    let SubjectVerbActionAst::Grants(GrantActionAst::GrantPlayTaggedForAsLongAsExiled {
        tag,
        player,
        beneficiary_is_each_exiler,
        ..
    }) = &mut grant.action
    else {
        return Ok(None);
    };
    if *player != PlayerAst::You || tag.as_str() != crate::tag::CompilerReferenceTag::It.as_str() {
        return Ok(None);
    }
    *tag = crate::tag::declared_key(ironsmith_core::SOURCE_EXILED_THIS_RESOLUTION_TAG);
    *beneficiary_is_each_exiler = true;
    crate::word_claims::claim_tokens(&tokens);
    state.effects.push(EffectAst::SubjectVerb(grant));
    Ok(Some(PreParseFollowupResult::Handled {
        consumed_sentences: 1,
        route: Some("each-exiler-play-permission"),
    }))
}

fn pre_rule_permission_spell_discount(
    state: &mut SentenceDispatchState<'_>,
    _sentences: &[SentenceInput],
    _sentence_idx: usize,
    tokens: &[OwnedLexToken],
) -> Result<Option<PreParseFollowupResult>, CardTextError> {
    use crate::grammar::{leaf, primitives};
    let Some((_, rest)) = primitives::parse_prefix(
        tokens,
        primitives::phrase(&["spells", "you", "cast", "this", "way", "cost"]),
    ) else {
        return Ok(None);
    };
    let Some(cost) = leaf::parse_leaf_fixed_mana_cost_prefix_tokens(rest) else {
        return Ok(None);
    };
    let tail = crate::util::trim_edge_punctuation_tokens(&rest[cost.consumed..]);
    if !crate::word_primitives::parse_sequence_complete(
        &crate::lexer::parser_token_word_refs(tail),
        &["less", "to", "cast"],
    ) {
        return Ok(None);
    }
    let Some(EffectAst::SubjectVerb(SubjectVerbEffectAst {
        action:
            SubjectVerbActionAst::Grants(GrantActionAst::GrantPlayTaggedUntilEndOfTurn {
                player: PlayerAst::You | PlayerAst::Implicit,
                spell_cost_reduction,
                ..
            }),
        ..
    })) = state.effects.last_mut()
    else {
        return Ok(None);
    };
    if spell_cost_reduction.is_some() {
        return Ok(None);
    }
    *spell_cost_reduction = Some(cost.cost);
    Ok(Some(PreParseFollowupResult::Handled {
        consumed_sentences: 1,
        route: Some("permission-spell-discount"),
    }))
}

fn pre_rule_permission_payment_followup(
    state: &mut SentenceDispatchState<'_>,
    _sentences: &[SentenceInput],
    _sentence_idx: usize,
    tokens: &[OwnedLexToken],
) -> Result<Option<PreParseFollowupResult>, CardTextError> {
    let words = crate::lexer::parser_token_word_refs(tokens);
    let tail = words.strip_prefix(&["if", "you", "cast", "a", "spell", "this", "way"])
        .unwrap_or(&words);
    let life = matches!(
        tail,
        [
            "pay",
            "life",
            "equal",
            "to",
            "its",
            "mana",
            "value",
            "rather",
            "than",
            "pay" | "paying",
            "its",
            "mana",
            "cost"
        ] | [
            "pay",
            "life",
            "equal",
            "to",
            "that",
            "spells",
            "mana",
            "value",
            "rather",
            "than",
            "pay" | "paying",
            "its",
            "mana",
            "cost"
        ]
    );
    let mode = match tail {
        ["mana", "of", "any", "type", "can", "be", "spent", "to", "cast", rest @ ..]
            if matches!(rest, ["a", "spell", "this", "way"] | ["spells", "this", "way"]
                | ["them", "this", "way"] | ["that", "spell", "this", "way"] | ["it"]) =>
                Some(ironsmith_core::value_model::ManaSpendMode::AnyType),

        [
            "you",
            "may",
            "spend",
            "mana",
            "as",
            "though",
            "it",
            "were",
            "mana",
            "of",
            "any",
            "type",
            "to",
            "cast",
            "it",
        ] => Some(ironsmith_core::value_model::ManaSpendMode::AnyType),
        [
            "you",
            "may",
            "spend",
            "mana",
            "as",
            "though",
            "it",
            "were",
            "mana",
            "of",
            "any",
            "color",
            "to",
            "cast",
            "it",
        ] => Some(ironsmith_core::value_model::ManaSpendMode::AnyColor),
        _ => None,
    };
    if !life && mode.is_none() {
        return Ok(None);
    }
    // "mana of any type can be spent to cast it": the passive voice.
    let mode = mode.map(|mode| (mode, tail.first() == Some(&"mana")));
    fn annotate(
        effect: &mut EffectAst,
        life: bool,
        mode: Option<(ironsmith_core::value_model::ManaSpendMode, bool)>,
        rider: &mut Option<EffectAst>,
    ) -> bool {
        if life {
            let price = crate::permission_helpers::effect_cast_prices::mana_value_life_price();
            return crate::permission_helpers::effect_cast_prices::attach_price(effect, &price)
                == 1;
        }
        if let EffectAst::SubjectVerb(SubjectVerbEffectAst {
            action: SubjectVerbActionAst::Grants(grant),
            ..
        }) = effect
        {
            let parts = match grant {
                GrantActionAst::GrantPlayTaggedUntilEndOfTurn {
                    allow_any_color_for_cast,
                    surface,
                    ..
                } => Some((allow_any_color_for_cast, surface)),
                GrantActionAst::GrantPlayTaggedForAsLongAsExiled {
                    allow_any_color_for_cast,
                    surface,
                    ..
                }
                | GrantActionAst::GrantPlayTaggedUntilYourNextTurn {
                    allow_any_color_for_cast,
                    surface,
                    ..
                }
                | GrantActionAst::GrantPlayTaggedForAsLongAsYouControlSource {
                    allow_any_color_for_cast,
                    surface,
                    ..
                } => Some((allow_any_color_for_cast, surface)),
                _ => None,
            };
            if let Some((spending, surface)) = parts {
                if let Some((mode, passive)) = mode {
                    *spending = mode;
                    let surface = surface.get_or_insert_with(Default::default);
                    surface.mana_spend_followup = true;
                    surface.mana_spend_passive = passive;
                }
                return true;
            }
        }
        let mut found = false;
        crate::model::visit::for_each_nested_effects_mut(effect, false, |nested| {
            for child in nested.iter_mut().rev() {
                if !found {
                    found = annotate(child, life, mode, rider);
                }
            }
        });
        found
    }
    let mut rider = None;
    let Some(last) = state.effects.last_mut() else {
        return Ok(None);
    };
    if !annotate(last, life, mode, &mut rider) {
        return Ok(None);
    }
    if let Some(rider) = rider {
        state.effects.push(rider);
    }
    // The follow-up sentence was matched word for word.
    crate::word_claims::claim_words(&words);
    Ok(Some(PreParseFollowupResult::Handled {
        consumed_sentences: 1,
        route: Some("permission-payment-followup"),
    }))
}

// A repeated sacrifice procedure keeps its result-dependent consequence,
// replacing only the kind of permanent selected by the sacrifice action.
fn pre_rule_repeat_sacrifice_for_types(
    state: &mut SentenceDispatchState<'_>,
    _sentences: &[SentenceInput],
    _sentence_idx: usize,
    tokens: &[OwnedLexToken],
) -> Result<Option<PreParseFollowupResult>, CardTextError> {
    let words = crate::lexer::parser_token_word_refs(tokens);
    let words = words.strip_prefix(&["then"]).unwrap_or(&words);
    let Some(tail) = words.strip_prefix(&["repeat", "this", "process", "for"]) else {
        return Ok(None);
    };
    let mut types = Vec::new();
    for word in tail {
        if matches!(*word, "a" | "an" | "and") {
            continue;
        }
        let Some(kind) = crate::util::parse_card_type(word) else {
            return Ok(None);
        };
        types.push(kind);
    }
    if types.is_empty() || state.effects.is_empty() {
        return Ok(None);
    }
    fn replace_sacrifice(effects: &mut [EffectAst], kind: crate::types::CardType) -> usize {
        let mut replaced = 0;
        for effect in effects {
            if let EffectAst::SubjectVerb(subject) = effect
                && let SubjectVerbActionAst::ZoneMoves(ZoneMoveActionAst::Sacrifice {
                    filter,
                    target: None,
                    ..
                }) = &mut subject.action
                && filter.card_types.len() == 1
            {
                filter.card_types = vec![kind];
                if matches!(
                    subject.subject.player,
                    PlayerAst::Target | PlayerAst::TargetOpponent
                ) {
                    subject.subject.player = PlayerAst::That;
                }
                replaced += 1;
            }
            crate::model::visit::for_each_nested_effects_mut(effect, false, |nested| {
                replaced += replace_sacrifice(nested, kind);
            });
        }
        replaced
    }
    let mut repetitions = Vec::new();
    for kind in types {
        let mut process = state.effects.clone();
        if replace_sacrifice(&mut process, kind) != 1 {
            return Ok(None);
        }
        repetitions.extend(process);
    }
    state.effects.extend(repetitions);
    // "[then] repeat this process for" and the type list matched exactly.
    crate::word_claims::claim_tokens(tokens);
    Ok(Some(PreParseFollowupResult::Handled {
        consumed_sentences: 1,
        route: Some("repeat-sacrifice-for-types"),
    }))
}

/// "[If <condition>,] excess damage is dealt to that creature's controller
/// instead." modifies the damage instruction the previous sentence ended with.
fn pre_rule_excess_damage_to_controller(
    state: &mut SentenceDispatchState<'_>,
    _sentences: &[SentenceInput],
    _sentence_idx: usize,
    tokens: &[OwnedLexToken],
) -> Result<Option<PreParseFollowupResult>, CardTextError> {
    const TAIL: &[&str] = &[
        "excess",
        "damage",
        "is",
        "dealt",
        "to",
        "that",
        "creatures",
        "controller",
        "instead",
    ];
    let tokens = crate::util::trim_edge_punctuation_tokens(tokens);
    let words = crate::lexer::parser_token_word_refs(tokens);
    fn is_damage_instruction(effect: Option<&EffectAst>) -> bool {
        matches!(
            effect,
            Some(EffectAst::SubjectVerb(SubjectVerbEffectAst {
                action: SubjectVerbActionAst::Damage(
                    DamageActionAst::DealDamage { .. }
                        | DamageActionAst::DealDamageEqualToPower { .. }
                ),
                ..
            }))
        )
    }
    // A damage instruction inside a reflexive "When you do, ..." body is
    // the one a continuation sentence modifies (Megatron, Destructive Force).
    let effects: &mut Vec<EffectAst> = if !is_damage_instruction(state.effects.last())
        && state
            .effects
            .last_mut()
            .and_then(super::trailing_reflexive_body_mut)
            .is_some_and(|body| is_damage_instruction(body.last()))
    {
        state
            .effects
            .last_mut()
            .and_then(super::trailing_reflexive_body_mut)
            .expect("checked above")
    } else {
        &mut *state.effects
    };
    let damage_by_object = matches!(
        effects.last(),
        Some(EffectAst::SubjectVerb(SubjectVerbEffectAst {
            action: SubjectVerbActionAst::Damage(DamageActionAst::DealDamageEqualToPower { .. }),
            ..
        }))
    );
    let modifies_damage = damage_by_object
        || matches!(
            effects.last(),
            Some(EffectAst::SubjectVerb(SubjectVerbEffectAst {
                action: SubjectVerbActionAst::Damage(DamageActionAst::DealDamage { .. }),
                ..
            }))
        );
    if !modifies_damage {
        return Ok(None);
    }
    // "If excess damage would be dealt to that creature this way, instead
    // that damage is dealt to that creature's controller and you convert
    // Megatron." (Megatron, Destructive Force): the same CR 120.4a redirect,
    // with a rider performed as part of the replacement. The redirected
    // damage is the only player damage the instruction can deal, so the
    // rider is gated on the instruction having dealt damage to a player.
    const REPLACEMENT_HEAD: &[&str] = &[
        "if", "excess", "damage", "would", "be", "dealt", "to", "that", "creature", "this", "way",
    ];
    const REPLACEMENT_BODY: &[&str] = &[
        "instead", "that", "damage", "is", "dealt", "to", "that", "creatures", "controller",
    ];
    if let Some(comma) = tokens.iter().position(|token| token.is_comma())
        && crate::lexer::parser_token_word_refs(&tokens[..comma]).as_slice() == REPLACEMENT_HEAD
    {
        let body_tokens = &tokens[comma + 1..];
        let body_words = crate::lexer::parser_token_word_refs(body_tokens);
        if !body_words.starts_with(REPLACEMENT_BODY) {
            return Ok(None);
        }
        let rider_words = &body_words[REPLACEMENT_BODY.len()..];
        let rider = match rider_words {
            [] => Vec::new(),
            ["and", ..] => {
                let rider_start = body_tokens
                    .iter()
                    .enumerate()
                    .filter(|(_, token)| token.as_word().is_some())
                    .nth(REPLACEMENT_BODY.len() + 1)
                    .map(|(idx, _)| idx)
                    .ok_or_else(|| {
                        CardTextError::ParseError(
                            "excess damage replacement rider is empty".to_string(),
                        )
                    })?;
                let rider = parse_effect_chain(&body_tokens[rider_start..])?;
                if rider.is_empty() {
                    return Ok(None);
                }
                rider
            }
            _ => return Ok(None),
        };
        // The replacement head and body ("and" opening a rider read above).
        crate::word_claims::claim_tokens(&tokens[..comma]);
        let body_end = (REPLACEMENT_BODY.len() + usize::from(!rider.is_empty())).min(body_words.len());
        crate::word_claims::claim_words(&body_words[..body_end]);
        let damage = effects.pop().expect("checked above");
        effects.push(EffectAst::Sequence {
            effects: vec![
                damage,
                EffectAst::SubjectVerb(SubjectVerbEffectAst {
                    subject: SubjectVerbSubjectAst {
                        role: SubjectVerbRoleAst::Actor,
                        player: PlayerAst::Implicit,
                    },
                    action: SubjectVerbActionAst::Damage(
                        DamageActionAst::ExcessDamageToController { condition: None },
                    ),
                }),
            ],
        });
        if !rider.is_empty() {
            effects.push(EffectAst::Conditionals(ConditionalEffectAst::IfResult {
                    predicate: IfResultPredicate::ExcessDamageRedirected,
                    effects: rider,
                }));
        }
        return Ok(Some(PreParseFollowupResult::Handled {
            consumed_sentences: 1,
            route: Some("excess-damage-to-controller"),
        }));
    }
    let condition = if words.as_slice() == TAIL {
        crate::word_claims::claim_words(&words);
        None
    } else if words.first() == Some(&"if")
        && words.ends_with(TAIL)
        && let Some(comma) = tokens.iter().position(|token| token.is_comma())
        && crate::lexer::parser_token_word_refs(&tokens[comma + 1..]).as_slice() == TAIL
    {
        // "If the creature you control has trample": the object dealing the
        // damage, which is the damage source while the damage is dealt.
        let condition_tokens = &tokens[1..comma];
        let condition_words = crate::lexer::parser_token_word_refs(condition_tokens);
        let has_idx = condition_words.iter().position(|word| *word == "has");
        let condition = match (condition_words.first(), has_idx) {
            (Some(&"the"), Some(has_idx)) if damage_by_object && has_idx > 1 => {
                let mut filter_tokens = condition_tokens[1..has_idx].to_vec();
                filter_tokens.extend(crate::lexer::synthetic_phrase_tokens("with"));
                filter_tokens.extend_from_slice(&condition_tokens[has_idx + 1..]);
                let filter =
                    crate::object_filters::parse_object_filter_lexed(&filter_tokens, false)?;
                if filter.static_abilities.is_empty() {
                    return Ok(None);
                }
                // "the <object> has <ability>": the article and verb that
                // frame the object filter.
                crate::word_claims::claim_words(&condition_words[..1]);
                crate::word_claims::claim_words(&condition_words[has_idx..=has_idx]);
                Some(PredicateAst::Source(SourcePredicateAst::SourceMatches(
                    filter,
                )))
            }
            (Some(&"the"), _) => return Ok(None),
            _ => Some(crate::grammar::filters::parse_condition_predicate_lexed(
                condition_tokens,
            )?),
        };
        // "if" and the redirect tail this shape matched.
        crate::word_claims::claim_tokens(&tokens[..1]);
        crate::word_claims::claim_tokens(&tokens[comma + 1..]);
        condition
    } else {
        return Ok(None);
    };
    // The rider belongs to the damage instruction itself, so both lower
    // together as one sequence.
    let damage = effects.pop().expect("checked above");
    effects.push(EffectAst::Sequence {
        effects: vec![
            damage,
            EffectAst::SubjectVerb(SubjectVerbEffectAst {
                subject: SubjectVerbSubjectAst {
                    role: SubjectVerbRoleAst::Actor,
                    player: PlayerAst::Implicit,
                },
                action: SubjectVerbActionAst::Damage(DamageActionAst::ExcessDamageToController {
                    condition,
                }),
            }),
        ],
    });
    Ok(Some(PreParseFollowupResult::Handled {
        consumed_sentences: 1,
        route: Some("excess-damage-to-controller"),
    }))
}

/// "[Until end of turn,] damage that would reduce your life total to less
/// than 1 reduces it to 1 instead." (Angel's Grace)
fn pre_rule_damage_life_floor(
    state: &mut SentenceDispatchState<'_>,
    _sentences: &[SentenceInput],
    _sentence_idx: usize,
    tokens: &[OwnedLexToken],
) -> Result<Option<PreParseFollowupResult>, CardTextError> {
    const CLAUSE: &[&str] = &[
        "damage", "that", "would", "reduce", "your", "life", "total", "to", "less", "than", "1",
        "reduces", "it", "to", "1", "instead",
    ];
    let words = crate::lexer::parser_token_word_refs(tokens);
    let (duration, duration_surface) = if words.as_slice() == CLAUSE {
        (
            crate::effect::Until::Forever,
            crate::effect::RestrictionDurationSurface::Default,
        )
    } else if words.starts_with(&["until", "end", "of", "turn"]) && words[4..] == *CLAUSE {
        (
            crate::effect::Until::EndOfTurn,
            crate::effect::RestrictionDurationSurface::LeadingUntilEndOfTurn,
        )
    } else {
        return Ok(None);
    };
    // The sentence is this exact shape, duration included.
    crate::word_claims::claim_words(&words);
    state
        .effects
        .push(EffectAst::subject_verb_cant_starting_with_duration_surface(
            crate::effect::Restriction::damage_reduce_life_below_one(PlayerFilter::You),
            duration,
            crate::effect::RestrictionStart::Immediate,
            duration_surface,
            None,
        ));
    Ok(Some(PreParseFollowupResult::Handled {
        consumed_sentences: 1,
        route: Some("damage-life-floor"),
    }))
}

fn pre_rule_text_change_destination_exclusion(
    state: &mut SentenceDispatchState<'_>,
    _sentences: &[SentenceInput],
    _sentence_idx: usize,
    sentence_tokens: &[OwnedLexToken],
) -> Result<Option<PreParseFollowupResult>, CardTextError> {
    let words = crate::lexer::parser_token_word_refs(sentence_tokens);
    let ["the", "new", "creature", "type", "cant", "be", excluded] = words.as_slice() else { return Ok(None); };
    let subtype = crate::util::parse_subtype_flexible(excluded).filter(|subtype| subtype.is_creature_type())
        .ok_or_else(|| CardTextError::ParseError("text-change exclusion requires a creature type".into()))?;
    let Some(EffectAst::SubjectVerb(SubjectVerbEffectAst {
        action: SubjectVerbActionAst::Characteristics(CharacteristicActionAst::ChangeText {
            selection: ironsmith_core::TextChangeSelection::Creature { excluded_new }, ..
        }), ..
    })) = state.effects.last_mut() else {
        return Err(CardTextError::ParseError("text-change destination exclusion has no matching preceding choice".into()));
    };
    if !excluded_new.contains(&subtype) { excluded_new.push(subtype); }
    crate::word_claims::claim_words(&words);
    *state.carried_context = None;
    Ok(Some(PreParseFollowupResult::Handled { consumed_sentences: 1, route: Some("typed-text-change-destination-exclusion") }))
}

/// "When this ability resolves for the third time this turn, <effects>"
/// (Gimli, Mournful Avenger): a reflexive trigger keyed on the resolving
/// ability's own resolution count rather than on an action's result. The
/// state gate is checked as the ability resolves; the follow-up's targets are
/// chosen when the reflexive ability is put on the stack (CR 603.12).
pub(super) fn pre_rule_ability_resolution_ordinal_reflexive(
    state: &mut SentenceDispatchState<'_>,
    _sentences: &[SentenceInput],
    _sentence_idx: usize,
    sentence_tokens: &[OwnedLexToken],
) -> Result<Option<PreParseFollowupResult>, CardTextError> {
    let tokens = crate::util::trim_edge_punctuation_tokens(sentence_tokens);
    let Some(comma) = tokens.iter().position(|token| token.is_comma()) else {
        return Ok(None);
    };
    let head = crate::lexer::token_word_refs(&tokens[..comma]);
    let ["when", "this", "ability", "resolves", "for", "the", ordinal, "time", "this", "turn"] =
        head.as_slice()
    else {
        return Ok(None);
    };
    if state.effects.is_empty() {
        return Ok(None);
    }
    let span = tokens[0].span;
    let predicate_tokens = [
        "this", "is", "the", *ordinal, "time", "this", "ability", "has", "resolved", "this",
        "turn",
    ]
    .iter()
    .map(|word| OwnedLexToken::word(*word, span))
    .collect::<Vec<_>>();
    let Ok(predicate) =
        crate::grammar::structure::parse_predicate_with_grammar_entrypoint_lexed(&predicate_tokens)
    else {
        return Ok(None);
    };
    if !matches!(
        predicate,
        PredicateAst::TurnEvents(
            crate::cards::builders::TurnEventPredicateAst::ThisAbilityResolvedThisTurnExactly(_)
        )
    ) {
        return Ok(None);
    }
    let body = crate::lexer::trim_lexed_commas(&tokens[comma + 1..]);
    let effects = crate::effect_sentences::parse_effect_sentences_lexed(body)?;
    if effects.is_empty() {
        return Err(CardTextError::ParseError(
            "resolution-count reflexive trigger has no effect".into(),
        ));
    }
    // The authored head was read into the synthetic resolution-count
    // predicate above, whose tokens carry no authored spans.
    crate::word_claims::claim_tokens(&tokens[..comma]);
    state.effects.push(EffectAst::Conditionals(ConditionalEffectAst::Conditional {
        predicate,
        if_true: Vec::new(),
        if_false: Vec::new(),
    }));
    state.effects.push(EffectAst::Conditionals(ConditionalEffectAst::WhenResult {
        predicate: IfResultPredicate::ConditionMatched,
        effects,
    }));
    *state.carried_context = None;
    Ok(Some(PreParseFollowupResult::Handled {
        consumed_sentences: 1,
        route: Some("ability-resolution-ordinal-reflexive"),
    }))
}

const PRE_PARSE_SUBJECT_VERB_FOLLOWUP_RULES: &[SubjectVerbFollowupRuleDef] = &[
    pre_followup_rule!(
        "ability-resolution-ordinal-reflexive",
        &["when"],
        pre_rule_ability_resolution_ordinal_reflexive
    ),
    pre_followup_rule!(
        "damage-amount-replacement",
        &[],
        pre_rule_damage_amount_replacement
    ),
    pre_followup_rule!(
        "whenever-card-drawn-this-way-reflexive",
        &["whenever"],
        pre_rule_whenever_card_drawn_this_way_followup
    ),
    pre_followup_rule!(
        "damage-recipient-choice-instead",
        &["that"],
        pre_rule_damage_recipient_choice_instead
    ),
    pre_followup_rule!("typed-text-change-destination-exclusion", &["the"], pre_rule_text_change_destination_exclusion),
    pre_followup_rule!(
        "damage-life-floor",
        &["until", "damage"],
        pre_rule_damage_life_floor
    ),
    pre_followup_rule!(
        "excess-damage-to-controller",
        &["excess", "if"],
        pre_rule_excess_damage_to_controller
    ),
    pre_followup_rule!(
        "repeat-sacrifice-for-types",
        &["then", "repeat"],
        pre_rule_repeat_sacrifice_for_types
    ),
    pre_followup_rule!(
        "permission-payment-followup",
        // "If you cast a spell this way, mana of any type can be spent to
        // cast it." reaches dispatch normalized to "mana of any type can be
        // spent to cast spells this way" (Bloodsoaked Insight).
        &["if", "mana"],
        pre_rule_permission_payment_followup
    ),
    pre_followup_rule!(
        "permission-spell-discount",
        &["spells"],
        pre_rule_permission_spell_discount
    ),
    pre_followup_rule!(
        "each-exiler-play-permission",
        &["for"],
        pre_rule_each_exiler_play_permission
    ),
    pre_followup_rule!(
        "permission-spell-undaunted",
        &["that", "the"],
        pre_rule_permission_spell_undaunted
    ),
    pre_followup_rule!(
        "prepare-each-player-coin-face-followup",
        &["each"],
        pre_rule_each_player_coin_face_followup
    ),
    pre_followup_rule!(
        "note-activation-mana-type",
        &["note"],
        pre_rule_note_activation_mana_type
    ),
    pre_followup_rule!(
        "choose-number-at-random",
        &["choose"],
        pre_rule_choose_number_at_random
    ),
    pre_followup_rule!(
        "next-adapt-ignores-counters",
        &["the"],
        pre_rule_next_adapt_ignores_counters
    ),
    pre_followup_rule!(
        "resolves-despite-illegal-targets",
        &["this"],
        pre_rule_resolves_despite_illegal_targets
    ),
    pre_followup_rule!(
        "optional-source-exile-and-collect-evidence",
        &["you"],
        pre_rule_optional_source_exile_and_collect_evidence
    ),
    pre_followup_rule!(
        "search-exiled-cards-owner",
        &["then", "search"],
        pre_rule_search_exiled_cards_owner
    ),
    pre_followup_rule!(
        "source-until-exile-return-enters",
        &["when", "whenever"],
        pre_rule_source_until_exile_return_enters
    ),
    pre_followup_rule!(
        "prepare-returned-permanent-enters-followup",
        &["when"],
        pre_rule_returned_permanent_enters
    ),
    pre_followup_rule!(
        "library-shuffle",
        &["if", "then", "that"],
        pre_rule_library_shuffle_followups
    ),
    pre_followup_rule!(
        "still-lands",
        &["theyre", "they", "its", "it"],
        pre_rule_still_lands_followup
    ),
    pre_followup_rule!(
        "extremum-choice",
        &["if"],
        pre_rule_extremum_choice_followup
    ),
    pre_followup_rule!(
        "cant-be-regenerated",
        &[
            "it",
            "the",
            "that",
            "they",
            "those",
            "creature",
            "creatures",
            "a",
            "artifacts",
            "permanents",
        ],
        pre_rule_cant_be_regenerated_followup
    ),
    pre_followup_rule!(
        "damage-cant-be-prevented",
        &["the"],
        pre_rule_damage_cant_be_prevented_followup
    ),
    pre_followup_rule!(
        "copy-and-cast",
        &["copy", "that", "you", "the", "it"],
        pre_rule_copy_and_cast_followups
    ),
    pre_followup_rule!(
        "draw-count-demonstrative-gain",
        &["that", "those", "each", "all"],
        pre_rule_draw_count_demonstrative_gain_followup
    ),
    pre_followup_rule!("token-followups", &[], pre_rule_token_followups),
    pre_followup_rule!(
        "moved-object-entry-followup",
        &["it"],
        pre_rule_moved_object_entry_followup
    ),
    pre_followup_rule!("exile-this-way", &["if"], pre_rule_exile_this_way_followup),
    pre_followup_rule!(
        "source-exiled-return-if-sacrificed",
        &["if"],
        pre_rule_return_source_exiled_cards_if_source_sacrificed
    ),
    pre_followup_rule!(
        "declined-tagged-battlefield-move",
        &["if"],
        pre_rule_declined_tagged_battlefield_move_followup
    ),
    pre_followup_rule!(
        "milled-this-way",
        &["when"],
        pre_rule_when_milled_this_way_followup
    ),
    pre_followup_rule!("if-no-one-does", &["if"], pre_rule_if_no_one_does_followup),
    pre_followup_rule!("if-you-win", &["if"], pre_rule_if_you_win_followup),
    pre_followup_rule!(
        "tap-as-it-phases-in",
        &["tap"],
        pre_rule_tap_as_it_phases_in_followup
    ),
    pre_followup_rule!(
        "phase-in-while-source-tapped",
        &["it"],
        pre_rule_phase_in_while_source_tapped_followup
    ),
    pre_followup_rule!(
        "after-second-main-additional-phases",
        &["after"],
        pre_rule_after_second_main_additional_phases_followup
    ),
    pre_followup_rule!(
        "after-first-combat-additional-combat",
        &["after"],
        pre_rule_after_first_combat_additional_combat_followup
    ),
    pre_followup_rule!(
        "additional-combat-after-this-phase-that-combat",
        &["there", "theres", "there's"],
        pre_rule_additional_combat_after_this_phase_that_combat_followup
    ),
    pre_followup_rule!(
        "animation-base-pt-self-replacement",
        &["if"],
        pre_rule_animation_base_pt_replacement
    ),
    pre_followup_rule!(
        "conditional-optional-result",
        &["if", "when"],
        pre_rule_conditional_optional_result_followup
    ),
    pre_followup_rule!(
        "choose-for-each-player-instead",
        &["if"],
        pre_rule_choose_for_each_player_instead
    ),
    pre_followup_rule!(
        "future-zone-replacement",
        &["if"],
        pre_rule_future_zone_replacement_followup
    ),
    pre_followup_rule!(
        "skip-tapped-source-turn-replacement",
        &["if"],
        pre_rule_skip_tapped_source_turn_replacement
    ),
    pre_followup_rule!(
        "damage-this-way-player-followup",
        &["if", "players"],
        pre_rule_damage_this_way_player_followup
    ),
    pre_followup_rule!(
        "tap-damage-this-way",
        &["tap"],
        pre_rule_tap_damage_this_way_followup
    ),
    pre_followup_rule!(
        "destroy-those-creatures",
        &["destroy", "then"],
        pre_rule_destroy_those_creatures_followup
    ),
    pre_followup_rule!(
        "do-the-same-for-keywords",
        &["do", "the"],
        pre_rule_do_the_same_for_keywords_followup
    ),
    pre_followup_rule!(
        "speed-floor-followup",
        &["this"],
        pre_rule_speed_floor_followup
    ),
    pre_followup_rule!(
        "spend-symbol-for-copied-abilities",
        &["you"],
        pre_rule_spend_symbol_for_copied_abilities_followup
    ),
    pre_followup_rule!(
        "conditional-entry-modifier",
        &["if"],
        pre_rule_conditional_entry_modifier_followup
    ),
    pre_followup_rule!("elliptical-condition-fallback", &["if"], pre_rule_elliptical_condition_fallback),
    pre_followup_rule!("otherwise", &["otherwise"], pre_rule_otherwise_followup),
    pre_followup_rule!("x-maximum-followup", &["x"], pre_rule_x_maximum_followup),
];

/// "Surveil 1. If you put a noncreature, nonland card into your graveyard
/// this way, put that card into your hand." (Chandra, Chill of Compliance;
/// Enlightened Confidant): the condition and "that card" read the cards the
/// surveil put into the graveyard, so that result set gets an explicit name
/// instead of leaving `it` with no antecedent (or falling back to the source).
fn post_rule_surveil_graveyard_result_followup(
    state: &mut SentenceDispatchState<'_>,
    _sentences: &[SentenceInput],
    _sentence_idx: usize,
    sentence_tokens: &[OwnedLexToken],
    _sentence_effects: &mut Vec<EffectAst>,
) -> Result<Option<PostParseFollowupResult>, CardTextError> {
    let words = crate::lexer::parser_token_word_refs(sentence_tokens);
    if words.first() != Some(&"if")
        || !crate::word_primitives::sequence_occurs(
            &words,
            &["into", "your", "graveyard", "this", "way"],
        )
    {
        return Ok(None);
    }
    fn is_surveil(effect: &EffectAst) -> bool {
        match effect {
            EffectAst::SubjectVerb(crate::cards::builders::SubjectVerbEffectAst {
                action:
                    crate::cards::builders::SubjectVerbActionAst::KeywordActions(
                        crate::cards::builders::KeywordActionAst::Surveil { .. },
                    ),
                ..
            }) => true,
            EffectAst::SourceSentence { effects, .. } | EffectAst::Sequence { effects }
                if effects.len() == 1 =>
            {
                is_surveil(&effects[0])
            }
            _ => false,
        }
    }
    let Some(last) = state.effects.last_mut() else {
        return Ok(None);
    };
    if !is_surveil(last) {
        return Ok(None);
    }
    let tag = crate::util::helper_tag_for_tokens(sentence_tokens, "surveilled_this_way");
    let surveil = std::mem::replace(last, EffectAst::Sequence { effects: Vec::new() });
    *last = EffectAst::TagAffected {
        effect: Box::new(surveil),
        tag: crate::tag::TagRef::of(tag),
    };
    Ok(Some(PostParseFollowupResult::Annotated))
}

const POST_PARSE_SUBJECT_VERB_FOLLOWUP_RULES: &[SubjectVerbPostParseRuleDef] = &[
    post_followup_rule!(
        "surveil-graveyard-result-followup",
        &["if"],
        post_rule_surveil_graveyard_result_followup
    ),
    post_followup_rule!(
        "numeric-result-branch-label",
        &[],
        post_rule_numeric_result_branch_label
    ),
    post_followup_rule!(
        "token-copy-and-extra-turn",
        &[],
        post_rule_token_copy_and_extra_turn
    ),
    post_followup_rule!(
        "future-zone-and-self-replacement",
        &[],
        post_rule_future_zone_and_self_replacement
    ),
    post_followup_rule!(
        "each-player-coin-face-followup",
        &["each"],
        post_rule_each_player_coin_face_followup
    ),
    post_followup_rule!(
        "typed-sacrificed-result-iterator",
        &["for"],
        post_rule_typed_sacrificed_result_iterator
    ),
    post_followup_rule!(
        "revealed-same-mana-value-as-another-iterator",
        &["for"],
        post_rule_revealed_same_mana_value_as_another_iterator
    ),
    post_followup_rule!(
        "correlated-plural-sacrifice-result",
        &["those"],
        post_rule_correlated_plural_sacrifice_result
    ),
    post_followup_rule!(
        "hand-reveal-choice-discard-followup",
        &["that", "the"],
        post_rule_hand_reveal_choice_discard_followup
    ),
    post_followup_rule!(
        "prior-exiled-card-reference",
        &[],
        post_rule_prior_exiled_card_reference
    ),
    post_followup_rule!(
        "consult-remainder-reference",
        &["put", "shuffle", "that", "then"],
        post_rule_consult_remainder_reference
    ),
    post_followup_rule!(
        "source-until-exile-return-enters",
        &["when", "whenever"],
        post_rule_source_until_exile_return_enters
    ),
    post_followup_rule!(
        "returned-permanent-enters",
        &["when"],
        post_rule_returned_permanent_enters
    ),
    post_followup_rule!(
        "targeted-object-delayed-leave",
        &["when", "whenever"],
        post_rule_targeted_object_delayed_leave
    ),
    post_followup_rule!(
        "reflexive-object-followup",
        &[],
        post_rule_reflexive_object_followup
    ),
    post_followup_rule!(
        "delayed-return-condition-followup",
        &["if"],
        post_rule_delayed_return_condition_followup
    ),
    post_followup_rule!(
        "iterated-result-followup",
        &["if", "when"],
        post_rule_iterated_result_followup
    ),
    post_followup_rule!(
        "delayed-trigger-result-followup",
        &["if", "when", "it", "untap"],
        post_rule_delayed_trigger_result_followup
    ),
    post_followup_rule!(
        "delayed-trigger-copy-retarget-followup",
        &["you"],
        post_rule_delayed_trigger_copy_retarget_followup
    ),
    post_followup_rule!(
        "optional-copy-retarget-followup",
        &["the"],
        post_rule_optional_copy_retarget_followup
    ),
    post_followup_rule!(
        "self-replacement-common-suffix",
        &[],
        post_rule_self_replacement_common_suffix
    ),
];

#[cfg(test)]
#[path = "subject_verb_followups_inline_retained_land_followup_tests_10.rs"]
mod retained_land_followup_tests;

#[cfg(test)]
#[path = "subject_verb_followups_inline_copy_cast_followup_tests_11.rs"]
mod copy_cast_followup_tests;

#[cfg(test)]
#[path = "subject_verb_followups_inline_revealed_hand_actor_tests_12.rs"]
mod revealed_hand_actor_tests;

#[cfg(test)]
#[path = "subject_verb_followups_inline_declined_move_followup_tests_13.rs"]
mod declined_move_followup_tests;

#[cfg(test)]
#[path = "subject_verb_followups_inline_damage_self_replacement_followup_tests_14.rs"]
mod damage_self_replacement_followup_tests;

#[cfg(test)]
#[path = "subject_verb_followups_inline_counter_self_replacement_followup_tests_15.rs"]
mod counter_self_replacement_followup_tests;

#[cfg(test)]
#[path = "subject_verb_followups_inline_prior_token_copy_self_replacement_tests_16.rs"]
mod prior_token_copy_self_replacement_tests;

#[cfg(test)]
#[path = "subject_verb_followups_inline_targeted_delayed_leave_followup_tests_17.rs"]
mod targeted_delayed_leave_followup_tests;

#[cfg(test)]
#[path = "subject_verb_followups_inline_returned_permanent_enters_followup_tests_18.rs"]
mod returned_permanent_enters_followup_tests;

#[cfg(test)]
#[path = "subject_verb_followups_inline_conditional_target_self_replacement_followup_tests_19.rs"]
mod conditional_target_self_replacement_followup_tests;

#[cfg(test)]
#[path = "subject_verb_followups_inline_definite_damage_recipient_tests_21.rs"]
mod definite_damage_recipient_tests;
#[cfg(test)]
#[path = "subject_verb_followups_inline_targeted_search_self_replacement_followup_tests_20.rs"]
mod targeted_search_self_replacement_followup_tests;

#[path = "subject_verb_followups/subject_verb_followups_reference.rs"]
mod subject_verb_followups_reference_programs;
pub(super) use subject_verb_followups_reference_programs::transport_copy_retarget_into_trailing_optional_copy;
use subject_verb_followups_reference_programs::{
    append_copy_retarget_to_trailing_optional_copy,
    append_moved_object_entry_followup_to_optional_move,
    bind_nested_self_replacement_condition_to_previous_target,
    bind_self_replacement_condition_to_previous_target, bind_targeted_leaves_filter,
    bind_that_player_subjects, bind_that_player_subjects_in_effects, carried_player_from_effect,
    effect_has_that_player_subject, effects_are_copy_retarget_followup,
    effects_are_one_copy_retarget_followup, effects_copy_a_stack_object,
    last_remove_abilities_all_filter, post_rule_consult_remainder_reference,
    post_rule_each_player_coin_face_followup, post_rule_optional_copy_retarget_followup,
    pre_rule_declined_tagged_battlefield_move_followup, pre_rule_each_player_coin_face_followup,
    pre_rule_moved_object_entry_followup, rebind_source_match_to_target, tag_latest_prior_exile,
    tagged_may_battlefield_move, tagged_object_reference, target_is_explicitly_a_land,
};
#[path = "subject_verb_followups/subject_verb_followups_trigger.rs"]
mod subject_verb_followups_trigger_programs;
pub(super) use subject_verb_followups_trigger_programs::transport_copy_retarget_into_trailing_delayed_trigger;
use subject_verb_followups_trigger_programs::{
    append_copy_retarget_to_trailing_delayed_trigger,
    bind_demonstrative_land_match_to_triggering_object,
    post_rule_delayed_return_condition_followup, post_rule_delayed_trigger_copy_retarget_followup,
    post_rule_delayed_trigger_result_followup, post_rule_iterated_result_followup,
    post_rule_reflexive_object_followup, post_rule_targeted_object_delayed_leave,
    replace_event_amount_with_value, trailing_delayed_trigger_effects_mut,
};
#[path = "subject_verb_followups/subject_verb_followups_object_action.rs"]
mod subject_verb_followups_object_action_programs;
use subject_verb_followups_object_action_programs::{
    parse_create_more_of_prior_tokens, post_rule_token_copy_and_extra_turn,
    pre_rule_token_followups, trailing_optional_copy_effects_mut,
};
#[path = "subject_verb_followups/subject_verb_followups_zone.rs"]
mod subject_verb_followups_zone_programs;
use subject_verb_followups_zone_programs::{
    is_explicit_return_to_battlefield, is_singular_explicit_return_to_battlefield,
    post_rule_returned_permanent_enters, pre_rule_returned_permanent_enters,
    post_rule_source_until_exile_return_enters, pre_rule_source_until_exile_return_enters,
};
#[path = "subject_verb_followups/subject_verb_followups_library.rs"]
mod subject_verb_followups_library_programs;
use subject_verb_followups_library_programs::{
    bind_cast_tag_to_prior_exiled_card, bind_prior_exiled_card_to_source_link,
    bind_self_replacement_search_owner, chosen_card_tag_from_hand_choice_branch,
    effect_references_prior_exiled_card, first_library_search_shape, first_search_library_owner,
    is_dependent_that_player_discard, is_if_card_put_into_exile_this_way_sentence,
    materialize_search_count_self_replacement, mill_count_from_effect,
    post_rule_hand_reveal_choice_discard_followup, post_rule_prior_exiled_card_reference,
    post_rule_revealed_same_mana_value_as_another_iterator, pre_rule_when_milled_this_way_followup,
    preserve_search_owner_anaphor_in_self_replacement, replace_matching_library_search_count,
    replace_mill_event_amounts_with_value,
};
#[path = "subject_verb_followups/subject_verb_followups_resource.rs"]
mod subject_verb_followups_resource_programs;
use subject_verb_followups_resource_programs::{
    bind_prior_exiled_mana_value, effects_contain_gain_life,
    post_rule_correlated_plural_sacrifice_result, post_rule_typed_sacrificed_result_iterator,
    pre_rule_draw_count_demonstrative_gain_followup,
};
#[path = "subject_verb_followups/subject_verb_followups_condition.rs"]
mod subject_verb_followups_condition_programs;
pub(super) use subject_verb_followups_condition_programs::post_rule_future_zone_and_self_replacement;
use subject_verb_followups_condition_programs::{
    default_effects_for_self_replacement, post_rule_self_replacement_common_suffix,
    pre_rule_conditional_optional_result_followup, pre_rule_if_no_one_does_followup,
    pre_rule_additional_combat_after_this_phase_that_combat_followup,
    pre_rule_after_first_combat_additional_combat_followup,
    pre_rule_after_second_main_additional_phases_followup, pre_rule_if_you_win_followup,
    pre_rule_phase_in_while_source_tapped_followup,
    pre_rule_tap_as_it_phases_in_followup,
    predicate_explicitly_says_that_land,
    take_self_replacement_condition,
};
#[path = "subject_verb_followups/subject_verb_followups_core.rs"]
mod subject_verb_followups_core_programs;
use subject_verb_followups_core_programs::{
    is_destroy_those_creatures_sentence, post_rule_numeric_result_branch_label,
    pre_rule_destroy_those_creatures_followup, pre_rule_otherwise_followup,
    pre_rule_elliptical_condition_fallback,
    pre_rule_x_maximum_followup,
    pre_rule_conditional_entry_modifier_followup, pre_rule_speed_floor_followup,
    pre_rule_do_the_same_for_keywords_followup,
    pre_rule_spend_symbol_for_copied_abilities_followup,
};
pub(crate) use subject_verb_followups_core_programs::speed_floor_followup_minimum;
#[path = "subject_verb_followups/subject_verb_followups_choice.rs"]
mod subject_verb_followups_choice_programs;
use subject_verb_followups_choice_programs::{
    pre_rule_choose_for_each_player_instead, rewrite_each_player_choice_complement_chooser,
    target_is_explicitly_chosen,
};
#[path = "subject_verb_followups/subject_verb_followups_combat.rs"]
mod subject_verb_followups_combat_programs;
use subject_verb_followups_combat_programs::{
    normalize_anaphoric_damage_self_replacement, pre_rule_damage_amount_replacement,
    pre_rule_damage_recipient_choice_instead,
    primary_damage_source_from_effect,
    replace_anaphoric_damage_source_in_effects, sole_damage_payload,
};
#[path = "subject_verb_followups/subject_verb_followups_permission.rs"]
mod subject_verb_followups_permission_programs;
use subject_verb_followups_permission_programs::pre_rule_exile_this_way_followup;

#[path = "subject_verb_followups/animation_pt_replacement.rs"]
mod animation_pt_replacement;
use animation_pt_replacement::pre_rule_animation_base_pt_replacement;

/// A (possibly optional) put of one or more cards from a hand onto the
/// battlefield. Its conditional entry follow-up reads the chosen card, not a
/// created token, so the token-entry binder must leave it to
/// `pre_rule_conditional_entry_modifier_followup`.
fn conditional_entry_previous_is_hand_card_battlefield_put(effect: &EffectAst) -> bool {
    match effect {
        EffectAst::SubjectVerb(SubjectVerbEffectAst {
            action:
                SubjectVerbActionAst::ZoneMoves(ZoneMoveActionAst::MoveToZone {
                    target,
                    zone: Zone::Battlefield,
                    ..
                }),
            ..
        }) => {
            let inner = match target {
                TargetAst::WithCount(inner, _) => inner.as_ref(),
                other => other,
            };
            matches!(inner, TargetAst::Object(filter, _, _) if filter.zone == Some(Zone::Hand))
        }
        EffectAst::Permissions(
            PermissionEffectAst::May { effects } | PermissionEffectAst::MayByPlayer { effects, .. },
        ) if effects.len() == 1 => conditional_entry_previous_is_hand_card_battlefield_put(&effects[0]),
        _ => false,
    }
}
