use crate::tag::TagKeyWalk;

use crate::{
    CauseFilter, ChoiceAggregateMetric, ChooseSpec, Condition, CounterType, KeywordActionKind,
    ObjectFilter, PlayerFilter, SourceReferenceSurface, TagKey, Zone, filter_model::Comparison,
};

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, TagKeyWalk, Hash)]
pub enum CountMode {
    One,
    OneOrMore,
}

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, TagKeyWalk, Hash)]
pub enum PlayerAttackGrouping {
    /// One event per attacking player, across all qualifying defenders.
    Attacker,
    /// One event per directly attacked player, across attacking teammates.
    Defender,
    /// One event for each separately declared attacking/defending player pair.
    Pair,
    /// One event per player declaring attackers, including declarations only
    /// against planeswalkers or battles. Existing groupings require a direct
    /// player attack (CR 508.3b/e).
    AttackerAnyTarget,
}

/// Oracle surface for an end-step trigger whose runtime player filter is Any.
///
/// Both forms fire at every end step; this distinction only preserves whether
/// the source says "the end step" or "each end step" for compiled text.
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, TagKeyWalk, Hash)]
pub enum EndStepSurface {
    #[default]
    Each,
    Definite,
    /// The current monarch's end step. Unlike `Each`, this surface also
    /// carries the event-time monarch qualification used by the matcher.
    Monarch,
    /// "each player's end step": the Any-player end step named by its
    /// player, the antecedent of a later "that player". Same runtime
    /// semantics as `Each`.
    EachPlayers,
}

/// Authored wording for a trigger that subscribes to both main phases.
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, TagKeyWalk, Hash)]
pub enum MainPhaseSurface {
    #[default]
    MainPhase,
    EachOfMainPhases,
}

/// Authored wording for a postcombat-main-phase trigger. Every variant
/// subscribes to the same postcombat-main event; this only distinguishes the
/// traditional ordinal wording from the rules-precise postcombat surfaces.
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, TagKeyWalk, Hash)]
pub enum PostcombatMainPhaseSurface {
    #[default]
    SecondMain,
    PostcombatMain,
    EachOfPostcombatMains,
}

/// Authored wording for a zone change into a graveyard.
///
/// This is presentation metadata only. It distinguishes authored "dies" text
/// from explicit "is put into a graveyard" text without changing which zone
/// change events match the trigger.
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, TagKeyWalk, Hash)]
pub enum GraveyardTriggerSurface {
    Dies,
    PutIntoGraveyard,
}

/// Authored wording for a trigger that observes the winner of a clash.
///
/// Both surfaces subscribe to the same winner-aware event. This distinction
/// exists only so compiled text can retain whether the source said "win a
/// clash" or "clash and win".
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, TagKeyWalk, Hash)]
pub enum ClashWinTriggerSurface {
    #[default]
    WinAClash,
    ClashAndWin,
}

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, TagKeyWalk, Hash)]
pub enum DamagedBySource {
    ThisCreature,
    EquippedCreature,
    EnchantedCreature,
}

/// A game-state boundary that is part of a trigger event's qualification.
///
/// This is evaluated only when the event occurs. It is intentionally distinct
/// from an intervening-if condition, which is checked again on resolution.
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, TagKeyWalk, Hash)]
pub enum TriggerTimingRestriction {
    DuringCombat,
    /// "enters during the declare attackers step" (Portal Mage, CR 508).
    DuringDeclareAttackersStep,
}

