use crate::ability::{ActivationTiming, PresentationLabel};
use crate::cards::builders::{CardTextError, ParsedLineAst, ParsedRestrictions};

use super::grammar::activation_costs::{ActivationCostCst, ActivationCostSegmentCst};
use super::ir::{
    RewriteKeywordLine, RewriteLevelHeader, RewriteLevelItem, RewriteModalBlock, RewriteModalMode,
    RewriteSagaChapterLine, RewriteSemanticItem, RewriteUnsupportedLine,
};
use super::parser_support::split_tokens_for_parse;
use super::recognized_document::{
    RecognizedActivatedLine, RecognizedLine, RecognizedSagaChapterLine, RecognizedStatementLine,
    RecognizedStaticLine, RecognizedTriggeredLine,
};
use super::util::join_sentences_with_period;

pub mod activation_costs;
pub use activation_costs::assemble_activation_cost;

/// A repeated conditional grant borrows every applicable variant of the
/// named keyword from its donors (CR 702.1c).
fn borrowed_conditional_keywords(
    abilities: &[crate::cards::builders::StaticAbilityAst],
    source: &str,
) -> Option<crate::cards::builders::StaticAbilityAst> {
    use crate::cards::builders::{PredicateAst, StaticAbilityAst};
    use ironsmith_core::{
        CopyStaticAbilityVariants, StaticAbilityId, StaticAbilityVariantSelector::Any,
    };
    if abilities.len() < 2 || !source.to_ascii_lowercase().contains("the same is true for") {
        return None;
    }
    let mut donors = None;
    let mut selectors = Vec::new();
    for ability in abilities {
        let StaticAbilityAst::ConditionalKeywordAction {
            action,
            condition:
                PredicateAst::CountComparison {
                    count: crate::static_abilities::AnthemCountExpression::MatchingFilter(filter),
                    comparison: crate::effect::Comparison::GreaterThanOrEqual(1),
                    ..
                },
        } = ability
        else {
            return None;
        };
        let keyword =
            ironsmith_compiler_semantic::keyword_abilities::static_ability_for_keyword_action(
                action.clone(),
            )?
            .id?;
        if filter.static_abilities.as_slice() != [keyword] {
            return None;
        }
        let mut filter = filter.clone();
        filter.static_abilities.clear();
        if donors.as_ref().is_some_and(|first| first != &filter) {
            return None;
        }
        donors = Some(filter);
        selectors.push(Any(keyword));
        if keyword == StaticAbilityId::Hexproof {
            selectors.push(Any(StaticAbilityId::HexproofFrom));
        }
    }
    Some(StaticAbilityAst::Static(
        crate::model::CompilerStaticAbilityCore::copy_static_ability_variants(
            CopyStaticAbilityVariants::new(donors?, selectors, source),
        ),
    ))
}

fn parsed_line_item(
    info: crate::line_info::LineInfo,
    mut chunks: Vec<crate::cards::builders::LineAst>,
    restrictions: ParsedRestrictions,
) -> RewriteSemanticItem {
    for chunk in &mut chunks {
        if let crate::cards::builders::LineAst::StaticAbilities(abilities) = chunk
            && let Some(copy) = borrowed_conditional_keywords(abilities, &info.raw_line)
        {
            *abilities = vec![copy];
        }
    }
    let semantic_facts = info.semantic_facts.clone();
    let semantic_info = info.semantic_info();
    RewriteSemanticItem::ParsedLine(ParsedLineAst {
        info: semantic_info,
        chunks,
        restrictions,
        semantic_facts,
    })
}

fn activation_cost_cst_is_loyalty(cost: &ActivationCostCst) -> bool {
    if cost.is_loyalty_shorthand {
        return true;
    }

    cost.segments.iter().any(|segment| {
        matches!(
            segment,
            ActivationCostSegmentCst::PutCounters {
                counter_type: crate::object::CounterType::Loyalty,
                ..
            } | ActivationCostSegmentCst::RemoveCounters {
                counter_type: crate::object::CounterType::Loyalty,
                ..
            } | ActivationCostSegmentCst::RemoveCountersDynamic {
                counter_type: Some(crate::object::CounterType::Loyalty),
                ..
            }
        )
    })
}

