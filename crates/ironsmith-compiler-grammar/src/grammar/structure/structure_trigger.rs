use super::*;

/// A result clause refers to the triggering roll, not any matching roll from
/// earlier in the turn. Require the same explicit player on both clauses.
fn parse_trigger_roll_result_predicate(
    trigger_tokens: &[OwnedLexToken],
    predicate_tokens: &[OwnedLexToken],
) -> Option<PredicateAst> {
    use crate::cards::builders::TriggerSpec;
    let trigger = crate::clause_support::parse_trigger_clause_lexed(trigger_tokens).ok()?;
    let player = match trigger {
        TriggerSpec::PlayerRollsPlanarDie { player } | TriggerSpec::PlayerRollsToVisitAttractions { player }
        | TriggerSpec::PlayerRollsDie { player, .. }
        | TriggerSpec::PlayerRollsResult { player, .. } => player,
        _ => return None,
    };
    let TriggerSpec::PlayerRollsResult {
        player: result_player,
        result,
    } = crate::clause_support::parse_trigger_clause_lexed(predicate_tokens).ok()?
    else {
        return None;
    };
    if player != result_player {
        return None;
    }
    Some(PredicateAst::ValueComparison {
        left: Value::EventValue(crate::effect::EventValueSpec::DieResult),
        operator: ValueComparisonOperator::Equal,
        right: Value::Fixed(i32::try_from(result).ok()?),
    })
}

/// "... and a creature named Bruna, the Fading Light, exile them": a comma
/// right after a `named X` predicate tail followed by a short, verbless
/// fragment and another comma is inside the card name ("Bruna, the Fading
/// Light"), not the predicate/effect boundary.
/// "if you control an Employee, a Performer, or a Robot, ..." (Done for the
/// Day): a comma inside a serial list of controlled permanents is not the
/// predicate/effect boundary. The fragment after the comma is another bare
/// "a/an <noun>" item (optionally led by "or"/"and/or") that ends at a comma.
fn comma_continues_controlled_permanent_list(
    predicate_tokens: &[OwnedLexToken],
    after_comma: &[OwnedLexToken],
) -> bool {
    let predicate_words = crate::lexer::token_word_refs(predicate_tokens);
    if !matches!(
        predicate_words.as_slice(),
        ["you", "control", "a" | "an", ..]
    ) {
        return false;
    }
    let Some(next_comma) = after_comma.iter().position(|token| token.is_comma()) else {
        return false;
    };
    let fragment = crate::lexer::token_word_refs(&after_comma[..next_comma]);
    let item = match fragment.as_slice() {
        ["or" | "and/or", rest @ ..] => rest,
        rest => rest,
    };
    matches!(item, ["a" | "an", _] | ["a" | "an", _, _])
}

fn comma_continues_named_card_name(
    predicate_tokens: &[OwnedLexToken],
    after_comma: &[OwnedLexToken],
) -> bool {
    let predicate_words = crate::lexer::token_word_refs(predicate_tokens);
    let Some(named) = predicate_words.iter().rposition(|word| *word == "named") else {
        return false;
    };
    let name_words = &predicate_words[named + 1..];
    if name_words.is_empty()
        || name_words.iter().any(|word| {
            matches!(
                *word,
                "in" | "from" | "with" | "without" | "that" | "you" | "your" | "control"
                    | "controls"
            )
        })
    {
        return false;
    }
    let Some(next_comma) = after_comma.iter().position(|token| token.is_comma()) else {
        return false;
    };
    let fragment = crate::lexer::token_word_refs(&after_comma[..next_comma]);
    if fragment.is_empty() || fragment.len() > 4 {
        return false;
    }
    !fragment.iter().any(|word| {
        matches!(
            *word,
            "exile"
                | "return"
                | "draw"
                | "put"
                | "create"
                | "destroy"
                | "sacrifice"
                | "you"
                | "then"
                | "target"
                | "each"
                | "deal"
                | "deals"
                | "gain"
                | "lose"
                | "search"
                | "counter"
                | "tap"
                | "untap"
                | "meld"
                | "transform"
                | "shuffle"
                | "add"
                | "choose"
                | "look"
                | "reveal"
                | "mill"
                | "discard"
                | "it"
                | "they"
                | "that"
                | "this"
                | "until"
                | "for"
        )
    })
}

