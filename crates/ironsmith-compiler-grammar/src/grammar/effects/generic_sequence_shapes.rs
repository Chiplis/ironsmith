use winnow::combinator::{alt, opt};
use winnow::error::ModalResult as WResult;
use winnow::prelude::*;

use crate::grammar::{leaf, primitives};
use crate::lexer::{LexStream, LexedClause, OwnedLexToken};
use crate::mana::ManaCost;
use crate::util::trim_edge_punctuation_tokens;

#[derive(Debug, Clone, Copy)]
pub struct DestroyConsultLoopShape<'a> {
    pub consult_tokens: &'a [OwnedLexToken],
}

#[derive(Debug, Clone, Copy)]
pub struct FlashbackGrantShape<'a> {
    pub target_tokens: &'a [OwnedLexToken],
}

#[derive(Debug, Clone, Copy)]
pub struct EachPlayerRevealTypesShape<'a> {
    pub battlefield_filter_tokens: &'a [OwnedLexToken],
    pub extra_filter_tokens: Option<&'a [OwnedLexToken]>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DelayedUpkeepPaymentShape {
    pub mana: ManaCost,
}

#[derive(Debug, Clone, Copy)]
pub struct StartingEachPlayerOptionalRepeatShape<'a> {
    /// The first sentence with the participant-ordering prefix removed.
    ///
    /// Keeping the ordinary `each player may ...` clause lets the existing
    /// effect parser produce the complete typed optional action instead of
    /// teaching the sequence recognizer about individual action families.
    pub each_player_clause_tokens: &'a [OwnedLexToken],
}

fn trimmed(tokens: &[OwnedLexToken]) -> &[OwnedLexToken] {
    trim_edge_punctuation_tokens(tokens)
}

fn article<'a>(input: &mut LexStream<'a>) -> WResult<()> {
    alt((
        primitives::kw("the"),
        primitives::kw("a"),
        primitives::kw("an"),
    ))
    .void()
    .parse_next(input)
}

fn exact_unit<'a>(
    tokens: &'a [OwnedLexToken],
    parser: fn(&mut LexStream<'a>) -> WResult<()>,
) -> bool {
    primitives::parse_prefix(trimmed(tokens), parser)
        .is_some_and(|(_, rest)| trimmed(rest).is_empty())
}

fn is_article_token(token: &OwnedLexToken) -> bool {
    exact_unit(std::slice::from_ref(token), article)
}

fn without_articles(tokens: &[OwnedLexToken]) -> Vec<OwnedLexToken> {
    tokens
        .iter()
        .filter(|token| !is_article_token(token))
        .cloned()
        .collect()
}

fn exile_top_card<'a>(input: &mut LexStream<'a>) -> WResult<()> {
    primitives::phrase(&["exile", "top", "card", "of", "your", "library"])
        .void()
        .parse_next(input)
}

fn iterative_keep<'a>(input: &mut LexStream<'a>) -> WResult<()> {
    alt((
        primitives::phrase(&[
            "you", "may", "put", "that", "card", "into", "your", "hand", "unless", "it", "has",
            "same", "name", "as", "another", "card", "exiled", "this", "way",
        ]),
        primitives::phrase(&[
            "you", "may", "put", "it", "into", "your", "hand", "unless", "it", "has", "same",
            "name", "as", "another", "card", "exiled", "this", "way",
        ]),
    ))
    .void()
    .parse_next(input)
}

fn iterative_repeat<'a>(input: &mut LexStream<'a>) -> WResult<()> {
    (
        primitives::phrase(&[
            "repeat", "this", "process", "until", "you", "put", "card", "into", "your", "hand",
            "or", "you", "exile", "two", "cards", "with", "same", "name",
        ]),
        opt(primitives::comma()),
        primitives::phrase(&["whichever", "comes", "first"]),
    )
        .void()
        .parse_next(input)
}

pub fn parse_iterative_library_sequence_shape(
    first: &[OwnedLexToken],
    second: &[OwnedLexToken],
    third: &[OwnedLexToken],
) -> bool {
    exact_unit(&without_articles(first), exile_top_card)
        && exact_unit(&without_articles(second), iterative_keep)
        && exact_unit(&without_articles(third), iterative_repeat)
}

fn pay_life_start<'a>(input: &mut LexStream<'a>) -> WResult<()> {
    primitives::phrase(&["starting", "with", "you"]).parse_next(input)?;
    opt(primitives::comma()).parse_next(input)?;
    primitives::phrase(&[
        "each", "player", "may", "pay", "any", "amount", "of", "life",
    ])
    .void()
    .parse_next(input)
}

