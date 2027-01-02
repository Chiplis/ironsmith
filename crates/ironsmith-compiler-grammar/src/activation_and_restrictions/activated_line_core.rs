use super::*;
use crate::cards::builders::PredicateAst;
use crate::grammar::activated_lines::{
    self as activated_line_grammar, ActivatedAbilitiesReductionRemainder,
    ActivatedBlockRequirement, ActivatedDevotionParseError, ActivatedLoyaltyShorthand,
    CostReductionLineHead, EntersTappedLineShape, ThisAbilityReductionRemainder,
    ThisCostReductionRemainder, ThisSpellReductionRemainder,
};
use crate::grammar::leaf::parse_leaf_fixed_mana_output_tokens;
use crate::lexer::render_token_slice;
use crate::model::ast::LifeResourceActionAst;
use crate::model::ast::ManaActionAst;
use crate::model::ast::StatChangeActionAst;
use crate::model::ast::SubjectVerbActionAst;
use crate::util::SubjectAst;

pub type ActivationRestrictionCompatWords<'a> = grammar::TokenWordView<'a>;

pub fn joined_activation_clause_text(tokens: &[OwnedLexToken]) -> String {
    crate::lexer::token_word_refs(tokens).join(" ")
}

pub fn parse_hand_keyword_activated_body_lexed(
    body_tokens: &[OwnedLexToken],
    keyword: &str,
    clause_text: &str,
) -> Result<Option<ParsedAbility>, CardTextError> {
    if body_tokens.is_empty() {
        return Err(CardTextError::ParseError(format!(
            "{keyword} line missing activated ability body (clause: '{clause_text}')",
        )));
    }

    let ability_tokens = trim_commas(body_tokens);
    let Some(mut parsed) = parse_activated_line_with_raw(&ability_tokens)? else {
        return Ok(None);
    };
    *parsed.functional_zones_mut() = vec![Zone::Hand];
    Ok(Some(parsed))
}

pub fn parse_activated_line(
    tokens: &[OwnedLexToken],
) -> Result<Option<ParsedAbility>, CardTextError> {
    parse_activated_line_with_raw(tokens)
}

/// A quoted activated ability with its own designation label ("Pledge —
/// {4}: Surveil 2. Activate only as a sorcery unless you're making a
/// pledge."), as a token or a grant carries it. The label is the ability's
/// designation, exactly as on a printed line; a "sorcery unless you're
/// <action>" rider is the sorcery timing with that action's exception.
/// Labels with their own rules (keyword presentations, max speed) are read
/// elsewhere.
fn parse_designated_activated_line(
    tokens: &[OwnedLexToken],
) -> Result<Option<ParsedAbility>, CardTextError> {
    let Some(dash) = tokens.iter().position(|token| token.kind == TokenKind::EmDash) else {
        return Ok(None);
    };
    let Some(colon) = tokens.iter().position(|token| token.kind == TokenKind::Colon) else {
        return Ok(None);
    };
    let label = &tokens[..dash];
    if dash == 0 || dash > colon || dash > 3
        || !label.iter().all(|token| token.kind == TokenKind::Word)
        || crate::grammar::activated_lowering::parse_activated_presentation_kind_tokens(tokens).is_some()
    {
        return Ok(None);
    }
    let designation = crate::lexer::token_word_refs(label).join(" ").to_ascii_lowercase();
    if designation == "max speed" {
        return Ok(None);
    }
    let body = &tokens[dash + 1..];
    let after_colon = colon - dash;
    let mut rewritten = body[..after_colon].to_vec();
    let mut exceptions = Vec::new();
    let mut rider_sentences = Vec::new();
    for sentence in crate::lexer::split_lexed_sentences(&body[after_colon..]) {
        if let Some(action) = crate::grammar::restriction_facts::split_sorcery_timing_exception(sentence, &mut rewritten) {
            exceptions.push(action);
            rider_sentences.push(sentence);
        } else {
            rewritten.extend_from_slice(sentence);
            rewritten.push(OwnedLexToken::period(crate::cards::TextSpan::synthetic()));
        }
    }
    let Some(mut parsed) = parse_activated_line_with_raw(&rewritten)? else {
        return Ok(None);
    };
    let crate::model::CompilerAbilityKindCore::Activated(ability) = parsed.kind_mut() else {
        return Ok(None);
    };
    if !ability.effects.activation_designations.contains(&designation) {
        ability.effects.activation_designations.push(designation.clone());
    }
    ability.effects.activation_sorcery_exceptions.extend(exceptions);
    // The ability's group designation, as a printed labeled line carries it.
    if !parsed.ability.designations.contains(&designation) {
        parsed.ability.designations.push(designation);
    }
    crate::word_claims::claim_tokens(&tokens[..=dash]);
    for sentence in rider_sentences {
        crate::word_claims::claim_tokens(sentence);
    }
    Ok(Some(parsed))
}

fn subject_allows_direct_mana_output(subject: &Option<SubjectAst>) -> bool {
    matches!(
        subject,
        None | Some(SubjectAst::Player(PlayerAst::You | PlayerAst::Implicit))
    )
}

#[inline(never)]
fn parse_direct_controller_sacrifice_draw_program(
    tokens: &[OwnedLexToken],
) -> Result<Option<Vec<EffectAst>>, CardTextError> {
    let Some(period_idx) =
        crate::slice_primitives::select_position(tokens, |token| token.kind == TokenKind::Period)
    else {
        return Ok(None);
    };
    let action_tokens = &tokens[..period_idx];
    let timing_tokens = crate::util::trim_edge_punctuation_tokens(&tokens[period_idx + 1..]);
    if timing_tokens.len() != 5
        || !timing_tokens
            .iter()
            .zip(["activate", "only", "as", "a", "sorcery"])
            .all(|(token, expected)| token.is_word(expected))
    {
        return Ok(None);
    }
    let Some(sacrifice_idx) = crate::slice_primitives::select_position(action_tokens, |token| {
        token.is_word("sacrifice") || token.is_word("sacrifices")
    }) else {
        return Ok(None);
    };
    let Some(and_idx) = action_tokens
        .iter()
        .enumerate()
        .skip(sacrifice_idx + 1)
        .find_map(|(index, token)| token.matches_word("and").then_some(index))
    else {
        return Ok(None);
    };
    let sacrifice_tokens = &action_tokens[..and_idx];
    let draw_tokens = &action_tokens[and_idx + 1..];
    if sacrifice_idx == 0
        || !draw_tokens
            .first()
            .is_some_and(|token| token.is_word("draw") || token.is_word("draws"))
    {
        return Ok(None);
    }
    let controller_words = crate::lexer::token_word_refs(&sacrifice_tokens[..sacrifice_idx]);
    if controller_words.last().copied() != Some("controller")
        || controller_words.len() < 2
        || matches!(controller_words.first().copied(), Some("target" | "that"))
    {
        return Ok(None);
    }
    let sacrifice_object_words =
        crate::lexer::token_word_refs(&sacrifice_tokens[sacrifice_idx + 1..]);
    let draw_words = crate::lexer::token_word_refs(&draw_tokens[1..]);
    if !crate::word_primitives::parse_sequence_complete(&sacrifice_object_words, &["it"])
        || !crate::word_primitives::parse_any_sequence_complete(
            &draw_words,
            &[&["a", "card"], &["one", "card"]],
        )
    {
        return Ok(None);
    }
    // A named possessive identifies the sacrificed object, even inside a
    // granted ability where the source will become the enchanted permanent.
    // Preserve that name so lowering can bind it to the granting object.
    let named_source = crate::grammar::source_surface_shapes::parse_named_surface(
        &sacrifice_tokens[..sacrifice_idx - 1],
    ).or_else(|| {
        // Document preprocessing lowercases quoted rule tokens. An explicit
        // possessive name still identifies the granting object in that view.
        let name_tokens = &sacrifice_tokens[..sacrifice_idx - 1];
        if name_tokens.first().is_none_or(|token| token.is_any_word(&[
            "this", "that", "its", "their", "your", "the", "a", "an",
            "each", "target", "enchanted", "equipped",
        ])) {
            return None;
        }
        let name = render_token_slice(name_tokens);
        (name.ends_with("'s") || name.ends_with("’s"))
            .then_some(crate::target::SourceReferenceSurface::FullName(name))
    }).and_then(|mut surface| {
        let name = match &mut surface {
            crate::target::SourceReferenceSurface::FullName(name)
            | crate::target::SourceReferenceSurface::ShortName(name) => name,
            _ => return None,
        };
        let bare = name.strip_suffix("'s").or_else(|| name.strip_suffix("’s"))?;
        *name = bare.to_string();
        Some(surface)
    });
    let filter = named_source.map(ObjectFilter::source_with_surface)
        .unwrap_or_else(|| ObjectFilter::tagged(crate::tag::CompilerReferenceTag::It.bind()));
    let sacrifice = EffectAst::subject_verb_sacrifice(
        PlayerAst::ItsController,
        filter,
        1,
        None,
    );
    let draw = EffectAst::subject_verb(
        SubjectVerbRoleAst::AffectedPlayer,
        PlayerAst::ItsController,
        SubjectVerbActionAst::LifeResources(LifeResourceActionAst::Draw {
            count: Value::Fixed(1),
        }),
    );
    Ok(Some(vec![sacrifice, draw]))
}