/// Which kind of defending game object qualifies an attack trigger.
///
/// Keeping this separate from the attacking-player filter prevents authored
/// planeswalker-only triggers from silently widening to attacks against the
/// player, and prevents either form from accidentally including Battles.
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, TagKeyWalk, Hash)]
pub enum AttackTargetRestriction {
    Player(PlayerFilter),
    PlaneswalkerControlledBy(PlayerFilter),
    PlayerOrPlaneswalkerControlledBy(PlayerFilter),
}

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, TagKeyWalk, Hash)]
pub enum DamageSourceSurface {
    Filter,
    Source,
    /// Passive Oracle wording: "[recipient] is dealt damage by [source]."
    ///
    /// Runtime matching remains source-to-recipient damage; this only
    /// preserves the authored direction for compiled text.
    PassiveBy,
}

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, TagKeyWalk, Hash)]
pub enum TriggerKind {
    StateBased {
        display: String,
    },
    /// "Whenever A or B" — fires when any branch's event occurs.
    AnyOf(Vec<Trigger>),
    /// An event trigger with an event-time board/state qualification introduced
    /// by "while". Unlike an intervening-if clause, this condition is checked
    /// only while matching the event and is not rechecked on resolution.
    ConditionQualified {
        trigger: Box<Trigger>,
        condition: Condition,
        surface: String,
        stun_counter_reminder_surface: bool,
    },
    ThisAttacks,
    ThisAttacksWhileYouControl {
        filter: ObjectFilter,
    },
    ThisAndAnotherAttackDifferentPlayers,
    ThisAttacksPlayerWhoControlsAtLeast {
        count: usize,
        filter: ObjectFilter,
    },
    ThisAttacksPlayerWithMostLife,
    ThisAttacksWithGreaterPower,
    ThisAttacksWithNOthers {
        count: usize,
        display_subject: Option<String>,
        other_filter: Option<ObjectFilter>,
        other_surface: bool,
        /// The attacking subject when it is not the source itself
        /// ("Whenever equipped creature and at least one other creature
        /// attack"). `None` means the source object.
        #[cfg_attr(feature = "serde", serde(default))]
        subject_filter: Option<ObjectFilter>,
    },
    ThisAttacksWithExactNOthers {
        count: usize,
    },
    ThisAttacksAndIsntBlocked,
    ThisAttacksWhileSaddled,
    Attacks {
        filter: ObjectFilter,
    },
    AttacksAndIsntBlocked {
        filter: ObjectFilter,
    },
    /// "one or more [filter] attack ... and aren't blocked": fires once per
    /// attacking player when blockers are declared.
    AttacksAndIsntBlockedOneOrMore {
        filter: ObjectFilter,
    },
    AttacksWhileSaddled {
        filter: ObjectFilter,
    },
    AttacksOneOrMore {
        filter: ObjectFilter,
    },
    PlayersAttackedOneOrMore {
        player_filter: PlayerFilter,
    },
    PlayerAttacksOneOrMore {
        attacker: PlayerFilter,
        target: AttackTargetRestriction,
    },
    /// One trigger per matching attacked defender, regardless of how many
    /// creatures that player assigned to that defender.
    PlayerAttacksTargetWithOneOrMore {
        attacker: PlayerFilter,
        target: AttackTargetRestriction,
    },
    AttacksOneOrMoreWithMinTotal {
        filter: ObjectFilter,
        min_total_attackers: usize,
        /// "Whenever a player attacks with [N or more] creatures": each
        /// attacking player's creatures form a separate group (shared-team
        /// turns declare several players' attackers at once).
        #[cfg_attr(feature = "serde", serde(default))]
        per_attacking_player: bool,
    },
    AttacksOneOrMoreWithExactTotal {
        filter: ObjectFilter,
        total_attackers: usize,
    },
    /// One grouped attack declaration whose matching attackers satisfy an
    /// aggregate characteristic comparison, such as "creatures with total
    /// power 12 or greater." This is distinct from a per-attacker power
    /// filter and therefore fires once for the declaration.
    AttacksOneOrMoreWithAggregate {
        filter: ObjectFilter,
        metric: ChoiceAggregateMetric,
        comparison: Comparison,
    },
    AttacksAlone {
        filter: ObjectFilter,
    },
    AttacksYou {
        filter: ObjectFilter,
    },
    AttacksYouOneOrMore {
        filter: ObjectFilter,
    },
    ThisBlocks,
    ThisBlocksObject {
        filter: ObjectFilter,
        /// `None` is the ordinary per-object trigger. `Some(N)` is the
        /// aggregated "N or more" event and fires once for the declaration.
        min_blocked_objects: Option<usize>,
    },
    Blocks {
        filter: ObjectFilter,
    },
    BlocksOneOrMore {
        filter: ObjectFilter,
    },
    /// A per-pair block event where the authored subject may occupy either
    /// side of combat and the opposite participant must match `other`.
    BlocksOrBecomesBlockedByObject {
        subject: ObjectFilter,
        other: ObjectFilter,
    },
    /// A blocking relationship whose blocked object has strictly less power
    /// than the blocker. Both filters are evaluated against the objects as
    /// they existed when blockers were declared.
    BlocksObjectWithLesserPower {
        blocker: ObjectFilter,
        blocked: ObjectFilter,
    },
    /// A blocking relationship between a matching blocker and a matching
    /// blocked object, one trigger per pair.
    BlocksObject {
        blocker: ObjectFilter,
        blocked: ObjectFilter,
    },
    ThisBecomesBlocked,
    BecomesBlocked {
        filter: ObjectFilter,
    },
    ThisBecomesBlockedByObject {
        filter: ObjectFilter,
    },
    /// A blocking relationship whose blocker has strictly less power than the
    /// object it blocked. This is a per-blocker event, not the aggregate
    /// "becomes blocked" event.
    BecomesBlockedByObjectWithLesserPower {
        blocked: ObjectFilter,
        blocker: ObjectFilter,
    },
    ThisDies,
    ThisDiesOrIsExiled,
    ThisDiesOrIsExiledWithSurface {
        surface: SourceReferenceSurface,
    },
    ThisLeavesBattlefield,
    ThisPhasesOut,
    /// "Whenever a mana ability of this creature resolves" (Tyvar).
    SourceManaAbilityResolves,
    ThisMutates,
    LeavesBattlefield {
        filter: ObjectFilter,
    },
    ThisBecomesMonstrous,
    /// "When this Class becomes level N" (CR 716.2a).
    ClassBecomesLevel {
        level: u32,
    },
    BecomesTapped,
    PermanentBecomesTapped {
        filter: ObjectFilter,
        #[cfg_attr(feature = "serde", serde(default))]
        one_or_more: bool,
    },
    BecomesUntapped,
    ThisIsTurnedFaceUp,
    TurnedFaceUp {
        filter: ObjectFilter,
    },
    BecomesTargeted,
    BecomesTargetedObject {
        filter: ObjectFilter,
    },
    BecomesTargetedBySpell {
        filter: ObjectFilter,
    },
    BecomesTargetedByStackObject {
        filter: ObjectFilter,
    },
    BecomesTargetedObjectByStackObject {
        target: ObjectFilter,
        source: ObjectFilter,
    },
    BecomesTargetedBySourceController {
        target: ObjectFilter,
        controller: PlayerFilter,
    },
    PlayerOrObjectBecomesTargetedBySourceController {
        player: PlayerFilter,
        object: ObjectFilter,
        controller: PlayerFilter,
        /// Spell, ability, or either ("a spell or ability").
        #[cfg_attr(feature = "serde", serde(default = "spell_or_ability_stack_kind"))]
        source_kind: crate::filter_model::StackObjectKind,
        /// "You and/or at least one permanent you control": once per spell or
        /// ability rather than once per matching target.
        #[cfg_attr(feature = "serde", serde(default))]
        once_per_stack_object: bool,
    },
    ThisDealsDamage,
    ThisDealsDamageToPlayer {
        player: PlayerFilter,
        amount: Option<Comparison>,
    },
    ThisDealsDamageTo {
        filter: ObjectFilter,
    },
    ThisDealsCombatDamage,
    ThisDealsCombatDamageTo {
        filter: ObjectFilter,
    },
    ThisDealsCombatDamageToPlayer {
        player: PlayerFilter,
        source_surface: Option<SourceReferenceSurface>,
    },
    DealsDamage {
        filter: ObjectFilter,
        source_surface: DamageSourceSurface,
    },
    DealsDamageTo {
        source: ObjectFilter,
        target: ObjectFilter,
        source_surface: DamageSourceSurface,
        /// The damaged object must be a target of the damage source's
        /// resolving spell or ability ("deals damage to that creature").
        #[cfg_attr(feature = "serde", serde(default))]
        recipient_is_source_target: bool,
        /// Only noncombat damage ("deals noncombat damage to").
        #[cfg_attr(feature = "serde", serde(default))]
        noncombat_only: bool,
        /// "damage to a creature equal to that creature's toughness".
        #[cfg_attr(feature = "serde", serde(default))]
        amount_equals_target_toughness: bool,
    },
    DealsDamageToPlayer {
        source: ObjectFilter,
        player: PlayerFilter,
        source_surface: DamageSourceSurface,
        /// "deal damage to your opponents": the damaged players form one
        /// group, so a simultaneous damage batch triggers once in total.
        #[cfg_attr(feature = "serde", serde(default))]
        damaged_player_one_or_more: bool,
    },
    DealsExactDamageToObjectOrPlayer {
        source: ObjectFilter,
        object: ObjectFilter,
        player: PlayerFilter,
        player_first: bool,
        amount: u32,
        source_surface: DamageSourceSurface,
    },
    DealsNoncombatDamageToPlayer {
        source: ObjectFilter,
        player: PlayerFilter,
        source_surface: DamageSourceSurface,
        damaged_player_one_or_more: bool,
        during_turn: Option<PlayerFilter>,
    },
    DealsCombatDamage {
        filter: ObjectFilter,
    },
    DealsCombatDamageTo {
        source: ObjectFilter,
        target: ObjectFilter,
    },
    DealsCombatDamageToPlayer {
        source: ObjectFilter,
        player: PlayerFilter,
        one_or_more: bool,
        /// With `one_or_more`: "... to a player" triggers once for each
        /// damaged player, "... to one or more players" once per event.
        #[cfg_attr(feature = "serde", serde(default))]
        each_damaged_player: bool,
        /// Preserve the singular source-controller quantifier independently
        /// of the controller filter's membership (opponent versus opponents).
        #[cfg_attr(feature = "serde", serde(default))]
        per_source_controller: bool,
        #[cfg_attr(feature = "serde", serde(default))]
        recipient_passive: bool,
        #[cfg_attr(feature = "serde", serde(default))]
        during_your_turn: bool,
        /// "... deal combat damage to a player or battle" (Zurgo and
        /// Ojutai): permanents matching this filter are recipients too, each
        /// grouped as its own damaged recipient like a player.
        #[cfg_attr(
            feature = "serde",
            serde(default, skip_serializing_if = "Option::is_none")
        )]
        object_recipient: Option<ObjectFilter>,
    },
    PlayerPlaysLand {
        player: PlayerFilter,
        filter: ObjectFilter,
    },
    PlayerGivesGift {
        player: PlayerFilter,
    },
    PlayerSearchesLibrary {
        player: PlayerFilter,
    },
    PlayerShufflesLibrary {
        player: PlayerFilter,
        caused_by_effect: bool,
        source_controller_shuffles: bool,
    },
    PlayerTapsForMana {
        player: PlayerFilter,
        filter: ObjectFilter,
    },
    PlayerRollsResult {
        player: PlayerFilter,
        result: u32,
    },
    PlayerRollsHighestNaturalResult {
        player: PlayerFilter,
    },
    PlayerRollsDie {
        player: PlayerFilter,
        one_or_more: bool,
    },
    PlayerCoinFlipResult {
        player: PlayerFilter,
        won: bool,
    },
    AbilityActivatedQualified {
        activator: PlayerFilter,
        filter: ObjectFilter,
        non_mana_only: bool,
        loyalty_only: bool,
        activation_cost_has_tap: Option<bool>,
    },
    AbilityTriggered {
        another: bool,
        /// Optional characteristic/controller qualification on the source of
        /// the ability that triggered.
        source_filter: Option<ObjectFilter>,
        /// The triggering ability must have been caused by that same source
        /// entering the battlefield, rather than by an unrelated event.
        caused_by_source_entering: bool,
        /// "a creature you control attacking causes a triggered ability of
        /// that creature to trigger": the ability triggered on that source's
        /// own attack declaration.
        #[cfg_attr(feature = "serde", serde(default))]
        caused_by_source_attacking: bool,
        /// "Whenever a permanent entering causes a triggered ability to
        /// trigger" (Strict Proctor): the ability's trigger event was any
        /// permanent entering the battlefield (CR 603.6a).
        #[cfg_attr(feature = "serde", serde(default))]
        caused_by_permanent_entering: bool,
    },
    IsDealtDamage {
        target: ChooseSpec,
        combat_only: bool,
        noncombat_only: bool,
        excess_only: bool,
        #[cfg_attr(feature = "serde", serde(default))]
        minimum: Option<u32>,
        #[cfg_attr(feature = "serde", serde(default))]
        single_source: bool,
    },
    YouGainLife,
    YouGainLifeCausedBy {
        source: ObjectFilter,
    },
    YouGainLifeDuringTurn {
        during_turn: PlayerFilter,
    },
    PlayerLosesLife {
        player: PlayerFilter,
    },
    PlayersLoseLifeOneOrMore {
        player: PlayerFilter,
    },
    /// "Whenever one or more opponents each lose exactly N life"
    OpponentsEachLoseExactLife {
        amount: u32,
    },
    PlayerLosesGame {
        player: PlayerFilter,
    },
    PlayerLosesLifeDuringTurn {
        player: PlayerFilter,
        during_turn: PlayerFilter,
    },
    SpellCountered {
        filter: Option<ObjectFilter>,
        controller: PlayerFilter,
    },
    YouDrawCard,
    /// Miracle's linked trigger: this card is drawn as its owner's first
    /// card of the turn (CR 702.94a).
    Miracle,
    PlayerDrawsCard {
        player: PlayerFilter,
    },
    PlayerDrawsCardNotDuringTurn {
        player: PlayerFilter,
        during_turn: PlayerFilter,
    },
    PlayerDrawsCardExceptFirstInDrawStep {
        player: PlayerFilter,
    },
    /// "Whenever [player] draws a card except during their draw step": every
    /// card the player draws outside their own draw step.
    PlayerDrawsCardOutsideOwnDrawStep {
        player: PlayerFilter,
    },
    PlayerDrawsNthCardEachTurn {
        player: PlayerFilter,
        card_number: u32,
    },
    PlayerDrawsNumberedCardsEachTurn {
        player: PlayerFilter,
        card_numbers: Vec<u32>,
    },
    PlayerDiscardsCardCausedByController {
        player: PlayerFilter,
        filter: Option<ObjectFilter>,
        controller: PlayerFilter,
        effect_like_only: bool,
        #[cfg_attr(feature = "serde", serde(default))]
        one_or_more: bool,
    },
    PlayerDiscardsCard {
        player: PlayerFilter,
        filter: Option<ObjectFilter>,
        one_or_more: bool,
    },
    PlayerRevealsCard {
        player: PlayerFilter,
        filter: ObjectFilter,
        from_source: bool,
        #[cfg_attr(feature = "serde", serde(default, skip_serializing_if = "Option::is_none"))]
        first_draw_pair: Option<crate::LinkedExilePair>,
    },
    PlayerSacrifices {
        player: PlayerFilter,
        filter: ObjectFilter,
        one_or_more_surface: bool,
    },
    PermanentSacrificed {
        filter: ObjectFilter,
    },
    PermanentDestroyed {
        filter: ObjectFilter,
    },
    TokensCreated {
        player: PlayerFilter,
        filter: ObjectFilter,
        one_or_more: bool,
    },
    Dies {
        filter: ObjectFilter,
    },
    PutIntoGraveyard {
        filter: ObjectFilter,
    },
    CardsLeaveYourGraveyard {
        filter: ObjectFilter,
        one_or_more: bool,
        during_your_turn: bool,
    },
    DiesCreatureDealtDamageByThisTurn {
        victim: ObjectFilter,
        damager: DamagedBySource,
    },
    /// A creature dies after having been dealt damage this turn by any source
    /// matching the typed filter. The source filter is evaluated against the
    /// damage event's captured source characteristics and controller.
    DiesCreatureDealtDamageByFilteredSourceThisTurn {
        victim: ObjectFilter,
        damager_filter: ObjectFilter,
    },
    SpellCastQualified {
        filter: Option<ObjectFilter>,
        mana_source_filter: Option<ObjectFilter>,
        caster: PlayerFilter,
        timing: Option<TriggerTimingRestriction>,
        during_turn: Option<PlayerFilter>,
        min_spells_this_turn: Option<u32>,
        exact_spells_this_turn: Option<u32>,
        from_not_hand: bool,
    },
    SpellCast {
        filter: Option<ObjectFilter>,
        caster: PlayerFilter,
    },
    /// A spell is cast while a card with the same name exists in a specified
    /// player's zone. The relation is evaluated at cast time rather than as
    /// an intervening-if condition.
    SpellCastSameNameCardInZone {
        filter: Option<ObjectFilter>,
        caster: PlayerFilter,
        zone: Zone,
        owner: PlayerFilter,
    },
    /// The Nth spell cast during the turn, counted across every player.
    NthSpellOfTurnCast {
        spell_number: u32,
    },
    SpellCopied {
        filter: Option<ObjectFilter>,
        copier: PlayerFilter,
    },
    EntersBattlefield {
        filter: ObjectFilter,
        cause_filter: Option<CauseFilter>,
        count: CountMode,
        tapped: Option<bool>,
    },
    BeginningOfUpkeep {
        player: PlayerFilter,
    },
    BeginningOfDrawStep {
        player: PlayerFilter,
    },
    BeginningOfCombat {
        player: PlayerFilter,
    },
    EndOfCombat,
    BeginningOfEndStep {
        player: PlayerFilter,
        surface: EndStepSurface,
    },
    BeginningOfMainPhase {
        player: PlayerFilter,
        surface: MainPhaseSurface,
    },
    BeginningOfPrecombatMainPhase {
        player: PlayerFilter,
    },
    BeginningOfPostcombatMainPhase {
        player: PlayerFilter,
        surface: PostcombatMainPhaseSurface,
    },
    DayNightChanged,
    /// "Whenever damage that would be dealt to you is prevented" (Selfless
    /// Squire): any prevention of damage to a matching player (CR 615.13).
    DamageToPlayerPrevented {
        player: PlayerFilter,
    },
    /// "When damage is prevented this way" on a permanent whose own static
    /// prevention did it (Phyrexian Vindicator).
    DamagePreventedBySource {
        source_filter: Option<ObjectFilter>,
    },
    ThisEntersBattlefield,
    ThisTransforms {
        destination_name: Option<String>,
    },
    ThisTransformsWithSurface {
        surface: SourceReferenceSurface,
        destination_name: Option<String>,
    },
    /// "Whenever a permanent you control transforms": any permanent matching
    /// `filter` transforms (CR 701.27).
    PermanentTransforms {
        filter: ObjectFilter,
    },
    PermanentTransformsFromNamedActivation { filter: ObjectFilter, label: String },
    YouCastThisSpell,
    /// A completed custom-labelled operation, independent of keyword identity.
    NamedAction {
        label: String,
        player: PlayerFilter,
        source_filter: ObjectFilter,
        object_filter: Option<ObjectFilter>,
        #[cfg_attr(feature = "serde", serde(default))]
        minimum_amount: u32,
    },
    NamedActionParticipant {
        label: String,
        player: PlayerFilter,
        participant_filter: ObjectFilter,
        performer_filter: Option<ObjectFilter>,
        one_or_more: bool,
    },
    KeywordActionMatchingObject {
        action: KeywordActionKind,
        player: PlayerFilter,
        filter: ObjectFilter,
    },
    KeywordActionMatchingObjectDuringYourTurn {
        action: KeywordActionKind,
        player: PlayerFilter,
        filter: ObjectFilter,
    },
    KeywordActionMatchingTaggedObject {
        action: KeywordActionKind,
        player: PlayerFilter,
        source_filter: ObjectFilter,
        object_tag: TagKey,
        object_filter: ObjectFilter,
        during_your_main_phase: bool,
    },
    KeywordAction {
        action: KeywordActionKind,
        player: PlayerFilter,
    },
    KeywordActionDuringYourTurn {
        action: KeywordActionKind,
        player: PlayerFilter,
    },
    KeywordActionFromSource {
        action: KeywordActionKind,
        player: PlayerFilter,
    },
    WinsClash {
        player: PlayerFilter,
        surface: ClashWinTriggerSurface,
    },
    Expend {
        amount: u32,
        player: PlayerFilter,
    },
    SagaChapter {
        chapters: Vec<u32>,
    },
    /// CR 309.4c: a dungeon room ability, "When you move your venture marker
    /// into this room, [effect]." The printed room name (CR 309.4b) and the
    /// rooms its arrows lead to (CR 309.5a) travel with the ability, so a
    /// dungeon's room graph is carried by its compiled room abilities.
    DungeonRoom {
        room: String,
        leads_to: Vec<String>,
    },
    FinalChapterAbilityResolved {
        filter: ObjectFilter,
    },
    Custom {
        id: String,
        label: String,
    },
    Either {
        left: Box<Trigger>,
        right: Box<Trigger>,
    },
    ZoneChange(ZoneChangeTrigger),
    PlayerGetsCounters(PlayerGetsCountersTrigger),
    CounterPutOn(CounterPutOnTrigger),
    NthCounterPutOn {
        filter: ObjectFilter,
        counter_type: CounterType,
        counter_number: u32,
    },
    CounterRemovedFrom(CounterRemovedFromTrigger),
    PlayerRollsToVisitAttractions {
        player: PlayerFilter,
    },
    PermanentBecomesUntapped {
        filter: ObjectFilter,
        #[cfg_attr(feature = "serde", serde(default))]
        one_or_more: bool,
    },
    PlayerChangesTapState {
        player: PlayerFilter,
        filter: ObjectFilter,
        tapped: bool,
        one_or_more: bool,
        during_untap_step: Option<PlayerFilter>,
    },
    AttachmentChanged {
        attachment: ObjectFilter,
        recipient: ObjectFilter,
        attached: bool,
    },
    PhasingChanged { filter: ObjectFilter, phased_in: bool, one_or_more: bool },
    /// An actual mill action, distinct from an arbitrary library-zone change.
    CardsMilled {
        player: PlayerFilter,
        filter: Option<ObjectFilter>,
        one_or_more: bool,
        per_player: bool,
    },
    PlayerAttackDeclaration {
        attacker: PlayerFilter,
        defender: PlayerFilter,
        grouping: PlayerAttackGrouping,
    },
    PlayerGainsLife {
        player: PlayerFilter,
        during_turn: Option<PlayerFilter>,
    },
    PlayerDrawsCardDuringTurn { player: PlayerFilter, during_turn: PlayerFilter },
    PlayerDrawsFirstCardInOwnDrawStep { player: PlayerFilter },
    ControlChanged(ControlChangeTrigger),
    RingBearerChosen { player: PlayerFilter },
    /// A player target is distinct from a targeted permanent.
    PlayerBecomesTargeted { player: PlayerFilter, source_controller: PlayerFilter, source_kind: crate::filter_model::StackObjectKind },
    /// Targets of an ability whose physical source has these characteristics.
    /// The source's controller is not necessarily the ability's controller.
    BecomesTargetedByAbilitySource { target: ObjectFilter, source: ObjectFilter },
    /// Completed post-transformation characteristics, distinct from the subject surface.
    PermanentTransformsInto { filter: ObjectFilter, destination: ObjectFilter },
    PermanentMutates { filter: ObjectFilter },
    /// The actor need not control the permanent they turn face up.
    PlayerTurnsFaceUp { player: PlayerFilter, filter: ObjectFilter },
    PlayerRollsResultMatching { player: PlayerFilter, result: Comparison, natural: bool },
    PlayerRollsNthDie { player: PlayerFilter, ordinal: u32 },
    /// CR506.6: alone relative to this directly attacked player.
    AttacksPlayerAlone { filter: ObjectFilter },
    BecomesBlockedOneOrMore { filter: ObjectFilter },
    KeywordActionMatchingObjectOneOrMore { action: KeywordActionKind, player: PlayerFilter, filter: ObjectFilter },
    PlayerPaysLife { player: PlayerFilter },
    PlayerBecomesMonarch { player: PlayerFilter },
    /// One arm of an "A or B" trigger that functions only while its source is
    /// in one of `zones` (CR 113.6). The union ability's functional zones are
    /// the union of its arms; each arm keeps its own zones through this gate
    /// ("When you cycle this card or cycle another card while this
    /// enchantment is on the battlefield", "When you cast or cycle ~").
    /// Appended to preserve serialized variant ordinals.
    ZoneGated { trigger: Box<Trigger>, zones: Vec<Zone> },
    PermanentTappedToPayCost { filter: ObjectFilter, cost_kind: crate::OptionalCostKind },
    /// "Whenever the final chapter ability of a Saga you control triggers"
    /// (CR 714.2d): a chapter ability carrying the greatest chapter number of
    /// a matching source triggers. Appended to preserve serialized ordinals.
    FinalChapterAbilityTriggers { filter: ObjectFilter },
    /// Any completed spell/ability stack insertion, including copies.
    StackObjectAdded,
    /// A state condition evaluated separately for each matching object.
    StateBasedObjects { filter: ObjectFilter, display: String },
    PlayerAddsManaFromSource {
        player: PlayerFilter,
        filter: ObjectFilter,
    },
    /// Appended: a player recipient has no object snapshot.
    AttachmentChangedToPlayer { attachment: ObjectFilter, recipient: PlayerFilter, attached: bool },
    PermanentTransformsFromOwnNamedActivation { filter: ObjectFilter, label: String, activator: Option<PlayerFilter> },
    /// Append-only: a continuing permanent acquires an actual characteristic.
    CharacteristicGained(CharacteristicGainTrigger),
    SpellResolves { controller: PlayerFilter },
    /// Append-only. "Whenever this and at least one other <filter> become
    /// tapped": the source's own tap, when the same simultaneous action
    /// (CR 603.2c) also tapped another matching permanent.
    SourceAndOtherBecomeTapped { other: ObjectFilter },
    PlayerRollsPlanarDie { player: PlayerFilter },
}

