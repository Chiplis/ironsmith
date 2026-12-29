use crate::tag::TagKeyWalk;

use crate::cost_model::OptionalCostRef;
use crate::{
    ActivationTiming, AnthemCountExpression, Comparison, CounterType, EffectId, EventValueSpec,
    ManaSymbol, ObjectFilter, PlayerFilter, PlayerId, StableId, StaticAbilityId, Subtype, TagKey,
    ValueComparisonOperator, Zone,
};

use crate::{
    ChooseSpec, ChooseSpecSurfaceHint, Color, ColorSet, SacrificedObjectKind,
    SourceReferenceSurface, SubtypeFamily,
};

/// A numeric ability parameter sampled by a copy-creation exception. Fixed
/// parameters retain their historical numeric wire representation. An unresolved
/// recipe is never permission to read the host's later characteristics.
#[cfg_attr(feature="serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, TagKeyWalk)]
pub enum CreationNumericProperty { ManaValue }
#[cfg_attr(feature="serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature="serde", serde(untagged))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, TagKeyWalk)]
pub enum FrozenNumericParameter { Fixed(u32), Creation(CreationNumericProperty) }
impl FrozenNumericParameter {
    pub fn fixed(self) -> Option<u32> { match self { Self::Fixed(value)=>Some(value), Self::Creation(_)=>None } }
    pub fn bind_copy_creation(self, mana_value:u32)->Self { match self {
        Self::Creation(CreationNumericProperty::ManaValue)=>Self::Fixed(mana_value), value=>value,
    } }
}
impl std::fmt::Display for FrozenNumericParameter {
 fn fmt(&self,f:&mut std::fmt::Formatter<'_>)->std::fmt::Result { match self {
  Self::Fixed(value)=>write!(f,"{value}"), Self::Creation(CreationNumericProperty::ManaValue)=>write!(f,"the mana value of {} as it was created", crate::filter_model::this_perm()),
 } }
}

/// A characteristic whose distinct values a history-backed aggregate counts
/// ("colors among spells you've cast this turn", "mana values among
/// permanents you've sacrificed this turn"). Card types keep their dedicated
/// variants.
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, TagKeyWalk)]
pub enum DistinctCharacteristic {
    /// CR 105.2: each color counts once.
    Colors,
    /// Distinct mana values (CR 202.3).
    ManaValues,
    /// Distinct powers; objects with no power don't contribute.
    Powers,
    /// CR 110.4: artifact, battle, creature, enchantment, land, planeswalker.
    PermanentTypes,
    /// CR 205.3i: Plains, Island, Swamp, Mountain, Forest.
    BasicLandTypes,
    /// Subtypes of one family (CR 205.3), or of any family when `None`.
    Subtypes(Option<SubtypeFamily>),
}

impl DistinctCharacteristic {
    /// The singular noun phrase a "for each <phrase> among ..." uses.
    pub fn singular_phrase(self) -> String {
        match self {
            Self::Colors => "color".to_string(),
            Self::ManaValues => "mana value".to_string(),
            Self::Powers => "power".to_string(),
            Self::PermanentTypes => "permanent type".to_string(),
            Self::BasicLandTypes => "basic land type".to_string(),
            Self::Subtypes(Some(family)) => family.type_phrase().to_string(),
            Self::Subtypes(None) => "subtype".to_string(),
        }
    }

    /// The plural noun phrase ("colors", "land types").
    pub fn plural_phrase(self) -> String {
        match self {
            Self::Colors => "colors".to_string(),
            Self::ManaValues => "different mana values".to_string(),
            Self::Powers => "different powers".to_string(),
            Self::PermanentTypes => "permanent types".to_string(),
            Self::BasicLandTypes => "basic land types".to_string(),
            Self::Subtypes(Some(family)) => format!("{}s", family.type_phrase()),
            Self::Subtypes(None) => "subtypes".to_string(),
        }
    }
}

/// Selects the object whose attachments are counted by an attachment
/// relationship condition.
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq)]
#[expect(
    clippy::large_enum_variant,
    reason = "attachment conditions preserve typed object filters inline"
)]
#[derive(TagKeyWalk, Hash)]
pub enum AttachmentConditionHost {
    /// Count attachments on the ability's source object.
    Source,
    /// Count attachments on the permanent the Aura or Equipment source is
    /// attached to.
    SourceAttachedObject,
    /// Count attachments on each matching battlefield object, succeeding when
    /// at least one host satisfies the comparison.
    Matching(ObjectFilter),
}

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, TagKeyWalk)]
pub enum EffectMetricSource {
    Outcome,
    ChosenObjects,
    AffectedObjects,
}

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, TagKeyWalk)]
pub enum EffectMetric {
    Count,
    ChosenCount,
    AffectedCount,
    LifeLost,
    LifeGained,
    DamageDealt,
    /// Total damage in excess of lethal damage dealt by the referenced
    /// effect. This is recorded as an execution fact because DamageEvent
    /// intentionally carries the applied amount, not the lethal threshold.
    ExcessDamage,
    DamagePrevented,
    FirstPower,
    FirstToughness,
    FirstManaValue,
    TotalPower,
    TotalToughness,
    TotalManaValue,
    GreatestPower,
    GreatestToughness,
    GreatestManaValue,
    ColorsAmong,
    CardTypesAmong,
    GreatestPlayerCount,
    IteratedPlayerCount,
    PlayersWithPositiveCount,
    OtherNumber,
    /// Distinct A/E/I/O/U/Y letters in the name sticker applied by this effect.
    NameStickerUniqueVowels,
    /// The original damage instruction's completed damage, limited by its
    /// original recipient's pre-damage life/loyalty or current creature
    /// toughness. Auxiliary replacement programs are separate instructions.
    DamageDealtCappedByRecipient,
    CoinFlipsWon,
    CoinFlipsLost,
    CoinHeads,
    CoinTails,
    /// Number of retained authored flips, excluding ignored replacement coins.
    CoinFlipsTotal,
    /// Counters the producer actually put (its added counter markers),
    /// restricted to a prior-metric query's counter kind and to recipients
    /// matching its object filter ("for each -1/-1 counter you put on a
    /// creature this way"). Appended to preserve serialized ordinals.
    CountersPut,
    /// Number of different results among the producer's retained die rolls
    /// ("Roll three six-sided dice. For each different result, ...",
    /// Circuits Act). Appended to preserve serialized ordinals.
    DistinctDieResults,
    /// Number of retained numeric die results that are even. Appended.
    EvenDieResults,
    /// Number of retained numeric die results equal to a given face. Appended.
    DieResultsEqual(u32),
    /// Number of retained numeric die results that are odd. Appended.
    OddDieResults,
}

/// The authored action that produced a prior-effect metric query.
///
/// This is presentation metadata for phrases such as "creatures destroyed
/// this way". Runtime identity comes from the exact producer [`EffectId`], not
/// from guessing an action from a generated tag name.
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, TagKeyWalk)]
pub enum PriorEffectAction {
    Cast,
    Chosen,
    Connived,
    Countered,
    CountersPut,
    DealtDamage,
    Destroyed,
    /// A creature actually moved from the battlefield to a graveyard.
    Died,
    Discarded,
    Drawn,
    Exiled,
    Goaded,
    Milled,
    PhasedOut,
    Prevented,
    PutOntoBattlefield,
    PutIntoGraveyard,
    Removed,
    Returned,
    Revealed,
    Sacrificed,
    Searched,
    Shuffled,
    Tapped,
    /// A numeric decision, distinct from selecting objects or colors.
    ChosenNumber,
    /// A completed local die instruction, distinct from an ambient roll event.
    Rolled,
    /// An original zone move that actually arrived in a hand, not a draw or reveal.
    PutIntoHand,
    /// A retained local coin batch, distinct from ambient win/loss triggers.
    Flipped,
    /// The original removals belonging to a move of this counter kind.
    CountersMoved(crate::counter::CounterType),
    /// Stack objects actually created by a copy instruction.
    Copied,
    /// A completed investigate action, independently of how many Clues it created.
    Investigated,
    /// Unspent mana actually lost by a lose-all-unspent-mana instruction
    /// ("the amount of mana that player lost this way", Pygmy Hippo).
    /// Converted mana (CR 106.4) was not lost. Appended.
    ManaLost,
    /// Exact objects actually affected by the referenced completed instruction.
    Affected,
}

impl PriorEffectAction {
    /// The bare verb an instruction performing this action is authored with
    /// ("destroy", "exile", "put counters on").
    pub fn base_verb(self) -> &'static str {
        match self {
            Self::Cast => "cast",
            Self::Chosen => "choose",
            Self::ChosenNumber => "choose",
            Self::Flipped => "flipped",
            Self::Rolled => "roll",
            Self::Connived => "connive",
            Self::Countered => "counter",
            Self::CountersPut => "put counters on",
            Self::CountersMoved(_) => "move counters",
            Self::DealtDamage => "deal damage to",
            Self::Died => "die",
            Self::Destroyed => "destroy",
            Self::Discarded => "discard",
            Self::Copied => "copy",
            Self::Investigated => "investigate",
            Self::Drawn => "draw",
            Self::Exiled => "exile",
            Self::Goaded => "goad",
            Self::Milled => "mill",
            Self::PhasedOut => "phase out",
            Self::Prevented => "prevent",
            Self::PutOntoBattlefield => "put onto the battlefield",
            Self::PutIntoGraveyard => "put into a graveyard",
            Self::PutIntoHand => "put into a hand",
            Self::Removed => "remove",
            Self::Returned => "return",
            Self::Revealed => "reveal",
            Self::Sacrificed => "sacrifice",
            Self::Searched => "search for",
            Self::Shuffled => "shuffle",
            Self::Tapped => "tap",
            Self::ManaLost => "lose",
            Self::Affected => "affect",
        }
    }
}

/// A metric over the last-known-information memory emitted by one exact
/// producer effect.
///
/// `filter` is evaluated against captured object memory rather than live game
/// objects. `player` optionally selects a per-player memory partition before
/// the filter and aggregate are applied.
/// Exact local color decision used to filter a separate producer's result set.
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, TagKeyWalk, Hash)]
pub enum ColorChoiceReference { Pending, Effect(EffectId) }

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, TagKeyWalk, Hash)]
pub struct PriorEffectMetricQuery {
    pub source: EffectMetricSource,
    pub metric: EffectMetric,
    pub filter: Option<ObjectFilter>,
    pub player: Option<PlayerFilter>,
    pub action: Option<PriorEffectAction>,
    /// Authored counter kind for counter-action result surfaces. Runtime
    /// identity still comes from `effect_id`; this preserves wording such as
    /// "stun counters removed this way".
    pub counter_type: Option<CounterType>,
    /// Read the producer's original arrivals in this actual destination,
    /// rather than its selected set, source LKI, or replacement-added moves.
    #[cfg_attr(feature = "serde", serde(default, skip_serializing_if = "Option::is_none"))]
    pub original_destination: Option<crate::zone::Zone>,
    /// Read source snapshots of original moves that reached their authored
    /// destination (or `original_destination` when supplied), including tokens.
    #[cfg_attr(feature = "serde", serde(default))]
    pub use_origin_memory: bool,
    #[cfg_attr(feature = "serde", serde(default, skip_serializing_if = "Option::is_none"))]
    pub color_choice: Option<ColorChoiceReference>,
}

impl PriorEffectMetricQuery {
    pub fn new(source: EffectMetricSource, metric: EffectMetric) -> Self {
        Self {
            source,
            metric,
            filter: None,
            player: None,
            action: None,
            original_destination: None,
            use_origin_memory: false,
            color_choice: None,
            counter_type: None,
        }
    }

    pub fn with_filter(mut self, filter: ObjectFilter) -> Self {
        self.filter = Some(filter);
        self
    }

    pub fn with_player(mut self, player: PlayerFilter) -> Self {
        self.player = Some(player);
        self
    }

    pub fn with_action(mut self, action: PriorEffectAction) -> Self {
        self.action = Some(action);
        self
    }

    pub fn with_counter_type(mut self, counter_type: Option<CounterType>) -> Self {
        self.counter_type = counter_type;
        self
    }
}

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, TagKeyWalk)]
pub enum ValueSurfaceHint {
    /// Preserve an unbounded choice with a minimum of one, such as
    /// "discard one or more land cards." Effects that support optional
    /// unbounded selection use this typed marker to distinguish it from
    /// "any number," whose minimum is zero.
    OneOrMoreChoice,
    WhereXIs,
    /// An explicit life-gain amount reference. Its executable value selects
    /// the triggering event or an earlier life-gain effect from context.
    LifeGainedAmount,
    EqualTo,
    /// Preserve an authored exact-equality comparison ("is exactly N") as
    /// distinct from the semantically equivalent "is equal to N" surface.
    /// The comparison operator remains the executable source of truth.
    ExactComparison,
    /// An authored indefinite counter requirement ("has a counter") means
    /// presence, rather than an exact quantity of one.
    IndefiniteCounterPresence,
    /// Preserve an authored maximum-selection phrase of the form
    /// "A or B, whichever is greater." The executable value is represented
    /// with ordinary arithmetic primitives (`A + B - min(A, B)`), while this
    /// marker retains the authored extremum surface.
    WhicheverIsGreater,
    /// Preserve an authored resolution-time sampling clause on a dynamic
    /// value, such as "where X is this creature's power as this ability
    /// resolves." The effect using the value remains responsible for
    /// actually freezing it at resolution.
    AsThisAbilityResolves,
    /// Preserve an authored activation-time sampling clause ("where X is the
    /// number of Bobbleheads you control as you activate this ability"). The
    /// value is used while the ability is being activated (target count or
    /// division, CR 601.2c/601.2d via 602.2b), so it is fixed then.
    AsYouActivateThisAbility,
    /// Preserve an authored numeric reference to "the result" of the prior
    /// effect. Unlike an ambient trigger event amount, this value must bind to
    /// the immediately exported effect result (for example, a die roll).
    PriorEffectResult,
    /// Preserve an authored demonstrative reference to a number chosen by a
    /// preceding "choose a number" instruction ("that number", "the number")
    /// as distinct from "the chosen number" (Void). Presentation only; the
    /// value still binds to the exact choosing effect.
    ThatChosenNumber,
    /// Preserve an authored relative clause on a spent-mana count ("for each
    /// mana from a Treasure that was spent to cast this spell", Spoils of the
    /// Hunt) as distinct from the reduced "mana from a Treasure spent to
    /// cast this spell". Presentation only.
    ThatWasSpent,
    /// Preserve an authored proper-name self reference on a value about the
    /// source ("for each time Spell Contortion was kicked") as distinct from
    /// "this spell". Presentation only; the value still reads the source.
    NamedSourceReference,
    /// Preserve an authored "you already control" controller clause on a
    /// counted set read while a permanent enters ("for each creature type
    /// among non-Borg creatures you already control", Jean-Luc; "for each
    /// Angel you already control", Giada). The entering object is not on the
    /// battlefield yet, so the word adds no predicate; presentation only.
    AlreadyControlled,
    /// Preserve the authored threshold idiom "had another land enter ... this
    /// turn". The underlying value remains the reusable count of lands that
    /// entered under the matching player's control, compared against two.
    AnotherLandEnteredThisTurn,
    /// Preserve the authored simple past "you drew N or more cards this
    /// turn" (Archmage Ascension) as distinct from the equally executable
    /// "you've drawn N or more cards this turn". Presentation only.
    SimplePastCardsDrawn,
    /// Preserve an authored possessive "that player's" reference on a value.
    /// Player identity remains encoded by the value's `PlayerFilter`; this is
    /// presentation provenance only, distinct from the ordinary "their"
    /// surface for the same resolved player.
    ThatPlayerPossessive,
    /// Preserve an authored object pronoun ("them") for the recipient of a
    /// damage instruction. The typed damage target still identifies the
    /// player; this only distinguishes that surface from "that player" when
    /// both lower to the same iterated-player target.
    DamageRecipientPronoun,
    /// Preserve an authored subject shared across a coordinated draw and
    /// life loss ("you draw a card and lose 1 life", Phyrexian Arena) as
    /// distinct from the restated "you draw a card and you lose 1 life".
    /// Presentation only; the losing player is the effect's own player.
    SharedCoordinatedSubject,
    /// Preserve an authored ability noun in an object-count predicate, such
    /// as "cards with a cycling ability". The filter's typed ability marker
    /// remains the source of the actual constraint.
    ExplicitAbilityNoun,
    /// Preserve counter wording where the target precedes the equality basis:
    /// "put a number of counters on it equal to ...". This is presentation
    /// metadata only; the numeric value remains unchanged.
    EqualToAfterTarget,
    /// Preserve an explicit "then" before a counter-placement follow-up.
    /// This is presentation metadata only; the numeric value is unchanged.
    CounterFollowupThen,
    /// Preserve a sentence boundary before a counter-placement follow-up.
    /// This is presentation metadata only; the numeric value is unchanged.
    CounterFollowupSeparateSentence,
    /// Preserve a sentence boundary after counter placement when the next
    /// authored sentence grants an ability to the countered object.
    /// This is presentation metadata only; the numeric value is unchanged.
    CounterGrantSeparateSentence,
    /// Marks a counter parsed from the same battlefield-entry clause as its
    /// zone move ("with a ... counter on it"). This lets lowering distinguish
    /// an entry modifier from a genuinely subsequent counter action even when
    /// an earlier action in the sentence is coordinated with "then".
    InlineBattlefieldEntryCounter,
    /// Preserve the authored word "additional" in a battlefield-entry
    /// counter clause. This is presentation metadata only; the numeric value
    /// is unchanged.
    AdditionalEntryCounter,
    /// The extremum comparison set is implicit in the selected object filter
    /// ("with the greatest power"), so rendering should not append an
    /// explicit "among ..." clause.
    ExtremumImplicitScope,
    /// Preserve an explicitly authored battlefield domain on an extremum's
    /// comparison set; an implicit battlefield default has the same semantics.
    ExtremumExplicitBattlefieldScope,
    /// Preserve an explicit full tie clause such as "or tied for the greatest
    /// power" after an extremum predicate.
    ExtremumTiedForCharacteristic,
    /// Preserve the shortened tie clause used after an explicit comparison
    /// set ("or tied for greatest").
    ExtremumTiedShort,
    /// Preserve an authored full or short card-name subject on a static
    /// enters-with-counters clause. The counter value remains unchanged.
    SourceNameSubject,
    /// Preserve the authored indefinite commander reference in history
    /// counts ("cast a commander from the command zone") as distinct from
    /// the equally executable "your commander" surface.
    IndefiniteCommanderReference,
    ForEach,
    /// Preserve a power/toughness modifier whose duration precedes its
    /// per-object scaling clause: "until end of turn for each ...".
    /// Runtime evaluation is unchanged; this records only authored order.
    DurationBeforeForEach,
    /// Preserve an explicit prefix comparison such as "less than or equal
    /// to <value>" instead of the semantically equivalent postfix surface
    /// "<value> or less". This is presentation metadata only.
    ExplicitComparison,
    /// Preserve a masculine source possessive on a dynamic characteristic
    /// value ("his power"). The underlying value still resolves against the
    /// source object.
    MasculineSourcePossessive,
    /// Preserve a feminine source possessive on a dynamic characteristic
    /// value ("her power"). The underlying value still resolves against the
    /// source object.
    FeminineSourcePossessive,
    /// Preserve an explicit Oracle reference to "the revealed card" after
    /// reference resolution has mapped it to the reusable revealed-object
    /// tag. This is presentation metadata only; the tagged object remains
    /// the source of the characteristic value.
    RevealedCardReference,
    /// Preserve an authored characteristic of the object affected by a
    /// preceding cost or effect, such as "the power of the creature tapped
    /// this way". The underlying characteristic value still uses the exact
    /// tagged object selected by the producer.
    CharacteristicOfObjectThisWay {
        card_type: crate::CardType,
        action: PriorEffectAction,
    },
    /// Preserve Oracle's "additional card(s)" wording on a draw count.
    /// This is presentation metadata only; resolving the value still yields
    /// the same number of cards.
    AdditionalCards,
    /// Preserve an authored "that many cards" reference after the numeric
    /// value has been bound to the preceding effect's outcome.
    ThatManyCards,
    /// Preserve the generic authored "that many" surface after semantic
    /// lowering has bound it to an explicit reusable value.
    ThatMany,
    /// Preserve an authored "as many cards as ... this way" reference after
    /// the numeric value has been bound to the preceding effect's outcome.
    AsManyCardsThisWay,
    CardsDrawnThisWay,
    CardsRevealedThisWay,
    /// Preserve the authored "put into your graveyard this way" surface for
    /// a prior mill outcome. The underlying action remains a typed mill so
    /// reference resolution still binds to the exact producing effect.
    CardsPutIntoYourGraveyardThisWay,
    CardsExiledThisWay,
    CardsDiscardedThisWay,
    /// Preserve the authored result surface "creatures that died this way"
    /// while the underlying query remains bound to the exact destroy effect
    /// that produced the captured object set.
    DiedThisWay,
    /// Preserve the blocker-count basis used by a becomes-blocked trigger.
    CreaturesBlockingIt,
    /// Preserve the Scry event's authored magnitude description.
    CardsLookedAtWhileScryingThisWay,
    /// Preserve the relative ordering clause on an ordered object iteration.
    CreaturesChosenBeforeIt,
    /// A dynamic object-choice count which chooses the complete matching set
    /// while preserving the chooser's explicit order.
    ChooseAllInOrder,
    /// Preserve "an additional" on a power/toughness modifier. This is
    /// presentation metadata only; the numeric modifier is unchanged.
    AdditionalPowerToughnessModifier,
    /// Preserve an explicit reference to damage dealt when the runtime value
    /// is supplied by the triggering event's generic numeric payload.
    DamageDealt,
    /// Preserve the authored count basis for a grouped combat-damage trigger:
    /// "the number of opponents dealt damage this way." The runtime value is
    /// still supplied by the trigger's generic numeric payload.
    OpponentsDealtDamageThisWay,
    AllCardsInHand,
    PermanentsSacrificedThisWay,
    /// Preserve a counter-removal result reference which intentionally omits
    /// "this way", as in "For each counter removed, ...".
    CountersRemoved,
    CountersRemovedThisWay,
    /// Preserve the aggregate wording of counts distributed across a set of
    /// objects ("counters among creatures") rather than an explicit
    /// per-object reference ("counters on that creature").
    CountersAmong,
    /// Preserve a last-known-information counter total from the object that
    /// caused the current trigger: "the number of counters it had on it."
    /// The underlying value remains a typed CountersOn(triggering) lookup.
    TriggeringObjectCountersItHad,
    EnergyPaidThisWay,
    /// Preserve Oracle's "Repeat this process once" surface while executing
    /// the typed repeated effect body exactly twice.
    RepeatThisProcessOnce,
    ManaValueOfPermanentExiledThisWay,
    Difference,
    /// A bare "the difference" that names the gap of the preceding value
    /// comparison ("if you have fewer than seven cards in hand, draw cards
    /// equal to the difference"). Presentation only; the absolute difference
    /// it carries is unchanged.
    ComparisonDifferenceReference,
    /// Preserve the authored subtraction connective "in excess of". The
    /// underlying value remains ordinary subtraction for runtime evaluation.
    InExcessOf,
    UpTo,
    BlightKeywordAction,
    SacrificedObject(SacrificedObjectKind),
    /// Append-only. "a card for each 1 damage dealt to them" (Anowon, the
    /// Ruin Thief): the triggering damage amount, authored per point.
    ForEachOneDamage,
    /// Append-only. "a number of cards ... equal to <value>" (Neriv): the
    /// count was authored with the "a number of" quantifier.
    ANumberOf,
    /// Append-only. "if you've done all four this turn" (Avatar Aang): each
    /// performed-this-turn threshold restates one action of the trigger's
    /// list named by the authored "all <N>" anaphor.
    AllListedActionsDone,
}