#[inline(never)]
fn parse_direct_controller_sacrifice_draw_ability(
    tokens: &[OwnedLexToken],
) -> Result<Option<ParsedAbility>, CardTextError> {
    let Some(colon_idx) =
        crate::slice_primitives::select_position(tokens, |token| token.kind == TokenKind::Colon)
    else {
        return Ok(None);
    };
    let before_colon = &tokens[..colon_idx];
    let effect_tokens = &tokens[colon_idx + 1..];
    if !before_colon
        .first()
        .is_some_and(|token| token.kind == TokenKind::ManaGroup)
    {
        return Ok(None);
    }
    let cost_tokens = before_colon;
    if cost_tokens.is_empty() || effect_tokens.is_empty() {
        return Ok(None);
    }
    let Some(effects) = parse_direct_controller_sacrifice_draw_program(effect_tokens)? else {
        return Ok(None);
    };
    let mana_cost = parse_compiler_activation_cost(cost_tokens)?;
    let reference_imports = ReferenceImports::default();
    let functional_zones = vec![Zone::Battlefield];
    Ok(Some(ParsedAbility {
        ability: Ability {
            kind: AbilityKind::Activated(ActivatedAbility {
                keyword: None,
                mana_cost,
                effects: ironsmith_core::ResolutionProgram::default(),
                choices: vec![],
                timing: ActivationTiming::SorcerySpeed,
                is_loyalty_ability: false,
                additional_restrictions: vec![],
                activation_restrictions: vec![],
                mana_output: None,
                activation_condition: None,
                mana_usage_restrictions: vec![],
            }),
            designations: Default::default(),
            functional_zones,
        }
        .into(),
        effects_ast: Some(effects),
        reference_imports,
        trigger_spec: None,
    }))
}

#[inline(never)]
fn parse_direct_simple_effect_ability(
    tokens: &[OwnedLexToken],
) -> Result<Option<ParsedAbility>, CardTextError> {
    let Some(colon_idx) =
        crate::slice_primitives::select_position(tokens, |token| token.kind == TokenKind::Colon)
    else {
        return Ok(None);
    };
    let cost_tokens = &tokens[..colon_idx];
    let effect_tokens = &tokens[colon_idx + 1..];
    if cost_tokens.is_empty()
        || effect_tokens.is_empty()
        || !cost_tokens
            .first()
            .is_some_and(|token| token.kind == TokenKind::ManaGroup)
    {
        return Ok(None);
    }
    let trimmed_effect_tokens = crate::util::trim_edge_punctuation_tokens(effect_tokens);
    if trimmed_effect_tokens.is_empty()
        || trimmed_effect_tokens
            .iter()
            .any(|token| token.kind == TokenKind::Period)
    {
        return Ok(None);
    }
    let effect = if trimmed_effect_tokens[0].is_word("destroy") && trimmed_effect_tokens.len() >= 2
    {
        EffectAst::subject_verb_destroy(parse_target_phrase(&trimmed_effect_tokens[1..])?)
    } else if crate::word_primitives::parse_sequence_complete(
        &crate::lexer::token_word_refs(trimmed_effect_tokens),
        &["draw", "a", "card"],
    ) {
        EffectAst::subject_verb(
            SubjectVerbRoleAst::AffectedPlayer,
            PlayerAst::You,
            SubjectVerbActionAst::LifeResources(LifeResourceActionAst::Draw {
                count: Value::Fixed(1),
            }),
        )
    } else {
        return Ok(None);
    };
    let mana_cost = parse_compiler_activation_cost(cost_tokens)?;
    let reference_imports =
        super::super::util::compiler_activation_cost_reference_imports(&mana_cost);
    Ok(Some(ParsedAbility {
        ability: Ability {
            kind: AbilityKind::Activated(ActivatedAbility {
                keyword: None,
                mana_cost,
                effects: ironsmith_core::ResolutionProgram::default(),
                choices: vec![],
                timing: ActivationTiming::AnyTime,
                is_loyalty_ability: false,
                additional_restrictions: vec![],
                activation_restrictions: vec![],
                mana_output: None,
                activation_condition: None,
                mana_usage_restrictions: vec![],
            }),
            designations: Default::default(),
            functional_zones: vec![Zone::Battlefield],
        }
        .into(),
        effects_ast: Some(vec![effect]),
        reference_imports,
        trigger_spec: None,
    }))
}

#[inline(never)]
pub fn parse_activated_line_with_raw(
    tokens: &[OwnedLexToken],
) -> Result<Option<ParsedAbility>, CardTextError> {
    // Every quoted-ability route (token rules, grants) reads a designation
    // label the same way; the labeled body itself has no label left.
    if let Some(parsed) = parse_designated_activated_line(tokens)? {
        return Ok(Some(parsed));
    }
    if let Some(split) = activated_line_grammar::parse_activated_line_split_tokens(tokens) {
        let mut kept = Vec::new();
        let mut surcharges = Vec::new();
        let mut self_cost_reduction: Option<Value> = None;
        for sentence in crate::lexer::split_lexed_sentences(split.after_colon) {
            let words = crate::lexer::parser_token_word_refs(sentence);
            let is_own_surcharge = words.starts_with(&["this", "ability", "costs"])
                && words.windows(3).any(|part| part == ["more", "to", "activate"]);
            let parsed = if is_own_surcharge { typed_cost_modifiers::parse(sentence)? } else { None };
            // "This ability costs {X} less to activate, where X is this
            // creature's power" inside a quoted activation: the discount is
            // that activation's own price (CR 601.2f, 602.2b), like the own
            // surcharge above. Only the unconditional where-X shape is moved;
            // anything else keeps its existing reading.
            let is_own_where_x_reduction = parsed.is_none()
                && self_cost_reduction.is_none()
                && words.starts_with(&["this", "ability", "costs"])
                && words.windows(4).any(|part| part == ["less", "to", "activate", "where"]);
            let own_reduction = if is_own_where_x_reduction {
                typed_cost_modifiers::parse(sentence).ok().flatten().and_then(|ability| match ability.payload {
                    ironsmith_core::StaticAbilityPayload::ActivatedAbilityCostReduction {
                        optional: false,
                        filter,
                        reduction: 1,
                        replacement_mana_cost: None,
                        condition: Some(ironsmith_core::ActivatedAbilityCostCondition::ThisAbility { ability_index: None }),
                        per_matching_objects: None,
                        per_basic_land_types_among: None,
                        multiplier: Some(value),
                        minimum_total_mana: None,
                        reduction_mana: None,
                        ..
                    } if filter == ObjectFilter::source() => Some(value),
                    _ => None,
                })
            } else {
                None
            };
            if own_reduction.is_some() {
                self_cost_reduction = own_reduction;
                continue;
            }
            if let Some(StaticAbility { payload: ironsmith_core::StaticAbilityPayload::ActivatedAbilityCostIncrease {
                increase, activator: None, non_mana_only: false, condition: None,
                ability_condition: Some(ironsmith_core::ActivatedAbilityCostCondition::ThisAbility { ability_index: None }), ..
            }, .. }) = parsed {
                let Some(parts) = increase.as_all() else { return Ok(None); };
                surcharges.extend_from_slice(parts);
            } else {
                kept.extend_from_slice(sentence);
                kept.push(OwnedLexToken::period(crate::cards::TextSpan::synthetic()));
            }
        }
        if !surcharges.is_empty() || self_cost_reduction.is_some() {
            // The own-ability surcharge belongs to its price, including when
            // the activation is granted. No printed/grantor ability index is involved.
            let prefix = tokens.len() - split.after_colon.len();
            let mut rewritten = tokens[..prefix].to_vec(); rewritten.extend(kept);
            let Some(mut parsed) = parse_activated_line_with_raw(&rewritten)? else { return Ok(None); };
            fn append(cost: ironsmith_core::TotalCost<crate::model::CompilerCost>, extra: &[crate::model::CompilerCost]) -> ironsmith_core::TotalCost<crate::model::CompilerCost> {
                match cost.kind() {
                    ironsmith_core::TotalCostKind::All(parts) => { let mut parts=parts.clone();parts.extend_from_slice(extra);ironsmith_core::TotalCost::from_costs(parts) },
                    ironsmith_core::TotalCostKind::OneOf(branches) => ironsmith_core::TotalCost::one_of(branches.iter().cloned().map(|branch|append(branch,extra)).collect()),
                }
            }
            if let crate::model::CompilerAbilityKindCore::Activated(ability) = parsed.kind_mut() {
                if !surcharges.is_empty() {
                    ability.mana_cost = append(ability.mana_cost.clone(), &surcharges);
                }
                if let Some(value) = self_cost_reduction {
                    ability.effects.activation_self_cost_reduction = Some(value);
                }
            }
            return Ok(Some(parsed));
        }
        let (body, rules) = crate::consumer_mana::split_x_spending_sentences(split.after_colon);
        if !rules.is_empty() {
            let colon = tokens.len() - split.after_colon.len();
            let mut rewritten = tokens[..colon].to_vec(); rewritten.extend(body);
            let Some(mut parsed) = parse_activated_line_with_raw(&rewritten)? else { return Ok(None); };
            if let crate::model::CompilerAbilityKindCore::Activated(ability) = parsed.kind_mut() {
                ability.mana_cost = crate::consumer_mana::constrain_activation_cost(ability.mana_cost.clone(), &rules);
            }
            return Ok(Some(parsed));
        }
    }
    if let Some(parsed) = parse_direct_simple_effect_ability(tokens)? {
        return Ok(Some(parsed));
    }
    if let Some(parsed) = parse_direct_controller_sacrifice_draw_ability(tokens)? {
        return Ok(Some(parsed));
    }
    parse_activated_line_with_raw_remaining(tokens)
}

