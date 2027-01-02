use super::*;
use crate::cards::builders::ConditionalEffectAst;
use crate::cards::builders::DelayedEffectAst;
use crate::cards::builders::SourcePredicateAst;

pub(super) fn parse_day_night_starts_day_static_chunk(tokens: &[OwnedLexToken]) -> Option<LineAst> {
    let rendered = render_token_slice(tokens);
    semantic_grammar::parse_day_night_starts_day_tokens(tokens).map(|_| {
        LineAst::StaticAbilities(vec![crate::cards::builders::StaticAbilityAst::Static(
            StaticAbility::rule_fallback_text(rendered.trim().trim_end_matches('.').to_string()),
        )])
    })
}

/// "You may pay {0} rather than pay the equip cost of the first equip ability
/// you activate each turn" (and its cycling / power-up siblings): the
/// replacement mana price applies only to the first activation of that
/// keyword ability kind by the controller each turn (CR 118.9, 602.2b), and
/// only during the controller's turns for "during each of your turns".
fn first_keyword_cost_alternative_ability(
    tokens: &[OwnedLexToken],
    display: String,
) -> Result<StaticAbility, CardTextError> {
    use crate::static_abilities::ActivatedAbilityCostCondition;
    let shape = semantic_grammar::parse_first_keyword_cost_alternative_tokens(tokens)
        .ok_or_else(|| {
            CardTextError::ParseError(format!(
                "unsupported first-activation cost alternative (clause: '{}')",
                render_token_slice(tokens).trim()
            ))
        })?;
    let replacement = crate::activation_and_restrictions::activated_line_core::parse_compiler_activation_cost(
        shape.replacement_cost_tokens,
    )?;
    if replacement.has_non_mana_costs() {
        return Err(CardTextError::ParseError(format!(
            "unsupported non-mana first-activation cost alternative (clause: '{}')",
            render_token_slice(tokens).trim()
        )));
    }
    let mana = replacement
        .mana_cost()
        .cloned()
        .unwrap_or_else(crate::mana::ManaCost::new);
    let ability = StaticAbility::replace_activated_ability_mana_cost(
        crate::target::ObjectFilter::default(),
        mana,
        display,
    )
    .with_activated_ability_cost_condition(ActivatedAbilityCostCondition::Keyword(shape.keyword))
    .with_activated_ability_cost_condition(ActivatedAbilityCostCondition::Activator(
        crate::target::PlayerFilter::You,
    ))
    .with_activated_ability_cost_condition(
        ActivatedAbilityCostCondition::FirstKeywordAbilityThisTurn {
            keyword: shape.keyword,
            during_your_turn: shape.your_turns_only,
        },
    );
    Ok(ability)
}

pub fn parse_static_line(
    info: LineInfo,
    parse_tokens: &[OwnedLexToken],
    chosen_option: Option<&ChosenOptionContext>,
) -> Result<LineAst, CardTextError> {
    parse_static_line_impl(
        &RewriteStaticLine {
            info,
            parse_tokens: parse_tokens.to_vec(),
            chosen_option: chosen_option.cloned(),
        },
        parse_tokens,
    )
}

use crate::recognition::ParseOutcome;
#[path = "lines_ability/static_line_readings.rs"]
mod static_line_readings;

#[path = "lines_ability/optional_tap_power_cost.rs"]
mod optional_tap_power_cost;

pub(crate) fn parse_optional_tap_power_granted_policy(tokens:&[OwnedLexToken])->Result<Option<StaticAbility>,CardTextError>{
    optional_tap_power_cost::read_granted_policy(tokens)
}

pub(crate) fn parse_optional_payment_modifier_program(tokens: &[OwnedLexToken]) -> Result<Option<LineAst>, CardTextError> {
    optional_tap_power_cost::read(tokens)
}