/// Payment action and authored reference in a mana-spent count.
/// Spell references use the spell's recorded payment; `ThisAbility` uses
/// only the resolving activation's payment, never the source's casting cost.
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, TagKeyWalk)]
pub enum ManaSpentCastReferenceSurface {
    It,
    #[default]
    ThisSpell,
    ThisCreature,
    ThisAbility,
}

impl ManaSpentCastReferenceSurface {
    pub const fn payment_verb(self) -> &'static str {
        match self {
            Self::ThisAbility => "activate",
            _ => "cast",
        }
    }

    pub const fn text(self) -> &'static str {
        match self {
            Self::It => "it",
            Self::ThisSpell => "this spell",
            Self::ThisCreature => "this creature",
            Self::ThisAbility => "this ability",
        }
    }
}

/// A count derived from immutable observations in the current turn's event
/// history.  These queries deliberately carry the same typed object/player
/// filters used by the rest of the engine: a creature which died, a spell
/// which left the stack, or a token which no longer exists must still be
/// counted from its event snapshot rather than from the current zone state.
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, TagKeyWalk, Hash)]
pub enum DeathHistoryControllerSurface {
    /// Oracle placed the controller after the event:
    /// "creatures that died under your control this turn."
    #[default]
    DiedUnderControl,
    /// Oracle placed the past controller before the event:
    /// "creatures you controlled that died this turn."
    ControlledThenDied,
}

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, TagKeyWalk, Hash)]
pub enum TurnHistoryCount {
    /// Objects matching the filter which moved from the battlefield to a
    /// graveyard this turn.
    Died {
        filter: ObjectFilter,
        /// Printed placement of an authored controller qualification. This
        /// does not change which event snapshots the filter matches.
        controller_surface: DeathHistoryControllerSurface,
    },
    /// Objects matching the filter which entered the battlefield this turn.
    EnteredBattlefield(ObjectFilter),
    /// Tokens created under the control of matching players this turn.
    TokensCreated(PlayerFilter),
    /// Permanents turned face up by the matching players this turn.
    TurnedFaceUp(PlayerFilter),
    /// Cards owned by matching players which were put into a graveyard this
    /// turn. An empty `from` list means "from anywhere".
    PutIntoGraveyard {
        owner: PlayerFilter,
        from: Vec<Zone>,
    },
    /// Objects matching the LKI filter which changed between the requested
    /// zones this turn. `None` on either side means any origin/destination.
    MovedZones {
        filter: ObjectFilter,
        from: Option<Zone>,
        to: Option<Zone>,
    },
    /// Permanents matching the filter sacrificed by matching players.
    Sacrificed {
        player: PlayerFilter,
        filter: ObjectFilter,
    },
    /// Distinct card types among the permanents matching the filter which
    /// matching players sacrificed this turn, read from each permanent's
    /// last-known information ("card type among permanents you've sacrificed
    /// this turn", Korvold, Gleeful Glutton).
    SacrificedCardTypes {
        player: PlayerFilter,
        filter: ObjectFilter,
    },
    /// Counters of the requested kind put on matching objects this turn.
    CountersPutOn {
        /// Restricts the player responsible for placing the counters.
        #[cfg_attr(feature = "serde", serde(default))]
        source_controller: Option<PlayerFilter>,
        counter_type: Option<CounterType>,
        filter: ObjectFilter,
    },
    /// Distinct creatures matching the filter a matching player attacked with
    /// this turn.
    CreaturesAttackedWith {
        player: PlayerFilter,
        filter: ObjectFilter,
        /// Only attacks declared in the current combat phase ("attacked this
        /// combat"), rather than this turn.
        #[cfg_attr(feature = "serde", serde(default))]
        this_combat: bool,
        /// Only creatures whose declared attack target was a matching player
        /// ("attacked you").
        #[cfg_attr(feature = "serde", serde(default))]
        attacked: Option<PlayerFilter>,
    },
    /// Distinct objects matching the filter that dealt combat damage to a
    /// matching player this turn while a matching player controlled them
    /// ("each creature you controlled that dealt combat damage to a player
    /// this turn", Excess). History-based: the source's damage-time snapshot
    /// is evaluated, so a creature that has since left still counts.
    CombatDamageSourcesToPlayers {
        player: PlayerFilter,
        recipients: PlayerFilter,
        filter: ObjectFilter,
    },
    /// Distinct opposing players attacked by matching players this turn.
    OpponentsAttacked(PlayerFilter),
    /// Distinct players attacked by the selected player since this combat began.
    PlayersAttackedThisCombat(PlayerFilter),
    /// Distinct matching players who discarded one or more cards this turn.
    PlayersDiscarded(PlayerFilter),
    /// Distinct matching players who were dealt damage this turn.
    PlayersDealtDamage(PlayerFilter),
    /// Distinct matching players dealt combat damage by a matching source this
    /// turn.
    PlayersDealtCombatDamageBy {
        players: PlayerFilter,
        sources: ObjectFilter,
    },
    /// Cards discarded or cycled by matching players this turn, de-duplicated
    /// by stable object identity so cycling a card is not counted twice.
    DiscardedOrCycled(PlayerFilter),
    /// Cards cycled by matching players this turn.
    Cycled(PlayerFilter),
    /// Cards drawn this turn, summed over every matching player ("for each
    /// card your opponents have drawn this turn", Heliod, the Warped
    /// Eclipse). The per-player maximum is `Value::MaxCardsDrawnThisTurn`.
    CardsDrawn(PlayerFilter),
    /// Matching players who lost life this turn.
    PlayersLostLife(PlayerFilter),
    /// Lands which were untapped under a matching player's control at the
    /// beginning of the current turn. This is a frozen turn-boundary value:
    /// tapping or changing control of a land later in the turn does not alter
    /// the count.
    UntappedLandsAtTurnStart(PlayerFilter),
    /// The number of times matching players descended this turn. Descend is
    /// evaluated from zone-change LKI because the permanent card may no longer
    /// be in the graveyard when this value resolves.
    Descended(PlayerFilter),
    /// Total damage dealt to this exact source incarnation this turn. A
    /// pending source snapshot supplies its old object ID after departure.
    DamageDealtToSource,
    /// Total combat and noncombat damage actually dealt by the resolving source this turn.
    DamageDealtBySource,
    /// Keyword actions of the listed kinds matching players performed this
    /// turn ("if you've scried or surveilled this turn").
    KeywordActionsPerformed {
        player: PlayerFilter,
        actions: Vec<crate::KeywordActionKind>,
    },
    /// Counters of the requested kind removed from objects matching the
    /// filter this turn, each object read as it was when the counter was
    /// removed ("an oil counter was removed from a permanent you controlled
    /// this turn").
    CountersRemovedFrom {
        counter_type: Option<CounterType>,
        filter: ObjectFilter,
    },
    /// Spells matching the filter cast by matching players this turn.  The
    /// origin switch supports Paradox-style "from anywhere other than your
    /// hand" counts without pretending origin is a current-zone property.
    SpellsCast {
        player: PlayerFilter,
        filter: ObjectFilter,
        from_zone: Option<Zone>,
        from_outside_hand: bool,
        exclude_source: bool,
        /// Only count casts which occurred before the spell-cast event that
        /// triggered the currently resolving ability. This is an event-order
        /// boundary, not `total - 1`: spells cast in response to the trigger
        /// must not be included.
        before_triggering_spell: bool,
    },
    /// Colors among matching permanents currently controlled by the player and
    /// spells that player cast this turn.
    ColorsAmongPermanentsAndSpellsCast(PlayerFilter),
    /// Completed library searches; optionally require the searcher to own
    /// the searched library. An unknown library owner cannot prove that scope.
    LibrarySearches {
        player: PlayerFilter,
        own_library_only: bool,
    },
    /// The greatest number of matching entries under any one matching
    /// player's control, using entry-time snapshots rather than current control.
    MaxEnteredBattlefieldByController {
        player: PlayerFilter,
        filter: ObjectFilter,
    },
    /// Successful destruction actions with matching victim LKI and frozen cause.
    DestroyedBy {
        filter: ObjectFilter,
        cause: crate::CauseFilter,
    },
    /// Exact spell incarnations cast this turn by `caster` and subsequently
    /// countered by a matching frozen cause. This does not count spell copies
    /// that were never cast or a different later incarnation of a card.
    CastSpellsCounteredBy {
        caster: PlayerFilter,
        filter: ObjectFilter,
        cause: crate::CauseFilter,
    },
    /// Lands played this turn by matching players (CR 305.2), summed. A land
    /// played this way counts once whatever permission allowed the play.
    /// Appended to preserve existing serialized enum ordinals.
    LandsPlayed(PlayerFilter),
    /// Permanents dealt excess damage this turn (CR 120.10) whose damage-time
    /// last-known information matches the filter, one per damage event.
    /// Appended to preserve existing serialized enum ordinals.
    DealtExcessDamage(ObjectFilter),
    /// Counters of the requested kind removed from matching players this
    /// turn, summed — paid or lost alike ("for each {E} you've paid or lost
    /// this turn", Blaster Hulk). Appended to preserve serialized ordinals.
    PlayerCountersRemoved {
        player: PlayerFilter,
        counter_type: Option<CounterType>,
    },
    /// Tokens matching the filter created this turn by matching players
    /// ("the number of Treasure tokens you created this turn", Vazi), read
    /// from creation events rather than battlefield entries, so a token
    /// created under another player's control still counts for its creator.
    /// Appended to preserve serialized ordinals.
    TokensCreatedMatching {
        player: PlayerFilter,
        filter: ObjectFilter,
    },
    /// Total last-known power of the objects matching the filter which died
    /// this turn ("the total power of Daleks that died this turn", Genesis of
    /// the Daleks). Appended to preserve serialized ordinals.
    DiedTotalPower(ObjectFilter),
    /// Distinct values of a characteristic among the permanents matching the
    /// filter which matching players sacrificed this turn, read from each
    /// permanent's last-known information ("colors among permanents you've
    /// sacrificed this turn"); the card-type case is
    /// [`TurnHistoryCount::SacrificedCardTypes`]. Appended to preserve
    /// serialized ordinals.
    SacrificedDistinct {
        characteristic: DistinctCharacteristic,
        player: PlayerFilter,
        filter: ObjectFilter,
    },
    /// Exact completed zone changes across the entire game, with no implicit
    /// turn window. Appended to preserve legacy serialized ordinals.
    MovedZonesEver {
        filter: ObjectFilter,
        from: Option<Zone>,
        to: Option<Zone>,
    },
}