fn pay_life_repeat<'a>(input: &mut LexStream<'a>) -> WResult<()> {
    primitives::phrase(&[
        "repeat", "this", "process", "until", "no", "one", "pays", "life",
    ])
    .void()
    .parse_next(input)
}

fn create_rats<'a>(input: &mut LexStream<'a>) -> WResult<()> {
    primitives::phrase(&[
        "each", "player", "creates", "1/1", "black", "rat", "creature", "token", "for", "each",
        "1", "life", "they", "paid", "this", "way",
    ])
    .void()
    .parse_next(input)
}

pub fn parse_each_player_pay_life_sequence_shape(
    first: &[OwnedLexToken],
    second: &[OwnedLexToken],
    third: &[OwnedLexToken],
) -> bool {
    exact_unit(&without_articles(first), pay_life_start)
        && exact_unit(&without_articles(second), pay_life_repeat)
        && exact_unit(&without_articles(third), create_rats)
}

fn starting_with_you_prefix<'a>(input: &mut LexStream<'a>) -> WResult<()> {
    primitives::phrase(&["starting", "with", "you"])
        .void()
        .parse_next(input)?;
    opt(primitives::comma()).void().parse_next(input)
}

fn each_player_may_prefix<'a>(input: &mut LexStream<'a>) -> WResult<()> {
    primitives::phrase(&["each", "player", "may"])
        .void()
        .parse_next(input)
}

fn repeat_until_no_one_prefix<'a>(input: &mut LexStream<'a>) -> WResult<()> {
    primitives::phrase(&["repeat", "this", "process", "until", "no", "one"])
        .void()
        .parse_next(input)
}

fn verbs_match_optional_action(first: &[OwnedLexToken], repeated: &[OwnedLexToken]) -> bool {
    let first_words = LexedClause::new(first).word_refs();
    let repeated_words = LexedClause::new(repeated).word_refs();
    let (Some(first_verb), Some(repeated_verb)) = (first_words.first(), repeated_words.first())
    else {
        return false;
    };
    first_verb.eq_ignore_ascii_case(repeated_verb)
        || repeated_verb.eq_ignore_ascii_case(&format!("{first_verb}s"))
        || repeated_verb.eq_ignore_ascii_case(&format!("{first_verb}es"))
}

/// Recognize the reusable two-sentence process:
///
/// `Starting with you, each player may <action>. Repeat this process until no
/// one <action>.`
///
/// The second clause describes the loop's termination, not another action.
/// Only the leading verbs need agree: Oracle commonly abbreviates the repeated
/// action's object phrase (for example, "a permanent card from their hand" to
/// "a card").
pub fn parse_starting_each_player_optional_repeat_shape<'a>(
    first: &'a [OwnedLexToken],
    second: &[OwnedLexToken],
) -> Option<StartingEachPlayerOptionalRepeatShape<'a>> {
    let ((), after_starting) = primitives::parse_prefix(trimmed(first), starting_with_you_prefix)?;
    let each_player_clause_tokens = trimmed(after_starting);
    let ((), first_action) =
        primitives::parse_prefix(each_player_clause_tokens, each_player_may_prefix)?;
    let ((), repeated_action) =
        primitives::parse_prefix(trimmed(second), repeat_until_no_one_prefix)?;
    let first_action = trimmed(first_action);
    let repeated_action = trimmed(repeated_action);
    if first_action.is_empty()
        || repeated_action.is_empty()
        || !verbs_match_optional_action(first_action, repeated_action)
    {
        return None;
    }
    Some(StartingEachPlayerOptionalRepeatShape {
        each_player_clause_tokens,
    })
}

fn for_each_prefix<'a>(input: &mut LexStream<'a>) -> WResult<()> {
    primitives::phrase(&["for", "each"])
        .void()
        .parse_next(input)
}

fn destroyed_this_way<'a>(input: &mut LexStream<'a>) -> WResult<()> {
    primitives::phrase(&["destroyed", "this", "way"])
        .void()
        .parse_next(input)
}

fn exile_that_card_tail<'a>(input: &mut LexStream<'a>) -> WResult<()> {
    alt((
        primitives::phrase(&["and", "exiles", "that", "card"]),
        primitives::phrase(&["and", "exile", "that", "card"]),
    ))
    .void()
    .parse_next(input)
}

