//! Modular static ability system for MTG.
//!
//! This module provides a trait-based architecture for static abilities.
//! Each ability type implements the `StaticAbilityKind` trait, allowing for:
//! - Co-located tests with each ability implementation
//! - Self-contained ability logic
//! - Easy addition of new abilities without modifying central code
//! - Scalable to thousands of unique card abilities
//!
//! # Module Structure
//!
//! ```text
//! static_abilities/
//!   mod.rs              - This file, trait definition and StaticAbility wrapper
//!   id.rs               - StaticAbilityId enum for identity checking
//!   keywords.rs         - Simple keyword abilities (Flying, Trample, etc.)
//!   combat.rs           - Combat modifiers (MustAttack, CantBlock, etc.)
//!   protection.rs       - Protection, Hexproof, Ward, Shroud
//!   continuous.rs       - Effect-generating abilities (Anthem, GrantAbility, etc.)
//!   cost_modifiers.rs   - Cost modification (Affinity, Delve, Convoke, etc.)
//!   restrictions.rs     - Game rule restrictions (PlayersCantGainLife, etc.)
//!   characteristics.rs  - Characteristic-defining abilities
//!   misc.rs             - Other abilities
//! ```
//!
//! # Usage
//!
//! ```ignore
//! use ironsmith::static_abilities::{StaticAbility, StaticAbilityId};
//!
//! // Create abilities using convenience constructors
//! let flying = StaticAbility::flying();
//! let anthem = StaticAbility::anthem(filter, 1, 1);
//!
//! // Check ability identity
//! if ability.id() == StaticAbilityId::Flying {
//!     // Handle flying
//! }
//!
//! // Generate continuous effects
//! let effects = ability.generate_effects(source, controller);
//! ```
use crate::target::ObjectFilter;

mod characteristics;
mod combat;
mod compiler_model;
mod continuous;
mod cost_modifiers;
mod id;
mod keywords;
pub(crate) mod misc;
mod model_interpreter;
mod protection;
#[cfg(any(test, ironsmith_runtime_parser_tests))]
pub(crate) use protection::describe_protection_mana_value_scope;
mod restrictions;
mod text_utils;

// Re-export the ID enum
pub use id::StaticAbilityId;

// Re-export ability structs for direct construction
pub use characteristics::*;
pub use combat::*;
pub use compiler_model::StaticAbilityModelConversionError;
pub use continuous::*;
pub use cost_modifiers::*;
pub use ironsmith_core::ThisSpellCastTiming;
pub use keywords::*;
pub use misc::*;
pub(crate) use misc::DamageAmountReplacementMatcher;
pub use model_interpreter::{CompiledStaticAbility, StaticAbilityModelInterpreter};
pub use protection::*;
pub use restrictions::*;

pub(crate) use continuous::{
    resolve_anthem_count_expression_checked, resolve_anthem_count_expression_checked_in_context,
    SetMember, set_constrained_count, set_constrained_member_count,
};
use std::sync::Arc;

use crate::continuous::ContinuousEffect;
use crate::game_state::GameState;
use crate::ids::{ObjectId, PlayerId};
pub use ironsmith_core::{
    IntrinsicStartingCounter, CompanionDeckCardFacts, CompanionDeckCondition, ConditionalSpellKeywordKind,
    ConditionalSpellKeywordSpec, EscalateSpec, GraveyardCountMetric, PregameActionKind,
    PregameBeginOnBattlefieldSpec, PregameExileDraftedCardsSpec, PregameRevealFromOpeningHandSpec,
    SpliceQuality, SpliceSpec,
};

/// Combat-object kind against which a defending player's per-attacker tax is
/// being evaluated. Keeping this separate from `AttackTarget` lets static
/// abilities declare their authored scope without depending on a particular
/// battlefield object ID.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AttackTaxTargetKind {
    Player,
    Planeswalker,
    Battle,
}

impl From<&crate::combat_state::AttackTarget> for AttackTaxTargetKind {
    fn from(target: &crate::combat_state::AttackTarget) -> Self {
        match target {
            crate::combat_state::AttackTarget::Player(_) => Self::Player,
            crate::combat_state::AttackTarget::Planeswalker(_) => Self::Planeswalker,
            crate::combat_state::AttackTarget::Battle(_) => Self::Battle,
            // Never declared as an attack target; taxes are paid as attackers
            // are declared (CR 508.1g), and it counts as no planeswalker or
            // battle.
            crate::combat_state::AttackTarget::Nothing { .. } => Self::Player,
        }
    }
}

/// Extra condition for "Cast this spell only ..." restrictions.
#[derive(Debug, Clone, PartialEq)]
pub enum ThisSpellCastCondition {
    /// "only if you've been attacked this step"
    YouWereAttackedThisStep,
    /// "only if [player] cast N or more [matching] spells this turn"
    PlayerCastSpellThisTurnOrMore {
        player: crate::target::PlayerFilter,
        spell_filter: crate::target::ObjectFilter,
        count: u32,
    },
    /// "only if a creature is attacking you"
    CreatureIsAttackingYou,
    /// "only if a creature died this turn" (CR 700.4)
    CreatureDiedThisTurn,
    /// "only if no permanents named <name> are on the battlefield"
    NoPermanentsNamedOnBattlefield(String),
    /// "only if you control N or more matching permanents"
    YouControlAtLeast {
        filter: crate::target::ObjectFilter,
        count: u32,
    },
    /// "only if you control fewer creatures than each opponent"
    YouControlFewerCreaturesThanEachOpponent,
    /// "only if you control N or more permanents whose names contain <word>"
    YouControlNameWordOrMore { word: &'static str, count: u32 },
    /// A typed cast-time condition evaluated with the spell as source.
    Condition(ironsmith_core::Condition),
}

/// Cast-time restriction for "Cast this spell only ..." lines.
#[derive(Debug, Clone, PartialEq)]
pub struct ThisSpellCastRestrictionKind {
    pub timing: Option<ThisSpellCastTiming>,
    pub condition: Option<ThisSpellCastCondition>,
}

impl ThisSpellCastRestrictionKind {
    pub fn timing(timing: ThisSpellCastTiming) -> Self {
        Self {
            timing: Some(timing),
            condition: None,
        }
    }

    pub fn timing_and_condition(
        timing: ThisSpellCastTiming,
        condition: ThisSpellCastCondition,
    ) -> Self {
        Self {
            timing: Some(timing),
            condition: Some(condition),
        }
    }

    pub fn condition(condition: ThisSpellCastCondition) -> Self {
        Self {
            timing: None,
            condition: Some(condition),
        }
    }

    pub fn during_declare_attackers_step() -> Self {
        Self::timing(ThisSpellCastTiming::DuringDeclareAttackersStep)
    }

    pub fn during_declare_attackers_step_if_you_were_attacked_this_step() -> Self {
        Self::timing_and_condition(
            ThisSpellCastTiming::DuringDeclareAttackersStep,
            ThisSpellCastCondition::YouWereAttackedThisStep,
        )
    }

    pub fn during_combat() -> Self {
        Self::timing(ThisSpellCastTiming::DuringCombat)
    }

    pub fn during_combat_before_blockers_are_declared() -> Self {
        Self::timing(ThisSpellCastTiming::DuringCombatBeforeBlockersAreDeclared)
    }

    pub fn during_combat_after_blockers_are_declared() -> Self {
        Self::timing(ThisSpellCastTiming::DuringCombatAfterBlockersAreDeclared)
    }

    pub fn during_combat_on_your_turn_before_blockers_are_declared() -> Self {
        Self::timing(ThisSpellCastTiming::DuringCombatOnYourTurnBeforeBlockersAreDeclared)
    }

    pub fn during_combat_on_opponents_turn() -> Self {
        Self::timing(ThisSpellCastTiming::DuringCombatOnOpponentsTurn)
    }

    pub fn before_attackers_are_declared() -> Self {
        Self::timing(ThisSpellCastTiming::BeforeAttackersAreDeclared)
    }

    pub fn before_combat_damage_step() -> Self {
        Self::timing(ThisSpellCastTiming::BeforeCombatDamageStep)
    }

    pub fn during_opponents_upkeep() -> Self {
        Self::timing(ThisSpellCastTiming::DuringOpponentsUpkeep)
    }

    pub fn during_opponents_turn_after_upkeep() -> Self {
        Self::timing(ThisSpellCastTiming::DuringOpponentsTurnAfterUpkeep)
    }

    pub fn during_your_end_step() -> Self {
        Self::timing(ThisSpellCastTiming::DuringYourEndStep)
    }

    pub fn if_you_cast_another_spell_this_turn() -> Self {
        Self::condition(ThisSpellCastCondition::PlayerCastSpellThisTurnOrMore {
            player: crate::target::PlayerFilter::You,
            spell_filter: crate::target::ObjectFilter::default(),
            count: 1,
        })
    }

    pub fn if_you_cast_another_green_spell_this_turn() -> Self {
        Self::condition(ThisSpellCastCondition::PlayerCastSpellThisTurnOrMore {
            player: crate::target::PlayerFilter::You,
            spell_filter: crate::target::ObjectFilter::default().with_colors(
                crate::color::ColorSet::from_color(crate::color::Color::Green),
            ),
            count: 1,
        })
    }

    pub fn if_opponent_cast_creature_spell_this_turn() -> Self {
        Self::condition(ThisSpellCastCondition::PlayerCastSpellThisTurnOrMore {
            player: crate::target::PlayerFilter::Opponent,
            spell_filter: crate::target::ObjectFilter::default()
                .with_type(crate::types::CardType::Creature),
            count: 1,
        })
    }

    pub fn if_creature_is_attacking_you() -> Self {
        Self::condition(ThisSpellCastCondition::CreatureIsAttackingYou)
    }

    pub fn if_creature_died_this_turn() -> Self {
        Self::condition(ThisSpellCastCondition::CreatureDiedThisTurn)
    }

    pub fn after_combat() -> Self {
        Self::timing(ThisSpellCastTiming::AfterCombat)
    }

    pub fn if_no_permanents_named_on_battlefield(name: impl Into<String>) -> Self {
        Self::condition(ThisSpellCastCondition::NoPermanentsNamedOnBattlefield(
            name.into(),
        ))
    }

    pub fn if_you_control_snow_land() -> Self {
        Self::condition(ThisSpellCastCondition::YouControlAtLeast {
            filter: crate::target::ObjectFilter::default()
                .with_type(crate::types::CardType::Land)
                .with_supertype(crate::types::Supertype::Snow),
            count: 1,
        })
    }

    pub fn if_you_control_fewer_creatures_than_each_opponent() -> Self {
        Self::condition(ThisSpellCastCondition::YouControlFewerCreaturesThanEachOpponent)
    }

    pub fn if_you_control_subtype_or_more(subtype: crate::types::Subtype, count: u32) -> Self {
        Self::condition(ThisSpellCastCondition::YouControlAtLeast {
            filter: crate::target::ObjectFilter::default().with_subtype(subtype),
            count,
        })
    }

    pub fn if_you_control_name_word_or_more(word: &'static str, count: u32) -> Self {
        Self::condition(ThisSpellCastCondition::YouControlNameWordOrMore { word, count })
    }
}

crate::boxed_clone::define_boxed_clone!(StaticAbilityKindClone, StaticAbilityKind);

/// An explicitly declared source-owned program offered during a reveal action.
#[derive(Debug, Clone)]
pub struct RevealActionOffer {
    pub label: String,
    pub source_zones: Vec<crate::zone::Zone>,
    pub max_per_player_turn: Option<u32>,
    pub arrival_zone: crate::zone::Zone,
    pub effects: Vec<crate::effect::Effect>,
    pub display: String,
}

/// A static ability read as a rule about the object that has it: the words
/// after that object's name, in the object's number ("Enchanted creature
/// attacks each combat if able", "Goblins you control attack each combat if
/// able"). The ability's own display is the singular rule, capitalized.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecipientRule {
    singular: String,
    plural: String,
}

impl RecipientRule {
    /// A rule worded alike of one object and of several ("can't block").
    pub fn uniform(words: impl Into<String>) -> Self {
        let words = words.into();
        Self { singular: words.clone(), plural: words }
    }

    /// A rule whose verb or pronoun agrees with its subject.
    pub fn numbered(singular: impl Into<String>, plural: impl Into<String>) -> Self {
        Self { singular: singular.into(), plural: plural.into() }
    }

    /// The rule after a subject of the given number.
    pub fn words(&self, singular: bool) -> &str {
        if singular { &self.singular } else { &self.plural }
    }

    /// The rule as the display of the ability itself: no subject, capitalized.
    pub fn display(&self) -> String {
        let mut chars = self.singular.chars();
        chars
            .next()
            .map(|first| first.to_uppercase().chain(chars).collect())
            .unwrap_or_default()
    }
}

/// A static ability read as a sentence about the object that has it (see
/// [`StaticAbilityKind::recipient_reading`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecipientReading {
    pub sentence: String,
    /// The sentence opens with the recipient ("Enchanted creature can't
    /// block"); a gate then trails it. Otherwise a gate leads ("As long as
    /// ..., all creatures able to block enchanted creature do so").
    pub subject_led: bool,
}

impl RecipientReading {
    /// A recipient's name inside a sentence ("enchanted creature").
    pub fn mid_sentence(name: &str) -> String {
        let mut chars = name.chars();
        chars
            .next()
            .map(|first| first.to_lowercase().chain(chars).collect())
            .unwrap_or_default()
    }

    /// The sentence under `gate` ("as long as ..."), placed by its shape.
    pub fn gated(&self, gate: Option<&str>) -> String {
        match gate {
            None => self.sentence.clone(),
            Some(gate) if self.subject_led => format!("{} {gate}", self.sentence),
            Some(gate) => format!("{gate}, {}", Self::mid_sentence(&self.sentence)),
        }
    }
}

/// Trait for static ability behavior.
///
/// All static abilities implement this trait. Each ability is responsible for:
/// - Providing its identity (for equality/matching checks)
/// - Generating continuous effects (if applicable)
/// - Applying game restrictions (if applicable)
/// - Providing display text
///
/// Most abilities only override a few methods - the defaults handle the common case
/// of simple keyword abilities that don't generate effects.
pub trait StaticAbilityKind: std::fmt::Debug + Send + Sync + StaticAbilityKindClone {
    /// Get the unique identifier for this ability type.
    ///
    /// Used for identity checks like `ability.id() == StaticAbilityId::Flying`.
    fn id(&self) -> StaticAbilityId;

    /// Human-readable display name for this ability.
    ///
    /// Examples: "Flying", "Protection from red", "Creatures you control get +1/+1"
    fn display(&self) -> String;

    /// [`Self::display`] and how it ends: a reading its producer closed
    /// with a quoted rule needs no period of its own.
    fn display_with_ending(&self) -> (String, ironsmith_core::sentence_punctuation::SentenceEnding) {
        (self.display(), ironsmith_core::sentence_punctuation::SentenceEnding::Open)
    }

    /// [`Self::display`] as the typed parts of "<subject> <verb>
    /// <predicate> [<condition>]", for the kinds that read as that sentence.
    fn clause_reading(&self) -> Option<StaticClauseReading> {
        None
    }

    /// The ability as a rule of whatever object has it ("can't block",
    /// "attacks each combat if able"), for the kinds whose display is such a
    /// rule with no subject of its own.
    fn recipient_rule(&self) -> Option<RecipientRule> {
        None
    }

    /// The ability as a sentence about the object that has it, named
    /// `recipient` in the given number: its [`Self::recipient_rule`] after
    /// that name, or a sentence of its own shape that names the recipient
    /// elsewhere ("Prevent all damage that would be dealt to enchanted
    /// creature").
    fn recipient_reading(&self, recipient: &str, singular: bool) -> Option<RecipientReading> {
        self.recipient_rule().map(|rule| RecipientReading {
            sentence: format!("{recipient} {}", rule.words(singular)),
            subject_led: true,
        })
    }

    /// How this ability pairs commanders (CR 702.124), if it does.
    fn commander_pairing(&self) -> Option<CommanderPairing> {
        None
    }

    /// A deck-construction copy limit (`Some(None)` = any number of copies).
    fn deck_copy_limit(&self) -> Option<Option<u32>> {
        None
    }

    /// Colors its owner circles while building the deck (Cryptic Spires).
    fn deck_color_choice_count(&self) -> Option<u32> {
        None
    }

    /// The actual circled colors form part of the copiable rules text.
    fn circled_colors(&self) -> Option<crate::color::ColorSet> {
        None
    }

    /// What this commander's deck-construction rule relaxes for its deck.
    fn commander_deck_allowance(&self) -> Option<ironsmith_core::CommanderDeckAllowance> {
        None
    }

    /// The toxic value of a Toxic N ability (CR 702.164b).
    fn toxic_amount(&self) -> Option<u32> {
        None
    }

    /// The implemented mechanic of a keyword-marker line.
    fn keyword_marker_mechanic(&self) -> Option<ironsmith_core::KeywordMarkerMechanic> {
        None
    }

    /// What a conspiracy's draft-time rule does to the draft.
    fn draft_rule(&self) -> Option<ironsmith_core::DraftRule> {
        None
    }

    /// The card family whose noted players this creature must attack.
    fn must_attack_draft_noted_card_name(&self) -> Option<String> {
        None
    }

    /// Retain the compiler's typed static-ability model for structural
    /// rendering passes. Hand-authored runtime abilities return `None`.
    fn is_source_only_graveyard_replacement(&self) -> bool {
        false
    }

    /// The quality named by a dungeon's "You can't enter this dungeon unless
    /// you 'venture into [quality]'" restriction (CR 701.49d).
    fn dungeon_entry_quality(&self) -> Option<&str> {
        None
    }

    /// Immutable supplied definition operand used by a replacement source.
    fn supplied_replacement_definition(&self) -> Option<crate::effect::Effect> {None}

    fn compiled_model(&self) -> Option<&CompiledStaticAbility> {
        None
    }

    fn reveal_action_offer(&self) -> Option<RevealActionOffer> {
        let ironsmith_core::StaticAbilityPayload::RevealActionOffer {
            label, source_zones, max_per_player_turn, arrival_zone, effects, display,
        } = &self.compiled_model()?.payload else { return None; };
        Some(RevealActionOffer { label: label.clone(), source_zones: source_zones.clone(),
            max_per_player_turn: *max_per_player_turn, arrival_zone: *arrival_zone,
            effects: effects.clone(), display: display.clone() })
    }


    /// Exact shared model of an immutable native ability's current fields.
    /// Unrepresented semantics remain an explicit codec boundary; neither id
    /// nor display text alone is sufficient to reconstruct a parameterized model.
    /// Return a rewritten definition, or None when this modeled definition
    /// contains no affected authored words. Native semantic owners override
    /// this method; absence of a model is an explicit unsupported domain.
    fn rewrite_text_words(&self, change: ironsmith_core::TextChange)
        -> Result<Option<StaticAbility>, crate::continuous::text_changes::TextChangeDomainError>
    {
        let model = self.canonical_model().ok_or(
            crate::continuous::text_changes::TextChangeDomainError::StaticAbility(self.id()))?;
        crate::continuous::text_changes::rewrite_static_model(&model, change)
    }

    fn canonical_model(&self) -> Option<CompiledStaticAbility> {
        self.compiled_model().cloned()
    }

    fn intrinsic_starting_counter_rule(&self) -> Option<ironsmith_core::IntrinsicStartingCounter> {
        None
    }

    /// Typed replacement payload retained by both hand-authored runtime
    /// abilities and compiler-model interpreters.
    fn exile_would_die_instead_spec(
        &self,
    ) -> Option<(
        &crate::target::ObjectFilter,
        Option<ironsmith_core::DamagedBySource>,
        Option<&crate::target::ObjectFilter>,
        &[(crate::object::CounterType, u32)],
        &[crate::effect::Effect],
    )> {
        None
    }

    /// Whether compiled Oracle text should use the card's authored name as
    /// this ability's subject instead of the generic "this permanent" form.
    fn prefers_card_name_subject(&self) -> bool {
        false
    }

    /// Authored line preserved for renderers that need to recombine several
    /// typed static abilities emitted from one characteristic-setting clause.
    fn authored_line_surface(&self) -> Option<String> {
        None
    }

    /// Number of adjacent static components lowered from this authored line.
    /// This provenance does not merge their independent runtime identities.
    fn source_line_static_group_member_count(&self) -> Option<usize> {
        match &self.compiled_model()?.payload {
            ironsmith_core::StaticAbilityPayload::SourceLineStaticGroup { member_count } => Some(*member_count),
            _ => None,
        }
    }

    /// Clone this ability while attaching a static condition, when the concrete
    /// ability kind supports native conditional evaluation.
    fn with_static_condition(&self, _condition: crate::ConditionExpr) -> Option<StaticAbility> {
        None
    }

    /// Presentation metadata for a static ability whose Oracle line used an
    /// ability-word label to express an otherwise ordinary runtime condition.
    fn labeled_static_condition(&self) -> Option<(String, StaticAbility, crate::ConditionExpr)> {
        None
    }

    /// Clone this ability into a boxed trait object.
    fn clone_box(&self) -> Box<dyn StaticAbilityKind> {
        StaticAbilityKindClone::clone_boxed(self)
    }

    /// Whether this ability may emit continuous effects. Returning false must
    /// guarantee that `generate_effects` is empty in every game state.
    /// Unclassified implementations conservatively retain effect generation.
    fn may_generate_continuous_effects(&self) -> bool {
        true
    }

    /// Whether every effect this ability may emit only modifies power and
    /// toughness. Returning true must hold in every game state.
    fn only_modifies_power_and_toughness(&self) -> bool {
        false
    }

    /// Validate mana-derived signed values before infallible effect emission.
    /// True requests a final checked P/T pass over the complete effect set.
    fn validate_mana_scalar_ranges(&self, _game: &GameState, _source: ObjectId, _controller: PlayerId)
        -> Result<bool, crate::static_ability_processor::StaticEffectDiscoveryError> { Ok(false) }

    /// Generate continuous effects for this ability.
    ///
    /// Called by the static ability processor to create effects that go through
    /// the layer system. Most abilities return empty (the default).
    ///
    /// Override for static abilities that emit continuous effects.
    fn generate_effects(
        &self,
        _source: ObjectId,
        _controller: PlayerId,
        _game: &GameState,
    ) -> Vec<ContinuousEffect> {
        vec![]
    }

    /// Apply game restrictions for this ability.
    ///
    /// Called when a permanent with this ability is on the battlefield.
    /// Modifies the game's restriction trackers.
    ///
    /// Override for: PlayersCantGainLife, CantAttack, Hexproof, etc.
    fn apply_restrictions(&self, _game: &mut GameState, _source: ObjectId, _controller: PlayerId) {
        // Default: no restrictions
    }

    /// Generate a replacement effect for this ability.
    ///
    /// Returns None if this ability doesn't create a replacement effect.
    /// Override for: EntersTapped, ShuffleIntoLibraryFromGraveyard, etc.
    fn generate_replacement_effect(
        &self,
        _source: ObjectId,
        _controller: PlayerId,
    ) -> Option<crate::replacement::ReplacementEffect> {
        None
    }

    /// Check if this ability is currently active.
    ///
    /// Most abilities are always active. Override for conditional abilities
    /// like Metalcraft or Devotion-based effects.
    fn is_active(&self, _game: &GameState, _source: ObjectId) -> bool {
        true
    }

    /// Whether `is_active` answers the same for every game state. A kind
    /// that overrides `is_active` must override this too (a source-scan
    /// test pairs them); indexes skip re-checking the activity of an
    /// unchanged object only while every one of its statics says yes.
    fn activity_is_constant(&self) -> bool {
        true
    }

    fn skips_upkeep_for_player(
        &self,
        _game: &GameState,
        _source: ObjectId,
        _controller: PlayerId,
        _player: PlayerId,
    ) -> bool {
        false
    }

    fn skips_draw_step_for_player(
        &self,
        _game: &GameState,
        _source: ObjectId,
        _controller: PlayerId,
        _player: PlayerId,
    ) -> bool {
        false
    }

    fn skips_untap_step_for_player(
        &self,
        _game: &GameState,
        _source: ObjectId,
        _controller: PlayerId,
        _player: PlayerId,
    ) -> bool {
        false
    }

    fn skips_extra_turn_for_player(
        &self,
        _game: &GameState,
        _source: ObjectId,
        _controller: PlayerId,
        _player: PlayerId,
    ) -> bool {
        false
    }

    // ========================================================================
    // Query methods for specific ability checks
    // These allow checking ability properties without pattern matching.
    // ========================================================================

    /// Returns true if this is a keyword ability (Flying, Trample, etc.)
    fn is_keyword(&self) -> bool {
        false
    }

    /// Returns true if this ability grants evasion (Flying, Shadow, etc.)
    fn grants_evasion(&self) -> bool {
        false
    }

    /// Returns the threshold for "can't be blocked by creatures with power N or less".
    fn cant_be_blocked_by_power_or_less(&self) -> Option<i32> {
        None
    }

    /// Returns the threshold for "can't be blocked by creatures with power N or greater".
    fn cant_be_blocked_by_power_or_greater(&self) -> Option<i32> {
        None
    }

    /// Returns true if this ability prevents blocking (Unblockable, etc.)
    fn is_unblockable(&self) -> bool {
        false
    }

    /// Defender-specific attack legality hook for "can't attack unless ...".
    ///
    /// Return:
    /// - `Some(true)` if this ability allows attacking this defending player
    /// - `Some(false)` if this ability forbids attacking this defending player
    /// - `None` if this ability does not impose defender-specific attack legality
    fn can_attack_specific_defender(
        &self,
        _game: &GameState,
        _source: ObjectId,
        _controller: PlayerId,
        _defending_player: PlayerId,
    ) -> Option<bool> {
        None
    }