impl TurnHistoryCount {
    pub fn died(filter: ObjectFilter) -> Self {
        Self::Died {
            filter,
            controller_surface: DeathHistoryControllerSurface::default(),
        }
    }
}

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, TagKeyWalk, Hash)]
pub enum Value {
    SurfaceHinted {
        value: Box<Value>,
        hints: Vec<ValueSurfaceHint>,
    },
    Fixed(i32),
    Add(Box<Value>, Box<Value>),
    X,
    XTimes(i32),
    Scaled(Box<Value>, i32),
    DividedRoundedDown(Box<Value>, i32),
    HalfRoundedDown(Box<Value>),
    /// Two raised to the value ("draws 2ˣ cards", Mathemagics).
    PowerOfTwo(Box<Value>),
    Count(ObjectFilter),
    CountScaled(ObjectFilter, i32),
    GreatestCount(ObjectFilter),
    /// The number of matching objects controlled (or, with no controller
    /// partition, owned) by the player who has the fewest of them ("equal to
    /// the number of lands controlled by the player who controls the fewest",
    /// Balance). The player partition is the filter's controller, else its
    /// owner (cards in hand).
    LeastCount(ObjectFilter),
    /// The largest cohort of matching creatures that share one creature type.
    /// A creature with multiple creature types contributes once to each of its
    /// type cohorts; the value is the size of the largest cohort, not the sum.
    GreatestSharedCreatureTypeCount(ObjectFilter),
    /// Size of the largest group of matching objects that share a name
    /// ("eight or more artifacts with the same name as one another").
    GreatestSharedNameCount(ObjectFilter),
    /// The number of card types every matching object has ("if all cards
    /// exiled with this Saga share a card type", All Good Things...). With no
    /// matching objects there is no shared card type, so the value is 0.
    CardTypesSharedByAll(ObjectFilter),
    TotalPower(ObjectFilter),
    TotalToughness(ObjectFilter),
    TotalManaValue(ObjectFilter),
    /// Aggregate over distinct announced object targets, rather than every
    /// object matching a filter on the battlefield.
    AnnouncedTargetTotal(crate::ChoiceAggregateMetric),
    GreatestPower(ObjectFilter),
    GreatestToughness(ObjectFilter),
    GreatestManaValue(ObjectFilter),
    LeastPower(ObjectFilter),
    LeastToughness(ObjectFilter),
    LeastManaValue(ObjectFilter),
    Min(Box<Value>, Box<Value>),
    BasicLandTypesAmong(ObjectFilter),
    CreatureTypesAmong(ObjectFilter),
    CardTypesAmong(ObjectFilter),
    /// The number of permanent types (artifact, battle, creature,
    /// enchantment, land, planeswalker; CR 110.4) among matching objects.
    /// Kindred and other nonpermanent card types never count.
    PermanentTypesAmong(ObjectFilter),
    StaticAbilitiesAmong {
        filter: ObjectFilter,
        abilities: Vec<StaticAbilityId>,
    },
    ColorsAmong(ObjectFilter),
    /// The number of distinct two-color combinations among matching objects
    /// that are exactly two colors ("the number of different color pairs
    /// among permanents you control that are exactly two colors").
    ColorPairsAmong(ObjectFilter),
    /// The number of distinct counter types present among matching objects.
    /// Multiple counters of one type and the same type on multiple objects
    /// each contribute only one to this value.
    DistinctCounterTypesAmong(ObjectFilter),
    DistinctNames(ObjectFilter),
    DistinctManaValues(ObjectFilter),
    /// The number of unlocked doors among matching Rooms (CR 709.5): two
    /// for a fully unlocked Room, one for a Room with one unlocked door.
    UnlockedDoorsAmong(ObjectFilter),
    DistinctPowers(ObjectFilter),
    TurnHistoryCount(TurnHistoryCount),
    CreaturesDiedThisTurn,
    CreaturesDiedThisTurnControlledBy(PlayerFilter),
    PlayersBeingAttacked,
    CountPlayers(PlayerFilter),
    /// Number of matching players whose current hand contains at least the
    /// authored number of cards.
    CountPlayersWithCardsInHandAtLeast(PlayerFilter, u32),
    /// Number of matching players whose individual library has at most this many cards.
    CountPlayersWithCardsInLibraryAtMost(PlayerFilter, u32),
    /// Matching players with at least this many cards in their graveyards
    /// ("for each graveyard with seven or more cards in it").
    CountPlayersWithCardsInGraveyardAtLeast(PlayerFilter, u32),
    /// Number of matching players with at least the authored number of
    /// poison counters ("the number of opponents who have three or more
    /// poison counters").
    CountPlayersWithPoisonCountersAtLeast(PlayerFilter, u32),
    /// The number of matching players who control at least one object
    /// matching `filter` ("the number of opponents who control a creature
    /// with power 4 or greater").
    PlayersWhoControl {
        players: PlayerFilter,
        filter: ObjectFilter,
    },
    /// The number of matching players whose matching-object count exceeds
    /// yours.
    PlayersWhoControlMoreThanYou {
        players: PlayerFilter,
        filter: ObjectFilter,
    },
    /// The number of players whose matching-object count exceeds yours by at
    /// least `minimum_difference`.
    PlayersWhoControlAtLeastMoreThanYou {
        players: PlayerFilter,
        filter: ObjectFilter,
        minimum_difference: u32,
    },
    PartySize(PlayerFilter),
    SourcePower,
    SourceToughness,
    PowerOf(Box<ChooseSpec>),
    ToughnessOf(Box<ChooseSpec>),
    /// The number a creature tapped to station a permanent contributes
    /// (CR 702.184a): its power, or its toughness while it "stations
    /// permanents using its toughness rather than its power" (Tapestry
    /// Warden).
    StationContributionOf(Box<ChooseSpec>),
    ManaValueOf(Box<ChooseSpec>),
    /// Mana actually paid to cast the referenced object, using its last known information.
    ManaSpentToCast(Box<ChooseSpec>),
    /// Number of colors the referenced object is ("the number of colors that
    /// spell is").
    ColorsOf(Box<ChooseSpec>),
    /// The number of mana symbols of `color` in the referenced object's
    /// printed mana cost. A hybrid or Phyrexian pip containing that color is
    /// one symbol, regardless of how many payment alternatives it has.
    ManaSymbolsInManaCostOf {
        spec: Box<ChooseSpec>,
        color: Color,
    },
    /// Number of occurrences of one character across the name stickers on
    /// the source object.
    NameStickerCharacterCountOnSource {
        character: char,
        surface: Option<SourceReferenceSurface>,
    },
    LifeTotal(PlayerFilter),
    LifeTotalAsTurnBegan(PlayerFilter),
    LifeTotalDifference(PlayerFilter),
    UnspentMana(PlayerFilter),
    Speed(PlayerFilter),
    StartingLifeTotal(PlayerFilter),
    HalfLifeTotalRoundedUp(PlayerFilter),
    HalfLifeTotalRoundedDown(PlayerFilter),
    HalfStartingLifeTotalRoundedUp(PlayerFilter),
    HalfStartingLifeTotalRoundedDown(PlayerFilter),
    CardsInHand(PlayerFilter),
    CardsInLibrary(PlayerFilter),
    DevotionToChosenColor(PlayerFilter),
    LifeGainedThisTurn(PlayerFilter),
    LifeLostThisTurn(PlayerFilter),
    CardsDiscardedThisTurn(PlayerFilter),
    /// Number of Attraction visit events performed by matching players during
    /// the current turn. This is history-based: an Attraction still counts if
    /// it has since left the battlefield, and repeated visits count again.
    AttractionsVisitedThisTurn(PlayerFilter),
    DamageDealtToPlayersThisTurn(PlayerFilter),
    NoncombatDamageDealtToPlayersThisTurn(PlayerFilter),
    NoncombatDamageDealtBySourcesControlledThisTurn {
        player: PlayerFilter,
        colors: Option<ColorSet>,
    },
    MaxCardsDrawnThisTurn(PlayerFilter),
    MaxDiceRolledThisTurn(PlayerFilter),
    LandsEnteredBattlefieldThisTurn(PlayerFilter),
    MaxCardsInHand(PlayerFilter),
    CardsInGraveyard(PlayerFilter),
    SpellsCastThisTurn(PlayerFilter),
    SpellsCastBeforeThisTurn(PlayerFilter),
    SpellsCastThisTurnMatching {
        player: PlayerFilter,
        filter: ObjectFilter,
        exclude_source: bool,
    },
    /// Number of distinct card types among matching spells cast this turn
    /// (CR 205.2a), read from cast history like `SpellsCastThisTurnMatching`
    /// so spells that already resolved still contribute.
    CardTypesAmongSpellsCastThisTurn {
        player: PlayerFilter,
        filter: ObjectFilter,
    },
    /// Total mana value of matching spells cast during the current turn.
    ///
    /// This deliberately reads cast history rather than the current stack so
    /// spells that have already resolved still contribute to the aggregate.
    TotalManaValueOfSpellsCastThisTurnMatching {
        player: PlayerFilter,
        filter: ObjectFilter,
        exclude_source: bool,
    },
    CommanderCastCount(PlayerFilter),
    /// Number of colors in the combined color identity of the player's commanders.
    CommanderColorIdentityColors(PlayerFilter),
    ThisAbilityResolvedThisTurnCount,
    SourceRegeneratedThisTurnCount,
    /// Number of times the source permanent has mutated since it entered the battlefield.
    SourceMutationCount,
    /// Number of creatures the source permanent devoured as it entered the
    /// battlefield (CR 702.82b: "each creature it devoured").
    SourceDevouredCreatureCount,
    DamageDealtThisTurnByTaggedSpellCast(TagKey),
    CardTypesInGraveyard(PlayerFilter),
    Devotion {
        player: PlayerFilter,
        color: Color,
    },
    ManaSpentToCastThisSpell,
    /// Mana of one specific type spent to cast this spell. Composing this
    /// with `DividedRoundedDown` models repeated-symbol groups such as
    /// "for each {U}{U} spent to cast it."
    ManaSymbolSpentToCastThisSpell {
        symbol: ManaSymbol,
        reference: ManaSpentCastReferenceSurface,
    },
    /// Mana spent to cast this spell whose producing source matched the
    /// captured last-known-information filter. The surface fields preserve
    /// whether oracle used the generic noun "source" after the filter and
    /// how it referred back to the spell being cast.
    ManaFromSourceSpentToCastThisSpell {
        source_filter: ObjectFilter,
        include_source_noun: bool,
        reference: ManaSpentCastReferenceSurface,
    },
    /// Total mana spent to cast the spell whose cast event triggered the
    /// currently resolving ability.
    ManaSpentToCastTriggeringObject,
    /// Distinct colors of mana spent to cast the spell whose cast event
    /// triggered the currently resolving ability ("for each color of mana
    /// spent to cast that spell").
    ColorsOfManaSpentToCastTriggeringObject,
    ColorsOfManaSpentToCastThisSpell,
    EffectValue(EffectId),
    EffectValueOffset(EffectId, i32),
    EffectMetric {
        effect_id: EffectId,
        source: EffectMetricSource,
        metric: EffectMetric,
    },
    EffectMetricOffset {
        effect_id: EffectId,
        source: EffectMetricSource,
        metric: EffectMetric,
        offset: i32,
    },
    PendingEffectMetric {
        source: EffectMetricSource,
        metric: EffectMetric,
    },
    PendingEffectMetricOffset {
        source: EffectMetricSource,
        metric: EffectMetric,
        offset: i32,
    },
    /// A filtered metric bound to one exact prior producer effect.
    PriorEffectMetric {
        effect_id: EffectId,
        query: PriorEffectMetricQuery,
    },
    /// Parse-time form of [`Value::PriorEffectMetric`]. Reference resolution
    /// binds it to the nearest compatible memory-producing effect.
    PendingPriorEffectMetric(PriorEffectMetricQuery),
    /// Compiler-only references to the operands of the preceding comparison.
    /// These must be bound before constructing an executable program.
    PendingComparisonLeft,
    PendingComparisonRight,
    PendingComparisonDifference,
    EventValue(EventValueSpec),
    EventValueOffset(EventValueSpec, i32),
    WasKicked,
    WasBoughtBack,
    WasEntwined,
    WasPaid(usize),
    WasPaidLabel(OptionalCostRef),
    TimesPaid(usize),
    TimesPaidLabel(OptionalCostRef),
    KickCount,
    MagicGamesLostToOpponentsSinceLastWin,
    DraftNotedHighestNumber {
        card_name: String,
    },
    /// "the number of cards you removed from the draft with cards named X"
    /// (Cogwork Grinder), read from the game's recorded draft history.
    DraftRemovedCardCount {
        card_name: String,
    },
    /// "if you guessed correctly for a card named Spire Phantasm": how many
    /// correct guesses the player made during the draft for the draft
    /// instruction of cards with that name, read from the recorded draft.
    DraftCorrectGuessCount {
        card_name: String,
    },
    LastNotedLifeTotal,
    PlayerCounters(PlayerFilter, CounterType),
    CountersOnSource(CounterType),
    CountersOn(Box<ChooseSpec>, Option<CounterType>),
    NamedActionCount {object:Box<ChooseSpec>, label:String, this_turn:bool},
    /// Counters (of one kind, or of every kind) on the candidate an enclosing
    /// object filter is currently evaluating ("destroy each artifact with
    /// mana value less than or equal to the number of rust counters on it").
    /// Only resolvable while matching that filter
    /// ([`crate::ObjectRef::FilterCandidate`]).
    CountersOnFilterCandidate(Option<CounterType>),
    TaggedCount,
    VoteCount(String),
    PlayerVoteCount(PlayerFilter),
    /// The number of votes the referenced object received in the resolving
    /// object vote ("for each creature with one or more votes, put that many
    /// stun counters on it").
    ObjectVoteCount(Box<ChooseSpec>),
    /// Frozen mana the triggering spell's caster actually spent, excluding
    /// other players' Assist contributions. Distinct from total cast payment.
    CasterManaSpentToCastTriggeringObject,
    /// Kicker plus multikicker payments on the exact referenced object. Uses
    /// that object's live cast metadata or departure LKI, never the resolving
    /// ability source's optional costs and never a new incarnation's costs.
    KicksPaidOf(Box<ChooseSpec>),
    /// The number of times a mode was chosen for the exact referenced spell
    /// (CR 700.2): "the number of times you chose a mode for that spell"
    /// (Riku of Many Paths). Read from the spell's stack entry; 0 once gone.
    ModeSelectionsOf(Box<ChooseSpec>),
    /// Current base power through layers 7a/7b of this exact referenced object,
    /// excluding P/T modifiers, counters, and switching; departure LKI if gone.
    BasePowerOf(Box<ChooseSpec>),
    /// Greatest current life total among the in-game players in this exact
    /// scope. Empty scopes evaluate to zero; negative maxima are preserved.
    MaximumLifeTotal(PlayerFilter),
    /// Count players whose life is strictly below half their own starting
    /// life. Compare the rational threshold before rounding either operand.
    CountPlayersBelowHalfStartingLifeTotal(PlayerFilter),
    /// Actual, completed damage receipts from the current turn. This is not
    /// marked damage and never follows a card into a new object incarnation.
    DamageHistory(Box<crate::DamageHistoryQuery>),
    /// Actual mana of this color allocated to X in this spell's completed
    /// cast payment, including Assist and excluding fixed/base/tax payments.
    ManaSpentOnX(Color),
    /// The last actual number chosen by this source's linked entry/reselection
    /// instruction. `if_unset` applies only to a known never-made choice. Missing
    /// historical evidence is an error, not an invented zero.
    SourceChosenNumber { if_unset: Option<i32>, pair: Option<crate::LinkedExilePair> },
    /// Number of the source's chosen colors the referenced object is ("you
    /// gain 1 life for each of the chosen colors it is", Tablet of the
    /// Guilds). Appended to preserve existing serialized variant ordinals.
    ChosenColorsOf(Box<ChooseSpec>),
    /// Completed, nonempty mana productions received by you from this exact
    /// source ability during the current turn. Appended for stable ordinals.
    ThisAbilityManaProductionCountThisTurn,
    /// Count retained snapshots exactly as captured, without substituting the
    /// object's current incarnation or projecting its current zone.
    TaggedSnapshotCount { tag: TagKey, filter: ObjectFilter },
    /// The highest speed among matching players, 0 when none match ("greater
    /// than each other player's speed", Spikeshell Harrier). Appended.
    MaxSpeed(PlayerFilter),
    /// Stickers of one kind (or of any kind) on the source object ("for each
    /// name sticker on it", _____ _____ _____ Trespasser). Appended.
    StickersOnSource {
        action: crate::event_model::KeywordActionKind,
        surface: Option<SourceReferenceSurface>,
    },
    /// Number of creature types noted for the referenced object ("for each
    /// creature type noted for target permanent you control named Volo's
    /// Journal"). Appended.
    NotedCreatureTypeCount(Box<ChooseSpec>),
    /// The highest (`true`) or lowest (`false`) number the players chose in
    /// this resolution's per-player number choice ("each player secretly
    /// chooses a number ... loses that much life", Menacing Ogre; "damage
    /// equal to the highest number", Wheel of Misfortune). 0 when no number
    /// was chosen. With `guess`, the guesses made at those numbers instead
    /// ("lose life equal to the number they guessed", The Toymaker's Trap).
    /// Appended.
    PlayersChosenNumberExtreme {
        highest: bool,
        #[cfg_attr(feature = "serde", serde(default, skip_serializing_if = "std::ops::Not::not"))]
        guess: bool,
    },
    /// Name stickers on the source whose name begins with the letter the
    /// source's controller chose for it ("for each name sticker on it that
    /// begins with the chosen letter", _____ _____ Rocketship). The letter is
    /// the source's chosen named option. Appended.
    NameStickersOnSourceStartingWithChosenLetter {
        surface: Option<SourceReferenceSurface>,
    },
    /// Distinct spells and abilities that, this turn, caused one or more
    /// players to guess or to group cards or permanents into a pile ("for
    /// each spell or ability that caused one or more players to guess or to
    /// group cards or permanents into a pile this turn", The Celestial
    /// Toymaker). Read from the turn history's per-resolution record.
    /// Appended.
    SpellsOrAbilitiesThatMadePilesOrGuessesThisTurn,
    /// Devotion to a combination counts each colored pip once, even if two
    /// alternatives in one hybrid pip belong to the combination.
    DevotionToColors { player: PlayerFilter, colors: ColorSet },
    /// The number of supertypes, card types, and subtypes the referenced
    /// object has ("gets +1/+1 for each supertype, card type, and subtype it
    /// has", Embiggen). Appended.
    TypeCountOf(Box<ChooseSpec>),
    /// The referenced object's total toxic value, the sum of the N of each
    /// toxic ability it has (CR 702.164c): "draw cards equal to its total
    /// toxic value" (Goliath Hatchery). Appended.
    TotalToxicValueOf(Box<ChooseSpec>),
    /// The greatest number of die results stored on the source object that
    /// share one value ("the greatest number of stored results on it of the
    /// same value", Centaur of Attention); 0 with no stored results.
    /// Appended.
    GreatestEqualStoredDieResultsOnSource,
    /// "Note the mana value of each card as it's put into exile. ... the
    /// greatest number noted for it this turn" (Bell Borca, Spectral
    /// Sergeant): the greatest mana value among cards put into exile this
    /// turn while the source object was on the battlefield; 0 with none.
    /// Appended.
    GreatestManaValueExiledThisTurnSinceSourceEntered,
    /// The number the iterated participant chose in this resolution's
    /// per-player number choice ("Each player loses life equal to the number
    /// of items they revealed", Goblin Game); 0 when that player chose none.
    /// Appended.
    IteratedPlayerChosenNumber,
    /// Sum printed power or toughness of every P/T sticker on matching
    /// objects. All stickers count even when a newer sticker sets P/T.
    StickerCharacteristicTotal { filter: ObjectFilter, toughness: bool },
    /// The number of distinct planeswalker types among matching objects
    /// ("the number of planeswalker types among planeswalkers you control",
    /// Tam, the Possibility; CR 205.3j). Appended.
    PlaneswalkerTypesAmong(ObjectFilter),
    /// Times matching players have cast any commander (theirs or another
    /// player's) from the command zone this game ("for each time you've cast
    /// a commander from the command zone this game", Jeska). Unlike
    /// [`Value::CommanderCastCount`], this counts by caster, not by owner.
    /// Appended.
    CommandersCastFromCommandZoneBy(PlayerFilter),
    /// How many times the referenced commander has been cast from the command
    /// zone this game ("the number of times it's been cast from the command
    /// zone this game", Myth Unbound / Opal Palace); 0 for a non-commander.
    /// Appended.
    CommanderCastCountOf(Box<ChooseSpec>),
    /// The number of different mana costs among matching objects ("for each
    /// different mana cost among nonland cards in your graveyard", Embodiment
    /// of Agonies). Costs compare as multisets of mana symbols, so {1}{B}{B}
    /// and {2}{B} differ while symbol order never matters; objects with no
    /// mana cost don't contribute, but {0} does. Appended.
    DistinctManaCosts(ObjectFilter),
    /// The amount of generic mana in the referenced object's mana cost
    /// ("where X is the amount of generic mana in that spell's mana cost",
    /// Misunderstood Trapeze Elf; CR 107.4b). On the stack, each {X} counts
    /// as the value chosen for X (CR 107.3). Appended.
    GenericManaInManaCostOf(Box<ChooseSpec>),
    /// The number of distinct subtypes of one family among matching objects
    /// ("for each land type among lands you control", "artifact types",
    /// "enchantment types"; CR 205.3), or of every family when `family` is
    /// `None` ("subtypes among ..."). Appended.
    SubtypesAmong {
        family: Option<SubtypeFamily>,
        filter: ObjectFilter,
    },
    /// Distinct values of a characteristic among matching spells cast this
    /// turn, read from cast history like
    /// [`Value::CardTypesAmongSpellsCastThisTurn`] so resolved spells still
    /// contribute ("colors among spells you've cast this turn"). Appended.
    DistinctAmongSpellsCastThisTurn {
        characteristic: DistinctCharacteristic,
        player: PlayerFilter,
        filter: ObjectFilter,
    },
    /// Count a named optional payment on the exact referenced object receipt.
    TimesPaidLabelOf { object: Box<ChooseSpec>, reference: OptionalCostRef },
    /// How many times matching players completed the named action in the
    /// window ("for each time you catalyzed this turn"). Appended.
    PlayerNamedActionCount { player: PlayerFilter, label: String, window: PlayerActionWindow },
    /// How many cards were in the player's starting deck (CR 103.2;
    /// commanders included, CR 903.5a): "if you had 200 or more cards in
    /// your starting deck" (Whtz, the Bibliophile). Appended.
    StartingDeckSize(PlayerFilter),
    /// Lowest current life total among in-game players in this scope (zero if empty).
    MinimumLifeTotal(PlayerFilter),
}