pub fn parse_destroy_consult_loop_shape(
    tokens: &[OwnedLexToken],
) -> Option<DestroyConsultLoopShape<'_>> {
    let clause = trimmed(tokens);
    let (comma_idx, (), after_comma) =
        primitives::find_prefix(clause, || primitives::comma().void())?;
    let prefix = without_articles(trimmed(&clause[..comma_idx]));
    primitives::parse_prefix(&prefix, for_each_prefix)?;
    primitives::find_prefix(&prefix, || destroyed_this_way)?;
    let consult_clause = trimmed(after_comma);
    let (tail_idx, (), _) = primitives::find_prefix(consult_clause, || exile_that_card_tail)?;
    let consult_tokens = trimmed(&consult_clause[..tail_idx]);
    (!consult_tokens.is_empty()).then_some(DestroyConsultLoopShape { consult_tokens })
}

fn all_markers_present(tokens: &[OwnedLexToken], words: &[&'static str]) -> bool {
    words
        .iter()
        .all(|word| primitives::find_prefix(tokens, || primitives::kw(word)).is_some())
}

pub fn parse_put_exiled_then_shuffle_shape(tokens: &[OwnedLexToken]) -> bool {
    let normalized = without_articles(trimmed(tokens));
    all_markers_present(
        &normalized,
        &[
            "players",
            "put",
            "exiled",
            "cards",
            "battlefield",
            "shuffle",
        ],
    ) || all_markers_present(
        &normalized,
        &[
            "player",
            "puts",
            "exiled",
            "cards",
            "battlefield",
            "shuffle",
        ],
    )
}

fn gain_marker<'a>(input: &mut LexStream<'a>) -> WResult<()> {
    alt((primitives::kw("gain"), primitives::kw("gains")))
        .void()
        .parse_next(input)
}

fn flashback_tail<'a>(input: &mut LexStream<'a>) -> WResult<()> {
    primitives::phrase(&["flashback", "until", "end", "of", "turn"])
        .void()
        .parse_next(input)
}

fn flashback_cost<'a>(input: &mut LexStream<'a>) -> WResult<()> {
    alt((
        primitives::phrase(&[
            "the",
            "flashback",
            "cost",
            "is",
            "equal",
            "to",
            "its",
            "mana",
            "cost",
        ]),
        primitives::phrase(&[
            "that",
            "cards",
            "flashback",
            "cost",
            "is",
            "equal",
            "to",
            "its",
            "mana",
            "cost",
        ]),
        // "The flashback cost is equal to that card's mana cost." (Sphinx of
        // Forgotten Lore): the same derived cost named by the card.
        primitives::phrase(&[
            "the", "flashback", "cost", "is", "equal", "to", "that", "card's", "mana", "cost",
        ]),
        primitives::phrase(&[
            "the", "flashback", "cost", "is", "equal", "to", "that", "cards", "mana", "cost",
        ]),
    ))
    .void()
    .parse_next(input)
}

pub fn parse_flashback_grant_shape<'a>(
    first: &'a [OwnedLexToken],
    second: &[OwnedLexToken],
) -> Option<FlashbackGrantShape<'a>> {
    let first = trimmed(first);
    let (gain_idx, (), after_gain) = primitives::find_prefix(first, || gain_marker)?;
    if !exact_unit(after_gain, flashback_tail) || !exact_unit(second, flashback_cost) {
        return None;
    }
    let target_tokens = trimmed(&first[..gain_idx]);
    (!target_tokens.is_empty()).then_some(FlashbackGrantShape { target_tokens })
}

/// "<target> gains escape until end of turn. The escape cost is equal to
/// its mana cost plus exile N other cards from your graveyard." (Confession
/// Dial): a derived escape grant (CR 702.138a).
#[derive(Debug, Clone, Copy)]
pub struct EscapeGrantShape<'a> {
    pub target_tokens: &'a [OwnedLexToken],
    pub exile_count: u32,
}

fn escape_tail<'a>(input: &mut LexStream<'a>) -> WResult<()> {
    primitives::phrase(&["escape", "until", "end", "of", "turn"])
        .void()
        .parse_next(input)
}

fn escape_cost_head<'a>(input: &mut LexStream<'a>) -> WResult<()> {
    primitives::phrase(&[
        "the", "escape", "cost", "is", "equal", "to", "its", "mana", "cost", "plus", "exile",
    ])
    .void()
    .parse_next(input)
}