/// The player mentioned as gaining or losing control is distinct from the
/// permanent's owner, and a gain may further qualify its previous controller.
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, TagKeyWalk, Hash)]
pub enum ControlChangeDirection {
    Gained { player: PlayerFilter, from: Option<PlayerFilter> },
    Lost { player: PlayerFilter },
}

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, TagKeyWalk, Hash)]
pub struct ControlChangeTrigger {
    pub filter: ObjectFilter,
    pub change: ControlChangeDirection,
}


#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, TagKeyWalk, Hash)]
pub enum TriggerIntroSurface {
    When,
    Whenever,
    At,
}

impl TriggerIntroSurface {
    fn as_str(self) -> &'static str {
        match self {
            Self::When => "When",
            Self::Whenever => "Whenever",
            Self::At => "At",
        }
    }
}

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, TagKeyWalk, Hash)]
pub struct Trigger {
    pub label: String,
    pub kind: TriggerKind,
    pub intro_surface: Option<TriggerIntroSurface>,
}

impl Trigger {
    pub fn player_becomes_monarch(player:PlayerFilter)->Self{Self::typed("player_becomes_monarch",TriggerKind::PlayerBecomesMonarch{player})}

    pub fn new<T: CompilerTriggerMatcher>(matcher: T) -> Self {
        matcher.into_trigger()
    }

    pub fn state_based(display: impl Into<String>) -> Self {
        let display = display.into();
        Self::typed(display.clone(), TriggerKind::StateBased { display })
    }

    /// A union of alternative trigger events ("Whenever A or B").
    pub fn any_of(branches: Vec<Trigger>) -> Self {
        let label = branches
            .iter()
            .enumerate()
            .map(|(idx, branch)| {
                if idx == 0 {
                    branch.label.clone()
                } else {
                    ["Whenever ", "When ", "At "]
                        .into_iter()
                        .find_map(|prefix| branch.label.strip_prefix(prefix).map(str::to_string))
                        .unwrap_or_else(|| branch.label.clone())
                }
            })
            .collect::<Vec<_>>()
            .join(" or ");
        Self::typed(label, TriggerKind::AnyOf(branches))
    }

    fn typed(label: impl Into<String>, kind: TriggerKind) -> Self {
        Self {
            label: label.into(),
            kind,
            intro_surface: None,
        }
    }

    pub fn with_intro_surface(mut self, intro: TriggerIntroSurface) -> Self {
        self.intro_surface = Some(intro);
        self
    }

    /// Preserve the authored trigger wording while retaining the typed matcher.
    ///
    /// Most trigger constructors use an internal label because their display
    /// is reconstructed elsewhere.  Front-end lowering sometimes has a more
    /// precise authored surface (for example, a zone-change provenance clause
    /// or an object/player damage union), so let it attach that presentation
    /// without replacing the runtime trigger kind.
    pub fn with_display_label(mut self, label: impl Into<String>) -> Self {
        self.label = label.into();
        self
    }

    pub fn this_attacks() -> Self {
        Self::typed("this_attacks", TriggerKind::ThisAttacks)
    }
    pub fn condition_qualified(
        trigger: Trigger,
        condition: Condition,
        surface: impl Into<String>,
    ) -> Self {
        Self::typed(
            "condition_qualified",
            TriggerKind::ConditionQualified {
                trigger: Box::new(trigger),
                condition,
                surface: surface.into(),
                stun_counter_reminder_surface: false,
            },
        )
    }
    pub fn this_attacks_while_you_control(filter: ObjectFilter) -> Self {
        Self::typed(
            "this_attacks_while_you_control",
            TriggerKind::ThisAttacksWhileYouControl { filter },
        )
    }
    pub fn this_and_another_attack_different_players() -> Self {
        Self::typed(
            "this_and_another_attack_different_players",
            TriggerKind::ThisAndAnotherAttackDifferentPlayers,
        )
    }
    pub fn this_attacks_player_who_controls_at_least(count: usize, filter: ObjectFilter) -> Self {
        Self::typed(
            "this_attacks_player_who_controls_at_least",
            TriggerKind::ThisAttacksPlayerWhoControlsAtLeast { count, filter },
        )
    }
    pub fn this_attacks_player_with_most_life() -> Self {
        Self::typed(
            "this_attacks_player_with_most_life",
            TriggerKind::ThisAttacksPlayerWithMostLife,
        )
    }
    pub fn this_attacks_with_greater_power() -> Self {
        Self::typed(
            "this_attacks_with_greater_power",
            TriggerKind::ThisAttacksWithGreaterPower,
        )
    }
    pub fn this_attacks_with_n_others_display_subject(
        count: usize,
        display_subject: Option<String>,
    ) -> Self {
        Self::this_attacks_with_n_others_display_subject_and_filter(count, display_subject, None)
    }

    pub fn this_attacks_with_n_others_display_subject_and_filter(
        count: usize,
        display_subject: Option<String>,
        other_filter: Option<ObjectFilter>,
    ) -> Self {
        Self::this_attacks_with_n_others_display_subject_filter_and_other_surface(
            count,
            display_subject,
            other_filter,
            true,
        )
    }

    pub fn this_attacks_with_n_others_display_subject_filter_and_other_surface(
        count: usize,
        display_subject: Option<String>,
        other_filter: Option<ObjectFilter>,
        other_surface: bool,
    ) -> Self {
        Self::typed(
            "this_attacks_with_n_others",
            TriggerKind::ThisAttacksWithNOthers {
                count,
                display_subject,
                other_filter,
                other_surface,
                subject_filter: None,
            },
        )
    }

    /// "Whenever [subject] and at least N other creatures attack" where the
    /// subject is a filtered object (such as the equipped creature) rather
    /// than the source itself.
    pub fn filtered_subject_attacks_with_n_others(
        subject_filter: ObjectFilter,
        count: usize,
        display_subject: Option<String>,
        other_filter: Option<ObjectFilter>,
        other_surface: bool,
    ) -> Self {
        Self::typed(
            "this_attacks_with_n_others",
            TriggerKind::ThisAttacksWithNOthers {
                count,
                display_subject,
                other_filter,
                other_surface,
                subject_filter: Some(subject_filter),
            },
        )
    }
    pub fn this_attacks_with_exact_n_others(count: usize) -> Self {
        Self::typed(
            "this_attacks_with_exact_n_others",
            TriggerKind::ThisAttacksWithExactNOthers { count },
        )
    }
    pub fn this_attacks_and_isnt_blocked() -> Self {
        Self::typed(
            "this_attacks_and_isnt_blocked",
            TriggerKind::ThisAttacksAndIsntBlocked,
        )
    }
    pub fn this_attacks_while_saddled() -> Self {
        Self::typed(
            "this_attacks_while_saddled",
            TriggerKind::ThisAttacksWhileSaddled,
        )
    }
    pub fn attacks(filter: ObjectFilter) -> Self {
        Self::typed("attacks", TriggerKind::Attacks { filter })
    }
    pub fn attacks_and_isnt_blocked(filter: ObjectFilter) -> Self {
        Self::typed(
            "attacks_and_isnt_blocked",
            TriggerKind::AttacksAndIsntBlocked { filter },
        )
    }
    pub fn attacks_and_isnt_blocked_one_or_more(filter: ObjectFilter) -> Self {
        Self::typed(
            "attacks_and_isnt_blocked_one_or_more",
            TriggerKind::AttacksAndIsntBlockedOneOrMore { filter },
        )
    }
    pub fn attacks_while_saddled(filter: ObjectFilter) -> Self {
        Self::typed(
            "attacks_while_saddled",
            TriggerKind::AttacksWhileSaddled { filter },
        )
    }
    pub fn attacks_one_or_more(filter: ObjectFilter) -> Self {
        Self::typed(
            "attacks_one_or_more",
            TriggerKind::AttacksOneOrMore { filter },
        )
    }
    pub fn players_attacked_one_or_more(player_filter: PlayerFilter) -> Self {
        Self::typed(
            "players_attacked_one_or_more",
            TriggerKind::PlayersAttackedOneOrMore { player_filter },
        )
    }
    pub fn player_attacks_one_or_more(
        attacker: PlayerFilter,
        target: AttackTargetRestriction,
    ) -> Self {
        Self::typed(
            "player_attacks_one_or_more",
            TriggerKind::PlayerAttacksOneOrMore { attacker, target },
        )
    }
    pub fn player_attacks_target_with_one_or_more(
        attacker: PlayerFilter,
        target: AttackTargetRestriction,
    ) -> Self {
        Self::typed(
            "player_attacks_target_with_one_or_more",
            TriggerKind::PlayerAttacksTargetWithOneOrMore { attacker, target },
        )
    }
    pub fn attacks_one_or_more_with_min_total(
        filter: ObjectFilter,
        min_total_attackers: usize,
    ) -> Self {
        Self::typed(
            "attacks_one_or_more_with_min_total",
            TriggerKind::AttacksOneOrMoreWithMinTotal {
                filter,
                min_total_attackers,
                per_attacking_player: false,
            },
        )
    }
    /// "Whenever [a player] attacks with [N or more] [creatures]": grouped
    /// per attacking player.
    pub fn player_attacks_with_min_total(
        filter: ObjectFilter,
        min_total_attackers: usize,
    ) -> Self {
        Self::typed(
            "attacks_one_or_more_with_min_total",
            TriggerKind::AttacksOneOrMoreWithMinTotal {
                filter,
                min_total_attackers,
                per_attacking_player: true,
            },
        )
    }
    pub fn attacks_one_or_more_with_exact_total(
        filter: ObjectFilter,
        total_attackers: usize,
    ) -> Self {
        Self::typed(
            "attacks_one_or_more_with_exact_total",
            TriggerKind::AttacksOneOrMoreWithExactTotal {
                filter,
                total_attackers,
            },
        )
    }
    pub fn attacks_one_or_more_with_aggregate(
        filter: ObjectFilter,
        metric: ChoiceAggregateMetric,
        comparison: Comparison,
    ) -> Self {
        Self::typed(
            "attacks_one_or_more_with_aggregate",
            TriggerKind::AttacksOneOrMoreWithAggregate {
                filter,
                metric,
                comparison,
            },
        )
    }
    pub fn attacks_player_alone(filter: ObjectFilter) -> Self {
        Self::typed("attacks_player_alone", TriggerKind::AttacksPlayerAlone { filter })
    }
    pub fn becomes_blocked_one_or_more(filter: ObjectFilter) -> Self {
        Self::typed("becomes_blocked_one_or_more", TriggerKind::BecomesBlockedOneOrMore { filter })
    }
    pub fn keyword_action_matching_object_one_or_more(action: KeywordActionKind, player: PlayerFilter, filter: ObjectFilter) -> Self {
        Self::typed("keyword_action_matching_object_one_or_more", TriggerKind::KeywordActionMatchingObjectOneOrMore { action, player, filter })
    }

