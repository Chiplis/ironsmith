use crate::grammar::etb_static_lines::{
    self as etb_grammar, EntersWithAddedAbilitiesTail, EntersWithCounterConditionShape,
    EntersWithCounterConditionTailKind, EntersWithCounterKnownForEachKind, EtbAggregateKind,
    EtbAggregateValueKind, EtbAmongMetric, EtbAsLongAsClause, EtbGraveyardOwner,
    EtbNumberOffsetOperator, EtbReferenceValueKind, EtbSourceStatFallback, EtbSourceStatKind,
    EtbTaggedManaValueReference, WhereXKnownValue, WhereXPlayerMetric,
};
use crate::grammar::filters::parse_counter_type_from_tokens;
use ironsmith_core::ValueSurfaceHint;

const ETB_TRIGGER_INTRO_WORDS: &[&str] = &["if", "when", "whenever", "as"];
const ETB_THIS_WORD: &str = "this";

const ETB_ARTICLE_WORDS: &[&str] = &["a", "an"];
const ETB_ADDITIONAL_WORD: &str = "additional";
const ETB_COUNTER_OR_COUNTERS_WORDS: &[&str] = &["counter", "counters"];
const ETB_SOURCE_TAIL_HEAD_WORDS: &[&str] = &["this", "thiss"];
const ETB_SOURCE_TAIL_NOUN_WORDS: &[&str] = &["source", "spell", "card", "creature", "permanent"];
const ETB_CONTROL_OWN_WORDS: &[&str] = &["control", "controls", "own", "owns"];
const ETB_EQUAL_WORD: &str = "equal";
const ETB_AND_WORD: &str = "and";
fn etb_word_is_any(word: &str, expected: &[&str]) -> bool {
    expected.contains(&word)
}

fn etb_word_is(word: &str, expected: &str) -> bool {
    word == expected
}

fn etb_token_word_is_any(token: &OwnedLexToken, expected: &[&str]) -> bool {
    token
        .as_word()
        .is_some_and(|word| etb_word_is_any(word, expected))
}

fn etb_token_word_is(token: &OwnedLexToken, expected: &str) -> bool {
    token
        .as_word()
        .is_some_and(|word| etb_word_is(word, expected))
}

#[derive(Debug, Clone, PartialEq)]
struct EntersWithCounterKnownForEachTail {
    value: Value,
    scale_by_base_count: bool,
}

#[derive(Debug, Clone, PartialEq)]
enum EntersWithCounterPlusTail {
    Supported(Value),
    /// "plus a shield counter on it for each ...": extra counters of a kind
    /// other than the base counters, entered alongside them.
    AdditionalKind(CounterType, Value),
    Unsupported,
}

fn starts_with_etb_source_reference(tokens: &[OwnedLexToken]) -> bool {
    // Named-source normalization can encode a multiword `this <type>`
    // reference in one alias token. Use the parser word view so semantic
    // source recognition sees the same words as the ETB capture grammar.
    let words = crate::grammar::primitives::TokenWordView::new(tokens).to_word_refs();
    // Character cards use gendered pronouns for themselves ("he enters with
    // X +1/+1 counters on him", Scarlet Spider, Ben Reilly).
    crate::word_primitives::parse_any_sequence_complete(&words, &[&["it"], &["its"], &["he"], &["she"]])
        || crate::util::this_source_surface_for_words(&words).is_some()
        || crate::util::source_reference_surface_for_words(&words).is_some()
}

fn etb_starts_with_trigger_intro_after_label(tokens: &[OwnedLexToken]) -> bool {
    let Some((_, body_tokens)) = split_em_dash_label_prefix(tokens) else {
        return false;
    };
    etb_grammar::parse_etb_trigger_intro_prefix_tokens(body_tokens).is_some()
}

pub fn parse_enters_under_chosen_control_line(tokens: &[OwnedLexToken]) -> Result<Option<StaticAbility>,CardTextError> {
    let tokens=trim_edge_punctuation(tokens);
    let Some(enters)=tokens.iter().position(|token|token.matches_word("enters")) else {return Ok(None);};
    if !starts_with_etb_source_reference(&tokens[..enters]) {return Ok(None);}
    let words=crate::grammar::primitives::TokenWordView::new(&tokens[enters+1..]).to_word_refs();
    let words=words.strip_prefix(&["the","battlefield"]).unwrap_or(&words);
    let players=match words {
        ["under","the","control","of","an","opponent","of","your","choice"] => PlayerFilter::Opponent,
        ["under","the","control","of","a","player","of","your","choice"] => PlayerFilter::Any,
        _ => return Ok(None),
    };
    // "enters under the control of an opponent of your choice": read whole.
    crate::word_claims::claim_tokens(&tokens[enters..]);
    Ok(Some(StaticAbility::enters_under_chosen_control(players)))
}

pub fn parse_enters_tapped_with_counters_line(
    tokens: &[OwnedLexToken],
) -> Result<Option<Vec<StaticAbility>>, CardTextError> {
    if tokens.is_empty() {
        return Ok(None);
    }
    if etb_starts_with_trigger_intro_after_label(tokens) {
        return Ok(None);
    }
    let Some(captured) = etb_grammar::parse_enters_tapped_with_counters_clause_tokens(tokens)
    else {
        return Ok(None);
    };
    let _subject_tokens = captured.subject_tokens;
    let _entry_modifier_tokens = captured.entry_modifier_tokens;
    let _counter_clause_tokens = captured.counter_clause_tokens;

    let mut counter_line_tokens = Vec::new();
    counter_line_tokens.extend_from_slice(captured.subject_tokens);
    counter_line_tokens.extend_from_slice(captured.action_tokens);
    counter_line_tokens.extend_from_slice(captured.with_tokens);
    counter_line_tokens.extend_from_slice(captured.counter_clause_tokens);

    let Some(counters) = parse_enters_with_counter_line(&counter_line_tokens)? else {
        return Ok(None);
    };

    // "tapped [and]": the entry modifier this reader adds as EntersTapped.
    if matches!(
        crate::lexer::token_word_refs(captured.entry_modifier_tokens).as_slice(),
        ["tapped"] | ["tapped", "and"]
    ) {
        crate::word_claims::claim_tokens(captured.entry_modifier_tokens);
    }
    let mut abilities = vec![StaticAbility::enters_tapped_ability()];
    abilities.extend(counters);

    Ok(Some(abilities))
}

fn parse_entry_granted_object_ability(tokens: &[OwnedLexToken]) -> Result<Option<ParsedAbility>, CardTextError> {
    if let Some(ability) = parse_triggered_granted_ability(tokens)? {
        return Ok(Some(ability));
    }
    parse_activated_line(tokens)
}

pub fn parse_enters_with_counters_ast_line(
    tokens: &[OwnedLexToken],
) -> Result<Option<Vec<StaticAbilityAst>>, CardTextError> {
    if let Some(delimiter) = crate::grammar::static_line_support::parse_and_with_delimiter(tokens)
        && let Some(EntersWithAddedAbilitiesTail::AbilityTokens(ability_tokens)) =
            etb_grammar::parse_enters_with_added_abilities_tail_tokens(&tokens[delimiter.delimiter.start..])
        && let Some(ability) = parse_entry_granted_object_ability(ability_tokens)?
        && let Some(entries) = parse_enters_with_counters_line(&tokens[..delimiter.delimiter.start])?
    {
        return Ok(Some(entries.into_iter().map(|entry|
            StaticAbilityAst::EntryReplacementWithGrantedAbilities { entry, abilities: vec![ability.clone()] }
        ).collect()));
    }
    Ok(parse_enters_with_counters_line(tokens)?.map(|entries| entries.into_iter().map(StaticAbilityAst::from).collect()))
}

pub fn parse_enters_with_counters_line(
    tokens: &[OwnedLexToken],
) -> Result<Option<Vec<StaticAbility>>, CardTextError> {
    let full_words = crate::lexer::token_word_refs(tokens);
    if etb_starts_with_trigger_intro_after_label(tokens) {
        return Ok(None);
    }
    if let Some(shape) = etb_grammar::parse_enters_with_source_counter_kinds_tokens(tokens) {
        let source_words = crate::lexer::parser_token_word_refs(shape.source_tokens);
        let surface = crate::util::source_reference_surface_for_words(&source_words)
            .ok_or_else(|| CardTextError::ParseError("unsupported counter-kind source reference".into()))?;
        let source = crate::util::source_choose_spec_for_surface(surface);
        let crate::cards::builders::TargetAst::Object(mut filter, None, _) = crate::util::parse_target_phrase(shape.filter_tokens)? else {
            return Err(CardTextError::ParseError("entry counter-kind recipients must be a non-targeted object filter".into()));
        };
        filter.zone = Some(Zone::Battlefield);
        return Ok(Some(vec![StaticAbility::enters_with_counter_kinds_for_filter(filter, source, Value::Fixed(1))]));
    }
    // The complete tapped-and-counters production owns both entry effects.
    // Its grammar also recognizes the optional conjunction in "tapped and
    // with ..."; the counters-only reader must not drop that entry modifier.
    if etb_grammar::parse_enters_tapped_with_counters_clause_tokens(tokens).is_some() {
        return Ok(None);
    }
    if let Some(shape) = etb_grammar::parse_enters_with_dual_for_each_counter_tokens(tokens) {
        return Ok(Some(vec![StaticAbility::enters_with_counters_value(
            shape.counter_type,
            shape.count,
        )]));
    }
    let mut condition: Option<(PredicateAst, String)> = None;
    let mut clause_tokens: Vec<OwnedLexToken> = tokens.to_vec();

    // Support leading conditional form:
    // "If <condition>, it enters with ..."
    if let Some(leading_if) =
        crate::grammar::static_line_support::parse_leading_if_clause(&clause_tokens)
    {
        let condition_tokens = trim_commas(leading_if.condition_tokens);
        if !condition_tokens.is_empty() {
            let Some(parsed) = parse_enters_with_counter_condition_clause(&condition_tokens) else {
                return Ok(None);
            };
            let display = crate::lexer::token_word_refs(&condition_tokens).join(" ");
            condition = Some((parsed, display));
            clause_tokens = trim_commas(leading_if.remainder_tokens);
        }
    }

    let Some(captured) = etb_grammar::parse_enters_with_counters_clause_tokens(&clause_tokens)
    else {
        return Ok(None);
    };
    // This family models the source itself entering. Keep a local semantic
    // guard even though the grammar also constrains the subject: filtered
    // replacement rules such as "Each other creature you control enters ..."
    // must fall through to `parse_enters_with_additional_counter_for_filter_line`.
    if !starts_with_etb_source_reference(captured.subject_tokens) {
        return Ok(None);
    }
    // The whole subject names the entering source.
    crate::word_claims::claim_tokens(captured.subject_tokens);
    let subject_words = crate::lexer::token_word_refs(captured.subject_tokens);
    let source_name_subject = matches!(
        crate::util::source_reference_surface_for_words(&subject_words),
        Some(
            crate::target::SourceReferenceSurface::FullName(_)
                | crate::target::SourceReferenceSurface::ShortName(_)
        )
    );
    let _action_tokens = captured.action_tokens;
    if captured.escaped {
        condition = Some((PredicateAst::ThisSpellEscaped, "it escaped".to_string()));
    }

    let mut added_abilities: Vec<Ability> = Vec::new();
    let mut additional_counters: Vec<(CounterType, Value)> = Vec::new();
    let mut after_with = captured.counter_clause_tokens;
    if let Some(and_with) =
        crate::grammar::static_line_support::parse_and_with_delimiter(after_with)
    {
        let ability_prefix = trim_commas(&after_with[..and_with.delimiter.start]);
        if let Some(abilities) = parse_enters_with_added_abilities_prefix(&ability_prefix) {
            added_abilities.extend(abilities);
            after_with = &after_with[and_with.delimiter.end..];
        }
    }

    if let Some((counter_types, kinds)) = parse_enters_with_distinct_counter_kinds(after_with) {
        if condition.is_some() || !added_abilities.is_empty() {
            return Err(CardTextError::ParseError(format!(
                "unsupported conditional self ETB distinct counter choice clause (clause: '{}')",
                full_words.join(" ")
            )));
        }
        return Ok(Some(vec![StaticAbility::enters_with_distinct_counter_choice(
            counter_types,
            Value::Fixed(1),
            kinds,
        )]));
    }
    if let Some(choice) = etb_grammar::parse_enters_with_counter_choice_tokens(after_with) {
        // "escapes with your choice of a +1/+1 counter or a flying counter
        // on it" (Tizerus Charger): the choice applies only to an escaped
        // entry.
        if let Some((predicate, display)) = condition.clone()
            && added_abilities.is_empty()
        {
            return Ok(Some(vec![StaticAbility::enters_with_counter_choice_if_condition(
                choice.counter_types,
                choice.count,
                predicate,
                display,
            )]));
        }
        if condition.is_some() || !added_abilities.is_empty() {
            return Err(CardTextError::ParseError(format!(
                "unsupported conditional self ETB counter choice clause (clause: '{}')",
                full_words.join(" ")
            )));
        }
        return Ok(Some(vec![StaticAbility::enters_with_counter_choice(
            choice.counter_types,
            choice.count,
        )]));
    }

    let (mut count, used) = if after_with.len() >= 3
        && etb_token_word_is(&after_with[0], "a")
        && etb_token_word_is(&after_with[1], "number")
        && etb_token_word_is(&after_with[2], "of")
    {
        crate::word_claims::claim_tokens(&after_with[..3]);
        (Value::Fixed(1), 3)
    } else if after_with
        .first()
        .is_some_and(|token| etb_token_word_is_any(token, ETB_ARTICLE_WORDS))
        && after_with
            .get(1)
            .is_some_and(|token| etb_token_word_is(token, ETB_ADDITIONAL_WORD))
    {
        crate::word_claims::claim_tokens(&after_with[..2]);
        if let Some((value, value_used)) = parse_value(&after_with[2..]) {
            (value, 2 + value_used)
        } else {
            (Value::Fixed(1), 2)
        }
    } else {
        parse_value(after_with).ok_or_else(|| {
            CardTextError::ParseError(format!(
                "missing counter count in self ETB counters (clause: '{}')",
                full_words.join(" ")
            ))
        })?
    };

    let counter_type = parse_counter_type_from_tokens(&after_with[used..]).ok_or_else(|| {
        CardTextError::ParseError(format!(
            "unsupported counter type for self ETB counters (clause: '{}')",
            full_words.join(" ")
        ))
    })?;

    let counter_idx = crate::grammar::static_line_support::parse_counter_keyword(after_with)
        .map(|counter| counter.index)
        .ok_or_else(|| {
            CardTextError::ParseError(format!(
                "missing counter keyword for self ETB counters (clause: '{}')",
                full_words.join(" ")
            ))
        })?;
    let additional_entry_counter_surface = after_with[..counter_idx]
        .iter()
        .any(|token| etb_token_word_is(token, ETB_ADDITIONAL_WORD));
    // "three additional time counters": the modifier after the count is the
    // AdditionalEntryCounter surface recorded above.
    for token in &after_with[used.min(counter_idx)..counter_idx] {
        if etb_token_word_is(token, ETB_ADDITIONAL_WORD) {
            crate::word_claims::claim_tokens(std::slice::from_ref(token));
        }
    }
    let mut tail = &after_with[counter_idx + 1..];
    // The recipient ("on it", "on this creature") is the entering source.
    if token_slice_first_is(tail, "on") {
        crate::word_claims::claim_tokens(&tail[..1]);
        tail = &tail[1..];
    }
    if tail.first().is_some_and(|token| token.is_any_word(&["it", "her", "him", "them"])) {
        crate::word_claims::claim_tokens(&tail[..1]);
        tail = &tail[1..];
    } else if tail
        .first()
        .is_some_and(|token| etb_token_word_is_any(token, ETB_SOURCE_TAIL_HEAD_WORDS))
    {
        crate::word_claims::claim_tokens(&tail[..1]);
        tail = &tail[1..];
        if let Some(word) = tail.first().and_then(OwnedLexToken::as_word)
            && (etb_word_is_any(word, ETB_SOURCE_TAIL_NOUN_WORDS)
                || parse_card_type(word).is_some())
        {
            crate::word_claims::claim_tokens(&tail[..1]);
            tail = &tail[1..];
        }
    }
    let tail = trim_commas(tail);
    let tail_facts = crate::grammar::static_line_support::parse_counter_tail_facts(&tail);
    if tail_facts.has_words {
        let scaled_for_each_count = |dynamic: Value, base_count: &Value| match base_count {
            Value::Fixed(multiplier) => scale_dynamic_cost_modifier_value(dynamic, *multiplier),
            _ => dynamic,
        };
        if let Some(abilities) = parse_enters_with_added_abilities_tail(&tail) {
            added_abilities = abilities;
        } else if let Some(and_with) =
            crate::grammar::static_line_support::parse_and_with_delimiter(&tail)
            && let Some(sibling_counters) =
                parse_enters_with_counter_conjunction_tail_tokens(&tail[..and_with.delimiter.start])
            && let Some(abilities) =
                parse_enters_with_added_abilities_tail(&tail[and_with.delimiter.start..])
        {
            // "two +1/+1 counters and a trample counter on it and with haste"
            // (Voidpouncer): sibling counters, then entry-granted abilities.
            additional_counters = sibling_counters;
            added_abilities = abilities;
        } else if let Some(sibling_counters) =
            parse_enters_with_counter_conjunction_tail_tokens(&tail)
        {
            additional_counters = sibling_counters;
        } else if let Some(condition_tail) =
            etb_grammar::parse_enters_with_counter_condition_tail_tokens(&tail)
        {
            let parsed =
                parse_enters_with_counter_condition_clause(condition_tail.condition_tokens)
                    .ok_or_else(|| {
                        CardTextError::ParseError(format!(
                            "unsupported enters-with-counter condition (clause: '{}')",
                            full_words.join(" ")
                        ))
                    })?;
            match condition_tail.kind {
                EntersWithCounterConditionTailKind::If => {
                    let display =
                        crate::lexer::token_word_refs(condition_tail.condition_tokens).join(" ");
                    condition = Some(combine_enters_with_counter_conditions(
                        condition,
                        (parsed, display),
                    ));
                }
                EntersWithCounterConditionTailKind::Unless => {
                    let display = parse_unless_enters_with_counter_condition_display(
                        condition_tail.condition_tokens,
                    )
                    .unwrap_or_else(|| {
                        format!(
                            "not {}",
                            crate::lexer::token_word_refs(condition_tail.condition_tokens,)
                                .join(" ")
                        )
                    });
                    condition = Some(combine_enters_with_counter_conditions(
                        condition,
                        (PredicateAst::Not(Box::new(parsed)), display),
                    ));
                }
            }
        } else if let Some(plus_tail) =
            parse_enters_with_counter_plus_tail_tokens(&tail, counter_type)?
        {
            match plus_tail {
                EntersWithCounterPlusTail::Supported(extra) => {
                    count = Value::Add(Box::new(count), Box::new(extra));
                }
                EntersWithCounterPlusTail::AdditionalKind(kind, extra) => {
                    additional_counters.push((kind, extra));
                }
                EntersWithCounterPlusTail::Unsupported => {
                    return Err(CardTextError::ParseError(format!(
                        "unsupported plus-self ETB counter clause (clause: '{}')",
                        full_words.join(" ")
                    )));
                }
            }
        } else if let Some(known_tail) = parse_enters_with_counter_known_for_each_tail_tokens(&tail)
        {
            count = (if known_tail.scale_by_base_count {
                scaled_for_each_count(known_tail.value, &count)
            } else {
                known_tail.value
            })
            .with_surface_hint(ValueSurfaceHint::ForEach);
        } else if let Some(dynamic) = parse_enters_with_counter_for_each_tail_tokens(&tail)? {
            count =
                scaled_for_each_count(dynamic, &count).with_surface_hint(ValueSurfaceHint::ForEach);
        } else if let Some((symbol, group_size, reference)) =
            crate::grammar::effects::for_each_shapes::parse_for_each_mana_symbol_spent_subject(
                &tail,
            )
        {
            // "enters with three +1/+1 counters on it for each {G}{G} spent
            // to cast it" (Clay Champion): complete symbol groups paid.
            let base = Value::ManaSymbolSpentToCastThisSpell { symbol, reference };
            let spent = if group_size == 1 {
                base
            } else {
                Value::DividedRoundedDown(Box::new(base), group_size as i32)
            };
            count = scaled_for_each_count(spent, &count).with_surface_hint(ValueSurfaceHint::ForEach);
        } else if matches!(
            tail_facts.prefix,
            crate::grammar::static_line_support::CounterTailPrefix::ForEach
        ) {
            return Err(CardTextError::ParseError(format!(
                "unsupported for-each self ETB counter clause (clause: '{}')",
                full_words.join(" ")
            )));
        } else if let Some(dynamic) = parse_enters_with_counter_equal_to_tail_tokens(&tail) {
            count = dynamic;
        } else if matches!(
            tail_facts.prefix,
            crate::grammar::static_line_support::CounterTailPrefix::EqualTo
        ) {
            return Err(CardTextError::ParseError(format!(
                "unsupported equal-to self ETB counter clause (clause: '{}')",
                full_words.join(" ")
            )));
        } else {
            count = parse_enters_with_fallback_counter_value(&tail).ok_or_else(|| {
                CardTextError::ParseError(format!(
                    "unsupported trailing self ETB counter clause (clause: '{}')",
                    full_words.join(" ")
                ))
            })?;
        }
    }

    if additional_entry_counter_surface {
        count = count.with_surface_hint(ValueSurfaceHint::AdditionalEntryCounter);
    }

    if source_name_subject {
        count = count.with_surface_hint(ValueSurfaceHint::SourceNameSubject);
        for (_, additional_count) in &mut additional_counters {
            *additional_count = additional_count
                .clone()
                .with_surface_hint(ValueSurfaceHint::SourceNameSubject);
        }
    }

    if let Some((condition, display)) = condition {
        let mut abilities = vec![
            StaticAbility::enters_with_counters_and_abilities_if_condition(
                counter_type,
                count,
                condition.clone(),
                display.clone(),
                added_abilities,
            ),
        ];
        for (counter_type, count) in additional_counters {
            abilities.push(
                StaticAbility::enters_with_counters_and_abilities_if_condition(
                    counter_type,
                    count,
                    condition.clone(),
                    display.clone(),
                    Vec::new(),
                ),
            );
        }
        return Ok(Some(abilities));
    }

    if !additional_counters.is_empty() && added_abilities.is_empty() {
        let mut abilities = vec![StaticAbility::enters_with_counters_value(
            counter_type,
            count,
        )];
        for (counter_type, count) in additional_counters {
            abilities.push(StaticAbility::enters_with_counters_value(
                counter_type,
                count,
            ));
        }
        return Ok(Some(abilities));
    }

    if !added_abilities.is_empty() {
        return Err(CardTextError::ParseError(format!(
            "self ETB counter granted abilities require a condition (clause: '{}')",
            full_words.join(" ")
        )));
    }

    Ok(Some(vec![StaticAbility::enters_with_counters_value(
        counter_type,
        count,
    )]))
}

/// "your choice of two different counters on it from among menace,
/// deathtouch, and lifelink" (Grimdancer): `kinds` distinct kinds chosen from
/// the listed counter kinds, one counter of each.
fn parse_enters_with_distinct_counter_kinds(
    tokens: &[OwnedLexToken],
) -> Option<(Vec<CounterType>, u32)> {
    let words = crate::lexer::token_word_refs(tokens);
    let ["your", "choice", "of", count, "different", "counters", "on", "it", "from", "among", ..] =
        words.as_slice()
    else {
        return None;
    };
    let kinds = crate::util::parse_number_word_u32(count).filter(|kinds| *kinds >= 2)?;
    let among = tokens.iter().position(|token| token.matches_word("among"))?;
    let rest = &tokens[among + 1..];
    let mut counter_types: Vec<CounterType> = Vec::new();
    let mut item_start = 0;
    for idx in 0..=rest.len() {
        let boundary = idx == rest.len()
            || rest[idx].is_comma()
            || rest[idx].is_word("and")
            || rest[idx].is_word("or")
            || rest[idx].kind == crate::lexer::TokenKind::Period;
        if !boundary {
            continue;
        }
        let item = &rest[item_start..idx];
        item_start = idx + 1;
        if item.is_empty() {
            continue;
        }
        let counter_type = parse_counter_type_from_tokens(item)?;
        if counter_types.contains(&counter_type) {
            return None;
        }
        counter_types.push(counter_type);
    }
    if counter_types.len() <= kinds as usize {
        return None;
    }
    // "your choice of <n> different counters on it from among": the fixed
    // head matched above (the list items were read by the counter reader).
    crate::word_claims::claim_words(&words[..10]);
    Some((counter_types, kinds))
}

