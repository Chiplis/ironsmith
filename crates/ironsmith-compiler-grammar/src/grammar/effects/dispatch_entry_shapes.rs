use crate::cards::builders::{IfResultPredicate, OwnedLexToken};
use crate::color::ColorSet;
use crate::filter::CounterConstraint;
use crate::grammar::{filters, leaf, primitives};
use crate::lexer::{LexStream, TokenKind, parser_token_word_refs, trim_lexed_commas};
use crate::object::CounterType;
use crate::types::Subtype;
use winnow::Parser as _;
use winnow::combinator::{alt, opt, repeat_till};
use crate::grammar::primitives::peek;
use winnow::error::{ContextError, ErrMode, ModalResult as WResult};
use winnow::prelude::*;
use winnow::token::any;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TopLibraryAction {
    Exile,
    Reveal,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TopLibraryCountShape {
    pub action: TopLibraryAction,
    pub count: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FutureZoneCounterShape {
    pub counter_type: CounterType,
    pub count: u32,
}

pub fn parse_countered_spell_library_placement_tokens(
    tokens: &[OwnedLexToken],
) -> Option<ironsmith_core::ZoneReplacementLibraryPlacement> {
    if !marker_present(tokens, primitives::phrase(&["countered", "this", "way"]))
        || !marker_present(tokens, primitives::kw("library"))
    {
        return None;
    }
    if marker_present(
        tokens,
        primitives::phrase(&["choice", "of", "the", "top", "or", "bottom"]),
    ) {
        return Some(ironsmith_core::ZoneReplacementLibraryPlacement::TopOrBottom);
    }
    if marker_present(tokens, primitives::phrase(&["on", "the", "bottom"])) {
        return Some(ironsmith_core::ZoneReplacementLibraryPlacement::Bottom);
    }
    if marker_present(
        tokens,
        alt((
            primitives::phrase(&["on", "top"]),
            primitives::phrase(&["on", "the", "top"]),
        )),
    ) {
        return Some(ironsmith_core::ZoneReplacementLibraryPlacement::Top);
    }
    None
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WhereXReplacementScope {
    DamageOrLife,
    AnyEffect,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WhereXUsageShape<'a> {
    pub binding_tokens: &'a [OwnedLexToken],
    pub followup_tokens: Option<&'a [OwnedLexToken]>,
    pub scope: WhereXReplacementScope,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TaggedCharacteristicsShape<'a> {
    pub colors: ColorSet,
    pub subtypes: Vec<Subtype>,
    pub ability_word: &'a str,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DirectAtomicActionShape {
    Learn,
    TimeTravel,
}

fn marker_present<'a, O, P>(tokens: &'a [OwnedLexToken], parser: P) -> bool
where
    P: Parser<LexStream<'a>, O, ErrMode<ContextError>>,
{
    // A presence gate: whichever reading it selects reads the words itself.
    crate::word_claims::probe_only(|| {
        let mut input = LexStream::new(tokens);
        repeat_till::<_, _, (), _, _, _, _>(0.., any.void(), parser)
            .parse_next(&mut input)
            .is_ok()
    })
}

pub fn is_that_object_power_damage_to_source_tokens(tokens: &[OwnedLexToken]) -> bool {
    marker_present(
        tokens,
        alt((
            primitives::phrase(&[
                "that", "creature", "deals", "damage", "equal", "to", "its", "power",
            ]),
            primitives::phrase(&[
                "that",
                "permanent",
                "deals",
                "damage",
                "equal",
                "to",
                "its",
                "power",
            ]),
        )),
    ) && marker_present(
        tokens,
        alt((
            primitives::phrase(&["to", "this", "creature"]),
            primitives::phrase(&["to", "this", "permanent"]),
        )),
    )
}

pub fn has_to_that_player_damage_target_tokens(tokens: &[OwnedLexToken]) -> bool {
    marker_present(tokens, primitives::phrase(&["to", "that", "player"]))
}

fn counter_noun<'a>(input: &mut LexStream<'a>) -> WResult<()> {
    alt((primitives::kw("counter"), primitives::kw("counters")))
        .void()
        .parse_next(input)
}

fn counter_holder<'a>(input: &mut LexStream<'a>) -> WResult<()> {
    primitives::kw("on").parse_next(input)?;
    alt((primitives::kw("it"), primitives::kw("them")))
        .void()
        .parse_next(input)
}

