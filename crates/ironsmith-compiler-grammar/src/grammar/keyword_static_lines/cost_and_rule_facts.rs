use winnow::combinator::{alt, repeat_till};
use crate::grammar::primitives::peek;
use winnow::error::ModalResult as WResult;
use winnow::prelude::*;
use winnow::token::any;

use super::super::super::lexer::{LexStream, OwnedLexToken, trim_lexed_commas};
use super::super::{leaf, primitives, static_keyword_cost_shapes};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CostPrefixCondition<'a> {
    DuringTurnsOtherThanYours {
        subject_start: usize,
    },
    DuringYourTurn {
        subject_start: usize,
    },
    AsLongAs {
        condition_tokens: &'a [OwnedLexToken],
        subject_start: usize,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EquipCostPayer {
    Unspecified,
    You,
    Opponent,
}

/// Which target an equip-cost modifier requires ("... that target X").
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EquipCostTarget {
    Any,
    /// "that target this creature" (Dwarven Mauler).
    Source,
    /// "that target enchanted creature" (Strong Back).
    EnchantedCreature,
    /// "that target equipped creature".
    EquippedCreature,
    /// A "that target ..." tail this grammar doesn't know.
    Unsupported,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EquipCostModifierHead {
    pub cost_token: usize,
    /// Authored "Equip abilities ..." head (rather than "Equip costs ...").
    pub equip_abilities_head: bool,
    pub payer: EquipCostPayer,
    pub source_relative_equipment: bool,
    /// "Equip abilities you activate that target this creature" (Dwarven
    /// Mauler): only equip abilities targeting the given object.
    pub target: EquipCostTarget,
    /// "Equip abilities you activate of other Equipment" (Bladehold
    /// War-Whip).
    pub other_equipment: bool,
}

pub fn parse_starting_life_bonus_tokens(tokens: &[OwnedLexToken]) -> Option<u32> {
    crate::grammar::primitives::probe_all(
        tokens,
        parse_starting_life_bonus_lexed,
        "starting life bonus",
    )
}

pub fn parse_buyback_cost_reduction_tokens(tokens: &[OwnedLexToken]) -> Option<u32> {
    crate::grammar::primitives::probe_all(
        tokens,
        parse_buyback_cost_reduction_lexed,
        "buyback cost reduction",
    )
}

pub fn parse_cost_increase_per_target_marker_tokens(tokens: &[OwnedLexToken]) -> bool {
    primitives::find_prefix(tokens, || {
        primitives::phrase(&["target", "beyond", "the", "first"]).void()
    })
    .is_some()
        && primitives::find_prefix(tokens, || primitives::kw("more").void()).is_some()
}

pub fn parse_more_cost_tail_prefix_tokens(tokens: &[OwnedLexToken]) -> bool {
    primitives::parse_prefix(tokens, primitives::kw("more")).is_some()
}

pub fn parse_cost_prefix_condition_tokens(
    tokens: &[OwnedLexToken],
    spells_token_idx: usize,
) -> Option<CostPrefixCondition<'_>> {
    let head_tokens = tokens.get(..spells_token_idx.min(tokens.len()))?;
    let comma = static_keyword_cost_shapes::parse_cost_prefix_subject_comma(head_tokens)
        .map(|boundary| boundary.token + 1);
    #[derive(Clone, Copy)]
    enum Intro { OtherTurns, YourTurn, AsLongAs }
    let (intro, rest) = primitives::parse_prefix(
        tokens,
        alt((
            primitives::phrase(&["during", "turns", "other", "than", "yours"])
                .value(Intro::OtherTurns),
            primitives::phrase(&["during", "your", "turn"]).value(Intro::YourTurn),
            primitives::phrase(&["as", "long", "as"]).value(Intro::AsLongAs),
        )),
    )?;
    let prefix_len = tokens.len() - rest.len();
    Some(match intro {
        Intro::OtherTurns => CostPrefixCondition::DuringTurnsOtherThanYours {
            subject_start: comma.unwrap_or(prefix_len),
        },
        Intro::YourTurn => CostPrefixCondition::DuringYourTurn {
            subject_start: comma.unwrap_or(prefix_len),
        },
        Intro::AsLongAs => {
            let subject_start = comma?;
            CostPrefixCondition::AsLongAs {
                condition_tokens: trim_lexed_commas(tokens.get(prefix_len..subject_start)?),
                subject_start,
            }
        }
    })
}

pub fn parse_equip_cost_modifier_head_tokens(
    tokens: &[OwnedLexToken],
) -> Option<EquipCostModifierHead> {
    let words =
        crate::util::possessive_normalized_word_refs(&crate::lexer::parser_token_word_refs(tokens));
    let starts_with = |prefix: &[&str]| {
        words.len() >= prefix.len()
            && words
                .iter()
                .zip(prefix)
                .all(|(word, expected)| word.eq_ignore_ascii_case(expected))
    };
    let source_relative_equipment = words.len() >= 5
        && starts_with(&["this"])
        && matches!(
            words[1].to_ascii_lowercase().as_str(),
            "equipment" | "equipments"
        )
        && words[2].eq_ignore_ascii_case("equip")
        && words[3].eq_ignore_ascii_case("abilities")
        && matches!(words[4].to_ascii_lowercase().as_str(), "cost" | "costs");
    // "Equip abilities you activate cost {2} less to activate." (Fighter
    // Class)
    let equip_abilities_head = starts_with(&["equip", "abilities"]);
    let has_equip_cost_head = starts_with(&["equip", "costs"])
        || starts_with(&["equip", "cost"])
        || source_relative_equipment
        || equip_abilities_head;
    if !has_equip_cost_head {
        return None;
    }
    let cost_token = static_keyword_cost_shapes::parse_last_cost_verb(tokens)?.token;
    let has_phrase = |phrase: &'static [&'static str]| {
        primitives::find_prefix(tokens, || primitives::phrase(phrase).void()).is_some()
    };
    let target = if !equip_abilities_head || !has_phrase(&["that", "target"]) {
        EquipCostTarget::Any
    } else if has_phrase(&["that", "target", "this", "creature"])
        || has_phrase(&["that", "target", "this", "permanent"])
    {
        EquipCostTarget::Source
    } else if has_phrase(&["that", "target", "enchanted", "creature"]) {
        EquipCostTarget::EnchantedCreature
    } else if has_phrase(&["that", "target", "equipped", "creature"]) {
        EquipCostTarget::EquippedCreature
    } else {
        EquipCostTarget::Unsupported
    };
    let other_equipment = equip_abilities_head && has_phrase(&["of", "other", "equipment"]);
    let payer = if primitives::find_prefix(tokens, || {
        alt((
            primitives::phrase(&["you", "pay"]),
            primitives::phrase(&["you", "activate"]),
        ))
        .void()
    })
    .is_some()
    {
        EquipCostPayer::You
    } else if primitives::find_prefix(tokens, || {
        alt((
            primitives::phrase(&["your", "opponents", "pay"]),
            primitives::phrase(&["opponents", "pay"]),
            primitives::phrase(&["opponent", "pays"]),
        ))
        .void()
    })
    .is_some()
    {
        EquipCostPayer::Opponent
    } else {
        EquipCostPayer::Unspecified
    };
    // The head naming the priced equip activations: "equip abilities",
    // "equip cost(s)", or "this Equipment's equip abilities cost(s)".
    let head_words = if source_relative_equipment {
        4
    } else {
        2
    };
    if let Some(head_end) =
        crate::lexer::TokenWordView::new(tokens).token_index_after_words(head_words)
    {
        crate::word_claims::claim_tokens(&tokens[..head_end]);
    }
    Some(EquipCostModifierHead {
        cost_token,
        equip_abilities_head,
        payer,
        source_relative_equipment,
        target,
        other_equipment,
    })
}

