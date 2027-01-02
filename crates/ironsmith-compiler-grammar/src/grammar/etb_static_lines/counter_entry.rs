use winnow::combinator::{alt, opt, repeat_till, separated};
use crate::grammar::primitives::peek;
use winnow::error::ModalResult as WResult;
use winnow::prelude::*;
use winnow::token::{any, rest};

use crate::effect::Value;
use crate::object::CounterType;

use super::super::super::lexer::{
    LexStream, OwnedLexToken, TokenKind, TokenWordView, trim_lexed_commas,
};
use super::super::{filters, leaf, primitives};

#[path = "counter_entry/condition_shapes.rs"]
mod condition_shapes;
use condition_shapes::parse_enters_with_counter_condition_shape_lexed;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EtbTriggerIntro {
    If,
    When,
    Whenever,
    As,
    At,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EtbSourceReference {
    It,
    Its,
    This,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EntersTappedWithCountersClause<'a> {
    pub subject_tokens: &'a [OwnedLexToken],
    pub action_tokens: &'a [OwnedLexToken],
    pub entry_modifier_tokens: &'a [OwnedLexToken],
    pub with_tokens: &'a [OwnedLexToken],
    pub counter_clause_tokens: &'a [OwnedLexToken],
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EntersWithCountersClause<'a> {
    pub subject_tokens: &'a [OwnedLexToken],
    pub action_tokens: &'a [OwnedLexToken],
    pub counter_clause_tokens: &'a [OwnedLexToken],
    pub escaped: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EntersWithCounterConditionTailKind {
    If,
    Unless,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EntersWithCounterConditionTail<'a> {
    pub kind: EntersWithCounterConditionTailKind,
    pub condition_tokens: &'a [OwnedLexToken],
}

#[derive(Debug, Clone, PartialEq)]
pub struct EntersWithCounterChoice {
    pub counter_types: Vec<CounterType>,
    pub count: Value,
}

#[derive(Debug, Clone, PartialEq)]
pub struct EntersWithDualForEachCounterShape {
    pub counter_type: CounterType,
    pub count: Value,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EntersWithAddedAbilitiesTail<'a> {
    CanAttackAsThoughNoDefender,
    AbilityTokens(&'a [OwnedLexToken]),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EntersWithCounterKnownForEachKind {
    CreaturesDiedThisTurn,
    ColorsOfManaSpent,
    ControlledCreaturesDiedThisTurn,
    KickCount,
    /// "for each mana spent to cast it" (Verazol, the Split Current).
    ManaSpent,
    LoyaltyCountersOnPlaneswalkersYouControl,
    MagicGamesLost,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EntersWithCounterPlusTail<'a> {
    Unsupported,
    /// "plus <prefix> for each ...": the prefix names the extra counters per
    /// counted object ("an additional +1/+1 counter on it").
    ForEach {
        prefix: &'a [OwnedLexToken],
        for_each: &'a [OwnedLexToken],
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EntersWithCounterConditionShape<'a> {
    AttackedThisTurn,
    SourceWasCast,
    ThisSpellWasKicked,
    ThisSpellEscaped,
    CreatureDiedThisTurn,
    OpponentLostLifeThisTurn,
    PermanentLeftUnderYourControl,
    NotCastOrNoManaSpent,
    XValueAtLeast(&'a [OwnedLexToken]),
    YouCastSpellsThisTurn(&'a [OwnedLexToken]),
    ColorsOfManaSpent(&'a [OwnedLexToken]),
}

pub fn parse_etb_trigger_intro_prefix_tokens(tokens: &[OwnedLexToken]) -> Option<EtbTriggerIntro> {
    primitives::parse_prefix(tokens, parse_etb_trigger_intro_lexed).map(|(intro, _)| intro)
}

pub fn parse_etb_source_reference_tokens(tokens: &[OwnedLexToken]) -> Option<EtbSourceReference> {
    crate::grammar::primitives::probe_all(
        tokens,
        parse_etb_source_reference_lexed,
        "etb-source-reference",
    )
}

pub fn parse_enters_with_counter_condition_tail_tokens(
    tokens: &[OwnedLexToken],
) -> Option<EntersWithCounterConditionTail<'_>> {
    crate::grammar::primitives::probe_all(
        tokens,
        parse_enters_with_counter_condition_tail_lexed,
        "enters-with-counter-condition-tail",
    )
}

pub fn parse_enters_with_counters_clause_tokens(
    tokens: &[OwnedLexToken],
) -> Option<EntersWithCountersClause<'_>> {
    crate::grammar::primitives::probe_all(
        tokens,
        parse_enters_with_counters_clause_lexed,
        "enters-with-counters-clause",
    )
}

pub fn parse_enters_tapped_with_counters_clause_tokens(
    tokens: &[OwnedLexToken],
) -> Option<EntersTappedWithCountersClause<'_>> {
    crate::grammar::primitives::probe_all(
        tokens,
        parse_enters_tapped_with_counters_clause_lexed,
        "enters-tapped-with-counters-clause",
    )
}

pub fn parse_enters_with_counter_choice_tokens(
    tokens: &[OwnedLexToken],
) -> Option<EntersWithCounterChoice> {
    crate::grammar::primitives::probe_all(
        tokens,
        parse_enters_with_counter_choice_lexed,
        "enters-with-counter-choice",
    )
}

pub fn parse_enters_with_dual_for_each_counter_tokens(
    tokens: &[OwnedLexToken],
) -> Option<EntersWithDualForEachCounterShape> {
    crate::grammar::primitives::probe_all(
        tokens,
        parse_enters_with_dual_for_each_counter,
        "enters-with dual for-each counter",
    )
}

fn counter_noun(input: &mut LexStream<'_>) -> WResult<()> {
    alt((primitives::kw("counter"), primitives::kw("counters")))
        .void()
        .parse_next(input)
}

fn parse_fixed_counter_clause(input: &mut LexStream<'_>) -> WResult<(CounterType, i32)> {
    let count = alt((
        alt((primitives::kw("a"), primitives::kw("an"))).value(1_u32),
        leaf::parse_leaf_number_prefix_lexed,
    ))
    .parse_next(input)?;
    let descriptor = repeat_till(1.., any.void(), peek(counter_noun))
        .map(|((), _)| ())
        .take()
        .parse_next(input)?;
    counter_noun.parse_next(input)?;
    let counter_type = filters::parse_counter_type_from_tokens(descriptor)
        .ok_or_else(|| primitives::backtrack_err("dual ETB counters", "known counter type"))?;
    let count = i32::try_from(count)
        .map_err(|_| primitives::backtrack_err("dual ETB counters", "signed counter count"))?;
    Ok((counter_type, count))
}

fn parse_second_for_each_counter_start(input: &mut LexStream<'_>) -> WResult<()> {
    primitives::kw("and").parse_next(input)?;
    parse_fixed_counter_clause(input)?;
    primitives::phrase(&["on", "it", "for", "each"])
        .void()
        .parse_next(input)
}

fn count_matching_filter(filter: crate::target::ObjectFilter, multiplier: i32) -> Value {
    if multiplier == 1 {
        Value::Count(filter)
    } else {
        Value::CountScaled(filter, multiplier)
    }
}

fn parse_enters_with_dual_for_each_counter(
    input: &mut LexStream<'_>,
) -> WResult<EntersWithDualForEachCounterShape> {
    let subject_tokens = repeat_till(1.., any.void(), peek(parse_enter_or_enters))
        .map(|((), _)| ())
        .take()
        .parse_next(input)?;
    parse_enter_or_enters.parse_next(input)?;
    primitives::kw("with").parse_next(input)?;
    let (first_counter_type, first_multiplier) = parse_fixed_counter_clause(input)?;
    primitives::phrase(&["on", "it", "for", "each"]).parse_next(input)?;
    let first_filter_tokens =
        repeat_till(1.., any.void(), peek(alt((
            parse_second_for_each_counter_start,
            primitives::phrase(&["and", "each"]).void(),
        ))))
            .map(|((), _)| ())
            .take()
            .parse_next(input)?;
    primitives::kw("and").parse_next(input)?;
    let (second_counter_type, second_multiplier) = if opt(primitives::kw("each")).parse_next(input)?.is_some() {
        // The omitted counter clause distributes over both quantified groups.
        (first_counter_type, first_multiplier)
    } else {
        let second = parse_fixed_counter_clause(input)?;
        primitives::phrase(&["on", "it", "for", "each"]).parse_next(input)?;
        second
    };
    let second_filter_tokens = repeat_till(1.., any.void(), peek(primitives::sentence_end()))
        .map(|((), _)| ())
        .take()
        .parse_next(input)?;
    primitives::sentence_end().parse_next(input)?;

    if parse_etb_source_reference_tokens(subject_tokens).is_none()
        || first_counter_type != second_counter_type
    {
        return Err(primitives::backtrack_err(
            "dual ETB counters",
            "source reference and matching counter types",
        ));
    }
    let first_filter = filters::parse_object_filter_with_grammar_entrypoint_lexed(
        trim_lexed_commas(first_filter_tokens),
        false,
    )
    .map_err(|_| primitives::backtrack_err("dual ETB counters", "first object filter"))?;
    let second_filter = filters::parse_object_filter_with_grammar_entrypoint_lexed(
        trim_lexed_commas(second_filter_tokens),
        false,
    )
    .map_err(|_| primitives::backtrack_err("dual ETB counters", "second object filter"))?;

    Ok(EntersWithDualForEachCounterShape {
        counter_type: first_counter_type,
        count: Value::Add(
            Box::new(count_matching_filter(first_filter, first_multiplier)),
            Box::new(count_matching_filter(second_filter, second_multiplier)),
        ),
    })
}

pub fn parse_enters_with_added_abilities_tail_tokens(
    tokens: &[OwnedLexToken],
) -> Option<EntersWithAddedAbilitiesTail<'_>> {
    crate::grammar::primitives::probe_all(
        tokens,
        parse_enters_with_added_abilities_tail_lexed,
        "enters-with-added-abilities-tail",
    )
    .or_else(|| {
        // The enclosing ETB-counter capture owns terminal punctuation and
        // may hand this leaf parser a quote-open fragment without the closing
        // quote. The opening quote plus exact typed ability body is still a
        // complete proof; do not demote it to a numeric counter tail.
        let (_, tail) = primitives::parse_prefix(
            tokens,
            (
                opt(primitives::kw("and")),
                primitives::kw("with"),
                primitives::quote(),
            )
                .void(),
        )?;
        (!tail
            .iter()
            .any(|token| token.kind == crate::lexer::TokenKind::Quote)
            && parse_can_attack_as_though_no_defender_tokens(tail))
        .then_some(EntersWithAddedAbilitiesTail::CanAttackAsThoughNoDefender)
    })
}

pub fn parse_enters_with_counter_known_for_each_tail_tokens(
    tokens: &[OwnedLexToken],
) -> Option<EntersWithCounterKnownForEachKind> {
    crate::grammar::primitives::probe_all(
        tokens,
        parse_enters_with_counter_known_for_each_tail_lexed,
        "enters-with-counter-known-for-each-tail",
    )
}

pub fn parse_enters_with_counter_for_each_payload_tokens(
    tokens: &[OwnedLexToken],
) -> Option<&[OwnedLexToken]> {
    crate::grammar::primitives::probe_all(
        tokens,
        parse_enters_with_counter_for_each_payload_lexed,
        "enters-with-counter-for-each-tail",
    )
}

pub fn parse_enters_with_counter_equal_to_body_tokens(
    tokens: &[OwnedLexToken],
) -> Option<&[OwnedLexToken]> {
    crate::grammar::primitives::probe_all(
        tokens,
        parse_enters_with_counter_equal_to_body_lexed,
        "enters-with-counter-equal-to-tail",
    )
}

pub fn parse_enters_with_counter_plus_tail_tokens(
    tokens: &[OwnedLexToken],
) -> Option<EntersWithCounterPlusTail<'_>> {
    crate::grammar::primitives::probe_all(
        tokens,
        parse_enters_with_counter_plus_tail_lexed,
        "enters-with-counter-plus-tail",
    )
}

pub fn parse_enters_with_counter_condition_shape_tokens(
    tokens: &[OwnedLexToken],
) -> Option<EntersWithCounterConditionShape<'_>> {
    crate::grammar::primitives::probe_all(
        tokens,
        parse_enters_with_counter_condition_shape_lexed,
        "enters-with-counter-condition",
    )
}

fn parse_etb_trigger_intro_lexed<'a>(input: &mut LexStream<'a>) -> WResult<EtbTriggerIntro> {
    alt((
        primitives::kw("if").value(EtbTriggerIntro::If),
        primitives::kw("when").value(EtbTriggerIntro::When),
        primitives::kw("whenever").value(EtbTriggerIntro::Whenever),
        primitives::kw("as").value(EtbTriggerIntro::As),
        primitives::kw("at").value(EtbTriggerIntro::At),
    ))
    .parse_next(input)
}