impl Value {
    /// CR 201.2b counts objects whose names are pairwise disjoint. Without this
    /// set constraint DistinctNames counts individual names (such as Room doors).
    pub fn differently_named_objects(mut filter: ObjectFilter) -> Self {
        filter.distinct_names = true;
        Self::DistinctNames(filter)
    }

    pub fn devotion_to_colors(player: PlayerFilter, colors: ColorSet) -> Self {
        if colors.count() == 1 {
            let color = Color::ALL.into_iter().find(|color| colors.contains(*color)).unwrap();
            Self::Devotion { player, color }
        } else {
            Self::DevotionToColors { player, colors }
        }
    }
    pub fn fixed(n: i32) -> Self {
        Self::Fixed(n)
    }

    /// Evaluate context-free integer arithmetic without a game or execution context.
    /// Dynamic values, division by zero and arithmetic outside i64 return None.
    pub fn constant_integer(&self) -> Option<i64> {
        match self.unhinted() {
            Self::Fixed(n) => Some(i64::from(*n)),
            Self::Add(left, right) => left
                .constant_integer()?
                .checked_add(right.constant_integer()?),
            Self::Scaled(value, multiplier) => value
                .constant_integer()?
                .checked_mul(i64::from(*multiplier)),
            Self::DividedRoundedDown(value, divisor) => value
                .constant_integer()?
                .checked_div_euclid(i64::from(*divisor)),
            Self::HalfRoundedDown(value) => Some(value.constant_integer()?.div_euclid(2)),
            Self::Min(left, right) => Some(left.constant_integer()?.min(right.constant_integer()?)),
            _ => None,
        }
    }

    pub fn creatures_you_control() -> Self {
        Self::Count(ObjectFilter::creature().you_control())
    }

    /// The nonnegative difference between two dynamic values, represented in
    /// terms of the existing composable arithmetic nodes so every value
    /// resolver can evaluate it without a bespoke runtime branch.
    pub fn absolute_difference(left: Self, right: Self) -> Self {
        let forward = Self::Add(
            Box::new(left.clone()),
            Box::new(Self::Scaled(Box::new(right.clone()), -1)),
        );
        let reverse = Self::Add(Box::new(right), Box::new(Self::Scaled(Box::new(left), -1)));
        Self::Scaled(
            Box::new(Self::Min(Box::new(forward), Box::new(reverse))),
            -1,
        )
    }

    pub fn counters_on_source_reference(
        counter_type: Option<CounterType>,
        surface: Option<SourceReferenceSurface>,
    ) -> Self {
        if let Some(surface) = surface {
            return Self::CountersOn(
                Box::new(
                    ChooseSpec::Source
                        .with_surface_hint(ChooseSpecSurfaceHint::SourceReference(surface)),
                ),
                counter_type,
            );
        }

        match counter_type {
            Some(counter_type) => Self::CountersOnSource(counter_type),
            None => Self::CountersOn(Box::new(ChooseSpec::Source), None),
        }
    }

    pub fn with_surface_hint(self, hint: ValueSurfaceHint) -> Self {
        self.with_surface_hints([hint])
    }

    pub fn with_surface_hints(self, hints: impl IntoIterator<Item = ValueSurfaceHint>) -> Self {
        let mut hints_to_add: Vec<ValueSurfaceHint> = hints.into_iter().collect();
        if hints_to_add.is_empty() {
            return self;
        }

        match self {
            Value::SurfaceHinted { value, mut hints } => {
                for hint in hints_to_add.drain(..) {
                    hints.push(hint);
                }
                Value::SurfaceHinted { value, hints }
            }
            value => Value::SurfaceHinted {
                value: Box::new(value),
                hints: hints_to_add,
            },
        }
    }

    pub fn surface_hints(&self) -> &[ValueSurfaceHint] {
        match self {
            Value::SurfaceHinted { hints, .. } => hints,
            _ => &[],
        }
    }

    pub fn has_surface_hint(&self, hint: ValueSurfaceHint) -> bool {
        self.surface_hints().contains(&hint)
    }

    pub fn unhinted(&self) -> &Value {
        match self {
            Value::SurfaceHinted { value, .. } => value.unhinted(),
            value => value,
        }
    }

    pub fn into_unhinted(self) -> Value {
        match self {
            Value::SurfaceHinted { value, .. } => value.into_unhinted(),
            value => value,
        }
    }

    pub fn without_surface_hint(self, hint_to_remove: ValueSurfaceHint) -> Value {
        match self {
            Value::SurfaceHinted { value, hints } => {
                let hints = hints
                    .into_iter()
                    .filter(|hint| *hint != hint_to_remove)
                    .collect::<Vec<_>>();
                if hints.is_empty() {
                    value.without_surface_hint(hint_to_remove)
                } else {
                    Value::SurfaceHinted {
                        value: Box::new(value.without_surface_hint(hint_to_remove)),
                        hints,
                    }
                }
            }
            value => value,
        }
    }
}

impl From<i32> for Value {
    fn from(n: i32) -> Self {
        Self::Fixed(n)
    }
}

impl From<u32> for Value {
    fn from(n: u32) -> Self {
        match i32::try_from(n) {
            Ok(n) => Self::Fixed(n),
            Err(_) => Self::Add(
                Box::new(Self::Fixed(i32::MAX)),
                Box::new(Self::from(n - i32::MAX as u32)),
            ),
        }
    }
}

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, TagKeyWalk, Hash)]
pub enum Restriction {
    AdditionalLandPlays(PlayerFilter, u32),
    /// A lasting player rule that removes the cleanup-step hand-size limit.
    ///
    /// This lives in the restriction/rule family because resolving effects
    /// can establish it independently of a battlefield static ability.
    NoMaximumHandSize(PlayerFilter),
    /// A lasting player rule from a resolving effect: "Your maximum hand
    /// size is reduced by N for the rest of the game" (Inspired Idea).
    ReduceMaximumHandSize(PlayerFilter, u32),
    GainLife(PlayerFilter),
    SearchLibraries(PlayerFilter),
    /// A player's own spells and abilities cannot make that player search their own library.
    SearchOwnLibraryFromOwnEffects(PlayerFilter),
    CastSpellsMatching(PlayerFilter, ObjectFilter),
    CastSpellsOnlyAsSorcery(PlayerFilter),
    ActivateNonManaAbilities(PlayerFilter),
    /// "can't activate abilities that aren't mana abilities or loyalty
    /// abilities" (Overwhelming Splendor): like `ActivateNonManaAbilities`,
    /// but loyalty abilities stay activatable.
    ActivateNonManaNonLoyaltyAbilities(PlayerFilter),
    /// "all damage is dealt to you as though its source had infect"
    /// (Phyrexian Unlife): damage to the player becomes poison counters.
    DamageAsThoughInfect(PlayerFilter),
    ActivateAbilitiesOf(ObjectFilter),
    ActivateTapAbilitiesOf(ObjectFilter),
    ActivateNonManaAbilitiesOf(ObjectFilter),
    CastMoreThanOneSpellEachTurn(PlayerFilter, ObjectFilter),
    DrawCards(PlayerFilter),
    DrawExtraCards(PlayerFilter),
    PoisonCounters(PlayerFilter),
    LoseLife(PlayerFilter),
    DamageCauseLifeLoss(PlayerFilter),
    /// "Damage that would reduce [your] life total to less than 1 reduces it
    /// to 1 instead": the damage is still dealt; only the life total is
    /// floored (Worship, Angel's Grace).
    DamageReduceLifeBelowOne(PlayerFilter),
    ChangeLifeTotal(PlayerFilter),
    LoseGame(PlayerFilter),
    /// Prevent only the state-based loss caused by a nonpositive life total.
    LoseGameForZeroLife(PlayerFilter),
    WinGame(PlayerFilter),
    BecomeMonarch(PlayerFilter),
    /// "[Players/You] don't lose unspent [color] mana as steps and phases end."
    /// A color of `None` retains the player's whole mana pool.
    LoseUnspentMana(PlayerFilter, Option<crate::color::Color>),
    PreventDamage,
    PreventCombatDamage,
    Attack(ObjectFilter),
    AttackPlayerOrPlaneswalkersControlledBy {
        attackers: ObjectFilter,
        player: PlayerFilter,
    },
    /// "can't attack you" — bans attacking the player directly while leaving
    /// their planeswalkers and battles attackable (CR 508.1 target choice).
    AttackPlayer {
        attackers: ObjectFilter,
        player: PlayerFilter,
    },
    /// A resolving effect's temporary tax on attacking its controller or a
    /// planeswalker that player controls. Unlike a battlefield static
    /// ability, this restriction remains active for its stated duration if
    /// the source leaves the battlefield. The bool records whether the
    /// authored text extends the tax to "or planeswalkers you control".
    AttackYouUnlessControllerPaysPerAttacker(u32, bool),
    AttackAlone(ObjectFilter),
    Block(ObjectFilter),
    BlockSpecificAttacker {
        blockers: ObjectFilter,
        attacker: ObjectFilter,
    },
    MustBlockSpecificAttacker {
        blockers: ObjectFilter,
        attacker: ObjectFilter,
    },
    MustBeBlocked(ObjectFilter),
    /// At least one matching blocker must block each matching attacker if able.
    MustBeBlockedBy { attacker: ObjectFilter, blockers: ObjectFilter },
    BlockAlone(ObjectFilter),
    Untap(ObjectFilter),
    BeBlocked(ObjectFilter),
    BeDestroyed(ObjectFilter),
    BeRegenerated(ObjectFilter),
    BeSacrificed(ObjectFilter),
    /// Sacrifice protection restricted to the initiating cause.
    BeSacrificedByCause {
        filter: ObjectFilter,
        cause: crate::CauseFilter,
    },
    /// Exile protection restricted to the initiating cause ("triggered
    /// abilities you control can't cause you to exile creature tokens you
    /// control"): the exiling event does nothing to a protected object.
    BeExiledByCause {
        filter: ObjectFilter,
        cause: crate::CauseFilter,
    },
    HaveCountersPlaced(ObjectFilter),
    /// "[objects] can't have [kind] counters put on them" (e.g. Melira).
    HaveCounterTypePlaced(ObjectFilter, crate::counter::CounterType),
    BeTargeted(ObjectFilter),
    BeTargetedFrom(ObjectFilter, ObjectFilter),
    /// "[objects] can't be the target of spells or abilities that can target
    /// only Walls" (Wall of Shadows): the first filter's objects can't be
    /// chosen for a target requirement whose own filter can match only
    /// objects of the second filter's (sub)types.
    BeTargetedByRequirementsLimitedTo(ObjectFilter, ObjectFilter),
    BeTargetedPlayer(PlayerFilter),
    BeTargetedPlayerFrom(PlayerFilter, ObjectFilter),
    BeCountered(ObjectFilter),
    Transform(ObjectFilter),
    /// Matching permanents cannot be turned face up by any means.
    TurnFaceUp(ObjectFilter),
    PhaseOut(ObjectFilter),
    PhaseIn(ObjectFilter),
    AttackOrBlock(ObjectFilter),
    AttackOrBlockAlone(ObjectFilter),
    /// "[Cards matching filter] can't enter the battlefield." (Grafdigger's
    /// Cage). The filter is evaluated against the card in the zone it would
    /// leave, so a zone-bearing filter such as "creature cards in graveyards
    /// and libraries" only stops entries from those zones. A prohibited entry
    /// leaves the card where it is (CR 614.17 style "can't" effect).
    EnterBattlefield(ObjectFilter),
    /// Damage from matching sources cannot be prevented. The source's live
    /// characteristics or damage LKI are evaluated in the restriction host's
    /// context; the active host is not replaced by the damage source's LKI.
    /// Appended to preserve existing serialized variant ordinals.
    PreventDamageFrom {
        sources: ObjectFilter,
        combat_only: bool,
    },
    /// Land plays are special actions, distinct from casting a spell. Match
    /// the proposed land face in the zone from which it would be played.
    PlayLandsMatching(PlayerFilter, ObjectFilter),
    /// Only loyalty abilities of the matching objects are prohibited.
    ActivateLoyaltyAbilitiesOf(ObjectFilter),
    /// A continuous combat rule, independent of removable granted abilities.
    /// Its matching set is re-evaluated while the rule's duration is active.
    MustAttack(ObjectFilter),
    /// Matching permanents cannot receive the suspected designation.
    /// Appended to preserve existing serialized variant ordinals.
    BecomeSuspected(ObjectFilter),
    /// A rule limiting the number of creatures that can block each matching
    /// attacker. This is independent of abilities on the affected attacker.
    /// Appended to preserve existing serialized variant ordinals.
    MaximumBlockers {
        filter: ObjectFilter,
        maximum: usize,
    },
    /// A source-owned positive blocking requirement, independent of abilities
    /// on the matching creatures. Appended to preserve serialized ordinals.
    MustBlock(ObjectFilter),
    /// Player hexproof, optionally qualified by the source's characteristics.
    /// The targeting spell/ability's controller is compared with the protected
    /// player; it is not part of the physical source-quality filter.
    /// Appended to preserve existing serialized variant ordinals.
    PlayerHexproofFrom(PlayerFilter, ObjectFilter),
    /// "<creature> attacks <player> this combat if able": a requirement
    /// (CR 508.1d) to attack that player, counted only when the creature
    /// attacks that player. Appended to preserve serialized variant ordinals.
    MustAttackPlayer {
        attackers: ObjectFilter,
        player: PlayerFilter,
    },
    /// "[objects] can't become untapped" (Blossombind): no event or rule may
    /// untap the matching permanents, including the untap step and untap
    /// costs. Distinct from `Untap`, which only skips the controller's untap
    /// step. Appended to preserve existing serialized variant ordinals.
    BecomeUntapped(ObjectFilter),
    /// "[objects] can't attack, block, or crew Vehicles" (Revoke
    /// Privileges): attack and block prohibitions plus exclusion from crew
    /// costs (CR 702.122a taps "untapped creatures you control"). Appended.
    AttackBlockOrCrew(ObjectFilter),
    /// "[hosts] can't be enchanted by other Auras" / "can't be equipped":
    /// the second filter names attachments that can't become (or stay,
    /// CR 704.5m/n) attached to the matching hosts. Appended.
    BeAttachedBy(ObjectFilter, ObjectFilter),
    /// A resolving effect's general attack tax (CR 508.1g-h): War Tax ("this
    /// turn, creatures can't attack unless their controller pays {X} for each
    /// attacking creature they control") or Sivitri ("until your next turn,
    /// ... unless their controller pays 2 life for each of those creatures").
    /// Like `AttackYouUnlessControllerPaysPerAttacker` it outlives its source.
    /// Appended to preserve existing serialized variant ordinals.
    AttackTax(AttackTaxRule),
    /// "[players] can cast no more than N [matching] spells each turn" (Fires
    /// of Invention): a cast-limit like `CastMoreThanOneSpellEachTurn` with a
    /// general maximum. Appended to preserve existing serialized ordinals.
    CastMoreThanNSpellsEachTurn {
        player: PlayerFilter,
        spells: ObjectFilter,
        maximum: u32,
        /// "You can cast only one more spell this turn" (Irencrag Feat): a
        /// resolving restriction whose `maximum` counts spells beyond those
        /// the player already cast this turn. Resolution freezes it into an
        /// absolute maximum for that player.
        #[cfg_attr(feature = "serde", serde(default))]
        beyond_spells_already_cast: bool,
    },
    /// "You draw cards from the bottom of your library rather than the top."
    /// (River Song): a lasting player rule changing which card a draw takes
    /// (CR 121.1 draws the top card; this rule substitutes the bottom card).
    /// Appended to preserve existing serialized variant ordinals.
    DrawFromBottom(PlayerFilter),
    /// "[players] can't activate abilities" with no exception: every
    /// activated ability, mana abilities included, from any zone (City of
    /// Solitude off-turn, CR 602.5). Appended to preserve serialized ordinals.
    ActivateAbilities(PlayerFilter),
    /// "[creatures] can't attack <permanents>" (Jace, Multiverse Architect:
    /// "creatures they control can't attack Jaces you control"): matching
    /// attackers can't choose a matching planeswalker or battle as their
    /// attack target (CR 508.1b). Appended to preserve serialized ordinals.
    AttackPermanents {
        attackers: ObjectFilter,
        permanents: ObjectFilter,
    },
    /// "[players] can't block with more than N creatures [this combat]"
    /// (Mirri, Weatherlight Duelist): caps the number of creatures each
    /// matching player declares as blockers (CR 509.1b-c). Appended.
    BlockWithMoreThan {
        player: PlayerFilter,
        maximum: usize,
    },
    /// "[players] can't venture into the dungeon more than once each turn"
    /// (Keen-Eared Sentry): a matching player who already ventured this turn
    /// can't venture again, including through the initiative (CR 701.49).
    /// Appended.
    VentureMoreThanOnceEachTurn(PlayerFilter),
    /// Prohibit payment components only when casting or activating (mana abilities included).
    /// Appended for wire stability; other payment reasons remain unaffected.
    CastOrActivatePayments {
        player: PlayerFilter,
        pay_life: bool,
        sacrifice: Option<ObjectFilter>,
        /// "... or to activate abilities that aren't mana abilities" (Karn's
        /// Sylex): mana-ability payments stay unrestricted (CR 605).
        #[cfg_attr(feature = "serde", serde(default))]
        exempt_mana_abilities: bool,
    },
    /// Source-filtered prohibition on countering a spell. Appended for wire stability.
    BeCounteredFrom(ObjectFilter, ObjectFilter),
    /// "[players] can't get counters" (Solemnity, Suncleanser): no counter of
    /// any kind can be put on a matching player (CR 122.1). Appended for wire
    /// stability.
    GetCounters(PlayerFilter),
    /// "Spells and abilities your opponents control can't cause you to
    /// discard cards" (Tamiyo, Collector of Tales): discards by a matching
    /// cause don't happen for the matching players. Appended for wire stability.
    DiscardByCause {
        player: PlayerFilter,
        cause: crate::CauseFilter,
    },
    /// "You gain life rather than lose life from radiation." (Strong, the
    /// Brutish Thespian): radiation life loss (CR 728.1) becomes life gain
    /// for the matching players. Appended for wire stability.
    RadiationGainsLife(PlayerFilter),
    /// "This creature can only attack alone" (Master of Cruelties, CR
    /// 508.1c): a matching creature can't be declared as an attacker along
    /// with any other creature. Appended for wire stability.
    AttackOnlyAlone(ObjectFilter),
    /// "Each player may attack only the nearest opponent in the [last] chosen
    /// direction and planeswalkers controlled by that opponent" (Mystic
    /// Barrier, Pramikon, Teyo; CR 803.1b-style limited range): the direction
    /// is the restriction source's chosen "left"/"right" option. Matching
    /// creatures can't attack any other opponent or their permanents.
    /// Appended for wire stability.
    AttackOnlyNearestOpponentInChosenDirection { attackers: ObjectFilter },
    /// "Damage that would be dealt to [objects] can't be prevented [or dealt
    /// instead to another permanent or player]" (Whippoorwill): recipient-
    /// keyed counterpart of `PreventDamageFrom`. Prevention effects (CR 615)
    /// can't apply to damage that would be dealt to a matching object, and
    /// when `or_redirected` holds, redirection replacements (CR 614.9) can't
    /// move that damage to another permanent or player either. Appended for
    /// wire stability.
    PreventDamageTo {
        recipients: ObjectFilter,
        or_redirected: bool,
    },
    /// "Stun counters can't be removed from permanents your opponents
    /// control." (Fear of Sleep Paralysis): no effect, cost, or rule can
    /// remove counters of this kind from a matching permanent (CR 122.1,
    /// 122.1d). Appended for wire stability.
    HaveCounterTypeRemoved(ObjectFilter, crate::counter::CounterType),
    /// "All damage is dealt as though its source had wither." (Everlasting
    /// Torment): damage to creatures is dealt as -1/-1 counters (CR 702.80).
    /// Appended for wire stability.
    AllDamageAsThoughWither,
    /// "Damage that would reduce your life total to less than N reduces it to
    /// N instead" (Elderscale Wurm, N = 7): the general life floor. The
    /// damage is still dealt; only the life loss is capped so the total stays
    /// at `floor` or higher (CR 614.1a). Appended for wire stability.
    DamageReduceLifeBelow { player: PlayerFilter, floor: u32 },
    /// "Creatures that player controls attack Gideon Jura if able" (Gideon
    /// Jura): a requirement (CR 508.1d) to attack a matching planeswalker or
    /// battle, counted only when the creature attacks one of them. Appended
    /// for wire stability.
    MustAttackPermanents {
        attackers: ObjectFilter,
        permanents: ObjectFilter,
    },
    /// "[attacker] must be blocked by two or more creatures if able" (Gorm
    /// the Great): a blocking requirement (CR 509.1c) obeyed only when at
    /// least `minimum` creatures block the matching attacker. Appended for
    /// wire stability.
    MustBeBlockedByAtLeast {
        attacker: ObjectFilter,
        minimum: usize,
    },
    /// "During that turn, power-up abilities can't be activated" (Kang the
    /// Conqueror): matching permanents' activated abilities with this
    /// keyword can't be activated (CR 602.5). Appended for wire stability.
    ActivateKeywordAbilitiesOf {
        filter: ObjectFilter,
        keyword: crate::ActivatedAbilityKeyword,
    },
    /// "If Lava Burst would deal damage to a creature, that damage can't be
    /// prevented or dealt instead to another permanent or player." (Lava
    /// Burst): keyed on both the damage source and its recipient object.
    /// Prevention effects (CR 615) can't apply to damage a matching source
    /// would deal to a matching object, and with `or_redirected`
    /// redirection replacements (CR 614.9) can't move that damage either.
    /// Both filters are read in the restriction host's context. Appended for
    /// wire stability.
    PreventDamageFromTo {
        sources: ObjectFilter,
        recipients: ObjectFilter,
        or_redirected: bool,
    },
    /// "Black and/or red permanents and spells are colorless sources of
    /// damage." (Ghostly Flame): a permanent or spell matching the filter is
    /// colorless as the source of damage only (protection, prevention and
    /// other damage-source color checks); its colors are otherwise
    /// unchanged. Appended for wire stability.
    DamageSourcesAreColorless(ObjectFilter),
    /// Prevent new attachments without invalidating attachments already there.
    BeAttachedByNew(ObjectFilter, ObjectFilter),
    /// Prohibit matching players acquiring control of matching objects.
    GainControl(ObjectFilter, PlayerFilter),
    /// A rule modification affecting matching objects, owned by the source
    /// (static) or resolving effect that creates it rather than granted to
    /// the objects as an ability (CR 613.1f / 611.3): later ability removal on
    /// an affected object can't erase it. Appended for wire stability.
    ObjectRule {
        objects: ObjectFilter,
        rule: ObjectRule,
    },
    /// "[creatures] can't attack you or permanents you control": bans
    /// attacking the matching players and every planeswalker or battle they
    /// control (CR 508.1b). Appended for wire stability.
    AttackPlayerOrPermanentsControlledBy {
        attackers: ObjectFilter,
        player: PlayerFilter,
    },
    /// A resolving/static rule prohibits actual zone movement, not replacement.
    /// Initial state is immutable physical-card evidence, independent of its
    /// current face state, status, controller or object incarnation.
    MoveBetweenZones {
        from: crate::zone::Zone,
        to: Option<crate::zone::Zone>,
        initial_state: Option<(crate::zone::Zone, bool)>,
        /// Copies/tokens are not cards (CR108.2/707.12). False retains the general object rule.
        #[cfg_attr(feature = "serde", serde(default))]
        cards_only: bool,
    },
    SetSchemesInMotion,
}