pub(crate) fn parse_descriptive_static_program(parse_tokens: &[OwnedLexToken]) -> Result<Option<LineAst>, CardTextError> {
    if let Some(parsed) = parse_optional_payment_modifier_program(parse_tokens)? { return Ok(Some(parsed)); }
    let prose = render_token_slice(parse_tokens).to_ascii_lowercase();
    if matches!(prose.trim_end_matches('.').trim(), "you may pair this creature with another unpaired creature when either enters. they remain paired for as long as you control both of them" | "you may pair creatures using this ability. whenever this creature or another creature enters under your control, if this creature and an eligible other creature are both unpaired creatures you control, you may pair them. if this creature entered, choose another unpaired creature you control; otherwise pair it only with the creature that entered. they remain paired until either leaves the battlefield, stops being a creature, or stops being under your control. pairing doesn't target") {
        crate::word_claims::claim_tokens(parse_tokens);
        let trigger = TriggerSpec::EntersBattlefield { filter: ObjectFilter::creature().you_control(), cause_filter: None, origin_condition: None, during_turn: None };
        return Ok(Some(LineAst::Ability(ParsedAbility {
            ability: Box::new(ironsmith_core::Ability {
                kind: ironsmith_core::AbilityKind::Triggered(ironsmith_core::TriggeredAbility {
                    trigger,
                    effects: ironsmith_core::ResolutionProgram::from_effects(vec![EffectAst::subject_verb(
                        crate::model::ast::SubjectVerbRoleAst::Actor, PlayerAst::You,
                        crate::model::ast::SubjectVerbActionAst::KeywordActions(crate::model::ast::KeywordActionAst::PairUnpairedCreatures))]),
                    choices: Vec::new(), intervening_if: Some(PredicateAst::UnpairedCreaturesCanPair), presentation_label: None,
                }),
                designations: Default::default(),
                functional_zones: vec![Zone::Battlefield],
            }), effects_ast: None, reference_imports: Default::default(), trigger_spec: None,
        })));
    }
    if let Some(rest) = prose.strip_prefix("you may cast this spell any time you could cast an instant by sacrificing ")
        && let Some((quality, rest)) = rest.split_once(" and paying the difference in mana costs between this and the sacrificed ")
        && let Some(repeated) = rest.strip_suffix(". mana cost includes color.").or_else(|| rest.strip_suffix(". mana cost includes color"))
        && quality.strip_prefix("a ").or_else(|| quality.strip_prefix("an ")) == Some(repeated) {
        // Read the sacrificed object from its original tokens, leaving
        // the repeated quality (checked above) in the timing/price frame.
        let Some(start) = parse_tokens.iter().position(|token| token.matches_word("sacrificing")) else { return Ok(None); };
        let Some(end) = (start + 1..parse_tokens.len()).find(|&index| {
            parse_tokens[index].matches_word("and")
                && render_token_slice(&parse_tokens[start + 1..index]).eq_ignore_ascii_case(quality)
        }) else { return Ok(None); };
        let mut payment = parse_tokens[start..end].to_vec();
        payment[0].replace_word("sacrifice");
        let cost = crate::activation_and_restrictions::parse_compiler_activation_cost(&payment)?;
        crate::word_claims::claim_tokens(&parse_tokens[..=start]);
        crate::word_claims::claim_tokens(&parse_tokens[end..]);
        let kind = crate::cost::OptionalCostKind::SacrificeManaCostReduction;
        return Ok(Some(LineAst::OptionalCost(crate::model::CompilerOptionalCost {
            reference: crate::cost::OptionalCostRef::new(kind.clone()),
            kind, source_label: render_token_slice(parse_tokens), cost,
            repeatable: false, returns_to_hand: false, provenance: None,
        })));
    }
    Ok(None)
}

