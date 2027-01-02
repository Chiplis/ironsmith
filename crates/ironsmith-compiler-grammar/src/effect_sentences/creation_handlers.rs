use crate::model::ast::TokenCopySourceAst;
use crate::word_primitives::WordWindows as _;
use crate::cards::builders::ForEachEffectAst;
use crate::cards::builders::{
    CardTextError, ChooseOneModeAst, ConditionalEffectAst, DelayedEffectAst, EffectAst,
    GrantActionAst, GrantedAbilityAst, KeywordAction, ObjectChoiceEffectAst, ObjectRefAst,
    OwnedLexToken, PlayerAst, PredicateAst, StaticAbilityAst, SubjectAst, SubjectVerbActionAst,
    SubjectVerbRoleAst, TagKey, TargetAst, TokenActionAst,
};
use crate::color::ColorSet;
use crate::effect::Value;
use crate::model::CompilerStaticAbilityCore as StaticAbility;
use crate::recognition::{ParseOutcome, RuleId};
use crate::registry::{
    HeadDiscriminator, RegistryCandidate, RegistryRuleMetadata, resolve_registry_candidates,
};
use crate::target::{ObjectFilter, PlayerFilter};
use crate::types::{CardType, Subtype, Supertype};
use ironsmith_core::ValueSurfaceHint;

use super::super::grammar::effects as creation_grammar;
use super::super::grammar::lowering_surfaces::parse_prior_created_token_reference_words;
use super::super::grammar::primitives as grammar;
use super::super::grammar::structure::parse_who_player_predicate_lexed;
use super::super::grammar::token_definitions as token_definition_grammar;
use super::super::keyword_static::parse_value_binding_clause;
use super::super::lexer::{TokenKind, render_token_slice, token_word_refs};
use super::super::object_filters::parse_object_filter;
use super::super::util::{
    parse_target_phrase, parse_value, span_from_tokens, trim_commas, value_contains_unbound_x,
};
use super::clause_pattern_helpers::extract_subject_player;
use super::dispatch_entry::{target_references_it, with_where_x_surface_hints};
use creation_grammar::{CreationPhrase as CreatePhrase, CreationWordClass as CreateWord};

fn parse_create_value_binding(tokens: &[OwnedLexToken]) -> Result<Option<Value>, CardTextError> {
    let span = span_from_tokens(tokens);
    // Each value is read in its own claim scope (`scoped`); only the
    // candidate the resolver keeps passes its claims on.
    type Read = (Option<Value>, crate::word_claims::ClaimSet);
    let resolve = |registry: &'static str, values: Vec<(&'static str, Read)>| {
        let mut candidates = Vec::new();
        for (id, (value, claims)) in values {
            let Some(value) = value else { continue };
            if let Some(kept) = candidates
                .iter_mut()
                .find(|candidate: &&mut RegistryCandidate<Value>| candidate.value == value)
            {
                // An equal reading: either reader's words are read.
                kept.claims.extend(&claims);
                continue;
            }
            candidates.push(
                RegistryCandidate::new(
                    RegistryRuleMetadata::distinct(RuleId::new(id), HeadDiscriminator::grammar(id)),
                    value,
                    span,
                )
                .with_claims(claims),
            );
        }
        match resolve_registry_candidates(RuleId::new(registry), candidates, Vec::new()) {
            ParseOutcome::Match(matched) => Ok(Some(matched.value.value)),
            ParseOutcome::NoMatch => Ok(None),
            ParseOutcome::Error(diagnostic) => Err(diagnostic.into_card_text_error()),
        }
    };

    let static_ability_count = crate::word_claims::scoped(|| {
        crate::keyword_static::parse_where_x_is_number_of_filter_value(tokens)
            .filter(|value| matches!(value.unhinted(), Value::StaticAbilitiesAmong { .. }))
    });
    let specific = resolve(
        "create-value-binding-specific-registry",
        vec![
            ("create-count-static-abilities", static_ability_count),
            (
                "create-count-relative-aggregate",
                crate::word_claims::scoped(|| {
                    crate::keyword_static::parse_where_x_is_aggregate_filter_value(tokens)
                }),
            ),
            (
                "create-count-turn-history",
                crate::word_claims::scoped(|| {
                    crate::grammar::shared_util::value_semantics::parse_turn_history_value_binding(
                        tokens,
                    )
                }),
            ),
            (
                "create-count-relative-players",
                crate::word_claims::scoped(|| {
                    crate::grammar::values::parse_players_who_control_more_than_you_value_lexed(
                        tokens,
                    )
                }),
            ),
            (
                "create-count-triggering-damage-amount",
                crate::word_claims::scoped(|| parse_where_x_is_triggering_damage_amount(tokens)),
            ),
        ],
    )?;
    if specific.is_some() {
        return Ok(specific);
    }

    // The typed value-expression grammar owns every `where X` amount it can
    // prove (it resolves hand counts, trigger references, and arithmetic to
    // their canonical typed values). The broad object-filter count covers
    // only the remainder, so the two candidates are structurally disjoint.
    let value_expression = crate::word_claims::scoped(|| parse_value_binding_clause(tokens));
    let object_filter_count = if value_expression.0.is_none() {
        crate::word_claims::scoped(|| {
            crate::keyword_static::parse_where_x_is_number_of_filter_value(tokens)
        })
    } else {
        (None, crate::word_claims::ClaimSet::default())
    };
    resolve(
        "create-value-binding-generic-registry",
        vec![
            ("create-count-object-filter", object_filter_count),
            ("create-count-value-expression", value_expression),
        ],
    )
}

/// "where X is the amount of damage those creatures dealt to that player"
/// (Quartzwood Crasher): the triggering damage event's amount.
fn parse_where_x_is_triggering_damage_amount(tokens: &[OwnedLexToken]) -> Option<Value> {
    let words = crate::lexer::token_word_refs(tokens);
    let words =
        crate::word_primitives::strip_any_prefix(&words, &[&["where", "x", "is"], &["x", "is"]])
            .map_or(words.as_slice(), |(_, rest)| rest);
    let words = crate::word_primitives::strip_any_prefix(&words, &[&["the"]])
        .map_or(words, |(_, rest)| rest);
    let is_dealt_damage_amount =
        crate::word_primitives::parse_sequence_prefix(words, &["amount", "of", "damage"])
            && crate::word_primitives::sequence_occurs(words, &["dealt"])
            && words.ends_with(&["that", "player"]);
    is_dealt_damage_amount.then(|| {
        Value::EventValue(ironsmith_core::EventValueSpec::Amount)
            .with_surface_hint(ValueSurfaceHint::WhereXIs)
    })
}

fn reject_lossy_for_each_fallback(
    tokens: &[OwnedLexToken],
    full_clause_words: &[&str],
) -> Result<(), CardTextError> {
    creation_grammar::validate_creation_count_fallback_tokens(tokens, full_clause_words)
}

fn replace_dynamic_construct_pt_definition_placeholder(tokens: &mut [OwnedLexToken]) -> bool {
    for token in tokens {
        let Some(power_toughness) = creation_grammar::parse_pt_word(token.parser_text()) else {
            continue;
        };
        let contains_x = matches!(power_toughness.power, creation_grammar::PtComponent::X)
            || matches!(power_toughness.toughness, creation_grammar::PtComponent::X);
        if contains_x {
            return token.replace_word("0/0");
        }
    }
    false
}

pub fn is_probable_token_name_word(word: &str) -> bool {
    if !word
        .chars()
        .all(|ch| ch.is_ascii_alphabetic() || ch == '\'' || ch == '-')
    {
        return false;
    }
    !matches!(
        word,
        "legendary"
            | "artifact"
            | "enchantment"
            | "creature"
            | "token"
            | "tokens"
            | "white"
            | "blue"
            | "black"
            | "red"
            | "green"
            | "colorless"
    )
}

pub fn parse_copy_modifiers_from_tail(
    tail_words: &[&str],
) -> Result<
    (
        Option<ColorSet>,
        Option<Vec<CardType>>,
        Option<Vec<Subtype>>,
        Vec<CardType>,
        Vec<Subtype>,
        Vec<Supertype>,
        Option<(i32, i32)>,
        bool,
        Option<u32>,
        Vec<StaticAbility>,
        bool,
    ),
    CardTextError,
> {
    let parsed = creation_grammar::parse_copy_modifier_words(tail_words)?;
    Ok((
        parsed.set_colors,
        parsed.set_card_types,
        parsed.set_subtypes,
        parsed.added_card_types,
        parsed.added_subtypes,
        parsed.removed_supertypes,
        parsed.set_base_power_toughness,
        parsed.set_base_power_toughness_to_source_totals,
        parsed.starting_loyalty,
        parsed.granted_abilities,
        parsed.loses_soulbond,
    ))
}

pub fn parse_next_end_step_token_delay_flags(tail_words: &[&str]) -> (bool, bool, PlayerFilter) {
    super::super::util::parse_next_end_step_token_delay_flags(tail_words)
}

pub fn trailing_create_at_next_end_step_clause(
    tail_words: &[&str],
) -> Option<(usize, PlayerFilter)> {
    creation_grammar::parse_trailing_create_delay_words(tail_words)
        .map(|spec| (spec.start_word, spec.player))
}

fn parse_create_equal_to_dynamic_count(
    tail_tokens: &[OwnedLexToken],
) -> Result<Option<(Value, usize)>, CardTextError> {
    let Some(spec) = creation_grammar::parse_equal_to_count_clause_tokens(tail_tokens) else {
        return Ok(None);
    };
    // The authored "equal to" that introduces the amount reads with it.
    let authored_equal_to = tail_tokens
        .get(spec.cut_token..spec.cut_token + 2)
        .filter(|pair| pair[0].matches_word("equal") && pair[1].matches_word("to"))
        .unwrap_or_default();
    let mut equal_tokens = super::super::lexer::synthetic_word_tokens(["equal", "to"]);
    equal_tokens.extend_from_slice(spec.value_tokens);
    if crate::grammar::etb_static_lines::parse_equal_to_mana_spent_to_cast_tokens(&equal_tokens) {
        crate::word_claims::claim_tokens(authored_equal_to);
        return Ok(Some((
            Value::ManaSpentToCastThisSpell.with_surface_hint(ValueSurfaceHint::EqualTo),
            spec.cut_token,
        )));
    }
    let references_prior_result = spec
        .value_tokens
        .iter()
        .any(|token| token.matches_word("result"));
    let mut synthetic_tokens = super::super::lexer::synthetic_word_tokens(["where", "x", "is"]);
    synthetic_tokens.extend_from_slice(spec.value_tokens);
    Ok(parse_create_value_binding(&synthetic_tokens)?.map(|value| {
        crate::word_claims::claim_tokens(authored_equal_to);
        let value = if references_prior_result {
            value.with_surface_hint(ValueSurfaceHint::PriorEffectResult)
        } else {
            value
        };
        (
            value.with_surface_hint(ValueSurfaceHint::EqualTo),
            spec.cut_token,
        )
    }))
}

fn double_quoted_rule_bodies(tokens: &[OwnedLexToken]) -> Vec<&[OwnedLexToken]> {
    let mut bodies = Vec::new();
    let mut open: Option<usize> = None;
    for (idx, token) in tokens.iter().enumerate() {
        if token.kind != TokenKind::Quote {
            continue;
        }
        if let Some(start) = open.take() {
            let quoted_name = start >= 2 && tokens[start - 2].is_word("named");
            if start < idx && !quoted_name {
                bodies.push(&tokens[start..idx]);
            }
        } else {
            open = Some(idx + 1);
        }
    }
    // Preprocessed Oracle text can retain an opening quote while folding the
    // final quote into the sentence terminator. The remainder of that same
    // physical sentence is still the authored rule body; retaining it here
    // prevents a later quoted rule in an inline token list from disappearing.
    if let Some(start) = open
        && start < tokens.len()
    {
        bodies.push(&tokens[start..]);
    }
    bodies
}

/// Return the final authored sentence that actually creates a token, but only
/// when that same sentence contains a quoted rule after the create verb.
///
/// The public lowering boundary can retain an entire physical line here. A
/// later sentence such as `Those creatures have "..."` grants an ability to
/// the already-created set; it is not an inline token-blueprint rule. Keeping
/// this sentence boundary prevents that grant from also being copied into the
/// token definition.
fn inline_quoted_token_creation_sentence(tokens: &[OwnedLexToken]) -> Option<&[OwnedLexToken]> {
    inline_quoted_token_creation_sentence_with_ordinal(tokens).map(|(sentence, _, _)| sentence)
}

/// The last create sentence carrying an inline quoted rule, its ordinal among
/// create sentences, and the number of create sentences. A period that ends a
/// quoted rule (`... can't block." Then create ...`) also ends the sentence.
fn inline_quoted_token_creation_sentence_with_ordinal(
    tokens: &[OwnedLexToken],
) -> Option<(&[OwnedLexToken], usize, usize)> {
    // A period inside one quoted ability does not end the creation while
    // another ability in that same explicit list follows its closing quote.
    fn continues_ability_list(tokens:&[OwnedLexToken])->bool {
        if !tokens.first().is_some_and(|token|token.kind==TokenKind::Comma || token.is_any_word(&["and","or"])){return false}
        let tokens=crate::lexer::trim_lexed_commas(tokens);
        let Some(first)=tokens.first() else{return false};
        let tokens=if first.is_any_word(&["and","or"]){crate::lexer::trim_lexed_commas(&tokens[1..])}else{tokens};
        if tokens.first().is_some_and(|token|token.kind==TokenKind::Quote){return true}
        !tokens.is_empty() && crate::word_claims::probe_only(||crate::clause_support::parse_ability_line_lexed(tokens)).is_some()
    }
    let mut sentence_start = 0usize;
    let mut inside_quote = false;
    let mut saw_create = false;
    let mut saw_quote_after_create = false;
    let mut last_create_sentence = None;
    let mut create_sentences = 0usize;

    for (idx, token) in tokens.iter().enumerate() {
        if token.kind == TokenKind::Quote {
            if !inside_quote && saw_create {
                saw_quote_after_create = true;
            }
            inside_quote = !inside_quote;
            let closes_sentence = !inside_quote
                && idx > 0
                && tokens[idx - 1].kind == TokenKind::Period
                && tokens.get(idx + 1).is_some()
                // A quoted name ending in a period ("Vishanki Inc.") is
                // followed by the token's own "with <rules>".
                && !tokens.get(idx + 1).is_some_and(|next| next.is_word("with"))
                && !continues_ability_list(&tokens[idx + 1..]);
            if closes_sentence {
                if saw_create {
                    last_create_sentence =
                        Some((sentence_start, idx + 1, saw_quote_after_create, create_sentences));
                    create_sentences += 1;
                }
                sentence_start = idx + 1;
                saw_create = false;
                saw_quote_after_create = false;
            }
            continue;
        }
        if inside_quote {
            continue;
        }
        if token.is_word("create") || token.is_word("creates") {
            saw_create = true;
        }
        if token.kind == TokenKind::Period {
            if saw_create {
                if saw_quote_after_create || last_create_sentence.is_none_or(|(_, _, quoted, _)| !quoted) {
                    last_create_sentence =
                        Some((sentence_start, idx + 1, saw_quote_after_create, create_sentences));
                }
                create_sentences += 1;
            }
            sentence_start = idx + 1;
            saw_create = false;
            saw_quote_after_create = false;
        }
    }

    if saw_create {
        if saw_quote_after_create || last_create_sentence.is_none_or(|(_, _, quoted, _)| !quoted) {
            last_create_sentence =
                Some((sentence_start, tokens.len(), saw_quote_after_create, create_sentences));
        }
        create_sentences += 1;
    }
    let (start, end, has_inline_quote, ordinal) = last_create_sentence?;
    has_inline_quote.then_some((&tokens[start..end], ordinal, create_sentences))
}

fn tokens_outside_double_quoted_rules(tokens: &[OwnedLexToken]) -> Vec<OwnedLexToken> {
    let mut in_quote = false;
    tokens
        .iter()
        .filter_map(|token| {
            if token.kind == TokenKind::Quote {
                in_quote = !in_quote;
                return None;
            }
            (!in_quote).then(|| token.clone())
        })
        .collect()
}

fn parse_unquoted_token_dynamic_power_toughness(
    tokens: &[OwnedLexToken],
) -> Option<(Value, Value)> {
    let mut in_quote=false;let mut unquoted=Vec::new();let mut index=0;
    while index<tokens.len() {
        let token=&tokens[index];
        if token.kind==TokenKind::Quote {
            in_quote=!in_quote;
        } else if !in_quote {unquoted.push(token.clone());}
        index+=1;
    }
    (0..unquoted.len()).find_map(|start| {
        token_definition_grammar::parse_token_dynamic_power_toughness_tokens(&unquoted[start..])
    })
}

fn parse_quoted_token_dynamic_power_toughness(tokens: &[OwnedLexToken]) -> Option<(Value, Value)> {
    double_quoted_rule_bodies(tokens)
        .into_iter()
        .find_map(token_definition_grammar::parse_token_dynamic_power_toughness_tokens)
}

fn quoted_copy_sacrifice_ability_surface(
    tokens: &[OwnedLexToken],
) -> Option<crate::model::ast::TokenCopySacrificeAbilitySurface> {
    use crate::model::ast::{
        TokenCopySacrificeAbilitySurface, TokenCopySacrificeEndStepSurface,
        TokenCopySacrificeSubjectSurface,
    };

    double_quoted_rule_bodies(tokens)
        .into_iter()
        .find_map(|body| {
            let facts = token_definition_grammar::parse_token_reminder_facts_tokens(body);
            if !facts.sacrifice_at_next_end_step {
                return None;
            }
            let words = token_word_refs(body);
            let end_step = if words
                .word_windows(3)
                .any(|window| window == ["of", "your", "end"])
            {
                TokenCopySacrificeEndStepSurface::Your
            } else {
                TokenCopySacrificeEndStepSurface::The
            };
            let subject = if words
                .word_windows(2)
                .any(|window| window == ["this", "permanent"])
            {
                TokenCopySacrificeSubjectSurface::Permanent
            } else {
                TokenCopySacrificeSubjectSurface::Token
            };
            if is_exact_end_step_self_sacrifice(&words) {
                crate::word_claims::claim_tokens(body);
            }
            Some(TokenCopySacrificeAbilitySurface { end_step, subject })
        })
}

/// "At the beginning of the|your [next] end step, sacrifice this
/// token|permanent." is exactly the delayed self-sacrifice the surface
/// records; any other wording keeps its words for the general readers.
fn is_exact_end_step_self_sacrifice(words: &[&str]) -> bool {
    let Some(rest) = words.strip_prefix(&["at", "the", "beginning", "of"][..]) else {
        return false;
    };
    let Some(rest) = rest.strip_prefix(&["the"][..]).or_else(|| rest.strip_prefix(&["your"][..])) else {
        return false;
    };
    let rest = rest.strip_prefix(&["next"][..]).unwrap_or(rest);
    matches!(
        rest,
        ["end", "step", "sacrifice", "this", "token" | "permanent"]
    )
}

fn append_inline_token_embedded_rule(
    definition: &mut crate::model::token_definition::TokenDefinitionSpec,
    rule_tokens: &[OwnedLexToken],
) -> bool {
    use crate::model::token_definition::TokenDefinitionSpec;

    let (name, rules) = match definition {
        TokenDefinitionSpec::Creature(creature) => {
            (&creature.name, &mut creature.rules.token_rules)
        }
        TokenDefinitionSpec::Artifact(artifact) => (&artifact.name, &mut artifact.token_rules),
        TokenDefinitionSpec::Enchantment(enchantment) => {
            (&enchantment.name, &mut enchantment.token_rules)
        }
        _ => return false,
    };
    let Some(rule) = crate::grammar::token_definitions::parse_embedded_token_rule_tokens(
        rule_tokens,
        Some(name),
    ) else {
        return false;
    };
    // The same authored rule may reach here from both the quoted-rules
    // reader and the inline reader; presentation (ability-word label, the
    // name's capitalization) does not make it a second rule.
    fn rule_identity(
        rule: &crate::model::token_definition::TokenEmbeddedRuleShape,
    ) -> crate::model::token_definition::TokenEmbeddedRuleShape {
        let mut rule = rule.clone();
        if let crate::model::token_definition::TokenEmbeddedRuleShape::LandEntersPutCountersOnSelf {
            label,
            self_name,
            ..
        } = &mut rule
        {
            *label = None;
            *self_name = self_name.as_ref().map(|name| name.to_ascii_lowercase());
        }
        rule
    }
    let identity = rule_identity(&rule);
    if let Some(existing) = rules
        .embedded_rules
        .iter_mut()
        .find(|existing| rule_identity(existing) == identity)
    {
        // "Landfall — Whenever a land you control enters, put a +1/+1 counter
        // on Zabu." (Ka-Zar): the quoted-rules reader already owns this rule;
        // the inline reading only adds its presentation, never a second
        // (generic) copy of the same ability.
        use crate::model::token_definition::TokenEmbeddedRuleShape::LandEntersPutCountersOnSelf as Rule;
        if let (
            Rule { label: existing_label, self_name: existing_name, .. },
            Rule { label, self_name, .. },
        ) = (existing, rule)
        {
            if existing_label.is_none() {
                *existing_label = label;
            }
            if existing_name
                .as_ref()
                .is_none_or(|name| !name.chars().next().is_some_and(char::is_uppercase))
                && self_name.is_some()
            {
                *existing_name = self_name;
            }
            return true;
        }
        false
    } else {
        rules.embedded_rules.push(rule);
        true
    }
}

fn quoted_rule_creates_a_nested_token(tokens: &[OwnedLexToken]) -> bool {
    let words = token_word_refs(tokens);
    crate::word_primitives::parse_sequence_start(&words, &["create"]).is_some_and(|create| {
        words[create + 1..]
            .iter()
            .any(|word| matches!(*word, "token" | "tokens"))
    })
}

/// Return the complete rules list from an authored token pronoun clause when
/// that list mixes ordinary and quoted abilities. Parsing only the quoted
/// body loses siblings such as `indestructible` and a trailing `equip`;
/// parsing the complete list lets the ordinary grant grammar preserve all
/// three typed abilities and their source order.
pub fn mixed_pronoun_token_rule_list(tokens: &[OwnedLexToken]) -> Option<&[OwnedLexToken]> {
    // "They each have flying and "This token can't be enchanted."" (Tetravus)
    // distributes the same list over every created token.
    let (start, head_len) = tokens.iter().enumerate().find_map(|(index, token)| {
        if token.matches_word("it") && tokens.get(index + 1).is_some_and(|next| next.matches_word("has")) {
            return Some((index, 2));
        }
        if !token.matches_word("they") {
            return None;
        }
        if tokens.get(index + 1).is_some_and(|next| next.matches_word("have")) {
            return Some((index, 2));
        }
        (tokens.get(index + 1).is_some_and(|next| next.matches_word("each"))
            && tokens.get(index + 2).is_some_and(|next| next.matches_word("have")))
        .then_some((index, 3))
    })?;
    let rules = tokens.get(start + head_len..)?;
    let open =
        crate::slice_primitives::select_position(rules, |token| token.kind == TokenKind::Quote)?;
    let close = rules
        .iter()
        .enumerate()
        .skip(open + 1)
        .find_map(|(index, token)| (token.kind == TokenKind::Quote).then_some(index))?;
    let prefix = trim_commas(rules.get(..open)?);
    let suffix = trim_commas(rules.get(close + 1..)?);
    // A keyword list ending in one quoted rule ("flying and "...."") is
    // equally a mixed list; only the bare quoted rule keeps its own path.
    let suffix_is_end = suffix.iter().all(|token| token.is_period());
    (!prefix.is_empty() && (!suffix.is_empty() || (suffix_is_end && head_len == 3)))
        .then_some(rules)
}

