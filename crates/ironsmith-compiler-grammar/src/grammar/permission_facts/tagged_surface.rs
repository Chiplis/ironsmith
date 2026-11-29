//! Typed surface facts for tagged cast and play permission clauses.
//!
//! This module deliberately stops at grammar-owned facts.  The permission
//! family remains responsible for turning these facts into grants and effects.

use crate::effect::{Value, ValueComparisonOperator};
use crate::lexer::{LexStream, OwnedLexToken, trim_lexed_commas};

use winnow::combinator::{alt, eof, opt, repeat_till};
use crate::grammar::primitives::peek;
use winnow::error::ModalResult as WResult;
use winnow::prelude::*;
use winnow::token::any;

use super::super::{effects, leaf, primitives, values};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PermissionActor {
    You,
    AnyPlayer,
    ItsOwner,
    Implicit,
    /// "that creature's controller": in a triggered ability, the controller
    /// of the creature that caused the event (the trigger's event source).
    TriggeringCreatureController,
    ThatPlayer,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PermissionVerb {
    Cast,
    Play,
}

impl PermissionVerb {
    pub fn allows_land(self) -> bool {
        self == Self::Play
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PermissionLeadFact<'a> {
    pub actor: PermissionActor,
    pub verb: PermissionVerb,
    pub rest_tokens: &'a [OwnedLexToken],
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TaggedPermissionReference {
    LastTagged,
    SourceExiled,
    LastRevealed,
    SourceExiledSelf,
    PriorExiledCard,
    CurrentIteratedObject,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TaggedPermissionTargetSurface {
    It,
    ThatCard,
    ThatSpell,
    Them,
    ThoseCards,
    SpellsFromAmongThoseCards,
    SpellsFromAmongThoseExiledCards,
    SpellFromAmongSourceExiledCards,
    Other,
    ThisCard,
    /// "spells from among cards exiled with this Saga" (King Narfi's
    /// Betrayal): the source-linked pool named by its Saga source.
    CardsExiledWithThisSaga,
    /// "cards exiled this way" (Hex Magic): the same set as `ThoseCards`.
    CardsExiledThisWay,
    /// "lands and cast spells from among cards exiled this way" (Magus of
    /// the Mind): the same set as `ThoseCards`.
    LandsAndSpellsFromAmongCardsExiledThisWay,
    /// "lands and cast spells from among the exiled cards" (Elder Brain).
    LandsAndSpellsFromAmongTheExiledCards,
    /// "the chosen cards" (Ensign Pavel Chekov).
    TheChosenCards,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TaggedPermissionTargetFact<'a> {
    pub reference: TaggedPermissionReference,
    pub as_copy: bool,
    pub surface: TaggedPermissionTargetSurface,
    /// Total uses shared by the tagged collection. This preserves deferred
    /// choices such as "play one of those cards" without selecting a card
    /// when the permission is created.
    pub max_plays: Option<u32>,
    pub rest_tokens: &'a [OwnedLexToken],
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UntilSourceExilesAnotherPermissionFact<'a> {
    pub actor: PermissionActor,
    pub verb: PermissionVerb,
    pub reference: TaggedPermissionReference,
    pub target_surface: TaggedPermissionTargetSurface,
    pub source_reference_tokens: &'a [OwnedLexToken],
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PermissionLifetimeFact {
    Immediate,
    ThisTurn,
    UntilEndOfTurn,
    UntilYourNextTurn,
    UntilPlayerNextTurnEnd,
    UntilPlayerNextTurnStart,
    UntilPlayerNextEndStep,
    DuringYourNextTurn,
    DuringPlayerNextTurn,
    UntilEndOfCombatOnYourNextTurn,
    UntilEndOfCombatOnPlayerNextTurn,
    UntilYourNextEndStep,
    ForAsLongAsExiled,
    ForAsLongAsYouControlSource,
    ForAsLongAsSourceOnBattlefield,
    Static,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PermissionLifetimePrefixFact<'a> {
    pub lifetime: PermissionLifetimeFact,
    pub rest_tokens: &'a [OwnedLexToken],
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ManaSpendCastReference {
    It,
    ThatSpell,
    Them,
    ThoseSpells,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AllowAnyColorForCastSuffixFact<'a> {
    pub body_tokens: &'a [OwnedLexToken],
    pub mana_spend_mode: ironsmith_core::value_model::ManaSpendMode,
    pub reference: ManaSpendCastReference,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PermissionTailFact {
    pub lifetime: PermissionLifetimeFact,
    pub without_paying_mana_cost: bool,
    pub allow_any_color_for_cast: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TaggedPermissionTailFact<'a> {
    pub from_exile: bool,
    pub tail_tokens: &'a [OwnedLexToken],
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ConditionalTaggedFreeCastTailFact<'a> {
    pub lifetime: PermissionLifetimeFact,
    pub condition_tokens: &'a [OwnedLexToken],
}

#[derive(Debug, Clone, PartialEq)]
pub struct TaggedManaValueConditionFact {
    pub operator: ValueComparisonOperator,
    pub right: Value,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UnsupportedPermissionFact {
    AdditionalLandEachTurn,
    ForAsLongAsPlayCast,
}

#[derive(Debug, Clone, PartialEq)]
pub struct AdditionalLandPlayFact<'a> {
    pub count: Value,
    pub count_tokens: &'a [OwnedLexToken],
    /// Authored "up to" ceiling ("play up to three additional lands").
    pub up_to: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RevealedTopLibraryPermissionFact<'a> {
    pub permission_tokens: &'a [OwnedLexToken],
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TaggedLookReference {
    It,
    ThatCard,
    Them,
    ThoseCards,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ForAsLongAsLookAtTaggedFact<'a> {
    pub lifetime: PermissionLifetimeFact,
    pub reference: TaggedLookReference,
    pub permission_tokens: &'a [OwnedLexToken],
}

/// A spell-subject-qualified reference to the collection tagged by a preceding
/// action, such as "noncreature spells from among those cards".
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SpellsFromTaggedFact<'a> {
    pub reference: TaggedPermissionReference,
    pub subject_tokens: &'a [OwnedLexToken],
    pub surface: TaggedPermissionTargetSurface,
    pub tail_tokens: &'a [OwnedLexToken],
}

pub fn parse_permission_lead_tokens(tokens: &[OwnedLexToken]) -> Option<PermissionLeadFact<'_>> {
    let ((actor, verb), rest_tokens) =
        primitives::parse_prefix(tokens, parse_permission_lead_lexed)?;
    Some(PermissionLeadFact {
        actor,
        verb,
        rest_tokens,
    })
}

pub fn parse_tagged_permission_target_tokens(
    tokens: &[OwnedLexToken],
) -> Option<TaggedPermissionTargetFact<'_>> {
    let ((reference, as_copy, surface, max_plays), rest_tokens) =
        primitives::parse_prefix(tokens, parse_tagged_permission_target_lexed)?;
    Some(TaggedPermissionTargetFact {
        reference,
        as_copy,
        surface,
        max_plays,
        rest_tokens,
    })
}

pub fn parse_tagged_permission_target_surface_tokens(
    tokens: &[OwnedLexToken],
) -> TaggedPermissionTargetSurface {
    primitives::parse_all(
        tokens,
        parse_tagged_permission_target_surface_lexed,
        "tagged-permission-target-surface",
    )
    .unwrap_or(TaggedPermissionTargetSurface::Other)
}

pub fn parse_until_source_exiles_another_permission_tokens(
    tokens: &[OwnedLexToken],
) -> Option<UntilSourceExilesAnotherPermissionFact<'_>> {
    crate::grammar::primitives::probe_all(
        tokens,
        parse_until_source_exiles_another_permission_lexed,
        "until-source-exiles-another-permission",
    )
}

pub fn parse_permission_lifetime_prefix_tokens(
    tokens: &[OwnedLexToken],
) -> Option<PermissionLifetimePrefixFact<'_>> {
    let (lifetime, rest_tokens) =
        primitives::parse_prefix(tokens, parse_permission_lifetime_lexed)?;
    Some(PermissionLifetimePrefixFact {
        lifetime,
        rest_tokens,
    })
}

pub fn parse_permission_duration_prefix_tokens(
    tokens: &[OwnedLexToken],
) -> Option<PermissionLifetimePrefixFact<'_>> {
    if let Some((lifetime, rest_tokens)) =
        primitives::parse_prefix(tokens, parse_permission_turn_duration_lexed)
    {
        return Some(PermissionLifetimePrefixFact {
            lifetime,
            rest_tokens,
        });
    }
    let parsed = parse_permission_lifetime_prefix_tokens(tokens)?;
    (parsed.lifetime == PermissionLifetimeFact::ForAsLongAsExiled).then_some(parsed)
}

/// A complete conditional rider belongs to the preceding play permission.
pub fn parse_cast_this_way_mana_rider_tokens(tokens: &[OwnedLexToken])
    -> Option<ironsmith_core::value_model::ManaSpendMode> {
    primitives::probe_all(tokens, |input: &mut LexStream<'_>| {
        primitives::phrase(&["if", "you", "cast", "a", "spell", "this", "way"]).parse_next(input)?;
        opt(primitives::comma()).parse_next(input)?;
        primitives::phrase(&["you", "may", "spend", "mana", "as", "though", "it", "were", "mana", "of", "any"]).parse_next(input)?;
        let mode = alt((primitives::kw("color").value(ironsmith_core::value_model::ManaSpendMode::AnyColor),
            primitives::kw("type").value(ironsmith_core::value_model::ManaSpendMode::AnyType))).parse_next(input)?;
        primitives::phrase(&["to", "cast", "it"]).parse_next(input)?;
        primitives::sentence_end().parse_next(input)?;
        Ok(mode)
    }, "cast-this-way-mana-rider")
}

pub fn parse_allow_any_color_for_cast_suffix_tokens(
    tokens: &[OwnedLexToken],
) -> Option<AllowAnyColorForCastSuffixFact<'_>> {
    crate::grammar::primitives::probe_all(
        tokens,
        parse_allow_any_color_for_cast_suffix_lexed,
        "allow-any-color-for-cast-suffix",
    )
}