    /// Player this creature is required to attack if that player is a legal attack target.
    fn required_attack_player(
        &self,
        _game: &GameState,
        _source: ObjectId,
        _controller: PlayerId,
    ) -> Option<PlayerId> {
        None
    }

    /// A continuously evaluated goad designation from this source.
    fn goads_matching(&self) -> Option<&crate::target::ObjectFilter> {
        None
    }

    /// "If <trigger> attacks, <required> attack if able" (CR 508.1d): the
    /// (trigger, required) filters, read from this source's perspective.
    fn conditional_attack_requirement(
        &self,
    ) -> Option<(&crate::target::ObjectFilter, &crate::target::ObjectFilter)> {
        None
    }

    /// Player currently goading this creature through a static ability.
    fn goaded_by_player(
        &self,
        _game: &GameState,
        _source: ObjectId,
        _controller: PlayerId,
    ) -> Option<PlayerId> {
        None
    }

    /// Attacking-group legality hook for "can't attack unless ... also attacks" style clauses.
    ///
    /// Return:
    /// - `Some(true)` if this source can attack with the provided attacker set
    /// - `Some(false)` if this source cannot attack with the provided attacker set
    /// - `None` if this ability does not depend on the full attacker set
    fn can_attack_with_attacking_group(
        &self,
        _game: &GameState,
        _source: ObjectId,
        _controller: PlayerId,
        _attacking_creatures: &[ObjectId],
    ) -> Option<bool> {
        None
    }

    /// Blocking-group legality hook for "can't block unless ... also blocks"
    /// style clauses, judged against the defending player's whole blocker
    /// declaration. `None` when the ability does not depend on it.
    fn can_block_with_blocking_group(
        &self,
        _game: &GameState,
        _source: ObjectId,
        _blocking_creatures: &[ObjectId],
    ) -> Option<bool> {
        None
    }

    /// Attack-cost payability hook for "can't attack unless you pay/sacrifice/return ..." clauses.
    ///
    /// Return:
    /// - `Some(true)` if this source can currently pay this attack cost
    /// - `Some(false)` if this source cannot currently pay this attack cost
    /// - `None` if this ability does not impose an explicit attack cost
    fn can_pay_attack_cost(
        &self,
        _game: &GameState,
        _source: ObjectId,
        _controller: PlayerId,
    ) -> Option<bool> {
        None
    }

    /// Generic mana contribution required to attack from this ability.
    ///
    /// Return `Some(n)` for explicit attack costs like "pay {1} for each ...";
    /// return `None` when this ability does not add an attacker-paid mana component.
    fn generic_attack_mana_cost_for_source(
        &self,
        _game: &GameState,
        _source: ObjectId,
        _controller: PlayerId,
    ) -> Option<u32> {
        None
    }

    /// Pays any non-mana attack cost imposed by this ability for the source.
    ///
    /// This is called only during attack declaration after legality checks pass.
    /// Return:
    /// - `Some(Ok(()))` when this ability imposes and successfully pays a non-mana attack cost
    /// - `Some(Err(msg))` when paying that cost fails
    /// - `None` when this ability has no non-mana attack payment
    fn pay_non_mana_attack_cost(
        &self,
        _game: &mut GameState,
        _source: ObjectId,
        _controller: PlayerId,
    ) -> Option<Result<(), String>> {
        None
    }

    /// Return the complete cost this ability imposes on one proposed
    /// blocker-attacker edge. Callers clone this value while declarations are
    /// prepared so later continuous changes cannot alter the locked cost.
    fn block_cost_for_declaration(
        &self,
        _game: &GameState,
        _ability_source: ObjectId,
        _ability_controller: PlayerId,
        _blocker: ObjectId,
        _attacker: ObjectId,
    ) -> Option<crate::cost::TotalCost> {
        None
    }

    /// Typed block-cost data for structural renderers and other read-only
    /// consumers that must not infer semantics from the display label.
    fn attack_cost_for_declaration(
        &self,
        _game: &GameState,
        _source: ObjectId,
        _controller: PlayerId,
        _attacker: ObjectId,
        _target: AttackTaxTargetKind,
    ) -> Option<crate::cost::TotalCost> {
        None
    }

    /// CR 508.1d/h: a cost `attacker`'s controller must pay for it to
    /// attack at all (whatever it attacks), imposed by this ability of
    /// `source` ("this creature can't attack ... unless you pay ...").
    fn self_attack_cost_for_declaration(
        &self,
        _game: &GameState,
        _source: ObjectId,
        _controller: PlayerId,
        _attacker: ObjectId,
    ) -> Option<crate::cost::TotalCost> {
        None
    }

    fn attack_cost_model(&self) -> Option<&AttackCost> {
        None
    }

    fn block_cost_model(&self) -> Option<&BlockCost> {
        None
    }

    /// Capture resolution-context values embedded in a granted static
    /// ability before it becomes part of a continuous effect. Most static
    /// abilities contain no such values and can be reused unchanged.
    fn materialize_resolution_values(
        &self,
        _game: &GameState,
        _ctx: &mut crate::effects::ExecutionContext<'_>,
    ) -> Result<Option<StaticAbility>, crate::effects::ExecutionError> {
        Ok(None)
    }

    /// Optional attack-cost prompt for abilities like Exert and Enlist.
    fn optional_attack_cost_prompt(
        &self,
        _game: &GameState,
        _source: ObjectId,
        _controller: PlayerId,
        _attacking_creatures: &[ObjectId],
    ) -> Option<crate::decisions::context::DecisionContext> {
        None
    }

    /// Offers and, when selected, pays an optional non-mana attack cost.
    fn pay_optional_attack_cost(
        &self,
        _game: &mut GameState,
        _source: ObjectId,
        _controller: PlayerId,
        _attacking_creatures: &[ObjectId],
        _trigger_queue: &mut crate::triggers::TriggerQueue,
        _decision_maker: &mut dyn crate::decision::DecisionMaker,
    ) -> Option<Result<(), String>> {
        None
    }

    /// Returns the generic mana tax per attacking creature required to attack this ability's
    /// controller directly.
    fn generic_attack_tax_per_attacker_against_you(
        &self,
        _game: &GameState,
        _source: ObjectId,
        _controller: PlayerId,
    ) -> Option<u32> {
        None
    }

    /// Whether this attack tax applies to the proposed combat-object kind.
    /// The historical/common wording names only "you"; abilities that also
    /// name planeswalkers opt into that additional kind explicitly.
    fn generic_attack_tax_applies_to(&self, target: AttackTaxTargetKind) -> bool {
        matches!(target, AttackTaxTargetKind::Player)
    }

    /// Returns landwalk behavior for unblockable checks.
    fn landwalk_kind(&self) -> Option<crate::static_abilities::LandwalkKind> {
        None
    }

    /// Returns required card type for "can't be blocked as long as defending player controls ...".
    fn required_defending_player_card_type_for_unblockable(
        &self,
    ) -> Option<crate::types::CardType> {
        None
    }

    /// Returns required card-type conjunction for
    /// "can't be blocked as long as defending player controls ...".
    fn required_defending_player_card_types_for_unblockable(
        &self,
    ) -> Option<Vec<crate::types::CardType>> {
        None
    }

    /// Returns the maximum number of blockers this creature can be blocked by.
    fn maximum_blockers(&self) -> Option<usize> {
        None
    }

    /// Returns the counter kind and maximum allowed by a "can't have more
    /// than N ... counters" ability (CR 704.5r).
    fn counter_limit(&self) -> Option<(crate::object::CounterType, u32)> {
        None
    }

    /// Returns the minimum number of blockers required to block this creature.
    fn minimum_blockers(&self) -> Option<usize> {
        None
    }

    /// Returns how many additional attackers this creature can block.
    ///
    /// Used for abilities like "This creature can block an additional creature each combat."
    fn additional_blockable_attackers(&self) -> Option<usize> {
        None
    }

    /// Capacity read for the actual blocking creature, including live counted
    /// allowances such as Equipment attached to that creature.
    fn additional_blockable_attackers_for_source(&self, _game: &GameState, _source: ObjectId) -> Option<usize> {
        self.additional_blockable_attackers()
    }

    /// Returns the attacker subtype this creature can block as though it had reach.
    fn can_block_as_though_reach_subtype(&self) -> Option<crate::types::Subtype> {
        None
    }

    /// Whether this creature may ignore shadow on the attacking creature.
    fn blocks_as_though_no_shadow(&self) -> bool {
        false
    }

    /// Returns the maximum number of creatures that can attack in a combat.
    fn max_creatures_can_attack_each_combat(&self) -> Option<usize> {
        None
    }

    /// Returns the maximum number of creatures that can attack this ability's controller each combat.
    fn max_creatures_can_attack_you_each_combat(&self) -> Option<usize> {
        None
    }

    /// Returns the maximum number of creatures that can attack this ability's
    /// source (a planeswalker) each combat.
    fn max_creatures_can_attack_this_each_combat(&self) -> Option<usize> {
        None
    }

    /// Returns the maximum number of creatures that can block in a combat.
    fn max_creatures_can_block_each_combat(&self) -> Option<usize> {
        None
    }

    /// Returns true if this is a first/double strike ability.
    fn has_first_strike(&self) -> bool {
        false
    }

    /// Returns true if this is a double strike ability.
    fn has_double_strike(&self) -> bool {
        false
    }

    /// Returns true if this grants deathtouch.
    fn has_deathtouch(&self) -> bool {
        false
    }

    /// Returns true if this grants lifelink.
    fn has_lifelink(&self) -> bool {
        false
    }

    /// Returns true if this grants trample.
    fn has_trample(&self) -> bool {
        false
    }

    /// Returns true if this grants vigilance.
    fn has_vigilance(&self) -> bool {
        false
    }

    /// Returns true if this grants haste.
    fn has_haste(&self) -> bool {
        false
    }

    /// Returns true if this grants flash.
    fn has_flash(&self) -> bool {
        false
    }

    /// Returns the condition governing a conditional flash permission.
    fn conditional_flash_condition(&self) -> Option<&ironsmith_core::Condition> {
        None
    }

    /// Returns true if this grants reach.
    fn has_reach(&self) -> bool {
        false
    }

    /// Returns true if this grants defender.
    fn has_defender(&self) -> bool {
        false
    }

    /// Returns info for "as this enters, choose a color" abilities.
    fn color_choice_as_enters(&self) -> Option<ChooseColorAsEntersSpec> {
        None
    }

    /// Returns info for "as this becomes attached, choose a color" abilities.
    fn color_choice_as_becomes_attached(&self) -> Option<ChooseColorAsBecomesAttachedSpec> {
        None
    }

    /// "As this becomes attached to a creature, choose a creature card name
    /// and a creature type" (Psychic Paper).
    fn creature_card_name_and_type_choice_as_becomes_attached(&self) -> bool {
        false
    }

    /// "As this becomes attached to a creature, choose an exiled creature
    /// card used to craft this" (Dinosaur Headdress).
    fn craft_material_choice_as_becomes_attached(&self) -> bool {
        false
    }

    /// Returns info for "as this enters, choose a player" abilities.
    fn player_choice_as_enters(&self) -> Option<ChoosePlayerAsEntersSpec> {
        None
    }

    /// Returns info for "as this enters, note your life total" abilities.
    fn life_total_note_as_enters(&self) -> Option<NoteLifeTotalAsEntersSpec> {
        None
    }

    /// Returns info for "as this enters, reveal cards from your hand" abilities.
    fn reveal_from_hand_as_enters(&self) -> Option<RevealFromHandAsEntersSpec> {
        None
    }

    /// Returns info for "as this enters, choose a card name" abilities.
    fn card_name_choice_as_enters(&self) -> Option<ChooseCardNameAsEntersSpec> {
        None
    }

    /// Returns info for "as this enters, choose a basic land type" abilities.
    fn basic_land_type_choice_as_enters(&self) -> Option<ChooseBasicLandTypeAsEntersSpec> {
        None
    }

    /// How many basic land types the as-enters choice records, in order
    /// ("choose two basic land types", Illusionary Terrain).
    fn basic_land_type_choice_count_as_enters(&self) -> u32 {
        u32::from(self.basic_land_type_choice_as_enters().is_some())
    }

    /// Returns info for "as this enters, choose a land type" abilities.
    fn land_type_choice_as_enters(&self) -> Option<ChooseLandTypeAsEntersSpec> {
        None
    }

    /// Returns info for "as this enters, choose a creature type" abilities.
    fn creature_type_choice_as_enters(&self) -> Option<ChooseCreatureTypeAsEntersSpec> {
        None
    }

    /// Returns info for "as this enters, choose <A> or <B>" abilities.
    fn named_option_choice_as_enters(&self) -> Option<ChooseNamedOptionAsEntersSpec> {
        None
    }

    /// Returns info for "as this enters or is turned face up, choose a P/T" abilities.
    fn power_toughness_choice_as_enters_or_turns_face_up(
        &self,
    ) -> Option<ChoosePowerToughnessAsEntersOrTurnsFaceUpSpec> {
        None
    }

    /// Returns info for "you may have this enter as a copy ..." abilities.
    fn enter_as_copy_as_enters(&self) -> Option<&EnterAsCopyAsEntersSpec> {
        None
    }

    /// Returns an inline granted ability when this static ability wraps one.
    fn granted_inline_ability(&self) -> Option<&crate::ability::Ability> {
        None
    }

    /// Returns the condition governing an inline granted ability, when the
    /// runtime-native static ability carries one directly.
    fn granted_inline_condition(&self) -> Option<&crate::ConditionExpr> {
        None
    }

    /// Whether `is_active` evaluates a condition this ability carries itself
    /// ("as long as ..." stored on the ability rather than on its model).
    fn has_own_activity_condition(&self) -> bool {
        false
    }

    /// Returns object abilities carried by a source-filtered grant. This is
    /// used by schemas such as level tiers that can store only static ability
    /// carriers even when the granted keyword is triggered or activated.
    fn source_granted_inline_abilities(&self) -> Vec<&crate::ability::Ability> {
        Vec::new()
    }

    /// Returns the typed rule restriction, its source display, and any runtime
    /// condition when this is a generic rule-restriction ability.
    fn rule_restriction_parts(
        &self,
    ) -> Option<(
        &crate::effect::Restriction,
        &str,
        Option<&crate::ConditionExpr>,
    )> {
        None
    }

    /// Returns true if this grants indestructible.
    fn has_indestructible(&self) -> bool {
        false
    }

    /// Returns true if this grants hexproof.
    fn has_hexproof(&self) -> bool {
        false
    }

    /// Get hexproof-from filter if this is a hexproof-from ability.
    fn hexproof_from_filter(&self) -> Option<&crate::target::ObjectFilter> {
        None
    }

    /// Candidate filter for a controller-scoped legend-rule exemption.
    fn legend_rule_exemption_filter(&self) -> Option<&crate::target::ObjectFilter> {
        None
    }

    /// Get the shared quality for a "bands with other" ability.
    fn bands_with_other_filter(&self) -> Option<&crate::target::ObjectFilter> {
        None
    }

    /// Returns true if this grants shroud.
    fn has_shroud(&self) -> bool {
        false
    }

    /// Returns true if this is menace.
    fn has_menace(&self) -> bool {
        false
    }

    /// Returns true if this is flying.
    fn has_flying(&self) -> bool {
        false
    }

    /// Returns true if this grants protection from something.
    fn has_protection(&self) -> bool {
        false
    }

    /// Get protection details if this is a protection ability.
    fn protection_from(&self) -> Option<&crate::ability::ProtectionFrom> {
        None
    }

    /// Get ward cost if this is a ward ability.
    fn ward_cost(&self) -> Option<&crate::cost::TotalCost> {
        None
    }

    /// Get turn-face-up cost if this is a morph/megamorph ability.
    fn turn_face_up_cost(&self) -> Option<&crate::cost::TotalCost> {
        None
    }

    fn defined_face_down_ward(&self) -> Option<bool> { None }

    fn turn_face_up_adds_counter(&self) -> bool { self.is_megamorph() }

    /// Returns true if this is a megamorph ability.
    fn is_megamorph(&self) -> bool {
        false
    }

    /// Returns true if this is a disguise ability.
    fn is_disguise(&self) -> bool {
        false
    }

    /// Returns true if this is an anthem effect.
    fn is_anthem(&self) -> bool {
        false
    }

    /// Returns structured anthem data when this ability is backed by the core anthem model.
    fn anthem_payload(&self) -> Option<&ironsmith_core::Anthem> {
        None
    }

    /// Return the object filter directly affected by a structural continuous
    /// ability. This keeps hand-authored runtime abilities available to the
    /// same compiled-text bundle recognizers as compiler-backed models.
    fn structural_effect_filter(&self) -> Option<&crate::target::ObjectFilter> {
        None
    }

    /// Printed color contribution, honoring an explicit color-identity exception.
    fn color_identity_contribution(&self) -> Option<crate::color::ColorSet> {
        self.characteristic_defining_colors()
    }

    fn is_characteristic_defining_subtype_family(&self) -> bool { false }

    /// The unconditional colors this ability defines for its source (CR 604.3).
    fn characteristic_defining_colors(&self) -> Option<crate::color::ColorSet> {
        None
    }

    /// Unconditional source subtype definitions; rules-text origin is checked
    /// by the static-effect processor before granting CDA layer precedence.
    fn characteristic_defining_subtypes(&self) -> Option<&[crate::types::Subtype]> {
        None
    }

    /// Returns true if this grants abilities to other permanents.
    fn grants_abilities(&self) -> bool {
        false
    }

    /// Returns true if this modifies casting costs.
    fn modifies_costs(&self) -> bool {
        false
    }

    /// The mana symbol this ability lets its controller pay with life, and
    /// the life each one costs (K'rrik, Son of Yawgmoth).
    fn mana_life_payment(&self) -> Option<(crate::mana::ManaSymbol, u8)> {
        None
    }

    /// Returns the minimum total mana value a spell must cost to cast.
    fn minimum_total_spell_mana(&self) -> Option<u32> {
        None
    }

    /// "Buyback costs cost {N} less": the generic mana a paid buyback cost
    /// is reduced by (CR 702.27).
    /// Generic reduction and timing permission for the Foretell special action.
    fn foretell_special_action_modifier(&self) -> Option<(u32, bool)> { None }
    /// The modifier applies only to its controller's first foretell each turn.
    fn foretell_special_action_first_each_turn(&self) -> bool { false }
    /// Generic reduction for the Plot special action (CR 702.170a).
    fn plot_special_action_reduction(&self) -> Option<u32> { None }

    fn buyback_cost_reduction_amount(&self) -> Option<u32> {
        None
    }

    /// Returns true if this ability stops a player from paying life to cast spells
    /// or activate abilities.
    fn forbids_paying_life_for_cast_or_activate(&self) -> bool {
        false
    }

    /// Returns true if this ability stops a player from sacrificing nonland permanents
    /// to cast spells or activate abilities.
    fn forbids_sacrificing_nonland_for_cast_or_activate(&self) -> bool {
        false
    }

    /// Returns true if this is affinity for artifacts.
    fn has_affinity(&self) -> bool {
        false
    }

    /// Returns true if this is delve.
    fn has_delve(&self) -> bool {
        false
    }

    /// Returns true if this is convoke.
    fn has_convoke(&self) -> bool {
        false
    }

    /// Returns true if this is improvise.
    fn has_improvise(&self) -> bool {
        false
    }

    /// Get cost reduction details if this modifies the cost of *this spell* while casting.
    fn this_spell_cost_reduction(&self) -> Option<&ThisSpellCostReduction> {
        None
    }

    /// Get mana-symbol cost reduction details if this modifies this spell's cost while casting.
    fn this_spell_cost_reduction_mana_cost(&self) -> Option<&ThisSpellCostReductionManaCost> {
        None
    }

    /// Get cost reduction details if this is a cost reduction ability.
    fn cost_reduction(&self) -> Option<&CostReduction> {
        None
    }

    /// Get activated-ability cost reduction details.
    fn activated_ability_cost_reduction(&self) -> Option<&ActivatedAbilityCostReduction> {
        None
    }

    /// Get activated-ability cost increase details.
    fn activated_ability_cost_increase(&self) -> Option<&ActivatedAbilityCostIncrease> {
        None
    }

    /// Get cost increase details if this is a cost increase ability.
    fn cost_increase(&self) -> Option<&CostIncrease> {
        None
    }

    /// Life surcharge on matching spells ("cost an additional 3 life to cast").
    fn cost_increase_life(&self) -> Option<&CostIncreaseLife> {
        None
    }

    /// "You may activate abilities of <objects> as though those creatures had haste."
    fn activate_abilities_as_though_haste(&self) -> Option<&ActivateAbilitiesAsThoughHaste> {
        None
    }

    /// Get cost reduction details if this reduces specific mana symbols (e.g., "{B} less").
    fn cost_reduction_mana_cost(&self) -> Option<&CostReductionManaCost> {
        None
    }

    /// Get cost increase details if this adds specific mana symbols (e.g., "{B} more").
    fn cost_increase_mana_cost(&self) -> Option<&CostIncreaseManaCost> {
        None
    }

    /// Get additional cost per target beyond the first, if any.
    fn cost_increase_per_additional_target(&self) -> Option<u32> {
        None
    }

    /// Get mana-symbol additional cost per target beyond the first, if any.
    fn cost_increase_mana_cost_per_additional_target(&self) -> Option<&crate::mana::ManaCost> {
        None
    }

    /// Get the mandatory life cost paid once for each announced target.
    fn additional_life_cost_per_target(&self) -> Option<u32> {
        None
    }

    /// Returns true if this affects the untap step.
    fn affects_untap(&self) -> bool {
        false
    }

    /// Returns a filter of permanents that untap during each other player's untap step.
    fn untap_during_each_other_players_untap_step_filter(
        &self,
    ) -> Option<&crate::target::ObjectFilter> {
        None
    }

    /// Whether that untap applies only during opponents' untap steps.
    fn untap_during_other_players_untap_step_opponents_only(&self) -> bool {
        false
    }

    /// "Players can't untap more than N <filter> during their untap steps":
    /// the affected players (relative to the source controller), the limited
    /// permanents, and the maximum that may untap.
    fn untap_step_limit(
        &self,
    ) -> Option<(
        &crate::target::PlayerFilter,
        &crate::target::ObjectFilter,
        u32,
    )> {
        None
    }

    /// "can untap only permanents of the chosen type this step" (Storage
    /// Matrix): the affected players and the card types offered.
    fn untap_step_chosen_card_types(
        &self,
    ) -> Option<(&crate::target::PlayerFilter, &[crate::types::CardType])> {
        None
    }

    /// "If an opponent would search a library, that player searches the top N
    /// cards of that library instead": the affected searchers (relative to the
    /// source controller) and N.
    fn search_top_card_limit(&self) -> Option<(&crate::target::PlayerFilter, u32)> {
        None
    }

    /// Returns true if this causes entering tapped.
    fn enters_tapped(&self) -> bool {
        false
    }

    /// Returns the number of mandatory additional votes this ability grants while voting.
    fn additional_votes_while_voting(&self) -> u32 {
        0
    }

    /// Returns the number of optional additional votes this ability grants while voting.
    fn optional_additional_votes_while_voting(&self) -> u32 {
        0
    }

    /// Additional times each opponent of this ability's controller faces a
    /// villainous choice (The Valeyard).
    fn additional_villainous_choices_for_opponents(&self) -> u32 {
        0
    }

    /// Returns true if this is changeling (all creature types).
    fn is_changeling(&self) -> bool {
        false
    }

    /// Returns true if this is Devoid.
    fn is_devoid(&self) -> bool {
        false
    }

    /// Returns true if this ability can't be countered.
    fn cant_be_countered(&self) -> bool {
        false
    }

    /// Get level abilities if this is a level-up ability.
    fn level_abilities(&self) -> Option<&[crate::ability::LevelAbility]> {
        None
    }

    /// Get equipment grant abilities if this is an equipment grant.
    fn equipment_grant(&self) -> Option<&[Box<dyn StaticAbilityKind>]> {
        None
    }

    /// Get equipment grant abilities as StaticAbility slice (for convenience).
    fn equipment_grant_abilities(&self) -> Option<&[StaticAbility]> {
        None
    }

    /// Get the grant specification if this ability grants something to cards.
    ///
    /// This is the unified way to check if a static ability grants abilities
    /// or alternative casting methods to cards in non-battlefield zones.
    fn grant_spec(&self) -> Option<crate::grant::GrantSpec> {
        None
    }

    /// Return a conditional spell-keyword descriptor, if this ability provides one.
    fn conditional_spell_keyword_spec(&self) -> Option<ConditionalSpellKeywordSpec> {
        None
    }

    /// Return the CR 702.47 splice descriptor, if this is a splice ability.
    fn splice_spec(&self) -> Option<&SpliceSpec<crate::costs::Cost>> {
        None
    }

    /// Return the CR 702.120 escalate descriptor, if this is an escalate ability.
    fn escalate_spec(&self) -> Option<&EscalateSpec<crate::costs::Cost>> {
        None
    }

    /// Return a trigger-duplication descriptor, if this ability causes matching triggers
    /// to trigger additional times.
    fn trigger_duplication_spec(&self) -> Option<TriggerDuplicationSpec> {
        None
    }

    /// Return a trigger-suppression descriptor, if this ability prevents matching
    /// triggers from triggering.
    fn trigger_suppression_spec(&self) -> Option<TriggerSuppressionSpec> {
        None
    }