pub fn parse_that_much_value_marker_tokens(tokens: &[OwnedLexToken]) -> bool {
    primitives::parse_prefix(tokens, primitives::phrase(&["that", "much"])).is_some()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LegendRuleScopeShape {
    Global,
    Controller,
    ControllerCreatures,
    ControllerTokens,
    /// "doesn't apply to it": the source itself.
    Source,
    /// "doesn't apply to them" / "to those permanents": the objects a
    /// leading condition names ("If there are exactly two permanents named
    /// Brothers Yamazaki on the battlefield, ..."), so the exemption holds
    /// exactly while that condition does.
    ConditionObjects,
    /// "doesn't apply to <objects>": an object scope without "you control",
    /// read by the line's object-scope reader.
    Objects,
}

pub fn parse_legend_rule_doesnt_apply_tokens(
    tokens: &[OwnedLexToken],
) -> Option<LegendRuleScopeShape> {
    // The complete sentence: `[the] ["]legend rule["] doesn't apply [to
    // <scope>]`, read word by word (the quotes are not words).
    let words = crate::lexer::parser_token_word_refs(tokens);
    let rest = words.strip_prefix(&["the"]).unwrap_or(&words);
    let rest = rest.strip_prefix(&["legend", "rule"])?;
    let rest = rest
        .strip_prefix(&["doesnt"])
        .or_else(|| rest.strip_prefix(&["doesn't"]))
        .or_else(|| rest.strip_prefix(&["does", "not"]))?;
    let rest = rest.strip_prefix(&["apply"])?;
    let (scope, object_words) = match rest {
        [] => (LegendRuleScopeShape::Global, 0),
        ["to", "you"] => (LegendRuleScopeShape::Controller, 0),
        ["to", "creatures", "you", "control"] => (LegendRuleScopeShape::ControllerCreatures, 1),
        ["to", "tokens", "you", "control"] => (LegendRuleScopeShape::ControllerTokens, 1),
        // "to <objects> you control": the controller scope; the object
        // noun phrase ("permanents", "Spiders", "creature tokens") is read by
        // the line's object-scope reader.
        ["to", "permanents" | "permanent", "you", "control"] => {
            (LegendRuleScopeShape::Controller, 1)
        }
        ["to", objects @ .., "you", "control"] if !objects.is_empty() => {
            (LegendRuleScopeShape::Controller, 0)
        }
        ["to", "it"] => (LegendRuleScopeShape::Source, 1),
        ["to", "them"] | ["to", "those", _] | ["to", "both", "of", "them"] => {
            (LegendRuleScopeShape::ConditionObjects, rest.len() - 1)
        }
        ["to", objects @ ..] if !objects.is_empty() => (LegendRuleScopeShape::Objects, 0),
        _ => return None,
    };
    // The frame words; an object scope's own words are its reader's.
    let frame_end = words.len() - rest.len();
    crate::word_claims::claim_words(&words[..frame_end]);
    match (scope, rest) {
        (_, []) => {}
        (_, ["to", "you"]) => crate::word_claims::claim_words(rest),
        (LegendRuleScopeShape::Source | LegendRuleScopeShape::ConditionObjects, _) => {
            crate::word_claims::claim_words(rest);
        }
        (LegendRuleScopeShape::Objects, [to, ..]) => crate::word_claims::claim_words(&[*to]),
        (_, [to, middle @ .., you, control]) => {
            crate::word_claims::claim_words(&[*to, *you, *control]);
            if object_words > 0 {
                crate::word_claims::claim_words(middle);
            }
        }
        _ => {}
    }
    Some(scope)
}

pub fn parse_all_cards_spells_permanents_colorless_tokens(tokens: &[OwnedLexToken]) -> bool {
    let words = crate::lexer::parser_token_word_refs(tokens);
    crate::word_primitives::parse_choice_sequence_complete(
        &words,
        &[
            &["all"],
            &["cards"],
            &["that"],
            &["aren't", "arent"],
            &["on"],
            &["the"],
            &["battlefield"],
            &["spells"],
            &["and"],
            &["permanents"],
            &["are"],
            &["colorless"],
        ],
    )
}

/// "All instances of color words in the text of spells and permanents are
/// changed to the chosen color word." (CR 612.2)
pub fn parse_all_color_words_changed_to_chosen_color_tokens(tokens: &[OwnedLexToken]) -> bool {
    let words = crate::lexer::parser_token_word_refs(tokens);
    crate::word_primitives::parse_choice_sequence_complete(
        &words,
        &[
            &["all"],
            &["instances"],
            &["of"],
            &["color"],
            &["words"],
            &["in"],
            &["the"],
            &["text"],
            &["of"],
            &["spells"],
            &["and"],
            &["permanents"],
            &["are"],
            &["changed"],
            &["to"],
            &["the"],
            &["chosen"],
            &["color"],
            &["word"],
        ],
    )
}

fn parse_starting_life_bonus_lexed<'a>(input: &mut LexStream<'a>) -> WResult<u32> {
    primitives::phrase(&["you", "start", "the", "game", "with"]).parse_next(input)?;
    repeat_till::<_, _, (), _, _, _, _>(0.., any.void(), peek(primitives::kw("additional")))
        .void()
        .parse_next(input)?;
    primitives::kw("additional").parse_next(input)?;
    let amount = leaf::parse_leaf_number_prefix_lexed.parse_next(input)?;
    primitives::kw("life").parse_next(input)?;
    primitives::sentence_end().parse_next(input)?;
    Ok(amount)
}