pub fn assemble_non_metadata_line(
    line: RecognizedLine,
    allow_unsupported: bool,
) -> Result<RewriteSemanticItem, CardTextError> {
    match line {
        RecognizedLine::Metadata(_) => Err(CardTextError::InvariantViolation(
            "metadata lowering must stay in document_parser".to_string(),
        )),
        RecognizedLine::Keyword(keyword) => Ok(RewriteSemanticItem::Keyword(RewriteKeywordLine {
            info: keyword.info,
            kind: keyword.kind,
            parse_tokens: keyword.parse_tokens,
            full_parse_tokens: keyword.full_parse_tokens,
            payload: keyword.payload,
        })),
        RecognizedLine::Activated(activated) => {
            assemble_activated_line(activated, allow_unsupported)
        }
        RecognizedLine::Triggered(triggered) => assemble_triggered_line(triggered),
        RecognizedLine::Static(static_line) => assemble_static_line(static_line),
        RecognizedLine::Statement(statement_line) => assemble_statement_line(statement_line),
        RecognizedLine::Modal(modal) => assemble_modal_block(modal),
        RecognizedLine::LevelHeader(level) => assemble_level_header(level),
        RecognizedLine::SagaChapter(saga) => assemble_saga_chapter(saga),
        RecognizedLine::DungeonRoom(room) => assemble_dungeon_room(room),
        RecognizedLine::Unsupported(unsupported) => {
            crate::parse_loss::record(
                "allow_unsupported_recognized_line",
                format!(
                    "{} ({})",
                    unsupported.info.raw_line.trim(),
                    unsupported.reason_code
                ),
            );
            Ok(RewriteSemanticItem::Unsupported(RewriteUnsupportedLine {
                info: unsupported.info,
                reason_code: unsupported.reason_code,
            }))
        }
    }
}

fn assemble_activated_line(
    activated: RecognizedActivatedLine,
    allow_unsupported: bool,
) -> Result<RewriteSemanticItem, CardTextError> {
    let presentation = activated.presentation.clone().or_else(|| {
        activated
            .cost
            .waterbend_cost.as_ref()
            .map(|cost| PresentationLabel::AbilityWord(format!("Waterbend {}", cost.to_oracle())))
    });
    let compiler_cost = match activation_costs::assemble_activation_cost(&activated.cost) {
        Ok(cost) => cost,
        Err(err) => {
            if allow_unsupported {
                crate::parse_loss::record(
                    "allow_unsupported_activated_cost",
                    format!("{} ({err:?})", activated.info.raw_line.trim()),
                );
                return Ok(RewriteSemanticItem::Unsupported(RewriteUnsupportedLine {
                    info: activated.info,
                    reason_code: "activated-cost-not-yet-supported",
                }));
            }
            return Err(err);
        }
    };
    let info = activated.info;
    let parsed = crate::semantic_line_parsing::parse_activated_line(
        info.clone(),
        compiler_cost,
        activated.cost_parse_tokens,
        activated.effect_parse_tokens,
        ActivationTiming::AnyTime,
        activation_cost_cst_is_loyalty(&activated.cost),
        presentation,
        activated.chosen_option,
    )?;
    Ok(parsed_line_item(
        info,
        vec![parsed.chunk],
        parsed.restrictions,
    ))
}