fn parse_enters_with_counter_conjunction_tail_tokens(
    tokens: &[OwnedLexToken],
) -> Option<Vec<(CounterType, Value)>> {
    let mut rest = trim_commas(tokens);
    let mut counters = Vec::new();
    // The list's connectives, articles and "on it" recipient, read only when
    // the whole list is.
    let mut frame: Vec<OwnedLexToken> = Vec::new();

    while rest
        .first()
        .is_some_and(|token| etb_token_word_is(token, ETB_AND_WORD))
        || parse_value(&rest).is_some()
    {
        if rest.first().is_some_and(|token| etb_token_word_is(token, ETB_AND_WORD)) {
            frame.push(rest[0].clone());
            rest = trim_commas(&rest[1..]);
        }
        let (count, used) = if rest
            .first()
            .is_some_and(|token| etb_token_word_is_any(token, ETB_ARTICLE_WORDS))
        {
            frame.push(rest[0].clone());
            (Value::Fixed(1), 1)
        } else {
            parse_value(&rest)?
        };
        let counter_idx = crate::grammar::primitives::locate_token_index(&rest[used..], |token| {
            etb_token_word_is_any(token, ETB_COUNTER_OR_COUNTERS_WORDS)
        })? + used;
        let counter_type = parse_counter_type_from_tokens(&rest[used..=counter_idx])?;
        counters.push((counter_type, count));

        rest = trim_commas(&rest[counter_idx + 1..]);
        if token_slice_first_is(&rest, "on") {
            frame.push(rest[0].clone());
            rest = trim_commas(&rest[1..]);
        }
        if token_slice_first_is(&rest, "it") {
            frame.push(rest[0].clone());
            rest = trim_commas(&rest[1..]);
        }
    }

    let complete = !counters.is_empty() && !rest.iter().any(|token| token.as_word().is_some());
    if complete {
        crate::word_claims::claim_tokens(&frame);
    }
    complete.then_some(counters)
}

fn parse_enters_with_added_abilities_tail(tokens: &[OwnedLexToken]) -> Option<Vec<Ability>> {
    let tail = trim_commas(tokens);
    let parsed = etb_grammar::parse_enters_with_added_abilities_tail_tokens(&tail)?;
    let ability_tokens = match parsed {
        EntersWithAddedAbilitiesTail::CanAttackAsThoughNoDefender => {
            return Some(vec![Ability::static_ability(
                StaticAbility::can_attack_as_though_no_defender(),
            )]);
        }
        EntersWithAddedAbilitiesTail::AbilityTokens(tokens) => tokens,
    };

    let actions = parse_ability_line(ability_tokens)?;
    let mut abilities = Vec::new();
    for action in actions {
        let static_ability =
            super::static_ability_helpers::static_ability_for_keyword_action(action)?;
        abilities.push(Ability::static_ability(static_ability));
    }
    (!abilities.is_empty()).then_some(abilities)
}

fn parse_enters_with_counter_line(
    tokens: &[OwnedLexToken],
) -> Result<Option<Vec<StaticAbility>>, CardTextError> {
    parse_enters_with_counters_line(tokens)
}

fn parse_enters_with_added_abilities_prefix(tokens: &[OwnedLexToken]) -> Option<Vec<Ability>> {
    let actions = parse_ability_line(tokens)?;
    let mut abilities = Vec::new();
    for action in actions {
        let static_ability =
            super::static_ability_helpers::static_ability_for_keyword_action(action)?;
        abilities.push(Ability::static_ability(static_ability));
    }
    (!abilities.is_empty()).then_some(abilities)
}

fn parse_enters_with_counter_known_for_each_tail_tokens(
    tokens: &[OwnedLexToken],
) -> Option<EntersWithCounterKnownForEachTail> {
    match etb_grammar::parse_enters_with_counter_known_for_each_tail_tokens(tokens)? {
        EntersWithCounterKnownForEachKind::CreaturesDiedThisTurn => {
            Some(EntersWithCounterKnownForEachTail {
                value: Value::CreaturesDiedThisTurn,
                scale_by_base_count: true,
            })
        }
        EntersWithCounterKnownForEachKind::ColorsOfManaSpent => {
            Some(EntersWithCounterKnownForEachTail {
                value: Value::ColorsOfManaSpentToCastThisSpell,
                scale_by_base_count: true,
            })
        }
        EntersWithCounterKnownForEachKind::ControlledCreaturesDiedThisTurn => {
            Some(EntersWithCounterKnownForEachTail {
                value: Value::TurnHistoryCount(ironsmith_core::TurnHistoryCount::died(
                    ObjectFilter::creature().controlled_by(PlayerFilter::You),
                ))
                .with_surface_hint(ValueSurfaceHint::ForEach),
                scale_by_base_count: true,
            })
        }
        EntersWithCounterKnownForEachKind::ManaSpent => Some(EntersWithCounterKnownForEachTail {
            value: Value::ManaSpentToCastThisSpell,
            scale_by_base_count: true,
        }),
        EntersWithCounterKnownForEachKind::KickCount => Some(EntersWithCounterKnownForEachTail {
            value: Value::KickCount,
            scale_by_base_count: true,
        }),
        EntersWithCounterKnownForEachKind::LoyaltyCountersOnPlaneswalkersYouControl => {
            Some(EntersWithCounterKnownForEachTail {
                value: Value::CountersOn(
                    Box::new(ChooseSpec::All(ObjectFilter::planeswalker().you_control())),
                    Some(CounterType::Loyalty),
                ),
                scale_by_base_count: true,
            })
        }
        EntersWithCounterKnownForEachKind::MagicGamesLost => {
            Some(EntersWithCounterKnownForEachTail {
                value: Value::MagicGamesLostToOpponentsSinceLastWin,
                scale_by_base_count: false,
            })
        }
    }
}

fn parse_enters_with_counter_for_each_tail_tokens(
    tokens: &[OwnedLexToken],
) -> Result<Option<Value>, CardTextError> {
    let for_each_tokens =
        if etb_grammar::parse_enters_with_counter_for_each_payload_tokens(tokens).is_some() {
            tokens
        } else if let Some(etb_grammar::EntersWithCounterPlusTail::ForEach {
            prefix,
            for_each,
        }) = etb_grammar::parse_enters_with_counter_plus_tail_tokens(tokens)
            && prefix.iter().all(|token| token.as_word().is_none())
        {
            for_each
        } else {
            return Ok(None);
        };

    if let Some(value) = parse_mana_from_source_spent_to_cast_value(for_each_tokens) {
        return Ok(Some(value));
    }
    parse_dynamic_cost_modifier_value(for_each_tokens)
}

fn parse_mana_from_source_spent_to_cast_value(tokens: &[OwnedLexToken]) -> Option<Value> {
    let mut words = tokens
        .iter()
        .filter(|token| token.as_word().is_some())
        .cloned()
        .collect::<Vec<_>>();
    if words.len() < 9
        || !words[0].is_word("for")
        || !words[1].is_word("each")
        || !words[2].is_word("mana")
        || !words[3].is_word("from")
    {
        return None;
    }

    let tail = words.len().checked_sub(4)?;
    if !words[tail].is_word("spent")
        || !words[tail + 1].is_word("to")
        || !words[tail + 2].is_word("cast")
        || !(words[tail + 3].is_word("it") || words[tail + 3].is_word("them"))
    {
        return None;
    }
    let reference = ironsmith_core::ManaSpentCastReferenceSurface::It;
    words.truncate(tail);
    let mut source_tokens = words.split_off(4);
    let include_source_noun = source_tokens
        .last()
        .is_some_and(|token| token.is_word("source"));
    if include_source_noun {
        source_tokens.pop();
    }
    if source_tokens.is_empty() {
        return None;
    }
    let source_filter =
        crate::grammar::primitives::probe_shape(parse_object_filter(&source_tokens, false))?;
    Some(Value::ManaFromSourceSpentToCastThisSpell {
        source_filter,
        include_source_noun,
        reference,
    })
}

fn parse_enters_with_counter_equal_to_tail_tokens(tokens: &[OwnedLexToken]) -> Option<Value> {
    etb_grammar::parse_enters_with_counter_equal_to_body_tokens(tokens)?;

    parse_enters_with_counter_equal_to_value_clause(tokens)
}

fn parse_enters_with_counter_plus_tail_tokens(
    tokens: &[OwnedLexToken],
    counter_type: CounterType,
) -> Result<Option<EntersWithCounterPlusTail>, CardTextError> {
    let Some(shape) = etb_grammar::parse_enters_with_counter_plus_tail_tokens(tokens) else {
        return Ok(None);
    };
    match shape {
        etb_grammar::EntersWithCounterPlusTail::Unsupported => {
            Ok(Some(EntersWithCounterPlusTail::Unsupported))
        }
        etb_grammar::EntersWithCounterPlusTail::ForEach { prefix, for_each } => {
            // "plus an additional +1/+1 counter on it for each ...": extra
            // counters on the entering source per counted object. The same
            // kind adds to the base count; another kind ("plus a shield
            // counter on it for each ...") enters as its own counters. Any
            // other prefix fails honestly instead of being dropped.
            let Some((kind, per_object)) = plus_tail_extra_counters_per_object(prefix)
            else {
                return Ok(Some(EntersWithCounterPlusTail::Unsupported));
            };
            let Some(extra) = parse_dynamic_cost_modifier_value(for_each)? else {
                return Ok(None);
            };
            crate::word_claims::claim_tokens(prefix);
            let extra = if per_object == 1 {
                extra
            } else {
                scale_dynamic_cost_modifier_value(extra, per_object)
            };
            Ok(Some(if kind == counter_type {
                EntersWithCounterPlusTail::Supported(extra)
            } else {
                EntersWithCounterPlusTail::AdditionalKind(kind, extra)
            }))
        }
    }
}

/// "an additional +1/+1 counter on it" / "two additional +1/+1 counters" /
/// "a shield counter on it": the kind and number of extra counters per
/// counted object.
fn plus_tail_extra_counters_per_object(prefix: &[OwnedLexToken]) -> Option<(CounterType, i32)> {
    let prefix = trim_commas(prefix);
    let words = crate::lexer::token_word_refs(&prefix);
    let (count, after_count) = match words.first()? {
        &"a" | &"an" => (1, 1),
        word => (i32::try_from(crate::util::parse_number_word_u32(word)?).ok()?, 1),
    };
    let after_count = after_count
        + usize::from(words.get(after_count) == Some(&ETB_ADDITIONAL_WORD));
    let counter_word = words
        .iter()
        .position(|word| matches!(*word, "counter" | "counters"))?;
    if counter_word < after_count {
        return None;
    }
    let recipient = &words[counter_word + 1..];
    if !(recipient.is_empty()
        || recipient == ["on", "it"]
        || recipient.first() == Some(&"on")
            && crate::util::is_source_reference_words(&recipient[1..]))
    {
        return None;
    }
    let view = crate::grammar::primitives::TokenWordView::new(&prefix);
    let range = view.token_span_for_words(after_count, counter_word + 1)?;
    Some((parse_counter_type_from_tokens(&prefix[range])?, count))
}

fn combine_enters_with_counter_conditions(
    existing: Option<(PredicateAst, String)>,
    next: (PredicateAst, String),
) -> (PredicateAst, String) {
    match existing {
        Some((existing_condition, existing_display)) => {
            let combined_condition =
                PredicateAst::And(Box::new(existing_condition), Box::new(next.0));
            let combined_display =
                match (existing_display.trim().is_empty(), next.1.trim().is_empty()) {
                    (true, true) => String::new(),
                    (false, true) => existing_display,
                    (true, false) => next.1,
                    (false, false) => format!("{} and {}", existing_display.trim(), next.1.trim()),
                };
            (combined_condition, combined_display)
        }
        None => next,
    }
}

fn parse_enters_with_counter_colors_mana_spent_condition_tokens(
    tokens: &[OwnedLexToken],
) -> Option<u32> {
    let EntersWithCounterConditionShape::ColorsOfManaSpent(amount_tokens) =
        etb_grammar::parse_enters_with_counter_condition_shape_tokens(tokens)?
    else {
        return None;
    };

    let (comparison, used) = crate::grammar::primitives::probe_shape(
        parse_quantity_comparison_prefix(amount_tokens, false, false, "enters-with condition"),
    )?;
    if used != amount_tokens.len() {
        return None;
    }
    crate::util::comparison_to_strict_at_least_threshold(&comparison)
}

fn parse_enters_with_counter_you_cast_spells_this_turn_condition_tokens(
    tokens: &[OwnedLexToken],
) -> Option<u32> {
    let EntersWithCounterConditionShape::YouCastSpellsThisTurn(amount_tokens) =
        etb_grammar::parse_enters_with_counter_condition_shape_tokens(tokens)?
    else {
        return None;
    };

    let (comparison, used) = crate::grammar::primitives::probe_shape(
        parse_quantity_comparison_prefix(amount_tokens, false, false, "enters-with condition"),
    )?;
    if used != amount_tokens.len() {
        return None;
    }
    crate::util::comparison_to_strict_at_least_threshold(&comparison)
}

fn parse_enters_with_counter_x_value_threshold_condition_tokens(
    tokens: &[OwnedLexToken],
) -> Option<u32> {
    let EntersWithCounterConditionShape::XValueAtLeast(amount_tokens) =
        etb_grammar::parse_enters_with_counter_condition_shape_tokens(tokens)?
    else {
        return None;
    };
    let (comparison, used) = crate::grammar::primitives::probe_shape(
        parse_quantity_comparison_prefix(amount_tokens, false, false, "enters-with condition"),
    )?;
    if used != amount_tokens.len() {
        return None;
    }
    crate::util::comparison_to_strict_at_least_threshold(&comparison)
}

fn parse_unless_enters_with_counter_condition_display(tokens: &[OwnedLexToken]) -> Option<String> {
    if let Some(amount) = parse_enters_with_counter_colors_mana_spent_condition_tokens(tokens) {
        return Some(format!(
            "fewer than {amount} colors of mana were spent to cast it"
        ));
    }
    None
}

#[path = "etb_static_lines/enters_with_counter_condition_readings.rs"]
mod enters_with_counter_condition_readings;

fn parse_enters_with_counter_condition_clause(tokens: &[OwnedLexToken]) -> Option<PredicateAst> {
    let condition_tokens = trim_edge_punctuation(tokens);
    if condition_tokens.is_empty() {
        return None;
    }
    let input = enters_with_counter_condition_readings::CounterCondition {
        tokens: &condition_tokens,
    };
    match enters_with_counter_condition_readings::read(&input) {
        crate::recognition::ParseOutcome::Match(matched) => return Some(matched.value.value),
        crate::recognition::ParseOutcome::NoMatch => {}
        crate::recognition::ParseOutcome::Error(_) => return None,
    }
    crate::grammar::primitives::probe_shape(parse_static_condition_clause(&condition_tokens))
}

fn parse_enters_with_counter_object_filter_tokens(
    subject_tokens: &[OwnedLexToken],
) -> Option<ObjectFilter> {
    // "each Human creature you control enters with ..." (Dearly Departed):
    // the distributive "each" quantifies the entering group.
    let (each, filter_tokens) = match subject_tokens.split_first() {
        Some((each, rest))
            if !rest.is_empty()
                // "Each of them enters with ..." (Aberrant Return) is a
                // back-reference, never a filter.
                && !rest[0].as_word().is_some_and(|word| word.eq_ignore_ascii_case("of"))
                && each.as_word().is_some_and(|word| word.eq_ignore_ascii_case("each")) =>
        {
            (Some(each), rest)
        }
        _ => (None, subject_tokens),
    };
    let mut filter =
        crate::grammar::primitives::probe_shape(parse_object_filter(filter_tokens, false))?;
    if let Some(each) = each {
        crate::word_claims::claim_tokens(std::slice::from_ref(each));
    }
    let plural_noun = subject_tokens
        .iter()
        .filter_map(OwnedLexToken::as_word)
        .any(|word| {
            matches!(
                word,
                "artifacts"
                    | "battles"
                    | "cards"
                    | "creatures"
                    | "enchantments"
                    | "lands"
                    | "permanents"
                    | "planeswalkers"
                    | "spells"
                    | "tokens"
            )
        });
    // "Faeries you control enter with ..." (Jean-Luc, Mon Capitaine): a
    // plural subtype head is the same authored plural subject.
    let plural_subtype_noun = each.is_none()
        && subject_tokens.iter().filter_map(OwnedLexToken::as_word).any(|word| {
            filter
                .subtypes
                .iter()
                .any(|subtype| word.eq_ignore_ascii_case(&format!("{subtype}s")))
        });
    filter.set_plural_object_noun_surface(plural_noun || plural_subtype_noun);
    Some(filter)
}

fn parse_enters_with_counter_equal_to_value_clause(tokens: &[OwnedLexToken]) -> Option<Value> {
    let trimmed = trim_edge_punctuation(tokens);
    let value_body = parse_equal_to_value_body_clause(&trimmed)?;
    if value_body.len() >= 3
        && value_body
            .get(value_body.len() - 2)
            .is_some_and(|token| etb_token_word_is(token, "minus"))
        && value_body
            .last()
            .is_some_and(|token| etb_token_word_is(token, "x"))
    {
        let fixed_tokens = &value_body[..value_body.len() - 2];
        if let Some((fixed, used)) = parse_number(fixed_tokens)
            && used == fixed_tokens.len()
        {
            // "<N> minus X": the subtraction and its X operand.
            crate::word_claims::claim_tokens(&value_body[value_body.len() - 2..]);
            return Some(
                Value::Add(
                    Box::new(Value::Fixed(fixed as i32)),
                    Box::new(Value::XTimes(-1)),
                )
                .with_surface_hint(ValueSurfaceHint::EqualTo),
            );
        }
    }
    if let Some(value) = parse_equal_to_mana_spent_to_cast_value(&trimmed) {
        return Some(value);
    }

    let mut where_tokens = Vec::with_capacity(trimmed.len() + 1);
    where_tokens.push(OwnedLexToken::word(
        "where".to_string(),
        TextSpan::synthetic(),
    ));
    where_tokens.push(OwnedLexToken::word("x".to_string(), TextSpan::synthetic()));
    where_tokens.push(OwnedLexToken::word("is".to_string(), TextSpan::synthetic()));
    where_tokens.extend_from_slice(value_body);

    parse_value_binding_clause(&where_tokens)
        .or_else(|| parse_equal_to_greatest_cards_drawn_this_turn_value(&trimmed))
        .or_else(|| parse_add_mana_equal_amount_value(&trimmed))
        .or_else(|| parse_equal_to_aggregate_filter_value(&trimmed))
        .or_else(|| parse_equal_to_number_of_filter_plus_or_minus_fixed_value(&trimmed))
        .or_else(|| parse_equal_to_number_of_filter_value(&trimmed))
        .or_else(|| parse_equal_to_number_of_opponents_you_have_value(&trimmed))
        .or_else(|| parse_equal_to_number_of_counters_on_reference_value(&trimmed))
        .map(|value| {
            value
                .into_unhinted()
                .with_surface_hint(ValueSurfaceHint::EqualTo)
        })
}

fn parse_equal_to_value_body_clause(tokens: &[OwnedLexToken]) -> Option<&[OwnedLexToken]> {
    etb_grammar::parse_equal_to_value_body_tokens(tokens)
}

fn parse_equal_to_mana_spent_to_cast_value(tokens: &[OwnedLexToken]) -> Option<Value> {
    if etb_grammar::parse_equal_to_mana_spent_to_cast_tokens(tokens) {
        Some(Value::ManaSpentToCastThisSpell.with_surface_hint(ValueSurfaceHint::EqualTo))
    } else {
        None
    }
}

fn parse_equal_to_greatest_cards_drawn_this_turn_value(tokens: &[OwnedLexToken]) -> Option<Value> {
    if etb_grammar::parse_equal_to_greatest_cards_drawn_this_turn_tokens(tokens) {
        Some(Value::MaxCardsDrawnThisTurn(PlayerFilter::Opponent))
    } else {
        None
    }
}

#[path = "etb_static_lines/where_x_binding_readings.rs"]
mod where_x_binding_readings;

pub fn parse_value_binding_clause(tokens: &[OwnedLexToken]) -> Option<Value> {
    let value = parse_value_binding_clause_inner(tokens)?;
    // "where X is ...": the binding head every reading below starts from.
    let words = crate::lexer::parser_token_word_refs(tokens);
    if words.starts_with(&["where", "x", "is"]) {
        crate::word_claims::claim_words(&words[..3]);
    }
    Some(value)
}

fn parse_value_binding_clause_inner(tokens: &[OwnedLexToken]) -> Option<Value> {
    // Cost modifiers and effect sentences share the same typed tap-cost
    // characteristic clause, rather than maintaining separate surface lists.
    if let Some(shape @ crate::grammar::effects::sentence_predicate_shapes::WhereXValueShape::TapCostPower) =
        crate::grammar::effects::sentence_predicate_shapes::parse_where_x_value_shape_tokens(tokens, false)
    {
        return crate::effect_sentences::lower_where_x_shape(shape).map(|(_, value)| value);
    }
    if !etb_grammar::parse_where_x_prefix_tokens(tokens) {
        return None;
    }
    if let Some(value) = parse_investigate_participant_binding(tokens) {
        return Some(value);
    }
    let words = crate::lexer::parser_token_word_refs(tokens);
    // Completed-action histories are scalar expressions, not counted object
    // filters. Read their complete typed expression before broad "number of"
    // readers can capture "times ..." as though it named a permanent group.
    if let Some(expression) = words.get(3..) {
        let head = expression.strip_prefix(&["the"]).unwrap_or(expression);
        if head.starts_with(&["number", "of", "times"])
            && head.windows(3).any(|part| part == ["has", "performed", "the"])
        {
            return parse_value_expr_words(expression)
                .and_then(|(value, used)| (used == expression.len()).then_some(value));
        }
    }
    if matches!(words.get(3..),
        Some(["the", "life", "paid", "as", "this", "artifact" | "creature" | "permanent", "entered"])
        | Some(["the", "life", "paid", "as", "it", "entered"])) {
        crate::word_claims::claim_words(&words[3..]);
        return Some(Value::SourceChosenNumber { if_unset: Some(0), pair: None });
    }
    // "the greatest number of stored results on it of the same value"
    // (Centaur of Attention): die results stored on the source.
    if matches!(words.get(3..),
        Some(["the", "greatest", "number", "of", "stored", "results", "on", "it" | "this", "of", "the", "same", "value"])
        | Some(["the", "greatest", "number", "of", "stored", "results", "on", "this", "creature", "of", "the", "same", "value"])) {
        crate::word_claims::claim_words(&words[3..]);
        return Some(Value::GreatestEqualStoredDieResultsOnSource);
    }
    // "... as you activate this ability": an activation-time sampling clause
    // on the whole binding, not part of the counted noun phrase.
    {
        let trimmed = crate::util::trim_edge_punctuation_tokens(tokens);
        let view = crate::grammar::primitives::TokenWordView::new(trimmed);
        let words = view.word_refs();
        const SUFFIX: &[&str] = &["as", "you", "activate", "this", "ability"];
        if let Some(start) = words.len().checked_sub(SUFFIX.len())
            && start > 3
            && words.get(start..) == Some(SUFFIX)
            && let Some(&token_start) = view.token_start_indices().get(start)
        {
            return parse_value_binding_clause(&trimmed[..token_start])
                .map(|value| value.with_surface_hint(ValueSurfaceHint::AsYouActivateThisAbility));
        }
    }
    let clause = LexedClause::new(tokens);
    let word_view = crate::grammar::primitives::TokenWordView::new(tokens);
    let words = word_view.word_refs();
    let input = where_x_binding_readings::BindingClause {
        tokens,
        clause: &clause,
        words: &words,
        read_by_cache: Default::default(),
    };
    match where_x_binding_readings::read(&input) {
        ParseOutcome::Match(matched) => return Some(matched.value.value),
        ParseOutcome::NoMatch => {}
        ParseOutcome::Error(_) => return None,
    }
    // The value-expression grammar is the fallback for what no typed binding reads.
    if let Some(value) = where_x_binding_readings::read_value_expression(&input) {
        return Some(value);
    }

    None
}