fn parse_etb_source_reference_lexed<'a>(input: &mut LexStream<'a>) -> WResult<EtbSourceReference> {
    let tokens = rest.parse_next(input)?;
    let view = TokenWordView::new(tokens);
    let words = view.word_refs();
    if primitives::parse_word_sequence_complete(&words, &["it"]).is_some() {
        Ok(EtbSourceReference::It)
    } else if primitives::parse_word_sequence_complete(&words, &["its"]).is_some() {
        Ok(EtbSourceReference::Its)
    } else if leaf::parse_leaf_this_source_reference_words(&words).is_some() {
        Ok(EtbSourceReference::This)
    } else {
        Err(primitives::backtrack_err(
            "ETB source reference",
            "it, its, or this source",
        ))
    }
}

fn parse_enters_with_counter_condition_tail_lexed<'a>(
    input: &mut LexStream<'a>,
) -> WResult<EntersWithCounterConditionTail<'a>> {
    let kind = alt((
        primitives::kw("if").value(EntersWithCounterConditionTailKind::If),
        primitives::kw("unless").value(EntersWithCounterConditionTailKind::Unless),
    ))
    .parse_next(input)?;
    let condition_tokens = repeat_till(1.., any.void(), peek(primitives::sentence_end()))
        .map(|((), ())| ())
        .take()
        .parse_next(input)?;
    primitives::sentence_end().parse_next(input)?;
    Ok(EntersWithCounterConditionTail {
        kind,
        condition_tokens: trim_lexed_commas(condition_tokens),
    })
}