    pub fn attacks_alone(filter: ObjectFilter) -> Self {
        Self::typed("attacks_alone", TriggerKind::AttacksAlone { filter })
    }
    pub fn attacks_you(filter: ObjectFilter) -> Self {
        Self::typed("attacks_you", TriggerKind::AttacksYou { filter })
    }
    pub fn attacks_you_one_or_more(filter: ObjectFilter) -> Self {
        Self::typed(
            "attacks_you_one_or_more",
            TriggerKind::AttacksYouOneOrMore { filter },
        )
    }
    pub fn this_blocks() -> Self {
        Self::typed("this_blocks", TriggerKind::ThisBlocks)
    }
    pub fn this_blocks_object(filter: ObjectFilter) -> Self {
        Self::typed(
            "this_blocks_object",
            TriggerKind::ThisBlocksObject {
                filter,
                min_blocked_objects: None,
            },
        )
    }
    pub fn this_blocks_objects_with_minimum(
        filter: ObjectFilter,
        min_blocked_objects: usize,
    ) -> Self {
        Self::typed(
            "this_blocks_objects_with_minimum",
            TriggerKind::ThisBlocksObject {
                filter,
                min_blocked_objects: Some(min_blocked_objects.max(1)),
            },
        )
    }
    pub fn blocks(filter: ObjectFilter) -> Self {
        Self::typed("blocks", TriggerKind::Blocks { filter })
    }
    pub fn blocks_one_or_more(filter: ObjectFilter) -> Self {
        Self::typed(
            "blocks_one_or_more",
            TriggerKind::BlocksOneOrMore { filter },
        )
    }
    pub fn blocks_or_becomes_blocked_by_object(subject: ObjectFilter, other: ObjectFilter) -> Self {
        Self::typed(
            "blocks_or_becomes_blocked_by_object",
            TriggerKind::BlocksOrBecomesBlockedByObject { subject, other },
        )
    }
    pub fn blocks_object_with_lesser_power(blocker: ObjectFilter, blocked: ObjectFilter) -> Self {
        Self::typed(
            "blocks_object_with_lesser_power",
            TriggerKind::BlocksObjectWithLesserPower { blocker, blocked },
        )
    }
    pub fn blocks_object(blocker: ObjectFilter, blocked: ObjectFilter) -> Self {
        Self::typed(
            "blocks_object",
            TriggerKind::BlocksObject { blocker, blocked },
        )
    }
    pub fn this_becomes_blocked() -> Self {
        Self::typed("this_becomes_blocked", TriggerKind::ThisBecomesBlocked)
    }
    pub fn becomes_blocked(filter: ObjectFilter) -> Self {
        Self::typed("becomes_blocked", TriggerKind::BecomesBlocked { filter })
    }
    pub fn this_becomes_blocked_by_object(filter: ObjectFilter) -> Self {
        Self::typed(
            "this_becomes_blocked_by_object",
            TriggerKind::ThisBecomesBlockedByObject { filter },
        )
    }
    pub fn becomes_blocked_by_object_with_lesser_power(
        blocked: ObjectFilter,
        blocker: ObjectFilter,
    ) -> Self {
        Self::typed(
            "becomes_blocked_by_object_with_lesser_power",
            TriggerKind::BecomesBlockedByObjectWithLesserPower { blocked, blocker },
        )
    }
    pub fn this_dies() -> Self {
        Self::typed("this_dies", TriggerKind::ThisDies)
    }
    pub fn this_dies_or_is_exiled() -> Self {
        Self::typed("this_dies_or_is_exiled", TriggerKind::ThisDiesOrIsExiled)
    }
    pub fn this_dies_or_is_exiled_with_surface(surface: SourceReferenceSurface) -> Self {
        Self::typed(
            "this_dies_or_is_exiled",
            TriggerKind::ThisDiesOrIsExiledWithSurface { surface },
        )
    }
    pub fn this_leaves_battlefield() -> Self {
        Self::typed(
            "this_leaves_battlefield",
            TriggerKind::ThisLeavesBattlefield,
        )
    }
    pub fn player_attack_declaration(
        attacker: PlayerFilter,
        defender: PlayerFilter,
        grouping: PlayerAttackGrouping,
    ) -> Self {
        Self::typed(
            "player_attack_declaration",
            TriggerKind::PlayerAttackDeclaration { attacker, defender, grouping },
        )
    }
    pub fn cards_milled(player: PlayerFilter, filter: Option<ObjectFilter>, one_or_more: bool, per_player: bool) -> Self {
        Self::typed("cards_milled", TriggerKind::CardsMilled { player, filter, one_or_more, per_player })
    }

    pub fn phasing_changed(filter: ObjectFilter, phased_in: bool, one_or_more: bool) -> Self {
        Self::typed("phasing_changed", TriggerKind::PhasingChanged { filter, phased_in, one_or_more })
    }
    pub fn this_phases_out() -> Self {
        Self::typed("When this phases out", TriggerKind::ThisPhasesOut)
    }
    pub fn source_mana_ability_resolves() -> Self {
        Self::typed(
            "Whenever a mana ability of this creature resolves",
            TriggerKind::SourceManaAbilityResolves,
        )
    }
    pub fn this_mutates() -> Self {
        Self::typed("this_mutates", TriggerKind::ThisMutates)
    }
    pub fn leaves_battlefield(filter: ObjectFilter) -> Self {
        Self::typed(
            "leaves_battlefield",
            TriggerKind::LeavesBattlefield { filter },
        )
    }
    pub fn this_becomes_monstrous() -> Self {
        Self::typed("this_becomes_monstrous", TriggerKind::ThisBecomesMonstrous)
    }
    pub fn class_becomes_level(level: u32) -> Self {
        Self::typed(
            "class_becomes_level",
            TriggerKind::ClassBecomesLevel { level },
        )
    }
    pub fn player_changes_tap_state(
        player: PlayerFilter, filter: ObjectFilter, tapped: bool, one_or_more: bool,
        during_untap_step: Option<PlayerFilter>,
    ) -> Self {
        Self::typed("player_changes_tap_state", TriggerKind::PlayerChangesTapState {
            player, filter, tapped, one_or_more, during_untap_step,
        })
    }
    pub fn becomes_targeted_by_ability_source(target: ObjectFilter, source: ObjectFilter) -> Self {
        Self::typed("becomes_targeted_by_ability_source", TriggerKind::BecomesTargetedByAbilitySource { target, source })
    }

    pub fn player_becomes_targeted(player: PlayerFilter, source_controller: PlayerFilter, source_kind: crate::filter_model::StackObjectKind) -> Self {
        Self::typed("player_becomes_targeted", TriggerKind::PlayerBecomesTargeted { player, source_controller, source_kind })
    }
    pub fn ring_bearer_chosen(player: PlayerFilter) -> Self {
        Self::typed("ring_bearer_chosen", TriggerKind::RingBearerChosen { player })
    }
    pub fn control_changed(trigger: ControlChangeTrigger) -> Self {
        Self::typed("control_changed", TriggerKind::ControlChanged(trigger))
    }
    pub fn attachment_changed_to_player(attachment: ObjectFilter, recipient: PlayerFilter, attached: bool) -> Self {
        Self::typed("attachment_changed_to_player", TriggerKind::AttachmentChangedToPlayer { attachment, recipient, attached })
    }
    pub fn attachment_changed(attachment: ObjectFilter, recipient: ObjectFilter, attached: bool) -> Self {
        Self::typed("attachment_changed", TriggerKind::AttachmentChanged { attachment, recipient, attached })
    }
    pub fn becomes_tapped() -> Self {
        Self::typed("becomes_tapped", TriggerKind::BecomesTapped)
    }
    pub fn permanent_becomes_tapped(filter: ObjectFilter) -> Self {
        Self::typed(
            "permanent_becomes_tapped",
            TriggerKind::PermanentBecomesTapped {
                filter,
                one_or_more: false,
            },
        )
    }
    pub fn permanent_tapped_to_pay_cost(filter: ObjectFilter, cost_kind: crate::OptionalCostKind) -> Self {
        Self::typed("permanent_tapped_to_pay_cost", TriggerKind::PermanentTappedToPayCost { filter, cost_kind })
    }
    pub fn becomes_untapped() -> Self {
        Self::typed("becomes_untapped", TriggerKind::BecomesUntapped)
    }
    pub fn permanent_becomes_tapped_one_or_more(filter: ObjectFilter) -> Self {
        Self::typed(
            "permanent_becomes_tapped",
            TriggerKind::PermanentBecomesTapped { filter, one_or_more: true },
        )
    }
    pub fn source_and_other_become_tapped(other: ObjectFilter) -> Self {
        Self::typed("source_and_other_become_tapped", TriggerKind::SourceAndOtherBecomeTapped { other })
    }
    pub fn permanent_becomes_untapped(filter: ObjectFilter, one_or_more: bool) -> Self {
        Self::typed(
            "permanent_becomes_untapped",
            TriggerKind::PermanentBecomesUntapped { filter, one_or_more },
        )
    }
    pub fn this_is_turned_face_up() -> Self {
        Self::typed("this_is_turned_face_up", TriggerKind::ThisIsTurnedFaceUp)
    }
    pub fn turned_face_up(filter: ObjectFilter) -> Self {
        Self::typed("turned_face_up", TriggerKind::TurnedFaceUp { filter })
    }
    pub fn state_based_objects(filter: ObjectFilter, display: String) -> Self {
        Self::typed(display.clone(), TriggerKind::StateBasedObjects { filter, display })
    }

    pub fn stack_object_added() -> Self {
        Self::typed("stack_object_added", TriggerKind::StackObjectAdded)
    }