#[inline(never)]
fn parse_activated_line_with_raw_remaining(
    tokens: &[OwnedLexToken],
) -> Result<Option<ParsedAbility>, CardTextError> {
    let Some(line_split) = activated_line_grammar::parse_activated_line_split_tokens(tokens) else {
        return Ok(None);
    };

    // A symbol-led composite cost starts at the symbol even when a later
    // word-led component (for example, "Sacrifice") is also recognized as a
    // cost head. Choosing the later head silently drops `{T}` from granted
    // activated abilities.
    let cost_start = if line_split
        .before_colon
        .first()
        .is_some_and(|token| token.kind == TokenKind::ManaGroup)
    {
        0
    } else {
        find_activation_cost_start(line_split.before_colon).unwrap_or(0)
    };
    let cost_tokens = &line_split.before_colon[cost_start..];
    let effect_tokens = line_split.after_colon;
    if cost_tokens.is_empty() || effect_tokens.is_empty() {
        return Ok(None);
    }
    let activation_prefix = ActivationRestrictionCompatWords::new(&tokens[..cost_start]);
    let has_exhaust_prefix = cost_start > 0
        && activation_prefix.get(activation_prefix.len().saturating_sub(1)) == Some("exhaust");
    let trimmed_effect_tokens = crate::util::trim_edge_punctuation_tokens(effect_tokens);
    if let Some(effects) = parse_direct_controller_sacrifice_draw_program(effect_tokens)? {
        let mana_cost = parse_compiler_activation_cost(cost_tokens)?;
        let reference_imports =
            super::super::util::compiler_activation_cost_reference_imports(&mana_cost);
        let effect_sentences = crate::lexer::split_lexed_sentences(effect_tokens);
        let functional_zones =
            infer_activated_functional_zones_lexed(cost_tokens, &effect_sentences);
        return Ok(Some(ParsedAbility {
            ability: Ability {
                kind: AbilityKind::Activated(ActivatedAbility {
                    keyword: None,
                    mana_cost,
                    effects: ironsmith_core::ResolutionProgram::default(),
                    choices: vec![],
                    timing: ActivationTiming::SorcerySpeed,
                    is_loyalty_ability: false,
                    additional_restrictions: vec![],
                    activation_restrictions: vec![],
                    mana_output: None,
                    activation_condition: None,
                    mana_usage_restrictions: vec![],
                }),
                designations: Default::default(),
                functional_zones,
            }
            .into(),
            effects_ast: Some(effects),
            reference_imports,
            trigger_spec: None,
        }));
    }
    // "This creature deals X damage to any target, where X is ..." (a quoted
    // grant such as Archery Training's): the direct readings below have no
    // where-X binding, so leave such sentences to the general effect parser.
    let direct_effect = if crate::lexer::split_lexed_sentences(effect_tokens).len() == 1
        && !crate::grammar::activated_lowering::contains_where_x_definition(effect_tokens)
    {
        if let Some(effect) = crate::effect_sentences::parse_anaphoric_object_deals_damage_clause(
            trimmed_effect_tokens,
        )? {
            Some(effect)
        } else if trimmed_effect_tokens
            .first()
            .is_some_and(|token| token.is_word("regenerate"))
            && trimmed_effect_tokens.len() > 1
        {
            Some(EffectAst::subject_verb_regenerate(parse_target_phrase(
                &trimmed_effect_tokens[1..],
            )?))
        } else if let Some(
            crate::grammar::effects::clause_pattern_shapes::KeywordMechanicShape::Numeric {
                keyword:
                    crate::grammar::effects::clause_pattern_shapes::NumericKeywordShape::Bolster,
                amount,
            },
        ) = crate::grammar::effects::clause_pattern_shapes::parse_keyword_mechanic_tokens(
            trimmed_effect_tokens,
        ) {
            Some(EffectAst::subject_verb_bolster(amount))
        } else if let Some(shape) =
            crate::grammar::effects::clause_dispatch_shapes::parse_clause_subject_verb_shape(
                trimmed_effect_tokens,
            )
            && shape.kind == crate::grammar::effects::chain_splitting::ChainVerbKind::Get
        {
            crate::effect_sentences::parse_complete_get_pump_statement(trimmed_effect_tokens)?
        } else {
            None
        }
    } else {
        None
    };
    if let Some(effect) = direct_effect {
        let mana_cost = parse_compiler_activation_cost(cost_tokens)?;
        let reference_imports =
            super::super::util::compiler_activation_cost_reference_imports(&mana_cost);
        let functional_zones =
            infer_activated_functional_zones_lexed(cost_tokens, &[trimmed_effect_tokens]);
        return Ok(Some(ParsedAbility {
            ability: Ability {
                kind: AbilityKind::Activated(ActivatedAbility {
                    keyword: None,
                    mana_cost,
                    effects: ironsmith_core::ResolutionProgram::default(),
                    choices: vec![],
                    timing: ActivationTiming::AnyTime,
                    is_loyalty_ability: false,
                    additional_restrictions: vec![],
                    activation_restrictions: vec![],
                    mana_output: None,
                    activation_condition: None,
                    mana_usage_restrictions: vec![],
                }),
                designations: Default::default(),
                functional_zones,
            }
            .into(),
            effects_ast: Some(vec![effect]),
            reference_imports,
            trigger_spec: None,
        }));
    }
    let loyalty_shorthand_cost = parse_loyalty_shorthand_activation_cost(cost_tokens);
    let mut effect_sentences = grammar::split_lexed_slices_on_period(effect_tokens);
    let functional_zones = infer_activated_functional_zones_lexed(cost_tokens, &effect_sentences);
    let mut timing = ActivationTiming::AnyTime;
    let scanned_modifiers = collect_activated_sentence_modifiers(&effect_sentences, timing);
    let mana_activation_condition = scanned_modifiers.mana_activation_condition;
    let mut additional_activation_restrictions =
        scanned_modifiers.additional_activation_restrictions;
    if has_exhaust_prefix && !scanned_modifiers.has_exhaust_once_restriction {
        additional_activation_restrictions
            .push("Activate each exhaust ability only once.".to_string());
    }
    let mana_usage_restrictions = scanned_modifiers.mana_usage_restrictions;
    let inline_effects_ast = scanned_modifiers.inline_effects_ast;
    effect_sentences = scanned_modifiers.kept_sentences;
    timing = scanned_modifiers.timing;
    let mana_activation_condition =
        combine_mana_activation_condition(mana_activation_condition, timing);
    if !effect_sentences.is_empty() {
        let primary_sentence = &effect_sentences[0];
        let x_defined_by_cost = activation_cost_mentions_x(cost_tokens);
        if let Some(primary_mana) =
            activated_line_grammar::parse_primary_mana_clause_tokens(primary_sentence)
        {
            let mana_cost = if let Some(cost) = &loyalty_shorthand_cost {
                cost.clone()
            } else {
                parse_compiler_activation_cost(cost_tokens)?
            };
            let reference_imports =
                super::super::util::compiler_activation_cost_reference_imports(&mana_cost);

            let mut extra_effects_ast = inline_effects_ast.clone();
            if effect_sentences.len() > 1 {
                for sentence in &effect_sentences[1..] {
                    if sentence.is_empty() {
                        continue;
                    }
                    let ast = parse_effect_sentence_lexed(sentence)?;
                    extra_effects_ast.extend(ast);
                }
            }

            let mana_tokens = primary_mana.mana_tokens;
            let mana_subject = primary_mana.subject_tokens.map(parse_subject);
            let dynamic_amount = if primary_mana.has_for_each {
                Some(
                    parse_dynamic_cost_modifier_value(mana_tokens)?.ok_or_else(|| {
                        CardTextError::ParseError(format!(
                            "unsupported dynamic mana amount (clause: '{}')",
                            joined_activation_clause_text(primary_sentence)
                        ))
                    })?,
                )
            } else {
                parse_devotion_value_from_add_clause(mana_tokens)?
                    .or_else(|| parse_add_mana_equal_amount_value(mana_tokens))
            };

            let loyalty_timing = if loyalty_shorthand_cost.is_some() {
                ActivationTiming::SorcerySpeed
            } else {
                timing
            };
            let loyalty_restrictions =
                loyalty_additional_restrictions(loyalty_shorthand_cost.is_some());
            let is_loyalty_ability = loyalty_shorthand_cost.is_some();
            let build_additional_restrictions = || {
                let mut restrictions = loyalty_restrictions.clone();
                restrictions.extend(additional_activation_restrictions.clone());
                restrictions
            };
            if primary_mana.requires_general_effect {
                let mut mana_ast = parse_add_mana(mana_tokens, mana_subject)?;
                resolve_activated_mana_x_requirements(
                    &mut mana_ast,
                    primary_sentence,
                    x_defined_by_cost,
                )?;
                let ability = Ability {
                    kind: AbilityKind::Activated(ActivatedAbility {
                        keyword: None,
                        mana_cost,
                        effects: ironsmith_core::ResolutionProgram::default(),
                        choices: vec![],
                        timing: loyalty_timing,
                        is_loyalty_ability,
                        additional_restrictions: build_additional_restrictions(),
                        activation_restrictions: vec![],
                        mana_output: Some(vec![]),
                        activation_condition: mana_activation_condition.clone(),
                        mana_usage_restrictions: mana_usage_restrictions.clone(),
                    }),
                    designations: Default::default(),
                    functional_zones: functional_zones.clone(),
                };
                let mut effects_ast = vec![mana_ast];
                effects_ast.extend(extra_effects_ast);
                return Ok(Some(ParsedAbility {
                    ability: ability.into(),
                    effects_ast: Some(effects_ast),
                    reference_imports: reference_imports.clone(),
                    trigger_spec: None,
                }));
            }

            if let Some(mana) = parse_leaf_fixed_mana_output_tokens(mana_tokens) {
                if dynamic_amount.is_none()
                    && extra_effects_ast.is_empty()
                    && subject_allows_direct_mana_output(&mana_subject)
                {
                    let ability = Ability {
                        kind: AbilityKind::Activated(ActivatedAbility {
                            keyword: None,
                            mana_cost,
                            effects: ironsmith_core::ResolutionProgram::default(),
                            choices: vec![],
                            timing: loyalty_timing,
                            is_loyalty_ability,
                            additional_restrictions: build_additional_restrictions(),
                            activation_restrictions: vec![],
                            mana_output: Some(mana),
                            activation_condition: mana_activation_condition.clone(),
                            mana_usage_restrictions: mana_usage_restrictions.clone(),
                        }),
                        designations: Default::default(),
                        functional_zones: functional_zones.clone(),
                    };
                    return Ok(Some(ParsedAbility {
                        ability: ability.into(),
                        effects_ast: None,
                        reference_imports: ReferenceImports::default(),
                        trigger_spec: None,
                    }));
                }
                let mut mana_ast = parse_add_mana(mana_tokens, mana_subject)?;
                resolve_activated_mana_x_requirements(
                    &mut mana_ast,
                    primary_sentence,
                    x_defined_by_cost,
                )?;
                let ability = Ability {
                    kind: AbilityKind::Activated(ActivatedAbility {
                        keyword: None,
                        mana_cost,
                        effects: ironsmith_core::ResolutionProgram::default(),
                        choices: vec![],
                        timing: loyalty_timing,
                        is_loyalty_ability,
                        additional_restrictions: build_additional_restrictions(),
                        activation_restrictions: vec![],
                        mana_output: Some(vec![]),
                        activation_condition: mana_activation_condition.clone(),
                        mana_usage_restrictions: mana_usage_restrictions.clone(),
                    }),
                    designations: Default::default(),
                    functional_zones: functional_zones.clone(),
                };
                let mut effects_ast = vec![mana_ast];
                effects_ast.extend(extra_effects_ast);
                return Ok(Some(ParsedAbility {
                    ability: ability.into(),
                    effects_ast: Some(effects_ast),
                    reference_imports,
                    trigger_spec: None,
                }));
            }
        }
    }

    // Generic activated ability: parse costs and effects from "<costs>: <effects>"
    let mana_cost = if let Some(cost) = &loyalty_shorthand_cost {
        cost.clone()
    } else {
        parse_compiler_activation_cost(cost_tokens)?
    };
    let effect_tokens_joined = join_sentences_with_period(
        &effect_sentences
            .iter()
            .map(|sentence| sentence.to_vec())
            .collect::<Vec<_>>(),
    );
    if effect_sentences.is_empty()
        && !additional_activation_restrictions.is_empty()
        && inline_effects_ast.is_empty()
    {
        return Ok(Some(ParsedAbility {
            ability: {
                Ability {
                    kind: AbilityKind::Activated(ActivatedAbility {
                        keyword: None,
                        mana_cost,
                        effects: ironsmith_core::ResolutionProgram::default(),
                        choices: vec![],
                        timing,
                        is_loyalty_ability: loyalty_shorthand_cost.is_some(),
                        additional_restrictions: additional_activation_restrictions,
                        activation_restrictions: vec![],
                        mana_output: None,
                        activation_condition: mana_activation_condition.clone(),
                        mana_usage_restrictions,
                    }),
                    designations: Default::default(),
                    functional_zones,
                }
            }
            .into(),
            effects_ast: None,
            reference_imports: ReferenceImports::default(),
            trigger_spec: None,
        }));
    }
    let mut effects_ast = parse_effect_sentences_lexed(&effect_tokens_joined)?;
    effects_ast.extend(inline_effects_ast);
    if effects_ast.is_empty() {
        return Ok(None);
    }
    let reference_imports =
        super::super::util::compiler_activation_cost_reference_imports(&mana_cost);
    if loyalty_shorthand_cost.is_some() {
        timing = ActivationTiming::SorcerySpeed;
        for restriction in loyalty_additional_restrictions(true) {
            let already_present = additional_activation_restrictions.iter().any(|existing| {
                let existing_lower = existing.to_ascii_lowercase();
                let restriction_lower = restriction.to_ascii_lowercase();
                existing.eq_ignore_ascii_case(restriction.as_str())
                    || (existing_lower.matches("once each turn").next().is_some()
                        && restriction_lower.matches("once each turn").next().is_some())
            });
            if !already_present {
                additional_activation_restrictions.push(restriction);
            }
        }
    }

    Ok(Some(ParsedAbility {
        ability: {
            Ability {
                kind: AbilityKind::Activated(ActivatedAbility {
                    keyword: None,
                    mana_cost,
                    effects: ironsmith_core::ResolutionProgram::default(),
                    choices: vec![],
                    timing,
                    is_loyalty_ability: loyalty_shorthand_cost.is_some(),
                    additional_restrictions: additional_activation_restrictions,
                    activation_restrictions: vec![],
                    mana_output: None,
                    activation_condition: mana_activation_condition.clone(),
                    mana_usage_restrictions,
                }),
                designations: Default::default(),
                functional_zones,
            }
        }
        .into(),
        effects_ast: Some(effects_ast),
        reference_imports,
        trigger_spec: None,
    }))
}