pub fn parse_where_x_is_colored_mana_symbols_value(tokens: &[OwnedLexToken]) -> Option<Value> {
    if !etb_grammar::parse_where_x_prefix_tokens(tokens) {
        return None;
    }
    let word_view = crate::grammar::primitives::TokenWordView::new(tokens);
    let words = word_view.word_refs();
    let tail = words.get(3..)?;
    let (value, used) =
        crate::grammar::shared_util::value_expr::colored_mana_symbols_in_costs(tail)?;
    (used == tail.len()).then_some(value)
}

pub fn parse_value_binding_clause_lexed(tokens: &[crate::lexer::OwnedLexToken]) -> Option<Value> {
    parse_investigate_participant_binding(tokens).or_else(|| parse_value_binding_clause(tokens))
}

fn parse_investigate_participant_binding(tokens: &[OwnedLexToken]) -> Option<Value> {
    let words = crate::lexer::parser_token_word_refs(tokens);
    let value_words = words.strip_prefix(&["where", "x", "is"])
        .or_else(|| words.strip_prefix(&["x", "is"]))
        .unwrap_or(&words);
    let (offset, value_words) = value_words.strip_prefix(&["one", "plus"])
        .or_else(|| value_words.strip_prefix(&["1", "plus"]))
        .map_or((0, value_words), |rest| (1, rest));
    if value_words == ["the", "number", "of", "opponents", "who", "investigated", "this", "way"] {
        // The whole binding clause matched word for word.
        crate::word_claims::claim_tokens(tokens);
        let metric = Value::PendingPriorEffectMetric(
            ironsmith_core::PriorEffectMetricQuery::new(
                ironsmith_core::EffectMetricSource::Outcome,
                ironsmith_core::EffectMetric::PlayersWithPositiveCount,
            ).with_action(ironsmith_core::PriorEffectAction::Investigated)
             .with_player(PlayerFilter::Opponent),
        );
        return Some(if offset == 0 { metric } else { Value::Add(Box::new(Value::Fixed(offset)), Box::new(metric)) });
    }
    None
}

pub fn parse_where_x_source_stat_value(tokens: &[OwnedLexToken]) -> Option<Value> {
    let parsed = etb_grammar::parse_where_x_source_stat_tokens(tokens)?;
    let reference_words = crate::lexer::parser_token_word_refs(parsed.reference_tokens);
    let normalized_reference = reference_words.iter().map(|word|
        match crate::grammar::leaf::strip_leaf_source_possessive_suffix(word) {
            "creatures" => "creature", "artifacts" => "artifact",
            "enchantments" => "enchantment", "permanents" => "permanent", other => other,
        }
    ).collect::<Vec<_>>();
    let sacrificed_kind = crate::grammar::shared_util::target_semantics::sacrificed_object_kind(&normalized_reference);
    let value = if let Some(surface) =
        source_reference_surface_for_possessive_words(&reference_words)
    {
        let source =
            ChooseSpec::Source.with_surface_hint(ChooseSpecSurfaceHint::SourceReference(surface));
        match parsed.kind {
            EtbSourceStatKind::Power => Value::PowerOf(Box::new(source)),
            EtbSourceStatKind::Toughness => Value::ToughnessOf(Box::new(source)),
            EtbSourceStatKind::ManaValue => Value::ManaValueOf(Box::new(source)),
        }
    } else {
        match (parsed.fallback?, parsed.kind) {
            (EtbSourceStatFallback::Source, EtbSourceStatKind::Power) => Value::SourcePower,
            (EtbSourceStatFallback::Source, EtbSourceStatKind::Toughness) => Value::SourceToughness,
            (EtbSourceStatFallback::Source, EtbSourceStatKind::ManaValue) => {
                Value::ManaValueOf(Box::new(ChooseSpec::Source))
            }
            (EtbSourceStatFallback::TaggedObject, kind) => {
                // The explicit sacrificed noun names payment/action evidence,
                // never the ambient "it" (which an ETB binds to the entrant).
                let reference = if sacrificed_kind.is_some() {
                    crate::tag::CompilerReferenceTag::AdditionalCostObject
                } else { crate::tag::CompilerReferenceTag::It };
                let tagged = Box::new(ChooseSpec::Tagged(
                    reference.bind().into(),
                ));
                match kind {
                    EtbSourceStatKind::Power => Value::PowerOf(tagged),
                    EtbSourceStatKind::Toughness => Value::ToughnessOf(tagged),
                    EtbSourceStatKind::ManaValue => Value::ManaValueOf(tagged),
                }
            }
            (EtbSourceStatFallback::TriggeringSpell, EtbSourceStatKind::ManaValue) => {
                Value::ManaValueOf(Box::new(ChooseSpec::Tagged(
                    (crate::tag::CompilerReferenceTag::Triggering.bind()).into(),
                )))
            }
            (EtbSourceStatFallback::TriggeringSpell, _) => return None,
        }
    };
    let value = if let Some(kind) = sacrificed_kind {
        value.with_surface_hint(ValueSurfaceHint::SacrificedObject(kind))
    } else { value };
    Some(if parsed.as_this_ability_resolves {
        value.with_surface_hint(ValueSurfaceHint::AsThisAbilityResolves)
    } else {
        value
    })
}

pub fn parse_where_x_named_source_stat_value(
    tokens: &[OwnedLexToken],
    source_name: &str,
) -> Option<Value> {
    let parsed = etb_grammar::parse_where_x_source_stat_tokens(tokens)?;
    let reference_words = crate::lexer::parser_token_word_refs(parsed.reference_tokens);
    let aliases = crate::grammar::leaf::parse_leaf_source_reference_aliases_for_name(source_name);
    let surface = crate::grammar::leaf::parse_leaf_source_reference_possessive_alias_words(
        &aliases,
        &reference_words,
    )?;
    let source =
        ChooseSpec::Source.with_surface_hint(ChooseSpecSurfaceHint::SourceReference(surface));
    let value = match parsed.kind {
        EtbSourceStatKind::Power => Value::PowerOf(Box::new(source)),
        EtbSourceStatKind::Toughness => Value::ToughnessOf(Box::new(source)),
        EtbSourceStatKind::ManaValue => Value::ManaValueOf(Box::new(source)),
    };
    Some(if parsed.as_this_ability_resolves {
        value.with_surface_hint(ValueSurfaceHint::AsThisAbilityResolves)
    } else {
        value
    })
}

fn parse_enters_with_fallback_counter_value(tail: &[OwnedLexToken]) -> Option<Value> {
    if let Some(value) = parse_enters_with_returned_cost_mana_value(tail) {
        return Some(value.with_surface_hint(ValueSurfaceHint::WhereXIs));
    }
    parse_value_binding_clause(tail)
        .map(|value| value.with_surface_hint(ValueSurfaceHint::WhereXIs))
}

/// "where X is the mana value of the returned creature" (Scarlet Spider, Ben
/// Reilly): the permanent returned to hand while paying this object's casting
/// cost (web-slinging). Cost payment publishes it as the first return-cost
/// object, which the resolving permanent keeps as cast-tagged memory.
fn parse_enters_with_returned_cost_mana_value(tail: &[OwnedLexToken]) -> Option<Value> {
    let words = crate::lexer::token_word_refs(tail);
    let words: Vec<&str> = words.into_iter().filter(|word| *word != ",").collect();
    let noun = match words.as_slice() {
        ["where", "x", "is", "the", "mana", "value", "of", "the", "returned", noun] => *noun,
        ["where", "x", "is", "the", "returned", noun, "mana", "value"] => {
            noun.trim_end_matches("'s").trim_end_matches("’s")
        }
        _ => return None,
    };
    if !matches!(noun, "creature" | "permanent" | "card") {
        return None;
    }
    crate::word_claims::claim_tokens(tail);
    let tag = crate::tag::CompilerCostObjectTag::ReturnToHand.key(0);
    Some(Value::ManaValueOf(Box::new(ChooseSpec::Tagged(tag.into()))))
}

pub fn parse_where_x_is_fixed_plus_reference_value(tokens: &[OwnedLexToken]) -> Option<Value> {
    let captured = etb_grammar::parse_where_x_fixed_plus_reference_tokens(tokens)?;
    let (fixed_value, fixed_used) = parse_number(captured.fixed_tokens)?;
    if fixed_used != captured.fixed_tokens.len() {
        return None;
    }
    let fixed_value = fixed_value as i32;
    if fixed_value < 0 {
        return None;
    }

    let reference_value = {
        let it = || ChooseSpec::Tagged((crate::tag::CompilerReferenceTag::It.bind()).into());
        let value = match captured.reference_kind {
            EtbReferenceValueKind::SacrificedCreaturePower => Value::PowerOf(Box::new(it())),
            EtbReferenceValueKind::SacrificedCreatureToughness => {
                Value::ToughnessOf(Box::new(it()))
            }
            EtbReferenceValueKind::TaggedCreatureManaValue => Value::ManaValueOf(Box::new(it())),
        };
        let refers_to_sacrificed_creature =
            !matches!(
                captured.reference_kind,
                EtbReferenceValueKind::TaggedCreatureManaValue
            ) || tokens.iter().any(|token| token.matches_word("sacrificed"));
        if refers_to_sacrificed_creature {
            value.with_surface_hint(ValueSurfaceHint::SacrificedObject(
                ironsmith_core::SacrificedObjectKind::Creature,
            ))
        } else {
            value
        }
    };

    Some(Value::Add(
        Box::new(Value::Fixed(fixed_value)),
        Box::new(reference_value),
    ))
}

pub fn parse_where_x_life_gained_this_turn_value(tokens: &[OwnedLexToken]) -> Option<Value> {
    if matches!(
        etb_grammar::parse_where_x_player_metric_tokens(tokens),
        Some(WhereXPlayerMetric::LifeGainedByYouThisTurn)
    ) {
        Some(Value::LifeGainedThisTurn(PlayerFilter::You))
    } else {
        None
    }
}

pub fn parse_where_x_life_lost_this_turn_value(tokens: &[OwnedLexToken]) -> Option<Value> {
    match etb_grammar::parse_where_x_player_metric_tokens(tokens) {
        Some(WhereXPlayerMetric::LifeLostByYouThisTurn) => {
            Some(Value::LifeLostThisTurn(PlayerFilter::You))
        }
        Some(WhereXPlayerMetric::LifeLostByOpponentsThisTurn) => {
            Some(Value::LifeLostThisTurn(PlayerFilter::Opponent))
        }
        _ => None,
    }
}

pub fn parse_where_x_opponents_dealt_combat_damage_this_turn_value(
    tokens: &[OwnedLexToken],
) -> Option<Value> {
    if matches!(
        etb_grammar::parse_where_x_player_metric_tokens(tokens),
        Some(WhereXPlayerMetric::OpponentsDealtCombatDamageThisTurn)
    ) {
        Some(Value::CountPlayers(PlayerFilter::Opponent))
    } else {
        None
    }
}

pub fn parse_where_x_noncombat_damage_to_opponents_value(
    tokens: &[OwnedLexToken],
) -> Option<Value> {
    if matches!(
        etb_grammar::parse_where_x_player_metric_tokens(tokens),
        Some(WhereXPlayerMetric::NoncombatDamageDealtToOpponentsThisTurn)
    ) {
        Some(Value::NoncombatDamageDealtToPlayersThisTurn(
            PlayerFilter::Opponent,
        ))
    } else {
        None
    }
}

pub fn parse_where_x_is_aggregate_filter_value(tokens: &[OwnedLexToken]) -> Option<Value> {
    let parsed = etb_grammar::parse_where_x_aggregate_filter_tokens(tokens)?;

    if parsed.aggregate == EtbAggregateKind::Greatest
        && parsed.value_kind == EtbAggregateValueKind::ManaValue
        && let Some(filter) = parse_spell_cast_history_aggregate_filter(parsed.filter_tokens)
    {
        return Some(Value::GreatestManaValue(filter));
    }

    if parsed.aggregate == EtbAggregateKind::Greatest
        && parsed.value_kind == EtbAggregateValueKind::ManaValue
        && let Some(value) =
            parse_where_x_greatest_commander_mana_value_filter(parsed.filter_tokens)
    {
        return Some(value);
    }

    let filter_tokens = parsed.filter_tokens;
    let filter_words = crate::lexer::token_word_refs(filter_tokens);
    let prior_effect_metric = match (parsed.aggregate, parsed.value_kind) {
        (EtbAggregateKind::Total, EtbAggregateValueKind::Power) => {
            ironsmith_core::EffectMetric::TotalPower
        }
        (EtbAggregateKind::Total, EtbAggregateValueKind::Toughness) => {
            ironsmith_core::EffectMetric::TotalToughness
        }
        (EtbAggregateKind::Total, EtbAggregateValueKind::ManaValue) => {
            ironsmith_core::EffectMetric::TotalManaValue
        }
        (EtbAggregateKind::Greatest, EtbAggregateValueKind::Power) => {
            ironsmith_core::EffectMetric::GreatestPower
        }
        (EtbAggregateKind::Greatest, EtbAggregateValueKind::Toughness) => {
            ironsmith_core::EffectMetric::GreatestToughness
        }
        (EtbAggregateKind::Greatest, EtbAggregateValueKind::ManaValue) => {
            ironsmith_core::EffectMetric::GreatestManaValue
        }
    };
    if let Some(value) =
        crate::grammar::shared_util::value_semantics::parse_prior_effect_aggregate_metric_value(
            prior_effect_metric,
            &filter_words,
        )
    {
        return Some(value);
    }
    let has_and_graveyard = etb_grammar::etb_tokens_have_and_graveyard_marker(filter_tokens);
    let should_try_split = has_and_graveyard
        && filter_words
            .iter()
            .any(|word| etb_word_is_any(word, ETB_CONTROL_OWN_WORDS));
    // Demonstratives retain the previously named set (including an attack
    // group); parsing only the noun would widen it to every creature.
    let referenced_set = matches!(filter_words.as_slice(),
        ["those", "creatures" | "permanents" | "cards" | "objects"])
        .then(|| ObjectFilter::tagged(crate::tag::CompilerReferenceTag::It.bind()));
    let mut filter = referenced_set.or_else(|| parse_cast_time_controlled_objects_filter(filter_tokens))
        .or_else(|| {
            if should_try_split {
                let segments = crate::grammar::primitives::split_lexed_slices_on_and(filter_tokens);
                let mut branches = Vec::new();
                for segment in segments {
                    let trimmed = trim_commas(segment);
                    if trimmed.is_empty() {
                        return None;
                    }
                    branches.push(crate::grammar::primitives::probe_shape(
                        parse_object_filter_lexed(&trimmed, false),
                    )?);
                }
                if branches.len() < 2 {
                    return None;
                }
                let mut combined = ObjectFilter::default();
                combined.any_of = branches;
                Some(combined)
            } else {
                None
            }
        })
        .or_else(|| {
            crate::grammar::primitives::probe_shape(parse_object_filter_lexed(filter_tokens, false))
        })?;

    if etb_grammar::etb_tokens_have_sacrificed_marker(filter_tokens) {
        if matches!(filter.zone, Some(Zone::Battlefield)) {
            filter.zone = None;
        }
        if !filter.tagged_constraints.iter().any(|constraint| {
            constraint.tag.as_str() == crate::tag::CompilerReferenceTag::It.as_str()
                && matches!(
                    constraint.relation,
                    crate::filter::TaggedOpbjectRelation::IsTaggedObject
                )
        }) {
            filter
                .tagged_constraints
                .push(crate::filter::TaggedObjectConstraint {
                    tag: (crate::tag::CompilerReferenceTag::It.bind()).into(),
                    relation: crate::filter::TaggedOpbjectRelation::IsTaggedObject,
                });
        }
    }
    if filter_words
        .iter()
        .any(|word| matches!(*word, "permanent" | "permanents"))
        && filter.card_types.is_empty()
        && filter.all_card_types.is_empty()
    {
        filter.card_types = ObjectFilter::permanent_card().card_types.clone();
    }

    match (parsed.aggregate, parsed.value_kind) {
        (EtbAggregateKind::Total, EtbAggregateValueKind::Power) => Some(Value::TotalPower(filter)),
        (EtbAggregateKind::Total, EtbAggregateValueKind::Toughness) => {
            Some(Value::TotalToughness(filter))
        }
        (EtbAggregateKind::Total, EtbAggregateValueKind::ManaValue) => {
            Some(Value::TotalManaValue(filter))
        }
        (EtbAggregateKind::Greatest, EtbAggregateValueKind::Power) => {
            Some(Value::GreatestPower(filter))
        }
        (EtbAggregateKind::Greatest, EtbAggregateValueKind::Toughness) => {
            Some(Value::GreatestToughness(filter))
        }
        (EtbAggregateKind::Greatest, EtbAggregateValueKind::ManaValue) => {
            Some(Value::GreatestManaValue(filter))
        }
    }
}

fn parse_cast_time_controlled_objects_filter(tokens: &[OwnedLexToken]) -> Option<ObjectFilter> {
    const SUFFIX: &[&str] = &["you", "controlled", "as", "you", "cast", "this", "spell"];

    let word_view = crate::grammar::primitives::TokenWordView::new(tokens);
    let words = word_view.to_word_refs();
    let suffix_start = words.len().checked_sub(SUFFIX.len())?;
    if words.get(suffix_start..)? != SUFFIX {
        return None;
    }
    let filter_range = word_view.token_span_for_words(0, suffix_start)?;
    let filter_tokens = trim_commas(&tokens[filter_range]);
    if filter_tokens.is_empty() {
        return None;
    }

    let mut filter =
        crate::grammar::primitives::probe_shape(parse_object_filter_lexed(&filter_tokens, false))?;
    if filter.zone.is_none() {
        filter.zone = Some(Zone::Battlefield);
    }
    if filter.zone != Some(Zone::Battlefield) {
        return None;
    }

    // The result set itself carries caster/controller identity. Avoid the
    // broad object-filter parser's unrelated `cast_by` interpretation of the
    // trailing cast-time clause.
    filter.cast_by = None;
    filter.cast_this_turn = false;
    filter
        .tagged_constraints
        .push(crate::filter::TaggedObjectConstraint {
            tag: (crate::tag::CompilerReferenceTag::CastControlledObjects.bind()).into(),
            relation: crate::filter::TaggedOpbjectRelation::IsTaggedObject,
        });
    Some(filter)
}

/// Turn-history aggregates need the same typed spell filter used by ordinary
/// `spells ... cast this turn` counts, while retaining that the metric is an
/// aggregate rather than the number of matching spells.
fn parse_spell_cast_history_aggregate_filter(
    filter_tokens: &[OwnedLexToken],
) -> Option<ObjectFilter> {
    let Value::SpellsCastThisTurnMatching {
        player,
        mut filter,
        exclude_source,
    } = crate::grammar::shared_util::value_semantics::parse_spells_cast_this_turn_matching_count_value_lexed(
        filter_tokens,
    )?
    else {
        return None;
    };
    if exclude_source {
        return None;
    }

    filter.cast_by = Some(player);
    filter.cast_this_turn = true;

    // A shared trailing "spells" noun makes "instant and sorcery spells" one
    // inclusive domain, not an impossible intersection. Keep that authored
    // conjunction as surface metadata while the branches remain alternatives.
    let words = crate::lexer::token_word_refs(filter_tokens);
    if crate::word_primitives::sequence_occurs(&words, &["and"])
        && !crate::word_primitives::sequence_occurs(&words, &["or"])
        && filter.card_types.len() > 1
        && filter.any_of.is_empty()
    {
        filter.any_of = std::mem::take(&mut filter.card_types)
            .into_iter()
            .map(|card_type| ObjectFilter::default().with_type(card_type))
            .collect();
        filter.set_conjunctive_set_surface(true);
    }

    Some(filter)
}

pub fn parse_where_x_greatest_commander_mana_value_filter(
    commander_tokens: &[OwnedLexToken],
) -> Option<Value> {
    if !etb_grammar::parse_commander_battlefield_or_command_zone_tokens(commander_tokens) {
        return None;
    }

    let mut battlefield_commander = ObjectFilter::default();
    battlefield_commander.zone = Some(Zone::Battlefield);
    battlefield_commander.is_commander = true;
    battlefield_commander.owner = Some(PlayerFilter::You);

    let mut command_zone_commander = battlefield_commander.clone();
    command_zone_commander.zone = Some(Zone::Command);

    let mut combined = ObjectFilter::default();
    combined.any_of = vec![battlefield_commander, command_zone_commander];

    Some(Value::GreatestManaValue(combined))
}

pub fn parse_where_x_is_number_of_differently_named_filter_value(
    tokens: &[OwnedLexToken],
) -> Option<Value> {
    let filter_tokens = etb_grammar::parse_where_x_differently_named_filter_tokens(tokens)?;
    let filter =
        crate::grammar::primitives::probe_shape(parse_object_filter_lexed(filter_tokens, false))?;
    Some(Value::differently_named_objects(filter))
}

pub fn parse_where_x_is_number_of_different_powers_filter_value(
    tokens: &[OwnedLexToken],
) -> Option<Value> {
    let filter_tokens = etb_grammar::parse_where_x_different_powers_filter_tokens(tokens)?;
    let filter =
        crate::grammar::primitives::probe_shape(parse_object_filter_lexed(filter_tokens, false))?;
    Some(Value::DistinctPowers(filter))
}

pub fn parse_where_x_is_greatest_number_of_filter_value(tokens: &[OwnedLexToken]) -> Option<Value> {
    let filter_tokens = etb_grammar::parse_where_x_greatest_number_filter_tokens(tokens)?;
    const SHARED_CREATURE_TYPE_SUFFIX: &[&str] =
        &["that", "have", "a", "creature", "type", "in", "common"];
    let (filter_tokens, shared_creature_type) = if let Some(base_tokens) =
        crate::grammar::primitives::strip_lexed_suffix_phrase(
            filter_tokens,
            SHARED_CREATURE_TYPE_SUFFIX,
        ) {
        (base_tokens, true)
    } else {
        (filter_tokens, false)
    };
    let filter =
        crate::grammar::primitives::probe_shape(parse_object_filter_lexed(filter_tokens, false))?;
    filter.controller.as_ref()?;
    Some(if shared_creature_type {
        Value::GreatestSharedCreatureTypeCount(filter)
    } else {
        Value::GreatestCount(filter)
    })
}

/// Parse a relative selector list whose object domain is authored once before
/// the relative clause, for example:
///
/// `cards in your graveyard that are instant cards, sorcery cards, and/or
/// have an Adventure`
///
/// The ordinary disjunction parser may assign the leading graveyard scope to
/// only the first arm and infer the battlefield for the Adventure arm. That
/// changes both execution and rendering. Factor the explicitly shared domain
/// onto one filter and retain only the typed characteristic alternatives.
fn parse_shared_domain_relative_selector_filter(
    filter_tokens: &[OwnedLexToken],
) -> Option<ObjectFilter> {
    let relative_idx = crate::slice_primitives::select_position(filter_tokens, |token| {
        token.is_word("that") || token.is_word("which")
    })?;
    let base_tokens = trim_commas(&filter_tokens[..relative_idx]);
    let relative_tokens = trim_commas(&filter_tokens[relative_idx + 1..]);
    if base_tokens.is_empty() || relative_tokens.is_empty() {
        return None;
    }

    let relative_words = crate::lexer::token_word_refs(&relative_tokens);
    if relative_words.iter().any(|word| {
        matches!(
            *word,
            "battlefield"
                | "command"
                | "exile"
                | "graveyard"
                | "hand"
                | "library"
                | "control"
                | "controls"
                | "own"
                | "owns"
        )
    }) {
        return None;
    }

    let mut shared =
        crate::grammar::primitives::probe_shape(parse_object_filter_lexed(&base_tokens, false))?;
    if !shared.any_of.is_empty()
        || !shared.card_types.is_empty()
        || !shared.subtypes.is_empty()
        || !shared.has_explicit_card_noun()
        || (shared.zone.is_none() && shared.controller.is_none() && shared.owner.is_none())
    {
        return None;
    }

    let parsed =
        crate::grammar::primitives::probe_shape(parse_object_filter_lexed(filter_tokens, false))?;
    if parsed.any_of.len() < 2 {
        return None;
    }
    let connective = parsed.union_connective();
    let mut outer_remainder = parsed.clone();
    outer_remainder.any_of.clear();
    outer_remainder.union_surface = Default::default();
    outer_remainder.type_or_subtype_union = false;
    if outer_remainder != ObjectFilter::default() {
        return None;
    }

    let mut card_types = Vec::new();
    let mut subtypes = Vec::new();
    for branch in &parsed.any_of {
        if !branch.any_of.is_empty()
            || branch.card_types.len() + branch.subtypes.len() == 0
            || (!branch.all_card_types.is_empty() && branch.all_card_types != branch.card_types)
            || (!branch.all_subtypes.is_empty() && branch.all_subtypes != branch.subtypes)
        {
            return None;
        }
        card_types.extend(branch.card_types.iter().copied());
        subtypes.extend(branch.subtypes.iter().copied());

        let mut remainder = branch.clone();
        remainder.zone = None;
        remainder.controller = None;
        remainder.owner = None;
        remainder.single_graveyard = false;
        remainder.card_types.clear();
        remainder.all_card_types.clear();
        remainder.subtypes.clear();
        remainder.all_subtypes.clear();
        remainder.type_or_subtype_union = false;
        remainder.union_surface = Default::default();
        if remainder != ObjectFilter::default() {
            return None;
        }
    }
    card_types.dedup();
    subtypes.dedup();
    if card_types.len() + subtypes.len() < 2 {
        return None;
    }

    shared.card_types = card_types;
    shared.subtypes = subtypes;
    shared.type_or_subtype_union = !shared.card_types.is_empty() && !shared.subtypes.is_empty();
    shared.set_union_connective(connective);
    Some(shared)
}