fn trailing_counter_constraint<'a>(input: &mut LexStream<'a>) -> WResult<CounterConstraint> {
    primitives::kw("with").parse_next(input)?;
    let constraint_tokens = (
        repeat_till(0.., any.void(), peek((counter_noun, counter_holder))).map(|((), _)| ()),
        counter_noun,
        counter_holder,
    )
        .take()
        .parse_next(input)?;
    let refs = parser_token_word_refs(constraint_tokens);
    filters::parse_filter_counter_constraint_words(&refs)
        .map(|(constraint, _)| constraint)
        .ok_or_else(|| {
            primitives::backtrack_err("trailing counter constraint", "counter type on it or them")
        })
}

pub fn parse_trailing_counter_constraint_tokens(
    tokens: &[OwnedLexToken],
) -> Option<CounterConstraint> {
    let mut input = LexStream::new(tokens);
    crate::grammar::primitives::take_leaf(
        &mut input,
        repeat_till::<_, _, (), _, _, _, _>(0.., any.void(), trailing_counter_constraint),
    )
    .map(|(_, constraint)| constraint)
}

fn top_library_action<'a>(input: &mut LexStream<'a>) -> WResult<TopLibraryAction> {
    alt((
        primitives::kw("exile").value(TopLibraryAction::Exile),
        primitives::kw("reveal").value(TopLibraryAction::Reveal),
    ))
    .parse_next(input)
}

fn parse_top_library_count_lexed<'a>(input: &mut LexStream<'a>) -> WResult<TopLibraryCountShape> {
    let action = top_library_action.parse_next(input)?;
    opt(primitives::kw("the")).parse_next(input)?;
    primitives::kw("top").parse_next(input)?;
    let count = leaf::parse_leaf_number_prefix_lexed.parse_next(input)?;
    alt((primitives::kw("card"), primitives::kw("cards"))).parse_next(input)?;
    primitives::phrase(&["of", "your", "library"]).parse_next(input)?;
    primitives::sentence_end().parse_next(input)?;
    Ok(TopLibraryCountShape { action, count })
}

pub fn parse_top_library_count_tokens(tokens: &[OwnedLexToken]) -> Option<TopLibraryCountShape> {
    crate::grammar::primitives::probe_all(
        trim_lexed_commas(tokens),
        parse_top_library_count_lexed,
        "top cards of your library",
    )
}

fn future_zone_counter<'a>(input: &mut LexStream<'a>) -> WResult<FutureZoneCounterShape> {
    primitives::kw("with").parse_next(input)?;
    let count = leaf::parse_leaf_number_prefix_lexed.parse_next(input)?;
    let counter_tokens = (
        repeat_till(
            1..,
            any.void(),
            peek((counter_noun, primitives::phrase(&["on", "it"]))),
        )
        .map(|((), _)| ()),
        counter_noun,
    )
        .take()
        .parse_next(input)?;
    primitives::phrase(&["on", "it"]).parse_next(input)?;
    let counter_type =
        filters::parse_counter_type_from_tokens(counter_tokens).ok_or_else(|| {
            primitives::backtrack_err("future-zone counters", "recognized counter type")
        })?;
    Ok(FutureZoneCounterShape {
        counter_type,
        count,
    })
}

pub fn parse_future_zone_counter_tokens(
    tokens: &[OwnedLexToken],
) -> Option<FutureZoneCounterShape> {
    let mut input = LexStream::new(tokens);
    crate::grammar::primitives::take_leaf(
        &mut input,
        repeat_till::<_, _, (), _, _, _, _>(0.., any.void(), future_zone_counter),
    )
    .map(|(_, parsed)| parsed)
}

fn where_x_split<'a>(
    input: &mut LexStream<'a>,
) -> WResult<(&'a [OwnedLexToken], &'a [OwnedLexToken])> {
    let leading = repeat_till(
        0..,
        any.void(),
        peek(primitives::phrase(&["where", "x", "is"])),
    )
    .map(|((), _)| ())
    .take()
    .parse_next(input)?;
    let binding = (
        primitives::phrase(&["where", "x", "is"]),
        repeat_till::<_, _, (), _, _, _, _>(0.., any.void(), peek(primitives::sentence_end())),
        primitives::sentence_end(),
    )
        .take()
        .parse_next(input)?;
    Ok((leading, binding))
}

