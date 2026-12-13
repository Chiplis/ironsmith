use super::*;

pub fn parse_attached_is_legendary_gets_and_has_keywords_line(
    tokens: &[OwnedLexToken],
) -> Result<Option<Vec<StaticAbilityAst>>, CardTextError> {
    let Some(parsed) = attached_grammar::parse_attached_legendary_gets_has_tokens(tokens) else {
        return Ok(None);
    };
    let filter = parse_object_filter(parsed.subject_tokens, false)?;
    let Some(modifier_token) = parsed.modifier_token.as_word() else {
        return Ok(None);
    };
    let (power, toughness) = match parse_pt_modifier(modifier_token) {
        Ok(value) => value,
        Err(_) => return Ok(None),
    };
    let Some(actions) = parse_ability_line(parsed.keyword_tokens) else {
        return Ok(None);
    };

    let clause_text = crate::lexer::render_token_slice(tokens);
    let mut out = Vec::new();
    out.push(StaticAbility::add_supertypes(filter.clone(), vec![Supertype::Legendary]).into());

    let anthem_clause = ParsedAnthemClause {
        subject: AnthemSubjectAst::Filter(filter.clone()),
        power: AnthemValue::Fixed(power),
        toughness: AnthemValue::Fixed(toughness),
        condition: None,
        count_uses_where_x: false,
        additional_surface: false,
        set_quantifier_surface: None,
    };
    out.push(build_anthem_static_ability(&anthem_clause).into());

    for action in actions {
        reject_unimplemented_keyword_actions(std::slice::from_ref(&action), &clause_text)?;
        if action.lowers_to_static_ability() {
            out.push(StaticAbilityAst::GrantKeywordAction {
                filter: filter.clone(),
                action,
                condition: None,
            });
        }
    }

    Ok(Some(out))
}

/// "Enchanted creature gets +1/+1 and has flying, haste, and "{1}: ... until
/// end of turn." It's a Dragon in addition to its other types." (Draconic
/// Destiny): a quoted grant that ends its own sentence is followed by a
/// second, top-level sentence about the same attached subject. Split at the
/// closing quote so the type assignment stays a static of the Aura instead of
/// becoming part of the quoted ability.
pub fn parse_attached_quoted_grant_then_type_sentence_line(
    tokens: &[OwnedLexToken],
) -> Result<Option<Vec<StaticAbilityAst>>, CardTextError> {
    let Some(shape) = attached_grammar::parse_attached_gets_and_has_tokens(tokens) else {
        return Ok(None);
    };
    if let Some(close) = top_level_sentence_end_after_closing_quote(tokens)
        && let Some(rest) = tokens.get(close + 1..)
        && let Some(tail_start) = match crate::lexer::token_word_refs(rest).as_slice() {
            ["it's" | "it’s", ..] => Some(1),
            ["it", "is", ..] => Some(2),
            _ => None,
        }
    {
        let mut transform = tokens[..shape.get_token].to_vec();
        transform.extend(crate::lexer::synthetic_word_tokens(["is"]));
        transform.extend_from_slice(&rest[tail_start..]);
        let changes = match parse_attached_type_transform_line(&transform)? {
            Some(changes) => Some(changes),
            None => parse_static_ability_ast_line_lexed_single(&transform)?,
        };
        if let Some(mut changes) = changes
            && let Some(mut abilities) =
                parse_attached_gets_and_has_ability_line(&tokens[..=close])?
        {
            // The authored pronoun copula ("It's") the synthetic "is" above
            // stands for.
            crate::word_claims::claim_tokens(&rest[..tail_start]);
            abilities.append(&mut changes);
            return Ok(Some(abilities));
        }
    }
    Ok(None)
}