/// Reuse the complete typed source-presence duration grammar. The optional
/// price precedes the duration, and every remaining token must be consumed.
pub fn parse_source_battlefield_permission_tail_tokens(
    tokens: &[OwnedLexToken],
) -> Option<(bool, ironsmith_core::SourceReferenceSurface)> {
    let (free, duration) = primitives::parse_prefix(tokens, opt(parse_without_paying_mana_cost_lexed))?;
    let parsed = crate::grammar::effects::control_copy_attach_shapes::parse_permanent_control_duration_shape(duration)?;
    if parsed.until != crate::effect::Until::while_source_remains_on_battlefield() || parsed.condition.is_some() { return None; }
    Some((free.is_some(), parsed.source_surface?))
}

/// Complete standalone private inspection permission over an exact antecedent.
pub fn parse_look_tagged_while_exiled_tokens(tokens: &[OwnedLexToken]) -> Option<TaggedLookReference> {
    primitives::probe_all(tokens, |input: &mut LexStream<'_>| {
        primitives::phrase(&["you", "may", "look", "at"]).parse_next(input)?;
        let reference = alt((
            primitives::kw("it").value(TaggedLookReference::It),
            primitives::phrase(&["that", "card"]).value(TaggedLookReference::ThatCard),
            primitives::kw("them").value(TaggedLookReference::Them),
            primitives::phrase(&["those", "cards"]).value(TaggedLookReference::ThoseCards),
        )).parse_next(input)?;
        parse_for_as_long_as_exiled_lexed.parse_next(input)?;
        primitives::sentence_end().parse_next(input)?;
        Ok(reference)
    }, "look-tagged-while-exiled")
}