// The inline `token with ...` tail is one complete grant list, including
// quoted identity operands and independently executable ability programs.
fn inline_token_with_rule_list(tokens: &[OwnedLexToken]) -> Option<&[OwnedLexToken]> {
    let mut quoted=false;
    for (index,token) in tokens.iter().enumerate() {
        if token.kind==TokenKind::Quote {quoted=!quoted;continue;}
        if quoted || !token.is_any_word(&["token","tokens"])
            || !tokens.get(index+1).is_some_and(|next|next.is_word("with"))
            || !tokens[..index].iter().any(|word|word.matches_word("create")) {continue;}
        let rules=&tokens[index+2..];
        if rules.iter().filter(|token|token.kind==TokenKind::Quote).count()>=4 {
            return Some(rules);
        }
    }
    None
}

/// A quoted rule the creating statement retained (as a granted ability or a
/// typed blueprint rule) is owned there; the blueprint's generic quoted-rule
/// reader must not also report it as unread. Rules no owner accepted stay
/// unread, so lowering still rejects rather than drops them.
fn parse_inline_token_granted_abilities(
    definition: &mut crate::model::token_definition::TokenDefinitionSpec,
    tokens: &[OwnedLexToken],
) -> Vec<GrantedAbilityAst> {
    let mut unowned: Vec<*const OwnedLexToken> = Vec::new();
    let abilities = parse_inline_token_granted_abilities_owned(definition, tokens, &mut unowned);
    let token_rules = match definition {
        crate::model::token_definition::TokenDefinitionSpec::Creature(creature) => {
            Some(&mut creature.rules.token_rules)
        }
        crate::model::token_definition::TokenDefinitionSpec::Artifact(artifact) => {
            Some(&mut artifact.token_rules)
        }
        crate::model::token_definition::TokenDefinitionSpec::Enchantment(enchantment) => {
            Some(&mut enchantment.token_rules)
        }
        _ => None,
    };
    if let Some(token_rules) = token_rules {
        for body in double_quoted_rule_bodies(tokens) {
            if unowned.contains(&body.as_ptr()) {
                continue;
            }
            let rendered = crate::lexer::render_token_slice(
                crate::util::trim_edge_punctuation_tokens(body),
            );
            token_rules.unread_rules.retain(|unread| unread != &rendered);
        }
    }
    abilities
}

fn parse_inline_token_granted_abilities_owned(
    definition: &mut crate::model::token_definition::TokenDefinitionSpec,
    tokens: &[OwnedLexToken],
    unowned: &mut Vec<*const OwnedLexToken>,
) -> Vec<GrantedAbilityAst> {
    fn preserve_authored_trigger_intro(
        ability: &mut GrantedAbilityAst,
        rule_tokens: &[OwnedLexToken],
    ) {
        let GrantedAbilityAst::ParsedObjectAbility { ability, .. } = ability else {
            return;
        };
        let Some(ast_intro) = rule_tokens
            .first()
            .and_then(|token| match token.parser_text() {
                "when" => Some(crate::model::ast::TriggerIntroSurfaceAst::When),
                "whenever" => Some(crate::model::ast::TriggerIntroSurfaceAst::Whenever),
                "at" => Some(crate::model::ast::TriggerIntroSurfaceAst::At),
                _ => None,
            })
        else {
            return;
        };

        let crate::model::CompilerAbilityKindCore::Triggered(triggered) = ability.kind_mut() else {
            return;
        };
        if !matches!(
            triggered.trigger,
            crate::model::ast::TriggerSpec::WithIntro { .. }
        ) {
            triggered.trigger = crate::model::ast::TriggerSpec::WithIntro {
                intro: ast_intro,
                trigger: Box::new(triggered.trigger.clone()),
            };
        }

        // Keep the authored intro on both compiler views used by reference
        // preparation and final lowering.
        ability.trigger_spec = Some(Box::new(triggered.trigger.clone()));
    }

    let mut abilities = Vec::new();
    // An Aura token's unquoted "with enchant ... and <keyword>" describes
    // both its attachment restriction and its other intrinsic abilities.
    if let token_definition_grammar::TokenDefinitionSpec::Enchantment(shape) = definition
        && shape.subtypes.contains(&Subtype::Aura)
        && let Some(start) = tokens.windows(2).position(|pair| {
            pair[0].parser_text() == "with" && pair[1].parser_text() == "enchant"
        })
    {
        let rules = crate::util::trim_edge_punctuation_tokens(&tokens[start + 1..]);
        let (grants, claims) = crate::word_claims::speculative(|| {
            super::parse_granted_abilities_for_gain_clause(rules, &token_word_refs(rules), false)
        });
        if let Ok((items, false)) = grants
            && items.iter().any(|item| matches!(item, GrantedAbilityAst::StaticAbility(ability)
                if matches!(ability.as_ref(), StaticAbilityAst::AttachmentRestriction { .. })))
        {
            claims.keep();
            crate::word_claims::claim_tokens(&tokens[start..start + 1]);
            return items;
        }
    }
    // Two separate stat sentences on a creature token define a single
    // continuously evaluated P/T pair. Keep their two count operands.
    if matches!(definition, token_definition_grammar::TokenDefinitionSpec::Creature(_))
        && let [first, second] = double_quoted_rule_bodies(tokens).as_slice()
        && let Some((power, toughness)) =
            token_definition_grammar::parse_separate_counter_stat_rules(first, second)
    {
        return vec![GrantedAbilityAst::StaticAbility(Box::new(StaticAbilityAst::Static(
            StaticAbility::characteristic_defining_pt(power, toughness),
        )))];
    }
    if let Some(rule_tokens) = mixed_pronoun_token_rule_list(tokens).or_else(||inline_token_with_rule_list(tokens))
        && let Ok(parsed) =
            super::parse_granted_abilities_for_token_definition(definition, rule_tokens)
    {
        for mut ability in parsed {
            preserve_authored_trigger_intro(&mut ability, rule_tokens);
            if !abilities.iter().any(|existing| existing == &ability) {
                abilities.push(ability);
            }
        }
        // Every member of this grammar-proven list has been retained as an
        // executable granted ability.  Do not run the per-quote reminder
        // fallback afterward: it can compact only one member and would both
        // duplicate the activation and drop the ordinary keyword/P/T grant.
        if !abilities.is_empty() {
            return abilities;
        }
    }
    // The public create-clause route reconstructs a compact token-definition
    // slice that may omit quoted suffixes. Recover the typed authored order
    // and named self surfaces from the complete clause before reminder
    // merging adds the executable specialized rules.
    if let crate::model::token_definition::TokenDefinitionSpec::Creature(creature) = definition {
        let presentations = token_definition_grammar::authored_inline_rule_presentations(
            tokens,
            Some(&creature.name),
        );
        for presentation in presentations {
            if !creature
                .rules
                .authored_inline_rules
                .iter()
                .any(|existing| existing == &presentation)
            {
                creature.rules.authored_inline_rules.push(presentation);
            }
        }
    }
    // The quoted grant and the trailing `and equip {N}` form one Equipment
    // payload, but the latter sits outside the quoted-rule slices handled
    // below. Recover only those typed Equipment facts from the complete
    // clause; merging all complete-clause reminder facts would also leak
    // keywords from nested tokens inside quotes onto the outer token.
    let rule_source = token_definition_grammar::token_definition_rule_tokens(tokens);
    let token_name = token_definition_grammar::token_definition_name(tokens);
    let complete_reminder = token_definition_grammar::parse_named_token_reminder_facts_tokens(
        &rule_source,
        token_name.as_deref(),
    );
    token_definition_grammar::merge_authored_token_equipment_facts(
        definition,
        &complete_reminder,
    );
    let outer_tokens = token_definition_grammar::token_definition_outer_tokens(tokens);
    let outer_reminder = token_definition_grammar::parse_token_reminder_facts_tokens(&outer_tokens);
    token_definition_grammar::merge_authored_token_definition_facts(definition, &outer_reminder);
    for rule_tokens in double_quoted_rule_bodies(tokens) {
        // Reminder parsing intentionally scans a whole quoted token rule so
        // specialized rules such as a dies-triggered token creation can be
        // retained in the blueprint. Keywords inside the token created by
        // that rule, however, belong to the nested token. Preserve the outer
        // token's already-established keyword set across that broad scan.
        let outer_keywords = quoted_rule_creates_a_nested_token(rule_tokens)
            .then(|| match definition {
                crate::model::token_definition::TokenDefinitionSpec::Creature(creature) => {
                    Some(creature.keywords.clone())
                }
                _ => None,
            })
            .flatten();
        let reminder = token_definition_grammar::parse_named_token_reminder_facts_tokens(
            rule_tokens,
            token_name.as_deref(),
        );
        let reminder = reminder.without_rule_effect_keywords();
        let conflicting_combat_restriction =
            match (&*definition, reminder.creature_combat_restriction()) {
                (
                    crate::model::token_definition::TokenDefinitionSpec::Creature(creature),
                    Some(incoming),
                ) => creature
                    .rules
                    .combat_restriction
                    .as_ref()
                    .is_some_and(|existing| existing != incoming),
                _ => false,
            };
        // `combat_restriction` is the token blueprint's compact slot for one
        // intrinsic restriction. A second independently quoted rule must
        // continue through the ordinary granted-ability parser; replacing
        // the first slot here silently discards one of the two.
        let merged = !conflicting_combat_restriction
            && token_definition_grammar::merge_authored_token_definition_facts(definition, &reminder);
        if let Some(keywords) = outer_keywords
            && let crate::model::token_definition::TokenDefinitionSpec::Creature(creature) =
                definition
        {
            creature.keywords = keywords;
        }
        // A complete quoted static rule with its own filtered subject is a
        // granted ability of the created token. Reminder extraction may have
        // already cached the same text as an embedded token-rule shape,
        // which makes the generic ability parser think the rule was fully
        // lowered even though that compact cache cannot carry the filtered
        // grant. Probe a surface-neutral copy first and keep only the typed
        // filtered grant; intrinsic self rules continue through the compact
        // reminder path below.
        let mut filtered_probe = definition.clone();
        match &mut filtered_probe {
            crate::model::token_definition::TokenDefinitionSpec::Creature(creature) => {
                creature.rules.combat_restriction = None;
                creature.rules.token_rules.embedded_rules.clear();
            }
            crate::model::token_definition::TokenDefinitionSpec::Artifact(artifact) => {
                artifact.token_rules.embedded_rules.clear();
            }
            _ => {}
        }
        if let Ok(Some(ability)) =
            crate::keyword_static::parse_attacks_each_combat_if_able_line(rule_tokens)
        {
            let ability = GrantedAbilityAst::StaticAbility(Box::new(ability));
            if !abilities.iter().any(|existing| existing == &ability) {
                abilities.push(ability);
            }
            continue;
        }
        // This probe exists only to recover complete filtered static grants.
        // Trigger and activation introductions cannot produce one of those
        // static carriers. Keep them on their dedicated typed paths instead
        // of entering the complete grant parser twice while the enclosing
        // create statement is still being recognized.
        let starts_triggered_rule = rule_tokens
            .first()
            .is_some_and(|token| token.is_any_word(&["when", "whenever", "at"]));
        let rule_words = token_word_refs(rule_tokens);
        let starts_intrinsic_self_rule = crate::word_primitives::parse_any_sequence_prefix(
            &rule_words,
            &[&["this", "token"], &["this", "creature"]],
        );
        // An Equipment token's "Equipped creature gets ... and has ..." rule
        // is already the typed Equipment payload (attached grants); probing
        // it again as a filtered grant duplicates every keyword (Mabel's
        // Cragflame "has vigilance, trample, haste, and vigilance").
        let equipment_rule_owned = merged
            && matches!(
                &*definition,
                crate::model::token_definition::TokenDefinitionSpec::Artifact(artifact)
                    if artifact.equipment_rules.is_some()
            )
            && crate::word_primitives::parse_sequence_prefix(
                &rule_words,
                &["equipped", "creature"],
            )
            && rule_words
                .iter()
                .position(|word| *word == "has")
                .is_some_and(|has| {
                    let granted = &rule_words[has + 1..];
                    !granted.is_empty()
                        && granted.iter().all(|word| {
                            matches!(
                                *word,
                                "and"
                                    | "vigilance"
                                    | "trample"
                                    | "haste"
                                    | "flying"
                                    | "lifelink"
                                    | "deathtouch"
                                    | "menace"
                                    | "reach"
                                    | "hexproof"
                                    | "indestructible"
                            )
                        })
                });
        let filtered_grant_probe = (!starts_triggered_rule
            && !starts_intrinsic_self_rule
            && !equipment_rule_owned
            && !rule_tokens
                .iter()
                .any(|token| token.kind == TokenKind::Colon))
        .then(|| super::parse_granted_abilities_for_token_definition(&filtered_probe, rule_tokens));
        if let Some(Ok(parsed)) = filtered_grant_probe {
            // A compound filtered rule ("Enchanted creature has base power
            // and toughness 2/2, has lifelink, and is a Cleric in addition to
            // its other types") grants an ability AND changes the filtered
            // object's characteristics. Those sibling characteristic statics
            // have no compact reminder slot, so keep them with the grant
            // instead of silently dropping them.
            let is_filtered_characteristic = |ability: &GrantedAbilityAst| matches!(ability,
                GrantedAbilityAst::StaticAbility(ability) if matches!(ability.as_ref(),
                    StaticAbilityAst::Static(static_ability) if matches!(&static_ability.payload,
                        ironsmith_core::StaticAbilityPayload::SetBasePowerToughness { .. }
                        | ironsmith_core::StaticAbilityPayload::SetBasePowerToughnessValue { .. }
                        | ironsmith_core::StaticAbilityPayload::SetBasePower { .. }
                        | ironsmith_core::StaticAbilityPayload::SetBaseToughness { .. }
                        | ironsmith_core::StaticAbilityPayload::AddCardTypes { .. }
                        | ironsmith_core::StaticAbilityPayload::SetCardTypes { .. }
                        | ironsmith_core::StaticAbilityPayload::AddSubtypes { .. }
                        | ironsmith_core::StaticAbilityPayload::SetColors { .. }
                        | ironsmith_core::StaticAbilityPayload::AddColors { .. }
                        | ironsmith_core::StaticAbilityPayload::AddSupertypes { .. })));
            let is_filtered_grant = |ability: &GrantedAbilityAst| match ability {
                GrantedAbilityAst::StaticAbility(ability) => match ability.as_ref() {
                    StaticAbilityAst::GrantStaticAbility { .. }
                    | StaticAbilityAst::GrantKeywordAction { .. }
                    | StaticAbilityAst::GrantObjectAbility { .. } => true,
                    StaticAbilityAst::Static(static_ability) => matches!(
                        &static_ability.payload,
                        ironsmith_core::StaticAbilityPayload::GrantObjectAbilityForFilter(_)
                    ),
                    _ => false,
                },
                GrantedAbilityAst::ParsedObjectAbility { ability, .. } => {
                    let crate::model::CompilerAbilityKindCore::Static(ability) = ability.kind()
                    else {
                        return false;
                    };
                    matches!(
                        &ability.payload,
                        ironsmith_core::StaticAbilityPayload::GrantObjectAbilityForFilter(_)
                    )
                }
                _ => false,
            };
            if parsed.iter().any(|ability| is_filtered_grant(ability)) {
                for ability in parsed {
                    if (is_filtered_grant(&ability) || is_filtered_characteristic(&ability))
                        && !abilities.iter().any(|existing| existing == &ability)
                    {
                        abilities.push(ability);
                    }
                }
                continue;
            }
        }
        if merged {
            // Specialized token rules belong to the token blueprint. This is
            // particularly important after outer dispatch strips the quoted
            // suffix before parsing the create action: restore the typed rule
            // before deciding whether a generic granted ability is needed.
            // Reapply the outer clause so an Equipment rule body cannot
            // discard a trailing `and equip` clause outside its quotes. Do
            // not merge keywords from a nested token rule into this token.
            token_definition_grammar::merge_authored_token_definition_facts(definition, &outer_reminder);
            // Merged presentation/reminder facts alone do not prove that an
            // entire triggered rule has an executable blueprint owner. The
            // granted parser checks that owner before retaining a fallback.
            if !starts_triggered_rule { continue; }
        }
        if !conflicting_combat_restriction
            && append_inline_token_embedded_rule(definition, rule_tokens)
        {
            continue;
        }
        let parse_definition = conflicting_combat_restriction.then(|| {
            let mut parse_definition = definition.clone();
            if let crate::model::token_definition::TokenDefinitionSpec::Creature(creature) =
                &mut parse_definition
            {
                creature.rules.combat_restriction = None;
            }
            parse_definition
        });
        let final_grant_parse = super::parse_granted_abilities_for_token_definition(
            parse_definition.as_ref().unwrap_or(definition),
            rule_tokens,
        );
        let Ok(parsed) = final_grant_parse else {
            // Token definitions have a number of older specialized shapes.
            // An unsupported generic nested rule must leave those paths
            // available rather than turning an otherwise parseable card into
            // a hard error.
            unowned.push(rule_tokens.as_ptr());
            continue;
        };
        if parsed.is_empty() {
            unowned.push(rule_tokens.as_ptr());
        }
        for mut ability in parsed {
            preserve_authored_trigger_intro(&mut ability, rule_tokens);
            if !abilities.iter().any(|existing| existing == &ability) {
                abilities.push(ability);
            }
        }
    }
    abilities
}

fn intrinsic_token_ability_represents_dynamic_power_toughness(
    definition: &crate::model::token_definition::TokenDefinitionSpec,
    granted_abilities: &[GrantedAbilityAst],
    dynamic: &(Value, Value),
) -> bool {
    fn same_value(left: &Value, right: &Value) -> bool {
        let (left, right) = (left.unhinted(), right.unhinted());
        if left == right { return true; }
        match (left, right) {
            (Value::CardTypesInGraveyard(player), Value::CardTypesAmong(filter))
            | (Value::CardTypesAmong(filter), Value::CardTypesInGraveyard(player)) => {
                filter == &ObjectFilter::default().in_zone(crate::Zone::Graveyard).owned_by(player.clone())
            }
            (Value::Add(left_a, left_b), Value::Add(right_a, right_b)) => {
                same_value(left_a, right_a) && same_value(left_b, right_b)
            }
            _ => false,
        }
    }
    let same_values = |power: &Value, toughness: &Value| {
        same_value(power, &dynamic.0) && same_value(toughness, &dynamic.1)
    };
    if granted_abilities.iter().any(|ability| {
        let payload = match ability {
            GrantedAbilityAst::StaticAbility(static_ability) => {
                let StaticAbilityAst::Static(static_ability) = static_ability.as_ref() else {
                    return false;
                };
                &static_ability.payload
            }
            GrantedAbilityAst::ParsedObjectAbility { ability, .. } => {
                let crate::model::CompilerAbilityKindCore::Static(static_ability) = ability.kind()
                else {
                    return false;
                };
                &static_ability.payload
            }
            _ => return false,
        };
        let ironsmith_core::StaticAbilityPayload::CharacteristicDefiningPt { power, toughness } =
            payload
        else {
            return false;
        };
        same_values(power, toughness)
    }) {
        return true;
    }

    let crate::model::token_definition::TokenDefinitionSpec::Creature(creature) = definition else {
        return false;
    };
    let creature_count = Value::Count(ObjectFilter::creature().you_control());
    same_values(&creature_count, &creature_count)
        && creature
            .rules
            .token_rules
            .embedded_rules
            .iter()
            .any(|rule| {
                rule == &crate::model::token_definition::TokenEmbeddedRuleShape::
                PowerToughnessEqualCreaturesYouControl
            })
}

fn incorporate_quoted_dynamic_power_toughness(
    definition: &crate::model::token_definition::TokenDefinitionSpec,
    granted_abilities: &mut Vec<GrantedAbilityAst>,
    dynamic_power_toughness: &mut Option<(Value, Value)>,
    quoted_dynamic: (Value, Value),
) {
    if intrinsic_token_ability_represents_dynamic_power_toughness(
        definition,
        granted_abilities,
        &quoted_dynamic,
    ) {
        *dynamic_power_toughness = None;
        return;
    }

    // A P/T rule authored inside quotes is an intrinsic characteristic-
    // defining ability of the token, even when it references only the
    // creating player's state. Treating it as a one-time post-creation base
    // P/T assignment loses both its runtime behavior and its token-blueprint
    // surface.
    let ability = GrantedAbilityAst::StaticAbility(Box::new(StaticAbilityAst::Static(
        StaticAbility::characteristic_defining_pt(quoted_dynamic.0, quoted_dynamic.1),
    )));
    if !granted_abilities
        .iter()
        .any(|existing| existing == &ability)
    {
        granted_abilities.push(ability);
    }
    *dynamic_power_toughness = None;
}

fn parse_inline_copy_granted_abilities(tokens: &[OwnedLexToken]) -> Vec<GrantedAbilityAst> {
    let mut abilities = Vec::new();
    // A copied token's mixed grant list is one operand. In particular the
    // quoted name after `custom keyword` is identity data, while a following
    // quoted rule is an independently executable intrinsic ability.
    if let Some(rules) = mixed_pronoun_token_rule_list(tokens) {
        if let Ok((granted, false)) = super::parse_granted_abilities_for_gain_clause(
            rules, &token_word_refs(rules), false,
        ) {
            let start = tokens.len() - rules.len();
            crate::word_claims::claim_tokens(&tokens[start.saturating_sub(2)..start]);
            abilities.extend(granted);
        }
    }
    for rule_tokens in double_quoted_rule_bodies(tokens) {
        if token_definition_grammar::parse_token_reminder_facts_tokens(rule_tokens)
            .sacrifice_at_next_end_step
            // A conditional end-step sacrifice has no delayed-flag form (the
            // creator clears that flag for an intervening `if`); it exists
            // only as this granted triggered ability (CR 603.4).
            && !token_word_refs(rule_tokens).contains(&"if")
        {
            // Copy-token delayed-sacrifice text has a dedicated AST field and
            // must not also be installed as an ordinary granted ability.
            continue;
        }
        let clause_words = token_word_refs(rule_tokens);
        let parsed = (|| -> Result<_, CardTextError> {
            if let Some(ability) =
                super::gain_ability::parse_granted_activated_or_triggered_ability_for_gain(
                    rule_tokens,
                    &clause_words,
                )?
            {
                return Ok((vec![ability], false));
            }
            super::parse_granted_abilities_for_gain_clause(rule_tokens, &clause_words, false)
        })();
        let Ok((granted, false)) = parsed else {
            continue;
        };
        for ability in granted {
            if !abilities.iter().any(|existing| existing == &ability) {
                abilities.push(ability);
            }
        }
    }
    abilities
}

fn merge_inline_copy_granted_ability(
    granted_abilities: &mut Vec<GrantedAbilityAst>,
    candidate: GrantedAbilityAst,
) -> bool {
    if granted_abilities
        .iter()
        .any(|existing| existing == &candidate)
    {
        return false;
    }
    granted_abilities.push(candidate);
    true
}

fn has_quoted_end_of_combat_exile(tokens: &[OwnedLexToken]) -> bool {
    parse_inline_copy_granted_abilities(tokens).is_empty()
        && double_quoted_rule_bodies(tokens).into_iter().any(|body| {
            matches!(crate::lexer::parser_token_word_refs(body).as_slice(),
                ["at", "end", "of", "combat", "exile", "this", "token" | "creature"]
                | ["at", "the", "end", "of", "combat", "exile", "this", "token" | "creature"])
        })
}