/// A rules modification applied to the objects of a
/// [`Restriction::ObjectRule`]. The effect belongs to its source, so the
/// affected objects keep it even if they lose all abilities.
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, TagKeyWalk, Hash)]
pub enum ObjectRule {
    /// "assigns combat damage equal to its toughness rather than its power"
    /// (CR 510.1a).
    AssignsCombatDamageUsingToughness,
    /// "you may have [it] assign its combat damage as though it weren't
    /// blocked" (CR 510.1c); the creature's controller chooses.
    MayAssignCombatDamageAsThoughUnblocked,
    /// "stations permanents using its toughness rather than its power"
    /// (CR 702.184a).
    StationsUsingToughness,
    /// "The \"legend rule\" doesn't apply to [them]" (CR 704.5j).
    LegendRuleDoesntApply,
    /// "[players] may look at [face-down objects] any time" (CR 708.6):
    /// matching players may see the face-down objects' front faces.
    FaceDownVisibleTo(PlayerFilter),
    /// Cannot be returned to pay a beam me up alternative casting cost.
    /// Other return-to-hand effects and costs remain legal.
    CantBeBeamedUp,
    /// Prohibit attacking matching players directly, while leaving their
    /// planeswalkers and battles attackable. Appended for wire stability.
    CantAttackPlayersWithLife {
        comparison: crate::ValueComparisonOperator,
        threshold: i32,
    },
}

impl ObjectRule {
    /// The filter's description, in the plural when the filter's noun was
    /// authored plural ("face-down creatures your opponents control").
    fn subject_description(objects: &ObjectFilter) -> String {
        let singular = objects.description();
        // An authored "each" set quantifier ("Each creature you control with
        // toughness greater than its power ...", Tapestry Warden, Baldin).
        if objects.set_quantifier_surface() == Some(crate::effect::SetQuantifierSurface::Each)
            && !objects.has_plural_object_noun_surface()
        {
            if singular.starts_with("each ") {
                return singular;
            }
            let bare = singular
                .strip_prefix("a ")
                .or_else(|| singular.strip_prefix("an "))
                .unwrap_or(&singular);
            return format!("each {bare}");
        }
        if !objects.has_plural_object_noun_surface() {
            return singular;
        }
        let bare = singular
            .strip_prefix("a ")
            .or_else(|| singular.strip_prefix("an "))
            .unwrap_or(&singular);
        let bare = bare
            .replace(" an opponent controls", " your opponents control")
            .replace(" a player controls", " players control");
        const NOUNS: &[&str] = &[
            "creature", "permanent", "artifact", "land", "token", "planeswalker",
            "enchantment", "battle",
        ];
        let mut words = bare.split(' ').map(str::to_string).collect::<Vec<_>>();
        if let Some(word) = words.iter_mut().find(|word| NOUNS.contains(&word.as_str())) {
            word.push('s');
        }
        words.join(" ")
    }

    /// The Oracle-style rule sentence (without terminal punctuation) for this
    /// rule applied to `objects`, derived from the filter's own description.
    pub fn describe(&self, objects: &ObjectFilter) -> String {
        let subject = Self::subject_description(objects);
        let lower = subject.to_ascii_lowercase();
        let singular_head = ["each ", "another ", "a ", "an ", "target ", "enchanted ", "equipped ", "this ", "that "]
            .iter()
            .any(|prefix| lower.starts_with(prefix));
        let plural = !singular_head
            && lower
                .split(|c: char| !c.is_ascii_alphanumeric() && c != '-')
                .any(|word| {
                    matches!(
                        word,
                        "creatures" | "permanents" | "artifacts" | "lands" | "tokens"
                            | "planeswalkers" | "enchantments" | "battles"
                    )
                });
        let bare = subject
            .strip_prefix("a ")
            .or_else(|| subject.strip_prefix("an "))
            .unwrap_or(&subject);
        match self {
            Self::AssignsCombatDamageUsingToughness => {
                if plural {
                    format!("{subject} assign combat damage equal to their toughness rather than their power")
                } else {
                    format!("{subject} assigns combat damage equal to its toughness rather than its power")
                }
            }
            Self::StationsUsingToughness => {
                if plural {
                    format!("{subject} station permanents using their toughness rather than their power")
                } else {
                    format!("{subject} stations permanents using its toughness rather than its power")
                }
            }
            Self::MayAssignCombatDamageAsThoughUnblocked => {
                // "For each non-Human creature you control, you may have that
                // creature assign its combat damage as though it weren't
                // blocked" (Zilortha): a per-creature option.
                if !plural && !singular_head || lower.starts_with("a ") || lower.starts_with("an ") {
                    format!(
                        "for each {bare}, you may have that creature assign its combat damage as though it weren't blocked"
                    )
                } else if plural {
                    format!("you may have {subject} assign their combat damage as though they weren't blocked")
                } else {
                    format!("you may have {subject} assign its combat damage as though it weren't blocked")
                }
            }
            Self::LegendRuleDoesntApply => {
                format!("the \"legend rule\" doesn't apply to {}", if plural { subject.clone() } else { bare.to_string() })
            }
            Self::FaceDownVisibleTo(players) => {
                let who = match players {
                    PlayerFilter::You => "you".to_string(),
                    other => other.description(),
                };
                format!("{who} may look at {subject} any time")
            }
            Self::CantBeBeamedUp => format!("{subject} can't be beamed up"),
            Self::CantAttackPlayersWithLife { comparison, threshold } => {
                use crate::ValueComparisonOperator as Op;
                let amount=match comparison {
                    Op::GreaterThan=>format!("more than {threshold}"),
                    Op::GreaterThanOrEqual=>format!("{threshold} or more"),
                    Op::Equal=>format!("exactly {threshold}"),
                    Op::LessThan=>format!("less than {threshold}"),
                    Op::LessThanOrEqual=>format!("{threshold} or less"),
                    Op::NotEqual=>format!("a life total other than {threshold}"),
                };
                format!("{subject} can't attack players with {amount} life")
            }
        }
    }
}

/// Which attacks an [`AttackTaxRule`] taxes, relative to the rule's
/// controller (CR 508.1g-h).
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, TagKeyWalk)]
pub enum AttackTaxDefenders {
    /// "can't attack you unless ..."
    #[default]
    Controller,
    /// "can't attack you or planeswalkers you control unless ..."
    ControllerOrPlaneswalkers,
    /// "can't attack planeswalkers you control unless ..."
    ControllerPlaneswalkers,
    /// "creatures can't attack unless ...": every attack, whoever is attacked.
    Anyone,
}

/// The per-attacker payment of a resolving effect's attack tax. Each matching
/// attacker costs its controller `mana_per_attacker` generic mana and
/// `life_per_attacker` life. A variable amount ({X}) is fixed when the
/// effect resolves (CR 107.3, 611.2a).
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, TagKeyWalk, Hash)]
pub struct AttackTaxRule {
    pub attackers: ObjectFilter,
    pub defenders: AttackTaxDefenders,
    pub mana_per_attacker: Value,
    pub life_per_attacker: u32,
}

impl AttackTaxRule {
    /// Whether an attack on a target of this kind is taxed by a rule whose
    /// controller is `rule_controller`, given the attacked target's defending
    /// player and whether the target is a planeswalker.
    pub fn taxes_attack(
        &self,
        rule_controller: PlayerId,
        defending_player: PlayerId,
        target_is_player: bool,
        target_is_planeswalker: bool,
    ) -> bool {
        match self.defenders {
            AttackTaxDefenders::Anyone => true,
            AttackTaxDefenders::Controller => {
                defending_player == rule_controller && target_is_player
            }
            AttackTaxDefenders::ControllerOrPlaneswalkers => {
                defending_player == rule_controller
                    && (target_is_player || target_is_planeswalker)
            }
            AttackTaxDefenders::ControllerPlaneswalkers => {
                defending_player == rule_controller && target_is_planeswalker
            }
        }
    }
}

/// How mana may be spent relative to its produced type.
///
/// "Any color" permits mana to satisfy any colored symbol, but does not let
/// colored mana satisfy a colorless `{C}` symbol. "Any type" includes
/// colorless, so it permits either conversion.
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default, TagKeyWalk)]
pub enum ManaSpendMode {
    #[default]
    Normal,
    AnyColor,
    AnyType,
    /// "You may spend colorless mana as though it were mana of any color"
    /// (CR 609.4b): only colorless mana converts; colored mana is spent
    /// normally. Appended so earlier variant indices stay stable.
    ColorlessAsAnyColor,
}

impl ManaSpendMode {
    pub fn is_normal(&self) -> bool { *self == Self::Normal }

    /// True when every mana symbol may be spent as any color.
    pub fn allows_any_color(self) -> bool {
        matches!(self, Self::AnyColor | Self::AnyType)
    }

    pub fn allows_any_type(self) -> bool {
        self == Self::AnyType
    }

    /// The one mana symbol this mode lets be spent as any color, when the
    /// conversion is restricted to a single symbol.
    pub fn any_color_mana_symbol(self) -> Option<crate::ManaSymbol> {
        (self == Self::ColorlessAsAnyColor).then_some(crate::ManaSymbol::Colorless)
    }

    /// The broadest of two permissions. A restricted single-symbol
    /// conversion is subsumed by either unrestricted mode.
    pub fn combine(self, other: Self) -> Self {
        match (self, other) {
            (Self::Normal, mode) | (mode, Self::Normal) => mode,
            (Self::AnyType, _) | (_, Self::AnyType) => Self::AnyType,
            (Self::AnyColor, _) | (_, Self::AnyColor) => Self::AnyColor,
            (Self::ColorlessAsAnyColor, Self::ColorlessAsAnyColor) => Self::ColorlessAsAnyColor,
        }
    }
}

impl From<bool> for ManaSpendMode {
    fn from(allow_any_color: bool) -> Self {
        if allow_any_color {
            Self::AnyColor
        } else {
            Self::Normal
        }
    }
}

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, TagKeyWalk, Hash)]
pub struct ManaSpendPermission {
    pub player: PlayerFilter,
    pub scope: ManaSpendScope,
    pub mode: ManaSpendMode,
    pub mana_source_filter: Option<ObjectFilter>,
    pub any_color_mana_symbol: Option<ManaSymbol>,
    pub other_mana_only_as_colorless: bool,
    /// "You may spend white mana as though it were red mana" (Sunglasses of
    /// Urza): mana of the first symbol may pay pips of the second (CR 609.4b).
    /// Appended for wire stability.
    #[cfg_attr(feature = "serde", serde(default))]
    pub mana_symbol_as: Option<(ManaSymbol, ManaSymbol)>,
    /// Ignore only an activation's minimum actual-color spending rule, and
    /// only when its frozen original program has this explicit designation.
    /// This permission does not convert mana or change colored pips.
    #[cfg_attr(feature = "serde", serde(default, skip_serializing_if = "Option::is_none"))]
    pub ignore_minimum_colors_for_designation: Option<String>,
}

impl ManaSpendPermission {
    pub fn any_color(player: PlayerFilter) -> Self {
        Self {
            player,
            scope: ManaSpendScope::AllCosts,
            mode: ManaSpendMode::AnyColor,
            mana_source_filter: None,
            any_color_mana_symbol: None,
            mana_symbol_as: None,
            ignore_minimum_colors_for_designation: None,
            other_mana_only_as_colorless: false,
        }
    }

    pub fn mana_symbol_as_any_color_other_as_colorless(
        player: PlayerFilter,
        symbol: ManaSymbol,
    ) -> Self {
        Self {
            player,
            scope: ManaSpendScope::AllCosts,
            mode: ManaSpendMode::Normal,
            mana_source_filter: None,
            any_color_mana_symbol: Some(symbol),
            other_mana_only_as_colorless: true,
            mana_symbol_as: None,
            ignore_minimum_colors_for_designation: None,
        }
    }

    pub fn mana_symbol_as(player: PlayerFilter, symbol: ManaSymbol, as_symbol: ManaSymbol) -> Self {
        Self {
            player,
            scope: ManaSpendScope::AllCosts,
            mode: ManaSpendMode::Normal,
            mana_source_filter: None,
            any_color_mana_symbol: None,
            other_mana_only_as_colorless: false,
            mana_symbol_as: Some((symbol, as_symbol)),
            ignore_minimum_colors_for_designation: None,
        }
    }

    /// "... to pay the activation costs of [<objects>'] <kind> abilities".
    pub fn any_color_for_ability_kind_activation(
        player: PlayerFilter,
        filter: ObjectFilter,
        kind: ActivatedAbilityKindSelector,
    ) -> Self {
        Self {
            scope: ManaSpendScope::ActivationCostsOfAbilityKind { filter, kind },
            ..Self::any_color_for_activation(player, ObjectFilter::source())
        }
    }

    pub fn any_color_for_activation(player: PlayerFilter, filter: ObjectFilter) -> Self {
        Self {
            player,
            scope: ManaSpendScope::ActivationCostsOf(filter),
            mode: ManaSpendMode::AnyColor,
            mana_source_filter: None,
            any_color_mana_symbol: None,
            mana_symbol_as: None,
            ignore_minimum_colors_for_designation: None,
            other_mana_only_as_colorless: false,
        }
    }

    pub fn any_color_for_casting_stable_ids(
        player: PlayerFilter,
        stable_ids: Vec<StableId>,
    ) -> Self {
        Self {
            player,
            scope: ManaSpendScope::CastingSpellsWithStableIds(stable_ids),
            mode: ManaSpendMode::AnyColor,
            mana_source_filter: None,
            any_color_mana_symbol: None,
            mana_symbol_as: None,
            ignore_minimum_colors_for_designation: None,
            other_mana_only_as_colorless: false,
        }
    }