pub(super) fn parse_static_line_impl(
    line: &RewriteStaticLine,
    parse_tokens: &[OwnedLexToken],
) -> Result<LineAst, CardTextError> {
    if let Some(parsed) = parse_descriptive_static_program(parse_tokens)? { return Ok(parsed); }
    crate::clause_support::validate_protection_static_line(parse_tokens)?;
    let chosen_option = line.chosen_option.as_ref();
    // A pronoun continuation of an attached subject owns the complete line.
    // Read it before broad static leaves can claim a later loss clause and
    // turn the carried subject into an unrestricted permanent filter.
    if let Some(abilities) =
        crate::keyword_static::parse_carried_attached_subject_line(parse_tokens)?
    {
        return wrap_chosen_option_static_chunk(LineAst::StaticAbilities(abilities), chosen_option);
    }

    if parse_tokens.first().is_some_and(|token| token.is_word("∞")) {
        let mut body = &parse_tokens[1..];
        if body
            .first()
            .is_some_and(|token| matches!(token.kind, TokenKind::Dash | TokenKind::EmDash))
        {
            body = &body[1..];
        }
        let granted =
            crate::keyword_static_helpers::parse_granted_activated_or_triggered_ability_for_gain(
                body,
                &crate::lexer::token_word_refs(body),
            )?;
        let Some(crate::cards::builders::GrantedAbilityAst::ParsedObjectAbility {
            ability,
            display,
        }) = granted
        else {
            return Err(CardTextError::ParseError(
                "unsupported infinity ability".into(),
            ));
        };
        return Ok(LineAst::StaticAbility(
            crate::cards::builders::StaticAbilityAst::GrantObjectAbility {
                filter: ObjectFilter::source(),
                ability: *ability,
                display: format!("∞ — {display}"),
                condition: Some(PredicateAst::Source(SourcePredicateAst::SourceIsHarnessed)),
            },
        ));
    }

    if crate::grammar::abilities::is_cast_as_though_flash_with_next_cleanup_sacrifice_line_lexed(
        parse_tokens,
    ) {
        let sacrifice_source =
            EffectAst::subject_verb_sacrifice(PlayerAst::You, ObjectFilter::source(), 1, None);
        return wrap_chosen_option_static_chunk(
            LineAst::Multiple(vec![
                LineAst::StaticAbility(
                    StaticAbility::flash()
                        .with_text("You may cast this spell as though it had flash")
                        .into(),
                ),
                LineAst::Statement {
                    effects: vec![EffectAst::Conditionals(ConditionalEffectAst::Conditional {
                        predicate: PredicateAst::And(
                            Box::new(PredicateAst::Source(SourcePredicateAst::SourceWasCast)),
                            Box::new(PredicateAst::Not(Box::new(
                                PredicateAst::ThisSpellWasCastAtSorceryTiming,
                            ))),
                        ),
                        if_true: vec![EffectAst::Delayed(
                            DelayedEffectAst::DelayedUntilNextCleanupStep {
                                player: PlayerFilter::Any,
                                effects: vec![sacrifice_source],
                            },
                        )],
                        if_false: Vec::new(),
                    })],
                },
            ]),
            chosen_option,
        );
    }
    if let Some(prototype) = crate::grammar::abilities::parse_prototype_keyword_tokens(parse_tokens)
    {
        return wrap_chosen_option_static_chunk(
            LineAst::Abilities(vec![KeywordAction::Prototype {
                cost: prototype.cost,
                power_toughness: prototype.power_toughness,
            }]),
            chosen_option,
        );
    }
    let source_partner_label =
        keyword_special_grammar::parse_partner_visible_label_tokens(&line.info.source_tokens);
    if let Some(visible_label) = source_partner_label
        .or_else(|| keyword_special_grammar::parse_partner_visible_label_tokens(&line.parse_tokens))
    {
        return wrap_chosen_option_static_chunk(
            // The visible keyword names the pairing group ("Partner—Survivors");
            // keep it typed rather than only as replaced label text.
            LineAst::StaticAbility(StaticAbility::partner_variant(visible_label).into()),
            chosen_option,
        );
    }
    if let Some(variant) = semantic_grammar::parse_partner_variant_label_tokens(&line.parse_tokens)
    {
        return wrap_chosen_option_static_chunk(
            LineAst::StaticAbility(StaticAbility::partner_variant(variant.display).into()),
            chosen_option,
        );
    }
    let special_shape = semantic_grammar::parse_static_special_line_tokens(parse_tokens);
    if let Some(semantic_grammar::StaticSpecialLineShape::ManaMayBePaidWithLife { symbol, life }) =
        special_shape
    {
        // An exact whole-line shape.
        crate::word_claims::claim_tokens(parse_tokens);
        return wrap_chosen_option_static_chunk(
            LineAst::StaticAbility(StaticAbility::mana_may_be_paid_with_life(symbol, life).into()),
            chosen_option,
        );
    }
    if let Some(ability) = crate::consumer_mana::spell_source_spending_ability(parse_tokens) {
        return wrap_chosen_option_static_chunk(
            LineAst::StaticAbility(ability.into()),
            chosen_option,
        );
    }
    if is_minimum_spell_total_mana_three_line_lexed(parse_tokens) {
        return wrap_chosen_option_static_chunk(
            LineAst::StaticAbility(StaticAbility::minimum_spell_total_mana(3).into()),
            chosen_option,
        );
    }
    if is_players_cant_pay_life_or_sacrifice_line_lexed(parse_tokens) {
        return wrap_chosen_option_static_chunk(
            LineAst::StaticAbility(
                StaticAbility::cant_pay_life_or_sacrifice_nonland_for_cast_or_activate().into(),
            ),
            chosen_option,
        );
    }
    if matches!(
        special_shape,
        Some(semantic_grammar::StaticSpecialLineShape::LoyaltyTwice)
    ) {
        // An exact whole-line shape.
        crate::word_claims::claim_tokens(parse_tokens);
        return wrap_chosen_option_static_chunk(
            LineAst::StaticAbility(StaticAbility::loyalty_abilities_twice_each_turn().into()),
            chosen_option,
        );
    }
    if matches!(
        special_shape,
        Some(semantic_grammar::StaticSpecialLineShape::BoastTwice)
    ) {
        // An exact whole-line shape.
        crate::word_claims::claim_tokens(parse_tokens);
        return wrap_chosen_option_static_chunk(
            LineAst::StaticAbility(StaticAbility::boast_twice_each_turn().into()),
            chosen_option,
        );
    }
    if matches!(
        special_shape,
        Some(semantic_grammar::StaticSpecialLineShape::DraftRule)
    ) {
        let display = render_token_slice(parse_tokens)
            .trim()
            .trim_end_matches('.')
            .to_string();
        if !ironsmith_core::draft_rule(&display).unmodeled {
            // The draft-rule classifier matched every sentence of the line
            // exactly against a known draft action.
            crate::word_claims::claim_tokens(parse_tokens);
        }
        return wrap_chosen_option_static_chunk(
            LineAst::StaticAbility(StaticAbility::draft_rule_text(display).into()),
            chosen_option,
        );
    }
    if matches!(
        special_shape,
        Some(semantic_grammar::StaticSpecialLineShape::HiddenAgenda)
    ) {
        // An exact whole-line shape.
        crate::word_claims::claim_tokens(parse_tokens);
        return wrap_chosen_option_static_chunk(
            LineAst::StaticAbility(StaticAbility::hidden_agenda().into()),
            chosen_option,
        );
    }
    if matches!(
        special_shape,
        Some(semantic_grammar::StaticSpecialLineShape::DoubleAgenda)
    ) {
        // An exact whole-line shape.
        crate::word_claims::claim_tokens(parse_tokens);
        return wrap_chosen_option_static_chunk(
            LineAst::StaticAbility(StaticAbility::double_agenda().into()),
            chosen_option,
        );
    }
    if matches!(
        special_shape,
        Some(semantic_grammar::StaticSpecialLineShape::StartingPlayer)
    ) {
        // An exact whole-line shape.
        crate::word_claims::claim_tokens(parse_tokens);
        return wrap_chosen_option_static_chunk(
            LineAst::StaticAbility(StaticAbility::starting_player().into()),
            chosen_option,
        );
    }
    if matches!(
        special_shape,
        Some(semantic_grammar::StaticSpecialLineShape::CommanderDeckAllowance)
    ) && let Some(allowance) = semantic_grammar::parse_commander_deck_allowance_words(
        &crate::lexer::parser_token_word_refs(parse_tokens),
    ) {
        // Rulebreaker: the whole line is the typed allowance deck validation
        // reads from the commander.
        crate::word_claims::claim_tokens(parse_tokens);
        // Subtypes keep their printed capitalization ("Angel cards").
        let cased = parse_tokens
            .iter()
            .map(|token| {
                let mut token = token.clone();
                if let Some(subtype) = token.as_word().and_then(|word| {
                    crate::grammar::primitives::probe_shape(
                        crate::grammar::leaf::parse_leaf_subtype_complete(word),
                    )
                }) {
                    token = OwnedLexToken::word(subtype.to_string(), token.span);
                }
                token
            })
            .collect::<Vec<_>>();
        let display = render_token_slice(&cased).trim().trim_end_matches('.').to_string();
        let display = match display.chars().next() {
            Some(first) => format!("{}{}", first.to_ascii_uppercase(), &display[first.len_utf8()..]),
            None => display,
        };
        return wrap_chosen_option_static_chunk(
            LineAst::StaticAbility(StaticAbility::commander_deck_allowance(allowance, display).into()),
            chosen_option,
        );
    }
    if let Some(semantic_grammar::StaticSpecialLineShape::DeckConstruction(rule)) = special_shape {
        // A copy limit or a color choice (Cryptic Spires: "circle two of the
        // colors below") is the whole line, modeled by the rule.
        if matches!(
            rule,
            ironsmith_core::static_ability_model::DeckConstructionRule::CopyLimit(_)
                | ironsmith_core::static_ability_model::DeckConstructionRule::ChooseColors(_)
        ) {
            crate::word_claims::claim_tokens(parse_tokens);
        }
        let display = render_token_slice(parse_tokens).trim().trim_end_matches('.').to_owned();
        return wrap_chosen_option_static_chunk(
            LineAst::StaticAbility(StaticAbility::deck_construction_rule(rule, display).into()),
            chosen_option,
        );
    }
    if matches!(
        special_shape,
        Some(semantic_grammar::StaticSpecialLineShape::FirstEquipCostAlternative)
    ) {
        if let Some(prefix) =
            crate::grammar::abilities::split_as_long_as_condition_prefix_lexed(parse_tokens)
        {
            let condition =
                crate::keyword_static::parse_static_condition_clause(prefix.condition_tokens)?;
            let display = capitalize_first_equip_cost_alternative_display(prefix.remainder_tokens);
            let ability =
                first_keyword_cost_alternative_ability(prefix.remainder_tokens, display)?;
            return wrap_chosen_option_static_chunk(
                LineAst::StaticAbilities(vec![
                    crate::cards::builders::StaticAbilityAst::ConditionalStaticAbility {
                        ability: Box::new(crate::cards::builders::StaticAbilityAst::Static(
                            ability,
                        )),
                        condition,
                    },
                ]),
                chosen_option,
            );
        }
        let display = capitalize_first_equip_cost_alternative_display(parse_tokens);
        let ability = first_keyword_cost_alternative_ability(parse_tokens, display)?;
        return wrap_chosen_option_static_chunk(
            LineAst::StaticAbility(ability.into()),
            chosen_option,
        );
    }
    if matches!(
        special_shape,
        Some(semantic_grammar::StaticSpecialLineShape::EquipAtInstantSpeed)
    ) {
        return wrap_chosen_option_static_chunk(
            LineAst::StaticAbility(StaticAbility::equip_abilities_any_time().into()),
            chosen_option,
        );
    }
    if matches!(
        special_shape,
        Some(semantic_grammar::StaticSpecialLineShape::EquipAtInstantSpeedDuringYourTurn)
    ) {
        return wrap_chosen_option_static_chunk(
            LineAst::StaticAbilities(vec![
                crate::cards::builders::StaticAbilityAst::ConditionalStaticAbility {
                    ability: Box::new(crate::cards::builders::StaticAbilityAst::Static(
                        StaticAbility::equip_abilities_any_time(),
                    )),
                    condition: crate::cards::builders::PredicateAst::ActivationTiming(
                        crate::ability::ActivationTiming::DuringYourTurn,
                    ),
                },
            ]),
            chosen_option,
        );
    }
    if matches!(
        special_shape,
        Some(semantic_grammar::StaticSpecialLineShape::AdditionalVoteTime)
    ) {
        return wrap_chosen_option_static_chunk(
            LineAst::StaticAbility(StaticAbility::vote_additional_time_while_voting().into()),
            chosen_option,
        );
    }
    if matches!(
        special_shape,
        Some(semantic_grammar::StaticSpecialLineShape::AdditionalVote)
    ) {
        return wrap_chosen_option_static_chunk(
            LineAst::StaticAbility(StaticAbility::vote_additional_vote_while_voting().into()),
            chosen_option,
        );
    }
    if let Some(count) = semantic_grammar::parse_additional_land_play_count_tokens(parse_tokens) {
        return wrap_chosen_option_static_chunk(
            LineAst::StaticAbility(StaticAbility::additional_land_plays(count).into()),
            chosen_option,
        );
    }
    if let Some(chunk) = try_lower_hideaway_tokens(parse_tokens)? {
        return wrap_chosen_option_static_chunk(chunk, chosen_option);
    }
    if let Some(chunk) = try_lower_partner_with_tokens(parse_tokens)? {
        return wrap_chosen_option_static_chunk(chunk, chosen_option);
    }

    let lexed = parse_tokens;
    if let Some(abilities) =
        crate::keyword_static::parse_attached_anthem_reach_shadow_permission_line(lexed)
    {
        return wrap_chosen_option_static_chunk(LineAst::StaticAbilities(abilities), chosen_option);
    }
    if semantic_grammar::parse_level_up_intro_tokens(lexed).is_some()
        && let Some(level_up) = parse_level_up_line_lexed(lexed)?
    {
        return Ok(LineAst::Ability(level_up));
    }
    // The static grammar owns complete untap restrictions, including a
    // shared enters-tapped subject and conditional restrictions. A suffix
    // probe cannot replace that complete line with one unconditional rule.
    if let Some(abilities) = crate::keyword_static::parse_attached_untap_and_activation_restrictions_line(lexed)? {
        return wrap_chosen_option_static_chunk(LineAst::StaticAbilities(abilities), chosen_option);
    }
    if let Some(ability) = crate::keyword_static::parse_doesnt_untap_during_untap_step_line(lexed)? {
        return wrap_chosen_option_static_chunk(LineAst::StaticAbility(ability), chosen_option);
    }
    let input = static_line_readings::StaticLine {
        tokens: parse_tokens,
        line,
        broad_static: Default::default(),
        read_by_cache: Default::default(),
    };
    // A quoted granted ability's static parse error is authoritative: the
    // line is a grant whose quote the static grammar could not read, not a
    // line for the split or keyword fallbacks to lower piecemeal.
    if lexed.iter().any(|token| token.kind == TokenKind::Quote)
        && let Err(error) = input.broad_static()
    {
        return Err(error);
    }
    match static_line_readings::read(&input) {
        ParseOutcome::Match(matched) => {
            return wrap_chosen_option_static_chunk(matched.value.value, chosen_option);
        }
        ParseOutcome::NoMatch => {}
        ParseOutcome::Error(diagnostic) => return Err(diagnostic.into_card_text_error()),
    }
    // The ability-word marker keeps a keyword-shaped line no grammar reads.
    if let Some(chunk) = static_line_readings::read_ability_word_marker_line(&input)? {
        return wrap_chosen_option_static_chunk(chunk, chosen_option);
    }

    Err(CardTextError::ParseError(format!(
        "rewrite static lowering could not reconstitute static line '{}'",
        line.info.raw_line
    )))
}