pub fn activation_cost_mentions_x(tokens: &[OwnedLexToken]) -> bool {
    activated_line_grammar::parse_activation_cost_x_fact_tokens(tokens).is_some()
}

pub fn resolve_activated_mana_x_requirements(
    effect: &mut EffectAst,
    sentence_tokens: &[OwnedLexToken],
    x_defined_by_cost: bool,
) -> Result<(), CardTextError> {
    let clause_words = ActivationRestrictionCompatWords::new(sentence_tokens).to_word_refs();
    let clause = clause_words.join(" ");
    let x_clause = activated_line_grammar::parse_activated_mana_x_clause_tokens(sentence_tokens);
    if let Some(where_tokens) = x_clause.where_clause_tokens {
        let where_value = parse_value_binding_clause_lexed(where_tokens).ok_or_else(|| {
            CardTextError::ParseError(format!(
                "unsupported where-x clause in mana ability (clause: '{clause}')"
            ))
        })?;
        replace_unbound_x_in_effect_anywhere(effect, &where_value, &clause)?;
    }

    if mana_effect_contains_unbound_x(effect)
        && !x_defined_by_cost
        && !x_clause.removed_counters_this_way
    {
        return Err(CardTextError::ParseError(format!(
            "unresolved X in mana ability without an X activation cost or where-x definition (clause: '{}')",
            clause_words.join(" ")
        )));
    }

    Ok(())
}