pub fn parse_permission_tail_tokens(
    tokens: &[OwnedLexToken],
    default_lifetime: PermissionLifetimeFact,
) -> Option<PermissionTailFact> {
    let (body_tokens, allow_any_color_for_cast) =
        if let Some(parsed) = parse_allow_any_color_for_cast_suffix_tokens(tokens) {
            (trim_lexed_commas(parsed.body_tokens), true)
        } else {
            (tokens, false)
        };
    let (lifetime, without_paying_mana_cost) = if let Some((free, _)) =
        parse_source_battlefield_permission_tail_tokens(body_tokens)
    {
        (PermissionLifetimeFact::ForAsLongAsSourceOnBattlefield, free)
    } else {
        crate::grammar::primitives::probe_all(
            body_tokens,
            |input: &mut LexStream<'_>| parse_permission_tail_lexed(input, default_lifetime),
            "permission-tail",
        )?
    };
    Some(PermissionTailFact {
        lifetime,
        without_paying_mana_cost,
        allow_any_color_for_cast,
    })
}

pub fn parse_tagged_permission_tail_tokens(
    tokens: &[OwnedLexToken],
) -> TaggedPermissionTailFact<'_> {
    if let Some(((), tail_tokens)) =
        primitives::parse_prefix(tokens, primitives::phrase(&["from", "exile"]))
    {
        return TaggedPermissionTailFact {
            from_exile: true,
            tail_tokens,
        };
    }
    TaggedPermissionTailFact {
        from_exile: false,
        tail_tokens: tokens,
    }
}

pub fn parse_conditional_tagged_free_cast_tail_tokens(
    tokens: &[OwnedLexToken],
) -> Option<ConditionalTaggedFreeCastTailFact<'_>> {
    crate::grammar::primitives::probe_all(
        tokens,
        parse_conditional_tagged_free_cast_tail_lexed,
        "conditional-tagged-free-cast-tail",
    )
}

pub fn parse_tagged_mana_value_condition_tokens(
    tokens: &[OwnedLexToken],
) -> Option<TaggedManaValueConditionFact> {
    let (_, comparison_tokens) =
        primitives::parse_prefix(tokens, parse_tagged_mana_value_condition_intro_lexed)?;
    let (operator, right_tokens) = values::parse_value_comparison_tokens(comparison_tokens)?;
    let right = effects::parse_consult_condition_value_shape(right_tokens)?;
    Some(TaggedManaValueConditionFact { operator, right })
}

pub fn parse_additional_land_play_tokens(
    tokens: &[OwnedLexToken],
) -> Option<AdditionalLandPlayFact<'_>> {
    crate::grammar::primitives::probe_all(
        tokens,
        parse_additional_land_play_lexed,
        "additional-land-play",
    )
}

pub fn parse_unsupported_permission_tokens(
    tokens: &[OwnedLexToken],
) -> Option<UnsupportedPermissionFact> {
    crate::grammar::primitives::probe_all(
        tokens,
        parse_unsupported_permission_lexed,
        "unsupported-permission",
    )
}

pub fn parse_revealed_top_library_permission_tokens(
    tokens: &[OwnedLexToken],
) -> Option<RevealedTopLibraryPermissionFact<'_>> {
    crate::grammar::primitives::probe_all(
        tokens,
        parse_revealed_top_library_permission_lexed,
        "revealed-top-library-permission",
    )
}

pub fn parse_for_as_long_as_look_at_tagged_tokens(
    tokens: &[OwnedLexToken],
) -> Option<ForAsLongAsLookAtTaggedFact<'_>> {
    crate::grammar::primitives::probe_all(
        tokens,
        parse_for_as_long_as_look_at_tagged_lexed,
        "for-as-long-as-look-at-tagged",
    )
}

pub fn parse_spells_from_tagged_tokens(
    tokens: &[OwnedLexToken],
) -> Option<SpellsFromTaggedFact<'_>> {
    let (scope_start, surface, tail_tokens) = primitives::find_prefix(tokens, || {
        alt((
            primitives::phrase(&["from", "among", "those", "cards"])
                .value(TaggedPermissionTargetSurface::SpellsFromAmongThoseCards),
            primitives::phrase(&["from", "among", "those", "exiled", "cards"])
                .value(TaggedPermissionTargetSurface::SpellsFromAmongThoseExiledCards),
            primitives::phrase(&["from", "among", "them"])
                .value(TaggedPermissionTargetSurface::Other),
            primitives::phrase(&["exiled", "this", "way"])
                .value(TaggedPermissionTargetSurface::CardsExiledThisWay),
        ))
    })?;
    let subject_tokens = trim_lexed_commas(&tokens[..scope_start]);
    // "You may play lands from among those cards" (The Omenkeel): the
    // land-play half of a filtered pool names the bare card type.
    let lands_subject = primitives::probe_all(
        subject_tokens,
        (primitives::kw("lands"), primitives::sentence_end()),
        "lands-from-among-tagged-subject",
    )
    .is_some();
    if subject_tokens.is_empty()
        || (!lands_subject
            && primitives::find_prefix(subject_tokens, || {
                alt((primitives::kw("spell"), primitives::kw("spells"))).void()
            })
            .is_none())
    {
        return None;
    }

    // "you may play lands and cast spells from among cards exiled this way"
    // (Magus of the Mind): the land-and-spell pair names the whole pool.
    const LANDS_AND_SPELLS: [&str; 7] = ["lands", "and", "cast", "spells", "from", "among", "cards"];
    let surface = if surface == TaggedPermissionTargetSurface::CardsExiledThisWay
        && crate::lexer::token_word_refs(subject_tokens).ends_with(&LANDS_AND_SPELLS)
    {
        // The pair reading consumes those words, "cast" included, which the
        // spell filter downstream never reads.
        let pair_words = subject_tokens
            .iter()
            .filter(|token| token.as_word().is_some())
            .rev()
            .take(LANDS_AND_SPELLS.len());
        for token in pair_words {
            crate::word_claims::claim_tokens(std::slice::from_ref(token));
        }
        TaggedPermissionTargetSurface::LandsAndSpellsFromAmongCardsExiledThisWay
    } else {
        surface
    };
    Some(SpellsFromTaggedFact {
        reference: TaggedPermissionReference::LastTagged,
        subject_tokens,
        surface,
        tail_tokens,
    })
}