    /// Return a "Cast this spell only ..." restriction descriptor, if any.
    fn this_spell_cast_restriction_kind(&self) -> Option<ThisSpellCastRestrictionKind> {
        None
    }

    /// Return the maximum legal value for X while casting this spell, if any.
    fn this_spell_x_maximum_value(&self) -> Option<crate::effect::Value> {
        None
    }

    /// The exact authored definition of X, including a choice of opponent.
    fn this_spell_x_definition_value(&self) -> Option<crate::effect::Value> {
        None
    }

    /// Return the minimum legal value for X while casting this spell, if any.
    fn this_spell_x_minimum_value(&self) -> Option<crate::effect::Value> {
        None
    }

    /// Return a pregame-action descriptor, if this ability creates one.
    fn pregame_action_kind(&self) -> Option<PregameActionKind> {
        None
    }

    /// Return the typed consequence program for a pregame action, if any.
    fn pregame_action_effects(&self) -> Option<&[crate::effect::Effect]> {
        None
    }

    /// Return the CR 702.139 starting-deck predicate, if this is companion.
    fn companion_deck_condition(&self) -> Option<&CompanionDeckCondition> {
        None
    }

    /// Return a draw-reveal descriptor, if this ability reveals one of the cards you draw.
    fn reveal_drawn_card_spec(&self) -> Option<RevealDrawnCardSpec> {
        None
    }

    /// Return a graveyard count-as descriptor for effects from named spells.
    fn count_as_card_named_for_spell_effect_spec(
        &self,
    ) -> Option<CountAsCardNamedForSpellEffectSpec> {
        None
    }

    /// Return a die-roll result adjustment descriptor, if any.
    fn die_roll_result_adjustment_spec(&self) -> Option<DieRollResultAdjustmentSpec> {
        None
    }
}

/// Spec for "as this enters, choose a color" abilities.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ChooseColorAsEntersSpec {
    pub excluded: Option<crate::color::Color>,
    /// Number of different colors chosen ("choose two colors").
    pub count: u32,
}

/// Spec for "as this becomes attached, choose a color" abilities.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ChooseColorAsBecomesAttachedSpec;

/// Spec for "as this enters, choose a player" abilities.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct ChoosePlayerAsEntersSpec {
    pub filter: crate::target::PlayerFilter,
    /// Number of different players chosen ("choose two players").
    pub count: u32,
}

/// Spec for "as this enters, note your life total" abilities.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct NoteLifeTotalAsEntersSpec;

/// Spec for "as this enters, you may reveal cards from your hand" abilities.
#[derive(Debug, Clone, PartialEq)]
pub struct RevealFromHandAsEntersSpec {
    pub filter: crate::target::ObjectFilter,
    pub count: crate::ChoiceCount,
    pub optional: bool,
}

/// Spec for "as this enters, choose a card name" abilities.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ChooseCardNameAsEntersSpec {
    pub reveal_opponents_hands: bool,
    pub require_nonland_from_revealed_opponents: bool,
    /// An opponent also names a card ("you and an opponent each choose").
    pub opponent_also_chooses: bool,
    /// Basic land card names can't be chosen.
    pub exclude_basic_land_names: bool,
}

/// Spec for "as this enters, choose a basic land type" abilities.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ChooseBasicLandTypeAsEntersSpec;

/// Spec for "as this enters, choose a land type" abilities.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ChooseLandTypeAsEntersSpec;

/// Spec for "as this enters, choose a creature type" abilities.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ChooseCreatureTypeAsEntersSpec;

/// Spec for "as this enters, choose <A> or <B>" abilities.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChooseNamedOptionAsEntersSpec {
    pub options: Vec<String>,
    /// The option is picked uniformly at random, not by the controller.
    pub at_random: bool,
    /// "each player chooses <A> or <B>": every player chooses, in APNAP
    /// order, and each player's option is recorded on the permanent
    /// ([`crate::game_state::GameState::player_named_option_choices`]).
    pub each_player: bool,
}

/// One option for "as this enters or is turned face up, choose characteristics" abilities.
#[derive(Debug, Clone, PartialEq)]
pub struct PowerToughnessChoiceOption {
    pub power: i32,
    pub toughness: i32,
    pub card_types: Option<Vec<crate::types::CardType>>,
    pub added_subtypes: Vec<crate::types::Subtype>,
    pub abilities: Vec<StaticAbility>,
}

impl PowerToughnessChoiceOption {
    pub fn new(power: i32, toughness: i32) -> Self {
        Self {
            power,
            toughness,
            card_types: None,
            added_subtypes: Vec::new(),
            abilities: Vec::new(),
        }
    }

    pub fn with_abilities(power: i32, toughness: i32, abilities: Vec<StaticAbility>) -> Self {
        Self {
            power,
            toughness,
            card_types: None,
            added_subtypes: Vec::new(),
            abilities,
        }
    }
}

/// Spec for "as this enters or is turned face up, choose characteristics" abilities.
#[derive(Debug, Clone, PartialEq)]
pub struct ChoosePowerToughnessAsEntersOrTurnsFaceUpSpec {
    pub options: Vec<PowerToughnessChoiceOption>,
    /// The option is picked at random (a coin flip) rather than chosen.
    pub at_random: bool,
}

/// Spec for "you may have this enter as a copy ..." abilities.
#[derive(Debug, Clone, PartialEq)]
pub struct EnterAsCopyAsEntersSpec {
    pub filter: crate::target::ObjectFilter,
    pub affected_filter: Option<crate::target::ObjectFilter>,
    pub may: bool,
    pub enters_tapped_if_chosen: bool,
    pub copy_duration: Option<crate::effect::Until>,
    pub linked_exile_pair: Option<EnterAsCopyLinkedExilePairSpec>,
    pub copy_source_self: bool,
    pub copy_source_enchanted: bool,
    pub name_override: Option<String>,
    pub added_colors: crate::color::ColorSet,
    pub added_card_types: Vec<crate::types::CardType>,
    /// The copy's card types are exactly `added_card_types` (Imposter Mech).
    pub removes_other_card_types: bool,
    pub added_supertypes: Vec<crate::types::Supertype>,
    pub removed_supertypes: Vec<crate::types::Supertype>,
    pub added_subtypes: Vec<crate::types::Subtype>,
    pub added_abilities: Vec<crate::ability::Ability>,
    pub set_base_power_toughness: Option<(i32, i32)>,
    /// Add the extra abilities only when the chosen copy source matches this filter.
    pub additional_counters: Vec<(ironsmith_core::CounterType, u32)>,
    pub additional_x_counters: Vec<ironsmith_core::CounterType>,
    pub keep_other_source_abilities: bool,
    pub additional_counters_source_filter: Option<crate::target::ObjectFilter>,
    pub added_abilities_source_filter: Option<crate::target::ObjectFilter>,
    pub set_base_power_toughness_from_self: bool,
    /// Counters placed only when the chosen copy source matches the entry's filter.
    pub conditional_additional_counters: Vec<ironsmith_core::ConditionalAdditionalCounters>,
    /// What else happens once a copy was chosen.
    pub copy_followups: Vec<ironsmith_core::EnterAsCopyFollowup>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EnterAsCopyLinkedExilePairSpec {
    pub counter_type: crate::object::CounterType,
}

/// Spec for static abilities that duplicate matching triggered abilities.
#[derive(Debug, Clone, PartialEq)]
pub struct TriggerDuplicationSpec {
    pub source_filter: Option<crate::target::ObjectFilter>,
    pub event_matcher: Option<crate::triggers::Trigger>,
    pub source_matcher: TriggerDuplicationSourceMatcher,
    pub copies: usize,
}

/// Additional source matching for trigger duplication rules that do not refer to
/// ordinary object abilities.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TriggerDuplicationSourceMatcher {
    #[default]
    ObjectAbility,
    DungeonRoomAbilityOwnedByStaticController,
}

/// Spec for static abilities that suppress matching triggered abilities.
#[derive(Debug, Clone, PartialEq)]
pub struct TriggerSuppressionSpec {
    pub source_filter: Option<crate::target::ObjectFilter>,
    pub event_matcher: Option<crate::triggers::Trigger>,
    /// Only the matching sources' ward triggers are suppressed; the
    /// ward-cost path (`targeting::ward`) reads it, the general trigger
    /// check does not apply it.
    pub ward_only: bool,
}

/// Spec for static abilities that reveal a card as part of a draw.
#[derive(Debug, Clone, PartialEq)]
pub struct RevealDrawnCardSpec {
    /// None means source controller; card_number=0 means every draw.
    pub player: Option<crate::target::PlayerFilter>,
    pub card_number: u32,
    pub optional: bool,
    pub your_turns_only: bool,
    pub linked_reveal_pair: Option<ironsmith_core::LinkedExilePair>,
}

/// Spec for "effects from spells named N count this as a card named M" abilities.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CountAsCardNamedForSpellEffectSpec {
    pub spell_name: String,
    pub counted_name: String,
}

/// Spec for abilities that can change a die-roll result as it is rolled.
#[derive(Debug, Clone, PartialEq)]
pub struct DieRollResultAdjustmentSpec {
    pub player: crate::target::PlayerFilter,
    pub life_cost: u32,
    pub mana_cost: Option<crate::mana::ManaCost>,
    pub amount: u32,
    pub reroll: bool,
    pub once_each_turn: bool,
    /// Paid by removing one counter of this kind from the source instead of life.
    pub source_counter_cost: Option<crate::object::CounterType>,
    /// Swap one result with the source's base power or base toughness.
    pub exchange_with_source_base_pt: bool,
    /// Only rolls of dice with this many sides qualify.
    pub sides: Option<u32>,
}

// Implement Clone for Box<dyn StaticAbilityKind>
impl Clone for Box<dyn StaticAbilityKind> {
    fn clone(&self) -> Self {
        self.clone_box()
    }
}

/// Stable identity for one constructed static-ability instance.
///
/// Cloning a static ability preserves this identity so replacement processing
/// can recognize it after game-state refreshes. Constructing another ability,
/// even with identical rules text, produces a distinct identity.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct StaticAbilityInstanceId(u64);

// Private hypotheses must never consume the committed occurrence namespace.
// The high bit is reserved, so accidental identity equality cannot join a
// hypothetical child to a committed occurrence. Nested previews share one
// sequence and separate top-level previews start with the same local sequence.
const PREVIEW_INSTANCE_BIT: u64 = 1 << 63;
std::thread_local! {
    static PREVIEW_INSTANCE_NEXT: std::cell::Cell<Option<u64>> = const { std::cell::Cell::new(None) };
    static PREVIEW_TEXT_CHANGES: std::cell::RefCell<std::collections::HashMap<
        (usize, ironsmith_core::TextChange),
        (StaticAbility, Result<StaticAbility, crate::continuous::text_changes::TextChangeDomainError>)
    >> = std::cell::RefCell::new(std::collections::HashMap::new());
    #[cfg(test)]
    static COMMITTED_ALLOCATIONS_ON_THREAD: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}

pub(crate) fn static_ability_preview_active() -> bool {
    PREVIEW_INSTANCE_NEXT.with(|next| next.get().is_some())
}

/// Boolean-only affordability boundary: no hypothetical ability, recipe or
/// payment plan is returned to a committing caller. Unwinding restores the
/// outer allocator; it never rewinds the process-global committed counter.
pub(crate) fn with_static_ability_preview(inspect: impl FnOnce() -> bool) -> bool {
    struct Restore(Option<u64>);
    impl Drop for Restore {
        fn drop(&mut self) {
            PREVIEW_TEXT_CHANGES.with(|cache| cache.borrow_mut().clear());
            PREVIEW_INSTANCE_NEXT.with(|next| next.set(self.0));
        }
    }
    let previous = PREVIEW_INSTANCE_NEXT.with(|next| next.get());
    if previous.is_some() { return inspect(); }
    PREVIEW_TEXT_CHANGES.with(|cache| cache.borrow_mut().clear());
    PREVIEW_INSTANCE_NEXT.with(|next| next.set(Some(0)));
    let _restore = Restore(previous);
    inspect()
}

#[cfg(test)]
pub(crate) fn committed_static_allocations_on_thread() -> u64 {
    COMMITTED_ALLOCATIONS_ON_THREAD.with(|count| count.get())
}

impl StaticAbilityInstanceId {
    #[cfg(test)]
    pub(crate) fn is_preview(self) -> bool { self.0 & PREVIEW_INSTANCE_BIT != 0 }
    fn next() -> Self {
        if let Some(id) = PREVIEW_INSTANCE_NEXT.with(|next| {
            let id = next.get()?;
            let following = id.checked_add(1).filter(|id| *id < PREVIEW_INSTANCE_BIT)
                .expect("preview static ability identity exhausted");
            next.set(Some(following));
            Some(Self(PREVIEW_INSTANCE_BIT | id))
        }) { return id; }
        const CHUNK: u64 = 4096;
        static NEXT_BLOCK: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
        thread_local! {
            static COMMITTED_RANGE: std::cell::Cell<(u64, u64)> = const { std::cell::Cell::new((0, 0)) };
        }
        let id = COMMITTED_RANGE.with(|cell| {
            let (cur, end) = cell.get();
            if cur < end {
                cell.set((cur + 1, end));
                cur
            } else {
                let base = NEXT_BLOCK.fetch_add(CHUNK, std::sync::atomic::Ordering::Relaxed);
                let new_end = base
                    .checked_add(CHUNK)
                    .filter(|next| *next < PREVIEW_INSTANCE_BIT)
                    .expect("committed static ability identity exhausted");
                cell.set((base + 1, new_end));
                base
            }
        });
        #[cfg(test)]
        COMMITTED_ALLOCATIONS_ON_THREAD.with(|count| count.set(count.get() + 1));
        Self(id)
    }
}

/// A wrapper around a boxed StaticAbilityKind trait object.
///
/// This provides a convenient way to work with static abilities as values
/// while maintaining the flexibility of trait objects.
#[derive(Clone)]
pub struct StaticAbility(pub Arc<dyn StaticAbilityKind>, StaticAbilityInstanceId, Arc<StaticTextChangeCache>);

struct StaticTextChangeCache {
    definition: std::sync::Weak<dyn StaticAbilityKind>,
    values: std::sync::Mutex<std::collections::HashMap<ironsmith_core::TextChange,
        Result<StaticAbility, crate::continuous::text_changes::TextChangeDomainError>>>,
}

impl std::fmt::Debug for StaticAbility {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_tuple("StaticAbility").field(&self.0).field(&self.1).finish()
    }
}

impl ironsmith_core::functional_zones::StaticAbilityFunctionalZones for StaticAbility {
    fn default_functional_zones(&self) -> Vec<crate::zone::Zone> {
        if let Some(model) = self.compiled_model() {
            return model.default_functional_zones();
        }
        ironsmith_core::functional_zones::static_ability_zone_defaults(
            Some(self.id()),
            self.is_source_only_graveyard_replacement()
                || self.characteristic_defining_colors().is_some()
                || self.characteristic_defining_subtypes().is_some()
                || self.is_characteristic_defining_subtype_family(),
            self.grant_spec()
                .filter(|spec| spec.filter.source)
                .map(|spec| spec.zone),
        )
    }
}

impl PartialEq for StaticAbility {
    fn eq(&self, other: &Self) -> bool {
        // Cloned immutable definitions are equal without rendering their nested payload.
        if Arc::ptr_eq(&self.0, &other.0) { return true; }
        if self.custom_keyword_name().is_some() || other.custom_keyword_name().is_some() {
            return self.custom_keyword_name() == other.custom_keyword_name();
        }
        if self.0.id() != other.0.id() {
            return false;
        }

        match self.0.id() {
            StaticAbilityId::Enchant => self.enchant_filter() == other.enchant_filter(),
            StaticAbilityId::Protection => self.0.protection_from() == other.0.protection_from(),
            StaticAbilityId::HexproofFrom => {
                self.0.hexproof_from_filter() == other.0.hexproof_from_filter()
            }
            StaticAbilityId::Ward => self.0.ward_cost() == other.0.ward_cost(),
            StaticAbilityId::Landwalk => self.0.landwalk_kind() == other.0.landwalk_kind(),
            StaticAbilityId::PartnerWith => self.0.commander_pairing() == other.0.commander_pairing(),
            StaticAbilityId::Toxic => self.0.toxic_amount() == other.0.toxic_amount(),
            _ if self.0.is_keyword() && other.0.is_keyword() => true,
            _ => matches!((self.canonical_model(), other.canonical_model()),
                (Some(left), Some(right)) if left == right),
        }
    }
}