pub fn mana_effect_contains_unbound_x(effect: &EffectAst) -> bool {
    match effect {
        EffectAst::SubjectVerb(subject_verb) => match &subject_verb.action {
            SubjectVerbActionAst::Mana(ManaActionAst::AddManaScaled { amount, .. })
            | SubjectVerbActionAst::Mana(ManaActionAst::AddManaAnyColor { amount, .. })
            | SubjectVerbActionAst::Mana(ManaActionAst::AddManaAnyOneColor { amount })
            | SubjectVerbActionAst::Mana(ManaActionAst::AddManaChosenColor { amount, .. })
            | SubjectVerbActionAst::Mana(ManaActionAst::AddManaNotedType { amount, .. })
            | SubjectVerbActionAst::Mana(ManaActionAst::AddManaLostThisWay { amount, .. })
            | SubjectVerbActionAst::Mana(ManaActionAst::AddManaFromLandCouldProduce {
                amount,
                ..
            })
            | SubjectVerbActionAst::Mana(ManaActionAst::AddManaAnyColorAmong { amount, .. })
            | SubjectVerbActionAst::Mana(ManaActionAst::AddManaDraftChosenColors { amount, .. })
            | SubjectVerbActionAst::Mana(ManaActionAst::AddManaCommanderIdentity { amount }) => {
                value_contains_unbound_x(amount)
            }
            SubjectVerbActionAst::Mana(ManaActionAst::AddManaColorsAmong { .. })
            | SubjectVerbActionAst::Mana(ManaActionAst::AddManaEqualToManaCost { .. })
            | SubjectVerbActionAst::Mana(ManaActionAst::AddOneManaAnyColorAmong { .. }) => false,
            _ => false,
        },
        _ => {
            let mut contains_unbound_x = false;
            for_each_nested_effects(effect, true, |nested| {
                if nested.iter().any(mana_effect_contains_unbound_x) {
                    contains_unbound_x = true;
                }
            });
            contains_unbound_x
        }
    }
}

pub fn parse_loyalty_shorthand_activation_cost(
    cost_tokens: &[OwnedLexToken],
) -> Option<ironsmith_core::TotalCost<crate::model::CompilerCost>> {
    match activated_line_grammar::parse_loyalty_shorthand_activation_tokens(cost_tokens)? {
        ActivatedLoyaltyShorthand::Add(0) => {
            Some(ironsmith_core::TotalCost::from_costs(Vec::new()))
        }
        ActivatedLoyaltyShorthand::Add(amount) => {
            Some(ironsmith_core::TotalCost::from_costs(vec![
                crate::model::CompilerCost::PutCounters {
                    counter_type: CounterType::Loyalty,
                    count: amount,
                    filter: None,
                },
            ]))
        }
        ActivatedLoyaltyShorthand::RemoveX => Some(ironsmith_core::TotalCost::from_costs(vec![
            crate::model::CompilerCost::RemoveCounters {
                counter_type: Some(CounterType::Loyalty),
                count: 0,
                filter: None,
                display_x: true,
                dynamic: true,
                single_object: true,
                remove_all: false,
            },
        ])),
        ActivatedLoyaltyShorthand::Remove(amount) => {
            Some(ironsmith_core::TotalCost::from_costs(vec![
                crate::model::CompilerCost::RemoveCounters {
                    counter_type: Some(CounterType::Loyalty),
                    count: amount,
                    filter: None,
                    display_x: false,
                    dynamic: false,
                    single_object: true,
                    remove_all: false,
                },
            ]))
        }
    }
}

pub fn loyalty_additional_restrictions(is_loyalty_shorthand: bool) -> Vec<String> {
    if !is_loyalty_shorthand {
        return Vec::new();
    }
    vec!["Activate only once each turn.".to_string()]
}

pub fn infer_activated_functional_zones_lexed(
    cost_tokens: &[OwnedLexToken],
    effect_sentences: &[&[OwnedLexToken]],
) -> Vec<Zone> {
    crate::grammar::functional_zones::parse_activated_functional_zones_tokens(
        cost_tokens,
        effect_sentences,
    )
}

pub fn parse_activate_only_timing_lexed(tokens: &[OwnedLexToken]) -> Option<ActivationTiming> {
    activated_sentence_parsers::parse_activate_only_timing_lexed(tokens)
}

pub fn flatten_mana_activation_conditions(condition: &PredicateAst, out: &mut Vec<PredicateAst>) {
    match condition {
        PredicateAst::And(left, right) => {
            flatten_mana_activation_conditions(left, out);
            flatten_mana_activation_conditions(right, out);
        }
        _ => out.push(condition.clone()),
    }
}

pub fn rebuild_mana_activation_conditions(conditions: Vec<PredicateAst>) -> Option<PredicateAst> {
    let mut iter = conditions.into_iter();
    let first = iter.next()?;
    Some(iter.fold(first, |acc, next| {
        PredicateAst::And(Box::new(acc), Box::new(next))
    }))
}

pub fn combine_mana_activation_condition(
    base: Option<PredicateAst>,
    timing: ActivationTiming,
) -> Option<PredicateAst> {
    if timing == ActivationTiming::AnyTime {
        return base;
    }
    merge_mana_activation_conditions(base, PredicateAst::ActivationTiming(timing))
}

pub fn merge_mana_activation_conditions(
    base: Option<PredicateAst>,
    condition: PredicateAst,
) -> Option<PredicateAst> {
    let mut conditions: Vec<PredicateAst> = Vec::new();
    if let Some(base) = base {
        flatten_mana_activation_conditions(&base, &mut conditions);
    }
    if !conditions.contains(&condition) {
        conditions.push(condition);
    }
    rebuild_mana_activation_conditions(conditions)
}

pub fn is_activate_only_restriction_sentence(tokens: &[OwnedLexToken]) -> bool {
    activated_sentence_parsers::is_activate_only_restriction_sentence_lexed(tokens)
}

pub fn is_activate_only_restriction_sentence_lexed(tokens: &[OwnedLexToken]) -> bool {
    activated_sentence_parsers::is_activate_only_restriction_sentence_lexed(tokens)
}

pub fn parse_mana_usage_restriction_sentence_lexed(
    tokens: &[OwnedLexToken],
) -> Option<crate::model::compiler_semantic::CompilerManaUsageRestriction> {
    activated_sentence_parsers::parse_mana_usage_restriction_sentence_lexed(tokens)
}

pub fn is_any_player_may_activate_sentence_lexed(tokens: &[OwnedLexToken]) -> bool {
    activated_sentence_parsers::is_any_player_may_activate_sentence_lexed(tokens)
}

pub fn is_trigger_only_restriction_sentence(tokens: &[OwnedLexToken]) -> bool {
    activated_sentence_parsers::is_trigger_only_restriction_sentence_lexed(tokens)
}

pub fn is_trigger_only_restriction_sentence_lexed(tokens: &[OwnedLexToken]) -> bool {
    activated_sentence_parsers::is_trigger_only_restriction_sentence_lexed(tokens)
}

pub fn parse_triggered_times_each_turn_lexed(tokens: &[OwnedLexToken]) -> Option<u32> {
    activated_sentence_parsers::parse_triggered_times_each_turn_lexed(tokens)
}

pub fn parse_named_number(word: &str) -> Option<u32> {
    parse_cardinal_u32(word)
}

pub fn parse_activation_cost(
    tokens: &[OwnedLexToken],
) -> Result<ironsmith_core::TotalCost<crate::model::CompilerCost>, CardTextError> {
    parse_compiler_activation_cost(tokens)
}

pub fn parse_compiler_activation_cost(
    tokens: &[OwnedLexToken],
) -> Result<ironsmith_core::TotalCost<crate::model::CompilerCost>, CardTextError> {
    if let Some(cost) =
        super::keyword_action_costs::parse_single_graveyard_bottom_library_compiler_payment(tokens)
    {
        return Ok(cost);
    }
    if let Some(cost) = parse_aggregate_tap_cost(tokens)? { return Ok(cost); }
    let cst = parse_activation_cost_tokens(tokens)?;
    Ok(crate::semantic_assembly::assemble_activation_cost(&cst)?.to_core_total_cost())
}