fn parse_permission_lead_lexed<'a>(
    input: &mut LexStream<'a>,
) -> WResult<(PermissionActor, PermissionVerb)> {
    alt((
        (
            alt((
                primitives::kw("you").value(PermissionActor::You),
                primitives::phrase(&["any", "player"]).value(PermissionActor::AnyPlayer),
                primitives::kw("players").value(PermissionActor::AnyPlayer),
                primitives::phrase(&["that", "player"]).value(PermissionActor::ThatPlayer),
                primitives::phrase(&["its", "owner"]).value(PermissionActor::ItsOwner),
                primitives::phrase(&["that", "creature's", "controller"])
                    .value(PermissionActor::TriggeringCreatureController),
            )),
            primitives::kw("may"),
            parse_permission_verb_lexed,
        )
            .map(|(actor, _, verb)| (actor, verb)),
        parse_permission_verb_lexed.map(|verb| (PermissionActor::Implicit, verb)),
    ))
    .parse_next(input)
}

fn parse_permission_verb_lexed<'a>(input: &mut LexStream<'a>) -> WResult<PermissionVerb> {
    alt((
        primitives::kw("cast").value(PermissionVerb::Cast),
        primitives::kw("play").value(PermissionVerb::Play),
    ))
    .parse_next(input)
}

/// Copying a referenced card is an operand modifier, independent of the
/// actor, payment, surrounding trigger and lifetime of the cast instruction.
fn parse_copy_of_tagged_permission_target<'a>(input: &mut LexStream<'a>) -> WResult<(TaggedPermissionReference,bool,TaggedPermissionTargetSurface,Option<u32>)> {
    primitives::phrase(&["a","copy","of"]).parse_next(input)?;
    let (reference,as_copy,surface,max_plays)=parse_tagged_permission_target_lexed.parse_next(input)?;
    if as_copy || max_plays.is_some() {return Err(primitives::backtrack_err("copy of tagged card","one card reference"));}
    Ok((reference,true,surface,None))
}

/// Explicit local operands share one outer alternative. Winnow's tuple-based
/// `alt` supports at most nine arms; each local operand retains its own tag.
fn parse_explicit_local_tagged_permission_target<'a>(
    input: &mut LexStream<'a>,
) -> WResult<(TaggedPermissionReference, bool, TaggedPermissionTargetSurface, Option<u32>)> {
    alt((
        primitives::any_phrase(&[
            &["the", "iterated", "card"],
            &["the", "iterated", "object"],
        ]).value((
            TaggedPermissionReference::CurrentIteratedObject,
            false,
            TaggedPermissionTargetSurface::ThatCard,
            None::<u32>,
        )),
        primitives::phrase(&["the", "exiled", "card"]).value((
            TaggedPermissionReference::PriorExiledCard,
            false,
            TaggedPermissionTargetSurface::ThatCard,
            None::<u32>,
        )),
    )).parse_next(input)
}

