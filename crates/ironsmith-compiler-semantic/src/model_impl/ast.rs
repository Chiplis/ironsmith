use ironsmith_core::tag::TagKeyWalk;

use crate::color::ColorSet;
use crate::cost::OptionalCostRef;
use crate::effect::{ChoiceAggregateMetric, ChoiceCount, EffectId, Until, Value};
use crate::filter::Comparison;
use crate::mana::{ManaCost, ManaSymbol};
use crate::model::RedirectNextTimeDamageDestinationAst;
use crate::model::control_flow::CompilerControlFlowAst;
use crate::model::coordination::CoordinationAst;
use crate::model::resource_choice_clauses::{CompilerIterationAst, CompilerVoteAst};
use crate::object::{AuraAttachmentFilter, CounterType};
use crate::target::{ChooseSpec, ObjectFilter, ObjectRef, PlayerFilter, SourceReferenceSurface};
use crate::types::{CardType, Subtype, SubtypeFamily, Supertype};
use crate::zone::Zone;

use super::super::{
    ClashOpponentAst, ControlDurationAst, DamageBySpec, ExchangeValueAst, ExtraTurnAnchorAst,
    FutureZoneReplacementCausePolicyAst, IfResultPredicate, KeywordAction, LibraryBottomOrderAst,
    LibraryConsultModeAst, LibraryConsultStopRuleAst, ObjectRefAst, PlayerAst,
    PreventNextTimeDamageSourceAst, PreventNextTimeDamageTargetAst, RetargetModeAst,
    ReturnControllerAst, SearchLibrarySlotAst, SharedTypeConstraintAst, TargetAst,
    ZoneReplacementDurationAst,
};
use crate::cards::builders::GrantedAbilityAst;
use crate::model::compiler_semantic::ParsedAbility;

#[path = "ast/queries.rs"]
mod queries;
pub use queries::*;

#[path = "ast/predicates.rs"]
mod predicates;
pub use predicates::*;

#[path = "ast/actions.rs"]
mod actions;
pub use actions::*;

#[path = "ast/effects.rs"]
mod effects;
pub use effects::*;

#[path = "ast/nodes.rs"]
mod nodes;
pub use nodes::*;

/// The authored sentence of a grant to the attached object and, when that
/// sentence reads "<subject> has <granted>", its two parts as the grammar
/// read them.
#[derive(Debug, Clone, PartialEq, Default, TagKeyWalk)]
pub struct AttachedGrantDisplay {
    pub text: String,
    pub parts: Option<ironsmith_core::AttachedGrantAuthoredParts>,
}

impl AttachedGrantDisplay {
    /// "<subject> has <granted>".
    pub fn has(subject: impl AsRef<str>, granted: impl std::fmt::Display) -> Self {
        let parts = ironsmith_core::AttachedGrantAuthoredParts {
            subject: subject.as_ref().to_string(),
            granted: granted.to_string(),
            quoted: false,
        };
        Self {
            text: parts.sentence(),
            parts: Some(parts),
        }
    }

    /// "<subject> has "<granted>"": the granted ability authored inside
    /// quotation marks.
    pub fn has_quoted(subject: impl AsRef<str>, granted: impl std::fmt::Display) -> Self {
        let parts = ironsmith_core::AttachedGrantAuthoredParts {
            subject: subject.as_ref().to_string(),
            granted: granted.to_string(),
            quoted: true,
        };
        Self {
            text: parts.sentence(),
            parts: Some(parts),
        }
    }

    /// A sentence that continues past the granted ability (an appended
    /// rider): the parts still name the subject and the granted ability.
    pub fn followed_by(mut self, rider: &str) -> Self {
        self.text.push_str(rider);
        self
    }
}

impl From<String> for AttachedGrantDisplay {
    fn from(text: String) -> Self {
        Self { text, parts: None }
    }
}

impl From<&str> for AttachedGrantDisplay {
    fn from(text: &str) -> Self {
        Self {
            text: text.to_string(),
            parts: None,
        }
    }
}

impl std::fmt::Display for AttachedGrantDisplay {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.text)
    }
}

