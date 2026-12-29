use crate::cards::builders::CharacteristicActionAst;
fn split_attached_keyword_condition_suffix(
    ability_tokens: &[OwnedLexToken],
    subject: attached_grammar::AttachedSubject,
) -> Result<(Vec<OwnedLexToken>, Option<PredicateAst>), CardTextError> {
    let ability_tokens = trim_edge_punctuation(ability_tokens);
    let parsed = attached_grammar::split_attached_condition_suffix_tokens(&ability_tokens);
    let condition = match parsed {
        attached_grammar::AttachedConditionSuffix::None { .. } => None,
        attached_grammar::AttachedConditionSuffix::Clause {
            condition_tokens, ..
        } => Some(if let Some(partner_tokens) = attached_grammar::parse_attached_combat_partner_condition_tokens(condition_tokens) {
            let mut filter = parse_object_filter(partner_tokens, false)?;
            filter.zone = Some(Zone::Battlefield);
            let host_tag = if subject.is_equipped() {
                crate::tag::CompilerReferenceTag::Equipped
            } else {
                crate::tag::CompilerReferenceTag::Enchanted
            };
            filter.in_combat_with = Some(crate::filter::ObjectRef::tagged(host_tag.bind()));
            PredicateAst::CountComparison {
                count: AnthemCountExpression::MatchingFilter(filter),
                comparison: crate::effect::Comparison::GreaterThanOrEqual(1),
                display: None,
            }
        } else {
            let host_tag = if subject.is_equipped() {
                crate::tag::CompilerReferenceTag::Equipped
            } else {
                crate::tag::CompilerReferenceTag::Enchanted
            };
            let condition = parse_static_condition_clause(condition_tokens)?;
            // "Enchanted creature has ... as long as it's untapped" refers
            // to the bearer. Explicit "this Aura" still refers to the source.
            let bearer = condition_tokens.first().is_some_and(|word| {
                word.matches_word("it") || word.matches_word("its") || word.matches_word("it's")
            });
            match condition {
                PredicateAst::Source(SourcePredicateAst::SourceIsUntapped) if bearer =>
                    PredicateAst::AttachedToSourceMatches(ObjectFilter::default().untapped()),
                PredicateAst::Source(SourcePredicateAst::SourceIsTapped) if bearer =>
                    PredicateAst::AttachedToSourceMatches(ObjectFilter::default().tapped()),
                other => bind_attached_host_controller_condition(other, host_tag),
            }
        }),
        attached_grammar::AttachedConditionSuffix::YourTurn { .. } => {
            Some(PredicateAst::YourTurn)
        }
        attached_grammar::AttachedConditionSuffix::OtherTurns { .. } => Some(
            PredicateAst::Not(Box::new(PredicateAst::YourTurn)),
        ),
    };
    Ok((trim_edge_punctuation(parsed.ability_tokens()), condition))
}

/// "Enchanted creature has shroud as long as its controller controls another
/// creature": `its controller` is the attached object's controller and
/// `another` is measured against the attached object, not the Aura or
/// Equipment whose static ability evaluates the condition.
fn bind_attached_host_controller_condition(
    condition: PredicateAst,
    host_tag: crate::tag::CompilerReferenceTag,
) -> PredicateAst {
    fn bind_filter(mut filter: ObjectFilter, host_tag: crate::tag::CompilerReferenceTag) -> ObjectFilter {
        filter.controller = Some(crate::filter::PlayerFilter::ControllerOf(
            crate::filter::ObjectRef::tagged(host_tag.bind()),
        ));
        if filter.other {
            filter.other = false;
            filter = filter.not_tagged(host_tag.bind());
        }
        filter
    }
    let is_unbound_its_controller = |filter: &ObjectFilter| {
        matches!(
            &filter.controller,
            Some(crate::filter::PlayerFilter::ControllerOf(crate::filter::ObjectRef::Target))
        )
    };
    match condition {
        PredicateAst::Player(PlayerPredicateAst::PlayerControls {
            player: PlayerAst::ItsController,
            filter,
        }) => PredicateAst::CountComparison {
            count: AnthemCountExpression::MatchingFilter(bind_filter(filter, host_tag)),
            comparison: crate::effect::Comparison::GreaterThanOrEqual(1),
            display: None,
        },
        PredicateAst::CountComparison {
            count: AnthemCountExpression::MatchingFilter(filter),
            comparison,
            display,
        } if is_unbound_its_controller(&filter) => PredicateAst::CountComparison {
            count: AnthemCountExpression::MatchingFilter(bind_filter(filter, host_tag)),
            comparison,
            display,
        },
        PredicateAst::Not(inner) => PredicateAst::Not(Box::new(
            bind_attached_host_controller_condition(*inner, host_tag),
        )),
        PredicateAst::And(left, right) => PredicateAst::And(
            Box::new(bind_attached_host_controller_condition(*left, host_tag)),
            Box::new(bind_attached_host_controller_condition(*right, host_tag)),
        ),
        PredicateAst::Or(left, right) => PredicateAst::Or(
            Box::new(bind_attached_host_controller_condition(*left, host_tag)),
            Box::new(bind_attached_host_controller_condition(*right, host_tag)),
        ),
        other => other,
    }
}

/// The filter an unbound `it` denotes when the line is about an attached object.
///
/// The clause read a battlefield-scoped filter, but matching it against the
/// attached object ignores that object's current zone — the same normalization
/// reference resolution applies to an `it` with nothing bound to it. A same-name
/// relation still pointing at `__it__` describes a comparison *set*, and that
/// set's zone is meaningful, so it is left alone.
fn attached_object_host_filter(mut filter: ObjectFilter) -> ObjectFilter {
    let is_same_name_comparison_set = filter.tagged_constraints.iter().any(|constraint| {
        constraint.tag.as_str() == crate::tag::CompilerReferenceTag::It.as_str()
            && constraint.relation == crate::filter::TaggedOpbjectRelation::SameNameAsTagged
    });
    if !is_same_name_comparison_set && filter.zone != Some(crate::zone::Zone::Stack) {
        filter.zone = None;
    }
    filter
}

fn bind_condition_to_attached_object(condition: PredicateAst) -> PredicateAst {
    if let PredicateAst::ValueComparison { left, operator, right } = &condition {
        let characteristic = match left.unhinted() {
            Value::PowerOf(spec) => Some((true, spec)),
            Value::ToughnessOf(spec) => Some((false, spec)),
            _ => None,
        };
        if let Some((power, spec)) = characteristic
            && (matches!(spec.base(), ChooseSpec::Source)
                || matches!(spec.base(), ChooseSpec::Tagged(tag) if tag.as_str() == crate::tag::CompilerReferenceTag::It.as_str()))
            && spec.source_reference_surface().is_some_and(|surface| surface.display_text() == "it")
        {
            use crate::effect::ValueComparisonOperator as Op;
            use crate::filter::Comparison;
            let comparison = match (operator, right.unhinted()) {
                (Op::Equal, Value::Fixed(n)) => Comparison::Equal(*n),
                (Op::NotEqual, Value::Fixed(n)) => Comparison::NotEqual(*n),
                (Op::LessThan, Value::Fixed(n)) => Comparison::LessThan(*n),
                (Op::LessThanOrEqual, Value::Fixed(n)) => Comparison::LessThanOrEqual(*n),
                (Op::GreaterThan, Value::Fixed(n)) => Comparison::GreaterThan(*n),
                (Op::GreaterThanOrEqual, Value::Fixed(n)) => Comparison::GreaterThanOrEqual(*n),
                (Op::Equal, _) => Comparison::EqualExpr(Box::new(right.clone())),
                (Op::NotEqual, _) => Comparison::NotEqualExpr(Box::new(right.clone())),
                (Op::LessThan, _) => Comparison::LessThanExpr(Box::new(right.clone())),
                (Op::LessThanOrEqual, _) => Comparison::LessThanOrEqualExpr(Box::new(right.clone())),
                (Op::GreaterThan, _) => Comparison::GreaterThanExpr(Box::new(right.clone())),
                (Op::GreaterThanOrEqual, _) => Comparison::GreaterThanOrEqualExpr(Box::new(right.clone())),
            };
            let mut filter = ObjectFilter::default();
            if power { filter.power = Some(comparison); } else { filter.toughness = Some(comparison); }
            return PredicateAst::AttachedToSourceMatches(filter);
        }
    }
    match condition {
        PredicateAst::TargetMatches(filter) => {
            PredicateAst::AttachedToSourceMatches(filter)
        }
        // "as long as it's an enchantment" on an attached-object line is about
        // the attached object; recognition knows that here, so the predicate
        // says so rather than leaving an unbound `it` for lowering to guess at.
        PredicateAst::ItMatches(filter) => {
            PredicateAst::AttachedToSourceMatches(attached_object_host_filter(filter))
        }
        PredicateAst::Not(inner) => PredicateAst::Not(Box::new(
            bind_condition_to_attached_object(*inner),
        )),
        PredicateAst::And(left, right) => PredicateAst::And(
            Box::new(bind_condition_to_attached_object(*left)),
            Box::new(bind_condition_to_attached_object(*right)),
        ),
        PredicateAst::Or(left, right) => PredicateAst::Or(
            Box::new(bind_condition_to_attached_object(*left)),
            Box::new(bind_condition_to_attached_object(*right)),
        ),
        other => other,
    }
}

fn bind_static_ability_condition_to_attached_object(ability: &mut StaticAbilityAst) {
    let condition = match ability {
        StaticAbilityAst::AttachedStaticAbilityGrant { condition, .. }
        | StaticAbilityAst::AttachedKeywordActionGrant { condition, .. } => condition,
        StaticAbilityAst::Static(ability) => {
            let ironsmith_core::StaticAbilityPayload::Anthem(anthem) = &mut ability.payload else {
                return;
            };
            &mut anthem.condition
        }
        _ => return,
    };
    if let Some(found) = condition.take() {
        *condition = Some(bind_condition_to_attached_object(found));
    }
}

fn explicit_attached_subject_tokens(tokens: &[OwnedLexToken]) -> Option<&[OwnedLexToken]> {
    if let Some(parsed) = attached_grammar::parse_attached_transform_tokens(tokens) {
        return Some(parsed.subject_tokens);
    }
    if let Some(parsed) = attached_grammar::parse_attached_has_tokens(tokens) {
        return Some(parsed.subject_tokens);
    }
    if attached_grammar::parse_attached_combat_restriction_tokens(tokens).is_some() {
        // Every currently modeled attached subject is the adjective/noun pair
        // `enchanted|equipped creature|permanent|land|artifact|equipment`.
        return tokens.get(..2);
    }
    let words = crate::lexer::parser_token_word_refs(tokens);
    if matches!(
        words.get(..3),
        Some([
            "enchanted" | "equipped" | "fortified",
            "artifact" | "creature" | "land" | "permanent",
            "get" | "gets"
        ])
    ) {
        return tokens.get(..2);
    }
    None
}