fn parse_enters_with_counters_clause_lexed<'a>(
    input: &mut LexStream<'a>,
) -> WResult<EntersWithCountersClause<'a>> {
    let subject_tokens = repeat_till(1.., any.void(), peek(parse_enters_or_escapes))
        .map(|((), _)| ())
        .take()
        .parse_next(input)?;
    let (escaped, action_tokens) = parse_enters_or_escapes.with_taken().parse_next(input)?;
    if !escaped {
        opt(primitives::phrase(&["the", "battlefield"])).parse_next(input)?;
    }
    repeat_till(0.., any.void(), peek(primitives::kw("with")))
        .map(|((), _)| ())
        .parse_next(input)?;
    primitives::kw("with").parse_next(input)?;
    let counter_clause_tokens = repeat_till(1.., any.void(), peek(primitives::sentence_end()))
        .map(|((), ())| ())
        .take()
        .parse_next(input)?;
    primitives::sentence_end().parse_next(input)?;
    if subject_tokens.iter().any(|token| {
        matches!(
            token.kind,
            TokenKind::Period | TokenKind::Colon | TokenKind::Semicolon
        )
    }) || parse_etb_source_reference_tokens(subject_tokens).is_none()
        || !tokens_contain_counter_word(counter_clause_tokens)
    {
        return Err(primitives::backtrack_err(
            "enters with counters",
            "source enters or escapes with counters",
        ));
    }
    Ok(EntersWithCountersClause {
        subject_tokens,
        action_tokens,
        counter_clause_tokens,
        escaped,
    })
}