#[derive(Debug, Clone, PartialEq, TagKeyWalk)]
pub enum StaticAbilityAst {
    Static(crate::model::CompilerStaticAbilityCore),
    KeywordAction(KeywordAction),
    PregameRevealFromOpeningHand {
        trigger: TriggerSpec,
        effects: Vec<EffectAst>,
        one_shot: bool,
        first_spell_of_game: bool,
        effect_before_timing: bool,
        display: String,
    },
    TokenCreationTemplates {
        controller: PlayerFilter,
        token_filter: ObjectFilter,
        templates: Vec<EffectAst>,
        mode: ironsmith_core::TokenCreationTemplateMode,
        choose_one: bool,
        optional: bool,
        display: String,
        surface: ironsmith_core::TokenCreationTemplateSurface,
    },
    LoseGameReplacement {
        effects: Vec<EffectAst>,
        optional: bool,
        display: String,
    },
    ConditionalStaticAbility {
        ability: Box<StaticAbilityAst>,
        condition: PredicateAst,
    },
    LabeledConditionalStaticAbility {
        ability: Box<StaticAbilityAst>,
        condition: PredicateAst,
        label: String,
    },
    ConditionalKeywordAction {
        action: KeywordAction,
        condition: PredicateAst,
    },
    WithSetQuantifierSurface {
        ability: Box<StaticAbilityAst>,
        surface: ironsmith_core::SetQuantifierSurface,
    },
    GrantStaticAbility {
        filter: ObjectFilter,
        ability: Box<StaticAbilityAst>,
        condition: Option<PredicateAst>,
    },
    GrantKeywordAction {
        filter: ObjectFilter,
        action: KeywordAction,
        condition: Option<PredicateAst>,
    },
    RemoveStaticAbility {
        filter: ObjectFilter,
        ability: Box<StaticAbilityAst>,
    },
    RemoveKeywordAction {
        filter: ObjectFilter,
        action: KeywordAction,
        mode: ironsmith_core::AbilityLossMode,
    },
    AttachedStaticAbilityGrant {
        ability: Box<StaticAbilityAst>,
        display: AttachedGrantDisplay,
        condition: Option<PredicateAst>,
    },
    AttachedKeywordActionGrant {
        action: KeywordAction,
        display: AttachedGrantDisplay,
        condition: Option<PredicateAst>,
        protection_does_not_remove_controlled_attachments: bool,
    },
    AttachedChosenLandwalkGrant {
        snow: bool,
        display: String,
        condition: Option<PredicateAst>,
    },
    EquipmentKeywordActionsGrant {
        actions: Vec<KeywordAction>,
    },
    GrantObjectAbility {
        filter: ObjectFilter,
        ability: ParsedAbility,
        display: String,
        condition: Option<PredicateAst>,
    },
    AttachedObjectAbilityGrant {
        ability: ParsedAbility,
        display: AttachedGrantDisplay,
        condition: Option<PredicateAst>,
    },
    EntryReplacementWithGrantedAbilities {
        entry: crate::model::CompilerStaticAbilityCore,
        abilities: Vec<ParsedAbility>,
    },
    SoulbondSharedObjectAbility {
        ability: ParsedAbility,
    },
    /// "As long as the top card of your graveyard is a creature card, this
    /// creature has the full text of that card and has the text "..."."
    /// (Volrath's Shapeshifter): `abilities` are the quoted texts it also
    /// has, labelled by `ability_labels`.
    SourceHasFullTextOfTopGraveyardCard {
        filter: ObjectFilter,
        abilities: Vec<ParsedAbility>,
        ability_labels: Vec<String>,
        display: String,
    },
    AttachmentRestriction {
        filter: AuraAttachmentFilter,
        display: String,
    },
}

impl From<crate::model::CompilerStaticAbilityCore> for StaticAbilityAst {
    fn from(ability: crate::model::CompilerStaticAbilityCore) -> Self {
        Self::Static(ability)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, TagKeyWalk)]
pub enum TriggerIntroSurfaceAst {
    When,
    Whenever,
    At,
}