pub fn parse_devotion_value_from_add_clause(
    tokens: &[OwnedLexToken],
) -> Result<Option<Value>, CardTextError> {
    let words = crate::lexer::token_word_refs(tokens);
    activated_line_grammar::parse_activated_devotion_value_tokens(tokens).map_err(|error| {
        let detail = match error {
            ActivatedDevotionParseError::UnsupportedPlayer => {
                "unsupported devotion player in clause".to_string()
            }
            ActivatedDevotionParseError::MissingColorAfterDevotion => {
                "missing color after devotion clause".to_string()
            }
            ActivatedDevotionParseError::MissingColor => "missing devotion color".to_string(),
            ActivatedDevotionParseError::UnsupportedColor(color) => {
                format!("unsupported devotion color '{color}'")
            }
        };
        CardTextError::ParseError(format!("{detail} (clause: '{}')", words.join(" ")))
    })
}

pub fn color_from_color_set(colors: ColorSet) -> Option<crate::color::Color> {
    let mut found = None;
    for color in [
        crate::color::Color::White,
        crate::color::Color::Blue,
        crate::color::Color::Black,
        crate::color::Color::Red,
        crate::color::Color::Green,
    ] {
        if colors.intersection(ColorSet::from_color(color)).count() > 0 {
            if found.is_some() {
                return None;
            }
            found = Some(color);
        }
    }
    found
}

#[cfg(test)]
pub fn parse_activation_condition_lexed(tokens: &[OwnedLexToken]) -> Option<PredicateAst> {
    activated_sentence_parsers::parse_activation_condition_lexed(tokens)
}

pub fn parse_cardinal_u32(word: &str) -> Option<u32> {
    let token = OwnedLexToken::word(word.to_string(), TextSpan::synthetic());
    parse_number(&[token]).map(|(value, _)| value)
}

pub fn parse_enters_prepared_line(
    tokens: &[OwnedLexToken],
) -> Result<Option<StaticAbility>, CardTextError> {
    Ok(
        activated_line_grammar::parse_enters_prepared_line_shape(tokens)
            .then(StaticAbility::enters_prepared_ability),
    )
}

/// "This creature enters tapped if it's not your turn." / "... unless it's
/// your turn." (Eddymurk Crab): a fixed turn condition gates the tapped entry.
fn parse_enters_tapped_turn_condition_line(tokens: &[OwnedLexToken]) -> Option<StaticAbility> {
    use crate::grammar::anthem_grants::FixedStaticConditionKind;

    let marker = tokens
        .iter()
        .position(|token| token.matches_any_word(&["if", "unless"]))?;
    let unless = tokens[marker].is_word("unless");
    let head = crate::lexer::trim_lexed_commas(&tokens[..marker]);
    if !matches!(
        activated_line_grammar::parse_enters_tapped_line_shape(head),
        EntersTappedLineShape::EntersTapped
    ) {
        return None;
    }
    let condition_tokens = crate::lexer::trim_lexed_commas(&tokens[marker + 1..]);
    let condition_tokens = condition_tokens
        .split_last()
        .filter(|(last, _)| last.kind == crate::lexer::TokenKind::Period)
        .map(|(_, rest)| rest)
        .unwrap_or(condition_tokens);
    // The runtime ability states the condition under which the permanent
    // enters untapped; "tapped if it's not your turn" is "unless your turn".
    let condition =
        match crate::grammar::anthem_grants::parse_fixed_static_condition_kind(condition_tokens) {
            Some(FixedStaticConditionKind::NotYourTurn) => {
                if unless {
                    PredicateAst::Not(Box::new(PredicateAst::YourTurn))
                } else {
                    PredicateAst::YourTurn
                }
            }
            Some(FixedStaticConditionKind::YourTurn) => {
                if unless {
                    PredicateAst::YourTurn
                } else {
                    PredicateAst::Not(Box::new(PredicateAst::YourTurn))
                }
            }
            _ => {
                // "unless your opponents control eight or more lands" (Turbulent
                // Fen): any static condition clause the anthem grammar reads.
                // Lines the dedicated unless-rule already recognizes ("unless you
                // control a black permanent", Spymaster's Vault) stay with it, or
                // the registry would see two readings.
                if unless
                    && matches!(
                        crate::keyword_static::parse_conditional_enters_tapped_unless_line(tokens),
                        Ok(Some(_))
                    )
                {
                    return None;
                }
                let predicate =
                    crate::keyword_static::parse_static_condition_clause(condition_tokens).ok()?;
                if unless {
                    predicate
                } else {
                    PredicateAst::Not(Box::new(predicate))
                }
            }
        };
    // "This <type> enters tapped": the head the enters-tapped shape matched
    // (an exact source subject), as the plain enters-tapped line reads it.
    let head_words = crate::lexer::token_word_refs(head);
    if let [subject @ .., "enters", "tapped"] = head_words.as_slice()
        && (subject == ["this"] || crate::util::this_source_surface_for_words(subject).is_some())
    {
        crate::word_claims::claim_words(&head_words);
    }
    // "enters tapped if it's not your turn": the gate is the same YourTurn
    // condition as "unless it's your turn"; keep the authored negated-if.
    let if_not_surface = !unless
        && matches!(
            crate::grammar::anthem_grants::parse_fixed_static_condition_kind(condition_tokens),
            Some(FixedStaticConditionKind::NotYourTurn)
        );
    // The "if"/"unless" the entry was split from its condition at.
    crate::word_claims::claim_tokens(&tokens[marker..=marker]);
    let display = crate::lexer::render_token_slice(tokens);
    Some(if if_not_surface {
        StaticAbility::enters_tapped_if_not_condition(condition, display)
    } else {
        StaticAbility::enters_tapped_unless_condition(condition, display)
    })
}

pub fn parse_enters_tapped_line(
    tokens: &[OwnedLexToken],
) -> Result<Option<StaticAbility>, CardTextError> {
    if let Some(ability) = parse_enters_tapped_turn_condition_line(tokens) {
        return Ok(Some(ability));
    }
    let clause = joined_activation_clause_text(tokens);
    match activated_line_grammar::parse_enters_tapped_line_shape(tokens) {
        EntersTappedLineShape::NoMatch
        | EntersTappedLineShape::NegatedUntap
        | EntersTappedLineShape::AttackingVariant => Ok(None),
        EntersTappedLineShape::EntersTapped => {
            // "This <type> enters tapped.": the source subject, its entry
            // and the tapped status. Only an exact source subject is read;
            // other words between "this" and "enters" stay unread.
            let words = crate::lexer::token_word_refs(tokens);
            if let [subject @ .., "enters", "tapped"]
                | [subject @ .., "enters", "the", "battlefield", "tapped"] = words.as_slice()
                && (subject == ["this"]
                    || crate::util::this_source_surface_for_words(subject).is_some())
            {
                crate::word_claims::claim_words(&words);
            }
            Ok(Some(StaticAbility::enters_tapped_ability()))
        }
        EntersTappedLineShape::MixedNegatedUntap => Err(CardTextError::ParseError(format!(
            "unsupported mixed enters-tapped and negated-untap clause (clause: '{clause}')"
        ))),
        EntersTappedLineShape::UnsupportedTrailing => Err(CardTextError::ParseError(format!(
            "unsupported trailing enters-tapped clause (clause: '{clause}')"
        ))),
    }
}

#[path = "activated_line_core/typed_cost_modifiers.rs"]
mod typed_cost_modifiers;
#[path = "activated_line_core/activation_kind_costs.rs"]
mod activation_kind_costs;

pub fn parse_cost_reduction_line(
    tokens: &[OwnedLexToken],
) -> Result<Option<StaticAbility>, CardTextError> {
    let parsed = parse_cost_reduction_line_any(tokens)?;
    // "This spell costs ... less to cast ..." reduces only this spell's own
    // cost (ThisSpellCostReduction, read by the spell-cost modifier owner). A
    // generic spell-filter reduction is not a reading of that subject.
    if crate::lexer::parser_token_word_refs(tokens).starts_with(&["this", "spell"])
        && parsed.is_some()
        && matches!(crate::keyword_static::parse_spells_cost_modifier_line(tokens), Ok(Some(_)))
    {
        return Ok(None);
    }
    Ok(parsed)
}

fn parse_cost_reduction_line_any(
    tokens: &[OwnedLexToken],
) -> Result<Option<StaticAbility>, CardTextError> {
    if let Some(ability) = activation_kind_costs::parse(tokens)? { return Ok(Some(ability)); }
    if let Some(ability) = typed_cost_modifiers::parse(tokens)? { return Ok(Some(ability)); }
    let this_ability = matches!(
        activated_line_grammar::parse_cost_reduction_line_head_tokens(tokens),
        Some(CostReductionLineHead::ThisAbility { .. })
    );
    let parsed = parse_cost_reduction_line_inner(tokens)?;
    // CR 602.2b: "This ability costs ... less" applies only to the activated
    // ability printed with it, not to every activated ability of the source.
    // Lowering binds the ability index of the preceding activated ability.
    Ok(parsed.map(|ability| {
        if this_ability {
            ability.with_activated_ability_cost_condition(
                crate::static_abilities::ActivatedAbilityCostCondition::ThisAbility {
                    ability_index: None,
                },
            )
        } else {
            ability
        }
    }))
}