fn attach_inline_token_granted_abilities_to_effect(
    effect: &mut EffectAst,
    tokens: &[OwnedLexToken],
) -> bool {
    if let EffectAst::SubjectVerb(subject_verb) = effect {
        match &mut subject_verb.action {
            SubjectVerbActionAst::Tokens(TokenActionAst::CreateTokenCopy {
                exile_at_end_of_combat,
                sacrifice_at_next_end_step,
                sacrifice_at_next_end_step_ability_surface,
                granted_abilities,
                ..
            }) => {
                let mut attached = false;
                if has_quoted_end_of_combat_exile(tokens) {
                    *exile_at_end_of_combat = true;
                    attached = true;
                }
                if *sacrifice_at_next_end_step
                    && sacrifice_at_next_end_step_ability_surface.is_none()
                {
                    *sacrifice_at_next_end_step_ability_surface =
                        quoted_copy_sacrifice_ability_surface(tokens);
                    attached |= sacrifice_at_next_end_step_ability_surface.is_some();
                }
                for ability in parse_inline_copy_granted_abilities(tokens) {
                    attached |= merge_inline_copy_granted_ability(granted_abilities, ability);
                }
                if attached {
                    return true;
                }
            }
            _ => {}
        }
    }

    if let EffectAst::SubjectVerb(subject_verb) = effect
        && let SubjectVerbActionAst::Tokens(TokenActionAst::CreateTokenWithMods {
            definition,
            dynamic_power_toughness,
            granted_abilities,
            ability_presentation,
            ..
        }) = &mut subject_verb.action
    {
        for ability in parse_inline_token_granted_abilities(definition, tokens) {
            if !granted_abilities
                .iter()
                .any(|existing| existing == &ability)
            {
                granted_abilities.push(ability);
            }
        }
        if let Some(dynamic) = parse_quoted_token_dynamic_power_toughness(tokens) {
            incorporate_quoted_dynamic_power_toughness(
                definition,
                granted_abilities,
                dynamic_power_toughness,
                dynamic,
            );
        }
        if ability_presentation.is_none() {
            *ability_presentation = Some(ironsmith_core::TokenAbilityPresentation::InlineWith);
        }
        return true;
    }

    if let EffectAst::Coordination(program) = effect {
        // The final creation operand owns a trailing quoted ability.
        // Walking conjunction members forward attaches the Pilot's rule to
        // the preceding Treasure in "create A and B with ...".
        for member in program.members.iter_mut().rev() {
            if attach_inline_token_granted_abilities_to_last_create(&mut member.effects, tokens) {
                return true;
            }
        }
        return false;
    }

    let mut found = false;
    crate::model::visit::for_each_nested_effects_mut(effect, true, |nested| {
        if !found {
            found = attach_inline_token_granted_abilities_to_last_create(nested, tokens);
        }
    });
    found
}

/// Production sentence dispatch strips embedded token rules before parsing the
/// outer create action so quoted colons and verbs cannot win outer dispatch.
/// Reattach those original quoted bodies to the create AST after that parse.
pub fn attach_inline_token_granted_abilities_to_last_create(
    effects: &mut [EffectAst],
    tokens: &[OwnedLexToken],
) -> bool {
    let Some((tokens, ordinal, create_sentences)) =
        inline_quoted_token_creation_sentence_with_ordinal(tokens)
    else {
        return false;
    };
    if double_quoted_rule_bodies(tokens).is_empty() {
        return false;
    }
    // A quoted rule in an earlier create sentence belongs to that sentence's
    // token, not to a later sentence's creation.
    fn contains_create(effect: &EffectAst) -> bool {
        if matches!(
            effect,
            EffectAst::SubjectVerb(subject_verb)
                if matches!(
                    subject_verb.action,
                    SubjectVerbActionAst::Tokens(TokenActionAst::CreateTokenWithMods { .. })
                )
        ) {
            return true;
        }
        let mut found = false;
        crate::model::visit::for_each_nested_effects(effect, true, |nested| {
            found |= nested.iter().any(contains_create);
        });
        found
    }
    let is_top_level_create = |effect: &EffectAst| contains_create(effect);
    if ordinal + 1 < create_sentences
        && effects.iter().filter(|effect| is_top_level_create(effect)).count() == create_sentences
    {
        let Some(effect) = effects
            .iter_mut()
            .filter(|effect| is_top_level_create(effect))
            .nth(ordinal)
        else {
            return false;
        };
        return attach_inline_token_granted_abilities_to_effect(effect, tokens);
    }
    for effect in effects.iter_mut().rev() {
        if attach_inline_token_granted_abilities_to_effect(effect, tokens) {
            return true;
        }
    }
    false
}

/// Keep an inline quoted copy exception on the replacement copy only.
///
/// A cross-sentence self replacement is parsed jointly so its target can be
/// shared. During that joint parse, the quoted `except the token has ...`
/// suffix can be observed once by the initial copy clause and again as a
/// coordinated set grant. The final authored create sentence proves that the
/// rule belongs to the replacement copy, so remove only those two exact
/// duplicates after the replacement copy has retained the typed grant.
pub fn recognize_inline_copy_self_replacement_grants(
    effects: &mut [EffectAst],
    tokens: &[OwnedLexToken],
) -> bool {
    fn copy_has_grants(effect: &EffectAst, expected: &[GrantedAbilityAst]) -> bool {
        let direct = match effect {
            EffectAst::SubjectVerb(subject_verb) => match &subject_verb.action {
                SubjectVerbActionAst::Tokens(TokenActionAst::CreateTokenCopy {
                    granted_abilities,
                    ..
                }) => granted_abilities == expected,
                _ => false,
            },
            _ => false,
        };
        if direct {
            return true;
        }
        let mut found = false;
        crate::model::visit::for_each_nested_effects(effect, true, |nested| {
            found |= nested
                .iter()
                .any(|effect| copy_has_grants(effect, expected));
        });
        found
    }

    fn clear_matching_copy_grants(effects: &mut [EffectAst], expected: &[GrantedAbilityAst]) {
        for effect in effects {
            if let EffectAst::SubjectVerb(subject_verb) = effect {
                match &mut subject_verb.action {
                    SubjectVerbActionAst::Tokens(TokenActionAst::CreateTokenCopy {
                        granted_abilities,
                        ..
                    }) if granted_abilities == expected => granted_abilities.clear(),
                    _ => {}
                }
            }
            crate::model::visit::for_each_nested_effects_mut(effect, true, |nested| {
                clear_matching_copy_grants(nested, expected);
            });
        }
    }

    fn is_duplicate_token_set_grant(effect: &EffectAst, expected: &[GrantedAbilityAst]) -> bool {
        let EffectAst::SubjectVerb(subject_verb) = effect else {
            return false;
        };
        let SubjectVerbActionAst::Grants(GrantActionAst::GrantAbilitiesAll {
            filter,
            abilities,
            duration,
            condition,
            set_quantifier_surface,
            lock_filter_at_resolution,
        }) = &subject_verb.action
        else {
            return false;
        };
        let mut token_filter = ObjectFilter::default();
        token_filter.token = true;
        filter == &token_filter
            && abilities == expected
            && *duration == crate::effect::Until::Forever
            && condition.is_none()
            && set_quantifier_surface.is_none()
            && *lock_filter_at_resolution
    }

    fn remove_duplicate_token_set_grants(
        effects: &mut Vec<EffectAst>,
        expected: &[GrantedAbilityAst],
    ) -> bool {
        fn remove_from_effect(effect: &mut EffectAst, expected: &[GrantedAbilityAst]) -> bool {
            let mut changed = false;
            match effect {
                EffectAst::Coordination(coordination) => {
                    for member in &mut coordination.members {
                        changed |= remove_duplicate_token_set_grants(&mut member.effects, expected);
                    }
                    coordination
                        .members
                        .retain(|member| !member.effects.is_empty());
                }
                _ => crate::model::visit::for_each_nested_effects_mut(effect, true, |nested| {
                    for effect in nested {
                        changed |= remove_from_effect(effect, expected);
                    }
                }),
            }
            changed
        }

        let before = effects.len();
        effects.retain(|effect| !is_duplicate_token_set_grant(effect, expected));
        let mut changed = effects.len() != before;
        for effect in effects {
            changed |= remove_from_effect(effect, expected);
        }
        changed
    }

    let Some(replacement_sentence) = inline_quoted_token_creation_sentence(tokens) else {
        return false;
    };
    let unquoted_replacement = tokens_outside_double_quoted_rules(replacement_sentence);
    let replacement_words = token_word_refs(&unquoted_replacement);
    if !crate::word_primitives::sequence_occurs(&replacement_words, &["instead", "create"])
        || !crate::word_primitives::sequence_occurs(
            &replacement_words,
            &["except", "the", "token", "has"],
        )
    {
        return false;
    }
    let expected = parse_inline_copy_granted_abilities(replacement_sentence);
    if expected.is_empty() {
        return false;
    }

    let mut changed = false;
    for effect in effects {
        let EffectAst::SelfReplacement {
            if_true, if_false, ..
        } = effect
        else {
            continue;
        };
        if !if_true
            .iter()
            .any(|effect| copy_has_grants(effect, &expected))
        {
            continue;
        }
        clear_matching_copy_grants(if_false, &expected);
        remove_duplicate_token_set_grants(if_true, &expected);
        changed = true;
    }
    changed
}

/// Attach a separately authored pronoun sentence whose ability list mixes a
/// keyword, a quoted rule, and a trailing activation. The caller proves that
/// this sentence immediately follows one token creation.
pub fn attach_mixed_pronoun_token_rules_to_last_create(
    effects: &mut [EffectAst],
    tokens: &[OwnedLexToken],
) -> bool {
    if mixed_pronoun_token_rule_list(tokens).is_none() {
        return false;
    }
    fn mark_combined_separate_sentence(effect: &mut EffectAst) -> bool {
        if let EffectAst::SubjectVerb(subject_verb) = effect
            && let SubjectVerbActionAst::Tokens(TokenActionAst::CreateTokenWithMods {
                ability_presentation,
                ..
            }) = &mut subject_verb.action
        {
            *ability_presentation =
                Some(ironsmith_core::TokenAbilityPresentation::SeparateSentenceCombined);
            return true;
        }

        let mut found = false;
        crate::model::visit::for_each_nested_effects_mut(effect, true, |nested| {
            for nested_effect in nested.iter_mut().rev() {
                if !found {
                    found = mark_combined_separate_sentence(nested_effect);
                }
            }
        });
        found
    }

    for effect in effects.iter_mut().rev() {
        if attach_inline_token_granted_abilities_to_effect(effect, tokens) {
            return mark_combined_separate_sentence(effect);
        }
    }
    false
}

/// Recover the authored casing of a copy-exception name ("Mishra's Warform")
/// from the clause tokens, given its lowercase parser words.
fn copy_exception_name_surface(tokens: &[OwnedLexToken], name_words: &[String]) -> Option<String> {
    // The modifier reader consumes lexical words. The grammar's word view
    // expands possessives, so it cannot locate names such as "Mishra's Warform"
    // by the lexical word count. Keep the exact source-token boundaries.
    let words: Vec<_> = tokens.iter().enumerate()
        .filter_map(|(index, token)| token.as_word().map(|word| (index, word)))
        .collect();
    let start = (0..words.len().checked_sub(name_words.len())? + 1)
        .rev()
        .find(|&start| {
            words[start..start + name_words.len()]
                .iter()
                .zip(name_words)
                .all(|((_, word), expected)| *word == expected.as_str())
        })?;
    let first = words.get(start)?.0;
    let end = words.get(start + name_words.len() - 1)?.0 + 1;
    let surface = crate::lexer::render_literal_token_slice(&tokens[first..end])
        .trim()
        .to_string();
    (!surface.is_empty()).then_some(surface)
}

/// "Create your choice of a Clue token, a Food token, or a Treasure token" —
/// exactly one of the listed tokens is created, so lower one create mode per
/// option instead of splitting into sequential creates.
fn parse_create_choice_of_options(
    tokens: &[OwnedLexToken],
) -> Result<Option<EffectAst>, CardTextError> {
    let words = token_word_refs(tokens);
    if words.get(..3) != Some(&["your", "choice", "of"][..]) {
        return Ok(None);
    }
    let mut consumed = 0usize;
    let mut seen_words = 0usize;
    for (idx, token) in tokens.iter().enumerate() {
        if token.as_word().is_some() {
            seen_words += 1;
        }
        if seen_words == 3 {
            consumed = idx + 1;
            break;
        }
    }
    let rest = &tokens[consumed..];
    let mut segments: Vec<Vec<OwnedLexToken>> = vec![Vec::new()];
    for token in rest {
        if token.kind == TokenKind::Comma || token.is_word("or") {
            if !segments.last().is_some_and(Vec::is_empty) {
                segments.push(Vec::new());
            }
            continue;
        }
        segments
            .last_mut()
            .expect("segment list is never empty")
            .push(token.clone());
    }
    segments.retain(|segment| !segment.is_empty());
    if segments.len() < 2 {
        return Ok(None);
    }
    let mut options = Vec::new();
    for segment in &segments {
        let display = format!("Create {}", render_token_slice(segment));
        let effect = parse_create(segment, None)?;
        options.push((display, Box::new(effect)));
    }
    // "your choice of": the option list's head.
    crate::word_claims::claim_tokens(&tokens[..consumed]);
    Ok(Some(EffectAst::subject_verb(
        SubjectVerbRoleAst::Actor,
        PlayerAst::Implicit,
        SubjectVerbActionAst::Tokens(TokenActionAst::CreateTokenChoice { options }),
    )))
}

/// "Create a 2/2 green Wolf creature token with two +1/+1 counters on it"
/// (and "... tokens with a +1/+1 counter on each of them"): the counters are
/// part of the token's entry event (CR 122.6). Split the trailing counter
/// descriptor off the creation clause so the token description never
/// silently absorbs it; lowering folds the inline-entry put into the
/// creation instruction.
fn split_token_entry_counters(
    tokens: &[OwnedLexToken],
) -> Option<(Vec<OwnedLexToken>, crate::object::CounterType, Value)> {
    let trimmed = crate::util::trim_edge_punctuation_tokens(tokens);
    // Quoted token rules may themselves mention counters; leave them whole.
    if trimmed.iter().any(|token| token.kind == TokenKind::Quote) {
        return None;
    }
    let with_idx = trimmed.iter().rposition(|token| token.matches_word("with"))?;
    let mut prefix = &trimmed[..with_idx];
    if !prefix.iter().any(|token| token.matches_any_word(&["token", "tokens"])) {
        return None;
    }
    let tail = &trimmed[with_idx + 1..];
    if tail.is_empty() || tail.iter().any(|token| token.as_word().is_none()) {
        return None;
    }
    let (amount, used) = parse_value(tail)?;
    let rest = token_word_refs(&tail[used..]);
    let counter_word = match rest.as_slice() {
        [counter, "counter" | "counters", "on", "it" | "them"]
        | [counter, "counter" | "counters", "on", "each", "of", "them"] => *counter,
        _ => return None,
    };
    let counter_type =
        crate::grammar::filters::parse_counter_type_words(&[counter_word, "counter"])?;
    while prefix
        .last()
        .is_some_and(|token| token.is_comma() || token.is_word("and"))
    {
        prefix = &prefix[..prefix.len() - 1];
    }
    if prefix.is_empty() {
        return None;
    }
    Some((
        prefix.to_vec(),
        counter_type,
        amount.with_surface_hint(ValueSurfaceHint::InlineBattlefieldEntryCounter),
    ))
}

fn with_token_entry_counter(
    create: EffectAst,
    counter_type: crate::object::CounterType,
    amount: Value,
    tokens: &[OwnedLexToken],
) -> EffectAst {
    let put = EffectAst::subject_verb_put_counters(
        counter_type,
        amount,
        TargetAst::Tagged(crate::tag::CompilerReferenceTag::It.bind(), span_from_tokens(tokens)),
        None,
        false,
    );
    EffectAst::Sequence {
        effects: vec![create, put],
    }
}

/// "Create a token that's a copy of target creature you control, except it
/// enters with an additional +1/+1 counter on it" (Littjara Mirrorlake): the
/// copy exception is an entry counter (CR 122.6, 707.9), folded into the
/// creation instruction like an inline `with ... counter on it`.
fn split_token_copy_entry_counter_exception(
    tokens: &[OwnedLexToken],
) -> Option<(Vec<OwnedLexToken>, crate::object::CounterType, Value)> {
    let trimmed = crate::util::trim_edge_punctuation_tokens(tokens);
    if trimmed.iter().any(|token| token.kind == TokenKind::Quote) {
        return None;
    }
    let except_idx = trimmed.iter().rposition(|token| token.matches_word("except"))?;
    let mut prefix = &trimmed[..except_idx];
    if !token_word_refs(prefix).contains(&"copy") {
        return None;
    }
    let tail = &trimmed[except_idx + 1..];
    if tail.iter().any(|token| token.as_word().is_none()) {
        return None;
    }
    let words = token_word_refs(tail);
    let rest = words.strip_prefix(&["it", "enters", "with"][..])?;
    let (amount, rest) = match rest {
        ["an" | "a", "additional", rest @ ..] => (Value::Fixed(1), rest),
        [count, "additional", rest @ ..] => {
            (Value::Fixed(crate::util::parse_number_word_u32(count)? as i32), rest)
        }
        _ => return None,
    };
    let counter_word = match rest {
        [counter, "counter" | "counters", "on", "it"] => *counter,
        _ => return None,
    };
    let counter_type =
        crate::grammar::filters::parse_counter_type_words(&[counter_word, "counter"])?;
    while prefix.last().is_some_and(|token| token.is_comma()) {
        prefix = &prefix[..prefix.len() - 1];
    }
    if prefix.is_empty() {
        return None;
    }
    // `additional` marks the copy-exception surface of the entry counter.
    Some((
        prefix.to_vec(),
        counter_type,
        amount
            .with_surface_hint(ValueSurfaceHint::InlineBattlefieldEntryCounter)
            .with_surface_hint(ValueSurfaceHint::AdditionalCards),
    ))
}

/// "Create a {1}{G}{G} 2/2 Badger creature token ...": an authored mana cost
/// leads the token's description (CR 111.4, 202.1). Returns the instruction
/// without that cost, which the created token's definition then carries.
fn split_token_description_mana_cost(
    tokens: &[OwnedLexToken],
) -> Option<(Vec<OwnedLexToken>, crate::mana::ManaCost)> {
    let mut in_quotes = false;
    let mut start = None;
    let mut end = None;
    let mut reaches_token = false;
    for (index, token) in tokens.iter().enumerate() {
        if token.kind == TokenKind::Quote {
            in_quotes = !in_quotes;
            continue;
        }
        if in_quotes {
            continue;
        }
        if token.is_any_word(&["token", "tokens"]) {
            reaches_token = true;
            break;
        }
        if token.kind == TokenKind::ManaGroup {
            if end.is_some() {
                return None;
            }
            start.get_or_insert(index);
        } else if start.is_some() && end.is_none() {
            end = Some(index);
        }
    }
    let (start, end) = (start?, end?);
    if !reaches_token {
        return None;
    }
    // The cost follows the count ("a", "ten", "X") of the created tokens.
    let count = tokens.get(start.checked_sub(1)?)?.as_word()?;
    if !matches!(count, "a" | "an" | "x") && crate::util::parse_number_word_u32(count).is_none() {
        return None;
    }
    let cost = crate::grammar::values::parse_mana_cost_tokens(&tokens[start..end]).ok()?;
    let mut rest = tokens[..start].to_vec();
    rest.extend_from_slice(&tokens[end..]);
    crate::word_claims::claim_tokens(&tokens[start..end]);
    Some((rest, cost))
}

fn set_created_token_mana_cost(effect: &mut EffectAst, cost: &crate::mana::ManaCost) -> bool {
    if let EffectAst::SubjectVerb(crate::cards::builders::SubjectVerbEffectAst {
        action:
            SubjectVerbActionAst::Tokens(TokenActionAst::CreateTokenWithMods { definition, .. }),
        ..
    }) = effect
    {
        return match definition {
            crate::model::token_definition::TokenDefinitionSpec::Creature(shape) => {
                shape.mana_cost = Some(cost.clone());
                true
            }
            crate::model::token_definition::TokenDefinitionSpec::Artifact(shape) => {
                shape.mana_cost = Some(cost.clone());
                true
            }
            _ => false,
        };
    }
    let mut attached = false;
    super::super::effect_ast_traversal::for_each_nested_effects_mut(effect, false, |nested| {
        if attached {
            return;
        }
        for nested_effect in nested.iter_mut().rev() {
            if set_created_token_mana_cost(nested_effect, cost) {
                attached = true;
                break;
            }
        }
    });
    attached
}

fn with_created_token_mana_cost(
    mut create: EffectAst,
    cost: &crate::mana::ManaCost,
) -> Result<EffectAst, CardTextError> {
    if set_created_token_mana_cost(&mut create, cost) {
        Ok(create)
    } else {
        Err(CardTextError::ParseError(
            "token description mana cost has no artifact or creature token to define".to_string(),
        ))
    }
}

pub fn lower_complete_simple_create_shape(
    tokens: &[OwnedLexToken],
) -> Result<EffectAst, CardTextError> {
    if let Some((rest, cost)) = split_token_description_mana_cost(tokens) {
        return with_created_token_mana_cost(lower_complete_simple_create_shape(&rest)?, &cost);
    }
    if let Some((prefix, counter_type, amount)) = split_token_copy_entry_counter_exception(tokens) {
        let create = lower_complete_simple_create_shape(&prefix)?;
        // Claim the validated entry-counter frame only after its complete
        // underlying creation has also been accepted.
        crate::word_claims::claim_tokens(&tokens[prefix.len()..]);
        return Ok(with_token_entry_counter(create, counter_type, amount, tokens));
    }
    if let Some((prefix, counter_type, amount)) = split_token_entry_counters(tokens) {
        let create = lower_complete_simple_create_shape(&prefix)?;
        // Claim the validated entry-counter frame only after its complete
        // underlying creation has also been accepted.
        crate::word_claims::claim_tokens(&tokens[prefix.len()..]);
        return Ok(with_token_entry_counter(create, counter_type, amount, tokens));
    }
    let head = creation_grammar::parse_create_head_tokens(tokens).ok_or_else(|| {
        CardTextError::ParseError(
            "complete simple create shape is missing a token head".to_string(),
        )
    })?;
    let tail_tokens = crate::util::trim_edge_punctuation(head.tail_tokens);
    let attached_to = if tail_tokens.is_empty() {
        None
    } else if let Some(attached) = creation_grammar::parse_attachment_clause_tokens(&tail_tokens)
        && crate::util::trim_edge_punctuation(attached.prefix_tokens).is_empty()
    {
        crate::word_claims::claim_tokens(attached.marker_tokens);
        Some(parse_target_phrase(attached.target_tokens)?)
    } else {
        return Err(CardTextError::ParseError(
            "complete simple create shape has an unsupported trailing modifier".to_string(),
        ));
    };
    let count = creation_grammar::create_count_head_value(&head.count);
    let name = normalize_token_name(&head.name_words);
    let definition =
        token_definition_grammar::parse_token_definition_shape_tokens(head.name_tokens)
            .ok_or_else(|| {
                CardTextError::ParseError(format!(
                    "unsupported token definition '{name}' (tokens: '{}')",
                    crate::lexer::render_token_slice(head.name_tokens)
                ))
            })?;
    Ok(simple_token_creation(name, definition, count, PlayerAst::Implicit, false, attached_to))
}

pub(crate) fn simple_token_creation(
    name: impl Into<String>,
    definition: crate::model::token_definition::TokenDefinitionSpec,
    count: Value,
    player: PlayerAst,
    tapped: bool,
    attached_to: Option<TargetAst>,
) -> EffectAst {
    EffectAst::subject_verb(
        SubjectVerbRoleAst::Actor,
        player,
        SubjectVerbActionAst::Tokens(TokenActionAst::CreateTokenWithMods {
            name: name.into(),
            definition,
            count,
            dynamic_power_toughness: None,
            player,
            actor_surface_explicit: false,
            attached_to,
            tapped,
            attacking: false,
            attack_target_player: None,
            combat_entry: Default::default(),
            exile_at_end_of_combat: false,
            sacrifice_at_end_of_combat: false,
            sacrifice_at_next_end_step: false,
            exile_at_next_end_step: false,
            next_end_step_player: PlayerFilter::Any,
            granted_abilities: Vec::new(),
            ability_presentation: None,
        }),
    )
}

#[path = "creation_handlers/create_clause_readings.rs"]
mod create_clause_readings;