pub fn parse_where_x_usage_shape_tokens(tokens: &[OwnedLexToken]) -> Option<WhereXUsageShape<'_>> {
    let (leading, full_binding_tokens) =
        crate::grammar::primitives::probe_all(tokens, where_x_split, "where X binding")?;
    let mut inside_quote = false;
    let followup = full_binding_tokens
        .iter()
        .enumerate()
        .find_map(|(index, token)| {
            if token.kind == TokenKind::Quote {
                inside_quote = !inside_quote;
            }
            if inside_quote || !token.is_comma() {
                return None;
            }
            let remaining = full_binding_tokens.get(index + 1..)?;
            let body = if remaining
                .first()
                .is_some_and(|t| t.matches_any_word(&["and", "then"]))
            {
                &remaining[1..]
            } else {
                return None;
            };
            super::chain_splitting::starts_effect_clause_tokens(body).then_some(index)
        });
    let binding_tokens =
        followup.map_or(full_binding_tokens, |index| &full_binding_tokens[..index]);
    let followup_tokens = followup.map(|index| &full_binding_tokens[index..]);
    let damage_or_life = marker_present(
        leading,
        alt((
            primitives::phrase(&["deal", "x", "damage"]),
            primitives::phrase(&["deals", "x", "damage"]),
            primitives::phrase(&["gain", "x", "life"]),
            primitives::phrase(&["gains", "x", "life"]),
            primitives::phrase(&["lose", "x", "life"]),
            primitives::phrase(&["loses", "x", "life"]),
        )),
    );
    let scope = if damage_or_life {
        WhereXReplacementScope::DamageOrLife
    } else if marker_present(leading, primitives::kw("x"))
        || leading.iter().any(|token| {
            crate::grammar::static_keyword_shapes::parse_pt_components(token.parser_text())
                .is_some_and(|pt| {
                    [pt.power, pt.toughness].iter().any(|component| {
                        component
                            .trim_start_matches(['+', '-'])
                            .eq_ignore_ascii_case("x")
                    })
                })
        })
    {
        WhereXReplacementScope::AnyEffect
    } else {
        return None;
    };
    Some(WhereXUsageShape {
        binding_tokens,
        followup_tokens,
        scope,
    })
}

/// The document reader accepts either participant. A local flip branch
/// only consumes a reflexive about its own player.
pub(crate) fn reflexive_flip_subject(tokens: &[OwnedLexToken]) -> Option<&str> {
    let words = crate::lexer::token_word_refs(tokens);
    let tail = primitives::parse_word_sequence_prefix(&words, &["when"])?;
    let (&subject, tail) = tail.split_first()?;
    let (&outcome, tail) = tail.split_first()?;
    if !matches!(outcome, "win" | "lose") {
        return None;
    }
    primitives::parse_word_sequence_prefix(tail, &["the", "flip"])?;
    match subject {
        "you" => Some("you"),
        "they" => Some("they"),
        _ => None,
    }
}

fn parse_flip_result_lexed<'a>(
    input: &mut LexStream<'a>,
) -> WResult<(IfResultPredicate, &'a [OwnedLexToken])> {
    primitives::kw("if").parse_next(input)?;
    primitives::kw("you").parse_next(input)?;
    let predicate = alt((
        primitives::kw("win").value(IfResultPredicate::Did),
        primitives::kw("lose").value(IfResultPredicate::DidNot),
    ))
    .parse_next(input)?;
    primitives::phrase(&["the", "flip"]).parse_next(input)?;
    opt(primitives::comma()).parse_next(input)?;
    let effects = repeat_till(1.., any.void(), peek(primitives::sentence_end()))
        .map(|((), _)| ())
        .take()
        .parse_next(input)?;
    primitives::sentence_end().parse_next(input)?;
    Ok((predicate, trim_lexed_commas(effects)))
}

