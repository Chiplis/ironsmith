use super::super::*;

use winnow::combinator::{alt, opt, repeat_till};
use crate::grammar::primitives::peek;
use winnow::error::ModalResult as WResult;
use winnow::token::any;
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PreventNextDamageShape<'a> {
    pub amount_tokens: &'a [OwnedLexToken],
    pub target_tokens: &'a [OwnedLexToken],
    pub source_of_your_choice: bool,
    pub protects_you_and_permanents_you_control: bool,
    pub combat_only: bool,
}
#[derive(Debug, Clone)]
pub struct PreventNextTimeDamageShape<'a> {
    pub source: DamageSourceShape<'a>,
    pub target: DamageTargetShape<'a>,
    pub reflect_damage_to_source_controller: bool,
    /// "prevent half that damage, rounded down" / "prevent all but N of that
    /// damage" (CR 615.1): the part of the next damage the shield prevents.
    pub portion: ironsmith_core::NextTimeDamagePreventionPortion,
    /// "would deal combat damage".
    pub combat_only: bool,
    pub this_combat: bool,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DestroyDamageTargetReference {
    It,
    Creature,
    Permanent,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ReplaceNextDamageWithDestroyShape<'a> {
    pub target_tokens: &'a [OwnedLexToken],
    pub destroyed_reference: DestroyDamageTargetReference,
}
#[derive(Debug, Clone, PartialEq)]
pub enum DamageTargetShape<'a> {
    AnyTarget,
    You,
    /// "you and/or creatures you control": the controller plus every
    /// matching permanent (no target is chosen).
    YouAndPermanents(ObjectFilter),
    /// "to one or more players" / "to a player": any player, no target.
    AnyPlayer,
    Target(&'a [OwnedLexToken]),
}
#[derive(Debug, Clone)]
pub enum DamageSourceShape<'a> {
    Choice,
    ChoiceMatching(ObjectFilter),
    Target(&'a [OwnedLexToken]),
    Tagged {
        card_type: Option<CardType>,
        source_tokens: &'a [OwnedLexToken],
    },
    Filter(ObjectFilter),
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RedirectDamageDestinationShape<'a> {
    SourceObject,
    Controller,
    SourceController,
    DamageSource,
    Target(&'a [OwnedLexToken]),
    TargetOfChoice(&'a [OwnedLexToken]),
}
#[derive(Debug, Clone)]
pub struct ScopedAllDamageRedirectionShape {
    pub recipient: Vec<OwnedLexToken>,
    pub source: Option<Vec<OwnedLexToken>>,
    pub destination: Vec<OwnedLexToken>,
    pub combat_only: bool,
    pub mode: ironsmith_core::ReplacementApplyMode,
    pub optional_by_controller: bool,
}
#[derive(Debug, Clone)]
pub enum RedirectNextDamageShape<'a> {
    ScopedAll(ScopedAllDamageRedirectionShape),
    AllToYouAndPermanents {
        other: bool,
        destination_tokens: &'a [OwnedLexToken],
    },
    AllBySourceToSourceController {
        source_tokens: &'a [OwnedLexToken],
    },
    AllToTargetByChosenSource {
        target_tokens: &'a [OwnedLexToken],
        destination: RedirectDamageDestinationShape<'a>,
    },
    NextTime {
        source: DamageSourceShape<'a>,
        combat_only: bool,
        target_tokens: &'a [OwnedLexToken],
        destination: RedirectDamageDestinationShape<'a>,
    },
    NextAmount {
        amount_tokens: &'a [OwnedLexToken],
        protected_tokens: Option<&'a [OwnedLexToken]>,
        destination: RedirectDamageDestinationShape<'a>,
        /// "that a source of your choice would deal to ..." (Harm's Way).
        source_of_your_choice: bool,
    },
}
fn tokens_before<'a, P>(input: &mut LexStream<'a>, parser: P) -> WResult<&'a [OwnedLexToken]>
where
    P: Parser<LexStream<'a>, (), winnow::error::ErrMode<winnow::error::ContextError>>,
{
    repeat_till::<_, _, (), _, _, _, _>(0.., any.void(), peek(parser))
        .map(|((), _)| ())
        .take()
        .parse_next(input)
}