impl StaticAbility {
    /// Create a new StaticAbility from any StaticAbilityKind implementation.
    pub fn new<K: StaticAbilityKind + 'static>(kind: K) -> Self {
        let definition: Arc<dyn StaticAbilityKind> = Arc::new(kind);
        let cache = StaticTextChangeCache { definition: Arc::downgrade(&definition),
            values: Default::default() };
        StaticAbility(definition, StaticAbilityInstanceId::next(), Arc::new(cache))
    }

    /// Return the identity of this constructed ability instance.
    /// Text changes alter this definition, not the occurrence that acquired
    /// it. Linked abilities and static discovery continue to identify it by
    /// the same immutable instance ID; old clones retain their original text.
    pub fn with_text_change(&self, change: ironsmith_core::TextChange)
        -> Result<Self, crate::continuous::text_changes::TextChangeDomainError>
    {
        // Shared immutable definitions keep a separate hypothesis-local cache.
        // Retaining the original clone in each entry also pins its pointer key.
        let preview_key = static_ability_preview_active().then(|| (
            Arc::as_ptr(&self.0) as *const () as usize, change.clone()
        ));
        if let Some(key) = &preview_key {
            if let Some(value) = PREVIEW_TEXT_CHANGES.with(|cache|
                cache.borrow().get(key).map(|(_, value)| value.clone())) { return value; }
        }
        let valid_cache = self.2.definition.upgrade()
            .is_some_and(|definition| Arc::ptr_eq(&definition, &self.0));
        if valid_cache {
            if let Some(value) = self.2.values.lock().unwrap_or_else(|poison| poison.into_inner())
                .get(&change).cloned() { return value; }
        }
        let value = match self.0.rewrite_text_words(change) {
            Ok(None) => return Ok(self.clone()),
            Ok(Some(mut rewritten)) => { rewritten.1 = self.1; Ok(rewritten) },
            Err(_) if !crate::continuous::text_changes::structural_image_may_hold_source_word(
                &self.compiled_model().map_or_else(|| format!("{:?}", self.0), |model| format!("{model:?}")), change) => return Ok(self.clone()),
            Err(error) => Err(error),
        };
        if let Some(key) = preview_key {
            PREVIEW_TEXT_CHANGES.with(|cache| {
                cache.borrow_mut().entry(key).or_insert_with(|| (self.clone(), value.clone()));
            });
            return value;
        }
        if valid_cache {
            // Recursive child definitions are transformed outside the lock.
            // Retaining this complete result keeps nested grant identities.
            let mut cache = self.2.values.lock().unwrap_or_else(|poison| poison.into_inner());
            cache.entry(change).or_insert_with(|| value.clone()).clone()
        } else { value }
    }

    pub fn instance_id(&self) -> StaticAbilityInstanceId {
        self.1
    }

    /// Get the ability's unique identifier.
    pub fn id(&self) -> StaticAbilityId {
        self.0.id()
    }

    /// Custom identity never aliases an official keyword's ID. Its behavior
    /// is represented by the other executable abilities on the object.
    pub fn custom_keyword_name(&self) -> Option<&str> {
        match &self.compiled_model()?.payload {
            ironsmith_core::StaticAbilityPayload::CustomKeywordIdentity { name } => Some(name),
            _ => None,
        }
    }

    /// A sticker-sheet ability-sticker row (CR 123.7): its ticket cost and
    /// the abilities the sticker grants.
    /// The authored self-noun of an ability-sticker row ("creature" for
    /// "this creature gets +4/+0"), when the row names one.
    pub fn ticket_ability_sticker_self_noun(&self) -> Option<&str> {
        match &self.compiled_model()?.payload {
            ironsmith_core::StaticAbilityPayload::TicketAbilitySticker { self_noun, .. } => {
                self_noun.as_deref()
            }
            _ => None,
        }
    }

    pub fn ticket_ability_sticker(&self) -> Option<(u32, Vec<crate::ability::Ability>)> {
        match &self.compiled_model()?.payload {
            ironsmith_core::StaticAbilityPayload::TicketAbilitySticker { tickets, abilities, .. } => {
                Some((
                    *tickets,
                    abilities
                        .iter()
                        .map(StaticAbilityModelInterpreter::ability_from_model)
                        .collect(),
                ))
            }
            _ => None,
        }
    }

    pub fn color_choice_as_enters(&self) -> Option<ChooseColorAsEntersSpec> {
        self.0.color_choice_as_enters()
    }

    pub fn color_choice_as_becomes_attached(&self) -> Option<ChooseColorAsBecomesAttachedSpec> {
        self.0.color_choice_as_becomes_attached()
    }

    pub fn creature_card_name_and_type_choice_as_becomes_attached(&self) -> bool {
        self.0.creature_card_name_and_type_choice_as_becomes_attached()
    }

    pub fn craft_material_choice_as_becomes_attached(&self) -> bool {
        self.0.craft_material_choice_as_becomes_attached()
    }

    pub fn player_choice_as_enters(&self) -> Option<ChoosePlayerAsEntersSpec> {
        self.0.player_choice_as_enters()
    }

    pub fn life_total_note_as_enters(&self) -> Option<NoteLifeTotalAsEntersSpec> {
        self.0.life_total_note_as_enters()
    }

    pub fn reveal_from_hand_choice_as_enters(&self) -> Option<RevealFromHandAsEntersSpec> {
        self.0.reveal_from_hand_as_enters()
    }

    pub fn card_name_choice_as_enters(&self) -> Option<ChooseCardNameAsEntersSpec> {
        self.0.card_name_choice_as_enters()
    }

    pub fn basic_land_type_choice_as_enters(&self) -> Option<ChooseBasicLandTypeAsEntersSpec> {
        self.0.basic_land_type_choice_as_enters()
    }

    pub fn basic_land_type_choice_count_as_enters(&self) -> u32 {
        self.0.basic_land_type_choice_count_as_enters()
    }

    pub fn land_type_choice_as_enters(&self) -> Option<ChooseLandTypeAsEntersSpec> {
        self.0.land_type_choice_as_enters()
    }

    pub fn creature_type_choice_as_enters(&self) -> Option<ChooseCreatureTypeAsEntersSpec> {
        self.0.creature_type_choice_as_enters()
    }

    pub fn named_option_choice_as_enters(&self) -> Option<ChooseNamedOptionAsEntersSpec> {
        self.0.named_option_choice_as_enters()
    }

    pub fn power_toughness_choice_as_enters_or_turns_face_up(
        &self,
    ) -> Option<ChoosePowerToughnessAsEntersOrTurnsFaceUpSpec> {
        self.0.power_toughness_choice_as_enters_or_turns_face_up()
    }

    pub fn enter_as_copy_as_enters(&self) -> Option<&EnterAsCopyAsEntersSpec> {
        self.0.enter_as_copy_as_enters()
    }

    pub fn granted_inline_ability(&self) -> Option<&crate::ability::Ability> {
        self.0.granted_inline_ability()
    }

    pub fn granted_inline_condition(&self) -> Option<&crate::ConditionExpr> {
        self.0.granted_inline_condition()
    }

    pub(crate) fn has_own_activity_condition(&self) -> bool {
        self.0.has_own_activity_condition()
    }

    pub fn source_granted_inline_abilities(&self) -> Vec<&crate::ability::Ability> {
        self.0.source_granted_inline_abilities()
    }

    pub fn rule_restriction_parts(
        &self,
    ) -> Option<(
        &crate::effect::Restriction,
        &str,
        Option<&crate::ConditionExpr>,
    )> {
        self.0.rule_restriction_parts()
    }

    pub fn conditional_spell_keyword_spec(&self) -> Option<ConditionalSpellKeywordSpec> {
        self.0.conditional_spell_keyword_spec()
    }

    pub fn splice_spec(&self) -> Option<&SpliceSpec<crate::costs::Cost>> {
        self.0.splice_spec()
    }

    pub fn escalate_spec(&self) -> Option<&EscalateSpec<crate::costs::Cost>> {
        self.0.escalate_spec()
    }

    pub fn trigger_duplication_spec(&self) -> Option<TriggerDuplicationSpec> {
        self.0.trigger_duplication_spec()
    }

    pub fn trigger_suppression_spec(&self) -> Option<TriggerSuppressionSpec> {
        self.0.trigger_suppression_spec()
    }

    pub fn this_spell_cast_restriction_kind(&self) -> Option<ThisSpellCastRestrictionKind> {
        self.0.this_spell_cast_restriction_kind()
    }

    pub fn this_spell_x_maximum_value(&self) -> Option<crate::effect::Value> {
        self.0.this_spell_x_maximum_value()
    }

    pub fn this_spell_x_definition_value(&self) -> Option<crate::effect::Value> {
        self.0.this_spell_x_definition_value()
    }

    pub fn this_spell_x_minimum_value(&self) -> Option<crate::effect::Value> {
        self.0.this_spell_x_minimum_value()
    }

    pub fn pregame_action_kind(&self) -> Option<PregameActionKind> {
        self.0.pregame_action_kind()
    }

    pub fn pregame_action_effects(&self) -> Option<&[crate::effect::Effect]> {
        self.0.pregame_action_effects()
    }

    pub fn companion_deck_condition(&self) -> Option<&CompanionDeckCondition> {
        self.0.companion_deck_condition()
    }

    pub fn reveal_action_offer(&self) -> Option<RevealActionOffer> {
        self.0.reveal_action_offer()
    }

    pub fn reveal_drawn_card_spec(&self) -> Option<RevealDrawnCardSpec> {
        self.0.reveal_drawn_card_spec()
    }

    pub fn count_as_card_named_for_spell_effect_spec(
        &self,
    ) -> Option<CountAsCardNamedForSpellEffectSpec> {
        self.0.count_as_card_named_for_spell_effect_spec()
    }

    pub fn die_roll_result_adjustment_spec(&self) -> Option<DieRollResultAdjustmentSpec> {
        self.0.die_roll_result_adjustment_spec()
    }

    /// Get the display text for this ability.
    pub fn display(&self) -> String {
        // An audit prefers the typed payload reading wherever a static is
        // shown (granted abilities, token text, "loses ..." effects).
        if ironsmith_core::semantic_audit::semantic_audit_active()
            && let Some(model) = self.compiled_model()
            && let Some(reading) = ironsmith_core::semantic_audit::described_value(model)
        {
            return reading;
        }
        self.0.display()
    }

    /// The display sentence as typed parts (see
    /// [`StaticAbilityKind::clause_reading`]). During a semantic audit the
    /// parts are those of the audit display.
    pub fn clause_reading(&self) -> Option<StaticClauseReading> {
        self.0.clause_reading()
    }

    /// The ability as a rule of the object that has it (see
    /// [`StaticAbilityKind::recipient_rule`]).
    pub fn recipient_rule(&self) -> Option<RecipientRule> {
        self.0.recipient_rule()
    }

    /// The ability as a sentence about the object that has it (see
    /// [`StaticAbilityKind::recipient_reading`]).
    pub fn recipient_reading(&self, recipient: &str, singular: bool) -> Option<RecipientReading> {
        self.0.recipient_reading(recipient, singular)
    }

    /// [`Self::display`] and how it ends (see
    /// [`StaticAbilityKind::display_with_ending`]).
    pub fn display_with_ending(&self) -> (String, ironsmith_core::sentence_punctuation::SentenceEnding) {
        if ironsmith_core::semantic_audit::semantic_audit_active()
            && let Some(model) = self.compiled_model()
            && let Some(reading) = ironsmith_core::semantic_audit::described_value(model)
        {
            return (reading, ironsmith_core::sentence_punctuation::SentenceEnding::Open);
        }
        self.0.display_with_ending()
    }

    pub fn dungeon_entry_quality(&self) -> Option<&str> {
        self.0.dungeon_entry_quality()
    }

    pub fn deck_copy_limit(&self) -> Option<Option<u32>> {
        self.0.deck_copy_limit()
    }

    pub fn deck_color_choice_count(&self) -> Option<u32> {
        self.0.deck_color_choice_count()
    }

    pub fn commander_deck_allowance(&self) -> Option<ironsmith_core::CommanderDeckAllowance> {
        self.0.commander_deck_allowance()
    }

    pub fn keyword_marker_mechanic(&self) -> Option<ironsmith_core::KeywordMarkerMechanic> {
        self.0.keyword_marker_mechanic()
    }

    pub fn draft_rule(&self) -> Option<ironsmith_core::DraftRule> {
        self.0.draft_rule()
    }

    /// The typed commander pairing; plain "Partner" is a bare keyword kind.
    pub fn commander_pairing(&self) -> Option<CommanderPairing> {
        self.0.commander_pairing().or_else(|| {
            (self.id() == StaticAbilityId::Partner).then_some(CommanderPairing::Partner)
        })
    }

    pub fn supplied_replacement_definition(&self) -> Option<crate::effect::Effect> {self.0.supplied_replacement_definition()}

    pub fn compiled_model(&self) -> Option<&CompiledStaticAbility> {
        self.0.compiled_model()
    }

    pub fn source_exiled_inspection_pair(&self) -> Option<Option<ironsmith_core::LinkedExilePair>> {
        self.compiled_model()?.source_exiled_inspection_pair()
    }

    pub fn canonical_model(&self) -> Option<CompiledStaticAbility> {
        self.0.canonical_model()
    }

    pub fn intrinsic_starting_counter_rule(&self) -> Option<ironsmith_core::IntrinsicStartingCounter> {
        self.0.intrinsic_starting_counter_rule()
    }

    /// Only replacements of this object's own graveyard move function from
    /// every origin zone by default. Global replacement abilities stay in
    /// their declared functional zones.
    pub fn is_source_only_graveyard_replacement(&self) -> bool {
        if let Some(model) = self.compiled_model() {
            return match &model.payload {
                ironsmith_core::StaticAbilityPayload::ExileToExileInsteadOfGraveyard {
                    filter,
                    ..
                }
                | ironsmith_core::StaticAbilityPayload::ExileWouldDieInstead { filter, .. } => {
                    filter.source
                }
                _ => false,
            };
        }
        self.0.is_source_only_graveyard_replacement()
            || self
                .exile_would_die_instead_spec()
                .is_some_and(|(filter, ..)| filter.source)
    }

    pub fn exile_would_die_instead_spec(
        &self,
    ) -> Option<(
        &crate::target::ObjectFilter,
        Option<ironsmith_core::DamagedBySource>,
        Option<&crate::target::ObjectFilter>,
        &[(crate::object::CounterType, u32)],
        &[crate::effect::Effect],
    )> {
        self.0.exile_would_die_instead_spec()
    }

    pub fn prefers_card_name_subject(&self) -> bool {
        self.0.prefers_card_name_subject()
    }

    pub fn authored_line_surface(&self) -> Option<String> {
        self.0.authored_line_surface()
    }

    pub(crate) fn source_line_static_group_member_count(&self) -> Option<usize> {
        self.0.source_line_static_group_member_count()
    }

    pub fn with_condition(&self, condition: crate::ConditionExpr) -> Option<Self> {
        self.0.with_static_condition(condition)
    }

    pub(crate) fn may_generate_continuous_effects(&self) -> bool {
        self.0.may_generate_continuous_effects()
    }

    pub(crate) fn only_modifies_power_and_toughness(&self) -> bool {
        self.0.only_modifies_power_and_toughness()
    }

    pub(crate) fn validate_mana_scalar_ranges(&self, game: &GameState, source: ObjectId, controller: PlayerId)
        -> Result<bool, crate::static_ability_processor::StaticEffectDiscoveryError> {
        self.0.validate_mana_scalar_ranges(game, source, controller)
    }

    /// Generate continuous effects for this ability.
    pub fn generate_effects(
        &self,
        source: ObjectId,
        controller: PlayerId,
        game: &GameState,
    ) -> Vec<ContinuousEffect> {
        self.0.generate_effects(source, controller, game)
    }

    /// Apply game restrictions for this ability.
    pub fn apply_restrictions(&self, game: &mut GameState, source: ObjectId, controller: PlayerId) {
        self.0.apply_restrictions(game, source, controller)
    }

    /// Whether `is_active` is the same in every game state (see
    /// `StaticAbilityKind::activity_is_constant`).
    pub(crate) fn activity_is_constant(&self) -> bool {
        self.id() != StaticAbilityId::RuleRestriction
            && !crate::continuous::static_ability_has_condition(self)
            && self.0.activity_is_constant()
    }

    /// Check if this ability is currently active.
    pub fn is_active(&self, game: &GameState, source: ObjectId) -> bool {
        !(self.id() == StaticAbilityId::RuleRestriction
            && game.attached_static_restrictions_are_ignored_this_turn(source))
            && self.0.is_active(game, source)
    }

    pub fn skips_upkeep_for_player(
        &self,
        game: &GameState,
        source: ObjectId,
        controller: PlayerId,
        player: PlayerId,
    ) -> bool {
        self.0
            .skips_upkeep_for_player(game, source, controller, player)
    }

    pub fn skips_draw_step_for_player(
        &self,
        game: &GameState,
        source: ObjectId,
        controller: PlayerId,
        player: PlayerId,
    ) -> bool {
        self.0
            .skips_draw_step_for_player(game, source, controller, player)
    }

    pub fn skips_untap_step_for_player(
        &self,
        game: &GameState,
        source: ObjectId,
        controller: PlayerId,
        player: PlayerId,
    ) -> bool {
        self.0
            .skips_untap_step_for_player(game, source, controller, player)
    }

    pub fn skips_extra_turn_for_player(
        &self,
        game: &GameState,
        source: ObjectId,
        controller: PlayerId,
        player: PlayerId,
    ) -> bool {
        self.0
            .skips_extra_turn_for_player(game, source, controller, player)
    }

    /// Generate a replacement effect for this ability.
    pub fn generate_replacement_effect(
        &self,
        source: ObjectId,
        controller: PlayerId,
    ) -> Option<crate::replacement::ReplacementEffect> {
        self.0
            .generate_replacement_effect(source, controller)
            .map(|mut effect| {
                // Intrinsic rules are identified by their typed rule origin and
                // host, rather than a process-global synthetic instance id.
                effect.static_ability_instance = self.intrinsic_starting_counter_rule()
                    .is_none().then_some(self.instance_id());
                effect
            })
    }

    // ========================================================================
    // Delegate query methods
    // ========================================================================

    pub fn is_keyword(&self) -> bool {
        self.0.is_keyword()
    }

    pub fn labeled_static_condition(
        &self,
    ) -> Option<(String, StaticAbility, crate::ConditionExpr)> {
        self.0.labeled_static_condition()
    }

    pub fn grants_evasion(&self) -> bool {
        self.0.grants_evasion()
    }

    pub fn blocked_by_power_or_less_threshold(&self) -> Option<i32> {
        self.0.cant_be_blocked_by_power_or_less()
    }

    pub fn blocked_by_power_or_greater_threshold(&self) -> Option<i32> {
        self.0.cant_be_blocked_by_power_or_greater()
    }

    pub fn is_unblockable(&self) -> bool {
        self.0.is_unblockable()
    }

    pub fn can_attack_specific_defender(
        &self,
        game: &GameState,
        source: ObjectId,
        controller: PlayerId,
        defending_player: PlayerId,
    ) -> Option<bool> {
        self.0
            .can_attack_specific_defender(game, source, controller, defending_player)
    }

    pub fn required_attack_player(
        &self,
        game: &GameState,
        source: ObjectId,
        controller: PlayerId,
    ) -> Option<PlayerId> {
        self.0.required_attack_player(game, source, controller)
    }

    pub fn goads_matching(&self) -> Option<&crate::target::ObjectFilter> {
        self.0.goads_matching()
    }

    pub fn conditional_attack_requirement(
        &self,
    ) -> Option<(&crate::target::ObjectFilter, &crate::target::ObjectFilter)> {
        self.0.conditional_attack_requirement()
    }

    pub fn goaded_by_player(
        &self,
        game: &GameState,
        source: ObjectId,
        controller: PlayerId,
    ) -> Option<PlayerId> {
        self.0.goaded_by_player(game, source, controller)
    }

    pub fn can_attack_with_attacking_group(
        &self,
        game: &GameState,
        source: ObjectId,
        controller: PlayerId,
        attacking_creatures: &[ObjectId],
    ) -> Option<bool> {
        self.0
            .can_attack_with_attacking_group(game, source, controller, attacking_creatures)
    }

    pub fn can_block_with_blocking_group(
        &self,
        game: &GameState,
        source: ObjectId,
        blocking_creatures: &[ObjectId],
    ) -> Option<bool> {
        self.0
            .can_block_with_blocking_group(game, source, blocking_creatures)
    }

    pub fn generic_attack_tax_per_attacker_against_you(
        &self,
        game: &GameState,
        source: ObjectId,
        controller: PlayerId,
    ) -> Option<u32> {
        self.0
            .generic_attack_tax_per_attacker_against_you(game, source, controller)
    }

    pub fn generic_attack_tax_applies_to(&self, target: AttackTaxTargetKind) -> bool {
        self.0.generic_attack_tax_applies_to(target)
    }

    pub fn can_pay_attack_cost(
        &self,
        game: &GameState,
        source: ObjectId,
        controller: PlayerId,
    ) -> Option<bool> {
        self.0.can_pay_attack_cost(game, source, controller)
    }

    pub fn generic_attack_mana_cost_for_source(
        &self,
        game: &GameState,
        source: ObjectId,
        controller: PlayerId,
    ) -> Option<u32> {
        self.0
            .generic_attack_mana_cost_for_source(game, source, controller)
    }

    pub fn pay_non_mana_attack_cost(
        &self,
        game: &mut GameState,
        source: ObjectId,
        controller: PlayerId,
    ) -> Option<Result<(), String>> {
        self.0.pay_non_mana_attack_cost(game, source, controller)
    }

    pub fn block_cost_for_declaration(
        &self,
        game: &GameState,
        ability_source: ObjectId,
        ability_controller: PlayerId,
        blocker: ObjectId,
        attacker: ObjectId,
    ) -> Option<crate::cost::TotalCost> {
        if !game.object_is_within_range(ability_controller, blocker, Some(ability_source)) {
            return None;
        }
        self.0.block_cost_for_declaration(
            game,
            ability_source,
            ability_controller,
            blocker,
            attacker,
        )
    }

    pub fn attack_cost_for_declaration(
        &self,
        game: &GameState,
        source: ObjectId,
        controller: PlayerId,
        attacker: ObjectId,
        target: AttackTaxTargetKind,
    ) -> Option<crate::cost::TotalCost> {
        self.0
            .attack_cost_for_declaration(game, source, controller, attacker, target)
    }
    pub fn self_attack_cost_for_declaration(
        &self,
        game: &GameState,
        source: ObjectId,
        controller: PlayerId,
        attacker: ObjectId,
    ) -> Option<crate::cost::TotalCost> {
        self.0
            .self_attack_cost_for_declaration(game, source, controller, attacker)
    }
    pub fn attack_cost_model(&self) -> Option<&AttackCost> {
        self.0.attack_cost_model()
    }

    pub fn block_cost_model(&self) -> Option<&BlockCost> {
        self.0.block_cost_model()
    }

    pub(crate) fn materialize_resolution_values(
        &self,
        game: &GameState,
        ctx: &mut crate::effects::ExecutionContext<'_>,
    ) -> Result<Option<StaticAbility>, crate::effects::ExecutionError> {
        self.0.materialize_resolution_values(game, ctx)
    }

    pub fn optional_attack_cost_prompt(
        &self,
        game: &GameState,
        source: ObjectId,
        controller: PlayerId,
        attacking_creatures: &[ObjectId],
    ) -> Option<crate::decisions::context::DecisionContext> {
        self.0
            .optional_attack_cost_prompt(game, source, controller, attacking_creatures)
    }

    pub fn pay_optional_attack_cost(
        &self,
        game: &mut GameState,
        source: ObjectId,
        controller: PlayerId,
        attacking_creatures: &[ObjectId],
        trigger_queue: &mut crate::triggers::TriggerQueue,
        decision_maker: &mut dyn crate::decision::DecisionMaker,
    ) -> Option<Result<(), String>> {
        self.0.pay_optional_attack_cost(
            game,
            source,
            controller,
            attacking_creatures,
            trigger_queue,
            decision_maker,
        )
    }

    pub fn landwalk_kind(&self) -> Option<crate::static_abilities::LandwalkKind> {
        self.0.landwalk_kind()
    }

    pub fn required_defending_player_card_type_for_unblockable(
        &self,
    ) -> Option<crate::types::CardType> {
        self.0.required_defending_player_card_type_for_unblockable()
    }

    pub fn required_defending_player_card_types_for_unblockable(
        &self,
    ) -> Option<Vec<crate::types::CardType>> {
        self.0
            .required_defending_player_card_types_for_unblockable()
    }

    pub fn maximum_blockers(&self) -> Option<usize> {
        self.0.maximum_blockers()
    }

    pub fn counter_limit(&self) -> Option<(crate::object::CounterType, u32)> {
        self.0.counter_limit()
    }

    pub fn minimum_blockers(&self) -> Option<usize> {
        self.0.minimum_blockers()
    }

    pub fn additional_blockable_attackers(&self) -> Option<usize> {
        self.0.additional_blockable_attackers()
    }

    pub fn additional_blockable_attackers_for_source(&self, game: &GameState, source: ObjectId) -> Option<usize> {
        self.0.additional_blockable_attackers_for_source(game, source)
    }

    pub fn can_block_as_though_reach_subtype(&self) -> Option<crate::types::Subtype> {
        self.0.can_block_as_though_reach_subtype()
    }

    pub fn blocks_as_though_no_shadow(&self) -> bool {
        self.0.blocks_as_though_no_shadow()
    }

    pub fn max_creatures_can_attack_each_combat(&self) -> Option<usize> {
        self.0.max_creatures_can_attack_each_combat()
    }

    pub fn max_creatures_can_attack_you_each_combat(&self) -> Option<usize> {
        self.0.max_creatures_can_attack_you_each_combat()
    }

    pub fn max_creatures_can_attack_this_each_combat(&self) -> Option<usize> {
        self.0.max_creatures_can_attack_this_each_combat()
    }

    pub fn max_creatures_can_block_each_combat(&self) -> Option<usize> {
        self.0.max_creatures_can_block_each_combat()
    }

    pub fn has_first_strike(&self) -> bool {
        self.0.has_first_strike()
    }

    /// Combat timing behavior is independent of named keyword identity.
    pub fn deals_damage_in_first_step(&self) -> bool {
        matches!(self.id(), StaticAbilityId::FirstStrike | StaticAbilityId::DoubleStrike)
            || matches!(self.keyword_marker_mechanic(), Some(ironsmith_core::KeywordMarkerMechanic::EarlyCombatDamage { .. }))
    }

    pub fn deals_damage_in_both_steps(&self) -> bool {
        self.id() == StaticAbilityId::DoubleStrike
            || self.keyword_marker_mechanic() == Some(ironsmith_core::KeywordMarkerMechanic::EarlyCombatDamage { also_regular: true })
    }

    pub fn has_double_strike(&self) -> bool {
        self.0.has_double_strike()
    }

    pub fn has_deathtouch(&self) -> bool {
        self.0.has_deathtouch()
    }

    pub fn has_lifelink(&self) -> bool {
        self.0.has_lifelink()
    }

    pub fn has_trample(&self) -> bool {
        self.0.has_trample()
    }

    pub fn has_vigilance(&self) -> bool {
        self.0.has_vigilance()
    }

    pub fn has_haste(&self) -> bool {
        self.0.has_haste()
    }

    pub fn has_flash(&self) -> bool {
        self.0.has_flash()
    }

    pub fn conditional_flash_condition(&self) -> Option<&ironsmith_core::Condition> {
        self.0.conditional_flash_condition()
    }

    pub fn has_reach(&self) -> bool {
        self.0.has_reach()
    }

    pub fn has_defender(&self) -> bool {
        self.0.has_defender()
    }

    pub fn has_indestructible(&self) -> bool {
        self.0.has_indestructible()
    }

    pub fn has_hexproof(&self) -> bool {
        self.0.has_hexproof()
    }

    pub fn hexproof_from_filter(&self) -> Option<&crate::target::ObjectFilter> {
        self.0.hexproof_from_filter()
    }

    pub fn legend_rule_exemption_filter(&self) -> Option<&crate::target::ObjectFilter> {
        self.0.legend_rule_exemption_filter()
    }

    pub fn bands_with_other_filter(&self) -> Option<&crate::target::ObjectFilter> {
        self.0.bands_with_other_filter()
    }

    pub fn has_shroud(&self) -> bool {
        self.0.has_shroud()
    }

    pub fn has_menace(&self) -> bool {
        self.0.has_menace()
    }

    pub fn has_flying(&self) -> bool {
        self.0.has_flying()
    }

    pub fn has_protection(&self) -> bool {
        self.0.has_protection()
    }

    pub fn protection_from(&self) -> Option<&crate::ability::ProtectionFrom> {
        self.0.protection_from()
    }

    pub fn ward_cost(&self) -> Option<&crate::cost::TotalCost> {
        self.0.ward_cost()
    }

    pub fn defined_face_down_ward(&self) -> Option<bool> { self.0.defined_face_down_ward() }
    pub fn turn_face_up_adds_counter(&self) -> bool { self.0.turn_face_up_adds_counter() }

    pub fn turn_face_up_cost(&self) -> Option<&crate::cost::TotalCost> {
        self.0.turn_face_up_cost()
    }

    pub fn is_megamorph(&self) -> bool {
        self.0.is_megamorph()
    }

    pub fn is_disguise(&self) -> bool {
        self.0.is_disguise()
    }

    pub fn cost_reduction(&self) -> Option<&CostReduction> {
        self.0.cost_reduction()
    }

    pub fn activated_ability_cost_reduction(&self) -> Option<&ActivatedAbilityCostReduction> {
        self.0.activated_ability_cost_reduction()
    }

    pub fn activated_ability_cost_increase(&self) -> Option<&ActivatedAbilityCostIncrease> {
        self.0.activated_ability_cost_increase()
    }

    pub fn this_spell_cost_reduction(&self) -> Option<&ThisSpellCostReduction> {
        self.0.this_spell_cost_reduction()
    }

    pub fn this_spell_cost_reduction_mana_cost(&self) -> Option<&ThisSpellCostReductionManaCost> {
        self.0.this_spell_cost_reduction_mana_cost()
    }

    pub fn cost_increase(&self) -> Option<&CostIncrease> {
        self.0.cost_increase()
    }

    pub fn cost_increase_life(&self) -> Option<&CostIncreaseLife> {
        self.0.cost_increase_life()
    }

    pub fn activate_abilities_as_though_haste(&self) -> Option<&ActivateAbilitiesAsThoughHaste> {
        self.0.activate_abilities_as_though_haste()
    }

    pub fn cost_reduction_mana_cost(&self) -> Option<&CostReductionManaCost> {
        self.0.cost_reduction_mana_cost()
    }

    pub fn cost_increase_mana_cost(&self) -> Option<&CostIncreaseManaCost> {
        self.0.cost_increase_mana_cost()
    }

    pub fn cost_increase_per_additional_target(&self) -> Option<u32> {
        self.0.cost_increase_per_additional_target()
    }

    pub fn cost_increase_mana_cost_per_additional_target(&self) -> Option<&crate::mana::ManaCost> {
        self.0.cost_increase_mana_cost_per_additional_target()
    }

    pub fn additional_life_cost_per_target(&self) -> Option<u32> {
        self.0.additional_life_cost_per_target()
    }

    pub fn is_anthem(&self) -> bool {
        self.0.is_anthem()
    }

    pub fn anthem_payload(&self) -> Option<&ironsmith_core::Anthem> {
        self.0.anthem_payload()
    }

    pub fn color_identity_contribution(&self) -> Option<crate::color::ColorSet> {
        self.compiled_model().map_or_else(|| self.0.color_identity_contribution(),
            |model| model.color_identity_contribution())
    }

    pub fn is_characteristic_defining_subtype_family(&self) -> bool {
        self.compiled_model().map_or_else(|| self.0.is_characteristic_defining_subtype_family(),
            |model| model.is_characteristic_defining_subtype_family())
    }

    pub fn characteristic_defining_colors(&self) -> Option<crate::color::ColorSet> {
        if let Some(model) = self.compiled_model() {
            model.characteristic_defining_colors()
        } else {
            self.0.characteristic_defining_colors()
        }
    }

    pub fn characteristic_defining_subtypes(&self) -> Option<&[crate::types::Subtype]> {
        if let Some(model) = self.compiled_model() {
            model.characteristic_defining_subtypes()
        } else {
            self.0.characteristic_defining_subtypes()
        }
    }

    pub fn structural_effect_filter(&self) -> Option<&crate::target::ObjectFilter> {
        self.0.structural_effect_filter()
    }

    pub fn grants_abilities(&self) -> bool {
        self.0.grants_abilities()
    }

    pub fn modifies_costs(&self) -> bool {
        self.0.modifies_costs()
    }

    pub fn mana_life_payment(&self) -> Option<(crate::mana::ManaSymbol, u8)> {
        self.0.mana_life_payment()
    }

    pub fn minimum_total_spell_mana(&self) -> Option<u32> {
        self.0.minimum_total_spell_mana()
    }

    pub fn foretell_special_action_modifier(&self) -> Option<(u32, bool)> {
        self.0.foretell_special_action_modifier()
    }

    pub fn foretell_special_action_first_each_turn(&self) -> bool {
        self.0.foretell_special_action_first_each_turn()
    }

    pub fn plot_special_action_reduction(&self) -> Option<u32> {
        self.0.plot_special_action_reduction()
    }

    pub fn buyback_cost_reduction_amount(&self) -> Option<u32> {
        self.0.buyback_cost_reduction_amount()
    }

    pub fn forbids_paying_life_for_cast_or_activate(&self) -> bool {
        self.0.forbids_paying_life_for_cast_or_activate()
    }

    pub fn forbids_sacrificing_nonland_for_cast_or_activate(&self) -> bool {
        self.0.forbids_sacrificing_nonland_for_cast_or_activate()
    }

    pub fn has_affinity(&self) -> bool {
        self.0.has_affinity()
    }

    pub fn has_delve(&self) -> bool {
        self.0.has_delve()
    }

    pub fn has_convoke(&self) -> bool {
        self.0.has_convoke()
    }

    pub fn has_improvise(&self) -> bool {
        self.0.has_improvise()
    }

    pub fn affects_untap(&self) -> bool {
        self.0.affects_untap()
    }

    pub fn untap_during_each_other_players_untap_step_filter(
        &self,
    ) -> Option<&crate::target::ObjectFilter> {
        self.0.untap_during_each_other_players_untap_step_filter()
    }

    pub fn untap_during_other_players_untap_step_opponents_only(&self) -> bool {
        self.0.untap_during_other_players_untap_step_opponents_only()
    }

    pub fn untap_step_limit_spec(
        &self,
    ) -> Option<(
        &crate::target::PlayerFilter,
        &crate::target::ObjectFilter,
        u32,
    )> {
        self.0.untap_step_limit()
    }

    pub fn untap_step_chosen_card_types_spec(
        &self,
    ) -> Option<(&crate::target::PlayerFilter, &[crate::types::CardType])> {
        self.0.untap_step_chosen_card_types()
    }

    pub fn search_top_card_limit_spec(&self) -> Option<(&crate::target::PlayerFilter, u32)> {
        self.0.search_top_card_limit()
    }

    pub fn enters_tapped(&self) -> bool {
        self.0.enters_tapped()
    }

    pub fn additional_votes_while_voting(&self) -> u32 {
        self.0.additional_votes_while_voting()
    }

    pub fn optional_additional_votes_while_voting(&self) -> u32 {
        self.0.optional_additional_votes_while_voting()
    }

    pub fn additional_villainous_choices_for_opponents(&self) -> u32 {
        self.0.additional_villainous_choices_for_opponents()
    }

    pub fn is_changeling(&self) -> bool {
        self.0.is_changeling()
    }

    pub fn is_devoid(&self) -> bool {
        self.0.is_devoid()
    }

    pub fn cant_be_countered(&self) -> bool {
        self.0.cant_be_countered()
    }

    pub fn level_abilities(&self) -> Option<&[crate::ability::LevelAbility]> {
        self.0.level_abilities()
    }

    pub fn equipment_grant_abilities(&self) -> Option<&[StaticAbility]> {
        self.0.equipment_grant_abilities()
    }

    /// Get the grant specification if this ability grants something to cards.
    pub fn grant_spec(&self) -> Option<crate::grant::GrantSpec> {
        self.0.grant_spec()
    }

    // ========================================================================
    // Convenience constructors for common abilities
    // ========================================================================

    pub fn flying() -> Self {
        Self::new(Flying)
    }

    pub fn first_strike() -> Self {
        Self::new(FirstStrike)
    }

    pub fn double_strike() -> Self {
        Self::new(DoubleStrike)
    }

    pub fn deathtouch() -> Self {
        Self::new(Deathtouch)
    }

    pub fn defender() -> Self {
        Self::new(Defender)
    }

    pub fn flash() -> Self {
        Self::new(Flash)
    }

    pub fn haste() -> Self {
        Self::new(Haste)
    }

    pub fn hexproof() -> Self {
        Self::new(Hexproof)
    }

    pub fn indestructible() -> Self {
        Self::new(Indestructible)
    }

    pub fn lifelink() -> Self {
        Self::new(Lifelink)
    }

    pub fn menace() -> Self {
        Self::new(Menace)
    }

    pub fn banding() -> Self {
        Self::new(Banding)
    }

    pub fn bands_with_other(
        filter: crate::target::ObjectFilter,
        display: impl Into<String>,
    ) -> Self {
        Self::new(BandsWithOther::new(filter, display))
    }

    pub fn reach() -> Self {
        Self::new(Reach)
    }

    pub fn shroud() -> Self {
        Self::new(Shroud)
    }

    pub fn trample() -> Self {
        Self::new(Trample)
    }

    /// Trample over planeswalkers (CR 702.19c).
    pub fn trample_over_planeswalkers() -> Self {
        Self::new(TrampleOverPlaneswalkers)
    }

    pub fn vigilance() -> Self {
        Self::new(Vigilance)
    }

    pub fn fear() -> Self {
        Self::new(Fear)
    }

    pub fn skulk() -> Self {
        Self::new(Skulk)
    }

    pub fn prowess() -> Self {
        Self::new(Prowess)
    }

    pub fn intimidate() -> Self {
        Self::new(Intimidate)
    }

    pub fn shadow() -> Self {
        Self::new(Shadow)
    }

    pub fn horsemanship() -> Self {
        Self::new(Horsemanship)
    }

    pub fn flanking() -> Self {
        Self::new(Flanking)
    }

    pub fn umbra_armor() -> Self {
        Self::new(UmbraArmor)
    }

    pub fn phasing() -> Self {
        Self::new(Phasing)
    }

    pub fn wither() -> Self {
        Self::new(Wither)
    }

    pub fn infect() -> Self {
        Self::new(Infect)
    }

    pub fn changeling() -> Self {
        Self::new(Changeling)
    }

    pub fn living_metal() -> Self {
        Self::new(LivingMetal)
    }

    pub fn partner() -> Self {
        Self::new(Partner)
    }

    pub fn partner_variant(display: impl AsRef<str>) -> Self {
        Self::new(PartnerVariant::new(display))
    }

    pub fn partner_with(partner_name: impl AsRef<str>) -> Self {
        Self::new(PartnerWith::new(partner_name))
    }

    pub fn toxic(amount: u32) -> Self {
        Self::new(Toxic::new(amount))
    }

    /// The toxic value of a Toxic N ability (CR 702.164b).
    pub fn toxic_amount(&self) -> Option<u32> {
        self.0.toxic_amount()
    }

    pub fn start_your_engines() -> Self {
        Self::new(StartYourEngines)
    }

    pub fn space_sculptor() -> Self {
        Self::new(SpaceSculptor)
    }

    pub fn doctors_companion() -> Self {
        Self::new(DoctorsCompanion)
    }

    pub fn companion(condition: CompanionDeckCondition, text: impl Into<String>) -> Self {
        Self::from_model(CompiledStaticAbility::companion(condition, text))
    }

    pub fn assist() -> Self {
        Self::new(Assist)
    }

    pub fn ascend() -> Self {
        Self::new(Ascend)
    }

    pub fn storied() -> Self {
        Self::new(Storied)
    }

    pub fn split_second() -> Self {
        Self::new(SplitSecond)
    }

    pub fn rebound() -> Self {
        Self::new(Rebound)
    }

    pub fn cascade() -> Self {
        Self::new(Cascade)
    }

    pub fn cascade_land_drop() -> Self {
        Self::new(CascadeLandDrop)
    }

    pub fn read_ahead() -> Self {
        Self::new(ReadAhead)
    }

    pub fn unleash() -> Self {
        Self::new(Unleash)
    }

    pub fn protection(from: crate::ability::ProtectionFrom) -> Self {
        Self::new(Protection::new(from))
    }

    pub fn ward(cost: crate::cost::TotalCost) -> Self {
        Self::new(Ward::new(cost))
    }

    pub fn hexproof_from(filter: crate::target::ObjectFilter) -> Self {
        Self::new(HexproofFrom::new(filter))
    }

    pub fn unblockable() -> Self {
        Self::new(Unblockable)
    }

    pub fn cant_attack() -> Self {
        Self::new(CantAttack)
    }

    pub fn cant_attack_its_owner() -> Self {
        Self::new(CantAttackItsOwner)
    }

    pub fn lethal_damage_must_be_from_single_source() -> Self {
        Self::new(LethalDamageMustBeFromSingleSource)
    }

    pub fn cant_attack_player_already_attacked_this_turn() -> Self {
        Self::new(CantAttackPlayerAlreadyAttackedThisTurn)
    }

    pub fn creatures_cant_attack_players_inactive_last_turn() -> Self {
        Self::new(CreaturesCantAttackPlayersInactiveLastTurn)
    }

    pub fn cant_attack_unless_controller_cast_creature_spell_this_turn() -> Self {
        Self::new(CantAttackUnlessControllerCastCreatureSpellThisTurn)
    }

    pub fn cant_attack_unless_controller_cast_noncreature_spell_this_turn() -> Self {
        Self::new(CantAttackUnlessControllerCastNonCreatureSpellThisTurn)
    }

    pub fn cant_block() -> Self {
        Self::new(CantBlock)
    }

    pub fn attack_cost(
        attackers: crate::target::ObjectFilter,
        covers_planeswalkers: bool,
        cost: crate::cost::TotalCost,
        display: impl Into<String>,
    ) -> Self {
        Self::new(AttackCost::new(
            attackers,
            covers_planeswalkers,
            cost,
            display,
        ))
    }

    pub fn block_cost(
        blockers: crate::target::ObjectFilter,
        attackers: crate::target::ObjectFilter,
        cost: crate::cost::TotalCost,
        display: impl Into<String>,
    ) -> Self {
        Self::new(BlockCost::new(blockers, attackers, cost, display))
    }

    pub fn attached_block_cost(
        blockers: crate::target::ObjectFilter,
        attackers: crate::target::ObjectFilter,
        cost: crate::cost::TotalCost,
        display: impl Into<String>,
    ) -> Self {
        Self::new(BlockCost::attached(blockers, attackers, cost, display))
    }

    pub fn must_attack() -> Self {
        Self::new(MustAttack)
    }

    pub fn goaded_by_source_controller(source: ObjectId) -> Self {
        Self::new(GoadedBySourceController::new(source))
    }

    pub fn must_attack_attached_controller(attachment_source: ObjectId) -> Self {
        Self::new(MustAttackAttachedController::new(attachment_source))
    }

    pub fn attached_goaded_by_source_controller(display: impl Into<String>) -> Self {
        Self::new(AttachedGoadedBySourceController::new(display))
    }

    pub fn all_creatures_attack_attached_controller_each_combat_if_able() -> Self {
        Self::new(AllCreaturesAttackAttachedControllerEachCombatIfAble)
    }

    pub fn exert_attack(
        only_if_not_exerted_this_turn: bool,
        linked_trigger: Option<crate::ability::TriggeredAbility>,
        display: impl Into<String>,
    ) -> Self {
        Self::new(ExertAttack::new(
            only_if_not_exerted_this_turn,
            linked_trigger,
            display,
        ))
    }

    pub fn enlist_attack(
        linked_trigger: crate::ability::TriggeredAbility,
        display: impl Into<String>,
    ) -> Self {
        Self::new(EnlistAttack::new(linked_trigger, display))
    }

    pub fn cant_attack_unless_defending_player_controls_land_subtype(
        subtype: crate::types::Subtype,
    ) -> Self {
        Self::cant_attack_unless_condition(
            CantAttackUnlessConditionSpec::DefendingPlayerCondition(
                DefendingPlayerAttackCondition::Controls(
                    crate::filter::ObjectFilter::default()
                        .with_type(crate::types::CardType::Land)
                        .with_subtype(subtype),
                ),
            ),
            "",
        )
    }

    pub fn cant_attack_unless_condition(
        condition: CantAttackUnlessConditionSpec,
        display: impl Into<String>,
    ) -> Self {
        Self::new(CantAttackUnlessCondition::new(condition, display))
    }

    pub fn cant_attack_you_unless_controller_pays_per_attacker(amount: u32) -> Self {
        Self::new(CantAttackYouUnlessControllerPaysPerAttacker::new(amount))
    }
    pub fn cant_attack_you_or_planeswalkers_unless_controller_pays_per_attacker(
        amount: u32,
    ) -> Self {
        Self::new(CantAttackYouOrPlaneswalkersUnlessControllerPaysPerAttacker::new(amount))
    }

    pub fn cant_attack_you_unless_controller_pays_per_attacker_basic_land_types_among_lands_you_control()
    -> Self {
        Self::new(CantAttackYouUnlessControllerPaysPerAttackerBasicLandTypesAmongLandsYouControl)
    }

    pub fn must_block() -> Self {
        Self::new(MustBlock)
    }

    pub fn flying_restriction() -> Self {
        Self::new(FlyingRestriction)
    }

    pub fn flying_only_restriction() -> Self {
        Self::new(FlyingOnlyRestriction)
    }

    pub fn can_block_flying() -> Self {
        Self::new(CanBlockFlying)
    }

    pub fn can_block_only_flying() -> Self {
        Self::new(CanBlockOnlyFlying)
    }

    pub fn can_block_subtype_as_though_reach(subtype: crate::types::Subtype) -> Self {
        Self::new(CanBlockSubtypeAsThoughReach::new(subtype))
    }

    pub fn can_block_as_though_no_shadow() -> Self {
        Self::new(CanBlockAsThoughNoShadow)
    }

    pub fn blocking_as_though_no_landwalk(
        spec: ironsmith_core::static_ability_model::BlockingAsThoughNoLandwalkSpec,
    ) -> Self {
        Self::new(BlockingAsThoughNoLandwalk { spec })
    }

    pub fn targeting_as_though_no_ability(
        spec: ironsmith_core::static_ability_model::TargetingAsThoughNoAbilitySpec,
    ) -> Self {
        Self::new(TargetingAsThoughNoAbility { spec })
    }

    pub fn can_block_additional_for_each(additional: u32, filter: ObjectFilter) -> Self {
        Self::new(CanBlockAdditionalForEach { additional, filter })
    }

    pub fn can_block_any_number() -> Self {
        Self::new(CanBlockAnyNumber)
    }

    pub fn can_block_additional_creature_each_combat(additional: usize) -> Self {
        Self::new(CanBlockAdditionalCreatureEachCombat::new(additional))
    }

    pub fn max_attackers_each_combat(maximum: usize) -> Self {
        Self::new(MaxCreaturesCanAttackEachCombat::new(maximum))
    }

    pub fn max_attackers_can_attack_you_each_combat(maximum: usize) -> Self {
        Self::new(MaxCreaturesCanAttackYouEachCombat::new(maximum))
    }

    pub fn can_block_as_though_no_landwalk() -> Self {
        Self::new(CanBlockAsThoughNoLandwalk)
    }

    pub fn can_block_as_though_untapped() -> Self {
        Self::new(CanBlockAsThoughUntapped)
    }

    pub fn max_attackers_can_attack_source_each_combat(maximum: usize) -> Self {
        Self::new(MaxCreaturesCanAttackSourceEachCombat::new(maximum))
    }

    pub fn max_blockers_each_combat(maximum: usize) -> Self {
        Self::new(MaxCreaturesCanBlockEachCombat::new(maximum))
    }

    pub fn landwalk(land_subtype: crate::types::Subtype) -> Self {
        Self::new(Landwalk::new(LandwalkKind::Subtype {
            subtype: land_subtype,
            snow: false,
        }))
    }

    pub fn snow_landwalk(land_subtype: crate::types::Subtype) -> Self {
        Self::new(Landwalk::new(LandwalkKind::Subtype {
            subtype: land_subtype,
            snow: true,
        }))
    }

    pub fn any_landwalk() -> Self {
        Self::new(Landwalk::new(LandwalkKind::AnyLand))
    }

    pub fn nonbasic_landwalk() -> Self {
        Self::new(Landwalk::new(LandwalkKind::NonbasicLand))
    }

    pub fn artifact_landwalk() -> Self {
        Self::new(Landwalk::new(LandwalkKind::ArtifactLand))
    }

    pub fn legendary_landwalk() -> Self {
        Self::new(Landwalk::new(LandwalkKind::LegendaryLand))
    }

    pub fn snow_any_landwalk() -> Self {
        Self::new(Landwalk::new(LandwalkKind::SnowLand))
    }

    pub fn chosen_type_landwalk(snow: bool) -> Self {
        Self::new(Landwalk::new(LandwalkKind::ChosenType { snow }))
    }

    pub fn sacrificed_land_types_landwalk() -> Self {
        Self::new(Landwalk::new(LandwalkKind::SacrificedLandTypes))
    }

    pub fn attached_chosen_landwalk_grant(display: String, snow: bool) -> Self {
        Self::new(AttachedChosenLandwalkGrant::new(display, snow))
    }

    pub fn cant_be_blocked_as_long_as_defending_player_controls_card_type(
        card_type: crate::types::CardType,
    ) -> Self {
        Self::new(CantBeBlockedAsLongAsDefendingPlayerControlsCardType::new(
            card_type,
        ))
    }

    pub fn cant_be_blocked_as_long_as_defending_player_controls_card_types(
        card_types: Vec<crate::types::CardType>,
    ) -> Self {
        Self::new(CantBeBlockedAsLongAsDefendingPlayerControlsCardTypes::new(
            card_types,
        ))
    }

    pub fn cant_be_blocked_unless_attacking_owner_or_owners_permanent() -> Self {
        Self::new(CantBeBlockedUnlessAttackingOwnerOrOwnersPermanent)
    }

    pub fn cant_be_blocked_while_defending_player_controls_most_creatures() -> Self {
        Self::new(CantBeBlockedWhileDefendingPlayerControlsMostCreatures)
    }

    pub fn bloodthirst(amount: u32) -> Self {
        Self::new(Bloodthirst::new(amount))
    }

    pub fn tribute(amount: u32) -> Self {
        Self::new(Tribute::new(amount))
    }

    pub fn morph(cost: crate::cost::TotalCost) -> Self {
        Self::new(Morph::new(cost))
    }

    pub fn disguise(cost: crate::cost::TotalCost) -> Self {
        Self::new(Disguise::new(cost))
    }

    pub fn megamorph(cost: crate::cost::TotalCost) -> Self {
        Self::new(Megamorph::new(cost))
    }

    pub fn cant_be_blocked_by_power_or_less(threshold: i32) -> Self {
        Self::new(CantBeBlockedByPowerOrLess::new(threshold))
    }

    pub fn cant_be_blocked_by_power_or_greater(threshold: i32) -> Self {
        Self::new(CantBeBlockedByPowerOrGreater::new(threshold))
    }

    pub fn cant_be_blocked_by_lower_power_than_source() -> Self {
        Self::new(CantBeBlockedByLowerPowerThanSource)
    }

    pub fn cant_be_blocked_by_more_than(max_blockers: usize) -> Self {
        Self::new(CantBeBlockedByMoreThan::new(max_blockers))
    }

    pub fn cant_be_blocked_except_by_n_or_more(min_blockers: usize) -> Self {
        Self::new(CantBeBlockedExceptByNOrMore::new(min_blockers))
    }

    pub fn can_attack_as_though_no_defender() -> Self {
        Self::new(CanAttackAsThoughNoDefender)
    }

    pub fn can_attack_players_who_attacked_controller_last_turn_as_though_no_defender() -> Self {
        Self::new(CanAttackPlayersWhoAttackedControllerLastTurnAsThoughNoDefender)
    }

    pub fn can_attack_as_though_haste() -> Self {
        Self::new(CanAttackAsThoughHaste)
    }

    pub fn creatures_can_attack_opponents_as_though_haste() -> Self {
        Self::new(CreaturesCanAttackOpponentsAsThoughHaste)
    }

    pub fn doesnt_untap() -> Self {
        Self::new(DoesntUntap)
    }

    pub fn daybound() -> Self {
        Self::new(Daybound)
    }

    pub fn nightbound() -> Self {
        Self::new(Nightbound)
    }

    pub fn day_night_starts_day_as_enters() -> Self {
        Self::new(DayNightStartsDayAsEnters)
    }

    pub fn boast_twice_each_turn() -> Self {
        Self::new(BoastTwiceEachTurn)
    }

    pub fn loyalty_abilities_twice_each_turn() -> Self {
        Self::new(LoyaltyAbilitiesTwiceEachTurn)
    }

    pub fn first_equip_cost_alternative(display_text: impl Into<String>) -> Self {
        Self::new(FirstEquipCostAlternative::new(display_text))
    }

    pub fn equip_abilities_any_time() -> Self {
        Self::new(EquipAbilitiesAnyTime)
    }

    pub fn exhaust_abilities_as_though_unactivated_this_turn() -> Self {
        Self::new(ExhaustAbilitiesAsThoughUnactivatedThisTurn)
    }

    pub fn vote_additional_time_while_voting() -> Self {
        Self::new(VoteAdditionalTimeWhileVoting)
    }

    pub fn vote_additional_vote_while_voting() -> Self {
        Self::new(VoteAdditionalVoteWhileVoting)
    }

    pub fn opponents_face_villainous_choice_additional_time() -> Self {
        Self::new(OpponentsFaceVillainousChoiceAdditionalTime)
    }

    pub fn lose_life_for_unspent_mana() -> Self {
        Self::new(LoseLifeForUnspentMana)
    }

    pub fn source_loyalty_abilities_twice_each_turn() -> Self {
        Self::new(SourceLoyaltyAbilitiesTwiceEachTurn)
    }

    pub fn may_discard_source_any_time_you_could_cast_instant() -> Self {
        Self::new(MayDiscardSourceAnyTimeYouCouldCastInstant)
    }

    pub fn may_plot_nonland_cards_from_top_of_library() -> Self {
        Self::new(MayPlotNonlandCardsFromTopOfLibrary)
    }

    pub fn must_attack_draft_noted_players(card_name: impl Into<String>) -> Self {
        Self::new(MustAttackDraftNotedPlayers {
            card_name: card_name.into(),
        })
    }

    /// The noted card family of a [`MustAttackDraftNotedPlayers`] ability.
    pub fn must_attack_draft_noted_card_name(&self) -> Option<String> {
        self.0.must_attack_draft_noted_card_name()
    }

    pub fn power_up_abilities_additional_time() -> Self {
        Self::new(PowerUpAbilitiesAdditionalTime)
    }

    pub fn opponents_attack_you_with_at_least_one_creature() -> Self {
        Self::new(OpponentsAttackYouWithAtLeastOneCreature)
    }

    pub fn opponents_attack_with_at_least_one_creature() -> Self {
        Self::new(OpponentsAttackWithAtLeastOneCreature)
    }

    pub fn cant_be_blocked_unless_all_defending_creatures_block() -> Self {
        Self::new(CantBeBlockedUnlessAllDefendingCreaturesBlock)
    }

    pub fn may_skip_turn_while_source_tapped_then_untap() -> Self {
        Self::new(MaySkipTurnWhileSourceTappedThenUntap)
    }

    pub fn may_choose_not_to_untap_during_untap_step(subject: impl Into<String>) -> Self {
        Self::new(MayChooseNotToUntapDuringUntapStep::new(subject))
    }

    pub fn enters_tapped_ability() -> Self {
        Self::new(EntersTapped)
    }

    pub fn enters_prepared_ability() -> Self {
        Self::new(EntersPrepared)
    }

    pub fn enters_tapped_unless_control_two_or_more_other_lands() -> Self {
        Self::new(EntersTappedUnlessControlTwoOrMoreOtherLands)
    }

    pub fn enters_tapped_unless_control_two_or_fewer_other_lands() -> Self {
        Self::new(EntersTappedUnlessControlTwoOrFewerOtherLands)
    }

    pub fn enters_tapped_unless_control_two_or_more_basic_lands() -> Self {
        Self::new(EntersTappedUnlessControlTwoOrMoreBasicLands)
    }

    pub fn enters_tapped_unless_a_player_has_13_or_less_life() -> Self {
        Self::new(EntersTappedUnlessAPlayerHas13OrLessLife)
    }

    pub fn enters_tapped_unless_two_or_more_opponents() -> Self {
        Self::new(EntersTappedUnlessTwoOrMoreOpponents)
    }

    pub fn enters_tapped_unless_condition(
        condition: crate::effect::Condition,
        display: String,
    ) -> Self {
        Self::new(
            crate::static_abilities::misc::EntersTappedUnlessCondition::new(condition, display),
        )
    }

    pub fn enters_tapped_unless_condition_with_surface(
        condition: crate::effect::Condition,
        display: String,
        if_not_surface: bool,
    ) -> Self {
        Self::new(
            crate::static_abilities::misc::EntersTappedUnlessCondition::new(condition, display)
                .with_if_not_surface(if_not_surface),
        )
    }

    pub fn enters_with_counters(counter_type: crate::object::CounterType, count: u32) -> Self {
        Self::new(EntersWithCounters::new(
            counter_type,
            crate::effect::Value::Fixed(ironsmith_core::quantity::clamp_i32_from_u32(count)),
        ))
    }

    pub fn intrinsic_starting_counters(rule: ironsmith_core::IntrinsicStartingCounter) -> Self {
        static LOYALTY: std::sync::OnceLock<StaticAbility> = std::sync::OnceLock::new();
        static DEFENSE: std::sync::OnceLock<StaticAbility> = std::sync::OnceLock::new();
        static LORE: std::sync::OnceLock<StaticAbility> = std::sync::OnceLock::new();
        let slot = match rule {
            ironsmith_core::IntrinsicStartingCounter::Lore => &LORE,
            ironsmith_core::IntrinsicStartingCounter::Loyalty => &LOYALTY,
            ironsmith_core::IntrinsicStartingCounter::Defense => &DEFENSE,
        };
        slot.get_or_init(|| Self::new(super::static_abilities::misc::IntrinsicStartingCounters::new(rule))).clone()
    }

    pub fn enters_with_counters_value(
        counter_type: crate::object::CounterType,
        count: crate::effect::Value,
    ) -> Self {
        Self::new(EntersWithCounters::new(counter_type, count))
    }

    pub fn enters_with_counter_choice(
        counter_types: Vec<crate::object::CounterType>,
        count: crate::effect::Value,
    ) -> Self {
        Self::new(crate::static_abilities::misc::EntersWithCounterChoice::new(
            counter_types,
            count,
        ))
    }

    pub fn enters_with_counter_choice_if_condition(
        counter_types: Vec<crate::object::CounterType>,
        count: crate::effect::Value,
        condition: crate::effect::Condition,
        condition_display: String,
    ) -> Self {
        Self::new(
            crate::static_abilities::misc::EntersWithCounterChoice::new(counter_types, count)
                .with_condition(condition, condition_display),
        )
    }

    pub fn enters_with_counters_if_condition(
        counter_type: crate::object::CounterType,
        count: crate::effect::Value,
        condition: crate::effect::Condition,
        condition_display: String,
    ) -> Self {
        Self::enters_with_counters_and_abilities_if_condition(
            counter_type,
            count,
            condition,
            condition_display,
            Vec::new(),
        )
    }

    pub fn enters_with_counters_and_abilities_if_condition(
        counter_type: crate::object::CounterType,
        count: crate::effect::Value,
        condition: crate::effect::Condition,
        condition_display: String,
        added_abilities: Vec<crate::ability::Ability>,
    ) -> Self {
        Self::new(EntersWithCountersIfCondition::new_with_abilities(
            counter_type,
            count,
            condition,
            condition_display,
            added_abilities,
        ))
    }

    pub fn permanents_enter_tapped() -> Self {
        Self::new(AllPermanentsEnterTapped)
    }

    pub fn enters_tapped_for_filter(filter: crate::target::ObjectFilter) -> Self {
        Self::new(EnterTappedForFilter::new(filter))
    }

    pub fn enters_untapped_for_filter(filter: crate::target::ObjectFilter) -> Self {
        Self::new(EnterUntappedForFilter::new(filter))
    }

    pub fn enters_with_counters_for_filter(
        filter: crate::target::ObjectFilter,
        counter_type: crate::object::CounterType,
        count: u32,
    ) -> Self {
        Self::new(EnterWithCountersForFilter::new(
            filter,
            counter_type,
            crate::effect::Value::Fixed(ironsmith_core::quantity::clamp_i32_from_u32(count)),
        ))
    }

    pub fn enters_with_counters_value_for_filter(
        filter: crate::target::ObjectFilter,
        counter_type: crate::object::CounterType,
        count: crate::effect::Value,
    ) -> Self {
        Self::new(EnterWithCountersForFilter::new(filter, counter_type, count))
    }

    pub fn enters_with_counters_and_subtypes_for_filter(
        filter: crate::target::ObjectFilter,
        counter_type: crate::object::CounterType,
        count: crate::effect::Value,
        added_subtypes: Vec<crate::types::Subtype>,
    ) -> Self {
        Self::new(
            EnterWithCountersForFilter::new(filter, counter_type, count)
                .with_added_subtypes(added_subtypes),
        )
    }

    pub fn enters_with_counters_and_subtypes_for_filter_if_otherwise(
        filter: crate::target::ObjectFilter,
        counter_type: crate::object::CounterType,
        count: crate::effect::Value,
        count_condition: crate::ConditionExpr,
        otherwise_count: crate::effect::Value,
        added_subtypes: Vec<crate::types::Subtype>,
    ) -> Self {
        Self::new(
            EnterWithCountersForFilter::new(filter, counter_type, count)
                .with_count_if_otherwise(count_condition, otherwise_count)
                .with_added_subtypes(added_subtypes),
        )
    }

    pub fn enters_with_characteristics_for_filter(
        filter: crate::target::ObjectFilter,
        added_card_types: Vec<crate::types::CardType>,
        added_subtypes: Vec<crate::types::Subtype>,
        power: i32,
        toughness: i32,
    ) -> Self {
        Self::new(
            crate::static_abilities::misc::EnterWithCharacteristicsForFilter::new(
                filter,
                added_card_types,
                added_subtypes,
                power,
                toughness,
            ),
        )
    }

    pub fn anthem(filter: crate::target::ObjectFilter, power: i32, toughness: i32) -> Self {
        Self::new(Anthem::new(filter, power, toughness))
    }

    pub fn grant_ability(filter: crate::target::ObjectFilter, ability: StaticAbility) -> Self {
        Self::new(GrantAbility::new(filter, ability))
    }

    pub fn soulbond_shared_power_toughness(power: i32, toughness: i32) -> Self {
        Self::new(SoulbondSharedBonus::power_toughness(power, toughness))
    }

    pub fn soulbond_shared_ability(ability: StaticAbility) -> Self {
        Self::new(SoulbondSharedBonus::ability(ability))
    }

    pub fn soulbond_shared_object_ability(ability: crate::ability::Ability) -> Self {
        Self::new(SoulbondSharedBonus::object_ability(ability))
    }

    pub fn remove_ability(filter: crate::target::ObjectFilter, ability: StaticAbility) -> Self {
        Self::new(RemoveAbilityForFilter::new(filter, ability))
    }

    pub fn remove_ability_with_mode(
        filter: crate::target::ObjectFilter,
        ability: StaticAbility,
        mode: ironsmith_core::AbilityLossMode,
    ) -> Self {
        Self::new(RemoveAbilityForFilter::new_with_mode(filter, ability, mode))
    }

    pub fn remove_object_abilities(
        filter: crate::target::ObjectFilter,
        abilities: Vec<crate::ability::Ability>,
        display: impl Into<String>,
    ) -> Self {
        Self::new(RemoveAbilityForFilter::object_abilities(
            filter,
            abilities,
            display.into(),
        ))
    }

    pub fn remove_object_abilities_with_mode(
        filter: crate::target::ObjectFilter,
        abilities: Vec<crate::ability::Ability>,
        display: impl Into<String>,
        mode: ironsmith_core::AbilityLossMode,
    ) -> Self {
        Self::new(RemoveAbilityForFilter::object_abilities_with_mode(
            filter,
            abilities,
            display.into(),
            mode,
        ))
    }

    pub fn remove_all_abilities(filter: crate::target::ObjectFilter) -> Self {
        Self::new(RemoveAllAbilitiesForFilter::new(filter))
    }

    pub fn remove_all_abilities_except_mana(filter: crate::target::ObjectFilter) -> Self {
        Self::new(RemoveAllAbilitiesExceptManaForFilter::new(filter))
    }

    pub fn set_base_power_toughness(
        filter: crate::target::ObjectFilter,
        power: i32,
        toughness: i32,
    ) -> Self {
        Self::new(SetBasePowerToughnessForFilter::new(
            filter, power, toughness,
        ))
    }

    pub fn set_base_power_toughness_value(
        filter: crate::target::ObjectFilter,
        power: crate::effect::Value,
        toughness: crate::effect::Value,
    ) -> Self {
        Self::new(SetBasePowerToughnessValueForFilter::new(
            filter, power, toughness,
        ))
    }

    pub fn set_base_power(filter: crate::target::ObjectFilter, power: i32) -> Self {
        Self::new(SetBasePowerForFilter::new(filter, power))
    }

    pub fn set_base_toughness(filter: crate::target::ObjectFilter, toughness: i32) -> Self {
        Self::new(SetBaseToughnessForFilter::new(filter, toughness))
    }

    pub fn set_colors(filter: crate::target::ObjectFilter, colors: crate::color::ColorSet) -> Self {
        Self::new(SetColorsForFilter::new(filter, colors))
    }

    pub fn set_name(filter: crate::target::ObjectFilter, name: impl Into<String>) -> Self {
        Self::new(SetNameForFilter::new(filter, name.into()))
    }

    pub fn add_colors(filter: crate::target::ObjectFilter, colors: crate::color::ColorSet) -> Self {
        Self::new(AddColorsForFilter::new(filter, colors))
    }

    pub fn add_card_types(
        filter: crate::target::ObjectFilter,
        card_types: Vec<crate::types::CardType>,
    ) -> Self {
        Self::new(AddCardTypesForFilter::new(filter, card_types))
    }

    pub fn remove_card_types(
        filter: crate::target::ObjectFilter,
        card_types: Vec<crate::types::CardType>,
    ) -> Self {
        Self::new(RemoveCardTypesForFilter::new(filter, card_types))
    }

    pub fn set_card_types(
        filter: crate::target::ObjectFilter,
        card_types: Vec<crate::types::CardType>,
    ) -> Self {
        Self::new(SetCardTypesForFilter::new(filter, card_types))
    }

    pub fn add_subtypes(
        filter: crate::target::ObjectFilter,
        subtypes: Vec<crate::types::Subtype>,
    ) -> Self {
        Self::new(AddSubtypesForFilter::new(filter, subtypes))
    }

    pub fn add_all_subtypes_of_family(
        filter: crate::target::ObjectFilter,
        family: crate::types::SubtypeFamily,
    ) -> Self {
        Self::new(AddAllSubtypesOfFamilyForFilter::new(filter, family))
    }

    pub fn set_land_subtypes(
        filter: crate::target::ObjectFilter,
        subtypes: Vec<crate::types::Subtype>,
    ) -> Self {
        Self::new(SetLandSubtypesForFilter::new(filter, subtypes))
    }

    pub fn set_creature_subtypes(
        filter: crate::target::ObjectFilter,
        subtypes: Vec<crate::types::Subtype>,
    ) -> Self {
        Self::new(SetCreatureSubtypesForFilter::new(filter, subtypes))
    }

    pub fn source_characteristics_of_last_exiled_creature_card(
        filter: crate::target::ObjectFilter,
        retained_subtypes: Vec<crate::types::Subtype>,
    ) -> Self {
        Self::new(SourceCharacteristicsOfLastExiledCreatureCard::new(
            filter,
            retained_subtypes,
        ))
    }

    /// "As long as the top card of your graveyard is a creature card, this
    /// creature has the full text of that card and has the text ..."
    /// (Volrath's Shapeshifter).
    pub fn source_has_full_text_of_top_graveyard_card(
        filter: crate::target::ObjectFilter,
        abilities: Vec<crate::ability::Ability>,
        ability_labels: Vec<String>,
        display: String,
    ) -> Self {
        Self::new(SourceHasFullTextOfTopGraveyardCard::new(
            filter,
            abilities,
            ability_labels,
            display,
        ))
    }

    pub fn make_colorless(filter: crate::target::ObjectFilter) -> Self {
        Self::new(MakeColorlessForFilter::new(filter))
    }

    pub fn add_supertypes(
        filter: crate::target::ObjectFilter,
        supertypes: Vec<crate::types::Supertype>,
    ) -> Self {
        Self::new(AddSupertypesForFilter::new(filter, supertypes))
    }

    pub fn remove_supertypes(
        filter: crate::target::ObjectFilter,
        supertypes: Vec<crate::types::Supertype>,
    ) -> Self {
        Self::new(RemoveSupertypesForFilter::new(filter, supertypes))
    }

    pub fn equipment_grant(abilities: Vec<StaticAbility>) -> Self {
        Self::new(EquipmentGrant::new(abilities))
    }

    pub fn copy_activated_abilities(ability: CopyActivatedAbilities) -> Self {
        Self::new(ability)
    }

    pub fn copy_static_ability_variants(ability: CopyStaticAbilityVariants) -> Self {
        Self::new(ability)
    }

    pub fn copy_triggered_abilities(ability: CopyTriggeredAbilities) -> Self {
        Self::new(ability)
    }

    pub fn attached_ability_grant(ability: crate::ability::Ability, display: String) -> Self {
        Self::new(AttachedAbilityGrant::new(ability, display))
    }

    pub fn control_attached_permanent(display: String) -> Self {
        Self::new(ControlAttachedPermanent::new(display))
    }

    pub fn grant_object_ability_for_filter(
        filter: crate::target::ObjectFilter,
        ability: crate::ability::Ability,
        display: String,
    ) -> Self {
        Self::new(GrantObjectAbilityForFilter::new(filter, ability, display))
    }

    pub fn mana_spend_permission(
        permission: crate::effect::ManaSpendPermission,
        display: impl Into<String>,
    ) -> Self {
        Self::new(ManaSpendPermissionAbility::new(permission, display.into()))
    }

    pub fn spend_mana_as_any_color_players() -> Self {
        Self::mana_spend_permission(
            crate::effect::ManaSpendPermission::any_color(crate::target::PlayerFilter::Any),
            "Players may spend mana as though it were mana of any color",
        )
    }

    pub fn spend_mana_as_any_color_activation_costs() -> Self {
        Self::mana_spend_permission(
            crate::effect::ManaSpendPermission::any_color_for_activation(
                crate::target::PlayerFilter::You,
                crate::target::ObjectFilter::source(),
            ),
            "You may spend mana as though it were mana of any color to pay activation costs of this",
        )
    }

    pub fn mana_may_be_paid_with_life(symbol: crate::mana::ManaSymbol, life: u8) -> Self {
        Self::new(ManaMayBePaidWithLife::new(symbol, life))
    }

    pub fn minimum_spell_total_mana(amount: u32) -> Self {
        Self::new(MinimumSpellTotalMana::new(amount))
    }

    pub fn cant_pay_life_or_sacrifice_nonland_for_cast_or_activate() -> Self {
        Self::new(CantPayLifeOrSacrificeNonlandForCastOrActivate)
    }

    pub fn with_level_abilities(levels: Vec<crate::ability::LevelAbility>) -> Self {
        Self::new(LevelAbilities::new(levels))
    }

    pub fn may_assign_damage_as_unblocked() -> Self {
        Self::new(MayAssignDamageAsUnblocked)
    }

    pub fn assigns_damage_as_unblocked() -> Self {
        Self::new(AssignsDamageAsUnblocked)
    }

    pub fn may_divide_combat_damage_among_defending_player_and_creatures() -> Self {
        Self::new(MayDivideCombatDamageAmongDefendingPlayerAndCreatures)
    }

    pub fn may_assign_unblocked_damage_to_defending_creature() -> Self {
        Self::new(MayAssignUnblockedDamageToDefendingCreature)
    }

    pub fn attached_has_source_ability_sticker_abilities() -> Self {
        Self::new(AttachedHasSourceAbilityStickerAbilities)
    }

    pub fn source_has_ability_sticker_abilities_of(
        filter: crate::target::ObjectFilter,
        display: String,
    ) -> Self {
        Self::new(SourceHasAbilityStickerAbilitiesOf { filter, display })
    }

    pub fn attached_has_all_nonlegendary_creature_card_names() -> Self {
        Self::new(AttachedHasAllNonlegendaryCreatureCardNames)
    }

    pub fn monarch_controls_attached_permanent() -> Self {
        Self::new(MonarchControlsAttachedPermanent)
    }

    pub fn all_color_words_become_chosen_color() -> Self {
        Self::new(AllColorWordsBecomeChosenColor)
    }

    pub fn you_assign_combat_damage_of_creatures_attacking_you() -> Self {
        Self::new(YouAssignCombatDamageOfCreaturesAttackingYou)
    }

    pub fn creatures_assign_combat_damage_using_toughness() -> Self {
        Self::new(CreaturesAssignCombatDamageUsingToughness)
    }

    pub fn this_creature_assigns_combat_damage_using_toughness() -> Self {
        Self::new(ThisCreatureAssignsCombatDamageUsingToughness)
    }

    pub fn creatures_you_control_assign_combat_damage_using_toughness() -> Self {
        Self::new(CreaturesYouControlAssignCombatDamageUsingToughness)
    }

    pub fn planeswalkers_you_control_dont_die_at_zero_loyalty() -> Self {
        Self::new(PlaneswalkersYouControlDontDieAtZeroLoyalty)
    }

    pub fn lethal_damage_to_creatures_you_control_uses_power() -> Self {
        Self::new(LethalDamageToCreaturesYouControlUsesPower)
    }

    pub fn prevent_all_damage_dealt_to_creatures() -> Self {
        Self::new(PreventAllDamageDealtToCreatures)
    }

    pub fn prevent_all_damage_dealt_to_and_by_this_permanent() -> Self {
        Self::new(PreventAllDamageDealtToAndByThisPermanent)
    }

    pub fn prevent_all_damage_dealt_by_this_permanent() -> Self {
        Self::new(PreventAllDamageDealtByThisPermanent)
    }

    pub fn prevent_all_combat_damage_dealt_by_this_permanent() -> Self {
        Self::new(PreventAllCombatDamageDealtByThisPermanent)
    }

    pub fn prevent_all_combat_damage_to_self() -> Self {
        Self::new(PreventAllCombatDamageToSelf)
    }

    pub fn prevent_all_combat_damage_to_permanents_matching(
        filter: crate::target::ObjectFilter,
    ) -> Self {
        Self::new(PreventAllCombatDamageToPermanentsMatching::new(filter))
    }

    /// "Prevent all combat damage that would be dealt to and dealt by
    /// enchanted creature." (Ghostly Possession)
    pub fn prevent_all_combat_damage_to_and_by_permanents_matching(
        filter: crate::target::ObjectFilter,
    ) -> Self {
        Self::new(PreventAllCombatDamageToAndByPermanentsMatching::new(filter))
    }

    pub fn prevent_all_noncombat_damage_to_permanents_matching(
        filter: crate::target::ObjectFilter,
    ) -> Self {
        Self::new(PreventAllNoncombatDamageToPermanentsMatching::new(filter))
    }

    /// "Prevent all damage that would be dealt to <permanents>." (Iroas)
    pub fn prevent_all_damage_to_permanents_matching(filter: crate::target::ObjectFilter) -> Self {
        Self::new(PreventAllDamageToPermanentsMatching::new(filter))
    }

    pub fn prevent_all_damage_to_self() -> Self {
        Self::new(PreventAllDamageToSelf)
    }

    pub fn prevent_all_damage_to_self_by_creatures() -> Self {
        Self::new(PreventAllDamageToSelfByCreatures)
    }

    pub fn prevent_all_damage_to_self_from_sources_matching(
        spec: ironsmith_core::PreventAllDamageToSelfFromSourcesMatchingSpec,
    ) -> Self {
        Self::new(PreventAllDamageToSelfFromSourcesMatching::new(spec))
    }

    pub fn prevent_damage_to_you_from_source_filter(
        amount: u32,
        source_filter: crate::target::ObjectFilter,
        display: impl Into<String>,
    ) -> Self {
        Self::new(PreventDamageToYouFromSourceFilter::new(
            amount,
            source_filter,
            display,
        ))
    }

    pub fn prevent_damage_to_self_remove_counter(
        counter_type: crate::object::CounterType,
        amount: impl Into<crate::effect::Value>,
    ) -> Self {
        Self::new(PreventDamageToSelfRemoveCounter::new(counter_type, amount))
    }

    pub fn prevent_damage_to_self_remove_counter_with_follow_up(
        counter_type: crate::object::CounterType,
        amount: impl Into<crate::effect::Value>,
        follow_up: Option<ironsmith_core::CounterRemovalFollowUp>,
    ) -> Self {
        Self::new(PreventDamageToSelfRemoveCounter::new_with_follow_up(
            counter_type,
            amount,
            follow_up,
        ))
    }

    pub fn prevent_one_damage_to_self_per_removed_counter(
        counter_type: crate::object::CounterType,
    ) -> Self {
        Self::new(PreventDamageToSelfRemoveCounter::new_one_damage_per_counter(counter_type))
    }

    pub fn prevent_damage_to_self_put_counters_instead(
        counter_type: crate::object::CounterType,
        display: impl Into<String>,
    ) -> Self {
        Self::new(PreventDamageToSelfPutCountersInstead::new(
            counter_type,
            display,
        ))
    }

    pub fn heal_damage_before_damage_to_self(display: impl Into<String>) -> Self {
        Self::new(HealDamageBeforeDamageToSelf::new(display))
    }

    pub fn prevent_constrained_damage_to_self_put_counters_instead(
        counter_type: crate::object::CounterType,
        display: impl Into<String>,
        source_filter: Option<crate::target::ObjectFilter>,
        combat_only: Option<bool>,
    ) -> Self {
        Self::new(PreventConstrainedDamageToSelfPutCountersInstead::new(
            counter_type,
            display,
            source_filter,
            combat_only,
        ))
    }

    pub fn replace_damage_with_counters_instead(
        counter_type: crate::object::CounterType,
        source_filter: crate::target::ObjectFilter,
        target_filter: crate::target::ObjectFilter,
        combat_only: Option<bool>,
        display: impl Into<String>,
    ) -> Self {
        Self::new(ReplaceDamageWithCountersInstead::new(
            counter_type,
            source_filter,
            target_filter,
            combat_only,
            display,
        ))
    }

    pub fn prevent_damage_to_other_creature_you_control_put_counters_instead(
        counter_type: crate::object::CounterType,
        display: impl Into<String>,
    ) -> Self {
        Self::new(
            PreventDamageToOtherCreatureYouControlPutCountersInstead::new(counter_type, display),
        )
    }

    pub fn shuffle_into_library_from_graveyard() -> Self {
        Self::new(ShuffleIntoLibraryFromGraveyard)
    }

    pub fn affinity_for_artifacts() -> Self {
        Self::new(AffinityForArtifacts)
    }

    pub fn cost_increase_per_target_beyond_first(amount: u32) -> Self {
        Self::new(CostIncreasePerAdditionalTarget::new(amount))
    }

    pub fn cost_increase_mana_cost_per_target_beyond_first(cost: crate::mana::ManaCost) -> Self {
        Self::new(CostIncreaseManaCostPerAdditionalTarget::new(cost))
    }

    pub fn reduce_activated_ability_costs(
        filter: crate::target::ObjectFilter,
        reduction: u32,
        minimum_total_mana: Option<u32>,
    ) -> Self {
        let mut ability = ActivatedAbilityCostReduction::new(filter, reduction);
        if let Some(minimum) = minimum_total_mana {
            ability = ability.with_minimum_total_mana(minimum);
        }
        Self::new(ability)
    }

    pub fn reduce_activated_ability_costs_with_display(
        filter: crate::target::ObjectFilter,
        reduction: u32,
        minimum_total_mana: Option<u32>,
        display: impl Into<String>,
    ) -> Self {
        let mut ability =
            ActivatedAbilityCostReduction::new(filter, reduction).with_display(display);
        if let Some(minimum) = minimum_total_mana {
            ability = ability.with_minimum_total_mana(minimum);
        }
        Self::new(ability)
    }

    pub fn reduce_activated_ability_costs_if_targets(
        filter: crate::target::ObjectFilter,
        reduction: u32,
        condition: crate::static_abilities::cost_modifiers::ActivatedAbilityCostCondition,
        minimum_total_mana: Option<u32>,
    ) -> Self {
        let mut ability =
            ActivatedAbilityCostReduction::new(filter, reduction).with_condition(condition);
        if let Some(minimum) = minimum_total_mana {
            ability = ability.with_minimum_total_mana(minimum);
        }
        Self::new(ability)
    }

    pub fn reduce_activated_ability_costs_for_each(
        filter: crate::target::ObjectFilter,
        reduction: u32,
        per_matching_objects: crate::target::ObjectFilter,
        minimum_total_mana: Option<u32>,
    ) -> Self {
        let mut ability = ActivatedAbilityCostReduction::new(filter, reduction)
            .with_per_matching_objects(per_matching_objects);
        if let Some(minimum) = minimum_total_mana {
            ability = ability.with_minimum_total_mana(minimum);
        }
        Self::new(ability)
    }

    pub fn reduce_activated_ability_costs_for_each_basic_land_type(
        filter: crate::target::ObjectFilter,
        reduction: u32,
        lands_filter: crate::target::ObjectFilter,
        minimum_total_mana: Option<u32>,
    ) -> Self {
        let mut ability = ActivatedAbilityCostReduction::new(filter, reduction)
            .with_per_basic_land_types_among(lands_filter);
        if let Some(minimum) = minimum_total_mana {
            ability = ability.with_minimum_total_mana(minimum);
        }
        Self::new(ability)
    }

    pub fn replace_activated_ability_mana_cost(
        filter: crate::target::ObjectFilter,
        replacement_mana_cost: crate::mana::ManaCost,
        display: impl Into<String>,
    ) -> Self {
        Self::new(ActivatedAbilityCostReduction::replacement_mana_cost(
            filter,
            replacement_mana_cost,
            display,
        ))
    }

    pub fn prevent_all_noncombat_damage_to_other_creatures_you_control() -> Self {
        Self::new(PreventAllNoncombatDamageToOtherCreaturesYouControl)
    }

    pub fn increase_activated_ability_costs(
        filter: crate::target::ObjectFilter,
        increase: crate::cost::TotalCost,
    ) -> Self {
        Self::new(ActivatedAbilityCostIncrease::new(filter, increase))
    }

    pub fn increase_activated_ability_costs_for_activator(
        activator: crate::target::PlayerFilter,
        increase: crate::cost::TotalCost,
        non_mana_only: bool,
    ) -> Self {
        Self::new(ActivatedAbilityCostIncrease::for_activator(
            activator,
            increase,
            non_mana_only,
        ))
    }

    pub fn delve() -> Self {
        Self::new(Delve)
    }

    pub fn convoke() -> Self {
        Self::new(Convoke)
    }

    pub fn improvise() -> Self {
        Self::new(Improvise)
    }

    pub fn no_maximum_hand_size_for(player: crate::target::PlayerFilter) -> Self {
        Self::new(ScopedNoMaximumHandSize { player })
    }
    pub fn maximum_hand_size_from_source_counters(player: crate::target::PlayerFilter, counter_type: crate::object::CounterType) -> Self {
        Self::new(MaximumHandSizeFromSourceCounters { player, counter_type })
    }
    pub fn no_maximum_hand_size() -> Self {
        Self::new(NoMaximumHandSize)
    }

    pub fn set_maximum_hand_size(player: crate::target::PlayerFilter, amount: u32) -> Self {
        Self::new(SetMaximumHandSize::new(player, amount))
    }

    pub fn reduce_maximum_hand_size(player: crate::target::PlayerFilter, amount: u32) -> Self {
        Self::new(ReduceMaximumHandSize::new(player, amount))
    }

    pub fn increase_maximum_hand_size(player: crate::target::PlayerFilter, amount: u32) -> Self {
        Self::new(IncreaseMaximumHandSize::new(player, amount))
    }

    pub fn max_hand_size_seven_minus_your_graveyard_card_types(
        player: crate::target::PlayerFilter,
        minimum_types: u32,
    ) -> Self {
        Self::new(MaximumHandSizeSevenMinusYourGraveyardCardTypes::new(
            player,
            minimum_types,
        ))
    }

    pub fn conditional_spell_keyword(spec: ConditionalSpellKeywordSpec) -> Self {
        Self::new(ConditionalSpellKeyword::new(spec))
    }

    pub fn splice(spec: SpliceSpec<crate::costs::Cost>) -> Self {
        Self::new(SpliceAbility::new(spec))
    }

    pub fn escalate(spec: EscalateSpec<crate::costs::Cost>) -> Self {
        Self::new(EscalateAbility::new(spec))
    }

    pub fn dredge(amount: u32) -> Self {
        Self::new(DredgeAbility::new(amount))
    }

    pub fn this_spell_cast_restriction(
        kind: ThisSpellCastRestrictionKind,
        display: impl Into<String>,
    ) -> Self {
        Self::new(ThisSpellCastRestriction::new(kind, display))
    }

    pub fn this_spell_x_maximum(maximum: crate::effect::Value, display: impl Into<String>) -> Self {
        Self::new(ThisSpellXMaximum::new(maximum, display))
    }

    pub fn this_spell_x_minimum(minimum: crate::effect::Value, display: impl Into<String>) -> Self {
        Self::new(ThisSpellXMinimum::new(minimum, display))
    }

    pub fn damage_not_removed_during_cleanup() -> Self {
        Self::new(DamageNotRemovedDuringCleanup)
    }

    pub fn counters_remain_across_zone_changes(
        excluded_destinations: Vec<crate::zone::Zone>,
        display: impl Into<String>,
    ) -> Self {
        Self::new(CountersRemainAcrossZoneChanges::new(
            excluded_destinations,
            display,
        ))
    }

    pub fn choose_color_as_enters(excluded: Option<crate::color::Color>, display: String) -> Self {
        Self::new(ChooseColorAsEnters::new(excluded, display))
    }

    /// "As this enters, choose two colors." (Seal of the Guildpact).
    pub fn choose_colors_as_enters(count: u32, display: String) -> Self {
        Self::new(ChooseColorAsEnters::new(None, display).with_count(count))
    }

    pub fn choose_color_as_becomes_attached(display: String) -> Self {
        Self::new(ChooseColorAsBecomesAttached::new(display))
    }

    pub fn choose_creature_card_name_and_type_as_becomes_attached(display: String) -> Self {
        Self::new(ChooseCreatureCardNameAndTypeAsBecomesAttached { display })
    }

    pub fn choose_craft_material_as_becomes_attached(display: String) -> Self {
        Self::new(ChooseCraftMaterialAsBecomesAttached { display })
    }

    pub fn attached_has_source_chosen_name_and_creature_type() -> Self {
        Self::new(AttachedHasSourceChosenNameAndCreatureType)
    }

    pub fn choose_player_as_enters(display: String) -> Self {
        Self::choose_player_as_enters_matching(crate::target::PlayerFilter::Any, display)
    }

    pub fn choose_player_as_enters_matching(
        filter: crate::target::PlayerFilter,
        display: String,
    ) -> Self {
        Self::new(ChoosePlayerAsEnters::new(filter, display))
    }

    /// "As this enters, choose two players." (Bitter Feud, Sower of Discord).
    pub fn choose_players_as_enters(
        filter: crate::target::PlayerFilter,
        count: u32,
        display: String,
    ) -> Self {
        let mut ability = ChoosePlayerAsEnters::new(filter, display);
        ability.count = count.max(1);
        Self::new(ability)
    }

    pub fn note_life_total_as_enters(display: String) -> Self {
        Self::new(NoteLifeTotalAsEnters::new(display))
    }

    pub fn discard_hand_as_enters(display: String) -> Self {
        Self::new(DiscardHandAsEnters::new(display))
    }

    pub fn reveal_from_hand_as_enters(
        filter: crate::target::ObjectFilter,
        count: crate::ChoiceCount,
        optional: bool,
        display: String,
    ) -> Self {
        Self::new(RevealFromHandAsEnters::new(
            filter, count, optional, display,
        ))
    }

    pub fn choose_card_name_as_enters(display: String) -> Self {
        Self::new(ChooseCardNameAsEnters::new(display))
    }

    pub fn choose_card_name_as_enters_with_spec(
        display: String,
        spec: ChooseCardNameAsEntersSpec,
    ) -> Self {
        Self::new(ChooseCardNameAsEnters::with_spec(display, spec))
    }

    pub fn choose_revealed_hand_nonland_card_name_as_enters(display: String) -> Self {
        Self::choose_card_name_as_enters_with_spec(
            display,
            ChooseCardNameAsEntersSpec {
                reveal_opponents_hands: true,
                require_nonland_from_revealed_opponents: true,
                ..ChooseCardNameAsEntersSpec::default()
            },
        )
    }

    pub fn choose_basic_land_type_as_enters(display: String) -> Self {
        Self::new(ChooseBasicLandTypeAsEnters::new(display))
    }

    pub fn choose_land_type_as_enters(display: String) -> Self {
        Self::new(ChooseLandTypeAsEnters::new(display))
    }

    pub fn choose_creature_type_as_enters(display: String) -> Self {
        Self::new(ChooseCreatureTypeAsEnters::new(display))
    }

    pub fn choose_named_option_as_enters(options: Vec<String>, display: String) -> Self {
        Self::new(ChooseNamedOptionAsEnters::new(options, display))
    }

    pub fn choose_named_option_at_random_as_enters(options: Vec<String>, display: String) -> Self {
        Self::new(ChooseNamedOptionAsEnters::new(options, display).at_random())
    }

    pub fn each_player_chooses_named_option_as_enters(
        options: Vec<String>,
        display: String,
    ) -> Self {
        Self::new(ChooseNamedOptionAsEnters::new(options, display).each_player())
    }

    pub fn choose_power_toughness_as_enters_or_turns_face_up(
        options: Vec<(i32, i32)>,
        display: String,
    ) -> Self {
        Self::new(ChoosePowerToughnessAsEntersOrTurnsFaceUp::new(
            options, display,
        ))
    }

    pub fn choose_power_toughness_options_as_enters_or_turns_face_up(
        options: Vec<PowerToughnessChoiceOption>,
        display: String,
    ) -> Self {
        Self::new(ChoosePowerToughnessAsEntersOrTurnsFaceUp::new_with_options(
            options, display,
        ))
    }

    pub fn with_enter_as_copy_as_enters(spec: EnterAsCopyAsEntersSpec, display: String) -> Self {
        Self::new(EnterAsCopyAsEnters::new(spec, display))
    }

    pub fn enchanted_land_is_chosen_type(display: String) -> Self {
        Self::new(EnchantedLandIsChosenType::new(display))
    }

    pub fn attached_is_copy_of_chosen_object(display: String) -> Self {
        Self::new(AttachedIsCopyOfChosenObject::new(display))
    }

    pub fn source_land_is_chosen_type(display: String) -> Self {
        Self::new(SourceLandIsChosenType::new(display))
    }

    pub fn first_chosen_land_type_becomes_second(filter: ObjectFilter, display: String) -> Self {
        Self::new(FirstChosenLandTypeBecomesSecond::new(filter, display))
    }

    pub fn set_chosen_creature_type(filter: crate::target::ObjectFilter, display: String) -> Self {
        Self::new(AddChosenCreatureTypeForFilter::new(filter, display).replacing_existing())
    }

    pub fn add_chosen_creature_type(filter: crate::target::ObjectFilter, display: String) -> Self {
        Self::new(AddChosenCreatureTypeForFilter::new(filter, display))
    }

    pub fn add_chosen_basic_land_type(
        filter: crate::target::ObjectFilter,
        display: String,
    ) -> Self {
        Self::new(AddChosenBasicLandTypeForFilter::new(filter, display))
    }

    pub fn add_chosen_color(filter: crate::target::ObjectFilter, display: String) -> Self {
        Self::new(AddChosenColorForFilter::new(filter, display))
    }

    pub fn set_chosen_color(filter: crate::target::ObjectFilter, display: String) -> Self {
        Self::new(SetChosenColorForFilter::new(filter, display))
    }

    pub fn redirect_damage_from_you_and_other_permanents_to_source() -> Self {
        Self::new(RedirectDamageToSource::new(
            crate::target::PlayerFilter::You,
            crate::target::ObjectFilter::permanent()
                .you_control()
                .other(),
            "All damage that would be dealt to you and other permanents you control is dealt to this creature instead.".to_string(),
        ))
    }

    pub fn players_cant_cycle() -> Self {
        Self::new(PlayersCantCycle)
    }

    pub fn players_skip_upkeep() -> Self {
        Self::players_skip_upkeep_for(crate::target::PlayerFilter::Any)
    }

    pub fn players_skip_upkeep_for(player: crate::target::PlayerFilter) -> Self {
        Self::new(PlayersSkipUpkeep::new(player))
    }

    pub fn player_skips_draw_step(player: crate::target::PlayerFilter) -> Self {
        Self::new(PlayerSkipsDrawStep::new(player))
    }

    pub fn players_skip_extra_turns(player: crate::target::PlayerFilter) -> Self {
        Self::new(PlayersSkipExtraTurns::new(player))
    }

    pub fn players_skip_untap_steps(player: crate::target::PlayerFilter) -> Self {
        Self::new(PlayersSkipUntapStep::new(player))
    }

    pub fn you_are_the_starting_player() -> Self {
        Self::new(YouAreTheStartingPlayer)
    }

    pub fn starting_life_bonus(amount: i32) -> Self {
        Self::new(StartingLifeBonus::new(amount))
    }

    pub fn buyback_cost_reduction(amount: u32) -> Self {
        Self::new(BuybackCostReduction::new(amount))
    }

    pub fn legend_rule_doesnt_apply() -> Self {
        Self::new(LegendRuleDoesntApply)
    }

    pub fn legend_rule_doesnt_apply_to_controller() -> Self {
        Self::legend_rule_doesnt_apply_to_controller_matching(
            crate::target::ObjectFilter::permanent(),
        )
    }

    pub fn legend_rule_doesnt_apply_to_controller_matching(
        filter: crate::target::ObjectFilter,
    ) -> Self {
        Self::new(LegendRuleDoesntApplyToController::new(filter))
    }

    pub fn legend_rule_doesnt_apply_to_matching(
        filter: crate::target::ObjectFilter,
        display: String,
    ) -> Self {
        Self::new(LegendRuleDoesntApplyToMatching { filter, display })
    }

    pub fn legend_rule_doesnt_apply_to_tokens_you_control() -> Self {
        Self::new(LegendRuleDoesntApplyToControllerTokens)
    }

    pub fn additional_land_plays(count: u32) -> Self {
        let display = match count {
            u32::MAX => "You may play any number of lands on each of your turns.".to_string(),
            1 => "You may play an additional land on each of your turns.".to_string(),
            2 => "You may play two additional lands on each of your turns.".to_string(),
            _ => format!("You may play {count} additional lands on each of your turns."),
        };
        Self::restriction(
            crate::effect::Restriction::additional_land_plays(
                crate::target::PlayerFilter::You,
                count,
            ),
            display,
        )
    }

    pub fn creatures_entering_dont_cause_abilities_to_trigger() -> Self {
        Self::new(CreaturesEnteringDontCauseAbilitiesToTrigger)
    }

    pub fn suppress_matching_triggered_abilities(
        source_filter: Option<crate::target::ObjectFilter>,
        event_matcher: Option<crate::triggers::Trigger>,
        display: String,
    ) -> Self {
        Self::new(SuppressMatchingTriggeredAbilities::new(
            source_filter,
            event_matcher,
            display,
        ))
    }

    /// A trigger suppression whose `ward_only` scope limits it to ward
    /// triggers ("Ward abilities of those creatures don't trigger").
    pub fn suppress_matching_triggered_abilities_scoped(
        source_filter: Option<crate::target::ObjectFilter>,
        event_matcher: Option<crate::triggers::Trigger>,
        ward_only: bool,
        display: String,
    ) -> Self {
        let mut ability = SuppressMatchingTriggeredAbilities::new(source_filter, event_matcher, display);
        ability.ward_only = ward_only;
        Self::new(ability)
    }

    pub fn other_chosen_type_creature_triggered_abilities_trigger_additional_time(
        display: String,
    ) -> Self {
        Self::duplicate_matching_triggered_abilities(
            Some(
                crate::target::ObjectFilter::creature()
                    .you_control()
                    .other()
                    .of_chosen_creature_type(),
            ),
            None,
            1,
            display,
        )
    }

    pub fn double_damage_from_sources_you_control_of_chosen_type(display: String) -> Self {
        Self::new(DoubleDamageFromSourcesYouControlOfChosenType::new(display))
    }

    pub fn redirect_matching_damage(spec: ironsmith_core::StaticDamageRedirectionSpec) -> Self {
        Self::new(RedirectMatchingDamage { spec, condition: None })
    }

    pub fn redirect_damage_to_source_controller(
        source_filter: crate::target::ObjectFilter,
        target_player_filter: crate::target::PlayerFilter,
        display: String,
    ) -> Self {
        Self::new(RedirectDamageToSourceController::new(
            source_filter,
            target_player_filter,
            display,
        ))
    }

    pub fn modify_damage_amount_replacement(
        source_filter: crate::target::ObjectFilter,
        target_player_filter: Option<crate::target::PlayerFilter>,
        target_object_filter: Option<crate::target::ObjectFilter>,
        delta: i32,
        display: String,
    ) -> Self {
        Self::modify_damage_amount_replacement_with_noncombat_only(
            source_filter,
            target_player_filter,
            target_object_filter,
            delta,
            false,
            display,
        )
    }

    pub fn modify_damage_amount_replacement_with_noncombat_only(
        source_filter: crate::target::ObjectFilter,
        target_player_filter: Option<crate::target::PlayerFilter>,
        target_object_filter: Option<crate::target::ObjectFilter>,
        delta: i32,
        noncombat_only: bool,
        display: String,
    ) -> Self {
        Self::new(
            ModifyDamageAmountReplacement::new(
                source_filter,
                target_player_filter,
                target_object_filter,
                delta,
                display,
            )
            .with_noncombat_only(noncombat_only),
        )
    }

    pub fn minimum_damage_amount_replacement(
        source_filter: crate::target::ObjectFilter,
        target_player_filter: Option<crate::target::PlayerFilter>,
        target_object_filter: Option<crate::target::ObjectFilter>,
        floor: crate::effect::Value,
        noncombat_only: bool,
        display: String,
    ) -> Self {
        Self::new(MinimumDamageAmountReplacement::new(
            source_filter,
            target_player_filter,
            target_object_filter,
            floor,
            noncombat_only,
            display,
        ))
    }

    pub fn double_damage_amount_replacement(
        source_filter: crate::target::ObjectFilter,
        target_player_filter: Option<crate::target::PlayerFilter>,
        target_object_filter: Option<crate::target::ObjectFilter>,
        display: String,
    ) -> Self {
        Self::multiply_damage_amount_replacement(
            source_filter,
            target_player_filter,
            target_object_filter,
            2,
            false,
            display,
        )
    }

    pub fn multiply_damage_amount_replacement(
        source_filter: crate::target::ObjectFilter,
        target_player_filter: Option<crate::target::PlayerFilter>,
        target_object_filter: Option<crate::target::ObjectFilter>,
        factor: u32,
        combat_only: bool,
        display: String,
    ) -> Self {
        Self::new(DoubleDamageAmountReplacement::new(
            source_filter,
            target_player_filter,
            target_object_filter,
            factor,
            combat_only,
            display,
        ))
    }

    pub fn draw_replacement_with_effects(
        drawer: crate::target::PlayerFilter,
        except_first_of_draw_step: bool,
        replacement_effects: Vec<crate::effect::Effect>,
        display: String,
    ) -> Self {
        Self::draw_replacement_with_effects_and_cycling_source(
            drawer,
            except_first_of_draw_step,
            replacement_effects,
            display,
            None,
        )
    }

    /// As [`Self::draw_replacement_with_effects`], optionally scoped to draws
    /// a resolving cycling ability of a matching source proposes.
    pub fn draw_replacement_with_effects_and_cycling_source(
        drawer: crate::target::PlayerFilter,
        except_first_of_draw_step: bool,
        replacement_effects: Vec<crate::effect::Effect>,
        display: String,
        cycling_source: Option<crate::target::ObjectFilter>,
    ) -> Self {
        let mut replacement = DrawReplacementWithEffects::new(
            drawer,
            except_first_of_draw_step,
            replacement_effects,
            display,
        );
        replacement.cycling_source = cycling_source;
        Self::new(replacement)
    }

    pub fn prevent_matching_damage_with_follow_up(
        spec: ironsmith_core::StaticDamagePreventionFollowUp<crate::effect::Effect>,
    ) -> Self {
        Self::new(PreventMatchingDamageWithFollowUp { spec })
    }

    pub fn prevent_matching_damage(spec: ironsmith_core::PreventMatchingDamageSpec) -> Self {
        Self::new(PreventMatchingDamage { spec, condition: None })
    }

    pub fn prevent_half_damage_replacement(
        source_filter: crate::target::ObjectFilter,
        target_player_filter: Option<crate::target::PlayerFilter>,
        target_object_filter: Option<crate::target::ObjectFilter>,
        round_up: bool,
        display: String,
    ) -> Self {
        Self::new(PreventHalfDamageReplacement::new(
            source_filter,
            target_player_filter,
            target_object_filter,
            round_up,
            display,
        ))
    }

    pub fn double_counters_replacement(
        filter: crate::target::ObjectFilter,
        counter_type: Option<crate::object::CounterType>,
        display: String,
    ) -> Self {
        Self::new(DoubleCountersReplacement::new(
            filter,
            counter_type,
            display,
        ))
    }

    /// "If an effect would put one or more counters on ..." (Doubling Season).
    pub fn double_effect_counters_replacement(
        filter: crate::target::ObjectFilter,
        counter_type: Option<crate::object::CounterType>,
        display: String,
    ) -> Self {
        Self::new(DoubleCountersReplacement::new(filter, counter_type, display).effect_caused_only())
    }

    pub fn double_player_counters_replacement(
        player_filter: crate::target::PlayerFilter,
        counter_type: Option<crate::object::CounterType>,
        display: String,
    ) -> Self {
        Self::new(DoubleCountersReplacement::new_for_player(
            player_filter,
            counter_type,
            display,
        ))
    }

    pub fn actor_counter_multiplier_replacement(
        actor: crate::target::PlayerFilter,
        halve: bool,
        display: String,
    ) -> Self {
        Self::new(DoubleCountersReplacement::new_for_actor(
            actor, halve, display,
        ))
    }

    pub fn actor_counters_addition_replacement(
        filter: crate::target::ObjectFilter, player_filter: Option<crate::target::PlayerFilter>, actor: crate::target::PlayerFilter,
        counter_type: Option<crate::object::CounterType>, additional: i64, display: String,
    ) -> Self {
        let mut ability = AddCountersPlacementReplacement::new(filter, counter_type, additional, display);
        ability.player_filter = player_filter;
        ability.actor = Some(actor);
        ability.includes_permanents = true;
        Self::new(ability)
    }

    pub fn add_counters_placement_replacement(
        filter: crate::target::ObjectFilter,
        counter_type: Option<crate::object::CounterType>,
        additional: impl Into<i64>,
        display: String,
    ) -> Self {
        Self::new(AddCountersPlacementReplacement::new(
            filter,
            counter_type,
            additional,
            display,
        ))
    }

    /// "If a modular triggered ability would put one or more +1/+1 counters
    /// on a creature you control, that many plus one ... instead." (Zabaz)
    pub fn add_caused_counters_placement_replacement(
        filter: crate::target::ObjectFilter,
        counter_type: Option<crate::object::CounterType>,
        additional: impl Into<i64>,
        cause: crate::events::cause::CauseFilter,
        display: String,
    ) -> Self {
        Self::new(
            AddCountersPlacementReplacement::new(filter, counter_type, additional, display)
                .with_cause(cause),
        )
    }

    /// "If you would get one or more counters, you get that many plus one ..."
    pub fn add_player_counters_placement_replacement(
        player_filter: crate::target::PlayerFilter,
        counter_type: Option<crate::object::CounterType>,
        additional: impl Into<i64>,
        display: String,
    ) -> Self {
        Self::new(
            AddCountersPlacementReplacement::new(
                crate::target::ObjectFilter::default(),
                counter_type,
                additional,
                display,
            )
            .for_player(player_filter),
        )
    }

    pub fn player_counter_per_turn_limit_replacement(
        player_filter: crate::target::PlayerFilter,
        counter_type: crate::object::CounterType,
        maximum: u32,
        display: String,
    ) -> Self {
        Self::new(PlayerCounterPerTurnLimitReplacement::new(
            player_filter,
            counter_type,
            maximum,
            display,
        ))
    }

    pub fn double_token_creation_replacement(
        controller: crate::target::PlayerFilter,
        display: String,
    ) -> Self {
        Self::new(DoubleTokenCreationReplacement::new(controller, display))
    }

    pub fn add_token_creation_replacement(
        controller: crate::target::PlayerFilter,
        token_filter: crate::target::ObjectFilter,
        additional_token: ironsmith_core::AdditionalTokenKind,
        additional: i32,
        display: String,
    ) -> Self {
        Self::new(AddTokenCreationReplacement::new(
            controller,
            token_filter,
            additional_token,
            additional,
            display,
        ))
    }

    pub fn add_token_per_created_replacement(
        controller: crate::target::PlayerFilter,
        token_filter: crate::target::ObjectFilter,
        additional_token: ironsmith_core::AdditionalTokenKind,
        display: String,
    ) -> Self {
        Self::new(
            AddTokenCreationReplacement::new(
                controller,
                token_filter,
                additional_token,
                1,
                display,
            )
            .per_created(),
        )
    }

    pub fn effect_discard_to_library_replacement() -> Self {
        Self::new(EffectDiscardToLibraryReplacement)
    }

    pub fn opponent_effect_discard_this_to_battlefield_replacement() -> Self {
        Self::new(OpponentEffectDiscardThisToBattlefieldReplacement::default())
    }

    pub fn opponent_effect_discard_this_to_battlefield_with_counters_replacement(
        counter_type: crate::object::CounterType,
        count: u32,
    ) -> Self {
        Self::new(OpponentEffectDiscardThisToBattlefieldReplacement {
            entry_counters: vec![(counter_type, count)],
        })
    }

    pub fn opponent_effect_discard_to_library_replacement() -> Self {
        Self::new(OpponentEffectDiscardToLibraryReplacement)
    }

    pub fn duplicate_matching_triggered_abilities(
        source_filter: Option<crate::target::ObjectFilter>,
        event_matcher: Option<crate::triggers::Trigger>,
        copies: usize,
        display: String,
    ) -> Self {
        Self::new(DuplicateMatchingTriggeredAbilities::new(
            source_filter,
            event_matcher,
            copies,
            display,
        ))
    }

    pub fn dungeon_room_trigger_duplication(display: impl Into<String>) -> Self {
        Self::new(DungeonRoomTriggerDuplication::new(display))
    }

    pub fn protection_doesnt_remove_auras(all_auras: bool, display: impl Into<String>) -> Self {
        Self::new(ProtectionDoesntRemoveAuras::new(all_auras, display))
    }

    pub fn draw_replacement_exile_top_face_down() -> Self {
        Self::new(DrawReplacementExileTopFaceDown)
    }

    pub fn draw_replacement_double() -> Self {
        Self::new(DrawReplacementDouble)
    }

    pub fn draw_replacement_skip_empty_library() -> Self {
        Self::new(DrawReplacementSkipEmptyLibrary)
    }

    /// "If you would draw one or more cards, you draw that many cards plus
    /// one instead." (Quantum Riddler)
    pub fn draw_extra_cards_replacement(extra: u32, display: impl Into<String>) -> Self {
        Self::new(DrawExtraCardsReplacement::new(extra, display))
    }

    /// "If you would draw a card except the first one you draw in each of
    /// your draw steps, draw two cards instead." (Alhammarret's Archive)
    pub fn draw_extra_cards_replacement_with_options(
        extra: u32,
        except_first_of_draw_step: bool,
        per_instruction: bool,
        display: impl Into<String>,
    ) -> Self {
        let mut replacement = DrawExtraCardsReplacement::new(extra, display);
        if except_first_of_draw_step {
            replacement = replacement.except_first_of_draw_step();
        }
        if !per_instruction {
            replacement = replacement.per_card();
        }
        Self::new(replacement)
    }

    pub fn conditional_draw_replacement(
        condition: crate::effect::Condition,
        replacement_effects: Vec<crate::effect::Effect>,
        optional: bool,
        display: impl Into<String>,
    ) -> Self {
        Self::new(ConditionalDrawReplacement::new(
            condition,
            replacement_effects,
            optional,
            display,
        ))
    }

    /// A conditional draw replacement that, when `except_first_of_draw_step`
    /// is set, never replaces the first card drawn in a draw step.
    pub fn conditional_draw_replacement_with_draw_step_exception(
        condition: crate::effect::Condition,
        replacement_effects: Vec<crate::effect::Effect>,
        optional: bool,
        except_first_of_draw_step: bool,
        display: impl Into<String>,
    ) -> Self {
        let mut replacement =
            ConditionalDrawReplacement::new(condition, replacement_effects, optional, display);
        replacement.except_first_of_draw_step = except_first_of_draw_step;
        Self::new(replacement)
    }

    pub fn lose_game_replacement(
        replacement_effects: Vec<crate::effect::Effect>,
        optional: bool,
        display: impl Into<String>,
    ) -> Self {
        Self::new(LoseGameReplacement::new(
            replacement_effects,
            optional,
            display,
        ))
    }

    pub fn draw_replacement_exile_top_and_play(count: u32) -> Self {
        Self::new(DrawReplacementExileTopAndPlay::new(count))
    }

    pub fn draw_replacement_reveal_top_matching_to_hand_rest_bottom(
        count: u32,
        filter: crate::target::ObjectFilter,
        order: crate::effects::consult_helpers::LibraryBottomOrder,
        display: impl Into<String>,
    ) -> Self {
        Self::new(DrawReplacementRevealTopMatchingToHandRestBottom::new(
            count, filter, order, display,
        ))
    }

    pub fn keyword_action_replacement(
        action: crate::events::KeywordActionKind,
        source_filter: crate::target::ObjectFilter,
        replacement_effects: Vec<crate::effect::Effect>,
        display: impl Into<String>,
    ) -> Self {
        Self::keyword_action_replacement_with_performer(
            action,
            source_filter,
            None,
            replacement_effects,
            false,
            display,
        )
    }

    pub fn keyword_action_replacement_with_performer(
        action: crate::events::KeywordActionKind,
        source_filter: crate::target::ObjectFilter,
        performer_filter: Option<crate::target::PlayerFilter>,
        replacement_effects: Vec<crate::effect::Effect>,
        optional: bool,
        display: impl Into<String>,
    ) -> Self {
        Self::new(KeywordActionReplacement::new(
            action,
            source_filter,
            performer_filter,
            replacement_effects,
            optional,
            display,
        ))
    }

    pub fn reveal_first_card_you_draw_each_turn(optional: bool, your_turns_only: bool) -> Self {
        Self::new(RevealFirstCardYouDrawEachTurn::new(
            optional,
            your_turns_only,
        ))
    }

    pub fn count_as_card_named_for_spell_effect(
        spell_name: impl Into<String>,
        counted_name: impl Into<String>,
    ) -> Self {
        Self::new(CountAsCardNamedForSpellEffect::new(
            spell_name.into(),
            counted_name.into(),
        ))
    }

    pub fn exile_to_countered_exile_instead_of_graveyard(
        player: crate::target::PlayerFilter,
        counter_type: crate::object::CounterType,
    ) -> Self {
        Self::new(ExileToCounteredExileInsteadOfGraveyard::new(
            player,
            counter_type,
        ))
    }

    pub fn exile_to_exile_instead_of_graveyard(
        filter: crate::target::ObjectFilter,
        graveyard_owner: crate::target::PlayerFilter,
    ) -> Self {
        Self::new(ExileToExileInsteadOfGraveyard::new(filter, graveyard_owner))
    }

    pub fn exile_to_exile_instead_of_graveyard_unless_cycled(
        filter: crate::target::ObjectFilter,
        graveyard_owner: crate::target::PlayerFilter,
    ) -> Self {
        Self::new(ExileToExileInsteadOfGraveyard::unless_cycled(
            filter,
            graveyard_owner,
        ))
    }

    pub fn exile_would_die_instead(filter: crate::target::ObjectFilter) -> Self {
        Self::new(ExileWouldDieInstead::new(filter))
    }

    pub fn exile_would_die_instead_damaged_by(
        filter: crate::target::ObjectFilter,
        damaged_by: ironsmith_core::DamagedBySource,
    ) -> Self {
        Self::new(ExileWouldDieInstead::damaged_by(filter, damaged_by))
    }

    pub fn exile_would_die_instead_with_damage_filter(
        filter: crate::target::ObjectFilter,
        damager_filter: crate::target::ObjectFilter,
    ) -> Self {
        Self::exile_would_die_instead_with_damage_filter_surface(filter, damager_filter, None)
    }

    pub fn exile_would_die_instead_with_damage_filter_surface(
        filter: crate::target::ObjectFilter,
        damager_filter: crate::target::ObjectFilter,
        damager_filter_surface: Option<String>,
    ) -> Self {
        Self::new(ExileWouldDieInstead::damaged_by_filter_with_surface(
            filter,
            damager_filter,
            damager_filter_surface,
        ))
    }

    pub fn exile_would_die_instead_with_damage_source_and_follow_up(
        filter: crate::target::ObjectFilter,
        damaged_by: Option<ironsmith_core::DamagedBySource>,
        follow_up_effects: Vec<crate::effect::Effect>,
    ) -> Self {
        Self::new(ExileWouldDieInstead::with_counters_and_follow_up(
            filter,
            damaged_by,
            Vec::new(),
            follow_up_effects,
        ))
    }

    pub fn exile_would_die_instead_with_damage_source_counters_and_follow_up(
        filter: crate::target::ObjectFilter,
        damaged_by: Option<ironsmith_core::DamagedBySource>,
        exile_with_counters: Vec<(crate::object::CounterType, u32)>,
        follow_up_effects: Vec<crate::effect::Effect>,
    ) -> Self {
        Self::new(ExileWouldDieInstead::with_counters_and_follow_up(
            filter,
            damaged_by,
            exile_with_counters,
            follow_up_effects,
        ))
    }

    pub fn players_cant_gain_life() -> Self {
        Self::new(PlayersCantGainLife)
    }

    pub fn players_cant_search() -> Self {
        Self::new(PlayersCantSearch)
    }

    pub fn damage_cant_be_prevented() -> Self {
        Self::new(DamageCantBePrevented)
    }

    pub fn you_cant_lose_game() -> Self {
        Self::new(YouCantLoseGame)
    }

    pub fn opponents_cant_win_game() -> Self {
        Self::new(OpponentsCantWinGame)
    }

    pub fn your_life_total_cant_change() -> Self {
        Self::new(YourLifeTotalCantChange)
    }

    pub fn opponents_cant_cast_spells() -> Self {
        Self::new(OpponentsCantCastSpells)
    }

    pub fn opponents_cant_draw_extra_cards() -> Self {
        Self::new(OpponentsCantDrawExtraCards)
    }

    pub fn cant_have_counters_placed() -> Self {
        Self::new(CantHaveCountersPlaced)
    }

    pub fn counter_limit_rule(
        counter_type: crate::object::CounterType,
        maximum: u32,
        display: impl Into<String>,
    ) -> Self {
        Self::new(CounterLimit::new(counter_type, maximum, display))
    }

    pub fn permanents_you_control_cant_be_sacrificed() -> Self {
        Self::new(PermanentsCantBeSacrificed)
    }

    pub fn restriction(restriction: crate::effect::Restriction, display: String) -> Self {
        Self::new(RuleRestriction::new(restriction, display))
    }

    pub fn restrictions(restrictions: Vec<crate::effect::Restriction>, display: String) -> Self {
        Self::new(RuleRestriction::new_many(restrictions, display))
    }

    pub fn untap_step_limit(
        player: crate::target::PlayerFilter,
        filter: crate::target::ObjectFilter,
        max: u32,
        display: String,
    ) -> Self {
        Self::new(misc::UntapStepLimit {
            player,
            filter,
            max,
            display,
        })
    }

    pub fn untap_step_chosen_card_type_only(
        player: crate::target::PlayerFilter,
        card_types: Vec<crate::types::CardType>,
        display: String,
    ) -> Self {
        Self::new(misc::UntapStepChosenCardTypeOnly {
            player,
            card_types,
            display,
        })
    }

    pub fn player_protection_from(
        player: crate::target::PlayerFilter,
        source_filter: crate::target::ObjectFilter,
        display: impl Into<String>,
    ) -> Self {
        Self::new(misc::PlayerProtectionFrom {
            player,
            source_filter,
            display: display.into(),
        })
    }

    pub fn prevent_all_damage_to_you() -> Self {
        Self::new(misc::PreventAllDamageToYou)
    }

    pub fn opponents_must_target_flagbearers() -> Self {
        Self::new(misc::OpponentsMustTargetFlagbearers)
    }

    pub fn search_limited_to_top_cards(
        searcher: crate::target::PlayerFilter,
        count: u32,
        display: String,
    ) -> Self {
        Self::new(misc::SearchLimitedToTopCards {
            searcher,
            count,
            display,
        })
    }

    pub fn untap_during_each_other_players_untap_step(
        filter: crate::target::ObjectFilter,
        display: String,
    ) -> Self {
        Self::new(UntapDuringEachOtherPlayersUntapStep::new(filter, display))
    }

    pub fn untap_during_each_opponents_untap_step(
        filter: crate::target::ObjectFilter,
        display: String,
    ) -> Self {
        let mut ability = UntapDuringEachOtherPlayersUntapStep::new(filter, display);
        ability.opponents_only = true;
        Self::new(ability)
    }

    pub fn can_be_commander() -> Self {
        Self::new(CanBeCommander)
    }

    pub fn uncounterable() -> Self {
        Self::new(CantBeCountered)
    }

    pub fn characteristic_defining_pt(
        power: crate::effect::Value,
        toughness: crate::effect::Value,
    ) -> Self {
        Self::new(CharacteristicDefiningPT::new(power, toughness))
    }

    /// Create a discard-or-redirect ETB replacement ability.
    ///
    /// Used by Mox Diamond: "If Mox Diamond would enter the battlefield, you may discard
    /// a land card instead. If you do, put Mox Diamond onto the battlefield. If you don't,
    /// put it into its owner's graveyard."
    pub fn discard_or_redirect_replacement(
        filter: crate::target::ObjectFilter,
        redirect_zone: crate::zone::Zone,
    ) -> Self {
        Self::new(DiscardOrRedirectReplacement::new(filter, redirect_zone))
    }

    pub fn sacrifice_or_redirect_replacement(
        filter: crate::target::ObjectFilter,
        count: u32,
        redirect_zone: crate::zone::Zone,
    ) -> Self {
        Self::new(SacrificeOrRedirectReplacement::new(
            filter,
            count,
            redirect_zone,
        ))
    }

    /// Create a pay-life-or-enter-tapped ETB replacement ability.
    ///
    /// Used by shock lands (Godless Shrine, etc.): "As ~ enters the battlefield,
    /// you may pay 2 life. If you don't, it enters the battlefield tapped."
    pub fn pay_life_or_enter_tapped(life_cost: u32) -> Self {
        Self::new(PayLifeOrEnterTappedReplacement::new(life_cost))
    }

    /// "If you tap a permanent for mana, it produces three times as much of
    /// that mana instead." (Nyxbloom Ancient)
    pub fn mana_production_multiplier_replacement(
        source_filter: crate::target::ObjectFilter,
        factor: u32,
        display: impl Into<String>,
    ) -> Self {
        Self::new(ManaProductionMultiplierReplacement::new(
            source_filter,
            factor,
            display,
        ))
    }

    /// "If you would create a Clue, Food, or Treasure token, instead create
    /// one of each." (Academy Manufactor)
    pub fn create_one_of_each_token_replacement(
        kinds: Vec<ironsmith_core::AdditionalTokenKind>,
        display: impl Into<String>,
    ) -> Self {
        Self::new(CreateOneOfEachTokenReplacement::new(kinds, display))
    }

    /// "If an opponent would draw a card ..., instead that player skips that
    /// draw and you draw a card." (Notion Thief)
    pub fn redirect_draw_replacement(
        drawer: crate::target::PlayerFilter,
        except_first_of_draw_step: bool,
        display: impl Into<String>,
    ) -> Self {
        Self::new(RedirectDrawReplacement::new(
            drawer,
            except_first_of_draw_step,
            display,
        ))
    }

    /// "three times that many of those tokens are created instead" (Ojer Taq)
    pub fn multiply_token_creation_replacement(
        controller: crate::target::PlayerFilter,
        token_filter: Option<crate::target::ObjectFilter>,
        factor: u32,
        display: impl Into<String>,
    ) -> Self {
        Self::new(MultiplyTokenCreationReplacement::new(
            controller,
            token_filter,
            factor,
            display,
        ))
    }

    /// Append or substitute complete token definitions during token creation.
    pub fn token_creation_templates(
        controller: crate::target::PlayerFilter, token_filter: crate::target::ObjectFilter,
        templates: Vec<crate::effect::Effect>, mode: ironsmith_core::TokenCreationTemplateMode,
        choose_one: bool, optional: bool, display: String,
    ) -> Self {
        Self::new(TokenCreationTemplates { controller, token_filter, templates, mode, choose_one, optional, display, condition: None })
    }

    pub fn add_life_gain_replacement(
        player: crate::target::PlayerFilter, additional: i32, display: impl Into<String>,
    ) -> Self {
        Self::add_life_change_replacement(player, additional, false, display)
    }

    pub fn add_life_change_replacement(
        player: crate::target::PlayerFilter, additional: i32, loss: bool, display: impl Into<String>,
    ) -> Self {
        Self::new(AddLifeGainReplacement { player, additional, loss, condition: None, display: display.into() })
    }

    pub fn double_life_change_replacement(
        player: crate::target::PlayerFilter,
        loss: bool,
        display: impl Into<String>,
    ) -> Self {
        Self::new(DoubleLifeChangeReplacement::new(player, loss, display))
    }

    /// "If a land is tapped for two or more mana, it produces {C} instead of
    /// any other type and amount." (Damping Sphere)
    pub fn mana_production_rewrite(rule: ironsmith_core::ManaOutputRewrite, display: impl Into<String>) -> Self {
        Self::new(ManaProductionRewrite { rule, display: display.into() })
    }

    pub fn mana_production_replacement(
        source_filter: crate::target::ObjectFilter,
        minimum_amount: u32,
        replacement_mana: Vec<crate::mana::ManaSymbol>,
        display: impl Into<String>,
    ) -> Self {
        Self::new(ManaProductionReplacement::new(
            source_filter,
            minimum_amount,
            replacement_mana,
            display,
        ))
    }

    /// "If a nontoken creature would enter and it wasn't cast, exile it
    /// instead." (Containment Priest).
    pub fn redirect_would_enter(
        filter: crate::target::ObjectFilter,
        not_cast: bool,
        destination: crate::zone::Zone,
        display: impl Into<String>,
    ) -> Self {
        Self::new(RedirectWouldEnterReplacement::new(
            filter,
            not_cast,
            destination,
            display,
        ))
    }

    /// "As this land enters, you may reveal a <type> card from your hand. If
    /// you don't, this land enters tapped." (shadow lands, snarls).
    pub fn reveal_card_or_enter_tapped(
        filter: crate::target::ObjectFilter,
        subject: impl Into<String>,
        tail_subject: impl Into<String>,
    ) -> Self {
        Self::new(RevealCardOrEnterTappedReplacement::new(
            filter,
            subject,
            tail_subject,
        ))
    }

    pub fn die_roll_result_adjustment(
        player: crate::target::PlayerFilter,
        life_cost: u32,
        amount: u32,
        once_each_turn: bool,
        display: impl Into<String>,
    ) -> Self {
        Self::new(DieRollResultAdjustment::new(
            player,
            life_cost,
            amount,
            once_each_turn,
            display,
        ))
    }

    pub fn die_roll_result_exchange_with_source_base_pt(
        player: crate::target::PlayerFilter,
        sides: Option<u32>,
        display: impl Into<String>,
    ) -> Self {
        Self::new(
            DieRollResultAdjustment::new(player, 0, 0, false, display)
                .with_exchange_with_source_base_pt(sides),
        )
    }

    pub fn die_roll_result_adjustment_removing_source_counter(
        player: crate::target::PlayerFilter,
        counter_type: crate::object::CounterType,
        amount: u32,
        once_each_turn: bool,
        display: impl Into<String>,
    ) -> Self {
        Self::new(
            DieRollResultAdjustment::new(player, 0, amount, once_each_turn, display)
                .with_source_counter_cost(counter_type),
        )
    }

    pub fn die_roll_reroll(
        player: crate::target::PlayerFilter,
        mana_cost: crate::mana::ManaCost,
        once_each_turn: bool,
        display: impl Into<String>,
    ) -> Self {
        Self::new(DieRollResultAdjustment::reroll(
            player,
            mana_cost,
            once_each_turn,
            display,
        ))
    }

    pub fn keyword_fallback_text(text: impl Into<String>) -> Self {
        Self::new(KeywordFallbackText::new(text))
    }

    pub fn keyword_text(text: impl Into<String>) -> Self {
        Self::new(KeywordText::new(text))
    }

    pub fn draft_rule_text(text: impl Into<String>) -> Self {
        Self::new(DraftRuleText::new(text))
    }

    pub fn static_effects_continue_until_end_of_turn_after_leaving(
        text: impl Into<String>,
    ) -> Self {
        Self::new(StaticEffectsContinueUntilEndOfTurnAfterLeaving::new(text))
    }

    pub fn hidden_agenda() -> Self {
        Self::new(HiddenAgenda)
    }

    pub fn double_agenda() -> Self {
        Self::new(DoubleAgenda)
    }

    pub fn starting_player() -> Self {
        Self::new(StartingPlayer)
    }

    pub fn deck_construction_rule_text(text: impl Into<String>) -> Self {
        Self::new(DeckConstructionRuleText::new(text))
    }

    pub fn dungeon_entry_restriction(quality: impl Into<String>) -> Self {
        Self::new(DungeonEntryRestriction::new(quality))
    }

    pub fn rule_fallback_text(text: impl Into<String>) -> Self {
        Self::new(RuleFallbackText::new(text))
    }

    pub fn keyword_marker(marker: impl Into<String>) -> Self {
        Self::new(KeywordMarker::new(marker))
    }

    pub fn source_line_keyword_group(keyword_count: usize) -> Self {
        Self::new(SourceLineKeywordGroup::new(keyword_count))
    }

    pub fn source_line_static_group(member_count: usize) -> Self {
        Self::new(SourceLineStaticGroup::new(member_count))
    }

    pub fn look_at_top_card_of_library() -> Self {
        Self::new(LookAtTopCardOfLibrary)
    }

    pub fn look_at_face_down_creatures_you_dont_control() -> Self {
        Self::new(LookAtFaceDownCreaturesYouDontControl)
    }

    pub fn all_players_look_at_top_cards_of_libraries() -> Self {
        Self::new(AllPlayersLookAtTopCardsOfLibraries)
    }

    pub fn all_players_look_at_your_top_library_card() -> Self {
        Self::new(AllPlayersLookAtYourTopLibraryCard)
    }

    pub fn controller_plays_with_hand_revealed() -> Self { Self::new(ControllerPlaysWithHandRevealed) }
    pub fn players_play_with_hands_revealed() -> Self { Self::new(PlayersPlayWithHandsRevealed) }
    pub fn opponents_play_with_hands_revealed() -> Self {
        Self::new(OpponentsPlayWithHandsRevealed)
    }

    pub fn control_opponents_while_searching_libraries() -> Self {
        Self::new(ControlOpponentsWhileSearchingLibraries)
    }

    pub fn opponent_search_exile_found_cards() -> Self {
        Self::new(OpponentSearchExileFoundCards)
    }

    pub fn cast_this_card_from_library_while_searching() -> Self {
        Self::new(CastThisCardFromLibraryWhileSearching)
    }

    pub fn unsupported_parser_line(raw_line: impl Into<String>, reason: impl Into<String>) -> Self {
        Self::new(UnsupportedParserLine::new(raw_line, reason))
    }

    pub fn pregame_action(kind: PregameActionKind, text: impl Into<String>) -> Self {
        Self::new(PregameAction::new(kind, text))
    }

    pub fn pregame_action_with_effects(
        kind: PregameActionKind,
        text: impl Into<String>,
        effects: Vec<crate::effect::Effect>,
    ) -> Self {
        Self::new(PregameAction::with_effects(kind, text, effects))
    }

    pub fn cant_be_copied() -> Self { Self::new(CantBeCopied) }

    pub fn cant_be_countered_ability() -> Self {
        Self::new(CantBeCountered)
    }

    /// Create a unified grant ability from a grant specification.
    ///
    /// This is the preferred way to create abilities that grant things to cards
    /// in non-battlefield zones (like granting flash to cards in hand, or
    /// granting escape to cards in graveyard).
    ///
    /// # Examples
    ///
    /// ```ignore
    /// // Grant flash to noncreature spells in hand
    /// StaticAbility::grants(GrantSpec::flash_to_noncreature_spells())
    ///
    /// // Grant escape to nonland cards in graveyard
    /// StaticAbility::grants(GrantSpec::escape_to_nonland(3))
    /// ```
    pub fn grants(spec: crate::grant::GrantSpec) -> Self {
        Self::new(Grants::new(spec))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_static_ability_equality() {
        let flying1 = StaticAbility::flying();
        let flying2 = StaticAbility::flying();
        let trample = StaticAbility::trample();

        assert_eq!(flying1, flying2);
        assert_ne!(flying1, trample);
    }

    #[test]
    fn test_static_ability_id() {
        let flying = StaticAbility::flying();
        assert_eq!(flying.id(), StaticAbilityId::Flying);

        let trample = StaticAbility::trample();
        assert_eq!(trample.id(), StaticAbilityId::Trample);
    }

    #[test]
    fn test_keyword_query_methods() {
        let flying = StaticAbility::flying();
        assert!(flying.is_keyword());
        assert!(flying.has_flying());
        assert!(flying.grants_evasion());
        assert!(!flying.has_trample());

        let trample = StaticAbility::trample();
        assert!(trample.is_keyword());
        assert!(trample.has_trample());
        assert!(!trample.has_flying());
    }

    #[test]
    fn test_static_ability_clone() {
        let flying = StaticAbility::flying();
        let cloned = flying.clone();
        assert_eq!(flying, cloned);
    }

    #[test]
    fn test_display() {
        assert_eq!(StaticAbility::flying().display(), "Flying");
        assert_eq!(StaticAbility::trample().display(), "Trample");
        assert_eq!(StaticAbility::deathtouch().display(), "Deathtouch");
    }
}