fn parse_cost_reduction_line_inner(
    tokens: &[OwnedLexToken],
) -> Result<Option<StaticAbility>, CardTextError> {
    let line_words = crate::lexer::token_word_refs(tokens);
    let Some(head) = activated_line_grammar::parse_cost_reduction_line_head_tokens(tokens) else {
        return Ok(None);
    };

    match head {
        CostReductionLineHead::ThisCost {
            amount_tokens,
            diagnostic_amount_word,
            diagnostic_tail,
        } => {
            let parsed_amount = parse_cost_modifier_amount(amount_tokens);
            let (amount_value, used) = parsed_amount.clone().unwrap_or((Value::Fixed(1), 0));
            let amount_fixed = if let Value::Fixed(value) = amount_value {
                value
            } else {
                1
            };
            let remaining_tokens = amount_tokens.get(used..).unwrap_or_default();
            if activated_line_grammar::parse_this_cost_reduction_remainder_tokens(remaining_tokens)
                == ThisCostReductionRemainder::ForEach
                && let Some(dynamic) = parse_dynamic_cost_modifier_value(
                    // "... This effect can't reduce the amount of mana this
                    // spell costs by more than {5}." (Valiant Changeling): the
                    // cap sentence is the line's reduction cap, not the count.
                    crate::keyword_static::cost_reduction_cap_sentence_start(remaining_tokens)
                        .map_or(remaining_tokens, |start| &remaining_tokens[..start]),
                )?
            {
                if let Some(start) =
                    crate::keyword_static::cost_reduction_cap_sentence_start(remaining_tokens)
                {
                    crate::word_claims::claim_tokens(&remaining_tokens[start..]);
                }
                let reduction = scale_dynamic_cost_modifier_value(dynamic, amount_fixed);
                return Ok(Some(StaticAbility::new(
                    crate::static_abilities::ThisSpellCostReduction::new(
                        reduction,
                        crate::static_abilities::ThisSpellCostCondition::Always,
                    ),
                )));
            }

            let amount_text = if diagnostic_amount_word.chars().all(|ch| ch.is_ascii_digit()) {
                format!("{{{diagnostic_amount_word}}}")
            } else {
                diagnostic_amount_word.to_string()
            };
            let text = format!("This cost is reduced by {amount_text} {diagnostic_tail}");
            Err(CardTextError::ParseError(format!(
                "unsupported cost-reduction static clause (clause: '{text}')"
            )))
        }
        CostReductionLineHead::ActivatedAbilitiesOf {
            subject_tokens,
            amount_tokens,
        } => {
            let mut filter = parse_object_filter(subject_tokens, false).map_err(|_| {
                CardTextError::ParseError(format!(
                    "unsupported activated-ability cost reduction subject (clause: '{}')",
                    line_words.join(" ")
                ))
            })?;
            if filter.zone.is_none() {
                filter.zone = Some(Zone::Battlefield);
            }

            let Some((amount_value, used)) = parse_cost_modifier_amount(amount_tokens) else {
                return Ok(None);
            };
            let reduction = match amount_value {
                Value::Fixed(value) if value > 0 => value as u32,
                _ => {
                    return Err(CardTextError::ParseError(format!(
                        "unsupported activated-ability cost reduction amount (clause: '{}')",
                        line_words.join(" ")
                    )));
                }
            };
            let Some(remainder) =
                activated_line_grammar::parse_activated_abilities_reduction_remainder_tokens(
                    &amount_tokens[used..],
                )
            else {
                return Ok(None);
            };
            if remainder != ActivatedAbilitiesReductionRemainder::Unbounded {
                // "This effect can't reduce the mana in that cost to less than
                // one mana" is read here as the reduction's floor.
                crate::word_claims::claim_tokens(&amount_tokens[used..]);
            }
            let (minimum_total_mana, uses_ability_activation_cost_surface) = match remainder {
                ActivatedAbilitiesReductionRemainder::Unbounded => (None, false),
                ActivatedAbilitiesReductionRemainder::MinimumOneMana => (Some(1), false),
                ActivatedAbilitiesReductionRemainder::MinimumOneManaAbilityActivationCost => {
                    (Some(1), true)
                }
            };
            let subject = render_token_slice(subject_tokens);
            let mut display =
                format!("Activated abilities of {subject} cost {{{reduction}}} less to activate");
            if uses_ability_activation_cost_surface {
                display.push_str(
                    ". This effect can't reduce the mana in that ability's activation cost to less than one mana",
                );
            }
            Ok(Some(
                StaticAbility::reduce_activated_ability_costs_with_display(
                    filter,
                    reduction,
                    minimum_total_mana,
                    display,
                ),
            ))
        }
        CostReductionLineHead::ThisAbility { amount_tokens } => {
            let Some((amount_value, used)) = parse_cost_modifier_amount(amount_tokens) else {
                return Ok(None);
            };
            let reduction = match amount_value {
                Value::Fixed(value) if value > 0 => value as u32,
                _ => {
                    return Err(CardTextError::ParseError(format!(
                        "unsupported activated-ability cost reduction amount (clause: '{}')",
                        line_words.join(" ")
                    )));
                }
            };
            let tail_tokens = trim_commas(&amount_tokens[used..]);
            match activated_line_grammar::parse_this_ability_reduction_remainder_tokens(
                &tail_tokens,
            ) {
                ThisAbilityReductionRemainder::Unconditional => {
                    Ok(Some(StaticAbility::reduce_activated_ability_costs(
                        ObjectFilter::source(),
                        reduction,
                        None,
                    )))
                }
                ThisAbilityReductionRemainder::Targets {
                    count_and_filter_tokens,
                } => {
                    let (count, used) = parse_number(count_and_filter_tokens).ok_or_else(|| {
                        CardTextError::ParseError(format!(
                            "unsupported activated-ability target condition count (clause: '{}')",
                            line_words.join(" ")
                        ))
                    })?;
                    let mut filter = parse_object_filter(&count_and_filter_tokens[used..], false)
                        .map_err(|_| {
                        CardTextError::ParseError(format!(
                            "unsupported activated-ability target condition filter (clause: '{}')",
                            line_words.join(" ")
                        ))
                    })?;
                    if filter.zone.is_none() {
                        filter.zone = Some(Zone::Battlefield);
                    }
                    // "less to activate if it targets": the condition's words.
                    crate::word_claims::claim_tokens(&tail_tokens);
                    Ok(Some(
                        StaticAbility::reduce_activated_ability_costs_if_targets(
                            ObjectFilter::source(),
                            reduction,
                            crate::static_abilities::ActivatedAbilityCostCondition::TargetsExactly {
                                count: count as usize,
                                filter,
                            },
                            None,
                        ),
                    ))
                }
                ThisAbilityReductionRemainder::ForEach { filter_tokens } => {
                    if crate::lexer::parser_token_word_refs(filter_tokens)
                        == ["color", "of", "the", "creature", "it", "targets"]
                    {
                        crate::word_claims::claim_tokens(filter_tokens);
                        let mut ability =
                            StaticAbility::reduce_activated_ability_costs_with_display(
                                ObjectFilter::source(),
                                reduction,
                                None,
                                format!(
                                    "This ability costs {{{reduction}}} less to activate for each color of the creature it targets"
                                ),
                            );
                        if let ironsmith_core::StaticAbilityPayload::ActivatedAbilityCostReduction { multiplier, .. } = &mut ability.payload {
                            *multiplier = Some(Value::ColorsOf(Box::new(crate::target::ChooseSpec::target(
                                crate::target::ChooseSpec::Object(ObjectFilter::creature()),
                            ))));
                        }
                        return Ok(Some(ability));
                    }
                    // The tail is a count, read by the same grammar as the
                    // spell-side "for each" modifiers (CR 602.2b, 601.2f):
                    // counters on an object, counters on a player, party
                    // size and turn history are values, not object filters.
                    let dynamic = parse_dynamic_cost_modifier_value(&tail_tokens)?;
                    if let Some(Value::BasicLandTypesAmong(lands_filter)) = dynamic {
                        return Ok(Some(
                            StaticAbility::reduce_activated_ability_costs_for_each_basic_land_type(
                                ObjectFilter::source(),
                                reduction,
                                lands_filter,
                                None,
                            ),
                        ));
                    }
                    if let Some(value) = dynamic
                        && !matches!(value.unhinted(), Value::Count(_))
                    {
                        let mut ability =
                            StaticAbility::reduce_activated_ability_costs_with_display(
                                ObjectFilter::source(),
                                reduction,
                                None,
                                format!(
                                    "This ability costs {{{reduction}}} less to activate for each {}",
                                    render_token_slice(filter_tokens)
                                        .trim()
                                        .trim_end_matches('.')
                                ),
                            );
                        if let ironsmith_core::StaticAbilityPayload::ActivatedAbilityCostReduction { multiplier, .. } = &mut ability.payload {
                            *multiplier = Some(value);
                        }
                        return Ok(Some(ability));
                    }
                    let mut per_filter = crate::keyword_static::parse_complete_cost_count_filter(
                        filter_tokens,
                    )?
                    .ok_or_else(|| {
                        CardTextError::ParseError(format!(
                            "unsupported activated-ability cost reduction tail (clause: '{}')",
                            line_words.join(" ")
                        ))
                    })?;
                    if per_filter.zone.is_none() {
                        per_filter.zone = Some(Zone::Battlefield);
                    }
                    Ok(Some(
                        StaticAbility::reduce_activated_ability_costs_for_each(
                            ObjectFilter::source(),
                            reduction,
                            per_filter,
                            None,
                        ),
                    ))
                }
                ThisAbilityReductionRemainder::UnsupportedCondition => {
                    Err(CardTextError::ParseError(format!(
                        "unsupported activated-ability cost reduction condition (clause: '{}')",
                        line_words.join(" ")
                    )))
                }
                ThisAbilityReductionRemainder::NotReduction => Ok(None),
            }
        }
        CostReductionLineHead::ThisSpell { amount_tokens } => {
            let parsed_amount = parse_cost_modifier_amount(amount_tokens);
            let (amount_value, used) = parsed_amount.clone().unwrap_or((Value::Fixed(1), 0));
            let amount_fixed = if let Value::Fixed(value) = amount_value {
                value
            } else {
                1
            };
            let remaining_tokens = &amount_tokens[used..];
            let remainder = activated_line_grammar::parse_this_spell_reduction_remainder_tokens(
                remaining_tokens,
            );
            if remainder == ThisSpellReductionRemainder::NotReduction {
                return Ok(None);
            }
            // The count stops before a cap sentence (Valiant Changeling). This
            // reading doesn't apply the cap, so it leaves those words unclaimed.
            if let Some(dynamic) = parse_dynamic_cost_modifier_value(
                crate::keyword_static::cost_reduction_cap_sentence_start(remaining_tokens)
                    .map_or(remaining_tokens, |start| &remaining_tokens[..start]),
            )? {
                let reduction =
                    crate::model::CompilerCostReduction::new(ObjectFilter::default(), dynamic);
                return Ok(Some(StaticAbility::new(reduction)));
            }
            if parsed_amount.is_none() {
                return Ok(None);
            }
            if remainder == ThisSpellReductionRemainder::CardTypesInGraveyard {
                if amount_fixed != 1 {
                    return Ok(None);
                }
                let reduction = crate::effect::Value::CardTypesInGraveyard(PlayerFilter::You);
                let cost_reduction =
                    crate::model::CompilerCostReduction::new(ObjectFilter::default(), reduction);
                return Ok(Some(StaticAbility::new(cost_reduction)));
            }
            Ok(None)
        }
    }
}