fn parse_enters_tapped_with_counters_clause_lexed<'a>(
    input: &mut LexStream<'a>,
) -> WResult<EntersTappedWithCountersClause<'a>> {
    let subject_tokens = repeat_till(1.., any.void(), peek(parse_enter_or_enters))
        .map(|((), _)| ())
        .take()
        .parse_next(input)?;
    let (_, action_tokens) = parse_enter_or_enters.with_taken().parse_next(input)?;
    let entry_modifier_tokens = repeat_till(1.., any.void(), peek(primitives::kw("with")))
        .map(|((), _)| ())
        .take()
        .parse_next(input)?;
    let (_, with_tokens) = primitives::kw("with").with_taken().parse_next(input)?;
    let counter_clause_tokens = repeat_till(1.., any.void(), peek(primitives::sentence_end()))
        .map(|((), ())| ())
        .take()
        .parse_next(input)?;
    primitives::sentence_end().parse_next(input)?;
    if parse_etb_source_reference_tokens(subject_tokens).is_none()
        || !tokens_contain_word(entry_modifier_tokens, "tapped")
        || !tokens_contain_counter_word(counter_clause_tokens)
    {
        return Err(primitives::backtrack_err(
            "enters tapped with counters",
            "source enters tapped with counters",
        ));
    }
    Ok(EntersTappedWithCountersClause {
        subject_tokens,
        action_tokens,
        entry_modifier_tokens,
        with_tokens,
        counter_clause_tokens,
    })
}