    pub fn becomes_targeted() -> Self {
        Self::typed("becomes_targeted", TriggerKind::BecomesTargeted)
    }
    pub fn becomes_targeted_object(filter: ObjectFilter) -> Self {
        Self::typed(
            "becomes_targeted_object",
            TriggerKind::BecomesTargetedObject { filter },
        )
    }
    pub fn becomes_targeted_by_spell(filter: ObjectFilter) -> Self {
        Self::typed(
            "becomes_targeted_by_spell",
            TriggerKind::BecomesTargetedBySpell { filter },
        )
    }
    pub fn becomes_targeted_by_stack_object(filter: ObjectFilter) -> Self {
        Self::typed(
            "becomes_targeted_by_stack_object",
            TriggerKind::BecomesTargetedByStackObject { filter },
        )
    }
    pub fn becomes_targeted_object_by_stack_object(
        target: ObjectFilter,
        source: ObjectFilter,
    ) -> Self {
        Self::typed(
            "becomes_targeted_object_by_stack_object",
            TriggerKind::BecomesTargetedObjectByStackObject { target, source },
        )
    }
    pub fn becomes_targeted_by_source_controller(
        target: ObjectFilter,
        controller: PlayerFilter,
    ) -> Self {
        Self::typed(
            "becomes_targeted_by_source_controller",
            TriggerKind::BecomesTargetedBySourceController { target, controller },
        )
    }
    pub fn player_or_object_becomes_targeted_by_source_controller(
        player: PlayerFilter,
        object: ObjectFilter,
        controller: PlayerFilter,
        source_kind: crate::filter_model::StackObjectKind,
    ) -> Self {
        Self::player_or_object_becomes_targeted_by_source_controller_batched(
            player,
            object,
            controller,
            source_kind,
            false,
        )
    }
    /// "Whenever you and/or at least one permanent you control becomes the
    /// target ...": with `once_per_stack_object`, one trigger per spell or
    /// ability instead of one per matching target.
    pub fn player_or_object_becomes_targeted_by_source_controller_batched(
        player: PlayerFilter,
        object: ObjectFilter,
        controller: PlayerFilter,
        source_kind: crate::filter_model::StackObjectKind,
        once_per_stack_object: bool,
    ) -> Self {
        let controller_text = match controller {
            PlayerFilter::You => "you control",
            PlayerFilter::Opponent => "an opponent controls",
            _ => "a player controls",
        };
        if once_per_stack_object
            && player == PlayerFilter::Any
            && controller == PlayerFilter::Any
            && object == ObjectFilter::default()
            && source_kind == crate::filter_model::StackObjectKind::SpellOrAbility
        {
            return Self::typed(
                "Whenever a player chooses one or more targets".to_string(),
                TriggerKind::PlayerOrObjectBecomesTargetedBySourceController {
                    player,
                    object,
                    controller,
                    source_kind,
                    once_per_stack_object,
                },
            );
        }
        let object_text = object.description();
        let object_text = if once_per_stack_object {
            object_text
                .strip_prefix("a ")
                .or_else(|| object_text.strip_prefix("an "))
                .unwrap_or(&object_text)
                .to_string()
        } else {
            object_text
        };
        Self::typed(
            format!(
                "Whenever {} {} {} becomes the target of {} {}",
                crate::filter_model::describe_player_filter(&player),
                if once_per_stack_object {
                    "and/or at least one"
                } else {
                    "or"
                },
                object_text,
                match source_kind {
                    crate::filter_model::StackObjectKind::Spell => "a spell",
                    crate::filter_model::StackObjectKind::SpellOrAbility => "a spell or ability",
                    _ => "an ability",
                },
                controller_text
            ),
            TriggerKind::PlayerOrObjectBecomesTargetedBySourceController {
                player,
                object,
                controller,
                source_kind,
                once_per_stack_object,
            },
        )
    }
    pub fn this_deals_damage() -> Self {
        Self::typed("this_deals_damage", TriggerKind::ThisDealsDamage)
    }
    pub fn this_deals_damage_to_player(player: PlayerFilter, amount: Option<Comparison>) -> Self {
        Self::typed(
            "this_deals_damage_to_player",
            TriggerKind::ThisDealsDamageToPlayer { player, amount },
        )
    }
    pub fn this_deals_damage_to(filter: ObjectFilter) -> Self {
        Self::typed(
            "this_deals_damage_to",
            TriggerKind::ThisDealsDamageTo { filter },
        )
    }
    pub fn this_deals_combat_damage() -> Self {
        Self::typed(
            "this_deals_combat_damage",
            TriggerKind::ThisDealsCombatDamage,
        )
    }
    pub fn this_deals_combat_damage_to(filter: ObjectFilter) -> Self {
        Self::typed(
            "this_deals_combat_damage_to",
            TriggerKind::ThisDealsCombatDamageTo { filter },
        )
    }
    pub fn this_deals_combat_damage_to_player(player: PlayerFilter) -> Self {
        Self::typed(
            "this_deals_combat_damage_to_player",
            TriggerKind::ThisDealsCombatDamageToPlayer {
                player,
                source_surface: None,
            },
        )
    }
    pub fn this_deals_combat_damage_to_player_with_surface(
        player: PlayerFilter,
        source_surface: SourceReferenceSurface,
    ) -> Self {
        Self::typed(
            "this_deals_combat_damage_to_player",
            TriggerKind::ThisDealsCombatDamageToPlayer {
                player,
                source_surface: Some(source_surface),
            },
        )
    }
    pub fn deals_damage(filter: ObjectFilter) -> Self {
        Self::deals_damage_with_source_surface(filter, DamageSourceSurface::Filter)
    }
    pub fn deals_damage_with_source_surface(
        filter: ObjectFilter,
        source_surface: DamageSourceSurface,
    ) -> Self {
        Self::typed(
            "deals_damage",
            TriggerKind::DealsDamage {
                filter,
                source_surface,
            },
        )
    }
    pub fn deals_damage_to(source: ObjectFilter, target: ObjectFilter) -> Self {
        Self::deals_damage_to_with_source_surface(source, target, DamageSourceSurface::Filter)
    }
    pub fn deals_damage_to_with_source_surface(
        source: ObjectFilter,
        target: ObjectFilter,
        source_surface: DamageSourceSurface,
    ) -> Self {
        Self::typed(
            "deals_damage_to",
            TriggerKind::DealsDamageTo {
                source,
                target,
                source_surface,
                recipient_is_source_target: false,
                noncombat_only: false,
                amount_equals_target_toughness: false,
            },
        )
    }
    /// "Whenever <source> deals noncombat damage to <object> equal to that
    /// object's toughness" (Taii Wakeen).
    pub fn deals_damage_to_qualified(
        source: ObjectFilter,
        target: ObjectFilter,
        source_surface: DamageSourceSurface,
        noncombat_only: bool,
        amount_equals_target_toughness: bool,
    ) -> Self {
        Self::typed(
            "deals_damage_to",
            TriggerKind::DealsDamageTo {
                source,
                target,
                source_surface,
                recipient_is_source_target: false,
                noncombat_only,
                amount_equals_target_toughness,
            },
        )
    }
    /// "Whenever <source> that targets only <object> deals damage to that
    /// <object>": the recipient is one of the source's own targets.
    pub fn deals_damage_to_source_target(source: ObjectFilter, target: ObjectFilter) -> Self {
        Self::typed(
            "deals_damage_to",
            TriggerKind::DealsDamageTo {
                source,
                target,
                source_surface: DamageSourceSurface::Filter,
                recipient_is_source_target: true,
                noncombat_only: false,
                amount_equals_target_toughness: false,
            },
        )
    }
    pub fn deals_damage_to_player(source: ObjectFilter, player: PlayerFilter) -> Self {
        Self::deals_damage_to_player_with_source_surface(
            source,
            player,
            DamageSourceSurface::Filter,
        )
    }
    pub fn deals_damage_to_player_with_source_surface(
        source: ObjectFilter,
        player: PlayerFilter,
        source_surface: DamageSourceSurface,
    ) -> Self {
        let source_description = match source_surface {
            DamageSourceSurface::Source => "this source".to_string(),
            DamageSourceSurface::Filter | DamageSourceSurface::PassiveBy => {
                if source == ObjectFilter::default() {
                    "a source".to_string()
                } else {
                    source.description()
                }
            }
        };
        let label = if source_surface == DamageSourceSurface::PassiveBy {
            format!(
                "Whenever {} is dealt damage by {source_description}",
                player.description()
            )
        } else {
            format!(
                "Whenever {source_description} deals damage to {}",
                player.description()
            )
        };
        Self::typed(
            label,
            TriggerKind::DealsDamageToPlayer {
                source,
                player,
                source_surface,
                damaged_player_one_or_more: false,
            },
        )
    }
    /// "Whenever one or more [sources] deal damage to your opponents": one
    /// trigger for the whole simultaneous damage batch.
    pub fn deals_damage_to_players_one_or_more(
        source: ObjectFilter,
        player: PlayerFilter,
        source_surface: DamageSourceSurface,
    ) -> Self {
        let mut trigger =
            Self::deals_damage_to_player_with_source_surface(source, player, source_surface);
        if let TriggerKind::DealsDamageToPlayer {
            damaged_player_one_or_more,
            ..
        } = &mut trigger.kind
        {
            *damaged_player_one_or_more = true;
        }
        trigger
    }
    pub fn deals_exact_damage_to_object_or_player_with_source_surface(
        source: ObjectFilter,
        object: ObjectFilter,
        player: PlayerFilter,
        player_first: bool,
        amount: u32,
        source_surface: DamageSourceSurface,
    ) -> Self {
        Self::typed(
            "deals_exact_damage_to_object_or_player",
            TriggerKind::DealsExactDamageToObjectOrPlayer {
                source,
                object,
                player,
                player_first,
                amount,
                source_surface,
            },
        )
    }
    pub fn deals_noncombat_damage_to_player(source: ObjectFilter, player: PlayerFilter) -> Self {
        Self::deals_noncombat_damage_to_player_with_source_surface(
            source,
            player,
            DamageSourceSurface::Filter,
        )
    }
    pub fn deals_noncombat_damage_to_player_with_source_surface(
        source: ObjectFilter,
        player: PlayerFilter,
        source_surface: DamageSourceSurface,
    ) -> Self {
        Self::deals_noncombat_damage_to_player_qualified(
            source,
            player,
            source_surface,
            false,
            None,
        )
    }
    pub fn deals_noncombat_damage_to_player_qualified(
        source: ObjectFilter,
        player: PlayerFilter,
        source_surface: DamageSourceSurface,
        damaged_player_one_or_more: bool,
        during_turn: Option<PlayerFilter>,
    ) -> Self {
        Self::typed(
            "deals_noncombat_damage_to_player",
            TriggerKind::DealsNoncombatDamageToPlayer {
                source,
                player,
                source_surface,
                damaged_player_one_or_more,
                during_turn,
            },
        )
    }
    pub fn deals_combat_damage(filter: ObjectFilter) -> Self {
        Self::typed(
            "deals_combat_damage",
            TriggerKind::DealsCombatDamage { filter },
        )
    }
    pub fn deals_combat_damage_to(source: ObjectFilter, target: ObjectFilter) -> Self {
        Self::typed(
            "deals_combat_damage_to",
            TriggerKind::DealsCombatDamageTo { source, target },
        )
    }
    pub fn deals_combat_damage_to_player(source: ObjectFilter, player: PlayerFilter) -> Self {
        Self::typed(
            "deals_combat_damage_to_player",
            TriggerKind::DealsCombatDamageToPlayer {
                source,
                player,
                one_or_more: false,
                each_damaged_player: false,
                per_source_controller: false,
                recipient_passive: false,
                during_your_turn: false,
                object_recipient: None,
            },
        )
    }
    pub fn deals_combat_damage_to_player_one_or_more(
        source: ObjectFilter,
        player: PlayerFilter,
    ) -> Self {
        Self::typed(
            "deals_combat_damage_to_player_one_or_more",
            TriggerKind::DealsCombatDamageToPlayer {
                source,
                player,
                one_or_more: true,
                each_damaged_player: false,
                per_source_controller: false,
                recipient_passive: false,
                during_your_turn: false,
                object_recipient: None,
            },
        )
    }
    /// A group of players are dealt combat damage during the controller's turn,
    /// regardless of who controlled the attacking source.
    pub fn players_are_dealt_combat_damage_one_or_more(
        player: PlayerFilter,
        during_your_turn: bool,
    ) -> Self {
        Self::typed(
            "players_are_dealt_combat_damage_one_or_more",
            TriggerKind::DealsCombatDamageToPlayer {
                source: ObjectFilter::default(),
                player,
                one_or_more: true,
                each_damaged_player: false,
                per_source_controller: false,
                recipient_passive: true,
                during_your_turn,
                object_recipient: None,
            },
        )
    }
    /// "Whenever one or more [source] deal combat damage to a player": once
    /// for each damaged player (CR 603.2c).
    pub fn deals_combat_damage_to_each_player_one_or_more(
        source: ObjectFilter,
        player: PlayerFilter,
    ) -> Self {
        Self::typed(
            "deals_combat_damage_to_player_one_or_more",
            TriggerKind::DealsCombatDamageToPlayer {
                source,
                player,
                one_or_more: true,
                each_damaged_player: true,
                per_source_controller: false,
                recipient_passive: false,
                during_your_turn: false,
                object_recipient: None,
            },
        )
    }
    pub fn deals_combat_damage_per_source_controller(
        source: ObjectFilter,
        player: PlayerFilter,
        each_damaged_player: bool,
    ) -> Self {
        Self::typed("deals_combat_damage_per_source_controller", TriggerKind::DealsCombatDamageToPlayer {
            source, player, one_or_more: true, each_damaged_player, per_source_controller: true,
            recipient_passive: false, during_your_turn: false, object_recipient: None,
        })
    }
    pub fn player_plays_land(player: PlayerFilter, filter: ObjectFilter) -> Self {
        Self::typed(
            "player_plays_land",
            TriggerKind::PlayerPlaysLand { player, filter },
        )
    }
    pub fn player_gives_gift(player: PlayerFilter) -> Self {
        Self::typed("player_gives_gift", TriggerKind::PlayerGivesGift { player })
    }
    pub fn player_searches_library(player: PlayerFilter) -> Self {
        Self::typed(
            "player_searches_library",
            TriggerKind::PlayerSearchesLibrary { player },
        )
    }
    pub fn player_shuffles_library(
        player: PlayerFilter,
        caused_by_effect: bool,
        source_controller_shuffles: bool,
    ) -> Self {
        Self::typed(
            "player_shuffles_library",
            TriggerKind::PlayerShufflesLibrary {
                player,
                caused_by_effect,
                source_controller_shuffles,
            },
        )
    }
    pub fn player_adds_mana_from_source(player: PlayerFilter, filter: ObjectFilter) -> Self {
        Self::typed("player_adds_mana_from_source", TriggerKind::PlayerAddsManaFromSource { player, filter })
    }
    pub fn player_taps_for_mana(player: PlayerFilter, filter: ObjectFilter) -> Self {
        Self::typed(
            "player_taps_for_mana",
            TriggerKind::PlayerTapsForMana { player, filter },
        )
    }
    pub fn player_rolls_planar_die(player: PlayerFilter) -> Self {
        Self::typed("player_rolls_planar_die", TriggerKind::PlayerRollsPlanarDie { player })
    }
    pub fn player_rolls_to_visit_attractions(player: PlayerFilter) -> Self {
        Self::typed(
            "player_rolls_to_visit_attractions",
            TriggerKind::PlayerRollsToVisitAttractions { player },
        )
    }
    pub fn player_rolls_result_matching(player: PlayerFilter, result: Comparison, natural: bool) -> Self {
        Self::typed("player_rolls_result_matching", TriggerKind::PlayerRollsResultMatching { player, result, natural })
    }
    pub fn player_rolls_nth_die(player: PlayerFilter, ordinal: u32) -> Self {
        Self::typed("player_rolls_nth_die", TriggerKind::PlayerRollsNthDie { player, ordinal })
    }
    pub fn player_rolls_result(player: PlayerFilter, result: u32) -> Self {
        Self::typed(
            "player_rolls_result",
            TriggerKind::PlayerRollsResult { player, result },
        )
    }
    pub fn player_rolls_highest_natural_result(player: PlayerFilter) -> Self {
        Self::typed(
            "player_rolls_highest_natural_result",
            TriggerKind::PlayerRollsHighestNaturalResult { player },
        )
    }
    pub fn player_rolls_die(player: PlayerFilter) -> Self {
        Self::player_rolls_die_with_surface(player, false)
    }
    pub fn player_rolls_die_with_surface(player: PlayerFilter, one_or_more: bool) -> Self {
        Self::typed(
            "player_rolls_die",
            TriggerKind::PlayerRollsDie {
                player,
                one_or_more,
            },
        )
    }
    pub fn player_coin_flip_result(player: PlayerFilter, won: bool) -> Self {
        Self::typed(
            "player_coin_flip_result",
            TriggerKind::PlayerCoinFlipResult { player, won },
        )
    }
    pub fn ability_activated_qualified(
        activator: PlayerFilter,
        filter: ObjectFilter,
        non_mana_only: bool,
        loyalty_only: bool,
    ) -> Self {
        Self::ability_activated_qualified_with_activation_cost_tap(
            activator,
            filter,
            non_mana_only,
            loyalty_only,
            None,
        )
    }

