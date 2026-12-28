//! Conditional and value-bound activation prices. The authored value/condition
//! belongs to the modifier source; the priced activation supplies its targets.
use super::*;
use ironsmith_core::ActivatedAbilityCostCondition;

fn words_are(tokens: &[OwnedLexToken], expected: &[&str]) -> bool {
    crate::lexer::parser_token_word_refs(tokens) == expected
}
fn unsupported(tokens: &[OwnedLexToken], part: &str) -> CardTextError {
    CardTextError::ParseError(format!(
        "unsupported typed activated-ability cost {part} (clause: '{}')",
        render_token_slice(tokens)
    ))
}

/// The typed price reading; its words count as read only when it builds the
/// ability.
pub(super) fn parse(tokens: &[OwnedLexToken]) -> Result<Option<StaticAbility>, CardTextError> {
    crate::word_claims::speculative_keep_if(
        || parse_typed_price(tokens),
        |result| matches!(result, Ok(Some(_))),
    )
}

fn parse_typed_price(tokens: &[OwnedLexToken]) -> Result<Option<StaticAbility>, CardTextError> {
    let sentences = crate::grammar::structure::split_lexed_sentences(tokens);
    let Some(first) = sentences.first() else {
        return Ok(None);
    };
    let first = crate::util::trim_edge_punctuation_tokens(first);
    let Some(cost_index) = first
        .iter()
        .position(|token| token.matches_word("cost") || token.matches_word("costs"))
    else {
        return Ok(None);
    };
    let subject = &first[..cost_index];
    let subject_words = crate::lexer::parser_token_word_refs(subject);
    let (filter, this_ability, equipment_ability) = if subject_words == ["this", "ability"] {
        (ObjectFilter::source(), true, false)
    } else if subject_words.starts_with(&["activated", "abilities", "of"]) {
        (parse_object_filter(&subject[3..], false)?, false, false)
    } else if matches!(
        subject_words.as_slice(),
        ["enchanted", "artifact's", "activated", "abilities"]
            | ["enchanted", "artifacts", "activated", "abilities"]
    ) {
        let mut reference = subject[..2].to_vec();
        reference[1] = OwnedLexToken::word("artifact", reference[1].span);
        (parse_object_filter(&reference, false)?, false, false)
    } else if matches!(
        subject_words.as_slice(),
        ["this", "equipment's", "equip", "ability"] | ["this", "equipments", "equip", "ability"]
    ) {
        (ObjectFilter::source(), false, true)
    } else {
        return Ok(None);
    };
    let amount_tokens = &first[cost_index + 1..];
    // "This ability costs {1}{U} less to activate ..." (Flying Drone): a
    // reduction naming colored symbols removes those exact symbols from the
    // ability's own printed cost (CR 118.7); lowering folds it into that cost.
    let colored_reduction = this_ability
        .then(|| parse_cost_modifier_mana_cost(amount_tokens))
        .flatten()
        .filter(|(cost, _)| {
            !cost.has_x()
                && cost.pips().iter().any(|pip| {
                    pip.iter()
                        .any(|symbol| !matches!(symbol, crate::mana::ManaSymbol::Generic(_)))
                })
        });
    let Some((amount, used)) = colored_reduction
        .as_ref()
        .map(|(_, used)| (Value::Fixed(0), *used))
        .or_else(|| parse_cost_modifier_amount(amount_tokens))
    else {
        return Ok(None);
    };
    let remainder = &amount_tokens[used..];
    let Some(direction) = remainder.first().and_then(OwnedLexToken::as_word) else {
        return Ok(None);
    };
    if !matches!(direction, "less" | "more")
        || remainder.len() < 3
        || !words_are(&remainder[1..3], &["to", "activate"])
    {
        return Ok(None);
    }
    // "<less|more> to activate" is the direction this price builds.
    crate::word_claims::claim_tokens(&remainder[..3]);
    let tail = crate::util::trim_edge_punctuation_tokens(&remainder[3..]);
    if colored_reduction.is_some()
        && (direction == "more"
            || tail
                .first()
                .is_some_and(|token| token.is_any_word(&["where", "for"])))
    {
        return Err(unsupported(tokens, "colored amount"));
    }
    // This extension owns dynamic surcharges printed on their own activation.
    // Cross-source/general activation taxes retain their established reader.
    if direction == "more" && !this_ability {
        return Ok(None);
    }
    let extended_subject =
        !this_ability && !subject_words.starts_with(&["activated", "abilities", "of"]);
    let extended_tail = tail
        .first()
        .is_some_and(|token| token.is_any_word(&["if", "where", "during", "as"]));
    if direction == "less" && !extended_subject && !extended_tail {
        return Ok(None);
    }

    let mut minimum = None;
    if sentences.len() > 1 {
        if sentences.len() != 2 {
            return Err(unsupported(tokens, "trailing sentences"));
        }
        let words = crate::lexer::parser_token_word_refs(sentences[1]);
        if words
            != [
                "this", "effect", "can't", "reduce", "the", "mana", "in", "that", "cost", "to",
                "less", "than", "one", "mana",
            ]
            && words
                != [
                    "this", "effect", "cant", "reduce", "the", "mana", "in", "that", "cost", "to",
                    "less", "than", "one", "mana",
                ]
        {
            return Err(unsupported(tokens, "minimum sentence"));
        }
        crate::word_claims::claim_tokens(sentences[1]);
        minimum = Some(1);
    }
    let mut predicate = None;
    let mut target_condition = equipment_ability
        .then_some(ActivatedAbilityCostCondition::EquipAbility { targeting: None });
    let mut multiplier = None;
    let reduction = match amount.unhinted() {
        Value::Fixed(value) if *value >= 0 => *value as u32,
        Value::X => 1,
        _ => return Err(unsupported(tokens, "amount")),
    };
    if tail.first().is_some_and(|token| token.is_word("where")) {
        if !matches!(amount.unhinted(), Value::X) {
            return Err(unsupported(tokens, "unbound amount"));
        }
        multiplier = if words_are(
            tail,
            &[
                "where", "x", "is", "the", "power", "of", "the", "creature", "it", "targets",
            ],
        ) {
            crate::word_claims::claim_tokens(tail);
            Some(Value::PowerOf(Box::new(ChooseSpec::target(
                ChooseSpec::Object(ObjectFilter::creature()),
            ))))
        } else {
            let (value, loss) = crate::parse_loss::capture(|| parse_value_binding_clause_lexed(tail));
            if loss.is_lossy() { return Err(unsupported(tokens, "where-X value")); }
            value
        };
        if multiplier.is_none() {
            return Err(unsupported(tokens, "where-X value"));
        }
    } else if matches!(amount.unhinted(), Value::X) {
        return Err(unsupported(tokens, "unbound X"));
    } else if tail.first().is_some_and(|token| token.is_word("if")) {
        let condition = &tail[1..];
        if condition.len() > 2 && words_are(&condition[..2], &["it", "targets"]) {
            // Keep the authored cardinality out of the object filter.
            // "Targets two creatures you control" counts matching targets.
            let (target_count, used) = parse_number(&condition[2..])
                .filter(|(count, used)| *count > 1 && !equipment_ability && *used < condition.len() - 2)
                .unwrap_or((1, 0));
            let target = parse_object_filter(&condition[2 + used..], false)?;
            // "if it targets": the connector and target verb are this reading.
            crate::word_claims::claim_tokens(&tail[..3 + used]);
            target_condition = Some(if equipment_ability {
                ActivatedAbilityCostCondition::EquipAbility {
                    targeting: Some(target),
                }
            } else {
                ActivatedAbilityCostCondition::TargetsExactly {
                    count: target_count as usize,
                    filter: target,
                }
            });
        } else {
            predicate = Some(parse_static_condition_clause(condition)?);
        }
    } else if tail.len() > 3 && words_are(&tail[..3], &["as", "long", "as"]) {
        crate::word_claims::claim_tokens(&tail[..3]);
        predicate = Some(parse_static_condition_clause(&tail[3..])?);
    } else if words_are(tail, &["during", "your", "turn"]) {
        // The whole condition tail is the your-turn predicate.
        crate::word_claims::claim_tokens(tail);
        predicate = Some(PredicateAst::YourTurn);
    } else if tail.len() >= 2 && words_are(&tail[..2], &["for", "each"]) {
        multiplier = parse_dynamic_cost_modifier_value(tail)?;
        if multiplier.is_none() {
            return Err(unsupported(tokens, "for-each value"));
        }
        // This connector belongs to the validated multiplier clause; its
        // quantity and object filter retain their independent value readers.
        crate::word_claims::claim_tokens(&tail[..2]);
    } else if !tail.is_empty() {
        return Err(unsupported(tokens, "tail"));
    }

    if direction == "more" {
        // Surcharges use the same independently matched subject/cost frame as
        // reductions, even though their constructor returns before that path.
        claim_price_frame(subject, &subject_words, &first[cost_index..=cost_index], &sentences);
        // The increase representation and scope binding are handled by the
        // same engine total-cost pipeline as fixed activation surcharges.
        return build_increase(
            filter,
            this_ability,
            target_condition,
            reduction,
            multiplier,
            predicate,
            tokens,
        );
    }
    let display_tokens = if predicate.is_some() {
        &first[..cost_index + 1 + used + 3]
    } else {
        tokens
    };
    let mut ability = StaticAbility::reduce_activated_ability_costs_with_display(
        filter,
        reduction,
        minimum,
        render_token_slice(display_tokens)
            .trim()
            .trim_end_matches('.'),
    );
    if let ironsmith_core::StaticAbilityPayload::ActivatedAbilityCostReduction {
        multiplier: slot,
        reduction_mana,
        ..
    } = &mut ability.payload
    {
        *slot = multiplier;
        *reduction_mana = colored_reduction.map(|(cost, _)| cost);
    }
    if let Some(condition) = target_condition {
        ability = ability.with_activated_ability_cost_condition(condition);
    }
    if this_ability {
        ability = ability.with_activated_ability_cost_condition(
            ActivatedAbilityCostCondition::ThisAbility {
                ability_index: None,
            },
        );
    }
    if let Some(condition) = predicate {
        ability = ability.with_condition(condition);
    }
    claim_price_frame(subject, &subject_words, &first[cost_index..=cost_index], &sentences);
    Ok(Some(ability))
}