fn parse_enters_with_counter_choice_lexed<'a>(
    input: &mut LexStream<'a>,
) -> WResult<EntersWithCounterChoice> {
    primitives::phrase(&["your", "choice", "of"]).parse_next(input)?;
    let counter_types = alt((
        separated(
            2..,
            parse_counter_choice_type,
            primitives::comma_or_separator,
        ),
        parse_shared_head_counter_choice_types,
    ))
    .parse_next(input)?;
    opt((primitives::kw("on"), primitives::kw("it"))).parse_next(input)?;
    primitives::sentence_end().parse_next(input)?;
    Ok(EntersWithCounterChoice {
        counter_types,
        count: Value::Fixed(1),
    })
}

/// "your choice of a +1/+1, first strike, or vigilance counter" (Denry Klin):
/// the counter kinds share one trailing "counter" noun.
fn parse_shared_head_counter_choice_types<'a>(
    input: &mut LexStream<'a>,
) -> WResult<Vec<CounterType>> {
    opt(alt((primitives::kw("a"), primitives::kw("an")))).parse_next(input)?;
    let descriptor = repeat_till(1.., any.void(), peek(counter_noun))
        .map(|((), _)| ())
        .take()
        .parse_next(input)?;
    counter_noun.parse_next(input)?;
    // Every word must name a counter kind exactly ("first strike" and
    // "double strike" are the two-word kinds); separators are commas and
    // "or". Comma-stripped surfaces ("a +1/+1 first strike or vigilance")
    // still split word by word.
    let fail = || primitives::backtrack_err("shared-head counter choice", "known counter kinds");
    let mut words: Vec<&str> = Vec::new();
    for token in descriptor {
        if token.is_comma() {
            continue;
        }
        words.extend(crate::lexer::parser_token_word_refs(std::slice::from_ref(token)));
    }
    let mut counter_types = Vec::new();
    let mut index = 0usize;
    while index < words.len() {
        let word = words[index];
        if word == "or" {
            index += 1;
            continue;
        }
        if matches!(word, "first" | "double") && words.get(index + 1) == Some(&"strike") {
            counter_types.push(if word == "first" {
                CounterType::FirstStrike
            } else {
                CounterType::DoubleStrike
            });
            index += 2;
            continue;
        }
        let counter_type = filters::parse_counter_type_word(word).ok_or_else(fail)?;
        counter_types.push(counter_type);
        index += 1;
    }
    if counter_types.len() < 2 {
        return Err(fail());
    }
    // Every descriptor word named a counter kind or separated two.
    crate::word_claims::claim_tokens(descriptor);
    Ok(counter_types)
}