impl ironsmith_core::definition_model::CustomKeywordPaymentAttribution for StaticAbility {
    fn unattributed_text_addition_payments(&self)->usize {
        self.compiled_model().map_or(0,ironsmith_core::definition_model::CustomKeywordPaymentAttribution::unattributed_text_addition_payments)
    }
    fn attribute_text_addition_payment(&mut self,keyword:&str)->bool {
        let Some(mut model)=self.canonical_model() else{return false;};
        if !ironsmith_core::definition_model::CustomKeywordPaymentAttribution::attribute_text_addition_payment(&mut model,keyword){return false;}
        *self=Self::from_model(model);true
    }
}

#[cfg(test)]
mod preview_identity_tests {
    use super::*;
    #[test]
    fn nested_and_unwound_preview_ids_never_consume_committed_occurrences_or_shared_caches() {
        let model = CompiledStaticAbility {
            id: None, label: String::new(),
            payload: ironsmith_core::StaticAbilityPayload::EquipmentGrant(vec![
                CompiledStaticAbility::protection(ironsmith_core::ProtectionFrom::Color(crate::color::ColorSet::BLACK)),
            ]),
        };
        let original = StaticAbility::from_model(model);
        let original_id = original.instance_id();
        let change = ironsmith_core::TextChange::color(crate::color::Color::Black, crate::color::Color::Blue).unwrap();
        let committed_before = committed_static_allocations_on_thread();
        for _ in 0..4 {
            assert!(with_static_ability_preview(|| {
                let first = StaticAbility::flying();
                assert!(first.instance_id().is_preview());
                let changed = original.with_text_change(change.clone()).unwrap();
                let child = changed.equipment_grant_abilities().unwrap()[0].instance_id();
                assert!(child.is_preview());
                assert!(with_static_ability_preview(|| {
                    let second = StaticAbility::flying();
                    assert_ne!(first.instance_id(), second.instance_id());
                    let repeated = original.with_text_change(change.clone()).unwrap();
                    assert_eq!(child, repeated.equipment_grant_abilities().unwrap()[0].instance_id());
                    true
                }));
                assert_eq!(original.instance_id(), original_id);
                true
            }));
        }
        let unwound = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            with_static_ability_preview(|| { let _ = StaticAbility::flying(); panic!("abort hypothesis") });
        }));
        assert!(unwound.is_err());
        assert!(!static_ability_preview_active());
        assert_eq!(committed_static_allocations_on_thread(), committed_before);
        assert!(original.2.values.lock().unwrap().is_empty(), "hypotheses cannot populate shared definition caches");
        let committed = original.with_text_change(change).unwrap();
        assert!(!committed.equipment_grant_abilities().unwrap()[0].instance_id().is_preview());
        assert_eq!(committed.instance_id(), original_id);
        assert!(committed_static_allocations_on_thread() > committed_before);
    }
}