fn parse_tagged_permission_target_lexed<'a>(
    input: &mut LexStream<'a>,
) -> WResult<(
    TaggedPermissionReference,
    bool,
    TaggedPermissionTargetSurface,
    Option<u32>,
)> {
    alt((
        parse_copy_of_tagged_permission_target,
        parse_explicit_local_tagged_permission_target,
        alt((
        primitives::phrase(&["the", "card", "exiled", "this", "way"])
            .value((TaggedPermissionReference::LastTagged, false,
                TaggedPermissionTargetSurface::ThatCard, None)),
        // "You may play lands and cast spells from among cards exiled this
        // way without paying their mana costs." (Gix, Magus of the Mind):
        // to play a card is to play a land or cast a spell (CR 305.1, 601.1), so
        // the permission covers exactly those exiled cards.
        primitives::phrase(&[
            "lands", "and", "cast", "spells", "from", "among", "cards", "exiled", "this", "way",
        ])
        .value((
            TaggedPermissionReference::LastTagged,
            false,
            TaggedPermissionTargetSurface::LandsAndSpellsFromAmongCardsExiledThisWay,
            None,
        )),
        primitives::phrase(&[
            "lands", "and", "cast", "spells", "from", "among", "the", "exiled", "cards",
        ])
        .value((
            TaggedPermissionReference::LastTagged,
            false,
            TaggedPermissionTargetSurface::LandsAndSpellsFromAmongTheExiledCards,
            None,
        )),
        primitives::phrase(&["lands", "and", "cast", "spells", "from", "among", "those", "cards"])
            .value((TaggedPermissionReference::LastTagged, false, TaggedPermissionTargetSurface::Other, None)),
        )),
        (
            primitives::phrase(&["this", "card"]),
            // This cross-zone self reference is the durable exile permission,
            // not an immediate cast-source instruction (for example madness).
            peek(primitives::phrase(&["for", "as", "long", "as", "it", "remains", "exiled"])),
        ).value((
            TaggedPermissionReference::SourceExiledSelf,
            false,
            TaggedPermissionTargetSurface::ThisCard,
            None,
        )),
        // "you may play a card exiled with Raphael": one play shared by the
        // source-linked exile pool.
        (
            primitives::phrase(&["a", "card", "exiled", "with", "this"]),
            opt(primitives::any_phrase(&[
                &["creature"],
                &["artifact"],
                &["enchantment"],
                &["permanent"],
                &["card"],
                &["land"],
            ])),
        )
            .value((
                TaggedPermissionReference::SourceExiled,
                false,
                TaggedPermissionTargetSurface::Other,
                Some(1),
            )),
        (
            primitives::phrase(&["cards", "exiled", "with", "this"]),
            opt(primitives::any_phrase(&[
                &["creature"],
                &["artifact"],
                &["enchantment"],
                &["permanent"],
                &["card"],
                &["land"],
                &["saga"],
            ])),
        )
            .value((
                TaggedPermissionReference::SourceExiled,
                false,
                TaggedPermissionTargetSurface::Other,
                None,
            )),
        // "you may cast spells from among cards exiled with this Saga" (King
        // Narfi's Betrayal): the source-linked exile pool; "cast spells"
        // excludes lands.
        alt((primitives::phrase(&[
            "spells", "from", "among", "cards", "exiled", "with", "this", "saga",
        ])
        .value((
            TaggedPermissionReference::SourceExiled,
            false,
            TaggedPermissionTargetSurface::CardsExiledWithThisSaga,
            None,
        )),
        (
            primitives::phrase(&["spells", "from", "among", "cards", "exiled", "with", "this"]),
            opt(primitives::any_phrase(&[
                &["creature"],
                &["artifact"],
                &["enchantment"],
                &["permanent"],
                &["card"],
            ])),
        )
            .value((
                TaggedPermissionReference::SourceExiled,
                false,
                TaggedPermissionTargetSurface::Other,
                None,
            )))),
        alt((
            alt((primitives::kw("it").value((
                TaggedPermissionReference::LastTagged,
                false,
                TaggedPermissionTargetSurface::It,
                None,
            )),
            primitives::any_phrase(&[
                &["that", "card"],
                &["the", "discarded", "card"],
                &["that", "discarded", "card"],
            ])
            .value((
                TaggedPermissionReference::LastTagged,
                false,
                TaggedPermissionTargetSurface::ThatCard,
                None,
            )))),
            primitives::phrase(&["that", "spell"]).value((
                TaggedPermissionReference::LastTagged,
                false,
                TaggedPermissionTargetSurface::ThatSpell,
                None,
            )),
            primitives::kw("them").value((
                TaggedPermissionReference::LastTagged,
                false,
                TaggedPermissionTargetSurface::Them,
                None,
            )),
            // "You may play cards exiled this way until the end of your next
            // turn." (Escape to the Wilds) names the same exiled set.
            primitives::phrase(&["those", "cards"]).value((
                TaggedPermissionReference::LastTagged,
                false,
                TaggedPermissionTargetSurface::ThoseCards,
                None,
            )),
            primitives::phrase(&["cards", "exiled", "this", "way"]).value((
                TaggedPermissionReference::LastTagged,
                false,
                TaggedPermissionTargetSurface::CardsExiledThisWay,
                None,
            )),
            primitives::phrase(&["spells", "from", "among", "those", "exiled", "cards"]).value((
                TaggedPermissionReference::LastTagged,
                false,
                TaggedPermissionTargetSurface::SpellsFromAmongThoseExiledCards,
                None,
            )),
            primitives::phrase(&["spells", "from", "among", "those", "cards"]).value((
                TaggedPermissionReference::LastTagged,
                false,
                TaggedPermissionTargetSurface::SpellsFromAmongThoseCards,
                None,
            )),
            primitives::any_phrase(&[
                &["one", "of", "those", "cards"],
                &["one", "of", "those", "card"],
                // "You may cast one of those two cards" (Invasion of Alara):
                // the counted collection an exile-until loop just tagged.
                &["one", "of", "those", "two", "cards"],
                &["one", "of", "them"],
                // "you may play one of the exiled cards" (Kotose, the Silent
                // Spider): the collection just exiled.
                &["one", "of", "the", "exiled", "cards"],
            ])
            .value((
                TaggedPermissionReference::LastTagged,
                false,
                TaggedPermissionTargetSurface::Other,
                Some(1),
            )),
            alt((
                // "You may play up to two of those cards until the end of your
                // next turn." (March of Reckless Joy): the collection keeps a
                // shared use budget; no card is selected when the grant is made.
                (
                    primitives::phrase(&["up", "to"]),
                    primitives::number_token,
                    primitives::kw("of"),
                    alt((
                        primitives::phrase(&["those", "cards"]).void(),
                        primitives::kw("them").void(),
                    )),
                )
                    .map(|(_, count, _, ())| {
                        (
                            TaggedPermissionReference::LastTagged,
                            false,
                            TaggedPermissionTargetSurface::Other,
                            Some(count),
                        )
                    }),
                primitives::any_phrase(&[
                    &["spells", "from", "among", "them"],
                    &["them"],
                    &["the", "exiled", "cards"],
                    &["exiled", "cards"],
                    &["those", "spells"],
                    &["that", "exiled", "card"],
                    // "until they exile a nonland card. ... you may cast the
                    // exiled nonland card" (Black Widow, Super Spy): the
                    // card that stopped the exile loop, not the source pool.
                    &["the", "exiled", "nonland", "card"],
                    &["the", "card"],
                    &["the", "cards"],
                ])
                .value((
                    TaggedPermissionReference::LastTagged,
                    false,
                    TaggedPermissionTargetSurface::Other,
                    None,
                )),
            )),
        )),
        alt((
            primitives::phrase(&["the", "exiled", "card"]).value((
                TaggedPermissionReference::SourceExiled,
                false,
                TaggedPermissionTargetSurface::Other,
                None,
            )),
            primitives::any_phrase(&[&["that", "revealed", "card"], &["the", "revealed", "card"]])
                .value((
                    TaggedPermissionReference::LastRevealed,
                    false,
                    TaggedPermissionTargetSurface::Other,
                    None,
                )),
            // "You may play the chosen cards for as long as they remain
            // exiled." (Ensign Pavel Chekov): the cards the preceding choice
            // selected.
            primitives::phrase(&["the", "chosen", "cards"]).value((
                TaggedPermissionReference::LastTagged,
                false,
                TaggedPermissionTargetSurface::TheChosenCards,
                None,
            )),
            primitives::any_phrase(&[&["the", "copy"], &["that", "copy"], &["a", "copy"]]).value((
                TaggedPermissionReference::LastTagged,
                true,
                TaggedPermissionTargetSurface::Other,
                None,
            )),
        )),
    ))
    .parse_next(input)
}