pub fn parse_flip_result_shape_tokens(
    tokens: &[OwnedLexToken],
) -> Option<(IfResultPredicate, &[OwnedLexToken])> {
    crate::grammar::primitives::probe_all(tokens, parse_flip_result_lexed, "flip result sentence")
}

fn tagged_characteristics_prefix<'a>(input: &mut LexStream<'a>) -> WResult<()> {
    alt((
        primitives::kw("they're").void(),
        primitives::kw("they’re").void(),
        primitives::kw("theyre").void(),
        primitives::phrase(&["they", "are"]),
    ))
    .parse_next(input)
}

fn descriptor_before_addition(tokens: &[OwnedLexToken]) -> &[OwnedLexToken] {
    let mut input = LexStream::new(tokens);
    if let Ok((leading, _)) = repeat_till::<_, _, Vec<&OwnedLexToken>, _, _, _, _>(
        0..,
        any,
        primitives::phrase(&["in", "addition", "to"]),
    )
    .parse_next(&mut input)
    {
        let count = leading.len();
        &tokens[..count]
    } else {
        tokens
    }
}

fn parse_tagged_characteristics_lexed<'a>(
    input: &mut LexStream<'a>,
) -> WResult<TaggedCharacteristicsShape<'a>> {
    tagged_characteristics_prefix.parse_next(input)?;
    let raw_descriptor = repeat_till(
        1..,
        any.void(),
        peek(primitives::phrase(&["and", "they", "gain"])),
    )
    .map(|((), _)| ())
    .take()
    .parse_next(input)?;
    primitives::phrase(&["and", "they", "gain"]).parse_next(input)?;
    let ability = primitives::word_parser_text.parse_next(input)?;
    primitives::sentence_end().parse_next(input)?;

    let descriptor = trim_lexed_commas(descriptor_before_addition(raw_descriptor));
    let mut colors = ColorSet::new();
    let mut subtypes = Vec::new();
    for token in descriptor {
        let Some(word) = token.as_word() else {
            continue;
        };
        if primitives::parse_all(
            std::slice::from_ref(token),
            alt((primitives::kw("and"), primitives::kw("or"))).void(),
            "characteristic connector",
        )
        .is_ok()
        {
            continue;
        }
        if let Ok(color) = leaf::parse_leaf_color_complete(word) {
            colors = colors.union(color);
            continue;
        }
        let subtype = leaf::parse_leaf_subtype_flexible_complete(word).map_err(|_| {
            primitives::backtrack_err("tagged characteristics", "color or creature type")
        })?;
        if subtypes.iter().all(|existing| existing != &subtype) {
            subtypes.push(subtype);
        }
    }
    if colors.is_empty() && subtypes.is_empty() {
        return Err(primitives::backtrack_err(
            "tagged characteristics",
            "at least one color or subtype",
        ));
    }
    Ok(TaggedCharacteristicsShape {
        colors,
        subtypes,
        ability_word: ability,
    })
}

pub fn parse_tagged_characteristics_shape_tokens(
    tokens: &[OwnedLexToken],
) -> Option<TaggedCharacteristicsShape<'_>> {
    crate::grammar::primitives::probe_all(
        tokens,
        parse_tagged_characteristics_lexed,
        "tagged characteristics and keyword",
    )
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OutsideGameArtRatingSentenceKind {
    Request,
    ResultTrigger,
}

pub fn parse_outside_game_art_rating_tokens(
    tokens: &[OwnedLexToken],
) -> Option<OutsideGameArtRatingSentenceKind> {
    if primitives::parse_prefix(
        tokens,
        primitives::phrase(&["when", "they", "rate", "the", "art"]),
    ).is_some() {
        return Some(OutsideGameArtRatingSentenceKind::ResultTrigger);
    }
    // The request produces the numeric result used by "that many".
    // Only recognize the scale implemented by the corresponding choice.
    primitives::probe_all(
        tokens,
        (
            opt(primitives::kw("then")),
            primitives::phrase(&[
                "ask", "a", "person", "outside", "the", "game", "to", "rate", "its", "new", "art",
                "on", "a", "scale", "from", "1", "to", "5",
            ]),
            opt((opt(primitives::comma()), primitives::phrase(&["where", "5", "is", "the", "best"]))),
            opt(primitives::period()),
        ).value(OutsideGameArtRatingSentenceKind::Request),
        "outside-the-game art rating",
    )
}