pub fn split_triggered_conditional_clause_lexed<'a>(
    tokens: &'a [OwnedLexToken],
    start_idx: usize,
) -> Option<TriggeredConditionalClauseSpec<'a>> {
    // The trigger subject may itself contain a serial type/subtype list. Find
    // the comma whose following clause actually begins with `if`, rather than
    // assuming the first comma ends the trigger header.
    let (leading_tokens, after_if) = primitives::split_lexed_once_on_separator(tokens, || {
        (primitives::comma(), primitives::kw("if")).void()
    })?;
    if leading_tokens.len() <= start_idx
        || leading_tokens
            .iter()
            .any(|token| token.kind == TokenKind::Period)
    {
        // An intervening-if belongs to the trigger's first sentence. An if
        // in a later reflexive or resolution clause cannot replace its body.
        return None;
    }

    let trigger_tokens = &leading_tokens[start_idx..];

    // "if you both own and control this creature and a land named Argoth,
    // Sanctum of Nature, exile them, then meld them into ...": the meld
    // program is an exact effect boundary, and the comma-bearing card names
    // in the predicate must not become candidate split points.
    if let Some(effect_idx) = meld_effect_start(after_if)
        // The meld program must directly follow the condition in the same
        // sentence ("... you may pay {3}{B}{G}. If you do, exile them, then
        // meld them" keeps its payment step, Vanille).
        && !after_if[..effect_idx]
            .iter()
            .any(|token| token.kind == TokenKind::Period)
    {
        let predicate_tokens = trim_lexed_commas(&after_if[..effect_idx])
            .iter()
            .filter(|token| !token.is_comma())
            .cloned()
            .collect::<Vec<_>>();
        let effects_tokens = trim_lexed_commas(&after_if[effect_idx..]);
        if !predicate_tokens.is_empty()
            && !effects_tokens.is_empty()
            && let Some(predicate) = parse_modeled_predicate(&predicate_tokens)
        {
            return Some(TriggeredConditionalClauseSpec {
                trigger_tokens,
                predicate,
                effects_tokens,
            });
        }
    }

    let mut comma_indices = Vec::new();
    let mut inside_quotes = false;
    for (comma_idx, token) in after_if.iter().enumerate() {
        if is_sentence_quote(token) {
            inside_quotes = !inside_quotes;
            continue;
        }
        if inside_quotes || !token.is_comma() {
            continue;
        }
        comma_indices.push(comma_idx);
    }

    // An ordinal triggering-spell condition may itself be a comma-separated
    // union ("the first instant spell, the first sorcery spell, or ...").
    // Its grammar consumes the complete `cast this turn` suffix, so it gives
    // us an exact predicate/effect boundary before the permissive general
    // predicate splitter examines an individually valid first member.
    for &comma_idx in comma_indices.iter().rev() {
        let predicate_tokens = trim_lexed_commas(&after_if[..comma_idx]);
        let effects_tokens = trim_lexed_commas(&after_if[comma_idx + 1..]);
        if predicate_tokens.is_empty() || effects_tokens.is_empty() {
            continue;
        }
        if let Some(predicate) =
            super::super::filters::parse_triggering_spell_ordinal_predicate(predicate_tokens)
        {
            return Some(TriggeredConditionalClauseSpec {
                trigger_tokens,
                predicate,
                effects_tokens,
            });
        }
    }

    // Commas between restrictive adjectives ("nontoken, nonland
    // permanents") are neither the end of the intervening condition nor
    // separators between independent predicates. Keep the full object
    // description, including any shared-name restriction.
    for &comma_idx in &comma_indices {
        let clause = &after_if[..comma_idx];
        if contains_token_kind(clause, TokenKind::Period) {
            break;
        }
        let is_modifier = |token: &OwnedLexToken| {
            token.kind == TokenKind::Word && token.parser_text().starts_with("non")
        };
        if !clause.windows(3).any(|w| is_modifier(&w[0]) && w[1].is_comma() && is_modifier(&w[2])) {
            continue;
        }
        let predicate_tokens = clause.iter().enumerate()
            .filter(|(i, token)| !token.is_comma() || *i == 0 || *i + 1 >= clause.len()
                || !is_modifier(&clause[*i - 1]) || !is_modifier(&clause[*i + 1]))
            .map(|(_, token)| token.clone()).collect::<Vec<_>>();
        let effects_tokens = trim_lexed_commas(&after_if[comma_idx + 1..]);
        if !effects_tokens.is_empty()
            && let Some(predicate @ PredicateAst::ValueComparison {
                left: Value::GreatestSharedNameCount(_), ..
            }) = parse_modeled_predicate(&predicate_tokens)
        {
            return Some(TriggeredConditionalClauseSpec { trigger_tokens, predicate, effects_tokens });
        }
        break;
    }

    // The first comma after `if` is normally the predicate/effect boundary;
    // later commas belong to the coordinated effect body.  Prefer that
    // boundary so an effect such as `copy ..., you may ..., and ...` cannot be
    // absorbed into the predicate merely because its final tail happens to
    // look like a valid split.
    for &comma_idx in &comma_indices {
        let predicate_tokens = trim_lexed_commas(&after_if[..comma_idx]);
        let effects_tokens = trim_lexed_commas(&after_if[comma_idx + 1..]);
        if predicate_tokens.is_empty() || effects_tokens.is_empty() {
            continue;
        }
        if contains_token_kind(predicate_tokens, TokenKind::Period) {
            continue;
        }
        if effects_tokens
            .first()
            .is_some_and(|token| structure_token_is_any(token, &["and", "then"]))
        {
            continue;
        }
        // Search effects commonly contain follow-up commas. When candidates are
        // examined from right to left, a later comma can otherwise absorb the
        // search action into a permissively modeled predicate and leave only a
        // put/reveal/shuffle follow-up as the effect.
        if predicate_candidate_contains_search_action(predicate_tokens) {
            continue;
        }
        if comma_continues_named_card_name(predicate_tokens, &after_if[comma_idx + 1..]) {
            continue;
        }
        if comma_continues_controlled_permanent_list(predicate_tokens, &after_if[comma_idx + 1..])
        {
            continue;
        }
        if predicate_candidate_contains_damage_action(predicate_tokens) {
            continue;
        }
        // A moved-or-cast origin clause ("it entered from your graveyard or
        // you cast it from your graveyard") scopes the trigger event itself;
        // leave it for the trigger parser instead of modeling it as an
        // intervening-if predicate.
        if crate::activation_and_restrictions::trigger_clause_core::clause_words_are_moved_or_cast_origin_condition(
            &crate::lexer::token_word_refs(predicate_tokens),
        ) {
            continue;
        }
        // A duration following a comma belongs to the effect clause. Reject
        // this later split candidate so the preceding comma can preserve the
        // duration at the head of `effects_tokens`. A predicate that itself
        // ends in "this turn" has no separating comma and remains valid.
        if leaf::parse_leaf_restriction_duration_suffix_tokens(predicate_tokens).is_some_and(
            |shape| {
                shape
                    .rest
                    .last()
                    .is_some_and(|token| token.kind == TokenKind::Comma)
            },
        ) {
            continue;
        }
        if let Some(predicate) =
            parse_trigger_roll_result_predicate(trigger_tokens, predicate_tokens)
                .or_else(|| parse_modeled_predicate(predicate_tokens))
        {
            if let Some(next_comma_position) =
                crate::slice_primitives::select_position(&comma_indices, |next_idx| {
                    *next_idx > comma_idx
                })
            {
                let next_comma_idx = comma_indices[next_comma_position];
                let mut next_fragment = trim_lexed_commas(&after_if[comma_idx + 1..next_comma_idx]);
                if next_fragment
                    .first()
                    .is_some_and(|token| structure_token_is_any(token, &["and", "or"]))
                {
                    next_fragment = trim_lexed_commas(&next_fragment[1..]);
                }
                if !next_fragment.is_empty()
                    && !contains_token_kind(next_fragment, TokenKind::Period)
                    && !predicate_candidate_contains_damage_action(next_fragment)
                    && parse_modeled_predicate(next_fragment).is_some()
                {
                    continue;
                }
            }
            return Some(TriggeredConditionalClauseSpec {
                trigger_tokens,
                predicate,
                effects_tokens,
            });
        }
    }

    None
}