fn parse_tagged_permission_target_surface_lexed<'a>(
    input: &mut LexStream<'a>,
) -> WResult<TaggedPermissionTargetSurface> {
    alt((
        (primitives::phrase(&["this", "card"]), primitives::sentence_end())
            .value(TaggedPermissionTargetSurface::ThisCard),
        (primitives::kw("it"), primitives::sentence_end()).value(TaggedPermissionTargetSurface::It),
        (
            primitives::phrase(&["that", "card"]),
            primitives::sentence_end(),
        )
            .value(TaggedPermissionTargetSurface::ThatCard),
        (
            primitives::phrase(&["that", "spell"]),
            primitives::sentence_end(),
        )
            .value(TaggedPermissionTargetSurface::ThatSpell),
        (
            primitives::phrase(&["those", "cards"]),
            primitives::sentence_end(),
        )
            .value(TaggedPermissionTargetSurface::ThoseCards),
        (
            primitives::phrase(&["spells", "from", "among", "those", "exiled", "cards"]),
            primitives::sentence_end(),
        )
            .value(TaggedPermissionTargetSurface::SpellsFromAmongThoseExiledCards),
        (
            primitives::phrase(&["spells", "from", "among", "those", "cards"]),
            primitives::sentence_end(),
        )
            .value(TaggedPermissionTargetSurface::SpellsFromAmongThoseCards),
        (
            repeat_till::<_, _, (), _, _, _, _>(
                0..,
                any.void(),
                peek(primitives::phrase(&[
                    "from", "among", "cards", "exiled", "with",
                ])),
            ),
            primitives::phrase(&["from", "among", "cards", "exiled", "with"]),
            repeat_till::<_, _, (), _, _, _, _>(1.., any.void(), peek(primitives::sentence_end())),
            primitives::sentence_end(),
        )
            .value(TaggedPermissionTargetSurface::SpellFromAmongSourceExiledCards),
    ))
    .parse_next(input)
}

fn parse_until_source_exiles_another_permission_lexed<'a>(
    input: &mut LexStream<'a>,
) -> WResult<UntilSourceExilesAnotherPermissionFact<'a>> {
    let (actor, verb) = parse_permission_lead_lexed.parse_next(input)?;
    let (reference, as_copy, target_surface, _max_plays) =
        parse_tagged_permission_target_lexed.parse_next(input)?;
    if as_copy {
        return Err(primitives::backtrack_err(
            "until-source-exiles-another permission",
            "a tagged card rather than a copy",
        ));
    }
    primitives::phrase(&["until", "you", "exile", "another", "card", "with"]).parse_next(input)?;
    let source_reference_tokens = sentence_body_tokens(input)?;
    primitives::sentence_end().parse_next(input)?;
    Ok(UntilSourceExilesAnotherPermissionFact {
        actor,
        verb,
        reference,
        target_surface,
        source_reference_tokens,
    })
}

fn parse_permission_lifetime_lexed<'a>(
    input: &mut LexStream<'a>,
) -> WResult<PermissionLifetimeFact> {
    alt((
        parse_for_as_long_as_exiled_lexed.value(PermissionLifetimeFact::ForAsLongAsExiled),
        primitives::phrase(&[
            "for", "as", "long", "as", "you", "control", "this", "creature",
        ])
        .value(PermissionLifetimeFact::ForAsLongAsYouControlSource),
    ))
    .parse_next(input)
}

fn parse_for_as_long_as_exiled_lexed<'a>(input: &mut LexStream<'a>) -> WResult<()> {
    primitives::any_phrase(&[
        &["for", "as", "long", "as", "it", "remains", "exiled"],
        &[
            "for", "as", "long", "as", "that", "card", "remains", "exiled",
        ],
        &[
            "for", "as", "long", "as", "those", "cards", "remain", "exiled",
        ],
        &["for", "as", "long", "as", "they", "remain", "exiled"],
    ])
    .void()
    .parse_next(input)
}

fn parse_allow_any_color_for_cast_suffix_lexed<'a>(
    input: &mut LexStream<'a>,
) -> WResult<AllowAnyColorForCastSuffixFact<'a>> {
    let body_tokens = repeat_till::<_, _, (), _, _, _, _>(
        0..,
        any.void(),
        peek(parse_allow_any_color_for_cast_lexed),
    )
    .map(|((), _reference)| ())
    .take()
    .parse_next(input)?;
    let (mana_spend_mode, reference) = parse_allow_any_color_for_cast_lexed.parse_next(input)?;
    primitives::sentence_end().parse_next(input)?;
    Ok(AllowAnyColorForCastSuffixFact {
        body_tokens,
        mana_spend_mode,
        reference,
    })
}