fn escape_cost_exiled_cards<'a>(input: &mut LexStream<'a>) -> WResult<()> {
    primitives::phrase(&["other", "cards", "from", "your", "graveyard"])
        .void()
        .parse_next(input)
}

pub fn parse_escape_grant_shape<'a>(
    first: &'a [OwnedLexToken],
    second: &[OwnedLexToken],
) -> Option<EscapeGrantShape<'a>> {
    let first = trimmed(first);
    let (gain_idx, (), after_gain) = primitives::find_prefix(first, || gain_marker)?;
    if !exact_unit(after_gain, escape_tail) {
        return None;
    }
    let ((), after_head) = primitives::parse_prefix(trimmed(second), escape_cost_head)?;
    let (exile_count, used) = crate::util::parse_number(after_head)?;
    if exile_count == 0 || !exact_unit(&after_head[used..], escape_cost_exiled_cards) {
        return None;
    }
    let target_tokens = trimmed(&first[..gain_idx]);
    (!target_tokens.is_empty()).then_some(EscapeGrantShape {
        target_tokens,
        exile_count,
    })
}

fn each_player_shuffle_intro<'a>(input: &mut LexStream<'a>) -> WResult<()> {
    primitives::phrase(&["each", "player", "shuffles", "all"])
        .void()
        .parse_next(input)
}

fn own_into_library<'a>(input: &mut LexStream<'a>) -> WResult<()> {
    primitives::phrase(&["they", "own", "into", "their", "library"])
        .void()
        .parse_next(input)
}

fn reveal_that_many<'a>(input: &mut LexStream<'a>) -> WResult<()> {
    primitives::phrase(&[
        "then", "reveals", "that", "many", "cards", "from", "the", "top", "of", "their", "library",
    ])
    .void()
    .parse_next(input)
}

fn each_player_put_intro<'a>(input: &mut LexStream<'a>) -> WResult<()> {
    primitives::phrase(&["each", "player", "puts", "all"])
        .void()
        .parse_next(input)
}

fn revealed_this_way<'a>(input: &mut LexStream<'a>) -> WResult<()> {
    primitives::phrase(&["revealed", "this", "way"])
        .void()
        .parse_next(input)
}

fn then_same_for<'a>(input: &mut LexStream<'a>) -> WResult<()> {
    primitives::phrase(&["then", "does", "the", "same", "for"])
        .void()
        .parse_next(input)
}

fn bottom_their_library<'a>(input: &mut LexStream<'a>) -> WResult<()> {
    primitives::phrase(&["on", "the", "bottom", "of", "their", "library"])
        .void()
        .parse_next(input)
}

fn same_for<'a>(input: &mut LexStream<'a>) -> WResult<()> {
    primitives::phrase(&["same", "for"])
        .void()
        .parse_next(input)
}

pub fn parse_each_player_reveal_types_shape<'a>(
    first: &[OwnedLexToken],
    second: &'a [OwnedLexToken],
) -> Option<EachPlayerRevealTypesShape<'a>> {
    let first = trimmed(first);
    primitives::parse_prefix(first, each_player_shuffle_intro)?;
    primitives::find_prefix(first, || own_into_library)?;
    primitives::find_prefix(first, || reveal_that_many)?;

    let second = trimmed(second);
    let ((), filter_surface) = primitives::parse_prefix(second, each_player_put_intro)?;
    primitives::find_prefix(second, || revealed_this_way)?;
    primitives::find_prefix(second, || then_same_for)?;
    primitives::find_prefix(second, || bottom_their_library)?;
    let (revealed_idx, (), _) = primitives::find_prefix(filter_surface, || revealed_this_way)?;
    let battlefield_filter_tokens = trimmed(&filter_surface[..revealed_idx]);
    if battlefield_filter_tokens.is_empty() {
        return None;
    }

    let extra_filter_tokens =
        if let Some((_, (), after_same)) = primitives::find_prefix(second, || same_for) {
            let after_same = trimmed(after_same);
            let end = primitives::find_prefix(after_same, || primitives::kw("then").void())
                .map(|(idx, _, _)| idx)
                .unwrap_or(after_same.len());
            let extra = trimmed(&after_same[..end]);
            (!extra.is_empty()).then_some(extra)
        } else {
            None
        };
    Some(EachPlayerRevealTypesShape {
        battlefield_filter_tokens,
        extra_filter_tokens,
    })
}