#[cfg(any(test, feature = "test-support"))]
pub fn parse_keyword_line_for_test(
    info: LineInfo,
    text: &str,
    parse_tokens: &[OwnedLexToken],
    kind: RewriteKeywordLineKind,
) -> Result<LineAst, CardTextError> {
    parse_keyword_line_with_full_tokens_for_test(info, text, parse_tokens, parse_tokens, kind)
}

#[test]
pub(super) fn standard_menace_reminder_is_typed_without_broad_keyword_expansion() {
    let standard = lex_line(STANDARD_MENACE_REMINDER, 0).expect("standard reminder should lex");
    let bare = lex_line("Menace", 0).expect("bare menace should lex");
    let nonstandard = lex_line(
        "Menace (This creature can't be blocked by only one creature.)",
        0,
    )
    .expect("nonstandard reminder should lex");

    assert!(has_standard_menace_reminder(&standard));
    assert!(!has_standard_menace_reminder(&bare));
    assert!(!has_standard_menace_reminder(&nonstandard));
}

#[test]
pub(super) fn standard_flanking_reminder_is_typed_without_broad_keyword_expansion() {
    assert!(has_standard_flanking_reminder(STANDARD_FLANKING_REMINDER));
    assert!(!has_standard_flanking_reminder("Flanking"));
    assert!(!has_standard_flanking_reminder(
        "Flanking (Whenever a creature without flanking blocks this creature, it gets -1/-1 until end of turn.)"
    ));
}