/// The price frame every reading above shares: the subject's fixed head
/// ("activated abilities of", "enchanted artifact's activated abilities",
/// "this ability", "this equipment's equip ability"), the cost verb and the
/// one-mana minimum sentence when it was read into `minimum`.
fn claim_price_frame(
    subject: &[OwnedLexToken],
    subject_words: &[&str],
    cost_verb: &[OwnedLexToken],
    sentences: &[&[OwnedLexToken]],
) {
    let head_len = if subject_words.starts_with(&["activated", "abilities", "of"]) {
        3
    } else {
        subject.len()
    };
    crate::word_claims::claim_tokens(&subject[..head_len.min(subject.len())]);
    crate::word_claims::claim_tokens(cost_verb);
    if let Some(minimum_sentence) = sentences.get(1) {
        crate::word_claims::claim_tokens(minimum_sentence);
    }
}

fn build_increase(
    filter: ObjectFilter,
    this_ability: bool,
    target_condition: Option<ActivatedAbilityCostCondition>,
    amount: u32,
    multiplier: Option<Value>,
    predicate: Option<PredicateAst>,
    tokens: &[OwnedLexToken],
) -> Result<Option<StaticAbility>, CardTextError> {
    let value = match multiplier {
        Some(value) => scale_dynamic_cost_modifier_value(value, amount as i32),
        None => Value::Fixed(amount as i32),
    };
    let cost = crate::model::CompilerCost::DynamicMana(
        ironsmith_core::DynamicManaCost::generic_equal_to(value),
    );
    let mut ability = StaticAbility::increase_activated_ability_costs(
        filter,
        ironsmith_core::TotalCost::from_costs(vec![cost]),
    );
    if let ironsmith_core::StaticAbilityPayload::ActivatedAbilityCostIncrease { display, .. } =
        &mut ability.payload
    {
        *display = Some(
            render_token_slice(tokens)
                .trim()
                .trim_end_matches('.')
                .into(),
        );
    }
    if let Some(condition) = target_condition {
        ability = ability.with_activated_ability_cost_condition(condition);
    }
    if this_ability {
        ability = ability.with_activated_ability_cost_condition(
            ActivatedAbilityCostCondition::ThisAbility {
                ability_index: None,
            },
        );
    }
    if let Some(condition) = predicate {
        ability = ability.with_condition(condition);
    }
    Ok(Some(ability))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn read(text: &str) -> StaticAbility {
        parse(&crate::lexer::lex_line(text, 0).unwrap())
            .unwrap()
            .unwrap()
    }
    #[test]
    fn predicates_values_and_source_scopes_are_typed() {
        for text in [
            "This ability costs {2} less to activate if you control a legendary creature.",
            "This ability costs {3} less to activate if there are five or more mana values among cards in your graveyard.",
            "This ability costs {1} less to activate during your turn.",
            "This ability costs {4} less to activate if an opponent controls four or more nonbasic lands.",
            "This ability costs {3} less to activate if you attacked with a Spacecraft this turn.",
        ] {
            let debug = format!("{:?}", read(text));
            assert!(
                debug.contains("Conditional") && debug.contains("ThisAbility"),
                "{text}: {debug}"
            );
        }
        for text in [
            "Activated abilities of creatures you control cost {X} less to activate, where X is this creature's power. This effect can't reduce the mana in that cost to less than one mana.",
            "This ability costs {X} less to activate, where X is the greatest power among Wurms you control.",
            "This ability costs {X} less to activate, where X is the power of the creature it targets.",
            "This ability costs {X} less to activate, where X is the number of differently named lands you control.",
        ] {
            let ability = read(text);
            assert!(
                matches!(
                    ability.payload,
                    ironsmith_core::StaticAbilityPayload::ActivatedAbilityCostReduction {
                        multiplier: Some(_),
                        ..
                    }
                ),
                "{text}: {ability:?}"
            );
        }
        let ability =
            read("This ability costs {2} less to activate if it targets a colorless creature.");
        assert!(matches!(
            ability.payload,
            ironsmith_core::StaticAbilityPayload::ActivatedAbilityCostReduction {
                condition: Some(ActivatedAbilityCostCondition::All(_)),
                ..
            }
        ));
    }
    #[test]
    fn new_readings_consume_the_complete_supported_surface() {
        for text in [
            "This ability costs {X} less to activate, where X is an unknown amount.",
            "This ability costs {2} less to activate if elephants dance.",
            "This ability costs {X} less to activate, where X is the greatest power among Wurms you control banana.",
        ] {
            assert!(
                parse(&crate::lexer::lex_line(text, 0).unwrap()).is_err(),
                "{text}"
            );
        }
    }
}

#[cfg(test)]
mod intrinsic_surcharge_claim_tests {
    use super::*;
    #[test]
    fn own_surcharge_claims_only_its_complete_typed_frame_and_value() {
        let text="This ability costs {1} more to activate for each +1/+1 counter on this permanent.";
        let tokens=crate::lexer::lex_line(text,0).unwrap();
        let (result,claims)=crate::word_claims::scoped(||parse(&tokens));
        assert!(matches!(result,Ok(Some(_))),"{result:?}");
        assert!(crate::word_claims::unclaimed_words(&tokens,&claims).is_empty(),"unread={:?}",crate::word_claims::unclaimed_words(&tokens,&claims));
        let tokens=crate::lexer::lex_line("This ability costs {1} more to activate nonsense.",0).unwrap();
        let (result,claims)=crate::word_claims::scoped(||parse(&tokens));
        assert!(!matches!(result,Ok(Some(_))));
        assert!(!crate::word_claims::unclaimed_words(&tokens,&claims).is_empty(),"unrecognized tail cannot be claimed by the frame");
    }
}