/// Start of an "exile them, then meld them into ..." program, ignoring the
/// separating commas.
fn meld_effect_start(tokens: &[OwnedLexToken]) -> Option<usize> {
    const MELD_PROGRAM: &[&str] = &["exile", "them", "then", "meld", "them", "into"];
    (0..tokens.len()).find(|&start| {
        let mut words = tokens[start..].iter().filter(|token| !token.is_comma());
        structure_token_is(&tokens[start], MELD_PROGRAM[0])
            && MELD_PROGRAM.iter().all(|expected| {
                words
                    .next()
                    .is_some_and(|token| structure_token_is(token, expected))
            })
    })
}

pub fn split_state_triggered_clause_lexed<'a>(
    tokens: &'a [OwnedLexToken],
    start_idx: usize,
    split_idx: usize,
) -> Option<StateTriggeredClauseSpec<'a>> {
    if split_idx <= start_idx || split_idx >= tokens.len() {
        return None;
    }
    if !tokens
        .first()
        .is_some_and(|token| structure_token_is_any(token, &["when", "whenever"]))
    {
        return None;
    }

    let trigger_tokens = &tokens[start_idx..split_idx];
    let effects_tokens = trim_lexed_commas(&tokens[split_idx + 1..]);
    if effects_tokens.is_empty() {
        return None;
    }

    let predicate = if let Some(comma_idx) =
        structure_token_kind_index(trigger_tokens, TokenKind::Comma)
        && trigger_tokens
            .get(comma_idx + 1)
            .is_some_and(|token| structure_token_is(token, "if"))
    {
        let state_predicate =
            parse_modeled_predicate(trim_lexed_commas(&trigger_tokens[..comma_idx]))?;
        let gate_predicate =
            parse_modeled_predicate(trim_lexed_commas(&trigger_tokens[comma_idx + 2..]))?;
        PredicateAst::And(Box::new(state_predicate), Box::new(gate_predicate))
    } else {
        parse_modeled_predicate(trigger_tokens)?
    };

    Some(StateTriggeredClauseSpec {
        trigger_tokens,
        display_tokens: &tokens[..split_idx],
        predicate,
        effects_tokens,
    })
}

#[cfg(test)]
mod roll_result_tests {
    use super::*;

    #[test]
    fn attraction_roll_condition_keeps_event_result_and_complete_body() {
        let tokens = crate::lexer::lex_line(
            "Whenever you roll to visit your Attractions, if you roll a 6, you may return this card from your graveyard to the battlefield.", 0).unwrap();
        let spec = split_triggered_conditional_clause_lexed(&tokens, 1).unwrap();
        assert_eq!(
            spec.predicate,
            PredicateAst::ValueComparison {
                left: Value::EventValue(crate::effect::EventValueSpec::DieResult),
                operator: ValueComparisonOperator::Equal,
                right: Value::Fixed(6),
            }
        );
        assert_eq!(spec.effects_tokens[0].parser_text(), "you");
        assert_eq!(spec.effects_tokens[1].parser_text(), "may");
        for predicate in ["an opponent rolls a 6", "you roll a 6 and draw a card"] {
            let header = crate::lexer::lex_line("you roll to visit your Attractions", 0).unwrap();
            let condition = crate::lexer::lex_line(predicate, 0).unwrap();
            assert!(parse_trigger_roll_result_predicate(&header, &condition).is_none());
        }
    }
}