#[path = "etb_static_lines/where_x_count_readings.rs"]
mod where_x_count_readings;

pub fn parse_where_x_is_number_of_filter_value(tokens: &[OwnedLexToken]) -> Option<Value> {
    let words = crate::lexer::token_word_refs(tokens);
    // "where X is the number of opponents being attacked" (Dimir
    // Strandcatcher): the defending players of this combat (CR 506.2).
    let counted = words
        .strip_prefix(&["where", "x", "is"][..])
        .unwrap_or(&words);
    if matches!(
        counted,
        ["the", "number", "of", "opponents" | "players", "being", "attacked"]
            | ["the", "number", "of", "opponents" | "players", "youre" | "you're", "attacking"]
    ) {
        // The whole value phrase is the one compared above.
        crate::word_claims::claim_words(&words);
        return Some(Value::PlayersBeingAttacked);
    }
    // "where X is the number of opponents who voted for a choice you
    // [didn't] vote for" (Erestor of the Council): the vote-relation player
    // groups bound by a finished vote (CR 701.38).
    {
        let joined = counted.join(" ").replace('\'', "");
        let tag = match joined.as_str() {
            "the number of opponents who voted for a choice you voted for" => {
                Some(crate::tag::CompilerReferenceTag::VotedWithYou)
            }
            "the number of opponents who voted for a choice you didnt vote for"
            | "the number of opponents who voted for a choice you didn t vote for"
            | "the number of opponents who voted for a choice you did not vote for" => {
                Some(crate::tag::CompilerReferenceTag::VotedAgainstYou)
            }
            _ => None,
        };
        if let Some(tag) = tag {
            // Compared on a joined copy; the words themselves are these.
            crate::word_claims::claim_words(&words);
            return Some(Value::CountPlayers(PlayerFilter::TaggedPlayer(tag.bind().into())));
        }
    }
    // "the number of time counters among permanents you control" (Kate
    // Stewart) counts counters, not the objects that carry them. The broad
    // `number of <filter>` capture would keep only the trailing object
    // scope, so leave the counter aggregate to the typed value grammar.
    if crate::word_primitives::sequence_occurs(&words, &["counters", "among"])
        || crate::word_primitives::sequence_occurs(&words, &["counter", "among"])
    {
        return None;
    }
    if words.iter().any(|word| matches!(*word, "plus" | "minus"))
        || crate::word_primitives::sequence_occurs(&words, &["in", "excess", "of"])
    {
        // This helper owns only a complete `number of ...` term. Let the
        // arithmetic value-expression parser consume authored tails such as
        // `twice the number of age counters ... minus 2`; otherwise the broad
        // filter capture can absorb the suffix and silently drop the offset.
        return None;
    }
    // The broad `number of <filter>` shape deliberately recovers the final
    // object scope. For `number of abilities from among ... found among
    // creatures`, that means it can reduce the expression to merely the
    // creature count before the dedicated aggregate sees it. Claim the exact
    // typed ability-list suffix first.
    if let Some(ability_word) = crate::word_primitives::find_any_phrase_start(
        &words,
        &[&["number", "of", "ability"], &["number", "of", "abilities"]],
    )
    .map(|(_, index)| index + 2)
        && let Some((token_index, _)) = crate::lexer::parser_token_word_positions(tokens)
            .into_iter()
            .nth(ability_word)
        && let Some(value) = parse_static_abilities_among_scope_value(&tokens[token_index..])
    {
        return Some(value);
    }
    let captured = etb_grammar::parse_where_x_number_of_filter_tokens(tokens)?;

    if etb_grammar::etb_tokens_have_common_creature_type_value(tokens) {
        return None;
    }

    let multiplier = captured.multiplier;
    let mut filter_tokens = captured.filter_tokens;
    let filter_words = crate::lexer::token_word_refs(filter_tokens);
    if filter_words.len() == 4
        && crate::word_primitives::parse_any_sequence_prefix(
            &filter_words,
            &[
                &["color", "that"],
                &["color", "the"],
                &["colors", "that"],
                &["colors", "the"],
            ],
        )
        && crate::word_primitives::parse_any_sequence_suffix(&filter_words, &[&["was"], &["were"]])
    {
        // This is a characteristic aggregate over a remembered object, not
        // the cardinality of an object filter. Let the typed where-X grammar
        // lower it to `ColorsAmong(tagged-object)` instead of counting a
        // battlefield creature parsed from the middle of the phrase.
        return None;
    }
    if let Some(as_cast_index) = crate::word_primitives::parse_sequence_start(
        &filter_words,
        &["as", "you", "cast", "this", "spell"],
    ) {
        filter_tokens = &filter_tokens[..as_cast_index];
    }
    let filter_words = crate::lexer::token_word_refs(filter_tokens);
    if crate::word_primitives::parse_choice_sequence_complete(
        &filter_words,
        &[
            &["time", "times"],
            &["this", "it"],
            &["spell", "creature", "permanent", "card"],
            &["was"],
            &[crate::keyword_forms::KICKED],
        ],
    ) || crate::word_primitives::parse_choice_sequence_complete(
        &filter_words,
        &[&["time", "times"], &["this", "it"], &["was"], &[crate::keyword_forms::KICKED]],
    ) {
        return Some(scale_where_x_number_value(Value::KickCount, multiplier));
    }
    if crate::word_primitives::parse_choice_sequence_complete(
        &filter_words,
        &[
            &["time", "times"],
            &["this", "it"],
            &["creature", "permanent"],
            &["has"],
            &["mutated"],
        ],
    ) || crate::word_primitives::parse_choice_sequence_complete(
        &filter_words,
        &[&["time", "times"], &["this", "it"], &["has"], &["mutated"]],
    ) {
        return Some(scale_where_x_number_value(
            Value::SourceMutationCount,
            multiplier,
        ));
    }
    let input = where_x_count_readings::CountedFilter {
        tokens: filter_tokens,
        filter_words: &filter_words,
        multiplier,
    };
    match where_x_count_readings::read(&input) {
        ParseOutcome::Match(matched) => return Some(matched.value.value),
        ParseOutcome::NoMatch => {}
        ParseOutcome::Error(_) => return None,
    }
    // The word view drops commas, so "Crabs, Lobsters, and/or Trilobites"
    // would read as "crabs lobsters and/or trilobites", whose adjacent
    // subtypes are one conjunctive selector. A comma list reads lexed.
    if filter_tokens
        .iter()
        .any(|token| token.kind == crate::lexer::TokenKind::Comma)
        && let Some(filter) =
            crate::grammar::primitives::probe_shape(parse_object_filter_lexed(filter_tokens, false))
    {
        return Some(scale_where_x_number_value(Value::Count(filter), multiplier));
    }
    let mut for_each_words = vec!["for", "each"];
    for_each_words.extend(filter_words.iter().copied());
    if let Some((value, used)) =
        crate::grammar::shared_util::count_shapes::parse_for_each_count_value_words(&for_each_words)
        && used == for_each_words.len()
    {
        return Some(scale_where_x_number_value(value, multiplier));
    }
    let filter =
        crate::grammar::primitives::probe_shape(parse_object_filter_lexed(filter_tokens, false))?;
    Some(scale_where_x_number_value(Value::Count(filter), multiplier))
}

pub fn parse_static_abilities_among_scope_value(filter_tokens: &[OwnedLexToken]) -> Option<Value> {
    let parsed = etb_grammar::parse_etb_static_abilities_among_scope_tokens(filter_tokens)?;
    let ability_ids = etb_grammar::parse_etb_static_ability_ids_tokens(parsed.ability_tokens)?;

    let filter = crate::grammar::primitives::probe_shape(parse_object_filter_lexed(
        parsed.scope_tokens,
        false,
    ))?;
    Some(Value::StaticAbilitiesAmong {
        filter,
        abilities: ability_ids,
    })
}

fn parse_among_types_scope_value(filter_tokens: &[OwnedLexToken]) -> Option<Value> {
    let parsed = etb_grammar::parse_etb_among_scope_tokens(filter_tokens)?;
    let filter = crate::grammar::primitives::probe_shape(parse_object_filter_lexed(
        parsed.scope_tokens,
        false,
    ))?;
    match parsed.metric {
        EtbAmongMetric::BasicLandTypesAmong => Some(Value::BasicLandTypesAmong(filter)),
        EtbAmongMetric::CreatureTypesAmong => Some(Value::CreatureTypesAmong(filter)),
        EtbAmongMetric::ColorsAmong => Some(Value::ColorsAmong(filter)),
        EtbAmongMetric::CardTypesAmongCards | EtbAmongMetric::CardTypesAmong => None,
    }
}

fn scale_where_x_number_value(value: Value, multiplier: i32) -> Value {
    if multiplier == 1 {
        return value;
    }
    match value {
        Value::Count(filter) => Value::CountScaled(filter, multiplier),
        Value::CountScaled(filter, factor) => Value::CountScaled(filter, factor * multiplier),
        other => Value::Scaled(Box::new(other), multiplier),
    }
}

pub fn parse_where_x_is_fixed_plus_number_of_filter_value(
    tokens: &[OwnedLexToken],
) -> Option<Value> {
    let captured = etb_grammar::parse_where_x_fixed_plus_number_of_filter_tokens(tokens)?;
    let (fixed_value, fixed_used) = parse_number(captured.fixed_tokens)?;
    if fixed_used != captured.fixed_tokens.len() {
        return None;
    }
    let filter_tokens = captured.filter_tokens;
    let filter_words = crate::lexer::token_word_refs(filter_tokens);
    if let Some(player) =
        crate::grammar::shared_util::value_helper_shapes::parse_party_size_player(&filter_words)
    {
        return Some(Value::Add(
            Box::new(Value::Fixed(fixed_value as i32)),
            Box::new(Value::PartySize(player)),
        ));
    }
    if let Some(counter_value) =
        etb_grammar::parse_number_of_counters_on_source_value_tokens(filter_tokens)
    {
        return Some(Value::Add(
            Box::new(Value::Fixed(fixed_value as i32)),
            Box::new(counter_value),
        ));
    }
    if let Some(value) = parse_aggregate_scope_value_lexed(filter_tokens) {
        return Some(Value::Add(
            Box::new(Value::Fixed(fixed_value as i32)),
            Box::new(value),
        ));
    }
    // "2 plus the number of cards in your graveyard that are instant cards,
    // sorcery cards, and/or have an Adventure" (Frantic Firebolt): the
    // relative selector list shares the authored graveyard domain.
    if let Some(filter) = parse_shared_domain_relative_selector_filter(filter_tokens) {
        return Some(Value::Add(
            Box::new(Value::Fixed(fixed_value as i32)),
            Box::new(Value::Count(filter)),
        ));
    }
    // "one plus the number of opponents who control an artifact" (Journey
    // On): the counted noun is a player group; never collapse it to a
    // count of the controlled objects.
    if let Some(value) =
        crate::grammar::values::parse_players_who_control_more_than_you_value_lexed(filter_tokens)
    {
        return Some(Value::Add(
            Box::new(Value::Fixed(fixed_value as i32)),
            Box::new(value),
        ));
    }
    let filter =
        crate::grammar::primitives::probe_shape(parse_object_filter(filter_tokens, false))?;
    Some(Value::Add(
        Box::new(Value::Fixed(fixed_value as i32)),
        Box::new(Value::Count(filter)),
    ))
}


pub fn parse_where_x_is_sum_of_number_of_filter_values(tokens: &[OwnedLexToken]) -> Option<Value> {
    let words = parser_token_word_refs(tokens);
    let plus_idx = crate::word_primitives::parse_sequence_start(&words, &["plus"])?;
    let prefix = tokens.get(..3)?;
    if !crate::word_primitives::parse_sequence_complete(
        &parser_token_word_refs(prefix),
        &["where", "x", "is"],
    ) {
        return None;
    }
    let left_tokens = trim_commas(tokens.get(..plus_idx)?);
    let right_body = trim_commas(tokens.get(plus_idx + 1..)?);
    if right_body.is_empty() {
        return None;
    }
    let left = parse_where_x_is_number_of_filter_value(&left_tokens)?;
    let mut right_tokens = prefix.to_vec();
    right_tokens.extend_from_slice(&right_body);
    let right = parse_where_x_is_number_of_filter_value(&right_tokens)?;
    Some(Value::Add(Box::new(left), Box::new(right)))
}

pub fn parse_where_x_is_number_of_filter_plus_or_minus_fixed_value(
    tokens: &[OwnedLexToken],
) -> Option<Value> {
    let captured = etb_grammar::parse_where_x_number_of_filter_offset_tokens(tokens)?;
    let filter_tokens = trim_commas(captured.filter_tokens);
    let filter_words = crate::lexer::token_word_refs(&filter_tokens);
    let count_value = if let Some(player) =
        crate::grammar::shared_util::value_helper_shapes::parse_party_size_player(&filter_words)
    {
        Value::PartySize(player)
    } else if let Some(value) = crate::grammar::shared_util::count_shapes::parse_cards_drawn_count_words(&filter_words) {
        value
    } else if etb_grammar::etb_tokens_have_your_hand_count_value(&filter_tokens) {
        Value::CardsInHand(PlayerFilter::You)
    } else {
        let filter =
            crate::grammar::primitives::probe_shape(parse_object_filter(&filter_tokens, false))?;
        Value::Count(filter)
    };

    let offset_tokens = trim_commas(captured.offset_tokens);
    let (offset_value, used) = parse_number(&offset_tokens)?;
    let trailing_words = crate::lexer::token_word_refs(&offset_tokens[used..]);
    if !trailing_words.is_empty() {
        return None;
    }

    let signed_offset = match captured.operator {
        EtbNumberOffsetOperator::Plus => offset_value as i32,
        EtbNumberOffsetOperator::Minus => -(offset_value as i32),
    };
    Some(Value::Add(
        Box::new(count_value),
        Box::new(Value::Fixed(signed_offset)),
    ))
}

pub fn parse_enters_tapped_for_filter_line(
    tokens: &[OwnedLexToken],
) -> Result<Option<StaticAbility>, CardTextError> {
    // A permission plus its "if you cast this way" entry rider is scoped
    // to that permission. It must not also become an unrestricted ETB rule.
    if matches!(parse_play_from_permission_with_enter_tapped_this_way_line(tokens), Ok(Some(_))) {
        return Ok(None);
    }
    // Both complete readers describe the same unfiltered replacement. Keep
    // one canonical payload instead of competing AllPermanents/Filter forms.
    if is_permanents_enter_tapped_line_lexed(tokens) {
        return parse_permanents_enter_tapped_line(tokens);
    }
    let clause_words = crate::lexer::token_word_refs(tokens);
    // "You may have this land enter tapped. If you do, ..." (Mariposa
    // Military Base) is an optional entry program for the source itself,
    // not a rule that makes every matching permanent enter tapped.
    if clause_words.starts_with(&["you", "may", "have"]) && !clause_words.contains(&"copy") {
        return Ok(None);
    }
    // A resolving "... enter tapped this turn" sentence establishes a
    // temporary replacement rule. It is not a static ability of the spell
    // card itself, so leave the explicitly turn-scoped form to the effect
    // sentence dispatcher.
    if crate::word_primitives::parse_sequence_suffix(&clause_words, &["tapped", "this", "turn"]) {
        return Ok(None);
    }
    // A resolution procedure can end with "They enter tapped" (for example,
    // a face-down pile that is later cloaked).  Its leading action is not an
    // ETB static ability, even though the broad entry-shape grammar can see
    // the same noun phrase.  Leave effect-led lines to the effect dispatcher.
    if clause_words.first().is_some_and(|word| *word == "exile") {
        return Ok(None);
    }
    if clause_words
        .first()
        .is_some_and(|word| etb_word_is_any(word, ETB_TRIGGER_INTRO_WORDS))
    {
        return Ok(None);
    }
    if etb_starts_with_trigger_intro_after_label(tokens) {
        return Ok(None);
    }
    if is_negated_untap_clause(&clause_words) {
        if etb_grammar::etb_tokens_have_entry_verb(tokens)
            && etb_grammar::etb_tokens_have_tapped_marker(tokens)
        {
            return Err(CardTextError::ParseError(format!(
                "unsupported mixed enters-tapped and negated-untap clause (clause: '{}')",
                clause_words.join(" ")
            )));
        }
        return Ok(None);
    }
    if etb_grammar::etb_tokens_have_unless_marker(tokens) {
        return Ok(None);
    }
    let Some(entry_clause) = etb_grammar::parse_entry_filter_tokens(tokens) else {
        return Ok(None);
    };
    if !etb_grammar::etb_tokens_have_tapped_marker(entry_clause.tail_tokens) {
        return Ok(None);
    }
    if LexedClause::new(tokens)
        .token(0)
        .is_some_and(|token| etb_token_word_is(token, ETB_THIS_WORD))
    {
        return Ok(None);
    }
    if etb_grammar::etb_tokens_have_copy_marker(tokens) {
        return Err(CardTextError::ParseError(format!(
            "unsupported enters-as-copy replacement clause (clause: '{}') [rule=enters-as-copy]",
            clause_words.join(" ")
        )));
    }
    let before_enter = entry_clause.filter_tokens;
    // The rule is reachable from any subject head, so a bare pronoun
    // ("It enters tapped", "They enter tapped") must stay with the source
    // and resolution-sentence grammars instead of falling back to the
    // source-ETB replacement below.
    if matches!(
        crate::lexer::token_word_refs(before_enter).as_slice(),
        ["it"] | ["they"]
    ) {
        return Ok(None);
    }
    let before_word_len = LexedClause::new(before_enter).word_len();
    let played_suffix = etb_grammar::parse_etb_played_by_opponent_suffix_tokens(before_enter);
    let controller_override = played_suffix.map(|_| PlayerFilter::Opponent);
    let filter_tokens = played_suffix
        .map(|parsed| parsed.filter_tokens)
        .unwrap_or(before_enter);
    let mut filter = match parse_object_filter(filter_tokens, false) {
        Ok(filter) => filter,
        Err(_) if played_suffix.is_none() && before_word_len > 0 => {
            return Ok(Some(StaticAbility::enters_tapped_ability()));
        }
        Err(err) => return Err(err),
    };
    // "Each creature without mana value of the chosen quality enters tapped"
    // (Ashling's Prerogative): keep the authored singular "each" subject.
    if filter_tokens.first().is_some_and(|token| token.is_word("each")) {
        filter.set_set_quantifier_surface(Some(ironsmith_core::SetQuantifierSurface::Each));
    }
    if controller_override.is_none() && filter.source {
        return Ok(Some(StaticAbility::enters_tapped_ability()));
    }
    if let Some(controller) = controller_override {
        filter.controller = Some(controller);
    }
    if let Some(played_suffix) = played_suffix {
        let surface = match played_suffix.kind {
            etb_grammar::EtbPlayedByOpponentKind::YourOpponents => {
                ironsmith_core::PlayedByOpponentSurface::YourOpponents
            }
            etb_grammar::EtbPlayedByOpponentKind::AnOpponent => {
                ironsmith_core::PlayedByOpponentSurface::AnOpponent
            }
            etb_grammar::EtbPlayedByOpponentKind::Opponents => {
                ironsmith_core::PlayedByOpponentSurface::Opponents
            }
        };
        filter.set_played_by_opponent_surface(surface);
    }
    Ok(Some(StaticAbility::enters_tapped_for_filter(filter)))
}

pub fn parse_enters_untapped_for_filter_line(
    tokens: &[OwnedLexToken],
) -> Result<Option<StaticAbility>, CardTextError> {
    let clause_words = crate::lexer::token_word_refs(tokens);
    if clause_words
        .first()
        .is_some_and(|word| etb_word_is_any(word, ETB_TRIGGER_INTRO_WORDS))
    {
        return Ok(None);
    }
    if etb_starts_with_trigger_intro_after_label(tokens) {
        return Ok(None);
    }
    if etb_grammar::etb_tokens_have_unless_marker(tokens)
        || LexedClause::new(tokens)
            .token(0)
            .is_some_and(|token| etb_token_word_is(token, ETB_THIS_WORD))
    {
        return Ok(None);
    }

    let Some(entry_clause) = etb_grammar::parse_entry_filter_tokens(tokens) else {
        return Ok(None);
    };
    if !etb_grammar::etb_tokens_have_untapped_marker(entry_clause.tail_tokens) {
        return Ok(None);
    }

    let before_enter = entry_clause.filter_tokens;
    if before_enter.is_empty() {
        return Ok(None);
    }
    // Reachable from any subject head: an unparseable subject is not this
    // rule's line, so decline rather than report a filter error.
    let Ok(filter) = parse_object_filter(before_enter, false) else {
        return Ok(None);
    };
    Ok(Some(StaticAbility::enters_untapped_for_filter(filter)))
}

pub fn parse_x_at_most_enters_tapped_line(
    tokens: &[OwnedLexToken],
) -> Result<Option<StaticAbility>, CardTextError> {
    let Some(leading_if) = crate::grammar::static_line_support::parse_leading_if_clause(tokens)
    else {
        return Ok(None);
    };
    let condition_tokens = trim_edge_punctuation(leading_if.condition_tokens);
    let Some(EntersWithCounterConditionShape::XValueAtLeast(amount_tokens)) =
        etb_grammar::parse_enters_with_counter_condition_shape_tokens(&condition_tokens)
    else {
        return Ok(None);
    };
    let Some((comparison, used)) = crate::grammar::primitives::probe_shape(
        parse_quantity_comparison_prefix(amount_tokens, false, false, "conditional tapped entry"),
    ) else {
        return Ok(None);
    };
    if used != amount_tokens.len() {
        return Ok(None);
    }
    let Some(maximum) = crate::util::comparison_to_strict_at_most_threshold(&comparison) else {
        return Ok(None);
    };

    let remainder = trim_edge_punctuation(leading_if.remainder_tokens);
    let Some(entry_clause) = etb_grammar::parse_entry_filter_tokens(&remainder) else {
        return Ok(None);
    };
    if !etb_grammar::etb_tokens_have_tapped_marker(entry_clause.tail_tokens) {
        return Ok(None);
    }
    // "it" / "this creature": the entering subject is the source itself.
    let subject_words = crate::lexer::token_word_refs(entry_clause.filter_tokens);
    if subject_words == ["it"] || crate::util::is_source_reference_words(&subject_words) {
        crate::word_claims::claim_tokens(entry_clause.filter_tokens);
    }

    // The authored leading "If X is N or less" is the negation of the
    // executable "unless X is N+1 or more" gate; keep its surface.
    Ok(Some(StaticAbility::enters_tapped_if_not_condition(
        PredicateAst::XValueAtLeast(maximum.saturating_add(1)),
        format!("If X is {maximum} or less, it enters tapped"),
    )))
}