pub fn is_outside_game_art_rating_tokens(tokens: &[OwnedLexToken]) -> bool {
    parse_outside_game_art_rating_tokens(tokens).is_some()
}

pub fn is_one_or_more_this_way_tokens(tokens: &[OwnedLexToken]) -> bool {
    marker_present(tokens, primitives::phrase(&["one", "or", "more"]))
        && marker_present(tokens, primitives::phrase(&["this", "way"]))
}

fn direct_for_each_who<'a>(input: &mut LexStream<'a>) -> WResult<()> {
    opt(primitives::kw("for")).parse_next(input)?;
    primitives::kw("each").parse_next(input)?;
    alt((
        primitives::kw("opponent"),
        primitives::kw("opponents"),
        primitives::kw("player"),
        primitives::kw("players"),
    ))
    .parse_next(input)?;
    primitives::kw("who").void().parse_next(input)
}

pub fn is_direct_for_each_who_tokens(tokens: &[OwnedLexToken]) -> bool {
    primitives::parse_prefix(tokens, direct_for_each_who).is_some()
}

fn direct_atomic_action<'a>(input: &mut LexStream<'a>) -> WResult<DirectAtomicActionShape> {
    alt((
        (primitives::kw("learn"), primitives::sentence_end()).value(DirectAtomicActionShape::Learn),
        (
            primitives::phrase(&["time", "travel"]),
            primitives::sentence_end(),
        )
            .value(DirectAtomicActionShape::TimeTravel),
    ))
    .parse_next(input)
}

pub fn parse_direct_atomic_action_tokens(
    tokens: &[OwnedLexToken],
) -> Option<DirectAtomicActionShape> {
    crate::grammar::primitives::probe_all(tokens, direct_atomic_action, "direct atomic action")
}

fn otherwise_referential_subject<'a>(input: &mut LexStream<'a>) -> WResult<()> {
    primitives::kw("that").parse_next(input)?;
    alt((primitives::kw("creature"), primitives::kw("permanent"))).parse_next(input)?;
    alt((
        primitives::kw("get"),
        primitives::kw("gets"),
        primitives::kw("gain"),
        primitives::kw("gains"),
    ))
    .void()
    .parse_next(input)
}

pub fn has_otherwise_referential_subject_tokens(tokens: &[OwnedLexToken]) -> bool {
    primitives::parse_prefix(tokens, otherwise_referential_subject).is_some()
}

fn x_cant_be_zero<'a>(input: &mut LexStream<'a>) -> WResult<()> {
    primitives::kw("x").parse_next(input)?;
    alt((primitives::kw("cant"), primitives::kw("can't"))).parse_next(input)?;
    primitives::phrase(&["be", "0"]).parse_next(input)?;
    primitives::sentence_end().parse_next(input)
}

pub fn is_x_cant_be_zero_tokens(tokens: &[OwnedLexToken]) -> bool {
    primitives::parse_all(tokens, x_cant_be_zero, "X cannot be zero").is_ok()
}

fn token_granted_ability_head<'a>(input: &mut LexStream<'a>) -> WResult<()> {
    alt((
        alt((
            primitives::phrase(&["it", "has"]),
            primitives::phrase(&["it", "gains"]),
            primitives::phrase(&["that", "token", "has"]),
            primitives::phrase(&["that", "token", "gains"]),
            primitives::phrase(&["the", "token", "has"]),
            primitives::phrase(&["the", "token", "gains"]),
        )),
        alt((
            primitives::phrase(&["they", "have"]),
            primitives::phrase(&["they", "each", "have"]),
            primitives::phrase(&["they", "gain"]),
            primitives::phrase(&["those", "tokens", "have"]),
            primitives::phrase(&["those", "tokens", "gain"]),
            primitives::phrase(&["the", "tokens", "have"]),
            primitives::phrase(&["the", "tokens", "gain"]),
        )),
    ))
    .void()
    .parse_next(input)
}