    pub fn any_color_for_casting_matching(player: PlayerFilter, filter: ObjectFilter) -> Self {
        Self {
            player,
            scope: ManaSpendScope::CastingSpellsMatching(filter),
            mode: ManaSpendMode::AnyColor,
            mana_source_filter: None,
            any_color_mana_symbol: None,
            mana_symbol_as: None,
            ignore_minimum_colors_for_designation: None,
            other_mana_only_as_colorless: false,
        }
    }

    pub fn any_color_from_sources_for_casting_matching(
        player: PlayerFilter,
        filter: ObjectFilter,
        mana_source_filter: ObjectFilter,
    ) -> Self {
        Self {
            player,
            scope: ManaSpendScope::CastingSpellsMatching(filter),
            mode: ManaSpendMode::AnyColor,
            mana_source_filter: Some(mana_source_filter),
            any_color_mana_symbol: None,
            mana_symbol_as: None,
            ignore_minimum_colors_for_designation: None,
            other_mana_only_as_colorless: false,
        }
    }

    pub fn with_mana_source_filter(mut self, filter: ObjectFilter) -> Self {
        self.mana_source_filter = Some(filter);
        self
    }

    pub fn any_type_for_casting_stable_ids(
        player: PlayerFilter,
        stable_ids: Vec<StableId>,
    ) -> Self {
        Self {
            player,
            scope: ManaSpendScope::CastingSpellsWithStableIds(stable_ids),
            mode: ManaSpendMode::AnyType,
            mana_source_filter: None,
            any_color_mana_symbol: None,
            mana_symbol_as: None,
            ignore_minimum_colors_for_designation: None,
            other_mana_only_as_colorless: false,
        }
    }

    pub fn for_one_spell_cast(player: PlayerFilter, mode: ManaSpendMode) -> Self {
        Self {
            player,
            scope: ManaSpendScope::OneSpellCast,
            mode,
            mana_source_filter: None,
            any_color_mana_symbol: None,
            mana_symbol_as: None,
            ignore_minimum_colors_for_designation: None,
            other_mana_only_as_colorless: false,
        }
    }

    pub fn any_type_for_casting_matching(player: PlayerFilter, filter: ObjectFilter) -> Self {
        Self {
            player,
            scope: ManaSpendScope::CastingSpellsMatching(filter),
            mode: ManaSpendMode::AnyType,
            mana_source_filter: None,
            any_color_mana_symbol: None,
            mana_symbol_as: None,
            ignore_minimum_colors_for_designation: None,
            other_mana_only_as_colorless: false,
        }
    }
}

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, TagKeyWalk, Hash)]
pub enum ManaSpendScope {
    AllCosts,
    ActivationCostsOf(ObjectFilter),
    CastingSpellsWithStableIds(Vec<StableId>),
    CastingSpellsMatching(ObjectFilter),
    /// "For one spell this turn, you may spend mana as though ... to pay that
    /// spell's mana cost" (North Star): applies to the permission
    /// controller's spell casts and is used up by the first spell that player
    /// finishes casting. Appended for wire stability.
    OneSpellCast,
    /// "to pay the activation costs of equip abilities" / "of loyalty
    /// abilities [of <objects>]": activations of that kind of ability whose
    /// source matches `filter`. Appended for wire stability.
    ActivationCostsOfAbilityKind {
        filter: ObjectFilter,
        kind: ActivatedAbilityKindSelector,
    },
}

/// The kind of activated ability a [`ManaSpendScope::ActivationCostsOfAbilityKind`]
/// permission covers.
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, TagKeyWalk)]
pub enum ActivatedAbilityKindSelector {
    /// A keyword ability ("equip abilities", "boast abilities").
    Keyword(crate::ActivatedAbilityKeyword),
    /// A planeswalker's loyalty abilities (CR 606).
    Loyalty,
}

impl Restriction {
    pub fn additional_land_plays(filter: PlayerFilter, count: u32) -> Self {
        Self::AdditionalLandPlays(filter, count)
    }

    pub fn no_maximum_hand_size(filter: PlayerFilter) -> Self {
        Self::NoMaximumHandSize(filter)
    }

    pub fn reduce_maximum_hand_size(filter: PlayerFilter, amount: u32) -> Self {
        Self::ReduceMaximumHandSize(filter, amount)
    }

    pub fn gain_life(filter: PlayerFilter) -> Self {
        Self::GainLife(filter)
    }

    pub fn lose_unspent_mana(filter: PlayerFilter, color: Option<crate::color::Color>) -> Self {
        Self::LoseUnspentMana(filter, color)
    }

    pub fn search_libraries(filter: PlayerFilter) -> Self {
        Self::SearchLibraries(filter)
    }

    pub fn cast_spells(filter: PlayerFilter) -> Self {
        Self::cast_spells_matching(filter, ObjectFilter::default())
    }

    pub fn activate_non_mana_abilities(filter: PlayerFilter) -> Self {
        Self::ActivateNonManaAbilities(filter)
    }

    pub fn activate_non_mana_non_loyalty_abilities(filter: PlayerFilter) -> Self {
        Self::ActivateNonManaNonLoyaltyAbilities(filter)
    }

    pub fn damage_as_though_infect(filter: PlayerFilter) -> Self {
        Self::DamageAsThoughInfect(filter)
    }

    pub fn activate_abilities_of(filter: ObjectFilter) -> Self {
        Self::ActivateAbilitiesOf(filter)
    }

    pub fn activate_tap_abilities_of(filter: ObjectFilter) -> Self {
        Self::ActivateTapAbilitiesOf(filter)
    }

    pub fn activate_non_mana_abilities_of(filter: ObjectFilter) -> Self {
        Self::ActivateNonManaAbilitiesOf(filter)
    }

    pub fn cast_spells_matching(filter: PlayerFilter, spell_filter: ObjectFilter) -> Self {
        Self::CastSpellsMatching(filter, spell_filter)
    }

    pub fn cast_spells_only_as_sorcery(filter: PlayerFilter) -> Self {
        Self::CastSpellsOnlyAsSorcery(filter)
    }

    pub fn cast_creature_spells(filter: PlayerFilter) -> Self {
        Self::cast_spells_matching(
            filter,
            ObjectFilter::default().with_type(crate::CardType::Creature),
        )
    }

    pub fn cast_more_than_one_spell_each_turn_matching(
        filter: PlayerFilter,
        spell_filter: ObjectFilter,
    ) -> Self {
        Self::CastMoreThanOneSpellEachTurn(filter, spell_filter)
    }

    pub fn cast_more_than_one_spell_each_turn(filter: PlayerFilter) -> Self {
        Self::cast_more_than_one_spell_each_turn_matching(filter, ObjectFilter::default())
    }

    pub fn cast_more_than_one_noncreature_spell_each_turn(filter: PlayerFilter) -> Self {
        Self::cast_more_than_one_spell_each_turn_matching(
            filter,
            ObjectFilter::default().without_type(crate::CardType::Creature),
        )
    }

    pub fn cast_more_than_one_nonartifact_spell_each_turn(filter: PlayerFilter) -> Self {
        Self::cast_more_than_one_spell_each_turn_matching(
            filter,
            ObjectFilter::default().without_type(crate::CardType::Artifact),
        )
    }

    pub fn cast_more_than_one_nonphyrexian_spell_each_turn(filter: PlayerFilter) -> Self {
        Self::cast_more_than_one_spell_each_turn_matching(
            filter,
            ObjectFilter::default().without_subtype(crate::Subtype::Phyrexian),
        )
    }

    pub fn draw_cards(filter: PlayerFilter) -> Self {
        Self::DrawCards(filter)
    }

    pub fn draw_extra_cards(filter: PlayerFilter) -> Self {
        Self::DrawExtraCards(filter)
    }

    pub fn poison_counters(filter: PlayerFilter) -> Self {
        Self::PoisonCounters(filter)
    }

    pub fn get_counters(filter: PlayerFilter) -> Self {
        Self::GetCounters(filter)
    }

    pub fn radiation_gains_life(filter: PlayerFilter) -> Self {
        Self::RadiationGainsLife(filter)
    }

    pub fn lose_life(filter: PlayerFilter) -> Self {
        Self::LoseLife(filter)
    }

    pub fn damage_cause_life_loss(filter: PlayerFilter) -> Self {
        Self::DamageCauseLifeLoss(filter)
    }

    pub fn damage_reduce_life_below_one(filter: PlayerFilter) -> Self {
        Self::DamageReduceLifeBelowOne(filter)
    }

    /// The life floor at `floor`; a floor of 1 keeps the Worship form.
    pub fn damage_reduce_life_below(player: PlayerFilter, floor: u32) -> Self {
        if floor == 1 {
            Self::DamageReduceLifeBelowOne(player)
        } else {
            Self::DamageReduceLifeBelow { player, floor }
        }
    }

    pub fn change_life_total(filter: PlayerFilter) -> Self {
        Self::ChangeLifeTotal(filter)
    }

    pub fn lose_game(filter: PlayerFilter) -> Self {
        Self::LoseGame(filter)
    }

    pub fn win_game(filter: PlayerFilter) -> Self {
        Self::WinGame(filter)
    }

    pub fn become_monarch(filter: PlayerFilter) -> Self {
        Self::BecomeMonarch(filter)
    }

    pub fn prevent_damage() -> Self {
        Self::PreventDamage
    }

    pub fn all_damage_as_though_wither() -> Self {
        Self::AllDamageAsThoughWither
    }

    pub fn attack(filter: ObjectFilter) -> Self {
        Self::Attack(filter)
    }

    pub fn attack_player_or_planeswalkers_controlled_by(
        attackers: ObjectFilter,
        player: PlayerFilter,
    ) -> Self {
        Self::AttackPlayerOrPlaneswalkersControlledBy { attackers, player }
    }

    pub fn attack_player(attackers: ObjectFilter, player: PlayerFilter) -> Self {
        Self::AttackPlayer { attackers, player }
    }

    pub fn attack_player_or_permanents_controlled_by(
        attackers: ObjectFilter,
        player: PlayerFilter,
    ) -> Self {
        Self::AttackPlayerOrPermanentsControlledBy { attackers, player }
    }

    pub fn object_rule(objects: ObjectFilter, rule: ObjectRule) -> Self {
        Self::ObjectRule { objects, rule }
    }

    pub fn attack_you_unless_controller_pays_per_attacker(
        generic_mana: u32,
        covers_planeswalkers: bool,
    ) -> Self {
        Self::AttackYouUnlessControllerPaysPerAttacker(generic_mana, covers_planeswalkers)
    }

    pub fn attack_alone(filter: ObjectFilter) -> Self {
        Self::AttackAlone(filter)
    }

    pub fn attack_only_alone(filter: ObjectFilter) -> Self {
        Self::AttackOnlyAlone(filter)
    }

    pub fn attack_only_nearest_opponent_in_chosen_direction(attackers: ObjectFilter) -> Self {
        Self::AttackOnlyNearestOpponentInChosenDirection { attackers }
    }

    pub fn block(filter: ObjectFilter) -> Self {
        Self::Block(filter)
    }

    pub fn block_specific_attacker(blockers: ObjectFilter, attacker: ObjectFilter) -> Self {
        Self::BlockSpecificAttacker { blockers, attacker }
    }

    pub fn must_block_specific_attacker(blockers: ObjectFilter, attacker: ObjectFilter) -> Self {
        Self::MustBlockSpecificAttacker { blockers, attacker }
    }

    pub fn must_block(filter: ObjectFilter) -> Self {
        Self::MustBlock(filter)
    }

    pub fn must_attack(filter: ObjectFilter) -> Self {
        Self::MustAttack(filter)
    }

    pub fn must_attack_player(attackers: ObjectFilter, player: PlayerFilter) -> Self {
        Self::MustAttackPlayer { attackers, player }
    }

    pub fn must_attack_permanents(attackers: ObjectFilter, permanents: ObjectFilter) -> Self {
        Self::MustAttackPermanents {
            attackers,
            permanents,
        }
    }

    pub fn must_be_blocked(filter: ObjectFilter) -> Self {
        Self::MustBeBlocked(filter)
    }

    pub fn must_be_blocked_by_at_least(attacker: ObjectFilter, minimum: usize) -> Self {
        Self::MustBeBlockedByAtLeast { attacker, minimum }
    }

    pub fn activate_keyword_abilities_of(
        filter: ObjectFilter,
        keyword: crate::ActivatedAbilityKeyword,
    ) -> Self {
        Self::ActivateKeywordAbilitiesOf { filter, keyword }
    }

    pub fn block_alone(filter: ObjectFilter) -> Self {
        Self::BlockAlone(filter)
    }

    pub fn untap(filter: ObjectFilter) -> Self {
        Self::Untap(filter)
    }

    pub fn become_untapped(filter: ObjectFilter) -> Self {
        Self::BecomeUntapped(filter)
    }

    pub fn attack_block_or_crew(filter: ObjectFilter) -> Self {
        Self::AttackBlockOrCrew(filter)
    }

    pub fn be_attached_by_new(hosts: ObjectFilter, attachments: ObjectFilter) -> Self { Self::BeAttachedByNew(hosts, attachments) }
    pub fn gain_control(objects: ObjectFilter, players: PlayerFilter) -> Self { Self::GainControl(objects, players) }

    pub fn be_attached_by(hosts: ObjectFilter, attachments: ObjectFilter) -> Self {
        Self::BeAttachedBy(hosts, attachments)
    }

    pub fn attack_tax(rule: AttackTaxRule) -> Self {
        Self::AttackTax(rule)
    }

    pub fn attack_permanents(attackers: ObjectFilter, permanents: ObjectFilter) -> Self {
        Self::AttackPermanents {
            attackers,
            permanents,
        }
    }

    pub fn activate_abilities(player: PlayerFilter) -> Self {
        Self::ActivateAbilities(player)
    }

    pub fn draw_from_bottom(player: PlayerFilter) -> Self {
        Self::DrawFromBottom(player)
    }

    pub fn cast_more_than_n_spells_each_turn(
        player: PlayerFilter,
        spells: ObjectFilter,
        maximum: u32,
    ) -> Self {
        Self::CastMoreThanNSpellsEachTurn {
            player,
            spells,
            maximum,
            beyond_spells_already_cast: false,
        }
    }

    /// "[player] can cast only N more [matching] spells this turn" (Irencrag
    /// Feat), counted from when the restriction is created.
    pub fn cast_only_n_more_spells(player: PlayerFilter, spells: ObjectFilter, more: u32) -> Self {
        Self::CastMoreThanNSpellsEachTurn {
            player,
            spells,
            maximum: more,
            beyond_spells_already_cast: true,
        }
    }

    pub fn block_with_more_than(player: PlayerFilter, maximum: usize) -> Self {
        Self::BlockWithMoreThan { player, maximum }
    }

    pub fn venture_more_than_once_each_turn(player: PlayerFilter) -> Self {
        Self::VentureMoreThanOnceEachTurn(player)
    }

    pub fn be_blocked(filter: ObjectFilter) -> Self {
        Self::BeBlocked(filter)
    }

    pub fn be_destroyed(filter: ObjectFilter) -> Self {
        Self::BeDestroyed(filter)
    }

    pub fn be_regenerated(filter: ObjectFilter) -> Self {
        Self::BeRegenerated(filter)
    }

    pub fn be_sacrificed(filter: ObjectFilter) -> Self {
        Self::BeSacrificed(filter)
    }

    pub fn have_counters_placed(filter: ObjectFilter) -> Self {
        Self::HaveCountersPlaced(filter)
    }

    pub fn have_counter_type_placed(
        filter: ObjectFilter,
        counter_type: crate::counter::CounterType,
    ) -> Self {
        Self::HaveCounterTypePlaced(filter, counter_type)
    }

    pub fn have_counter_type_removed(
        filter: ObjectFilter,
        counter_type: crate::counter::CounterType,
    ) -> Self {
        Self::HaveCounterTypeRemoved(filter, counter_type)
    }

    pub fn be_targeted(filter: ObjectFilter) -> Self {
        Self::BeTargeted(filter)
    }

    pub fn be_targeted_from(filter: ObjectFilter, source_filter: ObjectFilter) -> Self {
        Self::BeTargetedFrom(filter, source_filter)
    }

    pub fn be_targeted_by_requirements_limited_to(
        filter: ObjectFilter,
        requirement_scope: ObjectFilter,
    ) -> Self {
        Self::BeTargetedByRequirementsLimitedTo(filter, requirement_scope)
    }

    pub fn be_targeted_player(filter: PlayerFilter) -> Self {
        Self::BeTargetedPlayer(filter)
    }

    pub fn be_targeted_player_from(player: PlayerFilter, source_filter: ObjectFilter) -> Self {
        Self::BeTargetedPlayerFrom(player, source_filter)
    }

    pub fn player_hexproof_from(player: PlayerFilter, source_filter: ObjectFilter) -> Self {
        Self::PlayerHexproofFrom(player, source_filter)
    }

    pub fn be_countered_from(filter: ObjectFilter, source_filter: ObjectFilter) -> Self {
        Self::BeCounteredFrom(filter, source_filter)
    }

    pub fn be_countered(filter: ObjectFilter) -> Self {
        Self::BeCountered(filter)
    }

    pub fn turn_face_up(filter: ObjectFilter) -> Self {
        Self::TurnFaceUp(filter)
    }

    pub fn transform(filter: ObjectFilter) -> Self {
        Self::Transform(filter)
    }

    pub fn phase_out(filter: ObjectFilter) -> Self {
        Self::PhaseOut(filter)
    }

    pub fn phase_in(filter: ObjectFilter) -> Self {
        Self::PhaseIn(filter)
    }

    pub fn attack_or_block(filter: ObjectFilter) -> Self {
        Self::AttackOrBlock(filter)
    }

    pub fn enter_battlefield(filter: ObjectFilter) -> Self {
        Self::EnterBattlefield(filter)
    }

    pub fn attack_or_block_alone(filter: ObjectFilter) -> Self {
        Self::AttackOrBlockAlone(filter)
    }
}

/// Oracle-facing wording for a typed counter threshold on the source.
///
/// This does not affect condition evaluation. It preserves whether the text
/// described the source as having counters or used an existential
/// "there are ... counters on ..." clause, including that clause's source
/// reference.
/// Oracle-facing surface of a source power threshold: "this creature has
/// power 7 or greater" (Cloud, Ex-SOLDIER) or "this creature's power is 5 or
/// greater" (Cyclonus, the Saboteur). Evaluation ignores it.
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, TagKeyWalk, Hash)]
pub enum SourcePowerThresholdSurface {
    #[default]
    Has,
    Possessive,
    /// "this creature's power is N or more" (Lesser Werewolf) rather than
    /// the usual "or greater".
    PossessiveOrMore,
}

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, Eq, Default, TagKeyWalk, Hash)]
pub enum SourceCounterThresholdSurface {
    #[default]
    SourceHas,
    /// The source text explicitly used "one or more ... counters" rather
    /// than the semantically equivalent indefinite singular "a ... counter".
    SourceHasOneOrMore,
    ThereAreOn(SourceReferenceSurface),
}