fn parse_attached_loses_all_abilities_and_has_line(
    tokens: &[OwnedLexToken],
    subject_tokens: &[OwnedLexToken],
) -> Result<Option<Vec<StaticAbilityAst>>, CardTextError> {
    let words = crate::lexer::token_word_refs(tokens);
    if !matches!(
        words.get(..5),
        Some(["loses", "all", "abilities", "and", "has"])
    ) {
        return Ok(None);
    }
    let has_idx = crate::slice_primitives::select_position(tokens, |token| token.is_word("has"))
        .expect("matched attached ability grant");
    let mut grant_tokens = subject_tokens.to_vec();
    grant_tokens.extend_from_slice(&tokens[has_idx..]);
    let Some(mut grants) = parse_enchanted_creature_has_line(&grant_tokens)? else {
        return Ok(None);
    };
    let filter = parse_object_filter(subject_tokens, false)?;
    // "loses all abilities and": the removal read above, joined to the grant.
    crate::word_claims::claim_tokens(&tokens[..has_idx]);
    let mut abilities = vec![StaticAbility::remove_all_abilities(filter).into()];
    abilities.append(&mut grants);
    Ok(Some(abilities))
}

fn parse_attached_combat_restriction_and_loses_all_abilities_line(
    tokens: &[OwnedLexToken],
    subject_tokens: &[OwnedLexToken],
) -> Result<Option<Vec<StaticAbilityAst>>, CardTextError> {
    let Some(loss_idx) =
        crate::slice_primitives::select_position(tokens, |token| token.is_word("loses"))
    else {
        return Ok(None);
    };
    let Some(and_idx) =
        crate::slice_primitives::select_last_position(&tokens[..loss_idx], |token| {
            token.is_word("and")
        })
    else {
        return Ok(None);
    };
    if !crate::word_primitives::parse_sequence_complete(
        &crate::lexer::token_word_refs(&tokens[loss_idx..]),
        &["loses", "all", "abilities"],
    ) {
        return Ok(None);
    }

    let mut restriction_tokens = subject_tokens.to_vec();
    restriction_tokens.extend_from_slice(trim_edge_punctuation(&tokens[..and_idx]).as_slice());
    let Some(restriction) = parse_attached_cant_attack_or_block_line(&restriction_tokens)? else {
        return Ok(None);
    };
    let filter = parse_object_filter(subject_tokens, false)?;
    Ok(Some(vec![
        restriction,
        StaticAbility::remove_all_abilities(filter).into(),
    ]))
}

/// Parse a carried attached-object grant followed by `loses all other
/// abilities` as separate typed layer-6 operations.
fn parse_attached_keyword_grant_and_loses_all_other_abilities_line(
    tokens: &[OwnedLexToken],
    subject_tokens: &[OwnedLexToken],
) -> Result<Option<Vec<StaticAbilityAst>>, CardTextError> {
    let Some(spec) = attached_grammar::parse_attached_keyword_grant_and_loss_tokens(tokens) else {
        return Ok(None);
    };
    let grant_tokens = trim_edge_punctuation(spec.grant_tokens);
    let Some(actions) = parse_ability_line(&grant_tokens) else {
        return Ok(None);
    };
    if actions.is_empty() {
        return Ok(None);
    }
    let clause_text = crate::lexer::render_token_slice(tokens);
    let filter = parse_object_filter(subject_tokens, false)?;
    let subject = crate::lexer::token_word_refs(subject_tokens).join(" ");
    let mut abilities = Vec::with_capacity(actions.len() + 1);
    // "Other" excludes the abilities granted by this same instruction.
    // Apply the removal before the grants in the shared ability layer.
    abilities.push(StaticAbility::remove_all_abilities(filter).into());
    for action in actions {
        reject_unimplemented_keyword_actions(std::slice::from_ref(&action), &clause_text)?;
        if !action.lowers_to_static_ability() {
            return Ok(None);
        }
        abilities.push(StaticAbilityAst::AttachedKeywordActionGrant {
            display: crate::model::ast::AttachedGrantDisplay::has(
                &subject,
                action.display_text().to_ascii_lowercase()
            ),
            action,
            condition: None,
            protection_does_not_remove_controlled_attachments: false,
        });
    }
    Ok(Some(abilities))
}

pub fn parse_attached_conditional_loses_all_abilities_line(
    tokens: &[OwnedLexToken],
) -> Result<Option<Vec<StaticAbilityAst>>, CardTextError> {
    let Some(comma_idx) = crate::slice_primitives::select_position(tokens, OwnedLexToken::is_comma)
    else {
        return Ok(None);
    };
    let words = crate::lexer::parser_token_word_refs(tokens);
    if !crate::word_primitives::parse_any_sequence_prefix(
        &words,
        &[
            &["as", "long", "as", "enchanted"],
            &["as", "long", "as", "equipped"],
        ],
    ) {
        return Ok(None);
    }
    let tail_words = crate::lexer::parser_token_word_refs(&tokens[comma_idx + 1..]);
    if !crate::word_primitives::parse_sequence_complete(
        &tail_words,
        &["it", "loses", "all", "abilities"],
    ) {
        return Ok(None);
    }
    let condition_tokens = trim_edge_punctuation(&tokens[3..comma_idx]);
    let condition = parse_static_condition_clause(&condition_tokens)?;
    if !matches!(condition, PredicateAst::AttachedToSourceMatches(_)) {
        return Ok(None);
    }
    let subject_words = crate::lexer::parser_token_word_refs(&condition_tokens);
    let subject = subject_words
        .get(..2)
        .map(|words| words.join(" "))
        .unwrap_or_else(|| "attached permanent".to_string());
    Ok(Some(vec![StaticAbilityAst::AttachedStaticAbilityGrant {
        ability: Box::new(StaticAbilityAst::Static(
            StaticAbility::remove_all_abilities(ObjectFilter::source()),
        )),
        display: format!("{subject} loses all abilities").into(),
        condition: Some(condition),
    }]))
}

/// Carry an explicit attached-object subject into a following `It ...`
/// sentence before splitting, then reuse the typed attached-object parsers.
pub fn parse_carried_attached_subject_line(
    tokens: &[OwnedLexToken],
) -> Result<Option<Vec<StaticAbilityAst>>, CardTextError> {
    let sentences = crate::lexer::split_lexed_sentences(tokens);
    let [first, trailing @ ..] = sentences.as_slice() else {
        return Ok(None);
    };
    if trailing.is_empty() {
        return Ok(None);
    }
    let Some(subject_tokens) = explicit_attached_subject_tokens(first) else {
        return Ok(None);
    };
    let Some(mut abilities) = parse_static_ability_ast_line_lexed_single(first)? else {
        return Ok(None);
    };

    // Reorder leading `As long as ..., it ...` continuations into the
    // equivalent explicit-subject trailing-condition form.
    if trailing.iter().all(|sentence| {
        split_as_long_as_condition_prefix_lexed(sentence).is_some_and(|split| {
            split
                .remainder_tokens
                .first()
                .is_some_and(|token| token.is_word("it"))
        })
    }) {
        for sentence in trailing {
            let split = split_as_long_as_condition_prefix_lexed(sentence)
                .expect("validated leading as-long-as continuation");
            let mut explicit = subject_tokens.to_vec();
            explicit.extend_from_slice(&split.remainder_tokens[1..]);
            explicit.extend_from_slice(&sentence[..3]);
            if let Some(condition_tail) =
                attached_grammar::strip_attached_condition_pronoun(split.condition_tokens)
            {
                explicit.extend_from_slice(subject_tokens);
                explicit.extend(crate::lexer::synthetic_word_tokens(["is"]));
                explicit.extend_from_slice(condition_tail);
            } else {
                explicit.extend_from_slice(split.condition_tokens);
            }
            let Some(mut parsed) = parse_static_ability_ast_line_lexed_single(&explicit)? else {
                return Ok(None);
            };
            if parsed.is_empty() {
                return Ok(None);
            }
            for ability in &mut parsed {
                bind_static_ability_condition_to_attached_object(ability);
            }
            abilities.append(&mut parsed);
        }
        return Ok(Some(abilities));
    }

    let [second] = trailing else {
        return Ok(None);
    };
    let Some((pronoun, continuation)) = second.split_first() else {
        return Ok(None);
    };
    if !pronoun.is_word("it") {
        return Ok(None);
    }
    let continuation = trim_edge_punctuation(continuation);
    let parsed_continuation = if let Some(parsed) =
        parse_attached_loses_all_abilities_and_has_line(&continuation, subject_tokens)?
    {
        Some(parsed)
    } else if let Some(parsed) = parse_attached_keyword_grant_and_loses_all_other_abilities_line(
        &continuation,
        subject_tokens,
    )? {
        Some(parsed)
    } else {
        parse_attached_combat_restriction_and_loses_all_abilities_line(
            &continuation,
            subject_tokens,
        )?
    };
    let Some(mut continuation_abilities) = parsed_continuation else {
        return Ok(None);
    };
    abilities.append(&mut continuation_abilities);
    Ok(Some(abilities))
}

fn negate_attached_keyword_condition(condition: PredicateAst) -> PredicateAst {
    match condition {
        PredicateAst::Not(inner) => *inner,
        other => PredicateAst::Not(Box::new(other)),
    }
}

fn parse_attached_keyword_actions(ability_tokens: &[OwnedLexToken]) -> Option<Vec<KeywordAction>> {
    let mixed = crate::grammar::anthem_grants::parse_keywords_and_cant_be_blocked_clause(ability_tokens);
    let keyword_tokens = mixed.as_ref().map_or(ability_tokens, |clause| clause.keyword_tokens);
    let mut actions = parse_ability_line(keyword_tokens)?;
    if mixed.is_some() {
        actions.push(KeywordAction::Unblockable);
    }
    Some(actions)
}

fn parse_attached_keyword_action_grants(
    subject: &str,
    ability_tokens: &[OwnedLexToken],
    condition: Option<PredicateAst>,
    clause_text: &str,
    prefer_equipment_grant_for_unconditional_equipped: bool,
) -> Result<Option<Vec<StaticAbilityAst>>, CardTextError> {
    let Some(actions) = parse_attached_keyword_actions(ability_tokens) else {
        return Ok(None);
    };

    let mut actions_to_grant = Vec::new();
    let mut out = Vec::new();
    for action in actions {
        reject_unimplemented_keyword_actions(std::slice::from_ref(&action), clause_text)?;
        if let KeywordAction::Annihilator(amount) = action {
            out.push(StaticAbilityAst::AttachedObjectAbilityGrant {
                ability: parsed_ability_from_ability(annihilator_granted_ability(amount)),
                display: crate::model::ast::AttachedGrantDisplay::has(
                    subject,
                    format!("annihilator {amount}"),
                ),
                condition: condition.clone(),
            });
            continue;
        }
        if let KeywordAction::CumulativeUpkeep { total_cost, text } = action {
            out.push(StaticAbilityAst::AttachedObjectAbilityGrant {
                ability: parsed_ability_from_ability(cumulative_upkeep_granted_ability(total_cost)),
                display: crate::model::ast::AttachedGrantDisplay::has(
                    subject,
                    text.to_ascii_lowercase(),
                ),
                condition: condition.clone(),
            });
            continue;
        }
        if action.lowers_to_static_ability() {
            actions_to_grant.push(action);
        }
    }

    if actions_to_grant.is_empty() && out.is_empty() {
        return Ok(None);
    }

    if prefer_equipment_grant_for_unconditional_equipped && condition.is_none() {
        if !actions_to_grant.is_empty() {
            out.insert(
                0,
                StaticAbilityAst::EquipmentKeywordActionsGrant {
                    actions: actions_to_grant,
                },
            );
        }
    } else {
        for action in actions_to_grant {
            let display =
                crate::model::ast::AttachedGrantDisplay::has(
                    subject,
                    action.display_text().to_ascii_lowercase(),
                );
            out.push(StaticAbilityAst::AttachedKeywordActionGrant {
                action,
                display,
                condition: condition.clone(),
                protection_does_not_remove_controlled_attachments: false,
            });
        }
    }

    Ok(Some(out))
}