fn one_or_more_tokens_before<'a, P>(
    input: &mut LexStream<'a>,
    parser: P,
) -> WResult<&'a [OwnedLexToken]>
where
    P: Parser<LexStream<'a>, (), winnow::error::ErrMode<winnow::error::ContextError>>,
{
    repeat_till::<_, _, (), _, _, _, _>(1.., any.void(), peek(parser))
        .map(|((), _)| ())
        .take()
        .parse_next(input)
}

fn source_reference<'a>(input: &mut LexStream<'a>) -> WResult<()> {
    alt((
        primitives::phrase(&["this", "creature"]),
        primitives::phrase(&["this", "permanent"]),
        primitives::kw("this").void(),
        primitives::kw("it").void(),
    ))
    .parse_next(input)
}

fn you_and_permanents_filter<'a>(input: &mut LexStream<'a>) -> WResult<(bool, ObjectFilter)> {
    primitives::kw("you").parse_next(input)?;
    alt((
        primitives::kw("and/or").void(),
        primitives::phrase(&["and", "or"]),
        primitives::kw("and").void(),
    ))
    .parse_next(input)?;
    let other = opt(primitives::kw("other")).parse_next(input)?.is_some();
    let kind = alt((
        alt((primitives::kw("creature"), primitives::kw("creatures")))
            .value(Some(crate::types::CardType::Creature)),
        alt((primitives::kw("planeswalker"), primitives::kw("planeswalkers")))
            .value(Some(crate::types::CardType::Planeswalker)),
        alt((primitives::kw("permanent"), primitives::kw("permanents"))).value(None),
    ))
    .parse_next(input)?;
    primitives::phrase(&["you", "control"]).parse_next(input)?;
    let filter = match kind {
        Some(crate::types::CardType::Creature) => ObjectFilter::creature().you_control(),
        Some(card_type) => ObjectFilter::permanent().with_type(card_type).you_control(),
        None => ObjectFilter::permanent().you_control(),
    };
    Ok((other, if other { filter.other() } else { filter }))
}

fn you_and_permanents<'a>(input: &mut LexStream<'a>) -> WResult<bool> {
    you_and_permanents_filter
        .map(|(other, _)| other)
        .parse_next(input)
}

pub fn parse_you_and_permanents_filter_tokens(tokens: &[OwnedLexToken]) -> Option<ObjectFilter> {
    crate::grammar::primitives::probe_all(
        tokens,
        (you_and_permanents_filter, winnow::combinator::eof).map(|((_, filter), _)| filter),
        "you and matching permanents",
    )
}

fn source_of_your_choice<'a>(input: &mut LexStream<'a>) -> WResult<()> {
    opt(alt((primitives::kw("a"), primitives::kw("the")))).parse_next(input)?;
    primitives::phrase(&["source", "of", "your", "choice"]).parse_next(input)
}

fn has_source_of_your_choice(tokens: &[OwnedLexToken]) -> bool {
    let mut input = LexStream::new(tokens);
    repeat_till::<_, _, (), _, _, _, _>(0.., any.void(), source_of_your_choice)
        .parse_next(&mut input)
        .is_ok()
}

fn article<'a>(input: &mut LexStream<'a>) -> WResult<()> {
    alt((
        primitives::kw("a"),
        primitives::kw("an"),
        primitives::kw("the"),
    ))
    .void()
    .parse_next(input)
}

fn filter_descriptor_tokens<'a>(input: &mut LexStream<'a>) -> WResult<&'a [OwnedLexToken]> {
    opt(article).parse_next(input)?;
    let descriptor = repeat_till::<_, _, (), _, _, _, _>(
        0..,
        any.void(),
        peek((opt(primitives::kw("source")), winnow::combinator::eof).void()),
    )
    .map(|((), _)| ())
    .take()
    .parse_next(input)?;
    opt(primitives::kw("source")).parse_next(input)?;
    winnow::combinator::eof.parse_next(input)?;
    Ok(descriptor)
}

fn is_filter_connector(token: &OwnedLexToken) -> bool {
    primitives::parse_all(
        std::slice::from_ref(token),
        alt((primitives::kw("and"), primitives::kw("or"))).void(),
        "damage source connector",
    )
    .is_ok()
}

fn is_shadow_word(token: &OwnedLexToken) -> bool {
    primitives::parse_all(
        std::slice::from_ref(token),
        primitives::kw("shadow").void(),
        "damage source shadow",
    )
    .is_ok()
}