pub fn parse_as_enters_reveal_from_hand_line(
    tokens: &[OwnedLexToken],
) -> Result<Option<StaticAbility>, CardTextError> {
    let trimmed = trim_edge_punctuation(tokens);
    let Some(parsed) = etb_grammar::parse_as_enters_reveal_from_hand_tokens(&trimmed) else {
        return Ok(None);
    };
    let reveal_filter_tokens = trim_edge_punctuation(parsed.reveal_filter_tokens);
    if reveal_filter_tokens.is_empty() {
        return Ok(None);
    }

    let (count, count_used) = parse_choice_count_token_prefix_consumed(&reveal_filter_tokens)
        .unwrap_or((crate::effect::ChoiceCount::exactly(1), 0));
    let filter_tokens = trim_edge_punctuation(&reveal_filter_tokens[count_used..]);
    if filter_tokens.is_empty() {
        return Err(CardTextError::ParseError(format!(
            "missing reveal filter in as-enters reveal clause (clause: '{}')",
            parser_token_word_refs(tokens).join(" ")
        )));
    }
    let mut filter = parse_object_filter(&filter_tokens, false)?;
    filter.zone = Some(Zone::Hand);

    // "As this land enters": the kind noun names the source itself.
    if let [kind] = crate::lexer::token_word_refs(parsed.source_kind_tokens).as_slice()
        && (crate::util::parse_card_type(kind).is_some() || matches!(*kind, "permanent" | "card"))
    {
        crate::word_claims::claim_tokens(parsed.source_kind_tokens);
    }
    let source_subject = if !parsed.source_kind_tokens.is_empty() {
        {
            let words = crate::lexer::token_word_refs(parsed.source_kind_tokens);
            if words.is_empty() {
                "this".to_string()
            } else {
                format!("this {}", words.join(" "))
            }
        }
    } else {
        "this".to_string()
    };
    let reveal_filter_text = parser_token_word_refs(&reveal_filter_tokens).join(" ");
    Ok(Some(StaticAbility::reveal_from_hand_as_enters(
        filter,
        count,
        true,
        format!("As {source_subject} enters, you may reveal {reveal_filter_text} from your hand"),
    )))
}

/// "As this land enters, you may behold a Jace. If you don't, this land
/// enters tapped." (Theorist's Sanctum): beholding (CR 701.66) is choosing a
/// matching permanent you control or revealing a matching card from your
/// hand, so the land enters untapped exactly when either exists. The line is
/// a two-sentence compound like the reveal lands, so the compound reader
/// (`parse_reveal_card_or_enter_tapped_line`) consults this first.
pub(crate) fn parse_behold_or_enters_tapped_line(tokens: &[OwnedLexToken]) -> Option<StaticAbility> {
    let without_reminder = tokens
        .iter()
        .position(|token| token.kind == crate::lexer::TokenKind::LParen)
        .map_or(tokens, |paren| &tokens[..paren]);
    let behold_words = parser_token_word_refs(without_reminder);
    let [
        "as", "this", "land", "enters", "you", "may", "behold", "a" | "an", subtype_word,
        "if", "you", "dont" | "don't", "this", "land", "enters", "tapped",
    ] = behold_words.as_slice()
    else {
        return None;
    };
    let subtype = crate::util::parse_subtype_flexible(subtype_word)?;
    // Both sentences were matched word for word above.
    crate::word_claims::claim_words(&behold_words);
    let mut in_hand = ObjectFilter::default();
    in_hand.subtypes.push(subtype);
    let mut controlled = ObjectFilter::default().in_zone(Zone::Battlefield);
    controlled.subtypes.push(subtype);
    let subtype_name = subtype.to_string();
    let article = if subtype_name
        .chars()
        .next()
        .is_some_and(|ch| "AEIOUaeiou".contains(ch))
    {
        "an"
    } else {
        "a"
    };
    Some(StaticAbility::enters_tapped_unless_condition(
        PredicateAst::Or(
            Box::new(PredicateAst::YouHaveCardInHandMatching(in_hand)),
            Box::new(PredicateAst::YouControl(controlled)),
        ),
        format!(
            "As this land enters, you may behold {article} {subtype_name}. If you don't, this land enters tapped"
        ),
    ))
}

pub fn parse_reveal_from_hand_or_enters_tapped_line(
    tokens: &[OwnedLexToken],
) -> Result<Option<StaticAbility>, CardTextError> {
    let clause_words = crate::lexer::token_word_refs(tokens);
    if etb_grammar::parse_as_this_land_enters_prefix_tokens(tokens).is_none() {
        return Ok(None);
    }
    if let Some(ability) = parse_behold_or_enters_tapped_line(tokens) {
        return Ok(Some(ability));
    }
    if !etb_grammar::etb_tokens_have_reveal_from_hand_marker(tokens) {
        return Ok(None);
    }

    let Some(reveal_filter_tokens) = etb_grammar::parse_reveal_from_hand_filter_tokens(tokens)
    else {
        return Err(CardTextError::ParseError(format!(
            "unsupported reveal source in land ETB reveal clause (clause: '{}')",
            clause_words.join(" ")
        )));
    };
    let reveal_filter_tokens = trim_edge_punctuation(reveal_filter_tokens);
    if reveal_filter_tokens.is_empty() {
        return Err(CardTextError::ParseError(format!(
            "missing reveal filter in land ETB reveal clause (clause: '{}')",
            clause_words.join(" ")
        )));
    }
    let mut reveal_filter = parse_object_filter(&reveal_filter_tokens, false)?;
    reveal_filter.zone = None;
    let reveal_condition = PredicateAst::YouHaveCardInHandMatching(reveal_filter);

    // Pattern A: "... If you don't, this land enters tapped."
    if let Some(if_you_dont_tail) = etb_grammar::find_if_you_dont_tail_tokens(tokens) {
        if etb_grammar::parse_land_reveal_trailing_tapped_prefix_tokens(if_you_dont_tail).is_none()
        {
            return Err(CardTextError::ParseError(format!(
                "unsupported land ETB reveal trailing clause (clause: '{}')",
                clause_words.join(" ")
            )));
        }
        parser_trace("parse_static:land-reveal-or-enter-tapped:matched", tokens);
        return Ok(Some(StaticAbility::enters_tapped_unless_condition(
            reveal_condition,
            clause_words.join(" "),
        )));
    }

    // Pattern B: "... This land enters tapped unless you revealed ... this way or you control ..."
    let condition_clause = etb_grammar::parse_enters_tapped_unless_condition_tokens(tokens);
    if condition_clause.is_none() {
        if etb_grammar::etb_tokens_have_unless_marker(tokens) {
            return Err(CardTextError::ParseError(format!(
                "unsupported land ETB reveal unless-prefix (clause: '{}')",
                clause_words.join(" ")
            )));
        }
        return Ok(None);
    }

    let mut condition = reveal_condition;
    if let Some(condition_clause) = condition_clause
        && etb_grammar::etb_tokens_have_or_marker(condition_clause)
    {
        let Some(parsed_condition) = parse_revealed_this_way_or_control_condition(condition_clause)
        else {
            return Err(CardTextError::ParseError(format!(
                "unsupported control condition in land ETB reveal clause (clause: '{}')",
                clause_words.join(" ")
            )));
        };
        condition = parsed_condition;
    }

    // "This land enters tapped unless": the entry the condition gates.
    if let Some(at) = tokens.windows(5).position(|window| {
        window
            .iter()
            .map(|token| token.as_word())
            .eq(["this", "land", "enters", "tapped", "unless"].map(Some))
    }) {
        crate::word_claims::claim_tokens(&tokens[at..at + 5]);
    }
    parser_trace("parse_static:land-reveal-or-enter-tapped:matched", tokens);
    Ok(Some(StaticAbility::enters_tapped_unless_condition(
        condition,
        clause_words.join(" "),
    )))
}

fn parse_revealed_this_way_or_control_condition(
    condition_tokens: &[OwnedLexToken],
) -> Option<PredicateAst> {
    let parsed = etb_grammar::parse_revealed_this_way_or_control_tokens(condition_tokens)?;
    let reveal_filter_tokens = trim_edge_punctuation(parsed.reveal_filter_tokens);
    if reveal_filter_tokens.is_empty() {
        return None;
    }
    let mut reveal_filter =
        crate::grammar::primitives::probe_shape(parse_object_filter(&reveal_filter_tokens, false))?;
    reveal_filter.zone = None;

    let control_tokens = trim_edge_punctuation(parsed.control_condition_tokens);
    let control_condition = crate::grammar::conditions::parse_control_condition(
        &control_tokens,
        crate::grammar::conditions::ControlConditionOptions {
            allow_that_player: false,
            allow_opponent_players: false,
            allow_defending_player: false,
            bind_filter_controller_to_subject: false,
            allow_different_powers_tail: false,
            default_filter_zone: Some(Zone::Battlefield),
        },
    )?;
    if control_condition.player_filter != Some(PlayerFilter::You)
        || control_condition
            .at_least_count()
            .is_none_or(|count| count > 1)
    {
        return None;
    }

    Some(PredicateAst::Or(
        Box::new(PredicateAst::YouHaveCardInHandMatching(reveal_filter)),
        Box::new(PredicateAst::YouControl(control_condition.filter)),
    ))
}

fn captured_enters_tapped_unless_control_quantity_static_ability(
    control_condition: &crate::grammar::conditions::ControlConditionAst,
) -> Option<StaticAbility> {
    let mut filter = control_condition.filter.clone();
    filter.zone = None;

    let normalize_template = |mut filter: ObjectFilter| {
        filter.zone = None;
        filter
    };
    let other_lands = normalize_template(
        ObjectFilter::land()
            .controlled_by(PlayerFilter::You)
            .other(),
    );
    let basic_lands = normalize_template(
        ObjectFilter::land()
            .controlled_by(PlayerFilter::You)
            .with_supertype(Supertype::Basic),
    );

    match (control_condition.comparison, filter) {
        (crate::effect::Comparison::GreaterThanOrEqual(2), filter) if filter == other_lands => {
            Some(StaticAbility::enters_tapped_unless_control_two_or_more_other_lands())
        }
        (crate::effect::Comparison::LessThanOrEqual(2), filter) if filter == other_lands => {
            Some(StaticAbility::enters_tapped_unless_control_two_or_fewer_other_lands())
        }
        (crate::effect::Comparison::GreaterThanOrEqual(2), filter) if filter == basic_lands => {
            Some(StaticAbility::enters_tapped_unless_control_two_or_more_basic_lands())
        }
        _ => None,
    }
}

fn parse_enters_tapped_unless_control_quantity_static_ability(
    condition_tokens: &[OwnedLexToken],
    display: String,
) -> Option<StaticAbility> {
    let condition_words = crate::lexer::token_word_refs(condition_tokens);
    let control_condition = crate::grammar::conditions::parse_control_condition(
        condition_tokens,
        crate::grammar::conditions::ControlConditionOptions {
            allow_that_player: false,
            allow_opponent_players: false,
            allow_defending_player: false,
            bind_filter_controller_to_subject: true,
            allow_different_powers_tail: false,
            default_filter_zone: Some(Zone::Battlefield),
        },
    )?;
    if control_condition.quantity_token_count == 0 {
        return None;
    }
    if let Some(ability) =
        captured_enters_tapped_unless_control_quantity_static_ability(&control_condition)
    {
        return Some(ability);
    }

    let mut filter = control_condition.filter;
    if filter.zone.is_none() {
        filter.zone = Some(Zone::Battlefield);
    }
    let condition = PredicateAst::CountComparison {
        count: AnthemCountExpression::MatchingFilter(filter),
        comparison: control_condition.comparison,
        display: Some(condition_words.join(" ")),
    };
    Some(StaticAbility::enters_tapped_unless_condition(
        condition, display,
    ))
}

#[cfg(test)]
mod etb_enters_tapped_with_counters_tests {
    use super::*;

    #[test]
    fn optional_conjunction_keeps_both_entry_effects_under_one_reader() {
        for text in [
            "This artifact enters tapped and with three charge counters on it.",
            "This artifact enters tapped with three charge counters on it.",
        ] {
            let tokens = crate::lexer::lex_line(text, 0).unwrap();
            let both = parse_enters_tapped_with_counters_line(&tokens).unwrap().unwrap();
            assert_eq!(both.len(), 2);
            assert!(parse_enters_with_counters_line(&tokens).unwrap().is_none());
        }
    }

    #[test]
    fn unfiltered_entry_reader_has_the_same_canonical_payload() {
        let tokens = crate::lexer::lex_line("Permanents enter tapped.", 0).unwrap();
        assert_eq!(parse_enters_tapped_for_filter_line(&tokens).unwrap(),
            parse_permanents_enter_tapped_line(&tokens).unwrap());
        let filtered = crate::lexer::lex_line("Artifacts your opponents control enter tapped.", 0).unwrap();
        assert!(parse_permanents_enter_tapped_line(&filtered).unwrap().is_none());
        assert!(parse_enters_tapped_for_filter_line(&filtered).unwrap().is_some());
    }

    #[test]
    fn enters_tapped_with_counters_uses_capture_parser() {
        let tokens = crate::lexer::lex_line(
            "this creature enters tapped with one +1/+1 counter on it.",
            0,
        )
        .expect("lex");

        let captured = etb_grammar::parse_enters_tapped_with_counters_clause_tokens(&tokens)
            .expect("capture parser should recognize tapped-with-counters clause");
        assert_eq!(
            LexedClause::new(captured.subject_tokens).word_refs(),
            ["this", "creature"]
        );
        assert!(
            LexedClause::new(captured.entry_modifier_tokens)
                .word_refs()
                .contains(&"tapped")
        );

        let abilities = parse_enters_tapped_with_counters_line(&tokens)
            .expect("parser should not error")
            .expect("enters tapped with counters should parse");
        let ids = abilities.iter().map(StaticAbility::id).collect::<Vec<_>>();

        assert_eq!(abilities.len(), 2, "expected tapped plus counters");
        assert!(ids.contains(&crate::static_abilities::StaticAbilityId::EntersTapped));
        assert!(
            ids.contains(&crate::static_abilities::StaticAbilityId::EnterWithCounters),
            "expected enters-with-counters ability, got {ids:?}"
        );
    }

    #[test]
    fn enters_with_counters_uses_capture_parser_for_normalized_subjects() {
        let tokens =
            crate::lexer::lex_line("This creature enters with one +1/+1 counter on it.", 0)
                .expect("lex");

        let captured = etb_grammar::parse_enters_with_counters_clause_tokens(&tokens)
            .expect("capture parser should normalize source subject");
        assert_eq!(
            LexedClause::new(captured.subject_tokens).word_refs(),
            ["this", "creature"]
        );
        assert!(
            !etb_starts_with_trigger_intro_after_label(&tokens),
            "plain self-ETB line must not be classified as a labeled trigger"
        );
        assert!(
            crate::grammar::static_line_support::parse_leading_if_clause(&tokens).is_none(),
            "plain self-ETB line must not be classified as a leading condition"
        );
        assert!(
            starts_with_etb_source_reference(captured.subject_tokens),
            "captured self-ETB subject must remain a source reference"
        );

        let abilities = parse_enters_with_counters_line(&tokens)
            .expect("parser should not error")
            .expect("enters with counters should parse");
        assert_eq!(
            abilities[0].id(),
            crate::static_abilities::StaticAbilityId::EnterWithCounters
        );
    }

    #[test]
    fn enters_with_counter_for_each_controlled_subtype_keeps_dynamic_count() {
        let tokens = crate::lexer::lex_line(
            "This creature enters with a time counter on it for each Island you control.",
            0,
        )
        .expect("lex");

        let abilities = parse_enters_with_counters_line(&tokens)
            .expect("parser should not error")
            .expect("dynamic enters-with-counters line should parse");
        let ironsmith_core::StaticAbilityPayload::EntersWithCountersValue { counter, count } =
            &abilities[0].payload
        else {
            panic!(
                "expected typed dynamic entry-counter payload: {:#?}",
                abilities[0]
            );
        };
        assert_eq!(*counter, CounterType::Time);
        assert!(count.has_surface_hint(ValueSurfaceHint::ForEach));
        let Value::Count(filter) = count.unhinted() else {
            panic!("expected a filtered count, got {count:?}");
        };
        assert_eq!(filter.subtypes, vec![Subtype::Island]);
        assert_eq!(filter.controller, Some(PlayerFilter::You));
        assert_eq!(filter.zone, Some(Zone::Battlefield));
    }

    #[test]
    fn enters_with_number_of_counters_equal_to_fixed_minus_x() {
        let tokens = crate::lexer::lex_line(
            "This creature enters with a number of stun counters on it equal to three minus X.",
            0,
        )
        .expect("lex");

        let abilities = parse_enters_with_counters_line(&tokens)
            .expect("parser should not error")
            .expect("fixed-minus-X counter entry should parse");
        assert_eq!(
            abilities[0].id(),
            crate::static_abilities::StaticAbilityId::EnterWithCounters
        );
    }

    #[test]
    fn colors_of_mana_spent_condition_uses_capture_parser() {
        let tokens = crate::lexer::lex_line("Two or more colors of mana were spent to cast it.", 0)
            .expect("lex");

        assert_eq!(
            parse_enters_with_counter_colors_mana_spent_condition_tokens(&tokens),
            Some(2)
        );
        assert_eq!(
            parse_unless_enters_with_counter_condition_display(&tokens),
            Some("fewer than 2 colors of mana were spent to cast it".to_string())
        );
        assert!(matches!(
            parse_enters_with_counter_condition_clause(&tokens),
            Some(PredicateAst::ColorsOfManaSpentToCastThisSpellOrMore(2))
        ));
    }

    #[test]
    fn you_cast_spells_this_turn_condition_uses_capture_parser() {
        for text in [
            "you've cast two or more spells this turn",
            "you have cast three or more spells this turn",
            "you cast four or more spells this turn",
        ] {
            let tokens = crate::lexer::lex_line(text, 0).expect("lex");
            let expected = if text.contains("three") {
                3
            } else if text.contains("four") {
                4
            } else {
                2
            };

            assert_eq!(
                parse_enters_with_counter_you_cast_spells_this_turn_condition_tokens(&tokens),
                Some(expected),
                "{text}"
            );
            assert!(matches!(
                parse_enters_with_counter_condition_clause(&tokens),
                Some(PredicateAst::Player(PlayerPredicateAst::PlayerCastSpellsThisTurnOrMore {
                    player: PlayerAst::You,
                    count
                })) if count == expected
            ));
        }
    }

    #[test]
    fn x_value_threshold_condition_uses_capture_parser() {
        for (text, expected) in [("X is 5 or more", 5), ("x is five or more", 5)] {
            let tokens = crate::lexer::lex_line(text, 0).expect("lex");

            assert_eq!(
                parse_enters_with_counter_x_value_threshold_condition_tokens(&tokens),
                Some(expected),
                "{text}"
            );
            assert!(matches!(
                parse_enters_with_counter_condition_clause(&tokens),
                Some(PredicateAst::XValueAtLeast(amount)) if amount == expected
            ));
        }
    }

    #[test]
    fn plus_for_each_counter_tail_uses_capture_parser() {
        let tokens = crate::lexer::lex_line(
            "plus an additional +1/+1 counter on it for each other creature you control",
            0,
        )
        .expect("lex");

        // The "plus <extra counters> for each" lead is read by the plus-tail
        // reader, which checks the per-object counter phrase it would
        // otherwise drop.
        let EntersWithCounterPlusTail::Supported(value) =
            parse_enters_with_counter_plus_tail_tokens(&tokens, CounterType::PlusOnePlusOne)
                .expect("tail parser should not error")
                .expect("plus for-each tail should parse")
        else {
            panic!("same-kind plus for-each tail should add to the base count");
        };
        let debug = format!("{value:?}");
        assert!(
            debug.contains("other: true") && debug.contains("Creature"),
            "expected other-creature dynamic counter value, got {debug}"
        );
    }

    #[test]
    fn plus_counter_tail_gate_uses_capture_parser() {
        let supported_tokens = crate::lexer::lex_line(
            "plus an additional +1/+1 counter on it for each other creature you control",
            0,
        )
        .expect("lex");
        let supported = parse_enters_with_counter_plus_tail_tokens(&supported_tokens, CounterType::PlusOnePlusOne)
            .expect("plus tail parser should not error")
            .expect("plus tail should be recognized");
        assert!(
            matches!(supported, EntersWithCounterPlusTail::Supported(_)),
            "expected supported plus-for-each tail, got {supported:?}"
        );

        let unsupported_tokens = crate::lexer::lex_line("plus a mystery counter", 0).expect("lex");
        let unsupported = parse_enters_with_counter_plus_tail_tokens(&unsupported_tokens, CounterType::PlusOnePlusOne)
            .expect("unsupported plus tail should not hard-error")
            .expect("plus tail should be recognized");
        assert!(matches!(
            unsupported,
            EntersWithCounterPlusTail::Unsupported
        ));

        let unrelated_tokens =
            crate::lexer::lex_line("for each creature you control", 0).expect("lex");
        assert!(
            parse_enters_with_counter_plus_tail_tokens(&unrelated_tokens, CounterType::PlusOnePlusOne)
                .expect("unrelated tail should not error")
                .is_none()
        );
    }

    #[test]
    fn for_each_counter_tail_uses_capture_parser() {
        let tokens =
            crate::lexer::lex_line("for each creature card in your graveyard", 0).expect("lex");

        let value = parse_enters_with_counter_for_each_tail_tokens(&tokens)
            .expect("tail parser should not error")
            .expect("for-each tail should parse");
        let debug = format!("{value:?}");
        assert!(
            debug.contains("Graveyard") && debug.contains("Creature"),
            "expected creature-card-in-graveyard dynamic value, got {debug}"
        );
    }

    #[test]
    fn for_each_mana_from_source_counter_tail_is_typed() {
        for (text, expected_type, include_source_noun) in [
            (
                "for each mana from an artifact source spent to cast it",
                "Artifact",
                true,
            ),
            (
                "for each mana from a Treasure spent to cast them",
                "Treasure",
                false,
            ),
        ] {
            let tokens = crate::lexer::lex_line(text, 0).expect("lex");
            let value = parse_enters_with_counter_for_each_tail_tokens(&tokens)
                .expect("tail parser should not error")
                .expect("mana-source tail should parse");
            let debug = format!("{value:?}");
            assert!(
                debug.contains("ManaFromSourceSpentToCastThisSpell")
                    && debug.contains(expected_type)
                    && debug.contains(&format!("include_source_noun: {include_source_noun}")),
                "unexpected typed mana-source value for {text}: {debug}"
            );
        }
    }

    #[test]
    fn equal_to_counter_tail_uses_capture_parser() {
        let tokens =
            crate::lexer::lex_line("equal to the number of creature cards in your graveyard", 0)
                .expect("lex");

        let value = parse_enters_with_counter_equal_to_tail_tokens(&tokens)
            .expect("equal-to tail should parse");
        let debug = format!("{value:?}");
        assert!(
            debug.contains("Graveyard") && debug.contains("Creature"),
            "expected creature-card-in-graveyard equal-to value, got {debug}"
        );
    }

    #[test]
    fn equal_to_mana_spent_value_uses_capture_parser() {
        for text in [
            "equal to the amount of mana spent to cast it",
            "equal to the amount of mana spent to cast this spell",
            "equal to the amount of mana spent to cast spell",
        ] {
            let tokens = crate::lexer::lex_line(text, 0).expect("lex");
            let value = parse_equal_to_mana_spent_to_cast_value(&tokens)
                .unwrap_or_else(|| panic!("mana-spent value should parse: {text}"));
            let debug = format!("{value:?}");
            assert!(
                debug.contains("ManaSpentToCastThisSpell") && debug.contains("EqualTo"),
                "expected equal-to mana-spent value for {text}, got {debug}"
            );
        }

        let unrelated_tokens = crate::lexer::lex_line(
            "equal to the amount of mana spent to cast that permanent",
            0,
        )
        .expect("lex");
        assert!(parse_equal_to_mana_spent_to_cast_value(&unrelated_tokens).is_none());
    }

    #[test]
    fn known_for_each_counter_tails_use_capture_parser() {
        let cases = [
            (
                "for each creature that died this turn",
                "CreaturesDiedThisTurn",
                true,
            ),
            (
                "for each color of mana spent to cast it",
                "ColorsOfManaSpentToCastThisSpell",
                true,
            ),
            (
                "for each creature that died under your control this turn",
                "TurnHistoryCount",
                true,
            ),
            ("for each time this spell was kicked", "KickCount", true),
            (
                "for each Magic game you have lost to one of your opponents since you last won a game against them",
                "MagicGamesLostToOpponentsSinceLastWin",
                false,
            ),
        ];

        for (text, expected_debug, expected_scaled) in cases {
            let tokens = crate::lexer::lex_line(text, 0).expect("lex");
            let parsed = parse_enters_with_counter_known_for_each_tail_tokens(&tokens)
                .unwrap_or_else(|| panic!("known for-each tail should parse: {text}"));
            let debug = format!("{:?}", parsed.value);
            assert!(
                debug.contains(expected_debug),
                "expected {expected_debug} value for {text}, got {debug}"
            );
            assert_eq!(
                parsed.scale_by_base_count, expected_scaled,
                "unexpected scaling flag for {text}"
            );
        }
    }