pub fn parse_attached_gets_and_has_ability_line(
    tokens: &[OwnedLexToken],
) -> Result<Option<Vec<StaticAbilityAst>>, CardTextError> {
    let Some(shape) = attached_grammar::parse_attached_gets_and_has_tokens(tokens) else {
        return Ok(None);
    };
    // An attached subject may coordinate its bonus and keyword with a
    // color/type assignment. Keep all three predicates on the same host.
    if !tokens.iter().any(OwnedLexToken::is_quote)
        && let Some(and_index) = tokens.windows(2).position(|pair| pair[0].matches_word("and") && pair[1].matches_word("is"))
        && and_index > shape.and_token
    {
        let mut transform = tokens[..shape.get_token].to_vec();
        transform.extend_from_slice(&tokens[and_index + 1..]);
        if let Some(mut changes) = parse_attached_type_transform_line(&transform)? {
            let prefix = trim_edge_punctuation(&tokens[..and_index]);
            if let Some(mut abilities) = parse_attached_gets_and_has_ability_line(&prefix)? {
                abilities.append(&mut changes);
                return Ok(Some(abilities));
            }
        }
    }
    let line_text = crate::lexer::render_token_slice(tokens);
    let clause = parse_anthem_clause(tokens, shape.get_token, shape.and_token)?;
    let anthem = build_anthem_static_ability(&clause);
    let ability_tokens = trim_edge_punctuation(shape.ability_tokens);

    // "Equipped creature gets +1/+1 and has all abilities of ability stickers
    // on this Equipment." (Pin Collection)
    if let ["all", "abilities", "of", "ability", "stickers", "on", source @ ..] =
        crate::lexer::token_word_refs(&ability_tokens).as_slice()
        && crate::util::is_source_reference_words(source)
        && crate::lexer::token_word_refs(tokens).first() == Some(&"equipped")
    {
        crate::word_claims::claim_tokens(&ability_tokens);
        return Ok(Some(vec![
            anthem.into(),
            crate::cards::builders::StaticAbilityAst::Static(
                crate::model::CompilerStaticAbilityCore::attached_has_source_ability_sticker_abilities(),
            ),
        ]));
    }

    // "Equipped creature gets +1/+1 and has all names of nonlegendary
    // creature cards in addition to its name." (Spy Kit)
    if let [
        "all",
        "names",
        "of",
        "nonlegendary",
        "creature",
        "cards",
        "in",
        "addition",
        "to",
        "its",
        "name",
    ] = crate::lexer::token_word_refs(&ability_tokens).as_slice()
        && crate::lexer::token_word_refs(tokens).first() == Some(&"equipped")
    {
        crate::word_claims::claim_tokens(&ability_tokens);
        return Ok(Some(vec![
            anthem.into(),
            crate::cards::builders::StaticAbilityAst::Static(
                crate::model::CompilerStaticAbilityCore::attached_has_all_nonlegendary_creature_card_names(),
            ),
        ]));
    }

    // "gets +1/+1 and has custom keyword \"slipstream\", and \"...\"": the
    // heterogeneous tail reads the identity marker and the quoted rules.
    if crate::lexer::token_word_refs(&ability_tokens).starts_with(&["custom", "keyword"])
        && let Some(tail) = parse_heterogeneous_granted_tail(&ability_tokens, &crate::lexer::token_word_refs(tokens), true)? {
        let mut out = vec![anthem.into()];
        out.extend(lower_granted_tail_for_anthem_subject(&clause.subject, &clause.condition, tail));
        return Ok(Some(out));
    }

    if (ability_tokens.first().is_some_and(|token| token.is_word("can"))
        || shape.ability_tokens.first().is_some_and(OwnedLexToken::is_quote))
        && let Some(tail) = parse_heterogeneous_granted_tail(shape.ability_tokens, &crate::lexer::token_word_refs(tokens), true)? {
        let mut out = vec![anthem.into()];
        out.extend(lower_granted_tail_for_anthem_subject(&clause.subject, &clause.condition, tail));
        return Ok(Some(out));
    }

    if let anthem_grant_grammar::ContinuingSegmentShape::Lose {
        ability_tokens: loss_tokens,
    } = anthem_grant_grammar::parse_continuing_segment_shape(&ability_tokens)
    {
        let loss_tokens = trim_edge_punctuation(loss_tokens);
        let Some(actions) = parse_ability_line(&loss_tokens) else {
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
        out.extend(
            actions
                .into_iter()
                .map(|action| remove_keyword_action_for_anthem_subject(&clause, action)),
        );
        return Ok(Some(out));
    }

    if let Some(actions) = parse_ability_line(&ability_tokens) {
        reject_unimplemented_keyword_actions(&actions, &line_text)?;
        let mut out = vec![anthem.clone().into()];
        let mut granted_any = false;
        for action in actions {
            if action.lowers_to_static_ability() {
                out.push(grant_keyword_action_for_anthem_subject(&clause, action));
                granted_any = true;
            }
        }
        if granted_any {
            return Ok(Some(out));
        }
    }

    for split in attached_grammar::parse_attached_ability_splits_tokens(&ability_tokens)
        .into_iter()
        .rev()
    {
        let Some(actions) = parse_ability_line(split.keyword_tokens) else {
            continue;
        };
        reject_unimplemented_keyword_actions(&actions, &line_text)?;
        let keyword_actions = actions
            .into_iter()
            .filter(|action| action.lowers_to_static_ability())
            .collect::<Vec<_>>();
        if keyword_actions.is_empty() {
            continue;
        }

        // A complete quoted grant can be static, triggered, or activated.
        // Reuse the same typed tail reader as ordinary grant composition;
        // checking only for a colon drops triggered/static quoted abilities.
        if (split.granted_tokens.iter().any(OwnedLexToken::is_quote)
            || split.granted_tokens.first().is_some_and(|token| token.is_word("can")))
            && let Some(tail) = parse_heterogeneous_granted_tail(
                split.granted_tokens, &crate::lexer::token_word_refs(tokens), true,
            )?
        {
            let mut out = vec![anthem.clone().into()];
            for action in keyword_actions {
                out.push(grant_keyword_action_for_anthem_subject(&clause, action));
            }
            out.extend(lower_granted_tail_for_anthem_subject(
                &clause.subject, &clause.condition, tail,
            ));
            return Ok(Some(out));
        }

        if let Some(parsed) = parse_attached_granted_activated_line(split.granted_tokens)? {
            let mut out = vec![anthem.clone().into()];
            for action in keyword_actions {
                out.push(grant_keyword_action_for_anthem_subject(&clause, action));
            }
            let display = display_text_for_tokens(split.granted_tokens, false);
            let grant = grant_object_ability_for_anthem_subject(&clause, parsed, display);
            out.push(grant);
            return Ok(Some(out));
        }
    }

    let has_colon = contains_token_kind(&ability_tokens, TokenKind::Colon);
    if let Some(parsed) = parse_attached_granted_activated_line(&ability_tokens)? {
        let display = display_text_for_tokens(&ability_tokens, false);
        let grant = grant_object_ability_for_anthem_subject(&clause, parsed, display);
        return Ok(Some(vec![anthem.into(), grant]));
    }
    if has_colon {
        return Err(CardTextError::ParseError(format!(
            "unsupported attached activated-ability grant (clause: '{}')",
            line_text
        )));
    }

    if attached_grammar::parse_trigger_intro_tokens(&ability_tokens)
        && let LineAst::Triggered {
            trigger,
            effects,
            max_triggers_per_turn,
        } = crate::clause_support::parse_triggered_line_lexed(&ability_tokens)?
    {
        let parsed = parsed_triggered_ability(
            trigger,
            effects,
            vec![Zone::Battlefield],
            trigger_surface::parse_trigger_frequency_condition_tokens(
                &ability_tokens,
                max_triggers_per_turn,
            ),
            None,
            ReferenceImports::default(),
        );
        if parsed_triggered_ability_is_empty(&parsed) {
            return Err(CardTextError::ParseError(format!(
                "unsupported empty attached triggered grant clause (clause: '{}')",
                line_text
            )));
        }
        let text = crate::lexer::token_word_refs(&ability_tokens).join(" ");
        let grant = grant_object_ability_for_anthem_subject(&clause, parsed, text);
        return Ok(Some(vec![anthem.into(), grant]));
    }

    Err(CardTextError::ParseError(format!(
        "unsupported attached granted ability clause (clause: '{}')",
        line_text
    )))
}

/// Split a leading `custom keyword "<name>"` marker from the rest of a
/// granted list, returning the marker grant and the tail after `, and`.
pub(crate) fn split_custom_keyword_marker_prefix(
    tokens: &[OwnedLexToken],
) -> Result<Option<(StaticAbilityAst, &[OwnedLexToken])>, CardTextError> {
    if !crate::lexer::token_word_refs(tokens).starts_with(&["custom", "keyword"]) {
        return Ok(None);
    }
    let quotes = tokens
        .iter()
        .enumerate()
        .filter_map(|(index, token)| token.is_quote().then_some(index))
        .collect::<Vec<_>>();
    let [_, marker_close, ..] = quotes.as_slice() else {
        return Ok(None);
    };
    let marker_close = *marker_close;
    let mut rest = &tokens[marker_close + 1..];
    while rest.first().is_some_and(|token| token.is_comma()) {
        rest = &rest[1..];
    }
    if !rest.is_empty() {
        if !rest.first().is_some_and(|token| token.is_word("and")) {
            return Ok(None);
        }
        rest = &rest[1..];
        if !rest.first().is_some_and(OwnedLexToken::is_quote) {
            return Ok(None);
        }
    }
    let Some(parts) =
        crate::effect_sentences::parse_custom_keyword_identity_grant_component(&tokens[..=marker_close])?
    else {
        return Ok(None);
    };
    let [crate::cards::builders::GrantedAbilityAst::StaticAbility(marker)] = parts.as_slice() else {
        return Ok(None);
    };
    crate::word_claims::claim_tokens(&tokens[marker_close + 1..tokens.len() - rest.len()]);
    Ok(Some((marker.as_ref().clone(), rest)))
}

pub fn parse_equipped_gets_and_has_activated_ability_line(
    tokens: &[OwnedLexToken],
) -> Result<Option<Vec<StaticAbilityAst>>, CardTextError> {
    let Some(shape) = attached_grammar::parse_equipped_activated_grant_tokens(tokens) else {
        return Ok(None);
    };
    let line_text = crate::lexer::render_token_slice(tokens);
    let ability_tokens_raw = shape.ability_tokens;
    let ability_tokens = trim_edge_punctuation(ability_tokens_raw);
    let has_colon = contains_token_kind(&ability_tokens, TokenKind::Colon);
    let Some(parsed) = parse_attached_granted_activated_line(ability_tokens_raw)? else {
        if has_colon {
            return Err(CardTextError::ParseError(format!(
                "unsupported equipped activated-ability grant (clause: '{}')",
                line_text
            )));
        }
        return Ok(None);
    };

    let mut static_abilities = Vec::new();
    if let Some((get_token, anthem_end)) = shape.anthem_bounds {
        let clause = parse_anthem_clause(tokens, get_token, anthem_end)?;
        static_abilities.push(build_anthem_static_ability(&clause).into());
    }
    static_abilities.push(StaticAbilityAst::AttachedObjectAbilityGrant {
        ability: parsed,
        display: crate::model::ast::AttachedGrantDisplay::has(
            crate::lexer::token_word_refs(&tokens[..shape.has_token]).join(" "),
            display_text_for_tokens(&ability_tokens, true)
        ),
        condition: None,
    });

    Ok(Some(static_abilities))
}

/// Index of a closing double quote that ends a quoted sentence (`."`) and is
/// followed by more top-level tokens: the boundary between a quoted grant and
/// a following sentence on the same line.
fn top_level_sentence_end_after_closing_quote(tokens: &[OwnedLexToken]) -> Option<usize> {
    let mut inside_quotes = false;
    for (index, token) in tokens.iter().enumerate() {
        if !token.is_quote() {
            continue;
        }
        if inside_quotes
            && index > 0
            && tokens[index - 1].is_period()
            && tokens.get(index + 1).is_some_and(|next| next.as_word().is_some())
        {
            return Some(index);
        }
        inside_quotes = !inside_quotes;
    }
    None
}