fn damage_source_filter_from_descriptor(descriptor: &[OwnedLexToken]) -> ObjectFilter {
    let mut filter = ObjectFilter::default();
    let mut colors: Option<crate::color::ColorSet> = None;
    let mut saw_chosen = false;
    // Each descriptor word this reading interprets is read; an
    // unrecognized word stays unread.
    let read = |token: &OwnedLexToken| crate::word_claims::claim_tokens(std::slice::from_ref(token));
    // "of the chosen type/color": the connective words before the chosen
    // quality read below.
    for window in descriptor.windows(4) {
        if window[0].as_word() == Some("of")
            && window[1].as_word() == Some("the")
            && window[2].as_word() == Some("chosen")
            && matches!(window[3].as_word(), Some("type" | "color"))
        {
            crate::word_claims::claim_tokens(&window[..2]);
        }
    }
    for token in descriptor {
        if is_filter_connector(token) {
            read(token);
            continue;
        }
        let Some(word) = token.as_word() else {
            continue;
        };
        if matches!(word, "spell" | "spells") {
            filter.zone = Some(crate::zone::Zone::Stack);
            read(token);
            continue;
        }
        if word.eq_ignore_ascii_case("chosen") {
            saw_chosen = true;
            read(token);
            continue;
        }
        if saw_chosen && word.eq_ignore_ascii_case("type") {
            filter.chosen_creature_type = true;
            saw_chosen = false;
            read(token);
            continue;
        }
        // "a source of your choice of the chosen color" (Story Circle).
        if saw_chosen && word.eq_ignore_ascii_case("color") {
            filter.chosen_color = true;
            saw_chosen = false;
            read(token);
            continue;
        }
        if let Some(color) = parse_color(word) {
            colors = Some(colors.unwrap_or_default().union(color));
            read(token);
            continue;
        }
        if let Some(card_type) = parse_card_type(word) {
            if filter
                .card_types
                .iter()
                .all(|existing| existing != &card_type)
            {
                filter.card_types.push(card_type);
            }
            read(token);
            continue;
        }
        if is_shadow_word(token) {
            filter = filter.with_static_ability(StaticAbilityId::Shadow);
            read(token);
            continue;
        }
        // "an unblocked creature of your choice" (Forcefield): combat status
        // is part of the source description, not a word to skip.
        match word.to_ascii_lowercase().as_str() {
            "unblocked" => filter.unblocked = true,
            "attacking" => filter.attacking = true,
            "blocking" => filter.blocking = true,
            "tapped" => filter.tapped = true,
            "untapped" => filter.untapped = true,
            _ => continue,
        }
        read(token);
    }
    filter.colors = colors;
    filter
}

fn damage_source_filter(tokens: &[OwnedLexToken]) -> Option<ObjectFilter> {
    let descriptor = crate::grammar::primitives::probe_all(
        tokens,
        filter_descriptor_tokens,
        "damage source filter descriptor",
    )?;
    Some(damage_source_filter_from_descriptor(descriptor))
}

fn token_is_word(token: &OwnedLexToken, expected: &str) -> bool {
    token
        .as_word()
        .is_some_and(|word| word.eq_ignore_ascii_case(expected))
}

/// Preserve both the fact that a source is chosen and the restrictions on
/// that choice. Oracle text uses both "artifact source of your choice" and
/// "creature of your choice with shadow" orderings.
fn damage_source_choice_filter(tokens: &[OwnedLexToken]) -> Option<Option<ObjectFilter>> {
    let choice_index = crate::slice_primitives::find_window_by(tokens, 3, |window| {
        token_is_word(&window[0], "of")
            && token_is_word(&window[1], "your")
            && token_is_word(&window[2], "choice")
    })?;

    // "of your choice" (and its "source" head noun) names the chooser of the
    // damage source this shape builds.
    crate::word_claims::claim_tokens(&tokens[choice_index..choice_index + 3]);
    let mut descriptor = tokens[..choice_index].to_vec();
    if descriptor
        .last()
        .is_some_and(|token| token_is_word(token, "source"))
    {
        crate::word_claims::claim_tokens(&tokens[choice_index - 1..choice_index]);
        descriptor.pop();
    }
    descriptor.extend_from_slice(&tokens[choice_index + 3..]);
    while descriptor.first().is_some_and(|token| {
        token_is_word(token, "a") || token_is_word(token, "an") || token_is_word(token, "the")
    }) {
        // The source's article ("a source of your choice").
        crate::word_claims::claim_tokens(&descriptor[..1]);
        descriptor.remove(0);
    }

    let filter = damage_source_filter_from_descriptor(&descriptor);
    if filter == ObjectFilter::default() {
        Some(None)
    } else {
        Some(Some(filter))
    }
}