    #[test]
    fn counter_condition_tail_uses_capture_parser() {
        let if_tokens = crate::lexer::lex_line("if you attacked this turn", 0).expect("lex");
        let if_tail = etb_grammar::parse_enters_with_counter_condition_tail_tokens(&if_tokens)
            .expect("if condition tail should parse");
        assert_eq!(if_tail.kind, EntersWithCounterConditionTailKind::If);
        assert_eq!(
            LexedClause::new(if_tail.condition_tokens).word_refs(),
            ["you", "attacked", "this", "turn"]
        );

        let unless_tokens =
            crate::lexer::lex_line("unless two or more colors of mana were spent to cast it", 0)
                .expect("lex");
        let unless_tail =
            etb_grammar::parse_enters_with_counter_condition_tail_tokens(&unless_tokens)
                .expect("unless condition tail should parse");
        assert_eq!(unless_tail.kind, EntersWithCounterConditionTailKind::Unless);
        assert_eq!(
            parse_unless_enters_with_counter_condition_display(unless_tail.condition_tokens),
            Some("fewer than 2 colors of mana were spent to cast it".to_string())
        );
    }
}

#[cfg(test)]
mod etb_control_quantity_tests {
    use super::*;

    fn parse_control_quantity_condition(text: &str) -> StaticAbility {
        let tokens = crate::lexer::lex_line(text, 0).expect("lex");
        parse_enters_tapped_unless_control_quantity_static_ability(&tokens, text.to_string())
            .expect("control quantity condition should parse")
    }

    #[test]
    fn enters_tapped_unless_control_quantity_special_cases_use_capture_parser() {
        let cases = [
            (
                "you control two or more other lands",
                crate::static_abilities::StaticAbilityId::EntersTappedUnlessControlTwoOrMoreOtherLands,
            ),
            (
                "you control two or fewer other lands",
                crate::static_abilities::StaticAbilityId::EntersTappedUnlessControlTwoOrFewerOtherLands,
            ),
            (
                "you control two or more basic lands",
                crate::static_abilities::StaticAbilityId::EntersTappedUnlessControlTwoOrMoreBasicLands,
            ),
        ];

        for (text, expected_id) in cases {
            let ability = parse_control_quantity_condition(text);
            assert_eq!(ability.id(), expected_id, "{text}");
        }
    }

    #[test]
    fn enters_tapped_unless_control_quantity_generic_case_keeps_count_condition() {
        let ability = parse_control_quantity_condition("you control three or more artifacts");
        let debug = format!("{ability:?}");

        assert!(
            debug.contains("EntersTappedUnlessCondition"),
            "expected generic conditional ETB ability, got {debug}"
        );
        assert!(debug.contains("CountComparison"), "{debug}");
        assert!(debug.contains("Artifact"), "{debug}");
        assert!(debug.contains("GreaterThanOrEqual(3)"), "{debug}");
    }

    #[test]
    fn reveal_unless_revealed_or_control_disjunction_uses_capture_parser() {
        let reveal_tokens = crate::lexer::lex_line(
            "As this land enters, you may reveal a Dragon card from your hand.",
            0,
        )
        .expect("lex");
        assert!(
            parse_reveal_from_hand_or_enters_tapped_line(&reveal_tokens)
                .expect("standalone reveal clause should not hard-error")
                .is_none()
        );

        let tapped_tokens = crate::lexer::lex_line(
            "This land enters tapped unless you revealed a Dragon card this way or you control a Dragon.",
            0,
        )
        .expect("lex");

        let ability = parse_conditional_enters_tapped_unless_line(&tapped_tokens)
            .expect("reveal-or-control clause should parse")
            .expect("expected static ability");
        let debug = format!("{ability:?}");

        assert!(debug.contains("YouHaveCardInHandMatching"), "{debug}");
        assert!(debug.contains("YouControl"), "{debug}");
        assert!(debug.contains("Dragon"), "{debug}");
    }

    #[test]
    fn enters_tapped_unless_opponents_condition_uses_capture_parser() {
        let condition_tokens =
            crate::lexer::lex_line("you have two or more opponents", 0).expect("lex");
        assert!(
            parse_enters_tapped_unless_two_or_more_opponents_condition(&condition_tokens).is_some()
        );

        let wrong_amount_tokens =
            crate::lexer::lex_line("you have three or more opponents", 0).expect("lex");
        assert!(
            parse_enters_tapped_unless_two_or_more_opponents_condition(&wrong_amount_tokens)
                .is_none()
        );

        let line_tokens = crate::lexer::lex_line(
            "This land enters tapped unless you have two or more opponents.",
            0,
        )
        .expect("lex");
        let ability = parse_conditional_enters_tapped_unless_line(&line_tokens)
            .expect("opponents condition should parse")
            .expect("expected static ability");

        assert_eq!(
            ability.id(),
            crate::static_abilities::StaticAbilityId::EntersTappedUnlessTwoOrMoreOpponents
        );
    }

    #[test]
    fn enters_tapped_unless_life_condition_uses_capture_parser() {
        let condition_tokens =
            crate::lexer::lex_line("a player has 13 or less life", 0).expect("lex");
        assert!(
            parse_enters_tapped_unless_a_player_has_13_or_less_life_condition(&condition_tokens)
                .is_some()
        );

        let wrong_amount_tokens =
            crate::lexer::lex_line("a player has 12 or less life", 0).expect("lex");
        assert!(
            parse_enters_tapped_unless_a_player_has_13_or_less_life_condition(&wrong_amount_tokens)
                .is_none()
        );

        let line_tokens = crate::lexer::lex_line(
            "This land enters tapped unless a player has 13 or less life.",
            0,
        )
        .expect("lex");
        let ability = parse_conditional_enters_tapped_unless_line(&line_tokens)
            .expect("life condition should parse")
            .expect("expected static ability");

        assert_eq!(
            ability.id(),
            crate::static_abilities::StaticAbilityId::EntersTappedUnlessAPlayerHas13OrLessLife
        );
    }
}

fn parse_enters_tapped_unless_a_player_has_13_or_less_life_condition(
    condition_tokens: &[OwnedLexToken],
) -> Option<()> {
    let condition =
        crate::grammar::conditions::parse_player_life_total_condition(condition_tokens)?;
    if condition.player != PlayerAst::Any {
        return None;
    }
    match condition.comparison {
        crate::effect::Comparison::LessThanOrEqual(13)
        | crate::effect::Comparison::LessThan(14) => Some(()),
        _ => None,
    }
}

fn parse_enters_tapped_unless_two_or_more_opponents_condition(
    condition_tokens: &[OwnedLexToken],
) -> Option<()> {
    let opponent_phrases: &[&[&str]] = &[&["opponents"]];
    let condition = crate::grammar::conditions::parse_player_has_quantity_object_condition(
        condition_tokens,
        opponent_phrases,
        "enters-tapped opponents condition",
    )?;
    if condition.player != PlayerAst::You {
        return None;
    }
    let count = crate::util::comparison_to_strict_at_least_threshold(&condition.comparison)?;
    if count == 2 { Some(()) } else { None }
}

#[path = "etb_static_lines/enters_tapped_unless_readings.rs"]
mod enters_tapped_unless_readings;

pub fn parse_conditional_enters_tapped_unless_line(
    tokens: &[OwnedLexToken],
) -> Result<Option<StaticAbility>, CardTextError> {
    let clause_words = crate::lexer::token_word_refs(tokens);
    if !etb_grammar::etb_tokens_have_entry_verb(tokens) {
        return Ok(None);
    }
    if !etb_grammar::etb_tokens_have_tapped_marker(tokens)
        || !etb_grammar::etb_tokens_have_unless_marker(tokens)
    {
        return Ok(None);
    }

    let Some(condition_clause) = etb_grammar::parse_enters_tapped_unless_condition_tokens(tokens)
    else {
        return Ok(None);
    };
    let condition_tokens = trim_edge_punctuation(condition_clause);
    let clause_display = crate::lexer::render_token_slice(&trim_edge_punctuation(tokens));
    let input = enters_tapped_unless_readings::UnlessCondition {
        tokens: &condition_tokens,
        clause_display: &clause_display,
    };
    match enters_tapped_unless_readings::read(&input) {
        ParseOutcome::Match(matched) => {
            // The entering subject: this source ("This land enters tapped").
            if let Some(enters) = clause_words.iter().position(|word| *word == "enters")
                && enters > 0
                && crate::util::is_source_reference_words(&clause_words[..enters])
            {
                crate::word_claims::claim_words(&clause_words[..enters]);
            }
            return Ok(Some(matched.value.value));
        }
        ParseOutcome::NoMatch => {}
        ParseOutcome::Error(diagnostic) => return Err(diagnostic.into_card_text_error()),
    }
    Err(CardTextError::ParseError(format!(
        "unsupported enters tapped unless condition (clause: '{}')",
        clause_words.join(" ")
    )))
}

#[derive(Debug)]
struct FilteredEtbCounterIfOtherwise {
    primary_tokens: Vec<OwnedLexToken>,
    condition_tokens: Vec<OwnedLexToken>,
    otherwise_tokens: Vec<OwnedLexToken>,
}

fn split_filtered_etb_counter_if_otherwise(
    tokens: &[OwnedLexToken],
) -> Option<FilteredEtbCounterIfOtherwise> {
    let otherwise_idx =
        crate::slice_primitives::select_position(tokens, |token| token.is_word("otherwise"))?;
    let if_idx =
        crate::slice_primitives::select_last_position(&tokens[..otherwise_idx], |token| {
            token.is_word("if")
        })?;
    let primary_tokens = trim_edge_punctuation(&tokens[..if_idx]);
    let condition_tokens = trim_edge_punctuation(&tokens[if_idx + 1..otherwise_idx]);
    let otherwise_tokens = trim_edge_punctuation(&tokens[otherwise_idx + 1..]);
    (!primary_tokens.is_empty() && !condition_tokens.is_empty() && !otherwise_tokens.is_empty())
        .then_some(FilteredEtbCounterIfOtherwise {
            primary_tokens,
            condition_tokens,
            otherwise_tokens,
        })
}

fn bind_it_reference_to_entering_object_in_choose_spec(spec: &mut ChooseSpec) -> bool {
    match spec {
        ChooseSpec::SurfaceHinted { spec, .. }
        | ChooseSpec::Target(spec)
        | ChooseSpec::WithCount(spec, _) => {
            bind_it_reference_to_entering_object_in_choose_spec(spec)
        }
        ChooseSpec::WithCountValue(spec, _, value) => {
            bind_it_reference_to_entering_object_in_choose_spec(spec)
                | bind_it_reference_to_entering_object_in_value(value)
        }
        ChooseSpec::Tagged(tag)
            if tag.as_str() == crate::tag::CompilerReferenceTag::It.as_str() =>
        {
            *spec = ChooseSpec::Source;
            true
        }
        _ => false,
    }
}

fn bind_it_reference_to_entering_object_in_value(value: &mut Value) -> bool {
    match value {
        Value::SurfaceHinted { value, .. }
        | Value::Scaled(value, _)
        | Value::DividedRoundedDown(value, _)
        | Value::HalfRoundedDown(value) => bind_it_reference_to_entering_object_in_value(value),
        Value::Add(left, right) | Value::Min(left, right) => {
            bind_it_reference_to_entering_object_in_value(left)
                | bind_it_reference_to_entering_object_in_value(right)
        }
        Value::PowerOf(spec)
        | Value::ToughnessOf(spec)
        | Value::ManaValueOf(spec)
        | Value::CommanderCastCountOf(spec)
        | Value::CountersOn(spec, _) => bind_it_reference_to_entering_object_in_choose_spec(spec),
        _ => false,
    }
}

fn parse_entering_object_value_comparison_condition(
    tokens: &[OwnedLexToken],
) -> Option<PredicateAst> {
    let tokens = trim_edge_punctuation(tokens);
    for comparison_start in 1..tokens.len() {
        let Some((mut left, left_used)) = parse_value(&tokens[..comparison_start]) else {
            continue;
        };
        if left_used != comparison_start {
            continue;
        }
        let Some((operator, right_tokens)) =
            crate::grammar::values::parse_value_comparison_tokens(&tokens[comparison_start..])
        else {
            continue;
        };
        let Some((mut right, right_used)) = parse_value(right_tokens) else {
            continue;
        };
        if right_used != right_tokens.len() {
            continue;
        }
        let binds_entering_object = bind_it_reference_to_entering_object_in_value(&mut left)
            | bind_it_reference_to_entering_object_in_value(&mut right);
        if binds_entering_object {
            return Some(PredicateAst::ValueComparison {
                left,
                operator,
                right,
            });
        }
    }
    None
}

fn parse_filtered_etb_counter_otherwise_count(
    tokens: &[OwnedLexToken],
) -> Result<Option<(CounterType, Value)>, CardTextError> {
    let Some(abilities) = parse_enters_with_counters_line(tokens)? else {
        return Ok(None);
    };
    let mut counts = abilities
        .into_iter()
        .filter_map(|ability| match ability.payload {
            ironsmith_core::StaticAbilityPayload::EntersWithCountersValue { counter, count } => {
                Some((counter, count))
            }
            _ => None,
        });
    let Some(count) = counts.next() else {
        return Ok(None);
    };
    if counts.next().is_some() {
        return Err(CardTextError::ParseError(
            "otherwise ETB counter branch contains multiple counter outcomes".to_string(),
        ));
    }
    Ok(Some(count))
}

pub fn parse_enters_with_additional_counter_for_filter_line(
    tokens: &[OwnedLexToken],
) -> Result<Option<StaticAbility>, CardTextError> {
    // Entry text inside a quoted grant belongs to the granted ability,
    // not to the outer filtered instruction. Reading through quotes can
    // discard sibling grants and change which permanent owns the effect.
    if tokens.iter().any(OwnedLexToken::is_quote) {
        return Ok(None);
    }
    if let Some(branches) = split_filtered_etb_counter_if_otherwise(tokens) {
        // Own an entry-counter instruction before interpreting its condition.
        let Some(primary) =
            parse_enters_with_additional_counter_for_filter_line(&branches.primary_tokens)?
        else {
            return Ok(None);
        };
        let condition =
            parse_entering_object_value_comparison_condition(&branches.condition_tokens)
                .or_else(|| parse_enters_with_counter_condition_clause(&branches.condition_tokens))
                .ok_or_else(|| {
                    CardTextError::ParseError(format!(
                        "unsupported filtered ETB counter branch condition (clause: '{}')",
                        crate::lexer::token_word_refs(&branches.condition_tokens).join(" ")
                    ))
                })
                .and_then(|predicate| {
                    // The counters-on-entry count is checked against the game,
                    // so this slot holds the bound form.
                    bind_static_condition_predicate(predicate).ok_or_else(|| {
                        CardTextError::ParseError(format!(
                            "unsupported filtered ETB counter branch condition (clause: '{}')",
                            crate::lexer::token_word_refs(&branches.condition_tokens).join(" ")
                        ))
                    })
                })?;
        let Some((otherwise_counter, otherwise_count)) =
            parse_filtered_etb_counter_otherwise_count(&branches.otherwise_tokens)?
        else {
            return Err(CardTextError::ParseError(format!(
                "unsupported otherwise ETB counter branch (clause: '{}')",
                crate::lexer::token_word_refs(&branches.otherwise_tokens).join(" ")
            )));
        };
        let ironsmith_core::StaticAbilityPayload::EntersWithCountersAndSubtypesForFilter {
            filter,
            counter,
            count,
            subtypes,
            ..
        } = primary.payload
        else {
            return Err(CardTextError::ParseError(
                "filtered ETB counter branch lowered to an unexpected payload".to_string(),
            ));
        };
        if counter != otherwise_counter {
            return Err(CardTextError::ParseError(
                "filtered ETB counter branches use different counter types".to_string(),
            ));
        }
        return Ok(Some(
            StaticAbility::enters_with_counters_and_subtypes_for_filter_if_otherwise(
                filter,
                counter,
                count,
                condition,
                otherwise_count,
                subtypes,
            ),
        ));
    }

    if let Some(ability) = parse_spell_cast_enters_with_additional_counter_for_filter_line(tokens)?
    {
        return Ok(Some(ability));
    }

    let clause_words = crate::lexer::token_word_refs(tokens);
    if let Some(as_long_as) = etb_grammar::parse_etb_as_long_as_clause_tokens(tokens) {
        match as_long_as {
            EtbAsLongAsClause::ThisInYourGraveyard {
                continuation_tokens,
            } => {
                return parse_enters_with_additional_counter_for_filter_line(continuation_tokens);
            }
            EtbAsLongAsClause::Condition {
                condition_tokens,
                continuation_tokens,
            } => {
                let condition = parse_static_condition_clause(condition_tokens)?;
                let Some(ability) =
                    parse_enters_with_additional_counter_for_filter_line(continuation_tokens)?
                else {
                    return Ok(None);
                };
                return Ok(Some(ability.with_condition(condition)));
            }
        }
    }

    // "Face-down creatures you control enter with a flying counter on them."
    // (Veiled Ascension): a filtered entry replacement without "additional".
    if !etb_grammar::etb_tokens_have_with_additional_counters(tokens)
        && let Some(ability) = parse_filtered_enters_with_counter_line(tokens)
    {
        return Ok(Some(ability));
    }
    if !etb_grammar::etb_tokens_have_with_additional_counters(tokens) {
        return Ok(None);
    }

    let Some(entry_clause) = etb_grammar::parse_entry_filter_tokens(tokens) else {
        return Ok(None);
    };
    let subject_tokens = trim_commas(entry_clause.filter_tokens);
    if subject_tokens
        .iter()
        .any(|token| token.is_period() || token.is_colon() || token.is_semicolon())
    {
        return Ok(None);
    }

    if subject_tokens.is_empty() {
        return Ok(None);
    }
    if starts_with_etb_source_reference(&subject_tokens) {
        return Ok(None);
    }
    if etb_grammar::parse_etb_trigger_intro_prefix_tokens(&subject_tokens).is_some() {
        return Ok(None);
    }

    let Some(filter) = parse_enters_with_counter_object_filter_tokens(&subject_tokens) else {
        return Ok(None);
    };

    let where_x_tokens = static_mid_facts::parse_where_x_clause_tokens(tokens);
    let entry_tokens = where_x_tokens.map_or(tokens, |where_x_tokens| {
        &tokens[..tokens.len().saturating_sub(where_x_tokens.len())]
    });
    let and_as_idx = crate::lexer::find_token_word_sequence_span(entry_tokens, &["and", "as"])
        .map(|(idx, _)| idx);
    let base_tokens = and_as_idx.map_or(entry_tokens, |idx| &entry_tokens[..idx]);

    let additional_idx = crate::grammar::primitives::locate_token_index(base_tokens, |token| {
        etb_token_word_is(token, ETB_ADDITIONAL_WORD)
    })
    .ok_or_else(|| {
        CardTextError::ParseError("missing 'additional' keyword for ETB counters".to_string())
    })?;
    let for_each_idx = base_tokens[additional_idx.saturating_add(1)..]
        .iter()
        .enumerate()
        .find_map(|(index, token)| {
            (etb_token_word_is(token, "for")
                && base_tokens
                    .get(additional_idx + index + 2)
                    .is_some_and(|next| etb_token_word_is(next, "each")))
            .then_some(index)
        })
        .map(|idx| additional_idx + 1 + idx);
    let count = if let Some(for_each_idx) = for_each_idx {
        let for_each_tokens = trim_edge_punctuation(&base_tokens[for_each_idx..]);
        let dynamic = parse_enters_with_additional_counter_for_each_value(&for_each_tokens)?
            .ok_or_else(|| {
                CardTextError::ParseError(format!(
                    "unsupported for-each ETB counter count (clause: '{}')",
                    clause_words.join(" ")
                ))
            })?;
        let multiplier = parse_additional_counter_base_count(base_tokens, additional_idx);
        scale_dynamic_cost_modifier_value(dynamic, multiplier)
            .with_surface_hint(ValueSurfaceHint::ForEach)
    } else if let Some(equal_idx) =
        crate::grammar::primitives::locate_token_index(base_tokens, |token| {
            etb_token_word_is(token, ETB_EQUAL_WORD)
        })
    {
        let value_start = equal_idx + 2;
        let value_tokens = trim_commas(base_tokens.get(value_start..).unwrap_or_default());
        let value = parse_value(&value_tokens)
            .map(|(value, _)| value)
            .or_else(|| {
                let words = crate::lexer::parser_token_word_refs(&value_tokens);
                let value = (words.len() >= 2).then(|| match words.last().copied() {
                    Some("power") => Some(Value::SourcePower),
                    Some("toughness") => Some(Value::SourceToughness),
                    Some("value") if words.get(words.len().saturating_sub(2)) == Some(&"mana") => {
                        Some(Value::ManaValueOf(Box::new(ChooseSpec::Source)))
                    }
                    _ => None,
                })??;
                // "<this source>'s power|toughness|mana value": the
                // possessor names the source the value reads.
                let stat_len = if words.last() == Some(&"value") { 2 } else { 1 };
                if crate::util::source_reference_surface_for_possessive_words(
                    &words[..words.len() - stat_len],
                )
                .is_some()
                {
                    crate::word_claims::claim_words(&words);
                }
                Some(value)
            });
        if value.is_some() {
            // "[a number of additional ...] equal to": the count's frame.
            crate::word_claims::claim_tokens(&base_tokens[equal_idx..value_start.min(base_tokens.len())]);
            if let Some(lead) = additional_idx.checked_sub(3).and_then(|start| base_tokens.get(start..additional_idx))
                && parser_token_word_refs(lead) == ["a", "number", "of"]
            {
                crate::word_claims::claim_tokens(lead);
            }
        }
        value
            .ok_or_else(|| {
                CardTextError::ParseError(format!(
                    "unsupported ETB counter count value (clause: '{}')",
                    clause_words.join(" ")
                ))
            })?
    } else if base_tokens
        .get(additional_idx.saturating_sub(1))
        .is_some_and(|token| token.is_word("x"))
        || base_tokens
            .get(additional_idx + 1)
            .is_some_and(|token| token.is_word("x"))
    {
        if let Some(where_x_tokens) = where_x_tokens {
            parse_value_binding_clause(where_x_tokens)
                .map(|value| value.with_surface_hint(ValueSurfaceHint::WhereXIs))
                .ok_or_else(|| {
                    CardTextError::ParseError(format!(
                        "unsupported where-x clause for ETB counter count (clause: '{}')",
                        clause_words.join(" ")
                    ))
                })?
        } else {
            // The general where-X sentence dispatcher first parses the
            // predicate without its trailing binding and then substitutes the
            // typed value throughout the resulting AST. Preserve the
            // placeholder here so that substitution can reach granted ETB
            // replacement abilities rather than silently freezing X at one.
            Value::X
        }
    } else if additional_idx > 0
        && let Some((parsed, _)) = parse_number(&base_tokens[additional_idx - 1..additional_idx])
    {
        Value::Fixed(parsed as i32)
    } else if let Some((parsed, _)) = parse_number(&base_tokens[additional_idx + 1..]) {
        Value::Fixed(parsed as i32)
    } else {
        Value::Fixed(1)
    };
    // "with an additional +1/+1 counter": the article is the (base) count.
    if let Some(article) = additional_idx
        .checked_sub(1)
        .and_then(|idx| base_tokens.get(idx))
        .filter(|token| etb_token_word_is_any(token, &["a", "an"]))
    {
        crate::word_claims::claim_tokens(std::slice::from_ref(article));
    }

    let counter_type = parse_counter_type_from_tokens(base_tokens).ok_or_else(|| {
        CardTextError::ParseError(format!(
            "unsupported counter type for ETB replacement (clause: '{}')",
            clause_words.join(" ")
        ))
    })?;
    // The counters go on the entering object: "... counter(s) on it/them".
    if let Some(noun_idx) =
        crate::grammar::primitives::locate_token_index(&base_tokens[additional_idx..], |token| {
            etb_token_word_is_any(token, &["counter", "counters"])
        })
    {
        let recipient_end = for_each_idx.unwrap_or(base_tokens.len());
        let recipient = trim_edge_punctuation(
            base_tokens
                .get(additional_idx + noun_idx + 1..recipient_end)
                .unwrap_or_default(),
        );
        let _ = crate::grammar::primitives::probe_all(
            &recipient,
            (
                crate::grammar::primitives::kw("on"),
                winnow::combinator::alt((
                    crate::grammar::primitives::kw("it"),
                    crate::grammar::primitives::kw("them"),
                )),
            ),
            "entering counter recipient",
        );
        // "... counters on it equal to <value>": the recipient before the
        // count's "equal to" phrase.
        if let [on, it, equal, ..] = recipient.as_slice()
            && etb_token_word_is(on, "on")
            && etb_token_word_is_any(it, &["it", "them"])
            && etb_token_word_is(equal, ETB_EQUAL_WORD)
        {
            crate::word_claims::claim_tokens(&recipient[..2]);
        }
    }

    let mut added_subtypes = Vec::new();
    if let Some(idx) = and_as_idx {
        let mut addition_tokens = entry_tokens[idx + 1..].to_vec();
        if let Some(first) = addition_tokens.first() {
            addition_tokens[0] = OwnedLexToken::word("is".to_string(), first.span());
        }
        let Some(additions) = parse_type_color_addition_clause(&addition_tokens)? else {
            return Err(CardTextError::ParseError(format!(
                "unsupported ETB type-addition tail (clause: '{}')",
                clause_words.join(" ")
            )));
        };
        if !additions.added_colors.is_empty()
            || !additions.set_colors.is_empty()
            || !additions.card_types.is_empty()
        {
            return Err(CardTextError::ParseError(format!(
                "unsupported non-subtype ETB type addition (clause: '{}')",
                clause_words.join(" ")
            )));
        }
        added_subtypes = additions.subtypes;
    }

    Ok(Some(
        StaticAbility::enters_with_counters_and_subtypes_for_filter(
            filter,
            counter_type,
            count,
            added_subtypes,
        ),
    ))
}