fn parse_attached_has_keyword_condition_sentence(
    tokens: &[OwnedLexToken],
) -> Result<Option<(String, PredicateAst, Vec<StaticAbilityAst>)>, CardTextError> {
    let Some(has) = attached_grammar::parse_attached_has_tokens(tokens) else {
        return Ok(None);
    };
    if !matches!(
        has.subject,
        attached_grammar::AttachedSubject::EquippedCreature
            | attached_grammar::AttachedSubject::EnchantedCreature
            | attached_grammar::AttachedSubject::EnchantedPermanent
    ) {
        return Ok(None);
    }
    let subject = has.subject.display();

    let ability_tokens = trim_edge_punctuation(has.ability_tokens);
    if ability_tokens.is_empty() {
        return Ok(None);
    }
    let (ability_tokens, condition) = split_attached_keyword_condition_suffix(&ability_tokens, has.subject)?;
    let Some(condition) = condition.map(bind_condition_to_attached_object) else {
        return Ok(None);
    };
    let clause_text = crate::lexer::render_token_slice(tokens);
    let Some(grants) = parse_attached_keyword_action_grants(
        subject,
        &ability_tokens,
        Some(condition.clone()),
        &clause_text,
        false,
    )?
    else {
        return Ok(None);
    };
    Ok(Some((subject.to_string(), condition, grants)))
}

fn parse_attached_otherwise_has_keyword_sentence(
    tokens: &[OwnedLexToken],
    subject: &str,
    condition: PredicateAst,
) -> Result<Option<Vec<StaticAbilityAst>>, CardTextError> {
    let Some(clause) = crate::grammar::static_line_support::parse_otherwise_ability_clause(tokens)
    else {
        return Ok(None);
    };
    let ability_tokens = trim_edge_punctuation(clause.ability_tokens);
    if ability_tokens.is_empty() {
        return Ok(None);
    }
    let clause_text = crate::lexer::token_word_refs(tokens).join(" ");
    parse_attached_keyword_action_grants(
        subject,
        &ability_tokens,
        Some(condition),
        &clause_text,
        false,
    )
}

pub fn parse_attached_conditional_keyword_otherwise_line(
    tokens: &[OwnedLexToken],
) -> Result<Option<Vec<StaticAbilityAst>>, CardTextError> {
    let sentences = crate::lexer::split_lexed_sentences(tokens);
    let [first, second] = sentences.as_slice() else {
        return Ok(None);
    };

    let Some((subject, condition, mut grants)) =
        parse_attached_has_keyword_condition_sentence(first)?
    else {
        return Ok(None);
    };
    let otherwise_condition = negate_attached_keyword_condition(condition);
    if let Some(mut otherwise_grants) = parse_attached_otherwise_has_keyword_sentence(
        second,
        &subject,
        otherwise_condition.clone(),
    )? {
        grants.append(&mut otherwise_grants);
        return Ok(Some(grants));
    }

    let second_words = crate::lexer::parser_token_word_refs(second);
    if second_words.first().copied() != Some("otherwise") {
        return Ok(None);
    }
    let view = crate::lexer::TokenWordView::new(second);
    let Some(prevention_start) = view.token_index_after_words(1) else {
        return Ok(None);
    };
    let prevention_tokens = trim_edge_punctuation(&second[prevention_start..]);
    let Some(prevention) =
        parse_attached_prevent_all_damage_dealt_by_attached_line(&prevention_tokens)?
    else {
        return Ok(None);
    };
    // "Otherwise,": the negated condition the prevention runs under.
    crate::word_claims::claim_tokens(&second[..prevention_start]);
    grants.push(StaticAbilityAst::ConditionalStaticAbility {
        ability: Box::new(prevention),
        condition: otherwise_condition,
    });
    Ok(Some(grants))
}

/// Parse a conditional attached anthem whose `Otherwise` branch sets base
/// power/toughness and imposes a blocking restriction on the same attached
/// object.
///
/// The ordinary conditional-anthem family owns `Otherwise, it gets P/T` and
/// the ordinary base-P/T family owns `Subject has base power and toughness`.
/// This shape crosses both ownership boundaries, so it must be recognized as
/// one typed static program before either broad family can absorb the second
/// sentence into the first condition's object descriptor.
pub fn parse_attached_conditional_anthem_otherwise_base_and_restriction_line(
    tokens: &[OwnedLexToken],
) -> Result<Option<Vec<StaticAbilityAst>>, CardTextError> {
    let sentences = crate::lexer::split_lexed_sentences(tokens);
    let [first, second] = sentences.as_slice() else {
        return Ok(None);
    };
    let Some(subject_tokens) = explicit_attached_subject_tokens(first) else {
        return Ok(None);
    };
    let Some(true_ability) = parse_anthem_line(first)? else {
        return Ok(None);
    };
    let ironsmith_core::StaticAbilityPayload::Anthem(anthem) = &true_ability.payload else {
        return Ok(None);
    };
    let (Some(filter), Some(condition)) = (anthem.filter.clone(), anthem.condition.clone()) else {
        return Ok(None);
    };

    if let Some((_, tail)) = crate::grammar::primitives::parse_prefix(second, (
        crate::grammar::primitives::kw("otherwise"),
        winnow::combinator::opt(crate::grammar::primitives::comma()),
        crate::grammar::primitives::kw("it"),
    )) {
        let mut restriction_tokens = subject_tokens.to_vec();
        restriction_tokens.extend_from_slice(tail);
        if let Some(mut restriction) = parse_attached_cant_attack_or_block_line(&restriction_tokens)?
            && let StaticAbilityAst::AttachedStaticAbilityGrant { condition: branch_condition, .. } = &mut restriction
        {
            *branch_condition = Some(PredicateAst::Not(Box::new(condition)));
            return Ok(Some(vec![
                StaticAbilityAst::Static(true_ability),
                restriction,
            ]));
        }
    }

    let Some(otherwise) =
        crate::grammar::static_line_support::parse_otherwise_ability_clause(second)
    else {
        return Ok(None);
    };
    let body = trim_edge_punctuation(otherwise.ability_tokens);
    if body.len() < 8
        || !body[0].is_word("base")
        || !body[1].is_word("power")
        || !body[2].is_word("and")
        || !body[3].is_word("toughness")
        || !body[5].is_word("and")
    {
        return Ok(None);
    }
    let Some(modifier) = body[4].as_word() else {
        return Ok(None);
    };
    let Ok((power, toughness)) = parse_pt_modifier_values(modifier) else {
        return Ok(None);
    };
    let (Value::Fixed(power), Value::Fixed(toughness)) = (power, toughness) else {
        return Ok(None);
    };

    let restriction_tail = trim_edge_punctuation(&body[6..]);
    let mut restriction_tokens = subject_tokens.to_vec();
    restriction_tokens.extend_from_slice(&restriction_tail);
    let Some(parsed_restriction) = parse_negated_object_restriction_clause(&restriction_tokens)?
    else {
        return Ok(None);
    };
    if parsed_restriction.target.is_some()
        || !matches!(
            &parsed_restriction.restriction,
            crate::effect::Restriction::BlockSpecificAttacker { .. }
        )
    {
        return Ok(None);
    }

    // "base power and toughness N/N and": the set base size and the joining
    // "and", read above by position.
    crate::word_claims::claim_tokens(&body[..6]);
    let otherwise_condition = PredicateAst::Not(Box::new(condition));
    let set_base = StaticAbility::set_base_power_toughness(filter, power, toughness)
        .with_condition(otherwise_condition.clone());
    let restriction_display = display_text_for_tokens(&restriction_tokens, true);
    let restriction =
        StaticAbility::restriction(parsed_restriction.restriction, restriction_display)
            .with_condition(otherwise_condition);

    Ok(Some(vec![
        StaticAbilityAst::Static(true_ability),
        StaticAbilityAst::Static(set_base),
        StaticAbilityAst::Static(restriction),
    ]))
}

pub fn annihilator_granted_ability(amount: u32) -> Ability {
    Ability {
        kind: AbilityKind::Triggered(TriggeredAbility {
            trigger: TriggerSpec::ThisAttacks,
            effects: ironsmith_core::ResolutionProgram::from_effects(vec![
                EffectAst::subject_verb_sacrifice(
                    PlayerAst::Defending,
                    ObjectFilter::permanent(),
                    amount,
                    None,
                ),
            ]),
            choices: vec![],
            intervening_if: None,
            presentation_label: None,
        }),
        designations: Default::default(),
        functional_zones: vec![Zone::Battlefield],
    }
}

fn parse_attached_with_base_power_toughness_clause(
    tokens: &[OwnedLexToken],
) -> Result<Option<(i32, i32, bool)>, CardTextError> {
    let spec = attached_grammar::parse_attached_base_power_toughness_tokens(tokens)?;
    // "base power and toughness 1/1 [in addition to its other types]": the
    // complete clause (parse_all) is the set base size.
    if spec.is_some() {
        crate::word_claims::claim_tokens(tokens);
    }
    Ok(spec.map(|spec| (spec.power, spec.toughness, spec.preserve_other_types)))
}

pub fn display_text_for_tokens(tokens: &[OwnedLexToken], capitalize_effect_start: bool) -> String {
    display_text_for_tokens_in_mode(tokens, capitalize_effect_start, false)
}

