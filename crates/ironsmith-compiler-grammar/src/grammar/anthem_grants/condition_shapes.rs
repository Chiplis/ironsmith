use winnow::combinator::{alt, eof, repeat_till};
use winnow::error::ModalResult as WResult;
use winnow::prelude::*;
use winnow::token::any;

use crate::color::Color;
use crate::effect::{Comparison, ValueComparisonOperator};
use crate::object::CounterType;

use super::super::super::lexer::{LexStream, OwnedLexToken, TokenWordView, trim_lexed_commas};
use super::super::{filters, leaf, primitives};
use super::condition_quantities::parse_condition_quantity_prefix;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FixedStaticConditionKind {
    SourceEquipmentAttachedToCreature,
    SourceSpellWasKicked,
    OpponentLostLifeThisTurn,
    YouDidNotCastSpellThisTurn,
    YouCastSpellThisTurn,
    NoCardsInYourLibrary,
    SourceIsOnBattlefield,
    SourceIsNotOnBattlefield,
    SourceDevouredCreature,
    SourceIsSoulbondPaired,
    SourceAttackedThisTurn,
    SourceAttackedBattleThisTurn,
    YouAttackedThisTurn,
    SourceEnteredThisTurn,
    YourTurn,
    SourcePowerEven,
    SourcePowerOdd,
    NotYourTurn,
    YourLifeAtMostHalfStarting,
    YouCommittedCrimeThisTurn,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DevotionPlayerKind {
    You,
    IteratedPlayer,
    Opponent,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DevotionConditionShape {
    pub player: DevotionPlayerKind,
    pub colors: Vec<Color>,
    pub operator: ValueComparisonOperator,
    pub amount: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DevotionConditionError {
    UnsupportedPlayer,
    UnsupportedColor(String),
    MissingColor,
    UnsupportedComparison,
    MissingValue,
    UnsupportedValue(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BlockingSourceConditionShape {
    pub comparison: Comparison,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ConjoinedConditionSplit<'a> {
    pub left_tokens: &'a [OwnedLexToken],
    pub right_tokens: &'a [OwnedLexToken],
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExistentialConditionTail<'a> {
    CardTypesInYourGraveyard {
        threshold: u32,
    },
    CardsInYourGraveyard,
    DistinctCounterTypesAmong {
        filter_tokens: &'a [OwnedLexToken],
    },
    CountersAmong {
        filter_tokens: &'a [OwnedLexToken],
        counter_type: CounterType,
    },
    SourceInGraveyard,
    /// `there are exactly three tide counters on this enchantment`: the
    /// counted objects are counters on the source, not objects of the
    /// source's type.
    CountersOnSource {
        counter_type: Option<CounterType>,
    },
    Generic {
        filter_tokens: &'a [OwnedLexToken],
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ExistentialConditionShape<'a> {
    pub comparison: Comparison,
    pub tail: ExistentialConditionTail<'a>,
    /// Oracle contracted the head: "there's a Lesson card in your graveyard".
    pub contracted: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EnteredCountConditionShape<'a> {
    pub comparison: Comparison,
    pub filter_tokens: &'a [OwnedLexToken],
    pub begins_with_other: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SourceCounterConditionShape {
    pub comparison: Comparison,
    pub counter_type: Option<CounterType>,
    pub pronoun: Option<ironsmith_core::SourceCounterPronounSurface>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SourceCounterConditionError {
    MissingQuantity,
    MissingCounterPhrase,
    UnsupportedTail,
}

pub fn parse_fixed_static_condition_kind(
    tokens: &[OwnedLexToken],
) -> Option<FixedStaticConditionKind> {
    let tokens = super::trim_anthem_clause_tokens(tokens);
    crate::grammar::primitives::probe_all(
        tokens,
        parse_fixed_static_condition_lexed,
        "fixed anthem condition",
    )
}

pub fn parse_life_total_or_less_condition(tokens: &[OwnedLexToken]) -> Option<u32> {
    let tokens = super::trim_anthem_clause_tokens(tokens);
    let (_, tail) = primitives::parse_prefix(tokens, primitives::phrase(&["you", "have"]))?;
    let quantity = parse_condition_quantity_prefix(tail, false, false)?;
    if !parse_complete_phrase(quantity.rest, &["life"]) {
        return None;
    }
    comparison_to_at_most_threshold(quantity.comparison)
}

pub fn parse_devotion_condition_shape(
    tokens: &[OwnedLexToken],
) -> Result<Option<DevotionConditionShape>, DevotionConditionError> {
    let tokens = super::trim_anthem_clause_tokens(tokens);
    let Some((devotion_token, _, after_devotion)) =
        primitives::find_prefix(tokens, || primitives::kw("devotion").void())
    else {
        return Ok(None);
    };
    let Some((_, _, after_to)) =
        primitives::find_prefix(after_devotion, || primitives::kw("to").void())
    else {
        return Ok(None);
    };
    let Some((is_relative, _, after_is)) =
        primitives::find_prefix(after_to, || primitives::kw("is").void())
    else {
        return Ok(None);
    };

    let player = primitives::parse_all(
        &tokens[..devotion_token],
        parse_devotion_player_prefix,
        "devotion player",
    )
    .map_err(|_| DevotionConditionError::UnsupportedPlayer)?;

    let colors = parse_devotion_colors(&after_to[..is_relative])?;

    let Some((operator, amount_tokens)) =
        primitives::parse_prefix(after_is, parse_devotion_comparison)
    else {
        // "is five or greater" / "is three or less": the comparison follows
        // the amount.
        if let Some((amount, rest)) =
            primitives::parse_prefix(after_is, leaf::parse_leaf_number_prefix_lexed)
            && let Some((operator, tail)) =
                primitives::parse_prefix(rest, parse_trailing_devotion_comparison)
            && super::trim_anthem_clause_tokens(tail).is_empty()
        {
            return Ok(Some(DevotionConditionShape {
                player,
                colors,
                operator,
                amount,
            }));
        }
        return Err(DevotionConditionError::UnsupportedComparison);
    };
    if amount_tokens.is_empty() {
        return Err(DevotionConditionError::MissingValue);
    }
    let Some((amount, _)) =
        primitives::parse_prefix(amount_tokens, leaf::parse_leaf_number_prefix_lexed)
    else {
        let word = first_parser_word(amount_tokens).unwrap_or_default();
        return Err(DevotionConditionError::UnsupportedValue(word.to_string()));
    };

    Ok(Some(DevotionConditionShape {
        player,
        colors,
        operator,
        amount,
    }))
}

pub fn parse_x_value_at_least_condition(tokens: &[OwnedLexToken]) -> Option<u32> {
    let tokens = super::trim_anthem_clause_tokens(tokens);
    let (_, tail) = primitives::parse_prefix(tokens, primitives::phrase(&["x", "is"]))?;
    let quantity = parse_condition_quantity_prefix(tail, false, true)?;
    if !quantity.rest.is_empty() {
        return None;
    }
    comparison_to_at_least_threshold(quantity.comparison, false)
}

pub fn parse_blocking_source_condition(
    tokens: &[OwnedLexToken],
) -> Option<BlockingSourceConditionShape> {
    let tokens = super::trim_anthem_clause_tokens(tokens);
    let quantity = parse_condition_quantity_prefix(tokens, true, true)?;
    parse_complete_any_phrase(
        quantity.rest,
        &[
            &["creature", "is", "blocking", "it"],
            &["creature", "is", "blocking", "this", "creature"],
            &["creatures", "are", "blocking", "it"],
            &["creatures", "are", "blocking", "this", "creature"],
        ],
    )
    .then_some(BlockingSourceConditionShape {
        comparison: quantity.comparison,
    })
}

/// Read the blocker relation independently of its ordinary object filter.
pub fn parse_source_blocked_by_filter(tokens: &[OwnedLexToken]) -> Option<&[OwnedLexToken]> {
    let tokens = super::trim_anthem_clause_tokens(tokens);
    let (relation, _, tail) = primitives::find_prefix(tokens, || {
        primitives::phrase(&["blocked", "by"])
    })?;
    let mut subject = &tokens[..relation];
    if subject.last().is_some_and(|token| parse_complete_any_phrase(std::slice::from_ref(token), &[&["is"]])) {
        subject = &subject[..subject.len() - 1];
    }
    (is_source_condition_subject(subject) && !tail.is_empty()).then_some(tail)
}

pub fn parse_source_in_graveyard_condition(tokens: &[OwnedLexToken]) -> bool {
    let tokens = super::trim_anthem_clause_tokens(tokens);
    let Some((relation_token, _, tail)) = primitives::find_prefix(tokens, || {
        alt((primitives::kw("is"), primitives::kw("are"))).void()
    }) else {
        return false;
    };
    relation_token > 0
        && is_source_condition_subject(&tokens[..relation_token])
        && parse_complete_any_phrase(tail, &[&["in", "your", "graveyard"], &["in", "graveyard"]])
}

pub fn parse_conjoined_condition_splits(
    tokens: &[OwnedLexToken],
) -> Vec<ConjoinedConditionSplit<'_>> {
    let tokens = super::trim_anthem_clause_tokens(tokens);
    let mut splits = Vec::new();
    let mut search_start = 0usize;
    while search_start < tokens.len() {
        let Some((relative, _, _)) =
            primitives::find_prefix(&tokens[search_start..], || primitives::kw("and").void())
        else {
            break;
        };
        let and_token = search_start + relative;
        let left_tokens = trim_lexed_commas(&tokens[..and_token]);
        let right_tokens = trim_lexed_commas(&tokens[and_token + 1..]);
        if !left_tokens.is_empty() && !right_tokens.is_empty() {
            splits.push(ConjoinedConditionSplit {
                left_tokens,
                right_tokens,
            });
        }
        search_start = and_token + 1;
    }
    splits
}

pub fn parse_existential_condition_shape(
    tokens: &[OwnedLexToken],
) -> Result<Option<ExistentialConditionShape<'_>>, ()> {
    let tokens = super::trim_anthem_clause_tokens(tokens);
    let Some((singular, quantified)) = primitives::parse_prefix(tokens, parse_existential_head)
    else {
        return Ok(None);
    };
    let quantity = parse_condition_quantity_prefix(quantified, singular, true).ok_or(())?;
    let contracted = tokens
        .first()
        .is_some_and(|token| token.is_any_word(&["there's", "theres"]));

    if quantity.consumed > 0
        && let Some(threshold) = comparison_to_at_least_threshold(quantity.comparison, true)
        && is_card_types_in_graveyard_metric(quantity.rest)
    {
        return Ok(Some(ExistentialConditionShape {
            comparison: quantity.comparison,
            tail: ExistentialConditionTail::CardTypesInYourGraveyard { threshold },
            contracted,
        }));
    }

    // "Another" supplies a minimum of one and excludes the source. Keep it
    // in the object phrase after reading its quantitative meaning.
    let object_tokens = if quantified.first().is_some_and(|token| token.is_word("another")) {
        quantified
    } else {
        quantity.rest
    };
    let filter_tokens = strip_leading_card_noun(object_tokens);
    let tail = if parse_complete_phrase(filter_tokens, &["in", "your", "graveyard"]) {
        ExistentialConditionTail::CardsInYourGraveyard
    } else if let Some((_, among_filter)) = primitives::parse_prefix(
        filter_tokens,
        primitives::phrase(&["different", "kinds", "of", "counters", "among"]),
    ) {
        ExistentialConditionTail::DistinctCounterTypesAmong {
            filter_tokens: among_filter,
        }
    } else if let Some((counter_type, among_filter)) = parse_counter_among_tail(filter_tokens) {
        ExistentialConditionTail::CountersAmong {
            filter_tokens: among_filter,
            counter_type,
        }
    } else if parse_source_in_graveyard_condition(filter_tokens) {
        ExistentialConditionTail::SourceInGraveyard
    } else if let Some(counter_type) = parse_counters_on_source_tail(filter_tokens) {
        ExistentialConditionTail::CountersOnSource { counter_type }
    } else {
        ExistentialConditionTail::Generic { filter_tokens }
    };

    Ok(Some(ExistentialConditionShape {
        comparison: quantity.comparison,
        tail,
        contracted,
    }))
}

pub fn parse_entered_count_condition(
    tokens: &[OwnedLexToken],
) -> Option<EnteredCountConditionShape<'_>> {
    let tokens = super::trim_anthem_clause_tokens(tokens);
    primitives::find_prefix(tokens, || primitives::kw("entered").void())?;
    let quantity = parse_condition_quantity_prefix(tokens, true, true)?;
    let begins_with_other = primitives::parse_prefix(
        quantity.rest,
        alt((primitives::kw("other"), primitives::kw("another"))).void(),
    )
    .is_some();
    Some(EnteredCountConditionShape {
        comparison: quantity.comparison,
        filter_tokens: quantity.rest,
        begins_with_other,
    })
}

pub fn parse_source_counter_condition(
    tokens: &[OwnedLexToken],
) -> Result<Option<SourceCounterConditionShape>, SourceCounterConditionError> {
    let tokens = super::trim_anthem_clause_tokens(tokens);
    let Some((relation_token, _, quantified)) = primitives::find_prefix(tokens, || {
        alt((primitives::kw("has"), primitives::kw("have"))).void()
    }) else {
        return Ok(None);
    };
    if relation_token == 0 || !is_source_condition_subject(&tokens[..relation_token]) {
        return Ok(None);
    }

    let quantity = parse_condition_quantity_prefix(quantified, true, true)
        .ok_or(SourceCounterConditionError::MissingQuantity)?;
    let Some((counter_token, _, tail)) = primitives::find_prefix(quantity.rest, || {
        alt((primitives::kw("counter"), primitives::kw("counters"))).void()
    }) else {
        return Err(SourceCounterConditionError::MissingCounterPhrase);
    };

    let counter_type = (counter_token > 0)
        .then(|| filters::parse_counter_type_from_tokens(&quantity.rest[..counter_token]))
        .flatten();
    if primitives::parse_prefix(
        tail,
        primitives::any_phrase(&[
            &["on", "it"],
            &["on", "this"],
            &["on", "him"],
            &["on", "her"],
        ]),
    )
    .is_none()
    {
        return Err(SourceCounterConditionError::UnsupportedTail);
    }
    let tail_words = TokenWordView::new(tail).to_word_refs();
    let pronoun = crate::word_primitives::matching_value(
        &tail_words,
        &[
            (
                &["on", "him"][..],
                ironsmith_core::SourceCounterPronounSurface::Him,
            ),
            (
                &["on", "her"][..],
                ironsmith_core::SourceCounterPronounSurface::Her,
            ),
        ],
    );

    Ok(Some(SourceCounterConditionShape {
        comparison: quantity.comparison,
        counter_type,
        pronoun,
    }))
}

fn parse_fixed_static_condition_lexed(
    input: &mut LexStream<'_>,
) -> WResult<FixedStaticConditionKind> {
    alt((
        parse_fixed_group_one,
        parse_fixed_group_two,
        parse_fixed_group_three,
    ))
    .parse_next(input)
}

fn parse_fixed_group_one(input: &mut LexStream<'_>) -> WResult<FixedStaticConditionKind> {
    alt((
        primitives::any_phrase(&[
            &["this", "equipment", "is", "attached", "to", "a", "creature"],
            &["this", "equipment", "attached", "to", "a", "creature"],
        ])
        .value(FixedStaticConditionKind::SourceEquipmentAttachedToCreature),
        primitives::any_phrase(&[
            &["this", "spell", "was", crate::keyword_forms::KICKED],
            &["it", "was", crate::keyword_forms::KICKED],
        ])
        .value(FixedStaticConditionKind::SourceSpellWasKicked),
        primitives::any_phrase(&[
            &["an", "opponent", "lost", "life", "this", "turn"],
            &[
                "one",
                "or",
                "more",
                "opponents",
                "lost",
                "life",
                "this",
                "turn",
            ],
        ])
        .value(FixedStaticConditionKind::OpponentLostLifeThisTurn),
        parse_you_did_not_cast_spell.value(FixedStaticConditionKind::YouDidNotCastSpellThisTurn),
        parse_you_cast_spell.value(FixedStaticConditionKind::YouCastSpellThisTurn),
        primitives::any_phrase(&[
            &["there", "are", "no", "cards", "in", "your", "library"],
            &["your", "library", "has", "no", "cards", "in", "it"],
        ])
        .value(FixedStaticConditionKind::NoCardsInYourLibrary),
        primitives::any_phrase(&[
            &["this", "creature", "is", "on", "the", "battlefield"],
            &["this", "permanent", "is", "on", "the", "battlefield"],
            &["this", "is", "on", "the", "battlefield"],
            &["it", "is", "on", "the", "battlefield"],
        ])
        .value(FixedStaticConditionKind::SourceIsOnBattlefield),
        primitives::any_phrase(&[
            &["this", "creature", "isn't", "on", "the", "battlefield"],
            &["this", "permanent", "isn't", "on", "the", "battlefield"],
            &["this", "card", "isn't", "on", "the", "battlefield"],
            &["this", "isn't", "on", "the", "battlefield"],
            &["it", "isn't", "on", "the", "battlefield"],
            &["this", "creature", "isnt", "on", "the", "battlefield"],
            &["this", "permanent", "isnt", "on", "the", "battlefield"],
            &["this", "card", "isnt", "on", "the", "battlefield"],
            &["this", "isnt", "on", "the", "battlefield"],
            &["it", "isnt", "on", "the", "battlefield"],
            &["this", "creature", "is", "not", "on", "the", "battlefield"],
            &["this", "permanent", "is", "not", "on", "the", "battlefield"],
            &["this", "card", "is", "not", "on", "the", "battlefield"],
            &["this", "is", "not", "on", "the", "battlefield"],
            &["it", "is", "not", "on", "the", "battlefield"],
        ])
        .value(FixedStaticConditionKind::SourceIsNotOnBattlefield),
    ))
    .parse_next(input)
}

fn parse_fixed_group_two(input: &mut LexStream<'_>) -> WResult<FixedStaticConditionKind> {
    alt((
        primitives::any_phrase(&[
            &["it", "devoured", "a", "creature"],
            &["it", "devoured", "one", "or", "more", "creatures"],
            &["this", "creature", "devoured", "a", "creature"],
            &[
                "this",
                "creature",
                "devoured",
                "one",
                "or",
                "more",
                "creatures",
            ],
        ])
        .value(FixedStaticConditionKind::SourceDevouredCreature),
        primitives::any_phrase(&[
            &["this", "is", "paired", "with", "another", "creature"],
            &[
                "this", "creature", "is", "paired", "with", "another", "creature",
            ],
            &["it", "is", "paired", "with", "another", "creature"],
        ])
        .value(FixedStaticConditionKind::SourceIsSoulbondPaired),
        primitives::any_phrase(&[
            &["it", "attacked", "a", "battle", "this", "turn"],
            &[
                "this", "creature", "attacked", "a", "battle", "this", "turn",
            ],
            &[
                "this",
                "permanent",
                "attacked",
                "a",
                "battle",
                "this",
                "turn",
            ],
            &[
                "that", "creature", "attacked", "a", "battle", "this", "turn",
            ],
        ])
        .value(FixedStaticConditionKind::SourceAttackedBattleThisTurn),
        primitives::any_phrase(&[
            &["it", "attacked", "this", "turn"],
            &["this", "creature", "attacked", "this", "turn"],
            &["this", "permanent", "attacked", "this", "turn"],
            &["that", "creature", "attacked", "this", "turn"],
        ])
        .value(FixedStaticConditionKind::SourceAttackedThisTurn),
        primitives::phrase(&["you", "attacked", "this", "turn"])
            .value(FixedStaticConditionKind::YouAttackedThisTurn),
        primitives::any_phrase(&[
            &["it", "entered", "this", "turn"],
            &["this", "creature", "entered", "this", "turn"],
            &["this", "permanent", "entered", "this", "turn"],
        ])
        .value(FixedStaticConditionKind::SourceEnteredThisTurn),
        parse_your_turn.value(FixedStaticConditionKind::YourTurn),
    ))
    .parse_next(input)
}

fn parse_fixed_group_three(input: &mut LexStream<'_>) -> WResult<FixedStaticConditionKind> {
    alt((
        parse_source_power_parity
            .verify(|even| *even)
            .value(FixedStaticConditionKind::SourcePowerEven),
        parse_source_power_parity
            .verify(|even| !*even)
            .value(FixedStaticConditionKind::SourcePowerOdd),
        parse_not_your_turn.value(FixedStaticConditionKind::NotYourTurn),
        primitives::phrase(&[
            "your", "life", "total", "is", "less", "than", "or", "equal", "to", "half", "your",
            "starting", "life", "total",
        ])
        .value(FixedStaticConditionKind::YourLifeAtMostHalfStarting),
        parse_you_committed_crime.value(FixedStaticConditionKind::YouCommittedCrimeThisTurn),
    ))
    .parse_next(input)
}

fn parse_you_did_not_cast_spell(input: &mut LexStream<'_>) -> WResult<()> {
    alt((
        (
            primitives::kw("you"),
            alt((primitives::kw("haven't"), primitives::kw("havent"))),
            primitives::phrase(&["cast", "a", "spell", "this", "turn"]),
        )
            .void(),
        primitives::phrase(&["you", "have", "not", "cast", "a", "spell", "this", "turn"]),
        (
            primitives::kw("you"),
            alt((primitives::kw("didn't"), primitives::kw("didnt"))),
            primitives::phrase(&["cast", "a", "spell", "this", "turn"]),
        )
            .void(),
        primitives::phrase(&["you", "did", "not", "cast", "a", "spell", "this", "turn"]),
    ))
    .void()
    .parse_next(input)
}

fn parse_you_cast_spell(input: &mut LexStream<'_>) -> WResult<()> {
    alt((
        (
            alt((primitives::kw("you've"), primitives::kw("youve"))),
            primitives::phrase(&["cast", "a", "spell", "this", "turn"]),
        )
            .void(),
        primitives::phrase(&["you", "ve", "cast", "a", "spell", "this", "turn"]),
        primitives::phrase(&["you", "have", "cast", "a", "spell", "this", "turn"]),
        primitives::phrase(&["you", "cast", "a", "spell", "this", "turn"]),
    ))
    .void()
    .parse_next(input)
}

fn parse_your_turn(input: &mut LexStream<'_>) -> WResult<()> {
    alt((
        primitives::phrase(&["it", "is", "your", "turn"]),
        (
            alt((primitives::kw("it's"), primitives::kw("its"))),
            primitives::phrase(&["your", "turn"]),
        )
            .void(),
    ))
    .parse_next(input)
}

fn parse_not_your_turn(input: &mut LexStream<'_>) -> WResult<()> {
    alt((
        primitives::phrase(&["it", "is", "not", "your", "turn"]),
        (
            alt((primitives::kw("it's"), primitives::kw("its"))),
            primitives::phrase(&["not", "your", "turn"]),
        )
            .void(),
    ))
    .parse_next(input)
}

fn parse_source_power_parity(input: &mut LexStream<'_>) -> WResult<bool> {
    alt((
        primitives::kw("this's"),
        primitives::kw("thiss"),
        primitives::kw("this"),
    ))
    .parse_next(input)?;
    primitives::phrase(&["power", "is"]).parse_next(input)?;
    alt((
        primitives::kw("even").value(true),
        primitives::kw("odd").value(false),
    ))
    .parse_next(input)
}

fn parse_you_committed_crime(input: &mut LexStream<'_>) -> WResult<()> {
    alt((
        (
            alt((primitives::kw("you've"), primitives::kw("youve"))),
            primitives::phrase(&["committed", "a", "crime", "this", "turn"]),
        )
            .void(),
        primitives::phrase(&["you", "ve", "committed", "a", "crime", "this", "turn"]),
        primitives::phrase(&["you", "have", "committed", "a", "crime", "this", "turn"]),
    ))
    .void()
    .parse_next(input)
}

fn parse_devotion_player_prefix(input: &mut LexStream<'_>) -> WResult<DevotionPlayerKind> {
    let (_, player): ((), DevotionPlayerKind) =
        repeat_till(0.., any.void(), parse_devotion_player).parse_next(input)?;
    eof.parse_next(input)?;
    Ok(player)
}

fn parse_devotion_player(input: &mut LexStream<'_>) -> WResult<DevotionPlayerKind> {
    alt((
        primitives::kw("your").value(DevotionPlayerKind::You),
        primitives::kw("their").value(DevotionPlayerKind::IteratedPlayer),
        alt((
            primitives::kw("opponent"),
            primitives::kw("opponents"),
            primitives::kw("opponent's"),
            primitives::kw("opponents'"),
        ))
        .value(DevotionPlayerKind::Opponent),
    ))
    .parse_next(input)
}

fn parse_devotion_colors(tokens: &[OwnedLexToken]) -> Result<Vec<Color>, DevotionConditionError> {
    let mut colors = Vec::new();
    for (index, token) in tokens.iter().enumerate() {
        if token.is_comma() {
            continue;
        }
        if token.is_word("and") {
            // "red and green": the colors' connector.
            crate::word_claims::claim_tokens(&tokens[index..=index]);
            continue;
        }
        if token.as_word().is_none() {
            return Err(DevotionConditionError::UnsupportedColor(String::new()));
        }
        let word = token.parser_text();
        let Some(color) = Color::from_name(word) else {
            return Err(DevotionConditionError::UnsupportedColor(word.to_string()));
        };
        colors.push(color);
        // The color word names the devotion this condition counts.
        crate::word_claims::claim_tokens(&tokens[index..=index]);
    }
    if colors.is_empty() {
        return Err(DevotionConditionError::MissingColor);
    }
    Ok(colors)
}

fn parse_devotion_comparison(input: &mut LexStream<'_>) -> WResult<ValueComparisonOperator> {
    alt((
        primitives::phrase(&["less", "than", "or", "equal", "to"])
            .value(ValueComparisonOperator::LessThanOrEqual),
        primitives::phrase(&["less", "than"]).value(ValueComparisonOperator::LessThan),
        primitives::phrase(&["greater", "than", "or", "equal", "to"])
            .value(ValueComparisonOperator::GreaterThanOrEqual),
        primitives::phrase(&["greater", "than"]).value(ValueComparisonOperator::GreaterThan),
        primitives::phrase(&["equal", "to"]).value(ValueComparisonOperator::Equal),
        primitives::phrase(&["not", "equal", "to"]).value(ValueComparisonOperator::NotEqual),
    ))
    .parse_next(input)
}

fn parse_trailing_devotion_comparison(
    input: &mut LexStream<'_>,
) -> WResult<ValueComparisonOperator> {
    alt((
        alt((primitives::phrase(&["or", "greater"]), primitives::phrase(&["or", "more"])))
            .value(ValueComparisonOperator::GreaterThanOrEqual),
        alt((primitives::phrase(&["or", "less"]), primitives::phrase(&["or", "fewer"])))
            .value(ValueComparisonOperator::LessThanOrEqual),
    ))
    .parse_next(input)
}

fn parse_existential_head(input: &mut LexStream<'_>) -> WResult<bool> {
    alt((
        alt((primitives::kw("theres"), primitives::kw("there's"))).value(true),
        (
            primitives::kw("there"),
            alt((
                primitives::kw("is").value(true),
                primitives::kw("are").value(false),
            )),
        )
            .map(|(_, singular)| singular),
    ))
    .parse_next(input)
}

fn is_card_types_in_graveyard_metric(tokens: &[OwnedLexToken]) -> bool {
    let tokens = if primitives::parse_prefix(
        tokens,
        alt((primitives::kw("card"), primitives::kw("cards"))).void(),
    )
    .is_some_and(|(_, rest)| {
        primitives::parse_prefix(
            rest,
            alt((primitives::kw("type"), primitives::kw("types"))).void(),
        )
        .is_none()
    }) {
        primitives::parse_prefix(
            tokens,
            alt((primitives::kw("card"), primitives::kw("cards"))).void(),
        )
        .map(|(_, rest)| rest)
        .unwrap_or(tokens)
    } else {
        tokens
    };
    parse_complete_any_phrase(
        tokens,
        &[
            &["card", "type", "among", "cards", "in", "your", "graveyard"],
            &["card", "types", "among", "cards", "in", "your", "graveyard"],
        ],
    )
}

fn strip_leading_card_noun(tokens: &[OwnedLexToken]) -> &[OwnedLexToken] {
    // "card types among ..." names an aggregate metric, not a card noun;
    // stripping "card" would leave "types among ..." for the object-filter
    // fallback and count cards instead of distinct card types.
    if tokens.first().is_some_and(|token| token.is_word("card"))
        && tokens
            .get(1)
            .is_some_and(|token| token.is_word("type") || token.is_word("types"))
    {
        return tokens;
    }
    primitives::parse_prefix(
        tokens,
        alt((primitives::kw("card"), primitives::kw("cards"))).void(),
    )
    .map(|(_, rest)| rest)
    .unwrap_or(tokens)
}

fn parse_counter_among_tail(tokens: &[OwnedLexToken]) -> Option<(CounterType, &[OwnedLexToken])> {
    let (counter_token, _, filter_tokens) = primitives::find_prefix(tokens, || {
        (
            alt((primitives::kw("counter"), primitives::kw("counters"))),
            primitives::kw("among"),
        )
            .void()
    })?;
    if counter_token == 0 {
        return None;
    }
    let descriptor = TokenWordView::new(&tokens[..counter_token]);
    let word = descriptor.get(descriptor.len().checked_sub(1)?)?;
    Some((filters::parse_counter_type_word(word)?, filter_tokens))
}

/// `[kind] counter(s) on (it | this <noun>)`. Returns the optional counter
/// kind when the whole tail names counters on the source.
fn parse_counters_on_source_tail(tokens: &[OwnedLexToken]) -> Option<Option<CounterType>> {
    let (counter_token, _, holder) = primitives::find_prefix(tokens, || {
        (
            alt((primitives::kw("counter"), primitives::kw("counters"))),
            primitives::kw("on"),
        )
            .void()
    })?;
    if holder.is_empty() || !is_source_condition_subject(holder) {
        return None;
    }
    if counter_token == 0 {
        return Some(None);
    }
    Some(Some(filters::parse_counter_type_from_tokens(
        &tokens[..counter_token],
    )?))
}

fn is_source_condition_subject(tokens: &[OwnedLexToken]) -> bool {
    if parse_complete_any_phrase(tokens, &[&["it"], &["its"], &["it's"]]) {
        return true;
    }
    let view = TokenWordView::new(tokens);
    crate::util::is_source_reference_words(&view.word_refs())
}

fn first_parser_word(tokens: &[OwnedLexToken]) -> Option<&str> {
    primitives::find_prefix(tokens, || primitives::word_parser_text).map(|(_, word, _)| word)
}

fn comparison_to_at_least_threshold(comparison: Comparison, allow_equal: bool) -> Option<u32> {
    match comparison {
        Comparison::GreaterThanOrEqual(value) if value >= 0 => Some(value as u32),
        Comparison::GreaterThan(value) if value >= -1 => Some((value + 1) as u32),
        Comparison::Equal(value) if allow_equal && value >= 0 => Some(value as u32),
        _ => None,
    }
}

fn comparison_to_at_most_threshold(comparison: Comparison) -> Option<u32> {
    match comparison {
        Comparison::LessThanOrEqual(value) if value >= 0 => Some(value as u32),
        Comparison::LessThan(value) if value > 0 => Some((value - 1) as u32),
        _ => None,
    }
}

fn parse_complete_phrase(tokens: &[OwnedLexToken], words: &'static [&'static str]) -> bool {
    primitives::parse_all(tokens, primitives::phrase(words), "anthem condition phrase").is_ok()
}

fn parse_complete_any_phrase(
    tokens: &[OwnedLexToken],
    phrases: &[&'static [&'static str]],
) -> bool {
    primitives::parse_all(
        tokens,
        primitives::any_phrase(phrases),
        "anthem condition phrase",
    )
    .is_ok()
}

#[cfg(test)]
#[path = "condition_shapes_inline_tests.rs"]
mod tests;