    pub fn ability_activated_qualified_with_activation_cost_tap(
        activator: PlayerFilter,
        filter: ObjectFilter,
        non_mana_only: bool,
        loyalty_only: bool,
        activation_cost_has_tap: Option<bool>,
    ) -> Self {
        Self::typed(
            "ability_activated_qualified",
            TriggerKind::AbilityActivatedQualified {
                activator,
                filter,
                non_mana_only,
                loyalty_only,
                activation_cost_has_tap,
            },
        )
    }
    pub fn ability_triggered(another: bool) -> Self {
        Self::ability_triggered_qualified(another, None, false)
    }
    pub fn ability_triggered_qualified(
        another: bool,
        source_filter: Option<ObjectFilter>,
        caused_by_source_entering: bool,
    ) -> Self {
        Self::typed(
            if another {
                "Whenever another ability triggers"
            } else {
                "Whenever an ability triggers"
            },
            TriggerKind::AbilityTriggered {
                another,
                source_filter,
                caused_by_source_entering,
                caused_by_source_attacking: false,
                caused_by_permanent_entering: false,
            },
        )
    }
    pub fn ability_triggered_by_source_attacking(source_filter: ObjectFilter) -> Self {
        Self::typed(
            "Whenever an ability triggers",
            TriggerKind::AbilityTriggered {
                another: false,
                source_filter: Some(source_filter),
                caused_by_source_entering: false,
                caused_by_source_attacking: true,
                caused_by_permanent_entering: false,
            },
        )
    }
    pub fn ability_triggered_by_permanent_entering() -> Self {
        Self::typed(
            "Whenever a permanent entering causes a triggered ability to trigger",
            TriggerKind::AbilityTriggered {
                another: false,
                source_filter: None,
                caused_by_source_entering: false,
                caused_by_source_attacking: false,
                caused_by_permanent_entering: true,
            },
        )
    }
    pub fn damage_received(target: ChooseSpec, combat: Option<bool>, minimum: Option<u32>, single_source: bool) -> Self {
        Self::typed("is_dealt_damage", TriggerKind::IsDealtDamage {
            target, combat_only: combat == Some(true), noncombat_only: combat == Some(false),
            excess_only: false, minimum, single_source,
        })
    }
    pub fn is_dealt_damage(target: ChooseSpec) -> Self {
        Self::typed(
            "is_dealt_damage",
            TriggerKind::IsDealtDamage {
                target,
                combat_only: false,
                noncombat_only: false,
                excess_only: false,
                minimum: None, single_source: false,
            },
        )
    }
    pub fn is_dealt_combat_damage(target: ChooseSpec) -> Self {
        Self::typed(
            "is_dealt_damage",
            TriggerKind::IsDealtDamage {
                target,
                combat_only: true,
                noncombat_only: false,
                excess_only: false,
                minimum: None, single_source: false,
            },
        )
    }
    pub fn is_dealt_excess_damage(target: ChooseSpec, combat_only: bool) -> Self {
        Self::typed(
            "is_dealt_excess_damage",
            TriggerKind::IsDealtDamage {
                target, combat_only, noncombat_only: false, excess_only: true,
                minimum: None, single_source: false,
            },
        )
    }
    pub fn is_dealt_excess_noncombat_damage(target: ChooseSpec) -> Self {
        Self::typed(
            "is_dealt_excess_noncombat_damage",
            TriggerKind::IsDealtDamage {
                target,
                combat_only: false,
                noncombat_only: true,
                excess_only: true,
                minimum: None, single_source: false,
            },
        )
    }
    pub fn you_gain_life() -> Self {
        Self::typed("you_gain_life", TriggerKind::YouGainLife)
    }
    pub fn you_gain_life_caused_by(source: ObjectFilter) -> Self {
        let description = source.description();
        let source_description = if description.starts_with("a ")
            || description.starts_with("an ")
            || description.starts_with("the ")
        {
            description
        } else {
            let article = if matches!(
                description
                    .chars()
                    .next()
                    .map(|character| character.to_ascii_lowercase()),
                Some('a' | 'e' | 'i' | 'o' | 'u')
            ) {
                "an"
            } else {
                "a"
            };
            format!("{article} {description}")
        };
        Self::typed(
            format!("Whenever {source_description} causes you to gain life"),
            TriggerKind::YouGainLifeCausedBy { source },
        )
    }
    pub fn you_gain_life_during_turn(during_turn: PlayerFilter) -> Self {
        Self::typed(
            "you_gain_life_during_turn",
            TriggerKind::YouGainLifeDuringTurn { during_turn },
        )
    }
    pub fn player_gains_life(player: PlayerFilter, during_turn: Option<PlayerFilter>) -> Self {
        Self::typed(
            "player_gains_life",
            TriggerKind::PlayerGainsLife { player, during_turn },
        )
    }
    pub fn player_pays_life(player: PlayerFilter) -> Self { Self::typed("player_pays_life",TriggerKind::PlayerPaysLife { player }) }
    pub fn player_loses_life(player: PlayerFilter) -> Self {
        Self::typed("player_loses_life", TriggerKind::PlayerLosesLife { player })
    }
    pub fn players_lose_life_one_or_more(player: PlayerFilter) -> Self {
        Self::typed(
            "players_lose_life_one_or_more",
            TriggerKind::PlayersLoseLifeOneOrMore { player },
        )
    }
    pub fn opponents_each_lose_exact_life(amount: u32) -> Self {
        Self::typed(
            "opponents_each_lose_exact_life",
            TriggerKind::OpponentsEachLoseExactLife { amount },
        )
    }
    pub fn player_loses_game(player: PlayerFilter) -> Self {
        Self::typed("player_loses_game", TriggerKind::PlayerLosesGame { player })
    }
    pub fn player_loses_life_during_turn(player: PlayerFilter, during_turn: PlayerFilter) -> Self {
        Self::typed(
            "player_loses_life_during_turn",
            TriggerKind::PlayerLosesLifeDuringTurn {
                player,
                during_turn,
            },
        )
    }
    pub fn spell_countered(filter: Option<ObjectFilter>, controller: PlayerFilter) -> Self {
        Self::typed(
            "spell_countered",
            TriggerKind::SpellCountered { filter, controller },
        )
    }
    pub fn you_draw_card() -> Self {
        Self::typed("you_draw_card", TriggerKind::YouDrawCard)
    }
    pub fn miracle() -> Self {
        Self::typed("miracle", TriggerKind::Miracle)
    }
    pub fn player_draws_card_during_turn(player: PlayerFilter, during_turn: PlayerFilter) -> Self {
        Self::typed("player_draws_card_during_turn", TriggerKind::PlayerDrawsCardDuringTurn { player, during_turn })
    }
    pub fn player_draws_first_card_in_own_draw_step(player: PlayerFilter) -> Self {
        Self::typed("player_draws_first_card_in_own_draw_step", TriggerKind::PlayerDrawsFirstCardInOwnDrawStep { player })
    }
    pub fn player_draws_card(player: PlayerFilter) -> Self {
        Self::typed("player_draws_card", TriggerKind::PlayerDrawsCard { player })
    }
    pub fn player_draws_card_not_during_turn(
        player: PlayerFilter,
        during_turn: PlayerFilter,
    ) -> Self {
        Self::typed(
            "player_draws_card_not_during_turn",
            TriggerKind::PlayerDrawsCardNotDuringTurn {
                player,
                during_turn,
            },
        )
    }
    pub fn player_draws_card_except_first_in_draw_step(player: PlayerFilter) -> Self {
        Self::typed(
            "player_draws_card_except_first_in_draw_step",
            TriggerKind::PlayerDrawsCardExceptFirstInDrawStep { player },
        )
    }
    pub fn player_draws_card_outside_own_draw_step(player: PlayerFilter) -> Self {
        Self::typed(
            "player_draws_card_outside_own_draw_step",
            TriggerKind::PlayerDrawsCardOutsideOwnDrawStep { player },
        )
    }
    pub fn player_draws_nth_card_each_turn(player: PlayerFilter, card_number: u32) -> Self {
        Self::typed(
            "player_draws_nth_card_each_turn",
            TriggerKind::PlayerDrawsNthCardEachTurn {
                player,
                card_number,
            },
        )
    }
    pub fn player_draws_numbered_cards_each_turn(
        player: PlayerFilter,
        card_numbers: impl IntoIterator<Item = u32>,
    ) -> Self {
        let mut card_numbers = card_numbers
            .into_iter()
            .filter(|number| *number > 0)
            .collect::<Vec<_>>();
        card_numbers.sort_unstable();
        card_numbers.dedup();
        Self::typed(
            "player_draws_numbered_cards_each_turn",
            TriggerKind::PlayerDrawsNumberedCardsEachTurn {
                player,
                card_numbers,
            },
        )
    }
    pub fn player_discards_card_caused_by_controller(
        player: PlayerFilter,
        filter: Option<ObjectFilter>,
        controller: PlayerFilter,
        effect_like_only: bool,
    ) -> Self {
        Self::typed(
            "player_discards_card_caused_by_controller",
            TriggerKind::PlayerDiscardsCardCausedByController {
                player,
                filter,
                controller,
                effect_like_only,
                one_or_more: false,
            },
        )
    }
    pub fn player_discards_cards_caused_by_controller(
        player: PlayerFilter, filter: Option<ObjectFilter>, controller: PlayerFilter, effect_like_only: bool,
    ) -> Self {
        Self::typed("player_discards_cards_caused_by_controller", TriggerKind::PlayerDiscardsCardCausedByController {
            player, filter, controller, effect_like_only, one_or_more: true,
        })
    }
    pub fn player_discards_card(player: PlayerFilter, filter: Option<ObjectFilter>) -> Self {
        Self::typed(
            "player_discards_card",
            TriggerKind::PlayerDiscardsCard {
                player,
                filter,
                one_or_more: false,
            },
        )
    }
    pub fn player_discards_cards(player: PlayerFilter, filter: Option<ObjectFilter>) -> Self {
        Self::typed(
            "player_discards_cards",
            TriggerKind::PlayerDiscardsCard {
                player,
                filter,
                one_or_more: true,
            },
        )
    }
    pub fn player_reveals_card(
        player: PlayerFilter,
        filter: ObjectFilter,
        from_source: bool,
    ) -> Self {
        Self::typed(
            "player_reveals_card",
            TriggerKind::PlayerRevealsCard {
                player,
                filter,
                from_source,
                first_draw_pair: None,
            },
        )
    }
    pub fn player_sacrifices(player: PlayerFilter, filter: ObjectFilter) -> Self {
        Self::player_sacrifices_with_surface(player, filter, false)
    }
    pub fn player_sacrifices_with_surface(
        player: PlayerFilter,
        filter: ObjectFilter,
        one_or_more_surface: bool,
    ) -> Self {
        Self::typed(
            "player_sacrifices",
            TriggerKind::PlayerSacrifices {
                player,
                filter,
                one_or_more_surface,
            },
        )
    }
    pub fn permanent_sacrificed(filter: ObjectFilter) -> Self {
        Self::typed(
            "permanent_sacrificed",
            TriggerKind::PermanentSacrificed { filter },
        )
    }
    pub fn permanent_destroyed(filter: ObjectFilter) -> Self {
        Self::typed(
            "permanent_destroyed",
            TriggerKind::PermanentDestroyed { filter },
        )
    }
    pub fn tokens_created(player: PlayerFilter, filter: ObjectFilter, one_or_more: bool) -> Self {
        Self::typed(
            "tokens_created",
            TriggerKind::TokensCreated {
                player,
                filter,
                one_or_more,
            },
        )
    }
    pub fn dies(filter: ObjectFilter) -> Self {
        Self::typed("dies", TriggerKind::Dies { filter })
    }
    pub fn put_into_graveyard(filter: ObjectFilter) -> Self {
        Self::typed(
            "put_into_graveyard",
            TriggerKind::PutIntoGraveyard { filter },
        )
    }
    pub fn cards_leave_your_graveyard(
        filter: ObjectFilter,
        one_or_more: bool,
        during_your_turn: bool,
    ) -> Self {
        Self::typed(
            "cards_leave_your_graveyard",
            TriggerKind::CardsLeaveYourGraveyard {
                filter,
                one_or_more,
                during_your_turn,
            },
        )
    }
    pub fn creature_dealt_damage_by_this_creature_this_turn_dies(victim: ObjectFilter) -> Self {
        Self::typed(
            "creature_dealt_damage_by_this_creature_this_turn_dies",
            TriggerKind::DiesCreatureDealtDamageByThisTurn {
                victim,
                damager: DamagedBySource::ThisCreature,
            },
        )
    }
    pub fn creature_dealt_damage_by_equipped_creature_this_turn_dies(victim: ObjectFilter) -> Self {
        Self::typed(
            "creature_dealt_damage_by_equipped_creature_this_turn_dies",
            TriggerKind::DiesCreatureDealtDamageByThisTurn {
                victim,
                damager: DamagedBySource::EquippedCreature,
            },
        )
    }
    pub fn creature_dealt_damage_by_enchanted_creature_this_turn_dies(
        victim: ObjectFilter,
    ) -> Self {
        Self::typed(
            "creature_dealt_damage_by_enchanted_creature_this_turn_dies",
            TriggerKind::DiesCreatureDealtDamageByThisTurn {
                victim,
                damager: DamagedBySource::EnchantedCreature,
            },
        )
    }