/// Render authored tokens as display text.
///
/// `effect_text_from_start` marks clauses that carry no activation cost, so a
/// comma inside them separates effect words instead of cost actions.
pub fn display_text_for_tokens_in_mode(
    tokens: &[OwnedLexToken],
    capitalize_effect_start: bool,
    effect_text_from_start: bool,
) -> String {
    let mut text = String::new();
    let mut needs_space = false;
    let mut in_effect_text = effect_text_from_start;
    let mut in_loyalty_cost = false;
    let mut capitalize_next_effect_word = false;
    let mut capitalize_next_cost_action = true;
    let mut last_rendered_as_mana_symbol = false;

    for (token_idx, token) in tokens.iter().enumerate() {
        if let Some(word) = token.as_word() {
            let numeric_like = word
                .chars()
                .all(|ch| ch.is_ascii_digit() || matches!(ch, 'x' | 'X' | '+' | '-' | '/'));
            // "Pay 2 life" counts life, not generic mana.
            let counts_life = tokens
                .get(token_idx + 1)
                .is_some_and(|next| next.is_word("life"));
            let (mut rendered, rendered_as_mana_symbol) = match word {
                "t" => ("{T}".to_string(), true),
                "q" => ("{Q}".to_string(), true),
                _ if in_loyalty_cost || ((in_effect_text || counts_life) && numeric_like) => {
                    (word.to_string(), false)
                }
                _ => match crate::util::parse_mana_symbol(word) {
                    Ok(symbol) => (ManaCost::from_symbols(vec![symbol]).to_oracle(), true),
                    Err(_) => (word.to_string(), false),
                },
            };
            if !in_effect_text
                && capitalize_next_cost_action
                && matches!(
                    word,
                    "sacrifice" | "discard" | "exile" | "remove" | "reveal" | "pay"
                )
                && let Some(first) = rendered.get_mut(0..1)
            {
                first.make_ascii_uppercase();
            }
            if capitalize_next_effect_word {
                if let Some(first) = rendered.get_mut(0..1) {
                    first.make_ascii_uppercase();
                }
                capitalize_next_effect_word = false;
            }
            // Adjacent mana symbols form one cost or amount ("{G}{G}").
            if needs_space
                && !text.is_empty()
                && !(rendered_as_mana_symbol && last_rendered_as_mana_symbol)
            {
                text.push(' ');
            }
            text.push_str(&rendered);
            needs_space = true;
            capitalize_next_cost_action = false;
            last_rendered_as_mana_symbol = rendered_as_mana_symbol;
        } else if matches!(token.kind, crate::lexer::TokenKind::ManaGroup) {
            if needs_space && !text.is_empty() && !last_rendered_as_mana_symbol {
                text.push(' ');
            }
            text.push_str(token.slice.to_ascii_uppercase().as_str());
            needs_space = true;
            capitalize_next_cost_action = false;
            last_rendered_as_mana_symbol = true;
        } else if token.is_colon() {
            text.push(':');
            needs_space = true;
            in_effect_text = true;
            in_loyalty_cost = false;
            capitalize_next_effect_word = capitalize_effect_start;
            last_rendered_as_mana_symbol = false;
        } else if token.is_comma() {
            text.push(',');
            needs_space = true;
            if !in_effect_text {
                capitalize_next_cost_action = true;
            }
            last_rendered_as_mana_symbol = false;
        } else if token.is_period() {
            text.push('.');
            needs_space = true;
            if in_effect_text {
                capitalize_next_effect_word = capitalize_effect_start;
            }
            last_rendered_as_mana_symbol = false;
        } else if token.is_semicolon() {
            text.push(';');
            needs_space = true;
            last_rendered_as_mana_symbol = false;
        } else if token.kind == crate::lexer::TokenKind::LBracket {
            if needs_space && !text.is_empty() {
                text.push(' ');
            }
            text.push('[');
            needs_space = false;
            in_loyalty_cost = true;
            last_rendered_as_mana_symbol = false;
        } else if token.kind == crate::lexer::TokenKind::RBracket {
            text.push(']');
            needs_space = false;
            in_loyalty_cost = false;
            last_rendered_as_mana_symbol = false;
        } else if in_loyalty_cost && token.kind == crate::lexer::TokenKind::Plus {
            text.push('+');
            needs_space = false;
            last_rendered_as_mana_symbol = false;
        } else if in_loyalty_cost && token.kind == crate::lexer::TokenKind::Dash {
            text.push('-');
            needs_space = false;
            last_rendered_as_mana_symbol = false;
        }
    }

    text
}

#[cfg(test)]
#[path = "attached_object_static_lines/attached_static_line_migration_tests.rs"]
mod attached_static_line_migration_tests;

fn parse_attached_granted_activated_line(
    tokens: &[OwnedLexToken],
) -> Result<Option<ParsedAbility>, CardTextError> {
    let edge_trimmed = trim_edge_punctuation(tokens);
    let trimmed = trim_outer_quotes(&edge_trimmed);
    let trimmed = trim_edge_punctuation(trimmed);
    parse_activated_line(&trimmed)
}

fn parse_attached_granted_triggered_line(
    tokens: &[OwnedLexToken],
) -> Result<Option<ParsedAbility>, CardTextError> {
    let edge_trimmed = trim_edge_punctuation(tokens);
    let trimmed = trim_edge_punctuation(&trim_outer_quotes(&edge_trimmed));
    // `"Crash Land — Whenever ..."`: the quoted trigger's ability-word label
    // is its presentation label; the body is the executable trigger.
    if let Some(shape) =
        crate::grammar::effects::labeled_dispatch::parse_leading_effect_label_tokens(&trimmed)
        && shape.kind
            != crate::grammar::effects::labeled_dispatch::LeadingEffectLabelKind::SupportedProcedure
        && attached_grammar::parse_trigger_intro_tokens(shape.body_tokens)
    {
        let label = shape
            .label_tokens
            .iter()
            .filter(|token| token.kind == crate::lexer::TokenKind::Word)
            .map(|token| token.literal_surface().to_string())
            .collect::<Vec<_>>()
            .join(" ");
        let label_tokens = shape.label_tokens.to_vec();
        let label_designation = label.to_ascii_lowercase();
        let body = shape.body_tokens.to_vec();
        if !label.is_empty()
            && let Some(mut parsed) = parse_attached_granted_triggered_line(&body)?
        {
            if let crate::model::CompilerAbilityKindCore::Triggered(triggered) = parsed.kind_mut()
                && triggered.presentation_label.is_none()
            {
                triggered.presentation_label =
                    Some(crate::ability::PresentationLabel::AbilityWord(label));
            }
            let designation = label_designation;
            if !parsed.ability.designations.contains(&designation) {
                parsed.ability.designations.push(designation);
            }
            crate::word_claims::claim_tokens(&label_tokens);
            return Ok(Some(parsed));
        }
    }
    if !attached_grammar::parse_trigger_intro_tokens(&trimmed) {
        return Ok(None);
    }
    let LineAst::Triggered {
        trigger,
        mut effects,
        max_triggers_per_turn,
    } = crate::clause_support::parse_triggered_line_lexed(&trimmed)?
    else {
        return Ok(None);
    };
    if max_triggers_per_turn.is_none() {
        crate::clause_support::preserve_triggered_line_source_boundaries(
            &trimmed,
            &trigger,
            &mut effects,
        );
    }
    let trigger = match trigger_surface::parse_trigger_intro_surface_tokens(&trimmed) {
        Some(intro) => crate::semantic_line_parsing::apply_trigger_intro_surface(
            trigger,
            Some(intro),
        ),
        None => trigger,
    };
    let zones = crate::grammar::functional_zones::granted_trigger_zones(&trigger, &trimmed);
    let parsed = parsed_triggered_ability(
        trigger,
        effects,
        zones,
        trigger_surface::parse_trigger_frequency_condition_tokens(&trimmed, max_triggers_per_turn),
        None,
        ReferenceImports::default(),
    );
    if parsed_triggered_ability_is_empty(&parsed) {
        return Ok(None);
    }
    Ok(Some(parsed))
}

pub fn parse_attached_land_ability_reset_line(
    tokens: &[OwnedLexToken],
) -> Result<Option<Vec<StaticAbilityAst>>, CardTextError> {
    let Some(shape) = attached_grammar::parse_attached_land_ability_reset_tokens(tokens) else {
        return Ok(None);
    };
    let filter = parse_object_filter(shape.subject_tokens, false)?;
    let line_text = crate::lexer::render_token_slice(tokens);
    let mut abilities = vec![
        StaticAbility::set_land_subtypes(filter.clone(), Vec::new()).into(),
        StaticAbility::remove_all_abilities(filter).into(),
    ];

    for ability_tokens in shape.granted_abilities {
        let Some(parsed) = parse_attached_granted_activated_line(ability_tokens)? else {
            return Err(CardTextError::ParseError(format!(
                "unsupported attached land granted ability (clause: '{}')",
                line_text
            )));
        };
        abilities.push(StaticAbilityAst::AttachedObjectAbilityGrant {
            ability: parsed,
            display: crate::model::ast::AttachedGrantDisplay::has(
                "enchanted land",
                display_text_for_tokens(ability_tokens, true),
            ),
            condition: None,
        });
    }

    Ok(Some(abilities))
}

pub(crate) fn parse_nonstatic_keyword_action_as_object_ability(
    action: KeywordAction,
) -> Option<ParsedAbility> {
    match action {
        KeywordAction::Crew {
            amount,
            timing,
            once_per_turn,
        } => {
            let cost =
                ironsmith_core::TotalCost::from_cost(crate::model::CompilerCost::Crew { amount });
            let animate = EffectAst::subject_verb(
                SubjectVerbRoleAst::Actor,
                PlayerAst::Implicit,
                SubjectVerbActionAst::Characteristics(CharacteristicActionAst::AddCardTypes {
                    target: TargetAst::Source(None),
                    card_types: vec![CardType::Creature],
                    duration: crate::effect::Until::EndOfTurn,
                }),
            );
            Some(ParsedAbility {
                ability: Ability {
                    kind: AbilityKind::Activated(
                        crate::model::compiler_semantic::CompilerActivatedAbilityCore {
                            keyword: None,
                            mana_cost: cost,
                            effects: ironsmith_core::ResolutionProgram::from_effects(vec![animate]),
                            choices: Vec::new(),
                            timing,
                            additional_restrictions: once_per_turn
                                .then(|| "Activate only once each turn.".to_string())
                                .into_iter()
                                .collect(),
                            activation_restrictions: vec![],
                            mana_output: None,
                            activation_condition: None,
                            mana_usage_restrictions: vec![],
                            is_loyalty_ability: false,
                        },
                    ),
                    designations: Default::default(),
                    functional_zones: vec![Zone::Battlefield],
                }
                .into(),
                effects_ast: None,
                reference_imports: ReferenceImports::default(),
                trigger_spec: None,
            })
        }
        _ => None,
    }
}

fn parse_attached_nonstatic_keyword_ability(
    tokens: &[OwnedLexToken],
) -> Result<Option<(ParsedAbility, String)>, CardTextError> {
    let ability_tokens = trim_edge_punctuation(tokens);
    if ability_tokens.is_empty() {
        return Ok(None);
    }

    let Some(actions) = parse_ability_line(&ability_tokens) else {
        return Ok(None);
    };
    if actions.len() != 1 {
        return Ok(None);
    }

    let action = actions.into_iter().next().expect("single action exists");
    let Some(parsed) = parse_nonstatic_keyword_action_as_object_ability(action.clone()) else {
        return Ok(None);
    };
    let display = match action {
        KeywordAction::Crew { amount, .. } => format!("Crew {amount}"),
        _ => return Ok(None),
    };
    Ok(Some((parsed, display)))
}

pub use ironsmith_compiler_semantic::keyword_abilities::cumulative_upkeep_granted_ability;

pub fn parse_equipped_creature_has_line(
    tokens: &[OwnedLexToken],
) -> Result<Option<Vec<StaticAbilityAst>>, CardTextError> {
    let Some(has) = attached_grammar::parse_equipped_creature_has_tokens(tokens) else {
        return Ok(None);
    };
    let clause_text = crate::lexer::render_token_slice(tokens);

    let ability_tokens = trim_edge_punctuation(has.ability_tokens);
    if ability_tokens.is_empty() {
        return Ok(None);
    }
    let (ability_tokens, condition) = split_attached_keyword_condition_suffix(&ability_tokens, has.subject)?;
    parse_attached_keyword_action_grants(
        "equipped creature",
        &ability_tokens,
        condition,
        &clause_text,
        true,
    )
}