/// Claim the copy head of a token copy ("[a token] that's a copy of", "[two]
/// tokens that are copies of"): the
/// words that make the created token a copy of the source that follows.
fn claim_token_copy_head(tail_tokens: &[OwnedLexToken]) {
    let Some(of) = tail_tokens.iter().position(|token| token.as_word() == Some("of")) else {
        return;
    };
    let head_word = |token: &OwnedLexToken| {
        matches!(
            token.as_word(),
            Some(
                "that's" | "thats" | "that" | "is" | "are" | "a" | "an" | "copy" | "copies"
                    | "token" | "tokens"
            )
        )
    };
    let start = tail_tokens[..of]
        .iter()
        .rposition(|token| !head_word(token))
        .map_or(0, |index| index + 1);
    let head = &tail_tokens[start..=of];
    if head.iter().any(|token| matches!(token.as_word(), Some("copy" | "copies"))) {
        crate::word_claims::claim_tokens(head);
    }
}

pub fn parse_create(
    tokens: &[OwnedLexToken],
    subject: Option<SubjectAst>,
 ) -> Result<EffectAst, CardTextError> {
    if subject.is_none() && tokens.iter().any(|token|token.matches_word("real")) {
        let mut complete=Vec::new();
        if !tokens.first().is_some_and(|token|token.is_word("create")){complete.extend(crate::lexer::lex_line("Create",0)?);}
        complete.extend_from_slice(tokens);
        if let Some(effect)=super::dispatch_entry::real_card_creation::read(&complete)?{return Ok(effect);}
    }
    // A power/toughness prefix on a token copy is a copy exception,
    // not a separate token definition.
    if let Some(index) = tokens.iter().position(|token| token.matches_word("token"))
        && index > 0
        && tokens.get(index + 1).is_some_and(|token| token.is_word("copy"))
        && tokens[index - 1].slice.split_once('/').is_some_and(|(p, t)| p.parse::<i32>().is_ok() && t.parse::<i32>().is_ok())
    {
        let mut rewritten = tokens[..index - 1].to_vec();
        rewritten.extend_from_slice(crate::util::trim_edge_punctuation_tokens(&tokens[index..]));
        // Keep the authored P/T span so the actual copy exception reader
        // has to consume it. The connecting words have no source positions.
        rewritten.extend(crate::lexer::lex_synthetic(", except it's")?);
        rewritten.push(tokens[index - 1].clone());
        return parse_create(&rewritten, subject);
    }
    if let Some((rest, cost)) = split_token_description_mana_cost(tokens) {
        return with_created_token_mana_cost(parse_create(&rest, subject)?, &cost);
    }
    if let Some((prefix, counter_type, amount)) = split_token_copy_entry_counter_exception(tokens) {
        let create = parse_create(&prefix, subject)?;
        // Claim the validated entry-counter frame only after its complete
        // underlying creation has also been accepted.
        crate::word_claims::claim_tokens(&tokens[prefix.len()..]);
        return Ok(with_token_entry_counter(create, counter_type, amount, tokens));
    }
    if let Some((prefix, counter_type, amount)) = split_token_entry_counters(tokens) {
        let create = parse_create(&prefix, subject)?;
        // Claim the validated entry-counter frame only after its complete
        // underlying creation has also been accepted.
        crate::word_claims::claim_tokens(&tokens[prefix.len()..]);
        return Ok(with_token_entry_counter(create, counter_type, amount, tokens));
    }
    if let Some(index) = tokens.iter().position(|token| token.matches_word("if")) {
        let predicate_words = crate::lexer::parser_token_word_refs(&tokens[index + 1..]);
        if predicate_words == ["you", "revealed", "it", "this", "way"] {
            let effect = parse_create(
                crate::util::trim_edge_punctuation_tokens(&tokens[..index]),
                subject,
            )?;
            crate::word_claims::claim_tokens(&tokens[index..]);
            let surface = ironsmith_core::PriorEffectResultSurface::new(
                ironsmith_core::PriorEffectAction::Revealed,
                ObjectFilter::default(),
                ironsmith_core::PriorEffectResultActor::You,
                ironsmith_core::PriorEffectResultQuantifier::One,
            );
            return Ok(EffectAst::Conditionals(ConditionalEffectAst::IfResult {
                predicate: crate::cards::builders::IfResultPredicate::PriorEffectResult(surface),
                effects: vec![effect],
            }));
        }
    }
    // Capture the authored actor before imperative/chain normalization can
    // turn an implicit create action into the same semantic `PlayerAst::You`.
    let actor_surface_explicit = matches!(
        subject,
        Some(SubjectAst::Player(
            PlayerAst::You | PlayerAst::ItsOwner | PlayerAst::ItsController
        ))
    );
    let authored_dynamic_count = if let Some(binding) =
        crate::grammar::effects::dispatch_entry_shapes::parse_where_x_usage_shape_tokens(tokens)
    {
        parse_create_value_binding(crate::util::trim_edge_punctuation_tokens(
            binding.binding_tokens,
        ))?
    } else {
        None
    };
    let tokens = creation_grammar::creation_body_tokens(tokens);
    // "Create ... unless <player> pays ..." is a whole-clause alternative,
    // owned by the unless reading; the token tail must never absorb it.
    if crate::grammar::lexical::LexedClause::new(tokens)
        .find_unquoted_token_word("unless")
        .is_some()
    {
        return Err(CardTextError::ParseError(format!(
            "create clause carries a trailing unless alternative (clause: '{}')",
            token_word_refs(tokens).join(" ")
        )));
    }
    let input = create_clause_readings::CreateClause { tokens, subject };
    match create_clause_readings::read(&input) {
        crate::recognition::ParseOutcome::Match(matched) => return Ok(matched.value.value),
        crate::recognition::ParseOutcome::NoMatch => {}
        crate::recognition::ParseOutcome::Error(diagnostic) => {
            return Err(diagnostic.into_card_text_error());
        }
    }
    let mut player = extract_subject_player(subject).unwrap_or(PlayerAst::Implicit);
    let clause_words = token_word_refs(tokens);
    let head = creation_grammar::parse_create_head_tokens(tokens).ok_or_else(|| {
        CardTextError::ParseError(format!(
            "create clause missing token (clause: '{}')",
            clause_words.join(" ")
        ))
    })?;
    let mut count_value = creation_grammar::create_count_head_value(&head.count);
    if let Some(authored_dynamic_count) = authored_dynamic_count
        && (value_contains_unbound_x(&count_value)
            || matches!(
                authored_dynamic_count.unhinted(),
                Value::StaticAbilitiesAmong { .. }
            ))
    {
        count_value = with_where_x_surface_hints(authored_dynamic_count, tokens);
    }
    if let Some(ability_token_index) = crate::lexer::parser_token_word_positions(tokens)
        .into_iter()
        .find_map(|(index, word)| matches!(word, "ability" | "abilities").then_some(index))
        && let Some(value) = crate::keyword_static::parse_static_abilities_among_scope_value(
            &tokens[ability_token_index..],
        )
    {
        count_value = with_where_x_surface_hints(value, tokens);
    }
    let needs_equal_to_dynamic_count = matches!(
        head.count,
        creation_grammar::CreateCountHead::EqualToDynamic
    );
    let authored_appositive_name = token_definition_grammar::leading_appositive_token_name(tokens);
    let mut definition_tokens = head.name_tokens.to_vec();
    // Keep the authored noun that closes the description. Appositive names
    // are separated from characteristics by `, a ... token`; dropping `token`
    // made name words such as Red Elf look like colors and creature types.
    if let Some(last) = head.name_tokens.last()
        && let Some(marker) = head.body_tokens.iter().find(|token| {
            token.span.start >= last.span.end && token.matches_any_word(&["token", "tokens"])
        })
    {
        definition_tokens.push(marker.clone());
    }
    let mut name_words = head.name_words;
    let mut tail_tokens = head.tail_tokens.to_vec();
    if needs_equal_to_dynamic_count {
        let Some((dynamic_count, equal_token_idx)) =
            parse_create_equal_to_dynamic_count(&tail_tokens)?
        else {
            return Err(CardTextError::ParseError(format!(
                "unsupported dynamic token count in create clause (clause: '{}')",
                clause_words.join(" ")
            )));
        };
        count_value = dynamic_count;
        tail_tokens.truncate(equal_token_idx);
    }
    let mut delayed_create_player = None;
    let initial_tail_words = token_word_refs(&tail_tokens);
    if let Some((clause_start, player)) =
        trailing_create_at_next_end_step_clause(&initial_tail_words)
    {
        delayed_create_player = Some(player);
        if let Some(cut_idx) =
            creation_grammar::CreationTokens::new(&tail_tokens).boundary(clause_start)
        {
            tail_tokens.truncate(cut_idx);
        }
    }
    let mut attached_to_target: Option<TargetAst> = None;
    // Copy-source selectors and where-value expressions own their nested
    // attachment predicates. They are not residual token-entry modifiers.
    // An anaphoric copy source ("a copy of that Aura attached to that
    // creature", "a copy of it attached to ...") selects nothing by its
    // attachment: the clause is the created copy's entry destination.
    let anaphoric_copy_attachment = creation_grammar::parse_attachment_clause_tokens(&tail_tokens)
        .is_some_and(|attached| {
            let words = token_word_refs(attached.prefix_tokens);
            words.iter().rposition(|word| *word == "of").is_some_and(|of| {
                matches!(&words[of + 1..], ["it"] | ["them"] | ["that", _] | ["those", _] | ["each", "of", "them"])
            })
        });
    // A copy source is "a copy of ..."; an "of" inside an unquoted token
    // name ("named Oath of Secrets attached to that creature") is not one.
    let copy_source_owns_tail = !anaphoric_copy_attachment
        && token_word_refs(&tail_tokens).iter().any(|word| matches!(*word, "copy" | "copies"))
        && creation_grammar::parse_copy_source_clause_tokens(&tail_tokens).is_some();
    let value_binding_owns_tail = crate::grammar::effects::dispatch_entry_shapes::parse_where_x_usage_shape_tokens(&tail_tokens).is_some();
    if !copy_source_owns_tail && !value_binding_owns_tail
        && let Some(attached) = creation_grammar::parse_attachment_clause_tokens(&tail_tokens) {
        crate::word_claims::claim_tokens(attached.marker_tokens);
        attached_to_target = Some(match parse_target_phrase(attached.target_tokens) {
            Ok(target) => {
                // Contextual source names have already become `this ...`.
                // A remaining proper name names the created permanent, not
                // the source of this creation instruction.
                if matches!(&target, TargetAst::Object(filter, ..)
                    if filter.source && matches!(filter.source_surface,
                        Some(crate::target::SourceReferenceSurface::FullName(_)
                            | crate::target::SourceReferenceSurface::ShortName(_))))
                {
                    named_permanent_reference_target(attached.target_tokens).unwrap_or(target)
                } else {
                    target
                }
            }
            Err(err) => named_permanent_reference_target(attached.target_tokens).ok_or(err)?,
        });
        tail_tokens = attached.prefix_tokens.to_vec();
    }
    // CR 509.4: "... token that's blocking that creature" (Brimaz) names the
    // attacker the token enters blocking.
    let mut blocking_target: Option<TargetAst> = None;
    if let Some(blocking_idx) = tail_tokens
        .iter()
        .rposition(|token| token.matches_word("blocking"))
        && blocking_idx + 1 < tail_tokens.len()
    {
        let modifier_start = if blocking_idx >= 1
            && tail_tokens[blocking_idx - 1].is_any_word(&["that's", "thats", "that’s"])
        {
            Some(blocking_idx - 1)
        } else if blocking_idx >= 2
            && tail_tokens[blocking_idx - 2].is_word("that")
            && tail_tokens[blocking_idx - 1].is_any_word(&["is", "are"])
        {
            Some(blocking_idx - 2)
        } else {
            None
        };
        let target_tokens = crate::util::trim_edge_punctuation(&tail_tokens[blocking_idx + 1..]);
        if let Some(modifier_start) = modifier_start
            && !target_tokens.is_empty()
            && let Ok(target) = parse_target_phrase(&target_tokens)
        {
            blocking_target = Some(target);
            // "blocking", found by the scan above.
            crate::word_claims::claim_tokens(&tail_tokens[blocking_idx..=blocking_idx]);
            tail_tokens.truncate(modifier_start);
            // "a copy of that creature and that's blocking that creature"
            // (Mirror Match): the conjunction joins the two relative clauses.
            while tail_tokens
                .last()
                .is_some_and(|token| token.is_word("and") || token.is_comma())
            {
                tail_tokens.pop();
            }
        }
    }
    let tail_words = token_word_refs(&tail_tokens);
    let tail_surface = creation_grammar::CreationWords::new(&tail_words);
    let for_each_clause = creation_grammar::parse_for_each_clause_tokens(&tail_tokens);
    let for_each_idx = for_each_clause.as_ref().map(|clause| clause.start_word);
    let mut for_each_dynamic_count: Option<Value> = None;
    let mut for_each_object_filter: Option<ObjectFilter> = None;
    let mut for_each_player_condition: Option<(PlayerFilter, PredicateAst)> = None;
    if let Some(for_each_clause) = for_each_clause.as_ref() {
        let filter_tokens = for_each_clause.filter_tokens;
        if filter_tokens.is_empty() {
            return Err(CardTextError::ParseError(format!(
                "missing filter after 'for each' in create clause (clause: '{}')",
                clause_words.join(" ")
            )));
        }
        if let Some(parsed) = parse_create_for_each_player_condition(filter_tokens, &clause_words)?
        {
            for_each_player_condition = Some(parsed);
            if player == PlayerAst::Implicit {
                player = PlayerAst::You;
            }
        } else if let Some(dynamic) =
            creation_grammar::parse_creation_for_each_dynamic_count_tokens(filter_tokens)
                .or_else(|| {
                    // "for each opponent who was dealt damage this turn"
                    // (You've Been Caught Stealing) counts a turn-history set.
                    crate::grammar::shared_util::value_semantics::parse_turn_history_count_value(
                        filter_tokens,
                    )
                })
        {
            for_each_dynamic_count = Some(dynamic.with_surface_hint(ValueSurfaceHint::ForEach));
        } else {
            reject_lossy_for_each_fallback(filter_tokens, &clause_words)?;
            let filter = parse_object_filter(filter_tokens, false)?;
            for_each_object_filter = Some(filter);
        }
    }
    if let Some(where_tokens) = creation_grammar::parse_where_clause_tokens(&tail_tokens)
        && let Some(where_value) = parse_create_value_binding(where_tokens)?
        && (value_contains_unbound_x(&count_value)
            || matches!(where_value.unhinted(), Value::StaticAbilitiesAmong { .. }))
    {
        count_value = with_where_x_surface_hints(where_value, tokens);
    }
    let resolve_create_count = |references_iterated_object: bool| {
        if let Some(dynamic) = for_each_dynamic_count.clone() {
            // "Create two ... tokens for each card ..." (Fertile
            // Imagination): the printed count multiplies the per-item count.
            if let Value::Fixed(per_item) = count_value.unhinted()
                && *per_item > 1
            {
                return Value::Scaled(Box::new(dynamic), *per_item)
                    .with_surface_hint(ValueSurfaceHint::ForEach);
            }
            return dynamic;
        }
        if let Some(filter) = for_each_object_filter.clone() {
            if references_iterated_object {
                return count_value.clone();
            }
            return Value::Count(filter);
        }
        count_value.clone()
    };
    let wrap_for_each_when_needed = |effect: EffectAst, references_iterated_object: bool| {
        if references_iterated_object && let Some(filter) = for_each_object_filter.clone() {
            EffectAst::ForEach(ForEachEffectAst::ForEachObject {
                filter,
                effects: vec![effect],
            })
        } else {
            effect
        }
    };
    let wrap_for_each_player_condition = |effect: EffectAst| {
        if let Some((filter, predicate)) = &for_each_player_condition {
            let effects = vec![EffectAst::Conditionals(ConditionalEffectAst::Conditional {
                predicate: predicate.clone(),
                if_true: vec![effect],
                if_false: Vec::new(),
            })];
            match filter {
                PlayerFilter::Opponent => {
                    EffectAst::ForEach(ForEachEffectAst::ForEachOpponent { effects })
                }
                PlayerFilter::Any => {
                    EffectAst::ForEach(ForEachEffectAst::ForEachPlayer { effects })
                }
                other => EffectAst::ForEach(ForEachEffectAst::ForEachPlayersFiltered {
                    sequential: false,
                    filter: other.clone(),
                    effects,
                }),
            }
        } else {
            effect
        }
    };
    let wrap_delayed_create = |effect: EffectAst| {
        if let Some(player) = delayed_create_player {
            EffectAst::Delayed(DelayedEffectAst::DelayedUntilNextEndStep {
                player,
                effects: vec![effect],
            })
        } else {
            effect
        }
    };
    let mut tapped = false;
    let mut attacking = false;
    let mut modifier_tail_words = tail_words.clone();
    // The `for each` suffix describes the dynamic count, not the token being
    // created.  In particular, `create a Treasure token for each tapped ...`
    // must not make the Treasure enter tapped merely because the counted
    // objects are tapped.
    if let Some(for_each_idx) = for_each_idx {
        modifier_tail_words.truncate(for_each_idx);
    }
    let mut raw_name_override = authored_appositive_name;
    let mut rules_text_range: Option<(usize, usize)> = None;

    // A `for each ...` suffix describes how many tokens to create. Any
    // `named ...` inside that count filter belongs to the counted card/object,
    // not to the token being created.
    let named_token_tokens = for_each_clause
        .as_ref()
        .map(|clause| clause.prefix_tokens)
        .unwrap_or(&tail_tokens);

    if let Some(named) = creation_grammar::parse_named_token_clause_tokens(named_token_tokens) {
        let named_words = token_word_refs(&named_token_tokens[named.name.clone()]);
        if !named_words.is_empty() {
            let authored_name = crate::lexer::render_literal_token_slice(&named_token_tokens[named.name.clone()])
                .trim().trim_matches(|ch| matches!(ch, '"' | '“' | '”'))
                .to_string();
            if named_token_tokens[named.name.clone()]
                .iter()
                .any(|token| token.is_comma() || token.is_quote() || matches!(token.kind, TokenKind::Period))
            {
                raw_name_override = Some(authored_name);
            }
            name_words.push("named");
            name_words.extend(named_words);
            definition_tokens.extend_from_slice(&named_token_tokens[named.clause]);
        }
    }
    name_words.retain(|word| {
        if *word == "tapped" {
            tapped = true;
            crate::word_claims::claim_word(word);
            return false;
        }
        if *word == "attacking" {
            attacking = true;
            crate::word_claims::claim_word(word);
            return false;
        }
        true
    });
    name_words.retain(|word| !matches!(*word, "and" | "or"));
    let name_words_primary_len = name_words.len();
    if name_words.is_empty() {
        if tail_surface.has(CreateWord::Copy) {
            let modifiers = creation_grammar::parse_copy_modifier_tokens(&tail_tokens)?;
            let copy_name = match modifiers.name_words.as_deref() {
                Some(words) => Some(copy_exception_name_surface(&tail_tokens, words).ok_or_else(
                    || {
                        CardTextError::ParseError(
                            "unable to recover the copy exception name".to_string(),
                        )
                    },
                )?),
                None => None,
            };
            let mut granted_abilities: Vec<_> = modifiers.granted_abilities
                .into_iter()
                .map(|ability| {
                    GrantedAbilityAst::StaticAbility(Box::new(StaticAbilityAst::Static(ability)))
                })
                .collect();
            for ability in parse_inline_copy_granted_abilities(&tail_tokens) {
                merge_inline_copy_granted_ability(&mut granted_abilities, ability);
            }
            // "except their power is half that creature's power and their
            // toughness is half that creature's toughness" (Saw in Half),
            // read as one exact exception.
            let half_pt = tail_surface.has(CreateWord::Half)
                && tail_surface.has(CreateWord::Power)
                && tail_surface.has(CreateWord::Toughness)
                && {
                    fn is(token: &OwnedLexToken, words: &[&str]) -> bool {
                        token.as_word().is_some_and(|word| words.contains(&word))
                    }
                    // Current Oracle wording names the copies' base values
                    // ("their base power is half ..."); "base" is optional.
                    const PATTERN: [(&[&str], bool); 17] = [
                        (&["their", "its"], false), (&["base"], true), (&["power"], false),
                        (&["is"], false), (&["half"], false), (&["that"], false),
                        (&["creature's", "creatures"], false), (&["power"], false),
                        (&["and"], false), (&["their", "its"], false), (&["base"], true),
                        (&["toughness"], false), (&["is"], false), (&["half"], false),
                        (&["that"], false), (&["creature's", "creatures"], false),
                        (&["toughness"], false),
                    ];
                    let word_tokens: Vec<&OwnedLexToken> =
                        tail_tokens.iter().filter(|token| token.as_word().is_some()).collect();
                    let match_at = |start: usize| -> Option<usize> {
                        let mut index = start;
                        for (words, optional) in PATTERN {
                            match word_tokens.get(index) {
                                Some(token) if is(token, words) => index += 1,
                                _ if optional => {}
                                _ => return None,
                            }
                        }
                        Some(index)
                    };
                    let exception = (0..word_tokens.len())
                        .find_map(|start| match_at(start).map(|end| &word_tokens[start..end]));
                    if let Some(window) = exception {
                        for token in window {
                            crate::word_claims::claim_tokens(std::slice::from_ref(*token));
                        }
                    }
                    exception.is_some()
                };
            let has_haste = tail_surface.has_phrase(CreatePhrase::HasteGrant)
                || tail_surface.has(CreateWord::Haste);
            // "..., except it has haste" / "except they have flying": the
            // exception's subject is the copy, and its haste is read into the
            // inline haste grant below.
            // "except the token has ..." (Mythos of Illuna) names the same
            // subject through the created token.
            crate::word_claims::claim_tokens(crate::word_claims::probe_only(|| {
                let except_idx = tail_tokens.iter().position(|token| token.matches_word("except"))?;
                let subject = except_idx + 1;
                let subject_len = match (tail_tokens.get(subject), tail_tokens.get(subject + 1)) {
                    (Some(it), _) if it.is_any_word(&["it", "they"]) => 1,
                    (Some(the), Some(noun))
                        if the.is_word("the")
                            && noun.is_any_word(&["token", "tokens", "copy", "copies"]) =>
                    {
                        2
                    }
                    _ => return None,
                };
                tail_tokens
                    .get(subject + subject_len)
                    .is_some_and(|token| token.is_any_word(&["has", "have"]))
                    .then(|| &tail_tokens[subject..subject + subject_len + 1])
            }).unwrap_or_default());
            if has_haste {
                // Each "haste" of the exception is the inline haste grant.
                for token in tail_tokens.iter() {
                    if crate::word_claims::probe_only(|| token.is_word("haste")) {
                        crate::word_claims::claim_tokens(std::slice::from_ref(token));
                    }
                }
            }
            if has_haste {
                // The dedicated inline haste flag already contributes this
                // copiable ability; the generic quoted-rule reader can also
                // return its adjacent unquoted keyword.
                granted_abilities.retain(|ability| !matches!(ability,
                    GrantedAbilityAst::StaticAbility(ability)
                        if matches!(ability.as_ref(), StaticAbilityAst::Static(ability)
                            if ability.id == Some(crate::static_abilities::StaticAbilityId::Haste))));
            }
            // "... and it has "At end of combat, exile this token."" (Delina,
            // Wild Mage): when no granted-trigger reading claims the quoted
            // rule, it is the copy's end-of-combat exile (otherwise the rule
            // was silently dropped and the token stayed forever).
            let quoted_exile_at_end_of_combat = has_quoted_end_of_combat_exile(&tail_tokens);
            let token_modifier_words = tail_surface
                .location(CreateWord::Token)
                .map(|idx| &tail_words[..idx])
                .unwrap_or_default();
            let copy_modifier_words = tail_surface
                .location(CreateWord::Copy)
                .map(|idx| &tail_words[..idx])
                .unwrap_or_default();
            let token_modifier_surface = creation_grammar::CreationWords::new(token_modifier_words);
            let copy_modifier_surface = creation_grammar::CreationWords::new(copy_modifier_words);
            let mut enters_tapped = tapped
                || token_modifier_surface.has(CreateWord::Tapped)
                || copy_modifier_surface.has(CreateWord::Tapped);
            let mut enters_attacking = attacking
                || token_modifier_surface.has(CreateWord::Attacking)
                || copy_modifier_surface.has(CreateWord::Attacking);
            let mut attack_target_player_or_planeswalker_controlled_by = None;
            let mut attack_target_player_only = false;
            if player == PlayerAst::Implicit {
                player = PlayerAst::You;
            }
            let (mut sacrifice_at_next_end_step, _, sacrifice_player) =
                parse_next_end_step_token_delay_flags(&tail_words);
            // A conditional quoted end-step sacrifice ("At the beginning of
            // the end step, if you don't control a planeswalker, sacrifice
            // this creature." Face Yourself) exists only as the copy's
            // granted triggered ability (CR 603.4); an unconditional delayed
            // sacrifice would drop its intervening-if condition.
            if sacrifice_at_next_end_step
                && double_quoted_rule_bodies(&tail_tokens)
                    .into_iter()
                    .any(|body| token_word_refs(body).contains(&"if"))
            {
                sacrifice_at_next_end_step = false;
            }
            // A quoted exile instruction is an intrinsic copied ability, not
            // a delayed instruction belonging to the creating spell.
            let outside_quotes = tokens_outside_double_quoted_rules(&tail_tokens);
            let (_, exile_at_next_end_step, exile_player) =
                parse_next_end_step_token_delay_flags(&token_word_refs(&outside_quotes));
            let next_end_step_player = if sacrifice_at_next_end_step {
                sacrifice_player
            } else {
                exile_player
            };
            let sacrifice_at_next_end_step_ability_surface = sacrifice_at_next_end_step
                .then(|| quoted_copy_sacrifice_ability_surface(&tail_tokens))
                .flatten();
            let explicit_source = if let Some(source_clause) =
                creation_grammar::parse_copy_source_clause_tokens(&tail_tokens)
            {
                enters_tapped = source_clause.enters_tapped;
                enters_attacking = source_clause.enters_attacking;
                attack_target_player_or_planeswalker_controlled_by = (source_clause
                    .attacks_that_player_or_planeswalker
                    || source_clause.attacks_that_player_only)
                    .then_some(PlayerAst::That);
                attack_target_player_only = source_clause.attacks_that_player_only;
                if !source_clause.source_tokens.is_empty() {
                    if let Some(token_word_idx) =
                        creation_grammar::CreationWords::new(&clause_words)
                            .location(CreateWord::Token)
                    {
                        let token_prefix =
                            creation_grammar::CreationWords::new(&clause_words[..token_word_idx]);
                        enters_tapped |= token_prefix.has(CreateWord::Tapped);
                        enters_attacking |= token_prefix.has(CreateWord::Attacking);
                    }
                    let source = parse_target_phrase(&source_clause.source_tokens)?;
                    claim_token_copy_head(&tail_tokens);
                    // "[two] tokens that are copies of ...": the token noun
                    // closing the count head names what the copy creates.
                    if let Some(first_tail) = head.tail_tokens.first()
                        && let Some(marker) = head.body_tokens.iter().rev().find(|token| {
                            token.span.end <= first_tail.span.start
                                && token.matches_any_word(&["token", "tokens"])
                        })
                    {
                        crate::word_claims::claim_tokens(std::slice::from_ref(marker));
                    }
                    Some(source)
                } else {
                    None
                }
            } else {
                None
            };
            let (source, references_iterated_object, blocking) = match explicit_source {
                Some(target) => {
                    let references_it = target_references_it(&target);
                    (TokenCopySourceAst::Target(target), references_it, blocking_target)
                }
                None => {
                    if copy_name.is_some() || !modifiers.added_supertypes.is_empty() {
                        return Err(CardTextError::ParseError(
                            "unsupported name/supertype exception on an anaphoric token copy".to_string(),
                        ));
                    }
                    let object = ObjectRefAst::Tagged(crate::tag::CompilerReferenceTag::It.bind());
                    (TokenCopySourceAst::Object(object), true, None)
                }
            };
            let create = EffectAst::subject_verb(
                SubjectVerbRoleAst::Actor,
                player,
                SubjectVerbActionAst::Tokens(TokenActionAst::CreateTokenCopy {
                    without_mana_cost: modifiers.without_mana_cost,
                    source,
                    count: resolve_create_count(references_iterated_object),
                    player,
                    enters_tapped,
                    enters_attacking,
                    attack_target_player_or_planeswalker_controlled_by,
                    entry_tapped_attacking_followup: false,
                    attack_target_player_only,
                    half_power_toughness_round_up: half_pt,
                    has_haste,
                    haste_followup_reference_surface: None,
                    exile_at_end_of_combat: quoted_exile_at_end_of_combat,
                    exile_at_end_of_combat_reference_surface: None,
                    loses_soulbond: modifiers.loses_soulbond,
                    removed_ability_designations: modifiers.removed_ability_designations,
                    ability_loss_until: modifiers.ability_loss_until,
                    sacrifice_at_next_end_step,
                    sacrifice_at_next_end_step_reference_surface: None,
                    sacrifice_at_next_end_step_ability_surface,
                    exile_at_next_end_step,
                    exile_at_next_end_step_reference_surface: None,
                    next_end_step_player,
                    set_colors: modifiers.set_colors,
                    added_colors: modifiers.added_colors,
                    set_card_types: modifiers.set_card_types,
                    set_subtypes: modifiers.set_subtypes,
                    preserve_noncreature_subtypes: modifiers.preserve_noncreature_subtypes,
                    added_card_types: modifiers.added_card_types,
                    added_subtypes: modifiers.added_subtypes,
                    removed_supertypes: modifiers.removed_supertypes,
                    set_base_power_toughness: modifiers.set_base_power_toughness,
                    set_base_power_toughness_to_source_totals: modifiers.set_base_power_toughness_to_source_totals,
                    starting_loyalty: modifiers.starting_loyalty,
                    granted_abilities,
                    set_name: copy_name,
                    added_supertypes: modifiers.added_supertypes,
                    blocking,
                    attached_to: attached_to_target,
                }),
            );
            return Ok(wrap_for_each_player_condition(wrap_delayed_create(
                wrap_for_each_when_needed(create, references_iterated_object),
            )));
        }
        return Err(CardTextError::ParseError(
            "create clause missing token name".to_string(),
        ));
    }
    if let Some(with_idx) = tail_surface.location(CreateWord::With) {
        // "an X/X blue Orb creature token with flying, where X is ..."
        // (Phantasmal Sphere): an unquoted where-X binding ends the keyword
        // list; it is bound to the dynamic power/toughness below and is not
        // part of the token's rules text.
        let where_x_idx = tail_surface
            .location(CreateWord::Where)
            .filter(|&where_idx| {
                where_idx > with_idx
                    && tail_words.get(where_idx + 1) == Some(&"x")
                    && double_quoted_rule_bodies(tokens).is_empty()
            });
        let with_tail_end = [for_each_idx, where_x_idx]
            .into_iter()
            .flatten()
            .min()
            .unwrap_or(tail_words.len());
        if with_idx + 1 < with_tail_end {
            let with_words = &tail_words[with_idx + 1..with_tail_end];
            let with_surface = creation_grammar::CreationWords::new(with_words);
            let has_equipment_rules_subject = with_surface.has_phrase(CreatePhrase::EquipmentRules);
            let rules_text_start = with_surface.location(CreateWord::RulesTextStart);
            let mut include_end = rules_text_start.unwrap_or(with_words.len());
            if include_end > 0
                && let Some(named_pos) =
                    creation_grammar::CreationWords::new(&with_words[..include_end])
                        .location(CreateWord::Named)
            {
                include_end = named_pos;
            }
            let preserve_rules_tail = rules_text_start
                .is_some_and(|start| start < with_words.len())
                && creation_grammar::CreationWords::new(&with_words[include_end..])
                    .has(CreateWord::PreserveRulesTail);
            let preserve_rules_tail = preserve_rules_tail || has_equipment_rules_subject;
            let definition_with_words = if preserve_rules_tail || include_end == 0 {
                with_words.len()
            } else {
                include_end
            };
            if !preserve_rules_tail
                && let Some(with_tokens) = creation_grammar::CreationTokens::new(&tail_tokens)
                    .word_range_closing_quotes(with_idx..with_idx + 1 + definition_with_words)
            {
                definition_tokens.extend_from_slice(with_tokens);
            }
            if preserve_rules_tail {
                let start = with_idx + 1 + include_end;
                if start < with_tail_end {
                    rules_text_range = Some((start, with_tail_end));
                }
                let token_surface = creation_grammar::CreationTokens::new(&tail_tokens);
                let raw_tail_start = token_surface
                    .boundary(with_idx)
                    .unwrap_or(with_idx.min(tail_tokens.len()));
                let raw_tail_end = if let Some(for_each_idx) = for_each_idx {
                    token_surface
                        .boundary(for_each_idx)
                        .unwrap_or(tail_tokens.len())
                } else {
                    tail_tokens.len()
                };
                definition_tokens.extend_from_slice(&tail_tokens[raw_tail_start..raw_tail_end]);
                // Keep rules in the blueprint without treating their text
                // as an explicit token name. Only an authored name overrides
                // the name derived from the token's subtypes.
            }
            if include_end > 0 {
                name_words.extend(with_words[..include_end].iter().copied());
                if preserve_rules_tail {
                    // Keep quoted token rules text tails so token lowering can
                    // reconstruct granted abilities instead of dropping them.
                    name_words.extend(with_words[include_end..].iter().copied());
                }
            } else {
                // Preserve quoted token rules text so token compilation can
                // attach the ability to the created token definition.
                name_words.extend(with_words.iter().copied());
            }
        }
    }
    // Preserve a quoted dynamic value provisionally. Once the token's quoted
    // abilities have been parsed below, this remains only as a compatibility
    // fallback for external references that cannot yet become an intrinsic
    // token CDA.
    let mut dynamic_power_toughness =
        parse_unquoted_token_dynamic_power_toughness(&definition_tokens)
            .or_else(|| parse_unquoted_token_dynamic_power_toughness(tokens))
            .or_else(|| parse_quoted_token_dynamic_power_toughness(tokens));
    let primary_definition_is_construct = crate::word_primitives::sequence_occurs(
        &name_words[..name_words_primary_len],
        &["construct"],
    );
    if let Some((pt_idx, pt)) = creation_grammar::first_pt_word(&name_words)
        && pt_idx < name_words_primary_len
    {
        let component_value = |component| match component {
            creation_grammar::PtComponent::Fixed(value) => Some(Value::Fixed(value)),
            creation_grammar::PtComponent::X => Some(Value::X),
            creation_grammar::PtComponent::Star => None,
        };
        let contains_x = matches!(pt.power, creation_grammar::PtComponent::X)
            || matches!(pt.toughness, creation_grammar::PtComponent::X);
        if contains_x
            && let (Some(power), Some(toughness)) =
                (component_value(pt.power), component_value(pt.toughness))
        {
            dynamic_power_toughness = Some((power, toughness));
            if primary_definition_is_construct
                && !replace_dynamic_construct_pt_definition_placeholder(&mut definition_tokens)
            {
                return Err(CardTextError::InvariantViolation(
                    "dynamic Construct power/toughness was absent from its definition tokens"
                        .to_string(),
                ));
            }
            name_words[pt_idx] = "0/0";
        }
        let prefix_words = &name_words[..pt_idx];
        let prefix_surface = creation_grammar::CreationWords::new(prefix_words);
        let keep_prefix = prefix_surface.has_phrase(CreatePhrase::NotLegendary)
            || prefix_surface.has(CreateWord::Legendary)
            || prefix_words
                .first()
                .is_some_and(|word| is_probable_token_name_word(word));
        if !keep_prefix {
            name_words = name_words[pt_idx..].to_vec();
            if let Some(first_pt_token) =
                token_definition_grammar::first_token_definition_pt_token(&definition_tokens)
            {
                definition_tokens.drain(..first_pt_token);
            }
        }
    }
    let has_raw_name_override = raw_name_override.is_some();
    let name = raw_name_override.unwrap_or_else(|| normalize_token_name(&name_words));
    let mut definition =
        token_definition_grammar::parse_token_definition_shape_tokens(&definition_tokens)
            .or_else(|| {
                parse_prior_created_token_reference_words(&name_words)
                    .map(|_| crate::model::token_definition::TokenDefinitionSpec::PrototypeReference(
                        crate::model::token_definition::TokenPrototypeReference::PreviousDefinition,
                    ))
            })
            .ok_or_else(|| {
                CardTextError::ParseError(format!(
                    "unsupported token definition '{name}' (tokens: '{}')",
                    crate::lexer::render_token_slice(&definition_tokens)
                ))
            })?;
    // "... land token named Everywhere that is every basic land type"
    // (Overlord of the Hauntwoods): the relative clause sets the land's
    // subtypes; it is never dropped from another kind of token.
    if crate::word_primitives::sequence_occurs(&tail_words, &["every", "basic", "land", "type"]) {
        let crate::model::token_definition::TokenDefinitionSpec::Land(land) = &mut definition
        else {
            return Err(CardTextError::ParseError(format!(
                "unsupported basic-land-type token clause (clause: '{}')",
                clause_words.join(" ")
            )));
        };
        // "that is every basic land type": the relative clause read here.
        for phrase in [
            &["that", "is", "every", "basic", "land", "type"][..],
            &["that's", "every", "basic", "land", "type"],
            &["thats", "every", "basic", "land", "type"],
        ] {
            if let Some(clause) = tail_tokens.windows(phrase.len()).find(|window| {
                window.iter().map(OwnedLexToken::parser_text).eq(phrase.iter().copied())
            }) {
                crate::word_claims::claim_tokens(clause);
                break;
            }
        }
        land.subtypes = vec![
            crate::types::Subtype::Plains,
            crate::types::Subtype::Island,
            crate::types::Subtype::Swamp,
            crate::types::Subtype::Mountain,
            crate::types::Subtype::Forest,
        ];
    }
    if has_raw_name_override {
        if let crate::model::token_definition::TokenDefinitionSpec::Builtin(template) = &definition {
            definition = crate::model::token_definition::TokenDefinitionSpec::ModifiedBuiltin(
                crate::model::token_definition::ModifiedBuiltinTokenShape::new(*template));
        }
        match &mut definition {
            crate::model::token_definition::TokenDefinitionSpec::ModifiedBuiltin(shape) => shape.name = Some(name.clone()),
            crate::model::token_definition::TokenDefinitionSpec::Vehicle(shape) => {
                shape.name = name.clone();
                if let Some(roles) = &mut shape.text_roles { roles.name = ironsmith_core::TokenNameTextRole::Explicit; }
            }
            crate::model::token_definition::TokenDefinitionSpec::Artifact(shape) => {
                shape.name = name.clone();
                if let Some(roles) = &mut shape.text_roles { roles.name = ironsmith_core::TokenNameTextRole::Explicit; }
            }
            crate::model::token_definition::TokenDefinitionSpec::Creature(shape) => {
                shape.name = name.clone();
                if let Some(roles) = &mut shape.text_roles { roles.name = ironsmith_core::TokenNameTextRole::Explicit; }
            }
            crate::model::token_definition::TokenDefinitionSpec::Enchantment(shape) => {
                shape.name = name.clone();
                if let Some(roles) = &mut shape.text_roles { roles.name = ironsmith_core::TokenNameTextRole::Explicit; }
            }
            _ => {}
        }
    }
    // "a 3/3 Kavu creature token with trample that's all colors" (Jared
    // Carthalion): the color suffix trails the keyword list.
    let trailing_all_colors_suffix = {
        let words = crate::lexer::token_word_refs(&tail_tokens);
        let suffix_words = match words.as_slice() {
            [.., "that's" | "thats", "all", "colors"] => Some(3),
            [.., "that", "is" | "are", "all", "colors"] => Some(4),
            _ => None,
        };
        // The keyword list before the suffix may hold commas ("with
        // flying, vigilance, ..., and haste that's all colors", Mechtitan
        // Core); only the suffix tokens themselves must be plain words.
        suffix_words
            .filter(|len| {
                words.len() > *len
                    && tail_tokens.len() >= *len
                    && crate::lexer::token_word_refs(&tail_tokens[tail_tokens.len() - len..])
                        == words[words.len() - len..]
            })
            .map(|len| tail_tokens[tail_tokens.len() - len..].to_vec())
    };
    if let Some((postnominal_colors, color_role)) =
        token_definition_grammar::parse_postnominal_token_color_words_tokens(&tail_tokens)
            .or_else(|| {
                trailing_all_colors_suffix.as_deref().and_then(
                    token_definition_grammar::parse_postnominal_token_color_words_tokens,
                )
            })
    {
        if let crate::model::token_definition::TokenDefinitionSpec::Builtin(template) = &definition {
            definition = crate::model::token_definition::TokenDefinitionSpec::ModifiedBuiltin(
                crate::model::token_definition::ModifiedBuiltinTokenShape::new(*template));
        }
        match &mut definition {
            crate::model::token_definition::TokenDefinitionSpec::ModifiedBuiltin(shape) => {
                if shape.colors.is_none_or(|colors| colors.is_empty()) || shape.color_words == color_role {
                    shape.color_words = color_role;
                } else { shape.color_words = ironsmith_core::TokenWordRole::Unrecorded; }
                shape.colors = Some(shape.colors.unwrap_or_default().union(postnominal_colors));
            }
            crate::model::token_definition::TokenDefinitionSpec::Creature(creature) => {
                if let Some(roles) = &mut creature.text_roles {
                    if creature.colors.is_empty() || roles.colors == color_role { roles.colors = color_role; }
                    else { roles.colors = ironsmith_core::TokenWordRole::Unrecorded; }
                }
                creature.colors = creature.colors.union(postnominal_colors);
            }
            crate::model::token_definition::TokenDefinitionSpec::Artifact(artifact) => {
                if let Some(roles) = &mut artifact.text_roles {
                    if artifact.colors.is_empty() || roles.colors == color_role { roles.colors = color_role; }
                    else { roles.colors = ironsmith_core::TokenWordRole::Unrecorded; }
                }
                artifact.colors = artifact.colors.union(postnominal_colors);
            }
            _ => {}
        }
    }
    if let crate::model::token_definition::TokenDefinitionSpec::Creature(shape) = &mut definition {
        let (use_source_chosen_color, use_source_chosen_creature_type) =
            token_definition_grammar::source_chosen_token_characteristics(&clause_words);
        shape.use_source_chosen_color |= use_source_chosen_color;
        shape.use_source_chosen_creature_type |= use_source_chosen_creature_type;
        // "token of the chosen color and type": the source's choices read here.
        if use_source_chosen_color || use_source_chosen_creature_type {
            const CHOSEN_PHRASES: &[&[&str]] = &[
                &["of", "the", "chosen", "color", "and", "creature", "type"],
                &["of", "that", "color", "and", "creature", "type"],
                &["of", "the", "chosen", "color", "and", "type"],
                &["of", "that", "color", "and", "type"],
                &["of", "the", "chosen", "color"],
                &["of", "that", "color"],
                &["of", "the", "chosen", "type"],
                &["of", "that", "type"],
            ];
            if let Some((at, len)) = CHOSEN_PHRASES.iter().find_map(|phrase| {
                clause_words
                    .windows(phrase.len())
                    .position(|window| window == *phrase)
                    .map(|at| (at, phrase.len()))
            }) {
                crate::word_claims::claim_words(&clause_words[at..at + len]);
            }
        }
    }
    // The token-definition slice is intentionally reconstructed and may omit
    // quoted suffixes that are not needed to identify the token blueprint.
    // Ability payloads must come from the complete create clause so every
    // quoted group remains available and in source order.
    let inline_ability_presentation = (!double_quoted_rule_bodies(tokens).is_empty())
        .then_some(ironsmith_core::TokenAbilityPresentation::InlineWith);
    let mut inline_granted_abilities =
        parse_inline_token_granted_abilities(&mut definition, tokens);
    if let Some(quoted_dynamic) = parse_quoted_token_dynamic_power_toughness(tokens) {
        incorporate_quoted_dynamic_power_toughness(
            &definition,
            &mut inline_granted_abilities,
            &mut dynamic_power_toughness,
            quoted_dynamic,
        );
    } else if dynamic_power_toughness.as_ref().is_some_and(|dynamic| {
        intrinsic_token_ability_represents_dynamic_power_toughness(
            &definition,
            &inline_granted_abilities,
            dynamic,
        )
    }) {
        dynamic_power_toughness = None;
    }
    if dynamic_power_toughness.is_some()
        && let crate::model::token_definition::TokenDefinitionSpec::Vehicle(vehicle) =
            &mut definition
        && vehicle.power_toughness.is_none()
    {
        vehicle.power_toughness = Some((0, 0));
    }

    let grants_unblockable = tail_surface.has_phrase(CreatePhrase::Unblockable);

    if let Some((start, end)) = rules_text_range
        && start < end
        && end <= modifier_tail_words.len()
    {
        modifier_tail_words = modifier_tail_words[..start]
            .iter()
            .chain(modifier_tail_words[end..].iter())
            .copied()
            .collect();
    }

    if let Some(where_tokens) = creation_grammar::parse_where_clause_tokens(&tail_tokens) {
        let where_value = parse_create_value_binding(where_tokens)?.ok_or_else(|| {
            CardTextError::ParseError(format!(
                "unsupported where-x clause in create clause (clause: '{}')",
                clause_words.join(" ")
            ))
        })?;
        let where_value = with_where_x_surface_hints(where_value, tokens);
        if let Some((power, toughness)) = dynamic_power_toughness.as_mut() {
            if value_contains_unbound_x(power) {
                *power = where_value.clone();
            }
            if value_contains_unbound_x(toughness) {
                *toughness = where_value.clone();
            }
        }
        if let Some(where_word_idx) = tail_surface.location(CreateWord::Where) {
            modifier_tail_words.truncate(where_word_idx);
        }
    }

    let modifier_surface = creation_grammar::CreationWords::new(&modifier_tail_words);
    tapped |= modifier_surface.has(CreateWord::Tapped);
    attacking |= modifier_surface.has(CreateWord::Attacking);
    // "token that's tapped and attacking": the relative copula of the entry
    // state read above.
    if tapped || attacking {
        for (index, pair) in modifier_tail_words.windows(2).enumerate() {
            if matches!(pair, ["thats" | "that's" | "that’s", "tapped" | "attacking"]) {
                crate::word_claims::claim_words(&modifier_tail_words[index..=index]);
            }
        }
        // "tokens ... that are tapped and attacking" / "that is attacking".
        for (index, triple) in modifier_tail_words.windows(3).enumerate() {
            if matches!(triple, ["that", "are" | "is", "tapped" | "attacking"]) {
                crate::word_claims::claim_words(&modifier_tail_words[index..index + 2]);
            }
        }
        // The entry states themselves ("tapped", "attacking", joined by
        // "and") are the flags read above.
        for (index, word) in modifier_tail_words.iter().enumerate() {
            let state = matches!(*word, "tapped" | "attacking");
            let joins_states = *word == "and"
                && index > 0
                && matches!(modifier_tail_words[index - 1], "tapped" | "attacking")
                && modifier_tail_words
                    .get(index + 1)
                    .is_some_and(|next| matches!(*next, "tapped" | "attacking"));
            if state || joins_states {
                crate::word_claims::claim_words(&modifier_tail_words[index..=index]);
            }
        }
    }
    // CR 508.4: "attacking that player/opponent" names what the token
    // attacks. "That opponent" is the attacked (defending) player outside a
    // per-opponent iteration (Combat Calligrapher); lowering rebinds it to
    // the iterated opponent inside one.
    let attack_target_player = if !attacking {
        None
    } else if let Some(at) = modifier_surface.phrase_location(CreatePhrase::AttackingThatPlayer) {
        // "attacking that player": the attack target read here.
        crate::word_claims::claim_words(&modifier_tail_words[at + 1..at + 3]);
        Some(PlayerAst::That)
    } else if let Some(at) = modifier_surface.phrase_location(CreatePhrase::AttackingThatOpponent) {
        crate::word_claims::claim_words(&modifier_tail_words[at + 1..at + 3]);
        Some(PlayerAst::Defending)
    } else {
        None
    };
    // Some legacy subject scans can mistake the trailing `that player` for
    // the create actor. It is the attack target; an otherwise implicit create
    // remains controlled by the ability's controller.
    if attack_target_player.is_some() && matches!(player, PlayerAst::That) {
        player = PlayerAst::You;
    }
    // CR 508.1d: "tokens ... that attack that opponent this turn if able"
    // (Furygale Flocking): a this-turn attack requirement on each token.
    let must_attack_player_this_turn = modifier_tail_words
        .iter()
        .enumerate()
        .find_map(|(at, _)| {
            let (player, len) = match &modifier_tail_words[at..] {
                ["that", "attack" | "attacks", "that", "opponent", "this", "turn", "if", "able", ..] =>
                    (PlayerAst::Defending, 8),
                ["that", "attack" | "attacks", "that", "player", "this", "turn", "if", "able", ..] =>
                    (PlayerAst::That, 8),
                ["that", "attack" | "attacks", "you", "this", "turn", "if", "able", ..] =>
                    (PlayerAst::You, 7),
                _ => return None,
            };
            crate::word_claims::claim_words(&modifier_tail_words[at..at + len]);
            Some(player)
        });
    let (sacrifice_at_next_end_step, exile_at_next_end_step, next_end_step_player) =
        parse_next_end_step_token_delay_flags(&modifier_tail_words);
    let mut granted_abilities = inline_granted_abilities;
    // A numbered trigger is a grant, separate from the token's static
    // keyword flags. Use the outer modifier list so nested rules stay local.
    if let ["with", "annihilator", amount] = modifier_tail_words.as_slice()
        && let Some(amount) = crate::util::decimal_count(amount)
    {
        granted_abilities.push(KeywordAction::Annihilator(amount).into());
        crate::word_claims::claim_words(&modifier_tail_words);
    }
    if let Some(decayed) = modifier_surface.location(CreateWord::Decayed) {
        crate::word_claims::claim_words(&modifier_tail_words[decayed..=decayed]);
        granted_abilities.push(KeywordAction::Decayed.into());
    }
    if modifier_surface.has_phrase(CreatePhrase::HasteGrant) {
        granted_abilities.push(KeywordAction::Haste.into());
    }
    if grants_unblockable {
        granted_abilities.push(KeywordAction::Unblockable.into());
    }
    let references_iterated_object = attached_to_target
        .as_ref()
        .is_some_and(target_references_it);
    let create = EffectAst::subject_verb(
        SubjectVerbRoleAst::Actor,
        player,
        SubjectVerbActionAst::Tokens(TokenActionAst::CreateTokenWithMods {
            name,
            definition,
            count: resolve_create_count(references_iterated_object),
            dynamic_power_toughness,
            player,
            actor_surface_explicit,
            attached_to: attached_to_target,
            tapped,
            attacking,
            attack_target_player,
            combat_entry: crate::cards::builders::TokenCombatEntryAst {
                blocking: blocking_target,
                // "attacking that player or a planeswalker they control"
                // (Adeline): the controller picks among that player and
                // their planeswalkers (CR 508.4).
                attack_target_includes_planeswalkers: attack_target_player.is_some()
                    && modifier_surface.phrase_match(CreatePhrase::AttackTarget).is_some_and(
                        |(at, len)| {
                            // "that player or a planeswalker they control".
                            crate::word_claims::claim_words(&modifier_tail_words[at..at + len]);
                            true
                        },
                    ),
                must_attack_player_this_turn,
            },
            exile_at_end_of_combat: false,
            sacrifice_at_end_of_combat: false,
            sacrifice_at_next_end_step,
            exile_at_next_end_step,
            next_end_step_player,
            granted_abilities,
            ability_presentation: inline_ability_presentation,
        }),
    );
    Ok(wrap_for_each_player_condition(wrap_delayed_create(
        wrap_for_each_when_needed(create, references_iterated_object),
    )))
}