    pub fn creature_dealt_damage_by_filtered_source_this_turn_dies(
        victim: ObjectFilter,
        damager_filter: ObjectFilter,
    ) -> Self {
        Self::typed(
            "creature_dealt_damage_by_filtered_source_this_turn_dies",
            TriggerKind::DiesCreatureDealtDamageByFilteredSourceThisTurn {
                victim,
                damager_filter,
            },
        )
    }
    pub fn spell_cast_qualified(
        filter: Option<ObjectFilter>,
        caster: PlayerFilter,
        timing: Option<TriggerTimingRestriction>,
        during_turn: Option<PlayerFilter>,
        min_spells_this_turn: Option<u32>,
        exact_spells_this_turn: Option<u32>,
        from_not_hand: bool,
    ) -> Self {
        Self::spell_cast_qualified_with_mana_source(
            filter,
            None,
            caster,
            timing,
            during_turn,
            min_spells_this_turn,
            exact_spells_this_turn,
            from_not_hand,
        )
    }
    #[expect(
        clippy::too_many_arguments,
        reason = "each argument is an independent typed spell-cast trigger qualifier"
    )]
    pub fn spell_cast_qualified_with_mana_source(
        filter: Option<ObjectFilter>,
        mana_source_filter: Option<ObjectFilter>,
        caster: PlayerFilter,
        timing: Option<TriggerTimingRestriction>,
        during_turn: Option<PlayerFilter>,
        min_spells_this_turn: Option<u32>,
        exact_spells_this_turn: Option<u32>,
        from_not_hand: bool,
    ) -> Self {
        Self::typed(
            "spell_cast_qualified",
            TriggerKind::SpellCastQualified {
                filter,
                mana_source_filter,
                caster,
                timing,
                during_turn,
                min_spells_this_turn,
                exact_spells_this_turn,
                from_not_hand,
            },
        )
    }
    pub fn spell_cast(filter: Option<ObjectFilter>, caster: PlayerFilter) -> Self {
        Self::typed("spell_cast", TriggerKind::SpellCast { filter, caster })
    }
    pub fn spell_cast_same_name_card_in_zone(
        filter: Option<ObjectFilter>,
        caster: PlayerFilter,
        zone: Zone,
        owner: PlayerFilter,
    ) -> Self {
        Self::typed(
            "spell_cast_same_name_card_in_zone",
            TriggerKind::SpellCastSameNameCardInZone {
                filter,
                caster,
                zone,
                owner,
            },
        )
    }
    pub fn nth_spell_of_turn_cast(spell_number: u32) -> Self {
        Self::typed(
            "nth_spell_of_turn_cast",
            TriggerKind::NthSpellOfTurnCast { spell_number },
        )
    }
    pub fn nth_counter_put_on(
        filter: ObjectFilter,
        counter_type: CounterType,
        counter_number: u32,
    ) -> Self {
        Self::typed(
            "nth_counter_put_on",
            TriggerKind::NthCounterPutOn {
                filter,
                counter_type,
                counter_number,
            },
        )
    }
    pub fn spell_resolves(controller: PlayerFilter) -> Self {
        Self::typed("spell_resolves", TriggerKind::SpellResolves {controller})
    }
    pub fn spell_copied(filter: Option<ObjectFilter>, copier: PlayerFilter) -> Self {
        Self::typed("spell_copied", TriggerKind::SpellCopied { filter, copier })
    }
    pub fn enters_battlefield(filter: ObjectFilter, cause_filter: Option<CauseFilter>) -> Self {
        Self::typed(
            "enters_battlefield",
            TriggerKind::EntersBattlefield {
                filter,
                cause_filter,
                count: CountMode::One,
                tapped: None,
            },
        )
    }
    pub fn enters_battlefield_one_or_more(
        filter: ObjectFilter,
        cause_filter: Option<CauseFilter>,
    ) -> Self {
        Self::typed(
            "enters_battlefield_one_or_more",
            TriggerKind::EntersBattlefield {
                filter,
                cause_filter,
                count: CountMode::OneOrMore,
                tapped: None,
            },
        )
    }
    pub fn enters_battlefield_tapped(
        filter: ObjectFilter,
        cause_filter: Option<CauseFilter>,
    ) -> Self {
        Self::typed(
            "enters_battlefield_tapped",
            TriggerKind::EntersBattlefield {
                filter,
                cause_filter,
                count: CountMode::One,
                tapped: Some(true),
            },
        )
    }
    pub fn enters_battlefield_untapped(
        filter: ObjectFilter,
        cause_filter: Option<CauseFilter>,
    ) -> Self {
        Self::typed(
            "enters_battlefield_untapped",
            TriggerKind::EntersBattlefield {
                filter,
                cause_filter,
                count: CountMode::One,
                tapped: Some(false),
            },
        )
    }
    pub fn beginning_of_upkeep(player: PlayerFilter) -> Self {
        Self::typed(
            "beginning_of_upkeep",
            TriggerKind::BeginningOfUpkeep { player },
        )
    }
    pub fn beginning_of_draw_step(player: PlayerFilter) -> Self {
        Self::typed(
            "beginning_of_draw_step",
            TriggerKind::BeginningOfDrawStep { player },
        )
    }
    pub fn beginning_of_combat(player: PlayerFilter) -> Self {
        Self::typed(
            "beginning_of_combat",
            TriggerKind::BeginningOfCombat { player },
        )
    }
    pub fn end_of_combat() -> Self {
        Self::typed("end_of_combat", TriggerKind::EndOfCombat)
    }
    pub fn beginning_of_end_step(player: PlayerFilter) -> Self {
        Self::typed(
            "beginning_of_end_step",
            TriggerKind::BeginningOfEndStep {
                player,
                surface: EndStepSurface::Each,
            },
        )
    }
    pub fn beginning_of_the_end_step() -> Self {
        Self::typed(
            "beginning_of_end_step",
            TriggerKind::BeginningOfEndStep {
                player: PlayerFilter::Any,
                surface: EndStepSurface::Definite,
            },
        )
    }
    pub fn beginning_of_each_players_end_step() -> Self {
        Self::typed(
            "beginning_of_end_step",
            TriggerKind::BeginningOfEndStep {
                player: PlayerFilter::Any,
                surface: EndStepSurface::EachPlayers,
            },
        )
    }
    pub fn beginning_of_monarch_end_step() -> Self {
        Self::typed(
            "beginning_of_end_step",
            TriggerKind::BeginningOfEndStep {
                player: PlayerFilter::Any,
                surface: EndStepSurface::Monarch,
            },
        )
    }
    pub fn beginning_of_precombat_main_phase(player: PlayerFilter) -> Self {
        Self::typed(
            "beginning_of_precombat_main_phase",
            TriggerKind::BeginningOfPrecombatMainPhase { player },
        )
    }
    pub fn beginning_of_main_phase_with_surface(
        player: PlayerFilter,
        surface: MainPhaseSurface,
    ) -> Self {
        Self::typed(
            "beginning_of_main_phase",
            TriggerKind::BeginningOfMainPhase { player, surface },
        )
    }
    pub fn beginning_of_postcombat_main_phase(player: PlayerFilter) -> Self {
        Self::beginning_of_postcombat_main_phase_with_surface(
            player,
            PostcombatMainPhaseSurface::SecondMain,
        )
    }
    pub fn beginning_of_postcombat_main_phase_with_surface(
        player: PlayerFilter,
        surface: PostcombatMainPhaseSurface,
    ) -> Self {
        Self::typed(
            "beginning_of_postcombat_main_phase",
            TriggerKind::BeginningOfPostcombatMainPhase { player, surface },
        )
    }
    pub fn day_night_changed() -> Self {
        Self::typed("day_night_changed", TriggerKind::DayNightChanged)
    }
    pub fn damage_prevented_by_source(source_filter: Option<ObjectFilter>) -> Self {
        Self::typed(
            "damage_prevented_by_source",
            TriggerKind::DamagePreventedBySource { source_filter },
        )
    }
    pub fn damage_to_player_prevented(player: PlayerFilter) -> Self {
        Self::typed(
            "damage_to_player_prevented",
            TriggerKind::DamageToPlayerPrevented { player },
        )
    }
    pub fn this_enters_battlefield() -> Self {
        Self::typed(
            "this_enters_battlefield",
            TriggerKind::ThisEntersBattlefield,
        )
    }
    pub fn transforms() -> Self {
        Self::transforms_with_destination(None)
    }
    pub fn transforms_with_destination(destination_name: Option<String>) -> Self {
        Self::typed(
            "this_transforms",
            TriggerKind::ThisTransforms { destination_name },
        )
    }
    pub fn transforms_with_surface(surface: SourceReferenceSurface) -> Self {
        Self::transforms_with_surface_and_destination(surface, None)
    }
    pub fn transforms_with_surface_and_destination(
        surface: SourceReferenceSurface,
        destination_name: Option<String>,
    ) -> Self {
        Self::typed(
            "this_transforms",
            TriggerKind::ThisTransformsWithSurface {
                surface,
                destination_name,
            },
        )
    }
    pub fn permanent_transforms_into(filter: ObjectFilter, destination: ObjectFilter) -> Self {
        Self::typed("permanent_transforms_into", TriggerKind::PermanentTransformsInto { filter, destination })
    }
    pub fn permanent_mutates(filter: ObjectFilter) -> Self {
        Self::typed("permanent_mutates", TriggerKind::PermanentMutates { filter })
    }
    pub fn player_turns_face_up(player: PlayerFilter, filter: ObjectFilter) -> Self {
        Self::typed("player_turns_face_up", TriggerKind::PlayerTurnsFaceUp { player, filter })
    }
    pub fn permanent_transforms(filter: ObjectFilter) -> Self {
        Self::typed("permanent_transforms", TriggerKind::PermanentTransforms { filter })
    }
    pub fn you_cast_this_spell() -> Self {
        Self::typed("you_cast_this_spell", TriggerKind::YouCastThisSpell)
    }
    pub fn keyword_action_matching_object(
        action: KeywordActionKind,
        player: PlayerFilter,
        filter: ObjectFilter,
    ) -> Self {
        Self::typed(
            "keyword_action_matching_object",
            TriggerKind::KeywordActionMatchingObject {
                action,
                player,
                filter,
            },
        )
    }
    pub fn keyword_action_matching_object_during_your_turn(
        action: KeywordActionKind,
        player: PlayerFilter,
        filter: ObjectFilter,
    ) -> Self {
        Self::typed(
            "keyword_action_matching_object_during_your_turn",
            TriggerKind::KeywordActionMatchingObjectDuringYourTurn {
                action,
                player,
                filter,
            },
        )
    }
    pub fn keyword_action_matching_source_and_tagged_object(
        action: KeywordActionKind,
        player: PlayerFilter,
        source_filter: ObjectFilter,
        object_tag: TagKey,
        object_filter: ObjectFilter,
    ) -> Self {
        Self::typed(
            "keyword_action_matching_source_and_tagged_object",
            TriggerKind::KeywordActionMatchingTaggedObject {
                action,
                player,
                source_filter,
                object_tag,
                object_filter,
                during_your_main_phase: false,
            },
        )
    }
    pub fn keyword_action_matching_source_and_tagged_object_during_your_main_phase(
        action: KeywordActionKind,
        player: PlayerFilter,
        source_filter: ObjectFilter,
        object_tag: TagKey,
        object_filter: ObjectFilter,
    ) -> Self {
        Self::typed(
            "keyword_action_matching_source_and_tagged_object",
            TriggerKind::KeywordActionMatchingTaggedObject {
                action,
                player,
                source_filter,
                object_tag,
                object_filter,
                during_your_main_phase: true,
            },
        )
    }
    pub fn named_action_participant(label: String, player: PlayerFilter, participant_filter: ObjectFilter, performer_filter: Option<ObjectFilter>, one_or_more: bool) -> Self {
        Self::typed("named_action_participant", TriggerKind::NamedActionParticipant { label, player, participant_filter, performer_filter, one_or_more })
    }
    pub fn named_action(label: String, player: PlayerFilter, source_filter: ObjectFilter, object_filter: Option<ObjectFilter>) -> Self {
        Self::named_action_with_minimum_amount(label, player, source_filter, object_filter, 0)
    }
    pub fn named_action_with_minimum_amount(label: String, player: PlayerFilter, source_filter: ObjectFilter, object_filter: Option<ObjectFilter>, minimum_amount: u32) -> Self {
        Self::typed("named_action", TriggerKind::NamedAction { label, player, source_filter, object_filter, minimum_amount })
    }

    pub fn keyword_action(action: KeywordActionKind, player: PlayerFilter) -> Self {
        Self::typed(
            "keyword_action",
            TriggerKind::KeywordAction { action, player },
        )
    }
    pub fn keyword_action_during_your_turn(
        action: KeywordActionKind,
        player: PlayerFilter,
    ) -> Self {
        Self::typed(
            "keyword_action_during_your_turn",
            TriggerKind::KeywordActionDuringYourTurn { action, player },
        )
    }
    pub fn keyword_action_from_source(action: KeywordActionKind, player: PlayerFilter) -> Self {
        Self::typed(
            "keyword_action_from_source",
            TriggerKind::KeywordActionFromSource { action, player },
        )
    }
    pub fn wins_clash(player: PlayerFilter) -> Self {
        Self::wins_clash_with_surface(player, ClashWinTriggerSurface::WinAClash)
    }
    pub fn wins_clash_with_surface(player: PlayerFilter, surface: ClashWinTriggerSurface) -> Self {
        let label = match (&player, surface) {
            (PlayerFilter::You, ClashWinTriggerSurface::ClashAndWin) => {
                "Whenever you clash and win"
            }
            (PlayerFilter::Opponent, ClashWinTriggerSurface::ClashAndWin) => {
                "Whenever an opponent clashes and wins"
            }
            (PlayerFilter::Any, ClashWinTriggerSurface::ClashAndWin) => {
                "Whenever a player clashes and wins"
            }
            (PlayerFilter::You, ClashWinTriggerSurface::WinAClash) => "Whenever you win a clash",
            (PlayerFilter::Opponent, ClashWinTriggerSurface::WinAClash) => {
                "Whenever an opponent wins a clash"
            }
            (_, ClashWinTriggerSurface::ClashAndWin) => "Whenever a player clashes and wins",
            (_, ClashWinTriggerSurface::WinAClash) => "Whenever a player wins a clash",
        };
        Self::typed(label, TriggerKind::WinsClash { player, surface })
    }
    pub fn expend(amount: u32, player: PlayerFilter) -> Self {
        Self::typed("expend", TriggerKind::Expend { amount, player })
    }
    pub fn saga_chapter(chapters: Vec<u32>) -> Self {
        Self::typed("saga_chapter", TriggerKind::SagaChapter { chapters })
    }
    pub fn dungeon_room(room: impl Into<String>, leads_to: Vec<String>) -> Self {
        Self::typed(
            "When you move your venture marker into this room",
            TriggerKind::DungeonRoom {
                room: room.into(),
                leads_to,
            },
        )
    }
    pub fn final_chapter_ability_resolved(filter: ObjectFilter) -> Self {
        Self::typed(
            "final_chapter_ability_resolved",
            TriggerKind::FinalChapterAbilityResolved { filter },
        )
    }
    pub fn final_chapter_ability_triggers(filter: ObjectFilter) -> Self {
        Self::typed(
            "final_chapter_ability_triggers",
            TriggerKind::FinalChapterAbilityTriggers { filter },
        )
    }
    pub fn custom(id: impl Into<String>, label: String) -> Self {
        let id = id.into();
        Self::typed(label.clone(), TriggerKind::Custom { id, label })
    }
    /// Gate one union arm to the zones its event can be observed from. The
    /// label is the arm's own wording: the gate adds no rules text.
    pub fn zone_gated(trigger: Trigger, zones: Vec<Zone>) -> Self {
        let label = trigger.label.clone();
        Self::typed(
            label,
            TriggerKind::ZoneGated {
                trigger: Box::new(trigger),
                zones,
            },
        )
    }
    pub fn either(left: Trigger, right: Trigger) -> Self {
        Self::typed(
            "either",
            TriggerKind::Either {
                left: Box::new(left),
                right: Box::new(right),
            },
        )
    }
    pub fn display(&self) -> String {
        let Some(intro) = self.intro_surface else {
            return self.label.clone();
        };
        ["Whenever ", "When ", "At "]
            .into_iter()
            .find_map(|prefix| self.label.strip_prefix(prefix))
            .map(|rest| format!("{} {rest}", intro.as_str()))
            .unwrap_or_else(|| self.label.clone())
    }
}

pub trait CompilerTriggerMatcher {
    fn into_trigger(self) -> Trigger;
}

/// Authored surface for the entered-object subject of a zone-change origin
/// condition ("if it entered from ..." versus "if that creature entered
/// from ..."). Presentation-only; never read while matching.
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, Eq, Default, TagKeyWalk, Hash)]
pub enum OriginConditionSubjectSurface {
    /// "it" (or "one or more of them" for batch triggers).
    #[default]
    It,
    /// A demonstrative subject such as "that creature".
    That(String),
}