/// "<plural filter> enter with <a|N> <kind> counter(s) on them": the exact
/// non-"additional" filtered entry replacement. Source subjects belong to the
/// self-entry readers.
fn parse_filtered_enters_with_counter_line(tokens: &[OwnedLexToken]) -> Option<StaticAbility> {
    let tokens = trim_edge_punctuation(tokens);
    let enter_idx = tokens
        .iter()
        .position(|token| token.matches_any_word(&["enter", "enters"]))?;
    let subject_tokens = trim_commas(&tokens[..enter_idx]);
    if subject_tokens.is_empty()
        || starts_with_etb_source_reference(&subject_tokens)
        || etb_grammar::parse_etb_trigger_intro_prefix_tokens(&subject_tokens).is_some()
        || subject_tokens.iter().any(|token| !token.as_word().is_some() && !token.is_comma())
    {
        return None;
    }
    let tail = &tokens[enter_idx + 1..];
    let tail_words = parser_token_word_refs(tail);
    let ["with", count_word, middle @ .., "counter" | "counters", "on", "them" | "it"] =
        tail_words.as_slice()
    else {
        return None;
    };
    if middle.is_empty() {
        return None;
    }
    let count = match *count_word {
        "a" | "an" | "one" => 1,
        other => crate::util::parse_number_word_u32(other)?,
    };
    // `with` and the count are single word tokens; the counter phrase follows.
    let counter_type = parse_counter_type_from_tokens(tail.get(2..)?)?;
    let filter = parse_enters_with_counter_object_filter_tokens(&subject_tokens)?;
    // The entry verb, "with <count>" and "on them|it" matched above.
    crate::word_claims::claim_tokens(&tokens[enter_idx..enter_idx + 3]);
    crate::word_claims::claim_tokens(&tail[tail.len() - 2..]);
    Some(StaticAbility::enters_with_counters_and_subtypes_for_filter(
        filter,
        counter_type,
        Value::Fixed(count as i32),
        Vec::new(),
    ))
}

fn parse_enters_with_additional_counter_for_each_value(
    tokens: &[OwnedLexToken],
) -> Result<Option<Value>, CardTextError> {
    if let Some(value) = parse_mana_from_source_spent_to_cast_value(tokens) {
        return Ok(Some(value.with_surface_hint(ValueSurfaceHint::ForEach)));
    }
    if let Some(value) =
        crate::grammar::shared_util::value_semantics::parse_turn_history_count_value(tokens)
    {
        return Ok(Some(value.with_surface_hint(ValueSurfaceHint::ForEach)));
    }
    // "for each Angel you already control" (Giada, Font of Hope): the entering
    // permanent is not on the battlefield yet, so "already" adds no predicate
    // beyond the controller relation it qualifies.
    if tokens.windows(3).any(|window| {
        window[0].matches_word("you") && window[1].matches_word("already") && window[2].matches_word("control")
    }) {
        let mut filtered = Vec::with_capacity(tokens.len());
        let mut already = Vec::new();
        for (index, token) in tokens.iter().enumerate() {
            if token.matches_word("already")
                && index > 0
                && tokens[index - 1].matches_word("you")
                && tokens.get(index + 1).is_some_and(|next| next.matches_word("control"))
            {
                already.push(token.clone());
            } else {
                filtered.push(token.clone());
            }
        }
        let value = parse_dynamic_cost_modifier_value(&filtered)?;
        if value.is_some() {
            // The "already" the surface hint records.
            crate::word_claims::claim_tokens(&already);
        }
        return Ok(value.map(|value| value.with_surface_hint(ValueSurfaceHint::AlreadyControlled)));
    }

    parse_dynamic_cost_modifier_value(tokens)
}

fn parse_additional_counter_base_count(tokens: &[OwnedLexToken], additional_idx: usize) -> i32 {
    if additional_idx > 0
        && let Some((parsed, used)) = parse_number(&tokens[additional_idx - 1..additional_idx])
        && used == 1
    {
        return parsed as i32;
    }
    if let Some((parsed, _)) = parse_number(&tokens[additional_idx + 1..]) {
        return parsed as i32;
    }
    1
}

#[cfg(test)]
mod filtered_turn_history_counter_tests {
    use super::*;
    use ironsmith_core::TurnHistoryCount;

    fn lex(text: &str) -> Vec<OwnedLexToken> {
        crate::lexer::lex_line(text, 0).expect("ETB counter fixture should lex")
    }

    fn parse_line(text: &str) -> StaticAbility {
        let tokens = lex(text);
        parse_enters_with_additional_counter_for_filter_line(&tokens)
            .expect("filter ETB counter parser should not hard-error")
            .unwrap_or_else(|| panic!("filter ETB counter line should parse: {text}"))
    }

    fn parsed_count(ability: StaticAbility) -> Value {
        let ironsmith_core::StaticAbilityPayload::EntersWithCountersAndSubtypesForFilter {
            count,
            ..
        } = ability.payload
        else {
            panic!("expected filtered ETB counter payload, got {ability:?}");
        };
        count
    }

    #[test]
    fn filtered_etb_counter_if_otherwise_preserves_both_counts_and_entering_value_condition() {
        let text = "Each other Vehicle and creature you control enters with an additional +1/+1 counter on it if its mana value is 4 or less. Otherwise, it enters with three additional +1/+1 counters on it.";
        let tokens = lex(text);
        assert!(
            split_filtered_etb_counter_if_otherwise(&tokens).is_some(),
            "{:?}",
            crate::lexer::token_word_refs(&tokens)
        );
        let ability = parse_line(text);
        let ironsmith_core::StaticAbilityPayload::EntersWithCountersAndSubtypesForFilter {
            filter,
            counter,
            count,
            count_condition,
            otherwise_count,
            ..
        } = ability.payload
        else {
            panic!("expected filtered ETB counter payload");
        };
        assert_eq!(filter.controller, Some(PlayerFilter::You));
        assert_eq!(filter.any_of.len(), 2, "{filter:#?}");
        assert!(filter.other, "{filter:#?}");
        assert!(
            filter
                .any_of
                .iter()
                .any(|branch| branch.subtypes == vec![Subtype::Vehicle])
        );
        assert!(
            filter
                .any_of
                .iter()
                .any(|branch| { branch.card_types == vec![CardType::Creature] })
        );
        assert_eq!(counter, CounterType::PlusOnePlusOne);
        assert_eq!(count, Value::Fixed(1));
        assert!(matches!(
            otherwise_count,
            Some(Value::SurfaceHinted { value, .. }) if matches!(value.as_ref(), Value::Fixed(3))
        ));
        assert!(matches!(
            count_condition,
            Some(crate::ConditionExpr::ValueComparison {
                left: Value::ManaValueOf(spec),
                operator: crate::effect::ValueComparisonOperator::LessThanOrEqual,
                right: Value::Fixed(4),
            }) if matches!(spec.base(), ChooseSpec::Source)
        ));
    }

    #[test]
    fn filtered_dynamic_entry_counter_is_not_misclassified_as_self_entry() {
        let tokens = lex(
            "Each other creature you control enters with a number of additional +1/+1 counters on it equal to Arwen's toughness.",
        );
        let ability = (|| {
            assert!(
                parse_enters_with_counters_line(&tokens)
                    .expect("self-entry parser should not hard-error")
                    .is_none(),
                "a filtered entry replacement must not become a self-entry ability"
            );
            let routed = parse_static_ability_ast_line_lexed(&tokens)
                .expect("static dispatcher should not hard-error")
                .expect("static dispatcher should claim the filtered entry replacement");
            let routed_debug = format!("{routed:#?}");
            assert!(
                routed_debug.contains("EntersWithCountersAndSubtypesForFilter")
                    && !routed_debug.contains("EntersWithCountersValue"),
                "the static dispatcher must prefer the filtered entry rule: {routed_debug}"
            );
            parse_enters_with_additional_counter_for_filter_line(&tokens)
                .expect("filtered entry parser should not hard-error")
                .expect("filtered entry replacement should parse")
        })();
        let ironsmith_core::StaticAbilityPayload::EntersWithCountersAndSubtypesForFilter {
            filter,
            count,
            ..
        } = ability.payload
        else {
            panic!("expected filtered ETB counter payload, got {ability:?}");
        };
        assert!(filter.other);
        assert_eq!(filter.controller, Some(PlayerFilter::You));
        assert_eq!(filter.card_types, vec![CardType::Creature]);
        assert!(
            matches!(
                count.unhinted(),
                Value::SourceToughness | Value::ToughnessOf(_)
            ),
            "expected a typed source-toughness count, got {count:?}"
        );
    }

    #[test]
    fn filtered_etb_counter_preserves_unbound_x_for_outer_sentence_binding() {
        for line in [
            "That creature enters with X additional +1/+1 counters on it.",
            "That creature enters with additional X +1/+1 counters on it.",
        ] {
            assert_eq!(parsed_count(parse_line(line)), Value::X, "{line}");
        }
    }

    #[test]
    fn filtered_etb_counter_preserves_plural_subject_surface() {
        let ability = parse_line(
            "Other creatures you control enter with an additional +1/+1 counter on them.",
        );
        let ironsmith_core::StaticAbilityPayload::EntersWithCountersAndSubtypesForFilter {
            filter,
            ..
        } = ability.payload
        else {
            panic!("expected filtered ETB counter payload");
        };
        assert!(filter.has_plural_object_noun_surface());
    }

    #[test]
    fn filtered_etb_counter_where_x_bases_are_typed() {
        let source_counters = parsed_count(parse_line(
            "That creature enters with X additional +1/+1 counters on it, where X is the number of ingredient counters on this enchantment.",
        ));
        assert!(
            source_counters.has_surface_hint(ValueSurfaceHint::WhereXIs),
            "{source_counters:?}"
        );
        assert!(
            matches!(
                source_counters.unhinted(),
                Value::CountersOn(spec, Some(crate::object::CounterType::Named(name)))
                    if matches!(spec.base(), ChooseSpec::Source)
                        && name.as_str() == "ingredient"
            ),
            "{source_counters:?}"
        );

        let mana_value = parsed_count(parse_line(
            "That creature enters with X additional +1/+1 counters on it, where X is its mana value minus 4.",
        ));
        assert!(
            matches!(
                mana_value.unhinted(),
                Value::Add(left, right)
                    if matches!(
                        left.unhinted(),
                        Value::ManaValueOf(spec)
                            if matches!(spec.base(), ChooseSpec::Tagged(tag) if tag.as_str() == crate::tag::CompilerReferenceTag::It.as_str())
                    ) && matches!(right.unhinted(), Value::Fixed(-4))
            ),
            "{mana_value:?}"
        );

        let colors = parsed_count(parse_line(
            "That creature enters with X additional +1/+1 counters on it, where X is the number of colors of mana spent to cast it.",
        ));
        assert!(
            matches!(colors.unhinted(), Value::ColorsOfManaSpentToCastThisSpell),
            "{colors:?}"
        );
    }

    #[test]
    fn filter_etb_for_each_history_values_preserve_provenance() {
        let lands = lex("for each land that entered the battlefield under your control this turn");
        let lands = parse_enters_with_additional_counter_for_each_value(&lands)
            .expect("land history should not hard-error")
            .expect("land history should parse");
        assert!(lands.has_surface_hint(ValueSurfaceHint::ForEach));
        let Value::TurnHistoryCount(TurnHistoryCount::EnteredBattlefield(filter)) =
            lands.unhinted()
        else {
            panic!("expected typed battlefield-entry history, got {lands:?}");
        };
        assert_eq!(filter.card_types, vec![CardType::Land]);
        assert_eq!(filter.controller, Some(PlayerFilter::You));
        assert_eq!(filter.zone, None);

        let deaths = lex("for each creature that died under your control this turn");
        let deaths = parse_enters_with_additional_counter_for_each_value(&deaths)
            .expect("death history should not hard-error")
            .expect("death history should parse");
        assert!(deaths.has_surface_hint(ValueSurfaceHint::ForEach));
        let Value::TurnHistoryCount(TurnHistoryCount::Died { filter, .. }) = deaths.unhinted()
        else {
            panic!("expected typed death history, got {deaths:?}");
        };
        assert_eq!(filter.card_types, vec![CardType::Creature]);
        assert_eq!(filter.controller, Some(PlayerFilter::You));
        assert_eq!(filter.zone, None);

        let opponents = lex("for each opponent who lost life this turn");
        let opponents = parse_enters_with_additional_counter_for_each_value(&opponents)
            .expect("life-loss history should not hard-error")
            .expect("life-loss history should parse");
        assert!(opponents.has_surface_hint(ValueSurfaceHint::ForEach));
        assert!(matches!(
            opponents.unhinted(),
            Value::TurnHistoryCount(TurnHistoryCount::PlayersLostLife(PlayerFilter::Opponent))
        ));
    }

    #[test]
    fn filtered_etb_counter_lines_keep_subject_and_history_filters() {
        let future = parse_line(
            "Each creature you control enters with an additional +1/+1 counter on it for each land that entered the battlefield under your control this turn.",
        );
        assert_eq!(
            future.id(),
            crate::static_abilities::StaticAbilityId::EnterWithCountersForFilter
        );
        let debug = format!("{future:#?}");
        assert!(debug.contains("TurnHistoryCount"), "{debug}");
        assert!(debug.contains("EnteredBattlefield"), "{debug}");
        assert!(debug.contains("Creature"), "{debug}");
        assert!(debug.contains("Land"), "{debug}");
        assert!(debug.matches("controller: Some(").count() >= 2, "{debug}");

        let gev = parse_line(
            "Other creatures you control enter with an additional +1/+1 counter on them for each opponent who lost life this turn.",
        );
        let debug = format!("{gev:#?}");
        assert!(debug.contains("other: true"), "{debug}");
        assert!(debug.contains("PlayersLostLife"), "{debug}");
        assert!(debug.contains("Opponent"), "{debug}");

        let gorma = parse_line(
            "Nontoken creatures you control enter with an additional +1/+1 counter on them for each creature that died under your control this turn.",
        );
        let debug = format!("{gorma:#?}");
        assert!(debug.contains("nontoken: true"), "{debug}");
        assert!(debug.contains("TurnHistoryCount"), "{debug}");
        assert!(debug.contains("Died"), "{debug}");
        assert!(debug.matches("controller: Some(").count() >= 2, "{debug}");
    }

    #[test]
    fn filtered_etb_for_each_count_scales_explicit_counter_plurality() {
        let ability = parse_line(
            "Creatures you control enter with two additional +1/+1 counters on them for each opponent who lost life this turn.",
        );
        let debug = format!("{ability:#?}");
        assert!(debug.contains("Add("), "{debug}");
        assert_eq!(debug.matches("PlayersLostLife(").count(), 2, "{debug}");
    }

    #[test]
    fn filtered_etb_mana_source_values_are_typed_for_coin_and_kalain() {
        for (line, expected_type, include_source_noun) in [
            (
                "Each creature you control enters with an additional +1/+1 counter on it for each mana from an artifact source spent to cast it.",
                "Artifact",
                true,
            ),
            (
                "Other creatures you control enter with an additional +1/+1 counter on them for each mana from a Treasure spent to cast them.",
                "Treasure",
                false,
            ),
        ] {
            let ability = parse_line(line);
            let debug = format!("{ability:#?}");
            assert!(
                debug.contains("ManaFromSourceSpentToCastThisSpell")
                    && debug.contains(expected_type)
                    && debug.contains(&format!("include_source_noun: {include_source_noun}")),
                "unexpected typed mana-source ETB ability for {line}: {debug}"
            );
        }
    }
}

fn parse_spell_cast_enters_with_additional_counter_for_filter_line(
    tokens: &[OwnedLexToken],
) -> Result<Option<StaticAbility>, CardTextError> {
    let words = crate::lexer::token_word_refs(tokens);
    let Some(parsed) = etb_grammar::parse_spell_cast_enters_additional_counter_tokens(tokens)
    else {
        return Ok(None);
    };
    let spell_filter_tokens = trim_edge_punctuation(parsed.spell_filter_tokens);
    let condition_tokens = trim_edge_punctuation(parsed.condition_tokens);
    let entry_tokens = trim_edge_punctuation(parsed.entry_tokens);

    let Some(condition) =
        parse_snow_mana_of_any_spell_color_spent_to_cast_it_condition(&condition_tokens)
    else {
        return Ok(None);
    };

    let Some(mut filter) = parse_enters_with_counter_object_filter_tokens(&spell_filter_tokens)
    else {
        return Ok(None);
    };
    if !matches!(filter.zone, Some(Zone::Stack)) {
        return Ok(None);
    }
    filter.zone = Some(Zone::Battlefield);
    filter.stack_kind = None;
    filter.has_mana_cost = false;
    filter.controller = Some(PlayerFilter::You);

    let counter_type = parse_counter_type_from_tokens(&entry_tokens).ok_or_else(|| {
        CardTextError::ParseError(format!(
            "unsupported counter type for spell-cast ETB replacement (clause: '{}')",
            words.join(" ")
        ))
    })?;
    let count = parse_additional_counter_count_from_tokens(&entry_tokens);

    Ok(Some(
        StaticAbility::enters_with_counters_and_subtypes_for_filter(
            filter,
            counter_type,
            count,
            Vec::new(),
        )
        .with_condition(condition),
    ))
}

fn parse_snow_mana_of_any_spell_color_spent_to_cast_it_condition(
    tokens: &[OwnedLexToken],
) -> Option<PredicateAst> {
    etb_grammar::parse_snow_mana_of_spell_color_condition_tokens(tokens)
        .then_some(PredicateAst::SnowManaOfAnySpellColorSpentToCastThisSpell)
}

fn parse_additional_counter_count_from_tokens(tokens: &[OwnedLexToken]) -> Value {
    let additional_idx = crate::grammar::primitives::locate_token_index(tokens, |token| {
        etb_token_word_is(token, ETB_ADDITIONAL_WORD)
    });
    let Some(additional_idx) = additional_idx else {
        return Value::Fixed(1);
    };

    if additional_idx > 0
        && let Some((parsed, _)) = parse_number(&tokens[additional_idx - 1..additional_idx])
    {
        return Value::Fixed(parsed as i32);
    }
    if let Some((parsed, _)) = parse_number(&tokens[additional_idx + 1..]) {
        return Value::Fixed(parsed as i32);
    }
    Value::Fixed(1)
}

pub fn parse_as_enters_becomes_characteristics_for_filter_line(
    tokens: &[OwnedLexToken],
) -> Result<Option<StaticAbility>, CardTextError> {
    // Source-token recognition can retain a balanced reminder after a quoted
    // filter operand. Remove only parenthetical groups with the checked
    // shared helper; every executable token outside them still must match.
    if let Some(without_reminders)=crate::util::strip_parenthetical_tokens_checked(tokens) {
        let clean=crate::util::trim_edge_punctuation_tokens(&without_reminders);
        if let Some(enter)=clean.iter().position(|token|token.matches_any_word(&["enter","enters"])) {
            let tail=crate::lexer::parser_token_word_refs(&clean[enter+1..]);
            if tail == ["face", "down"] || tail == ["face-down"] {
                let filter=parse_object_filter(&clean[..enter],false)?;
                crate::word_claims::claim_tokens(&clean[enter..]);
                return Ok(Some(StaticAbility::enters_face_down_for_filter(filter)));
            }
        }
    }

    let clause_words = crate::lexer::token_word_refs(tokens);
    let Some(as_enters) = etb_grammar::parse_as_enters_tokens(tokens) else {
        return Ok(None);
    };

    let Some(becomes) =
        etb_grammar::parse_it_becomes_additional_type_tail_tokens(as_enters.tail_tokens)
    else {
        return Ok(None);
    };
    let descriptor_word_view =
        crate::grammar::primitives::TokenWordView::new(becomes.descriptor_tokens);
    let descriptor_words = descriptor_word_view.word_refs();

    let mut descriptor_idx = 0usize;
    if descriptor_words
        .get(descriptor_idx)
        .is_some_and(|word| etb_word_is_any(word, ETB_ARTICLE_WORDS))
    {
        descriptor_idx += 1;
    }
    let Some(pt_word) = descriptor_words.get(descriptor_idx) else {
        return Ok(None);
    };
    let (power, toughness) = match parse_pt_modifier(pt_word) {
        Ok(parsed) => parsed,
        Err(_) => return Ok(None),
    };
    descriptor_idx += 1;

    if descriptor_idx >= descriptor_words.len() {
        return Ok(None);
    }

    let subject_tokens = trim_commas(as_enters.subject_tokens);
    let filter = parse_object_filter(&subject_tokens, false)?;

    let characteristic_words = &descriptor_words[descriptor_idx..];
    let mut card_types = Vec::new();
    let mut subtypes = Vec::new();
    for descriptor in characteristic_words.iter().copied().filter(|word| {
        !etb_word_is_any(word, ETB_ARTICLE_WORDS) && !etb_word_is(word, ETB_AND_WORD)
    }) {
        if parse_color(descriptor).is_some() {
            return Err(CardTextError::ParseError(format!(
                "unsupported color-changing as-enters characteristic replacement (clause: '{}')",
                clause_words.join(" ")
            )));
        }
        if let Some(card_type) = parse_card_type(descriptor) {
            crate::slice_primitives::push_unique(&mut card_types, card_type);
            continue;
        }
        if let Some(subtype) = parse_subtype_flexible(descriptor) {
            crate::slice_primitives::push_unique(&mut subtypes, subtype);
            continue;
        }
        return Err(CardTextError::ParseError(format!(
            "unsupported as-enters characteristic descriptor '{}' (clause: '{}')",
            descriptor,
            clause_words.join(" ")
        )));
    }

    if card_types.is_empty() && subtypes.is_empty() {
        return Ok(None);
    }
    // "becomes a 7/7 Dinosaur creature": the whole descriptor (article,
    // P/T, types) was read above.
    crate::word_claims::claim_tokens(becomes.descriptor_tokens);

    Ok(Some(StaticAbility::enters_with_characteristics_for_filter(
        filter, card_types, subtypes, power, toughness,
    )))
}