/// Parse an authored resolution choice between two complete token-creation
/// instructions, such as "create a Food token or a Treasure token".
///
/// This deliberately requires both sides of the top-level `or` to parse as
/// complete direct token creations. It therefore does not reinterpret
/// disjunctions inside token characteristics, copy sources, or quoted rules
/// text as modal choices.
fn direct_token_creation_alternative_separator(tokens: &[OwnedLexToken]) -> Option<usize> {
    let mut inside_quotes = false;
    let mut separator = None;
    for (idx, token) in tokens.iter().enumerate() {
        if token.kind == TokenKind::Quote {
            inside_quotes = !inside_quotes;
            continue;
        }
        if !inside_quotes
            && token.kind == TokenKind::Word
            && token.parser_text() == "or"
            && separator.replace(idx).is_some()
        {
            return None;
        }
    }

    let separator = separator?;
    let left_tokens = trim_commas(&tokens[..separator]);
    let right_tokens = trim_commas(&tokens[separator + 1..]);
    (!left_tokens.is_empty()
        && !right_tokens.is_empty()
        && [left_tokens.as_slice(), right_tokens.as_slice()]
            .iter()
            .all(|branch| {
                branch.iter().any(|token| {
                    token.kind == TokenKind::Word
                        && matches!(token.parser_text(), "token" | "tokens")
                })
            }))
    .then_some(separator)
}