/// Whether the authored `has` tail opens with a quoted ability.
fn attached_ability_tokens_open_with_quote(raw: &[OwnedLexToken]) -> bool {
    raw.iter()
        .find(|token| !matches!(token.kind, TokenKind::Comma | TokenKind::Period))
        .is_some_and(OwnedLexToken::is_quote)
}

/// `"A" and "B"` (or `"A", "B", and "C"`) after edge trimming has stripped
/// the outer quotes: split at each interior `Quote [,] [and] Quote` seam.
/// Every item must be a whole quoted ability; anything else declines.
fn split_attached_quoted_ability_list<'a>(
    raw: &[OwnedLexToken],
    tokens: &'a [OwnedLexToken],
) -> Option<Vec<&'a [OwnedLexToken]>> {
    if !attached_ability_tokens_open_with_quote(raw) {
        return None;
    }
    let mut items = Vec::new();
    let mut start = 0usize;
    let mut index = 0usize;
    while index < tokens.len() {
        if !tokens[index].is_quote() {
            index += 1;
            continue;
        }
        let mut next = index + 1;
        while tokens
            .get(next)
            .is_some_and(|token| matches!(token.kind, TokenKind::Comma | TokenKind::Period))
        {
            next += 1;
        }
        if tokens.get(next).is_some_and(|token| token.is_word("and")) {
            next += 1;
        }
        if !tokens.get(next)?.is_quote() {
            return None;
        }
        items.push(&tokens[start..index]);
        start = next + 1;
        index = next + 1;
    }
    if items.is_empty() {
        return None;
    }
    items.push(&tokens[start..]);
    items
        .iter()
        .all(|item| !trim_edge_punctuation(item).is_empty())
        .then_some(items)
}

/// One whole quoted static ability granted to the attached object
/// ("You have no maximum hand size"). The granted rule's `you` is the
/// controller of the object that has it.
fn parse_attached_quoted_static_grant(
    subject: &str,
    tokens: &[OwnedLexToken],
    condition: &Option<PredicateAst>,
) -> Option<StaticAbilityAst> {
    let tokens = trim_edge_punctuation(tokens);
    if tokens.is_empty() {
        return None;
    }
    let mut with_period = tokens.clone();
    with_period.push(OwnedLexToken::period(crate::TextSpan::synthetic()));
    let abilities = if let Some(restriction)=parse_complete_quoted_static_restriction(&tokens) {
        vec![StaticAbilityAst::Static(restriction)]
    } else {match parse_static_ability_ast_line_lexed(&tokens) {
        Ok(Some(abilities)) if !abilities.is_empty() => abilities,
        _ => match parse_static_ability_ast_line_lexed(&with_period) {
            Ok(Some(abilities)) if !abilities.is_empty() => abilities,
            _ => return None,
        },
    }};
    let [ability]: [StaticAbilityAst; 1] = abilities.try_into().ok()?;
    Some(StaticAbilityAst::AttachedStaticAbilityGrant {
        ability: Box::new(ability),
        display: crate::model::ast::AttachedGrantDisplay::has_quoted(
            subject,
            display_text_for_tokens_in_mode(&tokens, true, true),
        ),
        condition: condition.clone(),
    })
}

/// One item of a quoted grant list: activated, triggered, or static.
fn parse_attached_quoted_ability_grant(
    subject: &str,
    item: &[OwnedLexToken],
    condition: &Option<PredicateAst>,
) -> Result<Option<StaticAbilityAst>, CardTextError> {
    let tokens = trim_edge_punctuation(item);
    if tokens.is_empty() {
        return Ok(None);
    }
    if let Some(parsed) = parse_attached_granted_activated_line(&tokens)? {
        return Ok(Some(StaticAbilityAst::AttachedObjectAbilityGrant {
            ability: parsed,
            display: crate::model::ast::AttachedGrantDisplay::has(
                subject,
                display_text_for_tokens(&tokens, true),
            ),
            condition: condition.clone(),
        }));
    }
    if let Some(parsed) = parse_attached_granted_triggered_line(&tokens)? {
        return Ok(Some(StaticAbilityAst::AttachedObjectAbilityGrant {
            ability: parsed,
            display: crate::model::ast::AttachedGrantDisplay::has(
                subject,
                display_text_for_tokens_in_mode(&tokens, false, true)
            ),
            condition: condition.clone(),
        }));
    }
    Ok(parse_attached_quoted_static_grant(subject, &tokens, condition))
}

/// `has [keywords,] custom keyword "<name>"[, and "<ability>"]...`: the
/// opaque identity marker is one attached static grant, independent of each
/// keyword or quoted ability granted alongside it.
fn parse_attached_custom_keyword_grant_list(
    subject: &str,
    grant_prefix: &[OwnedLexToken],
    tokens: &[OwnedLexToken],
    condition: &Option<PredicateAst>,
    clause_text: &str,
) -> Result<Option<Vec<StaticAbilityAst>>, CardTextError> {
    let has_marker = tokens.windows(3).any(|window| {
        window[0].matches_word("custom") && window[1].matches_word("keyword") && window[2].is_quote()
    });
    // A conditional suffix was split off the trimmed list; this reader only
    // owns the complete unconditional list.
    if !has_marker || condition.is_some() {
        return Ok(None);
    }
    let mut items: Vec<&[OwnedLexToken]> = Vec::new();
    let mut start = 0usize;
    let mut quoted = false;
    for (index, token) in tokens.iter().enumerate() {
        if token.is_quote() {
            quoted = !quoted;
            continue;
        }
        if !quoted && (token.kind == crate::lexer::TokenKind::Comma || token.is_word("and")) {
            items.push(&tokens[start..index]);
            start = index + 1;
        }
    }
    if quoted {
        return Ok(None);
    }
    items.push(&tokens[start..]);
    // Quotes delimit items here; only list punctuation is trimmed.
    let trim_list_punctuation = |item: &[OwnedLexToken]| {
        let is_list_punctuation = |token: &OwnedLexToken| {
            matches!(
                token.kind,
                crate::lexer::TokenKind::Comma
                    | crate::lexer::TokenKind::Period
                    | crate::lexer::TokenKind::Semicolon
            )
        };
        let start = item.iter().position(|token| !is_list_punctuation(token)).unwrap_or(item.len());
        let end = item.iter().rposition(|token| !is_list_punctuation(token)).map_or(start, |end| end + 1);
        item[start..end.max(start)].to_vec()
    };
    let items = items
        .into_iter()
        .map(trim_list_punctuation)
        .filter(|item| !item.is_empty())
        .collect::<Vec<_>>();
    let mut grants = Vec::new();
    for item in items {
        if let Some(markers) =
            crate::effect_sentences::parse_custom_keyword_identity_grant_component(&item)?
        {
            for marker in markers {
                let crate::cards::builders::GrantedAbilityAst::StaticAbility(ability) = marker
                else {
                    return Ok(None);
                };
                grants.push(StaticAbilityAst::AttachedStaticAbilityGrant {
                    ability,
                    display: crate::model::ast::AttachedGrantDisplay::has(
                        subject,
                        display_text_for_tokens(&item, true),
                    ),
                    condition: condition.clone(),
                });
            }
            continue;
        }
        if item.first().is_some_and(OwnedLexToken::is_quote) {
            if let Some(grant) = parse_attached_quoted_ability_grant(subject, &item, condition)? {
                grants.push(grant);
                continue;
            }
            // The complete `<attached subject> has "<rule>"` reader owns
            // quoted statics the item-level reader does not know.
            let mut line = grant_prefix.to_vec();
            line.extend(item.iter().cloned());
            line.push(OwnedLexToken::period(crate::TextSpan::synthetic()));
            let Some(abilities) = parse_filter_has_granted_ability_line(&line)? else {
                return Ok(None);
            };
            grants.extend(abilities);
            continue;
        }
        let Some(keyword_grants) =
            parse_attached_keyword_action_grants(subject, &item, condition.clone(), clause_text, false)?
        else {
            return Ok(None);
        };
        grants.extend(keyword_grants);
    }
    Ok((!grants.is_empty()).then_some(grants))
}