#[derive(Debug, Clone, PartialEq, TagKeyWalk)]
pub enum TriggerSpec {
    WithIntro {
        intro: TriggerIntroSurfaceAst,
        trigger: Box<TriggerSpec>,
    },
    /// "Whenever A or B" — fires when any branch's event occurs.
    AnyOf(Vec<TriggerSpec>),
    /// Event-time `while` qualification. This is part of event matching, not
    /// an intervening-if condition that is checked again on resolution.
    ConditionQualified {
        trigger: Box<TriggerSpec>,
        condition: PredicateAst,
        surface: String,
    },
    /// A complete zone-change event, including origin, destination, owner,
    /// controller, quantifier, and event-time turn restrictions.
    ZoneChange(ironsmith_core::trigger_model::ZoneChangeTrigger),
    ControlChanged(ironsmith_core::trigger_model::ControlChangeTrigger),
    RingBearerChosen(PlayerFilter),
    PlayerBecomesTargeted { player: PlayerFilter, source_controller: PlayerFilter, source_kind: ironsmith_core::filter_model::StackObjectKind },
    BecomesTargetedByAbilitySource { target: ObjectFilter, source: ObjectFilter },
    ThisPhasesOut,
    /// "Whenever a mana ability of this creature resolves" (Tyvar).
    SourceManaAbilityResolves,
    PhasingChanged { filter: ObjectFilter, phased_in: bool, one_or_more: bool },
    CardsMilled { player: PlayerFilter, filter: Option<ObjectFilter>, one_or_more: bool, per_player: bool },
    PlayerAttackDeclaration { attacker: PlayerFilter, defender: PlayerFilter, grouping: ironsmith_core::trigger_model::PlayerAttackGrouping },
    StateBased {
        condition: PredicateAst,
        display: String,
    },
    ThisAttacks,
    /// The source attacks while its controller controls a matching permanent.
    /// This predicate is part of the attack event qualification and is not an
    /// intervening-if condition checked again on resolution.
    ThisAttacksWhileYouControl(ObjectFilter),
    ThisAndAnotherAttackDifferentPlayers,
    ThisAttacksPlayerWhoControlsAtLeast {
        count: u32,
        filter: ObjectFilter,
    },
    ThisAttacksWithNOthers {
        other_count: u32,
        display_subject: Option<String>,
        other_filter: Option<ObjectFilter>,
        other_surface: bool,
        /// `Some` when the attacking subject is a filtered object (such as
        /// the equipped creature) rather than the source.
        subject_filter: Option<ObjectFilter>,
    },
    ThisAttacksWithExactlyNOthers(u32),
    ThisAttacksAndIsntBlocked,
    ThisAttacksWhileSaddled,
    Attacks(ObjectFilter),
    AttacksAndIsntBlocked(ObjectFilter),
    AttacksAndIsntBlockedOneOrMore(ObjectFilter),
    AttacksWhileSaddled(ObjectFilter),
    AttacksOneOrMore(ObjectFilter),
    PlayersAttackedOneOrMore(PlayerFilter),
    PlayerAttacksOneOrMore {
        attacker: PlayerFilter,
        target: ironsmith_core::AttackTargetRestriction,
    },
    /// A matching player attacks one matching defender with one or more
    /// creatures. Unlike `PlayerAttacksOneOrMore`, grouping is scoped to the
    /// attacked defender rather than the whole attack declaration.
    PlayerAttacksTargetWithOneOrMore {
        attacker: PlayerFilter,
        target: ironsmith_core::AttackTargetRestriction,
    },
    AttacksOneOrMoreWithMinTotal {
        filter: ObjectFilter,
        min_total_attackers: u32,
        /// "[a player] attacks with [N or more] creatures": grouped per
        /// attacking player rather than across the whole declaration.
        per_attacking_player: bool,
    },
    AttacksOneOrMoreWithExactTotal {
        filter: ObjectFilter,
        total_attackers: u32,
    },
    AttacksOneOrMoreWithAggregate {
        filter: ObjectFilter,
        metric: ChoiceAggregateMetric,
        comparison: Comparison,
    },
    AttacksAlone(ObjectFilter),
    AttacksYouOrPlaneswalkerYouControl(ObjectFilter),
    AttacksYouOrPlaneswalkerYouControlOneOrMore(ObjectFilter),
    ThisBlocks,
    ThisBlocksObject {
        filter: ObjectFilter,
        /// `None` is a per-object trigger; `Some(N)` is one aggregated
        /// declaration containing at least N matching blocked objects.
        min_blocked_objects: Option<u32>,
    },
    Blocks(ObjectFilter),
    BlocksOneOrMore(ObjectFilter),
    /// One per blocking pair where `subject` is either the blocker or the
    /// blocked creature and the participant on the other side matches
    /// `other`. This preserves authored tagged subjects such as "enchanted
    /// creature blocks or becomes blocked by a creature ..." without
    /// pretending that the Aura source is itself in combat.
    BlocksOrBecomesBlockedByObject {
        subject: ObjectFilter,
        other: ObjectFilter,
    },
    BlocksObjectWithLesserPower {
        blocker: ObjectFilter,
        blocked: ObjectFilter,
    },
    /// One per blocking pair: "[blocker] blocks [blocked object]" where the
    /// blocker is a filtered subject such as "equipped creature".
    BlocksObject {
        blocker: ObjectFilter,
        blocked: ObjectFilter,
    },
    ThisBecomesBlocked,
    BecomesBlocked(ObjectFilter),
    ThisBecomesBlockedByObject(ObjectFilter),
    BecomesBlockedByObjectWithLesserPower {
        blocked: ObjectFilter,
        blocker: ObjectFilter,
    },
    ThisDies,
    ThisDiesOrIsExiled,
    ThisDiesOrIsExiledWithSurface(crate::target::SourceReferenceSurface),
    ThisExiledFromBattlefieldDuringCostOfAbilityWithMarker {
        marker: String,
    },
    ThisLeavesBattlefield,
    ThisLeavesBattlefieldWithSurface(crate::target::SourceReferenceSurface),
    ThisMutates,
    ThisBecomesMonstrous,
    /// "When this Class becomes level N" (CR 716.2a).
    ThisClassBecomesLevel(u32),
    ThisBecomesTapped,
    AttachmentChanged { attachment: ObjectFilter, recipient: ObjectFilter, attached: bool },
    PermanentBecomesTapped(ObjectFilter),
    PermanentTappedToPayCost { filter: ObjectFilter, cost_kind: ironsmith_core::OptionalCostKind },
    PermanentBecomesTappedOneOrMore(ObjectFilter),
    ThisBecomesUntapped,
    PlayerChangesTapState {
        player: PlayerFilter,
        filter: ObjectFilter,
        tapped: bool,
        one_or_more: bool,
        during_untap_step: Option<PlayerFilter>,
    },
    PermanentBecomesUntapped {
        filter: ObjectFilter,
        one_or_more: bool,
    },
    ThisTurnedFaceUp,
    TurnedFaceUp(ObjectFilter),
    ThisBecomesTargeted,
    BecomesTargeted(ObjectFilter),
    ThisBecomesTargetedBySpell(ObjectFilter),
    ThisBecomesTargetedByStackObject(ObjectFilter),
    BecomesTargetedByStackObject {
        target: ObjectFilter,
        stack_object: ObjectFilter,
    },
    BecomesTargetedBySourceController {
        target: ObjectFilter,
        source_controller: PlayerFilter,
    },
    PlayerOrObjectBecomesTargetedBySourceController {
        player: PlayerFilter,
        object: ObjectFilter,
        source_controller: PlayerFilter,
        source_kind: ironsmith_core::filter_model::StackObjectKind,
        /// "You and/or at least one permanent you control": once per spell or
        /// ability rather than once per matching target.
        once_per_stack_object: bool,
    },
    ThisDealsDamage,
    ThisDealsDamageToPlayer {
        player: PlayerFilter,
        amount: Option<crate::filter::Comparison>,
    },
    ThisDealsDamageTo(ObjectFilter),
    ThisDealsCombatDamage,
    ThisDealsCombatDamageTo(ObjectFilter),
    DealsDamage {
        source: ObjectFilter,
        source_surface: crate::triggers::DamageSourceSurface,
    },
    DealsDamageTo {
        source: ObjectFilter,
        target: ObjectFilter,
        source_surface: crate::triggers::DamageSourceSurface,
        /// "... deals damage to that creature": the damaged object must be a
        /// target of the damage source's resolving spell or ability (CR 115.1).
        recipient_is_source_target: bool,
        /// "deals noncombat damage to ...".
        noncombat_only: bool,
        /// "... equal to that creature's toughness" (Taii Wakeen).
        amount_equals_target_toughness: bool,
    },
    DealsDamageToPlayer {
        source: ObjectFilter,
        player: PlayerFilter,
        source_surface: crate::triggers::DamageSourceSurface,
        /// "deal damage to your opponents": one event for the whole batch.
        damaged_player_one_or_more: bool,
    },
    DealsExactDamageToObjectOrPlayer {
        source: ObjectFilter,
        object: ObjectFilter,
        player: PlayerFilter,
        player_first: bool,
        amount: u32,
        source_surface: crate::triggers::DamageSourceSurface,
    },
    DealsNoncombatDamageToPlayer {
        source: ObjectFilter,
        player: PlayerFilter,
        source_surface: crate::triggers::DamageSourceSurface,
        damaged_player_one_or_more: bool,
        during_turn: Option<PlayerFilter>,
    },
    DealsCombatDamage(ObjectFilter),
    DealsCombatDamageTo {
        source: ObjectFilter,
        target: ObjectFilter,
    },
    PlayerPlaysLand {
        player: PlayerFilter,
        filter: ObjectFilter,
    },
    PlayerGivesGift(PlayerFilter),
    PlayerSearchesLibrary(PlayerFilter),
    PlayerShufflesLibrary {
        player: PlayerFilter,
        caused_by_effect: bool,
        source_controller_shuffles: bool,
    },
    PlayerAddsManaFromSource {
        player: PlayerFilter,
        filter: ObjectFilter,
    },
    PlayerTapsForMana {
        player: PlayerFilter,
        filter: ObjectFilter,
    },
    PlayerRollsToVisitAttractions {
        player: PlayerFilter,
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
    AbilityActivated {
        activator: PlayerFilter,
        filter: ObjectFilter,
        non_mana_only: bool,
        loyalty_only: bool,
        activation_cost_has_tap: Option<bool>,
    },
    AbilityTriggered {
        another: bool,
        source_filter: Option<ObjectFilter>,
        caused_by_source_entering: bool,
        /// The ability triggered on that same source's attack declaration.
        caused_by_source_attacking: bool,
        /// Any permanent entering the battlefield caused the ability to
        /// trigger ("a permanent entering causes a triggered ability to
        /// trigger").
        caused_by_permanent_entering: bool,
    },
    ThisIsDealtDamage,
    ThisIsDealtCombatDamage,
    IsDealtDamage(ObjectFilter),
    IsDealtCombatDamage(ObjectFilter),
    IsDealtExcessNoncombatDamage(ObjectFilter),
    IsDealtExcessDamage { filter: ObjectFilter, combat_only: bool },
    YouGainLife,
    PlayerGainsLife { player: PlayerFilter, during_turn: Option<PlayerFilter> },
    YouGainLifeCausedBy(ObjectFilter),
    YouGainLifeDuringTurn(PlayerFilter),
    PlayerLosesLife(PlayerFilter),
    PlayersLoseLifeOneOrMore(PlayerFilter),
    OpponentsEachLoseExactLife {
        amount: u32,
    },
    PlayerLosesGame(PlayerFilter),
    PlayerLosesLifeDuringTurn {
        player: PlayerFilter,
        during_turn: PlayerFilter,
    },
    YouDrawCard,
    PlayerDrawsCard(PlayerFilter),
    PlayerDrawsCardDuringTurn { player: PlayerFilter, during_turn: PlayerFilter },
    PlayerDrawsFirstCardInOwnDrawStep(PlayerFilter),
    PlayerDrawsCardNotDuringTurn {
        player: PlayerFilter,
        during_turn: PlayerFilter,
    },
    PlayerDrawsCardExceptFirstInDrawStep(PlayerFilter),
    PlayerDrawsNthCardEachTurn {
        player: PlayerFilter,
        card_number: u32,
    },
    PlayerDrawsNumberedCardsEachTurn {
        player: PlayerFilter,
        card_numbers: Vec<u32>,
    },
    PlayerDiscardsCard {
        player: PlayerFilter,
        filter: Option<ObjectFilter>,
        cause_controller: Option<PlayerFilter>,
        effect_like_only: bool,
        one_or_more: bool,
    },
    PlayerRevealsCard {
        player: PlayerFilter,
        filter: ObjectFilter,
        from_source: bool,
        first_draw_pair: Option<ironsmith_core::LinkedExilePair>,
    },
    PlayerSacrifices {
        player: PlayerFilter,
        filter: ObjectFilter,
        one_or_more: bool,
    },
    PermanentSacrificed(ObjectFilter),
    PermanentDestroyed(ObjectFilter),
    TokensCreated {
        player: PlayerFilter,
        filter: ObjectFilter,
        one_or_more: bool,
    },
    LeavesBattlefield(ObjectFilter),
    /// "Whenever a creature is exiled from the battlefield" (Soulherder).
    ExiledFromBattlefield(ObjectFilter),
    LeavesBattlefieldWithoutDying {
        filter: ObjectFilter,
        one_or_more: bool,
    },
    Dies(ObjectFilter),
    DiesOneOrMore(ObjectFilter),
    DiesDuringTurn {
        filter: ObjectFilter,
        one_or_more: bool,
        during_turn: PlayerFilter,
    },
    DiesDuringCombat {
        filter: Option<ObjectFilter>,
        one_or_more: bool,
    },
    HauntedCreatureDies,
    PutIntoGraveyard(ObjectFilter),
    PutIntoGraveyardOneOrMore(ObjectFilter),
    PutIntoGraveyardFromZone {
        filter: ObjectFilter,
        from: Zone,
        one_or_more: bool,
        /// "a spell or ability an opponent controls causes ... to be put
        /// into your graveyard"
        cause_filter: Option<crate::events::cause::CauseFilter>,
    },
    PutIntoGraveyardFromAnyExcept {
        filter: ObjectFilter,
        excluded: Zone,
        one_or_more: bool,
    },
    PutIntoExileFromZones {
        filter: ObjectFilter,
        from: Vec<Zone>,
        one_or_more: bool,
        during_turn: Option<PlayerFilter>,
        cause_filter: Option<crate::events::cause::CauseFilter>,
    },
    CardsLeaveYourGraveyard {
        filter: ObjectFilter,
        one_or_more: bool,
        during_your_turn: bool,
    },
    CounterPutOn {
        filter: ObjectFilter,
        cause_designation: Option<String>,
        activation_label: Option<String>,
        counter_type: Option<CounterType>,
        source_controller: Option<PlayerFilter>,
        one_or_more: bool,
        include_players: bool,
        /// "on one or more [objects]" (plural recipients, CR 603.2c).
        one_or_more_objects: bool,
    },
    NthCounterPutOn {
        filter: ObjectFilter,
        counter_type: CounterType,
        counter_number: u32,
    },
    CounterRemovedFrom {
        filter: ObjectFilter,
        source_controller: Option<PlayerFilter>,
        counter_type: Option<CounterType>,
        last: bool,
        one_or_more: bool,
        caused_by_source: bool,
    },
    PlayerGetsCounters {
        player: PlayerFilter,
        counter_type: Option<CounterType>,
        one_or_more: bool,
    },
    DiesCreatureDealtDamageByThisTurn {
        victim: ObjectFilter,
        damager: DamageBySpec,
    },
    DiesCreatureDealtDamageByFilteredSourceThisTurn {
        victim: ObjectFilter,
        damager_filter: ObjectFilter,
    },
    SpellCast {
        filter: Option<ObjectFilter>,
        mana_source_filter: Option<ObjectFilter>,
        caster: PlayerFilter,
        timing: Option<ironsmith_core::TriggerTimingRestriction>,
        during_turn: Option<PlayerFilter>,
        min_spells_this_turn: Option<u32>,
        exact_spells_this_turn: Option<u32>,
        from_not_hand: bool,
    },
    /// Name comparison against cards in a zone, evaluated at cast time.
    SpellCastSameNameCardInZone {
        filter: Option<ObjectFilter>,
        caster: PlayerFilter,
        zone: Zone,
        owner: PlayerFilter,
    },
    /// Passive "the Nth spell of a turn is cast" trigger. Unlike a player's
    /// Nth-spell trigger, this count spans spells cast by every player.
    NthSpellOfTurnCast {
        spell_number: u32,
    },
    SpellCopied {
        filter: Option<ObjectFilter>,
        copier: PlayerFilter,
    },
    SpellCountered {
        filter: Option<ObjectFilter>,
        controller: PlayerFilter,
    },
    EntersBattlefield {
        filter: ObjectFilter,
        cause_filter: Option<crate::events::cause::CauseFilter>,
        origin_condition: Option<ironsmith_core::trigger_model::ZoneChangeOriginCondition>,
        during_turn: Option<PlayerFilter>,
    },
    EntersBattlefieldOneOrMore {
        filter: ObjectFilter,
        cause_filter: Option<crate::events::cause::CauseFilter>,
        origin_condition: Option<ironsmith_core::trigger_model::ZoneChangeOriginCondition>,
    },
    EntersBattlefieldFromZone {
        filter: ObjectFilter,
        from: Zone,
        owner: Option<PlayerFilter>,
        one_or_more: bool,
        cause_filter: Option<crate::events::cause::CauseFilter>,
        /// Enter from anywhere other than `from` ("from anywhere other than
        /// your hand").
        excluded: bool,
    },
    EntersBattlefieldTapped {
        filter: ObjectFilter,
        cause_filter: Option<crate::events::cause::CauseFilter>,
    },
    EntersBattlefieldUntapped {
        filter: ObjectFilter,
        cause_filter: Option<crate::events::cause::CauseFilter>,
    },
    BeginningOfUpkeep(PlayerFilter),
    BeginningOfDrawStep(PlayerFilter),
    BeginningOfCombat(PlayerFilter),
    BeginningOfAddedCombat,
    EndOfCombat,
    BeginningOfEndStep(PlayerFilter),
    BeginningOfTheEndStep,
    /// "each player's end step": `BeginningOfEndStep(Any)` with the
    /// player-naming surface.
    BeginningOfEachPlayersEndStep,
    BeginningOfMonarchEndStep,
    BeginningOfMainPhase {
        player: PlayerFilter,
        surface: ironsmith_core::trigger_model::MainPhaseSurface,
    },
    BeginningOfPrecombatMain(PlayerFilter),
    BeginningOfPostcombatMain {
        player: PlayerFilter,
        surface: ironsmith_core::trigger_model::PostcombatMainPhaseSurface,
    },
    DayNightChanged,
    /// "Whenever damage that would be dealt to you is prevented" (Selfless Squire).
    DamageToPlayerPrevented(PlayerFilter),
    /// "Whenever damage [from a <quality> source] is prevented this way";
    /// only meaningful as a delayed trigger linked to the preceding shield.
    /// Delayed watcher bound to the preceding play permission.
    SpellCastThroughPreviousPermission,
    /// "whenever you play a land or cast a spell this way" (Apple of Eden):
    /// a delayed watcher bound to the exact preceding play grants. The boxed
    /// play-or-cast event supplies the body's event references.
    PlayedOrCastThroughPreviousPermission(Box<TriggerSpec>),
    DamagePreventedThisWay {
        source_filter: Option<ObjectFilter>,
    },
    ThisEntersBattlefield {
        origin_condition: Option<ironsmith_core::trigger_model::ZoneChangeOriginCondition>,
    },
    ThisEntersBattlefieldWithSurface {
        surface: crate::target::SourceReferenceSurface,
        subject_number: ironsmith_core::trigger_model::TriggerSubjectNumber,
        origin_condition: Option<ironsmith_core::trigger_model::ZoneChangeOriginCondition>,
    },
    ThisEntersBattlefieldFromZone {
        subject_filter: ObjectFilter,
        from: Zone,
        owner: Option<PlayerFilter>,
    },
    ThisTransforms {
        destination_name: Option<String>,
    },
    ThisTransformsWithSurface {
        surface: crate::target::SourceReferenceSurface,
        destination_name: Option<String>,
    },
    /// "Whenever a permanent you control transforms".
    PermanentTransforms(ObjectFilter),
    ThisDealsCombatDamageToPlayer {
        player: PlayerFilter,
        source_surface: Option<crate::target::SourceReferenceSurface>,
    },
    DealsCombatDamageToPlayer {
        source: ObjectFilter,
        player: PlayerFilter,
    },
    DealsCombatDamageToPlayerOneOrMore {
        source: ObjectFilter,
        player: PlayerFilter,
        /// "... to a player" (once for each damaged player, CR 603.2c) as
        /// opposed to "... to one or more players".
        each_damaged_player: bool,
        /// Singular “a player/an opponent controls” groups each controller;
        /// plural “your opponents control” does not.
        per_source_controller: bool,
        /// The damaged players, rather than the damaging sources, are the
        /// grammatical subject of this trigger.
        recipient_passive: bool,
        during_your_turn: bool,
        /// "... to a player or battle" (Zurgo and Ojutai): damaged
        /// permanents matching this filter are grouped recipients too.
        object_recipient: Option<ObjectFilter>,
    },
    YouCastThisSpell,
    /// A completed custom-labelled operation, independent of keyword identity.
    NamedAction {
        label: String,
        player: PlayerFilter,
        source_filter: ObjectFilter,
        object_filter: Option<ObjectFilter>,
        minimum_amount: u32,
    },
    NamedActionParticipant {
        label: String,
        player: PlayerFilter,
        participant_filter: ObjectFilter,
        performer_filter: Option<ObjectFilter>,
        one_or_more: bool,
    },
    KeywordAction {
        action: crate::events::KeywordActionKind,
        player: PlayerFilter,
        source_filter: Option<ObjectFilter>,
        during_your_turn: bool,
    },
    KeywordActionTaggedObject {
        action: crate::events::KeywordActionKind,
        player: PlayerFilter,
        source_filter: ObjectFilter,
        object_tag: crate::tag::TagRef,
        object_filter: ObjectFilter,
        during_your_main_phase: bool,
    },
    KeywordActionFromSource {
        action: crate::events::KeywordActionKind,
        player: PlayerFilter,
    },
    WinsClash {
        player: PlayerFilter,
        surface: ironsmith_core::ClashWinTriggerSurface,
    },
    Expend {
        player: PlayerFilter,
        amount: u32,
    },
    SagaChapter(Vec<u32>),
    /// CR 309.4c room ability: "When you move your venture marker into this
    /// room". Carries the printed room name and the rooms its arrows lead to.
    DungeonRoom {
        room: String,
        leads_to: Vec<String>,
    },
    FinalChapterAbilityResolved(ObjectFilter),
    Either(Box<TriggerSpec>, Box<TriggerSpec>),
    PermanentTransformsInto { filter: ObjectFilter, destination: ObjectFilter },
    PermanentMutates(ObjectFilter),
    PlayerTurnsFaceUp { player: PlayerFilter, filter: ObjectFilter },
    /// Dethrone: qualify the attacked player at declaration, not resolution.
    ThisAttacksPlayerWithMostLife,
    DamageReceived { target: ChooseSpec, combat: Option<bool>, minimum: Option<u32>, single_source: bool },
    PlayerRollsResultMatching { player: PlayerFilter, result: Comparison, natural: bool },
    PlayerRollsNthDie { player: PlayerFilter, ordinal: u32 },
    AttacksPlayerAlone(ObjectFilter),
    BecomesBlockedOneOrMore(ObjectFilter),
    KeywordActionOneOrMore { action: crate::events::KeywordActionKind, player: PlayerFilter, source_filter: ObjectFilter },
    PlayerPaysLife(PlayerFilter),
    PlayerBecomesMonarch(PlayerFilter),
    /// "Whenever the final chapter ability of a Saga you control triggers".
    FinalChapterAbilityTriggers(ObjectFilter),
    StackObjectAdded,
    StateBasedObjects { filter: ObjectFilter, display: String },
    AttachmentChangedToPlayer { attachment: ObjectFilter, recipient: PlayerFilter, attached: bool },
    /// Append-only: "Whenever this and at least one other <filter> become
    /// tapped" (one simultaneous action taps both).
    ThisAndOtherBecomeTapped { other: ObjectFilter },
    PlayerRollsPlanarDie { player: PlayerFilter },
}