/// Find an authored conjunction between complete token blueprints.
///
/// Work from right to left so an ability list in the first blueprint (for
/// example, `with flying and vigilance and a 4/4 ... token`) stays attached
/// to that blueprint. A separator is accepted only when both sides contain a
/// complete token head; ordinary keyword conjunctions therefore do not
/// become separate create actions.
fn direct_token_creation_conjunction_separator(tokens: &[OwnedLexToken]) -> Option<(usize, usize)> {
    if token_word_refs(tokens).get(..3) == Some(&["your", "choice", "of"][..]) {
        return None;
    }
    let mut inside_quotes = false;
    for (idx, token) in tokens.iter().enumerate() {
        if token.kind == TokenKind::Quote {
            inside_quotes = !inside_quotes;
            continue;
        }
        if inside_quotes || !(token.kind == TokenKind::Comma || token.is_word("and")) {
            continue;
        }
        let mut next = idx + 1;
        if tokens.get(next).is_some_and(|token| token.is_word("and")) {
            next += 1;
        }
        let left = trim_commas(&tokens[..idx]);
        let right = trim_commas(&tokens[next..]);
        // A new creation operand starts with its own count, article, or
        // creation verb. A color conjunction belongs to the current blueprint.
        let starts_operand = right.first().is_some_and(|token| {
            token.is_any_word(&["a", "an", "x", "that", "twice", "create", "creates"])
        }) || crate::grammar::leaf::parse_leaf_number_prefix_tokens(&right)
            .is_some();
        if starts_operand
            && creation_grammar::parse_create_head_tokens(&left).is_some()
            && creation_grammar::parse_create_head_tokens(&right).is_some()
        {
            return Some((idx, next));
        }
    }
    None
}

fn parse_direct_token_creation_conjunction(
    tokens: &[OwnedLexToken],
    subject: Option<SubjectAst>,
) -> Option<EffectAst> {
    let (separator, next) = direct_token_creation_conjunction_separator(tokens)?;
    let left_tokens = trim_commas(&tokens[..separator]);
    let right_tokens = trim_commas(&tokens[next..]);
    let first = crate::grammar::primitives::probe_shape(parse_create(&left_tokens, subject))?;
    let second = crate::grammar::primitives::probe_shape(parse_create(&right_tokens, subject))?;
    let mut effects = vec![first];
    match second {
        EffectAst::Coordination(program)
            if program.kind == crate::model::CoordinationKindAst::Conjunction =>
        {
            effects.extend(
                program
                    .members
                    .into_iter()
                    .flat_map(|member| member.effects),
            );
        }
        other => effects.push(other),
    }
    let coordination = creation_grammar::coordination::coordination_from_effects(
        crate::model::CoordinationKindAst::Conjunction,
        crate::model::CoordinationOperatorAst::And,
        crate::model::EffectOrderingAst::Unordered,
        effects,
    )?;
    Some(EffectAst::Coordination(coordination))
}

pub(super) fn is_direct_token_creation_alternative_candidate(tokens: &[OwnedLexToken]) -> bool {
    direct_token_creation_alternative_separator(creation_grammar::creation_body_tokens(tokens))
        .is_some()
}

fn parse_direct_token_creation_alternative(
    tokens: &[OwnedLexToken],
    subject: Option<SubjectAst>,
) -> Option<EffectAst> {
    let separator = direct_token_creation_alternative_separator(tokens)?;
    let left_tokens = trim_commas(&tokens[..separator]);
    let right_tokens = trim_commas(&tokens[separator + 1..]);

    let parse_branch = |branch: &[OwnedLexToken]| {
        let parsed = crate::grammar::primitives::probe_shape(parse_create(branch, subject))?;
        matches!(
            &parsed,
            EffectAst::SubjectVerb(subject_verb)
                if matches!(
                    &subject_verb.action,
                    SubjectVerbActionAst::Tokens(TokenActionAst::CreateTokenWithMods { .. })
                )
        )
        .then_some(parsed)
    };
    let first = parse_branch(&left_tokens)?;
    let second = parse_branch(&right_tokens)?;
    // "a Food token or a Treasure token": the "or" that offers the choice.
    crate::word_claims::claim_tokens(&tokens[separator..=separator]);

    Some(EffectAst::ObjectChoices(
        ObjectChoiceEffectAst::ChooseOneOf {
            chooser: crate::target::PlayerFilter::You,
            modes: vec![
                ChooseOneModeAst {
                    description: String::new(),
                    effects: vec![first],
                },
                ChooseOneModeAst {
                    description: String::new(),
                    effects: vec![second],
                },
            ],
        },
    ))
}

fn parse_create_for_each_player_condition(
    tokens: &[OwnedLexToken],
    clause_words: &[&str],
) -> Result<Option<(PlayerFilter, PredicateAst)>, CardTextError> {
    let (filter, who_tokens) = if let Some(rest) =
        grammar::match_word_prefix(tokens, &["opponent", "who"])
            .or_else(|| grammar::match_word_prefix(tokens, &["opponents", "who"]))
    {
        (
            PlayerFilter::Opponent,
            &tokens[tokens.len() - rest.len() - 1..],
        )
    } else if let Some(rest) = grammar::match_word_prefix(tokens, &["player", "who"])
        .or_else(|| grammar::match_word_prefix(tokens, &["players", "who"]))
    {
        (PlayerFilter::Any, &tokens[tokens.len() - rest.len() - 1..])
    } else {
        return Ok(None);
    };

    let Some(predicate) = parse_who_player_predicate_lexed(who_tokens) else {
        // A turn-history player count ("opponent who was dealt damage this
        // turn") is a count, not a per-player predicate; the dynamic-count
        // reading owns it.
        if crate::grammar::shared_util::value_semantics::parse_turn_history_count_value(tokens)
            .is_some()
        {
            return Ok(None);
        }
        return Err(CardTextError::ParseError(format!(
            "unsupported player predicate after create for-each clause (clause: '{}')",
            clause_words.join(" ")
        )));
    };
    Ok(Some((filter, predicate)))
}

pub fn normalize_token_name(words: &[&str]) -> String {
    words.join(" ")
}

fn parse_investigate_for_each_count(tokens: &[OwnedLexToken]) -> Result<Value, CardTextError> {
    creation_grammar::parse_investigate_for_each_count_tokens(tokens)
}

pub fn parse_investigate(
    tokens: &[OwnedLexToken],
    subject: Option<SubjectAst>,
) -> Result<EffectAst, CardTextError> {
    let player = extract_subject_player(subject).unwrap_or(PlayerAst::Implicit);
    if tokens.is_empty() {
        return Ok(EffectAst::subject_verb_investigate(player, Value::Fixed(1)));
    }

    if let Some(filter_tokens) = creation_grammar::parse_for_each_prefix_tokens(tokens) {
        if filter_tokens.is_empty() {
            return Err(CardTextError::ParseError(format!(
                "missing filter after 'for each' in investigate clause (clause: '{}')",
                token_word_refs(tokens).join(" ")
            )));
        }

        let count = parse_investigate_for_each_count(filter_tokens)?;
        // "investigate for each <counted>": the per-count head.
        crate::word_claims::claim_tokens(&tokens[..2.min(tokens.len())]);

        return Ok(EffectAst::subject_verb_investigate(player, count));
    }

    let token_surface = creation_grammar::CreationTokens::new(tokens);
    let repetition_adverb = token_surface.token_is(0, CreateWord::Once)
        || token_surface.token_is(0, CreateWord::Twice);
    if repetition_adverb {
        // "investigate once / twice": the repetition count.
        crate::word_claims::claim_tokens(&tokens[..1]);
    }
    let (mut count, used) = if token_surface.token_is(0, CreateWord::Once) {
        (Value::Fixed(1), 1)
    } else if token_surface.token_is(0, CreateWord::Twice) {
        (Value::Fixed(2), 1)
    } else {
        parse_value(tokens).ok_or_else(|| {
            CardTextError::ParseError(format!(
                "missing investigate count (clause: '{}')",
                token_word_refs(tokens).join(" ")
            ))
        })?
    };

    let trailing = trim_commas(&tokens[used..]);
    let trailing_words = token_word_refs(&trailing);
    if let Some(filter_tokens) = creation_grammar::parse_for_each_prefix_tokens(&trailing) {
        if filter_tokens.is_empty() {
            return Err(CardTextError::ParseError(format!(
                "missing filter after 'for each' in investigate clause (clause: '{}')",
                token_word_refs(tokens).join(" ")
            )));
        }

        let each_count = parse_investigate_for_each_count(filter_tokens)?.into_unhinted();
        crate::word_claims::claim_tokens(&trailing[..2.min(trailing.len())]);
        count = match (count, each_count) {
            (Value::Fixed(1), Value::Count(filter)) => {
                Value::CountScaled(filter, 1).with_surface_hint(ValueSurfaceHint::ForEach)
            }
            (Value::Fixed(1), each_count) => each_count.with_surface_hint(ValueSurfaceHint::ForEach),
            (Value::Fixed(multiplier), Value::Count(filter)) => {
                Value::CountScaled(filter, multiplier).with_surface_hint(ValueSurfaceHint::ForEach)
            }
            (Value::Fixed(multiplier), each_count) => {
                Value::Scaled(Box::new(each_count), multiplier)
                    .with_surface_hint(ValueSurfaceHint::ForEach)
            }
            (multiplier, each_count) => {
                return Err(CardTextError::ParseError(format!(
                    "unsupported scaled investigate for-each clause (count: '{multiplier:?}', each: '{each_count:?}')"
                )));
            }
        };
        return Ok(EffectAst::subject_verb_investigate(player, count));
    }

    if matches!(count, Value::X)
        && creation_grammar::CreationWords::new(&trailing_words).first_is(CreateWord::Time)
        && let Some(where_tokens) = creation_grammar::parse_where_clause_tokens(&trailing)
        && let Some(where_count) = parse_create_value_binding(where_tokens)?
    {
        // "investigate X times, where ...": "times" is the repetition unit.
        crate::word_claims::claim_tokens(&trailing[..1]);
        count = where_count;
        return Ok(EffectAst::subject_verb_investigate(player, count));
    }
    // "investigate an additional time" (Erdwal Illuminator): one more
    // investigation, counted like "investigate once".
    let additional_time = matches!(
        trailing_words.as_slice(),
        ["additional", "time"] | ["additional", "times"]
    );
    let trailing_ok = additional_time || creation_grammar::parse_time_only_words(&trailing_words);
    if !trailing_ok {
        return Err(CardTextError::ParseError(format!(
            "unsupported trailing investigate clause (clause: '{}')",
            token_word_refs(tokens).join(" ")
        )));
    }
    // The repetition count ("twice", "N times", "an additional time") is
    // what this reading builds.
    if repetition_adverb {
        crate::word_claims::claim_tokens(&tokens[..used]);
    }
    crate::word_claims::claim_tokens(&trailing);

    Ok(EffectAst::subject_verb_investigate(player, count))
}

pub fn parse_incubate(
    tokens: &[OwnedLexToken],
    subject: Option<SubjectAst>,
) -> Result<EffectAst, CardTextError> {
    let player = extract_subject_player(subject).unwrap_or(PlayerAst::Implicit);
    let (mut amount, used) = parse_value(tokens).ok_or_else(|| {
        CardTextError::ParseError(format!(
            "missing incubate amount (clause: '{}')",
            token_word_refs(tokens).join(" ")
        ))
    })?;
    let mut count = Value::Fixed(1);

    let mut trailing = trim_commas(&tokens[used..]).to_vec();
    let mut trailing_words = token_word_refs(&trailing);
    // The repetition words ("once", "twice", "N times") are the count this
    // reading builds.
    if creation_grammar::CreationWords::new(&trailing_words).first_is(CreateWord::Once) {
        count = Value::Fixed(1);
        crate::word_claims::claim_tokens(&trailing[..1]);
        trailing = trim_commas(&trailing[1..]).to_vec();
        trailing_words = token_word_refs(&trailing);
    } else if creation_grammar::CreationWords::new(&trailing_words).first_is(CreateWord::Twice) {
        count = Value::Fixed(2);
        crate::word_claims::claim_tokens(&trailing[..1]);
        trailing = trim_commas(&trailing[1..]).to_vec();
        trailing_words = token_word_refs(&trailing);
    } else if let Some((parsed_count, count_used)) = parse_value(&trailing) {
        let count_tail = trim_commas(&trailing[count_used..]).to_vec();
        let count_tail_words = token_word_refs(&count_tail);
        if creation_grammar::CreationWords::new(&count_tail_words).first_is(CreateWord::Time) {
            count = parsed_count;
            crate::word_claims::claim_tokens(&count_tail[..1]);
            trailing = trim_commas(&count_tail[1..]).to_vec();
            trailing_words = token_word_refs(&trailing);
        }
    } else if creation_grammar::CreationWords::new(&trailing_words).first_is(CreateWord::Time) {
        crate::word_claims::claim_tokens(&trailing[..1]);
        trailing = trim_commas(&trailing[1..]).to_vec();
        trailing_words = token_word_refs(&trailing);
    }

    if let Some(where_tokens) = creation_grammar::parse_where_clause_tokens(&trailing) {
        let Some(where_value) = parse_create_value_binding(where_tokens)? else {
            return Err(CardTextError::ParseError(format!(
                "unsupported trailing incubate where clause (clause: '{}')",
                token_word_refs(tokens).join(" ")
            )));
        };
        let where_value = with_where_x_surface_hints(where_value, tokens);
        if value_contains_unbound_x(&amount) {
            amount = where_value;
        } else if value_contains_unbound_x(&count) {
            count = where_value;
        } else {
            return Err(CardTextError::ParseError(format!(
                "incubate where clause did not bind X (clause: '{}')",
                token_word_refs(tokens).join(" ")
            )));
        }
        let where_word_idx = creation_grammar::CreationWords::new(&trailing_words)
            .location(CreateWord::Where)
            .unwrap_or(trailing_words.len());
        let where_token_idx = creation_grammar::CreationTokens::new(&trailing)
            .boundary(where_word_idx)
            .unwrap_or(trailing.len());
        trailing = trim_commas(&trailing[..where_token_idx]).to_vec();
        trailing_words = token_word_refs(&trailing);
    }

    if !trailing_words.is_empty() {
        return Err(CardTextError::ParseError(format!(
            "unsupported trailing incubate clause (clause: '{}')",
            token_word_refs(tokens).join(" ")
        )));
    }

    Ok(EffectAst::subject_verb_incubate(player, amount, count))
}

/// "... attached to Stangg Twin": a bare proper name (a token the ability
/// created and named earlier) names the permanent with that name.
fn named_permanent_reference_target(tokens: &[OwnedLexToken]) -> Option<TargetAst> {
    let words = token_word_refs(tokens);
    if words.is_empty() || words.len() > 4 {
        return None;
    }
    if words.iter().any(|word| {
        matches!(
            *word,
            "a" | "an"
                | "the"
                | "target"
                | "each"
                | "all"
                | "that"
                | "this"
                | "those"
                | "it"
                | "them"
                | "another"
                | "other"
                | "you"
                | "your"
                | "control"
                | "controls"
                | "creature"
                | "creatures"
                | "permanent"
                | "permanents"
                | "player"
                | "token"
                | "tokens"
                | "and"
                | "or"
        )
    }) {
        return None;
    }
    let name = crate::lexer::render_literal_token_slice(tokens)
        .trim()
        .trim_end_matches(|ch: char| ch == '.' || ch == ',')
        .to_string();
    if name.is_empty() {
        return None;
    }
    let mut filter = ObjectFilter::default().in_zone(crate::Zone::Battlefield);
    filter.name = Some(name);
    // The proper name read whole as the named permanent.
    crate::word_claims::claim_tokens(tokens);
    Some(TargetAst::Object(filter, None, None))
}

#[cfg(test)]
mod tests {
    use super::super::super::lexer::lex_line;
    use super::*;
    use crate::cards::builders::SubjectVerbEffectAst;
    use crate::static_abilities::StaticAbilityId;
    use crate::target::{ChooseSpec, SourceReferenceSurface};
    use ironsmith_core::TurnHistoryCount;

    fn parse_token_count(clause: &str) -> Value {
        let tokens = lex_line(clause, 0).expect("token creation should lex");
        let effect = parse_create(&tokens, None).expect("token creation should parse");
        let EffectAst::SubjectVerb(effect) = effect else {
            panic!("expected a subject-verb token creation");
        };
        let SubjectVerbActionAst::Tokens(TokenActionAst::CreateTokenWithMods { count, .. }) =
            effect.action
        else {
            panic!("expected a token creation with modifiers");
        };
        count
    }

    #[test]
    fn token_grants_and_attack_requirements_retain_their_operands() {
        for (tail, requirement) in [
            ("with annihilator 2", None),
            ("with menace that attacks that opponent this turn if able", Some(PlayerAst::Defending)),
        ] {
            let text = format!("Create a 7/7 colorless Eldrazi creature token {tail}.");
            let tokens = lex_line(&text, 0).unwrap();
            let EffectAst::SubjectVerb(effect) = parse_create(&tokens, None).unwrap() else {
                panic!("expected a creation effect");
            };
            let SubjectVerbActionAst::Tokens(TokenActionAst::CreateTokenWithMods {
                combat_entry, granted_abilities, ..
            }) = effect.action else {
                panic!("expected a token with modifiers");
            };
            assert_eq!(combat_entry.must_attack_player_this_turn, requirement);
            if requirement.is_none() {
                assert!(matches!(granted_abilities.as_slice(),
                    [GrantedAbilityAst::KeywordAction(action)]
                    if matches!(action.as_ref(), KeywordAction::Annihilator(2))));
            }
        }
    }

    #[test]
    fn token_copy_sources_keep_their_choice_and_share_the_pt_exception() {
        for (sentence, targeted) in [
            ("Create a token that's a copy, except it's 3/3.", false),
            ("Create a token that's a copy of target creature, except it's 3/3.", true),
        ] {
            let ast = parse_create(&lex_line(sentence, 0).unwrap(), None).unwrap();
            let mut ctx = crate::model::facts::EffectLoweringContext::new();
            ctx.auto_tag_object_targets = false;
            ctx.last_object_tag = Some("prior_copy".into());
            ctx.token_copy_sources.push(("prior_copy".into(), "original".into()));
            let (effects, choices) = crate::compile_support::compile_effect(&ast, &mut ctx).unwrap();
            let copy = effects[0].as_create_token_copy().unwrap();
            assert_eq!(copy.set_base_power_toughness, Some((3, 3)));
            if targeted {
                assert!(copy.target.is_target());
                assert_eq!(choices.len(), 1);
                assert!(choices[0].is_target());
            } else {
                assert_eq!(copy.target, ChooseSpec::Tagged("original".into()));
                assert!(choices.is_empty());
            }
        }
    }