fn parse_buyback_cost_reduction_lexed<'a>(input: &mut LexStream<'a>) -> WResult<u32> {
    primitives::phrase(&["buyback", "costs", "cost"]).parse_next(input)?;
    // Oracle prints the reduction as a generic mana symbol ("{2}", Memory
    // Crystal); a bare number is accepted too.
    let amount = winnow::combinator::alt((
        leaf::parse_leaf_number_prefix_lexed,
        winnow::token::any.verify_map(|token: &OwnedLexToken| {
            token
                .mana_group_inner()
                .and_then(|inner| crate::util::decimal_count(inner))
        }),
    ))
    .parse_next(input)?;
    primitives::kw("less").parse_next(input)?;
    primitives::sentence_end().parse_next(input)?;
    Ok(amount)
}

#[cfg(test)]
mod tests {
    use super::super::super::super::lexer::lex_line;
    use super::*;

    #[test]
    fn parses_cost_and_rule_facts() {
        let tokens = lex_line("You start the game with an additional 10 life.", 0).unwrap();
        assert_eq!(parse_starting_life_bonus_tokens(&tokens), Some(10));
        let tokens = lex_line("Buyback costs cost 2 less.", 0).unwrap();
        assert_eq!(parse_buyback_cost_reduction_tokens(&tokens), Some(2));
        let tokens = lex_line("The legend rule doesn't apply to you.", 0).unwrap();
        assert_eq!(
            parse_legend_rule_doesnt_apply_tokens(&tokens),
            Some(LegendRuleScopeShape::Controller)
        );
        let tokens = lex_line("The legend rule doesn't apply.", 0).unwrap();
        assert_eq!(
            parse_legend_rule_doesnt_apply_tokens(&tokens),
            Some(LegendRuleScopeShape::Global)
        );
        let tokens = lex_line(
            "The \"legend rule\" doesn't apply to tokens you control.",
            0,
        )
        .unwrap();
        assert_eq!(
            parse_legend_rule_doesnt_apply_tokens(&tokens),
            Some(LegendRuleScopeShape::ControllerTokens)
        );
        let tokens = lex_line(
            "The \"legend rule\" doesn't apply to creatures you control.",
            0,
        )
        .unwrap();
        assert_eq!(
            parse_legend_rule_doesnt_apply_tokens(&tokens),
            Some(LegendRuleScopeShape::ControllerCreatures)
        );
        let tokens = lex_line(
            "The \"legend rule\" doesn't apply to permanents you control.",
            0,
        )
        .unwrap();
        assert_eq!(
            parse_legend_rule_doesnt_apply_tokens(&tokens),
            Some(LegendRuleScopeShape::Controller)
        );
    }

    #[test]
    fn global_colorless_domain_requires_the_exact_three_authored_categories() {
        let exact = lex_line(
            "All cards that aren't on the battlefield, spells, and permanents are colorless.",
            0,
        )
        .unwrap();
        assert!(parse_all_cards_spells_permanents_colorless_tokens(&exact));

        let near_miss = lex_line(
            "All artifact cards that aren't on the battlefield, spells, and permanents are colorless.",
            0,
        )
        .unwrap();
        assert!(!parse_all_cards_spells_permanents_colorless_tokens(
            &near_miss
        ));
    }

    #[test]
    fn parses_source_relative_equipment_equip_cost_modifier_head() {
        let tokens = lex_line(
            "This Equipment's equip abilities cost {2} less to activate.",
            0,
        )
        .unwrap();
        let head = parse_equip_cost_modifier_head_tokens(&tokens)
            .expect("source-relative equip cost modifier head");
        assert!(head.source_relative_equipment);
        assert_eq!(tokens[head.cost_token].as_word(), Some("cost"));
        assert_eq!(head.payer, EquipCostPayer::Unspecified);
    }
}