fn parse_allow_any_color_for_cast_lexed<'a>(
    input: &mut LexStream<'a>,
) -> WResult<(
    ironsmith_core::value_model::ManaSpendMode,
    ManaSpendCastReference,
)> {
    let mode = alt((
        primitives::phrase(&[
            "and", "mana", "of", "any", "type", "can", "be", "spent", "to", "cast",
        ])
        .value(ironsmith_core::value_model::ManaSpendMode::AnyType),
        (
            primitives::kw("and"),
            alt((primitives::kw("you"), primitives::kw("they"))),
            primitives::phrase(&["may", "spend", "mana", "as", "though", "it", "were", "mana", "of", "any", "type", "to", "cast"]),
        ).value(ironsmith_core::value_model::ManaSpendMode::AnyType),
        // "and you/they may spend [colorless] mana as though it were mana of
        // any color to cast": "they" names the permitted player; with
        // "colorless" only colorless mana converts (CR 609.4b).
        (
            primitives::kw("and"),
            alt((primitives::kw("you"), primitives::kw("they"))),
            primitives::phrase(&["may", "spend"]),
            opt(primitives::kw("colorless")),
            primitives::phrase(&[
                "mana", "as", "though", "it", "were", "mana", "of", "any", "color", "to", "cast",
            ]),
        )
            .map(|(_, _, (), colorless, ())| {
                if colorless.is_some() {
                    ironsmith_core::value_model::ManaSpendMode::ColorlessAsAnyColor
                } else {
                    ironsmith_core::value_model::ManaSpendMode::AnyColor
                }
            }),
    ))
    .parse_next(input)?;
    let reference = alt((
        primitives::kw("it").value(ManaSpendCastReference::It),
        primitives::phrase(&["that", "spell"]).value(ManaSpendCastReference::ThatSpell),
        primitives::kw("them").value(ManaSpendCastReference::Them),
        primitives::phrase(&["those", "spells"]).value(ManaSpendCastReference::ThoseSpells),
    ))
    .parse_next(input)?;
    Ok((mode, reference))
}

fn parse_without_paying_mana_cost_lexed<'a>(input: &mut LexStream<'a>) -> WResult<()> {
    primitives::phrase(&["without", "paying"]).parse_next(input)?;
    alt((
        primitives::phrase(&["its", "mana", "cost"]),
        primitives::phrase(&["their", "mana", "cost"]),
        primitives::phrase(&["their", "mana", "costs"]),
        primitives::phrase(&["that", "card", "mana", "cost"]),
        primitives::phrase(&["that", "cards", "mana", "cost"]),
    ))
    .void()
    .parse_next(input)
}

fn parse_permission_tail_lexed<'a>(
    input: &mut LexStream<'a>,
    default_lifetime: PermissionLifetimeFact,
) -> WResult<(PermissionLifetimeFact, bool)> {
    alt((
        (
            parse_permission_turn_duration_lexed,
            opt(parse_without_paying_mana_cost_lexed),
            primitives::sentence_end(),
        )
            .map(|(duration, free, ())| (duration, free.is_some())),
        (
            parse_without_paying_mana_cost_lexed,
            parse_permission_turn_duration_lexed,
            primitives::sentence_end(),
        )
            .map(|(_, duration, ())| (duration, true)),
        (parse_permission_lifetime_lexed, primitives::sentence_end())
            .map(|(lifetime, ())| (lifetime, false)),
        // "You may play them without paying their mana costs for as long as
        // they remain exiled." (Extract Power): the free price and the exile
        // lifetime in either order.
        (
            parse_without_paying_mana_cost_lexed,
            parse_permission_lifetime_lexed,
            primitives::sentence_end(),
        )
            .map(|((), lifetime, ())| (lifetime, true)),
        (
            parse_permission_lifetime_lexed,
            opt(primitives::comma()),
            parse_without_paying_mana_cost_lexed,
            primitives::sentence_end(),
        )
            .map(|(lifetime, _, (), ())| (lifetime, true)),
        (
            parse_without_paying_mana_cost_lexed,
            primitives::sentence_end(),
        )
            .value((default_lifetime, true)),
        eof.value((default_lifetime, false)),
    ))
    .parse_next(input)
}

fn parse_permission_turn_duration_lexed<'a>(
    input: &mut LexStream<'a>,
) -> WResult<PermissionLifetimeFact> {
    alt((
        primitives::any_phrase(&[
            &["until", "your", "next", "end", "step"],
            &["until", "the", "beginning", "of", "your", "next", "end", "step"],
        ]).value(PermissionLifetimeFact::UntilYourNextEndStep),
        primitives::any_phrase(&[
            &["until", "their", "next", "end", "step"],
            &["until", "the", "beginning", "of", "their", "next", "end", "step"],
        ]).value(PermissionLifetimeFact::UntilPlayerNextEndStep),
        primitives::any_phrase(&[
            &["until", "their", "next", "turn"],
            &["until", "the", "beginning", "of", "their", "next", "turn"],
            &["until", "the", "beginning", "of", "their", "next", "upkeep"],
        ]).value(PermissionLifetimeFact::UntilPlayerNextTurnStart),
        alt((
            primitives::phrase(&["during", "your", "next", "turn"])
                .value(PermissionLifetimeFact::DuringYourNextTurn),
            primitives::phrase(&["during", "their", "next", "turn"])
                .value(PermissionLifetimeFact::DuringPlayerNextTurn),
        )),
        primitives::phrase(&["until", "end", "of", "combat", "on", "your", "next", "turn"])
            .value(PermissionLifetimeFact::UntilEndOfCombatOnYourNextTurn),
        primitives::phrase(&["until", "end", "of", "combat", "on", "their", "next", "turn"])
            .value(PermissionLifetimeFact::UntilEndOfCombatOnPlayerNextTurn),
        // "Until the beginning of your next upkeep, you may play that card."
        // (Elkin Bottle): no player receives priority during the untap step
        // (CR 502.4), so a play permission ending as your next upkeep begins
        // ends exactly as one ending as your next turn begins.
        primitives::phrase(&["until", "the", "beginning", "of", "your", "next", "upkeep"])
            .value(PermissionLifetimeFact::UntilYourNextTurn),
        // Preserve the holder-relative possessive separately from "your".
        primitives::any_phrase(&[
            &["until", "the", "end", "of", "their", "next", "turn"],
            &["until", "end", "of", "their", "next", "turn"],
        ])
        .value(PermissionLifetimeFact::UntilPlayerNextTurnEnd),
        leaf::parse_leaf_turn_duration_phrase_lexed.map(lifetime_from_turn_duration),
    ))
    .parse_next(input)
}