/// Oracle-facing word order for a permanent that left the battlefield after
/// being controlled by the condition's controller.
///
/// Both variants have identical event-history semantics. This only preserves
/// whether Oracle used "left ... under your control" or "you controlled left".
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, TagKeyWalk, Hash)]
pub enum PermanentLeftBattlefieldControlSurface {
    #[default]
    LeftUnderYourControl,
    YouControlledLeft,
}

/// Player-relative casting conditions under CR 109.5 and 601.2a.
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, TagKeyWalk, Hash)]
pub struct CastOriginCondition {
    pub zone: Zone,
    pub your_zone: bool,
    pub by_you: bool,
    pub outside_zone: bool,
    pub triggering_object: bool,
}

/// Typed predicates that depend on a triggering event, the current combat, or
/// the current/immediately previous turn's event history. These are grouped
/// under one condition family so intervening-if clauses can retain actor,
/// origin-zone, source-reference, and grouped-event semantics without falling
/// back to untyped text.
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq)]
#[expect(
    clippy::large_enum_variant,
    reason = "turn-history conditions preserve typed object filters inline"
)]
#[derive(TagKeyWalk, Hash)]
pub enum TurnHistoryCondition {
    ObjectAttackedDuringControllersLastTurn(ObjectFilter),
    SpellsCastLastTurnAtLeast(u32),
    SourceCrewedByAtLeast {
        count: u32,
        filter: ObjectFilter,
    },
    SourceWasCast {
        surface: SourceReferenceSurface,
    },
    SourceWasCastByController {
        surface: SourceReferenceSurface,
    },
    SourceWasKicked {
        surface: SourceReferenceSurface,
    },
    SourceEnteredBattlefieldThisTurn {
        surface: SourceReferenceSurface,
    },
    SourceAttackedThisTurn {
        surface: SourceReferenceSurface,
    },
    TriggeringObjectEnlistedThisCombat,
    TriggeringObjectWasCast,
    /// The triggering object's completed cast was performed by this ability's controller.
    TriggeringObjectWasCastByController,
    TriggeringObjectWasCastFromZone(Zone),
    PlayerPlayedLandThisTurn(PlayerFilter),
    /// "<player> activated a loyalty ability (of a planeswalker) this turn"
    /// (The Chain Veil).
    PlayerActivatedLoyaltyAbilityThisTurn(PlayerFilter),
    TriggeringObjectDied,
    PlayerPlayedCardFromZoneThisTurn {
        player: PlayerFilter,
        zone: Zone,
    },
    PlayerCastSpellFromZoneThisTurn {
        player: PlayerFilter,
        zone: Zone,
    },
    PlayerActivatedAbilityOfCardInZoneThisTurn {
        player: PlayerFilter,
        zone: Zone,
    },
    PlayerVisitedAttractionThisTurn(PlayerFilter),
    TriggeringPlayerAttackedControllerLastTurn,
    PlayerLostLifeLastTurn(PlayerFilter),
    /// "an opponent was dealt noncombat damage last turn" (Command the
    /// Stage): the previous turn (CR 500.1), whoever its active player was.
    PlayerWasDealtNoncombatDamageLastTurn(PlayerFilter),
    /// "you haven't been dealt combat damage since your last turn" (Marchesa,
    /// Resolute Monarch): any turn after the player's most recent completed
    /// turn, including the current one so far.
    PlayerWasDealtCombatDamageSinceTheirLastTurn(PlayerFilter),
    /// "you haven't begun an extra turn this game" (H.M.S. Bounty): the
    /// player has begun at least one extra turn (CR 500.7) this game.
    PlayerHasBegunExtraTurnThisGame(PlayerFilter),
    TriggeringPlayersTurn {
        definite_player: bool,
    },
    ControllerTeamGainedLifeThisTurn,
    TriggeringObjectsNoneWereCastOrNoManaSpent,
    ManaFromSourceSpentOnTriggeringAction {
        source_filter: ObjectFilter,
    },
    AllPlayersLifeAtMost(i32),
    AnotherOpponentControlsPotentialTarget {
        filter: ObjectFilter,
    },
    TriggeringAttackerBlockers {
        required: ObjectFilter,
        required_count: u32,
        prohibited: ObjectFilter,
    },
    TriggeringAbilityIsManaAbility,
    /// Append-only. "if they were attacked this turn by an Assassin you
    /// controlled": the triggering event's player was attacked (directly,
    /// CR 506.3) this turn by a creature matching `attackers` as it existed
    /// when it attacked (Ramses, Assassin Lord).
    TriggeringPlayerWasAttackedThisTurnBy {
        attackers: ObjectFilter,
    },
    /// Append-only. "Whenever a basic land is tapped for mana of the chosen
    /// color" (Gauntlet of Power): the triggering mana event produced mana of
    /// the color chosen for this ability's source.
    TriggeringManaIncludesSourceChosenColor,
    /// Append-only. "if they didn't attack you that turn" (Faramir, Prince
    /// of Ithilien, at that player's end step): a creature the active player
    /// controlled was declared as an attacker against this condition's
    /// controller during the current turn (CR 508.1).
    ActivePlayerAttackedControllerThisTurn,
    /// Append-only. "if a player attacked you during their last turn"
    /// (Avenge): some other player declared an attacker against this
    /// condition's controller during that player's most recent turn.
    OpponentAttackedControllerDuringTheirLastTurn,
    /// Append-only. "If it entered from your library" (Fblthp, the Lost):
    /// the triggering battlefield entry moved the object from this zone.
    TriggeringObjectEnteredFromZone(Zone),
    /// Append-only. "When you sacrifice this creature while casting a spell
    /// with emerge" (Foul Emissary): the triggering sacrifice paid the emerge
    /// cost of the spell being cast (CR 702.119a).
    TriggeringSacrificePaidEmergeCost,
    /// Append-only. "Whenever you tap a land for {C}" (Ultima, Origin of
    /// Oblivion; Forsaken Monument): the triggering mana event produced this
    /// mana symbol.
    TriggeringManaIncludesSymbol(crate::mana::ManaSymbol),
    /// Append-only. "if that creature shares a color with the mana that land
    /// produced" (C.A.M.P.): the tagged object shares a color with the mana
    /// produced by the triggering mana event. `subject` and `producer` are
    /// presentation-only authored references.
    TaggedObjectSharesColorWithTriggeringMana {
        tag: crate::tag::TagKey,
        subject: String,
        producer: String,
    },
    /// Append-only. "if it was cast using \"relocate\"": the triggering
    /// object's cast receipt records the named custom price.
    TriggeringObjectPaidCustomKeyword(String),
    /// Append-only. "as long as it entered from a graveyard this turn": the
    /// source's current incarnation entered the battlefield from that zone
    /// during this turn (CR 400.7: a later zone change is a new object).
    SourceEnteredFromZoneThisTurn(Zone),
    /// Append-only. "... or was cast from a graveyard this turn": the source
    /// object was cast from that zone during this turn.
    SourceWasCastFromZoneThisTurn(Zone),
    /// Append-only. "if it was revived": the source object is one of the
    /// objects a completed custom named action (here "revive") was performed
    /// with this turn.
    SourceWasNamedActionObjectThisTurn(String),
    /// Append-only. "if it was cast for its emerge cost": the triggering
    /// object's cast receipt records the named alternative cost.
    TriggeringObjectPaidLabel(OptionalCostRef),
    CastFromZone(CastOriginCondition),
}

/// Selects which captured representation of a tagged object is used when a
/// player's relationship to that object is tested.
///
/// Most "this way" predicates inspect the current object when it still exists
/// and fall back to its captured snapshot after it ceases to exist. Past-tense
/// control predicates such as "if you controlled that permanent" must instead
/// inspect the snapshot even when the moved object still exists in its new
/// zone.
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, TagKeyWalk, Hash)]
pub enum TaggedObjectMatchMode {
    #[default]
    CurrentOrLastKnown,
    LastKnown,
}

/// A condition vocabulary that can say "both of these".
///
/// Static abilities accumulate conditions as more of a line is recognized, so
/// whatever vocabulary a phase speaks has to be able to conjoin two of them.
pub trait ConditionConjunction: Sized {
    fn and(self, other: Self) -> Self;
}