/// Additional provenance required for a zone-change trigger to match.
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, TagKeyWalk, Hash)]
pub enum ZoneChangeOriginCondition {
    /// The object either moved directly from this zone or was cast from this
    /// zone before entering the destination zone from the stack.
    MovedFromOrCastFrom {
        /// The origin zone.
        zone: Zone,
        /// Required owner of the origin zone (for player-owned zones such as
        /// graveyards and hands). `None` accepts any owner.
        zone_owner: Option<PlayerFilter>,
        /// Required caster for the "was cast from" branch. `None` accepts any
        /// caster.
        caster: Option<PlayerFilter>,
        /// Authored subject wording. Presentation-only.
        subject_surface: OriginConditionSubjectSurface,
    },
}

impl ZoneChangeOriginCondition {
    /// The unscoped form: moved from `zone` or cast from `zone`, by anyone.
    pub fn moved_from_or_cast_from(zone: Zone) -> Self {
        Self::MovedFromOrCastFrom {
            zone,
            zone_owner: None,
            caster: None,
            subject_surface: OriginConditionSubjectSurface::It,
        }
    }

    /// The ", if it entered from X or was cast from X" display suffix.
    pub fn display_suffix(&self, plural: bool) -> String {
        fn origin_zone_phrase(zone: Zone, owner: Option<&PlayerFilter>) -> String {
            let owned = |noun: &str| match owner {
                Some(PlayerFilter::You) => format!("your {noun}"),
                Some(PlayerFilter::Opponent) => format!("an opponent's {noun}"),
                _ => format!("a {noun}"),
            };
            match zone {
                Zone::Graveyard => owned("graveyard"),
                Zone::Hand => owned("hand"),
                Zone::Library => owned("library"),
                Zone::Battlefield => "the battlefield".to_string(),
                Zone::Stack => "the stack".to_string(),
                Zone::Exile => "exile".to_string(),
                Zone::Command => "the command zone".to_string(),
                Zone::Ante => "ante".to_string(),
                Zone::OutsideGame => "outside the game".to_string(),
            }
        }

        let Self::MovedFromOrCastFrom {
            zone,
            zone_owner,
            caster,
            subject_surface,
        } = self;
        let zone_phrase = origin_zone_phrase(*zone, zone_owner.as_ref());
        let entered_subject = if plural {
            "one or more of them".to_string()
        } else {
            match subject_surface {
                OriginConditionSubjectSurface::It => "it".to_string(),
                OriginConditionSubjectSurface::That(subject) => subject.clone(),
            }
        };
        let cast_clause = match caster {
            Some(PlayerFilter::You) => {
                let object = if plural { "them" } else { "it" };
                format!("you cast {object} from {zone_phrase}")
            }
            _ => format!("was cast from {zone_phrase}"),
        };
        format!(", if {entered_subject} entered from {zone_phrase} or {cast_clause}")
    }
}

/// Grammatical number of an explicitly authored source-object trigger subject.
///
/// This is presentation metadata only: it preserves distinctions such as
/// "When Ran and Shaw enter" versus "When Hidetsugu and Kairi enters" without
/// guessing from the card name.
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, TagKeyWalk, Hash)]
pub enum TriggerSubjectNumber {
    #[default]
    Singular,
    Plural,
}

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, TagKeyWalk, Hash)]
pub struct ZoneChangeTrigger {
    pub from: Option<Zone>,
    pub from_zones: Option<Vec<Zone>>,
    /// Match every origin except this zone. Mutually exclusive with `from`
    /// and `from_zones`.
    pub from_excluded: Option<Zone>,
    pub to: Option<Zone>,
    /// Match every destination except this zone. Mutually exclusive with
    /// `to`; this preserves authored exclusions such as "leave the
    /// battlefield without dying" without enumerating every other zone.
    pub to_excluded: Option<Zone>,
    pub filter: Option<ObjectFilter>,
    pub this: bool,
    pub this_surface: Option<SourceReferenceSurface>,
    pub this_subject_number: TriggerSubjectNumber,
    pub count: CountMode,
    pub cause_filter: Option<CauseFilter>,
    /// Require a linked exile duration ending for this trigger's captured ability source.
    #[cfg_attr(feature = "serde", serde(default))]
    pub duration_return_from_source: bool,
    /// Match only a spell changing zones during its own successful resolution.
    #[cfg_attr(feature = "serde", serde(default))]
    pub during_own_resolution: bool,
    pub during_turn: Option<PlayerFilter>,
    /// Optional phase restriction on when the zone change event occurs.
    pub timing: Option<TriggerTimingRestriction>,
    pub origin_condition: Option<ZoneChangeOriginCondition>,
    pub graveyard_surface: Option<GraveyardTriggerSurface>,
}

impl ZoneChangeTrigger {
    pub fn new() -> Self {
        Self {
            from: None,
            from_zones: None,
            from_excluded: None,
            to: None,
            to_excluded: None,
            filter: None,
            this: false,
            this_surface: None,
            this_subject_number: TriggerSubjectNumber::Singular,
            count: CountMode::One,
            cause_filter: None,
            duration_return_from_source: false,
            during_own_resolution: false,
            during_turn: None,
            timing: None,
            origin_condition: None,
            graveyard_surface: None,
        }
    }

    pub fn duration_return_from_source(mut self) -> Self {
        self.duration_return_from_source = true;
        self
    }

    pub fn during_own_resolution(mut self) -> Self {
        self.during_own_resolution = true;
        self
    }

    pub fn count(mut self, mode: CountMode) -> Self {
        self.count = mode;
        self
    }

    pub fn from(mut self, zone: Zone) -> Self {
        self.from = Some(zone);
        self.from_zones = None;
        self.from_excluded = None;
        self
    }

    pub fn from_any_of(mut self, zones: Vec<Zone>) -> Self {
        if zones.len() == 1 {
            self.from = zones.first().copied();
            self.from_zones = None;
        } else {
            self.from = None;
            self.from_zones = Some(zones);
        }
        self.from_excluded = None;
        self
    }

    pub fn from_any_except(mut self, zone: Zone) -> Self {
        self.from = None;
        self.from_zones = None;
        self.from_excluded = Some(zone);
        self
    }

    pub fn to(mut self, zone: Zone) -> Self {
        self.to = Some(zone);
        self.to_excluded = None;
        self
    }

    pub fn to_any_except(mut self, zone: Zone) -> Self {
        self.to = None;
        self.to_excluded = Some(zone);
        self
    }

    pub fn filter(mut self, filter: ObjectFilter) -> Self {
        self.filter = Some(filter);
        self
    }

    pub fn this(mut self) -> Self {
        self.this = true;
        self
    }

    pub fn this_surface(mut self, surface: SourceReferenceSurface) -> Self {
        self.this_surface = Some(surface);
        self
    }

    pub fn this_subject_number(mut self, number: TriggerSubjectNumber) -> Self {
        self.this_subject_number = number;
        self
    }

    pub fn cause_filter(mut self, filter: Option<CauseFilter>) -> Self {
        self.cause_filter = filter;
        self
    }

    pub fn during_turn(mut self, player: PlayerFilter) -> Self {
        self.during_turn = Some(player);
        self
    }

    pub fn during_combat(mut self) -> Self {
        self.timing = Some(TriggerTimingRestriction::DuringCombat);
        self
    }

    pub fn during_declare_attackers_step(mut self) -> Self {
        self.timing = Some(TriggerTimingRestriction::DuringDeclareAttackersStep);
        self
    }

    pub fn origin_condition(mut self, condition: ZoneChangeOriginCondition) -> Self {
        self.origin_condition = Some(condition);
        self
    }

    pub fn graveyard_surface(mut self, surface: GraveyardTriggerSurface) -> Self {
        self.graveyard_surface = Some(surface);
        self
    }
}

impl Default for ZoneChangeTrigger {
    fn default() -> Self {
        Self::new()
    }
}

impl CompilerTriggerMatcher for ZoneChangeTrigger {
    fn into_trigger(self) -> Trigger {
        Trigger::typed("zone_change", TriggerKind::ZoneChange(self))
    }
}

pub mod zone_changes {
    pub use super::ZoneChangeTrigger;
}

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, TagKeyWalk, Hash)]
pub struct PlayerGetsCountersTrigger {
    pub player: PlayerFilter,
    pub counter_type: Option<CounterType>,
    pub count: CountMode,
}

impl PlayerGetsCountersTrigger {
    pub fn new(player: PlayerFilter) -> Self {
        Self {
            player,
            counter_type: None,
            count: CountMode::One,
        }
    }

    pub fn counter_type(mut self, counter_type: CounterType) -> Self {
        self.counter_type = Some(counter_type);
        self
    }

    pub fn count(mut self, mode: CountMode) -> Self {
        self.count = mode;
        self
    }
}

impl CompilerTriggerMatcher for PlayerGetsCountersTrigger {
    fn into_trigger(self) -> Trigger {
        Trigger::typed(
            "player_gets_counters",
            TriggerKind::PlayerGetsCounters(self),
        )
    }
}

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, TagKeyWalk, Hash)]
pub struct CounterPutOnTrigger {
    pub filter: ObjectFilter,
    pub counter_type: Option<CounterType>,
    pub source_controller: Option<PlayerFilter>,
    pub count: CountMode,
    /// "on a permanent or player" — counters placed on players match too.
    pub include_players: bool,
    /// "on one or more [objects]": counters one instruction puts on several
    /// matching objects are one trigger event (CR 603.2c).
    #[cfg_attr(feature = "serde", serde(default))]
    pub one_or_more_objects: bool,
    #[cfg_attr(feature = "serde", serde(default, skip_serializing_if = "Option::is_none"))]
    pub activation_label: Option<String>,
    #[cfg_attr(feature = "serde", serde(default, skip_serializing_if = "Option::is_none"))]
    pub activation_definition: Option<crate::LinkedExileDefinition>,
    #[cfg_attr(feature = "serde", serde(default, skip_serializing_if = "Option::is_none"))]
    pub cause_designation: Option<String>,
}

impl CounterPutOnTrigger {
    pub fn new(filter: ObjectFilter) -> Self {
        Self {
            filter,
            counter_type: None,
            source_controller: None,
            count: CountMode::One,
            include_players: false,
            one_or_more_objects: false,
            activation_label: None,
            activation_definition: None,
            cause_designation: None,
        }
    }

    pub fn one_or_more_objects(mut self) -> Self {
        self.one_or_more_objects = true;
        self
    }

    pub fn include_players(mut self) -> Self {
        self.include_players = true;
        self
    }

    pub fn counter_type(mut self, counter_type: CounterType) -> Self {
        self.counter_type = Some(counter_type);
        self
    }

    pub fn source_controller(mut self, controller: PlayerFilter) -> Self {
        self.source_controller = Some(controller);
        self
    }

    pub fn count(mut self, mode: CountMode) -> Self {
        self.count = mode;
        self
    }
}

impl CompilerTriggerMatcher for CounterPutOnTrigger {
    fn into_trigger(self) -> Trigger {
        Trigger::typed("counter_put_on", TriggerKind::CounterPutOn(self))
    }
}

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, TagKeyWalk, Hash)]
pub struct CounterRemovedFromTrigger {
    pub filter: ObjectFilter,
    /// Restrict the event to a named counter type when Oracle names it.
    pub counter_type: Option<CounterType>,
    /// Trigger only when the removal leaves no counters of that type on the
    /// object. The event-time `count_after` value avoids observing later
    /// state changes.
    pub last: bool,
    /// Preserve the grouped Oracle surface "one or more counters". A grouped
    /// marker-change event still queues this trigger exactly once.
    pub one_or_more: bool,
    /// Require the counter removal event to have been caused by this trigger's
    /// source. This is the event-provenance meaning of Oracle's "this way".
    pub caused_by_source: bool,
    /// The controller of the effect or cost that removed the counters.
    #[cfg_attr(feature = "serde", serde(default))]
    pub source_controller: Option<PlayerFilter>,
}

impl CounterRemovedFromTrigger {
    pub fn new(filter: ObjectFilter) -> Self {
        Self {
            filter,
            counter_type: None,
            last: false,
            one_or_more: false,
            caused_by_source: false,
            source_controller: None,
        }
    }

    pub fn source_controller(mut self, player: PlayerFilter) -> Self {
        self.source_controller = Some(player);
        self
    }

    pub fn one_or_more(mut self) -> Self {
        self.one_or_more = true;
        self
    }

    pub fn counter_type(mut self, counter_type: CounterType) -> Self {
        self.counter_type = Some(counter_type);
        self
    }

    pub fn last(mut self) -> Self {
        self.last = true;
        self
    }

    pub fn caused_by_source(mut self) -> Self {
        self.caused_by_source = true;
        self
    }
}

impl CompilerTriggerMatcher for CounterRemovedFromTrigger {
    fn into_trigger(self) -> Trigger {
        Trigger::typed(
            "counter_removed_from",
            TriggerKind::CounterRemovedFrom(self),
        )
    }
}

#[cfg(feature = "serde")]
fn spell_or_ability_stack_kind() -> crate::filter_model::StackObjectKind {
    crate::filter_model::StackObjectKind::SpellOrAbility
}

/// Typed characteristic identity. This is an authored predicate on a gain,
/// not a keyword action identity or a string used for presentation.
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, TagKeyWalk)]
pub enum GainedCharacteristic {
    CardType(crate::CardType),
    Subtype(crate::Subtype),
    Supertype(crate::Supertype),
}
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, TagKeyWalk, Hash)]
pub struct CharacteristicGainTrigger {
    pub filter: ObjectFilter,
    pub characteristic: GainedCharacteristic,
}
impl CompilerTriggerMatcher for CharacteristicGainTrigger {
    fn into_trigger(self) -> Trigger { Trigger::characteristic_gained(self) }
}
impl Trigger {
    pub fn characteristic_gained(trigger: CharacteristicGainTrigger) -> Self {
        Self::typed("characteristic_gained", TriggerKind::CharacteristicGained(trigger))
    }
}