fn parse_counter_choice_type<'a>(input: &mut LexStream<'a>) -> WResult<CounterType> {
    opt(alt((primitives::kw("a"), primitives::kw("an")))).parse_next(input)?;
    let descriptor = repeat_till(
        1..,
        any.void(),
        alt((primitives::kw("counter"), primitives::kw("counters"))),
    )
    .map(|((), _)| ())
    .take()
    .parse_next(input)?;
    filters::parse_counter_type_from_tokens(descriptor)
        .ok_or_else(|| primitives::backtrack_err("counter choice", "known counter type"))
}

fn parse_enters_with_added_abilities_tail_lexed<'a>(
    input: &mut LexStream<'a>,
) -> WResult<EntersWithAddedAbilitiesTail<'a>> {
    opt(primitives::kw("and")).parse_next(input)?;
    primitives::kw("with").parse_next(input)?;
    let quoted = opt(primitives::quote()).parse_next(input)?.is_some();
    let ability_tokens = if quoted {
        let ability_tokens = repeat_till(1.., any.void(), peek(primitives::quote()))
            .map(|((), _)| ())
            .take()
            .parse_next(input)?;
        primitives::quote().parse_next(input)?;
        primitives::sentence_end().parse_next(input)?;
        ability_tokens
    } else {
        let ability_tokens = repeat_till(1.., any.void(), peek(primitives::sentence_end()))
            .map(|((), ())| ())
            .take()
            .parse_next(input)?;
        primitives::sentence_end().parse_next(input)?;
        ability_tokens
    };
    if parse_can_attack_as_though_no_defender_tokens(ability_tokens) {
        Ok(EntersWithAddedAbilitiesTail::CanAttackAsThoughNoDefender)
    } else {
        Ok(EntersWithAddedAbilitiesTail::AbilityTokens(ability_tokens))
    }
}

fn parse_enters_with_counter_known_for_each_tail_lexed<'a>(
    input: &mut LexStream<'a>,
) -> WResult<EntersWithCounterKnownForEachKind> {
    alt((
        (
            primitives::phrase(&["for", "each"]),
            alt((primitives::kw("creature"), primitives::kw("creatures"))),
            primitives::phrase(&["that", "died", "this", "turn"]),
            primitives::sentence_end(),
        )
            .value(EntersWithCounterKnownForEachKind::CreaturesDiedThisTurn),
        (
            primitives::phrase(&["for", "each"]),
            alt((primitives::kw("color"), primitives::kw("colour"))),
            primitives::phrase(&["of", "mana", "spent", "to", "cast"]),
            alt((primitives::kw("it"), primitives::kw("this"))),
            primitives::sentence_end(),
        )
            .value(EntersWithCounterKnownForEachKind::ColorsOfManaSpent),
        (
            primitives::phrase(&["for", "each", "mana", "spent", "to", "cast"]),
            alt((primitives::kw("it").void(), primitives::phrase(&["this", "spell"]))),
            primitives::sentence_end(),
        )
            .value(EntersWithCounterKnownForEachKind::ManaSpent),
        (
            primitives::phrase(&["for", "each"]),
            alt((primitives::kw("creature"), primitives::kw("creatures"))),
            primitives::phrase(&["that", "died", "under", "your", "control", "this", "turn"]),
            primitives::sentence_end(),
        )
            .value(EntersWithCounterKnownForEachKind::ControlledCreaturesDiedThisTurn),
        (
            primitives::phrase(&["for", "each", "time"]),
            alt((
                primitives::kw("it").void(),
                primitives::phrase(&["this", "spell"]),
            )),
            primitives::phrase(&["was", crate::keyword_forms::KICKED]),
            primitives::sentence_end(),
        )
            .value(EntersWithCounterKnownForEachKind::KickCount),
        (
            primitives::phrase(&["for", "each", "loyalty"]),
            alt((primitives::kw("counter"), primitives::kw("counters"))),
            primitives::kw("on"),
            alt((
                primitives::kw("planeswalker"),
                primitives::kw("planeswalkers"),
            )),
            primitives::phrase(&["you", "control"]),
            primitives::sentence_end(),
        )
            .value(EntersWithCounterKnownForEachKind::LoyaltyCountersOnPlaneswalkersYouControl),
        (
            primitives::phrase(&["for", "each"]),
            primitives::kw("magic"),
            alt((primitives::kw("game"), primitives::kw("games"))),
            primitives::phrase(&[
                "you",
                "have",
                "lost",
                "to",
                "one",
                "of",
                "your",
                "opponents",
                "since",
                "you",
                "last",
                "won",
                "a",
                "game",
                "against",
                "them",
            ]),
            primitives::sentence_end(),
        )
            .value(EntersWithCounterKnownForEachKind::MagicGamesLost),
    ))
    .parse_next(input)
}