fn tagged_source_kind<'a>(input: &mut LexStream<'a>) -> WResult<Option<CardType>> {
    primitives::kw("that").parse_next(input)?;
    let kind = opt(any).parse_next(input)?;
    winnow::combinator::eof.parse_next(input)?;
    Ok(kind
        .and_then(OwnedLexToken::as_word)
        .and_then(parse_card_type))
}

fn classify_damage_source(tokens: &[OwnedLexToken]) -> Option<DamageSourceShape<'_>> {
    if let Some(filter) = damage_source_choice_filter(tokens) {
        return Some(match filter {
            Some(filter) => DamageSourceShape::ChoiceMatching(filter),
            None => DamageSourceShape::Choice,
        });
    }
    if primitives::parse_prefix(tokens, primitives::kw("target")).is_some()
        || primitives::parse_prefix(tokens, primitives::phrase(&["another", "target"])).is_some()
    {
        return Some(DamageSourceShape::Target(tokens));
    }
    if primitives::parse_all(
        tokens,
        (primitives::kw("it"), winnow::combinator::eof).void(),
        "tagged damage source",
    )
    .is_ok()
    {
        return Some(DamageSourceShape::Tagged {
            card_type: None,
            source_tokens: tokens,
        });
    }
    if let Ok(card_type) = primitives::parse_all(tokens, tagged_source_kind, "tagged source kind") {
        return Some(DamageSourceShape::Tagged {
            card_type,
            source_tokens: tokens,
        });
    }
    // `this creature` names the source itself, not every object of its type.
    if crate::util::is_source_reference_words(&crate::lexer::token_word_refs(tokens)) {
        return Some(DamageSourceShape::Target(tokens));
    }
    damage_source_filter(tokens).map(DamageSourceShape::Filter)
}

fn classify_damage_target(tokens: &[OwnedLexToken]) -> DamageTargetShape<'_> {
    if tokens.is_empty() {
        DamageTargetShape::AnyTarget
    } else if primitives::parse_all(
        tokens,
        (
            primitives::phrase(&["any", "target"]),
            winnow::combinator::eof,
        )
            .void(),
        "any damage target",
    )
    .is_ok()
    {
        DamageTargetShape::Target(tokens)
    } else if primitives::parse_all(
        tokens,
        (primitives::kw("you"), winnow::combinator::eof).void(),
        "you damage target",
    )
    .is_ok()
    {
        DamageTargetShape::You
    } else if let Some(filter) = parse_you_and_permanents_filter_tokens(tokens) {
        DamageTargetShape::YouAndPermanents(filter)
    } else if primitives::parse_all(
        tokens,
        (
            alt((
                primitives::phrase(&["one", "or", "more", "players"]),
                primitives::phrase(&["a", "player"]),
            )),
            winnow::combinator::eof,
        )
            .void(),
        "any player damage target",
    )
    .is_ok()
    {
        DamageTargetShape::AnyPlayer
    } else {
        DamageTargetShape::Target(tokens)
    }
}