impl ConditionConjunction for Condition {
    fn and(self, other: Self) -> Self {
        Condition::And(Box::new(self), Box::new(other))
    }
}

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, TagKeyWalk, Hash)]
pub enum Condition {
    YouControl(ObjectFilter),
    OpponentControls(ObjectFilter),
    PlayerControls {
        player: PlayerFilter,
        filter: ObjectFilter,
    },
    PlayerHasAtLeast {
        player: PlayerFilter,
        filter: ObjectFilter,
        count: u32,
    },
    PlayerControlsBasicLandTypesAmongLandsOrMore {
        player: PlayerFilter,
        count: u32,
    },
    PlayerControlsExactly {
        player: PlayerFilter,
        filter: ObjectFilter,
        count: u32,
    },
    PlayerHasAtLeastWithDifferentPowers {
        player: PlayerFilter,
        filter: ObjectFilter,
        count: u32,
    },
    PlayerControlsMost {
        player: PlayerFilter,
        filter: ObjectFilter,
    },
    PlayerControlsMoreThanEachOtherPlayer {
        player: PlayerFilter,
        filter: ObjectFilter,
    },
    PlayerControlsMoreThanYou {
        player: PlayerFilter,
        filter: ObjectFilter,
    },
    AnOpponentControlsMoreThanPlayer {
        player: PlayerFilter,
        filter: ObjectFilter,
    },
    AnOpponentHasFewerThanPlayer {
        player: PlayerFilter,
        filter: ObjectFilter,
    },
    PlayerLifeAtMostHalfStartingLifeTotal {
        player: PlayerFilter,
    },
    PlayerLifeLessThanHalfStartingLifeTotal {
        player: PlayerFilter,
    },
    PlayerHasLessLifeThanYou {
        player: PlayerFilter,
    },
    PlayerHasMoreLifeThanYou {
        player: PlayerFilter,
    },
    PlayerHasNoOpponentWithMoreLifeThan {
        player: PlayerFilter,
    },
    PlayerHasMoreLifeThanEachOtherPlayer {
        player: PlayerFilter,
    },
    PlayerIsMonarch {
        player: PlayerFilter,
    },
    PlayerHasInitiative {
        player: PlayerFilter,
    },
    PlayerHasCitysBlessing {
        player: PlayerFilter,
    },
    /// The player has an enduring story (Storied).
    PlayerHasEnduringStory {
        player: PlayerFilter,
    },
    SourceIsRingBearer {
        player: PlayerFilter,
    },
    PlayerRingTemptedThisGameOrMore {
        player: PlayerFilter,
        count: u32,
    },
    PlayerCommittedCrimeThisTurn {
        player: PlayerFilter,
    },
    PlayerRolledResultThisTurn {
        player: PlayerFilter,
        result: u32,
    },
    PlayerCompletedDungeon {
        player: PlayerFilter,
        dungeon_name: Option<String>,
    },
    /// A pregame draft record contains a card matching `filter` that the
    /// indicated player removed from the draft with the named card group.
    ///
    /// The filter remains the ordinary characteristic/ability filter so
    /// mechanics can ask about any reusable printed quality rather than a
    /// card-specific flag.
    PlayerRemovedDraftCardMatching {
        player: PlayerFilter,
        filter: ObjectFilter,
        with_cards_named: String,
    },
    LifeTotalOrLess(i32),
    LifeTotalOrGreater(i32),
    CardsInHandOrMore(i32),
    PlayerCardsInHandOrMore {
        player: PlayerFilter,
        count: i32,
    },
    PlayerCardsInHandOrFewer {
        player: PlayerFilter,
        count: i32,
    },
    PlayerCardsInHandAtTurnStartOrMore {
        player: PlayerFilter,
        count: i32,
    },
    PlayerCardsInHandAtTurnStartOrFewer {
        player: PlayerFilter,
        count: i32,
    },
    PlayerHasMoreCardsInHandThanYou {
        player: PlayerFilter,
    },
    PlayerHasMoreCardsInHandThanEachOtherPlayer {
        player: PlayerFilter,
    },
    PlayerHasPoisonCountersOrMore {
        player: PlayerFilter,
        count: u32,
    },
    PlayerHasCountersOrMore {
        player: PlayerFilter,
        counter_type: CounterType,
        count: u32,
    },
    YouHaveCardInHandMatching(ObjectFilter),
    /// The card on top of the controller's library (CR 401.1: the last
    /// object of the library sequence) matches the filter. Library-top
    /// changes mark continuous state dirty, so statics re-evaluate.
    TopCardOfYourLibraryMatches(ObjectFilter),
    YourTurn,
    /// The turn currently being played was created as an extra turn rather
    /// than reached through the normal turn order.
    CurrentTurnIsExtra,
    YourFirstTurnsOfTheGameOrFewer(u32),
    CreatureDiedThisTurn,
    CreatureDiedThisTurnOrMore(u32),
    CreatureDealtDamageBySourceDiedThisTurn {
        victim: ObjectFilter,
        damager: crate::DamagedBySource,
        count: u32,
    },
    CreatureCardPutIntoYourGraveyardThisTurn,
    CastSpellThisTurn,
    PlayerCastSpellsThisTurnOrMore {
        player: PlayerFilter,
        count: u32,
    },
    AttackedThisTurn,
    /// "you attacked with N or more creatures this turn"
    AttackedWithNOrMoreCreaturesThisTurn(u32),
    OpponentLostLifeThisTurn,
    AnyPlayerLostLifeThisTurnOrMore {
        count: u32,
    },
    OpponentWasDealtDamageThisTurn,
    /// An opponent was dealt at least this much damage this turn (Spinerock Knoll).
    OpponentWasDealtDamageThisTurnOrMore(u32),
    PermanentLeftBattlefieldThisTurn,
    NonlandPermanentLeftBattlefieldThisTurn,
    SpellWasWarpedThisTurn,
    PermanentLeftBattlefieldUnderYourControlThisTurn {
        surface: PermanentLeftBattlefieldControlSurface,
    },
    ObjectEnteredBattlefieldThisTurn(ObjectFilter),
    ObjectEnteredBattlefieldLastTurn(ObjectFilter),
    ObjectPutIntoGraveyardFromBattlefieldThisTurn(ObjectFilter),
    SourceWasCast,
    ThisSpellWasCastAtSorceryTiming,
    ThisSpellEscaped,
    ThisSpellWasCastFromZone(Zone),
    ThisSpellWasCastFromNonHand,
    PlayerTappedLandForManaThisTurn {
        player: PlayerFilter,
    },
    PlayerGainedLifeThisTurnOrMore {
        player: PlayerFilter,
        count: u32,
    },
    /// "you've paid or lost N or more {E} this turn" (Izzet Generatorium):
    /// energy counters that left the player this turn, by payment or loss.
    PlayerPaidOrLostEnergyThisTurnOrMore {
        player: PlayerFilter,
        count: u32,
    },
    PlayerHadLandEnterBattlefieldThisTurn {
        player: PlayerFilter,
    },
    /// The player descended this turn: one or more permanent cards were put
    /// into that player's graveyard from anywhere this turn.
    PlayerDescendedThisTurn {
        player: PlayerFilter,
    },
    ValueComparison {
        left: Value,
        operator: ValueComparisonOperator,
        right: Value,
    },
    /// The resolved integer value is a prime number. This stays value-based
    /// so control counts, hand sizes, counters, and future numeric sources can
    /// share one rules-correct predicate.
    ValueIsPrime(Value),
    NoSpellsWereCastLastTurn,
    SpellsWereCastLastTurnOrMore(u32),
    PlayerHasCardTypesInGraveyardOrMore {
        player: PlayerFilter,
        count: u32,
    },
    TargetIsTapped,
    TargetIsAttacking,
    TargetIsBlocked,
    TargetWasKicked,
    /// The first object target's recorded cast receipt includes this paid
    /// optional/alternative cost ("if that creature was cast for its warp
    /// cost"). Permanents keep the receipt of the spell they resolved from.
    TargetPaidLabel(OptionalCostRef),
    ThisSpellWasKicked,
    ThisSpellPaidLabel(OptionalCostRef),
    YouHaveFullParty,
    TargetSpellCastOrderThisTurn(u32),
    TargetSpellControllerIsPoisoned,
    TargetSpellManaSpentToCastAtLeast {
        amount: u32,
        symbol: Option<ManaSymbol>,
    },
    TriggeringSpellManaSpentToCastAtLeast {
        amount: u32,
        symbol: Option<ManaSymbol>,
    },
    ColoredManaSpentToCastThisSpellAtLeast(u32),
    TriggeringSpellColoredManaSpentToCastAtLeast(u32),
    /// The spell named by the triggering cast event was kicked ("Whenever you
    /// cast a spell, if that spell was kicked, ...").
    TriggeringSpellWasKicked,
    YouControlMoreCreaturesThanTargetSpellController,
    TargetHasGreatestPowerAmongCreatures,
    TargetManaValueLteColorsSpentToCastThisSpell,
    ItIsNight,
    FirstCombatPhaseOfTurn,
    /// "if it's the first end step of the turn" (Y'shtola Rhul): the current
    /// step is an end step and no earlier end step began this turn.
    FirstEndStepOfTurn,
    /// "the first upkeep each turn" (Paradox Haze): the current step is an
    /// upkeep and no earlier upkeep began this turn.
    FirstUpkeepStepOfTurn,
    /// "it's the second main phase of the turn": a main phase that is the
    /// turn's second (World at War's "after the second main phase").
    SecondMainPhaseOfTurn,
    /// This condition's controller is the active player and the game is in
    /// either a precombat or postcombat main phase.
    SourceControllersMainPhase,
    /// This condition's controller is the active player and the game is in
    /// the combat phase.
    SourceControllersCombatPhase,
    SourceControllersEndStep,
    /// "during your untap step": the source's controller is the active
    /// player and the game is in an untap step.
    SourceControllersUntapStep,
    /// "if this creature started the turn untapped": the source was an
    /// untapped permanent on the battlefield as the current turn began.
    SourceStartedTurnUntapped,
    SourceIsTapped,
    SourceIsSaddled,
    SourceCrewedByExactly {
        count: u32,
        filter: ObjectFilter,
    },
    SourceDevouredCreaturesOrMore(u32),
    SourceIsMonstrous,
    /// The source permanent has dealt damage since it last entered the
    /// battlefield ("as long as it hasn't dealt damage yet", Karakyk
    /// Guardian). A new object (CR 400.7) starts with no damage history.
    SourceHasDealtDamageSinceEntered,
    /// The source permanent has dealt combat damage since it last entered
    /// the battlefield ("as long as they haven't dealt combat damage yet",
    /// Ruric Thar).
    SourceHasDealtCombatDamageSinceEntered,
    SourceIsHarnessed,
    /// "if this creature isn't prepared" (Paradox Shaper): the source bears
    /// the prepared designation.
    SourceIsPrepared,
    SourceIsRenowned,
    SourceIsFaceDown,
    SourceMatches(ObjectFilter),
    /// The battlefield object this Aura or Equipment source is attached to
    /// matches the filter.
    AttachedToSourceMatches(ObjectFilter),
    /// A numeric count of matching attachments on one semantically selected
    /// host satisfies the authored comparison.
    AttachmentCount {
        attachment: ObjectFilter,
        host: AttachmentConditionHost,
        comparison: Comparison,
        display: String,
    },
    SourceHasNoCounter(CounterType),
    SourceHasCounterAtLeast {
        counter_type: CounterType,
        count: u32,
        surface: SourceCounterThresholdSurface,
    },
    SourceHasCountersAtLeast(u32),
    SourcePowerAtLeast(u32, SourcePowerThresholdSurface),
    SourceDealtCombatDamageToPlayerThisTurn,
    PlayerWasDealtCombatDamageByCreatureSubtypeThisTurn {
        player: PlayerFilter,
        subtype: Subtype,
    },
    ManaSpentToCastThisSpellAtLeast {
        amount: u32,
        symbol: Option<ManaSymbol>,
    },
    SnowManaOfAnySpellColorSpentToCastThisSpell,
    TriggeringSpellSnowManaOfAnySpellColorSpentToCast,
    SameColorManaSpentToCastThisSpellAtLeast(u32),
    ColorsOfManaSpentToCastThisSpellOrMore(u32),
    YouControlCommander,
    TaggedObjectMatches(TagKey, ObjectFilter),
    /// Match only the snapshot stored for a tagged object.
    ///
    /// Used for past-tense zone-change predicates such as "if it was a
    /// creature". Unlike `TaggedObjectMatches`, this never falls back to the
    /// object's current characteristics.
    TaggedObjectMatchedLastKnown(TagKey, ObjectFilter),
    TaggedObjectIsTopOfLibrary {
        tag: TagKey,
        player: PlayerFilter,
    },
    StableObjectIsTopOfLibrary {
        stable_id: StableId,
        player: PlayerId,
        library_top_revision: u64,
    },
    TaggedObjectWasCast(TagKey),
    TaggedObjectIsSoulbondPaired(TagKey),
    EnchantedPermanentAttackedThisTurn,
    EnchantedPermanentAttackedOrBlockedSinceLastUpkeep,
    /// The resolving ability's source either blocked or became blocked since
    /// its controller's previous upkeep.
    SourceBlockedOrBecameBlockedSinceLastUpkeep,
    /// Two or more selected object targets do not all have the same current color set.
    ///
    /// This is resolution-context-only because it compares the objects selected for
    /// the resolving spell or ability after continuous effects are applied.
    TargetObjectsHaveDifferentColorSets,
    TargetMatches(ObjectFilter),
    TargetIsSoulbondPaired,
    PlayerTaggedObjectMatches {
        player: PlayerFilter,
        tag: TagKey,
        filter: ObjectFilter,
        mode: TaggedObjectMatchMode,
    },
    PlayerTaggedObjectEnteredBattlefieldThisTurn {
        player: PlayerFilter,
        tag: TagKey,
    },
    PlayerOwnsCardNamedInZones {
        player: PlayerFilter,
        name: String,
        zones: Vec<Zone>,
    },
    ThisAbilityResolvedThisTurnExactly(u32),
    FirstTimeThisTurn,
    SourceFirstCrewedThisTurn,
    MaxTimesEachTurn(u32),
    DoThisMaxTimesEachTurn(u32),
    TriggeringObjectWasEnchanted,
    /// The object named by the triggering tap event has exactly one tap event
    /// in the current turn's history (the event currently being checked).
    TriggeringObjectBecameTappedFirstTimeThisTurn,
    /// The object named by the triggering counter event has exactly one
    /// counter-addition event in the current turn's history (the event
    /// currently being checked). This is deliberately per object rather than
    /// per triggered ability.
    TriggeringObjectHadCountersPutFirstTimeThisTurn,
    TriggeringObjectHadToAttackThisCombat,
    /// The clash in the triggering clash event ("Whenever you clash, ... If
    /// you won, ...") was won by the ability's controller (CR 701.30c).
    YouWonTriggeringClash,
    /// The ability activation in the triggering event was paid with at least
    /// this much mana ("by spending four or more mana to activate it").
    TriggeringAbilityManaSpentToActivateAtLeast(u32),
    /// The permanent in the triggering battlefield-entry event entered with
    /// its transformed (back) face up ("enters transformed").
    TriggeringObjectEnteredTransformed,
    /// Evolve's intervening-if (CR 702.100a): the creature that entered has
    /// greater power and/or greater toughness than this creature. The entered
    /// creature's last-known information is used if it has left.
    EvolveEnteringCreatureIsLarger,
    /// Soulbond's intervening-if (CR 702.95a): you control both this creature
    /// and the other creature (the one that entered, or any other creature
    /// when this one entered) and both are unpaired.
    SoulbondPairingPossible,
    /// The source Class is at least this level (CR 716.2). Class levels are a
    /// designation, not level counters (CR 716.4).
    SourceClassLevelAtLeast(u32),
    TriggeringObjectHadCounters {
        counter_type: CounterType,
        min_count: u32,
    },
    ControlCreaturesTotalPowerAtLeast(u32),
    CardInYourGraveyard {
        card_types: Vec<crate::CardType>,
        subtypes: Vec<crate::Subtype>,
    },
    /// The source card is in its owner's ordered graveyard with at least
    /// `count` matching cards closer to the top of that graveyard.
    SourceInGraveyardWithCardsAbove {
        filter: ObjectFilter,
        count: u32,
        /// "with a creature card directly above it" (Death Spark): the one
        /// card immediately above the source must match (CR 404.1, ordered
        /// graveyard).
        #[cfg_attr(feature = "serde", serde(default))]
        directly_above: bool,
    },
    SourceIsInZone(Zone),
    ActivationTiming(ActivationTiming),
    MaxActivationsPerTurn(u32),
    /// Lifetime activation cap for the current object instance and ability.
    MaxActivationsPerObject(u32),
    SourceIsEquipped,
    SourceIsEnchanted,
    EnchantedPermanentIsCreature,
    EnchantedPermanentIsLand,
    EnchantedPermanentIsEquipment,
    EnchantedPermanentIsVehicle,
    EquippedCreatureTapped,
    EquippedCreatureUntapped,
    EquippedCreatureAttacking,
    SourceChosenOption(String),
    SecretChoicesMatch,
    VoteOptionGetsMoreVotes(String),
    VoteOptionGetsMoreVotesOrTied(String),
    CountComparison {
        count: AnthemCountExpression,
        comparison: Comparison,
        display: Option<String>,
    },
    CountParity {
        count: AnthemCountExpression,
        even: bool,
        display: Option<String>,
    },
    OwnsCardExiledWithCounter(CounterType),
    SourceAttackedThisTurn,
    /// The resolving ability's source attacked a Battle during the current turn.
    SourceAttackedBattleThisTurn,
    /// "this creature is suspected"
    SourceSuspected,
    SourceCameUnderYourControlThisTurn,
    /// Echo's intervening-if (CR 702.30a): this permanent came under your
    /// control since the beginning of your last upkeep. Tracked as a game
    /// fact rather than a counter so counter effects can't change it.
    SourceCameUnderYourControlSinceYourLastUpkeep,
    SourceAttackedOrBlockedThisTurn,
    /// An actual declaration by this exact object in the current combat.
    SourceAttackedOrBlockedThisCombat,
    SourceIsUntapped,
    SourceIsAttacking,
    SourceIsBlocking,
    SourceIsSoulbondPaired,
    SourceSoulbondPartnerMatches(ObjectFilter),
    TurnHistory(TurnHistoryCondition),
    PlayerGraveyardHasCardsAtLeast {
        player: crate::PlayerId,
        count: usize,
    },
    XValueAtLeast(u32),
    /// "If both targets are still legal as this ability resolves".
    AllTargetsStillLegal,
    Custom(crate::InternedStr),
    Not(Box<Condition>),
    And(Box<Condition>, Box<Condition>),
    Or(Box<Condition>, Box<Condition>),
    /// The controller declared attackers with at least this total power in
    /// this combat. Power and controller are historical declaration-time
    /// facts, not the current characteristics of surviving attackers.
    /// Appended to preserve existing serialized condition discriminants.
    AttackedWithTotalPowerAtLeastThisCombat(u32),
    /// A historical choice in the triggering Ring action, not the current
    /// bearer designation when this condition is checked again on resolution.
    YouChoseAnotherRingBearer,
    /// The source Case's current permanent incarnation has the solved
    /// designation. Counters and current solve requirements do not decide it.
    /// Appended to preserve existing serialized condition discriminants.
    SourceCaseSolved,
    /// Captured causation of the triggering completed action. The causing
    /// controller is independent of the affected object's controller.
    TriggeringEventCausedBy {
        controller: PlayerFilter,
        effect_like_only: bool,
    },
    PlayerWasMonarchAtTurnStart {
        player: PlayerFilter,
    },
    /// Pre-cast exile designation; appended to preserve published wire ordinals.
    ThisSpellWasForetold,
    /// Current-turn activations of this exact resolving ability acquisition.
    /// Appended to preserve existing serialized condition discriminants.
    ThisAbilityActivatedThisTurnAtLeast(u32),
    /// Combat participant identities come from the triggering declaration;
    /// current combat roles, life and poison are checked again on resolution.
    CombatParticipant(CombatParticipantCondition),
    /// "During each opponent's end step": an opponent of this condition's
    /// controller is the active player and the game is in the end step.
    /// Appended to preserve serialized condition discriminants.
    OpponentsEndStep,
    /// "Activate no more times each turn than the number of snow Swamps you
    /// control." (Withering Wisps): a per-turn activation cap read when the
    /// ability is activated (CR 602.5b). Appended for wire stability.
    MaxActivationsPerTurnCount(AnthemCountExpression),
    /// Trigger cap for this exact object incarnation and ability acquisition.
    MaxTriggersPerObject(u32),
    /// "If that player is you": some player matching `player` is the
    /// evaluating controller. Appended for wire stability.
    PlayerIsYou {
        player: PlayerFilter,
    },
    /// "if Tolsimir attacked this combat": the source was declared as an
    /// attacker in the current combat phase. Appended for wire stability.
    SourceAttackedThisCombat,
    /// The triggering tap is the tap of a creature being declared as an
    /// attacker (CR 508.1f). Appended for wire stability.
    TriggeringObjectTappedForAttack,
    /// The permanent whose departure triggered this ability was sacrificed.
    /// Appended for wire stability.
    TriggeringObjectWasSacrificed,
    /// "If you've cycled a card named <name> N or more times this game".
    /// `name: None` names this ability's source card. Appended for wire
    /// stability.
    YouCycledCardNamedThisGameAtLeast {
        name: Option<String>,
        count: u32,
    },
    /// "If exactly three colors of mana were spent to activate this ability"
    /// (Paragon of Modernity): the number of distinct colors in the resolving
    /// activation's payment is exactly `amount` (or at least `amount`).
    /// Appended for wire stability.
    ColorsOfManaSpentToActivateThisAbility { amount: u32, exactly: bool },
    /// "If it's an art sticker" inside "Whenever you place a sticker"
    /// (Wee Champion): the triggering keyword action is this action (an
    /// umbrella `Sticker` matches every sticker kind). Appended for wire
    /// stability.
    TriggeringKeywordActionIs(crate::event_model::KeywordActionKind),
    TriggeringNamedActionPaidMana {label:String,required:Vec<ManaSymbol>},
    /// "if a player was dealt 6 or more combat damage this turn" (Sidequest:
    /// Play Blitzball): some single player has been dealt at least `count`
    /// combat damage this turn. Appended for wire stability.
    AnyPlayerWasDealtCombatDamageThisTurnOrMore { count: u32 },
    /// "This ability triggers only if C" (Quakebringer): `C` gates the
    /// trigger when its event happens, but unlike an intervening "if" (CR
    /// 603.4) it is not rechecked as the ability resolves. Evaluates `C`
    /// except where trigger-time limits are ignored (resolution), where it is
    /// true. Appended for wire stability.
    TriggerEventOnly(Box<Condition>),
    /// Named spell casts retained for the game, optionally excluding this
    /// exact spell incarnation. Appended for serialized discriminant stability.
    YouCastSpellNamedThisGameAtLeast {
        name: Option<String>,
        count: u32,
        excluding_source: bool,
    },
    /// "the chosen color is the most common color among <filter> [but isn't
    /// tied for most common]" (Call to Arms): the source's chosen color is
    /// held by at least as many (`strict`: strictly more) matching objects as
    /// each other color. Appended for serialized discriminant stability.
    SourceChosenColorMostCommonAmong {
        filter: ObjectFilter,
        strict: bool,
    },
    /// "that opponent has more life than another of your opponents" (Breena,
    /// the Demagogue): some opponent of the controller other than the
    /// matched player has less life than that player. Appended for
    /// serialized discriminant stability.
    PlayerHasMoreLifeThanAnotherOpponent {
        player: PlayerFilter,
    },
    /// The source spell was the Nth spell cast by this controller this game.
    ThisSpellCastOrderThisGame(u32),
    /// The turn's first actual main phase, excluding additional main phases.
    FirstMainPhaseOfTurn,
    /// Completed player operations, independent of the source's incarnation.
    PlayerNamedActionHistory {
        player: PlayerFilter, label: String, window: PlayerActionWindow, minimum: u32,
        /// Filter completed operations by their actual receipt amount; zero
        /// retains the unqualified completion latch used by existing sources.
        #[cfg_attr(feature = "serde", serde(default))]
        minimum_amount: u32,
    },
    /// Every CURRENT activated ability bearing this designation was activated
    /// by the evaluating controller on this exact object/acquisition/definition.
    /// Vacuously true when there are no such abilities.
    EachCurrentDesignatedAbilityActivatedByYou { designation: String },
    /// Any player's whole ending phase, including its cleanup step.
    InEndingPhase,
    // Successor variants are appended to keep published variant positions.
    PlayerHasDesignation { player: PlayerFilter, designation: String },
    /// Actual mana paid to cast spells this turn; excludes mana spent on abilities.
    PlayerSpentManaToCastSpellsThisTurnAtLeast { player: PlayerFilter, amount: FrozenNumericParameter },
    /// One named optional payment completed for this exact source incarnation.
    NamedPaymentOutcome {label:String,paid:bool,payer:Option<PlayerFilter>},
    /// "this object's zone is the battlefield": the source object's exact
    /// zone, including while it is phased out (unlike "is on the battlefield",
    /// CR 702.26b). A new incarnation is a different object (CR 400.7).
    SourceIsInExactZone(Zone),
    /// "if it's a combat phase" (Merciful Mandate): any player's combat
    /// phase is in progress (CR 506). Appended.
    InCombatPhase,
    /// The current turn is the active player's first turn of this game.
    ActivePlayersFirstTurn,
}

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, TagKeyWalk)]
pub enum PlayerActionWindow { ThisTurn, ThisCombat, LastOwnTurn }
impl PlayerActionWindow {
    pub fn surface(self) -> &'static str { match self { Self::ThisTurn => "this turn", Self::ThisCombat => "this combat", Self::LastOwnTurn => "during your last turn" } }
}

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, TagKeyWalk, Hash)]
pub enum CombatParticipantCondition {
    YouAreDefendingPlayer,
    /// Past tense: the retained declaring player attacked you or a
    /// planeswalker you controlled when that declaration completed.
    AttackingPlayerAttackedYouOrYourPlaneswalker,
    /// Present tense: the retained declaring player is not attacking you now.
    AttackingPlayerIsNotAttackingYou,
    AnyAttackedPlayerIsPoisoned,
    TriggeringCreatureAttacksMostLifePlayer,
    /// The attacking player has another opponent who is not currently
    /// being attacked directly. Recheck at resolution, including creatures
    /// that entered attacking after attackers were declared (CR 603.4).
    AttackingPlayerHasUnattackedOtherOpponent,
}

#[cfg(test)]
mod tests {
    use super::{Condition, ManaSpendPermission, ManaSpendScope, Restriction, Value};
    use crate::{AnthemCountExpression, Comparison, ObjectFilter, PlayerFilter};

    #[test]
    fn value_builders_stay_core_owned() {
        assert_eq!(Value::fixed(3), Value::Fixed(3));
        assert_eq!(
            Value::creatures_you_control(),
            Value::Count(ObjectFilter::creature().you_control())
        );
    }

    #[test]
    fn restriction_builders_stay_pure() {
        assert_eq!(
            Restriction::cast_creature_spells(PlayerFilter::Opponent),
            Restriction::CastSpellsMatching(
                PlayerFilter::Opponent,
                ObjectFilter::default().with_type(crate::CardType::Creature)
            )
        );
    }

    #[test]
    fn mana_spend_permission_builders_keep_scope() {
        let permission = ManaSpendPermission::any_color_for_activation(
            PlayerFilter::You,
            ObjectFilter::creature(),
        );
        assert_eq!(permission.player, PlayerFilter::You);
        assert_eq!(
            permission.scope,
            ManaSpendScope::ActivationCostsOf(ObjectFilter::creature())
        );
    }

    #[test]
    fn count_comparison_condition_keeps_core_payloads() {
        let condition = Condition::CountComparison {
            count: AnthemCountExpression::MatchingFilter(ObjectFilter::artifact()),
            comparison: Comparison::GreaterThanOrEqual(1),
            display: Some("artifacts".to_string()),
        };
        match condition {
            Condition::CountComparison { display, .. } => {
                assert_eq!(display.as_deref(), Some("artifacts"));
            }
            _ => panic!("wrong condition variant"),
        }
    }
}

/// Shared structural condition for the Increment triggered keyword. Actual
/// cast payment is frozen by the event; source P/T is evaluated both when
/// triggering and on resolution, as required by its intervening "if".
impl Condition {
    pub fn bind_copy_creation_parameters(mut self, mana_value:u32)->Self {
        match &mut self {
            Self::PlayerSpentManaToCastSpellsThisTurnAtLeast{amount,..}=>*amount=amount.bind_copy_creation(mana_value),
            Self::And(left,right)|Self::Or(left,right)=> {
                **left=left.as_ref().clone().bind_copy_creation_parameters(mana_value);
                **right=right.as_ref().clone().bind_copy_creation_parameters(mana_value);
            }
            Self::Not(inner)|Self::TriggerEventOnly(inner)=>**inner=inner.as_ref().clone().bind_copy_creation_parameters(mana_value),
            _=>{},
        }
        self
    }
    pub fn increment() -> Self {
        Self::Or(
            Box::new(Self::ValueComparison {
                left: Value::CasterManaSpentToCastTriggeringObject,
                operator: ValueComparisonOperator::GreaterThan,
                right: Value::SourcePower,
            }),
            Box::new(Self::ValueComparison {
                left: Value::CasterManaSpentToCastTriggeringObject,
                operator: ValueComparisonOperator::GreaterThan,
                right: Value::SourceToughness,
            }),
        )
    }
}