fn assemble_triggered_line(
    triggered: RecognizedTriggeredLine,
) -> Result<RewriteSemanticItem, CardTextError> {
    let mut info = triggered.info;
    // All recognition entry points converge here. Presentation labels may
    // already be stripped from the trigger body, but the retained authored
    // token stream still owns its complete ability group. Retain only the
    // grammar-proven designation fact; do not replace parsed event/effect
    // facts or infer ownership from rendered trigger text.
    let authored = crate::grammar::line_semantic_facts::parse_line_semantic_facts_tokens(
        &info.source_tokens,
    );
    for designation in authored.ability_designations {
        if !info.semantic_facts.ability_designations.contains(&designation) {
            info.semantic_facts.ability_designations.push(designation);
        }
    }
    let mut compiler_ability = *info
        .semantic_facts
        .triggered_ability
        .compiler_ability
        .take()
        .ok_or_else(|| {
            CardTextError::InvariantViolation(
                "triggered CST reached lowering without compiler trigger facts".to_string(),
            )
        })?;
    // The CST assembly path already owns parsed effects and does not run the
    // legacy triggered-line parser. Bind amounts established by its condition
    // before wrapping the body in that condition.
    if let Some(predicate) = compiler_ability.intervening_if.as_ref() {
        crate::clause_support::bind_intervening_life_gained_that_many(
            predicate, &mut compiler_ability.effects,
        );
    }
    let chunk = crate::cards::builders::LineAst::Triggered {
        trigger: compiler_ability.event.semantics,
        effects: if triggered.presentation == Some(ironsmith_core::PresentationLabel::CaseToSolve) {
            vec![crate::cards::builders::EffectAst::SolveCase]
        } else {
            compiler_ability.effects
        },
        max_triggers_per_turn: triggered.max_triggers_per_turn,
    };
    let chunk = crate::semantic_line_parsing::apply_explicit_intervening_if_to_triggered_chunk(
        chunk,
        compiler_ability.intervening_if,
    )?;
    let chunk = crate::semantic_line_parsing::apply_chosen_option_to_triggered_chunk(
        chunk,
        &info.semantic_facts.triggered_ability,
        triggered.max_triggers_per_turn,
        triggered.chosen_option.as_ref(),
        triggered.presentation.as_ref(),
    )?;
    Ok(parsed_line_item(
        info,
        vec![chunk],
        ParsedRestrictions::default(),
    ))
}

/// Suffix recovery must not widen a class to "spells you cast" or turn
/// a one-shot price into a battlefield modifier. Both static lines and
/// statement groups can reach the static fallback.
fn spell_modifier_program(
    tokens: &[crate::lexer::OwnedLexToken],
) -> Result<Option<crate::cards::builders::LineAst>, CardTextError> {
    use crate::cards::builders::{
        EffectAst, LineAst, PlayerAst, StackActionAst, SubjectVerbActionAst, SubjectVerbRoleAst,
    };
    use crate::grammar::filters::parse_spell_filter_with_grammar_entrypoint_lexed as parse;

    if !tokens
        .iter()
        .any(|t| t.matches_any_word(&["spell", "spells"]))
    {
        return Ok(None);
    }
    let sentences = crate::grammar::structure::split_lexed_sentences(tokens);
    for (index, sentence) in sentences.iter().copied().enumerate() {
        let words = crate::lexer::parser_token_word_refs(sentence);
        if words.starts_with(&["the", "next"])
            && words
                .windows(4)
                .any(|w| w == ["spell", "you", "cast", "costs"])
            && words.ends_with(&["less", "to", "cast"])
        {
            // Without "this turn" a resolving modifier waits for the
            // next matching spell, even after the turn changes.
            let unsupported =
                || CardTextError::ParseError("unsupported next-spell cost modifier".into());
            let noun = sentence
                .iter()
                .position(|t| t.matches_word("spell"))
                .ok_or_else(unsupported)?;
            let filter = parse(sentence.get(2..noun).ok_or_else(unsupported)?);
            if index + 1 != sentences.len()
                || noun > 3
                || (noun > 2 && filter == crate::target::ObjectFilter::default())
            {
                return Err(unsupported());
            }
            let price = sentence.get(noun + 4..).ok_or_else(unsupported)?;
            let parsed = crate::grammar::leaf::parse_leaf_fixed_mana_cost_prefix_tokens(price)
                .ok_or_else(unsupported)?;
            let [pip] = parsed.cost.pips() else {
                return Err(unsupported());
            };
            let [crate::mana::ManaSymbol::Generic(amount)] = pip.as_slice() else {
                return Err(unsupported());
            };
            if price.len() != parsed.consumed + 3 {
                return Err(unsupported());
            }
            let mut effects = if index == 0 {
                Vec::new()
            } else {
                let prefix_len = tokens
                    .iter()
                    .position(|t| std::ptr::eq(t, &sentence[0]))
                    .ok_or_else(unsupported)?;
                crate::semantic_line_parsing::parse_effect_sentences_preserving_source_boundaries(
                    &tokens[..prefix_len],
                )?
            };
            crate::word_claims::claim_tokens(sentence);
            effects.push(EffectAst::subject_verb(
                SubjectVerbRoleAst::AffectedPlayer,
                PlayerAst::You,
                SubjectVerbActionAst::Stack(StackActionAst::ReduceMatchingSpellCostThisTurn {
                    filter,
                    reduction: crate::effect::Value::Fixed(i32::from(*amount)),
                    duration: crate::effect::Until::Forever,
                    next_only: true,
                    increase: false,
                }),
            ));
            return Ok(Some(LineAst::Statement { effects }));
        }
        if let [class, "spells", "you", "cast", "have" | "gain", ..] = words.as_slice()
            && !matches!(*class, "all" | "any")
            && let Some(noun) = sentence.iter().position(|t| t.matches_word("spells"))
        {
            let (unqualified, _) = crate::word_claims::speculative(|| {
                parse(&sentence[..=noun]) == parse(&sentence[noun..=noun])
            });
            if unqualified {
                return Err(CardTextError::ParseError(format!(
                    "unsupported spell class in grant: {class}"
                )));
            }
        }
    }
    Ok(None)
}