    #[test]
    fn targeted_token_copy_keeps_pt_type_and_keyword_exception_bundle() {
        let tokens = lex_line(
            "Create two tokens that are copies of target noncreature permanent, except they're 3/3 Dragon creatures in addition to their other types, and they have flying.",
            0,
        )
        .expect("targeted copy-token sentence should lex");
        let effects = crate::effect_sentences::parse_effect_sentence_lexed(&tokens)
            .expect("the complete copy exception should parse through the public effect route");
        let [
            EffectAst::SubjectVerb(SubjectVerbEffectAst {
                action:
                    SubjectVerbActionAst::Tokens(TokenActionAst::CreateTokenCopy {
                        count,
                        source: TokenCopySourceAst::Target(TargetAst::Object(filter, ..)),
                        added_card_types,
                        added_subtypes,
                        set_base_power_toughness,
                        granted_abilities,
                        ..
                    }),
                ..
            }),
        ] = effects.as_slice()
        else {
            panic!("expected one typed targeted copy-token action: {effects:#?}");
        };
        assert_eq!(count, &Value::Fixed(2));
        assert!(filter.excluded_card_types.contains(&CardType::Creature));
        assert_eq!(added_card_types, &[CardType::Creature]);
        assert_eq!(added_subtypes, &[Subtype::Dragon]);
        assert_eq!(set_base_power_toughness, &Some((3, 3)));
        assert_eq!(granted_abilities.len(), 1, "{granted_abilities:#?}");

        let changed = lex_line(
            "Create two tokens that are copies of target noncreature permanent, except they're 3/3 Dragon creatures in addition to their other types.",
            0,
        )
        .expect("changed copy-token sentence should lex");
        let changed = crate::effect_sentences::parse_effect_sentence_lexed(&changed)
            .expect("the no-keyword variant should remain parseable");
        let debug = format!("{changed:#?}");
        assert!(!debug.contains("Flying"), "{debug}");
    }

    #[test]
    fn singular_copy_token_keeps_coordinated_characteristic_exception_atomic() {
        let tokens = lex_line(
            "Create a token that's a copy of that creature, except it's 1/1 and it's a Nightmare in addition to its other types.",
            0,
        )
        .expect("copy-token exception should lex");
        let effects = crate::effect_sentences::parse_effect_sentence_lexed(&tokens)
            .expect("the complete copy-token exception should parse through the public route");
        let [
            EffectAst::SubjectVerb(SubjectVerbEffectAst {
                action:
                    SubjectVerbActionAst::Tokens(TokenActionAst::CreateTokenCopy {
                        source: TokenCopySourceAst::Target(_),
                        set_base_power_toughness,
                        added_subtypes,
                        ..
                    }),
                ..
            }),
        ] = effects.as_slice()
        else {
            panic!("expected one typed copy-token action: {effects:#?}");
        };
        assert_eq!(set_base_power_toughness, &Some((1, 1)));
        assert_eq!(added_subtypes, &[Subtype::Nightmare]);

        let conditional = lex_line(
            "If you do, create a token that's a copy of that creature, except it's 1/1 and it's a Nightmare in addition to its other types.",
            0,
        )
        .expect("conditional copy-token exception should lex");
        let conditional = crate::effect_sentences::parse_effect_sentence_lexed(&conditional)
            .expect("nested consequence routing should retain the complete copy exception");
        assert!(
            format!("{conditional:#?}").contains("CreateTokenCopyFromSource"),
            "conditional route lost the copy-token action: {conditional:#?}"
        );

        let ordinary = lex_line("Create a 1/1 Nightmare creature token and draw a card.", 0)
            .expect("ordinary coordinated creation should lex");
        let ordinary = crate::effect_sentences::parse_effect_sentence_lexed(&ordinary)
            .expect("ordinary coordinated creation should keep its separate draw");
        assert!(
            ordinary.iter().any(|effect| {
                matches!(
                    effect,
                    EffectAst::Coordination(coordination)
                        if coordination.members.len() == 2
                )
            }) || ordinary.len() == 2,
            "non-copy coordination must not be absorbed: {ordinary:#?}"
        );
    }

    #[test]
    fn later_quoted_set_grant_is_not_attached_to_token_blueprint() {
        let create_tokens = lex_line("Each player creates a green Elephant creature token.", 0)
            .expect("token sentence should lex");
        let mut effects = crate::effect_sentences::parse_effect_sentence_lexed(&create_tokens)
            .expect("quantified token sentence should parse");
        assert!(
            matches!(
                effects.as_slice(),
                [EffectAst::ForEach(ForEachEffectAst::ForEachPlayer { effects: nested })]
                    if matches!(
                        nested.as_slice(),
                        [EffectAst::SubjectVerb(crate::cards::builders::SubjectVerbEffectAst {
                            action: SubjectVerbActionAst::Tokens(TokenActionAst::CreateTokenWithMods { .. }),
                            ..
                        })]
                    )
            ),
            "the quantified creator must remain the token controller: {effects:#?}"
        );
        let authored_tokens = lex_line(
            "Each player creates a green Elephant creature token. Those creatures have \"This token's power and toughness are each equal to the number of creature cards in its controller's graveyard.\"",
            0,
        )
        .expect("two-sentence token rule should lex");

        assert!(
            inline_quoted_token_creation_sentence(&authored_tokens).is_none(),
            "a quote in the following sentence is an external set grant"
        );
        assert!(!attach_inline_token_granted_abilities_to_last_create(
            &mut effects,
            &authored_tokens,
        ));
        assert!(
            !format!("{effects:#?}").contains("CharacteristicDefining"),
            "the later set grant must not be duplicated inside the token definition: {effects:#?}"
        );

        let inline_tokens = lex_line(
            "Create a green Elephant creature token with \"This token's power and toughness are each equal to the number of creature cards in its controller's graveyard.\"",
            0,
        )
        .expect("inline token rule should lex");
        assert!(inline_quoted_token_creation_sentence(&inline_tokens).is_some());
    }

    #[test]
    fn direct_token_creation_or_lowers_to_two_complete_choice_modes() {
        let tokens = lex_line("Create a Food token or a Treasure token.", 0)
            .expect("token alternative should lex");
        let parsed = parse_create(&tokens, None).expect("token creation alternative should parse");
        let EffectAst::ObjectChoices(ObjectChoiceEffectAst::ChooseOneOf { modes, .. }) = parsed
        else {
            panic!("expected a typed token-creation choice, got {parsed:#?}");
        };
        assert_eq!(modes.len(), 2);

        let names = modes
            .iter()
            .map(|mode| {
                let [EffectAst::SubjectVerb(effect)] = mode.effects.as_slice() else {
                    panic!("expected one direct create effect per mode: {mode:#?}");
                };
                let SubjectVerbActionAst::Tokens(TokenActionAst::CreateTokenWithMods {
                    name, ..
                }) = &effect.action
                else {
                    panic!("expected a named token creation: {effect:#?}");
                };
                name.as_str()
            })
            .collect::<Vec<_>>();
        assert_eq!(names, ["Food", "Treasure"]);
        assert!(modes.iter().all(|mode| mode.description.is_empty()));
    }

    #[test]
    fn serial_token_blueprints_keep_their_own_stats_and_colors() {
        fn collect(effect: &EffectAst, result: &mut Vec<(i32, i32)>) {
            match effect {
                EffectAst::Coordination(program) => {
                    for member in &program.members {
                        for effect in &member.effects {
                            collect(effect, result);
                        }
                    }
                }
                EffectAst::SubjectVerb(effect) => {
                    let SubjectVerbActionAst::Tokens(TokenActionAst::CreateTokenWithMods {
                        definition,
                        ..
                    }) = &effect.action
                    else {
                        panic!("expected token creation: {effect:#?}");
                    };
                    let crate::model::token_definition::TokenDefinitionSpec::Creature(creature) =
                        definition
                    else {
                        panic!("expected creature blueprint: {definition:#?}");
                    };
                    assert_eq!(creature.colors.count(), 2);
                    result.push(creature.power_toughness);
                }
                _ => panic!("unexpected token program: {effect:#?}"),
            }
        }
        let tokens = lex_line("Create a 2/3 white and blue Bird creature token with flying, a 4/5 black and red Spirit creature token, and a 6/7 green and white Beast creature token.", 0).unwrap();
        let parsed = parse_create(&tokens, None).unwrap();
        let mut stats = Vec::new();
        collect(&parsed, &mut stats);
        assert_eq!(stats, [(2, 3), (4, 5), (6, 7)]);
    }

    #[test]
    fn filter_disjunction_is_not_a_direct_token_creation_alternative() {
        let tokens = lex_line(
            "Create a Treasure token for each tapped Assassin, Pirate, and/or Vehicle you control.",
            0,
        )
        .expect("token creation should lex");
        assert!(!is_direct_token_creation_alternative_candidate(&tokens));
    }

    #[test]
    fn postnominal_token_colors_preserve_compound_subtypes_and_colors() {
        let tokens = lex_line(
            "Create a 1/1 Sand Warrior creature token that is red, green, and white.",
            0,
        )
        .expect("Sand Warrior creation should lex");
        let effect = parse_create(&tokens, None).expect("Sand Warrior creation should parse");
        let EffectAst::SubjectVerb(effect) = effect else {
            panic!("expected a subject-verb token creation");
        };
        let SubjectVerbActionAst::Tokens(TokenActionAst::CreateTokenWithMods {
            definition, ..
        }) = effect.action
        else {
            panic!("expected a token creation with modifiers");
        };
        let crate::model::token_definition::TokenDefinitionSpec::Creature(creature) = definition
        else {
            panic!("expected a creature token definition");
        };

        assert_eq!(creature.subtypes, vec![Subtype::Sand, Subtype::Warrior]);
        assert_eq!(
            creature.colors,
            ColorSet::RED.union(ColorSet::GREEN).union(ColorSet::WHITE)
        );
    }

    #[test]
    fn contracted_postnominal_token_colors_are_typed() {
        let tokens = lex_line(
            "Create an 8/8 Beast creature token that's red, green, and white.",
            0,
        )
        .expect("contracted postnominal color creation should lex");
        let effect = parse_create(&tokens, None).expect("postnominal color creation should parse");
        let EffectAst::SubjectVerb(effect) = effect else {
            panic!("expected a subject-verb token creation");
        };
        let SubjectVerbActionAst::Tokens(TokenActionAst::CreateTokenWithMods {
            definition, ..
        }) = effect.action
        else {
            panic!("expected a token creation with modifiers");
        };
        let crate::model::token_definition::TokenDefinitionSpec::Creature(creature) = definition
        else {
            panic!("expected a creature token definition");
        };

        assert_eq!(
            creature.colors,
            ColorSet::RED.union(ColorSet::GREEN).union(ColorSet::WHITE)
        );
    }

    #[test]
    fn inline_artifact_token_rules_parse_each_quoted_ability() {
        let tokens = lex_line(
            "Create Tamiyo's Notebook, a legendary colorless Book artifact token with \"Spells you cast cost {2} less to cast\" and \"{T}: Draw a card.\"",
            0,
        )
        .expect("Notebook creation should lex");
        let definition = token_definition_grammar::parse_token_definition_shape_text(
            "Tamiyo's Notebook, a legendary colorless Book artifact token",
        )
        .expect("Notebook token definition");
        let parsed = double_quoted_rule_bodies(&tokens)
            .into_iter()
            .map(|body| {
                super::super::parse_granted_abilities_for_token_definition(&definition, body)
            })
            .collect::<Vec<_>>();

        assert_eq!(parsed.len(), 2, "{parsed:#?}");
        assert!(parsed.iter().all(Result::is_ok), "{parsed:#?}");
        assert_eq!(
            parsed
                .iter()
                .filter_map(|result| crate::grammar::primitives::probe_shape(result.as_ref()))
                .map(Vec::len)
                .sum::<usize>(),
            2,
            "{parsed:#?}"
        );

        let ast = parse_create(&tokens, None).expect("create AST");
        let EffectAst::SubjectVerb(effect) = &ast else {
            panic!("expected subject-verb create AST");
        };
        let SubjectVerbActionAst::Tokens(TokenActionAst::CreateTokenWithMods {
            granted_abilities,
            ..
        }) = &effect.action
        else {
            panic!("expected create-token AST");
        };
        assert!(
            matches!(
                granted_abilities.as_slice(),
                [
                    GrantedAbilityAst::StaticAbility(_),
                    GrantedAbilityAst::ParsedObjectAbility { .. },
                ]
            ),
            "{granted_abilities:#?}"
        );

        let (effects, _) = crate::compile_support::compile_effect(
            &ast,
            &mut crate::model::facts::EffectLoweringContext::new(),
        )
        .expect("create AST should lower");
        let create = effects
            .iter()
            .find_map(crate::effect::Effect::as_create_token)
            .expect("lowered create-token effect");
        assert!(
            create
                .token
                .abilities
                .iter()
                .any(|ability| matches!(ability.kind, crate::ability::AbilityKind::Activated(_))),
            "{:#?}",
            create.token.abilities
        );

        let sentence_effects = super::super::parse_effect_sentences_lexed(&tokens)
            .expect("Notebook sentence should parse through production dispatch");
        let (effects, _) = crate::compile_support::compile_effects(
            &sentence_effects,
            &mut crate::model::facts::EffectLoweringContext::new(),
        )
        .expect("production Notebook AST should lower");
        let create = effects
            .iter()
            .find_map(crate::effect::Effect::as_create_token)
            .expect("production create-token effect");
        assert!(
            create
                .token
                .abilities
                .iter()
                .any(|ability| matches!(ability.kind, crate::ability::AbilityKind::Activated(_))),
            "sentence AST: {sentence_effects:#?}\nlowered: {:#?}",
            create.token.abilities
        );
    }

    #[test]
    fn nested_token_keywords_stay_inside_the_quoted_token_rule() {
        let tokens = lex_line(
            "Create a 0/2 red Dragon Egg creature token with defender and \"When this token dies, create a 2/2 red Dragon creature token with flying and '{R}: This token gets +1/+0 until end of turn.'\".",
            0,
        )
        .expect("nested token creation should lex");
        let sentence_effects = super::super::parse_effect_sentences_lexed(&tokens)
            .expect("nested token creation should parse through production dispatch");
        let (effects, _) = crate::compile_support::compile_effects(
            &sentence_effects,
            &mut crate::model::facts::EffectLoweringContext::new(),
        )
        .expect("nested token creation should lower");
        let egg = effects
            .iter()
            .find_map(crate::effect::Effect::as_create_token)
            .expect("outer effect should create the Egg");

        let outer_static_ids = egg
            .token
            .abilities
            .iter()
            .filter_map(|ability| match &ability.kind {
                crate::ability::AbilityKind::Static(static_ability) => Some(static_ability.id()),
                _ => None,
            })
            .collect::<Vec<_>>();
        assert!(
            outer_static_ids.contains(&StaticAbilityId::Defender),
            "the outer Egg should retain defender: {:#?}",
            egg.token.abilities
        );
        assert!(
            !outer_static_ids.contains(&StaticAbilityId::Flying),
            "flying from the quoted nested Dragon must not attach to the outer Egg: {:#?}",
            egg.token.abilities
        );

        let dies_trigger = egg
            .token
            .abilities
            .iter()
            .find_map(|ability| match &ability.kind {
                crate::ability::AbilityKind::Triggered(triggered) => Some(triggered),
                _ => None,
            })
            .expect("the outer Egg should retain its quoted dies trigger");
        let dragon = dies_trigger
            .effects
            .flattened_default_effects()
            .iter()
            .find_map(crate::effect::Effect::as_create_token)
            .expect("the Egg's dies trigger should create the inner Dragon");
        assert!(
            dragon.token.abilities.iter().any(|ability| {
                matches!(
                    &ability.kind,
                    crate::ability::AbilityKind::Static(static_ability)
                        if static_ability.id() == StaticAbilityId::Flying
                )
            }),
            "the nested Dragon should retain flying: {:#?}",
            dragon.token.abilities
        );
        assert!(
            dragon
                .token
                .abilities
                .iter()
                .any(|ability| matches!(ability.kind, crate::ability::AbilityKind::Activated(_))),
            "the nested Dragon should retain firebreathing: {:#?}",
            dragon.token.abilities
        );
    }

    #[test]
    fn separate_token_pronoun_sentence_attaches_quoted_activation() {
        let tokens = lex_line(
            "Create a 1/1 colorless Triskelavite artifact creature token with flying. It has \"Sacrifice this token: This token deals 1 damage to any target.\"",
            0,
        )
        .expect("Triskelavite creation should lex");
        let quoted = double_quoted_rule_bodies(&tokens);
        assert_eq!(quoted.len(), 1, "{tokens:#?}");
        let definition = token_definition_grammar::parse_token_definition_shape_text(
            "1/1 colorless Triskelavite artifact creature token with flying",
        )
        .expect("Triskelavite token definition");
        let parsed =
            super::super::parse_granted_abilities_for_token_definition(&definition, quoted[0])
                .expect("quoted sacrifice activation should parse");
        assert!(
            matches!(
                parsed.as_slice(),
                [GrantedAbilityAst::ParsedObjectAbility { .. }]
            ),
            "{parsed:#?}"
        );

        let sentence_effects = super::super::parse_effect_sentences_lexed(&tokens)
            .expect("Triskelavite sentence should parse through production dispatch");
        let (effects, _) = crate::compile_support::compile_effects(
            &sentence_effects,
            &mut crate::model::facts::EffectLoweringContext::new(),
        )
        .expect("production Triskelavite AST should lower");
        let create = effects
            .iter()
            .find_map(crate::effect::Effect::as_create_token)
            .expect("production create-token effect");
        assert!(
            create
                .token
                .abilities
                .iter()
                .any(|ability| matches!(ability.kind, crate::ability::AbilityKind::Activated(_))),
            "sentence AST: {sentence_effects:#?}\nlowered: {:#?}",
            create.token.abilities
        );
    }

    #[test]
    fn dynamic_construct_pt_uses_a_zero_definition_without_artifact_scaling() {
        let tokens = lex_line(
            "Create an X/X colorless Construct artifact creature token, where X is the number of creatures you control.",
            0,
        )
        .expect("dynamic Construct creation should lex");
        let effect = parse_create(&tokens, None).expect("dynamic Construct creation should parse");
        let EffectAst::SubjectVerb(effect) = effect else {
            panic!("expected a subject-verb token creation");
        };
        let SubjectVerbActionAst::Tokens(TokenActionAst::CreateTokenWithMods {
            definition,
            dynamic_power_toughness,
            ..
        }) = effect.action
        else {
            panic!("expected a token creation with modifiers");
        };
        let crate::model::token_definition::TokenDefinitionSpec::Construct(construct) = definition
        else {
            panic!("expected a Construct token definition");
        };

        assert_eq!(construct.power_toughness, (0, 0));
        assert_eq!(construct.artifact_scaling, None);
        assert!(dynamic_power_toughness.is_some());
    }

    #[test]
    fn unquoted_dynamic_base_pt_keeps_the_one_or_more_zone_change_group() {
        let tokens = lex_line(
            "create a green Fungus Dinosaur creature token with base power and toughness each equal to the total power of those creatures.",
            0,
        )
        .expect("unquoted dynamic token creation should lex");
        let effect = parse_create(&tokens, None)
            .expect("unquoted dynamic token creation should parse through production");
        let EffectAst::SubjectVerb(subject_verb) = effect else {
            panic!("expected a subject-verb token creation");
        };
        let SubjectVerbActionAst::Tokens(TokenActionAst::CreateTokenWithMods {
            dynamic_power_toughness: Some((power, toughness)),
            ..
        }) = subject_verb.action
        else {
            panic!("expected a token creation with typed dynamic base P/T");
        };
        for value in [power, toughness] {
            let Value::TotalPower(filter) = value else {
                panic!("expected total power of the matched death group, got {value:#?}");
            };
            assert_eq!(filter.card_types, [crate::types::CardType::Creature]);
            assert!(filter.tagged_constraints.iter().any(|constraint| {
                constraint.relation == crate::target::TaggedOpbjectRelation::IsTaggedObject
                    && constraint.tag.as_str()
                        == crate::tag::CompilerReferenceTag::ZoneChangeGroup.as_str()
            }));
        }
    }

    #[test]
    fn quoted_dynamic_token_pt_is_represented_once_as_an_intrinsic_ability() {
        let tokens = lex_line(
            "Create a green Ooze creature token with \"This token's power and toughness are each equal to the number of slime counters on this enchantment.\"",
            0,
        )
        .expect("quoted dynamic token creation should lex");
        let effect =
            parse_create(&tokens, None).expect("quoted dynamic token creation should parse");
        let EffectAst::SubjectVerb(effect) = effect else {
            panic!("expected a subject-verb token creation");
        };
        let SubjectVerbActionAst::Tokens(TokenActionAst::CreateTokenWithMods {
            dynamic_power_toughness,
            granted_abilities,
            ..
        }) = effect.action
        else {
            panic!("expected a token creation with modifiers");
        };
        assert_eq!(dynamic_power_toughness, None);
        assert_eq!(granted_abilities.len(), 1, "{granted_abilities:#?}");
        assert!(
            format!("{granted_abilities:#?}").contains("CharacteristicDefining"),
            "{granted_abilities:#?}"
        );
    }

    #[test]
    fn quoted_distinct_dynamic_token_pt_is_an_intrinsic_ability() {
        let tokens = lex_line(
            "Create a green Ooze creature token with \"This token's power is equal to the number of card types among cards in your graveyard and its toughness is equal to that number plus 1.\"",
            0,
        )
        .expect("quoted distinct dynamic token creation should lex");
        let effect =
            parse_create(&tokens, None).expect("quoted dynamic token creation should parse");
        let EffectAst::SubjectVerb(effect) = effect else {
            panic!("expected a subject-verb token creation");
        };
        let SubjectVerbActionAst::Tokens(TokenActionAst::CreateTokenWithMods {
            dynamic_power_toughness,
            granted_abilities,
            ..
        }) = effect.action
        else {
            panic!("expected a token creation with modifiers");
        };

        assert_eq!(dynamic_power_toughness, None);
        assert_eq!(granted_abilities.len(), 1, "{granted_abilities:#?}");
        assert!(
            format!("{granted_abilities:#?}").contains("CharacteristicDefining"),
            "{granted_abilities:#?}"
        );
    }

    #[test]
    fn direct_effect_dispatch_keeps_multiple_quoted_rules_in_token_blueprint() {
        let tokens = lex_line(
            "Create a 0/1 colorless Goblin Construct artifact creature token with \"This token can't block\" and \"At the beginning of your upkeep, this token deals 1 damage to you.\"",
            0,
        )
        .expect("multi-rule token creation should lex");
        let quoted = double_quoted_rule_bodies(&tokens);
        assert_eq!(quoted.len(), 2, "{tokens:#?}");
        let definition = token_definition_grammar::parse_token_definition_shape_text(
            "0/1 colorless Goblin Construct artifact creature token",
        )
        .expect("Goblin Construct token definition");
        let upkeep_rule =
            super::super::parse_granted_abilities_for_token_definition(&definition, quoted[1])
                .expect("quoted upkeep-damage rule should parse");
        assert!(
            matches!(
                upkeep_rule.as_slice(),
                [GrantedAbilityAst::ParsedObjectAbility { .. }]
            ),
            "{upkeep_rule:#?}"
        );
        let ast = crate::effect_sentences::parse_effect_sentence_lexed(&tokens)
            .expect("single-sentence dispatcher should parse the token creation");
        let (effects, _) = crate::compile_support::compile_effects(
            &ast,
            &mut crate::model::facts::EffectLoweringContext::new(),
        )
        .expect("multi-rule token creation should lower");
        let create = effects
            .iter()
            .find_map(crate::effect::Effect::as_create_token)
            .expect("lowered create-token effect");

        assert_eq!(effects.len(), 1, "{effects:#?}");
        assert!(
            create
                .token
                .abilities
                .iter()
                .any(|ability| matches!(ability.kind, crate::ability::AbilityKind::Static(_))),
            "{:#?}",
            create.token.abilities
        );
        assert!(
            create
                .token
                .abilities
                .iter()
                .any(|ability| matches!(ability.kind, crate::ability::AbilityKind::Triggered(_))),
            "{:#?}",
            create.token.abilities
        );
    }