fn parse_enters_with_counter_for_each_payload_lexed<'a>(
    input: &mut LexStream<'a>,
) -> WResult<&'a [OwnedLexToken]> {
    primitives::phrase(&["for", "each"]).parse_next(input)?;
    let payload = repeat_till(1.., any.void(), peek(primitives::sentence_end()))
        .map(|((), ())| ())
        .take()
        .parse_next(input)?;
    primitives::sentence_end().parse_next(input)?;
    Ok(payload)
}

fn parse_enters_with_counter_equal_to_body_lexed<'a>(
    input: &mut LexStream<'a>,
) -> WResult<&'a [OwnedLexToken]> {
    primitives::phrase(&["equal", "to"]).parse_next(input)?;
    let body = repeat_till(1.., any.void(), peek(primitives::sentence_end()))
        .map(|((), ())| ())
        .take()
        .parse_next(input)?;
    primitives::sentence_end().parse_next(input)?;
    Ok(body)
}

fn parse_enters_with_counter_plus_tail_lexed<'a>(
    input: &mut LexStream<'a>,
) -> WResult<EntersWithCounterPlusTail<'a>> {
    primitives::kw("plus").parse_next(input)?;
    let body = repeat_till(0.., any.void(), peek(primitives::sentence_end()))
        .map(|((), ())| ())
        .take()
        .parse_next(input)?;
    primitives::sentence_end().parse_next(input)?;
    let body = trim_lexed_commas(body);
    if body.is_empty() {
        return Ok(EntersWithCounterPlusTail::Unsupported);
    }
    let Some((first, _, _)) =
        primitives::find_prefix(body, || primitives::phrase(&["for", "each"]))
    else {
        return Ok(EntersWithCounterPlusTail::Unsupported);
    };
    Ok(EntersWithCounterPlusTail::ForEach {
        prefix: &body[..first],
        for_each: &body[first..],
    })
}

fn parse_enter_or_enters<'a>(input: &mut LexStream<'a>) -> WResult<()> {
    alt((primitives::kw("enter"), primitives::kw("enters")))
        .void()
        .parse_next(input)
}

fn parse_enters_or_escapes<'a>(input: &mut LexStream<'a>) -> WResult<bool> {
    alt((
        primitives::kw("enters").value(false),
        primitives::kw("escapes").value(true),
    ))
    .parse_next(input)
}

fn tokens_contain_counter_word(tokens: &[OwnedLexToken]) -> bool {
    tokens_contain_word(tokens, "counter") || tokens_contain_word(tokens, "counters")
}

fn tokens_contain_word(tokens: &[OwnedLexToken], expected: &'static str) -> bool {
    let mut input = LexStream::new(tokens);
    repeat_till(0.., any.void(), peek(primitives::kw(expected)))
        .map(|((), _)| ())
        .parse_next(&mut input)
        .is_ok()
}

fn parse_can_attack_as_though_no_defender_tokens(tokens: &[OwnedLexToken]) -> bool {
    primitives::parse_all(
        tokens,
        (
            primitives::phrase(&["this", "creature", "can", "attack", "as", "though", "it"]),
            alt((
                primitives::kw("didnt"),
                primitives::kw("didn't"),
                primitives::kw("doesnt"),
                primitives::kw("doesn't"),
            )),
            primitives::phrase(&["have", "defender"]),
            primitives::sentence_end(),
        ),
        "can-attack-as-though-no-defender",
    )
    .is_ok()
}

#[cfg(test)]
#[path = "counter_entry/tests.rs"]
mod tests;