/// "As this creature enters, flip a coin. If the coin comes up heads, this
/// creature enters as a 5/2 creature with haste. If it comes up tails, this
/// creature enters as a 2/5 creature with defender." (Molten Sentry): one of
/// two entry characteristics, picked by the flip rather than a player.
pub fn parse_as_enters_coin_flip_characteristics_line(
    tokens: &[OwnedLexToken],
) -> Result<Option<StaticAbility>, CardTextError> {
    let clause_words = crate::lexer::token_word_refs(tokens);
    let Some(enters) = clause_words.iter().position(|word| *word == "enters") else {
        return Ok(None);
    };
    if clause_words.first() != Some(&"as")
        || enters < 2
        || clause_words.get(enters + 1..enters + 4) != Some(&["flip", "a", "coin"][..])
    {
        return Ok(None);
    }
    let subject = &clause_words[1..enters];
    let rest = &clause_words[enters + 4..];
    // Each branch: "if <the coin|it> comes up <face> <subject> enters as <option>".
    let branch = |words: &[&str], face: &str| -> Option<(usize, usize)> {
        let start = match words {
            ["if", "the", "coin", "comes", "up", f, ..] if *f == face => 6,
            ["if", "it", "comes", "up", f, ..] if *f == face => 5,
            _ => return None,
        };
        let after_subject = words.get(start..start + subject.len())
            .filter(|candidate| *candidate == subject)
            .map(|_| start + subject.len())?;
        (words.get(after_subject..after_subject + 2) == Some(&["enters", "as"][..]))
            .then_some((after_subject + 2, start))
    };
    let Some((heads_start, _)) = branch(rest, "heads") else {
        return Ok(None);
    };
    let Some(tails_if) = rest
        .iter()
        .enumerate()
        .skip(heads_start)
        .find_map(|(idx, word)| (*word == "if").then_some(idx))
    else {
        return Ok(None);
    };
    let Some((tails_start, _)) = branch(&rest[tails_if..], "tails") else {
        return Ok(None);
    };
    let heads = parse_pt_choice_characteristic_options(&rest[heads_start..tails_if], &clause_words)?;
    let tails = parse_pt_choice_characteristic_options(&rest[tails_if + tails_start..], &clause_words)?;
    let ([heads], [tails]) = (heads.as_slice(), tails.as_slice()) else {
        return Ok(None);
    };
    // The flip and both face branches, matched word for word.
    crate::word_claims::claim_words(&clause_words[..enters + 4]);
    crate::word_claims::claim_words(&rest[..heads_start]);
    crate::word_claims::claim_words(&rest[tails_if..tails_if + tails_start]);
    let subject_text = subject.join(" ");
    let display = format!(
        "As {subject_text} enters, flip a coin. If the coin comes up heads, {subject_text} enters as {}. If it comes up tails, {subject_text} enters as {}",
        render_pt_choice_characteristic_options(std::slice::from_ref(heads)),
        render_pt_choice_characteristic_options(std::slice::from_ref(tails)),
    );
    Ok(Some(StaticAbility::power_toughness_options_at_random_as_enters(
        vec![heads.clone(), tails.clone()],
        display,
    )))
}

pub fn parse_as_enters_or_turns_face_up_pt_choice_line(
    tokens: &[OwnedLexToken],
) -> Result<Option<StaticAbility>, CardTextError> {
    let clause_words = crate::lexer::token_word_refs(tokens);
    let Some(as_enters) = etb_grammar::parse_as_enters_tokens(tokens) else {
        return Ok(None);
    };

    let subject_clause = LexedClause::new(as_enters.subject_tokens);
    if etb_grammar::parse_etb_self_subject_tokens(as_enters.subject_tokens).is_none() {
        return Ok(None);
    }

    if let Some(choice_tokens) =
        etb_grammar::parse_it_becomes_your_choice_of_prefix_tokens(as_enters.tail_tokens)
    {
        let choice_words = crate::lexer::token_word_refs(choice_tokens);
        let options = parse_pt_choice_characteristic_options(&choice_words, &clause_words)?;
        if options.is_empty() {
            return Ok(None);
        }
        let subject = subject_clause.text();
        let retains_types = choice_words
            .ends_with(&["in", "addition", "to", "its", "other", "types"]);
        let display = format!(
            "As {subject} enters, it becomes your choice of {}{}",
            render_pt_choice_characteristic_options(&options),
            if retains_types { " in addition to its other types" } else { "" }
        );
        return Ok(Some(
            StaticAbility::choose_power_toughness_options_as_enters_or_turns_face_up(
                options, display,
            )
            .with_pt_choice_enters_only(),
        ));
    }

    let Some(choice_tokens) = etb_grammar::parse_face_up_choice_tail_tokens(as_enters.tail_tokens)
    else {
        return Ok(None);
    };
    let choice_words = crate::lexer::token_word_refs(choice_tokens);
    let [first_word, separator, second_word] = choice_words.as_slice() else {
        return Ok(None);
    };
    if *separator != "or" {
        return Ok(None);
    }

    let first = parse_pt_modifier(first_word).map_err(|_| {
        CardTextError::ParseError(format!(
            "unsupported power/toughness choice '{}' (clause: '{}')",
            first_word,
            clause_words.join(" ")
        ))
    })?;
    let second = parse_pt_modifier(second_word).map_err(|_| {
        CardTextError::ParseError(format!(
            "unsupported power/toughness choice '{}' (clause: '{}')",
            second_word,
            clause_words.join(" ")
        ))
    })?;

    // The choice's connective between the two characteristics.
    crate::word_claims::claim_words(&choice_words[1..2]);
    let subject = subject_clause.text();
    let display = format!(
        "As {subject} enters or is turned face up, it becomes your choice of {}/{} or {}/{}",
        first.0, first.1, second.0, second.1
    );
    Ok(Some(
        StaticAbility::choose_power_toughness_as_enters_or_turns_face_up(
            vec![first, second],
            display,
        ),
    ))
}

fn parse_pt_choice_characteristic_options(
    words: &[&str],
    clause_words: &[&str],
) -> Result<Vec<PowerToughnessChoiceOption>, CardTextError> {
    let mut options = Vec::new();
    let mut idx = 0usize;
    // The list's connectives and articles, read as each option is split off.
    let mut frame: Vec<&str> = Vec::new();
    while idx < words.len() {
        let option_start = idx;
        if words[idx] == "or" {
            frame.push(words[idx]);
            idx += 1;
        }
        if matches!(words.get(idx).copied(), Some("a" | "an")) {
            frame.push(words[idx]);
            idx += 1;
        }
        let Some(pt_word) = words.get(idx).copied() else {
            break;
        };
        let (power, toughness) = match parse_pt_modifier(pt_word) {
            Ok(pt) => pt,
            Err(_) if options.is_empty() => return Ok(Vec::new()),
            Err(_) => {
                return Err(CardTextError::ParseError(format!(
                    "unsupported power/toughness choice '{}' (clause: '{}')",
                    pt_word,
                    clause_words.join(" ")
                )));
            }
        };
        idx += 1;

        let mut card_types = Vec::new();
        let mut added_subtypes = Vec::new();
        while let Some(word) = words.get(idx) {
            if let Some(card_type) = parse_card_type(word) {
                card_types.push(card_type);
            } else if let Some(subtype) = parse_subtype_word(word) {
                added_subtypes.push(subtype);
            } else if matches!(*word, "permanent" | "object") {
                idx += 1;
                break;
            } else {
                break;
            }
            idx += 1;
        }
        if card_types.is_empty() && added_subtypes.is_empty()
            && !matches!(words.get(idx.wrapping_sub(1)), Some(&"permanent" | &"object")) {
            return Err(CardTextError::ParseError(format!(
                "unsupported power/toughness choice descriptor after '{pt_word}'"
            )));
        }
        // "or a 5/2 creature": the separator, article, P/T and types read above.
        crate::word_claims::claim_words(&words[option_start..idx]);

        let mut abilities = Vec::new();
        if words.get(idx).copied() == Some("with") {
            frame.push(words[idx]);
            idx += 1;
            let ability_start = idx;
            while idx < words.len()
                && words[idx] != "or"
                && !(matches!(words[idx], "a" | "an")
                    && words
                        .get(idx + 1)
                        .is_some_and(|next| parse_pt_modifier(next).is_ok()))
            {
                idx += 1;
            }
            let ability_words = words[ability_start..idx]
                .strip_suffix(&["in", "addition", "to", "its", "other", "types"])
                .unwrap_or(&words[ability_start..idx]);
            frame.extend_from_slice(&words[ability_start + ability_words.len()..idx]);
            abilities = parse_pt_choice_keyword_abilities(ability_words, clause_words)?;
        }

        options.push(PowerToughnessChoiceOption {
            power, toughness, abilities,
            card_types: (!card_types.is_empty()).then_some(card_types),
            added_subtypes,
        });
    }
    crate::word_claims::claim_words(&frame);

    Ok(options)
}

fn parse_pt_choice_keyword_abilities(
    words: &[&str],
    clause_words: &[&str],
) -> Result<Vec<StaticAbility>, CardTextError> {
    if words.is_empty() {
        return Err(CardTextError::ParseError(format!(
            "missing keyword ability in power/toughness choice (clause: '{}')",
            clause_words.join(" ")
        )));
    }

    let action = etb_grammar::parse_pt_choice_keyword_action_words(words);
    let Some(static_ability) = action.and_then(static_ability_for_keyword_action) else {
        return Err(CardTextError::ParseError(format!(
            "unsupported keyword ability '{}' in power/toughness choice (clause: '{}')",
            words.join(" "),
            clause_words.join(" ")
        )));
    };

    Ok(vec![static_ability])
}

fn render_pt_choice_characteristic_options(options: &[PowerToughnessChoiceOption]) -> String {
    let rendered = options
        .iter()
        .map(|option| {
            let mut types = option.added_subtypes.iter().map(ToString::to_string).collect::<Vec<_>>();
            if let Some(card_types) = &option.card_types {
                types.extend(card_types.iter().map(|ty| ty.to_string().to_ascii_lowercase()));
            }
            if types.is_empty() { types.push("creature".into()); }
            let mut text = format!("a {}/{} {}", option.power, option.toughness, types.join(" "));
            if !option.abilities.is_empty() {
                let abilities = option
                    .abilities
                    .iter()
                    .map(|ability| ability.display().to_ascii_lowercase())
                    .collect::<Vec<_>>()
                    .join(" and ");
                text.push_str(" with ");
                text.push_str(&abilities);
            }
            text
        })
        .collect::<Vec<_>>();

    match rendered.as_slice() {
        [] => String::new(),
        [only] => only.clone(),
        [first, second] => format!("{first} or {second}"),
        _ => {
            let mut text = rendered[..rendered.len() - 1].join(", ");
            text.push_str(", or ");
            text.push_str(rendered.last().expect("nonempty options"));
            text
        }
    }
}

#[cfg(test)]
mod party_value_tests {
    use super::*;
    use crate::lexer::lex_line;

    fn lex(text: &str) -> Vec<OwnedLexToken> {
        lex_line(text, 0).expect("party value fixture should lex")
    }

    #[test]
    fn where_x_direct_party_count_uses_party_size_value() {
        assert_eq!(
            parse_where_x_is_number_of_filter_value(&lex(
                "where X is the number of creatures in your party"
            )),
            Some(Value::PartySize(PlayerFilter::You))
        );
    }

    #[test]
    fn where_x_mutation_count_is_not_reduced_to_a_creature_filter() {
        assert_eq!(
            parse_where_x_is_number_of_filter_value(&lex(
                "where X is the number of times this creature has mutated"
            )),
            Some(Value::SourceMutationCount)
        );
    }

    #[test]
    fn greatest_shared_creature_type_count_keeps_its_relational_aggregate() {
        let parsed = parse_where_x_is_greatest_number_of_filter_value(&lex(
            "where X is the greatest number of creatures you control that have a creature type in common",
        ))
        .expect("shared creature-type aggregate should parse");
        let Value::GreatestSharedCreatureTypeCount(filter) = parsed else {
            panic!("expected shared creature-type count, got {parsed:?}");
        };
        assert_eq!(filter.zone, Some(Zone::Battlefield));
        assert_eq!(filter.controller, Some(PlayerFilter::You));
        assert_eq!(filter.card_types, [CardType::Creature]);
    }

    #[test]
    fn ordinary_greatest_controller_count_remains_a_greatest_count() {
        let parsed = parse_where_x_is_greatest_number_of_filter_value(&lex(
            "where X is the greatest number of artifacts an opponent controls",
        ))
        .expect("ordinary greatest count should parse");
        assert!(matches!(parsed, Value::GreatestCount(_)), "{parsed:?}");
    }

    #[test]
    fn where_x_qualified_player_count_keeps_the_hand_threshold() {
        assert_eq!(
            parse_where_x_is_number_of_filter_value(&lex(
                "where X is the number of your opponents with four or more cards in hand"
            )),
            Some(Value::CountPlayersWithCardsInHandAtLeast(
                PlayerFilter::Opponent,
                4,
            ))
        );
    }

    #[test]
    fn opponent_total_life_lost_binding_consumes_complete_clause() {
        assert_eq!(
            parse_value_binding_clause(&lex("where X is the total amount of life your opponents have lost this turn")),
            Some(Value::LifeLostThisTurn(PlayerFilter::Opponent)),
        );
        assert!(parse_value_binding_clause(&lex("where X is the total amount of life your opponents have lost this turn nonsense")).is_none());
    }

    #[test]
    fn value_binding_dispatch_prioritizes_qualified_players_over_all_cards_in_hands() {
        assert_eq!(
            parse_value_binding_clause(&lex(
                "where X is the number of your opponents with four or more cards in hand"
            )),
            Some(Value::CountPlayersWithCardsInHandAtLeast(
                PlayerFilter::Opponent,
                4,
            ))
        );
    }

    #[test]
    fn value_binding_keeps_target_creature_controller_hand_scope_in_difference() {
        let parsed = parse_value_binding_clause(&lex(
            "where X is 7 minus the number of cards in that creature's controller's hand",
        ))
        .expect("target-controller hand difference should parse");
        let Value::Add(_, subtracted) = parsed.unhinted() else {
            panic!("expected a typed difference, got {parsed:#?}");
        };
        let Value::Scaled(count, -1) = subtracted.unhinted() else {
            panic!("expected a subtracted object count, got {parsed:#?}");
        };
        let Value::Count(filter) = count.unhinted() else {
            panic!("expected a counted hand filter, got {parsed:#?}");
        };
        assert_eq!(filter.zone, Some(Zone::Hand));
        assert_eq!(
            filter.owner,
            Some(PlayerFilter::ControllerOf(crate::filter::ObjectRef::Target))
        );
        let mut plain = filter.clone();
        plain.zone = None;
        plain.owner = None;
        assert_eq!(plain, ObjectFilter::default());
    }

    #[test]
    fn where_x_fixed_plus_party_count_uses_party_size_value() {
        let parsed = parse_where_x_is_fixed_plus_number_of_filter_value(&lex(
            "where X is three plus the number of creatures in your party",
        ))
        .expect("fixed-plus party value");
        assert_eq!(
            parsed,
            Value::Add(
                Box::new(Value::Fixed(3)),
                Box::new(Value::PartySize(PlayerFilter::You)),
            )
        );
    }

    #[test]
    fn where_x_party_count_plus_fixed_uses_party_size_value() {
        let parsed = parse_where_x_is_number_of_filter_plus_or_minus_fixed_value(&lex(
            "where X is the number of creatures in your party plus three",
        ))
        .expect("party-plus-fixed value");
        assert_eq!(
            parsed,
            Value::Add(
                Box::new(Value::PartySize(PlayerFilter::You)),
                Box::new(Value::Fixed(3)),
            )
        );
    }

    #[test]
    fn where_x_sum_keeps_party_size_as_one_typed_term() {
        let parsed = parse_where_x_is_sum_of_number_of_filter_values(&lex(
            "where X is the number of creatures in your party plus the number of artifacts you control",
        ))
        .expect("summed party value");
        let Value::Add(left, _) = parsed else {
            panic!("expected summed value, got {parsed:?}");
        };
        assert_eq!(*left, Value::PartySize(PlayerFilter::You));
    }

    #[test]
    fn where_x_relative_selector_list_shares_its_graveyard_domain() {
        let parsed = parse_where_x_is_number_of_filter_value(&lex(
            "where X is the number of cards in your graveyard that are instant cards, sorcery cards, and/or have an Adventure",
        ))
        .expect("relative selector count should parse");
        let Value::Count(filter) = parsed else {
            panic!("expected a typed count, got {parsed:?}");
        };

        assert_eq!(filter.zone, Some(Zone::Graveyard));
        assert_eq!(filter.owner, Some(PlayerFilter::You));
        assert_eq!(filter.card_types, [CardType::Instant, CardType::Sorcery]);
        assert_eq!(filter.subtypes, [Subtype::Adventure]);
        assert!(filter.type_or_subtype_union);
        assert!(filter.any_of.is_empty(), "{filter:#?}");
    }

    #[test]
    fn where_x_creatures_those_players_control_keeps_the_target_player_set() {
        let parsed = parse_where_x_is_number_of_filter_value(&lex(
            "where X is the total number of creatures those players control",
        ))
        .expect("target-player creature count should parse");
        let Value::Count(filter) = parsed else {
            panic!("expected a typed object count, got {parsed:#?}");
        };

        assert_eq!(filter.zone, Some(Zone::Battlefield));
        assert_eq!(filter.card_types, [CardType::Creature]);
        assert_eq!(filter.controller, Some(PlayerFilter::target_player()));
    }

    #[test]
    fn where_x_creatures_you_control_does_not_acquire_a_target_set() {
        let parsed = parse_where_x_is_number_of_filter_value(&lex(
            "where X is the total number of creatures you control",
        ))
        .expect("controller-relative creature count should parse");
        let Value::Count(filter) = parsed else {
            panic!("expected a typed object count, got {parsed:#?}");
        };

        assert_eq!(filter.zone, Some(Zone::Battlefield));
        assert_eq!(filter.card_types, [CardType::Creature]);
        assert_eq!(filter.controller, Some(PlayerFilter::You));
    }
}

#[cfg(test)]
mod spell_cast_history_aggregate_tests {
    use super::*;
    use crate::lexer::lex_line;

    #[test]
    fn greatest_mana_value_exiled_this_way_keeps_prior_effect_provenance() {
        let tokens = lex_line(
            "where X is the greatest mana value among cards exiled this way",
            0,
        )
        .expect("prior-effect aggregate fixture should lex");

        let parsed =
            parse_value_binding_clause(&tokens).expect("prior-effect aggregate should parse");
        let Value::PendingPriorEffectMetric(query) = parsed else {
            panic!("expected pending prior-effect aggregate, got {parsed:?}");
        };

        assert_eq!(
            query.metric,
            ironsmith_core::EffectMetric::GreatestManaValue
        );
        assert_eq!(
            query.action,
            Some(ironsmith_core::PriorEffectAction::Exiled)
        );
        assert!(
            query
                .filter
                .as_ref()
                .is_some_and(ObjectFilter::has_explicit_card_noun),
            "{query:#?}"
        );
    }

    #[test]
    fn greatest_mana_value_keeps_spell_history_domain_and_metric() {
        let tokens = lex_line(
            "where X is the greatest mana value among instant and sorcery spells you've cast this turn",
            0,
        )
        .expect("spell-history aggregate fixture should lex");

        let parsed =
            parse_value_binding_clause(&tokens).expect("spell-history aggregate should parse");
        let Value::GreatestManaValue(filter) = parsed else {
            panic!("expected greatest-mana-value aggregate, got {parsed:?}");
        };

        assert_eq!(filter.zone, Some(Zone::Stack));
        assert_eq!(filter.cast_by, Some(PlayerFilter::You));
        assert!(filter.cast_this_turn);
        assert!(filter.has_conjunctive_set_surface());
        assert_eq!(filter.any_of.len(), 2);
        assert!(
            filter.any_of.iter().any(|branch| {
                branch.card_types.as_slice() == [crate::types::CardType::Instant]
            })
        );
        assert!(
            filter.any_of.iter().any(|branch| {
                branch.card_types.as_slice() == [crate::types::CardType::Sorcery]
            })
        );
    }

    #[test]
    fn greatest_power_controlled_as_cast_uses_a_cast_time_snapshot_set() {
        let tokens = lex_line(
            "where X is the greatest power among creatures you controlled as you cast this spell",
            0,
        )
        .expect("cast-time aggregate fixture should lex");

        let parsed = parse_value_binding_clause(&tokens).expect("cast-time aggregate should parse");
        let Value::GreatestPower(filter) = parsed else {
            panic!("expected greatest-power aggregate, got {parsed:?}");
        };

        assert_eq!(filter.zone, Some(Zone::Battlefield));
        assert_eq!(filter.card_types, [crate::types::CardType::Creature]);
        assert_eq!(filter.cast_by, None);
        assert!(filter.tagged_constraints.iter().any(|constraint| {
            constraint.tag.as_str()
                == crate::tag::CompilerReferenceTag::CastControlledObjects.as_str()
                && constraint.relation == crate::filter::TaggedOpbjectRelation::IsTaggedObject
        }));
    }

    #[test]
    fn scaled_number_of_filter_keeps_trailing_arithmetic() {
        let tokens = lex_line(
            "where X is twice the number of age counters on this enchantment minus 2",
            0,
        )
        .expect("scaled counter arithmetic fixture should lex");

        let parsed =
            parse_value_binding_clause(&tokens).expect("complete arithmetic value should parse");
        let Value::Add(left, right) = parsed.unhinted() else {
            panic!("expected additive value expression, got {parsed:?}");
        };
        assert!(
            matches!(left.unhinted(), Value::Scaled(_, 2)),
            "expected twice-scaled counter term, got {left:?}"
        );
        assert_eq!(right.unhinted(), &Value::Fixed(-2));
        assert!(
            format!("{left:?}").contains("Age"),
            "expected age-counter basis, got {left:?}"
        );
    }
}

#[cfg(test)]
mod chosen_entry_controller_grammar_tests {
    use super::*;
    #[test]
    fn source_entry_controller_choice_consumes_complete_clause() {
        for text in ["This creature enters under the control of an opponent of your choice.","This permanent enters the battlefield under the control of an opponent of your choice."] {
            let tokens=crate::lexer::lex_line(text,0).unwrap();
            let ability=parse_enters_under_chosen_control_line(&tokens).unwrap().expect("source entry choice");
            assert!(matches!(ability.payload,ironsmith_core::StaticAbilityPayload::EntersUnderChosenControl(PlayerFilter::Opponent)));
        }
        for text in ["Another creature enters under the control of an opponent of your choice.","This creature enters under the control of an opponent of your choice and draw a card.","This creature enters under the control of an opponent of their choice."] {
            let tokens=crate::lexer::lex_line(text,0).unwrap();
            assert!(parse_enters_under_chosen_control_line(&tokens).unwrap().is_none(),"accepted wrong subject, residue, or chooser: {text}");
        }
    }
}

#[cfg(test)]
mod investigate_count_binding_tests {
    use super::*;

    #[test]
    fn investigate_count_binds_a_specific_action_and_opponent_set() {
        let tokens = crate::lexer::lex_line("where X is one plus the number of opponents who investigated this way", 0).unwrap();
        let Value::Add(one, metric) = parse_value_binding_clause_lexed(&tokens).unwrap() else { panic!("expected one plus a participant count"); };
        assert_eq!(*one, Value::Fixed(1));
        let Value::PendingPriorEffectMetric(query) = *metric else { panic!("expected exact-action metric"); };
        assert_eq!(query.action, Some(ironsmith_core::PriorEffectAction::Investigated));
        assert_eq!(query.metric, ironsmith_core::EffectMetric::PlayersWithPositiveCount);
        assert_eq!(query.player, Some(PlayerFilter::Opponent));
        assert_eq!(parse_value_binding_clause(&tokens), parse_value_binding_clause_lexed(&tokens));
    }
}

#[cfg(test)]
mod named_action_history_binding_tests {
    use super::*;

    #[test]
    fn action_histories_bind_before_object_counts_and_keep_arithmetic() {
        for (text, sum) in [
            ("where X is the number of times this permanent has performed the cadence action this turn", false),
            ("where X is the number of times this permanent has performed the rekindle action", false),
            ("where X is the number of times it has performed the cadence action this turn plus the number of times this permanent has performed the cadence action this turn", true),
            ("where X is the number of times this permanent has performed the cadence action plus 2", true),
        ] {
            let tokens = crate::lexer::lex_line(text, 0).unwrap();
            let value = parse_value_binding_clause(&tokens).expect("complete typed action history");
            assert!(format!("{value:?}").contains("NamedActionCount"), "{text}: {value:?}");
            assert_eq!(matches!(value, Value::Add(_, _)), sum, "{text}");
        }
    }

    #[test]
    fn history_binding_rejects_unconsumed_tails() {
        let tokens = crate::lexer::lex_line("where X is the number of times this permanent has performed the cadence action this turn nonsense", 0).unwrap();
        assert!(parse_value_binding_clause(&tokens).is_none());
    }
}