pub fn parse_enchanted_creature_has_line(
    tokens: &[OwnedLexToken],
) -> Result<Option<Vec<StaticAbilityAst>>, CardTextError> {
    crate::clause_support::validate_protection_static_line(tokens)?;
    let tokens = super::grammar::line_families::parse_visible_line_tokens(tokens);
    let Some(has) = attached_grammar::parse_enchanted_has_tokens(tokens) else {
        return Ok(None);
    };
    let clause_text = crate::lexer::render_token_slice(tokens);
    let subject = has.subject.display();
    const PROTECTION_ATTACHMENT_EXCEPTION: &[&str] = &[
        "this",
        "effect",
        "doesn't",
        "remove",
        "auras",
        "and",
        "equipment",
        "you",
        "control",
        "that",
        "are",
        "already",
        "attached",
        "to",
        "it",
    ];
    const PROTECTION_ATTACHMENT_EXCEPTION_ASCII: &[&str] = &[
        "this",
        "effect",
        "doesnt",
        "remove",
        "auras",
        "and",
        "equipment",
        "you",
        "control",
        "that",
        "are",
        "already",
        "attached",
        "to",
        "it",
    ];
    let line_words = crate::lexer::parser_token_word_refs(tokens);
    let protection_attachment_exception = crate::word_primitives::any_sequence_occurs(
        &line_words,
        &[
            PROTECTION_ATTACHMENT_EXCEPTION,
            PROTECTION_ATTACHMENT_EXCEPTION_ASCII,
        ],
    );

    let mut ability_tokens = trim_edge_punctuation(has.ability_tokens);
    if ability_tokens.is_empty() {
        return Ok(None);
    }

    let mut condition: Option<PredicateAst> = None;
    let (parsed_ability_tokens, parsed_condition) =
        split_attached_keyword_condition_suffix(&ability_tokens, has.subject)?;
    if parsed_condition.is_some() {
        condition = parsed_condition;
        ability_tokens = parsed_ability_tokens;
    }

    if let Some(snow) = attached_grammar::parse_chosen_landwalk_tokens(&ability_tokens) {
        let display = if snow {
            format!("{subject} has snow landwalk of the chosen type")
        } else {
            format!("{subject} has landwalk of the chosen type")
        };
        return Ok(Some(vec![StaticAbilityAst::AttachedChosenLandwalkGrant {
            snow,
            display,
            condition,
        }]));
    }

    if let Some(grants) =
        parse_attached_custom_keyword_grant_list(subject, &tokens[..=has.has_token], has.ability_tokens, &condition, &clause_text)?
    {
        return Ok(Some(grants));
    }

    // `"A" and "B"`: whole quoted abilities, each its own continuous
    // attachment grant (Nerd Rage: a static "You have no maximum hand size"
    // plus a triggered ability). Without this arm the line falls through to
    // the one-shot `gains` grammar.
    if let Some(items) = split_attached_quoted_ability_list(has.ability_tokens, &ability_tokens) {
        let mut grants = Vec::with_capacity(items.len());
        for item in items {
            let Some(grant) = parse_attached_quoted_ability_grant(subject, item, &condition)? else {
                return Ok(None);
            };
            grants.push(grant);
        }
        return Ok(Some(grants));
    }

    // A single `has` clause may grant ordinary keywords followed by a quoted
    // activated ability. Parse those heterogeneous halves independently.
    for split in attached_grammar::parse_attached_ability_splits_tokens(&ability_tokens)
        .into_iter()
        .rev()
    {
        let keyword_tokens = trim_edge_punctuation(split.keyword_tokens);
        let activated_tokens = trim_edge_punctuation(split.granted_tokens);
        let Some(mut grants) = parse_attached_keyword_action_grants(
            subject,
            &keyword_tokens,
            condition.clone(),
            &clause_text,
            false,
        )?
        else {
            continue;
        };
        let Some(parsed) = parse_attached_granted_activated_line(&activated_tokens)?
            .or(parse_attached_granted_triggered_line(&activated_tokens)?) else {
            continue;
        };
        grants.push(StaticAbilityAst::AttachedObjectAbilityGrant {
            ability: parsed,
            display: crate::model::ast::AttachedGrantDisplay::has(
                subject,
                display_text_for_tokens(&activated_tokens, true)
            ),
            condition: condition.clone(),
        });
        return Ok(Some(grants));
    }

    if let Some(parsed) = parse_attached_granted_activated_line(&ability_tokens)? {
        return Ok(Some(vec![StaticAbilityAst::AttachedObjectAbilityGrant {
            ability: parsed,
            display: crate::model::ast::AttachedGrantDisplay::has(
                subject,
                display_text_for_tokens(&ability_tokens, true)
            ),
            condition,
        }]));
    }

    // A quoted grant may name a triggered ability rather than an activated
    // one. Both are attachment-continuous grants of one authored ability, so
    // the same static family owns them; without this arm the line falls
    // through to the generic effect grammar, which renders the authored
    // `has` as a one-shot `gains`.
    if let Some(parsed) = parse_attached_granted_triggered_line(&ability_tokens)? {
        return Ok(Some(vec![StaticAbilityAst::AttachedObjectAbilityGrant {
            ability: parsed,
            display: crate::model::ast::AttachedGrantDisplay::has(
                subject,
                // A triggered grant has no activation colon, so its whole
                // clause is effect text and its comma must not capitalize the
                // following word as a cost action.
                display_text_for_tokens_in_mode(&ability_tokens, false, true)
            ),
            condition,
        }]));
    }

    let Some(actions) = parse_attached_keyword_actions(&ability_tokens) else {
        // One whole quoted static ability ("You have no maximum hand size.").
        if attached_ability_tokens_open_with_quote(has.ability_tokens)
            && !ability_tokens.iter().any(OwnedLexToken::is_quote)
        {
            return Ok(
                parse_attached_quoted_static_grant(subject, &ability_tokens, &condition)
                    .map(|grant| vec![grant]),
            );
        }
        return Ok(None);
    };
    let mut out = Vec::new();
    for action in actions {
        reject_unimplemented_keyword_actions(std::slice::from_ref(&action), &clause_text)?;
        if let KeywordAction::Annihilator(amount) = action {
            out.push(StaticAbilityAst::AttachedObjectAbilityGrant {
                ability: parsed_ability_from_ability(annihilator_granted_ability(amount)),
                display: crate::model::ast::AttachedGrantDisplay::has(
                    subject,
                    format!("annihilator {amount}"),
                ),
                condition: condition.clone(),
            });
            continue;
        }
        if let KeywordAction::CumulativeUpkeep { total_cost, text } = action {
            out.push(StaticAbilityAst::AttachedObjectAbilityGrant {
                ability: parsed_ability_from_ability(cumulative_upkeep_granted_ability(total_cost)),
                display: crate::model::ast::AttachedGrantDisplay::has(
                    subject,
                    text.to_ascii_lowercase(),
                ),
                condition: condition.clone(),
            });
            continue;
        }

        if !action.lowers_to_static_ability() {
            continue;
        }
        let ability_text =
            crate::model::ast::AttachedGrantDisplay::has(
                subject,
                action.display_text().to_ascii_lowercase(),
            );
        let preserves_controlled_attachments = protection_attachment_exception
            && matches!(action, KeywordAction::ProtectionFromChosenColor);
        if preserves_controlled_attachments {
            // The attachment exception sentence, read into the flag below.
            for pattern in [PROTECTION_ATTACHMENT_EXCEPTION, PROTECTION_ATTACHMENT_EXCEPTION_ASCII] {
                if let Some(at) = line_words.windows(pattern.len()).position(|window| window == pattern) {
                    crate::word_claims::claim_words(&line_words[at..at + pattern.len()]);
                }
            }
        }
        let ability_text = if preserves_controlled_attachments {
            ability_text.followed_by(
                ". This effect doesn't remove Auras and Equipment you control that are already attached to it",
            )
        } else {
            ability_text
        };
        out.push(StaticAbilityAst::AttachedKeywordActionGrant {
            action,
            display: ability_text,
            condition: condition.clone(),
            protection_does_not_remove_controlled_attachments: preserves_controlled_attachments,
        });
    }

    if out.is_empty() {
        return Ok(None);
    }
    Ok(Some(out))
}

/// Keep both halves of an attached-object keyword-plus-goaded clause as
/// continuous attachment semantics.
///
/// Without this rule, the generic effect parser folds the granted keywords
/// into the object filter of a one-shot goad effect. That changes
/// "has indestructible and is goaded" into "goad each creature that already
/// has indestructible."
pub fn parse_attached_is_goaded_line(
    tokens: &[OwnedLexToken],
) -> Result<Option<Vec<StaticAbilityAst>>, CardTextError> {
    let tokens = super::grammar::line_families::parse_visible_line_tokens(tokens);
    let Some(subject) = attached_grammar::parse_attached_is_goaded_tokens(tokens) else {
        return Ok(None);
    };
    Ok(Some(vec![crate::model::CompilerStaticAbilityCore::attached_goaded_by_source_controller(
        format!("{} is goaded", capitalize_display_subject(subject.display()))
    ).into()]))
}

pub fn parse_attached_has_keywords_and_is_goaded_line(
    tokens: &[OwnedLexToken],
) -> Result<Option<Vec<StaticAbilityAst>>, CardTextError> {
    let tokens = super::grammar::line_families::parse_visible_line_tokens(tokens);
    let Some(has) = attached_grammar::parse_attached_has_tokens(tokens) else {
        return Ok(None);
    };
    let Some(and_index) = has
        .ability_tokens
        .iter()
        .enumerate()
        .find_map(|(index, token)| {
            (token.matches_word("and")
                && has
                    .ability_tokens
                    .get(index + 1)
                    .is_some_and(|next| matches!(next.parser_text.as_str(), "is" | "are"))
                && has
                    .ability_tokens
                    .get(index + 2)
                    .is_some_and(|next| next.matches_word(crate::keyword_forms::GOADED)))
            .then_some(index)
        })
    else {
        return Ok(None);
    };
    if !trim_edge_punctuation(&has.ability_tokens[and_index + 3..]).is_empty() {
        return Ok(None);
    }

    let granted_tokens = trim_edge_punctuation(&has.ability_tokens[..and_index]);
    if granted_tokens.is_empty() {
        return Ok(None);
    }
    let subject = has.subject.display();
    let clause_text = crate::lexer::render_token_slice(tokens);
    let Some(mut grants) = parse_attached_keyword_action_grants(
        subject,
        &granted_tokens,
        None,
        &clause_text,
        has.subject.is_equipped(),
    )?
    else {
        return Ok(None);
    };
    // "and is/are goaded", found by the scan above.
    crate::word_claims::claim_tokens(&has.ability_tokens[and_index..and_index + 3]);
    grants.push(
        crate::model::CompilerStaticAbilityCore::attached_goaded_by_source_controller(format!(
            "{} is goaded",
            capitalize_display_subject(subject)
        ))
        .into(),
    );
    Ok(Some(grants))
}

/// Parse "<attached subject> has <keywords> and can't <restriction>" when the
/// negated half is not a plain unblockability grant ("Enchanted creature has
/// phasing and can't be blocked except by Walls").
///
/// Both verb phrases share the attached subject: the keywords are an attached
/// grant and the negated tail is a restriction on the same attached object.
/// The generic can't-clause splitter would otherwise read "enchanted creature
/// has phasing" as a restriction subject and leave the second half subjectless
/// (bound to the Aura itself).
pub fn parse_attached_has_keywords_and_negated_restriction_line(
    tokens: &[OwnedLexToken],
) -> Result<Option<Vec<StaticAbilityAst>>, CardTextError> {
    let tokens = super::grammar::line_families::parse_visible_line_tokens(tokens);
    let Some(has) = attached_grammar::parse_attached_has_tokens(tokens) else {
        return Ok(None);
    };
    let ability_tokens = trim_edge_punctuation(has.ability_tokens);
    // Plain "and can't be blocked" and "... by more than N" have their own
    // keyword productions.
    if crate::grammar::anthem_grants::parse_keywords_and_cant_be_blocked_clause(&ability_tokens)
        .is_some()
        || crate::grammar::anthem_grants::parse_keywords_and_cant_be_blocked_by_more_than_clause(
            tokens,
        )
        .is_some()
    {
        return Ok(None);
    }
    let Some(and_index) = ability_tokens.iter().enumerate().find_map(|(index, token)| {
        (token.matches_word("and")
            && ability_tokens.get(index + 1).is_some_and(|next| {
                next.matches_word("can't") || next.matches_word("cant") || next.matches_word("cannot")
            }))
        .then_some(index)
    }) else {
        return Ok(None);
    };
    let granted_tokens = trim_edge_punctuation(&ability_tokens[..and_index]);
    let negated_tail = trim_edge_punctuation(&ability_tokens[and_index + 1..]);
    if granted_tokens.is_empty() || negated_tail.is_empty() {
        return Ok(None);
    }

    let subject = has.subject.display();
    let clause_text = crate::lexer::render_token_slice(tokens);
    let Some(mut grants) = parse_attached_keyword_action_grants(
        subject,
        &granted_tokens,
        None,
        &clause_text,
        has.subject.is_equipped(),
    )?
    else {
        return Ok(None);
    };

    let mut restriction_tokens = trim_edge_punctuation(has.subject_tokens).to_vec();
    restriction_tokens.extend_from_slice(&negated_tail);
    let Some(parsed_restriction) = parse_negated_object_restriction_clause(&restriction_tokens)?
    else {
        return Ok(None);
    };
    if parsed_restriction.target.is_some() {
        return Ok(None);
    }
    grants.push(StaticAbilityAst::Static(StaticAbility::restriction(
        parsed_restriction.restriction,
        display_text_for_tokens(&restriction_tokens, true),
    )));
    Ok(Some(grants))
}