fn parse_prevent_next_damage_lexed<'a>(
    input: &mut LexStream<'a>,
) -> WResult<PreventNextDamageShape<'a>> {
    primitives::kw("prevent").parse_next(input)?;
    opt(primitives::kw("the")).parse_next(input)?;
    primitives::kw("next").parse_next(input)?;
    let amount_tokens = any.void().take().parse_next(input)?;
    let combat_only = opt(primitives::kw("combat")).parse_next(input)?.is_some();
    primitives::phrase(&["damage", "that", "would", "be", "dealt"]).parse_next(input)?;
    let duration_first = opt(primitives::phrase(&["this", "turn"]))
        .parse_next(input)?.is_some();
    primitives::kw("to").parse_next(input)?;
    let target_tokens = if duration_first {
        repeat_till(1.., any.void(), peek(alt((
            primitives::kw("by").void(), primitives::sentence_end(),
        )))).map(|((), _)| ()).take().parse_next(input)?
    } else {
        let target = one_or_more_tokens_before(input, primitives::phrase(&["this", "turn"]))?;
        primitives::phrase(&["this", "turn"]).parse_next(input)?;
        target
    };
    let source_of_your_choice = opt((primitives::kw("by"), source_of_your_choice))
        .parse_next(input)?
        .is_some();
    primitives::sentence_end().parse_next(input)?;
    let protects_you_and_permanents_you_control = primitives::parse_all(
        target_tokens,
        (you_and_permanents, winnow::combinator::eof).map(|(_, _)| ()),
        "prevent-next combined target",
    )
    .is_ok();
    Ok(PreventNextDamageShape {
        amount_tokens,
        target_tokens,
        source_of_your_choice,
        protects_you_and_permanents_you_control,
        combat_only,
    })
}

/// "Prevent the next N damage that a source of your choice would deal to
/// <recipient> this turn." (Refraction Trap): the active-voice spelling of
/// the chosen-source finite shield (CR 615.7, 609.7a).
fn parse_prevent_next_damage_by_chosen_source_lexed<'a>(
    input: &mut LexStream<'a>,
) -> WResult<PreventNextDamageShape<'a>> {
    primitives::kw("prevent").parse_next(input)?;
    opt(primitives::kw("the")).parse_next(input)?;
    primitives::kw("next").parse_next(input)?;
    let amount_tokens = any.void().take().parse_next(input)?;
    let combat_only = opt(primitives::kw("combat")).parse_next(input)?.is_some();
    primitives::phrase(&["damage", "that"]).parse_next(input)?;
    source_of_your_choice.parse_next(input)?;
    primitives::phrase(&["would", "deal", "to"]).parse_next(input)?;
    let target_tokens = one_or_more_tokens_before(input, primitives::phrase(&["this", "turn"]))?;
    primitives::phrase(&["this", "turn"]).parse_next(input)?;
    primitives::sentence_end().parse_next(input)?;
    let protects_you_and_permanents_you_control = primitives::parse_all(
        target_tokens,
        (you_and_permanents, winnow::combinator::eof).map(|(_, _)| ()),
        "prevent-next combined target",
    )
    .is_ok();
    Ok(PreventNextDamageShape {
        amount_tokens,
        target_tokens,
        source_of_your_choice: true,
        protects_you_and_permanents_you_control,
        combat_only,
    })
}

pub fn parse_prevent_next_damage_tokens(
    tokens: &[OwnedLexToken],
) -> Option<PreventNextDamageShape<'_>> {
    crate::grammar::primitives::probe_all(
        tokens,
        alt((
            parse_prevent_next_damage_lexed,
            parse_prevent_next_damage_by_chosen_source_lexed,
        )),
        "prevent next damage",
    )
}

/// "prevent the next 2 damage" with its recipient and duration elided: the
/// replacement half of "If it's a green creature, prevent the next 2 damage
/// instead" (Elvish Healer) restates only the amount of the preceding
/// finite shield. Returns the amount tokens and whether it is combat-only.
pub fn parse_prevent_next_damage_elided_recipient_tokens(
    tokens: &[OwnedLexToken],
) -> Option<(&[OwnedLexToken], bool)> {
    crate::grammar::primitives::probe_all(
        tokens,
        parse_prevent_next_damage_elided_recipient_lexed,
        "prevent next damage elided recipient",
    )
}

fn parse_prevent_next_damage_elided_recipient_lexed<'a>(
    input: &mut LexStream<'a>,
) -> WResult<(&'a [OwnedLexToken], bool)> {
    primitives::kw("prevent").parse_next(input)?;
    opt(primitives::kw("the")).parse_next(input)?;
    primitives::kw("next").parse_next(input)?;
    let amount_tokens = any.void().take().parse_next(input)?;
    let combat_only = opt(primitives::kw("combat")).parse_next(input)?.is_some();
    primitives::kw("damage").parse_next(input)?;
    opt(primitives::kw("instead")).parse_next(input)?;
    primitives::sentence_end().parse_next(input)?;
    Ok((amount_tokens, combat_only))
}