fn assemble_static_line(
    static_line: RecognizedStaticLine,
) -> Result<RewriteSemanticItem, CardTextError> {
    let info = static_line.info;
    if let Some(program) = spell_modifier_program(&static_line.parse_tokens)? {
        return Ok(parsed_line_item(info, vec![program], ParsedRestrictions::default()));
    }
    if let Some(parsed) = static_line.parsed {
        let parsed = crate::semantic_line_parsing::wrap_chosen_option_static_chunk(
            *parsed,
            static_line.chosen_option.as_ref(),
        )?;
        return Ok(parsed_line_item(
            info,
            vec![parsed],
            ParsedRestrictions::default(),
        ));
    }
    let (parsed_sentences, restrictions) = split_tokens_for_parse(&static_line.parse_tokens);
    let chunks = if !restrictions.activation.is_empty() || !restrictions.trigger.is_empty() {
        if parsed_sentences.is_empty() {
            Vec::new()
        } else {
            let parsed_tokens = join_sentences_with_period(&parsed_sentences);
            vec![crate::semantic_line_parsing::parse_static_line(
                info.clone(),
                &parsed_tokens,
                static_line.chosen_option.as_ref(),
            )?]
        }
    } else {
        vec![crate::semantic_line_parsing::parse_static_line(
            info.clone(),
            &static_line.parse_tokens,
            static_line.chosen_option.as_ref(),
        )?]
    };
    Ok(parsed_line_item(info, chunks, restrictions))
}

fn assemble_statement_line(
    statement_line: RecognizedStatementLine,
) -> Result<RewriteSemanticItem, CardTextError> {
    let info = statement_line.info;
    // Statement groups can also lower individual sentences as statics.
    if let Some(program) = spell_modifier_program(&statement_line.parse_tokens)? {
        return Ok(parsed_line_item(info, vec![program], ParsedRestrictions::default()));
    }
    // A first-activation alternative is a static ability. If its keyword
    // was not recognized, the generic optional-payment reader must not
    // consume only the price and discard the activation restriction.
    let words = crate::lexer::parser_token_word_refs(&info.source_tokens);
    if words.windows(4).any(|w| w == ["rather", "than", "pay", "the"])
        && words.windows(4).any(|w| w == ["cost", "of", "the", "first"])
        && words.windows(3).any(|w| w == ["ability", "you", "activate"])
        && crate::grammar::semantic_lowering::parse_first_keyword_cost_alternative_tokens(
            &statement_line.parse_tokens,
        ).is_none()
    {
        return Err(CardTextError::ParseError(
            "unsupported first-activation cost alternative".into(),
        ));
    }

    let chunks = match statement_line.parsed_effects {
        Some(effects) => vec![crate::cards::builders::LineAst::Statement { effects }],
        None => crate::semantic_line_parsing::parse_statement_token_groups_to_chunks(
            info.clone(),
            &statement_line.parse_tokens,
            &statement_line.parse_groups,
        )?,
    };
    Ok(parsed_line_item(
        info,
        chunks,
        ParsedRestrictions::default(),
    ))
}