/// The ability list after "it has" / "they each have" ... up to the end of
/// the sentence. A quoted rule keeps its own sentence-final period ("They
/// each have flying and "This token can't be enchanted."", Tetravus), so the
/// list runs to the last top-level token rather than the first period.
pub fn parse_token_granted_ability_tokens(tokens: &[OwnedLexToken]) -> Option<&[OwnedLexToken]> {
    let ((), rest) = crate::grammar::primitives::parse_prefix(tokens, token_granted_ability_head)?;
    let mut end = rest.len();
    while end > 0 && rest[end - 1].is_period() {
        end -= 1;
    }
    let abilities = &rest[..end];
    let quotes = abilities.iter().filter(|token| token.is_quote()).count();
    if quotes % 2 != 0 {
        return None;
    }
    // Outside quotes the list is one sentence: a top-level period would start
    // another instruction that this follow-up must not swallow.
    let mut inside_quote = false;
    for token in abilities {
        if token.is_quote() {
            inside_quote = !inside_quote;
        } else if !inside_quote && token.is_period() {
            return None;
        }
    }
    let abilities = trim_lexed_commas(abilities);
    (!abilities.is_empty()).then_some(abilities)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lexer::lex_line;

    #[test]
    fn parses_counter_and_top_library_facts() {
        let constraint = lex_line(
            "Destroy all creatures with two or more stun counters on them.",
            0,
        )
        .unwrap();
        assert_eq!(
            parse_trailing_counter_constraint_tokens(&constraint),
            Some(CounterConstraint::AtLeast {
                counter_type: Some(CounterType::Stun),
                count: 2,
            })
        );

        let reveal = lex_line("Reveal the top three cards of your library.", 0).unwrap();
        assert_eq!(
            parse_top_library_count_tokens(&reveal),
            Some(TopLibraryCountShape {
                action: TopLibraryAction::Reveal,
                count: 3,
            })
        );

        let top = lex_line(
            "If that spell is countered this way, put it on top of its owner's library instead.",
            0,
        )
        .unwrap();
        assert_eq!(
            parse_countered_spell_library_placement_tokens(&top),
            Some(ironsmith_core::ZoneReplacementLibraryPlacement::Top)
        );
        let bottom = lex_line(
            "If that spell is countered this way, put it on the bottom of its owner's library instead.",
            0,
        )
        .unwrap();
        assert_eq!(
            parse_countered_spell_library_placement_tokens(&bottom),
            Some(ironsmith_core::ZoneReplacementLibraryPlacement::Bottom)
        );
        let choice = lex_line(
            "If that spell is countered this way, put that card on your choice of the top or bottom of its owner's library instead.",
            0,
        )
        .unwrap();
        assert_eq!(
            parse_countered_spell_library_placement_tokens(&choice),
            Some(ironsmith_core::ZoneReplacementLibraryPlacement::TopOrBottom)
        );
    }

    #[test]
    fn parses_flip_characteristic_and_ability_prefixes() {
        let flip = lex_line("If you win the flip, draw two cards.", 0).unwrap();
        assert!(matches!(
            parse_flip_result_shape_tokens(&flip),
            Some((IfResultPredicate::Did, _))
        ));

        let tagged = lex_line("They are black Zombies and they gain flying.", 0).unwrap();
        let parsed = parse_tagged_characteristics_shape_tokens(&tagged).unwrap();
        assert_eq!(parsed.ability_word, "flying");
        assert_eq!(parsed.subtypes.len(), 1);

        let ability = lex_line("Those tokens gain haste.", 0).unwrap();
        assert!(parse_token_granted_ability_tokens(&ability).is_some());
    }

    #[test]
    fn where_x_binding_stops_before_a_trailing_then_action() {
        let tokens = lex_line(
            "This artifact deals X damage to any target, where X is the total power of the \
             creatures sacrificed this way, then exile this artifact.",
            0,
        )
        .unwrap();
        let shape = parse_where_x_usage_shape_tokens(&tokens).expect("where-X binding");

        assert_eq!(
            parser_token_word_refs(shape.binding_tokens),
            [
                "where",
                "x",
                "is",
                "the",
                "total",
                "power",
                "of",
                "the",
                "creatures",
                "sacrificed",
                "this",
                "way"
            ]
        );
    }
}