fn reflect_tail<'a>(input: &mut LexStream<'a>) -> WResult<bool> {
    primitives::phrase(&[
        "prevent",
        "that",
        "damage",
        "if",
        "damage",
        "is",
        "prevented",
        "this",
        "way",
    ])
    .parse_next(input)?;
    tokens_before(input, primitives::sentence_end())?;
    primitives::sentence_end().parse_next(input)?;
    Ok(true)
}

/// "instead that source deals that much damage to you and this spell deals
/// that much damage to that source's controller" (Eye for an Eye).
fn redeal_and_reflect_tail<'a>(input: &mut LexStream<'a>) -> WResult<()> {
    primitives::phrase(&[
        "instead", "that", "source", "deals", "that", "much", "damage", "to", "you", "and",
    ])
    .parse_next(input)?;
    tokens_before(
        input,
        primitives::phrase(&["deals", "that", "much", "damage", "to", "that"]),
    )?;
    primitives::phrase(&["deals", "that", "much", "damage", "to", "that"]).parse_next(input)?;
    alt((
        primitives::phrase(&["source's", "controller"]),
        primitives::phrase(&["sources", "controller"]),
    ))
    .parse_next(input)?;
    primitives::sentence_end().parse_next(input)?;
    Ok(())
}

fn simple_prevent_tail<'a>(input: &mut LexStream<'a>) -> WResult<bool> {
    primitives::phrase(&["prevent", "that", "damage"]).parse_next(input)?;
    primitives::sentence_end().parse_next(input)?;
    Ok(false)
}

/// "prevent half that damage, rounded down" (Dark Sphere).
fn half_prevent_tail<'a>(
    input: &mut LexStream<'a>,
) -> WResult<ironsmith_core::NextTimeDamagePreventionPortion> {
    primitives::phrase(&["prevent", "half", "that", "damage"]).parse_next(input)?;
    opt(primitives::comma()).parse_next(input)?;
    primitives::phrase(&["rounded", "down"]).parse_next(input)?;
    primitives::sentence_end().parse_next(input)?;
    Ok(ironsmith_core::NextTimeDamagePreventionPortion::HalfRoundedDown)
}

/// "prevent all but 1 of that damage" (Forcefield).
fn all_but_prevent_tail<'a>(
    input: &mut LexStream<'a>,
) -> WResult<ironsmith_core::NextTimeDamagePreventionPortion> {
    primitives::phrase(&["prevent", "all", "but"]).parse_next(input)?;
    let remaining = primitives::number_token.parse_next(input)?;
    primitives::phrase(&["of", "that", "damage"]).parse_next(input)?;
    primitives::sentence_end().parse_next(input)?;
    Ok(ironsmith_core::NextTimeDamagePreventionPortion::AllBut(remaining))
}

fn parse_prevent_next_time_damage_lexed<'a>(
    input: &mut LexStream<'a>,
) -> WResult<PreventNextTimeDamageShape<'a>> {
    primitives::phrase(&["the", "next", "time"]).parse_next(input)?;
    let source_tokens = one_or_more_tokens_before(input, primitives::kw("would").void())?;
    primitives::phrase(&["would", "deal"]).parse_next(input)?;
    let combat_only = opt(primitives::kw("combat")).parse_next(input)?.is_some();
    primitives::kw("damage").parse_next(input)?;
    opt(primitives::kw("to")).parse_next(input)?;
    // "this combat" (Ria Ivor) bounds a combat-damage shield to the
    // combat it is created in; it is otherwise the same one-shot shield.
    let target_tokens = tokens_before(
        input,
        alt((
            primitives::phrase(&["this", "turn"]),
            primitives::phrase(&["this", "combat"]),
        )),
    )?;
    let this_combat = alt((
        primitives::phrase(&["this", "turn"]).value(false),
        primitives::phrase(&["this", "combat"]).value(true),
    ))
    .parse_next(input)?;
    if this_combat && !combat_only {
        return Err(winnow::error::ErrMode::Backtrack(
            winnow::error::ContextError::new(),
        ));
    }
    opt(primitives::comma()).parse_next(input)?;
    let (reflect_damage_to_source_controller, portion) = alt((
        reflect_tail.map(|reflect| (reflect, ironsmith_core::NextTimeDamagePreventionPortion::All)),
        redeal_and_reflect_tail
            .map(|()| (true, ironsmith_core::NextTimeDamagePreventionPortion::ReflectOnly)),
        simple_prevent_tail
            .map(|reflect| (reflect, ironsmith_core::NextTimeDamagePreventionPortion::All)),
        half_prevent_tail.map(|portion| (false, portion)),
        all_but_prevent_tail.map(|portion| (false, portion)),
    ))
    .parse_next(input)?;
    Ok(PreventNextTimeDamageShape {
        source: classify_damage_source(source_tokens)
            .ok_or_else(|| winnow::error::ErrMode::Backtrack(winnow::error::ContextError::new()))?,
        target: classify_damage_target(target_tokens),
        reflect_damage_to_source_controller,
        portion,
        combat_only,
        this_combat,
    })
}