fn assemble_modal_block(
    modal: super::recognized_document::RecognizedModalBlock,
) -> Result<RewriteSemanticItem, CardTextError> {
    Ok(RewriteSemanticItem::Modal(RewriteModalBlock {
        header: modal.header,
        header_tokens: modal.header_tokens,
        saga_chapters: modal.saga_chapters,
        cost_choice_keywords: modal.cost_choice_keywords,
        modes: modal
            .modes
            .into_iter()
            .map(|mode| RewriteModalMode {
                info: mode.info,
                text: mode.text,
                point_cost: mode.point_cost,
                additional_mana_cost: mode.additional_mana_cost,
                effects_ast: mode.effects_ast,
                flavor_label: mode.flavor_label,
            })
            .collect(),
    }))
}

fn assemble_level_header(
    level: super::recognized_document::RecognizedLevelHeader,
) -> Result<RewriteSemanticItem, CardTextError> {
    Ok(RewriteSemanticItem::LevelHeader(RewriteLevelHeader {
        min_level: level.min_level,
        max_level: level.max_level,
        pt: level.pt,
        items: level
            .items
            .into_iter()
            .map(|item| RewriteLevelItem {
                parsed: item.parsed,
            })
            .collect(),
    }))
}

fn assemble_dungeon_room(
    room: super::recognized_document::RecognizedDungeonRoomLine,
) -> Result<RewriteSemanticItem, CardTextError> {
    let mut info = room.info;
    // CR 309.4b: room names are flavor, printed like an ability word.
    info.semantic_facts.triggered_ability.presentation_label =
        Some(PresentationLabel::AbilityWord(room.room.clone()));
    Ok(parsed_line_item(
        info,
        vec![crate::cards::builders::LineAst::Triggered {
            trigger: crate::cards::builders::TriggerSpec::DungeonRoom {
                room: room.room,
                leads_to: room.leads_to,
            },
            effects: room.effects_ast,
            max_triggers_per_turn: None,
        }],
        ParsedRestrictions::default(),
    ))
}

fn assemble_saga_chapter(
    saga: RecognizedSagaChapterLine,
) -> Result<RewriteSemanticItem, CardTextError> {
    Ok(RewriteSemanticItem::SagaChapter(RewriteSagaChapterLine {
        info: saga.info,
        chapters: saga.chapters,
        presentation_label: saga.presentation_label.map(PresentationLabel::AbilityWord),
        #[cfg(test)]
        text: saga.text,
        effects_ast: saga.effects_ast,
    }))
}

#[cfg(test)]
mod triggered_group_source_ownership {
    use super::*;
    #[test]
    fn assembly_retains_authored_group_after_an_alternate_recognition_entry() {
        for (text, expected) in [
            ("Keyword ability \"echoing\" — Whenever this creature attacks, you gain 1 life.", Some("echoing")),
            ("Keyword ability \"resilience\" — When this permanent dies, exile it, then create a token that's a copy of it, except it's 1/1 and it doesn't have custom keyword \"resilience\"", Some("resilience")),
            ("Whenever this creature attacks, you gain 1 life.", None),
        ] {
            let card=ironsmith_core::card::CardBuilder::new(crate::ids::CardId::from_raw(1),"Assembly witness")
                .card_types(vec![crate::CardType::Creature]);
            let document=crate::preprocess::preprocess_document(card,text).unwrap();
            let recognized=crate::document_parser::recognize_document(&document,false).unwrap();
            let mut trigger=recognized.lines.into_iter().find_map(|line|match line {
                RecognizedLine::Triggered(trigger)=>Some(trigger),_=>None,
            }).expect("complete recognized trigger");
            // Simulate an alternate entry that retained its authored source
            // and parsed program, but not dispatch's designation annotation.
            trigger.info.semantic_facts.ability_designations.clear();
            let parsed=assemble_triggered_line(trigger).unwrap();
            let RewriteSemanticItem::ParsedLine(parsed)=parsed else {panic!("complete semantic line")};
            assert_eq!(parsed.semantic_facts.ability_designations,expected.into_iter().map(str::to_string).collect::<Vec<_>>());
            assert_eq!(parsed.chunks.len(),1,"the entire trigger program remains one owned group");
        }
    }
}