#[path = "lines_ability/keyword_special_case_readings.rs"]
mod keyword_special_case_readings;

pub fn parse_keyword_special_cases(
    line: &RewriteKeywordLine,
    parse_tokens: &[OwnedLexToken],
) -> Result<Option<LineAst>, CardTextError> {
    let input = keyword_special_case_readings::KeywordSpecialCase {
        tokens: parse_tokens,
        line,
    };
    match keyword_special_case_readings::read(&input) {
        crate::recognition::ParseOutcome::Match(matched) => return Ok(Some(matched.value.value)),
        crate::recognition::ParseOutcome::NoMatch => {}
        crate::recognition::ParseOutcome::Error(diagnostic) => {
            return Err(diagnostic.into_card_text_error());
        }
    }

    Ok(None)
}

pub(super) fn try_lower_partner_variant_keyword(
    line: &RewriteKeywordLine,
    parse_tokens: &[OwnedLexToken],
) -> Option<LineAst> {
    let visible_tokens = if line.full_parse_tokens.is_empty() {
        parse_tokens
    } else {
        line.full_parse_tokens.as_slice()
    };
    let variant = semantic_grammar::parse_partner_variant_label_tokens(visible_tokens)?;
    Some(LineAst::StaticAbility(
        StaticAbility::partner_variant(variant.display).into(),
    ))
}

pub(super) fn try_lower_hideaway_keyword(
    parse_tokens: &[OwnedLexToken],
) -> Result<Option<LineAst>, CardTextError> {
    try_lower_hideaway_tokens(parse_tokens)
}