    #[test]
    fn named_aura_token_keeps_both_attachment_and_keyword() {
        let tokens = lex_line(
            "Create a white Aura enchantment token named Mask with enchant permanent and umbra armor.",
            0,
        ).unwrap();
        let EffectAst::SubjectVerb(effect) = parse_create(&tokens, None).unwrap() else {
            panic!("expected creation effect");
        };
        let SubjectVerbActionAst::Tokens(TokenActionAst::CreateTokenWithMods {
            granted_abilities, ..
        }) = effect.action else {
            panic!("expected grants on the Aura");
        };
        assert!(matches!(granted_abilities.as_slice(),
            [GrantedAbilityAst::StaticAbility(restriction), GrantedAbilityAst::KeywordAction(keyword)]
            if matches!(restriction.as_ref(), StaticAbilityAst::AttachmentRestriction { .. })
                && matches!(keyword.as_ref(), KeywordAction::UmbraArmor)
        ), "{granted_abilities:?}");
    }

    #[test]
    fn quoted_external_dynamic_pt_becomes_one_creator_bound_intrinsic_cda() {
        let tokens = lex_line(
            "Create a green Ooze creature token with \"This token's power and toughness are each equal to the number of slime counters on Gutter Grime.\"",
            0,
        )
        .expect("quoted external dynamic token creation should lex");
        let quoted_dynamic = parse_quoted_token_dynamic_power_toughness(&tokens)
            .expect("quoted external dynamic P/T rule should parse");
        assert_eq!(quoted_dynamic.0, quoted_dynamic.1);
        let effect = parse_create(&tokens, None)
            .expect("quoted external dynamic token creation should parse");
        let lowered_ast = effect.clone();
        let EffectAst::SubjectVerb(effect) = effect else {
            panic!("expected a subject-verb token creation");
        };
        let SubjectVerbActionAst::Tokens(TokenActionAst::CreateTokenWithMods {
            dynamic_power_toughness,
            granted_abilities,
            ..
        }) = effect.action
        else {
            panic!("expected a token creation with modifiers");
        };
        assert_eq!(dynamic_power_toughness, None);
        let [GrantedAbilityAst::StaticAbility(static_ability)] = granted_abilities.as_slice()
        else {
            panic!("expected one intrinsic token CDA: {granted_abilities:#?}");
        };
        let crate::cards::builders::StaticAbilityAst::Static(static_ability) =
            static_ability.as_ref()
        else {
            panic!("expected a compiler static ability: {static_ability:#?}");
        };
        let ironsmith_core::StaticAbilityPayload::CharacteristicDefiningPt { power, toughness } =
            &static_ability.payload
        else {
            panic!("expected a characteristic-defining P/T ability: {static_ability:#?}");
        };
        assert_eq!(power, toughness);
        let Value::CountersOn(spec, Some(crate::CounterType::Slime)) =
            power.unhinted()
        else {
            panic!("expected a named-source counter value: {power:#?}");
        };
        assert!(matches!(spec.base(), ChooseSpec::Source));
        assert_eq!(
            spec.source_reference_surface(),
            Some(&SourceReferenceSurface::FullName(
                "Gutter Grime".to_string()
            ))
        );

        let (effects, _) = crate::compile_support::compile_effect(
            &lowered_ast,
            &mut crate::model::facts::EffectLoweringContext::new(),
        )
        .expect("creator-bound token CDA should lower");
        assert!(
            !format!("{effects:#?}").contains("SetBasePowerToughnessEffect"),
            "{effects:#?}"
        );
        let create = effects
            .iter()
            .find_map(crate::effect::Effect::as_create_token)
            .expect("lowered create-token effect");
        assert_eq!(
            create
                .token
                .abilities
                .iter()
                .filter(|ability| matches!(
                    &ability.kind,
                    crate::ability::AbilityKind::Static(static_ability)
                        if static_ability.id() == StaticAbilityId::CharacteristicDefiningPT
                ))
                .count(),
            1,
            "{:#?}",
            create.token.abilities
        );

        let sentence_effects = super::super::parse_effect_sentences_lexed(&tokens)
            .expect("creator-bound token sentence should parse through production dispatch");
        let (effects, _) = crate::compile_support::compile_effects(
            &sentence_effects,
            &mut crate::model::facts::EffectLoweringContext::new(),
        )
        .expect("production creator-bound token sentence should lower");
        assert!(
            !format!("{effects:#?}").contains("SetBasePowerToughnessEffect"),
            "production dispatch duplicated the creator-bound CDA: {effects:#?}"
        );
        let create = effects
            .iter()
            .find_map(crate::effect::Effect::as_create_token)
            .expect("production lowered create-token effect");
        assert_eq!(
            create
                .token
                .abilities
                .iter()
                .filter(|ability| matches!(
                    &ability.kind,
                    crate::ability::AbilityKind::Static(static_ability)
                        if static_ability.id() == StaticAbilityId::CharacteristicDefiningPT
                ))
                .count(),
            1,
            "{:#?}",
            create.token.abilities
        );
    }

    #[test]
    fn quoted_union_count_cda_lowers_once_without_an_outer_base_pt_effect() {
        let tokens = lex_line(
            "Create a white Gnome Soldier artifact creature token with \"This token's power and toughness are each equal to the number of artifacts and/or creatures you control.\"",
            0,
        )
        .expect("quoted dynamic token creation should lex");
        let ast = parse_create(&tokens, None).expect("quoted dynamic token creation should parse");
        let EffectAst::SubjectVerb(subject_verb) = &ast else {
            panic!("expected a subject-verb token creation");
        };
        let SubjectVerbActionAst::Tokens(TokenActionAst::CreateTokenWithMods {
            definition,
            dynamic_power_toughness,
            granted_abilities,
            ..
        }) = &subject_verb.action
        else {
            panic!("expected a token creation with modifiers");
        };
        assert_eq!(dynamic_power_toughness, &None);
        assert_eq!(granted_abilities.len(), 1, "{granted_abilities:#?}");
        let crate::model::token_definition::TokenDefinitionSpec::Creature(creature) = definition
        else {
            panic!("expected a creature token definition");
        };
        assert!(
            creature.rules.token_rules.embedded_rules.is_empty(),
            "{:#?}",
            creature.rules.token_rules
        );

        let (effects, _) = crate::compile_support::compile_effect(
            &ast,
            &mut crate::model::facts::EffectLoweringContext::new(),
        )
        .expect("create AST should lower");
        assert!(
            !format!("{effects:#?}").contains("SetBasePowerToughnessEffect"),
            "{effects:#?}"
        );
        let create = effects
            .iter()
            .find_map(crate::effect::Effect::as_create_token)
            .expect("lowered create-token effect");
        let characteristic_abilities = create
            .token
            .abilities
            .iter()
            .filter(|ability| {
                matches!(
                    &ability.kind,
                    crate::ability::AbilityKind::Static(static_ability)
                        if static_ability.id() == StaticAbilityId::CharacteristicDefiningPT
                )
            })
            .count();
        assert_eq!(characteristic_abilities, 1, "{:#?}", create.token.abilities);

        // Production sentence dispatch strips the quoted rule before parsing
        // the outer create action, then reattaches it as a parsed object
        // ability. That representation must suppress the same compatibility
        // fallback as the direct create parser above.
        let sentence_effects = super::super::parse_effect_sentences_lexed(&tokens)
            .expect("quoted dynamic token sentence should parse through production dispatch");
        let (effects, _) = crate::compile_support::compile_effects(
            &sentence_effects,
            &mut crate::model::facts::EffectLoweringContext::new(),
        )
        .expect("production token sentence should lower");
        assert!(
            !format!("{effects:#?}").contains("SetBasePowerToughnessEffect"),
            "production sentence dispatch duplicated the intrinsic token CDA: {effects:#?}"
        );
        let create = effects
            .iter()
            .find_map(crate::effect::Effect::as_create_token)
            .expect("production lowered create-token effect");
        let characteristic_abilities = create
            .token
            .abilities
            .iter()
            .filter(|ability| {
                matches!(
                    &ability.kind,
                    crate::ability::AbilityKind::Static(static_ability)
                        if static_ability.id() == StaticAbilityId::CharacteristicDefiningPT
                )
            })
            .count();
        assert_eq!(characteristic_abilities, 1, "{:#?}", create.token.abilities);
    }

    #[test]
    fn undead_servant_for_each_name_stays_in_count_filter() {
        let tokens = lex_line(
            "Create a 2/2 black Zombie creature token for each card named Undead Servant in your graveyard.",
            0,
        )
        .expect("Undead Servant token creation should lex");

        let effect =
            parse_create(&tokens, None).expect("Undead Servant token creation should parse");

        let EffectAst::SubjectVerb(effect) = effect else {
            panic!("expected subject-verb token creation");
        };

        let SubjectVerbActionAst::Tokens(TokenActionAst::CreateTokenWithMods {
            definition,
            count,
            ..
        }) = effect.action
        else {
            panic!("expected token creation with modifiers");
        };

        let crate::model::token_definition::TokenDefinitionSpec::Creature(token) = definition
        else {
            panic!("expected creature token definition");
        };

        assert_eq!(
            token.name, "Zombie",
            "the counted card's name must not become the token's name"
        );

        let Value::Count(filter) = count.unhinted() else {
            panic!("expected a dynamic named-card count, got {count:#?}");
        };

        assert_eq!(filter.name.as_deref(), Some("undead servant"));
        assert_eq!(filter.zone, Some(crate::Zone::Graveyard));
        assert_eq!(filter.owner, Some(PlayerFilter::You));
    }

    #[test]
    fn dynamic_token_count_cards_keep_equal_to_and_for_each_semantics() {
        let shared_graveyard_union = parse_token_count(
            "Create a 1/1 green Insect creature token for each artifact and/or creature card in your graveyard.",
        );
        let Value::Count(shared_graveyard_filter) = shared_graveyard_union.unhinted() else {
            panic!("expected a typed shared-domain count: {shared_graveyard_union:#?}");
        };
        assert!(
            shared_graveyard_filter.any_of.is_empty(),
            "{shared_graveyard_filter:#?}"
        );
        assert_eq!(
            shared_graveyard_filter.card_types,
            [CardType::Artifact, CardType::Creature],
            "{shared_graveyard_filter:#?}"
        );
        assert_eq!(
            shared_graveyard_filter.owner,
            Some(PlayerFilter::You),
            "{shared_graveyard_filter:#?}"
        );
        assert_eq!(
            shared_graveyard_filter.zone,
            Some(crate::Zone::Graveyard),
            "{shared_graveyard_filter:#?}"
        );

        let ferrafor = parse_token_count(
            "Create a number of 1/1 green Saproling creature tokens equal to the number of counters among creatures target player controls.",
        );
        assert!(ferrafor.has_surface_hint(ValueSurfaceHint::EqualTo));
        assert!(matches!(ferrafor.unhinted(), Value::CountersOn(_, None)));

        let hare = parse_token_count(
            "Create a number of 1/1 white Rabbit creature tokens equal to the number of other creatures you control named Hare Apparent.",
        );
        assert!(hare.has_surface_hint(ValueSurfaceHint::EqualTo));
        assert!(matches!(hare.unhinted(), Value::Count(_)));

        let heidegger = parse_token_count(
            "Create a number of 1/1 white Soldier creature tokens equal to the number of opponents who control more creatures than you.",
        );
        assert!(heidegger.has_surface_hint(ValueSurfaceHint::EqualTo));
        assert!(matches!(
            heidegger.unhinted(),
            Value::PlayersWhoControlMoreThanYou {
                players: PlayerFilter::Opponent,
                filter,
            } if filter.card_types == [CardType::Creature]
        ));

        let prior_result =
            parse_token_count("Create a number of Treasure tokens equal to the result.");
        assert!(prior_result.has_surface_hint(ValueSurfaceHint::EqualTo));
        assert!(prior_result.has_surface_hint(ValueSurfaceHint::PriorEffectResult));

        let hornbeetle = parse_token_count(
            "Create a 1/1 green Insect creature token for each +1/+1 counter you've put on creatures under your control this turn.",
        );
        assert!(hornbeetle.has_surface_hint(ValueSurfaceHint::ForEach));
        assert!(matches!(
            hornbeetle.unhinted(),
            Value::TurnHistoryCount(TurnHistoryCount::CountersPutOn {
                source_controller: Some(PlayerFilter::You),
                counter_type: Some(crate::object::CounterType::PlusOnePlusOne),
                filter,
            }) if filter.card_types == [CardType::Creature]
                && filter.controller == Some(PlayerFilter::You)
        ));
    }

    #[test]
    fn quoted_copy_exception_lowers_source_relative_equip_cost_reduction() {
        let tokens = lex_line(
            "create a token that's a copy of it, except it has \"This Equipment's equip abilities cost {2} less to activate.\"",
            0,
        )
        .expect("copy exception should lex");
        let abilities = parse_inline_copy_granted_abilities(&tokens);
        assert!(
            abilities.iter().any(|ability| {
                matches!(
                    ability,
                    GrantedAbilityAst::StaticAbility(ability)
                        if matches!(
                            ability.as_ref(),
                            crate::cards::builders::StaticAbilityAst::Static(ability)
                                if ability.id()
                                    == StaticAbilityId::ActivatedAbilityCostReduction
                        )
                ) && format!("{ability:?}")
                    .to_ascii_lowercase()
                    .contains("equip abilities cost")
            }),
            "expected typed equip cost reduction, got {abilities:#?}"
        );
    }

    #[test]
    fn saw_in_half_copy_exception_survives_public_sentence_routing() {
        for qualifier in ["power", "base power"] {
            let text = format!(
                "Destroy target creature. If that creature dies this way, its controller creates two tokens that are copies of that creature, except their {qualifier} is half that creature's power and their {qualifier_toughness} is half that creature's toughness. Round up each time.",
                qualifier_toughness = if qualifier == "power" {
                    "toughness"
                } else {
                    "base toughness"
                }
            );
            let tokens = lex_line(&text, 0).expect("Saw in Half text should lex");
            let effects = crate::effect_sentences::parse_effect_sentences_lexed(&tokens)
                .expect("Saw in Half text should parse through the public route");
            let [
                _,
                EffectAst::Conditionals(ConditionalEffectAst::IfResult {
                    effects: result, ..
                }),
            ] = effects.as_slice()
            else {
                panic!("expected destroy followed by result-gated copy: {effects:#?}");
            };
            let [EffectAst::SubjectVerb(copy)] = result.as_slice() else {
                panic!("expected one typed copy action: {result:#?}");
            };
            assert!(matches!(
                &copy.action,
                SubjectVerbActionAst::Tokens(TokenActionAst::CreateTokenCopy {
                    source: TokenCopySourceAst::Target(_),
                    half_power_toughness_round_up: true,
                    ..
                })
            ), "{:#?}", copy.action);
        }
    }

    #[test]
    fn quoted_copy_exception_exile_is_an_intrinsic_trigger() {
        let tokens = lex_line("Create a token that's a copy of target creature, except it has haste and \"At the beginning of the end step, exile this token.\"", 0).unwrap();
        let abilities = parse_inline_copy_granted_abilities(&tokens);
        assert!(
            !abilities.is_empty(),
            "the quoted end-step ability must parse: {abilities:#?}"
        );
        let parsed = parse_create(&tokens, None).unwrap();
        let EffectAst::SubjectVerb(subject_verb) = parsed else {
            panic!("expected token creation");
        };
        let SubjectVerbActionAst::Tokens(TokenActionAst::CreateTokenCopy {
            source: TokenCopySourceAst::Target(_),
            granted_abilities,
            exile_at_next_end_step,
            ..
        }) = subject_verb.action
        else {
            panic!("expected explicit-source copy");
        };
        assert!(
            !exile_at_next_end_step,
            "an intrinsic trigger must not also become a delayed trigger"
        );
        assert!(
            granted_abilities
                .iter()
                .any(|ability| abilities.contains(ability)),
            "{granted_abilities:#?}"
        );
    }

    #[test]
    fn quoted_copy_exception_lowers_a_conditional_fight_trigger() {
        let tokens = lex_line(
            "create a token that's a copy of target permanent, except the token has \"When this token enters, if it's a creature, it fights up to one target creature you don't control.\"",
            0,
        )
        .expect("copy exception should lex");
        let abilities = parse_inline_copy_granted_abilities(&tokens);
        assert!(
            abilities.iter().any(|ability| {
                let debug = format!("{ability:#?}").to_ascii_lowercase();
                debug.contains("fight") && debug.contains("creature")
            }),
            "expected a typed conditional fight trigger carrier, got {abilities:#?}"
        );
    }

    #[test]
    fn mixed_pronoun_token_rules_keep_prefix_quote_and_trailing_activation() {
        let create_tokens = lex_line(
            "Create a colorless Equipment artifact token named Stoneforged Blade.",
            0,
        )
        .expect("token creation should lex");
        let mut effects =
            vec![parse_create(&create_tokens, None).expect("token creation should parse")];
        let rule_tokens = lex_line(
            "It has indestructible, \"Equipped creature gets +5/+5 and has double strike,\" and equip {0}.",
            0,
        )
        .expect("mixed token rules should lex");
        assert!(attach_mixed_pronoun_token_rules_to_last_create(
            &mut effects,
            &rule_tokens
        ));
        let [effect] = effects.as_slice() else {
            panic!("expected one token creation: {effects:#?}");
        };
        let EffectAst::SubjectVerb(subject_verb) = &effect else {
            panic!("expected token creation: {effect:#?}");
        };
        let SubjectVerbActionAst::Tokens(TokenActionAst::CreateTokenWithMods {
            granted_abilities,
            ability_presentation,
            ..
        }) = &subject_verb.action
        else {
            panic!("expected token creation with modifiers: {subject_verb:#?}");
        };
        assert_eq!(
            *ability_presentation,
            Some(ironsmith_core::TokenAbilityPresentation::SeparateSentenceCombined)
        );
        let debug = format!("{granted_abilities:#?}");
        assert!(debug.contains("Indestructible"), "{debug}");
        assert!(debug.contains("Anthem"), "{debug}");
        assert!(debug.contains("DoubleStrike"), "{debug}");
        assert!(debug.contains("Equip {0}"), "{debug}");
    }

    #[test]
    fn named_inline_token_death_trigger_keeps_authored_intro_frequency() {
        for (intro, expected) in [
            ("When", crate::model::ast::TriggerIntroSurfaceAst::When),
            (
                "Whenever",
                crate::model::ast::TriggerIntroSurfaceAst::Whenever,
            ),
        ] {
            let tokens = lex_line(
                &format!(
                    "Create Ember, a legendary 6/6 red Dragon creature token with flying and \"{intro} Ember dies, create two Treasure tokens.\""
                ),
                0,
            )
            .expect("named token trigger should lex");
            let effect = parse_create(&tokens, None).expect("named token trigger should parse");
            let EffectAst::SubjectVerb(subject_verb) = effect else {
                panic!("expected token creation: {effect:#?}");
            };
            let SubjectVerbActionAst::Tokens(TokenActionAst::CreateTokenWithMods {
                granted_abilities,
                ..
            }) = subject_verb.action
            else {
                panic!("expected token creation modifiers: {subject_verb:#?}");
            };
            let typed_intro = granted_abilities.iter().find_map(|ability| {
                let GrantedAbilityAst::ParsedObjectAbility { ability, .. } = ability else {
                    return None;
                };
                let crate::model::ast::TriggerSpec::WithIntro { intro, .. } =
                    ability.trigger_spec.as_deref()?
                else {
                    return None;
                };
                Some(*intro)
            });
            assert_eq!(typed_intro, Some(expected), "{granted_abilities:#?}");
        }
    }
}

#[cfg(test)]
mod mana_spent_token_count_tests {
    use super::*;
    #[test]
    fn create_count_keeps_exact_mana_spent_reference_and_rejects_residue() {
        let tokens=crate::lexer::lex_line("Create a number of 1/1 black Fungus Zombie creature tokens named Cordyceps Infected equal to the amount of mana spent to cast it.",0).unwrap();
        let effect = parse_create(&tokens, None).expect("complete mana-spent token clause");
        let debug = format!("{effect:#?}");
        for required in [
            "ManaSpentToCastThisSpell",
            "Cordyceps Infected",
            "Fungus",
            "Zombie",
        ] {
            assert!(debug.contains(required), "missing {required}: {debug}");
        }
        for text in [
            "equal to the amount of mana spent to cast that permanent",
            "equal to the amount of mana spent to cast it nonsense",
        ] {
            let tokens = crate::lexer::lex_line(text, 0).unwrap();
            assert!(
                !matches!(parse_create_equal_to_dynamic_count(&tokens), Ok(Some(_))),
                "accepted wrong reference or residue: {text}"
            );
        }
    }
}


#[cfg(test)]
mod custom_token_trigger_claim_diagnostics {
    use super::*;
    #[test]
    fn complete_token_list_and_its_independent_trigger_keep_authored_claim_spans() {
        let trigger="Whenever this creature deals combat damage to a player, remove all -1/-1 counters from it.";
        let list=format!("custom keyword \"burden\", and \"This permanent enters with 1 -1/-1 counters on it.\", and \"{trigger}\"");
        let create=format!("Create three 2/2 red Noble creature tokens with {list}.");
        for (kind,text) in [("trigger",trigger.to_string()),("list",list),("create",create.clone()),("document",create)] {
            let tokens=crate::lexer::lex_line(&text,0).unwrap();
            let (result,claims)=crate::word_claims::scoped(|| match kind {
                "trigger"=>crate::effect_sentences::parse_granted_activated_or_triggered_ability_for_gain(&tokens,&crate::lexer::token_word_refs(&tokens)).map(|ability|ability.is_some()),
                "list"=>crate::effect_sentences::parse_granted_abilities_for_gain_clause(&tokens,&crate::lexer::token_word_refs(&tokens),false).map(|(abilities,choice)|!choice&&abilities.len()==3),
                "create"=>parse_create(&tokens,None).map(|_|true),
                _=>crate::clause_support::parse_effect_sentences_lexed(&tokens).map(|effects|!effects.is_empty()),
            });
            println!("{kind}: result={result:?}; unread={:?}; obligations={:?}; claimed_spans={:?}",crate::word_claims::unclaimed_words(&tokens,&claims),claims.obligations_debug(),claims.claimed_spans());
            assert!(matches!(result,Ok(true)),"{kind}: {result:?}");
        }
    }
}

#[cfg(test)]
mod complete_quoted_token_list_boundary_tests {
    use super::*;
    #[test]
    fn internal_static_period_does_not_end_the_outer_token_ability_list(){
        let text="Create three 2/2 red Noble creature tokens with custom keyword \"burden\", and \"This permanent enters with 1 -1/-1 counters on it.\", and \"Whenever this creature deals combat damage to a player, remove all -1/-1 counters from it.\".";
        let tokens=crate::lexer::lex_line(text,0).unwrap();
        let (creation,ordinal,count)=inline_quoted_token_creation_sentence_with_ordinal(&tokens).unwrap();
        assert_eq!(ordinal,0);assert_eq!(count,1);assert_eq!(double_quoted_rule_bodies(creation).len(),3);
        assert!(crate::lexer::token_word_refs(creation).ends_with(&["from","it"]));
        let text="Create a 1/1 white Soldier creature token with \"When this creature enters, draw a card.\". Draw two cards.";
        let tokens=crate::lexer::lex_line(text,0).unwrap();let (creation,_,_)=inline_quoted_token_creation_sentence_with_ordinal(&tokens).unwrap();
        assert!(!crate::lexer::token_word_refs(creation).windows(3).any(|words|words==["draw","two","cards"]),"an unrelated outer sibling stays outside the token rule");
    }
}

#[cfg(test)]
mod mixed_copy_identity_program_tests {
    #[test]
    fn copied_custom_identity_and_complete_trigger_are_separate_grants() {
        let tokens=crate::util::tokenize_line("Create a token that's a copy of it except it's an artifact instead of its other types and it has custom keyword \"authored identity\", and \"Whenever this permanent becomes tapped, you gain 1 life. Draw a card.\".",0);
        let abilities=super::parse_inline_copy_granted_abilities(&tokens);
        assert_eq!(abilities.len(),2,"identity plus complete triggered ability");
        let debug=format!("{abilities:?}");
        assert!(debug.contains("authored identity"));
        assert!(debug.contains("GainLife") && debug.contains("Draw"));
    }
}