fn prevention_counter_prefix<'a>(input: &mut LexStream<'a>) -> WResult<()> {
    primitives::phrase(&["for", "each", "1", "damage", "prevented", "this", "way"])
        .void()
        .parse_next(input)
}

fn counter_target<'a>(input: &mut LexStream<'a>) -> WResult<()> {
    alt((
        primitives::phrase(&["that", "creature"]),
        primitives::kw("it").void(),
        primitives::phrase(&["that", "permanent"]),
        primitives::phrase(&["that", "object"]),
    ))
    .void()
    .parse_next(input)
}

pub fn parse_prevention_counter_followup_shape(tokens: &[OwnedLexToken]) -> bool {
    let normalized = without_articles(trimmed(tokens));
    if primitives::parse_prefix(&normalized, prevention_counter_prefix).is_none()
        || !all_markers_present(&normalized, &["put", "+1/+1", "counter", "on"])
    {
        return false;
    }
    let Some((_, (), after_on)) =
        primitives::find_prefix(&normalized, || primitives::kw("on").void())
    else {
        return false;
    };
    exact_unit(after_on, counter_target)
}

fn prevented_this_way<'a>(input: &mut LexStream<'a>) -> WResult<()> {
    primitives::phrase(&["if", "damage", "is", "prevented", "this", "way"])
        .void()
        .parse_next(input)
}

fn deal_marker<'a>(input: &mut LexStream<'a>) -> WResult<()> {
    alt((primitives::kw("deal"), primitives::kw("deals")))
        .void()
        .parse_next(input)
}

fn reflect_tail<'a>(input: &mut LexStream<'a>) -> WResult<()> {
    primitives::phrase(&["that", "much", "damage", "to", "any", "target"])
        .void()
        .parse_next(input)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PreventionReflectTarget {
    Any,
    PlayerOrPlaneswalker,
}

pub fn parse_prevention_reflect_followup_shape(
    tokens: &[OwnedLexToken],
) -> Option<PreventionReflectTarget> {
    let clause = trimmed(tokens);
    let ((), rest) = primitives::parse_prefix(clause, prevented_this_way)?;
    let (deal_idx, (), after_deal) = primitives::find_prefix(rest, || deal_marker)?;
    if deal_idx == 0 {
        return None;
    }
    if exact_unit(after_deal, reflect_tail) {
        return Some(PreventionReflectTarget::Any);
    }
    exact_unit(after_deal, |input| primitives::phrase(&[
        "that", "much", "damage", "to", "target", "player", "or", "planeswalker",
    ]).void().parse_next(input)).then_some(PreventionReflectTarget::PlayerOrPlaneswalker)
}

/// What else happens after "<source> deals that much damage to that source's
/// controller" in a prevention rider.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PreventionSourceControllerReflectTail {
    None,
    /// "... and you draw that many cards."
    DrawThatMany,
    /// "... and you gain that much life."
    GainThatMuchLife,
}

fn prevented_this_way_opening<'a>(input: &mut LexStream<'a>) -> WResult<()> {
    alt((primitives::kw("if"), primitives::kw("when")))
        .void()
        .parse_next(input)?;
    primitives::phrase(&["damage", "is", "prevented", "this", "way"])
        .void()
        .parse_next(input)?;
    opt(primitives::comma()).void().parse_next(input)
}

fn source_controller_reflect_tail<'a>(
    input: &mut LexStream<'a>,
) -> WResult<PreventionSourceControllerReflectTail> {
    primitives::phrase(&["that", "much", "damage", "to"])
        .void()
        .parse_next(input)?;
    alt((primitives::kw("that"), primitives::kw("the")))
        .void()
        .parse_next(input)?;
    alt((primitives::kw("source's"), primitives::kw("sources")))
        .void()
        .parse_next(input)?;
    primitives::kw("controller").void().parse_next(input)?;
    let tail = opt((
        primitives::kw("and").void(),
        alt((
            primitives::phrase(&["you", "draw", "that", "many", "cards"])
                .value(PreventionSourceControllerReflectTail::DrawThatMany),
            primitives::phrase(&["you", "gain", "that", "much", "life"])
                .value(PreventionSourceControllerReflectTail::GainThatMuchLife),
        )),
    ))
    .parse_next(input)?;
    Ok(tail.map_or(PreventionSourceControllerReflectTail::None, |(_, tail)| tail))
}