/// Parse the old-frame attached-object restriction whose controller may take a
/// special action to ignore that restriction for the turn.
///
/// This is deliberately one typed rule for the complete two-sentence shape.
/// Parsing the second sentence as a spell-resolution `MayEffect` would make
/// the sacrifice happen when the Aura resolves and would lose the
/// "ignore ... until end of turn" semantics entirely.
pub fn parse_attached_restrictions_with_ignore_special_action_line(
    tokens: &[OwnedLexToken],
) -> Result<Option<Vec<StaticAbilityAst>>, CardTextError> {
    let sentences = crate::lexer::split_lexed_sentences(tokens);
    if sentences.len() != 2 {
        return Ok(None);
    }
    let restrictions = &sentences[0];
    let special_action = &sentences[1];

    let restriction_words = crate::lexer::parser_token_word_refs(restrictions);
    let restriction_tail = [
        "cant",
        "attack",
        "or",
        "block",
        "and",
        "its",
        "activated",
        "abilities",
        "cant",
        "be",
        "activated",
    ];
    let attached_noun = if crate::word_primitives::parse_sequence_complete(
        &restriction_words,
        &["enchanted", "creature"]
            .into_iter()
            .chain(restriction_tail)
            .collect::<Vec<_>>(),
    ) {
        "creature"
    } else if crate::word_primitives::parse_sequence_complete(
        &restriction_words,
        &["enchanted", "permanent"]
            .into_iter()
            .chain(restriction_tail)
            .collect::<Vec<_>>(),
    ) {
        "permanent"
    } else {
        return Ok(None);
    };

    let special_action_words = crate::lexer::parser_token_word_refs(special_action);
    // "That creature's controller may <cost> for that player to ignore this
    // effect until end of turn" / "Its controller may <cost> ..." (Lost in
    // Thought): the attached object's controller pays the authored cost.
    let plural_noun = match attached_noun {
        "creature" => "creatures",
        "permanent" => "permanents",
        _ => unreachable!("the complete grammar above owns the attached noun"),
    };
    const IGNORE_TAIL: &[&str] = &[
        "for", "that", "player", "to", "ignore", "this", "effect", "until", "end", "of", "turn",
    ];
    let head_len = if special_action_words.starts_with(&["that", plural_noun, "controller", "may"]) {
        4
    } else if special_action_words.starts_with(&["its", "controller", "may"]) {
        3
    } else {
        return Ok(None);
    };
    if special_action_words.len() <= head_len + IGNORE_TAIL.len()
        || !special_action_words.ends_with(IGNORE_TAIL)
    {
        return Ok(None);
    }
    let cost_words = &special_action_words[head_len..special_action_words.len() - IGNORE_TAIL.len()];
    let sacrifices_permanent = cost_words == ["sacrifice", "a", "permanent", "of", "their", "choice"];
    let authored_cost = if sacrifices_permanent {
        None
    } else {
        let view = crate::lexer::TokenWordView::new(special_action);
        let Some(range) = view.token_span_for_words(head_len, head_len + cost_words.len()) else {
            return Ok(None);
        };
        // The paying player is "you" while the cost is paid.
        let cost_tokens = special_action[range.clone()]
            .iter()
            .map(|token| {
                if token.is_word("their") {
                    crate::lexer::OwnedLexToken::word("your".to_string(), token.span())
                } else {
                    token.clone()
                }
            })
            .collect::<Vec<_>>();
        let Some(cost) =
            crate::activation_and_restrictions::keyword_action_costs::parse_payment_clause_as_total_cost(
                &cost_tokens,
            )?
        else {
            return Ok(None);
        };
        Some((cost, crate::lexer::render_token_slice(&special_action[range]).trim().to_string()))
    };

    // The special action's head and "for that player to ignore ..." tail,
    // and the sacrifice cost when it is the fixed one (a payment reads its own).
    crate::word_claims::claim_words(&special_action_words[..head_len]);
    crate::word_claims::claim_words(&special_action_words[special_action_words.len() - IGNORE_TAIL.len()..]);
    if sacrifices_permanent {
        crate::word_claims::claim_words(cost_words);
    }
    let subject = format!("enchanted {attached_noun}");
    let attached_filter = match attached_noun {
        "creature" => ObjectFilter::creature(),
        "permanent" => ObjectFilter::permanent(),
        _ => unreachable!("the complete grammar above owns the attached noun"),
    }
    .match_tagged(
        crate::tag::CompilerReferenceTag::Enchanted.bind(),
        crate::filter::TaggedOpbjectRelation::IsTaggedObject,
    );
    let combat_display = format!("{subject} can't attack or block");
    let combat_restriction = StaticAbilityAst::Static(StaticAbility::restriction(
        crate::effect::Restriction::attack_or_block(attached_filter.clone()),
        combat_display,
    ));
    let activation_display = format!("{subject} activated abilities can't be activated");
    let activation_restriction = StaticAbilityAst::Static(StaticAbility::restriction(
        crate::effect::Restriction::activate_abilities_of(attached_filter),
        activation_display,
    ));
    let ignore_special_action = if let Some((cost, cost_text)) = authored_cost {
        StaticAbility::attached_controller_may_pay_cost_to_ignore_source_effect_until_end_of_turn(
            cost,
            format!(
                "Its controller may {cost_text} for that player to ignore this effect until end of turn"
            ),
        )
        .into()
    } else {
        let special_action_display = format!(
            "That {attached_noun}'s controller may sacrifice a permanent of their choice for that player to ignore this effect until end of turn"
        );
        StaticAbility::attached_controller_may_sacrifice_permanent_to_ignore_source_effect_until_end_of_turn(
            special_action_display,
        )
        .into()
    };

    Ok(Some(vec![
        combat_restriction,
        activation_restriction,
        ignore_special_action,
    ]))
}

pub fn parse_attached_has_and_loses_keywords_line(
    tokens: &[OwnedLexToken],
) -> Result<Option<Vec<StaticAbilityAst>>, CardTextError> {
    let Some(parsed) = attached_grammar::parse_attached_has_and_loses_tokens(tokens) else {
        return Ok(None);
    };
    let grant_tokens = trim_edge_punctuation(parsed.grant_tokens);
    let lose_tokens = trim_edge_punctuation(parsed.lose_tokens);
    if grant_tokens.is_empty() || lose_tokens.is_empty() {
        return Ok(None);
    }

    let Some(granted_actions) = parse_ability_line(&grant_tokens) else {
        return Ok(None);
    };
    let Some(removed_actions) = parse_ability_line(&lose_tokens) else {
        return Ok(None);
    };

    let clause_text = crate::lexer::render_token_slice(tokens);
    let filter = parse_object_filter(parsed.subject_tokens, false)?;
    let mut result = Vec::new();

    for action in granted_actions {
        reject_unimplemented_keyword_actions(std::slice::from_ref(&action), &clause_text)?;
        if !action.lowers_to_static_ability() {
            return Ok(None);
        }
        result.push(StaticAbilityAst::GrantKeywordAction {
            filter: filter.clone(),
            action,
            condition: None,
        });
    }

    for action in removed_actions {
        reject_unimplemented_keyword_actions(std::slice::from_ref(&action), &clause_text)?;
        if !action.lowers_to_static_ability() {
            return Ok(None);
        }
        result.push(StaticAbilityAst::RemoveKeywordAction {
            filter: filter.clone(),
            action,
            mode: ironsmith_core::AbilityLossMode::Lose,
        });
    }

    if result.is_empty() {
        return Ok(None);
    }
    Ok(Some(result))
}

pub fn parse_attached_cant_attack_or_block_line(
    tokens: &[OwnedLexToken],
) -> Result<Option<StaticAbilityAst>, CardTextError> {
    if let Some((restriction_tokens, condition_tokens)) =
        crate::grammar::primitives::split_lexed_once_on_separator(tokens, || {
            use winnow::Parser as _;
            crate::grammar::primitives::kw("if").void()
        })
        && let Some(mut restriction) = parse_attached_cant_attack_or_block_line(restriction_tokens)?
        && let StaticAbilityAst::AttachedStaticAbilityGrant { condition, .. } = &mut restriction
    {
        *condition = Some(bind_condition_to_attached_object(
            parse_static_condition_clause(condition_tokens)?,
        ));
        return Ok(Some(restriction));
    }
    // "Enchanted creature can't block as long as <condition>": the suffix is
    // the grant's condition, never an object the restriction names.
    // "can't be blocked as long as" belongs to
    // `parse_subject_cant_be_blocked_as_long_as_condition_line`.
    if let attached_grammar::AttachedConditionSuffix::Clause {
        ability_tokens,
        condition_tokens,
    } = attached_grammar::split_attached_condition_suffix_tokens(tokens)
        && !ability_tokens
            .windows(2)
            .any(|pair| pair[0].matches_word("be") && pair[1].matches_word("blocked"))
        && let Some(mut restriction) = parse_attached_cant_attack_or_block_line(&ability_tokens)?
        && let StaticAbilityAst::AttachedStaticAbilityGrant { condition, .. } = &mut restriction
        && condition.is_none()
    {
        *condition = Some(bind_condition_to_attached_object(
            parse_static_condition_clause(&condition_tokens)?,
        ));
        return Ok(Some(restriction));
    }
    if let Some((subject, actions)) =
        attached_grammar::parse_attached_action_restriction_list_tokens(tokens).filter(|_| {
            attached_grammar::parse_attached_combat_restriction_tokens(tokens).is_none()
        })
    {
        let restrictions = actions
            .iter()
            .map(|action| match *action {
                "attack" => crate::effect::Restriction::attack(ObjectFilter::source()),
                "block" => crate::effect::Restriction::block(ObjectFilter::source()),
                "transform" => crate::effect::Restriction::transform(ObjectFilter::source()),
                "untap" => crate::effect::Restriction::untap(ObjectFilter::source()),
                _ => unreachable!("grammar returned an unsupported restriction action"),
            })
            .collect();
        let (last, preceding) = actions.split_last().expect("nonempty action list");
        let conjunction = if actions.len() > 2 { ", or " } else { " or " };
        let display = format!(
            "{} can't {}{conjunction}{last}",
            subject.display(),
            preceding.join(", ")
        );
        return Ok(Some(StaticAbilityAst::AttachedStaticAbilityGrant {
            ability: Box::new(StaticAbilityAst::Static(StaticAbility::restrictions(
                restrictions,
                display.clone(),
            ))),
            display: display.into(),
            condition: None,
        }));
    }
    let Some(parsed) = attached_grammar::parse_attached_combat_restriction_tokens(tokens) else {
        return Ok(None);
    };
    let subject = parsed.subject.display();

    let (restriction, display) = match parsed.kind {
        attached_grammar::AttachedCombatRestrictionKind::CantAttack => (
            crate::effect::Restriction::attack(ObjectFilter::source()),
            format!("{subject} can't attack"),
        ),
        attached_grammar::AttachedCombatRestrictionKind::CantBlock => (
            crate::effect::Restriction::block(ObjectFilter::source()),
            format!("{subject} can't block"),
        ),
        attached_grammar::AttachedCombatRestrictionKind::CantAttackOrBlock => (
            crate::effect::Restriction::attack_or_block(ObjectFilter::source()),
            format!("{subject} can't attack or block"),
        ),
        // CR 113.12 would make this a stated BeBlocked restriction like
        // "can't attack", but granted BeBlocked restrictions are not yet
        // enforced at runtime, so it stays the enforced Unblockable grant.
        attached_grammar::AttachedCombatRestrictionKind::CantBeBlocked => {
            let display = format!("{subject} can't be blocked");
            return Ok(Some(StaticAbilityAst::AttachedStaticAbilityGrant {
                ability: Box::new(StaticAbilityAst::Static(StaticAbility::unblockable())),
                display: display.into(),
                condition: None,
            }));
        }
    };

    Ok(Some(StaticAbilityAst::AttachedStaticAbilityGrant {
        ability: Box::new(StaticAbilityAst::Static(StaticAbility::restriction(
            restriction,
            display.clone(),
        ))),
        display: display.into(),
        condition: None,
    }))
}