#[cfg(test)]
mod activity_constancy_pairing {
    /// Every `StaticAbilityKind::is_active` override declares whether its
    /// activity is constant, or indexes would trust the default `true`.
    #[test]
    fn every_is_active_override_declares_activity_constancy() {
        fn walk(dir: &std::path::Path, files: &mut Vec<std::path::PathBuf>) {
            for entry in std::fs::read_dir(dir).expect("source directory reads") {
                let path = entry.expect("source entry reads").path();
                if path.is_dir() {
                    walk(&path, files);
                } else if path.extension().is_some_and(|ext| ext == "rs") {
                    files.push(path);
                }
            }
        }
        let mut files = Vec::new();
        walk(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src"), &mut files);
        let mut unpaired = Vec::new();
        for path in files {
            let text = std::fs::read_to_string(&path).expect("source file reads");
            let count = |needle: &str| {
                text.lines()
                    .filter(|line| {
                        let line = line.trim_start();
                        line.starts_with(needle) && !line.contains("_game") && !line.contains("_source")
                    })
                    .count()
            };
            // The kind method takes the game and the source; the trait's
            // default names both `_`-prefixed and is skipped.
            let overrides = text
                .lines()
                .map(str::trim_start)
                .filter(|line| line.starts_with("fn is_active(&self, game: &") && line.contains("source: "))
                .count();
            let declared = count("fn activity_is_constant(&self) -> bool");
            if overrides > declared {
                unpaired.push(format!("{}: {overrides} is_active, {declared} activity_is_constant", path.display()));
            }
        }
        assert!(unpaired.is_empty(), "is_active overrides without activity_is_constant: {unpaired:#?}");
    }
}