/// "If/When damage is prevented this way, <source> deals that much damage to
/// that source's controller[ and you draw that many cards]." The source is
/// the one chosen by the preceding next-time prevention shield, so the
/// sentence is a rider on that shield rather than an independent effect.
pub fn parse_prevention_source_controller_reflect_followup_shape(
    tokens: &[OwnedLexToken],
) -> Option<(
    Option<&[OwnedLexToken]>,
    PreventionSourceControllerReflectTail,
)> {
    let clause = trimmed(tokens);
    let (source_quality, rest) = if let Some(((), rest)) =
        primitives::parse_prefix(clause, prevented_this_way_opening)
    {
        (None, rest)
    } else {
        let (quality, rest) =
            primitives::parse_prefix(clause, qualified_source_prevented_this_way_opening)?;
        (Some(quality), rest)
    };
    let (deal_idx, (), after_deal) = primitives::find_prefix(rest, || deal_marker)?;
    if deal_idx == 0 {
        return None;
    }
    let (tail, remainder) = primitives::parse_prefix(after_deal, source_controller_reflect_tail)?;
    trimmed(remainder)
        .is_empty()
        .then_some((source_quality, tail))
}

/// "If damage from a red source is prevented this way, ...": the rider only
/// applies when the prevented damage's source has the named quality. Returns
/// the quality tokens between the article and "source".
fn qualified_source_prevented_this_way_opening<'a>(
    input: &mut LexStream<'a>,
) -> WResult<&'a [OwnedLexToken]> {
    primitives::phrase(&["if", "damage", "from"])
        .void()
        .parse_next(input)?;
    alt((primitives::kw("a"), primitives::kw("an")))
        .void()
        .parse_next(input)?;
    let quality = winnow::combinator::repeat_till::<_, _, (), _, _, _, _>(
        1..,
        winnow::token::any.void(),
        crate::grammar::primitives::peek(primitives::phrase(&[
            "source",
            "is",
            "prevented",
            "this",
            "way",
        ])),
    )
    .map(|((), _)| ())
    .take()
    .parse_next(input)?;
    primitives::phrase(&["source", "is", "prevented", "this", "way"])
        .void()
        .parse_next(input)?;
    opt(primitives::comma()).void().parse_next(input)?;
    Ok(quality)
}

fn prevention_gain_life_followup<'a>(input: &mut LexStream<'a>) -> WResult<()> {
    primitives::phrase(&[
        "you",
        "gain",
        "life",
        "equal",
        "to",
        "the",
        "damage",
        "prevented",
        "this",
        "way",
    ])
    .void()
    .parse_next(input)
}

pub fn parse_prevention_gain_life_followup_shape(tokens: &[OwnedLexToken]) -> bool {
    exact_unit(trimmed(tokens), prevention_gain_life_followup)
}

fn exile_top_prefix<'a>(input: &mut LexStream<'a>) -> WResult<()> {
    alt((
        primitives::phrase(&["exile", "cards", "from", "the", "top", "of"]),
        primitives::phrase(&["exile", "cards", "from", "top", "of"]),
    ))
    .void()
    .parse_next(input)
}

fn prevented_amount<'a>(input: &mut LexStream<'a>) -> WResult<()> {
    primitives::phrase(&["equal", "to", "the", "damage", "prevented", "this", "way"])
        .void()
        .parse_next(input)
}

pub fn parse_prevention_exile_top_followup_shape(tokens: &[OwnedLexToken]) -> bool {
    let clause = trimmed(tokens);
    primitives::parse_prefix(clause, exile_top_prefix).is_some()
        && primitives::find_prefix(clause, || prevented_amount).is_some()
}

#[cfg(test)]
#[path = "generic_sequence_shapes_inline_tests.rs"]
mod tests;

#[path = "generic_sequence_shapes/trigger.rs"]
mod trigger_programs;
pub use trigger_programs::parse_delayed_upkeep_payment_shape;
#[path = "generic_sequence_shapes/resource.rs"]
mod resource_programs;
use resource_programs::upkeep_pay_prefix;
#[path = "generic_sequence_shapes/core.rs"]
mod core_programs;
pub use core_programs::parse_untap_clause_prefix_shape;
use core_programs::{remains_tapped, untap_prefix};
#[path = "generic_sequence_shapes/reference.rs"]
mod reference_programs;
pub use reference_programs::parse_source_tapped_lock_shape;
use reference_programs::source_tapped_duration;
#[path = "generic_sequence_shapes/counter.rs"]
mod counter_programs;
use counter_programs::source_marker;