pub fn parse_attached_all_creatures_able_to_block_line(
    tokens: &[OwnedLexToken],
) -> Result<Option<StaticAbilityAst>, CardTextError> {
    let Some(subject) = attached_grammar::parse_all_creatures_block_attached_tokens(tokens) else {
        return Ok(None);
    };
    let subject = subject.display();
    let display = format!("All creatures able to block {subject} do so");
    Ok(Some(StaticAbilityAst::AttachedStaticAbilityGrant {
        ability: Box::new(StaticAbilityAst::Static(StaticAbility::restriction(
            crate::effect::Restriction::must_block_specific_attacker(
                ObjectFilter::creature(),
                ObjectFilter::source(),
            ),
            display.clone(),
        ))),
        display: display.into(),
        condition: None,
    }))
}

pub fn parse_attached_tap_abilities_cant_be_activated_line(
    tokens: &[OwnedLexToken],
) -> Result<Option<StaticAbilityAst>, CardTextError> {
    let Some(subject) = attached_grammar::parse_attached_tap_ability_restriction_tokens(tokens)
    else {
        return Ok(None);
    };
    let display = format!(
        "{}'s activated abilities with {{T}} in their costs can't be activated",
        subject.display()
    );

    Ok(Some(StaticAbilityAst::AttachedStaticAbilityGrant {
        ability: Box::new(StaticAbilityAst::Static(StaticAbility::restriction(
            crate::effect::Restriction::activate_tap_abilities_of(ObjectFilter::source()),
            display.clone(),
        ))),
        display: display.into(),
        condition: None,
    }))
}

/// "The monarch controls enchanted creature." (Fealty to the Realm): control
/// of the attached permanent follows the monarch designation (CR 724).
pub fn parse_monarch_controls_attached_line(
    tokens: &[OwnedLexToken],
) -> Result<Option<StaticAbility>, CardTextError> {
    let words = crate::lexer::token_word_refs(tokens);
    if !matches!(
        words.as_slice(),
        ["the", "monarch", "controls", "enchanted", "creature" | "permanent"]
    ) {
        return Ok(None);
    }
    // An exact whole-line control rule.
    crate::word_claims::claim_tokens(tokens);
    Ok(Some(StaticAbility::monarch_controls_attached_permanent()))
}

pub fn parse_you_control_attached_creature_line(
    tokens: &[OwnedLexToken],
) -> Result<Option<StaticAbility>, CardTextError> {
    if attached_grammar::parse_you_control_attached_tokens(tokens).is_none() {
        return Ok(None);
    }

    Ok(Some(StaticAbility::control_attached_permanent(
        crate::lexer::render_token_slice(tokens),
    )))
}

/// "Enchanted creature gets +0/+2 and can't be the target of spells."
/// The modifier is an ordinary attached anthem; the coordinated negated
/// clause is the same object restriction the standalone line produces for
/// the attached subject (CR 613.4c for the P/T change, CR 115.4 / 702.18-style
/// targeting restriction for the clause).
fn parse_attached_gets_and_negated_restriction_line(
    tokens: &[OwnedLexToken],
) -> Result<Option<Vec<StaticAbilityAst>>, CardTextError> {
    // "gets -1/-1, and its activated abilities can't be activated": the
    // activation ban names the attached host itself (an Aura's effect, not an
    // ability granted to the host, so it survives the host losing abilities).
    if let Some((subject, get_token, and_token)) =
        attached_grammar::parse_attached_gets_and_activation_restriction_tokens(tokens)
    {
        let clause = parse_anthem_clause(tokens, get_token, and_token)?;
        if clause.condition.is_some() {
            return Ok(None);
        }
        let host_tag = if subject.is_equipped() {
            crate::tag::CompilerReferenceTag::Equipped
        } else {
            crate::tag::CompilerReferenceTag::Enchanted
        };
        let host = ObjectFilter::permanent().match_tagged(
            host_tag.bind(),
            crate::filter::TaggedOpbjectRelation::IsTaggedObject,
        );
        return Ok(Some(vec![
            build_anthem_static_ability(&clause).into(),
            StaticAbilityAst::Static(StaticAbility::restriction(
                crate::effect::Restriction::activate_abilities_of(host),
                format!("{}'s activated abilities can't be activated", subject.display()),
            )),
        ]));
    }
    let Some(parsed) = attached_grammar::parse_attached_gets_and_negated_restriction_tokens(tokens)
    else {
        return Ok(None);
    };
    let clause = parse_anthem_clause(tokens, parsed.get_token, parsed.and_token)?;
    if clause.condition.is_some() {
        return Ok(None);
    }
    let mut restriction_tokens = trim_edge_punctuation(parsed.subject_tokens).to_vec();
    restriction_tokens.extend_from_slice(&trim_edge_punctuation(parsed.negated_tail));
    // "gets +2/+2 and can't be blocked unless it's attacking its owner or a
    // permanent its owner controls": an evasion rule on the attached host,
    // not a blocker restriction.
    if let Some(evasion) =
        parse_subject_cant_be_blocked_unless_attacking_owner_line(&restriction_tokens)?
    {
        return Ok(Some(vec![build_anthem_static_ability(&clause).into(), evasion]));
    }
    let Some(parsed_restriction) = parse_negated_object_restriction_clause(&restriction_tokens)?
    else {
        return Ok(None);
    };
    if parsed_restriction.target.is_some() {
        return Ok(None);
    }
    Ok(Some(vec![
        build_anthem_static_ability(&clause).into(),
        StaticAbilityAst::Static(StaticAbility::restriction(
            parsed_restriction.restriction,
            display_text_for_tokens(&restriction_tokens, true),
        )),
    ]))
}

pub fn parse_attached_gets_and_cant_block_line(
    tokens: &[OwnedLexToken],
) -> Result<Option<Vec<StaticAbilityAst>>, CardTextError> {
    let Some(parsed) = attached_grammar::parse_attached_gets_tail_tokens(tokens) else {
        return parse_attached_gets_and_negated_restriction_line(tokens);
    };
    let line_text = crate::lexer::render_token_slice(tokens);
    let clause = parse_anthem_clause(tokens, parsed.get_token, parsed.and_token)?;
    let subject = parsed.subject.display();
    let anthem = build_anthem_static_ability(&clause);
    let granted = match parsed.tail {
        attached_grammar::AttachedGetsTailKind::Restriction(
            attached_grammar::AttachedCombatRestrictionKind::CantBlock,
        ) => StaticAbilityAst::AttachedStaticAbilityGrant {
            ability: Box::new(StaticAbilityAst::Static(StaticAbility::cant_block())),
            display: format!("{subject} can't block").into(),
            condition: clause.condition.clone(),
        },
        attached_grammar::AttachedGetsTailKind::Restriction(
            attached_grammar::AttachedCombatRestrictionKind::CantAttack,
        ) => StaticAbilityAst::AttachedStaticAbilityGrant {
            ability: Box::new(StaticAbilityAst::Static(StaticAbility::cant_attack())),
            display: format!("{subject} can't attack").into(),
            condition: clause.condition.clone(),
        },
        attached_grammar::AttachedGetsTailKind::Restriction(
            attached_grammar::AttachedCombatRestrictionKind::CantAttackOrBlock,
        ) => StaticAbilityAst::AttachedStaticAbilityGrant {
            ability: Box::new(StaticAbilityAst::Static(StaticAbility::restriction(
                crate::effect::Restriction::attack_or_block(ObjectFilter::source()),
                format!("{subject} can't attack or block"),
            ))),
            display: format!("{subject} can't attack or block").into(),
            condition: clause.condition.clone(),
        },
        attached_grammar::AttachedGetsTailKind::Restriction(
            attached_grammar::AttachedCombatRestrictionKind::CantBeBlocked,
        ) => {
            return Ok(Some(vec![
                anthem.into(),
                grant_keyword_action_for_anthem_subject(&clause, KeywordAction::Unblockable),
            ]));
        }
        attached_grammar::AttachedGetsTailKind::Loses(ability_tokens) => {
            let ability_tokens = trim_commas(ability_tokens);
            if ability_tokens.is_empty() {
                return Ok(None);
            }
            if crate::word_primitives::parse_sequence_complete(
                &crate::lexer::token_word_refs(&ability_tokens),
                &["all", "abilities"],
            ) {
                let filter = match &clause.subject {
                    AnthemSubjectAst::Source => ObjectFilter::source(),
                    AnthemSubjectAst::Filter(filter) => filter.clone(),
                };
                return Ok(Some(vec![
                    anthem.into(),
                    StaticAbility::remove_all_abilities(filter).into(),
                ]));
            }
            let Some(actions) = parse_ability_line(&ability_tokens) else {
                return Ok(None);
            };
            reject_unimplemented_keyword_actions(&actions, &line_text)?;
            if actions.is_empty()
                || actions
                    .iter()
                    .any(|action| !action.lowers_to_static_ability())
            {
                return Ok(None);
            }
            let mut out = vec![anthem.into()];
            for action in actions {
                out.push(remove_keyword_action_for_anthem_subject(&clause, action));
            }
            return Ok(Some(out));
        }
    };
    Ok(Some(vec![anthem.into(), granted]))
}


#[path = "attached_object_static_lines/type_transform.rs"]
mod type_transform;
pub use type_transform::parse_attached_type_transform_line;

pub fn parse_prevent_damage_to_source_remove_counter_line(
    tokens: &[OwnedLexToken],
) -> Result<Option<StaticAbilityAst>, CardTextError> {
    let Some(spec) = attached_grammar::parse_remove_counter_prevention_tokens(tokens) else {
        return Ok(None);
    };
    lower_remove_counter_prevention_spec(spec).map(Some)
}

#[path = "attached_object_static_lines/attached_object_static_lines_permission.rs"]
mod attached_object_static_lines_permission_programs;
pub use attached_object_static_lines_permission_programs::parse_enchanted_has_activated_ability_line;
#[path = "attached_object_static_lines/attached_object_static_lines_object_action.rs"]
mod attached_object_static_lines_object_action_programs;
pub use attached_object_static_lines_object_action_programs::{
    parse_attached_gets_and_has_ability_line,
    parse_attached_quoted_grant_then_type_sentence_line,
    parse_attached_is_legendary_gets_and_has_keywords_line,
    parse_equipped_gets_and_has_activated_ability_line,
};
pub(crate) use attached_object_static_lines_object_action_programs::split_custom_keyword_marker_prefix;
#[path = "attached_object_static_lines/attached_object_static_lines_trigger.rs"]
mod attached_object_static_lines_trigger_programs;
pub use attached_object_static_lines_trigger_programs::parse_attached_has_keywords_and_triggered_ability_line;
#[path = "attached_object_static_lines/attached_object_static_lines_combat.rs"]
mod attached_object_static_lines_combat_programs;
pub use attached_object_static_lines_combat_programs::{
    lower_remove_counter_prevention_spec,
    parse_attached_prevent_all_combat_damage_dealt_by_attached_line,
    parse_attached_prevent_all_damage_dealt_by_attached_line,
    parse_attached_prevent_all_damage_dealt_to_and_by_attached_line,
    parse_attached_prevent_all_damage_dealt_to_attached_line,
    parse_prevent_damage_to_source_put_counters_line,
};