pub fn parse_prevent_next_time_damage_tokens(
    tokens: &[OwnedLexToken],
) -> Option<PreventNextTimeDamageShape<'_>> {
    crate::grammar::primitives::probe_all(
        tokens,
        parse_prevent_next_time_damage_lexed,
        "prevent next time damage",
    )
}

fn parse_destroy_damage_target_reference<'a>(
    input: &mut LexStream<'a>,
) -> WResult<DestroyDamageTargetReference> {
    alt((
        primitives::kw("it").value(DestroyDamageTargetReference::It),
        primitives::phrase(&["that", "creature"]).value(DestroyDamageTargetReference::Creature),
        primitives::phrase(&["that", "permanent"]).value(DestroyDamageTargetReference::Permanent),
    ))
    .parse_next(input)
}

fn parse_replace_next_damage_with_destroy_lexed<'a>(
    input: &mut LexStream<'a>,
) -> WResult<ReplaceNextDamageWithDestroyShape<'a>> {
    primitives::phrase(&[
        "the", "next", "time", "damage", "would", "be", "dealt", "to",
    ])
    .parse_next(input)?;
    let target_tokens = one_or_more_tokens_before(input, primitives::phrase(&["this", "turn"]))?;
    primitives::phrase(&["this", "turn"]).parse_next(input)?;
    opt(primitives::comma()).parse_next(input)?;
    primitives::kw("destroy").parse_next(input)?;
    let destroyed_reference = parse_destroy_damage_target_reference.parse_next(input)?;
    primitives::kw("instead").parse_next(input)?;
    primitives::sentence_end().parse_next(input)?;
    Ok(ReplaceNextDamageWithDestroyShape {
        target_tokens,
        destroyed_reference,
    })
}

pub fn parse_replace_next_damage_with_destroy_tokens(
    tokens: &[OwnedLexToken],
) -> Option<ReplaceNextDamageWithDestroyShape<'_>> {
    crate::grammar::primitives::probe_all(
        tokens,
        parse_replace_next_damage_with_destroy_lexed,
        "replace next damage with destroy",
    )
}

fn parse_all_to_you_and_permanents<'a>(
    input: &mut LexStream<'a>,
) -> WResult<RedirectNextDamageShape<'a>> {
    primitives::phrase(&[
        "all", "damage", "that", "would", "be", "dealt", "this", "turn", "to",
    ])
    .parse_next(input)?;
    let other = you_and_permanents.parse_next(input)?;
    primitives::phrase(&["is", "dealt", "to"]).parse_next(input)?;
    let destination_tokens = one_or_more_tokens_before(input, primitives::kw("instead").void())?;
    primitives::kw("instead").parse_next(input)?;
    primitives::sentence_end().parse_next(input)?;
    Ok(RedirectNextDamageShape::AllToYouAndPermanents {
        other,
        destination_tokens,
    })
}

fn source_controller_destination<'a>(input: &mut LexStream<'a>) -> WResult<()> {
    alt((
        primitives::phrase(&["that", "spell's", "controller"]),
        primitives::phrase(&["that", "spells", "controller"]),
        primitives::phrase(&["that", "source's", "controller"]),
        primitives::phrase(&["that", "sources", "controller"]),
    ))
    .parse_next(input)
}