fn parse_conditional_tagged_free_cast_tail_lexed<'a>(
    input: &mut LexStream<'a>,
) -> WResult<ConditionalTaggedFreeCastTailFact<'a>> {
    let lifetime = alt((
        (
            primitives::phrase(&["this", "turn"]),
            parse_without_paying_mana_cost_lexed,
        )
            .value(PermissionLifetimeFact::ThisTurn),
        parse_without_paying_mana_cost_lexed.value(PermissionLifetimeFact::Immediate),
    ))
    .parse_next(input)?;
    let condition_tokens = sentence_body_tokens(input)?;
    primitives::sentence_end().parse_next(input)?;
    Ok(ConditionalTaggedFreeCastTailFact {
        lifetime,
        condition_tokens,
    })
}

fn parse_tagged_mana_value_condition_intro_lexed<'a>(input: &mut LexStream<'a>) -> WResult<()> {
    primitives::any_phrase(&[
        &["if", "it's", "a", "spell", "with", "mana", "value"],
        &[
            "if", "it's", "an", "instant", "spell", "with", "mana", "value",
        ],
        &["if", "its", "a", "spell", "with", "mana", "value"],
        &[
            "if", "its", "an", "instant", "spell", "with", "mana", "value",
        ],
        &["if", "it", "is", "a", "spell", "with", "mana", "value"],
        &[
            "if", "it", "is", "an", "instant", "spell", "with", "mana", "value",
        ],
        &["if", "the", "spell's", "mana", "value"],
        &["if", "the", "spells", "mana", "value"],
        &["if", "that", "spell's", "mana", "value"],
        &["if", "that", "spells", "mana", "value"],
        &["if", "its", "mana", "value"],
    ])
    .void()
    .parse_next(input)
}

fn parse_additional_land_play_lexed<'a>(
    input: &mut LexStream<'a>,
) -> WResult<AdditionalLandPlayFact<'a>> {
    primitives::kw("play").parse_next(input)?;
    // This is a permission ceiling, not a resolution-time numeric choice.
    // Leave only the value itself for the complete typed count parser.
    let up_to = opt(primitives::phrase(&["up", "to"]))
        .parse_next(input)?
        .is_some();
    let count_tokens = repeat_till::<_, _, (), _, _, _, _>(
        1..,
        any.void(),
        peek(primitives::any_phrase(&[
            &["additional", "land", "this", "turn"],
            &["additional", "lands", "this", "turn"],
        ])),
    )
    .map(|((), _)| ())
    .take()
    .parse_next(input)?;
    primitives::any_phrase(&[
        &["additional", "land", "this", "turn"],
        &["additional", "lands", "this", "turn"],
    ])
    .parse_next(input)?;
    primitives::sentence_end().parse_next(input)?;
    let (count, used) = values::parse_value_prefix_lexed(count_tokens)
        .ok_or_else(|| primitives::backtrack_err("additional land count", "typed count value"))?;
    if used != count_tokens.len() {
        return Err(primitives::backtrack_err(
            "additional land count",
            "complete typed count value",
        ));
    }
    Ok(AdditionalLandPlayFact {
        count,
        count_tokens,
        up_to,
    })
}

fn parse_unsupported_permission_lexed<'a>(
    input: &mut LexStream<'a>,
) -> WResult<UnsupportedPermissionFact> {
    alt((
        (
            primitives::phrase(&[
                "play", "any", "number", "of", "lands", "on", "each", "of", "your", "turns",
            ]),
            primitives::sentence_end(),
        )
            .value(UnsupportedPermissionFact::AdditionalLandEachTurn),
        parse_for_as_long_as_play_cast_lexed.value(UnsupportedPermissionFact::ForAsLongAsPlayCast),
    ))
    .parse_next(input)
}

#[cfg(test)]
#[path = "tagged_surface_inline_tests.rs"]
mod tests;

#[path = "tagged_surface/object_action.rs"]
mod object_action_programs;
use object_action_programs::sentence_body_tokens;
#[path = "tagged_surface/resource.rs"]
mod resource_programs;
use resource_programs::lifetime_from_turn_duration;
#[path = "tagged_surface/library.rs"]
mod library_programs;
use library_programs::{
    parse_for_as_long_as_look_at_tagged_lexed, parse_revealed_top_library_permission_lexed,
};
#[path = "tagged_surface/permission.rs"]
mod permission_programs;
use permission_programs::parse_for_as_long_as_play_cast_lexed;

#[cfg(test)]
mod current_iteration_cast_reference_tests {
    use super::*;
    #[test]
    fn copy_cast_reference_keeps_the_explicit_iteration_operand() {
        for text in ["a copy of the iterated card without paying its mana cost","a copy of the iterated object without paying its mana cost"] {
            let tokens=crate::lexer::lex_line(text,0).unwrap();
            let target=parse_tagged_permission_target_tokens(&tokens).unwrap();
            assert_eq!(target.reference,TaggedPermissionReference::CurrentIteratedObject);assert!(target.as_copy);
        }
    }
}