pub fn scale_dynamic_cost_modifier_value(dynamic: Value, multiplier: i32) -> Value {
    if multiplier <= 0 {
        return Value::Fixed(0);
    }
    if multiplier == 1 {
        return dynamic;
    }
    match dynamic {
        Value::Count(filter) => Value::CountScaled(filter, multiplier),
        Value::CountScaled(filter, factor) => Value::CountScaled(filter, factor * multiplier),
        other => {
            let mut scaled = other.clone();
            for _ in 1..multiplier {
                scaled = Value::Add(Box::new(scaled), Box::new(other.clone()));
            }
            scaled
        }
    }
}

pub fn parse_all_creatures_able_to_block_source_line(
    tokens: &[OwnedLexToken],
) -> Result<Option<StaticAbilityAst>, CardTextError> {
    let words = normalize_cant_word_refs(tokens);
    if activated_line_grammar::parse_activated_block_requirement_words(&words)
        == Some(ActivatedBlockRequirement::AllCreaturesBlockSource)
    {
        return Ok(Some(StaticAbilityAst::Static(StaticAbility::restriction(
            crate::effect::Restriction::must_block_specific_attacker(
                ObjectFilter::creature(),
                ObjectFilter::source(),
            ),
            "All creatures able to block this creature do so".to_string(),
        ))));
    }
    Ok(None)
}

pub fn parse_source_must_be_blocked_if_able_line(
    tokens: &[OwnedLexToken],
) -> Result<Option<StaticAbility>, CardTextError> {
    let words = normalize_cant_word_refs(tokens);
    if activated_line_grammar::parse_activated_block_requirement_words(&words)
        == Some(ActivatedBlockRequirement::SourceMustBeBlocked)
    {
        return Ok(Some(StaticAbility::restriction(
            crate::effect::Restriction::must_be_blocked(ObjectFilter::source()),
            "this creature must be blocked if able".to_string(),
        )));
    }
    Ok(None)
}

#[cfg(test)]
mod intrinsic_activation_surcharge_tests {
    use super::*;
    #[test]
    fn own_dynamic_surcharge_is_price_not_a_resolving_effect_or_global_static() {
        let tokens=crate::lexer::lex_line("{1}: Put a +1/+1 counter on this permanent. This ability costs {1} more to activate for each +1/+1 counter on this permanent. Activate only as a sorcery.",0).unwrap();
        let parsed=parse_activated_line(&tokens).unwrap().unwrap();
        let crate::model::CompilerAbilityKindCore::Activated(ability)=parsed.kind() else{panic!()};
        assert_eq!(ability.mana_cost.costs().len(),2);
        assert!(ability.mana_cost.costs().iter().any(|cost|matches!(cost,crate::model::CompilerCost::DynamicMana(dynamic) if matches!(dynamic.additional_generic.as_ref().map(crate::effect::Value::unhinted),Some(crate::effect::Value::CountersOn(_,Some(crate::object::CounterType::PlusOnePlusOne))|crate::effect::Value::CountersOnSource(crate::object::CounterType::PlusOnePlusOne))))));
        assert_eq!(parsed.effects_ast.as_ref().unwrap().len(),1,"the own surcharge must never execute as an effect");
    }
}

/// Read a tap payment's aggregate bound independently of its cast/activation
/// permission. Selection and tapping remain existing validated cost effects.
pub(crate) fn parse_aggregate_tap_cost(tokens: &[OwnedLexToken]) -> Result<Option<ironsmith_core::TotalCost<crate::model::CompilerCost>>, CardTextError> {
    let tokens = crate::util::trim_edge_punctuation_tokens(tokens);
    let view = crate::lexer::TokenWordView::new(tokens);
    let words = view.word_refs();
    if words.first() != Some(&"tap") { return Ok(None); }
    let (prefix, minimum) = if words.get(1..3) == Some(&["any", "number"]) { (3, 0) }
        else if words.get(1..4) == Some(&["one", "or", "more"]) { (4, 1) }
        else { return Ok(None); };
    let Some(total) = words.windows(3).position(|part| part == ["with", "total", "power"]) else { return Ok(None); };
    if total <= prefix || words.len() != total + 6 || !matches!(&words[total + 4..], ["or", "more" | "greater"]) { return Ok(None); }
    let Some(amount) = crate::util::parse_number_word_u32(words[total + 3]).and_then(|amount| i32::try_from(amount).ok()) else { return Ok(None); };
    let mut start = prefix;
    if words.get(start) == Some(&"of") { start += 1; }
    if start >= total { return Ok(None); }
    let starts = view.token_start_indices();
    let mut filter = crate::object_filters::parse_object_filter(&tokens[starts[start]..starts[total]], false)?;
    if filter.zone.is_some_and(|zone| zone != crate::zone::Zone::Battlefield) { return Ok(None); }
    filter.zone = Some(crate::zone::Zone::Battlefield);
    filter.untapped = true;
    let tag = crate::tag::declared_key(format!("aggregate_tap_payment_{}", crate::lexer::render_token_slice(tokens)));
    let count = crate::effect::ChoiceCount { min: minimum, max: None, ..crate::effect::ChoiceCount::any_number() };
    let choose = EffectAst::ObjectChoices(crate::cards::builders::ObjectChoiceEffectAst::ChooseObjectsWithAggregateConstraint {
        filter, count, player: PlayerAst::You, tag: tag.clone(),
        constraint: crate::effect::ChoiceAggregateConstraint::at_least(crate::effect::ChoiceAggregateMetric::Power, amount),
    });
    let tap = EffectAst::subject_verb_tap_all(ObjectFilter::tagged(tag));
    crate::word_claims::claim_tokens(&tokens[..starts[start]]);
    crate::word_claims::claim_tokens(&tokens[starts[total]..]);
    Ok(Some(ironsmith_core::TotalCost::from_cost(crate::model::CompilerCost::ValidatedEffect(Box::new(EffectAst::Sequence { effects: vec![choose, tap] })))))
}