fn parse_all_by_source<'a>(input: &mut LexStream<'a>) -> WResult<RedirectNextDamageShape<'a>> {
    primitives::phrase(&[
        "all", "damage", "that", "would", "be", "dealt", "this", "turn", "by",
    ])
    .parse_next(input)?;
    let source_tokens =
        one_or_more_tokens_before(input, primitives::phrase(&["is", "dealt", "to"]))?;
    primitives::phrase(&["is", "dealt", "to"]).parse_next(input)?;
    source_controller_destination.parse_next(input)?;
    primitives::kw("instead").parse_next(input)?;
    primitives::sentence_end().parse_next(input)?;
    Ok(RedirectNextDamageShape::AllBySourceToSourceController { source_tokens })
}

fn destination_to_source_or_controller<'a>(
    input: &mut LexStream<'a>,
) -> WResult<RedirectDamageDestinationShape<'a>> {
    alt((
        source_reference.value(RedirectDamageDestinationShape::SourceObject),
        primitives::kw("you").value(RedirectDamageDestinationShape::Controller),
    ))
    .parse_next(input)
}

fn parse_all_to_target_by_choice<'a>(
    input: &mut LexStream<'a>,
) -> WResult<RedirectNextDamageShape<'a>> {
    primitives::phrase(&["all", "damage", "that", "would", "be", "dealt", "to"])
        .parse_next(input)?;
    let target_tokens = one_or_more_tokens_before(input, primitives::phrase(&["this", "turn"]))?;
    primitives::phrase(&["this", "turn", "by"]).parse_next(input)?;
    let source_tokens =
        one_or_more_tokens_before(input, primitives::phrase(&["is", "dealt", "to"]))?;
    if !has_source_of_your_choice(source_tokens) {
        return Err(winnow::error::ErrMode::Backtrack(
            winnow::error::ContextError::new(),
        ));
    }
    primitives::phrase(&["is", "dealt", "to"]).parse_next(input)?;
    let destination = destination_to_source_or_controller.parse_next(input)?;
    primitives::kw("instead").parse_next(input)?;
    primitives::sentence_end().parse_next(input)?;
    Ok(RedirectNextDamageShape::AllToTargetByChosenSource {
        target_tokens,
        destination,
    })
}

/// "All damage that would be dealt this turn to target creature you control
/// by a source of your choice is dealt to another target creature instead."
/// (Kor Chant): the duration leads, and the destination is a second target.
pub(super) fn parse_all_this_turn_to_target_by_choice<'a>(
    input: &mut LexStream<'a>,
) -> WResult<RedirectNextDamageShape<'a>> {
    primitives::phrase(&[
        "all", "damage", "that", "would", "be", "dealt", "this", "turn", "to",
    ])
    .parse_next(input)?;
    let target_tokens = one_or_more_tokens_before(input, primitives::kw("by").void())?;
    primitives::kw("by").parse_next(input)?;
    let source_tokens =
        one_or_more_tokens_before(input, primitives::phrase(&["is", "dealt", "to"]))?;
    if !has_source_of_your_choice(source_tokens) {
        return Err(winnow::error::ErrMode::Backtrack(
            winnow::error::ContextError::new(),
        ));
    }
    primitives::phrase(&["is", "dealt", "to"]).parse_next(input)?;
    let destination_tokens = one_or_more_tokens_before(input, primitives::kw("instead").void())?;
    if !destination_tokens.iter().any(|token| token.matches_word("target")) {
        return Err(winnow::error::ErrMode::Backtrack(
            winnow::error::ContextError::new(),
        ));
    }
    primitives::kw("instead").parse_next(input)?;
    primitives::sentence_end().parse_next(input)?;
    Ok(RedirectNextDamageShape::AllToTargetByChosenSource {
        target_tokens,
        destination: RedirectDamageDestinationShape::Target(destination_tokens),
    })
}

#[cfg(test)]
#[path = "damage_inline_tests.rs"]
mod tests;

#[path = "damage/combat.rs"]
mod combat_programs;
use combat_programs::parse_redirect_next_damage_lexed;
pub use combat_programs::parse_redirect_next_damage_tokens;
#[path = "damage/core.rs"]
mod core_programs;
use core_programs::{
    next_time_tail, parse_next_amount, parse_next_amount_by_chosen_source, parse_next_time,
};
#[path = "damage/condition.rs"]
mod condition_programs;
use condition_programs::{classify_next_amount_destination, classify_next_time_destination};
